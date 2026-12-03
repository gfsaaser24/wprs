//! `wp transient` (wp-cli/cache-command Transient_Command, WP-CLI 2.11.0).
//!
//! wprs has no external object cache, so `wp_using_ext_object_cache()` is
//! false: transients live in the options table and the object-cache warnings
//! never print.

use super::format::{Formatter, arg_string, truthy};
use super::option::{like_pattern, quoted, wordpress_text};
use super::{Arg, Assoc, Cli, Command, Halt, Param, unsupported};
use wprs_hooks::HookContext;
use wprs_options::OptionError;
use wprs_options::transients::TransientContext;
use wprs_php::{Key, PhpArray, Value};

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "transient delete",
        alias: None,
        synopsis: "[<key>] [--network] [--all] [--expired]",
        params: &[],
        run: Some(delete),
    },
    Command {
        path: "transient get",
        alias: None,
        synopsis: "<key> [--format=<format>] [--network]",
        params: &[Param {
            name: "format",
            desc: "Render output in a particular format.",
            options: &["table", "csv", "json", "yaml"],
            default: Some("table"),
        }],
        run: Some(get),
    },
    Command {
        path: "transient list",
        alias: None,
        synopsis: "[--search=<pattern>] [--exclude=<pattern>] [--network] [--unserialize] [--human-readable] [--fields=<fields>] [--format=<format>]",
        params: &[Param {
            name: "format",
            desc: "The serialization format for the value.",
            options: &["table", "json", "csv", "count", "yaml"],
            default: Some("table"),
        }],
        run: Some(list),
    },
    Command {
        path: "transient set",
        alias: None,
        synopsis: "<key> <value> [<expiration>] [--network]",
        params: &[],
        run: Some(set),
    },
    Command {
        path: "transient type",
        alias: None,
        synopsis: "",
        params: &[],
        run: Some(kind),
    },
];

fn transient_error(error: OptionError) -> Halt {
    match error {
        OptionError::Unsupported(part) => unsupported(part),
        other => super::error(&format!("wprs: {other}")),
    }
}

/// Utils\get_flag_value( $assoc_args, $flag ): PHP truthiness of the value.
fn flag(assoc: &Assoc, name: &str) -> bool {
    assoc.get(name).is_some_and(|a| truthy(&arg_string(a)))
}

fn get_transient(cli: &mut Cli, key: &str, network: bool) -> Result<Value, Halt> {
    if network {
        wprs_options::site_transients::get(&mut cli.ctx, key)
    } else {
        wprs_options::transients::get(&mut cli.ctx, key)
    }
    .map_err(transient_error)
}

fn get(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let key = &args[0];
    let value = get_transient(cli, key, flag(assoc, "network"))?;
    if value == Value::Bool(false) {
        cli.warning(&format!("Transient with key \"{key}\" is not set."));
        return Ok(());
    }
    super::print_value(&value, assoc)
}

fn set(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let key = args[0].as_str();
    let value = Value::String(args[1].clone().into_bytes());
    let expiration = match args.get(2) {
        Some(e) => Value::String(e.clone().into_bytes()),
        None => Value::Int(0),
    };
    let set = if flag(assoc, "network") {
        wprs_options::site_transients::set(&mut cli.ctx, key, value, &expiration)
    } else {
        wprs_options::transients::set(&mut cli.ctx, key, value, &expiration)
    }
    .map_err(transient_error)?;
    if set {
        cli.success("Transient added.");
        Ok(())
    } else {
        Err(cli.error("Transient could not be set."))
    }
}

fn delete(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let network = flag(assoc, "network");
    // `true === $all`: only a bare --all, not --all=1.
    if matches!(assoc.get("all"), Some(Arg::Bool(true))) {
        return delete_all(cli, network);
    }
    if matches!(assoc.get("expired"), Some(Arg::Bool(true))) {
        return delete_expired(cli, network);
    }
    let key = match args.first() {
        Some(key) if truthy(key) => key.as_str(),
        _ => return Err(cli.error("Please specify transient key, or use --all or --expired.")),
    };
    let deleted = if network {
        wprs_options::site_transients::delete(&mut cli.ctx, key)
    } else {
        wprs_options::transients::delete(&mut cli.ctx, key)
    }
    .map_err(transient_error)?;
    if deleted {
        cli.success("Transient deleted.");
        return Ok(());
    }
    if get_transient(cli, key, network)?.to_bool() {
        Err(cli.error("Transient was not deleted even though the transient appears to exist."))
    } else {
        cli.warning("Transient was not deleted; however, the transient does not appear to exist.");
        Ok(())
    }
}

fn kind(cli: &mut Cli, _: &[String], _: &Assoc) -> Result<(), Halt> {
    cli.line(b"Transients are saved to the database.");
    Ok(())
}

/// `{$wpdb->options}`.
fn options_table(cli: &Cli) -> Result<String, Halt> {
    cli.ctx
        .database
        .table("options")
        .map_err(|_| unsupported("the options table name"))
}

/// `$wpdb->query()` for a DELETE; its affected-row count.
fn execute(cli: &mut Cli, sql: &str) -> Result<u64, Halt> {
    let database = cli.ctx.database.clone();
    database
        .execute(&mut cli.ctx.connection, sql)
        .map_err(|_| super::error("wprs: could not delete from the options table."))
}

/// The `_transient_` / `_site_transient_` prefix and SUBSTRING offset.
fn prefix(network: bool) -> (&'static str, usize) {
    if network {
        ("_site_transient_", 17)
    } else {
        ("_transient_", 12)
    }
}

/// `$wpdb->prepare( '%s', Utils\esc_like( $text ) . '%' )`.
fn like_prefix(text: &str) -> String {
    let pattern = [like_pattern(text).as_slice(), b"%"].concat();
    String::from_utf8_lossy(&quoted(&pattern)).into_owned()
}

/// A PHP number that is an int, or an int plus one half (`$n / 2` of an odd
/// int).
struct Count {
    whole: i64,
    half: bool,
}

impl Count {
    fn add_half_of(&mut self, n: u64) {
        let n = n as i64;
        self.whole += n / 2;
        if n % 2 == 1 {
            if self.half {
                self.whole += 1;
            }
            self.half = !self.half;
        }
    }
    fn positive(&self) -> bool {
        self.whole > 0 || self.half
    }
    /// sprintf( '%d %s', $count, Utils\pluralize( 'transient', $count ) ).
    fn describe(&self) -> String {
        let noun = if self.whole == 1 && !self.half {
            "transient"
        } else {
            "transients"
        };
        format!("{} {noun}", self.whole)
    }
}

fn delete_expired(cli: &mut Cli, network: bool) -> Result<(), Halt> {
    let table = options_table(cli)?;
    let (prefix, offset) = prefix(network);
    let now = cli.ctx.unix_time().map_err(transient_error)?;
    let sql = format!(
        "DELETE a, b FROM {table} a, {table} b\n\t\t\t\t\t\tWHERE a.option_name LIKE {}\n\t\t\t\t\t\tAND a.option_name NOT LIKE {}\n\t\t\t\t\t\tAND b.option_name = CONCAT( '{prefix}timeout_', SUBSTRING( a.option_name, {offset} ) )\n\t\t\t\t\t\tAND b.option_value < {now}",
        like_prefix(prefix),
        like_prefix(&format!("{prefix}timeout_")),
    );
    let mut count = Count {
        whole: 0,
        half: false,
    };
    count.add_half_of(execute(cli, &sql)?);
    if count.positive() {
        let message = format!(
            "{} deleted from the database.",
            count.describe().replacen(' ', " expired ", 1)
        );
        cli.success(&message);
    } else {
        cli.success("No expired transients found.");
    }
    Ok(())
}

fn delete_all(cli: &mut Cli, network: bool) -> Result<(), Halt> {
    let table = options_table(cli)?;
    let (prefix, offset) = prefix(network);
    let sql = format!(
        "DELETE a, b FROM {table} a, {table} b\n\t\t\t\t\t\tWHERE a.option_name LIKE {}\n\t\t\t\t\t\tAND a.option_name NOT LIKE {}\n\t\t\t\t\t\tAND b.option_name = CONCAT( '{prefix}timeout_', SUBSTRING( a.option_name, {offset} ) )",
        like_prefix(prefix),
        like_prefix(&format!("{prefix}timeout_")),
    );
    let mut count = Count {
        whole: 0,
        half: false,
    };
    count.add_half_of(execute(cli, &sql)?);
    let rest = format!(
        "DELETE FROM {table} WHERE option_name LIKE {}",
        like_prefix(prefix)
    );
    count.whole += execute(cli, &rest)? as i64;
    if count.positive() {
        cli.success(&format!("{} deleted from the database.", count.describe()));
    } else {
        cli.success("No transients found.");
    }
    Ok(())
}

/// Transient_Command::get_transient_expiration.
fn expiration(cli: &mut Cli, name: &[u8], network: bool, human: bool) -> Result<Value, Halt> {
    let (prefix, _) = prefix(network);
    let option = format!("{prefix}timeout_{}", String::from_utf8_lossy(name));
    if option.as_bytes() != [prefix.as_bytes(), b"timeout_", name].concat() {
        return Err(unsupported("a non-UTF-8 transient name"));
    }
    let expiration = wprs_options::get(&mut cli.ctx, &option, None)
        .map_err(transient_error)?
        .to_int();
    if expiration == 0 {
        let text: &[u8] = if human { b"never expires" } else { b"false" };
        return Ok(Value::String(text.to_vec()));
    }
    if !human {
        return Ok(Value::Int(expiration));
    }
    let now = cli.ctx.unix_time().map_err(transient_error)?;
    if now > expiration {
        return Ok(Value::String(b"expired".to_vec()));
    }
    if cli.ctx.hooks().has("human_time_diff", None, None).to_bool() {
        return Err(unsupported(
            "the human_time_diff filter in 'wp transient list'",
        ));
    }
    let diff = crate::admin::human_time_diff(expiration - now);
    Ok(Value::String(diff.into_bytes()))
}

/// `str_replace( array( '_site_transient_', '_transient_' ), '', $name )`.
fn strip_prefixes(name: &[u8]) -> Vec<u8> {
    let mut name = name.to_vec();
    for needle in [b"_site_transient_".as_slice(), b"_transient_"] {
        let mut out = Vec::with_capacity(name.len());
        let mut i = 0;
        while i < name.len() {
            if name[i..].starts_with(needle) {
                i += needle.len();
            } else {
                out.push(name[i]);
                i += 1;
            }
        }
        name = out;
    }
    name
}

fn list(cli: &mut Cli, _: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let network = flag(assoc, "network");
    let unserialize = flag(assoc, "unserialize");
    let human = flag(assoc, "human-readable");
    let pattern = match assoc.get("search") {
        Some(search) => like_pattern(&arg_string(search)),
        None => b"%".to_vec(),
    };
    let exclude = assoc
        .get("exclude")
        .map(|e| like_pattern(&arg_string(e)))
        .unwrap_or_default();
    let (prefix, _) = prefix(network);
    let escaped_prefix = like_pattern(prefix);
    let mut sql = b"WHERE `option_name` LIKE ".to_vec();
    sql.extend_from_slice(&quoted(&[escaped_prefix.as_slice(), &pattern].concat()));
    sql.extend_from_slice(b" AND option_name NOT LIKE ");
    sql.extend_from_slice(&quoted(
        &[like_pattern(&format!("{prefix}timeout_")).as_slice(), b"%"].concat(),
    ));
    if !exclude.is_empty() && exclude != b"0" {
        sql.extend_from_slice(b" AND option_name NOT LIKE ");
        sql.extend_from_slice(&quoted(&[escaped_prefix.as_slice(), &exclude].concat()));
    }
    let Ok(where_sql) = String::from_utf8(sql) else {
        return Err(unsupported("a non-UTF-8 transient pattern"));
    };
    let table = options_table(cli)?;
    let sql = format!(
        "SELECT `option_name` as `name`, `option_value` as `value` FROM {table} {where_sql}"
    );
    let database = cli.ctx.database.clone();
    let rows = database
        .query_rows(&mut cli.ctx.connection, &sql)
        .map_err(|_| super::error("wprs: could not read the options table."))?;
    let mut items = Vec::new();
    for row in rows {
        let column = |name: &str| {
            row.iter()
                .find(|(n, _)| n == name)
                .and_then(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        let name = strip_prefixes(&column("name"));
        let (text, decoded) = wordpress_text(&column("value"))?;
        let expiration = expiration(cli, &name, network, human)?;
        // maybe_unserialize( maybe_serialize( $value ) ) is the stored value.
        let value = if unserialize {
            decoded
        } else {
            Value::String(text)
        };
        let mut item = PhpArray::new();
        item.insert(Key::from_bytes(b"name".to_vec()), Value::String(name));
        item.insert(Key::from_bytes(b"value".to_vec()), value);
        item.insert(Key::from_bytes(b"expiration".to_vec()), expiration);
        items.push(item);
    }
    Formatter::new(assoc, &["name", "value", "expiration"]).display_items(cli, items)
}
