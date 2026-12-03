//! `wp role` and `wp cap` (wp-cli/role-command Role_Command and
//! Capabilities_Command, WP-CLI 2.11.0), single site.

use super::format::Formatter;
use super::{Arg, Assoc, Cli, Command, Halt, Param, unsupported};
use wprs_options::OptionError;
use wprs_php::{Key, PhpArray, Value};

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "cap add",
        alias: None,
        synopsis: "<role> <cap>... [--grant]",
        params: &[Param {
            name: "grant",
            desc: "Adds the capability as an explicit boolean value, instead of implicitly defaulting to `true`.",
            options: &["true", "false"],
            default: Some("true"),
        }],
        run: Some(cap_add),
    },
    Command {
        path: "cap list",
        alias: None,
        synopsis: "<role> [--format=<format>] [--show-grant]",
        params: &[Param {
            name: "format",
            desc: "Render output in a particular format.",
            options: &["list", "table", "csv", "json", "count", "yaml"],
            default: Some("list"),
        }],
        run: Some(cap_list),
    },
    Command {
        path: "cap remove",
        alias: None,
        synopsis: "<role> <cap>...",
        params: &[],
        run: Some(cap_remove),
    },
    Command {
        path: "role create",
        alias: None,
        synopsis: "<role-key> <role-name> [--clone=<role>]",
        params: &[],
        run: Some(create),
    },
    Command {
        path: "role delete",
        alias: None,
        synopsis: "<role-key>",
        params: &[],
        run: Some(delete),
    },
    Command {
        path: "role exists",
        alias: None,
        synopsis: "<role-key>",
        params: &[],
        run: Some(exists),
    },
    Command {
        path: "role list",
        alias: None,
        synopsis: "[--fields=<fields>] [--field=<field>] [--format=<format>]",
        params: &[Param {
            name: "format",
            desc: "Render output in a particular format.",
            options: &["table", "csv", "json", "count", "yaml"],
            default: Some("table"),
        }],
        run: Some(list),
    },
    Command {
        path: "role reset",
        alias: None,
        synopsis: "[<role-key>...] [--all]",
        params: &[],
        run: Some(reset),
    },
];

/// Role_Command::$roles.
const DEFAULT_ROLES: [&str; 5] = [
    "administrator",
    "editor",
    "author",
    "contributor",
    "subscriber",
];

fn roles_error(error: OptionError) -> Halt {
    match error {
        OptionError::Unsupported(part) => unsupported(part),
        other => super::error(&format!("wprs: the role definitions failed: {other}")),
    }
}

/// `$wp_roles->roles` and `$wp_roles->use_db`.
fn roles(cli: &mut Cli) -> Result<(PhpArray, bool), Halt> {
    wprs_auth::roles::all(&mut cli.ctx).map_err(roles_error)
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn key_value(key: &Key) -> Value {
    match key {
        Key::Int(n) => Value::Int(*n),
        Key::String(s) => Value::String(s.clone()),
    }
}

fn key_text(key: &Key) -> String {
    match key {
        Key::Int(n) => n.to_string(),
        Key::String(s) => String::from_utf8_lossy(s).into_owned(),
    }
}

/// `$wp_roles->get_role( $role )->capabilities`, or None without the role.
fn get_role(cli: &mut Cli, role: &str) -> Result<Option<PhpArray>, Halt> {
    let (roles, _) = roles(cli)?;
    match roles.get(&key(role)) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(entry)) => match entry.get(&key("capabilities")) {
            Some(Value::Array(caps)) => Ok(Some(caps.clone())),
            _ => Err(unsupported("a role whose capabilities are not an array")),
        },
        Some(_) => Err(unsupported("a role entry that is not an array")),
    }
}

/// Role_Command::persistence_check / Capabilities_Command::persistence_check.
fn persistence_check(cli: &mut Cli) -> Result<(), Halt> {
    if roles(cli)?.1 {
        Ok(())
    } else {
        Err(cli.error("Role definitions are not persistent."))
    }
}

/// PHP `empty()` of a string argument.
fn empty(s: &str) -> bool {
    s.is_empty() || s == "0"
}

fn list(cli: &mut Cli, _: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let (roles, _) = roles(cli)?;
    let mut items = Vec::new();
    for (role, entry) in roles.iter() {
        let Value::Array(entry) = entry else {
            return Err(unsupported("a role entry that is not an array"));
        };
        let mut item = PhpArray::new();
        item.insert(
            key("name"),
            entry.get(&key("name")).cloned().unwrap_or(Value::Null),
        );
        item.insert(key("role"), key_value(role));
        items.push(item);
    }
    Formatter::new(assoc, &["name", "role"]).display_items(cli, items)
}

fn exists(cli: &mut Cli, args: &[String], _: &Assoc) -> Result<(), Halt> {
    // in_array( $args[0], array_keys( $wp_roles->roles ), true ): a string
    // never matches an integer key.
    let (roles, _) = roles(cli)?;
    let role = &args[0];
    let found = roles
        .iter()
        .any(|(k, _)| matches!(k, Key::String(s) if s == role.as_bytes()));
    if !found {
        return Err(cli.error(&format!("Role with ID '{role}' does not exist.")));
    }
    cli.success(&format!("Role with ID '{role}' exists."));
    Ok(())
}

fn create(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    persistence_check(cli)?;
    let (role_key, role_name) = (&args[0], &args[1]);
    if empty(role_key) || empty(role_name) {
        return Err(cli.error("Can't create role, insufficient information provided."));
    }
    let clone = match assoc.get("clone") {
        Some(Arg::Str(s)) if !empty(s) => Some(s.clone()),
        // PHP: `--clone` sets $assoc_args['clone'] = true; get_role( true )
        // looks up '1' and fails with "'1' role not found.".
        Some(Arg::Bool(true)) => Some("1".into()),
        _ => None,
    };
    let mut capabilities = Vec::new();
    if let Some(clone) = &clone {
        let Some(caps) = get_role(cli, clone)? else {
            return Err(cli.error(&format!("'{clone}' role not found.")));
        };
        capabilities = caps.iter().map(|(cap, _)| cap.clone()).collect();
    }
    let created = wprs_auth::roles::add_role(
        &mut cli.ctx,
        role_key.as_bytes(),
        Value::String(role_name.as_bytes().to_vec()),
        PhpArray::new(),
    )
    .map_err(roles_error)?;
    if !created {
        return Err(cli.error("Role couldn't be created."));
    }
    match clone {
        Some(clone) if !capabilities.is_empty() => {
            for cap in capabilities {
                wprs_auth::roles::add_cap(
                    &mut cli.ctx,
                    role_key.as_bytes(),
                    key_text(&cap).as_bytes(),
                    Value::Bool(true),
                )
                .map_err(roles_error)?;
            }
            cli.success(&format!(
                "Role with key '{role_key}' created. Cloned capabilities from '{clone}'."
            ));
        }
        _ => cli.success(&format!("Role with key '{role_key}' created.")),
    }
    Ok(())
}

fn delete(cli: &mut Cli, args: &[String], _: &Assoc) -> Result<(), Halt> {
    persistence_check(cli)?;
    let role_key = &args[0];
    let set = |roles: &PhpArray| {
        roles
            .get(&key(role_key))
            .is_some_and(|v| !matches!(v, Value::Null))
    };
    if empty(role_key) || !set(&roles(cli)?.0) {
        return Err(cli.error("Role key not provided, or is invalid."));
    }
    wprs_auth::roles::remove_role(&mut cli.ctx, role_key.as_bytes()).map_err(roles_error)?;
    if set(&roles(cli)?.0) {
        return Err(cli.error(&format!("Role with key '{role_key}' could not be deleted.")));
    }
    cli.success(&format!("Role with key '{role_key}' deleted."));
    Ok(())
}

/// PHP 8 loose `==` of two capability grants.
fn loose_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Bool(_) | Value::Null, _) | (_, Value::Bool(_) | Value::Null) => {
            a.to_bool() == b.to_bool()
        }
        (Value::Int(x), Value::String(s)) | (Value::String(s), Value::Int(x)) => {
            s == x.to_string().as_bytes()
        }
        _ => a == b,
    }
}

/// `$after != $before` for two WP_Role objects of the same name: their
/// capability arrays differ under loose array comparison.
fn caps_differ(before: &Option<PhpArray>, after: &Option<PhpArray>) -> bool {
    match (before, after) {
        (Some(before), Some(after)) => {
            before.iter().count() != after.iter().count()
                || before
                    .iter()
                    .any(|(k, v)| after.get(k).is_none_or(|w| !loose_eq(v, w)))
        }
        (None, None) => false,
        _ => true,
    }
}

/// ucwords() of a default role key (ASCII words).
fn ucwords(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut start = true;
    for c in s.chars() {
        out.push(if start { c.to_ascii_uppercase() } else { c });
        start = matches!(c, ' ' | '\t' | '\r' | '\n' | '\u{c}' | '\u{b}');
    }
    out
}

fn reset(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    persistence_check(cli)?;
    let all = match assoc.get("all") {
        Some(Arg::Bool(b)) => *b,
        Some(Arg::Str(s)) => super::format::truthy(s),
        None => false,
    };
    if !all && args.is_empty() {
        return Err(cli.error("Role key not provided, or is invalid."));
    }
    let remove = |cli: &mut Cli, role: &str| {
        wprs_auth::roles::remove_role(&mut cli.ctx, role.as_bytes()).map_err(roles_error)
    };
    let populate = |cli: &mut Cli| wprs_auth::roles::populate(&mut cli.ctx).map_err(roles_error);
    let all_roles: Vec<Key> = roles(cli)?.0.iter().map(|(k, _)| k.clone()).collect();
    let mut args: Vec<String> = args.to_vec();
    let mut before: Vec<(String, Option<PhpArray>)> = Vec::new();
    if all {
        if args.iter().any(|a| !DEFAULT_ROLES.contains(&a.as_str())) {
            // $before[ $custom ] stays undefined: PHP warns, then compares null.
            return Err(unsupported("'wp role reset --all' with a custom role key"));
        }
        for role in DEFAULT_ROLES {
            let caps = get_role(cli, role)?;
            before.push((role.to_string(), caps));
            remove(cli, role)?;
            args.push(role.to_string());
        }
        populate(cli)?;
        for role in &all_roles {
            let text = key_text(role);
            if !DEFAULT_ROLES.contains(&text.as_str()) {
                cli.log(format!("Custom role '{text}' not affected.").as_bytes());
            }
        }
    } else {
        let preserve_args = args.clone();
        let mut preserve: Vec<&str> = DEFAULT_ROLES.to_vec();
        let mut kept = Vec::new();
        for role_key in args.drain(..) {
            if let Some(pos) = DEFAULT_ROLES.iter().position(|r| *r == role_key) {
                preserve.retain(|r| *r != DEFAULT_ROLES[pos]);
                let caps = get_role(cli, &role_key)?;
                // $before[ $role_key ] = ...: a repeated key keeps its first slot.
                match before.iter_mut().find(|(r, _)| *r == role_key) {
                    Some(slot) => slot.1 = caps,
                    None => before.push((role_key.clone(), caps)),
                }
                remove(cli, &role_key)?;
                kept.push(role_key);
            }
        }
        args = kept;
        for role in &preserve_args {
            if !DEFAULT_ROLES.contains(&role.as_str()) {
                cli.log(format!("Custom role '{role}' not affected.").as_bytes());
            }
        }
        if preserve.len() == DEFAULT_ROLES.len() {
            return Err(cli.error("Must specify a default role to reset."));
        }
        let mut saved = Vec::new();
        for role in &preserve {
            saved.push((role.to_string(), get_role(cli, role)?));
            remove(cli, role)?;
        }
        populate(cli)?;
        for (role, caps) in saved {
            remove(cli, &role)?;
            if let Some(caps) = caps {
                wprs_auth::roles::add_role(
                    &mut cli.ctx,
                    role.as_bytes(),
                    Value::String(ucwords(&role).into_bytes()),
                    caps,
                )
                .map_err(roles_error)?;
            }
        }
    }
    // array_unique( $args ).
    let mut unique: Vec<String> = Vec::new();
    for role in args {
        if !unique.contains(&role) {
            unique.push(role);
        }
    }
    let num_to_reset = unique.len();
    let mut num_reset = 0;
    for role_key in &unique {
        let after = get_role(cli, role_key)?;
        let before = before
            .iter()
            .find(|(r, _)| r == role_key)
            .and_then(|(_, caps)| caps.clone());
        if caps_differ(&before, &after) {
            num_reset += 1;
            let before = before.unwrap_or_default();
            let Some(after) = after else {
                return Err(unsupported("a reset role missing after populate_roles"));
            };
            let restored = after
                .iter()
                .filter(|(k, _)| before.get(k).is_none())
                .count();
            let removed = before
                .iter()
                .filter(|(k, _)| after.get(k).is_none())
                .count();
            let text = |n: usize| {
                if n == 1 {
                    format!("{n} capability")
                } else {
                    format!("{n} capabilities")
                }
            };
            cli.log(
                format!(
                    "Restored {} to and removed {} from '{role_key}' role.",
                    text(restored),
                    text(removed)
                )
                .as_bytes(),
            );
        } else {
            cli.log(format!("No changes necessary for '{role_key}' role.").as_bytes());
        }
    }
    if num_reset > 0 {
        if num_to_reset == 1 {
            cli.success("Role reset.");
        } else {
            cli.success(&format!("{num_reset} of {num_to_reset} roles reset."));
        }
    } else if num_to_reset == 1 {
        cli.success("Role didn't need resetting.");
    } else {
        cli.success("No roles needed resetting.");
    }
    Ok(())
}

/// Capabilities_Command::get_role.
fn cap_role(cli: &mut Cli, role: &str) -> Result<PhpArray, Halt> {
    match get_role(cli, role)? {
        Some(caps) => Ok(caps),
        None => Err(cli.error(&format!("'{role}' role not found."))),
    }
}

fn cap_list(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let caps = cap_role(cli, &args[0])?;
    let show_grant = match assoc.get("show-grant") {
        Some(Arg::Bool(b)) => *b,
        Some(Arg::Str(s)) => !empty(s),
        None => false,
    };
    let caps: Vec<(Key, bool)> = caps
        .iter()
        .map(|(cap, grant)| (cap.clone(), grant.to_bool()))
        .filter(|(_, grant)| show_grant || *grant)
        .collect();
    let grant_text = |grant: bool| if grant { "true" } else { "false" };
    if assoc.str("format") == Some("list") {
        for (cap, grant) in &caps {
            let name = key_text(cap);
            let line = if show_grant {
                format!("{name},{}", grant_text(*grant))
            } else {
                name
            };
            cli.line(line.as_bytes());
        }
        return Ok(());
    }
    let items = caps
        .into_iter()
        .map(|(cap, grant)| {
            let mut item = PhpArray::new();
            item.insert(key("name"), key_value(&cap));
            item.insert(
                key("grant"),
                Value::String(grant_text(grant).as_bytes().to_vec()),
            );
            item
        })
        .collect();
    let fields: &[&str] = if show_grant {
        &["name", "grant"]
    } else {
        &["name"]
    };
    Formatter::new(assoc, fields).display_items(cli, items)
}

/// Utils\pluralize( 'capability', $count ).
fn capability(count: usize) -> &'static str {
    if count == 1 {
        "capability"
    } else {
        "capabilities"
    }
}

fn cap_add(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    persistence_check(cli)?;
    let role = &args[0];
    let mut caps = cap_role(cli, role)?;
    // ! $assoc_args['grant'] || 'false' === $assoc_args['grant'] ? false : true
    let grant = match assoc.get("grant") {
        None => true,
        Some(Arg::Bool(b)) => *b,
        Some(Arg::Str(s)) => !(empty(s) || s == "false"),
    };
    let mut count = 0;
    for cap in &args[1..] {
        let k = key(cap);
        // WP_Role::has_cap: ! empty( $capabilities[ $cap ] ).
        if grant && caps.get(&k).is_some_and(Value::to_bool) {
            continue;
        }
        if !grant && matches!(caps.get(&k), Some(Value::Bool(false))) {
            continue;
        }
        caps.insert(k, Value::Bool(grant));
        wprs_auth::roles::add_cap(
            &mut cli.ctx,
            role.as_bytes(),
            cap.as_bytes(),
            Value::Bool(grant),
        )
        .map_err(roles_error)?;
        count += 1;
    }
    let qualification = if grant { "" } else { " as false" };
    cli.success(&format!(
        "Added {count} {} to '{role}' role{qualification}.",
        capability(count)
    ));
    Ok(())
}

fn cap_remove(cli: &mut Cli, args: &[String], _: &Assoc) -> Result<(), Halt> {
    persistence_check(cli)?;
    let role = &args[0];
    let mut caps = cap_role(cli, role)?;
    let mut count = 0;
    for cap in &args[1..] {
        let k = key(cap);
        // isset( $role_obj->capabilities[ $cap ] ).
        if caps.get(&k).is_none_or(|v| matches!(v, Value::Null)) {
            continue;
        }
        caps.remove(&k);
        wprs_auth::roles::remove_cap(&mut cli.ctx, role.as_bytes(), cap.as_bytes())
            .map_err(roles_error)?;
        count += 1;
    }
    cli.success(&format!(
        "Removed {count} {} from '{role}' role.",
        capability(count)
    ));
    Ok(())
}
