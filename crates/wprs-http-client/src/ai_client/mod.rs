//! Port of `wp-includes/php-ai-client/src` common enums, DTOs, and tool types.
pub mod contracts;
pub mod dto;
pub mod enums;
pub mod files;
pub mod http;
pub mod http_util;
pub mod messages;
pub mod model_config;
pub mod obj;
pub mod openai_discovery;
pub mod prompt_builder;
pub mod provider_registry;
pub mod providers;
pub mod requirements;
pub mod results;
pub mod runtime;
pub mod tools;

use crate::requests::{Thrown, zend_type};
use wprs_php::{Key, PhpArray, Value};

pub(crate) const AI_INVALID_ARG: &str =
    "WordPress\\AiClient\\Common\\Exception\\InvalidArgumentException";

pub(crate) fn key(bytes: &[u8]) -> Key {
    Key::from_bytes(bytes.to_vec())
}

pub(crate) fn invalid_arg(message: impl Into<String>) -> Thrown {
    Thrown {
        class: AI_INVALID_ARG,
        message: message.into(),
    }
}

pub(crate) fn bad_method_call(message: impl Into<String>) -> Thrown {
    Thrown {
        class: "BadMethodCallException",
        message: message.into(),
    }
}

pub(crate) fn type_error(
    function: &str,
    pos: usize,
    name: &str,
    expected: &str,
    value: &Value,
) -> Thrown {
    Thrown {
        class: "TypeError",
        message: format!(
            "{function}(): Argument #{pos} (${name}) must be of type {expected}, {} given",
            zend_type(value)
        ),
    }
}

pub(crate) fn weak_string(
    function: &str,
    pos: usize,
    name: &str,
    value: &Value,
) -> Result<Vec<u8>, Thrown> {
    match value {
        Value::Null | Value::Array(_) | Value::Object { .. } => {
            Err(type_error(function, pos, name, "string", value))
        }
        other => Ok(other.to_string_bytes()),
    }
}

pub(crate) fn strict_string(
    function: &str,
    pos: usize,
    name: &str,
    value: &Value,
) -> Result<Vec<u8>, Thrown> {
    match value {
        Value::String(s) => Ok(s.clone()),
        other => Err(type_error(function, pos, name, "string", other)),
    }
}

pub(crate) fn weak_opt_string(
    function: &str,
    pos: usize,
    name: &str,
    value: &Value,
) -> Result<Option<Vec<u8>>, Thrown> {
    match value {
        Value::Null => Ok(None),
        Value::Array(_) | Value::Object { .. } => {
            Err(type_error(function, pos, name, "?string", value))
        }
        other => Ok(Some(other.to_string_bytes())),
    }
}

pub(crate) fn strict_opt_string(
    function: &str,
    pos: usize,
    name: &str,
    value: &Value,
) -> Result<Option<Vec<u8>>, Thrown> {
    match value {
        Value::Null => Ok(None),
        Value::String(s) => Ok(Some(s.clone())),
        other => Err(type_error(function, pos, name, "?string", other)),
    }
}

pub(crate) fn weak_opt_int(
    function: &str,
    pos: usize,
    name: &str,
    value: &Value,
) -> Result<Option<i64>, Thrown> {
    if matches!(value, Value::Null) {
        return Ok(None);
    }
    let fail = || type_error(function, pos, name, "?int", value);
    match value {
        Value::Int(i) => Ok(Some(*i)),
        Value::Bool(b) => Ok(Some(i64::from(*b))),
        Value::Float(f) if f.is_finite() && f.abs() < 9.0e18 => Ok(Some(f.trunc() as i64)),
        Value::String(_) => match value.numeric_value() {
            Some(Value::Int(i)) => Ok(Some(i)),
            Some(Value::Float(f)) if f.is_finite() && f.abs() < 9.0e18 => {
                Ok(Some(f.trunc() as i64))
            }
            _ => Err(fail()),
        },
        _ => Err(fail()),
    }
}

pub(crate) fn req_array(
    function: &str,
    pos: usize,
    name: &str,
    value: &Value,
) -> Result<PhpArray, Thrown> {
    match value {
        Value::Array(a) => Ok(a.clone()),
        other => Err(type_error(function, pos, name, "array", other)),
    }
}

pub(crate) fn opt_array(
    function: &str,
    pos: usize,
    name: &str,
    value: &Value,
) -> Result<Option<PhpArray>, Thrown> {
    match value {
        Value::Null => Ok(None),
        Value::Array(a) => Ok(Some(a.clone())),
        other => Err(type_error(function, pos, name, "?array", other)),
    }
}

/// `WordPress\AiClient\Common\Exception\TokenLimitReachedException`.
#[derive(Clone, Debug)]
pub struct TokenLimitReachedException {
    pub message: Vec<u8>,
    pub max_tokens: Option<i64>,
}

impl TokenLimitReachedException {
    const CLASS: &'static str =
        "WordPress\\AiClient\\Common\\Exception\\TokenLimitReachedException";

    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let message = match args.first() {
            None => Vec::new(),
            Some(v) => weak_string(&format!("{}::__construct", Self::CLASS), 1, "message", v)?,
        };
        let max_tokens = match args.get(1) {
            None => None,
            Some(v) => weak_opt_int(&format!("{}::__construct", Self::CLASS), 2, "maxTokens", v)?,
        };
        if let Some(prev) = args.get(2)
            && !matches!(prev, Value::Null)
        {
            return Err(type_error(
                &format!("{}::__construct", Self::CLASS),
                3,
                "previous",
                "?Throwable",
                prev,
            ));
        }
        Ok(Self {
            message,
            max_tokens,
        })
    }

    pub fn get_max_tokens(&self) -> Value {
        self.max_tokens.map_or(Value::Null, Value::Int)
    }

    pub fn get_message(&self) -> Value {
        Value::String(self.message.clone())
    }
}
