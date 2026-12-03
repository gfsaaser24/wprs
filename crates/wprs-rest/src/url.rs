//! URL builders used by REST responses: functions.php::add_query_arg,
//! build_query/_http_build_query, urlencode_deep and rest-api.php::get_rest_url.
use crate::{RestContext, RestError, text, unsupported};
use wprs_hooks::apply_filters;
use wprs_php::{PhpArray, Value};

pub use wprs_formatting::query_arg::{rawurlencode, replace_all, urlencode};

/// formatting.php::urlencode_deep for a flat array of scalars.
pub fn urlencode_flat(array: &PhpArray) -> Result<PhpArray, RestError> {
    wprs_formatting::query_arg::urlencode_flat(array)
        .map_err(|e| RestError::Unsupported(e.0.into()))
}

/// functions.php::add_query_arg with an explicit URL.
pub fn add_query_arg<C: RestContext>(
    ctx: &mut C,
    args: &[(Vec<u8>, Value)],
    uri: &[u8],
) -> Result<Vec<u8>, RestError> {
    wprs_formatting::query_arg::add_query_arg(ctx, args, uri)
        .map_err(|e| RestError::Unsupported(e.0.into()))
}

/// rest-api.php::get_rest_url(null, $path, 'rest') on plain permalinks over HTTP.
pub fn rest_url<C: RestContext>(ctx: &mut C, path: &[u8]) -> Result<Vec<u8>, RestError> {
    let path = if path.is_empty() {
        b"/".as_slice()
    } else {
        path
    };
    let start = path.iter().position(|c| *c != b'/').unwrap_or(path.len());
    let mut normalized = Vec::with_capacity(1 + path.len() - start);
    normalized.push(b'/');
    normalized.extend_from_slice(&path[start..]);
    if wprs_options::get(ctx, "permalink_structure", None)?.to_bool() {
        return Ok(wprs_feeds::permalinks::rest_url(
            ctx,
            &String::from_utf8_lossy(&normalized),
        )?);
    }
    let mut url = wprs_feeds::links::home_url(ctx, b"", text(b"rest"))?;
    while matches!(url.last(), Some(b'/' | b'\\')) {
        url.pop();
    }
    url.push(b'/');
    if !url.ends_with(b"index.php") {
        url.extend_from_slice(b"index.php");
    }
    let url = if !url.contains(&b'?')
        && !url.contains(&b'#')
        && (url.starts_with(b"http://") || url.starts_with(b"https://"))
        && !normalized.contains(&b'=')
        && !normalized.contains(&b'?')
        && !ctx.hooks().has("wp_parse_str", None, None).to_bool()
    {
        url.extend_from_slice(b"?rest_route=");
        url.extend_from_slice(&normalized);
        url
    } else {
        add_query_arg(ctx, &[(b"rest_route".to_vec(), text(&normalized))], &url)?
    };
    if !ctx.hooks().observes_filter("rest_url") {
        ctx.hooks().record_unobserved_filter("rest_url");
        return Ok(url);
    }
    match apply_filters(
        ctx,
        "rest_url",
        Value::String(url),
        &[Value::String(normalized), Value::Null, text(b"rest")],
    ) {
        Value::String(s) => Ok(s),
        _ => unsupported("non-string rest_url filter result"),
    }
}
