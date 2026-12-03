//! Pinned WP_HTML_Decoder, used by the tag processor and KSES attribute values.
use crate::named::NAMES;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Context {
    Data,
    Attribute,
}
#[derive(Debug, PartialEq, Eq)]
pub struct CharacterReference {
    pub bytes: Vec<u8>,
    pub length: usize,
}
pub fn code_point_to_utf8_bytes(point: i64) -> Vec<u8> {
    u32::try_from(point)
        .ok()
        .and_then(char::from_u32)
        .unwrap_or('\u{fffd}')
        .to_string()
        .into_bytes()
}
pub fn read_character_reference(
    context: Context,
    text: &[u8],
    at: usize,
) -> Option<CharacterReference> {
    if text.get(at) != Some(&b'&') || at + 1 >= text.len() {
        return None;
    }
    if text[at + 1] == b'#' {
        let mut pos = at + 2;
        if pos >= text.len() {
            return None;
        }
        let hex = matches!(text[pos], b'x' | b'X');
        if hex {
            pos += 1;
        }
        let start = pos;
        while text.get(pos) == Some(&b'0') {
            pos += 1;
        }
        let significant = pos;
        while text.get(pos).is_some_and(|b| {
            if hex {
                b.is_ascii_hexdigit()
            } else {
                b.is_ascii_digit()
            }
        }) {
            pos += 1;
        }
        if start == pos {
            return None;
        }
        let count = pos - significant;
        let mut point = 0_i64;
        if count <= if hex { 6 } else { 7 } {
            for &digit in &text[significant..pos] {
                point = point * if hex { 16 } else { 10 }
                    + i64::from(
                        (digit as char)
                            .to_digit(if hex { 16 } else { 10 })
                            .expect("validated digit"),
                    );
            }
        }
        if text.get(pos) == Some(&b';') {
            pos += 1;
        }
        // Zero, oversized and invalid numeric references become U+FFFD. Other
        // code points use the source HTML Windows-1252 compatibility mappings.
        let point = if point == 0 {
            0xfffd
        } else if (0x80..=0x9f).contains(&point) {
            const C1: [i64; 32] = [
                0x20ac, 0x81, 0x201a, 0x192, 0x201e, 0x2026, 0x2020, 0x2021, 0x2c6, 0x2030, 0x160,
                0x2039, 0x152, 0x8d, 0x17d, 0x8f, 0x90, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022,
                0x2013, 0x2014, 0x2dc, 0x2122, 0x161, 0x203a, 0x153, 0x9d, 0x17e, 0x178,
            ];
            C1[(point - 0x80) as usize]
        } else {
            point
        };
        return Some(CharacterReference {
            bytes: code_point_to_utf8_bytes(point),
            length: pos - at,
        });
    }
    let start = at + 1;
    for end in (start + 1..=text.len().min(start + 32)).rev() {
        if let Ok(index) = NAMES.binary_search_by(|(name, _)| name.cmp(&&text[start..end])) {
            if context == Context::Attribute
                && text[end - 1] != b';'
                && text
                    .get(end)
                    .is_some_and(|b| *b == b'=' || b.is_ascii_alphanumeric())
            {
                return None;
            }
            return Some(CharacterReference {
                bytes: NAMES[index].1.to_vec(),
                length: end - at,
            });
        }
    }
    None
}
pub fn decode(context: Context, text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        if let Some(reference) = read_character_reference(context, text, at) {
            out.extend(reference.bytes);
            at += reference.length;
        } else {
            out.push(text[at]);
            at += 1;
        }
    }
    out
}
pub fn decode_text_node(text: &[u8]) -> Vec<u8> {
    decode(Context::Data, text)
}
pub fn decode_attribute(text: &[u8]) -> Vec<u8> {
    decode(Context::Attribute, text)
}
pub fn attribute_starts_with(haystack: &[u8], search: &[u8], ignore_ascii_case: bool) -> bool {
    let mut at = 0;
    let mut matched = 0;
    while at < haystack.len() && matched < search.len() {
        let reference = read_character_reference(Context::Attribute, haystack, at);
        let (chunk, length) = reference.as_ref().map_or((&haystack[at..at + 1], 1), |r| {
            (r.bytes.as_slice(), r.length)
        });
        let count = chunk.len().min(search.len() - matched);
        if if ignore_ascii_case {
            !chunk[..count].eq_ignore_ascii_case(&search[matched..matched + count])
        } else {
            chunk[..count] != search[matched..matched + count]
        } {
            return false;
        }
        matched += count;
        at += length;
    }
    matched == search.len()
}
