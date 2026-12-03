//! auth_redirect() for admin requests without a valid authentication cookie.
use crate::{Ctx, login};
use wprs_feeds::Response;
use wprs_hooks::apply_filters;
use wprs_php::Value;

fn text(value: &[u8]) -> Value {
    Value::String(value.to_vec())
}

/// auth_redirect() for a request without a valid `auth` cookie: the reauth
/// login redirect, after admin.php's checks have passed.
pub fn redirect(ctx: &mut Ctx) -> Result<Option<Response>, String> {
    if ctx
        .plugin_extensions
        .security_policy
        .as_ref()
        .is_some_and(|p| p.custom_login_slug.is_some())
    {
        return Ok(Some(Response {
            status: 404,
            headers: vec![
                ("Content-Type".into(), "text/html; charset=UTF-8".into()),
                (
                    "Cache-Control".into(),
                    "no-cache, must-revalidate, max-age=0, no-store, private".into(),
                ),
            ],
            body: b"<!doctype html><html><head><title>404 Not Found</title></head><body><h1>404 Not Found</h1></body></html>".to_vec(),
        }));
    }
    let headers = vec![
        ("Content-Type".into(), "text/html; charset=UTF-8".into()),
        ("Expires".into(), "Wed, 11 Jan 1984 05:00:00 GMT".into()),
        (
            "Cache-Control".into(),
            "no-cache, must-revalidate, max-age=0, no-store, private".into(),
        ),
    ];
    let host = ctx.request_host.clone();
    let uri = ctx.request_uri.clone();
    let secure = apply_filters(ctx, "secure_auth_redirect", Value::Bool(false), &[]).to_bool();
    if secure {
        return login::redirect(
            ctx,
            headers,
            [b"https://".as_slice(), &host, &uri].concat(),
            302,
        )
        .map(Some);
    }
    let scheme = apply_filters(ctx, "auth_redirect_scheme", text(b""), &[]);
    if !matches!(scheme,Value::String(ref scheme) if scheme.is_empty() || scheme == b"auth") {
        return Err("admin auth_redirect_scheme override".into());
    }
    let site_https = matches!(
        wprs_options::get(ctx, "siteurl", None),
        Ok(Value::String(ref u)) if u.starts_with(b"https://")
    );
    let req_scheme: &[u8] = if ctx.is_ssl() || ctx.force_ssl_admin() || site_https {
        b"https://"
    } else {
        b"http://"
    };
    let redirect = [req_scheme, &host, &uri].concat();
    let redirect = login::set_url_scheme(ctx, &redirect, None)?;
    let mut url = login::site_url(ctx, "wp-login.php", Some("login"))?;
    url = wprs_formatting::query_arg::add_query_arg(
        ctx,
        &[
            (
                b"redirect_to".to_vec(),
                text(&wprs_formatting::query_arg::urlencode(&redirect)),
            ),
            (b"reauth".to_vec(), text(b"1")),
        ],
        &url,
    )
    .map_err(|e| e.0.to_string())?;
    let url = match apply_filters(
        ctx,
        "login_url",
        text(&url),
        &[text(&redirect), Value::Bool(true)],
    ) {
        Value::String(url) => url,
        _ => return Err("non-string login_url result".into()),
    };
    login::redirect(ctx, headers, url, 302).map(Some)
}
