//! Port of the pinned `wp-includes/Requests/src` (namespace `WpOrg\Requests`).
//! Every class is proven by goldens recorded from the PHP classes
//! (`harness/requests_corpus.py`).
pub mod cookie;
pub mod core;
pub mod dictionary;
pub mod hooks;
pub mod idna;
pub mod input_validator;
pub mod ipv6;
pub mod iri;
pub mod response;
pub mod session;
pub mod ssl;
pub mod transport;

use wprs_php::Value;

/// A thrown PHP exception: its class and message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thrown {
    pub class: &'static str,
    pub message: String,
}

pub const INVALID_ARGUMENT: &str = "WpOrg\\Requests\\Exception\\InvalidArgument";
pub const VALUE_ERROR: &str = "ValueError";

/// `gettype( $value )`.
pub fn gettype(value: &Value) -> &'static str {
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

/// `InvalidArgument::create( $position, $name, $expected, gettype( $received ) )`
/// called from `$class::$function()`.
pub fn invalid_argument(
    class: &str,
    function: &str,
    position: usize,
    name: &str,
    expected: &str,
    received: &Value,
) -> Thrown {
    Thrown {
        class: INVALID_ARGUMENT,
        message: format!(
            "{class}::{function}(): Argument #{position} ({name}) must be of type {expected}, {} given",
            gettype(received)
        ),
    }
}

/// `(string) $value` for the values the classes accept: strings and
/// Stringable objects (whose `__string` property holds `__toString()`).
pub fn string_of(value: &Value) -> Vec<u8> {
    match value {
        Value::Object { properties, .. } => properties
            .get(&wprs_php::Key::from_bytes(b"__string".to_vec()))
            .map(Value::to_string_bytes)
            .unwrap_or_default(),
        other => other.to_string_bytes(),
    }
}

/// The type name PHP prints in a TypeError.
pub fn zend_type(value: &Value) -> String {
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
