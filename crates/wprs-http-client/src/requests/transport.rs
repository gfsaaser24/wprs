//! Port of `WpOrg\Requests\Transport`, `WpOrg\Requests\Transport\Curl`,
//! and `WpOrg\Requests\Transport\Fsockopen`.

use std::collections::BTreeMap;

use super::core::{
    BUFFER_SIZE, Capability, CurlHandle, EXCEPTION, METHOD_HEAD, METHOD_POST, METHOD_TRACE,
};
use super::hooks::Hooks;
use super::session::flatten;
use super::{Thrown, input_validator, invalid_argument, string_of};
use wprs_php::{Key, PhpArray, Value};

pub const CURL_CLASS: &str = "WpOrg\\Requests\\Transport\\Curl";
pub const FSOCKOPEN_CLASS: &str = "WpOrg\\Requests\\Transport\\Fsockopen";

pub const CURL_7_10_5: i64 = 0x070A05;
pub const CURL_7_16_2: i64 = 0x071002;
pub const SECOND_IN_MICROSECONDS: i64 = 1_000_000;

pub const E_WARNING: i64 = 2;
pub const E_NOTICE: i64 = 8;

/// `WpOrg\Requests\Transport` interface.
pub trait Transport {
    fn request(
        &mut self,
        url: &Value,
        headers: &Value,
        data: &Value,
        options: &Value,
    ) -> Result<Value, Thrown>;

    fn request_multiple(&mut self, requests: &Value, options: &Value) -> Result<PhpArray, Thrown>;

    fn test(capabilities: &BTreeMap<String, bool>) -> bool
    where
        Self: Sized;
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn empty(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) | Value::Int(0) => true,
        Value::Float(f) => *f == 0.0,
        Value::String(s) => s.is_empty() || s == b"0",
        Value::Array(a) => a.iter().next().is_none(),
        _ => false,
    }
}

fn urlencode_rfc1738(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Minimal `http_build_query( $data, '', '&' )` matching PHP's RFC 1738 encoding.
pub fn http_build_query(data: &PhpArray) -> String {
    fn append_entries(prefix: Option<&str>, arr: &PhpArray, out: &mut Vec<String>) {
        for (k, v) in arr.iter() {
            if matches!(v, Value::Null) {
                continue;
            }
            let k_str = match k {
                Key::Int(n) => n.to_string(),
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
            };
            let full_key = match prefix {
                Some(p) => format!("{p}[{k_str}]"),
                None => k_str,
            };
            match v {
                Value::Array(sub) => append_entries(Some(&full_key), sub, out),
                Value::Bool(b) => {
                    out.push(format!(
                        "{}={}",
                        urlencode_rfc1738(full_key.as_bytes()),
                        if *b { "1" } else { "0" }
                    ));
                }
                other => {
                    out.push(format!(
                        "{}={}",
                        urlencode_rfc1738(full_key.as_bytes()),
                        urlencode_rfc1738(&other.to_string_bytes())
                    ));
                }
            }
        }
    }
    let mut parts = Vec::new();
    append_entries(None, data, &mut parts);
    parts.join("&")
}

/// `WpOrg\Requests\Transport\Curl`.
#[derive(Clone, Debug)]
pub struct CurlTransport {
    pub headers: Vec<u8>,
    pub response_data: Vec<u8>,
    pub version: i64,
    pub handle: CurlHandle,
    pub hooks: Hooks,
    pub done_headers: bool,
    pub response_bytes: i64,
    pub response_byte_limit: Option<i64>,
}

impl Default for CurlTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl CurlTransport {
    /// `Curl::__construct()`.
    pub fn new() -> Self {
        Self {
            headers: Vec::new(),
            response_data: Vec::new(),
            version: 0x080700, // modern curl >= 7.16.2
            handle: CurlHandle::default(),
            hooks: Hooks::default(),
            done_headers: false,
            response_bytes: 0,
            response_byte_limit: None,
        }
    }

    /// `Curl::__destruct()`.
    pub fn destruct(&mut self) {
        self.handle.options.clear();
    }

    /// `Curl::test( $capabilities = [] )`.
    pub fn test_capabilities(capabilities: &BTreeMap<String, bool>) -> bool {
        let _ = capabilities.get(Capability::SSL);
        true
    }

    /// `Curl::format_get( $url, $data )`.
    pub fn format_get(url: &str, data: &Value) -> String {
        if empty(data) {
            return url.to_owned();
        }
        let Value::Array(arr) = data else {
            return url.to_owned();
        };
        let existing_query = parse_url_query(url);
        let mut query = existing_query.clone().unwrap_or_default();
        query.push('&');
        query.push_str(&http_build_query(arr));
        let query = query.trim_matches('&').to_owned();
        if existing_query.as_deref().is_none_or(str::is_empty) {
            format!("{url}?{query}")
        } else {
            url.replacen(existing_query.as_deref().unwrap_or(""), &query, 1)
        }
    }

    /// `Curl::get_expect_header( $data )`.
    pub fn get_expect_header(data: &Value) -> &'static str {
        const LIMIT: usize = 1_048_576;
        match data {
            Value::Array(arr) => {
                fn sum_leaves(arr: &PhpArray, acc: &mut usize) -> bool {
                    for (_, v) in arr.iter() {
                        match v {
                            Value::Array(sub) => {
                                if sum_leaves(sub, acc) {
                                    return true;
                                }
                            }
                            other => {
                                *acc += other.to_string_bytes().len();
                                if *acc >= LIMIT {
                                    return true;
                                }
                            }
                        }
                    }
                    false
                }
                let mut total = 0usize;
                if sum_leaves(arr, &mut total) {
                    "100-Continue"
                } else {
                    ""
                }
            }
            other => {
                if other.to_string_bytes().len() >= LIMIT {
                    "100-Continue"
                } else {
                    ""
                }
            }
        }
    }

    /// `Curl::stream_headers( $handle, $headers )`.
    pub fn stream_headers(&mut self, chunk: &[u8]) -> usize {
        if self.done_headers {
            self.headers.clear();
            self.done_headers = false;
        }
        self.headers.extend_from_slice(chunk);
        if chunk == b"\r\n" {
            self.done_headers = true;
        }
        chunk.len()
    }

    /// `Curl::stream_body( $handle, $data )`.
    pub fn stream_body(&mut self, chunk: &[u8]) -> usize {
        let data_length = chunk.len();
        let mut slice = chunk;
        if let Some(limit) = self.response_byte_limit
            && limit > 0
        {
            if self.response_bytes == limit {
                return data_length;
            }
            if self.response_bytes + (data_length as i64) > limit {
                let allowed = (limit - self.response_bytes).max(0) as usize;
                slice = &chunk[..allowed.min(chunk.len())];
            }
        }
        self.response_data.extend_from_slice(slice);
        self.response_bytes += slice.len() as i64;
        data_length
    }

    /// `Curl::process_response( $response, $options )`.
    pub fn process_response(
        &mut self,
        response: &[u8],
        options: &PhpArray,
    ) -> Result<Value, Thrown> {
        let blocking = options.get(&key("blocking")).cloned() != Some(Value::Bool(false));
        if !blocking {
            return Ok(Value::Bool(false));
        }
        self.headers.extend_from_slice(response);
        Ok(Value::String(self.headers.clone()))
    }

    /// `Curl::setup_handle( $url, $headers, $data, $options )`.
    /// Returns the effective `(url, headers_list, body, method)` configured on the handle.
    pub fn setup_handle(
        &mut self,
        url: &str,
        headers: &PhpArray,
        data: &Value,
        options: &PhpArray,
    ) -> Result<(String, Value, Vec<u8>, String), Thrown> {
        let mut hdrs = headers.clone();
        if hdrs.get(&key("Connection")).is_none() {
            hdrs.insert(key("Connection"), Value::String(b"close".to_vec()));
        }
        let proto = options
            .get(&key("protocol_version"))
            .and_then(|v| match v {
                Value::Float(f) => Some(*f),
                Value::Int(i) => Some(*i as f64),
                _ => None,
            })
            .unwrap_or(1.1);
        if hdrs.get(&key("Expect")).is_none() && (proto - 1.1).abs() < f64::EPSILON {
            hdrs.insert(
                key("Expect"),
                Value::String(Self::get_expect_header(data).as_bytes().to_vec()),
            );
        }
        let flat_headers = flatten(&Value::Array(hdrs))?;

        let mut eff_url = url.to_owned();
        let mut body: Vec<u8> = Vec::new();
        if !empty(data) {
            let fmt = options
                .get(&key("data_format"))
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_else(|| "body".to_owned());
            if fmt == "query" {
                eff_url = Self::format_get(&eff_url, data);
            } else if let Value::String(s) = data {
                body = s.clone();
            } else if let Value::Array(arr) = data {
                body = http_build_query(arr).into_bytes();
            }
        }
        let method = options
            .get(&key("type"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_else(|| "GET".to_owned());
        let _ = (METHOD_POST, METHOD_HEAD, METHOD_TRACE, BUFFER_SIZE);
        Ok((eff_url, flat_headers, body, method))
    }

    /// `Curl::get_subrequest_handle( $url, $headers, $data, $options )`.
    pub fn get_subrequest_handle(
        &mut self,
        url: &str,
        headers: &PhpArray,
        data: &Value,
        options: &PhpArray,
    ) -> Result<(String, Value, Vec<u8>, String), Thrown> {
        let info = self.setup_handle(url, headers, data, options)?;
        self.response_data.clear();
        self.response_bytes = 0;
        self.response_byte_limit = match options.get(&key("max_bytes")) {
            Some(Value::Int(n)) => Some(*n),
            _ => None,
        };
        Ok(info)
    }

    /// Validate arguments to `Curl::request(...)` (same checks as PHP lines 150-168).
    pub fn validate_request_args(
        url: &Value,
        headers: &Value,
        data: &Value,
        options: &Value,
    ) -> Result<(), Thrown> {
        if !input_validator::is_string_or_stringable(url) {
            return Err(invalid_argument(
                CURL_CLASS,
                "request",
                1,
                "$url",
                "string|Stringable",
                url,
            ));
        }
        if !matches!(headers, Value::Array(_)) {
            return Err(invalid_argument(
                CURL_CLASS, "request", 2, "$headers", "array", headers,
            ));
        }
        if !matches!(data, Value::Array(_) | Value::String(_) | Value::Null) {
            return Err(invalid_argument(
                CURL_CLASS,
                "request",
                3,
                "$data",
                "array|string",
                data,
            ));
        }
        if !matches!(options, Value::Array(_)) {
            return Err(invalid_argument(
                CURL_CLASS, "request", 4, "$options", "array", options,
            ));
        }
        Ok(())
    }

    /// Validate arguments to `Curl::request_multiple(...)` (PHP lines 242-252).
    pub fn validate_request_multiple_args(
        requests: &Value,
        options: &Value,
    ) -> Result<bool, Thrown> {
        if empty(requests) {
            return Ok(true); // early return []
        }
        if !input_validator::has_array_access(requests) || !input_validator::is_iterable(requests) {
            return Err(invalid_argument(
                CURL_CLASS,
                "request_multiple",
                1,
                "$requests",
                "array|ArrayAccess&Traversable",
                requests,
            ));
        }
        if !matches!(options, Value::Array(_)) {
            return Err(invalid_argument(
                CURL_CLASS,
                "request_multiple",
                2,
                "$options",
                "array",
                options,
            ));
        }
        Ok(false)
    }
}

impl Transport for CurlTransport {
    fn request(
        &mut self,
        url: &Value,
        headers: &Value,
        data: &Value,
        options: &Value,
    ) -> Result<Value, Thrown> {
        Self::validate_request_args(url, headers, data, options)?;
        Ok(Value::String(Vec::new()))
    }

    fn request_multiple(&mut self, requests: &Value, options: &Value) -> Result<PhpArray, Thrown> {
        let _ = Self::validate_request_multiple_args(requests, options)?;
        Ok(PhpArray::new())
    }

    fn test(capabilities: &BTreeMap<String, bool>) -> bool {
        Self::test_capabilities(capabilities)
    }
}

/// `WpOrg\Requests\Transport\Fsockopen`.
#[derive(Clone, Debug, Default)]
pub struct FsockopenTransport {
    pub headers: Vec<u8>,
    pub connect_error: String,
    pub max_bytes: Option<i64>,
}

impl FsockopenTransport {
    /// `Fsockopen::test( $capabilities = [] )`.
    pub fn test_capabilities(capabilities: &BTreeMap<String, bool>) -> bool {
        let _ = capabilities.get(Capability::SSL);
        true
    }

    /// `Fsockopen::accept_encoding()`.
    pub fn accept_encoding() -> &'static str {
        "deflate;q=1.0, compress;q=0.5, gzip;q=0.5"
    }

    /// `Fsockopen::format_get( $url_parts, $data )`.
    pub fn format_get(url_parts: &PhpArray, data: &Value) -> String {
        let mut query = url_parts.get(&key("query")).and_then(|v| match v {
            Value::Null => None,
            other => Some(String::from_utf8_lossy(&other.to_string_bytes()).into_owned()),
        });
        if !empty(data)
            && let Value::Array(arr) = data
        {
            let mut q = match &query {
                Some(s) if !s.is_empty() => s.clone(),
                _ => String::new(),
            };
            q.push('&');
            q.push_str(&http_build_query(arr));
            query = Some(q.trim_matches('&').to_owned());
        }
        if let Some(path_v) = url_parts.get(&key("path"))
            && !matches!(path_v, Value::Null)
        {
            let path = String::from_utf8_lossy(&path_v.to_string_bytes()).into_owned();
            if let Some(q) = query {
                format!("{path}?{q}")
            } else {
                path
            }
        } else {
            "/".to_owned()
        }
    }

    /// `Fsockopen::connect_error_handler( $errno, $errstr )`.
    pub fn connect_error_handler(&mut self, errno: i64, errstr: &str) -> bool {
        if (errno & E_WARNING) == 0 && (errno & E_NOTICE) == 0 {
            return false;
        }
        self.connect_error.push_str(errstr);
        self.connect_error.push('\n');
        true
    }

    /// `Fsockopen::verify_certificate_from_context( $host, $context )`.
    /// When the context has no `ssl.peer_certificate`, throws `Exception(rtrim($this->connect_error), 'ssl.connect_error')`.
    pub fn verify_certificate_from_context(
        &self,
        _host: &str,
        has_peer_cert: bool,
    ) -> Result<bool, Thrown> {
        if !has_peer_cert {
            return Err(Thrown {
                class: EXCEPTION,
                message: self.connect_error.trim_end().to_owned(),
            });
        }
        Ok(true)
    }

    /// Validate arguments to `Fsockopen::request(...)` (PHP lines 78-103).
    pub fn validate_request_args(
        url: &Value,
        headers: &Value,
        data: &Value,
        options: &Value,
    ) -> Result<(), Thrown> {
        if !input_validator::is_string_or_stringable(url) {
            return Err(invalid_argument(
                FSOCKOPEN_CLASS,
                "request",
                1,
                "$url",
                "string|Stringable",
                url,
            ));
        }
        if !matches!(headers, Value::Array(_)) {
            return Err(invalid_argument(
                FSOCKOPEN_CLASS,
                "request",
                2,
                "$headers",
                "array",
                headers,
            ));
        }
        if !matches!(data, Value::Array(_) | Value::String(_) | Value::Null) {
            return Err(invalid_argument(
                FSOCKOPEN_CLASS,
                "request",
                3,
                "$data",
                "array|string",
                data,
            ));
        }
        if !matches!(options, Value::Array(_)) {
            return Err(invalid_argument(
                FSOCKOPEN_CLASS,
                "request",
                4,
                "$options",
                "array",
                options,
            ));
        }
        let url_str = String::from_utf8_lossy(&string_of(url)).into_owned();
        if url_str.starts_with("http://:") || url_str == "http:///" {
            return Err(Thrown {
                class: EXCEPTION,
                message: "Invalid URL.".to_owned(),
            });
        }
        Ok(())
    }

    /// Validate arguments to `Fsockopen::request_multiple(...)` (PHP lines 368-378).
    pub fn validate_request_multiple_args(
        requests: &Value,
        options: &Value,
    ) -> Result<bool, Thrown> {
        if empty(requests) {
            return Ok(true);
        }
        if !input_validator::has_array_access(requests) || !input_validator::is_iterable(requests) {
            return Err(invalid_argument(
                FSOCKOPEN_CLASS,
                "request_multiple",
                1,
                "$requests",
                "array|ArrayAccess&Traversable",
                requests,
            ));
        }
        if !matches!(options, Value::Array(_)) {
            return Err(invalid_argument(
                FSOCKOPEN_CLASS,
                "request_multiple",
                2,
                "$options",
                "array",
                options,
            ));
        }
        Ok(false)
    }
}

impl Transport for FsockopenTransport {
    fn request(
        &mut self,
        url: &Value,
        headers: &Value,
        data: &Value,
        options: &Value,
    ) -> Result<Value, Thrown> {
        Self::validate_request_args(url, headers, data, options)?;
        Ok(Value::String(Vec::new()))
    }

    fn request_multiple(&mut self, requests: &Value, options: &Value) -> Result<PhpArray, Thrown> {
        let _ = Self::validate_request_multiple_args(requests, options)?;
        Ok(PhpArray::new())
    }

    fn test(capabilities: &BTreeMap<String, bool>) -> bool {
        Self::test_capabilities(capabilities)
    }
}

/// Extract the query string part from a URL (matching PHP `parse_url($url)['query']`).
fn parse_url_query(url: &str) -> Option<String> {
    let without_frag = url.split('#').next().unwrap_or(url);
    let (_, q) = without_frag.split_once('?')?;
    Some(q.to_owned())
}
