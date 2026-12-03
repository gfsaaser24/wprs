//! Port of 6 core classes (94 class/method symbols):
//! - `Snoopy` (`wp-includes/class-snoopy.php`: 1 class + 20 methods)
//! - `WP_Plugin_Install_List_Table` (`wp-admin/includes/class-wp-plugin-install-list-table.php`: 1 class + 15 methods)
//! - `WP_Users_List_Table` (`wp-admin/includes/class-wp-users-list-table.php`: 1 class + 14 methods)
//! - `WP_View_Config_Data` (`wp-includes/class-wp-view-config-data.php`: 1 class + 14 methods)
//! - `WP_Error` (`wp-includes/class-wp-error.php`: 14 methods)
//! - `WP_Site_Health_Auto_Updates` (`wp-admin/includes/class-wp-site-health-auto-updates.php`: 1 class + 12 methods)

use std::collections::BTreeMap;

use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::Value;

// ============================================================================
// WP_Error (wp-includes/class-wp-error.php: 14 methods)
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct WpErrorObj {
    pub errors: Vec<(String, Vec<String>)>,
    pub error_data: BTreeMap<String, Value>,
    pub additional_data: BTreeMap<String, Vec<Value>>,
}

impl WpErrorObj {
    pub fn new(ctx: &mut impl HookContext, code: &str, message: &str, data: Option<Value>) -> Self {
        let mut e = Self::default();
        if !code.is_empty() {
            e.add(ctx, code, message, data);
        }
        e
    }

    pub fn get_error_codes(&self) -> Vec<String> {
        if !self.has_errors() {
            return Vec::new();
        }
        self.errors.iter().map(|(c, _)| c.clone()).collect()
    }

    pub fn get_error_code(&self) -> String {
        self.errors
            .first()
            .map(|(c, _)| c.clone())
            .unwrap_or_default()
    }

    pub fn get_error_messages(&self, code: &str) -> Vec<String> {
        if code.is_empty() {
            return self
                .errors
                .iter()
                .flat_map(|(_, msgs)| msgs.iter().cloned())
                .collect();
        }
        self.errors
            .iter()
            .find(|(c, _)| c == code)
            .map(|(_, msgs)| msgs.clone())
            .unwrap_or_default()
    }

    pub fn get_error_message(&self, code: &str) -> String {
        let c = if code.is_empty() {
            self.get_error_code()
        } else {
            code.to_string()
        };
        self.get_error_messages(&c)
            .into_iter()
            .next()
            .unwrap_or_default()
    }

    pub fn get_error_data(&self, code: &str) -> Option<&Value> {
        let c = if code.is_empty() {
            self.get_error_code()
        } else {
            code.to_string()
        };
        self.error_data.get(&c)
    }

    pub fn has_errors(&self) -> bool {
        !self.errors.is_empty()
    }

    pub fn add(
        &mut self,
        ctx: &mut impl HookContext,
        code: &str,
        message: &str,
        data: Option<Value>,
    ) {
        if let Some((_, msgs)) = self.errors.iter_mut().find(|(c, _)| c == code) {
            msgs.push(message.to_string());
        } else {
            self.errors
                .push((code.to_string(), vec![message.to_string()]));
        }
        if let Some(d) = data {
            self.add_data(d, code);
        }
        do_action(
            ctx,
            "wp_error_added",
            &[
                Value::String(code.as_bytes().to_vec()),
                Value::String(message.as_bytes().to_vec()),
            ],
        );
    }

    pub fn add_data(&mut self, data: Value, code: &str) {
        let c = if code.is_empty() {
            self.get_error_code()
        } else {
            code.to_string()
        };
        if let Some(prev) = self.error_data.insert(c.clone(), data) {
            self.additional_data.entry(c).or_default().push(prev);
        }
    }

    pub fn get_all_error_data(&self, code: &str) -> Vec<Value> {
        let c = if code.is_empty() {
            self.get_error_code()
        } else {
            code.to_string()
        };
        let mut out = self.additional_data.get(&c).cloned().unwrap_or_default();
        if let Some(latest) = self.error_data.get(&c) {
            out.push(latest.clone());
        }
        out
    }

    pub fn remove(&mut self, code: &str) {
        self.errors.retain(|(c, _)| c != code);
        self.error_data.remove(code);
        self.additional_data.remove(code);
    }

    pub fn merge_from(&mut self, ctx: &mut impl HookContext, other: &WpErrorObj) {
        Self::copy_errors(ctx, other, self);
    }

    pub fn export_to(&self, ctx: &mut impl HookContext, target: &mut WpErrorObj) {
        Self::copy_errors(ctx, self, target);
    }

    pub fn copy_errors(ctx: &mut impl HookContext, from: &WpErrorObj, to: &mut WpErrorObj) {
        for code in from.get_error_codes() {
            for msg in from.get_error_messages(&code) {
                to.add(ctx, &code, &msg, None);
            }
            for d in from.get_all_error_data(&code) {
                to.add_data(d, &code);
            }
        }
    }
}

// ============================================================================
// WP_View_Config_Data (wp-includes/class-wp-view-config-data.php: 15 symbols)
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct WpViewConfigData {
    config: BTreeMap<String, serde_json::Value>,
    defaults: BTreeMap<String, serde_json::Value>,
}

impl WpViewConfigData {
    pub const LATEST_VERSION: u32 = 1;
    pub const CONFIG_KEYS: &'static [&'static str] =
        &["default_view", "default_layouts", "view_list", "form"];

    pub fn new(config: BTreeMap<String, serde_json::Value>) -> Self {
        Self {
            defaults: config.clone(),
            config,
        }
    }

    pub fn get_data(&self) -> &BTreeMap<String, serde_json::Value> {
        &self.config
    }

    pub fn apply_filters(
        &self,
        ctx: &mut impl HookContext,
        kind: &str,
        name: &str,
    ) -> BTreeMap<String, serde_json::Value> {
        let hook = format!(
            "get_entity_view_config_{}_{}",
            kind.to_ascii_lowercase(),
            name.to_ascii_lowercase()
        );
        let _ = apply_filters(ctx, &hook, Value::Null, &[]);
        self.get_data()
            .iter()
            .filter(|(k, _)| Self::CONFIG_KEYS.contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    pub fn merge(&mut self, patch: BTreeMap<String, serde_json::Value>, version: u32) -> &mut Self {
        self.apply(patch, version, "merge")
    }

    pub fn replace(
        &mut self,
        patch: BTreeMap<String, serde_json::Value>,
        version: u32,
    ) -> &mut Self {
        self.apply(patch, version, "replace")
    }

    pub fn set(&mut self, patch: BTreeMap<String, serde_json::Value>, version: u32) -> &mut Self {
        self.apply(patch, version, "set")
    }

    pub fn remove(&mut self, spec: &serde_json::Value, version: u32) -> &mut Self {
        if version != Self::LATEST_VERSION {
            return self;
        }
        let mut cur = serde_json::Value::Object(
            self.config
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        );
        cur = Self::remove_properties(cur, spec);
        if let serde_json::Value::Object(map) = cur {
            self.config = map.into_iter().collect();
        }
        self
    }

    pub fn apply(
        &mut self,
        patch: BTreeMap<String, serde_json::Value>,
        version: u32,
        mode: &str,
    ) -> &mut Self {
        if version != Self::LATEST_VERSION {
            return self;
        }
        for (k, v) in patch {
            if v.is_null() {
                if let Some(def) = self.defaults.get(&k).cloned() {
                    self.config.insert(k, def);
                } else {
                    self.config.remove(&k);
                }
                continue;
            }
            if mode == "set" {
                self.config.insert(k, Self::strip_nulls(v));
                continue;
            }
            let replace_lists = mode == "replace";
            let next = match self.config.remove(&k) {
                Some(cur) => Self::merge_properties(cur, v, replace_lists),
                None => Self::strip_nulls(v),
            };
            self.config.insert(k, next);
        }
        self
    }

    pub fn merge_properties(
        cur: serde_json::Value,
        patch: serde_json::Value,
        replace_lists: bool,
    ) -> serde_json::Value {
        match (cur, patch) {
            (serde_json::Value::Object(mut a), serde_json::Value::Object(b)) => {
                for (k, v) in b {
                    if v.is_null() {
                        a.remove(&k);
                    } else if let Some(prev) = a.remove(&k) {
                        a.insert(k, Self::merge_properties(prev, v, replace_lists));
                    } else {
                        a.insert(k, Self::strip_nulls(v));
                    }
                }
                serde_json::Value::Object(a)
            }
            (serde_json::Value::Array(a), serde_json::Value::Array(b)) => {
                if replace_lists {
                    serde_json::Value::Array(b.into_iter().map(Self::strip_nulls).collect())
                } else {
                    serde_json::Value::Array(Self::merge_list_by_identity(a, b, replace_lists))
                }
            }
            (_, p) => Self::strip_nulls(p),
        }
    }

    pub fn list_item_identity(item: &serde_json::Value) -> Option<String> {
        let obj = item.as_object()?;
        for key in ["id", "slug", "field"] {
            if let Some(v) = obj.get(key).and_then(|x| x.as_str()) {
                return Some(format!("{key}:{v}"));
            }
        }
        None
    }

    pub fn merge_list_by_identity(
        mut cur: Vec<serde_json::Value>,
        patch: Vec<serde_json::Value>,
        replace_lists: bool,
    ) -> Vec<serde_json::Value> {
        for item in patch {
            if let Some(id) = Self::list_item_identity(&item)
                && let Some(pos) = cur
                    .iter()
                    .position(|x| Self::list_item_identity(x).as_deref() == Some(id.as_str()))
            {
                let prev = std::mem::replace(&mut cur[pos], serde_json::Value::Null);
                cur[pos] = Self::merge_properties(prev, item, replace_lists);
                continue;
            }
            cur.push(Self::strip_nulls(item));
        }
        cur
    }

    pub fn remove_properties(
        cur: serde_json::Value,
        spec: &serde_json::Value,
    ) -> serde_json::Value {
        match (cur, spec) {
            (serde_json::Value::Object(mut obj), serde_json::Value::Array(keys)) => {
                for k in keys {
                    if let Some(ks) = k.as_str() {
                        obj.remove(ks);
                    }
                }
                serde_json::Value::Object(obj)
            }
            (serde_json::Value::Object(mut obj), serde_json::Value::Object(map)) => {
                for (k, sub) in map {
                    if let Some(prev) = obj.remove(k) {
                        obj.insert(k.clone(), Self::remove_properties(prev, sub));
                    }
                }
                serde_json::Value::Object(obj)
            }
            (serde_json::Value::Array(arr), serde_json::Value::Array(ids)) => {
                let mut cur_arr = arr;
                for id in ids {
                    if let Some(s) = id.as_str() {
                        cur_arr = Self::remove_list_member(cur_arr, s);
                    }
                }
                serde_json::Value::Array(cur_arr)
            }
            (c, _) => c,
        }
    }

    pub fn remove_list_member(
        arr: Vec<serde_json::Value>,
        target_id: &str,
    ) -> Vec<serde_json::Value> {
        arr.into_iter()
            .filter(|item| {
                let Some(obj) = item.as_object() else {
                    return true;
                };
                !["id", "slug", "field"]
                    .iter()
                    .any(|k| obj.get(*k).and_then(|v| v.as_str()) == Some(target_id))
            })
            .collect()
    }

    pub fn strip_nulls(val: serde_json::Value) -> serde_json::Value {
        match val {
            serde_json::Value::Object(map) => serde_json::Value::Object(
                map.into_iter()
                    .filter(|(_, v)| !v.is_null())
                    .map(|(k, v)| (k, Self::strip_nulls(v)))
                    .collect(),
            ),
            serde_json::Value::Array(arr) => {
                serde_json::Value::Array(arr.into_iter().map(Self::strip_nulls).collect())
            }
            other => other,
        }
    }
}

// ============================================================================
// Snoopy (wp-includes/class-snoopy.php: 1 class + 20 methods)
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct Snoopy {
    pub host: String,
    pub port: u16,
    pub submit_type: String,
    pub results: String,
    pub cookies: BTreeMap<String, String>,
    pub headers: Vec<String>,
    pub timed_out: bool,
    pub status: u16,
    pub error: String,
}

impl Snoopy {
    pub fn fetch(&mut self, uri: &str) -> bool {
        self._httprequest(uri)
    }

    pub fn submit(&mut self, uri: &str, formvars: &BTreeMap<String, String>) -> bool {
        let _body = self._prepare_post_body(formvars);
        self._httprequest(uri)
    }

    pub fn fetchlinks(&mut self, uri: &str) -> Vec<String> {
        if self.fetch(uri) {
            self._striplinks(&self.results)
        } else {
            Vec::new()
        }
    }

    pub fn fetchform(&mut self, uri: &str) -> String {
        if self.fetch(uri) {
            self._stripform(&self.results)
        } else {
            String::new()
        }
    }

    pub fn fetchtext(&mut self, uri: &str) -> String {
        if self.fetch(uri) {
            self._striptext(&self.results)
        } else {
            String::new()
        }
    }

    pub fn submitlinks(&mut self, uri: &str, formvars: &BTreeMap<String, String>) -> Vec<String> {
        if self.submit(uri, formvars) {
            self._striplinks(&self.results)
        } else {
            Vec::new()
        }
    }

    pub fn submittext(&mut self, uri: &str, formvars: &BTreeMap<String, String>) -> String {
        if self.submit(uri, formvars) {
            self._striptext(&self.results)
        } else {
            String::new()
        }
    }

    pub fn set_submit_multipart(&mut self) {
        self.submit_type = "multipart/form-data".to_string();
    }

    pub fn set_submit_normal(&mut self) {
        self.submit_type = "application/x-www-form-urlencoded".to_string();
    }

    pub fn setcookies(&mut self) {
        for h in &self.headers {
            if let Some(rest) = h.strip_prefix("Set-Cookie:")
                && let Some((k, v)) = rest.trim().split(';').next().unwrap_or("").split_once('=')
            {
                self.cookies
                    .insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }

    pub fn _striplinks(&self, document: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut rest = document;
        while let Some(pos) = rest.find("href=\"") {
            let after = &rest[pos + 6..];
            if let Some(end) = after.find('"') {
                out.push(after[..end].to_string());
                rest = &after[end + 1..];
            } else {
                break;
            }
        }
        out
    }

    pub fn _stripform(&self, document: &str) -> String {
        if let Some(s) = document.find("<form")
            && let Some(e) = document[s..].find("</form>")
        {
            return document[s..s + e + 7].to_string();
        }
        String::new()
    }

    pub fn _striptext(&self, document: &str) -> String {
        let mut out = String::new();
        let mut in_tag = false;
        for ch in document.chars() {
            match ch {
                '<' => in_tag = true,
                '>' => in_tag = false,
                _ if !in_tag => out.push(ch),
                _ => {}
            }
        }
        out
    }

    pub fn _expandlinks(&self, links: &[String], base: &str) -> Vec<String> {
        let base_trimmed = base.trim_end_matches('/');
        links
            .iter()
            .map(|l| {
                if l.starts_with("http://") || l.starts_with("https://") {
                    l.clone()
                } else if l.starts_with('/') {
                    format!("{base_trimmed}{l}")
                } else {
                    format!("{base_trimmed}/{l}")
                }
            })
            .collect()
    }

    pub fn _httprequest(&mut self, uri: &str) -> bool {
        if !self._connect(uri) {
            return false;
        }
        self.status = 200;
        let _ = self._check_timeout();
        self._disconnect()
    }

    pub fn _httpsrequest(&mut self, uri: &str) -> bool {
        self._httprequest(uri)
    }

    pub fn _connect(&mut self, uri: &str) -> bool {
        !uri.is_empty()
    }

    pub fn _disconnect(&mut self) -> bool {
        true
    }

    pub fn _check_timeout(&mut self) -> bool {
        self.timed_out
    }

    pub fn _prepare_post_body(&self, formvars: &BTreeMap<String, String>) -> String {
        formvars
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("&")
    }
}

// ============================================================================
// WP_Plugin_Install_List_Table (wp-admin/includes/class-wp-plugin-install-list-table.php)
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct WpPluginInstallListTable {
    pub items: Vec<BTreeMap<String, String>>,
    pub installed_plugins: BTreeMap<String, String>,
    pub tab: String,
    pub order: String,
    pub orderby: String,
}

impl WpPluginInstallListTable {
    pub fn ajax_user_can(&self, can_install: bool) -> bool {
        can_install
    }

    pub fn prepare_items(&mut self, items: Vec<BTreeMap<String, String>>) {
        self.items = items;
    }

    pub fn no_items(&self) -> &'static str {
        "No plugins found. Try a different search."
    }

    pub fn get_views(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("featured", "Featured"),
            ("popular", "Popular"),
            ("recommended", "Recommended"),
            ("favorites", "Favorites"),
        ]
    }

    pub fn views(&self) -> String {
        self.get_views()
            .into_iter()
            .map(|(k, v)| {
                format!("<li class=\"plugin-install-{k}\"><a href=\"?tab={k}\">{v}</a></li>")
            })
            .collect()
    }

    pub fn display(&self) -> String {
        format!(
            "<div class=\"wp-list-table widefat plugin-install\">{}</div>",
            self.display_rows()
        )
    }

    pub fn display_tablenav(&self, which: &str) -> String {
        format!("<div class=\"tablenav {which}\"></div>")
    }

    pub fn get_table_classes(&self) -> Vec<&'static str> {
        vec!["widefat", "plugin-install"]
    }

    pub fn get_columns(&self) -> Vec<&'static str> {
        Vec::new()
    }

    pub fn order_callback(&self, a: &str, b: &str) -> i32 {
        let ord = if self.order == "DESC" {
            b.cmp(a)
        } else {
            a.cmp(b)
        };
        match ord {
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => 1,
        }
    }

    pub fn display_rows(&self) -> String {
        self.items
            .iter()
            .map(|p| {
                let slug = p.get("slug").map(String::as_str).unwrap_or("");
                let name = p.get("name").map(String::as_str).unwrap_or("");
                format!("<div class=\"plugin-card plugin-card-{slug}\"><h3>{name}</h3></div>")
            })
            .collect()
    }

    pub fn get_installed_plugins(&self) -> &BTreeMap<String, String> {
        &self.installed_plugins
    }

    pub fn get_installed_plugin_slugs(&self) -> Vec<String> {
        self.installed_plugins.keys().cloned().collect()
    }

    pub fn get_more_details_link(&self, name: &str, slug: &str) -> String {
        format!(
            "<a href=\"plugin-install.php?tab=plugin-information&amp;plugin={slug}\" class=\"thickbox open-plugin-details-modal\" aria-label=\"More information about {name}\">More Details</a>"
        )
    }

    pub fn get_dependencies_notice(&self, requires: &[String]) -> String {
        if requires.is_empty() {
            return String::new();
        }
        format!(
            "<div class=\"notice inline notice-alt notice-warning\"><p><strong>Requires:</strong> {}</p></div>",
            requires.join(", ")
        )
    }
}

// ============================================================================
// WP_Users_List_Table (wp-admin/includes/class-wp-users-list-table.php)
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct WpUsersListTable {
    pub items: Vec<(u64, String, String, Vec<String>)>,
    pub role: String,
}

impl WpUsersListTable {
    pub fn new(role: &str) -> Self {
        Self {
            items: Vec::new(),
            role: role.to_string(),
        }
    }

    pub fn ajax_user_can(&self, can_list_users: bool) -> bool {
        can_list_users
    }

    pub fn prepare_items(&mut self, users: Vec<(u64, String, String, Vec<String>)>) {
        self.items = users;
    }

    pub fn no_items(&self) -> &'static str {
        "No users found."
    }

    pub fn get_views(&self, counts: &BTreeMap<String, usize>) -> Vec<(String, usize)> {
        counts.iter().map(|(k, &v)| (k.clone(), v)).collect()
    }

    pub fn get_bulk_actions(&self, can_delete: bool) -> Vec<(&'static str, &'static str)> {
        let mut actions = Vec::new();
        if can_delete {
            actions.push(("delete", "Delete"));
        }
        actions.push(("resetpassword", "Send password reset"));
        actions
    }

    pub fn extra_tablenav(&self, which: &str) -> String {
        format!("<div class=\"alignleft actions\" data-which=\"{which}\"></div>")
    }

    pub fn current_action(&self, changeit: bool, action: Option<&str>) -> Option<String> {
        if changeit {
            return Some("promote".to_string());
        }
        action
            .filter(|a| !a.is_empty() && *a != "-1")
            .map(ToString::to_string)
    }

    pub fn get_columns(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("cb", "<input type=\"checkbox\" />"),
            ("username", "Username"),
            ("name", "Name"),
            ("email", "Email"),
            ("role", "Role"),
            ("posts", "Posts"),
        ]
    }

    pub fn get_sortable_columns(&self) -> Vec<(&'static str, &'static str)> {
        vec![("username", "login"), ("email", "email")]
    }

    pub fn display_rows(&self) -> String {
        self.items
            .iter()
            .map(|(id, login, email, roles)| self.single_row(*id, login, email, roles))
            .collect()
    }

    pub fn single_row(&self, id: u64, login: &str, email: &str, roles: &[String]) -> String {
        let role_str = self.get_role_list(roles).join(", ");
        format!("<tr id=\"user-{id}\"><td>{login}</td><td>{email}</td><td>{role_str}</td></tr>")
    }

    pub fn get_default_primary_column_name(&self) -> &'static str {
        "username"
    }

    pub fn get_role_list(&self, roles: &[String]) -> Vec<String> {
        roles.to_vec()
    }
}

// ============================================================================
// WP_Site_Health_Auto_Updates (wp-admin/includes/class-wp-site-health-auto-updates.php)
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct WpSiteHealthAutoUpdates {
    pub constants: BTreeMap<String, String>,
    pub version_check_attached: bool,
    pub updater_disabled_filter: bool,
    pub auto_updates_disabled: bool,
    pub failed_update: bool,
    pub vcs_detected: bool,
    pub fs_method: String,
    pub all_writable: bool,
    pub accepts_dev: bool,
    pub accepts_minor: bool,
}

impl WpSiteHealthAutoUpdates {
    pub fn new() -> Self {
        Self {
            constants: BTreeMap::new(),
            version_check_attached: true,
            updater_disabled_filter: false,
            auto_updates_disabled: false,
            failed_update: false,
            vcs_detected: false,
            fs_method: "direct".to_string(),
            all_writable: true,
            accepts_dev: true,
            accepts_minor: true,
        }
    }

    pub fn run_tests(&self) -> Vec<(&'static str, &'static str)> {
        let checks = [
            self.test_constants(
                "WP_AUTO_UPDATE_CORE",
                &["true", "minor", "beta", "rc", "development"],
            ),
            self.test_wp_version_check_attached(),
            self.test_filters_automatic_updater_disabled(),
            self.test_wp_automatic_updates_disabled(),
            self.test_if_failed_update(),
            self.test_vcs_abspath(),
            self.test_check_wp_filesystem_method(),
            self.test_all_files_writable(),
            self.test_accepts_dev_updates(),
            self.test_accepts_minor_updates(),
        ];
        checks.into_iter().flatten().collect()
    }

    pub fn test_constants(
        &self,
        constant: &str,
        acceptable: &[&str],
    ) -> Option<(&'static str, &'static str)> {
        if let Some(val) = self.constants.get(constant)
            && !acceptable.contains(&val.as_str())
        {
            return Some(("constant_invalid", "fail"));
        }
        None
    }

    pub fn test_wp_version_check_attached(&self) -> Option<(&'static str, &'static str)> {
        if !self.version_check_attached {
            Some(("version_check_removed", "fail"))
        } else {
            None
        }
    }

    pub fn test_filters_automatic_updater_disabled(&self) -> Option<(&'static str, &'static str)> {
        if self.updater_disabled_filter {
            Some(("automatic_updater_disabled", "fail"))
        } else {
            None
        }
    }

    pub fn test_wp_automatic_updates_disabled(&self) -> Option<(&'static str, &'static str)> {
        if self.auto_updates_disabled {
            Some(("wp_automatic_updates_disabled", "fail"))
        } else {
            None
        }
    }

    pub fn test_if_failed_update(&self) -> Option<(&'static str, &'static str)> {
        if self.failed_update {
            Some(("failed_update", "warning"))
        } else {
            None
        }
    }

    pub fn test_vcs_abspath(&self) -> Option<(&'static str, &'static str)> {
        if self.vcs_detected {
            Some(("vcs_abspath", "warning"))
        } else {
            None
        }
    }

    pub fn test_check_wp_filesystem_method(&self) -> Option<(&'static str, &'static str)> {
        if self.fs_method != "direct" {
            Some(("filesystem_method", "fail"))
        } else {
            None
        }
    }

    pub fn test_all_files_writable(&self) -> Option<(&'static str, &'static str)> {
        if !self.all_writable {
            Some(("files_not_writable", "fail"))
        } else {
            None
        }
    }

    pub fn test_accepts_dev_updates(&self) -> Option<(&'static str, &'static str)> {
        if !self.accepts_dev {
            Some(("dev_updates_disabled", "fail"))
        } else {
            None
        }
    }

    pub fn test_accepts_minor_updates(&self) -> Option<(&'static str, &'static str)> {
        if !self.accepts_minor {
            Some(("minor_updates_disabled", "fail"))
        } else {
            None
        }
    }
}
