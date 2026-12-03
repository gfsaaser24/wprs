//! link-template.php and rest-api.php URL paths used by public core responses.
//! These paths operate on the ordinary single-site HTTP request context.
use crate::{FeedContext, FeedError, unsupported};
use wprs_hooks::apply_filters;
use wprs_php::Value;

fn text(bytes: &[u8]) -> Value {
    Value::String(bytes.to_vec())
}
fn bytes(value: Value) -> Result<Vec<u8>, FeedError> {
    match value {
        Value::String(bytes) => Ok(bytes),
        Value::Bool(false) | Value::Null => Ok(Vec::new()),
        _ => unsupported("URL filter string coercion"),
    }
}
/// link-template.php::set_url_scheme for an absolute HTTP(S) URL. Request TLS
/// detection and explicit scheme overrides belong to the front-controller context.
fn scheme<C: FeedContext>(
    ctx: &mut C,
    url: Vec<u8>,
    effective: &[u8],
    original: Value,
) -> Result<Vec<u8>, FeedError> {
    let url = wprs_formatting::protocols::trim(&url);
    let Some(end) = url.windows(3).position(|p| p == b"://") else {
        return unsupported("relative configured site URLs");
    };
    if !url[..end]
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || *b == b'_')
    {
        return unsupported("configured URL scheme");
    }
    let url = [effective, b"://", &url[end + 3..]].concat();
    if !ctx.hooks().observes_filter("set_url_scheme") {
        ctx.hooks().record_unobserved_filter("set_url_scheme");
        return Ok(url);
    }
    bytes(apply_filters(
        ctx,
        "set_url_scheme",
        Value::String(url),
        &[text(effective), original],
    ))
}
/// link-template.php::get_home_url, with the configured scheme on an HTTP request.
pub fn home_url<C: FeedContext>(
    ctx: &mut C,
    path: &[u8],
    original: Value,
) -> Result<Vec<u8>, FeedError> {
    let configured = bytes(wprs_options::get(ctx, "home", None)?)?;
    let mut url = if (configured.starts_with(b"http://") || configured.starts_with(b"https://"))
        && configured.last().is_none_or(|&b| b > b' ')
        && !ctx.hooks().observes_filter("set_url_scheme")
    {
        ctx.hooks().record_unobserved_filter("set_url_scheme");
        configured
    } else {
        let effective = match wprs_formatting::url_parse::wp_parse_url(&configured, 0) {
            Value::String(s) if s == b"https" => b"https".as_slice(),
            _ => b"http".as_slice(),
        };
        scheme(ctx, configured, effective, text(effective))?
    };
    if !path.is_empty() && path != b"0" {
        url.push(b'/');
        url.extend_from_slice(
            path.iter()
                .position(|b| *b != b'/')
                .map_or(&[][..], |start| &path[start..]),
        );
    }
    if !ctx.hooks().observes_filter("home_url") {
        ctx.hooks().record_unobserved_filter("home_url");
        return Ok(url);
    }
    bytes(apply_filters(
        ctx,
        "home_url",
        Value::String(url),
        &[text(path), original, Value::Null],
    ))
}
/// rest-api.php::get_rest_url and rest_output_link_header, plain-permalink,
/// non-singular resource branch.
pub fn rest_link_header<C: FeedContext>(
    ctx: &mut C,
) -> Result<Option<(String, String)>, FeedError> {
    if wprs_options::get(ctx, "permalink_structure", None)?.to_bool() {
        let url = crate::permalinks::rest_url(ctx, "/")?;
        let url = bytes(
            wprs_formatting::url::sanitize_url(ctx, text(&url), Value::Null)
                .map_err(|error| FeedError::Unsupported(error.to_string()))?,
        )?;
        return Ok(Some((
            "Link".into(),
            format!(
                "<{}>; rel=\"https://api.w.org/\"",
                String::from_utf8_lossy(&url)
            ),
        )));
    }
    let mut url = home_url(ctx, b"", text(b"rest"))?;
    while matches!(url.last(), Some(b'/' | b'\\')) {
        url.pop();
    }
    url.extend_from_slice(b"/index.php?rest_route=/");
    let url = bytes(apply_filters(
        ctx,
        "rest_url",
        text(&url),
        &[text(b"/"), Value::Null, text(b"rest")],
    ))?;
    if url.is_empty() || url == b"0" {
        return Ok(None);
    }
    let url = bytes(
        wprs_formatting::url::sanitize_url(ctx, text(&url), Value::Null)
            .map_err(|error| FeedError::Unsupported(error.to_string()))?,
    )?;
    Ok(Some((
        "Link".into(),
        format!(
            "<{}>; rel=\"https://api.w.org/\"",
            String::from_utf8_lossy(&url)
        ),
    )))
}
/// link-template.php::get_admin_url for robots directives. The ordinary default
/// admin scheme follows the configured HTTPS site URL; explicit FORCE_SSL_ADMIN
/// policy and request TLS adapters remain to be integrated with the front end.
pub fn admin_url<C: FeedContext>(ctx: &mut C, path: &[u8]) -> Result<Vec<u8>, FeedError> {
    let configured = bytes(wprs_options::get(ctx, "siteurl", None)?)?;
    let effective = if configured.starts_with(b"https://") {
        b"https".as_slice()
    } else {
        b"http".as_slice()
    };
    let mut url = scheme(ctx, configured, effective, text(b"admin"))?;
    url.extend_from_slice(b"/wp-admin/");
    let url = bytes(apply_filters(
        ctx,
        "site_url",
        text(&url),
        &[text(b"wp-admin/"), text(b"admin"), Value::Null],
    ))?;
    let mut url = url;
    if !path.is_empty() && path != b"0" {
        url.extend_from_slice(
            path.iter()
                .position(|b| *b != b'/')
                .map_or(&[][..], |start| &path[start..]),
        );
    }
    bytes(apply_filters(
        ctx,
        "admin_url",
        text(&url),
        &[text(path), Value::Null, text(b"admin")],
    ))
}
