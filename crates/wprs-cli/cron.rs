//! `wp cron event` and `wp cron schedule` (wp-cli/cron-command
//! Cron_Event_Command and Cron_Schedule_Command, WP-CLI 2.11.0), over a
//! port of the wp-includes/cron.php functions they call.
//!
//! `wp cron event run` only runs hooks with no callbacks: core cron hooks
//! (update checks, pings, scheduled deletes) and plugin callbacks refuse
//! before anything is changed. `wp cron test` (an HTTP loopback) is not
//! ported. `<next-run>` accepts what is numeric, empty, `now`, `+N unit`
//! (second to week) and `Y-m-d H:i:s`; other strtotime() forms refuse.

use super::format::{Formatter, arg_string, truthy};
use super::{Arg, Assoc, Cli, Command, Halt, Param, unsupported};
use wprs_hooks::HookContext;
use wprs_options::transients::TransientContext;
use wprs_php::{Key, PhpArray, Value};

const LIST_FORMATS: &[&str] = &["table", "csv", "ids", "json", "count", "yaml"];

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "cron event",
        alias: None,
        synopsis: "<command>",
        params: &[],
        run: None,
    },
    Command {
        path: "cron schedule",
        alias: None,
        synopsis: "<command>",
        params: &[],
        run: None,
    },
    Command {
        path: "cron event delete",
        alias: None,
        synopsis: "[<hook>...] [--due-now] [--exclude=<hooks>] [--all]",
        params: &[],
        run: Some(delete),
    },
    Command {
        path: "cron event list",
        alias: None,
        synopsis: "[--fields=<fields>] [--<field>=<value>] [--field=<field>] [--format=<format>]",
        params: &[Param {
            name: "format",
            desc: "Render output in a particular format.",
            options: LIST_FORMATS,
            default: Some("table"),
        }],
        run: Some(list),
    },
    Command {
        path: "cron event run",
        alias: None,
        synopsis: "[<hook>...] [--due-now] [--exclude=<hooks>] [--all]",
        params: &[],
        run: Some(run),
    },
    Command {
        path: "cron event schedule",
        alias: None,
        synopsis: "<hook> [<next-run>] [<recurrence>] [--<field>=<value>]",
        params: &[],
        run: Some(schedule),
    },
    Command {
        path: "cron event unschedule",
        alias: None,
        synopsis: "<hook>",
        params: &[],
        run: Some(unschedule),
    },
    Command {
        path: "cron schedule list",
        alias: None,
        synopsis: "[--fields=<fields>] [--field=<field>] [--format=<format>]",
        params: &[Param {
            name: "format",
            desc: "Render output in a particular format.",
            options: &["table", "csv", "ids", "json", "yaml"],
            default: Some("table"),
        }],
        run: Some(schedule_list),
    },
    Command {
        path: "cron test",
        alias: None,
        synopsis: "",
        params: &[],
        run: Some(test_cron),
    },
];

/// `Cron_Command::test`.
fn test_cron(cli: &mut Cli, _args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    let const_truthy = |name: &str| -> bool {
        match cli.ctx.wp_constants.get(name) {
            Some(crate::config::Constant::Bool(b)) => *b,
            Some(crate::config::Constant::String(s)) => !s.is_empty() && s != "0",
            Some(crate::config::Constant::Integer(n)) => *n != 0,
            None => false,
        }
    };
    if const_truthy("DISABLE_WP_CRON") {
        return Err(
            cli.error("The DISABLE_WP_CRON constant is set to true. WP-Cron spawning is disabled.")
        );
    }
    if const_truthy("ALTERNATE_WP_CRON") {
        cli.warning(
            "The ALTERNATE_WP_CRON constant is set to true. WP-Cron spawning is not asynchronous.",
        );
    }
    Err(unsupported("wp cron test HTTP loopback spawn"))
}

/// Hooks that wp-includes, wp-admin or the bundled plugins give callbacks
/// to; `wp cron event run` refuses them rather than run core jobs (several
/// contact wordpress.org).
const CORE_CRON_HOOKS: &[&str] = &[
    "akismet_approval_fallback",
    "akismet_email_fallback",
    "akismet_schedule_cron_recheck",
    "akismet_scheduled_delete",
    "delete_expired_transients",
    "do_pings",
    "importer_scheduled_cleanup",
    "publish_future_post",
    "recovery_mode_clean_expired_keys",
    "update_network_counts",
    "upgrader_scheduled_cleanup",
    "wp_delete_temp_updater_backups",
    "wp_https_detection",
    "wp_maybe_auto_update",
    "wp_privacy_delete_old_export_files",
    "wp_privacy_personal_data_cleanup_requests",
    "wp_scheduled_auto_draft_delete",
    "wp_scheduled_delete",
    "wp_site_health_scheduled_check",
    "wp_split_shared_term_batch",
    "wp_update_comment_type_batch",
    "wp_update_plugins",
    "wp_update_themes",
    "wp_update_user_counts",
    "wp_version_check",
];

const EVENT_FIELDS: &[&str] = &["hook", "next_run_gmt", "next_run_relative", "recurrence"];

fn option_error(error: wprs_options::OptionError) -> Halt {
    match error {
        wprs_options::OptionError::Unsupported(part) => unsupported(part),
        other => super::error(&format!("wprs: {other}")),
    }
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn key_text(key: &Key) -> String {
    match key {
        Key::Int(n) => n.to_string(),
        Key::String(s) => String::from_utf8_lossy(s).into_owned(),
    }
}

fn refuse_hooked(cli: &mut Cli, hook: &str) -> Result<(), Halt> {
    if cli.ctx.hooks().has(hook, None, None).to_bool() {
        return Err(unsupported(format_args!("the {hook} hook")));
    }
    Ok(())
}

fn now(cli: &mut Cli) -> Result<i64, Halt> {
    cli.ctx.unix_time().map_err(option_error)
}

/// Utils\pluralize( $noun, $count ).
fn pluralize(noun: &str, count: i64) -> String {
    if count == 1 {
        noun.to_string()
    } else {
        format!("{noun}s")
    }
}

/// date( 'Y-m-d H:i:s', $timestamp ) under WordPress's UTC default zone.
fn gmt_date(timestamp: i64) -> String {
    chrono::DateTime::from_timestamp(timestamp, 0)
        .map(|d| d.format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_default()
}

/// get_date_from_gmt( date( 'Y-m-d H:i:s', $timestamp ), 'Y-m-d H:i:s' ).
fn local_date(cli: &mut Cli, timestamp: i64) -> Result<String, Halt> {
    let Some(utc) = chrono::DateTime::from_timestamp(timestamp, 0) else {
        return Err(unsupported("out-of-range cron timestamps"));
    };
    let zone = wprs_options::get(&mut cli.ctx, "timezone_string", None).map_err(option_error)?;
    if let Value::String(zone) = zone
        && !zone.is_empty()
    {
        let tz = std::str::from_utf8(&zone)
            .ok()
            .and_then(|z| z.parse::<chrono_tz::Tz>().ok())
            .ok_or_else(|| unsupported("an unknown timezone_string"))?;
        return Ok(utc
            .with_timezone(&tz)
            .format("%Y-%m-%d %H:%M:%S")
            .to_string());
    }
    let offset = wprs_options::get(&mut cli.ctx, "gmt_offset", None).map_err(option_error)?;
    let hours = match offset {
        Value::Int(n) => n as f64,
        Value::Float(f) => f,
        Value::String(s) => std::str::from_utf8(&s)
            .ok()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(0.0),
        _ => 0.0,
    };
    let seconds = (hours * 3600.0).round() as i64;
    Ok(gmt_date(timestamp + seconds))
}

/// _get_cron_array() (keys may still be strings: list() warns on them).
fn cron_array(cli: &mut Cli) -> Result<PhpArray, Halt> {
    let Value::Array(mut cron) =
        wprs_options::get(&mut cli.ctx, "cron", None).map_err(option_error)?
    else {
        return Ok(PhpArray::new());
    };
    if cron.get(&key("version")).is_none() {
        return Err(unsupported("_upgrade_cron_array"));
    }
    cron.remove(&key("version"));
    Ok(cron)
}

/// uksort( $crons, 'strnatcasecmp' ) then _set_cron_array(): the
/// update_option() result.
fn set_cron_array(cli: &mut Cli, cron: PhpArray) -> Result<bool, Halt> {
    let mut entries: Vec<(Key, Value)> = cron.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    if entries.iter().any(|(k, _)| matches!(k, Key::String(_))) {
        return Err(unsupported("non-integer cron timestamps"));
    }
    entries.sort_by_key(|(k, _)| match k {
        Key::Int(n) => *n,
        Key::String(_) => 0,
    });
    let mut sorted = PhpArray::new();
    for (k, v) in entries {
        sorted.insert(k, v);
    }
    sorted.insert(key("version"), Value::Int(2));
    wprs_options::update(
        &mut cli.ctx,
        "cron",
        Value::Array(sorted),
        &Value::Bool(true),
    )
    .map_err(option_error)
}

/// md5( serialize( $args ) ).
fn args_key(args: &PhpArray) -> Result<Key, Halt> {
    let serialized = wprs_php::storage::php_serialize(&Value::Array(args.clone()))
        .map_err(|e| unsupported(format_args!("serializing these cron arguments ({e})")))?;
    Ok(Key::from_bytes(
        wprs_php::functions::md5_hex(&serialized).into_bytes(),
    ))
}

/// wp_get_schedules() as (name, interval, display), in core's order.
fn schedules(cli: &mut Cli) -> Result<Vec<(&'static str, i64, &'static str)>, Halt> {
    refuse_hooked(cli, "cron_schedules")?;
    Ok(vec![
        ("hourly", 3600, "Once Hourly"),
        ("twicedaily", 43200, "Twice Daily"),
        ("daily", 86400, "Once Daily"),
        ("weekly", 604_800, "Once Weekly"),
    ])
}

fn schedule_interval(cli: &mut Cli, recurrence: &str) -> Result<Option<i64>, Halt> {
    Ok(schedules(cli)?
        .into_iter()
        .find(|(name, _, _)| *name == recurrence)
        .map(|(_, interval, _)| interval))
}

/// The instance array stored under crons[ time ][ hook ][ key ].
fn instance(schedule: Option<(&str, i64)>, args: &PhpArray) -> Value {
    let mut entry = PhpArray::new();
    match schedule {
        Some((name, interval)) => {
            entry.insert(key("schedule"), Value::String(name.as_bytes().to_vec()));
            entry.insert(key("args"), Value::Array(args.clone()));
            entry.insert(key("interval"), Value::Int(interval));
        }
        None => {
            entry.insert(key("schedule"), Value::Bool(false));
            entry.insert(key("args"), Value::Array(args.clone()));
        }
    }
    Value::Array(entry)
}

fn insert_event(cron: &mut PhpArray, timestamp: i64, hook: &str, args_key: Key, entry: Value) {
    let mut events = match cron.get(&Key::Int(timestamp)) {
        Some(Value::Array(events)) => events.clone(),
        _ => PhpArray::new(),
    };
    let mut instances = match events.get(&key(hook)) {
        Some(Value::Array(instances)) => instances.clone(),
        _ => PhpArray::new(),
    };
    instances.insert(args_key, entry);
    events.insert(key(hook), Value::Array(instances));
    cron.insert(Key::Int(timestamp), Value::Array(events));
}

/// wp_schedule_single_event( $timestamp, $hook, $args ).
fn schedule_single_event(
    cli: &mut Cli,
    timestamp: i64,
    hook: &str,
    args: &PhpArray,
) -> Result<bool, Halt> {
    if timestamp <= 0 {
        return Ok(false);
    }
    refuse_hooked(cli, "pre_schedule_event")?;
    let mut cron = cron_array(cli)?;
    let sig = args_key(args)?;
    let now = now(cli)?;
    let min = if timestamp < now + 600 {
        0
    } else {
        timestamp - 600
    };
    let max = if timestamp < now {
        now + 600
    } else {
        timestamp + 600
    };
    for (stamp, events) in cron.iter() {
        let Key::Int(stamp) = stamp else {
            return Err(unsupported("non-integer cron timestamps"));
        };
        if *stamp < min {
            continue;
        }
        if *stamp > max {
            break;
        }
        if let Value::Array(events) = events
            && let Some(Value::Array(instances)) = events.get(&key(hook))
            && instances.get(&sig).is_some()
        {
            return Ok(false);
        }
    }
    refuse_hooked(cli, "schedule_event")?;
    insert_event(&mut cron, timestamp, hook, sig, instance(None, args));
    set_cron_array(cli, cron)
}

/// wp_schedule_event( $timestamp, $recurrence, $hook, $args ).
fn schedule_event(
    cli: &mut Cli,
    timestamp: i64,
    recurrence: &str,
    hook: &str,
    args: &PhpArray,
) -> Result<bool, Halt> {
    if timestamp <= 0 {
        return Ok(false);
    }
    let Some(interval) = schedule_interval(cli, recurrence)? else {
        return Ok(false);
    };
    refuse_hooked(cli, "pre_schedule_event")?;
    refuse_hooked(cli, "schedule_event")?;
    let sig = args_key(args)?;
    let mut cron = cron_array(cli)?;
    insert_event(
        &mut cron,
        timestamp,
        hook,
        sig,
        instance(Some((recurrence, interval)), args),
    );
    set_cron_array(cli, cron)
}

/// wp_unschedule_event( $timestamp, $hook, $args ).
fn unschedule_event(
    cli: &mut Cli,
    timestamp: i64,
    hook: &str,
    args: &PhpArray,
) -> Result<bool, Halt> {
    if timestamp <= 0 {
        return Ok(false);
    }
    refuse_hooked(cli, "pre_unschedule_event")?;
    let mut cron = cron_array(cli)?;
    let sig = args_key(args)?;
    let stamp = Key::Int(timestamp);
    if let Some(Value::Array(events)) = cron.get_mut(&stamp) {
        if let Some(Value::Array(instances)) = events.get_mut(&key(hook)) {
            instances.remove(&sig);
        }
        if events.get(&key(hook)).is_some_and(|v| !v.to_bool()) {
            events.remove(&key(hook));
        }
    }
    if cron.get(&stamp).is_some_and(|v| !v.to_bool()) {
        cron.remove(&stamp);
    }
    set_cron_array(cli, cron)
}

/// wp_reschedule_event( $timestamp, $recurrence, $hook, $args ).
fn reschedule_event(cli: &mut Cli, event: &Event, recurrence: &str) -> Result<bool, Halt> {
    if event.time <= 0 {
        return Ok(false);
    }
    let mut interval = schedule_interval(cli, recurrence)?.unwrap_or(0);
    if interval == 0 {
        // wp_get_scheduled_event( $hook, $args, $timestamp )->interval.
        refuse_hooked(cli, "pre_get_scheduled_event")?;
        let cron = cron_array(cli)?;
        let sig = args_key(&event.args)?;
        if let Some(Value::Array(events)) = cron.get(&Key::Int(event.time))
            && let Some(Value::Array(instances)) = events.get(&key(&event.hook))
            && let Some(Value::Array(found)) = instances.get(&sig)
        {
            interval = found.get(&key("interval")).map_or(0, Value::to_int);
        }
    }
    refuse_hooked(cli, "pre_reschedule_event")?;
    if interval == 0 {
        return Ok(false);
    }
    let now = now(cli)?;
    let timestamp = if event.time >= now {
        now + interval
    } else {
        now + (interval - ((now - event.time) % interval))
    };
    schedule_event(cli, timestamp, recurrence, &event.hook, &event.args)
}

struct Event {
    hook: String,
    time: i64,
    sig: Key,
    args: PhpArray,
    schedule: Value,
    interval: Value,
    recurrence: String,
    next_run: String,
    next_run_gmt: String,
    next_run_relative: String,
}

impl Event {
    fn item(&self) -> PhpArray {
        let mut item = PhpArray::new();
        let string = |s: &str| Value::String(s.as_bytes().to_vec());
        item.insert(key("hook"), string(&self.hook));
        item.insert(key("time"), Value::Int(self.time));
        item.insert(
            key("sig"),
            match &self.sig {
                Key::Int(n) => Value::Int(*n),
                Key::String(s) => Value::String(s.clone()),
            },
        );
        item.insert(key("args"), Value::Array(self.args.clone()));
        item.insert(key("schedule"), self.schedule.clone());
        item.insert(key("interval"), self.interval.clone());
        item.insert(key("recurrence"), string(&self.recurrence));
        item.insert(key("next_run"), string(&self.next_run));
        item.insert(key("next_run_gmt"), string(&self.next_run_gmt));
        item.insert(key("next_run_relative"), string(&self.next_run_relative));
        item
    }
    fn field(&self, name: &str) -> &str {
        match name {
            "hook" => &self.hook,
            "next_run_gmt" => &self.next_run_gmt,
            "next_run_relative" => &self.next_run_relative,
            _ => &self.recurrence,
        }
    }
}

/// Cron_Event_Command::interval().
fn interval(since: i64) -> String {
    if since <= 0 {
        return "now".into();
    }
    const CHUNKS: &[(i64, &str)] = &[
        (60 * 60 * 24 * 365, "year"),
        (60 * 60 * 24 * 30, "month"),
        (60 * 60 * 24 * 7, "week"),
        (60 * 60 * 24, "day"),
        (60 * 60, "hour"),
        (60, "minute"),
        (1, "second"),
    ];
    let mut i = 0;
    let mut count = 0;
    while i < CHUNKS.len() {
        count = since / CHUNKS[i].0;
        if count != 0 {
            break;
        }
        i += 1;
    }
    let (seconds, name) = CHUNKS[i.min(CHUNKS.len() - 1)];
    let mut output = format!("{count} {}", pluralize(name, count));
    if i + 1 < CHUNKS.len() {
        let (seconds2, name2) = CHUNKS[i + 1];
        let count2 = (since - seconds * count) / seconds2;
        if count2 != 0 {
            output.push_str(&format!(" {count2} {}", pluralize(name2, count2)));
        }
    }
    output
}

/// Cron_Event_Command::get_cron_events(): None for the "no events" error.
fn cron_events(cli: &mut Cli) -> Result<Option<Vec<Event>>, Halt> {
    let cron = cron_array(cli)?;
    if cron.is_empty() {
        return Ok(None);
    }
    let names: Vec<(&str, i64)> = schedules(cli)?
        .into_iter()
        .map(|(name, interval, _)| (name, interval))
        .collect();
    let now = now(cli)?;
    let mut events = Vec::new();
    for (time, hooks) in cron.iter() {
        let time = match time {
            Key::Int(n) => *n,
            Key::String(s) => {
                cli.warning(&format!(
                    "Ignoring incorrectly registered cron event \"{}\".",
                    String::from_utf8_lossy(s)
                ));
                continue;
            }
        };
        let Value::Array(hooks) = hooks else {
            return Err(unsupported("a malformed cron array"));
        };
        for (hook, instances) in hooks.iter() {
            let Value::Array(instances) = instances else {
                return Err(unsupported("a malformed cron array"));
            };
            for (sig, data) in instances.iter() {
                let Value::Array(data) = data else {
                    return Err(unsupported("a malformed cron array"));
                };
                let args = match data.get(&key("args")) {
                    Some(Value::Array(args)) => args.clone(),
                    _ => return Err(unsupported("cron events with non-array args")),
                };
                let schedule = data.get(&key("schedule")).cloned().unwrap_or(Value::Null);
                let interval_value = data.get(&key("interval")).cloned().unwrap_or(Value::Null);
                let recurrence = match &schedule {
                    Value::String(s) if names.iter().any(|(n, _)| n.as_bytes() == s.as_slice()) => {
                        interval(interval_value.to_int())
                    }
                    _ => "Non-repeating".into(),
                };
                events.push(Event {
                    hook: key_text(hook),
                    time,
                    sig: sig.clone(),
                    args,
                    schedule,
                    interval: interval_value,
                    recurrence,
                    next_run: local_date(cli, time)?,
                    next_run_gmt: gmt_date(time),
                    next_run_relative: interval(time - now),
                });
            }
        }
    }
    Ok(Some(events))
}

fn list(cli: &mut Cli, _: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let mut formatter = Formatter::new(assoc, EVENT_FIELDS);
    let mut events = cron_events(cli)?.unwrap_or_default();
    events.retain(|event| {
        EVENT_FIELDS.iter().all(|field| match assoc.get(field) {
            Some(Arg::Str(want)) if !want.is_empty() && want != "0" => event.field(field) == want,
            Some(Arg::Bool(true)) => false,
            _ => true,
        })
    });
    if formatter.format() == "ids" {
        let hooks: Vec<&str> = events.iter().map(|e| e.hook.as_str()).collect();
        super::format::out(hooks.join(" ").as_bytes());
        return Ok(());
    }
    formatter.display_items(cli, events.iter().map(Event::item).collect())
}

/// Utils\get_flag_value() as a boolean.
fn flag(assoc: &Assoc, name: &str) -> bool {
    assoc.get(name).is_some_and(|a| truthy(&arg_string(a)))
}

/// Cron_Event_Command::get_selected_cron_events(): None for the "no
/// events" error.
fn selected_events(
    cli: &mut Cli,
    args: &[String],
    assoc: &Assoc,
) -> Result<Option<Vec<Event>>, Halt> {
    let due_now = flag(assoc, "due-now");
    let all = flag(assoc, "all");
    if args.is_empty() && !due_now && !all {
        return Err(cli.error("Please specify one or more cron events, or use --due-now/--all."));
    }
    if !args.is_empty() && all {
        return Err(cli.error("Please either specify cron events, or use --all."));
    }
    if due_now && all {
        return Err(cli.error("Please use either --due-now or --all."));
    }
    let Some(mut events) = cron_events(cli)? else {
        return Ok(None);
    };
    for hook in args {
        if !events.iter().any(|e| &e.hook == hook) {
            return Err(cli.error(&format!("Invalid cron event '{hook}'")));
        }
    }
    if let Some(exclude) = assoc.get("exclude").map(arg_string).filter(|e| truthy(e)) {
        let exclude: Vec<&str> = exclude.split(',').collect();
        events.retain(|e| !exclude.contains(&e.hook.as_str()));
    }
    if due_now {
        events.retain(|e| {
            (args.is_empty() || args.contains(&e.hook)) && e.next_run_relative == "now"
        });
    } else if !all {
        events.retain(|e| args.contains(&e.hook));
    }
    Ok(Some(events))
}

const NO_EVENTS: &str = "You currently have no scheduled cron events.";

/// round( $seconds, 3 ) printed with %s.
fn elapsed_text(seconds: f64) -> String {
    let rounded = (seconds * 1000.0).round() / 1000.0;
    let text = format!("{rounded:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".into()
    } else {
        text.into()
    }
}

fn run(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let Some(events) = selected_events(cli, args, assoc)? else {
        return Err(cli.error(NO_EVENTS));
    };
    // do_action_ref_array( $hook, $args ) must find nothing to call.
    for event in &events {
        if CORE_CRON_HOOKS.contains(&event.hook.as_str())
            || cli.ctx.hooks().has(&event.hook, None, None).to_bool()
        {
            return Err(unsupported(format_args!(
                "running the {} cron hook's callbacks",
                event.hook
            )));
        }
    }
    let mut executed = 0;
    for event in &events {
        let start = std::time::SystemTime::now();
        if let Value::String(recurrence) = &event.schedule {
            let recurrence = String::from_utf8_lossy(recurrence).into_owned();
            reschedule_event(cli, event, &recurrence)?;
        } else if !matches!(event.schedule, Value::Bool(false)) {
            return Err(unsupported("cron events with a non-string schedule"));
        }
        unschedule_event(cli, event.time, &event.hook, &event.args)?;
        let total = start.elapsed().map_or(0.0, |d| d.as_secs_f64());
        executed += 1;
        cli.log(
            format!(
                "Executed the cron event '{}' in {}s.",
                event.hook,
                elapsed_text(total)
            )
            .as_bytes(),
        );
    }
    let noun = if executed == 1 {
        "cron event"
    } else {
        "cron events"
    };
    cli.success(&format!("Executed a total of {executed} {noun}."));
    Ok(())
}

fn delete(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let Some(events) = selected_events(cli, args, assoc)? else {
        return Err(cli.error(NO_EVENTS));
    };
    let mut deleted = 0;
    for event in &events {
        // Cron_Event_Command::delete_event().
        let cron = cron_array(cli)?;
        let exists = matches!(
            cron.get(&Key::Int(event.time)),
            Some(Value::Array(hooks)) if matches!(
                hooks.get(&key(&event.hook)),
                Some(Value::Array(instances)) if instances.get(&event.sig).is_some()
            )
        );
        if exists {
            unschedule_event(cli, event.time, &event.hook, &event.args)?;
            deleted += 1;
        } else {
            cli.warning(&format!(
                "Failed to the delete the cron event '{}'.",
                event.hook
            ));
        }
    }
    cli.success(&format!(
        "Deleted a total of {deleted} {}.",
        pluralize("cron event", deleted)
    ));
    Ok(())
}

/// strtotime( $next_run ) for the forms wprs parses.
fn strtotime(cli: &mut Cli, text: &str) -> Result<i64, Halt> {
    let now = now(cli)?;
    let trimmed = text.trim();
    if trimmed.eq_ignore_ascii_case("now") {
        return Ok(now);
    }
    if let Ok(date) = chrono::NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S") {
        return Ok(date.and_utc().timestamp());
    }
    let relative = trimmed
        .strip_prefix('+')
        .map(|r| (1, r))
        .or_else(|| trimmed.strip_prefix('-').map(|r| (-1, r)));
    if let Some((sign, rest)) = relative
        && let Some((number, unit)) = rest.trim().split_once(' ')
        && let Ok(number) = number.parse::<i64>()
    {
        let unit = unit.trim().to_ascii_lowercase();
        let unit = unit.strip_suffix('s').unwrap_or(&unit);
        let seconds = match unit {
            "sec" | "second" => Some(1),
            "min" | "minute" => Some(60),
            "hour" => Some(3600),
            "day" => Some(86400),
            "week" => Some(604_800),
            _ => None,
        };
        if let Some(seconds) = seconds {
            return Ok(now + sign * number * seconds);
        }
    }
    Err(unsupported(format_args!("strtotime( '{text}' )")))
}

fn schedule(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let mut event_args = PhpArray::new();
    let mut string_key = false;
    // WP-CLI array_merge()s the associative arguments, which renumbers
    // integer keys from 0.
    let mut next_index = 0;
    for (name, value) in assoc.iter() {
        let k = match key(name) {
            Key::Int(_) => {
                next_index += 1;
                Key::Int(next_index - 1)
            }
            other => {
                string_key = true;
                other
            }
        };
        let value = match value {
            Arg::Str(s) => Value::String(s.as_bytes().to_vec()),
            Arg::Bool(b) => Value::Bool(*b),
        };
        event_args.insert(k, value);
    }
    if string_key {
        cli.warning("Numeric keys should be used for the hook arguments.");
    }
    let hook = &args[0];
    let next_run = args.get(1).map_or("now", String::as_str);
    let recurrence = args.get(2).map_or("", String::as_str);
    let timestamp = if next_run.is_empty() || next_run == "0" {
        now(cli)?
    } else {
        match Value::String(next_run.as_bytes().to_vec()).numeric_value() {
            Some(Value::Int(n)) => n.unsigned_abs() as i64,
            Some(Value::Float(f)) => (f.trunc() as i64).unsigned_abs() as i64,
            Some(_) => return Err(unsupported("this numeric next-run")),
            None => strtotime(cli, next_run)?,
        }
    };
    if timestamp == 0 {
        return Err(cli.error(&format!("'{next_run}' is not a valid datetime.")));
    }
    let scheduled = if !recurrence.is_empty() && recurrence != "0" {
        if schedule_interval(cli, recurrence)?.is_none() {
            return Err(cli.error(&format!(
                "'{recurrence}' is not a valid schedule name for recurrence."
            )));
        }
        schedule_event(cli, timestamp, recurrence, hook, &event_args)?
    } else {
        schedule_single_event(cli, timestamp, hook, &event_args)?
    };
    if scheduled {
        cli.success(&format!(
            "Scheduled event with hook '{hook}' for {} GMT.",
            gmt_date(timestamp)
        ));
        Ok(())
    } else {
        Err(cli.error("Event not scheduled."))
    }
}

fn unschedule(cli: &mut Cli, args: &[String], _: &Assoc) -> Result<(), Halt> {
    let hook = &args[0];
    // wp_unschedule_hook( $hook ).
    refuse_hooked(cli, "pre_unschedule_hook")?;
    let mut cron = cron_array(cli)?;
    let mut total = 0i64;
    if !cron.is_empty() {
        let stamps: Vec<Key> = cron.iter().map(|(k, _)| k.clone()).collect();
        for stamp in stamps {
            if let Some(Value::Array(events)) = cron.get_mut(&stamp) {
                if let Some(Value::Array(instances)) = events.get(&key(hook))
                    && !instances.is_empty()
                {
                    total += instances.iter().count() as i64;
                }
                events.remove(&key(hook));
            }
            if cron.get(&stamp).is_some_and(|v| !v.to_bool()) {
                cron.remove(&stamp);
            }
        }
    }
    if total == 0 {
        return Err(cli.error(&format!("No events found for hook '{hook}'.")));
    }
    if !set_cron_array(cli, cron)? {
        return Err(cli.error(&format!("Failed to unschedule events for hook '{hook}.")));
    }
    cli.success(&format!(
        "Unscheduled {total} {} for hook '{hook}'.",
        pluralize("event", total)
    ));
    Ok(())
}

fn schedule_list(cli: &mut Cli, _: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let mut formatter = Formatter::new(assoc, &["name", "display", "interval"]);
    // uasort by interval (stable: core's four are already ascending).
    let mut all = schedules(cli)?;
    all.sort_by_key(|(_, interval, _)| *interval);
    if formatter.format() == "ids" {
        let names: Vec<&str> = all.iter().map(|(n, _, _)| *n).collect();
        super::format::out(names.join(" ").as_bytes());
        return Ok(());
    }
    let items = all
        .into_iter()
        .map(|(name, interval, display)| {
            let mut item = PhpArray::new();
            item.insert(key("interval"), Value::Int(interval));
            item.insert(key("display"), Value::String(display.as_bytes().to_vec()));
            item.insert(key("name"), Value::String(name.as_bytes().to_vec()));
            item
        })
        .collect();
    formatter.display_items(cli, items)
}
