//! `wp-admin/includes/class-wp-plugins-list-table.php` (`WP_Plugins_List_Table`).
//!
//! Ported from pinned WordPress 7.1.4 (33 symbols total):
//! - Class: `WP_Plugins_List_Table`
//! - Methods (22): `__construct`, `get_table_classes`, `ajax_user_can`,
//!   `prepare_items`, `_search_callback`, `_order_callback`, `no_items`,
//!   `search_box`, `get_columns`, `get_sortable_columns`, `get_views`,
//!   `get_bulk_actions`, `bulk_actions`, `extra_tablenav`, `current_action`,
//!   `display_rows`, `single_row`, `get_primary_column_name`,
//!   `add_dependents_to_dependency_plugin_row`,
//!   `add_dependencies_to_dependent_plugin_row`,
//!   `get_dependency_view_details_link`, `get_view_details_link`.
//! - Hooks (10 non-dynamic + 3 dynamic): `all_plugins`, `show_advanced_plugins`,
//!   `show_network_active_plugins`, `plugins_list`, `plugins_list_status_text`,
//!   `network_admin_plugin_action_links`, `plugin_action_links`,
//!   `plugin_row_meta`, `after_plugin_row_meta`,
//!   `plugin_auto_update_setting_html`, `manage_plugins_custom_column`,
//!   `after_plugin_row`.

use crate::admin_extras::md5_hex;
use crate::upgrade_helpers::UpgradeDbContext;
use std::collections::{BTreeMap, HashMap};
use wprs_hooks::{apply_filters, do_action};
use wprs_model::ModelError;
use wprs_options as options;
use wprs_options::site_transients;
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

fn strip_tags_basic(s: &str) -> String {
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

fn number_format_int(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

fn urlencode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Dependency metadata for `WP_Plugin_Dependencies` helpers used by `WP_Plugins_List_Table`.
#[derive(Debug, Clone, Default)]
pub struct PluginDepInfo {
    pub dependent_names: HashMap<String, Vec<String>>,
    pub dependency_names: HashMap<String, Vec<(String, String)>>,
    pub dependency_data: HashMap<String, (String, String)>, // slug -> (name, version)
    pub unmet_dependencies: Vec<String>,
}

/// Configuration & request state for [`WpPluginsListTable`].
#[derive(Debug, Clone)]
pub struct PluginsTableConfig {
    pub screen_id: String,
    pub in_network_admin: bool,
    pub is_multisite: bool,
    pub plugin_status: String,
    pub search: String,
    pub orderby: String,
    pub order: String,
    pub page: usize,
    pub per_page: usize,
    pub auto_updates_enabled: bool,
    pub can_activate_plugins: bool,
    pub can_update_plugins: bool,
    pub can_delete_plugins: bool,
    pub can_install_plugins: bool,
    pub can_manage_network_plugins: bool,
    pub admin_base_url: String,
    pub network_admin_base_url: String,
    pub abspath: String,
    pub wp_content_dir: String,
    pub wpmu_plugin_dir: String,
    pub clear_recent_list_posted: bool,
    pub request_action: Option<String>,
    pub active_plugins: Vec<String>,
    pub network_active_plugins: Vec<String>,
    pub paused_plugins: Vec<String>,
    pub extra_columns: Vec<(String, String)>,
    pub deps: PluginDepInfo,
}

impl Default for PluginsTableConfig {
    fn default() -> Self {
        Self {
            screen_id: "plugins".to_owned(),
            in_network_admin: false,
            is_multisite: false,
            plugin_status: "all".to_owned(),
            search: String::new(),
            orderby: String::new(),
            order: String::new(),
            page: 1,
            per_page: 999,
            auto_updates_enabled: true,
            can_activate_plugins: true,
            can_update_plugins: true,
            can_delete_plugins: true,
            can_install_plugins: true,
            can_manage_network_plugins: false,
            admin_base_url: "http://example.test/wp-admin".to_owned(),
            network_admin_base_url: "http://example.test/wp-admin".to_owned(),
            abspath: "/var/www/html/".to_owned(),
            wp_content_dir: "/var/www/html/wp-content".to_owned(),
            wpmu_plugin_dir: "/var/www/html/wp-content/mu-plugins".to_owned(),
            clear_recent_list_posted: false,
            request_action: None,
            active_plugins: Vec::new(),
            network_active_plugins: Vec::new(),
            paused_plugins: Vec::new(),
            extra_columns: Vec::new(),
            deps: PluginDepInfo::default(),
        }
    }
}

/// Port of `WP_Plugins_List_Table` (`wp-admin/includes/class-wp-plugins-list-table.php`).
#[derive(Debug, Clone)]
pub struct WpPluginsListTable {
    pub cfg: PluginsTableConfig,
    pub status: String,
    pub page: usize,
    pub show_autoupdates: bool,
    pub plugins_by_status: BTreeMap<String, Vec<(String, PhpArray)>>,
    pub totals: BTreeMap<String, usize>,
    pub items: Vec<(String, PhpArray)>,
    pub total_items: usize,
}

impl WpPluginsListTable {
    /// `WP_Plugins_List_Table::__construct()`.
    pub fn new(cfg: PluginsTableConfig) -> Self {
        let status = if cfg.plugin_status.is_empty() {
            "all".to_owned()
        } else {
            sanitize_key_basic(&cfg.plugin_status)
        };
        let page = cfg.page.max(1);
        let show_autoupdates = cfg.auto_updates_enabled
            && cfg.can_update_plugins
            && (!cfg.is_multisite || cfg.in_network_admin);
        Self {
            cfg,
            status,
            page,
            show_autoupdates,
            plugins_by_status: BTreeMap::new(),
            totals: BTreeMap::new(),
            items: Vec::new(),
            total_items: 0,
        }
    }

    /// `WP_Plugins_List_Table::get_table_classes()`.
    pub fn get_table_classes(&self) -> Vec<String> {
        vec!["widefat".to_owned(), "plugins".to_owned()]
    }

    /// `WP_Plugins_List_Table::ajax_user_can()`.
    pub fn ajax_user_can(&self) -> bool {
        self.cfg.can_activate_plugins
    }

    /// `WP_Plugins_List_Table::get_primary_column_name()`.
    pub fn get_primary_column_name(&self) -> &'static str {
        "name"
    }

    /// `WP_Plugins_List_Table::get_sortable_columns()`.
    pub fn get_sortable_columns(&self) -> Vec<(String, String)> {
        Vec::new()
    }

    /// `WP_Plugins_List_Table::_search_callback()`.
    pub fn search_callback(&self, plugin: &PhpArray) -> bool {
        let needle = self.cfg.search.to_ascii_lowercase();
        if needle.is_empty() {
            return true;
        }
        for (_, v) in plugin.iter() {
            if let Value::String(b) = v {
                let text = strip_tags_basic(&String::from_utf8_lossy(b)).to_ascii_lowercase();
                if text.contains(&needle) {
                    return true;
                }
            }
        }
        false
    }

    /// `WP_Plugins_List_Table::_order_callback()`.
    pub fn order_callback(&self, plugin_a: &PhpArray, plugin_b: &PhpArray) -> std::cmp::Ordering {
        let field = if self.cfg.orderby.is_empty() {
            "Name".to_owned()
        } else {
            let mut chs = self.cfg.orderby.chars();
            match chs.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chs.as_str()),
                None => "Name".to_owned(),
            }
        };
        let a = plugin_a
            .get(&key(&field))
            .map(val_to_string)
            .unwrap_or_default();
        let b = plugin_b
            .get(&key(&field))
            .map(val_to_string)
            .unwrap_or_default();
        if a == b {
            return std::cmp::Ordering::Equal;
        }
        let cmp = a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase());
        if self.cfg.order.eq_ignore_ascii_case("DESC") {
            cmp.reverse()
        } else {
            cmp
        }
    }

    /// `WP_Plugins_List_Table::prepare_items()`.
    pub fn prepare_items<C: UpgradeDbContext>(
        &mut self,
        ctx: &mut C,
        raw_all_plugins: PhpArray,
        mu_plugins: PhpArray,
        dropins: PhpArray,
        now: i64,
    ) -> Result<(), ModelError> {
        let all_val = apply_filters(ctx, "all_plugins", Value::Array(raw_all_plugins), &[]);
        let all_plugins = match all_val {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        };

        let mut groups: PhpArray = PhpArray::new();
        for g in [
            "all",
            "search",
            "active",
            "inactive",
            "recently_activated",
            "upgrade",
            "mustuse",
            "dropins",
            "paused",
        ] {
            groups.insert(key(g), Value::Array(PhpArray::new()));
        }
        groups.insert(key("all"), Value::Array(all_plugins.clone()));

        let auto_updates: Vec<String> = if self.show_autoupdates {
            groups.insert(key("auto-update-enabled"), Value::Array(PhpArray::new()));
            groups.insert(key("auto-update-disabled"), Value::Array(PhpArray::new()));
            match options::get(ctx, "auto_update_plugins", None)? {
                Value::Array(a) => a.iter().map(|(_, v)| val_to_string(v)).collect(),
                _ => Vec::new(),
            }
        } else {
            Vec::new()
        };

        if !self.cfg.is_multisite
            || (self.cfg.in_network_admin && self.cfg.can_manage_network_plugins)
        {
            if apply_filters(
                ctx,
                "show_advanced_plugins",
                Value::Bool(true),
                &[str_val("mustuse")],
            )
            .to_bool()
            {
                groups.insert(key("mustuse"), Value::Array(mu_plugins));
            }
            if apply_filters(
                ctx,
                "show_advanced_plugins",
                Value::Bool(true),
                &[str_val("dropins")],
            )
            .to_bool()
            {
                groups.insert(key("dropins"), Value::Array(dropins));
            }
        }

        let show_network_active = if !self.cfg.in_network_admin {
            apply_filters(
                ctx,
                "show_network_active_plugins",
                Value::Bool(self.cfg.can_manage_network_plugins),
                &[],
            )
            .to_bool()
        } else {
            false
        };

        let mut recently_activated = match options::get(ctx, "recently_activated", None)? {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        };
        let mut kept_recent = PhpArray::new();
        for (rk, rv) in recently_activated.iter() {
            if let Value::Int(t) = rv
                && *t + 7 * 86400 >= now
            {
                kept_recent.insert(rk.clone(), Value::Int(*t));
            }
        }
        recently_activated = kept_recent;

        let plugin_info = site_transients::get(ctx, "update_plugins")?;
        let response_map = match &plugin_info {
            Value::Object { properties, .. } | Value::Array(properties) => {
                match properties.get(&key("response")) {
                    Some(Value::Array(a)) => Some(a.clone()),
                    _ => None,
                }
            }
            _ => None,
        };

        let mut active_arr = PhpArray::new();
        let mut inactive_arr = PhpArray::new();
        let mut recent_arr = PhpArray::new();
        let mut upgrade_arr = PhpArray::new();
        let mut paused_arr = PhpArray::new();
        let mut au_en_arr = PhpArray::new();
        let mut au_dis_arr = PhpArray::new();
        let mut updated_all = PhpArray::new();

        for (pk, pv) in all_plugins.iter() {
            let pf = match pk {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(n) => n.to_string(),
            };
            let mut pdata = match pv {
                Value::Array(a) => a.clone(),
                _ => PhpArray::new(),
            };
            let has_update = response_map
                .as_ref()
                .is_some_and(|r| r.get(&key(&pf)).is_some());
            if has_update && self.cfg.can_update_plugins {
                pdata.insert(key("update"), Value::Bool(true));
                pdata.insert(key("update-supported"), Value::Bool(true));
                upgrade_arr.insert(key(&pf), Value::Array(pdata.clone()));
            } else if pdata.get(&key("update-supported")).is_none() {
                pdata.insert(key("update-supported"), Value::Bool(false));
            }

            let is_active = if self.cfg.in_network_admin {
                self.cfg.network_active_plugins.contains(&pf)
            } else {
                self.cfg.active_plugins.contains(&pf)
            };
            let is_net_active = self.cfg.network_active_plugins.contains(&pf);

            if !self.cfg.in_network_admin && is_net_active {
                if show_network_active {
                    active_arr.insert(key(&pf), Value::Array(pdata.clone()));
                    updated_all.insert(key(&pf), Value::Array(pdata.clone()));
                }
            } else if is_active {
                active_arr.insert(key(&pf), Value::Array(pdata.clone()));
                updated_all.insert(key(&pf), Value::Array(pdata.clone()));
                if !self.cfg.in_network_admin && self.cfg.paused_plugins.contains(&pf) {
                    paused_arr.insert(key(&pf), Value::Array(pdata.clone()));
                }
            } else {
                if recently_activated.get(&key(&pf)).is_some() {
                    recent_arr.insert(key(&pf), Value::Array(pdata.clone()));
                }
                inactive_arr.insert(key(&pf), Value::Array(pdata.clone()));
                updated_all.insert(key(&pf), Value::Array(pdata.clone()));
            }

            if self.show_autoupdates {
                let upd_sup = pdata
                    .get(&key("update-supported"))
                    .is_some_and(Value::to_bool);
                let enabled = auto_updates.contains(&pf) && upd_sup;
                if enabled {
                    au_en_arr.insert(key(&pf), Value::Array(pdata.clone()));
                } else {
                    au_dis_arr.insert(key(&pf), Value::Array(pdata.clone()));
                }
            }
        }

        groups.insert(key("all"), Value::Array(updated_all.clone()));
        groups.insert(key("active"), Value::Array(active_arr));
        groups.insert(key("inactive"), Value::Array(inactive_arr));
        groups.insert(key("recently_activated"), Value::Array(recent_arr));
        groups.insert(key("upgrade"), Value::Array(upgrade_arr));
        groups.insert(key("paused"), Value::Array(paused_arr));
        if self.show_autoupdates {
            groups.insert(key("auto-update-enabled"), Value::Array(au_en_arr));
            groups.insert(key("auto-update-disabled"), Value::Array(au_dis_arr));
        }

        if !self.cfg.search.is_empty() {
            self.status = "search".to_owned();
            let mut search_arr = PhpArray::new();
            for (pk, pv) in updated_all.iter() {
                if let Value::Array(pa) = pv
                    && self.search_callback(pa)
                {
                    search_arr.insert(pk.clone(), Value::Array(pa.clone()));
                }
            }
            groups.insert(key("search"), Value::Array(search_arr));
        }

        let filtered_groups = apply_filters(ctx, "plugins_list", Value::Array(groups), &[]);
        self.plugins_by_status.clear();
        self.totals.clear();
        if let Value::Array(fg) = filtered_groups {
            for (gk, gv) in fg.iter() {
                let gname = match gk {
                    Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                    Key::Int(n) => n.to_string(),
                };
                let mut vec_items = Vec::new();
                if let Value::Array(ga) = gv {
                    for (pk, pv) in ga.iter() {
                        let pf = match pk {
                            Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                            Key::Int(n) => n.to_string(),
                        };
                        let pd = match pv {
                            Value::Array(a) => a.clone(),
                            _ => PhpArray::new(),
                        };
                        vec_items.push((pf, pd));
                    }
                }
                self.totals.insert(gname.clone(), vec_items.len());
                self.plugins_by_status.insert(gname, vec_items);
            }
        }

        if self
            .plugins_by_status
            .get(&self.status)
            .is_none_or(Vec::is_empty)
            && self.status != "all"
            && self.status != "search"
        {
            self.status = "all".to_owned();
        }

        let mut selected = self
            .plugins_by_status
            .get(&self.status)
            .cloned()
            .unwrap_or_default();
        self.total_items = selected.len();
        selected.sort_by(|(_, a), (_, b)| self.order_callback(a, b));

        let per_page = self.cfg.per_page.max(1);
        let start = (self.page.saturating_sub(1)) * per_page;
        if selected.len() > per_page {
            selected = selected.into_iter().skip(start).take(per_page).collect();
        }
        self.items = selected;
        Ok(())
    }

    /// `WP_Plugins_List_Table::no_items()`.
    pub fn no_items<C: UpgradeDbContext>(&self, ctx: &mut C) -> String {
        if !self.cfg.search.is_empty() {
            let s = esc_html_basic(&self.cfg.search);
            let mut out = format!("No plugins found for: <strong>{s}</strong>.");
            if !self.cfg.is_multisite && self.cfg.can_install_plugins {
                let base = self.cfg.admin_base_url.trim_end_matches('/');
                let url = esc_url_display(
                    ctx,
                    &format!(
                        "{base}/plugin-install.php?tab=search&s={}",
                        urlencode_component(&s)
                    ),
                );
                out.push_str(&format!(
                    " <a href=\"{url}\">Search for plugins in the WordPress Plugin Directory.</a>"
                ));
            }
            out
        } else if self
            .plugins_by_status
            .get("all")
            .is_some_and(|v| !v.is_empty())
        {
            "No plugins found.".to_owned()
        } else {
            "No plugins are currently available.".to_owned()
        }
    }

    /// `WP_Plugins_List_Table::search_box()`.
    pub fn search_box(&self, text: &str, input_id: &str) -> String {
        if self.cfg.search.is_empty() && self.items.is_empty() {
            return String::new();
        }
        let iid = format!("{input_id}-search-input");
        let mut out = String::new();
        if !self.cfg.orderby.is_empty() {
            out.push_str(&format!(
                "<input type=\"hidden\" name=\"orderby\" value=\"{}\" />",
                esc_html_basic(&self.cfg.orderby)
            ));
        }
        if !self.cfg.order.is_empty() {
            out.push_str(&format!(
                "<input type=\"hidden\" name=\"order\" value=\"{}\" />",
                esc_html_basic(&self.cfg.order)
            ));
        }
        out.push_str(&format!(
            "\t\t<p class=\"search-box\">\n\t\t\t<label for=\"{}\">{text}</label>\n\t\t\t<input type=\"search\" id=\"{}\" class=\"wp-filter-search\" name=\"s\" value=\"{}\" />\n\t\t\t<input type=\"submit\" id=\"search-submit\" class=\"button hide-if-js\" value=\"{}\"  />\t\t</p>\n\t\t",
            esc_html_basic(&iid),
            esc_html_basic(&iid),
            esc_html_basic(&self.cfg.search),
            esc_html_basic(text),
        ));
        out
    }

    /// `WP_Plugins_List_Table::get_columns()`.
    pub fn get_columns(&self) -> Vec<(String, String)> {
        let is_adv = self.status == "mustuse" || self.status == "dropins";
        let mut cols = vec![
            (
                "cb".to_owned(),
                if is_adv {
                    String::new()
                } else {
                    "<input type=\"checkbox\" />".to_owned()
                },
            ),
            ("name".to_owned(), "Plugin".to_owned()),
            ("description".to_owned(), "Description".to_owned()),
        ];
        if self.show_autoupdates && !is_adv {
            cols.push(("auto-updates".to_owned(), "Automatic Updates".to_owned()));
        }
        for (ck, cl) in &self.cfg.extra_columns {
            cols.push((ck.clone(), cl.clone()));
        }
        cols
    }

    /// `WP_Plugins_List_Table::get_views()`.
    pub fn get_views<C: UpgradeDbContext>(&self, ctx: &mut C) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for (kind, &count) in &self.totals {
            if count == 0 || kind == "search" {
                continue;
            }
            let num = number_format_int(count);
            let label = match kind.as_str() {
                "all" => format!("All <span class=\"count\">({num})</span>"),
                "active" => format!("Active <span class=\"count\">({num})</span>"),
                "recently_activated" => {
                    format!("Recently Active <span class=\"count\">({num})</span>")
                }
                "inactive" => format!("Inactive <span class=\"count\">({num})</span>"),
                "mustuse" => format!("Must-Use <span class=\"count\">({num})</span>"),
                "dropins" => {
                    let word = if count == 1 { "Drop-in" } else { "Drop-ins" };
                    format!("{word} <span class=\"count\">({num})</span>")
                }
                "paused" => format!("Paused <span class=\"count\">({num})</span>"),
                "upgrade" => format!("Update Available <span class=\"count\">({num})</span>"),
                "auto-update-enabled" => {
                    format!("Auto-updates Enabled <span class=\"count\">({num})</span>")
                }
                "auto-update-disabled" => {
                    format!("Auto-updates Disabled <span class=\"count\">({num})</span>")
                }
                other => {
                    let filtered = apply_filters(
                        ctx,
                        "plugins_list_status_text",
                        str_val(""),
                        &[Value::Int(count as i64), str_val(other)],
                    );
                    let txt = match filtered {
                        Value::String(b) if !b.is_empty() => {
                            String::from_utf8_lossy(&b).into_owned()
                        }
                        _ => other.to_owned(),
                    };
                    format!(
                        "{} <span class=\"count\">({num})</span>",
                        esc_html_basic(&txt)
                    )
                }
            };
            let current_attrs = if kind == &self.status {
                " class=\"current\" aria-current=\"page\""
            } else {
                ""
            };
            let link =
                format!("<a href=\"plugins.php?plugin_status={kind}\"{current_attrs}>{label}</a>");
            out.insert(kind.clone(), link);
        }
        out
    }

    /// `WP_Plugins_List_Table::get_bulk_actions()`.
    pub fn get_bulk_actions(&self) -> Vec<(String, String)> {
        let mut actions = Vec::new();
        if self.status != "active" {
            actions.push((
                "activate-selected".to_owned(),
                if self.cfg.in_network_admin {
                    "Network Activate".to_owned()
                } else {
                    "Activate".to_owned()
                },
            ));
        }
        if self.status != "inactive" && self.status != "recent" {
            actions.push((
                "deactivate-selected".to_owned(),
                if self.cfg.in_network_admin {
                    "Network Deactivate".to_owned()
                } else {
                    "Deactivate".to_owned()
                },
            ));
        }
        if !self.cfg.is_multisite || self.cfg.in_network_admin {
            if self.cfg.can_update_plugins {
                actions.push(("update-selected".to_owned(), "Update".to_owned()));
            }
            if self.cfg.can_delete_plugins && self.status != "active" {
                actions.push(("delete-selected".to_owned(), "Delete".to_owned()));
            }
            if self.show_autoupdates {
                if self.status != "auto-update-enabled" {
                    actions.push((
                        "enable-auto-update-selected".to_owned(),
                        "Enable Auto-updates".to_owned(),
                    ));
                }
                if self.status != "auto-update-disabled" {
                    actions.push((
                        "disable-auto-update-selected".to_owned(),
                        "Disable Auto-updates".to_owned(),
                    ));
                }
            }
        }
        actions
    }

    /// `WP_Plugins_List_Table::bulk_actions()`.
    pub fn bulk_actions(&self, which: &str) -> String {
        if self.status == "mustuse" || self.status == "dropins" {
            return String::new();
        }
        let actions = self.get_bulk_actions();
        if actions.is_empty() {
            return String::new();
        }
        let two = if which == "top" { "" } else { "2" };
        let which_esc = esc_html_basic(which);
        let mut out = format!(
            "<label for=\"bulk-action-selector-{which_esc}\" class=\"screen-reader-text\">Select bulk action</label><select name=\"action{two}\" id=\"bulk-action-selector-{which_esc}\">\n<option value=\"-1\">Bulk actions</option>\n"
        );
        for (k, v) in actions {
            out.push_str(&format!(
                "\t<option value=\"{}\">{v}</option>\n",
                esc_html_basic(&k)
            ));
        }
        out.push_str(&format!(
            "</select>\n<input type=\"submit\" id=\"doaction{two}\" class=\"button action\" value=\"Apply\"  />\n"
        ));
        out
    }

    /// `WP_Plugins_List_Table::extra_tablenav()`.
    pub fn extra_tablenav(&self, which: &str) -> String {
        if !matches!(
            self.status.as_str(),
            "recently_activated" | "mustuse" | "dropins"
        ) {
            return String::new();
        }
        let mut out = String::from("<div class=\"alignleft actions\">");
        if self.status == "recently_activated" {
            out.push_str(
                "<input type=\"submit\" name=\"clear-recent-list\" id=\"clear-recent-list\" class=\"button\" value=\"Clear List\"  />",
            );
        } else if which == "top" && self.status == "mustuse" {
            let rel = self.cfg.wpmu_plugin_dir.replace(&self.cfg.abspath, "/");
            out.push_str(&format!(
                "<p>Files in the <code>{rel}</code> directory are executed automatically.</p>"
            ));
        } else if which == "top" && self.status == "dropins" {
            let rel = self.cfg.wp_content_dir.replace(&self.cfg.abspath, "");
            out.push_str(&format!(
                "<p>Drop-ins are single files, found in the <code>{rel}</code> directory, that replace or enhance WordPress features in ways that are not possible for traditional plugins.</p>"
            ));
        }
        out.push_str("</div>");
        out
    }

    /// `WP_Plugins_List_Table::current_action()`.
    pub fn current_action(&self) -> Option<String> {
        if self.cfg.clear_recent_list_posted {
            return Some("clear-recent-list".to_owned());
        }
        self.cfg
            .request_action
            .as_deref()
            .filter(|a| !a.is_empty() && *a != "-1")
            .map(ToOwned::to_owned)
    }

    /// `WP_Plugins_List_Table::display_rows()`.
    pub fn display_rows<C: UpgradeDbContext>(&self, ctx: &mut C) -> String {
        if self.cfg.is_multisite
            && !self.cfg.in_network_admin
            && (self.status == "mustuse" || self.status == "dropins")
        {
            return String::new();
        }
        let mut out = String::new();
        for (pf, pd) in &self.items {
            out.push_str(&self.single_row(ctx, pf, pd));
        }
        out
    }

    /// `WP_Plugins_List_Table::single_row()`.
    pub fn single_row<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        plugin_file: &str,
        plugin_data: &PhpArray,
    ) -> String {
        let plugin_name = plugin_data
            .get(&key("Name"))
            .map(val_to_string)
            .unwrap_or_default();
        let plugin_slug = plugin_data
            .get(&key("slug"))
            .map(val_to_string)
            .unwrap_or_else(|| sanitize_key_basic(&plugin_name.replace(' ', "-")));
        let context = self.status.as_str();
        let is_active = if context == "mustuse" || context == "dropins" {
            true
        } else if self.cfg.in_network_admin {
            self.cfg
                .network_active_plugins
                .contains(&plugin_file.to_owned())
        } else {
            self.cfg.active_plugins.contains(&plugin_file.to_owned())
        };

        let mut actions = PhpArray::new();
        if is_active
            && self.cfg.can_activate_plugins
            && context != "mustuse"
            && context != "dropins"
        {
            actions.insert(
                key("deactivate"),
                str_val(&format!(
                    "<a href=\"plugins.php?action=deactivate&amp;plugin={}\">Deactivate</a>",
                    urlencode_component(plugin_file)
                )),
            );
        } else if !is_active && self.cfg.can_activate_plugins {
            actions.insert(
                key("activate"),
                str_val(&format!(
                    "<a href=\"plugins.php?action=activate&amp;plugin={}\">Activate</a>",
                    urlencode_component(plugin_file)
                )),
            );
        }

        let pdata_val = Value::Array(plugin_data.clone());
        let actions_val = if self.cfg.in_network_admin {
            let a1 = apply_filters(
                ctx,
                "network_admin_plugin_action_links",
                Value::Array(actions),
                &[str_val(plugin_file), pdata_val.clone(), str_val(context)],
            );
            apply_filters(
                ctx,
                &format!("network_admin_plugin_action_links_{plugin_file}"),
                a1,
                &[str_val(plugin_file), pdata_val.clone(), str_val(context)],
            )
        } else {
            let a1 = apply_filters(
                ctx,
                "plugin_action_links",
                Value::Array(actions),
                &[str_val(plugin_file), pdata_val.clone(), str_val(context)],
            );
            apply_filters(
                ctx,
                &format!("plugin_action_links_{plugin_file}"),
                a1,
                &[str_val(plugin_file), pdata_val.clone(), str_val(context)],
            )
        };

        let class = if is_active { "active" } else { "inactive" };
        let checkbox_id = format!("checkbox_{}", md5_hex(plugin_file.as_bytes()));
        let has_dependents = self
            .cfg
            .deps
            .dependent_names
            .get(plugin_file)
            .is_some_and(|v| !v.is_empty());
        let has_unmet = self
            .cfg
            .deps
            .unmet_dependencies
            .iter()
            .any(|s| s == plugin_file);
        let disabled = if has_dependents || has_unmet {
            "disabled"
        } else {
            ""
        };
        let checkbox = if context == "mustuse" || context == "dropins" {
            String::new()
        } else {
            format!(
                "<label class=\"label-covers-full-cell\" for=\"{checkbox_id}\"><span class=\"screen-reader-text\">Select {plugin_name}</span></label><input type=\"checkbox\" name=\"checked[]\" value=\"{}\" id=\"{checkbox_id}\" {disabled}/>",
                esc_html_basic(plugin_file)
            )
        };

        let mut out = format!(
            "<tr class=\"{class}\" data-slug=\"{}\" data-plugin=\"{}\">",
            esc_html_basic(&plugin_slug),
            esc_html_basic(plugin_file)
        );

        let columns = self.get_columns();
        for (col_name, _) in &columns {
            match col_name.as_str() {
                "cb" => out.push_str(&format!("<td class='check-column'>{checkbox}</td>")),
                "name" => {
                    out.push_str(&format!(
                        "<th scope='row' class='plugin-title column-primary' aria-label='{}'><strong>{plugin_name}</strong>",
                        esc_html_basic(&plugin_name)
                    ));
                    if let Value::Array(act_arr) = &actions_val {
                        let non_empty: Vec<(String, String)> = act_arr
                            .iter()
                            .filter(|(_, v)| v.to_bool())
                            .map(|(k, v)| {
                                let ks = match k {
                                    Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                                    Key::Int(n) => n.to_string(),
                                };
                                (ks, val_to_string(v))
                            })
                            .collect();
                        if !non_empty.is_empty() {
                            out.push_str("<div class=\"row-actions visible\">");
                            let total = non_empty.len();
                            for (i, (ak, al)) in non_empty.into_iter().enumerate() {
                                let sep = if i + 1 < total { " | " } else { "" };
                                out.push_str(&format!("<span class='{ak}'>{al}{sep}</span>"));
                            }
                            out.push_str("</div>");
                        }
                    }
                    out.push_str("</th>");
                }
                "description" => {
                    let desc = plugin_data
                        .get(&key("Description"))
                        .map(val_to_string)
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "&nbsp;".to_owned());
                    out.push_str(&format!(
                        "<td class='column-description desc'><div class='plugin-description'><p>{desc}</p></div><div class='{class} second plugin-version-author-uri'>"
                    ));
                    let mut meta_arr = PhpArray::new();
                    let mut midx = 0i64;
                    if let Some(ver) = plugin_data
                        .get(&key("Version"))
                        .map(val_to_string)
                        .filter(|s| !s.is_empty())
                    {
                        meta_arr.insert(Key::Int(midx), str_val(&format!("Version {ver}")));
                        midx += 1;
                    }
                    if let Some(author) = plugin_data
                        .get(&key("Author"))
                        .map(val_to_string)
                        .filter(|s| !s.is_empty())
                    {
                        let author_html = if let Some(uri) = plugin_data
                            .get(&key("AuthorURI"))
                            .map(val_to_string)
                            .filter(|s| !s.is_empty())
                        {
                            format!("<a href=\"{uri}\">{author}</a>")
                        } else {
                            author
                        };
                        meta_arr.insert(Key::Int(midx), str_val(&format!("By {author_html}")));
                    }
                    let filtered_meta = apply_filters(
                        ctx,
                        "plugin_row_meta",
                        Value::Array(meta_arr),
                        &[
                            str_val(plugin_file),
                            pdata_val.clone(),
                            str_val(&self.status),
                        ],
                    );
                    if let Value::Array(ma) = filtered_meta {
                        let parts: Vec<String> = ma.iter().map(|(_, v)| val_to_string(v)).collect();
                        out.push_str(&parts.join(" | "));
                    }
                    out.push_str("</div>");
                    if has_dependents {
                        out.push_str(&self.add_dependents_to_dependency_plugin_row(plugin_file));
                    }
                    if self
                        .cfg
                        .deps
                        .dependency_names
                        .get(plugin_file)
                        .is_some_and(|v| !v.is_empty())
                    {
                        out.push_str(
                            &self.add_dependencies_to_dependent_plugin_row(ctx, plugin_file),
                        );
                    }
                    do_action(
                        ctx,
                        "after_plugin_row_meta",
                        &[str_val(plugin_file), pdata_val.clone()],
                    );
                    out.push_str("</td>");
                }
                "auto-updates" => {
                    if !self.show_autoupdates || context == "mustuse" || context == "dropins" {
                        continue;
                    }
                    let au_html = "<span class=\"label\"></span>";
                    let filtered_au = val_to_string(&apply_filters(
                        ctx,
                        "plugin_auto_update_setting_html",
                        str_val(au_html),
                        &[str_val(plugin_file), pdata_val.clone()],
                    ));
                    out.push_str(&format!(
                        "<td class='column-auto-updates'>{filtered_au}</td>"
                    ));
                }
                other => {
                    out.push_str(&format!("<td class='{other} column-{other} {class}'>"));
                    do_action(
                        ctx,
                        "manage_plugins_custom_column",
                        &[str_val(other), str_val(plugin_file), pdata_val.clone()],
                    );
                    out.push_str("</td>");
                }
            }
        }
        out.push_str("</tr>");

        do_action(
            ctx,
            "after_plugin_row",
            &[
                str_val(plugin_file),
                pdata_val.clone(),
                str_val(&self.status),
            ],
        );
        do_action(
            ctx,
            &format!("after_plugin_row_{plugin_file}"),
            &[str_val(plugin_file), pdata_val, str_val(&self.status)],
        );
        out
    }

    /// `WP_Plugins_List_Table::add_dependents_to_dependency_plugin_row()`.
    pub fn add_dependents_to_dependency_plugin_row(&self, dependency: &str) -> String {
        let Some(names) = self
            .cfg
            .deps
            .dependent_names
            .get(dependency)
            .filter(|v| !v.is_empty())
        else {
            return String::new();
        };
        let required_by = format!("<strong>Required by:</strong> {}", names.join(", "));
        let note = "Note: This plugin cannot be deactivated or deleted until the plugins that require it are deactivated or deleted.";
        format!("<div class=\"required-by\"><p>{required_by}</p><p>{note}</p></div>")
    }

    /// `WP_Plugins_List_Table::add_dependencies_to_dependent_plugin_row()`.
    pub fn add_dependencies_to_dependent_plugin_row<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        dependent: &str,
    ) -> String {
        let Some(deps) = self
            .cfg
            .deps
            .dependency_names
            .get(dependent)
            .filter(|v| !v.is_empty())
        else {
            return String::new();
        };
        let links: Vec<String> = deps
            .iter()
            .map(|(slug, name)| self.get_dependency_view_details_link(ctx, name, slug))
            .collect();
        let requires = format!("<strong>Requires:</strong> {}", links.join(", "));
        let notice = if self
            .cfg
            .deps
            .unmet_dependencies
            .iter()
            .any(|s| s == dependent)
        {
            let is_active = if self.cfg.is_multisite {
                self.cfg
                    .network_active_plugins
                    .iter()
                    .any(|s| s == dependent)
            } else {
                self.cfg.active_plugins.iter().any(|s| s == dependent)
            };
            let msg = if is_active {
                "This plugin is active but may not function correctly because required plugins are missing or inactive."
            } else {
                "This plugin cannot be activated because required plugins are missing or inactive."
            };
            format!("<div class=\"notice notice-error inline notice-alt\"><p>{msg}</p></div>")
        } else {
            String::new()
        };
        format!("<div class=\"requires\"><p>{requires}</p>{notice}</div>")
    }

    /// `WP_Plugins_List_Table::get_dependency_view_details_link()`.
    pub fn get_dependency_view_details_link<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        name: &str,
        slug: &str,
    ) -> String {
        let Some((dep_name, dep_ver)) = self.cfg.deps.dependency_data.get(slug) else {
            return name.to_owned();
        };
        if name == slug || name != dep_name || dep_ver.is_empty() {
            return name.to_owned();
        }
        self.get_view_details_link(ctx, name, slug)
    }

    /// `WP_Plugins_List_Table::get_view_details_link()`.
    pub fn get_view_details_link<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        name: &str,
        slug: &str,
    ) -> String {
        let base = self.cfg.network_admin_base_url.trim_end_matches('/');
        let raw_url = format!(
            "{base}/plugin-install.php?tab=plugin-information&plugin={slug}&TB_iframe=true&width=600&height=550"
        );
        let url = esc_url_display(ctx, &raw_url);
        let name_attr = esc_html_basic(name);
        format!(
            "<a href='{url}' class='thickbox open-plugin-details-modal' aria-label='More information about {name_attr}' data-title='{name_attr}'>{name_attr}</a>"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_and_search_callbacks_match_wp() {
        let cfg = PluginsTableConfig {
            search: "hello".to_owned(),
            orderby: "name".to_owned(),
            order: "ASC".to_owned(),
            ..Default::default()
        };
        let table = WpPluginsListTable::new(cfg);

        let mut a = PhpArray::new();
        a.insert(key("Name"), str_val("Hello <b>Dolly</b>"));
        let mut b = PhpArray::new();
        b.insert(key("Name"), str_val("Akismet"));

        assert!(table.search_callback(&a));
        assert!(!table.search_callback(&b));
        assert_eq!(table.order_callback(&b, &a), std::cmp::Ordering::Less);
    }
}
