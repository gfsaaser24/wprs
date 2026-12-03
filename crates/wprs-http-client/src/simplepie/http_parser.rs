//! `SimplePie\HTTP\Parser`: the status line, headers and body of a raw HTTP response.
use super::strings::{char_at, strcspn, strpos, strspn, strtolower, substr, trim, truthy};
use crate::requests::Thrown;
use wprs_php::{Key, PhpArray, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    HttpVersion,
    Status,
    Reason,
    NewLine,
    Body,
    Name,
    Value,
    ValueChar,
    Quote,
    QuoteEscaped,
    QuoteChar,
    Chunked,
    Emit,
    /// `STATE_ERROR` is `false`.
    Error,
}

const STATES: [(State, &str); 13] = [
    (State::HttpVersion, "http_version"),
    (State::Status, "status"),
    (State::Reason, "reason"),
    (State::NewLine, "new_line"),
    (State::Body, "body"),
    (State::Name, "name"),
    (State::Value, "value"),
    (State::ValueChar, "value_char"),
    (State::Quote, "quote"),
    (State::QuoteEscaped, "quote_escaped"),
    (State::QuoteChar, "quote_char"),
    (State::Chunked, "chunked"),
    (State::Emit, "emit"),
];

impl State {
    pub fn name(self) -> Option<&'static str> {
        STATES.iter().find(|(s, _)| *s == self).map(|(_, n)| *n)
    }

    pub fn from_name(name: Option<&[u8]>) -> Option<State> {
        let Some(name) = name else {
            return Some(State::Error);
        };
        STATES
            .iter()
            .find(|(_, n)| n.as_bytes() == name)
            .map(|(s, _)| *s)
    }
}

#[derive(Clone, Debug)]
pub struct Parser {
    pub http_version: f64,
    pub status_code: i64,
    pub reason: Vec<u8>,
    psr7_compatible: bool,
    pub headers: PhpArray,
    pub body: Vec<u8>,
    pub state: State,
    pub data: Vec<u8>,
    pub data_length: usize,
    pub position: usize,
    pub name: Vec<u8>,
    pub value: Vec<u8>,
}

fn key(name: &[u8]) -> Key {
    Key::from_bytes(name.to_vec())
}

impl Parser {
    /// `new Parser( $data, $psr7Compatible )`.
    pub fn new(data: &[u8], psr7_compatible: bool) -> Self {
        Parser {
            http_version: 0.0,
            status_code: 0,
            reason: Vec::new(),
            psr7_compatible,
            headers: PhpArray::new(),
            body: Vec::new(),
            state: State::HttpVersion,
            data: data.to_vec(),
            data_length: data.len(),
            position: 0,
            name: Vec::new(),
            value: Vec::new(),
        }
    }

    /// `get_object_vars( $parser )`.
    pub fn properties(&self) -> Value {
        let mut out = PhpArray::new();
        let mut put = |name: &str, value: Value| {
            out.insert(Key::from_bytes(name.as_bytes().to_vec()), value);
        };
        put("http_version", Value::Float(self.http_version));
        put("status_code", Value::Int(self.status_code));
        put("reason", Value::String(self.reason.clone()));
        put("psr7Compatible", Value::Bool(self.psr7_compatible));
        put("headers", Value::Array(self.headers.clone()));
        put("body", Value::String(self.body.clone()));
        put(
            "state",
            self.state
                .name()
                .map_or(Value::Bool(false), |n| Value::String(n.as_bytes().to_vec())),
        );
        put("data", Value::String(self.data.clone()));
        put("data_length", Value::Int(self.data_length as i64));
        put("position", Value::Int(self.position as i64));
        put("name", Value::String(self.name.clone()));
        put("value", Value::String(self.value.clone()));
        Value::Array(out)
    }

    /// `parse()`.
    pub fn parse(&mut self) -> Result<bool, Thrown> {
        while self.state != State::Error && self.state != State::Emit && self.has_data() {
            self.step()?;
        }
        self.data.clear();
        if self.state == State::Emit || self.state == State::Body {
            return Ok(true);
        }
        self.http_version = 0.0;
        self.status_code = 0;
        self.reason.clear();
        self.headers = PhpArray::new();
        self.body.clear();
        Ok(false)
    }

    /// `$this->$state()`.
    pub fn step(&mut self) -> Result<(), Thrown> {
        match self.state {
            State::HttpVersion => self.http_version(),
            State::Status => self.status(),
            State::Reason => self.reason(),
            State::NewLine => self.new_line(),
            State::Body => self.body(),
            State::Name => self.name(),
            State::Value => self.value(),
            State::ValueChar => self.value_char(),
            State::Quote => self.quote(),
            State::QuoteEscaped => self.quote_escaped(),
            State::QuoteChar => self.quote_char(),
            State::Chunked => return self.chunked(),
            State::Emit | State::Error => {}
        }
        Ok(())
    }

    pub fn has_data(&self) -> bool {
        self.position < self.data_length
    }

    pub fn is_linear_whitespace(&self) -> bool {
        let here = char_at(&self.data, self.position);
        here == b"\x09"
            || here == b" "
            || (here == b"\x0A" && {
                let next = char_at(&self.data, self.position + 1);
                next == b"\x09" || next == b" "
            })
    }

    pub fn http_version(&mut self) {
        if strpos(&self.data, b"\x0A", 0).is_some()
            && strtolower(&substr(&self.data, 0, Some(5))) == b"http/"
        {
            let len = strspn(&self.data, b"0123456789.", 5);
            let version = substr(&self.data, 5, Some(len));
            self.position += 5 + len;
            if version.iter().filter(|b| **b == b'.').count() <= 1 {
                self.http_version = Value::String(version).to_float();
                self.position += strspn(&self.data, b"\x09\x20", self.position);
                self.state = State::Status;
            } else {
                self.state = State::Error;
            }
        } else {
            self.state = State::Error;
        }
    }

    pub fn status(&mut self) {
        let len = strspn(&self.data, b"0123456789", self.position);
        if len > 0 {
            self.status_code = Value::String(substr(&self.data, self.position, Some(len))).to_int();
            self.position += len;
            self.state = State::Reason;
        } else {
            self.state = State::Error;
        }
    }

    pub fn reason(&mut self) {
        let len = strcspn(&self.data, b"\x0A", self.position);
        self.reason = trim(
            &substr(&self.data, self.position, Some(len)),
            b"\x09\x0D\x20",
        );
        self.position += len + 1;
        self.state = State::NewLine;
    }

    fn add_header(&mut self, name: &[u8], value: &[u8]) {
        let k = key(name);
        if self.psr7_compatible {
            let mut list = match self.headers.get(&k) {
                Some(Value::Array(a)) => a.clone(),
                _ => PhpArray::new(),
            };
            let next = list
                .iter()
                .filter_map(|(k, _)| match k {
                    Key::Int(i) => Some(*i + 1),
                    _ => None,
                })
                .max()
                .unwrap_or(0);
            list.insert(Key::Int(next), Value::String(value.to_vec()));
            self.headers.insert(k, Value::Array(list));
        } else {
            let mut joined = match self.headers.get(&k) {
                Some(existing) => existing.to_string_bytes(),
                None => Vec::new(),
            };
            joined.extend(b", ");
            joined.extend(value);
            self.headers.insert(k, Value::String(joined));
        }
    }

    fn replace_header(&mut self, name: &[u8], value: &[u8]) {
        let k = key(name);
        if self.psr7_compatible {
            let mut list = PhpArray::new();
            list.insert(Key::Int(0), Value::String(value.to_vec()));
            self.headers.insert(k, Value::Array(list));
        } else {
            self.headers.insert(k, Value::String(value.to_vec()));
        }
    }

    pub fn new_line(&mut self) {
        self.value = trim(&self.value, b"\x0D\x20");
        if !self.name.is_empty() && !self.value.is_empty() {
            self.name = strtolower(&self.name);
            let name = self.name.clone();
            let value = self.value.clone();
            if self.headers.get(&key(&name)).is_some() && name != b"content-type" {
                self.add_header(&name, &value);
            } else {
                self.replace_header(&name, &value);
            }
        }
        self.name.clear();
        self.value.clear();
        // substr( $this->data[ $this->position ], 0, 2 ) is one byte, so never CRLF.
        if char_at(&self.data, self.position) == b"\x0A" {
            self.position += 1;
            self.state = State::Body;
        } else {
            self.state = State::Name;
        }
    }

    pub fn name(&mut self) {
        let len = strcspn(&self.data, b"\x0A:", self.position);
        if self.position + len < self.data.len() {
            if self.data[self.position + len] == b'\n' {
                self.position += len;
                self.state = State::NewLine;
            } else {
                self.name = substr(&self.data, self.position, Some(len));
                self.position += len + 1;
                self.state = State::Value;
            }
        } else {
            self.state = State::Error;
        }
    }

    pub fn linear_whitespace(&mut self) {
        loop {
            if substr(&self.data, self.position, Some(2)) == b"\x0D\x0A" {
                self.position += 2;
            } else if char_at(&self.data, self.position) == b"\x0A" {
                self.position += 1;
            }
            self.position += strspn(&self.data, b"\x09\x20", self.position);
            if !(self.has_data() && self.is_linear_whitespace()) {
                break;
            }
        }
        self.value.push(b' ');
    }

    pub fn value(&mut self) {
        if self.is_linear_whitespace() {
            self.linear_whitespace();
            return;
        }
        match char_at(&self.data, self.position) {
            b"\"" => {
                if strtolower(&self.name) == b"etag" {
                    self.value.push(b'"');
                    self.position += 1;
                    self.state = State::ValueChar;
                } else {
                    self.position += 1;
                    self.state = State::Quote;
                }
            }
            b"\x0A" => {
                self.position += 1;
                self.state = State::NewLine;
            }
            _ => self.state = State::ValueChar,
        }
    }

    pub fn value_char(&mut self) {
        let len = strcspn(&self.data, b"\x09\x20\x0A\"", self.position);
        self.value
            .extend(substr(&self.data, self.position, Some(len)));
        self.position += len;
        self.state = State::Value;
    }

    pub fn quote(&mut self) {
        if self.is_linear_whitespace() {
            self.linear_whitespace();
            return;
        }
        match char_at(&self.data, self.position) {
            b"\"" => {
                self.position += 1;
                self.state = State::Value;
            }
            b"\x0A" => {
                self.position += 1;
                self.state = State::NewLine;
            }
            b"\\" => {
                self.position += 1;
                self.state = State::QuoteEscaped;
            }
            _ => self.state = State::QuoteChar,
        }
    }

    pub fn quote_char(&mut self) {
        let len = strcspn(&self.data, b"\x09\x20\x0A\"\\", self.position);
        self.value
            .extend(substr(&self.data, self.position, Some(len)));
        self.position += len;
        self.state = State::Value;
    }

    pub fn quote_escaped(&mut self) {
        self.value
            .extend(char_at(&self.data, self.position).to_vec());
        self.position += 1;
        self.state = State::Quote;
    }

    pub fn body(&mut self) {
        self.body = substr(&self.data, self.position, None);
        let k = key(b"transfer-encoding");
        let present = match self.headers.get(&k) {
            Some(Value::String(s)) => truthy(s),
            Some(Value::Array(a)) => !a.is_empty(),
            _ => false,
        };
        if present {
            self.headers.remove(&k);
            self.state = State::Chunked;
        } else {
            self.state = State::Emit;
        }
    }

    pub fn chunked(&mut self) -> Result<(), Thrown> {
        let ws = b" \t\n\r\0\x0b";
        if chunk_line(&trim(&self.body, ws)).is_none() {
            self.state = State::Emit;
            return Ok(());
        }
        let mut decoded: Vec<u8> = Vec::new();
        let mut encoded = self.body.clone();
        loop {
            let Some((hex, matched)) = chunk_line(&encoded) else {
                self.state = State::Emit;
                return Ok(());
            };
            let length = hexdec(&hex);
            let Some(length) = length else {
                return Err(Thrown {
                    class: "AssertionError",
                    message: "Length needs to be shorter than PHP_INT_MAX".into(),
                });
            };
            if length == 0 {
                self.state = State::Emit;
                self.body = decoded;
                return Ok(());
            }
            let take = usize::try_from(length).unwrap_or(usize::MAX);
            decoded.extend(substr(&encoded, matched, Some(take)));
            // $chunk_length + $length + 2 overflows to a float, which strict_types rejects.
            let Some(next) = (matched as i64)
                .checked_add(length)
                .and_then(|n| n.checked_add(2))
            else {
                return Err(Thrown {
                    class: "TypeError",
                    message: "substr(): Argument #2 ($offset) must be of type int, float given"
                        .into(),
                });
            };
            encoded = substr(&encoded, next as usize, None);
            if trim(&encoded, ws) == b"0" || !truthy(&encoded) {
                self.state = State::Emit;
                self.body = decoded;
                return Ok(());
            }
        }
    }
}

/// `preg_match( '/^([0-9a-f]+)[^\r\n]*\r\n/i', $subject, $matches )`: the hex group and the match length.
fn chunk_line(subject: &[u8]) -> Option<(Vec<u8>, usize)> {
    let hex = subject.iter().take_while(|b| b.is_ascii_hexdigit()).count();
    if hex == 0 {
        return None;
    }
    let line = subject.iter().position(|b| *b == b'\r' || *b == b'\n')?;
    if subject[line..].starts_with(b"\r\n") {
        Some((subject[..hex].to_vec(), line + 2))
    } else {
        None
    }
}

/// `hexdec()` as an int; `None` when PHP would return a float.
fn hexdec(hex: &[u8]) -> Option<i64> {
    let mut value: i64 = 0;
    for b in hex {
        let digit = (*b as char).to_digit(16)? as i64;
        value = value.checked_mul(16)?.checked_add(digit)?;
    }
    Some(value)
}

/// `Parser::prepareHeaders( $headers, $count )`.
pub fn prepare_headers(headers: &[u8], count: i64) -> Result<Vec<u8>, Thrown> {
    let separator = b"\r\n\r\n";
    // explode( $separator, $headers, $count )
    let mut pieces: Vec<Vec<u8>> = Vec::new();
    let mut rest = headers;
    let limit = if count == 0 { 1 } else { count };
    loop {
        if limit > 0 && pieces.len() as i64 == limit - 1 {
            pieces.push(rest.to_vec());
            break;
        }
        match find(rest, separator) {
            Some(at) => {
                pieces.push(rest[..at].to_vec());
                rest = &rest[at + separator.len()..];
            }
            None => {
                pieces.push(rest.to_vec());
                break;
            }
        }
    }
    if limit < 0 {
        let drop = (-limit) as usize;
        let keep = pieces.len().saturating_sub(drop);
        pieces.truncate(keep);
    }
    // array_pop() of an empty array is null, which strict_types refuses for stripos().
    let Some(mut data) = pieces.pop() else {
        return Err(Thrown {
            class: "TypeError",
            message: "stripos(): Argument #1 ($haystack) must be of type string, null given".into(),
        });
    };
    for banner in [
        &b"HTTP/1.0 200 Connection established\r\n"[..],
        b"HTTP/1.1 200 Connection established\r\n",
    ] {
        if find_ci(&data, banner).is_some() {
            let at = find(&data, separator);
            data = match at {
                Some(at) => data[at + separator.len()..].to_vec(),
                None => data,
            };
        }
    }
    Ok(data)
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn find_ci(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|w| w.eq_ignore_ascii_case(needle))
}

impl Parser {
    /// The private `add_header( $name, $value )`, for the differential test.
    pub fn add_header_for_test(&mut self, name: &[u8], value: &[u8]) {
        self.add_header(name, value);
    }

    /// The private `replace_header( $name, $value )`, for the differential test.
    pub fn replace_header_for_test(&mut self, name: &[u8], value: &[u8]) {
        self.replace_header(name, value);
    }
}
