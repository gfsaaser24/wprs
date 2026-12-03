//! formatting.php::wp_specialchars_decode.

use wprs_php::Value;

/// The `$quote_style` of wp_specialchars_decode().
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quotes {
    /// ENT_NOQUOTES (the default).
    None,
    /// ENT_COMPAT / 'double'.
    Double,
    /// 'single'.
    Single,
    /// ENT_QUOTES.
    Both,
}

impl Quotes {
    /// The `$quote_style` argument as wp_specialchars_decode() reads it: an
    /// empty value is ENT_NOQUOTES, anything outside the strict list
    /// `array( 0, 2, 3, 'single', 'double' )` is ENT_QUOTES.
    pub fn from_style(style: &Value) -> Self {
        if !style.to_bool() {
            return Self::None;
        }
        match style {
            Value::Int(2) => Self::Double,
            Value::String(s) if s == b"double" => Self::Double,
            Value::String(s) if s == b"single" => Self::Single,
            _ => Self::Both,
        }
    }
}

/// `preg_replace( '/&#(x)?0*<digits>;/[i]', $canonical )`.
fn canonicalize(text: &[u8], hex: bool, digits: &[u8], canonical: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if text[i..].starts_with(b"&#") {
            let mut j = i + 2;
            let ok_prefix = if hex {
                if text.get(j).is_some_and(|b| b.eq_ignore_ascii_case(&b'x')) {
                    j += 1;
                    true
                } else {
                    false
                }
            } else {
                true
            };
            if ok_prefix {
                // 0* is greedy but may give back a zero that starts the digits.
                let zeros_end = text[j..].iter().take_while(|b| **b == b'0').count() + j;
                let mut matched = None;
                for start in (j..=zeros_end).rev() {
                    let tail = &text[start..];
                    if tail.starts_with(digits) && tail.get(digits.len()) == Some(&b';') {
                        matched = Some(start + digits.len() + 1);
                        break;
                    }
                }
                if let Some(end) = matched {
                    out.extend_from_slice(canonical);
                    i = end;
                    continue;
                }
            }
        }
        out.push(text[i]);
        i += 1;
    }
    out
}

/// formatting.php::wp_specialchars_decode.
pub fn wp_specialchars_decode(text: &[u8], quotes: Quotes) -> Vec<u8> {
    if text.is_empty() || !text.contains(&b'&') {
        return text.to_vec();
    }
    let single = quotes == Quotes::Single || quotes == Quotes::Both;
    let double = quotes == Quotes::Double || quotes == Quotes::Both;
    let mut table: Vec<(&[u8], &[u8])> = Vec::new();
    let mut pregs: Vec<(bool, &[u8], &[u8])> = Vec::new();
    if single {
        table.extend([(&b"&#039;"[..], &b"'"[..]), (b"&#x27;", b"'")]);
        pregs.extend([
            (false, &b"39"[..], &b"&#039;"[..]),
            (true, b"27", b"&#x27;"),
        ]);
    }
    if double {
        table.extend([
            (&b"&quot;"[..], &b"\""[..]),
            (b"&#034;", b"\""),
            (b"&#x22;", b"\""),
        ]);
        pregs.extend([
            (false, &b"34"[..], &b"&#034;"[..]),
            (true, b"22", b"&#x22;"),
        ]);
    }
    table.extend([
        (&b"&lt;"[..], &b"<"[..]),
        (b"&#060;", b"<"),
        (b"&gt;", b">"),
        (b"&#062;", b">"),
        (b"&amp;", b"&"),
        (b"&#038;", b"&"),
        (b"&#x26;", b"&"),
    ]);
    pregs.extend([
        (false, &b"60"[..], &b"&#060;"[..]),
        (false, b"62", b"&#062;"),
        (false, b"38", b"&#038;"),
        (true, b"26", b"&#x26;"),
    ]);
    let mut current = text.to_vec();
    for (hex, digits, canonical) in pregs {
        current = canonicalize(&current, hex, digits, canonical);
    }
    // strtr: longest key first at each position.
    table.sort_by_key(|(key, _)| std::cmp::Reverse(key.len()));
    let mut out = Vec::with_capacity(current.len());
    let mut i = 0;
    'outer: while i < current.len() {
        for (key, value) in &table {
            if current[i..].starts_with(key) {
                out.extend_from_slice(value);
                i += key.len();
                continue 'outer;
            }
        }
        out.push(current[i]);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decodes_like_wordpress() {
        assert_eq!(
            wp_specialchars_decode(b"A &amp; B &#039;C&#39;", Quotes::Both),
            b"A & B 'C'"
        );
        assert_eq!(
            wp_specialchars_decode(b"&quot;x&quot; &#00038;", Quotes::None),
            b"&quot;x&quot; &"
        );
        assert_eq!(
            wp_specialchars_decode(b"&#X026; &#x0027;", Quotes::Single),
            b"& '"
        );
    }
}
