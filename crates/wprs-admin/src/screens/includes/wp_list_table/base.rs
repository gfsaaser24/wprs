//! The shared parts of wp-admin/includes/class-wp-list-table.php
//! (WP_List_Table) that a list screen prints the same way whatever its rows:
//! pagination, column headers, the table description, views, row actions
//! and the bulk-actions control.
use super::page::{self, esc_attr, esc_url, lossy};
use super::{Result, require_unhooked};
use crate::Ctx;
use wprs_php::Value;

/// number_format_i18n() for the default locale.
pub(crate) fn number(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// A sortable column: get_sortable_columns()'s (orderby, desc_first,
/// abbr, orderby text, initial order).
#[derive(Clone, Copy)]
pub(crate) struct Sort {
    pub orderby: &'static str,
    pub abbr: &'static str,
    pub text: &'static str,
    pub initial: &'static str,
}

/// get_columns() entry: key, header HTML, sorting.
#[derive(Clone, Copy)]
pub(crate) struct Column {
    pub key: &'static str,
    pub label: &'static str,
    pub sort: Option<Sort>,
}

/// The `$current_orderby` and `$current_order` print_column_headers() and
/// print_table_description() read from $_GET.
pub(crate) fn current_sort(orderby: Option<&[u8]>, order: Option<&[u8]>) -> (String, String) {
    let orderby = orderby.map_or(String::new(), lossy);
    let order = if order == Some(b"desc") {
        "desc"
    } else {
        "asc"
    };
    (orderby, order.to_string())
}

/// print_table_description().
pub(crate) fn table_description(columns: &[Column], sort: &(String, String)) -> String {
    let (mut current_orderby, mut current_order) = sort.clone();
    for column in columns {
        let Some(s) = column.sort else {
            continue;
        };
        if current_orderby.is_empty() && !s.initial.is_empty() {
            current_orderby = s.orderby.into();
            current_order = s.initial.into();
        }
        if current_orderby == s.orderby {
            let order = if current_order == "asc" {
                "Ascending."
            } else {
                "Descending."
            };
            return format!(
                "<caption class=\"screen-reader-text\">{} {order}</caption>",
                s.text
            );
        }
    }
    String::new()
}

/// print_column_headers( $with_id ): `cb_id` is 1 for the header row and 2
/// for the footer row.
pub(crate) fn column_headers(
    ctx: &mut Ctx,
    columns: &[Column],
    hidden: &[String],
    primary: &str,
    sort: &(String, String),
    cb_id: u32,
) -> Result<String> {
    let with_id = cb_id == 1;
    let host = lossy(&ctx.request_host.clone());
    let uri = lossy(&ctx.request_uri.clone());
    let current_url = format!("http://{host}{uri}");
    let current_url = wprs_formatting::query_arg::add_query_arg(
        ctx,
        &[(b"paged".to_vec(), Value::Bool(false))],
        current_url.as_bytes(),
    )
    .map_err(|e| e.to_string())?;
    let (mut current_orderby, mut current_order) = sort.clone();
    let mut out = String::new();
    for column in columns {
        let key = column.key;
        let mut class = vec!["manage-column".to_string(), format!("column-{key}")];
        let (mut aria, mut abbr_attr, mut order_text) =
            (String::new(), String::new(), String::new());
        let mut display = column.label.to_string();
        if hidden.iter().any(|h| h == key) {
            class.push("hidden".into());
        }
        if key == "cb" {
            class.push("check-column".into());
            display = format!(
                "<input id=\"cb-select-all-{cb_id}\" type=\"checkbox\" />\n\t\t\t<label for=\"cb-select-all-{cb_id}\"><span class=\"screen-reader-text\">Select All</span></label>"
            );
        } else if matches!(key, "posts" | "comments" | "links") {
            class.push("num".into());
        }
        if key == primary {
            class.push("column-primary".into());
        }
        if let Some(s) = column.sort {
            if current_orderby.is_empty() && !s.initial.is_empty() {
                current_orderby = s.orderby.into();
                current_order = s.initial.into();
            }
            let order;
            if current_orderby == s.orderby {
                if current_order == "asc" {
                    order = "desc";
                    aria = " aria-sort=\"ascending\"".into();
                } else {
                    order = "asc";
                    aria = " aria-sort=\"descending\"".into();
                }
                class.push("sorted".into());
                class.push(current_order.clone());
            } else {
                order = "asc";
                class.push("sortable".into());
                class.push("desc".into());
                order_text = " <span class=\"screen-reader-text\">Sort ascending.</span>".into();
            }
            // $abbr ? ' abbr="..."' : ''.
            if !s.abbr.is_empty() {
                abbr_attr = format!(" abbr=\"{}\"", s.abbr);
            }
            let url = wprs_formatting::query_arg::add_query_arg(
                ctx,
                &[
                    (b"orderby".to_vec(), Value::String(s.orderby.into())),
                    (b"order".to_vec(), Value::String(order.into())),
                ],
                &current_url,
            )
            .map_err(|e| e.to_string())?;
            let url = esc_url(ctx, &url)?;
            display = format!(
                "<a href=\"{url}\"><span>{display}</span><span class=\"sorting-indicators\"><span class=\"sorting-indicator asc\" aria-hidden=\"true\"></span><span class=\"sorting-indicator desc\" aria-hidden=\"true\"></span></span>{order_text}</a>"
            );
        }
        let tag = if key == "cb" { "td" } else { "th" };
        let scope = if tag == "th" { "scope=\"col\"" } else { "" };
        let id = if with_id {
            format!("id='{key}'")
        } else {
            String::new()
        };
        out.push_str(&format!(
            "<{tag} {scope} {id} class='{}' {aria} {abbr_attr}>{display}</{tag}>",
            class.join(" ")
        ));
    }
    Ok(out)
}

/// get_column_count(): the columns less the hidden ones.
pub(crate) fn column_count(columns: &[Column], hidden: &[String]) -> usize {
    columns
        .iter()
        .filter(|c| !hidden.iter().any(|h| h == c.key))
        .count()
}

/// WP_List_Table::pagination( $which ). `heading` is the screen's
/// 'heading_pagination' screen reader text.
pub(crate) fn pagination(
    ctx: &mut Ctx,
    total: i64,
    pages: i64,
    current: i64,
    which: &str,
    heading: &str,
) -> Result<String> {
    if total == 0 {
        return Ok("<div class=\"tablenav-pages no-pages\"><span class=\"displaying-num\">0 items</span></div>".into());
    }
    let mut out = String::new();
    if which == "top" && pages > 1 {
        out.push_str(&format!("<h2 class='screen-reader-text'>{heading}</h2>"));
    }
    let items = if total == 1 {
        "1 item".to_string()
    } else {
        format!("{} items", number(total))
    };
    require_unhooked(ctx, "removable_query_args")?;
    let host = lossy(&ctx.request_host.clone());
    let uri = lossy(&ctx.request_uri.clone());
    let current_url = format!("http://{host}{uri}");
    let removable: Vec<(Vec<u8>, Value)> = page::REMOVABLE_QUERY_ARGS
        .iter()
        .map(|a| (a.as_bytes().to_vec(), Value::Bool(false)))
        .collect();
    let current_url = if uri.contains('?') {
        wprs_formatting::query_arg::add_query_arg(ctx, &removable, current_url.as_bytes())
            .map_err(|e| e.to_string())?
    } else {
        current_url.into_bytes()
    };
    let link = |ctx: &mut Ctx, page: Option<i64>| -> Result<String> {
        let value = page.map_or(Value::Bool(false), Value::Int);
        let url = wprs_formatting::query_arg::add_query_arg(
            ctx,
            &[(b"paged".to_vec(), value)],
            &current_url,
        )
        .map_err(|e| e.to_string())?;
        esc_url(ctx, &url)
    };
    let mut links = Vec::new();
    if current == 1 {
        links.push("<span class=\"tablenav-pages-navspan button disabled\" aria-hidden=\"true\">&laquo;</span>".to_string());
        links.push("<span class=\"tablenav-pages-navspan button disabled\" aria-hidden=\"true\">&lsaquo;</span>".to_string());
    } else {
        links.push(format!("<a class='first-page button' href='{}'><span class='screen-reader-text'>First page</span><span aria-hidden='true'>&laquo;</span></a>", link(ctx, None)?));
        links.push(format!("<a class='prev-page button' href='{}'><span class='screen-reader-text'>Previous page</span><span aria-hidden='true'>&lsaquo;</span></a>", link(ctx, Some((current - 1).max(1)))?));
    }
    let total_pages = format!("<span class='total-pages'>{}</span>", number(pages));
    if which == "bottom" {
        links.push(format!("<span class=\"screen-reader-text\">Current Page</span><span id=\"table-paging\" class=\"paging-input\"><span class=\"tablenav-paging-text\">{current} of {total_pages}</span></span>"));
    } else {
        links.push(format!("<span class=\"paging-input\"><label for=\"current-page-selector\" class=\"screen-reader-text\">Current Page</label><input class='current-page' id='current-page-selector' type='text'\n\t\t\t\t\tname='paged' value='{current}' size='{}' aria-describedby='table-paging' /><span class='tablenav-paging-text'> of {total_pages}</span></span>", pages.to_string().len()));
    }
    if current == pages {
        links.push("<span class=\"tablenav-pages-navspan button disabled\" aria-hidden=\"true\">&rsaquo;</span>".to_string());
        links.push("<span class=\"tablenav-pages-navspan button disabled\" aria-hidden=\"true\">&raquo;</span>".to_string());
    } else {
        links.push(format!("<a class='next-page button' href='{}'><span class='screen-reader-text'>Next page</span><span aria-hidden='true'>&rsaquo;</span></a>", link(ctx, Some((current + 1).min(pages)))?));
        links.push(format!("<a class='last-page button' href='{}'><span class='screen-reader-text'>Last page</span><span aria-hidden='true'>&raquo;</span></a>", link(ctx, Some(pages))?));
    }
    let class = if pages < 2 { " one-page" } else { "" };
    out.push_str(&format!(
        "<div class='tablenav-pages{class}'><span class=\"displaying-num\">{items}</span>\n<span class='pagination-links'>{}</span></div>",
        links.join("\n")
    ));
    Ok(out)
}

/// views(): the view links (class, url, label HTML, current) under the
/// screen's 'heading_views' text.
pub(crate) fn views(
    ctx: &mut Ctx,
    heading: &str,
    links: &[(String, Vec<u8>, String, bool)],
) -> Result<String> {
    if links.is_empty() {
        return Ok(String::new());
    }
    let mut items = Vec::new();
    for (class, url, label, current) in links {
        // get_views_links(): esc_url() of each url.
        let url = esc_url(ctx, url)?;
        let current = if *current {
            " class=\"current\" aria-current=\"page\""
        } else {
            ""
        };
        items.push(format!(
            "\t<li class='{class}'><a href=\"{url}\"{current}>{label}</a>"
        ));
    }
    Ok(format!(
        "<h2 class='screen-reader-text'>{heading}</h2><ul class='subsubsub'>\n{}</li>\n</ul>",
        items.join(" |</li>\n")
    ))
}

/// row_actions( $actions ) in list mode.
pub(crate) fn row_actions(actions: &[(&str, String)], always_visible: bool) -> String {
    if actions.is_empty() {
        return String::new();
    }
    let mut out = format!(
        "<div class=\"{}\">",
        if always_visible {
            "row-actions visible"
        } else {
            "row-actions"
        }
    );
    for (i, (action, link)) in actions.iter().enumerate() {
        let separator = if i + 1 < actions.len() { " | " } else { "" };
        out.push_str(&format!("<span class='{action}'>{link}{separator}</span>"));
    }
    out.push_str("</div><button type=\"button\" class=\"toggle-row\"><span class=\"screen-reader-text\">Show more details</span></button>");
    out
}

/// bulk_actions( $which ) for flat (key, label) actions.
pub(crate) fn bulk_actions(ctx: &mut Ctx, actions: &[(&str, &str)], which: &str) -> Result<String> {
    if actions.is_empty() {
        return Ok(String::new());
    }
    let two = if which == "top" { "" } else { "2" };
    let which = esc_attr(ctx, which.as_bytes())?;
    let mut out = format!(
        "<label for=\"bulk-action-selector-{which}\" class=\"screen-reader-text\">Select bulk action</label><select name=\"action{two}\" id=\"bulk-action-selector-{which}\">\n<option value=\"-1\">Bulk actions</option>\n"
    );
    for (key, label) in actions {
        let class = if *key == "edit" {
            " class=\"hide-if-no-js\""
        } else {
            ""
        };
        out.push_str(&format!(
            "\t<option value=\"{}\"{class}>{label}</option>\n",
            esc_attr(ctx, key.as_bytes())?
        ));
    }
    out.push_str(&format!("</select>\n<input type=\"submit\" name=\"bulk_action\" id=\"doaction{two}\" class=\"button action button-compact\" value=\"Apply\"  />\n"));
    Ok(out)
}

/// get_hidden_columns( $screen ): the stored `manage{$screen_id}columnshidden`
/// list, else none (the screens without default hidden columns).
pub(crate) fn hidden_columns(ctx: &mut Ctx, screen_id: &str, primary: &str) -> Result<Vec<String>> {
    for hook in ["default_hidden_columns", "hidden_columns"] {
        require_unhooked(ctx, hook)?;
    }
    let stored = page::user_option(
        ctx,
        ctx.current_user,
        &format!("manage{screen_id}columnshidden"),
    )?;
    let Value::Array(items) = stored else {
        return Ok(Vec::new());
    };
    let mut hidden = Vec::new();
    for (_, item) in items.iter() {
        match item {
            Value::String(name) => hidden.push(lossy(name)),
            _ => return super::unsupported("hidden columns outside strings"),
        }
    }
    if hidden.iter().any(|h| h == primary || h == "cb") {
        return super::unsupported("hiding the primary or checkbox column");
    }
    Ok(hidden)
}

/// get_items_per_page( $option ): the stored user option, else 20.
pub(crate) fn items_per_page(ctx: &mut Ctx, option: &str) -> Result<i64> {
    require_unhooked(ctx, option)?;
    let stored = page::user_option(ctx, ctx.current_user, option)?;
    Ok(match stored {
        Value::Bool(false) | Value::Null => 20,
        Value::String(s) if s.is_empty() => 20,
        other => {
            let n = other.to_int();
            if n < 1 { 20 } else { n }
        }
    })
}

/// The Screen Options of a list table screen that sets no per_page option:
/// the Columns fieldset alone.
pub(crate) fn screen_options_columns(
    columns: &[Column],
    hidden: &[String],
    primary: &str,
) -> String {
    let full = screen_options(columns, hidden, primary, "", 0);
    let end = full
        .find("\t\t\t\t<fieldset class=\"screen-options\">")
        .unwrap_or(full.len());
    full[..end].to_string()
}

/// The screen options form: the hidable columns (render_list_table_columns_
/// preferences() skips its `$special` keys and empty labels) and the
/// per_page option.
pub(crate) fn screen_options(
    columns: &[Column],
    hidden: &[String],
    primary: &str,
    option: &str,
    per_page: i64,
) -> String {
    let mut labels = String::new();
    for column in columns {
        let special = [
            "_title", "cb", "comment", "media", "name", "title", "username", "blogname",
        ];
        if special.contains(&column.key) || column.key == primary || column.label.is_empty() {
            continue;
        }
        let key = column.key;
        let checked = if hidden.iter().any(|h| h == key) {
            ""
        } else {
            " checked='checked'"
        };
        labels.push_str(&format!("<label><input class=\"hide-column-tog\" name=\"{key}-hide\" type=\"checkbox\" id=\"{key}-hide\" value=\"{key}\"{checked} />{}</label>\n", column.label));
    }
    format!(
        "\t\t<fieldset class=\"metabox-prefs\">\n\t\t<legend>Columns</legend>\n\t\t{labels}\t\t</fieldset>\n\t\t\t\t<fieldset class=\"screen-options\">\n\t\t<legend>Pagination</legend>\n\t\t\t\t\t\t\t<label for=\"{option}\">Number of items per page:</label>\n\t\t\t\t<input type=\"number\" step=\"1\" min=\"1\" max=\"999\" class=\"screen-per-page small-text\" name=\"wp_screen_options[value]\"\n\t\t\t\t\tid=\"{option}\"\n\t\t\t\t\tvalue=\"{per_page}\" />\n\t\t\t\t\t\t\t<input type=\"hidden\" name=\"wp_screen_options[option]\" value=\"{option}\" />\n\t\t</fieldset>\n\t\t<p class=\"submit\"><input type=\"submit\" name=\"screen-options-apply\" id=\"screen-options-apply\" class=\"button button-primary\" value=\"Apply\"  /></p>"
    )
}
