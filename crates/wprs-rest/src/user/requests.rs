//! Personal data requests (the `user_request` post type): wp_get_user_request,
//! _wp_privacy_account_request_confirmed with the wp_update_post status
//! change it makes, and the `_wp_admin_notified` meta of
//! _wp_privacy_send_request_confirmation_notification.
use crate::post_save::{meta_values, timestamp, update_post_meta};
use crate::post_writes::{field, model_error, sanitize_saved_row, site_time};
use crate::{RestContext, RestError, cron, posts, require_unhooked, unsupported};
use wprs_db::Field;
use wprs_php::Value;

/// class-wp-user-request.php::WP_User_Request, the fields the ported
/// callers read.
#[derive(Clone, Debug)]
pub struct UserRequest {
    pub id: i64,
    pub user_id: i64,
    /// post_title.
    pub email: Vec<u8>,
    /// post_name.
    pub action_name: Vec<u8>,
    pub status: Vec<u8>,
    /// strtotime( post_modified_gmt ).
    pub modified_timestamp: i64,
    /// post_password: the wp_fast_hash() of the emailed key.
    pub confirm_key: Vec<u8>,
}

/// user.php::wp_get_user_request( $request_id ): None unless the post is a
/// user_request.
pub fn get_user_request<C: RestContext>(
    ctx: &mut C,
    id: i64,
) -> Result<Option<UserRequest>, RestError> {
    if id <= 0 {
        return Ok(None);
    }
    let Some(post) = posts::get_post(ctx, id)? else {
        return Ok(None);
    };
    if field(&post, "post_type") != b"user_request" {
        return Ok(None);
    }
    let modified = field(&post, "post_modified_gmt");
    if modified.is_empty() || modified == b"0000-00-00 00:00:00" {
        return unsupported("user requests without a modified date");
    }
    Ok(Some(UserRequest {
        id,
        user_id: Value::String(field(&post, "post_author")).to_int(),
        email: field(&post, "post_title"),
        action_name: field(&post, "post_name"),
        status: field(&post, "post_status"),
        modified_timestamp: timestamp(&modified)?,
        confirm_key: field(&post, "post_password"),
    }))
}

/// `class-wp-user-request.php::WP_User_Request::__construct( $post )` as an
/// associative array of all 11 public properties.
pub fn wp_user_request_value<C: RestContext>(ctx: &mut C, id: i64) -> Result<Value, RestError> {
    let Some(post) = posts::get_post(ctx, id)? else {
        return Ok(Value::Null);
    };
    let created_raw = field(&post, "post_date_gmt");
    let modified_raw = field(&post, "post_modified_gmt");
    let created_ts = if created_raw.is_empty() || created_raw == b"0000-00-00 00:00:00" {
        Value::Bool(false)
    } else {
        Value::Int(timestamp(&created_raw)?)
    };
    let modified_ts = if modified_raw.is_empty() || modified_raw == b"0000-00-00 00:00:00" {
        Value::Bool(false)
    } else {
        Value::Int(timestamp(&modified_raw)?)
    };
    let confirmed_ts = meta_values(ctx, id, "_wp_user_request_confirmed_timestamp")?
        .first()
        .map(|v| Value::String(v.clone()).to_int())
        .unwrap_or(0);
    let completed_ts = meta_values(ctx, id, "_wp_user_request_completed_timestamp")?
        .first()
        .map(|v| Value::String(v.clone()).to_int())
        .unwrap_or(0);
    let content = field(&post, "post_content");
    let request_data = serde_json::from_slice::<serde_json::Value>(&content)
        .ok()
        .map(json_to_php)
        .unwrap_or(Value::Null);
    let mut out = wprs_php::PhpArray::new();
    let put = |m: &mut wprs_php::PhpArray, k: &str, v: Value| {
        m.insert(wprs_php::Key::from_bytes(k.as_bytes().to_vec()), v);
    };
    put(&mut out, "ID", Value::Int(id));
    put(
        &mut out,
        "user_id",
        Value::String(field(&post, "post_author")),
    );
    put(&mut out, "email", Value::String(field(&post, "post_title")));
    put(
        &mut out,
        "action_name",
        Value::String(field(&post, "post_name")),
    );
    put(
        &mut out,
        "status",
        Value::String(field(&post, "post_status")),
    );
    put(&mut out, "created_timestamp", created_ts);
    put(&mut out, "modified_timestamp", modified_ts);
    put(&mut out, "confirmed_timestamp", Value::Int(confirmed_ts));
    put(&mut out, "completed_timestamp", Value::Int(completed_ts));
    put(&mut out, "request_data", request_data);
    put(
        &mut out,
        "confirm_key",
        Value::String(field(&post, "post_password")),
    );
    Ok(Value::Array(out))
}

fn json_to_php(v: serde_json::Value) -> Value {
    match v {
        serde_json::Value::Null => Value::Null,
        serde_json::Value::Bool(b) => Value::Bool(b),
        serde_json::Value::Number(n) => n
            .as_i64()
            .map(Value::Int)
            .or_else(|| n.as_f64().map(Value::Float))
            .unwrap_or(Value::Null),
        serde_json::Value::String(s) => Value::String(s.into_bytes()),
        serde_json::Value::Array(items) => {
            let mut a = wprs_php::PhpArray::new();
            for (i, item) in items.into_iter().enumerate() {
                a.insert(wprs_php::Key::Int(i as i64), json_to_php(item));
            }
            Value::Array(a)
        }
        serde_json::Value::Object(map) => {
            let mut a = wprs_php::PhpArray::new();
            for (k, val) in map {
                a.insert(wprs_php::Key::from_bytes(k.into_bytes()), json_to_php(val));
            }
            Value::Array(a)
        }
    }
}

/// user.php::_wp_privacy_account_request_confirmed( $request_id ).
pub fn wp_privacy_account_request_confirmed<
    C: RestContext + wprs_options::transients::TransientContext,
>(
    ctx: &mut C,
    id: i64,
) -> Result<(), RestError> {
    let Some(request) = get_user_request(ctx, id)? else {
        return Ok(());
    };
    if !matches!(
        request.status.as_slice(),
        b"request-pending" | b"request-failed"
    ) {
        return Ok(());
    }
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    update_post_meta(
        ctx,
        id,
        "_wp_user_request_confirmed_timestamp",
        now.to_string().as_bytes(),
    )?;
    update_status(ctx, id, b"request-confirmed", None)
}

/// (bool) get_post_meta( $request_id, '_wp_admin_notified', true ).
pub fn user_request_admin_notified<C: RestContext>(
    ctx: &mut C,
    id: i64,
) -> Result<bool, RestError> {
    Ok(meta_values(ctx, id, "_wp_admin_notified")?
        .first()
        .is_some_and(|value| Value::String(value.clone()).to_bool()))
}

/// update_post_meta( $request_id, '_wp_admin_notified', true ).
pub fn mark_user_request_admin_notified<C: RestContext>(
    ctx: &mut C,
    id: i64,
) -> Result<(), RestError> {
    update_post_meta(ctx, id, "_wp_admin_notified", b"1")
}

/// sanitize_key() leaves the value unchanged.
fn plain_key(value: &[u8]) -> bool {
    value
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
}

/// wp_update_post( array( 'ID' => $id, 'post_status' => $status ) ) for a
/// user_request: wp_insert_post re-saves the stored row through
/// sanitize_post( 'db' ), sets the modified dates and fires the update hooks.
/// For this post type (no editor, revisions or taxonomies; not viewable) the
/// core default callbacks reduce to wp_clear_scheduled_hook(
/// 'publish_future_post' ) and __clear_multi_author_cache's
/// delete_transient( 'is_multi_author' ). Rows outside that shape refuse.
fn update_status<C: RestContext + wprs_options::transients::TransientContext>(
    ctx: &mut C,
    id: i64,
    status: &[u8],
    password: Option<&[u8]>,
) -> Result<(), RestError> {
    for hook in [
        "wp_insert_post_empty_content",
        "wp_insert_post_parent",
        "wp_insert_post_data",
        "pre_post_insert",
        "pre_post_update",
        "transition_post_status",
        "edit_post",
        "edit_post_user_request",
        "post_updated",
        "save_post",
        "save_post_user_request",
        "wp_insert_post",
        "wp_after_insert_post",
        "clean_post_cache",
        "title_save_pre",
        "content_save_pre",
        "excerpt_save_pre",
        "content_filtered_save_pre",
        "pre_post_title",
        "pre_post_content",
        "pre_post_excerpt",
        "pre_post_status",
        "pre_post_type",
        "pre_post_comment_status",
        "pre_post_ping_status",
        "pre_post_name",
        "name_save_pre",
        "pre_post_password",
        "pre_post_parent",
        "pre_post_date",
        "pre_post_date_gmt",
        "pre_post_modified",
        "pre_post_modified_gmt",
        "pre_post_to_ping",
        "pre_post_pinged",
        "pre_post_mime_type",
        "wp_unique_post_slug",
        "delete_transient_is_multi_author",
        "delete_transient",
        "deleted_transient",
    ] {
        require_unhooked(ctx, hook)?;
    }
    if wprs_options::get(ctx, "use_balanceTags", None)?.to_bool() {
        return unsupported("user request updates with automatic tag balancing");
    }
    let Some(mut row) = posts::get_post(ctx, id)? else {
        return Err(RestError::Database);
    };
    let old_status = field(&row, "post_status");
    for hook in [
        format!(
            "{}_to_{}",
            String::from_utf8_lossy(&old_status),
            String::from_utf8_lossy(status)
        ),
        format!("{}_user_request", String::from_utf8_lossy(status)),
    ] {
        require_unhooked(ctx, &hook)?;
    }
    // sanitize_post( 'db' ): title/content/excerpt; the others must be values
    // their default filters (sanitize_key, sanitize_mime_type, ...) keep.
    sanitize_saved_row(ctx, &mut row)?;
    let unchanged_keys = ["post_type", "comment_status", "ping_status", "post_name"]
        .iter()
        .all(|name| plain_key(&field(&row, name)))
        && plain_key(status);
    if !unchanged_keys
        || !field(&row, "post_content_filtered").is_empty()
        || !field(&row, "post_mime_type").is_empty()
        || !field(&row, "to_ping").is_empty()
        || field(&row, "post_parent") != b"0"
        || field(&row, "post_name").is_empty()
    {
        return unsupported("user requests outside the default stored shape");
    }
    let comment_status = match field(&row, "comment_status") {
        value if value.is_empty() => b"closed".to_vec(),
        value => value,
    };
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    let modified = site_time(ctx, now)?;
    let modified_gmt = wprs_php::date::gmdate_mysql(now).into_bytes();
    let mut fields = vec![
        ("post_title", Field::Text(field(&row, "post_title"))),
        ("post_content", Field::Text(field(&row, "post_content"))),
        ("post_excerpt", Field::Text(field(&row, "post_excerpt"))),
        ("post_status", Field::Text(status.to_vec())),
        ("comment_status", Field::Text(comment_status)),
        ("post_modified", Field::Text(modified)),
        ("post_modified_gmt", Field::Text(modified_gmt)),
    ];
    if let Some(password) = password {
        fields.push(("post_password", Field::Text(password.to_vec())));
    }
    ctx.update_rows("posts", &fields, &[("ID", Field::Int(id))])
        .map_err(model_error)?;
    // wp_transition_post_status: _transition_post_status (the guid and
    // lastpostmodified branches need 'publish'; the count cache is not
    // persistent) and __clear_multi_author_cache.
    cron::clear_scheduled_hook(ctx, "publish_future_post", &[id])?;
    wprs_options::transients::delete(ctx, "is_multi_author")?;
    Ok(())
}

/// _wp_privacy_action_request_types().
pub const REQUEST_TYPES: [&[u8]; 2] = [b"export_personal_data", b"remove_personal_data"];

/// user.php::wp_create_user_request( $email, $action, array(), $status ):
/// Ok(Err(message)) is the WP_Error. `email` and `action` are already
/// sanitize_email()/sanitize_key() values.
pub fn wp_create_user_request<C: RestContext + wprs_options::transients::TransientContext>(
    ctx: &mut C,
    email: &[u8],
    action: &[u8],
    confirmed: bool,
) -> Result<Result<i64, &'static str>, RestError> {
    if !wprs_formatting::email::is_email(ctx, email).to_bool() {
        return Ok(Err("Invalid email address."));
    }
    if !REQUEST_TYPES.contains(&action) {
        return Ok(Err("Invalid action name."));
    }
    let prefix = ctx.table_prefix();
    let escaped = |v: &[u8]| String::from_utf8_lossy(&wprs_db::esc_sql(v)).into_owned();
    let user_id = ctx
        .query_column(&format!(
            "SELECT ID FROM {prefix}users WHERE user_email = '{}' LIMIT 1",
            escaped(email)
        ))?
        .first()
        .map_or(0, |id| Value::String(id.clone()).to_int());
    // The duplicate check (WP_Query on post_name, the exact title and the
    // pending/confirmed statuses).
    let duplicate = ctx.query_column(&format!(
        "SELECT ID FROM {prefix}posts WHERE post_type = 'user_request' AND post_name IN ('{}') AND post_title = '{}' AND post_status IN ('request-pending', 'request-confirmed') LIMIT 1",
        escaped(action),
        escaped(email)
    ))?;
    if !duplicate.is_empty() {
        return Ok(Err(
            "An incomplete personal data request for this email address already exists.",
        ));
    }
    let status: &[u8] = if confirmed {
        b"request-confirmed"
    } else {
        b"request-pending"
    };
    insert_request(ctx, user_id, email, action, status).map(Ok)
}

/// wp_insert_post() of a new user_request: the stored shape
/// wp_create_user_request() gives it (no editor, comments, revisions or
/// taxonomies; not viewable), then the guid get_permalink() sets.
fn insert_request<C: RestContext + wprs_options::transients::TransientContext>(
    ctx: &mut C,
    user_id: i64,
    email: &[u8],
    action: &[u8],
    status: &[u8],
) -> Result<i64, RestError> {
    for hook in [
        "wp_insert_post_empty_content",
        "wp_insert_post_parent",
        "wp_insert_post_data",
        "pre_post_insert",
        "transition_post_status",
        "save_post",
        "save_post_user_request",
        "wp_insert_post",
        "wp_after_insert_post",
        "clean_post_cache",
        "title_save_pre",
        "content_save_pre",
        "excerpt_save_pre",
        "pre_post_title",
        "pre_post_content",
        "pre_post_status",
        "pre_post_type",
        "pre_post_name",
        "name_save_pre",
        "pre_post_author",
        "pre_post_date",
        "pre_post_date_gmt",
        "wp_unique_post_slug",
        "get_default_comment_status",
        "pre_post_link",
        "post_link",
        "home_url",
        "delete_transient",
        "deleted_transient",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let new_status = String::from_utf8_lossy(status).into_owned();
    require_unhooked(ctx, &format!("new_to_{new_status}"))?;
    require_unhooked(ctx, &format!("{new_status}_user_request"))?;
    // sanitize_post( 'db' ) of the title (kses for users without
    // unfiltered_html) and the '[]' content.
    let mut row = vec![
        ("post_title".to_string(), Some(email.to_vec())),
        ("post_content".to_string(), Some(b"[]".to_vec())),
        ("post_excerpt".to_string(), Some(Vec::new())),
    ];
    sanitize_saved_row(ctx, &mut row)?;
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    let date = site_time(ctx, now)?;
    let date_gmt = wprs_php::date::gmdate_mysql(now).into_bytes();
    let id = ctx
        .insert_row(
            "posts",
            &[
                ("post_author", Field::Int(user_id)),
                ("post_date", Field::Text(date.clone())),
                ("post_date_gmt", Field::Text(date_gmt.clone())),
                ("post_content", Field::Text(field(&row, "post_content"))),
                ("post_title", Field::Text(field(&row, "post_title"))),
                ("post_excerpt", Field::Text(field(&row, "post_excerpt"))),
                ("post_status", Field::Text(status.to_vec())),
                ("comment_status", Field::text(b"closed")),
                ("ping_status", Field::text(b"closed")),
                ("post_password", Field::text(b"")),
                ("post_name", Field::Text(action.to_vec())),
                ("to_ping", Field::text(b"")),
                ("pinged", Field::text(b"")),
                ("post_modified", Field::Text(date)),
                ("post_modified_gmt", Field::Text(date_gmt)),
                ("post_content_filtered", Field::text(b"")),
                ("post_parent", Field::Int(0)),
                ("guid", Field::text(b"")),
                ("menu_order", Field::Int(0)),
                ("post_type", Field::text(b"user_request")),
                ("post_mime_type", Field::text(b"")),
                ("comment_count", Field::Int(0)),
            ],
        )
        .map_err(model_error)? as i64;
    // get_permalink(): user_request is a _builtin type, so it takes the
    // post branch, which with plain permalinks is home_url( '?p=ID' ).
    let home = match wprs_options::get(ctx, "home", None)? {
        Value::String(home) => home,
        _ => return unsupported("non-string home option"),
    };
    let guid = [home.as_slice(), b"/?p=", id.to_string().as_bytes()].concat();
    ctx.update_rows(
        "posts",
        &[("guid", Field::Text(guid))],
        &[("ID", Field::Int(id))],
    )
    .map_err(model_error)?;
    cron::clear_scheduled_hook(ctx, "publish_future_post", &[id])?;
    wprs_options::transients::delete(ctx, "is_multi_author")?;
    Ok(id)
}

/// user.php::wp_generate_user_request_key( $request_id ): the plain key,
/// after wp_update_post() stores its wp_fast_hash() in post_password.
pub fn wp_generate_user_request_key<C: RestContext + wprs_options::transients::TransientContext>(
    ctx: &mut C,
    id: i64,
) -> Result<Vec<u8>, RestError> {
    require_unhooked(ctx, "random_password")?;
    let key = wprs_auth::pluggable::generate_password(20)
        .map_err(|_| RestError::Unsupported("random source".into()))?
        .into_bytes();
    let hash = wprs_auth::fast_hash::wp_fast_hash(&key);
    update_status(ctx, id, b"request-pending", Some(&hash))?;
    Ok(key)
}

/// privacy-tools.php::_wp_privacy_completed_request( $request_id ): false
/// for a missing request (the WP_Error), else the completed timestamp meta
/// and wp_update_post() to request-completed.
pub fn wp_privacy_completed_request<C: RestContext + wprs_options::transients::TransientContext>(
    ctx: &mut C,
    id: i64,
) -> Result<bool, RestError> {
    if get_user_request(ctx, id)?.is_none() {
        return Ok(false);
    }
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    update_post_meta(
        ctx,
        id,
        "_wp_user_request_completed_timestamp",
        now.to_string().as_bytes(),
    )?;
    update_status(ctx, id, b"request-completed", None)?;
    Ok(true)
}

/// wp_delete_post( $request_id, true ) for a user_request (the requests
/// tables' delete action): false when it is not one; refuses comments,
/// children, site-setting IDs and hooked delete actions, as the REST
/// delete does; then the meta, term relationships and row.
pub fn wp_delete_user_request<C: RestContext>(ctx: &mut C, id: i64) -> Result<bool, RestError> {
    let Some(post) = posts::get_post(ctx, id)? else {
        return Ok(false);
    };
    if field(&post, "post_type") != b"user_request" {
        return unsupported("deleting other post types from the privacy requests table");
    }
    for option in [
        "page_on_front",
        "page_for_posts",
        "wp_page_for_privacy_policy",
    ] {
        if wprs_options::get(ctx, option, None)?.to_int() == id {
            return unsupported("deleting site-setting pages");
        }
    }
    let prefix = ctx.table_prefix();
    let related = ctx.query_column(&format!(
        "SELECT ID FROM {prefix}posts WHERE post_parent = {id} UNION SELECT comment_ID FROM {prefix}comments WHERE comment_post_ID = {id} LIMIT 1"
    ))?;
    if !related.is_empty() {
        return unsupported("deleting privacy requests with children or comments");
    }
    for hook in [
        "pre_delete_post",
        "before_delete_post",
        "delete_post",
        "delete_post_user_request",
        "deleted_post",
        "deleted_post_user_request",
        "after_delete_post",
        "delete_postmeta",
        "deleted_postmeta",
        "delete_post_meta",
        "deleted_post_meta",
        "delete_term_relationships",
        "deleted_term_relationships",
        "clean_post_cache",
    ] {
        require_unhooked(ctx, hook)?;
    }
    crate::post_deletes::delete_rows(ctx, id)?;
    Ok(true)
}

/// privacy-tools.php::_wp_personal_data_cleanup_requests(): pending
/// requests whose post_modified is before ( now - DAY_IN_SECONDS ), in site
/// time as WP_Date_Query compares it, turn request-failed with an emptied
/// post_password (wp_update_post).
pub fn wp_personal_data_cleanup_requests<
    C: RestContext + wprs_options::transients::TransientContext,
>(
    ctx: &mut C,
) -> Result<(), RestError> {
    require_unhooked(ctx, "user_request_key_expiration")?;
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    let cutoff = site_time(ctx, now - 86_400)?;
    let prefix = ctx.table_prefix();
    let ids = ctx.query_column(&format!(
        "SELECT ID FROM {prefix}posts WHERE post_type = 'user_request' AND post_status = 'request-pending' AND post_modified < '{}' ORDER BY post_date DESC",
        String::from_utf8_lossy(&wprs_db::esc_sql(&cutoff))
    ))?;
    for id in ids {
        update_status(
            ctx,
            Value::String(id).to_int(),
            b"request-failed",
            Some(b""),
        )?;
    }
    Ok(())
}

/// (bool) get_post_meta( $request_id, '_wp_user_notified', true ).
pub fn user_request_user_notified<C: RestContext>(ctx: &mut C, id: i64) -> Result<bool, RestError> {
    Ok(meta_values(ctx, id, "_wp_user_notified")?
        .first()
        .is_some_and(|value| Value::String(value.clone()).to_bool()))
}

/// update_post_meta( $request_id, '_wp_user_notified', true ).
pub fn mark_user_request_user_notified<C: RestContext>(
    ctx: &mut C,
    id: i64,
) -> Result<(), RestError> {
    update_post_meta(ctx, id, "_wp_user_notified", b"1")
}
