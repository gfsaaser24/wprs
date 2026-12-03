//! `wp user create|update|delete` (wp-cli/entity-command User_Command,
//! WP-CLI 2.11.0), single site, over wp_insert_user(), wp_update_user() and
//! wp_delete_user().

use super::format::{arg_string, truthy};
use super::post::row_text;
use super::user::{fetch, user_row};
use super::{Arg, Assoc, Cli, Halt, unsupported};
use wprs_model::ModelError;
use wprs_model::user::{NewUser, UserUpdate};
use wprs_php::Value;
use wprs_query::QueryContext as _;

/// Utils\get_flag_value( $assoc_args, $key ) as a string, or None.
fn flag(assoc: &Assoc, key: &str) -> Option<String> {
    assoc.get(key).map(arg_string)
}

pub(super) fn flag_set(assoc: &Assoc, key: &str) -> bool {
    flag(assoc, key).is_some_and(|v| truthy(&v))
}

pub(super) fn model_error(cli: &mut Cli, error: ModelError) -> Halt {
    match error {
        ModelError::Unsupported(part) => unsupported(part),
        ModelError::Invalid(_, message) => cli.error(message),
        other => super::error(&format!("wprs: the user write failed: {other}")),
    }
}

/// wp_slash() of a string: the password is hashed with its slashes.
fn addslashes(value: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(value.len());
    for &byte in value.as_bytes() {
        match byte {
            b'\'' | b'"' | b'\\' => {
                out.push(b'\\');
                out.push(byte);
            }
            0 => out.extend_from_slice(b"\\0"),
            _ => out.push(byte),
        }
    }
    out
}

/// get_role( $role ) !== null.
pub(super) fn role_exists(role: &str, cli: &mut Cli) -> Result<bool, Halt> {
    Ok(
        wprs_auth::roles::capabilities(&mut cli.ctx, role.as_bytes())
            .map_err(|e| super::error(&format!("wprs: could not read the roles: {e}")))?
            .is_some(),
    )
}

pub(super) fn default_role(cli: &mut Cli) -> Result<String, Halt> {
    match wprs_options::get(&mut cli.ctx, "default_role", None)
        .map_err(|e| super::error(&format!("wprs: could not read default_role: {e}")))?
    {
        Value::String(s) => Ok(String::from_utf8_lossy(&s).into_owned()),
        Value::Bool(false) | Value::Null => Ok(String::new()),
        _ => Err(unsupported("a non-string default_role")),
    }
}

/// Quotes and backslashes reach wp_insert_user() slashed in fields wprs
/// stores without the slash round trip.
pub(super) fn refuse_slashes(name: &str, value: &str) -> Result<(), Halt> {
    if value.bytes().any(|b| matches!(b, b'\\' | b'\'' | b'"' | 0)) {
        return Err(unsupported(format!(
            "quotes or backslashes in wp user {name}"
        )));
    }
    Ok(())
}

/// User_Command::create, single site.
pub(super) fn create(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let (login, email) = (&args[0], &args[1]);
    refuse_slashes("logins and emails", login)?;
    refuse_slashes("logins and emails", email)?;
    if wprs_model::user::username_exists(&mut cli.ctx, login.as_bytes())
        .map_err(|e| model_error(cli, e))?
        .is_some()
    {
        return Err(cli.error(&format!("The '{login}' username is already registered.")));
    }
    if !wprs_formatting::email::is_email(&mut cli.ctx, email.as_bytes()).to_bool() {
        return Err(cli.error(&format!("The '{email}' email address is invalid.")));
    }
    let text = |key: &str| flag(assoc, key).unwrap_or_default();
    let (registered, display_name, nickname, first_name, last_name, description, url) = (
        text("user_registered"),
        text("display_name"),
        text("nickname"),
        text("first_name"),
        text("last_name"),
        text("description"),
        text("user_url"),
    );
    refuse_slashes("--user_url", &url)?;
    refuse_slashes("--user_registered", &registered)?;
    let (password, generated) = match assoc.get("user_pass") {
        Some(value) => (arg_string(value), false),
        None => (
            wprs_auth::pluggable::generate_password_special(24)
                .map_err(|_| super::error("wprs: could not generate a password."))?,
            true,
        ),
    };
    let role = match assoc.get("role") {
        Some(value) => arg_string(value),
        None => default_role(cli)?,
    };
    if truthy(&role) && !role_exists(&role, cli)? {
        return Err(cli.error(&format!("Role doesn't exist: {role}")));
    }
    let slashed_password = addslashes(&password);
    let id = wprs_model::user::insert_new_user(
        &mut cli.ctx,
        &NewUser {
            login: login.as_bytes(),
            password: &slashed_password,
            email: email.as_bytes(),
            url: Some(url.as_bytes()),
            nickname: Some(nickname.as_bytes()),
            first_name: Some(first_name.as_bytes()),
            last_name: Some(last_name.as_bytes()),
            display_name: Some(display_name.as_bytes()),
            description: Some(description.as_bytes()),
            role: Some(role.as_bytes()),
            user_registered: Some(registered.as_bytes()),
            ..NewUser::default()
        },
    )
    .map_err(|e| model_error(cli, e))?;
    // WP-CLI loads wp-admin/includes, so user_register runs admin-filters.php's
    // WP_Internal_Pointers::dismiss_pointers_for_new_users.
    wprs_model::meta::add(
        &mut cli.ctx,
        wprs_model::meta::MetaType::User,
        id,
        b"dismissed_wp_pointers",
        Value::String(Vec::new()),
        false,
    )
    .map_err(|e| model_error(cli, e))?;
    if flag_set(assoc, "send-email") {
        crate::login::register::wp_new_user_notification(&mut cli.ctx, id, true)
            .map_err(|e| super::error(&format!("wprs: {e}")))?;
    }
    if flag_set(assoc, "porcelain") {
        cli.line(id.to_string().as_bytes());
    } else {
        cli.success(&format!("Created user {id}."));
        if generated {
            cli.line(format!("Password: {password}").as_bytes());
        }
    }
    Ok(())
}

/// Keys wp_insert_user() reads that `wp user update` does not port yet;
/// every other unknown key is ignored, as wp_insert_user() ignores it.
pub(super) const UNPORTED_UPDATE_KEYS: &[&str] = &[
    "syntax_highlighting",
    "comment_shortcuts",
    "admin_color",
    "use_ssl",
    "show_admin_bar_front",
    "user_activation_key",
    "spam",
    "meta_input",
];

/// Fetchers\Base::get_many with Fetchers\User's message.
fn get_many(cli: &mut Cli, args: &[String]) -> Result<Vec<i64>, Halt> {
    let mut ids = Vec::new();
    for arg in args {
        match fetch(cli, arg)? {
            Some(id) => ids.push(id),
            None => {
                let message = if std::env::var_os("WP_CLI_FORCE_USER_LOGIN")
                    .is_some_and(|v| !v.is_empty() && v != "0")
                {
                    format!("Invalid user login: '{arg}'")
                } else {
                    format!("Invalid user ID, email or login: '{arg}'")
                };
                cli.warning(&message);
            }
        }
    }
    Ok(ids)
}

/// User_Command::update: CommandWithDBObject::_update over
/// wp_update_user( $params ); the exit status is the last user's.
pub(super) fn update(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let mut assoc = assoc.clone();
    if assoc.get("user_login").is_some() {
        cli.warning("User logins can't be changed.");
        assoc.remove("user_login");
    }
    let role = flag(&assoc, "role");
    if let Some(role) = &role
        && truthy(role)
        && !role_exists(role, cli)?
    {
        cli.warning(&format!("Role doesn't exist: {role}"));
    }
    let ids = get_many(cli, args)?;
    let skip_email = flag_set(&assoc, "skip-email");
    if assoc.iter().next().is_none() {
        return Err(cli.error("Need some fields to update."));
    }
    for (key, _) in assoc.iter() {
        if UNPORTED_UPDATE_KEYS.contains(&key.as_str()) {
            return Err(unsupported(format!("wp user update --{key}")));
        }
    }
    let text = |key: &str| flag(&assoc, key);
    let fields = [
        "user_pass",
        "user_nicename",
        "user_url",
        "user_email",
        "display_name",
        "nickname",
        "first_name",
        "last_name",
        "description",
        "rich_editing",
        "user_registered",
        "locale",
    ]
    .map(text);
    let [
        password,
        nicename,
        url,
        email,
        display_name,
        nickname,
        first_name,
        last_name,
        description,
        rich_editing,
        registered,
        locale,
    ] = &fields;
    let password = password.as_deref().map(addslashes);
    let mut status = 0;
    for id in ids {
        let old = user_row(cli, id)?;
        let stored_pass = row_text(&old, "user_pass").to_vec();
        let stored_email = row_text(&old, "user_email").to_vec();
        let update = UserUpdate {
            password: password.as_deref(),
            nicename: nicename.as_deref().map(str::as_bytes),
            email: email.as_deref().map(str::as_bytes),
            display_name: display_name.as_deref().map(str::as_bytes),
            first_name: first_name.as_deref().map(str::as_bytes),
            last_name: last_name.as_deref().map(str::as_bytes),
            nickname: nickname.as_deref().map(str::as_bytes),
            description: description.as_deref().map(str::as_bytes),
            url: url.as_deref().map(str::as_bytes),
            locale: locale.as_deref().map(str::as_bytes),
            role: role.as_deref().map(str::as_bytes),
            user_registered: registered.as_deref().map(str::as_bytes),
            rich_editing: rich_editing.as_deref().map(str::as_bytes),
            ..UserUpdate::default()
        };
        match wprs_model::user::update_user(&mut cli.ctx, id as u64, &update) {
            Ok(()) => {
                if !skip_email {
                    send_notices(cli, &old, &update, &stored_pass, &stored_email)?;
                }
                cli.success(&format!("Updated user {id}."));
                status = 0;
            }
            Err(ModelError::Invalid(_, message)) => {
                cli.warning(message);
                status = 1;
            }
            Err(e) => return Err(model_error(cli, e)),
        }
    }
    if status == 0 {
        Ok(())
    } else {
        Err(Halt(status))
    }
}

/// wp_update_user()'s password and email change notices.
fn send_notices(
    cli: &mut Cli,
    old: &wprs_query::Row,
    update: &UserUpdate<'_>,
    stored_pass: &[u8],
    stored_email: &[u8],
) -> Result<(), Halt> {
    let password = update
        .password
        .is_some_and(|p| !p.is_empty() && p != b"0" && p != stored_pass);
    let email = update.email.filter(|e| *e != stored_email);
    if !password && email.is_none() {
        return Ok(());
    }
    let locale = wprs_options::get(&mut cli.ctx, "WPLANG", None)
        .map_err(|e| super::error(&format!("wprs: could not read WPLANG: {e}")))?;
    if locale.to_bool() && locale != Value::String(b"en_US".to_vec()) {
        return Err(unsupported("translated password and email notices"));
    }
    let id = super::post::row_int(old, "ID") as u64;
    let user_locale = crate::admin::page::user_meta(&mut cli.ctx, id, "locale")
        .map_err(|e| super::error(&format!("wprs: could not read the user locale: {e}")))?
        .unwrap_or(Value::Null);
    if user_locale.to_bool() && user_locale != Value::String(b"en_US".to_vec()) {
        return Err(unsupported("password and email notices in a user locale"));
    }
    let mail_error = |e: String| super::error(&format!("wprs: {e}"));
    if password {
        crate::admin::user_edit::send_password_change_email(&mut cli.ctx, old)
            .map_err(mail_error)?;
    }
    if let Some(email) = email {
        crate::admin::user_edit::send_email_change_email(&mut cli.ctx, old, email)
            .map_err(mail_error)?;
    }
    Ok(())
}

/// User_Command::delete, single site: CommandWithDBObject::_delete over
/// wp_delete_user( $id, $reassign ).
pub(super) fn delete(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    // `--network` only applies on multisite.
    let reassign = assoc.get("reassign").cloned();
    let reassign_set = reassign
        .as_ref()
        .is_some_and(|value| truthy(&arg_string(value)));
    let yes = flag_set(assoc, "yes");
    let reassign_id = reassign.as_ref().map(|value| match value {
        Arg::Bool(b) => i64::from(*b),
        Arg::Str(s) => Value::String(s.as_bytes().to_vec()).to_int(),
    });
    if !reassign_set {
        if !yes {
            super::confirm(
                "--reassign parameter not passed. All associated posts will be deleted. Proceed?",
            )?;
        }
    } else {
        // get_userdata( $reassign ): an ID through absint().
        let id = reassign_id.unwrap_or_default();
        let valid = id > 0 && {
            let prefix = cli.ctx.table_prefix();
            !wprs_query::QueryContext::query_rows(
                &mut cli.ctx,
                &format!("SELECT ID FROM {prefix}users WHERE ID = {id} LIMIT 1"),
            )
            .map_err(|e| super::error(&format!("wprs: could not read the user: {e}")))?
            .is_empty()
        };
        if !valid && !yes {
            super::confirm(
                "--reassign parameter is invalid. All associated posts will be deleted. Proceed?",
            )?;
        }
    }
    let ids = get_many(cli, args)?;
    let home = crate::login::home_url(&mut cli.ctx, "")
        .map_err(|e| super::error(&format!("wprs: {e}")))?;
    let home = String::from_utf8_lossy(&home).into_owned();
    let mut status = 0;
    for id in ids {
        let deleted =
            wprs_rest::wp_delete_user(&mut cli.ctx, id, reassign_id).map_err(|e| match e {
                wprs_rest::RestError::Unsupported(part) => unsupported(part),
                wprs_rest::RestError::Database => super::error("wprs: the user delete failed."),
            })?;
        if deleted {
            cli.success(&format!("Removed user {id} from {home}."));
            status = 0;
        } else {
            cli.warning(&format!("Failed deleting user {id}."));
            status = 1;
        }
    }
    if status == 0 {
        Ok(())
    } else {
        Err(Halt(status))
    }
}

/// User_Command::reset_password: wp_update_user() with
/// wp_generate_password( 24 ) for each user.
pub(super) fn reset_password(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let porcelain = flag_set(assoc, "porcelain");
    let skip_email = flag_set(assoc, "skip-email");
    let show_password = flag_set(assoc, "show-password");
    let ids = get_many(cli, args)?;
    for &id in &ids {
        let old = user_row(cli, id)?;
        let stored_pass = row_text(&old, "user_pass").to_vec();
        let stored_email = row_text(&old, "user_email").to_vec();
        let password = wprs_auth::pluggable::generate_password_special(24)
            .map_err(|_| super::error("wprs: could not generate a password."))?;
        // The generated characters carry no quote or backslash, so the
        // slashed and raw passwords agree.
        let slashed = addslashes(&password);
        let update = UserUpdate {
            password: Some(&slashed),
            ..UserUpdate::default()
        };
        wprs_model::user::update_user(&mut cli.ctx, id as u64, &update)
            .map_err(|e| model_error(cli, e))?;
        // add_filter( 'send_password_change_email', '__return_false' ).
        if !skip_email {
            send_notices(cli, &old, &update, &stored_pass, &stored_email)?;
        }
        if porcelain {
            cli.line(password.as_bytes());
        } else {
            let login = String::from_utf8_lossy(row_text(&old, "user_login")).into_owned();
            cli.log(format!("Reset password for {login}.").as_bytes());
            if show_password {
                cli.line(format!("Password: {password}").as_bytes());
            }
        }
    }
    if !porcelain {
        match ids.len() {
            0 => return Err(cli.error("No user found to reset password.")),
            1 => cli.success("Password reset for 1 user."),
            n => cli.success(&format!("Passwords reset for {n} users.")),
        }
    }
    Ok(())
}

/// User_Command::generate, single site (`$blog_id` is 1).
pub(super) fn generate(cli: &mut Cli, _args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let count = match assoc.get("count") {
        None => 100,
        Some(value) => {
            let text = arg_string(value);
            match text.trim().parse::<i64>() {
                Ok(n) if text.trim() == text => n,
                _ => return Err(unsupported(format!("wp user generate --count={text}"))),
            }
        }
    };
    let role = match assoc.get("role") {
        Some(value) => arg_string(value),
        None => {
            match wprs_options::get(&mut cli.ctx, "default_role", None)
                .map_err(|e| super::error(&format!("wprs: could not read default_role: {e}")))?
            {
                Value::String(s) => String::from_utf8_lossy(&s).into_owned(),
                _ => return Err(unsupported("wp user generate without a default_role")),
            }
        }
    };
    // validate_role( $role ).
    if truthy(&role) && !role_exists(&role, cli)? {
        return Err(cli.error(&format!("Role doesn't exist: {role}")));
    }
    // count_users()['total_users']: users with a capabilities row.
    crate::admin::require_unhooked(&mut cli.ctx, "pre_count_users").map_err(unsupported)?;
    let prefix = cli.ctx.table_prefix();
    let total = wprs_query::QueryContext::query_rows(
        &mut cli.ctx,
        &format!(
            "SELECT COUNT(*) AS n FROM {prefix}usermeta INNER JOIN {prefix}users ON user_id = ID WHERE meta_key = '{prefix}capabilities'"
        ),
    )
    .map_err(|e| super::error(&format!("wprs: could not count the users: {e}")))?
    .first()
    .map(|row| super::post::row_int(row, "n"))
    .unwrap_or_default();
    let limit = count + total;
    // Any other format than `progress` and `ids` prints nothing; the
    // progress bar is a no-op when output is piped.
    let format = match assoc.get("format") {
        None => "progress".to_owned(),
        Some(value) => arg_string(value),
    };
    if format == "progress" && std::io::IsTerminal::is_terminal(&std::io::stdout()) {
        return Err(unsupported("wp user generate's progress bar on a terminal"));
    }
    let mut ids = Vec::new();
    for index in total..limit {
        let login = format!("user_1_{index}");
        let name = format!("User {index}");
        let id = wprs_model::user::insert_new_user(
            &mut cli.ctx,
            &NewUser {
                login: login.as_bytes(),
                password: login.as_bytes(),
                email: b"",
                nickname: Some(name.as_bytes()),
                display_name: Some(name.as_bytes()),
                role: Some(role.as_bytes()),
                ..NewUser::default()
            },
        )
        .map_err(|e| model_error(cli, e))?;
        // user_register: WP_Internal_Pointers::dismiss_pointers_for_new_users.
        wprs_model::meta::add(
            &mut cli.ctx,
            wprs_model::meta::MetaType::User,
            id,
            b"dismissed_wp_pointers",
            Value::String(Vec::new()),
            false,
        )
        .map_err(|e| model_error(cli, e))?;
        ids.push(id.to_string());
    }
    if format == "ids" {
        use std::io::Write as _;
        let _ = std::io::stdout().lock().write_all(ids.join(" ").as_bytes());
    }
    Ok(())
}
