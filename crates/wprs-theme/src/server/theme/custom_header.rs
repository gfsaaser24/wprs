//! theme.php: the custom header (image, video and markup) functions. The
//! default header list is request state; choosing one at random is not
//! reproducible, so a request that would pick from a non-empty list stops.
use crate::Ctx;
use crate::login::{esc_attr, esc_url, sanitize_url, set_url_scheme};
use crate::theme_functions as tf;
use wprs_php::{Key, PhpArray, Value};
use wprs_theme::ThemeContext;
use wprs_theme::classic::supports;

type Result<T> = std::result::Result<T, String>;

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn string(bytes: impl Into<Vec<u8>>) -> Value {
    Value::String(bytes.into())
}

/// `$_wp_default_headers`
#[derive(Debug, Default)]
pub(crate) struct DefaultHeaders(PhpArray);

fn default_headers(ctx: &mut Ctx) -> &mut PhpArray {
    &mut ctx.theme_state().features.get_mut::<DefaultHeaders>().0
}

fn theme_error(e: wprs_theme::ThemeError) -> String {
    e.to_string()
}

/// Forget the registered headers (a fresh `$_wp_default_headers`).
pub(crate) fn reset_default_headers(ctx: &mut Ctx) {
    *default_headers(ctx) = PhpArray::new();
}

/// register_default_headers( $headers )
pub(crate) fn register_default_headers(ctx: &mut Ctx, headers: &Value) {
    let existing = default_headers(ctx).clone();
    let mut merged = PhpArray::new();
    let mut next = 0;
    let additional = match headers {
        Value::Array(a) => a.clone(),
        Value::Null => PhpArray::new(),
        other => {
            let mut a = PhpArray::new();
            a.insert(Key::Int(0), other.clone());
            a
        }
    };
    for array in [&existing, &additional] {
        for (k, v) in array.iter() {
            match k {
                Key::Int(_) => {
                    merged.insert(Key::Int(next), v.clone());
                    next += 1;
                }
                k => merged.insert(k.clone(), v.clone()),
            }
        }
    }
    *default_headers(ctx) = merged;
}

/// unregister_default_headers( $header ): `None` is null.
pub(crate) fn unregister_default_headers(ctx: &mut Ctx, header: &Value) -> Option<bool> {
    match header {
        Value::Array(list) => {
            for (_, h) in list.iter() {
                unregister_default_headers(ctx, h);
            }
            None
        }
        other => {
            let k = match other {
                Value::String(s) => Key::from_bytes(s.clone()),
                Value::Int(n) => Key::Int(*n),
                _ => return Some(false),
            };
            let headers = default_headers(ctx);
            if headers.get(&k).is_some_and(|v| *v != Value::Null) {
                headers.remove(&k);
                Some(true)
            } else {
                Some(false)
            }
        }
    }
}

/// get_uploaded_header_images(): none of the fixture's attachments is a
/// custom header of the active theme.
pub(crate) fn get_uploaded_header_images(ctx: &mut Ctx) -> Result<Value> {
    let stylesheet = tf::get_stylesheet(ctx)?;
    use wprs_query::QueryContext;
    let p = ctx.table_prefix();
    let rows = ctx
        .query_rows(&format!(
            "SELECT COUNT(*) AS n FROM {p}postmeta WHERE meta_key = '_wp_attachment_is_custom_header' AND meta_value = '{}'",
            String::from_utf8_lossy(&stylesheet).replace('\\', "\\\\").replace('\'', "''")
        ))
        .map_err(|e| e.to_string())?;
    let count: i64 = rows
        .first()
        .and_then(|r| {
            String::from_utf8_lossy(&wprs_feeds::content::field(r, "n"))
                .parse()
                .ok()
        })
        .unwrap_or(0);
    if count > 0 {
        return Err("uploaded custom header attachments".into());
    }
    Ok(Value::Array(PhpArray::new()))
}

/// `vsprintf( $format, array( template URI, stylesheet URI ) )`.
fn vsprintf_uris(ctx: &mut Ctx, format: &[u8]) -> Result<Vec<u8>> {
    let template = tf::get_template_directory_uri(ctx)?;
    let stylesheet = tf::get_stylesheet_directory_uri(ctx)?;
    crate::theme_functions::sprintf_uris(format, &[template, stylesheet])
}

/// _get_random_header_data(): an empty header list gives an empty object.
fn get_random_header_data(ctx: &mut Ctx) -> Result<PhpArray> {
    let header_image_mod = tf::get_theme_mod(ctx, "header_image", string(""))?;
    let headers_present = !default_headers(ctx).is_empty();
    if header_image_mod == string("random-uploaded-image") {
        if get_uploaded_header_images(ctx)? != Value::Array(PhpArray::new()) {
            return Err("random uploaded header".into());
        }
    } else if headers_present {
        let random_default = header_image_mod == string("random-default-image")
            || supports::current_theme_supports(ctx, "custom-header", &[string("random-default")])
                .map_err(theme_error)?;
        if random_default {
            return Err("random default header".into());
        }
    }
    Ok(PhpArray::new())
}

/// get_custom_header(): the header object as an array.
pub(crate) fn get_custom_header(ctx: &mut Ctx) -> Result<PhpArray> {
    let data: Value = if tf::is_random_header_image(ctx, "any")? {
        Value::Array(get_random_header_data(ctx)?)
    } else {
        let mut data = tf::get_theme_mod(ctx, "header_image_data", Value::Bool(false))?;
        let default_image = [string("default-image")];
        if !data.to_bool()
            && supports::current_theme_supports(ctx, "custom-header", &default_image)
                .map_err(theme_error)?
        {
            let url_format = supports::get_theme_support(ctx, "custom-header", &default_image);
            let Value::String(url_format) = url_format else {
                return Err("non-string default header image".into());
            };
            let url = vsprintf_uris(ctx, &url_format)?;
            let mut built = PhpArray::new();
            built.insert(key("url"), string(url.clone()));
            built.insert(key("thumbnail_url"), string(url.clone()));
            let defaults = default_headers(ctx).clone();
            for (_, default_header) in defaults.iter() {
                let Value::Array(default_header) = default_header else {
                    continue;
                };
                let Some(Value::String(format)) = default_header.get(&key("url")) else {
                    return Err("default header without a string url".into());
                };
                let candidate = vsprintf_uris(ctx, format)?;
                if candidate == url {
                    let mut chosen = default_header.clone();
                    chosen.insert(key("url"), string(candidate));
                    if let Some(Value::String(thumb)) = chosen.get(&key("thumbnail_url")).cloned() {
                        chosen.insert(key("thumbnail_url"), string(vsprintf_uris(ctx, &thumb)?));
                    }
                    built = chosen;
                    break;
                }
            }
            data = Value::Array(built);
        }
        data
    };
    let support = |ctx: &mut Ctx, name: &str| {
        supports::get_theme_support(ctx, "custom-header", &[string(name)])
    };
    let mut defaults = PhpArray::new();
    defaults.insert(key("url"), string(""));
    defaults.insert(key("thumbnail_url"), string(""));
    defaults.insert(key("width"), support(ctx, "width"));
    defaults.insert(key("height"), support(ctx, "height"));
    defaults.insert(key("video"), support(ctx, "video"));
    let data = match data {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    };
    let mut header = PhpArray::new();
    let mut next = 0;
    for array in [&defaults, &data] {
        for (k, v) in array.iter() {
            match k {
                Key::Int(_) => {
                    header.insert(Key::Int(next), v.clone());
                    next += 1;
                }
                k => header.insert(k.clone(), v.clone()),
            }
        }
    }
    for dimension in ["width", "height"] {
        let value = header.get(&key(dimension)).cloned().unwrap_or(Value::Null);
        header.insert(key(dimension), wprs_php::functions::absint(&value));
    }
    Ok(header)
}

fn php_empty(value: Option<&Value>) -> bool {
    value.is_none_or(|v| !v.to_bool())
}

/// get_header_video_url(): `None` is false.
pub(crate) fn get_header_video_url(ctx: &mut Ctx) -> Result<Option<Vec<u8>>> {
    let id_value = tf::get_theme_mod(ctx, "header_video", Value::Bool(false))?;
    let id = wprs_php::functions::absint(&id_value).to_int();
    let url = if id != 0 {
        match wprs_theme::classic::post::wp_get_attachment_url(ctx, id).map_err(theme_error)? {
            Some(url) => Value::String(url),
            None => Value::Bool(false),
        }
    } else {
        tf::get_theme_mod(ctx, "external_header_video", Value::Bool(false))?
    };
    let url = wprs_hooks::apply_filters(ctx, "get_header_video_url", url, &[]);
    if id == 0 && !url.to_bool() {
        return Ok(None);
    }
    let text = match &url {
        Value::String(s) => s.clone(),
        Value::Bool(false) | Value::Null => Vec::new(),
        other => other.to_string_bytes(),
    };
    let url = set_url_scheme(ctx, &text, None)?;
    Ok(Some(sanitize_url(ctx, &url)?))
}

/// has_header_video()
pub(crate) fn has_header_video(ctx: &mut Ctx) -> Result<bool> {
    Ok(get_header_video_url(ctx)?.is_some_and(|u| !u.is_empty() && u != b"0"))
}

/// the_header_video_url(): the URL it prints.
pub(crate) fn the_header_video_url(ctx: &mut Ctx) -> Result<Vec<u8>> {
    match get_header_video_url(ctx)? {
        Some(video) if !video.is_empty() && video != b"0" => esc_url(ctx, &video),
        _ => Ok(Vec::new()),
    }
}

/// is_header_video_active(): a `video-active-callback` is not supported.
pub(crate) fn is_header_video_active(ctx: &mut Ctx) -> Result<Value> {
    let video = supports::get_theme_support(ctx, "custom-header", &[string("video")]);
    if !video.to_bool() {
        return Ok(Value::Bool(false));
    }
    let callback =
        supports::get_theme_support(ctx, "custom-header", &[string("video-active-callback")]);
    if callback.to_bool() {
        return Err("video-active-callback".into());
    }
    Ok(wprs_hooks::apply_filters(
        ctx,
        "is_header_video_active",
        Value::Bool(true),
        &[],
    ))
}

/// has_custom_header()
pub(crate) fn has_custom_header(ctx: &mut Ctx) -> Result<bool> {
    if tf::has_header_image(ctx)? {
        return Ok(true);
    }
    Ok(has_header_video(ctx)? && is_header_video_active(ctx)?.to_bool())
}

fn header_video_mime(video_url: &[u8]) -> String {
    let lower = String::from_utf8_lossy(video_url).to_ascii_lowercase();
    let youtube = ["http://", "https://"].iter().any(|scheme| {
        lower.strip_prefix(scheme).is_some_and(|rest| {
            let rest = rest.strip_prefix("www.").unwrap_or(rest);
            rest.starts_with("youtube.com/watch") || rest.starts_with("youtu.be/")
        })
    });
    if youtube {
        return "video/x-youtube".into();
    }
    // wp_check_filetype( $video_url, wp_get_mime_types() )
    wprs_media::mime::check_filetype(video_url, wprs_media::mime::MIME_TYPES)
        .map(|(_, mime)| mime.to_string())
        .unwrap_or_default()
}

/// get_header_video_settings(): the settings array.
pub(crate) fn get_header_video_settings(ctx: &mut Ctx) -> Result<Value> {
    let header = get_custom_header(ctx)?;
    let video_url = get_header_video_url(ctx)?;
    let poster = tf::get_header_image(ctx)?;
    let mut settings = PhpArray::new();
    settings.insert(key("mimeType"), string(""));
    settings.insert(
        key("posterUrl"),
        poster.map_or(Value::Bool(false), Value::String),
    );
    settings.insert(
        key("videoUrl"),
        video_url.clone().map_or(Value::Bool(false), Value::String),
    );
    let dimension =
        |name: &str| wprs_php::functions::absint(header.get(&key(name)).unwrap_or(&Value::Null));
    settings.insert(key("width"), dimension("width"));
    settings.insert(key("height"), dimension("height"));
    settings.insert(key("minWidth"), Value::Int(900));
    settings.insert(key("minHeight"), Value::Int(500));
    let mut l10n = PhpArray::new();
    l10n.insert(key("pause"), string("Pause"));
    l10n.insert(key("play"), string("Play"));
    l10n.insert(key("pauseSpeak"), string("Video is paused."));
    l10n.insert(key("playSpeak"), string("Video is playing."));
    settings.insert(key("l10n"), Value::Array(l10n));
    let mime = header_video_mime(video_url.as_deref().unwrap_or(b""));
    if !mime.is_empty() {
        settings.insert(key("mimeType"), string(mime));
    }
    Ok(wprs_hooks::apply_filters(
        ctx,
        "header_video_settings",
        Value::Array(settings),
        &[],
    ))
}

/// get_header_image_tag( $attr ): headers without an attachment (default
/// images and external URLs); an attachment header needs srcset markup.
pub(crate) fn get_header_image_tag(ctx: &mut Ctx, attr: &PhpArray) -> Result<Vec<u8>> {
    let header = get_custom_header(ctx)?;
    let url = tf::get_header_image(ctx)?;
    let Some(url) = url.filter(|u| !u.is_empty() && u != b"0") else {
        return Ok(Vec::new());
    };
    if !php_empty(header.get(&key("attachment_id"))) {
        return Err("a header image attachment".into());
    }
    let width = wprs_php::functions::absint(header.get(&key("width")).unwrap_or(&Value::Null));
    let height = wprs_php::functions::absint(header.get(&key("height")).unwrap_or(&Value::Null));
    let mut defaults = PhpArray::new();
    defaults.insert(key("src"), string(url));
    defaults.insert(key("width"), width);
    defaults.insert(key("height"), height);
    defaults.insert(key("alt"), string(""));
    let mut merged = PhpArray::new();
    let mut next = 0;
    for array in [&defaults, attr] {
        for (k, v) in array.iter() {
            match k {
                Key::Int(_) => {
                    merged.insert(Key::Int(next), v.clone());
                    next += 1;
                }
                k => merged.insert(k.clone(), v.clone()),
            }
        }
    }
    let mut attr = merged;
    let loading = wprs_feeds::media::wp_get_loading_optimization_attributes(
        ctx,
        "img",
        &attr,
        &string("get_header_image_tag"),
    )
    .map_err(|e| e.to_string())?;
    for (k, v) in loading.iter() {
        attr.insert(k.clone(), v.clone());
    }
    for name in ["loading", "fetchpriority", "decoding"] {
        if attr.get(&key(name)).is_some_and(|v| *v != Value::Null)
            && !attr.get(&key(name)).unwrap().to_bool()
        {
            attr.remove(&key(name));
        }
    }
    let header_obj = Value::Object {
        class: "stdClass".into(),
        properties: header.clone(),
    };
    let filtered = wprs_hooks::apply_filters(
        ctx,
        "get_header_image_tag_attributes",
        Value::Array(attr),
        std::slice::from_ref(&header_obj),
    );
    let Value::Array(attr) = filtered else {
        return Err("non-array get_header_image_tag_attributes".into());
    };
    let mut escaped = PhpArray::new();
    for (k, v) in attr.iter() {
        let text = match v {
            Value::String(s) => s.clone(),
            Value::Null | Value::Bool(false) => Vec::new(),
            other => other.to_string_bytes(),
        };
        escaped.insert(k.clone(), string(esc_attr(ctx, &text)?));
    }
    let mut html = b"<img".to_vec();
    for (k, v) in escaped.iter() {
        let name = match k {
            Key::Int(n) => n.to_string().into_bytes(),
            Key::String(s) => s.clone(),
        };
        html.push(b' ');
        html.extend(name);
        html.extend_from_slice(b"=\"");
        if let Value::String(v) = v {
            html.extend(v);
        }
        html.push(b'"');
    }
    html.extend_from_slice(b" />");
    let filtered = wprs_hooks::apply_filters(
        ctx,
        "get_header_image_tag",
        Value::String(html),
        &[header_obj, Value::Array(escaped)],
    );
    match filtered {
        Value::String(s) => Ok(s),
        _ => Err("non-string get_header_image_tag".into()),
    }
}

/// get_custom_header_markup()
pub(crate) fn get_custom_header_markup(ctx: &mut Ctx) -> Result<Vec<u8>> {
    if !has_custom_header(ctx)? && !wprs_theme::customize_preview::is_active(ctx) {
        return Ok(Vec::new());
    }
    let tag = get_header_image_tag(ctx, &PhpArray::new())?;
    Ok([
        b"<div id=\"wp-custom-header\" class=\"wp-custom-header\">".as_slice(),
        &tag,
        b"</div>",
    ]
    .concat())
}
