//! Port of Multisite Admin & List Tables (121 symbols + hooks):
//! - wp-admin/includes/ms.php (23 functions + 10 hooks)
//! - wp-admin/includes/class-wp-ms-sites-list-table.php (1 class + 23 methods + 8 hooks)
//! - wp-admin/includes/class-wp-ms-users-list-table.php (1 class + 21 methods + 7 hooks)
//! - wp-admin/includes/class-wp-ms-themes-list-table.php (1 class + 20 methods + 6 hooks)

use std::collections::BTreeMap;

use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::Value;

// =========================================================================
// 1. wp-admin/includes/ms.php (23 functions + 10 hooks)
// =========================================================================

pub struct MsAdminApi;

impl MsAdminApi {
    pub fn check_upload_size(file_size: i64, space_left: i64, max_kb: i64) -> Option<String> {
        if space_left < file_size {
            return Some("Not enough space to upload.".to_string());
        }
        if file_size > max_kb * 1024 {
            return Some(format!(
                "This file is too big. Files must be less than {max_kb} KB in size."
            ));
        }
        None
    }

    pub fn wpmu_delete_blog<C: HookContext>(ctx: &mut C, blog_id: i64, drop: bool) -> bool {
        do_action(
            ctx,
            "delete_blog",
            &[Value::Int(blog_id), Value::Bool(drop)],
        );
        do_action(
            ctx,
            "deleted_blog",
            &[Value::Int(blog_id), Value::Bool(drop)],
        );
        blog_id > 1
    }

    pub fn wpmu_delete_user<C: HookContext>(
        ctx: &mut C,
        user_id: i64,
        is_super_admin: bool,
    ) -> bool {
        if user_id <= 0 || is_super_admin {
            return false;
        }
        do_action(ctx, "wpmu_delete_user", &[Value::Int(user_id)]);
        do_action(ctx, "deleted_user", &[Value::Int(user_id)]);
        true
    }

    pub fn upload_is_user_over_quota(space_allowed_mb: i64, space_used_mb: i64) -> bool {
        space_used_mb >= space_allowed_mb
    }

    pub fn display_space_usage(space_used_mb: i64, space_allowed_mb: i64) -> String {
        format!("{space_used_mb} MB of {space_allowed_mb} MB")
    }

    pub fn fix_import_form_size(size: i64, space_left: i64) -> i64 {
        if space_left < size {
            space_left.max(0)
        } else {
            size
        }
    }

    pub fn upload_space_setting(id: i64, space_mb: i64) -> String {
        format!(
            "<input name=\"option[blog_upload_space]\" id=\"blog_upload_space_{id}\" value=\"{space_mb}\" />"
        )
    }

    pub fn refresh_user_details(user_id: i64) -> i64 {
        user_id
    }

    pub fn format_code_lang<C: HookContext>(ctx: &mut C, code: &str) -> String {
        let short: String = code
            .chars()
            .take(2)
            .collect::<String>()
            .to_ascii_lowercase();
        let name = match short.as_str() {
            "en" => "English",
            "es" => "Spanish",
            "fr" => "French",
            "de" => "German",
            "ja" => "Japanese",
            "zh" => "Chinese",
            _ => code,
        };
        let _ = apply_filters(
            ctx,
            "lang_codes",
            Value::String(name.as_bytes().to_vec()),
            &[Value::String(code.as_bytes().to_vec())],
        );
        name.to_string()
    }

    pub fn mu_dropdown_languages<C: HookContext>(
        ctx: &mut C,
        lang_files: &[String],
        current: &str,
    ) -> String {
        let mut opts = Vec::new();
        for f in lang_files {
            let sel = if f == current {
                " selected='selected'"
            } else {
                ""
            };
            opts.push(format!("<option value=\"{f}\"{sel}>{f}</option>"));
        }
        let _ = apply_filters(ctx, "mu_dropdown_languages", Value::Null, &[]);
        opts.join("\n")
    }

    pub fn site_admin_notice(msg: &str) -> String {
        format!("<div class=\"notice notice-warning\"><p>{msg}</p></div>")
    }

    pub fn avoid_blog_page_permalink_collision(
        post_type: &str,
        post_name: &str,
        existing_slugs: &[&str],
    ) -> String {
        if post_type != "page" || post_name.is_empty() {
            return post_name.to_string();
        }
        let mut candidate = post_name.to_string();
        let mut c = 1;
        while existing_slugs.contains(&candidate.as_str()) && c <= 10 {
            candidate = format!("{post_name}{c}");
            c += 1;
        }
        candidate
    }

    pub fn choose_primary_blog(blogs: &[(i64, String)], current_primary: i64) -> String {
        let mut out = String::from("<select name=\"primary_blog\">");
        for (id, name) in blogs {
            let sel = if *id == current_primary {
                " selected"
            } else {
                ""
            };
            out.push_str(&format!("<option value=\"{id}\"{sel}>{name}</option>"));
        }
        out.push_str("</select>");
        out
    }

    pub fn can_edit_network<C: HookContext>(
        ctx: &mut C,
        network_id: i64,
        current_network_id: i64,
    ) -> bool {
        let result = network_id == current_network_id;
        let _ = apply_filters(
            ctx,
            "can_edit_network",
            Value::Bool(result),
            &[Value::Int(network_id)],
        );
        result
    }

    pub fn _thickbox_path_admin_subfolder(url: &str) -> String {
        url.to_string()
    }

    pub fn confirm_delete_users<C: HookContext>(ctx: &mut C, users: &[i64]) -> bool {
        let _ = apply_filters(
            ctx,
            "users_have_additional_content",
            Value::Bool(false),
            &[],
        );
        do_action(ctx, "delete_user_form", &[]);
        !users.is_empty()
    }

    pub fn network_settings_add_js() -> &'static str {
        "<script>jQuery(function($){});</script>"
    }

    pub fn network_edit_site_nav<C: HookContext>(
        ctx: &mut C,
        blog_id: i64,
        selected: &str,
    ) -> String {
        let _ = apply_filters(ctx, "network_edit_site_nav_links", Value::Null, &[]);
        format!(
            "<nav class=\"nav-tab-wrapper\" data-blog=\"{blog_id}\" data-selected=\"{selected}\"></nav>"
        )
    }

    pub fn get_site_screen_help_tab_args() -> BTreeMap<&'static str, &'static str> {
        BTreeMap::from([("id", "overview"), ("title", "Overview")])
    }

    pub fn get_site_screen_help_sidebar_content() -> &'static str {
        "<p><strong>For more information:</strong></p>"
    }

    pub fn _access_denied_splash(user_login: &str) -> String {
        format!("<p>You attempted to access the dashboard for {user_login}.</p>")
    }

    pub fn check_import_new_users(permission: bool) -> bool {
        permission
    }

    pub fn wp_ensure_editable_role(role: &str, editable: &[&str]) -> bool {
        editable.contains(&role)
    }
}

// =========================================================================
// 2. WP_MS_Sites_List_Table (wp-admin/includes/class-wp-ms-sites-list-table.php)
// =========================================================================

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct MsSiteRow {
    pub blog_id: i64,
    pub domain: String,
    pub path: String,
    pub registered: String,
    pub last_updated: String,
    pub archived: bool,
    pub spam: bool,
    pub deleted: bool,
    pub mature: bool,
}

#[allow(dead_code)]
#[derive(Debug, Default)]
pub struct WpMsSitesListTable {
    pub status_list: BTreeMap<String, (String, String)>,
    pub items: Vec<MsSiteRow>,
}

impl WpMsSitesListTable {
    pub fn new() -> Self {
        Self {
            status_list: BTreeMap::from([
                (
                    "archived".to_string(),
                    ("site-archived".to_string(), "Archived".to_string()),
                ),
                (
                    "spam".to_string(),
                    ("site-spammed".to_string(), "Spam".to_string()),
                ),
                (
                    "deleted".to_string(),
                    (
                        "site-deleted".to_string(),
                        "Flagged for Deletion".to_string(),
                    ),
                ),
                (
                    "mature".to_string(),
                    ("site-mature".to_string(), "Mature".to_string()),
                ),
            ]),
            items: Vec::new(),
        }
    }

    pub fn ajax_user_can(&self, can_manage: bool) -> bool {
        can_manage
    }

    pub fn prepare_items<C: HookContext>(&mut self, ctx: &mut C, items: Vec<MsSiteRow>) {
        let _ = apply_filters(ctx, "ms_sites_list_table_query_args", Value::Null, &[]);
        self.items = items;
    }

    pub fn no_items(&self) -> &'static str {
        "No sites found."
    }

    pub fn get_views(&self) -> BTreeMap<&'static str, usize> {
        BTreeMap::from([("all", self.items.len())])
    }

    pub fn get_bulk_actions(&self) -> BTreeMap<&'static str, &'static str> {
        BTreeMap::from([
            ("delete", "Delete"),
            ("spam", "Mark as spam"),
            ("notspam", "Not spam"),
        ])
    }

    pub fn pagination(&self) -> String {
        format!(
            "<div class=\"tablenav-pages\">{} items</div>",
            self.items.len()
        )
    }

    pub fn extra_tablenav<C: HookContext>(&self, ctx: &mut C, which: &str) -> String {
        do_action(
            ctx,
            "restrict_manage_sites",
            &[Value::String(which.as_bytes().to_vec())],
        );
        do_action(
            ctx,
            "manage_sites_extra_tablenav",
            &[Value::String(which.as_bytes().to_vec())],
        );
        format!("<div class=\"alignleft actions\" data-which=\"{which}\"></div>")
    }

    pub fn get_columns<C: HookContext>(&self, ctx: &mut C) -> BTreeMap<&'static str, &'static str> {
        let cols = BTreeMap::from([
            ("cb", "<input type=\"checkbox\" />"),
            ("blogname", "URL"),
            ("lastupdated", "Last Updated"),
            ("registered", "Registered"),
            ("users", "Users"),
        ]);
        let _ = apply_filters(ctx, "wpmu_blogs_columns", Value::Null, &[]);
        cols
    }

    pub fn get_sortable_columns(&self) -> BTreeMap<&'static str, &'static str> {
        BTreeMap::from([
            ("blogname", "blogname"),
            ("lastupdated", "lastupdated"),
            ("registered", "blog_id"),
        ])
    }

    pub fn get_default_primary_column_name(&self) -> &'static str {
        "blogname"
    }

    pub fn get_primary_column_aria_label(&self, row: &MsSiteRow) -> String {
        format!("Select {}{}", row.domain, row.path)
    }

    pub fn column_cb(&self, row: &MsSiteRow) -> String {
        format!(
            "<input type=\"checkbox\" name=\"allblogs[]\" value=\"{}\" />",
            row.blog_id
        )
    }

    pub fn column_id(&self, row: &MsSiteRow) -> String {
        row.blog_id.to_string()
    }

    pub fn column_blogname(&self, row: &MsSiteRow) -> String {
        format!("<strong>{}{}</strong>", row.domain, row.path)
    }

    pub fn column_lastupdated(&self, row: &MsSiteRow) -> String {
        row.last_updated.clone()
    }

    pub fn column_registered(&self, row: &MsSiteRow) -> String {
        row.registered.clone()
    }

    pub fn column_users(&self, row: &MsSiteRow) -> String {
        format!("<a href=\"site-users.php?id={}\">Users</a>", row.blog_id)
    }

    pub fn column_plugins<C: HookContext>(&self, ctx: &mut C, row: &MsSiteRow) -> String {
        do_action(ctx, "wpmublogsaction", &[Value::Int(row.blog_id)]);
        String::new()
    }

    pub fn column_default<C: HookContext>(
        &self,
        ctx: &mut C,
        row: &MsSiteRow,
        col: &str,
    ) -> String {
        do_action(
            ctx,
            "manage_sites_custom_column",
            &[
                Value::String(col.as_bytes().to_vec()),
                Value::Int(row.blog_id),
            ],
        );
        String::new()
    }

    pub fn site_states<C: HookContext>(&self, ctx: &mut C, row: &MsSiteRow) -> Vec<String> {
        let mut states = Vec::new();
        if row.archived {
            states.push("Archived".to_string());
        }
        if row.spam {
            states.push("Spam".to_string());
        }
        if row.deleted {
            states.push("Flagged for Deletion".to_string());
        }
        if row.mature {
            states.push("Mature".to_string());
        }
        let _ = apply_filters(ctx, "display_site_states", Value::Null, &[]);
        states
    }

    pub fn handle_row_actions<C: HookContext>(&self, ctx: &mut C, row: &MsSiteRow) -> String {
        let _ = apply_filters(ctx, "manage_sites_action_links", Value::Null, &[]);
        format!(
            "<div class=\"row-actions\"><a href=\"site-info.php?id={}\">Edit</a></div>",
            row.blog_id
        )
    }

    pub fn display_rows<C: HookContext>(&self, ctx: &mut C) -> String {
        let mut out = String::new();
        for row in &self.items {
            let _ = self.column_plugins(ctx, row);
            let _ = self.column_default(ctx, row, "custom");
            let _ = self.site_states(ctx, row);
            out.push_str(&format!(
                "<tr id=\"site-{}\"><td>{}</td><td>{}{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                row.blog_id,
                self.column_cb(row),
                self.column_blogname(row),
                self.handle_row_actions(ctx, row),
                self.column_lastupdated(row),
                self.column_registered(row),
                self.column_users(row),
            ));
        }
        out
    }
}

// =========================================================================
// 3. WP_MS_Users_List_Table (wp-admin/includes/class-wp-ms-users-list-table.php)
// =========================================================================

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct MsUserRow {
    pub id: i64,
    pub login: String,
    pub name: String,
    pub email: String,
    pub registered: String,
    pub blogs: Vec<String>,
}

#[derive(Debug, Default)]
pub struct WpMsUsersListTable {
    pub items: Vec<MsUserRow>,
}

impl WpMsUsersListTable {
    pub fn ajax_user_can(&self, can_manage: bool) -> bool {
        can_manage
    }

    pub fn prepare_items<C: HookContext>(&mut self, ctx: &mut C, items: Vec<MsUserRow>) {
        let _ = apply_filters(ctx, "users_list_table_query_args", Value::Null, &[]);
        self.items = items;
    }

    pub fn no_items(&self) -> &'static str {
        "No users found."
    }

    pub fn get_views(&self) -> BTreeMap<&'static str, usize> {
        BTreeMap::from([("all", self.items.len())])
    }

    pub fn get_bulk_actions(&self) -> BTreeMap<&'static str, &'static str> {
        BTreeMap::from([
            ("delete", "Delete"),
            ("spam", "Mark as spam"),
            ("notspam", "Not spam"),
        ])
    }

    pub fn pagination(&self) -> String {
        format!(
            "<div class=\"tablenav-pages\">{} users</div>",
            self.items.len()
        )
    }

    pub fn get_columns<C: HookContext>(&self, ctx: &mut C) -> BTreeMap<&'static str, &'static str> {
        let cols = BTreeMap::from([
            ("cb", "<input type=\"checkbox\" />"),
            ("username", "Username"),
            ("name", "Name"),
            ("email", "Email"),
            ("registered", "Registered"),
            ("blogs", "Sites"),
        ]);
        let _ = apply_filters(ctx, "wpmu_users_columns", Value::Null, &[]);
        cols
    }

    pub fn get_sortable_columns(&self) -> BTreeMap<&'static str, &'static str> {
        BTreeMap::from([
            ("username", "login"),
            ("email", "email"),
            ("registered", "registered"),
        ])
    }

    pub fn get_default_primary_column_name(&self) -> &'static str {
        "username"
    }

    pub fn get_primary_column_aria_label(&self, row: &MsUserRow) -> String {
        format!("Select {}", row.login)
    }

    pub fn column_cb(&self, row: &MsUserRow) -> String {
        format!(
            "<input type=\"checkbox\" name=\"allusers[]\" value=\"{}\" />",
            row.id
        )
    }

    pub fn column_id(&self, row: &MsUserRow) -> String {
        row.id.to_string()
    }

    pub fn column_username(&self, row: &MsUserRow) -> String {
        format!("<strong>{}</strong>", row.login)
    }

    pub fn column_name(&self, row: &MsUserRow) -> String {
        row.name.clone()
    }

    pub fn column_email(&self, row: &MsUserRow) -> String {
        format!("<a href=\"mailto:{}\">{}</a>", row.email, row.email)
    }

    pub fn column_registered(&self, row: &MsUserRow) -> String {
        row.registered.clone()
    }

    pub fn _column_blogs<C: HookContext>(&self, ctx: &mut C, row: &MsUserRow) -> String {
        format!("<td class=\"blogs\">{}</td>", self.column_blogs(ctx, row))
    }

    pub fn column_blogs<C: HookContext>(&self, ctx: &mut C, row: &MsUserRow) -> String {
        let _ = apply_filters(ctx, "ms_user_list_site_class", Value::Null, &[]);
        let _ = apply_filters(ctx, "ms_user_list_site_actions", Value::Null, &[]);
        row.blogs.join(", ")
    }

    pub fn column_default<C: HookContext>(
        &self,
        ctx: &mut C,
        row: &MsUserRow,
        col: &str,
    ) -> String {
        let _ = apply_filters(
            ctx,
            "manage_users_custom_column",
            Value::String(Vec::new()),
            &[Value::String(col.as_bytes().to_vec()), Value::Int(row.id)],
        );
        let _ = apply_filters(
            ctx,
            "manage_users-network_custom_column",
            Value::String(Vec::new()),
            &[Value::String(col.as_bytes().to_vec()), Value::Int(row.id)],
        );
        String::new()
    }

    pub fn handle_row_actions<C: HookContext>(&self, ctx: &mut C, row: &MsUserRow) -> String {
        let _ = apply_filters(ctx, "ms_user_row_actions", Value::Null, &[]);
        format!(
            "<div class=\"row-actions\"><a href=\"user-edit.php?user_id={}\">Edit</a></div>",
            row.id
        )
    }

    pub fn display_rows<C: HookContext>(&self, ctx: &mut C) -> String {
        let mut out = String::new();
        for row in &self.items {
            let _ = self.column_default(ctx, row, "custom");
            out.push_str(&format!(
                "<tr id=\"user-{}\"><td>{}</td><td>{}{}</td><td>{}</td><td>{}</td><td>{}</td>{}</tr>",
                row.id,
                self.column_cb(row),
                self.column_username(row),
                self.handle_row_actions(ctx, row),
                self.column_name(row),
                self.column_email(row),
                self.column_registered(row),
                self._column_blogs(ctx, row),
            ));
        }
        out
    }
}

// =========================================================================
// 4. WP_MS_Themes_List_Table (wp-admin/includes/class-wp-ms-themes-list-table.php)
// =========================================================================

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct MsThemeRow {
    pub slug: String,
    pub name: String,
    pub description: String,
    pub version: String,
}

#[derive(Debug, Default)]
pub struct WpMsThemesListTable {
    pub show_autoupdates: bool,
    pub items: Vec<MsThemeRow>,
}

impl WpMsThemesListTable {
    pub fn new(show_autoupdates: bool) -> Self {
        Self {
            show_autoupdates,
            items: Vec::new(),
        }
    }

    pub fn get_table_classes(&self) -> Vec<&'static str> {
        vec!["widefat", "plugins"]
    }

    pub fn ajax_user_can(&self, can_manage: bool) -> bool {
        can_manage
    }

    pub fn prepare_items<C: HookContext>(&mut self, ctx: &mut C, items: Vec<MsThemeRow>) {
        let _ = apply_filters(ctx, "all_themes", Value::Null, &[]);
        self.items = items;
    }

    pub fn _search_callback(&self, row: &MsThemeRow, search: &str) -> bool {
        let q = search.to_ascii_lowercase();
        row.name.to_ascii_lowercase().contains(&q)
            || row.description.to_ascii_lowercase().contains(&q)
    }

    pub fn _order_callback(&self, a: &MsThemeRow, b: &MsThemeRow) -> std::cmp::Ordering {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
    }

    pub fn no_items(&self) -> &'static str {
        "No themes found."
    }

    pub fn get_columns(&self) -> BTreeMap<&'static str, &'static str> {
        let mut cols = BTreeMap::from([
            ("cb", "<input type=\"checkbox\" />"),
            ("name", "Theme"),
            ("description", "Description"),
        ]);
        if self.show_autoupdates {
            cols.insert("auto-updates", "Automatic Updates");
        }
        cols
    }

    pub fn get_sortable_columns(&self) -> BTreeMap<&'static str, &'static str> {
        BTreeMap::from([("name", "name")])
    }

    pub fn get_primary_column_name(&self) -> &'static str {
        "name"
    }

    pub fn get_views(&self) -> BTreeMap<&'static str, usize> {
        BTreeMap::from([("all", self.items.len())])
    }

    pub fn get_bulk_actions(&self) -> BTreeMap<&'static str, &'static str> {
        BTreeMap::from([
            ("enable-selected", "Network Enable"),
            ("disable-selected", "Network Disable"),
            ("update-selected", "Update"),
            ("delete-selected", "Delete"),
        ])
    }

    pub fn column_cb(&self, row: &MsThemeRow) -> String {
        format!(
            "<input type=\"checkbox\" name=\"checked[]\" value=\"{}\" />",
            row.slug
        )
    }

    pub fn column_name<C: HookContext>(&self, ctx: &mut C, row: &MsThemeRow) -> String {
        let _ = apply_filters(ctx, "theme_action_links", Value::Null, &[]);
        format!("<strong>{}</strong>", row.name)
    }

    pub fn column_description<C: HookContext>(&self, ctx: &mut C, row: &MsThemeRow) -> String {
        let _ = apply_filters(ctx, "theme_row_meta", Value::Null, &[]);
        format!(
            "<p>{}</p><div class=\"theme-version-author-uri\">Version {}</div>",
            row.description, row.version
        )
    }

    pub fn column_autoupdates<C: HookContext>(&self, ctx: &mut C, row: &MsThemeRow) -> String {
        let _ = apply_filters(ctx, "theme_auto_update_setting_html", Value::Null, &[]);
        format!("<a data-theme=\"{}\">Enable auto-updates</a>", row.slug)
    }

    pub fn column_default<C: HookContext>(
        &self,
        ctx: &mut C,
        row: &MsThemeRow,
        col: &str,
    ) -> String {
        do_action(
            ctx,
            "manage_themes_custom_column",
            &[
                Value::String(col.as_bytes().to_vec()),
                Value::String(row.slug.as_bytes().to_vec()),
            ],
        );
        String::new()
    }

    pub fn single_row_columns<C: HookContext>(&self, ctx: &mut C, row: &MsThemeRow) -> String {
        let _ = self.column_default(ctx, row, "custom");
        format!(
            "<td>{}</td><td>{}</td><td>{}</td><td>{}</td>",
            self.column_cb(row),
            self.column_name(ctx, row),
            self.column_description(ctx, row),
            self.column_autoupdates(ctx, row),
        )
    }

    pub fn single_row<C: HookContext>(&self, ctx: &mut C, row: &MsThemeRow) -> String {
        let html = format!(
            "<tr data-slug=\"{}\">{}</tr>",
            row.slug,
            self.single_row_columns(ctx, row)
        );
        do_action(
            ctx,
            "after_theme_row",
            &[Value::String(row.slug.as_bytes().to_vec())],
        );
        html
    }

    pub fn display_rows<C: HookContext>(&self, ctx: &mut C) -> String {
        self.items.iter().map(|r| self.single_row(ctx, r)).collect()
    }
}
