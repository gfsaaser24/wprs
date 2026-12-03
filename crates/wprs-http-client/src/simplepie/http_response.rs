//! `SimplePie\HTTP\RawTextResponse` and `SimplePie\HTTP\Psr7Response`
//! (`wp-includes/SimplePie/src/HTTP`), both implementing `SimplePie\HTTP\Response`.
//!
//! The library file runs under `declare(strict_types=1)`; the oracle calls these
//! methods from a weak-mode file, so each entry point coerces its arguments.
use crate::psr7_message::Message;
use crate::requests::{Thrown, zend_type};
use wprs_php::{Key, PhpArray, Value};

pub const RAW_CLASS: &str = "SimplePie\\HTTP\\RawTextResponse";
pub const PSR7_CLASS: &str = "SimplePie\\HTTP\\Psr7Response";
/// The oracle's stand-in implementing `Psr\Http\Message\ResponseInterface`.
pub const PSR_DOUBLE_CLASS: &str = "WprsPsrResponseDouble";
const PSR_INTERFACE: &str = "Psr\\Http\\Message\\ResponseInterface";

fn key(bytes: &[u8]) -> Key {
    Key::from_bytes(bytes.to_vec())
}

fn type_error(
    class: &str,
    method: &str,
    pos: usize,
    name: &str,
    expected: &str,
    v: &Value,
) -> Thrown {
    Thrown {
        class: "TypeError",
        message: format!(
            "{class}::{method}(): Argument #{pos} (${name}) must be of type {expected}, {} given",
            zend_type(v)
        ),
    }
}

fn string_arg(
    class: &str,
    method: &str,
    pos: usize,
    name: &str,
    v: &Value,
) -> Result<Vec<u8>, Thrown> {
    match v {
        Value::Null | Value::Array(_) | Value::Object { .. } => {
            Err(type_error(class, method, pos, name, "string", v))
        }
        other => Ok(other.to_string_bytes()),
    }
}

fn return_type_error(class: &str, method: &str, expected: &str, v: &Value) -> Thrown {
    Thrown {
        class: "TypeError",
        message: format!(
            "{class}::{method}(): Return value must be of type {expected}, {} returned",
            zend_type(v)
        ),
    }
}

fn kv(pairs: &[(&str, Value)]) -> PhpArray {
    let mut a = PhpArray::new();
    for (k, v) in pairs {
        a.insert(key(k.as_bytes()), v.clone());
    }
    a
}

fn get<'a>(arr: &'a PhpArray, name: &str) -> Option<&'a Value> {
    arr.get(&key(name.as_bytes()))
}

/// `(array) $value`.
fn array_cast(value: &Value) -> PhpArray {
    match value {
        Value::Null => PhpArray::new(),
        Value::Array(a) => a.clone(),
        Value::Object { properties, .. } => properties.clone(),
        other => {
            let mut a = PhpArray::new();
            a.insert(Key::Int(0), other.clone());
            a
        }
    }
}

// ============================================================================
// RawTextResponse
// ============================================================================

#[derive(Clone, Debug)]
pub struct RawTextResponse {
    pub raw_text: Vec<u8>,
    pub permanent_url: Vec<u8>,
    pub headers: PhpArray,
    pub requested_url: Vec<u8>,
}

impl RawTextResponse {
    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let null = Value::Null;
        let raw_text = string_arg(
            RAW_CLASS,
            "__construct",
            1,
            "raw_text",
            args.first().unwrap_or(&null),
        )?;
        let path = string_arg(
            RAW_CLASS,
            "__construct",
            2,
            "filepath",
            args.get(1).unwrap_or(&null),
        )?;
        Ok(Self {
            raw_text,
            permanent_url: path.clone(),
            headers: PhpArray::new(),
            requested_url: path,
        })
    }

    pub fn get_permanent_uri(&self) -> Vec<u8> {
        self.permanent_url.clone()
    }

    pub fn get_final_requested_uri(&self) -> Vec<u8> {
        self.requested_url.clone()
    }

    pub fn get_status_code(&self) -> i64 {
        200
    }

    pub fn get_headers(&self) -> Value {
        Value::Array(self.headers.clone())
    }

    pub fn has_header(&self, args: &[Value]) -> Result<bool, Thrown> {
        let name = string_arg(
            RAW_CLASS,
            "has_header",
            1,
            "name",
            args.first().unwrap_or(&Value::Null),
        )?;
        Ok(self
            .headers
            .get(&key(&name.to_ascii_lowercase()))
            .is_some_and(|v| !matches!(v, Value::Null)))
    }

    /// `isset( $this->headers[strtolower( $name )] ) ? $this->headers[$name] : []`.
    pub fn get_header(&self, args: &[Value]) -> Result<Value, Thrown> {
        let name = string_arg(
            RAW_CLASS,
            "get_header",
            1,
            "name",
            args.first().unwrap_or(&Value::Null),
        )?;
        let isset = self
            .headers
            .get(&key(&name.to_ascii_lowercase()))
            .is_some_and(|v| !matches!(v, Value::Null));
        if !isset {
            return Ok(Value::Array(PhpArray::new()));
        }
        // The lookup by the original spelling is undefined unless it is already lower case.
        match self.headers.get(&key(&name)) {
            Some(Value::Array(a)) => Ok(Value::Array(a.clone())),
            Some(other) => Err(return_type_error(RAW_CLASS, "get_header", "array", other)),
            None => Err(return_type_error(
                RAW_CLASS,
                "get_header",
                "array",
                &Value::Null,
            )),
        }
    }

    pub fn with_header(&self, args: &[Value]) -> Result<Self, Thrown> {
        let null = Value::Null;
        let name = string_arg(
            RAW_CLASS,
            "with_header",
            1,
            "name",
            args.first().unwrap_or(&null),
        )?;
        let value = array_cast(args.get(1).unwrap_or(&null));
        // `[ strtolower( $name ) => (array) $value ] + $this->headers`
        let mut headers = PhpArray::new();
        headers.insert(key(&name.to_ascii_lowercase()), Value::Array(value));
        for (k, v) in self.headers.iter() {
            if headers.get(k).is_none() {
                headers.insert(k.clone(), v.clone());
            }
        }
        let mut new = self.clone();
        new.headers = headers;
        Ok(new)
    }

    pub fn get_header_line(&self, args: &[Value]) -> Result<Vec<u8>, Thrown> {
        let name = string_arg(
            RAW_CLASS,
            "get_header_line",
            1,
            "name",
            args.first().unwrap_or(&Value::Null),
        )?;
        let isset = self
            .headers
            .get(&key(&name.to_ascii_lowercase()))
            .is_some_and(|v| !matches!(v, Value::Null));
        if !isset {
            return Ok(Vec::new());
        }
        match self.headers.get(&key(&name)) {
            Some(Value::Array(a)) => {
                let parts: Vec<Vec<u8>> = a.iter().map(|(_, v)| v.to_string_bytes()).collect();
                Ok(parts.join(&b", "[..]))
            }
            // implode( ", ", null ) is read as implode( array ) with the separator in its place.
            _ => Err(Thrown {
                class: "TypeError",
                message: "implode(): Argument #1 ($array) must be of type array, string given"
                    .to_owned(),
            }),
        }
    }

    pub fn get_body_content(&self) -> Vec<u8> {
        self.raw_text.clone()
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: RAW_CLASS.to_owned(),
            properties: kv(&[
                ("raw_text", Value::String(self.raw_text.clone())),
                ("permanent_url", Value::String(self.permanent_url.clone())),
                ("headers", Value::Array(self.headers.clone())),
                ("requested_url", Value::String(self.requested_url.clone())),
            ]),
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != RAW_CLASS {
            return None;
        }
        let bytes = |n: &str| match get(properties, n) {
            Some(Value::String(b)) => Some(b.clone()),
            _ => None,
        };
        Some(Self {
            raw_text: bytes("raw_text")?,
            permanent_url: bytes("permanent_url")?,
            headers: match get(properties, "headers")? {
                Value::Array(a) => a.clone(),
                _ => return None,
            },
            requested_url: bytes("requested_url")?,
        })
    }
}

// ============================================================================
// Psr7Response
// ============================================================================

/// The shape the oracle's PSR-7 double is summarised as.
pub fn response_shape(m: &Message) -> Value {
    let body = m
        .stream
        .as_ref()
        .map(|s| s.content.clone())
        .unwrap_or_default();
    Value::Array(kv(&[
        ("statusCode", Value::Int(m.status_code)),
        ("headers", Value::Array(m.headers.clone())),
        ("body", Value::String(body)),
        ("protocol", Value::String(m.protocol.clone())),
        ("reason", m.reason_phrase.clone()),
    ]))
}

fn message_from_shape(shape: &Value) -> Option<Message> {
    let Value::Array(a) = shape else {
        return None;
    };
    Message::new_response(&[
        get(a, "statusCode")?.clone(),
        get(a, "headers")?.clone(),
        get(a, "body")?.clone(),
        get(a, "protocol")?.clone(),
        get(a, "reason")?.clone(),
    ])
    .ok()
}

#[derive(Clone, Debug)]
pub struct Psr7Response {
    pub response: Message,
    pub permanent_url: Vec<u8>,
    pub requested_url: Vec<u8>,
}

impl Psr7Response {
    /// `__construct( ResponseInterface $response, string $permanent_url, string $requested_url )`.
    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let null = Value::Null;
        let r = args.first().unwrap_or(&null);
        let response = match r {
            Value::Object { class, properties } if class == PSR_DOUBLE_CLASS => {
                message_from_shape(&Value::Array(properties.clone())).ok_or_else(|| {
                    type_error(PSR7_CLASS, "__construct", 1, "response", PSR_INTERFACE, r)
                })?
            }
            other => {
                return Err(type_error(
                    PSR7_CLASS,
                    "__construct",
                    1,
                    "response",
                    PSR_INTERFACE,
                    other,
                ));
            }
        };
        let permanent = string_arg(
            PSR7_CLASS,
            "__construct",
            2,
            "permanent_url",
            args.get(1).unwrap_or(&null),
        )?;
        let requested = string_arg(
            PSR7_CLASS,
            "__construct",
            3,
            "requested_url",
            args.get(2).unwrap_or(&null),
        )?;
        Ok(Self {
            response,
            permanent_url: permanent,
            requested_url: requested,
        })
    }

    pub fn get_permanent_uri(&self) -> Vec<u8> {
        self.permanent_url.clone()
    }

    pub fn get_final_requested_uri(&self) -> Vec<u8> {
        self.requested_url.clone()
    }

    pub fn get_status_code(&self) -> i64 {
        self.response.status_code
    }

    /// `array_filter( getHeaders(), fn( array $header ) => count( $header ) >= 1 )`.
    pub fn get_headers(&self) -> Value {
        let mut out = PhpArray::new();
        for (k, v) in self.response.headers.iter() {
            if let Value::Array(a) = v
                && a.iter().next().is_some()
            {
                out.insert(k.clone(), v.clone());
            }
        }
        Value::Array(out)
    }

    pub fn has_header(&self, args: &[Value]) -> Result<bool, Thrown> {
        let name = string_arg(
            PSR7_CLASS,
            "has_header",
            1,
            "name",
            args.first().unwrap_or(&Value::Null),
        )?;
        self.response.has_header(&Value::String(name))
    }

    pub fn with_header(&self, args: &[Value]) -> Result<Self, Thrown> {
        let null = Value::Null;
        let name = string_arg(
            PSR7_CLASS,
            "with_header",
            1,
            "name",
            args.first().unwrap_or(&null),
        )?;
        let value = args.get(1).unwrap_or(&null);
        let response = self.response.with_header(&Value::String(name), value)?;
        Ok(Self {
            response,
            permanent_url: self.permanent_url.clone(),
            requested_url: self.requested_url.clone(),
        })
    }

    pub fn get_header(&self, args: &[Value]) -> Result<Value, Thrown> {
        let name = string_arg(
            PSR7_CLASS,
            "get_header",
            1,
            "name",
            args.first().unwrap_or(&Value::Null),
        )?;
        match self.response.get_header(&Value::String(name))? {
            v @ Value::Array(_) => Ok(v),
            other => Err(return_type_error(PSR7_CLASS, "get_header", "array", &other)),
        }
    }

    pub fn get_header_line(&self, args: &[Value]) -> Result<Vec<u8>, Thrown> {
        let name = string_arg(
            PSR7_CLASS,
            "get_header_line",
            1,
            "name",
            args.first().unwrap_or(&Value::Null),
        )?;
        self.response.get_header_line(&Value::String(name))
    }

    pub fn get_body_content(&self) -> Vec<u8> {
        self.response
            .stream
            .as_ref()
            .map(|s| s.content.clone())
            .unwrap_or_default()
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: PSR7_CLASS.to_owned(),
            properties: kv(&[
                ("response", response_shape(&self.response)),
                ("permanent_url", Value::String(self.permanent_url.clone())),
                ("requested_url", Value::String(self.requested_url.clone())),
            ]),
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != PSR7_CLASS {
            return None;
        }
        let bytes = |n: &str| match get(properties, n) {
            Some(Value::String(b)) => Some(b.clone()),
            _ => None,
        };
        Some(Self {
            response: message_from_shape(get(properties, "response")?)?,
            permanent_url: bytes("permanent_url")?,
            requested_url: bytes("requested_url")?,
        })
    }
}
