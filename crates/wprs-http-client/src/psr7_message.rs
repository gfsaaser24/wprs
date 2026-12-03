//! `Nyholm\Psr7\{Request, Response, MessageTrait, RequestTrait}`: PSR-7
//! messages. A body is a stream handle (identity and content); `Stream`
//! itself is ported separately.
use crate::psr7_uri::Uri;
use crate::requests::{Thrown, zend_type};
use std::sync::atomic::{AtomicU64, Ordering};
use wprs_php::{Key, PhpArray, Value};

const NS: &str = "WordPress\\AiClientDependencies\\Nyholm\\Psr7\\";
const MESSAGE_INTERFACE: &str = "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\";

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn next_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

fn invalid(message: &str) -> Thrown {
    Thrown {
        class: "InvalidArgumentException",
        message: message.to_owned(),
    }
}

/// A `Stream` object: identity and content.
#[derive(Clone, Debug)]
pub struct Stream {
    pub id: u64,
    pub content: Vec<u8>,
}

impl Stream {
    pub fn create(content: &[u8]) -> Stream {
        Stream {
            id: next_id(),
            content: content.to_vec(),
        }
    }

    /// The object as a `Value` (for passing through the generic argument decoder).
    pub fn to_value(&self) -> Value {
        let mut properties = PhpArray::new();
        properties.insert(
            Key::from_bytes(b"__id".to_vec()),
            Value::Int(self.id as i64),
        );
        properties.insert(
            Key::from_bytes(b"__content".to_vec()),
            Value::String(self.content.clone()),
        );
        Value::Object {
            class: format!("{NS}Stream"),
            properties,
        }
    }

    pub fn from_value(value: &Value) -> Option<Stream> {
        match value {
            Value::Object { class, properties } if *class == format!("{NS}Stream") => {
                Some(Stream {
                    id: properties.get_bytes(b"__id")?.to_int() as u64,
                    content: properties.get_bytes(b"__content")?.to_string_bytes(),
                })
            }
            _ => None,
        }
    }
}

/// A `Uri` object: identity and value.
#[derive(Clone, Debug)]
pub struct UriObject {
    pub id: u64,
    pub uri: Uri,
}

impl UriObject {
    pub fn create(uri: Uri) -> UriObject {
        UriObject { id: next_id(), uri }
    }

    pub fn to_value(&self) -> Value {
        let Value::Array(mut properties) = self.uri.properties() else {
            unreachable!()
        };
        properties.insert(
            Key::from_bytes(b"__id".to_vec()),
            Value::Int(self.id as i64),
        );
        Value::Object {
            class: format!("{NS}Uri"),
            properties,
        }
    }

    pub fn from_value(value: &Value) -> Option<UriObject> {
        let Value::Object { class, properties } = value else {
            return None;
        };
        if *class != format!("{NS}Uri") {
            return None;
        }
        let text = |name: &str| {
            properties
                .get_bytes(name.as_bytes())
                .map(Value::to_string_bytes)
        };
        Some(UriObject {
            id: properties.get_bytes(b"__id")?.to_int() as u64,
            uri: Uri {
                scheme: text("scheme")?,
                user_info: text("userInfo")?,
                host: text("host")?,
                port: match properties.get_bytes(b"port")? {
                    Value::Int(p) => Some(*p),
                    _ => None,
                },
                path: text("path")?,
                query: text("query")?,
                fragment: text("fragment")?,
            },
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Request,
    Response,
    ServerRequest,
}

#[derive(Clone, Debug)]
pub struct Message {
    pub kind: Kind,
    pub headers: PhpArray,
    pub header_names: PhpArray,
    pub protocol: Vec<u8>,
    pub stream: Option<Stream>,
    pub method: Vec<u8>,
    pub request_target: Option<Vec<u8>>,
    pub uri: Option<UriObject>,
    pub reason_phrase: Value,
    pub status_code: i64,
}

const PHRASES: &[(i64, &str)] = &[
    (100, "Continue"),
    (101, "Switching Protocols"),
    (102, "Processing"),
    (200, "OK"),
    (201, "Created"),
    (202, "Accepted"),
    (203, "Non-Authoritative Information"),
    (204, "No Content"),
    (205, "Reset Content"),
    (206, "Partial Content"),
    (207, "Multi-status"),
    (208, "Already Reported"),
    (300, "Multiple Choices"),
    (301, "Moved Permanently"),
    (302, "Found"),
    (303, "See Other"),
    (304, "Not Modified"),
    (305, "Use Proxy"),
    (306, "Switch Proxy"),
    (307, "Temporary Redirect"),
    (400, "Bad Request"),
    (401, "Unauthorized"),
    (402, "Payment Required"),
    (403, "Forbidden"),
    (404, "Not Found"),
    (405, "Method Not Allowed"),
    (406, "Not Acceptable"),
    (407, "Proxy Authentication Required"),
    (408, "Request Time-out"),
    (409, "Conflict"),
    (410, "Gone"),
    (411, "Length Required"),
    (412, "Precondition Failed"),
    (413, "Request Entity Too Large"),
    (414, "Request-URI Too Large"),
    (415, "Unsupported Media Type"),
    (416, "Requested range not satisfiable"),
    (417, "Expectation Failed"),
    (418, "I'm a teapot"),
    (422, "Unprocessable Entity"),
    (423, "Locked"),
    (424, "Failed Dependency"),
    (425, "Unordered Collection"),
    (426, "Upgrade Required"),
    (428, "Precondition Required"),
    (429, "Too Many Requests"),
    (431, "Request Header Fields Too Large"),
    (451, "Unavailable For Legal Reasons"),
    (500, "Internal Server Error"),
    (501, "Not Implemented"),
    (502, "Bad Gateway"),
    (503, "Service Unavailable"),
    (504, "Gateway Time-out"),
    (505, "HTTP Version not supported"),
    (506, "Variant Also Negotiates"),
    (507, "Insufficient Storage"),
    (508, "Loop Detected"),
    (511, "Network Authentication Required"),
];

fn phrase(code: i64) -> Option<&'static str> {
    PHRASES.iter().find(|(c, _)| *c == code).map(|(_, p)| *p)
}

fn key(bytes: &[u8]) -> Key {
    Key::from_bytes(bytes.to_vec())
}

fn lower(bytes: &[u8]) -> Vec<u8> {
    bytes.to_ascii_lowercase()
}

fn header_name_ok(name: &[u8]) -> bool {
    !name.is_empty()
        && name
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+.^_`|~-".contains(b))
}

/// `1 === preg_match( "@^[ \t!-~\x80-\xff]*$@", $value )`; without `D` the `$` accepts one final newline.
fn header_value_ok(value: &[u8], dollar_end_only: bool) -> bool {
    let body = if !dollar_end_only && value.last() == Some(&b'\n') {
        &value[..value.len() - 1]
    } else {
        value
    };
    body.iter()
        .all(|b| matches!(b, b' ' | b'\t' | 0x21..=0x7e | 0x80..=0xff))
}

fn trim_ws(bytes: &[u8]) -> Vec<u8> {
    let ws = |b: &u8| matches!(b, b' ' | b'\t');
    let start = bytes.iter().position(|b| !ws(b)).unwrap_or(bytes.len());
    let end = bytes.iter().rposition(|b| !ws(b)).map_or(start, |i| i + 1);
    bytes[start..end].to_vec()
}

fn is_numeric(value: &Value) -> bool {
    match value {
        Value::Int(_) | Value::Float(_) => true,
        Value::String(_) => value.numeric_value().is_some(),
        _ => false,
    }
}

/// `strtr( $header, 'A-Z', 'a-z' )` under strict_types.
fn strtr_lower(function: &str, value: &Value) -> Result<Vec<u8>, Thrown> {
    match value {
        Value::String(s) => Ok(lower(s)),
        other => Err(Thrown {
            class: "TypeError",
            message: format!(
                "{function}(): Argument #1 ($string) must be of type string, {} given",
                zend_type(other)
            ),
        }),
    }
}

fn list_of(values: Vec<Vec<u8>>) -> Value {
    let mut out = PhpArray::new();
    for (i, v) in values.into_iter().enumerate() {
        out.insert(Key::Int(i as i64), Value::String(v));
    }
    Value::Array(out)
}

impl Message {
    pub(crate) fn new(kind: Kind) -> Message {
        Message {
            kind,
            headers: PhpArray::new(),
            header_names: PhpArray::new(),
            protocol: b"1.1".to_vec(),
            stream: None,
            method: Vec::new(),
            request_target: None,
            uri: None,
            reason_phrase: Value::String(Vec::new()),
            status_code: 0,
        }
    }

    /// `validateAndTrimHeader( $header, $values )`.
    pub fn validate_and_trim_header(
        header: &Value,
        values: &Value,
    ) -> Result<Vec<Vec<u8>>, Thrown> {
        let name_error = || invalid("Header name must be an RFC 7230 compatible string");
        match header {
            Value::String(name) if header_name_ok(name) => {}
            _ => return Err(name_error()),
        }
        let value_error = || invalid("Header values must be RFC 7230 compatible strings");
        let one = |v: &Value, dollar_end_only: bool| -> Result<Vec<u8>, Thrown> {
            let ok_type = is_numeric(v) || matches!(v, Value::String(_));
            if !ok_type {
                return Err(value_error());
            }
            let text = v.to_string_bytes();
            if !header_value_ok(&text, dollar_end_only) {
                return Err(value_error());
            }
            Ok(trim_ws(&text))
        };
        match values {
            Value::Array(items) => {
                if items.is_empty() {
                    return Err(invalid(
                        "Header values must be a string or an array of strings, empty array given",
                    ));
                }
                items.iter().map(|(_, v)| one(v, true)).collect()
            }
            other => Ok(vec![one(other, false)?]),
        }
    }

    /// `setHeaders( $headers )`.
    pub fn set_headers(&mut self, headers: &Value) -> Result<(), Thrown> {
        let Value::Array(items) = headers else {
            return Err(user_type_error(
                &format!("{}::setHeaders", self.class_name()),
                1,
                "headers",
                "array",
                headers,
            ));
        };
        for (k, value) in items.iter() {
            let header = match k {
                Key::Int(i) => Value::String(i.to_string().into_bytes()),
                Key::String(s) => Value::String(s.clone()),
            };
            let values = Self::validate_and_trim_header(&header, value)?;
            let header_bytes = header.to_string_bytes();
            let normalized = lower(&header_bytes);
            if let Some(existing) = self.header_names.get(&key(&normalized)).cloned() {
                let existing = existing.to_string_bytes();
                let mut merged = match self.headers.get(&key(&existing)) {
                    Some(Value::Array(a)) => a.iter().map(|(_, v)| v.to_string_bytes()).collect(),
                    _ => Vec::new(),
                };
                merged.extend(values);
                self.headers.insert(key(&existing), list_of(merged));
            } else {
                self.header_names
                    .insert(key(&normalized), Value::String(header_bytes.clone()));
                self.headers.insert(key(&header_bytes), list_of(values));
            }
        }
        Ok(())
    }

    /// `updateHostFromUri()`.
    pub fn update_host_from_uri(&mut self) {
        let Some(uri) = &self.uri else {
            return;
        };
        let mut host = uri.uri.host.clone();
        if host.is_empty() {
            return;
        }
        if let Some(port) = uri.uri.port {
            host.push(b':');
            host.extend(port.to_string().bytes());
        }
        let header = match self.header_names.get(&key(b"host")) {
            Some(existing) => existing.to_string_bytes(),
            None => {
                self.header_names
                    .insert(key(b"host"), Value::String(b"Host".to_vec()));
                b"Host".to_vec()
            }
        };
        let mut merged = PhpArray::new();
        merged.insert(key(&header), list_of(vec![host]));
        for (k, v) in self.headers.iter() {
            if merged.get(k).is_none() {
                merged.insert(k.clone(), v.clone());
            }
        }
        self.headers = merged;
    }

    /// `Stream::create( $body )` for the body of a constructor.
    pub(crate) fn body_stream(body: &Value) -> Result<Option<Stream>, Thrown> {
        match body {
            Value::Null => Ok(None),
            Value::String(s) if s.is_empty() => Ok(None),
            Value::String(s) => Ok(Some(Stream::create(s))),
            other => match Stream::from_value(other) {
                Some(stream) => Ok(Some(stream)),
                None => Err(invalid(
                    "First argument to Stream::create() must be a string, resource or StreamInterface",
                )),
            },
        }
    }

    /// `new Request( $method, $uri, $headers, $body, $version )`.
    pub fn new_request(args: &[Value]) -> Result<Message, Thrown> {
        let arg = |i: usize| args.get(i).cloned();
        let method = user_string(
            "Request::__construct",
            1,
            "method",
            &arg(0).unwrap_or(Value::Null),
        )?;
        let headers = match arg(2) {
            None => Value::Array(PhpArray::new()),
            Some(h @ Value::Array(_)) => h,
            Some(other) => {
                return Err(user_type_error(
                    "Request::__construct",
                    3,
                    "headers",
                    "array",
                    &other,
                ));
            }
        };
        let version = match arg(4) {
            None => b"1.1".to_vec(),
            Some(v) => user_string("Request::__construct", 5, "version", &v)?,
        };
        let uri_arg = arg(1).unwrap_or(Value::Null);
        let uri = match UriObject::from_value(&uri_arg) {
            Some(existing) => existing,
            None => UriObject::create(Uri::new_strict(&uri_arg)?),
        };
        let mut message = Message::new(Kind::Request);
        message.method = method;
        message.uri = Some(uri);
        message.set_headers(&headers)?;
        message.protocol = version;
        if !message.has_header_str(b"host") {
            message.update_host_from_uri();
        }
        let body = arg(3).unwrap_or(Value::Null);
        message.stream = Self::body_stream(&body)?;
        Ok(message)
    }

    /// `new Response( $status, $headers, $body, $version, $reason )`.
    pub fn new_response(args: &[Value]) -> Result<Message, Thrown> {
        let arg = |i: usize| args.get(i).cloned();
        let status = match arg(0) {
            None => 200,
            Some(v) => user_int("Response::__construct", 1, "status", &v)?,
        };
        let headers = match arg(1) {
            None => Value::Array(PhpArray::new()),
            Some(h @ Value::Array(_)) => h,
            Some(other) => {
                return Err(user_type_error(
                    "Response::__construct",
                    2,
                    "headers",
                    "array",
                    &other,
                ));
            }
        };
        let version = match arg(3) {
            None => b"1.1".to_vec(),
            Some(v) => user_string("Response::__construct", 4, "version", &v)?,
        };
        let reason = match arg(4) {
            None | Some(Value::Null) => None,
            Some(v) => Some(user_nullable_string(
                "Response::__construct",
                5,
                "reason",
                &v,
            )?),
        };
        let mut message = Message::new(Kind::Response);
        let body = arg(2).unwrap_or(Value::Null);
        message.stream = Self::body_stream(&body)?;
        message.status_code = status;
        message.set_headers(&headers)?;
        message.reason_phrase = Value::String(match (&reason, phrase(status)) {
            (None, Some(p)) => p.as_bytes().to_vec(),
            (r, _) => r.clone().unwrap_or_default(),
        });
        message.protocol = version;
        Ok(message)
    }

    pub(crate) fn has_header_str(&self, normalized: &[u8]) -> bool {
        self.header_names.get(&key(normalized)).is_some()
    }

    /// The object's dumped properties, in the golden's `wprs_psr7_dump()` shape.
    pub fn dump(&self) -> Value {
        let mut out = PhpArray::new();
        let mut put = |name: &str, value: Value| out.insert(key(name.as_bytes()), value);
        put("headers", Value::Array(self.headers.clone()));
        put("headerNames", Value::Array(self.header_names.clone()));
        put("protocol", Value::String(self.protocol.clone()));
        put(
            "stream",
            self.stream
                .as_ref()
                .map_or(Value::Null, |s| Value::String(s.content.clone())),
        );
        match self.kind {
            Kind::Request | Kind::ServerRequest => {
                put("method", Value::String(self.method.clone()));
                put(
                    "requestTarget",
                    self.request_target
                        .clone()
                        .map_or(Value::Null, Value::String),
                );
                put(
                    "uri",
                    Value::String(
                        self.uri
                            .as_ref()
                            .map(|u| u.uri.to_string_value())
                            .unwrap_or_default(),
                    ),
                );
            }
            Kind::Response => {
                put("reasonPhrase", self.reason_phrase.clone());
                put("statusCode", Value::Int(self.status_code));
            }
        }
        Value::Array(out)
    }

    pub fn get_protocol_version(&self) -> Vec<u8> {
        self.protocol.clone()
    }

    /// `withProtocolVersion( $version )`; `None` is `$this`.
    pub fn with_protocol_version(&self, version: &Value) -> Result<Option<Message>, Thrown> {
        if matches!(
            version,
            Value::Array(_) | Value::Null | Value::Object { .. }
        ) {
            return Err(invalid("Protocol version must be a string"));
        }
        if matches!(version, Value::String(s) if *s == self.protocol) {
            return Ok(None);
        }
        let mut new = self.clone();
        new.protocol = version.to_string_bytes();
        Ok(Some(new))
    }

    pub fn get_headers(&self) -> Value {
        Value::Array(self.headers.clone())
    }

    /// `hasHeader( $header )`.
    pub fn has_header(&self, header: &Value) -> Result<bool, Thrown> {
        let normalized = strtr_lower("strtr", header)?;
        Ok(self.has_header_str(&normalized))
    }

    /// `getHeader( $header )`.
    pub fn get_header(&self, header: &Value) -> Result<Value, Thrown> {
        let Value::String(name) = header else {
            return Err(invalid("Header name must be an RFC 7230 compatible string"));
        };
        let Some(stored) = self.header_names.get(&key(&lower(name))) else {
            return Ok(Value::Array(PhpArray::new()));
        };
        Ok(self
            .headers
            .get(&key(&stored.to_string_bytes()))
            .cloned()
            .unwrap_or(Value::Null))
    }

    /// `getHeaderLine( $header )`.
    pub fn get_header_line(&self, header: &Value) -> Result<Vec<u8>, Thrown> {
        let Value::Array(values) = self.get_header(header)? else {
            return Ok(Vec::new());
        };
        let parts: Vec<Vec<u8>> = values.iter().map(|(_, v)| v.to_string_bytes()).collect();
        Ok(parts.join(&b", "[..]))
    }

    /// `withHeader( $header, $value )`.
    pub fn with_header(&self, header: &Value, value: &Value) -> Result<Message, Thrown> {
        let values = Self::validate_and_trim_header(header, value)?;
        let header_bytes = header.to_string_bytes();
        let normalized = lower(&header_bytes);
        let mut new = self.clone();
        if let Some(existing) = new.header_names.get(&key(&normalized)).cloned() {
            new.headers.remove(&key(&existing.to_string_bytes()));
        }
        new.header_names
            .insert(key(&normalized), Value::String(header_bytes.clone()));
        new.headers.insert(key(&header_bytes), list_of(values));
        Ok(new)
    }

    /// `withAddedHeader( $header, $value )`.
    pub fn with_added_header(&self, header: &Value, value: &Value) -> Result<Message, Thrown> {
        match header {
            Value::String(s) if !s.is_empty() => {}
            _ => return Err(invalid("Header name must be an RFC 7230 compatible string")),
        }
        let mut new = self.clone();
        let mut one = PhpArray::new();
        one.insert(key(&header.to_string_bytes()), value.clone());
        new.set_headers(&Value::Array(one))?;
        Ok(new)
    }

    /// `withoutHeader( $header )`; `None` is `$this`.
    pub fn without_header(&self, header: &Value) -> Result<Option<Message>, Thrown> {
        let Value::String(name) = header else {
            return Err(invalid("Header name must be an RFC 7230 compatible string"));
        };
        let normalized = lower(name);
        let Some(stored) = self.header_names.get(&key(&normalized)).cloned() else {
            return Ok(None);
        };
        let mut new = self.clone();
        new.headers.remove(&key(&stored.to_string_bytes()));
        new.header_names.remove(&key(&normalized));
        Ok(Some(new))
    }

    /// `getBody()`: creates the empty stream on first use.
    pub fn get_body(&mut self) -> Stream {
        self.stream
            .get_or_insert_with(|| Stream::create(b""))
            .clone()
    }

    /// `withBody( $body )`; `None` is `$this`.
    pub fn with_body(&self, body: &Value) -> Result<Option<Message>, Thrown> {
        let Some(stream) = Stream::from_value(body) else {
            return Err(Thrown {
                class: "TypeError",
                message: format!(
                    "{NS}{}::withBody(): Argument #1 ($body) must be of type {MESSAGE_INTERFACE}StreamInterface, {} given",
                    self.class_name(),
                    zend_type(body)
                ),
            });
        };
        if self.stream.as_ref().map(|s| s.id) == Some(stream.id) {
            return Ok(None);
        }
        let mut new = self.clone();
        new.stream = Some(stream);
        Ok(Some(new))
    }

    fn class_name(&self) -> &'static str {
        match self.kind {
            Kind::Request => "Request",
            Kind::Response => "Response",
            Kind::ServerRequest => "ServerRequest",
        }
    }

    // RequestTrait.

    pub fn get_request_target(&self) -> Vec<u8> {
        if let Some(target) = &self.request_target {
            return target.clone();
        }
        let uri = &self.uri.as_ref().expect("a request has a URI").uri;
        let mut target = uri.get_path();
        if target.is_empty() {
            target = b"/".to_vec();
        }
        if !uri.query.is_empty() {
            target.push(b'?');
            target.extend(&uri.query);
        }
        target
    }

    /// `withRequestTarget( $requestTarget )`.
    pub fn with_request_target(&self, target: &Value) -> Result<Message, Thrown> {
        let Value::String(target) = target else {
            return Err(invalid("Request target must be a string"));
        };
        if target
            .iter()
            .any(|b| matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r'))
        {
            return Err(invalid(
                "Invalid request target provided; cannot contain whitespace",
            ));
        }
        let mut new = self.clone();
        new.request_target = Some(target.clone());
        Ok(new)
    }

    /// `withMethod( $method )`.
    pub fn with_method(&self, method: &Value) -> Result<Message, Thrown> {
        let Value::String(method) = method else {
            return Err(invalid("Method must be a string"));
        };
        let mut new = self.clone();
        new.method = method.clone();
        Ok(new)
    }

    /// `withUri( $uri, $preserveHost )`; `None` is `$this`.
    pub fn with_uri(&self, uri: &Value, preserve_host: &Value) -> Result<Option<Message>, Thrown> {
        let Some(uri) = UriObject::from_value(uri) else {
            return Err(Thrown {
                class: "TypeError",
                message: format!(
                    "{NS}Request::withUri(): Argument #1 ($uri) must be of type {MESSAGE_INTERFACE}UriInterface, {} given",
                    zend_type(uri)
                ),
            });
        };
        if self.uri.as_ref().map(|u| u.id) == Some(uri.id) {
            return Ok(None);
        }
        let mut new = self.clone();
        new.uri = Some(uri);
        if !preserve_host.to_bool() || !self.has_header_str(b"host") {
            new.update_host_from_uri();
        }
        Ok(Some(new))
    }

    // Response.

    pub fn get_status_code(&self) -> Value {
        Value::Int(self.status_code)
    }

    /// `getReasonPhrase(): string`, strictly typed.
    pub fn get_reason_phrase(&self) -> Result<Value, Thrown> {
        match &self.reason_phrase {
            Value::String(_) => Ok(self.reason_phrase.clone()),
            other => Err(Thrown {
                class: "TypeError",
                message: format!(
                    "{NS}Response::getReasonPhrase(): Return value must be of type string, {} returned",
                    zend_type(other)
                ),
            }),
        }
    }

    /// `withStatus( $code, $reasonPhrase )`.
    pub fn with_status(&self, code: &Value, reason: &Value) -> Result<Message, Thrown> {
        if !matches!(code, Value::Int(_) | Value::String(_)) {
            return Err(invalid("Status code has to be an integer"));
        }
        let code = code.to_int();
        if !(100..=599).contains(&code) {
            return Err(invalid(&format!(
                "Status code has to be an integer between 100 and 599. A status code of {code} was given"
            )));
        }
        let mut new = self.clone();
        new.status_code = code;
        let empty =
            matches!(reason, Value::Null) || matches!(reason, Value::String(s) if s.is_empty());
        new.reason_phrase = match (empty, phrase(code)) {
            (true, Some(p)) => Value::String(p.as_bytes().to_vec()),
            _ => reason.clone(),
        };
        Ok(new)
    }
}

pub(crate) fn user_type_error(
    function: &str,
    position: usize,
    name: &str,
    expected: &str,
    value: &Value,
) -> Thrown {
    Thrown {
        class: "TypeError",
        message: format!(
            "{NS}{function}(): Argument #{position} (${name}) must be of type {expected}, {} given",
            zend_type(value)
        ),
    }
}

pub(crate) fn user_string(
    function: &str,
    position: usize,
    name: &str,
    value: &Value,
) -> Result<Vec<u8>, Thrown> {
    match value {
        Value::Null | Value::Array(_) | Value::Object { .. } => {
            Err(user_type_error(function, position, name, "string", value))
        }
        other => Ok(other.to_string_bytes()),
    }
}

pub(crate) fn user_nullable_string(
    function: &str,
    position: usize,
    name: &str,
    value: &Value,
) -> Result<Vec<u8>, Thrown> {
    match value {
        Value::Array(_) | Value::Object { .. } => {
            Err(user_type_error(function, position, name, "?string", value))
        }
        other => Ok(other.to_string_bytes()),
    }
}

pub(crate) fn user_int(
    function: &str,
    position: usize,
    name: &str,
    value: &Value,
) -> Result<i64, Thrown> {
    let fail = || user_type_error(function, position, name, "int", value);
    match value {
        Value::Int(i) => Ok(*i),
        Value::Bool(b) => Ok(i64::from(*b)),
        Value::Float(f) if f.is_finite() && f.abs() < 9.0e18 => Ok(f.trunc() as i64),
        Value::String(_) => match value.numeric_value() {
            Some(Value::Int(i)) => Ok(i),
            Some(Value::Float(f)) if f.is_finite() && f.abs() < 9.0e18 => Ok(f.trunc() as i64),
            _ => Err(fail()),
        },
        _ => Err(fail()),
    }
}
