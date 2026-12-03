//! wp-includes/user.php::wp_create_user / wp_insert_user (new-user path) and
//! class-wp-user.php::set_role. Updating existing users, contact methods,
//! `meta_input`, multisite spam and the user object cache are not ported.
use crate::meta::{self, MetaType};
use crate::{Field, ModelError, defer, take_deferred};
use wprs_auth::roles::RoleContext;
use wprs_formatting::kses::KsesContext;
use wprs_hooks::{apply_filters, do_action};
use wprs_options::{OptionsWriteContext, transients::TransientContext};
use wprs_php::{Key, PhpArray, Value, decode_stored};

pub trait UserContext:
    meta::MetaContext + RoleContext + OptionsWriteContext + TransientContext + KsesContext
{
    /// wpdb::get_blog_prefix() for the current (only) site.
    fn blog_prefix(&self) -> String;
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}
fn text(value: &[u8]) -> Value {
    Value::String(value.to_vec())
}
fn string(value: Value, hook: &'static str) -> Result<Vec<u8>, ModelError> {
    match value {
        Value::String(value) => Ok(value),
        Value::Null | Value::Bool(false) => Ok(Vec::new()),
        _ => Err(ModelError::Unsupported(hook)),
    }
}
fn user_object(id: u64) -> Value {
    let mut properties = PhpArray::new();
    properties.insert(key("ID"), Value::Int(id as i64));
    Value::Object {
        class: "WP_User".into(),
        properties,
    }
}
fn trim(bytes: &[u8]) -> &[u8] {
    let strip = |c: &u8| matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0b);
    let start = bytes.iter().position(|c| !strip(c)).unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|c| !strip(c))
        .map_or(start, |i| i + 1);
    &bytes[start..end]
}
fn first_id(rows: Vec<Vec<u8>>) -> Option<u64> {
    rows.first()
        .and_then(|id| std::str::from_utf8(id).ok()?.parse().ok())
}

/// user.php::username_exists, uncached.
pub fn username_exists<C: UserContext>(
    ctx: &mut C,
    login: &[u8],
) -> Result<Option<u64>, ModelError> {
    let rows = ctx.select_column("users", "ID", &[("user_login", Field::text(login))], "ID")?;
    let found = first_id(rows);
    let value = found.map_or(Value::Bool(false), |id| Value::Int(id as i64));
    Ok(
        match apply_filters(ctx, "username_exists", value, &[text(login)]) {
            Value::Int(id) if id > 0 => Some(id as u64),
            _ => None,
        },
    )
}

/// user.php::email_exists, uncached.
pub fn email_exists<C: UserContext>(ctx: &mut C, email: &[u8]) -> Result<Option<u64>, ModelError> {
    // WP_User::get_data_by() returns false for an empty value.
    let found = if email.is_empty() {
        None
    } else {
        let rows = ctx.select_column("users", "ID", &[("user_email", Field::text(email))], "ID")?;
        first_id(rows)
    };
    let value = found.map_or(Value::Bool(false), |id| Value::Int(id as i64));
    Ok(
        match apply_filters(ctx, "email_exists", value, &[text(email)]) {
            Value::Int(id) if id > 0 => Some(id as u64),
            _ => None,
        },
    )
}

/// The default `pre_user_email` callbacks (trim, sanitize_email,
/// wp_filter_kses) then registered filters. wp_slash/wp_unslash around them
/// cancel out for every value sanitize_email can return.
/// The pre_user_email default chain (trim, sanitize_email, wp_filter_kses).
pub fn pre_user_email<C: UserContext>(ctx: &mut C, email: &[u8]) -> Result<Vec<u8>, ModelError> {
    let email = string(
        wprs_formatting::email::sanitize_email(ctx, trim(email)),
        "non-string sanitize_email result",
    )?;
    let email = wprs_formatting::kses::data(ctx, &email)?;
    string(
        apply_filters(ctx, "pre_user_email", text(&email), &[]),
        "non-string pre_user_email",
    )
}

pub(crate) fn pre_user_name<C: UserContext>(
    ctx: &mut C,
    hook: &'static str,
    value: &[u8],
) -> Result<Vec<u8>, ModelError> {
    let value = string(
        wprs_formatting::text::sanitize_text_field(ctx, text(value))?,
        hook,
    )?;
    let value = wprs_formatting::kses::kses_context(ctx, &value, &text(hook.as_bytes()))?;
    let value = wprs_formatting::escaping::specialchars(
        ctx,
        &value,
        &Value::Int(0),
        &Value::Bool(false),
        false,
    )?;
    string(apply_filters(ctx, hook, text(&value), &[]), hook)
}

/// user.php::wp_create_user. Returns the new user ID.
pub fn create_user<C: UserContext>(
    ctx: &mut C,
    username: &[u8],
    password: &[u8],
    email: &[u8],
) -> Result<u64, ModelError> {
    insert_user(ctx, username, password, email)
}

/// user.php::wp_insert_user for a new user with login, password and email.
pub fn insert_user<C: UserContext>(
    ctx: &mut C,
    login: &[u8],
    password: &[u8],
    email: &[u8],
) -> Result<u64, ModelError> {
    insert_new_user(
        ctx,
        &NewUser {
            login,
            password,
            email,
            ..NewUser::default()
        },
    )
}

#[derive(Default)]
pub struct NewUser<'a> {
    pub login: &'a [u8],
    pub password: &'a [u8],
    pub email: &'a [u8],
    pub nicename: Option<&'a [u8]>,
    pub url: Option<&'a [u8]>,
    pub nickname: Option<&'a [u8]>,
    pub first_name: Option<&'a [u8]>,
    pub last_name: Option<&'a [u8]>,
    pub display_name: Option<&'a [u8]>,
    pub description: Option<&'a [u8]>,
    pub locale: Option<&'a [u8]>,
    pub skip_default_role: bool,
    /// `role`: set instead of `default_role` (empty drops every role).
    pub role: Option<&'a [u8]>,
    /// `user_registered`; empty or `None` is the current GMT time.
    pub user_registered: Option<&'a [u8]>,
    /// Create the user with an empty `user_pass` hash (SPEC §6.19 WXR import:
    /// imported users get no password and must use the reset flow).
    pub no_password: bool,
    /// Equivalent to `WP_IMPORTING`: skip the `email_exists` uniqueness check
    /// (wp-includes/user.php::wp_insert_user).
    pub importing: bool,
}

pub fn insert_new_user<C: UserContext>(
    ctx: &mut C,
    input: &NewUser<'_>,
) -> Result<u64, ModelError> {
    let (login, password, email) = (input.login, input.password, input.email);
    let user_pass = if input.no_password {
        Vec::new()
    } else {
        if password.is_empty() {
            return Err(ModelError::Unsupported(
                "creating a user without a password (reset-flow warning)",
            ));
        }
        wprs_auth::pluggable::hash_password(password).map_err(|_| ModelError::Password)?
    };
    let sanitized =
        wprs_formatting::slug::sanitize_user::<_, std::convert::Infallible>(ctx, login, true)?;
    let user_login = string(
        apply_filters(ctx, "pre_user_login", text(&sanitized), &[]),
        "non-string pre_user_login",
    )?;
    let user_login = trim(&user_login).to_vec();
    if empty(&user_login) {
        return Err(ModelError::Invalid(
            "empty_user_login",
            "Cannot create a user with an empty login name.",
        ));
    }
    if !user_login.is_ascii() {
        return Err(ModelError::Unsupported("multibyte login lengths"));
    }
    if user_login.len() > 60 {
        return Err(ModelError::Invalid(
            "user_login_too_long",
            "Username may not be longer than 60 characters.",
        ));
    }
    if username_exists(ctx, &user_login)?.is_some() {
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

    let base = match nonempty(input.nicename) {
        Some(value) => {
            wprs_formatting::slug::sanitize_user::<_, std::convert::Infallible>(ctx, value, true)?
        }
        None => user_login[..user_login.len().min(50)].to_vec(),
    };
    let nicename =
        wprs_formatting::slug::sanitize_title::<_, std::convert::Infallible>(ctx, &base, b"")?;
    let nicename = string(
        apply_filters(ctx, "pre_user_nicename", text(&nicename), &[]),
        "non-string pre_user_nicename",
    )?;
    if empty(&nicename) {
        return Err(ModelError::Invalid(
            "empty_user_nicename",
            "Cannot create a user with an empty nicename.",
        ));
    }
    if !nicename.is_ascii() {
        return Err(ModelError::Unsupported("multibyte nicename lengths"));
    }
    if nicename.len() > 50 {
        return Err(ModelError::Invalid(
            "user_nicename_too_long",
            "Nicename may not be longer than 50 characters.",
        ));
    }
    let nicename = unique_nicename(ctx, nicename, &user_login)?;

    let user_email = pre_user_email(ctx, email)?;
    if !input.importing && email_exists(ctx, &user_email)?.is_some() {
        return Err(ModelError::Invalid(
            "existing_user_email",
            "Sorry, that email address is already used!",
        ));
    }
    let user_url = pre_user_url(ctx, nonempty(input.url).unwrap_or_default())?;
    if String::from_utf8_lossy(&user_url).chars().count() > 100 {
        return Err(ModelError::Invalid(
            "user_url_too_long",
            "User URL may not be longer than 100 characters.",
        ));
    }
    let user_registered = match nonempty(input.user_registered) {
        Some(value) => value.to_vec(),
        None => wprs_php::date::gmdate_mysql(ctx.unix_time()?).into_bytes(),
    };

    let mut meta = PhpArray::new();
    let nickname = pre_user_name(
        ctx,
        "pre_user_nickname",
        nonempty(input.nickname).unwrap_or(&user_login),
    )?;
    meta.insert(key("nickname"), text(&nickname));
    let first_name = pre_user_name(
        ctx,
        "pre_user_first_name",
        nonempty(input.first_name).unwrap_or_default(),
    )?;
    meta.insert(key("first_name"), text(&first_name));
    let last_name = pre_user_name(
        ctx,
        "pre_user_last_name",
        nonempty(input.last_name).unwrap_or_default(),
    )?;
    meta.insert(key("last_name"), text(&last_name));
    let display_name = match (
        nonempty(input.display_name),
        empty(&first_name),
        empty(&last_name),
    ) {
        (Some(name), _, _) => name.to_vec(),
        (_, false, false) => {
            let locale = wprs_options::get(ctx, "WPLANG", None)?;
            if locale.to_bool() && locale != text(b"en_US") {
                return Err(ModelError::Unsupported(
                    "translated first/last display names",
                ));
            }
            [first_name.as_slice(), b" ", &last_name].concat()
        }
        (_, false, true) => first_name,
        (_, true, false) => last_name,
        (_, true, true) => user_login.clone(),
    };
    let display_name = pre_user_name(ctx, "pre_user_display_name", &display_name)?;
    let description = wprs_formatting::kses::kses_context(
        ctx,
        nonempty(input.description).unwrap_or_default(),
        &text(b"pre_user_description"),
    )?;
    let description = string(
        apply_filters(ctx, "pre_user_description", text(&description), &[]),
        "non-string pre_user_description",
    )?;
    meta.insert(key("description"), text(&description));
    for (name, value) in [
        ("rich_editing", "true"),
        ("syntax_highlighting", "true"),
        ("infinite_scrolling", "true"),
        ("comment_shortcuts", "false"),
        ("admin_color", "modern"),
        ("use_ssl", "0"),
        ("show_admin_bar_front", "true"),
    ] {
        meta.insert(key(name), text(value.as_bytes()));
    }
    meta.insert(key("locale"), text(input.locale.unwrap_or_default()));

    let mut userdata = PhpArray::new();
    userdata.insert(key("user_login"), text(login));
    userdata.insert(key("user_email"), text(email));
    userdata.insert(key("user_pass"), text(password));
    for (name, value) in [
        ("user_nicename", input.nicename),
        ("user_url", input.url),
        ("nickname", input.nickname),
        ("first_name", input.first_name),
        ("last_name", input.last_name),
        ("display_name", input.display_name),
        ("description", input.description),
        ("locale", input.locale),
    ] {
        if let Some(value) = value {
            userdata.insert(key(name), text(value));
        }
    }
    if let Some(role) = input.role {
        userdata.insert(key("role"), text(role));
    } else if input.skip_default_role {
        userdata.insert(key("role"), Value::Bool(false));
    }
    if let Some(value) = input.user_registered {
        userdata.insert(key("user_registered"), text(value));
    }
    let mut data = PhpArray::new();
    for (name, value) in [
        ("user_pass", user_pass.as_slice()),
        ("user_nicename", &nicename),
        ("user_email", &user_email),
        ("user_url", &user_url),
        ("user_registered", user_registered.as_slice()),
        ("user_activation_key", b""),
        ("display_name", &display_name),
        ("user_login", &user_login),
    ] {
        data.insert(key(name), text(value));
    }
    let data = match apply_filters(
        ctx,
        "wp_pre_insert_user_data",
        Value::Array(data),
        &[
            Value::Bool(false),
            Value::Null,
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
    let mut fields = Vec::new();
    for (name, value) in data.iter() {
        let column = match name {
            Key::String(name) => std::str::from_utf8(name).ok(),
            Key::Int(_) => None,
        }
        .filter(|name| USER_COLUMNS.contains(name))
        .ok_or(ModelError::Unsupported(
            "unknown wp_pre_insert_user_data column",
        ))?;
        let value = match value {
            Value::String(value) => Field::Text(value.clone()),
            Value::Int(value) => Field::Int(*value),
            _ => return Err(ModelError::Unsupported("non-scalar user column value")),
        };
        fields.push((column, value));
    }
    let user_id = ctx.insert_row("users", &fields)?;
    let user = user_object(user_id);
    do_action(
        ctx,
        "wp_set_password",
        &[text(password), Value::Int(user_id as i64), user.clone()],
    );
    let args = [
        user.clone(),
        Value::Bool(false),
        Value::Array(userdata.clone()),
    ];
    let meta = match apply_filters(ctx, "insert_user_meta", Value::Array(meta), &args) {
        Value::Array(meta) => meta,
        _ => return Err(ModelError::Unsupported("non-array insert_user_meta result")),
    };
    match apply_filters(
        ctx,
        "insert_custom_user_meta",
        Value::Array(PhpArray::new()),
        &args,
    ) {
        Value::Array(custom) if custom.is_empty() => {}
        _ => return Err(ModelError::Unsupported("custom user meta input")),
    }
    for (name, value) in meta.iter() {
        let Key::String(name) = name else {
            return Err(ModelError::Unsupported("numeric user meta keys"));
        };
        meta::add(ctx, MetaType::User, user_id, name, value.clone(), false)?;
    }
    let role = if let Some(role) = input.role {
        role.to_vec()
    } else if input.skip_default_role {
        Vec::new()
    } else {
        match wprs_options::get(ctx, "default_role", None)? {
            Value::String(role) => role,
            _ => return Err(ModelError::Unsupported("non-string default_role")),
        }
    };
    set_role(ctx, user_id, &role)?;
    do_action(
        ctx,
        "user_register",
        &[Value::Int(user_id as i64), Value::Array(userdata)],
    );
    take_deferred(ctx)?;
    Ok(user_id)
}

pub(crate) const USER_COLUMNS: &[&str] = &[
    "user_login",
    "user_pass",
    "user_nicename",
    "user_email",
    "user_url",
    "user_registered",
    "user_activation_key",
    "user_status",
    "display_name",
];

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
        let mut candidate = nicename[..nicename.len().min(base)].to_vec();
        candidate.push(b'-');
        candidate.extend_from_slice(suffix_text.as_bytes());
        if !taken(ctx, &candidate)? {
            return Ok(candidate);
        }
        suffix += 1;
    }
}

fn capabilities_key<C: UserContext>(ctx: &C) -> Vec<u8> {
    format!("{}capabilities", ctx.blog_prefix()).into_bytes()
}

fn user_roles<C: UserContext>(
    ctx: &mut C,
    user_id: u64,
    cap_key: &[u8],
) -> Result<(PhpArray, Vec<Vec<u8>>), ModelError> {
    let stored = ctx.select_column(
        "usermeta",
        "meta_value",
        &[
            ("user_id", Field::Int(user_id as i64)),
            ("meta_key", Field::text(cap_key)),
        ],
        "umeta_id",
    )?;
    let caps = match stored.first().map(|v| decode_stored(v)) {
        Some(Value::Array(caps)) => caps,
        _ => PhpArray::new(),
    };
    // WP_User::get_role_caps: roles are the caps entries naming a role.
    let mut roles = Vec::new();
    for (name, _) in caps.iter() {
        if let Key::String(name) = name
            && wprs_auth::roles::capabilities(ctx, name)?.is_some()
        {
            roles.push(name.clone());
        }
    }
    Ok((caps, roles))
}

pub fn add_role<C: UserContext>(ctx: &mut C, user_id: u64, role: &[u8]) -> Result<(), ModelError> {
    let cap_key = capabilities_key(ctx);
    let (mut caps, mut roles) = user_roles(ctx, user_id, &cap_key)?;
    if role.is_empty() || roles.iter().any(|existing| existing == role) {
        return Ok(());
    }
    caps.insert(Key::from_bytes(role.to_vec()), Value::Bool(true));
    roles.push(role.to_vec());
    save_user_roles(ctx, user_id, &cap_key, caps, &roles)?;
    do_action(
        ctx,
        "add_user_role",
        &[Value::Int(user_id as i64), text(role)],
    );
    take_deferred(ctx)
}

/// class-wp-user.php::WP_User::set_role, with caps read from the database.
pub fn set_role<C: UserContext>(ctx: &mut C, user_id: u64, role: &[u8]) -> Result<(), ModelError> {
    let cap_key = capabilities_key(ctx);
    let (mut caps, roles) = user_roles(ctx, user_id, &cap_key)?;
    if roles.len() == 1 && roles[0] == role {
        return Ok(());
    }
    for old in &roles {
        caps.remove(&Key::from_bytes(old.clone()));
    }
    let new_roles: Vec<Vec<u8>> = if role.is_empty() {
        Vec::new()
    } else {
        caps.insert(Key::from_bytes(role.to_vec()), Value::Bool(true));
        vec![role.to_vec()]
    };
    save_user_roles(ctx, user_id, &cap_key, caps, &new_roles)?;
    for old in &roles {
        if old.is_empty() || old == role {
            continue;
        }
        do_action(
            ctx,
            "remove_user_role",
            &[Value::Int(user_id as i64), text(old)],
        );
    }
    if !role.is_empty() && !roles.iter().any(|old| old == role) {
        do_action(
            ctx,
            "add_user_role",
            &[Value::Int(user_id as i64), text(role)],
        );
    }
    let old_roles = roles.iter().fold(PhpArray::new(), |mut list, old| {
        list.insert(Key::Int(list.iter().count() as i64), text(old));
        list
    });
    do_action(
        ctx,
        "set_user_role",
        &[
            Value::Int(user_id as i64),
            text(role),
            Value::Array(old_roles),
        ],
    );
    Ok(())
}

/// WP_User::$caps and WP_User::$roles as _init_caps loads them: the first
/// capabilities meta value (an empty array when it is not an array) and its
/// keys that name a role.
pub fn caps<C: UserContext>(
    ctx: &mut C,
    user_id: u64,
) -> Result<(PhpArray, Vec<Vec<u8>>), ModelError> {
    let cap_key = capabilities_key(ctx);
    user_roles(ctx, user_id, &cap_key)
}

/// class-wp-user.php::WP_User::get_role_caps: the roles' capabilities
/// array_merged in role order, then the user's own caps over them.
pub fn all_caps<C: UserContext>(
    ctx: &mut C,
    caps: &PhpArray,
    roles: &[Vec<u8>],
) -> Result<PhpArray, ModelError> {
    let mut all = PhpArray::new();
    for role in roles {
        if let Some(role_caps) = wprs_auth::roles::capabilities(ctx, role)? {
            array_merge_into(&mut all, &role_caps);
        }
    }
    array_merge_into(&mut all, caps);
    Ok(all)
}

/// array_merge( $into, $from ): string keys overwrite in place, integer
/// keys are renumbered after the existing ones.
fn array_merge_into(into: &mut PhpArray, from: &PhpArray) {
    let mut out = PhpArray::new();
    let mut next = 0i64;
    for (k, v) in into.iter().chain(from.iter()) {
        let k = match k {
            Key::Int(_) => {
                next += 1;
                Key::Int(next - 1)
            }
            Key::String(_) => k.clone(),
        };
        out.insert(k, v.clone());
    }
    *into = out;
}

/// class-wp-user.php::WP_User::remove_role.
pub fn remove_role<C: UserContext>(
    ctx: &mut C,
    user_id: u64,
    role: &[u8],
) -> Result<(), ModelError> {
    let cap_key = capabilities_key(ctx);
    let (mut caps, roles) = user_roles(ctx, user_id, &cap_key)?;
    if !roles.iter().any(|existing| existing == role) {
        return Ok(());
    }
    caps.remove(&Key::from_bytes(role.to_vec()));
    let remaining: Vec<Vec<u8>> = roles.into_iter().filter(|r| r != role).collect();
    save_user_roles(ctx, user_id, &cap_key, caps, &remaining)?;
    do_action(
        ctx,
        "remove_user_role",
        &[Value::Int(user_id as i64), text(role)],
    );
    take_deferred(ctx)
}

/// class-wp-user.php::WP_User::add_cap( $cap, $grant ).
pub fn add_cap<C: UserContext>(
    ctx: &mut C,
    user_id: u64,
    cap: &[u8],
    grant: bool,
) -> Result<(), ModelError> {
    let cap_key = capabilities_key(ctx);
    let (mut caps, _) = user_roles(ctx, user_id, &cap_key)?;
    caps.insert(Key::from_bytes(cap.to_vec()), Value::Bool(grant));
    let roles = role_names_in(ctx, &caps)?;
    save_user_roles(ctx, user_id, &cap_key, caps, &roles)
}

/// class-wp-user.php::WP_User::remove_cap.
pub fn remove_cap<C: UserContext>(ctx: &mut C, user_id: u64, cap: &[u8]) -> Result<(), ModelError> {
    let cap_key = capabilities_key(ctx);
    let (mut caps, _) = user_roles(ctx, user_id, &cap_key)?;
    let key = Key::from_bytes(cap.to_vec());
    if caps.get(&key).is_none_or(|v| matches!(v, Value::Null)) {
        return Ok(());
    }
    caps.remove(&key);
    let roles = role_names_in(ctx, &caps)?;
    save_user_roles(ctx, user_id, &cap_key, caps, &roles)
}

/// class-wp-user.php::WP_User::remove_all_caps.
pub fn remove_all_caps<C: UserContext>(ctx: &mut C, user_id: u64) -> Result<(), ModelError> {
    let cap_key = capabilities_key(ctx);
    meta::delete(ctx, MetaType::User, user_id, &cap_key)?;
    let level_key = format!("{}user_level", ctx.blog_prefix()).into_bytes();
    meta::delete(ctx, MetaType::User, user_id, &level_key)?;
    Ok(())
}

/// WP_User::get_role_caps's role selection over an in-memory caps array.
fn role_names_in<C: UserContext>(ctx: &mut C, caps: &PhpArray) -> Result<Vec<Vec<u8>>, ModelError> {
    let mut roles = Vec::new();
    for (name, _) in caps.iter() {
        if let Key::String(name) = name
            && wprs_auth::roles::capabilities(ctx, name)?.is_some()
        {
            roles.push(name.clone());
        }
    }
    Ok(roles)
}

fn save_user_roles<C: UserContext>(
    ctx: &mut C,
    user_id: u64,
    cap_key: &[u8],
    caps: PhpArray,
    roles: &[Vec<u8>],
) -> Result<(), ModelError> {
    meta::update(
        ctx,
        MetaType::User,
        user_id,
        cap_key,
        Value::Array(caps.clone()),
    )?;
    update_user_level_from_caps(ctx, user_id, &caps, roles)
}

fn key_text(name: &Key) -> Vec<u8> {
    match name {
        Key::String(name) => name.clone(),
        Key::Int(n) => n.to_string().into_bytes(),
    }
}

/// WP_User::get_role_caps allcaps keys, then update_user_level_from_caps.
fn update_user_level_from_caps<C: UserContext>(
    ctx: &mut C,
    user_id: u64,
    caps: &PhpArray,
    roles: &[Vec<u8>],
) -> Result<(), ModelError> {
    let mut names: Vec<Vec<u8>> = Vec::new();
    for role in roles {
        if let Some(role_caps) = wprs_auth::roles::capabilities(ctx, role)? {
            names.extend(role_caps.iter().map(|(name, _)| key_text(name)));
        }
    }
    names.extend(caps.iter().map(|(name, _)| key_text(name)));
    // level_reduction: preg_match('/^level_(10|[0-9])$/i').
    let level = names
        .iter()
        .filter_map(|name| {
            let lower = name.to_ascii_lowercase();
            let digits = lower.strip_prefix(b"level_")?;
            match digits {
                b"10" => Some(10),
                [d] if d.is_ascii_digit() => Some(i64::from(d - b'0')),
                _ => None,
            }
        })
        .max()
        .unwrap_or(0);
    let level_key = format!("{}user_level", ctx.blog_prefix()).into_bytes();
    meta::update(ctx, MetaType::User, user_id, &level_key, Value::Int(level))?;
    Ok(())
}

/// The default `pre_user_url` callbacks (wp_strip_all_tags, sanitize_url,
/// wp_filter_kses) then registered filters.
pub(crate) fn pre_user_url<C: UserContext>(ctx: &mut C, url: &[u8]) -> Result<Vec<u8>, ModelError> {
    let stripped =
        wprs_formatting::text::strip_all_tags::<std::convert::Infallible>(&text(url), false)?;
    let sanitized = wprs_formatting::url::esc_url_raw(ctx, text(&stripped), Value::Null)
        .map_err(|_| ModelError::Unsupported("URL sanitizer branch"))?;
    let sanitized = string(sanitized, "non-string sanitize_url result")?;
    let filtered = wprs_formatting::kses::data(ctx, &sanitized)?;
    string(
        apply_filters(ctx, "pre_user_url", text(&filtered), &[]),
        "non-string pre_user_url",
    )
}

/// The installer's `$user->user_url = $guessurl; wp_update_user($user)`. Other
/// fields are re-saved unchanged by the source, so only the URL row changes;
/// the general wp_update_user path is not ported.
pub fn update_user_url<C: UserContext>(
    ctx: &mut C,
    user_id: u64,
    url: &[u8],
) -> Result<(), ModelError> {
    let user_url = pre_user_url(ctx, url)?;
    if user_url.len() > 100 {
        return Err(ModelError::Invalid(
            "user_url_too_long",
            "User URL may not be longer than 100 characters.",
        ));
    }
    ctx.update_rows(
        "users",
        &[("user_url", Field::Text(user_url))],
        &[("ID", Field::Int(user_id as i64))],
    )?;
    do_action(ctx, "profile_update", &[Value::Int(user_id as i64)]);
    take_deferred(ctx)
}

/// One users-table column of an existing user.
fn user_column<C: UserContext>(
    ctx: &mut C,
    user_id: u64,
    column: &str,
) -> Result<Vec<u8>, ModelError> {
    ctx.select_column("users", column, &[("ID", Field::Int(user_id as i64))], "ID")?
        .into_iter()
        .next()
        .ok_or(ModelError::Invalid("invalid_user_id", "Invalid user ID."))
}

/// get_user_meta( $id, $key, true ): the first value, or ''.
fn user_meta_single<C: UserContext>(
    ctx: &mut C,
    user_id: u64,
    key: &str,
) -> Result<Vec<u8>, ModelError> {
    let rows = ctx.select_column(
        "usermeta",
        "meta_value",
        &[
            ("user_id", Field::Int(user_id as i64)),
            ("meta_key", Field::text(key.as_bytes())),
        ],
        "umeta_id",
    )?;
    match rows.into_iter().next() {
        None => Ok(Vec::new()),
        Some(raw) => match decode_stored(&raw) {
            Value::String(value) => Ok(value),
            Value::Int(n) => Ok(n.to_string().into_bytes()),
            Value::Bool(false) | Value::Null => Ok(Vec::new()),
            _ => Err(ModelError::Unsupported("structured user profile meta")),
        },
    }
}

/// PHP empty() on a string.
fn empty(value: &[u8]) -> bool {
    value.is_empty() || value == b"0"
}

fn nonempty(value: Option<&[u8]>) -> Option<&[u8]> {
    value.filter(|value| !empty(value))
}

/// user.php::wp_update_user( array( 'ID' => $id, 'user_activation_key' =>
/// $key ) ), as get_password_reset_key() calls it: wp_insert_user() re-saves
/// every user field and profile meta key. The re-save is ported where it
/// leaves a field unchanged or fills a default (missing profile meta, an
/// empty display name); a stored field that the sanitizers would rewrite is
/// refused. The caller flushes the request object cache (clean_user_cache).
pub fn update_activation_key<C: UserContext>(
    ctx: &mut C,
    user_id: u64,
    activation_key: &[u8],
) -> Result<(), ModelError> {
    update_user(
        ctx,
        user_id,
        &UserUpdate {
            activation_key: Some(activation_key),
            ..UserUpdate::default()
        },
    )
}

/// Fields a wp_update_user() call replaces. Login changes are not ported.
/// Values are what wp_update_user() receives from the REST controller, which
/// passes `wp_slash()`ed data: the password is hashed with its slashes (the
/// controller refuses backslashes), the notices are the caller's.
#[derive(Default)]
pub struct UserUpdate<'a> {
    pub activation_key: Option<&'a [u8]>,
    /// A new plaintext password; `None` (or empty) keeps the stored hash.
    pub password: Option<&'a [u8]>,
    /// `user_nicename` (the REST slug); empty derives it from the login.
    pub nicename: Option<&'a [u8]>,
    /// `user_email`, before `pre_user_email`.
    pub email: Option<&'a [u8]>,
    pub display_name: Option<&'a [u8]>,
    pub first_name: Option<&'a [u8]>,
    pub last_name: Option<&'a [u8]>,
    pub nickname: Option<&'a [u8]>,
    pub description: Option<&'a [u8]>,
    pub url: Option<&'a [u8]>,
    pub locale: Option<&'a [u8]>,
    /// `role => false`: WP_User::set_role( false ) drops every role.
    pub clear_roles: bool,
    /// `role`: WP_User::set_role( $role ) after the meta (empty drops every
    /// role).
    pub role: Option<&'a [u8]>,
    /// `user_registered`; empty is the current GMT time.
    pub user_registered: Option<&'a [u8]>,
    /// The `rich_editing` meta; empty is 'true'.
    pub rich_editing: Option<&'a [u8]>,
}

/// user.php::wp_update_user for the fields of [`UserUpdate`]; everything else
/// is re-saved as stored (see [`update_activation_key`]).
pub fn update_user<C: UserContext>(
    ctx: &mut C,
    user_id: u64,
    update: &UserUpdate<'_>,
) -> Result<(), ModelError> {
    for value in [
        update.display_name,
        update.first_name,
        update.last_name,
        update.nickname,
        update.description,
        update.url,
        update.locale,
        update.nicename,
        update.email,
        update.role,
        update.user_registered,
        update.rich_editing,
    ]
    .into_iter()
    .flatten()
    {
        // wp_slash() makes the save filters see backslash-doubled text.
        if value.contains(&b'\\') {
            return Err(ModelError::Unsupported(
                "backslashes in wp_update_user fields",
            ));
        }
    }
    for value in [update.nicename, update.email].into_iter().flatten() {
        // Quotes would reach the sanitizers and the mail text slashed.
        if value.iter().any(|byte| matches!(byte, b'\'' | b'"' | 0)) {
            return Err(ModelError::Unsupported(
                "quotes in wp_update_user email and nicename",
            ));
        }
    }
    for hook in [
        "wp_pre_insert_user_data",
        "insert_user_meta",
        "insert_custom_user_meta",
        "user_contactmethods",
    ] {
        if ctx.hooks().has(hook, None, None).to_bool() {
            return Err(ModelError::Unsupported("wp_update_user filter callbacks"));
        }
    }
    let login = user_column(ctx, user_id, "user_login")?;
    let sanitized =
        wprs_formatting::slug::sanitize_user::<_, std::convert::Infallible>(ctx, &login, true)?;
    let filtered = string(
        apply_filters(ctx, "pre_user_login", text(&sanitized), &[]),
        "non-string pre_user_login",
    )?;
    if trim(&filtered) != login.as_slice() {
        return Err(ModelError::Unsupported(
            "wp_update_user rewriting a stored login",
        ));
    }
    let nicename = user_column(ctx, user_id, "user_nicename")?;
    let new_nicename = match update.nicename {
        Some(value) => {
            let base = match nonempty(Some(value)) {
                Some(value) => wprs_formatting::slug::sanitize_user::<_, std::convert::Infallible>(
                    ctx, value, true,
                )?,
                None => {
                    if !login.is_ascii() {
                        return Err(ModelError::Unsupported("multibyte login lengths"));
                    }
                    login[..login.len().min(50)].to_vec()
                }
            };
            let candidate = wprs_formatting::slug::sanitize_title::<_, std::convert::Infallible>(
                ctx, &base, b"",
            )?;
            let candidate = string(
                apply_filters(ctx, "pre_user_nicename", text(&candidate), &[]),
                "non-string pre_user_nicename",
            )?;
            if empty(&candidate) {
                return Err(ModelError::Invalid(
                    "empty_user_nicename",
                    "Cannot create a user with an empty nicename.",
                ));
            }
            if !candidate.is_ascii() {
                return Err(ModelError::Unsupported("multibyte nicename lengths"));
            }
            if candidate.len() > 50 {
                return Err(ModelError::Invalid(
                    "user_nicename_too_long",
                    "Nicename may not be longer than 50 characters.",
                ));
            }
            Some(unique_nicename(ctx, candidate, &login)?)
        }
        None => {
            let resanitized = wprs_formatting::slug::sanitize_user::<_, std::convert::Infallible>(
                ctx, &nicename, true,
            )?;
            let resanitized = wprs_formatting::slug::sanitize_title::<_, std::convert::Infallible>(
                ctx,
                &resanitized,
                b"",
            )?;
            let resanitized = string(
                apply_filters(ctx, "pre_user_nicename", text(&resanitized), &[]),
                "non-string pre_user_nicename",
            )?;
            if resanitized != nicename
                || unique_nicename(ctx, nicename.clone(), &login)? != nicename
            {
                return Err(ModelError::Unsupported(
                    "wp_update_user rewriting a stored nicename",
                ));
            }
            None
        }
    };
    let email = user_column(ctx, user_id, "user_email")?;
    let new_email = match update.email {
        Some(raw) => {
            if email
                .iter()
                .any(|byte| matches!(byte, b'\\' | b'\'' | b'"' | 0))
            {
                return Err(ModelError::Unsupported("quotes in a stored user email"));
            }
            let sanitized = pre_user_email(ctx, raw)?;
            if !sanitized.eq_ignore_ascii_case(&email) && email_exists(ctx, &sanitized)?.is_some() {
                return Err(ModelError::Invalid(
                    "existing_user_email",
                    "Sorry, that email address is already used!",
                ));
            }
            Some(sanitized)
        }
        None => {
            if pre_user_email(ctx, &email)? != email {
                return Err(ModelError::Unsupported(
                    "wp_update_user rewriting a stored email",
                ));
            }
            None
        }
    };
    let stored_pass = user_column(ctx, user_id, "user_pass")?;
    let new_pass = match nonempty(update.password) {
        Some(password) => {
            if password == stored_pass.as_slice() {
                return Err(ModelError::Unsupported(
                    "a password equal to its stored hash",
                ));
            }
            Some(wprs_auth::pluggable::hash_password(password).map_err(|_| ModelError::Password)?)
        }
        None => None,
    };
    let url = user_column(ctx, user_id, "user_url")?;
    let new_url = pre_user_url(ctx, &update.url.map_or(url.clone(), <[u8]>::to_vec))?;
    if update.url.is_none() && new_url != url {
        return Err(ModelError::Unsupported(
            "wp_update_user rewriting a stored URL",
        ));
    }
    if String::from_utf8_lossy(&new_url).chars().count() > 100 {
        return Err(ModelError::Invalid(
            "user_url_too_long",
            "User URL may not be longer than 100 characters.",
        ));
    }
    // user_registered is NOT NULL, so `empty()` never replaces it here.

    let meta_value = |ctx: &mut C, key: &str| user_meta_single(ctx, user_id, key);
    let mut meta: Vec<(&str, Vec<u8>)> = Vec::new();
    let nickname = match update.nickname {
        Some(value) => value.to_vec(),
        None => meta_value(ctx, "nickname")?,
    };
    let nickname = if empty(&nickname) {
        login.clone()
    } else {
        nickname
    };
    meta.push((
        "nickname",
        pre_user_name(ctx, "pre_user_nickname", &nickname)?,
    ));
    let first_name = match update.first_name {
        Some(value) => value.to_vec(),
        None => meta_value(ctx, "first_name")?,
    };
    let first_name = if empty(&first_name) {
        Vec::new()
    } else {
        first_name
    };
    let first_name = pre_user_name(ctx, "pre_user_first_name", &first_name)?;
    let last_name = match update.last_name {
        Some(value) => value.to_vec(),
        None => meta_value(ctx, "last_name")?,
    };
    let last_name = if empty(&last_name) {
        Vec::new()
    } else {
        last_name
    };
    let last_name = pre_user_name(ctx, "pre_user_last_name", &last_name)?;
    meta.push(("first_name", first_name));
    meta.push(("last_name", last_name));
    let display_name = match update.display_name {
        Some(value) => value.to_vec(),
        None => user_column(ctx, user_id, "display_name")?,
    };
    let display_name = if empty(&display_name) {
        login.clone()
    } else {
        display_name
    };
    let display_name = pre_user_name(ctx, "pre_user_display_name", &display_name)?;
    let stored_description = meta_value(ctx, "description")?;
    let description = match update.description {
        Some(value) if !empty(value) => value.to_vec(),
        Some(_) => Vec::new(),
        None => stored_description.clone(),
    };
    let description =
        wprs_formatting::kses::kses_context(ctx, &description, &text(b"pre_user_description"))?;
    let description = string(
        apply_filters(ctx, "pre_user_description", text(&description), &[]),
        "non-string pre_user_description",
    )?;
    if update.description.is_none() && description != stored_description {
        return Err(ModelError::Unsupported(
            "re-saving a user description (pre_user_description)",
        ));
    }
    meta.push(("description", description));
    let defaulted = |value: Vec<u8>, default: &[u8]| {
        if empty(&value) {
            default.to_vec()
        } else {
            value
        }
    };
    let rich_editing = match update.rich_editing {
        Some(value) => value.to_vec(),
        None => meta_value(ctx, "rich_editing")?,
    };
    meta.push(("rich_editing", defaulted(rich_editing, b"true")));
    let syntax = meta_value(ctx, "syntax_highlighting")?;
    meta.push(("syntax_highlighting", defaulted(syntax, b"true")));
    let infinite = meta_value(ctx, "infinite_scrolling")?;
    meta.push(("infinite_scrolling", defaulted(infinite, b"true")));
    let shortcuts = meta_value(ctx, "comment_shortcuts")?;
    meta.push((
        "comment_shortcuts",
        if empty(&shortcuts) || shortcuts == b"false" {
            b"false".to_vec()
        } else {
            b"true".to_vec()
        },
    ));
    let color = defaulted(meta_value(ctx, "admin_color")?, b"modern");
    let color: Vec<u8> = color
        .into_iter()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, b' ' | b'_' | b'.' | b'-' | b'@'))
        .collect();
    meta.push(("admin_color", color));
    let ssl = meta_value(ctx, "use_ssl")?;
    meta.push((
        "use_ssl",
        if empty(&ssl) {
            b"0".to_vec()
        } else {
            b"1".to_vec()
        },
    ));
    let bar = meta_value(ctx, "show_admin_bar_front")?;
    meta.push(("show_admin_bar_front", defaulted(bar, b"true")));
    let locale = match update.locale {
        Some(value) => value.to_vec(),
        None => meta_value(ctx, "locale")?,
    };
    meta.push(("locale", locale));

    let mut columns = vec![
        ("user_url", Field::Text(new_url)),
        ("display_name", Field::Text(display_name)),
    ];
    if let Some(value) = &new_nicename {
        columns.push(("user_nicename", Field::text(value)));
    }
    if let Some(value) = &new_email {
        columns.push(("user_email", Field::text(value)));
    }
    if let Some(value) = &new_pass {
        columns.push(("user_pass", Field::text(value)));
    }
    if let Some(key) = update.activation_key {
        columns.push(("user_activation_key", Field::text(key)));
    }
    if let Some(value) = update.user_registered {
        let value = match nonempty(Some(value)) {
            Some(value) => value.to_vec(),
            None => wprs_php::date::gmdate_mysql(ctx.unix_time()?).into_bytes(),
        };
        columns.push(("user_registered", Field::Text(value)));
    }
    // A new email or password voids a pending activation or reset key.
    if new_pass.is_some() || new_email.as_ref().is_some_and(|value| *value != email) {
        columns.retain(|(name, _)| *name != "user_activation_key");
        columns.push(("user_activation_key", Field::text(b"")));
    }
    ctx.update_rows("users", &columns, &[("ID", Field::Int(user_id as i64))])?;
    for (name, value) in meta {
        meta::update(ctx, MetaType::User, user_id, name.as_bytes(), text(&value))?;
    }
    let mut old = PhpArray::new();
    old.insert(key("ID"), Value::Int(user_id as i64));
    let mut userdata = PhpArray::new();
    userdata.insert(key("ID"), Value::Int(user_id as i64));
    if let Some(activation_key) = update.activation_key {
        userdata.insert(key("user_activation_key"), text(activation_key));
    }
    if let Some(value) = &new_pass {
        userdata.insert(key("user_pass"), text(value));
    }
    for (name, value) in [
        ("user_email", update.email),
        ("user_nicename", update.nicename),
        ("display_name", update.display_name),
        ("first_name", update.first_name),
        ("last_name", update.last_name),
        ("nickname", update.nickname),
        ("description", update.description),
        ("user_url", update.url),
        ("locale", update.locale),
    ] {
        if let Some(value) = value {
            userdata.insert(key(name), text(value));
        }
    }
    if let Some(value) = update.user_registered {
        userdata.insert(key("user_registered"), text(value));
    }
    if let Some(value) = update.rich_editing {
        userdata.insert(key("rich_editing"), text(value));
    }
    if update.clear_roles {
        userdata.insert(key("role"), Value::Bool(false));
        set_role(ctx, user_id, b"")?;
    } else if let Some(role) = update.role {
        userdata.insert(key("role"), text(role));
        set_role(ctx, user_id, role)?;
    }
    do_action(
        ctx,
        "profile_update",
        &[
            Value::Int(user_id as i64),
            Value::Object {
                class: "WP_User".into(),
                properties: old,
            },
            Value::Array(userdata.clone()),
        ],
    );
    do_action(
        ctx,
        "wp_update_user",
        &[
            Value::Int(user_id as i64),
            Value::Array(userdata.clone()),
            Value::Array(userdata),
        ],
    );
    take_deferred(ctx)
}

/// user.php::wp_maybe_update_user_counts / wp_update_user_counts, single site.
pub fn maybe_update_user_counts<C: UserContext>(ctx: &mut C) -> Result<(), ModelError> {
    let count = match wprs_options::get(ctx, "user_count", Some(Value::Int(-1)))? {
        Value::Int(count) => count,
        Value::String(count) => std::str::from_utf8(&count)
            .ok()
            .and_then(|c| c.trim().parse().ok())
            .unwrap_or(0),
        _ => 0,
    };
    let large = apply_filters(
        ctx,
        "wp_is_large_user_count",
        Value::Bool(count > 10_000),
        &[Value::Int(count), Value::Null],
    );
    let live = apply_filters(
        ctx,
        "enable_live_network_counts",
        Value::Bool(!large.to_bool()),
        &[Value::String(b"users".to_vec())],
    );
    if !live.to_bool() {
        return Ok(());
    }
    let users = ctx.select_column("users", "ID", &[], "ID")?.len();
    wprs_options::update(
        ctx,
        "user_count",
        Value::String(users.to_string().into_bytes()),
        &Value::Bool(false),
    )?;
    Ok(())
}

/// default-filters.php user callbacks, in pinned order.
pub fn register_defaults<C: UserContext + 'static>(registry: &mut wprs_hooks::Registry<C>) {
    registry.add(
        "user_register",
        "wp_maybe_update_user_counts",
        10,
        wprs_hooks::Callback {
            accepted_args: 0,
            function: std::sync::Arc::new(|ctx: &mut C, _| {
                let result = maybe_update_user_counts(ctx);
                defer(ctx, result);
                Value::Null
            }),
        },
    );
}
