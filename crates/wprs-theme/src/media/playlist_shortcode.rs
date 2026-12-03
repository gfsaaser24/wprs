//! media.php::wp_playlist_shortcode, wp_playlist_scripts, and
//! wp_underscore_playlist_templates.
use crate::widgets::unsupported;
use crate::{ThemeContext, ThemeError};
use wprs_feeds::content;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::Row;

/// wp_underscore_playlist_templates() output (without the trailing tab before `<?php`).
pub const TEMPLATES: &str = include_str!("../playlist_templates.html");

/// wp_underscore_playlist_templates(): exact Underscore templates for playlists.
pub fn wp_underscore_playlist_templates() -> &'static str {
    concat!(include_str!("../playlist_templates.html"), "\t")
}

/// wp_playlist_shortcode's static $is_loaded: wp_playlist_scripts ran.
#[derive(Debug, Default)]
struct ScriptsLoaded(bool);

/// The first playlist ran wp_playlist_scripts, so wp_footer prints
/// wp_underscore_playlist_templates.
pub fn templates_loaded<C: ThemeContext>(ctx: &mut C) -> bool {
    ctx.theme_state()
        .features
        .get::<ScriptsLoaded>()
        .is_some_and(|loaded| loaded.0)
}

/// wp_playlist_scripts( $type ): enqueue wp-mediaelement style and wp-playlist
/// script, and schedule wp_underscore_playlist_templates in wp_footer/admin_footer.
pub fn wp_playlist_scripts<C: ThemeContext>(ctx: &mut C, _playlist_type: &str) {
    ctx.theme_state().features.get_mut::<ScriptsLoaded>().0 = true;
    let styles = &mut ctx.render_state().enqueued_styles;
    if !styles.iter().any(|h| h == "wp-mediaelement") {
        styles.push("wp-mediaelement".into());
    }
    let scripts = &mut ctx.theme_state().enqueued_scripts;
    if !scripts.iter().any(|h| h == "wp-playlist") {
        scripts.push("wp-playlist".into());
    }
}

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
fn field(row: &Row, name: &str) -> Vec<u8> {
    content::field(row, name)
}
fn json(value: &[u8]) -> Result<String, ThemeError> {
    let value = std::str::from_utf8(value)
        .map_err(|_| ThemeError::Unsupported("playlist data outside UTF-8".into()))?;
    Ok(wprs_scripts::json_string(value))
}
/// wp_validate_boolean().
fn validate_boolean(value: Option<&Value>) -> bool {
    match value {
        Some(Value::String(s)) if s.eq_ignore_ascii_case(b"false") => false,
        Some(v) => v.to_bool(),
        None => false,
    }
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

/// Append SQL ORDER BY for standard WP_Query orderby values used in playlists.
/// Returns `false` when the requested orderby is unsupported.
fn append_orderby(
    sql: &mut String,
    orderby: &[u8],
    order: &str,
    include_joined: Option<&str>,
) -> bool {
    match orderby {
        b"post__in" if include_joined.is_some() => {
            if let Some(joined) = include_joined {
                sql.push_str(&format!(" ORDER BY FIELD( ID, {joined} )"));
            }
            true
        }
        b"menu_order ID" => {
            sql.push_str(&format!(" ORDER BY menu_order {order}, ID {order}"));
            true
        }
        b"menu_order" => {
            sql.push_str(&format!(" ORDER BY menu_order {order}"));
            true
        }
        b"ID" => {
            sql.push_str(&format!(" ORDER BY ID {order}"));
            true
        }
        b"title" => {
            sql.push_str(&format!(" ORDER BY post_title {order}"));
            true
        }
        b"date" | b"post_date" => {
            sql.push_str(&format!(" ORDER BY post_date {order}"));
            true
        }
        b"modified" => {
            sql.push_str(&format!(" ORDER BY post_modified {order}"));
            true
        }
        b"none" => true,
        _ => false,
    }
}

/// wp_playlist_shortcode( $attr ).
pub fn wp_playlist_shortcode<C: ThemeContext>(
    ctx: &mut C,
    attr: &PhpArray,
) -> Result<Vec<u8>, ThemeError> {
    render(ctx, attr)
}

/// wp_playlist_shortcode's static $instance.
#[derive(Debug, Default)]
struct PlaylistInstance(i64);

/// wp_playlist_shortcode( $attr ).
pub fn render<C: ThemeContext>(ctx: &mut C, attr: &PhpArray) -> Result<Vec<u8>, ThemeError> {
    let instance = {
        let inst = ctx.theme_state().features.get_mut::<PlaylistInstance>();
        inst.0 += 1;
        inst.0
    };
    for hook in [
        "wp_get_attachment_id3_keys",
        "wp_get_attachment_link",
        "wp_get_attachment_link_attributes",
        "attachment_link",
        "get_attached_file",
        "wp_get_attachment_url",
        "wp_get_attachment_metadata",
        "wp_mime_type_icon",
        "mime_types",
        "icon_dir",
        "icon_dir_uri",
        "icon_dirs",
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
        "post_playlist",
        text(b""),
        &[Value::Array(attr.clone()), Value::Int(instance)],
    );
    if override_out.to_bool() {
        return Ok(override_out.to_string_bytes());
    }
    let post_id = post
        .as_ref()
        .map_or(0, |p| Value::String(field(p, "ID")).to_int());
    let mut defaults = PhpArray::new();
    for (name, value) in [
        ("type", text(b"audio")),
        ("order", text(b"ASC")),
        ("orderby", text(b"menu_order ID")),
        ("id", Value::Int(post_id)),
        ("include", text(b"")),
        ("exclude", text(b"")),
        ("style", text(b"light")),
        ("tracklist", Value::Bool(true)),
        ("tracknumbers", Value::Bool(true)),
        ("images", Value::Bool(true)),
        ("artists", Value::Bool(true)),
    ] {
        defaults.insert(key(name), value);
    }
    let atts = wprs_feeds::content::shortcodes::shortcode_atts(ctx, defaults, &attr, "playlist")?;
    let get = |name: &str| bytes(atts.get(&key(name)));
    let id = Value::String(get("id")).to_int();
    // Anything but 'audio' is 'video'.
    let kind = if get("type") == b"audio" {
        "audio"
    } else {
        "video"
    };
    let order = match get("order").to_ascii_uppercase().as_slice() {
        b"DESC" => "DESC",
        _ => "ASC",
    };
    let include = get("include");
    let p = ctx.table_prefix();
    let mut sql = format!(
        "SELECT * FROM {p}posts WHERE post_type = 'attachment' AND post_status = 'inherit' AND post_mime_type LIKE '{kind}/%'"
    );
    let mut unordered = false;
    let parent_check = if !empty(&include) {
        // get_posts( include ): post__in, posts_per_page = count( $include ).
        let list = id_list(&include);
        if list.is_empty() {
            return Ok(Vec::new());
        }
        let joined = list
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(",");
        sql.push_str(&format!(" AND ID IN ({joined})"));
        if !append_orderby(&mut sql, &get("orderby"), order, Some(&joined)) {
            unordered = true;
        }
        sql.push_str(&format!(" LIMIT 0, {}", list.len()));
        0
    } else if !empty(&get("exclude")) {
        sql.push_str(&format!(" AND post_parent = {id}"));
        let list = id_list(&get("exclude"));
        if !list.is_empty() {
            let joined = list
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(",");
            sql.push_str(&format!(" AND ID NOT IN ({joined})"));
        }
        if !append_orderby(&mut sql, &get("orderby"), order, None) {
            unordered = true;
        }
        id
    } else {
        // get_children( post_parent ).
        sql.push_str(&format!(" AND post_parent = {id}"));
        if !append_orderby(&mut sql, &get("orderby"), order, None) {
            unordered = true;
        }
        id
    };
    if parent_check != 0 {
        // current_user_can( 'read_post' ) and post_password_required() of the parent.
        let Some(parent) = crate::comments::get_post(ctx, parent_check)? else {
            return Ok(Vec::new());
        };
        if !ctx.theme_can("read_post", &[Value::Int(parent_check)])? {
            return Ok(Vec::new());
        }
        if !field(&parent, "post_password").is_empty() {
            return unsupported("playlist shortcode for password-protected parents");
        }
    }
    let attachments = ctx.query_rows(&sql)?;
    if attachments.is_empty() {
        return Ok(Vec::new());
    }
    if unordered {
        return unsupported("playlist shortcode orderings");
    }
    if ctx
        .feed_state()
        .wp_query
        .as_ref()
        .is_some_and(|q| q.flags.is_feed)
    {
        let mut out = b"\n".to_vec();
        for attachment in &attachments {
            let link = crate::gallery_shortcode::attachment_link(
                ctx,
                attachment,
                b"thumbnail",
                false,
                &[],
            )?;
            out.extend(link);
            out.push(b'\n');
        }
        return Ok(out);
    }
    // No $content_width: the default 640x360 player.
    let theme_width = 640;
    // $theme_height: rescaled by each video track with dimensions; the
    // player uses the last value.
    let mut theme_height = 360.0_f64;
    let mut data = format!("{{\"type\":\"{kind}\"");
    for name in ["tracklist", "tracknumbers", "images", "artists"] {
        data.push_str(&format!(
            ",\"{name}\":{}",
            validate_boolean(atts.get(&key(name)))
        ));
    }
    data.push_str(",\"tracks\":[");
    // `if ( $atts['images'] )`: the raw attribute's truthiness.
    let images = atts.get(&key("images")).is_some_and(Value::to_bool);
    let mut items = Vec::new();
    for (index, attachment) in attachments.iter().enumerate() {
        let att_id = Value::String(field(attachment, "ID")).to_int();
        let Some(url) = crate::attachment::wp_get_attachment_url(ctx, att_id)? else {
            return unsupported("playlist tracks without a file URL");
        };
        let mime =
            wprs_media::mime::check_filetype(&url, wprs_media::mime::MIME_TYPES).map(|(_, t)| t);
        if index > 0 {
            data.push(',');
        }
        data.push_str(&format!(
            "{{\"src\":{},\"type\":{},\"title\":{},\"caption\":{},\"description\":{},\"meta\":",
            json(&url)?,
            match mime {
                Some(t) => json(t.as_bytes())?,
                None => "false".into(),
            },
            json(&field(attachment, "post_title"))?,
            json(&field(attachment, "post_excerpt"))?,
            json(&field(attachment, "post_content"))?,
        ));
        // wp_get_attachment_id3_keys( $attachment ) ('display').
        let meta = crate::attachment::wp_get_attachment_metadata(ctx, att_id)?;
        let mut fields = Vec::new();
        if let Some(meta) = &meta {
            for name in ["artist", "album", "genre", "year", "length_formatted"] {
                match meta.get(&key(name)) {
                    Some(v) if v.to_bool() => {
                        let value = match v {
                            Value::String(s) => json(s)?,
                            Value::Int(n) => n.to_string(),
                            _ => return unsupported("structured ID3 metadata in playlists"),
                        };
                        fields.push(format!("{}:{value}", json(name.as_bytes())?));
                    }
                    _ => {}
                }
            }
        }
        // An empty PHP array encodes as a JSON list.
        if fields.is_empty() {
            data.push_str("[]");
        } else {
            data.push('{');
            data.push_str(&fields.join(","));
            data.push('}');
        }
        if kind == "video"
            && let Some(meta) = &meta
            && !meta.is_empty()
        {
            let dim = |name: &str| -> Result<Option<(String, f64)>, ThemeError> {
                match meta.get(&key(name)) {
                    Some(Value::Int(n)) if *n != 0 => Ok(Some((n.to_string(), *n as f64))),
                    Some(Value::String(s)) if !empty(s) => {
                        let num = Value::String(s.clone()).to_float();
                        Ok(Some((json(s)?, num)))
                    }
                    Some(v) if !v.to_bool() => Ok(None),
                    None => Ok(None),
                    Some(_) => unsupported("non-integer video dimensions in playlists"),
                }
            };
            let (width_json, height_json) = match (dim("width")?, dim("height")?) {
                (Some((w_json, w_num)), Some((h_json, h_num))) => {
                    theme_height = (h_num * f64::from(theme_width) / w_num).round();
                    (w_json, h_json)
                }
                _ => ("640".into(), "360".into()),
            };
            // round() returns an integral float, which json_encode writes
            // without a fraction (no JSON_PRESERVE_ZERO_FRACTION).
            data.push_str(&format!(
                ",\"dimensions\":{{\"original\":{{\"width\":{width_json},\"height\":{height_json}}},\"resized\":{{\"width\":{theme_width},\"height\":{}}}}}",
                theme_height as i64
            ));
        }
        if images {
            let thumb = ctx.query_column(&format!(
                "SELECT meta_value FROM {p}postmeta WHERE post_id = {att_id} AND meta_key = '_thumbnail_id' ORDER BY meta_id LIMIT 1"
            ))?;
            if let Some(thumb_id) = thumb.first().filter(|v| !empty(v)) {
                // list( $src, $width, $height ) = wp_get_attachment_image_src(
                // $thumb_id, 'full' ) and then 'thumbnail'.
                let thumb_id = Value::String(thumb_id.clone()).to_int();
                if let Some((src, width, height)) =
                    crate::attachment::wp_get_attachment_image_src(ctx, thumb_id, b"full")?
                {
                    data.push_str(&format!(
                        ",\"image\":{{\"src\":{},\"width\":{width},\"height\":{height}}}",
                        json(&src)?
                    ));
                }
                if let Some((src, width, height)) =
                    crate::attachment::wp_get_attachment_image_src(ctx, thumb_id, b"thumbnail")?
                {
                    data.push_str(&format!(
                        ",\"thumb\":{{\"src\":{},\"width\":{width},\"height\":{height}}}",
                        json(&src)?
                    ));
                }
            } else {
                let file = crate::attachment::attached_file(ctx, att_id)?.unwrap_or_default();
                let icon = mime_type_icon(ctx, &file, &field(attachment, "post_mime_type"))?;
                let icon = format!("{{\"src\":{},\"width\":48,\"height\":64}}", json(&icon)?);
                data.push_str(&format!(",\"image\":{icon},\"thumb\":{icon}"));
            }
        }
        data.push('}');
        // wp_get_attachment_link( $att_id ) for the noscript list.
        let link =
            crate::gallery_shortcode::attachment_link(ctx, attachment, b"thumbnail", false, &[])?;
        items.push([b"<li>".as_slice(), &link, b"</li>"].concat());
    }
    data.push_str("]}");
    // The first playlist runs do_action( 'wp_playlist_scripts', $atts['type'], $atts['style'] ).
    if !templates_loaded(ctx) {
        let style_arg = get("style");
        wprs_hooks::do_action(
            ctx,
            "wp_playlist_scripts",
            &[text(kind.as_bytes()), text(&style_arg)],
        );
        wp_playlist_scripts(ctx, kind);
    }
    let safe_style = content::esc_attr(ctx, &get("style"))?;
    let style = String::from_utf8_lossy(&safe_style);
    let mut out = if kind == "audio" {
        format!(
            "<div class=\"wp-playlist wp-audio-playlist wp-playlist-{style}\">\n\t\t\t<div class=\"wp-playlist-current-item\"></div>\n\t\t<audio controls=\"controls\" preload=\"none\" width=\"{theme_width}\"\n\t\t\t></audio>\n"
        )
    } else {
        format!(
            "<div class=\"wp-playlist wp-video-playlist wp-playlist-{style}\">\n\t\t<video controls=\"controls\" preload=\"none\" width=\"{theme_width}\"\n\t\t height=\"{}\"\t></video>\n",
            theme_height as i64
        )
    }
    .into_bytes();
    out.extend(b"\t<div class=\"wp-playlist-next\"></div>\n\t<div class=\"wp-playlist-prev\"></div>\n\t<noscript>\n\t<ol>\n\t\t");
    for item in items {
        out.extend(item);
    }
    out.extend(b"\t</ol>\n\t</noscript>\n\t<script type=\"application/json\" class=\"wp-playlist-script\">");
    out.extend(data.as_bytes());
    out.extend(b"</script>\n</div>\n\t");
    Ok(out)
}

/// wp_mime_type_icon( $id, '.svg' ): the core audio or video icon.
fn mime_type_icon<C: ThemeContext>(
    ctx: &mut C,
    _file: &[u8],
    mime: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    let icon: &[u8] = if mime.starts_with(b"audio/") {
        b"audio"
    } else if mime.starts_with(b"video/") {
        b"video"
    } else {
        return unsupported("playlist icons for other types");
    };
    let site = wprs_options::get(ctx, "siteurl", None)?;
    let site = bytes(Some(&site));
    Ok([
        site.as_slice(),
        b"/wp-includes/images/media/",
        icon,
        b".svg",
    ]
    .concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn underscore_templates_match_php_boundaries() {
        let html = wp_underscore_playlist_templates();
        assert!(
            html.starts_with("<script type=\"text/html\" id=\"tmpl-wp-playlist-current-item\">\n")
        );
        assert!(html.contains("<script type=\"text/html\" id=\"tmpl-wp-playlist-item\">\n"));
        assert!(html.ends_with("</script>\n\t"));
    }

    #[test]
    fn orderby_clause_builder() {
        let mut sql = String::new();
        assert!(append_orderby(&mut sql, b"post__in", "ASC", Some("1,2")));
        assert_eq!(sql, " ORDER BY FIELD( ID, 1,2 )");

        let mut sql = String::new();
        assert!(!append_orderby(&mut sql, b"post__in", "ASC", None));

        let mut sql = String::new();
        assert!(append_orderby(&mut sql, b"ID", "DESC", None));
        assert_eq!(sql, " ORDER BY ID DESC");

        let mut sql = String::new();
        assert!(append_orderby(&mut sql, b"none", "ASC", None));
        assert_eq!(sql, "");
    }
}
