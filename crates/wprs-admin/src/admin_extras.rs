//! Remaining functions and hooks from `wp-admin/includes/widgets.php`,
//! `comment.php`, `import.php`, `export.php`, and `revision.php`.
//!
//! Ported from pinned WordPress 7.1.4:
//! - `widgets.php` (7): `_sort_name_callback`, `next_widget_id_number`,
//!   `wp_widgets_access_body_class`, `wp_list_widget_controls_dynamic_sidebar`,
//!   `wp_widget_control`, `wp_list_widget_controls`, `wp_list_widgets`.
//! - `comment.php` (4): `comment_exists`, `floated_admin_avatar`,
//!   `enqueue_comment_hotkeys_js`, hook `comment_edit_pre`.
//! - `import.php` (6): `_usort_by_first_member`, `register_importer`,
//!   `get_importers`, `wp_import_cleanup`, `wp_import_handle_upload`,
//!   `wp_get_popular_importers`.
//! - `export.php` (6 hooks): `the_title_export`, `the_content_export`,
//!   `the_excerpt_export`, `wxr_export_skip_postmeta`,
//!   `wxr_export_skip_commentmeta`, `wxr_export_skip_termmeta`.
//! - `revision.php` (4): `wp_print_revision_templates`, hooks
//!   `revision_text_diff_options`, `wp_get_revision_ui_diff`,
//!   `wp_prepare_revision_for_js`.

use crate::upgrade_helpers::UpgradeDbContext;
use std::cmp::Ordering;
use wprs_formatting::comment::stripslashes;
use wprs_hooks::apply_filters;
use wprs_model::ModelError;
use wprs_options::site_transients;
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn str_val(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn val_str(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

fn esc_html_basic(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#039;")
}

fn sql_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '\0' => out.push_str("\\0"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(c),
        }
    }
    out
}

/// Natural case-insensitive comparison matching PHP `strnatcasecmp`.
pub(crate) fn strnatcasecmp(a: &str, b: &str) -> Ordering {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let (mut ia, mut ib) = (0usize, 0usize);
    while ia < ab.len() && ib < bb.len() {
        if ab[ia].is_ascii_digit() && bb[ib].is_ascii_digit() {
            let sa = ia;
            let sb = ib;
            while ia < ab.len() && ab[ia] == b'0' {
                ia += 1;
            }
            while ib < bb.len() && bb[ib] == b'0' {
                ib += 1;
            }
            let za = ia;
            let zb = ib;
            while ia < ab.len() && ab[ia].is_ascii_digit() {
                ia += 1;
            }
            while ib < bb.len() && bb[ib].is_ascii_digit() {
                ib += 1;
            }
            let da = &ab[za..ia];
            let db = &bb[zb..ib];
            let ord = da.len().cmp(&db.len()).then_with(|| da.cmp(db));
            if ord != Ordering::Equal {
                return ord;
            }
            let lead_ord = (ia - sa).cmp(&(ib - sb));
            if lead_ord != Ordering::Equal {
                return lead_ord;
            }
        } else {
            let ca = ab[ia].to_ascii_lowercase();
            let cb = bb[ib].to_ascii_lowercase();
            if ca != cb {
                return ca.cmp(&cb);
            }
            ia += 1;
            ib += 1;
        }
    }
    ab.len().cmp(&bb.len())
}

/// Pure-Rust RFC 1321 MD5 hex digest for cache/transient keys.
pub fn md5_hex(data: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let mut a0: u32 = 0x67452301;
    let mut b0: u32 = 0xefcdab89;
    let mut c0: u32 = 0x98badcfe;
    let mut d0: u32 = 0x10325476;

    for chunk in msg.as_chunks::<64>().0 {
        let mut m = [0u32; 16];
        for (i, word) in m.iter_mut().enumerate() {
            *word = u32::from_le_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(K[i]).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(S[i]));
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }

    let mut out = String::with_capacity(32);
    for word in [a0, b0, c0, d0] {
        for byte in word.to_le_bytes() {
            out.push_str(&format!("{byte:02x}"));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// wp-admin/includes/widgets.php (7 functions)
// ---------------------------------------------------------------------------

/// `wp-admin/includes/widgets.php::_sort_name_callback()`.
pub fn sort_name_callback(a_name: &str, b_name: &str) -> i32 {
    match strnatcasecmp(a_name, b_name) {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

/// `wp-admin/includes/widgets.php::next_widget_id_number()`.
pub fn next_widget_id_number(id_base: &str, registered_ids: &[&str]) -> i64 {
    let mut number = 1i64;
    let needle = format!("{id_base}-");
    for &wid in registered_ids {
        if let Some(pos) = wid.rfind(&needle) {
            let suffix = &wid[pos + needle.len()..];
            if !suffix.is_empty()
                && suffix.bytes().all(|b| b.is_ascii_digit())
                && let Ok(n) = suffix.parse::<i64>()
            {
                number = number.max(n);
            }
        }
    }
    number + 1
}

/// `wp-admin/includes/widgets.php::wp_widgets_access_body_class()`.
pub fn wp_widgets_access_body_class(classes: &str) -> String {
    format!("{classes} widgets_access ")
}

/// `wp-admin/includes/widgets.php::wp_list_widget_controls_dynamic_sidebar()`.
pub fn wp_list_widget_controls_dynamic_sidebar(
    mut params: PhpArray,
    counter: &mut i64,
) -> PhpArray {
    *counter += 1;
    let i = *counter;

    let mut p0 = match params.get(&Key::Int(0)) {
        Some(Value::Array(a)) => a.clone(),
        _ => PhpArray::new(),
    };
    let widget_id = p0.get(&key("widget_id")).map(val_str).unwrap_or_default();
    let id = p0
        .get(&key("_temp_id"))
        .map(val_str)
        .unwrap_or_else(|| widget_id.clone());
    let hidden = if p0.get(&key("_hide")).is_some() {
        " style=\"display:none;\""
    } else {
        ""
    };

    p0.insert(
        key("before_widget"),
        str_val(&format!(
            "<div id='widget-{i}_{id}' class='widget'{hidden}>"
        )),
    );
    p0.insert(key("after_widget"), str_val("</div>"));
    p0.insert(key("before_title"), str_val("%BEG_OF_TITLE%"));
    p0.insert(key("after_title"), str_val("%END_OF_TITLE%"));

    params.insert(Key::Int(0), Value::Array(p0));
    params
}

/// Inputs for rendering `wp_widget_control()`.
#[derive(Clone, Debug)]
pub struct WidgetControlInput {
    pub widget_id: String,
    pub widget_name: String,
    pub id_format: String,
    pub id_base: String,
    pub width: String,
    pub height: String,
    pub widget_number: String,
    pub multi_number: String,
    pub add_new: String,
    pub before_widget: String,
    pub after_widget: String,
    pub before_form: String,
    pub after_form: String,
    pub before_widget_content: String,
    pub after_widget_content: String,
    pub edit_url: String,
    pub control_html: Option<String>,
    pub has_form: String,
    pub widget_description: String,
}

/// `wp-admin/includes/widgets.php::wp_widget_control()`.
pub fn wp_widget_control(input: &WidgetControlInput) -> String {
    // strip_tags basic for widget_name
    let stripped = strip_html_tags(&input.widget_name);
    let widget_title = esc_html_basic(&stripped);
    let noform_class = if input.has_form == "noform" {
        " widget-control-noform"
    } else {
        ""
    };
    let id_format_attr = esc_html_basic(&input.id_format);
    let control_body = match &input.control_html {
        Some(h) => h.clone(),
        None => "\t\t<p>There are no options for this widget.</p>\n".to_owned(),
    };
    let desc_line = if !input.widget_description.is_empty() {
        format!("{}\n", input.widget_description)
    } else {
        format!("{widget_title}\n")
    };
    let save_btn = format!(
        "<input type=\"submit\" name=\"savewidget\" id=\"widget-{id_format_attr}-savewidget\" class=\"button button-primary widget-control-save right\" value=\"Save\"  />"
    );

    format!(
        "{}\t<div class=\"widget-top\">\n\
\t<div class=\"widget-title-action\">\n\
\t\t<button type=\"button\" class=\"widget-action hide-if-no-js\" aria-expanded=\"false\">\n\
\t\t\t<span class=\"screen-reader-text edit\">\n\
\t\t\t\tEdit widget: {widget_title}\t\t\t</span>\n\
\t\t\t<span class=\"screen-reader-text add\">\n\
\t\t\t\tAdd widget: {widget_title}\t\t\t</span>\n\
\t\t\t<span class=\"toggle-indicator\" aria-hidden=\"true\"></span>\n\
\t\t</button>\n\
\t\t<a class=\"widget-control-edit hide-if-js\" href=\"{}\">\n\
\t\t\t<span class=\"edit\">Edit</span>\n\
\t\t\t<span class=\"add\">Add</span>\n\
\t\t\t<span class=\"screen-reader-text\">{widget_title}</span>\n\
\t\t</a>\n\
\t</div>\n\
\t<div class=\"widget-title\"><h3>{widget_title}<span class=\"in-widget-title\"></span></h3></div>\n\
\t</div>\n\
\n\
\t<div class=\"widget-inside\">\n\
\t{}\t{}\t{}\t{}\t<input type=\"hidden\" name=\"widget-id\" class=\"widget-id\" value=\"{id_format_attr}\" />\n\
\t<input type=\"hidden\" name=\"id_base\" class=\"id_base\" value=\"{}\" />\n\
\t<input type=\"hidden\" name=\"widget-width\" class=\"widget-width\" value=\"{}\" />\n\
\t<input type=\"hidden\" name=\"widget-height\" class=\"widget-height\" value=\"{}\" />\n\
\t<input type=\"hidden\" name=\"widget_number\" class=\"widget_number\" value=\"{}\" />\n\
\t<input type=\"hidden\" name=\"multi_number\" class=\"multi_number\" value=\"{}\" />\n\
\t<input type=\"hidden\" name=\"add_new\" class=\"add_new\" value=\"{}\" />\n\
\n\
\t<div class=\"widget-control-actions\">\n\
\t\t<div class=\"alignleft\">\n\
\t\t\t<button type=\"button\" class=\"button-link button-link-delete widget-control-remove\">Delete</button>\n\
\t\t\t<span class=\"widget-control-close-wrapper\">\n\
\t\t\t\t| <button type=\"button\" class=\"button-link widget-control-close\">Done</button>\n\
\t\t\t</span>\n\
\t\t</div>\n\
\t\t<div class=\"alignright{noform_class}\">\n\
\t\t\t{save_btn}\t\t\t<span class=\"spinner\"></span>\n\
\t\t</div>\n\
\t</div>\n\
\t{}\t</div>\n\
\n\
\t<div class=\"widget-description\">\n\
\t{desc_line}\t</div>\n\
\t{}",
        input.before_widget,
        input.edit_url,
        input.before_form,
        input.before_widget_content,
        control_body,
        input.after_widget_content,
        esc_html_basic(&input.id_base),
        esc_html_basic(&input.width),
        esc_html_basic(&input.height),
        esc_html_basic(&input.widget_number),
        esc_html_basic(&input.multi_number),
        esc_html_basic(&input.add_new),
        input.after_form,
        input.after_widget,
    )
}

fn strip_html_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

/// `wp-admin/includes/widgets.php::wp_list_widget_controls()`.
pub fn wp_list_widget_controls(
    sidebar: &str,
    sidebar_name: &str,
    description: &str,
    dynamic_sidebar_output: &str,
) -> String {
    let mut out = format!(
        "<div id=\"{}\" class=\"widgets-sortables\">",
        esc_html_basic(sidebar)
    );
    if !sidebar_name.is_empty() {
        let add_to = format!("Add to: {sidebar_name}");
        let name_esc = esc_html_basic(sidebar_name);
        out.push_str(&format!(
            "\t\t<div class=\"sidebar-name\" data-add-to=\"{}\">\n\
\t\t\t<button type=\"button\" class=\"handlediv hide-if-no-js\" aria-expanded=\"true\">\n\
\t\t\t\t<span class=\"screen-reader-text\">{name_esc}</span>\n\
\t\t\t\t<span class=\"toggle-indicator\" aria-hidden=\"true\"></span>\n\
\t\t\t</button>\n\
\t\t\t<h2>{name_esc} <span class=\"spinner\"></span></h2>\n\
\t\t</div>\n\
\t\t",
            esc_html_basic(&add_to)
        ));
    }
    if !description.is_empty() {
        out.push_str(&format!(
            "\t\t<div class=\"sidebar-description\">\n\
\t\t\t<p class=\"description\">{description}</p>\n\
\t\t</div>\n\
\t\t"
        ));
    }
    out.push_str(dynamic_sidebar_output);
    out.push_str("</div>");
    out
}

/// Summary descriptor for `wp_list_widgets()` sorting and deduplication.
#[derive(Clone, Debug)]
pub struct AvailableWidget {
    pub id: String,
    pub name: String,
    pub callback_key: String,
    pub id_base: Option<String>,
    pub has_number: bool,
    pub is_active: bool,
}

/// `wp-admin/includes/widgets.php::wp_list_widgets()` core ordering/args logic.
pub fn wp_list_widgets_plan(
    widgets: &[AvailableWidget],
    all_registered_ids: &[&str],
) -> Vec<(String, String, Option<i64>, bool)> {
    let mut sorted = widgets.to_vec();
    sorted.sort_by(|a, b| strnatcasecmp(&a.name, &b.name));
    let mut done: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for w in sorted {
        if done.contains(&w.callback_key) {
            continue;
        }
        done.push(w.callback_key.clone());
        if let (Some(base), true) = (&w.id_base, w.has_number) {
            let next_num = next_widget_id_number(base, all_registered_ids);
            out.push((w.id, "multi".to_owned(), Some(next_num), false));
        } else {
            out.push((w.id, "single".to_owned(), None, w.is_active));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// wp-admin/includes/comment.php (3 functions + 1 hook)
// ---------------------------------------------------------------------------

/// `wp-admin/includes/comment.php::comment_exists()`.
pub fn comment_exists<C: UpgradeDbContext>(
    ctx: &mut C,
    comment_author: &str,
    comment_date: &str,
    timezone: &str,
) -> Result<Value, ModelError> {
    let date_field = if timezone == "gmt" {
        "comment_date_gmt"
    } else {
        "comment_date"
    };
    let author = String::from_utf8_lossy(&stripslashes(comment_author.as_bytes())).into_owned();
    let date = String::from_utf8_lossy(&stripslashes(comment_date.as_bytes())).into_owned();
    let comments = ctx.upgrade_table("comments")?;
    let rows = ctx.upgrade_query_rows(&format!(
        "SELECT comment_post_ID FROM {comments} \
         WHERE comment_author = '{}' AND {date_field} = '{}' LIMIT 1",
        sql_escape(&author),
        sql_escape(&date)
    ))?;
    match rows
        .first()
        .and_then(|r| r.first())
        .and_then(|(_, v)| v.as_deref())
    {
        Some(bytes) => Ok(Value::String(bytes.to_vec())),
        None => Ok(Value::Null),
    }
}

/// `wp-admin/includes/comment.php::floated_admin_avatar()`.
pub fn floated_admin_avatar(avatar_html: &str, name: &str) -> String {
    format!("{avatar_html} {name}")
}

/// `wp-admin/includes/comment.php::enqueue_comment_hotkeys_js()`.
///
/// Returns `true` if `jquery-table-hotkeys` should be enqueued for `user_id`.
pub fn enqueue_comment_hotkeys_js<C: UpgradeDbContext>(
    ctx: &mut C,
    user_id: i64,
) -> Result<bool, ModelError> {
    if user_id <= 0 {
        return Ok(false);
    }
    let usermeta = ctx.upgrade_table("usermeta")?;
    let pref_key = format!("{}comment_shortcuts", ctx.upgrade_prefix());
    let rows = ctx.upgrade_query_rows(&format!(
        "SELECT meta_key, meta_value FROM {usermeta} \
         WHERE user_id = {user_id} AND meta_key IN ('{}', 'comment_shortcuts')",
        sql_escape(&pref_key)
    ))?;
    let mut site_val: Option<String> = None;
    let mut global_val: Option<String> = None;
    for r in rows {
        let mk = r
            .first()
            .and_then(|(_, v)| v.as_deref())
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .unwrap_or_default();
        let mv = r
            .get(1)
            .and_then(|(_, v)| v.as_deref())
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .unwrap_or_default();
        if mk == pref_key {
            site_val = Some(mv);
        } else if mk == "comment_shortcuts" {
            global_val = Some(mv);
        }
    }
    let effective = site_val.or(global_val).unwrap_or_default();
    Ok(effective == "true")
}

/// `wp-admin/includes/comment.php::get_comment_to_edit()` — dispatches `comment_edit_pre`.
pub fn comment_edit_pre_filter<C: UpgradeDbContext>(ctx: &mut C, content: &str) -> String {
    val_str(&apply_filters(
        ctx,
        "comment_edit_pre",
        str_val(content),
        &[],
    ))
}

// ---------------------------------------------------------------------------
// wp-admin/includes/import.php (6 functions)
// ---------------------------------------------------------------------------

/// `wp-admin/includes/import.php::_usort_by_first_member()`.
pub fn usort_by_first_member(a_first: &str, b_first: &str) -> i32 {
    match strnatcasecmp(a_first, b_first) {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

/// `wp-admin/includes/import.php::register_importer()`.
pub fn register_importer(
    importers: &mut PhpArray,
    id: &str,
    name: &str,
    description: &str,
    callback: Value,
) -> Option<Value> {
    if matches!(&callback, Value::Object { class, .. } if class == "WP_Error") {
        return Some(callback);
    }
    let mut entry = PhpArray::new();
    entry.insert(Key::Int(0), str_val(name));
    entry.insert(Key::Int(1), str_val(description));
    entry.insert(Key::Int(2), callback);
    importers.insert(key(id), Value::Array(entry));
    None
}

/// `wp-admin/includes/import.php::get_importers()`.
pub fn get_importers(importers: &PhpArray) -> PhpArray {
    let mut items: Vec<(Key, Value, String)> = importers
        .iter()
        .map(|(k, v)| {
            let first = match v {
                Value::Array(a) => a.get(&Key::Int(0)).map(val_str).unwrap_or_default(),
                _ => String::new(),
            };
            (k.clone(), v.clone(), first)
        })
        .collect();
    items.sort_by(|a, b| strnatcasecmp(&a.2, &b.2));
    let mut out = PhpArray::new();
    for (k, v, _) in items {
        out.insert(k, v);
    }
    out
}

/// `wp-admin/includes/import.php::wp_import_cleanup()`.
pub fn wp_import_cleanup<C: UpgradeDbContext>(
    ctx: &mut C,
    attachment_id: i64,
) -> Result<bool, ModelError> {
    if attachment_id <= 0 {
        return Ok(false);
    }
    let posts = ctx.upgrade_table("posts")?;
    let postmeta = ctx.upgrade_table("postmeta")?;
    let rows = ctx.upgrade_query_rows(&format!(
        "SELECT ID FROM {posts} WHERE ID = {attachment_id} AND post_type = 'attachment' LIMIT 1"
    ))?;
    if rows.is_empty() {
        return Ok(false);
    }
    let _ = ctx.upgrade_execute(&format!(
        "DELETE FROM {postmeta} WHERE post_id = {attachment_id}"
    ))?;
    let _ = ctx.upgrade_execute(&format!("DELETE FROM {posts} WHERE ID = {attachment_id}"))?;
    Ok(true)
}

/// `wp-admin/includes/import.php::wp_import_handle_upload()` — empty upload error.
pub fn wp_import_handle_upload_empty() -> PhpArray {
    let mut out = PhpArray::new();
    out.insert(
        key("error"),
        str_val(
            "File is empty. Please upload something more substantial. This error could also be caused by uploads being disabled in your php.ini file or by post_max_size being defined as smaller than upload_max_filesize in php.ini.",
        ),
    );
    out
}

/// `wp-admin/includes/import.php::wp_get_popular_importers()` (cached & offline fallback).
pub fn wp_get_popular_importers<C: UpgradeDbContext>(
    ctx: &mut C,
    locale: &str,
    wp_version: &str,
) -> Result<PhpArray, ModelError> {
    let cache_key = format!(
        "popular_importers_{}",
        md5_hex(format!("{locale}{wp_version}").as_bytes())
    );
    let cached = site_transients::get(ctx, &cache_key)?;
    if let Value::Array(arr) = cached
        && let Some(Value::Array(imps)) = arr.get(&key("importers"))
    {
        return Ok(imps.clone());
    }

    let mut fallback = PhpArray::new();
    let specs: &[(&str, &str, &str, &str, &str)] = &[
        (
            "blogger",
            "Blogger",
            "Import posts, comments, and users from a Blogger blog.",
            "blogger-importer",
            "blogger",
        ),
        (
            "wpcat2tag",
            "Categories and Tags Converter",
            "Convert existing categories to tags or tags to categories, selectively.",
            "wpcat2tag-importer",
            "wp-cat2tag",
        ),
        (
            "livejournal",
            "LiveJournal",
            "Import posts from LiveJournal using their API.",
            "livejournal-importer",
            "livejournal",
        ),
        (
            "movabletype",
            "Movable Type and TypePad",
            "Import posts and comments from a Movable Type or TypePad blog.",
            "movabletype-importer",
            "mt",
        ),
        (
            "rss",
            "RSS",
            "Import posts from an RSS feed.",
            "rss-importer",
            "rss",
        ),
        (
            "tumblr",
            "Tumblr",
            "Import posts &amp; media from Tumblr using their API.",
            "tumblr-importer",
            "tumblr",
        ),
        (
            "wordpress",
            "WordPress",
            "Import posts, pages, comments, custom fields, categories, and tags from a WordPress export file.",
            "wordpress-importer",
            "wordpress",
        ),
    ];
    for &(slug, name, desc, plugin_slug, imp_id) in specs {
        let mut entry = PhpArray::new();
        entry.insert(key("name"), str_val(name));
        entry.insert(key("description"), str_val(desc));
        entry.insert(key("plugin-slug"), str_val(plugin_slug));
        entry.insert(key("importer-id"), str_val(imp_id));
        fallback.insert(key(slug), Value::Array(entry));
    }
    Ok(fallback)
}

// ---------------------------------------------------------------------------
// wp-admin/includes/export.php (6 hooks)
// ---------------------------------------------------------------------------

/// `wp-admin/includes/export.php::wxr_cdata()`.
pub fn wxr_cdata(s: &str) -> String {
    format!("<![CDATA[{}]]>", s.replace("]]>", "]]]]><![CDATA[>"))
}

/// `export.php` — dispatches `the_title_export`.
pub fn export_title_filter<C: UpgradeDbContext>(ctx: &mut C, title: &str) -> String {
    wxr_cdata(&val_str(&apply_filters(
        ctx,
        "the_title_export",
        str_val(title),
        &[],
    )))
}

/// `export.php` — dispatches `the_content_export`.
pub fn export_content_filter<C: UpgradeDbContext>(ctx: &mut C, content: &str) -> String {
    wxr_cdata(&val_str(&apply_filters(
        ctx,
        "the_content_export",
        str_val(content),
        &[],
    )))
}

/// `export.php` — dispatches `the_excerpt_export`.
pub fn export_excerpt_filter<C: UpgradeDbContext>(ctx: &mut C, excerpt: &str) -> String {
    wxr_cdata(&val_str(&apply_filters(
        ctx,
        "the_excerpt_export",
        str_val(excerpt),
        &[],
    )))
}

/// `export.php` — dispatches `wxr_export_skip_postmeta`.
pub fn wxr_export_skip_postmeta_filter<C: UpgradeDbContext>(
    ctx: &mut C,
    meta_key: &str,
    meta_val: &Value,
) -> bool {
    apply_filters(
        ctx,
        "wxr_export_skip_postmeta",
        Value::Bool(false),
        &[str_val(meta_key), meta_val.clone()],
    )
    .to_bool()
}

/// `export.php` — dispatches `wxr_export_skip_commentmeta`.
pub fn wxr_export_skip_commentmeta_filter<C: UpgradeDbContext>(
    ctx: &mut C,
    meta_key: &str,
    meta_val: &Value,
) -> bool {
    apply_filters(
        ctx,
        "wxr_export_skip_commentmeta",
        Value::Bool(false),
        &[str_val(meta_key), meta_val.clone()],
    )
    .to_bool()
}

/// `export.php` — dispatches `wxr_export_skip_termmeta`.
pub fn wxr_export_skip_termmeta_filter<C: UpgradeDbContext>(
    ctx: &mut C,
    meta_key: &str,
    meta_val: &Value,
) -> bool {
    apply_filters(
        ctx,
        "wxr_export_skip_termmeta",
        Value::Bool(false),
        &[str_val(meta_key), meta_val.clone()],
    )
    .to_bool()
}

// ---------------------------------------------------------------------------
// wp-admin/includes/revision.php (1 function + 3 hooks)
// ---------------------------------------------------------------------------

/// `wp-admin/includes/revision.php::wp_print_revision_templates()`.
pub fn wp_print_revision_templates(post_locked: bool) -> String {
    let lock_block = if post_locked {
        "\t\t\t\t\t\tdisabled=\"disabled\"\n\t\t\t\t\t"
    } else {
        "\t\t\t\t\t\t<# if ( data.attributes.current ) { #>\n\
\t\t\t\t\t\t\tdisabled=\"disabled\"\n\
\t\t\t\t\t\t<# } #>\n\
\t\t\t\t\t"
    };
    format!(
        "<script id=\"tmpl-revisions-frame\" type=\"text/html\">\n\
\t\t<div class=\"revisions-control-frame\"></div>\n\
\t\t<div class=\"revisions-diff-frame\"></div>\n\
\t</script>\n\
\n\
\t<script id=\"tmpl-revisions-buttons\" type=\"text/html\">\n\
\t\t<div class=\"revisions-previous\">\n\
\t\t\t<input class=\"button button-compact\" type=\"button\" value=\"Previous\" />\n\
\t\t</div>\n\
\n\
\t\t<div class=\"revisions-next\">\n\
\t\t\t<input class=\"button button-compact\" type=\"button\" value=\"Next\" />\n\
\t\t</div>\n\
\t</script>\n\
\n\
\t<script id=\"tmpl-revisions-slider-hidden-help\" type=\"text/html\">\n\
\t\t<h2 class=\"screen-reader-text\">Select a revision</h2>\n\
\t\t<p id=\"revisions-slider-hidden-help\" hidden>Change revision by using the left and right arrow keys</p>\n\
\t</script>\n\
\n\
\t<script id=\"tmpl-revisions-checkbox\" type=\"text/html\">\n\
\t\t<div class=\"revision-toggle-compare-mode\">\n\
\t\t\t<label>\n\
\t\t\t\t<input type=\"checkbox\" class=\"compare-two-revisions\"\n\
\t\t\t\t<#\n\
\t\t\t\tif ( 'undefined' !== typeof data && data.model.attributes.compareTwoMode ) {{\n\
\t\t\t\t\t#> checked=\"checked\"<#\n\
\t\t\t\t}}\n\
\t\t\t\t#>\n\
\t\t\t\t/>\n\
\t\t\t\tCompare any two revisions\t\t\t</label>\n\
\t\t</div>\n\
\t</script>\n\
\n\
\t<script id=\"tmpl-revisions-meta\" type=\"text/html\">\n\
\t\t<# if ( ! _.isUndefined( data.attributes ) ) {{ #>\n\
\t\t\t<div class=\"diff-title\">\n\
\t\t\t\t<# if ( 'from' === data.type ) {{ #>\n\
\t\t\t\t\t<strong id=\"diff-title-from\">From:</strong>\n\
\t\t\t\t<# }} else if ( 'to' === data.type ) {{ #>\n\
\t\t\t\t\t<strong id=\"diff-title-to\">To:</strong>\n\
\t\t\t\t<# }} #>\n\
\t\t\t\t<div class=\"author-card<# if ( data.attributes.autosave ) {{ #> autosave<# }} #>\">\n\
\t\t\t\t\t<div>\n\
\t\t\t\t\t\t{{{{{{ data.attributes.author.avatar }}}}}}\n\
\t\t\t\t\t\t<div class=\"author-info\" id=\"diff-title-author\">\n\
\t\t\t\t\t\t<# if ( data.attributes.autosave ) {{ #>\n\
\t\t\t\t\t\t\t<span class=\"byline\">\n\
\t\t\t\t\t\t\tAutosave by <span class=\"author-name\">{{{{ data.attributes.author.name }}}}</span>\t\t\t\t\t\t\t\t</span>\n\
\t\t\t\t\t\t<# }} else if ( data.attributes.current ) {{ #>\n\
\t\t\t\t\t\t\t<span class=\"byline\">\n\
\t\t\t\t\t\t\tCurrent Revision by <span class=\"author-name\">{{{{ data.attributes.author.name }}}}</span>\t\t\t\t\t\t\t\t</span>\n\
\t\t\t\t\t\t<# }} else {{ #>\n\
\t\t\t\t\t\t\t<span class=\"byline\">\n\
\t\t\t\t\t\t\tRevision by <span class=\"author-name\">{{{{ data.attributes.author.name }}}}</span>\t\t\t\t\t\t\t\t</span>\n\
\t\t\t\t\t\t<# }} #>\n\
\t\t\t\t\t\t\t<span class=\"time-ago\">{{{{ data.attributes.timeAgo }}}}</span>\n\
\t\t\t\t\t\t\t<span class=\"date\">({{{{ data.attributes.dateShort }}}})</span>\n\
\t\t\t\t\t\t</div>\n\
\t\t\t\t\t</div>\n\
\t\t\t\t<# if ( 'to' === data.type && data.attributes.restoreUrl ) {{ #>\n\
\t\t\t\t\t<input  {lock_block}\t\t\t\t\t<# if ( data.attributes.autosave ) {{ #>\n\
\t\t\t\t\t\ttype=\"button\" class=\"restore-revision button button-primary button-compact\" value=\"Restore This Autosave\" />\n\
\t\t\t\t\t<# }} else {{ #>\n\
\t\t\t\t\t\ttype=\"button\" class=\"restore-revision button button-primary button-compact\" value=\"Restore This Revision\" />\n\
\t\t\t\t\t<# }} #>\n\
\t\t\t\t<# }} #>\n\
\t\t\t</div>\n\
\t\t<# if ( 'tooltip' === data.type ) {{ #>\n\
\t\t\t<div class=\"revisions-tooltip-arrow\"><span></span></div>\n\
\t\t<# }} #>\n\
\t<# }} #>\n\
\t</script>\n\
\n\
\t<script id=\"tmpl-revisions-diff\" type=\"text/html\">\n\
\t\t<div class=\"loading-indicator\"><span class=\"spinner\"></span></div>\n\
\t\t<div class=\"diff-error\">An error occurred while loading the comparison. Please refresh the page and try again.</div>\n\
\t\t<div class=\"diff\">\n\
\t\t<# _.each( data.fields, function( field ) {{ #>\n\
\t\t\t<h2>{{{{ field.name }}}}</h2>\n\
\t\t\t{{{{{{ field.diff }}}}}}\n\
\t\t<# }}); #>\n\
\t\t</div>\n\
\t</script>\n\
\t"
    )
}

/// `wp-admin/includes/revision.php::wp_get_revision_ui_diff()` — dispatches `revision_text_diff_options`.
pub fn revision_text_diff_options_filter<C: UpgradeDbContext>(
    ctx: &mut C,
    field: &str,
    compare_from: &Value,
    compare_to: &Value,
) -> PhpArray {
    let mut args = PhpArray::new();
    args.insert(key("show_split_view"), Value::Bool(true));
    args.insert(key("title_left"), str_val("Removed"));
    args.insert(key("title_right"), str_val("Added"));
    match apply_filters(
        ctx,
        "revision_text_diff_options",
        Value::Array(args),
        &[str_val(field), compare_from.clone(), compare_to.clone()],
    ) {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    }
}

/// `wp-admin/includes/revision.php::wp_get_revision_ui_diff()` — dispatches `wp_get_revision_ui_diff`.
pub fn wp_get_revision_ui_diff_filter<C: UpgradeDbContext>(
    ctx: &mut C,
    fields: PhpArray,
    compare_from: &Value,
    compare_to: &Value,
) -> PhpArray {
    match apply_filters(
        ctx,
        "wp_get_revision_ui_diff",
        Value::Array(fields),
        &[compare_from.clone(), compare_to.clone()],
    ) {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    }
}

/// `wp-admin/includes/revision.php::wp_prepare_revisions_for_js()` — dispatches `wp_prepare_revision_for_js`.
pub fn wp_prepare_revision_for_js_filter<C: UpgradeDbContext>(
    ctx: &mut C,
    rev_data: PhpArray,
    revision: &Value,
    post: &Value,
) -> PhpArray {
    match apply_filters(
        ctx,
        "wp_prepare_revision_for_js",
        Value::Array(rev_data),
        &[revision.clone(), post.clone()],
    ) {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_known_vectors() {
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex(b"hello"), "5d41402abc4b2a76b9719d911017c592");
    }

    #[test]
    fn next_widget_id_number_finds_max() {
        assert_eq!(
            next_widget_id_number("text", &["text-2", "text-5", "rss-9"]),
            6
        );
        assert_eq!(next_widget_id_number("search", &["text-2"]), 2);
    }
}
