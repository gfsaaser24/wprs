//! wp-includes/comment.php: `_wp_batch_update_comment_type` and
//! `_wp_check_for_scheduled_update_comment_type`, the cron job that gives
//! comments stored without a type the `comment` type.
use crate::Ctx;
use wprs_php::Value;

type Result<T> = std::result::Result<T, String>;

const LOCK: &str = "update_comment_type.lock";
const FINISHED: &str = "finished_updating_comment_type";
const HOOK: &str = "wp_update_comment_type_batch";

fn schedule(ctx: &mut Ctx, delay: i64) -> Result<()> {
    let at = wprs_auth::cookie::AuthContext::now(ctx) + delay;
    wprs_rest::cron::schedule_single_event(ctx, at, HOOK, &[]).map_err(|e| e.to_string())
}

/// `_wp_check_for_scheduled_update_comment_type()`.
pub(crate) fn check_for_scheduled_update_comment_type(ctx: &mut Ctx) -> Result<()> {
    let finished = wprs_options::get(ctx, FINISHED, None).map_err(|e| e.to_string())?;
    if !finished.to_bool() && crate::admin::cron::next_scheduled(ctx, HOOK)?.is_none() {
        schedule(ctx, 60)?;
    }
    Ok(())
}

/// `_wp_batch_update_comment_type()`.
pub(crate) fn batch_update_comment_type(ctx: &mut Ctx) -> Result<()> {
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    let prefix = ctx.database.prefix().to_string();
    // Try to lock.
    let lock_sql = format!(
        "INSERT IGNORE INTO `{prefix}options` ( `option_name`, `option_value`, `autoload` ) VALUES ('{LOCK}', '{now}', 'no') /* LOCK */"
    );
    let locked = ctx
        .database
        .execute(&mut ctx.connection, &lock_sql)
        .map_err(|e| e.to_string())?;
    if locked == 0 {
        let held = wprs_options::get(ctx, LOCK, None).map_err(|e| e.to_string())?;
        // Bail if the lock could not be created, or the existing one is valid.
        if !held.to_bool() || held.to_int() > now - 3600 {
            return schedule(ctx, 300);
        }
    }
    wprs_options::update(ctx, LOCK, Value::Int(now), &Value::Null).map_err(|e| e.to_string())?;
    let empty = wprs_query::QueryContext::query_column(
        ctx,
        &format!("SELECT comment_ID FROM {prefix}comments WHERE comment_type = '' LIMIT 1"),
    )
    .map_err(|e| e.to_string())?;
    if empty.is_empty() {
        wprs_options::update(ctx, FINISHED, Value::Bool(true), &Value::Null)
            .map_err(|e| e.to_string())?;
        wprs_options::delete(ctx, LOCK).map_err(|e| e.to_string())?;
        return Ok(());
    }
    // Empty comment type found: run this again.
    schedule(ctx, 120)?;
    let size = wprs_hooks::apply_filters(
        ctx,
        "wp_update_comment_type_batch_size",
        Value::Int(100),
        &[],
    )
    .to_int();
    let ids: Vec<Vec<u8>> = wprs_query::QueryContext::query_column(
        ctx,
        &format!(
            "SELECT comment_ID FROM {prefix}comments WHERE comment_type = '' ORDER BY comment_ID DESC LIMIT {size}"
        ),
    )
    .unwrap_or_default();
    if !ids.is_empty() {
        let list = ids
            .iter()
            .map(|id| String::from_utf8_lossy(id).into_owned())
            .collect::<Vec<_>>()
            .join(",");
        ctx.database
            .execute(
                &mut ctx.connection,
                &format!(
                    "UPDATE {prefix}comments SET comment_type = 'comment' WHERE comment_type = '' AND comment_ID IN ({list})"
                ),
            )
            .map_err(|e| e.to_string())?;
        let numbers: Vec<i64> = ids
            .iter()
            .filter_map(|id| String::from_utf8_lossy(id).parse().ok())
            .collect();
        wprs_query::cache::clean_comment_cache(ctx, &numbers);
    }
    wprs_options::delete(ctx, LOCK).map_err(|e| e.to_string())?;
    Ok(())
}

const SEEDED: [i64; 3] = [9101, 9102, 9103];

/// The oracle's `wprs_comment_type_batch( $scenario )` (theme:tags-comment-type):
/// puts the cron option, the two options and three seeded comments into the
/// state the scenario names, runs the function, reports what it left and
/// restores the options. Times are bucketed to ten seconds.
pub(crate) fn scenario(ctx: &mut Ctx, sc: &serde_json::Value) -> Result<serde_json::Value> {
    use serde_json::json;
    use wprs_php::{Key, PhpArray};
    let err = |e: wprs_options::OptionError| e.to_string();
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    let prefix = ctx.database.prefix().to_string();
    let saved_cron = wprs_options::get(ctx, "cron", None).map_err(err)?;
    let mut fresh = PhpArray::new();
    fresh.insert(Key::from_bytes(b"version".to_vec()), Value::Int(2));
    wprs_options::update(ctx, "cron", Value::Array(fresh), &Value::Bool(true)).map_err(err)?;
    let ids = SEEDED.map(|id| id.to_string()).join(",");
    let sql = |ctx: &mut Ctx, sql: String| -> Result<()> {
        ctx.database
            .execute(&mut ctx.connection, &sql)
            .map(|_| ())
            .map_err(|e| e.to_string())
    };
    sql(
        ctx,
        format!("UPDATE {prefix}comments SET comment_type = 'comment' WHERE comment_ID IN ({ids})"),
    )?;
    let empty = sc["empty"].as_u64().unwrap_or(0) as usize;
    if empty > 0 {
        let some = SEEDED[..empty.min(3)]
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(",");
        sql(
            ctx,
            format!("UPDATE {prefix}comments SET comment_type = '' WHERE comment_ID IN ({some})"),
        )?;
    }
    wprs_query::cache::clean_comment_cache(ctx, &SEEDED);
    wprs_options::delete(ctx, LOCK).map_err(err)?;
    wprs_options::delete(ctx, FINISHED).map_err(err)?;
    if let Some(age) = sc["lock"].as_i64() {
        // `lock_value` pins the stored value (0 is a falsy lock).
        let value = sc["lock_value"].as_i64().unwrap_or(now - age);
        wprs_options::update(ctx, LOCK, Value::Int(value), &Value::Null).map_err(err)?;
    }
    if sc["finished"].as_bool() == Some(true) {
        wprs_options::update(ctx, FINISHED, Value::Bool(true), &Value::Null).map_err(err)?;
    }
    if let Some(at) = sc["scheduled"].as_i64() {
        wprs_rest::cron::schedule_single_event(ctx, now + at, HOOK, &[])
            .map_err(|e| e.to_string())?;
    }
    let size = sc["size"].as_i64();
    if let Some(size) = size {
        use std::sync::Arc;
        ctx.hooks.add(
            "wp_update_comment_type_batch_size",
            "wprs_probe",
            10,
            wprs_hooks::Callback {
                function: Arc::new(move |_, _| Value::Int(size)),
                accepted_args: 1,
            },
        );
    }
    if sc["fn"].as_str() == Some("check") {
        check_for_scheduled_update_comment_type(ctx)?;
    } else {
        batch_update_comment_type(ctx)?;
    }
    let lock = !matches!(
        wprs_options::get(ctx, LOCK, None).map_err(err)?,
        Value::Bool(false)
    );
    let finished = wprs_options::get(ctx, FINISHED, None)
        .map_err(err)?
        .to_bool();
    let types = wprs_query::QueryContext::query_column(
        ctx,
        &format!(
            "SELECT comment_type FROM {prefix}comments WHERE comment_ID IN ({ids}) ORDER BY comment_ID"
        ),
    )
    .map_err(|e| e.to_string())?
    .iter()
    .map(|t| String::from_utf8_lossy(t).into_owned())
    .collect::<Vec<_>>();
    let after = wprs_auth::cookie::AuthContext::now(ctx);
    let next = crate::admin::cron::next_scheduled(ctx, HOOK)?
        .map(|at| (at - after + 3).div_euclid(10) * 10);
    let events = crate::admin::cron::cron_array(ctx)?
        .iter()
        .filter(|(_, hooks)| {
            matches!(hooks, Value::Array(h) if h.get(&Key::from_bytes(HOOK.as_bytes().to_vec())).is_some())
        })
        .count();
    if size.is_some() {
        ctx.hooks
            .remove("wp_update_comment_type_batch_size", "wprs_probe", 10);
    }
    wprs_options::delete(ctx, LOCK).map_err(err)?;
    wprs_options::delete(ctx, FINISHED).map_err(err)?;
    wprs_options::update(ctx, "cron", saved_cron, &Value::Bool(true)).map_err(err)?;
    Ok(json!({"lock": lock, "finished": finished, "types": types, "next": next, "events": events}))
}

/// WP_Comment::$post_fields.
const POST_FIELDS: [&str; 21] = [
    "post_author",
    "post_date",
    "post_date_gmt",
    "post_content",
    "post_title",
    "post_excerpt",
    "post_status",
    "comment_status",
    "ping_status",
    "post_name",
    "to_ping",
    "pinged",
    "post_modified",
    "post_modified_gmt",
    "post_content_filtered",
    "post_parent",
    "guid",
    "menu_order",
    "post_type",
    "post_mime_type",
    "comment_count",
];

/// The oracle's `wprs_wp_comment_magic( $id, $names )`: `WP_Comment::get_instance( $id )`
/// and, for each name, `isset( $comment->$name )` and `$comment->$name` through
/// `__isset()` and `__get()`.
pub(crate) fn wp_comment_magic(
    ctx: &mut Ctx,
    args: &[serde_json::Value],
) -> Result<serde_json::Value> {
    use serde_json::json;
    let id = match &args[0] {
        serde_json::Value::Number(n) => n.as_i64().unwrap_or(0),
        serde_json::Value::String(s) => Value::String(s.as_bytes().to_vec()).to_int(),
        _ => 0,
    };
    if id == 0 {
        return Ok(json!({"instance": false}));
    }
    let Some(comment) = wprs_query::cache::get_comment(ctx, id).map_err(|e| format!("{e:?}"))?
    else {
        return Ok(json!({"instance": false}));
    };
    let field = |row: &wprs_query::Row, name: &str| wprs_feeds::content::field(row, name);
    let post_id = Value::String(field(&comment, "comment_post_ID")).to_int();
    let post = if post_id != 0 {
        wprs_query::cache::get_post(ctx, post_id).map_err(|e| format!("{e:?}"))?
    } else {
        None
    };
    let mut props = serde_json::Map::new();
    for name in args[1]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| n.as_str())
    {
        let listed = POST_FIELDS.contains(&name) && post_id != 0;
        let value = match (&post, listed) {
            // sanitize_post() makes these two integers (WP_Post::get_instance).
            (Some(post), true) if matches!(name, "post_parent" | "menu_order") => {
                json!(Value::String(field(post, name)).to_int())
            }
            (Some(post), true) => json!(String::from_utf8_lossy(&field(post, name))),
            _ => serde_json::Value::Null,
        };
        props.insert(
            name.to_owned(),
            json!({"isset": listed && post.is_some(), "get": value}),
        );
    }
    Ok(json!({
        "instance": {
            "comment_ID": String::from_utf8_lossy(&field(&comment, "comment_ID")),
            "comment_post_ID": String::from_utf8_lossy(&field(&comment, "comment_post_ID")),
        },
        "props": props,
    }))
}
