//! PHP's `json_decode()` (ext/json scanner and parser) for the associative
//! form: the same values, the same `json_last_error()` codes and the same
//! order of error detection.
use crate::value::{Key, PhpArray, Value};

pub const JSON_ERROR_NONE: i64 = 0;
pub const JSON_ERROR_DEPTH: i64 = 1;
pub const JSON_ERROR_CTRL_CHAR: i64 = 3;
pub const JSON_ERROR_SYNTAX: i64 = 4;
pub const JSON_ERROR_UTF8: i64 = 5;
pub const JSON_ERROR_UTF16: i64 = 10;

/// `json_decode( $json, true, $depth, $flags )` with JSON_OBJECT_AS_ARRAY.
/// `substitute` is JSON_INVALID_UTF8_SUBSTITUTE. Errors are the
/// `json_last_error()` code.
pub fn json_decode_assoc(json: &[u8], depth: usize, substitute: bool) -> Result<Value, i64> {
    let mut parser = Parser {
        text: json,
        at: 0,
        depth: 0,
        max_depth: depth,
        substitute,
    };
    let value = parser.value()?;
    parser.skip_whitespace();
    if parser.at < json.len() {
        return Err(parser.token_error());
    }
    Ok(value)
}

struct Parser<'a> {
    text: &'a [u8],
    at: usize,
    depth: usize,
    max_depth: usize,
    substitute: bool,
}

/// The length of a well-formed UTF-8 sequence at the start of `bytes`, as
/// the scanner's UTF8 rule accepts it.
fn utf8_length(bytes: &[u8]) -> Option<usize> {
    let tail = |i: usize| bytes.get(i).is_some_and(|b| (0x80..=0xBF).contains(b));
    let b0 = *bytes.first()?;
    match b0 {
        0x00..=0x7F => Some(1),
        0xC2..=0xDF if tail(1) => Some(2),
        0xE0 if bytes.get(1).is_some_and(|b| (0xA0..=0xBF).contains(b)) && tail(2) => Some(3),
        0xE1..=0xEC | 0xEE | 0xEF if tail(1) && tail(2) => Some(3),
        0xED if bytes.get(1).is_some_and(|b| (0x80..=0x9F).contains(b)) && tail(2) => Some(3),
        0xF0 if bytes.get(1).is_some_and(|b| (0x90..=0xBF).contains(b)) && tail(2) && tail(3) => {
            Some(4)
        }
        0xF1..=0xF3 if tail(1) && tail(2) && tail(3) => Some(4),
        0xF4 if bytes.get(1).is_some_and(|b| (0x80..=0x8F).contains(b)) && tail(2) && tail(3) => {
            Some(4)
        }
        _ => None,
    }
}

fn hex4(bytes: &[u8]) -> Option<u32> {
    if bytes.len() < 4 {
        return None;
    }
    let mut value = 0u32;
    for b in &bytes[..4] {
        value = value * 16 + (*b as char).to_digit(16)?;
    }
    Some(value)
}

fn push_utf8(out: &mut Vec<u8>, code: u32) {
    let c = char::from_u32(code).unwrap_or('\u{FFFD}');
    let mut buf = [0u8; 4];
    out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
}

impl Parser<'_> {
    fn skip_whitespace(&mut self) {
        while self
            .text
            .get(self.at)
            .is_some_and(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r'))
        {
            self.at += 1;
        }
    }

    /// The error for the token at `at` when it is not what the grammar wants.
    fn token_error(&self) -> i64 {
        let rest = &self.text[self.at..];
        match rest.first() {
            None => JSON_ERROR_SYNTAX,
            // A NUL inside the input (not the terminator) and other control
            // characters are scanner errors.
            Some(b) if *b < 0x20 => JSON_ERROR_CTRL_CHAR,
            Some(_) => {
                if utf8_length(rest).is_some() {
                    JSON_ERROR_SYNTAX
                } else {
                    JSON_ERROR_UTF8
                }
            }
        }
    }

    /// Scans the next token kind without consuming container punctuation:
    /// strings, numbers and literals are complete tokens.
    fn value(&mut self) -> Result<Value, i64> {
        self.skip_whitespace();
        let Some(&b) = self.text.get(self.at) else {
            return Err(JSON_ERROR_SYNTAX);
        };
        match b {
            b'{' => self.object(),
            b'[' => self.array(),
            b'"' => Ok(Value::String(self.string()?)),
            b'-' | b'0'..=b'9' => self.number(),
            b't' if self.text[self.at..].starts_with(b"true") => {
                self.at += 4;
                Ok(Value::Bool(true))
            }
            b'f' if self.text[self.at..].starts_with(b"false") => {
                self.at += 5;
                Ok(Value::Bool(false))
            }
            b'n' if self.text[self.at..].starts_with(b"null") => {
                self.at += 4;
                Ok(Value::Null)
            }
            _ => Err(self.token_error()),
        }
    }

    fn enter(&mut self) -> Result<(), i64> {
        self.depth += 1;
        // PHP_JSON_PARSER_CHECK_DEPTH: a container may not reach `depth`.
        if self.depth >= self.max_depth {
            return Err(JSON_ERROR_DEPTH);
        }
        Ok(())
    }

    fn array(&mut self) -> Result<Value, i64> {
        self.enter()?;
        self.at += 1;
        let mut array = PhpArray::new();
        self.skip_whitespace();
        if self.text.get(self.at) == Some(&b']') {
            self.at += 1;
            self.depth -= 1;
            return Ok(Value::Array(array));
        }
        let mut index = 0i64;
        loop {
            let value = self.value()?;
            array.insert(Key::Int(index), value);
            index += 1;
            self.skip_whitespace();
            match self.text.get(self.at) {
                Some(b',') => self.at += 1,
                Some(b']') => {
                    self.at += 1;
                    break;
                }
                _ => return Err(self.token_error()),
            }
        }
        self.depth -= 1;
        Ok(Value::Array(array))
    }

    fn object(&mut self) -> Result<Value, i64> {
        self.enter()?;
        self.at += 1;
        let mut object = PhpArray::new();
        self.skip_whitespace();
        if self.text.get(self.at) == Some(&b'}') {
            self.at += 1;
            self.depth -= 1;
            return Ok(Value::Array(object));
        }
        loop {
            self.skip_whitespace();
            if self.text.get(self.at) != Some(&b'"') {
                return Err(self.token_error());
            }
            let key = self.string()?;
            self.skip_whitespace();
            if self.text.get(self.at) != Some(&b':') {
                return Err(self.token_error());
            }
            self.at += 1;
            let value = self.value()?;
            object.insert(Key::from_bytes(key), value);
            self.skip_whitespace();
            match self.text.get(self.at) {
                Some(b',') => self.at += 1,
                Some(b'}') => {
                    self.at += 1;
                    break;
                }
                _ => return Err(self.token_error()),
            }
        }
        self.depth -= 1;
        Ok(Value::Array(object))
    }

    fn number(&mut self) -> Result<Value, i64> {
        let start = self.at;
        let text = self.text;
        let mut at = start;
        if text.get(at) == Some(&b'-') {
            at += 1;
        }
        match text.get(at) {
            Some(b'0') => at += 1,
            Some(b'1'..=b'9') => {
                while text.get(at).is_some_and(u8::is_ascii_digit) {
                    at += 1;
                }
            }
            // A lone "-": not a token.
            _ => return Err(JSON_ERROR_SYNTAX),
        }
        let int_end = at;
        let mut is_float = false;
        if text.get(at) == Some(&b'.') && text.get(at + 1).is_some_and(u8::is_ascii_digit) {
            at += 1;
            while text.get(at).is_some_and(u8::is_ascii_digit) {
                at += 1;
            }
            is_float = true;
        }
        if matches!(text.get(at), Some(b'e' | b'E')) {
            let mut exp = at + 1;
            if matches!(text.get(exp), Some(b'+' | b'-')) {
                exp += 1;
            }
            if text.get(exp).is_some_and(u8::is_ascii_digit) {
                while text.get(exp).is_some_and(u8::is_ascii_digit) {
                    exp += 1;
                }
                at = exp;
                is_float = true;
            }
        }
        self.at = at;
        let literal = std::str::from_utf8(&text[start..at]).map_err(|_| JSON_ERROR_SYNTAX)?;
        if !is_float {
            debug_assert_eq!(int_end, at);
            if let Ok(n) = literal.parse::<i64>() {
                return Ok(Value::Int(n));
            }
        }
        // Big integers and floats: zend_strtod.
        Ok(Value::Float(literal.parse::<f64>().unwrap_or(0.0)))
    }

    /// A string token, from its opening quote; the cursor ends after it.
    fn string(&mut self) -> Result<Vec<u8>, i64> {
        let text = self.text;
        let mut at = self.at + 1;
        let mut out = Vec::new();
        loop {
            let Some(&b) = text.get(at) else {
                // The terminating NUL matches the CTRL rule.
                return Err(JSON_ERROR_CTRL_CHAR);
            };
            match b {
                b'"' => {
                    self.at = at + 1;
                    return Ok(out);
                }
                0x00..=0x1F => return Err(JSON_ERROR_CTRL_CHAR),
                b'\\' => {
                    let Some(&e) = text.get(at + 1) else {
                        return Err(JSON_ERROR_SYNTAX);
                    };
                    let simple = match e {
                        b'"' => Some(b'"'),
                        b'\\' => Some(b'\\'),
                        b'/' => Some(b'/'),
                        b'b' => Some(0x08),
                        b'f' => Some(0x0C),
                        b'n' => Some(b'\n'),
                        b'r' => Some(b'\r'),
                        b't' => Some(b'\t'),
                        _ => None,
                    };
                    if let Some(c) = simple {
                        out.push(c);
                        at += 2;
                        continue;
                    }
                    if e != b'u' {
                        return Err(JSON_ERROR_SYNTAX);
                    }
                    let Some(code) = hex4(&text[at + 2..]) else {
                        return Err(JSON_ERROR_SYNTAX);
                    };
                    if (0xD800..=0xDBFF).contains(&code)
                        && text.get(at + 6) == Some(&b'\\')
                        && text.get(at + 7) == Some(&b'u')
                        && let Some(low) = hex4(&text[at + 8..])
                        && (0xDC00..=0xDFFF).contains(&low)
                    {
                        let combined = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                        push_utf8(&mut out, combined);
                        at += 12;
                        continue;
                    }
                    if (0xD800..=0xDFFF).contains(&code) {
                        return Err(JSON_ERROR_UTF16);
                    }
                    push_utf8(&mut out, code);
                    at += 6;
                }
                _ => match utf8_length(&text[at..]) {
                    Some(n) => {
                        out.extend_from_slice(&text[at..at + n]);
                        at += n;
                    }
                    None => {
                        if !self.substitute {
                            return Err(JSON_ERROR_UTF8);
                        }
                        out.extend_from_slice("\u{FFFD}".as_bytes());
                        at += 1;
                    }
                },
            }
        }
    }
}
