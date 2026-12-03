//! `wp user set-role|add-role|remove-role|add-cap|remove-cap|list-caps`
//! (wp-cli/entity-command User_Command, WP-CLI 2.11.0), single site.

use super::format::{Formatter, truthy};
use super::post::row_text;
use super::user::{fetch_check, user_row};
use super::{Arg, Assoc, Cli, Halt, unsupported};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::QueryContext;

fn model_error(error: wprs_model::ModelError) -> Halt {
    match error {
        wprs_model::ModelError::Unsupported(part) => unsupported(part),
        other => super::error(&format!("wprs: the user write failed: {other}")),
    }
}

/// `$this->fetcher->get_check( $args[0] )`: the ID and user_login.
fn user(cli: &mut Cli, arg: &str) -> Result<(i64, String), Halt> {
    let id = fetch_check(cli, arg)?;
    let row = user_row(cli, id)?;
    let login = String::from_utf8_lossy(row_text(&row, "user_login")).into_owned();
    Ok((id, login))
}

/// User_Command::validate_role: `! empty( $role ) && null === get_role( $role )`.
fn validate_role(cli: &mut Cli, role: &str) -> Result<(), Halt> {
    if role.is_empty() || role == "0" {
        return Ok(());
    }
    let known = wprs_auth::roles::capabilities(&mut cli.ctx, role.as_bytes())
        .map_err(|e| super::error(&format!("wprs: could not read the roles: {e}")))?
        .is_some();
    if known {
        Ok(())
    } else {
        Err(cli.error(&format!("Role doesn't exist: {role}")))
    }
}

pub(super) fn set_role(cli: &mut Cli, args: &[String], _: &Assoc) -> Result<(), Halt> {
    let (id, login) = user(cli, &args[0])?;
    let role = match args.get(1) {
        Some(role) => role.clone(),
        None => match wprs_options::get(&mut cli.ctx, "default_role", None)
            .map_err(|e| super::error(&format!("wprs: could not read default_role: {e}")))?
        {
            Value::String(s) => String::from_utf8_lossy(&s).into_owned(),
            Value::Bool(false) | Value::Null => String::new(),
            Value::Int(n) => n.to_string(),
            _ => return Err(unsupported("a non-string default_role")),
        },
    };
    validate_role(cli, &role)?;
    wprs_model::user::set_role(&mut cli.ctx, id as u64, role.as_bytes()).map_err(model_error)?;
    let url = crate::login::site_url(&mut cli.ctx, "", None)
        .map_err(|e| unsupported(format_args!("site_url here ({e})")))?;
    let url = String::from_utf8_lossy(&url).into_owned();
    cli.success(&format!("Added {login} ({id}) to {url} as {role}."));
    Ok(())
}

fn roles_label(roles: &[String]) -> (String, &'static str) {
    let label = if roles.len() > 1 { "roles" } else { "role" };
    (roles.join("', '"), label)
}

pub(super) fn add_role(cli: &mut Cli, args: &[String], _: &Assoc) -> Result<(), Halt> {
    let (id, login) = user(cli, &args[0])?;
    let roles = &args[1..];
    if roles.is_empty() {
        return Err(cli.error("Please specify at least one role to add."));
    }
    for role in roles {
        validate_role(cli, role)?;
    }
    for role in roles {
        wprs_model::user::add_role(&mut cli.ctx, id as u64, role.as_bytes())
            .map_err(model_error)?;
    }
    let (message, label) = roles_label(roles);
    cli.success(&format!("Added '{message}' {label} for {login} ({id})."));
    Ok(())
}

pub(super) fn remove_role(cli: &mut Cli, args: &[String], _: &Assoc) -> Result<(), Halt> {
    let (id, login) = user(cli, &args[0])?;
    if args.len() > 1 {
        let roles = &args[1..];
        for role in roles {
            validate_role(cli, role)?;
        }
        for role in roles {
            wprs_model::user::remove_role(&mut cli.ctx, id as u64, role.as_bytes())
                .map_err(model_error)?;
        }
        let (message, label) = roles_label(roles);
        cli.success(&format!("Removed '{message}' {label} from {login} ({id})."));
    } else {
        wprs_model::user::remove_all_caps(&mut cli.ctx, id as u64).map_err(model_error)?;
        let url = crate::login::site_url(&mut cli.ctx, "", None)
            .map_err(|e| unsupported(format_args!("site_url here ({e})")))?;
        let url = String::from_utf8_lossy(&url).into_owned();
        cli.success(&format!("Removed {login} ({id}) from {url}."));
    }
    Ok(())
}

pub(super) fn add_cap(cli: &mut Cli, args: &[String], _: &Assoc) -> Result<(), Halt> {
    let (id, login) = user(cli, &args[0])?;
    let cap = &args[1];
    wprs_model::user::add_cap(&mut cli.ctx, id as u64, cap.as_bytes(), true)
        .map_err(model_error)?;
    cli.success(&format!("Added '{cap}' capability for {login} ({id})."));
    Ok(())
}

fn is_set(array: &PhpArray, name: &[u8]) -> bool {
    array
        .get(&Key::from_bytes(name.to_vec()))
        .is_some_and(|v| !matches!(v, Value::Null))
}

pub(super) fn remove_cap(cli: &mut Cli, args: &[String], _: &Assoc) -> Result<(), Halt> {
    let (id, login) = user(cli, &args[0])?;
    let cap = &args[1];
    let (caps, roles) = wprs_model::user::caps(&mut cli.ctx, id as u64).map_err(model_error)?;
    if !is_set(&caps, cap.as_bytes()) {
        let all = wprs_model::user::all_caps(&mut cli.ctx, &caps, &roles).map_err(model_error)?;
        if is_set(&all, cap.as_bytes()) {
            return Err(cli.error(&format!(
                "The '{cap}' cap for {login} ({id}) is inherited from a role."
            )));
        }
        return Err(cli.error(&format!("No such '{cap}' cap for {login} ({id}).")));
    }
    wprs_model::user::remove_cap(&mut cli.ctx, id as u64, cap.as_bytes()).map_err(model_error)?;
    cli.success(&format!("Removed '{cap}' cap for {login} ({id})."));
    Ok(())
}

/// PHP truthiness of a capability grant.
fn active(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Int(n) => *n != 0,
        Value::Float(f) => *f != 0.0,
        Value::String(s) => !(s.is_empty() || s == b"0"),
        Value::Array(a) => a.iter().next().is_some(),
        _ => true,
    }
}

fn in_roles(key: &Key, roles: &[Vec<u8>]) -> bool {
    matches!(key, Key::String(name) if roles.contains(name))
}

pub(super) fn list_caps(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let id = fetch_check(cli, &args[0])?;
    let exclude_role_names = match assoc.get("exclude-role-names") {
        Some(Arg::Bool(b)) => *b,
        Some(Arg::Str(s)) => truthy(s),
        None => false,
    };
    let (caps, roles) = wprs_model::user::caps(&mut cli.ctx, id as u64).map_err(model_error)?;
    // The 'user' and 'role' origins read get_user_meta( ID, 'wp_capabilities',
    // true ), a literal key: the same array only under the wp_ prefix.
    let origin = assoc.str("origin").unwrap_or("all");
    if origin != "all" && cli.ctx.table_prefix() != "wp_" {
        return Err(unsupported("--origin with a table prefix other than wp_"));
    }
    let mut list: Vec<Key> = Vec::new();
    match origin {
        "all" => {
            let all =
                wprs_model::user::all_caps(&mut cli.ctx, &caps, &roles).map_err(model_error)?;
            for (cap, value) in all.iter() {
                if exclude_role_names && in_roles(cap, &roles) {
                    continue;
                }
                if active(value) {
                    list.push(cap.clone());
                }
            }
        }
        "user" => {
            for (cap, value) in caps.iter() {
                if matches!(value, Value::Bool(true)) && !in_roles(cap, &roles) {
                    list.push(cap.clone());
                }
            }
        }
        "role" => {
            let all =
                wprs_model::user::all_caps(&mut cli.ctx, &caps, &roles).map_err(model_error)?;
            for (cap, value) in all.iter() {
                let granted = matches!(value, Value::Bool(true));
                let own = caps.get(cap).is_some_and(|v| !matches!(v, Value::Null));
                if granted && !own {
                    list.push(cap.clone());
                }
                if granted && !exclude_role_names && in_roles(cap, &roles) {
                    list.push(cap.clone());
                }
            }
        }
        _ => {}
    }
    if assoc.str("format") == Some("list") {
        for cap in &list {
            let text = match cap {
                Key::Int(n) => n.to_string().into_bytes(),
                Key::String(s) => s.clone(),
            };
            cli.line(&text);
        }
        return Ok(());
    }
    let items = list
        .into_iter()
        .map(|cap| {
            let mut item = PhpArray::new();
            let value = match cap {
                Key::Int(n) => Value::Int(n),
                Key::String(s) => Value::String(s),
            };
            item.insert(Key::from_bytes(b"name".to_vec()), value);
            item
        })
        .collect();
    Formatter::new(assoc, &["name"]).display_items(cli, items)
}
