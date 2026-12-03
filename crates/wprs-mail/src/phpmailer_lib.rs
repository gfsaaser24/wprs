//! PHPMailer 7.1.1 (wp-includes/PHPMailer/PHPMailer.php): the string helpers
//! that need no connection or message state, taken over PHP values so the
//! weak typing of the pinned code is kept.
use regex::bytes::RegexBuilder;
use wprs_php::{Key, PhpArray, Value};

/// A thrown PHP error: its class and message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thrown {
    pub class: &'static str,
    pub message: String,
}

type R<T> = Result<T, Thrown>;

/// `PHPMailer::$LE`.
const LE: &[u8] = b"\r\n";
const MAX_LINE_LENGTH: usize = 998;
const STD_LINE_LENGTH: usize = 76;

fn type_error(builtin: &str, position: usize, name: &str, expected: &str, got: &str) -> Thrown {
    Thrown {
        class: "TypeError",
        message: format!(
            "{builtin}(): Argument #{position} (${name}) must be of type {expected}, {got} given"
        ),
    }
}

/// A `string` parameter of an internal function, weakly typed.
fn string_arg(builtin: &str, position: usize, name: &str, value: &Value) -> R<Vec<u8>> {
    match value {
        Value::Array(_) => Err(type_error(builtin, position, name, "string", "array")),
        other => Ok(other.to_string_bytes()),
    }
}

fn replace_all(subject: &[u8], search: &[u8], replace: &[u8]) -> Vec<u8> {
    if search.is_empty() {
        return subject.to_vec();
    }
    let mut out = Vec::with_capacity(subject.len());
    let mut i = 0;
    while i < subject.len() {
        if subject[i..].starts_with(search) {
            out.extend_from_slice(replace);
            i += search.len();
        } else {
            out.push(subject[i]);
            i += 1;
        }
    }
    out
}

fn rtrim(bytes: &[u8], set: &[u8]) -> Vec<u8> {
    let end = bytes
        .iter()
        .rposition(|b| !set.contains(b))
        .map_or(0, |i| i + 1);
    bytes[..end].to_vec()
}

/// `trim( $string )` with PHP's default character list.
fn trim(bytes: &[u8]) -> Vec<u8> {
    let set = b" \t\n\r\0\x0b";
    let start = bytes
        .iter()
        .position(|b| !set.contains(b))
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|b| !set.contains(b))
        .map_or(start, |i| i + 1);
    bytes[start..end].to_vec()
}

/// `PHPMailer::normalizeBreaks( $text, $breaktype )`.
pub fn normalize_breaks(text: &Value, breaktype: &Value) -> R<Vec<u8>> {
    let breaktype_bytes = match breaktype {
        Value::Null => LE.to_vec(),
        Value::Array(_) => {
            return Err(Thrown {
                class: "TypeError",
                message: "str_replace(): Argument #2 ($replace) must be of type string when argument #1 ($search) is a string".into(),
            });
        }
        other => other.to_string_bytes(),
    };
    let text = string_arg("str_replace", 3, "subject", text)?;
    let text = replace_all(&replace_all(&text, b"\r\n", b"\n"), b"\r", b"\n");
    let is_lf = matches!(breaktype, Value::String(s) if s == b"\n")
        || (matches!(breaktype, Value::Null) && LE == b"\n");
    if is_lf {
        Ok(text)
    } else {
        Ok(replace_all(&text, b"\n", &breaktype_bytes))
    }
}

/// `PHPMailer::stripTrailingWSP( $text )`.
pub fn strip_trailing_wsp(text: &Value) -> R<Vec<u8>> {
    Ok(rtrim(&string_arg("rtrim", 1, "string", text)?, b" \r\n\t"))
}

/// `PHPMailer::stripTrailingBreaks( $text )`.
pub fn strip_trailing_breaks(text: &Value) -> R<Vec<u8>> {
    Ok(rtrim(&string_arg("rtrim", 1, "string", text)?, b"\r\n"))
}

/// `PHPMailer::getLE()`.
pub fn get_le() -> Vec<u8> {
    LE.to_vec()
}

/// `PHPMailer::hasLineLongerThanMax( $str )`.
pub fn has_line_longer_than_max(text: &Value) -> R<bool> {
    let text = string_arg("preg_match", 2, "subject", text)?;
    let limit = MAX_LINE_LENGTH + LE.len();
    Ok(text.split(|b| *b == b'\n').any(|line| line.len() >= limit))
}

/// `PHPMailer::quotedString( $str )`: the argument itself when nothing needs quoting.
pub fn quoted_string(text: &Value) -> R<Value> {
    let bytes = string_arg("preg_match", 2, "subject", text)?;
    if bytes.iter().any(|b| b" ()<>@,;:\"/[]?=".contains(b)) {
        let mut out = vec![b'"'];
        out.extend(replace_all(&bytes, b"\"", b"\\\""));
        out.push(b'"');
        Ok(Value::String(out))
    } else {
        Ok(text.clone())
    }
}

/// `PHPMailer::isPermittedPath( $path )`.
pub fn is_permitted_path(path: &Value) -> R<bool> {
    let bytes = string_arg("preg_match", 2, "subject", path)?;
    // #^[a-z][a-z\d+.-]*://#i
    let mut rest = bytes.as_slice();
    let scheme = match rest.first() {
        Some(b) if b.is_ascii_alphabetic() => {
            rest = &rest[1..];
            true
        }
        _ => false,
    };
    if !scheme {
        return Ok(true);
    }
    let end = rest
        .iter()
        .position(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-')))
        .unwrap_or(rest.len());
    Ok(!rest[end..].starts_with(b"://"))
}

/// `PHPMailer::isShellSafe( $string )`.
pub fn is_shell_safe(string: &Value) -> R<bool> {
    let bytes = match string {
        Value::String(s) => s.clone(),
        Value::Array(_) => {
            return Err(type_error(
                "escapeshellcmd",
                1,
                "command",
                "string",
                "array",
            ));
        }
        // escapeshellcmd() returns a string, which never `===` a non-string.
        _ => return Ok(false),
    };
    if bytes.contains(&0) {
        return Err(Thrown {
            class: "ValueError",
            message: "escapeshellcmd(): Argument #1 ($command) must not contain any null bytes"
                .into(),
        });
    }
    Ok(bytes
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || b"@_-.".contains(b)))
}

/// `PHPMailer::mb_pathinfo( $path, $options )`.
pub fn mb_pathinfo(path: &Value, options: &Value) -> R<Value> {
    let path = string_arg("preg_match", 2, "subject", path)?;
    let pattern = r"^(.*?)[\\/]*(([^/\\]*?)(\.([^.\\/]+?)|))[\\/.]*$";
    let regex = RegexBuilder::new(pattern)
        .unicode(false)
        .multi_line(true)
        .build()
        .expect("static pattern");
    let group = |caps: &regex::bytes::Captures, i: usize| {
        caps.get(i)
            .map(|m| m.as_bytes().to_vec())
            .unwrap_or_default()
    };
    let (dirname, basename, extension, filename) = match regex.captures(&path) {
        Some(caps) => (
            group(&caps, 1),
            group(&caps, 2),
            group(&caps, 5),
            group(&caps, 3),
        ),
        None => Default::default(),
    };
    let is = |code: i64, name: &str| {
        options.loose_eq(&Value::Int(code)) || options.loose_eq(&Value::String(name.into()))
    };
    // switch ( $options ): PATHINFO_DIRNAME, _BASENAME, _EXTENSION, _FILENAME.
    for (code, name, value) in [
        (1, "dirname", &dirname),
        (2, "basename", &basename),
        (4, "extension", &extension),
        (8, "filename", &filename),
    ] {
        if matches!(options, Value::Null) {
            break;
        }
        if is(code, name) {
            return Ok(Value::String(value.clone()));
        }
    }
    let mut all = PhpArray::new();
    for (key, value) in [
        ("dirname", dirname),
        ("basename", basename),
        ("extension", extension),
        ("filename", filename),
    ] {
        all.insert(
            Key::from_bytes(key.as_bytes().to_vec()),
            Value::String(value),
        );
    }
    Ok(Value::Array(all))
}

/// PHPMailer::_mime_types: extension to type (113 distinct extensions).
const MIME_TYPES: &[(&str, &str)] = &[
    ("xl", "application/excel"),
    ("js", "application/javascript"),
    ("hqx", "application/mac-binhex40"),
    ("cpt", "application/mac-compactpro"),
    ("bin", "application/macbinary"),
    ("doc", "application/msword"),
    ("word", "application/msword"),
    (
        "xlsx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    ),
    (
        "xltx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.template",
    ),
    (
        "potx",
        "application/vnd.openxmlformats-officedocument.presentationml.template",
    ),
    (
        "ppsx",
        "application/vnd.openxmlformats-officedocument.presentationml.slideshow",
    ),
    (
        "pptx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    ),
    (
        "sldx",
        "application/vnd.openxmlformats-officedocument.presentationml.slide",
    ),
    (
        "docx",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    ),
    (
        "dotx",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.template",
    ),
    ("xlam", "application/vnd.ms-excel.addin.macroEnabled.12"),
    (
        "xlsb",
        "application/vnd.ms-excel.sheet.binary.macroEnabled.12",
    ),
    ("class", "application/octet-stream"),
    ("dll", "application/octet-stream"),
    ("dms", "application/octet-stream"),
    ("exe", "application/octet-stream"),
    ("lha", "application/octet-stream"),
    ("lzh", "application/octet-stream"),
    ("psd", "application/octet-stream"),
    ("sea", "application/octet-stream"),
    ("so", "application/octet-stream"),
    ("oda", "application/oda"),
    ("pdf", "application/pdf"),
    ("ai", "application/postscript"),
    ("eps", "application/postscript"),
    ("ps", "application/postscript"),
    ("smi", "application/smil"),
    ("smil", "application/smil"),
    ("mif", "application/vnd.mif"),
    ("xls", "application/vnd.ms-excel"),
    ("ppt", "application/vnd.ms-powerpoint"),
    ("wbxml", "application/vnd.wap.wbxml"),
    ("wmlc", "application/vnd.wap.wmlc"),
    ("dcr", "application/x-director"),
    ("dir", "application/x-director"),
    ("dxr", "application/x-director"),
    ("dvi", "application/x-dvi"),
    ("gtar", "application/x-gtar"),
    ("php3", "application/x-httpd-php"),
    ("php4", "application/x-httpd-php"),
    ("php", "application/x-httpd-php"),
    ("phtml", "application/x-httpd-php"),
    ("phps", "application/x-httpd-php-source"),
    ("swf", "application/x-shockwave-flash"),
    ("sit", "application/x-stuffit"),
    ("tar", "application/x-tar"),
    ("tgz", "application/x-tar"),
    ("xht", "application/xhtml+xml"),
    ("xhtml", "application/xhtml+xml"),
    ("zip", "application/zip"),
    ("mid", "audio/midi"),
    ("midi", "audio/midi"),
    ("mp2", "audio/mpeg"),
    ("mp3", "audio/mpeg"),
    ("m4a", "audio/mp4"),
    ("mpga", "audio/mpeg"),
    ("aif", "audio/x-aiff"),
    ("aifc", "audio/x-aiff"),
    ("aiff", "audio/x-aiff"),
    ("ram", "audio/x-pn-realaudio"),
    ("rm", "audio/x-pn-realaudio"),
    ("rpm", "audio/x-pn-realaudio-plugin"),
    ("ra", "audio/x-realaudio"),
    ("wav", "audio/x-wav"),
    ("mka", "audio/x-matroska"),
    ("bmp", "image/bmp"),
    ("gif", "image/gif"),
    ("jpeg", "image/jpeg"),
    ("jpe", "image/jpeg"),
    ("jpg", "image/jpeg"),
    ("png", "image/png"),
    ("tiff", "image/tiff"),
    ("tif", "image/tiff"),
    ("webp", "image/webp"),
    ("avif", "image/avif"),
    ("heif", "image/heif"),
    ("heifs", "image/heif-sequence"),
    ("heic", "image/heic"),
    ("heics", "image/heic-sequence"),
    ("eml", "message/rfc822"),
    ("css", "text/css"),
    ("html", "text/html"),
    ("htm", "text/html"),
    ("shtml", "text/html"),
    ("log", "text/plain"),
    ("text", "text/plain"),
    ("txt", "text/plain"),
    ("rtx", "text/richtext"),
    ("rtf", "text/rtf"),
    ("vcf", "text/vcard"),
    ("vcard", "text/vcard"),
    ("ics", "text/calendar"),
    ("xml", "text/xml"),
    ("xsl", "text/xml"),
    ("csv", "text/csv"),
    ("wmv", "video/x-ms-wmv"),
    ("mpeg", "video/mpeg"),
    ("mpe", "video/mpeg"),
    ("mpg", "video/mpeg"),
    ("mp4", "video/mp4"),
    ("m4v", "video/mp4"),
    ("mov", "video/quicktime"),
    ("qt", "video/quicktime"),
    ("rv", "video/vnd.rn-realvideo"),
    ("avi", "video/x-msvideo"),
    ("movie", "video/x-sgi-movie"),
    ("webm", "video/webm"),
    ("mkv", "video/x-matroska"),
];

/// `PHPMailer::_mime_types( $ext )`.
pub fn mime_types(ext: &Value) -> R<Vec<u8>> {
    let ext = string_arg("strtolower", 1, "string", ext)?.to_ascii_lowercase();
    Ok(MIME_TYPES
        .iter()
        .find(|(key, _)| key.as_bytes() == ext.as_slice())
        .map_or("application/octet-stream", |(_, mime)| mime)
        .as_bytes()
        .to_vec())
}

/// `PHPMailer::filenameToType( $filename )`.
pub fn filename_to_type(filename: &Value) -> R<Vec<u8>> {
    let name = string_arg("strpos", 1, "haystack", filename)?;
    let name = match name.iter().position(|b| *b == b'?') {
        Some(at) => name[..at].to_vec(),
        None => name,
    };
    let ext = mb_pathinfo(&Value::String(name), &Value::Int(4))?;
    mime_types(&ext)
}

/// `PHPMailer::secureHeader( $str )`.
pub fn secure_header(text: &Value) -> R<Vec<u8>> {
    let stripped = match text {
        Value::Array(_) => return Err(type_error("trim", 1, "string", "string", "array")),
        other => replace_all(
            &replace_all(&other.to_string_bytes(), b"\r", b""),
            b"\n",
            b"",
        ),
    };
    Ok(trim(&stripped))
}

/// `PHPMailer::has8bitChars( $text )`.
pub fn has_8bit_chars(text: &Value) -> R<bool> {
    Ok(string_arg("preg_match", 2, "subject", text)?
        .iter()
        .any(|b| *b >= 0x80))
}

/// `PHPMailer::headerLine( $name, $value )`.
pub fn header_line(name: &Value, value: &Value) -> Vec<u8> {
    [
        name.to_string_bytes(),
        b": ".to_vec(),
        value.to_string_bytes(),
        LE.to_vec(),
    ]
    .concat()
}

/// `PHPMailer::textLine( $value )`.
pub fn text_line(value: &Value) -> Vec<u8> {
    [value.to_string_bytes(), LE.to_vec()].concat()
}

fn hex_upper(byte: u8) -> [u8; 2] {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    [HEX[(byte >> 4) as usize], HEX[(byte & 15) as usize]]
}

/// PHP's `quoted_printable_encode()` (ext/standard/quot_print.c).
pub fn quoted_printable_encode(input: &[u8]) -> Vec<u8> {
    const MAXL: usize = 75;
    let mut out = Vec::with_capacity(input.len() * 3);
    let mut lp = 0usize;
    let mut i = 0;
    while i < input.len() {
        let c = input[i];
        let next = input.get(i + 1).copied();
        if c == b'\r' && next == Some(b'\n') && i + 1 < input.len() {
            out.extend_from_slice(b"\r\n");
            i += 2;
            lp = 0;
            continue;
        }
        if c.is_ascii_control()
            || c == 0x7f
            || c & 0x80 != 0
            || c == b'='
            || (c == b' ' && next == Some(b'\r'))
        {
            lp += 3;
            if (lp > MAXL && c <= 0x7f)
                || (c > 0x7f && c <= 0xdf && lp > MAXL)
                || (c > 0xdf && c <= 0xef && lp + 3 > MAXL)
                || (c > 0xef && c <= 0xf4 && lp + 6 > MAXL)
            {
                out.extend_from_slice(b"=\r\n");
                lp = 3;
            }
            out.push(b'=');
            out.extend_from_slice(&hex_upper(c));
        } else {
            lp += 1;
            if lp > MAXL {
                out.extend_from_slice(b"=\r\n");
                lp = 1;
            }
            out.push(c);
        }
        i += 1;
    }
    out
}

/// `PHPMailer::encodeQP( $string )`.
pub fn encode_qp(string: &Value) -> R<Vec<u8>> {
    let bytes = string_arg("quoted_printable_encode", 1, "string", string)?;
    normalize_breaks(
        &Value::String(quoted_printable_encode(&bytes)),
        &Value::Null,
    )
}

/// `PHPMailer::encodeQ( $str, $position )`.
pub fn encode_q(text: &Value, position: &Value) -> R<Vec<u8>> {
    let text = match text {
        Value::Array(_) => {
            return Err(type_error(
                "preg_match_all",
                2,
                "subject",
                "string",
                "array",
            ));
        }
        other => replace_all(
            &replace_all(&other.to_string_bytes(), b"\r", b""),
            b"\n",
            b"",
        ),
    };
    let position = string_arg("strtolower", 1, "string", position)?.to_ascii_lowercase();
    let matched = |c: u8| match position.as_slice() {
        b"phrase" => !(c.is_ascii_alphanumeric() || b"!*+/ -".contains(&c)),
        other => {
            matches!(c, 0..=9 | 0x0b | 0x0c | 0x0e..=0x1f | b'=' | b'?' | b'_' | 0x7f..=0xff)
                || (other == b"comment" && matches!(c, b'(' | b')' | b'"'))
        }
    };
    let mut out = Vec::with_capacity(text.len() * 3);
    for c in text {
        if matched(c) {
            out.push(b'=');
            out.extend_from_slice(&hex_upper(c));
        } else if c == b' ' {
            out.push(b'_');
        } else {
            out.push(c);
        }
    }
    Ok(out)
}

/// `PHPMailer::encodeString( $str, $encoding )` for a message with `exceptions` off.
pub fn encode_string(string: &Value, encoding: &Value) -> R<Value> {
    use base64::Engine;
    let encoding_name = match encoding {
        Value::Array(_) => return Err(type_error("strtolower", 1, "string", "string", "array")),
        other => other.to_string_bytes().to_ascii_lowercase(),
    };
    Ok(match encoding_name.as_slice() {
        b"base64" => {
            let bytes = string_arg("base64_encode", 1, "string", string)?;
            let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
            // chunk_split() of an empty string is just the line ending.
            let mut out = Vec::new();
            for chunk in encoded.as_bytes().chunks(STD_LINE_LENGTH) {
                out.extend_from_slice(chunk);
                out.extend_from_slice(LE);
            }
            if out.is_empty() {
                out.extend_from_slice(LE);
            }
            Value::String(out)
        }
        b"7bit" | b"8bit" => {
            // normalizeBreaks() maps an array element-wise; substr() then rejects it.
            if let Value::Array(_) = string {
                return Err(type_error("substr", 1, "string", "string", "array"));
            }
            let mut encoded = normalize_breaks(string, &Value::Null)?;
            if !encoded.ends_with(LE) {
                encoded.extend_from_slice(LE);
            }
            Value::String(encoded)
        }
        b"binary" => string.clone(),
        b"quoted-printable" => Value::String(encode_qp(string)?),
        _ => Value::String(Vec::new()),
    })
}

/// `PHPMailer::hasMultiBytes( $str )` with `$CharSet` set to `charset`.
pub fn has_multi_bytes(text: &Value, charset: &Value) -> R<bool> {
    let bytes = string_arg("strlen", 1, "string", text)?;
    let name = string_arg("mb_strlen", 2, "encoding", charset)?;
    let lower = name.to_ascii_lowercase();
    let chars = match lower.as_slice() {
        b"utf-8" | b"utf8" => String::from_utf8_lossy(&bytes).chars().count(),
        b"iso-8859-1" | b"iso8859-1" | b"latin1" | b"windows-1252" | b"cp1252" | b"ascii"
        | b"us-ascii" => bytes.len(),
        _ => {
            return Err(Thrown {
                class: "ValueError",
                message: format!(
                    "mb_strlen(): Argument #2 ($encoding) must be a valid encoding, \"{}\" given",
                    String::from_utf8_lossy(&name)
                ),
            });
        }
    };
    Ok(bytes.len() > chars)
}

/// PHP 8 `substr( $string, $offset, $length )`.
fn php_substr(string: &[u8], offset: i64, length: Option<i64>) -> Vec<u8> {
    let n = string.len() as i64;
    let mut start = offset;
    if start > n {
        return Vec::new();
    }
    if start < 0 {
        start = (n + start).max(0);
    }
    let available = n - start;
    let take = match length {
        None => available,
        Some(l) if l < 0 => (available + l).max(0),
        Some(l) => l.min(available),
    };
    string[start as usize..(start + take) as usize].to_vec()
}

/// `hexdec( $hex )` over at most two characters: characters that are not hex digits are ignored.
fn hexdec(hex: &[u8]) -> i64 {
    hex.iter()
        .filter_map(|b| (*b as char).to_digit(16))
        .fold(0, |acc, digit| acc * 16 + i64::from(digit))
}

/// An `int` operand of arithmetic or an `int` parameter, from a number-like value.
fn int_value(value: &Value) -> i64 {
    value.to_int()
}

/// `PHPMailer::utf8CharBoundary( $encodedText, $maxLength )`.
pub fn utf8_char_boundary(encoded_text: &Value, max_length: &Value) -> R<Value> {
    let text = string_arg("substr", 1, "string", encoded_text)?;
    Ok(Value::Int(utf8_boundary(&text, int_value(max_length))?))
}

fn utf8_boundary(text: &[u8], mut max_length: i64) -> R<i64> {
    let mut look_back: i64 = 3;
    for _ in 0..1_000_000 {
        let chunk = php_substr(text, max_length - look_back, Some(look_back));
        let Some(pos) = chunk.iter().position(|b| *b == b'=') else {
            return Ok(max_length);
        };
        let pos = pos as i64;
        let hex = php_substr(text, max_length - look_back + pos + 1, Some(2));
        let dec = hexdec(&hex);
        if dec < 128 {
            if pos > 0 {
                max_length -= look_back - pos;
            }
            return Ok(max_length);
        } else if dec >= 192 {
            max_length -= look_back - pos;
            return Ok(max_length);
        }
        look_back += 3;
    }
    Err(timeout())
}

/// The fatal error PHP raises when a loop never ends, as an exception.
fn timeout() -> Thrown {
    Thrown {
        class: "Error",
        message: "Maximum execution time exceeded".into(),
    }
}

/// `strtolower( $this->CharSet ) === 'utf-8'`.
fn is_utf8_charset(charset: &Value) -> R<bool> {
    Ok(string_arg("strtolower", 1, "string", charset)?.eq_ignore_ascii_case(b"utf-8"))
}

/// `PHPMailer::wrapText( $message, $length, $qp_mode )` with `$CharSet` set to `charset`.
pub fn wrap_text(message: &Value, length: &Value, qp_mode: &Value, charset: &Value) -> R<Vec<u8>> {
    let qp_mode = qp_mode.to_bool();
    let length = int_value(length);
    let soft_break: Vec<u8> = if qp_mode {
        [b" =".as_slice(), LE].concat()
    } else {
        LE.to_vec()
    };
    let utf8 = is_utf8_charset(charset)?;
    let lelen = LE.len();
    let mut message = normalize_breaks(message, &Value::Null)?;
    if message.ends_with(LE) {
        message.truncate(message.len() - lelen);
    }
    let crlflen = LE.len() as i64;
    let mut out: Vec<u8> = Vec::new();
    let mut steps = 0u32;
    // explode( LE, $message )
    let mut lines: Vec<&[u8]> = Vec::new();
    let mut rest = message.as_slice();
    loop {
        match rest.windows(LE.len()).position(|w| w == LE) {
            Some(at) => {
                lines.push(&rest[..at]);
                rest = &rest[at + LE.len()..];
            }
            None => {
                lines.push(rest);
                break;
            }
        }
    }
    for line in lines {
        let mut buf: Vec<u8> = Vec::new();
        let mut first_word = true;
        for word in line.split(|b| *b == b' ') {
            let mut word = word.to_vec();
            if qp_mode && (word.len() as i64) > length {
                let space_left = length - buf.len() as i64 - crlflen;
                let adjust = |word: &[u8], mut len: i64| -> R<i64> {
                    if utf8 {
                        utf8_boundary(word, len)
                    } else {
                        if php_substr(word, len - 1, Some(1)) == b"=" {
                            len -= 1;
                        } else if php_substr(word, len - 2, Some(1)) == b"=" {
                            len -= 2;
                        }
                        Ok(len)
                    }
                };
                if !first_word {
                    if space_left > 20 {
                        let len = adjust(&word, space_left)?;
                        let part = php_substr(&word, 0, Some(len));
                        word = php_substr(&word, len, None);
                        buf.push(b' ');
                        buf.extend(part);
                        out.extend(&buf);
                        out.push(b'=');
                        out.extend(LE);
                    } else {
                        out.extend(&buf);
                        out.extend(&soft_break);
                    }
                    buf.clear();
                }
                while !word.is_empty() {
                    steps += 1;
                    if steps > 1_000_000 {
                        return Err(timeout());
                    }
                    if length <= 0 {
                        break;
                    }
                    let len = adjust(&word, length)?;
                    let part = php_substr(&word, 0, Some(len));
                    word = php_substr(&word, len, None);
                    if !word.is_empty() {
                        out.extend(part);
                        out.push(b'=');
                        out.extend(LE);
                    } else {
                        buf = part;
                    }
                }
            } else {
                let buf_o = buf.clone();
                if !first_word {
                    buf.push(b' ');
                }
                buf.extend(&word);
                if !buf_o.is_empty() && (buf.len() as i64) > length {
                    out.extend(&buf_o);
                    out.extend(&soft_break);
                    buf = word;
                }
            }
            first_word = false;
        }
        out.extend(&buf);
        out.extend(LE);
    }
    Ok(out)
}

/// The characters of `text` as `mb_substr()` splits them in `charset`.
fn mb_chars(text: &[u8], charset: &[u8]) -> R<Vec<Vec<u8>>> {
    let lower = charset.to_ascii_lowercase();
    match lower.as_slice() {
        b"utf-8" | b"utf8" => {
            let string = String::from_utf8_lossy(text);
            Ok(string.chars().map(|c| c.to_string().into_bytes()).collect())
        }
        b"iso-8859-1" | b"iso8859-1" | b"latin1" | b"windows-1252" | b"cp1252" | b"ascii"
        | b"us-ascii" => Ok(text.iter().map(|b| vec![*b]).collect()),
        _ => Err(Thrown {
            class: "ValueError",
            message: format!(
                "mb_strlen(): Argument #2 ($encoding) must be a valid encoding, \"{}\" given",
                String::from_utf8_lossy(charset)
            ),
        }),
    }
}

fn base64_text(bytes: &[u8]) -> Vec<u8> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .encode(bytes)
        .into_bytes()
}

/// `PHPMailer::base64EncodeWrapMB( $str, $linebreak )` with `$CharSet` set to `charset`.
pub fn base64_encode_wrap_mb(text: &Value, linebreak: &Value, charset: &Value) -> R<Vec<u8>> {
    let charset_bytes = string_arg("strlen", 1, "string", charset)?;
    let mut start = b"=?".to_vec();
    start.extend(&charset_bytes);
    start.extend(b"?B?");
    let linebreak = match linebreak {
        Value::Null => LE.to_vec(),
        other => string_arg("strlen", 1, "string", other)?,
    };
    let bytes = string_arg("mb_strlen", 1, "string", text)?;
    let chars = mb_chars(&bytes, &charset_bytes)?;
    let mb_length = chars.len() as i64;
    let length = 75 - start.len() as i64 - 2;
    if bytes.is_empty() {
        return Err(Thrown {
            class: "DivisionByZeroError",
            message: "Division by zero".into(),
        });
    }
    let ratio = mb_length as f64 / bytes.len() as f64;
    let avg_length = (length as f64 * ratio * 0.75).floor() as i64;
    let mut encoded: Vec<u8> = Vec::new();
    let mut i: i64 = 0;
    let mut steps = 0u32;
    while i < mb_length {
        let mut look_back: i64 = 0;
        let mut offset;
        loop {
            offset = avg_length - look_back;
            let from = i as usize;
            // mb_substr(): a negative length leaves that many characters off the end.
            let remaining = (chars.len() as i64 - i).max(0);
            let count = if offset < 0 {
                (remaining + offset).max(0)
            } else {
                offset.min(remaining)
            } as usize;
            let chunk: Vec<u8> = chars
                .iter()
                .skip(from)
                .take(count)
                .flat_map(|c| c.iter().copied())
                .collect();
            let chunk = base64_text(&chunk);
            look_back += 1;
            if (chunk.len() as i64) <= length {
                encoded.extend(chunk);
                break;
            }
        }
        encoded.extend(&linebreak);
        i += offset;
        steps += 1;
        if steps > 1_000_000 {
            return Err(timeout());
        }
    }
    // substr( $encoded, 0, -strlen( $linebreak ) ): an empty line break gives "".
    let negative = -(linebreak.len() as i64);
    Ok(if negative == 0 {
        Vec::new()
    } else {
        php_substr(&encoded, 0, Some(negative))
    })
}

/// `addcslashes( $str, "\0..\37\177\\\"" )`.
fn addcslashes_header(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for &c in text {
        if c < 0x20 || c == 0x7f {
            out.push(b'\\');
            match c {
                7 => out.push(b'a'),
                8 => out.push(b'b'),
                9 => out.push(b't'),
                10 => out.push(b'n'),
                11 => out.push(b'v'),
                12 => out.push(b'f'),
                13 => out.push(b'r'),
                _ => out.extend_from_slice(format!("{c:03o}").as_bytes()),
            }
        } else if c == b'\\' || c == b'"' {
            out.push(b'\\');
            out.push(c);
        } else {
            out.push(c);
        }
    }
    out
}

/// The object properties `encodeHeader()` reads.
pub struct HeaderProps<'a> {
    pub charset: &'a Value,
    pub mailer: &'a Value,
    pub use_smtputf8: &'a Value,
}

/// `PHPMailer::encodeHeader( $str, $position )`.
pub fn encode_header(text: &Value, position: &Value, props: &HeaderProps) -> R<Vec<u8>> {
    let position = string_arg("strtolower", 1, "string", position)?.to_ascii_lowercase();
    if props.use_smtputf8.to_bool() && position != b"comment" {
        let normalized = normalize_breaks(text, &Value::Null)?;
        return Ok(trim(&normalized));
    }
    let text = string_arg("preg_match", 2, "subject", text)?;
    let mut matchcount: usize = 0;
    let has_8bit = text.iter().any(|b| *b >= 0x80);
    match position.as_slice() {
        b"phrase" => {
            if !has_8bit {
                let encoded = addcslashes_header(&text);
                let plain = text
                    .iter()
                    .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+/=?^_`{|}~ -".contains(b));
                if text == encoded && plain {
                    return Ok(encoded);
                }
                return Ok([b"\"".as_slice(), &encoded, b"\""].concat());
            }
            matchcount = text
                .iter()
                .filter(|b| !matches!(**b, 0x20 | 0x21 | 0x23..=0x5b | 0x5d..=0x7e))
                .count();
        }
        other => {
            if other == b"comment" {
                matchcount = text
                    .iter()
                    .filter(|b| matches!(**b, b'(' | b')' | b'"'))
                    .count();
            }
            matchcount += text
                .iter()
                .filter(|b| matches!(**b, 0..=8 | 0x0b | 0x0c | 0x0e..=0x1f | 0x7f..=0xff))
                .count();
        }
    }
    let charset_bytes = string_arg("strlen", 1, "string", props.charset)?;
    let charset: Vec<u8> = if has_8bit {
        charset_bytes.clone()
    } else {
        b"us-ascii".to_vec()
    };
    let overhead = 8 + charset.len() as i64;
    let mailer = props.mailer.to_string_bytes();
    let mut maxlen: i64 = if mailer == b"mail" { 63 } else { 998 } - overhead;
    let encoding = if matchcount * 3 > text.len() {
        Some(b'B')
    } else if matchcount > 0 || text.len() as i64 > maxlen {
        Some(b'Q')
    } else {
        None
    };
    let text_value = Value::String(text.clone());
    let encoded: Vec<u8> = match encoding {
        Some(b'B') => {
            if has_multi_bytes(&text_value, props.charset)? {
                base64_encode_wrap_mb(&text_value, &Value::String(b"\n".to_vec()), props.charset)?
            } else {
                let encoded = base64_text(&text);
                maxlen -= maxlen % 4;
                let mut chunked = Vec::new();
                if maxlen > 0 {
                    for chunk in encoded.chunks(maxlen as usize) {
                        chunked.extend_from_slice(chunk);
                        chunked.push(b'\n');
                    }
                } else if !encoded.is_empty() {
                    return Err(Thrown {
                        class: "ValueError",
                        message: "chunk_split(): Argument #2 ($length) must be greater than 0"
                            .into(),
                    });
                }
                trim(&chunked)
            }
        }
        Some(_) => {
            let q = encode_q(&text_value, &Value::String(position.clone()))?;
            let wrapped = wrap_text(
                &Value::String(q),
                &Value::Int(maxlen),
                &Value::Bool(true),
                props.charset,
            )?;
            replace_all(&trim(&wrapped), &[b"=".as_slice(), LE].concat(), b"\n")
        }
        None => return Ok(text),
    };
    let marker = encoding.expect("encoded") as char;
    let mut out = Vec::new();
    for (index, line) in encoded.split(|b| *b == b'\n').enumerate() {
        if index > 0 {
            out.push(b'\n');
        }
        out.extend_from_slice(b" =?");
        out.extend_from_slice(&charset);
        out.push(b'?');
        out.push(marker as u8);
        out.push(b'?');
        out.extend_from_slice(line);
        out.extend_from_slice(b"?=");
    }
    let normalized = normalize_breaks(&Value::String(out), &Value::Null)?;
    Ok(trim(&normalized))
}

/// `$array[$index]` as `isset()`/reading sees it.
fn element(array: &Value, index: i64) -> Option<Value> {
    match array {
        Value::Array(a) => a.get(&Key::Int(index)).cloned(),
        _ => None,
    }
}

/// `PHPMailer::addrFormat( $addr )`.
pub fn addr_format(addr: &Value, props: &HeaderProps) -> R<Vec<u8>> {
    let name = element(addr, 1);
    let address = element(addr, 0).unwrap_or(Value::Null);
    match name {
        None | Some(Value::Null) => secure_header(&address),
        Some(Value::String(ref s)) if s.is_empty() => secure_header(&address),
        Some(name) => {
            let secured = Value::String(secure_header(&name)?);
            let mut out = encode_header(&secured, &Value::String(b"phrase".to_vec()), props)?;
            out.extend(b" <");
            out.extend(secure_header(&address)?);
            out.push(b'>');
            Ok(out)
        }
    }
}

/// `PHPMailer::addrAppend( $type, $addr )`.
pub fn addr_append(kind: &Value, addr: &Value, props: &HeaderProps) -> R<Vec<u8>> {
    let mut parts: Vec<Vec<u8>> = Vec::new();
    if let Value::Array(items) = addr {
        for (_, item) in items.iter() {
            parts.push(addr_format(item, props)?);
        }
    }
    let mut out = kind.to_string_bytes();
    out.extend(b": ");
    out.extend(parts.join(&b", "[..]));
    out.extend(LE);
    Ok(out)
}

/// `PHPMailer::DKIM_QP( $txt )`.
pub fn dkim_qp(txt: &Value) -> R<Vec<u8>> {
    let length = string_arg("strlen", 1, "string", txt)?.len();
    let bytes: Vec<Option<u8>> = match txt {
        Value::String(s) => s.iter().copied().map(Some).collect(),
        _ => vec![None; length],
    };
    let mut out = Vec::new();
    for byte in bytes {
        let ord = byte.unwrap_or(0);
        if (0x21..=0x3a).contains(&ord) || ord == 0x3c || (0x3e..=0x7e).contains(&ord) {
            out.push(ord);
        } else {
            out.extend(format!("={ord:02X}").bytes());
        }
    }
    Ok(out)
}

/// `PHPMailer::DKIM_HeaderC( $signHeader )`.
pub fn dkim_header_c(sign_header: &Value) -> R<Vec<u8>> {
    if let Value::Array(_) = sign_header {
        return Err(type_error("explode", 2, "string", "string", "array"));
    }
    let normalized = normalize_breaks(sign_header, &Value::String(LE.to_vec()))?;
    // preg_replace( '/\r\n[ \t]+/', ' ', ... )
    let mut unfolded = Vec::with_capacity(normalized.len());
    let mut i = 0;
    while i < normalized.len() {
        if normalized[i..].starts_with(b"\r\n")
            && matches!(normalized.get(i + 2), Some(b' ' | b'\t'))
        {
            let mut j = i + 2;
            while matches!(normalized.get(j), Some(b' ' | b'\t')) {
                j += 1;
            }
            unfolded.push(b' ');
            i = j;
        } else {
            unfolded.push(normalized[i]);
            i += 1;
        }
    }
    let wsp = |b: &u8| matches!(b, b' ' | b'\t');
    let trim_wsp = |bytes: &[u8]| -> Vec<u8> {
        let start = bytes.iter().position(|b| !wsp(b)).unwrap_or(bytes.len());
        let end = bytes.iter().rposition(|b| !wsp(b)).map_or(start, |i| i + 1);
        bytes[start..end].to_vec()
    };
    let mut lines: Vec<Vec<u8>> = Vec::new();
    let mut rest = unfolded.as_slice();
    loop {
        match rest.windows(2).position(|w| w == b"\r\n") {
            Some(at) => {
                lines.push(rest[..at].to_vec());
                rest = &rest[at + 2..];
            }
            None => {
                lines.push(rest.to_vec());
                break;
            }
        }
    }
    for line in &mut lines {
        let Some(colon) = line.iter().position(|b| *b == b':') else {
            continue;
        };
        let heading = line[..colon].to_ascii_lowercase();
        // preg_replace( '/[ \t]+/', ' ', $value )
        let mut value = Vec::new();
        let mut in_run = false;
        for b in &line[colon + 1..] {
            if wsp(b) {
                if !in_run {
                    value.push(b' ');
                }
                in_run = true;
            } else {
                value.push(*b);
                in_run = false;
            }
        }
        let mut joined = trim_wsp(&heading);
        joined.push(b':');
        joined.extend(trim_wsp(&value));
        *line = joined;
    }
    Ok(lines.join(&b"\r\n"[..]))
}

/// `PHPMailer::DKIM_BodyC( $body )`.
pub fn dkim_body_c(body: &Value) -> R<Vec<u8>> {
    if !body.to_bool() {
        return Ok(b"\r\n".to_vec());
    }
    if let Value::Array(_) = body {
        return Err(type_error("rtrim", 1, "string", "string", "array"));
    }
    let normalized = normalize_breaks(body, &Value::String(LE.to_vec()))?;
    let mut out = rtrim(&normalized, b"\r\n");
    out.extend(b"\r\n");
    Ok(out)
}
