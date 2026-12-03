//! `wp user` (wp-cli/entity-command User_Command, WP-CLI 2.11.0) and
//! WP_CLI\Fetchers\User. Unported leaves (`run: None`) fail explicitly.

use super::Arg;
use super::format::{Formatter, out};
use super::{Assoc, Cli, Command, Halt, Param, unsupported};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::{QueryContext, Row};

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "user add-cap",
        alias: None,
        synopsis: "<user> <cap>",
        params: &[],
        run: Some(super::user_caps::add_cap),
    },
    Command {
        path: "user add-role",
        alias: None,
        synopsis: "<user> [<role>...]",
        params: &[],
        run: Some(super::user_caps::add_role),
    },
    Command {
        path: "user application-password",
        alias: None,
        synopsis: "<command>",
        params: &[],
        run: None,
    },
    Command {
        path: "user check-password",
        alias: None,
        synopsis: "<user> <user_pass> [--escape-chars]",
        params: &[],
        run: Some(check_password),
    },
    Command {
        path: "user create",
        alias: None,
        synopsis: "<user-login> <user-email> [--role=<role>] [--user_pass=<password>] [--user_registered=<yyyy-mm-dd-hh-ii-ss>] [--display_name=<name>] [--user_nicename=<nice_name>] [--user_url=<url>] [--nickname=<nickname>] [--first_name=<first_name>] [--last_name=<last_name>] [--description=<description>] [--rich_editing=<rich_editing>] [--send-email] [--porcelain]",
        params: &[],
        run: Some(super::user_write::create),
    },
    Command {
        path: "user delete",
        alias: None,
        synopsis: "<user>... [--network] [--reassign=<user-id>] [--yes]",
        params: &[],
        run: Some(super::user_write::delete),
    },
    Command {
        path: "user exists",
        alias: None,
        synopsis: "<id>",
        params: &[],
        run: Some(exists),
    },
    Command {
        path: "user generate",
        alias: None,
        synopsis: "[--count=<number>] [--role=<role>] [--format=<format>]",
        params: &[Param {
            name: "format",
            desc: "Render output in a particular format.",
            options: &["progress", "ids"],
            default: Some("progress"),
        }],
        run: Some(super::user_write::generate),
    },
    Command {
        path: "user get",
        alias: None,
        synopsis: "<user> [--field=<field>] [--fields=<fields>] [--format=<format>]",
        params: &[Param {
            name: "format",
            desc: "Render output in a particular format.",
            options: &["table", "csv", "json", "yaml"],
            default: Some("table"),
        }],
        run: Some(get),
    },
    Command {
        path: "user import-csv",
        alias: None,
        synopsis: "<file> [--send-email] [--skip-update]",
        params: &[],
        run: Some(super::user_import::import_csv),
    },
    Command {
        path: "user list",
        alias: None,
        synopsis: "[--role=<role>] [--<field>=<value>] [--network] [--field=<field>] [--fields=<fields>] [--format=<format>]",
        params: &[Param {
            name: "format",
            desc: "Render output in a particular format.",
            options: &["table", "csv", "ids", "json", "count", "yaml"],
            default: Some("table"),
        }],
        run: Some(list),
    },
    Command {
        path: "user list-caps",
        alias: None,
        synopsis: "<user> [--format=<format>] [--origin=<origin>] [--exclude-role-names]",
        params: &[
            Param {
                name: "format",
                desc: "Render output in a particular format.",
                options: &["list", "table", "csv", "json", "count", "yaml"],
                default: Some("list"),
            },
            Param {
                name: "origin",
                desc: "Render output in a particular format.",
                options: &["all", "user", "role"],
                default: Some("all"),
            },
        ],
        run: Some(super::user_caps::list_caps),
    },
    Command {
        path: "user meta",
        alias: None,
        synopsis: "<command>",
        params: &[],
        run: None,
    },
    Command {
        path: "user remove-cap",
        alias: None,
        synopsis: "<user> <cap>",
        params: &[],
        run: Some(super::user_caps::remove_cap),
    },
    Command {
        path: "user remove-role",
        alias: None,
        synopsis: "<user> [<role>...]",
        params: &[],
        run: Some(super::user_caps::remove_role),
    },
    Command {
        path: "user reset-password",
        alias: None,
        synopsis: "<user>... [--skip-email] [--show-password] [--porcelain]",
        params: &[],
        run: Some(super::user_write::reset_password),
    },
    Command {
        path: "user session",
        alias: None,
        synopsis: "<command>",
        params: &[],
        run: None,
    },
    Command {
        path: "user set-role",
        alias: None,
        synopsis: "<user> [<role>]",
        params: &[],
        run: Some(super::user_caps::set_role),
    },
    Command {
        path: "user signup",
        alias: None,
        synopsis: "<command>",
        params: &[],
        run: None,
    },
    Command {
        path: "user spam",
        alias: None,
        synopsis: "<user>...",
        params: &[],
        run: Some(super::multisite::not_multisite),
    },
    Command {
        path: "user term",
        alias: None,
        synopsis: "<command>",
        params: &[],
        run: None,
    },
    Command {
        path: "user unspam",
        alias: None,
        synopsis: "<user>...",
        params: &[],
        run: Some(super::multisite::not_multisite),
    },
    Command {
        path: "user update",
        alias: None,
        synopsis: "<user>... [--user_pass=<password>] [--user_nicename=<nice_name>] [--user_url=<url>] [--user_email=<email>] [--display_name=<display_name>] [--nickname=<nickname>] [--first_name=<first_name>] [--last_name=<last_name>] [--description=<description>] [--rich_editing=<rich_editing>] [--user_registered=<yyyy-mm-dd-hh-ii-ss>] [--role=<role>] --<field>=<value> [--skip-email]",
        params: &[],
        run: Some(super::user_write::update),
    },
];

/// WP_User::get_data_by( $field, $value )->ID through get_user_by(), with
/// `$field` one of `id`, `email` or `login`.
fn user_by(cli: &mut Cli, field: &str, value: &str) -> Result<Option<i64>, Halt> {
    let (column, value) = if field == "id" {
        let value = Value::String(value.as_bytes().to_vec());
        if value.numeric_value().is_none() {
            return Ok(None);
        }
        match value.to_int() {
            n if n < 1 => return Ok(None),
            n => ("ID", n.to_string().into_bytes()),
        }
    } else {
        let trimmed = wprs_php::functions::trim_default(value.as_bytes()).to_vec();
        // `! $value`: '' and '0' find no user.
        if trimmed.is_empty() || trimmed == b"0" {
            return Ok(None);
        }
        if field == "email" {
            ("user_email", trimmed)
        } else {
            let login = wprs_formatting::slug::sanitize_user::<
                _,
                <crate::Ctx as wprs_formatting::utf8::Utf8Context>::Error,
            >(&mut cli.ctx, &trimmed, false)
            .map_err(|e| super::error(&format!("wprs: could not sanitize the login: {e}")))?;
            ("user_login", login)
        }
    };
    let prefix = cli.ctx.table_prefix();
    let rows = cli
        .ctx
        .query_rows(&format!(
            "SELECT ID FROM {prefix}users WHERE {column} = '{}' LIMIT 1",
            String::from_utf8_lossy(&wprs_db::esc_sql(&value))
        ))
        .map_err(|e| super::error(&format!("wprs: could not read the user: {e}")))?;
    Ok(rows.first().map(|row| {
        let id = row
            .iter()
            .find(|(n, _)| n == "ID")
            .and_then(|(_, v)| v.clone())
            .unwrap_or_default();
        Value::String(id).to_int()
    }))
}

/// Fetchers\User::get: the user's ID, or None.
pub(super) fn fetch(cli: &mut Cli, arg: &str) -> Result<Option<i64>, Halt> {
    if std::env::var_os("WP_CLI_FORCE_USER_LOGIN").is_some_and(|v| !v.is_empty() && v != "0") {
        return user_by(cli, "login", arg);
    }
    let value = Value::String(arg.as_bytes().to_vec());
    if value.numeric_value().is_some() {
        let check = user_by(cli, "login", arg)?;
        let user = user_by(cli, "id", arg)?;
        if check.is_some() && user.is_some() {
            cli.warning(&format!(
                "Ambiguous user match detected (both ID and user_login exist for identifier '{}'). WP-CLI will default to the ID, but you can force user_login instead with WP_CLI_FORCE_USER_LOGIN=1.",
                value.to_int()
            ));
        }
        Ok(user)
    } else if wprs_formatting::email::is_email(&mut cli.ctx, arg.as_bytes()).to_bool() {
        match user_by(cli, "email", arg)? {
            Some(id) => Ok(Some(id)),
            // Logins can be emails.
            None => user_by(cli, "login", arg),
        }
    } else {
        user_by(cli, "login", arg)
    }
}

/// Fetchers\Base::get_check with Fetchers\User's message (`%s`).
pub(super) fn fetch_check(cli: &mut Cli, arg: &str) -> Result<i64, Halt> {
    match fetch(cli, arg)? {
        Some(id) => Ok(id),
        None => {
            let message = if std::env::var_os("WP_CLI_FORCE_USER_LOGIN")
                .is_some_and(|v| !v.is_empty() && v != "0")
            {
                format!("Invalid user login: '{arg}'")
            } else {
                format!("Invalid user ID, email or login: '{arg}'")
            };
            Err(cli.error(&message))
        }
    }
}

fn exists(cli: &mut Cli, args: &[String], _: &Assoc) -> Result<(), Halt> {
    if fetch(cli, &args[0])?.is_some() {
        cli.success(&format!("User with ID {} exists.", args[0]));
        Ok(())
    } else {
        Err(Halt(1))
    }
}

/// User_Command::check_password: exit status 0 when wp_check_password()
/// accepts the password, 1 otherwise.
fn check_password(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    use wprs_formatting::comment::{addslashes, stripslashes};
    let escape = assoc
        .get("escape-chars")
        .is_some_and(|a| super::format::truthy(&super::format::arg_string(a)));
    let pass = args[1].as_bytes();
    if !escape && addslashes(&stripslashes(pass)) != pass {
        cli.warning("Password contains characters that need to be escaped. Please escape them manually or use the `--escape-chars` option.");
    }
    let id = fetch_check(cli, &args[0])?;
    let row = user_row(cli, id)?;
    let pass = if escape {
        addslashes(pass)
    } else {
        pass.to_vec()
    };
    let hash = super::post::row_text(&row, "user_pass");
    // Only bcrypt hashes are ported (phpass and MD5 hashes are not).
    if !hash.is_empty() && !hash.starts_with(b"$wp$2y$") && !hash.starts_with(b"$2y$") {
        return Err(unsupported("wp_check_password() for non-bcrypt hashes"));
    }
    if wprs_auth::pluggable::check_password(&pass, hash) {
        Ok(())
    } else {
        Err(Halt(1))
    }
}

/// User_Command::$obj_fields.
const OBJ_FIELDS: &[&str] = &[
    "ID",
    "user_login",
    "display_name",
    "user_email",
    "user_registered",
    "roles",
];

fn row_error(e: impl std::fmt::Display) -> Halt {
    super::error(&format!("wprs: could not read the user: {e}"))
}

/// The users row (WP_User::$data), in column order.
pub(super) fn user_row(cli: &mut Cli, id: i64) -> Result<Row, Halt> {
    let prefix = cli.ctx.table_prefix();
    let rows = cli
        .ctx
        .query_rows(&format!(
            "SELECT * FROM {prefix}users WHERE ID = {id} LIMIT 1"
        ))
        .map_err(row_error)?;
    rows.into_iter()
        .next()
        .ok_or_else(|| row_error(format_args!("user {id} vanished")))
}

/// wp_roles()->role_names keys: the stored roles, in stored order.
fn role_keys(cli: &mut Cli) -> Result<Vec<Key>, Halt> {
    let prefix = cli.ctx.table_prefix();
    let roles = wprs_options::get(&mut cli.ctx, &format!("{prefix}user_roles"), None)
        .map_err(|e| super::error(&format!("wprs: could not read the roles: {e}")))?;
    match roles {
        Value::Array(roles) => Ok(roles.iter().map(|(k, _)| k.clone()).collect()),
        _ => Err(unsupported("sites without stored roles")),
    }
}

/// WP_User::$roles: array_filter( array_keys( $this->caps ),
/// [ wp_roles(), 'is_role' ] ), with $caps the first capabilities meta value.
fn user_roles(cli: &mut Cli, id: i64, roles: &[Key]) -> Result<Vec<Vec<u8>>, Halt> {
    let prefix = cli.ctx.table_prefix();
    let rows = cli
        .ctx
        .query_rows(&format!(
            "SELECT meta_value FROM {prefix}usermeta WHERE user_id = {id} AND meta_key = '{prefix}capabilities' ORDER BY umeta_id ASC LIMIT 1"
        ))
        .map_err(row_error)?;
    let raw = rows
        .first()
        .and_then(|row| row.first())
        .and_then(|(_, v)| v.clone())
        .unwrap_or_default();
    let (_, caps) = super::option::wordpress_text(&raw)?;
    let Value::Array(caps) = caps else {
        return Ok(Vec::new());
    };
    Ok(caps
        .iter()
        .filter(|(k, _)| roles.contains(k))
        .map(|(k, _)| match k {
            Key::Int(n) => n.to_string().into_bytes(),
            Key::String(s) => s.clone(),
        })
        .collect())
}

fn row_vars(row: &Row, id_int: bool) -> PhpArray {
    let mut vars = PhpArray::new();
    for (name, value) in row {
        let bytes = value.clone().unwrap_or_default();
        let value = if id_int && name == "ID" {
            Value::Int(Value::String(bytes).to_int())
        } else {
            Value::String(bytes)
        };
        vars.insert(Key::from_bytes(name.as_bytes().to_vec()), value);
    }
    vars
}

/// User_Command::get: WP_User::to_array() plus `roles` joined with ', '.
fn get(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let id = fetch_check(cli, &args[0])?;
    let row = user_row(cli, id)?;
    let roles = role_keys(cli)?;
    let mut item = row_vars(&row, false);
    item.insert(
        Key::from_bytes(b"roles".to_vec()),
        Value::String(user_roles(cli, id, &roles)?.join(&b", "[..])),
    );
    Formatter::new(assoc, OBJ_FIELDS)
        .prefix("user")
        .display_item(cli, item)
}

/// The WP_User fields `wp user list` renders from: its data, ID, the
/// joined roles and the url User_Command adds. Other names reach
/// WP_User::__get (user meta), which is not ported here. `--fields` names
/// are taken as given (display_items gets an iterator, so find_item_key's
/// `user_` prefix does not apply); `--field` gets the prefix.
fn listed_field(field: &str, prefixed: bool) -> bool {
    const KNOWN: &[&str] = &[
        "ID",
        "user_login",
        "user_pass",
        "user_nicename",
        "user_email",
        "user_url",
        "user_registered",
        "user_activation_key",
        "user_status",
        "display_name",
        "roles",
        "url",
    ];
    KNOWN.contains(&field) || (prefixed && KNOWN.contains(&format!("user_{field}").as_str()))
}

/// wp_get_users_with_no_role() for the current site: the user_id column of
/// the capabilities rows that match no role name.
fn users_with_no_role(cli: &mut Cli) -> Result<Vec<Vec<u8>>, Halt> {
    let names: Vec<u8> = role_keys(cli)?
        .iter()
        .map(|k| match k {
            Key::Int(n) => n.to_string().into_bytes(),
            Key::String(s) => s.clone(),
        })
        .collect::<Vec<_>>()
        .join(&b"|"[..]);
    // preg_replace( '/[^a-zA-Z_\|-]/', '', $regex ).
    let regex: Vec<u8> = names
        .into_iter()
        .filter(|b| b.is_ascii_alphabetic() || matches!(b, b'_' | b'|' | b'-'))
        .collect();
    let prefix = cli.ctx.table_prefix();
    let rows = cli
        .ctx
        .query_rows(&format!(
            "SELECT user_id\n\t\t\tFROM {prefix}usermeta\n\t\t\tWHERE meta_key = '{prefix}capabilities'\n\t\t\tAND meta_value NOT REGEXP '{}'",
            String::from_utf8_lossy(&regex)
        ))
        .map_err(row_error)?;
    Ok(rows
        .into_iter()
        .filter_map(|row| row.into_iter().next().and_then(|(_, v)| v))
        .collect())
}

/// User_Command::list_: get_users() over the assoc args.
fn list(cli: &mut Cli, _: &[String], assoc: &Assoc) -> Result<(), Halt> {
    if assoc.get("network").is_some_and(|n| {
        matches!(n, Arg::Bool(true)) || matches!(n, Arg::Str(s) if super::format::truthy(s))
    }) {
        return Err(cli.error("This is not a multisite installation."));
    }
    let mut formatter = Formatter::new(assoc, OBJ_FIELDS).prefix("user");
    let format = formatter.format().to_string();
    let (wanted, prefixed): (Vec<String>, bool) = match (assoc.str("field"), assoc.str("fields")) {
        (Some(field), _) => (vec![field.to_string()], true),
        (None, Some(fields)) => (
            fields.split(',').map(|f| f.trim().to_string()).collect(),
            false,
        ),
        (None, None) => (Vec::new(), false),
    };
    if !matches!(format.as_str(), "ids" | "count")
        && let Some(field) = wanted.iter().find(|f| !listed_field(f, prefixed))
    {
        return Err(unsupported(format_args!(
            "wp user list field {field} (WP_User::__get user meta)"
        )));
    }
    let mut vars = PhpArray::new();
    for (name, arg) in assoc.iter() {
        let value = match arg {
            Arg::Str(s) => Value::String(s.as_bytes().to_vec()),
            Arg::Bool(b) => Value::Bool(*b),
        };
        // process_csv_arguments_to_arrays: keys holding "__" are exploded.
        let value = if name.contains("__") {
            let text: &[u8] = match arg {
                Arg::Str(s) => s.as_bytes(),
                Arg::Bool(true) => b"1",
                Arg::Bool(false) => b"",
            };
            let mut list = PhpArray::new();
            for (i, part) in text.split(|b| *b == b',').enumerate() {
                list.insert(Key::Int(i as i64), Value::String(part.to_vec()));
            }
            Value::Array(list)
        } else {
            value
        };
        vars.insert(Key::from_bytes(name.as_bytes().to_vec()), value);
    }
    if matches!(assoc.get("role"), Some(Arg::Str(r)) if r == "none") {
        let ids = users_with_no_role(cli)?;
        if !ids.is_empty() {
            let mut include = PhpArray::new();
            for (i, id) in ids.into_iter().enumerate() {
                include.insert(Key::Int(i as i64), Value::String(id));
            }
            vars.insert(Key::from_bytes(b"include".to_vec()), Value::Array(include));
            vars.remove(&Key::from_bytes(b"role".to_vec()));
        }
    }
    // 'ids' and 'all_with_meta' run the same SELECT of user IDs.
    vars.insert(
        Key::from_bytes(b"fields".to_vec()),
        Value::String(b"ID".to_vec()),
    );
    vars.insert(Key::from_bytes(b"count_total".to_vec()), Value::Bool(false));
    let ids = wprs_query::user_query::query(&mut cli.ctx, &vars)
        .map_err(|e| match e {
            wprs_query::QueryError::Unsupported(what) => unsupported(format_args!("{what}")),
            e => super::error(&format!("wprs: the user query failed: {e}")),
        })?
        .ids;
    match format.as_str() {
        "ids" => {
            let ids: Vec<String> = ids.iter().map(i64::to_string).collect();
            out(ids.join(" ").as_bytes());
            Ok(())
        }
        "count" => {
            if formatter.has_field() {
                return Err(unsupported("--field with --format=count"));
            }
            formatter.display_items(cli, vec![PhpArray::new(); ids.len()])
        }
        _ => {
            let roles = role_keys(cli)?;
            let mut items = Vec::with_capacity(ids.len());
            for id in ids {
                let row = user_row(cli, id)?;
                let mut item = row_vars(&row, true);
                item.insert(
                    Key::from_bytes(b"roles".to_vec()),
                    Value::String(user_roles(cli, id, &roles)?.join(&b","[..])),
                );
                let nicename = super::post::row_text(&row, "user_nicename").to_vec();
                let url = wprs_feeds::permalinks::get_author_posts_url(&mut cli.ctx, id, &nicename)
                    .map_err(|e| unsupported(format_args!("get_author_posts_url here ({e:?})")))?;
                item.insert(Key::from_bytes(b"url".to_vec()), Value::String(url));
                items.push(item);
            }
            formatter.display_items(cli, items)
        }
    }
}
