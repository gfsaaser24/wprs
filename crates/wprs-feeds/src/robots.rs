//! functions.php::do_robots and the sitemap declaration registered by
//! WP_Sitemaps::init. Response output is owned by the current request.
use crate::{FeedContext, FeedError, Response, links, unsupported};
use std::sync::Arc;
use wprs_hooks::{Callback, apply_filters, do_action};
use wprs_php::Value;

fn text(bytes: &[u8]) -> Value {
    Value::String(bytes.to_vec())
}
fn string(value: Value) -> Result<Vec<u8>, FeedError> {
    match value {
        Value::String(bytes) => Ok(bytes),
        _ => unsupported("robots filter output coercion"),
    }
}
/// class-wp-sitemaps.php::WP_Sitemaps::sitemaps_enabled.
pub fn sitemaps_enabled<C: FeedContext>(ctx: &mut C) -> Result<bool, FeedError> {
    let public = wprs_options::get(ctx, "blog_public", None)?.to_bool();
    Ok(apply_filters(ctx, "wp_sitemaps_enabled", Value::Bool(public), &[]).to_bool())
}
/// class-wp-sitemaps-index.php::WP_Sitemaps_Index::get_index_url.
pub fn index_url<C: FeedContext>(ctx: &mut C) -> Result<Vec<u8>, FeedError> {
    let pretty = wprs_options::get(ctx, "permalink_structure", None)?.to_bool();
    links::home_url(
        ctx,
        if pretty {
            b"/wp-sitemap.xml"
        } else {
            b"/?sitemap=index"
        },
        Value::Null,
    )
}
/// class-wp-sitemaps.php::WP_Sitemaps::add_robots, including the independent
/// public-site check after the callback was registered during init.
pub fn add_robots<C: FeedContext>(
    ctx: &mut C,
    mut output: Vec<u8>,
    public: bool,
) -> Result<Vec<u8>, FeedError> {
    if public {
        let url = index_url(ctx)?;
        let url = crate::content::esc_url(ctx, &url)?;
        output.extend_from_slice(b"\nSitemap: ");
        output.extend(url);
        output.push(b'\n');
    }
    Ok(output)
}
/// class-wp-sitemaps.php::WP_Sitemaps::init callback registration. Provider and
/// sitemap XML routing are separate pending paths; the robots callback is enabled
/// at the source's priority zero only for enabled sitemaps.
pub fn init<C: FeedContext + 'static>(ctx: &mut C) -> Result<(), FeedError> {
    if sitemaps_enabled(ctx)? {
        ctx.hooks().add(
            "robots_txt",
            "WP_Sitemaps::add_robots",
            0,
            Callback {
                accepted_args: 2,
                function: Arc::new(|ctx, args| {
                    let result = match args {
                        [Value::String(output), public] => {
                            add_robots(ctx, output.clone(), public.to_bool())
                        }
                        _ => unsupported("robots callback arguments"),
                    };
                    match result {
                        Ok(output) => text(&output),
                        Err(error) => {
                            if ctx.feed_state().error.is_none() {
                                ctx.feed_state().error = Some(error);
                            }
                            ctx.hooks().abort();
                            Value::Null
                        }
                    }
                }),
            },
        );
    }
    Ok(())
}
fn admin_path<C: FeedContext>(ctx: &mut C, path: &[u8]) -> Result<Vec<u8>, FeedError> {
    let url = links::admin_url(ctx, path)?;
    match wprs_formatting::url_parse::wp_parse_url(&url, 5) {
        Value::String(path) => Ok(path),
        Value::Null | Value::Bool(false) => Ok(Vec::new()),
        _ => unsupported("robots admin URL path"),
    }
}
/// functions.php::do_robots and the normal non-singular response headers.
pub fn serve<C: FeedContext>(ctx: &mut C) -> Result<Response, FeedError> {
    let mut headers = Vec::new();
    if let Some(header) = links::rest_link_header(ctx)? {
        headers.push(header);
    }
    do_action(ctx, "do_robots", &[]);
    do_action(ctx, "do_robotstxt", &[]);
    let public = wprs_options::get(ctx, "blog_public", None)?.to_bool();
    let mut output = b"User-agent: *\nDisallow: ".to_vec();
    output.extend(admin_path(ctx, b"")?);
    output.extend_from_slice(b"\nAllow: ");
    output.extend(admin_path(ctx, b"admin-ajax.php")?);
    output.push(b'\n');
    let filtered = apply_filters(ctx, "robots_txt", text(&output), &[Value::Bool(public)]);
    if let Some(error) = ctx.feed_state().error.take() {
        ctx.hooks().resume();
        return Err(error);
    }
    let body = string(filtered)?;
    headers.push(("Content-Type".into(), "text/plain; charset=utf-8".into()));
    Ok(Response {
        status: 200,
        headers,
        body,
    })
}

/// `wp-includes/template-loader.php`: `do_action( 'do_favicon' )`.
pub fn dispatch_do_favicon<C: wprs_hooks::HookContext>(ctx: &mut C) {
    do_action(ctx, "do_favicon", &[]);
}
