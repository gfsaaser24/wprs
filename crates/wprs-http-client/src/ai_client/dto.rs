//! `WordPress\AiClient\Common\AbstractDataTransferObject`.
use super::{AI_INVALID_ARG, invalid_arg, key};
use crate::requests::Thrown;
use wprs_php::{PhpArray, Value};

/// `AbstractDataTransferObject::validateFromArrayData( array $data, array $requiredKeys )`.
pub fn validate_from_array_data(
    class: &str,
    data: &PhpArray,
    required_keys: &[&str],
) -> Result<(), Thrown> {
    let mut missing: Vec<&str> = Vec::new();
    for &req in required_keys {
        if data.get(&key(req.as_bytes())).is_none() {
            missing.push(req);
        }
    }
    if !missing.is_empty() {
        return Err(invalid_arg(format!(
            "{class}::fromArray() missing required keys: {}",
            missing.join(", ")
        )));
    }
    Ok(())
}

/// `AbstractDataTransferObject::isArrayShape( array $array )`:
/// returns `false` only on `WordPress\AiClient\Common\Exception\InvalidArgumentException`.
pub fn is_array_shape<T>(result: Result<T, Thrown>) -> Result<bool, Thrown> {
    match result {
        Ok(_) => Ok(true),
        Err(e) if e.class == AI_INVALID_ARG => Ok(false),
        Err(e) => Err(e),
    }
}

/// `AbstractDataTransferObject::convertEmptyArraysToObjects( $data, array $schema )`.
pub fn convert_empty_arrays_to_objects(data: Value, schema: &PhpArray) -> Value {
    let Value::Array(mut arr) = data else {
        return data;
    };
    if arr.is_empty()
        && matches!(
            schema.get(&key(b"type")),
            Some(Value::String(t)) if t == b"object"
        )
    {
        return Value::Object {
            class: "stdClass".to_owned(),
            properties: PhpArray::new(),
        };
    }
    if let Some(Value::Array(props)) = schema.get(&key(b"properties")) {
        let keys_vals: Vec<_> = arr.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        for (k, v) in keys_vals {
            if let Some(Value::Array(prop_schema)) = props.get(&k) {
                arr.insert(k, convert_empty_arrays_to_objects(v, prop_schema));
            }
        }
    }
    if let Some(Value::Array(item_schema)) = schema.get(&key(b"items")) {
        let keys_vals: Vec<_> = arr.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        for (k, v) in keys_vals {
            arr.insert(k, convert_empty_arrays_to_objects(v, item_schema));
        }
    }
    for kw in [b"oneOf".as_slice(), b"anyOf".as_slice()] {
        if let Some(Value::Array(variants)) = schema.get(&key(kw)) {
            for (_, possible) in variants.iter() {
                if let Value::Array(possible_schema) = possible {
                    return convert_empty_arrays_to_objects(Value::Array(arr), possible_schema);
                }
            }
        }
    }
    Value::Array(arr)
}
