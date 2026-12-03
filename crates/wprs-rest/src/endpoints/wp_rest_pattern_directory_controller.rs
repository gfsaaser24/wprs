//! `WP_REST_Pattern_Directory_Controller` (`GET /wp/v2/pattern-directory/patterns`).
//!
//! Port of `wp-includes/rest-api/endpoints/class-wp-rest-pattern-directory-controller.php`.
//! Reads the network-wide site transient (`wp_remote_block_patterns_<md5>`) first.
//! On a cache miss, builds the `https://api.wordpress.org/patterns/1.0/?...` URL:
//! when `WP_HTTP_BLOCK_EXTERNAL` blocks `api.wordpress.org` (as in offline runs),
//! caches and returns the exact `http_request_not_executed` 500 `WP_Error` response;
//! without the block, refuses as `Unsupported` (wprs never contacts wordpress.org).

use crate::{
    Outcome, RestContext, RestError, RestResponse, assoc, list, require_unhooked, text, unsupported,
};
use wprs_php::{Key, PhpArray, Value};

pub(crate) const ROUTE: &str = "/wp/v2/pattern-directory/patterns";

const VALID_QUERY_ARGS: &[&str] = &[
    "offset", "order", "orderby", "page", "per_page", "search", "slug",
];

fn k(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn is_php_falsy(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Bool(b) => !*b,
        Value::Int(i) => *i == 0,
        Value::Float(f) => *f == 0.0,
        Value::String(b) => b.is_empty() || b == b"0",
        Value::Array(a) => a.iter().next().is_none(),
        Value::Object { .. } => false,
    }
}

fn val_as_absint(v: &Value) -> i64 {
    let n = match v {
        Value::Int(i) => *i,
        Value::Float(f) => *f as i64,
        Value::Bool(b) => i64::from(*b),
        Value::String(b) => {
            let s = String::from_utf8_lossy(b);
            let t = s.trim_start();
            let mut end = 0;
            for (i, ch) in t.char_indices() {
                if (i == 0 && (ch == '+' || ch == '-')) || ch.is_ascii_digit() {
                    end = i + ch.len_utf8();
                } else {
                    break;
                }
            }
            t[..end].parse::<i64>().unwrap_or(0)
        }
        _ => 0,
    };
    n.unsigned_abs() as i64
}

fn wp_parse_list_strings(v: &Value) -> Vec<Vec<u8>> {
    match v {
        Value::Array(a) => a.iter().map(|(_, item)| item.to_string_bytes()).collect(),
        Value::String(b) => {
            let s = String::from_utf8_lossy(b);
            s.split(|c: char| c == ',' || c.is_ascii_whitespace())
                .filter(|part| !part.is_empty())
                .map(|part| part.as_bytes().to_vec())
                .collect()
        }
        _ => Vec::new(),
    }
}

/// Builds `$query_args` for `WP_REST_Pattern_Directory_Controller::get_items()`.
pub fn build_query_args(args: &PhpArray, locale: &[u8], wp_version: &str) -> PhpArray {
    // WP_REST_Request::get_params() seeds route defaults first (page, per_page,
    // order, orderby), then overlays supplied parameters (updating existing keys
    // in place and appending new ones).
    let mut merged = PhpArray::new();
    merged.insert(k("page"), Value::Int(1));
    merged.insert(k("per_page"), Value::Int(100));
    merged.insert(k("order"), text(b"desc"));
    merged.insert(k("orderby"), text(b"date"));
    for (key, val) in args.iter() {
        merged.insert(key.clone(), val.clone());
    }

    // array_intersect_key( $merged, $valid_query_args ) preserving $merged key order.
    let mut query_args = PhpArray::new();
    for (key, val) in merged.iter() {
        let Key::String(kb) = key else { continue };
        if VALID_QUERY_ARGS
            .iter()
            .any(|v| v.as_bytes() == kb.as_slice())
        {
            query_args.insert(key.clone(), val.clone());
        }
    }

    query_args.insert(k("locale"), Value::String(locale.to_vec()));
    query_args.insert(k("wp-version"), text(wp_version.as_bytes()));
    if let Some(cat) = args.get(&k("category")) {
        query_args.insert(k("pattern-categories"), cat.clone());
    }
    if let Some(kw) = args.get(&k("keyword")) {
        query_args.insert(k("pattern-keywords"), kw.clone());
    }

    // array_filter( $query_args )
    let mut filtered = PhpArray::new();
    for (key, val) in query_args.iter() {
        if !is_php_falsy(val) {
            filtered.insert(key.clone(), val.clone());
        }
    }
    filtered
}

/// `WP_REST_Pattern_Directory_Controller::get_transient_key( $query_args )`.
pub fn get_transient_key(query_args: &PhpArray) -> String {
    let mut normalized = query_args.clone();
    if let Some(slug_val) = normalized.get(&k("slug")).cloned() {
        let mut list_items = wp_parse_list_strings(&slug_val);
        if list_items.is_empty() {
            normalized.remove(&k("slug"));
        } else {
            list_items.sort();
            let mut arr = PhpArray::new();
            for (i, item) in list_items.into_iter().enumerate() {
                arr.insert(Key::Int(i as i64), Value::String(item));
            }
            normalized.insert(k("slug"), Value::Array(arr));
        }
    }
    let ser = wprs_php::storage::php_serialize(&Value::Array(normalized)).unwrap_or_default();
    format!(
        "wp_remote_block_patterns_{}",
        wprs_php::functions::md5_hex(&ser)
    )
}

/// Builds the WordPress.org Patterns API URL (`https://api.wordpress.org/patterns/1.0/?...`).
pub fn build_api_url(query_args: &PhpArray) -> Result<String, RestError> {
    let qs = wprs_formatting::query_arg::build_query(query_args)
        .map_err(|e| RestError::Unsupported(e.to_string()))?;
    let mut url = b"https://api.wordpress.org/patterns/1.0/?".to_vec();
    url.extend_from_slice(&qs);
    Ok(String::from_utf8_lossy(&url).into_owned())
}

fn cached_object(value: &Value) -> Option<(&[u8], &PhpArray)> {
    match value {
        Value::Object { class, properties } => Some((class.as_bytes(), properties)),
        // Structured options store PHP objects as class and property maps.
        Value::Array(map) => {
            let Value::String(class) = map.get_bytes(b"__php_class")? else {
                return None;
            };
            let Value::Array(properties) = map.get_bytes(b"__php_properties")? else {
                return None;
            };
            (map.iter().count() == 2).then_some((class, properties))
        }
        _ => None,
    }
}

fn obj_or_arr_get<'a>(value: &'a Value, field: &str) -> Option<&'a Value> {
    if let Some((_, properties)) = cached_object(value) {
        return properties.get_bytes(field.as_bytes());
    }
    let Value::Array(array) = value else {
        return None;
    };
    array.get_bytes(field.as_bytes())
}

fn prepare_item_for_response<C: RestContext>(
    ctx: &mut C,
    raw_pattern: &Value,
) -> Result<Value, RestError> {
    let id = obj_or_arr_get(raw_pattern, "id").map_or(0, val_as_absint);
    let raw_title = obj_or_arr_get(raw_pattern, "title")
        .and_then(|t| obj_or_arr_get(t, "rendered"))
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let title = wprs_formatting::text::sanitize_text_field(ctx, Value::String(raw_title))
        .map_err(|e| RestError::Unsupported(format!("{e:?}")))?;

    let raw_content = obj_or_arr_get(raw_pattern, "pattern_content")
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let content = wprs_theme::classic::general::wp_kses_post(ctx, &raw_content)
        .map_err(|e| RestError::Unsupported(format!("{e:?}")))?;

    let mut categories = Vec::new();
    if let Some(Value::Array(cats)) = obj_or_arr_get(raw_pattern, "category_slugs") {
        for (_, c) in cats.iter() {
            let slug =
                wprs_formatting::slug::sanitize_title::<C, ()>(ctx, &c.to_string_bytes(), b"")
                    .map_err(|e| RestError::Unsupported(format!("{e:?}")))?;
            categories.push(Value::String(slug));
        }
    }

    let raw_meta = obj_or_arr_get(raw_pattern, "meta");
    let raw_kw = raw_meta
        .and_then(|m| obj_or_arr_get(m, "wpop_keywords"))
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let mut keywords = Vec::new();
    for part in raw_kw.split(|&b| b == b',') {
        let s = wprs_formatting::text::sanitize_text_field(ctx, Value::String(part.to_vec()))
            .map_err(|e| RestError::Unsupported(format!("{e:?}")))?;
        keywords.push(s);
    }

    let raw_desc = raw_meta
        .and_then(|m| obj_or_arr_get(m, "wpop_description"))
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let description = wprs_formatting::text::sanitize_text_field(ctx, Value::String(raw_desc))
        .map_err(|e| RestError::Unsupported(format!("{e:?}")))?;

    let viewport_width = raw_meta
        .and_then(|m| obj_or_arr_get(m, "wpop_viewport_width"))
        .map_or(0, val_as_absint);

    let mut block_types = Vec::new();
    if let Some(Value::Array(bts)) = raw_meta.and_then(|m| obj_or_arr_get(m, "wpop_block_types")) {
        for (_, bt) in bts.iter() {
            let s = wprs_formatting::text::sanitize_text_field(
                ctx,
                Value::String(bt.to_string_bytes()),
            )
            .map_err(|e| RestError::Unsupported(format!("{e:?}")))?;
            block_types.push(s);
        }
    }

    Ok(assoc(vec![
        ("id", Value::Int(id)),
        ("title", title),
        ("content", Value::String(content)),
        ("categories", list(categories)),
        ("keywords", list(keywords)),
        ("description", description),
        ("viewport_width", Value::Int(viewport_width)),
        ("block_types", list(block_types)),
    ]))
}

/// `WP_REST_Pattern_Directory_Controller::get_items( $request )`.
fn get_items<C: RestContext>(ctx: &mut C, c: &crate::handlers::Call<'_>) -> Outcome {
    for hook in [
        "rest_pattern_directory_collection_params",
        "rest_prepare_block_pattern",
        "pre_http_request",
        "http_request_args",
    ] {
        require_unhooked(ctx, hook)?;
    }

    let user = wprs_auth::capabilities::CapabilityContext::current_user_id(ctx);
    let user = i64::try_from(user).map_err(|e| RestError::Unsupported(e.to_string()))?;
    let locale = crate::users::user_locale(ctx, user)?;
    let wp_version = ctx.wp_version().to_string();

    let query_args = build_query_args(c.args, &locale, &wp_version);
    let transient_key = get_transient_key(&query_args);

    let cached = wprs_options::site_transients::get(ctx, &transient_key)?;
    if let Some((b"WP_Error", properties)) = cached_object(&cached) {
        return Ok(Ok(wp_error_object_to_response(properties)));
    }
    if let Value::Array(ref raw_patterns) = cached
        && raw_patterns.iter().next().is_some()
    {
        if c.head {
            return Ok(Ok(RestResponse::new(Value::Array(PhpArray::new()))));
        }
        let mut out = Vec::new();
        for (_, item) in raw_patterns.iter() {
            out.push(prepare_item_for_response(ctx, item)?);
        }
        return Ok(Ok(RestResponse::new(list(out))));
    }

    let api_url = build_api_url(&query_args)?;
    if !(ctx.block_external_http() && crate::url_details::block_request(ctx, api_url.as_bytes())?) {
        return unsupported("outbound HTTP requests (the pattern directory)");
    }

    let message = format!("User has blocked requests through HTTP to the URL: {api_url}.");

    // Store a PHP-compatible WP_Error object in the site transient for 5 seconds,
    // matching `set_site_transient( $transient_key, $raw_patterns, 5 )`.
    let mut errors = PhpArray::new();
    let mut msg_list = PhpArray::new();
    msg_list.insert(Key::Int(0), Value::String(message.as_bytes().to_vec()));
    errors.insert(k("http_request_not_executed"), Value::Array(msg_list));
    let mut err_props = PhpArray::new();
    err_props.insert(k("errors"), Value::Array(errors));
    err_props.insert(k("error_data"), Value::Array(PhpArray::new()));
    err_props.insert(k("\0*\0additional_data"), Value::Array(PhpArray::new()));
    let wp_err_val = Value::Object {
        class: "WP_Error".to_string(),
        properties: err_props,
    };
    let _ = wprs_options::site_transients::set(ctx, &transient_key, wp_err_val, &Value::Int(5))?;

    let mut response = RestResponse::new(assoc(vec![
        ("code", text(b"http_request_not_executed")),
        ("message", Value::String(message.into_bytes())),
        ("data", assoc(vec![("status", Value::Int(500))])),
    ]));
    response.status = 500;
    Ok(Ok(response))
}

fn wp_error_object_to_response(properties: &PhpArray) -> RestResponse {
    let (code, message) = properties
        .get(&k("errors"))
        .and_then(|v| match v {
            Value::Array(errs) => errs.iter().next().map(|(ek, ev)| {
                let code_b = match ek {
                    Key::String(b) => b.clone(),
                    Key::Int(i) => i.to_string().into_bytes(),
                };
                let msg_b = match ev {
                    Value::Array(msgs) => msgs
                        .iter()
                        .next()
                        .map(|(_, mv)| mv.to_string_bytes())
                        .unwrap_or_default(),
                    other => other.to_string_bytes(),
                };
                (code_b, msg_b)
            }),
            _ => None,
        })
        .unwrap_or_else(|| (b"http_request_not_executed".to_vec(), Vec::new()));

    let mut response = RestResponse::new(assoc(vec![
        ("code", Value::String(code)),
        ("message", Value::String(message)),
        ("data", assoc(vec![("status", Value::Int(500))])),
    ]));
    response.status = 500;
    response
}

/// This module's REST handlers (see `crate::handlers`).
pub(crate) fn handlers<C: RestContext + 'static>() -> Vec<crate::handlers::Handler<C>> {
    use crate::handlers::{Handler, READABLE};
    vec![Handler::new(ROUTE, READABLE, |ctx, c| get_items(ctx, c))]
}
