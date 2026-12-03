//! Port of `Services_JSON` and `Services_JSON_Error` (`wp-includes/class-json.php`).
//!
//! All methods are deprecated since WordPress 5.3.0 in favour of PHP's native
//! JSON extension, and fire `deprecated_function_run` / `deprecated_constructor_run`.

use serde_json::Value as Json;
use wprs_php::Value;

use crate::{HookContext, do_action};

pub const SERVICES_JSON_LOOSE_TYPE: u32 = 16;
pub const SERVICES_JSON_SUPPRESS_ERRORS: u32 = 32;
pub const SERVICES_JSON_USE_TO_JSON: u32 = 64;

fn fire_deprecated<C: HookContext>(ctx: &mut C, method: &str) {
    do_action(
        ctx,
        "deprecated_function_run",
        &[
            Value::String(method.as_bytes().to_vec()),
            Value::String(b"The PHP native JSON extension".to_vec()),
            Value::String(b"5.3.0".to_vec()),
        ],
    );
}

fn fire_deprecated_ctor<C: HookContext>(ctx: &mut C, class: &str) {
    do_action(
        ctx,
        "deprecated_constructor_run",
        &[
            Value::String(class.as_bytes().to_vec()),
            Value::String(b"5.3.0".to_vec()),
            Value::String(class.as_bytes().to_vec()),
        ],
    );
}

/// Rust port of `Services_JSON_Error`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServicesJsonError {
    pub message: String,
    pub code: Option<i64>,
}

impl ServicesJsonError {
    /// `Services_JSON_Error::__construct( $message = 'unknown error', ... )`
    pub fn new<C: HookContext>(ctx: &mut C, message: &str, code: Option<i64>) -> Self {
        fire_deprecated(ctx, "Services_JSON_Error::__construct");
        Self {
            message: message.to_string(),
            code,
        }
    }

    /// PHP4 constructor `Services_JSON_Error::Services_JSON_Error(...)`
    #[allow(clippy::self_named_constructors)]
    pub fn services_json_error<C: HookContext>(
        ctx: &mut C,
        message: &str,
        code: Option<i64>,
    ) -> Self {
        fire_deprecated_ctor(ctx, "Services_JSON_Error");
        Self::new(ctx, message, code)
    }
}

/// Result of `Services_JSON::encode` / `_encode` / `name_value`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServicesJsonEncoded {
    Ok(String),
    Error(ServicesJsonError),
}

/// Rust port of `Services_JSON`.
#[derive(Debug, Clone)]
pub struct ServicesJson {
    pub use_flags: u32,
}

impl ServicesJson {
    /// `Services_JSON::__construct( $use = 0 )`
    pub fn new<C: HookContext>(ctx: &mut C, use_flags: u32) -> Self {
        fire_deprecated(ctx, "Services_JSON::__construct");
        Self { use_flags }
    }

    /// PHP4 constructor `Services_JSON::Services_JSON( $use = 0 )`
    #[allow(clippy::self_named_constructors)]
    pub fn services_json<C: HookContext>(ctx: &mut C, use_flags: u32) -> Self {
        fire_deprecated_ctor(ctx, "Services_JSON");
        Self::new(ctx, use_flags)
    }

    /// `Services_JSON::utf162utf8( $utf16 )` (big-endian 2-byte UTF-16 code unit -> UTF-8)
    pub fn utf162utf8<C: HookContext>(&self, ctx: &mut C, utf16: &[u8]) -> String {
        fire_deprecated(ctx, "Services_JSON::utf162utf8");
        if utf16.len() < 2 {
            return String::new();
        }
        let cp = ((u32::from(utf16[0])) << 8) | u32::from(utf16[1]);
        char::from_u32(cp)
            .map(|c| c.to_string())
            .unwrap_or_default()
    }

    /// `Services_JSON::utf82utf16( $utf8 )` (single UTF-8 char -> big-endian 2-byte UTF-16)
    pub fn utf82utf16<C: HookContext>(&self, ctx: &mut C, utf8: &str) -> Vec<u8> {
        fire_deprecated(ctx, "Services_JSON::utf82utf16");
        let mut out = Vec::new();
        for ch in utf8.chars() {
            let mut buf = [0u16; 2];
            for unit in ch.encode_utf16(&mut buf) {
                out.extend_from_slice(&unit.to_be_bytes());
            }
        }
        out
    }

    /// `Services_JSON::encode( $var )`
    pub fn encode<C: HookContext>(&self, ctx: &mut C, val: &Json) -> ServicesJsonEncoded {
        fire_deprecated(ctx, "Services_JSON::encode");
        self.encode_unsafe(ctx, val)
    }

    /// `Services_JSON::encodeUnsafe( $var )`
    pub fn encode_unsafe<C: HookContext>(&self, ctx: &mut C, val: &Json) -> ServicesJsonEncoded {
        fire_deprecated(ctx, "Services_JSON::encodeUnsafe");
        self._encode(ctx, val)
    }

    /// `Services_JSON::_encode( $var )`
    pub fn _encode<C: HookContext>(&self, ctx: &mut C, val: &Json) -> ServicesJsonEncoded {
        fire_deprecated(ctx, "Services_JSON::_encode");
        match val {
            Json::Null => ServicesJsonEncoded::Ok("null".to_string()),
            Json::Bool(b) => ServicesJsonEncoded::Ok(if *b { "true" } else { "false" }.to_string()),
            Json::Number(n) => ServicesJsonEncoded::Ok(n.to_string()),
            Json::String(s) => ServicesJsonEncoded::Ok(Self::encode_string(s)),
            Json::Array(arr) => {
                let mut parts = Vec::with_capacity(arr.len());
                for item in arr {
                    match self._encode(ctx, item) {
                        ServicesJsonEncoded::Ok(s) => parts.push(s),
                        err => return err,
                    }
                }
                ServicesJsonEncoded::Ok(format!("[{}]", parts.join(",")))
            }
            Json::Object(map) => {
                let mut parts = Vec::with_capacity(map.len());
                for (k, v) in map {
                    match self.name_value(ctx, k, v) {
                        ServicesJsonEncoded::Ok(s) => parts.push(s),
                        err => return err,
                    }
                }
                ServicesJsonEncoded::Ok(format!("{{{}}}", parts.join(",")))
            }
        }
    }

    fn encode_string(s: &str) -> String {
        let mut out = String::with_capacity(s.len() + 2);
        out.push('"');
        for ch in s.chars() {
            match ch {
                '\x08' => out.push_str("\\b"),
                '\t' => out.push_str("\\t"),
                '\n' => out.push_str("\\n"),
                '\x0c' => out.push_str("\\f"),
                '\r' => out.push_str("\\r"),
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '/' => out.push_str("\\/"),
                c if (c as u32) >= 0x20 && (c as u32) <= 0x7f => out.push(c),
                c => {
                    let mut buf = [0u16; 2];
                    for unit in c.encode_utf16(&mut buf) {
                        out.push_str(&format!("\\u{unit:04x}"));
                    }
                }
            }
        }
        out.push('"');
        out
    }

    /// `Services_JSON::name_value( $name, $value )`
    pub fn name_value<C: HookContext>(
        &self,
        ctx: &mut C,
        name: &str,
        val: &Json,
    ) -> ServicesJsonEncoded {
        fire_deprecated(ctx, "Services_JSON::name_value");
        let encoded_val = match self._encode(ctx, val) {
            ServicesJsonEncoded::Ok(s) => s,
            err => return err,
        };
        let encoded_key = match self._encode(ctx, &Json::String(name.to_string())) {
            ServicesJsonEncoded::Ok(s) => s,
            err => return err,
        };
        ServicesJsonEncoded::Ok(format!("{encoded_key}:{encoded_val}"))
    }

    /// `Services_JSON::reduce_string( $str )`
    pub fn reduce_string<C: HookContext>(&self, ctx: &mut C, input: &str) -> String {
        fire_deprecated(ctx, "Services_JSON::reduce_string");
        // Strip single-line // comments on their own line
        let mut lines = Vec::new();
        for line in input.lines() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            lines.push(line);
        }
        let mut s = lines.join("\n");
        // Strip leading /* ... */ comment
        let trimmed_start = s.trim_start();
        if let Some(after_open) = trimmed_start.strip_prefix("/*")
            && let Some(close) = after_open.find("*/")
        {
            s = after_open[close + 2..].to_string();
        }
        // Strip trailing /* ... */ comment
        let trimmed_end = s.trim_end();
        if let Some(before_close) = trimmed_end.strip_suffix("*/")
            && let Some(open) = before_close.rfind("/*")
        {
            s = before_close[..open].to_string();
        }
        s.trim().to_string()
    }

    /// `Services_JSON::decode( $str )`
    pub fn decode<C: HookContext>(&self, ctx: &mut C, input: &str) -> Result<Json, String> {
        fire_deprecated(ctx, "Services_JSON::decode");
        let reduced = self.reduce_string(ctx, input);
        serde_json::from_str(&reduced).map_err(|e| e.to_string())
    }

    /// `Services_JSON::isError( $data, $code = null )`
    pub fn is_error<C: HookContext>(&self, ctx: &mut C, encoded: &ServicesJsonEncoded) -> bool {
        fire_deprecated(ctx, "Services_JSON::isError");
        matches!(encoded, ServicesJsonEncoded::Error(_))
    }

    /// `Services_JSON::strlen8( $str )`
    pub fn strlen8<C: HookContext>(&self, ctx: &mut C, s: &[u8]) -> usize {
        fire_deprecated(ctx, "Services_JSON::strlen8");
        s.len()
    }

    /// `Services_JSON::substr8( $string, $start, $length = false )`
    pub fn substr8<C: HookContext>(
        &self,
        ctx: &mut C,
        s: &[u8],
        start: isize,
        length: Option<isize>,
    ) -> Vec<u8> {
        fire_deprecated(ctx, "Services_JSON::substr8");
        let len = s.len() as isize;
        let from = if start < 0 {
            (len + start).max(0) as usize
        } else {
            (start.min(len)) as usize
        };
        let slice_len = match length {
            None => s.len().saturating_sub(from),
            Some(l) if l >= 0 => (l as usize).min(s.len().saturating_sub(from)),
            Some(l) => {
                let end = (len + l).max(from as isize) as usize;
                end.saturating_sub(from)
            }
        };
        s[from..from + slice_len].to_vec()
    }
}
