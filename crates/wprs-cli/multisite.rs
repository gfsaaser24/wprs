//! Multisite WP-CLI commands (WP-CLI 2.11.0):
//! `wp network meta`, `wp super-admin`, `wp user signup`,
//! plus shared `not_multisite` guard used by `wp site` and `wp user`.

use super::format::arg_string;
use super::{Assoc, Cli, Command, Halt, Param};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::QueryContext as _;

pub(super) const META_WRITE_FORMAT: Param = Param {
    name: "format",
    desc: "Render output in a particular format.",
    options: &["plaintext", "json"],
    default: Some("plaintext"),
};

pub(super) const META_GET_FORMAT: Param = Param {
    name: "format",
    desc: "Render output in a particular format.",
    options: &["var_export", "json", "yaml"],
    default: Some("var_export"),
};

pub(super) const META_LIST_FORMAT: Param = Param {
    name: "format",
    desc: "Render output in a particular format.",
    options: &["table", "csv", "json", "yaml", "count"],
    default: Some("table"),
};

pub(super) const META_LIST_ORDERBY: Param = Param {
    name: "orderby",
    desc: "Set orderby which field.",
    options: &["id", "meta_key", "meta_value"],
    default: Some("id"),
};

pub(super) const META_LIST_ORDER: Param = Param {
    name: "order",
    desc: "Set ascending or descending order.",
    options: &["asc", "desc"],
    default: Some("asc"),
};

const SUPER_ADMIN_LIST_FORMAT: Param = Param {
    name: "format",
    desc: "Render output in a particular format.",
    options: &["list", "table", "csv", "json", "count", "ids", "yaml"],
    default: Some("list"),
};

const SIGNUP_GET_FORMAT: Param = Param {
    name: "format",
    desc: "Render output in a particular format.",
    options: &["table", "csv", "json", "yaml"],
    default: Some("table"),
};

const SIGNUP_LIST_FORMAT: Param = Param {
    name: "format",
    desc: "Render output in a particular format.",
    options: &["table", "csv", "ids", "json", "count", "yaml"],
    default: Some("table"),
};

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "network meta",
        alias: None,
        synopsis: "<command>",
        params: &[],
        run: None,
    },
    Command {
        path: "network meta add",
        alias: None,
        synopsis: "<id> <key> [<value>] [--format=<format>]",
        params: &[META_WRITE_FORMAT],
        run: Some(network_meta_add),
    },
    Command {
        path: "network meta delete",
        alias: None,
        synopsis: "<id> [<key>] [<value>] [--all]",
        params: &[],
        run: Some(network_meta_delete),
    },
    Command {
        path: "network meta get",
        alias: None,
        synopsis: "<id> <key> [--format=<format>]",
        params: &[META_GET_FORMAT],
        run: Some(network_meta_get),
    },
    Command {
        path: "network meta list",
        alias: None,
        synopsis: "<id> [--keys=<keys>] [--fields=<fields>] [--format=<format>] [--orderby=<fields>] [--order=<order>] [--unserialize]",
        params: &[META_LIST_FORMAT, META_LIST_ORDERBY, META_LIST_ORDER],
        run: Some(network_meta_list),
    },
    Command {
        path: "network meta patch",
        alias: None,
        synopsis: "<action> <id> <key> <key-path>... [<value>] [--format=<format>]",
        params: &[META_WRITE_FORMAT],
        run: Some(not_multisite),
    },
    Command {
        path: "network meta pluck",
        alias: None,
        synopsis: "<id> <key> <key-path>... [--format=<format>]",
        params: &[],
        run: Some(not_multisite),
    },
    Command {
        path: "network meta update",
        alias: None,
        synopsis: "<id> <key> [<value>] [--format=<format>]",
        params: &[META_WRITE_FORMAT],
        run: Some(network_meta_update),
    },
    Command {
        path: "super-admin add",
        alias: None,
        synopsis: "<user>...",
        params: &[],
        run: Some(super_admin_add),
    },
    Command {
        path: "super-admin list",
        alias: None,
        synopsis: "[--format=<format>]",
        params: &[SUPER_ADMIN_LIST_FORMAT],
        run: Some(super_admin_list),
    },
    Command {
        path: "super-admin remove",
        alias: None,
        synopsis: "<user>...",
        params: &[],
        run: Some(super_admin_remove),
    },
    Command {
        path: "user signup activate",
        alias: None,
        synopsis: "<signup>...",
        params: &[],
        run: Some(not_multisite),
    },
    Command {
        path: "user signup delete",
        alias: None,
        synopsis: "[<signup>...] [--all]",
        params: &[],
        run: Some(not_multisite),
    },
    Command {
        path: "user signup get",
        alias: None,
        synopsis: "<signup> [--field=<field>] [--fields=<fields>] [--format=<format>]",
        params: &[SIGNUP_GET_FORMAT],
        run: Some(not_multisite),
    },
    Command {
        path: "user signup list",
        alias: None,
        synopsis: "[--<field>=<value>] [--field=<field>] [--fields=<fields>] [--format=<format>] [--per_page=<per_page>]",
        params: &[SIGNUP_LIST_FORMAT],
        run: Some(not_multisite),
    },
];

/// WP-CLI's `if ( ! is_multisite() ) { WP_CLI::error( 'This is not a multisite installation.' ); }`.
pub(super) fn not_multisite(cli: &mut Cli, _args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    Err(cli.error("This is not a multisite installation."))
}

fn require_multisite(cli: &mut Cli) -> Result<(), Halt> {
    if !cli.ctx.is_multisite {
        return Err(cli.error("This is not a multisite installation."));
    }
    Ok(())
}

fn parse_meta_value(raw: &str, assoc: &Assoc) -> Result<Value, String> {
    let format = assoc
        .get("format")
        .map(arg_string)
        .unwrap_or_else(|| "plaintext".to_string());
    if format == "json" {
        let json: serde_json::Value = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        Ok(Value::from_json(json))
    } else {
        Ok(Value::String(raw.as_bytes().to_vec()))
    }
}

fn network_meta_get(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    require_multisite(cli)?;
    let network_id = args
        .first()
        .and_then(|s| s.parse::<i64>().ok())
        .ok_or_else(|| cli.error("Invalid network ID."))?;
    let meta_key = args.get(1).ok_or_else(|| cli.error("Missing meta key."))?;
    let val = wprs_options::site::get_network(
        &mut cli.ctx,
        &Value::Int(network_id),
        meta_key,
        Value::Bool(false),
    )
    .map_err(|e| cli.error(&e.to_string()))?;
    if val == Value::Bool(false) {
        return Err(Halt(1));
    }
    let format = assoc
        .get("format")
        .map(arg_string)
        .unwrap_or_else(|| "var_export".to_string());
    if format == "json" {
        let text = serde_json::to_string(&crate::php_json(&val)).unwrap_or_default();
        cli.line(text.as_bytes());
    } else {
        cli.line(&val.to_string_bytes());
    }
    Ok(())
}

fn network_meta_add(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    require_multisite(cli)?;
    let network_id = args
        .first()
        .and_then(|s| s.parse::<i64>().ok())
        .ok_or_else(|| cli.error("Invalid network ID."))?;
    let meta_key = args.get(1).ok_or_else(|| cli.error("Missing meta key."))?;
    let raw_val = args.get(2).map(String::as_str).unwrap_or("");
    let val = parse_meta_value(raw_val, assoc).map_err(|e| cli.error(&e))?;
    let added =
        wprs_options::site::add_network(&mut cli.ctx, &Value::Int(network_id), meta_key, val)
            .map_err(|e| cli.error(&e.to_string()))?;
    if added {
        cli.success("Added custom field.");
        Ok(())
    } else {
        Err(cli.error(&format!("Could not add custom field '{meta_key}'.")))
    }
}

fn network_meta_update(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    require_multisite(cli)?;
    let network_id = args
        .first()
        .and_then(|s| s.parse::<i64>().ok())
        .ok_or_else(|| cli.error("Invalid network ID."))?;
    let meta_key = args.get(1).ok_or_else(|| cli.error("Missing meta key."))?;
    let raw_val = args.get(2).map(String::as_str).unwrap_or("");
    let val = parse_meta_value(raw_val, assoc).map_err(|e| cli.error(&e))?;
    let updated =
        wprs_options::site::update_network(&mut cli.ctx, &Value::Int(network_id), meta_key, val)
            .map_err(|e| cli.error(&e.to_string()))?;
    if updated {
        cli.success("Updated custom field.");
    } else {
        cli.success(&format!(
            "Value passed for '{meta_key}' custom field is unchanged."
        ));
    }
    Ok(())
}

fn network_meta_delete(cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    require_multisite(cli)?;
    let network_id = args
        .first()
        .and_then(|s| s.parse::<i64>().ok())
        .ok_or_else(|| cli.error("Invalid network ID."))?;
    let meta_key = args.get(1).ok_or_else(|| cli.error("Missing meta key."))?;
    let deleted =
        wprs_options::site::delete_network(&mut cli.ctx, &Value::Int(network_id), meta_key)
            .map_err(|e| cli.error(&e.to_string()))?;
    if deleted {
        cli.success("Deleted custom field.");
        Ok(())
    } else {
        Err(cli.error(&format!("Could not delete custom field '{meta_key}'.")))
    }
}

fn network_meta_list(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    require_multisite(cli)?;
    let network_id = args
        .first()
        .and_then(|s| s.parse::<i64>().ok())
        .ok_or_else(|| cli.error("Invalid network ID."))?;
    let base = cli.ctx.base_prefix();
    let rows = cli
        .ctx
        .query_rows(&format!(
            "SELECT site_id, meta_key, meta_value FROM `{base}sitemeta` WHERE site_id = {network_id} ORDER BY meta_id ASC"
        ))
        .map_err(|e| cli.error(&e.to_string()))?;
    let format = assoc
        .get("format")
        .map(arg_string)
        .unwrap_or_else(|| "table".to_string());
    if format == "count" {
        cli.line(rows.len().to_string().as_bytes());
        return Ok(());
    }
    let fields = vec![
        "site_id".to_string(),
        "meta_key".to_string(),
        "meta_value".to_string(),
    ];
    let mut items = Vec::with_capacity(rows.len());
    for row in &rows {
        let mut arr = PhpArray::new();
        for (col, val) in row {
            arr.insert(
                Key::from_bytes(col.as_bytes().to_vec()),
                Value::String(val.clone().unwrap_or_default()),
            );
        }
        items.push(arr);
    }
    if format == "json" {
        let json_rows: Vec<serde_json::Value> = items
            .iter()
            .map(|a| crate::php_json(&Value::Array(a.clone())))
            .collect();
        cli.line(
            serde_json::to_string(&json_rows)
                .unwrap_or_else(|_| "[]".to_string())
                .as_bytes(),
        );
        return Ok(());
    }
    super::format::show_table(cli, &items, &fields)
}

fn resolve_user_id_by_arg(cli: &mut Cli, raw: &str) -> Result<i64, Halt> {
    let base = cli.ctx.base_prefix();
    if let Ok(id) = raw.parse::<i64>()
        && id > 0
    {
        let rows = cli
            .ctx
            .query_rows(&format!(
                "SELECT ID FROM `{base}users` WHERE ID = {id} LIMIT 1"
            ))
            .map_err(|e| cli.error(&e.to_string()))?;
        if !rows.is_empty() {
            return Ok(id);
        }
    }
    let esc = String::from_utf8_lossy(&wprs_db::esc_sql(raw.as_bytes())).into_owned();
    let rows = cli
        .ctx
        .query_rows(&format!(
            "SELECT ID FROM `{base}users` WHERE user_login = '{esc}' OR user_email = '{esc}' LIMIT 1"
        ))
        .map_err(|e| cli.error(&e.to_string()))?;
    rows.first()
        .and_then(|r| r.iter().find(|(k, _)| k.eq_ignore_ascii_case("ID")))
        .and_then(|(_, v)| v.as_deref())
        .and_then(|b| std::str::from_utf8(b).ok())
        .and_then(|s| s.parse::<i64>().ok())
        .ok_or_else(|| cli.error(&format!("Invalid user ID, email or login: '{raw}'")))
}

fn super_admin_list(cli: &mut Cli, _args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    require_multisite(cli)?;
    let admins = wprs_auth::capabilities::get_super_admins(&mut cli.ctx)
        .map_err(|e| cli.error(&e.to_string()))?;
    let mut logins = Vec::new();
    if let Value::Array(arr) = admins {
        for (_, v) in arr.iter() {
            let s = String::from_utf8_lossy(&v.to_string_bytes()).into_owned();
            if !s.is_empty() {
                logins.push(s);
            }
        }
    }
    let format = assoc
        .get("format")
        .map(arg_string)
        .unwrap_or_else(|| "list".to_string());
    match format.as_str() {
        "count" => cli.line(logins.len().to_string().as_bytes()),
        "json" => {
            let text = serde_json::to_string(&logins).unwrap_or_else(|_| "[]".to_string());
            cli.line(text.as_bytes());
        }
        _ => {
            for login in &logins {
                cli.line(login.as_bytes());
            }
        }
    }
    Ok(())
}

fn super_admin_add(cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    require_multisite(cli)?;
    let mut granted = 0usize;
    for raw in args {
        let uid = resolve_user_id_by_arg(cli, raw)?;
        if wprs_auth::capabilities::grant_super_admin_for(&mut cli.ctx, uid)
            .map_err(|e| cli.error(&e.to_string()))?
        {
            granted += 1;
        }
    }
    cli.success(&format!(
        "Granted super-admin capabilities to {granted} user(s)."
    ));
    Ok(())
}

fn super_admin_remove(cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    require_multisite(cli)?;
    let mut revoked = 0usize;
    for raw in args {
        let uid = resolve_user_id_by_arg(cli, raw)?;
        if wprs_auth::capabilities::revoke_super_admin_for(&mut cli.ctx, uid)
            .map_err(|e| cli.error(&e.to_string()))?
        {
            revoked += 1;
        }
    }
    cli.success(&format!(
        "Revoked super-admin capabilities from {revoked} user(s)."
    ));
    Ok(())
}
