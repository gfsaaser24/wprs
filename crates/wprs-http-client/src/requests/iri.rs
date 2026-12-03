//! `WpOrg\Requests\Iri`: an IRI split into its parts, normalised on every
//! change. Setters, getters and the magic accessors follow the PHP class,
//! including its static caches (`set_iri`, `set_authority` and `set_path` each
//! remember results by their argument alone).
use super::{Thrown, input_validator, invalid_argument, ipv6, string_of};
use std::cell::RefCell;
use std::collections::HashMap;
use wprs_php::{Key, PhpArray, Value};

type Bytes = Vec<u8>;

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

type IriCache = (
    Option<Bytes>,
    Option<Bytes>,
    Option<Bytes>,
    Option<i64>,
    Bytes,
    Option<Bytes>,
    Option<Bytes>,
    bool,
);
type AuthorityCache = (Option<Bytes>, Option<Bytes>, Option<i64>, bool);

thread_local! {
    static IRI_CACHE: RefCell<HashMap<Bytes, IriCache>> = RefCell::new(HashMap::new());
    static AUTHORITY_CACHE: RefCell<HashMap<Bytes, AuthorityCache>> = RefCell::new(HashMap::new());
    static PATH_CACHE: RefCell<HashMap<Bytes, (Bytes, Bytes)>> = RefCell::new(HashMap::new());
}

fn exception(message: &str, data: &[u8]) -> Thrown {
    let _ = data;
    Thrown {
        class: "WpOrg\\Requests\\Exception",
        message: message.to_owned(),
    }
}

fn is_authority_char(set: &[u8], byte: u8) -> bool {
    set.contains(&byte)
}

/// `strspn( $text, $mask, $offset )`.
fn strspn(text: &[u8], mask: &[u8], offset: usize) -> usize {
    text[offset.min(text.len())..]
        .iter()
        .take_while(|b| is_authority_char(mask, **b))
        .count()
}

/// `strcspn( $text, $mask, $offset )`.
fn strcspn(text: &[u8], mask: &[u8], offset: usize) -> usize {
    text[offset.min(text.len())..]
        .iter()
        .take_while(|b| !is_authority_char(mask, **b))
        .count()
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

fn rfind(haystack: &[u8], byte: u8) -> Option<usize> {
    haystack.iter().rposition(|b| *b == byte)
}

fn hex_pair(pair: &[u8]) -> u32 {
    pair.iter()
        .filter_map(|b| (*b as char).to_digit(16))
        .fold(0, |acc, d| acc * 16 + d)
}

/// `remove_dot_segments( $input )`.
pub fn remove_dot_segments(input: &[u8]) -> Bytes {
    let mut input = input.to_vec();
    let mut output: Bytes = Vec::new();
    let has = |s: &[u8], n: &[u8]| find(s, n, 0).is_some();
    while has(&input, b"./") || has(&input, b"/.") || input == b"." || input == b".." {
        if input.starts_with(b"../") {
            input = input[3..].to_vec();
        } else if input.starts_with(b"./") || input.starts_with(b"/./") {
            input = input[2..].to_vec();
        } else if input == b"/." {
            input = b"/".to_vec();
        } else if input.starts_with(b"/../") {
            input = input[3..].to_vec();
            output.truncate(rfind(&output, b'/').unwrap_or(0));
        } else if input == b"/.." {
            input = b"/".to_vec();
            output.truncate(rfind(&output, b'/').unwrap_or(0));
        } else if input == b"." || input == b".." {
            input.clear();
        } else if let Some(pos) = find(&input, b"/", 1) {
            output.extend_from_slice(&input[..pos]);
            input = input[pos..].to_vec();
        } else {
            output.extend_from_slice(&input);
            input.clear();
        }
    }
    output.extend(input);
    output
}

/// `sprintf( '%%%02X', $byte )`.
fn pct(byte: u8) -> Bytes {
    format!("%{byte:02X}").into_bytes()
}

/// `remove_iunreserved_percent_encoded( $regex_match )` for the matched run `%XX%XX...`.
pub fn remove_iunreserved_percent_encoded(matched: &[u8]) -> Bytes {
    let bytes: Vec<&[u8]> = matched.split(|b| *b == b'%').collect();
    let mut string: Bytes = Vec::new();
    let mut remaining = 0u32;
    let (mut start, mut valid, mut length, mut character) = (0usize, true, 0u32, 0u32);
    let len = bytes.len();
    let mut i = 1usize;
    while i < len {
        let value = hex_pair(bytes[i]);
        if remaining == 0 {
            start = i;
            valid = true;
            if value <= 0x7F {
                character = value;
                length = 1;
            } else if value & 0xE0 == 0xC0 {
                character = (value & 0x1F) << 6;
                length = 2;
                remaining = 1;
            } else if value & 0xF0 == 0xE0 {
                character = (value & 0x0F) << 12;
                length = 3;
                remaining = 2;
            } else if value & 0xF8 == 0xF0 {
                character = (value & 0x07) << 18;
                length = 4;
                remaining = 3;
            } else {
                valid = false;
                remaining = 0;
            }
        } else if value & 0xC0 == 0x80 {
            remaining -= 1;
            character |= (value & 0x3F) << (remaining * 6);
        } else {
            valid = false;
            remaining = 0;
            i -= 1;
        }
        if remaining == 0 {
            let reject = !valid
                || (length > 1 && character <= 0x7F)
                || (length > 2 && character <= 0x7FF)
                || (length > 3 && character <= 0xFFFF)
                || !(0x2D..=0xEFFFD).contains(&character)
                || (character & 0xFFFE) == 0xFFFE
                || (0xFDD0..=0xFDEF).contains(&character)
                || character == 0x2F
                || (character > 0x39 && character < 0x41)
                || (character > 0x5A && character < 0x61)
                || (character > 0x7A && character < 0x7E)
                || (character > 0x7E && character < 0xA0)
                || (character > 0xD7FF && character < 0xF900);
            for part in &bytes[start..=i] {
                if reject {
                    string.push(b'%');
                    string.extend(part.to_ascii_uppercase());
                } else {
                    string.push(hex_pair(part) as u8);
                }
            }
        }
        i += 1;
    }
    if remaining > 0 {
        for part in &bytes[start..len] {
            string.push(b'%');
            string.extend(part.to_ascii_uppercase());
        }
    }
    string
}

/// `replace_invalid_with_pct_encoding( $text, $extra_chars, $iprivate )`.
pub fn replace_invalid_with_pct_encoding(text: &[u8], extra_chars: &[u8], iprivate: bool) -> Bytes {
    // preg_replace_callback( '/(?:%[A-Fa-f0-9]{2})+/', remove_iunreserved_percent_encoded )
    let triple_at = |text: &[u8], at: usize| {
        text.get(at) == Some(&b'%')
            && text.get(at + 1).is_some_and(u8::is_ascii_hexdigit)
            && text.get(at + 2).is_some_and(u8::is_ascii_hexdigit)
    };
    let mut decoded: Bytes = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let mut j = i;
        while triple_at(text, j) {
            j += 3;
        }
        if j > i {
            decoded.extend(remove_iunreserved_percent_encoded(&text[i..j]));
            i = j;
        } else {
            decoded.push(text[i]);
            i += 1;
        }
    }
    // preg_replace( '/%(?![A-Fa-f0-9]{2})/', '%25' )
    let mut text: Bytes = Vec::with_capacity(decoded.len());
    for (at, byte) in decoded.iter().enumerate() {
        let triple = decoded.get(at + 1).is_some_and(u8::is_ascii_hexdigit)
            && decoded.get(at + 2).is_some_and(u8::is_ascii_hexdigit);
        if *byte == b'%' && !triple {
            text.extend(b"%25");
        } else {
            text.push(*byte);
        }
    }
    let mut mask = extra_chars.to_vec();
    mask.extend(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~%");
    let mut position = 0usize;
    let mut strlen = text.len();
    loop {
        position += strspn(&text, &mask, position);
        if position >= strlen {
            break;
        }
        let value = u32::from(text[position]);
        let start = position;
        let mut valid = true;
        let (mut character, length, mut remaining);
        if value & 0xE0 == 0xC0 {
            character = (value & 0x1F) << 6;
            length = 2;
            remaining = 1;
        } else if value & 0xF0 == 0xE0 {
            character = (value & 0x0F) << 12;
            length = 3;
            remaining = 2;
        } else if value & 0xF8 == 0xF0 {
            character = (value & 0x07) << 18;
            length = 4;
            remaining = 3;
        } else {
            character = 0;
            valid = false;
            length = 1;
            remaining = 0;
        }
        if remaining > 0 {
            if position + length <= strlen {
                position += 1;
                while remaining > 0 {
                    let value = u32::from(text[position]);
                    if value & 0xC0 == 0x80 {
                        remaining -= 1;
                        character |= (value & 0x3F) << (remaining * 6);
                    } else {
                        valid = false;
                        position -= 1;
                        break;
                    }
                    position += 1;
                }
            } else {
                position = strlen - 1;
                valid = false;
            }
        }
        let invalid = !valid
            || (length > 1 && character <= 0x7F)
            || (length > 2 && character <= 0x7FF)
            || (length > 3 && character <= 0xFFFF)
            || (character & 0xFFFE) == 0xFFFE
            || (0xFDD0..=0xFDEF).contains(&character)
            || (((character > 0xD7FF && character < 0xF900)
                || !(0xA0..=0xEFFFD).contains(&character))
                && (!iprivate || !(0xE000..=0x10FFFD).contains(&character)));
        if invalid {
            if valid {
                position -= 1;
            }
            let mut j = start;
            while j <= position {
                let replacement = pct(text[j]);
                text.splice(j..=j, replacement);
                j += 2;
                position += 2;
                strlen += 2;
                j += 1;
            }
        }
    }
    text
}

const NORMALIZATION: [(&str, &str, &str); 5] = [
    ("acap", "port", "674"),
    ("dict", "port", "2628"),
    ("file", "ihost", "localhost"),
    ("http", "port", "80"),
    ("https", "port", "443"),
];

fn normalization_for(scheme: &[u8], name: &str) -> Option<&'static str> {
    NORMALIZATION
        .iter()
        .find(|(s, n, _)| s.as_bytes() == scheme && *n == name)
        .map(|(_, _, v)| *v)
}

/// A nullable string setter argument (`null`, a string, or an integer).
fn arg(value: &Value) -> Option<Bytes> {
    match value {
        Value::Null => None,
        other => Some(string_of(other)),
    }
}

/// `(int) $digits` for a string of digits (saturating like PHP).
fn to_int(digits: &[u8]) -> i64 {
    let mut value: i64 = 0;
    for d in digits {
        value = value.saturating_mul(10).saturating_add(i64::from(d - b'0'));
    }
    value
}

impl Iri {
    /// `new Iri( $iri )`.
    pub fn new(iri: &Value) -> Result<Self, Thrown> {
        if !matches!(iri, Value::Null) && !input_validator::is_string_or_stringable(iri) {
            return Err(invalid_argument(
                "WpOrg\\Requests\\Iri",
                "__construct",
                1,
                "$iri",
                "string|Stringable|null",
                iri,
            ));
        }
        let mut this = Self::default();
        this.set_iri(arg(iri).as_deref())?;
        Ok(this)
    }

    /// `parse_iri( $iri )`: the `$match` array exactly as PHP builds it (named
    /// groups before their numbers, unmatched trailing groups missing, then the
    /// normalised `scheme`, `authority`, `path`, `query` and `fragment`).
    pub fn parse_iri_array(iri: &[u8]) -> Result<PhpArray, Thrown> {
        let trimmed = {
            let is_trim = |b: &u8| matches!(b, 0x20 | 0x09 | 0x0A | 0x0C | 0x0D);
            let start = iri.iter().position(|b| !is_trim(b)).unwrap_or(iri.len());
            let end = iri
                .iter()
                .rposition(|b| !is_trim(b))
                .map_or(start, |e| e + 1);
            &iri[start..end]
        };
        let pattern = b"/^((?P<scheme>[^:\\/?#]+):)?(\\/\\/(?P<authority>[^\\/?#]*))?(?P<path>[^?#]*)(\\?(?P<query>[^#]*))?(#(?P<fragment>.*))?$/";
        let groups = match wprs_php::pcre::preg_match(pattern, trimmed) {
            Ok(Some(groups)) => groups,
            _ => return Err(exception("Cannot parse supplied IRI", trimmed)),
        };
        let text = |n: usize| -> Option<Bytes> {
            groups
                .get(n)
                .copied()
                .flatten()
                .map(|(s, e)| trimmed[s..e].to_vec())
        };
        let last = (0..groups.len())
            .rev()
            .find(|n| groups[*n].is_some())
            .unwrap_or(0);
        let named = |n: usize| match n {
            2 => Some("scheme"),
            4 => Some("authority"),
            5 => Some("path"),
            7 => Some("query"),
            9 => Some("fragment"),
            _ => None,
        };
        let string = |n: usize| Value::String(text(n).unwrap_or_default());
        let mut array = PhpArray::new();
        for n in 0..=last {
            if let Some(name) = named(n) {
                array.insert(Key::from_bytes(name.as_bytes().to_vec()), string(n));
            }
            array.insert(Key::Int(n as i64), string(n));
        }
        let get = |array: &PhpArray, n: i64| array.get(&Key::Int(n)).cloned();
        let set = |array: &mut PhpArray, name: &str, value: Value| {
            array.insert(Key::from_bytes(name.as_bytes().to_vec()), value)
        };
        if get(&array, 1) == Some(Value::String(Vec::new())) {
            set(&mut array, "scheme", Value::Null);
        }
        if get(&array, 3).is_none_or(|v| v == Value::String(Vec::new())) {
            set(&mut array, "authority", Value::Null);
        }
        if get(&array, 5).is_none() {
            set(&mut array, "path", Value::String(Vec::new()));
        }
        if get(&array, 6).is_none_or(|v| v == Value::String(Vec::new())) {
            set(&mut array, "query", Value::Null);
        }
        if get(&array, 8).is_none_or(|v| v == Value::String(Vec::new())) {
            set(&mut array, "fragment", Value::Null);
        }
        Ok(array)
    }

    /// `parse_iri( $iri )`: scheme, authority, path, query, fragment.
    #[allow(clippy::type_complexity)]
    pub fn parse_iri(
        iri: &[u8],
    ) -> Result<
        (
            Option<Bytes>,
            Option<Bytes>,
            Bytes,
            Option<Bytes>,
            Option<Bytes>,
        ),
        Thrown,
    > {
        let array = Self::parse_iri_array(iri)?;
        let part = |name: &str| match array.get(&Key::from_bytes(name.as_bytes().to_vec())) {
            Some(Value::String(s)) => Some(s.clone()),
            _ => None,
        };
        Ok((
            part("scheme"),
            part("authority"),
            part("path").unwrap_or_default(),
            part("query"),
            part("fragment"),
        ))
    }

    /// `scheme_normalization()`.
    pub fn scheme_normalization(&mut self) {
        if let Some(scheme) = self.scheme.clone() {
            if normalization_for(&scheme, "iuserinfo")
                .is_some_and(|v| self.iuserinfo.as_deref() == Some(v.as_bytes()))
            {
                self.iuserinfo = None;
            }
            if normalization_for(&scheme, "ihost")
                .is_some_and(|v| self.ihost.as_deref() == Some(v.as_bytes()))
            {
                self.ihost = None;
            }
            if normalization_for(&scheme, "port")
                .is_some_and(|v| self.port == v.parse::<i64>().ok())
            {
                self.port = None;
            }
        }
        // isset( $this->ihost ) && empty( $this->ipath ): '' and '0' are empty.
        if self.ihost.is_some() && (self.ipath.is_empty() || self.ipath == b"0") {
            self.ipath = b"/".to_vec();
        }
    }

    /// `is_valid()`.
    pub fn is_valid(&self) -> bool {
        let is_authority = self.iuserinfo.is_some() || self.ihost.is_some() || self.port.is_some();
        let colon_before_slash = match find(&self.ipath, b"/", 0) {
            None => true,
            Some(slash) => find(&self.ipath, b":", 0).is_some_and(|colon| colon < slash),
        };
        !(!self.ipath.is_empty()
            && ((is_authority && self.ipath[0] != b'/')
                || (self.scheme.is_none()
                    && !is_authority
                    && find(&self.ipath, b":", 0).is_some()
                    && colon_before_slash)))
    }

    /// `set_iri( $iri )`.
    pub fn set_iri(&mut self, iri: Option<&[u8]>) -> Result<bool, Thrown> {
        let Some(iri) = iri else {
            return Ok(true);
        };
        if let Some(hit) = IRI_CACHE.with(|c| c.borrow().get(iri).cloned()) {
            self.scheme = hit.0;
            self.iuserinfo = hit.1;
            self.ihost = hit.2;
            self.port = hit.3;
            self.ipath = hit.4;
            self.iquery = hit.5;
            self.ifragment = hit.6;
            return Ok(hit.7);
        }
        let (scheme, authority, path, query, fragment) = Self::parse_iri(iri)?;
        let ok = self.set_scheme(scheme.as_deref())
            && self.set_authority(authority.as_deref())?
            && self.set_path(Some(&path))
            && self.set_query(query.as_deref())
            && self.set_fragment(fragment.as_deref());
        IRI_CACHE.with(|c| {
            c.borrow_mut().insert(
                iri.to_vec(),
                (
                    self.scheme.clone(),
                    self.iuserinfo.clone(),
                    self.ihost.clone(),
                    self.port,
                    self.ipath.clone(),
                    self.iquery.clone(),
                    self.ifragment.clone(),
                    ok,
                ),
            );
        });
        Ok(ok)
    }

    /// `set_scheme( $scheme )`.
    pub fn set_scheme(&mut self, scheme: Option<&[u8]>) -> bool {
        match scheme {
            None => {
                self.scheme = None;
                true
            }
            Some(s) => {
                // preg_match( '/^[A-Za-z][0-9A-Za-z+\-.]*$/' ): `$` also matches before a final newline.
                let ok = matches!(
                    wprs_php::pcre::preg_match(b"/^[A-Za-z][0-9A-Za-z+\\-.]*$/", s),
                    Ok(Some(_))
                );
                if ok {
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
    pub fn set_authority(&mut self, authority: Option<&[u8]>) -> Result<bool, Thrown> {
        let Some(authority) = authority else {
            self.iuserinfo = None;
            self.ihost = None;
            self.port = None;
            return Ok(true);
        };
        if let Some(hit) = AUTHORITY_CACHE.with(|c| c.borrow().get(authority).cloned()) {
            self.iuserinfo = hit.0;
            self.ihost = hit.1;
            self.port = hit.2;
            return Ok(hit.3);
        }
        let mut remaining = authority;
        let iuserinfo = match rfind(remaining, b'@') {
            Some(end) => {
                let info = remaining[..end].to_vec();
                remaining = &remaining[end + 1..];
                Some(info)
            }
            None => None,
        };
        let from = find(remaining, b"]", 0).filter(|at| *at != 0).unwrap_or(0);
        let port = match find(remaining, b":", from) {
            Some(start) => {
                let port = remaining[start + 1..].to_vec();
                remaining = &remaining[..start];
                if port.is_empty() { None } else { Some(port) }
            }
            None => None,
        };
        let ok = self.set_userinfo(iuserinfo.as_deref())
            && self.set_host(Some(remaining))?
            && self.set_port(port.as_deref());
        AUTHORITY_CACHE.with(|c| {
            c.borrow_mut().insert(
                authority.to_vec(),
                (self.iuserinfo.clone(), self.ihost.clone(), self.port, ok),
            );
        });
        Ok(ok)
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
            if ipv6::check_ipv6(&inner)? {
                let mut host = b"[".to_vec();
                host.extend(ipv6::compress(&inner)?);
                host.push(b']');
                self.ihost = Some(host);
            } else {
                self.ihost = None;
                return Ok(false);
            }
        } else {
            let mut host = replace_invalid_with_pct_encoding(ihost, b"!$&'()*+,;=", false);
            let mut position = 0usize;
            let strlen = host.len();
            loop {
                position += strcspn(&host, b"ABCDEFGHIJKLMNOPQRSTUVWXYZ%", position);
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
        if strspn(port, b"0123456789", 0) == port.len() {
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
        let index = usize::from(self.scheme.is_some());
        let (valid, removed) = match PATH_CACHE.with(|c| c.borrow().get(ipath).cloned()) {
            Some(hit) => hit,
            None => {
                let valid = replace_invalid_with_pct_encoding(ipath, b"!$&'()*+,;=@:/", false);
                let removed = remove_dot_segments(&valid);
                PATH_CACHE.with(|c| {
                    c.borrow_mut()
                        .insert(ipath.to_vec(), (valid.clone(), removed.clone()))
                });
                (valid, removed)
            }
        };
        self.ipath = if index == 1 { removed } else { valid };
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

    /// `to_uri( $iri )` for a string (`None` is PHP `false`).
    pub fn to_uri(iri: Option<&[u8]>) -> Option<Bytes> {
        let iri = iri?;
        let mut out = Vec::with_capacity(iri.len());
        for b in iri {
            if *b >= 0x80 {
                out.extend(pct(*b));
            } else {
                out.push(*b);
            }
        }
        Some(out)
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
        if let Some(port) = self.port {
            out.push(b':');
            out.extend(port.to_string().into_bytes());
        }
        Some(out)
    }

    /// `get_authority()`.
    pub fn get_authority(&self) -> Option<Bytes> {
        self.get_iauthority().and_then(|a| Self::to_uri(Some(&a)))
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
        if let Some(authority) = self.get_iauthority() {
            iri.extend(b"//");
            iri.extend(authority);
        }
        iri.extend(&self.ipath);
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
    pub fn get_uri(&self) -> Option<Bytes> {
        Self::to_uri(self.get_iri().as_deref())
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
                for (scheme, prop, value) in NORMALIZATION {
                    let key = Key::from_bytes(scheme.as_bytes().to_vec());
                    let mut entry = match table.get(&key) {
                        Some(Value::Array(a)) => a.clone(),
                        _ => PhpArray::new(),
                    };
                    let v = if prop == "ihost" {
                        Value::String(value.as_bytes().to_vec())
                    } else {
                        Value::Int(value.parse().unwrap_or(0))
                    };
                    entry.insert(Key::from_bytes(prop.as_bytes().to_vec()), v);
                    table.insert(key, Value::Array(entry));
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
            let bytes = match text.as_str() {
                "iri" => self.get_iri(),
                "uri" => self.get_uri(),
                "iauthority" => self.get_iauthority(),
                _ => self.get_authority(),
            };
            match (text.as_str(), bytes) {
                ("iri" | "uri", None) => Value::Bool(false),
                (_, bytes) => bytes.map_or(Value::Null, Value::String),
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
            && let Some(default) = normalization_for(scheme, &resolved)
        {
            return if resolved == "port" {
                Value::Int(default.parse().unwrap_or(0))
            } else {
                Value::String(default.as_bytes().to_vec())
            };
        }
        value
    }

    /// `__isset( $name )`.
    pub fn magic_isset(&self, name: &[u8]) -> bool {
        let lower = name.to_ascii_lowercase();
        if matches!(
            lower.as_slice(),
            b"iri" | b"uri" | b"iauthority" | b"authority"
        ) {
            return true;
        }
        let text = String::from_utf8_lossy(name).into_owned();
        !matches!(self.prop(&text), None | Some(Value::Null))
    }

    /// The setter `__set( $name, $value )` and `__unset( $name )` reach.
    fn call_setter(&mut self, which: &str, value: Option<Bytes>) -> Result<(), Thrown> {
        match which {
            "iri" => {
                self.set_iri(value.as_deref())?;
            }
            "scheme" => {
                self.set_scheme(value.as_deref());
            }
            "authority" => {
                self.set_authority(value.as_deref())?;
            }
            "userinfo" => {
                self.set_userinfo(value.as_deref());
            }
            "host" => {
                self.set_host(value.as_deref())?;
            }
            "port" => {
                self.set_port(value.as_deref());
            }
            "path" => {
                self.set_path(value.as_deref());
            }
            "query" => {
                self.set_query(value.as_deref());
            }
            "fragment" => {
                self.set_fragment(value.as_deref());
            }
            _ => {}
        }
        Ok(())
    }

    /// `__set( $name, $value )`.
    pub fn magic_set(&mut self, name: &[u8], value: &Value) -> Result<(), Thrown> {
        let lower = String::from_utf8_lossy(&name.to_ascii_lowercase()).into_owned();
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
        if METHODS.contains(&lower.as_str()) {
            return self.call_setter(&lower, arg(value));
        }
        let text = String::from_utf8_lossy(name).into_owned();
        if matches!(
            text.as_str(),
            "iauthority" | "iuserinfo" | "ihost" | "ipath" | "iquery" | "ifragment"
        ) {
            return self.call_setter(&text[1..], arg(value));
        }
        Ok(())
    }

    /// `__unset( $name )`: the setter gets an empty string.
    pub fn magic_unset(&mut self, name: &[u8]) -> Result<(), Thrown> {
        let lower = String::from_utf8_lossy(&name.to_ascii_lowercase()).into_owned();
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
        if METHODS.contains(&lower.as_str()) {
            return self.call_setter(&lower, Some(Vec::new()));
        }
        Ok(())
    }

    /// `Iri::absolutize( $base, $relative )`: `None` is `false`.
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
                    } else if let Some(last) = rfind(&base.ipath, b'/') {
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

    /// An argument of `absolutize()`: an Iri object or a string to parse.
    fn coerce(value: &Value) -> Result<Iri, Thrown> {
        match value {
            Value::Object { class, properties } if class == "WpOrg\\Requests\\Iri" => {
                Ok(Iri::from_properties(properties))
            }
            other => Iri::new(other),
        }
    }

    /// An Iri object carried through the transport as its seven properties.
    pub fn from_properties(properties: &PhpArray) -> Iri {
        let get = |name: &str| properties.get(&Key::from_bytes(name.as_bytes().to_vec()));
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
            out.insert(
                Key::from_bytes(name.as_bytes().to_vec()),
                self.prop(name).unwrap_or(Value::Null),
            );
        }
        Value::Array(out)
    }
}
