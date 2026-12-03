//! `wp user session destroy|list` (wp-cli/entity-command
//! User_Session_Command, WP-CLI 2.11.0) over WP_User_Meta_Session_Tokens.

use super::format::{Formatter, out, truthy};
use super::user::fetch_check;
use super::{Assoc, Cli, Command, Halt, Param, unsupported};
use wprs_auth::cookie::AuthError;
use wprs_php::{Key, PhpArray, Value};

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "user session destroy",
        alias: None,
        synopsis: "<user> [<token>] [--all]",
        params: &[],
        run: Some(destroy),
    },
    Command {
        path: "user session list",
        alias: None,
        synopsis: "<user> [--fields=<fields>] [--format=<format>]",
        params: &[Param {
            name: "format",
            desc: "Render output in a particular format.",
            options: &["table", "csv", "json", "yaml", "count", "ids"],
            default: Some("table"),
        }],
        run: Some(list),
    },
];

/// User_Session_Command::$fields.
const FIELDS: &[&str] = &["token", "login_time", "expiration_time", "ip", "ua"];

fn auth_error(e: AuthError) -> Halt {
    match e {
        AuthError::Unsupported(part) => unsupported(part),
        other => super::error(&format!("wprs: the session tokens failed: {other:?}")),
    }
}

/// PHP's date( 'Y-m-d H:i:s', $ts ) under WordPress's UTC default zone.
fn date(value: Option<&Value>) -> Result<Value, Halt> {
    let ts = match value {
        Some(Value::Int(n)) => *n,
        _ => {
            return Err(unsupported(
                "a session without an integer login or expiration",
            ));
        }
    };
    Ok(Value::String(wprs_php::date::gmdate_mysql(ts).into_bytes()))
}

/// User_Session_Command::get_all_sessions: get_sessions() with `token`,
/// `login_time` and `expiration_time` added to each session.
fn all_sessions(cli: &mut Cli, user_id: i64) -> Result<Vec<(Key, PhpArray)>, Halt> {
    let sessions =
        wprs_auth::sessions::get_sessions(&mut cli.ctx, user_id as u64).map_err(auth_error)?;
    let mut items = Vec::new();
    for (token, session) in sessions.iter() {
        let Value::Array(mut session) = session.clone() else {
            return Err(unsupported("a non-array session"));
        };
        let token_value = match token {
            Key::Int(n) => Value::Int(*n),
            Key::String(s) => Value::String(s.clone()),
        };
        session.insert(Key::from_bytes(b"token".to_vec()), token_value);
        let login = date(session.get(&Key::from_bytes(b"login".to_vec())))?;
        session.insert(Key::from_bytes(b"login_time".to_vec()), login);
        let expiration = date(session.get(&Key::from_bytes(b"expiration".to_vec())))?;
        session.insert(Key::from_bytes(b"expiration_time".to_vec()), expiration);
        items.push((token.clone(), session));
    }
    Ok(items)
}

fn destroy(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let user_id = fetch_check(cli, &args[0])?;
    let token = args.get(1).cloned();
    let all = assoc
        .get("all")
        .is_some_and(|a| truthy(&super::format::arg_string(a)));
    let token = token.filter(|t| truthy(t));
    if token.is_some() && all {
        return Err(cli.error("The --all flag cannot be specified along with a session token."));
    }
    if all {
        wprs_auth::sessions::destroy_all(&mut cli.ctx, user_id as u64).map_err(auth_error)?;
        cli.success("Destroyed all sessions.");
        return Ok(());
    }
    let sessions = all_sessions(cli, user_id)?;
    let key = match token {
        Some(token) => Key::from_bytes(token.into_bytes()),
        None => match sessions.last() {
            Some((key, _)) => key.clone(),
            // success(), then `end( array() )['token']` reads an offset on
            // false: PHP's warning is not ported.
            None => {
                return Err(unsupported(
                    "wp user session destroy for a user without sessions",
                ));
            }
        },
    };
    if !sessions.iter().any(|(k, _)| *k == key) {
        return Err(cli.error("Session not found."));
    }
    let verifier = match &key {
        Key::Int(n) => n.to_string().into_bytes(),
        Key::String(s) => s.clone(),
    };
    wprs_auth::sessions::update_session(&mut cli.ctx, user_id as u64, &verifier, None)
        .map_err(auth_error)?;
    let remaining = wprs_auth::sessions::get_sessions(&mut cli.ctx, user_id as u64)
        .map_err(auth_error)?
        .iter()
        .count();
    cli.success(&format!("Destroyed session. {remaining} remaining."));
    Ok(())
}

fn list(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let user_id = fetch_check(cli, &args[0])?;
    let mut formatter = Formatter::new(assoc, FIELDS);
    let sessions = all_sessions(cli, user_id)?;
    if formatter.format() == "ids" {
        let ids: Vec<Vec<u8>> = sessions
            .iter()
            .map(|(k, _)| match k {
                Key::Int(n) => n.to_string().into_bytes(),
                Key::String(s) => s.clone(),
            })
            .collect();
        out(&ids.join(&b' '));
        return Ok(());
    }
    formatter.display_items(cli, sessions.into_iter().map(|(_, s)| s).collect())
}
