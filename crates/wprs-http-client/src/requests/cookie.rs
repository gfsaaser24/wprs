//! `WpOrg\Requests\Cookie` and `WpOrg\Requests\Cookie\Jar`.
use super::dictionary::Dictionary;
use super::hooks::Hooks;
use super::iri::Iri;
use super::{Thrown, input_validator, invalid_argument, string_of};
use wprs_php::{Key, PhpArray, Value};

const CLASS: &str = "WpOrg\\Requests\\Cookie";
const JAR: &str = "WpOrg\\Requests\\Cookie\\Jar";

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn text(bytes: &[u8]) -> Value {
    Value::String(bytes.to_vec())
}

/// A cookie's attributes: a plain array or a `CaseInsensitiveDictionary`.
#[derive(Clone, Debug)]
pub enum Attrs {
    Array(PhpArray),
    Dict(Dictionary),
}

impl Attrs {
    /// `$attributes[$name]` (null when unset), as `isset()` sees it.
    pub fn get(&self, name: &str) -> Value {
        match self {
            Attrs::Array(a) => a.get(&key(name)).cloned().unwrap_or(Value::Null),
            Attrs::Dict(d) => d.offset_get(&text(name.as_bytes())).unwrap_or(Value::Null),
        }
    }

    pub fn set(&mut self, name: &Key, value: Value) {
        match self {
            Attrs::Array(a) => a.insert(name.clone(), value),
            Attrs::Dict(d) => {
                let offset = match name {
                    Key::Int(i) => Value::Int(*i),
                    Key::String(s) => Value::String(s.clone()),
                };
                let _ = d.offset_set(&offset, &value);
            }
        }
    }

    pub fn unset(&mut self, name: &Key) {
        match self {
            Attrs::Array(a) => {
                a.remove(name);
            }
            Attrs::Dict(d) => d.offset_unset(&match name {
                Key::Int(i) => Value::Int(*i),
                Key::String(s) => Value::String(s.clone()),
            }),
        }
    }

    fn pairs(&self) -> Vec<(Key, Value)> {
        match self {
            Attrs::Array(a) => a.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
            Attrs::Dict(d) => d.data.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        }
    }

    /// `!empty( $this->attributes )`: an object is never empty.
    fn non_empty(&self) -> bool {
        match self {
            Attrs::Array(a) => a.iter().next().is_some(),
            Attrs::Dict(_) => true,
        }
    }

    /// The attributes as the oracle dumps them.
    pub fn dump(&self) -> Value {
        match self {
            Attrs::Array(a) => Value::Array(a.clone()),
            Attrs::Dict(d) => d.get_all(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Cookie {
    pub name: Vec<u8>,
    pub value: Vec<u8>,
    pub attributes: Attrs,
    pub flags: PhpArray,
    pub reference_time: i64,
}

/// `empty( $value )`.
fn empty(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) | Value::Int(0) => true,
        Value::Float(f) => *f == 0.0,
        Value::String(s) => s.is_empty() || s == b"0",
        Value::Array(a) => a.iter().next().is_none(),
        _ => false,
    }
}

fn trim(bytes: &[u8]) -> Vec<u8> {
    wprs_php::functions::trim_default(bytes).to_vec()
}

fn split(bytes: &[u8], sep: u8, limit: Option<usize>) -> Vec<&[u8]> {
    match limit {
        Some(n) => bytes.splitn(n, |b| *b == sep).collect(),
        None => bytes.split(|b| *b == sep).collect(),
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// `strtotime( $value )` for the date formats cookies use (RFC 1123, RFC 850,
/// asctime); anything else is `false`.
pub fn strtotime(value: &[u8]) -> Option<i64> {
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
    let text = String::from_utf8_lossy(value).to_ascii_lowercase();
    let month = |m: &str| {
        MONTHS
            .iter()
            .position(|x| m.starts_with(x) && (m.len() == 3))
            .map(|i| i as i64 + 1)
    };
    let day_name = |d: &str| DAYS.iter().any(|x| d.starts_with(x));
    let clock = |t: &str| -> Option<i64> {
        let parts: Vec<&str> = t.split(':').collect();
        if parts.len() != 3
            || parts
                .iter()
                .any(|p| p.len() != 2 || !p.bytes().all(|b| b.is_ascii_digit()))
        {
            return None;
        }
        let (h, m, s): (i64, i64, i64) = (
            parts[0].parse().ok()?,
            parts[1].parse().ok()?,
            parts[2].parse().ok()?,
        );
        (h < 24 && m < 60 && s < 60).then_some(h * 3600 + m * 60 + s)
    };
    let days_from_civil = |y: i64, m: i64, d: i64| -> i64 {
        let y = if m <= 2 { y - 1 } else { y };
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    };
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let digits = |s: &str, max: usize| {
        s.len() <= max && !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
    };
    // RFC 1123: wed, 21 oct 2015 07:28:00 gmt
    if tokens.len() == 6
        && tokens[0].ends_with(',')
        && day_name(tokens[0].trim_end_matches(','))
        && matches!(tokens[5], "gmt" | "utc")
    {
        let (d, m, y) = (tokens[1], month(tokens[2])?, tokens[3]);
        if digits(d, 2) && digits(y, 4) && y.len() == 4 {
            let (d, y): (i64, i64) = (d.parse().ok()?, y.parse().ok()?);
            if !(1..=31).contains(&d) {
                return None;
            }
            return Some(days_from_civil(y, m, d) * 86_400 + clock(tokens[4])?);
        }
    }
    // RFC 850: wednesday, 21-oct-15 07:28:00 gmt
    if tokens.len() == 4
        && tokens[0].ends_with(',')
        && day_name(tokens[0].trim_end_matches(','))
        && matches!(tokens[3], "gmt" | "utc")
    {
        let date: Vec<&str> = tokens[1].split('-').collect();
        if date.len() == 3 && digits(date[0], 2) && digits(date[2], 2) && date[2].len() == 2 {
            let (d, y): (i64, i64) = (date[0].parse().ok()?, date[2].parse().ok()?);
            let y = if y < 70 { 2000 + y } else { 1900 + y };
            if !(1..=31).contains(&d) {
                return None;
            }
            return Some(days_from_civil(y, month(date[1])?, d) * 86_400 + clock(tokens[2])?);
        }
    }
    // asctime: wed oct 21 07:28:00 2015
    if tokens.len() == 5 && day_name(tokens[0]) {
        let (m, d, y) = (month(tokens[1])?, tokens[2], tokens[4]);
        if digits(d, 2) && digits(y, 4) && y.len() == 4 {
            let (d, y): (i64, i64) = (d.parse().ok()?, y.parse().ok()?);
            if !(1..=31).contains(&d) {
                return None;
            }
            return Some(days_from_civil(y, m, d) * 86_400 + clock(tokens[3])?);
        }
    }
    None
}

impl Cookie {
    /// `new Cookie( $name, $value, $attributes, $flags, $reference_time )`.
    pub fn new(
        name: &Value,
        value: &Value,
        attributes: Attrs,
        attributes_value: &Value,
        flags: &Value,
        reference_time: &Value,
    ) -> Result<Self, Thrown> {
        let Value::String(name) = name else {
            return Err(invalid_argument(
                CLASS,
                "__construct",
                1,
                "$name",
                "string",
                name,
            ));
        };
        let Value::String(value) = value else {
            return Err(invalid_argument(
                CLASS,
                "__construct",
                2,
                "$value",
                "string",
                value,
            ));
        };
        let ok = matches!(attributes_value, Value::Array(_))
            || (input_validator::has_array_access(attributes_value)
                && input_validator::is_iterable(attributes_value));
        if !ok {
            return Err(invalid_argument(
                CLASS,
                "__construct",
                3,
                "$attributes",
                "array|ArrayAccess&Traversable",
                attributes_value,
            ));
        }
        let Value::Array(flags) = flags else {
            return Err(invalid_argument(
                CLASS,
                "__construct",
                4,
                "$flags",
                "array",
                flags,
            ));
        };
        if !matches!(reference_time, Value::Null | Value::Int(_)) {
            return Err(invalid_argument(
                CLASS,
                "__construct",
                5,
                "$reference_time",
                "integer|null",
                reference_time,
            ));
        }
        let mut merged = PhpArray::new();
        let stamp = now();
        merged.insert(key("creation"), Value::Int(stamp));
        merged.insert(key("last-access"), Value::Int(stamp));
        merged.insert(key("persistent"), Value::Bool(false));
        merged.insert(key("host-only"), Value::Bool(true));
        let mut next = 4;
        for (k, v) in flags.iter() {
            match k {
                Key::Int(_) => {
                    merged.insert(Key::Int(next), v.clone());
                    next += 1;
                }
                Key::String(_) => merged.insert(k.clone(), v.clone()),
            }
        }
        let mut cookie = Self {
            name: name.clone(),
            value: value.clone(),
            attributes,
            flags: merged,
            reference_time: match reference_time {
                Value::Int(i) => *i,
                _ => stamp,
            },
        };
        cookie.normalize();
        Ok(cookie)
    }

    /// `__toString()`.
    pub fn to_string_value(&self) -> Vec<u8> {
        self.value.clone()
    }

    /// `is_expired()`.
    pub fn is_expired(&self) -> bool {
        let compare = |v: &Value| match v {
            Value::Int(i) => *i < self.reference_time,
            Value::Float(f) => *f < self.reference_time as f64,
            Value::String(s) => std::str::from_utf8(s)
                .ok()
                .and_then(|t| t.trim().parse::<f64>().ok())
                .is_some_and(|n| n < self.reference_time as f64),
            Value::Bool(b) => i64::from(*b) < i64::from(self.reference_time != 0) && false,
            _ => false,
        };
        let max_age = self.attributes.get("max-age");
        if !matches!(max_age, Value::Null) {
            return compare(&max_age);
        }
        let expires = self.attributes.get("expires");
        if !matches!(expires, Value::Null) {
            return compare(&expires);
        }
        false
    }

    /// `domain_matches( $domain )`.
    pub fn domain_matches(&self, domain: &Value) -> bool {
        let Value::String(domain) = domain else {
            return false;
        };
        let cookie_domain = self.attributes.get("domain");
        if matches!(cookie_domain, Value::Null) {
            return true;
        }
        let cookie_domain = string_of(&cookie_domain);
        if cookie_domain == *domain {
            return true;
        }
        if self.flags.get(&key("host-only")) == Some(&Value::Bool(true)) {
            return false;
        }
        if domain.len() <= cookie_domain.len() {
            return false;
        }
        if !domain.ends_with(&cookie_domain) {
            return false;
        }
        let prefix = &domain[..domain.len() - cookie_domain.len()];
        if prefix.last() != Some(&b'.') {
            return false;
        }
        !matches!(
            wprs_php::pcre::preg_match(
                b"#^(.+\\.)\\d{1,3}\\.\\d{1,3}\\.\\d{1,3}\\.\\d{1,3}$#",
                domain
            ),
            Ok(Some(_))
        )
    }

    /// `path_matches( $request_path )`.
    pub fn path_matches(&self, request_path: &Value) -> bool {
        let request_path = if empty(request_path) {
            text(b"/")
        } else {
            request_path.clone()
        };
        let cookie_path = self.attributes.get("path");
        if matches!(cookie_path, Value::Null) {
            return true;
        }
        if matches!(
            request_path,
            Value::Array(_) | Value::Object { .. } | Value::Null
        ) {
            return false;
        }
        if cookie_path == request_path {
            return true;
        }
        let (cookie, request) = (string_of(&cookie_path), string_of(&request_path));
        if request.len() > cookie.len() && request.starts_with(&cookie) {
            if cookie.last() == Some(&b'/') {
                return true;
            }
            if request.get(cookie.len()) == Some(&b'/') {
                return true;
            }
        }
        false
    }

    /// `uri_matches( Iri $uri )`.
    pub fn uri_matches(&self, uri: &Iri) -> bool {
        if !self.domain_matches(&uri.magic_get(b"host")) {
            return false;
        }
        if !self.path_matches(&uri.magic_get(b"path")) {
            return false;
        }
        empty(&self.attributes.get("secure")) || uri.magic_get(b"scheme") == text(b"https")
    }

    /// `normalize()`.
    pub fn normalize(&mut self) -> bool {
        for (k, original) in self.attributes.pairs() {
            let mut value = original.clone();
            if let Key::String(name) = &k {
                value = self.normalize_attribute(name, &value);
            }
            if matches!(value, Value::Null) {
                self.attributes.unset(&k);
                continue;
            }
            if value != original {
                self.attributes.set(&k, value);
            }
        }
        true
    }

    /// `normalize_attribute( $name, $value )`.
    pub fn normalize_attribute(&self, name: &[u8], value: &Value) -> Value {
        match name.to_ascii_lowercase().as_slice() {
            b"expires" => {
                if matches!(value, Value::Int(_)) {
                    return value.clone();
                }
                strtotime(&string_of(value)).map_or(Value::Null, Value::Int)
            }
            b"max-age" => {
                if matches!(value, Value::Int(_)) {
                    return value.clone();
                }
                let digits = string_of(value);
                if !matches!(
                    wprs_php::pcre::preg_match(b"/^-?\\d+$/", &digits),
                    Ok(Some(_))
                ) {
                    return Value::Null;
                }
                let delta = Value::String(digits).to_int();
                Value::Int(if delta <= 0 {
                    0
                } else {
                    self.reference_time + delta
                })
            }
            b"domain" => {
                if empty(value) {
                    return Value::Null;
                }
                match value {
                    Value::String(s) if s.first() == Some(&b'.') => Value::String(s[1..].to_vec()),
                    other => other.clone(),
                }
            }
            _ => value.clone(),
        }
    }

    /// `format_for_header()`.
    pub fn format_for_header(&self) -> Vec<u8> {
        let mut out = self.name.clone();
        out.push(b'=');
        out.extend(&self.value);
        out
    }

    /// `format_for_set_cookie()`.
    pub fn format_for_set_cookie(&self) -> Vec<u8> {
        let mut out = self.format_for_header();
        if self.attributes.non_empty() {
            let parts: Vec<Vec<u8>> = self
                .attributes
                .pairs()
                .into_iter()
                .map(|(k, v)| match k {
                    Key::Int(_) => string_of(&v),
                    Key::String(name)
                        if matches!(
                            wprs_php::pcre::preg_match(
                                b"/^\\s*[+-]?(\\d+\\.?\\d*|\\.\\d+)([eE][+-]?\\d+)?\\s*$/",
                                &name
                            ),
                            Ok(Some(_))
                        ) =>
                    {
                        string_of(&v)
                    }
                    Key::String(name) => {
                        let mut part = name;
                        part.push(b'=');
                        part.extend(string_of(&v));
                        part
                    }
                })
                .collect();
            out.extend(b"; ");
            out.extend(parts.join(b"; ".as_slice()));
        }
        out
    }

    /// `parse( $cookie_header, $name, $reference_time )`.
    pub fn parse(
        cookie_header: &Value,
        name: &Value,
        reference_time: &Value,
    ) -> Result<Self, Thrown> {
        let Value::String(header) = cookie_header else {
            return Err(invalid_argument(
                CLASS,
                "parse",
                1,
                "$cookie_header",
                "string",
                cookie_header,
            ));
        };
        let Value::String(name) = name else {
            return Err(invalid_argument(CLASS, "parse", 2, "$name", "string", name));
        };
        let mut parts = split(header, b';', None);
        let kvparts = parts.remove(0);
        let (name, value) = if !empty(&Value::String(name.clone())) {
            (name.clone(), header.clone())
        } else if !kvparts.contains(&b'=') {
            (Vec::new(), kvparts.to_vec())
        } else {
            let kv = split(kvparts, b'=', Some(2));
            (kv[0].to_vec(), kv[1].to_vec())
        };
        let (name, value) = (trim(&name), trim(&value));
        let mut attributes = Dictionary::new(false, &Value::Array(PhpArray::new()))?;
        for part in parts {
            let (part_key, part_value) = if !part.contains(&b'=') {
                (part.to_vec(), Value::Bool(true))
            } else {
                let kv = split(part, b'=', Some(2));
                (kv[0].to_vec(), text(&trim(kv[1])))
            };
            attributes.offset_set(&Value::String(trim(&part_key)), &part_value)?;
        }
        let dict_value = Value::Object {
            class: "WpOrg\\Requests\\Utility\\CaseInsensitiveDictionary".to_owned(),
            properties: PhpArray::new(),
        };
        Self::new(
            &Value::String(name),
            &Value::String(value),
            Attrs::Dict(attributes),
            &dict_value,
            &Value::Array(PhpArray::new()),
            reference_time,
        )
    }

    /// The cookie as the oracle dumps it (timestamps of creation are left out).
    pub fn dump(&self) -> Value {
        let mut out = PhpArray::new();
        out.insert(key("name"), text(&self.name));
        out.insert(key("value"), text(&self.value));
        out.insert(key("attributes"), self.attributes.dump());
        out.insert(
            key("persistent"),
            self.flags
                .get(&key("persistent"))
                .cloned()
                .unwrap_or(Value::Null),
        );
        out.insert(
            key("host-only"),
            self.flags
                .get(&key("host-only"))
                .cloned()
                .unwrap_or(Value::Null),
        );
        // A time taken from the clock is reported as "now".
        let reference = if (self.reference_time - now()).abs() < 10 {
            text(b"now")
        } else {
            Value::Int(self.reference_time)
        };
        out.insert(key("reference_time"), reference);
        Value::Array(out)
    }
}

/// `Cookie::parse_from_headers( Headers $headers, $origin, $time )`.
pub fn parse_from_headers(
    headers: &Dictionary,
    origin: &Value,
    time: &Value,
) -> Result<Vec<(Vec<u8>, Cookie)>, Thrown> {
    let cookie_headers = headers.get_values(&text(b"Set-Cookie"))?;
    if empty(&cookie_headers) {
        return Ok(Vec::new());
    }
    let origin_iri = match origin {
        Value::Null => None,
        Value::Object { class, properties } if class == "WpOrg\\Requests\\Iri" => {
            Some(Iri::from_properties(properties))
        }
        other => {
            return Err(invalid_argument(
                CLASS,
                "parse_from_headers",
                2,
                "$origin",
                "WpOrg\\Requests\\Iri or null",
                other,
            ));
        }
    };
    let mut cookies: Vec<(Vec<u8>, Cookie)> = Vec::new();
    let Value::Array(list) = &cookie_headers else {
        return Ok(cookies);
    };
    for (_, header) in list.iter() {
        let mut parsed = Cookie::parse(header, &text(b""), time)?;
        let domain = parsed.attributes.get("domain");
        if empty(&domain) && origin_iri.is_some() {
            if let Some(iri) = &origin_iri {
                parsed
                    .attributes
                    .set(&key("domain"), iri.magic_get(b"host"));
            }
            parsed.flags.insert(key("host-only"), Value::Bool(true));
        } else {
            parsed.flags.insert(key("host-only"), Value::Bool(false));
        }
        let path = parsed.attributes.get("path");
        let path_is_valid = !empty(&path) && string_of(&path).first() == Some(&b'/');
        if !path_is_valid && let Some(iri) = &origin_iri {
            let path = string_of(&iri.magic_get(b"path"));
            let path = if path.first() != Some(&b'/')
                || path.iter().filter(|b| **b == b'/').count() == 1
            {
                b"/".to_vec()
            } else {
                let at = path.iter().rposition(|b| *b == b'/').unwrap_or(0);
                path[..at].to_vec()
            };
            parsed.attributes.set(&key("path"), Value::String(path));
        }
        if let Some(iri) = &origin_iri
            && !parsed.domain_matches(&iri.magic_get(b"host"))
        {
            continue;
        }
        let name = parsed.name.clone();
        match cookies.iter_mut().find(|(n, _)| *n == name) {
            Some(slot) => slot.1 = parsed,
            None => cookies.push((name, parsed)),
        }
    }
    Ok(cookies)
}

/// `WpOrg\Requests\Cookie\Jar`.
#[derive(Clone, Debug, Default)]
pub struct Jar {
    pub cookies: PhpArray,
}

/// A cookie carried as a PHP object value (so jars can hold it).
pub fn cookie_value(cookie: &Cookie) -> Value {
    let mut properties = PhpArray::new();
    properties.insert(key("name"), text(&cookie.name));
    properties.insert(key("value"), text(&cookie.value));
    properties.insert(key("attributes"), cookie.attributes.dump());
    properties.insert(
        key("dict"),
        Value::Bool(matches!(cookie.attributes, Attrs::Dict(_))),
    );
    properties.insert(key("flags"), Value::Array(cookie.flags.clone()));
    properties.insert(key("ref"), Value::Int(cookie.reference_time));
    Value::Object {
        class: CLASS.to_owned(),
        properties,
    }
}

/// The cookie a [`cookie_value`] object carries.
pub fn cookie_from_value(value: &Value) -> Option<Cookie> {
    let Value::Object { class, properties } = value else {
        return None;
    };
    if class != CLASS {
        return None;
    }
    let get = |n: &str| properties.get(&key(n)).cloned().unwrap_or(Value::Null);
    let attributes = match (get("dict"), get("attributes")) {
        (Value::Bool(true), data) => Attrs::Dict(Dictionary::new(false, &data).ok()?),
        (_, Value::Array(a)) => Attrs::Array(a),
        _ => Attrs::Array(PhpArray::new()),
    };
    let Value::Array(flags) = get("flags") else {
        return None;
    };
    Some(Cookie {
        name: string_of(&get("name")),
        value: string_of(&get("value")),
        attributes,
        flags,
        reference_time: get("ref").to_int(),
    })
}

impl Jar {
    /// `new Jar( $cookies )`.
    pub fn new(cookies: &Value) -> Result<Self, Thrown> {
        match cookies {
            Value::Array(a) => Ok(Self { cookies: a.clone() }),
            other => Err(invalid_argument(
                JAR,
                "__construct",
                1,
                "$cookies",
                "array",
                other,
            )),
        }
    }

    pub fn offset_exists(&self, offset: &Value) -> bool {
        !matches!(
            self.cookies.get(&offset_key(offset)),
            None | Some(Value::Null)
        )
    }

    pub fn offset_get(&self, offset: &Value) -> Value {
        match self.cookies.get(&offset_key(offset)) {
            None | Some(Value::Null) => Value::Null,
            Some(v) => v.clone(),
        }
    }

    pub fn offset_set(&mut self, offset: &Value, value: &Value) -> Result<(), Thrown> {
        if matches!(offset, Value::Null) {
            return Err(Thrown {
                class: "WpOrg\\Requests\\Exception",
                message: "Object is a dictionary, not a list".to_owned(),
            });
        }
        self.cookies.insert(offset_key(offset), value.clone());
        Ok(())
    }

    pub fn offset_unset(&mut self, offset: &Value) {
        self.cookies.remove(&offset_key(offset));
    }

    /// `register( HookManager $hooks )`.
    pub fn register(hooks: &mut Hooks) -> Result<(), Thrown> {
        let pair = |method: &str| {
            let mut p = PhpArray::new();
            p.insert(
                Key::Int(0),
                Value::Object {
                    class: JAR.to_owned(),
                    properties: PhpArray::new(),
                },
            );
            p.insert(Key::Int(1), text(method.as_bytes()));
            Value::Array(p)
        };
        hooks.register(
            &text(b"requests.before_request"),
            &pair("before_request"),
            &Value::Int(0),
        )?;
        hooks.register(
            &text(b"requests.before_redirect_check"),
            &pair("before_redirect_check"),
            &Value::Int(0),
        )
    }

    /// The dump of the cookies the jar holds.
    pub fn dump(&self) -> Value {
        Value::Array(self.cookies.clone())
    }
}

fn offset_key(offset: &Value) -> Key {
    match offset {
        Value::Int(i) => Key::Int(*i),
        Value::Bool(b) => Key::Int(i64::from(*b)),
        Value::Float(f) => Key::Int(*f as i64),
        Value::Null => key(""),
        other => Key::from_bytes(string_of(other)),
    }
}

impl Jar {
    /// `normalize_cookie( $cookie, $key )`.
    pub fn normalize_cookie(cookie: &Value, key_value: &Value) -> Result<Cookie, Thrown> {
        if let Some(c) = cookie_from_value(cookie) {
            return Ok(c);
        }
        Cookie::parse(cookie, key_value, &Value::Null)
    }

    /// `before_request( $url, &$headers, ... )`: the headers afterwards.
    pub fn before_request(&self, url: &Value, headers: &Value) -> Result<Value, Thrown> {
        let iri = match url {
            Value::Object { class, properties } if class == "WpOrg\\Requests\\Iri" => {
                Iri::from_properties(properties)
            }
            other => Iri::new(other)?,
        };
        let original = headers;
        let mut headers = match headers {
            Value::Array(h) => h.clone(),
            _ => PhpArray::new(),
        };
        if self.cookies.iter().next().is_none() {
            return Ok(original.clone());
        }
        {
            let mut sent: Vec<Vec<u8>> = Vec::new();
            for (k, cookie) in self.cookies.iter() {
                let key_value = match k {
                    Key::Int(i) => Value::Int(*i),
                    Key::String(s) => Value::String(s.clone()),
                };
                let cookie = Self::normalize_cookie(cookie, &key_value)?;
                if cookie.is_expired() {
                    continue;
                }
                if cookie.domain_matches(&iri.magic_get(b"host")) {
                    sent.push(cookie.format_for_header());
                }
            }
            headers.insert(key("Cookie"), Value::String(sent.join(b"; ".as_slice())));
        }
        Ok(Value::Array(headers))
    }

    /// `before_redirect_check( Response $response )` for a response with this
    /// `url` and these headers.
    pub fn before_redirect_check(
        &mut self,
        url: &Value,
        headers: &Dictionary,
    ) -> Result<(), Thrown> {
        let iri = match url {
            Value::Object { class, properties } if class == "WpOrg\\Requests\\Iri" => {
                Iri::from_properties(properties)
            }
            other => Iri::new(other)?,
        };
        let origin = Value::Object {
            class: "WpOrg\\Requests\\Iri".to_owned(),
            properties: match iri.properties() {
                Value::Array(a) => a,
                _ => PhpArray::new(),
            },
        };
        let parsed = parse_from_headers(headers, &origin, &Value::Null)?;
        // array_merge( $this->cookies, $cookies ): string keys replace, integer keys append.
        let mut merged = PhpArray::new();
        let mut next = 0i64;
        for (k, v) in self.cookies.iter() {
            match k {
                Key::Int(_) => {
                    merged.insert(Key::Int(next), v.clone());
                    next += 1;
                }
                Key::String(_) => merged.insert(k.clone(), v.clone()),
            }
        }
        for (name, cookie) in parsed {
            let k = Key::from_bytes(name);
            match k {
                Key::Int(_) => {
                    merged.insert(Key::Int(next), cookie_value(&cookie));
                    next += 1;
                }
                Key::String(_) => merged.insert(k, cookie_value(&cookie)),
            }
        }
        self.cookies = merged;
        Ok(())
    }
}
