//! Helpers shared by the core notification emails.

pub use wprs_formatting::decode::{Quotes, wp_specialchars_decode};
use wprs_php::{Key, PhpArray, Value};

/// PHP rawurlencode.
pub fn rawurlencode(value: &[u8]) -> String {
    let mut out = String::new();
    for &byte in value {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// PHP `sprintf( $format, $arg )` for notification email subjects (`%s`, `%1$s`, `%%`).
pub fn sprintf_one(format: &[u8], arg: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(format.len() + arg.len());
    let mut i = 0;
    while i < format.len() {
        if format[i] == b'%' {
            if format[i..].starts_with(b"%%") {
                out.push(b'%');
                i += 2;
                continue;
            }
            if format[i..].starts_with(b"%s") {
                out.extend_from_slice(arg);
                i += 2;
                continue;
            }
            if format[i..].starts_with(b"%1$s") {
                out.extend_from_slice(arg);
                i += 4;
                continue;
            }
        }
        out.push(format[i]);
        i += 1;
    }
    out
}

/// Build the `{to, subject, message, headers}` array passed to core email filters.
pub fn email_array(to: Vec<u8>, subject: Vec<u8>, message: Vec<u8>, headers: Vec<u8>) -> PhpArray {
    let mut array = PhpArray::new();
    array.insert(Key::from_bytes(b"to".to_vec()), Value::String(to));
    array.insert(Key::from_bytes(b"subject".to_vec()), Value::String(subject));
    array.insert(Key::from_bytes(b"message".to_vec()), Value::String(message));
    array.insert(Key::from_bytes(b"headers".to_vec()), Value::String(headers));
    array
}

/// Extract a field from a filtered notification email array, falling back to `default`.
pub fn email_field_value(filtered: &Value, name: &str, default: Value) -> Value {
    match filtered {
        Value::Array(array) => array
            .get(&Key::from_bytes(name.as_bytes().to_vec()))
            .cloned()
            .unwrap_or(default),
        _ => default,
    }
}

/// Convert a PHP scalar value returned from a notification filter to bytes.
pub fn value_to_bytes(value: Value) -> Vec<u8> {
    match value {
        Value::String(bytes) => bytes,
        Value::Int(n) => n.to_string().into_bytes(),
        Value::Float(n) => n.to_string().into_bytes(),
        Value::Bool(true) => b"1".to_vec(),
        Value::Bool(false) | Value::Null => Vec::new(),
        _ => Vec::new(),
    }
}

/// Extract a byte string field from a filtered notification email array.
pub fn email_field_bytes(filtered: &Value, name: &str, default: Vec<u8>) -> Vec<u8> {
    value_to_bytes(email_field_value(filtered, name, Value::String(default)))
}

/// Minimal `WP_User` value passed to notification filters.
pub fn wp_user_object(user_id: u64, user_login: &[u8], user_email: &[u8]) -> Value {
    let mut data = PhpArray::new();
    data.insert(
        Key::from_bytes(b"ID".to_vec()),
        Value::String(user_id.to_string().into_bytes()),
    );
    data.insert(
        Key::from_bytes(b"user_login".to_vec()),
        Value::String(user_login.to_vec()),
    );
    data.insert(
        Key::from_bytes(b"user_email".to_vec()),
        Value::String(user_email.to_vec()),
    );
    let mut properties = PhpArray::new();
    properties.insert(Key::from_bytes(b"ID".to_vec()), Value::Int(user_id as i64));
    properties.insert(Key::from_bytes(b"data".to_vec()), Value::Array(data));
    properties.insert(
        Key::from_bytes(b"user_login".to_vec()),
        Value::String(user_login.to_vec()),
    );
    properties.insert(
        Key::from_bytes(b"user_email".to_vec()),
        Value::String(user_email.to_vec()),
    );
    Value::Object {
        class: "WP_User".into(),
        properties,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprintf_one_formats_site_subject_templates() {
        assert_eq!(
            sprintf_one(b"[%s] Password Changed", b"Test Site"),
            b"[Test Site] Password Changed"
        );
        assert_eq!(
            sprintf_one(b"[%1$s] 100%% Custom", b"Site"),
            b"[Site] 100% Custom"
        );
        assert_eq!(sprintf_one(b"Static Subject", b"Site"), b"Static Subject");
    }
}
