//! The default-filters.php save chains for commenter fields
//! (pre_comment_author_name, pre_comment_author_email, pre_comment_author_url),
//! run natively in their registered order. Values are slashed, as
//! wp_filter_comment and sanitize_comment_cookies pass them. Extra callbacks on
//! these filters are refused rather than skipped.
use crate::escaping::{self, EscapeError};
use crate::kses::{self, KsesContext};
use wprs_php::Value;

/// PHP addslashes / wp_slash for a string.
pub fn addslashes(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for &byte in text {
        match byte {
            b'\'' | b'"' | b'\\' => {
                out.push(b'\\');
                out.push(byte);
            }
            0 => out.extend_from_slice(b"\\0"),
            _ => out.push(byte),
        }
    }
    out
}

/// PHP stripslashes / wp_unslash for a string.
pub fn stripslashes(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        if text[at] == b'\\' {
            match text.get(at + 1) {
                Some(b'0') => out.push(0),
                Some(&next) => out.push(next),
                None => {}
            }
            at += 2;
        } else {
            out.push(text[at]);
            at += 1;
        }
    }
    out
}

fn require_unhooked<C: KsesContext>(
    ctx: &mut C,
    hook: &'static str,
) -> Result<(), EscapeError<C::Error>> {
    if ctx.hooks().has(hook, None, None).to_bool() {
        return Err(EscapeError::Unsupported(
            "extra callbacks on commenter save filters",
        ));
    }
    Ok(())
}

fn string<E>(value: Value) -> Result<Vec<u8>, EscapeError<E>> {
    match value {
        Value::String(bytes) => Ok(bytes),
        Value::Null | Value::Bool(false) => Ok(Vec::new()),
        _ => Err(EscapeError::Unsupported(
            "non-string commenter field filter result",
        )),
    }
}

/// kses.php::wp_filter_kses with the filter name as its context.
pub fn wp_filter_kses<C: KsesContext>(
    ctx: &mut C,
    slashed: &[u8],
    context: &[u8],
) -> Result<Vec<u8>, EscapeError<C::Error>> {
    let filtered = kses::kses_context(
        ctx,
        &stripslashes(slashed),
        &Value::String(context.to_vec()),
    )?;
    Ok(addslashes(&filtered))
}

/// apply_filters( 'pre_comment_author_name', $value ): sanitize_text_field,
/// wp_filter_kses, _wp_specialchars (priority 30).
pub fn pre_comment_author_name<C: KsesContext>(
    ctx: &mut C,
    slashed: &[u8],
) -> Result<Vec<u8>, EscapeError<C::Error>> {
    require_unhooked(ctx, "pre_comment_author_name")?;
    let text = string(crate::text::sanitize_text_field(
        ctx,
        Value::String(slashed.to_vec()),
    )?)?;
    let text = wp_filter_kses(ctx, &text, b"pre_comment_author_name")?;
    escaping::specialchars(ctx, &text, &Value::Int(0), &Value::Bool(false), false)
}

/// apply_filters( 'pre_comment_author_email', $value ): trim, sanitize_email,
/// wp_filter_kses.
pub fn pre_comment_author_email<C: KsesContext>(
    ctx: &mut C,
    slashed: &[u8],
) -> Result<Vec<u8>, EscapeError<C::Error>> {
    require_unhooked(ctx, "pre_comment_author_email")?;
    let text = crate::protocols::trim(slashed).to_vec();
    let text = string(crate::email::sanitize_email(ctx, &text))?;
    wp_filter_kses(ctx, &text, b"pre_comment_author_email")
}

/// apply_filters( 'pre_comment_author_url', $value ): wp_strip_all_tags,
/// sanitize_url, wp_filter_kses.
pub fn pre_comment_author_url<C: KsesContext>(
    ctx: &mut C,
    slashed: &[u8],
) -> Result<Vec<u8>, EscapeError<C::Error>> {
    require_unhooked(ctx, "pre_comment_author_url")?;
    let text = crate::text::strip_all_tags::<C::Error>(&Value::String(slashed.to_vec()), false)?;
    let text = string(
        crate::url::sanitize_url(ctx, Value::String(text), Value::Null)
            .map_err(|error| EscapeError::Unsupported(error.0))?,
    )?;
    wp_filter_kses(ctx, &text, b"pre_comment_author_url")
}

/// formatting.php::convert_invalid_entities.
pub fn convert_invalid_entities(value: &[u8]) -> Vec<u8> {
    let replacements = [
        "&#8364;", "", "&#8218;", "&#402;", "&#8222;", "&#8230;", "&#8224;", "&#8225;", "&#710;",
        "&#8240;", "&#352;", "&#8249;", "&#338;", "", "&#381;", "", "", "&#8216;", "&#8217;",
        "&#8220;", "&#8221;", "&#8226;", "&#8211;", "&#8212;", "&#732;", "&#8482;", "&#353;",
        "&#8250;", "&#339;", "", "&#382;", "&#376;",
    ];
    let mut saved = Vec::new();
    let mut offset = 0;
    while offset < value.len() {
        if value[offset..].starts_with(b"&#1") && offset + 6 <= value.len() {
            let entity = &value[offset..offset + 6];
            if entity[3].is_ascii_digit() && entity[4].is_ascii_digit() && entity[5] == b';' {
                let number = 100 + (entity[3] - b'0') as usize * 10 + (entity[4] - b'0') as usize;
                if let Some(replacement) = number
                    .checked_sub(128)
                    .and_then(|index| replacements.get(index))
                {
                    saved.extend_from_slice(replacement.as_bytes());
                    offset += 6;
                    continue;
                }
            }
        }
        saved.push(value[offset]);
        offset += 1;
    }
    saved
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slashes_round_trip() {
        let raw = b"a'b\"c\\d\0e";
        assert_eq!(addslashes(raw), b"a\\'b\\\"c\\\\d\\0e".to_vec());
        assert_eq!(stripslashes(&addslashes(raw)), raw.to_vec());
        assert_eq!(stripslashes(b"x\\"), b"x".to_vec());
    }
    #[test]
    fn invalid_entities() {
        assert_eq!(
            convert_invalid_entities(b"&#128;&#129;&#159;x&#160;"),
            b"&#8364;&#376;x&#160;".to_vec()
        );
    }
}
