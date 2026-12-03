//! blocks/categories.php::render_block_core_categories with the
//! category-template.php wp_list_categories(), wp_dropdown_categories() and
//! the Walker_Category / Walker_CategoryDropdown trees they walk.
//!
//! Supported taxonomies are `category` and `post_tag` (their labels are
//! ported). Padded counts over a non-empty term hierarchy, enhanced query
//! pagination, labels needing KSES, walker filter callbacks and translated
//! locales refuse explicitly.
use crate::blocks::{escaped, wrapper};
use crate::term_query::{TermArgs, get_terms};
use crate::widgets::{
    attributes, dropdown_script, get, key, query_var, require_unhooked, strval, truthy, unsupported,
};
use crate::{ThemeContext, ThemeError};
use wprs_blocks::Block;
use wprs_feeds::{content, permalinks};
use wprs_php::Value;
use wprs_query::Row;

const DROPDOWN_JS: &str = include_str!("../categories_dropdown.js");

struct Labels {
    query_var: &'static str,
    singular: &'static str,
    label: &'static str,
    no_terms: &'static str,
}

fn labels(taxonomy: &str) -> Option<Labels> {
    match taxonomy {
        "category" => Some(Labels {
            query_var: "category_name",
            singular: "Category",
            label: "Categories",
            no_terms: "No categories",
        }),
        "post_tag" => Some(Labels {
            query_var: "tag",
            singular: "Tag",
            label: "Tags",
            no_terms: "No tags",
        }),
        _ => None,
    }
}

/// apply_filters( 'list_cats', $name, $category ).
fn list_cats<C: ThemeContext>(
    ctx: &mut C,
    name: Vec<u8>,
    category: Option<&Row>,
) -> Result<Vec<u8>, ThemeError> {
    let term = category.map_or(Value::Null, crate::terms::term_value);
    let filtered = wprs_hooks::apply_filters(ctx, "list_cats", Value::String(name), &[term]);
    crate::comments::take_error(ctx)?;
    crate::classic::take_hook_error(ctx)?;
    match filtered {
        Value::String(name) => Ok(name),
        _ => unsupported("non-string list_cats results"),
    }
}

fn int(row: &Row, name: &str) -> i64 {
    Value::String(content::field(row, name)).to_int()
}

/// Walker::walk() over term rows: flat for `max_depth` -1, otherwise by
/// parent with orphans appended when `max_depth` is 0.
/// Walker::start_el for one term at a depth.
type StartEl<'f> = dyn FnMut(&Row, i64, &mut Vec<u8>) -> Result<(), ThemeError> + 'f;

fn push_child<'a>(children: &mut Vec<(i64, Vec<&'a Row>)>, e: &'a Row) {
    let parent = int(e, "parent");
    match children.iter_mut().find(|(p, _)| *p == parent) {
        Some((_, list)) => list.push(e),
        None => children.push((parent, vec![e])),
    }
}

fn walk(
    elements: &[Row],
    max_depth: i64,
    el: &mut StartEl<'_>,
    lvl: &mut dyn FnMut(bool, i64, &mut Vec<u8>),
    end_el: &mut dyn FnMut(&mut Vec<u8>),
) -> Result<Vec<u8>, ThemeError> {
    let mut output = Vec::new();
    if max_depth < -1 || elements.is_empty() {
        return Ok(output);
    }
    if max_depth == -1 {
        for e in elements {
            el(e, 0, &mut output)?;
            end_el(&mut output);
        }
        return Ok(output);
    }
    let mut top: Vec<&Row> = Vec::new();
    let mut children: Vec<(i64, Vec<&Row>)> = Vec::new();
    for e in elements {
        if int(e, "parent") == 0 {
            top.push(e);
        } else {
            push_child(&mut children, e);
        }
    }
    if top.is_empty() {
        let root = int(&elements[0], "parent");
        children.clear();
        for e in elements {
            if int(e, "parent") == root {
                top.push(e);
            } else {
                push_child(&mut children, e);
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn display<'a>(
        element: &'a Row,
        children: &mut Vec<(i64, Vec<&'a Row>)>,
        max_depth: i64,
        depth: i64,
        output: &mut Vec<u8>,
        el: &mut StartEl<'_>,
        lvl: &mut dyn FnMut(bool, i64, &mut Vec<u8>),
        end_el: &mut dyn FnMut(&mut Vec<u8>),
    ) -> Result<(), ThemeError> {
        let id = int(element, "term_id");
        el(element, depth, output)?;
        let mut newlevel = false;
        if (max_depth == 0 || max_depth > depth + 1)
            && let Some(at) = children.iter().position(|(p, _)| *p == id)
        {
            let kids = children[at].1.clone();
            for child in kids {
                if !newlevel {
                    newlevel = true;
                    lvl(true, depth, output);
                }
                display(
                    child,
                    children,
                    max_depth,
                    depth + 1,
                    output,
                    el,
                    lvl,
                    end_el,
                )?;
            }
            children.retain(|(p, _)| *p != id);
        }
        if newlevel {
            lvl(false, depth, output);
        }
        end_el(output);
        Ok(())
    }
    for e in top {
        display(e, &mut children, max_depth, 0, &mut output, el, lvl, end_el)?;
    }
    if max_depth == 0 {
        for (_, orphans) in std::mem::take(&mut children) {
            for op in orphans {
                let mut none = Vec::new();
                display(op, &mut none, 1, 0, &mut output, el, lvl, end_el)?;
            }
        }
    }
    Ok(output)
}

/// The current term from the main query for Walker_Category's classes.
fn current_term<C: ThemeContext>(ctx: &mut C, taxonomy: &str) -> Result<Option<Row>, ThemeError> {
    let Some(main) = ctx.theme_state().main.clone() else {
        return Ok(None);
    };
    if !(main.flags.is_category || main.flags.is_tax || main.flags.is_tag) {
        return Ok(None);
    }
    let (object, id) = wprs_query::wp_query::get_queried_object(ctx, &main)?;
    match object {
        Some(wprs_query::wp_query::QueriedObject::Term(term))
            if content::field(&term, "taxonomy") == taxonomy.as_bytes() && id != 0 =>
        {
            Ok(Some(term))
        }
        _ => Ok(None),
    }
}

fn term_by_id<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    taxonomy: &str,
) -> Result<Option<Row>, ThemeError> {
    let prefix = ctx.table_prefix();
    Ok(ctx
        .query_rows(&format!(
            "SELECT t.*, tt.* FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE t.term_id = {id} AND tt.taxonomy = '{taxonomy}' LIMIT 1"
        ))?
        .into_iter()
        .next())
}

/// wp_list_categories() with `echo => false`, `title_li => ''` and the list style.
pub(crate) fn list_categories<C: ThemeContext>(
    ctx: &mut C,
    taxonomy: &str,
    hierarchical: bool,
    show_count: bool,
    hide_empty: bool,
    top_level: bool,
    no_terms: &str,
) -> Result<Vec<u8>, ThemeError> {
    let categories = get_terms(
        ctx,
        &TermArgs {
            taxonomy,
            orderby: "name",
            order: "ASC",
            hide_empty,
            hierarchical,
            parent: top_level.then_some(0),
            number: 0,
            // wp_list_categories / wp_dropdown_categories default.
            pad_counts: show_count && hierarchical,
        },
    )?;
    if categories.is_empty() {
        return Ok(format!("<li class=\"cat-item-none\">{no_terms}</li>").into_bytes());
    }
    let current = current_term(ctx, taxonomy)?;
    // Walker_Category::start_el's ancestor chain of the current term.
    let mut chain: Vec<Row> = Vec::new();
    if let Some(term) = &current {
        chain.push(term.clone());
        let mut parent = int(term, "parent");
        let mut seen = vec![int(term, "term_id")];
        while parent != 0 && !seen.contains(&parent) {
            seen.push(parent);
            let Some(next) = term_by_id(ctx, parent, taxonomy)? else {
                break;
            };
            parent = int(&next, "parent");
            chain.push(next);
        }
    }
    let ctx_cell = std::cell::RefCell::new(ctx);
    let mut el = |category: &Row, _depth: i64, output: &mut Vec<u8>| -> Result<(), ThemeError> {
        let ctx = &mut **ctx_cell.borrow_mut();
        let name = escaped(ctx, &content::field(category, "name"))?;
        let name = list_cats(ctx, name, Some(category))?;
        if name.is_empty() {
            return unsupported("category with an empty name");
        }
        let href = permalinks::get_term_link(ctx, category)?;
        let mut link = b"<a".to_vec();
        if !href.is_empty() {
            link.extend(b" href=\"");
            link.extend(content::esc_url(ctx, &href)?);
            link.extend(b"\"");
        }
        link.extend(b">");
        link.extend(&name);
        link.extend(b"</a>");
        if show_count {
            link.extend(
                format!(
                    " ({})",
                    crate::comments::number_format_i18n(int(category, "count"))
                )
                .as_bytes(),
            );
        }
        let id = int(category, "term_id");
        let mut classes = vec!["cat-item".to_string(), format!("cat-item-{id}")];
        if let Some(term) = chain.first() {
            if id == int(term, "term_id") {
                classes.push("current-cat".into());
                link = content::replace(&link, b"<a", b"<a aria-current=\"page\"");
            } else if id == int(term, "parent") {
                classes.push("current-cat-parent".into());
            }
            if chain.iter().any(|t| int(t, "parent") == id) {
                classes.push("current-cat-ancestor".into());
            }
        }
        output.extend(b"\t<li class=\"");
        output.extend(escaped(ctx, classes.join(" ").as_bytes())?);
        output.extend(b"\">");
        output.extend(link);
        output.extend(b"\n");
        Ok(())
    };
    let mut lvl = |start: bool, depth: i64, output: &mut Vec<u8>| {
        output.extend("\t".repeat(usize::try_from(depth).unwrap_or(0)).as_bytes());
        output.extend(if start {
            b"<ul class='children'>\n".as_slice()
        } else {
            b"</ul>\n".as_slice()
        });
    };
    let mut end_el = |output: &mut Vec<u8>| output.extend(b"</li>\n");
    walk(
        &categories,
        if hierarchical { 0 } else { -1 },
        &mut el,
        &mut lvl,
        &mut end_el,
    )
}

#[allow(clippy::too_many_arguments)]
/// wp_dropdown_categories() with the block's arguments.
fn dropdown_categories<C: ThemeContext>(
    ctx: &mut C,
    taxonomy: &str,
    id: &str,
    name: &str,
    hierarchical: bool,
    show_count: bool,
    hide_empty: bool,
    top_level: bool,
    show_option_none: &str,
    selected: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    dropdown_categories_by(
        ctx,
        taxonomy,
        id,
        name,
        hierarchical,
        show_count,
        hide_empty,
        top_level,
        show_option_none,
        selected,
        "slug",
    )
}

#[allow(clippy::too_many_arguments)]
/// wp_dropdown_categories() with `value_field` 'slug' or 'term_id'.
pub(crate) fn dropdown_categories_by<C: ThemeContext>(
    ctx: &mut C,
    taxonomy: &str,
    id: &str,
    name: &str,
    hierarchical: bool,
    show_count: bool,
    hide_empty: bool,
    top_level: bool,
    show_option_none: &str,
    selected: &[u8],
    value_field: &str,
) -> Result<Vec<u8>, ThemeError> {
    let categories = get_terms(
        ctx,
        &TermArgs {
            taxonomy,
            orderby: "name",
            order: "ASC",
            hide_empty,
            hierarchical,
            parent: top_level.then_some(0),
            number: 0,
            // wp_list_categories / wp_dropdown_categories default.
            pad_counts: show_count && hierarchical,
        },
    )?;
    let mut output = format!(
        "<select  name='{}' id='{}' class='postform'>\n",
        String::from_utf8_lossy(&escaped(ctx, name.as_bytes())?),
        String::from_utf8_lossy(&escaped(ctx, id.as_bytes())?)
    )
    .into_bytes();
    let show_option_none =
        String::from_utf8_lossy(&list_cats(ctx, show_option_none.as_bytes().to_vec(), None)?)
            .into_owned();
    if categories.is_empty() {
        output.extend(
            format!("\t<option value='-1' selected='selected'>{show_option_none}</option>\n")
                .as_bytes(),
        );
    } else {
        let selected_attr = if selected == b"-1" {
            " selected='selected'"
        } else {
            ""
        };
        output.extend(
            format!("\t<option value='-1'{selected_attr}>{show_option_none}</option>\n").as_bytes(),
        );
        let ctx_cell = std::cell::RefCell::new(ctx);
        let mut el = |category: &Row, depth: i64, output: &mut Vec<u8>| -> Result<(), ThemeError> {
            let ctx = &mut **ctx_cell.borrow_mut();
            let value = content::field(category, value_field);
            output.extend(format!("\t<option class=\"level-{depth}\" value=\"").as_bytes());
            output.extend(escaped(ctx, &value)?);
            output.extend(b"\"");
            if value == selected {
                output.extend(b" selected=\"selected\"");
            }
            output.extend(b">");
            output.extend(
                "&nbsp;"
                    .repeat(usize::try_from(depth * 3).unwrap_or(0))
                    .as_bytes(),
            );
            let name = list_cats(ctx, content::field(category, "name"), Some(category))?;
            output.extend(name);
            if show_count {
                output.extend(
                    format!(
                        "&nbsp;&nbsp;({})",
                        crate::comments::number_format_i18n(int(category, "count"))
                    )
                    .as_bytes(),
                );
            }
            output.extend(b"</option>\n");
            Ok(())
        };
        let mut lvl = |_: bool, _: i64, _: &mut Vec<u8>| {};
        let mut end_el = |_: &mut Vec<u8>| {};
        output.extend(walk(
            &categories,
            if hierarchical { 0 } else { -1 },
            &mut el,
            &mut lvl,
            &mut end_el,
        )?);
    }
    output.extend(b"</select>\n");
    Ok(output)
}

/// render_block_core_categories' static $block_id.
#[derive(Debug, Default)]
struct BlockId(usize);

pub fn render<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<Vec<u8>, ThemeError> {
    require_unhooked(
        ctx,
        &[
            "get_categories_taxonomy",
            "category_list_link_attributes",
            "category_css_class",
            "wp_list_categories",
            "wp_dropdown_cats",
        ],
    )?;
    let block_id = {
        let state = ctx.theme_state().features.get_mut::<BlockId>();
        state.0 += 1;
        state.0
    };
    let attrs = attributes(block)?;
    let taxonomy = match get(&attrs, "taxonomy") {
        Value::String(s) => String::from_utf8_lossy(&s).into_owned(),
        _ => return unsupported("non-string categories taxonomy"),
    };
    let Some(labels) = labels(&taxonomy) else {
        return unsupported(format!("categories block for the {taxonomy} taxonomy"));
    };
    let singular_label =
        wprs_feeds::i18n::translate_context(ctx, labels.singular, "taxonomy singular name")?;
    let general_label =
        wprs_feeds::i18n::translate_context(ctx, labels.label, "taxonomy general name")?;
    let no_terms_label = wprs_feeds::i18n::translate(ctx, labels.no_terms)?;
    let hierarchical = truthy(&attrs, "showHierarchy");
    let show_count = truthy(&attrs, "showPostCounts");
    let hide_empty = !truthy(&attrs, "showEmpty");
    let top_level = truthy(&attrs, "showOnlyTopLevel");
    let (kind, markup) = if truthy(&attrs, "displayAsDropdown") {
        let id = format!("wp-block-categories-{block_id}");
        let selected = strval(&query_var(ctx, labels.query_var))?;
        let show_label: &[u8] = if truthy(&attrs, "showLabel") {
            b""
        } else {
            b" screen-reader-text"
        };
        let label_text = if truthy(&attrs, "label") {
            let label = strval(&get(&attrs, "label"))?;
            if label.iter().any(|b| b"<>&\0".contains(b)) {
                return unsupported("categories label needing KSES");
            }
            label
        } else {
            general_label.into_bytes()
        };
        let select_tpl = wprs_feeds::i18n::translate(ctx, "Select %s")?;
        let select_label = wprs_feeds::i18n::sprintf_str(&select_tpl, &[&singular_label]);
        let mut items = dropdown_categories(
            ctx,
            &taxonomy,
            &id,
            labels.query_var,
            hierarchical,
            show_count,
            hide_empty,
            top_level,
            &select_label,
            &selected,
        )?;
        // preg_replace( '#(?<=</select>)#', $script, $items, 1 ).
        let script = dropdown_script(
            ctx,
            DROPDOWN_JS,
            &id,
            "build_dropdown_script_block_core_categories",
        )?;
        if let Some(at) = items.windows(9).position(|w| w == b"</select>") {
            items.splice(at + 9..at + 9, script);
        }
        let mut markup = b"<label class=\"wp-block-categories__label".to_vec();
        markup.extend(show_label);
        markup.extend(b"\" for=\"");
        markup.extend(escaped(ctx, id.as_bytes())?);
        markup.extend(b"\">");
        markup.extend(label_text);
        markup.extend(b"</label>");
        markup.extend(items);
        ("dropdown", markup)
    } else {
        if ctx
            .render_state()
            .context
            .get(&key("enhancedPagination"))
            .is_some_and(Value::to_bool)
        {
            return unsupported("categories block with enhanced pagination");
        }
        let items = list_categories(
            ctx,
            &taxonomy,
            hierarchical,
            show_count,
            hide_empty,
            top_level,
            &no_terms_label,
        )?;
        ("list", items)
    };
    let class = format!("wp-block-categories-{kind} wp-block-categories-taxonomy-{taxonomy}");
    let wrapper_attributes = wrapper(ctx, block, class.as_bytes())?;
    let tag = if kind == "list" { "ul" } else { "div" };
    Ok(crate::blocks::wrap(tag, &wrapper_attributes, &markup))
}

/// The dynamic blocks this module renders (their render_callback).
pub(crate) fn renderers<C: crate::ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    use crate::blocks::Renderer;
    vec![Renderer::new(b"core/categories", |ctx, block, _| {
        render(ctx, block)
    })]
}
