//! formatting.php::convert_chars, ent2ncr and wp_trim_words.
use wprs_hooks::{HookContext, apply_filters};
use wprs_php::Value;
use wprs_php::pcre::{self, PcreError, SplitFlags};

#[path = "ncr_table.rs"]
mod ncr_table;

/// formatting.php::convert_chars (no `$deprecated`).
pub fn convert_chars(content: &[u8]) -> Result<Vec<u8>, PcreError> {
    if !content.contains(&b'&') {
        return Ok(content.to_vec());
    }
    Ok(pcre::preg_replace(b"/&([^#])(?![a-z1-4]{1,8};)/i", b"&#038;$1", content, None)?.0)
}

/// formatting.php::ent2ncr: str_replace over the table in source order.
pub fn ent2ncr<C: HookContext>(ctx: &mut C, text: &[u8]) -> Vec<u8> {
    let filtered = apply_filters(
        ctx,
        "pre_ent2ncr",
        Value::Null,
        &[Value::String(text.to_vec())],
    );
    if let Value::String(s) = filtered {
        return s;
    }
    let mut text = text.to_vec();
    for (from, to) in ncr_table::TO_NCR {
        let from = from.as_bytes();
        if !text.windows(from.len()).any(|w| w == from) {
            continue;
        }
        let mut out = Vec::with_capacity(text.len());
        let mut i = 0;
        while i < text.len() {
            if text[i..].starts_with(from) {
                out.extend_from_slice(to.as_bytes());
                i += from.len();
            } else {
                out.push(text[i]);
                i += 1;
            }
        }
        text = out;
    }
    text
}

/// formatting.php::wp_trim_words with the English word-count type ("words").
pub fn wp_trim_words<C: HookContext>(
    ctx: &mut C,
    text: &[u8],
    num_words: i64,
    more: Option<&[u8]>,
) -> Result<Vec<u8>, PcreError> {
    let more = more.unwrap_or(b"&hellip;").to_vec();
    let original = text.to_vec();
    let stripped = crate::text::strip_all_tags::<std::convert::Infallible>(
        &Value::String(text.to_vec()),
        false,
    )
    .map_err(|_| PcreError::Match("strip_all_tags".into()))?;
    let limit = (num_words + 1).max(0) as usize;
    let words = pcre::preg_split(
        b"/[\n\r\t ]+/",
        &stripped,
        SplitFlags {
            no_empty: true,
            delim_capture: false,
            limit: if limit == 0 { None } else { Some(limit) },
        },
    )?;
    let mut words = words;
    let text = if words.len() as i64 > num_words {
        words.pop();
        [words.join(&b" "[..]), more.clone()].concat()
    } else {
        words.join(&b" "[..])
    };
    Ok(
        match apply_filters(
            ctx,
            "wp_trim_words",
            Value::String(text),
            &[
                Value::Int(num_words),
                Value::String(more),
                Value::String(original),
            ],
        ) {
            Value::String(s) => s,
            _ => Vec::new(),
        },
    )
}
