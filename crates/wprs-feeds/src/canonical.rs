//! canonical.php::redirect_canonical, the plain-permalink front-page trailing
//! slash branch. Resource/query canonicalization remains unfinished.
use crate::{FeedContext, FeedError, Response, unsupported};
use wprs_hooks::apply_filters;
use wprs_php::Value;

fn text(bytes: &[u8]) -> Value {
    Value::String(bytes.to_vec())
}
fn bytes(value: Value) -> Result<Vec<u8>, FeedError> {
    match value {
        Value::String(bytes) => Ok(bytes),
        Value::Bool(false) | Value::Null => Ok(Vec::new()),
        _ => unsupported("canonical URL string coercion"),
    }
}
/// canonical.php::redirect_canonical when the main query is the posts front page
/// on plain permalinks, with no query arguments. Literal extensionless paths
/// reach that query even when they are not the home path. WordPress also treats
/// /robots.txt this way when no rewrite rules exist; it is not a robots request.
pub fn plain_front_page<C: FeedContext>(
    ctx: &mut C,
    path: &str,
) -> Result<Option<Response>, FeedError> {
    if path.ends_with('/')
        || path == "/index.php"
        || path.starts_with("/wp-")
        || (path.contains('.') && path != "/robots.txt")
        || !path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.'))
    {
        return Ok(None);
    }
    let home = bytes(wprs_options::get(ctx, "home", None)?)?;
    let scheme: &[u8] = if home.starts_with(b"https://") {
        b"https://"
    } else if home.starts_with(b"http://") {
        b"http://"
    } else {
        return unsupported("canonical front-page redirects on other schemes");
    };
    let parsed = wprs_formatting::url_parse::wp_parse_url(&home, -1);
    let Value::Array(parts) = parsed else {
        return unsupported("canonical home URL parsing");
    };
    let field = |name: &[u8]| match parts.get(&wprs_php::Key::from_bytes(name.to_vec())) {
        Some(Value::String(bytes)) => bytes.clone(),
        Some(Value::Int(n)) => n.to_string().into_bytes(),
        _ => Vec::new(),
    };
    let host = field(b"host");
    if host.is_empty() {
        return unsupported("canonical home host");
    }
    let mut origin = [scheme, &host].concat();
    let port = field(b"port");
    if !port.is_empty() {
        origin.push(b':');
        origin.extend(port);
    }
    // These supported paths need only the source's front-page slash. Paths with
    // punctuation cleanup, slash collapsing or index removal remain explicit gaps.
    if path.contains("//") || path.contains("/index.php/") {
        return unsupported("canonical path normalization");
    }
    let request_host = ctx.request_host();
    if request_host.is_empty() {
        return unsupported("canonical request without Host");
    }
    let requested = [b"http://".as_slice(), &request_host, &ctx.request_uri()].concat();
    let computed_target = [origin.as_slice(), path.as_bytes(), b"/"].concat();
    if !computed_target.is_ascii() {
        return unsupported("canonical redirect URL encoding");
    }
    let target = computed_target.clone();
    let target = bytes(apply_filters(
        ctx,
        "redirect_canonical",
        text(&target),
        &[text(&requested)],
    ))?;
    if target.is_empty() || target == requested {
        return Ok(None);
    }
    // A custom target needs the recursive canonical-chain check before redirect.
    if target != computed_target {
        return unsupported("filtered canonical redirect chain");
    }
    let location = bytes(apply_filters(
        ctx,
        "wp_redirect",
        text(&target),
        &[Value::Int(301)],
    ))?;
    let status = apply_filters(
        ctx,
        "wp_redirect_status",
        Value::Int(301),
        &[text(&location)],
    )
    .to_int();
    if location.is_empty() || location == b"0" {
        return Ok(None);
    }
    if !(300..400).contains(&status) {
        return unsupported("invalid redirect status");
    }
    if location != target {
        return unsupported("filtered redirect location sanitization");
    }
    let content_type = bytes(wprs_options::get(ctx, "html_type", None)?)?;
    let charset = bytes(wprs_options::get(ctx, "blog_charset", None)?)?;
    let mut headers = vec![
        (
            "Content-Type".into(),
            format!(
                "{}; charset={}",
                String::from_utf8_lossy(&content_type),
                String::from_utf8_lossy(&charset)
            ),
        ),
        (
            "Location".into(),
            String::from_utf8_lossy(&location).into_owned(),
        ),
    ];
    let by = apply_filters(
        ctx,
        "x_redirect_by",
        text(b"WordPress"),
        &[Value::Int(status), text(&location)],
    );
    if let Value::String(by) = by {
        headers.push((
            "X-Redirect-By".into(),
            String::from_utf8_lossy(&by).into_owned(),
        ));
    }
    Ok(Some(Response {
        status: status as u16,
        headers,
        body: Vec::new(),
    }))
}
