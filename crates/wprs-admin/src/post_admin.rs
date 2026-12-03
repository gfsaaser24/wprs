//! Remaining `wp-admin/includes/post.php` functions and hooks.
//!
//! Ported from pinned WordPress 7.1.4 (45 symbols total):
//! - Functions (23): `post_exists`, `delete_meta`, `get_meta_keys`,
//!   `get_post_meta_by_id`, `has_meta`, `update_meta`,
//!   `get_available_post_statuses`, `wp_set_post_lock`,
//!   `_admin_notice_post_locked`, `_wp_translate_postdata`, `edit_post`,
//!   `bulk_edit_posts`, `wp_write_post`, `write_post`, `wp_edit_posts_query`,
//!   `wp_create_post_autosave`, `wp_autosave_post_revisioned_meta_fields`,
//!   `wp_autosave`, `post_preview`, `redirect_post`,
//!   `get_block_editor_server_block_settings`, `the_block_editor_meta_boxes`,
//!   `the_block_editor_meta_box_post_form_hidden_fields`.
//! - Hooks (22): `admin_post_thumbnail_html`, `admin_post_thumbnail_size`,
//!   `block_editor_meta_box_hidden_fields`, `bulk_edit_posts`, `default_content`,
//!   `default_excerpt`, `default_title`, `edit_form_advanced`,
//!   `edit_form_after_title`, `edit_posts_per_page`, `editable_slug`,
//!   `filter_block_editor_meta_boxes`, `get_sample_permalink`,
//!   `get_sample_permalink_html`, `override_post_lock`, `post_lock_lost_dialog`,
//!   `post_locked_dialog`, `redirect_post_location`, `show_post_locked_dialog`,
//!   `upload_per_page`, `wp_check_post_lock_window`, `wp_creating_autosave`.

use crate::upgrade_helpers::{UpgradeDbContext, UpgradeRow};
use std::collections::HashMap;
use wprs_formatting::comment::stripslashes;
use wprs_hooks::{apply_filters, do_action};
use wprs_model::ModelError;
use wprs_php::{Key, PhpArray, Value};

fn str_val(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn val_to_string(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

fn unslash_str(s: &str) -> String {
    String::from_utf8_lossy(&stripslashes(s.as_bytes())).into_owned()
}

fn sql_quote(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn row_str(row: &UpgradeRow, col: &str) -> String {
    row.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(col))
        .and_then(|(_, v)| v.as_ref())
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .unwrap_or_default()
}

fn row_i64(row: &UpgradeRow, col: &str) -> i64 {
    row_str(row, col).trim().parse().unwrap_or(0)
}

fn esc_html_basic(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#039;")
}

fn esc_url_display<C: UpgradeDbContext>(ctx: &mut C, url: &str) -> String {
    let v = wprs_formatting::url::esc_url(ctx, str_val(url), Value::Null, str_val("display"))
        .unwrap_or_else(|_| str_val(url));
    val_to_string(&v)
}

fn sanitize_key_basic(s: &str) -> String {
    s.to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect()
}

fn normalize_whitespace(s: &str) -> String {
    let s = s.trim();
    let s = s.replace('\r', "\n");
    let mut out = String::with_capacity(s.len());
    let mut prev_nl = false;
    let mut prev_sp = false;
    for ch in s.chars() {
        if ch == '\n' {
            if !prev_nl {
                out.push('\n');
            }
            prev_nl = true;
            prev_sp = false;
        } else if ch == ' ' || ch == '\t' {
            if !prev_sp {
                out.push(' ');
            }
            prev_sp = true;
            prev_nl = false;
        } else {
            out.push(ch);
            prev_nl = false;
            prev_sp = false;
        }
    }
    out
}

fn is_valid_calendar_date(year: i64, month: i64, day: i64) -> bool {
    if !(1..=32767).contains(&year) || !(1..=12).contains(&month) || day < 1 {
        return false;
    }
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => return false,
    };
    day <= max_day
}

/// Error returned by WordPress post-admin write/translate helpers (mirrors `WP_Error`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostWpError {
    pub code: String,
    pub message: String,
}

impl PostWpError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

/// Row returned by [`get_post_meta_by_id`] and [`has_meta`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostMetaRow {
    pub meta_id: i64,
    pub post_id: i64,
    pub meta_key: String,
    pub meta_value: String,
}

/// `wp-admin/includes/post.php::post_exists()`.
pub fn post_exists<C: UpgradeDbContext>(
    ctx: &mut C,
    title: &str,
    content: &str,
    date: &str,
    post_type: &str,
    post_status: &str,
) -> Result<i64, ModelError> {
    let post_title = unslash_str(title);
    let post_content = unslash_str(content);
    let post_date = unslash_str(date);
    let p_type = unslash_str(post_type);
    let p_status = unslash_str(post_status);

    let mut clauses = Vec::new();
    if !date.is_empty() {
        clauses.push(format!("post_date = {}", sql_quote(&post_date)));
    }
    if !title.is_empty() {
        clauses.push(format!("post_title = {}", sql_quote(&post_title)));
    }
    if !content.is_empty() {
        clauses.push(format!("post_content = {}", sql_quote(&post_content)));
    }
    if !post_type.is_empty() {
        clauses.push(format!("post_type = {}", sql_quote(&p_type)));
    }
    if !post_status.is_empty() {
        clauses.push(format!("post_status = {}", sql_quote(&p_status)));
    }
    if clauses.is_empty() {
        return Ok(0);
    }
    let prefix = ctx.upgrade_prefix().to_owned();
    let sql = format!(
        "SELECT ID FROM `{prefix}posts` WHERE 1=1 AND {} LIMIT 1",
        clauses.join(" AND ")
    );
    let rows = ctx.upgrade_query_rows(&sql)?;
    Ok(rows.first().map(|r| row_i64(r, "ID")).unwrap_or(0))
}

/// `wp-admin/includes/post.php::delete_meta()`.
pub fn delete_meta<C: UpgradeDbContext>(ctx: &mut C, mid: i64) -> Result<bool, ModelError> {
    if mid <= 0 {
        return Ok(false);
    }
    let prefix = ctx.upgrade_prefix().to_owned();
    let affected = ctx.upgrade_execute(&format!(
        "DELETE FROM `{prefix}postmeta` WHERE meta_id = {mid}"
    ))?;
    Ok(affected > 0)
}

/// `wp-admin/includes/post.php::get_meta_keys()`.
pub fn get_meta_keys<C: UpgradeDbContext>(ctx: &mut C) -> Result<Vec<String>, ModelError> {
    let prefix = ctx.upgrade_prefix().to_owned();
    let rows = ctx.upgrade_query_rows(&format!(
        "SELECT meta_key FROM `{prefix}postmeta` GROUP BY meta_key ORDER BY meta_key"
    ))?;
    Ok(rows.into_iter().map(|r| row_str(&r, "meta_key")).collect())
}

/// `wp-admin/includes/post.php::get_post_meta_by_id()`.
pub fn get_post_meta_by_id<C: UpgradeDbContext>(
    ctx: &mut C,
    mid: i64,
) -> Result<Option<PostMetaRow>, ModelError> {
    if mid <= 0 {
        return Ok(None);
    }
    let prefix = ctx.upgrade_prefix().to_owned();
    let rows = ctx.upgrade_query_rows(&format!(
        "SELECT meta_id, post_id, meta_key, meta_value FROM `{prefix}postmeta` WHERE meta_id = {mid}"
    ))?;
    Ok(rows.first().map(|r| PostMetaRow {
        meta_id: row_i64(r, "meta_id"),
        post_id: row_i64(r, "post_id"),
        meta_key: row_str(r, "meta_key"),
        meta_value: row_str(r, "meta_value"),
    }))
}

/// `wp-admin/includes/post.php::has_meta()`.
pub fn has_meta<C: UpgradeDbContext>(
    ctx: &mut C,
    post_id: i64,
) -> Result<Vec<PostMetaRow>, ModelError> {
    let prefix = ctx.upgrade_prefix().to_owned();
    let rows = ctx.upgrade_query_rows(&format!(
        "SELECT meta_key, meta_value, meta_id, post_id FROM `{prefix}postmeta` WHERE post_id = {post_id} ORDER BY meta_key, meta_id"
    ))?;
    Ok(rows
        .into_iter()
        .map(|r| PostMetaRow {
            meta_id: row_i64(&r, "meta_id"),
            post_id: row_i64(&r, "post_id"),
            meta_key: row_str(&r, "meta_key"),
            meta_value: row_str(&r, "meta_value"),
        })
        .collect())
}

/// `wp-admin/includes/post.php::update_meta()`.
pub fn update_meta<C: UpgradeDbContext>(
    ctx: &mut C,
    meta_id: i64,
    meta_key: &str,
    meta_value: &str,
) -> Result<bool, ModelError> {
    if meta_id <= 0 {
        return Ok(false);
    }
    let existing = get_post_meta_by_id(ctx, meta_id)?;
    let Some(row) = existing else {
        return Ok(false);
    };
    let mk = unslash_str(meta_key);
    let mv = unslash_str(meta_value);
    if row.meta_key == mk && row.meta_value == mv {
        return Ok(false);
    }
    let prefix = ctx.upgrade_prefix().to_owned();
    let affected = ctx.upgrade_execute(&format!(
        "UPDATE `{prefix}postmeta` SET meta_key = {}, meta_value = {} WHERE meta_id = {meta_id}",
        sql_quote(&mk),
        sql_quote(&mv),
    ))?;
    Ok(affected > 0)
}

/// `wp-admin/includes/post.php::get_available_post_statuses()`.
pub fn get_available_post_statuses<C: UpgradeDbContext>(
    ctx: &mut C,
    post_type: &str,
) -> Result<Vec<String>, ModelError> {
    // WordPress wp_count_posts() initializes all registered post statuses plus any present in DB.
    let mut statuses = vec![
        "publish".to_owned(),
        "future".to_owned(),
        "draft".to_owned(),
        "pending".to_owned(),
        "private".to_owned(),
        "trash".to_owned(),
        "auto-draft".to_owned(),
        "inherit".to_owned(),
        "request-pending".to_owned(),
        "request-confirmed".to_owned(),
        "request-failed".to_owned(),
        "request-completed".to_owned(),
    ];
    let prefix = ctx.upgrade_prefix().to_owned();
    let rows = ctx.upgrade_query_rows(&format!(
        "SELECT post_status, COUNT(*) AS num_posts FROM `{prefix}posts` WHERE post_type = {} GROUP BY post_status",
        sql_quote(post_type)
    ))?;
    for r in rows {
        let st = row_str(&r, "post_status");
        if !st.is_empty() && !statuses.contains(&st) {
            statuses.push(st);
        }
    }
    Ok(statuses)
}

/// `wp-admin/includes/post.php::wp_check_post_lock()` with `wp_check_post_lock_window`.
pub fn wp_check_post_lock<C: UpgradeDbContext>(
    ctx: &mut C,
    post_id: i64,
    current_user_id: i64,
    now: i64,
) -> Result<Option<i64>, ModelError> {
    let prefix = ctx.upgrade_prefix().to_owned();
    let p_rows = ctx.upgrade_query_rows(&format!(
        "SELECT ID FROM `{prefix}posts` WHERE ID = {post_id} LIMIT 1"
    ))?;
    if p_rows.is_empty() {
        return Ok(None);
    }
    let m_rows = ctx.upgrade_query_rows(&format!(
        "SELECT meta_value FROM `{prefix}postmeta` WHERE post_id = {post_id} AND meta_key = '_edit_lock' LIMIT 1"
    ))?;
    let lock = m_rows
        .first()
        .map(|r| row_str(r, "meta_value"))
        .unwrap_or_default();
    if lock.is_empty() {
        return Ok(None);
    }
    let parts: Vec<&str> = lock.split(':').collect();
    let lock_time: i64 = parts.first().and_then(|s| s.parse().ok()).unwrap_or(0);
    let user_id: i64 = if let Some(u) = parts.get(1) {
        u.parse().unwrap_or(0)
    } else {
        let last_rows = ctx.upgrade_query_rows(&format!(
            "SELECT meta_value FROM `{prefix}postmeta` WHERE post_id = {post_id} AND meta_key = '_edit_last' LIMIT 1"
        ))?;
        last_rows
            .first()
            .map(|r| row_i64(r, "meta_value"))
            .unwrap_or(0)
    };
    let u_rows = ctx.upgrade_query_rows(&format!(
        "SELECT ID FROM `{prefix}users` WHERE ID = {user_id} LIMIT 1"
    ))?;
    if u_rows.is_empty() {
        return Ok(None);
    }
    let time_window =
        apply_filters(ctx, "wp_check_post_lock_window", Value::Int(150), &[]).to_int();
    if lock_time != 0 && lock_time > now - time_window && current_user_id != user_id {
        return Ok(Some(user_id));
    }
    Ok(None)
}

/// `wp-admin/includes/post.php::wp_set_post_lock()`.
pub fn wp_set_post_lock<C: UpgradeDbContext>(
    ctx: &mut C,
    post_id: i64,
    user_id: i64,
    now: i64,
) -> Result<Option<(i64, i64)>, ModelError> {
    if post_id <= 0 || user_id == 0 {
        return Ok(None);
    }
    let prefix = ctx.upgrade_prefix().to_owned();
    let exists = ctx.upgrade_query_rows(&format!(
        "SELECT ID FROM `{prefix}posts` WHERE ID = {post_id} LIMIT 1"
    ))?;
    if exists.is_empty() {
        return Ok(None);
    }
    let lock = format!("{now}:{user_id}");
    upsert_post_meta(ctx, post_id, "_edit_lock", &lock)?;
    Ok(Some((now, user_id)))
}

fn upsert_post_meta<C: UpgradeDbContext>(
    ctx: &mut C,
    post_id: i64,
    meta_key: &str,
    meta_value: &str,
) -> Result<(), ModelError> {
    let prefix = ctx.upgrade_prefix().to_owned();
    let rows = ctx.upgrade_query_rows(&format!(
        "SELECT meta_id FROM `{prefix}postmeta` WHERE post_id = {post_id} AND meta_key = {} LIMIT 1",
        sql_quote(meta_key)
    ))?;
    if let Some(r) = rows.first() {
        let mid = row_i64(r, "meta_id");
        ctx.upgrade_execute(&format!(
            "UPDATE `{prefix}postmeta` SET meta_value = {} WHERE meta_id = {mid}",
            sql_quote(meta_value)
        ))?;
    } else {
        ctx.upgrade_execute(&format!(
            "INSERT INTO `{prefix}postmeta` (post_id, meta_key, meta_value) VALUES ({post_id}, {}, {})",
            sql_quote(meta_key),
            sql_quote(meta_value)
        ))?;
    }
    Ok(())
}

/// Input for [`admin_notice_post_locked`].
#[derive(Debug, Clone)]
pub struct PostLockedNoticeInput {
    pub post_id: i64,
    pub post_type: String,
    pub all_items_label: String,
    pub locked_user_display_name: Option<String>,
    pub locked_user_avatar_html: String,
    pub admin_base_url: String,
    pub preview_link: Option<String>,
    pub take_over_url: String,
    pub referer: Option<String>,
}

/// `wp-admin/includes/post.php::_admin_notice_post_locked()`.
///
/// Applies `show_post_locked_dialog` and `override_post_lock` and dispatches
/// `post_locked_dialog` or `post_lock_lost_dialog`.
pub fn admin_notice_post_locked<C: UpgradeDbContext>(
    ctx: &mut C,
    input: &PostLockedNoticeInput,
    post_val: &Value,
    user_val: &Value,
) -> String {
    let locked = if input.locked_user_display_name.is_some() {
        if !apply_filters(
            ctx,
            "show_post_locked_dialog",
            Value::Bool(true),
            &[post_val.clone(), user_val.clone()],
        )
        .to_bool()
        {
            return String::new();
        }
        true
    } else {
        false
    };

    let base = input.admin_base_url.trim_end_matches('/');
    let (sendback, sendback_text) = match &input.referer {
        Some(r)
            if locked
                && !r.is_empty()
                && !r.contains("post.php")
                && !r.contains("post-new.php") =>
        {
            (r.clone(), "Go back".to_owned())
        }
        _ => {
            let url = if input.post_type == "post" {
                format!("{base}/edit.php")
            } else {
                format!("{base}/edit.php?post_type={}", input.post_type)
            };
            (url, input.all_items_label.clone())
        }
    };
    let sendback_esc = esc_url_display(ctx, &sendback);
    let hidden = if locked { "" } else { " hidden" };

    let mut out = format!(
        "\t<div id=\"post-lock-dialog\" class=\"notification-dialog-wrap{hidden}\">\n\t<div class=\"notification-dialog-background\"></div>\n\t<div class=\"notification-dialog\">\n\t"
    );

    if let Some(display_name) = &input.locked_user_display_name {
        let override_lock = apply_filters(
            ctx,
            "override_post_lock",
            Value::Bool(true),
            &[post_val.clone(), user_val.clone()],
        )
        .to_bool();
        let tab_last = if override_lock { "" } else { " wp-tab-last" };
        let name_esc = esc_html_basic(display_name);
        let msg = if override_lock {
            format!("{name_esc} is currently editing this post. Do you want to take over?")
        } else {
            format!("{name_esc} is currently editing this post.")
        };
        out.push_str(&format!(
            "\t\t<div class=\"post-locked-message\">\n\t\t<div class=\"post-locked-avatar\">{}</div>\n\t\t<p class=\"currently-editing wp-tab-first\" tabindex=\"0\">\n\t\t{msg}\t\t</p>\n\t\t",
            input.locked_user_avatar_html
        ));
        do_action(
            ctx,
            "post_locked_dialog",
            &[post_val.clone(), user_val.clone()],
        );
        out.push_str(&format!(
            "\t\t<p>\n\t\t<a class=\"button\" href=\"{sendback_esc}\">{sendback_text}</a>\n\t\t"
        ));
        if let Some(prev) = &input.preview_link {
            let prev_esc = esc_url_display(ctx, prev);
            out.push_str(&format!(
                "<a class=\"button{tab_last}\" href=\"{prev_esc}\">Preview</a>\n\t\t\t"
            ));
        }
        if override_lock {
            let to_esc = esc_url_display(ctx, &input.take_over_url);
            out.push_str(&format!(
                "\t<a class=\"button button-primary wp-tab-last\" href=\"{to_esc}\">Take over</a>\n\t\t\t"
            ));
        }
        out.push_str("\t\t</p>\n\t\t</div>\n\t\t");
    } else {
        let spinner = esc_url_display(ctx, &format!("{base}/images/spinner-2x.gif"));
        out.push_str(&format!(
            "\t\t<div class=\"post-taken-over\">\n\t\t\t<div class=\"post-locked-avatar\"></div>\n\t\t\t<p class=\"wp-tab-first\" tabindex=\"0\">\n\t\t\t<span class=\"currently-editing\"></span><br />\n\t\t\t<span class=\"locked-saving hidden\"><img src=\"{spinner}\" width=\"16\" height=\"16\" alt=\"\" /> Saving revision&hellip;</span>\n\t\t\t<span class=\"locked-saved hidden\">Your latest changes were saved as a revision.</span>\n\t\t\t</p>\n\t\t\t"
        ));
        do_action(ctx, "post_lock_lost_dialog", std::slice::from_ref(post_val));
        out.push_str(&format!(
            "\t\t\t<p><a class=\"button button-primary wp-tab-last\" href=\"{sendback_esc}\">{sendback_text}</a></p>\n\t\t</div>\n\t\t"
        ));
    }

    out.push_str("\t</div>\n\t</div>\n\t");
    out
}

/// Capabilities passed to [`wp_translate_postdata`], [`edit_post`], [`wp_write_post`], and [`bulk_edit_posts`].
#[derive(Debug, Clone)]
pub struct PostAdminCaps {
    pub can_edit_post: bool,
    pub can_create_posts: bool,
    pub can_edit_others_posts: bool,
    pub can_publish_posts: bool,
    pub can_assign_category: bool,
}

impl Default for PostAdminCaps {
    fn default() -> Self {
        Self {
            can_edit_post: true,
            can_create_posts: true,
            can_edit_others_posts: true,
            can_publish_posts: true,
            can_assign_category: true,
        }
    }
}

/// `wp-admin/includes/post.php::_wp_translate_postdata()`.
pub fn wp_translate_postdata<C: UpgradeDbContext>(
    ctx: &mut C,
    update: bool,
    mut post_data: PhpArray,
    current_user_id: i64,
    caps: &PostAdminCaps,
) -> Result<PhpArray, PostWpError> {
    let post_type = post_data
        .get(&key("post_type"))
        .map(val_to_string)
        .unwrap_or_else(|| "post".to_owned());

    if !update && post_data.get(&key("ID")).is_some_and(Value::to_bool) {
        return Err(if post_type == "page" {
            PostWpError::new(
                "edit_others_pages",
                "Sorry, you are not allowed to edit pages as this user.",
            )
        } else {
            PostWpError::new(
                "edit_others_posts",
                "Sorry, you are not allowed to edit posts as this user.",
            )
        });
    }

    if update {
        let pid = post_data
            .get(&key("post_ID"))
            .map(Value::to_int)
            .unwrap_or(0);
        post_data.insert(key("ID"), Value::Int(pid));
    }

    if update && !caps.can_edit_post {
        return Err(if post_type == "page" {
            PostWpError::new(
                "edit_others_pages",
                "Sorry, you are not allowed to edit pages as this user.",
            )
        } else {
            PostWpError::new(
                "edit_others_posts",
                "Sorry, you are not allowed to edit posts as this user.",
            )
        });
    } else if !update && !caps.can_create_posts {
        return Err(if post_type == "page" {
            PostWpError::new(
                "edit_others_pages",
                "Sorry, you are not allowed to create pages as this user.",
            )
        } else {
            PostWpError::new(
                "edit_others_posts",
                "Sorry, you are not allowed to create posts as this user.",
            )
        });
    }

    if let Some(c) = post_data.get(&key("content")).cloned() {
        post_data.insert(key("post_content"), c);
    }
    if let Some(e) = post_data.get(&key("excerpt")).cloned() {
        post_data.insert(key("post_excerpt"), e);
    }
    if let Some(p) = post_data.get(&key("parent_id")) {
        post_data.insert(key("post_parent"), Value::Int(p.to_int()));
    }
    if let Some(t) = post_data.get(&key("trackback_url")).cloned() {
        post_data.insert(key("to_ping"), t);
    }

    post_data.insert(key("user_ID"), Value::Int(current_user_id));

    let post_author = if post_data
        .get(&key("post_author_override"))
        .is_some_and(Value::to_bool)
    {
        post_data
            .get(&key("post_author_override"))
            .map(Value::to_int)
            .unwrap_or(current_user_id)
    } else if post_data
        .get(&key("post_author"))
        .is_some_and(Value::to_bool)
    {
        post_data
            .get(&key("post_author"))
            .map(Value::to_int)
            .unwrap_or(current_user_id)
    } else {
        current_user_id
    };
    post_data.insert(key("post_author"), Value::Int(post_author));

    if post_author != current_user_id && !caps.can_edit_others_posts {
        let verb = if update { "edit" } else { "create" };
        let (code, noun) = if post_type == "page" {
            ("edit_others_pages", "pages")
        } else {
            ("edit_others_posts", "posts")
        };
        return Err(PostWpError::new(
            code,
            format!("Sorry, you are not allowed to {verb} {noun} as this user."),
        ));
    }

    const VALID_STATUSES: [&str; 8] = [
        "publish",
        "future",
        "draft",
        "pending",
        "private",
        "trash",
        "auto-draft",
        "inherit",
    ];
    if let Some(st_val) = post_data.get(&key("post_status")).cloned()
        && st_val.to_bool()
    {
        let mut st = sanitize_key_basic(&val_to_string(&st_val));
        if st == "auto-draft" {
            st = "draft".to_owned();
        }
        if VALID_STATUSES.contains(&st.as_str()) {
            post_data.insert(key("post_status"), str_val(&st));
        } else {
            post_data.remove(&key("post_status"));
        }
    }

    let non_empty_str =
        |a: &PhpArray, k: &str| a.get(&key(k)).is_some_and(|v| !val_to_string(v).is_empty());
    if non_empty_str(&post_data, "saveasdraft") {
        post_data.insert(key("post_status"), str_val("draft"));
    }
    if non_empty_str(&post_data, "saveasprivate") {
        post_data.insert(key("post_status"), str_val("private"));
    }
    if non_empty_str(&post_data, "publish")
        && post_data
            .get(&key("post_status"))
            .map(val_to_string)
            .as_deref()
            != Some("private")
    {
        post_data.insert(key("post_status"), str_val("publish"));
    }
    if non_empty_str(&post_data, "advanced") {
        post_data.insert(key("post_status"), str_val("draft"));
    }
    if non_empty_str(&post_data, "pending") {
        post_data.insert(key("post_status"), str_val("pending"));
    }

    let post_id = post_data.get(&key("ID")).map(Value::to_int).unwrap_or(0);
    let (previous_status, previous_date) = if post_id > 0 {
        let prefix = ctx.upgrade_prefix().to_owned();
        let rows = ctx
            .upgrade_query_rows(&format!(
                "SELECT post_status, post_date FROM `{prefix}posts` WHERE ID = {post_id} LIMIT 1"
            ))
            .unwrap_or_default();
        if let Some(r) = rows.first() {
            (
                Some(row_str(r, "post_status")),
                Some(row_str(r, "post_date")),
            )
        } else {
            (None, None)
        }
    } else {
        (None, None)
    };

    if post_data
        .get(&key("post_status"))
        .map(val_to_string)
        .as_deref()
        == Some("private")
        && !caps.can_publish_posts
    {
        let fallback = previous_status
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or("pending");
        post_data.insert(key("post_status"), str_val(fallback));
    }

    if let Some(cur_st) = post_data.get(&key("post_status")).map(val_to_string)
        && (cur_st == "publish" || cur_st == "future")
        && !caps.can_publish_posts
        && (previous_status.as_deref() != Some("publish")
            && previous_status.as_deref() != Some("future")
            || !caps.can_edit_post)
    {
        post_data.insert(key("post_status"), str_val("pending"));
    }

    if post_data.get(&key("post_status")).is_none() {
        let st_val = match previous_status.as_deref() {
            Some("auto-draft") => str_val("draft"),
            Some(s) => str_val(s),
            None => Value::Bool(false),
        };
        post_data.insert(key("post_status"), st_val);
    }

    if post_data.get(&key("post_password")).is_some() && !caps.can_publish_posts {
        post_data.remove(&key("post_password"));
    }
    if post_data.get(&key("comment_status")).is_none() {
        post_data.insert(key("comment_status"), str_val("closed"));
    }
    if post_data.get(&key("ping_status")).is_none() {
        post_data.insert(key("ping_status"), str_val("closed"));
    }

    for unit in ["aa", "mm", "jj", "hh", "mn"] {
        let hid_k = format!("hidden_{unit}");
        if let Some(hv) = post_data.get(&key(&hid_k))
            && hv.to_bool()
            && post_data.get(&key(unit)) != Some(hv)
        {
            post_data.insert(key("edit_date"), str_val("1"));
            break;
        }
    }

    if post_data.get(&key("edit_date")).is_some_and(Value::to_bool) {
        let mut aa = post_data.get(&key("aa")).map(Value::to_int).unwrap_or(0);
        let mut mm = post_data.get(&key("mm")).map(Value::to_int).unwrap_or(0);
        let mut jj = post_data.get(&key("jj")).map(Value::to_int).unwrap_or(0);
        let mut hh = post_data.get(&key("hh")).map(Value::to_int).unwrap_or(0);
        let mut mn = post_data.get(&key("mn")).map(Value::to_int).unwrap_or(0);
        let mut ss = post_data.get(&key("ss")).map(Value::to_int).unwrap_or(0);
        if aa <= 0 {
            aa = 2026;
        }
        if mm <= 0 {
            mm = 1;
        }
        if jj > 31 {
            jj = 31;
        }
        if jj <= 0 {
            jj = 1;
        }
        if hh > 23 {
            hh -= 24;
        }
        if mn > 59 {
            mn -= 60;
        }
        if ss > 59 {
            ss -= 60;
        }
        if !is_valid_calendar_date(aa, mm, jj) {
            return Err(PostWpError::new("invalid_date", "Invalid date."));
        }
        let pd = format!("{aa:04}-{mm:02}-{jj:02} {hh:02}:{mn:02}:{ss:02}");
        if previous_date.as_deref().is_some_and(|p| p != pd) {
            post_data.insert(key("edit_date"), Value::Bool(true));
            post_data.insert(key("post_date"), str_val(&pd));
            post_data.insert(key("post_date_gmt"), str_val(&pd));
        } else {
            post_data.insert(key("edit_date"), Value::Bool(false));
            post_data.remove(&key("post_date"));
            post_data.remove(&key("post_date_gmt"));
        }
    }

    if post_data.get(&key("post_category")).is_some() && !caps.can_assign_category {
        post_data.remove(&key("post_category"));
    }

    Ok(post_data)
}

/// `wp-admin/includes/post.php::edit_post()`.
pub fn edit_post<C: UpgradeDbContext>(
    ctx: &mut C,
    mut post_data: PhpArray,
    current_user_id: i64,
    caps: &PostAdminCaps,
    now: i64,
) -> Result<i64, PostWpError> {
    post_data.remove(&key("filter"));
    let post_id = post_data
        .get(&key("post_ID"))
        .map(Value::to_int)
        .unwrap_or(0);
    let prefix = ctx.upgrade_prefix().to_owned();
    let rows = ctx
        .upgrade_query_rows(&format!(
            "SELECT post_type, post_mime_type FROM `{prefix}posts` WHERE ID = {post_id} LIMIT 1"
        ))
        .map_err(|e| PostWpError::new("db_error", e.to_string()))?;
    let Some(row) = rows.first() else {
        return Err(PostWpError::new(
            "invalid_post",
            "Sorry, you are not allowed to edit this post.",
        ));
    };
    let post_type = row_str(row, "post_type");
    let post_mime = row_str(row, "post_mime_type");
    post_data.insert(key("post_type"), str_val(&post_type));
    post_data.insert(key("post_mime_type"), str_val(&post_mime));

    if let Some(st) = post_data.get(&key("post_status")).cloned()
        && st.to_bool()
    {
        let clean = sanitize_key_basic(&val_to_string(&st));
        if clean == "inherit" {
            post_data.remove(&key("post_status"));
        } else {
            post_data.insert(key("post_status"), str_val(&clean));
        }
    }

    if !caps.can_edit_post {
        return Err(if post_type == "page" {
            PostWpError::new("edit_page", "Sorry, you are not allowed to edit this page.")
        } else {
            PostWpError::new("edit_post", "Sorry, you are not allowed to edit this post.")
        });
    }

    if let Some(vis) = post_data.get(&key("visibility")).map(val_to_string) {
        match vis.as_str() {
            "public" => {
                post_data.insert(key("post_password"), str_val(""));
            }
            "password" => {
                post_data.remove(&key("sticky"));
            }
            "private" => {
                post_data.insert(key("post_status"), str_val("private"));
                post_data.insert(key("post_password"), str_val(""));
                post_data.remove(&key("sticky"));
            }
            _ => {}
        }
    }

    let translated = wp_translate_postdata(ctx, true, post_data, current_user_id, caps)?;

    let mut sets = Vec::new();
    for field in [
        "post_title",
        "post_content",
        "post_excerpt",
        "post_status",
        "comment_status",
        "ping_status",
        "post_password",
        "post_name",
    ] {
        if let Some(v) = translated.get(&key(field))
            && !matches!(v, Value::Bool(false) | Value::Null)
        {
            sets.push(format!(
                "{field} = {}",
                sql_quote(&unslash_str(&val_to_string(v)))
            ));
        }
    }
    if let Some(a) = translated.get(&key("post_author")) {
        sets.push(format!("post_author = {}", a.to_int()));
    }
    if let Some(p) = translated.get(&key("post_parent")) {
        sets.push(format!("post_parent = {}", p.to_int()));
    }
    if !sets.is_empty() {
        ctx.upgrade_execute(&format!(
            "UPDATE `{prefix}posts` SET {} WHERE ID = {post_id}",
            sets.join(", ")
        ))
        .map_err(|e| PostWpError::new("db_error", e.to_string()))?;
    }

    let _ = upsert_post_meta(ctx, post_id, "_edit_last", &current_user_id.to_string());
    let _ = wp_set_post_lock(ctx, post_id, current_user_id, now);
    Ok(post_id)
}

/// `wp-admin/includes/post.php::wp_write_post()`.
pub fn wp_write_post<C: UpgradeDbContext>(
    ctx: &mut C,
    mut post_data: PhpArray,
    current_user_id: i64,
    caps: &PostAdminCaps,
    now: i64,
) -> Result<i64, PostWpError> {
    let post_type = post_data
        .get(&key("post_type"))
        .map(val_to_string)
        .unwrap_or_else(|| "post".to_owned());
    if !caps.can_create_posts {
        return Err(if post_type == "page" {
            PostWpError::new(
                "edit_pages",
                "Sorry, you are not allowed to create pages on this site.",
            )
        } else {
            PostWpError::new(
                "edit_posts",
                "Sorry, you are not allowed to create posts or drafts on this site.",
            )
        });
    }
    post_data.insert(key("post_mime_type"), str_val(""));
    post_data.remove(&key("filter"));

    if post_data.get(&key("post_ID")).is_some() {
        return edit_post(ctx, post_data, current_user_id, caps, now);
    }

    if let Some(vis) = post_data.get(&key("visibility")).map(val_to_string) {
        match vis.as_str() {
            "public" => {
                post_data.insert(key("post_password"), str_val(""));
            }
            "password" => {
                post_data.remove(&key("sticky"));
            }
            "private" => {
                post_data.insert(key("post_status"), str_val("private"));
                post_data.insert(key("post_password"), str_val(""));
                post_data.remove(&key("sticky"));
            }
            _ => {}
        }
    }

    let translated = wp_translate_postdata(ctx, false, post_data, current_user_id, caps)?;
    let title = translated
        .get(&key("post_title"))
        .map(|v| unslash_str(&val_to_string(v)))
        .unwrap_or_default();
    let content = translated
        .get(&key("post_content"))
        .map(|v| unslash_str(&val_to_string(v)))
        .unwrap_or_default();
    let excerpt = translated
        .get(&key("post_excerpt"))
        .map(|v| unslash_str(&val_to_string(v)))
        .unwrap_or_default();
    let status = translated
        .get(&key("post_status"))
        .map(val_to_string)
        .filter(|s| !s.is_empty() && s != "0")
        .unwrap_or_else(|| "draft".to_owned());
    let comment_status = translated
        .get(&key("comment_status"))
        .map(val_to_string)
        .unwrap_or_else(|| "closed".to_owned());
    let ping_status = translated
        .get(&key("ping_status"))
        .map(val_to_string)
        .unwrap_or_else(|| "closed".to_owned());
    let author = translated
        .get(&key("post_author"))
        .map(Value::to_int)
        .unwrap_or(current_user_id);

    let prefix = ctx.upgrade_prefix().to_owned();
    ctx.upgrade_execute(&format!(
        "INSERT INTO `{prefix}posts` (post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status, comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) \
         VALUES ({author}, '2026-01-01 00:00:00', '2026-01-01 00:00:00', {}, {}, {}, {}, {}, {}, '', '', '', '', '2026-01-01 00:00:00', '2026-01-01 00:00:00', '', 0, '', 0, {}, '', 0)",
        sql_quote(&content),
        sql_quote(&title),
        sql_quote(&excerpt),
        sql_quote(&status),
        sql_quote(&comment_status),
        sql_quote(&ping_status),
        sql_quote(&post_type),
    ))
    .map_err(|e| PostWpError::new("db_error", e.to_string()))?;
    let id_rows = ctx
        .upgrade_query_rows("SELECT LAST_INSERT_ID() AS id")
        .map_err(|e| PostWpError::new("db_error", e.to_string()))?;
    let post_id = id_rows.first().map(|r| row_i64(r, "id")).unwrap_or(0);
    if post_id == 0 {
        return Ok(0);
    }
    let _ = upsert_post_meta(ctx, post_id, "_edit_last", &current_user_id.to_string());
    let _ = wp_set_post_lock(ctx, post_id, current_user_id, now);
    Ok(post_id)
}

/// `wp-admin/includes/post.php::write_post()`.
pub fn write_post<C: UpgradeDbContext>(
    ctx: &mut C,
    post_data: PhpArray,
    current_user_id: i64,
    caps: &PostAdminCaps,
    now: i64,
) -> Result<i64, PostWpError> {
    wp_write_post(ctx, post_data, current_user_id, caps, now)
}

/// Result of [`bulk_edit_posts`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BulkEditResult {
    pub updated: Vec<i64>,
    pub skipped: Vec<i64>,
    pub locked: Vec<i64>,
}

/// `wp-admin/includes/post.php::bulk_edit_posts()`.
///
/// Updates eligible posts, skips invalid/circular-parent posts, records locked
/// posts, and dispatches `bulk_edit_posts`.
pub fn bulk_edit_posts<C: UpgradeDbContext>(
    ctx: &mut C,
    mut post_data: PhpArray,
    current_user_id: i64,
    caps: &PostAdminCaps,
    now: i64,
) -> Result<BulkEditResult, PostWpError> {
    let post_type = post_data
        .get(&key("post_type"))
        .map(val_to_string)
        .unwrap_or_else(|| "post".to_owned());
    if !caps.can_edit_post {
        return Err(if post_type == "page" {
            PostWpError::new("edit_pages", "Sorry, you are not allowed to edit pages.")
        } else {
            PostWpError::new("edit_posts", "Sorry, you are not allowed to edit posts.")
        });
    }

    if let Some(st) = post_data.get(&key("_status")).map(val_to_string) {
        if st == "-1" {
            post_data.remove(&key("post_status"));
        } else {
            post_data.insert(key("post_status"), str_val(&st));
        }
    }
    post_data.remove(&key("_status"));

    if let Some(st) = post_data.get(&key("post_status")).map(val_to_string)
        && !st.is_empty()
    {
        let clean = sanitize_key_basic(&st);
        if clean == "inherit" {
            post_data.remove(&key("post_status"));
        } else {
            post_data.insert(key("post_status"), str_val(&clean));
        }
    }

    let post_ids: Vec<i64> = match post_data.get(&key("post")) {
        Some(Value::Array(a)) => a.iter().map(|(_, v)| v.to_int()).collect(),
        Some(v) => vec![v.to_int()],
        None => Vec::new(),
    };

    for field in [
        "post_author",
        "post_status",
        "post_password",
        "post_parent",
        "page_template",
        "comment_status",
        "ping_status",
        "keep_private",
        "tax_input",
        "post_category",
        "sticky",
        "post_format",
    ] {
        if let Some(v) = post_data.get(&key(field)) {
            let s = val_to_string(v);
            if s.is_empty() || s == "-1" {
                post_data.remove(&key(field));
            }
        }
    }

    let prefix = ctx.upgrade_prefix().to_owned();
    let mut children = Vec::new();
    if let Some(parent_v) = post_data.get(&key("post_parent"))
        && parent_v.to_int() > 0
    {
        let mut parent = parent_v.to_int();
        let pages = ctx
            .upgrade_query_rows(&format!(
                "SELECT ID, post_parent FROM `{prefix}posts` WHERE post_type = 'page'"
            ))
            .unwrap_or_default();
        let mut parent_map = HashMap::new();
        for p in &pages {
            parent_map.insert(row_i64(p, "ID"), row_i64(p, "post_parent"));
        }
        for _ in 0..50 {
            if parent <= 0 {
                break;
            }
            children.push(parent);
            parent = parent_map.get(&parent).copied().unwrap_or(0);
        }
    }

    let mut updated = Vec::new();
    let mut skipped = Vec::new();
    let mut locked = Vec::new();
    let shared_post_data = post_data.clone();

    for pid in post_ids {
        let rows = ctx
            .upgrade_query_rows(&format!(
                "SELECT post_type, post_mime_type, comment_status, ping_status, post_author, post_status FROM `{prefix}posts` WHERE ID = {pid} LIMIT 1"
            ))
            .unwrap_or_default();
        let Some(row) = rows.first() else {
            skipped.push(pid);
            continue;
        };
        if children.contains(&pid) {
            skipped.push(pid);
            continue;
        }
        if wp_check_post_lock(ctx, pid, current_user_id, now)
            .unwrap_or(None)
            .is_some()
        {
            locked.push(pid);
            continue;
        }
        let mut item = shared_post_data.clone();
        item.insert(key("post_ID"), Value::Int(pid));
        item.insert(key("post_type"), str_val(&row_str(row, "post_type")));
        item.insert(
            key("post_mime_type"),
            str_val(&row_str(row, "post_mime_type")),
        );
        if item.get(&key("comment_status")).is_none() {
            item.insert(
                key("comment_status"),
                str_val(&row_str(row, "comment_status")),
            );
        }
        if item.get(&key("ping_status")).is_none() {
            item.insert(key("ping_status"), str_val(&row_str(row, "ping_status")));
        }
        if item.get(&key("post_author")).is_none() {
            item.insert(key("post_author"), Value::Int(row_i64(row, "post_author")));
        }
        let Ok(translated) = wp_translate_postdata(ctx, true, item, current_user_id, caps) else {
            skipped.push(pid);
            continue;
        };
        let mut sets = Vec::new();
        for f in ["post_status", "comment_status", "ping_status"] {
            if let Some(v) = translated.get(&key(f))
                && !matches!(v, Value::Bool(false) | Value::Null)
            {
                sets.push(format!("{f} = {}", sql_quote(&val_to_string(v))));
            }
        }
        if let Some(a) = translated.get(&key("post_author")) {
            sets.push(format!("post_author = {}", a.to_int()));
        }
        if let Some(p) = translated.get(&key("post_parent")) {
            sets.push(format!("post_parent = {}", p.to_int()));
        }
        if !sets.is_empty() {
            let _ = ctx.upgrade_execute(&format!(
                "UPDATE `{prefix}posts` SET {} WHERE ID = {pid}",
                sets.join(", ")
            ));
        }
        let _ = upsert_post_meta(ctx, pid, "_edit_last", &current_user_id.to_string());
        updated.push(pid);
    }

    let mut upd_arr = PhpArray::new();
    for (i, id) in updated.iter().enumerate() {
        upd_arr.insert(Key::Int(i as i64), Value::Int(*id));
    }
    do_action(
        ctx,
        "bulk_edit_posts",
        &[Value::Array(upd_arr), Value::Array(shared_post_data)],
    );

    Ok(BulkEditResult {
        updated,
        skipped,
        locked,
    })
}

/// Result of [`wp_edit_posts_query`].
#[derive(Debug, Clone)]
pub struct EditPostsQueryResult {
    pub avail_post_stati: Vec<String>,
    pub query: PhpArray,
}

/// `wp-admin/includes/post.php::wp_edit_posts_query()`.
///
/// Applies `edit_{post_type}_per_page` and `edit_posts_per_page`, builds the
/// main edit-list query args, and returns available post statuses.
pub fn wp_edit_posts_query<C: UpgradeDbContext>(
    ctx: &mut C,
    q: &PhpArray,
    user_per_page: i64,
    is_hierarchical: bool,
    sticky_posts: &[i64],
) -> Result<EditPostsQueryResult, ModelError> {
    let valid_types = ["post", "page", "attachment"];
    let post_type = q
        .get(&key("post_type"))
        .map(val_to_string)
        .filter(|pt| valid_types.contains(&pt.as_str()))
        .unwrap_or_else(|| "post".to_owned());
    let avail_post_stati = get_available_post_statuses(ctx, &post_type)?;

    let req_status = q
        .get(&key("post_status"))
        .map(val_to_string)
        .unwrap_or_default();
    let (post_status, perm) = if !req_status.is_empty() && avail_post_stati.contains(&req_status) {
        (req_status.clone(), "readable".to_owned())
    } else {
        (String::new(), String::new())
    };

    let orderby = if let Some(ob) = q.get(&key("orderby")) {
        val_to_string(ob)
    } else if req_status == "pending" || req_status == "draft" {
        "modified".to_owned()
    } else {
        String::new()
    };

    let order = if let Some(o) = q.get(&key("order")) {
        val_to_string(o)
    } else if req_status == "pending" {
        "ASC".to_owned()
    } else {
        String::new()
    };

    let mut posts_per_page = if user_per_page < 1 { 20 } else { user_per_page };
    posts_per_page = apply_filters(
        ctx,
        &format!("edit_{post_type}_per_page"),
        Value::Int(posts_per_page),
        &[],
    )
    .to_int();
    posts_per_page = apply_filters(
        ctx,
        "edit_posts_per_page",
        Value::Int(posts_per_page),
        &[str_val(&post_type)],
    )
    .to_int();

    let mut query = PhpArray::new();
    query.insert(key("post_type"), str_val(&post_type));
    query.insert(key("post_status"), str_val(&post_status));
    query.insert(key("perm"), str_val(&perm));
    query.insert(key("order"), str_val(&order));
    query.insert(key("orderby"), str_val(&orderby));
    query.insert(key("posts_per_page"), Value::Int(posts_per_page));

    if is_hierarchical && orderby.is_empty() {
        query.insert(key("orderby"), str_val("menu_order title"));
        query.insert(key("order"), str_val("asc"));
        query.insert(key("posts_per_page"), Value::Int(-1));
        query.insert(key("posts_per_archive_page"), Value::Int(-1));
        query.insert(key("fields"), str_val("id=>parent"));
    }
    if q.get(&key("show_sticky")).is_some_and(Value::to_bool) {
        let mut st_arr = PhpArray::new();
        for (i, id) in sticky_posts.iter().enumerate() {
            st_arr.insert(Key::Int(i as i64), Value::Int(*id));
        }
        query.insert(key("post__in"), Value::Array(st_arr));
    }

    Ok(EditPostsQueryResult {
        avail_post_stati,
        query,
    })
}

/// `wp-admin/includes/post.php::wp_create_post_autosave()`.
///
/// Creates or updates the author's autosave revision and dispatches
/// `wp_creating_autosave( $new_autosave, $is_update )`.
pub fn wp_create_post_autosave<C: UpgradeDbContext>(
    ctx: &mut C,
    post_data: PhpArray,
    current_user_id: i64,
    caps: &PostAdminCaps,
) -> Result<i64, PostWpError> {
    let post_id = post_data
        .get(&key("post_ID"))
        .map(Value::to_int)
        .unwrap_or(0);
    let translated = wp_translate_postdata(ctx, true, post_data, current_user_id, caps)?;

    let new_title = translated
        .get(&key("post_title"))
        .map(|v| unslash_str(&val_to_string(v)))
        .unwrap_or_default();
    let new_content = translated
        .get(&key("post_content"))
        .map(|v| unslash_str(&val_to_string(v)))
        .unwrap_or_default();
    let new_excerpt = translated
        .get(&key("post_excerpt"))
        .map(|v| unslash_str(&val_to_string(v)))
        .unwrap_or_default();

    let prefix = ctx.upgrade_prefix().to_owned();
    let autosave_name = format!("{post_id}-autosave-v1");
    let old_rows = ctx
        .upgrade_query_rows(&format!(
            "SELECT ID FROM `{prefix}posts` WHERE post_parent = {post_id} AND post_type = 'revision' AND post_name = {} AND post_author = {current_user_id} LIMIT 1",
            sql_quote(&autosave_name)
        ))
        .map_err(|e| PostWpError::new("db_error", e.to_string()))?;

    if let Some(old_r) = old_rows.first() {
        let old_id = row_i64(old_r, "ID");
        let parent_rows = ctx
            .upgrade_query_rows(&format!(
                "SELECT post_title, post_content, post_excerpt FROM `{prefix}posts` WHERE ID = {post_id} LIMIT 1"
            ))
            .unwrap_or_default();
        if let Some(pr) = parent_rows.first() {
            let same = normalize_whitespace(&new_title)
                == normalize_whitespace(&row_str(pr, "post_title"))
                && normalize_whitespace(&new_content)
                    == normalize_whitespace(&row_str(pr, "post_content"))
                && normalize_whitespace(&new_excerpt)
                    == normalize_whitespace(&row_str(pr, "post_excerpt"));
            if same {
                let _ = ctx
                    .upgrade_execute(&format!("DELETE FROM `{prefix}posts` WHERE ID = {old_id}"));
                return Ok(0);
            }
        }
        let mut na = PhpArray::new();
        na.insert(key("ID"), Value::Int(old_id));
        na.insert(key("post_parent"), Value::Int(post_id));
        na.insert(key("post_author"), Value::Int(current_user_id));
        na.insert(key("post_title"), str_val(&new_title));
        na.insert(key("post_content"), str_val(&new_content));
        na.insert(key("post_excerpt"), str_val(&new_excerpt));
        do_action(
            ctx,
            "wp_creating_autosave",
            &[Value::Array(na), Value::Bool(true)],
        );
        ctx.upgrade_execute(&format!(
            "UPDATE `{prefix}posts` SET post_title = {}, post_content = {}, post_excerpt = {} WHERE ID = {old_id}",
            sql_quote(&new_title),
            sql_quote(&new_content),
            sql_quote(&new_excerpt),
        ))
        .map_err(|e| PostWpError::new("db_error", e.to_string()))?;
        return Ok(old_id);
    }

    ctx.upgrade_execute(&format!(
        "INSERT INTO `{prefix}posts` (post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status, comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) \
         VALUES ({current_user_id}, '2026-01-01 00:00:00', '2026-01-01 00:00:00', {}, {}, {}, 'inherit', 'closed', 'closed', '', {}, '', '', '2026-01-01 00:00:00', '2026-01-01 00:00:00', '', {post_id}, '', 0, 'revision', '', 0)",
        sql_quote(&new_content),
        sql_quote(&new_title),
        sql_quote(&new_excerpt),
        sql_quote(&autosave_name),
    ))
    .map_err(|e| PostWpError::new("db_error", e.to_string()))?;
    let id_rows = ctx
        .upgrade_query_rows("SELECT LAST_INSERT_ID() AS id")
        .map_err(|e| PostWpError::new("db_error", e.to_string()))?;
    let rev_id = id_rows.first().map(|r| row_i64(r, "id")).unwrap_or(0);
    if rev_id != 0 {
        let mut na = PhpArray::new();
        na.insert(key("ID"), Value::Int(rev_id));
        na.insert(key("post_parent"), Value::Int(post_id));
        na.insert(key("post_author"), Value::Int(current_user_id));
        na.insert(key("post_title"), str_val(&new_title));
        na.insert(key("post_content"), str_val(&new_content));
        na.insert(key("post_excerpt"), str_val(&new_excerpt));
        do_action(
            ctx,
            "wp_creating_autosave",
            &[Value::Array(na), Value::Bool(false)],
        );
    }
    Ok(rev_id)
}

/// `wp-admin/includes/post.php::wp_autosave_post_revisioned_meta_fields()`.
pub fn wp_autosave_post_revisioned_meta_fields<C: UpgradeDbContext>(
    ctx: &mut C,
    autosave_id: i64,
    posted_data: &PhpArray,
    revisioned_keys: &[String],
) -> Result<(), ModelError> {
    let prefix = ctx.upgrade_prefix().to_owned();
    for mk in revisioned_keys {
        if let Some(raw_v) = posted_data.get(&key(mk)) {
            let new_val = unslash_str(&val_to_string(raw_v));
            let rows = ctx.upgrade_query_rows(&format!(
                "SELECT meta_value FROM `{prefix}postmeta` WHERE post_id = {autosave_id} AND meta_key = {} LIMIT 1",
                sql_quote(mk)
            ))?;
            let existing = rows
                .first()
                .map(|r| row_str(r, "meta_value"))
                .unwrap_or_default();
            if existing != new_val {
                ctx.upgrade_execute(&format!(
                    "DELETE FROM `{prefix}postmeta` WHERE post_id = {autosave_id} AND meta_key = {}",
                    sql_quote(mk)
                ))?;
                if !new_val.is_empty() {
                    ctx.upgrade_execute(&format!(
                        "INSERT INTO `{prefix}postmeta` (post_id, meta_key, meta_value) VALUES ({autosave_id}, {}, {})",
                        sql_quote(mk),
                        sql_quote(&new_val)
                    ))?;
                }
            }
        }
    }
    Ok(())
}

/// `wp-admin/includes/post.php::wp_autosave()`.
pub fn wp_autosave<C: UpgradeDbContext>(
    ctx: &mut C,
    mut post_data: PhpArray,
    current_user_id: i64,
    nonce_valid: bool,
    caps: &PostAdminCaps,
    now: i64,
) -> Result<i64, PostWpError> {
    let post_id = post_data
        .get(&key("post_id"))
        .map(Value::to_int)
        .unwrap_or(0);
    post_data.insert(key("ID"), Value::Int(post_id));
    post_data.insert(key("post_ID"), Value::Int(post_id));

    if !nonce_valid {
        return Err(PostWpError::new("invalid_nonce", "Error while saving."));
    }
    if !caps.can_edit_post {
        return Err(PostWpError::new(
            "edit_posts",
            "Sorry, you are not allowed to edit this item.",
        ));
    }
    let prefix = ctx.upgrade_prefix().to_owned();
    let rows = ctx
        .upgrade_query_rows(&format!(
            "SELECT post_status, post_author, post_type FROM `{prefix}posts` WHERE ID = {post_id} LIMIT 1"
        ))
        .map_err(|e| PostWpError::new("db_error", e.to_string()))?;
    let Some(row) = rows.first() else {
        return Ok(0);
    };
    let post_status = row_str(row, "post_status");
    let post_author = row_i64(row, "post_author");
    let post_type = post_data
        .get(&key("post_type"))
        .map(val_to_string)
        .unwrap_or_else(|| row_str(row, "post_type"));
    post_data.insert(key("post_type"), str_val(&post_type));

    if post_status == "auto-draft" {
        post_data.insert(key("post_status"), str_val("draft"));
    }
    if post_type != "page"
        && let Some(cl) = post_data.get(&key("catslist")).map(val_to_string)
        && !cl.is_empty()
    {
        let mut cats = PhpArray::new();
        for (i, part) in cl.split(',').enumerate() {
            cats.insert(Key::Int(i as i64), str_val(part));
        }
        post_data.insert(key("post_category"), Value::Array(cats));
    }

    let is_locked = wp_check_post_lock(ctx, post_id, current_user_id, now)
        .unwrap_or(None)
        .is_some();
    if !is_locked
        && current_user_id == post_author
        && (post_status == "auto-draft" || post_status == "draft")
    {
        edit_post(ctx, post_data, current_user_id, caps, now)
    } else {
        wp_create_post_autosave(ctx, post_data, current_user_id, caps)
    }
}

/// `wp-admin/includes/post.php::post_preview()`.
#[allow(clippy::too_many_arguments)]
pub fn post_preview<C: UpgradeDbContext>(
    ctx: &mut C,
    post_id: i64,
    mut post_data: PhpArray,
    current_user_id: i64,
    caps: &PostAdminCaps,
    base_preview_link: &str,
    preview_nonce: &str,
    now: i64,
) -> Result<String, PostWpError> {
    post_data.insert(key("post_ID"), Value::Int(post_id));
    post_data.insert(key("ID"), Value::Int(post_id));
    if !caps.can_edit_post {
        return Err(PostWpError::new(
            "edit_post",
            "Sorry, you are not allowed to edit this post.",
        ));
    }
    let prefix = ctx.upgrade_prefix().to_owned();
    let rows = ctx
        .upgrade_query_rows(&format!(
            "SELECT post_status, post_author, post_type FROM `{prefix}posts` WHERE ID = {post_id} LIMIT 1"
        ))
        .map_err(|e| PostWpError::new("db_error", e.to_string()))?;
    let Some(row) = rows.first() else {
        return Err(PostWpError::new(
            "edit_post",
            "Sorry, you are not allowed to edit this post.",
        ));
    };
    let post_status = row_str(row, "post_status");
    let post_author = row_i64(row, "post_author");
    let post_type = row_str(row, "post_type");
    post_data.insert(key("post_type"), str_val(&post_type));

    let is_locked = wp_check_post_lock(ctx, post_id, current_user_id, now)
        .unwrap_or(None)
        .is_some();
    let (is_autosave, saved_id) = if !is_locked
        && current_user_id == post_author
        && (post_status == "draft" || post_status == "auto-draft")
    {
        (
            false,
            edit_post(ctx, post_data.clone(), current_user_id, caps, now)?,
        )
    } else {
        if post_data
            .get(&key("post_status"))
            .map(val_to_string)
            .as_deref()
            == Some("auto-draft")
        {
            post_data.insert(key("post_status"), str_val("draft"));
        }
        (
            true,
            wp_create_post_autosave(ctx, post_data.clone(), current_user_id, caps)?,
        )
    };

    let mut url = base_preview_link.to_owned();
    let sep = |u: &str| if u.contains('?') { '&' } else { '?' };
    if is_autosave && saved_id != 0 {
        url.push(sep(&url));
        url.push_str(&format!(
            "preview_id={post_id}&preview_nonce={preview_nonce}"
        ));
        if let Some(pf) = post_data.get(&key("post_format")).map(val_to_string) {
            let fmt = if pf.is_empty() {
                "standard".to_owned()
            } else {
                sanitize_key_basic(&pf)
            };
            url.push_str(&format!("&post_format={fmt}"));
        }
        if let Some(tid) = post_data.get(&key("_thumbnail_id")) {
            let tid_n = tid.to_int();
            let tid_s = if tid_n <= 0 {
                "-1".to_owned()
            } else {
                tid_n.to_string()
            };
            url.push_str(&format!("&_thumbnail_id={tid_s}"));
        }
    }
    Ok(url)
}

/// `wp-admin/includes/post.php::redirect_post()` — computes redirect URL and
/// applies `redirect_post_location`.
pub fn redirect_post_url<C: UpgradeDbContext>(
    ctx: &mut C,
    post_id: i64,
    post_status: &str,
    post_data: &PhpArray,
    edit_link: &str,
    referer: &str,
) -> String {
    let add_msg = |base: &str, msg: i64| -> String {
        let sep = if base.contains('?') { '&' } else { '?' };
        format!("{base}{sep}message={msg}")
    };
    let location =
        if post_data.get(&key("save")).is_some() || post_data.get(&key("publish")).is_some() {
            let msg = match post_status {
                "pending" => 8,
                "future" => 9,
                "draft" => 10,
                _ => {
                    if post_data.get(&key("publish")).is_some() {
                        6
                    } else {
                        1
                    }
                }
            };
            add_msg(edit_link, msg)
        } else if post_data.get(&key("addmeta")).is_some_and(Value::to_bool) {
            let loc = add_msg(referer, 2);
            let base = loc.split('#').next().unwrap_or(&loc);
            format!("{base}#postcustom")
        } else if post_data
            .get(&key("deletemeta"))
            .is_some_and(Value::to_bool)
        {
            let loc = add_msg(referer, 3);
            let base = loc.split('#').next().unwrap_or(&loc);
            format!("{base}#postcustom")
        } else {
            add_msg(edit_link, 4)
        };

    val_to_string(&apply_filters(
        ctx,
        "redirect_post_location",
        str_val(&location),
        &[Value::Int(post_id)],
    ))
}

/// `wp-admin/includes/post.php::get_block_editor_server_block_settings()`.
///
/// Extracts the 19 editor-relevant fields from each registered block type and
/// renames snake_case PHP properties to camelCase JS keys.
pub fn get_block_editor_server_block_settings(registered: &PhpArray) -> PhpArray {
    const FIELDS_TO_PICK: [(&str, &str); 19] = [
        ("api_version", "apiVersion"),
        ("title", "title"),
        ("description", "description"),
        ("icon", "icon"),
        ("attributes", "attributes"),
        ("provides_context", "providesContext"),
        ("uses_context", "usesContext"),
        ("block_hooks", "blockHooks"),
        ("selectors", "selectors"),
        ("supports", "supports"),
        ("category", "category"),
        ("styles", "styles"),
        ("textdomain", "textdomain"),
        ("parent", "parent"),
        ("ancestor", "ancestor"),
        ("keywords", "keywords"),
        ("example", "example"),
        ("variations", "variations"),
        ("allowed_blocks", "allowedBlocks"),
    ];

    let mut blocks = PhpArray::new();
    for (block_name, block_val) in registered.iter() {
        let props = match block_val {
            Value::Array(a) | Value::Object { properties: a, .. } => a,
            _ => continue,
        };
        let mut picked = PhpArray::new();
        for (src, dst) in FIELDS_TO_PICK {
            if let Some(v) = props.get(&key(src))
                && !matches!(v, Value::Null)
            {
                picked.insert(key(dst), v.clone());
            }
        }
        if picked.iter().next().is_some() {
            blocks.insert(block_name.clone(), Value::Array(picked));
        }
    }
    blocks
}

/// Input for [`the_block_editor_meta_box_post_form_hidden_fields`].
#[derive(Debug, Clone)]
pub struct BlockEditorHiddenFieldsInput {
    pub post_id: i64,
    pub post_type: String,
    pub post_status: String,
    pub user_id: i64,
    pub referer: Option<String>,
    pub update_post_nonce: String,
    pub meta_box_order_nonce: String,
    pub closedpostboxes_nonce: String,
    pub samplepermalink_nonce: String,
    pub classic_action_output: String,
}

/// `wp-admin/includes/post.php::the_block_editor_meta_box_post_form_hidden_fields()`.
///
/// Dispatches `edit_form_after_title`, `edit_form_advanced`, extracts hidden
/// `<input>` tags, emits core hidden fields, and dispatches
/// `block_editor_meta_box_hidden_fields`.
pub fn the_block_editor_meta_box_post_form_hidden_fields<C: UpgradeDbContext>(
    ctx: &mut C,
    input: &BlockEditorHiddenFieldsInput,
    post_val: &Value,
) -> String {
    let mut form_extra = String::new();
    if input.post_status == "auto-draft" {
        form_extra.push_str("<input type='hidden' id='auto_draft' name='auto_draft' value='1' />");
    }
    form_extra.push_str(&format!(
        "<input type='hidden' id='post_ID' name='post_ID' value='{}' />",
        input.post_id
    ));

    let mut out = format!(
        "<input type=\"hidden\" id=\"_wpnonce\" name=\"_wpnonce\" value=\"{}\" />",
        esc_html_basic(&input.update_post_nonce)
    );

    do_action(ctx, "edit_form_after_title", std::slice::from_ref(post_val));
    do_action(ctx, "edit_form_advanced", std::slice::from_ref(post_val));

    // Extract any <input type="hidden" ...> or <input type='hidden' ...> from classic output.
    let mut rest = input.classic_action_output.as_str();
    while let Some(start) = rest.find("<input ") {
        let tail = &rest[start..];
        let Some(end) = tail.find('>') else {
            break;
        };
        let elem = &tail[..=end];
        if elem.contains(" type=\"hidden\" ")
            || elem.contains(" type='hidden' ")
            || elem.contains(" type=\"hidden\"\t")
            || elem.contains(" type='hidden'\t")
        {
            out.push_str(elem);
        }
        rest = &tail[end + 1..];
    }

    let referer_esc = input
        .referer
        .as_deref()
        .filter(|r| !r.is_empty())
        .map(|r| esc_url_display(ctx, r))
        .unwrap_or_default();

    out.push_str(&format!(
        "\t<input type=\"hidden\" id=\"user-id\" name=\"user_ID\" value=\"{}\" />\n\
         \t<input type=\"hidden\" id=\"hiddenaction\" name=\"action\" value=\"editpost\" />\n\
         \t<input type=\"hidden\" id=\"originalaction\" name=\"originalaction\" value=\"editpost\" />\n\
         \t<input type=\"hidden\" id=\"post_type\" name=\"post_type\" value=\"{}\" />\n\
         \t<input type=\"hidden\" id=\"original_post_status\" name=\"original_post_status\" value=\"{}\" />\n\
         \t<input type=\"hidden\" id=\"referredby\" name=\"referredby\" value=\"{referer_esc}\" />\n",
        input.user_id,
        esc_html_basic(&input.post_type),
        esc_html_basic(&input.post_status),
    ));
    out.push_str(&form_extra);
    out.push_str(&format!(
        "<input type=\"hidden\" id=\"meta-box-order-nonce\" name=\"meta-box-order-nonce\" value=\"{}\" />\
         <input type=\"hidden\" id=\"closedpostboxesnonce\" name=\"closedpostboxesnonce\" value=\"{}\" />\
         <input type=\"hidden\" id=\"samplepermalinknonce\" name=\"samplepermalinknonce\" value=\"{}\" />",
        esc_html_basic(&input.meta_box_order_nonce),
        esc_html_basic(&input.closedpostboxes_nonce),
        esc_html_basic(&input.samplepermalink_nonce),
    ));

    do_action(
        ctx,
        "block_editor_meta_box_hidden_fields",
        std::slice::from_ref(post_val),
    );
    out
}

/// Output of [`the_block_editor_meta_boxes`].
#[derive(Debug, Clone)]
pub struct BlockEditorMetaBoxesResult {
    pub html: String,
    pub meta_boxes_per_location: HashMap<String, Vec<(String, String)>>,
}

/// `wp-admin/includes/post.php::the_block_editor_meta_boxes()`.
///
/// Applies `filter_block_editor_meta_boxes`, renders the base/toggle/location
/// forms, and computes `meta_boxes_per_location` (skipping `__back_compat_meta_box`).
pub fn the_block_editor_meta_boxes<C: UpgradeDbContext>(
    ctx: &mut C,
    screen_id: &str,
    wp_meta_boxes: Value,
    hidden_input: &BlockEditorHiddenFieldsInput,
    admin_post_url: &str,
    toggle_cf_nonce: &str,
    post_val: &Value,
) -> BlockEditorMetaBoxesResult {
    let filtered = apply_filters(ctx, "filter_block_editor_meta_boxes", wp_meta_boxes, &[]);
    let locations = ["side", "normal", "advanced"];
    let priorities = ["high", "sorted", "core", "default", "low"];

    let hidden_html =
        the_block_editor_meta_box_post_form_hidden_fields(ctx, hidden_input, post_val);
    let post_url = esc_url_display(ctx, admin_post_url);
    let mut html = format!(
        "\t<form class=\"metabox-base-form\">\n\t{hidden_html}\t</form>\n\
         \t<form id=\"toggle-custom-fields-form\" method=\"post\" action=\"{post_url}\">\n\
         \t\t<input type=\"hidden\" id=\"toggle-custom-fields-nonce\" name=\"toggle-custom-fields-nonce\" value=\"{}\" />\n\
         \t\t<input type=\"hidden\" name=\"action\" value=\"toggle-custom-fields\" />\n\
         \t</form>\n",
        esc_html_basic(toggle_cf_nonce)
    );
    for loc in locations {
        html.push_str(&format!(
            "\t\t<form class=\"metabox-location-{loc}\" onsubmit=\"return false;\">\n\
             \t\t\t<div id=\"poststuff\" class=\"sidebar-open\">\n\
             \t\t\t\t<div id=\"postbox-container-2\" class=\"postbox-container\">\n\
             \t\t\t\t</div>\n\
             \t\t\t</div>\n\
             \t\t</form>\n"
        ));
    }

    let mut per_loc: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for loc in locations {
        let mut entries = Vec::new();
        if let Value::Array(root) = &filtered
            && let Some(Value::Array(scr_map)) = root.get(&key(screen_id))
            && let Some(Value::Array(loc_map)) = scr_map.get(&key(loc))
        {
            for prio in priorities {
                if let Some(Value::Array(p_map)) = loc_map.get(&key(prio)) {
                    for (_, mb) in p_map.iter() {
                        let Value::Array(mb_arr) = mb else {
                            continue;
                        };
                        let title = mb_arr
                            .get(&key("title"))
                            .map(val_to_string)
                            .unwrap_or_default();
                        if title.is_empty() {
                            continue;
                        }
                        if let Some(Value::Array(args)) = mb_arr.get(&key("args"))
                            && args
                                .get(&key("__back_compat_meta_box"))
                                .is_some_and(Value::to_bool)
                        {
                            continue;
                        }
                        let id = mb_arr
                            .get(&key("id"))
                            .map(val_to_string)
                            .unwrap_or_default();
                        entries.push((id, title));
                    }
                }
            }
        }
        per_loc.insert(loc.to_owned(), entries);
    }

    BlockEditorMetaBoxesResult {
        html,
        meta_boxes_per_location: per_loc,
    }
}

/// Applies `default_content`, `default_title`, and `default_excerpt` filters
/// from `wp-admin/includes/post.php::get_default_post_to_edit()`.
pub fn apply_default_post_fields<C: UpgradeDbContext>(
    ctx: &mut C,
    content: &str,
    title: &str,
    excerpt: &str,
    post_val: &Value,
) -> (String, String, String) {
    let c = val_to_string(&apply_filters(
        ctx,
        "default_content",
        str_val(content),
        std::slice::from_ref(post_val),
    ));
    let t = val_to_string(&apply_filters(
        ctx,
        "default_title",
        str_val(title),
        std::slice::from_ref(post_val),
    ));
    let e = val_to_string(&apply_filters(
        ctx,
        "default_excerpt",
        str_val(excerpt),
        std::slice::from_ref(post_val),
    ));
    (c, t, e)
}

/// Applies `upload_per_page` from `wp-admin/includes/post.php::wp_edit_attachments_query_vars()`.
pub fn filter_upload_per_page<C: UpgradeDbContext>(ctx: &mut C, media_per_page: i64) -> i64 {
    apply_filters(ctx, "upload_per_page", Value::Int(media_per_page), &[]).to_int()
}

/// Applies `editable_slug`, `get_sample_permalink`, and `get_sample_permalink_html`
/// from `wp-admin/includes/post.php`.
pub fn apply_sample_permalink_filters<C: UpgradeDbContext>(
    ctx: &mut C,
    permalink: &str,
    post_name: &str,
    post_id: i64,
    new_title: Value,
    new_slug: Value,
    post_val: &Value,
) -> (Value, String) {
    let slug = apply_filters(
        ctx,
        "editable_slug",
        str_val(post_name),
        std::slice::from_ref(post_val),
    );
    let mut pair = PhpArray::new();
    pair.insert(Key::Int(0), str_val(permalink));
    pair.insert(Key::Int(1), slug);
    let sample = apply_filters(
        ctx,
        "get_sample_permalink",
        Value::Array(pair),
        &[
            Value::Int(post_id),
            new_title.clone(),
            new_slug.clone(),
            post_val.clone(),
        ],
    );
    let html = val_to_string(&apply_filters(
        ctx,
        "get_sample_permalink_html",
        str_val("<strong>Permalink:</strong>\n"),
        &[Value::Int(post_id), new_title, new_slug, post_val.clone()],
    ));
    (sample, html)
}

/// Applies `admin_post_thumbnail_size` and `admin_post_thumbnail_html` from
/// `wp-admin/includes/post.php::_wp_post_thumbnail_html()`.
pub fn apply_admin_post_thumbnail_filters<C: UpgradeDbContext>(
    ctx: &mut C,
    size: Value,
    html: &str,
    post_id: i64,
    thumbnail_id: Option<i64>,
    post_val: &Value,
) -> (Value, String) {
    let tid_val = thumbnail_id.map(Value::Int).unwrap_or(Value::Null);
    let filtered_size = apply_filters(
        ctx,
        "admin_post_thumbnail_size",
        size,
        &[tid_val.clone(), post_val.clone()],
    );
    let filtered_html = val_to_string(&apply_filters(
        ctx,
        "admin_post_thumbnail_html",
        str_val(html),
        &[Value::Int(post_id), tid_val],
    ));
    (filtered_size, filtered_html)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_date_validation_checks_leap_years() {
        assert!(is_valid_calendar_date(2024, 2, 29));
        assert!(!is_valid_calendar_date(2026, 2, 29));
        assert!(!is_valid_calendar_date(2026, 4, 31));
        assert!(is_valid_calendar_date(2026, 12, 31));
    }

    #[test]
    fn block_editor_server_settings_maps_camel_case() {
        let mut reg = PhpArray::new();
        let mut b = PhpArray::new();
        b.insert(key("api_version"), Value::Int(3));
        b.insert(key("title"), str_val("Test"));
        b.insert(key("provides_context"), str_val("ctx"));
        b.insert(key("ignored_prop"), str_val("nope"));
        reg.insert(key("core/test"), Value::Array(b));

        let out = get_block_editor_server_block_settings(&reg);
        let Some(Value::Array(t)) = out.get(&key("core/test")) else {
            panic!("missing block");
        };
        assert_eq!(t.get(&key("apiVersion")), Some(&Value::Int(3)));
        assert_eq!(t.get(&key("title")), Some(&str_val("Test")));
        assert_eq!(t.get(&key("providesContext")), Some(&str_val("ctx")));
        assert!(t.get(&key("ignored_prop")).is_none());
    }
}
