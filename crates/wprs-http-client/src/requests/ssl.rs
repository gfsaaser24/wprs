//! `WpOrg\Requests\Ssl` and `WpOrg\Requests\Port`.
use super::{Thrown, input_validator, invalid_argument, string_of};
use wprs_php::{Key, PhpArray, Value};

const CLASS: &str = "WpOrg\\Requests\\Ssl";

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

/// `ip2long( $host ) !== false`: a dotted quad without leading zeros.
fn is_ipv4(host: &[u8]) -> bool {
    let parts: Vec<&[u8]> = host.split(|b| *b == b'.').collect();
    parts.len() == 4
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.len() <= 3
                && p.iter().all(u8::is_ascii_digit)
                && (p.len() == 1 || p[0] != b'0')
                && std::str::from_utf8(p)
                    .ok()
                    .and_then(|s| s.parse::<u32>().ok())
                    .is_some_and(|v| v <= 255)
        })
}

fn trim(bytes: &[u8]) -> &[u8] {
    wprs_php::functions::trim_default(bytes)
}

/// `verify_reference_name( $reference )`.
pub fn verify_reference_name(reference: &Value) -> Result<bool, Thrown> {
    if !input_validator::is_string_or_stringable(reference) {
        return Err(invalid_argument(
            CLASS,
            "verify_reference_name",
            1,
            "$reference",
            "string|Stringable",
            reference,
        ));
    }
    if matches!(reference, Value::String(s) if s.is_empty()) {
        return Ok(false);
    }
    let text = string_of(reference);
    // preg_match( '`\s`' ): space, \t, \n, \v (PCRE2), \f, \r.
    if text
        .iter()
        .any(|b| matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r'))
    {
        return Ok(false);
    }
    let mut parts: Vec<&[u8]> = text.split(|b| *b == b'.').collect();
    // $parts !== array_filter( $parts ): empty and "0" labels are falsy.
    if parts.iter().any(|p| p.is_empty() || *p == b"0") {
        return Ok(false);
    }
    let first = parts.remove(0);
    if first.contains(&b'*') && (first != b"*" || parts.len() < 2) {
        return Ok(false);
    }
    Ok(!parts.iter().any(|p| p.contains(&b'*')))
}

/// `match_domain( $host, $reference )`.
pub fn match_domain(host: &Value, reference: &Value) -> Result<bool, Thrown> {
    if !input_validator::is_string_or_stringable(host) {
        return Err(invalid_argument(
            CLASS,
            "match_domain",
            1,
            "$host",
            "string|Stringable",
            host,
        ));
    }
    if !verify_reference_name(reference)? {
        return Ok(false);
    }
    let (host, reference) = (string_of(host), string_of(reference));
    if host == reference {
        return Ok(true);
    }
    if !is_ipv4(&host) {
        let mut parts: Vec<&[u8]> = host.split(|b| *b == b'.').collect();
        parts[0] = b"*";
        if parts.join(&b'.') == reference {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `empty( $value )`.
fn empty(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) | Some(Value::Bool(false)) | Some(Value::Int(0)) => true,
        Some(Value::String(s)) => s.is_empty() || s == b"0",
        Some(Value::Float(f)) => *f == 0.0,
        Some(Value::Array(a)) => a.iter().next().is_none(),
        _ => false,
    }
}

fn nested<'a>(cert: &'a PhpArray, outer: &str, inner: &str) -> Option<&'a Value> {
    match cert.get(&key(outer)) {
        Some(Value::Array(a)) => a.get(&key(inner)),
        _ => None,
    }
}

/// `verify_certificate( $host, $cert )` for an array certificate.
pub fn verify_certificate(host: &Value, cert: &Value) -> Result<bool, Thrown> {
    if !input_validator::is_string_or_stringable(host) {
        return Err(invalid_argument(
            CLASS,
            "verify_certificate",
            1,
            "$host",
            "string|Stringable",
            host,
        ));
    }
    if !input_validator::has_array_access(cert) {
        return Err(invalid_argument(
            CLASS,
            "verify_certificate",
            2,
            "$cert",
            "array|ArrayAccess",
            cert,
        ));
    }
    let Value::Array(cert) = cert else {
        return Ok(false);
    };
    let mut has_dns_alt = false;
    let alt = nested(cert, "extensions", "subjectAltName");
    if !empty(alt) {
        let alt = string_of(alt.unwrap_or(&Value::Null));
        for altname in alt.split(|b| *b == b',') {
            let altname = trim(altname);
            if !altname.starts_with(b"DNS:") {
                continue;
            }
            has_dns_alt = true;
            let altname = trim(&altname[4..]).to_vec();
            if match_domain(host, &Value::String(altname))? {
                return Ok(true);
            }
        }
        if has_dns_alt {
            return Ok(false);
        }
    }
    let cn = nested(cert, "subject", "CN");
    if !empty(cn) {
        return match_domain(host, cn.unwrap_or(&Value::Null));
    }
    Ok(false)
}

/// `WpOrg\Requests\Port::get( $type )`.
pub fn port_get(kind: &Value) -> Result<i64, Thrown> {
    let Value::String(kind) = kind else {
        return Err(invalid_argument(
            "WpOrg\\Requests\\Port",
            "get",
            1,
            "$type",
            "string",
            kind,
        ));
    };
    let upper = String::from_utf8_lossy(&kind.to_ascii_uppercase()).into_owned();
    match upper.as_str() {
        "ACAP" => Ok(674),
        "DICT" => Ok(2628),
        "HTTP" => Ok(80),
        "HTTPS" => Ok(443),
        _ => Err(Thrown {
            class: "WpOrg\\Requests\\Exception",
            message: format!("Invalid port type ({upper}) passed"),
        }),
    }
}
