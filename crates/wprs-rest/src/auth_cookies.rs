//! The auth-cookie refresh at the end of wp_update_user() when the signed-in
//! user changes their own password: wp_clear_auth_cookie() followed by
//! wp_set_auth_cookie() with the session token of the current logged-in
//! cookie (so no new session is created). The result is the `Set-Cookie`
//! header values PHP's setcookie() would have queued, in order.
use crate::{RestContext, RestError, string_of, unsupported};
use wprs_auth::cookie::{CookieNames, CookieUser, wp_generate_auth_cookie, wp_parse_auth_cookie};
use wprs_hooks::{apply_filters, do_action};
use wprs_php::Value;

const DAY: i64 = 86_400;
const YEAR: i64 = 31_536_000;

fn url_path(url: &[u8]) -> Vec<u8> {
    let off = if url.starts_with(b"https://") {
        8
    } else if url.starts_with(b"http://") {
        7
    } else {
        0
    };
    let rest = url.get(off..).unwrap_or_default();
    let start = rest
        .iter()
        .position(|b| *b == b'/')
        .map_or(url.len(), |i| i + off);
    let tail = &url[start..];
    if tail.ends_with(b"/") {
        tail.to_vec()
    } else {
        [tail, b"/"].concat()
    }
}

fn encode(value: &str) -> String {
    String::from_utf8_lossy(&wprs_formatting::query_arg::rawurlencode(value.as_bytes()))
        .into_owned()
}

fn s(text: &[u8]) -> Value {
    Value::String(text.to_vec())
}

/// The `Set-Cookie` headers of wp_update_user()'s cookie refresh for
/// `user_id`, who must be the current user.
pub fn refresh<C: RestContext>(ctx: &mut C, user_id: u64) -> Result<Vec<String>, RestError> {
    let site = string_of(wprs_options::get(ctx, "siteurl", None)?, "siteurl")?;
    let home = string_of(wprs_options::get(ctx, "home", None)?, "home")?;
    let is_http = |u: &[u8]| u.starts_with(b"http://") || u.starts_with(b"https://");
    if !is_http(&site) || !is_http(&home) {
        return unsupported("auth cookies for a non-http(s) site URL");
    }
    let names = CookieNames::new(&site);
    let logged_in = ctx.cookie(names.logged_in.as_bytes()).map(<[u8]>::to_vec);
    let parsed = logged_in
        .as_deref()
        .and_then(|cookie| wp_parse_auth_cookie(cookie, "logged_in"));
    let default_life = apply_filters(
        ctx,
        "auth_cookie_expiration",
        Value::Int(2 * DAY),
        &[Value::Int(user_id as i64), Value::Bool(false)],
    )
    .to_int();
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    let site_path = url_path(&site);
    let home_path = url_path(&home);
    let mut out = Vec::new();

    // wp_clear_auth_cookie().
    do_action(ctx, "clear_auth_cookie", &[]);
    if apply_filters(
        ctx,
        "send_auth_cookies",
        Value::Bool(true),
        &[Value::Int(0), Value::Int(0), Value::Int(0), s(b""), s(b"")],
    )
    .to_bool()
    {
        let admin = [site_path.as_slice(), b"wp-admin"].concat();
        let plugins = [site_path.as_slice(), b"wp-content/plugins"].concat();
        let settings = format!("wp-settings-{user_id}");
        let settings_time = format!("wp-settings-time-{user_id}");
        let user_cookie = format!("wordpressuser_{}", names.hash);
        let pass_cookie = format!("wordpresspass_{}", names.hash);
        let postpass = format!("wp-postpass_{}", names.hash);
        let pairs = [
            (names.auth.as_str(), &admin),
            (names.secure_auth.as_str(), &admin),
            (names.auth.as_str(), &plugins),
            (names.secure_auth.as_str(), &plugins),
            (names.logged_in.as_str(), &home_path),
            (names.logged_in.as_str(), &site_path),
            (settings.as_str(), &site_path),
            (settings_time.as_str(), &site_path),
            (names.auth.as_str(), &home_path),
            (names.auth.as_str(), &site_path),
            (names.secure_auth.as_str(), &home_path),
            (names.secure_auth.as_str(), &site_path),
            (user_cookie.as_str(), &home_path),
            (pass_cookie.as_str(), &home_path),
            (user_cookie.as_str(), &site_path),
            (pass_cookie.as_str(), &site_path),
            (postpass.as_str(), &home_path),
        ];
        let expires = httpdate::fmt_http_date(
            std::time::UNIX_EPOCH
                + std::time::Duration::from_secs(
                    u64::try_from(now - YEAR)
                        .map_err(|_| RestError::Unsupported("clock".into()))?,
                ),
        );
        for (name, path) in pairs {
            out.push(format!(
                "{name}=%20; expires={expires}; Max-Age=0; path={}",
                String::from_utf8_lossy(path)
            ));
        }
    }

    // wp_set_auth_cookie( $user_id, $remember, '', $token ).
    let Some(parsed) = parsed else {
        return unsupported("password change without a parsable logged-in cookie");
    };
    let token = parsed.token.clone();
    if token.is_empty() {
        return unsupported("password change without a session token");
    }
    let cookie_expiration = std::str::from_utf8(&parsed.expiration)
        .ok()
        .and_then(|text| text.parse::<i64>().ok())
        .unwrap_or(0);
    let remember = cookie_expiration - now > default_life;
    let days = if remember { 14 } else { 2 };
    let lifetime = apply_filters(
        ctx,
        "auth_cookie_expiration",
        Value::Int(days * DAY),
        &[Value::Int(user_id as i64), Value::Bool(remember)],
    )
    .to_int();
    let expiration = now
        .checked_add(lifetime)
        .ok_or_else(|| RestError::Unsupported("cookie expiration overflow".into()))?;
    let expire = if remember { expiration + 43_200 } else { 0 };
    let default_secure = ctx.is_ssl() || site.starts_with(b"https://");
    let secure = apply_filters(
        ctx,
        "secure_auth_cookie",
        Value::Bool(default_secure),
        &[Value::Int(user_id as i64)],
    )
    .to_bool();
    let default_logged_secure = secure && home.starts_with(b"https://");
    let logged_secure = apply_filters(
        ctx,
        "secure_logged_in_cookie",
        Value::Bool(default_logged_secure),
        &[Value::Int(user_id as i64), Value::Bool(secure)],
    )
    .to_bool();
    let auth_scheme = if secure { "secure_auth" } else { "auth" };
    let prefix = ctx.table_prefix();
    let rows = wprs_query::QueryContext::query_rows(
        ctx,
        &format!("SELECT user_login, user_pass FROM {prefix}users WHERE ID = {user_id} LIMIT 1"),
    )
    .map_err(|_| RestError::Database)?;
    let row = rows.into_iter().next().ok_or(RestError::Database)?;
    let column = |name: &str| {
        row.iter()
            .find(|(column, _)| column == name)
            .and_then(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let user = CookieUser {
        id: user_id,
        login: column("user_login"),
        pass: column("user_pass"),
    };
    let auth = wp_generate_auth_cookie(ctx, &user, expiration, auth_scheme, &token)
        .map_err(|e| RestError::Unsupported(e.to_string()))?;
    let logged = wp_generate_auth_cookie(ctx, &user, expiration, "logged_in", &token)
        .map_err(|e| RestError::Unsupported(e.to_string()))?;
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
                Value::Int(user_id as i64),
                s(scheme.as_bytes()),
                s(&token),
            ],
        );
    }
    if !apply_filters(
        ctx,
        "send_auth_cookies",
        Value::Bool(true),
        &[
            Value::Int(expire),
            Value::Int(expiration),
            Value::Int(user_id as i64),
            s(auth_scheme.as_bytes()),
            s(&token),
        ],
    )
    .to_bool()
    {
        return Ok(out);
    }
    let admin = [site_path.as_slice(), b"wp-admin"].concat();
    let plugins = [site_path.as_slice(), b"wp-content/plugins"].concat();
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
    for (name, value, path, is_secure) in pairs {
        let value = std::str::from_utf8(value)
            .map_err(|_| RestError::Unsupported("non-UTF8 auth cookie".into()))?;
        let mut header = format!("{name}={}", encode(value));
        if expire != 0 {
            let timestamp = u64::try_from(expire)
                .map_err(|_| RestError::Unsupported("past cookie expiration".into()))?;
            let date = httpdate::fmt_http_date(
                std::time::UNIX_EPOCH + std::time::Duration::from_secs(timestamp),
            );
            header.push_str(&format!(
                "; expires={date}; Max-Age={}",
                (expire - now).max(0)
            ));
        }
        let secure_attr = if is_secure { "; Secure" } else { "" };
        header.push_str(&format!(
            "; path={}{secure_attr}; HttpOnly",
            String::from_utf8_lossy(&path)
        ));
        out.push(header);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::url_path;

    #[test]
    fn url_path_handles_http_and_https_root_and_subpath() {
        assert_eq!(url_path(b"http://example.com"), b"/");
        assert_eq!(url_path(b"https://example.com"), b"/");
        assert_eq!(url_path(b"https://example.com/"), b"/");
        assert_eq!(url_path(b"https://example.com/blog"), b"/blog/");
        assert_eq!(url_path(b"https://example.com/blog/"), b"/blog/");
        assert_eq!(url_path(b"http://127.0.0.1:8080/sub"), b"/sub/");
    }
}
