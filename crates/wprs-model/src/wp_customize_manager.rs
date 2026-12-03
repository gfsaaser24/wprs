//! Hermetic helpers of `WP_Customize_Manager` (wp-includes/class-wp-customize-manager.php):
//! header and background setting sanitizers, the external header video checks, the
//! deprecated preview stubs, `set_autofocus()`, `doing_ajax()` and `wp_redirect_status()`.

use wprs_formatting::escaping::EscapeContext;
use wprs_formatting::strings::sanitize_hex_color_no_hash;
use wprs_formatting::url::{UrlContext, sanitize_url};
use wprs_hooks::{apply_filters, deprecated_function};
use wprs_php::{Key, PhpArray, Value};

fn text(s: &[u8]) -> Value {
    Value::String(s.to_vec())
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::String(s) => !(s.is_empty() || s == b"0"),
        Value::Array(a) => a.iter().next().is_some(),
        Value::Null => false,
        other => other.to_bool(),
    }
}

/// `_sanitize_header_textcolor( $color )`; `default_text_color` is
/// `get_theme_support( 'custom-header', 'default-text-color' )`.
pub fn sanitize_header_textcolor(color: &Value, default_text_color: &Value) -> Value {
    if matches!(color, Value::String(s) if s == b"blank") {
        return text(b"blank");
    }
    let sanitized = match sanitize_hex_color_no_hash(&color.to_string_bytes()) {
        Some(c) => Value::String(c),
        None => Value::Null,
    };
    if truthy(&sanitized) {
        sanitized
    } else {
        default_text_color.clone()
    }
}

/// `_sanitize_background_setting( $value, $setting )`: `Err((code, message))` is the WP_Error.
pub fn sanitize_background_setting<C: UrlContext>(
    ctx: &mut C,
    value: &Value,
    setting_id: &[u8],
) -> Result<Value, (&'static str, &'static str)> {
    let one_of = |list: &[&str]| matches!(value, Value::String(s) if list.iter().any(|l| l.as_bytes() == s.as_slice()));
    let invalid = |message| Err(("invalid_value", message));
    match setting_id {
        b"background_repeat" if !one_of(&["repeat-x", "repeat-y", "repeat", "no-repeat"]) => {
            invalid("Invalid value for background repeat.")
        }
        b"background_attachment" if !one_of(&["fixed", "scroll"]) => {
            invalid("Invalid value for background attachment.")
        }
        b"background_position_x" if !one_of(&["left", "center", "right"]) => {
            invalid("Invalid value for background position X.")
        }
        b"background_position_y" if !one_of(&["top", "center", "bottom"]) => {
            invalid("Invalid value for background position Y.")
        }
        b"background_size" if !one_of(&["auto", "contain", "cover"]) => {
            invalid("Invalid value for background size.")
        }
        b"background_preset" if !one_of(&["default", "fill", "fit", "repeat", "custom"]) => {
            invalid("Invalid value for background size.")
        }
        b"background_repeat"
        | b"background_attachment"
        | b"background_position_x"
        | b"background_position_y"
        | b"background_size"
        | b"background_preset" => Ok(value.clone()),
        b"background_image" | b"background_image_thumb" => {
            if !truthy(value) {
                return Ok(text(b""));
            }
            sanitize_url(ctx, value.clone(), Value::Null)
                .map_err(|_| ("invalid_value", "sanitize_url"))
        }
        _ => Err(("unrecognized_setting", "Unrecognized background setting.")),
    }
}

/// `_validate_external_header_video( $validity, $value )`: the error it adds, if any.
pub fn validate_external_header_video<C: UrlContext>(
    ctx: &mut C,
    value: &Value,
) -> Option<(&'static str, &'static str)> {
    let video = sanitize_url(ctx, value.clone(), Value::Null).ok()?;
    if !truthy(&video) {
        return None;
    }
    let v = video.to_string_bytes();
    let rest = v
        .strip_prefix(b"https://")
        .or_else(|| v.strip_prefix(b"http://"))?;
    let rest = rest.strip_prefix(b"www.").unwrap_or(rest);
    let ok = |r: &[u8]| r.starts_with(b"youtube.com/watch") || r.starts_with(b"youtu.be/");
    let valid = ok(rest)
        || v.strip_prefix(b"https://")
            .or_else(|| v.strip_prefix(b"http://"))
            .is_some_and(ok);
    (!valid).then_some(("invalid_url", "Please enter a valid YouTube URL."))
}

/// `_sanitize_external_header_video( $value )`.
pub fn sanitize_external_header_video<C: UrlContext>(ctx: &mut C, value: &[u8]) -> Value {
    let trimmed = wprs_formatting::protocols::trim(value).to_vec();
    sanitize_url(ctx, Value::String(trimmed), Value::Null).unwrap_or(Value::String(Vec::new()))
}

/// `_cmp_priority( $a, $b )` for (priority, instance_number) pairs.
pub fn cmp_priority<C: EscapeContext>(ctx: &mut C, a: (i64, i64), b: (i64, i64)) -> i64 {
    deprecated_function(
        ctx,
        b"WP_Customize_Manager::_cmp_priority",
        b"4.7.0",
        b"wp_list_sort",
        false,
    );
    if a.0 == b.0 { a.1 - b.1 } else { a.0 - b.0 }
}

/// The deprecated stubs: `customize_preview_html5()`, `customize_preview_base()` and
/// `customize_preview_signature()`.
pub fn deprecated_preview_stub<C: EscapeContext>(ctx: &mut C, method: &str) {
    let name = if method == "customize_preview_html5" {
        method.to_string()
    } else {
        format!("WP_Customize_Manager::{method}")
    };
    deprecated_function(ctx, name.as_bytes(), b"4.7.0", b"", false);
}

/// `remove_preview_signature( $callback )`.
pub fn remove_preview_signature<C: EscapeContext>(ctx: &mut C, callback: &Value) -> Value {
    deprecated_function(
        ctx,
        b"WP_Customize_Manager::remove_preview_signature",
        b"4.7.0",
        b"",
        false,
    );
    callback.clone()
}

/// `wp_redirect_status( $status )`.
pub fn wp_redirect_status<C: EscapeContext>(
    ctx: &mut C,
    status: &Value,
    previewing: bool,
    is_admin: bool,
) -> Value {
    deprecated_function(ctx, b"wp_redirect_status", b"4.7.0", b"", false);
    if previewing && !is_admin {
        Value::Int(200)
    } else {
        status.clone()
    }
}

/// `set_autofocus( $autofocus )`: the new `$autofocus`.
pub fn set_autofocus(autofocus: &Value) -> PhpArray {
    let mut out = PhpArray::new();
    let Value::Array(a) = autofocus else {
        return out;
    };
    for k in ["panel", "section", "control"] {
        if let Some(v @ Value::String(_)) = a.get_bytes(k.as_bytes()) {
            out.insert(Key::from_bytes(k.as_bytes().to_vec()), v.clone());
        }
    }
    out
}

/// `doing_ajax( $action )`: `request_action` is `$_REQUEST['action']` when set.
pub fn doing_ajax<C: EscapeContext>(
    ctx: &mut C,
    action: &Value,
    request_action: Option<&Value>,
) -> bool {
    if !truthy(&apply_filters(
        ctx,
        "wp_doing_ajax",
        Value::Bool(false),
        &[],
    )) {
        return false;
    }
    if !truthy(action) {
        return true;
    }
    match (request_action, action) {
        (Some(Value::String(r)), Value::String(a)) => {
            wprs_formatting::deep::wp_unslash(Value::String(r.clone())) == Value::String(a.clone())
        }
        _ => false,
    }
}
