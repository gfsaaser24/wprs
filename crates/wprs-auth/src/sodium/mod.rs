//! Pure-Rust port of WordPress's bundled `wp-includes/sodium_compat` library.
//!
//! Behaviour and exception types/messages match the pinned PHP 7.1.4
//! `sodium_compat` implementation (with `ParagonIE_Sodium_Compat::$disableFallbackForUnitTests = true`).

pub mod aegis;
pub mod aes;
pub mod base64;
pub mod blake2b;
pub mod chacha20;
pub mod compat;
pub mod core32;
pub mod core32_ciphers;
pub mod core32_curve;
pub mod crypto;
pub mod curve25519;
pub mod curve25519_ge;
pub mod curve25519_h;
pub mod ed25519;
pub mod file;
pub mod poly1305;
pub mod polyfill;
pub mod ristretto255;
pub mod salsa20;
pub mod secretstream;
pub mod siphash;
pub mod spl_fixed_array;
pub mod util;
pub mod x25519;

use wprs_php::Value;

/// Exception thrown by a `sodium_compat` method, matching PHP class and message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SodiumError {
    pub class: &'static str,
    pub message: String,
}

impl SodiumError {
    pub fn type_error(message: impl Into<String>) -> Self {
        Self {
            class: "TypeError",
            message: message.into(),
        }
    }

    pub fn sodium(message: impl Into<String>) -> Self {
        Self {
            class: "SodiumException",
            message: message.into(),
        }
    }

    pub fn range(message: impl Into<String>) -> Self {
        Self {
            class: "RangeException",
            message: message.into(),
        }
    }

    pub fn invalid_argument(message: impl Into<String>) -> Self {
        Self {
            class: "InvalidArgumentException",
            message: message.into(),
        }
    }

    pub fn out_of_bounds(message: impl Into<String>) -> Self {
        Self {
            class: "OutOfBoundsException",
            message: message.into(),
        }
    }

    pub fn arithmetic(message: impl Into<String>) -> Self {
        Self {
            class: "ArithmeticError",
            message: message.into(),
        }
    }

    pub fn value_error(message: impl Into<String>) -> Self {
        Self {
            class: "ValueError",
            message: message.into(),
        }
    }

    pub fn argument_count(message: impl Into<String>) -> Self {
        Self {
            class: "ArgumentCountError",
            message: message.into(),
        }
    }

    pub fn runtime(message: impl Into<String>) -> Self {
        Self {
            class: "RuntimeException",
            message: message.into(),
        }
    }
}

/// PHP `gettype($value)` string.
pub fn php_gettype(value: &Value) -> &'static str {
    match value {
        Value::Null => "NULL",
        Value::Bool(_) => "boolean",
        Value::Int(_) => "integer",
        Value::Float(_) => "double",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object { .. } => "object",
    }
}

/// PHP 8.3 type name in `TypeError` messages (`true`/`false` for booleans).
pub fn php_debug_type(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(true) => "true".to_owned(),
        Value::Bool(false) => "false".to_owned(),
        Value::Int(_) => "int".to_owned(),
        Value::Float(_) => "float".to_owned(),
        Value::String(_) => "string".to_owned(),
        Value::Array(_) => "array".to_owned(),
        Value::Object { class, .. } => class.clone(),
    }
}

/// PHP 8 arithmetic right shift (`$val >> $shift`) on 64-bit integers.
pub fn php_shr(val: i64, shift: i64) -> Result<i64, SodiumError> {
    if shift < 0 {
        return Err(SodiumError::arithmetic("Bit shift by negative number"));
    }
    if shift >= 64 {
        Ok(if val < 0 { -1 } else { 0 })
    } else {
        Ok(val >> (shift as u32))
    }
}

/// PHP 8 left shift (`$val << $shift`) on 64-bit integers.
pub fn php_shl(val: i64, shift: i64) -> Result<i64, SodiumError> {
    if shift < 0 {
        return Err(SodiumError::arithmetic("Bit shift by negative number"));
    }
    if shift >= 64 {
        Ok(0)
    } else {
        Ok(((val as u64) << (shift as u32)) as i64)
    }
}

/// Require a PHP string value or return `TypeError` with `message`.
pub fn require_string(value: &Value, message: impl Into<String>) -> Result<&[u8], SodiumError> {
    match value {
        Value::String(bytes) => Ok(bytes.as_slice()),
        _ => Err(SodiumError::type_error(message)),
    }
}
