//! Source-backed KSES URL protocol helpers. Filtered state belongs to the
//! caller's request context. Diagnostic-dependent coercions fail explicitly.
use std::{collections::HashSet, error::Error, fmt, sync::LazyLock};
use wprs_hooks::{HookContext, apply_filters};
use wprs_php::{Key, PhpArray, Value, encode_stored};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtocolError(pub &'static str);
impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Protocol helper is not implemented: {}", self.0)
    }
}
impl Error for ProtocolError {}
#[derive(Default)]
pub struct ProtocolState {
    filtered: Option<PhpArray>,
}
impl ProtocolState {
    pub(crate) fn is_default(&self) -> bool {
        self.filtered.is_none()
    }
}
pub trait ProtocolContext: HookContext {
    fn protocol_state(&mut self) -> &mut ProtocolState;
}
static DEFAULT_PROTOCOLS: LazyLock<PhpArray> = LazyLock::new(|| {
    let mut array = PhpArray::new();
    for (index, protocol) in [
        "http", "https", "ftp", "ftps", "mailto", "news", "irc", "irc6", "ircs", "gopher", "nntp",
        "feed", "telnet", "mms", "rtsp", "sms", "svn", "tel", "fax", "xmpp", "webcal", "urn",
    ]
    .into_iter()
    .enumerate()
    {
        array.insert(
            Key::Int(index as i64),
            Value::String(protocol.as_bytes().to_vec()),
        );
    }
    array
});
fn unique_key(value: &Value) -> Result<Vec<u8>, ProtocolError> {
    match value {
        Value::String(bytes) => Ok(bytes.clone()),
        Value::Null => Ok(Vec::new()),
        Value::Array(_) | Value::Object { .. } => Err(ProtocolError(
            "array/object string-coercion diagnostic adapter",
        )),
        scalar => Ok(encode_stored(scalar).expect("scalar encoding")),
    }
}
pub(super) fn lower_protocol(value: &Value) -> Result<Vec<u8>, ProtocolError> {
    if matches!(value, Value::Null) {
        return Err(ProtocolError(
            "null-to-strtolower deprecation diagnostic adapter",
        ));
    }
    Ok(unique_key(value)?.to_ascii_lowercase())
}
/// functions.php::wp_allowed_protocols, including array casts, string uniqueness,
/// retained keys and cessation of filtering after wp_loaded has fired.
pub fn allowed_protocols<C: ProtocolContext>(ctx: &mut C) -> Result<PhpArray, ProtocolError> {
    allowed_protocols_ref(ctx).cloned()
}

pub(super) fn allowed_protocols_ref<C: ProtocolContext>(
    ctx: &mut C,
) -> Result<&PhpArray, ProtocolError> {
    const FILTER: &str = "kses_allowed_protocols";
    let state = ctx.protocol_state();
    if state.filtered.as_ref().is_some_and(PhpArray::is_empty) {
        state.filtered = None;
    }
    if ctx.hooks().did_action("wp_loaded") == 0 {
        if ctx.hooks().observes_filter(FILTER) {
            let current = ctx
                .protocol_state()
                .filtered
                .as_ref()
                .unwrap_or(&DEFAULT_PROTOCOLS)
                .clone();
            let filtered = apply_filters(ctx, FILTER, Value::Array(current), &[]);
            ctx.protocol_state().filtered = Some(unique_protocols(filtered)?);
        } else {
            ctx.hooks().record_unobserved_filter(FILTER);
        }
    }
    Ok(ctx
        .protocol_state()
        .filtered
        .as_ref()
        .unwrap_or(&DEFAULT_PROTOCOLS))
}

fn unique_protocols(filtered: Value) -> Result<PhpArray, ProtocolError> {
    let cast = match filtered {
        Value::Array(array)
        | Value::Object {
            properties: array, ..
        } => array,
        Value::Null => PhpArray::new(),
        scalar => {
            let mut array = PhpArray::new();
            array.insert(Key::Int(0), scalar);
            array
        }
    };
    let mut seen = HashSet::new();
    let mut unique = PhpArray::new();
    for (key, value) in cast.iter() {
        if seen.insert(unique_key(value)?) {
            unique.insert(key.clone(), value.clone());
        }
    }
    Ok(unique)
}

pub(super) fn replace_all(input: &[u8], search: &[u8], replacement: &[u8]) -> Vec<u8> {
    if search.is_empty() {
        return input.to_vec();
    }
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        if input[i..].starts_with(search) {
            out.extend(replacement);
            i += search.len();
        } else {
            out.push(input[i]);
            i += 1;
        }
    }
    out
}
/// formatting.php::_deep_replace; each ordered search is applied to completion,
/// and whole passes repeat until no match remains. Empty searches are ignored.
pub fn deep_replace(search: &[Vec<u8>], subject: &[u8]) -> Vec<u8> {
    let mut subject = subject.to_vec();
    loop {
        let old_len = subject.len();
        for search in search {
            subject = replace_all(&subject, search, &[]);
        }
        if old_len == subject.len() {
            return subject;
        }
    }
}
/// kses.php::wp_kses_no_null. The default slash-zero mode removes literal
/// backslash-runs followed by zero-runs after removing disallowed controls.
pub fn no_null(content: &[u8], remove_slash_zero: bool) -> Vec<u8> {
    let stripped: Vec<_> = content
        .iter()
        .copied()
        .filter(|b| !matches!(b,0..=8|11|12|14..=31))
        .collect();
    if !remove_slash_zero {
        return stripped;
    }
    let mut out = Vec::with_capacity(stripped.len());
    let mut i = 0;
    while i < stripped.len() {
        if stripped[i] == b'\\' {
            let start = i;
            while i < stripped.len() && stripped[i] == b'\\' {
                i += 1;
            }
            let zeros = i;
            while i < stripped.len() && stripped[i] == b'0' {
                i += 1;
            }
            if zeros == i {
                out.extend(&stripped[start..i]);
            }
        } else {
            out.push(stripped[i]);
            i += 1;
        }
    }
    out
}
/// KSES numeric decoding is deliberately byte-oriented: chr() keeps the low
/// byte, including NUL. It does not perform Unicode entity decoding.
pub fn decode_entities(content: &[u8]) -> Result<Vec<u8>, ProtocolError> {
    fn pass(content: &[u8], hex: bool) -> Result<Vec<u8>, ProtocolError> {
        let mut out = Vec::with_capacity(content.len());
        let mut i = 0;
        while i < content.len() {
            if content[i..].starts_with(b"&#") {
                let mut start = i + 2;
                if hex {
                    if !matches!(content.get(start), Some(b'x' | b'X')) {
                        out.push(content[i]);
                        i += 1;
                        continue;
                    }
                    start += 1;
                }
                let mut end = start;
                while content.get(end).is_some_and(|b| {
                    if hex {
                        b.is_ascii_hexdigit()
                    } else {
                        b.is_ascii_digit()
                    }
                }) {
                    end += 1;
                }
                if end > start && content.get(end) == Some(&b';') {
                    let mut value = 0_i64;
                    for byte in &content[start..end] {
                        let digit = (*byte as char)
                            .to_digit(if hex { 16 } else { 10 })
                            .expect("validated digit");
                        value = value
                            .checked_mul(if hex { 16 } else { 10 })
                            .and_then(|v| v.checked_add(i64::from(digit)))
                            .ok_or(ProtocolError("oversized numeric chr diagnostic adapter"))?;
                    }
                    out.push(value as u8);
                    i = end + 1;
                    continue;
                }
            }
            out.push(content[i]);
            i += 1;
        }
        Ok(out)
    }
    pass(&pass(content, false)?, true)
}
/// kses.php::_wp_kses_decode_entities_chr( $matches ) for `$matches[1]`.
pub fn decode_entities_chr(digits: &[u8]) -> Vec<u8> {
    vec![Value::String(digits.to_vec()).to_int() as u8]
}
/// kses.php::_wp_kses_decode_entities_chr_hexdec( $matches ) for `$matches[1]`.
pub fn decode_entities_chr_hexdec(hexchars: &[u8]) -> Vec<u8> {
    let mut value = 0_u64;
    for &b in hexchars {
        if let Some(d) = (b as char).to_digit(16) {
            value = value.wrapping_mul(16).wrapping_add(u64::from(d));
        }
    }
    vec![value as u8]
}
pub fn bad_protocol_once2(scheme: &[u8], allowed: &PhpArray) -> Result<Vec<u8>, ProtocolError> {
    let scheme = decode_entities(scheme)?;
    let scheme: Vec<_> = scheme
        .into_iter()
        .filter(|b| !matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0b' | b'\x0c'))
        .collect();
    let scheme = no_null(&scheme, true).to_ascii_lowercase();
    for (_, protocol) in allowed.iter() {
        if lower_protocol(protocol)? == scheme {
            return Ok([scheme.as_slice(), b":"].concat());
        }
    }
    Ok(Vec::new())
}
fn colon_entity(input: &[u8], semicolon: bool) -> Option<usize> {
    if !input.starts_with(b"&#") {
        return None;
    }
    let hex = matches!(input.get(2), Some(b'x' | b'X'));
    let mut at = if hex { 3 } else { 2 };
    while input.get(at) == Some(&b'0') {
        at += 1;
    }
    let tail = if hex { b"3a".as_slice() } else { b"58" };
    if !input.get(at..at + 2)?.eq_ignore_ascii_case(tail) {
        return None;
    }
    at += 2;
    if semicolon {
        (input.get(at) == Some(&b';')).then_some(at + 1)
    } else {
        let boundary = input.get(at).is_some_and(|b| {
            *b == b';'
                || if hex {
                    b.is_ascii_hexdigit()
                } else {
                    b.is_ascii_digit()
                }
        });
        (!boundary).then_some(at)
    }
}
fn normalize_colons(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        if let Some(length) = colon_entity(&input[i..], false) {
            out.extend(&input[i..i + length]);
            out.push(b';');
            i += length;
        } else {
            out.push(input[i]);
            i += 1;
        }
    }
    out
}
/// PHP trim() with its default whitespace bytes.
pub fn trim(bytes: &[u8]) -> &[u8] {
    let trim = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0b' | b'\0');
    let start = bytes.iter().position(|b| !trim(b)).unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|b| !trim(b))
        .map_or(start, |i| i + 1);
    &bytes[start..end]
}
/// wp_kses_bad_protocol_once. Feed recursion is iterative here so caller-supplied
/// nesting cannot consume the worker's call stack. The source count limit stays.
pub fn bad_protocol_once(
    content: &[u8],
    allowed: &PhpArray,
    mut count: i64,
) -> Result<Vec<u8>, ProtocolError> {
    let mut content = content.to_vec();
    let mut feeds = 0;
    let result = loop {
        content = normalize_colons(&content);
        let mut split = None;
        for i in 0..content.len() {
            let length = if content[i] == b':' {
                Some(1)
            } else if content[i..]
                .get(..7)
                .is_some_and(|v| v.eq_ignore_ascii_case(b"&colon;"))
            {
                Some(7)
            } else {
                colon_entity(&content[i..], true)
            };
            if let Some(length) = length {
                split = Some((i, length));
                break;
            }
        }
        let Some((at, length)) = split else {
            break content;
        };
        if content[..at].windows(2).any(|v| v == b"/?") {
            break content;
        }
        let rest = trim(&content[at + length..]).to_vec();
        let protocol = bad_protocol_once2(&content[..at], allowed)?;
        if protocol == b"feed:" {
            if count > 2 {
                return Ok(Vec::new());
            }
            count += 1;
            feeds += 1;
            content = rest;
        } else {
            break [protocol.as_slice(), rest.as_slice()].concat();
        }
    };
    if result.is_empty() || result == b"0" {
        return Ok(result);
    }
    let mut out = Vec::new();
    for _ in 0..feeds {
        out.extend(b"feed:");
    }
    out.extend(result);
    Ok(out)
}
/// wp_kses_bad_protocol, retaining the exact lower-case http(s) short circuit
/// and the six-change stripping limit.
pub fn bad_protocol(content: &[u8], allowed: &PhpArray) -> Result<Vec<u8>, ProtocolError> {
    let mut content = no_null(content, true);
    if [
        (b"http://".as_slice(), b"http".as_slice()),
        (b"https://", b"https"),
    ]
    .iter()
    .any(|(start, scheme)| {
        content.starts_with(start)
            && allowed
                .iter()
                .any(|(_, value)| matches!(value,Value::String(bytes) if bytes==scheme))
    }) {
        return Ok(content);
    }
    for _ in 0..6 {
        let next = bad_protocol_once(&content, allowed, 1)?;
        if content == next {
            return Ok(content);
        }
        content = next;
    }
    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use wprs_hooks::{Callback, Hooks, do_action};

    #[derive(Default)]
    struct Context {
        hooks: Hooks<Self>,
        protocols: ProtocolState,
        observed: bool,
    }

    impl HookContext for Context {
        fn hooks(&mut self) -> &mut Hooks<Self> {
            &mut self.hooks
        }
    }

    impl ProtocolContext for Context {
        fn protocol_state(&mut self) -> &mut ProtocolState {
            &mut self.protocols
        }
    }

    #[test]
    fn shared_protocols_preserve_filter_observation() {
        let mut ctx = Context::default();
        assert!(std::ptr::eq(
            allowed_protocols_ref(&mut ctx).unwrap(),
            &*DEFAULT_PROTOCOLS
        ));
        assert_eq!(ctx.hooks.did_filter("kses_allowed_protocols"), 1);
        ctx.hooks.add(
            "all",
            "observer",
            10,
            Callback {
                accepted_args: 2,
                function: Arc::new(|ctx, args| {
                    assert_eq!(args[0], Value::String(b"kses_allowed_protocols".to_vec()));
                    assert_eq!(args[1], Value::Array(DEFAULT_PROTOCOLS.clone()));
                    ctx.observed = true;
                    Value::Null
                }),
            },
        );
        assert_eq!(allowed_protocols(&mut ctx).unwrap(), *DEFAULT_PROTOCOLS);
        assert!(ctx.observed);
        assert_eq!(ctx.hooks.did_filter("kses_allowed_protocols"), 2);
        assert!(ctx.hooks.remove("all", "observer", 10));
        do_action(&mut ctx, "wp_loaded", &[]);
        assert_eq!(allowed_protocols(&mut ctx).unwrap(), *DEFAULT_PROTOCOLS);
        assert_eq!(ctx.hooks.did_filter("kses_allowed_protocols"), 2);
    }
}
