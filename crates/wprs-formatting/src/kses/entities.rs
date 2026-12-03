//! Entity normalization from pinned wp-includes/kses.php. These byte APIs do not
//! decode or reject unrelated input bytes; UTF-8 checks belong to the caller.
use std::collections::HashMap;
use std::sync::LazyLock;
use wprs_php::Value;

static DEFAULT_HTML_ENTITIES: LazyLock<HashMap<&'static [u8], &'static [u8]>> =
    LazyLock::new(|| {
        crate::entity_names::HTML_ENTITIES
            .iter()
            .map(|(name, decoded)| (*name, decoded.as_bytes()))
            .collect()
    });

/// Explicit entity tables replace PHP's mutable globals. The default table
/// shares a process-wide static map so per-request construction allocates nothing.
#[derive(Clone, Default)]
pub struct EntityTables {
    _private: (),
}

impl EntityTables {
    #[inline]
    fn contains_html(&self, name: &[u8]) -> bool {
        DEFAULT_HTML_ENTITIES.contains_key(name)
    }

    #[inline]
    fn get_html(&self, name: &[u8]) -> Option<&'static [u8]> {
        DEFAULT_HTML_ENTITIES.get(name).copied()
    }

    #[inline]
    fn contains_xml(&self, name: &[u8]) -> bool {
        matches!(name, b"amp" | b"lt" | b"gt" | b"apos" | b"quot")
    }
}

fn allowed_codepoint(value: i64) -> bool {
    matches!(value, 0x9 | 0xa | 0xd | 0x20..=0xd7ff | 0xe000..=0xfffd | 0x10000..=0x10ffff)
}

/// KSES valid_unicode uses XML's character ranges, after PHP integer conversion.
/// This differs from UTF-8 validity (for example, NUL and U+FFFF are forbidden).
pub fn valid_unicode(value: &Value) -> bool {
    allowed_codepoint(value.to_int())
}

fn replace_pass(
    input: &[u8],
    mut candidate: impl FnMut(&[u8]) -> Option<(usize, Vec<u8>)>,
) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        if input[i..].starts_with(b"&amp;")
            && let Some((consumed, replacement)) = candidate(&input[i + 5..])
        {
            output.extend(replacement);
            i += 5 + consumed;
        } else {
            output.push(input[i]);
            i += 1;
        }
    }
    output
}

fn numeric_reference(input: &[u8], hex: bool) -> Option<(usize, Vec<u8>)> {
    let digits = if hex {
        if !input.starts_with(b"#x") && !input.starts_with(b"#X") {
            return None;
        }
        &input[2..]
    } else {
        input.strip_prefix(b"#")?
    };
    let end = digits.iter().position(|b| {
        if hex {
            !b.is_ascii_hexdigit()
        } else {
            !b.is_ascii_digit()
        }
    })?;
    if digits[end] != b';' {
        return None;
    }
    let raw = &digits[..end];
    let first = raw.iter().position(|b| *b != b'0')?;
    let significant = &raw[first..];
    if significant.len() > if hex { 6 } else { 7 } {
        return None;
    }
    let number = i64::from_str_radix(
        std::str::from_utf8(significant).ok()?,
        if hex { 16 } else { 10 },
    )
    .ok()?;
    let mut output = Vec::new();
    if allowed_codepoint(number) {
        if hex {
            output.extend(b"&#x");
            output.extend(significant);
            output.push(b';');
        } else {
            output.extend(format!("&#{number:03};").as_bytes());
        }
    } else {
        // Hex callback canonicalizes X to x even when the code point is invalid.
        output.extend(if hex {
            b"&amp;#x".as_slice()
        } else {
            b"&amp;#"
        });
        output.extend(raw);
        output.push(b';');
    }
    Some((end + if hex { 3 } else { 2 }, output))
}

/// wp_kses_normalize_entities. The three passes are intentionally ordered:
/// decimal, hexadecimal, then named. A named decode must never expose a numeric
/// reference to another pass (e.g. &amp;#x2E; must stay double encoded).
pub fn normalize_entities(content: &[u8], context: &[u8], tables: &EntityTables) -> Vec<u8> {
    if !content.contains(&b'&') {
        return content.to_vec();
    }
    let mut disarmed = Vec::with_capacity(content.len());
    for byte in content {
        if *byte == b'&' {
            disarmed.extend(b"&amp;");
        } else {
            disarmed.push(*byte);
        }
    }
    let decimal = replace_pass(&disarmed, |input| numeric_reference(input, false));
    let hex = replace_pass(&decimal, |input| numeric_reference(input, true));
    replace_pass(&hex, |input| {
        let letters = input.iter().take_while(|b| b.is_ascii_alphabetic()).count();
        if !(2..=8).contains(&letters) {
            return None;
        }
        let digits = input[letters..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count();
        let end = letters + digits;
        if digits > 2 || input.get(end) != Some(&b';') {
            return None;
        }
        let name = &input[..end];
        let output = if context == b"xml" {
            xml_named_entities(name, tables)
        } else {
            named_entities(name, tables)
        };
        Some((end + 1, output))
    })
}

/// kses.php::wp_kses_named_entities( $matches ) for `$matches[1]`.
pub fn named_entities(name: &[u8], tables: &EntityTables) -> Vec<u8> {
    if name.is_empty() || name == b"0" {
        return Vec::new();
    }
    if tables.contains_html(name) {
        [b"&".as_slice(), name, b";"].concat()
    } else {
        [b"&amp;".as_slice(), name, b";"].concat()
    }
}

/// kses.php::wp_kses_xml_named_entities( $matches ) for `$matches[1]`.
pub fn xml_named_entities(name: &[u8], tables: &EntityTables) -> Vec<u8> {
    if name.is_empty() || name == b"0" {
        return Vec::new();
    }
    if tables.contains_xml(name) {
        [b"&".as_slice(), name, b";"].concat()
    } else if let Some(decoded) = tables.get_html(name) {
        decoded.to_vec()
    } else {
        [b"&amp;".as_slice(), name, b";"].concat()
    }
}

/// kses.php::wp_kses_normalize_entities2( $matches ) for `$matches[1]`.
pub fn normalize_entities2(digits: &[u8]) -> Vec<u8> {
    if digits.is_empty() || digits == b"0" {
        return Vec::new();
    }
    let number = Value::String(digits.to_vec()).to_int();
    if allowed_codepoint(number) {
        let stripped = digits
            .iter()
            .position(|b| *b != b'0')
            .map_or(&b""[..], |i| &digits[i..]);
        let mut padded = vec![b'0'; 3_usize.saturating_sub(stripped.len())];
        padded.extend_from_slice(stripped);
        [b"&#".as_slice(), &padded, b";"].concat()
    } else {
        [b"&amp;#".as_slice(), digits, b";"].concat()
    }
}

/// kses.php::wp_kses_normalize_entities3( $matches ) for `$matches[1]`.
pub fn normalize_entities3(hexchars: &[u8]) -> Vec<u8> {
    if hexchars.is_empty() || hexchars == b"0" {
        return Vec::new();
    }
    let mut number = 0_i64;
    for &b in hexchars {
        if let Some(d) = (b as char).to_digit(16) {
            number = number.saturating_mul(16).saturating_add(i64::from(d));
        }
    }
    if allowed_codepoint(number) {
        let stripped = hexchars
            .iter()
            .position(|b| *b != b'0')
            .map_or(&b""[..], |i| &hexchars[i..]);
        [b"&#x".as_slice(), stripped, b";"].concat()
    } else {
        [b"&amp;#x".as_slice(), hexchars, b";"].concat()
    }
}
