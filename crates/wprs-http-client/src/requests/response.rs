//! `WpOrg\Requests\Exception` and its subclasses, and `WpOrg\Requests\Response`.
use super::{Thrown, string_of};
use wprs_php::{Key, PhpArray, Value};

const NS: &str = "WpOrg\\Requests\\";

/// The `Status{code}` classes of `Exception\Http`: code and reason.
pub const STATUSES: [(i64, &str); 32] = [
    (304, "Not Modified"),
    (305, "Use Proxy"),
    (306, "Switch Proxy"),
    (400, "Bad Request"),
    (401, "Unauthorized"),
    (402, "Payment Required"),
    (403, "Forbidden"),
    (404, "Not Found"),
    (405, "Method Not Allowed"),
    (406, "Not Acceptable"),
    (407, "Proxy Authentication Required"),
    (408, "Request Timeout"),
    (409, "Conflict"),
    (410, "Gone"),
    (411, "Length Required"),
    (412, "Precondition Failed"),
    (413, "Request Entity Too Large"),
    (414, "Request-URI Too Large"),
    (415, "Unsupported Media Type"),
    (416, "Requested Range Not Satisfiable"),
    (417, "Expectation Failed"),
    (418, "I'm A Teapot"),
    (428, "Precondition Required"),
    (429, "Too Many Requests"),
    (431, "Request Header Fields Too Large"),
    (500, "Internal Server Error"),
    (501, "Not Implemented"),
    (502, "Bad Gateway"),
    (503, "Service Unavailable"),
    (504, "Gateway Timeout"),
    (505, "HTTP Version Not Supported"),
    (511, "Network Authentication Required"),
];

/// An exception as the oracle dumps it.
#[derive(Clone, Debug)]
pub struct Raised {
    pub class: String,
    pub message: Vec<u8>,
    pub code: i64,
    pub kind: Value,
    pub data: Value,
    pub reason: Option<Value>,
}

impl Raised {
    pub fn dump(&self) -> Value {
        let mut out = PhpArray::new();
        let mut put = |k: &str, v: Value| out.insert(Key::from_bytes(k.as_bytes().to_vec()), v);
        put("class", Value::String(self.class.clone().into_bytes()));
        put("message", Value::String(self.message.clone()));
        put("code", Value::Int(self.code));
        put("type", self.kind.clone());
        put("data", self.data.clone());
        put("reason", self.reason.clone().unwrap_or(Value::Null));
        Value::Array(out)
    }
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

/// `new Exception( $message, $type, $data, $code )`.
pub fn exception(message: &Value, kind: &Value, data: &Value, code: &Value) -> Raised {
    Raised {
        class: format!("{NS}Exception"),
        message: string_of(message),
        code: code.to_int(),
        kind: kind.clone(),
        data: data.clone(),
        reason: None,
    }
}

/// `(int) $status_code` for a `Response` object carried as data.
fn response_code(data: &Value) -> Option<i64> {
    match data {
        Value::Object { class, properties } if class == &format!("{NS}Response") => Some(
            properties
                .get(&Key::from_bytes(b"status_code".to_vec()))
                .map_or(0, Value::to_int),
        ),
        _ => None,
    }
}

/// `new Http( $reason, $data )` (code 0), `new Status404( ... )` and
/// `new StatusUnknown( ... )`: `class` is `Http`, `Status{code}` or `StatusUnknown`.
pub fn http(class: &str, reason: &Value, data: &Value) -> Option<Raised> {
    let (full, mut code, mut default_reason) = match class {
        "Http" => (format!("{NS}Exception\\Http"), 0, "Unknown".to_owned()),
        "StatusUnknown" => (
            format!("{NS}Exception\\Http\\StatusUnknown"),
            0,
            "Unknown".to_owned(),
        ),
        other => {
            let number: i64 = other.strip_prefix("Status")?.parse().ok()?;
            let (_, reason) = STATUSES.iter().find(|(c, _)| *c == number)?;
            (
                format!("{NS}Exception\\Http\\Status{number}"),
                number,
                (*reason).to_owned(),
            )
        }
    };
    if class == "StatusUnknown"
        && let Some(c) = response_code(data)
    {
        code = c;
    }
    let reason_value = if matches!(reason, Value::Null) {
        text(&default_reason)
    } else {
        default_reason = String::from_utf8_lossy(&string_of(reason)).into_owned();
        let _ = &default_reason;
        reason.clone()
    };
    let mut message = format!("{code} ").into_bytes();
    message.extend(string_of(&reason_value));
    Some(Raised {
        class: full,
        message,
        code,
        kind: text("httpresponse"),
        data: data.clone(),
        reason: Some(reason_value),
    })
}

/// `Http::get_class( $code )`.
pub fn http_get_class(code: &Value) -> Vec<u8> {
    let unknown = format!("{NS}Exception\\Http\\StatusUnknown").into_bytes();
    if !code.to_bool() {
        return unknown;
    }
    let number = code.to_int();
    if STATUSES.iter().any(|(c, _)| *c == number) {
        return format!("\\{NS}Exception\\Http\\Status{number}").into_bytes();
    }
    unknown
}

/// `new Curl( $message, $type, $data, $code )` of `Exception\Transport`.
pub fn transport_curl(message: &Value, kind: &Value, data: &Value, code: &Value) -> Raised {
    let kind = if matches!(kind, Value::Null) {
        text("Unknown")
    } else {
        kind.clone()
    };
    let code = if matches!(code, Value::Null) {
        -1
    } else {
        code.to_int()
    };
    let reason = if matches!(message, Value::Null) {
        text("Unknown")
    } else {
        message.clone()
    };
    let mut text_message = format!("{code} ").into_bytes();
    text_message.extend(string_of(&reason));
    Raised {
        class: format!("{NS}Exception\\Transport\\Curl"),
        message: text_message,
        code,
        kind,
        data: data.clone(),
        reason: Some(reason),
    }
}

/// The comparison `$code > 307 && $code < 400` for the status values the
/// programs use (integers, floats, numeric strings, booleans, null).
fn between_307_and_400(code: &Value) -> bool {
    let number = |v: &Value| -> Option<f64> {
        match v {
            Value::Int(i) => Some(*i as f64),
            Value::Float(f) => Some(*f),
            Value::String(s) => std::str::from_utf8(s).ok()?.trim().parse::<f64>().ok(),
            _ => None,
        }
    };
    match code {
        Value::Bool(_) | Value::Null => false,
        other => number(other).is_some_and(|n| n > 307.0 && n < 400.0),
    }
}

/// `Response::is_redirect()`.
pub fn is_redirect(status_code: &Value) -> bool {
    matches!(status_code, Value::Int(300 | 301 | 302 | 303 | 307))
        || between_307_and_400(status_code)
}

/// `Response::throw_for_status( $allow_redirects )`: the exception it throws.
pub fn throw_for_status(
    status_code: &Value,
    success: &Value,
    allow_redirects: &Value,
) -> Option<Raised> {
    if is_redirect(status_code) {
        if !matches!(allow_redirects, Value::Bool(true)) {
            return Some(Raised {
                class: format!("{NS}Exception"),
                message: b"Redirection not allowed".to_vec(),
                code: 0,
                kind: text("response.no_redirects"),
                data: Value::Null,
                reason: None,
            });
        }
        return None;
    }
    if success.to_bool() {
        return None;
    }
    let class = http_get_class(status_code);
    let short = String::from_utf8_lossy(&class)
        .rsplit('\\')
        .next()
        .unwrap_or("")
        .to_owned();
    let mut response = PhpArray::new();
    response.insert(
        Key::from_bytes(b"status_code".to_vec()),
        status_code.clone(),
    );
    let data = Value::Object {
        class: format!("{NS}Response"),
        properties: response,
    };
    http(&short, &Value::Null, &data)
}

/// `Response::decode_body( $associative, $depth )` with JSON_OBJECT_AS_ARRAY.
pub fn decode_body(body: &[u8], depth: i64) -> Result<Value, Thrown> {
    let syntax = || Thrown {
        class: "WpOrg\\Requests\\Exception",
        message: "Unable to parse JSON data: Syntax error".to_owned(),
    };
    // json_decode() answers an empty string before it looks at the depth.
    if body.is_empty() {
        return Err(syntax());
    }
    if depth <= 0 {
        return Err(Thrown {
            class: "ValueError",
            message: "json_decode(): Argument #3 ($depth) must be greater than 0".to_owned(),
        });
    }
    wprs_php::json::json_decode_assoc(body, depth as usize, false).map_err(|code| {
        let reason = match code {
            1 => "Maximum stack depth exceeded",
            3 => "Control character error, possibly incorrectly encoded",
            4 => "Syntax error",
            5 => "Malformed UTF-8 characters, possibly incorrectly encoded",
            10 => "Single unpaired UTF-16 surrogate in unicode escape",
            _ => "Unknown error",
        };
        Thrown {
            class: "WpOrg\\Requests\\Exception",
            message: format!("Unable to parse JSON data: {reason}"),
        }
    })
}
