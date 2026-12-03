//! WordPress URL escaping over PHP byte strings, using the current protocol list.
use crate::{
    entities::{EntityTables, normalize_entities},
    protocols::{self, ProtocolContext, ProtocolError},
    url_parse::wp_parse_url,
};
use wprs_hooks::apply_filters;
use wprs_php::{Key, Value, encode_stored};

pub trait UrlContext: ProtocolContext {
    fn url_entity_tables(&self) -> &EntityTables;
}
fn string(value: &Value) -> Result<Vec<u8>, ProtocolError> {
    match value {
        Value::String(bytes) => Ok(bytes.clone()),
        Value::Null | Value::Array(_) | Value::Object { .. } => {
            Err(ProtocolError("URL string-coercion diagnostic adapter"))
        }
        scalar => Ok(encode_stored(scalar).expect("scalar encoding")),
    }
}
fn php_file(value: &[u8]) -> bool {
    let end = value
        .iter()
        .position(|b| !b.is_ascii_alphanumeric() && *b != b'-')
        .unwrap_or(value.len());
    end > 0
        && value[end..]
            .get(..4)
            .is_some_and(|v| v.eq_ignore_ascii_case(b".php"))
}
/// formatting.php::esc_url. Filter results retain their original PHP value type.
pub fn esc_url<C: UrlContext>(
    ctx: &mut C,
    original: Value,
    protocols: Value,
    context: Value,
) -> Result<Value, ProtocolError> {
    if original == Value::String(Vec::new()) {
        return Ok(original);
    }
    // Zero-alloc fast path for clean http(s):// URLs with default protocols and
    // unobserved filters.
    if let Value::String(ref bytes) = original
        && matches!(protocols, Value::Null)
        && (bytes.starts_with(b"http://") || bytes.starts_with(b"https://"))
        && bytes.iter().all(|&b| {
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
                        | b'!'
                        | b','
                        | b'/'
                        | b':'
                        | b'@'
                        | b'$'
                        | b'|'
                        | b'*'
                        | b'('
                        | b')'
                )
        })
        && ctx.protocol_state().is_default()
        && !ctx.hooks().observes_filter("kses_allowed_protocols")
        && !ctx.hooks().observes_filter("clean_url")
    {
        if ctx.hooks().did_action("wp_loaded") == 0 {
            ctx.hooks()
                .record_unobserved_filter("kses_allowed_protocols");
        }
        ctx.hooks().record_unobserved_filter("clean_url");
        return Ok(original);
    }
    let input = string(&original)?;
    let start = input
        .iter()
        .position(|b| !matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0 | 11))
        .unwrap_or(input.len());
    let trimmed = &input[start..];
    let mut url = if trimmed.contains(&b' ') {
        protocols::replace_all(trimmed, b" ", b"%20")
    } else {
        trimmed.to_vec()
    };
    url.retain(|b| {
        b.is_ascii_alphanumeric() || *b >= 128 || b"-~+_.?#=!&;,/:%@$|*'()[]".contains(b)
    });
    if url.is_empty() {
        return Ok(Value::String(url));
    }
    if url.contains(&b'%')
        && !url
            .get(..7)
            .is_some_and(|v| v.eq_ignore_ascii_case(b"mailto:"))
    {
        url = protocols::deep_replace(
            &[
                b"%0d".to_vec(),
                b"%0a".to_vec(),
                b"%0D".to_vec(),
                b"%0A".to_vec(),
            ],
            &url,
        );
    }
    if wprs_php::contains_bytes(&url, b";//") {
        url = protocols::replace_all(&url, b";//", b"://");
    }
    if !url.contains(&b':') && !matches!(url.first(), Some(b'/' | b'#' | b'?')) && !php_file(&url) {
        let https = matches!(&protocols, Value::Array(a) if a.iter().next().is_some_and(|(_,v)| *v == Value::String(b"https".to_vec())));
        url = [
            if https {
                b"https://".as_slice()
            } else {
                b"http://"
            },
            &url,
        ]
        .concat();
    }
    if matches!(&context, Value::String(s) if s == b"display") {
        if url.contains(&b'&') {
            url = normalize_entities(&url, b"html", ctx.url_entity_tables());
            url = protocols::replace_all(&url, b"&amp;", b"&#038;");
        }
        if url.contains(&b'\'') {
            url = protocols::replace_all(&url, b"'", b"&#039;");
        }
    }
    if url.contains(&b'[') || url.contains(&b']') {
        let parts = wp_parse_url(&url, -1);
        let part = |name: &str| -> Option<Vec<u8>> {
            let Value::Array(parts) = &parts else {
                return None;
            };
            parts
                .iter()
                .find(|(key, _)| **key == Key::String(name.as_bytes().to_vec()))
                .and_then(|(_, v)| string(v).ok())
        };
        let mut front = if let Some(scheme) = part("scheme") {
            [scheme.as_slice(), b"://"].concat()
        } else if url.starts_with(b"/") {
            b"//".to_vec()
        } else {
            Vec::new()
        };
        let user = part("user");
        let pass = part("pass");
        if let Some(user) = &user {
            front.extend(user);
        }
        if let Some(pass) = &pass {
            front.push(b':');
            front.extend(pass);
        }
        if user.is_some() || pass.is_some() {
            front.push(b'@');
        }
        if let Some(host) = part("host") {
            front.extend(host);
        }
        if let Some(port) = part("port") {
            front.push(b':');
            front.extend(port);
        }
        let dirty = protocols::replace_all(&url, &front, b"");
        let clean =
            protocols::replace_all(&protocols::replace_all(&dirty, b"[", b"%5B"), b"]", b"%5D");
        url = protocols::replace_all(&url, &dirty, &clean);
    }
    if !url.starts_with(b"/") {
        let allowed = match &protocols {
            Value::Array(array) => array,
            _ => protocols::allowed_protocols_ref(ctx)?,
        };
        let good = protocols::bad_protocol(&url, allowed)?;
        if !good.eq_ignore_ascii_case(&url) {
            return Ok(Value::String(Vec::new()));
        }
        url = good;
    }
    if !ctx.hooks().observes_filter("clean_url") {
        ctx.hooks().record_unobserved_filter("clean_url");
        return Ok(Value::String(url));
    }
    Ok(apply_filters(
        ctx,
        "clean_url",
        Value::String(url),
        &[original, context],
    ))
}
pub fn sanitize_url<C: UrlContext>(
    ctx: &mut C,
    url: Value,
    protocols: Value,
) -> Result<Value, ProtocolError> {
    esc_url(ctx, url, protocols, Value::String(b"db".to_vec()))
}
pub fn esc_url_raw<C: UrlContext>(
    ctx: &mut C,
    url: Value,
    protocols: Value,
) -> Result<Value, ProtocolError> {
    sanitize_url(ctx, url, protocols)
}
