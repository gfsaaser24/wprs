//! blocks/media-text.php::render_block_core_media_text.
//!
//! The saved markup passes through unless `useFeaturedImage` is set; then the
//! global post's featured image is inserted into the media figure.
use crate::widgets::{attributes, get, key, require_unhooked, unsupported};
use crate::{ThemeContext, ThemeError};
use wprs_blocks::Block;
use wprs_feeds::content;
use wprs_hooks::apply_filters;
use wprs_html::tag_processor::{AttributeValue, Query, TagProcessor};
use wprs_php::Value;
use wprs_query::wp_query::post_id;

fn query(tag: &[u8], class: &[u8]) -> Query {
    Query {
        tag_name: Some(tag.to_vec()),
        class_name: Some(class.to_vec()),
        match_offset: 1,
        visit_closers: false,
    }
}

/// `round( $value * 100 )` concatenated as a PHP float.
pub(crate) fn percent(value: Option<&Value>) -> Result<String, ThemeError> {
    let number = match value.map(|v| v.numeric_value()) {
        None => 0.0,
        Some(Some(Value::Int(i))) => i as f64,
        Some(Some(Value::Float(f))) => f,
        Some(_) if matches!(value, Some(Value::Null)) => 0.0,
        _ => return unsupported("non-numeric media-text focal point"),
    };
    let rounded = (number * 100.0).round();
    if !rounded.is_finite() || rounded.abs() >= 1e15 {
        return unsupported("media-text focal point float formatting");
    }
    if rounded == 0.0 && rounded.is_sign_negative() {
        return Ok("-0".into());
    }
    Ok(format!("{}", rounded as i64))
}

/// get_post_thumbnail_id() of the global post.
pub(crate) fn thumbnail_id<C: ThemeContext>(
    ctx: &mut C,
    post: &wprs_query::Row,
) -> Result<i64, ThemeError> {
    let id = post_id(post);
    let thumbnail = wprs_query::cache::get_meta_single(
        ctx,
        wprs_query::cache::MetaGroup::Post,
        id,
        b"_thumbnail_id",
    )?
    .map_or(0, |v| Value::String(v).to_int());
    Ok(apply_filters(
        ctx,
        "post_thumbnail_id",
        Value::Int(thumbnail),
        &[content::post_value(post)],
    )
    .to_int())
}

pub fn render<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
    content: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    let attrs = attributes(block)?;
    if get(&attrs, "useFeaturedImage") == Value::Bool(false) {
        return Ok(content.to_vec());
    }
    require_unhooked(ctx, &["post_thumbnail_url", "get_post_metadata"])?;
    // get_the_post_thumbnail_url(): false without a global post or thumbnail.
    let Some(post) = ctx.feed_state().post.clone() else {
        return Ok(content.to_vec());
    };
    let thumbnail = thumbnail_id(ctx, &post)?;
    if thumbnail == 0 {
        return Ok(content.to_vec());
    }
    let Some((url, _, _)) =
        crate::attachment::wp_get_attachment_image_src(ctx, thumbnail, b"post-thumbnail")?
    else {
        return Ok(content.to_vec());
    };
    if !Value::String(url.clone()).to_bool() {
        return Ok(content.to_vec());
    }
    let right = matches!(get(&attrs, "mediaPosition"), Value::String(s) if s == b"right");
    let image_fill = get(&attrs, "imageFill").to_bool();
    let focal_point = match attrs.get(&key("focalPoint")) {
        Some(Value::Null) | None => "50% 50%".to_string(),
        Some(Value::Array(point)) => format!(
            "{}% {}%",
            percent(point.get(&key("x")))?,
            percent(point.get(&key("y")))?
        ),
        Some(_) => return unsupported("non-array media-text focal point"),
    };
    ctx.theme_state().unique_id += 1;
    let unique_id = format!("wp-block-media-text__media-{}", ctx.theme_state().unique_id);

    let mut tags = TagProcessor::new(content.to_vec());
    while tags.next_tag(Some(&query(b"div", b"wp-block-media-text"))) {
        if image_fill {
            tags.remove_class(b"is-image-fill");
            tags.add_class(b"is-image-fill-element");
        }
    }
    let content = tags.get_updated_html();

    let figure = query(b"figure", b"wp-block-media-text__media");
    let mut tags = TagProcessor::new(content);
    if right {
        while tags.next_tag(Some(&figure)) {
            tags.set_bookmark(b"last_figure");
        }
        if tags.has_bookmark(b"last_figure") {
            tags.seek(b"last_figure");
            tags.set_attribute(b"id", AttributeValue::Text(unique_id.clone().into_bytes()));
        }
    } else if tags.next_tag(Some(&figure)) {
        tags.set_attribute(b"id", AttributeValue::Text(unique_id.clone().into_bytes()));
    }
    let content = tags.get_updated_html();

    let size = match attrs.get(&key("mediaSizeSlug")) {
        Some(Value::Null) | None => b"full".to_vec(),
        Some(value) => crate::widgets::strval(value)?,
    };
    // The unique ID is [a-z_-] and digits; preg_quote escapes only `-`.
    let pattern = format!(
        "/(<figure\\s+id=\"{}\"\\s+class=\"wp-block-media-text__media\"\\s*>)/",
        unique_id.replace('-', "\\-")
    );
    let (content, _) = wprs_php::pcre::preg_replace(
        pattern.as_bytes(),
        b"$1<img class=\"wp-block-media-text__featured_image\">",
        &content,
        None,
    )
    .map_err(|e| ThemeError::Unsupported(format!("preg_replace: {e:?}")))?;

    let mut tags = TagProcessor::new(content.clone());
    // next_tag() has no `id` query key: this is the first figure.
    let first_figure = Query {
        tag_name: Some(b"figure".to_vec()),
        class_name: None,
        match_offset: 1,
        visit_closers: false,
    };
    if !tags.next_tag(Some(&first_figure)) {
        return Ok(content);
    }
    tags.remove_attribute(b"id");
    if !tags.next_tag(Some(&query(b"img", b"wp-block-media-text__featured_image"))) {
        return Ok(content);
    }
    let escaped = content::esc_url(ctx, &url)?;
    let twice = content::esc_url(ctx, &escaped)?;
    let mut uri = |_: &[u8]| twice.clone();
    tags.set_attribute_with(b"src", AttributeValue::Text(escaped), Some(&mut uri));
    let class = format!("wp-image-{thumbnail} size-").into_bytes();
    tags.set_attribute(b"class", AttributeValue::Text([class, size].concat()));
    let alt = wprs_query::cache::get_meta_single(
        ctx,
        wprs_query::cache::MetaGroup::Post,
        thumbnail,
        b"_wp_attachment_image_alt",
    )?
    .unwrap_or_default();
    let alt = wprs_php::tags::strip_tags(&alt);
    tags.set_attribute(
        b"alt",
        AttributeValue::Text(wprs_formatting::protocols::trim(&alt).to_vec()),
    );
    if image_fill {
        tags.set_attribute(
            b"style",
            AttributeValue::Text(format!("object-position:{focal_point};").into_bytes()),
        );
    }
    Ok(tags.get_updated_html())
}

/// The dynamic blocks this module renders (their render_callback).
pub(crate) fn renderers<C: crate::ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    use crate::blocks::Renderer;
    vec![Renderer::new(b"core/media-text", render)]
}
