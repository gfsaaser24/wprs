//! Server-side rendering of `core/post-featured-image`
//! (`wp-includes/blocks/post-featured-image.php`).
use crate::blocks::{attribute, escaped, string, wrap, wrapper};
use crate::{ThemeContext, ThemeError};
use wprs_blocks::Block;
use wprs_feeds::content;
use wprs_hooks::apply_filters;
use wprs_html::tag_processor::{Attribute, AttributeValue, Query, TagProcessor};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::wp_query::post_id;

pub(crate) fn renderers<C: ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    vec![crate::blocks::Renderer::new(
        b"core/post-featured-image",
        render,
    )]
}

fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

/// Boolean attribute after `WP_Block_Type::prepare_attributes_for_render()`:
/// `rest_is_boolean()` accepts bools, `0`/`1`, and `"0"`/`"1"`/`"true"`/`"false"`
/// (case-insensitive) without coercing them, while invalid or missing values
/// fall back to the `block.json` default; PHP then evaluates truthiness.
fn bool_attr(block: &Block, name: &str, default: bool) -> bool {
    match attribute(block, &[name]) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Int(0)) => false,
        Some(Value::Int(1)) => true,
        Some(Value::String(s)) if s == b"0" => false,
        Some(Value::String(s))
            if s == b"1" || s.eq_ignore_ascii_case(b"true") || s.eq_ignore_ascii_case(b"false") =>
        {
            true
        }
        _ => default,
    }
}

/// PHP `rtrim( $existing_style, ';' )`: strips trailing `;` bytes only.
fn trim_end_semicolons(mut style: &[u8]) -> &[u8] {
    while let Some(rest) = style.strip_suffix(b";") {
        style = rest;
    }
    style
}

/// `render_block_core_post_featured_image()` fallback when
/// `useFirstImageFromPost` is enabled and no post thumbnail was rendered.
fn first_image_from_post<C: ThemeContext>(
    ctx: &mut C,
    post_content: &[u8],
    style: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    let mut processor = TagProcessor::new(post_content);
    let img = Query {
        tag_name: Some(b"IMG".to_vec()),
        class_name: None,
        match_offset: 1,
        visit_closers: false,
    };
    if !processor.next_tag(Some(&img)) {
        return Ok(Vec::new());
    }
    let mut tag_html = TagProcessor::new(b"<img>".to_vec());
    tag_html.next_tag(None);
    for name in processor
        .get_attribute_names_with_prefix(b"")
        .unwrap_or_default()
    {
        let value = match processor.get_attribute(&name) {
            Some(Attribute::True) => AttributeValue::Bool(true),
            Some(Attribute::Value(v)) => AttributeValue::Text(v),
            None => AttributeValue::Bool(false),
        };
        wprs_formatting::html_api::set_attribute(ctx, &mut tag_html, &name, value).map_err(
            |error| ThemeError::Unsupported(format!("HTML attribute escaping: {error:?}")),
        )?;
    }
    if !style.is_empty() && style != b"0" {
        let combined = match tag_html.get_attribute(b"style") {
            Some(Attribute::Value(existing)) if !existing.is_empty() => {
                [trim_end_semicolons(&existing), b";", style].concat()
            }
            _ => style.to_vec(),
        };
        wprs_formatting::html_api::set_attribute(
            ctx,
            &mut tag_html,
            b"style",
            AttributeValue::Text(combined),
        )
        .map_err(|error| ThemeError::Unsupported(format!("HTML attribute escaping: {error:?}")))?;
    }
    Ok(tag_html.get_updated_html())
}

/// `post-featured-image.php::render_block_core_post_featured_image()`.
fn render<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
    _inner: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    let Some(post) = ctx.feed_state().post.clone() else {
        return Ok(Vec::new());
    };
    let use_first = bool_attr(block, "useFirstImageFromPost", false);
    let pid = post_id(&post);
    let id = wprs_query::cache::get_meta_single(
        ctx,
        wprs_query::cache::MetaGroup::Post,
        pid,
        b"_thumbnail_id",
    )?
    .map_or(0, |value| Value::String(value).to_int());
    let id = apply_filters(
        ctx,
        "post_thumbnail_id",
        Value::Int(id),
        &[content::post_value(&post)],
    )
    .to_int();
    // Without a thumbnail or first-image fallback, get_the_post_thumbnail() is
    // '' and the block renders nothing, whatever its size and overlay settings.
    if !use_first && id == 0 && !ctx.hooks().has("post_thumbnail_html", None, None).to_bool() {
        return Ok(Vec::new());
    }
    let border = border_attributes(ctx, block)?;
    let overlay = overlay_markup(ctx, block)?;
    let size = string(block, "sizeSlug").unwrap_or_else(|| b"post-thumbnail".to_vec());
    let is_link = bool_attr(block, "isLink", false);
    let mut attr: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    if !border.classnames.is_empty() {
        attr.push((b"class".to_vec(), border.classnames.clone()));
    }
    if is_link {
        let title = content::get_the_title(ctx, &post)?;
        let title = wprs_php::tags::strip_tags(&title);
        let title = wprs_formatting::protocols::trim(&title).to_vec();
        let alt = if title.is_empty() || title == b"0" {
            format!("Untitled post {pid}").into_bytes()
        } else {
            title
        };
        attr.push((b"alt".to_vec(), alt));
    }
    let mut style = Vec::new();
    // esc_attr( safecss_filter_attr( "$property:$value" ) ) . ';'.
    let declaration =
        |ctx: &mut C, property: &[u8], value: &Value| -> Result<Vec<u8>, ThemeError> {
            let value = match value {
                Value::String(s) => s.clone(),
                Value::Int(n) => n.to_string().into_bytes(),
                _ => return unsupported("non-string featured image dimensions"),
            };
            let css = crate::style_engine::safecss(ctx, &[property, b":", &value].concat())?;
            Ok([escaped(ctx, &css)?, b";".to_vec()].concat())
        };
    let present = |name: &str| {
        attribute(block, &[name])
            .filter(|v| !matches!(v, Value::Null) && !matches!(v, Value::String(s) if s.is_empty()))
            .cloned()
    };
    if let Some(ratio) = attribute(block, &["aspectRatio"]).filter(|v| v.to_bool()) {
        if !matches!(ratio, Value::String(r) if r == b"auto") {
            let ratio = ratio.clone();
            style.extend(declaration(ctx, b"aspect-ratio", &ratio)?);
        }
        style.extend(b"width:100%;");
    }
    let (width, height) = (present("width"), present("height"));
    if let Some(height) = &height {
        style.extend(declaration(ctx, b"height", height)?);
    } else if width.is_some() {
        style.extend(b"height:auto;");
    }
    if let Some(width) = &width {
        style.extend(declaration(ctx, b"width", width)?);
    }
    let scale = attribute(block, &["scale"])
        .cloned()
        .unwrap_or_else(|| Value::String(b"cover".to_vec()));
    if scale.to_bool() {
        style.extend(declaration(ctx, b"object-fit", &scale)?);
    }
    if let Some(shadow) = attribute(block, &["style", "shadow"]).filter(|v| v.to_bool()) {
        let mut group = PhpArray::new();
        group.insert(Key::from_bytes(b"shadow".to_vec()), shadow.clone());
        let shadow =
            crate::style_engine::get_styles(ctx, &Value::Array(group), None, false, false)?;
        style.extend(shadow.css);
    }
    // $attr['style'] = empty( $attr['style'] ) ? $extra : $attr['style'] . $extra.
    let style = [border.css.clone(), style].concat();
    if !style.is_empty() {
        attr.push((b"style".to_vec(), style.clone()));
    }
    let mut image = crate::attachment::get_the_post_thumbnail(ctx, id, &size, &attr)?;
    if use_first && (image.is_empty() || image == b"0") {
        image = first_image_from_post(ctx, &content::field(&post, "post_content"), &style)?;
    }
    if image.is_empty() || image == b"0" {
        // The source returns no wrapper or asset for a missing image.
        return Ok(Vec::new());
    }
    let image = if is_link {
        let target = string(block, "linkTarget").unwrap_or_else(|| b"_self".to_vec());
        let rel = string(block, "rel").unwrap_or_default();
        let rel = if rel.is_empty() || rel == b"0" {
            Vec::new()
        } else {
            [b"rel=\"".as_slice(), &escaped(ctx, &rel)?, b"\""].concat()
        };
        let link = content::get_permalink(ctx, &post)?;
        [
            b"<a href=\"".as_slice(),
            &content::esc_url(ctx, &link)?,
            b"\" target=\"",
            &escaped(ctx, &target)?,
            b"\" ",
            &rel,
            b">",
            &image,
            &overlay,
            b"</a>",
        ]
        .concat()
    } else {
        [image, overlay].concat()
    };
    Ok(wrap("figure", &wrapper(ctx, block, b"")?, &image))
}

/// `post-featured-image.php::get_block_core_post_featured_image_border_attributes`,
/// as the style engine's ( css, classnames ).
fn border_attributes<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
) -> Result<crate::style_engine::Styles, ThemeError> {
    let key = |name: &str| Key::from_bytes(name.as_bytes().to_vec());
    // isset() and ?? treat a null value as missing.
    let set = |path: &[&str]| {
        attribute(block, path)
            .filter(|v| !matches!(v, Value::Null))
            .cloned()
    };
    let mut border = PhpArray::new();
    for name in ["radius", "style", "width"] {
        if let Some(value) = set(&["style", "border", name]) {
            border.insert(key(name), value);
        }
    }
    // prepare_attributes_for_render drops a borderColor that is not a string.
    let preset = match attribute(block, &["borderColor"]) {
        Some(Value::String(slug)) => Some(Value::String(
            [b"var:preset|color|".as_slice(), slug].concat(),
        )),
        _ => None,
    };
    border.insert(
        key("color"),
        preset.unwrap_or_else(|| set(&["style", "border", "color"]).unwrap_or(Value::Null)),
    );
    for side in ["top", "right", "bottom", "left"] {
        let mut values = PhpArray::new();
        for name in ["color", "style", "width"] {
            values.insert(
                key(name),
                set(&["style", "border", side, name]).unwrap_or(Value::Null),
            );
        }
        border.insert(key(side), Value::Array(values));
    }
    let mut styles = PhpArray::new();
    styles.insert(key("border"), Value::Array(border));
    crate::style_engine::get_styles(ctx, &Value::Array(styles), None, false, false)
}

/// `post-featured-image.php::get_block_core_post_featured_image_overlay_element_markup`.
fn overlay_markup<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<Vec<u8>, ThemeError> {
    // prepare_attributes_for_render drops values failing the registered
    // schema: dimRatio is a number, the others strings.
    let truthy = |name: &str| {
        attribute(block, &[name])
            .filter(|v| v.to_bool())
            .filter(|v| match name {
                // rest_validate_value_from_schema: is_numeric(); the value is kept as is.
                "dimRatio" => v.numeric_value().is_some(),
                _ => matches!(v, Value::String(_)),
            })
            .cloned()
    };
    let Some(dim) = truthy("dimRatio") else {
        return Ok(Vec::new());
    };
    let (gradient, custom_gradient) = (truthy("gradient"), truthy("customGradient"));
    let (overlay, custom_overlay) = (truthy("overlayColor"), truthy("customOverlayColor"));
    let text = crate::style_engine::php_string;
    let mut classes: Vec<Vec<u8>> = vec![b"wp-block-post-featured-image__overlay".to_vec()];
    let mut styles: Vec<Vec<u8>> = Vec::new();
    let border = border_attributes(ctx, block)?;
    if !border.classnames.is_empty() {
        classes.push(border.classnames);
    }
    if !border.css.is_empty() {
        styles.push(border.css);
    }
    classes.push(b"has-background-dim".to_vec());
    classes.push([b"has-background-dim-".as_slice(), &text(&dim)?].concat());
    if let Some(color) = &overlay {
        classes.push([b"has-".as_slice(), &text(color)?, b"-background-color"].concat());
    }
    if gradient.is_some() || custom_gradient.is_some() {
        classes.push(b"has-background-gradient".to_vec());
    }
    if let Some(gradient) = &gradient {
        classes.push(
            [
                b"has-".as_slice(),
                &text(gradient)?,
                b"-gradient-background",
            ]
            .concat(),
        );
    }
    if let Some(gradient) = &custom_gradient {
        styles.push([b"background-image: ".as_slice(), &text(gradient)?, b";"].concat());
    }
    if let Some(color) = &custom_overlay {
        styles.push([b"background-color: ".as_slice(), &text(color)?, b";"].concat());
    }
    let class = escaped(ctx, &classes.join(&b' '))?;
    let style = crate::style_engine::safecss(ctx, &styles.join(&b' '))?;
    let style = escaped(ctx, &style)?;
    Ok([
        b"<span class=\"".as_slice(),
        &class,
        b"\" style=\"",
        &style,
        b"\" aria-hidden=\"true\"></span>",
    ]
    .concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trim_end_semicolons_matches_php_rtrim() {
        assert_eq!(trim_end_semicolons(b"color:red;;;"), b"color:red");
        assert_eq!(trim_end_semicolons(b"color:red; "), b"color:red; ");
        assert_eq!(trim_end_semicolons(b";;;"), b"");
        assert_eq!(trim_end_semicolons(b"0"), b"0");
    }

    #[test]
    fn bool_attr_matches_rest_is_boolean_truthiness() {
        let parse = |json: &str| {
            let markup = format!("<!-- wp:post-featured-image {json} /-->");
            wprs_blocks::Parser::new(markup.as_bytes())
                .parse()
                .into_iter()
                .next()
                .unwrap()
        };
        assert!(bool_attr(
            &parse(r#"{"useFirstImageFromPost":true}"#),
            "useFirstImageFromPost",
            false
        ));
        assert!(!bool_attr(
            &parse(r#"{"useFirstImageFromPost":false}"#),
            "useFirstImageFromPost",
            true
        ));
        assert!(bool_attr(
            &parse(r#"{"useFirstImageFromPost":1}"#),
            "useFirstImageFromPost",
            false
        ));
        assert!(!bool_attr(
            &parse(r#"{"useFirstImageFromPost":0}"#),
            "useFirstImageFromPost",
            true
        ));
        assert!(bool_attr(
            &parse(r#"{"useFirstImageFromPost":"false"}"#),
            "useFirstImageFromPost",
            false
        ));
        assert!(!bool_attr(
            &parse(r#"{"useFirstImageFromPost":"invalid"}"#),
            "useFirstImageFromPost",
            false
        ));
    }
}
