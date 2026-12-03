//! WordPress plain-text sanitizers, retaining PHP byte and filter semantics.
use crate::{
    escaping::{self, EscapeContext, EscapeError},
    protocols, utf8,
};
use wprs_hooks::apply_filters;
use wprs_php::{Value, encode_stored, tags::strip_tags};
pub(crate) fn bytes<E>(value: &Value) -> Result<Vec<u8>, EscapeError<E>> {
    match value {
        Value::String(v) => Ok(v.clone()),
        Value::Array(_) | Value::Object { .. } => {
            Err(EscapeError::Unsupported("text coercion diagnostic adapter"))
        }
        value => Ok(encode_stored(value).expect("scalar encoding")),
    }
}
fn collapse(input: &[u8], breaks: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    for &byte in input {
        if byte == b' ' || (breaks && matches!(byte, b'\r' | b'\n' | b'\t')) {
            if out.last() != Some(&b' ') {
                out.push(b' ');
            }
        } else {
            out.push(byte);
        }
    }
    out
}
fn strip_script_style(input: &[u8]) -> Vec<u8> {
    // preg_replace('@<(script|style)[^>]*?>.*?</\\1>@si', '', ...).
    let mut out = Vec::with_capacity(input.len());
    let mut at = 0;
    while at < input.len() {
        let name = [b"script".as_slice(), b"style"].into_iter().find(|name| {
            input[at] == b'<'
                && input
                    .get(at + 1..at + 1 + name.len())
                    .is_some_and(|v| v.eq_ignore_ascii_case(name))
        });
        if let Some(name) = name
            && let Some(end) = input[at + 1 + name.len()..].iter().position(|b| *b == b'>')
        {
            let body = at + 1 + name.len() + end + 1;
            let close = [b"</", name, b">"].concat();
            if let Some(end) = input[body..]
                .windows(close.len())
                .position(|v| v.eq_ignore_ascii_case(&close))
            {
                at = body + end + close.len();
                continue;
            }
        }
        out.push(input[at]);
        at += 1;
    }
    out
}
pub fn strip_all_tags<E>(value: &Value, remove_breaks: bool) -> Result<Vec<u8>, EscapeError<E>> {
    let mut text = strip_tags(&strip_script_style(&bytes(value)?));
    if remove_breaks {
        text = collapse(&text, true);
    }
    Ok(protocols::trim(&text).to_vec())
}
pub fn pre_kses_less_than<C: EscapeContext>(
    ctx: &mut C,
    input: &[u8],
) -> Result<Vec<u8>, EscapeError<C::Error>> {
    let mut out = Vec::with_capacity(input.len());
    let mut at = 0;
    while at < input.len() {
        if input[at] != b'<' {
            out.push(input[at]);
            at += 1;
            continue;
        }
        let mut end = at + 1;
        while end < input.len() && !matches!(input[end], b'<' | b'>') {
            end += 1;
        }
        if input.get(end) == Some(&b'>') {
            out.extend(&input[at..=end]);
            at = end + 1;
        } else {
            out.extend(bytes(&escaping::esc_html(ctx, &input[at..end])?)?);
            at = end;
        }
    }
    Ok(out)
}

/// formatting.php::wp_pre_kses_less_than_callback: escapes a `<...` match when
/// it does not contain `>`, otherwise returns it unchanged.
pub fn pre_kses_less_than_callback<C: EscapeContext>(
    ctx: &mut C,
    matched: &[u8],
) -> Result<Value, EscapeError<C::Error>> {
    if !matched.contains(&b'>') {
        return escaping::esc_html(ctx, matched);
    }
    Ok(Value::String(matched.to_vec()))
}
pub fn sanitize_fields<C: EscapeContext>(
    ctx: &mut C,
    value: &Value,
    keep_newlines: bool,
) -> Result<Vec<u8>, EscapeError<C::Error>> {
    if matches!(value, Value::Array(_) | Value::Object { .. }) {
        return Ok(Vec::new());
    }
    let mut text =
        utf8::wp_check_invalid_utf8(ctx, &bytes(value)?, false).map_err(EscapeError::Context)?;
    if text.contains(&b'<') {
        text = pre_kses_less_than(ctx, &text)?;
        text = strip_all_tags(&Value::String(text), false)?;
        text = protocols::replace_all(&text, b"<\n", b"&lt;\n");
    }
    if !keep_newlines {
        text = collapse(&text, true);
    }
    text = protocols::trim(&text).to_vec();
    let mut found = false;
    while let Some(at) = text
        .windows(3)
        .position(|v| v[0] == b'%' && v[1].is_ascii_hexdigit() && v[2].is_ascii_hexdigit())
    {
        let encoded = text[at..at + 3].to_vec();
        text = protocols::replace_all(&text, &encoded, b"");
        found = true;
    }
    if found {
        text = protocols::trim(&collapse(&text, false)).to_vec();
    }
    Ok(text)
}
pub fn sanitize_text_field<C: EscapeContext>(
    ctx: &mut C,
    value: Value,
) -> Result<Value, EscapeError<C::Error>> {
    let clean = sanitize_fields(ctx, &value, false)?;
    Ok(apply_filters(
        ctx,
        "sanitize_text_field",
        Value::String(clean),
        &[value],
    ))
}
pub fn sanitize_textarea_field<C: EscapeContext>(
    ctx: &mut C,
    value: Value,
) -> Result<Value, EscapeError<C::Error>> {
    let clean = sanitize_fields(ctx, &value, true)?;
    Ok(apply_filters(
        ctx,
        "sanitize_textarea_field",
        Value::String(clean),
        &[value],
    ))
}
