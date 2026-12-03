//! `Nyholm\Psr7\{ServerRequest, Stream, StreamTrait, UploadedFile, Factory\Psr17Factory}`:
//! PSR-7 server requests, streams (memory, zval wrapper, and file-backed),
//! uploaded files, and the PSR-17 factory.
use crate::psr7_message::{
    Kind, Message, Stream as StreamHandle, UriObject, user_int, user_nullable_string, user_string,
    user_type_error,
};
use crate::psr7_uri::Uri;
use crate::requests::{Thrown, zend_type};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use wprs_php::functions::parse_str_arrays;
use wprs_php::{Key, PhpArray, Value};

const NS: &str = "WordPress\\AiClientDependencies\\Nyholm\\Psr7\\";
const MESSAGE_INTERFACE: &str = "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\";

const SEEK_SET: i64 = 0;
const SEEK_CUR: i64 = 1;
const SEEK_END: i64 = 2;

const UPLOAD_ERR_OK: i64 = 0;

static NEXT_STREAM_ID: AtomicU64 = AtomicU64::new(1);

fn next_stream_id() -> u64 {
    NEXT_STREAM_ID.fetch_add(1, Ordering::Relaxed)
}

fn key(bytes: &[u8]) -> Key {
    Key::from_bytes(bytes.to_vec())
}

fn invalid(message: impl Into<String>) -> Thrown {
    Thrown {
        class: "InvalidArgumentException",
        message: message.into(),
    }
}

fn runtime(message: impl Into<String>) -> Thrown {
    Thrown {
        class: "RuntimeException",
        message: message.into(),
    }
}

fn value_error(message: impl Into<String>) -> Thrown {
    Thrown {
        class: "ValueError",
        message: message.into(),
    }
}

fn strict_int(function: &str, position: usize, name: &str, value: &Value) -> Result<i64, Thrown> {
    match value {
        Value::Int(i) => Ok(*i),
        other => Err(Thrown {
            class: "TypeError",
            message: format!(
                "{function}(): Argument #{position} (${name}) must be of type int, {} given",
                zend_type(other)
            ),
        }),
    }
}

fn strict_string(
    function: &str,
    position: usize,
    name: &str,
    value: &Value,
) -> Result<Vec<u8>, Thrown> {
    match value {
        Value::String(s) => Ok(s.clone()),
        other => Err(Thrown {
            class: "TypeError",
            message: format!(
                "{function}(): Argument #{position} (${name}) must be of type string, {} given",
                zend_type(other)
            ),
        }),
    }
}

fn user_nullable_int(
    function: &str,
    position: usize,
    name: &str,
    value: &Value,
) -> Result<Option<i64>, Thrown> {
    if matches!(value, Value::Null) {
        return Ok(None);
    }
    let fail = || user_type_error(function, position, name, "?int", value);
    match value {
        Value::Int(i) => Ok(Some(*i)),
        Value::Bool(b) => Ok(Some(i64::from(*b))),
        Value::Float(f) if f.is_finite() && f.abs() < 9.0e18 => Ok(Some(f.trunc() as i64)),
        Value::String(_) => match value.numeric_value() {
            Some(Value::Int(i)) => Ok(Some(i)),
            Some(Value::Float(f)) if f.is_finite() && f.abs() < 9.0e18 => {
                Ok(Some(f.trunc() as i64))
            }
            _ => Err(fail()),
        },
        _ => Err(fail()),
    }
}

// ============================================================================
// ServerRequest
// ============================================================================

/// `Nyholm\Psr7\ServerRequest`.
#[derive(Clone, Debug)]
pub struct ServerRequest {
    pub message: Message,
    pub attributes: PhpArray,
    pub cookie_params: PhpArray,
    pub parsed_body: Value,
    pub query_params: PhpArray,
    pub server_params: PhpArray,
    pub uploaded_files: PhpArray,
}

impl ServerRequest {
    /// `new ServerRequest( $method, $uri, $headers, $body, $version, $serverParams )`.
    pub fn new(args: &[Value]) -> Result<ServerRequest, Thrown> {
        let arg = |i: usize| args.get(i).cloned();
        let method = user_string(
            "ServerRequest::__construct",
            1,
            "method",
            &arg(0).unwrap_or(Value::Null),
        )?;
        let headers = match arg(2) {
            None => Value::Array(PhpArray::new()),
            Some(h @ Value::Array(_)) => h,
            Some(other) => {
                return Err(user_type_error(
                    "ServerRequest::__construct",
                    3,
                    "headers",
                    "array",
                    &other,
                ));
            }
        };
        let version = match arg(4) {
            None => b"1.1".to_vec(),
            Some(v) => user_string("ServerRequest::__construct", 5, "version", &v)?,
        };
        let server_params = match arg(5) {
            None => PhpArray::new(),
            Some(Value::Array(a)) => a,
            Some(other) => {
                return Err(user_type_error(
                    "ServerRequest::__construct",
                    6,
                    "serverParams",
                    "array",
                    &other,
                ));
            }
        };
        let uri_arg = arg(1).unwrap_or(Value::Null);
        let uri = match UriObject::from_value(&uri_arg) {
            Some(existing) => existing,
            None => UriObject::create(Uri::new_strict(&uri_arg)?),
        };
        let mut message = Message::new(Kind::ServerRequest);
        message.method = method;
        let query_params = parse_str_arrays(&uri.uri.query);
        message.uri = Some(uri);
        message.set_headers(&headers)?;
        message.protocol = version;
        if !message.has_header_str(b"host") {
            message.update_host_from_uri();
        }
        let body = arg(3).unwrap_or(Value::Null);
        message.stream = Message::body_stream(&body)?;
        Ok(ServerRequest {
            message,
            attributes: PhpArray::new(),
            cookie_params: PhpArray::new(),
            parsed_body: Value::Null,
            query_params,
            server_params,
            uploaded_files: PhpArray::new(),
        })
    }

    pub fn get_server_params(&self) -> Value {
        Value::Array(self.server_params.clone())
    }

    pub fn get_uploaded_files(&self) -> Value {
        Value::Array(self.uploaded_files.clone())
    }

    pub fn with_uploaded_files(&self, uploaded_files: &Value) -> Result<ServerRequest, Thrown> {
        let Value::Array(files) = uploaded_files else {
            return Err(user_type_error(
                "ServerRequest::withUploadedFiles",
                1,
                "uploadedFiles",
                "array",
                uploaded_files,
            ));
        };
        let mut new = self.clone();
        new.uploaded_files = files.clone();
        Ok(new)
    }

    pub fn get_cookie_params(&self) -> Value {
        Value::Array(self.cookie_params.clone())
    }

    pub fn with_cookie_params(&self, cookies: &Value) -> Result<ServerRequest, Thrown> {
        let Value::Array(cookies) = cookies else {
            return Err(user_type_error(
                "ServerRequest::withCookieParams",
                1,
                "cookies",
                "array",
                cookies,
            ));
        };
        let mut new = self.clone();
        new.cookie_params = cookies.clone();
        Ok(new)
    }

    pub fn get_query_params(&self) -> Value {
        Value::Array(self.query_params.clone())
    }

    pub fn with_query_params(&self, query: &Value) -> Result<ServerRequest, Thrown> {
        let Value::Array(query) = query else {
            return Err(user_type_error(
                "ServerRequest::withQueryParams",
                1,
                "query",
                "array",
                query,
            ));
        };
        let mut new = self.clone();
        new.query_params = query.clone();
        Ok(new)
    }

    pub fn get_parsed_body(&self) -> Value {
        self.parsed_body.clone()
    }

    pub fn with_parsed_body(&self, data: &Value) -> Result<ServerRequest, Thrown> {
        if !matches!(data, Value::Array(_) | Value::Object { .. } | Value::Null) {
            return Err(invalid(
                "First parameter to withParsedBody MUST be object, array or null",
            ));
        }
        let mut new = self.clone();
        new.parsed_body = data.clone();
        Ok(new)
    }

    pub fn get_attributes(&self) -> Value {
        Value::Array(self.attributes.clone())
    }

    pub fn get_attribute(&self, attribute: &Value, default: &Value) -> Result<Value, Thrown> {
        let Value::String(attr) = attribute else {
            return Err(invalid("Attribute name must be a string"));
        };
        match self.attributes.get(&key(attr)) {
            Some(v) => Ok(v.clone()),
            None => Ok(default.clone()),
        }
    }

    pub fn with_attribute(
        &self,
        attribute: &Value,
        value: &Value,
    ) -> Result<ServerRequest, Thrown> {
        let Value::String(attr) = attribute else {
            return Err(invalid("Attribute name must be a string"));
        };
        let mut new = self.clone();
        new.attributes.insert(key(attr), value.clone());
        Ok(new)
    }

    /// `withoutAttribute( $attribute )`; `None` is `$this`.
    pub fn without_attribute(&self, attribute: &Value) -> Result<Option<ServerRequest>, Thrown> {
        let Value::String(attr) = attribute else {
            return Err(invalid("Attribute name must be a string"));
        };
        let k = key(attr);
        if self.attributes.get(&k).is_none() {
            return Ok(None);
        }
        let mut new = self.clone();
        new.attributes.remove(&k);
        Ok(Some(new))
    }

    pub fn dump(&self) -> Value {
        let Value::Array(mut out) = self.message.dump() else {
            unreachable!()
        };
        out.insert(key(b"attributes"), Value::Array(self.attributes.clone()));
        out.insert(
            key(b"cookieParams"),
            Value::Array(self.cookie_params.clone()),
        );
        out.insert(key(b"parsedBody"), self.parsed_body.clone());
        out.insert(key(b"queryParams"), Value::Array(self.query_params.clone()));
        out.insert(
            key(b"serverParams"),
            Value::Array(self.server_params.clone()),
        );
        out.insert(
            key(b"uploadedFiles"),
            Value::Array(self.uploaded_files.clone()),
        );
        Value::Array(out)
    }
}

// ============================================================================
// Stream & StreamTrait & ZvalStream (anonymous@232)
// ============================================================================

/// The anonymous PHP stream wrapper registered in `Stream::openZvalStream()`.
#[derive(Clone, Debug)]
pub struct ZvalStream {
    pub data: Vec<u8>,
    pub position: usize,
}

impl ZvalStream {
    /// `anonymous@232::stream_open()`.
    pub fn stream_open(data: Vec<u8>) -> ZvalStream {
        ZvalStream { data, position: 0 }
    }

    /// `anonymous@232::stream_read( int $count ): string`.
    pub fn stream_read(&mut self, count: usize) -> Vec<u8> {
        if self.position >= self.data.len() || count == 0 {
            return Vec::new();
        }
        let end = self.position.saturating_add(count).min(self.data.len());
        let out = self.data[self.position..end].to_vec();
        self.position += out.len();
        out
    }

    /// `anonymous@232::stream_write( string $data ): int`.
    pub fn stream_write(&mut self, input: &[u8]) -> usize {
        // substr_replace($this->data, $data, $this->position, strlen($data))
        let start = self.position.min(self.data.len());
        let end = start.saturating_add(input.len()).min(self.data.len());
        let mut next = Vec::with_capacity(self.data.len() + input.len());
        next.extend_from_slice(&self.data[..start]);
        next.extend_from_slice(input);
        next.extend_from_slice(&self.data[end..]);
        self.data = next;
        self.position += input.len();
        input.len()
    }

    /// `anonymous@232::stream_tell(): int`.
    pub fn stream_tell(&self) -> usize {
        self.position
    }

    /// `anonymous@232::stream_eof(): bool`.
    pub fn stream_eof(&self) -> bool {
        self.data.len() <= self.position
    }

    /// `anonymous@232::stream_stat(): array`.
    pub fn stream_stat(&self) -> PhpArray {
        let mut out = PhpArray::new();
        out.insert(key(b"mode"), Value::Int(33206));
        out.insert(key(b"nlink"), Value::Int(1));
        out.insert(key(b"rdev"), Value::Int(-1));
        out.insert(key(b"size"), Value::Int(self.data.len() as i64));
        out.insert(key(b"blksize"), Value::Int(-1));
        out.insert(key(b"blocks"), Value::Int(-1));
        out
    }

    /// `anonymous@232::stream_seek( int $offset, int $whence ): bool`.
    pub fn stream_seek(&mut self, offset: i64, whence: i64) -> bool {
        let len = self.data.len() as i64;
        if whence == SEEK_SET && 0 <= offset && len >= offset {
            self.position = offset as usize;
            true
        } else if whence == SEEK_CUR && 0 <= offset {
            self.position = self.position.saturating_add(offset as usize);
            true
        } else if whence == SEEK_END && offset < 0 && len + offset >= 0 {
            self.position = (len + offset) as usize;
            true
        } else {
            false
        }
    }

    /// `anonymous@232::stream_set_option(): bool`.
    pub fn stream_set_option(&mut self) -> bool {
        true
    }

    /// `anonymous@232::stream_truncate( int $new_size ): bool`.
    pub fn stream_truncate(&mut self, new_size: i64) -> bool {
        if new_size != 0 {
            // PHP substr($this->data, 0, $new_size)
            let len = self.data.len() as i64;
            let keep = if new_size > 0 {
                new_size.min(len) as usize
            } else {
                (len + new_size).max(0) as usize
            };
            self.data.truncate(keep);
            if new_size < 0 {
                // min($this->position, $new_size) in PHP sets position to negative; keep i64-safe
                self.position = 0;
            } else {
                self.position = self.position.min(new_size as usize);
            }
        } else {
            self.data.clear();
            self.position = 0;
        }
        true
    }
}

fn mode_readable(mode: &str) -> bool {
    matches!(
        mode,
        "r" | "w+"
            | "r+"
            | "x+"
            | "c+"
            | "rb"
            | "w+b"
            | "r+b"
            | "x+b"
            | "c+b"
            | "rt"
            | "w+t"
            | "r+t"
            | "x+t"
            | "c+t"
            | "a+"
    )
}

fn mode_writable(mode: &str) -> bool {
    matches!(
        mode,
        "w" | "w+"
            | "rw"
            | "r+"
            | "x+"
            | "c+"
            | "wb"
            | "w+b"
            | "r+b"
            | "x+b"
            | "c+b"
            | "w+t"
            | "r+t"
            | "x+t"
            | "c+t"
            | "a"
            | "a+"
    )
}

#[derive(Debug)]
pub enum StreamBacking {
    Memory {
        data: Vec<u8>,
        pos: i64,
        eof: bool,
    },
    Zval {
        inner: ZvalStream,
        read_buf: Vec<u8>,
        read_pos: usize,
    },
    File {
        file: File,
        mode: String,
        uri: String,
        eof: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CachedUri {
    Unset,
    Set(Vec<u8>),
    False,
}

/// `Nyholm\Psr7\Stream` (with `StreamTrait`).
#[derive(Debug)]
pub struct PsrStream {
    pub id: u64,
    pub backing: Option<StreamBacking>,
    pub seekable: bool,
    pub readable: bool,
    pub writable: bool,
    pub uri: CachedUri,
    pub size: Option<i64>,
}

impl PsrStream {
    /// `Stream::__construct( $body )` on an already-opened backing.
    pub fn from_backing(backing: StreamBacking) -> PsrStream {
        let (seekable, readable, writable) = match &backing {
            StreamBacking::Memory { .. } => (true, true, true),
            StreamBacking::Zval { .. } => (true, true, true),
            StreamBacking::File { mode, .. } => (true, mode_readable(mode), mode_writable(mode)),
        };
        PsrStream {
            id: next_stream_id(),
            backing: Some(backing),
            seekable,
            readable,
            writable,
            uri: CachedUri::Unset,
            size: None,
        }
    }

    /// `Stream::__construct( $body )` when `$body` is not a resource.
    pub fn construct_non_resource() -> Thrown {
        invalid("First argument to Stream::__construct() must be resource")
    }

    /// `Stream::openZvalStream( string $body )`.
    pub fn open_zval_stream(body: Vec<u8>) -> PsrStream {
        Self::from_backing(StreamBacking::Zval {
            inner: ZvalStream::stream_open(body),
            read_buf: Vec::new(),
            read_pos: 0,
        })
    }

    /// `Stream::create( $body = '' )` for string/non-stream inputs.
    pub fn create_from_string(body: &[u8]) -> PsrStream {
        if body.len() >= 200_000 {
            Self::open_zval_stream(body.to_vec())
        } else {
            Self::from_backing(StreamBacking::Memory {
                data: body.to_vec(),
                pos: 0,
                eof: false,
            })
        }
    }

    /// `Stream::create( $body )` error for invalid type.
    pub fn create_invalid_arg() -> Thrown {
        invalid("First argument to Stream::create() must be a string, resource or StreamInterface")
    }

    /// `Stream::create()` from a file opened with PHP `fopen($filename, $mode)`.
    pub fn from_file(path: &Path, mode: &str) -> Result<PsrStream, std::io::Error> {
        let clean_mode: String = mode.chars().filter(|&c| c != 'b' && c != 't').collect();
        let mut opts = OpenOptions::new();
        match clean_mode.as_str() {
            "r" => {
                opts.read(true);
            }
            "r+" => {
                opts.read(true).write(true);
            }
            "w" => {
                opts.write(true).create(true).truncate(true);
            }
            "w+" => {
                opts.read(true).write(true).create(true).truncate(true);
            }
            "a" => {
                opts.write(true).create(true).append(true);
            }
            "a+" => {
                opts.read(true).write(true).create(true).append(true);
            }
            "x" => {
                opts.write(true).create_new(true);
            }
            "x+" => {
                opts.read(true).write(true).create_new(true);
            }
            "c" => {
                opts.write(true).create(true);
            }
            "c+" => {
                opts.read(true).write(true).create(true);
            }
            _ => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "invalid mode",
                ));
            }
        }
        let file = opts.open(path)?;
        Ok(Self::from_backing(StreamBacking::File {
            file,
            mode: mode.to_owned(),
            uri: path.to_string_lossy().into_owned(),
            eof: false,
        }))
    }

    /// `Stream::__destruct()`.
    pub fn destruct(&mut self) {
        self.close();
    }

    /// `Stream::close()`.
    pub fn close(&mut self) {
        if self.backing.is_some() {
            let _ = self.detach();
        }
    }

    /// `Stream::detach()`: returns whether a stream was attached (in PHP, the resource or `null`).
    pub fn detach(&mut self) -> Option<StreamBacking> {
        let prev = self.backing.take()?;
        self.size = None;
        self.uri = CachedUri::Unset;
        self.readable = false;
        self.writable = false;
        self.seekable = false;
        Some(prev)
    }

    /// Private `Stream::getUri()`.
    pub fn get_uri(&mut self) -> Value {
        if self.uri != CachedUri::False {
            match self.get_metadata(&Value::String(b"uri".to_vec())) {
                Ok(Value::String(u)) => self.uri = CachedUri::Set(u),
                _ => self.uri = CachedUri::False,
            }
        }
        match &self.uri {
            CachedUri::Set(u) => Value::String(u.clone()),
            CachedUri::False | CachedUri::Unset => Value::Bool(false),
        }
    }

    /// `Stream::getSize(): ?int`.
    pub fn get_size(&mut self) -> Option<i64> {
        if self.size.is_some() {
            return self.size;
        }
        self.backing.as_ref()?;
        let _ = self.get_uri();
        let size = match self.backing.as_ref()? {
            StreamBacking::Memory { data, .. } => Some(data.len() as i64),
            StreamBacking::Zval { inner, .. } => Some(inner.data.len() as i64),
            StreamBacking::File { file, .. } => file.metadata().ok().map(|m| m.len() as i64),
        };
        if let Some(s) = size {
            self.size = Some(s);
        }
        size
    }

    /// `Stream::tell(): int`.
    pub fn tell(&mut self) -> Result<i64, Thrown> {
        let Some(backing) = self.backing.as_mut() else {
            return Err(runtime("Stream is detached"));
        };
        match backing {
            StreamBacking::Memory { pos, .. } => {
                if *pos < 0 {
                    Err(runtime("Unable to determine stream position: "))
                } else {
                    Ok(*pos)
                }
            }
            StreamBacking::Zval {
                inner,
                read_buf,
                read_pos,
            } => {
                let unread = read_buf.len().saturating_sub(*read_pos);
                Ok(inner.stream_tell().saturating_sub(unread) as i64)
            }
            StreamBacking::File { file, .. } => file
                .stream_position()
                .map(|p| p as i64)
                .map_err(|e| runtime(format!("Unable to determine stream position: {e}"))),
        }
    }

    /// `Stream::eof(): bool`.
    pub fn eof(&self) -> bool {
        let Some(backing) = self.backing.as_ref() else {
            return true;
        };
        match backing {
            StreamBacking::Memory { eof, .. } => *eof,
            StreamBacking::Zval {
                inner,
                read_buf,
                read_pos,
            } => {
                if *read_pos < read_buf.len() {
                    false
                } else {
                    inner.stream_eof()
                }
            }
            StreamBacking::File { eof, .. } => *eof,
        }
    }

    /// `Stream::isSeekable(): bool`.
    pub fn is_seekable(&self) -> bool {
        self.seekable
    }

    /// `Stream::seek( $offset, $whence = SEEK_SET ): void`.
    pub fn seek(&mut self, offset: &Value, whence: &Value) -> Result<(), Thrown> {
        if self.backing.is_none() {
            return Err(runtime("Stream is detached"));
        }
        if !self.seekable {
            return Err(runtime("Stream is not seekable"));
        }
        let offset = strict_int("fseek", 2, "offset", offset)?;
        let whence = strict_int("fseek", 3, "whence", whence)?;
        let fail = || {
            Err(runtime(format!(
                "Unable to seek to stream position \"{offset}\" with whence {whence}"
            )))
        };
        let Some(backing) = self.backing.as_mut() else {
            return Err(runtime("Stream is detached"));
        };
        match backing {
            StreamBacking::Memory { data, pos, eof } => {
                let target = match whence {
                    SEEK_SET => offset,
                    SEEK_CUR => pos.saturating_add(offset),
                    SEEK_END => (data.len() as i64).saturating_add(offset),
                    _ => return fail(),
                };
                if target < 0 {
                    // PHP's php_stream_memory_seek leaves ms->fpos = -1 on negative seek.
                    *pos = -1;
                    return fail();
                }
                *pos = target;
                *eof = false;
                Ok(())
            }
            StreamBacking::Zval {
                inner,
                read_buf,
                read_pos,
            } => {
                let unread = read_buf.len().saturating_sub(*read_pos) as i64;
                // PHP's _php_stream_seek fast-path: SEEK_CUR within unread read_buf advances
                // read_pos without discarding the buffer.
                if whence == SEEK_CUR && offset >= 0 && offset <= unread {
                    *read_pos += offset as usize;
                    return Ok(());
                }
                let logical_pos = (inner.position as i64).saturating_sub(unread);
                read_buf.clear();
                *read_pos = 0;
                // PHP's _php_stream_seek converts SEEK_CUR to SEEK_SET(logical_pos + offset)
                // before invoking user-space stream_seek().
                let (eff_offset, eff_whence) = if whence == SEEK_CUR {
                    (logical_pos.saturating_add(offset), SEEK_SET)
                } else {
                    (offset, whence)
                };
                if inner.stream_seek(eff_offset, eff_whence) {
                    Ok(())
                } else {
                    fail()
                }
            }
            StreamBacking::File { file, eof, .. } => {
                let sf = match whence {
                    SEEK_SET if offset >= 0 => SeekFrom::Start(offset as u64),
                    SEEK_CUR => SeekFrom::Current(offset),
                    SEEK_END => SeekFrom::End(offset),
                    _ => return fail(),
                };
                match file.seek(sf) {
                    Ok(_) => {
                        *eof = false;
                        Ok(())
                    }
                    Err(_) => fail(),
                }
            }
        }
    }

    /// `Stream::rewind(): void`.
    pub fn rewind(&mut self) -> Result<(), Thrown> {
        self.seek(&Value::Int(0), &Value::Int(SEEK_SET))
    }

    /// `Stream::isWritable(): bool`.
    pub fn is_writable(&self) -> bool {
        self.writable
    }

    /// `Stream::write( $string ): int`.
    pub fn write(&mut self, string: &Value) -> Result<i64, Thrown> {
        if self.backing.is_none() {
            return Err(runtime("Stream is detached"));
        }
        if !self.writable {
            return Err(runtime("Cannot write to a non-writable stream"));
        }
        self.size = None;
        let data = strict_string("fwrite", 2, "data", string)?;
        let Some(backing) = self.backing.as_mut() else {
            return Err(runtime("Stream is detached"));
        };
        match backing {
            StreamBacking::Memory {
                data: buf,
                pos,
                eof: _,
            } => {
                let p = (*pos).max(0) as usize;
                if p > buf.len() {
                    buf.resize(p, 0);
                }
                let end = p + data.len();
                if end > buf.len() {
                    buf.resize(end, 0);
                }
                buf[p..end].copy_from_slice(&data);
                *pos += data.len() as i64;
                Ok(data.len() as i64)
            }
            StreamBacking::Zval {
                inner,
                read_buf,
                read_pos,
            } => {
                let unread = read_buf.len().saturating_sub(*read_pos);
                if unread > 0 {
                    let logical_pos = inner.position.saturating_sub(unread) as i64;
                    read_buf.clear();
                    *read_pos = 0;
                    let _ = inner.stream_seek(logical_pos, SEEK_SET);
                }
                Ok(inner.stream_write(&data) as i64)
            }
            StreamBacking::File { file, .. } => file
                .write(&data)
                .map(|n| n as i64)
                .map_err(|e| runtime(format!("Unable to write to stream: {e}"))),
        }
    }

    /// `Stream::isReadable(): bool`.
    pub fn is_readable(&self) -> bool {
        self.readable
    }

    /// `Stream::read( $length ): string`.
    pub fn read(&mut self, length: &Value) -> Result<Vec<u8>, Thrown> {
        if self.backing.is_none() {
            return Err(runtime("Stream is detached"));
        }
        if !self.readable {
            return Err(runtime("Cannot read from non-readable stream"));
        }
        let len = strict_int("fread", 2, "length", length)?;
        if len <= 0 {
            return Err(value_error(
                "fread(): Argument #2 ($length) must be greater than 0",
            ));
        }
        let count = len as usize;
        let Some(backing) = self.backing.as_mut() else {
            return Err(runtime("Stream is detached"));
        };
        match backing {
            StreamBacking::Memory { data, pos, eof } => {
                let p = (*pos).max(0) as usize;
                if p >= data.len() {
                    *eof = true;
                    return Ok(Vec::new());
                }
                let avail = data.len() - p;
                let take = count.min(avail);
                let out = data[p..p + take].to_vec();
                *pos += take as i64;
                if count > avail {
                    *eof = true;
                }
                Ok(out)
            }
            StreamBacking::Zval {
                inner,
                read_buf,
                read_pos,
            } => {
                let mut out = Vec::new();
                while out.len() < count {
                    if *read_pos >= read_buf.len() {
                        read_buf.clear();
                        *read_pos = 0;
                        let chunk = inner.stream_read(8192);
                        if chunk.is_empty() {
                            break;
                        }
                        *read_buf = chunk;
                    }
                    let avail = read_buf.len() - *read_pos;
                    let need = count - out.len();
                    let take = avail.min(need);
                    out.extend_from_slice(&read_buf[*read_pos..*read_pos + take]);
                    *read_pos += take;
                    if out.len() >= 8192 {
                        break;
                    }
                }
                Ok(out)
            }
            StreamBacking::File { file, eof, .. } => {
                let mut buf = vec![0u8; count.min(8192)];
                let n = file
                    .read(&mut buf)
                    .map_err(|e| runtime(format!("Unable to read from stream: {e}")))?;
                buf.truncate(n);
                if n < count.min(8192) {
                    *eof = true;
                }
                Ok(buf)
            }
        }
    }

    /// `Stream::getContents(): string`.
    pub fn get_contents(&mut self) -> Result<Vec<u8>, Thrown> {
        let Some(backing) = self.backing.as_mut() else {
            return Err(runtime("Stream is detached"));
        };
        match backing {
            StreamBacking::Memory { data, pos, eof } => {
                let p = (*pos).max(0) as usize;
                let out = if p >= data.len() {
                    Vec::new()
                } else {
                    let s = data[p..].to_vec();
                    *pos = data.len() as i64;
                    s
                };
                *eof = true;
                Ok(out)
            }
            StreamBacking::Zval {
                inner,
                read_buf,
                read_pos,
            } => {
                let mut out = Vec::new();
                if *read_pos < read_buf.len() {
                    out.extend_from_slice(&read_buf[*read_pos..]);
                    read_buf.clear();
                    *read_pos = 0;
                }
                if inner.position < inner.data.len() {
                    out.extend_from_slice(&inner.data[inner.position..]);
                    inner.position = inner.data.len();
                }
                Ok(out)
            }
            StreamBacking::File { file, eof, .. } => {
                if !self.readable {
                    return Err(runtime(
                        "Unable to read stream contents: stream_get_contents(): Read of 8192 bytes failed with errno=9 Bad file descriptor",
                    ));
                }
                let mut buf = Vec::new();
                file.read_to_end(&mut buf)
                    .map_err(|e| runtime(format!("Unable to read stream contents: {e}")))?;
                *eof = true;
                Ok(buf)
            }
        }
    }

    /// `Stream::getMetadata( $key = null )`.
    pub fn get_metadata(&self, key_arg: &Value) -> Result<Value, Thrown> {
        if !matches!(key_arg, Value::Null | Value::String(_)) {
            return Err(invalid("Metadata key must be a string"));
        }
        let Some(backing) = self.backing.as_ref() else {
            return if key_arg.to_bool() {
                Ok(Value::Null)
            } else {
                Ok(Value::Array(PhpArray::new()))
            };
        };
        let mut meta = PhpArray::new();
        meta.insert(key(b"timed_out"), Value::Bool(false));
        meta.insert(key(b"blocked"), Value::Bool(true));
        meta.insert(key(b"eof"), Value::Bool(self.eof()));
        match backing {
            StreamBacking::Memory { .. } => {
                meta.insert(key(b"wrapper_type"), Value::String(b"PHP".to_vec()));
                meta.insert(key(b"stream_type"), Value::String(b"MEMORY".to_vec()));
                meta.insert(key(b"mode"), Value::String(b"w+b".to_vec()));
                meta.insert(key(b"unread_bytes"), Value::Int(0));
                meta.insert(key(b"seekable"), Value::Bool(true));
                meta.insert(key(b"uri"), Value::String(b"php://memory".to_vec()));
            }
            StreamBacking::Zval {
                read_buf, read_pos, ..
            } => {
                meta.insert(key(b"wrapper_type"), Value::String(b"user-space".to_vec()));
                meta.insert(key(b"stream_type"), Value::String(b"user-space".to_vec()));
                meta.insert(key(b"mode"), Value::String(b"r+".to_vec()));
                meta.insert(
                    key(b"unread_bytes"),
                    Value::Int(read_buf.len().saturating_sub(*read_pos) as i64),
                );
                meta.insert(key(b"seekable"), Value::Bool(true));
                meta.insert(key(b"uri"), Value::String(b"Nyholm-Psr7-Zval://".to_vec()));
            }
            StreamBacking::File { mode, uri, .. } => {
                meta.insert(key(b"wrapper_type"), Value::String(b"plainfile".to_vec()));
                meta.insert(key(b"stream_type"), Value::String(b"STDIO".to_vec()));
                meta.insert(key(b"mode"), Value::String(mode.as_bytes().to_vec()));
                meta.insert(key(b"unread_bytes"), Value::Int(0));
                meta.insert(key(b"seekable"), Value::Bool(true));
                meta.insert(key(b"uri"), Value::String(uri.as_bytes().to_vec()));
            }
        }
        match key_arg {
            Value::Null => Ok(Value::Array(meta)),
            Value::String(k) => Ok(meta.get(&key(k)).cloned().unwrap_or(Value::Null)),
            _ => unreachable!(),
        }
    }

    /// `StreamTrait::__toString(): string`.
    pub fn to_string_value(&mut self) -> Result<Vec<u8>, Thrown> {
        if self.is_seekable() {
            self.seek(&Value::Int(0), &Value::Int(SEEK_SET))?;
        }
        self.get_contents()
    }

    /// Snapshot of non-environment-dependent stream state for golden verification.
    pub fn dump(&self) -> Value {
        let mut out = PhpArray::new();
        out.insert(key(b"attached"), Value::Bool(self.backing.is_some()));
        out.insert(key(b"seekable"), Value::Bool(self.seekable));
        out.insert(key(b"readable"), Value::Bool(self.readable));
        out.insert(key(b"writable"), Value::Bool(self.writable));
        out.insert(key(b"size"), self.size.map_or(Value::Null, Value::Int));
        out.insert(key(b"eof"), Value::Bool(self.eof()));
        let pos = match &self.backing {
            Some(StreamBacking::Memory { pos, .. }) => {
                if *pos < 0 {
                    Value::Bool(false)
                } else {
                    Value::Int(*pos)
                }
            }
            Some(StreamBacking::Zval {
                inner,
                read_buf,
                read_pos,
            }) => {
                let unread = read_buf.len().saturating_sub(*read_pos);
                Value::Int(inner.position.saturating_sub(unread) as i64)
            }
            Some(StreamBacking::File { file, .. }) => file
                .try_clone()
                .ok()
                .and_then(|mut f| f.stream_position().ok())
                .map_or(Value::Null, |p| Value::Int(p as i64)),
            None => Value::Null,
        };
        out.insert(key(b"pos"), pos);
        Value::Array(out)
    }

    /// Extract a `StreamHandle` (for attaching to `Request`/`Response`).
    pub fn to_handle(&mut self) -> StreamHandle {
        let content = self.to_string_value().unwrap_or_default();
        StreamHandle {
            id: self.id,
            content,
        }
    }
}

// ============================================================================
// UploadedFile
// ============================================================================

fn valid_upload_error(code: i64) -> bool {
    matches!(code, 0 | 1 | 2 | 3 | 4 | 6 | 7 | 8)
}

/// `Nyholm\Psr7\UploadedFile`.
#[derive(Debug)]
pub struct UploadedFile {
    pub client_filename: Option<Vec<u8>>,
    pub client_media_type: Option<Vec<u8>>,
    pub error: i64,
    pub file: Option<PathBuf>,
    pub moved: bool,
    pub size: i64,
    pub stream: Option<PsrStream>,
}

/// Input variant for `$streamOrFile` in `UploadedFile::__construct`.
pub enum UploadSource {
    Value(Value),
    Stream(PsrStream),
    FilePath(PathBuf),
}

impl UploadedFile {
    /// `new UploadedFile( $streamOrFile, $size, $errorStatus, $clientFilename, $clientMediaType )`.
    pub fn new(
        source: UploadSource,
        size: &Value,
        error_status: &Value,
        client_filename: &Value,
        client_media_type: &Value,
    ) -> Result<UploadedFile, Thrown> {
        let Value::Int(err) = error_status else {
            return Err(invalid(
                "Upload file error status must be an integer value and one of the \"UPLOAD_ERR_*\" constants",
            ));
        };
        if !valid_upload_error(*err) {
            return Err(invalid(
                "Upload file error status must be an integer value and one of the \"UPLOAD_ERR_*\" constants",
            ));
        }
        let Value::Int(sz) = size else {
            return Err(invalid("Upload file size must be an integer"));
        };
        let filename = match client_filename {
            Value::Null => None,
            Value::String(s) => Some(s.clone()),
            _ => {
                return Err(invalid(
                    "Upload file client filename must be a string or null",
                ));
            }
        };
        let media_type = match client_media_type {
            Value::Null => None,
            Value::String(s) => Some(s.clone()),
            _ => {
                return Err(invalid(
                    "Upload file client media type must be a string or null",
                ));
            }
        };
        let mut out = UploadedFile {
            client_filename: filename,
            client_media_type: media_type,
            error: *err,
            file: None,
            moved: false,
            size: *sz,
            stream: None,
        };
        if out.error == UPLOAD_ERR_OK {
            match source {
                UploadSource::Stream(s) => out.stream = Some(s),
                UploadSource::FilePath(p) if !p.as_os_str().is_empty() => out.file = Some(p),
                UploadSource::Value(Value::String(s)) if !s.is_empty() => {
                    out.file = Some(PathBuf::from(String::from_utf8_lossy(&s).into_owned()));
                }
                _ => {
                    return Err(invalid("Invalid stream or file provided for UploadedFile"));
                }
            }
        }
        Ok(out)
    }

    /// Private `UploadedFile::validateActive()`.
    pub fn validate_active(&self) -> Result<(), Thrown> {
        if self.error != UPLOAD_ERR_OK {
            return Err(runtime("Cannot retrieve stream due to upload error"));
        }
        if self.moved {
            return Err(runtime(
                "Cannot retrieve stream after it has already been moved",
            ));
        }
        Ok(())
    }

    /// `UploadedFile::getStream(): StreamInterface`.
    pub fn get_stream(&mut self) -> Result<PsrStream, Thrown> {
        self.validate_active()?;
        if let Some(stream) = self.stream.as_mut() {
            // Return a snapshot clone of the in-memory stream content for verification.
            let content = stream.to_string_value()?;
            return Ok(PsrStream::create_from_string(&content));
        }
        let path = self.file.as_ref().expect("file set when stream is none");
        PsrStream::from_file(path, "r").map_err(|e| {
            runtime(format!(
                "The file \"{}\" cannot be opened: fopen({}): Failed to open stream: {}",
                path.display(),
                path.display(),
                io_error_message(&e)
            ))
        })
    }

    /// `UploadedFile::moveTo( $targetPath ): void`.
    pub fn move_to(&mut self, target_path: &Value) -> Result<(), Thrown> {
        self.validate_active()?;
        let target = match target_path {
            Value::String(s) if !s.is_empty() => {
                PathBuf::from(String::from_utf8_lossy(s).into_owned())
            }
            _ => {
                return Err(invalid(
                    "Invalid path provided for move operation; must be a non-empty string",
                ));
            }
        };
        if let Some(src) = &self.file {
            match std::fs::rename(src, &target) {
                Ok(()) => {
                    self.moved = true;
                    Ok(())
                }
                Err(e) => {
                    self.moved = false;
                    Err(runtime(format!(
                        "Uploaded file could not be moved to \"{}\": {}",
                        target.display(),
                        io_error_message(&e)
                    )))
                }
            }
        } else {
            let stream = self.stream.as_mut().expect("stream set");
            if stream.is_seekable() {
                stream.rewind()?;
            }
            let mut dest = File::create(&target).map_err(|e| {
                runtime(format!(
                    "The file \"{}\" cannot be opened: fopen({}): Failed to open stream: {}",
                    target.display(),
                    target.display(),
                    io_error_message(&e)
                ))
            })?;
            let data = stream.get_contents()?;
            dest.write_all(&data)
                .map_err(|e| runtime(format!("Unable to write to stream: {e}")))?;
            self.moved = true;
            Ok(())
        }
    }

    pub fn get_size(&self) -> i64 {
        self.size
    }

    pub fn get_error(&self) -> i64 {
        self.error
    }

    pub fn get_client_filename(&self) -> Value {
        self.client_filename
            .clone()
            .map_or(Value::Null, Value::String)
    }

    pub fn get_client_media_type(&self) -> Value {
        self.client_media_type
            .clone()
            .map_or(Value::Null, Value::String)
    }

    pub fn dump(&self) -> Value {
        let mut out = PhpArray::new();
        out.insert(key(b"error"), Value::Int(self.error));
        out.insert(key(b"size"), Value::Int(self.size));
        out.insert(key(b"moved"), Value::Bool(self.moved));
        out.insert(key(b"hasFile"), Value::Bool(self.file.is_some()));
        out.insert(key(b"hasStream"), Value::Bool(self.stream.is_some()));
        out.insert(key(b"clientFilename"), self.get_client_filename());
        out.insert(key(b"clientMediaType"), self.get_client_media_type());
        Value::Array(out)
    }
}

fn io_error_message(err: &std::io::Error) -> &'static str {
    match err.kind() {
        std::io::ErrorKind::NotFound => "No such file or directory",
        std::io::ErrorKind::PermissionDenied => "Permission denied",
        std::io::ErrorKind::AlreadyExists => "File exists",
        std::io::ErrorKind::IsADirectory => "Is a directory",
        _ => "I/O error",
    }
}

// ============================================================================
// Factory\Psr17Factory
// ============================================================================

/// `Nyholm\Psr7\Factory\Psr17Factory`.
pub struct Psr17Factory;

impl Psr17Factory {
    /// `createRequest( string $method, $uri ): RequestInterface`.
    pub fn create_request(args: &[Value]) -> Result<Message, Thrown> {
        let method = user_string(
            "Factory\\Psr17Factory::createRequest",
            1,
            "method",
            args.first().unwrap_or(&Value::Null),
        )?;
        let uri_arg = args.get(1).cloned().unwrap_or(Value::Null);
        Message::new_request(&[Value::String(method), uri_arg])
    }

    /// `createResponse( int $code = 200, string $reasonPhrase = '' ): ResponseInterface`.
    pub fn create_response(args: &[Value]) -> Result<Message, Thrown> {
        let code = match args.first() {
            None => 200,
            Some(v) => user_int("Factory\\Psr17Factory::createResponse", 1, "code", v)?,
        };
        let reason = if args.len() < 2 {
            Value::Null
        } else {
            let s = user_string(
                "Factory\\Psr17Factory::createResponse",
                2,
                "reasonPhrase",
                &args[1],
            )?;
            Value::String(s)
        };
        Message::new_response(&[
            Value::Int(code),
            Value::Array(PhpArray::new()),
            Value::Null,
            Value::String(b"1.1".to_vec()),
            reason,
        ])
    }

    /// `createStream( string $content = '' ): StreamInterface`.
    pub fn create_stream(args: &[Value]) -> Result<PsrStream, Thrown> {
        let content = match args.first() {
            None => Vec::new(),
            Some(v) => user_string("Factory\\Psr17Factory::createStream", 1, "content", v)?,
        };
        Ok(PsrStream::create_from_string(&content))
    }

    /// `createStreamFromFile( string $filename, string $mode = 'r' ): StreamInterface`.
    pub fn create_stream_from_file(args: &[Value]) -> Result<PsrStream, Thrown> {
        let filename_bytes = user_string(
            "Factory\\Psr17Factory::createStreamFromFile",
            1,
            "filename",
            args.first().unwrap_or(&Value::Null),
        )?;
        let mode_bytes = match args.get(1) {
            None => b"r".to_vec(),
            Some(v) => user_string("Factory\\Psr17Factory::createStreamFromFile", 2, "mode", v)?,
        };
        let filename = String::from_utf8_lossy(&filename_bytes).into_owned();
        let mode = String::from_utf8_lossy(&mode_bytes).into_owned();
        if filename.is_empty() {
            return Err(runtime("Path cannot be empty"));
        }
        let first_ok = mode
            .as_bytes()
            .first()
            .is_some_and(|b| matches!(b, b'r' | b'w' | b'a' | b'x' | b'c'));
        if !first_ok {
            return Err(invalid(format!("The mode \"{mode}\" is invalid.")));
        }
        match PsrStream::from_file(Path::new(&filename), &mode) {
            Ok(s) => Ok(s),
            Err(e) => Err(runtime(format!(
                "The file \"{filename}\" cannot be opened: fopen({filename}): Failed to open stream: {}",
                io_error_message(&e)
            ))),
        }
    }

    /// `createStreamFromResource( $resource ): StreamInterface`.
    /// Delegates directly to `Stream::create( $resource )`, which also accepts strings and streams.
    pub fn create_stream_from_resource(
        backing: Option<StreamBacking>,
        fallback: &Value,
    ) -> Result<PsrStream, Thrown> {
        if let Some(b) = backing {
            return Ok(PsrStream::from_backing(b));
        }
        match fallback {
            Value::String(s) => Ok(PsrStream::create_from_string(s)),
            _ => Err(PsrStream::create_invalid_arg()),
        }
    }

    /// `createUploadedFile( StreamInterface $stream, ?int $size = null, int $error = UPLOAD_ERR_OK, ?string $clientFilename = null, ?string $clientMediaType = null )`.
    pub fn create_uploaded_file(
        stream: Result<PsrStream, &Value>,
        args: &[Value],
    ) -> Result<UploadedFile, Thrown> {
        let mut stream = match stream {
            Ok(s) => s,
            Err(other) => {
                return Err(Thrown {
                    class: "TypeError",
                    message: format!(
                        "{NS}Factory\\Psr17Factory::createUploadedFile(): Argument #1 ($stream) must be of type {MESSAGE_INTERFACE}StreamInterface, {} given",
                        zend_type(other)
                    ),
                });
            }
        };
        let size_arg = match args.first() {
            None => None,
            Some(v) => {
                user_nullable_int("Factory\\Psr17Factory::createUploadedFile", 2, "size", v)?
            }
        };
        let error = match args.get(1) {
            None => UPLOAD_ERR_OK,
            Some(v) => user_int("Factory\\Psr17Factory::createUploadedFile", 3, "error", v)?,
        };
        let client_filename = match args.get(2) {
            None | Some(Value::Null) => Value::Null,
            Some(v) => Value::String(user_nullable_string(
                "Factory\\Psr17Factory::createUploadedFile",
                4,
                "clientFilename",
                v,
            )?),
        };
        let client_media_type = match args.get(3) {
            None | Some(Value::Null) => Value::Null,
            Some(v) => Value::String(user_nullable_string(
                "Factory\\Psr17Factory::createUploadedFile",
                5,
                "clientMediaType",
                v,
            )?),
        };
        let resolved_size = match size_arg {
            Some(s) => Value::Int(s),
            None => stream.get_size().map_or(Value::Null, Value::Int),
        };
        UploadedFile::new(
            UploadSource::Stream(stream),
            &resolved_size,
            &Value::Int(error),
            &client_filename,
            &client_media_type,
        )
    }

    /// `createUri( string $uri = '' ): UriInterface`.
    pub fn create_uri(args: &[Value]) -> Result<Uri, Thrown> {
        let uri_bytes = match args.first() {
            None => Vec::new(),
            Some(v) => user_string("Factory\\Psr17Factory::createUri", 1, "uri", v)?,
        };
        Uri::new(Some(&Value::String(uri_bytes)))
    }

    /// `createServerRequest( string $method, $uri, array $serverParams = [] ): ServerRequestInterface`.
    pub fn create_server_request(args: &[Value]) -> Result<ServerRequest, Thrown> {
        let method = user_string(
            "Factory\\Psr17Factory::createServerRequest",
            1,
            "method",
            args.first().unwrap_or(&Value::Null),
        )?;
        let server_params = match args.get(2) {
            None => Value::Array(PhpArray::new()),
            Some(a @ Value::Array(_)) => a.clone(),
            Some(other) => {
                return Err(user_type_error(
                    "Factory\\Psr17Factory::createServerRequest",
                    3,
                    "serverParams",
                    "array",
                    other,
                ));
            }
        };
        let uri_arg = args.get(1).cloned().unwrap_or(Value::Null);
        ServerRequest::new(&[
            Value::String(method),
            uri_arg,
            Value::Array(PhpArray::new()),
            Value::Null,
            Value::String(b"1.1".to_vec()),
            server_params,
        ])
    }
}
