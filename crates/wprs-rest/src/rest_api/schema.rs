//! JSON-schema validation and sanitization from pinned wp-includes/rest-api.php:
//! `rest_validate_value_from_schema`, `rest_sanitize_value_from_schema` and the
//! per-type validators, `rest_handle_multi_type_schema`,
//! `rest_find_any_matching_schema`, `rest_find_one_matching_schema`,
//! `rest_get_combining_operation_error`, `rest_format_combining_operation_error`
//! and `rest_validate_enum`.
//!
//! Messages are the English source strings. `_doing_it_wrong` notices for bad
//! schemas are not raised (they only fire an action). A `WP_Error` the PHP
//! functions embed in a sanitized array is represented as a `WP_Error` object
//! value with `code`, `message` and `data` properties.

use wprs_formatting::{
    escaping::EscapeContext,
    numbers::number_format_i18n,
    strings::{sanitize_hex_color, wp_sprintf_l},
    text::{sanitize_text_field, sanitize_textarea_field},
    url::{UrlContext, sanitize_url},
};
use wprs_model::rest_schema::{
    rest_are_values_equal, rest_find_matching_pattern_property_schema,
    rest_get_best_type_for_value, rest_is_array, rest_is_integer, rest_is_ip_address,
    rest_is_object, rest_parse_hex_color, rest_sanitize_array, rest_sanitize_object,
    rest_validate_array_contains_unique_items, rest_validate_boolean_value_from_schema,
    rest_validate_json_schema_pattern, rest_validate_null_value_from_schema,
};
use wprs_php::{Key, PhpArray, Value, functions_php::wp_is_uuid};

/// A `WP_Error`: its first code, message and data (`Null` when none).
#[derive(Clone, Debug, PartialEq)]
pub struct WpError {
    pub code: String,
    pub message: Vec<u8>,
    pub data: Value,
}

impl WpError {
    /// The error as a value, for embedding in sanitized arrays.
    pub fn to_value(&self) -> Value {
        let mut properties = PhpArray::new();
        properties.insert(key("code"), Value::String(self.code.clone().into_bytes()));
        properties.insert(key("message"), Value::String(self.message.clone()));
        properties.insert(key("data"), self.data.clone());
        Value::Object {
            class: "WP_Error".into(),
            properties,
        }
    }
}

type Check = Result<(), WpError>;

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn cat(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

fn param_data(param: &[u8]) -> Value {
    let mut data = PhpArray::new();
    data.insert(key("param"), Value::String(param.to_vec()));
    Value::Array(data)
}

fn get<'a>(args: &'a PhpArray, name: &str) -> Option<&'a Value> {
    args.get_bytes(name.as_bytes())
}

/// PHP `isset( $args[ $name ] )`.
fn isset(args: &PhpArray, name: &str) -> bool {
    get(args, name).is_some_and(|v| !matches!(v, Value::Null))
}

/// PHP `! empty( $args[ $name ] )`.
fn not_empty(args: &PhpArray, name: &str) -> bool {
    get(args, name).is_some_and(|v| match v {
        Value::String(s) => !(s.is_empty() || s == b"0"),
        other => other.to_bool(),
    })
}

fn num(value: &Value) -> f64 {
    value.to_float()
}

fn type_mismatch(param: &[u8], kind: &[u8]) -> WpError {
    WpError {
        code: "rest_invalid_type".into(),
        message: cat(&[param, b" is not of type ", kind, b"."]),
        data: param_data(param),
    }
}

fn formatted<C: EscapeContext>(ctx: &mut C, number: &Value) -> Vec<u8> {
    number_format_i18n(ctx, number, &Value::Int(0)).to_string_bytes()
}

fn php_str(value: &Value) -> Vec<u8> {
    value.to_string_bytes()
}

fn mb_strlen(value: &[u8]) -> f64 {
    String::from_utf8_lossy(value).chars().count() as f64
}

/// A schema node as an array; non-arrays are treated as empty.
fn schema_array(value: &Value) -> PhpArray {
    match value {
        Value::Array(a) => a.clone(),
        _ => PhpArray::new(),
    }
}

const ALLOWED_TYPES: [&[u8]; 7] = [
    b"array", b"object", b"string", b"number", b"integer", b"boolean", b"null",
];

fn type_list(args: &PhpArray) -> Option<Vec<Value>> {
    match get(args, "type") {
        Some(Value::Array(a)) => Some(a.iter().map(|(_, v)| v.clone()).collect()),
        _ => None,
    }
}

/// rest_handle_multi_type_schema( $value, $args, $param ): the empty string when
/// no type fits.
pub fn rest_handle_multi_type_schema(value: &Value, args: &PhpArray) -> Vec<u8> {
    let types = type_list(args).unwrap_or_default();
    let names: Vec<Vec<u8>> = types.iter().map(php_str).collect();
    let invalid: Vec<&Vec<u8>> = names
        .iter()
        .filter(|t| !ALLOWED_TYPES.contains(&t.as_slice()))
        .collect();
    let refs: Vec<&[u8]> = names.iter().map(Vec::as_slice).collect();
    let best = rest_get_best_type_for_value(value, &refs);
    if best.is_empty() {
        return invalid.first().map(|t| (*t).clone()).unwrap_or_default();
    }
    best.as_bytes().to_vec()
}

struct Failure {
    error: WpError,
    schema: PhpArray,
    index: Value,
}

fn index_value(index: &Key) -> Value {
    match index {
        Key::Int(n) => Value::Int(*n),
        Key::String(s) => Value::String(s.clone()),
    }
}

fn list_of<C: EscapeContext>(ctx: &mut C, items: &[Value]) -> Vec<u8> {
    let mut list = PhpArray::new();
    for (i, item) in items.iter().enumerate() {
        list.insert(Key::Int(i as i64), item.clone());
    }
    wp_sprintf_l(ctx, b"%l", &Value::Array(list))
}

fn format_combining_error(param: &[u8], failure: &Failure) -> WpError {
    let reason = failure.error.message.clone();
    let mut data = PhpArray::new();
    data.insert(key("position"), failure.index.clone());
    let message = match get(&failure.schema, "title").filter(|v| !matches!(v, Value::Null)) {
        Some(title) => cat(&[
            param,
            b" is not a valid ",
            &php_str(title),
            b". Reason: ",
            &reason,
        ]),
        None => cat(&[
            param,
            b" does not match the expected format. Reason: ",
            &reason,
        ]),
    };
    WpError {
        code: "rest_no_matching_schema".into(),
        message,
        data: Value::Array(data),
    }
}

fn combining_error<C: EscapeContext>(
    ctx: &mut C,
    value: &Value,
    param: &[u8],
    errors: &[Failure],
) -> WpError {
    if errors.len() == 1 {
        return format_combining_error(param, &errors[0]);
    }
    let filtered: Vec<&Failure> = errors
        .iter()
        .filter(|f| {
            f.error.code != "rest_invalid_type"
                || matches!(&f.error.data, Value::Array(d)
                    if d.get_bytes(b"param").is_some_and(|p| !matches!(p, Value::Null)
                        && php_str(p) != param))
        })
        .collect();
    if filtered.len() == 1 {
        return format_combining_error(param, filtered[0]);
    }
    if filtered.len() > 1
        && matches!(get(&filtered[0].schema, "type"), Some(Value::String(t)) if t == b"object")
    {
        let mut result: Option<&Failure> = None;
        let mut number = 0usize;
        for failure in &filtered {
            if let Some(Value::Array(properties)) = get(&failure.schema, "properties") {
                let n = match value {
                    Value::Array(v) => properties
                        .iter()
                        .filter(|(k, _)| v.get(k).is_some())
                        .count(),
                    _ => 0,
                };
                if n > number {
                    result = Some(failure);
                    number = n;
                }
            }
        }
        if let Some(result) = result {
            return format_combining_error(param, result);
        }
    }
    let titles: Vec<Value> = errors
        .iter()
        .filter_map(|f| {
            get(&f.schema, "title")
                .filter(|v| !matches!(v, Value::Null))
                .cloned()
        })
        .collect();
    if titles.len() == errors.len() {
        return WpError {
            code: "rest_no_matching_schema".into(),
            message: cat(&[param, b" is not a valid ", &list_of(ctx, &titles), b"."]),
            data: Value::Null,
        };
    }
    WpError {
        code: "rest_no_matching_schema".into(),
        message: cat(&[param, b" does not match any of the expected formats."]),
        data: Value::Null,
    }
}

/// rest_find_any_matching_schema( $value, $args, $param ).
pub fn rest_find_any_matching_schema<C: EscapeContext + UrlContext>(
    ctx: &mut C,
    value: &Value,
    args: &PhpArray,
    param: &[u8],
) -> Result<PhpArray, WpError> {
    let mut errors = Vec::new();
    let candidates = match get(args, "anyOf") {
        Some(Value::Array(a)) => a.clone(),
        _ => PhpArray::new(),
    };
    for (index, schema) in candidates.iter() {
        let mut schema = schema_array(schema);
        if !isset(&schema, "type")
            && let Some(t) = get(args, "type").filter(|v| !matches!(v, Value::Null))
        {
            schema.insert(key("type"), t.clone());
        }
        match rest_validate_value_from_schema(ctx, value, &schema, param) {
            Ok(()) => return Ok(schema),
            Err(error) => errors.push(Failure {
                error,
                schema,
                index: index_value(index),
            }),
        }
    }
    Err(combining_error(ctx, value, param, &errors))
}

/// rest_find_one_matching_schema( $value, $args, $param ) without
/// `$stop_after_first_match`.
pub fn rest_find_one_matching_schema<C: EscapeContext + UrlContext>(
    ctx: &mut C,
    value: &Value,
    args: &PhpArray,
    param: &[u8],
) -> Result<PhpArray, WpError> {
    rest_find_one_matching_schema_with(ctx, value, args, param, false)
}

/// rest_find_one_matching_schema( $value, $args, $param, $stop_after_first_match ).
pub fn rest_find_one_matching_schema_with<C: EscapeContext + UrlContext>(
    ctx: &mut C,
    value: &Value,
    args: &PhpArray,
    param: &[u8],
    stop_after_first_match: bool,
) -> Result<PhpArray, WpError> {
    let mut matching: Vec<(PhpArray, Value)> = Vec::new();
    let mut errors = Vec::new();
    let candidates = match get(args, "oneOf") {
        Some(Value::Array(a)) => a.clone(),
        _ => PhpArray::new(),
    };
    for (index, schema) in candidates.iter() {
        let mut schema = schema_array(schema);
        if !isset(&schema, "type")
            && let Some(t) = get(args, "type").filter(|v| !matches!(v, Value::Null))
        {
            schema.insert(key("type"), t.clone());
        }
        match rest_validate_value_from_schema(ctx, value, &schema, param) {
            Ok(()) if stop_after_first_match => return Ok(schema),
            Ok(()) => matching.push((schema, index_value(index))),
            Err(error) => errors.push(Failure {
                error,
                schema,
                index: index_value(index),
            }),
        }
    }
    if matching.is_empty() {
        return Err(combining_error(ctx, value, param, &errors));
    }
    if matching.len() > 1 {
        let mut positions = PhpArray::new();
        let mut titles = Vec::new();
        for (n, (schema, index)) in matching.iter().enumerate() {
            positions.insert(Key::Int(n as i64), index.clone());
            if let Some(title) = get(schema, "title").filter(|v| !matches!(v, Value::Null)) {
                titles.push(title.clone());
            }
        }
        let mut data = PhpArray::new();
        data.insert(key("positions"), Value::Array(positions));
        let message = if titles.len() == matching.len() {
            cat(&[
                param,
                b" matches ",
                &list_of(ctx, &titles),
                b", but should match only one.",
            ])
        } else {
            cat(&[param, b" matches more than one of the expected formats."])
        };
        return Err(WpError {
            code: "rest_one_of_multiple_matches".into(),
            message,
            data: Value::Array(data),
        });
    }
    Ok(matching.remove(0).0)
}

/// rest_validate_enum( $value, $args, $param ).
pub fn rest_validate_enum<C: EscapeContext + UrlContext>(
    ctx: &mut C,
    value: &Value,
    args: &PhpArray,
    param: &[u8],
) -> Check {
    let sanitized = rest_sanitize_value_from_schema(ctx, value, args, param);
    if let Value::Object { class, properties } = &sanitized
        && class == "WP_Error"
    {
        return Err(WpError {
            code: properties
                .get_bytes(b"code")
                .map(php_str)
                .map(|c| String::from_utf8_lossy(&c).into_owned())
                .unwrap_or_default(),
            message: properties
                .get_bytes(b"message")
                .map(php_str)
                .unwrap_or_default(),
            data: properties
                .get_bytes(b"data")
                .cloned()
                .unwrap_or(Value::Null),
        });
    }
    let enum_values: Vec<Value> = match get(args, "enum") {
        Some(Value::Array(a)) => a.iter().map(|(_, v)| v.clone()).collect(),
        _ => Vec::new(),
    };
    if enum_values
        .iter()
        .any(|e| rest_are_values_equal(&sanitized, e))
    {
        return Ok(());
    }
    let encoded: Vec<Value> = enum_values
        .iter()
        .map(|e| match e {
            Value::Int(_) | Value::Float(_) | Value::String(_) | Value::Bool(_) => e.clone(),
            other => Value::String(
                wprs_php::functions_php::wp_json_encode(other, 0, 512).unwrap_or_default(),
            ),
        })
        .collect();
    let message = if encoded.len() == 1 {
        cat(&[param, b" is not ", &php_str(&encoded[0]), b"."])
    } else {
        cat(&[param, b" is not one of ", &list_of(ctx, &encoded), b"."])
    };
    Err(WpError {
        code: "rest_not_in_enum".into(),
        message,
        data: Value::Null,
    })
}

/// rest_validate_number_value_from_schema( $value, $args, $param ).
pub fn rest_validate_number_value_from_schema(
    value: &Value,
    args: &PhpArray,
    param: &[u8],
) -> Check {
    if value.numeric_value().is_none() {
        let kind = get(args, "type").map(php_str).unwrap_or_default();
        return Err(type_mismatch(param, &kind));
    }
    let v = num(value);
    let arg = |name: &str| get(args, name).filter(|a| !matches!(a, Value::Null));
    if let Some(multiple) = arg("multipleOf") {
        let remainder = v % num(multiple);
        if remainder != 0.0 || remainder.is_nan() {
            return Err(WpError {
                code: "rest_invalid_multiple".into(),
                message: cat(&[param, b" must be a multiple of ", &php_str(multiple), b"."]),
                data: Value::Null,
            });
        }
    }
    let (min, max) = (arg("minimum"), arg("maximum"));
    let (ex_min, ex_max) = (
        not_empty(args, "exclusiveMinimum"),
        not_empty(args, "exclusiveMaximum"),
    );
    let int = |a: &Value| a.to_int().to_string().into_bytes();
    let bounds = |code: &'static str, parts: &[&[u8]]| WpError {
        code: code.into(),
        message: cat(parts),
        data: Value::Null,
    };
    if let (Some(min), None) = (min, max) {
        if ex_min && v <= num(min) {
            return Err(bounds(
                "rest_out_of_bounds",
                &[param, b" must be greater than ", &int(min)],
            ));
        }
        if !ex_min && v < num(min) {
            return Err(bounds(
                "rest_out_of_bounds",
                &[param, b" must be greater than or equal to ", &int(min)],
            ));
        }
    }
    if let (Some(max), None) = (max, min) {
        if ex_max && v >= num(max) {
            return Err(bounds(
                "rest_out_of_bounds",
                &[param, b" must be less than ", &int(max)],
            ));
        }
        if !ex_max && v > num(max) {
            return Err(bounds(
                "rest_out_of_bounds",
                &[param, b" must be less than or equal to ", &int(max)],
            ));
        }
    }
    if let (Some(min), Some(max)) = (min, max) {
        let (lo, hi) = (num(min), num(max));
        let fail = match (ex_min, ex_max) {
            (true, true) => v >= hi || v <= lo,
            (true, false) => v > hi || v <= lo,
            (false, true) => v >= hi || v < lo,
            (false, false) => v > hi || v < lo,
        };
        if fail {
            let low: &[u8] = if ex_min {
                b"(exclusive)"
            } else {
                b"(inclusive)"
            };
            let high: &[u8] = if ex_max {
                b"(exclusive)"
            } else {
                b"(inclusive)"
            };
            return Err(bounds(
                "rest_out_of_bounds",
                &[
                    param,
                    b" must be between ",
                    &int(min),
                    b" ",
                    low,
                    b" and ",
                    &int(max),
                    b" ",
                    high,
                ],
            ));
        }
    }
    Ok(())
}

/// rest_validate_integer_value_from_schema( $value, $args, $param ).
pub fn rest_validate_integer_value_from_schema(
    value: &Value,
    args: &PhpArray,
    param: &[u8],
) -> Check {
    rest_validate_number_value_from_schema(value, args, param)?;
    if !rest_is_integer(value) {
        return Err(type_mismatch(param, b"integer"));
    }
    Ok(())
}

/// rest_validate_string_value_from_schema( $value, $args, $param ).
pub fn rest_validate_string_value_from_schema<C: EscapeContext>(
    ctx: &mut C,
    value: &Value,
    args: &PhpArray,
    param: &[u8],
) -> Check {
    let Value::String(text) = value else {
        return Err(type_mismatch(param, b"string"));
    };
    let length = mb_strlen(text);
    if let Some(min) = get(args, "minLength").filter(|v| !matches!(v, Value::Null))
        && length < num(min)
    {
        let tail: &[u8] = if num(min) == 1.0 {
            b" must be at least %s character long."
        } else {
            b" must be at least %s characters long."
        };
        let message = cat(&[param, &tail_with(tail, &formatted(ctx, min))]);
        return Err(WpError {
            code: "rest_too_short".into(),
            message,
            data: Value::Null,
        });
    }
    if let Some(max) = get(args, "maxLength").filter(|v| !matches!(v, Value::Null))
        && length > num(max)
    {
        let tail: &[u8] = if num(max) == 1.0 {
            b" must be at most %s character long."
        } else {
            b" must be at most %s characters long."
        };
        let message = cat(&[param, &tail_with(tail, &formatted(ctx, max))]);
        return Err(WpError {
            code: "rest_too_long".into(),
            message,
            data: Value::Null,
        });
    }
    if let Some(pattern) = get(args, "pattern").filter(|v| !matches!(v, Value::Null))
        && !rest_validate_json_schema_pattern(&php_str(pattern), text)
    {
        return Err(WpError {
            code: "rest_invalid_pattern".into(),
            message: cat(&[param, b" does not match pattern ", &php_str(pattern), b"."]),
            data: Value::Null,
        });
    }
    Ok(())
}

/// `sprintf( $tail, $number )` for a tail with one `%s`.
fn tail_with(tail: &[u8], number: &[u8]) -> Vec<u8> {
    let at = tail.windows(2).position(|w| w == b"%s").expect("%s");
    cat(&[&tail[..at], number, &tail[at + 2..]])
}

/// rest_validate_array_value_from_schema( $value, $args, $param ).
pub fn rest_validate_array_value_from_schema<C: EscapeContext + UrlContext>(
    ctx: &mut C,
    value: &Value,
    args: &PhpArray,
    param: &[u8],
) -> Check {
    if !rest_is_array(value) {
        return Err(type_mismatch(param, b"array"));
    }
    let value = rest_sanitize_array(value);
    if isset(args, "items") {
        let items = schema_array(get(args, "items").unwrap_or(&Value::Null));
        for (index, v) in value.iter() {
            let name = cat(&[param, b"[", &php_str(&index_value(index)), b"]"]);
            rest_validate_value_from_schema(ctx, v, &items, &name)?;
        }
    }
    let count = value.iter().count() as f64;
    if let Some(min) = get(args, "minItems").filter(|v| !matches!(v, Value::Null))
        && count < num(min)
    {
        let tail: &[u8] = if num(min) == 1.0 {
            b"%s item."
        } else {
            b"%s items."
        };
        return Err(WpError {
            code: "rest_too_few_items".into(),
            message: cat(&[
                param,
                b" must contain at least ",
                &tail_with(tail, &formatted(ctx, min)),
            ]),
            data: Value::Null,
        });
    }
    if let Some(max) = get(args, "maxItems").filter(|v| !matches!(v, Value::Null))
        && count > num(max)
    {
        let tail: &[u8] = if num(max) == 1.0 {
            b"%s item."
        } else {
            b"%s items."
        };
        return Err(WpError {
            code: "rest_too_many_items".into(),
            message: cat(&[
                param,
                b" must contain at most ",
                &tail_with(tail, &formatted(ctx, max)),
            ]),
            data: Value::Null,
        });
    }
    if not_empty(args, "uniqueItems") && !rest_validate_array_contains_unique_items(&value) {
        return Err(WpError {
            code: "rest_duplicate_items".into(),
            message: cat(&[param, b" has duplicate items."]),
            data: Value::Null,
        });
    }
    Ok(())
}

/// rest_validate_object_value_from_schema( $value, $args, $param ).
pub fn rest_validate_object_value_from_schema<C: EscapeContext + UrlContext>(
    ctx: &mut C,
    value: &Value,
    args: &PhpArray,
    param: &[u8],
) -> Check {
    if !rest_is_object(value) {
        return Err(type_mismatch(param, b"object"));
    }
    let value = rest_sanitize_object(value);
    let required_error = |name: &[u8]| WpError {
        code: "rest_property_required".into(),
        message: cat(&[name, b" is a required property of ", param, b"."]),
        data: Value::Null,
    };
    let properties = match get(args, "properties") {
        Some(Value::Array(p)) => Some(p.clone()),
        _ => None,
    };
    if let Some(Value::Array(required)) = get(args, "required") {
        for (_, name) in required.iter() {
            let name_key = match name {
                Value::Int(n) => Key::Int(*n),
                other => Key::from_bytes(php_str(other)),
            };
            if value.get(&name_key).is_none() {
                return Err(required_error(&php_str(name)));
            }
        }
    } else if let Some(properties) = &properties {
        for (name, property) in properties.iter() {
            if let Value::Array(p) = property
                && matches!(get(p, "required"), Some(Value::Bool(true)))
                && value.get(name).is_none()
            {
                return Err(required_error(&php_str(&index_value(name))));
            }
        }
    }
    for (property, v) in value.iter() {
        let name = cat(&[param, b"[", &php_str(&index_value(property)), b"]"]);
        if let Some(schema) = properties.as_ref().and_then(|p| p.get(property))
            && !matches!(schema, Value::Null)
        {
            rest_validate_value_from_schema(ctx, v, &schema_array(schema), &name)?;
            continue;
        }
        let property_bytes = php_str(&index_value(property));
        if let Some(Value::Array(schema)) =
            rest_find_matching_pattern_property_schema(&property_bytes, args)
        {
            rest_validate_value_from_schema(ctx, v, &schema, &name)?;
            continue;
        }
        if let Some(extra) = get(args, "additionalProperties").filter(|v| !matches!(v, Value::Null))
        {
            if matches!(extra, Value::Bool(false)) {
                return Err(WpError {
                    code: "rest_additional_properties_forbidden".into(),
                    message: cat(&[&property_bytes, b" is not a valid property of Object."]),
                    data: Value::Null,
                });
            }
            if let Value::Array(schema) = extra {
                rest_validate_value_from_schema(ctx, v, schema, &name)?;
            }
        }
    }
    let count = value.iter().count() as f64;
    if let Some(min) = get(args, "minProperties").filter(|v| !matches!(v, Value::Null))
        && count < num(min)
    {
        let tail: &[u8] = if num(min) == 1.0 {
            b"%s property."
        } else {
            b"%s properties."
        };
        return Err(WpError {
            code: "rest_too_few_properties".into(),
            message: cat(&[
                param,
                b" must contain at least ",
                &tail_with(tail, &formatted(ctx, min)),
            ]),
            data: Value::Null,
        });
    }
    if let Some(max) = get(args, "maxProperties").filter(|v| !matches!(v, Value::Null))
        && count > num(max)
    {
        let tail: &[u8] = if num(max) == 1.0 {
            b"%s property."
        } else {
            b"%s properties."
        };
        return Err(WpError {
            code: "rest_too_many_properties".into(),
            message: cat(&[
                param,
                b" must contain at most ",
                &tail_with(tail, &formatted(ctx, max)),
            ]),
            data: Value::Null,
        });
    }
    Ok(())
}

fn allowed(kind: &Value) -> bool {
    matches!(kind, Value::String(t) if ALLOWED_TYPES.contains(&t.as_slice()))
}

/// rest_validate_value_from_schema( $value, $args, $param ).
pub fn rest_validate_value_from_schema<C: EscapeContext + UrlContext>(
    ctx: &mut C,
    value: &Value,
    args: &PhpArray,
    param: &[u8],
) -> Check {
    let mut args = args.clone();
    for keyword in ["anyOf", "oneOf"] {
        if isset(&args, keyword) {
            let matching = if keyword == "anyOf" {
                rest_find_any_matching_schema(ctx, value, &args, param)?
            } else {
                rest_find_one_matching_schema(ctx, value, &args, param)?
            };
            if !isset(&args, "type")
                && let Some(t) = get(&matching, "type").filter(|v| !matches!(v, Value::Null))
            {
                args.insert(key("type"), t.clone());
            }
        }
    }
    if type_list(&args).is_some() {
        let best = rest_handle_multi_type_schema(value, &args);
        if best.is_empty() {
            let names: Vec<Vec<u8>> = type_list(&args)
                .unwrap_or_default()
                .iter()
                .map(php_str)
                .collect();
            return Err(WpError {
                code: "rest_invalid_type".into(),
                message: cat(&[param, b" is not of type ", &names.join(&b','), b"."]),
                data: param_data(param),
            });
        }
        args.insert(key("type"), Value::String(best));
    }
    let kind = get(&args, "type").cloned().unwrap_or(Value::Null);
    let kind_bytes = match &kind {
        Value::String(t) => t.clone(),
        _ => Vec::new(),
    };
    match &kind_bytes[..] {
        b"null" => rest_validate_null_value_from_schema(value, param).map_err(|e| WpError {
            code: e.code.into(),
            message: e.message,
            data: param_data(&e.param),
        })?,
        b"boolean" => {
            rest_validate_boolean_value_from_schema(value, param).map_err(|e| WpError {
                code: e.code.into(),
                message: e.message,
                data: param_data(&e.param),
            })?
        }
        b"object" => rest_validate_object_value_from_schema(ctx, value, &args, param)?,
        b"array" => rest_validate_array_value_from_schema(ctx, value, &args, param)?,
        b"number" => rest_validate_number_value_from_schema(value, &args, param)?,
        b"string" => rest_validate_string_value_from_schema(ctx, value, &args, param)?,
        b"integer" => rest_validate_integer_value_from_schema(value, &args, param)?,
        _ => {}
    }
    if not_empty(&args, "enum") {
        rest_validate_enum(ctx, value, &args, param)?;
    }
    if isset(&args, "format")
        && (!isset(&args, "type") || kind_bytes == b"string" || !allowed(&kind))
    {
        let text = value.to_string_bytes();
        let format = get(&args, "format").map(php_str).unwrap_or_default();
        let fail = |code: &'static str, message: Vec<u8>| WpError {
            code: code.into(),
            message,
            data: Value::Null,
        };
        match &format[..] {
            b"hex-color" if rest_parse_hex_color(&text).is_none() => {
                return Err(fail(
                    "rest_invalid_hex_color",
                    b"Invalid hex color.".to_vec(),
                ));
            }
            b"date-time" => match wprs_query::date_query::rest_parse_date(&text) {
                Some(Some(_)) => {}
                Some(None) => return Err(fail("rest_invalid_date", b"Invalid date.".to_vec())),
                None => {
                    return Err(fail(
                        "wprs_unsupported",
                        b"date-time with a trailing newline".to_vec(),
                    ));
                }
            },
            b"email"
                if matches!(
                    wprs_formatting::email::is_email(ctx, &text),
                    Value::Bool(false)
                ) =>
            {
                return Err(fail(
                    "rest_invalid_email",
                    b"Invalid email address.".to_vec(),
                ));
            }
            b"ip" if rest_is_ip_address(&text).is_none() => {
                return Err(fail(
                    "rest_invalid_ip",
                    cat(&[param, b" is not a valid IP address."]),
                ));
            }
            b"uuid" if !wp_is_uuid(&text, None) => {
                return Err(fail(
                    "rest_invalid_uuid",
                    cat(&[param, b" is not a valid UUID."]),
                ));
            }
            _ => {}
        }
    }
    Ok(())
}

fn sanitize_boolean(value: &Value) -> bool {
    if let Value::String(s) = value {
        let lower = s.to_ascii_lowercase();
        if lower == b"false" || lower == b"0" {
            return false;
        }
    }
    value.to_bool()
}

fn text_field<C: EscapeContext>(ctx: &mut C, value: &Value) -> Value {
    sanitize_text_field(ctx, value.clone()).unwrap_or(Value::Null)
}

/// rest_sanitize_value_from_schema( $value, $args, $param ).
pub fn rest_sanitize_value_from_schema<C: EscapeContext + UrlContext>(
    ctx: &mut C,
    value: &Value,
    args: &PhpArray,
    param: &[u8],
) -> Value {
    let mut args = args.clone();
    let mut value = value.clone();
    for keyword in ["anyOf", "oneOf"] {
        if isset(&args, keyword) {
            let matching = if keyword == "anyOf" {
                rest_find_any_matching_schema(ctx, &value, &args, param)
            } else {
                rest_find_one_matching_schema(ctx, &value, &args, param)
            };
            let matching = match matching {
                Ok(m) => m,
                Err(error) => return error.to_value(),
            };
            if !isset(&args, "type") {
                args.insert(
                    key("type"),
                    get(&matching, "type").cloned().unwrap_or(Value::Null),
                );
            }
            value = rest_sanitize_value_from_schema(ctx, &value, &matching, param);
        }
    }
    if type_list(&args).is_some() {
        let best = rest_handle_multi_type_schema(&value, &args);
        if best.is_empty() {
            return Value::Null;
        }
        args.insert(key("type"), Value::String(best));
    }
    let kind = get(&args, "type").cloned().unwrap_or(Value::Null);
    let kind_bytes = match &kind {
        Value::String(t) => t.clone(),
        _ => Vec::new(),
    };
    let child =
        |param: &[u8], index: &Key| cat(&[param, b"[", &php_str(&index_value(index)), b"]"]);
    match &kind_bytes[..] {
        b"array" => {
            let mut array = rest_sanitize_array(&value);
            if not_empty(&args, "items") {
                let items = schema_array(get(&args, "items").unwrap_or(&Value::Null));
                let keys: Vec<Key> = array.iter().map(|(k, _)| k.clone()).collect();
                for index in keys {
                    let v = array.get(&index).cloned().unwrap_or(Value::Null);
                    let sanitized =
                        rest_sanitize_value_from_schema(ctx, &v, &items, &child(param, &index));
                    array.insert(index, sanitized);
                }
            }
            if not_empty(&args, "uniqueItems") && !rest_validate_array_contains_unique_items(&array)
            {
                return WpError {
                    code: "rest_duplicate_items".into(),
                    message: cat(&[param, b" has duplicate items."]),
                    data: Value::Null,
                }
                .to_value();
            }
            return Value::Array(array);
        }
        b"object" => {
            let mut object = rest_sanitize_object(&value);
            let properties = match get(&args, "properties") {
                Some(Value::Array(p)) => Some(p.clone()),
                _ => None,
            };
            let keys: Vec<Key> = object.iter().map(|(k, _)| k.clone()).collect();
            for property in keys {
                let v = object.get(&property).cloned().unwrap_or(Value::Null);
                if let Some(schema) = properties.as_ref().and_then(|p| p.get(&property))
                    && !matches!(schema, Value::Null)
                {
                    let sanitized = rest_sanitize_value_from_schema(
                        ctx,
                        &v,
                        &schema_array(schema),
                        &child(param, &property),
                    );
                    object.insert(property, sanitized);
                    continue;
                }
                let property_bytes = php_str(&index_value(&property));
                if let Some(Value::Array(schema)) =
                    rest_find_matching_pattern_property_schema(&property_bytes, &args)
                {
                    let sanitized =
                        rest_sanitize_value_from_schema(ctx, &v, &schema, &child(param, &property));
                    object.insert(property, sanitized);
                    continue;
                }
                if let Some(extra) =
                    get(&args, "additionalProperties").filter(|v| !matches!(v, Value::Null))
                {
                    if matches!(extra, Value::Bool(false)) {
                        object.remove(&property);
                    } else if let Value::Array(schema) = extra {
                        let sanitized = rest_sanitize_value_from_schema(
                            ctx,
                            &v,
                            schema,
                            &child(param, &property),
                        );
                        object.insert(property, sanitized);
                    }
                }
            }
            return Value::Array(object);
        }
        b"null" => return Value::Null,
        b"integer" => return Value::Int(value.to_int()),
        b"number" => return Value::Float(value.to_float()),
        b"boolean" => return Value::Bool(sanitize_boolean(&value)),
        _ => {}
    }
    if isset(&args, "format")
        && (!isset(&args, "type") || kind_bytes == b"string" || !allowed(&kind))
    {
        match &get(&args, "format").map(php_str).unwrap_or_default()[..] {
            b"hex-color" => {
                return Value::String(
                    sanitize_hex_color(&value.to_string_bytes()).unwrap_or_default(),
                );
            }
            b"date-time" | b"email" | b"ip" | b"uuid" | b"text-field" => {
                return text_field(ctx, &value);
            }
            b"uri" => return sanitize_url(ctx, value, Value::Null).unwrap_or(Value::Null),
            b"textarea-field" => {
                return sanitize_textarea_field(ctx, value).unwrap_or(Value::Null);
            }
            _ => {}
        }
    }
    if kind_bytes == b"string" {
        return Value::String(value.to_string_bytes());
    }
    value
}

/// rest_filter_response_by_context( $response_data, $schema, $context ) for array data.
pub fn rest_filter_response_by_context<C: EscapeContext + UrlContext>(
    ctx: &mut C,
    response_data: &Value,
    schema: &PhpArray,
    context: &[u8],
) -> Value {
    let mut schema = schema.clone();
    let mut data = response_data.clone();
    if isset(&schema, "anyOf")
        && let Ok(matching) = rest_find_any_matching_schema(ctx, &data, &schema, b"")
    {
        if !isset(&schema, "type") {
            schema.insert(
                key("type"),
                get(&matching, "type").cloned().unwrap_or(Value::Null),
            );
        }
        data = rest_filter_response_by_context(ctx, &data, &matching, context);
    }
    if isset(&schema, "oneOf")
        && let Ok(matching) = rest_find_one_matching_schema_with(ctx, &data, &schema, b"", true)
    {
        if !isset(&schema, "type") {
            schema.insert(
                key("type"),
                get(&matching, "type").cloned().unwrap_or(Value::Null),
            );
        }
        data = rest_filter_response_by_context(ctx, &data, &matching, context);
    }
    let Value::Array(entries) = data.clone() else {
        return data;
    };
    let kind = if isset(&schema, "type") {
        get(&schema, "type").cloned().unwrap_or(Value::Null)
    } else if isset(&schema, "properties") {
        bytes_value("object")
    } else {
        return data;
    };
    let has = |name: &str| match &kind {
        Value::String(t) => t == name.as_bytes(),
        Value::Array(a) => a
            .iter()
            .any(|(_, v)| matches!(v, Value::String(t) if t == name.as_bytes())),
        _ => false,
    };
    let (mut is_array, mut is_object) = (has("array"), has("object"));
    if is_array && is_object {
        if rest_is_array(&data) {
            is_object = false;
        } else {
            is_array = false;
        }
    }
    let additional = if is_object {
        match get(&schema, "additionalProperties") {
            Some(Value::Array(a)) => Some(a.clone()),
            _ => None,
        }
    } else {
        None
    };
    let mut out = entries.clone();
    for (k, value) in entries.iter() {
        let mut check = PhpArray::new();
        if is_array {
            if let Some(Value::Array(items)) = get(&schema, "items") {
                check = items.clone();
            }
        } else if is_object {
            let property = match get(&schema, "properties") {
                Some(Value::Array(p)) => p.get(k).filter(|v| !matches!(v, Value::Null)).cloned(),
                _ => None,
            };
            if let Some(Value::Array(p)) = property {
                check = p;
            } else if let Some(Value::Array(pattern)) =
                rest_find_matching_pattern_property_schema(&php_str(&index_value(k)), &schema)
            {
                check = pattern;
            } else if let Some(extra) = &additional {
                check = extra.clone();
            }
        }
        let Some(allowed) = get(&check, "context").filter(|v| !matches!(v, Value::Null)) else {
            continue;
        };
        let in_context = match allowed {
            Value::Array(a) => a
                .iter()
                .any(|(_, v)| matches!(v, Value::String(c) if c == context)),
            _ => false,
        };
        if !in_context {
            if is_array {
                out = PhpArray::new();
                break;
            }
            out.remove(k);
        } else if let Value::Array(_) = value {
            let filtered = rest_filter_response_by_context(ctx, value, &check, context);
            out.insert(k.clone(), filtered);
        }
    }
    Value::Array(out)
}

fn bytes_value(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}
