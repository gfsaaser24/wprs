//! formatting.php deep mappers: map_deep and the helpers built on it
//! (stripslashes_deep, wp_unslash, urlencode_deep, rawurlencode_deep,
//! urldecode_deep) plus wp_slash, which recurses with array_map.
use crate::comment::{addslashes, stripslashes};
use crate::query_arg::{rawurlencode, urlencode};
use wprs_php::{PhpArray, Value};

/// formatting.php::map_deep. Arrays keep their keys and order; objects have
/// each property mapped in place; every other value goes through `callback`.
pub fn map_deep(value: Value, callback: &mut dyn FnMut(Value) -> Value) -> Value {
    match value {
        Value::Array(array) => Value::Array(map_array(array, callback)),
        Value::Object { class, properties } => Value::Object {
            class,
            properties: map_array(properties, callback),
        },
        other => callback(other),
    }
}

fn map_array(array: PhpArray, callback: &mut dyn FnMut(Value) -> Value) -> PhpArray {
    let mut out = PhpArray::new();
    for (key, item) in array.iter() {
        out.insert(key.clone(), map_deep(item.clone(), callback));
    }
    out
}

/// PHP's (string) cast of a scalar, as internal string functions coerce their
/// argument (null becomes '' with a deprecation notice).
pub fn scalar_string(value: &Value) -> Vec<u8> {
    match value {
        Value::Null | Value::Bool(false) => Vec::new(),
        Value::Bool(true) => b"1".to_vec(),
        Value::Int(n) => n.to_string().into_bytes(),
        Value::Float(f) => wprs_php::storage::php_float_string(*f).into_bytes(),
        Value::String(bytes) => bytes.clone(),
        Value::Array(_) => b"Array".to_vec(),
        Value::Object { .. } => Vec::new(),
    }
}

/// formatting.php::stripslashes_from_strings_only.
pub fn stripslashes_from_strings_only(value: Value) -> Value {
    match value {
        Value::String(bytes) => Value::String(stripslashes(&bytes)),
        other => other,
    }
}

/// formatting.php::stripslashes_deep.
pub fn stripslashes_deep(value: Value) -> Value {
    map_deep(value, &mut stripslashes_from_strings_only)
}

/// formatting.php::wp_unslash.
pub fn wp_unslash(value: Value) -> Value {
    stripslashes_deep(value)
}

/// formatting.php::wp_slash. array_map keeps keys; objects and other
/// non-strings pass through unchanged.
pub fn wp_slash(value: Value) -> Value {
    match value {
        Value::Array(array) => {
            let mut out = PhpArray::new();
            for (key, item) in array.iter() {
                out.insert(key.clone(), wp_slash(item.clone()));
            }
            Value::Array(out)
        }
        Value::String(bytes) => Value::String(addslashes(&bytes)),
        other => other,
    }
}

/// formatting.php::urlencode_deep.
pub fn urlencode_deep(value: Value) -> Value {
    map_deep(value, &mut |v| Value::String(urlencode(&scalar_string(&v))))
}

/// formatting.php::rawurlencode_deep.
pub fn rawurlencode_deep(value: Value) -> Value {
    map_deep(value, &mut |v| {
        Value::String(rawurlencode(&scalar_string(&v)))
    })
}

/// formatting.php::urldecode_deep.
pub fn urldecode_deep(value: Value) -> Value {
    map_deep(value, &mut |v| {
        Value::String(wprs_php::functions::urldecode(&scalar_string(&v)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use wprs_php::Key;

    #[test]
    fn slash_round_trip_keeps_keys_and_non_strings() {
        let mut array = PhpArray::new();
        array.insert(Key::String(b"k".to_vec()), Value::String(b"a'b\\".to_vec()));
        array.insert(Key::Int(3), Value::Int(7));
        let slashed = wp_slash(Value::Array(array.clone()));
        let Value::Array(ref out) = slashed else {
            panic!()
        };
        assert_eq!(
            out.get_bytes(b"k"),
            Some(&Value::String(b"a\\'b\\\\".to_vec()))
        );
        assert_eq!(wp_unslash(slashed), Value::Array(array));
        assert_eq!(
            urlencode_deep(Value::Float(1e20)),
            Value::String(b"1.0E%2B20".to_vec())
        );
    }
}
