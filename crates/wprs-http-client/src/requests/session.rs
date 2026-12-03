//! `WpOrg\Requests\Session` (its option store and request merging) and the
//! static helpers of `WpOrg\Requests\Requests` that do not need a transport.
use super::dictionary::Dictionary;
use super::iri::Iri;
use super::{Thrown, input_validator, invalid_argument, string_of, zend_type};
use wprs_php::{Key, PhpArray, Value};

const SESSION: &str = "WpOrg\\Requests\\Session";
const REQUESTS: &str = "WpOrg\\Requests\\Requests";

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn offset(name: &Value) -> Key {
    match name {
        Value::Int(i) => Key::Int(*i),
        Value::Bool(b) => Key::Int(i64::from(*b)),
        Value::Float(f) => Key::Int(*f as i64),
        Value::Null => key(""),
        other => Key::from_bytes(string_of(other)),
    }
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

/// `array_merge( $a, $b )`: string keys replace, integer keys append.
pub fn array_merge(a: &PhpArray, b: &PhpArray) -> PhpArray {
    let mut out = PhpArray::new();
    let mut next = 0i64;
    for source in [a, b] {
        for (k, v) in source.iter() {
            match k {
                Key::Int(_) => {
                    out.insert(Key::Int(next), v.clone());
                    next += 1;
                }
                Key::String(_) => out.insert(k.clone(), v.clone()),
            }
        }
    }
    out
}

fn jar() -> Value {
    Value::Object {
        class: "WpOrg\\Requests\\Cookie\\Jar".to_owned(),
        properties: PhpArray::new(),
    }
}

#[derive(Clone, Debug)]
pub struct Session {
    pub url: Value,
    pub headers: Value,
    pub data: Value,
    pub options: PhpArray,
}

impl Session {
    /// `new Session( $url, $headers, $data, $options )`.
    pub fn new(
        url: &Value,
        headers: &Value,
        data: &Value,
        options: &Value,
    ) -> Result<Self, Thrown> {
        if !matches!(url, Value::Null) && !input_validator::is_string_or_stringable(url) {
            return Err(invalid_argument(
                SESSION,
                "__construct",
                1,
                "$url",
                "string|Stringable|null",
                url,
            ));
        }
        for (position, name, value) in [
            (2, "$headers", headers),
            (3, "$data", data),
            (4, "$options", options),
        ] {
            if !matches!(value, Value::Array(_)) {
                return Err(invalid_argument(
                    SESSION,
                    "__construct",
                    position,
                    name,
                    "array",
                    value,
                ));
            }
        }
        let Value::Array(options) = options else {
            unreachable!()
        };
        let mut options = options.clone();
        if options.get(&key("cookies")).is_none_or(empty) {
            options.insert(key("cookies"), jar());
        }
        Ok(Self {
            url: url.clone(),
            headers: headers.clone(),
            data: data.clone(),
            options,
        })
    }

    /// `__get( $name )`.
    pub fn get(&self, name: &Value) -> Value {
        match self.options.get(&offset(name)) {
            None | Some(Value::Null) => Value::Null,
            Some(v) => v.clone(),
        }
    }

    /// `__set( $name, $value )`.
    pub fn set(&mut self, name: &Value, value: &Value) {
        self.options.insert(offset(name), value.clone());
    }

    /// `__isset( $name )`.
    pub fn is_set(&self, name: &Value) -> bool {
        !matches!(self.options.get(&offset(name)), None | Some(Value::Null))
    }

    /// `__unset( $name )`.
    pub fn unset(&mut self, name: &Value) {
        self.options.remove(&offset(name));
    }

    /// `__wakeup()`.
    pub fn wakeup() -> Thrown {
        Thrown {
            class: "LogicException",
            message: format!("{SESSION} should never be unserialized"),
        }
    }

    /// `merge_request( $request, $merge_options )`.
    pub fn merge_request(&self, request: &Value, merge_options: bool) -> Result<Value, Thrown> {
        let mut request = match request {
            Value::Array(a) => a.clone(),
            _ => PhpArray::new(),
        };
        let get = |r: &PhpArray, name: &str| r.get(&key(name)).cloned().unwrap_or(Value::Null);
        let array_merge_error = |given: &Value| Thrown {
            class: "TypeError",
            message: format!(
                "array_merge(): Argument #2 must be of type array, {} given",
                zend_type(given)
            ),
        };
        if !matches!(self.url, Value::Null) {
            let relative = get(&request, "url");
            let uri = match Iri::absolutize(&self.url, &relative) {
                Ok(Some(iri)) => iri.get_uri().map_or(Value::Bool(false), Value::String),
                _ => Value::Null,
            };
            request.insert(key("url"), uri);
        }
        if empty(&get(&request, "headers")) {
            request.insert(key("headers"), Value::Array(PhpArray::new()));
        }
        let given = get(&request, "headers");
        let Value::Array(given_headers) = &given else {
            return Err(array_merge_error(&given));
        };
        let merged = match &self.headers {
            Value::Array(own) => array_merge(own, given_headers),
            _ => PhpArray::new(),
        };
        request.insert(key("headers"), Value::Array(merged));
        let data = get(&request, "data");
        if empty(&data) {
            if let Value::Array(_) = self.data {
                request.insert(key("data"), self.data.clone());
            }
        } else if let (Value::Array(given), Value::Array(own)) = (&data, &self.data) {
            request.insert(key("data"), Value::Array(array_merge(own, given)));
        }
        if merge_options {
            let given = get(&request, "options");
            let Value::Array(given_options) = &given else {
                return Err(array_merge_error(&given));
            };
            let mut options = array_merge(&self.options, given_options);
            options.remove(&key("type"));
            request.insert(key("options"), Value::Array(options));
        }
        Ok(Value::Array(request))
    }
}

/// `Requests::flatten( $dictionary )`.
pub fn flatten(dictionary: &Value) -> Result<Value, Thrown> {
    if !input_validator::is_iterable(dictionary) {
        return Err(invalid_argument(
            REQUESTS,
            "flatten",
            1,
            "$dictionary",
            "iterable",
            dictionary,
        ));
    }
    let mut out = PhpArray::new();
    if let Value::Array(items) = dictionary {
        for (i, (k, v)) in items.iter().enumerate() {
            let name = match k {
                Key::Int(n) => n.to_string().into_bytes(),
                Key::String(s) => s.clone(),
            };
            let mut line = name;
            line.extend(b": ");
            line.extend(match v {
                Value::Array(_) => b"Array".to_vec(),
                other => other.to_string_bytes(),
            });
            out.insert(Key::Int(i as i64), Value::String(line));
        }
    }
    Ok(Value::Array(out))
}

/// The chunk-size line at the start of `text`: where the line ends and where its hex digits end.
fn chunk_header(text: &[u8]) -> Option<(usize, usize)> {
    // /^([0-9a-f]+)(?:;(?:[\w-]*)(?:=(?:(?:[\w-]*)*|"(?:[^\r\n])*"))?)*\r\n/i
    let groups = wprs_php::pcre::preg_match(
        b"/^([0-9a-f]+)(?:;(?:[\\w-]*)(?:=(?:(?:[\\w-]*)*|\"(?:[^\\r\\n])*\"))?)*\\r\\n/i",
        text,
    )
    .ok()??;
    let whole = groups.first().copied().flatten()?;
    let hex = groups.get(1).copied().flatten()?;
    Some((whole.1, hex.1))
}

fn trim(bytes: &[u8]) -> &[u8] {
    wprs_php::functions::trim_default(bytes)
}

/// `Requests::decode_chunked( $data )`.
pub fn decode_chunked(data: &[u8]) -> Vec<u8> {
    if chunk_header(trim(data)).is_none() {
        return data.to_vec();
    }
    let mut decoded: Vec<u8> = Vec::new();
    let mut encoded: Vec<u8> = data.to_vec();
    loop {
        let Some((header_end, hex_end)) = chunk_header(&encoded) else {
            return data.to_vec();
        };
        let hex = trim(&encoded[..hex_end]);
        // hexdec(): hex digits only here; values beyond an int saturate to a float (never 0).
        let mut length: u64 = 0;
        let mut overflow = false;
        for d in hex.iter().filter_map(|b| (*b as char).to_digit(16)) {
            match length
                .checked_mul(16)
                .and_then(|v| v.checked_add(u64::from(d)))
            {
                Some(v) if v <= i64::MAX as u64 => length = v,
                _ => overflow = true,
            }
        }
        if length == 0 && !overflow {
            return decoded;
        }
        let length = if overflow {
            usize::MAX / 4
        } else {
            length as usize
        };
        let start = header_end.min(encoded.len());
        let end = start.saturating_add(length).min(encoded.len());
        decoded.extend(&encoded[start..end]);
        let next = header_end.saturating_add(length).saturating_add(2);
        encoded = encoded.get(next..).unwrap_or_default().to_vec();
        if trim(&encoded) == b"0" || encoded.is_empty() || encoded == b"0" {
            return decoded;
        }
    }
}

/// zlib's inflate as PHP's gzdecode/gzinflate/gzuncompress drive it: the
/// output so far when the input ends early, `None` on corrupt data.
fn inflate(data: &[u8], mode: Mode) -> Option<Vec<u8>> {
    use flate2::{Decompress, FlushDecompress, Status};
    if matches!(mode, Mode::Gzip) {
        return gunzip(data);
    }
    let mut decoder = match mode {
        Mode::Zlib => Decompress::new(true),
        _ => Decompress::new(false),
    };
    let mut out: Vec<u8> = Vec::with_capacity(data.len() * 4 + 64);
    loop {
        let before_in = decoder.total_in();
        let before_out = decoder.total_out();
        if out.capacity() == out.len() {
            out.reserve(out.len().max(4096));
        }
        match decoder.decompress_vec(&data[before_in as usize..], &mut out, FlushDecompress::None) {
            Ok(Status::StreamEnd) => return Some(out),
            Ok(_) => {
                if decoder.total_in() == before_in
                    && decoder.total_out() == before_out
                    && out.capacity() > out.len()
                {
                    // The input ended before the stream did: PHP reports failure.
                    return None;
                }
            }
            Err(_) => return None,
        }
    }
}

/// gzip framing around a raw inflate: header checks, then the CRC and length
/// trailer when it is there.
fn gunzip(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 10 || data[0] != 0x1f || data[1] != 0x8b || data[2] != 8 || data[3] & 0xE0 != 0
    {
        return None;
    }
    let flags = data[3];
    let mut at = 10usize;
    if flags & 4 != 0 {
        let xlen = usize::from(u16::from_le_bytes([*data.get(at)?, *data.get(at + 1)?]));
        at += 2 + xlen;
    }
    for bit in [8u8, 16u8] {
        if flags & bit != 0 {
            at += data.get(at..)?.iter().position(|b| *b == 0)? + 1;
        }
    }
    if flags & 2 != 0 {
        at += 2;
    }
    let body = data.get(at..)?;
    let mut decoder = flate2::Decompress::new(false);
    let mut out: Vec<u8> = Vec::with_capacity(body.len() * 4 + 64);
    loop {
        let (before_in, before_out) = (decoder.total_in(), decoder.total_out());
        if out.capacity() == out.len() {
            out.reserve(out.len().max(4096));
        }
        match decoder.decompress_vec(
            &body[before_in as usize..],
            &mut out,
            flate2::FlushDecompress::None,
        ) {
            Ok(flate2::Status::StreamEnd) => break,
            Ok(_) => {
                if decoder.total_in() == before_in
                    && decoder.total_out() == before_out
                    && out.capacity() > out.len()
                {
                    // The input ended before the stream did: PHP reports failure.
                    return None;
                }
            }
            Err(_) => return None,
        }
    }
    let trailer = body.get(decoder.total_in() as usize..)?;
    // zlib's gzip trailer is read leniently: one missing byte still succeeds.
    if trailer.len() < 7 {
        return None;
    }
    if trailer.len() >= 8 {
        let mut crc = flate2::Crc::new();
        crc.update(&out);
        let stored_crc = u32::from_le_bytes([trailer[0], trailer[1], trailer[2], trailer[3]]);
        let stored_len = u32::from_le_bytes([trailer[4], trailer[5], trailer[6], trailer[7]]);
        if crc.sum() != stored_crc || stored_len != out.len() as u32 {
            return None;
        }
    }
    Some(out)
}

#[derive(Clone, Copy)]
enum Mode {
    Gzip,
    Zlib,
    Raw,
}

fn gz_decode(data: &[u8]) -> Option<Vec<u8>> {
    inflate(data, Mode::Gzip)
}

pub fn gz_inflate(data: &[u8]) -> Option<Vec<u8>> {
    inflate(data, Mode::Raw)
}

fn gz_uncompress(data: &[u8]) -> Option<Vec<u8>> {
    inflate(data, Mode::Zlib)
}

/// `Requests::compatible_gzinflate( $gz_data )`: `None` is `false`.
pub fn compatible_gzinflate(gz_data: &[u8]) -> Option<Vec<u8>> {
    if trim(gz_data).is_empty() {
        return None;
    }
    if gz_data.starts_with(&[0x1f, 0x8b, 0x08]) {
        let mut i = 10usize;
        let flg = gz_data.get(3).copied().unwrap_or(0);
        if flg > 0 {
            if flg & 4 != 0 {
                let xlen = gz_data
                    .get(i..i + 2)
                    .map_or(0, |b| usize::from(u16::from_le_bytes([b[0], b[1]])));
                i += 2 + xlen;
            }
            let after_nul = |from: usize| {
                gz_data
                    .get(from..)
                    .and_then(|rest| rest.iter().position(|b| *b == 0))
                    .map_or(0, |p| from + p)
                    + 1
            };
            if flg & 8 != 0 {
                i = after_nul(i);
            }
            if flg & 16 != 0 {
                i = after_nul(i);
            }
            if flg & 2 != 0 {
                i += 2;
            }
        }
        if let Some(decompressed) = compatible_gzinflate(gz_data.get(i..).unwrap_or_default()) {
            return Some(decompressed);
        }
    }
    // The "huffman" test compares unpack( 'h' )'s string to an integer: never true.
    if gz_data.starts_with(&[0x50, 0x4b, 0x03, 0x04]) {
        let flag = gz_data
            .get(6..8)
            .map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
        if flag & 0x08 != 0x08 {
            return Some(gz_data.to_vec());
        }
        let sum = gz_data.get(26..30).map_or(0usize, |b| {
            usize::from(u16::from_le_bytes([b[0], b[1]]))
                + usize::from(u16::from_le_bytes([b[2], b[3]]))
        });
        return gz_inflate(gz_data.get(30 + sum..).unwrap_or_default());
    }
    if let Some(d) = gz_inflate(gz_data) {
        return Some(d);
    }
    gz_inflate(gz_data.get(2..).unwrap_or_default())
}

/// `Requests::decompress( $data )`.
pub fn decompress(data: &Value) -> Result<Vec<u8>, Thrown> {
    let Value::String(data) = data else {
        return Err(invalid_argument(
            REQUESTS,
            "decompress",
            1,
            "$data",
            "string",
            data,
        ));
    };
    if trim(data).is_empty() {
        return Ok(data.clone());
    }
    let magic: &[&[u8]] = &[
        b"\x1f\x8b",
        b"\x78\x01",
        b"\x78\x5e",
        b"\x78\x9c",
        b"\x78\xda",
    ];
    if !magic.iter().any(|m| data.starts_with(m)) {
        return Ok(data.clone());
    }
    if let Some(d) = gz_decode(data) {
        return Ok(d);
    }
    if let Some(d) = gz_inflate(data) {
        return Ok(d);
    }
    if let Some(d) = compatible_gzinflate(data) {
        return Ok(d);
    }
    if let Some(d) = gz_uncompress(data) {
        return Ok(d);
    }
    Ok(data.clone())
}

/// `Requests::parse_response()` for a request that follows no redirect; the
/// Response comes back as its properties.
pub fn parse_response(raw: &[u8], url: &Value, options: &PhpArray) -> Result<PhpArray, Thrown> {
    let option = |name: &str| options.get(&key(name)).cloned().unwrap_or(Value::Null);
    let mut response = PhpArray::new();
    let mut put = |name: &str, value: Value| response.insert(key(name), value);
    let exception = |message: &str| Thrown {
        class: "WpOrg\\Requests\\Exception",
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
    // preg_replace( '/\n[ \t]/', ' ' )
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
    put("redirects", Value::Int(option("redirected").to_int()));
    put("url", Value::String(string_of(url)));
    Ok(response)
}
