//! Rust dynamic callbacks used by block-theme templates. Returned markup still
//! passes through WP_Block's normal render filters and asset enqueue/dequeue.
use crate::{ThemeContext, ThemeError};
use wprs_blocks::{Block, registry};
use wprs_feeds::content;
use wprs_hooks::apply_filters;
use wprs_php::Value;
use wprs_query::wp_query::post_id;

mod renderers;
pub(crate) use renderers::Renderer;
pub use renderers::names as renderer_names;

fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}
pub(crate) fn attribute<'a>(block: &'a Block, path: &[&str]) -> Option<&'a Value> {
    let Value::Array(attrs) = &block.attrs else {
        return None;
    };
    registry::array_get(attrs, path)
}
pub(crate) fn string(block: &Block, name: &str) -> Option<Vec<u8>> {
    match attribute(block, &[name]) {
        Some(Value::String(s)) => Some(s.clone()),
        _ => None,
    }
}
pub(crate) fn boolean(block: &Block, name: &str, default: bool) -> bool {
    match attribute(block, &[name]) {
        Some(Value::Bool(b)) => *b,
        _ => default,
    }
}
fn tag(block: &Block, default: i64) -> String {
    let n = match attribute(block, &["level"]) {
        Some(Value::Int(n)) => *n,
        Some(value @ Value::Float(_)) => return format!("h{}", value.to_int()),
        _ => default,
    };
    if n == 0 { "p".into() } else { format!("h{n}") }
}
/// _block_bindings_post_data_get_value from its get_post on: the `date`,
/// `modified` or `link` field of `post`, or None when the post is neither
/// publicly viewable nor readable, or is password protected.
pub fn post_data_value<C: ThemeContext>(
    ctx: &mut C,
    post: &wprs_query::Row,
    field: &[u8],
) -> Result<Option<Vec<u8>>, ThemeError> {
    if !bindings_post_visible(ctx, post)? {
        return Ok(None);
    }
    for filter in [
        "get_the_date",
        "get_the_modified_date",
        "get_post_time",
        "get_post_modified_time",
    ] {
        if ctx.hooks().has(filter, None, None).to_bool() {
            return unsupported(format!("{filter} callbacks for post-data bindings"));
        }
    }
    match field {
        b"date" | b"modified" => {
            // get_the_modified_date( 'U' ) > get_the_date( 'U' ).
            if field == b"modified"
                && content::field(post, "post_modified") <= content::field(post, "post_date")
            {
                return Ok(Some(Vec::new()));
            }
            let column = if field == b"modified" {
                "post_modified"
            } else {
                "post_date"
            };
            let date = crate::date::post_datetime(ctx, &content::field(post, column))?;
            let iso = crate::date::format(ctx, &date, "c")?;
            Ok(Some(escaped(ctx, iso.as_bytes())?))
        }
        b"link" => {
            let link = content::get_permalink(ctx, post)?;
            Ok(Some(content::esc_url(ctx, &link)?))
        }
        _ => Ok(None),
    }
}

/// The post check the core/post-data and core/post-meta sources share:
/// `( ! is_post_publicly_viewable( $post ) && ! current_user_can(
/// 'read_post', $post_id ) ) || post_password_required( $post )` negated.
fn bindings_post_visible<C: ThemeContext>(
    ctx: &mut C,
    post: &wprs_query::Row,
) -> Result<bool, ThemeError> {
    let status = wprs_feeds::permalinks::get_post_status(ctx, post)?;
    Ok((crate::redirect::publicly_viewable(ctx, post, &status)?
        || ctx.theme_can("read_post", &[Value::Int(post_id(post))])?)
        && !content::post_password_required(ctx, post))
}

/// get_post( $post_id ) for a post ID as the block's context or attributes
/// hold it.
fn bindings_post<C: ThemeContext>(
    ctx: &mut C,
    post_id: &Value,
) -> Result<Option<(i64, wprs_query::Row)>, ThemeError> {
    let id = match post_id {
        Value::Int(id) => *id,
        Value::String(s) if !s.is_empty() && s.iter().all(u8::is_ascii_digit) => {
            Value::String(s.clone()).to_int()
        }
        _ => return unsupported("non-integer post IDs for block bindings"),
    };
    // get_post( $missing ) is null: neither viewable nor readable.
    Ok(crate::comments::get_post(ctx, id)?.map(|post| (id, post)))
}

/// [`post_data_value`] for a post ID as the block's context or attributes
/// hold it.
pub fn post_data_value_of<C: ThemeContext>(
    ctx: &mut C,
    post_id: &Value,
    field: &[u8],
) -> Result<Option<Vec<u8>>, ThemeError> {
    let Some((_, post)) = bindings_post(ctx, post_id)? else {
        return Ok(None);
    };
    post_data_value(ctx, &post, field)
}

/// _block_bindings_post_meta_get_value from its get_post on, for a meta key
/// the caller found registered and shown in REST:
/// `get_post_meta( $post_id, $key, true )`, or None when the post is
/// neither publicly viewable nor readable, or is password protected.
pub fn post_meta_value_of<C: ThemeContext>(
    ctx: &mut C,
    post_id: &Value,
    meta_key: &[u8],
) -> Result<Option<Value>, ThemeError> {
    let Some((id, post)) = bindings_post(ctx, post_id)? else {
        return Ok(None);
    };
    if !bindings_post_visible(ctx, &post)? {
        return Ok(None);
    }
    let meta_key = match meta_key {
        b"footnotes" => "footnotes",
        b"wp_pattern_sync_status" => "wp_pattern_sync_status",
        _ => return unsupported("post meta bindings for unregistered keys"),
    };
    crate::widgets::require_unhooked(ctx, &["get_post_metadata", "default_post_metadata"])?;
    // Neither key registers a default, so a missing row reads as ''.
    let Some(meta) = crate::attachment::post_meta(ctx, id, meta_key)? else {
        return Ok(Some(Value::String(Vec::new())));
    };
    // get_post_meta(): the stored value as PHP reads it (SPEC 5.3).
    match wprs_php::storage::decode_stored(&meta) {
        Value::String(text) => Ok(Some(Value::String(text))),
        _ => unsupported("non-string post meta values for block bindings"),
    }
}

/// _block_bindings_term_data_get_value from its get_term on, for a field
/// the caller found supported: the escaped field of the term, or None when
/// the term is missing, or its taxonomy is not publicly queryable and the
/// user cannot `read`.
pub fn term_data_value_of<C: ThemeContext>(
    ctx: &mut C,
    term_id: &Value,
    taxonomy: &Value,
    field: &[u8],
) -> Result<Option<Vec<u8>>, ThemeError> {
    let taxonomy = crate::widgets::strval(taxonomy)?;
    // get_term() casts a scalar ID with (int) in WP_Term::get_instance.
    let id = match term_id {
        Value::Int(_) | Value::String(_) | Value::Bool(_) | Value::Float(_) => term_id.to_int(),
        _ => return unsupported("non-scalar term IDs for block bindings"),
    };
    let Some(term) = crate::term_blocks::get_term(ctx, id, &taxonomy)? else {
        return Ok(None);
    };
    let queryable = wprs_model::registry::taxonomy(&taxonomy).is_some_and(|t| t.publicly_queryable);
    if !queryable && !ctx.theme_can("read", &[])? {
        return Ok(None);
    }
    let html = |ctx: &mut C, text: &[u8]| crate::classic::general::esc_html(ctx, text);
    Ok(Some(match field {
        b"id" => {
            let id = crate::widgets::strval(term_id)?;
            html(ctx, &id)?
        }
        b"name" => html(ctx, &content::field(&term, "name"))?,
        b"link" => {
            let link = wprs_feeds::permalinks::get_term_link(ctx, &term)?;
            content::esc_url(ctx, &link)?
        }
        b"slug" => html(ctx, &content::field(&term, "slug"))?,
        b"description" => {
            crate::classic::general::wp_kses_post(ctx, &content::field(&term, "description"))?
        }
        b"parent" => html(ctx, &content::field(&term, "parent"))?,
        b"count" => html(ctx, &content::field(&term, "count"))?,
        _ => return Ok(None),
    }))
}

pub(crate) fn escaped<C: ThemeContext>(ctx: &mut C, input: &[u8]) -> Result<Vec<u8>, ThemeError> {
    Ok(content::esc_attr(ctx, input)?)
}
pub(crate) fn escape_html<C: ThemeContext>(
    ctx: &mut C,
    input: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    match wprs_formatting::escaping::esc_html(ctx, input)
        .map_err(|error| ThemeError::Unsupported(format!("HTML escaping: {error:?}")))?
    {
        Value::String(s) => Ok(s),
        _ => unsupported("esc_html filter string coercion"),
    }
}
pub(crate) fn wrapper<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
    extra: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    wrapper_with_aria(ctx, block, extra, None)
}

pub(crate) fn wrapper_with_aria<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
    extra: &[u8],
    aria: Option<&[u8]>,
) -> Result<Vec<u8>, ThemeError> {
    wrapper_attributes(ctx, block, extra, b"", aria)
}

/// get_block_wrapper_attributes( array( 'class' => $extra, 'style' =>
/// $extra_style, 'aria-label' => $aria ) ).
pub(crate) fn wrapper_attributes<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
    extra: &[u8],
    extra_style: &[u8],
    aria: Option<&[u8]>,
) -> Result<Vec<u8>, ThemeError> {
    // Implemented support branches only. Preserve explicit failures for style
    // generation until the corresponding source support callback is ported.
    let name = block.name.as_deref().unwrap_or_default();
    let block_type = registry::get_registered(name);
    let attrs_empty = matches!(&block.attrs, Value::Array(a) if a.is_empty());
    // WP_Block_Supports::apply_block_supports, in registration order.
    let (colors, typography, border, spacing, dimensions, shadow) = if attrs_empty {
        Default::default()
    } else {
        (
            crate::supports::colors(ctx, block)?,
            crate::supports::typography(ctx, block)?,
            crate::supports::border(ctx, block)?,
            crate::supports::spacing(ctx, block)?,
            crate::supports::dimensions(ctx, block)?,
            crate::supports::shadow(ctx, block)?,
        )
    };
    let mut class_parts: Vec<Vec<u8>> = Vec::with_capacity(6);
    if !extra.is_empty() {
        class_parts.push(extra.to_vec());
    }
    if !attrs_empty {
        if registry::block_has_support(block_type, &["align"], false)
            && let Some(align) = string(block, "align")
        {
            class_parts.push([b"align".as_slice(), &align].concat());
        }
        if registry::block_has_support(block_type, &["customClassName"], true)
            && let Some(class) = string(block, "className")
        {
            class_parts.push(class);
        }
    }
    if registry::block_has_support(block_type, &["className"], true) {
        let short = name.strip_prefix(b"core/").unwrap_or(name);
        let mut generated = Vec::with_capacity(9 + short.len());
        generated.extend_from_slice(b"wp-block-");
        generated.extend_from_slice(short);
        if !ctx.hooks().observes_filter("block_default_classname") {
            ctx.hooks()
                .record_unobserved_filter("block_default_classname");
            class_parts.push(generated);
        } else {
            match apply_filters(
                ctx,
                "block_default_classname",
                Value::String(generated),
                &[Value::String(name.to_vec())],
            ) {
                Value::String(s) if !s.is_empty() => class_parts.push(s),
                Value::String(_) | Value::Null | Value::Bool(false) => (),
                _ => return unsupported("block_default_classname coercion"),
            }
        }
    }
    for class in [colors.class, typography.class, border.class] {
        if !class.is_empty() {
            class_parts.push(class);
        }
    }
    let mut unique_tokens: Vec<&[u8]> = Vec::with_capacity(8);
    let mut classes_len = 0usize;
    for part in &class_parts {
        for token in part
            .split(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c))
            .filter(|s| !s.is_empty())
        {
            if !unique_tokens.contains(&token) {
                if !unique_tokens.is_empty() {
                    classes_len += 1;
                }
                classes_len += token.len();
                unique_tokens.push(token);
            }
        }
    }
    let mut classes = Vec::with_capacity(classes_len);
    for (i, token) in unique_tokens.iter().enumerate() {
        if i > 0 {
            classes.push(b' ');
        }
        classes.extend_from_slice(token);
    }
    let mut out = Vec::with_capacity(classes.len() + 32);
    // WP_Block_Supports::apply_block_supports joins each support's style with
    // a space; get_block_wrapper_attributes trims it and runs safecss.
    let style_parts = [
        colors.style,
        typography.style,
        border.style,
        spacing.style,
        dimensions.style,
        shadow.style,
    ];
    let has_support_style = style_parts.iter().any(|s| !s.is_empty());
    if has_support_style || !extra_style.is_empty() {
        let mut style = Vec::new();
        for part in &style_parts {
            if !part.is_empty() {
                if !style.is_empty() {
                    style.push(b' ');
                }
                style.extend_from_slice(part);
            }
        }
        // array_filter( array( rtrim( trim( $new ), ';' ), rtrim( trim( $extra ), ';' ) ) ).
        let mut trimmed = Vec::with_capacity(style.len() + extra_style.len() + 1);
        for part in [style.as_slice(), extra_style] {
            let mut slice = wprs_formatting::protocols::trim(part);
            while let Some(rest) = slice.strip_suffix(b";") {
                slice = rest;
            }
            if !slice.is_empty() && slice != b"0" {
                if !trimmed.is_empty() {
                    trimmed.push(b';');
                }
                trimmed.extend_from_slice(slice);
            }
        }
        let css = crate::style_engine::safecss(ctx, &trimmed)?;
        let escaped_css = escaped(ctx, &css)?;
        out.extend_from_slice(b"style=\"");
        out.extend_from_slice(&escaped_css);
        out.extend_from_slice(b"\" ");
    }
    let escaped_classes = escaped(ctx, &classes)?;
    out.extend_from_slice(b"class=\"");
    out.extend_from_slice(&escaped_classes);
    out.push(b'"');
    if !attrs_empty
        && registry::block_has_support(block_type, &["anchor"], false)
        && let Some(anchor) = string(block, "anchor")
    {
        let escaped_anchor = escaped(ctx, &anchor)?;
        out.extend_from_slice(b" id=\"");
        out.extend_from_slice(&escaped_anchor);
        out.push(b'"');
    }
    let stored_aria = if !attrs_empty
        && registry::block_has_support(block_type, &["ariaLabel"], false)
        && !registry::should_skip_serialization(block_type, "ariaLabel", None)
    {
        string(block, "ariaLabel")
    } else {
        None
    };
    if let Some(aria) = aria
        .filter(|aria| !aria.is_empty())
        .or(stored_aria.as_deref())
        .filter(|aria| !aria.is_empty())
    {
        out.extend([b" aria-label=\"".as_slice(), &escaped(ctx, aria)?, b"\""].concat());
    }
    Ok(out)
}
/// `isset( $attributes['style']['elements']['link']['color']['text'] )`.
pub(crate) fn has_link_color(block: &Block) -> bool {
    attribute(block, &["style", "elements", "link", "color", "text"])
        .is_some_and(|value| !matches!(value, Value::Null))
}
/// The text-align class followed by `has-link-color` when a link colour is set.
fn align_link_class(block: &Block) -> Vec<u8> {
    let mut classes = align_class(block);
    if has_link_color(block) {
        if !classes.is_empty() {
            classes.push(b' ');
        }
        classes.extend(b"has-link-color");
    }
    classes
}
fn align_class(block: &Block) -> Vec<u8> {
    string(block, "textAlign").map_or_else(Vec::new, |align| {
        [b"has-text-align-".as_slice(), &align].concat()
    })
}
pub(crate) fn wrap(tag: &str, attrs: &[u8], content: &[u8]) -> Vec<u8> {
    [
        b"<".as_slice(),
        tag.as_bytes(),
        b" ",
        attrs,
        b">",
        content,
        b"</",
        tag.as_bytes(),
        b">",
    ]
    .concat()
}

pub fn render<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
    inner: &[u8],
) -> Result<Option<Vec<u8>>, ThemeError> {
    // Blocks whose module registers its render callback (see renderers.rs).
    if let Some(name) = block.name.as_deref()
        && let Some(callback) = renderers::find::<C>(name)
    {
        return callback(ctx, block, inner).map(Some);
    }
    let result = match block.name.as_deref() {
        Some(b"core/file") => {
            use wprs_html::tag_processor::{Attribute, AttributeValue, Query, TagProcessor};

            if !attribute(block, &["displayPreview"]).is_some_and(Value::to_bool) {
                return Ok(Some(inner.to_vec()));
            }
            crate::script_modules::enqueue(ctx, "@wordpress/block-library/file/view");
            let mut processor = TagProcessor::new(inner);
            if processor.next_tag(None) {
                processor.set_attribute(
                    b"data-wp-interactive",
                    AttributeValue::Text(b"core/file".to_vec()),
                );
            }
            let object = Query {
                tag_name: Some(b"OBJECT".to_vec()),
                class_name: None,
                match_offset: 1,
                visit_closers: false,
            };
            if !processor.next_tag(Some(&object)) {
                return Ok(Some(inner.to_vec()));
            }
            processor.set_attribute(
                b"data-wp-bind--hidden",
                AttributeValue::Text(b"!state.hasPdfPreview".to_vec()),
            );
            processor.set_attribute(b"hidden", AttributeValue::Bool(true));
            let label = match processor.get_attribute(b"aria-label") {
                Some(Attribute::Value(filename))
                    if !filename.is_empty() && filename != b"0" && filename != b"PDF embed" =>
                {
                    [b"Embed of ", filename.as_slice(), b"."].concat()
                }
                _ => b"PDF embed".to_vec(),
            };
            processor.set_attribute(b"aria-label", AttributeValue::Text(label));
            processor.get_updated_html()
        }
        // render_block_core_shortcode: wpautop( $content ); shortcodes run
        // later in the_content.
        Some(b"core/shortcode") => wprs_formatting::autop::wpautop(inner, true)
            .map_err(|e| ThemeError::Unsupported(format!("wpautop: {e:?}")))?,
        Some(b"core/template-part") => {
            let Some(slug) = string(block, "slug") else {
                return Ok(Some(Vec::new()));
            };
            let slug = String::from_utf8(slug)
                .map_err(|_| ThemeError::Unsupported("non-UTF8 template part slug".into()))?;
            let theme = match string(block, "theme") {
                Some(theme) => theme,
                None => match wprs_options::get(ctx, "stylesheet", None)? {
                    Value::String(theme) => theme,
                    _ => return unsupported("non-string stylesheet"),
                },
            };
            let theme = String::from_utf8(theme)
                .map_err(|_| ThemeError::Unsupported("non-UTF8 template part theme".into()))?;
            let id = format!("{theme}//{slug}");
            if ctx.theme_state().rendering_parts.contains(&id) {
                return Ok(Some(Vec::new()));
            }
            let Some(part) = crate::template::get_published_part_cached(ctx, &theme, &slug)? else {
                return Ok(Some(Vec::new()));
            };
            let action = if part.source == "theme" {
                "render_block_core_template_part_file"
            } else {
                "render_block_core_template_part_post"
            };
            if ctx.hooks().has(action, None, None).to_bool() {
                return unsupported(format!("template-part {action} action"));
            }
            let area = if part.source == "theme" {
                crate::theme_json::bundled_template_part_area(crate::bundled::active(ctx)?, &slug)
                    .unwrap_or("uncategorized")
            } else {
                // WP_TEMPLATE_PART_AREA_UNCATEGORIZED without an area term.
                part.area.as_deref().unwrap_or("uncategorized")
            };
            let default_tag = match area {
                "header" => "header",
                "footer" => "footer",
                _ => "div",
            };
            if string(block, "tagName").is_some_and(|tag| !tag.is_empty() && tag != b"0")
                && ctx.hooks().has("tag_escape", None, None).to_bool()
            {
                return unsupported("template-part tag_escape filter");
            }
            let tag = string(block, "tagName")
                .filter(|tag| {
                    !tag.is_empty()
                        && tag != b"0"
                        && tag.iter().all(|byte| {
                            byte.is_ascii_lowercase()
                                || byte.is_ascii_digit()
                                || matches!(byte, b'-' | b'_' | b':')
                        })
                })
                .map(|tag| String::from_utf8_lossy(&tag).into_owned())
                .unwrap_or_else(|| default_tag.into());
            ctx.theme_state().rendering_parts.push(id);
            // Areas outside get_allowed_block_template_part_areas() fall back
            // to uncategorized.
            let area = match area {
                "header" | "footer" | "navigation-overlay" => area,
                _ => "uncategorized",
            };
            let context = format!("template_part_{area}");
            let result = content::apply_block_content_filters(
                ctx,
                part.content.as_bytes(),
                context.as_bytes(),
            );
            ctx.theme_state().rendering_parts.pop();
            wrap(
                &tag,
                &wrapper(ctx, block, b"")?,
                &content::replace(&result?, b"]]>", b"]]&gt;"),
            )
        }
        Some(b"core/image") => {
            // render_block_core_image.
            if !inner.windows(4).any(|w| w.eq_ignore_ascii_case(b"<img")) {
                return Ok(Some(Vec::new()));
            }
            let mut processor = wprs_html::tag_processor::TagProcessor::new(inner);
            let img = wprs_html::tag_processor::Query {
                tag_name: Some(b"img".to_vec()),
                class_name: None,
                match_offset: 1,
                visit_closers: false,
            };
            let src = processor
                .next_tag(Some(&img))
                .then(|| processor.get_attribute(b"src"))
                .flatten();
            match src {
                Some(wprs_html::tag_processor::Attribute::Value(v))
                    if !v.is_empty() && v != b"0" => {}
                Some(wprs_html::tag_processor::Attribute::True) => {}
                _ => return Ok(Some(Vec::new())),
            }
            // $has_id_binding: a bound id replaces a mismatched wp-image-N
            // class (preg_replace( '/wp-image-(\d+)/', "wp-image-$id" )).
            let id_binding = attribute(block, &["metadata", "bindings", "id"])
                .is_some_and(|v| !matches!(v, Value::Null));
            match attribute(block, &["id"]) {
                Some(id) if id_binding && !matches!(id, Value::Null) => {
                    let id = match id {
                        Value::Int(id) => id.to_string().into_bytes(),
                        Value::String(id) if !id.contains(&b'$') && !id.contains(&b'\\') => {
                            id.clone()
                        }
                        _ => return unsupported("non-integer bound image ids"),
                    };
                    let mut class = b"wp-image-".to_vec();
                    class.extend_from_slice(&id);
                    if let Some(wprs_html::tag_processor::Attribute::Value(classes)) =
                        processor.get_attribute(b"class")
                        && !classes.windows(class.len()).any(|w| w == class.as_slice())
                    {
                        processor.set_attribute(
                            b"class",
                            wprs_html::tag_processor::AttributeValue::Text(replace_wp_image_ids(
                                &classes, &class,
                            )),
                        );
                    }
                }
                _ => {}
            }
            // The gallery's render_block_data hook adds `data-id` to its images.
            match attribute(block, &["data-id"]) {
                None | Some(Value::Null) => {}
                Some(Value::String(id)) => {
                    processor.set_attribute(
                        b"data-id",
                        wprs_html::tag_processor::AttributeValue::Text(id.clone()),
                    );
                }
                Some(Value::Int(id)) => {
                    processor.set_attribute(
                        b"data-id",
                        wprs_html::tag_processor::AttributeValue::Text(id.to_string().into_bytes()),
                    );
                }
                Some(_) => return unsupported("non-string image data-id"),
            }
            let figcaption = wprs_html::tag_processor::Query {
                tag_name: Some(b"figcaption".to_vec()),
                class_name: None,
                match_offset: 1,
                visit_closers: false,
            };
            let mut figcaption_span: Option<(usize, usize)> = None;
            if processor.next_tag(Some(&figcaption))
                && attribute(block, &["caption"]).is_none_or(|c| !c.to_bool())
            {
                // block_core_image_extract_empty_figcaption_element: skip
                // comments; only a directly following closer is empty. The
                // span is taken from the bookmarks before the queued <img>
                // updates are applied, and is cut from the updated output as
                // image.php does.
                let opener = processor.current_token_span();
                while processor.next_token()
                    && processor.get_token_name().as_deref() == Some(b"#comment")
                {}
                if processor.get_tag().as_deref() == Some(b"FIGCAPTION")
                    && processor.is_tag_closer()
                    && let (Some((start, _)), Some((closer_start, closer_length))) =
                        (opener, processor.current_token_span())
                {
                    figcaption_span = Some((start, closer_start + closer_length - start));
                }
            }
            // block_core_image_get_lightbox_settings: the block's `lightbox`
            // attribute, else the theme's settings. The lightbox renders
            // only when enabled === true and the image is not linked.
            let linked = match attribute(block, &["linkDestination"]) {
                None | Some(Value::Null) => false,
                Some(Value::String(d)) => d != b"none",
                Some(_) => true,
            };
            match attribute(block, &["lightbox"]) {
                Some(Value::Array(settings)) => {
                    let enabled = settings.get(&wprs_php::Key::from_bytes(b"enabled".to_vec()));
                    // add_filter / remove_filter( 'render_block_core/image',
                    // 'block_core_image_render_lightbox', 15 ).
                    let lightbox = matches!(enabled, Some(Value::Bool(true))) && !linked;
                    if lightbox {
                        crate::script_modules::enqueue(ctx, "@wordpress/block-library/image/view");
                    }
                    ctx.theme_state().lightbox_filter = lightbox;
                }
                Some(Value::Null) | None => {
                    // wp_get_global_settings( array( 'lightbox' ), array(
                    // 'block_name' => 'core/image' ) ): the block-level value,
                    // else the whole settings tree, whose top-level
                    // `lightbox` is then read. A classic theme reads the
                    // 'theme' origin (core and theme supports, no user
                    // styles), where neither key carries `enabled`.
                    let enabled = if crate::classic::loaded(ctx).is_some() {
                        false
                    } else {
                        let data = crate::global_styles::data(ctx)?;
                        let settings = &data["settings"];
                        let block_level = &settings["blocks"]["core/image"]["lightbox"];
                        let lightbox = if !block_level.is_null() {
                            block_level
                        } else if !settings["lightbox"].is_null() {
                            &settings["lightbox"]
                        } else {
                            // The whole settings tree: `enabled` is a
                            // top-level setting key only in a theme that
                            // defines one.
                            settings
                        };
                        lightbox["enabled"] == serde_json::Value::Bool(true)
                    };
                    let lightbox = enabled && !linked;
                    if lightbox {
                        crate::script_modules::enqueue(ctx, "@wordpress/block-library/image/view");
                    }
                    ctx.theme_state().lightbox_filter = lightbox;
                }
                Some(_) => return unsupported("non-array image lightbox attributes"),
            }
            let output = processor.get_updated_html();
            match figcaption_span {
                // substr( $output, 0, $start ) . substr( $output, $start + $length ).
                Some((start, length)) if length > 0 => {
                    let head = start.min(output.len());
                    let tail = (start + length).min(output.len());
                    let mut cut = output[..head].to_vec();
                    cut.extend_from_slice(&output[tail..]);
                    cut
                }
                _ => output,
            }
        }
        Some(b"core/heading") => {
            let mut processor = wprs_html::tag_processor::TagProcessor::new(inner);
            while processor.next_tag(None) {
                if processor.get_tag().is_some_and(|name| {
                    matches!(
                        name.as_slice(),
                        b"H1" | b"H2" | b"H3" | b"H4" | b"H5" | b"H6"
                    )
                }) {
                    processor.add_class(b"wp-block-heading");
                    break;
                }
            }
            processor.get_updated_html()
        }
        Some(b"core/pattern") => {
            let Some(slug) = string(block, "slug") else {
                return Ok(Some(Vec::new()));
            };
            let slug = String::from_utf8(slug)
                .map_err(|_| ThemeError::Unsupported("non-UTF8 pattern slug".into()))?;
            if slug.is_empty()
                || slug == "0"
                || ctx.theme_state().rendering_patterns.contains(&slug)
            {
                return Ok(Some(Vec::new()));
            }
            let theme = crate::bundled::active(ctx)?;
            let Some(content) = crate::patterns::registered_content(ctx, theme, &slug)? else {
                return Ok(Some(Vec::new()));
            };
            ctx.theme_state().rendering_patterns.push(slug);
            let result = wprs_blocks::render::do_blocks(ctx, content.as_bytes());
            ctx.theme_state().rendering_patterns.pop();
            let (content, _) =
                result.map_err(|error| ThemeError::Unsupported(error.to_string()))?;
            content
        }
        Some(b"core/post-title") => {
            let Some(post) = ctx.feed_state().post.clone() else {
                return Ok(Some(Vec::new()));
            };
            let mut title = content::get_the_title(ctx, &post)?;
            if title.is_empty() || title == b"0" {
                return Ok(Some(Vec::new()));
            }
            if boolean(block, "isLink", false) {
                let link = content::get_permalink(ctx, &post)?;
                let link = content::esc_url(ctx, &link)?;
                let target = escaped(
                    ctx,
                    &string(block, "linkTarget").unwrap_or_else(|| b"_self".to_vec()),
                )?;
                let rel = match string(block, "rel") {
                    Some(rel) if !rel.is_empty() && rel != b"0" => {
                        [b"rel=\"".as_slice(), &escaped(ctx, &rel)?, b"\""].concat()
                    }
                    _ => Vec::new(),
                };
                title = [
                    b"<a href=\"".as_slice(),
                    &link,
                    b"\" target=\"",
                    &target,
                    b"\" ",
                    &rel,
                    b">",
                    &title,
                    b"</a>",
                ]
                .concat();
            }
            wrap(
                &tag(block, 2),
                &wrapper(ctx, block, &align_link_class(block))?,
                &title,
            )
        }
        Some(b"core/post-date") => {
            let post = ctx.feed_state().post.clone();
            let modified = string(block, "displayType").as_deref() == Some(b"modified");
            let set = |path: &[&str]| !matches!(attribute(block, path), None | Some(Value::Null));
            let bound = set(&["metadata", "bindings", "datetime", "source"])
                && set(&["metadata", "bindings", "datetime", "args"]);
            // The legacy block (no `datetime` attribute and no binding)
            // reads core/post-data itself.
            let legacy = !set(&["datetime"]) && !bound;
            let datetime = if legacy {
                let Some(post) = &post else {
                    return Ok(Some(Vec::new()));
                };
                let field: &[u8] = if modified { b"modified" } else { b"date" };
                post_data_value(ctx, post, field)?.unwrap_or_default()
            } else {
                match attribute(block, &["datetime"]) {
                    None | Some(Value::Null) => Vec::new(),
                    Some(Value::String(s)) => s.clone(),
                    Some(_) => return unsupported("non-string post-date datetime"),
                }
            };
            if datetime.is_empty() || datetime == b"0" {
                return Ok(Some(Vec::new()));
            }
            let date = crate::date::site_datetime(ctx, &String::from_utf8_lossy(&datetime))?;
            let format = string(block, "format")
                .filter(|s| !s.is_empty() && s != b"0")
                .map(|s| String::from_utf8_lossy(&s).into_owned());
            let format = match format {
                Some(format) => format,
                None => crate::date::date_format(ctx)?,
            };
            let formatted = crate::date::format(ctx, &date, &format)?;
            let mut time = [
                b"<time datetime=\"".as_slice(),
                &escaped(ctx, &datetime)?,
                b"\">",
                &escape_html(ctx, formatted.as_bytes())?,
                b"</time>",
            ]
            .concat();
            if boolean(block, "isLink", false)
                && let Some(post) = &post
            {
                let link = content::get_permalink(ctx, post)?;
                time = [
                    b"<a href=\"".as_slice(),
                    &content::esc_url(ctx, &link)?,
                    b"\">",
                    &time,
                    b"</a>",
                ]
                .concat();
            }
            let mut classes = Vec::new();
            if modified && legacy {
                classes.extend_from_slice(b"wp-block-post-date__modified-date");
            }
            let align = align_link_class(block);
            if !align.is_empty() {
                if !classes.is_empty() {
                    classes.push(b' ');
                }
                classes.extend(align);
            }
            wrap("div", &wrapper(ctx, block, &classes)?, &time)
        }
        Some(b"core/post-comments-count") => {
            // render_block_core_post_comments_count.
            let Some(post) = ctx.feed_state().post.clone() else {
                return Ok(Some(Vec::new()));
            };
            let count = match crate::comments::get_comments_number(ctx, Some(&post))? {
                Value::String(s) => s,
                Value::Int(n) => n.to_string().into_bytes(),
                _ => return unsupported("non-scalar comment count"),
            };
            wrap("div", &wrapper(ctx, block, &align_class(block))?, &count)
        }
        Some(b"core/post-comments-link") => {
            // render_block_core_post_comments_link.
            let Some(post) = ctx.feed_state().post.clone() else {
                return Ok(Some(Vec::new()));
            };
            if !crate::comments::comments_open(ctx, Some(&post))? {
                return Ok(Some(Vec::new()));
            }
            let mut classes: Vec<Vec<u8>> = Vec::new();
            if let Some(align) = string(block, "textAlign") {
                classes.push([b"has-text-align-".as_slice(), &align].concat());
            }
            if attribute(block, &["style", "elements", "link", "color", "text"]).is_some() {
                classes.push(b"has-link-color".to_vec());
            }
            let number = crate::comments::get_comments_number(ctx, Some(&post))?;
            let count = number.to_int();
            if ctx.hooks().has("get_comments_link", None, None).to_bool() {
                return unsupported("get_comments_link callbacks");
            }
            let mut link = content::get_permalink(ctx, &post)?;
            link.extend(if number.to_bool() {
                b"#comments".as_slice()
            } else {
                b"#respond"
            });
            let title = content::get_the_title(ctx, &post)?;
            let title_str = String::from_utf8_lossy(&title);
            let html = if count == 0 {
                let tpl = wprs_feeds::i18n::translate(
                    ctx,
                    "No comments<span class=\"screen-reader-text\"> on %s</span>",
                )?;
                wprs_feeds::i18n::sprintf_str(&tpl, &[&title_str]).into_bytes()
            } else {
                if count.abs() >= 1000 {
                    return unsupported("number_format_i18n thousands separators");
                }
                let tpl = wprs_feeds::i18n::translate_plural(
                    ctx,
                    "%1$s comment<span class=\"screen-reader-text\"> on %2$s</span>",
                    "%1$s comments<span class=\"screen-reader-text\"> on %2$s</span>",
                    count,
                )?;
                let count_str = count.to_string();
                wprs_feeds::i18n::sprintf_str(&tpl, &[&count_str, &title_str]).into_bytes()
            };
            let anchor = [
                b"<a href=".as_slice(),
                &content::esc_url(ctx, &link)?,
                b">",
                &html,
                b"</a>",
            ]
            .concat();
            wrap("div", &wrapper(ctx, block, &classes.join(&b' '))?, &anchor)
        }
        Some(b"core/site-title") => {
            let mut title = match wprs_options::get(ctx, "blogname", None)? {
                Value::String(s) => s,
                _ => return unsupported("non-string blogname"),
            };
            title = match apply_filters(
                ctx,
                "bloginfo",
                Value::String(title),
                &[Value::String(b"name".to_vec())],
            ) {
                Value::String(s) => s,
                _ => return unsupported("non-string bloginfo name"),
            };
            // ! trim( $site_title ): "0" is falsy too.
            let blank = |b: &u8| b" \t\n\r\0\x0b".contains(b);
            let from = title.iter().position(|b| !blank(b)).unwrap_or(title.len());
            let to = title
                .iter()
                .rposition(|b| !blank(b))
                .map_or(from, |at| at + 1);
            if from == to || &title[from..to] == b"0" {
                return Ok(Some(Vec::new()));
            }
            title = escape_html(ctx, &title)?;
            if boolean(block, "isLink", true) {
                let home = content::home_url(ctx, b"")?;
                let home = content::esc_url(ctx, &home)?;
                // ! is_paged() && ( is_front_page() || is_home() &&
                // (int) get_option( 'page_for_posts' ) !== get_queried_object_id() ).
                let current = match ctx.theme_state().main.clone() {
                    Some(main) if !main.flags.is_paged => {
                        let (queried, queried_id) =
                            wprs_query::wp_query::get_queried_object(ctx, &main)?;
                        crate::page::is_front_page(ctx, &main, &queried)?
                            || (main.flags.is_home
                                && wprs_options::get(ctx, "page_for_posts", None)?.to_int()
                                    != queried_id)
                    }
                    _ => false,
                };
                let aria = if current {
                    b" aria-current=\"page\"".as_slice()
                } else {
                    b""
                };
                let target = string(block, "linkTarget")
                    .filter(|s| !s.is_empty() && s != b"0")
                    .unwrap_or_else(|| b"_self".to_vec());
                let target = escaped(ctx, &target)?;
                title = [
                    b"<a href=\"".as_slice(),
                    &home,
                    b"\" target=\"",
                    &target,
                    b"\" rel=\"home\"",
                    aria,
                    b">",
                    &title,
                    b"</a>",
                ]
                .concat();
            }
            wrap(
                &tag(block, 1),
                &wrapper(ctx, block, &align_link_class(block))?,
                &title,
            )
        }
        Some(b"core/site-tagline") => {
            let tagline = match wprs_options::get(ctx, "blogdescription", None)? {
                Value::String(s) => s,
                _ => return unsupported("non-string blogdescription"),
            };
            let tagline = match apply_filters(
                ctx,
                "bloginfo",
                Value::String(tagline),
                &[Value::String(b"description".to_vec())],
            ) {
                Value::String(s) => s,
                _ => return unsupported("non-string bloginfo description"),
            };
            if tagline.is_empty() || tagline == b"0" {
                return Ok(Some(Vec::new()));
            }
            wrap(
                &tag(block, 0),
                &wrapper(ctx, block, &align_class(block))?,
                &tagline,
            )
        }
        Some(b"core/post-content") => {
            let Some(post) = ctx.feed_state().post.clone() else {
                return Ok(Some(Vec::new()));
            };
            let id = post_id(&post);
            if ctx.theme_state().rendering_content.contains(&id) {
                return Ok(Some(Vec::new()));
            }
            ctx.theme_state().rendering_content.push(id);
            let result = (|| {
                let mut raw = content::get_the_content(ctx, &post)?;
                // has_block( 'core/nextpage' ) on the global post.
                if content::has_block(b"core/nextpage", &content::field(&post, "post_content")) {
                    raw.extend(content::wp_link_pages(ctx, &post)?);
                }
                let raw = content::replace(&raw, b"]]>", b"]]&gt;");
                content::the_content(ctx, &raw)
            })();
            ctx.theme_state().rendering_content.pop();
            let content = result?;
            if content.is_empty() || content == b"0" {
                return Ok(Some(Vec::new()));
            }
            let name = string(block, "tagName")
                .map(|s| String::from_utf8_lossy(&s).to_ascii_lowercase())
                .filter(|s| matches!(s.as_str(), "div" | "main" | "section" | "article"))
                .unwrap_or_else(|| "div".into());
            wrap(&name, &wrapper(ctx, block, b"entry-content")?, &content)
        }
        _ => return Ok(None),
    };
    Ok(Some(result))
}

/// preg_replace( '/wp-image-(\d+)/', $replacement, $subject ): every
/// `wp-image-` followed by ASCII digits, left to right.
fn replace_wp_image_ids(subject: &[u8], replacement: &[u8]) -> Vec<u8> {
    const PREFIX: &[u8] = b"wp-image-";
    let mut out = Vec::with_capacity(subject.len());
    let mut at = 0;
    while at < subject.len() {
        if subject[at..].starts_with(PREFIX) {
            let digits = subject[at + PREFIX.len()..]
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count();
            if digits > 0 {
                out.extend_from_slice(replacement);
                at += PREFIX.len() + digits;
                continue;
            }
        }
        out.push(subject[at]);
        at += 1;
    }
    out
}
