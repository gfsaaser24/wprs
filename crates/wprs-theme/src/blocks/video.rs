//! blocks/video.php::render_block_core_video: width, height and the
//! aspect-ratio style from the attachment metadata.
use crate::{ThemeContext, ThemeError};
use wprs_blocks::Block;
use wprs_html::tag_processor::{Attribute, AttributeValue, Query, TagProcessor};
use wprs_php::{Key, Value};

pub fn render<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
    content: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    if !content.windows(6).any(|w| w == b"<video") {
        return Ok(content.to_vec());
    }
    // `is_int( $attributes['id'] ) && $attributes['id'] > 0`.
    let id = match crate::blocks::attribute(block, &["id"]) {
        Some(Value::Int(id)) if *id > 0 => *id,
        _ => return Ok(content.to_vec()),
    };
    let prefix = ctx.table_prefix();
    let post_type = ctx.query_column(&format!(
        "SELECT post_type FROM {prefix}posts WHERE ID = {id} LIMIT 1"
    ))?;
    if post_type.first().map(Vec::as_slice) != Some(b"attachment") {
        return Ok(content.to_vec());
    }
    crate::widgets::require_unhooked(ctx, &["wp_get_attachment_metadata"])?;
    let Some(metadata) = crate::attachment::wp_get_attachment_metadata(ctx, id)? else {
        return Ok(content.to_vec());
    };
    let dimension = |name: &str| match metadata.get(&Key::from_bytes(name.as_bytes().to_vec())) {
        Some(Value::Int(n)) if *n > 0 => Some(*n),
        _ => None,
    };
    let (Some(width), Some(height)) = (dimension("width"), dimension("height")) else {
        return Ok(content.to_vec());
    };
    let mut tags = TagProcessor::new(content.to_vec());
    let video = Query {
        tag_name: Some(b"VIDEO".to_vec()),
        class_name: None,
        match_offset: 1,
        visit_closers: false,
    };
    if !tags.next_tag(Some(&video)) {
        return Ok(content.to_vec());
    }
    tags.set_attribute(
        b"width",
        AttributeValue::Text(width.to_string().into_bytes()),
    );
    tags.set_attribute(
        b"height",
        AttributeValue::Text(height.to_string().into_bytes()),
    );
    let style = match tags.get_attribute(b"style") {
        Some(Attribute::Value(style)) => style,
        _ => Vec::new(),
    };
    let ratio = format!("aspect-ratio: {width} / {height};").into_bytes();
    tags.set_attribute(b"style", AttributeValue::Text([ratio, style].concat()));
    Ok(tags.get_updated_html())
}

/// The dynamic blocks this module renders (their render_callback).
pub(crate) fn renderers<C: crate::ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    use crate::blocks::Renderer;
    vec![Renderer::new(b"core/video", render)]
}
