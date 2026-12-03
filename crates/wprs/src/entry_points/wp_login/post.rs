//! Password sign-on for the default single-site login form.
use crate::{Ctx, login};
use wprs_auth::cookie::{self, AuthContext, SessionStore};
use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_model::{Field, RowContext};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::QueryContext;
type Result<T> = std::result::Result<T, String>;
fn k(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}
fn s(text: &[u8]) -> Value {
    Value::String(text.to_vec())
}
fn field(form: &PhpArray, name: &str) -> Result<Vec<u8>> {
    match form.get(&k(name)) {
        None => Ok(Vec::new()),
        Some(Value::String(v)) => Ok(v.clone()),
        _ => Err("non-string login form field".into()),
    }
}
fn unhooked(ctx: &mut Ctx, name: &str) -> Result<()> {
    if ctx.hooks().has(name, None, None).to_bool() {
        Err(format!(
            "login callback requiring a PHP user/error object: {name}"
        ))
    } else {
        Ok(())
    }
}
fn user_meta(ctx: &mut Ctx, id: u64, name: &[u8]) -> Result<Value> {
    let rows = ctx
        .select_column(
            "usermeta",
            "meta_value",
            &[
                ("user_id", Field::Int(id as i64)),
                ("meta_key", Field::text(name)),
            ],
            "umeta_id",
        )
        .map_err(|e| e.to_string())?;
    Ok(rows
        .first()
        .map_or(Value::Null, |v| wprs_php::decode_stored(v)))
}
fn bytes(value: Value) -> Result<Vec<u8>> {
    match value {
        Value::String(v) => Ok(v),
        _ => Err("non-string login URL filter".into()),
    }
}
fn option(ctx: &mut Ctx, name: &str) -> Result<Value> {
    wprs_options::get(ctx, name, None).map_err(|e| e.to_string())
}

pub struct Failure {
    pub code: &'static str,
    pub message: Vec<u8>,
}
pub enum Outcome {
    Failure(Vec<Failure>),
    CookieError {
        user: cookie::CookieUser,
        remember: bool,
        errors: Vec<Failure>,
    },
    Success {
        user: cookie::CookieUser,
        location: Vec<u8>,
        remember: bool,
    },
}

pub fn authenticate(
    ctx: &mut Ctx,
    raw: &PhpArray,
    post: &PhpArray,
    request: &PhpArray,
) -> Result<Outcome> {
    for name in [
        "authenticate",
        "wp_authenticate_user",
        "wp_login_failed",
        "login_redirect",
        "wp_password_needs_rehash",
        "wp_hash_password_algorithm",
        "wp_hash_password_options",
    ] {
        unhooked(ctx, name)?;
    }
    let username = field(raw, "log")?;
    let username = wprs_auth::pluggable::php_trim(&username).to_vec();
    let password = field(post, "pwd")?;
    let password = wprs_auth::pluggable::php_trim(&password);
    let remember = raw.get(&k("rememberme")).is_some_and(Value::to_bool);
    let mut credentials = PhpArray::new();
    credentials.insert(k("user_login"), s(&field(raw, "log")?));
    credentials.insert(k("user_password"), s(&field(post, "pwd")?));
    credentials.insert(k("remember"), Value::Bool(remember));
    let site_is_https = bytes(option(ctx, "siteurl")?)
        .map(|u| u.starts_with(b"https://"))
        .unwrap_or(false);
    let default_secure = ctx.is_ssl() || ctx.force_ssl_admin() || site_is_https;
    let _secure_signon = apply_filters(
        ctx,
        "secure_signon_cookie",
        Value::Bool(default_secure),
        &[Value::Array(credentials)],
    )
    .to_bool();
    let mut failures = Vec::new();
    let policy = ctx.plugin_extensions.security_policy.clone();
    let client_ip = ctx.request_ip.clone().unwrap_or_else(|| "unknown".into());
    let username_str = String::from_utf8_lossy(&username).into_owned();

    // Check active IP lockout before touching the database or hashing passwords.
    if let Some(ref sec) = policy
        && sec.rate_limit_enabled
        && let Some(remaining_mins) = ctx.security_limiter.check_lockout(&client_ip)
    {
        ctx.security_limiter.record_block(
            &client_ip,
            &username_str,
            "login",
            &format!("rejected (locked out, {remaining_mins}m remaining)"),
        );
        let plural = if remaining_mins == 1 { "" } else { "s" };
        failures.push(Failure {
            code: "too_many_retries",
            message: format!(
                "<strong>Error:</strong> Too many failed login attempts. Please try again in {remaining_mins} minute{plural}."
            )
            .into_bytes(),
        });
        return Ok(Outcome::Failure(failures));
    }

    wprs_hooks::do_action(ctx, "wp_authenticate", &[s(&username), s(password)]);
    if username.is_empty() || username == b"0" {
        failures.push(Failure {
            code: "empty_username",
            message: login::tr(ctx, "<strong>Error:</strong> The username field is empty.")?
                .into_bytes(),
        });
    }
    if password.is_empty() || password == b"0" {
        failures.push(Failure {
            code: "empty_password",
            message: login::tr(ctx, "<strong>Error:</strong> The password field is empty.")?
                .into_bytes(),
        });
    }
    let email = wprs_formatting::email::is_email(ctx, &username).to_bool();
    let mut user = None;
    if failures.is_empty() {
        user = ctx.user_by_login(&username).map_err(|e| e.to_string())?;
        if user.is_none() && email {
            let escaped = String::from_utf8(wprs_db::esc_sql(&username))
                .map_err(|_| "non-UTF8 login email")?;
            let prefix = ctx.table_prefix();
            let rows = ctx
                .query_rows(&format!(
                    "SELECT user_login FROM {prefix}users WHERE user_email = '{escaped}' LIMIT 1"
                ))
                .map_err(|e| e.to_string())?;
            if let Some(login) = rows
                .first()
                .and_then(|r| wprs_query::wp_query::post_field(r, "user_login"))
            {
                user = ctx.user_by_login(login).map_err(|e| e.to_string())?;
            }
        }
        if let Some(user) = &user {
            if !user.pass.starts_with(b"$wp$2y$10$") {
                return Err("login with a non-default password hash or rehash requirement".into());
            }
            let valid = wprs_auth::pluggable::check_password(password, &user.pass);
            let valid = apply_filters(
                ctx,
                "check_password",
                Value::Bool(valid),
                &[s(password), s(&user.pass), Value::Int(user.id as i64)],
            )
            .to_bool();
            if !valid {
                let name = String::from_utf8_lossy(&login::esc_html(ctx, &username)?).into_owned();
                let lost = String::from_utf8_lossy(&login::wp_lostpassword_url(ctx)?).into_owned();
                let tpl = if email {
                    login::tr(
                        ctx,
                        "<strong>Error:</strong> The password you entered for the email address %s is incorrect.",
                    )?
                } else {
                    login::tr(
                        ctx,
                        "<strong>Error:</strong> The password you entered for the username %s is incorrect.",
                    )?
                };
                let strong_name = format!("<strong>{name}</strong>");
                let lost_lbl = login::tr(ctx, "Lost your password?")?;
                let msg = format!(
                    "{} <a href=\"{lost}\">{lost_lbl}</a>",
                    tpl.replacen("%s", &strong_name, 1)
                );
                failures.push(Failure {
                    code: "incorrect_password",
                    message: msg.into_bytes(),
                });
            }
        } else if email {
            failures.push(Failure {
                code: "invalid_email",
                message: login::tr(
                    ctx,
                    "Unknown email address. Check again or try your username.",
                )?
                .into_bytes(),
            });
        } else {
            let name = String::from_utf8_lossy(&login::esc_html(ctx, &username)?).into_owned();
            let tpl = login::tr(
                ctx,
                "<strong>Error:</strong> The username <strong>%s</strong> is not registered on this site. If you are unsure of your username, try your email address instead.",
            )?;
            failures.push(Failure {
                code: "invalid_username",
                message: tpl.replacen("%s", &name, 1).into_bytes(),
            });
        }
    }
    let missing_test = post.get(&k("testcookie")).is_some()
        && !ctx
            .cookies
            .iter()
            .any(|(name, v)| name == b"wordpress_test_cookie" && !v.is_empty() && v != b"0");
    let cookie_err_msg = |ctx: &mut Ctx| -> Result<Vec<u8>> {
        let docs = login::tr(
            ctx,
            "https://developer.wordpress.org/advanced-administration/wordpress/cookies/#enable-cookies-in-your-browser",
        )?;
        let tpl = login::tr(
            ctx,
            "<strong>Error:</strong> Cookies are blocked or not supported by your browser. You must <a href=\"%s\">enable cookies</a> to use WordPress.",
        )?;
        Ok(tpl.replacen("%s", &docs, 1).into_bytes())
    };
    if missing_test && !failures.is_empty() {
        failures = vec![Failure {
            code: "test_cookie",
            message: cookie_err_msg(ctx)?,
        }];
    }
    if !failures.is_empty() {
        let is_auth_failure = failures.iter().any(|f| {
            matches!(
                f.code,
                "invalid_username" | "invalid_email" | "incorrect_password"
            )
        });
        if is_auth_failure && let Some(ref sec) = policy {
            if sec.rate_limit_enabled {
                match ctx.security_limiter.record_failure(
                    &client_ip,
                    &username_str,
                    "login",
                    sec.max_login_attempts,
                    sec.attempt_window_mins,
                    sec.lockout_duration_mins,
                ) {
                    wprs_plugin_security::FailureOutcome::LockedOut { remaining_mins } => {
                        let plural = if remaining_mins == 1 { "" } else { "s" };
                        return Ok(Outcome::Failure(vec![Failure {
                            code: "too_many_retries",
                            message: format!(
                                "<strong>Error:</strong> Too many failed login attempts. Please try again in {remaining_mins} minute{plural}."
                            )
                            .into_bytes(),
                        }]));
                    }
                    wprs_plugin_security::FailureOutcome::Recorded { .. } => {}
                }
            }
            if sec.generic_login_errors {
                for failure in &mut failures {
                    if matches!(
                        failure.code,
                        "invalid_username" | "invalid_email" | "incorrect_password"
                    ) {
                        failure.message =
                            b"<strong>Error:</strong> Invalid username or password.".to_vec();
                    }
                }
            }
        }
        return Ok(Outcome::Failure(failures));
    }
    if policy.as_ref().is_some_and(|s| s.rate_limit_enabled) {
        ctx.security_limiter.clear_failures(&client_ip);
    }
    let user = user.expect("authenticated user");
    if !user_meta(ctx, user.id, b"use_ssl")?.to_bool() {
        // The ordinary single-site path. Prefixed per-site user options are
        // consulted before the global use_ssl key by get_user_option.
        let prefixed = format!("{}use_ssl", ctx.table_prefix());
        if user_meta(ctx, user.id, prefixed.as_bytes())?.to_bool() {
            return Err("user SSL preference".into());
        }
    } else {
        return Err("user SSL preference".into());
    }
    for name in ["interim-login", "customize-login", "reauth"] {
        if request.get(&k(name)).is_some_and(Value::to_bool) {
            return Err(format!("successful {name} sign-on"));
        }
    }
    if missing_test {
        return Ok(Outcome::CookieError {
            user,
            remember,
            errors: vec![Failure {
                code: "test_cookie",
                message: cookie_err_msg(ctx)?,
            }],
        });
    }
    let admin = login::admin_url(ctx, "", "admin")?;
    let requested = match request.get(&k("redirect_to")) {
        Some(Value::String(v)) => v.clone(),
        None => Vec::new(),
        _ => return Err("non-string login redirect".into()),
    };
    let mut location = if requested.is_empty() {
        admin.clone()
    } else {
        requested
    };
    if wprs_auth::capabilities::user_can(ctx, user.id as i64, b"manage_options", &[])
        .map_err(|e| e.to_string())?
    {
        let lifespan = option(ctx, "admin_email_lifespan")?.to_int();
        let interval = apply_filters(
            ctx,
            "admin_email_check_interval",
            Value::Int(6 * 30 * 86400),
            &[],
        )
        .to_int();
        if interval > 0 && ctx.now() > lifespan {
            let redirect = location.clone();
            let locale = user_meta(ctx, user.id, b"locale")?;
            if locale.to_bool() && locale != s(b"en_US") {
                return Err("non-default user locale".into());
            }
            location = login::site_url(ctx, "wp-login.php", Some("login"))?;
            location = login::add_query_arg(
                ctx,
                &[(
                    "redirect_to",
                    s(&wprs_formatting::query_arg::urlencode(&redirect)),
                )],
                &location,
            )?;
            location = login::filter(
                ctx,
                "login_url",
                &location,
                &[s(&redirect), Value::Bool(false)],
            )?;
            location = login::add_query_arg(
                ctx,
                &[
                    ("action", s(b"confirm_admin_email")),
                    ("wp_lang", s(b"en_US")),
                ],
                &location,
            )?;
        }
    }
    if location.is_empty() || location == b"wp-admin/" || location == admin {
        if !wprs_auth::capabilities::user_can(ctx, user.id as i64, b"edit_posts", &[])
            .map_err(|e| e.to_string())?
        {
            location = if wprs_auth::capabilities::user_can(ctx, user.id as i64, b"read", &[])
                .map_err(|e| e.to_string())?
            {
                login::admin_url(ctx, "profile.php", "admin")?
            } else {
                login::home_url(ctx, "")?
            };
        }
    } else {
        location = safe_redirect(ctx, &location, &admin)?;
    }
    login::sanitized_redirect(&location)?;
    let mut user_props = PhpArray::new();
    user_props.insert(k("ID"), Value::Int(user.id as i64));
    wprs_hooks::do_action(
        ctx,
        "wp_login",
        &[
            s(&user.login),
            Value::Object {
                class: "WP_User".into(),
                properties: user_props,
            },
        ],
    );
    Ok(Outcome::Success {
        user,
        location,
        remember,
    })
}

pub(crate) fn safe_redirect(ctx: &mut Ctx, input: &[u8], admin: &[u8]) -> Result<Vec<u8>> {
    let fallback = login::filter(ctx, "wp_safe_redirect_fallback", admin, &[Value::Int(302)])?;
    let mut url = wprs_auth::pluggable::php_trim(input).to_vec();
    if url.starts_with(b"//") {
        url = [b"http:".as_slice(), &url].concat();
    }
    login::sanitized_redirect(&url)?;
    Ok(validate_sanitized(ctx, url, Some(fallback))?.unwrap_or_default())
}

/// wp_validate_redirect( $location, false ) for an admin referer:
/// wp_sanitize_redirect() first (multibyte input is not ported), None when
/// the location is rejected.
pub(crate) fn wp_validate_redirect(ctx: &mut Ctx, location: &[u8]) -> Result<Option<Vec<u8>>> {
    let Some(mut url) = login::validate_redirect_sanitized(location) else {
        return crate::admin::unsupported("redirect locations with multibyte characters");
    };
    if url.starts_with(b"//") {
        url = [b"http:".as_slice(), &url].concat();
    }
    validate_sanitized(ctx, url, None)
}

/// The rest of wp_validate_redirect() once the location is sanitized and
/// trimmed: None (or the fallback) when it is rejected.
fn validate_sanitized(
    ctx: &mut Ctx,
    mut url: Vec<u8>,
    fallback: Option<Vec<u8>>,
) -> Result<Option<Vec<u8>>> {
    let test = url.split(|b| *b == b'?').next().unwrap_or_default();
    let parts = wprs_formatting::url_parse::wp_parse_url(test, -1);
    let Value::Array(parts) = parts else {
        return Ok(fallback);
    };
    let component = |name: &str| parts.get(&k(name));
    if component("scheme")
        .is_some_and(|v| !matches!(v,Value::String(s) if s==b"http" || s==b"https"))
    {
        return Ok(fallback);
    }
    let host = component("host");
    if host.is_none()
        && ["scheme", "user", "pass", "port"]
            .iter()
            .any(|name| component(name).is_some())
    {
        return Ok(fallback);
    }
    for name in ["user", "pass", "host"] {
        if component(name)
            .is_some_and(|v| matches!(v,Value::String(s) if s.iter().any(|b|b":/?#@".contains(b))))
        {
            return Ok(fallback);
        }
    }
    if host.is_none()
        && component("path")
            .is_some_and(|v| matches!(v,Value::String(s) if !s.is_empty() && !s.starts_with(b"/")))
    {
        let path = ctx
            .request_uri
            .split(|b| *b == b'?')
            .next()
            .unwrap_or_default();
        let directory = path
            .iter()
            .rposition(|b| *b == b'/')
            .map_or(&b""[..], |i| &path[..i]);
        url = [directory, b"/", &url].concat();
    }
    let home = login::home_url(ctx, "")?;
    let homehost = wprs_formatting::url_parse::wp_parse_url(&home, 1);
    let mut hosts = PhpArray::new();
    hosts.insert(Key::Int(0), homehost.clone());
    let allowed = apply_filters(
        ctx,
        "allowed_redirect_hosts",
        Value::Array(hosts),
        &[host.cloned().unwrap_or(s(b""))],
    );
    let Value::Array(allowed) = allowed else {
        return Err("non-array allowed_redirect_hosts".into());
    };
    if let Some(host) = host {
        let same = allowed.iter().any(|(_, v)| v == host)
            || matches!((&homehost,host),(Value::String(home),Value::String(host)) if home.to_ascii_lowercase()==*host);
        if !same {
            return Ok(fallback);
        }
    }
    Ok(Some(url))
}

pub fn issue(
    ctx: &mut Ctx,
    user: &cookie::CookieUser,
    remember: bool,
    headers: &mut Vec<(String, String)>,
) -> Result<()> {
    let days = if remember { 14 } else { 2 };
    let lifetime = apply_filters(
        ctx,
        "auth_cookie_expiration",
        Value::Int(days * 86400),
        &[Value::Int(user.id as i64), Value::Bool(remember)],
    )
    .to_int();
    let expiration = ctx
        .now()
        .checked_add(lifetime)
        .ok_or("cookie expiration overflow")?;
    let expire = if remember {
        expiration
            .checked_add(43200)
            .ok_or("cookie expiry overflow")?
    } else {
        0
    };
    let site = bytes(option(ctx, "siteurl")?)?;
    let home = bytes(option(ctx, "home")?)?;
    let default_secure = ctx.is_ssl() || ctx.force_ssl_admin() || site.starts_with(b"https://");
    let secure = apply_filters(
        ctx,
        "secure_auth_cookie",
        Value::Bool(default_secure),
        &[Value::Int(user.id as i64)],
    )
    .to_bool();
    let default_logged_secure = secure && home.starts_with(b"https://");
    let logged_secure = apply_filters(
        ctx,
        "secure_logged_in_cookie",
        Value::Bool(default_logged_secure),
        &[Value::Int(user.id as i64), Value::Bool(secure)],
    )
    .to_bool();
    let auth_scheme = if secure { "secure_auth" } else { "auth" };
    let ip = ctx.request_ip.clone();
    let ua = ctx.user_agent.clone();
    ctx.query_rows("START TRANSACTION")
        .map_err(|e| e.to_string())?;
    let result = (|| {
        let token = wprs_auth::sessions::create(
            ctx,
            user.id,
            expiration,
            ip.as_deref().map(str::as_bytes),
            ua.as_deref(),
        )
        .map_err(|e| e.to_string())?;
        let auth = cookie::wp_generate_auth_cookie(ctx, user, expiration, auth_scheme, &token)
            .map_err(|e| e.to_string())?;
        let logged = cookie::wp_generate_auth_cookie(ctx, user, expiration, "logged_in", &token)
            .map_err(|e| e.to_string())?;
        for (hook, value, scheme) in [
            ("set_auth_cookie", &auth, auth_scheme),
            ("set_logged_in_cookie", &logged, "logged_in"),
        ] {
            do_action(
                ctx,
                hook,
                &[
                    s(value),
                    Value::Int(expire),
                    Value::Int(expiration),
                    Value::Int(user.id as i64),
                    s(scheme.as_bytes()),
                    s(&token),
                ],
            );
        }
        let send = apply_filters(
            ctx,
            "send_auth_cookies",
            Value::Bool(true),
            &[
                Value::Int(expire),
                Value::Int(expiration),
                Value::Int(user.id as i64),
                s(auth_scheme.as_bytes()),
                s(&token),
            ],
        )
        .to_bool();
        ctx.update_rows(
            "users",
            &[("user_activation_key", Field::text(b""))],
            &[("ID", Field::Int(user.id as i64))],
        )
        .map_err(|e| e.to_string())?;
        if !send {
            return Ok(Vec::new());
        }
        let path = |url: &[u8]| {
            let off = if url.starts_with(b"https://") {
                8
            } else if url.starts_with(b"http://") {
                7
            } else {
                0
            };
            let pos = url[off..]
                .iter()
                .position(|b| *b == b'/')
                .map_or(url.len(), |i| i + off);
            let tail = &url[pos..];
            if tail.ends_with(b"/") {
                tail.to_vec()
            } else {
                [tail, b"/"].concat()
            }
        };
        let (names, site_path, home_path, admin, plugins) = if ctx.is_multisite {
            // wp-includes/ms-default-constants.php::ms_cookie_constants()
            let net_url = crate::admin::multisite_ops::network_site_url(ctx, "");
            let names = cookie::CookieNames::new(net_url.trim_end_matches('/').as_bytes());
            let mut net_path = if ctx.network_path.starts_with('/') {
                ctx.network_path.clone()
            } else {
                format!("/{}", ctx.network_path)
            };
            if !net_path.ends_with('/') {
                net_path.push('/');
            }
            let sp = net_path.into_bytes();
            let site_url_path = path(&site);
            let admin = if !ctx.subdomain_install || site_url_path.as_slice() != b"/" {
                sp.clone()
            } else {
                [sp.as_slice(), b"wp-admin"].concat()
            };
            let plugins = [sp.as_slice(), b"wp-content/plugins"].concat();
            (names, sp.clone(), sp, admin, plugins)
        } else {
            let names = cookie::CookieNames::new(&site);
            let site_path = path(&site);
            let home_path = path(&home);
            let admin = [site_path.as_slice(), b"wp-admin"].concat();
            let plugins = [site_path.as_slice(), b"wp-content/plugins"].concat();
            (names, site_path, home_path, admin, plugins)
        };
        let auth_cookie_name = if secure {
            &names.secure_auth
        } else {
            &names.auth
        };
        let mut pairs = vec![
            (auth_cookie_name, &auth, plugins, secure),
            (auth_cookie_name, &auth, admin, secure),
            (&names.logged_in, &logged, home_path.clone(), logged_secure),
        ];
        if home_path != site_path {
            pairs.push((&names.logged_in, &logged, site_path, logged_secure));
        }
        let mut out = Vec::new();
        for (name, value, path, is_secure) in pairs {
            let value = std::str::from_utf8(value).map_err(|_| "non-UTF8 auth cookie")?;
            let mut header = format!("{name}={}", wprs_scripts::rawurlencode(value));
            if expire != 0 {
                let timestamp = u64::try_from(expire).map_err(|_| "past cookie expiration")?;
                let date = httpdate::fmt_http_date(
                    std::time::UNIX_EPOCH + std::time::Duration::from_secs(timestamp),
                );
                header.push_str(&format!(
                    "; expires={date}; Max-Age={}",
                    (expire - ctx.now()).max(0)
                ));
            }
            let secure_attr = if is_secure { "; Secure" } else { "" };
            header.push_str(&format!(
                "; path={}{secure_attr}; HttpOnly",
                String::from_utf8_lossy(&path)
            ));
            out.push(("Set-Cookie".into(), header));
        }
        Ok::<_, String>(out)
    })();
    match result {
        Ok(cookies) => {
            ctx.query_rows("COMMIT").map_err(|e| e.to_string())?;
            headers.extend(cookies);
            Ok(())
        }
        Err(error) => {
            let _ = ctx.query_rows("ROLLBACK");
            Err(error)
        }
    }
}
