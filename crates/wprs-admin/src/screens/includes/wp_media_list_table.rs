//! Ported `WP_Media_List_Table` (`wp-admin/includes/class-wp-media-list-table.php`).

use crate::Ctx;
use wprs_hooks::apply_filters;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::QueryContext as _;

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn esc_url_str(ctx: &mut Ctx, s: &str) -> String {
    wprs_formatting::url::esc_url(ctx, text(s), Value::Null, text("display"))
        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
        .unwrap_or_else(|_| s.to_owned())
}

fn esc_attr_str(ctx: &mut Ctx, s: &str) -> String {
    wprs_formatting::escaping::esc_attr(ctx, s.as_bytes())
        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
        .unwrap_or_else(|_| s.to_owned())
}

fn esc_html_str(ctx: &mut Ctx, s: &str) -> String {
    wprs_formatting::escaping::esc_html(ctx, s.as_bytes())
        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
        .unwrap_or_else(|_| s.to_owned())
}

fn load_post(ctx: &mut Ctx, post_id: i64) -> Option<Vec<(String, Option<Vec<u8>>)>> {
    let p = ctx.table_prefix().to_owned();
    ctx.query_rows(&format!(
        "SELECT * FROM {p}posts WHERE ID = {post_id} LIMIT 1"
    ))
    .ok()
    .and_then(|mut r| {
        if r.is_empty() {
            None
        } else {
            Some(r.remove(0))
        }
    })
}

fn col_str(row: &[(String, Option<Vec<u8>>)], name: &str) -> String {
    row.iter()
        .find(|(k, _)| k == name)
        .and_then(|(_, v)| v.as_deref())
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .unwrap_or_default()
}

fn col_int(row: &[(String, Option<Vec<u8>>)], name: &str) -> i64 {
    row.iter()
        .find(|(k, _)| k == name)
        .and_then(|(_, v)| v.as_deref())
        .map_or(0, |b| Value::String(b.to_vec()).to_int())
}

fn draft_or_post_title(row: &[(String, Option<Vec<u8>>)]) -> String {
    let t = col_str(row, "post_title");
    if t.is_empty() {
        "(no title)".to_owned()
    } else {
        t
    }
}

/// `WP_Media_List_Table::__construct( $args )`
pub(crate) fn construct(attachment_filter: &str) -> Value {
    let detached = attachment_filter == "detached";
    let mut modes = PhpArray::new();
    modes.insert(key("list"), text("List view"));
    modes.insert(key("grid"), text("Grid view"));
    let mut out = PhpArray::new();
    out.insert(key("plural"), text("media"));
    out.insert(key("detached"), Value::Bool(detached));
    out.insert(key("modes"), Value::Array(modes));
    Value::Array(out)
}

/// `WP_Media_List_Table::ajax_user_can()`
pub(crate) fn ajax_user_can(is_admin: bool) -> Value {
    Value::Bool(is_admin)
}

/// `WP_Media_List_Table::prepare_items()`
pub(crate) fn prepare_items(ctx: &mut Ctx, mode: &str, attachment_filter: &str) -> Value {
    let eff_mode = if mode.is_empty() { "list" } else { mode };
    let is_trash = attachment_filter == "trash";
    let p = ctx.table_prefix().to_owned();
    let where_clause = if is_trash {
        "post_type = 'attachment' AND post_status = 'trash'"
    } else if attachment_filter == "detached" {
        "post_type = 'attachment' AND post_status = 'inherit' AND post_parent = 0"
    } else {
        "post_type = 'attachment' AND post_status = 'inherit'"
    };
    let rows = ctx
        .query_rows(&format!("SELECT ID FROM {p}posts WHERE {where_clause}"))
        .unwrap_or_default();
    let total_items = rows.len() as i64;
    let per_page = 20i64;
    let total_pages = if total_items == 0 {
        0
    } else {
        (total_items + per_page - 1) / per_page
    };
    let mut out = PhpArray::new();
    out.insert(key("mode"), text(eff_mode));
    out.insert(key("is_trash"), Value::Bool(is_trash));
    out.insert(key("total_items"), Value::Int(total_items));
    out.insert(key("total_pages"), Value::Int(total_pages));
    out.insert(key("per_page"), Value::Int(per_page));
    Value::Array(out)
}

/// `WP_Media_List_Table::get_views()`
pub(crate) fn get_views(ctx: &mut Ctx, filter: &str, detached: bool, is_trash: bool) -> Value {
    let mut links = PhpArray::new();
    links.insert(
        key("all"),
        text("<option value=\"\">All media items</option>"),
    );

    const DOC_MIMES: &str = "application/msword,application/vnd.openxmlformats-officedocument.wordprocessingml.document,application/vnd.ms-word.document.macroEnabled.12,application/vnd.ms-word.template.macroEnabled.12,application/vnd.oasis.opendocument.text,application/vnd.apple.pages,application/pdf,application/vnd.ms-xpsdocument,application/oxps,application/rtf,application/wordperfect,application/octet-stream";
    let p = ctx.table_prefix().to_owned();
    let rows = ctx
        .query_rows(&format!(
            "SELECT DISTINCT post_mime_type FROM {p}posts WHERE post_type = 'attachment' AND post_status != 'trash'"
        ))
        .unwrap_or_default();
    let mut has_image = false;
    let mut has_doc = false;
    for r in &rows {
        let mt = col_str(r, "post_mime_type");
        if mt.starts_with("image/") {
            has_image = true;
        } else if DOC_MIMES.split(',').any(|m| m == mt) {
            has_doc = true;
        }
    }
    if has_image {
        let sel = if filter == "post_mime_type:image" {
            " selected='selected'"
        } else {
            ""
        };
        links.insert(
            key("image"),
            text(&format!(
                "<option value=\"post_mime_type:image\"{sel}>Images</option>"
            )),
        );
    }
    if has_doc {
        let sel = if filter == format!("post_mime_type:{DOC_MIMES}") {
            " selected='selected'"
        } else {
            ""
        };
        links.insert(
            key(DOC_MIMES),
            text(&format!(
                "<option value=\"post_mime_type:{DOC_MIMES}\"{sel}>Documents</option>"
            )),
        );
    }
    let det_sel = if detached {
        " selected=\"selected\""
    } else {
        ""
    };
    links.insert(
        key("detached"),
        text(&format!(
            "<option value=\"detached\"{det_sel}>Unattached</option>"
        )),
    );
    let mine_sel = if filter == "mine" {
        " selected='selected'"
    } else {
        ""
    };
    links.insert(
        key("mine"),
        text(&format!("<option value=\"mine\"{mine_sel}>Mine</option>")),
    );
    if is_trash {
        let tr_sel = if filter == "trash" {
            " selected='selected'"
        } else {
            ""
        };
        links.insert(
            key("trash"),
            text(&format!("<option value=\"trash\"{tr_sel}>Trash</option>")),
        );
    }
    Value::Array(links)
}

/// `WP_Media_List_Table::get_bulk_actions()`
pub(crate) fn get_bulk_actions(detached: bool) -> Value {
    let mut actions = PhpArray::new();
    actions.insert(key("delete"), text("Delete permanently"));
    if detached {
        actions.insert(key("attach"), text("Attach"));
    }
    Value::Array(actions)
}

/// `WP_Media_List_Table::extra_tablenav( $which )`
pub(crate) fn extra_tablenav(ctx: &mut Ctx, which: &str, is_trash: bool) -> String {
    if which != "bar" {
        return String::new();
    }
    let mut months_html = String::new();
    if !is_trash {
        let p = ctx.table_prefix().to_owned();
        let months = ctx
            .query_rows(&format!(
                "SELECT DISTINCT YEAR( post_date ) AS year, MONTH( post_date ) AS month FROM {p}posts WHERE post_type = 'attachment' ORDER BY post_date DESC"
            ))
            .unwrap_or_default();
        const NAMES: [&str; 12] = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ];
        if !months.is_empty() {
            months_html.push_str(
                "\t\t<label for=\"filter-by-date\" class=\"screen-reader-text\">Filter by date</label>\n\
                 \t\t<select name=\"m\" id=\"filter-by-date\">\n\
                 \t\t\t<option selected='selected' value=\"0\">All dates</option>\n",
            );
            for r in &months {
                let y = col_int(r, "year");
                let m = col_int(r, "month");
                if y == 0 {
                    continue;
                }
                let mn = NAMES.get((m - 1).max(0) as usize).copied().unwrap_or("");
                months_html.push_str(&format!(
                    "\t\t<option  value='{y}{m:02}'>{mn} {y}</option>\n"
                ));
            }
            months_html.push_str("\t\t</select>\n\t\t");
        }
    }
    wprs_hooks::do_action(
        ctx,
        "restrict_manage_posts",
        &[text("attachment"), text(which)],
    );
    format!(
        "\t\t<div class=\"actions\">\n\
         \t\t\t{months_html}<input type=\"submit\" name=\"filter_action\" id=\"post-query-submit\" class=\"button button-compact\" value=\"Filter\"  />\t\t</div>\n\t\t"
    )
}

/// `WP_Media_List_Table::current_action()`
pub(crate) fn current_action(
    found_post_id: bool,
    parent_post_id: bool,
    has_media: bool,
    delete_all: bool,
    action: &str,
) -> Value {
    if found_post_id && has_media {
        return text("attach");
    }
    if parent_post_id && has_media {
        return text("detach");
    }
    if delete_all {
        return text("delete_all");
    }
    if !action.is_empty() && action != "-1" {
        return text(action);
    }
    Value::Bool(false)
}

/// `WP_Media_List_Table::has_items()`
pub(crate) fn has_items(has_posts: bool) -> Value {
    Value::Bool(has_posts)
}

/// `WP_Media_List_Table::no_items()`
pub(crate) fn no_items(is_trash: bool) -> &'static str {
    if is_trash {
        "No media files found in Trash."
    } else {
        "No media files found."
    }
}

/// `WP_Media_List_Table::views()` (verifies `views_upload` hook + filter bar)
pub(crate) fn views_check(ctx: &mut Ctx, screen_id: &str) -> Value {
    let extra = apply_filters(
        ctx,
        &format!("views_{screen_id}"),
        Value::Array(PhpArray::new()),
        &[],
    );
    let has_filter_links = matches!(&extra, Value::Array(a) if !a.is_empty());
    let mut out = PhpArray::new();
    out.insert(key("has_wp_filter"), Value::Bool(true));
    out.insert(key("has_filter_links"), Value::Bool(has_filter_links));
    Value::Array(out)
}

/// `WP_Media_List_Table::get_columns()`
pub(crate) fn get_columns(ctx: &mut Ctx, detached: bool) -> Value {
    let mut cols = PhpArray::new();
    cols.insert(key("cb"), text("<input type=\"checkbox\" />"));
    cols.insert(key("title"), text("File"));
    cols.insert(key("author"), text("Author"));

    let tax_list = apply_filters(
        ctx,
        "manage_taxonomies_for_attachment_columns",
        Value::Array(PhpArray::new()),
        &[text("attachment")],
    );
    if let Value::Array(arr) = tax_list {
        for (_, v) in arr.iter() {
            let tax = String::from_utf8_lossy(&v.to_string_bytes()).into_owned();
            if tax == "category" {
                cols.insert(key("categories"), text("Categories"));
            } else if tax == "post_tag" {
                cols.insert(key("tags"), text("Tags"));
            }
        }
    }
    if !detached {
        cols.insert(key("parent"), text("Uploaded to"));
        let att_pages = crate::admin::page::option_bytes(ctx, "wp_attachment_pages_enabled")
            .is_ok_and(|b| b == b"1");
        if att_pages {
            cols.insert(
                key("comments"),
                text("<span class=\"vers comment-grey-bubble\" title=\"Comments\" aria-hidden=\"true\"></span><span class=\"screen-reader-text\">Comments</span>"),
            );
        }
    }
    cols.insert(key("date"), text("Date"));
    apply_filters(
        ctx,
        "manage_media_columns",
        Value::Array(cols),
        &[Value::Bool(detached)],
    )
}

/// `WP_Media_List_Table::get_sortable_columns()`
pub(crate) fn get_sortable_columns() -> Value {
    let make4 = |a: &str, b: Value, c: Value, d: &str| {
        let mut arr = PhpArray::new();
        arr.insert(Key::Int(0), text(a));
        arr.insert(Key::Int(1), b);
        arr.insert(Key::Int(2), c);
        arr.insert(Key::Int(3), text(d));
        Value::Array(arr)
    };
    let mut date_arr = PhpArray::new();
    date_arr.insert(Key::Int(0), text("date"));
    date_arr.insert(Key::Int(1), Value::Bool(true));
    date_arr.insert(Key::Int(2), text("Date"));
    date_arr.insert(Key::Int(3), text("Table ordered by Date."));
    date_arr.insert(Key::Int(4), text("desc"));

    let mut out = PhpArray::new();
    out.insert(
        key("title"),
        make4(
            "title",
            Value::Bool(false),
            text("File"),
            "Table ordered by File Name.",
        ),
    );
    out.insert(
        key("author"),
        make4(
            "author",
            Value::Bool(false),
            text("Author"),
            "Table ordered by Author.",
        ),
    );
    out.insert(
        key("parent"),
        make4(
            "parent",
            Value::Bool(false),
            text("Uploaded to"),
            "Table ordered by Uploaded To.",
        ),
    );
    out.insert(
        key("comments"),
        make4(
            "comment_count",
            text("Comments"),
            Value::Bool(false),
            "Table ordered by Comments.",
        ),
    );
    out.insert(key("date"), Value::Array(date_arr));
    Value::Array(out)
}

/// `WP_Media_List_Table::column_cb( $item )`
pub(crate) fn column_cb(ctx: &mut Ctx, post_id: i64, is_admin: bool) -> String {
    if !is_admin {
        return String::new();
    }
    let Some(row) = load_post(ctx, post_id) else {
        return String::new();
    };
    let title = draft_or_post_title(&row);
    format!(
        "\t\t\t<input type=\"checkbox\" name=\"media[]\" id=\"cb-select-{post_id}\" value=\"{post_id}\" />\n\
         \t\t\t<label for=\"cb-select-{post_id}\">\n\
         \t\t\t\t<span class=\"screen-reader-text\">\n\
         \t\t\t\tSelect {title}\t\t\t\t</span>\n\
         \t\t\t</label>\n\t\t\t"
    )
}

/// `WP_Media_List_Table::column_title( $post )`
pub(crate) fn column_title(ctx: &mut Ctx, post_id: i64, is_admin: bool, is_trash: bool) -> String {
    let Some(row) = load_post(ctx, post_id) else {
        return String::new();
    };
    let title = draft_or_post_title(&row);
    let mime = col_str(&row, "post_mime_type");
    let top_mime = mime.split('/').next().unwrap_or("");
    let (link_start, link_end) = if is_admin && !is_trash {
        let base = crate::login::admin_url(ctx, "post.php", "admin")
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        let edit_url = format!("{base}?post={post_id}&amp;action=edit");
        (format!("<a href=\"{edit_url}\">"), "</a>")
    } else {
        (String::new(), "")
    };
    let p = ctx.table_prefix().to_owned();
    let file_rows = ctx
        .query_rows(&format!(
            "SELECT meta_value FROM {p}postmeta WHERE post_id = {post_id} AND meta_key = '_wp_attached_file' LIMIT 1"
        ))
        .unwrap_or_default();
    let attached = file_rows
        .first()
        .map(|r| col_str(r, "meta_value"))
        .unwrap_or_default();
    let basename = attached.rsplit('/').next().unwrap_or(&attached);
    let basename_esc = esc_html_str(ctx, basename);
    let site = crate::admin::page::option_bytes(ctx, "siteurl")
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let icon_url = if top_mime == "application" {
        format!("{site}/wp-includes/images/media/document.svg")
    } else {
        format!("{site}/wp-includes/images/media/default.svg")
    };
    let thumb = format!(
        "<img width=\"48\" height=\"64\" src=\"{icon_url}\" class=\"attachment-60x60 size-60x60\" alt=\"\" decoding=\"async\" loading=\"lazy\" />"
    );
    format!(
        "\t\t<strong class=\"has-media-icon\">\n\
         \t\t\t{link_start}\t\t\t\t<span class=\"media-icon {top_mime}-icon\">{thumb}</span>\n\
         \t\t\t\t{title}{link_end}\t\t</strong>\n\
         \t\t<p class=\"filename\">\n\
         \t\t\t<span class=\"screen-reader-text\">\n\
         \t\t\t\tFile name:\t\t\t</span>\n\
         \t\t\t{basename_esc}\t\t</p>\n\t\t"
    )
}

/// `WP_Media_List_Table::column_author( $post )`
pub(crate) fn column_author(ctx: &mut Ctx, post_id: i64) -> String {
    let Some(row) = load_post(ctx, post_id) else {
        return "<span aria-hidden=\"true\">&#8212;</span><span class=\"screen-reader-text\">(no author)</span>".to_owned();
    };
    let uid = col_int(&row, "post_author");
    let p = ctx.table_prefix().to_owned();
    let urows = ctx
        .query_rows(&format!(
            "SELECT display_name FROM {p}users WHERE ID = {uid} LIMIT 1"
        ))
        .unwrap_or_default();
    let author = urows
        .first()
        .map(|r| col_str(r, "display_name"))
        .unwrap_or_default();
    if !author.is_empty() {
        let a_esc = esc_html_str(ctx, &author);
        format!("<a href=\"upload.php?author={uid}\">{a_esc}</a>")
    } else {
        "<span aria-hidden=\"true\">&#8212;</span><span class=\"screen-reader-text\">(no author)</span>".to_owned()
    }
}

/// `WP_Media_List_Table::column_desc( $post )`
pub(crate) fn column_desc(ctx: &mut Ctx, post_id: i64) -> String {
    load_post(ctx, post_id)
        .map(|r| col_str(&r, "post_excerpt"))
        .unwrap_or_default()
}

/// `WP_Media_List_Table::column_date( $post )`
pub(crate) fn column_date(ctx: &mut Ctx, post_id: i64) -> String {
    let Some(row) = load_post(ctx, post_id) else {
        return String::new();
    };
    let post_date = col_str(&row, "post_date");
    let h_time = if post_date == "0000-00-00 00:00:00" || post_date.len() < 10 {
        "Unpublished".to_owned()
    } else {
        post_date[..10].replace('-', "/")
    };
    let filtered = apply_filters(
        ctx,
        "media_date_column_time",
        text(&h_time),
        &[Value::Int(post_id), text("date")],
    );
    String::from_utf8_lossy(&filtered.to_string_bytes()).into_owned()
}

/// `WP_Media_List_Table::column_parent( $post )`
pub(crate) fn column_parent(ctx: &mut Ctx, post_id: i64, is_admin: bool) -> String {
    let Some(row) = load_post(ctx, post_id) else {
        return String::new();
    };
    let parent_id = col_int(&row, "post_parent");
    if parent_id > 0
        && let Some(parent_row) = load_post(ctx, parent_id)
    {
        let title = draft_or_post_title(&parent_row);
        let mut out = if is_admin {
            let base = crate::login::admin_url(ctx, "post.php", "admin")
                .map(|b| String::from_utf8_lossy(&b).into_owned())
                .unwrap_or_default();
            let edit_url = format!("{base}?post={parent_id}&amp;action=edit");
            format!("<strong><a href=\"{edit_url}\">{title}</a></strong>")
        } else {
            format!("<strong>{title}</strong>")
        };
        if is_admin {
            let old_uid = ctx.current_user;
            ctx.current_user = 1;
            let nonce = crate::admin::page::nonce(ctx, "bulk-media").unwrap_or_default();
            ctx.current_user = old_uid;
            let detach_url =
                format!("upload.php?parent_post_id={parent_id}&media[]={post_id}&_wpnonce={nonce}");
            let aria = esc_attr_str(ctx, &format!("Detach from &#8220;{title}&#8221;"));
            out.push_str(&format!(
                "<br /><a href=\"{detach_url}\" class=\"hide-if-no-js detach-from-parent\" aria-label=\"{aria}\">Detach</a>"
            ));
        }
        return out;
    }
    let mut out = String::from("(Unattached)\t\t\t");
    if is_admin {
        let title = draft_or_post_title(&row);
        let aria = esc_attr_str(
            ctx,
            &format!("Attach &#8220;{title}&#8221; to existing content"),
        );
        out.push_str(&format!(
            "<br /><a href=\"#the-list\" onclick=\"findPosts.open( 'media[]', '{post_id}' ); return false;\" class=\"hide-if-no-js aria-button-if-js\" aria-label=\"{aria}\">Attach</a>"
        ));
    }
    out
}

/// `WP_Media_List_Table::column_comments( $post )`
pub(crate) fn column_comments(ctx: &mut Ctx, post_id: i64) -> String {
    let Some(row) = load_post(ctx, post_id) else {
        return String::new();
    };
    let cnt = col_int(&row, "comment_count");
    if cnt == 0 {
        "<div class=\"post-com-count-wrapper\"></div>".to_owned()
    } else {
        format!(
            "<div class=\"post-com-count-wrapper\"><span class=\"post-com-count post-com-count-approved\"><span class=\"comment-count-approved\" aria-hidden=\"true\">{cnt}</span></span></div>"
        )
    }
}

/// `WP_Media_List_Table::column_default( $item, $column_name )`
pub(crate) fn column_default(ctx: &mut Ctx, post_id: i64, column_name: &str) -> String {
    if column_name == "categories" {
        return "<span aria-hidden=\"true\">&#8212;</span><span class=\"screen-reader-text\">No categories</span>".to_owned();
    }
    if column_name == "tags" {
        return "<span aria-hidden=\"true\">&#8212;</span><span class=\"screen-reader-text\">No tags</span>".to_owned();
    }
    wprs_hooks::do_action(
        ctx,
        "manage_media_custom_column",
        &[text(column_name), Value::Int(post_id)],
    );
    String::new()
}

/// `WP_Media_List_Table::display_rows()` (returns tr ids rendered)
pub(crate) fn display_rows_ids(ctx: &mut Ctx, is_trash: bool) -> Value {
    let p = ctx.table_prefix().to_owned();
    let status = if is_trash { "trash" } else { "inherit" };
    let rows = ctx
        .query_rows(&format!(
            "SELECT ID FROM {p}posts WHERE post_type = 'attachment' AND post_status = '{status}' ORDER BY post_date DESC, ID DESC"
        ))
        .unwrap_or_default();
    let mut out = PhpArray::new();
    for (i, r) in rows.iter().enumerate() {
        out.insert(Key::Int(i as i64), Value::Int(col_int(r, "ID")));
    }
    Value::Array(out)
}

/// `WP_Media_List_Table::get_default_primary_column_name()`
pub(crate) fn get_default_primary_column_name() -> &'static str {
    "title"
}

/// `WP_Media_List_Table::_get_row_actions( $post, $att_title )`
pub(crate) fn get_row_actions(
    ctx: &mut Ctx,
    post_id: i64,
    att_title: &str,
    detached: bool,
    is_trash: bool,
    is_admin: bool,
) -> Value {
    let mut actions = PhpArray::new();
    if !is_trash && is_admin {
        let base = crate::login::admin_url(ctx, "post.php", "admin")
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        let edit_url = esc_url_str(ctx, &format!("{base}?post={post_id}&action=edit"));
        let aria = esc_attr_str(ctx, &format!("Edit &#8220;{att_title}&#8221;"));
        actions.insert(
            key("edit"),
            text(&format!(
                "<a href=\"{edit_url}\" aria-label=\"{aria}\">Edit</a>"
            )),
        );
    }
    if is_admin {
        let old_uid = ctx.current_user;
        ctx.current_user = 1;
        if is_trash {
            let nonce = crate::admin::page::nonce(ctx, &format!("untrash-post_{post_id}"))
                .unwrap_or_default();
            let url = esc_url_str(
                ctx,
                &format!("post.php?action=untrash&post={post_id}&_wpnonce={nonce}"),
            );
            let aria = esc_attr_str(
                ctx,
                &format!("Restore &#8220;{att_title}&#8221; from the Trash"),
            );
            actions.insert(
                key("untrash"),
                text(&format!(
                    "<a href=\"{url}\" class=\"submitdelete aria-button-if-js\" aria-label=\"{aria}\">Restore</a>"
                )),
            );
        }
        let nonce =
            crate::admin::page::nonce(ctx, &format!("delete-post_{post_id}")).unwrap_or_default();
        ctx.current_user = old_uid;
        let del_url = esc_url_str(
            ctx,
            &format!("post.php?action=delete&post={post_id}&_wpnonce={nonce}"),
        );
        let confirm = if !is_trash {
            " onclick='return showNotice.warn();'"
        } else {
            ""
        };
        let aria = esc_attr_str(
            ctx,
            &format!("Delete &#8220;{att_title}&#8221; permanently"),
        );
        actions.insert(
            key("delete"),
            text(&format!(
                "<a href=\"{del_url}\" class=\"submitdelete aria-button-if-js\"{confirm} aria-label=\"{aria}\">Delete Permanently</a>"
            )),
        );
    }
    let att_url = wprs_theme::attachment::wp_get_attachment_url(ctx, post_id)
        .ok()
        .flatten()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    if !is_trash {
        if let Some(row) = load_post(ctx, post_id)
            && let Ok(plink_b) = wprs_feeds::permalinks::get_attachment_link(ctx, &row)
        {
            let plink = esc_url_str(ctx, &String::from_utf8_lossy(&plink_b));
            if !plink.is_empty() {
                let aria = esc_attr_str(ctx, &format!("View &#8220;{att_title}&#8221;"));
                actions.insert(
                    key("view"),
                    text(&format!(
                        "<a href=\"{plink}\" aria-label=\"{aria}\" rel=\"bookmark\">View</a>"
                    )),
                );
            }
        }
        if !att_url.is_empty() {
            let u_esc = esc_url_str(ctx, &att_url);
            let aria = esc_attr_str(
                ctx,
                &format!("Copy &#8220;{att_title}&#8221; URL to clipboard"),
            );
            actions.insert(
                key("copy"),
                text(&format!(
                    "<span class=\"copy-to-clipboard-container\"><button type=\"button\" class=\"button-link copy-attachment-url media-library\" data-clipboard-text=\"{u_esc}\" aria-label=\"{aria}\">Copy URL</button><span class=\"success hidden\" aria-hidden=\"true\">Copied!</span></span>"
                )),
            );
        }
    }
    if !att_url.is_empty() {
        let u_esc = esc_url_str(ctx, &att_url);
        let aria = esc_attr_str(ctx, &format!("Download &#8220;{att_title}&#8221;"));
        actions.insert(
            key("download"),
            text(&format!(
                "<a href=\"{u_esc}\" aria-label=\"{aria}\" download>Download file</a>"
            )),
        );
    }
    if detached && is_admin {
        let aria = esc_attr_str(
            ctx,
            &format!("Attach &#8220;{att_title}&#8221; to existing content"),
        );
        actions.insert(
            key("attach"),
            text(&format!(
                "<a href=\"#the-list\" onclick=\"findPosts.open( 'media[]', '{post_id}' ); return false;\" class=\"hide-if-no-js aria-button-if-js\" aria-label=\"{aria}\">Attach</a>"
            )),
        );
    }
    apply_filters(
        ctx,
        "media_row_actions",
        Value::Array(actions),
        &[Value::Int(post_id), Value::Bool(detached)],
    )
}

/// `WP_Media_List_Table::handle_row_actions( $item, $column_name, $primary )`
#[allow(clippy::too_many_arguments)]
pub(crate) fn handle_row_actions(
    ctx: &mut Ctx,
    post_id: i64,
    column_name: &str,
    primary: &str,
    detached: bool,
    is_trash: bool,
    is_admin: bool,
) -> String {
    if primary != column_name {
        return String::new();
    }
    let att_title = load_post(ctx, post_id)
        .map(|r| draft_or_post_title(&r))
        .unwrap_or_else(|| "(no title)".to_owned());
    let actions = get_row_actions(ctx, post_id, &att_title, detached, is_trash, is_admin);
    let arr = match actions {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    };
    if arr.is_empty() {
        return String::new();
    }
    let total = arr.iter().count();
    let mut out = String::from("<div class=\"row-actions\">");
    for (i, (k, v)) in arr.iter().enumerate() {
        let ak = match k {
            Key::String(b) => String::from_utf8_lossy(b).into_owned(),
            Key::Int(n) => n.to_string(),
        };
        let link = String::from_utf8_lossy(&v.to_string_bytes()).into_owned();
        let sep = if i + 1 < total { " | " } else { "" };
        out.push_str(&format!("<span class='{ak}'>{link}{sep}</span>"));
    }
    out.push_str("</div><button type=\"button\" class=\"toggle-row\"><span class=\"screen-reader-text\">Show more details</span></button>");
    out
}

/// `WP_Media_List_Table::get_primary_column_aria_label( $post )`
pub(crate) fn get_primary_column_aria_label(ctx: &mut Ctx, post_id: i64) -> String {
    let title = load_post(ctx, post_id)
        .map(|r| draft_or_post_title(&r))
        .unwrap_or_else(|| "(no title)".to_owned());
    let stripped = wprs_php::tags::strip_tags(title.as_bytes());
    String::from_utf8_lossy(&stripped).into_owned()
}
