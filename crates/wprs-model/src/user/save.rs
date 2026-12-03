//! wp-includes/user.php::wp_insert_user for a `$userdata` array: the insert path
//! and the update path (an `ID` entry). Multisite spam handling, object
//! `$userdata`, translated first/last display names and non-ASCII slugs are
//! refused as `Unsupported`.
use crate::meta::{self, MetaType};
use crate::user::{
    UserContext, email_exists, pre_user_email, pre_user_name, pre_user_url, set_role,
    username_exists,
};
use crate::{Field, ModelError, take_deferred};
use wprs_hooks::{apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn text(value: &[u8]) -> Value {
    Value::String(value.to_vec())
}

fn user_object(id: u64) -> Value {
    let mut properties = PhpArray::new();
    properties.insert(key("ID"), Value::Int(id as i64));
    Value::Object {
        class: "WP_User".into(),
        properties,
    }
}

/// PHP `empty()` on any value.
fn php_empty(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => true,
        Value::Int(0) => true,
        Value::String(s) => s.is_empty() || s == b"0",
        Value::Array(list) => list.is_empty(),
        other => !other.to_bool(),
    }
}

/// `$userdata[$name] ?? null`, empty() style: absent counts as empty.
fn entry<'a>(userdata: &'a PhpArray, name: &str) -> Option<&'a Value> {
    userdata
        .get(&key(name))
        .filter(|v| !matches!(v, Value::Null))
}

fn is_empty(userdata: &PhpArray, name: &str) -> bool {
    entry(userdata, name).is_none_or(php_empty)
}

/// A scalar userdata value as the bytes PHP would use.
fn scalar(value: &Value) -> Result<Vec<u8>, ModelError> {
    match value {
        Value::Array(_) | Value::Object { .. } => {
            Err(ModelError::Unsupported("array-valued user field"))
        }
        other => Ok(other.to_string_bytes()),
    }
}

fn string_of(value: Value, hook: &'static str) -> Result<Vec<u8>, ModelError> {
    match value {
        Value::String(value) => Ok(value),
        Value::Null | Value::Bool(false) => Ok(Vec::new()),
        _ => Err(ModelError::Unsupported(hook)),
    }
}

fn chars(value: &[u8]) -> Result<usize, ModelError> {
    std::str::from_utf8(value)
        .map(|s| s.chars().count())
        .map_err(|_| ModelError::Unsupported("mb_strlen of invalid UTF-8"))
}

fn mb_substr_prefix(value: &[u8], length: usize) -> Result<Vec<u8>, ModelError> {
    let text = std::str::from_utf8(value)
        .map_err(|_| ModelError::Unsupported("mb_substr of invalid UTF-8"))?;
    Ok(text.chars().take(length).collect::<String>().into_bytes())
}

fn trim(bytes: &[u8]) -> Vec<u8> {
    wprs_php::functions::trim_default(bytes).to_vec()
}

fn first_cell(
    ctx: &mut impl UserContext,
    column: &str,
    id: u64,
) -> Result<Option<Vec<u8>>, ModelError> {
    Ok(ctx
        .select_column("users", column, &[("ID", Field::Int(id as i64))], "ID")?
        .into_iter()
        .next())
}

fn unique_nicename<C: UserContext>(
    ctx: &mut C,
    nicename: Vec<u8>,
    login: &[u8],
) -> Result<Vec<u8>, ModelError> {
    let taken = |ctx: &mut C, candidate: &[u8]| -> Result<bool, ModelError> {
        Ok(ctx
            .select_column(
                "users",
                "user_login",
                &[("user_nicename", Field::text(candidate))],
                "ID",
            )?
            .iter()
            .any(|other| other.as_slice() != login))
    };
    if !taken(ctx, &nicename)? {
        return Ok(nicename);
    }
    let mut suffix = 2usize;
    loop {
        let suffix_text = suffix.to_string();
        let base = 49 - suffix_text.len();
        let mut candidate = mb_substr_prefix(&nicename, base)?;
        candidate.push(b'-');
        candidate.extend_from_slice(suffix_text.as_bytes());
        if !taken(ctx, &candidate)? {
            return Ok(candidate);
        }
        suffix += 1;
    }
}

/// `wp_get_user_contact_methods( $user )`.
fn contact_methods<C: UserContext>(ctx: &mut C, user: &Value) -> Result<Vec<Vec<u8>>, ModelError> {
    let mut methods = PhpArray::new();
    let initial = wprs_options::get(ctx, "initial_db_version", None)?.to_int();
    if initial < 23588 {
        for name in ["aim", "yim", "jabber"] {
            methods.insert(key(name), text(name.as_bytes()));
        }
    }
    let filtered = apply_filters(
        ctx,
        "user_contactmethods",
        Value::Array(methods),
        std::slice::from_ref(user),
    );
    let Value::Array(list) = filtered else {
        return Ok(Vec::new());
    };
    Ok(list
        .iter()
        .map(|(k, _)| match k {
            Key::Int(i) => i.to_string().into_bytes(),
            Key::String(s) => s.clone(),
        })
        .collect())
}

/// `wp_insert_user( $userdata )`: the new or updated user's ID, or the
/// WP_Error as `ModelError::Invalid( code, message )`.
pub fn wp_insert_user<C: UserContext>(ctx: &mut C, userdata: &PhpArray) -> Result<u64, ModelError> {
    let update;
    let mut user_id = 0u64;
    let mut old_email = Vec::new();
    let user_pass;
    if is_empty(userdata, "ID") {
        update = false;
        if is_empty(userdata, "user_pass") {
            return Err(ModelError::Unsupported(
                "creating a user without a password (reset-flow warning)",
            ));
        }
        let password = scalar(entry(userdata, "user_pass").expect("checked"))?;
        user_pass =
            wprs_auth::pluggable::hash_password(&password).map_err(|_| ModelError::Password)?;
    } else {
        update = true;
        user_id = entry(userdata, "ID").map_or(0, Value::to_int).max(0) as u64;
        let (Some(email), Some(stored_pass)) = (
            first_cell(ctx, "user_email", user_id)?,
            first_cell(ctx, "user_pass", user_id)?,
        ) else {
            return Err(ModelError::Invalid("invalid_user_id", "Invalid user ID."));
        };
        // $old_user_data->user_email = wp_slash( ... ).
        old_email = wprs_formatting::comment::addslashes(&email);
        user_pass = if is_empty(userdata, "user_pass") {
            stored_pass
        } else {
            scalar(entry(userdata, "user_pass").expect("checked"))?
        };
    }
    let login_input = match entry(userdata, "user_login") {
        Some(value) => scalar(value)?,
        None => Vec::new(),
    };
    let sanitized = wprs_formatting::slug::sanitize_user::<_, std::convert::Infallible>(
        ctx,
        &login_input,
        true,
    )?;
    let user_login = trim(&string_of(
        apply_filters(ctx, "pre_user_login", text(&sanitized), &[]),
        "non-string pre_user_login",
    )?);
    if user_login.is_empty() || user_login == b"0" {
        return Err(ModelError::Invalid(
            "empty_user_login",
            "Cannot create a user with an empty login name.",
        ));
    }
    if chars(&user_login)? > 60 {
        return Err(ModelError::Invalid(
            "user_login_too_long",
            "Username may not be longer than 60 characters.",
        ));
    }
    if !update && username_exists(ctx, &user_login)?.is_some() {
        return Err(ModelError::Invalid(
            "existing_user_login",
            "Sorry, that username already exists!",
        ));
    }
    let illegal = apply_filters(
        ctx,
        "illegal_user_logins",
        Value::Array(PhpArray::new()),
        &[],
    );
    let lower = user_login.to_ascii_lowercase();
    let illegal = match illegal {
        Value::Array(list) => list.iter().any(
            |(_, name)| matches!(name, Value::String(name) if name.to_ascii_lowercase() == lower),
        ),
        Value::String(name) => name.to_ascii_lowercase() == lower,
        _ => false,
    };
    if illegal {
        return Err(ModelError::Invalid(
            "invalid_username",
            "Sorry, that username is not allowed.",
        ));
    }
    let base = if is_empty(userdata, "user_nicename") {
        mb_substr_prefix(&user_login, 50)?
    } else {
        let given = scalar(entry(userdata, "user_nicename").expect("checked"))?;
        wprs_formatting::slug::sanitize_user::<_, std::convert::Infallible>(ctx, &given, true)?
    };
    let nicename =
        wprs_formatting::slug::sanitize_title::<_, std::convert::Infallible>(ctx, &base, b"")?;
    let nicename = string_of(
        apply_filters(ctx, "pre_user_nicename", text(&nicename), &[]),
        "non-string pre_user_nicename",
    )?;
    if nicename.is_empty() || nicename == b"0" {
        return Err(ModelError::Invalid(
            "empty_user_nicename",
            "Cannot create a user with an empty nicename.",
        ));
    }
    if chars(&nicename)? > 50 {
        return Err(ModelError::Invalid(
            "user_nicename_too_long",
            "Nicename may not be longer than 50 characters.",
        ));
    }
    let nicename = unique_nicename(ctx, nicename, &user_login)?;

    let raw_email = if is_empty(userdata, "user_email") {
        Vec::new()
    } else {
        scalar(entry(userdata, "user_email").expect("checked"))?
    };
    let user_email = pre_user_email(ctx, &raw_email)?;
    if (!update || !user_email.eq_ignore_ascii_case(&old_email))
        && email_exists(ctx, &user_email)?.is_some()
    {
        return Err(ModelError::Invalid(
            "existing_user_email",
            "Sorry, that email address is already used!",
        ));
    }
    let raw_url = if is_empty(userdata, "user_url") {
        Vec::new()
    } else {
        scalar(entry(userdata, "user_url").expect("checked"))?
    };
    let user_url = pre_user_url(ctx, &raw_url)?;
    if chars(&user_url)? > 100 {
        return Err(ModelError::Invalid(
            "user_url_too_long",
            "User URL may not be longer than 100 characters.",
        ));
    }
    let user_registered = if is_empty(userdata, "user_registered") {
        wprs_php::date::gmdate_mysql(ctx.unix_time()?).into_bytes()
    } else {
        scalar(entry(userdata, "user_registered").expect("checked"))?
    };
    let user_activation_key = if is_empty(userdata, "user_activation_key") {
        Vec::new()
    } else {
        scalar(entry(userdata, "user_activation_key").expect("checked"))?
    };
    if !is_empty(userdata, "spam") {
        return Err(ModelError::Invalid(
            "no_spam",
            "Sorry, marking a user as spam is only supported on Multisite.",
        ));
    }

    let mut meta = PhpArray::new();
    let nickname = if is_empty(userdata, "nickname") {
        user_login.clone()
    } else {
        scalar(entry(userdata, "nickname").expect("checked"))?
    };
    let nickname = pre_user_name(ctx, "pre_user_nickname", &nickname)?;
    let first_name = if is_empty(userdata, "first_name") {
        Vec::new()
    } else {
        scalar(entry(userdata, "first_name").expect("checked"))?
    };
    let first_name = pre_user_name(ctx, "pre_user_first_name", &first_name)?;
    let last_name = if is_empty(userdata, "last_name") {
        Vec::new()
    } else {
        scalar(entry(userdata, "last_name").expect("checked"))?
    };
    let last_name = pre_user_name(ctx, "pre_user_last_name", &last_name)?;
    meta.insert(key("nickname"), text(&nickname));
    meta.insert(key("first_name"), text(&first_name));
    meta.insert(key("last_name"), text(&last_name));
    let falsy = |value: &[u8]| value.is_empty() || value == b"0";
    let display_name = if is_empty(userdata, "display_name") {
        if update {
            user_login.clone()
        } else if !falsy(&first_name) && !falsy(&last_name) {
            let locale = wprs_options::get(ctx, "WPLANG", None)?;
            if locale.to_bool() && locale != text(b"en_US") {
                return Err(ModelError::Unsupported(
                    "translated first/last display names",
                ));
            }
            [first_name.as_slice(), b" ", &last_name].concat()
        } else if !falsy(&first_name) {
            first_name.clone()
        } else if !falsy(&last_name) {
            last_name.clone()
        } else {
            user_login.clone()
        }
    } else {
        scalar(entry(userdata, "display_name").expect("checked"))?
    };
    let display_name = pre_user_name(ctx, "pre_user_display_name", &display_name)?;
    let description = if is_empty(userdata, "description") {
        Vec::new()
    } else {
        scalar(entry(userdata, "description").expect("checked"))?
    };
    let description =
        wprs_formatting::kses::kses_context(ctx, &description, &text(b"pre_user_description"))?;
    let description = string_of(
        apply_filters(ctx, "pre_user_description", text(&description), &[]),
        "non-string pre_user_description",
    )?;
    meta.insert(key("description"), text(&description));
    let flag = |name: &str, default: &str| -> Result<Value, ModelError> {
        Ok(if is_empty(userdata, name) {
            text(default.as_bytes())
        } else {
            entry(userdata, name).cloned().unwrap_or(Value::Null)
        })
    };
    meta.insert(key("rich_editing"), flag("rich_editing", "true")?);
    meta.insert(
        key("syntax_highlighting"),
        flag("syntax_highlighting", "true")?,
    );
    meta.insert(
        key("infinite_scrolling"),
        flag("infinite_scrolling", "true")?,
    );
    let shortcuts = match entry(userdata, "comment_shortcuts") {
        Some(value) if !php_empty(value) && value != &text(b"false") => "true",
        _ => "false",
    };
    meta.insert(key("comment_shortcuts"), text(shortcuts.as_bytes()));
    let admin_color = if is_empty(userdata, "admin_color") {
        b"modern".to_vec()
    } else {
        scalar(entry(userdata, "admin_color").expect("checked"))?
    };
    // preg_replace( '|[^a-z0-9 _.\-@]|i', '', ... ).
    let admin_color: Vec<u8> = admin_color
        .into_iter()
        .filter(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b'_' | b'.' | b'-' | b'@'))
        .collect();
    meta.insert(key("admin_color"), text(&admin_color));
    meta.insert(
        key("use_ssl"),
        text(if is_empty(userdata, "use_ssl") {
            b"0"
        } else {
            b"1"
        }),
    );
    meta.insert(
        key("show_admin_bar_front"),
        flag("show_admin_bar_front", "true")?,
    );
    meta.insert(
        key("locale"),
        entry(userdata, "locale")
            .cloned()
            .unwrap_or_else(|| text(b"")),
    );

    // $data = wp_unslash( compact( ... ) ); user_login only on insert.
    let unslash = |value: &[u8]| wprs_formatting::comment::stripslashes(value);
    let mut data = PhpArray::new();
    for (name, value) in [
        ("user_pass", user_pass.clone()),
        ("user_nicename", unslash(&nicename)),
        ("user_email", unslash(&user_email)),
        ("user_url", unslash(&user_url)),
        ("user_registered", unslash(&user_registered)),
        ("user_activation_key", unslash(&user_activation_key)),
        ("display_name", unslash(&display_name)),
    ] {
        data.insert(key(name), text(&value));
    }
    if !update {
        data.insert(key("user_login"), text(&unslash(&user_login)));
    }
    let data = match apply_filters(
        ctx,
        "wp_pre_insert_user_data",
        Value::Array(data),
        &[
            Value::Bool(update),
            if update {
                Value::Int(user_id as i64)
            } else {
                Value::Null
            },
            Value::Array(userdata.clone()),
        ],
    ) {
        Value::Array(data) if !data.is_empty() => data,
        _ => {
            return Err(ModelError::Invalid(
                "empty_data",
                "Not enough data to create this user.",
            ));
        }
    };
    let mut fields: Vec<(&'static str, Field)> = Vec::new();
    // A column that does not exist makes $wpdb->insert()/update() fail: the
    // write is skipped and wp_insert_user() carries on with ID 0 (insert).
    let mut write_fails = false;
    for (name, value) in data.iter() {
        let column = match name {
            Key::String(name) => std::str::from_utf8(name).ok(),
            Key::Int(_) => None,
        }
        .and_then(|name| crate::user::USER_COLUMNS.iter().find(|c| **c == name));
        let Some(column) = column else {
            write_fails = true;
            continue;
        };
        let value = match value {
            Value::String(value) => Field::Text(value.clone()),
            Value::Int(value) => Field::Int(*value),
            _ => return Err(ModelError::Unsupported("non-scalar user column value")),
        };
        fields.push((*column, value));
    }
    if update {
        let stored_email = first_cell(ctx, "user_email", user_id)?.unwrap_or_default();
        let stored_pass = first_cell(ctx, "user_pass", user_id)?.unwrap_or_default();
        // `$user_email !== $old_user_data->user_email` (slashed) or a new hash.
        if user_email != wprs_formatting::comment::addslashes(&stored_email)
            || user_pass != stored_pass
        {
            fields.retain(|(n, _)| *n != "user_activation_key");
            fields.push(("user_activation_key", Field::text(b"")));
        }
        if !write_fails {
            ctx.update_rows("users", &fields, &[("ID", Field::Int(user_id as i64))])?;
        }
    } else if !write_fails {
        user_id = ctx.insert_row("users", &fields)?;
    }
    let user = user_object(user_id);
    if !update {
        let plain = scalar(entry(userdata, "user_pass").expect("checked"))?;
        do_action(
            ctx,
            "wp_set_password",
            &[text(&plain), Value::Int(user_id as i64), user.clone()],
        );
    }
    let args = [
        user.clone(),
        Value::Bool(update),
        Value::Array(userdata.clone()),
    ];
    let meta = match apply_filters(ctx, "insert_user_meta", Value::Array(meta), &args) {
        Value::Array(meta) => meta,
        _ => return Err(ModelError::Unsupported("non-array insert_user_meta result")),
    };
    let mut custom = PhpArray::new();
    if let Some(Value::Array(list)) = entry(userdata, "meta_input")
        && !list.is_empty()
    {
        custom = list.clone();
    }
    let custom = match apply_filters(ctx, "insert_custom_user_meta", Value::Array(custom), &args) {
        Value::Array(custom) => custom,
        _ => return Err(ModelError::Unsupported("non-array insert_custom_user_meta")),
    };
    // array_merge( $meta, $custom_meta ): string keys override in place.
    let mut merged = meta.clone();
    for (name, value) in custom.iter() {
        match name {
            Key::String(_) => merged.insert(name.clone(), value.clone()),
            Key::Int(_) => return Err(ModelError::Unsupported("numeric user meta keys")),
        }
    }
    for (name, value) in merged.iter() {
        let Key::String(name) = name else {
            return Err(ModelError::Unsupported("numeric user meta keys"));
        };
        if update {
            meta::update(ctx, MetaType::User, user_id, name, value.clone())?;
        } else {
            meta::add(ctx, MetaType::User, user_id, name, value.clone(), false)?;
        }
    }
    for method in contact_methods(ctx, &user)? {
        let name = String::from_utf8_lossy(&method).into_owned();
        if let Some(value) = entry(userdata, &name) {
            meta::update(ctx, MetaType::User, user_id, &method, value.clone())?;
        }
    }
    if let Some(role) = entry(userdata, "role") {
        let role = match role {
            Value::Bool(false) => Vec::new(),
            other => scalar(other)?,
        };
        set_role(ctx, user_id, &role)?;
    } else if !update {
        let role = match wprs_options::get(ctx, "default_role", None)? {
            Value::String(role) => role,
            _ => return Err(ModelError::Unsupported("non-string default_role")),
        };
        set_role(ctx, user_id, &role)?;
    }
    if update {
        do_action(
            ctx,
            "profile_update",
            &[
                Value::Int(user_id as i64),
                user_object(user_id),
                Value::Array(userdata.clone()),
            ],
        );
        // `$userdata['spam'] !== $old_user_data->spam` is true for any set
        // value on a single site (the property does not exist).
        if let Some(spam) = entry(userdata, "spam") {
            if matches!(spam, Value::String(s) if s == b"1") {
                do_action(ctx, "make_spam_user", &[Value::Int(user_id as i64)]);
            } else {
                do_action(ctx, "make_ham_user", &[Value::Int(user_id as i64)]);
            }
        }
    } else {
        do_action(
            ctx,
            "user_register",
            &[Value::Int(user_id as i64), Value::Array(userdata.clone())],
        );
    }
    take_deferred(ctx)?;
    Ok(user_id)
}
