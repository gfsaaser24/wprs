//! Port of WordPress `wp-includes/php-ai-client/third-party/Psr/` interfaces
//! (PSR-7 HTTP Message, PSR-14 Event Dispatcher, PSR-16 Simple Cache,
//! PSR-17 HTTP Factories, PSR-18 HTTP Client) with faithful Rust traits and
//! reference implementations.

#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Seek, SeekFrom};

// ---------------------------------------------------------------------------
// PSR-14: EventDispatcherInterface
// ---------------------------------------------------------------------------

pub trait EventDispatcherInterface<E> {
    fn dispatch(&self, event: E) -> E;
}

pub struct SimpleEventDispatcher<E> {
    listeners: Vec<Box<dyn Fn(E) -> E>>,
}

impl<E> Default for SimpleEventDispatcher<E> {
    fn default() -> Self {
        Self {
            listeners: Vec::new(),
        }
    }
}

impl<E> SimpleEventDispatcher<E> {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn add_listener(&mut self, listener: impl Fn(E) -> E + 'static) {
        self.listeners.push(Box::new(listener));
    }
}

impl<E> EventDispatcherInterface<E> for SimpleEventDispatcher<E> {
    fn dispatch(&self, mut event: E) -> E {
        for f in &self.listeners {
            event = f(event);
        }
        event
    }
}

// ---------------------------------------------------------------------------
// PSR-16: CacheInterface
// ---------------------------------------------------------------------------

pub trait CacheInterface {
    fn get(&self, key: &str, default: Option<&str>) -> Option<String>;
    fn set(&mut self, key: &str, value: &str, ttl: Option<u64>) -> bool;
    fn delete(&mut self, key: &str) -> bool;
    fn clear(&mut self) -> bool;
    fn get_multiple(
        &self,
        keys: &[&str],
        default: Option<&str>,
    ) -> BTreeMap<String, Option<String>>;
    fn set_multiple(&mut self, values: &BTreeMap<String, String>, ttl: Option<u64>) -> bool;
    fn delete_multiple(&mut self, keys: &[&str]) -> bool;
    fn has(&self, key: &str) -> bool;
}

#[derive(Debug, Default, Clone)]
pub struct InMemoryCache {
    store: HashMap<String, String>,
}

impl InMemoryCache {
    pub fn new() -> Self {
        Self::default()
    }
}

impl CacheInterface for InMemoryCache {
    fn get(&self, key: &str, default: Option<&str>) -> Option<String> {
        self.store
            .get(key)
            .cloned()
            .or_else(|| default.map(String::from))
    }

    fn set(&mut self, key: &str, value: &str, _ttl: Option<u64>) -> bool {
        self.store.insert(key.to_string(), value.to_string());
        true
    }

    fn delete(&mut self, key: &str) -> bool {
        self.store.remove(key);
        true
    }

    fn clear(&mut self) -> bool {
        self.store.clear();
        true
    }

    fn get_multiple(
        &self,
        keys: &[&str],
        default: Option<&str>,
    ) -> BTreeMap<String, Option<String>> {
        let mut out = BTreeMap::new();
        for &k in keys {
            out.insert(k.to_string(), self.get(k, default));
        }
        out
    }

    fn set_multiple(&mut self, values: &BTreeMap<String, String>, ttl: Option<u64>) -> bool {
        for (k, v) in values {
            self.set(k, v, ttl);
        }
        true
    }

    fn delete_multiple(&mut self, keys: &[&str]) -> bool {
        for &k in keys {
            self.delete(k);
        }
        true
    }

    fn has(&self, key: &str) -> bool {
        self.store.contains_key(key)
    }
}

// ---------------------------------------------------------------------------
// PSR-7: UriInterface
// ---------------------------------------------------------------------------

pub trait UriInterface: Sized {
    fn get_scheme(&self) -> &str;
    fn get_authority(&self) -> String;
    fn get_user_info(&self) -> String;
    fn get_host(&self) -> &str;
    fn get_port(&self) -> Option<u16>;
    fn get_path(&self) -> &str;
    fn get_query(&self) -> &str;
    fn get_fragment(&self) -> &str;
    fn with_scheme(&self, scheme: &str) -> Self;
    fn with_user_info(&self, user: &str, password: Option<&str>) -> Self;
    fn with_host(&self, host: &str) -> Self;
    fn with_port(&self, port: Option<u16>) -> Self;
    fn with_path(&self, path: &str) -> Self;
    fn with_query(&self, query: &str) -> Self;
    fn with_fragment(&self, fragment: &str) -> Self;
    fn to_uri_string(&self) -> String;
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PsrUri {
    scheme: String,
    user_info: String,
    host: String,
    port: Option<u16>,
    path: String,
    query: String,
    fragment: String,
}

impl PsrUri {
    pub fn parse(raw: &str) -> Self {
        let mut rest = raw;
        let mut scheme = String::new();
        let mut user_info = String::new();
        let mut host = String::new();
        let mut port = None;
        let mut query = String::new();
        let mut fragment = String::new();

        if let Some((before, frag)) = rest.split_once('#') {
            fragment = frag.to_string();
            rest = before;
        }
        if let Some((before, q)) = rest.split_once('?') {
            query = q.to_string();
            rest = before;
        }
        if let Some((sch, after)) = rest.split_once("://") {
            scheme = sch.to_ascii_lowercase();
            let (authority, path_part) = match after.find('/') {
                Some(idx) => (&after[..idx], &after[idx..]),
                None => (after, ""),
            };
            let hostport = if let Some((ui, hp)) = authority.split_once('@') {
                user_info = ui.to_string();
                hp
            } else {
                authority
            };
            if let Some((h, p)) = hostport.rsplit_once(':') {
                host = h.to_ascii_lowercase();
                port = p.parse::<u16>().ok();
            } else {
                host = hostport.to_ascii_lowercase();
            }
            rest = path_part;
        }
        let mut u = Self {
            scheme,
            user_info,
            host,
            port,
            path: rest.to_string(),
            query,
            fragment,
        };
        u.normalize_port();
        u
    }

    fn is_standard_port(scheme: &str, port: u16) -> bool {
        matches!((scheme, port), ("http", 80) | ("https", 443))
    }

    fn normalize_port(&mut self) {
        if let Some(p) = self.port
            && Self::is_standard_port(&self.scheme, p)
        {
            self.port = None;
        }
    }
}

impl UriInterface for PsrUri {
    fn get_scheme(&self) -> &str {
        &self.scheme
    }

    fn get_authority(&self) -> String {
        if self.host.is_empty() {
            return String::new();
        }
        let mut auth = String::new();
        if !self.user_info.is_empty() {
            auth.push_str(&self.user_info);
            auth.push('@');
        }
        auth.push_str(&self.host);
        if let Some(p) = self.port {
            auth.push(':');
            auth.push_str(&p.to_string());
        }
        auth
    }

    fn get_user_info(&self) -> String {
        self.user_info.clone()
    }

    fn get_host(&self) -> &str {
        &self.host
    }

    fn get_port(&self) -> Option<u16> {
        self.port
    }

    fn get_path(&self) -> &str {
        &self.path
    }

    fn get_query(&self) -> &str {
        &self.query
    }

    fn get_fragment(&self) -> &str {
        &self.fragment
    }

    fn with_scheme(&self, scheme: &str) -> Self {
        let mut c = self.clone();
        c.scheme = scheme.to_ascii_lowercase();
        c.normalize_port();
        c
    }

    fn with_user_info(&self, user: &str, password: Option<&str>) -> Self {
        let mut c = self.clone();
        c.user_info = match (user, password) {
            ("", _) => String::new(),
            (u, Some(p)) if !p.is_empty() => format!("{u}:{p}"),
            (u, _) => u.to_string(),
        };
        c
    }

    fn with_host(&self, host: &str) -> Self {
        let mut c = self.clone();
        c.host = host.to_ascii_lowercase();
        c
    }

    fn with_port(&self, port: Option<u16>) -> Self {
        let mut c = self.clone();
        c.port = port;
        c.normalize_port();
        c
    }

    fn with_path(&self, path: &str) -> Self {
        let mut c = self.clone();
        c.path = path.to_string();
        c
    }

    fn with_query(&self, query: &str) -> Self {
        let mut c = self.clone();
        c.query = query.strip_prefix('?').unwrap_or(query).to_string();
        c
    }

    fn with_fragment(&self, fragment: &str) -> Self {
        let mut c = self.clone();
        c.fragment = fragment.strip_prefix('#').unwrap_or(fragment).to_string();
        c
    }

    fn to_uri_string(&self) -> String {
        let mut out = String::new();
        if !self.scheme.is_empty() {
            out.push_str(&self.scheme);
            out.push(':');
        }
        let auth = self.get_authority();
        if !auth.is_empty() {
            out.push_str("//");
            out.push_str(&auth);
        }
        if !self.path.is_empty() {
            if !auth.is_empty() && !self.path.starts_with('/') {
                out.push('/');
            }
            out.push_str(&self.path);
        }
        if !self.query.is_empty() {
            out.push('?');
            out.push_str(&self.query);
        }
        if !self.fragment.is_empty() {
            out.push('#');
            out.push_str(&self.fragment);
        }
        out
    }
}

// ---------------------------------------------------------------------------
// PSR-7: StreamInterface
// ---------------------------------------------------------------------------

pub trait StreamInterface {
    fn to_stream_string(&mut self) -> String;
    fn close(&mut self);
    fn detach(&mut self) -> Option<Vec<u8>>;
    fn get_size(&self) -> Option<usize>;
    fn tell(&self) -> usize;
    fn eof(&self) -> bool;
    fn is_seekable(&self) -> bool;
    fn seek(&mut self, offset: i64, whence: i32) -> Result<(), String>;
    fn rewind(&mut self) -> Result<(), String>;
    fn is_writable(&self) -> bool;
    fn write(&mut self, data: &[u8]) -> Result<usize, String>;
    fn is_readable(&self) -> bool;
    fn read(&mut self, length: usize) -> Result<Vec<u8>, String>;
    fn get_contents(&mut self) -> Result<String, String>;
    fn get_metadata(&self, key: Option<&str>) -> Option<String>;
}

#[derive(Debug, Clone, Default)]
pub struct PsrStream {
    buf: Option<Vec<u8>>,
    pos: usize,
    readable: bool,
    writable: bool,
    seekable: bool,
    eof_flag: bool,
}

impl PsrStream {
    pub fn from_string(content: &str) -> Self {
        Self {
            buf: Some(content.as_bytes().to_vec()),
            pos: 0,
            readable: true,
            writable: true,
            seekable: true,
            eof_flag: false,
        }
    }

    pub fn from_file(filename: &str, _mode: &str) -> Result<Self, String> {
        let mut f = std::fs::File::open(filename).map_err(|e| e.to_string())?;
        let mut data = Vec::new();
        f.read_to_end(&mut data).map_err(|e| e.to_string())?;
        let _ = f.seek(SeekFrom::Start(0));
        Ok(Self {
            buf: Some(data),
            pos: 0,
            readable: true,
            writable: false,
            seekable: true,
            eof_flag: false,
        })
    }
}

impl StreamInterface for PsrStream {
    fn to_stream_string(&mut self) -> String {
        let _ = self.rewind();
        self.get_contents().unwrap_or_default()
    }

    fn close(&mut self) {
        self.buf = None;
        self.readable = false;
        self.writable = false;
        self.seekable = false;
    }

    fn detach(&mut self) -> Option<Vec<u8>> {
        self.readable = false;
        self.writable = false;
        self.seekable = false;
        self.buf.take()
    }

    fn get_size(&self) -> Option<usize> {
        self.buf.as_ref().map(Vec::len)
    }

    fn tell(&self) -> usize {
        self.pos
    }

    fn eof(&self) -> bool {
        match &self.buf {
            Some(b) => self.eof_flag || self.pos >= b.len(),
            None => true,
        }
    }

    fn is_seekable(&self) -> bool {
        self.seekable
    }

    fn seek(&mut self, offset: i64, whence: i32) -> Result<(), String> {
        let Some(ref b) = self.buf else {
            return Err("Stream is detached".to_string());
        };
        let base: i64 = match whence {
            0 => 0,
            1 => self.pos as i64,
            2 => b.len() as i64,
            _ => return Err("Invalid whence".to_string()),
        };
        let next = base + offset;
        if next < 0 {
            return Err("Seek before start".to_string());
        }
        self.pos = (next as usize).min(b.len());
        self.eof_flag = false;
        Ok(())
    }

    fn rewind(&mut self) -> Result<(), String> {
        self.seek(0, 0)
    }

    fn is_writable(&self) -> bool {
        self.writable
    }

    fn write(&mut self, data: &[u8]) -> Result<usize, String> {
        if !self.writable {
            return Err("Stream is not writable".to_string());
        }
        let Some(ref mut b) = self.buf else {
            return Err("Stream is detached".to_string());
        };
        let end = self.pos + data.len();
        if end > b.len() {
            b.resize(end, 0);
        }
        b[self.pos..end].copy_from_slice(data);
        self.pos = end;
        Ok(data.len())
    }

    fn is_readable(&self) -> bool {
        self.readable
    }

    fn read(&mut self, length: usize) -> Result<Vec<u8>, String> {
        if !self.readable {
            return Err("Stream is not readable".to_string());
        }
        let Some(ref b) = self.buf else {
            return Err("Stream is detached".to_string());
        };
        let end = (self.pos + length).min(b.len());
        let out = b[self.pos..end].to_vec();
        self.pos = end;
        if self.pos >= b.len() {
            self.eof_flag = true;
        }
        Ok(out)
    }

    fn get_contents(&mut self) -> Result<String, String> {
        let Some(ref b) = self.buf else {
            return Err("Stream is detached".to_string());
        };
        let out = String::from_utf8_lossy(&b[self.pos..]).into_owned();
        self.pos = b.len();
        self.eof_flag = true;
        Ok(out)
    }

    fn get_metadata(&self, key: Option<&str>) -> Option<String> {
        match key {
            Some("seekable") => Some(self.seekable.to_string()),
            Some("mode") => Some(if self.writable { "r+" } else { "r" }.to_string()),
            Some(_) => None,
            None => Some("php://temp".to_string()),
        }
    }
}

// ---------------------------------------------------------------------------
// PSR-7: MessageInterface, RequestInterface, ResponseInterface,
//        ServerRequestInterface, UploadedFileInterface
// ---------------------------------------------------------------------------

pub trait MessageInterface: Sized {
    fn get_protocol_version(&self) -> &str;
    fn with_protocol_version(&self, version: &str) -> Self;
    fn get_headers(&self) -> &BTreeMap<String, Vec<String>>;
    fn has_header(&self, name: &str) -> bool;
    fn get_header(&self, name: &str) -> Vec<String>;
    fn get_header_line(&self, name: &str) -> String;
    fn with_header(&self, name: &str, value: Vec<String>) -> Self;
    fn with_added_header(&self, name: &str, value: Vec<String>) -> Self;
    fn without_header(&self, name: &str) -> Self;
    fn get_body(&self) -> &PsrStream;
    fn with_body(&self, body: PsrStream) -> Self;
}

#[derive(Debug, Clone)]
pub struct PsrMessageBase {
    protocol: String,
    headers: BTreeMap<String, Vec<String>>,
    header_names: HashMap<String, String>,
    body: PsrStream,
}

impl Default for PsrMessageBase {
    fn default() -> Self {
        Self {
            protocol: "1.1".to_string(),
            headers: BTreeMap::new(),
            header_names: HashMap::new(),
            body: PsrStream::from_string(""),
        }
    }
}

impl PsrMessageBase {
    fn has_header(&self, name: &str) -> bool {
        self.header_names.contains_key(&name.to_ascii_lowercase())
    }
    fn get_header(&self, name: &str) -> Vec<String> {
        let lower = name.to_ascii_lowercase();
        self.header_names
            .get(&lower)
            .and_then(|orig| self.headers.get(orig))
            .cloned()
            .unwrap_or_default()
    }
    fn get_header_line(&self, name: &str) -> String {
        self.get_header(name).join(", ")
    }
    fn set_header(&mut self, name: &str, value: Vec<String>) {
        let lower = name.to_ascii_lowercase();
        if let Some(old) = self.header_names.remove(&lower) {
            self.headers.remove(&old);
        }
        self.header_names.insert(lower, name.to_string());
        self.headers.insert(name.to_string(), value);
    }
    fn add_header(&mut self, name: &str, value: Vec<String>) {
        let lower = name.to_ascii_lowercase();
        if let Some(orig) = self.header_names.get(&lower).cloned() {
            if let Some(entry) = self.headers.get_mut(&orig) {
                entry.extend(value);
            }
        } else {
            self.set_header(name, value);
        }
    }
    fn remove_header(&mut self, name: &str) {
        let lower = name.to_ascii_lowercase();
        if let Some(old) = self.header_names.remove(&lower) {
            self.headers.remove(&old);
        }
    }
}

pub trait RequestInterface: MessageInterface {
    fn get_request_target(&self) -> String;
    fn with_request_target(&self, target: &str) -> Self;
    fn get_method(&self) -> &str;
    fn with_method(&self, method: &str) -> Self;
    fn get_uri(&self) -> &PsrUri;
    fn with_uri(&self, uri: PsrUri, preserve_host: bool) -> Self;
}

#[derive(Debug, Clone)]
pub struct PsrRequest {
    base: PsrMessageBase,
    method: String,
    request_target: Option<String>,
    uri: PsrUri,
}

impl PsrRequest {
    pub fn new(method: &str, uri: PsrUri) -> Self {
        let mut base = PsrMessageBase::default();
        if !uri.get_host().is_empty() {
            let mut host = uri.get_host().to_string();
            if let Some(p) = uri.get_port() {
                host.push(':');
                host.push_str(&p.to_string());
            }
            base.set_header("Host", vec![host]);
        }
        Self {
            base,
            method: method.to_string(),
            request_target: None,
            uri,
        }
    }
}

impl MessageInterface for PsrRequest {
    fn get_protocol_version(&self) -> &str {
        &self.base.protocol
    }
    fn with_protocol_version(&self, version: &str) -> Self {
        let mut c = self.clone();
        c.base.protocol = version.to_string();
        c
    }
    fn get_headers(&self) -> &BTreeMap<String, Vec<String>> {
        &self.base.headers
    }
    fn has_header(&self, name: &str) -> bool {
        self.base.has_header(name)
    }
    fn get_header(&self, name: &str) -> Vec<String> {
        self.base.get_header(name)
    }
    fn get_header_line(&self, name: &str) -> String {
        self.base.get_header_line(name)
    }
    fn with_header(&self, name: &str, value: Vec<String>) -> Self {
        let mut c = self.clone();
        c.base.set_header(name, value);
        c
    }
    fn with_added_header(&self, name: &str, value: Vec<String>) -> Self {
        let mut c = self.clone();
        c.base.add_header(name, value);
        c
    }
    fn without_header(&self, name: &str) -> Self {
        let mut c = self.clone();
        c.base.remove_header(name);
        c
    }
    fn get_body(&self) -> &PsrStream {
        &self.base.body
    }
    fn with_body(&self, body: PsrStream) -> Self {
        let mut c = self.clone();
        c.base.body = body;
        c
    }
}

impl RequestInterface for PsrRequest {
    fn get_request_target(&self) -> String {
        if let Some(ref t) = self.request_target {
            return t.clone();
        }
        let mut target = if self.uri.get_path().is_empty() {
            "/".to_string()
        } else {
            self.uri.get_path().to_string()
        };
        if !self.uri.get_query().is_empty() {
            target.push('?');
            target.push_str(self.uri.get_query());
        }
        target
    }

    fn with_request_target(&self, target: &str) -> Self {
        let mut c = self.clone();
        c.request_target = Some(target.to_string());
        c
    }

    fn get_method(&self) -> &str {
        &self.method
    }

    fn with_method(&self, method: &str) -> Self {
        let mut c = self.clone();
        c.method = method.to_string();
        c
    }

    fn get_uri(&self) -> &PsrUri {
        &self.uri
    }

    fn with_uri(&self, uri: PsrUri, preserve_host: bool) -> Self {
        let mut c = self.clone();
        if (!preserve_host || !c.base.has_header("Host")) && !uri.get_host().is_empty() {
            let mut host = uri.get_host().to_string();
            if let Some(p) = uri.get_port() {
                host.push(':');
                host.push_str(&p.to_string());
            }
            c.base.set_header("Host", vec![host]);
        }
        c.uri = uri;
        c
    }
}

pub trait ResponseInterface: MessageInterface {
    fn get_status_code(&self) -> u16;
    fn with_status(&self, code: u16, reason_phrase: &str) -> Self;
    fn get_reason_phrase(&self) -> &str;
}

#[derive(Debug, Clone)]
pub struct PsrResponse {
    base: PsrMessageBase,
    status_code: u16,
    reason_phrase: String,
}

impl PsrResponse {
    fn default_reason(code: u16) -> &'static str {
        match code {
            200 => "OK",
            201 => "Created",
            204 => "No Content",
            301 => "Moved Permanently",
            302 => "Found",
            400 => "Bad Request",
            401 => "Unauthorized",
            403 => "Forbidden",
            404 => "Not Found",
            500 => "Internal Server Error",
            _ => "",
        }
    }

    pub fn new(code: u16, reason_phrase: &str) -> Self {
        let reason = if reason_phrase.is_empty() {
            Self::default_reason(code).to_string()
        } else {
            reason_phrase.to_string()
        };
        Self {
            base: PsrMessageBase::default(),
            status_code: code,
            reason_phrase: reason,
        }
    }
}

impl MessageInterface for PsrResponse {
    fn get_protocol_version(&self) -> &str {
        &self.base.protocol
    }
    fn with_protocol_version(&self, version: &str) -> Self {
        let mut c = self.clone();
        c.base.protocol = version.to_string();
        c
    }
    fn get_headers(&self) -> &BTreeMap<String, Vec<String>> {
        &self.base.headers
    }
    fn has_header(&self, name: &str) -> bool {
        self.base.has_header(name)
    }
    fn get_header(&self, name: &str) -> Vec<String> {
        self.base.get_header(name)
    }
    fn get_header_line(&self, name: &str) -> String {
        self.base.get_header_line(name)
    }
    fn with_header(&self, name: &str, value: Vec<String>) -> Self {
        let mut c = self.clone();
        c.base.set_header(name, value);
        c
    }
    fn with_added_header(&self, name: &str, value: Vec<String>) -> Self {
        let mut c = self.clone();
        c.base.add_header(name, value);
        c
    }
    fn without_header(&self, name: &str) -> Self {
        let mut c = self.clone();
        c.base.remove_header(name);
        c
    }
    fn get_body(&self) -> &PsrStream {
        &self.base.body
    }
    fn with_body(&self, body: PsrStream) -> Self {
        let mut c = self.clone();
        c.base.body = body;
        c
    }
}

impl ResponseInterface for PsrResponse {
    fn get_status_code(&self) -> u16 {
        self.status_code
    }
    fn with_status(&self, code: u16, reason_phrase: &str) -> Self {
        let mut c = self.clone();
        c.status_code = code;
        c.reason_phrase = if reason_phrase.is_empty() {
            Self::default_reason(code).to_string()
        } else {
            reason_phrase.to_string()
        };
        c
    }
    fn get_reason_phrase(&self) -> &str {
        &self.reason_phrase
    }
}

pub trait UploadedFileInterface {
    fn get_stream(&mut self) -> Result<&mut PsrStream, String>;
    fn move_to(&mut self, target_path: &str) -> Result<(), String>;
    fn get_size(&self) -> Option<usize>;
    fn get_error(&self) -> i32;
    fn get_client_filename(&self) -> Option<&str>;
    fn get_client_media_type(&self) -> Option<&str>;
}

#[derive(Debug, Clone)]
pub struct PsrUploadedFile {
    stream: PsrStream,
    size: Option<usize>,
    error: i32,
    client_filename: Option<String>,
    client_media_type: Option<String>,
    moved: bool,
}

impl PsrUploadedFile {
    pub fn new(
        stream: PsrStream,
        size: Option<usize>,
        error: i32,
        client_filename: Option<String>,
        client_media_type: Option<String>,
    ) -> Self {
        let sz = size.or_else(|| stream.get_size());
        Self {
            stream,
            size: sz,
            error,
            client_filename,
            client_media_type,
            moved: false,
        }
    }
}

impl UploadedFileInterface for PsrUploadedFile {
    fn get_stream(&mut self) -> Result<&mut PsrStream, String> {
        if self.moved {
            return Err("Uploaded file already moved".to_string());
        }
        Ok(&mut self.stream)
    }
    fn move_to(&mut self, target_path: &str) -> Result<(), String> {
        if self.moved {
            return Err("Uploaded file already moved".to_string());
        }
        let content = self.stream.to_stream_string();
        std::fs::write(target_path, content.as_bytes()).map_err(|e| e.to_string())?;
        self.moved = true;
        Ok(())
    }
    fn get_size(&self) -> Option<usize> {
        self.size
    }
    fn get_error(&self) -> i32 {
        self.error
    }
    fn get_client_filename(&self) -> Option<&str> {
        self.client_filename.as_deref()
    }
    fn get_client_media_type(&self) -> Option<&str> {
        self.client_media_type.as_deref()
    }
}

pub trait ServerRequestInterface: RequestInterface {
    fn get_server_params(&self) -> &BTreeMap<String, String>;
    fn get_cookie_params(&self) -> &BTreeMap<String, String>;
    fn with_cookie_params(&self, cookies: BTreeMap<String, String>) -> Self;
    fn get_query_params(&self) -> &BTreeMap<String, String>;
    fn with_query_params(&self, query: BTreeMap<String, String>) -> Self;
    fn get_uploaded_files(&self) -> &BTreeMap<String, PsrUploadedFile>;
    fn with_uploaded_files(&self, files: BTreeMap<String, PsrUploadedFile>) -> Self;
    fn get_parsed_body(&self) -> Option<&BTreeMap<String, String>>;
    fn with_parsed_body(&self, body: Option<BTreeMap<String, String>>) -> Self;
    fn get_attributes(&self) -> &BTreeMap<String, String>;
    fn get_attribute(&self, name: &str, default: Option<&str>) -> Option<String>;
    fn with_attribute(&self, name: &str, value: &str) -> Self;
    fn without_attribute(&self, name: &str) -> Self;
}

#[derive(Debug, Clone)]
pub struct PsrServerRequest {
    req: PsrRequest,
    server_params: BTreeMap<String, String>,
    cookie_params: BTreeMap<String, String>,
    query_params: BTreeMap<String, String>,
    uploaded_files: BTreeMap<String, PsrUploadedFile>,
    parsed_body: Option<BTreeMap<String, String>>,
    attributes: BTreeMap<String, String>,
}

impl PsrServerRequest {
    pub fn new(method: &str, uri: PsrUri, server_params: BTreeMap<String, String>) -> Self {
        Self {
            req: PsrRequest::new(method, uri),
            server_params,
            cookie_params: BTreeMap::new(),
            query_params: BTreeMap::new(),
            uploaded_files: BTreeMap::new(),
            parsed_body: None,
            attributes: BTreeMap::new(),
        }
    }
}

impl MessageInterface for PsrServerRequest {
    fn get_protocol_version(&self) -> &str {
        self.req.get_protocol_version()
    }
    fn with_protocol_version(&self, version: &str) -> Self {
        let mut c = self.clone();
        c.req = c.req.with_protocol_version(version);
        c
    }
    fn get_headers(&self) -> &BTreeMap<String, Vec<String>> {
        self.req.get_headers()
    }
    fn has_header(&self, name: &str) -> bool {
        self.req.has_header(name)
    }
    fn get_header(&self, name: &str) -> Vec<String> {
        self.req.get_header(name)
    }
    fn get_header_line(&self, name: &str) -> String {
        self.req.get_header_line(name)
    }
    fn with_header(&self, name: &str, value: Vec<String>) -> Self {
        let mut c = self.clone();
        c.req = c.req.with_header(name, value);
        c
    }
    fn with_added_header(&self, name: &str, value: Vec<String>) -> Self {
        let mut c = self.clone();
        c.req = c.req.with_added_header(name, value);
        c
    }
    fn without_header(&self, name: &str) -> Self {
        let mut c = self.clone();
        c.req = c.req.without_header(name);
        c
    }
    fn get_body(&self) -> &PsrStream {
        self.req.get_body()
    }
    fn with_body(&self, body: PsrStream) -> Self {
        let mut c = self.clone();
        c.req = c.req.with_body(body);
        c
    }
}

impl RequestInterface for PsrServerRequest {
    fn get_request_target(&self) -> String {
        self.req.get_request_target()
    }
    fn with_request_target(&self, target: &str) -> Self {
        let mut c = self.clone();
        c.req = c.req.with_request_target(target);
        c
    }
    fn get_method(&self) -> &str {
        self.req.get_method()
    }
    fn with_method(&self, method: &str) -> Self {
        let mut c = self.clone();
        c.req = c.req.with_method(method);
        c
    }
    fn get_uri(&self) -> &PsrUri {
        self.req.get_uri()
    }
    fn with_uri(&self, uri: PsrUri, preserve_host: bool) -> Self {
        let mut c = self.clone();
        c.req = c.req.with_uri(uri, preserve_host);
        c
    }
}

impl ServerRequestInterface for PsrServerRequest {
    fn get_server_params(&self) -> &BTreeMap<String, String> {
        &self.server_params
    }
    fn get_cookie_params(&self) -> &BTreeMap<String, String> {
        &self.cookie_params
    }
    fn with_cookie_params(&self, cookies: BTreeMap<String, String>) -> Self {
        let mut c = self.clone();
        c.cookie_params = cookies;
        c
    }
    fn get_query_params(&self) -> &BTreeMap<String, String> {
        &self.query_params
    }
    fn with_query_params(&self, query: BTreeMap<String, String>) -> Self {
        let mut c = self.clone();
        c.query_params = query;
        c
    }
    fn get_uploaded_files(&self) -> &BTreeMap<String, PsrUploadedFile> {
        &self.uploaded_files
    }
    fn with_uploaded_files(&self, files: BTreeMap<String, PsrUploadedFile>) -> Self {
        let mut c = self.clone();
        c.uploaded_files = files;
        c
    }
    fn get_parsed_body(&self) -> Option<&BTreeMap<String, String>> {
        self.parsed_body.as_ref()
    }
    fn with_parsed_body(&self, body: Option<BTreeMap<String, String>>) -> Self {
        let mut c = self.clone();
        c.parsed_body = body;
        c
    }
    fn get_attributes(&self) -> &BTreeMap<String, String> {
        &self.attributes
    }
    fn get_attribute(&self, name: &str, default: Option<&str>) -> Option<String> {
        self.attributes
            .get(name)
            .cloned()
            .or_else(|| default.map(String::from))
    }
    fn with_attribute(&self, name: &str, value: &str) -> Self {
        let mut c = self.clone();
        c.attributes.insert(name.to_string(), value.to_string());
        c
    }
    fn without_attribute(&self, name: &str) -> Self {
        let mut c = self.clone();
        c.attributes.remove(name);
        c
    }
}

// ---------------------------------------------------------------------------
// PSR-17: Factory Interfaces + Psr17Factory
// ---------------------------------------------------------------------------

pub trait RequestFactoryInterface {
    fn create_request(&self, method: &str, uri: &str) -> PsrRequest;
}

pub trait ResponseFactoryInterface {
    fn create_response(&self, code: u16, reason_phrase: &str) -> PsrResponse;
}

pub trait ServerRequestFactoryInterface {
    fn create_server_request(
        &self,
        method: &str,
        uri: &str,
        server_params: BTreeMap<String, String>,
    ) -> PsrServerRequest;
}

pub trait StreamFactoryInterface {
    fn create_stream(&self, content: &str) -> PsrStream;
    fn create_stream_from_file(&self, filename: &str, mode: &str) -> Result<PsrStream, String>;
    fn create_stream_from_resource(&self, data: Vec<u8>) -> PsrStream;
}

pub trait UploadedFileFactoryInterface {
    fn create_uploaded_file(
        &self,
        stream: PsrStream,
        size: Option<usize>,
        error: i32,
        client_filename: Option<String>,
        client_media_type: Option<String>,
    ) -> PsrUploadedFile;
}

pub trait UriFactoryInterface {
    fn create_uri(&self, uri: &str) -> PsrUri;
}

#[derive(Debug, Default, Clone)]
pub struct Psr17Factory;

impl RequestFactoryInterface for Psr17Factory {
    fn create_request(&self, method: &str, uri: &str) -> PsrRequest {
        PsrRequest::new(method, PsrUri::parse(uri))
    }
}

impl ResponseFactoryInterface for Psr17Factory {
    fn create_response(&self, code: u16, reason_phrase: &str) -> PsrResponse {
        PsrResponse::new(code, reason_phrase)
    }
}

impl ServerRequestFactoryInterface for Psr17Factory {
    fn create_server_request(
        &self,
        method: &str,
        uri: &str,
        server_params: BTreeMap<String, String>,
    ) -> PsrServerRequest {
        PsrServerRequest::new(method, PsrUri::parse(uri), server_params)
    }
}

impl StreamFactoryInterface for Psr17Factory {
    fn create_stream(&self, content: &str) -> PsrStream {
        PsrStream::from_string(content)
    }
    fn create_stream_from_file(&self, filename: &str, mode: &str) -> Result<PsrStream, String> {
        PsrStream::from_file(filename, mode)
    }
    fn create_stream_from_resource(&self, data: Vec<u8>) -> PsrStream {
        PsrStream {
            buf: Some(data),
            pos: 0,
            readable: true,
            writable: true,
            seekable: true,
            eof_flag: false,
        }
    }
}

impl UploadedFileFactoryInterface for Psr17Factory {
    fn create_uploaded_file(
        &self,
        stream: PsrStream,
        size: Option<usize>,
        error: i32,
        client_filename: Option<String>,
        client_media_type: Option<String>,
    ) -> PsrUploadedFile {
        PsrUploadedFile::new(stream, size, error, client_filename, client_media_type)
    }
}

impl UriFactoryInterface for Psr17Factory {
    fn create_uri(&self, uri: &str) -> PsrUri {
        PsrUri::parse(uri)
    }
}

// ---------------------------------------------------------------------------
// PSR-18: ClientInterface & Exception Interfaces
// ---------------------------------------------------------------------------

pub trait ClientExceptionInterface: std::fmt::Display + std::fmt::Debug {}

pub trait NetworkExceptionInterface: ClientExceptionInterface {
    fn get_request(&self) -> &PsrRequest;
}

pub trait RequestExceptionInterface: ClientExceptionInterface {
    fn get_request(&self) -> &PsrRequest;
}

#[derive(Debug, Clone)]
pub struct PsrNetworkException {
    pub message: String,
    pub request: PsrRequest,
}

impl std::fmt::Display for PsrNetworkException {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl ClientExceptionInterface for PsrNetworkException {}
impl NetworkExceptionInterface for PsrNetworkException {
    fn get_request(&self) -> &PsrRequest {
        &self.request
    }
}

#[derive(Debug, Clone)]
pub struct PsrRequestException {
    pub message: String,
    pub request: PsrRequest,
}

impl std::fmt::Display for PsrRequestException {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl ClientExceptionInterface for PsrRequestException {}
impl RequestExceptionInterface for PsrRequestException {
    fn get_request(&self) -> &PsrRequest {
        &self.request
    }
}

pub trait ClientInterface {
    fn send_request(&self, request: &PsrRequest) -> Result<PsrResponse, Box<PsrNetworkException>>;
}

pub struct StaticResponseClient {
    pub response: PsrResponse,
}

impl ClientInterface for StaticResponseClient {
    fn send_request(&self, _request: &PsrRequest) -> Result<PsrResponse, Box<PsrNetworkException>> {
        Ok(self.response.clone())
    }
}
