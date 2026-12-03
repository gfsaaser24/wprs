//! `SimplePie\IRI`: the Requests IRI class's ancestor, with its own rules
//! (`ipath` defaults for http(s), a different `is_valid()`, parse failures
//! that return `false`, an empty query kept as empty). Parse caches are not
//! kept: the class empties them whenever an object is destroyed.
use super::super::requests::iri::{remove_dot_segments, replace_invalid_with_pct_encoding};
use super::super::requests::{Thrown, input_validator, ipv6, string_of, zend_type};
use wprs_php::{Key, PhpArray, Value};

type Bytes = Vec<u8>;
const CLASS: &str = "SimplePie\\IRI";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Iri {
    pub scheme: Option<Bytes>,
    pub iuserinfo: Option<Bytes>,
    pub ihost: Option<Bytes>,
    pub port: Option<i64>,
    pub ipath: Bytes,
    pub iquery: Option<Bytes>,
    pub ifragment: Option<Bytes>,
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || from > haystack.len() {
        return None;
    }
    haystack[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|at| at + from)
}

/// A `?string` parameter as a weakly typed call passes it.
fn nullable_string(method: &str, param: &str, value: &Value) -> Result<Option<Bytes>, Thrown> {
    match value {
        Value::Null => Ok(None),
        Value::String(s) => Ok(Some(s.clone())),
        Value::Int(_) | Value::Float(_) | Value::Bool(_) => Ok(Some(value.to_string_bytes())),
        other if input_validator::is_stringable_object(other) => Ok(Some(string_of(other))),
        other => Err(Thrown {
            class: "TypeError",
            message: format!(
                "{CLASS}::{method}(): Argument #1 (${param}) must be of type ?string, {} given",
                zend_type(other)
            ),
        }),
    }
}

fn normalization(scheme: &[u8], name: &str) -> Option<Value> {
    Some(match (scheme, name) {
        (b"acap", "port") => Value::Int(674),
        (b"dict", "port") => Value::Int(2628),
        (b"file", "ihost") => Value::String(b"localhost".to_vec()),
        (b"http", "port") => Value::Int(80),
        (b"http", "ipath") => Value::String(b"/".to_vec()),
        (b"https", "port") => Value::Int(443),
        (b"https", "ipath") => Value::String(b"/".to_vec()),
        _ => return None,
    })
}

fn to_int(digits: &[u8]) -> i64 {
    let mut value: i64 = 0;
    for d in digits {
        value = value.saturating_mul(10).saturating_add(i64::from(d - b'0'));
    }
    value
}

impl Iri {
    /// `new IRI( $iri )`.
    pub fn new(iri: &Value) -> Result<Self, Thrown> {
        let iri = nullable_string("__construct", "iri", iri)?;
        let mut this = Self::default();
        this.set_iri(iri.as_deref(), false);
        Ok(this)
    }

    /// `parse_iri( $iri )`: the `$match` array (`None` is `false`).
    pub fn parse_iri_array(iri: &[u8]) -> Option<PhpArray> {
        let is_trim = |b: &u8| matches!(b, 0x20 | 0x09 | 0x0A | 0x0C | 0x0D);
        let start = iri.iter().position(|b| !is_trim(b)).unwrap_or(iri.len());
        let end = iri
            .iter()
            .rposition(|b| !is_trim(b))
            .map_or(start, |e| e + 1);
        let trimmed = &iri[start..end];
        let pattern = b"/^(?:(?P<scheme>[^:\\/?#]+):)?(:?\\/\\/(?P<authority>[^\\/?#]*))?(?P<path>[^?#]*)(?:\\?(?P<query>[^#]*))?(?:#(?P<fragment>.*))?$/";
        let groups = wprs_php::pcre::preg_match(pattern, trimmed)
            .ok()
            .flatten()?;
        let text = |n: usize| -> Value {
            groups
                .get(n)
                .copied()
                .flatten()
                .map_or(Value::Null, |(s, e)| Value::String(trimmed[s..e].to_vec()))
        };
        let mut array = PhpArray::new();
        array.insert(Key::Int(0), Value::String(trimmed.to_vec()));
        let names = [
            (1, "scheme"),
            (2, ""),
            (3, "authority"),
            (4, "path"),
            (5, "query"),
            (6, "fragment"),
        ];
        for (n, name) in names {
            if !name.is_empty() {
                array.insert(key(name), text(n));
            }
            array.insert(Key::Int(n as i64), text(n));
        }
        Some(array)
    }

    /// `scheme_normalization()`.
    pub fn scheme_normalization(&mut self) {
        let Some(scheme) = self.scheme.clone() else {
            return;
        };
        if matches!(normalization(&scheme, "ihost"), Some(Value::String(v)) if self.ihost.as_deref() == Some(v.as_slice()))
        {
            self.ihost = None;
        }
        if matches!(normalization(&scheme, "port"), Some(Value::Int(v)) if self.port == Some(v)) {
            self.port = None;
        }
        if matches!(normalization(&scheme, "ipath"), Some(Value::String(v)) if self.ipath == v) {
            self.ipath = Vec::new();
        }
    }

    /// `is_valid()`.
    pub fn is_valid(&self) -> bool {
        if self.ipath.is_empty() {
            return true;
        }
        let is_authority = self.iuserinfo.is_some() || self.ihost.is_some() || self.port.is_some();
        if is_authority && self.ipath[0] == b'/' {
            return true;
        }
        if !is_authority && self.ipath.starts_with(b"//") {
            return false;
        }
        let no_scheme = self
            .scheme
            .as_ref()
            .is_none_or(|s| s.is_empty() || s == b"0");
        if no_scheme
            && !is_authority
            && let (Some(colon), Some(slash)) =
                (find(&self.ipath, b":", 0), find(&self.ipath, b"/", 1))
            && colon < slash
        {
            return false;
        }
        true
    }

    /// `SimplePie\IRI::__destruct()` clears three static parse caches.
    /// Parsing in this port is stateless, so an explicit destructor call
    /// preserves the IRI just as it does in PHP.
    pub fn destruct(&self) {}

    /// `set_iri( $iri )`.
    pub fn set_iri(&mut self, iri: Option<&[u8]>, clear_cache: bool) -> bool {
        if clear_cache {
            return false;
        }
        let Some(iri) = iri else {
            return true;
        };
        let Some(parsed) = Self::parse_iri_array(iri) else {
            return false;
        };
        let part = |name: &str| match parsed.get(&key(name)) {
            Some(Value::String(s)) => Some(s.clone()),
            _ => None,
        };
        let path = part("path");
        self.set_scheme(part("scheme").as_deref())
            && self
                .set_authority(part("authority").as_deref(), false)
                .unwrap_or(false)
            && self.set_path(path.as_deref())
            && self.set_query(part("query").as_deref())
            && self.set_fragment(part("fragment").as_deref())
    }

    /// `set_scheme( $scheme )`.
    pub fn set_scheme(&mut self, scheme: Option<&[u8]>) -> bool {
        match scheme {
            None => {
                self.scheme = None;
                true
            }
            Some(s) => {
                if matches!(
                    wprs_php::pcre::preg_match(b"/^[A-Za-z][0-9A-Za-z+\\-.]*$/", s),
                    Ok(Some(_))
                ) {
                    self.scheme = Some(s.to_ascii_lowercase());
                    true
                } else {
                    self.scheme = None;
                    false
                }
            }
        }
    }

    /// `set_authority( $authority )`.
    pub fn set_authority(
        &mut self,
        authority: Option<&[u8]>,
        clear_cache: bool,
    ) -> Result<bool, Thrown> {
        if clear_cache {
            return Ok(false);
        }
        let Some(authority) = authority else {
            self.iuserinfo = None;
            self.ihost = None;
            self.port = None;
            return Ok(true);
        };
        let mut remaining = authority;
        let iuserinfo = match authority.iter().rposition(|b| *b == b'@') {
            Some(end) => {
                remaining = &authority[end + 1..];
                Some(authority[..end].to_vec())
            }
            None => None,
        };
        let from = find(remaining, b"]", 0).unwrap_or(0);
        let port = match find(remaining, b":", from) {
            Some(start) => {
                let port = remaining[start + 1..].to_vec();
                remaining = &remaining[..start];
                Some(port)
            }
            None => None,
        };
        Ok(self.set_userinfo(iuserinfo.as_deref())
            && self.set_host(Some(remaining))?
            && self.set_port(port.as_deref()))
    }

    /// `set_userinfo( $iuserinfo )`.
    pub fn set_userinfo(&mut self, iuserinfo: Option<&[u8]>) -> bool {
        match iuserinfo {
            None => self.iuserinfo = None,
            Some(info) => {
                self.iuserinfo = Some(replace_invalid_with_pct_encoding(
                    info,
                    b"!$&'()*+,;=:",
                    false,
                ));
                self.scheme_normalization();
            }
        }
        true
    }

    /// `set_host( $ihost )`.
    pub fn set_host(&mut self, ihost: Option<&[u8]>) -> Result<bool, Thrown> {
        let Some(ihost) = ihost else {
            self.ihost = None;
            return Ok(true);
        };
        if ihost.first() == Some(&b'[') && ihost.last() == Some(&b']') && ihost.len() >= 2 {
            let inner = Value::String(ihost[1..ihost.len() - 1].to_vec());
            if ipv6::simplepie::check_ipv6(&inner)? {
                let mut host = b"[".to_vec();
                host.extend(ipv6::simplepie::compress(&inner)?);
                host.push(b']');
                self.ihost = Some(host);
            } else {
                self.ihost = None;
                return Ok(false);
            }
        } else {
            let mut host = replace_invalid_with_pct_encoding(ihost, b"!$&'()*+,;=", false);
            let strlen = host.len();
            let mut position = 0usize;
            loop {
                position += host[position.min(strlen)..]
                    .iter()
                    .take_while(|b| !(b.is_ascii_uppercase() || **b == b'%'))
                    .count();
                if position >= strlen {
                    break;
                }
                if host[position] == b'%' {
                    position += 3;
                } else {
                    host[position] = host[position].to_ascii_lowercase();
                    position += 1;
                }
            }
            self.ihost = Some(host);
        }
        self.scheme_normalization();
        Ok(true)
    }

    /// `set_port( $port )`.
    pub fn set_port(&mut self, port: Option<&[u8]>) -> bool {
        let Some(port) = port else {
            self.port = None;
            return true;
        };
        if port.iter().all(u8::is_ascii_digit) {
            self.port = Some(to_int(port));
            self.scheme_normalization();
            return true;
        }
        self.port = None;
        false
    }

    /// `set_path( $ipath )`.
    pub fn set_path(&mut self, ipath: Option<&[u8]>) -> bool {
        let ipath = ipath.unwrap_or_default();
        let valid = replace_invalid_with_pct_encoding(ipath, b"!$&'()*+,;=@:/", false);
        let removed = remove_dot_segments(&valid);
        self.ipath = if self.scheme.is_some() {
            removed
        } else {
            valid
        };
        self.scheme_normalization();
        true
    }

    /// `set_query( $iquery )`.
    pub fn set_query(&mut self, iquery: Option<&[u8]>) -> bool {
        match iquery {
            None => self.iquery = None,
            Some(q) => {
                self.iquery = Some(replace_invalid_with_pct_encoding(
                    q,
                    b"!$&'()*+,;=:@/?",
                    true,
                ));
                self.scheme_normalization();
            }
        }
        true
    }

    /// `set_fragment( $ifragment )`.
    pub fn set_fragment(&mut self, ifragment: Option<&[u8]>) -> bool {
        match ifragment {
            None => self.ifragment = None,
            Some(f) => {
                self.ifragment = Some(replace_invalid_with_pct_encoding(
                    f,
                    b"!$&'()*+,;=:@/?",
                    false,
                ));
                self.scheme_normalization();
            }
        }
        true
    }

    /// `to_uri( $string )`.
    pub fn to_uri(string: &[u8]) -> Bytes {
        let mut out = Vec::with_capacity(string.len());
        for b in string {
            if *b >= 0x80 {
                out.extend(format!("%{b:02X}").into_bytes());
            } else {
                out.push(*b);
            }
        }
        out
    }

    /// `get_iauthority()`.
    pub fn get_iauthority(&self) -> Option<Bytes> {
        if self.iuserinfo.is_none() && self.ihost.is_none() && self.port.is_none() {
            return None;
        }
        let mut out = Vec::new();
        if let Some(info) = &self.iuserinfo {
            out.extend(info);
            out.push(b'@');
        }
        if let Some(host) = &self.ihost {
            out.extend(host);
        }
        if let Some(port) = self.port.filter(|p| *p != 0) {
            out.push(b':');
            out.extend(port.to_string().into_bytes());
        }
        Some(out)
    }

    /// `get_authority()`.
    pub fn get_authority(&self) -> Option<Bytes> {
        self.get_iauthority().map(|a| Self::to_uri(&a))
    }

    /// `get_iri()` (`None` is PHP `false`).
    pub fn get_iri(&self) -> Option<Bytes> {
        if !self.is_valid() {
            return None;
        }
        let mut iri = Vec::new();
        if let Some(scheme) = &self.scheme {
            iri.extend(scheme);
            iri.push(b':');
        }
        let authority = self.get_iauthority();
        if let Some(a) = &authority {
            iri.extend(b"//");
            iri.extend(a);
        }
        if !self.ipath.is_empty() {
            iri.extend(&self.ipath);
        } else if let Some(Value::String(default)) = self
            .scheme
            .as_deref()
            .and_then(|s| normalization(s, "ipath"))
            && authority.as_ref().is_some_and(|a| !a.is_empty())
        {
            iri.extend(default);
        }
        if let Some(query) = &self.iquery {
            iri.push(b'?');
            iri.extend(query);
        }
        if let Some(fragment) = &self.ifragment {
            iri.push(b'#');
            iri.extend(fragment);
        }
        Some(iri)
    }

    /// `get_uri()`.
    pub fn get_uri(&self) -> Bytes {
        Self::to_uri(&self.get_iri().unwrap_or_default())
    }

    /// `__toString()`.
    pub fn to_string_value(&self) -> Bytes {
        self.get_iri().unwrap_or_default()
    }

    fn opt(value: &Option<Bytes>) -> Value {
        value.clone().map_or(Value::Null, Value::String)
    }

    fn prop(&self, name: &str) -> Option<Value> {
        Some(match name {
            "scheme" => Self::opt(&self.scheme),
            "iuserinfo" => Self::opt(&self.iuserinfo),
            "ihost" => Self::opt(&self.ihost),
            "port" => self.port.map_or(Value::Null, Value::Int),
            "ipath" => Value::String(self.ipath.clone()),
            "iquery" => Self::opt(&self.iquery),
            "ifragment" => Self::opt(&self.ifragment),
            "normalization" => {
                let mut table = PhpArray::new();
                for (scheme, props) in [
                    ("acap", vec![("port", Value::Int(674))]),
                    ("dict", vec![("port", Value::Int(2628))]),
                    (
                        "file",
                        vec![("ihost", Value::String(b"localhost".to_vec()))],
                    ),
                    (
                        "http",
                        vec![
                            ("port", Value::Int(80)),
                            ("ipath", Value::String(b"/".to_vec())),
                        ],
                    ),
                    (
                        "https",
                        vec![
                            ("port", Value::Int(443)),
                            ("ipath", Value::String(b"/".to_vec())),
                        ],
                    ),
                ] {
                    let mut entry = PhpArray::new();
                    for (k, v) in props {
                        entry.insert(key(k), v);
                    }
                    table.insert(key(scheme), Value::Array(entry));
                }
                Value::Array(table)
            }
            _ => return None,
        })
    }

    /// `__get( $name )`.
    pub fn magic_get(&self, name: &[u8]) -> Value {
        let text = String::from_utf8_lossy(name).into_owned();
        let mut resolved = text.clone();
        let value = if matches!(text.as_str(), "iri" | "uri" | "iauthority" | "authority") {
            match text.as_str() {
                "iri" => self.get_iri().map_or(Value::Bool(false), Value::String),
                "uri" => Value::String(self.get_uri()),
                "iauthority" => self.get_iauthority().map_or(Value::Null, Value::String),
                _ => self.get_authority().map_or(Value::Null, Value::String),
            }
        } else if let Some(v) = self.prop(&text) {
            v
        } else if let Some(v) = self.prop(&format!("i{text}")) {
            resolved = format!("i{text}");
            v
        } else if let Some(v) = (name.len() > 1)
            .then(|| self.prop(&String::from_utf8_lossy(&name[1..])))
            .flatten()
        {
            resolved = String::from_utf8_lossy(&name[1..]).into_owned();
            v
        } else {
            Value::Null
        };
        if matches!(value, Value::Null)
            && let Some(scheme) = &self.scheme
            && let Some(default) = normalization(scheme, &resolved)
        {
            return default;
        }
        value
    }

    /// `__isset( $name )`.
    pub fn magic_isset(&self, name: &[u8]) -> bool {
        let lower = name.to_ascii_lowercase();
        if matches!(
            lower.as_slice(),
            b"get_iri" | b"get_uri" | b"get_iauthority" | b"get_authority"
        ) {
            return false;
        }
        // method_exists( 'get_' . $name ): iri, uri, iauthority, authority.
        if matches!(
            lower.as_slice(),
            b"iri" | b"uri" | b"iauthority" | b"authority"
        ) {
            return true;
        }
        !matches!(
            self.prop(&String::from_utf8_lossy(name)),
            None | Some(Value::Null)
        )
    }

    fn call_setter(&mut self, which: &str, value: &Value) -> Result<(), Thrown> {
        let text = |method: &str, param: &str| nullable_string(method, param, value);
        match which {
            "iri" => {
                let v = text("set_iri", "iri")?;
                self.set_iri(v.as_deref(), false);
            }
            "scheme" => {
                let v = text("set_scheme", "scheme")?;
                self.set_scheme(v.as_deref());
            }
            "authority" => {
                let v = text("set_authority", "authority")?;
                self.set_authority(v.as_deref(), false)?;
            }
            "userinfo" => {
                let v = text("set_userinfo", "iuserinfo")?;
                self.set_userinfo(v.as_deref());
            }
            "host" => {
                let v = text("set_host", "ihost")?;
                self.set_host(v.as_deref())?;
            }
            "port" => {
                let v = match value {
                    Value::Null => None,
                    other => Some(string_of(other)),
                };
                self.set_port(v.as_deref());
            }
            "path" => {
                let v = text("set_path", "ipath")?;
                self.set_path(v.as_deref());
            }
            "query" => {
                let v = text("set_query", "iquery")?;
                self.set_query(v.as_deref());
            }
            "fragment" => {
                let v = text("set_fragment", "ifragment")?;
                self.set_fragment(v.as_deref());
            }
            _ => {}
        }
        Ok(())
    }

    /// `__set( $name, $value )`.
    pub fn magic_set(&mut self, name: &[u8], value: &Value) -> Result<(), Thrown> {
        const METHODS: [&str; 9] = [
            "iri",
            "scheme",
            "authority",
            "userinfo",
            "host",
            "port",
            "path",
            "query",
            "fragment",
        ];
        let lower = String::from_utf8_lossy(&name.to_ascii_lowercase()).into_owned();
        if let Some(which) = lower.strip_prefix("").filter(|l| METHODS.contains(l)) {
            return self.call_setter(which, value);
        }
        let text = String::from_utf8_lossy(name).into_owned();
        if matches!(
            text.as_str(),
            "iauthority" | "iuserinfo" | "ihost" | "ipath" | "iquery" | "ifragment"
        ) {
            return self.call_setter(&text[1..], value);
        }
        Ok(())
    }

    /// `__unset( $name )`.
    pub fn magic_unset(&mut self, name: &[u8]) -> Result<(), Thrown> {
        const METHODS: [&str; 9] = [
            "iri",
            "scheme",
            "authority",
            "userinfo",
            "host",
            "port",
            "path",
            "query",
            "fragment",
        ];
        let lower = String::from_utf8_lossy(&name.to_ascii_lowercase()).into_owned();
        if METHODS.contains(&lower.as_str()) {
            return self.call_setter(&lower, &Value::String(Vec::new()));
        }
        Ok(())
    }

    /// `IRI::absolutize( $base, $relative )`.
    pub fn absolutize(base: &Value, relative: &Value) -> Result<Option<Iri>, Thrown> {
        let relative = Self::coerce(relative)?;
        if !relative.is_valid() {
            return Ok(None);
        } else if relative.scheme.is_some() {
            return Ok(Some(relative));
        }
        let base = Self::coerce(base)?;
        if base.scheme.is_none() || !base.is_valid() {
            return Ok(None);
        }
        let mut target;
        if relative.get_iri().as_deref() != Some(b"") {
            if relative.iuserinfo.is_some() || relative.ihost.is_some() || relative.port.is_some() {
                target = relative.clone();
                target.scheme = base.scheme.clone();
            } else {
                target = Iri {
                    scheme: base.scheme.clone(),
                    iuserinfo: base.iuserinfo.clone(),
                    ihost: base.ihost.clone(),
                    port: base.port,
                    ..Iri::default()
                };
                if !relative.ipath.is_empty() {
                    if relative.ipath[0] == b'/' {
                        target.ipath = relative.ipath.clone();
                    } else if (base.iuserinfo.is_some()
                        || base.ihost.is_some()
                        || base.port.is_some())
                        && base.ipath.is_empty()
                    {
                        let mut path = b"/".to_vec();
                        path.extend(&relative.ipath);
                        target.ipath = path;
                    } else if let Some(last) = base.ipath.iter().rposition(|b| *b == b'/') {
                        let mut path = base.ipath[..=last].to_vec();
                        path.extend(&relative.ipath);
                        target.ipath = path;
                    } else {
                        target.ipath = relative.ipath.clone();
                    }
                    target.ipath = remove_dot_segments(&target.ipath);
                    target.iquery = relative.iquery.clone();
                } else {
                    target.ipath = base.ipath.clone();
                    if relative.iquery.is_some() {
                        target.iquery = relative.iquery.clone();
                    } else if base.iquery.is_some() {
                        target.iquery = base.iquery.clone();
                    }
                }
                target.ifragment = relative.ifragment.clone();
            }
        } else {
            target = base.clone();
            target.ifragment = None;
        }
        target.scheme_normalization();
        Ok(Some(target))
    }

    fn coerce(value: &Value) -> Result<Iri, Thrown> {
        match value {
            Value::Object { class, properties } if class == CLASS => {
                Ok(Iri::from_properties(properties))
            }
            other => Iri::new(other),
        }
    }

    /// An Iri object carried through the transport as its seven properties.
    pub fn from_properties(properties: &PhpArray) -> Iri {
        let get = |name: &str| properties.get(&key(name));
        let text = |name: &str| match get(name) {
            Some(Value::String(s)) => Some(s.clone()),
            _ => None,
        };
        Iri {
            scheme: text("scheme"),
            iuserinfo: text("iuserinfo"),
            ihost: text("ihost"),
            port: match get("port") {
                Some(Value::Int(i)) => Some(*i),
                _ => None,
            },
            ipath: text("ipath").unwrap_or_default(),
            iquery: text("iquery"),
            ifragment: text("ifragment"),
        }
    }

    /// The seven properties as the oracle dumps them.
    pub fn properties(&self) -> Value {
        let mut out = PhpArray::new();
        for name in [
            "scheme",
            "iuserinfo",
            "ihost",
            "port",
            "ipath",
            "iquery",
            "ifragment",
        ] {
            out.insert(key(name), self.prop(name).unwrap_or(Value::Null));
        }
        Value::Array(out)
    }
}
