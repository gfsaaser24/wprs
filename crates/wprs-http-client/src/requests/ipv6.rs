//! `WpOrg\Requests\Ipv6`.
use super::{Thrown, VALUE_ERROR, input_validator, invalid_argument};
use wprs_php::Value;

const CLASS: &str = "WpOrg\\Requests\\Ipv6";

fn count(haystack: &[u8], needle: &[u8]) -> i64 {
    let mut n = 0;
    let mut at = 0;
    while let Some(found) = haystack[at..]
        .windows(needle.len())
        .position(|w| w == needle)
    {
        n += 1;
        at += found + needle.len();
    }
    n
}

fn repeat(unit: &[u8], times: i64) -> Result<Vec<u8>, Thrown> {
    if times < 0 {
        return Err(Thrown {
            class: VALUE_ERROR,
            message: "str_repeat(): Argument #2 ($times) must be greater than or equal to 0"
                .to_owned(),
        });
    }
    Ok(unit.repeat(times as usize))
}

fn to_string(ip: &Value) -> Vec<u8> {
    super::string_of(ip)
}

/// `uncompress( $ip )`.
pub fn uncompress(ip: &Value) -> Result<Vec<u8>, Thrown> {
    if !input_validator::is_string_or_stringable(ip) {
        return Err(invalid_argument(
            CLASS,
            "uncompress",
            1,
            "$ip",
            "string|Stringable",
            ip,
        ));
    }
    let ip = to_string(ip);
    if count(&ip, b"::") != 1 {
        return Ok(ip);
    }
    let at = ip.windows(2).position(|w| w == b"::").unwrap_or(0);
    let (ip1, ip2) = (&ip[..at], &ip[at + 2..]);
    let c1 = if ip1.is_empty() { -1 } else { count(ip1, b":") };
    let mut c2 = if ip2.is_empty() { -1 } else { count(ip2, b":") };
    if ip2.contains(&b'.') {
        c2 += 1;
    }
    let fill = if c1 == -1 && c2 == -1 {
        return Ok(b"0:0:0:0:0:0:0:0".to_vec());
    } else if c1 == -1 {
        repeat(b"0:", 7 - c2)?
    } else if c2 == -1 {
        repeat(b":0", 7 - c1)?
    } else {
        let mut fill = b":".to_vec();
        fill.extend(repeat(b"0:", 6 - c2 - c1)?);
        fill
    };
    // str_replace( '::', $fill, $ip ): the only '::' in the string.
    let mut out = ip[..at].to_vec();
    out.extend(fill);
    out.extend(&ip[at + 2..]);
    Ok(out)
}

/// `split_v6_v4( $ip )`.
fn split_v6_v4(ip: &[u8]) -> (Vec<u8>, Vec<u8>) {
    if ip.contains(&b'.') {
        let pos = ip.iter().rposition(|b| *b == b':');
        match pos {
            Some(pos) => (ip[..pos].to_vec(), ip[pos + 1..].to_vec()),
            // strrpos() false: substr( $ip, 0, false ) is '' and substr( $ip, 1 ).
            None => (Vec::new(), ip.get(1..).unwrap_or_default().to_vec()),
        }
    } else {
        (ip.to_vec(), Vec::new())
    }
}

/// `compress( $ip )`.
pub fn compress(ip: &Value) -> Result<Vec<u8>, Thrown> {
    let ip = uncompress(ip)?;
    let (v6, v4) = split_v6_v4(&ip);
    let (mut part, _) = wprs_php::pcre::preg_replace(b"/(^|:)0+([0-9])/", b"\\1\\2", &v6, None)
        .map_err(|e| Thrown {
            class: "Error",
            message: format!("{e:?}"),
        })?;
    let matches =
        wprs_php::pcre::preg_match_all(b"/(?:^|:)(?:0(?::|$))+/", &part).unwrap_or_default();
    if !matches.is_empty() {
        let (mut max, mut pos) = (0usize, None);
        for groups in &matches {
            if let Some(Some((start, end))) = groups.first()
                && end - start > max
            {
                max = end - start;
                pos = Some(*start);
            }
        }
        if let Some(pos) = pos {
            let mut replaced = part[..pos].to_vec();
            replaced.extend(b"::");
            replaced.extend(&part[pos + max..]);
            part = replaced;
        }
    }
    if v4.is_empty() {
        Ok(part)
    } else {
        let mut out = part;
        out.push(b':');
        out.extend(v4);
        Ok(out)
    }
}

/// `check_ipv6( $ip )`.
pub fn check_ipv6(ip: &Value) -> Result<bool, Thrown> {
    let ip = uncompress(ip)?;
    let (v6, v4) = split_v6_v4(&ip);
    let v6: Vec<&[u8]> = v6.split(|b| *b == b':').collect();
    let v4: Vec<&[u8]> = v4.split(|b| *b == b'.').collect();
    if !((v6.len() == 8 && v4.len() == 1) || (v6.len() == 6 && v4.len() == 4)) {
        return Ok(false);
    }
    for part in &v6 {
        if part.is_empty() || part.len() > 4 {
            return Ok(false);
        }
        let trimmed: &[u8] = {
            let start = part.iter().position(|b| *b != b'0').unwrap_or(part.len());
            &part[start..]
        };
        let trimmed: &[u8] = if trimmed.is_empty() { b"0" } else { trimmed };
        // hexdec() skips characters that are not hex digits.
        let value = trimmed
            .iter()
            .filter_map(|b| (*b as char).to_digit(16))
            .fold(0u64, |acc, d| acc * 16 + u64::from(d));
        let lower = trimmed.to_ascii_lowercase();
        if format!("{value:x}").as_bytes() != lower.as_slice() || value > 0xFFFF {
            return Ok(false);
        }
    }
    if v4.len() == 4 {
        for part in &v4 {
            // (string) (int) $part === $part with 0 <= value <= 255.
            let canonical = !part.is_empty()
                && part.iter().all(u8::is_ascii_digit)
                && (part.len() == 1 || part[0] != b'0')
                && part.len() <= 3
                && std::str::from_utf8(part)
                    .ok()
                    .and_then(|s| s.parse::<u32>().ok())
                    .is_some_and(|v| v <= 255);
            if !canonical {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// `SimplePie\Net\IPv6`: the same algorithms over `string` parameters (the
/// calls are weakly typed: scalars and Stringable objects coerce) and an
/// `assert()` in `split_v6_v4`.
pub mod simplepie {
    use super::super::{Thrown, input_validator, string_of, zend_type};
    use wprs_php::Value;

    fn string_arg(class_method: &str, ip: &Value) -> Result<Value, Thrown> {
        match ip {
            Value::String(_) => Ok(ip.clone()),
            Value::Int(_) | Value::Float(_) | Value::Bool(_) => {
                Ok(Value::String(ip.to_string_bytes()))
            }
            other if input_validator::is_stringable_object(other) => {
                Ok(Value::String(string_of(other)))
            }
            other => Err(Thrown {
                class: "TypeError",
                message: format!(
                    "SimplePie\\Net\\IPv6::{class_method}(): Argument #1 ($ip) must be of type string, {} given",
                    zend_type(other)
                ),
            }),
        }
    }

    /// `assert( $pos !== false )` of `split_v6_v4()`.
    fn assert_colon(ip: &Value) -> Result<(), Thrown> {
        let text = super::uncompress(ip)?;
        if text.contains(&b'.') && !text.contains(&b':') {
            return Err(Thrown {
                class: "AssertionError",
                message: "For PHPStan: IPv6 address must contain colon, since split_v6_v4 is only ever called after uncompress.".to_owned(),
            });
        }
        Ok(())
    }

    pub fn uncompress(ip: &Value) -> Result<Vec<u8>, Thrown> {
        super::uncompress(&string_arg("uncompress", ip)?)
    }

    pub fn compress(ip: &Value) -> Result<Vec<u8>, Thrown> {
        let ip = string_arg("compress", ip)?;
        assert_colon(&ip)?;
        super::compress(&ip)
    }

    pub fn check_ipv6(ip: &Value) -> Result<bool, Thrown> {
        let ip = string_arg("check_ipv6", ip)?;
        assert_colon(&ip)?;
        super::check_ipv6(&ip)
    }

    pub fn check_ipv6_alias(ip: &Value) -> Result<bool, Thrown> {
        let ip = string_arg("checkIPv6", ip)?;
        assert_colon(&ip)?;
        super::check_ipv6(&ip)
    }
}
