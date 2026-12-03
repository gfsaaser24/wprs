//! Port of `wp-includes/compat.php` (PHP polyfills and UTF-8 / array / clamp compat helpers).

use crate::utf8::{
    is_utf8_charset_slug, wp_scan_utf8, wp_utf8_codepoint_count, wp_utf8_codepoint_span,
    wp_utf8_decode_fallback, wp_utf8_encode_fallback,
};
use wprs_hooks::{HookContext, do_action};
use wprs_php::{Key, PhpArray, Value};

/// `_( $message )` — gettext fallback alias.
pub fn gettext_compat(message: &str) -> &str {
    message
}

/// `_wp_can_use_pcre_u( $set = null )`
pub fn wp_can_use_pcre_u<C: HookContext>(ctx: &mut C, set: Option<bool>) -> bool {
    if set.is_some() {
        do_action(
            ctx,
            "deprecated_argument_run",
            &[
                Value::String(b"_wp_can_use_pcre_u".to_vec()),
                Value::String(Vec::new()),
                Value::String(b"6.9.0".to_vec()),
            ],
        );
    }
    true
}

/// `_mb_chr( $codepoint, $encoding = null )` & `mb_chr()`
pub fn mb_chr(codepoint: i64, encoding: Option<&str>) -> Option<String> {
    if let Some(enc) = encoding
        && enc != "UTF-8"
    {
        return None;
    }
    if !(0..=0x10FFFF).contains(&codepoint) || (0xD800..=0xDFFF).contains(&codepoint) {
        return None;
    }
    char::from_u32(codepoint as u32).map(|c| c.to_string())
}

/// `_mb_ord( $string, $encoding = null )` & `mb_ord()`
pub fn mb_ord(string: &[u8], encoding: Option<&str>) -> Option<i64> {
    if string.is_empty() {
        return None;
    }
    if let Some(enc) = encoding
        && enc != "UTF-8"
    {
        return None;
    }
    let mut byte_length = 0usize;
    let mut invalid_length = 0usize;
    let mut has_nonchars = false;
    let found = wp_scan_utf8(
        string,
        &mut byte_length,
        &mut invalid_length,
        None,
        Some(1),
        &mut has_nonchars,
    );
    if found != 1 {
        return None;
    }
    let b0 = string[0] as i64;
    match byte_length {
        1 => Some(b0),
        2 => Some(((b0 & 0x1F) << 6) | (string[1] as i64 & 0x3F)),
        3 => {
            Some(((b0 & 0x0F) << 12) | ((string[1] as i64 & 0x3F) << 6) | (string[2] as i64 & 0x3F))
        }
        4 => Some(
            ((b0 & 0x07) << 18)
                | ((string[1] as i64 & 0x3F) << 12)
                | ((string[2] as i64 & 0x3F) << 6)
                | (string[3] as i64 & 0x3F),
        ),
        _ => None,
    }
}

/// `_mb_strlen( $str, $encoding = null )` & `mb_strlen()`
pub fn mb_strlen(bytes: &[u8], encoding: Option<&str>, blog_charset: &str) -> usize {
    let enc = encoding.unwrap_or(blog_charset);
    if is_utf8_charset_slug(&Value::String(enc.as_bytes().to_vec())) {
        wp_utf8_codepoint_count(bytes, 0, None)
    } else {
        bytes.len()
    }
}

/// `_mb_substr( $str, $start, $length = null, $encoding = null )` & `mb_substr()`
pub fn mb_substr(
    bytes: &[u8],
    start: i64,
    length: Option<i64>,
    encoding: Option<&str>,
    blog_charset: &str,
) -> Vec<u8> {
    let enc = encoding.unwrap_or(blog_charset);
    if !is_utf8_charset_slug(&Value::String(enc.as_bytes().to_vec())) {
        return php_byte_substr(bytes, start, length);
    }

    let total_length = if start < 0 || length.is_some_and(|l| l < 0) {
        wp_utf8_codepoint_count(bytes, 0, None) as i64
    } else {
        0
    };
    let normalized_start = if start < 0 {
        (total_length + start).max(0) as usize
    } else {
        start as usize
    };
    let mut found = 0usize;
    let starting_byte_offset = wp_utf8_codepoint_span(bytes, 0, normalized_start, &mut found);

    let normalized_length = length.map(|l| {
        if l < 0 {
            (total_length - normalized_start as i64 + l).max(0) as usize
        } else {
            l as usize
        }
    });
    let byte_length = match normalized_length {
        Some(len) => wp_utf8_codepoint_span(bytes, starting_byte_offset, len, &mut found),
        None => bytes.len().saturating_sub(starting_byte_offset),
    };
    let end = (starting_byte_offset + byte_length).min(bytes.len());
    bytes[starting_byte_offset.min(bytes.len())..end].to_vec()
}

fn php_byte_substr(bytes: &[u8], start: i64, length: Option<i64>) -> Vec<u8> {
    let len = bytes.len() as i64;
    let s = if start < 0 {
        (len + start).max(0) as usize
    } else {
        (start as usize).min(bytes.len())
    };
    let e = match length {
        None => bytes.len(),
        Some(l) if l < 0 => ((len + l).max(s as i64) as usize).min(bytes.len()),
        Some(l) => s.saturating_add(l as usize).min(bytes.len()),
    };
    bytes[s..e].to_vec()
}

/// `utf8_encode( $iso_8859_1_text )`
pub fn utf8_encode_compat(iso_8859_1_text: &[u8]) -> Vec<u8> {
    wp_utf8_encode_fallback(iso_8859_1_text)
}

/// `utf8_decode( $utf8_text )`
pub fn utf8_decode_compat(utf8_text: &[u8]) -> Vec<u8> {
    wp_utf8_decode_fallback(utf8_text)
}

/// `array_is_list( $arr )`
pub fn array_is_list(arr: &PhpArray) -> bool {
    for (next_key, (k, _)) in arr.iter().enumerate() {
        if *k != Key::Int(next_key as i64) {
            return false;
        }
    }
    true
}

/// `str_contains( $haystack, $needle )`
pub fn str_contains_compat(haystack: &str, needle: &str) -> bool {
    haystack.contains(needle)
}

/// `str_starts_with( $haystack, $needle )`
pub fn str_starts_with_compat(haystack: &str, needle: &str) -> bool {
    haystack.starts_with(needle)
}

/// `str_ends_with( $haystack, $needle )`
pub fn str_ends_with_compat(haystack: &str, needle: &str) -> bool {
    haystack.ends_with(needle)
}

/// `array_find( array $array, callable $callback )`
pub fn array_find<F>(arr: &PhpArray, mut predicate: F) -> Value
where
    F: FnMut(&Value, &Key) -> bool,
{
    for (k, v) in arr.iter() {
        if predicate(v, k) {
            return v.clone();
        }
    }
    Value::Null
}

/// `array_find_key( array $array, callable $callback )`
pub fn array_find_key<F>(arr: &PhpArray, mut predicate: F) -> Option<Key>
where
    F: FnMut(&Value, &Key) -> bool,
{
    for (k, v) in arr.iter() {
        if predicate(v, k) {
            return Some(k.clone());
        }
    }
    None
}

/// `array_any( array $array, callable $callback ): bool`
pub fn array_any<F>(arr: &PhpArray, mut predicate: F) -> bool
where
    F: FnMut(&Value, &Key) -> bool,
{
    arr.iter().any(|(k, v)| predicate(v, k))
}

/// `array_all( array $array, callable $callback ): bool`
pub fn array_all<F>(arr: &PhpArray, mut predicate: F) -> bool
where
    F: FnMut(&Value, &Key) -> bool,
{
    arr.iter().all(|(k, v)| predicate(v, k))
}

/// `array_first( array $array )`
pub fn array_first(arr: &PhpArray) -> Value {
    arr.iter().next().map_or(Value::Null, |(_, v)| v.clone())
}

/// `array_last( array $array )`
pub fn array_last(arr: &PhpArray) -> Value {
    arr.iter().last().map_or(Value::Null, |(_, v)| v.clone())
}

/// `clamp( $value, $min, $max )` (`wp-includes/compat.php:715-751`).
pub fn clamp_f64(value: f64, min: f64, max: f64) -> Result<f64, String> {
    if min.is_nan() {
        return Err("clamp(): Argument #2 ($min) must not be NAN".to_string());
    }
    if max.is_nan() {
        return Err("clamp(): Argument #3 ($max) must not be NAN".to_string());
    }
    if max < min {
        return Err(
            "clamp(): Argument #2 ($min) must be smaller than or equal to argument #3 ($max)"
                .to_string(),
        );
    }
    if value > max {
        return Ok(max);
    }
    if value < min {
        return Ok(min);
    }
    Ok(value)
}
