//! blocks/term-name.php and blocks/term-count.php: the term from the
//! `termId`/`taxonomy` block context or the queried term.
//!
//! Link colours (element styles) refuse until the element supports land.
use crate::blocks::{wrap, wrapper};
use crate::widgets::{attributes, get, key, strval, unsupported};
use crate::{ThemeContext, ThemeError};
use wprs_blocks::{Block, registry};
use wprs_feeds::{content, permalinks};
use wprs_php::Value;
use wprs_query::Row;

fn context<C: ThemeContext>(ctx: &mut C, name: &str) -> Option<Value> {
    ctx.render_state()
        .context
        .get(&key(name))
        .cloned()
        .filter(|v| !matches!(v, Value::Null))
}

/// get_term( $id, $taxonomy ) for an integer ID and a taxonomy name: None
/// for a WP_Error (unregistered taxonomy) or a missing term.
pub(crate) fn get_term<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    taxonomy: &[u8],
) -> Result<Option<Row>, ThemeError> {
    crate::widgets::require_unhooked(ctx, &["get_term"])?;
    if id <= 0 || wprs_model::registry::taxonomy(taxonomy).is_none() {
        return Ok(None);
    }
    let taxonomy = String::from_utf8_lossy(taxonomy).into_owned();
    Ok(wprs_query::cache::get_term(ctx, id, Some(&taxonomy))?)
}

/// get_term( termId, taxonomy ) from context, else a WP_Term queried object.
fn term<C: ThemeContext>(ctx: &mut C) -> Result<Option<Row>, ThemeError> {
    crate::widgets::require_unhooked(ctx, &["get_term"])?;
    if let (Some(id), Some(taxonomy)) = (context(ctx, "termId"), context(ctx, "taxonomy")) {
        let taxonomy = strval(&taxonomy)?;
        return get_term(ctx, id.to_int(), &taxonomy);
    }
    let Some(main) = ctx.theme_state().main.clone() else {
        return Ok(None);
    };
    match wprs_query::wp_query::get_queried_object(ctx, &main)?.0 {
        Some(wprs_query::wp_query::QueriedObject::Term(term)) => Ok(Some(term)),
        _ => Ok(None),
    }
}

fn link_color(block: &Block) -> bool {
    match &block.attrs {
        Value::Array(attrs) => {
            registry::array_get(attrs, &["style", "elements", "link", "color", "text"]).is_some()
        }
        _ => false,
    }
}

/// render_block_core_term_name.
pub fn name<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<Vec<u8>, ThemeError> {
    if link_color(block) {
        return unsupported("term-name link colour");
    }
    let Some(term) = term(ctx)? else {
        return Ok(Vec::new());
    };
    let attrs = attributes(block)?;
    let mut name = content::field(&term, "name");
    // `0 === $level ? 'p' : 'h' . (int) $level`.
    let tag = match get(&attrs, "level") {
        Value::Int(0) => "p".to_string(),
        other => format!("h{}", other.to_int()),
    };
    if crate::widgets::truthy(&attrs, "isLink") {
        let link = permalinks::get_term_link(ctx, &term)?;
        name = [
            b"<a href=\"".as_slice(),
            &content::esc_url(ctx, &link)?,
            b"\">",
            &name,
            b"</a>",
        ]
        .concat();
    }
    let mut classes = Vec::new();
    if let Some(align) = attrs.get(&key("textAlign")) {
        classes.extend(b"has-text-align-");
        classes.extend(strval(align)?);
    }
    let attributes = wrapper(ctx, block, &classes)?;
    Ok(wrap(&tag, &attributes, &name))
}

/// render_block_core_term_count.
pub fn count<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<Vec<u8>, ThemeError> {
    let Some(term) = term(ctx)? else {
        return Ok(Vec::new());
    };
    let attrs = attributes(block)?;
    let count = String::from_utf8_lossy(&content::field(&term, "count")).into_owned();
    let count = match get(&attrs, "bracketType") {
        Value::String(s) => match s.as_slice() {
            b"round" => format!("({count})"),
            b"square" => format!("[{count}]"),
            b"curly" => format!("{{{count}}}"),
            b"angle" => format!("<{count}>"),
            _ => count,
        },
        _ => count,
    };
    let attributes = wrapper(ctx, block, b"")?;
    Ok(wrap("div", &attributes, count.as_bytes()))
}

/// The dynamic blocks this module renders (their render_callback).
pub(crate) fn renderers<C: crate::ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    use crate::blocks::Renderer;
    vec![
        Renderer::new(b"core/term-name", |ctx, block, _| name(ctx, block)),
        Renderer::new(b"core/term-count", |ctx, block, _| count(ctx, block)),
    ]
}
