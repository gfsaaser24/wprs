//! block-supports/block-visibility.php: the viewport branch of
//! wp_render_block_visibility_support (hidden-on-viewport classes and their
//! `display: none !important` rules in the block-supports style store).
use crate::{ThemeContext, ThemeError, global_styles, style_engine, theme_json};
use wprs_html::tag_processor::{AttributeValue, TagProcessor};
use wprs_php::{Key, Value};

/// `$block['attrs']['metadata']['blockVisibility']['viewport']` is a
/// non-empty array: returns the filtered block content.
pub fn render<C: ThemeContext>(
    ctx: &mut C,
    viewport_config: &Value,
    content: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    let Value::Array(config) = viewport_config else {
        return Ok(content.to_vec());
    };
    let data = global_styles::data(ctx)?;
    // Media queries are keyed by state names (`@mobile`); visibility uses
    // the plain viewport names.
    let queries: Vec<(&str, String)> =
        theme_json::viewport_media_queries(&data["settings"]["viewport"], true)
            .into_iter()
            .map(|(state, query)| (state.trim_start_matches('@'), query))
            .collect();
    let mut hidden_on: Vec<&str> = Vec::new();
    for (size, visible) in config.iter() {
        let Key::String(size) = size else { continue };
        if !matches!(visible, Value::Bool(false)) {
            continue;
        }
        if let Some((name, _)) = queries.iter().find(|(name, _)| name.as_bytes() == size) {
            hidden_on.push(name);
        }
    }
    if hidden_on.is_empty() {
        return Ok(content.to_vec());
    }
    hidden_on.sort_unstable();
    let mut class_names = Vec::new();
    for size in &hidden_on {
        let class = format!("wp-block-hidden-{size}");
        let group = queries
            .iter()
            .find(|(name, _)| name == size)
            .map(|(_, query)| query.as_str())
            .unwrap_or_default();
        style_engine::store_grouped_rule(
            ctx,
            &format!(".{class}"),
            group,
            &[(b"display".to_vec(), b"none !important".to_vec())],
        )?;
        class_names.push(class);
    }
    // PHP `! empty( $block_content )`: "" and "0" pass through.
    if content.is_empty() || content == b"0" {
        return Ok(content.to_vec());
    }
    let mut processor = TagProcessor::new(content.to_vec());
    if processor.next_tag(None) {
        processor.add_class(class_names.join(" ").as_bytes());
        // fetchpriority=auto keeps hidden images out of the
        // wp_get_loading_optimization_attributes media count.
        loop {
            if processor.get_tag().as_deref() == Some(b"IMG".as_slice()) {
                processor.set_attribute(b"fetchpriority", AttributeValue::Text(b"auto".to_vec()));
            }
            if !processor.next_tag(None) {
                break;
            }
        }
        return Ok(processor.get_updated_html());
    }
    Ok(content.to_vec())
}
