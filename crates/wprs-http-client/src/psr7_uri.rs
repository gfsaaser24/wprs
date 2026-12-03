//! `Nyholm\Psr7\Uri` (wp-includes/php-ai-client/third-party): an immutable
//! PSR-7 URI built on PHP's `parse_url()`.
use crate::requests::{Thrown, zend_type};
use wprs_formatting::url_parse::php_parse_url;
use wprs_php::{Key, PhpArray, Value};

const CLASS: &str = "WordPress\\AiClientDependencies\\Nyholm\\Psr7\\Uri";

fn invalid(message: impl Into<String>) -> Thrown {
    Thrown {
        class: "InvalidArgumentException",
        message: message.into(),
    }
}

fn lower(bytes: &[u8]) -> Vec<u8> {
    bytes.to_ascii_lowercase()
}

/// `rawurlencode()` of every byte except `a-zA-Z0-9-_.~`.
fn rawurlencode(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    for &b in bytes {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b);
        } else {
            out.extend(format!("%{b:02X}").bytes());
        }
    }
    out
}

fn unreserved_or_sub_delim(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(
            b,
            b'_' | b'-'
                | b'.'
                | b'~'
                | b'!'
                | b'$'
                | b'&'
                | b'\''
                | b'('
                | b')'
                | b'*'
                | b'+'
                | b','
                | b';'
                | b'='
        )
}

/// `preg_replace_callback( '/(?:[^unreserved sub-delims %:@\/]++|%(?![A-Fa-f0-9]{2}))/' ... )`, with
/// `?` also allowed for the query and fragment.
fn filter_path_like(input: &[u8], allow_query: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        let b = input[i];
        let allowed = unreserved_or_sub_delim(b)
            || matches!(b, b':' | b'@' | b'/')
            || (allow_query && b == b'?');
        if allowed {
            out.push(b);
        } else if b == b'%'
            && input.get(i + 1).is_some_and(u8::is_ascii_hexdigit)
            && input.get(i + 2).is_some_and(u8::is_ascii_hexdigit)
        {
            out.push(b'%');
        } else {
            out.extend(rawurlencode(&[b]));
        }
        i += 1;
    }
    out
}

/// `preg_replace_callback( '/[:\/\?#\[\]@!\$&\'\(\)\*\+,;=]++/', rawurlencode, $part )`.
fn encode_delims(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    for &b in input {
        if matches!(
            b,
            b':' | b'/'
                | b'?'
                | b'#'
                | b'['
                | b']'
                | b'@'
                | b'!'
                | b'$'
                | b'&'
                | b'\''
                | b'('
                | b')'
                | b'*'
                | b'+'
                | b','
                | b';'
                | b'='
        ) {
            out.extend(rawurlencode(&[b]));
        } else {
            out.push(b);
        }
    }
    out
}

fn is_non_standard_port(scheme: &[u8], port: i64) -> bool {
    match scheme {
        b"http" => port != 80,
        b"https" => port != 443,
        _ => true,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Uri {
    pub scheme: Vec<u8>,
    pub user_info: Vec<u8>,
    pub host: Vec<u8>,
    pub port: Option<i64>,
    pub path: Vec<u8>,
    pub query: Vec<u8>,
    pub fragment: Vec<u8>,
}

fn user_string(
    function: &str,
    position: usize,
    name: &str,
    value: &Value,
) -> Result<Vec<u8>, Thrown> {
    match value {
        Value::Null | Value::Array(_) | Value::Object { .. } => Err(Thrown {
            class: "TypeError",
            message: format!(
                "{CLASS}::{function}(): Argument #{position} (${name}) must be of type string, {} given",
                zend_type(value)
            ),
        }),
        other => Ok(other.to_string_bytes()),
    }
}

fn user_int(function: &str, position: usize, name: &str, value: &Value) -> Result<i64, Thrown> {
    let fail = || Thrown {
        class: "TypeError",
        message: format!(
            "{CLASS}::{function}(): Argument #{position} (${name}) must be of type int, {} given",
            zend_type(value)
        ),
    };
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

impl Uri {
    fn empty() -> Uri {
        Uri {
            scheme: Vec::new(),
            user_info: Vec::new(),
            host: Vec::new(),
            port: None,
            path: Vec::new(),
            query: Vec::new(),
            fragment: Vec::new(),
        }
    }

    /// `new Uri( $uri )`.
    pub fn new(uri: Option<&Value>) -> Result<Uri, Thrown> {
        let mut out = Uri::empty();
        let uri = match uri {
            Some(value) => user_string("__construct", 1, "uri", value)?,
            None => Vec::new(),
        };
        if uri.is_empty() {
            return Ok(out);
        }
        let Value::Array(parts) = php_parse_url(&uri) else {
            return Err(invalid(format!(
                "Unable to parse URI: \"{}\"",
                String::from_utf8_lossy(&uri)
            )));
        };
        let get = |name: &str| {
            parts
                .get(&Key::from_bytes(name.as_bytes().to_vec()))
                .cloned()
        };
        let text = |name: &str| match get(name) {
            Some(Value::String(s)) => Some(s),
            Some(Value::Null) | None => None,
            Some(other) => Some(other.to_string_bytes()),
        };
        out.scheme = text("scheme").map_or_else(Vec::new, |s| lower(&s));
        out.user_info = text("user").unwrap_or_default();
        out.host = text("host").map_or_else(Vec::new, |s| lower(&s));
        out.port = match get("port") {
            Some(Value::Int(p)) => out.filter_port(&Value::Int(p))?,
            _ => None,
        };
        out.path = match text("path") {
            Some(p) => out.filter_path(&Value::String(p))?,
            None => Vec::new(),
        };
        out.query = match text("query") {
            Some(q) => out.filter_query_and_fragment(&Value::String(q))?,
            None => Vec::new(),
        };
        out.fragment = match text("fragment") {
            Some(f) => out.filter_query_and_fragment(&Value::String(f))?,
            None => Vec::new(),
        };
        if let Some(pass) = text("pass") {
            out.user_info.push(b':');
            out.user_info.extend(pass);
        }
        Ok(out)
    }

    /// `get_object_vars( $uri )`.
    pub fn properties(&self) -> Value {
        let mut out = PhpArray::new();
        let mut put = |name: &str, value: Value| {
            out.insert(Key::from_bytes(name.as_bytes().to_vec()), value);
        };
        put("scheme", Value::String(self.scheme.clone()));
        put("userInfo", Value::String(self.user_info.clone()));
        put("host", Value::String(self.host.clone()));
        put("port", self.port.map_or(Value::Null, Value::Int));
        put("path", Value::String(self.path.clone()));
        put("query", Value::String(self.query.clone()));
        put("fragment", Value::String(self.fragment.clone()));
        Value::Array(out)
    }

    /// `__toString()`.
    pub fn to_string_value(&self) -> Vec<u8> {
        create_uri_string(
            &self.scheme,
            &self.get_authority(),
            &self.path,
            &self.query,
            &self.fragment,
        )
    }

    pub fn get_authority(&self) -> Vec<u8> {
        if self.host.is_empty() {
            return Vec::new();
        }
        let mut authority = self.host.clone();
        if !self.user_info.is_empty() {
            authority = [self.user_info.as_slice(), b"@", &authority].concat();
        }
        if let Some(port) = self.port {
            authority.push(b':');
            authority.extend(port.to_string().bytes());
        }
        authority
    }

    pub fn get_path(&self) -> Vec<u8> {
        let mut path = self.path.clone();
        if !path.is_empty() && path[0] != b'/' {
            if !self.host.is_empty() {
                path.insert(0, b'/');
            }
        } else if path.get(1) == Some(&b'/') {
            let trimmed: Vec<u8> = path.iter().skip_while(|b| **b == b'/').copied().collect();
            path = [b"/".as_slice(), &trimmed].concat();
        }
        path
    }

    /// `filterPort( $port )`.
    pub fn filter_port(&self, port: &Value) -> Result<Option<i64>, Thrown> {
        if matches!(port, Value::Null) {
            return Ok(None);
        }
        let port = port.to_int();
        if !(0..=0xffff).contains(&port) {
            return Err(invalid(format!(
                "Invalid port: {port}. Must be between 0 and 65535"
            )));
        }
        Ok(is_non_standard_port(&self.scheme, port).then_some(port))
    }

    /// `filterPath( $path )`.
    pub fn filter_path(&self, path: &Value) -> Result<Vec<u8>, Thrown> {
        match path {
            Value::String(bytes) => Ok(filter_path_like(bytes, false)),
            _ => Err(invalid("Path must be a string")),
        }
    }

    /// `filterQueryAndFragment( $str )`.
    pub fn filter_query_and_fragment(&self, value: &Value) -> Result<Vec<u8>, Thrown> {
        match value {
            Value::String(bytes) => Ok(filter_path_like(bytes, true)),
            _ => Err(invalid("Query and fragment must be a string")),
        }
    }

    /// `withScheme( $scheme )`: `None` is `$this`.
    pub fn with_scheme(&self, scheme: &Value) -> Result<Option<Uri>, Thrown> {
        let Value::String(scheme) = scheme else {
            return Err(invalid("Scheme must be a string"));
        };
        let scheme = lower(scheme);
        if self.scheme == scheme {
            return Ok(None);
        }
        let mut new = self.clone();
        new.scheme = scheme;
        new.port = new.filter_port(&self.port.map_or(Value::Null, Value::Int))?;
        Ok(Some(new))
    }

    /// `withUserInfo( $user, $password )`.
    pub fn with_user_info(&self, user: &Value, password: &Value) -> Result<Option<Uri>, Thrown> {
        let Value::String(user) = user else {
            return Err(invalid("User must be a string"));
        };
        let mut info = encode_delims(user);
        let has_password = !matches!(password, Value::Null)
            && !matches!(password, Value::String(s) if s.is_empty());
        if has_password {
            let Value::String(password) = password else {
                return Err(invalid("Password must be a string"));
            };
            info.push(b':');
            info.extend(encode_delims(password));
        }
        if self.user_info == info {
            return Ok(None);
        }
        let mut new = self.clone();
        new.user_info = info;
        Ok(Some(new))
    }

    /// `withHost( $host )`.
    pub fn with_host(&self, host: &Value) -> Result<Option<Uri>, Thrown> {
        let Value::String(host) = host else {
            return Err(invalid("Host must be a string"));
        };
        let host = lower(host);
        if self.host == host {
            return Ok(None);
        }
        let mut new = self.clone();
        new.host = host;
        Ok(Some(new))
    }

    /// `withPort( $port )`.
    pub fn with_port(&self, port: &Value) -> Result<Option<Uri>, Thrown> {
        let port = self.filter_port(port)?;
        if self.port == port {
            return Ok(None);
        }
        let mut new = self.clone();
        new.port = port;
        Ok(Some(new))
    }

    /// `withPath( $path )`.
    pub fn with_path(&self, path: &Value) -> Result<Option<Uri>, Thrown> {
        let path = self.filter_path(path)?;
        if self.path == path {
            return Ok(None);
        }
        let mut new = self.clone();
        new.path = path;
        Ok(Some(new))
    }

    /// `withQuery( $query )`.
    pub fn with_query(&self, query: &Value) -> Result<Option<Uri>, Thrown> {
        let query = self.filter_query_and_fragment(query)?;
        if self.query == query {
            return Ok(None);
        }
        let mut new = self.clone();
        new.query = query;
        Ok(Some(new))
    }

    /// `withFragment( $fragment )`.
    pub fn with_fragment(&self, fragment: &Value) -> Result<Option<Uri>, Thrown> {
        let fragment = self.filter_query_and_fragment(fragment)?;
        if self.fragment == fragment {
            return Ok(None);
        }
        let mut new = self.clone();
        new.fragment = fragment;
        Ok(Some(new))
    }
}

/// `createUriString( $scheme, $authority, $path, $query, $fragment )`.
pub fn create_uri_string(
    scheme: &[u8],
    authority: &[u8],
    path: &[u8],
    query: &[u8],
    fragment: &[u8],
) -> Vec<u8> {
    let mut uri = Vec::new();
    if !scheme.is_empty() {
        uri.extend(scheme);
        uri.push(b':');
    }
    if !authority.is_empty() {
        uri.extend(b"//");
        uri.extend(authority);
    }
    if !path.is_empty() {
        let mut path = path.to_vec();
        if path[0] != b'/' {
            if !authority.is_empty() {
                path.insert(0, b'/');
            }
        } else if path.get(1) == Some(&b'/') && authority.is_empty() {
            let trimmed: Vec<u8> = path.iter().skip_while(|b| **b == b'/').copied().collect();
            path = [b"/".as_slice(), &trimmed].concat();
        }
        uri.extend(path);
    }
    if !query.is_empty() {
        uri.push(b'?');
        uri.extend(query);
    }
    if !fragment.is_empty() {
        uri.push(b'#');
        uri.extend(fragment);
    }
    uri
}

/// `createUriString()` called with weakly typed arguments.
pub fn create_uri_string_call(args: &[Value]) -> Result<Vec<u8>, Thrown> {
    let names = ["scheme", "authority", "path", "query", "fragment"];
    let mut parts = Vec::new();
    for (i, name) in names.iter().enumerate() {
        parts.push(user_string(
            "createUriString",
            i + 1,
            name,
            args.get(i).unwrap_or(&Value::Null),
        )?);
    }
    Ok(create_uri_string(
        &parts[0], &parts[1], &parts[2], &parts[3], &parts[4],
    ))
}

/// `isNonStandardPort( $scheme, $port )` called with weakly typed arguments.
pub fn is_non_standard_port_call(args: &[Value]) -> Result<bool, Thrown> {
    let scheme = user_string(
        "isNonStandardPort",
        1,
        "scheme",
        args.first().unwrap_or(&Value::Null),
    )?;
    let port = user_int(
        "isNonStandardPort",
        2,
        "port",
        args.get(1).unwrap_or(&Value::Null),
    )?;
    Ok(is_non_standard_port(&scheme, port))
}

/// `rawurlencodeMatchZero( $match )`.
pub fn rawurlencode_match_zero(match_value: &Value) -> Result<Vec<u8>, Thrown> {
    let Value::Array(items) = match_value else {
        return Err(Thrown {
            class: "TypeError",
            message: format!(
                "{CLASS}::rawurlencodeMatchZero(): Argument #1 ($match) must be of type array, {} given",
                zend_type(match_value)
            ),
        });
    };
    // strict_types: rawurlencode() accepts only a string.
    match items.get(&Key::Int(0)) {
        Some(Value::String(bytes)) => Ok(rawurlencode(bytes)),
        other => Err(Thrown {
            class: "TypeError",
            message: format!(
                "rawurlencode(): Argument #1 ($string) must be of type string, {} given",
                zend_type(other.unwrap_or(&Value::Null))
            ),
        }),
    }
}

impl Uri {
    /// `new Uri( $uri )` called from a strict_types file: only a string is accepted.
    pub fn new_strict(uri: &Value) -> Result<Uri, Thrown> {
        match uri {
            Value::String(_) => Uri::new(Some(uri)),
            other => Err(Thrown {
                class: "TypeError",
                message: format!(
                    "{CLASS}::__construct(): Argument #1 ($uri) must be of type string, {} given",
                    zend_type(other)
                ),
            }),
        }
    }
}
