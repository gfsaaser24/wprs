//! block-template.php::get_the_block_template_html and the pieces of
//! template-canvas.php built from it.
use crate::{ThemeContext, ThemeError};
use wprs_query::wp_query::WpQuery;

fn unsupported<T>(part: &str) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

fn pcre(error: impl std::fmt::Debug) -> ThemeError {
    ThemeError::Unsupported(format!("regular expression failure: {error:?}"))
}

/// WP_Embed::autoembed: refuses content with URLs it would turn into embeds.
fn autoembed(content: &[u8]) -> Result<(), ThemeError> {
    use wprs_php::pcre::preg_match;
    if preg_match(b"#(^|\\s|>)https?://#i", content)
        .map_err(pcre)?
        .is_none()
    {
        return Ok(());
    }
    // Line breaks inside HTML tags are placeholders while matching.
    let mut flattened = Vec::with_capacity(content.len());
    let mut in_tag = false;
    for &byte in content {
        match byte {
            b'<' => in_tag = true,
            b'>' => in_tag = false,
            _ => {}
        }
        if in_tag && byte == b'\n' {
            flattened.extend_from_slice(b"<!-- wp-line-break -->");
        } else {
            flattened.push(byte);
        }
    }
    if preg_match(b"|^(\\s*)(https?://[^\\s<>\"]+)(\\s*)$|im", &flattened)
        .map_err(pcre)?
        .is_some()
        || preg_match(
            b"|(<p(?: [^>]*)?>\\s*)(https?://[^\\s<>\"]+)(\\s*<\\/p>)|i",
            &flattened,
        )
        .map_err(pcre)?
        .is_some()
    {
        return unsupported("oEmbed autoembeds in block templates");
    }
    Ok(())
}

/// _block_template_add_skip_link.
fn add_skip_link<C: ThemeContext>(ctx: &mut C, html: Vec<u8>) -> Result<Vec<u8>, ThemeError> {
    use wprs_html::tag_processor::{Attribute, AttributeValue, Query, TagProcessor};
    // The skip link is inserted at the start of the wp-site-blocks DIV tag.
    let insertion = html
        .windows(10)
        .position(|w| w.eq_ignore_ascii_case(b"<div class"))
        .unwrap_or(0);
    let mut processor = TagProcessor::new(html);
    let site = Query {
        tag_name: Some(b"DIV".to_vec()),
        class_name: Some(b"wp-site-blocks".to_vec()),
        match_offset: 1,
        visit_closers: false,
    };
    if !processor.next_tag(Some(&site)) {
        return Ok(processor.get_updated_html());
    }
    let main = Query {
        tag_name: Some(b"MAIN".to_vec()),
        class_name: None,
        match_offset: 1,
        visit_closers: false,
    };
    if !processor.next_tag(Some(&main)) {
        return Ok(processor.get_updated_html());
    }
    let id = match processor.get_attribute(b"id") {
        Some(Attribute::Value(id)) if !id.is_empty() => id,
        _ => {
            processor.set_attribute(
                b"id",
                AttributeValue::Text(b"wp--skip-link--target".to_vec()),
            );
            b"wp--skip-link--target".to_vec()
        }
    };
    let updated = processor.get_updated_html();
    let href = wprs_feeds::content::esc_url(ctx, &[b"#".as_slice(), &id].concat())?;
    let skip_text = wprs_feeds::i18n::translate(ctx, "Skip to content")?;
    let link = [
        b"<a class=\"skip-link screen-reader-text\" id=\"wp-skip-link\" href=\"".as_slice(),
        &href,
        b"\">",
        skip_text.as_bytes(),
        b"</a>",
    ]
    .concat();
    if !updated[insertion..].starts_with(b"<div class=\"wp-site-blocks\">") {
        return unsupported("skip link insertion point");
    }
    let mut out = Vec::with_capacity(updated.len() + link.len());
    out.extend_from_slice(&updated[..insertion]);
    out.extend_from_slice(&link);
    out.extend_from_slice(&updated[insertion..]);
    Ok(out)
}

/// get_the_block_template_html for the resolved block template.
pub fn template_html<C: ThemeContext>(ctx: &mut C, main: &WpQuery) -> Result<Vec<u8>, ThemeError> {
    let template = crate::template::select_cached(ctx, main)?;
    ctx.theme_state().template_id = template.id;
    let content = template.content.into_bytes();
    if content.is_empty() {
        return unsupported("requests without a matching block template");
    }
    if content.windows(6).any(|w| w == b"[embed") {
        return unsupported("embed shortcodes in block templates");
    }
    autoembed(&content)?;
    let content = wprs_formatting::autop::shortcode_unautop(ctx, &content).map_err(pcre)?;
    let content = if wprs_feeds::content::has_registered_shortcodes(ctx, &content)? {
        if ctx.has_plugin_shortcodes() {
            let mut state = std::mem::take(&mut ctx.feed_state().shortcodes);
            let res = wprs_feeds::content::shortcodes::do_shortcode_with_state(
                ctx, &content, false, &mut state,
            );
            ctx.feed_state().shortcodes = state;
            res?
        } else {
            return unsupported("shortcodes in block templates");
        }
    } else {
        content
    };
    // The singular-template loop only sets the loop state; blocks read the
    // global post, which is already the queried post. the_post() enters the
    // main loop and the final have_posts() leaves it.
    let singular_loop = main.flags.is_singular && main.post_count == 1;
    if singular_loop {
        ctx.feed_state().media.in_the_loop = true;
    }
    let rendered = wprs_blocks::render::do_blocks(ctx, &content)
        .map_err(|e| ThemeError::Unsupported(e.to_string()));
    if singular_loop {
        ctx.feed_state().media.in_the_loop = false;
    }
    let (content, _) = rendered?;
    let content = wprs_formatting::texturize::wptexturize(ctx, &content).map_err(pcre)?;
    let content = wprs_formatting::smilies::convert_smilies(ctx, &content).map_err(pcre)?;
    let content = wprs_feeds::media::wp_filter_content_tags(ctx, &content, Some(b"template"))?;
    let content = wprs_feeds::content::replace(&content, b"]]>", b"]]&gt;");
    let html = [
        b"<div class=\"wp-site-blocks\">".as_slice(),
        &content,
        b"</div>",
    ]
    .concat();
    add_skip_link(ctx, html)
}
