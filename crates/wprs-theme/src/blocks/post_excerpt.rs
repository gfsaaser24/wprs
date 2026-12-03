//! blocks/post-excerpt.php::render_block_core_post_excerpt.
use crate::blocks::{attribute, string, wrapper};
use crate::widgets::key;
use crate::{ThemeContext, ThemeError};
use std::sync::Arc;
use wprs_blocks::Block;
use wprs_feeds::content;
use wprs_hooks::Callback;
use wprs_php::Value;
use wprs_query::wp_query::post_id;

const LENGTH_CALLBACK: &str = "block_core_post_excerpt_excerpt_length";
const MORE_CALLBACK: &str = "render_block_core_post_excerpt::filter_excerpt_more";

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

/// render_block_core_post_excerpt; `$block->context['postId']` is resolved from
/// ancestor block context or the current global/loop post.
pub fn render<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<Vec<u8>, ThemeError> {
    let Some(post) = context_post(ctx)? else {
        return Ok(Vec::new());
    };
    // `moreText` has schema `{"type": "string", "role": "content"}` (no
    // default): `prepare_attributes_for_render()` drops non-strings, and PHP
    // checks `! empty( $attributes['moreText'] )` before `wp_kses_post()`.
    let more_text = match string(block, "moreText").filter(|t| !t.is_empty() && t != b"0") {
        Some(text) => {
            let permalink = content::get_permalink(ctx, &post)?;
            let href = content::esc_url(ctx, &permalink)?;
            let label = crate::classic::general::wp_kses_post(ctx, &text)?;
            [
                b"<a class=\"wp-block-post-excerpt__more-link\" href=\"".as_slice(),
                &href,
                b"\">",
                &label,
                b"</a>",
            ]
            .concat()
        }
        None => Vec::new(),
    };
    // $filter_excerpt_more at the default priority while the excerpt is
    // retrieved: a non-empty more text suppresses the excerpt_more string.
    let suppress_more = !more_text.is_empty();
    if suppress_more {
        ctx.hooks().add(
            "excerpt_more",
            MORE_CALLBACK,
            10,
            Callback {
                function: Arc::new(|_: &mut C, _: &[Value]| Value::String(Vec::new())),
                accepted_args: 1,
            },
        );
    }
    let length = match attribute(block, &["excerptLength"]) {
        None | Some(Value::Null) => 55,
        Some(value) => value.to_int(),
    };
    // block_core_post_excerpt_excerpt_length at PHP_INT_MAX while the
    // excerpt is retrieved.
    ctx.hooks().add(
        "excerpt_length",
        LENGTH_CALLBACK,
        i64::MAX,
        Callback {
            function: Arc::new(|_: &mut C, _: &[Value]| Value::Int(101)),
            accepted_args: 1,
        },
    );
    let excerpt = content::get_the_excerpt(ctx, &post);
    ctx.hooks()
        .remove("excerpt_length", LENGTH_CALLBACK, i64::MAX);
    if suppress_more {
        ctx.hooks().remove("excerpt_more", MORE_CALLBACK, 10);
    }
    let excerpt = wprs_formatting::chars::wp_trim_words(ctx, &excerpt?, length, None)
        .map_err(|e| ThemeError::Unsupported(format!("wp_trim_words: {e:?}")))?;
    let mut classes: Vec<Vec<u8>> = Vec::new();
    match attribute(block, &["textAlign"]) {
        None | Some(Value::Null) => {}
        Some(Value::String(align)) => {
            classes.push([b"has-text-align-".as_slice(), align].concat());
        }
        Some(_) => return Err(ThemeError::Unsupported("non-string textAlign".into())),
    }
    if attribute(block, &["style", "elements", "link", "color", "text"]).is_some() {
        classes.push(b"has-link-color".to_vec());
    }
    let attributes = wrapper(ctx, block, &classes.join(&b' '))?;
    let show_more_on_new_line = attribute(block, &["showMoreOnNewLine"])
        .is_none_or(|v| matches!(v, Value::Null) || v.to_bool());
    let mut html = [
        b"<p class=\"wp-block-post-excerpt__excerpt\">".as_slice(),
        &excerpt,
    ]
    .concat();
    if show_more_on_new_line && !more_text.is_empty() {
        html.extend(b"</p><p class=\"wp-block-post-excerpt__more-text\">");
        html.extend(&more_text);
        html.extend(b"</p>");
    } else {
        html.push(b' ');
        html.extend(&more_text);
        html.extend(b"</p>");
    }
    Ok(crate::blocks::wrap("div", &attributes, &html))
}

/// The dynamic blocks this module renders (their render_callback).
pub(crate) fn renderers<C: crate::ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    use crate::blocks::Renderer;
    vec![Renderer::new(b"core/post-excerpt", |ctx, block, _| {
        render(ctx, block)
    })]
}
