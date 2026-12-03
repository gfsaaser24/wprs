//! blocks/navigation-overlay-close.php and blocks/icon.php (the empty-icon
//! branch; wp_get_icon's icon registry is not ported and refuses).
use crate::blocks::wrapper;
use crate::widgets::{attributes, get, unsupported};
use crate::{ThemeContext, ThemeError};
use wprs_blocks::Block;
use wprs_php::Value;

const CLOSE_ICON: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" width=\"24\" height=\"24\" aria-hidden=\"true\" focusable=\"false\"><path d=\"M13 11.8l6.1-6.3-1.1-1-6.1 6.2-6.1-6.2-1.1 1 6.1 6.3-6.5 6.7 1.1 1 6.5-6.6 6.5 6.6 1.1-1z\" /></svg>";

/// render_block_core_navigation_overlay_close.
pub fn close<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<Vec<u8>, ThemeError> {
    let attrs = attributes(block)?;
    let close_label = wprs_feeds::i18n::translate(ctx, "Close")?;
    let text = get(&attrs, "text");
    let text = if text.to_bool() {
        crate::widgets::strval(&text)?
    } else {
        close_label.as_bytes().to_vec()
    };
    let mode = get(&attrs, "displayMode");
    let mode = if mode.to_bool() {
        crate::widgets::strval(&mode)?
    } else {
        b"icon".to_vec()
    };
    let show_icon = mode == b"both" || mode == b"icon";
    let show_text = mode == b"both" || mode == b"text";
    let mut button = Vec::new();
    if show_icon {
        button.extend(CLOSE_ICON);
    }
    if show_text {
        let text = crate::classic::general::wp_kses_post(ctx, &text)?;
        button.extend(b"<span class=\"wp-block-navigation-overlay-close__text\">");
        button.extend(&text);
        button.extend(b"</span>");
    }
    let wrapper = wrapper(ctx, block, b"")?;
    let aria = if show_text {
        Vec::new()
    } else {
        let esc_close = crate::blocks::escaped(ctx, close_label.as_bytes())?;
        [b"aria-label=\"".as_slice(), &esc_close, b"\""].concat()
    };
    Ok([
        b"<button ".as_slice(),
        &wrapper,
        b" type=\"button\" ",
        &aria,
        b" >",
        &button,
        b"</button>",
    ]
    .concat())
}

/// render_block_core_icon.
pub fn icon<C: ThemeContext>(_ctx: &mut C, block: &Block) -> Result<Vec<u8>, ThemeError> {
    match crate::blocks::attribute(block, &["icon"]) {
        None => Ok(Vec::new()),
        Some(value) if !value.to_bool() || matches!(value, Value::Null) => Ok(Vec::new()),
        Some(_) => unsupported("icon block icons (wp_get_icon)"),
    }
}

/// The dynamic blocks this module renders (their render_callback).
pub(crate) fn renderers<C: crate::ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    use crate::blocks::Renderer;
    vec![
        Renderer::new(b"core/navigation-overlay-close", |ctx, block, _| {
            close(ctx, block)
        }),
        Renderer::new(b"core/icon", |ctx, block, _| icon(ctx, block)),
    ]
}
