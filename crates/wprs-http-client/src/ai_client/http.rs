//! `WordPress\AiClient\Providers\Http`: HeadersCollection, RequestOptions, Request,
//! Response, ApiKeyRequestAuthentication, the HTTP exceptions and the Util classes.
//!
//! Library-internal calls run under `declare(strict_types=1)`, so each entry point takes a
//! `strict` flag where PHP would coerce arguments from the (non-strict) caller instead.
use super::dto::{is_array_shape, validate_from_array_data};
use super::enums::{EnumInstance, enum_def};
use super::http_util::{http_build_query, json_encode};
use super::model_config::{strict_float, strict_int, weak_float, weak_int};
use super::{invalid_arg, key, req_array, strict_string, type_error, weak_string};
use crate::psr7_message::Message;
use crate::requests::Thrown;
use wprs_php::{Key, PhpArray, Value};

const NS: &str = "WordPress\\AiClient\\Providers\\Http\\";
const ABSTRACT_ENUM: &str = "WordPress\\AiClient\\Common\\AbstractEnum";
const HTTP_METHOD_ENUM: &str = "WordPress\\AiClient\\Providers\\Http\\Enums\\HttpMethodEnum";

fn s(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn kv(pairs: &[(&str, Value)]) -> PhpArray {
    let mut a = PhpArray::new();
    for (k, v) in pairs {
        a.insert(key(k.as_bytes()), v.clone());
    }
    a
}

fn schema(json: &str) -> PhpArray {
    match Value::from_json(serde_json::from_str(json).expect("schema literal")) {
        Value::Array(a) => a,
        _ => unreachable!("schema is an object"),
    }
}

fn get<'a>(arr: &'a PhpArray, name: &str) -> Option<&'a Value> {
    arr.get(&key(name.as_bytes()))
}

fn get_set<'a>(arr: &'a PhpArray, name: &str) -> Option<&'a Value> {
    get(arr, name).filter(|v| !matches!(v, Value::Null))
}

fn php_trim(bytes: &[u8]) -> Vec<u8> {
    let is_ws = |b: &u8| matches!(*b, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0b);
    let start = bytes.iter().position(|b| !is_ws(b)).unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|b| !is_ws(b))
        .map_or(start, |i| i + 1);
    bytes[start..end].to_vec()
}

fn lower(bytes: &[u8]) -> Vec<u8> {
    bytes.to_ascii_lowercase()
}

fn key_value(k: &Key) -> Value {
    match k {
        Key::Int(i) => Value::Int(*i),
        Key::String(b) => Value::String(b.clone()),
    }
}

fn list(values: Vec<Value>) -> PhpArray {
    let mut a = PhpArray::new();
    for (i, v) in values.into_iter().enumerate() {
        a.insert(Key::Int(i as i64), v);
    }
    a
}

/// PHP `empty()` on a string.
fn empty_string(bytes: &[u8]) -> bool {
    bytes.is_empty() || bytes == b"0"
}

fn json_exception(e: (i64, &'static str)) -> Thrown {
    Thrown {
        class: "JsonException",
        message: e.1.to_owned(),
    }
}

/// An object-typed parameter: `Some(properties)` for an instance of `class`.
fn object_arg<'a>(
    function: &str,
    pos: usize,
    name: &str,
    class: &str,
    nullable: bool,
    value: &'a Value,
) -> Result<Option<&'a PhpArray>, Thrown> {
    match value {
        Value::Object {
            class: c,
            properties,
        } if c == class => Ok(Some(properties)),
        Value::Null if nullable => Ok(None),
        other => Err(type_error(
            function,
            pos,
            name,
            &if nullable {
                format!("?{class}")
            } else {
                class.to_owned()
            },
            other,
        )),
    }
}

fn string_param(
    strict: bool,
    f: &str,
    pos: usize,
    name: &str,
    v: &Value,
) -> Result<Vec<u8>, Thrown> {
    if strict {
        strict_string(f, pos, name, v)
    } else {
        weak_string(f, pos, name, v)
    }
}

fn array_param(f: &str, pos: usize, name: &str, v: &Value) -> Result<PhpArray, Thrown> {
    req_array(f, pos, name, v)
}

/// `HttpMethodEnum::from( $value )` called from library code (strict types).
fn method_from_strict(value: &Value) -> Result<EnumInstance, Thrown> {
    let Value::String(_) = value else {
        return Err(type_error(
            &format!("{ABSTRACT_ENUM}::from"),
            1,
            "value",
            "string",
            value,
        ));
    };
    EnumInstance::from(enum_def(HTTP_METHOD_ENUM).expect("HttpMethodEnum"), value)
}

/// `isArrayShape( array $array )`: the parameter check belongs to AbstractDataTransferObject.
fn shape_array(arg: &Value) -> Result<PhpArray, Thrown> {
    req_array(
        "WordPress\\AiClient\\Common\\AbstractDataTransferObject::isArrayShape",
        1,
        "array",
        arg,
    )
}

fn php_sprintf_d(n: i64) -> String {
    n.to_string()
}

// ============================================================================
// HeadersCollection
// ============================================================================

/// `Collections\HeadersCollection`.
#[derive(Clone, Debug, Default)]
pub struct HeadersCollection {
    pub headers: PhpArray,
    pub headers_map: PhpArray,
}

impl HeadersCollection {
    pub const CLASS: &'static str =
        "WordPress\\AiClient\\Providers\\Http\\Collections\\HeadersCollection";

    /// `__construct( array $headers = [] )` called from outside the class (weak types).
    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let headers = match args.first() {
            None => PhpArray::new(),
            Some(v) => array_param(&f, 1, "headers", v)?,
        };
        Self::from_array(&headers)
    }

    /// The constructor body: `foreach ( $headers as $name => $value ) $this->set(...)`.
    pub fn from_array(headers: &PhpArray) -> Result<Self, Thrown> {
        let mut c = Self::default();
        for (k, v) in headers.iter() {
            c.set_value(&key_value(k), v, true)?;
        }
        Ok(c)
    }

    /// `set( string $name, $value )` with the caller's typing mode.
    pub fn set_value(&mut self, name: &Value, value: &Value, strict: bool) -> Result<(), Thrown> {
        let f = format!("{}::set", Self::CLASS);
        let name = string_param(strict, &f, 1, "name", name)?;
        self.set(&name, value)
    }

    fn set(&mut self, name: &[u8], value: &Value) -> Result<(), Thrown> {
        let normalized = match value {
            Value::Array(a) => list(a.iter().map(|(_, v)| v.clone()).collect()),
            // explode( ',', $value ) runs under strict types in the library.
            Value::String(text) => list(
                text.split(|&b| b == b',')
                    .map(|part| Value::String(php_trim(part)))
                    .collect(),
            ),
            other => return Err(type_error("explode", 2, "string", "string", other)),
        };
        let lower_name = lower(name);
        if let Some(Value::String(old)) = self.headers_map.get(&Key::from_bytes(lower_name.clone()))
        {
            let old = old.clone();
            if old != name {
                self.headers.remove(&Key::from_bytes(old));
            }
        }
        self.headers
            .insert(Key::from_bytes(name.to_vec()), Value::Array(normalized));
        self.headers_map
            .insert(Key::from_bytes(lower_name), Value::String(name.to_vec()));
        Ok(())
    }

    pub fn get(&self, args: &[Value]) -> Result<Value, Thrown> {
        let name = weak_string(
            &format!("{}::get", Self::CLASS),
            1,
            "name",
            args.first().unwrap_or(&Value::Null),
        )?;
        Ok(self.get_bytes(&name))
    }

    fn get_bytes(&self, name: &[u8]) -> Value {
        match self.headers_map.get(&Key::from_bytes(lower(name))) {
            Some(Value::String(actual)) => self
                .headers
                .get(&Key::from_bytes(actual.clone()))
                .cloned()
                .unwrap_or(Value::Null),
            _ => Value::Null,
        }
    }

    pub fn get_all(&self) -> Value {
        Value::Array(self.headers.clone())
    }

    pub fn get_as_string(&self, args: &[Value]) -> Result<Value, Thrown> {
        let name = weak_string(
            &format!("{}::getAsString", Self::CLASS),
            1,
            "name",
            args.first().unwrap_or(&Value::Null),
        )?;
        Ok(self.get_as_string_bytes(&name))
    }

    fn get_as_string_bytes(&self, name: &[u8]) -> Value {
        match self.get_bytes(name) {
            Value::Array(values) => {
                let parts: Vec<Vec<u8>> = values.iter().map(|(_, v)| v.to_string_bytes()).collect();
                Value::String(parts.join(&b", "[..]))
            }
            _ => Value::Null,
        }
    }

    pub fn has(&self, args: &[Value]) -> Result<bool, Thrown> {
        let name = weak_string(
            &format!("{}::has", Self::CLASS),
            1,
            "name",
            args.first().unwrap_or(&Value::Null),
        )?;
        Ok(self.has_bytes(&name))
    }

    fn has_bytes(&self, name: &[u8]) -> bool {
        self.headers_map
            .get(&Key::from_bytes(lower(name)))
            .is_some_and(|v| !matches!(v, Value::Null))
    }

    /// `withHeader( string $name, $value )`.
    pub fn with_header(&self, name: &Value, value: &Value, strict: bool) -> Result<Self, Thrown> {
        let f = format!("{}::withHeader", Self::CLASS);
        let name = string_param(strict, &f, 1, "name", name)?;
        let mut new = self.clone();
        new.set(&name, value)?;
        Ok(new)
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                ("headers", Value::Array(self.headers.clone())),
                ("headersMap", Value::Array(self.headers_map.clone())),
            ]),
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != Self::CLASS {
            return None;
        }
        let arr = |n: &str| match get(properties, n) {
            Some(Value::Array(a)) => Some(a.clone()),
            _ => None,
        };
        Some(Self {
            headers: arr("headers")?,
            headers_map: arr("headersMap")?,
        })
    }
}

// ============================================================================
// RequestOptions
// ============================================================================

/// `DTO\RequestOptions`.
#[derive(Clone, Debug, Default)]
pub struct RequestOptions {
    pub timeout: Option<f64>,
    pub connect_timeout: Option<f64>,
    pub max_redirects: Option<i64>,
}

fn opt_float_param(strict: bool, f: &str, name: &str, v: &Value) -> Result<Option<f64>, Thrown> {
    if matches!(v, Value::Null) {
        return Ok(None);
    }
    let r = if strict {
        strict_float(f, 1, name, v)
    } else {
        weak_float(f, 1, name, v)
    };
    match r {
        Ok(x) => Ok(Some(x)),
        Err(mut e) => {
            e.message = e.message.replace("of type float,", "of type ?float,");
            Err(e)
        }
    }
}

fn opt_int_param(strict: bool, f: &str, name: &str, v: &Value) -> Result<Option<i64>, Thrown> {
    if matches!(v, Value::Null) {
        return Ok(None);
    }
    let r = if strict {
        strict_int(f, 1, name, v)
    } else {
        weak_int(f, 1, name, v)
    };
    match r {
        Ok(x) => Ok(Some(x)),
        Err(mut e) => {
            e.message = e.message.replace("of type int,", "of type ?int,");
            Err(e)
        }
    }
}

impl RequestOptions {
    pub const CLASS: &'static str = "WordPress\\AiClient\\Providers\\Http\\DTO\\RequestOptions";

    fn validate_timeout(value: Option<f64>, field: &str) -> Result<(), Thrown> {
        if let Some(v) = value
            && v < 0.0
        {
            return Err(invalid_arg(format!(
                "Request option \"{field}\" must be greater than or equal to 0."
            )));
        }
        Ok(())
    }

    /// The private method called with caller-level (weak) arguments.
    pub fn validate_timeout_method(&self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::validateTimeout", Self::CLASS);
        let a0 = args.first().unwrap_or(&Value::Null);
        let a1 = args.get(1).unwrap_or(&Value::Null);
        let value = opt_float_param(false, &f, "value", a0)?;
        let field = weak_string(&f, 2, "fieldName", a1)?;
        Self::validate_timeout(value, &String::from_utf8_lossy(&field))
    }

    pub fn set_timeout(&mut self, arg: &Value, strict: bool) -> Result<(), Thrown> {
        let f = format!("{}::setTimeout", Self::CLASS);
        let v = opt_float_param(strict, &f, "timeout", arg)?;
        Self::validate_timeout(v, "timeout")?;
        self.timeout = v;
        Ok(())
    }

    pub fn set_connect_timeout(&mut self, arg: &Value, strict: bool) -> Result<(), Thrown> {
        let f = format!("{}::setConnectTimeout", Self::CLASS);
        let v = opt_float_param(strict, &f, "timeout", arg)?;
        Self::validate_timeout(v, "connectTimeout")?;
        self.connect_timeout = v;
        Ok(())
    }

    pub fn set_max_redirects(&mut self, arg: &Value, strict: bool) -> Result<(), Thrown> {
        let f = format!("{}::setMaxRedirects", Self::CLASS);
        let v = opt_int_param(strict, &f, "maxRedirects", arg)?;
        if let Some(n) = v
            && n < 0
        {
            return Err(invalid_arg(
                "Request option \"maxRedirects\" must be greater than or equal to 0.",
            ));
        }
        self.max_redirects = v;
        Ok(())
    }

    pub fn get_timeout(&self) -> Value {
        self.timeout.map_or(Value::Null, Value::Float)
    }

    pub fn get_connect_timeout(&self) -> Value {
        self.connect_timeout.map_or(Value::Null, Value::Float)
    }

    pub fn allows_redirects(&self) -> Value {
        self.max_redirects
            .map_or(Value::Null, |n| Value::Bool(n > 0))
    }

    pub fn get_max_redirects(&self) -> Value {
        self.max_redirects.map_or(Value::Null, Value::Int)
    }

    pub fn to_array(&self) -> PhpArray {
        let mut data = PhpArray::new();
        if let Some(t) = self.timeout {
            data.insert(key(b"timeout"), Value::Float(t));
        }
        if let Some(t) = self.connect_timeout {
            data.insert(key(b"connectTimeout"), Value::Float(t));
        }
        if let Some(n) = self.max_redirects {
            data.insert(key(b"maxRedirects"), Value::Int(n));
        }
        data
    }

    /// `fromArray( array $array )`; `strict` is whether the caller runs under strict types.
    pub fn from_array_value(arg: &Value, strict: bool) -> Result<Self, Thrown> {
        let _ = strict;
        let array = req_array(&format!("{}::fromArray", Self::CLASS), 1, "array", arg)?;
        Self::from_array(&array)
    }

    pub fn from_array(array: &PhpArray) -> Result<Self, Thrown> {
        let mut inst = Self::default();
        if let Some(v) = get_set(array, "timeout") {
            inst.set_timeout(&Value::Float(v.to_float()), true)?;
        }
        if let Some(v) = get_set(array, "connectTimeout") {
            inst.set_connect_timeout(&Value::Float(v.to_float()), true)?;
        }
        if let Some(v) = get_set(array, "maxRedirects") {
            inst.set_max_redirects(&Value::Int(v.to_int()), true)?;
        }
        Ok(inst)
    }

    pub fn is_array_shape(arg: &Value) -> Result<bool, Thrown> {
        is_array_shape(Self::from_array(&shape_array(arg)?))
    }

    pub fn get_json_schema() -> PhpArray {
        schema(
            r#"{"type":"object","properties":{"timeout":{"type":["number","null"],"minimum":0,"description":"Maximum duration in seconds to wait for the full response."},"connectTimeout":{"type":["number","null"],"minimum":0,"description":"Maximum duration in seconds to wait for the initial connection."},"maxRedirects":{"type":["integer","null"],"minimum":0,"description":"Maximum redirects to follow. 0 disables, null is unspecified."}},"additionalProperties":false}"#,
        )
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                ("timeout", self.get_timeout()),
                ("connectTimeout", self.get_connect_timeout()),
                ("maxRedirects", self.get_max_redirects()),
            ]),
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != Self::CLASS {
            return None;
        }
        let float = |n: &str| match get(properties, n) {
            Some(Value::Float(f)) => Some(*f),
            _ => None,
        };
        Some(Self {
            timeout: float("timeout"),
            connect_timeout: float("connectTimeout"),
            max_redirects: match get(properties, "maxRedirects") {
                Some(Value::Int(i)) => Some(*i),
                _ => None,
            },
        })
    }
}

// ============================================================================
// Request
// ============================================================================

/// `DTO\Request`.
#[derive(Clone, Debug)]
pub struct Request {
    pub method: EnumInstance,
    pub uri: Vec<u8>,
    pub headers: HeadersCollection,
    pub data: Option<PhpArray>,
    pub body: Option<Vec<u8>>,
    pub options: Option<RequestOptions>,
}

impl Request {
    pub const CLASS: &'static str = "WordPress\\AiClient\\Providers\\Http\\DTO\\Request";

    /// `__construct( HttpMethodEnum $method, string $uri, array $headers = [], $data = null, ?RequestOptions $options = null )`.
    pub fn new(args: &[Value], strict: bool) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let null = Value::Null;
        let a = |i: usize| args.get(i).unwrap_or(&null);
        let method = match object_arg(&f, 1, "method", HTTP_METHOD_ENUM, false, a(0))? {
            Some(_) => EnumInstance::from_value(a(0))
                .ok_or_else(|| type_error(&f, 1, "method", HTTP_METHOD_ENUM, a(0)))?,
            None => unreachable!("method is not nullable"),
        };
        let uri = string_param(strict, &f, 2, "uri", a(1))?;
        let headers = match args.get(2) {
            None => PhpArray::new(),
            Some(v) => array_param(&f, 3, "headers", v)?,
        };
        let options = match object_arg(
            &f,
            5,
            "options",
            RequestOptions::CLASS,
            true,
            args.get(4).unwrap_or(&null),
        )? {
            Some(_) => RequestOptions::from_value(a(4)),
            None => None,
        };
        if empty_string(&uri) {
            return Err(invalid_arg("URI cannot be empty."));
        }
        let headers = HeadersCollection::from_array(&headers)?;
        let (mut body, mut data) = (None, None);
        match args.get(3).unwrap_or(&null) {
            Value::String(text) => body = Some(text.clone()),
            Value::Array(arr) => data = Some(arr.clone()),
            _ => {}
        }
        Ok(Self {
            method,
            uri,
            headers,
            data,
            body,
            options,
        })
    }

    pub fn get_method(&self) -> Value {
        self.method.to_value()
    }

    pub fn get_uri(&self) -> Vec<u8> {
        if self.method.value == b"GET"
            && let Some(data) = &self.data
            && !data.is_empty()
        {
            let sep: &[u8] = if self.uri.contains(&b'?') { b"&" } else { b"?" };
            let mut out = self.uri.clone();
            out.extend_from_slice(sep);
            out.extend(http_build_query(data));
            return out;
        }
        self.uri.clone()
    }

    pub fn get_headers(&self) -> Value {
        self.headers.get_all()
    }

    pub fn get_header(&self, args: &[Value]) -> Result<Value, Thrown> {
        let name = weak_string(
            &format!("{}::getHeader", Self::CLASS),
            1,
            "name",
            args.first().unwrap_or(&Value::Null),
        )?;
        Ok(self.headers.get_bytes(&name))
    }

    pub fn get_header_as_string(&self, args: &[Value]) -> Result<Value, Thrown> {
        let name = weak_string(
            &format!("{}::getHeaderAsString", Self::CLASS),
            1,
            "name",
            args.first().unwrap_or(&Value::Null),
        )?;
        Ok(self.headers.get_as_string_bytes(&name))
    }

    pub fn has_header(&self, args: &[Value]) -> Result<bool, Thrown> {
        let name = weak_string(
            &format!("{}::hasHeader", Self::CLASS),
            1,
            "name",
            args.first().unwrap_or(&Value::Null),
        )?;
        Ok(self.headers.has_bytes(&name))
    }

    pub fn get_body(&self) -> Result<Option<Vec<u8>>, Thrown> {
        if !self.method.has_body() {
            return Ok(None);
        }
        if let Some(body) = &self.body {
            return Ok(Some(body.clone()));
        }
        if let Some(data) = &self.data {
            let content_type = self.get_content_type()?;
            if let Some(ct) = content_type {
                let ct_l = ct.to_ascii_lowercase();
                let needle = b"application/json";
                if ct_l.windows(needle.len()).any(|w| w == needle) {
                    return json_encode(&Value::Array(data.clone()))
                        .map(Some)
                        .map_err(json_exception);
                }
            }
            return Ok(Some(http_build_query(data)));
        }
        Ok(None)
    }

    /// The private `getContentType(): ?string`.
    pub fn get_content_type(&self) -> Result<Option<Vec<u8>>, Thrown> {
        match self.headers.get_bytes(b"Content-Type") {
            Value::Array(values) => match values.get(&Key::Int(0)) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(s)) => Ok(Some(s.clone())),
                Some(other) => Err(Thrown {
                    class: "TypeError",
                    message: format!(
                        "{}::getContentType(): Return value must be of type ?string, {} returned",
                        Self::CLASS,
                        crate::requests::zend_type(other)
                    ),
                }),
            },
            _ => Ok(None),
        }
    }

    /// `withHeader( string $name, $value )`.
    pub fn with_header(&self, name: &Value, value: &Value, strict: bool) -> Result<Self, Thrown> {
        let f = format!("{}::withHeader", Self::CLASS);
        let name_b = string_param(strict, &f, 1, "name", name)?;
        let headers = self
            .headers
            .with_header(&Value::String(name_b), value, true)?;
        let mut new = self.clone();
        new.headers = headers;
        Ok(new)
    }

    pub fn with_data(&self, data: &Value) -> Self {
        let mut new = self.clone();
        match data {
            Value::String(text) => {
                new.body = Some(text.clone());
                new.data = None;
            }
            Value::Array(arr) => {
                new.data = Some(arr.clone());
                new.body = None;
            }
            _ => {
                new.data = None;
                new.body = None;
            }
        }
        new
    }

    pub fn get_data(&self) -> Value {
        self.data.clone().map_or(Value::Null, Value::Array)
    }

    pub fn get_options(&self) -> Value {
        self.options
            .as_ref()
            .map_or(Value::Null, RequestOptions::to_value)
    }

    pub fn with_options(&self, arg: &Value) -> Result<Self, Thrown> {
        let f = format!("{}::withOptions", Self::CLASS);
        let options = match object_arg(&f, 1, "options", RequestOptions::CLASS, true, arg)? {
            Some(_) => RequestOptions::from_value(arg),
            None => None,
        };
        let mut new = self.clone();
        new.options = options;
        Ok(new)
    }

    pub fn get_json_schema() -> PhpArray {
        let mut schema = schema(
            r#"{"type":"object","properties":{"method":{"type":"string","description":"The HTTP method."},"uri":{"type":"string","description":"The request URI."},"headers":{"type":"object","additionalProperties":{"type":"array","items":{"type":"string"}},"description":"The request headers."},"body":{"type":["string"],"description":"The request body."},"options":null},"required":["method","uri","headers"]}"#,
        );
        if let Some(Value::Array(props)) = schema.get(&key(b"properties")).cloned() {
            let mut props = props;
            props.insert(
                key(b"options"),
                Value::Array(RequestOptions::get_json_schema()),
            );
            schema.insert(key(b"properties"), Value::Array(props));
        }
        schema
    }

    pub fn to_array(&self) -> Result<PhpArray, Thrown> {
        let mut array = kv(&[
            ("method", Value::String(self.method.value.clone())),
            ("uri", Value::String(self.get_uri())),
            ("headers", self.headers.get_all()),
        ]);
        if let Some(body) = self.get_body()? {
            array.insert(key(b"body"), Value::String(body));
        }
        if let Some(options) = &self.options {
            let arr = options.to_array();
            if !arr.is_empty() {
                array.insert(key(b"options"), Value::Array(arr));
            }
        }
        Ok(array)
    }

    pub fn from_array_value(arg: &Value) -> Result<Self, Thrown> {
        let array = req_array(&format!("{}::fromArray", Self::CLASS), 1, "array", arg)?;
        Self::from_array(&array)
    }

    pub fn from_array(array: &PhpArray) -> Result<Self, Thrown> {
        validate_from_array_data(Self::CLASS, array, &["method", "uri", "headers"])?;
        let method = method_from_strict(get(array, "method").unwrap_or(&Value::Null))?;
        let uri = get(array, "uri").cloned().unwrap_or(Value::Null);
        let headers = get_set(array, "headers")
            .cloned()
            .unwrap_or_else(|| Value::Array(PhpArray::new()));
        let body = get_set(array, "body").cloned().unwrap_or(Value::Null);
        let options = match get_set(array, "options") {
            Some(o) => RequestOptions::from_array_value(o, true)?.to_value(),
            None => Value::Null,
        };
        Self::new(&[method.to_value(), uri, headers, body, options], true)
    }

    pub fn is_array_shape(arg: &Value) -> Result<bool, Thrown> {
        is_array_shape(Self::from_array(&shape_array(arg)?))
    }

    /// `fromPsrRequest( RequestInterface $psrRequest )`.
    pub fn from_psr_request(psr: &Message) -> Result<Self, Thrown> {
        let method = EnumInstance::from(
            enum_def(HTTP_METHOD_ENUM).expect("HttpMethodEnum"),
            &Value::String(psr.method.clone()),
        )?;
        let uri = psr
            .uri
            .as_ref()
            .map(|u| u.uri.to_string_value())
            .unwrap_or_default();
        let body = psr
            .stream
            .as_ref()
            .map(|st| st.content.clone())
            .unwrap_or_default();
        let body_or_data = if empty_string(&body) {
            Value::Null
        } else {
            Value::String(body)
        };
        Self::new(
            &[
                method.to_value(),
                Value::String(uri),
                Value::Array(psr.headers.clone()),
                body_or_data,
            ],
            true,
        )
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                ("method", self.method.to_value()),
                ("uri", Value::String(self.uri.clone())),
                ("headers", self.headers.to_value()),
                ("data", self.get_data()),
                ("body", self.body.clone().map_or(Value::Null, Value::String)),
                ("options", self.get_options()),
            ]),
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != Self::CLASS {
            return None;
        }
        Some(Self {
            method: EnumInstance::from_value(get(properties, "method")?)?,
            uri: match get(properties, "uri")? {
                Value::String(s) => s.clone(),
                _ => return None,
            },
            headers: HeadersCollection::from_value(get(properties, "headers")?)?,
            data: match get(properties, "data")? {
                Value::Array(a) => Some(a.clone()),
                _ => None,
            },
            body: match get(properties, "body")? {
                Value::String(s) => Some(s.clone()),
                _ => None,
            },
            options: RequestOptions::from_value(get(properties, "options")?),
        })
    }
}

// ============================================================================
// Response
// ============================================================================

/// `DTO\Response`.
#[derive(Clone, Debug)]
pub struct Response {
    pub status_code: i64,
    pub headers: HeadersCollection,
    pub body: Option<Vec<u8>>,
}

impl Response {
    pub const CLASS: &'static str = "WordPress\\AiClient\\Providers\\Http\\DTO\\Response";

    /// `__construct( int $statusCode, array $headers, ?string $body = null )`.
    pub fn new(args: &[Value], strict: bool) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let null = Value::Null;
        let status = if strict {
            strict_int(&f, 1, "statusCode", args.first().unwrap_or(&null))?
        } else {
            weak_int(&f, 1, "statusCode", args.first().unwrap_or(&null))?
        };
        let headers = array_param(&f, 2, "headers", args.get(1).unwrap_or(&null))?;
        let body = match args.get(2).unwrap_or(&null) {
            Value::Null => None,
            other => Some(string_param(strict, &f, 3, "body", other).map_err(|mut e| {
                e.message = e.message.replace("of type string,", "of type ?string,");
                e
            })?),
        };
        if !(100..600).contains(&status) {
            return Err(invalid_arg(format!(
                "Invalid HTTP status code: {}",
                php_sprintf_d(status)
            )));
        }
        Ok(Self {
            status_code: status,
            headers: HeadersCollection::from_array(&headers)?,
            body,
        })
    }

    pub fn get_status_code(&self) -> i64 {
        self.status_code
    }

    pub fn get_headers(&self) -> Value {
        self.headers.get_all()
    }

    pub fn get_header(&self, args: &[Value]) -> Result<Value, Thrown> {
        let name = weak_string(
            &format!("{}::getHeader", Self::CLASS),
            1,
            "name",
            args.first().unwrap_or(&Value::Null),
        )?;
        Ok(self.headers.get_bytes(&name))
    }

    pub fn get_header_as_string(&self, args: &[Value]) -> Result<Value, Thrown> {
        let name = weak_string(
            &format!("{}::getHeaderAsString", Self::CLASS),
            1,
            "name",
            args.first().unwrap_or(&Value::Null),
        )?;
        Ok(self.headers.get_as_string_bytes(&name))
    }

    pub fn get_body(&self) -> Value {
        self.body.clone().map_or(Value::Null, Value::String)
    }

    pub fn has_header(&self, args: &[Value]) -> Result<bool, Thrown> {
        let name = weak_string(
            &format!("{}::hasHeader", Self::CLASS),
            1,
            "name",
            args.first().unwrap_or(&Value::Null),
        )?;
        Ok(self.headers.has_bytes(&name))
    }

    pub fn is_successful(&self) -> bool {
        (200..300).contains(&self.status_code)
    }

    pub fn get_data(&self) -> Value {
        let Some(body) = &self.body else {
            return Value::Null;
        };
        if body.is_empty() {
            return Value::Null;
        }
        match wprs_php::json::json_decode_assoc(body, 512, false) {
            Ok(Value::Array(a)) => Value::Array(a),
            _ => Value::Null,
        }
    }

    pub fn get_json_schema() -> PhpArray {
        schema(
            r#"{"type":"object","properties":{"statusCode":{"type":"integer","minimum":100,"maximum":599,"description":"The HTTP status code."},"headers":{"type":"object","additionalProperties":{"type":"array","items":{"type":"string"}},"description":"The response headers."},"body":{"type":["string","null"],"description":"The response body."}},"required":["statusCode","headers"]}"#,
        )
    }

    pub fn to_array(&self) -> PhpArray {
        let mut data = kv(&[
            ("statusCode", Value::Int(self.status_code)),
            ("headers", self.headers.get_all()),
        ]);
        if let Some(body) = &self.body {
            data.insert(key(b"body"), Value::String(body.clone()));
        }
        data
    }

    pub fn from_array_value(arg: &Value) -> Result<Self, Thrown> {
        let array = req_array(&format!("{}::fromArray", Self::CLASS), 1, "array", arg)?;
        Self::from_array(&array)
    }

    pub fn from_array(array: &PhpArray) -> Result<Self, Thrown> {
        validate_from_array_data(Self::CLASS, array, &["statusCode", "headers"])?;
        Self::new(
            &[
                get(array, "statusCode").cloned().unwrap_or(Value::Null),
                get(array, "headers").cloned().unwrap_or(Value::Null),
                get_set(array, "body").cloned().unwrap_or(Value::Null),
            ],
            true,
        )
    }

    pub fn is_array_shape(arg: &Value) -> Result<bool, Thrown> {
        is_array_shape(Self::from_array(&shape_array(arg)?))
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                ("statusCode", Value::Int(self.status_code)),
                ("headers", self.headers.to_value()),
                ("body", self.get_body()),
            ]),
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != Self::CLASS {
            return None;
        }
        Some(Self {
            status_code: match get(properties, "statusCode")? {
                Value::Int(i) => *i,
                _ => return None,
            },
            headers: HeadersCollection::from_value(get(properties, "headers")?)?,
            body: match get(properties, "body")? {
                Value::String(s) => Some(s.clone()),
                _ => None,
            },
        })
    }
}

/// A `Response` parameter taken from a caller-supplied value.
fn response_param(f: &str, args: &[Value]) -> Result<Response, Thrown> {
    let v = args.first().unwrap_or(&Value::Null);
    object_arg(f, 1, "response", Response::CLASS, false, v)?;
    Response::from_value(v).ok_or_else(|| type_error(f, 1, "response", Response::CLASS, v))
}

// ============================================================================
// ApiKeyRequestAuthentication
// ============================================================================

/// `DTO\ApiKeyRequestAuthentication`.
#[derive(Clone, Debug)]
pub struct ApiKeyRequestAuthentication {
    pub api_key: Vec<u8>,
}

impl ApiKeyRequestAuthentication {
    pub const CLASS: &'static str =
        "WordPress\\AiClient\\Providers\\Http\\DTO\\ApiKeyRequestAuthentication";

    pub fn new(args: &[Value], strict: bool) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        Ok(Self {
            api_key: string_param(
                strict,
                &f,
                1,
                "apiKey",
                args.first().unwrap_or(&Value::Null),
            )?,
        })
    }

    pub fn authenticate_request(&self, arg: &Value) -> Result<Request, Thrown> {
        let f = format!("{}::authenticateRequest", Self::CLASS);
        object_arg(&f, 1, "request", Request::CLASS, false, arg)?;
        let request = Request::from_value(arg)
            .ok_or_else(|| type_error(&f, 1, "request", Request::CLASS, arg))?;
        let mut bearer = b"Bearer ".to_vec();
        bearer.extend_from_slice(&self.api_key);
        request.with_header(&s("Authorization"), &Value::String(bearer), true)
    }

    pub fn get_api_key(&self) -> Vec<u8> {
        self.api_key.clone()
    }

    pub fn to_array(&self) -> PhpArray {
        kv(&[("apiKey", Value::String(self.api_key.clone()))])
    }

    pub fn from_array_value(arg: &Value) -> Result<Self, Thrown> {
        let array = req_array(&format!("{}::fromArray", Self::CLASS), 1, "array", arg)?;
        Self::from_array(&array)
    }

    pub fn from_array(array: &PhpArray) -> Result<Self, Thrown> {
        validate_from_array_data(Self::CLASS, array, &["apiKey"])?;
        Self::new(
            &[get(array, "apiKey").cloned().unwrap_or(Value::Null)],
            true,
        )
    }

    pub fn is_array_shape(arg: &Value) -> Result<bool, Thrown> {
        is_array_shape(Self::from_array(&shape_array(arg)?))
    }

    pub fn get_json_schema() -> PhpArray {
        schema(
            r#"{"type":"object","properties":{"apiKey":{"type":"string","title":"API Key","description":"The API key used for authentication."}},"required":["apiKey"]}"#,
        )
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[("apiKey", Value::String(self.api_key.clone()))]),
        }
    }
}

// ============================================================================
// Exceptions and utilities
// ============================================================================

/// An exception object built by one of the HTTP exception factories.
#[derive(Clone, Debug)]
pub struct HttpException {
    pub class: &'static str,
    pub message: Vec<u8>,
    pub code: i64,
    pub request: Option<Request>,
    pub previous: Option<(String, Vec<u8>)>,
}

pub const CLIENT_EXCEPTION: &str =
    "WordPress\\AiClient\\Providers\\Http\\Exception\\ClientException";
pub const NETWORK_EXCEPTION: &str =
    "WordPress\\AiClient\\Providers\\Http\\Exception\\NetworkException";
pub const REDIRECT_EXCEPTION: &str =
    "WordPress\\AiClient\\Providers\\Http\\Exception\\RedirectException";
pub const RESPONSE_EXCEPTION: &str =
    "WordPress\\AiClient\\Providers\\Http\\Exception\\ResponseException";
pub const SERVER_EXCEPTION: &str =
    "WordPress\\AiClient\\Providers\\Http\\Exception\\ServerException";

impl HttpException {
    fn plain(class: &'static str, message: Vec<u8>, code: i64) -> Self {
        Self {
            class,
            message,
            code,
            request: None,
            previous: None,
        }
    }

    /// `getRequest()` on a ClientException or NetworkException.
    pub fn get_request(&self) -> Result<Request, Thrown> {
        self.request.clone().ok_or_else(|| Thrown {
            class: "RuntimeException",
            message: "Request object not available. This exception was directly instantiated. Use a factory method that provides request context.".to_owned(),
        })
    }

    pub fn to_thrown(&self) -> Thrown {
        Thrown {
            class: self.class,
            message: String::from_utf8_lossy(&self.message).into_owned(),
        }
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: self.class.to_owned(),
            properties: kv(&[
                ("message", Value::String(self.message.clone())),
                ("code", Value::Int(self.code)),
                (
                    "request",
                    self.request.as_ref().map_or(Value::Null, Request::to_value),
                ),
                (
                    "previous",
                    self.previous
                        .as_ref()
                        .map_or(Value::Null, |(c, m)| Value::Object {
                            class: c.clone(),
                            properties: kv(&[("message", Value::String(m.clone()))]),
                        }),
                ),
            ]),
        }
    }
}

fn status_message(
    texts: &[(i64, &str)],
    status: i64,
    fallback_prefix: &str,
    fallback: &str,
) -> String {
    match texts.iter().find(|(c, _)| *c == status) {
        Some((_, text)) => format!("{text} ({})", php_sprintf_d(status)),
        None => format!("{fallback_prefix} ({}){fallback}", php_sprintf_d(status)),
    }
}

/// `Util\ErrorMessageExtractor::extractFromResponseData( $data )`.
pub fn extract_from_response_data(data: &Value) -> Option<Vec<u8>> {
    let Value::Array(data) = data else {
        return None;
    };
    let idx = |arr: &PhpArray, k: &Key| arr.get(k).filter(|v| !matches!(v, Value::Null)).cloned();
    if let Some(Value::Array(first)) = idx(data, &Key::Int(0))
        && let Some(Value::Array(error)) = idx(&first, &key(b"error"))
        && let Some(Value::String(message)) = idx(&error, &key(b"message"))
    {
        return Some(message);
    }
    match idx(data, &key(b"error")) {
        Some(Value::Array(error)) => {
            if let Some(Value::String(message)) = idx(&error, &key(b"message")) {
                return Some(message);
            }
        }
        Some(Value::String(text)) => return Some(text),
        _ => {}
    }
    if let Some(Value::String(message)) = idx(data, &key(b"message")) {
        return Some(message);
    }
    None
}

pub fn extract_error_message_method(args: &[Value]) -> Value {
    extract_from_response_data(args.first().unwrap_or(&Value::Null))
        .map_or(Value::Null, Value::String)
}

fn with_extracted(mut message: String, response: &Response) -> Vec<u8> {
    let mut out = std::mem::take(&mut message).into_bytes();
    if let Some(extracted) = extract_from_response_data(&response.get_data()) {
        out.extend_from_slice(b" - ");
        out.extend(extracted);
    }
    out
}

pub fn client_exception_from_response(args: &[Value]) -> Result<HttpException, Thrown> {
    let response = response_param(
        &format!("{CLIENT_EXCEPTION}::fromClientErrorResponse"),
        args,
    )?;
    let code = response.status_code;
    let message = status_message(
        &[
            (400, "Bad Request"),
            (401, "Unauthorized"),
            (403, "Forbidden"),
            (404, "Not Found"),
            (422, "Unprocessable Entity"),
            (429, "Too Many Requests"),
        ],
        code,
        "Client error",
        ": Request was rejected due to client-side issue",
    );
    Ok(HttpException::plain(
        CLIENT_EXCEPTION,
        with_extracted(message, &response),
        code,
    ))
}

pub fn server_exception_from_response(args: &[Value]) -> Result<HttpException, Thrown> {
    let response = response_param(
        &format!("{SERVER_EXCEPTION}::fromServerErrorResponse"),
        args,
    )?;
    let code = response.status_code;
    let message = status_message(
        &[
            (500, "Internal Server Error"),
            (502, "Bad Gateway"),
            (503, "Service Unavailable"),
            (504, "Gateway Timeout"),
            (507, "Insufficient Storage"),
            (529, "Overloaded"),
        ],
        code,
        "Server error",
        ": Request was rejected due to server-side issue",
    );
    Ok(HttpException::plain(
        SERVER_EXCEPTION,
        with_extracted(message, &response),
        code,
    ))
}

pub fn redirect_exception_from_response(args: &[Value]) -> Result<HttpException, Thrown> {
    let response = response_param(&format!("{REDIRECT_EXCEPTION}::fromRedirectResponse"), args)?;
    let code = response.status_code;
    let message = status_message(
        &[
            (300, "Multiple Choices"),
            (301, "Moved Permanently"),
            (302, "Found"),
            (303, "See Other"),
            (304, "Not Modified"),
            (307, "Temporary Redirect"),
            (308, "Permanent Redirect"),
        ],
        code,
        "Redirect error",
        ": Request needs to be retried at a different location",
    );
    let mut out = message.into_bytes();
    if let Value::Array(values) = response.headers.get_bytes(b"Location")
        && !values.is_empty()
        && let Some(first) = values.get(&Key::Int(0))
    {
        out.extend_from_slice(b" - Location: ");
        out.extend(first.to_string_bytes());
    }
    Ok(HttpException::plain(REDIRECT_EXCEPTION, out, code))
}

pub fn response_exception_from_missing_data(args: &[Value]) -> Result<HttpException, Thrown> {
    let f = format!("{RESPONSE_EXCEPTION}::fromMissingData");
    let null = Value::Null;
    let api = weak_string(&f, 1, "apiName", args.first().unwrap_or(&null))?;
    let field = weak_string(&f, 2, "fieldName", args.get(1).unwrap_or(&null))?;
    let mut m = b"Unexpected ".to_vec();
    m.extend(api);
    m.extend_from_slice(b" API response: Missing the \"");
    m.extend(field);
    m.extend_from_slice(b"\" key.");
    Ok(HttpException::plain(RESPONSE_EXCEPTION, m, 0))
}

pub fn response_exception_from_invalid_data(args: &[Value]) -> Result<HttpException, Thrown> {
    let f = format!("{RESPONSE_EXCEPTION}::fromInvalidData");
    let null = Value::Null;
    let api = weak_string(&f, 1, "apiName", args.first().unwrap_or(&null))?;
    let field = weak_string(&f, 2, "fieldName", args.get(1).unwrap_or(&null))?;
    let msg = weak_string(&f, 3, "message", args.get(2).unwrap_or(&null))?;
    let mut m = b"Unexpected ".to_vec();
    m.extend(api);
    m.extend_from_slice(b" API response: Invalid \"");
    m.extend(field);
    m.extend_from_slice(b"\" key: ");
    m.extend(msg);
    Ok(HttpException::plain(RESPONSE_EXCEPTION, m, 0))
}

/// `NetworkException::fromPsr18NetworkException( RequestInterface $psrRequest, \Throwable $networkException )`.
pub fn network_exception_from_psr18(
    psr: &Message,
    previous_class: &str,
    previous_message: &[u8],
) -> Result<HttpException, Thrown> {
    let request = Request::from_psr_request(psr)?;
    let mut message = b"Network error occurred while sending request to ".to_vec();
    message.extend(request.get_uri());
    message.extend_from_slice(b": ");
    message.extend_from_slice(previous_message);
    Ok(HttpException {
        class: NETWORK_EXCEPTION,
        message,
        code: 0,
        request: Some(request),
        previous: Some((previous_class.to_owned(), previous_message.to_vec())),
    })
}

/// `Util\ResponseUtil::throwIfNotSuccessful( Response $response )`.
pub fn throw_if_not_successful(args: &[Value]) -> Result<(), Box<HttpException>> {
    let f = format!("{NS}Util\\ResponseUtil::throwIfNotSuccessful");
    let response = response_param(&f, args)
        .map_err(|t| Box::new(HttpException::plain(t.class, t.message.into_bytes(), 0)))?;
    if response.is_successful() {
        return Ok(());
    }
    let status = response.status_code;
    let one = std::slice::from_ref(args.first().unwrap_or(&Value::Null));
    if (300..400).contains(&status) {
        return Err(Box::new(
            redirect_exception_from_response(one).expect("response checked"),
        ));
    }
    if (400..500).contains(&status) {
        return Err(Box::new(
            client_exception_from_response(one).expect("response checked"),
        ));
    }
    if (500..600).contains(&status) {
        return Err(Box::new(
            server_exception_from_response(one).expect("response checked"),
        ));
    }
    Err(Box::new(HttpException::plain(
        "RuntimeException",
        format!("Response returned invalid status code: {status}").into_bytes(),
        0,
    )))
}
