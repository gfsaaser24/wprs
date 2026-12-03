//! blocks/post-time-to-read.php::render_block_core_post_time_to_read with
//! block_core_post_time_to_read_word_count() for the `words` count type
//! (wp_get_word_count_type() of the untranslated locale).
use crate::blocks::{wrap, wrapper};
use crate::widgets::{attributes, get, key, strval, truthy, unsupported};
use crate::{ThemeContext, ThemeError};
use wprs_blocks::Block;
use wprs_feeds::content;
use wprs_php::Value;
use wprs_php::pcre::{preg_match_all, preg_replace};

fn pcre<T>(result: Result<T, wprs_php::pcre::PcreError>) -> Result<T, ThemeError> {
    result.map_err(|e| ThemeError::Unsupported(format!("word count regex: {e}")))
}

/// block_core_post_time_to_read_word_count( $text, 'words' ).
fn word_count(text: &[u8]) -> Result<i64, ThemeError> {
    let trimmed = text
        .iter()
        .filter(|c| !matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0b))
        .count();
    if trimmed == 0 {
        return Ok(0);
    }
    if std::str::from_utf8(text).is_err() {
        return unsupported("word count of invalid UTF-8 content");
    }
    let mut text = [text, b"\n"].concat();
    for (pattern, replacement) in [
        (b"/<\\/?[a-z][^>]*?>/i".as_slice(), b"\n".as_slice()),
        (b"/<!--[\\s\\S]*?-->/", b""),
        (b"/&nbsp;|&#160;/i", b" "),
        (b"/&\\S+?;/", b""),
        ("/--|\\x{2014}/u".as_bytes(), b" "),
        (
            "/[\\x{0021}-\\x{0040}\\x{005B}-\\x{0060}\\x{007B}-\\x{007E}\\x{0080}-\\x{00BF}\\x{00D7}\\x{00F7}\\x{2000}-\\x{2BFF}\\x{2E00}-\\x{2E7F}]/u".as_bytes(),
            b"",
        ),
    ] {
        text = pcre(preg_replace(pattern, replacement, &text, None))?.0;
    }
    let matches = pcre(preg_match_all(b"/\\S\\s+/u", &text))?;
    Ok(i64::try_from(matches.len()).unwrap_or(i64::MAX))
}

/// PHP round() then (int) for a non-negative quotient.
fn round(value: f64) -> i64 {
    value.round() as i64
}

pub fn render<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<Vec<u8>, ThemeError> {
    // `isset( $block->context['postId'] )`: ancestor context or the global
    // post render_block() adds.
    if ctx
        .render_state()
        .context
        .get(&key("postId"))
        .is_none_or(|v| matches!(v, Value::Null))
        && ctx.current_post().is_none()
    {
        return Ok(Vec::new());
    }
    // get_the_content() reads the global post.
    let Some(post) = ctx.feed_state().post.clone() else {
        return unsupported("post-time-to-read without a global post");
    };
    let text = content::get_the_content(ctx, &post)?;
    let attrs = attributes(block)?;
    let rate = match get(&attrs, "averageReadingSpeed").numeric_value() {
        Some(Value::Int(i)) => i as f64,
        Some(Value::Float(f)) => f,
        _ => return unsupported("non-numeric averageReadingSpeed"),
    };
    if rate == 0.0 {
        return unsupported("zero averageReadingSpeed");
    }
    let mode = strval(&get(&attrs, "displayMode"))?;
    let total = word_count(&text)?;
    let mut parts: Vec<String> = Vec::new();
    if mode == b"time" {
        if truthy(&attrs, "displayAsRange") {
            let min = round(total as f64 / rate * 0.8).max(1);
            let mut max = round(total as f64 / rate * 1.2).max(1);
            if min == max {
                max = min + 1;
            }
            let tpl = wprs_feeds::i18n::translate_context(
                ctx,
                "%1$s\u{2013}%2$s minutes",
                "Range of minutes to read",
            )?;
            parts.push(wprs_feeds::i18n::sprintf_str(
                &tpl,
                &[&min.to_string(), &max.to_string()],
            ));
        } else {
            let minutes = round(total as f64 / rate).max(1);
            let tpl = wprs_feeds::i18n::translate_plural(ctx, "%s minute", "%s minutes", minutes)?;
            parts.push(wprs_feeds::i18n::sprintf_str(&tpl, &[&minutes.to_string()]));
        }
    }
    if mode == b"words" {
        let formatted = crate::comments::number_format_i18n(total);
        let tpl = wprs_feeds::i18n::translate_plural(ctx, "%s word", "%s words", total)?;
        parts.push(wprs_feeds::i18n::sprintf_str(&tpl, &[&formatted]));
    }
    let align = match attrs.get(&key("textAlign")) {
        Some(v) if v.to_bool() => [b"has-text-align-".as_slice(), &strval(v)?].concat(),
        _ => Vec::new(),
    };
    let attributes = wrapper(ctx, block, &align)?;
    Ok(wrap("div", &attributes, parts.join("<br>").as_bytes()))
}

/// The dynamic blocks this module renders (their render_callback).
pub(crate) fn renderers<C: crate::ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    use crate::blocks::Renderer;
    vec![Renderer::new(b"core/post-time-to-read", |ctx, block, _| {
        render(ctx, block)
    })]
}
