//! media.php::gallery_shortcode (HTML5 and legacy markup) with
//! post-template.php::wp_get_attachment_link.
//!
//! Hooked filters listed below and postpass cookies on protected parents refuse.
use crate::widgets::unsupported;
use crate::{ThemeContext, ThemeError};
use wprs_feeds::content;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::Row;

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}
fn text(value: &[u8]) -> Value {
    Value::String(value.to_vec())
}
fn bytes(value: Option<&Value>) -> Vec<u8> {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Int(n)) => n.to_string().into_bytes(),
        Some(Value::Bool(true)) => b"1".to_vec(),
        _ => Vec::new(),
    }
}
/// PHP empty() of a scalar.
fn empty(value: &[u8]) -> bool {
    value.is_empty() || value == b"0"
}
fn trim(value: &[u8]) -> &[u8] {
    let ws = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0b);
    let start = value.iter().position(|b| !ws(b)).unwrap_or(value.len());
    let end = value.iter().rposition(|b| !ws(b)).map_or(start, |e| e + 1);
    &value[start..end]
}
fn field(row: &Row, name: &str) -> Vec<u8> {
    content::field(row, name)
}

/// PHP `pathinfo( $path, PATHINFO_FILENAME )` on POSIX paths.
fn pathinfo_filename(path: &[u8]) -> &[u8] {
    let mut trimmed = path;
    while let Some(rest) = trimmed.strip_suffix(b"/") {
        trimmed = rest;
    }
    let base = match trimmed.iter().rposition(|&b| b == b'/') {
        Some(pos) => &trimmed[pos + 1..],
        None => trimmed,
    };
    match base.iter().rposition(|&b| b == b'.') {
        Some(dot) => &base[..dot],
        None => base,
    }
}

fn has_postpass_cookie<C: ThemeContext>(ctx: &C) -> bool {
    ctx.request_cookies()
        .iter()
        .any(|(name, _)| name.starts_with(b"wp-postpass_"))
}

/// Whether the parent post passes gallery_shortcode()'s visibility and
/// password gate: `( is_post_publicly_viewable || read_post ) && !post_password_required`.
fn parent_readable<C: ThemeContext>(
    ctx: &mut C,
    parent: &Row,
    parent_id: i64,
) -> Result<bool, ThemeError> {
    let status = wprs_feeds::permalinks::get_post_status(ctx, parent)?;
    let viewable = crate::redirect::publicly_viewable(ctx, parent, &status)?
        || ctx.theme_can("read_post", &[Value::Int(parent_id)])?;
    if !viewable {
        return Ok(false);
    }
    if !field(parent, "post_password").is_empty() && has_postpass_cookie(ctx) {
        return unsupported("gallery shortcode with postpass cookies");
    }
    Ok(!content::post_password_required(ctx, parent))
}

/// wp_parse_id_list(): unique absint IDs from a comma/space list.
fn id_list(value: &[u8]) -> Vec<i64> {
    let mut out = Vec::new();
    for part in value.split(|b| matches!(b, b',' | b' ' | b'\t' | b'\n' | b'\r')) {
        if part.is_empty() {
            continue;
        }
        let id = Value::String(part.to_vec()).to_int().abs();
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

fn id_array(ids: &[i64]) -> Value {
    let mut out = PhpArray::new();
    for (i, id) in ids.iter().enumerate() {
        out.insert(Key::Int(i as i64), Value::Int(*id));
    }
    Value::Array(out)
}

/// tag_escape(): strtolower( preg_replace( '/[^a-zA-Z0-9_:]/', '', $tag ) ).
fn tag_escape(tag: &[u8]) -> String {
    tag.iter()
        .filter(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b':'))
        .map(|b| b.to_ascii_lowercase() as char)
        .collect()
}

/// gallery_shortcode( $attr ).
/// `instance` is the shortcode's `static $instance` after its increment.
pub fn render<C: ThemeContext>(
    ctx: &mut C,
    attr: &PhpArray,
    instance: i64,
) -> Result<Vec<u8>, ThemeError> {
    for hook in [
        "wp_get_attachment_link",
        "wp_get_attachment_link_attributes",
        "attachment_link",
        "get_attached_file",
        "wp_get_attachment_url",
        "wp_get_attachment_metadata",
    ] {
        if ctx.hooks().has(hook, None, None).to_bool() {
            return unsupported(format!("{hook} callbacks"));
        }
    }
    let post = ctx.feed_state().post.clone();
    let mut attr = attr.clone();
    let ids = bytes(attr.get(&key("ids")));
    if !empty(&ids) {
        if empty(&bytes(attr.get(&key("orderby")))) {
            attr.insert(key("orderby"), text(b"post__in"));
        }
        attr.insert(key("include"), text(&ids));
    }
    let override_out = wprs_hooks::apply_filters(
        ctx,
        "post_gallery",
        text(b""),
        &[Value::Array(attr.clone()), Value::Int(instance)],
    );
    if override_out.to_bool() {
        return Ok(override_out.to_string_bytes());
    }
    let html5 = if crate::classic::loaded(ctx).is_some() {
        crate::classic::supports::current_theme_supports(ctx, "html5", &[text(b"gallery")])?
    } else {
        if ctx
            .hooks()
            .has("current_theme_supports-html5", None, None)
            .to_bool()
        {
            return unsupported("current_theme_supports-html5 callbacks");
        }
        true
    };
    let post_id = post
        .as_ref()
        .map_or(0, |p| Value::String(field(p, "ID")).to_int());
    let mut defaults = PhpArray::new();
    for (name, value) in [
        ("order", text(b"ASC")),
        ("orderby", text(b"menu_order ID")),
        ("id", Value::Int(post_id)),
        ("itemtag", text(if html5 { b"figure" } else { b"dl" })),
        ("icontag", text(if html5 { b"div" } else { b"dt" })),
        (
            "captiontag",
            text(if html5 { b"figcaption" } else { b"dd" }),
        ),
        ("columns", Value::Int(3)),
        ("size", text(b"thumbnail")),
        ("include", text(b"")),
        ("exclude", text(b"")),
        ("link", text(b"")),
    ] {
        defaults.insert(key(name), value);
    }
    let atts = wprs_feeds::content::shortcodes::shortcode_atts(ctx, defaults, &attr, "gallery")?;
    let get = |name: &str| bytes(atts.get(&key(name)));
    let id = Value::String(get("id")).to_int();
    let size_val = atts
        .get(&key("size"))
        .cloned()
        .unwrap_or_else(|| text(b"thumbnail"));
    let include = get("include");
    let exclude = get("exclude");
    // get_posts( $args ) / get_children( $args ): WP_Query with get_posts'
    // forced arguments; a missing order or orderby is left to WP_Query.
    let mut vars = PhpArray::new();
    vars.insert(key("numberposts"), Value::Int(-1));
    vars.insert(key("post_status"), text(b"inherit"));
    vars.insert(key("post_type"), text(b"attachment"));
    vars.insert(key("post_mime_type"), text(b"image"));
    vars.insert(key("order"), text(&get("order")));
    vars.insert(key("orderby"), text(&get("orderby")));
    vars.insert(key("ignore_sticky_posts"), Value::Bool(true));
    vars.insert(key("no_found_rows"), Value::Bool(true));
    let parent_check = if !empty(&include) {
        let list = id_list(&include);
        if list.is_empty() {
            return Ok(Vec::new());
        }
        vars.insert(key("posts_per_page"), Value::Int(list.len() as i64));
        vars.insert(key("post__in"), id_array(&list));
        0
    } else {
        vars.insert(key("posts_per_page"), Value::Int(-1));
        vars.insert(key("post_parent"), Value::Int(id));
        if !empty(&exclude) {
            vars.insert(key("post__not_in"), id_array(&id_list(&exclude)));
        }
        id
    };
    if parent_check != 0 {
        // Terminate if the parent is unreadable or password-protected.
        // A missing parent causes PHP to emit a warning on `$post_parent->ID`.
        let Some(parent) = crate::comments::get_post(ctx, parent_check)? else {
            return unsupported("gallery shortcode for a missing parent");
        };
        if !parent_readable(ctx, &parent, parent_check)? {
            return Ok(Vec::new());
        }
    }
    let mut query = wprs_query::wp_query::WpQuery::default();
    query.query(ctx, vars)?;
    let attachments = query.posts;
    if attachments.is_empty() {
        return Ok(Vec::new());
    }
    if ctx
        .feed_state()
        .wp_query
        .as_ref()
        .is_some_and(|q| q.flags.is_feed)
    {
        // is_feed(): one attachment link (or image) per line.
        let link = get("link");
        let feed_attr: Vec<(Vec<u8>, Value)> = attr
            .iter()
            .map(|(k, v)| {
                let name = match k {
                    Key::String(s) => s.clone(),
                    Key::Int(n) => n.to_string().into_bytes(),
                };
                (name, v.clone())
            })
            .collect();
        let mut output = b"\n".to_vec();
        for attachment in &attachments {
            let att_id = Value::String(field(attachment, "ID")).to_int();
            if !empty(&link) {
                if link == b"none" {
                    output.extend(crate::attachment::wp_get_attachment_image_value(
                        ctx, att_id, &size_val, &feed_attr, false,
                    )?);
                } else {
                    output.extend(attachment_link_value(
                        ctx,
                        attachment,
                        &size_val,
                        false,
                        &[],
                    )?);
                }
            } else {
                output.extend(attachment_link_value(
                    ctx,
                    attachment,
                    &size_val,
                    true,
                    &[],
                )?);
            }
            output.push(b'\n');
        }
        return Ok(output);
    }
    let valid_tags = wprs_formatting::kses::allowed_html_post(ctx)
        .map_err(|e| ThemeError::Unsupported(format!("{e:?}")))?;
    let tag_for = |name: &str, fallback: &str| {
        let tag = tag_escape(&get(name));
        if valid_tags
            .get(&Key::String(tag.clone().into_bytes()))
            .is_some_and(|v| !matches!(v, Value::Null))
        {
            tag
        } else {
            fallback.to_string()
        }
    };
    let itemtag = tag_for("itemtag", "dl");
    let captiontag = tag_for("captiontag", "dd");
    let icontag = tag_for("icontag", "dt");
    let columns = Value::String(get("columns")).to_int();
    let size_class_raw = match &size_val {
        Value::Array(arr) => crate::attachment::implode_size(arr)?,
        other => bytes(Some(other)),
    };
    let size_class = crate::query_loop::sanitize_html_class(ctx, &size_class_raw, b"")?;
    let selector = format!("gallery-{instance}");
    let mut out = Vec::new();
    if wprs_hooks::apply_filters(ctx, "use_default_gallery_style", Value::Bool(!html5), &[])
        .to_bool()
    {
        let itemwidth = if columns > 0 { 100 / columns } else { 100 };
        let float = if crate::classic::general::is_rtl(ctx)? {
            "right"
        } else {
            "left"
        };
        out.extend(
            format!(
                "\n\t\t<style>\n\t\t\t#{selector} {{\n\t\t\t\tmargin: auto;\n\t\t\t}}\n\t\t\t#{selector} .gallery-item {{\n\t\t\t\tfloat: {float};\n\t\t\t\tmargin-top: 10px;\n\t\t\t\ttext-align: center;\n\t\t\t\twidth: {itemwidth}%;\n\t\t\t}}\n\t\t\t#{selector} img {{\n\t\t\t\tborder: 2px solid #cfcfcf;\n\t\t\t}}\n\t\t\t#{selector} .gallery-caption {{\n\t\t\t\tmargin-left: 0;\n\t\t\t}}\n\t\t\t/* see gallery_shortcode() in wp-includes/media.php */\n\t\t</style>\n\t\t"
            )
            .as_bytes(),
        );
    }
    out.extend(
        format!(
            "<div id='{selector}' class='gallery galleryid-{id} gallery-columns-{columns} gallery-size-{}'>",
            String::from_utf8_lossy(&size_class)
        )
        .as_bytes(),
    );
    let mut out =
        wprs_hooks::apply_filters(ctx, "gallery_style", Value::String(out), &[]).to_string_bytes();
    let link = get("link");
    let mut i: i64 = 0;
    for attachment in &attachments {
        let att_id = Value::String(field(attachment, "ID")).to_int();
        let excerpt = field(attachment, "post_excerpt");
        let attr: Vec<(Vec<u8>, Value)> = if trim(&excerpt).is_empty() {
            Vec::new()
        } else {
            vec![(
                b"aria-describedby".to_vec(),
                text(format!("{selector}-{att_id}").as_bytes()),
            )]
        };
        let image_output = if !empty(&link) && link == b"file" {
            attachment_link_value(ctx, attachment, &size_val, false, &attr)?
        } else if !empty(&link) && link == b"none" {
            crate::attachment::wp_get_attachment_image_value(ctx, att_id, &size_val, &attr, false)?
        } else {
            attachment_link_value(ctx, attachment, &size_val, true, &attr)?
        };
        let meta = crate::attachment::wp_get_attachment_metadata(ctx, att_id)?;
        let orientation = match meta
            .as_ref()
            .map(|m| (m.get(&key("height")), m.get(&key("width"))))
        {
            Some((Some(h), Some(w))) => {
                if h.to_int() > w.to_int() {
                    "portrait"
                } else {
                    "landscape"
                }
            }
            _ => "",
        };
        out.extend(format!("<{itemtag} class='gallery-item'>").as_bytes());
        out.extend(
            format!("\n\t\t\t<{icontag} class='gallery-icon {orientation}'>\n\t\t\t\t").as_bytes(),
        );
        out.extend(&image_output);
        out.extend(format!("\n\t\t\t</{icontag}>").as_bytes());
        if !trim(&excerpt).is_empty() {
            let caption = wprs_formatting::texturize::wptexturize(ctx, &excerpt)
                .map_err(|e| ThemeError::Unsupported(format!("{e:?}")))?;
            out.extend(
                format!(
                    "\n\t\t\t\t<{captiontag} class='wp-caption-text gallery-caption' id='{selector}-{att_id}'>\n\t\t\t\t"
                )
                .as_bytes(),
            );
            out.extend(&caption);
            out.extend(format!("\n\t\t\t\t</{captiontag}>").as_bytes());
        }
        out.extend(format!("</{itemtag}>").as_bytes());
        i += 1;
        if !html5 && columns > 0 && i % columns == 0 {
            out.extend(b"<br style=\"clear: both\" />");
        }
    }
    if !html5 && columns > 0 && i % columns != 0 {
        out.extend(b"\n\t\t\t<br style='clear: both' />");
    }
    out.extend(b"\n\t\t</div>\n");
    Ok(out)
}

/// wp_get_attachment_link( $id, $size, $permalink, false, false, $attr ).
pub(crate) fn attachment_link<C: ThemeContext>(
    ctx: &mut C,
    attachment: &Row,
    size: &[u8],
    permalink: bool,
    attr: &[(Vec<u8>, Vec<u8>)],
) -> Result<Vec<u8>, ThemeError> {
    let attr: Vec<(Vec<u8>, Value)> = attr.iter().map(|(k, v)| (k.clone(), text(v))).collect();
    attachment_link_value(ctx, attachment, &text(size), permalink, &attr)
}

fn attachment_link_value<C: ThemeContext>(
    ctx: &mut C,
    attachment: &Row,
    size: &Value,
    permalink: bool,
    attr: &[(Vec<u8>, Value)],
) -> Result<Vec<u8>, ThemeError> {
    attachment_link_with_text(ctx, attachment, size, permalink, &Value::Bool(false), attr)
}

/// wp_get_attachment_link( $id, $size, $permalink, false, $text, $attr ).
pub(crate) fn attachment_link_with_text<C: ThemeContext>(
    ctx: &mut C,
    attachment: &Row,
    size: &Value,
    permalink: bool,
    link_text_arg: &Value,
    attr: &[(Vec<u8>, Value)],
) -> Result<Vec<u8>, ThemeError> {
    let id = Value::String(field(attachment, "ID")).to_int();
    let Some(file_url) = crate::attachment::wp_get_attachment_url(ctx, id)? else {
        return Ok(b"Missing Attachment".to_vec());
    };
    let url = if permalink {
        wprs_feeds::permalinks::get_attachment_link(ctx, attachment)?
    } else {
        file_url
    };
    let mut link_text = if link_text_arg.to_bool() {
        match link_text_arg {
            Value::String(s) => s.clone(),
            Value::Int(n) => n.to_string().into_bytes(),
            Value::Bool(true) => b"1".to_vec(),
            _ => Vec::new(),
        }
    } else if size.to_bool() && !matches!(size, Value::String(s) if s == b"none") {
        crate::attachment::wp_get_attachment_image_value(ctx, id, size, attr, false)?
    } else {
        Vec::new()
    };
    if trim(&link_text).is_empty() {
        link_text = field(attachment, "post_title");
    }
    if trim(&link_text).is_empty() {
        let file = crate::attachment::attached_file(ctx, id)?.unwrap_or_default();
        let stem = pathinfo_filename(&file);
        link_text = crate::comments::esc_html(ctx, stem)?;
    }
    let mut initial_attrs = PhpArray::new();
    initial_attrs.insert(Key::from_bytes(b"href".to_vec()), Value::String(url));
    let filtered_attrs = wprs_hooks::apply_filters(
        ctx,
        "wp_get_attachment_link_attributes",
        Value::Array(initial_attrs),
        &[Value::Int(id)],
    );
    let mut link_attributes = Vec::new();
    if let Value::Array(arr) = filtered_attrs {
        for (k, v) in arr.iter() {
            let name_bytes = match k {
                Key::String(b) => b.clone(),
                Key::Int(n) => n.to_string().into_bytes(),
            };
            let val_bytes = v.to_string_bytes();
            let escaped_val = if name_bytes == b"href" {
                content::esc_url(ctx, &val_bytes)?
            } else {
                crate::classic::general::esc_attr(ctx, &val_bytes)?
            };
            let escaped_name = crate::classic::general::esc_attr(ctx, &name_bytes)?;
            link_attributes.push(b' ');
            link_attributes.extend(&escaped_name);
            link_attributes.extend(b"='");
            link_attributes.extend(&escaped_val);
            link_attributes.push(b'\'');
        }
    }
    let mut out = b"<a".to_vec();
    out.extend(&link_attributes);
    out.push(b'>');
    out.extend(&link_text);
    out.extend(b"</a>");
    let mut attr_arr = PhpArray::new();
    for (k, v) in attr {
        attr_arr.insert(Key::from_bytes(k.clone()), v.clone());
    }
    let filtered = wprs_hooks::apply_filters(
        ctx,
        "wp_get_attachment_link",
        Value::String(out),
        &[
            Value::Int(id),
            size.clone(),
            Value::Bool(permalink),
            Value::Bool(false),
            link_text_arg.clone(),
            Value::Array(attr_arr),
        ],
    );
    Ok(filtered.to_string_bytes())
}

/// Extract `src="..."` / `src='...'` URLs matching `#src=([\'"])(.+?)\1#is`.
fn extract_src_urls(html: &[u8]) -> Result<Vec<Vec<u8>>, ThemeError> {
    let matches = wprs_php::pcre::preg_match_all(br#"#src=(['"])(.+?)\1#is"#, html)
        .map_err(|e| ThemeError::Unsupported(format!("get_post_galleries regex: {e}")))?;
    let mut srcs = Vec::new();
    for g in matches {
        if let Some((s, e)) = g.get(2).copied().flatten() {
            srcs.push(html[s..e].to_vec());
        }
    }
    Ok(srcs)
}

fn push_unique_src(srcs: &mut Vec<Vec<u8>>, url: Vec<u8>) {
    if !srcs.contains(&url) {
        srcs.push(url);
    }
}

fn value_vec_to_php_array(items: Vec<Vec<u8>>) -> PhpArray {
    let mut arr = PhpArray::new();
    for (i, item) in items.into_iter().enumerate() {
        arr.insert(Key::Int(i as i64), Value::String(item));
    }
    arr
}

fn pcre_group<'a>(subject: &'a [u8], g: &wprs_php::pcre::Groups, idx: usize) -> &'a [u8] {
    g.get(idx)
        .copied()
        .flatten()
        .map_or(b"", |(s, e)| &subject[s..e])
}

/// wp-includes/media.php::get_post_galleries( $post, $html = true ).
pub fn get_post_galleries<C: ThemeContext>(
    ctx: &mut C,
    post_id: i64,
    html: bool,
) -> Result<Vec<Value>, ThemeError> {
    let post = if post_id == 0 {
        ctx.feed_state().post.clone()
    } else {
        crate::comments::get_post(ctx, post_id)?
    };
    let Some(post) = post else {
        return Ok(Vec::new());
    };
    let pid = wprs_query::wp_query::post_id(&post);
    let post_content = field(&post, "post_content");
    let registered = ctx.feed_state().shortcodes.registry.names();
    let has_sc =
        wprs_feeds::content::shortcodes::has_shortcode(&post_content, b"gallery", &registered)
            .map_err(|e| ThemeError::Unsupported(e.to_string()))?;
    let has_blk = crate::classic::post::has_block(b"gallery", &post_content);
    if !has_sc && !has_blk {
        return Ok(Vec::new());
    }

    let mut galleries: Vec<Value> = Vec::new();

    if has_sc {
        let pattern = [
            b"/".as_slice(),
            &wprs_feeds::content::shortcodes::get_shortcode_regex_source(&registered),
            b"/s",
        ]
        .concat();
        let matches = wprs_php::pcre::preg_match_all(&pattern, &post_content)
            .map_err(|e| ThemeError::Unsupported(format!("get_post_galleries shortcode: {e}")))?;
        for g in matches {
            if pcre_group(&post_content, &g, 2) != b"gallery" {
                continue;
            }
            let m0 = pcre_group(&post_content, &g, 0);
            let m1 = pcre_group(&post_content, &g, 1);
            let m3 = pcre_group(&post_content, &g, 3);
            let m6 = pcre_group(&post_content, &g, 6);

            let shortcode_attrs = wprs_feeds::content::shortcodes::shortcode_parse_atts(m3)
                .map_err(|e| ThemeError::Unsupported(e.to_string()))?;

            let gallery = if m1 == b"[" && m6 == b"]" {
                m0[1..m0.len() - 1].to_vec()
            } else {
                let mut effective_m3 = m3.to_vec();
                if shortcode_attrs.get(&key("id")).is_none() {
                    effective_m3.extend_from_slice(format!(" id=\"{pid}\"").as_bytes());
                }
                let effective_atts =
                    wprs_feeds::content::shortcodes::shortcode_parse_atts(&effective_m3)
                        .map_err(|e| ThemeError::Unsupported(e.to_string()))?;
                ctx.feed_state().shortcodes.gallery_instance += 1;
                let instance = ctx.feed_state().shortcodes.gallery_instance;
                let rendered = render(ctx, &effective_atts, instance)?;
                [m1, &rendered, m6].concat()
            };

            if html {
                galleries.push(Value::String(gallery));
            } else {
                let mut srcs = Vec::new();
                for s in extract_src_urls(&gallery)? {
                    push_unique_src(&mut srcs, s);
                }
                let mut merged = shortcode_attrs;
                merged.insert(key("src"), Value::Array(value_vec_to_php_array(srcs)));
                galleries.push(Value::Array(merged));
            }
        }
    }

    if has_blk {
        let blocks = wprs_blocks::parse_blocks(ctx, &post_content)
            .map_err(|e| ThemeError::Unsupported(format!("parse_blocks: {e}")))?;
        let mut queue = std::collections::VecDeque::from(blocks);
        while let Some(mut block) = queue.pop_front() {
            let has_inner_blocks = !block.inner_blocks.is_empty();
            let Some(ref block_name) = block.name else {
                continue;
            };
            if block_name != b"core/gallery" {
                if has_inner_blocks {
                    queue.extend(std::mem::take(&mut block.inner_blocks));
                }
                continue;
            }
            if has_inner_blocks && html {
                let mut combined = b"<figure>".to_vec();
                for (i, inner) in block.inner_blocks.iter().enumerate() {
                    if i > 0 {
                        combined.push(b' ');
                    }
                    combined.extend_from_slice(&inner.inner_html);
                }
                combined.extend_from_slice(b"</figure>");
                galleries.push(Value::String(combined));
                continue;
            }

            let mut srcs: Vec<Vec<u8>> = Vec::new();
            if has_inner_blocks {
                let mut ids_str: Vec<String> = Vec::new();
                for inner in &block.inner_blocks {
                    if let Value::Array(ref arr) = inner.attrs
                        && let Some(id_val) = arr.get(&key("id"))
                    {
                        let id = id_val.to_int();
                        ids_str.push(String::from_utf8_lossy(&bytes(Some(id_val))).into_owned());
                        if let Some(url) = crate::attachment::wp_get_attachment_url(ctx, id)? {
                            push_unique_src(&mut srcs, url);
                        }
                    }
                }
                let mut entry = PhpArray::new();
                entry.insert(key("ids"), text(ids_str.join(",").as_bytes()));
                entry.insert(key("src"), Value::Array(value_vec_to_php_array(srcs)));
                galleries.push(Value::Array(entry));
                continue;
            }

            if html {
                galleries.push(Value::String(std::mem::take(&mut block.inner_html)));
                continue;
            }

            let old_ids: Vec<Value> = match block.attrs {
                Value::Array(ref arr) => match arr.get(&key("ids")) {
                    Some(Value::Array(id_arr)) => id_arr.iter().map(|(_, v)| v.clone()).collect(),
                    _ => Vec::new(),
                },
                _ => Vec::new(),
            };
            if !old_ids.is_empty() {
                let mut ids_str: Vec<String> = Vec::new();
                for id_val in &old_ids {
                    let id = id_val.to_int();
                    ids_str.push(String::from_utf8_lossy(&bytes(Some(id_val))).into_owned());
                    if let Some(url) = crate::attachment::wp_get_attachment_url(ctx, id)? {
                        push_unique_src(&mut srcs, url);
                    }
                }
                let mut entry = PhpArray::new();
                entry.insert(key("ids"), text(ids_str.join(",").as_bytes()));
                entry.insert(key("src"), Value::Array(value_vec_to_php_array(srcs)));
                galleries.push(Value::Array(entry));
                continue;
            }

            for s in extract_src_urls(&block.inner_html)? {
                push_unique_src(&mut srcs, s);
            }
            let mut entry = PhpArray::new();
            entry.insert(key("src"), Value::Array(value_vec_to_php_array(srcs)));
            galleries.push(Value::Array(entry));
        }
    }

    let mut post_val = content::post_value(&post);
    if let Value::Object { properties, .. } = &mut post_val {
        for fld in ["ID", "post_parent", "menu_order"] {
            if let Some(val) = properties.get(&key(fld)) {
                let n = val.to_int();
                properties.insert(key(fld), Value::Int(n));
            }
        }
        properties.insert(key("filter"), text(b"raw"));
    }
    let mut galleries_arr = PhpArray::new();
    for (i, g) in galleries.into_iter().enumerate() {
        galleries_arr.insert(Key::Int(i as i64), g);
    }
    let filtered = wprs_hooks::apply_filters(
        ctx,
        "get_post_galleries",
        Value::Array(galleries_arr),
        &[post_val],
    );
    Ok(match filtered {
        Value::Array(arr) => arr.iter().map(|(_, v)| v.clone()).collect(),
        _ => Vec::new(),
    })
}

/// wp-includes/media.php::get_post_gallery( $post = 0, $html = true ).
pub fn get_post_gallery<C: ThemeContext>(
    ctx: &mut C,
    post_id: i64,
    html: bool,
) -> Result<Value, ThemeError> {
    let galleries = get_post_galleries(ctx, post_id, html)?;
    let gallery = galleries.first().cloned().unwrap_or(Value::Bool(false));
    let mut galleries_arr = PhpArray::new();
    for (i, g) in galleries.into_iter().enumerate() {
        galleries_arr.insert(Key::Int(i as i64), g);
    }
    Ok(wprs_hooks::apply_filters(
        ctx,
        "get_post_gallery",
        gallery,
        &[Value::Int(post_id), Value::Array(galleries_arr)],
    ))
}

/// wp-includes/media.php::get_post_galleries_images( $post = 0 ).
pub fn get_post_galleries_images<C: ThemeContext>(
    ctx: &mut C,
    post_id: i64,
) -> Result<Vec<Vec<Vec<u8>>>, ThemeError> {
    let galleries = get_post_galleries(ctx, post_id, false)?;
    let mut out = Vec::with_capacity(galleries.len());
    for g in galleries {
        let mut srcs = Vec::new();
        if let Value::Array(arr) = g
            && let Some(Value::Array(src_arr)) = arr.get(&key("src"))
        {
            for (_, v) in src_arr.iter() {
                srcs.push(bytes(Some(v)));
            }
        }
        out.push(srcs);
    }
    Ok(out)
}

/// wp-includes/media.php::get_post_gallery_images( $post = 0 ).
pub fn get_post_gallery_images<C: ThemeContext>(
    ctx: &mut C,
    post_id: i64,
) -> Result<Vec<Vec<u8>>, ThemeError> {
    let gallery = get_post_gallery(ctx, post_id, false)?;
    if let Value::Array(arr) = gallery
        && let Some(Value::Array(src_arr)) = arr.get(&key("src"))
    {
        return Ok(src_arr.iter().map(|(_, v)| bytes(Some(v))).collect());
    }
    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::{extract_src_urls, pathinfo_filename};
    use crate::attachment::implode_size;
    use wprs_php::{Key, PhpArray, Value};

    #[test]
    fn extract_src_urls_matches_php() {
        let html = br#"<img src="http://example.com/a.jpg" /><img SRC='http://example.com/b.jpg' /><img src="" />"#;
        assert_eq!(
            extract_src_urls(html).unwrap(),
            vec![
                b"http://example.com/a.jpg".to_vec(),
                b"http://example.com/b.jpg".to_vec(),
            ]
        );
    }

    #[test]
    fn pathinfo_filename_matches_php() {
        let cases: &[(&[u8], &[u8])] = &[
            (b"2026/05/photo.jpg", b"photo"),
            (b"2026/05/photo.tar.gz", b"photo.tar"),
            (b"2026/05/.hidden", b""),
            (b"2026/05/.foo.bar", b".foo"),
            (b"2026/05/noext", b"noext"),
            (b"2026/05/dot.", b"dot"),
            (b"", b""),
            (b"a/b/c/", b"c"),
            (b"a/b/c///", b"c"),
            (b"///", b""),
            (b"foo.bar/", b"foo"),
        ];
        for (input, expected) in cases {
            assert_eq!(pathinfo_filename(input), *expected);
        }
    }

    #[test]
    fn implode_size_matches_php() {
        let empty = PhpArray::new();
        assert_eq!(implode_size(&empty).unwrap(), b"");

        let mut pair = PhpArray::new();
        pair.insert(Key::Int(0), Value::Int(200));
        pair.insert(Key::Int(1), Value::Int(150));
        assert_eq!(implode_size(&pair).unwrap(), b"200x150");

        let mut mixed = PhpArray::new();
        mixed.insert(Key::Int(0), Value::String(b"200".to_vec()));
        mixed.insert(Key::Int(1), Value::Int(150));
        mixed.insert(Key::Int(2), Value::Bool(true));
        mixed.insert(Key::Int(3), Value::Bool(false));
        mixed.insert(Key::Int(4), Value::Null);
        assert_eq!(implode_size(&mixed).unwrap(), b"200x150x1xx");
    }
}
