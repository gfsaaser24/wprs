//! wp_redirect() for the URL redirect_canonical (redirect.rs) chose.
use crate::ThemeError;
use wprs_feeds::Response;
use wprs_hooks::apply_filters;
use wprs_php::Value;
use wprs_query::wp_query::WpQuery;

fn text(value: &[u8]) -> Value {
    Value::String(value.to_vec())
}
fn string(value: Value) -> Result<Vec<u8>, ThemeError> {
    match value {
        Value::String(s) => Ok(s),
        Value::Bool(false) | Value::Null => Ok(Vec::new()),
        _ => Err(ThemeError::Unsupported(
            "canonical filter string coercion".into(),
        )),
    }
}
/// wp_redirect() with status 301 after redirect_canonical chose `target`.
pub fn redirect_response<C: crate::ThemeContext>(
    ctx: &mut C,
    main: &WpQuery,
    target: &[u8],
) -> Result<Option<Response>, ThemeError> {
    let location = string(apply_filters(
        ctx,
        "wp_redirect",
        text(target),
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
    if !(300..400).contains(&status)
        || location != target
        || location.iter().any(|b| matches!(b, b'\r' | b'\n' | 0))
        || !sanitize_redirect_keeps(&location)
    {
        return Err(ThemeError::Unsupported(
            "filtered redirect sanitization/status".into(),
        ));
    }
    // WP::send_headers ran before template_redirect: a feed request already
    // carries the feed Content-Type, Last-Modified and ETag.
    let mut headers: Vec<(String, String)> =
        match wprs_feeds::rss2::send_headers_feed(ctx, &main.vars)
            .map_err(|error| ThemeError::Unsupported(error.to_string()))?
        {
            Some(feed_headers) => feed_headers,
            None => {
                let charset = string(wprs_options::get(ctx, "blog_charset", None)?)?;
                let mime = string(wprs_options::get(ctx, "html_type", None)?)?;
                vec![(
                    "Content-Type".into(),
                    format!(
                        "{}; charset={}",
                        String::from_utf8_lossy(&mime),
                        String::from_utf8_lossy(&charset)
                    ),
                )]
            }
        };
    // WP::send_headers ran before template_redirect: nocache for the 404s
    // WP::handle_404 sent, for logged-in viewers and for a singular post that
    // has a password.
    let protected_singular = main.flags.is_singular
        && !main.flags.is_404
        && main
            .posts
            .first()
            .is_some_and(|post| !wprs_feeds::content::field(post, "post_password").is_empty());
    if ctx.theme_state().sent_404 || ctx.current_user_id() != 0 || protected_singular {
        headers.push(("Expires".into(), "Wed, 11 Jan 1984 05:00:00 GMT".into()));
        headers.push((
            "Cache-Control".into(),
            "no-cache, must-revalidate, max-age=0, no-store, private".into(),
        ));
    }
    headers.push((
        "Location".into(),
        String::from_utf8_lossy(&location).into_owned(),
    ));
    if let Value::String(by) = apply_filters(
        ctx,
        "x_redirect_by",
        text(b"WordPress"),
        &[Value::Int(status), text(&location)],
    ) {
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

/// Whether pluggable.php::wp_sanitize_redirect returns `location` unchanged:
/// no spaces or UTF-8 to encode, nothing outside
/// `[a-z0-9-~+_.?#=&;,/:%!*\[\]()@]` (case-insensitive), and no %0D/%0A.
fn sanitize_redirect_keeps(location: &[u8]) -> bool {
    location.iter().all(|b| {
        b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'-' | b'~'
                    | b'+'
                    | b'_'
                    | b'.'
                    | b'?'
                    | b'#'
                    | b'='
                    | b'&'
                    | b';'
                    | b','
                    | b'/'
                    | b':'
                    | b'%'
                    | b'!'
                    | b'*'
                    | b'['
                    | b']'
                    | b'('
                    | b')'
                    | b'@'
            )
    }) && !location
        .windows(3)
        .any(|w| w[0] == b'%' && w[1] == b'0' && matches!(w[2], b'd' | b'D' | b'a' | b'A'))
}
