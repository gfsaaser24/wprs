//! category-template.php term lists and the public post-terms callback.
use crate::blocks::{attribute, string, wrapper};
use crate::{ThemeContext, ThemeError};
use wprs_blocks::Block;
use wprs_feeds::content;
use wprs_hooks::apply_filters;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::{Row, wp_query::post_id};

fn unsupported<T>(part: &str) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

pub(crate) fn term_value(row: &Row) -> Value {
    let mut fields = PhpArray::new();
    for name in [
        "term_id",
        "name",
        "slug",
        "term_group",
        "term_taxonomy_id",
        "taxonomy",
        "description",
        "parent",
        "count",
        "filter",
    ] {
        let value = match name {
            "term_id" | "term_group" | "term_taxonomy_id" | "parent" | "count" => Value::Int(
                String::from_utf8_lossy(&content::field(row, name))
                    .parse()
                    .unwrap_or(0),
            ),
            "filter" => Value::String(b"raw".to_vec()),
            _ => Value::String(content::field(row, name)),
        };
        fields.insert(Key::from_bytes(name.as_bytes().to_vec()), value);
    }
    Value::Object {
        class: "WP_Term".into(),
        properties: fields,
    }
}

fn bytes(value: Value) -> Result<Vec<u8>, ThemeError> {
    match value {
        Value::String(value) => Ok(value),
        _ => unsupported("term link filter string coercion"),
    }
}

pub fn render<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<Vec<u8>, ThemeError> {
    let Some(post) = ctx.feed_state().post.clone() else {
        return Ok(Vec::new());
    };
    let Some(taxonomy) = string(block, "term") else {
        return Ok(Vec::new());
    };
    if !matches!(taxonomy.as_slice(), b"category" | b"post_tag") {
        return Ok(Vec::new());
    }
    let id = post_id(&post);
    let taxonomy_name = String::from_utf8_lossy(&taxonomy).into_owned();
    let rows = wprs_feeds::terms::get_the_terms(ctx, id, &taxonomy_name)?;
    let mut terms = PhpArray::new();
    for (index, row) in rows.iter().enumerate() {
        terms.insert(Key::Int(index as i64), term_value(row));
    }
    let terms = Value::Array(terms);
    let filtered = apply_filters(
        ctx,
        "get_the_terms",
        terms.clone(),
        &[Value::Int(id), Value::String(taxonomy.clone())],
    );
    if !filtered.to_bool() {
        return Ok(Vec::new());
    }
    if filtered != terms {
        return unsupported("filtered post term objects");
    }
    let mut links = PhpArray::new();
    for (index, row) in rows.iter().enumerate() {
        let url = wprs_feeds::permalinks::get_term_link(ctx, row)?;
        let url = content::esc_url(ctx, &url)?;
        links.insert(
            Key::Int(index as i64),
            Value::String(
                [
                    b"<a href=\"".as_slice(),
                    &url,
                    b"\" rel=\"tag\">",
                    &content::field(row, "name"),
                    b"</a>",
                ]
                .concat(),
            ),
        );
    }
    let links = apply_filters(
        ctx,
        &format!("term_links-{taxonomy_name}"),
        Value::Array(links),
        &[],
    );
    let Value::Array(links) = links else {
        return unsupported("term links array filter");
    };
    let links: Vec<Vec<u8>> = links
        .iter()
        .map(|(_, value)| bytes(value.clone()))
        .collect::<Result<_, _>>()?;
    let mut classes = [b"taxonomy-".as_slice(), &taxonomy].concat();
    if let Some(align) = string(block, "textAlign") {
        classes.extend([b" has-text-align-".as_slice(), &align].concat());
    }
    if crate::blocks::has_link_color(block) {
        classes.extend(b" has-link-color");
    }
    let attrs = wrapper(ctx, block, &classes)?;
    let mut prefix = [b"<div ".as_slice(), &attrs, b">"].concat();
    let mut suffix = b"</div>".to_vec();
    for (property, before) in [("prefix", true), ("suffix", false)] {
        if let Some(text) =
            string(block, property).filter(|value| !value.is_empty() && value != b"0")
        {
            if text.iter().any(|byte| b"<&\\\0".contains(byte)) {
                return unsupported("post terms prefix/suffix post KSES");
            }
            let text = [
                format!("<span class=\"wp-block-post-terms__{property}\">").as_bytes(),
                &text,
                b"</span>",
            ]
            .concat();
            if before {
                prefix.extend(text);
            } else {
                suffix = [text, suffix].concat();
            }
        }
    }
    // block.json defaults separator to ", "; an empty one becomes " ".
    let separator = match attribute(block, &["separator"]) {
        None => b", ".to_vec(),
        Some(_) => string(block, "separator")
            .filter(|value| !value.is_empty() && value != b"0")
            .unwrap_or_else(|| b" ".to_vec()),
    };
    let separator = match wprs_formatting::escaping::esc_html(ctx, &separator)
        .map_err(|error| ThemeError::Unsupported(format!("term separator escaping: {error:?}")))?
    {
        Value::String(value) => value,
        _ => return unsupported("term separator escape filter coercion"),
    };
    let separator = [
        b"<span class=\"wp-block-post-terms__separator\">".as_slice(),
        &separator,
        b"</span>",
    ]
    .concat();
    Ok([prefix, links.join(separator.as_slice()), suffix].concat())
}

/// The dynamic blocks this module renders (their render_callback).
pub(crate) fn renderers<C: crate::ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    use crate::blocks::Renderer;
    vec![Renderer::new(b"core/post-terms", |ctx, block, _| {
        render(ctx, block)
    })]
}
