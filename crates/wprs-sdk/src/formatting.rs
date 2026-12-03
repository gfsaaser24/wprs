//! WordPress-named escaping, sanitization, and string helpers (SPEC §9.1 & §9.3).

use crate::hooks::HookValue;
use wprs_formatting::{
    escaping::{self, EscapeContext, EscapeError},
    protocols::ProtocolError,
    slug, text,
    url::{self, UrlContext},
};
use wprs_hooks::HookContext;
use wprs_php::Value;

/// Mirrors `wp-includes/formatting.php::esc_html()`.
pub fn esc_html<C: EscapeContext>(
    cx: &mut C,
    input: &str,
) -> Result<String, EscapeError<C::Error>> {
    let val = escaping::esc_html(cx, input.as_bytes())?;
    Ok(String::from_value(val))
}

/// Mirrors `wp-includes/formatting.php::esc_attr()`.
pub fn esc_attr<C: EscapeContext>(
    cx: &mut C,
    input: &str,
) -> Result<String, EscapeError<C::Error>> {
    let val = escaping::esc_attr(cx, input.as_bytes())?;
    Ok(String::from_value(val))
}

/// Mirrors `wp-includes/formatting.php::esc_textarea()`.
pub fn esc_textarea<C: EscapeContext>(
    cx: &mut C,
    input: &str,
) -> Result<String, EscapeError<C::Error>> {
    let val = escaping::esc_textarea(cx, input.as_bytes())?;
    Ok(String::from_value(val))
}

/// Mirrors `wp-includes/formatting.php::esc_url()`.
pub fn esc_url<C: UrlContext>(cx: &mut C, input: &str) -> Result<String, ProtocolError> {
    let val = url::esc_url(
        cx,
        Value::String(input.as_bytes().to_vec()),
        Value::Null,
        Value::String(b"display".to_vec()),
    )?;
    Ok(String::from_value(val))
}

/// Mirrors `wp-includes/formatting.php::sanitize_text_field()`.
pub fn sanitize_text_field<C: EscapeContext>(
    cx: &mut C,
    input: &str,
) -> Result<String, EscapeError<C::Error>> {
    let val = text::sanitize_text_field(cx, Value::String(input.as_bytes().to_vec()))?;
    Ok(String::from_value(val))
}

/// Mirrors `wp-includes/formatting.php::sanitize_title()`.
pub fn sanitize_title<C: HookContext>(
    cx: &mut C,
    title: &str,
    fallback: &str,
) -> Result<String, EscapeError<std::convert::Infallible>> {
    let bytes = slug::sanitize_title::<C, std::convert::Infallible>(
        cx,
        title.as_bytes(),
        fallback.as_bytes(),
    )?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Mirrors `wp-includes/formatting.php::sanitize_key()`.
pub fn sanitize_key(key: &str) -> String {
    key.to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_' || *c == '-')
        .collect()
}

/// Mirrors `wp-includes/formatting.php::wp_strip_all_tags()`.
pub fn wp_strip_all_tags(input: &str, remove_breaks: bool) -> String {
    text::strip_all_tags::<std::convert::Infallible>(
        &Value::String(input.as_bytes().to_vec()),
        remove_breaks,
    )
    .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    .unwrap_or_default()
}

/// Mirrors PHP `str_word_count()` (default format 0: ASCII word count).
pub fn str_word_count(input: &str) -> usize {
    let mut count = 0;
    let mut in_word = false;
    for ch in input.chars() {
        let word_char = ch.is_alphabetic() || (in_word && (ch == '\'' || ch == '-'));
        if word_char {
            if !in_word {
                count += 1;
                in_word = true;
            }
        } else {
            in_word = false;
        }
    }
    count
}

/// Mirrors `wp-includes/functions.php::absint()`.
pub fn absint(value: &Value) -> u64 {
    u64::try_from(wprs_php::absint(value).to_int()).unwrap_or(0)
}
