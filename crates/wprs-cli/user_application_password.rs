//! `wp user application-password` (wp-cli/entity-command
//! User_Application_Password_Command, WP-CLI 2.11.0) over the
//! WP_Application_Passwords store (wp-includes/class-wp-application-passwords.php):
//! the `_application_passwords` user meta and the `using_application_passwords`
//! option (get_network_option on the main network of a single site).

use super::format::{Formatter, arg_string, out, truthy};
use super::option::php_compare;
use super::user::fetch_check;
use super::{Arg, Assoc, Cli, Command, Halt, Param, unsupported};
use std::cmp::Ordering;
use wprs_hooks::HookContext;
use wprs_model::meta::{self, MetaType};
use wprs_options::transients::TransientContext;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::QueryContext;

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "user application-password create",
        alias: None,
        synopsis: "<user> <app-name> [--app-id=<app-id>] [--porcelain]",
        params: &[],
        run: Some(create),
    },
    Command {
        path: "user application-password delete",
        alias: None,
        synopsis: "<user> [<uuid>...] [--all]",
        params: &[],
        run: Some(delete),
    },
    Command {
        path: "user application-password exists",
        alias: None,
        synopsis: "<user> <app-name>",
        params: &[],
        run: Some(exists),
    },
    Command {
        path: "user application-password get",
        alias: None,
        synopsis: "<user> <uuid> [--field=<field>] [--fields=<fields>] [--format=<format>]",
        params: &[Param {
            name: "format",
            desc: "Render output in a particular format.",
            options: &["table", "csv", "json", "yaml"],
            default: Some("table"),
        }],
        run: Some(get),
    },
    Command {
        path: "user application-password list",
        alias: None,
        synopsis: "<user> [--<field>=<value>] [--field=<field>] [--fields=<fields>] [--format=<format>] [--orderby=<fields>] [--order=<order>]",
        params: &[
            Param {
                name: "format",
                desc: "Render output in a particular format.",
                options: &["table", "csv", "json", "count", "yaml", "ids"],
                default: Some("table"),
            },
            Param {
                name: "orderby",
                desc: "Set orderby which field.",
                options: FIELDS,
                default: Some("created"),
            },
            Param {
                name: "order",
                desc: "Set ascending or descending order.",
                options: &["asc", "desc"],
                default: Some("desc"),
            },
        ],
        run: Some(list),
    },
    Command {
        path: "user application-password record-usage",
        alias: None,
        synopsis: "<user> <uuid>",
        params: &[],
        run: Some(record_usage),
    },
    Command {
        path: "user application-password update",
        alias: None,
        synopsis: "<user> <uuid> [--<field>=<value>]",
        params: &[],
        run: Some(update),
    },
];

/// User_Application_Password_Command::APPLICATION_PASSWORD_FIELDS.
const FIELDS: &[&str] = &[
    "uuid",
    "app_id",
    "name",
    "password",
    "created",
    "last_used",
    "last_ip",
];

/// WP_Application_Passwords::USERMETA_KEY_APPLICATION_PASSWORDS.
const META_KEY: &str = "_application_passwords";
/// WP_Application_Passwords::OPTION_KEY_IN_USE.
const OPTION_KEY_IN_USE: &str = "using_application_passwords";
/// WP_Application_Passwords::PW_LENGTH.
const PW_LENGTH: usize = 24;
const DAY_IN_SECONDS: i64 = 86_400;
const NOT_FOUND: &str = "Could not find an application password with that id.";

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn field<'a>(item: &'a PhpArray, name: &str) -> Option<&'a Value> {
    item.get(&key(name))
}

fn text(value: &[u8]) -> Value {
    Value::String(value.to_vec())
}

/// get_user_meta( $user_id, '_application_passwords', true ).
fn stored(cli: &mut Cli, user_id: i64) -> Result<Value, Halt> {
    let prefix = cli.ctx.table_prefix();
    let rows = cli
        .ctx
        .query_rows(&format!(
            "SELECT meta_value FROM {prefix}usermeta WHERE user_id = {user_id} \
             AND meta_key = '{META_KEY}' ORDER BY umeta_id ASC LIMIT 1"
        ))
        .map_err(|e| super::error(&format!("wprs: could not read the user meta: {e}")))?;
    Ok(rows
        .into_iter()
        .next()
        .and_then(|row| row.into_iter().next().and_then(|(_, v)| v))
        .map(|raw| wprs_php::decode_stored(&raw))
        .unwrap_or(Value::String(Vec::new())))
}

/// set_user_application_passwords(): update_user_meta().
fn save(cli: &mut Cli, user_id: i64, passwords: PhpArray) -> Result<bool, Halt> {
    meta::update(
        &mut cli.ctx,
        MetaType::User,
        user_id as u64,
        META_KEY.as_bytes(),
        Value::Array(passwords),
    )
    .map_err(|e| match e {
        wprs_model::ModelError::Unsupported(part) => unsupported(part),
        other => super::error(&format!("wprs: the metadata write failed: {other}")),
    })
}

/// get_user_application_passwords(): a missing `uuid` gets a new one and the
/// list is saved back.
fn passwords(cli: &mut Cli, user_id: i64) -> Result<PhpArray, Halt> {
    let Value::Array(mut passwords) = stored(cli, user_id)? else {
        return Ok(PhpArray::new());
    };
    let mut changed = false;
    let mut out = PhpArray::new();
    for (k, item) in passwords.iter() {
        let Value::Array(mut item) = item.clone() else {
            return Err(unsupported("an application password that is not an array"));
        };
        if field(&item, "uuid").is_none_or(|v| *v == Value::Null) {
            item.insert(key("uuid"), text(uuid4().as_bytes()));
            changed = true;
        }
        out.insert(k.clone(), Value::Array(item));
    }
    if changed {
        passwords = out;
        save(cli, user_id, passwords.clone())?;
        return Ok(passwords);
    }
    Ok(out)
}

fn uuid4() -> String {
    crate::admin::customize::wp_generate_uuid4()
}

fn items(passwords: &PhpArray) -> Vec<(Key, PhpArray)> {
    passwords
        .iter()
        .filter_map(|(k, v)| match v {
            Value::Array(a) => Some((k.clone(), a.clone())),
            _ => None,
        })
        .collect()
}

/// `$password['uuid'] === $uuid`.
fn uuid_is(item: &PhpArray, uuid: &str) -> bool {
    matches!(field(item, "uuid"), Some(Value::String(s)) if s == uuid.as_bytes())
}

/// strtolower(): ASCII only.
fn lower(value: &[u8]) -> Vec<u8> {
    value.to_ascii_lowercase()
}

fn scalar_text(value: Option<&Value>) -> Result<Vec<u8>, Halt> {
    match value {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::String(s)) => Ok(s.clone()),
        Some(Value::Int(n)) => Ok(n.to_string().into_bytes()),
        Some(Value::Bool(b)) => Ok(if *b { b"1".to_vec() } else { Vec::new() }),
        Some(_) => Err(unsupported(
            "an application password field that is not a scalar",
        )),
    }
}

/// sanitize_text_field() on a string argument.
fn sanitize(cli: &mut Cli, value: &str) -> Result<Vec<u8>, Halt> {
    match wprs_formatting::text::sanitize_text_field(&mut cli.ctx, text(value.as_bytes())) {
        Ok(Value::String(s)) => Ok(s),
        Ok(_) => Ok(Vec::new()),
        Err(e) => Err(super::error(&format!(
            "wprs: sanitize_text_field failed: {e:?}"
        ))),
    }
}

fn now(cli: &mut Cli) -> Result<i64, Halt> {
    cli.ctx
        .unix_time()
        .map_err(|e| super::error(&format!("wprs: {e}")))
}

/// The WP_Error message, as WP_CLI::error( $wp_error ) prints it.
fn wp_error(cli: &mut Cli, message: &str) -> Halt {
    cli.error(message)
}

/// The action hooks fire with no listener in a plain install; one that is
/// registered is not ported.
fn action(cli: &mut Cli, hook: &str) -> Result<(), Halt> {
    if cli.ctx.hooks().has(hook, None, None).to_bool() {
        return Err(unsupported(format_args!("the {hook} action's callbacks")));
    }
    Ok(())
}

fn create(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let user_id = fetch_check(cli, &args[0])?;
    let name = sanitize(cli, &args[1])?;
    if name.is_empty() || name == b"0" {
        // WP_CLI::error( $wp_error ) appends the error data as JSON.
        return Err(wp_error(
            cli,
            "An application name is required to create an application password. {\"status\":400}",
        ));
    }
    let app_id = match assoc.get("app-id") {
        None => Vec::new(),
        Some(Arg::Str(s)) => s.as_bytes().to_vec(),
        Some(_) => return Err(unsupported("--app-id without a value")),
    };
    let app_id = if app_id.is_empty() || app_id == b"0" {
        Vec::new()
    } else {
        app_id
    };
    let password = wprs_auth::pluggable::generate_password(PW_LENGTH)
        .map_err(|e| super::error(&format!("wprs: {e:?}")))?;
    let hashed = wprs_auth::fast_hash::wp_fast_hash(password.as_bytes());
    let created = now(cli)?;
    let mut item = PhpArray::new();
    item.insert(key("uuid"), text(uuid4().as_bytes()));
    item.insert(key("app_id"), Value::String(app_id));
    item.insert(key("name"), Value::String(name));
    item.insert(key("password"), Value::String(hashed));
    item.insert(key("created"), Value::Int(created));
    item.insert(key("last_used"), Value::Null);
    item.insert(key("last_ip"), Value::Null);
    let mut list = passwords(cli, user_id)?;
    // `$passwords[] = $new_item`: the next integer key.
    let next = list
        .iter()
        .filter_map(|(k, _)| match k {
            Key::Int(n) => Some(*n + 1),
            Key::String(_) => None,
        })
        .max()
        .unwrap_or(0)
        .max(0);
    list.insert(Key::Int(next), Value::Array(item));
    if !save(cli, user_id, list)? {
        return Err(wp_error(cli, "Could not save application password."));
    }
    let in_use = wprs_options::get(&mut cli.ctx, OPTION_KEY_IN_USE, None)
        .map_err(|e| super::error(&format!("wprs: {e}")))?;
    if !in_use.to_bool() {
        wprs_options::update(
            &mut cli.ctx,
            OPTION_KEY_IN_USE,
            Value::Bool(true),
            &Value::Null,
        )
        .map_err(|e| super::error(&format!("wprs: {e}")))?;
    }
    action(cli, "wp_create_application_password")?;
    if assoc
        .get("porcelain")
        .is_some_and(|a| truthy(&arg_string(a)))
    {
        cli.line(password.as_bytes());
        return Ok(());
    }
    cli.success("Created application password.");
    cli.line(format!("Password: {password}").as_bytes());
    Ok(())
}

fn delete(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let user_id = fetch_check(cli, &args[0])?;
    let uuids = &args[1..];
    // Utils\get_flag_value() then `true === $all`: only a bare --all.
    let all = matches!(assoc.get("all"), Some(Arg::Bool(true)));
    if (!uuids.is_empty() && all) || (uuids.is_empty() && !all) {
        return Err(
            cli.error("You need to specify either one or more UUIDS or provide the --all flag")
        );
    }
    if all {
        let list = passwords(cli, user_id)?;
        if !list.is_empty() {
            if !save(cli, user_id, PhpArray::new())? {
                return Err(wp_error(cli, "Could not delete application passwords."));
            }
            action(cli, "wp_delete_application_password")?;
        }
        cli.success("Deleted all application passwords.");
        return Ok(());
    }
    let mut errors = 0;
    for uuid in uuids {
        let list = passwords(cli, user_id)?;
        let found = items(&list)
            .into_iter()
            .find(|(_, item)| uuid_is(item, uuid));
        match found {
            Some((k, _)) => {
                let mut rest = PhpArray::new();
                for (key, value) in list.iter() {
                    if *key != k {
                        rest.insert(key.clone(), value.clone());
                    }
                }
                if !save(cli, user_id, rest)? {
                    cli.warning(&format!(
                        "Failed to delete UUID {uuid}: Could not delete application password."
                    ));
                    errors += 1;
                    continue;
                }
                action(cli, "wp_delete_application_password")?;
            }
            None => {
                cli.warning(&format!("Failed to delete UUID {uuid}: {NOT_FOUND}"));
                errors += 1;
            }
        }
    }
    let count = uuids.len();
    let noun = if count == 1 { "password" } else { "passwords" };
    cli.success(&format!(
        "Deleted {} of {count} application {noun}.",
        count - errors
    ));
    if errors == 0 { Ok(()) } else { Err(Halt(1)) }
}

fn exists(cli: &mut Cli, args: &[String], _: &Assoc) -> Result<(), Halt> {
    let user_id = fetch_check(cli, &args[0])?;
    let wanted = lower(args[1].as_bytes());
    let list = passwords(cli, user_id)?;
    for (_, item) in items(&list) {
        if lower(&scalar_text(field(&item, "name"))?) == wanted {
            return Ok(());
        }
    }
    Err(Halt(1))
}

fn get(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let user_id = fetch_check(cli, &args[0])?;
    let list = passwords(cli, user_id)?;
    let Some((_, item)) = items(&list)
        .into_iter()
        .find(|(_, item)| uuid_is(item, &args[1]))
    else {
        return Err(cli.error("No application password found for this user ID and UUID."));
    };
    let mut formatter = Formatter::new(assoc, FIELDS);
    formatter.display_items(cli, vec![item])
}

/// PHP 8 `$a > $b` between two stored values.
fn loose_cmp(a: Option<&Value>, b: Option<&Value>) -> Result<Ordering, Halt> {
    let as_bool = |v: Option<&Value>| v.is_some_and(Value::to_bool);
    match (a, b) {
        // null <=> int and null <=> bool compare as booleans.
        (None | Some(Value::Null), Some(Value::Int(_) | Value::Bool(_)))
        | (Some(Value::Int(_) | Value::Bool(_)), None | Some(Value::Null))
        | (Some(Value::Bool(_)), _)
        | (_, Some(Value::Bool(_))) => Ok(as_bool(a).cmp(&as_bool(b))),
        _ => Ok(php_compare(&scalar_text(a)?, &scalar_text(b)?)),
    }
}

fn list(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let user_id = fetch_check(cli, &args[0])?;
    let mut list = items(&passwords(cli, user_id)?);
    let order = assoc.str("order").unwrap_or("desc").to_string();
    let orderby = assoc.str("orderby").unwrap_or("created").to_string();
    // usort() with a boolean comparator: PHP 8 retries false with the
    // operands swapped, so this is a stable sort on `$a[$orderby]`.
    let mut failed = None;
    list.sort_by(
        |(_, a), (_, b)| match loose_cmp(field(a, &orderby), field(b, &orderby)) {
            Ok(o) if order == "asc" => o,
            Ok(o) => o.reverse(),
            Err(e) => {
                failed.get_or_insert(e);
                Ordering::Equal
            }
        },
    );
    if let Some(e) = failed {
        return Err(e);
    }
    let mut filters = Vec::new();
    for name in FIELDS {
        let dashed = name.replace('_', "-");
        let value = if dashed != *name && assoc.get(&dashed).is_some() {
            assoc.get(&dashed)
        } else {
            assoc.get(name)
        };
        if let Some(value) = value {
            filters.push((*name, value.clone()));
        }
    }
    for (name, value) in filters {
        let Arg::Str(value) = value else {
            return Err(unsupported(
                "an application password filter without a value",
            ));
        };
        list.retain(|(_, item)| {
            matches!(field(item, name), Some(Value::String(s)) if s == value.as_bytes())
        });
    }
    let mut formatter = Formatter::new(assoc, FIELDS);
    if formatter.format() == "ids" {
        let ids = list
            .iter()
            .map(|(_, item)| scalar_text(field(item, "uuid")))
            .collect::<Result<Vec<_>, _>>()?;
        out(&ids.join(&b' '));
        return Ok(());
    }
    formatter.display_items(cli, list.into_iter().map(|(_, item)| item).collect())
}

fn record_usage(cli: &mut Cli, args: &[String], _: &Assoc) -> Result<(), Halt> {
    let user_id = fetch_check(cli, &args[0])?;
    let list = passwords(cli, user_id)?;
    let Some((_, item)) = items(&list)
        .into_iter()
        .find(|(_, item)| uuid_is(item, &args[1]))
    else {
        return Err(wp_error(cli, NOT_FOUND));
    };
    let last_used = match field(&item, "last_used") {
        None | Some(Value::Null) => 0,
        Some(Value::Int(n)) => *n,
        Some(_) => return Err(unsupported("a last_used value that is not an integer")),
    };
    if last_used + DAY_IN_SECONDS > now(cli)? {
        cli.success("Recorded application password usage.");
        return Ok(());
    }
    // The save stores $_SERVER['REMOTE_ADDR'], which WP-CLI leaves unset.
    Err(unsupported(
        "recording application password usage without a REMOTE_ADDR",
    ))
}

fn update(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let user_id = fetch_check(cli, &args[0])?;
    let mut list = passwords(cli, user_id)?;
    let Some((k, mut item)) = items(&list)
        .into_iter()
        .find(|(_, item)| uuid_is(item, &args[1]))
    else {
        return Err(wp_error(cli, NOT_FOUND));
    };
    let name = match assoc.get("name") {
        None => Vec::new(),
        Some(Arg::Str(s)) => sanitize(cli, s)?,
        Some(_) => return Err(unsupported("--name without a value")),
    };
    let named = !name.is_empty() && name != b"0";
    if named && field(&item, "name") != Some(&Value::String(name.clone())) {
        item.insert(key("name"), Value::String(name));
        list.insert(k, Value::Array(item));
        if !save(cli, user_id, list)? {
            return Err(wp_error(cli, "Could not save application password."));
        }
    }
    action(cli, "wp_update_application_password")?;
    cli.success("Updated application password.");
    Ok(())
}
