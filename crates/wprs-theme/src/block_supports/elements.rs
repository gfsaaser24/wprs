//! block-supports/elements.php: per-block element (link, heading, button)
//! colour styles stored in the block-supports style engine context.
use crate::{ThemeContext, ThemeError, style_engine};
use wprs_blocks::registry;
use wprs_php::{Key, PhpArray, Value};

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

/// functions.php::wp_unique_prefixed_id.
pub(crate) fn unique_prefixed_id<C: ThemeContext>(ctx: &mut C, prefix: &str) -> String {
    let counters = &mut ctx.theme_state().prefixed_ids;
    let id = if let Some((_, counter)) = counters.iter_mut().find(|(p, _)| p == prefix) {
        *counter += 1;
        *counter
    } else {
        counters.push((prefix.to_string(), 1));
        1
    };
    format!("{prefix}{id}")
}

/// (element type, selector, hover selector, skip, related elements).
type ElementType = (
    &'static str,
    String,
    Option<String>,
    bool,
    &'static [&'static str],
);

const HEADINGS: [&str; 6] = ["h1", "h2", "h3", "h4", "h5", "h6"];

/// elements.php::wp_should_add_elements_class_name.
fn should_add_class_name(elements: &Value, skip: [bool; 3]) -> bool {
    let [skip_button, skip_link, skip_heading] = skip;
    let mut paths: Vec<Vec<&str>> = Vec::new();
    if !skip_button {
        for color in ["text", "background", "gradient"] {
            paths.push(vec!["button", "color", color]);
        }
    }
    if !skip_link {
        paths.push(vec!["link", "color", "text"]);
        paths.push(vec!["link", ":hover", "color", "text"]);
    }
    if !skip_heading {
        for element in std::iter::once("heading").chain(HEADINGS) {
            for color in ["text", "background", "gradient"] {
                paths.push(vec![element, "color", color]);
            }
        }
    }
    paths.iter().any(|path| {
        style_engine::array_get(elements, path).is_some_and(|value| !matches!(value, Value::Null))
    })
}

/// elements.php::wp_render_elements_support_styles (render_block_data).
pub fn support_styles<C: ThemeContext>(ctx: &mut C, parsed: Value) -> Result<Value, ThemeError> {
    let Some(Value::String(name)) = style_engine::array_get(&parsed, &["blockName"]) else {
        return Ok(parsed);
    };
    let Some(block_type) = registry::get_registered(name) else {
        return Ok(parsed);
    };
    let elements = match style_engine::array_get(&parsed, &["attrs", "style", "elements"]) {
        Some(value) if value.to_bool() => value.clone(),
        _ => return Ok(parsed),
    };
    let skip_link = registry::should_skip_serialization(Some(block_type), "color", Some("link"));
    let skip_heading =
        registry::should_skip_serialization(Some(block_type), "color", Some("heading"));
    let skip_button =
        registry::should_skip_serialization(Some(block_type), "color", Some("button"));
    if skip_link && skip_heading && skip_button {
        return Ok(parsed);
    }
    if !matches!(elements, Value::Array(_)) {
        return Err(ThemeError::Unsupported("non-array element styles".into()));
    }
    if !should_add_class_name(&elements, [skip_button, skip_link, skip_heading]) {
        return Ok(parsed);
    }
    let class_name = unique_prefixed_id(ctx, "wp-elements-");
    let updated = match style_engine::array_get(&parsed, &["attrs", "className"]) {
        None | Some(Value::Null) => class_name.clone().into_bytes(),
        Some(Value::String(existing)) => {
            [existing.as_slice(), b" ", class_name.as_bytes()].concat()
        }
        Some(_) => {
            return Err(ThemeError::Unsupported(
                "non-string className with element styles".into(),
            ));
        }
    };
    let mut parsed = parsed;
    if let Value::Array(block) = &mut parsed {
        let attrs = match block.get_mut(&key("attrs")) {
            Some(Value::Array(attrs)) => attrs,
            _ => {
                block.insert(key("attrs"), Value::Array(PhpArray::new()));
                match block.get_mut(&key("attrs")) {
                    Some(Value::Array(attrs)) => attrs,
                    _ => unreachable!("attrs was just inserted"),
                }
            }
        };
        attrs.insert(key("className"), Value::String(updated));
    }
    let c = &class_name;
    let element_types: [ElementType; 3] = [
        (
            "button",
            format!(".{c} .wp-element-button, .{c} .wp-block-button__link"),
            None,
            skip_button,
            &[],
        ),
        (
            "link",
            format!(".{c} a:where(:not(.wp-element-button))"),
            Some(format!(".{c} a:where(:not(.wp-element-button)):hover")),
            skip_link,
            &[],
        ),
        (
            "heading",
            format!(".{c} h1, .{c} h2, .{c} h3, .{c} h4, .{c} h5, .{c} h6"),
            None,
            skip_heading,
            &HEADINGS,
        ),
    ];
    for (element_type, selector, hover_selector, skip, related) in element_types {
        if skip {
            continue;
        }
        if let Some(object) =
            style_engine::array_get(&elements, &[element_type]).filter(|value| value.to_bool())
        {
            style_engine::get_styles(ctx, object, Some(&selector), true, false)?;
            if let Some(hover) = style_engine::array_get(object, &[":hover"])
                .filter(|value| !matches!(value, Value::Null))
                && let Some(hover_selector) = &hover_selector
            {
                style_engine::get_styles(ctx, hover, Some(hover_selector), true, false)?;
            }
        }
        for element in related {
            if let Some(object) =
                style_engine::array_get(&elements, &[element]).filter(|value| value.to_bool())
            {
                style_engine::get_styles(
                    ctx,
                    object,
                    Some(&format!(".{c} {element}")),
                    true,
                    false,
                )?;
            }
        }
    }
    Ok(parsed)
}
