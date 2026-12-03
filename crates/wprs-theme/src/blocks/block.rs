//! blocks/block.php::render_block_core_block (synced patterns).
//!
//! The `[embed]` shortcode, oEmbed auto-embeds, hooked blocks and pattern
//! override bindings refuse in the helpers they reach.
use crate::{ThemeContext, ThemeError};
use wprs_blocks::Block;
use wprs_feeds::content;
use wprs_php::Value;

/// `$attributes['ref']` after schema validation (`"type": "number"`).
fn reference(block: &Block) -> Value {
    match crate::blocks::attribute(block, &["ref"]) {
        Some(value @ (Value::Int(_) | Value::Float(_))) => value.clone(),
        Some(value @ Value::String(_)) if value.numeric_value().is_some() => value.clone(),
        _ => Value::Null,
    }
}

/// render_block_core_block's static $seen_refs.
#[derive(Debug, Default)]
struct SeenRefs(Vec<i64>);

pub fn render<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<Vec<u8>, ThemeError> {
    let reference = reference(block);
    if !reference.to_bool() {
        return Ok(Vec::new());
    }
    let id = reference.to_int();
    let Some(post) = crate::comments::get_post(ctx, id)? else {
        return Ok(Vec::new());
    };
    if content::field(&post, "post_type") != b"wp_block" {
        return Ok(Vec::new());
    }
    // static $seen_refs; WP_DEBUG is off, so a recursive reference renders ''.
    if ctx
        .theme_state()
        .features
        .get_mut::<SeenRefs>()
        .0
        .contains(&id)
    {
        return Ok(Vec::new());
    }
    if content::field(&post, "post_status") != b"publish"
        || !content::field(&post, "post_password").is_empty()
    {
        return Ok(Vec::new());
    }
    ctx.theme_state().features.get_mut::<SeenRefs>().0.push(id);
    let result = render_pattern(ctx, block, &post);
    let seen = &mut ctx.theme_state().features.get_mut::<SeenRefs>().0;
    if let Some(at) = seen.iter().rposition(|seen| *seen == id) {
        seen.remove(at);
    }
    result
}

fn render_pattern<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
    post: &wprs_query::Row,
) -> Result<Vec<u8>, ThemeError> {
    let raw = content::field(post, "post_content");
    let raw = wprs_feeds::content::run_shortcode(ctx, raw)?;
    let raw = wprs_feeds::content::autoembed(ctx, &raw)?;
    let raw = wprs_feeds::content::apply_block_hooks_from_post(ctx, raw, post)?;
    // The parsed content becomes the block instance's inner blocks, rendered
    // with `dynamic => false` so the pattern's context reaches them.
    let inner_blocks = wprs_blocks::parse_blocks(ctx, &raw)
        .map_err(|e| ThemeError::Unsupported(format!("parse_blocks: {e}")))?;
    let instance = Block {
        name: block.name.clone(),
        attrs: block.attrs.clone(),
        inner_content: vec![None; inner_blocks.len()],
        inner_blocks,
        inner_html: block.inner_html.clone(),
    };
    wprs_blocks::render::render_static(ctx, &instance)
        .map_err(|error| ThemeError::Unsupported(error.to_string()))
}

/// The dynamic blocks this module renders (their render_callback).
pub(crate) fn renderers<C: crate::ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    use crate::blocks::Renderer;
    vec![Renderer::new(b"core/block", |ctx, block, _| {
        render(ctx, block)
    })]
}
