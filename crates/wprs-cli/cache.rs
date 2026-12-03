//! `wp cache` (wp-cli/cache-command Cache_Command, WP-CLI 2.11.0).
//!
//! wprs has no external object cache: each invocation gets the request-local
//! WP_Object_Cache port, so values set by one command are gone by the next,
//! exactly as with the reference's default cache. An invalid key (the
//! `_wp_object_cache_is_valid_key` check) makes the call return false.

use super::{Assoc, Cli, Command, Halt, Param};
use wprs_cache::ObjectCache;
use wprs_php::Value;

const GROUP: Param = Param {
    name: "group",
    desc: "Method for grouping data within the cache which allows the same key to be used across groups.",
    options: &[],
    default: Some("default"),
};
const EXPIRATION: Param = Param {
    name: "expiration",
    desc: "Define how long to keep the value, in seconds. `0` means as long as possible.",
    options: &[],
    default: Some("0"),
};
const OFFSET: Param = Param {
    name: "offset",
    desc: "The amount by which to increment the item's value.",
    options: &[],
    default: Some("1"),
};
const DECR_OFFSET: Param = Param {
    name: "offset",
    desc: "The amount by which to decrement the item's value.",
    options: &[],
    default: Some("1"),
};

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "cache add",
        alias: None,
        synopsis: "<key> <value> [<group>] [<expiration>]",
        params: &[GROUP, EXPIRATION],
        run: Some(add),
    },
    Command {
        path: "cache decr",
        alias: None,
        synopsis: "<key> [<offset>] [<group>]",
        params: &[DECR_OFFSET, GROUP],
        run: Some(decr),
    },
    Command {
        path: "cache delete",
        alias: None,
        synopsis: "<key> [<group>]",
        params: &[GROUP],
        run: Some(delete),
    },
    Command {
        path: "cache flush",
        alias: None,
        synopsis: "",
        params: &[],
        run: Some(flush),
    },
    Command {
        path: "cache flush-group",
        alias: None,
        synopsis: "<group>",
        params: &[],
        run: Some(flush_group),
    },
    Command {
        path: "cache get",
        alias: None,
        synopsis: "<key> [<group>]",
        params: &[GROUP],
        run: Some(get),
    },
    Command {
        path: "cache incr",
        alias: None,
        synopsis: "<key> [<offset>] [<group>]",
        params: &[OFFSET, GROUP],
        run: Some(incr),
    },
    Command {
        path: "cache replace",
        alias: None,
        synopsis: "<key> <value> [<group>] [<expiration>]",
        params: &[GROUP, EXPIRATION],
        run: Some(replace),
    },
    Command {
        path: "cache set",
        alias: None,
        synopsis: "<key> <value> [<group>] [<expiration>]",
        params: &[GROUP, EXPIRATION],
        run: Some(set),
    },
    Command {
        path: "cache supports",
        alias: None,
        synopsis: "<feature>",
        params: &[],
        run: Some(supports),
    },
    Command {
        path: "cache type",
        alias: None,
        synopsis: "",
        params: &[],
        run: Some(kind),
    },
];

fn string(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

/// `(int) $expire`.
fn expire(s: &str) -> i64 {
    string(s).to_int()
}

type Write =
    fn(&mut ObjectCache, &Value, Value, &[u8], i64) -> Result<bool, wprs_cache::InvalidKey>;

fn write(cli: &mut Cli, args: &[String], op: Write) -> bool {
    let (key, value, group, expiration) = (&args[0], &args[1], &args[2], &args[3]);
    op(
        &mut cli.ctx.cache,
        &string(key),
        string(value),
        group.as_bytes(),
        expire(expiration),
    )
    .unwrap_or(false)
}

fn add(cli: &mut Cli, args: &[String], _: &Assoc) -> Result<(), Halt> {
    if !write(cli, args, ObjectCache::add) {
        let (key, group) = (&args[0], &args[2]);
        return Err(cli.error(&format!(
            "Could not add object '{key}' in group '{group}'. Does it already exist?"
        )));
    }
    cli.success(&format!(
        "Added object '{}' in group '{}'.",
        args[0], args[2]
    ));
    Ok(())
}

fn replace(cli: &mut Cli, args: &[String], _: &Assoc) -> Result<(), Halt> {
    if !write(cli, args, ObjectCache::replace) {
        let (key, group) = (&args[0], &args[2]);
        return Err(cli.error(&format!(
            "Could not replace object '{key}' in group '{group}'. Does it not exist?"
        )));
    }
    cli.success(&format!(
        "Replaced object '{}' in group '{}'.",
        args[0], args[2]
    ));
    Ok(())
}

fn set(cli: &mut Cli, args: &[String], _: &Assoc) -> Result<(), Halt> {
    if !write(cli, args, ObjectCache::set) {
        let (key, group) = (&args[0], &args[2]);
        return Err(cli.error(&format!("Could not add object '{key}' in group '{group}'.")));
    }
    cli.success(&format!("Set object '{}' in group '{}'.", args[0], args[2]));
    Ok(())
}

fn adjust(cli: &mut Cli, args: &[String], assoc: &Assoc, subtract: bool) -> Result<(), Halt> {
    let (key, offset, group) = (&args[0], &args[1], &args[2]);
    let value = cli
        .ctx
        .cache
        .adjust(&string(key), &string(offset), group.as_bytes(), subtract)
        .unwrap_or(Value::Bool(false));
    if value == Value::Bool(false) {
        let verb = if subtract {
            "decremented"
        } else {
            "incremented"
        };
        return Err(cli.error(&format!("The value was not {verb}.")));
    }
    super::print_value(&value, assoc)
}

fn incr(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    adjust(cli, args, assoc, false)
}

fn decr(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    adjust(cli, args, assoc, true)
}

fn delete(cli: &mut Cli, args: &[String], _: &Assoc) -> Result<(), Halt> {
    let (key, group) = (&args[0], &args[1]);
    let deleted = cli
        .ctx
        .cache
        .delete(&string(key), group.as_bytes())
        .unwrap_or(false);
    if !deleted {
        return Err(cli.error("The object was not deleted."));
    }
    cli.success("Object deleted.");
    Ok(())
}

fn get(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let (key, group) = (&args[0], &args[1]);
    let value = cli
        .ctx
        .cache
        .get(&string(key), group.as_bytes(), false)
        .map(|lookup| lookup.value)
        .unwrap_or(Value::Bool(false));
    if value == Value::Bool(false) {
        return Err(cli.error(&format!(
            "Object with key '{key}' and group '{group}' not found."
        )));
    }
    super::print_value(&value, assoc)
}

/// Single site only, so the multisite warning never prints.
fn flush(cli: &mut Cli, _: &[String], _: &Assoc) -> Result<(), Halt> {
    cli.ctx.cache.flush();
    cli.success("The cache was flushed.");
    Ok(())
}

fn flush_group(cli: &mut Cli, args: &[String], _: &Assoc) -> Result<(), Halt> {
    let group = &args[0];
    if !cli.ctx.cache.flush_group(group.as_bytes()) {
        return Err(cli.error(&format!("Cache group '{group}' was not flushed.")));
    }
    cli.success(&format!("Cache group '{group}' was flushed."));
    Ok(())
}

/// `WP_CLI::halt( 0 | 1 )`: no output, only the exit status.
fn supports(_: &mut Cli, args: &[String], _: &Assoc) -> Result<(), Halt> {
    Err(Halt(if ObjectCache::supports(&args[0]) {
        0
    } else {
        1
    }))
}

/// `WP_CLI\Utils\wp_get_cache_type()` without an external object cache.
fn kind(cli: &mut Cli, _: &[String], _: &Assoc) -> Result<(), Halt> {
    cli.line(b"Default");
    Ok(())
}
