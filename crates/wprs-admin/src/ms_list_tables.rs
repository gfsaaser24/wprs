//! Multisite List Tables:
//! - `wp-admin/includes/class-wp-ms-sites-list-table.php` (`WP_MS_Sites_List_Table`, 32 symbols)
//! - `wp-admin/includes/class-wp-ms-themes-list-table.php` (`WP_MS_Themes_List_Table`, 27 non-dynamic symbols)
//! - `wp-admin/includes/class-wp-ms-users-list-table.php` (`WP_MS_Users_List_Table`, 29 symbols)

use crate::admin_extras::md5_hex;
use crate::upgrade_helpers::UpgradeDbContext;
use std::collections::BTreeMap;
use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

fn k(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn sv(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn str_from_val(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

fn esc_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#039;"),
            c => out.push(c),
        }
    }
    out
}

fn sanitize_html_class(class: &str) -> String {
    class
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect()
}

fn render_row_actions(actions: &PhpArray, always_visible: bool) -> String {
    let mut items = Vec::new();
    for (ak, av) in actions.iter() {
        let name = match ak {
            Key::String(s) => String::from_utf8_lossy(s).into_owned(),
            Key::Int(i) => i.to_string(),
        };
        let html = str_from_val(av);
        if !html.is_empty() {
            items.push((name, html));
        }
    }
    if items.is_empty() {
        return String::new();
    }
    let cls = if always_visible {
        "row-actions visible"
    } else {
        "row-actions"
    };
    let mut out = format!("<div class=\"{cls}\">");
    let count = items.len();
    for (i, (name, link)) in items.into_iter().enumerate() {
        let sep = if i + 1 < count { " | " } else { "" };
        out.push_str(&format!("<span class='{name}'>{link}{sep}</span>"));
    }
    out.push_str("</div>");
    out
}

fn format_mysql_date(mysql: &str, mode: &str) -> String {
    // Expects "YYYY-MM-DD HH:MM:SS"
    let date_part = mysql.split_whitespace().next().unwrap_or(mysql);
    let ymd = date_part.replace('-', "/");
    if mode == "list" {
        ymd
    } else {
        let time_part = mysql.split_whitespace().nth(1).unwrap_or("00:00:00");
        let mut t = time_part.split(':');
        let h24: u32 = t.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let min = t.next().unwrap_or("00");
        let sec = t.next().unwrap_or("00");
        let ampm = if h24 >= 12 { "pm" } else { "am" };
        let h12 = match h24 % 12 {
            0 => 12,
            h => h,
        };
        format!("{ymd} {h12}:{min}:{sec} {ampm}")
    }
}

// ============================================================================
// WP_MS_Sites_List_Table (32 symbols)
// ============================================================================

#[derive(Clone, Debug, Default)]
pub struct MsSiteRecord {
    pub blog_id: i64,
    pub site_id: i64,
    pub domain: String,
    pub path: String,
    pub registered: String,
    pub last_updated: String,
    pub public: bool,
    pub archived: bool,
    pub mature: bool,
    pub spam: bool,
    pub deleted: bool,
    pub blogname: String,
    pub blogdescription: String,
    pub user_count: i64,
}

impl MsSiteRecord {
    pub fn display_url(&self) -> String {
        format!("{}{}", self.domain, self.path)
            .trim_end_matches('/')
            .to_string()
    }
}

#[derive(Clone, Debug)]
pub struct WpMsSitesListTable {
    pub status_list: Vec<(&'static str, &'static str, &'static str)>,
    pub items: Vec<MsSiteRecord>,
    pub mode: String,
    pub is_subdomain: bool,
    pub requested_status: String,
    pub total_items: i64,
    pub per_page: i64,
}

impl Default for WpMsSitesListTable {
    fn default() -> Self {
        Self::new()
    }
}

impl WpMsSitesListTable {
    /// `WP_MS_Sites_List_Table::__construct()`.
    pub fn new() -> Self {
        Self {
            status_list: vec![
                ("archived", "site-archived", "Archived"),
                ("spam", "site-spammed", "Spam"),
                ("deleted", "site-deleted", "Flagged for Deletion"),
                ("mature", "site-mature", "Mature"),
            ],
            items: Vec::new(),
            mode: "list".to_string(),
            is_subdomain: false,
            requested_status: String::new(),
            total_items: 0,
            per_page: 20,
        }
    }

    /// `WP_MS_Sites_List_Table::ajax_user_can()`.
    pub fn ajax_user_can(&self, can_manage_sites: bool) -> bool {
        can_manage_sites
    }

    /// `WP_MS_Sites_List_Table::prepare_items()`.
    /// Fires filter `ms_sites_list_table_query_args`.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_items<C: UpgradeDbContext>(
        &mut self,
        ctx: &mut C,
        search: &str,
        orderby: &str,
        order: &str,
        status: &str,
        per_page: i64,
        pagenum: i64,
    ) -> PhpArray {
        self.per_page = per_page.max(1);
        self.requested_status = status.trim().to_string();
        let mut args = PhpArray::new();
        args.insert(k("number"), Value::Int(self.per_page));
        args.insert(
            k("offset"),
            Value::Int((pagenum.max(1) - 1) * self.per_page),
        );
        args.insert(k("network_id"), Value::Int(1));

        let s = search.trim();
        let wild = s.contains('*');
        let s_clean = s.trim_matches('*');
        if !s_clean.is_empty() {
            if !wild && s_clean.bytes().all(|b| b.is_ascii_digit()) {
                args.insert(k("ID"), sv(s_clean));
            } else {
                args.insert(k("search"), sv(s_clean));
                if !self.is_subdomain {
                    let mut cols = PhpArray::new();
                    cols.insert(Key::Int(0), sv("path"));
                    args.insert(k("search_columns"), Value::Array(cols));
                }
            }
        }
        let mapped_orderby = match orderby {
            "registered" => Some("registered"),
            "lastupdated" => Some("last_updated"),
            "blogname" => Some(if self.is_subdomain { "domain" } else { "path" }),
            "blog_id" => Some("id"),
            "" => None,
            other => Some(other),
        };
        match mapped_orderby {
            Some(ob) => {
                args.insert(k("orderby"), sv(ob));
                args.insert(
                    k("order"),
                    sv(if order.eq_ignore_ascii_case("DESC") {
                        "DESC"
                    } else {
                        "ASC"
                    }),
                );
            }
            None => {
                args.insert(k("orderby"), Value::Bool(false));
            }
        }
        args.insert(k("no_found_rows"), Value::Bool(false));
        if matches!(
            self.requested_status.as_str(),
            "public" | "archived" | "mature" | "spam" | "deleted"
        ) {
            args.insert(k(&self.requested_status), Value::Int(1));
        }

        let filtered = apply_filters(
            ctx,
            "ms_sites_list_table_query_args",
            Value::Array(args),
            &[],
        );
        match filtered {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        }
    }

    /// `WP_MS_Sites_List_Table::no_items()`.
    pub fn no_items(&self) -> &'static str {
        "No sites found."
    }

    /// `WP_MS_Sites_List_Table::get_views()`.
    pub fn get_views(&self, counts: &BTreeMap<String, i64>) -> PhpArray {
        let defs = [
            ("all", "All"),
            ("public", "Public"),
            ("archived", "Archived"),
            ("mature", "Mature"),
            ("spam", "Spam"),
            ("deleted", "Flagged for Deletion"),
        ];
        let mut out = PhpArray::new();
        for (status, label) in defs {
            let cnt = counts.get(status).copied().unwrap_or(0);
            if cnt > 0 {
                let url = if status == "all" {
                    "sites.php".to_string()
                } else {
                    format!("sites.php?status={status}")
                };
                let is_cur = self.requested_status == status
                    || (self.requested_status.is_empty() && status == "all");
                let cls = if is_cur {
                    " class=\"current\" aria-current=\"page\""
                } else {
                    ""
                };
                out.insert(
                    k(status),
                    sv(&format!(
                        "<a href=\"{url}\"{cls}>{label} <span class=\"count\">({cnt})</span></a>"
                    )),
                );
            }
        }
        out
    }

    /// `WP_MS_Sites_List_Table::get_bulk_actions()`.
    pub fn get_bulk_actions(&self, can_delete_sites: bool) -> PhpArray {
        let mut actions = PhpArray::new();
        if can_delete_sites {
            actions.insert(k("delete"), sv("Delete"));
        }
        actions.insert(k("spam"), sv("Mark as spam"));
        actions.insert(k("notspam"), sv("Not spam"));
        actions
    }

    /// `WP_MS_Sites_List_Table::pagination()`.
    pub fn pagination(&self, which: &str) -> String {
        let mut out = format!(
            "<div class='tablenav-pages one-page'><span class=\"displaying-num\">{} items</span></div>",
            self.total_items
        );
        if which == "top" {
            out.push_str(&format!(
                "<div class=\"view-switch\" data-mode=\"{}\"></div>",
                esc_html(&self.mode)
            ));
        }
        out
    }

    /// `WP_MS_Sites_List_Table::extra_tablenav()`.
    /// Fires `restrict_manage_sites` and `manage_sites_extra_tablenav`.
    pub fn extra_tablenav<C: UpgradeDbContext>(&self, ctx: &mut C, which: &str) -> String {
        let mut out = String::from("<div class=\"alignleft actions\">");
        if which == "top" {
            do_action(ctx, "restrict_manage_sites", &[sv(which)]);
        }
        out.push_str("</div>");
        do_action(ctx, "manage_sites_extra_tablenav", &[sv(which)]);
        out
    }

    /// `WP_MS_Sites_List_Table::get_columns()`.
    /// Fires filter `wpmu_blogs_columns`.
    pub fn get_columns<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        has_wpmublogsaction: bool,
    ) -> PhpArray {
        let mut cols = PhpArray::new();
        cols.insert(k("cb"), sv("<input type=\"checkbox\" />"));
        cols.insert(k("blogname"), sv("URL"));
        cols.insert(k("lastupdated"), sv("Last Updated"));
        cols.insert(k("registered"), sv("Registered"));
        cols.insert(k("users"), sv("Users"));
        if has_wpmublogsaction {
            cols.insert(k("plugins"), sv("Actions"));
        }
        match apply_filters(ctx, "wpmu_blogs_columns", Value::Array(cols), &[]) {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        }
    }

    /// `WP_MS_Sites_List_Table::get_sortable_columns()`.
    pub fn get_sortable_columns(&self) -> PhpArray {
        let (abbr, orderby_text) = if self.is_subdomain {
            ("Domain", "Table ordered by Site Domain Name.")
        } else {
            ("Path", "Table ordered by Site Path.")
        };
        let mut out = PhpArray::new();
        let make = |items: &[Value]| -> Value {
            let mut a = PhpArray::new();
            for (i, v) in items.iter().enumerate() {
                a.insert(Key::Int(i as i64), v.clone());
            }
            Value::Array(a)
        };
        out.insert(
            k("blogname"),
            make(&[
                sv("blogname"),
                Value::Bool(false),
                sv(abbr),
                sv(orderby_text),
            ]),
        );
        out.insert(
            k("lastupdated"),
            make(&[
                sv("lastupdated"),
                Value::Bool(true),
                sv("Last Updated"),
                sv("Table ordered by Last Updated."),
            ]),
        );
        out.insert(
            k("registered"),
            make(&[
                sv("blog_id"),
                Value::Bool(true),
                sv("Registered"),
                sv("Table ordered by Site Registered Date."),
                sv("desc"),
            ]),
        );
        out
    }

    /// `WP_MS_Sites_List_Table::column_cb()`.
    pub fn column_cb(&self, blog: &MsSiteRecord, is_main_site: bool) -> String {
        if is_main_site {
            return String::new();
        }
        let blogname = blog.display_url();
        format!(
            "<input type=\"checkbox\" id=\"blog_{0}\" name=\"allblogs[]\" value=\"{0}\" /><label for=\"blog_{0}\"><span class=\"screen-reader-text\">Select {blogname}</span></label>",
            blog.blog_id
        )
    }

    /// `WP_MS_Sites_List_Table::column_id()`.
    pub fn column_id(&self, blog: &MsSiteRecord) -> String {
        blog.blog_id.to_string()
    }

    /// `WP_MS_Sites_List_Table::column_blogname()`.
    pub fn column_blogname<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        blog: &MsSiteRecord,
        is_main_site: bool,
        network_admin_base: &str,
    ) -> String {
        let blogname = blog.display_url();
        let edit_url = format!(
            "{}/site-info.php?id={}",
            network_admin_base.trim_end_matches('/'),
            blog.blog_id
        );
        let states = self.site_states(ctx, blog, is_main_site);
        let mut out = format!(
            "<strong><a href=\"{}\" class=\"edit\">{blogname}</a>{states}</strong>",
            esc_html(&edit_url)
        );
        if self.mode != "list" {
            out.push_str(&format!(
                "<p>{} &#8211; <em>{}</em></p>",
                blog.blogname, blog.blogdescription
            ));
        }
        out
    }

    /// `WP_MS_Sites_List_Table::column_lastupdated()`.
    pub fn column_lastupdated(&self, blog: &MsSiteRecord) -> String {
        if blog.last_updated == "0000-00-00 00:00:00" {
            "Never".to_string()
        } else {
            format_mysql_date(&blog.last_updated, &self.mode)
        }
    }

    /// `WP_MS_Sites_List_Table::column_registered()`.
    pub fn column_registered(&self, blog: &MsSiteRecord) -> String {
        if blog.registered == "0000-00-00 00:00:00" {
            "&#x2014;".to_string()
        } else {
            format_mysql_date(&blog.registered, &self.mode)
        }
    }

    /// `WP_MS_Sites_List_Table::column_users()`.
    pub fn column_users(&self, blog: &MsSiteRecord, network_admin_base: &str) -> String {
        let url = format!(
            "{}/site-users.php?id={}",
            network_admin_base.trim_end_matches('/'),
            blog.blog_id
        );
        format!("<a href=\"{}\">{}</a>", esc_html(&url), blog.user_count)
    }

    /// `WP_MS_Sites_List_Table::column_plugins()`.
    /// Fires action `wpmublogsaction`.
    pub fn column_plugins<C: UpgradeDbContext>(&self, ctx: &mut C, blog: &MsSiteRecord) {
        do_action(ctx, "wpmublogsaction", &[Value::Int(blog.blog_id)]);
    }

    /// `WP_MS_Sites_List_Table::column_default()`.
    /// Fires action `manage_sites_custom_column`.
    pub fn column_default<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        blog: &MsSiteRecord,
        column_name: &str,
    ) {
        do_action(
            ctx,
            "manage_sites_custom_column",
            &[sv(column_name), Value::Int(blog.blog_id)],
        );
    }

    /// `WP_MS_Sites_List_Table::display_rows()`.
    pub fn display_rows<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        network_admin_base: &str,
    ) -> String {
        let mut out = String::new();
        for blog in &self.items {
            let mut cls = "";
            for &(st, css, _) in &self.status_list {
                let active = match st {
                    "archived" => blog.archived,
                    "spam" => blog.spam,
                    "deleted" => blog.deleted,
                    "mature" => blog.mature,
                    _ => false,
                };
                if active {
                    cls = css;
                }
            }
            if cls.is_empty() {
                out.push_str("<tr>");
            } else {
                out.push_str(&format!("<tr class='{cls}'>"));
            }
            let is_main = blog.blog_id == 1;
            out.push_str(&format!(
                "<th scope=\"row\" class=\"check-column\">{}</th>",
                self.column_cb(blog, is_main)
            ));
            out.push_str(&format!(
                "<td class=\"blogname column-blogname has-row-actions column-primary\">{}{}</td>",
                self.column_blogname(ctx, blog, is_main, network_admin_base),
                self.handle_row_actions(
                    ctx,
                    blog,
                    "blogname",
                    "blogname",
                    is_main,
                    true,
                    network_admin_base
                )
            ));
            out.push_str(&format!(
                "<td class=\"lastupdated column-lastupdated\">{}</td>",
                self.column_lastupdated(blog)
            ));
            out.push_str(&format!(
                "<td class=\"registered column-registered\">{}</td>",
                self.column_registered(blog)
            ));
            out.push_str(&format!(
                "<td class=\"users column-users\">{}</td>",
                self.column_users(blog, network_admin_base)
            ));
            out.push_str("</tr>");
        }
        out
    }

    /// `WP_MS_Sites_List_Table::site_states()`.
    /// Fires filter `display_site_states`.
    pub fn site_states<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        blog: &MsSiteRecord,
        is_main_site: bool,
    ) -> String {
        let mut states = PhpArray::new();
        if is_main_site {
            states.insert(k("main"), sv("Main"));
        }
        for &(st, css, label) in &self.status_list {
            let is_set = match st {
                "archived" => blog.archived,
                "spam" => blog.spam,
                "deleted" => blog.deleted,
                "mature" => blog.mature,
                _ => false,
            };
            if is_set && self.requested_status != st {
                states.insert(k(css), sv(label));
            }
        }
        let filtered = apply_filters(
            ctx,
            "display_site_states",
            Value::Array(states),
            &[Value::Int(blog.blog_id)],
        );
        let mut items = Vec::new();
        if let Value::Array(arr) = filtered {
            for (_, v) in arr.iter() {
                items.push(str_from_val(v));
            }
        }
        if items.is_empty() {
            return String::new();
        }
        let mut out = String::from(" &mdash; ");
        let count = items.len();
        for (i, st) in items.into_iter().enumerate() {
            let suffix = if i + 1 < count { ", " } else { "" };
            out.push_str(&format!("<span class='post-state'>{st}{suffix}</span>"));
        }
        out
    }

    /// `WP_MS_Sites_List_Table::get_default_primary_column_name()`.
    pub fn get_default_primary_column_name(&self) -> &'static str {
        "blogname"
    }

    /// `WP_MS_Sites_List_Table::handle_row_actions()`.
    /// Fires filter `manage_sites_action_links`.
    #[allow(clippy::too_many_arguments)]
    pub fn handle_row_actions<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        blog: &MsSiteRecord,
        column_name: &str,
        primary: &str,
        is_main_site: bool,
        can_delete: bool,
        network_admin_base: &str,
    ) -> String {
        if primary != column_name {
            return String::new();
        }
        let blogname = blog.display_url();
        let base = network_admin_base.trim_end_matches('/');
        let mut actions = PhpArray::new();
        actions.insert(
            k("edit"),
            sv(&format!(
                "<a href=\"{}\">Edit</a>",
                esc_html(&format!("{base}/site-info.php?id={}", blog.blog_id))
            )),
        );
        actions.insert(
            k("backend"),
            sv(&format!(
                "<a href=\"http://{}{}/wp-admin/\" class=\"edit\">Dashboard</a>",
                blog.domain,
                blog.path.trim_end_matches('/')
            )),
        );
        if !is_main_site {
            if blog.deleted {
                actions.insert(
                    k("activate"),
                    sv(&format!(
                        "<a href=\"{base}/sites.php?action=confirm&amp;action2=activateblog&amp;id={}\">Remove Deletion Flag</a>",
                        blog.blog_id
                    )),
                );
            } else {
                actions.insert(
                    k("deactivate"),
                    sv(&format!(
                        "<a href=\"{base}/sites.php?action=confirm&amp;action2=deactivateblog&amp;id={}\">Flag for Deletion</a>",
                        blog.blog_id
                    )),
                );
            }
            if blog.archived {
                actions.insert(
                    k("unarchive"),
                    sv(&format!(
                        "<a href=\"{base}/sites.php?action=confirm&amp;action2=unarchiveblog&amp;id={}\">Unarchive</a>",
                        blog.blog_id
                    )),
                );
            } else {
                actions.insert(
                    k("archive"),
                    sv(&format!(
                        "<a href=\"{base}/sites.php?action=confirm&amp;action2=archiveblog&amp;id={}\">Archive</a>",
                        blog.blog_id
                    )),
                );
            }
            if blog.spam {
                actions.insert(
                    k("unspam"),
                    sv(&format!(
                        "<a href=\"{base}/sites.php?action=confirm&amp;action2=unspamblog&amp;id={}\">Not Spam</a>",
                        blog.blog_id
                    )),
                );
            } else {
                actions.insert(
                    k("spam"),
                    sv(&format!(
                        "<a href=\"{base}/sites.php?action=confirm&amp;action2=spamblog&amp;id={}\">Spam</a>",
                        blog.blog_id
                    )),
                );
            }
            if can_delete {
                actions.insert(
                    k("delete"),
                    sv(&format!(
                        "<a href=\"{base}/sites.php?action=confirm&amp;action2=deleteblog&amp;id={}\">Delete Permanently</a>",
                        blog.blog_id
                    )),
                );
            }
        }
        actions.insert(
            k("visit"),
            sv(&format!(
                "<a href=\"http://{}{}\" rel=\"bookmark\">Visit</a>",
                blog.domain, blog.path
            )),
        );
        let filtered = apply_filters(
            ctx,
            "manage_sites_action_links",
            Value::Array(actions),
            &[Value::Int(blog.blog_id), sv(&blogname)],
        );
        match filtered {
            Value::Array(a) => render_row_actions(&a, false),
            _ => String::new(),
        }
    }

    /// `WP_MS_Sites_List_Table::get_primary_column_aria_label()`.
    pub fn get_primary_column_aria_label(&self, blog: &MsSiteRecord) -> String {
        let trimmed = blog.blogname.trim();
        if !trimmed.is_empty() {
            trimmed.to_string()
        } else {
            blog.display_url()
        }
    }
}

// ============================================================================
// WP_MS_Themes_List_Table (27 non-dynamic symbols)
// ============================================================================

#[derive(Clone, Debug, Default)]
pub struct MsThemeRecord {
    pub stylesheet: String,
    pub template: String,
    pub name: String,
    pub description: String,
    pub author: String,
    pub author_uri: String,
    pub theme_uri: String,
    pub version: String,
    pub parent_name: Option<String>,
    pub network_allowed: bool,
    pub site_allowed: bool,
    pub has_update: bool,
    pub update_supported: bool,
    pub auto_update_enabled: bool,
    pub error_message: Option<String>,
}

#[derive(Clone, Debug)]
pub struct WpMsThemesListTable {
    pub site_id: i64,
    pub is_site_themes: bool,
    pub has_items: bool,
    pub show_autoupdates: bool,
    pub status: String,
    pub items: Vec<MsThemeRecord>,
    pub totals: BTreeMap<String, usize>,
    pub orderby: String,
    pub order: String,
    pub search_term: String,
}

impl Default for WpMsThemesListTable {
    fn default() -> Self {
        Self::new(false, 0, true, "all")
    }
}

impl WpMsThemesListTable {
    /// `WP_MS_Themes_List_Table::__construct()`.
    pub fn new(
        is_site_themes: bool,
        site_id: i64,
        show_autoupdates: bool,
        requested_status: &str,
    ) -> Self {
        let valid_status = if matches!(
            requested_status,
            "all"
                | "enabled"
                | "disabled"
                | "upgrade"
                | "search"
                | "broken"
                | "auto-update-enabled"
                | "auto-update-disabled"
        ) {
            requested_status
        } else {
            "all"
        };
        Self {
            site_id: if is_site_themes { site_id } else { 0 },
            is_site_themes,
            has_items: false,
            show_autoupdates: show_autoupdates && !is_site_themes,
            status: valid_status.to_string(),
            items: Vec::new(),
            totals: BTreeMap::new(),
            orderby: String::new(),
            order: String::new(),
            search_term: String::new(),
        }
    }

    /// `WP_MS_Themes_List_Table::get_table_classes()`.
    pub fn get_table_classes(&self) -> Vec<&'static str> {
        vec!["widefat", "plugins"]
    }

    /// `WP_MS_Themes_List_Table::ajax_user_can()`.
    pub fn ajax_user_can(&self, can_manage_sites: bool, can_manage_network_themes: bool) -> bool {
        if self.is_site_themes {
            can_manage_sites
        } else {
            can_manage_network_themes
        }
    }

    /// `WP_MS_Themes_List_Table::prepare_items()`.
    /// Fires filter `all_themes`.
    pub fn prepare_items<C: UpgradeDbContext>(
        &mut self,
        ctx: &mut C,
        all_themes: Vec<MsThemeRecord>,
        search: &str,
        orderby: &str,
        order: &str,
    ) {
        self.search_term = search.to_string();
        self.orderby = orderby.to_string();
        self.order = order.to_ascii_uppercase();

        let mut theme_keys = PhpArray::new();
        for t in &all_themes {
            theme_keys.insert(k(&t.stylesheet), sv(&t.name));
        }
        let _ = apply_filters(ctx, "all_themes", Value::Array(theme_keys), &[]);

        let mut list_all = Vec::new();
        let mut list_enabled = Vec::new();
        let mut list_disabled = Vec::new();
        let mut list_upgrade = Vec::new();
        let mut list_broken = Vec::new();
        let mut list_auto_on = Vec::new();
        let mut list_auto_off = Vec::new();

        for t in all_themes {
            if t.error_message.is_some() {
                if !self.is_site_themes {
                    list_broken.push(t);
                }
                continue;
            }
            if self.is_site_themes && t.network_allowed {
                continue;
            }
            let allowed = if self.is_site_themes {
                t.site_allowed
            } else {
                t.network_allowed
            };
            if t.has_update && !self.is_site_themes {
                list_upgrade.push(t.clone());
            }
            if allowed {
                list_enabled.push(t.clone());
            } else {
                list_disabled.push(t.clone());
            }
            if self.show_autoupdates {
                if t.auto_update_enabled && t.update_supported {
                    list_auto_on.push(t.clone());
                } else {
                    list_auto_off.push(t.clone());
                }
            }
            list_all.push(t);
        }

        let mut list_search = Vec::new();
        if !self.search_term.is_empty() {
            self.status = "search".to_string();
            for t in list_all.iter().chain(list_broken.iter()) {
                if self.search_callback(t) {
                    list_search.push(t.clone());
                }
            }
        }

        self.totals.clear();
        self.totals.insert("all".into(), list_all.len());
        self.totals.insert("search".into(), list_search.len());
        self.totals.insert("enabled".into(), list_enabled.len());
        self.totals.insert("disabled".into(), list_disabled.len());
        self.totals.insert("upgrade".into(), list_upgrade.len());
        self.totals.insert("broken".into(), list_broken.len());
        if self.show_autoupdates {
            self.totals
                .insert("auto-update-enabled".into(), list_auto_on.len());
            self.totals
                .insert("auto-update-disabled".into(), list_auto_off.len());
        }

        self.has_items = !list_all.is_empty();
        let selected = match self.status.as_str() {
            "search" => list_search,
            "enabled" if !list_enabled.is_empty() => list_enabled,
            "disabled" if !list_disabled.is_empty() => list_disabled,
            "upgrade" if !list_upgrade.is_empty() => list_upgrade,
            "broken" if !list_broken.is_empty() => list_broken,
            "auto-update-enabled" if !list_auto_on.is_empty() => list_auto_on,
            "auto-update-disabled" if !list_auto_off.is_empty() => list_auto_off,
            _ => {
                if self.status != "search" {
                    self.status = "all".to_string();
                }
                list_all
            }
        };
        let mut items = selected;
        items.sort_by_key(|a| a.name.to_ascii_lowercase());
        if !self.orderby.is_empty() {
            if self.orderby.eq_ignore_ascii_case("name") {
                if self.order == "ASC" {
                    items.reverse();
                }
            } else {
                let ob = self.orderby.clone();
                let ord = self.order.clone();
                items.sort_by(|a, b| Self::order_callback_with(a, b, &ob, &ord));
            }
        }
        self.items = items;
    }

    /// `WP_MS_Themes_List_Table::_search_callback()`.
    pub fn search_callback(&self, theme: &MsThemeRecord) -> bool {
        let needle = self.search_term.to_ascii_lowercase();
        if needle.is_empty() {
            return true;
        }
        [
            &theme.name,
            &theme.description,
            &theme.author,
            &theme.author_uri,
            &theme.stylesheet,
            &theme.template,
        ]
        .iter()
        .any(|field| field.to_ascii_lowercase().contains(&needle))
    }

    /// `WP_MS_Themes_List_Table::_order_callback()`.
    pub fn order_callback(&self, a: &MsThemeRecord, b: &MsThemeRecord) -> std::cmp::Ordering {
        Self::order_callback_with(a, b, &self.orderby, &self.order)
    }

    fn order_callback_with(
        a: &MsThemeRecord,
        b: &MsThemeRecord,
        orderby: &str,
        order: &str,
    ) -> std::cmp::Ordering {
        fn field<'a>(t: &'a MsThemeRecord, key: &str) -> &'a str {
            match key {
                "description" => t.description.as_str(),
                "author" => t.author.as_str(),
                "version" => t.version.as_str(),
                _ => t.name.as_str(),
            }
        }
        let key = orderby.to_ascii_lowercase();
        if order.eq_ignore_ascii_case("DESC") {
            field(b, &key).cmp(field(a, &key))
        } else {
            field(a, &key).cmp(field(b, &key))
        }
    }

    /// `WP_MS_Themes_List_Table::no_items()`.
    pub fn no_items(&self) -> &'static str {
        if self.has_items {
            "No themes found."
        } else {
            "No themes are currently available."
        }
    }

    /// `WP_MS_Themes_List_Table::get_columns()`.
    pub fn get_columns(&self) -> PhpArray {
        let mut cols = PhpArray::new();
        cols.insert(k("cb"), sv("<input type=\"checkbox\" />"));
        cols.insert(k("name"), sv("Theme"));
        cols.insert(k("description"), sv("Description"));
        if self.show_autoupdates {
            cols.insert(k("auto-updates"), sv("Automatic Updates"));
        }
        cols
    }

    /// `WP_MS_Themes_List_Table::get_sortable_columns()`.
    pub fn get_sortable_columns(&self) -> PhpArray {
        let mut out = PhpArray::new();
        let mut item = PhpArray::new();
        item.insert(Key::Int(0), sv("name"));
        item.insert(Key::Int(1), Value::Bool(false));
        item.insert(Key::Int(2), sv("Theme"));
        item.insert(Key::Int(3), sv("Table ordered by Theme Name."));
        item.insert(Key::Int(4), sv("asc"));
        out.insert(k("name"), Value::Array(item));
        out
    }

    /// `WP_MS_Themes_List_Table::get_primary_column_name()`.
    pub fn get_primary_column_name(&self) -> &'static str {
        "name"
    }

    /// `WP_MS_Themes_List_Table::get_views()`.
    pub fn get_views(&self) -> PhpArray {
        let defs = [
            ("all", "All"),
            ("enabled", "Enabled"),
            ("disabled", "Disabled"),
            ("upgrade", "Update Available"),
            ("broken", "Broken"),
            ("auto-update-enabled", "Auto-updates Enabled"),
            ("auto-update-disabled", "Auto-updates Disabled"),
        ];
        let mut out = PhpArray::new();
        for (ty, label) in defs {
            let count = self.totals.get(ty).copied().unwrap_or(0);
            if count == 0 {
                continue;
            }
            let url = if self.is_site_themes {
                format!("site-themes.php?id={}&amp;theme_status={ty}", self.site_id)
            } else {
                format!("themes.php?theme_status={ty}")
            };
            let cls = if self.status == ty {
                " class=\"current\" aria-current=\"page\""
            } else {
                ""
            };
            out.insert(
                k(ty),
                sv(&format!(
                    "<a href=\"{url}\"{cls}>{label} <span class=\"count\">({count})</span></a>"
                )),
            );
        }
        out
    }

    /// `WP_MS_Themes_List_Table::get_bulk_actions()`.
    pub fn get_bulk_actions(&self, can_update: bool, can_delete: bool) -> PhpArray {
        let mut actions = PhpArray::new();
        if self.status != "enabled" {
            actions.insert(
                k("enable-selected"),
                sv(if self.is_site_themes {
                    "Enable"
                } else {
                    "Network Enable"
                }),
            );
        }
        if self.status != "disabled" {
            actions.insert(
                k("disable-selected"),
                sv(if self.is_site_themes {
                    "Disable"
                } else {
                    "Network Disable"
                }),
            );
        }
        if !self.is_site_themes {
            if can_update {
                actions.insert(k("update-selected"), sv("Update"));
            }
            if can_delete {
                actions.insert(k("delete-selected"), sv("Delete"));
            }
        }
        if self.show_autoupdates {
            if self.status != "auto-update-enabled" {
                actions.insert(k("enable-auto-update-selected"), sv("Enable Auto-updates"));
            }
            if self.status != "auto-update-disabled" {
                actions.insert(
                    k("disable-auto-update-selected"),
                    sv("Disable Auto-updates"),
                );
            }
        }
        actions
    }

    /// `WP_MS_Themes_List_Table::column_cb()`.
    pub fn column_cb(&self, theme: &MsThemeRecord) -> String {
        let checkbox_id = format!("checkbox_{}", md5_hex(theme.name.as_bytes()));
        format!(
            "<input type=\"checkbox\" name=\"checked[]\" value=\"{}\" id=\"{checkbox_id}\" /><label for=\"{checkbox_id}\" ><span class=\"screen-reader-text\">Select {}</span></label>",
            esc_html(&theme.stylesheet),
            esc_html(&theme.name)
        )
    }

    /// `WP_MS_Themes_List_Table::column_name()`.
    /// Fires filters `theme_action_links` and `theme_action_links_{stylesheet}`.
    pub fn column_name<C: HookContext>(
        &self,
        ctx: &mut C,
        theme: &MsThemeRecord,
        can_delete: bool,
        active_stylesheet: &str,
        active_template: &str,
    ) -> String {
        let allowed = if self.is_site_themes {
            theme.site_allowed
        } else {
            theme.network_allowed
        };
        let mut actions = PhpArray::new();
        if !allowed {
            if theme.error_message.is_none() {
                let label = if self.is_site_themes {
                    "Enable"
                } else {
                    "Network Enable"
                };
                actions.insert(
                    k("enable"),
                    sv(&format!(
                        "<a href=\"themes.php?action=enable&amp;theme={}\" class=\"edit\" aria-label=\"{label} {}\">{label}</a>",
                        esc_html(&theme.stylesheet),
                        esc_html(&theme.name)
                    )),
                );
            }
        } else {
            let label = if self.is_site_themes {
                "Disable"
            } else {
                "Network Disable"
            };
            actions.insert(
                k("disable"),
                sv(&format!(
                    "<a href=\"themes.php?action=disable&amp;theme={}\" aria-label=\"{label} {}\">{label}</a>",
                    esc_html(&theme.stylesheet),
                    esc_html(&theme.name)
                )),
            );
        }
        if !allowed
            && !self.is_site_themes
            && can_delete
            && active_stylesheet != theme.stylesheet
            && active_template != theme.stylesheet
        {
            actions.insert(
                k("delete"),
                sv(&format!(
                    "<a href=\"themes.php?action=delete-selected&amp;checked[]={}\" class=\"delete\" aria-label=\"Delete {}\">Delete</a>",
                    esc_html(&theme.stylesheet),
                    esc_html(&theme.name)
                )),
            );
        }
        let filtered = apply_filters(
            ctx,
            "theme_action_links",
            Value::Array(actions),
            &[sv(&theme.stylesheet), sv(&self.status)],
        );
        let dyn_hook = format!("theme_action_links_{}", theme.stylesheet);
        let filtered = apply_filters(
            ctx,
            &dyn_hook,
            filtered,
            &[sv(&theme.stylesheet), sv(&self.status)],
        );
        match filtered {
            Value::Array(a) => render_row_actions(&a, true),
            _ => String::new(),
        }
    }

    /// `WP_MS_Themes_List_Table::column_description()`.
    /// Fires filter `theme_row_meta`.
    pub fn column_description<C: HookContext>(&self, ctx: &mut C, theme: &MsThemeRecord) -> String {
        let allowed = if self.is_site_themes {
            theme.site_allowed
        } else {
            theme.network_allowed
        };
        let mut cls = if !allowed { "inactive" } else { "active" }.to_string();
        if self.totals.get("upgrade").copied().unwrap_or(0) > 0 && theme.has_update {
            cls.push_str(" update");
        }
        let mut meta = PhpArray::new();
        let mut idx = 0i64;
        if !theme.version.is_empty() {
            meta.insert(Key::Int(idx), sv(&format!("Version {}", theme.version)));
            idx += 1;
        }
        meta.insert(Key::Int(idx), sv(&format!("By {}", theme.author)));
        idx += 1;
        if !theme.theme_uri.is_empty() {
            meta.insert(
                Key::Int(idx),
                sv(&format!(
                    "<a href=\"{}\" aria-label=\"Visit theme site for {}\">Visit Theme Site</a>",
                    esc_html(&theme.theme_uri),
                    esc_html(&theme.name)
                )),
            );
            idx += 1;
        }
        if let Some(ref parent) = theme.parent_name {
            meta.insert(
                Key::Int(idx),
                sv(&format!("Child theme of <strong>{parent}</strong>")),
            );
        }
        let filtered = apply_filters(
            ctx,
            "theme_row_meta",
            Value::Array(meta),
            &[sv(&theme.stylesheet), sv(&theme.name), sv(&self.status)],
        );
        let mut parts = Vec::new();
        if let Value::Array(arr) = filtered {
            for (_, v) in arr.iter() {
                parts.push(str_from_val(v));
            }
        }
        format!(
            "<div class='theme-description'><p>{}</p></div><div class='{cls} second theme-version-author-uri'>{}</div>",
            theme.description,
            parts.join(" | ")
        )
    }

    /// `WP_MS_Themes_List_Table::column_autoupdates()`.
    /// Fires filter `theme_auto_update_setting_html`.
    pub fn column_autoupdates<C: HookContext>(&self, ctx: &mut C, theme: &MsThemeRecord) -> String {
        let html = if !theme.update_supported {
            "<span class=\"label\"></span>".to_string()
        } else if theme.auto_update_enabled {
            format!(
                "<a href=\"themes.php?action=disable-auto-update&amp;theme={}\" class=\"toggle-auto-update aria-button-if-js\" data-wp-action=\"disable\"><span class=\"dashicons dashicons-update spin hidden\" aria-hidden=\"true\"></span><span class=\"label\">Disable auto-updates</span></a>",
                esc_html(&theme.stylesheet)
            )
        } else {
            format!(
                "<a href=\"themes.php?action=enable-auto-update&amp;theme={}\" class=\"toggle-auto-update aria-button-if-js\" data-wp-action=\"enable\"><span class=\"dashicons dashicons-update spin hidden\" aria-hidden=\"true\"></span><span class=\"label\">Enable auto-updates</span></a>",
                esc_html(&theme.stylesheet)
            )
        };
        let filtered = apply_filters(
            ctx,
            "theme_auto_update_setting_html",
            sv(&html),
            &[sv(&theme.stylesheet), sv(&theme.name)],
        );
        format!(
            "{}<div class=\"notice notice-error notice-alt inline hidden\"><p></p></div>",
            str_from_val(&filtered)
        )
    }

    /// `WP_MS_Themes_List_Table::column_default()`.
    /// Fires action `manage_themes_custom_column`.
    pub fn column_default<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        theme: &MsThemeRecord,
        column_name: &str,
    ) {
        do_action(
            ctx,
            "manage_themes_custom_column",
            &[sv(column_name), sv(&theme.stylesheet), sv(&theme.name)],
        );
    }

    /// `WP_MS_Themes_List_Table::single_row_columns()`.
    pub fn single_row_columns<C: HookContext>(&self, ctx: &mut C, theme: &MsThemeRecord) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "<td class=\"check-column\">{}</td>",
            self.column_cb(theme)
        ));
        out.push_str(&format!(
            "<th scope='row' class='theme-title column-primary' aria-label='{}'><strong>{}</strong>{}</th>",
            esc_html(&theme.name),
            esc_html(&theme.name),
            self.column_name(ctx, theme, true, "", "")
        ));
        out.push_str(&format!(
            "<td class='column-description desc'>{}</td>",
            self.column_description(ctx, theme)
        ));
        if self.show_autoupdates {
            out.push_str(&format!(
                "<td class='column-auto-updates'>{}</td>",
                self.column_autoupdates(ctx, theme)
            ));
        }
        out
    }

    /// `WP_MS_Themes_List_Table::single_row()`.
    /// Fires actions `after_theme_row` and `after_theme_row_{stylesheet}`.
    pub fn single_row<C: HookContext>(&self, ctx: &mut C, theme: &MsThemeRecord) -> String {
        let allowed = if self.is_site_themes {
            theme.site_allowed
        } else {
            theme.network_allowed
        };
        let mut cls = if !allowed { "inactive" } else { "active" }.to_string();
        if self.totals.get("upgrade").copied().unwrap_or(0) > 0 && theme.has_update {
            cls.push_str(" update");
        }
        let row = format!(
            "<tr class=\"{}\" data-slug=\"{}\">{}</tr>",
            esc_html(&cls),
            esc_html(&theme.stylesheet),
            self.single_row_columns(ctx, theme)
        );
        do_action(
            ctx,
            "after_theme_row",
            &[sv(&theme.stylesheet), sv(&theme.name), sv(&self.status)],
        );
        let dyn_hook = format!("after_theme_row_{}", theme.stylesheet);
        do_action(
            ctx,
            &dyn_hook,
            &[sv(&theme.stylesheet), sv(&theme.name), sv(&self.status)],
        );
        row
    }

    /// `WP_MS_Themes_List_Table::display_rows()`.
    pub fn display_rows<C: HookContext>(&self, ctx: &mut C) -> String {
        let mut out = String::new();
        for theme in &self.items {
            out.push_str(&self.single_row(ctx, theme));
        }
        out
    }
}

// ============================================================================
// WP_MS_Users_List_Table (29 symbols)
// ============================================================================

#[derive(Clone, Debug, Default)]
pub struct MsUserSiteRecord {
    pub userblog_id: i64,
    pub site_id: i64,
    pub domain: String,
    pub path: String,
    pub spam: bool,
    pub mature: bool,
    pub deleted: bool,
    pub archived: bool,
}

#[derive(Clone, Debug, Default)]
pub struct MsUserRecord {
    pub id: i64,
    pub user_login: String,
    pub user_email: String,
    pub first_name: String,
    pub last_name: String,
    pub user_registered: String,
    pub spam: bool,
    pub deleted: bool,
    pub is_super_admin: bool,
    pub sites: Vec<MsUserSiteRecord>,
}

#[derive(Clone, Debug)]
pub struct WpMsUsersListTable {
    pub items: Vec<MsUserRecord>,
    pub mode: String,
    pub role: String,
    pub usersearch: String,
    pub total_items: i64,
    pub per_page: i64,
}

impl Default for WpMsUsersListTable {
    fn default() -> Self {
        Self::new()
    }
}

impl WpMsUsersListTable {
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            mode: "list".to_string(),
            role: String::new(),
            usersearch: String::new(),
            total_items: 0,
            per_page: 20,
        }
    }

    /// `WP_MS_Users_List_Table::ajax_user_can()`.
    pub fn ajax_user_can(&self, can_manage_network_users: bool) -> bool {
        can_manage_network_users
    }

    /// `WP_MS_Users_List_Table::prepare_items()`.
    /// Fires filter `users_list_table_query_args`.
    pub fn prepare_items<C: UpgradeDbContext>(
        &mut self,
        ctx: &mut C,
        search: &str,
        role: &str,
        per_page: i64,
        paged: i64,
        super_admins: &[String],
    ) -> PhpArray {
        self.usersearch = search.trim().to_string();
        self.role = role.to_string();
        self.per_page = per_page.max(1);

        let mut args = PhpArray::new();
        args.insert(k("number"), Value::Int(self.per_page));
        args.insert(k("offset"), Value::Int((paged.max(1) - 1) * self.per_page));
        let wrapped_search = if self.usersearch.is_empty() {
            String::new()
        } else {
            format!("*{}*", self.usersearch.trim_matches('*'))
        };
        args.insert(k("search"), sv(&wrapped_search));
        args.insert(k("blog_id"), Value::Int(0));
        args.insert(k("fields"), sv("all_with_meta"));
        if self.role == "super" {
            let mut sa = PhpArray::new();
            for (i, s) in super_admins.iter().enumerate() {
                sa.insert(Key::Int(i as i64), sv(s));
            }
            args.insert(k("login__in"), Value::Array(sa));
        }

        match apply_filters(ctx, "users_list_table_query_args", Value::Array(args), &[]) {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        }
    }

    /// `WP_MS_Users_List_Table::get_bulk_actions()`.
    pub fn get_bulk_actions(&self, can_delete_users: bool) -> PhpArray {
        let mut actions = PhpArray::new();
        if can_delete_users {
            actions.insert(k("delete"), sv("Delete"));
        }
        actions.insert(k("spam"), sv("Mark as spam"));
        actions.insert(k("notspam"), sv("Not spam"));
        actions
    }

    /// `WP_MS_Users_List_Table::no_items()`.
    pub fn no_items(&self) -> &'static str {
        "No users found."
    }

    /// `WP_MS_Users_List_Table::get_views()`.
    pub fn get_views(
        &self,
        total_users: i64,
        total_admins: i64,
        network_admin_base: &str,
    ) -> PhpArray {
        let base = network_admin_base.trim_end_matches('/');
        let mut out = PhpArray::new();
        let all_cls = if self.role != "super" {
            " class=\"current\" aria-current=\"page\""
        } else {
            ""
        };
        out.insert(
            k("all"),
            sv(&format!(
                "<a href=\"{base}/users.php\"{all_cls}>All <span class=\"count\">({total_users})</span></a>"
            )),
        );
        let sa_label = if total_admins == 1 {
            "Super Admin"
        } else {
            "Super Admins"
        };
        let sa_cls = if self.role == "super" {
            " class=\"current\" aria-current=\"page\""
        } else {
            ""
        };
        out.insert(
            k("super"),
            sv(&format!(
                "<a href=\"{base}/users.php?role=super\"{sa_cls}>{sa_label} <span class=\"count\">({total_admins})</span></a>"
            )),
        );
        out
    }

    /// `WP_MS_Users_List_Table::pagination()`.
    pub fn pagination(&self, which: &str) -> String {
        let mut out = format!(
            "<div class='tablenav-pages one-page'><span class=\"displaying-num\">{} items</span></div>",
            self.total_items
        );
        if which == "top" {
            out.push_str(&format!(
                "<div class=\"view-switch\" data-mode=\"{}\"></div>",
                esc_html(&self.mode)
            ));
        }
        out
    }

    /// `WP_MS_Users_List_Table::get_columns()`.
    /// Fires filter `wpmu_users_columns`.
    pub fn get_columns<C: UpgradeDbContext>(&self, ctx: &mut C) -> PhpArray {
        let mut cols = PhpArray::new();
        cols.insert(k("cb"), sv("<input type=\"checkbox\" />"));
        cols.insert(k("username"), sv("Username"));
        cols.insert(k("name"), sv("Name"));
        cols.insert(k("email"), sv("Email"));
        cols.insert(k("registered"), sv("Registered"));
        cols.insert(k("blogs"), sv("Sites"));
        match apply_filters(ctx, "wpmu_users_columns", Value::Array(cols), &[]) {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        }
    }

    /// `WP_MS_Users_List_Table::get_sortable_columns()`.
    pub fn get_sortable_columns(&self) -> PhpArray {
        let make = |items: &[Value]| -> Value {
            let mut a = PhpArray::new();
            for (i, v) in items.iter().enumerate() {
                a.insert(Key::Int(i as i64), v.clone());
            }
            Value::Array(a)
        };
        let mut out = PhpArray::new();
        out.insert(
            k("username"),
            make(&[
                sv("login"),
                Value::Bool(false),
                sv("Username"),
                sv("Table ordered by Username."),
                sv("asc"),
            ]),
        );
        out.insert(
            k("name"),
            make(&[
                sv("name"),
                Value::Bool(false),
                sv("Name"),
                sv("Table ordered by Name."),
            ]),
        );
        out.insert(
            k("email"),
            make(&[
                sv("email"),
                Value::Bool(false),
                sv("E-mail"),
                sv("Table ordered by E-mail."),
            ]),
        );
        out.insert(
            k("registered"),
            make(&[
                sv("id"),
                Value::Bool(false),
                sv("Registered"),
                sv("Table ordered by User Registered Date."),
            ]),
        );
        out
    }

    /// `WP_MS_Users_List_Table::column_cb()`.
    pub fn column_cb(&self, user: &MsUserRecord) -> String {
        if user.is_super_admin {
            return String::new();
        }
        format!(
            "<input type=\"checkbox\" id=\"blog_{0}\" name=\"allusers[]\" value=\"{0}\" /><label for=\"blog_{0}\"><span class=\"screen-reader-text\">Select {1}</span></label>",
            user.id,
            esc_html(&user.user_login)
        )
    }

    /// `WP_MS_Users_List_Table::column_id()`.
    pub fn column_id(&self, user: &MsUserRecord) -> String {
        user.id.to_string()
    }

    /// `WP_MS_Users_List_Table::column_username()`.
    pub fn column_username(&self, user: &MsUserRecord, can_edit: bool, edit_url: &str) -> String {
        let link = if can_edit {
            format!(
                "<a href=\"{}\">{}</a>",
                esc_html(edit_url),
                esc_html(&user.user_login)
            )
        } else {
            esc_html(&user.user_login)
        };
        let sa = if user.is_super_admin {
            " &mdash; Super Admin"
        } else {
            ""
        };
        format!("<strong>{link}{sa}</strong>")
    }

    /// `WP_MS_Users_List_Table::column_name()`.
    pub fn column_name(&self, user: &MsUserRecord) -> String {
        match (!user.first_name.is_empty(), !user.last_name.is_empty()) {
            (true, true) => format!("{} {}", user.first_name, user.last_name),
            (true, false) => user.first_name.clone(),
            (false, true) => user.last_name.clone(),
            (false, false) => {
                "<span aria-hidden=\"true\">&#8212;</span><span class=\"screen-reader-text\">Unknown</span>".to_string()
            }
        }
    }

    /// `WP_MS_Users_List_Table::column_email()`.
    pub fn column_email(&self, user: &MsUserRecord) -> String {
        format!(
            "<a href='mailto:{}'>{}</a>",
            esc_html(&user.user_email),
            user.user_email
        )
    }

    /// `WP_MS_Users_List_Table::column_registered()`.
    pub fn column_registered(&self, user: &MsUserRecord) -> String {
        format_mysql_date(&user.user_registered, &self.mode)
    }

    /// `WP_MS_Users_List_Table::_column_blogs()`.
    pub fn render_column_blogs<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        user: &MsUserRecord,
        classes: &str,
        data: &str,
        primary: &str,
        network_admin_base: &str,
    ) -> String {
        format!(
            "<td class=\"{classes} has-row-actions\" {data}>{}{}</td>",
            self.column_blogs(ctx, user, network_admin_base),
            self.handle_row_actions(
                ctx,
                user,
                "blogs",
                primary,
                false,
                false,
                network_admin_base
            )
        )
    }

    /// `WP_MS_Users_List_Table::column_blogs()`.
    /// Fires filters `ms_user_list_site_class` and `ms_user_list_site_actions`.
    pub fn column_blogs<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        user: &MsUserRecord,
        network_admin_base: &str,
    ) -> String {
        let base = network_admin_base.trim_end_matches('/');
        let mut out = String::new();
        for site in &user.sites {
            let mut cls_arr = PhpArray::new();
            cls_arr.insert(Key::Int(0), sv(&format!("site-{}", site.site_id)));
            let filtered_cls = apply_filters(
                ctx,
                "ms_user_list_site_class",
                Value::Array(cls_arr),
                &[
                    Value::Int(site.userblog_id),
                    Value::Int(site.site_id),
                    Value::Int(user.id),
                ],
            );
            let mut classes = Vec::new();
            if let Value::Array(arr) = filtered_cls {
                for (_, v) in arr.iter() {
                    let s = sanitize_html_class(&str_from_val(v));
                    if !s.is_empty() && !classes.contains(&s) {
                        classes.push(s);
                    }
                }
            }
            if classes.is_empty() {
                out.push_str("<span>");
            } else {
                out.push_str(&format!(
                    "<span class=\"{}\">",
                    esc_html(&classes.join(" "))
                ));
            }
            let path = if site.path == "/" {
                ""
            } else {
                site.path.as_str()
            };
            out.push_str(&format!(
                "<a href=\"{base}/site-info.php?id={}\">{}{path}</a> <small class=\"row-actions\">",
                site.userblog_id, site.domain
            ));
            let mut actions = PhpArray::new();
            actions.insert(
                k("edit"),
                sv(&format!(
                    "<a href=\"{base}/site-info.php?id={}\">Edit</a>",
                    site.userblog_id
                )),
            );
            let mut vcls = String::new();
            if site.spam {
                vcls.push_str("site-spammed ");
            }
            if site.mature {
                vcls.push_str("site-mature ");
            }
            if site.deleted {
                vcls.push_str("site-deleted ");
            }
            if site.archived {
                vcls.push_str("site-archived ");
            }
            actions.insert(
                k("view"),
                sv(&format!(
                    "<a class=\"{vcls}\" href=\"http://{}{}\">View</a>",
                    site.domain, site.path
                )),
            );
            let filtered_actions = apply_filters(
                ctx,
                "ms_user_list_site_actions",
                Value::Array(actions),
                &[Value::Int(site.userblog_id)],
            );
            if let Value::Array(arr) = filtered_actions {
                let items: Vec<(String, String)> = arr
                    .iter()
                    .map(|(ak, av)| {
                        let name = match ak {
                            Key::String(s) => String::from_utf8_lossy(s).into_owned(),
                            Key::Int(i) => i.to_string(),
                        };
                        (name, str_from_val(av))
                    })
                    .collect();
                let count = items.len();
                for (i, (name, link)) in items.into_iter().enumerate() {
                    let sep = if i + 1 < count { " | " } else { "" };
                    out.push_str(&format!("<span class='{name}'>{link}{sep}</span>"));
                }
            }
            out.push_str("</small></span><br />");
        }
        out
    }

    /// `WP_MS_Users_List_Table::column_default()`.
    /// Fires filters `manage_users_custom_column` and `manage_users-network_custom_column`.
    pub fn column_default<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        user: &MsUserRecord,
        column_name: &str,
    ) -> String {
        let step1 = apply_filters(
            ctx,
            "manage_users_custom_column",
            sv(""),
            &[sv(column_name), Value::Int(user.id)],
        );
        let step2 = apply_filters(
            ctx,
            "manage_users-network_custom_column",
            step1,
            &[sv(column_name), Value::Int(user.id)],
        );
        str_from_val(&step2)
    }

    /// `WP_MS_Users_List_Table::display_rows()`.
    pub fn display_rows<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        network_admin_base: &str,
    ) -> String {
        let mut out = String::new();
        for user in &self.items {
            let mut classes = Vec::new();
            if user.spam {
                classes.push("site-spammed");
            }
            if user.deleted {
                classes.push("site-deleted");
            }
            out.push_str(&format!(
                "<tr id=\"user-{}\" class=\"{}\">",
                user.id,
                classes.join(" ")
            ));
            out.push_str(&format!(
                "<th scope=\"row\" class=\"check-column\">{}</th>",
                self.column_cb(user)
            ));
            out.push_str(&format!(
                "<td class=\"username column-username has-row-actions column-primary\">{}{}</td>",
                self.column_username(
                    user,
                    true,
                    &format!("{network_admin_base}/user-edit.php?user_id={}", user.id)
                ),
                self.handle_row_actions(
                    ctx,
                    user,
                    "username",
                    "username",
                    true,
                    true,
                    network_admin_base
                )
            ));
            out.push_str(&format!(
                "<td class=\"name column-name\">{}</td>",
                self.column_name(user)
            ));
            out.push_str(&format!(
                "<td class=\"email column-email\">{}</td>",
                self.column_email(user)
            ));
            out.push_str(&format!(
                "<td class=\"registered column-registered\">{}</td>",
                self.column_registered(user)
            ));
            out.push_str(&self.render_column_blogs(
                ctx,
                user,
                "blogs column-blogs",
                "data-colname=\"Sites\"",
                "username",
                network_admin_base,
            ));
            out.push_str("</tr>");
        }
        out
    }

    /// `WP_MS_Users_List_Table::get_default_primary_column_name()`.
    pub fn get_default_primary_column_name(&self) -> &'static str {
        "username"
    }

    /// `WP_MS_Users_List_Table::handle_row_actions()`.
    /// Fires filter `ms_user_row_actions`.
    #[allow(clippy::too_many_arguments)]
    pub fn handle_row_actions<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        user: &MsUserRecord,
        column_name: &str,
        primary: &str,
        can_edit: bool,
        can_delete: bool,
        network_admin_base: &str,
    ) -> String {
        if primary != column_name {
            return String::new();
        }
        let base = network_admin_base.trim_end_matches('/');
        let mut actions = PhpArray::new();
        if can_edit {
            actions.insert(
                k("edit"),
                sv(&format!(
                    "<a href=\"{base}/user-edit.php?user_id={}\">Edit</a>",
                    user.id
                )),
            );
        }
        if can_delete && !user.is_super_admin {
            actions.insert(
                k("delete"),
                sv(&format!(
                    "<a href=\"{base}/users.php?action=deleteuser&amp;id={}\" class=\"delete\">Delete</a>",
                    user.id
                )),
            );
        }
        let filtered = apply_filters(
            ctx,
            "ms_user_row_actions",
            Value::Array(actions),
            &[Value::Int(user.id)],
        );
        match filtered {
            Value::Array(a) => render_row_actions(&a, false),
            _ => String::new(),
        }
    }

    /// `WP_MS_Users_List_Table::get_primary_column_aria_label()`.
    pub fn get_primary_column_aria_label(&self, user: &MsUserRecord) -> String {
        user.user_login.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ms_list_tables_defaults_and_columns() {
        let sites = WpMsSitesListTable::new();
        assert_eq!(sites.no_items(), "No sites found.");
        assert_eq!(sites.get_default_primary_column_name(), "blogname");
        assert_eq!(sites.status_list.len(), 4);

        let themes = WpMsThemesListTable::new(false, 0, true, "bogus");
        assert_eq!(themes.status, "all");
        assert_eq!(themes.get_table_classes(), vec!["widefat", "plugins"]);
        assert_eq!(themes.get_primary_column_name(), "name");
        assert_eq!(themes.no_items(), "No themes are currently available.");

        let users = WpMsUsersListTable::new();
        assert_eq!(users.no_items(), "No users found.");
        assert_eq!(users.get_default_primary_column_name(), "username");
        let rec = MsUserRecord {
            id: 2,
            user_login: "alice".into(),
            user_email: "alice@example.test".into(),
            first_name: "Alice".into(),
            last_name: "Smith".into(),
            user_registered: "2026-01-15 14:05:00".into(),
            ..Default::default()
        };
        assert_eq!(users.column_name(&rec), "Alice Smith");
        assert_eq!(users.column_registered(&rec), "2026/01/15");
        assert_eq!(users.get_primary_column_aria_label(&rec), "alice");
    }
}
