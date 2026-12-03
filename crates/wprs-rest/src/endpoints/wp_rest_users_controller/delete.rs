//! WP_REST_Users_Controller::delete_item and delete_current_item, with
//! wp-admin/includes/user.php::wp_delete_user for a single site. Deleting a
//! user's content (no reassignment) is ported for posts and pages only
//! (wp_delete_post without force); other post types and links refuse.
use crate::{
    Outcome, RestContext, RestError, RestErrorResponse, RestResponse, assoc, require_unhooked,
    unsupported,
};
use wprs_php::{Key, PhpArray, Value};

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

/// WP_REST_Request::has_valid_params: `reassign` is a required argument of
/// both DELETE routes, so its absence is a 400 before the permission check.
pub(crate) fn missing_reassign(args: &PhpArray) -> bool {
    args.get(&key("reassign")).is_none()
}

/// The sanitized `reassign` argument: check_reassign() passes numeric
/// values through (the integer type has been validated by then), and
/// absint() follows. Values outside plain integers are not ported.
fn reassign(args: &PhpArray) -> Result<i64, RestError> {
    let plain = |digits: &[u8]| !digits.is_empty() && digits.iter().all(u8::is_ascii_digit);
    match args.get(&key("reassign")) {
        Some(Value::Int(n)) => Ok(n.abs()),
        Some(Value::String(s)) => {
            let digits = s.strip_prefix(b"-").unwrap_or(s);
            if plain(digits) {
                Ok(Value::String(digits.to_vec()).to_int())
            } else {
                unsupported("REST reassign argument outside plain integers")
            }
        }
        _ => unsupported("REST reassign argument outside plain integers"),
    }
}

pub(crate) fn delete<C: RestContext>(ctx: &mut C, id: i64, args: &PhpArray) -> Outcome {
    // rest_delete_user fires after the deletion; the permission callbacks
    // and prepare_item_for_response filters are checked by their callers.
    require_unhooked(ctx, "rest_delete_user")?;
    let prefix = ctx.table_prefix();
    let Some(user) = ctx
        .query_rows(&format!(
            "SELECT * FROM {prefix}users WHERE ID = {id} LIMIT 1"
        ))?
        .into_iter()
        .next()
    else {
        return Ok(Err(RestErrorResponse {
            code: "rest_user_invalid_id",
            message: "Invalid user ID.",
            status: 404,
        }));
    };
    let reassign = reassign(args)?;
    let force = crate::post_deletes::force(args)?;
    if !force {
        return Ok(Err(RestErrorResponse {
            code: "rest_trash_not_supported",
            message: "Users do not support trashing. Set 'force=true' to delete.",
            status: 501,
        }));
    }
    // absint( 0 ) is not empty-checked against null: wp_delete_user() gets
    // `0` and reassigns the content to author 0 instead of deleting it.
    if reassign != 0 && (reassign == id || !crate::users::user_exists(ctx, reassign)?) {
        return Ok(Err(RestErrorResponse {
            code: "rest_user_invalid_reassign",
            message: "Invalid user ID for reassignment.",
            status: 400,
        }));
    }
    let previous = crate::users::prepare_item_edit(ctx, &user)?.data;
    if !wp_delete_user(ctx, id, Some(reassign))? {
        return Ok(Err(RestErrorResponse {
            code: "rest_cannot_delete",
            message: "The user cannot be deleted.",
            status: 500,
        }));
    }
    Ok(Ok(RestResponse::new(assoc(vec![
        ("deleted", Value::Bool(true)),
        ("previous", previous),
    ]))))
}

/// wp-admin/includes/user.php::wp_delete_user( $id, $reassign ), single
/// site: false for a missing user.
pub fn wp_delete_user<C: RestContext>(
    ctx: &mut C,
    id: i64,
    reassign: Option<i64>,
) -> Result<bool, RestError> {
    if !crate::users::user_exists(ctx, id)? {
        return Ok(false);
    }
    for hook in [
        "delete_user",
        "deleted_user",
        "post_types_to_delete_with_user",
        "delete_user_metadata_by_mid",
        "delete_user_meta",
        "deleted_user_meta",
        "clean_user_cache",
        "clean_post_cache",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let p = ctx.table_prefix();
    match reassign {
        None => {
            // The post types deleted with a user (delete_with_user, or
            // author support): only posts and pages are ported.
            if !ctx
                .query_column(&format!(
                    "SELECT ID FROM {p}posts WHERE post_author = {id} AND post_type NOT IN ('post', 'page') LIMIT 1"
                ))?
                .is_empty()
                || !ctx
                    .query_column(&format!(
                        "SELECT link_id FROM {p}links WHERE link_owner = {id} LIMIT 1"
                    ))?
                    .is_empty()
            {
                return unsupported("deleting a user's content other than posts and pages");
            }
            // The query has no ORDER BY; the post_author index returns IDs
            // in order.
            let posts: Vec<i64> = ctx
                .query_column(&format!(
                    "SELECT ID FROM {p}posts WHERE post_author = {id} ORDER BY ID"
                ))?
                .iter()
                .map(|v| Value::String(v.to_vec()).to_int())
                .collect();
            for post in &posts {
                crate::post_deletes::wp_delete_post_unforced_check(ctx, *post)?;
            }
            for post in posts {
                crate::post_deletes::wp_delete_post_unforced(ctx, post)?;
            }
        }
        Some(target) => {
            ctx.query_rows(&format!(
                "UPDATE `{p}posts` SET `post_author` = {target} WHERE `post_author` = {id}"
            ))?;
            ctx.query_rows(&format!(
                "UPDATE `{p}links` SET `link_owner` = {target} WHERE `link_owner` = {id}"
            ))?;
        }
    }
    // delete_metadata_by_mid() for each meta row, in umeta_id order.
    let mids = ctx.query_column(&format!(
        "SELECT umeta_id FROM {p}usermeta WHERE user_id = {id}"
    ))?;
    for mid in mids {
        let mid = Value::String(mid.to_vec()).to_int();
        ctx.query_rows(&format!(
            "DELETE FROM `{p}usermeta` WHERE `umeta_id` = {mid}"
        ))?;
    }
    ctx.query_rows(&format!("DELETE FROM `{p}users` WHERE `ID` = {id}"))?;
    // deleted_user: wp_maybe_update_user_counts (10).
    wprs_model::user::maybe_update_user_counts(ctx).map_err(crate::users_create::format_error)?;
    Ok(true)
}
