//! wp-includes/cron.php: the single-event scheduling used by post status
//! transitions (wp_schedule_single_event, wp_clear_scheduled_hook,
//! wp_next_scheduled), with the `cron` option's version-2 array layout.
use crate::{RestContext, RestError, unsupported};
use wprs_php::{Key, PhpArray, Value};

/// md5( serialize( $args ) ) for the argument lists core schedules: `[]` and
/// `[ $post_id ]`.
fn args_key(args: &[i64]) -> String {
    let mut serialized = format!("a:{}:{{", args.len());
    for (index, value) in args.iter().enumerate() {
        serialized.push_str(&format!("i:{index};i:{value};"));
    }
    serialized.push('}');
    wprs_php::functions::md5_hex(serialized.as_bytes())
}

fn args_value(args: &[i64]) -> Value {
    let mut array = PhpArray::new();
    for (index, value) in args.iter().enumerate() {
        array.insert(Key::Int(index as i64), Value::Int(*value));
    }
    Value::Array(array)
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

/// _get_cron_array(): the option without its `version` entry.
fn get_cron_array<C: RestContext>(ctx: &mut C) -> Result<Vec<(i64, PhpArray)>, RestError> {
    let Value::Array(cron) = wprs_options::get(ctx, "cron", None)? else {
        return Ok(Vec::new());
    };
    if !matches!(cron.get(&key("version")), Some(Value::Int(2))) {
        return unsupported("cron arrays before version 2");
    }
    let mut events = Vec::new();
    for (timestamp, hooks) in cron.iter() {
        match (timestamp, hooks) {
            (Key::String(name), _) if name == b"version" => {}
            (Key::Int(timestamp), Value::Array(hooks)) => events.push((*timestamp, hooks.clone())),
            _ => return unsupported("cron entries outside integer timestamps"),
        }
    }
    Ok(events)
}

/// _set_cron_array(): adds `version` and saves with autoload on.
fn set_cron_array<C: RestContext>(
    ctx: &mut C,
    events: Vec<(i64, PhpArray)>,
) -> Result<(), RestError> {
    let mut cron = PhpArray::new();
    for (timestamp, hooks) in events {
        cron.insert(Key::Int(timestamp), Value::Array(hooks));
    }
    cron.insert(key("version"), Value::Int(2));
    wprs_options::update(ctx, "cron", Value::Array(cron), &Value::Bool(true))?;
    Ok(())
}

fn require_unfiltered<C: RestContext>(ctx: &mut C, names: &[&str]) -> Result<(), RestError> {
    for name in names {
        crate::require_unhooked(ctx, name)?;
    }
    Ok(())
}

/// wp_next_scheduled( $hook, $args ): whether any event exists.
pub(crate) fn next_scheduled<C: RestContext>(
    ctx: &mut C,
    hook: &str,
    args: &[i64],
) -> Result<bool, RestError> {
    require_unfiltered(ctx, &["pre_get_scheduled_event", "get_scheduled_event"])?;
    let event_key = key(&args_key(args));
    Ok(get_cron_array(ctx)?.iter().any(|(_, hooks)| {
        matches!(hooks.get(&key(hook)), Some(Value::Array(events)) if events.get(&event_key).is_some())
    }))
}

/// wp_schedule_single_event( $timestamp, $hook, $args ).
pub fn schedule_single_event<C: RestContext>(
    ctx: &mut C,
    timestamp: i64,
    hook: &str,
    args: &[i64],
) -> Result<(), RestError> {
    if timestamp <= 0 {
        return unsupported("cron events with an invalid timestamp");
    }
    require_unfiltered(ctx, &["pre_schedule_event", "schedule_event"])?;
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    let mut events = get_cron_array(ctx)?;
    let event_key = args_key(args);
    let minute = 60;
    let min = if timestamp < now + 10 * minute {
        0
    } else {
        timestamp - 10 * minute
    };
    let max = if timestamp < now {
        now + 10 * minute
    } else {
        timestamp + 10 * minute
    };
    for (event_timestamp, hooks) in &events {
        if *event_timestamp < min {
            continue;
        }
        if *event_timestamp > max {
            break;
        }
        if matches!(hooks.get(&key(hook)), Some(Value::Array(found)) if found.get(&key(&event_key)).is_some())
        {
            // A duplicate within ten minutes is not scheduled.
            return Ok(());
        }
    }
    let mut event = PhpArray::new();
    event.insert(key("schedule"), Value::Bool(false));
    event.insert(key("args"), args_value(args));
    match events.iter_mut().find(|(at, _)| *at == timestamp) {
        Some((_, hooks)) => {
            let mut found = match hooks.get(&key(hook)) {
                Some(Value::Array(found)) => found.clone(),
                _ => PhpArray::new(),
            };
            found.insert(key(&event_key), Value::Array(event));
            hooks.insert(key(hook), Value::Array(found));
        }
        None => {
            let mut found = PhpArray::new();
            found.insert(key(&event_key), Value::Array(event));
            let mut hooks = PhpArray::new();
            hooks.insert(key(hook), Value::Array(found));
            events.push((timestamp, hooks));
        }
    }
    // uksort( $crons, 'strnatcasecmp' ) over positive integer timestamps.
    events.sort_by_key(|(at, _)| *at);
    set_cron_array(ctx, events)
}

/// wp_clear_scheduled_hook( $hook, $args ): unschedules each matching event,
/// saving the option once per removed event as wp_unschedule_event does.
pub(crate) fn clear_scheduled_hook<C: RestContext>(
    ctx: &mut C,
    hook: &str,
    args: &[i64],
) -> Result<(), RestError> {
    require_unfiltered(ctx, &["pre_clear_scheduled_hook", "pre_unschedule_event"])?;
    let event_key = key(&args_key(args));
    let timestamps: Vec<i64> = get_cron_array(ctx)?
        .iter()
        .filter(|(_, hooks)| {
            matches!(hooks.get(&key(hook)), Some(Value::Array(events)) if events.get(&event_key).is_some())
        })
        .map(|(at, _)| *at)
        .collect();
    for timestamp in timestamps {
        let mut events = get_cron_array(ctx)?;
        if let Some(position) = events.iter().position(|(at, _)| *at == timestamp) {
            let hooks = &mut events[position].1;
            if let Some(Value::Array(found)) = hooks.get_mut(&key(hook)) {
                found.remove(&event_key);
                if found.is_empty() {
                    hooks.remove(&key(hook));
                }
            }
            if hooks.is_empty() {
                events.remove(position);
            }
        }
        set_cron_array(ctx, events)?;
    }
    Ok(())
}

/// serialize() for the argument values cron events carry: null, booleans,
/// integers, strings and arrays of them.
fn serialize_into(value: &Value, out: &mut Vec<u8>) -> Result<(), RestError> {
    match value {
        Value::Null => out.extend_from_slice(b"N;"),
        Value::Bool(b) => out.extend_from_slice(if *b { b"b:1;" } else { b"b:0;" }),
        Value::Int(n) => out.extend_from_slice(format!("i:{n};").as_bytes()),
        Value::String(s) => {
            out.extend_from_slice(format!("s:{}:\"", s.len()).as_bytes());
            out.extend_from_slice(s);
            out.extend_from_slice(b"\";");
        }
        Value::Array(array) => {
            out.extend_from_slice(format!("a:{}:{{", array.iter().count()).as_bytes());
            for (k, v) in array.iter() {
                match k {
                    Key::Int(n) => out.extend_from_slice(format!("i:{n};").as_bytes()),
                    Key::String(s) => serialize_into(&Value::String(s.clone()), out)?,
                }
                serialize_into(v, out)?;
            }
            out.push(b'}');
        }
        Value::Float(_) | Value::Object { .. } => {
            return unsupported("cron event arguments holding floats or objects");
        }
    }
    Ok(())
}

/// md5( serialize( $args ) ).
fn value_args_key(args: &Value) -> Result<String, RestError> {
    let mut serialized = Vec::new();
    serialize_into(args, &mut serialized)?;
    Ok(wprs_php::functions::md5_hex(&serialized))
}

/// wp_get_schedules() without cron_schedules callbacks.
fn schedule_interval(recurrence: &Value) -> Option<i64> {
    match recurrence {
        Value::String(name) => match name.as_slice() {
            b"hourly" => Some(3600),
            b"twicedaily" => Some(43200),
            b"daily" => Some(86400),
            b"weekly" => Some(604_800),
            _ => None,
        },
        _ => None,
    }
}

/// wp_schedule_event( $timestamp, $recurrence, $hook, $args ).
fn schedule_event<C: RestContext>(
    ctx: &mut C,
    timestamp: i64,
    recurrence: &Value,
    hook: &str,
    args: &Value,
) -> Result<(), RestError> {
    if timestamp <= 0 {
        return Ok(());
    }
    let Some(interval) = schedule_interval(recurrence) else {
        return Ok(());
    };
    require_unfiltered(ctx, &["pre_schedule_event", "schedule_event"])?;
    let event_key = value_args_key(args)?;
    let mut events = get_cron_array(ctx)?;
    let mut entry = PhpArray::new();
    entry.insert(key("schedule"), recurrence.clone());
    entry.insert(key("args"), args.clone());
    entry.insert(key("interval"), Value::Int(interval));
    match events.iter_mut().find(|(at, _)| *at == timestamp) {
        Some((_, hooks)) => {
            let mut found = match hooks.get(&key(hook)) {
                Some(Value::Array(found)) => found.clone(),
                _ => PhpArray::new(),
            };
            found.insert(key(&event_key), Value::Array(entry));
            hooks.insert(key(hook), Value::Array(found));
        }
        None => {
            let mut found = PhpArray::new();
            found.insert(key(&event_key), Value::Array(entry));
            let mut hooks = PhpArray::new();
            hooks.insert(key(hook), Value::Array(found));
            events.push((timestamp, hooks));
        }
    }
    // uksort( $crons, 'strnatcasecmp' ) over positive integer timestamps.
    events.sort_by_key(|(at, _)| *at);
    set_cron_array(ctx, events)
}

/// wp_reschedule_event( $timestamp, $recurrence, $hook, $args ). The stored
/// interval of an unknown schedule only avoids the invalid_schedule error:
/// wp_schedule_event then refuses the unknown recurrence, so nothing is saved.
fn reschedule_event<C: RestContext>(
    ctx: &mut C,
    timestamp: i64,
    recurrence: &Value,
    hook: &str,
    args: &Value,
    now: i64,
) -> Result<(), RestError> {
    if timestamp <= 0 {
        return Ok(());
    }
    require_unfiltered(ctx, &["cron_schedules", "pre_reschedule_event"])?;
    let Some(interval) = schedule_interval(recurrence) else {
        require_unfiltered(ctx, &["pre_get_scheduled_event", "get_scheduled_event"])?;
        return Ok(());
    };
    let next = if timestamp >= now {
        now + interval
    } else {
        now + (interval - ((now - timestamp) % interval))
    };
    schedule_event(ctx, next, recurrence, hook, args)
}

/// wp_unschedule_event( $timestamp, $hook, $args ).
fn unschedule_event<C: RestContext>(
    ctx: &mut C,
    timestamp: i64,
    hook: &str,
    args: &Value,
) -> Result<(), RestError> {
    if timestamp <= 0 {
        return Ok(());
    }
    require_unfiltered(ctx, &["pre_unschedule_event"])?;
    let event_key = key(&value_args_key(args)?);
    let mut events = get_cron_array(ctx)?;
    if let Some(position) = events.iter().position(|(at, _)| *at == timestamp) {
        let hooks = &mut events[position].1;
        let emptied = match hooks.get_mut(&key(hook)) {
            Some(Value::Array(found)) => {
                found.remove(&event_key);
                found.is_empty()
            }
            Some(other) => !other.to_bool(),
            None => false,
        };
        if emptied {
            hooks.remove(&key(hook));
        }
        if hooks.is_empty() {
            events.remove(position);
        }
    }
    set_cron_array(ctx, events)
}

/// Due-event callbacks the port runs natively.
const PORTED_HOOKS: &[&str] = &[
    "publish_future_post",
    "delete_expired_transients",
    "wp_scheduled_delete",
    "wp_scheduled_auto_draft_delete",
    "recovery_mode_clean_expired_keys",
    "wp_privacy_delete_old_export_files",
    "wp_privacy_personal_data_cleanup_requests",
    "wp_site_health_scheduled_check",
    "wp_update_comment_type_batch",
    "wp_split_shared_term_batch",
    "wp_update_user_counts",
    "do_pings",
    "importer_scheduled_cleanup",
    "upgrader_scheduled_cleanup",
    "wp_delete_temp_updater_backups",
];

/// Update checks and automatic updates are removed (SPEC §6.21): their
/// events, scheduled by an imported or pre-existing site, run with no
/// callbacks and are rescheduled or unscheduled as usual.
const REMOVED_HOOKS: &[&str] = &[
    "wp_version_check",
    "wp_update_plugins",
    "wp_update_themes",
    "wp_maybe_auto_update",
];

/// WP_CRON_LOCK_TIMEOUT.
const LOCK_TIMEOUT: f64 = 60.0;

fn first_arg(args: &Value) -> Option<&Value> {
    match args {
        Value::Array(array) => array.iter().next().map(|(_, v)| v),
        _ => None,
    }
}

/// get_post( $post ) for the publish_future_post argument: the post ID, or
/// None where get_post() finds nothing.
fn future_post_id(args: &Value) -> Result<Option<i64>, RestError> {
    match first_arg(args) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Int(id)) => Ok(Some(*id)),
        Some(Value::String(text)) if !text.is_empty() && text.iter().all(u8::is_ascii_digit) => {
            Ok(Some(Value::String(text.clone()).to_int()))
        }
        Some(_) => unsupported("publish_future_post with a non-integer argument"),
    }
}

/// Check for pending pingback, trackback and enclosure cases whose
/// network and metadata behavior still require a port.
fn check_do_pings<C: RestContext>(ctx: &mut C) -> Result<(), RestError> {
    require_unfiltered(
        ctx,
        &["do_all_pings", "wp_should_disable_pings_for_environment"],
    )?;
    if std::env::var_os("WP_ENVIRONMENT_TYPE").is_some() {
        return unsupported("WP_ENVIRONMENT_TYPE from the environment");
    }
    let prefix = ctx.table_prefix();
    if !ctx
        .query_column(&format!(
            "SELECT pm.meta_id FROM {prefix}postmeta AS pm INNER JOIN {prefix}posts AS p ON p.ID = pm.post_id WHERE pm.meta_key = '_trackbackme' AND p.post_status = 'publish' LIMIT 1"
        ))?
        .is_empty()
    {
        return unsupported("do_all_pings with pending _trackbackme");
    }
    // pingback() and do_enclose() reach out only for links in the content.
    for content in ctx.query_column(&format!(
        "SELECT DISTINCT p.post_content FROM {prefix}postmeta AS pm INNER JOIN {prefix}posts AS p ON p.ID = pm.post_id WHERE pm.meta_key IN ('_pingme', '_encloseme') AND p.post_status = 'publish'"
    ))? {
        if content.windows(2).any(|w| w == b"//") {
            return unsupported("do_all_pings for posts whose content has links");
        }
    }
    // do_enclose() on a link-free post only drops stored enclosures the
    // content no longer names (no fetch); get_enclosed() explodes each value,
    // which a serialized (array) value would make fatal.
    for value in ctx.query_column(&format!(
        "SELECT e.meta_value FROM {prefix}postmeta AS pm INNER JOIN {prefix}posts AS p ON p.ID = pm.post_id INNER JOIN {prefix}postmeta AS e ON e.post_id = pm.post_id WHERE pm.meta_key = '_encloseme' AND p.post_status = 'publish' AND e.meta_key = 'enclosure'"
    ))? {
        if wprs_php::storage::is_serialized(&value, true) {
            return unsupported("do_enclose with serialized enclosure meta");
        }
        if std::str::from_utf8(&value).is_err() {
            return unsupported("do_enclose with non-UTF-8 enclosure meta");
        }
    }
    if !matches!(
        wprs_options::get(ctx, "ping_sites", None)?,
        Value::Null | Value::Bool(false) | Value::String(_)
    ) {
        return unsupported("generic_ping with non-string ping_sites");
    }
    require_unfiltered(
        ctx,
        &[
            "delete_post_metadata",
            "delete_post_meta",
            "deleted_post_meta",
            "get_enclosed",
            "enclosure_links",
        ],
    )?;
    Ok(())
}

/// do_all_pingbacks() and do_all_enclosures(): each published post flagged
/// `_pingme` / `_encloseme` loses the flag (check_do_pings has already
/// refused content that would send a ping or fetch an enclosure).
fn do_all_pingbacks_and_enclosures<C: RestContext>(ctx: &mut C) -> Result<(), RestError> {
    let prefix = ctx.table_prefix();
    let enclose: Vec<Vec<u8>> = ctx.query_column(&format!(
        "SELECT DISTINCT pm.post_id FROM {prefix}postmeta AS pm INNER JOIN {prefix}posts AS p ON p.ID = pm.post_id WHERE pm.meta_key = '_encloseme' AND p.post_status = 'publish' ORDER BY pm.post_id"
    ))?;
    for key in ["_pingme", "_encloseme"] {
        ctx.query_column(&format!(
            "DELETE pm FROM {prefix}postmeta AS pm INNER JOIN {prefix}posts AS p ON p.ID = pm.post_id WHERE pm.meta_key = '{key}' AND p.post_status = 'publish'"
        ))?;
    }
    for id in enclose {
        let id = String::from_utf8_lossy(&id).into_owned();
        do_enclose_unlinked(ctx, &prefix, &id)?;
    }
    Ok(())
}

/// do_enclose(null, $post) for a post check_do_pings has cleared: every
/// enclosure whose URL (get_enclosed: trimmed first line) is not among
/// wp_extract_urls(content) loses its meta rows (`meta_value LIKE url%`).
/// Additions would need wp_get_http_headers on an absolute URL, which the
/// content cannot hold here.
fn do_enclose_unlinked<C: RestContext>(
    ctx: &mut C,
    prefix: &str,
    id: &str,
) -> Result<(), RestError> {
    let content = ctx
        .query_column(&format!(
            "SELECT post_content FROM {prefix}posts WHERE ID = {id}"
        ))?
        .into_iter()
        .next()
        .unwrap_or_default();
    let links = wprs_formatting::query_arg::wp_extract_urls(&content);
    let pung: Vec<Vec<u8>> = ctx
        .query_column(&format!(
            "SELECT meta_value FROM {prefix}postmeta WHERE post_id = {id} AND meta_key = 'enclosure' ORDER BY meta_id"
        ))?
        .into_iter()
        .map(|value| {
            let first = value.split(|&b| b == b'\n').next().unwrap_or_default();
            php_trim(first).to_vec()
        })
        .collect();
    for link in pung {
        if links.contains(&link) {
            continue;
        }
        let mut like = Vec::with_capacity(link.len() + 1);
        for &c in &link {
            if matches!(c, b'_' | b'%' | b'\\') {
                like.push(b'\\');
            }
            like.push(c);
        }
        like.push(b'%');
        let Ok(like) = String::from_utf8(wprs_db::esc_sql(&like)) else {
            return unsupported("do_enclose with non-UTF-8 enclosure meta");
        };
        ctx.query_column(&format!(
            "DELETE FROM {prefix}postmeta WHERE post_id = {id} AND meta_key = 'enclosure' AND meta_value LIKE '{like}'"
        ))?;
    }
    Ok(())
}

/// PHP trim() with its default character list.
fn php_trim(bytes: &[u8]) -> &[u8] {
    let ws = |c: &u8| matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0b);
    let start = bytes.iter().position(|c| !ws(c)).unwrap_or(bytes.len());
    let end = bytes.iter().rposition(|c| !ws(c)).map_or(start, |i| i + 1);
    &bytes[start..end]
}

/// Check one due event before rescheduling or unscheduling it. A callback
/// outside the port stays in the queue while other jobs continue.
fn check_ready_event<C: RestContext>(
    ctx: &mut C,
    name: &str,
    args: &Value,
) -> Result<(), RestError> {
    crate::require_unhooked(ctx, name)?;
    if !PORTED_HOOKS.contains(&name)
        && !REMOVED_HOOKS.contains(&name)
        && crate::cron_core_hooks::CORE_HOOKED.contains(&name)
    {
        return unsupported(format!("the {name} cron event"));
    }
    value_args_key(args)?;
    match name {
        "publish_future_post" => {
            if let Some(id) = future_post_id(args)?
                && let Some(post) = crate::posts::get_post(ctx, id)?
            {
                let ty = crate::post_writes::field(&post, "post_type");
                if !matches!(ty.as_slice(), b"post" | b"page") {
                    return unsupported("publishing scheduled posts of other types");
                }
            }
        }
        "wp_scheduled_delete" => scheduled_delete(ctx, false)?,
        "wp_scheduled_auto_draft_delete" => delete_auto_drafts(ctx, false)?,
        "recovery_mode_clean_expired_keys" => clean_recovery_keys(ctx, false)?,
        "wp_privacy_delete_old_export_files" => delete_old_export_files(ctx, false)?,
        "wp_privacy_personal_data_cleanup_requests" => {
            crate::require_unhooked(ctx, "user_request_key_expiration")?;
        }
        "wp_site_health_scheduled_check" => {
            ctx.site_health_scheduled_check(false)
                .map_err(RestError::Unsupported)?;
        }
        "wp_update_comment_type_batch" => {
            crate::require_unhooked(ctx, "wp_update_comment_type_batch_size")?;
            crate::require_unhooked(ctx, "clean_comment_cache")?;
        }
        "wp_split_shared_term_batch" => {
            require_unfiltered(
                ctx,
                &[
                    "split_shared_term",
                    "clean_term_cache",
                    "clean_taxonomy_cache",
                ],
            )?;
        }
        "do_pings" => check_do_pings(ctx)?,
        "importer_scheduled_cleanup" | "upgrader_scheduled_cleanup" => {
            if let Some(id) = scheduled_attachment_id(ctx, args)? {
                crate::media_writes::wp_delete_attachment_check(ctx, id)?;
            }
        }
        "wp_delete_temp_updater_backups" => {
            delete_temp_updater_backups(ctx, 0, false)?;
        }
        _ => {}
    }
    Ok(())
}

fn post_type_of(post: &wprs_query::Row) -> Result<&'static crate::posts::PostType, RestError> {
    match crate::post_writes::field(post, "post_type").as_slice() {
        b"post" => Ok(&crate::posts::POST),
        b"page" => Ok(&crate::posts::PAGE),
        _ => unsupported("cron deletion of other post types"),
    }
}

/// delete_{post,comment}_meta( $id, $key ) for every row of the key.
fn delete_meta<C: RestContext>(
    ctx: &mut C,
    kind: &str,
    id: i64,
    meta_key: &str,
) -> Result<(), RestError> {
    for hook in [
        format!("delete_{kind}_metadata"),
        format!("delete_{kind}_meta"),
        format!("deleted_{kind}_meta"),
    ] {
        crate::require_unhooked(ctx, &hook)?;
    }
    let prefix = ctx.table_prefix();
    let column = if kind == "post" {
        "post_id"
    } else {
        "comment_id"
    };
    ctx.query_column(&format!(
        "DELETE FROM {prefix}{kind}meta WHERE {column} = {id} AND meta_key = '{meta_key}'"
    ))?;
    Ok(())
}

/// wp_scheduled_delete(). With `run` false it only refuses what it cannot do,
/// so a refusal comes before any write.
fn scheduled_delete<C: RestContext>(ctx: &mut C, run: bool) -> Result<(), RestError> {
    if ctx.unported_write_constant().is_some() {
        return unsupported("wp_scheduled_delete with a configured trash constant");
    }
    let before = wprs_auth::cookie::AuthContext::now(ctx) - 30 * 86400;
    let prefix = ctx.table_prefix();
    let posts = ctx.query_column(&format!(
        "SELECT post_id FROM {prefix}postmeta WHERE meta_key = '_wp_trash_meta_time' AND meta_value < {before}"
    ))?;
    for id in posts {
        let id = Value::String(id).to_int();
        if id == 0 {
            continue;
        }
        match crate::posts::get_post(ctx, id)? {
            Some(post) if crate::post_writes::field(&post, "post_status") == b"trash" => {
                let ty = post_type_of(&post)?;
                crate::post_deletes::delete_checks(ctx, ty, id, b"trash")?;
                if run {
                    crate::post_deletes::delete_rows(ctx, id)?;
                }
            }
            _ => {
                if run {
                    delete_meta(ctx, "post", id, "_wp_trash_meta_status")?;
                    delete_meta(ctx, "post", id, "_wp_trash_meta_time")?;
                }
            }
        }
    }
    let comments = ctx.query_column(&format!(
        "SELECT comment_id FROM {prefix}commentmeta WHERE meta_key = '_wp_trash_meta_time' AND meta_value < {before}"
    ))?;
    for id in comments {
        let id = Value::String(id).to_int();
        if id == 0 {
            continue;
        }
        let comment = ctx
            .query_rows(&format!(
                "SELECT * FROM {prefix}comments WHERE comment_ID = {id}"
            ))?
            .into_iter()
            .next();
        match comment {
            Some(comment)
                if crate::post_writes::field(&comment, "comment_approved") == b"trash" =>
            {
                // wp_delete_comment( $comment ): already in the trash, so deleted.
                crate::comment_deletes::delete_checks(ctx, &comment)?;
                if run {
                    crate::comment_deletes::delete_comment(ctx, id, true)?;
                }
            }
            _ => {
                if run {
                    delete_meta(ctx, "comment", id, "_wp_trash_meta_time")?;
                    delete_meta(ctx, "comment", id, "_wp_trash_meta_status")?;
                }
            }
        }
    }
    Ok(())
}

/// wp_delete_auto_drafts(): force-deletes auto-drafts older than a week.
fn delete_auto_drafts<C: RestContext>(ctx: &mut C, run: bool) -> Result<(), RestError> {
    let prefix = ctx.table_prefix();
    let ids = ctx.query_column(&format!(
        "SELECT ID FROM {prefix}posts WHERE post_status = 'auto-draft' AND DATE_SUB( NOW(), INTERVAL 7 DAY ) > post_date"
    ))?;
    for id in ids {
        let id = Value::String(id).to_int();
        let Some(post) = crate::posts::get_post(ctx, id)? else {
            continue;
        };
        let ty = post_type_of(&post)?;
        let status = crate::post_writes::field(&post, "post_status");
        crate::post_deletes::delete_checks(ctx, ty, id, &status)?;
        if run {
            crate::post_deletes::delete_rows(ctx, id)?;
        }
    }
    Ok(())
}

/// WP_Recovery_Mode::clean_expired_keys(): drops `recovery_keys` records
/// older than the link TTL (one day without filters) and saves the rest with
/// autoload off, which adds the option when it was missing.
fn clean_recovery_keys<C: RestContext>(ctx: &mut C, run: bool) -> Result<(), RestError> {
    require_unfiltered(
        ctx,
        &[
            "recovery_mode_email_rate_limit",
            "recovery_mode_email_link_ttl",
        ],
    )?;
    let ttl = 86400;
    // (array) get_option( 'recovery_keys', array() ).
    let records =
        match wprs_options::get(ctx, "recovery_keys", Some(Value::Array(PhpArray::new())))? {
            Value::Array(records) => records,
            Value::Null => PhpArray::new(),
            _ => return unsupported("a scalar recovery_keys option"),
        };
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    let mut kept = PhpArray::new();
    for (name, record) in records.iter() {
        let Value::Array(record) = record else {
            return unsupported("recovery_keys records that are not arrays");
        };
        let created = match record.get(&key("created_at")) {
            None | Some(Value::Null) => None,
            Some(Value::Int(n)) => Some(*n),
            Some(_) => return unsupported("non-integer recovery key timestamps"),
        };
        if created.is_some_and(|created| now <= created + ttl) {
            kept.insert(name.clone(), Value::Array(record.clone()));
        }
    }
    if run {
        wprs_options::update(
            ctx,
            "recovery_keys",
            Value::Array(kept),
            &Value::Bool(false),
        )?;
    }
    Ok(())
}

/// list_files( $folder, $levels, $exclusions, false ) from wp-admin/includes/file.php.
fn list_files(
    folder: &std::path::Path,
    levels: usize,
    exclusions: &[&str],
) -> Vec<std::path::PathBuf> {
    if levels == 0 {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if name_str.starts_with('.') || exclusions.contains(&name_str) {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            let sub = list_files(&path, levels - 1, &[]);
            if !sub.is_empty() {
                files.extend(sub);
            }
        } else {
            files.push(path);
        }
    }
    files
}

/// wp_privacy_delete_old_export_files(): deletes export files older than
/// `wp_privacy_export_expiration` (3 days), skipping `index.php` and hidden files.
fn delete_old_export_files<C: RestContext>(ctx: &mut C, run: bool) -> Result<(), RestError> {
    require_unfiltered(
        ctx,
        &[
            "wp_privacy_exports_dir",
            "upload_dir",
            "wp_privacy_export_expiration",
        ],
    )?;
    let Some(basedir) = ctx.uploads_basedir() else {
        return unsupported("wp_privacy_delete_old_export_files without an uploads directory");
    };
    let exports_dir = basedir.join("wp-personal-data-exports");
    if !exports_dir.is_dir() {
        return Ok(());
    }
    if !run {
        return Ok(());
    }
    const EXPIRATION: i64 = 3 * 86_400;
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    for export_file in list_files(&exports_dir, 100, &["index.php"]) {
        let Ok(meta) = std::fs::metadata(&export_file) else {
            continue;
        };
        let Ok(modified) = meta.modified() else {
            continue;
        };
        let Ok(mtime) = modified.duration_since(std::time::UNIX_EPOCH) else {
            continue;
        };
        let file_age_in_seconds = now - mtime.as_secs() as i64;
        if EXPIRATION < file_age_in_seconds {
            let _ = std::fs::remove_file(&export_file);
        }
    }
    Ok(())
}

/// _get_cron_lock(): the raw `_transient_doing_cron` row, or 0.
fn cron_lock<C: RestContext>(ctx: &mut C) -> Result<Option<Vec<u8>>, RestError> {
    if ctx.option_flags().external_cache {
        return unsupported("the cron lock with an external object cache");
    }
    Ok(ctx.option_value(b"_transient_doing_cron")?)
}

/// PHP's float conversion of a numeric-leading string.
fn leading_float(text: &[u8]) -> f64 {
    let text = text.trim_ascii_start();
    let mut end = 0;
    let mut seen_dot = false;
    let mut seen_exp = false;
    while end < text.len() {
        let c = text[end];
        if c.is_ascii_digit() || (end == 0 && (c == b'-' || c == b'+')) {
        } else if c == b'.' && !seen_dot && !seen_exp {
            seen_dot = true;
        } else if (c == b'e' || c == b'E') && !seen_exp && end > 0 {
            seen_exp = true;
        } else {
            break;
        }
        end += 1;
    }
    std::str::from_utf8(&text[..end])
        .ok()
        .and_then(|s| s.trim_end_matches(['e', 'E', '+', '-']).parse().ok())
        .unwrap_or(0.0)
}

/// wp-cron.php after wp-load.php: runs the due events under the
/// `doing_cron` lock. `doing_wp_cron` is `$_GET['doing_wp_cron']` and
/// `microtime` the request's microtime( true ).
pub fn wp_cron<C: RestContext + wprs_options::transients::TransientCleanupContext>(
    ctx: &mut C,
    doing_wp_cron: Option<&Value>,
    microtime: f64,
) -> Result<(), RestError> {
    // wp_get_ready_cron_jobs().
    require_unfiltered(ctx, &["pre_get_ready_cron_jobs"])?;
    let mut ready = Vec::new();
    for (timestamp, hooks) in get_cron_array(ctx)? {
        if (timestamp as f64) > microtime {
            break;
        }
        for (hook, events) in hooks.iter() {
            let Key::String(hook) = hook else {
                return unsupported("cron hooks with integer names");
            };
            let hook = std::str::from_utf8(hook)
                .map_err(|_| RestError::Unsupported("non-UTF-8 cron hooks".into()))?;
            let Value::Array(events) = events else {
                return unsupported("malformed cron hook entries");
            };
            for (_, event) in events.iter() {
                let Value::Array(event) = event else {
                    return unsupported("malformed cron events");
                };
                let Some(args @ Value::Array(_)) = event.get(&key("args")) else {
                    return unsupported("cron events without an argument array");
                };
                let schedule = event.get(&key("schedule")).cloned().unwrap_or(Value::Null);
                ready.push((timestamp, hook.to_owned(), schedule, args.clone()));
            }
        }
    }
    if ready.is_empty() {
        return Ok(());
    }
    let gmt_time = microtime;
    let mut transient = wprs_options::transients::get(ctx, "doing_cron")?;
    let doing: Value = match doing_wp_cron {
        Some(value) if value.to_bool() => value.clone(),
        _ => {
            if transient.to_bool() {
                let held = match &transient {
                    Value::String(text) => leading_float(text),
                    Value::Int(n) => *n as f64,
                    Value::Float(f) => *f,
                    Value::Bool(true) => 1.0,
                    _ => return unsupported("a non-scalar doing_cron transient"),
                };
                if held + LOCK_TIMEOUT > gmt_time {
                    return Ok(());
                }
            }
            let value = Value::String(format!("{microtime:.22}").into_bytes());
            transient = value.clone();
            wprs_options::transients::set(ctx, "doing_cron", value.clone(), &Value::Int(0))?;
            value
        }
    };
    // $doing_cron_transient !== $doing_wp_cron.
    if transient != doing {
        return Ok(());
    }
    let Value::String(doing_bytes) = &doing else {
        return unsupported("an array doing_wp_cron argument");
    };
    let doing_bytes = doing_bytes.clone();
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    for (timestamp, hook, schedule, args) in ready {
        match check_ready_event(ctx, &hook, &args) {
            Ok(()) => {}
            Err(RestError::Unsupported(reason)) => {
                tracing::warn!(
                    hook,
                    timestamp,
                    reason,
                    "Unsupported cron event left queued"
                );
                continue;
            }
            Err(error) => return Err(error),
        }
        if schedule.to_bool() {
            // An error is only logged (cron_reschedule_event_error).
            reschedule_event(ctx, timestamp, &schedule, &hook, &args, now)?;
        }
        unschedule_event(ctx, timestamp, &hook, &args)?;
        run_event(ctx, &hook, &args, now)?;
        if cron_lock(ctx)?.as_deref() != Some(doing_bytes.as_slice()) {
            return Ok(());
        }
    }
    if cron_lock(ctx)?.as_deref() == Some(doing_bytes.as_slice()) {
        wprs_options::transients::delete(ctx, "doing_cron")?;
    }
    Ok(())
}

/// do_action_ref_array( $hook, $args ) with the core callbacks ported.
fn run_event<C: RestContext + wprs_options::transients::TransientCleanupContext>(
    ctx: &mut C,
    hook: &str,
    args: &Value,
    now: i64,
) -> Result<(), RestError> {
    match hook {
        "publish_future_post" => {
            if let Some(id) = future_post_id(args)? {
                crate::post_save::check_and_publish_future_post(ctx, id)?;
            }
        }
        "delete_expired_transients" => {
            let force_db = first_arg(args).is_some_and(Value::to_bool);
            wprs_options::transients::delete_expired(ctx, force_db)?;
        }
        "wp_scheduled_delete" => scheduled_delete(ctx, true)?,
        "wp_scheduled_auto_draft_delete" => delete_auto_drafts(ctx, true)?,
        "recovery_mode_clean_expired_keys" => clean_recovery_keys(ctx, true)?,
        "wp_privacy_delete_old_export_files" => delete_old_export_files(ctx, true)?,
        "wp_privacy_personal_data_cleanup_requests" => {
            crate::user_requests::wp_personal_data_cleanup_requests(ctx)?;
        }
        "wp_site_health_scheduled_check" => {
            ctx.site_health_scheduled_check(true)
                .map_err(RestError::Unsupported)?;
        }
        "wp_update_comment_type_batch" => update_comment_type_batch(ctx, now)?,
        "wp_split_shared_term_batch" => split_shared_term_batch(ctx, now)?,
        "wp_update_user_counts" if !next_scheduled(ctx, "wp_update_user_counts", &[])? => {
            schedule_event(
                ctx,
                now,
                &Value::String(b"twicedaily".to_vec()),
                "wp_update_user_counts",
                &Value::Array(PhpArray::new()),
            )?;
        }
        "do_pings" => {
            do_all_pingbacks_and_enclosures(ctx)?;
            ctx.generic_ping().map_err(RestError::Unsupported)?;
        }
        "importer_scheduled_cleanup" | "upgrader_scheduled_cleanup" => {
            if let Some(id) = scheduled_attachment_id(ctx, args)? {
                crate::media_writes::wp_delete_attachment(ctx, id)?;
            }
        }
        "wp_delete_temp_updater_backups" => delete_temp_updater_backups(ctx, now, true)?,
        _ => {}
    }
    Ok(())
}

/// Post ID for `importer_scheduled_cleanup` / `upgrader_scheduled_cleanup`,
/// or `None` when the post is missing or not an attachment (`wp_delete_attachment`).
fn scheduled_attachment_id<C: RestContext>(
    ctx: &mut C,
    args: &Value,
) -> Result<Option<i64>, RestError> {
    let id = match first_arg(args) {
        None | Some(Value::Null) => {
            return unsupported("attachment cleanup cron without a post ID");
        }
        Some(Value::Int(id)) => *id,
        Some(Value::String(text)) if !text.is_empty() && text.iter().all(u8::is_ascii_digit) => {
            Value::String(text.clone()).to_int()
        }
        Some(_) => return unsupported("attachment cleanup cron with a non-integer argument"),
    };
    let Some(post) = crate::posts::get_post(ctx, id)? else {
        return Ok(None);
    };
    if crate::post_writes::field(&post, "post_type") != b"attachment" {
        return Ok(None);
    }
    Ok(Some(id))
}

/// `wp_delete_all_temp_backups()` (`wp-includes/update.php`).
fn delete_temp_updater_backups<C: RestContext>(
    ctx: &mut C,
    now: i64,
    run: bool,
) -> Result<(), RestError> {
    let Some(content_dir) = ctx
        .uploads_basedir()
        .and_then(|b| b.parent().map(std::path::Path::to_path_buf))
    else {
        return unsupported("wp_delete_temp_updater_backups without a wp-content directory");
    };
    let core_lock = wprs_options::get(ctx, "core_updater.lock", Some(Value::Bool(false)))?;
    let auto_lock = wprs_options::get(ctx, "auto_updater.lock", Some(Value::Bool(false)))?;
    if core_lock.to_bool() || auto_lock.to_bool() {
        if !run {
            return require_unfiltered(ctx, &["pre_schedule_event", "schedule_event"]);
        }
        return schedule_single_event(ctx, now + 3600, "wp_delete_temp_updater_backups", &[]);
    }
    if !run {
        return Ok(());
    }
    let backup_dir = content_dir.join("upgrade-temp-backup");
    if backup_dir.is_dir()
        && let Ok(entries) = std::fs::read_dir(&backup_dir)
    {
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                let _ = std::fs::remove_dir_all(path);
            } else {
                let _ = std::fs::remove_file(path);
            }
        }
    }
    Ok(())
}

/// `_wp_batch_update_comment_type()` (`wp-includes/comment.php`).
fn update_comment_type_batch<C: RestContext>(ctx: &mut C, now: i64) -> Result<(), RestError> {
    let lock_name = "update_comment_type.lock";
    let prefix = ctx.table_prefix();
    let has_lock = !ctx
        .query_column(&format!(
            "SELECT option_value FROM {prefix}options WHERE option_name = '{lock_name}' LIMIT 1"
        ))?
        .is_empty();
    let now_bytes = now.to_string().into_bytes();
    let got_lock = if has_lock {
        ctx.query_column(&format!(
            "INSERT IGNORE INTO {prefix}options (option_name, option_value, autoload) VALUES ('{lock_name}', '{now}', 'no')"
        ))?;
        false
    } else {
        ctx.insert_option_row(lock_name.as_bytes(), &now_bytes, b"no")?
    };
    if !got_lock {
        let existing = wprs_options::get(ctx, lock_name, Some(Value::Bool(false)))?;
        let lock_ts = existing.to_int();
        if lock_ts == 0 || lock_ts > now - 3600 {
            schedule_single_event(ctx, now + 300, "wp_update_comment_type_batch", &[])?;
            return Ok(());
        }
    }
    wprs_options::update(ctx, lock_name, Value::Int(now), &Value::Null)?;

    let has_empty = !ctx
        .query_column(&format!(
            "SELECT comment_ID FROM {prefix}comments WHERE comment_type = '' LIMIT 1"
        ))?
        .is_empty();
    if !has_empty {
        wprs_options::update(
            ctx,
            "finished_updating_comment_type",
            Value::Bool(true),
            &Value::Null,
        )?;
        wprs_options::delete(ctx, lock_name)?;
        return Ok(());
    }

    schedule_single_event(ctx, now + 120, "wp_update_comment_type_batch", &[])?;
    crate::require_unhooked(ctx, "wp_update_comment_type_batch_size")?;
    crate::require_unhooked(ctx, "clean_comment_cache")?;

    let raw_ids = ctx.query_column(&format!(
        "SELECT comment_ID FROM {prefix}comments WHERE comment_type = '' ORDER BY comment_ID DESC LIMIT 100"
    ))?;
    let ids: Vec<i64> = raw_ids
        .into_iter()
        .map(|b| Value::String(b).to_int())
        .filter(|&id| id > 0)
        .collect();
    if !ids.is_empty() {
        let id_list = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
        ctx.query_column(&format!(
            "UPDATE {prefix}comments SET comment_type = 'comment' WHERE comment_type = '' AND comment_ID IN ({id_list})"
        ))?;
        wprs_query::cache::clean_comment_cache(ctx, &ids);
    }

    wprs_options::delete(ctx, lock_name)?;
    Ok(())
}

fn row_field<'a>(row: &'a [(String, Option<Vec<u8>>)], name: &str) -> &'a [u8] {
    row.iter()
        .find(|(col, _)| col == name)
        .and_then(|(_, val)| val.as_deref())
        .unwrap_or(b"")
}

fn row_int(row: &[(String, Option<Vec<u8>>)], name: &str) -> i64 {
    Value::String(row_field(row, name).to_vec()).to_int()
}

/// `_wp_batch_split_terms()` (`wp-includes/taxonomy.php`).
fn split_shared_term_batch<C: RestContext>(ctx: &mut C, now: i64) -> Result<(), RestError> {
    let lock_name = "term_split.lock";
    let prefix = ctx.table_prefix();
    let has_lock = !ctx
        .query_column(&format!(
            "SELECT option_value FROM {prefix}options WHERE option_name = '{lock_name}' LIMIT 1"
        ))?
        .is_empty();
    let now_bytes = now.to_string().into_bytes();
    let got_lock = if has_lock {
        ctx.query_column(&format!(
            "INSERT IGNORE INTO {prefix}options (option_name, option_value, autoload) VALUES ('{lock_name}', '{now}', 'off')"
        ))?;
        false
    } else {
        ctx.insert_option_row(lock_name.as_bytes(), &now_bytes, b"off")?
    };
    if !got_lock {
        let existing = wprs_options::get(ctx, lock_name, Some(Value::Bool(false)))?;
        let lock_ts = existing.to_int();
        if lock_ts == 0 || lock_ts > now - 3600 {
            schedule_single_event(ctx, now + 300, "wp_split_shared_term_batch", &[])?;
            return Ok(());
        }
    }
    wprs_options::update(ctx, lock_name, Value::Int(now), &Value::Null)?;

    let shared_terms = ctx.query_rows(&format!(
        "SELECT tt.term_id, t.*, count(*) as term_tt_count FROM {prefix}term_taxonomy tt LEFT JOIN {prefix}terms t ON t.term_id = tt.term_id GROUP BY t.term_id HAVING term_tt_count > 1 LIMIT 10"
    ))?;
    if shared_terms.is_empty() {
        wprs_options::update(
            ctx,
            "finished_splitting_shared_terms",
            Value::Bool(true),
            &Value::Null,
        )?;
        wprs_options::delete(ctx, lock_name)?;
        return Ok(());
    }

    schedule_single_event(ctx, now + 120, "wp_split_shared_term_batch", &[])?;

    let mut terms_by_id = std::collections::HashMap::new();
    let mut id_list = Vec::new();
    for row in shared_terms {
        let term_id = row_int(&row, "term_id");
        if term_id > 0 && !terms_by_id.contains_key(&term_id) {
            id_list.push(term_id.to_string());
            terms_by_id.insert(term_id, row);
        }
    }
    if id_list.is_empty() {
        wprs_options::delete(ctx, lock_name)?;
        return Ok(());
    }

    let shared_tts = ctx.query_rows(&format!(
        "SELECT * FROM {prefix}term_taxonomy WHERE `term_id` IN ({})",
        id_list.join(",")
    ))?;

    let mut split_term_data =
        match wprs_options::get(ctx, "_split_terms", Some(Value::Array(PhpArray::new())))? {
            Value::Array(arr) => arr,
            _ => PhpArray::new(),
        };
    let mut skipped_first = std::collections::HashSet::new();
    let mut taxonomies = Vec::new();
    for tt in shared_tts {
        let term_id = row_int(&tt, "term_id");
        if skipped_first.insert(term_id) {
            continue;
        }
        let Some(shared_term) = terms_by_id.get(&term_id) else {
            continue;
        };
        let tax_bytes = row_field(&tt, "taxonomy").to_vec();
        let tax_name = String::from_utf8_lossy(&tax_bytes).into_owned();
        if !taxonomies.contains(&tax_name) {
            taxonomies.push(tax_name.clone());
        }
        let new_term_id = split_shared_term(ctx, shared_term, &tt)?;
        let mut by_tax = match split_term_data.get(&Key::Int(term_id)) {
            Some(Value::Array(arr)) => arr.clone(),
            _ => PhpArray::new(),
        };
        by_tax.insert(key(&tax_name), Value::Int(new_term_id));
        split_term_data.insert(Key::Int(term_id), Value::Array(by_tax));
    }

    for tax_name in taxonomies {
        if let Some(tax) = crate::terms::by_name(tax_name.as_bytes()) {
            crate::term_writes::clean_taxonomy_cache(ctx, tax)?;
        }
    }
    wprs_options::update(
        ctx,
        "_split_terms",
        Value::Array(split_term_data),
        &Value::Null,
    )?;
    wprs_options::delete(ctx, lock_name)?;
    Ok(())
}

/// `_split_shared_term( $shared_term, $shared_tt, false )` (`wp-includes/taxonomy.php`).
fn split_shared_term<C: RestContext>(
    ctx: &mut C,
    shared_term: &[(String, Option<Vec<u8>>)],
    shared_tt: &[(String, Option<Vec<u8>>)],
) -> Result<i64, RestError> {
    require_unfiltered(
        ctx,
        &[
            "split_shared_term",
            "clean_term_cache",
            "clean_taxonomy_cache",
        ],
    )?;
    let prefix = ctx.table_prefix();
    let term_id = row_int(shared_term, "term_id");
    let tt_id = row_int(shared_tt, "term_taxonomy_id");
    let tax_bytes = row_field(shared_tt, "taxonomy");
    let tax_name = String::from_utf8_lossy(tax_bytes).into_owned();

    let shared_tt_count = ctx
        .query_column(&format!(
            "SELECT COUNT(*) FROM {prefix}term_taxonomy tt WHERE tt.term_id = {term_id} AND tt.term_taxonomy_id != {tt_id}"
        ))?
        .into_iter()
        .next()
        .map_or(0, |b| Value::String(b).to_int());
    if shared_tt_count == 0 {
        return Ok(term_id);
    }

    let check_term_id = ctx
        .query_column(&format!(
            "SELECT term_id FROM {prefix}term_taxonomy WHERE term_taxonomy_id = {tt_id}"
        ))?
        .into_iter()
        .next()
        .map_or(0, |b| Value::String(b).to_int());
    if check_term_id != term_id {
        return Ok(check_term_id);
    }

    let name = row_field(shared_term, "name").to_vec();
    let slug = row_field(shared_term, "slug").to_vec();
    let term_group = row_int(shared_term, "term_group");

    let new_term_id = ctx
        .insert_row(
            "terms",
            &[
                ("name", wprs_model::Field::Text(name)),
                ("slug", wprs_model::Field::Text(slug)),
                ("term_group", wprs_model::Field::Int(term_group)),
            ],
        )
        .map_err(|e| RestError::Unsupported(e.to_string()))? as i64;

    ctx.update_rows(
        "term_taxonomy",
        &[("term_id", wprs_model::Field::Int(new_term_id))],
        &[("term_taxonomy_id", wprs_model::Field::Int(tt_id))],
    )
    .map_err(|e| RestError::Unsupported(e.to_string()))?;

    let quoted_tax = crate::term_writes::quoted(tax_bytes);
    let children_tt_ids = ctx.query_column(&format!(
        "SELECT term_taxonomy_id FROM {prefix}term_taxonomy WHERE parent = {term_id} AND taxonomy = {quoted_tax}"
    ))?;
    if !children_tt_ids.is_empty() {
        for raw_child in children_tt_ids {
            let child_tt_id = Value::String(raw_child).to_int();
            if child_tt_id == 0 {
                continue;
            }
            ctx.update_rows(
                "term_taxonomy",
                &[("parent", wprs_model::Field::Int(new_term_id))],
                &[("term_taxonomy_id", wprs_model::Field::Int(child_tt_id))],
            )
            .map_err(|e| RestError::Unsupported(e.to_string()))?;
            let child_term_ids: Vec<i64> = ctx
                .query_column(&format!(
                    "SELECT term_id FROM {prefix}term_taxonomy WHERE term_taxonomy_id = {child_tt_id}"
                ))?
                .into_iter()
                .map(|b| Value::String(b).to_int())
                .filter(|&id| id > 0)
                .collect();
            wprs_query::cache::clean_term_cache(ctx, &child_term_ids);
        }
    } else {
        wprs_query::cache::clean_term_cache(ctx, &[new_term_id]);
    }
    wprs_query::cache::clean_term_cache(ctx, &[term_id]);

    let mut taxonomies_to_clean = vec![tax_name.clone()];
    for raw_tax in ctx.query_column(&format!(
        "SELECT taxonomy FROM {prefix}term_taxonomy WHERE term_id = {term_id}"
    ))? {
        let t = String::from_utf8_lossy(&raw_tax).into_owned();
        if !taxonomies_to_clean.contains(&t) {
            taxonomies_to_clean.push(t);
        }
    }
    for tax_to_clean in taxonomies_to_clean {
        if let Some(tax) = crate::terms::by_name(tax_to_clean.as_bytes()) {
            crate::term_writes::clean_taxonomy_cache(ctx, tax)?;
        }
    }

    let still_shared = !ctx
        .query_column(&format!(
            "SELECT tt.term_id FROM {prefix}term_taxonomy tt LEFT JOIN {prefix}terms t ON t.term_id = tt.term_id GROUP BY t.term_id HAVING count(*) > 1 LIMIT 1"
        ))?
        .is_empty();
    if !still_shared {
        wprs_options::update(
            ctx,
            "finished_splitting_shared_terms",
            Value::Bool(true),
            &Value::Null,
        )?;
    }

    // Core `split_shared_term` callbacks from default-filters.php:
    // 1. _wp_check_split_default_terms
    if tax_name == "category" {
        for opt in [
            "default_category",
            "default_link_category",
            "default_email_category",
        ] {
            if wprs_options::get(ctx, opt, Some(Value::Int(-1)))?.to_int() == term_id {
                wprs_options::update(ctx, opt, Value::Int(new_term_id), &Value::Null)?;
            }
        }
    }

    // 2. _wp_check_split_terms_in_menus
    let menu_post_ids = ctx.query_column(&format!(
        "SELECT m1.post_id FROM {prefix}postmeta AS m1 INNER JOIN {prefix}postmeta AS m2 ON (m2.post_id = m1.post_id) INNER JOIN {prefix}postmeta AS m3 ON (m3.post_id = m1.post_id) WHERE (m1.meta_key = '_menu_item_type' AND m1.meta_value = 'taxonomy') AND (m2.meta_key = '_menu_item_object' AND m2.meta_value = {quoted_tax}) AND (m3.meta_key = '_menu_item_object_id' AND m3.meta_value = {term_id})"
    ))?;
    if !menu_post_ids.is_empty() {
        require_unfiltered(
            ctx,
            &[
                "update_post_metadata",
                "update_post_meta",
                "updated_post_meta",
            ],
        )?;
        let old_bytes = term_id.to_string().into_bytes();
        let new_bytes = new_term_id.to_string().into_bytes();
        for raw_pid in menu_post_ids {
            let pid = Value::String(raw_pid).to_int();
            if pid == 0 {
                continue;
            }
            ctx.update_rows(
                "postmeta",
                &[("meta_value", wprs_model::Field::Text(new_bytes.clone()))],
                &[
                    ("post_id", wprs_model::Field::Int(pid)),
                    ("meta_key", wprs_model::Field::text("_menu_item_object_id")),
                    ("meta_value", wprs_model::Field::Text(old_bytes.clone())),
                ],
            )
            .map_err(|e| RestError::Unsupported(e.to_string()))?;
        }
    }

    // 3. _wp_check_split_nav_menu_terms
    if tax_name == "nav_menu" {
        let mut locations = wprs_theme::classic::menus::get_nav_menu_locations(ctx)
            .map_err(|e| RestError::Unsupported(e.to_string()))?;
        let mut updated = false;
        let keys: Vec<Key> = locations.iter().map(|(k, _)| k.clone()).collect();
        for k in keys {
            if locations.get(&k).is_some_and(|v| v.to_int() == term_id) {
                locations.insert(k, Value::Int(new_term_id));
                updated = true;
            }
        }
        if updated {
            crate::term_writes::set_nav_menu_locations(ctx, locations)?;
        }
    }

    Ok(new_term_id)
}

/// `wp-includes/user.php::wp_schedule_update_user_counts()` on a single site,
/// where `is_main_site()` is always true and `wp_installing()` is false.
pub fn wp_schedule_update_user_counts<C: RestContext>(ctx: &mut C) -> Result<(), RestError> {
    if !next_scheduled(ctx, "wp_update_user_counts", &[])? {
        let now = wprs_auth::cookie::AuthContext::now(ctx);
        schedule_event(
            ctx,
            now,
            &Value::String(b"twicedaily".to_vec()),
            "wp_update_user_counts",
            &Value::Array(PhpArray::new()),
        )?;
    }
    Ok(())
}

/// Check support: `wp_clear_scheduled_hook( $hook )`.
pub fn clear_hook<C: RestContext>(ctx: &mut C, hook: &str) -> Result<(), RestError> {
    clear_scheduled_hook(ctx, hook, &[])
}

/// Check support: every event of `$hook` as `[ key, schedule, interval, args,
/// near_now, timestamp unless near now ]`, in `_get_cron_array()` order (timestamps are not comparable
/// between runs, so only whether each is within 100 seconds of now remains).
pub fn scheduled_events<C: RestContext>(ctx: &mut C, hook: &str) -> Result<Value, RestError> {
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    let mut out = PhpArray::new();
    for (timestamp, hooks) in get_cron_array(ctx)? {
        let Some(Value::Array(events)) = hooks.get(&key(hook)) else {
            continue;
        };
        for (event_key, event) in events.iter() {
            let Value::Array(event) = event else {
                continue;
            };
            let mut row = PhpArray::new();
            row.insert(
                Key::Int(0),
                match event_key {
                    Key::Int(n) => Value::Int(*n),
                    Key::String(s) => Value::String(s.clone()),
                },
            );
            for (i, name) in ["schedule", "interval", "args"].iter().enumerate() {
                row.insert(
                    Key::Int(i as i64 + 1),
                    event.get(&key(name)).cloned().unwrap_or(Value::Null),
                );
            }
            let near = (timestamp - now).abs() < 100;
            row.insert(Key::Int(4), Value::Bool(near));
            row.insert(
                Key::Int(5),
                if near {
                    Value::Null
                } else {
                    Value::Int(timestamp)
                },
            );
            let n = out.iter().count() as i64;
            out.insert(Key::Int(n), Value::Array(row));
        }
    }
    Ok(Value::Array(out))
}
