//! `WpOrg\Requests\IdnaEncoder`: hostnames to ASCII with Punycode.
use super::{Thrown, input_validator, invalid_argument, string_of};
use wprs_php::Value;

const CLASS: &str = "WpOrg\\Requests\\IdnaEncoder";
const MAX_LENGTH: usize = 64;
const BASE: i64 = 36;
const TMIN: i64 = 1;
const TMAX: i64 = 26;
const SKEW: i64 = 38;
const DAMP: i64 = 700;
const INITIAL_BIAS: i64 = 72;
const INITIAL_N: i64 = 128;

fn exception(message: impl Into<String>) -> Thrown {
    Thrown {
        class: "WpOrg\\Requests\\Exception",
        message: message.into(),
    }
}

/// `encode( $hostname )`.
pub fn encode(hostname: &Value) -> Result<Vec<u8>, Thrown> {
    if !input_validator::is_string_or_stringable(hostname) {
        return Err(invalid_argument(
            CLASS,
            "encode",
            1,
            "$hostname",
            "string|Stringable",
            hostname,
        ));
    }
    let hostname = string_of(hostname);
    let mut out: Vec<Vec<u8>> = Vec::new();
    for part in hostname.split(|b| *b == b'.') {
        out.push(to_ascii(part)?);
    }
    Ok(out.join(&b'.'))
}

/// `to_ascii( $text )`.
pub fn to_ascii(text: &[u8]) -> Result<Vec<u8>, Thrown> {
    if is_ascii(text) {
        if text.len() < MAX_LENGTH {
            return Ok(text.to_vec());
        }
        return Err(exception("Provided string is too long"));
    }
    let text = nameprep(text);
    if is_ascii(&text) {
        if text.len() < MAX_LENGTH {
            return Ok(text);
        }
        return Err(exception("Prepared string is too long"));
    }
    if text.starts_with(b"xn--") {
        return Err(exception("Provided string begins with ACE prefix"));
    }
    let mut encoded = b"xn--".to_vec();
    encoded.extend(punycode_encode(&text)?);
    if encoded.len() < MAX_LENGTH {
        return Ok(encoded);
    }
    Err(exception("Encoded string is too long"))
}

/// `is_ascii( $text )`.
pub fn is_ascii(text: &[u8]) -> bool {
    text.iter().all(|b| *b < 0x80)
}

/// `nameprep( $text )`.
pub fn nameprep(text: &[u8]) -> Vec<u8> {
    text.to_vec()
}

/// `utf8_to_codepoints( $input )`.
pub fn utf8_to_codepoints(input: &[u8]) -> Result<Vec<i64>, Thrown> {
    let invalid = || exception("Invalid Unicode codepoint");
    let mut codepoints = Vec::new();
    let strlen = input.len();
    let mut position = 0usize;
    while position < strlen {
        let value = i64::from(input[position]);
        let (mut character, length, mut remaining);
        if !value & 0x80 == 0x80 && value & 0x80 == 0 {
            character = value;
            length = 1;
            remaining = 0;
        } else if value & 0xE0 == 0xC0 {
            character = (value & 0x1F) << 6;
            length = 2;
            remaining = 1;
        } else if value & 0xF0 == 0xE0 {
            character = (value & 0x0F) << 12;
            length = 3;
            remaining = 2;
        } else if value & 0xF8 == 0xF0 {
            character = (value & 0x07) << 18;
            length = 4;
            remaining = 3;
        } else {
            return Err(invalid());
        }
        if remaining > 0 {
            if position + length > strlen {
                return Err(invalid());
            }
            position += 1;
            while remaining > 0 {
                let value = i64::from(input[position]);
                if value & 0xC0 != 0x80 {
                    return Err(invalid());
                }
                remaining -= 1;
                character |= (value & 0x3F) << (remaining * 6);
                position += 1;
            }
            position -= 1;
        }
        if (length > 1 && character <= 0x7F)
            || (length > 2 && character <= 0x7FF)
            || (length > 3 && character <= 0xFFFF)
            || (character & 0xFFFE) == 0xFFFE
            || (0xFDD0..=0xFDEF).contains(&character)
            || ((character > 0xD7FF && character < 0xF900)
                || character < 0x20
                || (character > 0x7E && character < 0xA0)
                || character > 0xEFFFD)
        {
            return Err(invalid());
        }
        codepoints.push(character);
        position += 1;
    }
    Ok(codepoints)
}

/// `digit_to_char( $digit )`.
pub fn digit_to_char(digit: i64) -> Result<u8, Thrown> {
    if !(0..=35).contains(&digit) {
        return Err(exception(format!("Invalid digit {digit}")));
    }
    Ok(b"abcdefghijklmnopqrstuvwxyz0123456789"[digit as usize])
}

/// `adapt( $delta, $numpoints, $firsttime )`: a float in PHP.
pub fn adapt(delta: i64, numpoints: i64, firsttime: bool) -> Result<f64, Thrown> {
    let mut delta = if firsttime {
        (delta as f64 / DAMP as f64).floor()
    } else {
        (delta as f64 / 2.0).floor()
    };
    if numpoints == 0 {
        return Err(Thrown {
            class: "DivisionByZeroError",
            message: "Division by zero".to_owned(),
        });
    }
    delta += (delta / numpoints as f64).floor();
    let mut k = 0i64;
    let max = (((BASE - TMIN) * TMAX) as f64 / 2.0).floor();
    while delta > max {
        delta = (delta / (BASE - TMIN) as f64).floor();
        k += BASE;
    }
    Ok(k as f64 + (((BASE - TMIN + 1) as f64 * delta) / (delta + SKEW as f64)).floor())
}

/// `punycode_encode( $input )`.
pub fn punycode_encode(input: &[u8]) -> Result<Vec<u8>, Thrown> {
    let mut output: Vec<u8> = Vec::new();
    let mut n = INITIAL_N;
    let mut delta = 0i64;
    let mut bias = INITIAL_BIAS;
    let mut h = 0i64;
    let codepoints = utf8_to_codepoints(input)?;
    let mut extended: Vec<i64> = Vec::new();
    for ch in &codepoints {
        if *ch < 128 {
            output.push(*ch as u8);
            h += 1;
        } else if *ch < n {
            return Err(exception("Invalid character"));
        } else if !extended.contains(ch) {
            extended.push(*ch);
        }
    }
    extended.sort_unstable();
    let b = h;
    if !output.is_empty() {
        output.push(b'-');
    }
    let count = codepoints.len() as i64;
    let mut extended = extended.into_iter();
    while h < count {
        let m = extended.next().unwrap_or(0);
        delta += (m - n) * (h + 1);
        n = m;
        for c in &codepoints {
            if *c < n {
                delta += 1;
            } else if *c == n {
                let mut q = delta;
                let mut k = BASE;
                loop {
                    let t = if k <= bias + TMIN {
                        TMIN
                    } else if k >= bias + TMAX {
                        TMAX
                    } else {
                        k - bias
                    };
                    if q < t {
                        break;
                    }
                    let digit = t + ((q - t) % (BASE - t));
                    output.push(digit_to_char(digit)?);
                    q = ((q - t) as f64 / (BASE - t) as f64).floor() as i64;
                    k += BASE;
                }
                output.push(digit_to_char(q)?);
                bias = adapt(delta, h + 1, h == b)? as i64;
                delta = 0;
                h += 1;
            }
        }
        delta += 1;
        n += 1;
    }
    Ok(output)
}
