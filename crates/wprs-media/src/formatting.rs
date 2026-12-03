//! remove_accents() (wp-includes/formatting.php) for UTF-8 text: the
//! character table of the pinned source (generated from it) and the
//! locale-specific rules.

/// remove_accents()'s $chars for every locale, sorted by character.
const CHARS: &[(char, &str)] = &[
    ('\u{00a3}', ""),
    ('\u{00aa}', "a"),
    ('\u{00ba}', "o"),
    ('\u{00c0}', "A"),
    ('\u{00c1}', "A"),
    ('\u{00c2}', "A"),
    ('\u{00c3}', "A"),
    ('\u{00c4}', "A"),
    ('\u{00c5}', "A"),
    ('\u{00c6}', "AE"),
    ('\u{00c7}', "C"),
    ('\u{00c8}', "E"),
    ('\u{00c9}', "E"),
    ('\u{00ca}', "E"),
    ('\u{00cb}', "E"),
    ('\u{00cc}', "I"),
    ('\u{00cd}', "I"),
    ('\u{00ce}', "I"),
    ('\u{00cf}', "I"),
    ('\u{00d0}', "D"),
    ('\u{00d1}', "N"),
    ('\u{00d2}', "O"),
    ('\u{00d3}', "O"),
    ('\u{00d4}', "O"),
    ('\u{00d5}', "O"),
    ('\u{00d6}', "O"),
    ('\u{00d8}', "O"),
    ('\u{00d9}', "U"),
    ('\u{00da}', "U"),
    ('\u{00db}', "U"),
    ('\u{00dc}', "U"),
    ('\u{00dd}', "Y"),
    ('\u{00de}', "TH"),
    ('\u{00df}', "s"),
    ('\u{00e0}', "a"),
    ('\u{00e1}', "a"),
    ('\u{00e2}', "a"),
    ('\u{00e3}', "a"),
    ('\u{00e4}', "a"),
    ('\u{00e5}', "a"),
    ('\u{00e6}', "ae"),
    ('\u{00e7}', "c"),
    ('\u{00e8}', "e"),
    ('\u{00e9}', "e"),
    ('\u{00ea}', "e"),
    ('\u{00eb}', "e"),
    ('\u{00ec}', "i"),
    ('\u{00ed}', "i"),
    ('\u{00ee}', "i"),
    ('\u{00ef}', "i"),
    ('\u{00f0}', "d"),
    ('\u{00f1}', "n"),
    ('\u{00f2}', "o"),
    ('\u{00f3}', "o"),
    ('\u{00f4}', "o"),
    ('\u{00f5}', "o"),
    ('\u{00f6}', "o"),
    ('\u{00f8}', "o"),
    ('\u{00f9}', "u"),
    ('\u{00fa}', "u"),
    ('\u{00fb}', "u"),
    ('\u{00fc}', "u"),
    ('\u{00fd}', "y"),
    ('\u{00fe}', "th"),
    ('\u{00ff}', "y"),
    ('\u{0100}', "A"),
    ('\u{0101}', "a"),
    ('\u{0102}', "A"),
    ('\u{0103}', "a"),
    ('\u{0104}', "A"),
    ('\u{0105}', "a"),
    ('\u{0106}', "C"),
    ('\u{0107}', "c"),
    ('\u{0108}', "C"),
    ('\u{0109}', "c"),
    ('\u{010a}', "C"),
    ('\u{010b}', "c"),
    ('\u{010c}', "C"),
    ('\u{010d}', "c"),
    ('\u{010e}', "D"),
    ('\u{010f}', "d"),
    ('\u{0110}', "D"),
    ('\u{0111}', "d"),
    ('\u{0112}', "E"),
    ('\u{0113}', "e"),
    ('\u{0114}', "E"),
    ('\u{0115}', "e"),
    ('\u{0116}', "E"),
    ('\u{0117}', "e"),
    ('\u{0118}', "E"),
    ('\u{0119}', "e"),
    ('\u{011a}', "E"),
    ('\u{011b}', "e"),
    ('\u{011c}', "G"),
    ('\u{011d}', "g"),
    ('\u{011e}', "G"),
    ('\u{011f}', "g"),
    ('\u{0120}', "G"),
    ('\u{0121}', "g"),
    ('\u{0122}', "G"),
    ('\u{0123}', "g"),
    ('\u{0124}', "H"),
    ('\u{0125}', "h"),
    ('\u{0126}', "H"),
    ('\u{0127}', "h"),
    ('\u{0128}', "I"),
    ('\u{0129}', "i"),
    ('\u{012a}', "I"),
    ('\u{012b}', "i"),
    ('\u{012c}', "I"),
    ('\u{012d}', "i"),
    ('\u{012e}', "I"),
    ('\u{012f}', "i"),
    ('\u{0130}', "I"),
    ('\u{0131}', "i"),
    ('\u{0132}', "IJ"),
    ('\u{0133}', "ij"),
    ('\u{0134}', "J"),
    ('\u{0135}', "j"),
    ('\u{0136}', "K"),
    ('\u{0137}', "k"),
    ('\u{0138}', "k"),
    ('\u{0139}', "L"),
    ('\u{013a}', "l"),
    ('\u{013b}', "L"),
    ('\u{013c}', "l"),
    ('\u{013d}', "L"),
    ('\u{013e}', "l"),
    ('\u{013f}', "L"),
    ('\u{0140}', "l"),
    ('\u{0141}', "L"),
    ('\u{0142}', "l"),
    ('\u{0143}', "N"),
    ('\u{0144}', "n"),
    ('\u{0145}', "N"),
    ('\u{0146}', "n"),
    ('\u{0147}', "N"),
    ('\u{0148}', "n"),
    ('\u{0149}', "n"),
    ('\u{014a}', "N"),
    ('\u{014b}', "n"),
    ('\u{014c}', "O"),
    ('\u{014d}', "o"),
    ('\u{014e}', "O"),
    ('\u{014f}', "o"),
    ('\u{0150}', "O"),
    ('\u{0151}', "o"),
    ('\u{0152}', "OE"),
    ('\u{0153}', "oe"),
    ('\u{0154}', "R"),
    ('\u{0155}', "r"),
    ('\u{0156}', "R"),
    ('\u{0157}', "r"),
    ('\u{0158}', "R"),
    ('\u{0159}', "r"),
    ('\u{015a}', "S"),
    ('\u{015b}', "s"),
    ('\u{015c}', "S"),
    ('\u{015d}', "s"),
    ('\u{015e}', "S"),
    ('\u{015f}', "s"),
    ('\u{0160}', "S"),
    ('\u{0161}', "s"),
    ('\u{0162}', "T"),
    ('\u{0163}', "t"),
    ('\u{0164}', "T"),
    ('\u{0165}', "t"),
    ('\u{0166}', "T"),
    ('\u{0167}', "t"),
    ('\u{0168}', "U"),
    ('\u{0169}', "u"),
    ('\u{016a}', "U"),
    ('\u{016b}', "u"),
    ('\u{016c}', "U"),
    ('\u{016d}', "u"),
    ('\u{016e}', "U"),
    ('\u{016f}', "u"),
    ('\u{0170}', "U"),
    ('\u{0171}', "u"),
    ('\u{0172}', "U"),
    ('\u{0173}', "u"),
    ('\u{0174}', "W"),
    ('\u{0175}', "w"),
    ('\u{0176}', "Y"),
    ('\u{0177}', "y"),
    ('\u{0178}', "Y"),
    ('\u{0179}', "Z"),
    ('\u{017a}', "z"),
    ('\u{017b}', "Z"),
    ('\u{017c}', "z"),
    ('\u{017d}', "Z"),
    ('\u{017e}', "z"),
    ('\u{017f}', "s"),
    ('\u{018f}', "E"),
    ('\u{01a0}', "O"),
    ('\u{01a1}', "o"),
    ('\u{01af}', "U"),
    ('\u{01b0}', "u"),
    ('\u{01cd}', "A"),
    ('\u{01ce}', "a"),
    ('\u{01cf}', "I"),
    ('\u{01d0}', "i"),
    ('\u{01d1}', "O"),
    ('\u{01d2}', "o"),
    ('\u{01d3}', "U"),
    ('\u{01d4}', "u"),
    ('\u{01d5}', "U"),
    ('\u{01d6}', "u"),
    ('\u{01d7}', "U"),
    ('\u{01d8}', "u"),
    ('\u{01d9}', "U"),
    ('\u{01da}', "u"),
    ('\u{01db}', "U"),
    ('\u{01dc}', "u"),
    ('\u{01dd}', "e"),
    ('\u{0218}', "S"),
    ('\u{0219}', "s"),
    ('\u{021a}', "T"),
    ('\u{021b}', "t"),
    ('\u{0251}', "a"),
    ('\u{1ea0}', "A"),
    ('\u{1ea1}', "a"),
    ('\u{1ea2}', "A"),
    ('\u{1ea3}', "a"),
    ('\u{1ea4}', "A"),
    ('\u{1ea5}', "a"),
    ('\u{1ea6}', "A"),
    ('\u{1ea7}', "a"),
    ('\u{1ea8}', "A"),
    ('\u{1ea9}', "a"),
    ('\u{1eaa}', "A"),
    ('\u{1eab}', "a"),
    ('\u{1eac}', "A"),
    ('\u{1ead}', "a"),
    ('\u{1eae}', "A"),
    ('\u{1eaf}', "a"),
    ('\u{1eb0}', "A"),
    ('\u{1eb1}', "a"),
    ('\u{1eb2}', "A"),
    ('\u{1eb3}', "a"),
    ('\u{1eb4}', "A"),
    ('\u{1eb5}', "a"),
    ('\u{1eb6}', "A"),
    ('\u{1eb7}', "a"),
    ('\u{1eb8}', "E"),
    ('\u{1eb9}', "e"),
    ('\u{1eba}', "E"),
    ('\u{1ebb}', "e"),
    ('\u{1ebc}', "E"),
    ('\u{1ebd}', "e"),
    ('\u{1ebe}', "E"),
    ('\u{1ebf}', "e"),
    ('\u{1ec0}', "E"),
    ('\u{1ec1}', "e"),
    ('\u{1ec2}', "E"),
    ('\u{1ec3}', "e"),
    ('\u{1ec4}', "E"),
    ('\u{1ec5}', "e"),
    ('\u{1ec6}', "E"),
    ('\u{1ec7}', "e"),
    ('\u{1ec8}', "I"),
    ('\u{1ec9}', "i"),
    ('\u{1eca}', "I"),
    ('\u{1ecb}', "i"),
    ('\u{1ecc}', "O"),
    ('\u{1ecd}', "o"),
    ('\u{1ece}', "O"),
    ('\u{1ecf}', "o"),
    ('\u{1ed0}', "O"),
    ('\u{1ed1}', "o"),
    ('\u{1ed2}', "O"),
    ('\u{1ed3}', "o"),
    ('\u{1ed4}', "O"),
    ('\u{1ed5}', "o"),
    ('\u{1ed6}', "O"),
    ('\u{1ed7}', "o"),
    ('\u{1ed8}', "O"),
    ('\u{1ed9}', "o"),
    ('\u{1eda}', "O"),
    ('\u{1edb}', "o"),
    ('\u{1edc}', "O"),
    ('\u{1edd}', "o"),
    ('\u{1ede}', "O"),
    ('\u{1edf}', "o"),
    ('\u{1ee0}', "O"),
    ('\u{1ee1}', "o"),
    ('\u{1ee2}', "O"),
    ('\u{1ee3}', "o"),
    ('\u{1ee4}', "U"),
    ('\u{1ee5}', "u"),
    ('\u{1ee6}', "U"),
    ('\u{1ee7}', "u"),
    ('\u{1ee8}', "U"),
    ('\u{1ee9}', "u"),
    ('\u{1eea}', "U"),
    ('\u{1eeb}', "u"),
    ('\u{1eec}', "U"),
    ('\u{1eed}', "u"),
    ('\u{1eee}', "U"),
    ('\u{1eef}', "u"),
    ('\u{1ef0}', "U"),
    ('\u{1ef1}', "u"),
    ('\u{1ef2}', "Y"),
    ('\u{1ef3}', "y"),
    ('\u{1ef4}', "Y"),
    ('\u{1ef5}', "y"),
    ('\u{1ef6}', "Y"),
    ('\u{1ef7}', "y"),
    ('\u{1ef8}', "Y"),
    ('\u{1ef9}', "y"),
    ('\u{20ac}', "E"),
];

/// remove_accents( $text, $locale ) for valid UTF-8 already in NFC.
/// None for the Catalan `l·l` rule, which is not ported.
pub fn remove_accents(text: &str, locale: &str) -> Option<String> {
    if text.is_ascii() {
        return Some(text.to_string());
    }
    if locale == "ca" && text.contains("l·l") {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let local = if locale.starts_with("de") {
            match c {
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
            match c {
                'Æ' => Some("Ae"),
                'æ' => Some("ae"),
                'Ø' => Some("Oe"),
                'ø' => Some("oe"),
                'Å' => Some("Aa"),
                'å' => Some("aa"),
                _ => None,
            }
        } else if locale == "sr_RS" || locale == "bs_BA" {
            match c {
                'Đ' => Some("DJ"),
                'đ' => Some("dj"),
                _ => None,
            }
        } else {
            None
        };
        if let Some(replacement) = local {
            out.push_str(replacement);
        } else if let Ok(at) = CHARS.binary_search_by_key(&c, |(k, _)| *k) {
            out.push_str(CHARS[at].1);
        } else {
            out.push(c);
        }
    }
    Some(out)
}

/// Whether every character is one whose NFC form is itself, for the
/// scripts upload names are ported for (fast path avoiding NFC allocation).
pub fn known_nfc(text: &str) -> bool {
    text.chars().all(|c| {
        matches!(c as u32,
            0x00..=0x7f
            | 0xa0..=0x24f
            | 0x386 | 0x388..=0x38a | 0x38c | 0x38e..=0x3ce
            | 0x400..=0x45f
            | 0x1680
            | 0x1e00..=0x1eff
            | 0x2000..=0x200a
            | 0x2010..=0x2027
            | 0x202f
            | 0x2030..=0x205f
            | 0x20ac
            | 0x3000..=0x303f
            | 0x3041..=0x3096
            | 0x30a1..=0x30fa
            | 0x4e00..=0x9fff
            | 0xac00..=0xd7a3)
    })
}

/// Normalize UTF-8 text to Unicode NFC, mirroring PHP's
/// `normalizer_normalize( $string, Normalizer::FORM_C )` used inside
/// `remove_accents()`.
pub fn normalize_nfc(text: &str) -> std::borrow::Cow<'_, str> {
    if known_nfc(text) {
        return std::borrow::Cow::Borrowed(text);
    }
    use unicode_normalization::UnicodeNormalization as _;
    std::borrow::Cow::Owned(text.nfc().collect())
}

#[cfg(test)]
mod tests {
    use super::remove_accents;

    #[test]
    fn accents() {
        assert_eq!(
            remove_accents("Café Ünïcode", "en_US").unwrap(),
            "Cafe Unicode"
        );
        assert_eq!(
            remove_accents("Ünïcode ß", "de_DE").unwrap(),
            "Ueniicode ss".replace("ii", "i")
        );
        assert_eq!(remove_accents("日本語", "en_US").unwrap(), "日本語");
    }
}
