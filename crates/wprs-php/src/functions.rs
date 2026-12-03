use crate::Value;

/// PHP trim() with its default character list (space, tab, LF, CR, NUL, VT).
/// Form-feed is deliberately preserved, unlike Rust's ASCII trimming.
pub fn trim_default(input: &[u8]) -> &[u8] {
    let trimmed = |b: &u8| matches!(*b, b' ' | b'\t' | b'\n' | b'\r' | 0 | 11);
    let start = input
        .iter()
        .position(|b| !trimmed(b))
        .unwrap_or(input.len());
    let end = input
        .iter()
        .rposition(|b| !trimmed(b))
        .map_or(start, |i| i + 1);
    &input[start..end]
}

/// Port of wp-includes/load.php::absint, WordPress 7.1.4.
/// PHP abs(INT_MIN) returns a float; preserve that observable type.
pub fn absint(value: &Value) -> Value {
    match value.to_int().checked_abs() {
        Some(value) => Value::Int(value),
        None => Value::Float(-(i64::MIN as f64)),
    }
}

/// Port of wp-includes/functions.php::wp_validate_boolean, WordPress 7.1.4.
pub fn wp_validate_boolean(value: &Value) -> bool {
    if let Value::String(bytes) = value
        && bytes.eq_ignore_ascii_case(b"false")
    {
        return false;
    }
    value.to_bool()
}

/// PHP urldecode: `+` is a space and valid `%XX` octets decode.
pub fn urldecode(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        match text[i] {
            b'+' => out.push(b' '),
            b'%' if text.get(i + 1).is_some_and(u8::is_ascii_hexdigit)
                && text.get(i + 2).is_some_and(u8::is_ascii_hexdigit) =>
            {
                let hex = std::str::from_utf8(&text[i + 1..i + 3]).expect("hex digits");
                out.push(u8::from_str_radix(hex, 16).expect("hex digits"));
                i += 2;
            }
            c => out.push(c),
        }
        i += 1;
    }
    out
}

/// PHP parse_str/$_GET population for flat keys: pairs split on `&`, both
/// sides urldecoded, leading spaces dropped, and ` `/`.` in names become `_`.
/// Bracketed array keys are not ported and return None.
pub fn parse_str(query: &[u8]) -> Option<crate::PhpArray> {
    let mut out = crate::PhpArray::new();
    for pair in query.split(|c| *c == b'&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = match pair.iter().position(|c| *c == b'=') {
            Some(at) => (&pair[..at], &pair[at + 1..]),
            None => (pair, &b""[..]),
        };
        let mut name = urldecode(name);
        while name.first() == Some(&b' ') {
            name.remove(0);
        }
        if name.is_empty() {
            continue;
        }
        if name.contains(&b'[') {
            return None;
        }
        for c in name.iter_mut() {
            if matches!(*c, b' ' | b'.') {
                *c = b'_';
            }
        }
        out.insert(
            crate::Key::from_bytes(name),
            crate::Value::String(urldecode(value)),
        );
    }
    Some(out)
}

/// PHP parse_str/$_GET population including bracketed array keys
/// (php_register_variable_ex): `a[]=1&a[x][y]=2`. Names are urldecoded,
/// leading spaces dropped, and ` `/`.` before the first `[` become `_`; an
/// unterminated first `[` also becomes `_`; text after an unterminated later
/// `[` or after a closing `]` not followed by `[` is ignored.
pub fn parse_str_arrays(query: &[u8]) -> crate::PhpArray {
    use crate::{Key, PhpArray, Value};
    fn next_index(array: &PhpArray) -> Option<i64> {
        array
            .iter()
            .filter_map(|(k, _)| match k {
                Key::Int(n) => Some(*n),
                Key::String(_) => None,
            })
            .max()
            .unwrap_or(-1)
            .checked_add(1)
    }
    fn assign(array: &mut PhpArray, path: &[Option<Vec<u8>>], value: Value) {
        let (first, rest) = path.split_first().expect("non-empty path");
        let key = match first {
            Some(name) => Key::from_bytes(name.clone()),
            None => {
                let Some(index) = next_index(array) else {
                    return;
                };
                Key::Int(index)
            }
        };
        if rest.is_empty() {
            array.insert(key, value);
            return;
        }
        if !matches!(array.get(&key), Some(Value::Array(_))) {
            array.insert(key.clone(), Value::Array(PhpArray::new()));
        }
        if let Some(Value::Array(inner)) = array.get_mut(&key) {
            assign(inner, rest, value);
        }
    }
    let mut out = PhpArray::new();
    // PHP's parse_str uses C string tokenization, stopping at the first raw NUL.
    let query = match query.iter().position(|&b| b == 0) {
        Some(at) => &query[..at],
        None => query,
    };
    'pair: for pair in query.split(|c| *c == b'&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = match pair.iter().position(|c| *c == b'=') {
            Some(at) => (&pair[..at], &pair[at + 1..]),
            None => (pair, &b""[..]),
        };
        let mut name = urldecode(name);
        // php_register_variable_ex treats the variable name as a C string.
        if let Some(nul) = name.iter().position(|&b| b == 0) {
            name.truncate(nul);
        }
        while name.first() == Some(&b' ') {
            name.remove(0);
        }
        let open = name.iter().position(|c| *c == b'[');
        let base_end = open.unwrap_or(name.len());
        let mut base: Vec<u8> = name[..base_end]
            .iter()
            .map(|c| if matches!(*c, b' ' | b'.') { b'_' } else { *c })
            .collect();
        if base.is_empty() {
            continue;
        }
        let mut path: Vec<Option<Vec<u8>>> = Vec::new();
        if let Some(open) = open {
            let mut at = open;
            loop {
                // name[at] is '['.
                let Some(close) = name[at + 1..].iter().position(|c| *c == b']') else {
                    if path.is_empty() {
                        // Not an index: '[', ' ', '.' and any later '[' become '_'.
                        base.push(b'_');
                        base.extend(name[at + 1..].iter().map(|&c| {
                            if matches!(c, b' ' | b'.' | b'[') {
                                b'_'
                            } else {
                                c
                            }
                        }));
                    }
                    break;
                };
                let index = &name[at + 1..at + 1 + close];
                let append = index.is_empty()
                    || (index.len() == 1
                        && matches!(index[0], b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r'));
                path.push(if append { None } else { Some(index.to_vec()) });
                // PHP's standard max_input_nesting_level discards the variable.
                if path.len() > 64 {
                    out.remove(&Key::from_bytes(base));
                    continue 'pair;
                }
                let after = at + 1 + close + 1;
                if name.get(after) != Some(&b'[') {
                    break;
                }
                at = after;
            }
        }
        let value = Value::String(urldecode(value));
        let mut full = vec![Some(base)];
        full.extend(path);
        assign(&mut out, &full, value);
    }
    out
}

/// json_encode( json_decode( $text, true ) ) with PHP's default flags for a
/// decoded JSON value: `/` escaped, non-ASCII as \uXXXX, empty objects as
/// `[]` (they decode to empty arrays) and lists packed. Numbers keep their
/// decoded form; None for a number PHP would print differently (exponents,
/// fractions with trailing zeros) so callers can refuse.
pub fn json_encode_decoded(value: &serde_json::Value) -> Option<String> {
    fn number(n: &serde_json::Number, out: &mut String) -> Option<()> {
        let text = n.to_string();
        let float = text.contains(['.', 'e', 'E']);
        if !float {
            // Integers beyond i64 decode to floats in PHP.
            text.parse::<i64>().ok()?;
            out.push_str(&text);
            return Some(());
        }
        if text.contains(['e', 'E']) {
            return None;
        }
        let (int, frac) = text.split_once('.')?;
        let frac = frac.trim_end_matches('0');
        if frac.is_empty() {
            // PHP prints integral floats with a ".0".
            out.push_str(int);
            out.push_str(".0");
        } else {
            out.push_str(int);
            out.push('.');
            out.push_str(frac);
        }
        Some(())
    }
    fn string(s: &str, out: &mut String) {
        out.push('"');
        for c in s.chars() {
            match c {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '/' => out.push_str("\\/"),
                '\u{8}' => out.push_str("\\b"),
                '\u{c}' => out.push_str("\\f"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
                c if c.is_ascii() => out.push(c),
                c => {
                    let mut units = [0u16; 2];
                    for unit in c.encode_utf16(&mut units) {
                        out.push_str(&format!("\\u{unit:04x}"));
                    }
                }
            }
        }
        out.push('"');
    }
    fn write(value: &serde_json::Value, out: &mut String) -> Option<()> {
        match value {
            serde_json::Value::Null => out.push_str("null"),
            serde_json::Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            serde_json::Value::Number(n) => number(n, out)?,
            serde_json::Value::String(s) => string(s, out),
            serde_json::Value::Array(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write(item, out)?;
                }
                out.push(']');
            }
            serde_json::Value::Object(map) => {
                // An object whose keys are 0..n decodes to a packed list.
                let packed = map.keys().enumerate().all(|(i, k)| *k == i.to_string());
                if packed {
                    out.push('[');
                } else {
                    out.push('{');
                }
                for (i, (key, item)) in map.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    if !packed {
                        string(key, out);
                        out.push(':');
                    }
                    write(item, out)?;
                }
                out.push(if packed { ']' } else { '}' });
            }
        }
        Some(())
    }
    let mut out = String::new();
    write(value, &mut out)?;
    Some(out)
}

/// parse_str() that also accepts the plain list form `name[]=value`
/// (appended to `$name`, replacing a string value) and the integer-keyed
/// form `name[5]=value` (a canonical decimal key). Every other bracketed
/// name is refused with None, as in [`parse_str`].
pub fn parse_str_lists(query: &[u8]) -> Option<crate::PhpArray> {
    let mut out = crate::PhpArray::new();
    for pair in query.split(|c| *c == b'&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = match pair.iter().position(|c| *c == b'=') {
            Some(at) => (&pair[..at], &pair[at + 1..]),
            None => (pair, &b""[..]),
        };
        let mut name = urldecode(name);
        while name.first() == Some(&b' ') {
            name.remove(0);
        }
        if name.is_empty() {
            continue;
        }
        let list = name.ends_with(b"[]");
        let mut index = None;
        if list {
            name.truncate(name.len() - 2);
        } else if name.ends_with(b"]")
            && let Some(open) = name.iter().rposition(|c| *c == b'[')
        {
            let digits = &name[open + 1..name.len() - 1];
            let canonical = !digits.is_empty()
                && digits.iter().all(u8::is_ascii_digit)
                && (digits == b"0" || digits[0] != b'0')
                && digits.len() < 19;
            if !canonical {
                return None;
            }
            index = std::str::from_utf8(digits).ok()?.parse::<i64>().ok();
            name.truncate(open);
        }
        if name.is_empty() || name.contains(&b'[') || name.contains(&b']') {
            return None;
        }
        for c in name.iter_mut() {
            if matches!(*c, b' ' | b'.') {
                *c = b'_';
            }
        }
        let key = crate::Key::from_bytes(name);
        let value = crate::Value::String(urldecode(value));
        if let Some(index) = index {
            let mut items = match out.get(&key) {
                Some(crate::Value::Array(items)) => items.clone(),
                _ => crate::PhpArray::new(),
            };
            items.insert(crate::Key::Int(index), value);
            out.insert(key, crate::Value::Array(items));
        } else if list {
            let mut items = match out.get(&key) {
                Some(crate::Value::Array(items)) => items.clone(),
                _ => crate::PhpArray::new(),
            };
            let next = items
                .iter()
                .filter_map(|(k, _)| match k {
                    crate::Key::Int(n) => Some(*n + 1),
                    crate::Key::String(_) => None,
                })
                .max()
                .unwrap_or(0);
            items.insert(crate::Key::Int(next), value);
            out.insert(key, crate::Value::Array(items));
        } else {
            out.insert(key, value);
        }
    }
    Some(out)
}

/// PHP 8.3 round( $value, $places ) for a float (PHP_ROUND_HALF_UP),
/// ext/standard/math.c::_php_math_round with its pre-rounding to the 15
/// significant digits a double guarantees: round( 1.005, 2 ) is 1.01 and
/// round( 0.49999999999999994 ) is 1.0.
pub fn round(value: f64, places: i32) -> f64 {
    fn intpow10(power: i32) -> f64 {
        // Exact for the table PHP keeps (1e0..1e22); pow() beyond it.
        if (0..=22).contains(&power) {
            10f64.powi(power)
        } else {
            10f64.powf(f64::from(power))
        }
    }
    fn helper(value: f64) -> f64 {
        if value >= 0.0 {
            (value + 0.5).floor()
        } else {
            (value - 0.5).ceil()
        }
    }
    fn basic(value: f64, places: i32) -> f64 {
        let f1 = intpow10(places.abs());
        if places >= 0 { value * f1 } else { value / f1 }
    }
    if !value.is_finite() || value == 0.0 {
        return value;
    }
    let precision_places = 14 - value.abs().log10().floor() as i32;
    let f1 = intpow10(places.abs());
    let mut tmp = if precision_places > places && precision_places - 15 < places {
        let pre = helper(basic(value, precision_places));
        // Because places < precision_places.
        pre / intpow10((places - precision_places).abs())
    } else {
        let tmp = basic(value, places);
        // Beyond the double's precision rounding is pointless.
        if tmp.abs() >= 1e15 {
            return value;
        }
        tmp
    };
    tmp = helper(tmp);
    if places > 0 { tmp / f1 } else { tmp * f1 }
}

/// PHP md5() as lowercase hex.
pub fn md5_hex(data: &[u8]) -> String {
    use md5::Digest;
    md5::Md5::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Key, Value};

    fn get<'a>(array: &'a crate::PhpArray, key: &str) -> &'a Value {
        array
            .get(&Key::from_bytes(key.as_bytes().to_vec()))
            .expect("key")
    }

    #[test]
    fn parse_str_arrays_matches_php_register_variable() {
        let out = parse_str_arrays(
            b"status%5B0%5D=publish&status%5B1%5D=draft&a[]=x&a[]=y&b[k][j]=1&c[d=2&e.f=3&g[h]x=4",
        );
        let Value::Array(status) = get(&out, "status") else {
            panic!()
        };
        assert_eq!(
            status.get(&Key::Int(1)),
            Some(&Value::String(b"draft".to_vec()))
        );
        let Value::Array(a) = get(&out, "a") else {
            panic!()
        };
        assert_eq!(a.get(&Key::Int(1)), Some(&Value::String(b"y".to_vec())));
        let Value::Array(b) = get(&out, "b") else {
            panic!()
        };
        let Value::Array(k) = get(b, "k") else {
            panic!()
        };
        assert_eq!(get(k, "j"), &Value::String(b"1".to_vec()));
        assert_eq!(get(&out, "c_d"), &Value::String(b"2".to_vec()));
        assert_eq!(get(&out, "e_f"), &Value::String(b"3".to_vec()));
        let Value::Array(g) = get(&out, "g") else {
            panic!()
        };
        assert_eq!(get(g, "h"), &Value::String(b"4".to_vec()));
    }

    #[test]
    fn parse_str_arrays_bounds_appends_and_nesting() {
        let input = format!(
            "a[{}]=last&a[]=ignored&b=first&b{}=ignored&c[-3]=first&c[]=next",
            i64::MAX,
            "[x]".repeat(65)
        );
        let out = parse_str_arrays(input.as_bytes());
        let Value::Array(a) = get(&out, "a") else {
            panic!()
        };
        assert_eq!(a.iter().count(), 1);
        assert!(out.get_bytes(b"b").is_none());
        let Value::Array(c) = get(&out, "c") else {
            panic!()
        };
        assert_eq!(c.get(&Key::Int(-2)), Some(&Value::String(b"next".to_vec())));
    }

    #[test]
    fn round_matches_php_8_3() {
        // php83 -r 'echo (string) round( $value, $places );'
        for (value, places, expected) in [
            (1.005, 2, "1.01"),
            (2.675, 2, "2.68"),
            (0.285, 2, "0.29"),
            (1.234, 2, "1.23"),
            (-0.745, 2, "-0.75"),
            (1e20 / 3.0, 2, "3.3333333333333E+19"),
            (1.5f64.powi(100), 2, "4.0656117753522E+17"),
            (0.0049999, 2, "0"),
            (0.005, 2, "0.01"),
            (1234567.125, 2, "1234567.13"),
            (0.1 + 0.2, 2, "0.3"),
            (5.555, 2, "5.56"),
            (-2.5, 2, "-2.5"),
            (1.0 / 3.0, 2, "0.33"),
            (2.0 / 3.0 * 7.0, 2, "4.67"),
            (99999999999999.995, 2, "1.0E+14"),
            (0.045, 2, "0.05"),
            (1.0000000000000002, 2, "1"),
            (5.0625, 2, "5.06"),
            (4.35, 2, "4.35"),
            (1e-9, 2, "0"),
            (123.455, 2, "123.46"),
            (8.325, 2, "8.33"),
            (4.5, 0, "5"),
            (3.5, 0, "4"),
            (-0.5, 0, "-1"),
            (2.4999999999999996, 0, "3"),
            (0.49999999999999994, 0, "1"),
        ] {
            assert_eq!(
                crate::storage::php_float_string(round(value, places)),
                expected,
                "round({value:?}, {places})"
            );
        }
    }

    #[test]
    fn json_encode_decoded_uses_php_defaults() {
        let value: serde_json::Value =
            serde_json::from_str(r#"{"a":"x/y","b":[1,2.50,{}],"c":"é","d":{"0":"z"}}"#).unwrap();
        assert_eq!(
            json_encode_decoded(&value).unwrap(),
            r#"{"a":"x\/y","b":[1,2.5,[]],"c":"\u00e9","d":["z"]}"#
        );
    }
}

#[cfg(test)]
mod parse_lists_tests {
    #[test]
    fn indexed_and_list_keys() {
        let parsed =
            super::parse_str_lists(b"action=delete&users%5B%5D=9&error=true&delete_option[5]=x")
                .unwrap();
        assert_eq!(parsed.iter().count(), 4);
    }
}

/// PHP's strnatcmp_ex() (ext/standard/strnatcmp.c): strnatcmp() and, with
/// `fold_case`, strnatcasecmp(). Reads past the end see the terminating NUL,
/// as in C.
pub fn strnatcmp_ex(a: &[u8], b: &[u8], fold_case: bool) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    if a.is_empty() || b.is_empty() {
        return a.len().cmp(&b.len());
    }
    let at = |s: &[u8], i: usize| s.get(i).copied().unwrap_or(0);
    let digit = |c: u8| c.is_ascii_digit();
    let space = |c: u8| matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r');
    let (mut ap, mut bp) = (0usize, 0usize);
    let (aend, bend) = (a.len(), b.len());
    let mut leading = true;
    loop {
        let mut ca = at(a, ap);
        let mut cb = at(b, bp);
        while leading && ca == b'0' && ap + 1 < aend && digit(at(a, ap + 1)) {
            ap += 1;
            ca = at(a, ap);
        }
        while leading && cb == b'0' && bp + 1 < bend && digit(at(b, bp + 1)) {
            bp += 1;
            cb = at(b, bp);
        }
        leading = false;
        while space(ca) {
            ap += 1;
            ca = at(a, ap);
        }
        while space(cb) {
            bp += 1;
            cb = at(b, bp);
        }
        if digit(ca) && digit(cb) {
            let fractional = ca == b'0' || cb == b'0';
            let result = if fractional {
                // compare_left(): the first different digit wins.
                loop {
                    let a_done = ap >= aend || !digit(at(a, ap));
                    let b_done = bp >= bend || !digit(at(b, bp));
                    if a_done && b_done {
                        break Ordering::Equal;
                    } else if a_done {
                        break Ordering::Less;
                    } else if b_done {
                        break Ordering::Greater;
                    }
                    match at(a, ap).cmp(&at(b, bp)) {
                        Ordering::Equal => {}
                        other => break other,
                    }
                    ap += 1;
                    bp += 1;
                }
            } else {
                // compare_right(): the longest run wins, then the bias.
                let mut bias = Ordering::Equal;
                loop {
                    let a_done = ap >= aend || !digit(at(a, ap));
                    let b_done = bp >= bend || !digit(at(b, bp));
                    if a_done && b_done {
                        break bias;
                    } else if a_done {
                        break Ordering::Less;
                    } else if b_done {
                        break Ordering::Greater;
                    }
                    if bias == Ordering::Equal {
                        bias = at(a, ap).cmp(&at(b, bp));
                    }
                    ap += 1;
                    bp += 1;
                }
            };
            if result != Ordering::Equal {
                return result;
            } else if ap >= aend && bp >= bend {
                return Ordering::Equal;
            } else if ap >= aend {
                return Ordering::Less;
            } else if bp >= bend {
                return Ordering::Greater;
            }
            ca = at(a, ap);
            cb = at(b, bp);
        }
        if fold_case {
            ca = ca.to_ascii_uppercase();
            cb = cb.to_ascii_uppercase();
        }
        match ca.cmp(&cb) {
            Ordering::Equal => {}
            other => return other,
        }
        ap += 1;
        bp += 1;
        if ap >= aend && bp >= bend {
            return Ordering::Equal;
        } else if ap >= aend {
            return Ordering::Less;
        } else if bp >= bend {
            return Ordering::Greater;
        }
    }
}
