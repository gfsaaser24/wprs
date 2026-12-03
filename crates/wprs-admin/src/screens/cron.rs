//! The cron.php subset admin requests use: wp_next_scheduled(),
//! wp_schedule_event() and wp_schedule_single_event() for argument-less
//! events, with _get_cron_array()/_set_cron_array().
use super::{Result, require_unhooked, unsupported};
use crate::Ctx;
use wprs_auth::cookie::AuthContext;
use wprs_php::{Key, PhpArray, Value};

/// md5( serialize( array() ) ).
const EMPTY_ARGS_KEY: &[u8] = b"40cd750bba9870f18aada2478b24840a";

fn key(name: &[u8]) -> Key {
    Key::from_bytes(name.to_vec())
}

/// _get_cron_array().
pub(crate) fn cron_array(ctx: &mut Ctx) -> Result<PhpArray> {
    let Value::Array(mut cron) = wprs_options::get(ctx, "cron", None).map_err(|e| e.to_string())?
    else {
        return Ok(PhpArray::new());
    };
    if cron.get(&key(b"version")).is_none() {
        return unsupported("_upgrade_cron_array");
    }
    cron.remove(&key(b"version"));
    Ok(cron)
}

/// wp_next_scheduled( $hook ) without arguments.
pub fn next_scheduled(ctx: &mut Ctx, hook: &str) -> Result<Option<i64>> {
    require_unhooked(ctx, "pre_get_scheduled_event")?;
    require_unhooked(ctx, "get_schedule")?;
    let cron = cron_array(ctx)?;
    for (timestamp, events) in cron.iter() {
        let Value::Array(events) = events else {
            continue;
        };
        if let Some(Value::Array(instances)) = events.get(&key(hook.as_bytes()))
            && instances.get(&key(EMPTY_ARGS_KEY)).is_some()
        {
            return match timestamp {
                Key::Int(timestamp) => Ok(Some(*timestamp)),
                Key::String(_) => unsupported("non-integer cron timestamps"),
            };
        }
    }
    Ok(None)
}

/// _set_cron_array(): uksort( strnatcasecmp ) of integer keys, the version
/// marker, and update_option( 'cron', $cron, true ).
fn store(ctx: &mut Ctx, cron: PhpArray) -> Result<()> {
    let mut entries: Vec<(Key, Value)> = cron.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    if entries.iter().any(|(k, _)| matches!(k, Key::String(_))) {
        return unsupported("non-integer cron timestamps");
    }
    entries.sort_by_key(|(k, _)| match k {
        Key::Int(n) => *n,
        Key::String(_) => 0,
    });
    let mut sorted = PhpArray::new();
    for (k, v) in entries {
        sorted.insert(k, v);
    }
    sorted.insert(key(b"version"), Value::Int(2));
    wprs_options::update(ctx, "cron", Value::Array(sorted), &Value::Bool(true))
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn schedule_with_key(
    ctx: &mut Ctx,
    timestamp: i64,
    hook: &str,
    args_key: &[u8],
    entry: PhpArray,
) -> Result<()> {
    require_unhooked(ctx, "pre_schedule_event")?;
    require_unhooked(ctx, "schedule_event")?;
    let mut cron = cron_array(ctx)?;
    let mut events = match cron.get(&Key::Int(timestamp)) {
        Some(Value::Array(events)) => events.clone(),
        _ => PhpArray::new(),
    };
    let mut instances = match events.get(&key(hook.as_bytes())) {
        Some(Value::Array(instances)) => instances.clone(),
        _ => PhpArray::new(),
    };
    instances.insert(key(args_key), Value::Array(entry));
    events.insert(key(hook.as_bytes()), Value::Array(instances));
    cron.insert(Key::Int(timestamp), Value::Array(events));
    store(ctx, cron)
}

fn schedule(ctx: &mut Ctx, timestamp: i64, hook: &str, entry: PhpArray) -> Result<()> {
    schedule_with_key(ctx, timestamp, hook, EMPTY_ARGS_KEY, entry)
}

/// wp_schedule_event( time(), $recurrence, $hook ).
pub fn schedule_event(ctx: &mut Ctx, recurrence: &str, hook: &str) -> Result<()> {
    schedule_event_at(ctx, 0, recurrence, hook)
}

/// wp_schedule_event( time() + $delay, $recurrence, $hook ).
pub fn schedule_event_at(ctx: &mut Ctx, delay: i64, recurrence: &str, hook: &str) -> Result<()> {
    require_unhooked(ctx, "cron_schedules")?;
    let interval = match recurrence {
        "hourly" => 3600,
        "twicedaily" => 43200,
        "daily" => 86400,
        "weekly" => 604_800,
        _ => return unsupported("unknown cron recurrences"),
    };
    let mut entry = PhpArray::new();
    entry.insert(
        key(b"schedule"),
        Value::String(recurrence.as_bytes().to_vec()),
    );
    entry.insert(key(b"args"), Value::Array(PhpArray::new()));
    entry.insert(key(b"interval"), Value::Int(interval));
    let timestamp = ctx.now() + delay;
    schedule(ctx, timestamp, hook, entry)
}

/// wp_schedule_single_event( time() + $delay, $hook ) for a hook that is not
/// scheduled at all (so the ten-minute duplicate window finds nothing).
pub fn schedule_single_event(ctx: &mut Ctx, delay: i64, hook: &str) -> Result<()> {
    let mut entry = PhpArray::new();
    entry.insert(key(b"schedule"), Value::Bool(false));
    entry.insert(key(b"args"), Value::Array(PhpArray::new()));
    let timestamp = ctx.now() + delay;
    schedule(ctx, timestamp, hook, entry)
}

/// wp_schedule_single_event( time() + $delay, $hook, array( $arg ) ) for one integer arg.
pub fn schedule_single_event_int_arg(
    ctx: &mut Ctx,
    delay: i64,
    hook: &str,
    arg: i64,
) -> Result<()> {
    let mut args = PhpArray::new();
    args.insert(Key::Int(0), Value::Int(arg));
    let mut entry = PhpArray::new();
    entry.insert(key(b"schedule"), Value::Bool(false));
    entry.insert(key(b"args"), Value::Array(args));
    let args_key = wprs_feeds::rss2::md5_hex(format!("a:1:{{i:0;i:{arg};}}").as_bytes());
    let timestamp = ctx.now() + delay;
    schedule_with_key(ctx, timestamp, hook, args_key.as_bytes(), entry)
}
