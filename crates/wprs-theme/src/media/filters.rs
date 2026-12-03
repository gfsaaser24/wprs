//! Hook-faithful `wp-includes/media.php` helpers: each applies the filters the
//! PHP function applies and returns the filtered PHP value.

use crate::ThemeContext;
use wprs_hooks::apply_filters;
use wprs_php::{Key, PhpArray, Value};

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn list(items: Vec<Value>) -> Value {
    let mut arr = PhpArray::new();
    for (i, item) in items.into_iter().enumerate() {
        arr.insert(Key::Int(i as i64), item);
    }
    Value::Array(arr)
}

fn strings(items: &[&str]) -> Value {
    list(items.iter().map(|s| text(s)).collect())
}

/// `wp_get_audio_extensions()`.
pub fn wp_get_audio_extensions<C: ThemeContext>(ctx: &mut C) -> Value {
    apply_filters(
        ctx,
        "wp_audio_extensions",
        strings(&["mp3", "ogg", "flac", "m4a", "wav"]),
        &[],
    )
}

/// `wp_get_video_extensions()`.
pub fn wp_get_video_extensions<C: ThemeContext>(ctx: &mut C) -> Value {
    apply_filters(
        ctx,
        "wp_video_extensions",
        strings(&["mp4", "m4v", "webm", "ogv", "flv"]),
        &[],
    )
}

/// `wp_max_upload_size()` for the pinned `upload_max_filesize=2M`, `post_max_size=8M`.
pub fn wp_max_upload_size<C: ThemeContext>(ctx: &mut C) -> Value {
    let u_bytes = wprs_media::mime::convert_hr_to_bytes("2M");
    let p_bytes = wprs_media::mime::convert_hr_to_bytes("8M");
    apply_filters(
        ctx,
        "upload_size_limit",
        Value::Int(u_bytes.min(p_bytes)),
        &[Value::Int(u_bytes), Value::Int(p_bytes)],
    )
}

/// `wp_get_attachment_id3_keys( $attachment, $context = 'display' )`.
pub fn wp_get_attachment_id3_keys<C: ThemeContext>(
    ctx: &mut C,
    attachment: &Value,
    context: &[u8],
) -> Value {
    let mut fields = PhpArray::new();
    let mut put = |k: &str, v: &str| fields.insert(Key::from_bytes(k.as_bytes().to_vec()), text(v));
    put("artist", "Artist");
    put("album", "Album");
    if context == b"display" {
        put("genre", "Genre");
        put("year", "Year");
        put("length_formatted", "Length");
    } else if context == b"js" {
        put("bitrate", "Bitrate");
        put("bitrate_mode", "Bitrate Mode");
    }
    apply_filters(
        ctx,
        "wp_get_attachment_id3_keys",
        Value::Array(fields),
        &[attachment.clone(), Value::String(context.to_vec())],
    )
}

/// `get_media_embedded_in_content( $content, $types = null )`.
pub fn get_media_embedded_in_content<C: ThemeContext>(
    ctx: &mut C,
    content: &[u8],
    types: &Value,
) -> Value {
    let allowed = apply_filters(
        ctx,
        "media_embedded_in_content_allowed_types",
        strings(&["audio", "video", "object", "embed", "iframe"]),
        &[],
    );
    let allowed: Vec<String> = match &allowed {
        Value::Array(a) => a
            .iter()
            .map(|(_, v)| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .collect(),
        _ => Vec::new(),
    };
    let allowed_refs: Vec<&str> = allowed.iter().map(String::as_str).collect();
    let requested: Vec<String> = match types {
        Value::Array(a) => a
            .iter()
            .map(|(_, v)| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .collect(),
        Value::Null => Vec::new(),
        other if other.to_bool() => {
            vec![String::from_utf8_lossy(&other.to_string_bytes()).into_owned()]
        }
        _ => Vec::new(),
    };
    let requested_refs: Vec<&str> = requested.iter().map(String::as_str).collect();
    let found = wprs_media::embed::get_media_embedded_in_content_allowed(
        content,
        &allowed_refs,
        if requested_refs.is_empty() {
            None
        } else {
            Some(&requested_refs)
        },
    );
    list(found.into_iter().map(Value::String).collect())
}

/// `wp_constrain_dimensions( $current_width, $current_height, $max_width = 0, $max_height = 0 )`.
pub fn wp_constrain_dimensions<C: ThemeContext>(
    ctx: &mut C,
    width: i64,
    height: i64,
    max_width: i64,
    max_height: i64,
) -> Value {
    if max_width == 0 && max_height == 0 {
        return list(vec![Value::Int(width), Value::Int(height)]);
    }
    let (w, h) = wprs_media::editor::constrain_dimensions(width, height, max_width, max_height);
    apply_filters(
        ctx,
        "wp_constrain_dimensions",
        list(vec![Value::Int(w), Value::Int(h)]),
        &[
            Value::Int(width),
            Value::Int(height),
            Value::Int(max_width),
            Value::Int(max_height),
        ],
    )
}

/// `image_resize_dimensions( $orig_w, $orig_h, $dest_w, $dest_h, $crop = false )`.
pub fn image_resize_dimensions<C: ThemeContext>(
    ctx: &mut C,
    orig_w: i64,
    orig_h: i64,
    dest_w: i64,
    dest_h: i64,
    crop: &Value,
) -> Value {
    if orig_w <= 0 || orig_h <= 0 || (dest_w <= 0 && dest_h <= 0) {
        return Value::Bool(false);
    }
    let output = apply_filters(
        ctx,
        "image_resize_dimensions",
        Value::Null,
        &[
            Value::Int(orig_w),
            Value::Int(orig_h),
            Value::Int(dest_w),
            Value::Int(dest_h),
            crop.clone(),
        ],
    );
    if !matches!(output, Value::Null) {
        return output;
    }
    if dest_h == 0 {
        if orig_w < dest_w {
            return Value::Bool(false);
        }
    } else if dest_w == 0 {
        if orig_h < dest_h {
            return Value::Bool(false);
        }
    } else if orig_w < dest_w && orig_h < dest_h {
        return Value::Bool(false);
    }
    let (new_w, new_h, crop_w, crop_h, s_x, s_y);
    if crop.to_bool() {
        let aspect = orig_w as f64 / orig_h as f64;
        let mut w = dest_w.min(orig_w);
        let mut h = dest_h.min(orig_h);
        if w == 0 {
            w = (h as f64 * aspect).round() as i64;
        }
        if h == 0 {
            h = (w as f64 / aspect).round() as i64;
        }
        let size_ratio = (w as f64 / orig_w as f64).max(h as f64 / orig_h as f64);
        let cw = (w as f64 / size_ratio).round();
        let ch = (h as f64 / size_ratio).round();
        let (x, y) = match crop {
            Value::Array(a) if a.iter().count() == 2 => {
                let mut it = a.iter().map(|(_, v)| v.to_string_bytes());
                (it.next().unwrap_or_default(), it.next().unwrap_or_default())
            }
            _ => (b"center".to_vec(), b"center".to_vec()),
        };
        s_x = match x.as_slice() {
            b"left" => 0.0,
            b"right" => orig_w as f64 - cw,
            _ => ((orig_w as f64 - cw) / 2.0).floor(),
        };
        s_y = match y.as_slice() {
            b"top" => 0.0,
            b"bottom" => orig_h as f64 - ch,
            _ => ((orig_h as f64 - ch) / 2.0).floor(),
        };
        new_w = w;
        new_h = h;
        crop_w = cw;
        crop_h = ch;
    } else {
        crop_w = orig_w as f64;
        crop_h = orig_h as f64;
        s_x = 0.0;
        s_y = 0.0;
        let constrained = wp_constrain_dimensions(ctx, orig_w, orig_h, dest_w, dest_h);
        let (w, h) = match &constrained {
            Value::Array(a) => (
                a.get(&Key::Int(0)).map_or(0, Value::to_int),
                a.get(&Key::Int(1)).map_or(0, Value::to_int),
            ),
            _ => (0, 0),
        };
        new_w = w;
        new_h = h;
    }
    if (new_w - orig_w).abs() <= 1 && (new_h - orig_h).abs() <= 1 {
        let proceed = apply_filters(
            ctx,
            "wp_image_resize_identical_dimensions",
            Value::Bool(false),
            &[Value::Int(orig_w), Value::Int(orig_h)],
        );
        if !proceed.to_bool() {
            return Value::Bool(false);
        }
    }
    list(vec![
        Value::Int(0),
        Value::Int(0),
        Value::Int(s_x as i64),
        Value::Int(s_y as i64),
        Value::Int(new_w),
        Value::Int(new_h),
        Value::Int(crop_w as i64),
        Value::Int(crop_h as i64),
    ])
}

/// `wp_calculate_image_sizes( $size, $image_src = null, $image_meta = null, $attachment_id = 0 )`;
/// loading the metadata of an attachment id is left to the caller (`Unsupported`).
pub fn wp_calculate_image_sizes<C: ThemeContext>(
    ctx: &mut C,
    size: &Value,
    image_src: &Value,
    image_meta: &Value,
    attachment_id: i64,
) -> Result<Value, crate::ThemeError> {
    let mut width = 0i64;
    match size {
        Value::Array(a) => {
            width = a
                .get(&Key::Int(0))
                .map_or(0, |v| v.to_int().checked_abs().unwrap_or(0))
        }
        Value::String(name) => {
            if !image_meta.to_bool() && attachment_id != 0 {
                return Err(crate::ThemeError::Unsupported(
                    "wp_calculate_image_sizes without image metadata".into(),
                ));
            }
            if let Value::Array(meta) = image_meta
                && let Some((w, _)) = crate::attachment::get_image_size_from_meta(name, meta)
            {
                width = w.abs();
            }
        }
        _ => {}
    }
    if width == 0 {
        return Ok(Value::Bool(false));
    }
    let sizes = text(&format!("(max-width: {width}px) 100vw, {width}px"));
    Ok(apply_filters(
        ctx,
        "wp_calculate_image_sizes",
        sizes,
        &[
            size.clone(),
            image_src.clone(),
            image_meta.clone(),
            Value::Int(attachment_id),
        ],
    ))
}

/// `file_is_displayable_image( $path )` (wp-admin/includes/image.php).
pub fn file_is_displayable_image<C: ThemeContext>(ctx: &mut C, path: &[u8]) -> Value {
    let data = std::fs::read(String::from_utf8_lossy(path).as_ref()).unwrap_or_default();
    let result = wprs_media::image::file_is_displayable_image(&data);
    apply_filters(
        ctx,
        "file_is_displayable_image",
        Value::Bool(result),
        &[Value::String(path.to_vec())],
    )
}

/// `get_intermediate_image_sizes()` (wp-includes/media.php).
pub fn get_intermediate_image_sizes<C: ThemeContext>(ctx: &mut C) -> Value {
    let mut sizes = PhpArray::new();
    let mut idx = 0i64;
    for name in [
        "thumbnail",
        "medium",
        "medium_large",
        "large",
        "1536x1536",
        "2048x2048",
    ] {
        sizes.insert(Key::Int(idx), text(name));
        idx += 1;
    }
    for (name, ..) in &ctx.theme_state().classic.image_sizes {
        if !matches!(
            name.as_str(),
            "thumbnail" | "medium" | "medium_large" | "large" | "1536x1536" | "2048x2048"
        ) {
            sizes.insert(Key::Int(idx), text(name));
            idx += 1;
        }
    }
    apply_filters(ctx, "intermediate_image_sizes", Value::Array(sizes), &[])
}
