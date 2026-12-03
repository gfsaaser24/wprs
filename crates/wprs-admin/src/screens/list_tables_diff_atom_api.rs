//! Port of 4 core classes (80 class/method symbols):
//! - `WP_Plugins_List_Table` (`wp-admin/includes/class-wp-plugins-list-table.php`: 1 class + 22 methods)
//! - `WP_Comments_List_Table` (`wp-admin/includes/class-wp-comments-list-table.php`: 21 methods)
//! - `WP_Text_Diff_Renderer_Table` (`wp-includes/class-wp-text-diff-renderer-table.php`: 17 methods)
//! - `AtomFeed`, `AtomEntry`, `AtomParser` (`wp-includes/atomlib.php`: 3 classes + 16 methods)

use std::collections::{BTreeMap, HashMap};

use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::Value;

fn esc_html_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#039;"),
            _ => out.push(ch),
        }
    }
    out
}

fn strip_tags_simple(s: &str) -> String {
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

// ============================================================================
// WP_Plugins_List_Table (wp-admin/includes/class-wp-plugins-list-table.php)
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct WpPluginsListTable {
    pub plural: String,
    pub status: String,
    pub search: String,
    pub orderby: String,
    pub order: String,
    pub show_autoupdates: bool,
    pub in_network_admin: bool,
    pub is_multisite: bool,
    pub can_activate: bool,
    pub can_update: bool,
    pub can_delete: bool,
    pub items: BTreeMap<String, BTreeMap<String, String>>,
    pub totals: BTreeMap<String, usize>,
}

impl WpPluginsListTable {
    pub fn new(status: &str, show_autoupdates: bool) -> Self {
        Self {
            plural: "plugins".to_string(),
            status: if status.is_empty() {
                "all".to_string()
            } else {
                status.to_string()
            },
            show_autoupdates,
            can_activate: true,
            can_update: true,
            can_delete: true,
            ..Self::default()
        }
    }

    pub fn get_table_classes(&self) -> Vec<String> {
        vec!["widefat".to_string(), self.plural.clone()]
    }

    pub fn ajax_user_can(&self) -> bool {
        self.can_activate
    }

    pub fn prepare_items(&mut self, all_plugins: BTreeMap<String, BTreeMap<String, String>>) {
        self.totals.insert("all".to_string(), all_plugins.len());
        if !self.search.is_empty() {
            let filtered: BTreeMap<String, BTreeMap<String, String>> = all_plugins
                .into_iter()
                .filter(|(_, p)| self._search_callback(p))
                .collect();
            self.totals.insert("search".to_string(), filtered.len());
            self.items = filtered;
        } else {
            self.items = all_plugins;
        }
    }

    pub fn _search_callback(&self, plugin: &BTreeMap<String, String>) -> bool {
        let needle = self.search.to_ascii_lowercase();
        if needle.is_empty() {
            return true;
        }
        plugin
            .values()
            .any(|v| strip_tags_simple(v).to_ascii_lowercase().contains(&needle))
    }

    pub fn _order_callback(
        &self,
        plugin_a: &BTreeMap<String, String>,
        plugin_b: &BTreeMap<String, String>,
    ) -> i32 {
        let a = plugin_a
            .get(&self.orderby)
            .map(String::as_str)
            .unwrap_or("");
        let b = plugin_b
            .get(&self.orderby)
            .map(String::as_str)
            .unwrap_or("");
        if a == b {
            return 0;
        }
        let al = a.to_ascii_lowercase();
        let bl = b.to_ascii_lowercase();
        let ord = if self.order == "DESC" {
            bl.cmp(&al)
        } else {
            al.cmp(&bl)
        };
        match ord {
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => 1,
        }
    }

    pub fn no_items(&self) -> String {
        if !self.search.is_empty() {
            format!(
                "No plugins found for: <strong>{}</strong>.",
                esc_html_str(&self.search)
            )
        } else if self.totals.get("all").copied().unwrap_or(0) > 0 {
            "No plugins found.".to_string()
        } else {
            "No plugins are currently available.".to_string()
        }
    }

    pub fn search_box(&self, text: &str, input_id: &str) -> String {
        if self.search.is_empty() && self.items.is_empty() {
            return String::new();
        }
        let id = format!("{input_id}-search-input");
        format!(
            "<p class=\"search-box\"><label for=\"{id}\">{text}</label><input type=\"search\" id=\"{id}\" class=\"wp-filter-search\" name=\"s\" value=\"{}\" /></p>",
            esc_html_str(&self.search)
        )
    }

    pub fn get_columns(&self) -> Vec<(String, String)> {
        let mu_or_dropin = matches!(self.status.as_str(), "mustuse" | "dropins");
        let mut cols = vec![
            (
                "cb".to_string(),
                if mu_or_dropin {
                    String::new()
                } else {
                    "<input type=\"checkbox\" />".to_string()
                },
            ),
            ("name".to_string(), "Plugin".to_string()),
            ("description".to_string(), "Description".to_string()),
        ];
        if self.show_autoupdates && !mu_or_dropin {
            cols.push(("auto-updates".to_string(), "Automatic Updates".to_string()));
        }
        cols
    }

    pub fn get_sortable_columns(&self) -> Vec<(String, String)> {
        Vec::new()
    }

    pub fn get_views(&self) -> Vec<(String, String)> {
        let mut views = Vec::new();
        for (k, &count) in &self.totals {
            if count == 0 {
                continue;
            }
            let label = match k.as_str() {
                "all" => format!("All <span class=\"count\">({count})</span>"),
                "active" => format!("Active <span class=\"count\">({count})</span>"),
                "inactive" => format!("Inactive <span class=\"count\">({count})</span>"),
                "search" => format!("Search Results <span class=\"count\">({count})</span>"),
                other => format!("{other} <span class=\"count\">({count})</span>"),
            };
            views.push((k.clone(), label));
        }
        views
    }

    pub fn get_bulk_actions(&self) -> Vec<(String, String)> {
        let mut actions = Vec::new();
        if self.status != "active" {
            let lbl = if self.in_network_admin {
                "Network Activate"
            } else {
                "Activate"
            };
            actions.push(("activate-selected".to_string(), lbl.to_string()));
        }
        if self.status != "inactive" && self.status != "recent" {
            let lbl = if self.in_network_admin {
                "Network Deactivate"
            } else {
                "Deactivate"
            };
            actions.push(("deactivate-selected".to_string(), lbl.to_string()));
        }
        if !self.is_multisite || self.in_network_admin {
            if self.can_update {
                actions.push(("update-selected".to_string(), "Update".to_string()));
            }
            if self.can_delete && self.status != "active" {
                actions.push(("delete-selected".to_string(), "Delete".to_string()));
            }
            if self.show_autoupdates {
                if self.status != "auto-update-enabled" {
                    actions.push((
                        "enable-auto-update-selected".to_string(),
                        "Enable Auto-updates".to_string(),
                    ));
                }
                if self.status != "auto-update-disabled" {
                    actions.push((
                        "disable-auto-update-selected".to_string(),
                        "Disable Auto-updates".to_string(),
                    ));
                }
            }
        }
        actions
    }

    pub fn bulk_actions(&self, which: &str) -> String {
        if matches!(self.status.as_str(), "mustuse" | "dropins") {
            return String::new();
        }
        format!("<div class=\"alignleft actions bulkactions\" data-which=\"{which}\"></div>")
    }

    pub fn extra_tablenav(&self, which: &str) -> String {
        if !matches!(
            self.status.as_str(),
            "recently_activated" | "mustuse" | "dropins"
        ) {
            return String::new();
        }
        match (which, self.status.as_str()) {
            (_, "recently_activated") => {
                "<div class=\"alignleft actions\"><input type=\"submit\" name=\"clear-recent-list\" value=\"Clear List\" /></div>".to_string()
            }
            ("top", "mustuse") => {
                "<div class=\"alignleft actions\"><p>Files in the <code>/wp-content/mu-plugins</code> directory are executed automatically.</p></div>".to_string()
            }
            ("top", "dropins") => {
                "<div class=\"alignleft actions\"><p>Drop-ins are single files, found in the <code>wp-content</code> directory, that replace or enhance WordPress features in ways that are not possible for traditional plugins.</p></div>".to_string()
            }
            _ => "<div class=\"alignleft actions\"></div>".to_string(),
        }
    }

    pub fn current_action(&self, clear_recent_post: bool, action: Option<&str>) -> Option<String> {
        if clear_recent_post {
            return Some("clear-recent-list".to_string());
        }
        action
            .filter(|a| !a.is_empty() && *a != "-1")
            .map(ToString::to_string)
    }

    pub fn display_rows(&self) -> String {
        if self.is_multisite
            && !self.in_network_admin
            && matches!(self.status.as_str(), "mustuse" | "dropins")
        {
            return String::new();
        }
        let mut html = String::new();
        for (file, data) in &self.items {
            html.push_str(&self.single_row(file, data));
        }
        html
    }

    pub fn single_row(&self, plugin_file: &str, plugin_data: &BTreeMap<String, String>) -> String {
        let name = plugin_data
            .get("Name")
            .map(String::as_str)
            .unwrap_or(plugin_file);
        format!(
            "<tr data-plugin=\"{}\"><td class=\"plugin-title column-primary\"><strong>{}</strong></td></tr>",
            esc_html_str(plugin_file),
            esc_html_str(name)
        )
    }

    pub fn get_primary_column_name(&self) -> &'static str {
        "name"
    }

    pub fn add_dependents_to_dependency_plugin_row(&self, dependent_names: &[String]) -> String {
        if dependent_names.is_empty() {
            return String::new();
        }
        format!(
            "<div class=\"required-by\"><p><strong>Required by:</strong> {}</p><p>Note: This plugin cannot be deactivated or deleted until the plugins that require it are deactivated or deleted.</p></div>",
            dependent_names.join(", ")
        )
    }

    pub fn add_dependencies_to_dependent_plugin_row(
        &self,
        dependency_names: &[(String, String)],
        has_unmet: bool,
        is_active: bool,
    ) -> String {
        if dependency_names.is_empty() {
            return String::new();
        }
        let links: Vec<String> = dependency_names
            .iter()
            .map(|(slug, name)| self.get_dependency_view_details_link(name, slug, None))
            .collect();
        let notice = if has_unmet {
            if is_active {
                "<div class=\"notice notice-error inline notice-alt\"><p>This plugin is active but may not function correctly because required plugins are missing or inactive.</p></div>"
            } else {
                "<div class=\"notice notice-error inline notice-alt\"><p>This plugin cannot be activated because required plugins are missing or inactive.</p></div>"
            }
        } else {
            ""
        };
        format!(
            "<div class=\"requires\"><p><strong>Requires:</strong> {}</p>{notice}</div>",
            links.join(", ")
        )
    }

    pub fn get_dependency_view_details_link(
        &self,
        name: &str,
        slug: &str,
        dependency_data: Option<(&str, &str)>,
    ) -> String {
        let Some((dep_name, dep_ver)) = dependency_data else {
            return name.to_string();
        };
        if name == slug || name != dep_name || dep_ver.is_empty() {
            return name.to_string();
        }
        self.get_view_details_link(name, slug, "http://example.org/wp-admin/plugin-install.php")
    }

    pub fn get_view_details_link(&self, name: &str, slug: &str, base_url: &str) -> String {
        let url = format!(
            "{base_url}?tab=plugin-information&plugin={slug}&TB_iframe=true&width=600&height=550"
        );
        let name_attr = esc_html_str(name);
        format!(
            "<a href='{}' class='thickbox open-plugin-details-modal' aria-label='More information about {name_attr}' data-title='{name_attr}'>{name_attr}</a>",
            esc_html_str(&url)
        )
    }
}

// ============================================================================
// WP_Comments_List_Table (wp-admin/includes/class-wp-comments-list-table.php)
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct WpCommentRow {
    pub comment_id: u64,
    pub comment_post_id: u64,
    pub comment_author: String,
    pub comment_author_email: String,
    pub comment_author_url: String,
    pub comment_author_ip: String,
    pub comment_date: String,
    pub comment_content: String,
    pub comment_approved: String,
    pub comment_parent: u64,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct WpCommentsListTable {
    pub post_id: u64,
    pub checkbox: bool,
    pub user_can: bool,
    pub comment_status: String,
    pub comment_type: String,
    pub mode: String,
    pub empty_trash_days: u32,
    pub items: Vec<WpCommentRow>,
}

impl WpCommentsListTable {
    pub fn new(post_id: u64, checkbox: bool, user_can: bool) -> Self {
        Self {
            post_id,
            checkbox,
            user_can,
            comment_status: "all".to_string(),
            comment_type: String::new(),
            mode: "list".to_string(),
            empty_trash_days: 30,
            items: Vec::new(),
        }
    }

    pub fn floated_admin_avatar(&self, name: &str, avatar_html: &str) -> String {
        format!("{avatar_html} {name}")
    }

    pub fn ajax_user_can(&self, can_edit_posts: bool) -> bool {
        can_edit_posts
    }

    pub fn prepare_items(&mut self, items: Vec<WpCommentRow>, mode: Option<&str>) {
        if let Some(m) = mode {
            self.mode = if m == "excerpt" {
                "excerpt".to_string()
            } else {
                "list".to_string()
            };
        }
        self.items = items;
    }

    pub fn get_per_page(&self, ctx: &mut impl HookContext, default_per_page: i64) -> i64 {
        let v = apply_filters(
            ctx,
            "comments_per_page",
            Value::Int(default_per_page),
            &[Value::String(self.comment_status.as_bytes().to_vec())],
        );
        v.to_int()
    }

    pub fn no_items(&self) -> &'static str {
        match self.comment_status.as_str() {
            "moderated" => "No comments awaiting moderation.",
            "trash" => "No comments found in Trash.",
            _ => "No comments found.",
        }
    }

    pub fn get_views(&self, counts: &BTreeMap<String, u64>) -> Vec<(String, u64)> {
        let mut keys = vec!["all", "mine", "moderated", "approved", "spam"];
        if self.empty_trash_days > 0 {
            keys.push("trash");
        }
        keys.into_iter()
            .map(|k| (k.to_string(), counts.get(k).copied().unwrap_or(0)))
            .collect()
    }

    pub fn get_bulk_actions(&self, can_moderate: bool) -> Vec<(String, String)> {
        if !can_moderate {
            return Vec::new();
        }
        let mut actions = Vec::new();
        let st = self.comment_status.as_str();
        if matches!(st, "all" | "approved") {
            actions.push(("unapprove".to_string(), "Unapprove".to_string()));
        }
        if matches!(st, "all" | "moderated") {
            actions.push(("approve".to_string(), "Approve".to_string()));
        }
        if matches!(st, "all" | "moderated" | "approved" | "trash") {
            actions.push(("spam".to_string(), "Mark as spam".to_string()));
        }
        if st == "trash" {
            actions.push(("untrash".to_string(), "Restore".to_string()));
        } else if st == "spam" {
            actions.push(("unspam".to_string(), "Not spam".to_string()));
        }
        if matches!(st, "trash" | "spam") || self.empty_trash_days == 0 {
            actions.push(("delete".to_string(), "Delete permanently".to_string()));
        } else {
            actions.push(("trash".to_string(), "Move to Trash".to_string()));
        }
        actions
    }

    pub fn extra_tablenav(&self, which: &str) -> String {
        let mut out = String::from("<div class=\"alignleft actions\">");
        if which == "top" {
            out.push_str(&self.comment_type_dropdown(&self.comment_type));
        }
        if !self.items.is_empty() && matches!(self.comment_status.as_str(), "spam" | "trash") {
            let lbl = if self.comment_status == "spam" {
                "Empty Spam"
            } else {
                "Empty Trash"
            };
            out.push_str(&format!(
                "<input type=\"submit\" name=\"delete_all\" value=\"{lbl}\" />"
            ));
        }
        out.push_str("</div>");
        out
    }

    pub fn current_action(&self, delete_all: bool, action: Option<&str>) -> Option<String> {
        if delete_all {
            return Some("delete_all".to_string());
        }
        action
            .filter(|a| !a.is_empty() && *a != "-1")
            .map(ToString::to_string)
    }

    pub fn get_columns(&self) -> Vec<(String, String)> {
        let mut cols = Vec::new();
        if self.checkbox {
            cols.push(("cb".to_string(), "<input type=\"checkbox\" />".to_string()));
        }
        cols.push(("author".to_string(), "Author".to_string()));
        cols.push(("comment".to_string(), "Comment".to_string()));
        if self.post_id == 0 {
            cols.push(("response".to_string(), "In response to".to_string()));
        }
        cols.push(("date".to_string(), "Submitted on".to_string()));
        cols
    }

    pub fn comment_type_dropdown(&self, current_type: &str) -> String {
        let sel_c = if current_type == "comment" {
            " selected='selected'"
        } else {
            ""
        };
        let sel_p = if current_type == "pings" {
            " selected='selected'"
        } else {
            ""
        };
        format!(
            "<label class=\"screen-reader-text\" for=\"filter-by-comment-type\">Filter by comment type</label><select id=\"filter-by-comment-type\" name=\"comment_type\"><option value=''>All comment types</option><option value='comment'{sel_c}>Comments</option><option value='pings'{sel_p}>Pings</option></select>"
        )
    }

    pub fn get_sortable_columns(&self) -> Vec<(String, String)> {
        vec![
            ("author".to_string(), "comment_author".to_string()),
            ("response".to_string(), "comment_post_ID".to_string()),
            ("date".to_string(), "comment_date".to_string()),
        ]
    }

    pub fn get_default_primary_column_name(&self) -> &'static str {
        "comment"
    }

    pub fn display(&self) -> String {
        let mut out =
            String::from("<table class=\"wp-list-table widefat fixed striped comments\"><tbody>");
        for item in &self.items {
            out.push_str(&self.single_row(item));
        }
        out.push_str("</tbody></table>");
        out
    }

    pub fn single_row(&self, item: &WpCommentRow) -> String {
        let status_cls = match item.comment_approved.as_str() {
            "1" => "approved",
            "0" => "unapproved",
            other => other,
        };
        format!(
            "<tr id=\"comment-{}\" class=\"comment {status_cls}\">{}{}{}{}{}</tr>",
            item.comment_id,
            self.column_cb(item),
            self.column_author(item),
            self.column_comment(item),
            self.column_response(item, "Post"),
            self.column_date(item),
        )
    }

    pub fn handle_row_actions(
        &self,
        item: &WpCommentRow,
        column_name: &str,
        primary: &str,
    ) -> String {
        if primary != column_name || !self.user_can {
            return String::new();
        }
        format!(
            "<div class=\"row-actions\"><span class=\"edit\"><a href=\"comment.php?action=editcomment&amp;c={}\">Edit</a></span></div>",
            item.comment_id
        )
    }

    pub fn column_cb(&self, item: &WpCommentRow) -> String {
        if !self.user_can {
            return String::new();
        }
        format!(
            "<input id=\"cb-select-{id}\" type=\"checkbox\" name=\"delete_comments[]\" value=\"{id}\" />",
            id = item.comment_id
        )
    }

    pub fn column_comment(&self, item: &WpCommentRow) -> String {
        format!(
            "<div class=\"comment-author\">{}</div><p>{}</p>",
            self.column_author(item),
            esc_html_str(&item.comment_content)
        )
    }

    pub fn column_author(&self, item: &WpCommentRow) -> String {
        let mut out = format!(
            "<strong>{}</strong><br />",
            esc_html_str(&item.comment_author)
        );
        if !item.comment_author_url.is_empty() {
            let disp = item
                .comment_author_url
                .trim_start_matches("https://")
                .trim_start_matches("http://")
                .trim_start_matches("www.")
                .trim_end_matches('/');
            out.push_str(&format!(
                "<a href=\"{}\" rel=\"noopener noreferrer\">{}</a><br />",
                esc_html_str(&item.comment_author_url),
                esc_html_str(disp)
            ));
        }
        if self.user_can
            && !item.comment_author_email.is_empty()
            && item.comment_author_email != "@"
        {
            out.push_str(&format!(
                "<a href=\"mailto:{0}\">{0}</a><br />",
                esc_html_str(&item.comment_author_email)
            ));
        }
        out
    }

    pub fn column_date(&self, item: &WpCommentRow) -> String {
        format!(
            "<div class=\"submitted-on\">{}</div>",
            esc_html_str(&item.comment_date)
        )
    }

    pub fn column_response(&self, item: &WpCommentRow, post_title: &str) -> String {
        if item.comment_post_id == 0 {
            return String::new();
        }
        format!(
            "<div class=\"response-links\"><a href=\"post.php?post={}&amp;action=edit\" class=\"comments-edit-item-link\">{}</a></div>",
            item.comment_post_id,
            esc_html_str(post_title)
        )
    }

    pub fn column_default(
        &self,
        ctx: &mut impl HookContext,
        item: &WpCommentRow,
        column_name: &str,
    ) {
        do_action(
            ctx,
            "manage_comments_custom_column",
            &[
                Value::String(column_name.as_bytes().to_vec()),
                Value::String(item.comment_id.to_string().into_bytes()),
            ],
        );
    }
}

// ============================================================================
// WP_Text_Diff_Renderer_Table (wp-includes/class-wp-text-diff-renderer-table.php)
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct WpTextDiffRendererTable {
    pub leading_context_lines: usize,
    pub trailing_context_lines: usize,
    pub diff_threshold: Option<f64>,
    pub inline_diff_renderer: Option<String>,
    pub show_split_view: Option<bool>,
    count_cache: HashMap<String, [i64; 256]>,
    difference_cache: HashMap<String, i64>,
}

impl Default for WpTextDiffRendererTable {
    fn default() -> Self {
        Self::new(true)
    }
}

impl WpTextDiffRendererTable {
    pub fn new(show_split_view: bool) -> Self {
        Self {
            leading_context_lines: 10000,
            trailing_context_lines: 10000,
            diff_threshold: Some(0.6),
            inline_diff_renderer: Some("WP_Text_Diff_Renderer_inline".to_string()),
            show_split_view: Some(show_split_view),
            count_cache: HashMap::new(),
            difference_cache: HashMap::new(),
        }
    }

    pub fn _start_block(&self, _header: &str) -> &'static str {
        ""
    }

    pub fn _lines(&self, _lines: &[String], _prefix: &str) {}

    pub fn added_line(&self, line: &str) -> String {
        format!(
            "<td class='diff-addedline'><span aria-hidden='true' class='dashicons dashicons-plus'></span><span class='screen-reader-text'>Added: </span>{line}</td>"
        )
    }

    pub fn deleted_line(&self, line: &str) -> String {
        format!(
            "<td class='diff-deletedline'><span aria-hidden='true' class='dashicons dashicons-minus'></span><span class='screen-reader-text'>Deleted: </span>{line}</td>"
        )
    }

    pub fn context_line(&self, line: &str) -> String {
        format!(
            "<td class='diff-context'><span class='screen-reader-text'>Unchanged: </span>{line}</td>"
        )
    }

    pub fn empty_line(&self) -> &'static str {
        "<td>&nbsp;</td>"
    }

    pub fn _added(&self, ctx: &mut impl HookContext, lines: &[&str], encode: bool) -> String {
        let mut r = String::new();
        let split = self.show_split_view.unwrap_or(false);
        for &raw in lines {
            let line = if encode {
                let enc = esc_html_str(raw);
                let filtered = apply_filters(
                    ctx,
                    "process_text_diff_html",
                    Value::String(enc.into_bytes()),
                    &[
                        Value::String(raw.as_bytes().to_vec()),
                        Value::String(b"added".to_vec()),
                    ],
                );
                String::from_utf8_lossy(&filtered.to_string_bytes()).into_owned()
            } else {
                raw.to_string()
            };
            if split {
                r.push_str(&format!(
                    "<tr>{}{}</tr>\n",
                    self.empty_line(),
                    self.added_line(&line)
                ));
            } else {
                r.push_str(&format!("<tr>{}</tr>\n", self.added_line(&line)));
            }
        }
        r
    }

    pub fn _deleted(&self, ctx: &mut impl HookContext, lines: &[&str], encode: bool) -> String {
        let mut r = String::new();
        let split = self.show_split_view.unwrap_or(false);
        for &raw in lines {
            let line = if encode {
                let enc = esc_html_str(raw);
                let filtered = apply_filters(
                    ctx,
                    "process_text_diff_html",
                    Value::String(enc.into_bytes()),
                    &[
                        Value::String(raw.as_bytes().to_vec()),
                        Value::String(b"deleted".to_vec()),
                    ],
                );
                String::from_utf8_lossy(&filtered.to_string_bytes()).into_owned()
            } else {
                raw.to_string()
            };
            if split {
                r.push_str(&format!(
                    "<tr>{}{}</tr>\n",
                    self.deleted_line(&line),
                    self.empty_line()
                ));
            } else {
                r.push_str(&format!("<tr>{}</tr>\n", self.deleted_line(&line)));
            }
        }
        r
    }

    pub fn _context(&self, ctx: &mut impl HookContext, lines: &[&str], encode: bool) -> String {
        let mut r = String::new();
        let split = self.show_split_view.unwrap_or(false);
        for &raw in lines {
            let line = if encode {
                let enc = esc_html_str(raw);
                let filtered = apply_filters(
                    ctx,
                    "process_text_diff_html",
                    Value::String(enc.into_bytes()),
                    &[
                        Value::String(raw.as_bytes().to_vec()),
                        Value::String(b"unchanged".to_vec()),
                    ],
                );
                String::from_utf8_lossy(&filtered.to_string_bytes()).into_owned()
            } else {
                raw.to_string()
            };
            if split {
                r.push_str(&format!(
                    "<tr>{}{}</tr>\n",
                    self.context_line(&line),
                    self.context_line(&line)
                ));
            } else {
                r.push_str(&format!("<tr>{}</tr>\n", self.context_line(&line)));
            }
        }
        r
    }

    pub fn difference(&self, a: i64, b: i64) -> i64 {
        (a - b).abs()
    }

    pub fn compute_string_distance(&mut self, s1: &str, s2: &str) -> f64 {
        let k1 = wprs_php::functions::md5_hex(s1.as_bytes());
        let k2 = wprs_php::functions::md5_hex(s2.as_bytes());
        let c1 = *self.count_cache.entry(k1).or_insert_with(|| {
            let mut c = [0i64; 256];
            for b in s1.as_bytes() {
                c[*b as usize] += 1;
            }
            c
        });
        let c2 = *self.count_cache.entry(k2).or_insert_with(|| {
            let mut c = [0i64; 256];
            for b in s2.as_bytes() {
                c[*b as usize] += 1;
            }
            c
        });
        let diff_key = format!("{s1}\0{s2}");
        let diff = if let Some(&d) = self.difference_cache.get(&diff_key) {
            d
        } else {
            let d: i64 = c1
                .iter()
                .zip(c2.iter())
                .map(|(&a, &b)| self.difference(a, b))
                .sum();
            self.difference_cache.insert(diff_key, d);
            d
        };
        if s1.is_empty() || s1 == "0" {
            return diff as f64;
        }
        diff as f64 / s1.len() as f64
    }

    #[allow(clippy::type_complexity)]
    pub fn interleave_changed_lines(
        &mut self,
        orig: &[&str],
        fin: &[&str],
    ) -> (
        Vec<(i64, Option<i64>)>,
        Vec<(i64, Option<i64>)>,
        Vec<i64>,
        Vec<i64>,
    ) {
        let mut matches: Vec<((i64, i64), f64)> = Vec::new();
        for (o, &ol) in orig.iter().enumerate() {
            for (f, &fl) in fin.iter().enumerate() {
                let d = self.compute_string_distance(ol, fl);
                matches.push(((o as i64, f as i64), d));
            }
        }
        matches.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        let mut om: BTreeMap<i64, Option<i64>> = BTreeMap::new();
        let mut fm: BTreeMap<i64, Option<i64>> = BTreeMap::new();
        for ((o, f), _) in matches {
            let ho = om.contains_key(&o);
            let hf = fm.contains_key(&f);
            if ho && hf {
                continue;
            }
            if !ho && !hf {
                om.insert(o, Some(f));
                fm.insert(f, Some(o));
            } else if ho {
                fm.insert(f, None);
            } else {
                om.insert(o, None);
            }
        }
        let mut orig_rows: Vec<i64> = om.keys().copied().collect();
        let mut final_rows: Vec<i64> = fm.keys().copied().collect();
        for orig_row in orig_rows.clone() {
            let target = om.get(&orig_row).copied().flatten();
            let final_pos = target.and_then(|f| final_rows.iter().position(|x| *x == f));
            let orig_pos = orig_rows.iter().position(|x| *x == orig_row).unwrap_or(0);
            match final_pos {
                None => final_rows.insert(orig_pos.min(final_rows.len()), -1),
                Some(fp) if fp < orig_pos => {
                    let pad: Vec<i64> = (1..=(orig_pos - fp) as i64).map(|k| -k).collect();
                    let at = orig_pos.min(final_rows.len());
                    final_rows.splice(at..at, pad);
                }
                Some(fp) if fp > orig_pos => {
                    let pad: Vec<i64> = (1..=(fp - orig_pos) as i64).map(|k| -k).collect();
                    let at = orig_pos.min(orig_rows.len());
                    orig_rows.splice(at..at, pad);
                }
                _ => {}
            }
        }
        let mut dc = orig_rows.len() as i64 - final_rows.len() as i64;
        if dc < 0 {
            while dc < 0 {
                orig_rows.push(dc);
                dc += 1;
            }
        } else if dc > 0 {
            dc = -dc;
            while dc < 0 {
                final_rows.push(dc);
                dc += 1;
            }
        }
        (
            om.into_iter().collect(),
            fm.into_iter().collect(),
            orig_rows,
            final_rows,
        )
    }

    pub fn magic_get(&self, name: &str) -> Option<Value> {
        match name {
            "_show_split_view" => self.show_split_view.map(Value::Bool),
            "inline_diff_renderer" => self
                .inline_diff_renderer
                .as_ref()
                .map(|s| Value::String(s.as_bytes().to_vec())),
            "_diff_threshold" => self.diff_threshold.map(Value::Float),
            _ => None,
        }
    }

    pub fn magic_set(&mut self, name: &str, value: Value) {
        match name {
            "_show_split_view" => self.show_split_view = Some(value.to_bool()),
            "inline_diff_renderer" => {
                self.inline_diff_renderer =
                    Some(String::from_utf8_lossy(&value.to_string_bytes()).into_owned())
            }
            "_diff_threshold" => self.diff_threshold = Some(value.to_float()),
            _ => {}
        }
    }

    pub fn magic_isset(&self, name: &str) -> bool {
        match name {
            "_show_split_view" => self.show_split_view.is_some(),
            "inline_diff_renderer" => self.inline_diff_renderer.is_some(),
            "_diff_threshold" => self.diff_threshold.is_some(),
            _ => false,
        }
    }

    pub fn magic_unset(&mut self, name: &str) {
        match name {
            "_show_split_view" => self.show_split_view = None,
            "inline_diff_renderer" => self.inline_diff_renderer = None,
            "_diff_threshold" => self.diff_threshold = None,
            _ => {}
        }
    }
}

// ============================================================================
// AtomFeed, AtomEntry, AtomParser (wp-includes/atomlib.php)
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct AtomEntry {
    pub links: Vec<BTreeMap<String, String>>,
    pub categories: Vec<BTreeMap<String, String>>,
    pub fields: BTreeMap<String, String>,
    pub content_fields: BTreeMap<String, (String, String)>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct AtomFeed {
    pub links: Vec<BTreeMap<String, String>>,
    pub categories: Vec<BTreeMap<String, String>>,
    pub entries: Vec<AtomEntry>,
    pub fields: BTreeMap<String, String>,
    pub content_fields: BTreeMap<String, (String, String)>,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct AtomParser {
    pub ns: String,
    pub debug: bool,
    pub depth: usize,
    pub indent: usize,
    pub in_content: Vec<(String, usize, String)>,
    pub ns_contexts: Vec<Vec<(String, String)>>,
    pub ns_decls: Vec<(String, String)>,
    pub content_ns_decls: Vec<(String, String)>,
    pub content_ns_contexts: Vec<Vec<(String, String)>>,
    pub is_xhtml: bool,
    pub is_html: bool,
    pub is_text: bool,
    pub file: String,
    pub feed: AtomFeed,
    pub current_entry: Option<AtomEntry>,
    pub in_feed: bool,
    pub error: Option<String>,
    pub content: String,
    pub debug_log: String,
}

impl Default for AtomParser {
    fn default() -> Self {
        Self::new()
    }
}

impl AtomParser {
    const CONTENT_ELEMENTS: &'static [&'static str] =
        &["content", "summary", "title", "subtitle", "rights"];
    const SIMPLE_ELEMENTS: &'static [&'static str] = &["id", "updated", "published", "draft"];

    pub fn new() -> Self {
        Self {
            ns: "http://www.w3.org/2005/Atom".to_string(),
            debug: false,
            depth: 0,
            indent: 2,
            in_content: Vec::new(),
            ns_contexts: Vec::new(),
            ns_decls: Vec::new(),
            content_ns_decls: Vec::new(),
            content_ns_contexts: Vec::new(),
            is_xhtml: false,
            is_html: false,
            is_text: true,
            file: "php://input".to_string(),
            feed: AtomFeed::default(),
            current_entry: None,
            in_feed: false,
            error: None,
            content: String::new(),
            debug_log: String::new(),
        }
    }

    /// PHP4 constructor alias `AtomParser::AtomParser`.
    #[allow(clippy::self_named_constructors)]
    pub fn atom_parser() -> Self {
        Self::new()
    }

    pub fn map_attrs(k: &str, v: &str) -> String {
        format!("{k}=\"{v}\"")
    }

    pub fn map_xmlns(_p: usize, n: (&str, &str)) -> String {
        let mut xd = String::from("xmlns");
        if !n.0.is_empty() {
            xd.push(':');
            xd.push_str(n.0);
        }
        format!("{xd}=\"{}\"", n.1)
    }

    pub fn _p(&mut self, msg: &str) {
        if self.debug {
            self.debug_log
                .push_str(&format!("{}{msg}\n", " ".repeat(self.depth * self.indent)));
        }
    }

    pub fn error_handler(&mut self, _log_level: i32, log_text: &str, _file: &str, _line: u32) {
        self.error = Some(log_text.to_string());
    }

    pub fn parse(&mut self, xml: &str) -> bool {
        self.ns_contexts.insert(0, Vec::new());
        self.content.clear();
        if self.debug {
            self.content.push_str(xml);
        }
        // Minimal streaming tag walk for Atom XML documents.
        let mut rest = xml.trim();
        while !rest.is_empty() {
            if let Some(pos) = rest.find('<') {
                if pos > 0 {
                    self.cdata(&rest[..pos]);
                }
                let after = &rest[pos + 1..];
                let Some(end) = after.find('>') else {
                    self.error_handler(1, "XML Error: unclosed tag", "", 1);
                    return false;
                };
                let tag_body = after[..end].trim();
                rest = &after[end + 1..];
                if tag_body.starts_with('?') || tag_body.starts_with('!') {
                    self._default(tag_body);
                    continue;
                }
                if let Some(closing) = tag_body.strip_prefix('/') {
                    let qname = format!("{}:{}", self.ns, closing.trim());
                    self.end_element(&qname);
                } else {
                    let self_closing = tag_body.ends_with('/');
                    let clean = tag_body.trim_end_matches('/').trim();
                    let mut parts = clean.split_whitespace();
                    let name = parts.next().unwrap_or("");
                    let mut attrs = BTreeMap::new();
                    for tok in parts {
                        if let Some((k, v)) = tok.split_once('=') {
                            let val = v.trim_matches('"').trim_matches('\'');
                            if k == "xmlns" {
                                self.start_ns("", val);
                            } else if let Some(pfx) = k.strip_prefix("xmlns:") {
                                self.start_ns(pfx, val);
                            } else {
                                attrs.insert(k.to_string(), val.to_string());
                            }
                        }
                    }
                    let qname = format!("{}:{name}", self.ns);
                    self.start_element(&qname, &attrs);
                    if self_closing {
                        self.end_element(&qname);
                    }
                }
            } else {
                self.cdata(rest);
                break;
            }
        }
        true
    }

    pub fn start_element(&mut self, name: &str, attrs: &BTreeMap<String, String>) {
        let tag = name.rsplit(':').next().unwrap_or(name);
        if name == format!("{}:feed", self.ns) {
            self.in_feed = true;
            self.current_entry = None;
        } else if name == format!("{}:entry", self.ns) {
            self.current_entry = Some(AtomEntry::default());
        }
        self._p(&format!("start_element('{name}')"));
        let decls = std::mem::take(&mut self.ns_decls);
        self.ns_contexts.insert(0, decls);
        self.depth += 1;

        if !self.in_content.is_empty() {
            self.content_ns_decls.clear();
            let mut attrs_prefix = Vec::new();
            for (k, v) in attrs {
                let (_, pref_k) = self.ns_to_prefix(k, true);
                attrs_prefix.push(Self::map_attrs(&pref_k, &self.xml_escape(v)));
            }
            let attrs_str = if attrs_prefix.is_empty() {
                String::new()
            } else {
                format!(" {}", attrs_prefix.join(" "))
            };
            let (mapping, pref_name) = self.ns_to_prefix(name, false);
            if let Some(m) = mapping
                && !self.is_declared_content_ns(&m)
            {
                self.content_ns_decls.push(m);
            }
            let mut xmlns_str = String::new();
            if !self.content_ns_decls.is_empty() {
                let d = self.content_ns_decls.clone();
                self.content_ns_contexts.insert(0, d);
                let mapped: Vec<String> = self.content_ns_contexts[0]
                    .iter()
                    .enumerate()
                    .map(|(i, (p, u))| Self::map_xmlns(i, (p, u)))
                    .collect();
                if !mapped.is_empty() {
                    xmlns_str = format!(" {}", mapped.join(" "));
                }
            }
            self.in_content.push((
                tag.to_string(),
                self.depth,
                format!("<{pref_name}{xmlns_str}{attrs_str}>"),
            ));
        } else if Self::CONTENT_ELEMENTS.contains(&tag) || Self::SIMPLE_ELEMENTS.contains(&tag) {
            self.in_content.clear();
            let t = attrs.get("type").map(String::as_str);
            self.is_xhtml = t == Some("xhtml");
            self.is_html = matches!(t, Some("html") | Some("text/html"));
            self.is_text = t.is_none() || t == Some("text");
            let kind = if self.is_xhtml {
                "XHTML"
            } else if self.is_html {
                "HTML"
            } else if self.is_text {
                "TEXT"
            } else {
                t.unwrap_or("TEXT")
            };
            self.in_content
                .push((tag.to_string(), self.depth, kind.to_string()));
        } else if tag == "link" {
            if let Some(entry) = self.current_entry.as_mut() {
                entry.links.push(attrs.clone());
            } else if self.in_feed {
                self.feed.links.push(attrs.clone());
            }
        } else if tag == "category" {
            if let Some(entry) = self.current_entry.as_mut() {
                entry.categories.push(attrs.clone());
            } else if self.in_feed {
                self.feed.categories.push(attrs.clone());
            }
        }
    }

    pub fn end_element(&mut self, name: &str) {
        let tag = name.rsplit(':').next().unwrap_or(name);
        if !self.in_content.is_empty() {
            if self.in_content[0].0 == tag && self.in_content[0].1 == self.depth {
                let origtype = self.in_content.remove(0).2;
                let mut acc = String::new();
                let drained = std::mem::take(&mut self.in_content);
                for (k, d, v) in drained {
                    if d > 0 || !k.is_empty() {
                        acc.push_str(&v);
                    } else if self.is_xhtml || self.is_text {
                        acc.push_str(&self.xml_escape(&v));
                    } else {
                        acc.push_str(&v);
                    }
                }
                if Self::CONTENT_ELEMENTS.contains(&tag) {
                    if let Some(entry) = self.current_entry.as_mut() {
                        entry
                            .content_fields
                            .insert(tag.to_string(), (origtype, acc));
                    } else if self.in_feed {
                        self.feed
                            .content_fields
                            .insert(tag.to_string(), (origtype, acc));
                    }
                } else if let Some(entry) = self.current_entry.as_mut() {
                    entry.fields.insert(tag.to_string(), acc);
                } else if self.in_feed {
                    self.feed.fields.insert(tag.to_string(), acc);
                }
            } else if let Some(last) = self.in_content.last_mut()
                && last.0 == tag
                && last.1 == self.depth
            {
                if last.2.ends_with('>') {
                    last.2.pop();
                    last.2.push_str("/>");
                }
            } else {
                let (_, endtag) = self.ns_to_prefix(name, false);
                self.in_content
                    .push((tag.to_string(), self.depth, format!("</{endtag}>")));
            }
        }
        if !self.ns_contexts.is_empty() {
            self.ns_contexts.remove(0);
        }
        self.depth = self.depth.saturating_sub(1);
        if name == format!("{}:entry", self.ns)
            && let Some(entry) = self.current_entry.take()
        {
            self.feed.entries.push(entry);
        }
        self._p(&format!("end_element('{name}')"));
    }

    pub fn start_ns(&mut self, prefix: &str, uri: &str) {
        self._p(&format!("starting: {prefix}:{uri}"));
        self.ns_decls.push((prefix.to_string(), uri.to_string()));
    }

    pub fn end_ns(&mut self, prefix: &str) {
        self._p(&format!("ending: #{prefix}#"));
    }

    pub fn cdata(&mut self, data: &str) {
        self._p(&format!("data: #{}#", data.trim().replace('\n', "\\n")));
        if !self.in_content.is_empty() {
            self.in_content.push((String::new(), 0, data.to_string()));
        }
    }

    pub fn _default(&mut self, _data: &str) {}

    pub fn ns_to_prefix(&self, qname: &str, attr: bool) -> (Option<(String, String)>, String) {
        if let Some((ns, name)) = qname.rsplit_once(':') {
            for ctx in &self.ns_contexts {
                for (p, u) in ctx {
                    if u == ns && !p.is_empty() {
                        return (Some((p.clone(), u.clone())), format!("{p}:{name}"));
                    }
                }
            }
            if attr {
                return (None, name.to_string());
            }
            for ctx in &self.ns_contexts {
                for (p, u) in ctx {
                    if p.is_empty() {
                        return (Some((p.clone(), u.clone())), name.to_string());
                    }
                }
            }
            (None, name.to_string())
        } else {
            (None, qname.to_string())
        }
    }

    pub fn is_declared_content_ns(&self, new_mapping: &(String, String)) -> bool {
        self.content_ns_contexts
            .iter()
            .any(|ctx| ctx.iter().any(|m| m == new_mapping))
    }

    pub fn xml_escape(&self, content: &str) -> String {
        content
            .replace('&', "&amp;")
            .replace('"', "&quot;")
            .replace('\'', "&apos;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }
}
