//! blocks/term-template.php::render_block_core_term_template: the
//! `termQuery` context through WP_Term_Query, each term rendering the inner
//! blocks (as `core/null`, `dynamic => false`) with termId/taxonomy context.
//!
//! `include` lists, `showNested` (child_of), inheriting from a term archive
//! with showNested, and orderby values other than name/count refuse.
use crate::blocks::wrapper;
use crate::term_query::{TermArgs, get_terms};
use crate::widgets::{key, unsupported};
use crate::{ThemeContext, ThemeError};
use wprs_blocks::Block;
use wprs_feeds::content;
use wprs_php::{PhpArray, Value};
use wprs_query::wp_query::QueriedObject;

fn field(query: &PhpArray, name: &str) -> Value {
    query.get(&key(name)).cloned().unwrap_or(Value::Null)
}

fn text(value: &Value) -> Result<String, ThemeError> {
    Ok(String::from_utf8_lossy(&crate::widgets::strval(value)?).into_owned())
}

pub fn render<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<Vec<u8>, ThemeError> {
    let query = match ctx.render_state().context.get(&key("termQuery")) {
        Some(Value::Array(query)) if !query.is_empty() => query.clone(),
        Some(value) if value.to_bool() => return unsupported("non-array termQuery context"),
        _ => return Ok(Vec::new()),
    };
    let number = field(&query, "perPage").to_int();
    let order = text(&field(&query, "order"))?;
    let orderby = text(&field(&query, "orderBy"))?;
    let hide_empty = field(&query, "hideEmpty").to_bool();
    let show_nested = field(&query, "showNested").to_bool();
    let main = ctx.theme_state().main.clone();
    let inherit = field(&query, "inherit").to_bool()
        && main
            .as_ref()
            .is_some_and(|m| m.flags.is_tax || m.flags.is_category || m.flags.is_tag);
    let (taxonomy, parent) = if inherit {
        let main = main.expect("inherit requires a main query");
        let Some(QueriedObject::Term(term)) =
            wprs_query::wp_query::get_queried_object(ctx, &main)?.0
        else {
            return unsupported("term-template inherit without a queried term");
        };
        let taxonomy = String::from_utf8_lossy(&content::field(&term, "taxonomy")).into_owned();
        let id = Value::String(content::field(&term, "term_id")).to_int();
        let hierarchical =
            wprs_model::registry::taxonomy(taxonomy.as_bytes()).is_some_and(|t| t.hierarchical);
        if hierarchical && show_nested {
            return unsupported("term-template child_of");
        }
        (taxonomy, hierarchical.then_some(id))
    } else {
        let taxonomy = text(&field(&query, "taxonomy"))?;
        if field(&query, "include").to_bool() {
            return unsupported("term-template include lists");
        }
        let hierarchical =
            wprs_model::registry::taxonomy(taxonomy.as_bytes()).is_some_and(|t| t.hierarchical);
        (taxonomy, (hierarchical && !show_nested).then_some(0))
    };
    if number < 0 {
        return unsupported("term-template negative perPage");
    }
    if !matches!(orderby.as_str(), "name" | "count") {
        return unsupported("term-template orderby");
    }
    let terms = get_terms(
        ctx,
        &TermArgs {
            taxonomy: &taxonomy,
            orderby: &orderby,
            order: &order,
            hide_empty,
            hierarchical: true,
            parent,
            number,
            pad_counts: false,
        },
    )?;
    if terms.is_empty() {
        return Ok(Vec::new());
    }
    let saved = std::mem::take(&mut ctx.render_state().context);
    let result = (|| -> Result<Vec<u8>, ThemeError> {
        let mut out = Vec::new();
        for term in &terms {
            let id = Value::String(content::field(term, "term_id")).to_int();
            let taxonomy = content::field(term, "taxonomy");
            let mut context = PhpArray::new();
            context.insert(key("termId"), Value::Int(id));
            context.insert(key("taxonomy"), Value::String(taxonomy.clone()));
            ctx.render_state().context = context;
            let mut instance = block.clone();
            instance.name = Some(b"core/null".to_vec());
            let html = wprs_blocks::render::render_static(ctx, &instance)
                .map_err(|e| ThemeError::Unsupported(e.to_string()))?;
            let tax = String::from_utf8_lossy(&taxonomy).into_owned();
            let classes = format!("wp-block-term term-{id} {tax} taxonomy-{tax}");
            out.extend(b"<li class=\"");
            out.extend(content::esc_attr(ctx, classes.as_bytes())?);
            out.extend(b"\">");
            out.extend(html);
            out.extend(b"</li>");
        }
        Ok(out)
    })();
    ctx.render_state().context = saved;
    let content = result?;
    let classes: &[u8] = if crate::blocks::has_link_color(block) {
        b"has-link-color"
    } else {
        b""
    };
    let attributes = wrapper(ctx, block, classes)?;
    Ok([b"<ul ".as_slice(), &attributes, b">", &content, b"</ul>"].concat())
}

/// The dynamic blocks this module renders (their render_callback).
pub(crate) fn renderers<C: crate::ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    use crate::blocks::Renderer;
    vec![Renderer::new(b"core/term-template", |ctx, block, _| {
        render(ctx, block)
    })]
}
