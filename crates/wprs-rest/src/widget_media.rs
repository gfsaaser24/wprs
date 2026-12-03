//! WP_Widget_Media::update() for the audio, image, video and gallery media
//! widgets: every schema property present in the new instance is validated
//! (rest_validate_value_from_schema) and sanitized, an invalid one is skipped.
use crate::{RestContext, RestError};
use wprs_php::{Key, PhpArray, Value};
use wprs_theme::classic::media_widgets::{Field, Kind, Sanitize, schema};

fn unsupported<T>(part: impl Into<String>) -> Result<T, RestError> {
    Err(RestError::Unsupported(part.into()))
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

/// `rest_validate_integer_value_from_schema()` then `(int)`: None when
/// invalid. Decimal strings and floats refuse.
fn integer(value: &Value, min: Option<i64>, max: Option<i64>) -> Result<Option<i64>, RestError> {
    let n = match value {
        Value::Int(n) => *n,
        Value::String(s) => {
            let text: &[u8] = {
                let start = s.iter().position(|c| !is_space(*c)).unwrap_or(s.len());
                let end = s
                    .iter()
                    .rposition(|c| !is_space(*c))
                    .map_or(start, |e| e + 1);
                &s[start..end]
            };
            let digits = text
                .strip_prefix(b"+")
                .or(text.strip_prefix(b"-"))
                .unwrap_or(text);
            if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
                // is_numeric() of a decimal or exponent string, or not numeric.
                if text
                    .iter()
                    .all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-'))
                    && !text.is_empty()
                {
                    return unsupported("a non-integer numeric media widget value");
                }
                return Ok(None);
            }
            match std::str::from_utf8(text)
                .ok()
                .and_then(|t| t.parse::<i64>().ok())
            {
                Some(n) => n,
                None => return unsupported("an out-of-range media widget integer"),
            }
        }
        Value::Float(_) => return unsupported("a float media widget value"),
        _ => return Ok(None),
    };
    if min.is_some_and(|m| n < m) || max.is_some_and(|m| n > m) {
        return Ok(None);
    }
    Ok(Some(n))
}

/// `rest_is_boolean()` and `rest_sanitize_boolean()`: None when invalid.
fn boolean(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(b) => Some(*b),
        Value::Int(n) if matches!(n, 0 | 1) => Some(*n == 1),
        Value::String(s) => match s.to_ascii_lowercase().as_slice() {
            b"true" | b"1" => Some(true),
            b"false" | b"0" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// `wp_parse_list()` of a scalar: split on runs of space and commas.
fn parse_list(text: &[u8]) -> Vec<Vec<u8>> {
    text.split(|c| is_space(*c) || *c == b',')
        .filter(|part| !part.is_empty())
        .map(<[u8]>::to_vec)
        .collect()
}

/// rest_validate_array_value_from_schema() of integer items, then
/// wp_parse_id_list(): None when invalid.
fn id_list(value: &Value) -> Result<Option<Value>, RestError> {
    let items: Vec<Value> = match value {
        Value::Array(items) => {
            if items.iter().any(|(k, _)| matches!(k, Key::String(_))) {
                return Ok(None);
            }
            items.iter().map(|(_, v)| v.clone()).collect()
        }
        Value::String(s) => parse_list(s).into_iter().map(Value::String).collect(),
        Value::Int(n) => vec![Value::Int(*n)],
        Value::Bool(true) => vec![Value::Int(1)],
        Value::Bool(false) => Vec::new(),
        Value::Float(_) => return unsupported("a float media widget id list"),
        _ => return Ok(None),
    };
    let mut ids: Vec<i64> = Vec::new();
    let mut out = PhpArray::new();
    for (index, item) in items.iter().enumerate() {
        let Some(n) = integer(item, None, None)? else {
            return Ok(None);
        };
        let Some(n) = n.checked_abs() else {
            return unsupported("absint() of PHP_INT_MIN");
        };
        if !ids.contains(&n) {
            // array_unique() keeps the first occurrence's key.
            out.insert(Key::Int(index as i64), Value::Int(n));
            ids.push(n);
        }
    }
    Ok(Some(Value::Array(out)))
}

/// WP_Widget_Media::sanitize_token_list() of a string.
fn token_list<C: RestContext>(ctx: &mut C, value: &[u8]) -> Result<Vec<u8>, RestError> {
    let trimmed = {
        let trim = |c: &u8| matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0b);
        let start = value.iter().position(|c| !trim(c)).unwrap_or(value.len());
        let end = value
            .iter()
            .rposition(|c| !trim(c))
            .map_or(start, |e| e + 1);
        &value[start..end]
    };
    let mut tokens: Vec<Vec<u8>> = Vec::new();
    for token in trimmed.split(|c| is_space(*c)) {
        let token = crate::posts::sanitize_html_class(ctx, token, b"")?;
        // array_filter() drops empty and "0" tokens.
        if !token.is_empty() && token != b"0" {
            tokens.push(token);
        }
    }
    Ok(tokens.join(&b' '))
}

fn sanitize_string<C: RestContext>(
    ctx: &mut C,
    field: &Field,
    value: Vec<u8>,
) -> Result<Value, RestError> {
    match field.sanitize {
        Sanitize::None => Ok(Value::String(value)),
        Sanitize::TextField => {
            match wprs_formatting::text::sanitize_text_field(ctx, Value::String(value)) {
                Ok(value @ Value::String(_)) => Ok(value),
                Ok(_) => unsupported("a non-string sanitize_text_field result"),
                Err(e) => unsupported(format!("media widget sanitization: {e:?}")),
            }
        }
        Sanitize::KsesPost => Ok(Value::String(
            wprs_theme::classic::general::wp_kses_post(ctx, &value)
                .map_err(|e| RestError::Unsupported(e.to_string()))?,
        )),
        Sanitize::TokenList => Ok(Value::String(token_list(ctx, &value)?)),
    }
}

/// WP_Widget_Media::update().
pub(crate) fn update<C: RestContext>(
    ctx: &mut C,
    id_base: &str,
    new_instance: &PhpArray,
    old_instance: PhpArray,
) -> Result<PhpArray, RestError> {
    let mut instance = old_instance;
    for field in schema(ctx, id_base).map_err(|e| RestError::Unsupported(e.to_string()))? {
        let Some(value) = new_instance.get(&key(&field.name)) else {
            continue;
        };
        let value = match (&field.kind, value) {
            // rest_is_boolean( '' ) is false: the widget treats it as false.
            (Kind::Bool, Value::String(s)) if s.is_empty() => Value::Bool(false),
            _ => value.clone(),
        };
        let clean = match &field.kind {
            Kind::Str | Kind::Uri | Kind::Enum(_) => {
                let Value::String(text) = &value else {
                    continue;
                };
                if let Kind::Enum(options) = &field.kind
                    && !options.iter().any(|o| o.as_bytes() == text.as_slice())
                {
                    continue;
                }
                if matches!(field.kind, Kind::Uri) {
                    match wprs_formatting::url::sanitize_url(
                        ctx,
                        Value::String(text.clone()),
                        Value::Null,
                    ) {
                        Ok(Value::String(url)) => Value::String(url),
                        Ok(_) => return unsupported("non-string sanitize_url results"),
                        Err(e) => return unsupported(format!("sanitize_url: {e:?}")),
                    }
                } else {
                    sanitize_string(ctx, &field, text.clone())?
                }
            }
            Kind::Int { min, max } => match integer(&value, *min, *max)? {
                Some(n) => Value::Int(n),
                None => continue,
            },
            Kind::Bool => match boolean(&value) {
                Some(b) => Value::Bool(b),
                None => continue,
            },
            Kind::IdList => match id_list(&value)? {
                Some(ids) => ids,
                None => continue,
            },
        };
        instance.insert(key(&field.name), clean);
    }
    Ok(instance)
}
