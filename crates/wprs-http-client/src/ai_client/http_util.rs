//! PHP builtins the `Providers\Http` DTOs call: `json_encode(.., JSON_THROW_ON_ERROR)`
//! and `http_build_query()`, both with PHP 8.3 default ini values.
use wprs_php::{Key, PhpArray, Value};

/// A `json_encode()` failure: `(json_last_error() code, message)`.
pub type JsonError = (i64, &'static str);

const ERR_UTF8: JsonError = (
    5,
    "Malformed UTF-8 characters, possibly incorrectly encoded",
);
const ERR_INF_NAN: JsonError = (7, "Inf and NaN cannot be JSON encoded");
const ERR_DEPTH: JsonError = (1, "Maximum stack depth exceeded");

/// `json_encode( $value, JSON_THROW_ON_ERROR )` with `serialize_precision = -1`.
pub fn json_encode(value: &Value) -> Result<Vec<u8>, JsonError> {
    let mut out = Vec::new();
    encode(value, 0, &mut out)?;
    Ok(out)
}

fn is_list(arr: &PhpArray) -> bool {
    arr.iter()
        .enumerate()
        .all(|(i, (k, _))| matches!(k, Key::Int(n) if *n == i as i64))
}

fn encode(value: &Value, depth: usize, out: &mut Vec<u8>) -> Result<(), JsonError> {
    match value {
        Value::Null => out.extend_from_slice(b"null"),
        Value::Bool(true) => out.extend_from_slice(b"true"),
        Value::Bool(false) => out.extend_from_slice(b"false"),
        Value::Int(i) => out.extend_from_slice(i.to_string().as_bytes()),
        Value::Float(f) => out.extend_from_slice(json_float(*f)?.as_bytes()),
        Value::String(s) => encode_string(s, out)?,
        Value::Array(arr) => {
            if depth >= 512 {
                return Err(ERR_DEPTH);
            }
            if is_list(arr) {
                out.push(b'[');
                for (i, (_, v)) in arr.iter().enumerate() {
                    if i > 0 {
                        out.push(b',');
                    }
                    encode(v, depth + 1, out)?;
                }
                out.push(b']');
            } else {
                encode_object(arr, depth, out)?;
            }
        }
        Value::Object { properties, .. } => {
            if depth >= 512 {
                return Err(ERR_DEPTH);
            }
            encode_object(properties, depth, out)?;
        }
    }
    Ok(())
}

fn encode_object(arr: &PhpArray, depth: usize, out: &mut Vec<u8>) -> Result<(), JsonError> {
    out.push(b'{');
    for (i, (k, v)) in arr.iter().enumerate() {
        if i > 0 {
            out.push(b',');
        }
        match k {
            Key::Int(n) => encode_string(n.to_string().as_bytes(), out)?,
            Key::String(s) => encode_string(s, out)?,
        }
        out.push(b':');
        encode(v, depth + 1, out)?;
    }
    out.push(b'}');
    Ok(())
}

fn encode_string(s: &[u8], out: &mut Vec<u8>) -> Result<(), JsonError> {
    let text = std::str::from_utf8(s).map_err(|_| ERR_UTF8)?;
    out.push(b'"');
    for c in text.chars() {
        match c {
            '"' => out.extend_from_slice(b"\\\""),
            '\\' => out.extend_from_slice(b"\\\\"),
            '/' => out.extend_from_slice(b"\\/"),
            '\u{8}' => out.extend_from_slice(b"\\b"),
            '\u{c}' => out.extend_from_slice(b"\\f"),
            '\n' => out.extend_from_slice(b"\\n"),
            '\r' => out.extend_from_slice(b"\\r"),
            '\t' => out.extend_from_slice(b"\\t"),
            c if (c as u32) < 0x20 => {
                out.extend_from_slice(format!("\\u{:04x}", c as u32).as_bytes())
            }
            c if c.is_ascii() => out.push(c as u8),
            c => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    out.extend_from_slice(format!("\\u{unit:04x}").as_bytes());
                }
            }
        }
    }
    out.push(b'"');
    Ok(())
}

/// PHP's shortest round-trip float text (`php_gcvt( value, 17, '.', 'e' )`).
fn json_float(f: f64) -> Result<String, JsonError> {
    if !f.is_finite() {
        return Err(ERR_INF_NAN);
    }
    if f == 0.0 {
        return Ok(if f.is_sign_negative() { "-0" } else { "0" }.to_owned());
    }
    let sign = if f < 0.0 { "-" } else { "" };
    let sci = format!("{:e}", f.abs());
    let (mant, exp) = sci.split_once('e').expect("exponent");
    let exp: i32 = exp.parse().expect("exponent digits");
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let decpt = exp + 1;
    let body = if !(-3..=17).contains(&decpt) {
        let (first, rest) = digits.split_at(1);
        let rest = if rest.is_empty() { "0" } else { rest };
        format!(
            "{first}.{rest}e{}{}",
            if exp < 0 { '-' } else { '+' },
            exp.abs()
        )
    } else if decpt <= 0 {
        format!("0.{}{digits}", "0".repeat((-decpt) as usize))
    } else if digits.len() as i32 <= decpt {
        format!(
            "{digits}{}",
            "0".repeat((decpt - digits.len() as i32) as usize)
        )
    } else {
        let (int, frac) = digits.split_at(decpt as usize);
        format!("{int}.{frac}")
    };
    Ok(format!("{sign}{body}"))
}

/// `urlencode()`.
pub fn urlencode(bytes: &[u8]) -> String {
    let mut out = String::new();
    for &b in bytes {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// `http_build_query( $data )` for an array (default separator, `PHP_QUERY_RFC1738`).
pub fn http_build_query(data: &PhpArray) -> Vec<u8> {
    let mut parts: Vec<String> = Vec::new();
    build(data, None, &mut parts);
    parts.join("&").into_bytes()
}

fn key_text(k: &Key) -> Vec<u8> {
    match k {
        Key::Int(n) => n.to_string().into_bytes(),
        Key::String(s) => s.clone(),
    }
}

fn build(arr: &PhpArray, prefix: Option<&str>, parts: &mut Vec<String>) {
    for (k, v) in arr.iter() {
        let enc = urlencode(&key_text(k));
        let name = match prefix {
            None => enc,
            Some(p) => format!("{p}%5B{enc}%5D"),
        };
        match v {
            Value::Null => {}
            Value::Array(a) => build(a, Some(&name), parts),
            Value::Object { properties, .. } => build(properties, Some(&name), parts),
            Value::Bool(b) => parts.push(format!("{name}={}", if *b { "1" } else { "0" })),
            Value::Int(i) => parts.push(format!("{name}={i}")),
            Value::Float(_) | Value::String(_) => {
                parts.push(format!("{name}={}", urlencode(&v.to_string_bytes())));
            }
        }
    }
}
