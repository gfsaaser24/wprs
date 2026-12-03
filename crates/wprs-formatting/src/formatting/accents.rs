//! formatting.php `remove_accents()` and `utf8_uri_encode()`.
//!
//! `remove_accents()` takes the locale explicitly; the PHP default (an empty
//! locale reads `get_locale()`) is the caller's job, through its request context.
use unicode_normalization::UnicodeNormalization;

include!("accents_table.rs");

/// remove_accents: ASCII-only text is returned as is. Valid UTF-8 is NFC
/// normalized (the reference build has the intl Normalizer) and mapped through
/// the table with the locale overrides; anything else is read as ISO-8859-1.
pub fn remove_accents(text: &[u8], locale: &str) -> Vec<u8> {
    if text.is_ascii() {
        return text.to_vec();
    }
    let Ok(utf8) = std::str::from_utf8(text) else {
        return latin1(text);
    };
    let text: String = utf8.nfc().collect();
    let german = locale.starts_with("de");
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(ch) = rest.chars().next() {
        // strtr() prefers the longest key: only the Catalan "l·l" spans several characters.
        if locale == "ca" && rest.starts_with("l\u{b7}l") {
            out.push_str("ll");
            rest = &rest["l\u{b7}l".len()..];
            continue;
        }
        rest = &rest[ch.len_utf8()..];
        let local = if german {
            match ch {
                'Ä' => Some("Ae"),
                'ä' => Some("ae"),
                'Ö' => Some("Oe"),
                'ö' => Some("oe"),
                'Ü' => Some("Ue"),
                'ü' => Some("ue"),
                'ẞ' => Some("SS"),
                'ß' => Some("ss"),
                _ => None,
            }
        } else if locale == "da_DK" {
            match ch {
                'Æ' => Some("Ae"),
                'æ' => Some("ae"),
                'Ø' => Some("Oe"),
                'ø' => Some("oe"),
                'Å' => Some("Aa"),
                'å' => Some("aa"),
                _ => None,
            }
        } else if locale == "sr_RS" || locale == "bs_BA" {
            match ch {
                'Đ' => Some("DJ"),
                'đ' => Some("dj"),
                _ => None,
            }
        } else {
            None
        };
        let mapped = local.or_else(|| {
            CHARS
                .binary_search_by_key(&ch, |&(key, _)| key)
                .ok()
                .map(|index| CHARS[index].1)
        });
        match mapped {
            Some(replacement) => out.push_str(replacement),
            None => out.push(ch),
        }
    }
    out.into_bytes()
}

/// The ISO-8859-1 branch: one strtr() byte map, then the two-letter replacements.
fn latin1(text: &[u8]) -> Vec<u8> {
    const IN: &[u8] =
        b"\x80\x83\x8a\x8e\x9a\x9e\x9f\xa2\xa5\xb5\xc0\xc1\xc2\xc3\xc4\xc5\xc7\xc8\xc9\xca\
\xcb\xcc\xcd\xce\xcf\xd1\xd2\xd3\xd4\xd5\xd6\xd8\xd9\xda\xdb\xdc\xdd\xe0\xe1\xe2\xe3\
\xe4\xe5\xe7\xe8\xe9\xea\xeb\xec\xed\xee\xef\xf1\xf2\xf3\xf4\xf5\xf6\xf8\xf9\xfa\xfb\xfc\xfd\xff";
    const OUT: &[u8] = b"EfSZszYcYuAAAAAACEEEEIIIINOOOOOOUUUUYaaaaaaceeeeiiiinoooooouuuuyy";
    const DOUBLE: [(u8, &[u8]); 9] = [
        (0x8c, b"OE"),
        (0x9c, b"oe"),
        (0xc6, b"AE"),
        (0xd0, b"DH"),
        (0xde, b"TH"),
        (0xdf, b"ss"),
        (0xe6, b"ae"),
        (0xf0, b"dh"),
        (0xfe, b"th"),
    ];
    let mut out = Vec::with_capacity(text.len());
    for &byte in text {
        if let Some(index) = IN.iter().position(|&b| b == byte) {
            out.push(OUT[index]);
        } else if let Some((_, pair)) = DOUBLE.iter().find(|(b, _)| *b == byte) {
            out.extend_from_slice(pair);
        } else {
            out.push(byte);
        }
    }
    out
}

/// utf8_uri_encode: percent-encodes bytes of 128 and above (lowercase hex) by
/// whole sequences, optionally rawurlencode()s ASCII, and stops before the
/// encoded length would pass `length` (0 means no limit).
pub fn utf8_uri_encode(text: &[u8], length: i64, encode_ascii_characters: bool) -> Vec<u8> {
    let mut unicode = Vec::new();
    let mut values: Vec<u8> = Vec::new();
    let mut num_octets = 1usize;
    let mut unicode_length: i64 = 0;
    for &value in text {
        if value < 128 {
            let encoded: Vec<u8> = if encode_ascii_characters
                && !(value.is_ascii_alphanumeric() || matches!(value, b'-' | b'_' | b'.' | b'~'))
            {
                format!("%{value:02X}").into_bytes()
            } else {
                vec![value]
            };
            if length != 0 && unicode_length + encoded.len() as i64 > length {
                break;
            }
            unicode_length += encoded.len() as i64;
            unicode.extend_from_slice(&encoded);
        } else {
            if values.is_empty() {
                num_octets = match value {
                    ..224 => 2,
                    224..240 => 3,
                    _ => 4,
                };
            }
            values.push(value);
            if length != 0 && unicode_length + num_octets as i64 * 3 > length {
                break;
            }
            if values.len() == num_octets {
                for byte in &values {
                    unicode.extend_from_slice(format!("%{byte:x}").as_bytes());
                }
                unicode_length += num_octets as i64 * 3;
                values.clear();
                num_octets = 1;
            }
        }
    }
    unicode
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_sorted() {
        assert!(CHARS.windows(2).all(|w| w[0].0 < w[1].0));
    }

    #[test]
    fn examples() {
        assert_eq!(remove_accents("Ärger ß".as_bytes(), "en_US"), b"Arger s");
        assert_eq!(remove_accents("Ärger ß".as_bytes(), "de_CH"), b"Aerger ss");
        assert_eq!(remove_accents("col·lecció".as_bytes(), "ca"), b"colleccio");
        assert_eq!(remove_accents(b"\xc6\xe9", "en_US"), b"AEe");
        assert_eq!(utf8_uri_encode("aé".as_bytes(), 0, false), b"a%c3%a9");
        assert_eq!(utf8_uri_encode("aé".as_bytes(), 3, false), b"a");
        assert_eq!(utf8_uri_encode(b"a b", 0, true), b"a%20b");
    }
}
