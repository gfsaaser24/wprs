//! formatting.php::links_add_base_url, _links_add_base and
//! class-wp-http.php::WP_Http::make_absolute_url.
use crate::protocols::{self, ProtocolContext, ProtocolError};
use crate::url_parse::wp_parse_url;
use std::fmt;
use wprs_php::pcre::{PcreError, preg_replace, preg_replace_callback};
use wprs_php::{PhpArray, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkBaseError {
    Protocol(ProtocolError),
    Pcre(PcreError),
}
impl fmt::Display for LinkBaseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Protocol(error) => error.fmt(f),
            Self::Pcre(error) => error.fmt(f),
        }
    }
}
impl std::error::Error for LinkBaseError {}
impl From<ProtocolError> for LinkBaseError {
    fn from(error: ProtocolError) -> Self {
        Self::Protocol(error)
    }
}
impl From<PcreError> for LinkBaseError {
    fn from(error: PcreError) -> Self {
        Self::Pcre(error)
    }
}

fn is_php_empty(bytes: &[u8]) -> bool {
    bytes.is_empty() || bytes == b"0"
}

fn part_bytes<'a>(parts: &'a PhpArray, key: &[u8]) -> Option<&'a [u8]> {
    match parts.get_bytes(key) {
        Some(Value::String(bytes)) => Some(bytes.as_slice()),
        _ => None,
    }
}

fn part_port(parts: &PhpArray) -> Option<i64> {
    match parts.get_bytes(b"port") {
        Some(Value::Int(port)) => Some(*port),
        _ => None,
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// class-wp-http.php::WP_Http::make_absolute_url.
pub fn make_absolute_url(maybe_relative_path: &[u8], url: &[u8]) -> Vec<u8> {
    if is_php_empty(url) {
        return maybe_relative_path.to_vec();
    }
    let Value::Array(url_parts) = wp_parse_url(url, -1) else {
        return maybe_relative_path.to_vec();
    };
    if url_parts.is_empty() {
        return maybe_relative_path.to_vec();
    }
    let Value::Array(relative_url_parts) = wp_parse_url(maybe_relative_path, -1) else {
        return maybe_relative_path.to_vec();
    };
    if relative_url_parts.is_empty() {
        return maybe_relative_path.to_vec();
    }
    if part_bytes(&relative_url_parts, b"scheme").is_some_and(|s| !is_php_empty(s)) {
        return maybe_relative_path.to_vec();
    }

    let mut absolute_path = Vec::new();
    if let Some(scheme) = part_bytes(&url_parts, b"scheme") {
        absolute_path.extend_from_slice(scheme);
    }
    absolute_path.extend_from_slice(b"://");

    if let Some(host) = part_bytes(&relative_url_parts, b"host") {
        absolute_path.extend_from_slice(host);
        if let Some(port) = part_port(&relative_url_parts) {
            absolute_path.push(b':');
            absolute_path.extend_from_slice(port.to_string().as_bytes());
        }
    } else {
        if let Some(host) = part_bytes(&url_parts, b"host") {
            absolute_path.extend_from_slice(host);
        }
        if let Some(port) = part_port(&url_parts) {
            absolute_path.push(b':');
            absolute_path.extend_from_slice(port.to_string().as_bytes());
        }
    }

    let mut path = match part_bytes(&url_parts, b"path") {
        Some(p) if !is_php_empty(p) => p.to_vec(),
        _ => b"/".to_vec(),
    };

    if let Some(rel_path) = part_bytes(&relative_url_parts, b"path").filter(|p| !is_php_empty(p)) {
        if rel_path.first() == Some(&b'/') {
            path = rel_path.to_vec();
        } else {
            // substr( $path, 0, strrpos( $path, '/' ) + 1 ): when '/' is absent,
            // PHP evaluates `false + 1` as `1`.
            let keep = path
                .iter()
                .rposition(|&b| b == b'/')
                .map_or(1, |pos| pos + 1);
            path.truncate(keep.min(path.len()));
            path.extend_from_slice(rel_path);

            while find_subslice(&path, b"../").is_some_and(|pos| pos > 1) {
                let (next, count) =
                    preg_replace(b"![^/]+/\\.\\./!", b"", &path, None).expect("constant pattern");
                path = next;
                if count == 0 {
                    break;
                }
            }

            if path.starts_with(b"/../") {
                let mut rest = &path[1..];
                while let Some(tail) = rest.strip_prefix(b"../") {
                    rest = tail;
                }
                path = rest.to_vec();
            }
        }
    }

    if let Some(query) = part_bytes(&relative_url_parts, b"query").filter(|q| !is_php_empty(q)) {
        path.push(b'?');
        path.extend_from_slice(query);
    }
    if let Some(fragment) =
        part_bytes(&relative_url_parts, b"fragment").filter(|f| !is_php_empty(f))
    {
        path.push(b'#');
        path.extend_from_slice(fragment);
    }

    let trimmed = match path.iter().position(|&b| b != b'/') {
        Some(start) => &path[start..],
        None => b"",
    };
    absolute_path.push(b'/');
    absolute_path.extend_from_slice(trimmed);
    absolute_path
}

/// `#^(\w{1,20}):#` without `/u`: 1..=20 ASCII word bytes followed by `:`.
fn leading_protocol(url: &[u8]) -> Option<&[u8]> {
    let colon = url.iter().take(21).position(|&b| b == b':')?;
    if colon == 0 {
        return None;
    }
    let proto = &url[..colon];
    proto
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || *b == b'_')
        .then_some(proto)
}

/// formatting.php::_links_add_base( $m ): `attr`, `quote`, `url` are `$m[1]`,
/// `$m[2]`, `$m[3]` and `base` is the global `$_links_add_base`.
pub fn links_add_base<C: ProtocolContext>(
    ctx: &mut C,
    attr: &[u8],
    quote: &[u8],
    url: &[u8],
    base: &[u8],
) -> Result<Vec<u8>, ProtocolError> {
    let keep = match leading_protocol(url) {
        Some(proto) => {
            let allowed = protocols::allowed_protocols(ctx)?;
            allowed
                .iter()
                .any(|(_, value)| matches!(value, Value::String(p) if p.as_slice() == proto))
        }
        None => false,
    };
    let resolved = if keep {
        url.to_vec()
    } else {
        make_absolute_url(url, base)
    };
    let mut out = Vec::with_capacity(attr.len() + 1 + quote.len() * 2 + resolved.len());
    out.extend_from_slice(attr);
    out.push(b'=');
    out.extend_from_slice(quote);
    out.extend_from_slice(&resolved);
    out.extend_from_slice(quote);
    Ok(out)
}

/// formatting.php::links_add_base_url( $content, $base, $attrs = array( 'src', 'href' ) ).
pub fn links_add_base_url<C: ProtocolContext>(
    ctx: &mut C,
    content: &[u8],
    base: &[u8],
    attrs: &[Vec<u8>],
) -> Result<Vec<u8>, LinkBaseError> {
    let joined = attrs.join(&b'|');
    let mut pattern = Vec::with_capacity(joined.len() + 20);
    pattern.extend_from_slice(b"!(");
    pattern.extend_from_slice(&joined);
    pattern.extend_from_slice(b")=(['\"])(.+?)\\2!i");

    let mut error: Option<ProtocolError> = None;
    let (result, _) = preg_replace_callback(&pattern, content, None, |subject, groups, out| {
        if error.is_some() {
            return;
        }
        let slice = |idx: usize| -> &[u8] {
            groups
                .get(idx)
                .and_then(|span| *span)
                .map_or(b"", |(s, e)| &subject[s..e])
        };
        match links_add_base(ctx, slice(1), slice(2), slice(3), base) {
            Ok(replaced) => out.extend_from_slice(&replaced),
            Err(err) => error = Some(err),
        }
    })?;
    if let Some(err) = error {
        return Err(LinkBaseError::Protocol(err));
    }
    Ok(result)
}

/// wp-includes/formatting.php::sanitize_trackback_urls.
pub fn sanitize_trackback_urls<C: crate::url::UrlContext>(
    ctx: &mut C,
    to_ping: &[u8],
) -> Result<Value, ProtocolError> {
    let trimmed = wprs_php::functions::trim_default(to_ping);
    let mut sanitized: Vec<Vec<u8>> = Vec::new();
    for part in trimmed.split(|&b| matches!(b, b'\r' | b'\n' | b'\t' | b' ')) {
        if part.is_empty() {
            continue;
        }
        let has_http = (part.len() > 7 && part[..7].eq_ignore_ascii_case(b"http://"))
            || (part.len() > 8 && part[..8].eq_ignore_ascii_case(b"https://"));
        if !has_http {
            continue;
        }
        let cleaned = crate::url::sanitize_url(ctx, Value::String(part.to_vec()), Value::Null)?;
        match cleaned {
            Value::String(s) => sanitized.push(s),
            Value::Null | Value::Bool(false) => sanitized.push(Vec::new()),
            Value::Array(_) | Value::Object { .. } => {
                return Err(ProtocolError(
                    "non-scalar sanitize_url result in sanitize_trackback_urls",
                ));
            }
            scalar => sanitized.push(wprs_php::encode_stored(&scalar).expect("scalar encoding")),
        }
    }
    let joined = sanitized.join(&b'\n');
    Ok(wprs_hooks::apply_filters(
        ctx,
        "sanitize_trackback_urls",
        Value::String(joined),
        &[Value::String(to_ping.to_vec())],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absolute_url_edge_cases() {
        for (rel, base, expected) in [
            (
                "a/b",
                "http://example.com/dir/page.html",
                "http://example.com/dir/a/b",
            ),
            (
                "/a/b",
                "http://example.com/dir/page.html",
                "http://example.com/a/b",
            ),
            (
                "//cdn.test/x.js",
                "https://example.com/dir/",
                "https://cdn.test/x.js",
            ),
            (
                "0",
                "http://example.com/dir/page.html",
                "http://example.com/dir/page.html",
            ),
            (
                "?0",
                "http://example.com/dir/page.html",
                "http://example.com/dir/page.html",
            ),
            (
                "#0",
                "http://example.com/dir/page.html",
                "http://example.com/dir/page.html",
            ),
            (
                "../../../x",
                "http://example.com/a/b/c",
                "http://example.com/a/x",
            ),
            (
                ".../x",
                "http://example.com/a/b/c",
                "http://example.com/a/b/.../x",
            ),
            ("a/b", "foo", ":///fa/b"),
            ("///a/b", "http://example.com/x", "///a/b"),
        ] {
            assert_eq!(
                make_absolute_url(rel.as_bytes(), base.as_bytes()),
                expected.as_bytes(),
                "({rel}, {base})"
            );
        }
    }
}
