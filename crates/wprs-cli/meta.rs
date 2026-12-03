//! wp-cli/entity-command `WP_CLI\CommandWithMeta` (WP-CLI 2.11.0): the
//! list/get/delete/add/update/pluck/patch subcommands shared by the
//! `wp <object> meta` commands. Each object supplies its meta type, its
//! `check_object_id` and the ID its write wrappers act on.

use super::format::{Formatter, arg_string, truthy};
use super::option::{PatchAction, PatchError, patch_value, php_compare, traverse, wordpress_text};
use super::{Arg, Assoc, Cli, Halt, unsupported};
use std::cmp::Ordering;
use wprs_model::meta::{self, MetaType};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::QueryContext;

pub(super) struct Meta {
    pub ty: MetaType,
    /// `$this->meta_type`.
    pub name: &'static str,
    /// `check_object_id`: the object's ID, or the fetcher's error.
    pub check_object_id: fn(&mut Cli, &str) -> Result<i64, Halt>,
    /// The ID the subclass's add/update/delete wrappers write to
    /// (add_post_meta and friends move a revision's meta to its parent).
    pub write_id: fn(&mut Cli, i64) -> Result<i64, Halt>,
}

fn model_error(error: wprs_model::ModelError) -> Halt {
    match error {
        wprs_model::ModelError::Unsupported(part) => unsupported(part),
        other => super::error(&format!("wprs: the metadata write failed: {other}")),
    }
}

/// One stored row: the key as a PHP array key, the text WordPress stores
/// (None for SQL NULL) and its unserialized value.
struct Stored {
    key: Key,
    text: Value,
    value: Value,
}

/// get_metadata( $type, $id ) read through update_meta_cache: every row in
/// meta ID order.
fn rows(cli: &mut Cli, meta: &Meta, id: i64) -> Result<Vec<Stored>, Halt> {
    let (table, column, id_column) = match meta.ty {
        MetaType::Post => ("postmeta", "post_id", "meta_id"),
        MetaType::User => ("usermeta", "user_id", "umeta_id"),
        MetaType::Term => ("termmeta", "term_id", "meta_id"),
        MetaType::Comment => ("commentmeta", "comment_id", "meta_id"),
    };
    if id <= 0 {
        return Ok(Vec::new());
    }
    let prefix = cli.ctx.table_prefix();
    let rows = cli
        .ctx
        .query_rows(&format!(
            "SELECT meta_key, meta_value FROM {prefix}{table} WHERE {column} IN ({id}) ORDER BY {id_column} ASC"
        ))
        .map_err(|e| super::error(&format!("wprs: could not read the metadata: {e}")))?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let field = |name: &str| {
            row.iter()
                .find(|(n, _)| n == name)
                .and_then(|(_, v)| v.clone())
        };
        let key = Key::from_bytes(field("meta_key").unwrap_or_default());
        let (text, value) = match field("meta_value") {
            Some(raw) => {
                let (text, value) = wordpress_text(&raw)?;
                (Value::String(text), value)
            }
            None => (Value::Null, Value::Null),
        };
        out.push(Stored { key, text, value });
    }
    Ok(out)
}

/// get_metadata( $type, $id, $key, true ): the first value, or the ''
/// default when there is none or it is null; false for an ID absint()
/// makes 0.
fn single(cli: &mut Cli, meta: &Meta, id: i64, key: &str) -> Result<Value, Halt> {
    if id <= 0 {
        return Ok(Value::Bool(false));
    }
    let wanted = Key::from_bytes(key.as_bytes().to_vec());
    Ok(rows(cli, meta, id)?
        .into_iter()
        .find(|row| row.key == wanted)
        .map(|row| row.value)
        .filter(|value| *value != Value::Null)
        .unwrap_or(Value::String(Vec::new())))
}

/// The distinct keys of get_metadata( $type, $id ), in first-row order.
fn keys(rows: &[Stored]) -> Vec<Key> {
    let mut keys: Vec<Key> = Vec::new();
    for row in rows {
        if !keys.contains(&row.key) {
            keys.push(row.key.clone());
        }
    }
    keys
}

fn key_value(key: &Key) -> Value {
    match key {
        Key::Int(n) => Value::Int(*n),
        Key::String(s) => Value::String(s.clone()),
    }
}

fn key_bytes(key: &Key) -> Vec<u8> {
    match key {
        Key::Int(n) => n.to_string().into_bytes(),
        Key::String(s) => s.clone(),
    }
}

/// Utils\get_flag_value used as a boolean.
fn flag(assoc: &Assoc, name: &str) -> bool {
    match assoc.get(name) {
        Some(Arg::Bool(b)) => *b,
        Some(Arg::Str(s)) => truthy(s),
        None => false,
    }
}

/// wp_unslash() of a string (stripslashes).
fn unslash(text: &[u8]) -> Vec<u8> {
    wprs_formatting::comment::stripslashes(text)
}

/// sanitize_meta( $key, $value, $type ) with no object subtype.
fn sanitize(cli: &mut Cli, meta: &Meta, key: &str, value: Value) -> Value {
    let args = [
        Value::String(key.as_bytes().to_vec()),
        Value::String(meta.name.as_bytes().to_vec()),
    ];
    wprs_hooks::apply_filters(
        &mut cli.ctx,
        &format!("sanitize_{}_meta_{key}", meta.name),
        value,
        &args,
    )
}

/// PHP 8 `$a > $b` for list values: null as '', ints as their digits.
fn loose_cmp(a: &Value, b: &Value) -> Result<Ordering, Halt> {
    fn text(value: &Value) -> Result<Vec<u8>, Halt> {
        match value {
            Value::Null => Ok(Vec::new()),
            Value::Int(n) => Ok(n.to_string().into_bytes()),
            Value::String(s) => Ok(s.clone()),
            _ => Err(unsupported("ordering meta list rows by a non-scalar value")),
        }
    }
    Ok(php_compare(&text(a)?, &text(b)?))
}

pub(super) fn list(meta: &Meta, cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let wanted: Vec<Vec<u8>> = match assoc.get("keys").map(arg_string) {
        Some(keys) if truthy(&keys) => keys.split(',').map(|k| k.as_bytes().to_vec()).collect(),
        _ => Vec::new(),
    };
    let id = (meta.check_object_id)(cli, &args[0])?;
    let rows = rows(cli, meta, id)?;
    let unserialize = flag(assoc, "unserialize");
    let id_field = format!("{}_id", meta.name);
    let mut items: Vec<PhpArray> = Vec::new();
    for key in keys(&rows) {
        // in_array( $key, $keys, true ): an integer key never matches.
        if !wanted.is_empty() && !matches!(&key, Key::String(k) if wanted.contains(k)) {
            continue;
        }
        for row in rows.iter().filter(|row| row.key == key) {
            let mut item = PhpArray::new();
            item.insert(
                Key::from_bytes(id_field.as_bytes().to_vec()),
                Value::Int(id),
            );
            item.insert(Key::from_bytes(b"meta_key".to_vec()), key_value(&key));
            let value = if unserialize { &row.value } else { &row.text };
            item.insert(Key::from_bytes(b"meta_value".to_vec()), value.clone());
            items.push(item);
        }
    }
    let order = assoc.get("order").map(arg_string).unwrap_or_default();
    let orderby = assoc.get("orderby").map(arg_string).unwrap_or_default();
    if orderby != "id" {
        // usort with a boolean comparator: PHP 8 retries it with the
        // operands swapped, so it orders like `<=>`, stably.
        let field = Key::from_bytes(orderby.into_bytes());
        let mut failed = None;
        items.sort_by(|a, b| {
            let (a, b) = (
                a.get(&field).cloned().unwrap_or(Value::Null),
                b.get(&field).cloned().unwrap_or(Value::Null),
            );
            match loose_cmp(&a, &b) {
                Ok(ordering) if order == "asc" => ordering,
                Ok(ordering) => ordering.reverse(),
                Err(halt) => {
                    failed = Some(halt);
                    Ordering::Equal
                }
            }
        });
        if let Some(halt) = failed {
            return Err(halt);
        }
    } else if order == "desc" {
        items.reverse();
    }
    let fields = [id_field.as_str(), "meta_key", "meta_value"];
    Formatter::new(assoc, &fields)
        .prefix(meta.name)
        .display_items(cli, items)
}

pub(super) fn get(meta: &Meta, cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let id = (meta.check_object_id)(cli, &args[0])?;
    let value = single(cli, meta, id, &args[1])?;
    if value == Value::String(Vec::new()) {
        return Err(Halt(1));
    }
    super::print_value(&value, assoc)
}

pub(super) fn delete(
    meta: &Meta,
    cli: &mut Cli,
    args: &[String],
    assoc: &Assoc,
) -> Result<(), Halt> {
    let key = args.get(1).filter(|k| truthy(k));
    let value = args.get(2).filter(|v| truthy(v));
    let all = flag(assoc, "all");
    if key.is_none() && !all {
        return Err(cli.error("Please specify a meta key, or use the --all flag."));
    }
    let id = (meta.check_object_id)(cli, &args[0])?;
    if all {
        let mut errors = false;
        let rows = rows(cli, meta, id)?;
        for key in keys(&rows) {
            let name = key_bytes(&key);
            let target = (meta.write_id)(cli, id)?;
            let deleted = meta::delete(&mut cli.ctx, meta.ty, target as u64, &unslash(&name))
                .map_err(model_error)?;
            let name = String::from_utf8_lossy(&name);
            if deleted {
                cli.log(format!("Deleted '{name}' custom field.").as_bytes());
            } else {
                cli.warning(&format!("Failed to delete '{name}' custom field."));
                errors = true;
            }
        }
        if errors {
            return Err(cli.error("Failed to delete all custom fields."));
        }
        cli.success("Deleted all custom fields.");
        return Ok(());
    }
    let key = key.map(|k| unslash(k.as_bytes())).unwrap_or_default();
    let value = value.map(|v| Value::String(unslash(v.as_bytes())));
    let target = (meta.write_id)(cli, id)?;
    if meta::delete_matching(&mut cli.ctx, meta.ty, target as u64, &key, value.as_ref())
        .map_err(model_error)?
    {
        cli.success("Deleted custom field.");
        Ok(())
    } else {
        Err(cli.error("Failed to delete custom field."))
    }
}

pub(super) fn add(meta: &Meta, cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let raw = super::arg_or_stdin(args, 2);
    let value = super::read_value(cli, raw, assoc)?;
    let id = (meta.check_object_id)(cli, &args[0])?;
    let target = (meta.write_id)(cli, id)?;
    // wp_slash() here, wp_unslash() in add_metadata(): only the key changes.
    let key = unslash(args[1].as_bytes());
    if meta::add(&mut cli.ctx, meta.ty, target as u64, &key, value, false)
        .map_err(model_error)?
        .is_some()
    {
        cli.success("Added custom field.");
        Ok(())
    } else {
        Err(cli.error("Failed to add custom field."))
    }
}

/// update_metadata() through the subclass wrapper, then the messages.
fn write(meta: &Meta, cli: &mut Cli, id: i64, key: &str, value: Value) -> Result<(), Halt> {
    let target = (meta.write_id)(cli, id)?;
    let name = unslash(key.as_bytes());
    if meta::update(&mut cli.ctx, meta.ty, target as u64, &name, value).map_err(model_error)? {
        cli.success(&format!("Updated custom field '{key}'."));
        Ok(())
    } else {
        Err(cli.error(&format!("Failed to update custom field '{key}'.")))
    }
}

pub(super) fn update(
    meta: &Meta,
    cli: &mut Cli,
    args: &[String],
    assoc: &Assoc,
) -> Result<(), Halt> {
    let key = args[1].as_str();
    let raw = super::arg_or_stdin(args, 2);
    let value = super::read_value(cli, raw, assoc)?;
    let id = (meta.check_object_id)(cli, &args[0])?;
    let value = sanitize(cli, meta, key, value);
    let current = single(cli, meta, id, key)?;
    let old = sanitize(cli, meta, key, current);
    if value == old {
        cli.success(&format!(
            "Value passed for custom field '{key}' is unchanged."
        ));
        return Ok(());
    }
    write(meta, cli, id, key, value)
}

/// The key path: is_numeric() keys that intval() round-trips become ints.
fn key_path(args: &[String]) -> Vec<Key> {
    args.iter()
        .map(|k| Key::from_bytes(k.clone().into_bytes()))
        .collect()
}

pub(super) fn pluck(
    meta: &Meta,
    cli: &mut Cli,
    args: &[String],
    assoc: &Assoc,
) -> Result<(), Halt> {
    let id = (meta.check_object_id)(cli, &args[0])?;
    let path = key_path(&args[2..]);
    let value = single(cli, meta, id, &args[1])?;
    match traverse(&value, &path) {
        Some(found) => super::print_value(found, assoc),
        None => Err(Halt(1)),
    }
}

pub(super) fn patch(
    meta: &Meta,
    cli: &mut Cli,
    args: &[String],
    assoc: &Assoc,
) -> Result<(), Halt> {
    let action = match args[0].as_str() {
        "insert" => PatchAction::Insert,
        "update" => PatchAction::Update,
        _ => PatchAction::Delete,
    };
    let key = args[2].as_str();
    let id = (meta.check_object_id)(cli, &args[1])?;
    let mut path = key_path(&args[3..]);
    let value = if action == PatchAction::Delete {
        Value::Null
    } else {
        let stdin = if super::has_stdin() {
            let raw = super::arg_or_stdin(&[], 0);
            Some(wprs_php::functions::trim_default(&raw).to_vec())
        } else {
            None
        };
        match stdin {
            // PHP's empty(): "" and "0" are empty.
            Some(raw) if !raw.is_empty() && raw != b"0" => super::read_value(cli, raw, assoc)?,
            // read_value( array_pop( $key_path ) ): an integer key stays an
            // integer for both formats (json_decode of its digits).
            _ => match path.pop() {
                Some(Key::Int(n)) => Value::Int(n),
                Some(Key::String(s)) => super::read_value(cli, s, assoc)?,
                None => Value::Null,
            },
        }
    };
    let current = single(cli, meta, id, key)?;
    let old = sanitize(cli, meta, key, current);
    let mut patched = old.clone();
    if action == PatchAction::Delete && path.is_empty() {
        return Err(unsupported("a patch delete with an empty key path"));
    }
    if let Err(halt) = patch_value(&mut patched, &path, action, &value) {
        return Err(match halt {
            PatchError::Message(message) => cli.error(&message),
            PatchError::Halt(halt) => halt,
        });
    }
    let patched = sanitize(cli, meta, key, patched);
    if patched == old {
        cli.success(&format!(
            "Value passed for custom field '{key}' is unchanged."
        ));
        return Ok(());
    }
    write(meta, cli, id, key, patched)
}
