//! PHP json_encode with the flags wp_json_encode receives from
//! WP_REST_Server::get_json_encode_options for an ordinary request (no
//! `_pretty`): slashes and non-ASCII characters escaped, lists for packed
//! zero-based arrays and objects for everything else.
use crate::{RestError, unsupported};
use wprs_php::{Key, PhpArray, Value};

pub fn encode(value: &Value) -> Result<Vec<u8>, RestError> {
    encode_with(value, Flags::default())
}

/// json_encode option flags beyond the REST server's defaults.
#[derive(Clone, Copy, Default)]
pub struct Flags {
    /// JSON_HEX_TAG: `<` and `>` as \u003C and \u003E.
    pub hex_tag: bool,
    /// JSON_UNESCAPED_SLASHES.
    pub unescaped_slashes: bool,
    /// JSON_HEX_AMP: `&` as \u0026.
    pub hex_amp: bool,
}

/// wp_json_encode( $value, JSON_HEX_TAG | JSON_UNESCAPED_SLASHES ), as the
/// block editor's inline scripts encode their data.
pub fn encode_with(value: &Value, flags: Flags) -> Result<Vec<u8>, RestError> {
    let mut out = Vec::with_capacity(2048);
    write(value, &mut out, 0, flags)?;
    Ok(out)
}

fn write_i64(mut n: i64, out: &mut Vec<u8>) {
    let mut buf = [0u8; 24];
    let neg = n < 0;
    let mut v: u64 = if neg {
        n.wrapping_neg() as u64
    } else {
        n as u64
    };
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    if neg {
        i -= 1;
        buf[i] = b'-';
    }
    let _ = &mut n;
    out.extend_from_slice(&buf[i..]);
}

fn is_list(array: &PhpArray) -> bool {
    array
        .iter()
        .enumerate()
        .all(|(i, (key, _))| *key == Key::Int(i as i64))
}

fn write(value: &Value, out: &mut Vec<u8>, depth: usize, flags: Flags) -> Result<(), RestError> {
    // PHP's default depth limit is 512 nested arrays/objects.
    if depth > 512 {
        return unsupported("JSON depth error");
    }
    match value {
        Value::Null => out.extend_from_slice(b"null"),
        Value::Bool(true) => out.extend_from_slice(b"true"),
        Value::Bool(false) => out.extend_from_slice(b"false"),
        Value::Int(n) => write_i64(*n, out),
        Value::Float(f) => float(*f, out)?,
        Value::String(s) => string(s, out, flags)?,
        Value::Array(array) if is_list(array) => {
            out.push(b'[');
            for (i, (_, item)) in array.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                write(item, out, depth + 1, flags)?;
            }
            out.push(b']');
        }
        Value::Array(array)
        | Value::Object {
            properties: array, ..
        } => {
            out.push(b'{');
            for (i, (key, item)) in array.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                match key {
                    Key::Int(n) => {
                        out.push(b'"');
                        write_i64(*n, out);
                        out.push(b'"');
                    }
                    Key::String(s) => string(s, out, flags)?,
                }
                out.push(b':');
                write(item, out, depth + 1, flags)?;
            }
            out.push(b'}');
        }
    }
    Ok(())
}

/// serialize_precision = -1: shortest round-trip form, with `.0` on integral
/// values. Exponent notation differs between PHP and Rust and is not ported.
fn float(f: f64, out: &mut Vec<u8>) -> Result<(), RestError> {
    if !f.is_finite() {
        return unsupported("JSON encoding of INF/NAN");
    }
    if f.fract() == 0.0 && f.abs() < 1e15 {
        // json_encode without JSON_PRESERVE_ZERO_FRACTION: 2.0 encodes as 2.
        out.extend_from_slice(format!("{f:.0}").as_bytes());
        return Ok(());
    }
    let text = format!("{f}");
    if text.contains('e') || f.abs() >= 1e15 || (f != 0.0 && f.abs() < 1e-4) {
        return unsupported("JSON exponent float formatting");
    }
    out.extend_from_slice(text.as_bytes());
    Ok(())
}

fn write_u16_escape(unit: u16, out: &mut Vec<u8>) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    out.extend_from_slice(&[
        b'\\',
        b'u',
        HEX[((unit >> 12) & 0xf) as usize],
        HEX[((unit >> 8) & 0xf) as usize],
        HEX[((unit >> 4) & 0xf) as usize],
        HEX[(unit & 0xf) as usize],
    ]);
}

fn string(bytes: &[u8], out: &mut Vec<u8>, flags: Flags) -> Result<(), RestError> {
    let Ok(text) = std::str::from_utf8(bytes) else {
        // wp_json_encode's _wp_json_sanity_check conversion path.
        return unsupported("JSON encoding of invalid UTF-8");
    };
    out.reserve(bytes.len() + 2);
    out.push(b'"');
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        let esc: Option<&[u8]> = match b {
            b'"' => Some(b"\\\""),
            b'\\' => Some(b"\\\\"),
            b'/' if !flags.unescaped_slashes => Some(b"\\/"),
            b'<' if flags.hex_tag => Some(b"\\u003C"),
            b'>' if flags.hex_tag => Some(b"\\u003E"),
            b'&' if flags.hex_amp => Some(b"\\u0026"),
            0x08 => Some(b"\\b"),
            0x0c => Some(b"\\f"),
            b'\n' => Some(b"\\n"),
            b'\r' => Some(b"\\r"),
            b'\t' => Some(b"\\t"),
            0x20..=0x7f => {
                i += 1;
                continue;
            }
            _ => None,
        };
        if start < i {
            out.extend_from_slice(&bytes[start..i]);
        }
        if let Some(rep) = esc {
            out.extend_from_slice(rep);
            i += 1;
        } else if b < 0x20 {
            write_u16_escape(b as u16, out);
            i += 1;
        } else {
            let c = text[i..].chars().next().expect("valid UTF-8");
            let mut units = [0u16; 2];
            for unit in c.encode_utf16(&mut units) {
                write_u16_escape(*unit, out);
            }
            i += c.len_utf8();
        }
        start = i;
    }
    if start < bytes.len() {
        out.extend_from_slice(&bytes[start..]);
    }
    out.push(b'"');
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn php_default_flags() {
        let mut a = PhpArray::new();
        a.insert(
            Key::from_bytes(b"u".to_vec()),
            Value::String("é/€😀\u{1}".into()),
        );
        a.insert(Key::Int(24), Value::Array(PhpArray::new()));
        a.insert(Key::from_bytes(b"f".to_vec()), Value::Float(2.0));
        assert_eq!(
            encode(&Value::Array(a)).unwrap(),
            br#"{"u":"\u00e9\/\u20ac\ud83d\ude00\u0001","24":[],"f":2}"#
        );
    }
}
