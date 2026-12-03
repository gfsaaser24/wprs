//! WordPress wp_parse_url, using byte parsing with PHP 8.3.20 semantics.
//! No WHATWG normalization, decoding, IDNA conversion or path rewriting occurs.
use wprs_php::{Key, PhpArray, Value};

#[derive(Default)]
struct Parts {
    scheme: Option<Vec<u8>>,
    host: Option<Vec<u8>>,
    port: Option<i64>,
    user: Option<Vec<u8>>,
    pass: Option<Vec<u8>>,
    path: Option<Vec<u8>>,
    query: Option<Vec<u8>>,
    fragment: Option<Vec<u8>>,
}
fn clean(bytes: &[u8]) -> Vec<u8> {
    bytes
        .iter()
        .map(|b| if b.is_ascii_control() { b'_' } else { *b })
        .collect()
}
fn path(bytes: &[u8], start: usize, mut parts: Parts) -> Parts {
    let mut end = bytes.len();
    if let Some(offset) = bytes[start..end].iter().position(|b| *b == b'#') {
        let at = start + offset;
        parts.fragment = Some(clean(&bytes[at + 1..end]));
        end = at;
    }
    if let Some(offset) = bytes[start..end].iter().position(|b| *b == b'?') {
        let at = start + offset;
        parts.query = Some(clean(&bytes[at + 1..end]));
        end = at;
    }
    if start < end || start == bytes.len() {
        parts.path = Some(clean(&bytes[start..end]));
    }
    parts
}
fn port_number(bytes: &[u8]) -> Option<i64> {
    // strtol's prefix conversion (including whitespace/sign and trailing text).
    let mut cursor = bytes
        .iter()
        .position(|b| !matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0b' | b'\x0c'))
        .unwrap_or(bytes.len());
    let negative = bytes.get(cursor) == Some(&b'-');
    if matches!(bytes.get(cursor), Some(b'+' | b'-')) {
        cursor += 1;
    }
    let start = cursor;
    let mut number = 0;
    while let Some(byte) = bytes.get(cursor).filter(|b| b.is_ascii_digit()) {
        number = number * 10 + i64::from(*byte - b'0');
        cursor += 1;
    }
    if cursor == start {
        return None;
    }
    let number = if negative { -number } else { number };
    (0..=65535).contains(&number).then_some(number)
}
fn authority(bytes: &[u8], mut start: usize, mut parts: Parts) -> Option<Parts> {
    let end = start
        + bytes[start..]
            .iter()
            .position(|b| matches!(b, b'/' | b'?' | b'#'))
            .unwrap_or(bytes.len() - start);
    if let Some(at) = bytes[start..end]
        .iter()
        .rposition(|b| *b == b'@')
        .map(|offset| start + offset)
    {
        if let Some(colon) = bytes[start..at]
            .iter()
            .position(|b| *b == b':')
            .map(|offset| start + offset)
        {
            parts.user = Some(clean(&bytes[start..colon]));
            parts.pass = Some(clean(&bytes[colon + 1..at]));
        } else {
            parts.user = Some(clean(&bytes[start..at]));
        }
        start = at + 1;
    }
    let colon = if bytes.get(start) == Some(&b'[') && end > start && bytes[end - 1] == b']' {
        None
    } else {
        bytes[start..end]
            .iter()
            .rposition(|b| *b == b':')
            .map(|offset| start + offset)
    };
    let host_end = colon.unwrap_or(end);
    if let Some(colon) = colon
        && parts.port.unwrap_or(0) == 0
    {
        let port = &bytes[colon + 1..end];
        if port.len() > 5 {
            return None;
        }
        if !port.is_empty() {
            parts.port = Some(port_number(port)?);
        }
    }
    if host_end <= start {
        return None;
    }
    parts.host = Some(clean(&bytes[start..host_end]));
    Some(if end == bytes.len() {
        parts
    } else {
        path(bytes, end, parts)
    })
}
fn port_or_path(bytes: &[u8], colon: usize, mut parts: Parts) -> Option<Parts> {
    let start = colon + 1;
    let digits = bytes[start..]
        .iter()
        .take(6)
        .take_while(|b| b.is_ascii_digit())
        .count();
    let end = start + digits;
    if (1..6).contains(&digits) && (end == bytes.len() || bytes[end] == b'/') {
        parts.port = Some(port_number(&bytes[start..end])?);
        authority(bytes, if bytes.starts_with(b"//") { 2 } else { 0 }, parts)
    } else if digits == 0 && end == bytes.len() {
        None
    } else if bytes.starts_with(b"//") {
        authority(bytes, 2, parts)
    } else {
        Some(path(bytes, 0, parts))
    }
}
fn parse(bytes: &[u8]) -> Option<Parts> {
    let mut parts = Parts::default();
    let Some(colon) = bytes.iter().position(|b| *b == b':') else {
        return if bytes.starts_with(b"//") {
            authority(bytes, 2, parts)
        } else {
            Some(path(bytes, 0, parts))
        };
    };
    if colon == 0 {
        return port_or_path(bytes, colon, parts);
    }
    if !bytes[..colon]
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    {
        let first_delimiter = bytes
            .iter()
            .position(|b| matches!(b, b'?' | b'#'))
            .unwrap_or(bytes.len());
        return if colon + 1 < bytes.len() && colon < first_delimiter {
            port_or_path(bytes, colon, parts)
        } else if bytes.starts_with(b"//") {
            authority(bytes, 2, parts)
        } else {
            Some(path(bytes, 0, parts))
        };
    }
    if colon + 1 == bytes.len() {
        parts.scheme = Some(clean(&bytes[..colon]));
        return Some(parts);
    }
    if bytes[colon + 1] != b'/' {
        let digits = bytes[colon + 1..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count();
        let end = colon + 1 + digits;
        if (end == bytes.len() || bytes[end] == b'/') && digits < 6 {
            return port_or_path(bytes, colon, parts);
        }
        parts.scheme = Some(clean(&bytes[..colon]));
        return Some(path(bytes, colon + 1, parts));
    }
    parts.scheme = Some(clean(&bytes[..colon]));
    if bytes.get(colon + 2) != Some(&b'/') {
        return Some(path(bytes, colon + 1, parts));
    }
    let mut start = colon + 3;
    if bytes[..colon].eq_ignore_ascii_case(b"file") && bytes.get(start) == Some(&b'/') {
        if bytes.get(colon + 5) == Some(&b':') {
            start += 1;
        }
        return Some(path(bytes, start, parts));
    }
    authority(bytes, start, parts)
}
impl Parts {
    fn into_array(self) -> PhpArray {
        let mut array = PhpArray::new();
        for (name, value) in [
            ("scheme", self.scheme.map(Value::String)),
            ("host", self.host.map(Value::String)),
            ("port", self.port.map(Value::Int)),
            ("user", self.user.map(Value::String)),
            ("pass", self.pass.map(Value::String)),
            ("path", self.path.map(Value::String)),
            ("query", self.query.map(Value::String)),
            ("fragment", self.fragment.map(Value::String)),
        ] {
            if let Some(value) = value {
                array.insert(Key::String(name.as_bytes().to_vec()), value);
            }
        }
        array
    }
}

/// PHP's own `parse_url( $url )` with no component: the ordered parts, or false
/// when the parser fails.
pub fn php_parse_url(url: &[u8]) -> Value {
    match parse(url) {
        Some(parts) => Value::Array(parts.into_array()),
        None => Value::Bool(false),
    }
}

/// http.php::wp_parse_url. Component -1 returns the ordered parts; invalid
/// component numbers return null. Parser failure returns false for every mode.
pub fn wp_parse_url(url: &[u8], component: i64) -> Value {
    let leading_pair = url.starts_with(b"//");
    let leading_slash = url.starts_with(b"/");
    let augmented = if leading_pair {
        [b"placeholder:".as_slice(), url].concat()
    } else if leading_slash {
        [b"placeholder://placeholder".as_slice(), url].concat()
    } else {
        url.to_vec()
    };
    let Some(parts) = parse(&augmented) else {
        return Value::Bool(false);
    };
    let mut parts = parts.into_array();
    if leading_slash {
        parts.remove(&Key::String(b"scheme".to_vec()));
    }
    if leading_slash && !leading_pair {
        parts.remove(&Key::String(b"host".to_vec()));
    }
    if component == -1 {
        return Value::Array(parts);
    }
    let keys = [
        "scheme", "host", "port", "user", "pass", "path", "query", "fragment",
    ];
    let Some(key) = usize::try_from(component).ok().and_then(|i| keys.get(i)) else {
        return Value::Null;
    };
    parts
        .iter()
        .find(|(k, _)| **k == Key::String(key.as_bytes().to_vec()))
        .map_or(Value::Null, |(_, value)| value.clone())
}
