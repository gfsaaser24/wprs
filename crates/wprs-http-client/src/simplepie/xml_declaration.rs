//! `SimplePie\XML\Declaration\Parser`: the `<?xml version=".." encoding=".." standalone=".."?>` reader.
use super::strings::{char_at, strcspn, strspn, substr, truthy};
use wprs_php::{Key, PhpArray, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    BeforeVersionName,
    VersionName,
    VersionEquals,
    VersionValue,
    EncodingName,
    Emit,
    EncodingEquals,
    StandaloneName,
    EncodingValue,
    StandaloneEquals,
    StandaloneValue,
    /// `STATE_ERROR` is `false`.
    Error,
}

impl State {
    pub fn name(self) -> Option<&'static str> {
        Some(match self {
            State::BeforeVersionName => "before_version_name",
            State::VersionName => "version_name",
            State::VersionEquals => "version_equals",
            State::VersionValue => "version_value",
            State::EncodingName => "encoding_name",
            State::Emit => "emit",
            State::EncodingEquals => "encoding_equals",
            State::StandaloneName => "standalone_name",
            State::EncodingValue => "encoding_value",
            State::StandaloneEquals => "standalone_equals",
            State::StandaloneValue => "standalone_value",
            State::Error => return None,
        })
    }

    pub fn from_name(name: Option<&[u8]>) -> Option<State> {
        let Some(name) = name else {
            return Some(State::Error);
        };
        [
            State::BeforeVersionName,
            State::VersionName,
            State::VersionEquals,
            State::VersionValue,
            State::EncodingName,
            State::Emit,
            State::EncodingEquals,
            State::StandaloneName,
            State::EncodingValue,
            State::StandaloneEquals,
            State::StandaloneValue,
        ]
        .into_iter()
        .find(|s| s.name().map(str::as_bytes) == Some(name))
    }
}

#[derive(Clone, Debug)]
pub struct Parser {
    pub version: Vec<u8>,
    pub encoding: Vec<u8>,
    pub standalone: bool,
    pub state: State,
    pub data: Vec<u8>,
    pub data_length: usize,
    pub position: usize,
}

impl Parser {
    /// `new Parser( $data )`.
    pub fn new(data: &[u8]) -> Self {
        Parser {
            version: b"1.0".to_vec(),
            encoding: b"UTF-8".to_vec(),
            standalone: false,
            state: State::BeforeVersionName,
            data: data.to_vec(),
            data_length: data.len(),
            position: 0,
        }
    }

    /// `get_object_vars( $parser )`.
    pub fn properties(&self) -> Value {
        let mut out = PhpArray::new();
        let mut put = |name: &str, value: Value| {
            out.insert(Key::from_bytes(name.as_bytes().to_vec()), value);
        };
        put("version", Value::String(self.version.clone()));
        put("encoding", Value::String(self.encoding.clone()));
        put("standalone", Value::Bool(self.standalone));
        put(
            "state",
            self.state
                .name()
                .map_or(Value::Bool(false), |n| Value::String(n.as_bytes().to_vec())),
        );
        put("data", Value::String(self.data.clone()));
        put("data_length", Value::Int(self.data_length as i64));
        put("position", Value::Int(self.position as i64));
        Value::Array(out)
    }

    /// `parse()`.
    pub fn parse(&mut self) -> bool {
        while self.state != State::Error && self.state != State::Emit && self.has_data() {
            self.step();
        }
        self.data.clear();
        if self.state == State::Emit {
            return true;
        }
        self.version = b"1.0".to_vec();
        self.encoding = b"UTF-8".to_vec();
        self.standalone = false;
        false
    }

    /// `$this->$state()`.
    pub fn step(&mut self) {
        match self.state {
            State::BeforeVersionName => self.before_version_name(),
            State::VersionName => self.version_name(),
            State::VersionEquals => self.version_equals(),
            State::VersionValue => self.version_value(),
            State::EncodingName => self.encoding_name(),
            State::EncodingEquals => self.encoding_equals(),
            State::EncodingValue => self.encoding_value(),
            State::StandaloneName => self.standalone_name(),
            State::StandaloneEquals => self.standalone_equals(),
            State::StandaloneValue => self.standalone_value(),
            State::Emit | State::Error => {}
        }
    }

    /// `has_data()`.
    pub fn has_data(&self) -> bool {
        self.position < self.data_length
    }

    /// `skip_whitespace()`.
    pub fn skip_whitespace(&mut self) -> usize {
        let whitespace = strspn(&self.data, b"\x09\x0A\x0D\x20", self.position);
        self.position += whitespace;
        whitespace
    }

    /// `get_value()`: `None` is `false`.
    pub fn get_value(&mut self) -> Option<Vec<u8>> {
        let quote = substr(&self.data, self.position, Some(1));
        if quote == b"\"" || quote == b"'" {
            self.position += 1;
            let len = strcspn(&self.data, &quote, self.position);
            if self.has_data() {
                let value = substr(&self.data, self.position, Some(len));
                self.position += len + 1;
                return Some(value);
            }
        }
        None
    }

    fn literal(&mut self, word: &[u8], next: State, otherwise: State) {
        if substr(&self.data, self.position, Some(word.len())) == word {
            self.position += word.len();
            self.skip_whitespace();
            self.state = next;
        } else {
            self.state = otherwise;
        }
    }

    pub fn before_version_name(&mut self) {
        self.state = if self.skip_whitespace() > 0 {
            State::VersionName
        } else {
            State::Error
        };
    }

    pub fn version_name(&mut self) {
        self.literal(b"version", State::VersionEquals, State::Error);
    }

    fn equals(&mut self, next: State) {
        if char_at(&self.data, self.position) == b"=" {
            self.position += 1;
            self.skip_whitespace();
            self.state = next;
        } else {
            self.state = State::Error;
        }
    }

    pub fn version_equals(&mut self) {
        self.equals(State::VersionValue);
    }

    pub fn version_value(&mut self) {
        match self.get_value().filter(|v| truthy(v)) {
            Some(version) => {
                self.version = version;
                self.skip_whitespace();
                self.state = if self.has_data() {
                    State::EncodingName
                } else {
                    State::Emit
                };
            }
            None => self.state = State::Error,
        }
    }

    pub fn encoding_name(&mut self) {
        self.literal(b"encoding", State::EncodingEquals, State::StandaloneName);
    }

    pub fn encoding_equals(&mut self) {
        self.equals(State::EncodingValue);
    }

    pub fn encoding_value(&mut self) {
        match self.get_value().filter(|v| truthy(v)) {
            Some(encoding) => {
                self.encoding = encoding;
                self.skip_whitespace();
                self.state = if self.has_data() {
                    State::StandaloneName
                } else {
                    State::Emit
                };
            }
            None => self.state = State::Error,
        }
    }

    pub fn standalone_name(&mut self) {
        self.literal(b"standalone", State::StandaloneEquals, State::Error);
    }

    pub fn standalone_equals(&mut self) {
        self.equals(State::StandaloneValue);
    }

    pub fn standalone_value(&mut self) {
        match self.get_value().filter(|v| truthy(v)) {
            Some(standalone) => {
                match standalone.as_slice() {
                    b"yes" => self.standalone = true,
                    b"no" => self.standalone = false,
                    _ => {
                        self.state = State::Error;
                        return;
                    }
                }
                self.skip_whitespace();
                self.state = if self.has_data() {
                    State::Error
                } else {
                    State::Emit
                };
            }
            None => self.state = State::Error,
        }
    }
}
