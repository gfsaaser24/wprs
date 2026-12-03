//! WordPress user settings API from pinned wp-includes/option.php:
//! wp_user_settings, get_user_setting, set_user_setting, delete_user_setting,
//! get_all_user_settings, wp_set_all_user_settings, delete_all_user_settings.

use wprs_php::{Key, PhpArray, Value};

pub const YEAR_IN_SECONDS: i64 = 365 * 24 * 60 * 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetCookieCall {
    pub name: String,
    pub value: String,
    pub expires: i64,
    pub path: String,
    pub domain: String,
    pub secure: bool,
}

pub trait UserSettingsContext {
    fn is_admin(&self) -> bool;
    fn wp_doing_ajax(&self) -> bool;
    fn headers_sent(&self) -> bool;
    fn current_user_id(&self) -> i64;
    fn is_user_member_of_blog(&self) -> bool;
    fn admin_url(&self) -> &str;
    fn sitecookiepath(&self) -> &str;
    fn now(&self) -> i64;
    fn get_cookie(&self, name: &str) -> Option<String>;
    fn set_cookie_var(&mut self, name: &str, value: String);
    fn emit_setcookie(&mut self, cookie: SetCookieCall);
    fn get_user_option(&mut self, option: &str, user_id: i64) -> Value;
    fn update_user_option(
        &mut self,
        user_id: i64,
        option: &str,
        value: Value,
        is_global: bool,
    ) -> bool;
    fn updated_user_settings(&self) -> Option<&PhpArray>;
    fn set_updated_user_settings(&mut self, settings: PhpArray);
}

fn filter_cookie_sync(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '=' | '&' | '_'))
        .collect()
}

fn filter_cookie_read(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '=' | '&' | '_' | '-'))
        .collect()
}

fn filter_setting_token(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        .collect()
}

fn filter_digits(raw: &str) -> i64 {
    let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    digits.parse::<i64>().unwrap_or(0)
}

fn value_to_php_string(v: &Value) -> String {
    match v {
        Value::Null | Value::Bool(false) => String::new(),
        Value::Bool(true) => "1".to_string(),
        Value::Int(n) => n.to_string(),
        Value::Float(f) => f.to_string(),
        Value::String(b) => String::from_utf8_lossy(b).into_owned(),
        Value::Array(_) => "Array".to_string(),
        Value::Object { .. } => String::new(),
    }
}

fn value_to_php_int(v: &Value) -> i64 {
    match v {
        Value::Null | Value::Bool(false) => 0,
        Value::Bool(true) => 1,
        Value::Int(n) => *n,
        Value::Float(f) => *f as i64,
        Value::String(b) => {
            let s = String::from_utf8_lossy(b);
            let trimmed = s.trim_start();
            let mut end = 0;
            for (i, ch) in trimmed.char_indices() {
                if (i == 0 && (ch == '+' || ch == '-')) || ch.is_ascii_digit() {
                    end = i + ch.len_utf8();
                } else {
                    break;
                }
            }
            trimmed[..end].parse::<i64>().unwrap_or(0)
        }
        Value::Array(a) => i64::from(!a.is_empty()),
        Value::Object { .. } => 1,
    }
}

fn is_https_url(url: &str) -> bool {
    url.split_once("://")
        .is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("https"))
}

/// wp-includes/option.php::wp_user_settings
pub fn wp_user_settings<C: UserSettingsContext>(ctx: &mut C) {
    if !ctx.is_admin() || ctx.wp_doing_ajax() {
        return;
    }

    let user_id = ctx.current_user_id();
    if user_id == 0 {
        return;
    }

    if !ctx.is_user_member_of_blog() {
        return;
    }

    let settings = value_to_php_string(&ctx.get_user_option("user-settings", user_id));
    let cookie_key = format!("wp-settings-{user_id}");

    if let Some(raw_cookie) = ctx.get_cookie(&cookie_key) {
        let cookie = filter_cookie_sync(&raw_cookie);
        if cookie == settings {
            return;
        }

        let last_saved = value_to_php_int(&ctx.get_user_option("user-settings-time", user_id));
        let time_key = format!("wp-settings-time-{user_id}");
        let current = ctx
            .get_cookie(&time_key)
            .map(|raw| filter_digits(&raw))
            .unwrap_or(0);

        if current > last_saved {
            ctx.update_user_option(
                user_id,
                "user-settings",
                Value::String(cookie.into_bytes()),
                false,
            );
            ctx.update_user_option(
                user_id,
                "user-settings-time",
                Value::Int(ctx.now() - 5),
                false,
            );
            return;
        }
    }

    let secure = is_https_url(ctx.admin_url());
    let now = ctx.now();
    let path = ctx.sitecookiepath().to_string();
    ctx.emit_setcookie(SetCookieCall {
        name: cookie_key.clone(),
        value: settings.clone(),
        expires: now + YEAR_IN_SECONDS,
        path: path.clone(),
        domain: String::new(),
        secure,
    });
    ctx.emit_setcookie(SetCookieCall {
        name: format!("wp-settings-time-{user_id}"),
        value: now.to_string(),
        expires: now + YEAR_IN_SECONDS,
        path,
        domain: String::new(),
        secure,
    });
    ctx.set_cookie_var(&cookie_key, settings);
}

/// wp-includes/option.php::get_all_user_settings
pub fn get_all_user_settings<C: UserSettingsContext>(ctx: &mut C) -> PhpArray {
    let user_id = ctx.current_user_id();
    if user_id == 0 {
        return PhpArray::new();
    }

    if let Some(cached) = ctx.updated_user_settings() {
        return cached.clone();
    }

    let mut user_settings = PhpArray::new();
    let cookie_key = format!("wp-settings-{user_id}");
    if let Some(raw_cookie) = ctx.get_cookie(&cookie_key) {
        let cookie = filter_cookie_read(&raw_cookie);
        if cookie.find('=').is_some_and(|pos| pos > 0) {
            user_settings = wprs_php::functions::parse_str_arrays(cookie.as_bytes());
        }
    } else {
        let option = ctx.get_user_option("user-settings", user_id);
        if let Value::String(bytes) = option
            && !bytes.is_empty()
            && bytes != b"0"
        {
            user_settings = wprs_php::functions::parse_str_arrays(&bytes);
        }
    }

    ctx.set_updated_user_settings(user_settings.clone());
    user_settings
}

/// wp-includes/option.php::get_user_setting
pub fn get_user_setting<C: UserSettingsContext>(
    ctx: &mut C,
    name: &str,
    default_value: Value,
) -> Value {
    let all = get_all_user_settings(ctx);
    match all.get_bytes(name.as_bytes()) {
        Some(v) if !matches!(v, Value::Null) => v.clone(),
        _ => default_value,
    }
}

/// wp-includes/option.php::wp_set_all_user_settings
pub fn wp_set_all_user_settings<C: UserSettingsContext>(
    ctx: &mut C,
    user_settings: &PhpArray,
) -> Value {
    let user_id = ctx.current_user_id();
    if user_id == 0 {
        return Value::Bool(false);
    }
    if !ctx.is_user_member_of_blog() {
        return Value::Null;
    }

    let mut settings = String::new();
    for (k, v) in user_settings.iter() {
        let raw_name = match k {
            Key::Int(n) => n.to_string(),
            Key::String(b) => String::from_utf8_lossy(b).into_owned(),
        };
        let raw_value = value_to_php_string(v);
        let name = filter_setting_token(&raw_name);
        let value = filter_setting_token(&raw_value);
        if !name.is_empty() && name != "0" {
            settings.push_str(&name);
            settings.push('=');
            settings.push_str(&value);
            settings.push('&');
        }
    }

    let trimmed = settings.trim_end_matches('&');
    let parsed = wprs_php::functions::parse_str_arrays(trimmed.as_bytes());
    ctx.set_updated_user_settings(parsed);
    ctx.update_user_option(
        user_id,
        "user-settings",
        Value::String(trimmed.as_bytes().to_vec()),
        false,
    );
    ctx.update_user_option(user_id, "user-settings-time", Value::Int(ctx.now()), false);
    Value::Bool(true)
}

/// wp-includes/option.php::set_user_setting
pub fn set_user_setting<C: UserSettingsContext>(ctx: &mut C, name: &str, value: Value) -> Value {
    if ctx.headers_sent() {
        return Value::Bool(false);
    }
    let mut all = get_all_user_settings(ctx);
    all.insert(Key::from_bytes(name.as_bytes().to_vec()), value);
    wp_set_all_user_settings(ctx, &all)
}

/// wp-includes/option.php::delete_user_setting
pub fn delete_user_setting<C: UserSettingsContext>(ctx: &mut C, names: &[String]) -> Value {
    if ctx.headers_sent() {
        return Value::Bool(false);
    }
    let mut all = get_all_user_settings(ctx);
    let mut deleted = false;
    for name in names {
        let key = Key::from_bytes(name.as_bytes().to_vec());
        if all.get(&key).is_some_and(|v| !matches!(v, Value::Null)) {
            all.remove(&key);
            deleted = true;
        }
    }
    if deleted {
        return wp_set_all_user_settings(ctx, &all);
    }
    Value::Bool(false)
}

/// wp-includes/option.php::delete_all_user_settings
pub fn delete_all_user_settings<C: UserSettingsContext>(ctx: &mut C) {
    let user_id = ctx.current_user_id();
    if user_id == 0 {
        return;
    }
    ctx.update_user_option(user_id, "user-settings", Value::String(Vec::new()), false);
    let path = ctx.sitecookiepath().to_string();
    let now = ctx.now();
    ctx.emit_setcookie(SetCookieCall {
        name: format!("wp-settings-{user_id}"),
        value: " ".to_string(),
        expires: now - YEAR_IN_SECONDS,
        path,
        domain: String::new(),
        secure: false,
    });
}
