//! theme.php's register_theme_feature(), get_registered_theme_features(),
//! get_registered_theme_feature() and create_initial_theme_features() over
//! `$_wp_registered_theme_features`.
//!
//! The initial registrations are the arguments of the pinned
//! create_initial_theme_features() as data (descriptions in English); the one
//! `prepare_callback` closure is the string "<callable>".
use crate::ThemeContext;
use wprs_php::{Key, PhpArray, Value};

const INITIAL: &str = include_str!("../initial_theme_features.json");

/// `$_wp_registered_theme_features`; `None` until the first registration.
#[derive(Debug, Default)]
pub struct RegisteredFeatures {
    entries: Option<PhpArray>,
}

/// The result of register_theme_feature(): `true` or a WP_Error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Registered {
    Ok,
    Error { code: &'static str, message: String },
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn string(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

/// array_merge( $defaults, $args ) as wp_parse_args() does for arrays.
fn parse_args(args: &PhpArray, defaults: &PhpArray) -> PhpArray {
    let mut out = PhpArray::new();
    let mut next = 0;
    for array in [defaults, args] {
        for (k, value) in array.iter() {
            match k {
                Key::Int(_) => {
                    out.insert(Key::Int(next), value.clone());
                    next += 1;
                }
                k => out.insert(k.clone(), value.clone()),
            }
        }
    }
    out
}

fn defaults(pairs: Vec<(&str, Value)>) -> PhpArray {
    let mut array = PhpArray::new();
    for (name, value) in pairs {
        array.insert(key(name), value);
    }
    array
}

/// `isset( $array[ $name ] )`
fn isset<'a>(array: &'a PhpArray, name: &str) -> Option<&'a Value> {
    array.get(&key(name)).filter(|v| **v != Value::Null)
}

/// PHP's `empty()`.
fn empty(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => true,
        Some(v) => !v.to_bool(),
    }
}

/// `(array) $value`
fn to_array(value: Option<&Value>) -> PhpArray {
    match value {
        Some(Value::Array(array)) => array.clone(),
        None | Some(Value::Null) => PhpArray::new(),
        Some(other) => {
            let mut array = PhpArray::new();
            array.insert(Key::Int(0), other.clone());
            array
        }
    }
}

/// rest_default_additional_properties_to_false() (rest-api.php).
fn additional_properties_false(schema: &Value) -> Value {
    let Value::Array(schema) = schema else {
        return schema.clone();
    };
    let mut schema = schema.clone();
    let types = to_array(schema.get(&key("type")));
    let has_type = |name: &str| types.iter().any(|(_, t)| *t == string(name));
    if has_type("object") {
        for field in ["properties", "patternProperties"] {
            if let Some(Value::Array(children)) = isset(&schema, field).cloned() {
                let mut updated = PhpArray::new();
                for (k, child) in children.iter() {
                    updated.insert(k.clone(), additional_properties_false(child));
                }
                schema.insert(key(field), Value::Array(updated));
            }
        }
        if isset(&schema, "additionalProperties").is_none() {
            schema.insert(key("additionalProperties"), Value::Bool(false));
        }
    }
    if has_type("array")
        && let Some(items) = isset(&schema, "items").cloned()
    {
        schema.insert(key("items"), additional_properties_false(&items));
    }
    Value::Array(schema)
}

fn error(code: &'static str, message: &str) -> Registered {
    Registered::Error {
        code,
        message: message.to_string(),
    }
}

/// register_theme_feature( $feature, $args ). `args` must be an array.
pub fn register_theme_feature<C: ThemeContext>(
    ctx: &mut C,
    feature: &str,
    args: &Value,
) -> Result<Registered, crate::ThemeError> {
    let Value::Array(args) = args else {
        return Err(crate::ThemeError::Unsupported(
            "register_theme_feature() with non-array arguments".into(),
        ));
    };
    let state = ctx.theme_state().features.get_mut::<RegisteredFeatures>();
    let registered = state.entries.get_or_insert_with(PhpArray::new);
    let mut args = parse_args(
        args,
        &defaults(vec![
            ("type", string("boolean")),
            ("variadic", Value::Bool(false)),
            ("description", string("")),
            ("show_in_rest", Value::Bool(false)),
        ]),
    );
    if args.get(&key("show_in_rest")) == Some(&Value::Bool(true)) {
        args.insert(key("show_in_rest"), Value::Array(PhpArray::new()));
    }
    if let Some(Value::Array(rest)) = args.get(&key("show_in_rest")).cloned() {
        let merged = parse_args(
            &rest,
            &defaults(vec![
                ("schema", Value::Array(PhpArray::new())),
                ("name", string(feature)),
                ("prepare_callback", Value::Null),
            ]),
        );
        args.insert(key("show_in_rest"), Value::Array(merged));
    }
    let type_value = args.get(&key("type")).cloned().unwrap_or(Value::Null);
    let valid_types = ["string", "boolean", "integer", "number", "array", "object"];
    if !valid_types.iter().any(|t| type_value == string(t)) {
        return Ok(error(
            "invalid_type",
            "The feature \"type\" is not valid JSON Schema type.",
        ));
    }
    let type_name = match &type_value {
        Value::String(s) => String::from_utf8_lossy(s).into_owned(),
        _ => String::new(),
    };
    if args.get(&key("variadic")) == Some(&Value::Bool(true)) && type_name != "array" {
        return Ok(error(
            "variadic_must_be_array",
            "When registering a \"variadic\" theme feature, the \"type\" must be an \"array\".",
        ));
    }
    let show = args
        .get(&key("show_in_rest"))
        .cloned()
        .unwrap_or(Value::Null);
    if show != Value::Bool(false) && matches!(type_name.as_str(), "array" | "object") {
        let schema = match &show {
            Value::Array(rest) => rest.get(&key("schema")).cloned(),
            _ => None,
        };
        let Some(Value::Array(schema_array)) = schema.filter(|s| !empty(Some(s))) else {
            return Ok(error(
                "missing_schema",
                "When registering an \"array\" or \"object\" feature to show in the REST API, the feature's schema must also be defined.",
            ));
        };
        if type_name == "array" && isset(&schema_array, "items").is_none() {
            return Ok(error(
                "missing_schema_items",
                "When registering an \"array\" feature, the feature's schema must include the \"items\" keyword.",
            ));
        }
        if type_name == "object" && isset(&schema_array, "properties").is_none() {
            return Ok(error(
                "missing_schema_properties",
                "When registering an \"object\" feature, the feature's schema must include the \"properties\" keyword.",
            ));
        }
    }
    if let Value::Array(mut rest) = show {
        if let Some(callback) = isset(&rest, "prepare_callback")
            && *callback != string("<callable>")
        {
            return Ok(error(
                "invalid_rest_prepare_callback",
                "The \"prepare_callback\" must be a callable function.",
            ));
        }
        let schema = match rest.get(&key("schema")) {
            Some(Value::Array(schema)) => schema.clone(),
            _ => {
                return Err(crate::ThemeError::Unsupported(
                    "register_theme_feature() with a non-array schema".into(),
                ));
            }
        };
        let mut schema = parse_args(
            &schema,
            &defaults(vec![
                (
                    "description",
                    args.get(&key("description"))
                        .cloned()
                        .unwrap_or(Value::Null),
                ),
                ("type", type_value.clone()),
                ("default", Value::Bool(false)),
            ]),
        );
        if matches!(schema.get(&key("default")), Some(Value::Bool(_))) {
            let mut types = to_array(schema.get(&key("type")));
            if !types.iter().any(|(_, t)| *t == string("boolean")) {
                let mut with_boolean = PhpArray::new();
                with_boolean.insert(Key::Int(0), string("boolean"));
                for (next, (_, t)) in (1..).zip(types.iter()) {
                    with_boolean.insert(Key::Int(next), t.clone());
                }
                types = with_boolean;
                schema.insert(key("type"), Value::Array(types));
            }
        }
        rest.insert(
            key("schema"),
            additional_properties_false(&Value::Array(schema)),
        );
        args.insert(key("show_in_rest"), Value::Array(rest));
    }
    registered.insert(key(feature), Value::Array(args));
    Ok(Registered::Ok)
}

/// get_registered_theme_features()
pub fn get_registered_theme_features<C: ThemeContext>(ctx: &mut C) -> PhpArray {
    ctx.theme_state()
        .features
        .get_mut::<RegisteredFeatures>()
        .entries
        .clone()
        .unwrap_or_default()
}

/// get_registered_theme_feature( $feature )
pub fn get_registered_theme_feature<C: ThemeContext>(ctx: &mut C, feature: &str) -> Option<Value> {
    ctx.theme_state()
        .features
        .get_mut::<RegisteredFeatures>()
        .entries
        .as_ref()?
        .get(&key(feature))
        .filter(|v| **v != Value::Null)
        .cloned()
}

/// Forget every registration (a fresh `$_wp_registered_theme_features`).
pub fn reset_registered_theme_features<C: ThemeContext>(ctx: &mut C) {
    ctx.theme_state()
        .features
        .get_mut::<RegisteredFeatures>()
        .entries = None;
}

/// create_initial_theme_features()
pub fn create_initial_theme_features<C: ThemeContext>(
    ctx: &mut C,
) -> Result<(), crate::ThemeError> {
    let registrations: Vec<(String, serde_json::Value)> =
        serde_json::from_str(INITIAL).map_err(|e| crate::ThemeError::Unsupported(e.to_string()))?;
    for (feature, args) in registrations {
        register_theme_feature(ctx, &feature, &Value::from_json(args))?;
    }
    Ok(())
}
