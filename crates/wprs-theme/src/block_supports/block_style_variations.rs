//! block-supports/block-style-variations.php render_block_data support.
use crate::{ThemeContext, ThemeError};
use wprs_php::{Key, PhpArray, Value};

/// wp_get_block_style_variation_name_from_class.
fn names(classes: &[u8]) -> Result<Vec<String>, ThemeError> {
    if !wprs_php::contains_bytes(classes, b"is-style-") {
        return Ok(Vec::new());
    }
    let matches = wprs_php::pcre::preg_match_all(b"/\\bis-style-(?!default)(\\S+)\\b/", classes)
        .map_err(|e| ThemeError::Unsupported(format!("{e:?}")))?;
    Ok(matches
        .iter()
        .filter_map(|groups| groups.get(1).copied().flatten())
        .map(|(start, end)| String::from_utf8_lossy(&classes[start..end]).into_owned())
        .collect())
}

/// wp_render_block_style_variation_support_styles.
pub fn apply<C: ThemeContext>(ctx: &mut C, block: Value) -> Result<Value, ThemeError> {
    let Value::Array(mut parsed) = block else {
        return Ok(block);
    };
    let class = match parsed.get_bytes(b"attrs") {
        Some(Value::Array(attrs)) => match attrs.get_bytes(b"className") {
            Some(Value::String(class)) => class.clone(),
            _ => return Ok(Value::Array(parsed)),
        },
        _ => return Ok(Value::Array(parsed)),
    };
    let variations = names(&class)?;
    if variations.is_empty() {
        return Ok(Value::Array(parsed));
    }
    let block_name = match parsed.get_bytes(b"blockName") {
        Some(Value::String(name)) => String::from_utf8_lossy(name).into_owned(),
        _ => String::new(),
    };
    let resolved = crate::global_styles::merged_resolved(ctx)?;
    let merged = resolved.data();
    let mut chosen = None;
    for variation in &variations {
        let data =
            &merged["styles"]["blocks"][block_name.as_str()]["variations"][variation.as_str()];
        if !crate::stylesheet::json_empty(data) {
            chosen = Some((variation.as_str(), data));
            break;
        }
    }
    let Some((variation, data)) = chosen else {
        return Ok(Value::Array(parsed));
    };
    // wp_unique_id( $variation . '--' ).
    ctx.theme_state().unique_id += 1;
    let instance = format!("{variation}--{}", ctx.theme_state().unique_id);
    let css = resolved.variation_instance_styles_cached(&block_name, variation, data, &instance)?;
    if css.is_empty() {
        return Ok(Value::Array(parsed));
    }
    ctx.theme_state().variation_styles.push(css);
    let updated = [class.as_slice(), b" is-style-", instance.as_bytes()].concat();
    if let Some(Value::Array(attrs)) = parsed.get_mut(&Key::from_bytes(b"attrs".to_vec())) {
        attrs.insert(
            Key::from_bytes(b"className".to_vec()),
            Value::String(updated),
        );
    }
    let _ = PhpArray::new;
    Ok(Value::Array(parsed))
}
