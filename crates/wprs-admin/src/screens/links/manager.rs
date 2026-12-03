//! The link-manager.php list table and bulk actions.
use super::super::list_table::{self, Column, Sort};
use super::super::page::{self, Admin, esc_attr, esc_html, lossy, nonce};
use super::super::{misc, screens, terms};
use super::{Ctx, PhpArray, Request, Response, Result, Value, formatting, login, require_unhooked};
use std::collections::HashMap;
use std::fmt::Write as _;
use wprs_query::{QueryContext as _, Row};

const COLUMNS: &[Column] = &[
    Column {
        key: "cb",
        label: "",
        sort: None,
    },
    Column {
        key: "name",
        label: "Name",
        sort: Some(Sort {
            orderby: "name",
            abbr: "Name",
            text: "Table ordered by Name.",
            initial: "asc",
        }),
    },
    Column {
        key: "url",
        label: "URL",
        sort: Some(Sort {
            orderby: "url",
            abbr: "URL",
            text: "Table ordered by URL.",
            initial: "",
        }),
    },
    Column {
        key: "categories",
        label: "Categories",
        sort: None,
    },
    Column {
        key: "rel",
        label: "Relationship",
        sort: None,
    },
    Column {
        key: "visible",
        label: "Visible",
        sort: Some(Sort {
            orderby: "visible",
            abbr: "Visible",
            text: "Table ordered by Visibility.",
            initial: "",
        }),
    },
    Column {
        key: "rating",
        label: "Rating",
        sort: Some(Sort {
            orderby: "rating",
            abbr: "Rating",
            text: "Table ordered by Rating.",
            initial: "",
        }),
    },
];

pub(super) fn handle(ctx: &mut Ctx, pagenow: &'static str, query: &str) -> Result<Response> {
    if !page::option(ctx, "link_manager_enabled")?.to_bool() {
        return misc::link_screen(ctx, pagenow);
    }
    let mut admin = match screens::bootstrap(ctx, pagenow, "")? {
        Ok(admin) => admin,
        Err(response) => return misc::link_denied(ctx, response),
    };
    if !admin.can(ctx, "manage_links")? {
        return screens::die(
            ctx,
            &admin,
            "Sorry, you are not allowed to edit the links for this site.",
            None,
            500,
        );
    }
    let request = Request::parse_with_lists(ctx, query, &["linkcheck"])?;
    if let Some(response) = action_response(ctx, &admin, &request)? {
        return Ok(response);
    }
    let table = LinksTable::load(ctx, &request)?;
    admin.title = "Links".into();
    admin.parent_file = pagenow.into();
    admin.screen.options = Some(list_table::screen_options_columns(
        COLUMNS,
        &table.hidden,
        "name",
    ));
    for tab in [
        ("overview".into(), "Overview".into(), concat!(
            "<p>You can add links here to be displayed on your site, usually using <a href=\"widgets.php\">Widgets</a>. By default, links to several sites in the WordPress community are included as examples.</p>",
            "<p>Links may be separated into Link Categories; these are different than the categories used on your posts.</p>",
            "<p>You can customize the display of this screen using the Screen Options tab and/or the dropdown filters above the links table.</p>",
        ).into()),
        ("deleting-links".into(), "Deleting Links".into(),
            "<p>If you delete a link, it will be removed permanently, as Links do not have a Trash function yet.</p>".into()),
    ] {
        admin.screen.add_help(tab);
    }
    admin.screen.set_help_sidebar(concat!(
        "<p><strong>For more information:</strong></p>",
        "<p><a href=\"https://codex.wordpress.org/Links_Screen\">Documentation on Managing Links</a></p>",
        "<p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>",
    ).into());
    let menu = super::super::menu::output(ctx, &mut admin)?;
    let mut body = page::header(ctx, &mut admin, &menu)?;
    body.extend(render(ctx, &admin, &request, &table)?.into_bytes());
    body.extend(page::footer(ctx, &mut admin)?);
    Ok(Response {
        status: 200,
        headers: page::response_headers(ctx, &admin)?,
        body,
    })
}

fn action_response(ctx: &mut Ctx, admin: &Admin, request: &Request) -> Result<Option<Response>> {
    let action = request.request_value("action").unwrap_or(Value::Null);
    let filtering = request
        .request_value("filter_action")
        .is_some_and(|value| value.to_bool());
    let location = if !filtering
        && action.to_bool()
        && action != super::text(b"-1")
        && let Some(selected) = request.request_value("linkcheck")
    {
        if let Some(response) =
            terms::check_admin_referer(ctx, admin, request, "bulk-bookmarks", "_wpnonce")?
        {
            return Ok(Some(response));
        }
        let manager = login::admin_url(ctx, "link-manager.php", "admin")?;
        if action != super::text(b"delete") {
            require_unhooked(ctx, "handle_bulk_actions-link-manager")?;
            manager
        } else {
            let selected = match selected {
                Value::Array(selected) => selected,
                link => {
                    let mut selected = PhpArray::new();
                    selected.insert(wprs_php::Key::Int(0), link);
                    selected
                }
            };
            super::bulk_delete(ctx, &manager, &selected)?
        }
    } else if super::value(&request.get, "_wp_http_referer").to_bool() {
        let uri = ctx.request_uri.clone();
        terms::remove_args(ctx, &["_wp_http_referer", "_wpnonce"], &uri)?
    } else {
        return Ok(None);
    };
    let headers = page::response_headers(ctx, admin)?;
    login::redirect(ctx, headers, location, 302).map(Some)
}

struct LinksTable {
    links: Vec<Row>,
    categories: Vec<Row>,
    link_categories: HashMap<i64, Vec<Row>>,
    category: u64,
    hidden: Vec<String>,
    sort: (String, String),
}

impl LinksTable {
    fn load(ctx: &mut Ctx, request: &Request) -> Result<Self> {
        for hook in [
            "get_bookmarks",
            "manage_link-manager_columns",
            "manage_link-manager_sortable_columns",
            "list_table_primary_column",
            "bulk_actions-link-manager",
            "list_cats",
            "wp_dropdown_cats",
        ] {
            require_unhooked(ctx, hook)?;
        }
        let category = request
            .request_value("cat_id")
            .map_or(0, |v| v.to_int().unsigned_abs());
        let orderby = sanitized(ctx, request, "orderby")?;
        let order = sanitized(ctx, request, "order")?;
        let search = sanitized(ctx, request, "s")?;
        let prefix = ctx.table_prefix();
        let mut sql = format!("SELECT l.* FROM {prefix}links l WHERE 1=1");
        if category != 0 {
            write!(sql, " AND EXISTS (SELECT 1 FROM {prefix}term_relationships tr \
                JOIN {prefix}term_taxonomy tt USING (term_taxonomy_id) \
                WHERE tr.object_id = l.link_id AND tt.term_id = {category} AND tt.taxonomy = 'link_category')").unwrap();
        }
        if !search.is_empty() && search != b"0" {
            let mut pattern = vec![b'%'];
            for b in search {
                if matches!(b, b'%' | b'_' | b'\\') {
                    pattern.push(b'\\');
                }
                pattern.push(b);
            }
            pattern.push(b'%');
            let pattern = lossy(&wprs_db::esc_sql(&pattern));
            write!(
                sql,
                " AND (link_url LIKE '{pattern}' OR link_name LIKE '{pattern}' \
                OR link_description LIKE '{pattern}')"
            )
            .unwrap();
        }
        let direction = if order.eq_ignore_ascii_case(b"desc") {
            "DESC"
        } else {
            "ASC"
        };
        write!(sql, " ORDER BY {} {direction}", sort_columns(&orderby)).unwrap();
        let links = ctx.query_rows(&sql).map_err(|e| e.to_string())?;
        let categories = ctx.query_rows(&format!(
            "SELECT t.term_id, t.name FROM {prefix}terms t JOIN {prefix}term_taxonomy tt USING (term_id) \
             WHERE tt.taxonomy = 'link_category' AND tt.count > 0 ORDER BY t.name"
        )).map_err(|e| e.to_string())?;
        let mut link_categories: HashMap<i64, Vec<Row>> = HashMap::new();
        if !links.is_empty() {
            let ids = links
                .iter()
                .map(|row| id(row, "link_id").to_string())
                .collect::<Vec<_>>()
                .join(",");
            for row in ctx.query_rows(&format!(
                "SELECT tr.object_id, t.term_id, t.name FROM {prefix}term_relationships tr \
                 JOIN {prefix}term_taxonomy tt USING (term_taxonomy_id) JOIN {prefix}terms t USING (term_id) \
                 WHERE tt.taxonomy = 'link_category' AND tr.object_id IN ({ids}) ORDER BY t.name"
            )).map_err(|e| e.to_string())? {
                link_categories.entry(id(&row, "object_id")).or_default().push(row);
            }
        }
        Ok(Self {
            links,
            categories,
            link_categories,
            category,
            hidden: list_table::hidden_columns(ctx, "link-manager", "name")?,
            sort: list_table::current_sort(
                get_bytes(request, "orderby"),
                get_bytes(request, "order"),
            ),
        })
    }
}

fn get_bytes<'a>(request: &'a Request, key: &str) -> Option<&'a [u8]> {
    match request.get.get_bytes(key.as_bytes()) {
        Some(Value::String(bytes)) => Some(bytes),
        _ => None,
    }
}

fn sanitized(ctx: &mut Ctx, request: &Request, field: &str) -> Result<Vec<u8>> {
    let value = request.request_value_slashed(field).unwrap_or(Value::Null);
    formatting::sanitize_text_field(ctx, value)
        .map_err(|e| e.to_string())
        .map(|value| {
            if let Value::String(bytes) = value {
                bytes
            } else {
                Vec::new()
            }
        })
}

fn sort_columns(orderby: &[u8]) -> String {
    const KEYS: &[&str] = &[
        "id",
        "name",
        "url",
        "visible",
        "rating",
        "owner",
        "updated",
        "notes",
        "description",
    ];
    let orderby = lossy(orderby).to_ascii_lowercase();
    match orderby.as_str() {
        "length" => "CHAR_LENGTH(link_name)".into(),
        "rand" => "RAND()".into(),
        _ => {
            let columns = orderby
                .split(',')
                .filter_map(|column| {
                    let column = column.trim();
                    let key = column.strip_prefix("link_").unwrap_or(column);
                    KEYS.contains(&key).then(|| format!("link_{key}"))
                })
                .collect::<Vec<_>>();
            if columns.is_empty() {
                "link_name".into()
            } else {
                columns.join(",")
            }
        }
    }
}

pub(super) fn field<'a>(row: &'a Row, name: &str) -> &'a [u8] {
    row.iter()
        .find(|(key, _)| key == name)
        .and_then(|(_, value)| value.as_deref())
        .unwrap_or_default()
}

pub(super) fn id(row: &Row, name: &str) -> i64 {
    lossy(field(row, name)).parse().unwrap_or(0)
}

fn render(ctx: &mut Ctx, admin: &Admin, request: &Request, table: &LinksTable) -> Result<String> {
    let mut out = String::from(
        "<div class=\"wrap nosubsub\"><h1 class=\"wp-heading-inline\">\nLinks</h1>\n<a href=\"link-add.php\" class=\"page-title-action\">Add Link</a>\n",
    );
    let search = request
        .request_slashed("s")
        .map(|s| super::unslash(&s))
        .unwrap_or_default();
    if !search.is_empty() {
        let search = esc_html(ctx, &search)?;
        write!(
            out,
            "<span class=\"subtitle\">Search results for: <strong>{search}</strong></span>"
        )
        .unwrap();
    }
    out.push_str("<hr class=\"wp-header-end\">\n");
    if let Some(deleted) = request.request_value("deleted") {
        require_unhooked(ctx, "wp_admin_notice_args")?;
        require_unhooked(ctx, "wp_admin_notice")?;
        let count = deleted.to_int();
        let links = if count == 1 { "link" } else { "links" };
        write!(out, "<div id=\"message\" class=\"notice is-dismissible updated\"><p>{count} {links} deleted.</p></div>").unwrap();
        let uri = ctx.request_uri.clone();
        ctx.request_uri = terms::remove_args(ctx, &["deleted"], &uri)?;
    }
    out.push_str("<form id=\"posts-filter\" method=\"get\">\n");
    if (!search.is_empty() && search != b"0") || !table.links.is_empty() {
        for field in ["orderby", "order", "post_mime_type", "detached"] {
            if let Some(value) = request
                .request_slashed(field)
                .filter(|v| !v.is_empty() && v != b"0")
            {
                let value = esc_attr(ctx, &value)?;
                write!(
                    out,
                    "<input type=\"hidden\" name=\"{field}\" value=\"{value}\" />"
                )
                .unwrap();
            }
        }
        let search = esc_attr(ctx, &search)?;
        writeln!(out, "<p class=\"search-box\"><label class=\"screen-reader-text\" for=\"link-search-input\">Search Links:</label><input type=\"search\" id=\"link-search-input\" name=\"s\" value=\"{search}\" /><input type=\"submit\" id=\"search-submit\" class=\"button button-compact\" value=\"Search Links\" /></p>").unwrap();
    }
    let uri = ctx.request_uri.clone();
    let referer = terms::remove_args(ctx, &["_wp_http_referer"], &uri)?;
    let referer = page::esc_url(ctx, &referer)?;
    let bulk_nonce = nonce(ctx, "bulk-bookmarks")?;
    write!(out, "<input type=\"hidden\" id=\"_wpnonce\" name=\"_wpnonce\" value=\"{bulk_nonce}\" /><input type=\"hidden\" name=\"_wp_http_referer\" value=\"{referer}\" />").unwrap();
    tablenav(ctx, &mut out, table, "top")?;
    let settings = page::parse_user_settings(&admin.user_settings);
    let mode = esc_attr(
        ctx,
        settings
            .get("posts_list_mode")
            .map_or(b"list".as_slice(), |m| m.as_bytes()),
    )?;
    write!(out, "<h2 class=\"screen-reader-text\">Links list</h2><table class=\"wp-list-table widefat fixed striped table-view-{mode} bookmarks\">{}<thead><tr>{}</tr></thead><tbody id=\"the-list\">",
        list_table::table_description(COLUMNS, &table.sort),
        list_table::column_headers(ctx, COLUMNS, &table.hidden, "name", &table.sort, 1)?).unwrap();
    if table.links.is_empty() {
        write!(out, "<tr class=\"no-items\"><td class=\"colspanchange\" colspan=\"{}\">No links found.</td></tr>", list_table::column_count(COLUMNS, &table.hidden)).unwrap();
    }
    for row in &table.links {
        render_row(ctx, &mut out, table, row)?;
    }
    write!(
        out,
        "</tbody><tfoot><tr>{}</tr></tfoot></table>",
        list_table::column_headers(ctx, COLUMNS, &table.hidden, "name", &table.sort, 2)?
    )
    .unwrap();
    if !table.links.is_empty() {
        tablenav(ctx, &mut out, table, "bottom")?;
    }
    out.push_str("<div id=\"ajax-response\"></div></form></div>");
    Ok(out)
}

fn tablenav(ctx: &mut Ctx, out: &mut String, table: &LinksTable, which: &str) -> Result<()> {
    let hidden = if table.links.is_empty() {
        " hidden"
    } else {
        ""
    };
    write!(out, "<div class=\"tablenav {which}\"><div class=\"alignleft actions bulkactions{hidden}\">{}</div>",
        list_table::bulk_actions(ctx, &[("delete", "Delete")], which)?).unwrap();
    if which == "top" {
        out.push_str("<div class=\"alignleft actions\"><label class=\"screen-reader-text\" for=\"cat_id\"></label><select name=\"cat_id\" id=\"cat_id\" class=\"postform\">");
        if !table.categories.is_empty() {
            let selected = if table.category == 0 {
                " selected=\"selected\""
            } else {
                ""
            };
            write!(
                out,
                "<option value=\"0\"{selected}>All Link Categories</option>"
            )
            .unwrap();
            for row in &table.categories {
                let category = id(row, "term_id");
                let selected = if category as u64 == table.category {
                    " selected=\"selected\""
                } else {
                    ""
                };
                let name = terms::display_name(ctx, field(row, "name"))?;
                let name = wprs_formatting::texturize::wptexturize(ctx, &name)
                    .map_err(|e| format!("list_cats: {e:?}"))?;
                let name = lossy(&name);
                write!(
                    out,
                    "<option class=\"level-0\" value=\"{category}\"{selected}>{name}</option>"
                )
                .unwrap();
            }
        }
        out.push_str("</select><input type=\"submit\" name=\"filter_action\" id=\"post-query-submit\" class=\"button button-compact\" value=\"Filter\" /></div>");
    }
    out.push_str("<div class=\"tablenav-pages no-pages\"><span class=\"displaying-num\">0 items</span></div><br class=\"clear\" /></div>");
    Ok(())
}

fn render_row(ctx: &mut Ctx, out: &mut String, table: &LinksTable, row: &Row) -> Result<()> {
    for hook in [
        "link_name",
        "link_url",
        "link_rel",
        "link_visible",
        "link_rating",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let link = id(row, "link_id");
    let name = display_text(ctx, "link_name", field(row, "link_name"))?;
    let name = esc_attr(ctx, &name)?;
    let edit = login::admin_url(
        ctx,
        &format!("link.php?action=edit&amp;link_id={link}"),
        "admin",
    )?;
    let edit = login::filter(ctx, "get_edit_bookmark_link", &edit, &[Value::Int(link)])?;
    let edit = esc_attr(ctx, &edit)?;
    let delete_nonce = nonce(ctx, &format!("delete-bookmark_{link}"))?;
    let question = confirm_delete(ctx, &name)?;
    let actions = list_table::row_actions(
        &[
            ("edit", format!("<a href=\"{edit}\">Edit</a>")),
            (
                "delete",
                format!(
                    "<a class=\"submitdelete\" href=\"link.php?action=delete&amp;link_id={link}&amp;_wpnonce={delete_nonce}\" onclick=\"return confirm( '{question}' );\">Delete</a>"
                ),
            ),
        ],
        false,
    );
    let decoded = wprs_formatting::html401::html_entity_decode_compat(name.as_bytes());
    let label =
        formatting::strip_all_tags::<std::convert::Infallible>(&Value::String(decoded), false)
            .map_err(|e| e.to_string())?;
    let aria = if label.is_empty() {
        String::new()
    } else {
        format!(" aria-label=\"{}\"", esc_attr(ctx, &label)?)
    };
    let edit_label = esc_attr(ctx, format!("Edit &#8220;{name}&#8221;").as_bytes())?;
    write!(out, "<tr id=\"link-{link}\"><td class=\"check-column\"><input type=\"checkbox\" name=\"linkcheck[]\" id=\"cb-select-{link}\" value=\"{link}\" /><label for=\"cb-select-{link}\"><span class=\"screen-reader-text\">\nSelect {name}\n</span></label></td><th class=\"name column-name has-row-actions column-primary\" data-colname=\"Name\" scope=\"row\"{aria}><strong><a class=\"row-title\" href=\"{edit}\" aria-label=\"{edit_label}\">{name}</a></strong>{actions}</th>").unwrap();
    for column in &COLUMNS[2..] {
        let key = column.key;
        let hidden = if table.hidden.iter().any(|h| h == key) {
            " hidden"
        } else {
            ""
        };
        write!(
            out,
            "<td class=\"{key} column-{key}{hidden}\" data-colname=\"{}\">",
            column.label
        )
        .unwrap();
        match key {
            "url" => {
                let url = field(row, "link_url");
                let stripped = lossy(url)
                    .replace("https://", "")
                    .replace("http://", "")
                    .replace("www.", "");
                let short = stripped.trim_end_matches(['/', '\\']).as_bytes();
                let short = if short.len() > 35 {
                    format!("{}&hellip;", esc_html(ctx, &short[..32])?)
                } else {
                    esc_html(ctx, short)?
                };
                write!(out, "<a href=\"{}\">{short}</a>", page::esc_url(ctx, url)?).unwrap();
            }
            "categories" => {
                if let Some(categories) = table.link_categories.get(&link) {
                    for (index, row) in categories.iter().enumerate() {
                        if index != 0 {
                            out.push_str(", ");
                        }
                        let category = id(row, "term_id");
                        let name = lossy(&terms::display_name(ctx, field(row, "name"))?);
                        if category as u64 == table.category {
                            out.push_str(&name);
                        } else {
                            write!(
                                out,
                                "<a href=\"link-manager.php?cat_id={category}\">{name}</a>"
                            )
                            .unwrap();
                        }
                    }
                }
            }
            "rel" => {
                let rel = display_text(ctx, "link_rel", field(row, "link_rel"))?;
                if rel.is_empty() || rel == b"0" {
                    out.push_str("<br />");
                } else {
                    out.push_str(&lossy(&rel));
                }
            }
            "visible" => out.push_str(if field(row, "link_visible") == b"Y" {
                "Yes"
            } else {
                "No"
            }),
            "rating" => write!(out, "{}", id(row, "link_rating")).unwrap(),
            _ => column_default(ctx, link, key),
        }
        out.push_str("</td>");
    }
    out.push_str("</tr>");
    Ok(())
}

/// Port of `WP_Links_List_Table::column_default( $item, $column_name )`
/// (`wp-admin/includes/class-wp-links-list-table.php`).
pub(crate) fn column_default(ctx: &mut Ctx, link_id: i64, column_name: &str) {
    wprs_hooks::do_action_ref_array(
        ctx,
        "manage_link_custom_column",
        &[
            Value::String(column_name.as_bytes().to_vec()),
            Value::Int(link_id),
        ],
    );
}

/// Display filters installed by default-filters.php for these bookmark fields.
fn display_text(ctx: &mut Ctx, hook: &str, raw: &[u8]) -> Result<Vec<u8>> {
    let value =
        formatting::sanitize_text_field(ctx, super::text(raw)).map_err(|e| e.to_string())?;
    let Value::String(value) = value else {
        return super::unsupported("bookmark text fields outside strings");
    };
    let mut value = wprs_formatting::kses::kses_context(ctx, &value, &super::text(hook.as_bytes()))
        .map_err(|e| e.to_string())?;
    if hook == "link_name" {
        value = wprs_formatting::texturize::wptexturize(ctx, &value)
            .map_err(|e| format!("link_name: {e:?}"))?;
        value = wprs_formatting::chars::convert_chars(&value).map_err(|e| e.to_string())?;
        value = esc_html(ctx, &value)?.into_bytes();
    }
    wprs_formatting::escaping::specialchars(ctx, &value, &Value::Int(0), &Value::Bool(false), false)
        .map_err(|e| e.to_string())
}

/// esc_js() for the confirmation inside the delete action's onclick attribute.
pub(super) fn confirm_delete(ctx: &mut Ctx, name: &str) -> Result<String> {
    require_unhooked(ctx, "js_escape")?;
    let question =
        format!("You are about to delete this link '{name}'\n  'Cancel' to stop, 'OK' to delete.");
    let question = wprs_formatting::escaping::specialchars(
        ctx,
        question.as_bytes(),
        &Value::Int(2),
        &Value::Bool(false),
        false,
    )
    .map_err(|e| e.to_string())?;
    let (question, _) = wprs_php::pcre::preg_replace(
        br"/&#(x)?0*(?(1)27|39);?/i",
        b"'",
        &super::unslash(&question),
        None,
    )
    .map_err(|e| e.to_string())?;
    let question = question
        .into_iter()
        .filter(|&b| b != b'\r')
        .collect::<Vec<_>>();
    Ok(lossy(&super::addslashes(&question)).replace('\n', "\\n"))
}
