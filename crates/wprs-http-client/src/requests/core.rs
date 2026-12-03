//! Core `WpOrg\Requests` orchestration:
//! - `Capability`, `Auth`, `Proxy`, `HookManager` interfaces/traits
//! - `Auth\Basic::curl_before_send` and `Proxy\Http::curl_before_send`
//! - `Autoload` (`register`, `load`)
//! - `Requests` (`add_transport`, `get_transport_class`, `get_transport`,
//!   `has_capabilities`, `get_certificate_path`, `set_certificate_path`,
//!   `get_default_options`, `set_defaults`, `request`, `get`, `head`, `delete`,
//!   `trace`, `post`, `put`, `options`, `patch`, `request_multiple`,
//!   `parse_multiple`, plus full redirect handling in `parse_response`)
//! - `Session` (`request`, `get`, `head`, `delete`, `post`, `put`, `patch`,
//!   `request_multiple`).

use std::collections::BTreeMap;

use super::cookie::Jar;
use super::dictionary::Dictionary;
use super::hooks::{Basic, Called, Hooks, Proxy as ProxyHttp};
use super::idna;
use super::iri::Iri;
use super::response::is_redirect;
use super::session::{Session, array_merge, decode_chunked, decompress};
use super::{Thrown, input_validator, invalid_argument, string_of, zend_type};
use wprs_php::{Key, PhpArray, Value};

pub const REQUESTS: &str = "WpOrg\\Requests\\Requests";
pub const SESSION: &str = "WpOrg\\Requests\\Session";
pub const EXCEPTION: &str = "WpOrg\\Requests\\Exception";

/// `WpOrg\Requests\Capability`.
pub struct Capability;

impl Capability {
    pub const SSL: &'static str = "ssl";
    pub const ALL: &'static [&'static str] = &[Self::SSL];
}

/// `WpOrg\Requests\Auth` interface.
pub trait Auth {
    fn register(&self, hooks: &mut Hooks) -> Result<(), Thrown>;
}

impl Auth for Basic {
    fn register(&self, hooks: &mut Hooks) -> Result<(), Thrown> {
        Basic::register(self, hooks)
    }
}

/// `WpOrg\Requests\Proxy` interface.
pub trait Proxy {
    fn register(&self, hooks: &mut Hooks) -> Result<(), Thrown>;
}

impl Proxy for ProxyHttp {
    fn register(&self, hooks: &mut Hooks) -> Result<(), Thrown> {
        ProxyHttp::register(self, hooks)
    }
}

/// `WpOrg\Requests\HookManager` interface.
pub trait HookManager {
    fn register(&mut self, hook: &Value, callback: &Value, priority: &Value) -> Result<(), Thrown>;
    fn dispatch(&mut self, hook: &Value, parameters: &Value) -> Result<(bool, Called), Thrown>;
}

impl HookManager for Hooks {
    fn register(&mut self, hook: &Value, callback: &Value, priority: &Value) -> Result<(), Thrown> {
        Hooks::register(self, hook, callback, priority)
    }

    fn dispatch(&mut self, hook: &Value, parameters: &Value) -> Result<(bool, Called), Thrown> {
        Hooks::dispatch(self, hook, parameters)
    }
}

/// cURL option constants used by `Auth\Basic` and `Proxy\Http`.
pub const CURLOPT_HTTPAUTH: i64 = 107;
pub const CURLOPT_USERPWD: i64 = 10005;
pub const CURLOPT_PROXYTYPE: i64 = 101;
pub const CURLOPT_PROXY: i64 = 10004;
pub const CURLOPT_PROXYAUTH: i64 = 111;
pub const CURLOPT_PROXYUSERPWD: i64 = 10006;
pub const CURLAUTH_BASIC: i64 = 1;
pub const CURLAUTH_ANY: i64 = -17;
pub const CURLPROXY_HTTP: i64 = 0;

/// Recorded options on a `CurlHandle` (for `curl_before_send`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CurlHandle {
    pub options: BTreeMap<i64, Value>,
}

impl CurlHandle {
    pub fn setopt(&mut self, option: i64, value: Value) {
        self.options.insert(option, value);
    }
}

fn curl_setopt_type_error(given: &Value) -> Thrown {
    Thrown {
        class: "TypeError",
        message: format!(
            "curl_setopt(): Argument #1 ($handle) must be of type CurlHandle, {} given",
            zend_type(given)
        ),
    }
}

/// `WpOrg\Requests\Auth\Basic::curl_before_send( &$handle )`.
pub fn basic_curl_before_send(
    basic: &Basic,
    handle: &Value,
    curl: Option<&mut CurlHandle>,
) -> Result<(), Thrown> {
    let Some(ch) = curl else {
        return Err(curl_setopt_type_error(handle));
    };
    ch.setopt(CURLOPT_HTTPAUTH, Value::Int(CURLAUTH_BASIC));
    ch.setopt(CURLOPT_USERPWD, basic.get_auth_string());
    Ok(())
}

/// `WpOrg\Requests\Proxy\Http::curl_before_send( &$handle )`.
pub fn proxy_curl_before_send(
    proxy: &ProxyHttp,
    handle: &Value,
    curl: Option<&mut CurlHandle>,
) -> Result<(), Thrown> {
    let Some(ch) = curl else {
        return Err(curl_setopt_type_error(handle));
    };
    ch.setopt(CURLOPT_PROXYTYPE, Value::Int(CURLPROXY_HTTP));
    ch.setopt(CURLOPT_PROXY, proxy.proxy.clone());
    if proxy.use_authentication.to_bool() {
        ch.setopt(CURLOPT_PROXYAUTH, Value::Int(CURLAUTH_ANY));
        ch.setopt(CURLOPT_PROXYUSERPWD, proxy.get_auth_string());
    }
    Ok(())
}

/// `WpOrg\Requests\Autoload`.
pub struct Autoload;

/// PSR-0 deprecated class aliases from `WpOrg\Requests\Autoload::$deprecated_classes`.
pub const DEPRECATED_CLASSES: &[(&str, &str)] = &[
    ("requests_auth", "\\WpOrg\\Requests\\Auth"),
    ("requests_hooker", "\\WpOrg\\Requests\\HookManager"),
    ("requests_proxy", "\\WpOrg\\Requests\\Proxy"),
    ("requests_transport", "\\WpOrg\\Requests\\Transport"),
    ("requests_cookie", "\\WpOrg\\Requests\\Cookie"),
    ("requests_exception", "\\WpOrg\\Requests\\Exception"),
    ("requests_hooks", "\\WpOrg\\Requests\\Hooks"),
    ("requests_idnaencoder", "\\WpOrg\\Requests\\IdnaEncoder"),
    ("requests_ipv6", "\\WpOrg\\Requests\\Ipv6"),
    ("requests_iri", "\\WpOrg\\Requests\\Iri"),
    ("requests_response", "\\WpOrg\\Requests\\Response"),
    ("requests_session", "\\WpOrg\\Requests\\Session"),
    ("requests_ssl", "\\WpOrg\\Requests\\Ssl"),
    ("requests_auth_basic", "\\WpOrg\\Requests\\Auth\\Basic"),
    ("requests_cookie_jar", "\\WpOrg\\Requests\\Cookie\\Jar"),
    ("requests_proxy_http", "\\WpOrg\\Requests\\Proxy\\Http"),
    (
        "requests_response_headers",
        "\\WpOrg\\Requests\\Response\\Headers",
    ),
    (
        "requests_transport_curl",
        "\\WpOrg\\Requests\\Transport\\Curl",
    ),
    (
        "requests_transport_fsockopen",
        "\\WpOrg\\Requests\\Transport\\Fsockopen",
    ),
    (
        "requests_utility_caseinsensitivedictionary",
        "\\WpOrg\\Requests\\Utility\\CaseInsensitiveDictionary",
    ),
    (
        "requests_utility_filterediterator",
        "\\WpOrg\\Requests\\Utility\\FilteredIterator",
    ),
    (
        "requests_exception_http",
        "\\WpOrg\\Requests\\Exception\\Http",
    ),
    (
        "requests_exception_transport",
        "\\WpOrg\\Requests\\Exception\\Transport",
    ),
    (
        "requests_exception_transport_curl",
        "\\WpOrg\\Requests\\Exception\\Transport\\Curl",
    ),
    (
        "requests_exception_http_304",
        "\\WpOrg\\Requests\\Exception\\Http\\Status304",
    ),
    (
        "requests_exception_http_305",
        "\\WpOrg\\Requests\\Exception\\Http\\Status305",
    ),
    (
        "requests_exception_http_306",
        "\\WpOrg\\Requests\\Exception\\Http\\Status306",
    ),
    (
        "requests_exception_http_400",
        "\\WpOrg\\Requests\\Exception\\Http\\Status400",
    ),
    (
        "requests_exception_http_401",
        "\\WpOrg\\Requests\\Exception\\Http\\Status401",
    ),
    (
        "requests_exception_http_402",
        "\\WpOrg\\Requests\\Exception\\Http\\Status402",
    ),
    (
        "requests_exception_http_403",
        "\\WpOrg\\Requests\\Exception\\Http\\Status403",
    ),
    (
        "requests_exception_http_404",
        "\\WpOrg\\Requests\\Exception\\Http\\Status404",
    ),
    (
        "requests_exception_http_405",
        "\\WpOrg\\Requests\\Exception\\Http\\Status405",
    ),
    (
        "requests_exception_http_406",
        "\\WpOrg\\Requests\\Exception\\Http\\Status406",
    ),
    (
        "requests_exception_http_407",
        "\\WpOrg\\Requests\\Exception\\Http\\Status407",
    ),
    (
        "requests_exception_http_408",
        "\\WpOrg\\Requests\\Exception\\Http\\Status408",
    ),
    (
        "requests_exception_http_409",
        "\\WpOrg\\Requests\\Exception\\Http\\Status409",
    ),
    (
        "requests_exception_http_410",
        "\\WpOrg\\Requests\\Exception\\Http\\Status410",
    ),
    (
        "requests_exception_http_411",
        "\\WpOrg\\Requests\\Exception\\Http\\Status411",
    ),
    (
        "requests_exception_http_412",
        "\\WpOrg\\Requests\\Exception\\Http\\Status412",
    ),
    (
        "requests_exception_http_413",
        "\\WpOrg\\Requests\\Exception\\Http\\Status413",
    ),
    (
        "requests_exception_http_414",
        "\\WpOrg\\Requests\\Exception\\Http\\Status414",
    ),
    (
        "requests_exception_http_415",
        "\\WpOrg\\Requests\\Exception\\Http\\Status415",
    ),
    (
        "requests_exception_http_416",
        "\\WpOrg\\Requests\\Exception\\Http\\Status416",
    ),
    (
        "requests_exception_http_417",
        "\\WpOrg\\Requests\\Exception\\Http\\Status417",
    ),
    (
        "requests_exception_http_418",
        "\\WpOrg\\Requests\\Exception\\Http\\Status418",
    ),
    (
        "requests_exception_http_428",
        "\\WpOrg\\Requests\\Exception\\Http\\Status428",
    ),
    (
        "requests_exception_http_429",
        "\\WpOrg\\Requests\\Exception\\Http\\Status429",
    ),
    (
        "requests_exception_http_431",
        "\\WpOrg\\Requests\\Exception\\Http\\Status431",
    ),
    (
        "requests_exception_http_500",
        "\\WpOrg\\Requests\\Exception\\Http\\Status500",
    ),
    (
        "requests_exception_http_501",
        "\\WpOrg\\Requests\\Exception\\Http\\Status501",
    ),
    (
        "requests_exception_http_502",
        "\\WpOrg\\Requests\\Exception\\Http\\Status502",
    ),
    (
        "requests_exception_http_503",
        "\\WpOrg\\Requests\\Exception\\Http\\Status503",
    ),
    (
        "requests_exception_http_504",
        "\\WpOrg\\Requests\\Exception\\Http\\Status504",
    ),
    (
        "requests_exception_http_505",
        "\\WpOrg\\Requests\\Exception\\Http\\Status505",
    ),
    (
        "requests_exception_http_511",
        "\\WpOrg\\Requests\\Exception\\Http\\Status511",
    ),
    (
        "requests_exception_http_unknown",
        "\\WpOrg\\Requests\\Exception\\Http\\StatusUnknown",
    ),
];

/// Relative file paths under `wp-includes/Requests/src/` that exist in WordPress 7.1.4.
const PSR4_FILES: &[&str] = &[
    "Auth.php",
    "Auth/Basic.php",
    "Autoload.php",
    "Capability.php",
    "Cookie.php",
    "Cookie/Jar.php",
    "Exception.php",
    "Exception/ArgumentCount.php",
    "Exception/Http.php",
    "Exception/Http/Status304.php",
    "Exception/Http/Status305.php",
    "Exception/Http/Status306.php",
    "Exception/Http/Status400.php",
    "Exception/Http/Status401.php",
    "Exception/Http/Status402.php",
    "Exception/Http/Status403.php",
    "Exception/Http/Status404.php",
    "Exception/Http/Status405.php",
    "Exception/Http/Status406.php",
    "Exception/Http/Status407.php",
    "Exception/Http/Status408.php",
    "Exception/Http/Status409.php",
    "Exception/Http/Status410.php",
    "Exception/Http/Status411.php",
    "Exception/Http/Status412.php",
    "Exception/Http/Status413.php",
    "Exception/Http/Status414.php",
    "Exception/Http/Status415.php",
    "Exception/Http/Status416.php",
    "Exception/Http/Status417.php",
    "Exception/Http/Status418.php",
    "Exception/Http/Status428.php",
    "Exception/Http/Status429.php",
    "Exception/Http/Status431.php",
    "Exception/Http/Status500.php",
    "Exception/Http/Status501.php",
    "Exception/Http/Status502.php",
    "Exception/Http/Status503.php",
    "Exception/Http/Status504.php",
    "Exception/Http/Status505.php",
    "Exception/Http/Status511.php",
    "Exception/Http/StatusUnknown.php",
    "Exception/InvalidArgument.php",
    "Exception/Transport.php",
    "Exception/Transport/Curl.php",
    "HookManager.php",
    "Hooks.php",
    "IdnaEncoder.php",
    "Ipv6.php",
    "Iri.php",
    "Port.php",
    "Proxy.php",
    "Proxy/Http.php",
    "Requests.php",
    "Response.php",
    "Response/Headers.php",
    "Session.php",
    "Ssl.php",
    "Transport.php",
    "Transport/Curl.php",
    "Transport/Fsockopen.php",
    "Utility/CaseInsensitiveDictionary.php",
    "Utility/FilteredIterator.php",
    "Utility/InputValidator.php",
];

impl Autoload {
    /// `Autoload::register()`. Returns `true` if newly registered, `false` if already registered.
    pub fn register(registered: &mut bool) -> bool {
        if !*registered {
            *registered = true;
            true
        } else {
            false
        }
    }

    /// `Autoload::load( $class_name )`.
    pub fn load(class_name: &str) -> bool {
        let psr4_pos = class_name.find("WpOrg\\Requests\\");
        let lower = class_name.to_ascii_lowercase();
        if !lower.starts_with("requests") && psr4_pos != Some(0) {
            return false;
        }

        if lower == "requests" {
            // `dirname(__DIR__) . '/library/Requests.php'` exists.
            return true;
        }
        if psr4_pos == Some(0) {
            let rel = format!("{}.php", class_name[15..].replace('\\', "/"));
            if PSR4_FILES.contains(&rel.as_str()) {
                return true;
            }
        }

        DEPRECATED_CLASSES.iter().any(|(k, _)| *k == lower)
    }
}

/// `WpOrg\Requests\Requests` HTTP method and default constants.
pub const METHOD_POST: &str = "POST";
pub const METHOD_PUT: &str = "PUT";
pub const METHOD_GET: &str = "GET";
pub const METHOD_HEAD: &str = "HEAD";
pub const METHOD_DELETE: &str = "DELETE";
pub const METHOD_OPTIONS: &str = "OPTIONS";
pub const METHOD_TRACE: &str = "TRACE";
pub const METHOD_PATCH: &str = "PATCH";
pub const BUFFER_SIZE: i64 = 1160;
pub const VERSION: &str = "2.0.17";

pub const CURL_CLASS: &str = "WpOrg\\Requests\\Transport\\Curl";
pub const FSOCKOPEN_CLASS: &str = "WpOrg\\Requests\\Transport\\Fsockopen";

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn str_val(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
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

fn trim(bytes: &[u8]) -> &[u8] {
    wprs_php::functions::trim_default(bytes)
}

/// One recorded call sent to a mock transport.
#[derive(Clone, Debug)]
pub struct RecordedRequest {
    pub url: Vec<u8>,
    pub headers: Value,
    pub data: Value,
    pub method: Vec<u8>,
    pub data_format: Vec<u8>,
}

/// A mock transport for offline differential testing of `Requests` and `Session`.
/// Each queued response is returned in order for `request()` calls, or keyed by
/// request ID for `request_multiple()`.
#[derive(Clone, Debug, Default)]
pub struct MockTransport {
    pub responses: Vec<Vec<u8>>,
    pub cursor: usize,
    pub recorded: Vec<RecordedRequest>,
}

impl MockTransport {
    pub fn new(responses: Vec<Vec<u8>>) -> Self {
        Self {
            responses,
            cursor: 0,
            recorded: Vec::new(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn request(
        &mut self,
        url: &[u8],
        headers: &Value,
        data: &Value,
        options: &PhpArray,
    ) -> Vec<u8> {
        let method = options
            .get(&key("type"))
            .map(Value::to_string_bytes)
            .unwrap_or_default();
        let data_format = options
            .get(&key("data_format"))
            .map(Value::to_string_bytes)
            .unwrap_or_default();
        self.recorded.push(RecordedRequest {
            url: url.to_vec(),
            headers: headers.clone(),
            data: data.clone(),
            method,
            data_format,
        });
        if self.cursor < self.responses.len() {
            let r = self.responses[self.cursor].clone();
            self.cursor += 1;
            r
        } else {
            self.responses.last().cloned().unwrap_or_default()
        }
    }
}

/// Transport capability registry entry for `Requests::get_transport_class`.
#[derive(Clone, Debug)]
pub struct TransportEntry {
    pub class_name: String,
    pub exists: bool,
    pub supported_capabilities: Option<Vec<String>>, // None => supports all; Some(list) => only listed
}

/// Mutable static state of `WpOrg\Requests\Requests`.
#[derive(Clone, Debug)]
pub struct RequestsState {
    pub transport_cache: BTreeMap<String, String>,
    pub transports: Vec<String>,
    pub registry: BTreeMap<String, TransportEntry>,
    pub certificate_path: Value,
}

impl Default for RequestsState {
    fn default() -> Self {
        let mut registry = BTreeMap::new();
        registry.insert(
            CURL_CLASS.to_owned(),
            TransportEntry {
                class_name: CURL_CLASS.to_owned(),
                exists: true,
                supported_capabilities: None,
            },
        );
        registry.insert(
            FSOCKOPEN_CLASS.to_owned(),
            TransportEntry {
                class_name: FSOCKOPEN_CLASS.to_owned(),
                exists: true,
                supported_capabilities: None,
            },
        );
        Self {
            transport_cache: BTreeMap::new(),
            transports: Vec::new(),
            registry,
            certificate_path: str_val("wp-includes/Requests/src/../certificates/cacert.pem"),
        }
    }
}

fn serialize_capabilities(capabilities: &BTreeMap<String, bool>) -> String {
    let mut s = format!("a:{}:{{", capabilities.len());
    for (k, v) in capabilities {
        s.push_str(&format!(
            "s:{}:\"{}\";b:{};",
            k.len(),
            k,
            if *v { 1 } else { 0 }
        ));
    }
    s.push('}');
    s
}

impl RequestsState {
    /// `Requests::add_transport( $transport )`.
    pub fn add_transport(&mut self, transport: &str) {
        if self.transports.is_empty() {
            self.transports = vec![CURL_CLASS.to_owned(), FSOCKOPEN_CLASS.to_owned()];
        }
        if !self.transports.iter().any(|t| t == transport) {
            self.transports.push(transport.to_owned());
        }
    }

    /// `Requests::get_transport_class( array $capabilities = [] )`.
    pub fn get_transport_class(&mut self, capabilities: &BTreeMap<String, bool>) -> String {
        let cap_string = serialize_capabilities(capabilities);
        if let Some(cached) = self.transport_cache.get(&cap_string) {
            return cached.clone();
        }
        self.transport_cache
            .insert(cap_string.clone(), String::new());
        if self.transports.is_empty() {
            self.transports = vec![CURL_CLASS.to_owned(), FSOCKOPEN_CLASS.to_owned()];
        }
        for class in &self.transports {
            let Some(entry) = self.registry.get(class) else {
                continue;
            };
            if !entry.exists {
                continue;
            }
            let ok = match &entry.supported_capabilities {
                None => true,
                Some(supported) => capabilities
                    .iter()
                    .all(|(cap, needed)| !*needed || supported.iter().any(|s| s == cap)),
            };
            if ok {
                self.transport_cache
                    .insert(cap_string.clone(), class.clone());
                break;
            }
        }
        self.transport_cache
            .get(&cap_string)
            .cloned()
            .unwrap_or_default()
    }

    /// `Requests::get_transport( array $capabilities = [] )`.
    pub fn get_transport(
        &mut self,
        capabilities: &BTreeMap<String, bool>,
    ) -> Result<String, Thrown> {
        let class = self.get_transport_class(capabilities);
        if class.is_empty() {
            return Err(Thrown {
                class: EXCEPTION,
                message: "No working transports found".to_owned(),
            });
        }
        Ok(class)
    }

    /// `Requests::has_capabilities( array $capabilities = [] )`.
    pub fn has_capabilities(&mut self, capabilities: &BTreeMap<String, bool>) -> bool {
        !self.get_transport_class(capabilities).is_empty()
    }

    /// `Requests::get_certificate_path()`.
    pub fn get_certificate_path(&self) -> Value {
        self.certificate_path.clone()
    }

    /// `Requests::set_certificate_path( $path )`.
    pub fn set_certificate_path(&mut self, path: &Value) -> Result<(), Thrown> {
        if !input_validator::is_string_or_stringable(path) && !matches!(path, Value::Bool(_)) {
            return Err(invalid_argument(
                REQUESTS,
                "set_certificate_path",
                1,
                "$path",
                "string|Stringable|bool",
                path,
            ));
        }
        self.certificate_path = path.clone();
        Ok(())
    }

    /// `Requests::get_default_options( $multirequest = false )`.
    pub fn get_default_options(&self, multirequest: bool) -> PhpArray {
        let mut defaults = PhpArray::new();
        defaults.insert(key("timeout"), Value::Int(10));
        defaults.insert(key("connect_timeout"), Value::Int(10));
        defaults.insert(
            key("useragent"),
            str_val(&format!("php-requests/{VERSION}")),
        );
        defaults.insert(key("protocol_version"), Value::Float(1.1));
        defaults.insert(key("redirected"), Value::Int(0));
        defaults.insert(key("redirects"), Value::Int(10));
        defaults.insert(key("follow_redirects"), Value::Bool(true));
        defaults.insert(key("blocking"), Value::Bool(true));
        defaults.insert(key("type"), str_val(METHOD_GET));
        defaults.insert(key("filename"), Value::Bool(false));
        defaults.insert(key("auth"), Value::Bool(false));
        defaults.insert(key("proxy"), Value::Bool(false));
        defaults.insert(key("cookies"), Value::Bool(false));
        defaults.insert(key("max_bytes"), Value::Bool(false));
        defaults.insert(key("idn"), Value::Bool(true));
        defaults.insert(key("hooks"), Value::Null);
        defaults.insert(key("transport"), Value::Null);
        defaults.insert(key("verify"), self.certificate_path.clone());
        defaults.insert(key("verifyname"), Value::Bool(true));
        if multirequest {
            defaults.insert(key("complete"), Value::Null);
        }
        defaults
    }

    /// `Requests::set_defaults( &$url, &$headers, &$data, &$type, &$options )`.
    pub fn set_defaults(
        url: &mut Value,
        _headers: &mut Value,
        _data: &mut Value,
        req_type: &mut Value,
        options: &mut PhpArray,
    ) -> Result<Hooks, Thrown> {
        let url_bytes = string_of(url);
        let is_http = wprs_php::pcre::preg_match(b"/^http(s)?:\\/\\//i", &url_bytes)
            .ok()
            .flatten()
            .is_some();
        if !is_http {
            return Err(Thrown {
                class: EXCEPTION,
                message: "Only HTTP(S) requests are handled.".to_owned(),
            });
        }

        let mut hooks = Hooks::default();
        if options.get(&key("hooks")).is_none_or(empty) {
            options.insert(
                key("hooks"),
                Value::Object {
                    class: "WpOrg\\Requests\\Hooks".to_owned(),
                    properties: PhpArray::new(),
                },
            );
        }

        if let Some(auth_val) = options.get(&key("auth")).cloned() {
            if matches!(auth_val, Value::Array(_)) {
                let basic = Basic::new(&auth_val)?;
                basic.register(&mut hooks)?;
                options.insert(
                    key("auth"),
                    Value::Object {
                        class: "WpOrg\\Requests\\Auth\\Basic".to_owned(),
                        properties: match basic.properties() {
                            Value::Array(p) => p,
                            _ => PhpArray::new(),
                        },
                    },
                );
            } else if auth_val != Value::Bool(false)
                && let Value::Object { class, properties } = &auth_val
                && class == "WpOrg\\Requests\\Auth\\Basic"
            {
                let basic = Basic {
                    user: properties.get(&key("user")).cloned().unwrap_or(Value::Null),
                    pass: properties.get(&key("pass")).cloned().unwrap_or(Value::Null),
                };
                basic.register(&mut hooks)?;
            }
        }

        if let Some(proxy_val) = options.get(&key("proxy")).cloned() {
            if matches!(proxy_val, Value::String(_) | Value::Array(_)) {
                let proxy = ProxyHttp::new(&proxy_val)?;
                proxy.register(&mut hooks)?;
                options.insert(
                    key("proxy"),
                    Value::Object {
                        class: "WpOrg\\Requests\\Proxy\\Http".to_owned(),
                        properties: match proxy.properties() {
                            Value::Array(p) => p,
                            _ => PhpArray::new(),
                        },
                    },
                );
            } else if proxy_val != Value::Bool(false)
                && let Value::Object { class, properties } = &proxy_val
                && class == "WpOrg\\Requests\\Proxy\\Http"
            {
                let proxy = ProxyHttp {
                    proxy: properties
                        .get(&key("proxy"))
                        .cloned()
                        .unwrap_or(Value::Null),
                    user: properties.get(&key("user")).cloned().unwrap_or(Value::Null),
                    pass: properties.get(&key("pass")).cloned().unwrap_or(Value::Null),
                    use_authentication: properties
                        .get(&key("use_authentication"))
                        .cloned()
                        .unwrap_or(Value::Null),
                };
                proxy.register(&mut hooks)?;
            }
        }

        let cookies_val = options
            .get(&key("cookies"))
            .cloned()
            .unwrap_or(Value::Bool(false));
        if matches!(cookies_val, Value::Array(_)) {
            let jar = Jar::new(&cookies_val)?;
            Jar::register(&mut hooks)?;
            options.insert(
                key("cookies"),
                Value::Object {
                    class: "WpOrg\\Requests\\Cookie\\Jar".to_owned(),
                    properties: match jar.dump() {
                        Value::Array(p) => p,
                        _ => PhpArray::new(),
                    },
                },
            );
        } else if empty(&cookies_val) {
            Jar::register(&mut hooks)?;
            options.insert(
                key("cookies"),
                Value::Object {
                    class: "WpOrg\\Requests\\Cookie\\Jar".to_owned(),
                    properties: PhpArray::new(),
                },
            );
        } else if cookies_val != Value::Bool(false) {
            Jar::register(&mut hooks)?;
        }

        let idn_enabled = options.get(&key("idn")).cloned() != Some(Value::Bool(false));
        if idn_enabled {
            let mut iri = Iri::new(&Value::String(url_bytes))?;
            let ihost = iri.magic_get(b"ihost");
            let encoded = idna::encode(&ihost)?;
            iri.set_host(Some(&encoded))?;
            if let Some(uri) = iri.get_uri() {
                *url = Value::String(uri);
            }
        }

        let upper_type: Vec<u8> = string_of(req_type)
            .into_iter()
            .map(|b| b.to_ascii_uppercase())
            .collect();
        *req_type = Value::String(upper_type.clone());

        if matches!(options.get(&key("data_format")), None | Some(Value::Null)) {
            let fmt = if matches!(upper_type.as_slice(), b"HEAD" | b"GET" | b"DELETE") {
                "query"
            } else {
                "body"
            };
            options.insert(key("data_format"), str_val(fmt));
        }

        Ok(hooks)
    }

    /// `Requests::request( $url, $headers, $data, $type, $options )` using a `MockTransport`.
    #[allow(clippy::too_many_arguments)]
    pub fn request(
        &self,
        url: &Value,
        headers: &Value,
        data: &Value,
        req_type: &Value,
        options: &Value,
        transport: &mut MockTransport,
    ) -> Result<PhpArray, Thrown> {
        if !input_validator::is_string_or_stringable(url) {
            return Err(invalid_argument(
                REQUESTS,
                "request",
                1,
                "$url",
                "string|Stringable",
                url,
            ));
        }
        if !matches!(req_type, Value::String(_)) {
            return Err(invalid_argument(
                REQUESTS, "request", 4, "$type", "string", req_type,
            ));
        }
        let Value::Array(opt_arr) = options else {
            return Err(invalid_argument(
                REQUESTS, "request", 5, "$options", "array", options,
            ));
        };

        let mut opts = opt_arr.clone();
        if opts.get(&key("type")).is_none_or(empty) {
            opts.insert(key("type"), req_type.clone());
        }
        let mut merged = array_merge(&self.get_default_options(false), &opts);
        let mut url_v = url.clone();
        let mut headers_v = headers.clone();
        let mut data_v = data.clone();
        let mut type_v = req_type.clone();
        Self::set_defaults(
            &mut url_v,
            &mut headers_v,
            &mut data_v,
            &mut type_v,
            &mut merged,
        )?;

        let url_bytes = string_of(&url_v);
        let raw = transport.request(&url_bytes, &headers_v, &data_v, &merged);
        self.parse_response_with_redirects(
            &raw,
            &url_v,
            &headers_v,
            &data_v,
            &merged,
            Some(transport),
        )
    }

    /// Full `Requests::parse_response` with redirect following.
    pub fn parse_response_with_redirects(
        &self,
        raw: &[u8],
        url: &Value,
        req_headers: &Value,
        req_data: &Value,
        options: &PhpArray,
        transport: Option<&mut MockTransport>,
    ) -> Result<PhpArray, Thrown> {
        let option = |name: &str| options.get(&key(name)).cloned().unwrap_or(Value::Null);
        let mut response = PhpArray::new();
        let mut put = |name: &str, value: Value| response.insert(key(name), value);
        let exception = |message: &str| Thrown {
            class: EXCEPTION,
            message: message.to_owned(),
        };
        if !option("blocking").to_bool() {
            put("body", Value::String(Vec::new()));
            put("raw", Value::String(Vec::new()));
            put("headers", Value::Array(PhpArray::new()));
            put("status_code", Value::Bool(false));
            put("protocol_version", Value::Bool(false));
            put("success", Value::Bool(false));
            put("redirects", Value::Int(0));
            put("url", Value::String(Vec::new()));
            put("history", Value::Array(PhpArray::new()));
            return Ok(response);
        }
        let mut body: Vec<u8> = Vec::new();
        let mut headers = raw.to_vec();
        if !option("filename").to_bool() {
            let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
                return Err(exception("Missing header/body separator"));
            };
            headers = raw[..pos].to_vec();
            let rest = &raw[pos + 4..];
            if !(rest.is_empty() || rest == b"0") {
                body = rest.to_vec();
            }
        }
        let normalised: Vec<u8> = {
            let mut text = Vec::with_capacity(headers.len());
            let mut i = 0;
            while i < headers.len() {
                if headers[i] == b'\r' && headers.get(i + 1) == Some(&b'\n') {
                    text.push(b'\n');
                    i += 2;
                } else {
                    text.push(headers[i]);
                    i += 1;
                }
            }
            text
        };
        let mut unfolded = Vec::with_capacity(normalised.len());
        let mut i = 0;
        while i < normalised.len() {
            if normalised[i] == b'\n' && matches!(normalised.get(i + 1), Some(b' ' | b'\t')) {
                unfolded.push(b' ');
                i += 2;
            } else {
                unfolded.push(normalised[i]);
                i += 1;
            }
        }
        let mut lines = unfolded.split(|b| *b == b'\n');
        let first = lines.next().unwrap_or_default();
        let Some(groups) = wprs_php::pcre::preg_match(b"#^HTTP/(1\\.\\d)[ \\t]+(\\d+)#i", first)
            .ok()
            .flatten()
        else {
            return Err(exception("Response could not be parsed"));
        };
        let span = |n: usize| {
            groups
                .get(n)
                .copied()
                .flatten()
                .map(|(s, e)| first[s..e].to_vec())
                .unwrap_or_default()
        };
        let version = String::from_utf8_lossy(&span(1))
            .parse::<f64>()
            .unwrap_or(0.0);
        let status = Value::String(span(2)).to_int();
        let mut table = Dictionary::new(true, &Value::Array(PhpArray::new()))?;
        for header in lines {
            let (k, v) = match header.iter().position(|b| *b == b':') {
                Some(at) => (header[..at].to_vec(), trim(&header[at + 1..]).to_vec()),
                None => (header.to_vec(), Vec::new()),
            };
            table.offset_set(&Value::String(k), &Value::String(v))?;
        }
        let has = |table: &Dictionary, name: &str| {
            table.offset_exists(&Value::String(name.as_bytes().to_vec()))
        };
        if has(&table, "transfer-encoding") {
            body = decode_chunked(&body);
            table.offset_unset(&Value::String(b"transfer-encoding".to_vec()));
        }
        if has(&table, "content-encoding") {
            body = decompress(&Value::String(body))?;
        }
        if has(&table, "connection") {
            table.offset_unset(&Value::String(b"connection".to_vec()));
        }

        put("body", Value::String(body));
        put("raw", Value::String(raw.to_vec()));
        put("headers", table.get_all());
        put("status_code", Value::Int(status));
        put("protocol_version", Value::Float(version));
        put("success", Value::Bool((200..300).contains(&status)));
        put("redirects", Value::Int(0));
        put("url", Value::String(string_of(url)));
        put("history", Value::Array(PhpArray::new()));

        let follow = option("follow_redirects") == Value::Bool(true);
        let redirected = option("redirected").to_int();
        let max_redirects = option("redirects").to_int();

        if is_redirect(&Value::Int(status)) && follow {
            if has(&table, "location") && redirected < max_redirects {
                if let Some(tr) = transport {
                    let mut next_opts = options.clone();
                    if status == 303 {
                        next_opts.insert(key("type"), str_val(METHOD_GET));
                    }
                    next_opts.insert(key("redirected"), Value::Int(redirected + 1));
                    let loc_val = table.offset_get(&str_val("location"))?;
                    let loc_bytes = string_of(&loc_val);
                    let next_url = if loc_bytes.starts_with(b"http://")
                        || loc_bytes.starts_with(b"https://")
                    {
                        Value::String(loc_bytes)
                    } else {
                        match Iri::absolutize(url, &Value::String(loc_bytes))? {
                            Some(iri) => iri
                                .get_uri()
                                .map_or(Value::String(Vec::new()), Value::String),
                            None => Value::String(Vec::new()),
                        }
                    };
                    let next_type = next_opts
                        .get(&key("type"))
                        .cloned()
                        .unwrap_or_else(|| str_val(METHOD_GET));
                    let mut next_resp = self.request(
                        &next_url,
                        req_headers,
                        req_data,
                        &next_type,
                        &Value::Array(next_opts),
                        tr,
                    )?;
                    let mut history = match next_resp.get(&key("history")) {
                        Some(Value::Array(h)) => h.clone(),
                        _ => PhpArray::new(),
                    };
                    let idx = history.iter().count() as i64;
                    history.insert(Key::Int(idx), Value::Array(response));
                    next_resp.insert(key("history"), Value::Array(history));
                    return Ok(next_resp);
                }
            } else if redirected >= max_redirects {
                return Err(exception("Too many redirects"));
            }
        }

        response.insert(key("redirects"), Value::Int(redirected));
        Ok(response)
    }

    /// `Requests::parse_multiple( &$response, $request )`.
    /// Returns `Ok(response_array)` or `Err(thrown_exception)` (in PHP assigns `$e` to `$response`).
    pub fn parse_multiple(
        &self,
        raw: &[u8],
        request: &PhpArray,
        transport: Option<&mut MockTransport>,
    ) -> Result<PhpArray, Thrown> {
        let url = request.get(&key("url")).cloned().unwrap_or(Value::Null);
        let headers = request
            .get(&key("headers"))
            .cloned()
            .unwrap_or_else(|| Value::Array(PhpArray::new()));
        let data = request
            .get(&key("data"))
            .cloned()
            .unwrap_or_else(|| Value::Array(PhpArray::new()));
        let options = match request.get(&key("options")) {
            Some(Value::Array(o)) => o.clone(),
            _ => self.get_default_options(true),
        };
        self.parse_response_with_redirects(raw, &url, &headers, &data, &options, transport)
    }

    /// `Requests::request_multiple( $requests, $options = [] )`.
    pub fn request_multiple(
        &self,
        requests: &Value,
        options: &Value,
        transport: &mut MockTransport,
    ) -> Result<PhpArray, Thrown> {
        if !input_validator::has_array_access(requests) || !input_validator::is_iterable(requests) {
            return Err(invalid_argument(
                REQUESTS,
                "request_multiple",
                1,
                "$requests",
                "array|ArrayAccess&Traversable",
                requests,
            ));
        }
        let Value::Array(opt_arr) = options else {
            return Err(invalid_argument(
                REQUESTS,
                "request_multiple",
                2,
                "$options",
                "array",
                options,
            ));
        };
        let global_opts = array_merge(&self.get_default_options(true), opt_arr);

        let Value::Array(req_list) = requests else {
            return Ok(PhpArray::new());
        };

        let mut prepared: Vec<(Key, PhpArray)> = Vec::new();
        for (id, req_val) in req_list.iter() {
            let mut req = match req_val {
                Value::Array(a) => a.clone(),
                _ => PhpArray::new(),
            };
            if matches!(req.get(&key("headers")), None | Some(Value::Null)) {
                req.insert(key("headers"), Value::Array(PhpArray::new()));
            }
            if matches!(req.get(&key("data")), None | Some(Value::Null)) {
                req.insert(key("data"), Value::Array(PhpArray::new()));
            }
            if matches!(req.get(&key("type")), None | Some(Value::Null)) {
                req.insert(key("type"), str_val(METHOD_GET));
            }
            let req_type_val = req
                .get(&key("type"))
                .cloned()
                .unwrap_or_else(|| str_val(METHOD_GET));
            let merged_opts = if let Some(Value::Array(per_opts)) = req.get(&key("options")) {
                let mut po = per_opts.clone();
                if po.get(&key("type")).is_none_or(empty) {
                    po.insert(key("type"), req_type_val.clone());
                }
                array_merge(&global_opts, &po)
            } else {
                let mut o = global_opts.clone();
                o.insert(key("type"), req_type_val.clone());
                o
            };

            let mut url_v = req.get(&key("url")).cloned().unwrap_or(Value::Null);
            let mut headers_v = req
                .get(&key("headers"))
                .cloned()
                .unwrap_or_else(|| Value::Array(PhpArray::new()));
            let mut data_v = req
                .get(&key("data"))
                .cloned()
                .unwrap_or_else(|| Value::Array(PhpArray::new()));
            let mut type_v = req_type_val;
            let mut opts_v = merged_opts;
            Self::set_defaults(
                &mut url_v,
                &mut headers_v,
                &mut data_v,
                &mut type_v,
                &mut opts_v,
            )?;
            req.insert(key("url"), url_v);
            req.insert(key("headers"), headers_v);
            req.insert(key("data"), data_v);
            req.insert(key("type"), type_v);
            req.insert(key("options"), Value::Array(opts_v));
            prepared.push((id.clone(), req));
        }

        let mut results = PhpArray::new();
        for (id, req) in prepared {
            let url_bytes = string_of(req.get(&key("url")).unwrap_or(&Value::Null));
            let headers_v = req
                .get(&key("headers"))
                .cloned()
                .unwrap_or_else(|| Value::Array(PhpArray::new()));
            let data_v = req
                .get(&key("data"))
                .cloned()
                .unwrap_or_else(|| Value::Array(PhpArray::new()));
            let opts_arr = match req.get(&key("options")) {
                Some(Value::Array(o)) => o.clone(),
                _ => global_opts.clone(),
            };
            let raw = transport.request(&url_bytes, &headers_v, &data_v, &opts_arr);
            match self.parse_multiple(&raw, &req, Some(transport)) {
                Ok(resp) => results.insert(id, Value::Array(resp)),
                Err(thrown) => {
                    let mut err = PhpArray::new();
                    err.insert(key("exception"), str_val(thrown.class));
                    err.insert(key("message"), str_val(&thrown.message));
                    results.insert(id, Value::Array(err));
                }
            }
        }
        Ok(results)
    }

    pub fn get(
        &self,
        url: &Value,
        headers: &Value,
        options: &Value,
        transport: &mut MockTransport,
    ) -> Result<PhpArray, Thrown> {
        self.request(
            url,
            headers,
            &Value::Null,
            &str_val(METHOD_GET),
            options,
            transport,
        )
    }

    pub fn head(
        &self,
        url: &Value,
        headers: &Value,
        options: &Value,
        transport: &mut MockTransport,
    ) -> Result<PhpArray, Thrown> {
        self.request(
            url,
            headers,
            &Value::Null,
            &str_val(METHOD_HEAD),
            options,
            transport,
        )
    }

    pub fn delete(
        &self,
        url: &Value,
        headers: &Value,
        options: &Value,
        transport: &mut MockTransport,
    ) -> Result<PhpArray, Thrown> {
        self.request(
            url,
            headers,
            &Value::Null,
            &str_val(METHOD_DELETE),
            options,
            transport,
        )
    }

    pub fn trace(
        &self,
        url: &Value,
        headers: &Value,
        options: &Value,
        transport: &mut MockTransport,
    ) -> Result<PhpArray, Thrown> {
        self.request(
            url,
            headers,
            &Value::Null,
            &str_val(METHOD_TRACE),
            options,
            transport,
        )
    }

    pub fn post(
        &self,
        url: &Value,
        headers: &Value,
        data: &Value,
        options: &Value,
        transport: &mut MockTransport,
    ) -> Result<PhpArray, Thrown> {
        self.request(
            url,
            headers,
            data,
            &str_val(METHOD_POST),
            options,
            transport,
        )
    }

    pub fn put(
        &self,
        url: &Value,
        headers: &Value,
        data: &Value,
        options: &Value,
        transport: &mut MockTransport,
    ) -> Result<PhpArray, Thrown> {
        self.request(url, headers, data, &str_val(METHOD_PUT), options, transport)
    }

    pub fn options(
        &self,
        url: &Value,
        headers: &Value,
        data: &Value,
        options: &Value,
        transport: &mut MockTransport,
    ) -> Result<PhpArray, Thrown> {
        self.request(
            url,
            headers,
            data,
            &str_val(METHOD_OPTIONS),
            options,
            transport,
        )
    }

    pub fn patch(
        &self,
        url: &Value,
        headers: &Value,
        data: &Value,
        options: &Value,
        transport: &mut MockTransport,
    ) -> Result<PhpArray, Thrown> {
        self.request(
            url,
            headers,
            data,
            &str_val(METHOD_PATCH),
            options,
            transport,
        )
    }
}

/// Request-dispatch methods on `WpOrg\Requests\Session`.
impl Session {
    #[allow(clippy::too_many_arguments)]
    pub fn request(
        &self,
        state: &RequestsState,
        url: &Value,
        headers: &Value,
        data: &Value,
        req_type: &Value,
        options: &Value,
        transport: &mut MockTransport,
    ) -> Result<PhpArray, Thrown> {
        let mut req = PhpArray::new();
        req.insert(key("url"), url.clone());
        req.insert(key("headers"), headers.clone());
        req.insert(key("data"), data.clone());
        req.insert(key("options"), options.clone());
        let merged = self.merge_request(&Value::Array(req), true)?;
        let Value::Array(m) = merged else {
            unreachable!()
        };
        let m_url = m.get(&key("url")).cloned().unwrap_or(Value::Null);
        let m_headers = m
            .get(&key("headers"))
            .cloned()
            .unwrap_or_else(|| Value::Array(PhpArray::new()));
        let m_data = m.get(&key("data")).cloned().unwrap_or(Value::Null);
        let m_options = m
            .get(&key("options"))
            .cloned()
            .unwrap_or_else(|| Value::Array(PhpArray::new()));
        state.request(&m_url, &m_headers, &m_data, req_type, &m_options, transport)
    }

    pub fn get_req(
        &self,
        state: &RequestsState,
        url: &Value,
        headers: &Value,
        options: &Value,
        transport: &mut MockTransport,
    ) -> Result<PhpArray, Thrown> {
        self.request(
            state,
            url,
            headers,
            &Value::Null,
            &str_val(METHOD_GET),
            options,
            transport,
        )
    }

    pub fn head(
        &self,
        state: &RequestsState,
        url: &Value,
        headers: &Value,
        options: &Value,
        transport: &mut MockTransport,
    ) -> Result<PhpArray, Thrown> {
        self.request(
            state,
            url,
            headers,
            &Value::Null,
            &str_val(METHOD_HEAD),
            options,
            transport,
        )
    }

    pub fn delete(
        &self,
        state: &RequestsState,
        url: &Value,
        headers: &Value,
        options: &Value,
        transport: &mut MockTransport,
    ) -> Result<PhpArray, Thrown> {
        self.request(
            state,
            url,
            headers,
            &Value::Null,
            &str_val(METHOD_DELETE),
            options,
            transport,
        )
    }

    pub fn post(
        &self,
        state: &RequestsState,
        url: &Value,
        headers: &Value,
        data: &Value,
        options: &Value,
        transport: &mut MockTransport,
    ) -> Result<PhpArray, Thrown> {
        self.request(
            state,
            url,
            headers,
            data,
            &str_val(METHOD_POST),
            options,
            transport,
        )
    }

    pub fn put(
        &self,
        state: &RequestsState,
        url: &Value,
        headers: &Value,
        data: &Value,
        options: &Value,
        transport: &mut MockTransport,
    ) -> Result<PhpArray, Thrown> {
        self.request(
            state,
            url,
            headers,
            data,
            &str_val(METHOD_PUT),
            options,
            transport,
        )
    }

    pub fn patch(
        &self,
        state: &RequestsState,
        url: &Value,
        headers: &Value,
        data: &Value,
        options: &Value,
        transport: &mut MockTransport,
    ) -> Result<PhpArray, Thrown> {
        self.request(
            state,
            url,
            headers,
            data,
            &str_val(METHOD_PATCH),
            options,
            transport,
        )
    }

    pub fn request_multiple(
        &self,
        state: &RequestsState,
        requests: &Value,
        options: &Value,
        transport: &mut MockTransport,
    ) -> Result<PhpArray, Thrown> {
        if !input_validator::has_array_access(requests) || !input_validator::is_iterable(requests) {
            return Err(invalid_argument(
                SESSION,
                "request_multiple",
                1,
                "$requests",
                "array|ArrayAccess&Traversable",
                requests,
            ));
        }
        let Value::Array(opt_arr) = options else {
            return Err(invalid_argument(
                SESSION,
                "request_multiple",
                2,
                "$options",
                "array",
                options,
            ));
        };
        let mut merged_reqs = PhpArray::new();
        if let Value::Array(req_arr) = requests {
            for (k, req) in req_arr.iter() {
                merged_reqs.insert(k.clone(), self.merge_request(req, false)?);
            }
        }
        let mut merged_opts = array_merge(&self.options, opt_arr);
        merged_opts.remove(&key("type"));
        state.request_multiple(
            &Value::Array(merged_reqs),
            &Value::Array(merged_opts),
            transport,
        )
    }
}
