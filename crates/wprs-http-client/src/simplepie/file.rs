//! `SimplePie\File` (`wp-includes/SimplePie/src/File.php`): header handling, `fromResponse()`
//! and the local-file constructor branch. Fetching `http(s)://` URLs needs the network and
//! stays unported (the constructor fails explicitly for them).
use crate::requests::{Thrown, zend_type};
use crate::simplepie::http_response::{Psr7Response, RawTextResponse};
use wprs_php::{Key, PhpArray, Value};

pub const CLASS: &str = "SimplePie\\File";
const FILE_SOURCE_LOCAL: i64 = 2;
const FILE_SOURCE_FILE_GET_CONTENTS: i64 = 16;

fn key(bytes: &[u8]) -> Key {
    Key::from_bytes(bytes.to_vec())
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

fn type_error(method: &str, pos: usize, name: &str, expected: &str, v: &Value) -> Thrown {
    Thrown {
        class: "TypeError",
        message: format!(
            "{CLASS}::{method}(): Argument #{pos} (${name}) must be of type {expected}, {} given",
            zend_type(v)
        ),
    }
}

fn string_arg(method: &str, pos: usize, name: &str, v: &Value) -> Result<Vec<u8>, Thrown> {
    match v {
        Value::Null | Value::Array(_) | Value::Object { .. } => {
            Err(type_error(method, pos, name, "string", v))
        }
        other => Ok(other.to_string_bytes()),
    }
}

/// `misc::int_param` prefixes its messages with the Misc class; the argument belongs to File.
fn fix_prefix(mut e: Thrown) -> Thrown {
    e.message = e
        .message
        .replace("SimplePie\\Misc::SimplePie\\File::", "SimplePie\\File::");
    e
}

fn closure_error(name: &str, expected: &str, v: &Value) -> Thrown {
    Thrown {
        class: "TypeError",
        message: format!(
            "{CLASS}::SimplePie\\{{closure}}(): Argument #1 (${name}) must be of type {expected}, {} given",
            zend_type(v)
        ),
    }
}

fn trim_php(bytes: &[u8]) -> Vec<u8> {
    let ws = |b: &u8| matches!(*b, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0b);
    let start = bytes.iter().position(|b| !ws(b)).unwrap_or(bytes.len());
    let end = bytes.iter().rposition(|b| !ws(b)).map_or(start, |i| i + 1);
    bytes[start..end].to_vec()
}

fn list(values: Vec<Value>) -> PhpArray {
    let mut a = PhpArray::new();
    for (i, v) in values.into_iter().enumerate() {
        a.insert(Key::Int(i as i64), v);
    }
    a
}

/// `implode( $sep, $values )` over an array value.
fn implode(sep: &[u8], values: &PhpArray) -> Vec<u8> {
    let parts: Vec<Vec<u8>> = values.iter().map(|(_, v)| v.to_string_bytes()).collect();
    parts.join(sep)
}

/// `(array) $value`.
fn array_cast(value: &Value) -> PhpArray {
    match value {
        Value::Null => PhpArray::new(),
        Value::Array(a) => a.clone(),
        Value::Object { properties, .. } => properties.clone(),
        other => list(vec![other.clone()]),
    }
}

#[derive(Clone, Debug)]
pub struct File {
    pub url: Value,
    pub useragent: Value,
    pub success: bool,
    pub parsed_headers: PhpArray,
    pub last_headers: PhpArray,
    pub headers: PhpArray,
    pub body: Value,
    pub status_code: i64,
    pub redirects: i64,
    pub error: Value,
    pub method: i64,
    pub permanent_url: Value,
    pub permanent_url_mutable: bool,
}

impl File {
    fn blank() -> Self {
        Self {
            url: Value::Null,
            useragent: Value::Null,
            success: true,
            parsed_headers: PhpArray::new(),
            last_headers: PhpArray::new(),
            headers: PhpArray::new(),
            body: Value::Null,
            status_code: 0,
            redirects: 0,
            error: Value::Null,
            method: 0,
            permanent_url: Value::Null,
            permanent_url_mutable: true,
        }
    }

    /// `__construct( string $url, int $timeout = 10, ... )` for non-HTTP sources.
    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let null = Value::Null;
        let url = string_arg("__construct", 1, "url", args.first().unwrap_or(&null))?;
        // The remaining parameters are only type-checked here.
        if let Some(v) = args.get(1) {
            super::misc::int_param("SimplePie\\File::__construct", 2, "timeout", v)
                .map_err(fix_prefix)?;
        }
        if let Some(v) = args.get(2) {
            super::misc::int_param("SimplePie\\File::__construct", 3, "redirects", v)
                .map_err(fix_prefix)?;
        }
        match args.get(3) {
            None | Some(Value::Null | Value::Array(_)) => {}
            Some(other) => return Err(type_error("__construct", 4, "headers", "?array", other)),
        }
        let useragent = match args.get(4) {
            None | Some(Value::Null) => Value::Null,
            Some(v @ (Value::String(_) | Value::Int(_) | Value::Float(_) | Value::Bool(_))) => {
                Value::String(v.to_string_bytes())
            }
            Some(other) => return Err(type_error("__construct", 5, "useragent", "?string", other)),
        };
        let mut f = Self::blank();
        f.url = Value::String(url.clone());
        f.permanent_url = Value::String(url.clone());
        f.useragent = useragent;
        let lower: Vec<u8> = url.iter().take(8).map(u8::to_ascii_lowercase).collect();
        if lower.starts_with(b"http://") || lower.starts_with(b"https://") {
            return Err(Thrown {
                class: "RuntimeException",
                message: "SimplePie\\File: fetching remote URLs is not ported".to_owned(),
            });
        }
        f.method = FILE_SOURCE_LOCAL | FILE_SOURCE_FILE_GET_CONTENTS;
        let path = String::from_utf8_lossy(&url).into_owned();
        let content = if url.is_empty() || url == b"0" || url.contains(&0) {
            None
        } else {
            std::fs::read(&path).ok()
        };
        match content {
            None => {
                f.body = Value::String(Vec::new());
                f.error = Value::String(format!("file \"{path}\" is not readable").into_bytes());
                f.success = false;
            }
            Some(body) => {
                f.body = Value::String(body);
                f.status_code = 200;
            }
        }
        if f.success
            && let Value::String(body) = &f.body
        {
            // preg_replace( '/^[ \n\r\t\v]+</', '<', $body ): \v also covers FF and NEL (0x85).
            let n = body
                .iter()
                .take_while(|b| matches!(**b, b' ' | b'\n' | b'\r' | b'\t' | 0x0b | 0x0c | 0x85))
                .count();
            if n > 0 && body.get(n) == Some(&b'<') {
                f.body = Value::String(body[n..].to_vec());
            }
        }
        Ok(f)
    }

    pub fn get_permanent_uri(&self) -> Vec<u8> {
        self.permanent_url.to_string_bytes()
    }

    pub fn get_final_requested_uri(&self) -> Vec<u8> {
        self.url.to_string_bytes()
    }

    pub fn get_status_code(&self) -> i64 {
        self.status_code
    }

    /// The private `maybe_update_headers()`.
    pub fn maybe_update_headers(&mut self) -> Result<(), Thrown> {
        if self.headers != self.last_headers {
            let mut parsed = PhpArray::new();
            for (k, line) in self.headers.iter() {
                let bytes = match line {
                    Value::Null | Value::Array(_) | Value::Object { .. } => {
                        return Err(closure_error("header_line", "string", line));
                    }
                    other => other.to_string_bytes(),
                };
                let value = if !bytes.contains(&b',') {
                    list(vec![Value::String(bytes)])
                } else {
                    list(
                        bytes
                            .split(|&b| b == b',')
                            .map(|p| Value::String(trim_php(p)))
                            .collect(),
                    )
                };
                parsed.insert(k.clone(), Value::Array(value));
            }
            self.parsed_headers = parsed;
        }
        self.last_headers = self.headers.clone();
        Ok(())
    }

    /// The private `flatten_headers( array $headers ): array`.
    pub fn flatten_headers(headers: &PhpArray) -> Result<PhpArray, Thrown> {
        let mut out = PhpArray::new();
        for (k, values) in headers.iter() {
            let Value::Array(a) = values else {
                return Err(closure_error("values", "array", values));
            };
            out.insert(k.clone(), Value::String(implode(b",", a)));
        }
        Ok(out)
    }

    pub fn flatten_headers_method(arg: &Value) -> Result<PhpArray, Thrown> {
        match arg {
            Value::Array(a) => Self::flatten_headers(a),
            other => Err(type_error("flatten_headers", 1, "headers", "array", other)),
        }
    }

    /// The private `set_headers( array $headers )`.
    pub fn set_headers(&mut self, headers: &PhpArray) -> Result<(), Thrown> {
        self.parsed_headers = headers.clone();
        self.headers = Self::flatten_headers(headers)?;
        self.last_headers = self.headers.clone();
        Ok(())
    }

    pub fn set_headers_method(&mut self, arg: &Value) -> Result<(), Thrown> {
        match arg {
            Value::Array(a) => self.set_headers(a),
            other => Err(type_error("set_headers", 1, "headers", "array", other)),
        }
    }

    pub fn get_headers(&mut self) -> Result<Value, Thrown> {
        self.maybe_update_headers()?;
        Ok(Value::Array(self.parsed_headers.clone()))
    }

    fn header_lookup(&mut self, args: &[Value], method: &str) -> Result<Value, Thrown> {
        let name = string_arg(method, 1, "name", args.first().unwrap_or(&Value::Null))?;
        self.maybe_update_headers()?;
        Ok(self
            .parsed_headers
            .get(&key(&name.to_ascii_lowercase()))
            .filter(|v| !matches!(v, Value::Null))
            .cloned()
            .unwrap_or_else(|| Value::Array(PhpArray::new())))
    }

    pub fn get_header(&mut self, args: &[Value]) -> Result<Value, Thrown> {
        let v = self.header_lookup(args, "get_header")?;
        match v {
            Value::Array(_) => Ok(v),
            other => Err(Thrown {
                class: "TypeError",
                message: format!(
                    "{CLASS}::get_header(): Return value must be of type array, {} returned",
                    zend_type(&other)
                ),
            }),
        }
    }

    pub fn has_header(&mut self, args: &[Value]) -> Result<bool, Thrown> {
        let name = string_arg(
            "has_header",
            1,
            "name",
            args.first().unwrap_or(&Value::Null),
        )?;
        self.maybe_update_headers()?;
        let found = self.get_header(&[Value::String(name)])?;
        Ok(!matches!(&found, Value::Array(a) if a.iter().next().is_none()))
    }

    pub fn with_header(&mut self, args: &[Value]) -> Result<Self, Thrown> {
        let null = Value::Null;
        let name = string_arg("with_header", 1, "name", args.first().unwrap_or(&null))?;
        self.maybe_update_headers()?;
        let mut new = self.clone();
        let mut merged = PhpArray::new();
        merged.insert(
            key(&name.to_ascii_lowercase()),
            Value::Array(array_cast(args.get(1).unwrap_or(&null))),
        );
        let current = self.get_headers()?;
        if let Value::Array(cur) = current {
            for (k, v) in cur.iter() {
                if merged.get(k).is_none() {
                    merged.insert(k.clone(), v.clone());
                }
            }
        }
        new.set_headers(&merged)?;
        Ok(new)
    }

    pub fn get_header_line(&mut self, args: &[Value]) -> Result<Vec<u8>, Thrown> {
        let name = string_arg(
            "get_header_line",
            1,
            "name",
            args.first().unwrap_or(&Value::Null),
        )?;
        self.maybe_update_headers()?;
        match self.get_header(&[Value::String(name)])? {
            Value::Array(a) => Ok(implode(b", ", &a)),
            _ => Ok(Vec::new()),
        }
    }

    pub fn get_body_content(&self) -> Vec<u8> {
        self.body.to_string_bytes()
    }

    /// `fromResponse( Response $response )`.
    pub fn from_response(arg: &Value) -> Result<Self, Thrown> {
        let (headers, url, body, status, permanent) = if let Some(r) =
            RawTextResponse::from_value(arg)
        {
            let h = r.get_headers();
            (
                h,
                r.get_final_requested_uri(),
                r.get_body_content(),
                r.get_status_code(),
                r.get_permanent_uri(),
            )
        } else if let Some(r) = Psr7Response::from_value(arg) {
            (
                r.get_headers(),
                r.get_final_requested_uri(),
                r.get_body_content(),
                r.get_status_code(),
                r.get_permanent_uri(),
            )
        } else if let Some(mut f) = Self::from_value(arg) {
            let h = f.get_headers()?;
            (
                h,
                f.get_final_requested_uri(),
                f.get_body_content(),
                f.get_status_code(),
                f.get_permanent_uri(),
            )
        } else {
            return Err(Thrown {
                class: "TypeError",
                message: format!(
                    "{CLASS}::fromResponse(): Argument #1 ($response) must be of type SimplePie\\HTTP\\Response, {} given",
                    zend_type(arg)
                ),
            });
        };
        let mut flat = PhpArray::new();
        if let Value::Array(hs) = &headers {
            for (name, header) in hs.iter() {
                let Value::Array(values) = header else {
                    return Err(Thrown {
                        class: "TypeError",
                        message:
                            "implode(): Argument #2 ($array) must be of type ?array, string given"
                                .to_owned(),
                    });
                };
                flat.insert(name.clone(), Value::String(implode(b", ", values)));
            }
        }
        let mut f = Self::blank();
        f.url = Value::String(url);
        f.useragent = Value::Null;
        f.headers = flat;
        f.body = Value::String(body);
        f.status_code = status;
        f.permanent_url = Value::String(permanent);
        Ok(f)
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: CLASS.to_owned(),
            properties: kv(&[
                ("url", self.url.clone()),
                ("useragent", self.useragent.clone()),
                ("success", Value::Bool(self.success)),
                ("parsed_headers", Value::Array(self.parsed_headers.clone())),
                ("last_headers", Value::Array(self.last_headers.clone())),
                ("headers", Value::Array(self.headers.clone())),
                ("body", self.body.clone()),
                ("status_code", Value::Int(self.status_code)),
                ("redirects", Value::Int(self.redirects)),
                ("error", self.error.clone()),
                ("method", Value::Int(self.method)),
                ("permanent_url", self.permanent_url.clone()),
                (
                    "permanentUrlMutable",
                    Value::Bool(self.permanent_url_mutable),
                ),
            ]),
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != CLASS {
            return None;
        }
        let arr = |n: &str| match get(properties, n) {
            Some(Value::Array(a)) => Some(a.clone()),
            _ => None,
        };
        let int = |n: &str| match get(properties, n) {
            Some(Value::Int(i)) => Some(*i),
            _ => None,
        };
        Some(Self {
            url: get(properties, "url")?.clone(),
            useragent: get(properties, "useragent")?.clone(),
            success: matches!(get(properties, "success")?, Value::Bool(true)),
            parsed_headers: arr("parsed_headers")?,
            last_headers: arr("last_headers")?,
            headers: arr("headers")?,
            body: get(properties, "body")?.clone(),
            status_code: int("status_code")?,
            redirects: int("redirects")?,
            error: get(properties, "error")?.clone(),
            method: int("method")?,
            permanent_url: get(properties, "permanent_url")?.clone(),
            permanent_url_mutable: matches!(
                get(properties, "permanentUrlMutable")?,
                Value::Bool(true)
            ),
        })
    }
}
