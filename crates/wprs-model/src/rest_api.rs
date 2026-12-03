//! JSON-schema helpers from pinned wp-includes/rest-api.php, ported over
//! `wprs_php::Value` so they can run without a request: `rest_is_array`,
//! `rest_is_object`, `rest_is_ip_address`, `rest_parse_hex_color`,
//! `rest_are_values_equal`, `rest_stabilize_value`, `rest_get_best_type_for_value`,
//! `rest_sanitize_array`, `rest_sanitize_object`,
//! `rest_validate_array_contains_unique_items`, `rest_get_allowed_schema_keywords`,
//! `rest_default_additional_properties_to_false`, `rest_validate_json_schema_pattern`,
//! `rest_find_matching_pattern_property_schema`, `rest_get_url_prefix`,
//! `rest_validate_null_value_from_schema`, `rest_validate_boolean_value_from_schema`.
//!
//! Messages are the English source strings (translations are deferred).

use std::cmp::Ordering;
use wprs_hooks::{HookContext, apply_filters};
use wprs_php::{
    Key, PhpArray, Value,
    functions_php::{wp_is_numeric_array, wp_parse_list},
    pcre,
    storage::php_serialize,
};

fn bytes(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn put(arr: &mut PhpArray, key: &str, value: Value) {
    arr.insert(Key::from_bytes(key.as_bytes().to_vec()), value);
}

/// A `WP_Error` the schema validators return: code, message and `param` data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestSchemaError {
    pub code: &'static str,
    pub message: Vec<u8>,
    pub param: Vec<u8>,
}

fn is_scalar(value: &Value) -> bool {
    matches!(
        value,
        Value::Int(_) | Value::Float(_) | Value::String(_) | Value::Bool(_)
    )
}

/// wp-includes/rest-api.php::rest_is_array( $maybe_array ).
pub fn rest_is_array(maybe_array: &Value) -> bool {
    if is_scalar(maybe_array) {
        return wp_is_numeric_array(&Value::Array(wp_parse_list(maybe_array)));
    }
    wp_is_numeric_array(maybe_array)
}

/// wp-includes/rest-api.php::rest_is_object( $maybe_object ) for scalars and arrays.
pub fn rest_is_object(maybe_object: &Value) -> bool {
    matches!(maybe_object, Value::String(s) if s.is_empty())
        || matches!(maybe_object, Value::Object { class, .. } if class == "stdClass")
        || matches!(maybe_object, Value::Array(_))
}

fn check_ipv6(ip: &[u8]) -> bool {
    // WpOrg\Requests\Ipv6::uncompress().
    // substr_count() counts non-overlapping matches.
    let mut non_overlapping = 0;
    let mut at = 0;
    while at + 1 < ip.len() {
        if &ip[at..at + 2] == b"::" {
            non_overlapping += 1;
            at += 2;
        } else {
            at += 1;
        }
    }
    let mut ip = ip.to_vec();
    if non_overlapping == 1 {
        let at = ip.windows(2).position(|w| w == b"::").expect("one pair");
        let (ip1, ip2) = (ip[..at].to_vec(), ip[at + 2..].to_vec());
        let colons = |s: &[u8]| s.iter().filter(|b| **b == b':').count() as i64;
        let c1 = if ip1.is_empty() { -1 } else { colons(&ip1) };
        let mut c2 = if ip2.is_empty() { -1 } else { colons(&ip2) };
        if ip2.contains(&b'.') {
            c2 += 1;
        }
        let repeat =
            |unit: &[u8], n: i64| -> Option<Vec<u8>> { (n >= 0).then(|| unit.repeat(n as usize)) };
        let fill = if c1 == -1 && c2 == -1 {
            ip = b"0:0:0:0:0:0:0:0".to_vec();
            None
        } else if c1 == -1 {
            repeat(b"0:", 7 - c2)
        } else if c2 == -1 {
            repeat(b":0", 7 - c1)
        } else {
            repeat(b"0:", 6 - c2 - c1).map(|f| [b":".as_slice(), &f].concat())
        };
        if !(c1 == -1 && c2 == -1) {
            // str_repeat() with a negative count raises a ValueError in PHP.
            let Some(fill) = fill else { return false };
            ip = [&ip[..at], &fill[..], &ip[at + 2..]].concat();
        }
    }
    // split_v6_v4().
    let (v6, v4): (Vec<u8>, Vec<u8>) = if ip.contains(&b'.') {
        match ip.iter().rposition(|b| *b == b':') {
            Some(pos) => (ip[..pos].to_vec(), ip[pos + 1..].to_vec()),
            // strrpos() is false: substr( $ip, 0, false ) is '' and substr( $ip, 1 ) the rest.
            None => (Vec::new(), ip.get(1..).unwrap_or_default().to_vec()),
        }
    } else {
        (ip.clone(), Vec::new())
    };
    let v6_parts: Vec<&[u8]> = v6.split(|b| *b == b':').collect();
    let v4_parts: Vec<&[u8]> = v4.split(|b| *b == b'.').collect();
    if !((v6_parts.len() == 8 && v4_parts.len() == 1)
        || (v6_parts.len() == 6 && v4_parts.len() == 4))
    {
        return false;
    }
    for part in &v6_parts {
        if part.is_empty() || part.len() > 4 || !part.iter().all(u8::is_ascii_hexdigit) {
            return false;
        }
    }
    if v4_parts.len() == 4 {
        for part in &v4_parts {
            let canonical = !part.is_empty()
                && part.iter().all(u8::is_ascii_digit)
                && (part.len() == 1 || part[0] != b'0')
                && part.len() <= 3
                && std::str::from_utf8(part)
                    .ok()
                    .and_then(|s| s.parse::<u32>().ok())
                    .is_some_and(|n| n <= 255);
            if !canonical {
                return false;
            }
        }
    }
    true
}

/// wp-includes/rest-api.php::rest_is_ip_address( $ip ): the address, or `None` for false.
pub fn rest_is_ip_address(ip: &[u8]) -> Option<Vec<u8>> {
    let pattern = b"/^(?:(?:25[0-5]|2[0-4][0-9]|[01]?[0-9][0-9]?)\\.){3}(?:25[0-5]|2[0-4][0-9]|[01]?[0-9][0-9]?)$/";
    let v4 = matches!(pcre::preg_match(pattern, ip), Ok(Some(_)));
    (v4 || check_ipv6(ip)).then(|| ip.to_vec())
}

/// wp-includes/rest-api.php::rest_parse_hex_color( $color ): the color, or `None` for false.
pub fn rest_parse_hex_color(color: &[u8]) -> Option<Vec<u8>> {
    // `$` also matches before one trailing newline.
    let body = color.strip_suffix(b"\n").unwrap_or(color);
    let digits = body.strip_prefix(b"#")?;
    let ok = (digits.len() == 3 || digits.len() == 6) && digits.iter().all(u8::is_ascii_hexdigit);
    ok.then(|| color.to_vec())
}

fn strict_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Float(x), Value::Float(y)) => x == y,
        (Value::String(x), Value::String(y)) => x == y,
        (Value::Array(x), Value::Array(y)) => {
            x.iter().count() == y.iter().count()
                && x.iter()
                    .zip(y.iter())
                    .all(|((kx, vx), (ky, vy))| kx == ky && strict_eq(vx, vy))
        }
        _ => false,
    }
}

/// wp-includes/rest-api.php::rest_are_values_equal( $value1, $value2 ).
pub fn rest_are_values_equal(value1: &Value, value2: &Value) -> bool {
    if let (Value::Array(a), Value::Array(b)) = (value1, value2) {
        if a.iter().count() != b.iter().count() {
            return false;
        }
        return a.iter().all(|(key, value)| {
            b.get(key)
                .is_some_and(|other| rest_are_values_equal(value, other))
        });
    }
    match (value1, value2) {
        (Value::Int(a), Value::Float(b)) | (Value::Float(b), Value::Int(a)) => *a as f64 == *b,
        _ => strict_eq(value1, value2),
    }
}

/// PHP 8 key comparison used by `ksort()` with the default flags.
fn compare_keys(a: &Key, b: &Key) -> Ordering {
    fn numeric(s: &[u8]) -> Option<Value> {
        Value::String(s.to_vec()).numeric_value()
    }
    fn num_cmp(x: &Value, y: &Value) -> Ordering {
        match (x, y) {
            (Value::Int(p), Value::Int(q)) => p.cmp(q),
            _ => x
                .to_float()
                .partial_cmp(&y.to_float())
                .unwrap_or(Ordering::Equal),
        }
    }
    match (a, b) {
        (Key::Int(x), Key::Int(y)) => x.cmp(y),
        (Key::String(x), Key::String(y)) => match (numeric(x), numeric(y)) {
            (Some(p), Some(q)) => num_cmp(&p, &q),
            _ => x.cmp(y),
        },
        (Key::Int(x), Key::String(y)) => match numeric(y) {
            Some(q) => num_cmp(&Value::Int(*x), &q),
            None => x.to_string().into_bytes().cmp(y),
        },
        (Key::String(_), Key::Int(_)) => compare_keys(b, a).reverse(),
    }
}

/// wp-includes/rest-api.php::rest_stabilize_value( $value ) for scalars and arrays.
pub fn rest_stabilize_value(value: &Value) -> Value {
    let Value::Array(array) = value else {
        return value.clone();
    };
    let mut entries: Vec<(Key, Value)> =
        array.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    entries.sort_by(|a, b| compare_keys(&a.0, &b.0));
    let mut out = PhpArray::new();
    for (key, value) in entries {
        out.insert(key, rest_stabilize_value(&value));
    }
    Value::Array(out)
}

pub fn rest_is_boolean(value: &Value) -> bool {
    match value {
        Value::Bool(_) => true,
        Value::String(s) => matches!(
            s.to_ascii_lowercase().as_slice(),
            b"false" | b"true" | b"0" | b"1"
        ),
        Value::Int(n) => *n == 0 || *n == 1,
        _ => false,
    }
}

pub fn rest_is_integer(value: &Value) -> bool {
    match value {
        Value::Int(_) => true,
        Value::String(_) => match value.numeric_value() {
            Some(Value::Int(_)) => true,
            Some(Value::Float(f)) => f.floor() == f,
            _ => false,
        },
        Value::Float(f) => f.floor() == *f,
        _ => false,
    }
}

/// wp-includes/rest-api.php::rest_get_best_type_for_value( $value, $types ).
pub fn rest_get_best_type_for_value(value: &Value, types: &[&[u8]]) -> &'static str {
    if matches!(value, Value::String(s) if s.is_empty()) && types.contains(&b"string".as_slice()) {
        return "string";
    }
    for t in types {
        let hit = match *t {
            b"array" => rest_is_array(value),
            b"object" => rest_is_object(value),
            b"integer" => rest_is_integer(value),
            b"number" => value.numeric_value().is_some(),
            b"boolean" => rest_is_boolean(value),
            b"string" => matches!(value, Value::String(_)),
            b"null" => matches!(value, Value::Null),
            _ => continue,
        };
        if hit {
            return match *t {
                b"array" => "array",
                b"object" => "object",
                b"integer" => "integer",
                b"number" => "number",
                b"boolean" => "boolean",
                b"string" => "string",
                _ => "null",
            };
        }
    }
    ""
}

/// wp-includes/rest-api.php::rest_sanitize_array( $maybe_array ).
pub fn rest_sanitize_array(maybe_array: &Value) -> PhpArray {
    if is_scalar(maybe_array) {
        return wp_parse_list(maybe_array);
    }
    let Value::Array(array) = maybe_array else {
        return PhpArray::new();
    };
    let mut out = PhpArray::new();
    for (i, (_, value)) in array.iter().enumerate() {
        out.insert(Key::Int(i as i64), value.clone());
    }
    out
}

/// wp-includes/rest-api.php::rest_sanitize_object( $maybe_object ).
pub fn rest_sanitize_object(maybe_object: &Value) -> PhpArray {
    match maybe_object {
        Value::Array(array) => array.clone(),
        Value::Object { class, properties } if class == "stdClass" => properties.clone(),
        _ => PhpArray::new(),
    }
}

/// wp-includes/rest-api.php::rest_validate_array_contains_unique_items( $input_array ).
pub fn rest_validate_array_contains_unique_items(input_array: &PhpArray) -> bool {
    let mut seen: Vec<Vec<u8>> = Vec::new();
    for (_, item) in input_array.iter() {
        let key = php_serialize(&rest_stabilize_value(item)).unwrap_or_default();
        if seen.contains(&key) {
            return false;
        }
        seen.push(key);
    }
    true
}

/// wp-includes/rest-api.php::rest_get_allowed_schema_keywords().
pub fn rest_get_allowed_schema_keywords() -> PhpArray {
    let mut out = PhpArray::new();
    for (i, keyword) in [
        "title",
        "description",
        "default",
        "type",
        "format",
        "enum",
        "items",
        "properties",
        "additionalProperties",
        "patternProperties",
        "minProperties",
        "maxProperties",
        "minimum",
        "maximum",
        "exclusiveMinimum",
        "exclusiveMaximum",
        "multipleOf",
        "minLength",
        "maxLength",
        "pattern",
        "minItems",
        "maxItems",
        "uniqueItems",
        "anyOf",
        "oneOf",
    ]
    .iter()
    .enumerate()
    {
        out.insert(Key::Int(i as i64), bytes(keyword));
    }
    out
}

fn isset(array: &PhpArray, key: &str) -> bool {
    array
        .get_bytes(key.as_bytes())
        .is_some_and(|v| !matches!(v, Value::Null))
}

/// wp-includes/rest-api.php::rest_default_additional_properties_to_false( $schema ).
pub fn rest_default_additional_properties_to_false(schema: &PhpArray) -> PhpArray {
    let mut schema = schema.clone();
    let types: Vec<Value> = match schema.get_bytes(b"type") {
        Some(Value::Array(a)) => a.iter().map(|(_, v)| v.clone()).collect(),
        Some(Value::Null) | None => Vec::new(),
        Some(other) => vec![other.clone()],
    };
    let has = |name: &str| {
        types
            .iter()
            .any(|t| matches!(t, Value::String(s) if s == name.as_bytes()))
    };
    if has("object") {
        for group in ["properties", "patternProperties"] {
            if let Some(Value::Array(children)) = schema.get_bytes(group.as_bytes()).cloned() {
                let mut updated = PhpArray::new();
                for (key, child) in children.iter() {
                    let child = match child {
                        Value::Array(c) => {
                            Value::Array(rest_default_additional_properties_to_false(c))
                        }
                        other => other.clone(),
                    };
                    updated.insert(key.clone(), child);
                }
                put(&mut schema, group, Value::Array(updated));
            }
        }
        if !isset(&schema, "additionalProperties") {
            put(&mut schema, "additionalProperties", Value::Bool(false));
        }
    }
    if has("array")
        && isset(&schema, "items")
        && let Some(Value::Array(items)) = schema.get_bytes(b"items").cloned()
    {
        put(
            &mut schema,
            "items",
            Value::Array(rest_default_additional_properties_to_false(&items)),
        );
    }
    schema
}

/// wp-includes/rest-api.php::rest_validate_json_schema_pattern( $pattern, $value ).
pub fn rest_validate_json_schema_pattern(pattern: &[u8], value: &[u8]) -> bool {
    let mut regex = b"#".to_vec();
    for &b in pattern {
        if b == b'#' {
            regex.push(b'\\');
        }
        regex.push(b);
    }
    regex.extend_from_slice(b"#u");
    std::str::from_utf8(value).is_ok() && matches!(pcre::preg_match(&regex, value), Ok(Some(_)))
}

/// wp-includes/rest-api.php::rest_find_matching_pattern_property_schema( $property, $args ).
pub fn rest_find_matching_pattern_property_schema(
    property: &[u8],
    args: &PhpArray,
) -> Option<Value> {
    let Some(Value::Array(patterns)) = args.get_bytes(b"patternProperties") else {
        return None;
    };
    patterns.iter().find_map(|(pattern, child)| {
        let pattern = match pattern {
            Key::String(s) => s.clone(),
            Key::Int(n) => n.to_string().into_bytes(),
        };
        rest_validate_json_schema_pattern(&pattern, property).then(|| child.clone())
    })
}

/// wp-includes/rest-api.php::rest_get_url_prefix().
pub fn rest_get_url_prefix<C: HookContext>(ctx: &mut C) -> Value {
    apply_filters(ctx, "rest_url_prefix", bytes("wp-json"), &[])
}

fn invalid_type(param: &[u8], kind: &str) -> RestSchemaError {
    RestSchemaError {
        code: "rest_invalid_type",
        message: [param, b" is not of type ", kind.as_bytes(), b"."].concat(),
        param: param.to_vec(),
    }
}

/// wp-includes/rest-api.php::rest_validate_null_value_from_schema( $value, $param ).
pub fn rest_validate_null_value_from_schema(
    value: &Value,
    param: &[u8],
) -> Result<(), RestSchemaError> {
    if matches!(value, Value::Null) {
        Ok(())
    } else {
        Err(invalid_type(param, "null"))
    }
}

/// wp-includes/rest-api.php::rest_validate_boolean_value_from_schema( $value, $param ).
pub fn rest_validate_boolean_value_from_schema(
    value: &Value,
    param: &[u8],
) -> Result<(), RestSchemaError> {
    if rest_is_boolean(value) {
        Ok(())
    } else {
        Err(invalid_type(param, "boolean"))
    }
}

/// The registry fields the `rest_get_route_for_*` helpers read from a post type
/// or taxonomy object.
#[derive(Clone, Debug)]
pub struct RestTypeInfo {
    pub name: Vec<u8>,
    pub show_in_rest: bool,
    pub rest_namespace: Value,
    pub rest_base: Value,
}

fn rest_collection_route<C: HookContext>(
    ctx: &mut C,
    info: Option<&RestTypeInfo>,
    filter: &str,
) -> Value {
    let empty = Value::String(Vec::new());
    let Some(info) = info else {
        return empty;
    };
    if !info.show_in_rest {
        return empty;
    }
    let non_empty = |v: &Value| match v {
        Value::Null => false,
        Value::String(s) => !(s.is_empty() || s == b"0"),
        other => other.to_bool(),
    };
    let namespace = if non_empty(&info.rest_namespace) {
        info.rest_namespace.to_string_bytes()
    } else {
        b"wp/v2".to_vec()
    };
    let base = if non_empty(&info.rest_base) {
        info.rest_base.to_string_bytes()
    } else {
        info.name.clone()
    };
    let route = [b"/".as_slice(), &namespace, b"/", &base].concat();
    let placeholder = Value::Object {
        class: "stdClass".into(),
        properties: PhpArray::new(),
    };
    apply_filters(ctx, filter, Value::String(route), &[placeholder])
}

/// rest_get_route_for_post_type_items( $post_type ).
pub fn rest_get_route_for_post_type_items<C: HookContext>(
    ctx: &mut C,
    post_type: Option<&RestTypeInfo>,
) -> Value {
    rest_collection_route(ctx, post_type, "rest_route_for_post_type_items")
}

/// rest_get_route_for_taxonomy_items( $taxonomy ).
pub fn rest_get_route_for_taxonomy_items<C: HookContext>(
    ctx: &mut C,
    taxonomy: Option<&RestTypeInfo>,
) -> Value {
    rest_collection_route(ctx, taxonomy, "rest_route_for_taxonomy_items")
}

fn rest_item_route<C: HookContext>(ctx: &mut C, collection: Value, id: i64, filter: &str) -> Value {
    let truthy = match &collection {
        Value::String(s) => !(s.is_empty() || s == b"0"),
        other => other.to_bool(),
    };
    if !truthy {
        return Value::String(Vec::new());
    }
    let route = [collection.to_string_bytes(), format!("/{id}").into_bytes()].concat();
    let placeholder = Value::Object {
        class: "stdClass".into(),
        properties: PhpArray::new(),
    };
    apply_filters(ctx, filter, Value::String(route), &[placeholder])
}

/// rest_get_route_for_post( $post ) for an existing post of the given type.
pub fn rest_get_route_for_post<C: HookContext>(
    ctx: &mut C,
    post_id: i64,
    post_type: Option<&RestTypeInfo>,
) -> Value {
    let collection = rest_get_route_for_post_type_items(ctx, post_type);
    rest_item_route(ctx, collection, post_id, "rest_route_for_post")
}

/// rest_get_route_for_term( $term ) for an existing term of the given taxonomy.
pub fn rest_get_route_for_term<C: HookContext>(
    ctx: &mut C,
    term_id: i64,
    taxonomy: Option<&RestTypeInfo>,
) -> Value {
    let collection = rest_get_route_for_taxonomy_items(ctx, taxonomy);
    rest_item_route(ctx, collection, term_id, "rest_route_for_term")
}

/// rest-api.php::register_rest_field( $object_type, $attribute, $args ): updates
/// `$wp_rest_additional_fields`.
pub fn register_rest_field<C: wprs_formatting::escaping::EscapeContext>(
    ctx: &mut C,
    fields: &mut PhpArray,
    object_type: &Value,
    attribute: &Value,
    args: &Value,
) {
    let mut defaults = PhpArray::new();
    for name in ["get_callback", "update_callback", "schema"] {
        put(&mut defaults, name, Value::Null);
    }
    let args = wprs_formatting::query_arg::wp_parse_args(ctx, args, &Value::Array(defaults));
    let types: Vec<Value> = match object_type {
        Value::Array(a) => a.iter().map(|(_, v)| v.clone()).collect(),
        Value::Null => Vec::new(),
        other => vec![other.clone()],
    };
    let key_of = |v: &Value| match v {
        Value::Int(n) => Key::Int(*n),
        other => Key::from_bytes(other.to_string_bytes()),
    };
    for object_type in types {
        let k = key_of(&object_type);
        let mut group = match fields.get(&k) {
            Some(Value::Array(g)) => g.clone(),
            _ => PhpArray::new(),
        };
        group.insert(key_of(attribute), Value::Array(args.clone()));
        fields.insert(k, Value::Array(group));
    }
}
