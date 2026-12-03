//! Server-side rendering of `core/read-more`
//! (`wp-includes/blocks/read-more.php`).
use crate::blocks::{attribute, escaped, string, wrapper};
use crate::widgets::{key, strval};
use crate::{ThemeContext, ThemeError};
use wprs_blocks::Block;
use wprs_feeds::content;
use wprs_php::Value;
use wprs_query::wp_query::post_id;

pub(crate) fn renderers<C: ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    vec![crate::blocks::Renderer::new(b"core/read-more", render)]
}

/// Resolves `$block->context['postId']` from ancestor block context or the
/// current global/loop post.
fn context_post<C: ThemeContext>(ctx: &mut C) -> Result<Option<wprs_query::Row>, ThemeError> {
    if let Some(value) = ctx.render_state().context.get(&key("postId")).cloned()
        && !matches!(value, Value::Null)
    {
        let id = value.to_int();
        if let Some(post) = ctx.feed_state().post.as_ref()
            && post_id(post) == id
        {
            return Ok(Some(post.clone()));
        }
        return crate::comments::get_post(ctx, id);
    }
    Ok(ctx.feed_state().post.clone())
}

/// `render_block_core_read_more()` (`wp-includes/blocks/read-more.php`).
pub fn render<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
    _inner: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    let Some(post) = context_post(ctx)? else {
        return Ok(Vec::new());
    };
    let mut title = content::get_the_title(ctx, &post)?;
    if title.is_empty() {
        title = format!("untitled post {}", post_id(&post)).into_bytes();
    }
    // `justifyContent` is not declared in `read-more/block.json`, so
    // `WP_Block_Type::prepare_attributes_for_render()` passes it through verbatim
    // and PHP evaluates `empty( $attributes['justifyContent'] )`.
    let justify = match attribute(block, &["justifyContent"]) {
        Some(value) if value.to_bool() => [b"is-justified-".as_slice(), &strval(value)?].concat(),
        _ => Vec::new(),
    };
    let wrapper_attrs = wrapper(ctx, block, &justify)?;
    // `content` has schema `{"type": "string", "role": "content"}` (no default):
    // non-strings are unset by `prepare_attributes_for_render()`, and PHP checks
    // `! empty( $attributes['content'] )` *before* calling `wp_kses_post()`.
    let more = match string(block, "content").filter(|c| !c.is_empty() && c != b"0") {
        Some(more) => crate::classic::general::wp_kses_post(ctx, &more)?,
        None => wprs_feeds::i18n::translate(ctx, "Read more")?.into_bytes(),
    };
    // `linkTarget` has schema `{"type": "string", "default": "_self"}`: any
    // valid string (including `""` or `"0"`) is preserved; non-strings revert to
    // `"_self"`.
    let target = string(block, "linkTarget").unwrap_or_else(|| b"_self".to_vec());
    let link = content::get_permalink(ctx, &post)?;
    Ok([
        b"<a ".as_slice(),
        &wrapper_attrs,
        b" href=\"",
        &content::esc_url(ctx, &link)?,
        b"\" target=\"",
        &escaped(ctx, &target)?,
        b"\">",
        &more,
        b"<span class=\"screen-reader-text\">: ",
        &title,
        b"</span></a>",
    ]
    .concat())
}
