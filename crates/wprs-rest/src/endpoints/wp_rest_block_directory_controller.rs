//! WP_REST_Block_Directory_Controller (`/wp/v2/block-directory/search`).
//!
//! The handler asks wordpress.org through plugins_api(). wprs has no
//! outbound HTTP client, and wprs never contacts wordpress.org: with
//! WP_HTTP_BLOCK_EXTERNAL (as the harness configures both sides),
//! WP_Http::block_request() refuses api.wordpress.org, so plugins_api()
//! returns `plugins_api_failed` and the controller adds status 500. Without
//! the block the request is refused as not implemented.
use crate::{
    Outcome, RestContext, RestError, RestResponse, assoc, require_unhooked, text, unsupported,
};
use wprs_php::{Key, PhpArray, Value};

pub(crate) const ROUTE: &str = "/wp/v2/block-directory/search";

const API_URL: &[u8] = b"https://api.wordpress.org/plugins/info/1.2/";

/// get_items.
fn get_items<C: RestContext>(ctx: &mut C, get: &PhpArray) -> Outcome {
    for hook in [
        "plugins_api_args",
        "plugins_api",
        "plugins_api_result",
        "pre_http_request",
        "http_request_args",
        "rest_block_directory_collection_params",
    ] {
        require_unhooked(ctx, hook)?;
    }
    if !(ctx.block_external_http() && crate::url_details::block_request(ctx, API_URL)?) {
        return unsupported("outbound HTTP requests (the block directory)");
    }
    // plugins_api(): per_page and locale defaults, then the failed request.
    let arg = |name: &[u8]| get.get(&Key::from_bytes(name.to_vec())).cloned();
    let Some(term) = arg(b"term") else {
        return unsupported("block directory search without a validated term");
    };
    // The registered defaults (10 and 1) when the request omits them.
    let per_page = arg(b"per_page").unwrap_or(Value::Int(10));
    let page = arg(b"page").unwrap_or(Value::Int(1));
    let user = wprs_auth::capabilities::CapabilityContext::current_user_id(ctx);
    let user = i64::try_from(user).map_err(|error| RestError::Unsupported(error.to_string()))?;
    let locale = crate::users::user_locale(ctx, user)?;
    let Value::Array(args) = assoc(vec![
        ("action", text(b"query_plugins")),
        (
            "request",
            assoc(vec![
                ("block", term),
                ("per_page", per_page),
                ("page", page),
                ("locale", Value::String(locale)),
                ("wp_version", text(b"7.1")),
            ]),
        ),
    ]) else {
        unreachable!()
    };
    let query = wprs_formatting::query_arg::build_query(&args)
        .map_err(|error| RestError::Unsupported(error.to_string()))?;
    let additional = [
        b"User has blocked requests through HTTP to the URL: http://api.wordpress.org/plugins/info/1.2/?".as_slice(),
        &query,
        b".",
    ]
    .concat();
    let mut response = RestResponse::new(assoc(vec![
        ("code", text(b"plugins_api_failed")),
        ("message", text(b"An unexpected error occurred. Something may be wrong with WordPress.org or this server&#8217;s configuration. If you continue to have problems, please try the <a href=\"https://wordpress.org/support/forums/\">support forums</a>.")),
        ("data", assoc(vec![("status", Value::Int(500))])),
        ("additional_data", crate::list(vec![Value::String(additional)])),
    ]));
    response.status = 500;
    Ok(Ok(response))
}

/// This module's REST handlers (see `crate::handlers`).
pub(crate) fn handlers<C: RestContext + 'static>() -> Vec<crate::handlers::Handler<C>> {
    use crate::handlers::{Handler, READABLE};
    vec![Handler::new(ROUTE, READABLE, |ctx, c| {
        get_items(ctx, c.args)
    })]
}
