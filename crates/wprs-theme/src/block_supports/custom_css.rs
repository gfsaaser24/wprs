//! block-supports/custom-css.php: per-block custom CSS (`style.css`) on the
//! front end. wp_render_custom_css_support_styles (render_block_data) adds a
//! `wp-custom-css-<hash>` class and the scoped CSS to the inline data of the
//! `wp-block-custom-css` handle, which wp_enqueue_block_custom_css queues at
//! wp_enqueue_scripts priority 1. wp_render_custom_css_class_name (the
//! render_block half) lives in wprs-blocks' core filter table.
use crate::{ThemeContext, ThemeError};
use md5::{Digest, Md5};
use wprs_blocks::registry;
use wprs_php::{Key, Value};

/// The `after` inline data of the `wp-block-custom-css` handle, in order.
#[derive(Debug, Default)]
pub struct CustomCssStyles {
    pub after: Vec<String>,
}

/// The handle wp_render_custom_css_support_styles registers.
pub const HANDLE: &str = "wp-block-custom-css";

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn get<'a>(value: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut current = value;
    for part in path {
        match current {
            Value::Array(fields) => current = fields.get(&key(part))?,
            _ => return None,
        }
    }
    Some(current)
}

/// PHP trim()'s default character list.
fn php_trim(bytes: &[u8]) -> &[u8] {
    const WS: &[u8] = b" \t\n\r\0\x0b";
    let start = bytes
        .iter()
        .position(|b| !WS.contains(b))
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|b| !WS.contains(b))
        .map_or(start, |i| i + 1);
    &bytes[start..end]
}

/// `preg_match( '#</?\w+#', $css )`: `\w` without /u is ASCII word bytes.
fn has_markup(css: &[u8]) -> bool {
    let word = |b: Option<&u8>| b.is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_');
    css.iter().enumerate().any(|(i, b)| {
        *b == b'<'
            && (word(css.get(i + 1)) || (css.get(i + 1) == Some(&b'/') && word(css.get(i + 2))))
    })
}

/// A parsed-block value as serde JSON, for wp_json_encode() with its
/// default flags (through json_encode_decoded). Arrays become objects;
/// json_encode_decoded prints packed keys as lists.
fn to_json(value: &Value) -> Result<serde_json::Value, ThemeError> {
    let refuse = |what: &str| Err(ThemeError::Unsupported(format!("wp_json_encode of {what}")));
    Ok(match value {
        Value::Null => serde_json::Value::Null,
        Value::Bool(b) => serde_json::Value::Bool(*b),
        Value::Int(i) => serde_json::Value::from(*i),
        Value::Float(f) => match serde_json::Number::from_f64(*f) {
            Some(n) => serde_json::Value::Number(n),
            None => return refuse("a non-finite float"),
        },
        Value::String(s) => match std::str::from_utf8(s) {
            Ok(s) => serde_json::Value::String(s.to_owned()),
            Err(_) => return refuse("invalid UTF-8"),
        },
        Value::Array(fields) => {
            let mut map = serde_json::Map::new();
            for (k, v) in fields.iter() {
                let k = match k {
                    Key::Int(i) => i.to_string(),
                    Key::String(s) => match std::str::from_utf8(s) {
                        Ok(s) => s.to_owned(),
                        Err(_) => return refuse("an invalid UTF-8 key"),
                    },
                };
                map.insert(k, to_json(v)?);
            }
            serde_json::Value::Object(map)
        }
        Value::Object { .. } => return refuse("an object"),
    })
}

/// functions.php::wp_unique_id_from_values.
fn unique_id_from_values(data: &Value, prefix: &str) -> Result<String, ThemeError> {
    if matches!(data, Value::Array(a) if a.is_empty()) {
        return Err(ThemeError::Unsupported(
            "wp_unique_id_from_values with empty data".into(),
        ));
    }
    let serialized =
        wprs_php::functions::json_encode_decoded(&to_json(data)?).ok_or_else(|| {
            ThemeError::Unsupported("wp_json_encode of a float PHP prints differently".into())
        })?;
    let hash = format!("{:x}", Md5::digest(serialized.as_bytes()));
    Ok(format!("{prefix}{}", &hash[..8]))
}

/// custom-css.php::wp_render_custom_css_support_styles (render_block_data).
pub fn support_styles<C: ThemeContext>(ctx: &mut C, parsed: Value) -> Result<Value, ThemeError> {
    let css = match get(&parsed, &["attrs", "style", "css"]) {
        Some(Value::String(css)) if !php_trim(css).is_empty() => css.clone(),
        _ => return Ok(parsed),
    };
    let block_type = match get(&parsed, &["blockName"]) {
        Some(Value::String(name)) => registry::get_registered(name),
        _ => None,
    };
    if !registry::block_has_support(block_type, &["customCSS"], true) {
        return Ok(parsed);
    }
    if has_markup(&css) {
        return Ok(parsed);
    }
    let class_name = unique_id_from_values(&parsed, "wp-custom-css-")?;
    let updated = match get(&parsed, &["attrs", "className"]) {
        Some(Value::String(existing)) => {
            [existing.as_slice(), b" ", class_name.as_bytes()].concat()
        }
        _ => class_name.clone().into_bytes(),
    };
    let mut parsed = parsed;
    if let Value::Array(block) = &mut parsed
        && let Some(Value::Array(attrs)) = block.get_mut(&key("attrs"))
    {
        attrs.insert(key("className"), Value::String(updated));
    } else {
        return Err(ThemeError::Unsupported(
            "custom CSS on non-array attrs".into(),
        ));
    }
    let Ok(css) = std::str::from_utf8(&css) else {
        return Err(ThemeError::Unsupported("non-UTF-8 block custom CSS".into()));
    };
    let processed = crate::stylesheet::blocks_custom_css(css, &format!(".{class_name}"))?;
    // ! empty( $processed_css ), then wp_add_inline_style() unless the same
    // CSS is already in the handle's `after` data.
    if !processed.is_empty() && processed != "0" {
        let state = ctx.theme_state().features.get_mut::<CustomCssStyles>();
        if !state.after.contains(&processed) {
            state.after.push(processed);
        }
    }
    Ok(parsed)
}

/// The inline CSS block rendering added to the `wp-block-custom-css` handle.
pub fn styles<C: ThemeContext>(ctx: &mut C) -> Vec<String> {
    ctx.theme_state()
        .features
        .get::<CustomCssStyles>()
        .map(|s| s.after.clone())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_check_matches_pcre() {
        assert!(has_markup(b"a</style>"));
        assert!(has_markup(b"<b"));
        assert!(!has_markup(b"a < b"));
        assert!(!has_markup(b"</ x"));
        assert!(!has_markup(b"color:red"));
    }

    #[test]
    fn unique_id_hashes_wp_json_encode() {
        // md5('{"a":"x\/y","b":[1,2.5]}') first 8 hex digits.
        let value = Value::from_json(serde_json::json!({"a": "x/y", "b": [1, 2.5]}));
        let expected = format!("{:x}", Md5::digest(br#"{"a":"x\/y","b":[1,2.5]}"#));
        assert_eq!(
            unique_id_from_values(&value, "p-").unwrap(),
            format!("p-{}", &expected[..8])
        );
    }
}
