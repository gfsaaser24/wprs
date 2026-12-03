//! core/navigation-link: wp-includes/blocks/navigation-link.php.

use crate::blocks::{boolean, escaped, string, wrapper};
use crate::{ThemeContext, ThemeError};
use wprs_blocks::Block;
use wprs_feeds::content;
use wprs_php::Value;

fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

/// The dynamic blocks this module renders (their render_callback).
pub(crate) fn renderers<C: ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    vec![crate::blocks::Renderer::new(
        b"core/navigation-link",
        |ctx, block, _| render(ctx, block),
    )]
}

/// render_block_core_navigation_link.
pub(crate) fn render<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<Vec<u8>, ThemeError> {
    if !crate::navigation_items::should_render(ctx, block)? {
        return Ok(Vec::new());
    }
    let Some(label) = string(block, "label").filter(|label| !label.is_empty() && label != b"0")
    else {
        return Ok(Vec::new());
    };
    // The callback renders its inner blocks first (inter-block text is
    // dropped) to see whether any item will display.
    let mut inner_html = Vec::new();
    for child in &block.inner_blocks {
        inner_html.extend(
            wprs_blocks::render::render(ctx, child)
                .map_err(|error| ThemeError::Unsupported(error.to_string()))?,
        );
    }
    let trimmed = wprs_php::functions::trim_default(&inner_html);
    let has_submenu = !trimmed.is_empty() && trimmed != b"0";
    // wp_kses_post( $attributes['label'] ).
    let label = crate::classic::general::wp_kses_post(ctx, &label)?;
    let is_active = crate::navigation_items::is_active(ctx, block)?;
    let mut classes = b"wp-block-navigation-item".to_vec();
    if has_submenu {
        classes.extend(b" has-child");
    }
    if is_active {
        classes.extend(b" current-menu-item");
    }
    let attrs = wrapper(ctx, block, &classes)?;
    let mut html = [
        b"<li ".as_slice(),
        &attrs,
        b"><a class=\"wp-block-navigation-item__content\" ",
    ]
    .concat();
    if let Some(url) = string(block, "url") {
        let url = maybe_urldecode(ctx, url)?;
        html.extend([b" href=\"".as_slice(), &content::esc_url(ctx, &url)?, b"\""].concat());
    }
    if is_active {
        html.extend(b" aria-current=\"page\"");
    }
    if boolean(block, "opensInNewTab", false) {
        html.extend(b" target=\"_blank\"  ");
    }
    if let Some(rel) = string(block, "rel") {
        html.extend([b" rel=\"".as_slice(), &escaped(ctx, &rel)?, b"\""].concat());
    } else if boolean(block, "nofollow", false) {
        html.extend(b" rel=\"nofollow\"");
    }
    if let Some(title) = string(block, "title") {
        html.extend([b" title=\"".as_slice(), &escaped(ctx, &title)?, b"\""].concat());
    }
    html.extend(
        [
            b"><span class=\"wp-block-navigation-item__label\">".as_slice(),
            &label,
            b"</span>",
        ]
        .concat(),
    );
    if let Some(description) =
        string(block, "description").filter(|value| !value.is_empty() && value != b"0")
    {
        let description = crate::classic::general::wp_kses_post(ctx, &description)?;
        html.extend(
            [
                b"<span class=\"wp-block-navigation-item__description\">".as_slice(),
                &description,
                b"</span>",
            ]
            .concat(),
        );
    }
    html.extend(b"</a>");
    if has_submenu {
        if crate::navigation_items::context(ctx, "showSubmenuIcon")
            .is_some_and(|value| value.to_bool())
        {
            html.extend(b"<span class=\"wp-block-navigation__submenu-icon\">");
            html.extend(crate::navigation::SUBMENU_ICON);
            html.extend(b"</span>");
        }
        html.extend(b"<ul class=\"wp-block-navigation__submenu-container\">");
        html.extend(&inner_html);
        html.extend(b"</ul>");
    }
    html.extend(b"</li>");
    Ok(html)
}

/// block_core_navigation_link_maybe_urldecode: a URL whose string query values
/// contain percent-encoded octets is rawurldecoded as a whole.
pub(crate) fn maybe_urldecode<C: ThemeContext>(
    ctx: &mut C,
    url: Vec<u8>,
) -> Result<Vec<u8>, ThemeError> {
    // PHP rawurldecode: only valid `%XX` octets decode.
    fn rawurldecode(text: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(text.len());
        let mut i = 0;
        while i < text.len() {
            if text[i] == b'%'
                && text.get(i + 1).is_some_and(u8::is_ascii_hexdigit)
                && text.get(i + 2).is_some_and(u8::is_ascii_hexdigit)
                && let Ok(byte) = u8::from_str_radix(
                    std::str::from_utf8(&text[i + 1..i + 3]).expect("hex digits"),
                    16,
                )
            {
                out.push(byte);
                i += 3;
                continue;
            }
            out.push(text[i]);
            i += 1;
        }
        out
    }
    // parse_url( $url, PHP_URL_QUERY ): null (an empty argument list) when absent.
    let Value::String(query) = wprs_formatting::url_parse::wp_parse_url(&url, 6) else {
        return Ok(url);
    };
    if ctx.hooks().has("wp_parse_str", None, None).to_bool() {
        return unsupported("wp_parse_str filter callbacks");
    }
    let params = wprs_php::functions::parse_str_arrays(&query);
    let encoded = params.iter().any(|(_, value)| match value {
        Value::String(text) => !text.is_empty() && rawurldecode(text) != *text,
        _ => false,
    });
    Ok(if encoded { rawurldecode(&url) } else { url })
}
