//! Legacy admin functions, classes, methods, and hooks from
//! `wp-admin/includes/deprecated.php` (WordPress 7.1.4).

use crate::upgrade_helpers::{UpgradeDbContext, UpgradeRow};
use wprs_hooks::{apply_filters, do_action};
use wprs_model::ModelError;
use wprs_php::{Key, PhpArray, Value};

fn k(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn sv(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn col_str(row: &UpgradeRow, name: &str) -> String {
    row.iter()
        .find(|(c, _)| c.eq_ignore_ascii_case(name))
        .and_then(|(_, v)| v.as_deref())
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .unwrap_or_default()
}

fn col_i64(row: &UpgradeRow, name: &str) -> i64 {
    col_str(row, name).trim().parse::<i64>().unwrap_or(0)
}

fn sql_quote(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() + 2);
    out.push('\'');
    for &b in bytes {
        match b {
            b'\'' => out.push_str("\\'"),
            b'\\' => out.push_str("\\\\"),
            b'\0' => out.push_str("\\0"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            _ => out.push(b as char),
        }
    }
    out.push('\'');
    out
}

fn esc_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#039;")
}

fn esc_like(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn fire_deprecated_function<C: UpgradeDbContext>(
    ctx: &mut C,
    function: &str,
    version: &str,
    replacement: &str,
) {
    do_action(
        ctx,
        "deprecated_function_run",
        &[sv(function), sv(replacement), sv(version)],
    );
}

fn fire_deprecated_class<C: UpgradeDbContext>(
    ctx: &mut C,
    class: &str,
    version: &str,
    replacement: &str,
) {
    do_action(
        ctx,
        "deprecated_class_run",
        &[sv(class), sv(replacement), sv(version)],
    );
}

fn fire_deprecated_constructor<C: UpgradeDbContext>(
    ctx: &mut C,
    class: &str,
    version: &str,
    parent_class: &str,
) {
    do_action(
        ctx,
        "deprecated_constructor_run",
        &[sv(class), sv(version), sv(parent_class)],
    );
}

/// Pure `wp_constrain_dimensions()` arithmetic matching WordPress `media.php`.
pub fn constrain_dimensions(
    current_width: i64,
    current_height: i64,
    max_width: i64,
    max_height: i64,
) -> (i64, i64) {
    if (max_width == 0 && max_height == 0)
        || (current_width <= max_width && current_height <= max_height)
    {
        return (current_width, current_height);
    }
    let width_ratio = if max_width > 0 && current_width > 0 && current_width > max_width {
        (max_width as f64) / (current_width as f64)
    } else {
        1.0
    };
    let height_ratio = if max_height > 0 && current_height > 0 && current_height > max_height {
        (max_height as f64) / (current_height as f64)
    } else {
        1.0
    };
    let mut ratio = width_ratio.min(height_ratio);
    let mut w = ((current_width as f64) * ratio) as i64;
    let mut h = ((current_height as f64) * ratio) as i64;
    // WordPress tries rounding up if the larger ratio fits within max bounds.
    let larger_ratio = width_ratio.max(height_ratio);
    if ((current_width as f64) * larger_ratio) as i64 <= max_width
        && ((current_height as f64) * larger_ratio) as i64 <= max_height
    {
        ratio = larger_ratio;
        w = ((current_width as f64) * ratio) as i64;
        h = ((current_height as f64) * ratio) as i64;
    }
    if w == 0 {
        w = 1;
    }
    if h == 0 {
        h = 1;
    }
    (w, h)
}

// =========================================================================
// 1. Simple wrappers & stubs
// =========================================================================

pub fn tinymce_include<C: UpgradeDbContext>(ctx: &mut C) {
    fire_deprecated_function(ctx, "tinymce_include", "2.1.0", "wp_editor()");
    wp_tiny_mce(ctx, false, false);
}

pub fn documentation_link<C: UpgradeDbContext>(ctx: &mut C) {
    fire_deprecated_function(ctx, "documentation_link", "2.5.0", "");
}

pub fn wp_shrink_dimensions<C: UpgradeDbContext>(
    ctx: &mut C,
    width: i64,
    height: i64,
    wmax: i64,
    hmax: i64,
) -> (i64, i64) {
    fire_deprecated_function(
        ctx,
        "wp_shrink_dimensions",
        "3.0.0",
        "wp_constrain_dimensions()",
    );
    constrain_dimensions(width, height, wmax, hmax)
}

pub fn get_udims<C: UpgradeDbContext>(ctx: &mut C, width: i64, height: i64) -> (i64, i64) {
    fire_deprecated_function(ctx, "get_udims", "3.5.0", "wp_constrain_dimensions()");
    constrain_dimensions(width, height, 128, 96)
}

pub fn dropdown_categories<C: UpgradeDbContext>(
    ctx: &mut C,
    _default_category: i64,
    _category_parent: i64,
    _popular_ids: &[i64],
) -> String {
    fire_deprecated_function(
        ctx,
        "dropdown_categories",
        "2.6.0",
        "wp_category_checklist()",
    );
    String::new()
}

pub fn dropdown_link_categories<C: UpgradeDbContext>(
    ctx: &mut C,
    _default_link_category: i64,
) -> String {
    fire_deprecated_function(
        ctx,
        "dropdown_link_categories",
        "2.6.0",
        "wp_link_category_checklist()",
    );
    String::new()
}

pub fn get_real_file_to_edit<C: UpgradeDbContext>(
    ctx: &mut C,
    wp_content_dir: &str,
    file: &str,
) -> String {
    fire_deprecated_function(ctx, "get_real_file_to_edit", "2.9.0", "");
    format!("{wp_content_dir}{file}")
}

#[derive(Clone, Debug)]
pub struct CatRow {
    pub term_id: i64,
    pub name: String,
    pub parent: i64,
}

pub fn wp_dropdown_cats<C: UpgradeDbContext>(
    ctx: &mut C,
    current_cat: i64,
    current_parent: i64,
    category_parent: i64,
    level: usize,
    categories: Option<&[CatRow]>,
) -> Result<Option<String>, ModelError> {
    fire_deprecated_function(ctx, "wp_dropdown_cats", "3.0.0", "wp_dropdown_categories()");
    let owned_cats: Vec<CatRow>;
    let cats: &[CatRow] = if let Some(c) = categories {
        c
    } else {
        let terms_tbl = ctx.upgrade_table("terms")?;
        let tt_tbl = ctx.upgrade_table("term_taxonomy")?;
        let rows = ctx.upgrade_query_rows(&format!(
            "SELECT t.term_id, t.name, tt.parent \
             FROM {terms_tbl} t INNER JOIN {tt_tbl} tt ON t.term_id = tt.term_id \
             WHERE tt.taxonomy = 'category' ORDER BY t.name ASC"
        ))?;
        owned_cats = rows
            .into_iter()
            .map(|r| CatRow {
                term_id: col_i64(&r, "term_id"),
                name: col_str(&r, "name"),
                parent: col_i64(&r, "parent"),
            })
            .collect();
        &owned_cats
    };
    if cats.is_empty() {
        return Ok(None);
    }
    let mut out = String::new();
    for cat in cats {
        if current_cat != cat.term_id && category_parent == cat.parent {
            let pad = "&#8211; ".repeat(level);
            let name = esc_html(&cat.name);
            out.push_str(&format!("\n\t<option value='{}'", cat.term_id));
            if current_parent == cat.term_id {
                out.push_str(" selected='selected'");
            }
            out.push_str(&format!(">{pad}{name}</option>"));
            if let Some(sub) = wp_dropdown_cats(
                ctx,
                current_cat,
                current_parent,
                cat.term_id,
                level + 1,
                Some(cats),
            )? {
                out.push_str(&sub);
            }
        }
    }
    Ok(Some(out))
}

pub fn add_option_update_handler<C: UpgradeDbContext>(
    ctx: &mut C,
    option_group: &str,
    option_name: &str,
) {
    fire_deprecated_function(
        ctx,
        "add_option_update_handler",
        "3.0.0",
        "register_setting()",
    );
    let _ = (option_group, option_name);
}

pub fn remove_option_update_handler<C: UpgradeDbContext>(
    ctx: &mut C,
    option_group: &str,
    option_name: &str,
) {
    fire_deprecated_function(
        ctx,
        "remove_option_update_handler",
        "3.0.0",
        "unregister_setting()",
    );
    let _ = (option_group, option_name);
}

pub fn codepress_get_lang<C: UpgradeDbContext>(ctx: &mut C, _filename: &str) {
    fire_deprecated_function(ctx, "codepress_get_lang", "3.0.0", "");
}

pub fn codepress_footer_js<C: UpgradeDbContext>(ctx: &mut C) {
    fire_deprecated_function(ctx, "codepress_footer_js", "3.0.0", "");
}

pub fn use_codepress<C: UpgradeDbContext>(ctx: &mut C) {
    fire_deprecated_function(ctx, "use_codepress", "3.0.0", "");
}

// =========================================================================
// 2. Author / user / post queries + WP_User_Search
// =========================================================================

pub fn get_author_user_ids<C: UpgradeDbContext>(ctx: &mut C) -> Result<Vec<String>, ModelError> {
    fire_deprecated_function(ctx, "get_author_user_ids", "3.1.0", "get_users()");
    let prefix = ctx.upgrade_prefix().to_owned();
    let um_tbl = ctx.upgrade_table("usermeta")?;
    let level_key = format!("{prefix}user_level");
    let rows = ctx.upgrade_query_rows(&format!(
        "SELECT user_id FROM {um_tbl} WHERE meta_key = {} AND meta_value != '0'",
        sql_quote(level_key.as_bytes())
    ))?;
    Ok(rows.into_iter().map(|r| col_str(&r, "user_id")).collect())
}

pub fn get_editable_user_ids<C: UpgradeDbContext>(
    ctx: &mut C,
    user_id: i64,
    exclude_zeros: bool,
    can_edit_others: bool,
    can_edit_posts: bool,
) -> Result<Vec<String>, ModelError> {
    fire_deprecated_function(ctx, "get_editable_user_ids", "3.1.0", "get_users()");
    let users_tbl = ctx.upgrade_table("users")?;
    let urows = ctx.upgrade_query_rows(&format!(
        "SELECT ID FROM {users_tbl} WHERE ID = {user_id} LIMIT 1"
    ))?;
    if urows.is_empty() {
        return Ok(Vec::new());
    }
    if !can_edit_others {
        if can_edit_posts || !exclude_zeros {
            return Ok(vec![user_id.to_string()]);
        }
        return Ok(Vec::new());
    }
    let prefix = ctx.upgrade_prefix().to_owned();
    let um_tbl = ctx.upgrade_table("usermeta")?;
    let level_key = format!("{prefix}user_level");
    let mut sql = format!(
        "SELECT user_id FROM {um_tbl} WHERE meta_key = {}",
        sql_quote(level_key.as_bytes())
    );
    if exclude_zeros {
        sql.push_str(" AND meta_value != '0'");
    }
    let rows = ctx.upgrade_query_rows(&sql)?;
    Ok(rows.into_iter().map(|r| col_str(&r, "user_id")).collect())
}

pub fn get_editable_authors<C: UpgradeDbContext>(
    ctx: &mut C,
    user_id: i64,
    can_edit_others: bool,
    can_edit_posts: bool,
) -> Result<Value, ModelError> {
    fire_deprecated_function(ctx, "get_editable_authors", "3.1.0", "get_users()");
    let editable = get_editable_user_ids(ctx, user_id, true, can_edit_others, can_edit_posts)?;
    if editable.is_empty() {
        return Ok(Value::Bool(false));
    }
    let users_tbl = ctx.upgrade_table("users")?;
    let in_list = editable.join(",");
    let rows = ctx.upgrade_query_rows(&format!(
        "SELECT ID, user_login, display_name FROM {users_tbl} WHERE ID IN ({in_list}) ORDER BY display_name"
    ))?;
    let mut out = PhpArray::new();
    for (idx, r) in rows.iter().enumerate() {
        let mut obj = PhpArray::new();
        obj.insert(k("ID"), sv(&col_str(r, "ID")));
        obj.insert(k("user_login"), sv(&col_str(r, "user_login")));
        obj.insert(k("display_name"), sv(&col_str(r, "display_name")));
        out.insert(Key::Int(idx as i64), Value::Array(obj));
    }
    Ok(apply_filters(
        ctx,
        "get_editable_authors",
        Value::Array(out),
        &[],
    ))
}

pub fn get_nonauthor_user_ids<C: UpgradeDbContext>(ctx: &mut C) -> Result<Vec<String>, ModelError> {
    fire_deprecated_function(ctx, "get_nonauthor_user_ids", "3.1.0", "get_users()");
    let prefix = ctx.upgrade_prefix().to_owned();
    let um_tbl = ctx.upgrade_table("usermeta")?;
    let level_key = format!("{prefix}user_level");
    let rows = ctx.upgrade_query_rows(&format!(
        "SELECT user_id FROM {um_tbl} WHERE meta_key = {} AND meta_value = '0'",
        sql_quote(level_key.as_bytes())
    ))?;
    Ok(rows.into_iter().map(|r| col_str(&r, "user_id")).collect())
}

/// `wp-admin/includes/deprecated.php::WP_User_Search`.
#[derive(Debug, Default)]
pub struct WpUserSearch {
    pub results: Vec<String>,
    pub search_term: String,
    pub page: i64,
    pub role: String,
    pub raw_page: Option<i64>,
    pub users_per_page: i64,
    pub first_user: i64,
    pub query_limit: String,
    pub query_orderby: String,
    pub query_from: String,
    pub query_where: String,
    pub total_users_for_query: i64,
    pub too_many_total_users: bool,
    pub search_error_code: Option<String>,
    pub paging_text: String,
}

impl WpUserSearch {
    /// `WP_User_Search::__construct()`.
    pub fn new<C: UpgradeDbContext>(
        ctx: &mut C,
        search_term: &str,
        page: Option<i64>,
        role: &str,
    ) -> Result<Self, ModelError> {
        fire_deprecated_class(ctx, "WP_User_Search", "3.1.0", "WP_User_Query");
        let mut s = Self {
            search_term: search_term.to_owned(),
            raw_page: page,
            page: page.unwrap_or(1),
            role: role.to_owned(),
            users_per_page: 50,
            ..Default::default()
        };
        s.prepare_query(ctx)?;
        s.query(ctx)?;
        s.do_paging();
        Ok(s)
    }

    /// `WP_User_Search::WP_User_Search()` (PHP4 constructor).
    pub fn php4_constructor<C: UpgradeDbContext>(
        ctx: &mut C,
        search_term: &str,
        page: Option<i64>,
        role: &str,
    ) -> Result<Self, ModelError> {
        fire_deprecated_constructor(ctx, "WP_User_Search", "3.1.0", "WP_User_Search");
        Self::new(ctx, search_term, page, role)
    }

    /// `WP_User_Search::prepare_query()`.
    pub fn prepare_query<C: UpgradeDbContext>(&mut self, ctx: &mut C) -> Result<(), ModelError> {
        let prefix = ctx.upgrade_prefix().to_owned();
        let users_tbl = ctx.upgrade_table("users")?;
        let um_tbl = ctx.upgrade_table("usermeta")?;

        self.first_user = (self.page - 1) * self.users_per_page;
        self.query_limit = format!(" LIMIT {}, {}", self.first_user, self.users_per_page);
        self.query_orderby = " ORDER BY user_login".to_owned();

        let mut search_sql = String::new();
        if !self.search_term.is_empty() {
            let pat = format!("%{}%", esc_like(&self.search_term));
            let quoted = sql_quote(pat.as_bytes());
            let clauses: Vec<String> = [
                "user_login",
                "user_nicename",
                "user_email",
                "user_url",
                "display_name",
            ]
            .iter()
            .map(|col| format!("{col} LIKE {quoted}"))
            .collect();
            search_sql = format!("AND ({})", clauses.join(" OR "));
        }

        self.query_from = format!(" FROM {users_tbl}");
        self.query_where = format!(" WHERE 1=1 {search_sql}");

        if !self.role.is_empty() {
            let role_pat = format!("%{}%", self.role);
            self.query_from.push_str(&format!(
                " INNER JOIN {um_tbl} ON {users_tbl}.ID = {um_tbl}.user_id"
            ));
            self.query_where.push_str(&format!(
                " AND {um_tbl}.meta_key = '{prefix}capabilities' AND {um_tbl}.meta_value LIKE {}",
                sql_quote(role_pat.as_bytes())
            ));
        }

        do_action(ctx, "pre_user_search", &[sv(&self.search_term)]);
        Ok(())
    }

    /// `WP_User_Search::query()`.
    pub fn query<C: UpgradeDbContext>(&mut self, ctx: &mut C) -> Result<(), ModelError> {
        let users_tbl = ctx.upgrade_table("users")?;
        let rows = ctx.upgrade_query_rows(&format!(
            "SELECT DISTINCT({users_tbl}.ID) AS ID{}{}{}{}",
            self.query_from, self.query_where, self.query_orderby, self.query_limit
        ))?;
        self.results = rows.into_iter().map(|r| col_str(&r, "ID")).collect();
        if !self.results.is_empty() {
            let cnt_rows = ctx.upgrade_query_rows(&format!(
                "SELECT COUNT(DISTINCT({users_tbl}.ID)) AS c{}{}",
                self.query_from, self.query_where
            ))?;
            self.total_users_for_query = cnt_rows.first().map(|r| col_i64(r, "c")).unwrap_or(0);
            self.search_error_code = None;
        } else {
            self.search_error_code = Some("no_matching_users_found".into());
        }
        Ok(())
    }

    /// `WP_User_Search::prepare_vars_for_template_usage()`.
    pub fn prepare_vars_for_template_usage(&mut self) {}

    /// `WP_User_Search::do_paging()`.
    pub fn do_paging(&mut self) {
        if self.total_users_for_query > self.users_per_page {
            let start = (self.page - 1) * self.users_per_page + 1;
            let end = (self.page * self.users_per_page).min(self.total_users_for_query);
            self.paging_text = format!(
                "<span class=\"displaying-num\">Displaying {start}&#8211;{end} of {}</span>",
                self.total_users_for_query
            );
        } else {
            self.paging_text.clear();
        }
    }

    /// `WP_User_Search::get_results()`.
    pub fn get_results(&self) -> &[String] {
        &self.results
    }

    /// `WP_User_Search::page_links()`.
    pub fn page_links(&self) -> &str {
        &self.paging_text
    }

    /// `WP_User_Search::results_are_paged()`.
    pub fn results_are_paged(&self) -> bool {
        !self.paging_text.is_empty()
    }

    /// `WP_User_Search::is_search()`.
    pub fn is_search(&self) -> bool {
        !self.search_term.is_empty()
    }
}

pub fn get_others_unpublished_posts<C: UpgradeDbContext>(
    ctx: &mut C,
    user_id: i64,
    post_status_type: &str,
    can_edit_others: bool,
    can_edit_posts: bool,
) -> Result<Value, ModelError> {
    fire_deprecated_function(ctx, "get_others_unpublished_posts", "3.1.0", "");
    let editable = get_editable_user_ids(ctx, user_id, true, can_edit_others, can_edit_posts)?;
    let type_sql = if matches!(post_status_type, "draft" | "pending") {
        format!(" post_status = '{post_status_type}' ")
    } else {
        " ( post_status = 'draft' OR post_status = 'pending' ) ".to_owned()
    };
    let dir = if post_status_type == "pending" {
        "ASC"
    } else {
        "DESC"
    };
    let val = if editable.is_empty() {
        sv("")
    } else {
        let posts_tbl = ctx.upgrade_table("posts")?;
        let in_list = editable.join(",");
        let rows = ctx.upgrade_query_rows(&format!(
            "SELECT ID, post_title, post_author FROM {posts_tbl} \
             WHERE post_type = 'post' AND {type_sql} AND post_author IN ({in_list}) AND post_author != {user_id} \
             ORDER BY post_modified {dir}"
        ))?;
        let mut arr = PhpArray::new();
        for (idx, r) in rows.iter().enumerate() {
            let mut item = PhpArray::new();
            item.insert(k("ID"), sv(&col_str(r, "ID")));
            item.insert(k("post_title"), sv(&col_str(r, "post_title")));
            item.insert(k("post_author"), sv(&col_str(r, "post_author")));
            arr.insert(Key::Int(idx as i64), Value::Array(item));
        }
        Value::Array(arr)
    };
    Ok(apply_filters(ctx, "get_others_drafts", val, &[]))
}

pub fn get_others_drafts<C: UpgradeDbContext>(
    ctx: &mut C,
    user_id: i64,
    can_edit_others: bool,
    can_edit_posts: bool,
) -> Result<Value, ModelError> {
    fire_deprecated_function(ctx, "get_others_drafts", "3.1.0", "");
    get_others_unpublished_posts(ctx, user_id, "draft", can_edit_others, can_edit_posts)
}

pub fn get_others_pending<C: UpgradeDbContext>(
    ctx: &mut C,
    user_id: i64,
    can_edit_others: bool,
    can_edit_posts: bool,
) -> Result<Value, ModelError> {
    fire_deprecated_function(ctx, "get_others_pending", "3.1.0", "");
    get_others_unpublished_posts(ctx, user_id, "pending", can_edit_others, can_edit_posts)
}

// =========================================================================
// 3. Editor / Screen / Media / Theme / Upgrader / Dashboard / Menu wrappers
// =========================================================================

pub fn wp_dashboard_quick_press_output<C: UpgradeDbContext>(ctx: &mut C) -> String {
    fire_deprecated_function(
        ctx,
        "wp_dashboard_quick_press_output",
        "3.2.0",
        "wp_dashboard_quick_press()",
    );
    String::new()
}

pub fn wp_tiny_mce<C: UpgradeDbContext>(ctx: &mut C, _teeny: bool, _settings: bool) {
    fire_deprecated_function(ctx, "wp_tiny_mce", "3.3.0", "wp_editor()");
}

pub fn wp_preload_dialogs<C: UpgradeDbContext>(ctx: &mut C) {
    fire_deprecated_function(ctx, "wp_preload_dialogs", "3.3.0", "wp_editor()");
}

pub fn wp_print_editor_js<C: UpgradeDbContext>(ctx: &mut C) {
    fire_deprecated_function(ctx, "wp_print_editor_js", "3.3.0", "wp_editor()");
}

pub fn wp_quicktags<C: UpgradeDbContext>(ctx: &mut C) {
    fire_deprecated_function(ctx, "wp_quicktags", "3.3.0", "wp_editor()");
}

pub fn screen_layout<C: UpgradeDbContext>(ctx: &mut C, has_screen: bool) -> String {
    fire_deprecated_function(
        ctx,
        "screen_layout",
        "3.3.0",
        "$current_screen->render_screen_layout()",
    );
    let _ = has_screen;
    String::new()
}

pub fn screen_options<C: UpgradeDbContext>(ctx: &mut C, has_screen: bool) -> String {
    fire_deprecated_function(
        ctx,
        "screen_options",
        "3.3.0",
        "$current_screen->render_per_page_options()",
    );
    let _ = has_screen;
    String::new()
}

pub fn screen_meta<C: UpgradeDbContext>(_ctx: &mut C) -> String {
    String::new()
}

pub fn favorite_actions<C: UpgradeDbContext>(ctx: &mut C) {
    fire_deprecated_function(ctx, "favorite_actions", "3.2.0", "WP_Admin_Bar");
}

pub fn media_upload_image<C: UpgradeDbContext>(ctx: &mut C) -> Value {
    fire_deprecated_function(
        ctx,
        "media_upload_image",
        "3.3.0",
        "wp_media_upload_handler()",
    );
    Value::Null
}

pub fn media_upload_audio<C: UpgradeDbContext>(ctx: &mut C) -> Value {
    fire_deprecated_function(
        ctx,
        "media_upload_audio",
        "3.3.0",
        "wp_media_upload_handler()",
    );
    Value::Null
}

pub fn media_upload_video<C: UpgradeDbContext>(ctx: &mut C) -> Value {
    fire_deprecated_function(
        ctx,
        "media_upload_video",
        "3.3.0",
        "wp_media_upload_handler()",
    );
    Value::Null
}

pub fn media_upload_file<C: UpgradeDbContext>(ctx: &mut C) -> Value {
    fire_deprecated_function(
        ctx,
        "media_upload_file",
        "3.3.0",
        "wp_media_upload_handler()",
    );
    Value::Null
}

fn type_url_form_common(kind: &str) -> String {
    format!("<table class=\"describe\"><tbody data-type=\"{kind}\"></tbody></table>")
}

pub fn type_url_form_image<C: UpgradeDbContext>(ctx: &mut C) -> String {
    fire_deprecated_function(
        ctx,
        "type_url_form_image",
        "3.3.0",
        "wp_media_insert_url_form('image')",
    );
    type_url_form_common("image")
}

pub fn type_url_form_audio<C: UpgradeDbContext>(ctx: &mut C) -> String {
    fire_deprecated_function(
        ctx,
        "type_url_form_audio",
        "3.3.0",
        "wp_media_insert_url_form('audio')",
    );
    type_url_form_common("audio")
}

pub fn type_url_form_video<C: UpgradeDbContext>(ctx: &mut C) -> String {
    fire_deprecated_function(
        ctx,
        "type_url_form_video",
        "3.3.0",
        "wp_media_insert_url_form('video')",
    );
    type_url_form_common("video")
}

pub fn type_url_form_file<C: UpgradeDbContext>(ctx: &mut C) -> String {
    fire_deprecated_function(
        ctx,
        "type_url_form_file",
        "3.3.0",
        "wp_media_insert_url_form('file')",
    );
    type_url_form_common("file")
}

pub fn add_contextual_help<C: UpgradeDbContext>(ctx: &mut C, _screen: &str, _help: &str) {
    fire_deprecated_function(
        ctx,
        "add_contextual_help",
        "3.3.0",
        "get_current_screen()->add_help_tab()",
    );
}

pub fn get_allowed_themes<C: UpgradeDbContext>(
    ctx: &mut C,
    installed_names: &[String],
) -> PhpArray {
    fire_deprecated_function(
        ctx,
        "get_allowed_themes",
        "3.4.0",
        "wp_get_themes( array( 'allowed' => true ) )",
    );
    let mut out = PhpArray::new();
    for name in installed_names {
        out.insert(k(name), sv(name));
    }
    out
}

pub fn get_broken_themes<C: UpgradeDbContext>(ctx: &mut C) -> PhpArray {
    fire_deprecated_function(
        ctx,
        "get_broken_themes",
        "3.4.0",
        "wp_get_themes( array( 'errors' => true )",
    );
    PhpArray::new()
}

pub fn current_theme_info<C: UpgradeDbContext>(ctx: &mut C) -> Result<String, ModelError> {
    fire_deprecated_function(ctx, "current_theme_info", "3.4.0", "wp_get_theme()");
    let sheet =
        String::from_utf8_lossy(&wprs_options::get(ctx, "stylesheet", None)?.to_string_bytes())
            .into_owned();
    Ok(sheet)
}

pub fn _insert_into_post_button<C: UpgradeDbContext>(ctx: &mut C, _type: &str) {
    fire_deprecated_function(ctx, "_insert_into_post_button", "3.5.0", "");
}

pub fn _media_button<C: UpgradeDbContext>(
    ctx: &mut C,
    _title: &str,
    _icon: &str,
    _type: &str,
    _id: &str,
) {
    fire_deprecated_function(ctx, "_media_button", "3.5.0", "");
}

pub fn get_post_to_edit<C: UpgradeDbContext>(
    ctx: &mut C,
    id: i64,
) -> Result<Option<PhpArray>, ModelError> {
    fire_deprecated_function(ctx, "get_post_to_edit", "3.5.0", "get_post()");
    let posts_tbl = ctx.upgrade_table("posts")?;
    let rows = ctx.upgrade_query_rows(&format!(
        "SELECT ID, post_title, post_type, post_status FROM {posts_tbl} WHERE ID = {id} LIMIT 1"
    ))?;
    let Some(r) = rows.first() else {
        return Ok(None);
    };
    let mut p = PhpArray::new();
    p.insert(k("ID"), Value::Int(col_i64(r, "ID")));
    p.insert(k("post_title"), sv(&col_str(r, "post_title")));
    p.insert(k("post_type"), sv(&col_str(r, "post_type")));
    p.insert(k("post_status"), sv(&col_str(r, "post_status")));
    Ok(Some(p))
}

pub fn get_default_page_to_edit<C: UpgradeDbContext>(ctx: &mut C) -> PhpArray {
    fire_deprecated_function(
        ctx,
        "get_default_page_to_edit",
        "3.5.0",
        "get_default_post_to_edit( 'page' )",
    );
    let mut page = PhpArray::new();
    page.insert(k("ID"), Value::Int(0));
    page.insert(k("post_type"), sv("page"));
    page.insert(k("post_status"), sv("auto-draft"));
    page
}

pub fn wp_create_thumbnail<C: UpgradeDbContext>(ctx: &mut C, file: &str, _max_side: i64) -> Value {
    fire_deprecated_function(ctx, "wp_create_thumbnail", "3.5.0", "image_resize()");
    apply_filters(ctx, "wp_create_thumbnail", sv(file), &[])
}

pub fn wp_nav_menu_locations_meta_box<C: UpgradeDbContext>(ctx: &mut C) {
    fire_deprecated_function(ctx, "wp_nav_menu_locations_meta_box", "3.6.0", "");
}

pub fn wp_update_core<C: UpgradeDbContext>(ctx: &mut C, _current: &Value) -> Value {
    fire_deprecated_function(ctx, "wp_update_core", "3.7.0", "new Core_Upgrader();");
    Value::Bool(false)
}

pub fn wp_update_plugin<C: UpgradeDbContext>(ctx: &mut C, _plugin: &str) -> Value {
    fire_deprecated_function(ctx, "wp_update_plugin", "3.7.0", "new Plugin_Upgrader();");
    Value::Bool(false)
}

pub fn wp_update_theme<C: UpgradeDbContext>(ctx: &mut C, _theme: &str) -> Value {
    fire_deprecated_function(ctx, "wp_update_theme", "3.7.0", "new Theme_Upgrader();");
    Value::Bool(false)
}

pub fn the_attachment_links<C: UpgradeDbContext>(ctx: &mut C, _id: Option<i64>) {
    fire_deprecated_function(ctx, "the_attachment_links", "3.7.0", "");
}

pub fn get_screen_icon<C: UpgradeDbContext>(ctx: &mut C) -> String {
    fire_deprecated_function(ctx, "get_screen_icon", "3.8.0", "");
    "<!-- Screen icons are no longer used as of WordPress 3.8. -->".to_owned()
}

pub fn screen_icon<C: UpgradeDbContext>(ctx: &mut C) -> String {
    fire_deprecated_function(ctx, "screen_icon", "3.8.0", "");
    get_screen_icon(ctx)
}

pub fn wp_dashboard_incoming_links_output() {}
pub fn wp_dashboard_secondary_output() {}
pub fn wp_dashboard_incoming_links() {}
pub fn wp_dashboard_incoming_links_control() {}
pub fn wp_dashboard_plugins() {}
pub fn wp_dashboard_primary_control() {}
pub fn wp_dashboard_recent_comments_control() {}
pub fn wp_dashboard_secondary() {}
pub fn wp_dashboard_secondary_control() {}

pub fn wp_dashboard_plugins_output<C: UpgradeDbContext>(ctx: &mut C, _rss: &str) -> String {
    fire_deprecated_function(ctx, "wp_dashboard_plugins_output", "4.8.0", "");
    "<ul></ul>".to_owned()
}

pub fn _relocate_children<C: UpgradeDbContext>(ctx: &mut C, _old_id: i64, _new_id: i64) {
    fire_deprecated_function(ctx, "_relocate_children", "3.9.0", "");
}

pub fn add_object_page<C: UpgradeDbContext>(
    ctx: &mut C,
    _page_title: &str,
    _menu_title: &str,
    _capability: &str,
    menu_slug: &str,
) -> String {
    fire_deprecated_function(ctx, "add_object_page", "4.5.0", "add_menu_page()");
    format!("toplevel_page_{menu_slug}")
}

pub fn add_utility_page<C: UpgradeDbContext>(
    ctx: &mut C,
    _page_title: &str,
    _menu_title: &str,
    _capability: &str,
    menu_slug: &str,
) -> String {
    fire_deprecated_function(ctx, "add_utility_page", "4.5.0", "add_menu_page()");
    format!("toplevel_page_{menu_slug}")
}

pub fn post_form_autocomplete_off<C: UpgradeDbContext>(
    ctx: &mut C,
    is_safari: bool,
    is_chrome: bool,
) -> &'static str {
    fire_deprecated_function(ctx, "post_form_autocomplete_off", "4.6.0", "");
    if is_safari || is_chrome {
        " autocomplete=\"off\""
    } else {
        ""
    }
}

pub fn options_permalink_add_js() -> &'static str {
    "\t<script>\n\t\tjQuery( function() {\n\t\t\tjQuery('.permalink-structure input:radio').change(function() {\n\t\t\t\tif ( 'custom' == this.value )\n\t\t\t\t\treturn;\n\t\t\t\tjQuery('#permalink_structure').val( this.value );\n\t\t\t});\n\t\t\tjQuery( '#permalink_structure' ).on( 'click input', function() {\n\t\t\t\tjQuery( '#custom_selection' ).prop( 'checked', true );\n\t\t\t});\n\t\t} );\n\t</script>\n"
}

/// `WP_Privacy_Data_Export_Requests_Table` (deprecated alias for `WP_Privacy_Data_Export_Requests_List_Table`).
#[derive(Debug, Clone)]
pub struct WpPrivacyDataExportRequestsTable {
    pub screen: String,
}

impl WpPrivacyDataExportRequestsTable {
    pub fn new<C: UpgradeDbContext>(ctx: &mut C, screen: Option<&str>) -> Self {
        fire_deprecated_function(
            ctx,
            "WP_Privacy_Data_Export_Requests_Table",
            "5.3.0",
            "WP_Privacy_Data_Export_Requests_List_Table",
        );
        let resolved = match screen {
            None | Some("export_personal_data") => "export-personal-data".to_owned(),
            Some(s) => s.to_owned(),
        };
        Self { screen: resolved }
    }
}

/// `WP_Privacy_Data_Removal_Requests_Table` (deprecated alias for `WP_Privacy_Data_Removal_Requests_List_Table`).
#[derive(Debug, Clone)]
pub struct WpPrivacyDataRemovalRequestsTable {
    pub screen: String,
}

impl WpPrivacyDataRemovalRequestsTable {
    pub fn new<C: UpgradeDbContext>(ctx: &mut C, screen: Option<&str>) -> Self {
        fire_deprecated_function(
            ctx,
            "WP_Privacy_Data_Removal_Requests_Table",
            "5.3.0",
            "WP_Privacy_Data_Removal_Requests_List_Table",
        );
        let resolved = match screen {
            None | Some("remove_personal_data") => "erase-personal-data".to_owned(),
            Some(s) => s.to_owned(),
        };
        Self { screen: resolved }
    }
}

pub fn _wp_privacy_requests_screen_options<C: UpgradeDbContext>(ctx: &mut C) {
    fire_deprecated_function(ctx, "_wp_privacy_requests_screen_options", "5.3.0", "");
}

pub fn image_attachment_fields_to_save<C: UpgradeDbContext>(
    ctx: &mut C,
    post: Value,
    _attachment: &Value,
) -> Value {
    fire_deprecated_function(ctx, "image_attachment_fields_to_save", "6.0.0", "");
    post
}

pub fn delete_users_add_js<C: UpgradeDbContext>(ctx: &mut C) {
    fire_deprecated_function(ctx, "delete_users_add_js", "7.1.0", "");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constrain_dimensions_scales_proportionally() {
        assert_eq!(constrain_dimensions(640, 480, 128, 96), (128, 96));
        assert_eq!(constrain_dimensions(800, 400, 128, 96), (128, 64));
        assert_eq!(constrain_dimensions(50, 50, 128, 96), (50, 50));
    }
}
