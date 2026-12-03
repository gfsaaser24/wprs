//! wp-includes/cron.php (7.1.4): event scheduling over the `cron` option.
//! Events are PHP values; `$event` objects travel as stdClass objects through
//! the filters. spawn_cron(), wp_cron() and _wp_cron() (the HTTP loopback)
//! are not part of this module.
use crate::Ctx;
use wprs_php::{Key, PhpArray, Value};

const MINUTE_IN_SECONDS: i64 = 60;

/// A WP_Error a cron function returns.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CronError {
    pub code: &'static str,
    pub message: &'static str,
}

/// A cron function's return: a value or a WP_Error.
pub(crate) type CronResult = Result<Value, CronError>;

type Fail = String;

/// time(): the request clock, or the system clock where the context has none
/// (tooling).
fn now(ctx: &mut Ctx) -> i64 {
    use wprs_options::transients::TransientContext;
    ctx.unix_time().unwrap_or_else(|_| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64)
    })
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

/// PHP is_numeric().
fn is_numeric(value: &Value) -> bool {
    match value {
        Value::Int(_) | Value::Float(_) => true,
        Value::String(s) => {
            let ws = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c);
            let start = s.iter().position(|b| !ws(b)).unwrap_or(s.len());
            let end = s.iter().rposition(|b| !ws(b)).map_or(start, |p| p + 1);
            let t = &s[start..end];
            let mut i = 0;
            if matches!(t.first(), Some(b'+' | b'-')) {
                i += 1;
            }
            let int_digits = t[i..].iter().take_while(|b| b.is_ascii_digit()).count();
            i += int_digits;
            let mut frac_digits = 0;
            if t.get(i) == Some(&b'.') {
                i += 1;
                frac_digits = t[i..].iter().take_while(|b| b.is_ascii_digit()).count();
                i += frac_digits;
            }
            if int_digits + frac_digits == 0 {
                return false;
            }
            if matches!(t.get(i), Some(b'e' | b'E')) {
                let mut j = i + 1;
                if matches!(t.get(j), Some(b'+' | b'-')) {
                    j += 1;
                }
                let exp = t[j..].iter().take_while(|b| b.is_ascii_digit()).count();
                if exp == 0 {
                    return false;
                }
                i = j + exp;
            }
            i == t.len() && !t.is_empty()
        }
        _ => false,
    }
}

/// The array key `$array[ $value ]` uses.
fn array_key(value: &Value) -> Key {
    match value {
        Value::Int(n) => Key::Int(*n),
        Value::Float(f) => Key::Int(*f as i64),
        Value::Bool(b) => Key::Int(i64::from(*b)),
        Value::Null => Key::String(Vec::new()),
        other => Key::from_bytes(other.to_string_bytes()),
    }
}

fn key_value(k: &Key) -> Value {
    match k {
        Key::Int(n) => Value::Int(*n),
        Key::String(s) => Value::String(s.clone()),
    }
}

/// `$a < $b` for an array key against an integer bound.
fn key_number(k: &Key) -> f64 {
    key_value(k).to_float()
}

/// md5( serialize( $args ) )
fn args_key(args: &Value) -> Result<Key, Fail> {
    let serialized = wprs_php::storage::php_serialize(args).map_err(|e| e.to_string())?;
    Ok(key(&wprs_php::functions::md5_hex(&serialized)))
}

fn object(pairs: Vec<(&str, Value)>) -> Value {
    let mut properties = PhpArray::new();
    for (name, value) in pairs {
        properties.insert(key(name), value);
    }
    Value::Object {
        class: "stdClass".into(),
        properties,
    }
}

fn property(event: &Value, name: &str) -> Value {
    match event {
        Value::Object { properties, .. } | Value::Array(properties) => {
            properties.get(&key(name)).cloned().unwrap_or(Value::Null)
        }
        _ => Value::Null,
    }
}

fn sub_array(array: &PhpArray, k: &Key) -> PhpArray {
    match array.get(k) {
        Some(Value::Array(a)) => a.clone(),
        _ => PhpArray::new(),
    }
}

fn is_wp_error(value: &Value) -> bool {
    matches!(value, Value::Object { class, .. } if class == "WP_Error")
}

/// The pre_* filter protocol shared by the scheduling functions.
fn pre_result(pre: Value, wp_error: bool, false_error: CronError) -> CronResult {
    if wp_error && pre == Value::Bool(false) {
        return Err(false_error);
    }
    if !wp_error && is_wp_error(&pre) {
        return Ok(Value::Bool(false));
    }
    Ok(pre)
}

const INVALID_TIMESTAMP: CronError = CronError {
    code: "invalid_timestamp",
    message: "Event timestamp must be a valid Unix timestamp.",
};
const INVALID_SCHEDULE: CronError = CronError {
    code: "invalid_schedule",
    message: "Event schedule does not exist.",
};

fn fail(wp_error: bool, error: CronError) -> CronResult {
    if wp_error {
        Err(error)
    } else {
        Ok(Value::Bool(false))
    }
}

fn valid_timestamp(timestamp: &Value) -> bool {
    is_numeric(timestamp) && timestamp.to_float() > 0.0
}

/// _get_cron_array()
pub(crate) fn get_cron_array(ctx: &mut Ctx) -> Result<PhpArray, Fail> {
    let cron = wprs_options::get(ctx, "cron", None).map_err(|e| e.to_string())?;
    let Value::Array(mut cron) = cron else {
        return Ok(PhpArray::new());
    };
    if cron.get(&key("version")).is_none_or(|v| *v == Value::Null) {
        cron = upgrade_cron_array(ctx, Value::Array(cron))?;
    }
    cron.remove(&key("version"));
    Ok(cron)
}

/// _set_cron_array( $cron, $wp_error )
pub(crate) fn set_cron_array(ctx: &mut Ctx, cron: Value, wp_error: bool) -> CronResult {
    let mut cron = match cron {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    };
    cron.insert(key("version"), Value::Int(2));
    let result = wprs_options::update(ctx, "cron", Value::Array(cron), &Value::Bool(true))
        .map_err(|_| CronError {
            code: "could_not_set",
            message: "The cron event list could not be saved.",
        })?;
    if wp_error && !result {
        return Err(CronError {
            code: "could_not_set",
            message: "The cron event list could not be saved.",
        });
    }
    Ok(Value::Bool(result))
}

/// _upgrade_cron_array( $cron )
pub(crate) fn upgrade_cron_array(ctx: &mut Ctx, cron: Value) -> Result<PhpArray, Fail> {
    if let Value::Array(a) = &cron
        && a.get(&key("version")) == Some(&Value::Int(2))
    {
        return Ok(a.clone());
    }
    let mut new_cron = PhpArray::new();
    let entries: Vec<(Key, Value)> = match &cron {
        Value::Array(a) => a.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        Value::Null => Vec::new(),
        scalar => vec![(Key::Int(0), scalar.clone())],
    };
    for (timestamp, hooks) in entries {
        let hooks: Vec<(Key, Value)> = match &hooks {
            Value::Array(a) => a.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
            Value::Null => Vec::new(),
            scalar => vec![(Key::Int(0), scalar.clone())],
        };
        for (hook, args) in hooks {
            let event_args = match &args {
                Value::Array(a) => a
                    .get(&key("args"))
                    .filter(|v| **v != Value::Null)
                    .cloned()
                    .unwrap_or(Value::Array(PhpArray::new())),
                _ => Value::Array(PhpArray::new()),
            };
            let k = args_key(&event_args)?;
            let mut at_time = sub_array(&new_cron, &timestamp);
            let mut at_hook = sub_array(&at_time, &hook);
            at_hook.insert(k, args);
            at_time.insert(hook, Value::Array(at_hook));
            new_cron.insert(timestamp.clone(), Value::Array(at_time));
        }
    }
    new_cron.insert(key("version"), Value::Int(2));
    wprs_options::update(
        ctx,
        "cron",
        Value::Array(new_cron.clone()),
        &Value::Bool(true),
    )
    .map_err(|e| e.to_string())?;
    Ok(new_cron)
}

/// uksort( $crons, 'strnatcasecmp' )
fn sort_crons(crons: PhpArray) -> PhpArray {
    let mut entries: Vec<(Key, Value)> =
        crons.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    entries.sort_by(|(a, _), (b, _)| {
        wprs_php::functions::strnatcmp_ex(
            &key_value(a).to_string_bytes(),
            &key_value(b).to_string_bytes(),
            true,
        )
    });
    let mut out = PhpArray::new();
    for (k, v) in entries {
        out.insert(k, v);
    }
    out
}

/// `$crons[ $timestamp ][ $hook ][ $key ] = $entry`
fn put_event(crons: &mut PhpArray, timestamp: &Key, hook: &Key, k: Key, entry: Value) {
    let mut at_time = sub_array(crons, timestamp);
    let mut at_hook = sub_array(&at_time, hook);
    at_hook.insert(k, entry);
    at_time.insert(hook.clone(), Value::Array(at_hook));
    crons.insert(timestamp.clone(), Value::Array(at_time));
}

fn has_event(cron: &Value, hook: &Key, k: &Key) -> bool {
    match cron {
        Value::Array(hooks) => match hooks.get(hook) {
            Some(Value::Array(events)) => events.get(k).is_some_and(|v| *v != Value::Null),
            _ => false,
        },
        _ => false,
    }
}

/// wp_schedule_single_event( $timestamp, $hook, $args, $wp_error )
pub(crate) fn wp_schedule_single_event(
    ctx: &mut Ctx,
    timestamp: Value,
    hook: Value,
    args: Value,
    wp_error: bool,
) -> Result<CronResult, Fail> {
    if !valid_timestamp(&timestamp) {
        return Ok(fail(wp_error, INVALID_TIMESTAMP));
    }
    let event = object(vec![
        ("hook", hook.clone()),
        ("timestamp", timestamp.clone()),
        ("schedule", Value::Bool(false)),
        ("args", args.clone()),
    ]);
    let pre = wprs_hooks::apply_filters(
        ctx,
        "pre_schedule_event",
        Value::Null,
        &[event.clone(), Value::Bool(wp_error)],
    );
    if pre != Value::Null {
        return Ok(pre_result(
            pre,
            wp_error,
            CronError {
                code: "pre_schedule_event_false",
                message: "A plugin prevented the event from being scheduled.",
            },
        ));
    }
    let mut crons = get_cron_array(ctx)?;
    let k = args_key(&args)?;
    let now = now(ctx);
    let ts = timestamp.to_float();
    let min_timestamp = if ts < (now + 10 * MINUTE_IN_SECONDS) as f64 {
        0.0
    } else {
        ts - (10 * MINUTE_IN_SECONDS) as f64
    };
    let max_timestamp = if ts < now as f64 {
        (now + 10 * MINUTE_IN_SECONDS) as f64
    } else {
        ts + (10 * MINUTE_IN_SECONDS) as f64
    };
    let hook_key = array_key(&hook);
    let mut duplicate = false;
    for (event_timestamp, cron) in crons.iter() {
        let at = key_number(event_timestamp);
        if at < min_timestamp {
            continue;
        }
        if at > max_timestamp {
            break;
        }
        if has_event(cron, &hook_key, &k) {
            duplicate = true;
            break;
        }
    }
    if duplicate {
        return Ok(fail(
            wp_error,
            CronError {
                code: "duplicate_event",
                message: "A duplicate event already exists.",
            },
        ));
    }
    let event = wprs_hooks::apply_filters(ctx, "schedule_event", event, &[]);
    if !event.to_bool() {
        return Ok(fail(
            wp_error,
            CronError {
                code: "schedule_event_false",
                message: "A plugin disallowed this event.",
            },
        ));
    }
    let mut entry = PhpArray::new();
    entry.insert(key("schedule"), property(&event, "schedule"));
    entry.insert(key("args"), property(&event, "args"));
    put_event(
        &mut crons,
        &array_key(&property(&event, "timestamp")),
        &array_key(&property(&event, "hook")),
        k,
        Value::Array(entry),
    );
    let crons = sort_crons(crons);
    Ok(set_cron_array(ctx, Value::Array(crons), wp_error))
}

/// wp_get_schedules()
pub(crate) fn wp_get_schedules(ctx: &mut Ctx) -> PhpArray {
    let schedule = |interval: i64, display: &str| {
        let mut s = PhpArray::new();
        s.insert(key("interval"), Value::Int(interval));
        s.insert(key("display"), text(display));
        Value::Array(s)
    };
    let mut core = PhpArray::new();
    core.insert(key("hourly"), schedule(3600, "Once Hourly"));
    core.insert(key("twicedaily"), schedule(12 * 3600, "Twice Daily"));
    core.insert(key("daily"), schedule(86400, "Once Daily"));
    core.insert(key("weekly"), schedule(7 * 86400, "Once Weekly"));
    let extra =
        wprs_hooks::apply_filters(ctx, "cron_schedules", Value::Array(PhpArray::new()), &[]);
    // array_merge( $filtered, $core ): string keys of the core list win.
    let mut merged = PhpArray::new();
    let mut next = 0;
    let sources: [PhpArray; 2] = [
        match extra {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        },
        core,
    ];
    for source in &sources {
        for (k, v) in source.iter() {
            match k {
                Key::Int(_) => {
                    merged.insert(Key::Int(next), v.clone());
                    next += 1;
                }
                Key::String(_) => merged.insert(k.clone(), v.clone()),
            }
        }
    }
    merged
}

fn schedule_interval(schedules: &PhpArray, recurrence: &Value) -> Option<Value> {
    match schedules.get(&array_key(recurrence)) {
        Some(Value::Array(s)) => Some(s.get(&key("interval")).cloned().unwrap_or(Value::Null)),
        Some(Value::Null) | None => None,
        Some(_) => Some(Value::Null),
    }
}

/// wp_schedule_event( $timestamp, $recurrence, $hook, $args, $wp_error )
pub(crate) fn wp_schedule_event(
    ctx: &mut Ctx,
    timestamp: Value,
    recurrence: Value,
    hook: Value,
    args: Value,
    wp_error: bool,
) -> Result<CronResult, Fail> {
    if !valid_timestamp(&timestamp) {
        return Ok(fail(wp_error, INVALID_TIMESTAMP));
    }
    let schedules = wp_get_schedules(ctx);
    let Some(interval) = schedule_interval(&schedules, &recurrence) else {
        return Ok(fail(wp_error, INVALID_SCHEDULE));
    };
    let event = object(vec![
        ("hook", hook),
        ("timestamp", timestamp),
        ("schedule", recurrence),
        ("args", args),
        ("interval", interval),
    ]);
    let pre = wprs_hooks::apply_filters(
        ctx,
        "pre_schedule_event",
        Value::Null,
        &[event.clone(), Value::Bool(wp_error)],
    );
    if pre != Value::Null {
        return Ok(pre_result(
            pre,
            wp_error,
            CronError {
                code: "pre_schedule_event_false",
                message: "A plugin prevented the event from being scheduled.",
            },
        ));
    }
    let event = wprs_hooks::apply_filters(ctx, "schedule_event", event, &[]);
    if !event.to_bool() {
        return Ok(fail(
            wp_error,
            CronError {
                code: "schedule_event_false",
                message: "A plugin disallowed this event.",
            },
        ));
    }
    let k = args_key(&property(&event, "args"))?;
    let mut crons = get_cron_array(ctx)?;
    let mut entry = PhpArray::new();
    entry.insert(key("schedule"), property(&event, "schedule"));
    entry.insert(key("args"), property(&event, "args"));
    entry.insert(key("interval"), property(&event, "interval"));
    put_event(
        &mut crons,
        &array_key(&property(&event, "timestamp")),
        &array_key(&property(&event, "hook")),
        k,
        Value::Array(entry),
    );
    let crons = sort_crons(crons);
    Ok(set_cron_array(ctx, Value::Array(crons), wp_error))
}

/// wp_reschedule_event( $timestamp, $recurrence, $hook, $args, $wp_error )
pub(crate) fn wp_reschedule_event(
    ctx: &mut Ctx,
    timestamp: Value,
    recurrence: Value,
    hook: Value,
    args: Value,
    wp_error: bool,
) -> Result<CronResult, Fail> {
    if !valid_timestamp(&timestamp) {
        return Ok(fail(wp_error, INVALID_TIMESTAMP));
    }
    let schedules = wp_get_schedules(ctx);
    let mut interval = schedule_interval(&schedules, &recurrence).unwrap_or(Value::Int(0));
    if interval == Value::Int(0)
        && let Some(event) =
            wp_get_scheduled_event(ctx, hook.clone(), args.clone(), timestamp.clone())?
        && let Value::Object { properties, .. } = &event
        && let Some(found) = properties
            .get(&key("interval"))
            .filter(|v| **v != Value::Null)
    {
        interval = found.clone();
    }
    let event = object(vec![
        ("hook", hook.clone()),
        ("timestamp", timestamp.clone()),
        ("schedule", recurrence.clone()),
        ("args", args.clone()),
        ("interval", interval.clone()),
    ]);
    let pre = wprs_hooks::apply_filters(
        ctx,
        "pre_reschedule_event",
        Value::Null,
        &[event, Value::Bool(wp_error)],
    );
    if pre != Value::Null {
        return Ok(pre_result(
            pre,
            wp_error,
            CronError {
                code: "pre_reschedule_event_false",
                message: "A plugin prevented the event from being rescheduled.",
            },
        ));
    }
    if interval == Value::Int(0) {
        return Ok(fail(wp_error, INVALID_SCHEDULE));
    }
    let now = now(ctx);
    let interval_n = interval.to_int();
    let ts = timestamp.to_int();
    let next = if ts >= now {
        now + interval_n
    } else if interval_n != 0 {
        now + (interval_n - ((now - ts) % interval_n))
    } else {
        return Err("modulo by zero".into());
    };
    wp_schedule_event(ctx, Value::Int(next), recurrence, hook, args, wp_error)
}

/// wp_unschedule_event( $timestamp, $hook, $args, $wp_error )
pub(crate) fn wp_unschedule_event(
    ctx: &mut Ctx,
    timestamp: Value,
    hook: Value,
    args: Value,
    wp_error: bool,
) -> Result<CronResult, Fail> {
    if !valid_timestamp(&timestamp) {
        return Ok(fail(wp_error, INVALID_TIMESTAMP));
    }
    let pre = wprs_hooks::apply_filters(
        ctx,
        "pre_unschedule_event",
        Value::Null,
        &[
            timestamp.clone(),
            hook.clone(),
            args.clone(),
            Value::Bool(wp_error),
        ],
    );
    if pre != Value::Null {
        return Ok(pre_result(
            pre,
            wp_error,
            CronError {
                code: "pre_unschedule_event_false",
                message: "A plugin prevented the event from being unscheduled.",
            },
        ));
    }
    let mut crons = get_cron_array(ctx)?;
    let k = args_key(&args)?;
    let tk = array_key(&timestamp);
    let hk = array_key(&hook);
    // unset() on missing keys autovivifies nothing; the empty checks then
    // drop the hook and the timestamp entries.
    let mut at_time = sub_array(&crons, &tk);
    let time_existed = crons.get(&tk).is_some();
    let mut at_hook = sub_array(&at_time, &hk);
    at_hook.remove(&k);
    if crons.get(&tk).is_some_and(|v| matches!(v, Value::Array(_))) {
        if at_hook.is_empty() {
            at_time.remove(&hk);
        } else {
            at_time.insert(hk.clone(), Value::Array(at_hook));
        }
        crons.insert(tk.clone(), Value::Array(at_time.clone()));
    }
    if time_existed && at_time.is_empty() {
        crons.remove(&tk);
    }
    Ok(set_cron_array(ctx, Value::Array(crons), wp_error))
}

/// wp_clear_scheduled_hook( $hook, $args, $wp_error ) for array arguments.
pub(crate) fn wp_clear_scheduled_hook(
    ctx: &mut Ctx,
    hook: Value,
    args: Value,
    wp_error: bool,
) -> Result<CronResult, Fail> {
    if !matches!(args, Value::Array(_)) {
        return Err("wp_clear_scheduled_hook with discrete arguments".into());
    }
    let pre = wprs_hooks::apply_filters(
        ctx,
        "pre_clear_scheduled_hook",
        Value::Null,
        &[hook.clone(), args.clone(), Value::Bool(wp_error)],
    );
    if pre != Value::Null {
        return Ok(pre_result(
            pre,
            wp_error,
            CronError {
                code: "pre_clear_scheduled_hook_false",
                message: "A plugin prevented the hook from being cleared.",
            },
        ));
    }
    let crons = get_cron_array(ctx)?;
    if crons.is_empty() {
        return Ok(Ok(Value::Int(0)));
    }
    let k = args_key(&args)?;
    let hk = array_key(&hook);
    let mut results: Vec<CronResult> = Vec::new();
    for (timestamp, cron) in crons.iter() {
        if has_event(cron, &hk, &k) {
            results.push(wp_unschedule_event(
                ctx,
                key_value(timestamp),
                hook.clone(),
                args.clone(),
                true,
            )?);
        }
    }
    if let Some(Err(error)) = results.iter().find(|r| r.is_err()) {
        if wp_error {
            return Ok(Err(error.clone()));
        }
        return Ok(Ok(Value::Bool(false)));
    }
    Ok(Ok(Value::Int(results.len() as i64)))
}

/// wp_unschedule_hook( $hook, $wp_error )
pub(crate) fn wp_unschedule_hook(
    ctx: &mut Ctx,
    hook: Value,
    wp_error: bool,
) -> Result<CronResult, Fail> {
    let pre = wprs_hooks::apply_filters(
        ctx,
        "pre_unschedule_hook",
        Value::Null,
        &[hook.clone(), Value::Bool(wp_error)],
    );
    if pre != Value::Null {
        return Ok(pre_result(
            pre,
            wp_error,
            CronError {
                code: "pre_unschedule_hook_false",
                message: "A plugin prevented the hook from being cleared.",
            },
        ));
    }
    let mut crons = get_cron_array(ctx)?;
    if crons.is_empty() {
        return Ok(Ok(Value::Int(0)));
    }
    let hk = array_key(&hook);
    let mut results: Vec<i64> = Vec::new();
    let timestamps: Vec<Key> = crons.iter().map(|(k, _)| k.clone()).collect();
    for timestamp in timestamps {
        let Some(entry) = crons.get(&timestamp).cloned() else {
            continue;
        };
        match entry {
            Value::Array(mut hooks) => {
                if let Some(events) = hooks.get(&hk).filter(|v| v.to_bool()) {
                    let count = match events {
                        Value::Array(a) => a.iter().count() as i64,
                        _ => 1,
                    };
                    results.push(count);
                }
                hooks.remove(&hk);
                if hooks.is_empty() {
                    crons.remove(&timestamp);
                } else {
                    crons.insert(timestamp, Value::Array(hooks));
                }
            }
            other => {
                if !other.to_bool() {
                    crons.remove(&timestamp);
                }
            }
        }
    }
    if results.is_empty() {
        return Ok(Ok(Value::Int(0)));
    }
    let set = set_cron_array(ctx, Value::Array(crons), wp_error);
    Ok(match set {
        Ok(Value::Bool(true)) => Ok(Value::Int(results.iter().sum())),
        other => other,
    })
}

/// wp_get_scheduled_event( $hook, $args, $timestamp ): a stdClass event.
pub(crate) fn wp_get_scheduled_event(
    ctx: &mut Ctx,
    hook: Value,
    args: Value,
    timestamp: Value,
) -> Result<Option<Value>, Fail> {
    let pre = wprs_hooks::apply_filters(
        ctx,
        "pre_get_scheduled_event",
        Value::Null,
        &[hook.clone(), args.clone(), timestamp.clone()],
    );
    if pre != Value::Null {
        return Ok(Some(pre));
    }
    if timestamp != Value::Null && !is_numeric(&timestamp) {
        return Ok(None);
    }
    let crons = get_cron_array(ctx)?;
    if crons.is_empty() {
        return Ok(None);
    }
    let k = args_key(&args)?;
    let hk = array_key(&hook);
    let timestamp = if !timestamp.to_bool() {
        let found = crons
            .iter()
            .find(|(_, cron)| has_event(cron, &hk, &k))
            .map(|(t, _)| key_value(t));
        match found {
            Some(t) if t.to_bool() => t,
            _ => return Ok(None),
        }
    } else {
        if !crons
            .get(&array_key(&timestamp))
            .is_some_and(|c| has_event(c, &hk, &k))
        {
            return Ok(None);
        }
        timestamp
    };
    let entry = match crons.get(&array_key(&timestamp)) {
        Some(Value::Array(hooks)) => match hooks.get(&hk) {
            Some(Value::Array(events)) => events.get(&k).cloned().unwrap_or(Value::Null),
            _ => Value::Null,
        },
        _ => Value::Null,
    };
    let field = |name: &str| match &entry {
        Value::Array(e) => e.get(&key(name)).cloned(),
        _ => None,
    };
    let mut pairs = vec![
        ("hook", hook),
        ("timestamp", timestamp.clone()),
        ("schedule", field("schedule").unwrap_or(Value::Null)),
        ("args", args),
    ];
    if let Some(interval) = field("interval").filter(|v| *v != Value::Null) {
        pairs.push(("interval", interval));
    }
    Ok(Some(object(pairs)))
}

/// wp_next_scheduled( $hook, $args )
pub(crate) fn wp_next_scheduled(ctx: &mut Ctx, hook: Value, args: Value) -> Result<Value, Fail> {
    let Some(event) = wp_get_scheduled_event(ctx, hook.clone(), args.clone(), Value::Null)? else {
        return Ok(Value::Bool(false));
    };
    if !event.to_bool() {
        return Ok(Value::Bool(false));
    }
    let timestamp = property(&event, "timestamp");
    Ok(wprs_hooks::apply_filters(
        ctx,
        "wp_next_scheduled",
        timestamp,
        &[event, hook, args],
    ))
}

/// wp_get_schedule( $hook, $args )
pub(crate) fn wp_get_schedule(ctx: &mut Ctx, hook: Value, args: Value) -> Result<Value, Fail> {
    let schedule = match wp_get_scheduled_event(ctx, hook.clone(), args.clone(), Value::Null)? {
        Some(event) if event.to_bool() => property(&event, "schedule"),
        _ => Value::Bool(false),
    };
    Ok(wprs_hooks::apply_filters(
        ctx,
        "get_schedule",
        schedule,
        &[hook, args],
    ))
}

/// wp_get_ready_cron_jobs()
pub(crate) fn wp_get_ready_cron_jobs(ctx: &mut Ctx) -> Result<Value, Fail> {
    let pre = wprs_hooks::apply_filters(ctx, "pre_get_ready_cron_jobs", Value::Null, &[]);
    if pre != Value::Null {
        return Ok(pre);
    }
    let crons = get_cron_array(ctx)?;
    let now = now(ctx) as f64;
    let mut results = PhpArray::new();
    for (timestamp, hooks) in crons.iter() {
        if key_number(timestamp) > now {
            break;
        }
        results.insert(timestamp.clone(), hooks.clone());
    }
    Ok(Value::Array(results))
}

/// wp-includes/cron.php::spawn_cron( $gmt_time ).
pub(crate) fn spawn_cron(ctx: &mut Ctx, mut gmt_time: f64) -> Result<bool, Fail> {
    if gmt_time == 0.0 {
        gmt_time = now(ctx) as f64;
    }
    let mut lock =
        match wprs_options::transients::get(ctx, "doing_cron").map_err(|e| e.to_string())? {
            Value::Float(f) => f,
            Value::Int(i) => i as f64,
            Value::String(s) => String::from_utf8_lossy(&s)
                .trim()
                .parse::<f64>()
                .unwrap_or(0.0),
            _ => 0.0,
        };
    if lock > gmt_time + 10.0 * MINUTE_IN_SECONDS as f64 {
        lock = 0.0;
    }
    if lock + MINUTE_IN_SECONDS as f64 > gmt_time {
        return Ok(false);
    }
    let crons = wp_get_ready_cron_jobs(ctx)?;
    let Value::Array(cron_arr) = crons else {
        return Ok(false);
    };
    let Some((first_key, _)) = cron_arr.iter().next() else {
        return Ok(false);
    };
    if key_number(first_key) > gmt_time {
        return Ok(false);
    }
    let doing_wp_cron = format!("{gmt_time:.22}");
    let _ = wprs_options::transients::set(ctx, "doing_cron", text(&doing_wp_cron), &Value::Int(0))
        .map_err(|e| e.to_string())?;
    let site_url = match wprs_options::get(ctx, "siteurl", None).map_err(|e| e.to_string())? {
        Value::String(s) => String::from_utf8_lossy(&s).trim_end_matches('/').to_owned(),
        _ => String::new(),
    };
    let cron_url = format!("{site_url}/wp-cron.php?doing_wp_cron={doing_wp_cron}");
    let sslverify = wprs_hooks::apply_filters(
        ctx,
        "https_local_ssl_verify",
        Value::Bool(false),
        &[text(&cron_url)],
    );
    let mut args = PhpArray::new();
    args.insert(key("timeout"), Value::Float(0.01));
    args.insert(key("blocking"), Value::Bool(false));
    args.insert(key("sslverify"), sslverify);
    let mut req = PhpArray::new();
    req.insert(key("url"), text(&cron_url));
    req.insert(key("key"), text(&doing_wp_cron));
    req.insert(key("args"), Value::Array(args));
    let cron_request = wprs_hooks::apply_filters(
        ctx,
        "cron_request",
        Value::Array(req),
        &[text(&doing_wp_cron)],
    );
    let (req_url, req_args) = match &cron_request {
        Value::Array(arr) => (
            arr.get(&key("url")).cloned().unwrap_or_else(|| text("")),
            arr.get(&key("args"))
                .cloned()
                .unwrap_or_else(|| Value::Array(PhpArray::new())),
        ),
        _ => (text(""), Value::Array(PhpArray::new())),
    };
    let pre = wprs_hooks::apply_filters(
        ctx,
        "pre_http_request",
        Value::Bool(false),
        &[req_args, req_url],
    );
    if pre != Value::Bool(false) {
        let is_err = matches!(&pre, Value::Object { class, .. } if class == "WP_Error");
        return Ok(!is_err);
    }
    Ok(true)
}
