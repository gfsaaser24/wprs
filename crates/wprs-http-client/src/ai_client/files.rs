//! `WordPress\AiClient\Files\ValueObjects\MimeType` and `WordPress\AiClient\Files\DTO\File`.
use super::dto::{convert_empty_arrays_to_objects, is_array_shape, validate_from_array_data};
use super::enums::{EnumInstance, enum_def};
use super::{
    invalid_arg, key, req_array, strict_opt_string, strict_string, weak_opt_string, weak_string,
};
use crate::requests::Thrown;
use base64::Engine as _;
use std::path::Path;
use wprs_formatting::url_parse::php_parse_url;
use wprs_php::{Key, PhpArray, Value};

const AI_RUNTIME_ERR: &str = "WordPress\\AiClient\\Common\\Exception\\RuntimeException";

fn ai_runtime(msg: impl Into<String>) -> Thrown {
    Thrown {
        class: AI_RUNTIME_ERR,
        message: msg.into(),
    }
}

fn s(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn list_strings(items: &[&str]) -> Value {
    let mut a = PhpArray::new();
    for (i, &item) in items.iter().enumerate() {
        a.insert(Key::Int(i as i64), s(item));
    }
    Value::Array(a)
}

fn kv(pairs: &[(&str, Value)]) -> PhpArray {
    let mut a = PhpArray::new();
    for (k, v) in pairs {
        a.insert(key(k.as_bytes()), v.clone());
    }
    a
}

fn php_gettype(v: &Value) -> &'static str {
    match v {
        Value::Null => "NULL",
        Value::Bool(_) => "boolean",
        Value::Int(_) => "integer",
        Value::Float(_) => "double",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object { .. } => "object",
    }
}

// ============================================================================
// MimeType
// ============================================================================

const EXTENSION_MAP: &[(&str, &str)] = &[
    // Text
    ("txt", "text/plain"),
    ("html", "text/html"),
    ("htm", "text/html"),
    ("css", "text/css"),
    ("js", "application/javascript"),
    ("json", "application/json"),
    ("xml", "application/xml"),
    ("csv", "text/csv"),
    ("md", "text/markdown"),
    // Images
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("png", "image/png"),
    ("gif", "image/gif"),
    ("bmp", "image/bmp"),
    ("webp", "image/webp"),
    ("svg", "image/svg+xml"),
    ("ico", "image/x-icon"),
    // Documents
    ("pdf", "application/pdf"),
    ("doc", "application/msword"),
    (
        "docx",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    ),
    ("xls", "application/vnd.ms-excel"),
    (
        "xlsx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    ),
    ("ppt", "application/vnd.ms-powerpoint"),
    (
        "pptx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    ),
    ("odt", "application/vnd.oasis.opendocument.text"),
    ("ods", "application/vnd.oasis.opendocument.spreadsheet"),
    // Archives
    ("zip", "application/zip"),
    ("tar", "application/x-tar"),
    ("gz", "application/gzip"),
    ("rar", "application/x-rar-compressed"),
    ("7z", "application/x-7z-compressed"),
    // Audio
    ("mp3", "audio/mpeg"),
    ("wav", "audio/wav"),
    ("ogg", "audio/ogg"),
    ("flac", "audio/flac"),
    ("m4a", "audio/m4a"),
    ("aac", "audio/aac"),
    // Video
    ("mp4", "video/mp4"),
    ("avi", "video/x-msvideo"),
    ("mov", "video/quicktime"),
    ("wmv", "video/x-ms-wmv"),
    ("flv", "video/x-flv"),
    ("webm", "video/webm"),
    ("mkv", "video/x-matroska"),
    // Fonts
    ("ttf", "font/ttf"),
    ("otf", "font/otf"),
    ("woff", "font/woff"),
    ("woff2", "font/woff2"),
    // Other
    ("php", "application/x-httpd-php"),
    ("sh", "application/x-sh"),
    ("exe", "application/x-msdownload"),
];

const DOCUMENT_TYPES: &[&str] = &[
    "application/pdf",
    "application/msword",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    "application/vnd.ms-excel",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    "application/vnd.ms-powerpoint",
    "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    "application/vnd.oasis.opendocument.text",
    "application/vnd.oasis.opendocument.spreadsheet",
];

fn is_mime_part_rest(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(
            b,
            b'!' | b'#' | b'$' | b'&' | b'-' | b'^' | b'_' | b'+' | b'.'
        )
}

fn is_valid_mime_part(part: &[u8]) -> bool {
    let Some(&first) = part.first() else {
        return false;
    };
    first.is_ascii_alphanumeric() && part[1..].iter().all(|&b| is_mime_part_rest(b))
}

fn is_valid_mime_bytes(raw: &[u8]) -> bool {
    // PHP preg_match without D allows one trailing '\n'.
    let body = raw.strip_suffix(b"\n").unwrap_or(raw);
    let Some(slash) = body.iter().position(|&b| b == b'/') else {
        return false;
    };
    is_valid_mime_part(&body[..slash]) && is_valid_mime_part(&body[slash + 1..])
}

/// `WordPress\AiClient\Files\ValueObjects\MimeType`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MimeType {
    pub value: Vec<u8>,
}

impl MimeType {
    pub const CLASS: &'static str = "WordPress\\AiClient\\Files\\ValueObjects\\MimeType";

    pub fn new(value: &Value, strict: bool) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let bytes = if strict {
            strict_string(&f, 1, "value", value)?
        } else {
            weak_string(&f, 1, "value", value)?
        };
        if !is_valid_mime_bytes(&bytes) {
            return Err(invalid_arg(format!(
                "Invalid MIME type: {}",
                String::from_utf8_lossy(&bytes)
            )));
        }
        Ok(Self {
            value: bytes.to_ascii_lowercase(),
        })
    }

    pub fn is_valid(value: &Value) -> Result<bool, Thrown> {
        let bytes = weak_string(&format!("{}::isValid", Self::CLASS), 1, "mimeType", value)?;
        Ok(is_valid_mime_bytes(&bytes))
    }

    pub fn from_extension(ext: &Value, strict: bool) -> Result<Self, Thrown> {
        let f = format!("{}::fromExtension", Self::CLASS);
        let bytes = if strict {
            strict_string(&f, 1, "extension", ext)?
        } else {
            weak_string(&f, 1, "extension", ext)?
        };
        let lower = bytes.to_ascii_lowercase();
        let lower_str = String::from_utf8_lossy(&lower);
        if let Some(&(_, mime)) = EXTENSION_MAP.iter().find(|&&(k, _)| k == lower_str) {
            Ok(Self {
                value: mime.as_bytes().to_vec(),
            })
        } else {
            Err(invalid_arg(format!("Unknown file extension: {lower_str}")))
        }
    }

    pub fn to_extension(&self) -> Result<Vec<u8>, Thrown> {
        let cur = String::from_utf8_lossy(&self.value);
        if let Some(&(ext, _)) = EXTENSION_MAP.iter().find(|&&(_, m)| m == cur) {
            Ok(ext.as_bytes().to_vec())
        } else {
            Err(invalid_arg(format!(
                "No known extension for MIME type: {cur}"
            )))
        }
    }

    pub fn is_type(&self, prefix: &Value) -> Result<bool, Thrown> {
        let bytes = weak_string(&format!("{}::isType", Self::CLASS), 1, "mimeType", prefix)?;
        let mut needle = bytes.to_ascii_lowercase();
        needle.push(b'/');
        Ok(self.value.starts_with(&needle))
    }

    pub fn is_image(&self) -> bool {
        self.value.starts_with(b"image/")
    }
    pub fn is_audio(&self) -> bool {
        self.value.starts_with(b"audio/")
    }
    pub fn is_video(&self) -> bool {
        self.value.starts_with(b"video/")
    }
    pub fn is_text(&self) -> bool {
        self.value.starts_with(b"text/")
    }
    pub fn is_document(&self) -> bool {
        let cur = String::from_utf8_lossy(&self.value);
        DOCUMENT_TYPES.contains(&cur.as_ref())
    }

    pub fn equals(&self, other: &Value) -> Result<bool, Thrown> {
        if let Some(m) = Self::from_value(other) {
            return Ok(self.value == m.value);
        }
        if let Value::String(s) = other {
            return Ok(self.value == s.to_ascii_lowercase());
        }
        Err(invalid_arg(format!(
            "Invalid MIME type comparison: {}",
            php_gettype(other)
        )))
    }

    pub fn to_string_bytes(&self) -> Vec<u8> {
        self.value.clone()
    }

    pub fn to_value(&self) -> Value {
        let mut props = PhpArray::new();
        props.insert(key(b"value"), Value::String(self.value.clone()));
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: props,
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != Self::CLASS {
            return None;
        }
        Some(Self {
            value: properties.get(&key(b"value"))?.to_string_bytes(),
        })
    }
}

// ============================================================================
// File
// ============================================================================

fn pathinfo_extension(path: &[u8]) -> Vec<u8> {
    let end = path.iter().rposition(|&b| b != b'/').map_or(0, |i| i + 1);
    let trimmed = &path[..end];
    let base = match trimmed.iter().rposition(|&b| b == b'/') {
        Some(i) => &trimmed[i + 1..],
        None => trimmed,
    };
    match base.iter().rposition(|&b| b == b'.') {
        Some(i) => base[i + 1..].to_vec(),
        None => Vec::new(),
    }
}

/// Matches PHP `filter_var($s, FILTER_VALIDATE_URL) !== false && preg_match('/^https?:\/\//i', $s)`.
pub fn file_is_url(raw: &[u8]) -> bool {
    if raw.len() < 8 {
        return false;
    }
    let lower = raw.to_ascii_lowercase();
    let rest = if let Some(r) = lower.strip_prefix(b"http://") {
        r
    } else if let Some(r) = lower.strip_prefix(b"https://") {
        r
    } else {
        return false;
    };
    // FILTER_VALIDATE_URL rejects whitespace, control chars, non-ASCII, and missing host.
    if raw.iter().any(|&b| b <= 0x20 || b >= 0x7f) {
        return false;
    }
    let host_end = rest
        .iter()
        .position(|&b| matches!(b, b'/' | b'?' | b'#'))
        .unwrap_or(rest.len());
    let authority = &rest[..host_end];
    if authority.is_empty() {
        return false;
    }
    let host_port = match authority.iter().rposition(|&b| b == b'@') {
        Some(i) => &authority[i + 1..],
        None => authority,
    };
    if host_port.is_empty() {
        return false;
    }
    let host = if host_port.starts_with(b"[") {
        let Some(end) = host_port.iter().position(|&b| b == b']') else {
            return false;
        };
        &host_port[1..end]
    } else {
        match host_port.iter().position(|&b| b == b':') {
            Some(i) => {
                let port = &host_port[i + 1..];
                if !port.is_empty() && !port.iter().all(|b| b.is_ascii_digit()) {
                    return false;
                }
                &host_port[..i]
            }
            None => host_port,
        }
    };
    if host.is_empty() {
        return false;
    }
    // Check host characters (labels)
    host.split(|&b| b == b'.').all(|label| {
        !label.is_empty()
            && !label.starts_with(b"-")
            && !label.ends_with(b"-")
            && label
                .iter()
                .all(|&b| b.is_ascii_alphanumeric() || b == b'-' || b == b':')
    })
}

/// Match `File.php`'s `$dataUriPattern` (returns `(extracted_mime, base64_data)`).
fn parse_data_uri(raw: &[u8]) -> Option<(Option<Vec<u8>>, Vec<u8>)> {
    let body = raw.strip_suffix(b"\n").unwrap_or(raw);
    let rest = body.strip_prefix(b"data:")?;
    let b64_pos = rest.windows(7).position(|w| w == b"base64,")?;
    let before = &rest[..b64_pos];
    let payload = &rest[b64_pos + 7..];
    if !is_plain_base64_body(payload) {
        return None;
    }
    if before.is_empty() {
        return Some((None, payload.to_vec()));
    }
    let mime_and_params = before.strip_suffix(b";")?;
    if mime_and_params.is_empty() {
        return Some((None, payload.to_vec()));
    }
    // Check mime_part (type/subtype) followed by optional ;k=v params
    let mut parts = mime_and_params.split(|&b| b == b';');
    let main = parts.next()?;
    if !is_valid_mime_bytes(main) || main.ends_with(b"\n") {
        return None;
    }
    for param in parts {
        let eq = param.iter().position(|&b| b == b'=')?;
        let k = &param[..eq];
        let v = &param[eq + 1..];
        let ok =
            |s: &[u8]| !s.is_empty() && s.iter().all(|&b| b.is_ascii_alphanumeric() || b == b'-');
        if !ok(k) || !ok(v) {
            return None;
        }
    }
    Some((Some(mime_and_params.to_vec()), payload.to_vec()))
}

fn is_plain_base64_body(body: &[u8]) -> bool {
    let without_eq = if let Some(s) = body.strip_suffix(b"==") {
        s
    } else if let Some(s) = body.strip_suffix(b"=") {
        s
    } else {
        body
    };
    without_eq
        .iter()
        .all(|&b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
}

fn is_plain_base64(raw: &[u8]) -> bool {
    let body = raw.strip_suffix(b"\n").unwrap_or(raw);
    is_plain_base64_body(body)
}

fn file_type_enum(val: &str) -> EnumInstance {
    let def = enum_def("WordPress\\AiClient\\Files\\Enums\\FileTypeEnum").unwrap();
    EnumInstance::from(def, &Value::String(val.as_bytes().to_vec())).unwrap()
}

/// Properties `detectAndProcessFile()` has assigned so far (`None`: untouched).
#[derive(Default)]
struct FileUpdate {
    mime_type: Option<MimeType>,
    file_type: Option<EnumInstance>,
    url: Option<Vec<u8>>,
    base64_data: Option<Vec<u8>>,
}

/// `WordPress\AiClient\Files\DTO\File`.
#[derive(Clone, Debug)]
pub struct File {
    pub mime_type: MimeType,
    pub file_type: EnumInstance,
    pub url: Option<Vec<u8>>,
    pub base64_data: Option<Vec<u8>>,
}

impl File {
    pub const CLASS: &'static str = "WordPress\\AiClient\\Files\\DTO\\File";

    pub fn new(args: &[Value], strict: bool) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let a0 = args.first().unwrap_or(&Value::Null);
        let a1 = args.get(1).unwrap_or(&Value::Null);
        let file = if strict {
            strict_string(&f, 1, "file", a0)?
        } else {
            weak_string(&f, 1, "file", a0)?
        };
        let mime = if strict {
            strict_opt_string(&f, 2, "mimeType", a1)?
        } else {
            weak_opt_string(&f, 2, "mimeType", a1)?
        };
        Self::detect_and_process_file(&file, mime.as_deref())
    }

    pub fn detect_and_process_file(
        file: &[u8],
        provided_mime: Option<&[u8]>,
    ) -> Result<Self, Thrown> {
        let mut st = FileUpdate::default();
        Self::detect_into(file, provided_mime, &mut st)?;
        Ok(Self {
            mime_type: st.mime_type.ok_or_else(|| invalid_arg("MIME type unset"))?,
            file_type: st.file_type.ok_or_else(|| invalid_arg("file type unset"))?,
            url: st.url,
            base64_data: st.base64_data,
        })
    }

    /// The private `detectAndProcessFile()` run on an existing object: each
    /// property is assigned where PHP assigns it, so a throw part-way (an
    /// invalid MIME type after the base64 data is stored) leaves the earlier
    /// assignments in place.
    pub fn detect_and_process_file_in_place(
        &mut self,
        file: &[u8],
        provided_mime: Option<&[u8]>,
    ) -> Result<(), Thrown> {
        let mut st = FileUpdate::default();
        let r = Self::detect_into(file, provided_mime, &mut st);
        if let Some(t) = st.file_type {
            self.file_type = t;
        }
        if let Some(u) = st.url {
            self.url = Some(u);
        }
        if let Some(b) = st.base64_data {
            self.base64_data = Some(b);
        }
        if let Some(m) = st.mime_type {
            self.mime_type = m;
        }
        r
    }

    /// The private method called with PHP-level arguments (weak mode).
    pub fn detect_and_process_file_method(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::detectAndProcessFile", Self::CLASS);
        let file = weak_string(&f, 1, "file", args.first().unwrap_or(&Value::Null))?;
        let mime = weak_opt_string(
            &f,
            2,
            "providedMimeType",
            args.get(1).unwrap_or(&Value::Null),
        )?;
        self.detect_and_process_file_in_place(&file, mime.as_deref())
    }

    fn detect_into(
        file: &[u8],
        provided_mime: Option<&[u8]>,
        st: &mut FileUpdate,
    ) -> Result<(), Thrown> {
        if file_is_url(file) {
            st.file_type = Some(file_type_enum("remote"));
            st.url = Some(file.to_vec());
            st.mime_type = Some(Self::determine_mime_type(provided_mime, None, Some(file))?);
            return Ok(());
        }
        if let Some((extracted, b64)) = parse_data_uri(file) {
            st.file_type = Some(file_type_enum("inline"));
            st.base64_data = Some(b64);
            st.mime_type = Some(Self::determine_mime_type(
                provided_mime,
                extracted.as_deref(),
                None,
            )?);
            return Ok(());
        }
        let path_str = String::from_utf8_lossy(file);
        if !file.contains(&0) {
            let p = Path::new(path_str.as_ref());
            if p.exists() && p.is_file() {
                st.file_type = Some(file_type_enum("inline"));
                st.base64_data = Some(Self::convert_file_to_base64(file)?);
                st.mime_type = Some(Self::determine_mime_type(provided_mime, None, Some(file))?);
                return Ok(());
            }
        }
        if is_plain_base64(file) {
            let Some(pm) = provided_mime else {
                return Err(invalid_arg(
                    "MIME type is required when providing plain base64 data without data URI format.",
                ));
            };
            st.file_type = Some(file_type_enum("inline"));
            st.base64_data = Some(file.to_vec());
            st.mime_type = Some(MimeType::new(&Value::String(pm.to_vec()), true)?);
            return Ok(());
        }
        Err(invalid_arg(
            "Invalid file provided. Expected URL, base64 data, or valid local file path.",
        ))
    }

    pub fn convert_file_to_base64(file_path: &[u8]) -> Result<Vec<u8>, Thrown> {
        // file_get_contents() raises ValueError (not silenced by @) for these.
        if file_path.is_empty() {
            return Err(Thrown {
                class: "ValueError",
                message: "Path cannot be empty".to_string(),
            });
        }
        if file_path.contains(&0) {
            return Err(Thrown {
                class: "ValueError",
                message:
                    "file_get_contents(): Argument #1 ($filename) must not contain any null bytes"
                        .to_string(),
            });
        }
        let p = String::from_utf8_lossy(file_path);
        match std::fs::read(p.as_ref()) {
            Ok(bytes) => Ok(base64::engine::general_purpose::STANDARD
                .encode(&bytes)
                .into_bytes()),
            Err(_) => Err(ai_runtime(format!("Unable to read file: {p}"))),
        }
    }

    pub fn determine_mime_type(
        provided: Option<&[u8]>,
        extracted: Option<&[u8]>,
        path_or_url: Option<&[u8]>,
    ) -> Result<MimeType, Thrown> {
        if let Some(p) = provided {
            return MimeType::new(&Value::String(p.to_vec()), true);
        }
        if let Some(e) = extracted {
            return MimeType::new(&Value::String(e.to_vec()), true);
        }
        if let Some(pu) = path_or_url {
            let path = match php_parse_url(pu) {
                Value::Array(parts) => parts
                    .get(&key(b"path"))
                    .map(Value::to_string_bytes)
                    .unwrap_or_else(|| pu.to_vec()),
                _ => pu.to_vec(),
            };
            // strtok($path, '?#')
            let clean = match path.iter().position(|&b| b == b'?' || b == b'#') {
                Some(0) => path.as_slice(),
                Some(i) => &path[..i],
                None => path.as_slice(),
            };
            let ext = pathinfo_extension(clean);
            if !ext.is_empty()
                && let Ok(mt) = MimeType::from_extension(&Value::String(ext), true)
            {
                return Ok(mt);
            }
        }
        Err(invalid_arg(
            "Unable to determine MIME type. Please provide it explicitly.",
        ))
    }

    pub fn get_file_type(&self) -> EnumInstance {
        self.file_type.clone()
    }
    pub fn is_inline(&self) -> bool {
        self.file_type.value == b"inline"
    }
    pub fn is_remote(&self) -> bool {
        self.file_type.value == b"remote"
    }
    pub fn get_url(&self) -> Value {
        self.url.clone().map_or(Value::Null, Value::String)
    }
    pub fn get_base64_data(&self) -> Value {
        self.base64_data.clone().map_or(Value::Null, Value::String)
    }
    pub fn get_data_uri(&self) -> Value {
        let Some(b64) = &self.base64_data else {
            return Value::Null;
        };
        let mut out = Vec::with_capacity(13 + self.mime_type.value.len() + b64.len());
        out.extend_from_slice(b"data:");
        out.extend_from_slice(&self.mime_type.value);
        out.extend_from_slice(b";base64,");
        out.extend_from_slice(b64);
        Value::String(out)
    }
    pub fn get_mime_type(&self) -> Value {
        Value::String(self.mime_type.to_string_bytes())
    }
    pub fn get_mime_type_object(&self) -> MimeType {
        self.mime_type.clone()
    }
    pub fn is_video(&self) -> bool {
        self.mime_type.is_video()
    }
    pub fn is_image(&self) -> bool {
        self.mime_type.is_image()
    }
    pub fn is_audio(&self) -> bool {
        self.mime_type.is_audio()
    }
    pub fn is_text(&self) -> bool {
        self.mime_type.is_text()
    }
    pub fn is_document(&self) -> bool {
        self.mime_type.is_document()
    }
    pub fn is_mime_type(&self, arg: &Value) -> Result<bool, Thrown> {
        let t = weak_string(&format!("{}::isMimeType", Self::CLASS), 1, "type", arg)?;
        self.mime_type.is_type(&Value::String(t))
    }

    pub fn get_json_schema() -> PhpArray {
        let pattern =
            "^[a-zA-Z0-9][a-zA-Z0-9!#$&\\-\\^_+.]*\\/[a-zA-Z0-9][a-zA-Z0-9!#$&\\-\\^_+.]*$";
        let mut one_of = PhpArray::new();
        one_of.insert(
            Key::Int(0),
            Value::Array(kv(&[
                (
                    "properties",
                    Value::Array(kv(&[
                        (
                            "fileType",
                            Value::Array(kv(&[
                                ("type", s("string")),
                                ("const", s("remote")),
                                ("description", s("The file type.")),
                            ])),
                        ),
                        (
                            "mimeType",
                            Value::Array(kv(&[
                                ("type", s("string")),
                                ("description", s("The MIME type of the file.")),
                                ("pattern", s(pattern)),
                            ])),
                        ),
                        (
                            "url",
                            Value::Array(kv(&[
                                ("type", s("string")),
                                ("format", s("uri")),
                                ("description", s("The URL to the remote file.")),
                            ])),
                        ),
                    ])),
                ),
                ("required", list_strings(&["fileType", "mimeType", "url"])),
            ])),
        );
        one_of.insert(
            Key::Int(1),
            Value::Array(kv(&[
                (
                    "properties",
                    Value::Array(kv(&[
                        (
                            "fileType",
                            Value::Array(kv(&[
                                ("type", s("string")),
                                ("const", s("inline")),
                                ("description", s("The file type.")),
                            ])),
                        ),
                        (
                            "mimeType",
                            Value::Array(kv(&[
                                ("type", s("string")),
                                ("description", s("The MIME type of the file.")),
                                ("pattern", s(pattern)),
                            ])),
                        ),
                        (
                            "base64Data",
                            Value::Array(kv(&[
                                ("type", s("string")),
                                ("description", s("The base64-encoded file data.")),
                            ])),
                        ),
                    ])),
                ),
                (
                    "required",
                    list_strings(&["fileType", "mimeType", "base64Data"]),
                ),
            ])),
        );
        kv(&[("type", s("object")), ("oneOf", Value::Array(one_of))])
    }

    pub fn to_array(&self) -> Result<PhpArray, Thrown> {
        let mut data = PhpArray::new();
        data.insert(
            key(b"fileType"),
            Value::String(self.file_type.value.clone()),
        );
        data.insert(
            key(b"mimeType"),
            Value::String(self.mime_type.to_string_bytes()),
        );
        if let Some(u) = &self.url {
            data.insert(key(b"url"), Value::String(u.clone()));
        } else if !self.is_remote()
            && let Some(b64) = &self.base64_data
        {
            data.insert(key(b"base64Data"), Value::String(b64.clone()));
        } else {
            return Err(ai_runtime(
                "File requires either url or base64Data. This should not be a possible condition.",
            ));
        }
        Ok(data)
    }

    pub fn from_array(arg: &Value) -> Result<Self, Thrown> {
        let arr = req_array(&format!("{}::fromArray", Self::CLASS), 1, "array", arg)?;
        validate_from_array_data(Self::CLASS, &arr, &["fileType"])?;
        let mime = arr.get(&key(b"mimeType")).cloned().unwrap_or(Value::Null);
        if let Some(u) = arr.get(&key(b"url"))
            && !matches!(u, Value::Null)
        {
            return Self::new(&[u.clone(), mime], true);
        }
        if let Some(b64) = arr.get(&key(b"base64Data"))
            && !matches!(b64, Value::Null)
        {
            return Self::new(&[b64.clone(), mime], true);
        }
        Err(invalid_arg("File requires either url or base64Data."))
    }

    pub fn is_array_shape(arg: &Value) -> Result<bool, Thrown> {
        let arr = req_array(
            "WordPress\\AiClient\\Common\\AbstractDataTransferObject::isArrayShape",
            1,
            "array",
            arg,
        )?;
        is_array_shape(Self::from_array(&Value::Array(arr)))
    }

    pub fn json_serialize(&self) -> Result<Value, Thrown> {
        Ok(convert_empty_arrays_to_objects(
            Value::Array(self.to_array()?),
            &Self::get_json_schema(),
        ))
    }

    pub fn is_url_method(arg: &Value) -> Result<bool, Thrown> {
        let s = weak_string(&format!("{}::isUrl", Self::CLASS), 1, "string", arg)?;
        Ok(file_is_url(&s))
    }

    pub fn convert_file_to_base64_method(arg: &Value) -> Result<Value, Thrown> {
        let s = weak_string(
            &format!("{}::convertFileToBase64", Self::CLASS),
            1,
            "filePath",
            arg,
        )?;
        Self::convert_file_to_base64(&s).map(Value::String)
    }

    pub fn determine_mime_type_method(args: &[Value]) -> Result<MimeType, Thrown> {
        let f = format!("{}::determineMimeType", Self::CLASS);
        let p = weak_opt_string(
            &f,
            1,
            "providedMimeType",
            args.first().unwrap_or(&Value::Null),
        )?;
        let e = weak_opt_string(
            &f,
            2,
            "extractedMimeType",
            args.get(1).unwrap_or(&Value::Null),
        )?;
        let u = weak_opt_string(&f, 3, "pathOrUrl", args.get(2).unwrap_or(&Value::Null))?;
        Self::determine_mime_type(p.as_deref(), e.as_deref(), u.as_deref())
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                (
                    "base64Data",
                    self.base64_data.clone().map_or(Value::Null, Value::String),
                ),
                ("fileType", self.file_type.to_value()),
                ("mimeType", self.mime_type.to_value()),
                ("url", self.url.clone().map_or(Value::Null, Value::String)),
            ]),
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != Self::CLASS {
            return None;
        }
        let mime_type = MimeType::from_value(properties.get(&key(b"mimeType"))?)?;
        let file_type = EnumInstance::from_value(properties.get(&key(b"fileType"))?)?;
        let url = match properties.get(&key(b"url")) {
            Some(Value::String(b)) => Some(b.clone()),
            _ => None,
        };
        let base64_data = match properties.get(&key(b"base64Data")) {
            Some(Value::String(b)) => Some(b.clone()),
            _ => None,
        };
        Some(Self {
            mime_type,
            file_type,
            url,
            base64_data,
        })
    }
}
