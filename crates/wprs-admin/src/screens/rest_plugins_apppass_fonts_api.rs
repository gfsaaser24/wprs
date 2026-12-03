//! Port of 4 REST controllers (91 class/method symbols):
//! - `WP_REST_Plugins_Controller` (`wp-includes/rest-api/endpoints/class-wp-rest-plugins-controller.php`: 26 methods)
//! - `WP_REST_Application_Passwords_Controller` (`wp-includes/rest-api/endpoints/class-wp-rest-application-passwords-controller.php`: 1 class + 24 methods)
//! - `WP_REST_Font_Faces_Controller` (`wp-includes/rest-api/endpoints/class-wp-rest-font-faces-controller.php`: 1 class + 22 methods)
//! - `WP_REST_Font_Families_Controller` (`wp-includes/rest-api/endpoints/class-wp-rest-font-families-controller.php`: 1 class + 16 methods)

use std::collections::BTreeMap;

use wprs_hooks::{HookContext, apply_filters};
use wprs_php::Value;

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestError {
    pub code: String,
    pub message: String,
    pub status: u16,
}

impl RestError {
    pub fn new(code: &str, message: &str, status: u16) -> Self {
        Self {
            code: code.to_string(),
            message: message.to_string(),
            status,
        }
    }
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

fn sanitize_slug_title(s: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if (ch == '-' || ch == '_' || ch.is_whitespace()) && !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_end_matches('-').to_string()
}

// ============================================================================
// WP_REST_Plugins_Controller
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct RestPluginItem {
    pub file: String,
    pub name: String,
    pub plugin_uri: String,
    pub author: String,
    pub author_uri: String,
    pub description: String,
    pub version: String,
    pub network_only: bool,
    pub requires_wp: String,
    pub requires_php: String,
    pub textdomain: String,
    pub status: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct WpRestPluginsController {
    pub namespace: String,
    pub rest_base: String,
    pub is_multisite: bool,
    pub fs_direct: bool,
    pub plugins: BTreeMap<String, RestPluginItem>,
}

impl Default for WpRestPluginsController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestPluginsController {
    pub const PATTERN: &'static str = r"[^.\/]+(?:\/[^.\/]+)?";

    pub fn new() -> Self {
        Self {
            namespace: "wp/v2".to_string(),
            rest_base: "plugins".to_string(),
            is_multisite: false,
            fs_direct: true,
            plugins: BTreeMap::new(),
        }
    }

    pub fn register_routes(&self) -> Vec<String> {
        vec![
            format!("/{}/{}", self.namespace, self.rest_base),
            format!(
                "/{}/{}/(?P<plugin>{})",
                self.namespace,
                self.rest_base,
                Self::PATTERN
            ),
        ]
    }

    pub fn get_items_permissions_check(
        &self,
        can_activate: bool,
        logged_in: bool,
    ) -> Result<(), RestError> {
        if !can_activate {
            return Err(RestError::new(
                "rest_cannot_view_plugins",
                "Sorry, you are not allowed to manage plugins for this site.",
                if logged_in { 403 } else { 401 },
            ));
        }
        Ok(())
    }

    pub fn get_items(
        &self,
        search: Option<&str>,
        status_filter: &[String],
    ) -> Vec<BTreeMap<String, String>> {
        let mut out = Vec::new();
        for (file, item) in &self.plugins {
            if self.check_read_permission(file, true).is_err() {
                continue;
            }
            if !self.does_plugin_match_request(search, status_filter, item) {
                continue;
            }
            out.push(self.prepare_item_for_response(item));
        }
        out
    }

    pub fn get_item_permissions_check(
        &self,
        plugin: &str,
        can_activate: bool,
        can_manage_network: bool,
        logged_in: bool,
    ) -> Result<(), RestError> {
        if !can_activate {
            return Err(RestError::new(
                "rest_cannot_view_plugin",
                "Sorry, you are not allowed to manage plugins for this site.",
                if logged_in { 403 } else { 401 },
            ));
        }
        self.check_read_permission(plugin, can_manage_network)
    }

    pub fn get_item(&self, plugin: &str) -> Result<BTreeMap<String, String>, RestError> {
        let data = self.get_plugin_data(plugin)?;
        Ok(self.prepare_item_for_response(data))
    }

    pub fn check_read_permission(
        &self,
        plugin: &str,
        can_manage_network: bool,
    ) -> Result<(), RestError> {
        if !self.is_plugin_installed(plugin) {
            return Err(RestError::new(
                "rest_plugin_not_found",
                "Plugin not found.",
                404,
            ));
        }
        if !self.is_multisite {
            return Ok(());
        }
        if let Some(p) = self.plugins.get(plugin)
            && (!p.network_only || p.status != "inactive" || can_manage_network)
        {
            return Ok(());
        }
        Err(RestError::new(
            "rest_cannot_view_plugin",
            "Sorry, you are not allowed to manage this plugin.",
            403,
        ))
    }

    pub fn create_item_permissions_check(
        &self,
        status: &str,
        can_install: bool,
        can_activate: bool,
        logged_in: bool,
    ) -> Result<(), RestError> {
        let code = if logged_in { 403 } else { 401 };
        if !can_install {
            return Err(RestError::new(
                "rest_cannot_install_plugin",
                "Sorry, you are not allowed to install plugins on this site.",
                code,
            ));
        }
        if status != "inactive" && !can_activate {
            return Err(RestError::new(
                "rest_cannot_activate_plugin",
                "Sorry, you are not allowed to activate plugins for this site.",
                code,
            ));
        }
        Ok(())
    }

    pub fn create_item(
        &mut self,
        slug: &str,
        status: &str,
    ) -> Result<BTreeMap<String, String>, RestError> {
        self.is_filesystem_available()?;
        let file = format!("{slug}/{slug}.php");
        let item = RestPluginItem {
            file: file.clone(),
            name: slug.to_string(),
            status: status.to_string(),
            ..RestPluginItem::default()
        };
        self.plugins.insert(file.clone(), item.clone());
        Ok(self.prepare_item_for_response(&item))
    }

    pub fn update_item_permissions_check(
        &self,
        plugin: &str,
        new_status: &str,
        can_activate: bool,
        can_deactivate: bool,
        can_manage_network: bool,
    ) -> Result<(), RestError> {
        let cur = self.get_plugin_status(plugin);
        self.plugin_status_permission_check(
            plugin,
            new_status,
            &cur,
            can_activate,
            can_deactivate,
            can_manage_network,
        )
    }

    pub fn update_item(
        &mut self,
        plugin: &str,
        new_status: &str,
    ) -> Result<BTreeMap<String, String>, RestError> {
        let cur = self.get_plugin_status(plugin);
        self.handle_plugin_status(plugin, new_status, &cur)?;
        let data = self.get_plugin_data(plugin)?;
        Ok(self.prepare_item_for_response(data))
    }

    pub fn delete_item_permissions_check(
        &self,
        plugin: &str,
        can_delete: bool,
        logged_in: bool,
    ) -> Result<(), RestError> {
        if !can_delete {
            return Err(RestError::new(
                "rest_cannot_delete_plugin",
                "Sorry, you are not allowed to delete plugins for this site.",
                if logged_in { 403 } else { 401 },
            ));
        }
        self.check_read_permission(plugin, true)
    }

    pub fn delete_item(&mut self, plugin: &str) -> Result<BTreeMap<String, String>, RestError> {
        self.is_filesystem_available()?;
        let status = self.get_plugin_status(plugin);
        if status != "inactive" {
            return Err(RestError::new(
                "rest_cannot_delete_active_plugin",
                "Cannot delete an active plugin. Please deactivate it first.",
                400,
            ));
        }
        let prev = self
            .plugins
            .remove(plugin)
            .ok_or_else(|| RestError::new("rest_plugin_not_found", "Plugin not found.", 404))?;
        Ok(self.prepare_item_for_response(&prev))
    }

    pub fn prepare_item_for_response(&self, item: &RestPluginItem) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        let file_no_ext = item.file.strip_suffix(".php").unwrap_or(&item.file);
        out.insert("plugin".to_string(), file_no_ext.to_string());
        out.insert("status".to_string(), item.status.clone());
        out.insert("name".to_string(), item.name.clone());
        out.insert("plugin_uri".to_string(), item.plugin_uri.clone());
        out.insert("author".to_string(), item.author.clone());
        out.insert("author_uri".to_string(), item.author_uri.clone());
        out.insert("version".to_string(), item.version.clone());
        out.insert("network_only".to_string(), item.network_only.to_string());
        out.insert("requires_wp".to_string(), item.requires_wp.clone());
        out.insert("requires_php".to_string(), item.requires_php.clone());
        out.insert("textdomain".to_string(), item.textdomain.clone());
        out
    }

    pub fn prepare_links(&self, plugin_file: &str, base_url: &str) -> BTreeMap<String, String> {
        let slug = plugin_file.strip_suffix(".php").unwrap_or(plugin_file);
        let mut links = BTreeMap::new();
        links.insert(
            "self".to_string(),
            format!("{base_url}/{}/{}/{slug}", self.namespace, self.rest_base),
        );
        links
    }

    pub fn get_plugin_data(&self, plugin: &str) -> Result<&RestPluginItem, RestError> {
        self.plugins
            .get(plugin)
            .ok_or_else(|| RestError::new("rest_plugin_not_found", "Plugin not found.", 404))
    }

    pub fn get_plugin_status(&self, plugin: &str) -> String {
        self.plugins
            .get(plugin)
            .map(|p| p.status.clone())
            .unwrap_or_else(|| "inactive".to_string())
    }

    pub fn plugin_status_permission_check(
        &self,
        _plugin: &str,
        new_status: &str,
        current_status: &str,
        can_activate: bool,
        can_deactivate: bool,
        can_manage_network: bool,
    ) -> Result<(), RestError> {
        if self.is_multisite
            && (new_status == "network-active" || current_status == "network-active")
            && !can_manage_network
        {
            return Err(RestError::new(
                "rest_cannot_manage_network_plugins",
                "Sorry, you are not allowed to manage network plugins.",
                403,
            ));
        }
        if (new_status == "active" || new_status == "network-active") && !can_activate {
            return Err(RestError::new(
                "rest_cannot_activate_plugin",
                "Sorry, you are not allowed to activate this plugin.",
                403,
            ));
        }
        if new_status == "inactive" && !can_deactivate {
            return Err(RestError::new(
                "rest_cannot_deactivate_plugin",
                "Sorry, you are not allowed to deactivate this plugin.",
                403,
            ));
        }
        Ok(())
    }

    pub fn handle_plugin_status(
        &mut self,
        plugin: &str,
        new_status: &str,
        current_status: &str,
    ) -> Result<(), RestError> {
        let Some(item) = self.plugins.get_mut(plugin) else {
            return Err(RestError::new(
                "rest_plugin_not_found",
                "Plugin not found.",
                404,
            ));
        };
        if new_status == "inactive" {
            item.status = "inactive".to_string();
            return Ok(());
        }
        if new_status == "active" && current_status == "network-active" {
            return Ok(());
        }
        let network_activate = new_status == "network-active";
        if self.is_multisite && !network_activate && item.network_only {
            return Err(RestError::new(
                "rest_network_only_plugin",
                "Network only plugin must be network activated.",
                400,
            ));
        }
        item.status = new_status.to_string();
        Ok(())
    }

    pub fn validate_plugin_param(&self, file: &str) -> bool {
        if file.is_empty()
            || file.contains("..")
            || file.contains('.')
            || file.starts_with('/')
            || file.ends_with('/')
        {
            return false;
        }
        file.matches('/').count() <= 1
    }

    pub fn sanitize_plugin_param(&self, file: &str) -> String {
        let clean = file.trim().trim_start_matches('/');
        format!("{clean}.php")
    }

    pub fn does_plugin_match_request(
        &self,
        search: Option<&str>,
        status: &[String],
        item: &RestPluginItem,
    ) -> bool {
        if let Some(q) = search
            && !q.is_empty()
        {
            let fields = [
                &item.name,
                &item.description,
                &item.author,
                &item.file,
                &item.textdomain,
            ];
            let matched = fields.iter().any(|f| strip_tags_simple(f).contains(q));
            if !matched {
                return false;
            }
        }
        status.is_empty() || status.contains(&item.status)
    }

    pub fn is_plugin_installed(&self, plugin: &str) -> bool {
        self.plugins.contains_key(plugin)
    }

    pub fn is_filesystem_available(&self) -> Result<(), RestError> {
        if self.fs_direct {
            Ok(())
        } else {
            Err(RestError::new(
                "fs_unavailable",
                "The filesystem is currently unavailable for managing plugins.",
                500,
            ))
        }
    }

    pub fn get_item_schema(&self) -> Vec<&'static str> {
        vec![
            "plugin",
            "status",
            "name",
            "plugin_uri",
            "author",
            "author_uri",
            "description",
            "version",
            "network_only",
            "requires_wp",
            "requires_php",
            "textdomain",
        ]
    }

    pub fn get_collection_params(&self) -> Vec<&'static str> {
        vec!["context", "search", "status"]
    }
}

// ============================================================================
// WP_REST_Application_Passwords_Controller
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct AppPasswordRecord {
    pub uuid: String,
    pub app_id: String,
    pub name: String,
    pub created: u64,
    pub last_used: Option<u64>,
    pub last_ip: Option<String>,
    pub new_password: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct WpRestApplicationPasswordsController {
    pub namespace: String,
    pub rest_base: String,
    pub available: bool,
    pub current_user_id: u64,
    pub authenticated_uuid: Option<String>,
    pub passwords: BTreeMap<u64, Vec<AppPasswordRecord>>,
}

impl Default for WpRestApplicationPasswordsController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestApplicationPasswordsController {
    pub fn new() -> Self {
        Self {
            namespace: "wp/v2".to_string(),
            rest_base: r"users/(?P<user_id>(?:[\d]+|me))/application-passwords".to_string(),
            available: true,
            current_user_id: 1,
            authenticated_uuid: None,
            passwords: BTreeMap::new(),
        }
    }

    pub fn register_routes(&self) -> Vec<String> {
        vec![
            format!("/{}/{}", self.namespace, self.rest_base),
            format!("/{}/{}/introspect", self.namespace, self.rest_base),
            format!("/{}/{}/(?P<uuid>[\\w\\-]+)", self.namespace, self.rest_base),
        ]
    }

    pub fn get_user(&self, user_id_param: &str) -> Result<u64, RestError> {
        if !self.available {
            return Err(RestError::new(
                "application_passwords_disabled",
                "Application passwords are not available.",
                501,
            ));
        }
        if user_id_param == "me" {
            if self.current_user_id == 0 {
                return Err(RestError::new(
                    "rest_not_logged_in",
                    "You are not currently logged in.",
                    401,
                ));
            }
            return Ok(self.current_user_id);
        }
        let id: i64 = user_id_param.parse().unwrap_or(0);
        if id <= 0 {
            return Err(RestError::new(
                "rest_user_invalid_id",
                "Invalid user ID.",
                404,
            ));
        }
        Ok(id as u64)
    }

    pub fn get_application_password(
        &self,
        user_id_param: &str,
        uuid: &str,
    ) -> Result<AppPasswordRecord, RestError> {
        let uid = self.get_user(user_id_param)?;
        self.passwords
            .get(&uid)
            .and_then(|list| list.iter().find(|p| p.uuid == uuid))
            .cloned()
            .ok_or_else(|| {
                RestError::new(
                    "rest_application_password_not_found",
                    "Application password not found.",
                    404,
                )
            })
    }

    pub fn get_items_permissions_check(
        &self,
        user_id_param: &str,
        can_list: bool,
    ) -> Result<(), RestError> {
        let _ = self.get_user(user_id_param)?;
        if !can_list {
            return Err(RestError::new(
                "rest_cannot_list_application_passwords",
                "Sorry, you are not allowed to list application passwords for this user.",
                403,
            ));
        }
        Ok(())
    }

    pub fn get_items(
        &self,
        user_id_param: &str,
    ) -> Result<Vec<BTreeMap<String, String>>, RestError> {
        let uid = self.get_user(user_id_param)?;
        let list = self.passwords.get(&uid).cloned().unwrap_or_default();
        Ok(list
            .iter()
            .map(|p| self.prepare_item_for_response(p))
            .collect())
    }

    pub fn get_item_permissions_check(
        &self,
        user_id_param: &str,
        can_read: bool,
    ) -> Result<(), RestError> {
        let _ = self.get_user(user_id_param)?;
        if !can_read {
            return Err(RestError::new(
                "rest_cannot_read_application_password",
                "Sorry, you are not allowed to read this application password.",
                403,
            ));
        }
        Ok(())
    }

    pub fn get_item(
        &self,
        user_id_param: &str,
        uuid: &str,
    ) -> Result<BTreeMap<String, String>, RestError> {
        let p = self.get_application_password(user_id_param, uuid)?;
        Ok(self.prepare_item_for_response(&p))
    }

    pub fn create_item_permissions_check(
        &self,
        user_id_param: &str,
        can_create: bool,
    ) -> Result<(), RestError> {
        let _ = self.get_user(user_id_param)?;
        if !can_create {
            return Err(RestError::new(
                "rest_cannot_create_application_passwords",
                "Sorry, you are not allowed to create application passwords for this user.",
                403,
            ));
        }
        Ok(())
    }

    pub fn create_item(
        &mut self,
        ctx: &mut impl HookContext,
        user_id_param: &str,
        name: &str,
        app_id: &str,
    ) -> Result<BTreeMap<String, String>, RestError> {
        let uid = self.get_user(user_id_param)?;
        let mut prepared = self.prepare_item_for_database(ctx, name, app_id, None);
        prepared.uuid = format!(
            "uuid-{}-{}",
            uid,
            self.passwords.get(&uid).map_or(0, Vec::len) + 1
        );
        prepared.new_password = Some("abcd efgh ijkl mnop qrst uvwx".to_string());
        self.passwords
            .entry(uid)
            .or_default()
            .push(prepared.clone());
        Ok(self.prepare_item_for_response(&prepared))
    }

    pub fn update_item_permissions_check(
        &self,
        user_id_param: &str,
        can_edit: bool,
    ) -> Result<(), RestError> {
        let _ = self.get_user(user_id_param)?;
        if !can_edit {
            return Err(RestError::new(
                "rest_cannot_edit_application_password",
                "Sorry, you are not allowed to edit this application password.",
                403,
            ));
        }
        Ok(())
    }

    pub fn update_item(
        &mut self,
        ctx: &mut impl HookContext,
        user_id_param: &str,
        uuid: &str,
        new_name: &str,
    ) -> Result<BTreeMap<String, String>, RestError> {
        let uid = self.get_user(user_id_param)?;
        let prepared = self.prepare_item_for_database(ctx, new_name, "", Some(uuid));
        let list = self.passwords.get_mut(&uid).ok_or_else(|| {
            RestError::new(
                "rest_application_password_not_found",
                "Application password not found.",
                404,
            )
        })?;
        let item = list.iter_mut().find(|p| p.uuid == uuid).ok_or_else(|| {
            RestError::new(
                "rest_application_password_not_found",
                "Application password not found.",
                404,
            )
        })?;
        item.name = prepared.name;
        let cloned = item.clone();
        Ok(self.prepare_item_for_response(&cloned))
    }

    pub fn delete_items_permissions_check(
        &self,
        user_id_param: &str,
        can_delete: bool,
    ) -> Result<(), RestError> {
        let _ = self.get_user(user_id_param)?;
        if !can_delete {
            return Err(RestError::new(
                "rest_cannot_delete_application_passwords",
                "Sorry, you are not allowed to delete application passwords for this user.",
                403,
            ));
        }
        Ok(())
    }

    pub fn delete_items(&mut self, user_id_param: &str) -> Result<usize, RestError> {
        let uid = self.get_user(user_id_param)?;
        let n = self.passwords.remove(&uid).map_or(0, |v| v.len());
        Ok(n)
    }

    pub fn delete_item_permissions_check(
        &self,
        user_id_param: &str,
        can_delete: bool,
    ) -> Result<(), RestError> {
        let _ = self.get_user(user_id_param)?;
        if !can_delete {
            return Err(RestError::new(
                "rest_cannot_delete_application_password",
                "Sorry, you are not allowed to delete this application password.",
                403,
            ));
        }
        Ok(())
    }

    pub fn delete_item(
        &mut self,
        user_id_param: &str,
        uuid: &str,
    ) -> Result<BTreeMap<String, String>, RestError> {
        let uid = self.get_user(user_id_param)?;
        let list = self.passwords.get_mut(&uid).ok_or_else(|| {
            RestError::new(
                "rest_application_password_not_found",
                "Application password not found.",
                404,
            )
        })?;
        let pos = list.iter().position(|p| p.uuid == uuid).ok_or_else(|| {
            RestError::new(
                "rest_application_password_not_found",
                "Application password not found.",
                404,
            )
        })?;
        let removed = list.remove(pos);
        Ok(self.prepare_item_for_response(&removed))
    }

    pub fn get_current_item_permissions_check(
        &self,
        user_id_param: &str,
        can_read: bool,
    ) -> Result<(), RestError> {
        let _ = self.get_user(user_id_param)?;
        if !can_read {
            return Err(RestError::new(
                "rest_cannot_introspect_app_password_for_non_authenticated_user",
                "The authenticated application password can only be introspected for the current user.",
                403,
            ));
        }
        Ok(())
    }

    pub fn get_current_item(
        &self,
        user_id_param: &str,
    ) -> Result<BTreeMap<String, String>, RestError> {
        let uid = self.get_user(user_id_param)?;
        let Some(uuid) = self.authenticated_uuid.as_deref() else {
            return Err(RestError::new(
                "rest_no_authenticated_app_password",
                "Cannot introspect application password.",
                404,
            ));
        };
        let p = self
            .passwords
            .get(&uid)
            .and_then(|l| l.iter().find(|p| p.uuid == uuid))
            .ok_or_else(|| {
                RestError::new(
                    "rest_application_password_not_found",
                    "Application password not found.",
                    500,
                )
            })?;
        Ok(self.prepare_item_for_response(p))
    }

    pub fn do_permissions_check(
        &self,
        user_id_param: &str,
        can_edit_user: bool,
    ) -> Result<(), RestError> {
        let _ = self.get_user(user_id_param)?;
        if !can_edit_user {
            return Err(RestError::new(
                "rest_cannot_manage_application_passwords",
                "Sorry, you are not allowed to manage application passwords for this user.",
                403,
            ));
        }
        Ok(())
    }

    pub fn prepare_item_for_database(
        &self,
        ctx: &mut impl HookContext,
        name: &str,
        app_id: &str,
        uuid: Option<&str>,
    ) -> AppPasswordRecord {
        let _ = apply_filters(
            ctx,
            "rest_pre_insert_application_password",
            Value::String(name.as_bytes().to_vec()),
            &[],
        );
        AppPasswordRecord {
            uuid: uuid.unwrap_or("").to_string(),
            app_id: if uuid.is_none() {
                app_id.to_string()
            } else {
                String::new()
            },
            name: name.to_string(),
            created: 1_700_000_000,
            last_used: None,
            last_ip: None,
            new_password: None,
        }
    }

    pub fn prepare_item_for_response(&self, item: &AppPasswordRecord) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        out.insert("uuid".to_string(), item.uuid.clone());
        out.insert("app_id".to_string(), item.app_id.clone());
        out.insert("name".to_string(), item.name.clone());
        if let Some(pw) = &item.new_password {
            out.insert("password".to_string(), pw.clone());
        }
        out
    }

    pub fn prepare_links(
        &self,
        user_id: u64,
        uuid: &str,
        base_url: &str,
    ) -> BTreeMap<String, String> {
        let mut links = BTreeMap::new();
        links.insert(
            "self".to_string(),
            format!(
                "{base_url}/{}/users/{user_id}/application-passwords/{uuid}",
                self.namespace
            ),
        );
        links
    }

    pub fn get_collection_params(&self) -> Vec<&'static str> {
        vec!["context"]
    }

    pub fn get_item_schema(&self) -> Vec<&'static str> {
        vec![
            "uuid",
            "app_id",
            "name",
            "password",
            "created",
            "last_used",
            "last_ip",
        ]
    }
}

// ============================================================================
// WP_REST_Font_Faces_Controller
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct FontFacePost {
    pub id: u64,
    pub parent_id: u64,
    pub title: String,
    pub slug: String,
    pub settings: BTreeMap<String, String>,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct WpRestFontFacesController {
    pub namespace: String,
    pub rest_base: String,
    pub post_type: String,
    pub fonts_basedir: String,
    pub families: Vec<u64>,
    pub faces: BTreeMap<u64, FontFacePost>,
    next_id: u64,
}

impl Default for WpRestFontFacesController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestFontFacesController {
    pub const LATEST_THEME_JSON_VERSION_SUPPORTED: u32 = 3;

    pub fn new() -> Self {
        Self {
            namespace: "wp/v2".to_string(),
            rest_base: r"font-families/(?P<font_family_id>[\d]+)/font-faces".to_string(),
            post_type: "wp_font_face".to_string(),
            fonts_basedir: "/var/www/wp-content/uploads/fonts".to_string(),
            families: Vec::new(),
            faces: BTreeMap::new(),
            next_id: 100,
        }
    }

    pub fn register_routes(&self) -> Vec<String> {
        vec![
            format!("/{}/{}", self.namespace, self.rest_base),
            format!("/{}/{}/(?P<id>[\\d]+)", self.namespace, self.rest_base),
        ]
    }

    pub fn get_items_permissions_check(&self, can_read: bool) -> Result<(), RestError> {
        if !can_read {
            return Err(RestError::new(
                "rest_cannot_read",
                "Sorry, you are not allowed to access font faces.",
                403,
            ));
        }
        Ok(())
    }

    pub fn get_item_permissions_check(&self, id: u64, can_read: bool) -> Result<(), RestError> {
        if !self.faces.contains_key(&id) {
            return Err(RestError::new(
                "rest_post_invalid_id",
                "Invalid post ID.",
                404,
            ));
        }
        if !can_read {
            return Err(RestError::new(
                "rest_cannot_read",
                "Sorry, you are not allowed to access this font face.",
                403,
            ));
        }
        Ok(())
    }

    pub fn validate_create_font_face_settings(
        &self,
        settings: &BTreeMap<String, String>,
        files: &[String],
    ) -> Result<(), RestError> {
        for req in ["fontFamily", "src"] {
            let val = settings.get(req).map(String::as_str).unwrap_or("");
            if val.trim().is_empty() {
                return Err(RestError::new(
                    "rest_invalid_param",
                    &format!("font_face_setting[ {req} ] cannot be empty."),
                    400,
                ));
            }
        }
        let src = settings
            .get("src")
            .map(String::as_str)
            .unwrap_or("")
            .trim_start();
        let is_url = src.starts_with("http://") || src.starts_with("https://");
        if !is_url && !files.iter().any(|f| f == src) {
            return Err(RestError::new(
                "rest_invalid_param",
                "font_face_settings[src] must be a valid URL or file reference.",
                400,
            ));
        }
        Ok(())
    }

    pub fn sanitize_font_face_settings(
        &self,
        raw: &BTreeMap<String, String>,
    ) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for (k, v) in raw {
            let clean = if k == "src" {
                self.sanitize_src(v)
            } else {
                v.trim().to_string()
            };
            out.insert(k.clone(), clean);
        }
        out
    }

    pub fn get_items(
        &self,
        font_family_id: u64,
    ) -> Result<Vec<BTreeMap<String, String>>, RestError> {
        self.get_parent_font_family_post(font_family_id)?;
        Ok(self
            .faces
            .values()
            .filter(|f| f.parent_id == font_family_id)
            .map(|f| self.prepare_item_for_response(f))
            .collect())
    }

    pub fn get_item(
        &self,
        font_family_id: u64,
        id: u64,
    ) -> Result<BTreeMap<String, String>, RestError> {
        self.get_parent_font_family_post(font_family_id)?;
        let post = self
            .faces
            .get(&id)
            .ok_or_else(|| RestError::new("rest_post_invalid_id", "Invalid post ID.", 404))?;
        if post.parent_id != font_family_id {
            return Err(RestError::new(
                "rest_font_face_parent_id_mismatch",
                "The font face does not belong to the specified font family.",
                404,
            ));
        }
        Ok(self.prepare_item_for_response(post))
    }

    pub fn create_item(
        &mut self,
        font_family_id: u64,
        raw_settings: &BTreeMap<String, String>,
    ) -> Result<BTreeMap<String, String>, RestError> {
        self.get_parent_font_family_post(font_family_id)?;
        let sanitized = self.sanitize_font_face_settings(raw_settings);
        let post = self.prepare_item_for_database(font_family_id, &sanitized);
        let id = post.id;
        self.faces.insert(id, post.clone());
        Ok(self.prepare_item_for_response(&post))
    }

    pub fn delete_item(
        &mut self,
        font_family_id: u64,
        id: u64,
        force: bool,
    ) -> Result<BTreeMap<String, String>, RestError> {
        if !force {
            return Err(RestError::new(
                "rest_trash_not_supported",
                "Font faces do not support trashing. Set \"force=true\" to delete.",
                501,
            ));
        }
        self.get_parent_font_family_post(font_family_id)?;
        let prev = self
            .faces
            .remove(&id)
            .ok_or_else(|| RestError::new("rest_post_invalid_id", "Invalid post ID.", 404))?;
        Ok(self.prepare_item_for_response(&prev))
    }

    pub fn prepare_item_for_response(&self, item: &FontFacePost) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        out.insert("id".to_string(), item.id.to_string());
        out.insert(
            "theme_json_version".to_string(),
            Self::LATEST_THEME_JSON_VERSION_SUPPORTED.to_string(),
        );
        out.insert("parent".to_string(), item.parent_id.to_string());
        for (k, v) in self.get_settings_from_post(item) {
            out.insert(format!("font_face_settings.{k}"), v);
        }
        out
    }

    pub fn get_item_schema(&self) -> Vec<&'static str> {
        vec!["id", "theme_json_version", "parent", "font_face_settings"]
    }

    pub fn get_public_item_schema(&self) -> Vec<&'static str> {
        self.get_item_schema()
    }

    pub fn get_collection_params(&self) -> Vec<&'static str> {
        vec!["context", "page", "per_page", "order", "orderby"]
    }

    pub fn get_create_params(&self) -> Vec<&'static str> {
        vec!["theme_json_version", "font_face_settings"]
    }

    pub fn get_parent_font_family_post(&self, font_family_id: u64) -> Result<u64, RestError> {
        if font_family_id == 0 || !self.families.contains(&font_family_id) {
            return Err(RestError::new(
                "rest_post_invalid_parent",
                "Invalid post parent ID.",
                404,
            ));
        }
        Ok(font_family_id)
    }

    pub fn prepare_links(&self, post: &FontFacePost, base_url: &str) -> BTreeMap<String, String> {
        let mut links = BTreeMap::new();
        links.insert(
            "self".to_string(),
            format!(
                "{base_url}/{}/font-families/{}/font-faces/{}",
                self.namespace, post.parent_id, post.id
            ),
        );
        links.insert(
            "collection".to_string(),
            format!(
                "{base_url}/{}/font-families/{}/font-faces",
                self.namespace, post.parent_id
            ),
        );
        links.insert(
            "parent".to_string(),
            format!(
                "{base_url}/{}/font-families/{}",
                self.namespace, post.parent_id
            ),
        );
        links
    }

    pub fn prepare_item_for_database(
        &mut self,
        font_family_id: u64,
        settings: &BTreeMap<String, String>,
    ) -> FontFacePost {
        let id = self.next_id;
        self.next_id += 1;
        let family = settings
            .get("fontFamily")
            .map(String::as_str)
            .unwrap_or("font");
        let style = settings
            .get("fontStyle")
            .map(String::as_str)
            .unwrap_or("normal");
        let weight = settings
            .get("fontWeight")
            .map(String::as_str)
            .unwrap_or("400");
        let title = format!("{family};{style};{weight}");
        FontFacePost {
            id,
            parent_id: font_family_id,
            slug: sanitize_slug_title(&title),
            title,
            settings: settings.clone(),
        }
    }

    pub fn sanitize_src(&self, value: &str) -> String {
        value.trim_start().to_string()
    }

    pub fn handle_font_file_upload(&self, filename: &str) -> Result<String, RestError> {
        if filename.ends_with(".woff2") || filename.ends_with(".ttf") || filename.ends_with(".otf")
        {
            Ok(format!("{}/{filename}", self.fonts_basedir))
        } else {
            Err(self.handle_font_file_upload_error(
                filename,
                "Sorry, you are not allowed to upload this file type.",
            ))
        }
    }

    pub fn handle_font_file_upload_error(&self, _file: &str, message: &str) -> RestError {
        if message == "Sorry, you are not allowed to upload this file type." {
            RestError::new("rest_font_upload_invalid_file_type", message, 400)
        } else {
            RestError::new("rest_font_upload_unknown_error", message, 500)
        }
    }

    pub fn relative_fonts_path(&self, path: &str) -> String {
        if let Some(stripped) = path.strip_prefix(&self.fonts_basedir) {
            stripped.trim_start_matches('/').to_string()
        } else {
            path.to_string()
        }
    }

    pub fn get_settings_from_post(&self, post: &FontFacePost) -> BTreeMap<String, String> {
        post.settings.clone()
    }
}

// ============================================================================
// WP_REST_Font_Families_Controller
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct FontFamilyPost {
    pub id: u64,
    pub name: String,
    pub slug: String,
    pub font_family: String,
    pub preview: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct WpRestFontFamiliesController {
    pub namespace: String,
    pub rest_base: String,
    pub post_type: String,
    pub families: BTreeMap<u64, FontFamilyPost>,
    pub face_ids: BTreeMap<u64, Vec<u64>>,
    next_id: u64,
}

impl Default for WpRestFontFamiliesController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestFontFamiliesController {
    pub const LATEST_THEME_JSON_VERSION_SUPPORTED: u32 = 3;

    pub fn new() -> Self {
        Self {
            namespace: "wp/v2".to_string(),
            rest_base: "font-families".to_string(),
            post_type: "wp_font_family".to_string(),
            families: BTreeMap::new(),
            face_ids: BTreeMap::new(),
            next_id: 10,
        }
    }

    pub fn get_items_permissions_check(&self, can_read: bool) -> Result<(), RestError> {
        if !can_read {
            return Err(RestError::new(
                "rest_cannot_read",
                "Sorry, you are not allowed to access font families.",
                403,
            ));
        }
        Ok(())
    }

    pub fn get_item_permissions_check(&self, id: u64, can_read: bool) -> Result<(), RestError> {
        if !self.families.contains_key(&id) {
            return Err(RestError::new(
                "rest_post_invalid_id",
                "Invalid post ID.",
                404,
            ));
        }
        if !can_read {
            return Err(RestError::new(
                "rest_cannot_read",
                "Sorry, you are not allowed to access this font family.",
                403,
            ));
        }
        Ok(())
    }

    pub fn validate_font_family_settings(
        &self,
        settings: &BTreeMap<String, String>,
        is_update: bool,
    ) -> Result<(), RestError> {
        if is_update && settings.contains_key("slug") {
            return Err(RestError::new(
                "rest_invalid_param",
                "font_family_settings[slug] cannot be updated.",
                400,
            ));
        }
        if !is_update {
            for req in ["name", "slug", "fontFamily"] {
                if settings.get(req).is_none_or(|v| v.trim().is_empty()) {
                    return Err(RestError::new(
                        "rest_invalid_param",
                        &format!("font_family_settings[ {req} ] cannot be empty."),
                        400,
                    ));
                }
            }
        }
        Ok(())
    }

    pub fn sanitize_font_family_settings(
        &self,
        raw: &BTreeMap<String, String>,
    ) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for (k, v) in raw {
            let clean = if k == "slug" {
                sanitize_slug_title(v)
            } else {
                v.trim().to_string()
            };
            out.insert(k.clone(), clean);
        }
        out
    }

    pub fn create_item(
        &mut self,
        raw_settings: &BTreeMap<String, String>,
    ) -> Result<BTreeMap<String, String>, RestError> {
        let sanitized = self.sanitize_font_family_settings(raw_settings);
        let slug = sanitized.get("slug").cloned().unwrap_or_default();
        if self.families.values().any(|f| f.slug == slug) {
            return Err(RestError::new(
                "rest_duplicate_font_family",
                &format!("A font family with slug \"{slug}\" already exists."),
                400,
            ));
        }
        let post = self.prepare_item_for_database(&sanitized, None)?;
        let id = post.id;
        self.families.insert(id, post.clone());
        Ok(self.prepare_item_for_response(&post))
    }

    pub fn delete_item(
        &mut self,
        id: u64,
        force: bool,
    ) -> Result<BTreeMap<String, String>, RestError> {
        if !force {
            return Err(RestError::new(
                "rest_trash_not_supported",
                "Font faces do not support trashing. Set \"force=true\" to delete.",
                501,
            ));
        }
        let prev = self
            .families
            .remove(&id)
            .ok_or_else(|| RestError::new("rest_post_invalid_id", "Invalid post ID.", 404))?;
        Ok(self.prepare_item_for_response(&prev))
    }

    pub fn prepare_item_for_response(&self, item: &FontFamilyPost) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        out.insert("id".to_string(), item.id.to_string());
        out.insert(
            "theme_json_version".to_string(),
            Self::LATEST_THEME_JSON_VERSION_SUPPORTED.to_string(),
        );
        for (k, v) in self.get_settings_from_post(item) {
            out.insert(format!("font_family_settings.{k}"), v);
        }
        out
    }

    pub fn get_item_schema(&self) -> Vec<&'static str> {
        vec!["id", "theme_json_version", "font_family_settings"]
    }

    pub fn get_public_item_schema(&self) -> Vec<&'static str> {
        self.get_item_schema()
    }

    pub fn get_collection_params(&self) -> Vec<&'static str> {
        vec![
            "context", "page", "per_page", "order", "orderby", "include", "exclude",
        ]
    }

    pub fn get_endpoint_args_for_item_schema(&self, method: &str) -> Vec<&'static str> {
        if method == "POST" || method == "PUT" || method == "PATCH" {
            vec!["theme_json_version", "font_family_settings"]
        } else {
            vec![]
        }
    }

    pub fn get_font_face_ids(&self, font_family_id: u64) -> Vec<u64> {
        self.face_ids
            .get(&font_family_id)
            .cloned()
            .unwrap_or_default()
    }

    pub fn prepare_links(
        &self,
        post: &FontFamilyPost,
        base_url: &str,
    ) -> BTreeMap<String, Vec<String>> {
        let mut links = BTreeMap::new();
        links.insert(
            "self".to_string(),
            vec![format!(
                "{base_url}/{}/{}/{}",
                self.namespace, self.rest_base, post.id
            )],
        );
        links.insert(
            "collection".to_string(),
            vec![format!("{base_url}/{}/{}", self.namespace, self.rest_base)],
        );
        links.insert(
            "font_faces".to_string(),
            self.prepare_font_face_links(post.id, base_url),
        );
        links
    }

    pub fn prepare_font_face_links(&self, font_family_id: u64, base_url: &str) -> Vec<String> {
        self.get_font_face_ids(font_family_id)
            .into_iter()
            .map(|fid| {
                format!(
                    "{base_url}/{}/{}/{font_family_id}/font-faces/{fid}",
                    self.namespace, self.rest_base
                )
            })
            .collect()
    }

    pub fn prepare_item_for_database(
        &mut self,
        settings: &BTreeMap<String, String>,
        existing_id: Option<u64>,
    ) -> Result<FontFamilyPost, RestError> {
        if let Some(id) = existing_id {
            let existing = self
                .families
                .get(&id)
                .ok_or_else(|| RestError::new("rest_post_invalid_id", "Invalid post ID.", 404))?;
            let mut merged = self.get_settings_from_post(existing);
            for (k, v) in settings {
                merged.insert(k.clone(), v.clone());
            }
            return Ok(FontFamilyPost {
                id,
                name: merged.get("name").cloned().unwrap_or_default(),
                slug: merged.get("slug").cloned().unwrap_or_default(),
                font_family: merged.get("fontFamily").cloned().unwrap_or_default(),
                preview: merged.get("preview").cloned().unwrap_or_default(),
            });
        }
        let id = self.next_id;
        self.next_id += 1;
        Ok(FontFamilyPost {
            id,
            name: settings.get("name").cloned().unwrap_or_default(),
            slug: sanitize_slug_title(settings.get("slug").map(String::as_str).unwrap_or("")),
            font_family: settings.get("fontFamily").cloned().unwrap_or_default(),
            preview: settings.get("preview").cloned().unwrap_or_default(),
        })
    }

    pub fn get_settings_from_post(&self, post: &FontFamilyPost) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        out.insert("name".to_string(), post.name.clone());
        out.insert("slug".to_string(), post.slug.clone());
        out.insert("fontFamily".to_string(), post.font_family.clone());
        out.insert("preview".to_string(), post.preview.clone());
        out
    }
}
