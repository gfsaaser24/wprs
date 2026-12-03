//! blocks/image.php: block_core_image_render_lightbox (the
//! `render_block_core/image` filter at priority 15) and
//! block_core_image_print_lightbox_overlay (wp_footer).
use crate::interactivity::{config_merge, state_merge};
use crate::{ThemeContext, ThemeError};
use serde_json::{Map, Value as J, json};
use wprs_blocks::Block;
use wprs_html::tag_processor::{Attribute, AttributeValue, Query, TagProcessor};
use wprs_php::{Key, Value};

/// The heredoc of block_core_image_print_lightbox_overlay, verbatim.
const OVERLAY: &str = include_str!("../lightbox_overlay.html");

fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

fn tag(name: &[u8]) -> Query {
    Query {
        tag_name: Some(name.to_vec()),
        ..Query::default()
    }
}

/// An attribute read as PHP sees it: null, true, or the decoded string.
fn attribute_json(value: Option<Attribute>) -> Result<J, ThemeError> {
    Ok(match value {
        None => J::Null,
        Some(Attribute::True) => J::Bool(true),
        Some(Attribute::Value(v)) => J::String(
            String::from_utf8(v)
                .map_err(|_| ThemeError::Unsupported("non-UTF-8 image attributes".into()))?,
        ),
    })
}

/// PHP's uniqid(): eight hex digits of seconds and five of microseconds,
/// unique within the request.
fn uniqid<C: ThemeContext>(ctx: &mut C) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let mut micros = now.as_micros() as u64;
    let last = &mut ctx.theme_state().last_uniqid;
    if micros <= *last {
        micros = *last + 1;
    }
    *last = micros;
    format!("{:08x}{:05x}", micros / 1_000_000, micros % 1_000_000)
}

fn php_value_json(value: &Value) -> Result<J, ThemeError> {
    Ok(match value {
        Value::Null => J::Null,
        Value::Bool(b) => J::Bool(*b),
        Value::Int(i) => J::from(*i),
        Value::String(s) => J::String(
            String::from_utf8(s.clone())
                .map_err(|_| ThemeError::Unsupported("non-UTF-8 image metadata".into()))?,
        ),
        _ => return unsupported("non-scalar image lightbox values"),
    })
}

/// block_core_image_render_lightbox, when the image's render callback left
/// the filter registered. `context` is the block's available context.
pub fn render<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
    content: &[u8],
    context: &wprs_php::PhpArray,
) -> Result<Vec<u8>, ThemeError> {
    if !ctx.theme_state().lightbox_filter {
        return Ok(content.to_vec());
    }
    crate::comments::require_unhooked(
        ctx,
        &[
            "wp_get_attachment_url",
            "wp_get_attachment_metadata",
            "image_downsize",
        ],
    )?;
    let mut p = TagProcessor::new(content);
    if p.next_tag(Some(&tag(b"figure"))) {
        p.set_bookmark(b"figure");
    }
    if !p.next_tag(Some(&tag(b"img"))) {
        return Ok(content.to_vec());
    }
    let alt = attribute_json(p.get_attribute(b"alt"))?;
    let mut uploaded_src = attribute_json(p.get_attribute(b"src"))?;
    let img_class_names = attribute_json(p.get_attribute(b"class"))?;
    let img_styles = attribute_json(p.get_attribute(b"style"))?;
    let mut width = J::String("none".into());
    let mut height = J::String("none".into());
    let mut srcset = J::Bool(false);
    config_merge(
        ctx,
        "core/image",
        json!({
            "defaultAriaLabel": "Enlarged image",
            "closeButtonText": "Close",
            "prevButtonText": "Previous",
            "nextButtonText": "Next",
        }),
    );
    let truthy = |v: &J| match v {
        J::Null | J::Bool(false) => false,
        J::String(s) => !s.is_empty() && s != "0",
        _ => true,
    };
    let custom_aria_label = if truthy(&alt) {
        match &alt {
            J::String(s) => J::String(format!("Enlarged image: {s}")),
            _ => J::String("Enlarged image: 1".into()),
        }
    } else {
        J::Null
    };
    let attrs = match &block.attrs {
        Value::Array(attrs) => attrs.clone(),
        _ => wprs_php::PhpArray::new(),
    };
    let key = |name: &str| Key::from_bytes(name.as_bytes().to_vec());
    match attrs.get(&key("id")) {
        None | Some(Value::Null) => {}
        Some(id) => {
            let id = id.to_int();
            uploaded_src = match crate::attachment::wp_get_attachment_url(ctx, id)? {
                Some(url) => php_value_json(&Value::String(url))?,
                None => J::Bool(false),
            };
            let meta = crate::attachment::wp_get_attachment_metadata(ctx, id)?;
            let dim = |name: &str| {
                meta.as_ref()
                    .and_then(|m| m.get(&key(name)))
                    .filter(|v| !matches!(v, Value::Null))
                    .cloned()
            };
            let has_dimensions = dim("width").is_some_and(|v| v.to_bool())
                && dim("height").is_some_and(|v| v.to_bool());
            // wp_get_attachment_image_srcset( $id, $size ).
            let image = if has_dimensions {
                let size = (
                    dim("width").unwrap().to_int(),
                    dim("height").unwrap().to_int(),
                );
                crate::attachment::wp_get_attachment_image_src_dims(ctx, id, size, None)?
            } else {
                crate::attachment::wp_get_attachment_image_src(ctx, id, b"large")?
            };
            if let (Some((src, w, h)), Some(meta)) = (image, meta.as_ref())
                && let Some(set) =
                    crate::attachment::calculate_srcset(ctx, (w.abs(), h.abs()), &src, meta)?
            {
                srcset = php_value_json(&Value::String(set))?;
            }
            if let Some(w) = dim("width") {
                width = php_value_json(&w)?;
            }
            if let Some(h) = dim("height") {
                height = php_value_json(&h)?;
            }
        }
    }
    p.seek(b"figure");
    let figure_class_names = attribute_json(p.get_attribute(b"class"))?;
    let figure_styles = attribute_json(p.get_attribute(b"style"))?;
    let unique = uniqid(ctx);
    let context_value = |name: &str| -> Option<Value> {
        context
            .get(&key(name))
            .filter(|v| !matches!(v, Value::Null))
            .cloned()
    };
    let gallery_id = match context_value("galleryId") {
        None => J::Null,
        Some(v) => php_value_json(&v)?,
    };
    let navigation_button_type = match context_value("navigationButtonType") {
        None => J::String("icon".into()),
        Some(v) => php_value_json(&v)?,
    };
    let scale = match attrs.get(&key("scale")) {
        None | Some(Value::Null) => J::Bool(false),
        Some(v) => php_value_json(v)?,
    };
    let mut entry = Map::new();
    for (name, value) in [
        ("uploadedSrc", uploaded_src),
        ("lightboxSrcset", srcset),
        ("figureClassNames", figure_class_names),
        ("figureStyles", figure_styles),
        ("imgClassNames", img_class_names),
        ("imgStyles", img_styles),
        ("targetWidth", width),
        ("targetHeight", height),
        ("scaleAttr", scale),
        ("alt", alt),
        ("galleryId", gallery_id),
        ("customAriaLabel", custom_aria_label),
        ("navigationButtonType", navigation_button_type),
        ("triggerButtonAriaLabel", J::String("Enlarge".into())),
    ] {
        entry.insert(name.into(), value);
    }
    let mut metadata = Map::new();
    metadata.insert(unique.clone(), J::Object(entry));
    state_merge(ctx, "core/image", json!({ "metadata": metadata }))?;

    let text = |s: &str| AttributeValue::Text(s.as_bytes().to_vec());
    p.add_class(b"wp-lightbox-container");
    p.set_attribute(b"data-wp-interactive", text("core/image"));
    // wp_json_encode( array( 'imageId' => $id ), JSON_HEX_* ): hex digits only.
    p.set_attribute(
        b"data-wp-context",
        text(&format!("{{\"imageId\":\"{unique}\"}}")),
    );
    p.set_attribute(b"data-wp-key", text(&unique));
    p.next_tag(Some(&tag(b"img")));
    for (name, value) in [
        ("data-wp-init", "callbacks.setButtonStyles"),
        ("data-wp-on--load", "callbacks.setButtonStyles"),
        ("data-wp-on-window--resize", "callbacks.setButtonStyles"),
        ("data-wp-on--pointerenter", "actions.preloadImageWithDelay"),
        ("data-wp-on--pointerdown", "actions.preloadImage"),
        ("data-wp-on--pointerleave", "actions.cancelPreload"),
        ("data-wp-on--click", "actions.showLightbox"),
        ("data-wp-class--hide", "state.isContentHidden"),
        ("data-wp-class--show", "state.isContentVisible"),
    ] {
        p.set_attribute(name.as_bytes(), text(value));
    }
    let body = p.get_updated_html();
    let button = "<button\n\t\t\tclass=\"lightbox-trigger\"\n\t\t\ttype=\"button\"\n\t\t\taria-haspopup=\"dialog\"\n\t\t\tdata-wp-bind--aria-label=\"state.thisImage.triggerButtonAriaLabel\"\n\t\t\tdata-wp-init=\"callbacks.initTriggerButton\"\n\t\t\tdata-wp-on--click=\"actions.showLightbox\"\n\t\t\tdata-wp-style--right=\"state.thisImage.buttonRight\"\n\t\t\tdata-wp-style--top=\"state.thisImage.buttonTop\"\n\t\t>\n\t\t\t<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"12\" height=\"12\" fill=\"none\" viewBox=\"0 0 12 12\">\n\t\t\t\t<path fill=\"#fff\" d=\"M2 0a2 2 0 0 0-2 2v2h1.5V2a.5.5 0 0 1 .5-.5h2V0H2Zm2 10.5H2a.5.5 0 0 1-.5-.5V8H0v2a2 2 0 0 0 2 2h2v-1.5ZM8 12v-1.5h2a.5.5 0 0 0 .5-.5V8H12v2a2 2 0 0 1-2 2H8Zm2-12a2 2 0 0 1 2 2v2h-1.5V2a.5.5 0 0 0-.5-.5H8V0h2Z\" />\n\t\t\t</svg>\n\t\t</button>";
    let mut p = TagProcessor::new(body);
    if p.next_tag(Some(&tag(b"img"))) {
        p.insert_after_current_token(button.as_bytes());
    }
    // add_action( 'wp_footer', 'block_core_image_print_lightbox_overlay' ).
    ctx.theme_state().lightbox_overlay = true;
    Ok(p.get_updated_html())
}

/// block_core_image_print_lightbox_overlay.
pub fn overlay<C: ThemeContext>(ctx: &mut C) -> Result<Vec<u8>, ThemeError> {
    let data = crate::global_styles::data(ctx)?;
    // wp_get_global_styles( array( 'color' ) ): the merged styles' colors.
    let mut color = |name: &str| -> Result<Option<Vec<u8>>, ThemeError> {
        match &data["styles"]["color"][name] {
            J::Null => Ok(None),
            J::String(s) if s.is_empty() || s == "0" => Ok(None),
            J::String(s) => {
                let value = if let Some(rest) = s.strip_prefix("var:") {
                    // The raw `var:preset|color|slug` form is stored resolved
                    // as a CSS custom property.
                    format!("var(--wp--{})", rest.replace('|', "--"))
                } else {
                    s.clone()
                };
                Ok(Some(crate::blocks::escaped(ctx, value.as_bytes())?))
            }
            _ => unsupported("non-string global styles colors"),
        }
    };
    let background = color("background")?.unwrap_or_else(|| b"#fff".to_vec());
    let close = color("text")?.unwrap_or_else(|| b"#000".to_vec());
    let lossy = |v: &[u8]| String::from_utf8_lossy(v).into_owned();
    let html = OVERLAY
        .strip_suffix('\n')
        .unwrap_or(OVERLAY)
        .replace("{$dialog_label}", "Enlarged images")
        .replace("{$close_button_color}", &lossy(&close))
        .replace("{$background_color}", &lossy(&background))
        .replace("{$close_button_text}", "Close")
        .replace("{$prev_button_text}", "Previous")
        .replace("{$next_button_text}", "Next")
        .replace(
            "{$close_button_icon}",
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" width=\"20\" height=\"20\" aria-hidden=\"true\" focusable=\"false\"><path d=\"m13.06 12 6.47-6.47-1.06-1.06L12 10.94 5.53 4.47 4.47 5.53 10.94 12l-6.47 6.47 1.06 1.06L12 13.06l6.47 6.47 1.06-1.06L13.06 12Z\"></path></svg>",
        )
        .replace(
            "{$prev_button_icon}",
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" width=\"28\" height=\"28\" aria-hidden=\"true\" focusable=\"false\"><path d=\"M14.6 7l-1.2-1L8 12l5.4 6 1.2-1-4.6-5z\"></path></svg>",
        )
        .replace(
            "{$next_button_icon}",
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" width=\"28\" height=\"28\" aria-hidden=\"true\" focusable=\"false\"><path d=\"M10.6 6L9.4 7l4.6 5-4.6 5 1.2 1 5.4-6z\"></path></svg>",
        );
    Ok(html.into_bytes())
}
