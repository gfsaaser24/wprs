//! blocks/breadcrumbs.php::render_block_core_breadcrumbs and its helpers.
//!
//! Post type archives refuse (core registers none with an archive), as do
//! callbacks on the block's own filters.
use crate::blocks::{escape_html, wrapper_attributes};
use crate::widgets::{
    attributes, get, key, query_var, require_unhooked, strval, truthy, unsupported,
};
use crate::{ThemeContext, ThemeError};
use wprs_blocks::Block;
use wprs_feeds::{content, permalinks};
use wprs_hooks::apply_filters;
use wprs_php::Value;
use wprs_query::Row;
use wprs_query::wp_query::{QueriedObject, WpQuery, post_id};

struct Item {
    label: Vec<u8>,
    url: Option<Vec<u8>>,
    allow_html: bool,
}

fn item(label: impl Into<Vec<u8>>, url: Option<Vec<u8>>) -> Item {
    Item {
        label: label.into(),
        url,
        allow_html: false,
    }
}

fn text(s: &[u8]) -> Value {
    Value::String(s.to_vec())
}

/// `(int) get_query_var( $name )`.
fn int_var<C: ThemeContext>(ctx: &mut C, name: &str) -> i64 {
    query_var(ctx, name).to_int()
}

/// block_core_breadcrumbs_is_paged.
fn is_paged<C: ThemeContext>(ctx: &mut C) -> bool {
    int_var(ctx, "paged") > 1
}

/// block_core_breadcrumbs_create_page_number_item.
fn page_number_item<C: ThemeContext>(ctx: &mut C, var: &str) -> Item {
    let paged = int_var(ctx, var);
    let n = crate::comments::number_format_i18n(paged);
    if var == "cpage" {
        return item(format!("Comments Page {n}"), None);
    }
    item(format!("Page {n}"), None)
}

/// block_core_breadcrumbs_create_item.
fn create_item<C: ThemeContext>(
    ctx: &mut C,
    label: Vec<u8>,
    paged: bool,
) -> Result<Item, ThemeError> {
    let url = if paged {
        Some(crate::query_loop::pagenum_url(ctx, 1)?)
    } else {
        None
    };
    Ok(item(label, url))
}

/// block_core_breadcrumbs_get_post_title.
fn post_title<C: ThemeContext>(ctx: &mut C, post: &Row) -> Result<Vec<u8>, ThemeError> {
    let title = content::get_the_title(ctx, post)?;
    Ok(if title.is_empty() {
        wprs_feeds::i18n::translate(ctx, "(no title)")?.into_bytes()
    } else {
        title
    })
}

fn load_post<C: ThemeContext>(ctx: &mut C, id: i64) -> Result<Option<Row>, ThemeError> {
    crate::comments::get_post(ctx, id)
}

fn parent(post: &Row) -> i64 {
    Value::String(content::field(post, "post_parent")).to_int()
}

/// WP_Query::is_front_page().
fn is_front_page<C: ThemeContext>(ctx: &mut C, main: &WpQuery) -> Result<bool, ThemeError> {
    let show = wprs_options::get(ctx, "show_on_front", None)?;
    if show == text(b"posts") && main.flags.is_home {
        return Ok(true);
    }
    let front = wprs_options::get(ctx, "page_on_front", None)?;
    if show != text(b"page") || !front.to_bool() || !main.flags.is_page {
        return Ok(false);
    }
    Ok(wprs_query::wp_query::get_queried_object(ctx, main)?.1 == front.to_int())
}

/// get_term( $id, $taxonomy ) as a raw row.
fn get_term<C: ThemeContext>(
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

/// block_core_breadcrumbs_get_term_ancestors_items.
fn term_ancestors<C: ThemeContext>(
    ctx: &mut C,
    term_id: i64,
    taxonomy: &str,
) -> Result<Vec<Item>, ThemeError> {
    let mut items = Vec::new();
    if !wprs_model::registry::taxonomy(taxonomy.as_bytes()).is_some_and(|t| t.hierarchical) {
        return Ok(items);
    }
    // get_ancestors( $term_id, $taxonomy, 'taxonomy' ).
    let mut ancestors: Vec<i64> = Vec::new();
    let mut term = get_term(ctx, term_id, taxonomy)?;
    while let Some(row) = &term {
        let parent = Value::String(content::field(row, "parent")).to_int();
        if parent == 0 || ancestors.contains(&parent) {
            break;
        }
        ancestors.push(parent);
        term = get_term(ctx, parent, taxonomy)?;
    }
    for id in ancestors.into_iter().rev() {
        if let Some(row) = get_term(ctx, id, taxonomy)? {
            let url = permalinks::get_term_link(ctx, &row)?;
            items.push(item(content::field(&row, "name"), Some(url)));
        }
    }
    Ok(items)
}

/// block_core_breadcrumbs_get_archive_breadcrumbs.
fn archive_items<C: ThemeContext>(ctx: &mut C, main: &WpQuery) -> Result<Vec<Item>, ThemeError> {
    let mut items = Vec::new();
    if main.flags.is_date {
        let mut year = strval(&query_var(ctx, "year"))?;
        let mut month = strval(&query_var(ctx, "monthnum"))?;
        let mut day = query_var(ctx, "day").to_int();
        if !Value::String(year.clone()).to_bool() {
            let m = strval(&query_var(ctx, "m"))?;
            if Value::String(m.clone()).to_bool() {
                year = m.iter().take(4).copied().collect();
                month = m.iter().skip(4).take(2).copied().collect();
                day = Value::String(m.iter().skip(6).take(2).copied().collect()).to_int();
            }
        }
        let paged = is_paged(ctx);
        if Value::String(year.clone()).to_bool() {
            let year_text = String::from_utf8_lossy(&year).into_owned();
            if Value::String(month.clone()).to_bool() {
                let url = permalinks::get_year_link(ctx, &year_text)?;
                items.push(item(year.clone(), Some(url)));
                let month_number = Value::String(month.clone()).to_int();
                if !year.iter().all(u8::is_ascii_digit) {
                    return unsupported("breadcrumbs mktime with a non-numeric year");
                }
                let loaded = wprs_feeds::i18n::loaded_locale(ctx)?;
                let loc_month = loaded.wp_locale.get_month(month_number as u32);
                let name = if loc_month.is_empty() {
                    crate::widgets::month_name(month_number)?.to_owned()
                } else {
                    loc_month.to_owned()
                };
                if day != 0 {
                    let url = permalinks::get_month_link(ctx, &year_text, month_number)?;
                    items.push(item(name.into_bytes(), Some(url)));
                    items.push(create_item(ctx, day.to_string().into_bytes(), paged)?);
                } else {
                    items.push(create_item(ctx, name.into_bytes(), paged)?);
                }
            } else {
                items.push(create_item(ctx, year, paged)?);
            }
        }
        if paged {
            items.push(page_number_item(ctx, "paged"));
        }
        return Ok(items);
    }
    let Some(queried) = wprs_query::wp_query::get_queried_object(ctx, main)?.0 else {
        return Ok(items);
    };
    let paged = is_paged(ctx);
    match queried {
        QueriedObject::Term(term) => {
            let taxonomy = String::from_utf8_lossy(&content::field(&term, "taxonomy")).into_owned();
            let id = Value::String(content::field(&term, "term_id")).to_int();
            items.extend(term_ancestors(ctx, id, &taxonomy)?);
            items.push(create_item(ctx, content::field(&term, "name"), paged)?);
        }
        _ if main.flags.is_post_type_archive => {
            return unsupported("breadcrumbs post type archives");
        }
        QueriedObject::User(id) if main.flags.is_author => {
            let prefix = ctx.table_prefix();
            let name = ctx
                .query_column(&format!(
                    "SELECT display_name FROM {prefix}users WHERE ID = {id} LIMIT 1"
                ))?
                .into_iter()
                .next()
                .unwrap_or_default();
            items.push(create_item(ctx, name, paged)?);
        }
        _ => {}
    }
    if paged {
        items.push(page_number_item(ctx, "paged"));
    }
    Ok(items)
}

/// block_core_breadcrumbs_get_terms_breadcrumbs.
fn terms_items<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    post_type: &str,
) -> Result<Vec<Item>, ThemeError> {
    // Public, REST-visible taxonomies of the post type, in registration order.
    let taxonomies: Vec<&str> = wprs_model::registry::object_taxonomies(post_type)
        .into_iter()
        .filter(|t| matches!(*t, "category" | "post_tag"))
        .collect();
    if taxonomies.is_empty() {
        return Ok(Vec::new());
    }
    require_unhooked(
        ctx,
        &["block_core_breadcrumbs_post_type_settings", "get_the_terms"],
    )?;
    let mut found = None;
    for taxonomy in taxonomies {
        let terms = wprs_feeds::terms::get_the_terms(ctx, id, taxonomy)?;
        if let Some(term) = terms.into_iter().next() {
            found = Some((taxonomy, term));
            break;
        }
    }
    let mut items = Vec::new();
    if let Some((taxonomy, term)) = found {
        let term_id = Value::String(content::field(&term, "term_id")).to_int();
        items.extend(term_ancestors(ctx, term_id, taxonomy)?);
        let url = permalinks::get_term_link(ctx, &term)?;
        items.push(item(content::field(&term, "name"), Some(url)));
    }
    Ok(items)
}

/// The single post/page branch; None returns ''.
fn singular_items<C: ThemeContext>(
    ctx: &mut C,
    attrs: &wprs_php::PhpArray,
    page_for_posts: &Value,
) -> Result<Option<Vec<Item>>, ThemeError> {
    let context = |ctx: &mut C, name: &str| {
        ctx.render_state()
            .context
            .get(&key(name))
            .cloned()
            .filter(|v| !matches!(v, Value::Null))
    };
    let (id, post_type) = match (context(ctx, "postId"), context(ctx, "postType")) {
        (Some(id), Some(post_type)) => (id, post_type),
        _ => match ctx.current_post() {
            Some((id, post_type)) => (Value::Int(id), Value::String(post_type)),
            None => return Ok(None),
        },
    };
    let Some(post) = load_post(ctx, id.to_int())? else {
        return Ok(None);
    };
    let mut post_type = String::from_utf8_lossy(&strval(&post_type)?).into_owned();
    let mut target = post_id(&post);
    let mut post_parent = parent(&post);
    let hierarchical = |name: &str| {
        wprs_model::registry::post_type(name.as_bytes()).is_some_and(|t| t.hierarchical)
    };
    if !hierarchical(&post_type)
        && post_parent != 0
        && let Some(parent_post) = load_post(ctx, post_parent)?
    {
        target = post_id(&parent_post);
        post_type =
            String::from_utf8_lossy(&content::field(&parent_post, "post_type")).into_owned();
        post_parent = parent(&parent_post);
    }
    if wprs_model::registry::post_type(post_type.as_bytes()).is_none() {
        return unsupported("breadcrumbs for an unregistered post type");
    }
    let show_terms = if !hierarchical(&post_type) && post_parent == 0 {
        true
    } else if wprs_model::registry::object_taxonomies(&post_type).is_empty() {
        false
    } else {
        get(attrs, "prefersTaxonomy").to_bool()
    };
    let mut items = Vec::new();
    // get_post_type_archive_link(): only `post` has one in core.
    if post_type == "post" {
        require_unhooked(ctx, &["post_type_archive_link"])?;
        let show = wprs_options::get(ctx, "show_on_front", None)?;
        let posts_page = if show == text(b"page") && page_for_posts.to_bool() {
            load_post(ctx, page_for_posts.to_int())?
        } else {
            None
        };
        let link = match &posts_page {
            Some(page) => content::get_permalink(ctx, page)?,
            None if show == text(b"page") && page_for_posts.to_bool() => Vec::new(),
            None => content::home_url(ctx, b"")?,
        };
        let home = permalinks::untrailingslashit(content::home_url(ctx, b"")?);
        if !link.is_empty() && home != permalinks::untrailingslashit(link.clone()) {
            let label = match &posts_page {
                Some(page) => post_title(ctx, page)?,
                None => b"Posts".to_vec(),
            };
            items.push(item(label, Some(link)));
        }
    }
    if !show_terms {
        // get_post_ancestors( $post_id ), outermost first.
        let mut ancestors = Vec::new();
        if let Some(start) = load_post(ctx, target)? {
            let first = parent(&start);
            if first != 0 && first != target {
                ancestors.push(first);
                let mut id = first;
                while let Some(ancestor) = load_post(ctx, id)? {
                    let next = parent(&ancestor);
                    if next == 0 || next == target || ancestors.contains(&next) {
                        break;
                    }
                    id = next;
                    ancestors.push(id);
                }
            }
        }
        for ancestor in ancestors.into_iter().rev() {
            let Some(row) = load_post(ctx, ancestor)? else {
                return unsupported("breadcrumbs ancestor that does not load");
            };
            let label = post_title(ctx, &row)?;
            let url = content::get_permalink(ctx, &row)?;
            items.push(Item {
                label,
                url: Some(url),
                allow_html: true,
            });
        }
    } else {
        items.extend(terms_items(ctx, target, &post_type)?);
    }
    let cpage = int_var(ctx, "cpage") > 1;
    let paged = int_var(ctx, "page") > 1 || cpage;
    let title = post_title(ctx, &post)?;
    if paged {
        let url = content::get_permalink(ctx, &post)?;
        items.push(Item {
            label: title,
            url: Some(url),
            allow_html: true,
        });
        items.push(page_number_item(ctx, if cpage { "cpage" } else { "page" }));
    } else {
        items.push(Item {
            label: title,
            url: None,
            allow_html: true,
        });
    }
    Ok(Some(items))
}

pub fn render<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<Vec<u8>, ThemeError> {
    let Some(main) = ctx.theme_state().main.clone() else {
        return unsupported("breadcrumbs without a main query");
    };
    let attrs = attributes(block)?;
    let front = is_front_page(ctx, &main)?;
    if !truthy(&attrs, "showOnHomePage") && front {
        return Ok(Vec::new());
    }
    let is_home = main.flags.is_home;
    let page_for_posts = wprs_options::get(ctx, "page_for_posts", None)?;
    let mut items: Vec<Item> = Vec::new();
    let show_on_front = wprs_options::get(ctx, "show_on_front", None)?;
    if truthy(&attrs, "showHomeItem") {
        let home_label = wprs_feeds::i18n::translate(ctx, "Home")?.into_bytes();
        if !front || (show_on_front == text(b"page") && int_var(ctx, "page") > 1) {
            let home = content::home_url(ctx, b"/")?;
            items.push(item(home_label, Some(home)));
        } else {
            let paged = is_paged(ctx);
            items.push(create_item(ctx, home_label, paged)?);
        }
    }
    if is_home {
        if page_for_posts.to_bool() {
            let label = match load_post(ctx, page_for_posts.to_int())? {
                Some(page) => post_title(ctx, &page)?,
                None => return unsupported("breadcrumbs with a missing page_for_posts"),
            };
            let paged = is_paged(ctx);
            items.push(create_item(ctx, label, paged)?);
        }
        if is_paged(ctx) {
            items.push(page_number_item(ctx, "paged"));
        }
    } else if front {
        if int_var(ctx, "page") > 1 {
            items.push(page_number_item(ctx, "page"));
        }
    } else if main.flags.is_search {
        let paged = is_paged(ctx);
        // get_search_query(): esc_attr of the filtered `s` query var.
        let search = match query_var(ctx, "s") {
            Value::String(s) => s,
            _ => Vec::new(),
        };
        let search = match apply_filters(ctx, "get_search_query", Value::String(search), &[]) {
            Value::String(s) => s,
            _ => return unsupported("non-string get_search_query result"),
        };
        let search = content::esc_attr(ctx, &search)?;
        let trimmed = wprs_formatting::chars::wp_trim_words(ctx, &search, 10, None)
            .map_err(|e| ThemeError::Unsupported(format!("wp_trim_words: {e:?}")))?;
        let tpl = wprs_feeds::i18n::translate(ctx, "Search results for: \"%s\"")?;
        let label =
            wprs_feeds::i18n::sprintf_str(&tpl, &[&String::from_utf8_lossy(&trimmed)]).into_bytes();
        items.push(create_item(ctx, label, paged)?);
        if paged {
            items.push(page_number_item(ctx, "paged"));
        }
    } else if main.flags.is_404 {
        let not_found = wprs_feeds::i18n::translate(ctx, "Page not found")?.into_bytes();
        items.push(item(not_found, None));
    } else if main.flags.is_archive {
        items.extend(archive_items(ctx, &main)?);
    } else {
        match singular_items(ctx, &attrs, &page_for_posts)? {
            Some(found) => items.extend(found),
            None => return Ok(Vec::new()),
        }
    }
    if !truthy(&attrs, "showCurrentItem") {
        items.pop();
    }
    require_unhooked(ctx, &["block_core_breadcrumbs_items"])?;
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let separator = strval(&get(&attrs, "separator"))?;
    let mut escaped_separator = Vec::new();
    for c in separator {
        if c == b'\\' || c == b'"' {
            escaped_separator.push(b'\\');
        }
        escaped_separator.push(c);
    }
    let style = [b"--separator: \"".as_slice(), &escaped_separator, b"\";"].concat();
    let aria_breadcrumbs = wprs_feeds::i18n::translate(ctx, "Breadcrumbs")?;
    let wrapper = wrapper_attributes(ctx, block, b"", &style, Some(aria_breadcrumbs.as_bytes()))?;
    let mut list = Vec::new();
    for entry in items {
        let label = if entry.allow_html {
            crate::classic::general::wp_kses_post(ctx, &entry.label)?
        } else {
            escape_html(ctx, &entry.label)?
        };
        match entry.url.filter(|u| Value::String(u.clone()).to_bool()) {
            Some(url) => {
                list.extend(b"<li><a href=\"");
                list.extend(content::esc_url(ctx, &url)?);
                list.extend(b"\">");
                list.extend(label);
                list.extend(b"</a></li>");
            }
            None => {
                list.extend(b"<li><span aria-current=\"page\">");
                list.extend(label);
                list.extend(b"</span></li>");
            }
        }
    }
    Ok([
        b"<nav ".as_slice(),
        &wrapper,
        b"><ol>",
        &list,
        b"</ol></nav>",
    ]
    .concat())
}

/// The dynamic blocks this module renders (their render_callback).
pub(crate) fn renderers<C: crate::ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    use crate::blocks::Renderer;
    vec![Renderer::new(b"core/breadcrumbs", |ctx, block, _| {
        render(ctx, block)
    })]
}
