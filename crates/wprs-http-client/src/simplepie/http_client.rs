//! Port of `SimplePie\HTTP\FileClient` and `SimplePie\HTTP\Psr18Client`
//! (`wp-includes/SimplePie/src/HTTP/FileClient.php`, `Psr18Client.php`).
use crate::ai_client::{key, req_array, type_error, weak_string};
use crate::requests::Thrown;
use crate::simplepie::file::File;
use crate::simplepie::http::client_exception::ClientException;
use crate::simplepie::http_response::{Psr7Response, RawTextResponse};
use crate::simplepie::registry::Registry;
use std::fs;
use std::path::Path;
use wprs_php::{Key, PhpArray, Value};

pub const FILE_CLIENT_CLASS: &str = "SimplePie\\HTTP\\FileClient";
pub const PSR18_CLIENT_CLASS: &str = "SimplePie\\HTTP\\Psr18Client";
pub const CLIENT_EXCEPTION_CLASS: &str = ClientException::CLASS;
pub const DUMMY_HTTP_CLIENT_CLASS: &str = "WprsDummyPsr18HttpClient";
pub const DUMMY_REQ_FACTORY_CLASS: &str = "WprsDummyPsr17ReqFactory";
pub const DUMMY_URI_FACTORY_CLASS: &str = "WprsDummyPsr17UriFactory";

const PSR18_CLIENT_IFACE: &str = "Psr\\Http\\Client\\ClientInterface";
const PSR17_REQ_IFACE: &str = "Psr\\Http\\Message\\RequestFactoryInterface";
const PSR17_URI_IFACE: &str = "Psr\\Http\\Message\\UriFactoryInterface";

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

// ============================================================================
// SimplePie\HTTP\FileClient
// ============================================================================

#[derive(Clone, Debug)]
pub struct FileClient {
    pub registry: Registry,
    pub options: PhpArray,
}

impl FileClient {
    pub const CLASS: &'static str = FILE_CLIENT_CLASS;

    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let f = format!("{FILE_CLIENT_CLASS}::__construct");
        let a0 = args.first().unwrap_or(&Value::Null);
        let registry = Registry::from_value(a0)
            .ok_or_else(|| type_error(&f, 1, "registry", "SimplePie\\Registry", a0))?;
        let options = match args.get(1) {
            None => PhpArray::new(),
            Some(v) => req_array(&f, 2, "options", v)?,
        };
        Ok(Self { registry, options })
    }

    pub fn request(&self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{FILE_CLIENT_CLASS}::request");
        let null = Value::Null;
        let method = weak_string(&f, 1, "method", args.first().unwrap_or(&null))?;
        let url = weak_string(&f, 2, "url", args.get(1).unwrap_or(&null))?;
        let headers = match args.get(2) {
            None => PhpArray::new(),
            Some(v) => req_array(&f, 3, "headers", v)?,
        };
        if method != b"GET" {
            return Err(Thrown {
                class: "InvalidArgumentException",
                message: format!(
                    "{FILE_CLIENT_CLASS}::request(): Argument #1 ($method) only supports method \"GET\"."
                ),
            });
        }
        let timeout = get(&self.options, "timeout")
            .cloned()
            .unwrap_or(Value::Int(10));
        let redirects = get(&self.options, "redirects")
            .cloned()
            .unwrap_or(Value::Int(5));
        let useragent = get(&self.options, "useragent")
            .cloned()
            .unwrap_or_else(|| Value::String(b"SimplePie/1.8.0".to_vec()));
        let force_fsockopen = get(&self.options, "force_fsockopen")
            .cloned()
            .unwrap_or(Value::Bool(false));
        let curl_options = get(&self.options, "curl_options")
            .cloned()
            .unwrap_or_else(|| Value::Array(PhpArray::new()));

        let mut params = PhpArray::new();
        for (i, v) in [
            Value::String(url),
            timeout,
            redirects,
            Value::Array(headers),
            useragent,
            force_fsockopen,
            curl_options,
        ]
        .into_iter()
        .enumerate()
        {
            params.insert(Key::Int(i as i64), v);
        }

        let created = self
            .registry
            .create(&[
                Value::String(b"SimplePie\\File".to_vec()),
                Value::Array(params),
            ])
            .map_err(|e| ClientException::new(e.message))?;

        if let Some(file) = File::from_value(&created)
            && !matches!(file.error, Value::Null)
            && file.status_code == 0
        {
            return Err(ClientException::new(
                String::from_utf8_lossy(&file.error.to_string_bytes()).into_owned(),
            )
            .into());
        }
        Ok(created)
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: FILE_CLIENT_CLASS.to_owned(),
            properties: kv(&[
                ("registry", self.registry.to_value()),
                ("options", Value::Array(self.options.clone())),
            ]),
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != FILE_CLIENT_CLASS {
            return None;
        }
        let registry = Registry::from_value(get(properties, "registry")?)?;
        let Value::Array(options) = get(properties, "options")? else {
            return None;
        };
        Some(Self {
            registry,
            options: options.clone(),
        })
    }
}

// ============================================================================
// SimplePie\HTTP\Psr18Client + test doubles
// ============================================================================

#[derive(Clone, Debug)]
pub struct DummyHttpClient {
    pub responses: Vec<Value>,
    pub throw_message: Option<Vec<u8>>,
    pub sent_urls: Vec<Vec<u8>>,
}

impl DummyHttpClient {
    pub const CLASS: &'static str = DUMMY_HTTP_CLIENT_CLASS;

    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let f = format!("{DUMMY_HTTP_CLIENT_CLASS}::__construct");
        let responses_arr = match args.first() {
            None => PhpArray::new(),
            Some(v) => req_array(&f, 1, "responses", v)?,
        };
        let throw_message = match args.get(1) {
            None | Some(Value::Null) => None,
            Some(v) => Some(weak_string(&f, 2, "throwMessage", v)?),
        };
        let responses = responses_arr.iter().map(|(_, v)| v.clone()).collect();
        Ok(Self {
            responses,
            throw_message,
            sent_urls: Vec::new(),
        })
    }

    pub fn to_value(&self) -> Value {
        let mut r = PhpArray::new();
        for (i, v) in self.responses.iter().enumerate() {
            r.insert(Key::Int(i as i64), v.clone());
        }
        let mut s = PhpArray::new();
        for (i, u) in self.sent_urls.iter().enumerate() {
            s.insert(Key::Int(i as i64), Value::String(u.clone()));
        }
        Value::Object {
            class: DUMMY_HTTP_CLIENT_CLASS.to_owned(),
            properties: kv(&[
                ("responses", Value::Array(r)),
                (
                    "throwMessage",
                    match &self.throw_message {
                        Some(m) => Value::String(m.clone()),
                        None => Value::Null,
                    },
                ),
                ("sentUrls", Value::Array(s)),
            ]),
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != DUMMY_HTTP_CLIENT_CLASS {
            return None;
        }
        let Value::Array(r) = get(properties, "responses")? else {
            return None;
        };
        let throw_message = match get(properties, "throwMessage")? {
            Value::Null => None,
            Value::String(s) => Some(s.clone()),
            _ => return None,
        };
        let Value::Array(s) = get(properties, "sentUrls")? else {
            return None;
        };
        Some(Self {
            responses: r.iter().map(|(_, v)| v.clone()).collect(),
            throw_message,
            sent_urls: s.iter().map(|(_, v)| v.to_string_bytes()).collect(),
        })
    }
}

pub fn make_dummy_req_factory() -> Value {
    Value::Object {
        class: DUMMY_REQ_FACTORY_CLASS.to_owned(),
        properties: PhpArray::new(),
    }
}

pub fn make_dummy_uri_factory() -> Value {
    Value::Object {
        class: DUMMY_URI_FACTORY_CLASS.to_owned(),
        properties: PhpArray::new(),
    }
}

fn is_class(v: &Value, expected: &str) -> bool {
    matches!(v, Value::Object { class, .. } if class == expected)
}

#[derive(Clone, Debug)]
pub struct Psr18Client {
    pub http_client: DummyHttpClient,
    pub request_factory: Value,
    pub uri_factory: Value,
    pub allowed_redirects: i64,
}

impl Psr18Client {
    pub const CLASS: &'static str = PSR18_CLIENT_CLASS;

    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let f = format!("{PSR18_CLIENT_CLASS}::__construct");
        let null = Value::Null;
        let a0 = args.first().unwrap_or(&null);
        let http_client = DummyHttpClient::from_value(a0)
            .ok_or_else(|| type_error(&f, 1, "httpClient", PSR18_CLIENT_IFACE, a0))?;
        let a1 = args.get(1).unwrap_or(&null);
        if !is_class(a1, DUMMY_REQ_FACTORY_CLASS) {
            return Err(type_error(&f, 2, "requestFactory", PSR17_REQ_IFACE, a1));
        }
        let a2 = args.get(2).unwrap_or(&null);
        if !is_class(a2, DUMMY_URI_FACTORY_CLASS) {
            return Err(type_error(&f, 3, "uriFactory", PSR17_URI_IFACE, a2));
        }
        Ok(Self {
            http_client,
            request_factory: a1.clone(),
            uri_factory: a2.clone(),
            allowed_redirects: 5,
        })
    }

    pub fn get_http_client(&self) -> Value {
        self.http_client.to_value()
    }

    pub fn get_request_factory(&self) -> Value {
        self.request_factory.clone()
    }

    pub fn get_uri_factory(&self) -> Value {
        self.uri_factory.clone()
    }

    pub fn request(&mut self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{PSR18_CLIENT_CLASS}::request");
        let null = Value::Null;
        let method = weak_string(&f, 1, "method", args.first().unwrap_or(&null))?;
        let url = weak_string(&f, 2, "url", args.get(1).unwrap_or(&null))?;
        let _headers = match args.get(2) {
            None => PhpArray::new(),
            Some(v) => req_array(&f, 3, "headers", v)?,
        };
        if method != b"GET" {
            return Err(Thrown {
                class: "InvalidArgumentException",
                message: format!(
                    "{PSR18_CLIENT_CLASS}::request(): Argument #1 ($method) only supports method \"GET\"."
                ),
            });
        }
        let lower = url.to_ascii_lowercase();
        if lower.starts_with(b"http://") || lower.starts_with(b"https://") {
            self.request_url(&url)
        } else {
            self.request_local_file(&url)
        }
    }

    fn request_url(&mut self, url: &[u8]) -> Result<Value, Thrown> {
        let mut permanent_url = url.to_vec();
        let mut requested_url = url.to_vec();
        let mut remaining_redirects = self.allowed_redirects;

        let response = loop {
            self.http_client.sent_urls.push(requested_url.clone());
            if let Some(msg) = &self.http_client.throw_message {
                return Err(ClientException::new(String::from_utf8_lossy(msg).into_owned()).into());
            }
            if self.http_client.responses.is_empty() {
                return Err(ClientException::new("no queued response").into());
            }
            let resp = self.http_client.responses.remove(0);
            let psr = Psr7Response::new(&[
                resp.clone(),
                Value::String(permanent_url.clone()),
                Value::String(requested_url.clone()),
            ])?;
            let status_code = psr.get_status_code();
            let has_loc = psr.has_header(&[Value::String(b"Location".to_vec())])?;
            if matches!(status_code, 300 | 301 | 302 | 303 | 307) && has_loc {
                if remaining_redirects <= 0 {
                    break resp;
                }
                remaining_redirects -= 1;
                requested_url = psr.get_header_line(&[Value::String(b"Location".to_vec())])?;
                if status_code == 301 {
                    permanent_url = requested_url.clone();
                }
                continue;
            }
            break resp;
        };

        let out = Psr7Response::new(&[
            response,
            Value::String(permanent_url),
            Value::String(requested_url),
        ])?;
        Ok(out.to_value())
    }

    fn request_local_file(&self, path: &[u8]) -> Result<Value, Thrown> {
        let p_str = String::from_utf8_lossy(path);
        let p = Path::new(p_str.as_ref());
        if !p.exists() || fs::File::open(p).is_err() {
            return Err(ClientException::new(format!("file \"{}\" is not readable", p_str)).into());
        }
        let raw = fs::read(p)
            .map_err(|_| ClientException::new("file_get_contents() could not read the file"))?;
        let out = RawTextResponse::new(&[Value::String(raw), Value::String(path.to_vec())])?;
        Ok(out.to_value())
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: PSR18_CLIENT_CLASS.to_owned(),
            properties: kv(&[
                ("httpClient", self.http_client.to_value()),
                ("requestFactory", self.request_factory.clone()),
                ("uriFactory", self.uri_factory.clone()),
                ("allowedRedirects", Value::Int(self.allowed_redirects)),
            ]),
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != PSR18_CLIENT_CLASS {
            return None;
        }
        let http_client = DummyHttpClient::from_value(get(properties, "httpClient")?)?;
        let request_factory = get(properties, "requestFactory")?.clone();
        let uri_factory = get(properties, "uriFactory")?.clone();
        let Value::Int(allowed_redirects) = get(properties, "allowedRedirects")? else {
            return None;
        };
        Some(Self {
            http_client,
            request_factory,
            uri_factory,
            allowed_redirects: *allowed_redirects,
        })
    }
}
