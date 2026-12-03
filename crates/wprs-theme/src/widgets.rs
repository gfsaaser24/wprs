//! Shared pieces of the widget-style dynamic blocks (archives, calendar,
//! categories, tag cloud, latest comments): attribute defaults, the
//! untranslated-locale guard, query-var reads and dropdown scripts.
use crate::{ThemeContext, ThemeError};
use wprs_blocks::{Block, registry};
use wprs_feeds::content;
use wprs_php::{Key, PhpArray, Value};

pub(crate) fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

pub(crate) fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

/// WP_Block's `$attributes` after WP_Block_Type::prepare_attributes_for_render():
/// parsed attributes that fail their block.json schema are dropped, then
/// block.json defaults fill the missing ones. Attributes added by block
/// supports are not validated here.
pub(crate) fn attributes(block: &Block) -> Result<PhpArray, ThemeError> {
    let name = block.name.as_deref().unwrap_or_default();
    let schemas = schemas(name);
    let mut attrs = PhpArray::new();
    if let Value::Array(given) = &block.attrs {
        for (attribute, value) in given.iter() {
            let schema = match attribute {
                Key::String(s) => schemas.and_then(|m| m.get(String::from_utf8_lossy(s).as_ref())),
                Key::Int(_) => None,
            };
            if let Some(schema) = schema
                && !valid(value, schema)?
            {
                continue;
            }
            attrs.insert(attribute.clone(), value.clone());
        }
    }
    let defaults = registry::get_registered(name)
        .map(|t| t.attribute_defaults.clone())
        .unwrap_or_default();
    for (attribute, value) in defaults.iter() {
        if attrs.get(attribute).is_none() {
            attrs.insert(attribute.clone(), value.clone());
        }
    }
    Ok(attrs)
}

type Schemas = serde_json::Map<String, serde_json::Value>;

/// block.json `attributes` schemas of a core block.
fn schemas(name: &[u8]) -> Option<&'static Schemas> {
    use std::collections::HashMap;
    use std::sync::OnceLock;
    static SCHEMAS: OnceLock<HashMap<&'static str, Schemas>> = OnceLock::new();
    SCHEMAS
        .get_or_init(|| {
            wprs_blocks::CORE_BLOCK_JSON
                .iter()
                .filter_map(|(name, source)| {
                    let json: serde_json::Value = serde_json::from_str(source).ok()?;
                    Some((*name, json["attributes"].as_object()?.clone()))
                })
                .collect()
        })
        .get(std::str::from_utf8(name).ok()?)
}

fn number(value: &Value) -> Option<f64> {
    match value.numeric_value()? {
        Value::Int(i) => Some(i as f64),
        Value::Float(f) => Some(f),
        _ => None,
    }
}

/// rest_validate_value_from_schema() for the single-type schemas with
/// `enum`, `minimum` and `maximum` that the widget blocks declare.
fn valid(value: &Value, schema: &serde_json::Value) -> Result<bool, ThemeError> {
    let Some(schema) = schema.as_object() else {
        return unsupported("non-object attribute schema");
    };
    for keyword in schema.keys() {
        if !matches!(
            keyword.as_str(),
            "type"
                | "default"
                | "enum"
                | "minimum"
                | "maximum"
                | "role"
                | "source"
                | "selector"
                | "attribute"
        ) {
            return unsupported(format!("attribute schema keyword {keyword}"));
        }
    }
    let ok = match schema.get("type").and_then(|t| t.as_str()) {
        Some("boolean") => match value {
            Value::Bool(_) => true,
            Value::String(s) => matches!(
                s.to_ascii_lowercase().as_slice(),
                b"false" | b"true" | b"0" | b"1"
            ),
            Value::Int(i) => matches!(i, 0 | 1),
            _ => false,
        },
        Some("string") => matches!(value, Value::String(_)),
        // rest_is_object: an array or the empty string.
        Some("object") => match value {
            Value::Array(_) => true,
            Value::String(s) => s.is_empty(),
            _ => false,
        },
        Some(kind @ ("number" | "integer")) => {
            let integer = match value {
                Value::Int(_) => true,
                Value::String(s) => {
                    let t = String::from_utf8_lossy(s);
                    let t = t.trim_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
                    let t = t.strip_prefix(['+', '-']).unwrap_or(t);
                    (!t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()))
                        || number(value).is_some_and(|f| f.floor() == f)
                }
                _ => number(value).is_some_and(|f| f.floor() == f),
            };
            match number(value) {
                None => false,
                Some(_) if kind == "integer" && !integer => false,
                Some(n) => {
                    let min = schema.get("minimum").and_then(serde_json::Value::as_f64);
                    let max = schema.get("maximum").and_then(serde_json::Value::as_f64);
                    min.is_none_or(|m| n >= m) && max.is_none_or(|m| n <= m)
                }
            }
        }
        _ => return unsupported("attribute schema type"),
    };
    if !ok {
        return Ok(false);
    }
    if let Some(choices) = schema.get("enum").and_then(serde_json::Value::as_array)
        && !choices.is_empty()
    {
        let Value::String(s) = value else {
            return unsupported("non-string attribute enum");
        };
        return Ok(choices.iter().any(|choice| {
            choice
                .as_str()
                .is_some_and(|c| c.as_bytes() == s.as_slice())
        }));
    }
    Ok(true)
}

pub(crate) fn get(attrs: &PhpArray, name: &str) -> Value {
    attrs.get(&key(name)).cloned().unwrap_or(Value::Null)
}

/// `! empty( $attributes[ $name ] )`.
pub(crate) fn truthy(attrs: &PhpArray, name: &str) -> bool {
    attrs
        .get(&key(name))
        .is_some_and(|v| !matches!(v, Value::Null) && v.to_bool())
}

pub(crate) fn require_unhooked<C: ThemeContext>(
    ctx: &mut C,
    hooks: &[&str],
) -> Result<(), ThemeError> {
    for hook in hooks {
        if ctx.hooks().has(hook, None, None).to_bool() {
            return unsupported(format!("{hook} callbacks"));
        }
    }
    Ok(())
}

/// Ensure translation hooks are not overridden for widget block strings.
pub(crate) fn default_locale<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    require_unhooked(ctx, &["gettext", "gettext_with_context", "locale"])
}

/// get_query_var() on the main query ('' when unset).
pub(crate) fn query_var<C: ThemeContext>(ctx: &mut C, name: &str) -> Value {
    ctx.theme_state()
        .main
        .as_ref()
        .and_then(|main| main.vars.get(&key(name)).cloned())
        .unwrap_or(Value::String(Vec::new()))
}

/// PHP `(string)` for scalar values.
pub(crate) fn strval(value: &Value) -> Result<Vec<u8>, ThemeError> {
    Ok(match value {
        Value::String(s) => s.clone(),
        Value::Int(i) => i.to_string().into_bytes(),
        Value::Bool(true) => b"1".to_vec(),
        Value::Bool(false) | Value::Null => Vec::new(),
        Value::Float(f) if f.fract() == 0.0 && f.abs() < 1e15 => {
            (*f as i64).to_string().into_bytes()
        }
        _ => return unsupported("string conversion of a non-scalar value"),
    })
}

/// WP_Locale::get_month() in the untranslated locale.
pub(crate) fn month_name(month: i64) -> Result<&'static str, ThemeError> {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    usize::try_from(month - 1)
        .ok()
        .and_then(|i| MONTHS.get(i).copied())
        .map_or_else(|| unsupported("month number outside 1-12"), Ok)
}

/// The `build_dropdown_script` helpers of the archives and categories blocks:
/// the buffered script (`js` holds it up to the exports argument), trimmed,
/// with its sourceURL comment, through wp_get_inline_script_tag().
pub(crate) fn dropdown_script<C: ThemeContext>(
    ctx: &mut C,
    js: &str,
    dropdown_id: &str,
    function: &str,
) -> Result<Vec<u8>, ThemeError> {
    let home = content::home_url(ctx, b"")?;
    let exports = format!(
        "[{},{}]",
        crate::page::json_string(dropdown_id.as_bytes())?,
        crate::page::json_string(&home)?
    );
    let script = format!("{js}{exports} );\n//# sourceURL={function}");
    wprs_scripts::wp_get_inline_script_tag(ctx, &script, Vec::new())
        .map_err(|e| ThemeError::Unsupported(e.to_string()))
}
