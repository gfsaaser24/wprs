//! blocks/site-logo.php::render_block_core_site_logo: get_custom_logo() with
//! the block's width, link and target attributes.
use crate::{ThemeContext, ThemeError};
use wprs_blocks::Block;
use wprs_html::tag_processor::{Attribute, AttributeValue, Query, TagProcessor};
use wprs_php::Value;

/// `(float) $value` for a block attribute.
fn float(value: &Value) -> f64 {
    match value {
        Value::Float(f) => *f,
        Value::Int(n) => *n as f64,
        Value::Bool(true) => 1.0,
        Value::String(_) => value.numeric_value().map_or(0.0, |n| match n {
            Value::Float(f) => f,
            other => other.to_int() as f64,
        }),
        _ => 0.0,
    }
}

/// preg_replace( '#<a.*?>(.*?)</a>#i', '\1', $html ): removes the anchor
/// around the logo. `.` does not match a newline, which the markup of a
/// logo never holds.
fn unlink(html: &[u8]) -> Result<Vec<u8>, ThemeError> {
    if html.iter().any(|b| *b == b'\n' || *b == b'\r') {
        return Err(ThemeError::Unsupported(
            "site-logo link removal over several lines".into(),
        ));
    }
    let lower = html.to_ascii_lowercase();
    let find = |needle: &[u8], from: usize| {
        lower[from..]
            .windows(needle.len())
            .position(|w| w == needle)
            .map(|at| at + from)
    };
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(open) = find(b"<a", at) {
        let Some(close_bracket) = find(b">", open + 2) else {
            break;
        };
        let Some(end) = find(b"</a>", close_bracket + 1) else {
            break;
        };
        out.extend_from_slice(&html[at..open]);
        out.extend_from_slice(&html[close_bracket + 1..end]);
        at = end + 4;
    }
    out.extend_from_slice(&html[at..]);
    Ok(out)
}

pub fn render<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<Vec<u8>, ThemeError> {
    let width = crate::blocks::attribute(block, &["width"])
        .map(float)
        .filter(|w| *w != 0.0);
    let mut logo = crate::classic::mods::get_custom_logo_with_width(ctx, width)?;
    if logo.is_empty() || logo == b"0" {
        return Ok(Vec::new());
    }
    let is_link = crate::blocks::boolean(block, "isLink", true);
    let target = crate::blocks::string(block, "linkTarget").unwrap_or_else(|| b"_self".to_vec());
    if !is_link {
        logo = unlink(&logo)?;
    }
    if is_link && target == b"_blank" {
        let mut processor = TagProcessor::new(logo.clone());
        let anchor = Query {
            tag_name: Some(b"A".to_vec()),
            class_name: None,
            match_offset: 1,
            visit_closers: false,
        };
        processor.next_tag(Some(&anchor));
        if matches!(processor.get_attribute(b"rel"), Some(Attribute::Value(rel)) if rel == b"home")
        {
            processor.set_attribute(
                b"aria-label",
                AttributeValue::Text(b"(Home link, opens in a new tab)".to_vec()),
            );
            processor.set_attribute(b"target", AttributeValue::Text(target));
        }
        logo = processor.get_updated_html();
    }
    let classes: &[u8] = if width.is_none() {
        b"is-default-size"
    } else {
        b""
    };
    let attrs = crate::blocks::wrapper(ctx, block, classes)?;
    Ok([b"<div ".as_slice(), &attrs, b">", &logo, b"</div>"].concat())
}

/// The dynamic blocks this module renders (their render_callback).
pub(crate) fn renderers<C: ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    vec![crate::blocks::Renderer::new(
        b"core/site-logo",
        |ctx, block, _| render(ctx, block),
    )]
}
