//! Hook dispatchers for `class-wp-http-curl.php`, `class-wp-http-streams.php`,
//! `class-wp-http-requests-hooks.php`, `class-wp-http-encoding.php`, and
//! `class-wp-feed-cache-transient.php`.

use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn s(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

/// `WP_Http_Curl::test()` `use_curl_transport` filter.
pub fn use_curl_transport<C: HookContext>(ctx: &mut C, args: &PhpArray) -> bool {
    apply_filters(
        ctx,
        "use_curl_transport",
        Value::Bool(true),
        &[Value::Array(args.clone())],
    )
    .to_bool()
}

/// `WP_Http_Streams::test()` `use_streams_transport` filter.
pub fn use_streams_transport<C: HookContext>(ctx: &mut C, args: &PhpArray) -> bool {
    apply_filters(
        ctx,
        "use_streams_transport",
        Value::Bool(true),
        &[Value::Array(args.clone())],
    )
    .to_bool()
}

/// `WP_Http_Curl::request()` / `WP_Http_Streams::request()` SSL verification
/// filter (`https_local_ssl_verify` when `is_local`, else `https_ssl_verify`).
pub fn filter_https_ssl_verify<C: HookContext>(
    ctx: &mut C,
    is_local: bool,
    ssl_verify: bool,
    url: &str,
) -> bool {
    let hook = if is_local {
        "https_local_ssl_verify"
    } else {
        "https_ssl_verify"
    };
    apply_filters(ctx, hook, Value::Bool(ssl_verify), &[text(url)]).to_bool()
}

/// `WP_Http_Curl::request()` & `WP_HTTP_Requests_Hooks::dispatch()` `http_api_curl` action.
pub fn dispatch_http_api_curl<C: HookContext>(
    ctx: &mut C,
    handle: Value,
    parsed_args: &PhpArray,
    url: &str,
) {
    do_action(
        ctx,
        "http_api_curl",
        &[handle, Value::Array(parsed_args.clone()), text(url)],
    );
}

/// `WP_Http_Encoding::accept_encoding()` `wp_http_accept_encoding` filter.
pub fn wp_http_accept_encoding<C: HookContext>(
    ctx: &mut C,
    url: &str,
    args: &PhpArray,
) -> Vec<String> {
    let mut default = PhpArray::new();
    default.insert(Key::Int(0), text("deflate;q=1.0"));
    default.insert(Key::Int(1), text("compress;q=0.5"));
    default.insert(Key::Int(2), text("gzip;q=0.5"));
    let filtered = apply_filters(
        ctx,
        "wp_http_accept_encoding",
        Value::Array(default),
        &[text(url), Value::Array(args.clone())],
    );
    match filtered {
        Value::Array(a) => a.iter().map(|(_, v)| s(v)).collect(),
        _ => Vec::new(),
    }
}

/// `WP_Feed_Cache_Transient::__construct()` `wp_feed_cache_transient_lifetime` filter.
pub fn wp_feed_cache_transient_lifetime<C: HookContext>(
    ctx: &mut C,
    lifetime: i64,
    name: &str,
) -> i64 {
    apply_filters(
        ctx,
        "wp_feed_cache_transient_lifetime",
        Value::Int(lifetime),
        &[text(name)],
    )
    .to_int()
}
