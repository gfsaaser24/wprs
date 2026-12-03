//! `wp-admin/includes/class-wp-plugin-install-list-table.php` (`WP_Plugin_Install_List_Table`).
//!
//! Ported from pinned WordPress 7.1.4 (21 symbols: class + 15 methods + 5 hooks).
//! Uses `crate::plugin_install::plugins_api` and `wp_get_plugin_action_button`;
//! never contacts `wordpress.org` directly.

use crate::plugin_install::{install_search_form, plugins_api, wp_get_plugin_action_button};
use crate::update::WP_VERSION;
use crate::upgrade_helpers::{__get_option, UpgradeDbContext};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use wprs_hooks::{apply_filters, do_action};
use wprs_model::ModelError;
use wprs_options::site_transients;
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn str_val(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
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

fn esc_attr_basic(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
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

fn sanitize_html_class_simple(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect()
}

fn number_format_i64(n: i64) -> String {
    let neg = n < 0;
    let digits = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    for (i, ch) in digits.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if neg {
        out.push('-');
    }
    out.chars().rev().collect()
}

fn obj_or_arr_props(v: &Value) -> Option<&PhpArray> {
    match v {
        Value::Object { properties, .. } => Some(properties),
        Value::Array(a) => match a.get(&key("__php_properties")) {
            Some(Value::Array(p)) => Some(p),
            _ => Some(a),
        },
        _ => None,
    }
}

fn prop_str(arr: &PhpArray, name: &str) -> String {
    arr.get(&key(name)).map(val_to_string).unwrap_or_default()
}

fn prop_i64(arr: &PhpArray, name: &str) -> i64 {
    arr.get(&key(name)).map(Value::to_int).unwrap_or(0)
}

fn admin_url_str<C: UpgradeDbContext>(ctx: &mut C, path: &str) -> Result<String, ModelError> {
    let siteurl = __get_option(ctx, "siteurl")?;
    let base = val_to_string(&siteurl);
    Ok(format!("{}/wp-admin/{path}", base.trim_end_matches('/')))
}

fn esc_url_display<C: UpgradeDbContext>(ctx: &mut C, url: &str) -> String {
    wprs_formatting::url::esc_url(ctx, str_val(url), Value::Null, str_val("display"))
        .map(|v| val_to_string(&v))
        .unwrap_or_else(|_| url.to_owned())
}

fn version_cmp(a: &str, b: &str) -> Ordering {
    let parse = |s: &str| -> Vec<u64> {
        let core = s.split(['-', '+']).next().unwrap_or(s);
        core.split('.')
            .map(|p| p.parse::<u64>().unwrap_or(0))
            .collect()
    };
    let mut pa = parse(a);
    let mut pb = parse(b);
    let len = pa.len().max(pb.len());
    pa.resize(len, 0);
    pb.resize(len, 0);
    pa.cmp(&pb)
}

fn is_wp_compatible(required: &str) -> bool {
    if required.is_empty() {
        return true;
    }
    let clean_wp = WP_VERSION.split('-').next().unwrap_or(WP_VERSION);
    version_cmp(clean_wp, required) != Ordering::Less
}

fn is_php_compatible(required: &str) -> bool {
    if required.is_empty() {
        return true;
    }
    version_cmp("8.3.0", required) != Ordering::Less
}

/// Configuration for [`WpPluginInstallListTable`].
#[derive(Debug, Clone)]
pub struct PluginInstallTableConfig {
    pub screen_id: String,
    pub tab: String,
    pub paged: i64,
    pub search_type: String,
    pub search_term: String,
    pub favorites_user: String,
    pub wp_plugin_dir: String,
    pub mu_plugin_dir: String,
    pub nonce_token: String,
    pub singular: String,
    pub plural: String,
}

impl Default for PluginInstallTableConfig {
    fn default() -> Self {
        Self {
            screen_id: "plugin-install".to_owned(),
            tab: String::new(),
            paged: 1,
            search_type: "term".to_owned(),
            search_term: String::new(),
            favorites_user: String::new(),
            wp_plugin_dir: String::new(),
            mu_plugin_dir: String::new(),
            nonce_token: String::new(),
            singular: "plugin".to_owned(),
            plural: "plugins".to_owned(),
        }
    }
}

/// Port of `WP_Plugin_Install_List_Table` (`wp-admin/includes/class-wp-plugin-install-list-table.php`).
#[derive(Debug, Clone)]
pub struct WpPluginInstallListTable {
    pub cfg: PluginInstallTableConfig,
    pub order: String,
    pub orderby: Option<String>,
    pub groups: BTreeMap<String, String>,
    pub tabs: Vec<(String, String)>,
    pub active_tab: String,
    pub items: Vec<PhpArray>,
    pub total_items: i64,
    pub per_page: i64,
    pub error_message: Option<String>,
    pub known_dependencies: BTreeMap<String, (String, String, String)>,
}

impl Default for WpPluginInstallListTable {
    fn default() -> Self {
        Self::new(PluginInstallTableConfig::default())
    }
}

impl WpPluginInstallListTable {
    /// Construct a new `WP_Plugin_Install_List_Table`.
    pub fn new(cfg: PluginInstallTableConfig) -> Self {
        Self {
            cfg,
            order: "ASC".to_owned(),
            orderby: None,
            groups: BTreeMap::new(),
            tabs: Vec::new(),
            active_tab: String::new(),
            items: Vec::new(),
            total_items: 0,
            per_page: 36,
            error_message: None,
            known_dependencies: BTreeMap::new(),
        }
    }

    /// `WP_Plugin_Install_List_Table::ajax_user_can()`.
    pub fn ajax_user_can<C: UpgradeDbContext>(&self, ctx: &mut C) -> bool {
        ctx.upgrade_current_user_can("install_plugins")
    }

    /// `WP_Plugin_Install_List_Table::get_installed_plugins()`.
    pub fn get_installed_plugins<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
    ) -> Result<Vec<(String, PhpArray)>, ModelError> {
        let mut plugins: Vec<(String, PhpArray)> = Vec::new();
        let mut upsert = |slug: String, item: PhpArray| {
            if let Some(pos) = plugins.iter().position(|(s, _)| s == &slug) {
                plugins[pos].1 = item;
            } else {
                plugins.push((slug, item));
            }
        };

        let transient = site_transients::get(ctx, "update_plugins")?;
        let Some(props) = obj_or_arr_props(&transient) else {
            return Ok(plugins);
        };

        for (field, upgrade_flag) in [("no_update", false), ("response", true)] {
            if let Some(Value::Array(entries)) = props.get(&key(field)) {
                for (_, entry) in entries.iter() {
                    let Some(p) = obj_or_arr_props(entry) else {
                        continue;
                    };
                    let slug = prop_str(p, "slug");
                    if !slug.is_empty() {
                        let mut cloned = p.clone();
                        cloned.insert(key("upgrade"), Value::Bool(upgrade_flag));
                        upsert(slug, cloned);
                    }
                }
            }
        }
        Ok(plugins)
    }

    /// `WP_Plugin_Install_List_Table::get_installed_plugin_slugs()`.
    pub fn get_installed_plugin_slugs<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
    ) -> Result<Vec<String>, ModelError> {
        Ok(self
            .get_installed_plugins(ctx)?
            .into_iter()
            .map(|(slug, _)| slug)
            .collect())
    }

    /// `WP_Plugin_Install_List_Table::prepare_items()`.
    pub fn prepare_items<C: UpgradeDbContext>(&mut self, ctx: &mut C) -> Result<(), ModelError> {
        let mut tab = self.cfg.tab.trim().to_owned();
        let paged = self.cfg.paged.max(1);
        let per_page = 36_i64;
        self.per_page = per_page;

        let mut tabs_arr = PhpArray::new();
        if tab == "search" {
            tabs_arr.insert(key("search"), str_val("Search Results"));
        }
        if tab == "beta" || WP_VERSION.contains('-') {
            tabs_arr.insert(key("beta"), str_val("Beta Testing"));
        }
        tabs_arr.insert(key("featured"), str_val("Featured"));
        tabs_arr.insert(key("popular"), str_val("Popular"));
        tabs_arr.insert(key("recommended"), str_val("Recommended"));
        tabs_arr.insert(key("favorites"), str_val("Favorites"));
        if ctx.upgrade_current_user_can("upload_plugins") {
            tabs_arr.insert(key("upload"), str_val("Upload Plugin"));
        }

        let mut nonmenu_arr = PhpArray::new();
        nonmenu_arr.insert(Key::Int(0), str_val("plugin-information"));

        let filtered_tabs = apply_filters(ctx, "install_plugins_tabs", Value::Array(tabs_arr), &[]);
        let filtered_nonmenu = apply_filters(
            ctx,
            "install_plugins_nonmenu_tabs",
            Value::Array(nonmenu_arr),
            &[],
        );

        let mut tabs_vec: Vec<(String, String)> = Vec::new();
        if let Value::Array(a) = filtered_tabs {
            for (k, v) in a.iter() {
                let ks = match k {
                    Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                    Key::Int(i) => i.to_string(),
                };
                tabs_vec.push((ks, val_to_string(v)));
            }
        }
        let mut nonmenu_vec: Vec<String> = Vec::new();
        if let Value::Array(a) = filtered_nonmenu {
            for (_, v) in a.iter() {
                nonmenu_vec.push(val_to_string(v));
            }
        }

        let valid_tab = !tab.is_empty()
            && (tabs_vec.iter().any(|(k, _)| k == &tab) || nonmenu_vec.iter().any(|k| k == &tab));
        if !valid_tab {
            tab = tabs_vec.first().map(|(k, _)| k.clone()).unwrap_or_default();
        }
        self.tabs = tabs_vec;
        self.active_tab = tab.clone();

        let installed = self.get_installed_plugins(ctx)?;

        let mut args_arr = PhpArray::new();
        args_arr.insert(key("page"), Value::Int(paged));
        args_arr.insert(key("per_page"), Value::Int(per_page));
        args_arr.insert(key("locale"), str_val("en_US"));

        let args_val = match tab.as_str() {
            "search" => {
                match self.cfg.search_type.as_str() {
                    "tag" => {
                        args_arr.insert(key("tag"), str_val(&self.cfg.search_term));
                    }
                    "author" => {
                        args_arr.insert(key("author"), str_val(&self.cfg.search_term));
                    }
                    _ => {
                        args_arr.insert(key("search"), str_val(&self.cfg.search_term));
                    }
                }
                Value::Array(args_arr)
            }
            "featured" | "popular" | "new" | "beta" => {
                args_arr.insert(key("browse"), str_val(&tab));
                Value::Array(args_arr)
            }
            "recommended" => {
                args_arr.insert(key("browse"), str_val(&tab));
                let mut slugs = PhpArray::new();
                for (i, (slug, _)) in installed.iter().enumerate() {
                    slugs.insert(Key::Int(i as i64), str_val(slug));
                }
                args_arr.insert(key("installed_plugins"), Value::Array(slugs));
                Value::Array(args_arr)
            }
            "favorites" => {
                if !self.cfg.favorites_user.is_empty() {
                    args_arr.insert(key("user"), str_val(&self.cfg.favorites_user));
                    Value::Array(args_arr)
                } else {
                    Value::Bool(false)
                }
            }
            _ => Value::Bool(false),
        };

        let hook_name = format!("install_plugins_table_api_args_{tab}");
        let args = apply_filters(ctx, &hook_name, args_val, &[]);
        if !args.to_bool() {
            return Ok(());
        }

        let per_page_final = match &args {
            Value::Array(a) => a
                .get(&key("per_page"))
                .map(Value::to_int)
                .unwrap_or(per_page),
            _ => per_page,
        };

        let api = plugins_api(ctx, "query_plugins", args)?;
        if let Value::Object {
            ref class,
            ref properties,
        } = api
            && class == "WP_Error"
        {
            let msg = properties
                .get(&key("errors"))
                .and_then(|v| match v {
                    Value::Array(a) => a.iter().next().and_then(|(_, msgs)| match msgs {
                        Value::Array(m) => m.iter().next().map(|(_, s)| val_to_string(s)),
                        _ => None,
                    }),
                    _ => None,
                })
                .unwrap_or_default();
            self.error_message = Some(msg);
            return Ok(());
        }

        self.error_message = None;
        self.items.clear();
        self.groups.clear();

        if let Some(props) = obj_or_arr_props(&api) {
            if let Some(Value::Array(plugins)) = props.get(&key("plugins")) {
                for (_, item) in plugins.iter() {
                    if let Some(p) = obj_or_arr_props(item) {
                        self.items.push(p.clone());
                    }
                }
            }
            if let Some(Value::Array(info)) = props.get(&key("info")) {
                self.total_items = info.get(&key("results")).map(Value::to_int).unwrap_or(0);
                if let Some(Value::Array(groups)) = info.get(&key("groups")) {
                    for (gk, gv) in groups.iter() {
                        let kstr = match gk {
                            Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                            Key::Int(i) => i.to_string(),
                        };
                        self.groups.insert(kstr, val_to_string(gv));
                    }
                }
            }
        }
        self.per_page = per_page_final;

        if self.orderby.is_some() {
            let mut items = std::mem::take(&mut self.items);
            items.sort_by(|a, b| self.order_callback(a, b));
            self.items = items;
        }
        Ok(())
    }

    /// `WP_Plugin_Install_List_Table::no_items()`.
    pub fn no_items(&self) -> String {
        if let Some(ref msg) = self.error_message {
            format!(
                "<div class=\"notice inline error\"><p>{msg}</p><p class=\"hide-if-no-js\"><button class=\"button try-again\">Try Again</button></p></div>"
            )
        } else {
            "<div class=\"no-plugin-results\">No plugins found. Try a different search.</div>"
                .to_owned()
        }
    }

    /// `WP_Plugin_Install_List_Table::get_views()`.
    pub fn get_views<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
    ) -> Result<Vec<(String, String)>, ModelError> {
        let mut views = Vec::new();
        for (action, text) in &self.tabs {
            if action == "upload" {
                continue;
            }
            let url = admin_url_str(ctx, &format!("plugin-install.php?tab={action}"))?;
            let esc = esc_url_display(ctx, &url);
            let cur = if action == &self.active_tab {
                " class=\"current\" aria-current=\"page\""
            } else {
                ""
            };
            views.push((
                format!("plugin-install-{action}"),
                format!("<a href=\"{esc}\"{cur}>{text}</a>"),
            ));
        }
        Ok(views)
    }

    /// `WP_Plugin_Install_List_Table::views()`.
    pub fn views<C: UpgradeDbContext>(&self, ctx: &mut C) -> Result<String, ModelError> {
        let raw_views = self.get_views(ctx)?;
        let mut views_arr = PhpArray::new();
        for (k, v) in raw_views {
            views_arr.insert(key(&k), str_val(&v));
        }
        let hook = format!("views_{}", self.cfg.screen_id);
        let filtered = apply_filters(ctx, &hook, Value::Array(views_arr), &[]);

        let mut out = String::from(
            "<p>Plugins extend and expand the functionality of WordPress. You may install plugins from the <a href=\"https://wordpress.org/plugins/\">WordPress Plugin Directory</a> right on this page, or upload a plugin in .zip format by clicking the button above.</p>",
        );
        out.push_str("\n<div class=\"wp-filter\">\n\t<ul class=\"filter-links\">\n");
        if let Value::Array(a) = filtered {
            let items: Vec<String> = a
                .iter()
                .map(|(k, v)| {
                    let cls = match k {
                        Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                        Key::Int(i) => i.to_string(),
                    };
                    format!("\t<li class='{cls}'>{}", val_to_string(v))
                })
                .collect();
            if !items.is_empty() {
                out.push_str(&items.join(" </li>\n"));
                out.push_str("</li>\n");
            }
        }
        out.push_str("\t</ul>\n");
        if self.active_tab != "favorites" {
            out.push_str(&install_search_form(
                &self.cfg.search_type,
                &self.cfg.search_term,
            ));
        }
        out.push_str("</div>\n");
        Ok(out)
    }

    /// `WP_Plugin_Install_List_Table::display()`.
    pub fn display<C: UpgradeDbContext>(&self, ctx: &mut C) -> Result<String, ModelError> {
        let data_attr = if self.cfg.singular.is_empty() {
            String::new()
        } else {
            format!(" data-wp-lists='list:{}'", self.cfg.singular)
        };
        let mut out = self.display_tablenav(ctx, "top");
        out.push_str(&format!(
            "<div class=\"wp-list-table {}\">\n\t<div id=\"the-list\"{data_attr}>\n",
            self.get_table_classes().join(" ")
        ));
        if self.items.is_empty() {
            out.push_str(&self.no_items());
        } else {
            out.push_str(&self.display_rows(ctx)?);
        }
        out.push_str("\n\t</div>\n</div>\n");
        out.push_str(&self.display_tablenav(ctx, "bottom"));
        Ok(out)
    }

    /// `WP_Plugin_Install_List_Table::display_tablenav()`.
    pub fn display_tablenav<C: UpgradeDbContext>(&self, ctx: &mut C, which: &str) -> String {
        if self.active_tab == "featured" {
            return String::new();
        }
        if which == "top" {
            do_action(ctx, "install_plugins_table_header", &[]);
            "<div class=\"tablenav top\"><div class=\"alignleft actions\"></div><br class=\"clear\" /></div>".to_owned()
        } else {
            "<div class=\"tablenav bottom\"><br class=\"clear\" /></div>".to_owned()
        }
    }

    /// `WP_Plugin_Install_List_Table::get_table_classes()`.
    pub fn get_table_classes(&self) -> Vec<String> {
        vec!["widefat".to_owned(), self.cfg.plural.clone()]
    }

    /// `WP_Plugin_Install_List_Table::get_columns()`.
    pub fn get_columns(&self) -> Vec<(String, String)> {
        Vec::new()
    }

    /// `WP_Plugin_Install_List_Table::order_callback()`.
    pub fn order_callback(&self, plugin_a: &PhpArray, plugin_b: &PhpArray) -> Ordering {
        let Some(ref field) = self.orderby else {
            return Ordering::Equal;
        };
        let (Some(va), Some(vb)) = (plugin_a.get(&key(field)), plugin_b.get(&key(field))) else {
            return Ordering::Equal;
        };
        let ord = match (va, vb) {
            (Value::Int(a), Value::Int(b)) => a.cmp(b),
            (Value::Float(a), Value::Float(b)) => a.total_cmp(b),
            _ => val_to_string(va).cmp(&val_to_string(vb)),
        };
        if self.order == "DESC" {
            ord.reverse()
        } else {
            ord
        }
    }

    /// `WP_Plugin_Install_List_Table::display_rows()`.
    pub fn display_rows<C: UpgradeDbContext>(&self, ctx: &mut C) -> Result<String, ModelError> {
        let mut out = String::new();
        let mut current_group: Option<String> = None;

        for plugin in &self.items {
            let slug = prop_str(plugin, "slug");
            let group_key = prop_str(plugin, "group");
            if !group_key.is_empty() && current_group.as_deref() != Some(group_key.as_str()) {
                let group_name = self
                    .groups
                    .get(&group_key)
                    .cloned()
                    .unwrap_or_else(|| group_key.clone());
                if current_group.is_some() {
                    out.push_str("</div></div>");
                }
                out.push_str(&format!(
                    "<div class=\"plugin-group\"><h3>{}</h3><div class=\"plugin-items\">",
                    esc_html_basic(&group_name)
                ));
                current_group = Some(group_key);
            }

            let title = prop_str(plugin, "name");
            let raw_desc = strip_tags_simple(&prop_str(plugin, "short_description"));
            let description = val_to_string(&apply_filters(
                ctx,
                "plugin_install_description",
                str_val(&raw_desc),
                &[Value::Array(plugin.clone())],
            ));
            let version = prop_str(plugin, "version");
            let name = strip_tags_simple(&format!("{title} {version}"));
            let author_raw = prop_str(plugin, "author");
            let author = if author_raw.is_empty() {
                String::new()
            } else {
                format!(" <cite>By {author_raw}</cite>")
            };

            let req_php = prop_str(plugin, "requires_php");
            let req_wp = prop_str(plugin, "requires");
            let compatible_php = is_php_compatible(&req_php);
            let compatible_wp = is_wp_compatible(&req_wp);
            let tested = prop_str(plugin, "tested");
            let tested_wp =
                tested.is_empty() || version_cmp(WP_VERSION, &tested) != Ordering::Greater;

            let action_btn = wp_get_plugin_action_button(
                ctx,
                &name,
                plugin,
                compatible_php,
                compatible_wp,
                &self.cfg.wp_plugin_dir,
                &self.cfg.mu_plugin_dir,
                &self.cfg.nonce_token,
            )?;

            let details_raw = admin_url_str(
                ctx,
                &format!(
                    "plugin-install.php?tab=plugin-information&amp;plugin={slug}&amp;TB_iframe=true&amp;width=600&amp;height=550"
                ),
            )?;
            let details_url = esc_url_display(ctx, &details_raw);
            let details_a = format!(
                "<a href=\"{details_url}\" class=\"thickbox open-plugin-details-modal\" aria-label=\"{}\" data-title=\"{}\">More Details</a>",
                esc_attr_basic(&format!("More information about {name}")),
                esc_attr_basic(&name),
            );

            let mut links_arr = PhpArray::new();
            links_arr.insert(Key::Int(0), str_val(&action_btn));
            links_arr.insert(Key::Int(1), str_val(&details_a));
            let filtered_links = apply_filters(
                ctx,
                "plugin_install_action_links",
                Value::Array(links_arr),
                &[Value::Array(plugin.clone())],
            );
            let mut action_links = Vec::new();
            if let Value::Array(a) = filtered_links {
                for (_, v) in a.iter() {
                    action_links.push(val_to_string(v));
                }
            }

            let icon_url = plugin
                .get(&key("icons"))
                .and_then(|v| match v {
                    Value::Array(icons) => ["svg", "2x", "1x", "default"].iter().find_map(|k| {
                        icons
                            .get(&key(k))
                            .map(val_to_string)
                            .filter(|s| !s.is_empty())
                    }),
                    _ => None,
                })
                .unwrap_or_default();

            let deps_notice = self.get_dependencies_notice(ctx, plugin)?;
            let num_ratings = prop_i64(plugin, "num_ratings");
            let active_installs = prop_i64(plugin, "active_installs");
            let installs_text = if active_installs >= 1_000_000 {
                format!(
                    "{}+ Million",
                    number_format_i64(active_installs / 1_000_000)
                )
            } else if active_installs == 0 {
                "Less Than 10".to_owned()
            } else {
                format!("{}+", number_format_i64(active_installs))
            };
            let compat_html = if !tested_wp {
                "<span class=\"compatibility-untested\">Untested with your version of WordPress</span>"
            } else if !compatible_wp {
                "<span class=\"compatibility-incompatible\"><strong>Incompatible</strong> with your version of WordPress</span>"
            } else {
                "<span class=\"compatibility-compatible\"><strong>Compatible</strong> with your version of WordPress</span>"
            };

            let links_html = if action_links.is_empty() {
                String::new()
            } else {
                format!(
                    "<ul class=\"plugin-action-buttons\"><li>{}</li></ul>",
                    action_links.join("</li><li>")
                )
            };

            out.push_str(&format!(
                "<div class=\"plugin-card plugin-card-{}\"><div class=\"plugin-card-top\"><div class=\"name column-name\"><h3><a href=\"{details_url}\" class=\"thickbox open-plugin-details-modal\">{title}<img src=\"{}\" class=\"plugin-icon\" alt=\"\" /></a></h3></div><div class=\"action-links\">{links_html}</div><div class=\"desc column-description\"><p>{description}</p><p class=\"authors\">{author}</p></div></div>{deps_notice}<div class=\"plugin-card-bottom\"><div class=\"vers column-rating\"><span class=\"num-ratings\" aria-hidden=\"true\">({})</span></div><div class=\"column-downloaded\">{installs_text} Active Installations</div><div class=\"column-compatibility\">{compat_html}</div></div></div>",
                sanitize_html_class_simple(&slug),
                esc_url_display(ctx, &icon_url),
                number_format_i64(num_ratings),
            ));
        }

        if current_group.is_some() {
            out.push_str("</div></div>");
        }
        Ok(out)
    }

    /// `WP_Plugin_Install_List_Table::get_dependencies_notice()`.
    pub fn get_dependencies_notice<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        plugin_data: &PhpArray,
    ) -> Result<String, ModelError> {
        let Some(Value::Array(deps)) = plugin_data.get(&key("requires_plugins")) else {
            return Ok(String::new());
        };
        if deps.is_empty() {
            return Ok(String::new());
        }
        let mut list = String::new();
        for (_, dep_v) in deps.iter() {
            let dep = val_to_string(dep_v);
            if dep.is_empty() {
                continue;
            }
            if let Some((name, slug, version)) = self.known_dependencies.get(&dep)
                && !name.is_empty()
                && !slug.is_empty()
                && !version.is_empty()
            {
                let link = self.get_more_details_link(ctx, name, slug)?;
                list.push_str(&format!(
                    "<div class=\"plugin-dependency\"><span class=\"plugin-dependency-name\">{}</span> {link}</div>",
                    esc_html_basic(name)
                ));
                continue;
            }
            let mut api_args = PhpArray::new();
            api_args.insert(key("slug"), str_val(&dep));
            let res = plugins_api(ctx, "plugin_information", Value::Array(api_args))?;
            if let Some(p) = obj_or_arr_props(&res) {
                let rname = prop_str(p, "name");
                let rslug = prop_str(p, "slug");
                if !rname.is_empty() {
                    let link = self.get_more_details_link(ctx, &rname, &rslug)?;
                    list.push_str(&format!(
                        "<div class=\"plugin-dependency\"><span class=\"plugin-dependency-name\">{}</span> {link}</div>",
                        esc_html_basic(&rname)
                    ));
                    continue;
                }
            }
            list.push_str(&format!(
                "<div class=\"plugin-dependency\"><span class=\"plugin-dependency-name\">{}</span></div>",
                esc_html_basic(&dep)
            ));
        }
        Ok(format!(
            "<div class=\"plugin-dependencies notice notice-alt notice-info inline\"><p class=\"plugin-dependencies-explainer-text\"><strong>Additional plugins are required</strong></p> {list}</div>"
        ))
    }

    /// `WP_Plugin_Install_List_Table::get_more_details_link()`.
    pub fn get_more_details_link<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        name: &str,
        slug: &str,
    ) -> Result<String, ModelError> {
        let raw_url = admin_url_str(
            ctx,
            &format!(
                "plugin-install.php?tab=plugin-information&plugin={slug}&TB_iframe=true&width=600&height=550"
            ),
        )?;
        let url = esc_url_display(ctx, &raw_url);
        Ok(format!(
            "<a href=\"{url}\" class=\"more-details-link thickbox open-plugin-details-modal\" aria-label=\"More information about {}\" data-title=\"{}\">More Details</a>",
            esc_html_basic(name),
            esc_attr_basic(name),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_callback_respects_direction() {
        let mut tbl = WpPluginInstallListTable {
            orderby: Some("active_installs".to_owned()),
            order: "DESC".to_owned(),
            ..Default::default()
        };
        let mut a = PhpArray::new();
        a.insert(key("active_installs"), Value::Int(100));
        let mut b = PhpArray::new();
        b.insert(key("active_installs"), Value::Int(500));
        assert_eq!(tbl.order_callback(&a, &b), Ordering::Greater);
        tbl.order = "ASC".to_owned();
        assert_eq!(tbl.order_callback(&a, &b), Ordering::Less);
    }

    #[test]
    fn table_classes_and_columns_match_wp() {
        let tbl = WpPluginInstallListTable::default();
        assert_eq!(tbl.get_table_classes(), vec!["widefat", "plugins"]);
        assert!(tbl.get_columns().is_empty());
    }
}
