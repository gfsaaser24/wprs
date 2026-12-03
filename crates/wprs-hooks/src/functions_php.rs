//! Hook-dispatching ports of `wp-includes/functions.php` helpers.
//!
//! Each function dispatches the exact filter/action names, default values,
//! and argument lists of WordPress 7.1.4 `wp-includes/functions.php`.

use crate::{HookContext, apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

fn text(bytes: &[u8]) -> Value {
    Value::String(bytes.to_vec())
}

/// `wp-includes/functions.php::wp_get_mime_types()`.
/// Applies the `mime_types` filter to the default extension-regex -> MIME map.
pub fn wp_get_mime_types<C: HookContext>(ctx: &mut C, default_mimes: &[(&str, &str)]) -> Value {
    let mut mimes = PhpArray::new();
    for &(ext, mime) in default_mimes {
        mimes.insert(
            Key::from_bytes(ext.as_bytes().to_vec()),
            text(mime.as_bytes()),
        );
    }
    apply_filters(ctx, "mime_types", Value::Array(mimes), &[])
}

/// `wp-includes/functions.php::wp_get_ext_types()`.
/// Applies the `ext2type` filter to the default group -> extensions map.
pub fn wp_get_ext_types<C: HookContext>(
    ctx: &mut C,
    default_ext_types: &[(&str, &[&str])],
) -> Value {
    let mut map = PhpArray::new();
    for &(group, exts) in default_ext_types {
        let mut arr = PhpArray::new();
        for (i, ext) in exts.iter().enumerate() {
            arr.insert(Key::Int(i as i64), text(ext.as_bytes()));
        }
        map.insert(
            Key::from_bytes(group.as_bytes().to_vec()),
            Value::Array(arr),
        );
    }
    apply_filters(ctx, "ext2type", Value::Array(map), &[])
}

/// `wp-includes/functions.php::wp_ext2type( $ext )`.
pub fn wp_ext2type<C: HookContext>(
    ctx: &mut C,
    ext: &[u8],
    default_ext_types: &[(&str, &[&str])],
) -> Option<Vec<u8>> {
    let needle = ext.to_ascii_lowercase();
    let Value::Array(ext2type) = wp_get_ext_types(ctx, default_ext_types) else {
        return None;
    };
    for (group_key, group_val) in ext2type.iter() {
        let Value::Array(exts) = group_val else {
            continue;
        };
        for (_, item) in exts.iter() {
            if item.to_string_bytes().eq_ignore_ascii_case(&needle) {
                return Some(match group_key {
                    Key::String(b) => b.clone(),
                    Key::Int(n) => n.to_string().into_bytes(),
                });
            }
        }
    }
    None
}

fn check_filetype_array(filename: &[u8], mimes: &PhpArray) -> (Value, Value) {
    let subject = filename.strip_suffix(b"\n").unwrap_or(filename);
    let Some(dot) = subject.iter().rposition(|&b| b == b'.') else {
        return (Value::Bool(false), Value::Bool(false));
    };
    let ext = &subject[dot + 1..];
    for (k, v) in mimes.iter() {
        let key_bytes = match k {
            Key::String(b) => b.clone(),
            Key::Int(n) => n.to_string().into_bytes(),
        };
        if key_bytes
            .split(|&b| b == b'|')
            .any(|alt| alt.eq_ignore_ascii_case(ext))
        {
            return (text(ext), v.clone());
        }
    }
    (Value::Bool(false), Value::Bool(false))
}

/// `wp-includes/functions.php::wp_check_filetype_and_ext( $file, $filename, $mimes = null )`.
///
/// Dispatches `getimagesize_mimes_to_exts` (when an image's detected MIME
/// differs from its extension MIME or is a HEIC alias) and
/// `wp_check_filetype_and_ext` before returning `['ext', 'type', 'proper_filename']`.
#[allow(clippy::too_many_arguments)]
pub fn wp_check_filetype_and_ext<C: HookContext>(
    ctx: &mut C,
    file: &[u8],
    filename: &[u8],
    mimes: Option<&PhpArray>,
    default_mimes: &[(&str, &str)],
    unfiltered_html: bool,
    get_image_mime: impl FnOnce(&[u8]) -> Option<&'static str>,
) -> Value {
    let proper_filename_init = Value::Bool(false);
    let effective_mimes = match mimes {
        Some(m) => m.clone(),
        None => {
            match crate::get_allowed_mime_types(ctx, default_mimes, unfiltered_html, Value::Null) {
                Value::Array(a) => a,
                _ => PhpArray::new(),
            }
        }
    };
    let (mut ext, mut mime_type) = check_filetype_array(filename, &effective_mimes);
    let mut proper_filename = proper_filename_init;
    let mut real_mime: Value = Value::Bool(false);

    let type_bytes = match &mime_type {
        Value::String(b) if !b.is_empty() => Some(b.clone()),
        _ => None,
    };

    if let Some(ref ty) = type_bytes
        && ty.starts_with(b"image/")
        && let Some(detected) = get_image_mime(file)
    {
        real_mime = text(detected.as_bytes());
        let ext_lower = ext.to_string_bytes().to_ascii_lowercase();
        let is_heic_alias = matches!(ext_lower.as_slice(), b"heif" | b"heics" | b"heifs");
        if detected.as_bytes() != ty.as_slice() || is_heic_alias {
            let mut default_map = PhpArray::new();
            for &(m, e) in &[
                ("image/jpeg", "jpg"),
                ("image/png", "png"),
                ("image/gif", "gif"),
                ("image/bmp", "bmp"),
                ("image/tiff", "tif"),
                ("image/webp", "webp"),
                ("image/avif", "avif"),
                ("image/heic", "heic"),
                ("image/heif", "heic"),
                ("image/heic-sequence", "heic"),
                ("image/heif-sequence", "heic"),
            ] {
                default_map.insert(Key::from_bytes(m.as_bytes().to_vec()), text(e.as_bytes()));
            }
            let mime_to_ext = apply_filters(
                ctx,
                "getimagesize_mimes_to_exts",
                Value::Array(default_map),
                &[],
            );
            let mapped = match &mime_to_ext {
                Value::Array(arr) => arr
                    .get(&Key::from_bytes(detected.as_bytes().to_vec()))
                    .filter(|v| v.to_bool())
                    .map(Value::to_string_bytes),
                _ => None,
            };
            if let Some(new_ext) = mapped {
                let mut parts: Vec<&[u8]> = filename.split(|&b| b == b'.').collect();
                parts.pop();
                parts.push(&new_ext);
                let new_filename = parts.join(&b'.');
                if new_filename != filename {
                    proper_filename = text(&new_filename);
                }
                let (new_e, new_t) = check_filetype_array(&new_filename, &effective_mimes);
                ext = new_e;
                mime_type = new_t;
            } else {
                real_mime = Value::Bool(false);
            }
        }
    }

    // The mime type must be allowed.
    if mime_type.to_bool() {
        let allowed =
            crate::get_allowed_mime_types(ctx, default_mimes, unfiltered_html, Value::Null);
        let is_allowed = match &allowed {
            Value::Array(arr) => arr
                .iter()
                .any(|(_, v)| v.to_string_bytes() == mime_type.to_string_bytes()),
            _ => false,
        };
        if !is_allowed {
            mime_type = Value::Bool(false);
            ext = Value::Bool(false);
        }
    }

    let mut result = PhpArray::new();
    result.insert(Key::from_bytes(b"ext".to_vec()), ext);
    result.insert(Key::from_bytes(b"type".to_vec()), mime_type);
    result.insert(
        Key::from_bytes(b"proper_filename".to_vec()),
        proper_filename,
    );
    let mimes_arg = mimes.map_or(Value::Null, |m| Value::Array(m.clone()));
    apply_filters(
        ctx,
        "wp_check_filetype_and_ext",
        Value::Array(result),
        &[text(file), text(filename), mimes_arg, real_mime],
    )
}

/// `wp-includes/functions.php::do_enclose()` link extraction + `enclosure_links` filter.
pub fn do_enclose_filter_links<C: HookContext>(
    ctx: &mut C,
    post_id: i64,
    post_links_temp: &[Vec<u8>],
    pung: &[Vec<u8>],
    has_query_or_path: impl Fn(&[u8]) -> bool,
) -> Value {
    let mut post_links = PhpArray::new();
    let mut idx = 0i64;
    for link in post_links_temp {
        if !pung.iter().any(|p| p == link) && has_query_or_path(link) {
            post_links.insert(Key::Int(idx), text(link));
            idx += 1;
        }
    }
    apply_filters(
        ctx,
        "enclosure_links",
        Value::Array(post_links),
        &[Value::Int(post_id)],
    )
}

/// `wp-includes/functions.php::wp_admin_headers()`.
/// Applies `admin_referrer_policy` and returns the formatted `Referrer-Policy` header line.
pub fn wp_admin_headers<C: HookContext>(ctx: &mut C) -> Vec<u8> {
    let policy = apply_filters(
        ctx,
        "admin_referrer_policy",
        text(b"strict-origin-when-cross-origin"),
        &[],
    );
    let mut header = b"Referrer-Policy: ".to_vec();
    header.extend_from_slice(&policy.to_string_bytes());
    header
}

/// Request classification for `wp-includes/functions.php::wp_die()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WpDieKind {
    Ajax,
    Json,
    Jsonp,
    XmlRpc,
    Xml,
    Default,
}

/// `wp-includes/functions.php::wp_die()` handler selection via `wp_die_*_handler` filters.
pub fn wp_die_select_handler<C: HookContext>(ctx: &mut C, kind: WpDieKind) -> Value {
    let (hook, default) = match kind {
        WpDieKind::Ajax => ("wp_die_ajax_handler", "_ajax_wp_die_handler"),
        WpDieKind::Json => ("wp_die_json_handler", "_json_wp_die_handler"),
        WpDieKind::Jsonp => ("wp_die_jsonp_handler", "_jsonp_wp_die_handler"),
        WpDieKind::XmlRpc => ("wp_die_xmlrpc_handler", "_xmlrpc_wp_die_handler"),
        WpDieKind::Xml => ("wp_die_xml_handler", "_xml_wp_die_handler"),
        WpDieKind::Default => ("wp_die_handler", "_default_wp_die_handler"),
    };
    apply_filters(ctx, hook, text(default.as_bytes()), &[])
}

/// `wp-includes/functions.php::do_favicon()` action dispatch (`do_faviconico`).
pub fn do_favicon_action<C: HookContext>(ctx: &mut C) {
    do_action(ctx, "do_faviconico", &[]);
}
