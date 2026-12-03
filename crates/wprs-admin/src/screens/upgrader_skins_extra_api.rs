//! Ports of the remaining 6 Upgrader/Installer Skin classes (32 methods + 8 hooks):
//! - `Bulk_Upgrader_Skin` (12 methods)
//! - `Bulk_Plugin_Upgrader_Skin` (4 methods + 1 hook)
//! - `Bulk_Theme_Upgrader_Skin` (4 methods + 1 hook)
//! - `File_Upload_Upgrader` (2 methods)
//! - `Plugin_Installer_Skin` (5 methods + 3 hooks)
//! - `Theme_Installer_Skin` (5 methods + 3 hooks)

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use wprs_formatting::escaping::{EscapeContext, esc_js};
use wprs_formatting::kses::KsesContext;
use wprs_formatting::query_arg::{add_query_arg, wp_admin_notice};
use wprs_formatting::strings::sanitize_file_name;
use wprs_formatting::text::strip_all_tags;
use wprs_formatting::url::UrlContext;
use wprs_hooks::{HookContext, apply_filters};
use wprs_php::functions_php::{
    is_php_version_compatible, is_wp_version_compatible, php_version_compare, wp_normalize_path,
};
use wprs_php::{Key, PhpArray, Value};

use crate::admin::plugin_api::php_push;
use crate::admin::upgrader_skins_api::{
    SkinMessage, SkinWpError, WpUpgraderSkin, esc_attr_str, esc_html_str, esc_url_str, php_string,
    strip_tags, urlencode, wp_vsprintf,
};

fn esc_js_str<C: EscapeContext>(ctx: &mut C, s: &str) -> String {
    esc_js(ctx, s.as_bytes())
        .map(|b| php_string(&b))
        .unwrap_or_else(|_| s.to_owned())
}

fn wp_strip_all_tags_str(s: &str) -> String {
    strip_all_tags::<std::convert::Infallible>(&Value::String(s.as_bytes().to_vec()), false)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_else(|_| strip_tags(s))
}

fn add_query_arg_str<C: HookContext>(ctx: &mut C, args: &[(&str, &str)], url: &str) -> String {
    let pairs: Vec<(Vec<u8>, Value)> = args
        .iter()
        .map(|(k, v)| (k.as_bytes().to_vec(), Value::String(v.as_bytes().to_vec())))
        .collect();
    add_query_arg(ctx, &pairs, url.as_bytes())
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_else(|_| url.to_owned())
}

fn wp_nonce_url_str<C: EscapeContext>(ctx: &mut C, actionurl: &str, nonce_token: &str) -> String {
    let unescaped = actionurl.replace("&amp;", "&");
    let with_nonce = add_query_arg_str(ctx, &[("_wpnonce", nonce_token)], &unescaped);
    esc_html_str(ctx, &with_nonce)
}

fn php_array_values_strings(val: &Value) -> Vec<String> {
    match val {
        Value::Array(arr) => arr.iter().map(|(_, v)| php_string(v)).collect(),
        Value::Null => Vec::new(),
        other => vec![php_string(other)],
    }
}

fn string_map_to_php_array(map: &BTreeMap<String, String>) -> PhpArray {
    let mut arr = PhpArray::new();
    for (k, v) in map {
        arr.insert(
            Key::String(k.as_bytes().to_vec()),
            Value::String(v.as_bytes().to_vec()),
        );
    }
    arr
}

fn insert_str_action(arr: &mut PhpArray, key: &str, html: String) {
    arr.insert(
        Key::String(key.as_bytes().to_vec()),
        Value::String(html.into_bytes()),
    );
}

fn remove_str_action(arr: &mut PhpArray, key: &str) {
    arr.remove(&Key::String(key.as_bytes().to_vec()));
}

fn php_is_truthy_str(s: &Option<String>) -> bool {
    matches!(s, Some(v) if !v.is_empty() && v != "0")
}

// ---------------------------------------------------------------------------
// 1. Bulk_Upgrader_Skin (12 methods)
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
pub(crate) struct BulkUpgraderSkin {
    pub base: WpUpgraderSkin,
    pub in_loop: bool,
    pub error: Option<String>,
    pub update_current: i64,
    pub update_count: i64,
}

impl BulkUpgraderSkin {
    /// Port of `Bulk_Upgrader_Skin::__construct`.
    pub(crate) fn construct(args: &PhpArray) -> Self {
        let mut merged = PhpArray::new();
        for (k, v) in [("url", ""), ("nonce", "")] {
            merged.insert(
                Key::String(k.as_bytes().to_vec()),
                Value::String(v.as_bytes().to_vec()),
            );
        }
        for (k, v) in args.iter() {
            merged.insert(k.clone(), v.clone());
        }
        Self {
            base: WpUpgraderSkin::construct(&merged),
            in_loop: false,
            error: None,
            update_current: 0,
            update_count: 0,
        }
    }

    /// Port of `Bulk_Upgrader_Skin::add_strings`.
    pub(crate) fn add_strings(&mut self) {
        self.base.upgrader_strings.insert(
            "skin_upgrade_start".to_owned(),
            "The update process is starting. This process may take a while on some hosts, so please be patient.".to_owned(),
        );
        self.base.upgrader_strings.insert(
            "skin_update_failed_error".to_owned(),
            "An error occurred while updating %1$s: %2$s".to_owned(),
        );
        self.base.upgrader_strings.insert(
            "skin_update_failed".to_owned(),
            "The update of %s failed.".to_owned(),
        );
        self.base.upgrader_strings.insert(
            "skin_update_successful".to_owned(),
            "%s updated successfully.".to_owned(),
        );
        self.base.upgrader_strings.insert(
            "skin_upgrade_end".to_owned(),
            "All updates have been completed.".to_owned(),
        );
    }

    /// Port of `Bulk_Upgrader_Skin::feedback`.
    pub(crate) fn feedback<C: EscapeContext>(
        &self,
        ctx: &mut C,
        feedback: &str,
        args: &[String],
    ) -> String {
        let mut msg = self
            .base
            .upgrader_strings
            .get(feedback)
            .cloned()
            .unwrap_or_else(|| feedback.to_owned());

        if msg.contains('%') && !args.is_empty() {
            let clean_args: Vec<String> = args
                .iter()
                .map(|a| esc_html_str(ctx, &strip_tags(a)))
                .collect();
            msg = wp_vsprintf(&msg, &clean_args);
        }
        if msg.is_empty() {
            return String::new();
        }
        if self.in_loop {
            format!("{msg}<br />\n")
        } else {
            format!("<p>{msg}</p>\n")
        }
    }

    /// Port of `Bulk_Upgrader_Skin::header`.
    pub(crate) fn header(&self) -> String {
        String::new()
    }

    /// Port of `Bulk_Upgrader_Skin::footer`.
    pub(crate) fn footer(&self) -> String {
        String::new()
    }

    /// Port of `Bulk_Upgrader_Skin::error`.
    pub(crate) fn error<C: EscapeContext>(&mut self, ctx: &mut C, errors: &SkinMessage) -> String {
        match errors {
            SkinMessage::Text(s) => {
                if let Some(mapped) = self.base.upgrader_strings.get(s) {
                    self.error = Some(mapped.clone());
                }
            }
            SkinMessage::Error(err) => {
                let first_data = err.first_error_data().map(str::to_owned);
                let mut messages = Vec::new();
                for (_, emessage, _) in &err.errors {
                    if let Some(d) = &first_data
                        && !d.is_empty()
                    {
                        let escaped = esc_html_str(ctx, &strip_tags(d));
                        messages.push(format!("{emessage} {escaped}"));
                    } else {
                        messages.push(emessage.clone());
                    }
                }
                self.error = Some(messages.join(", "));
            }
            SkinMessage::Array => {}
        }
        let cur = self.update_current.to_string();
        format!(
            "<script>jQuery('.waiting-{}').hide();</script>",
            esc_js_str(ctx, &cur)
        )
    }

    /// Port of `Bulk_Upgrader_Skin::bulk_header`.
    pub(crate) fn bulk_header<C: EscapeContext>(&self, ctx: &mut C) -> String {
        self.feedback(ctx, "skin_upgrade_start", &[])
    }

    /// Port of `Bulk_Upgrader_Skin::bulk_footer`.
    pub(crate) fn bulk_footer<C: EscapeContext>(&self, ctx: &mut C) -> String {
        self.feedback(ctx, "skin_upgrade_end", &[])
    }

    /// Port of `Bulk_Upgrader_Skin::before`.
    pub(crate) fn before<C: EscapeContext>(&mut self, ctx: &mut C, title: &str) -> String {
        self.in_loop = true;
        let cur = self.update_current.to_string();
        let cnt = self.update_count.to_string();
        let header_fmt = self
            .base
            .upgrader_strings
            .get("skin_before_update_header")
            .cloned()
            .unwrap_or_default();
        let fmt = format!("<h2>{header_fmt} <span class=\"spinner waiting-{cur}\"></span></h2>");
        let h2 = wp_vsprintf(&fmt, &[title.to_owned(), cur.clone(), cnt]);
        let js_cur = esc_js_str(ctx, &cur);
        let attr_cur = esc_attr_str(ctx, &cur);
        let out = format!(
            "{h2}<script>jQuery('.waiting-{js_cur}').css(\"display\", \"inline-block\");</script><div class=\"update-messages hide-if-js\" id=\"progress-{attr_cur}\"><p>"
        );
        self.flush_output();
        out
    }

    /// Port of `Bulk_Upgrader_Skin::after`.
    pub(crate) fn after<C: KsesContext>(&mut self, ctx: &mut C, title: &str) -> String {
        let mut out = String::from("</p></div>");
        let cur = self.update_current.to_string();
        let js_cur = esc_js_str(ctx, &cur);
        let attr_cur = esc_attr_str(ctx, &cur);

        let has_err = php_is_truthy_str(&self.error);
        if has_err || !self.base.result.is_truthy() {
            let after_error_message = if has_err {
                let err_text = self.error.as_deref().unwrap_or("");
                let fmt = self
                    .base
                    .upgrader_strings
                    .get("skin_update_failed_error")
                    .map(String::as_str)
                    .unwrap_or("");
                wp_vsprintf(
                    fmt,
                    &[title.to_owned(), format!("<strong>{err_text}</strong>")],
                )
            } else {
                let fmt = self
                    .base
                    .upgrader_strings
                    .get("skin_update_failed")
                    .map(String::as_str)
                    .unwrap_or("");
                wp_vsprintf(fmt, &[title.to_owned()])
            };

            let mut classes = PhpArray::new();
            php_push(&mut classes, Value::String(b"error".to_vec()));
            let mut notice_args = PhpArray::new();
            notice_args.insert(
                Key::String(b"additional_classes".to_vec()),
                Value::Array(classes),
            );
            if let Ok(notice) = wp_admin_notice(
                ctx,
                after_error_message.as_bytes(),
                &Value::Array(notice_args),
                false,
            ) {
                out.push_str(&String::from_utf8_lossy(&notice));
            }
            out.push_str(&format!(
                "<script>jQuery('#progress-{js_cur}').show();</script>"
            ));
        }

        if self.base.result.is_truthy() && !self.base.result.is_error() {
            if !has_err {
                let fmt = self
                    .base
                    .upgrader_strings
                    .get("skin_update_successful")
                    .map(String::as_str)
                    .unwrap_or("");
                let ok_msg = wp_vsprintf(fmt, &[title.to_owned()]);
                out.push_str(&format!(
                    "<div class=\"updated js-update-details\" data-update-details=\"progress-{attr_cur}\"><p>{ok_msg} <button type=\"button\" class=\"hide-if-no-js button-link js-update-details-toggle\" aria-expanded=\"false\">More details.<span class=\"dashicons dashicons-arrow-down\" aria-hidden=\"true\"></span></button></p></div>"
                ));
            }
            out.push_str(&format!(
                "<script>jQuery('.waiting-{js_cur}').hide();</script>"
            ));
        }

        self.reset();
        self.flush_output();
        out
    }

    /// Port of `Bulk_Upgrader_Skin::reset`.
    pub(crate) fn reset(&mut self) {
        self.in_loop = false;
        self.error = None;
    }

    /// Port of `Bulk_Upgrader_Skin::flush_output`.
    pub(crate) fn flush_output(&self) {}
}

// ---------------------------------------------------------------------------
// 2. Bulk_Plugin_Upgrader_Skin (4 methods + 1 hook)
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
pub(crate) struct BulkPluginUpgraderSkin {
    pub bulk: BulkUpgraderSkin,
    pub plugin_info: BTreeMap<String, String>,
}

impl BulkPluginUpgraderSkin {
    pub(crate) fn construct(args: &PhpArray) -> Self {
        Self {
            bulk: BulkUpgraderSkin::construct(args),
            plugin_info: BTreeMap::new(),
        }
    }

    /// Port of `Bulk_Plugin_Upgrader_Skin::add_strings`.
    pub(crate) fn add_strings(&mut self) {
        self.bulk.add_strings();
        self.bulk.base.upgrader_strings.insert(
            "skin_before_update_header".to_owned(),
            "Updating Plugin %1$s (%2$d/%3$d)".to_owned(),
        );
    }

    /// Port of `Bulk_Plugin_Upgrader_Skin::before`.
    pub(crate) fn before<C: EscapeContext>(&mut self, ctx: &mut C, _title: &str) -> String {
        let title = self.plugin_info.get("Title").cloned().unwrap_or_default();
        self.bulk.before(ctx, &title)
    }

    /// Port of `Bulk_Plugin_Upgrader_Skin::after`.
    pub(crate) fn after<C: KsesContext>(&mut self, ctx: &mut C, _title: &str) -> String {
        let title = self.plugin_info.get("Title").cloned().unwrap_or_default();
        let mut out = self.bulk.after(ctx, &title);
        out.push_str(&self.bulk.base.decrement_update_count("plugin", false));
        out
    }

    /// Port of `Bulk_Plugin_Upgrader_Skin::bulk_footer`.
    pub(crate) fn bulk_footer<C: EscapeContext>(
        &self,
        ctx: &mut C,
        self_admin_url_base: &str,
        can_activate_plugins: bool,
    ) -> String {
        let mut out = self.bulk.bulk_footer(ctx);

        let mut update_actions = PhpArray::new();
        insert_str_action(
            &mut update_actions,
            "plugins_page",
            format!(
                "<a href=\"{self_admin_url_base}plugins.php\" target=\"_parent\">Go to Plugins page</a>"
            ),
        );
        insert_str_action(
            &mut update_actions,
            "updates_page",
            format!(
                "<a href=\"{self_admin_url_base}update-core.php\" target=\"_parent\">Go to WordPress Updates page</a>"
            ),
        );

        if !can_activate_plugins {
            remove_str_action(&mut update_actions, "plugins_page");
        }

        let pinfo_arr = Value::Array(string_map_to_php_array(&self.plugin_info));
        let filtered = apply_filters(
            ctx,
            "update_bulk_plugins_complete_actions",
            Value::Array(update_actions),
            &[pinfo_arr],
        );
        let actions = php_array_values_strings(&filtered);
        if !actions.is_empty() {
            out.push_str(&self.bulk.feedback(ctx, &actions.join(" | "), &[]));
        }
        out
    }
}

// ---------------------------------------------------------------------------
// 3. Bulk_Theme_Upgrader_Skin (4 methods + 1 hook)
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
pub(crate) struct BulkThemeUpgraderSkin {
    pub bulk: BulkUpgraderSkin,
    pub theme_name: String,
}

impl BulkThemeUpgraderSkin {
    pub(crate) fn construct(args: &PhpArray) -> Self {
        Self {
            bulk: BulkUpgraderSkin::construct(args),
            theme_name: String::new(),
        }
    }

    /// Port of `Bulk_Theme_Upgrader_Skin::add_strings`.
    pub(crate) fn add_strings(&mut self) {
        self.bulk.add_strings();
        self.bulk.base.upgrader_strings.insert(
            "skin_before_update_header".to_owned(),
            "Updating Theme %1$s (%2$d/%3$d)".to_owned(),
        );
    }

    /// Port of `Bulk_Theme_Upgrader_Skin::before`.
    pub(crate) fn before<C: EscapeContext>(&mut self, ctx: &mut C, _title: &str) -> String {
        let title = self.theme_name.clone();
        self.bulk.before(ctx, &title)
    }

    /// Port of `Bulk_Theme_Upgrader_Skin::after`.
    pub(crate) fn after<C: KsesContext>(&mut self, ctx: &mut C, _title: &str) -> String {
        let title = self.theme_name.clone();
        let mut out = self.bulk.after(ctx, &title);
        out.push_str(&self.bulk.base.decrement_update_count("theme", false));
        out
    }

    /// Port of `Bulk_Theme_Upgrader_Skin::bulk_footer`.
    pub(crate) fn bulk_footer<C: EscapeContext>(
        &self,
        ctx: &mut C,
        self_admin_url_base: &str,
        can_switch_themes: bool,
        can_edit_theme_options: bool,
    ) -> String {
        let mut out = self.bulk.bulk_footer(ctx);

        let mut update_actions = PhpArray::new();
        insert_str_action(
            &mut update_actions,
            "themes_page",
            format!(
                "<a href=\"{self_admin_url_base}themes.php\" target=\"_parent\">Go to Themes page</a>"
            ),
        );
        insert_str_action(
            &mut update_actions,
            "updates_page",
            format!(
                "<a href=\"{self_admin_url_base}update-core.php\" target=\"_parent\">Go to WordPress Updates page</a>"
            ),
        );

        if !can_switch_themes && !can_edit_theme_options {
            remove_str_action(&mut update_actions, "themes_page");
        }

        let theme_val = Value::String(self.theme_name.as_bytes().to_vec());
        let filtered = apply_filters(
            ctx,
            "update_bulk_theme_complete_actions",
            Value::Array(update_actions),
            &[theme_val],
        );
        let actions = php_array_values_strings(&filtered);
        if !actions.is_empty() {
            out.push_str(&self.bulk.feedback(ctx, &actions.join(" | "), &[]));
        }
        out
    }
}

// ---------------------------------------------------------------------------
// 4. File_Upload_Upgrader (2 methods)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub(crate) struct FileUploadInput {
    pub form: String,
    pub has_files: bool,
    pub files_name: Option<String>,
    pub get_value: Option<String>,
    pub upload_file: Option<String>,
    pub upload_error: Option<String>,
    pub zip_valid: bool,
    pub created_attachment_id: i64,
    pub attachment_lookup: Option<(String, String)>,
    pub uploads_basedir: Result<String, String>,
    pub self_admin_url_base: String,
}

impl Default for FileUploadInput {
    fn default() -> Self {
        Self {
            form: String::new(),
            has_files: false,
            files_name: None,
            get_value: None,
            upload_file: None,
            upload_error: None,
            zip_valid: false,
            created_attachment_id: 0,
            attachment_lookup: None,
            uploads_basedir: Ok(String::new()),
            self_admin_url_base: String::new(),
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct FileUploadUpgrader {
    pub package: String,
    pub filename: String,
    pub id: i64,
}

fn php_is_numeric(s: &str) -> bool {
    let t = s.trim();
    if t.is_empty() {
        return false;
    }
    t.parse::<f64>().is_ok() && !t.eq_ignore_ascii_case("nan") && !t.eq_ignore_ascii_case("inf")
}

impl FileUploadUpgrader {
    /// Port of `File_Upload_Upgrader::__construct`.
    pub(crate) fn construct<C: HookContext>(
        ctx: &mut C,
        input: &FileUploadInput,
    ) -> Result<Self, String> {
        let files_name_empty = input
            .files_name
            .as_deref()
            .is_none_or(|s| s.is_empty() || s == "0");
        let get_val_empty = input
            .get_value
            .as_deref()
            .is_none_or(|s| s.is_empty() || s == "0");

        if files_name_empty && get_val_empty {
            return Err("Please select a file".to_owned());
        }

        if input.has_files {
            if let Some(err) = &input.upload_error {
                return Err(err.clone());
            }
            let file_path = input.upload_file.clone().unwrap_or_default();
            if (input.form == "pluginzip" || input.form == "themezip") && !input.zip_valid {
                let _ = fs::remove_file(&file_path);
                if input.form == "pluginzip" {
                    let plugins_page = format!(
                        "<a href=\"{}plugin-install.php\">Return to the Plugin Installer</a>",
                        input.self_admin_url_base
                    );
                    return Err(format!("Incompatible Archive.<br />{plugins_page}"));
                }
                if input.form == "themezip" {
                    let themes_page = format!(
                        "<a href=\"{}theme-install.php\" target=\"_parent\">Return to the Theme Installer</a>",
                        input.self_admin_url_base
                    );
                    return Err(format!("Incompatible Archive.<br />{themes_page}"));
                }
            }
            return Ok(Self {
                filename: input.files_name.clone().unwrap_or_default(),
                package: file_path,
                id: input.created_attachment_id,
            });
        }

        let get_val = input.get_value.as_deref().unwrap_or("");
        if php_is_numeric(get_val) {
            let id = get_val.trim().parse::<f64>().unwrap_or(0.0) as i64;
            let Some((post_title, attached_file)) = &input.attachment_lookup else {
                return Err("Please select a file".to_owned());
            };
            return Ok(Self {
                id,
                filename: post_title.clone(),
                package: attached_file.clone(),
            });
        }

        let basedir = match &input.uploads_basedir {
            Ok(d) => d.clone(),
            Err(e) => return Err(e.clone()),
        };

        let sanitized = sanitize_file_name(ctx, get_val.as_bytes(), "en_US", &[], &[])
            .map(|v| php_string(&v))
            .unwrap_or_else(|_| get_val.to_owned());
        let package = format!("{basedir}/{sanitized}");

        let real_pkg = fs::canonicalize(&package)
            .ok()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let real_base = fs::canonicalize(&basedir)
            .ok()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();

        if real_pkg.is_empty() || real_base.is_empty() || !real_pkg.starts_with(&real_base) {
            return Err("Please select a file".to_owned());
        }

        Ok(Self {
            id: 0,
            filename: sanitized,
            package,
        })
    }

    /// Port of `File_Upload_Upgrader::cleanup`.
    pub(crate) fn cleanup(&self, delete_attachment: impl FnOnce(i64)) -> bool {
        if self.id != 0 {
            delete_attachment(self.id);
        } else if !self.package.is_empty() && Path::new(&self.package).exists() {
            return fs::remove_file(&self.package).is_ok();
        }
        true
    }
}

// ---------------------------------------------------------------------------
// 5. Plugin_Installer_Skin (5 methods + 3 hooks)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub(crate) struct InstallerApiInfo {
    pub name: String,
    pub version: String,
}

#[derive(Debug, Default)]
pub(crate) struct PluginInstallerSkin {
    pub base: WpUpgraderSkin,
    pub api: Option<InstallerApiInfo>,
    pub install_type: String,
    pub url: String,
    pub overwrite: String,
    is_downgrading: bool,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct PluginAfterEnv {
    pub plugin_file: String,
    pub from: String,
    pub is_multisite: bool,
    pub can_manage_network_plugins: bool,
    pub can_activate_plugin: bool,
    pub is_plugin_active: bool,
    pub admin_url_base: String,
    pub self_admin_url_base: String,
    pub nonce_token: String,
    pub wp_plugin_dir: String,
    pub all_plugins: Vec<(String, BTreeMap<String, String>)>,
    pub new_plugin_data: BTreeMap<String, String>,
    pub php_version: String,
    pub wp_version: String,
}

impl PluginInstallerSkin {
    /// Port of `Plugin_Installer_Skin::__construct`.
    pub(crate) fn construct(args: &PhpArray, api: Option<InstallerApiInfo>) -> Self {
        let mut merged = PhpArray::new();
        for (k, v) in [
            ("type", "web"),
            ("url", ""),
            ("plugin", ""),
            ("nonce", ""),
            ("title", ""),
            ("overwrite", ""),
        ] {
            merged.insert(
                Key::String(k.as_bytes().to_vec()),
                Value::String(v.as_bytes().to_vec()),
            );
        }
        for (k, v) in args.iter() {
            merged.insert(k.clone(), v.clone());
        }
        let get = |k: &[u8]| {
            merged
                .get(&Key::String(k.to_vec()))
                .map(php_string)
                .unwrap_or_default()
        };
        let install_type = get(b"type");
        let url = get(b"url");
        let overwrite = get(b"overwrite");
        Self {
            base: WpUpgraderSkin::construct(&merged),
            api,
            install_type,
            url,
            overwrite,
            is_downgrading: false,
        }
    }

    /// Port of `Plugin_Installer_Skin::before`.
    pub(crate) fn before(&mut self) {
        if let Some(api) = &self.api {
            let fmt = self
                .base
                .upgrader_strings
                .get("process_success_specific")
                .cloned()
                .unwrap_or_default();
            let formatted = wp_vsprintf(&fmt, &[api.name.clone(), api.version.clone()]);
            self.base
                .upgrader_strings
                .insert("process_success".to_owned(), formatted);
        }
    }

    /// Port of `Plugin_Installer_Skin::hide_process_failed`.
    pub(crate) fn hide_process_failed(&self, wp_error: &SkinWpError) -> bool {
        self.install_type == "upload"
            && self.overwrite.is_empty()
            && wp_error.first_error_code() == "folder_exists"
    }

    /// Port of `Plugin_Installer_Skin::after`.
    pub(crate) fn after<C: EscapeContext>(&mut self, ctx: &mut C, env: &PluginAfterEnv) -> String {
        if let Some(overwrite_html) = self.do_overwrite(ctx, env) {
            return overwrite_html;
        }

        let plugin_file = &env.plugin_file;
        let from = if env.from.is_empty() {
            "plugins"
        } else {
            env.from.as_str()
        };

        let mut install_actions = PhpArray::new();

        if from == "import" {
            let href = wp_nonce_url_str(
                ctx,
                &format!(
                    "plugins.php?action=activate&amp;from=import&amp;plugin={}",
                    urlencode(plugin_file)
                ),
                &env.nonce_token,
            );
            insert_str_action(
                &mut install_actions,
                "activate_plugin",
                format!(
                    "<a class=\"button button-primary\" href=\"{href}\" target=\"_parent\">Activate Plugin &amp; Run Importer</a>"
                ),
            );
        } else if from == "press-this" {
            let href = wp_nonce_url_str(
                ctx,
                &format!(
                    "plugins.php?action=activate&amp;from=press-this&amp;plugin={}",
                    urlencode(plugin_file)
                ),
                &env.nonce_token,
            );
            insert_str_action(
                &mut install_actions,
                "activate_plugin",
                format!(
                    "<a class=\"button button-primary\" href=\"{href}\" target=\"_parent\">Activate Plugin &amp; Go to Press This</a>"
                ),
            );
        } else {
            let href = wp_nonce_url_str(
                ctx,
                &format!(
                    "plugins.php?action=activate&amp;plugin={}",
                    urlencode(plugin_file)
                ),
                &env.nonce_token,
            );
            insert_str_action(
                &mut install_actions,
                "activate_plugin",
                format!(
                    "<a class=\"button button-primary\" href=\"{href}\" target=\"_parent\">Activate Plugin</a>"
                ),
            );
        }

        if env.is_multisite && env.can_manage_network_plugins {
            let href = wp_nonce_url_str(
                ctx,
                &format!(
                    "plugins.php?action=activate&amp;networkwide=1&amp;plugin={}",
                    urlencode(plugin_file)
                ),
                &env.nonce_token,
            );
            insert_str_action(
                &mut install_actions,
                "network_activate",
                format!(
                    "<a class=\"button button-primary\" href=\"{href}\" target=\"_parent\">Network Activate</a>"
                ),
            );
            remove_str_action(&mut install_actions, "activate_plugin");
        }

        if from == "import" {
            insert_str_action(
                &mut install_actions,
                "importers_page",
                format!(
                    "<a href=\"{}import.php\" target=\"_parent\">Go to Importers</a>",
                    env.admin_url_base
                ),
            );
        } else if self.install_type == "web" {
            insert_str_action(
                &mut install_actions,
                "plugins_page",
                format!(
                    "<a href=\"{}plugin-install.php\" target=\"_parent\">Go to Plugin Installer</a>",
                    env.self_admin_url_base
                ),
            );
        } else if self.install_type == "upload" && from == "plugins" {
            insert_str_action(
                &mut install_actions,
                "plugins_page",
                format!(
                    "<a href=\"{}plugin-install.php\">Go to Plugin Installer</a>",
                    env.self_admin_url_base
                ),
            );
        } else {
            insert_str_action(
                &mut install_actions,
                "plugins_page",
                format!(
                    "<a href=\"{}plugins.php\" target=\"_parent\">Go to Plugins page</a>",
                    env.self_admin_url_base
                ),
            );
        }

        if !self.base.result.is_truthy() || self.base.result.is_error() {
            remove_str_action(&mut install_actions, "activate_plugin");
            remove_str_action(&mut install_actions, "network_activate");
        } else if !env.can_activate_plugin || env.is_plugin_active {
            remove_str_action(&mut install_actions, "activate_plugin");
        }

        let filtered = apply_filters(
            ctx,
            "install_plugin_complete_actions",
            Value::Array(install_actions),
            &[
                Value::Array(PhpArray::new()),
                Value::String(plugin_file.as_bytes().to_vec()),
            ],
        );
        let actions = php_array_values_strings(&filtered);
        if !actions.is_empty() {
            self.base.feedback(ctx, &actions.join(" "), &[])
        } else {
            String::new()
        }
    }

    /// Port of `Plugin_Installer_Skin::do_overwrite`.
    pub(crate) fn do_overwrite<C: EscapeContext>(
        &mut self,
        ctx: &mut C,
        env: &PluginAfterEnv,
    ) -> Option<String> {
        if self.install_type != "upload" {
            return None;
        }
        let err = self.base.result.as_error()?;
        if err.first_error_code() != "folder_exists" {
            return None;
        }

        let folder_raw = err.get_error_data("folder_exists").unwrap_or("");
        let stripped = folder_raw.get(env.wp_plugin_dir.len()..).unwrap_or("");
        let folder = stripped.trim_start_matches('/');

        let mut current_plugin_data: Option<&BTreeMap<String, String>> = None;
        for (plugin, plugin_data) in &env.all_plugins {
            if !folder.is_empty() && plugin.rfind(folder) == Some(0) {
                current_plugin_data = Some(plugin_data);
            }
        }

        let current_plugin_data = current_plugin_data?;
        if env.new_plugin_data.is_empty() {
            return None;
        }

        let mut out = format!(
            "<h2 class=\"update-from-upload-heading\">{}</h2>",
            esc_html_str(ctx, "This plugin is already installed.")
        );

        let cur_ver = current_plugin_data
            .get("Version")
            .map(String::as_str)
            .unwrap_or("");
        let new_ver = env
            .new_plugin_data
            .get("Version")
            .map(String::as_str)
            .unwrap_or("");
        self.is_downgrading =
            php_version_compare(cur_ver.as_bytes(), new_ver.as_bytes()) == Ordering::Greater;

        let rows = [
            ("Name", "Plugin name"),
            ("Version", "Version"),
            ("Author", "Author"),
            ("RequiresWP", "Required WordPress version"),
            ("RequiresPHP", "Required PHP version"),
        ];

        let mut table = String::from("<table class=\"update-from-upload-comparison\"><tbody>");
        table.push_str(&format!(
            "<tr><th></th><th>{}</th><th>{}</th></tr>",
            esc_html_str(ctx, "Current"),
            esc_html_str(ctx, "Uploaded")
        ));

        for (field, label) in rows {
            let old_value = current_plugin_data
                .get(field)
                .filter(|s| !s.is_empty() && s.as_str() != "0")
                .map(String::as_str)
                .unwrap_or("-");
            let new_value = env
                .new_plugin_data
                .get(field)
                .filter(|s| !s.is_empty() && s.as_str() != "0")
                .map(String::as_str)
                .unwrap_or("-");

            let diff_field = field != "Version" && new_value != old_value;
            let diff_version = field == "Version" && self.is_downgrading;

            table.push_str(&format!(
                "<tr><td class=\"name-label\">{label}</td><td>{}</td>",
                wp_strip_all_tags_str(old_value)
            ));
            table.push_str(if diff_field || diff_version {
                "<td class=\"warning\">"
            } else {
                "<td>"
            });
            table.push_str(&format!("{}</td></tr>", wp_strip_all_tags_str(new_value)));
        }
        table.push_str("</tbody></table>");

        let filtered_table = apply_filters(
            ctx,
            "install_plugin_overwrite_comparison",
            Value::String(table.into_bytes()),
            &[
                Value::Array(string_map_to_php_array(current_plugin_data)),
                Value::Array(string_map_to_php_array(&env.new_plugin_data)),
            ],
        );
        out.push_str(&php_string(&filtered_table));

        let mut install_actions = PhpArray::new();
        let mut can_update = true;
        let mut blocked_message = format!(
            "<p>{}</p><ul class=\"ul-disc\">",
            esc_html_str(ctx, "The plugin cannot be updated due to the following:")
        );

        let req_php_val = env
            .new_plugin_data
            .get("RequiresPHP")
            .map(|s| Value::String(s.as_bytes().to_vec()))
            .unwrap_or(Value::Null);
        let req_wp_val = env
            .new_plugin_data
            .get("RequiresWP")
            .map(|s| Value::String(s.as_bytes().to_vec()))
            .unwrap_or(Value::Null);

        if !is_php_version_compatible(&req_php_val, &env.php_version) {
            let req_php = env
                .new_plugin_data
                .get("RequiresPHP")
                .map(String::as_str)
                .unwrap_or("");
            let error = format!(
                "The PHP version on your server is {}, however the uploaded plugin requires {req_php}.",
                env.php_version
            );
            blocked_message.push_str(&format!("<li>{}</li>", esc_html_str(ctx, &error)));
            can_update = false;
        }

        if !is_wp_version_compatible(&req_wp_val, &env.wp_version) {
            let req_wp = env
                .new_plugin_data
                .get("RequiresWP")
                .map(String::as_str)
                .unwrap_or("");
            let wp_ver_esc = esc_html_str(ctx, &env.wp_version);
            let error = format!(
                "Your WordPress version is {wp_ver_esc}, however the uploaded plugin requires {req_wp}."
            );
            blocked_message.push_str(&format!("<li>{}</li>", esc_html_str(ctx, &error)));
            can_update = false;
        }
        blocked_message.push_str("</ul>");

        if can_update {
            let backup_url =
                "https://developer.wordpress.org/advanced-administration/security/backup/";
            let warning = if self.is_downgrading {
                format!(
                    "You are uploading an older version of a current plugin. You can continue to install the older version, but be sure to <a href=\"{backup_url}\">back up your database and files</a> first."
                )
            } else {
                format!(
                    "You are updating a plugin. Be sure to <a href=\"{backup_url}\">back up your database and files</a> first."
                )
            };
            out.push_str(&format!(
                "<p class=\"update-from-upload-notice\">{warning}</p>"
            ));

            let overwrite = if self.is_downgrading {
                "downgrade-plugin"
            } else {
                "update-plugin"
            };
            let overwrite_url = add_query_arg_str(ctx, &[("overwrite", overwrite)], &self.url);
            let href = wp_nonce_url_str(ctx, &overwrite_url, &env.nonce_token);
            insert_str_action(
                &mut install_actions,
                "overwrite_plugin",
                format!(
                    "<a class=\"button button-primary update-from-upload-overwrite\" href=\"{href}\" target=\"_parent\">Replace current with uploaded</a>"
                ),
            );
        } else {
            out.push_str(&blocked_message);
        }

        let cancel_url = add_query_arg_str(
            ctx,
            &[("action", "upload-plugin-cancel-overwrite")],
            &self.url,
        );
        let cancel_href = wp_nonce_url_str(ctx, &cancel_url, &env.nonce_token);
        insert_str_action(
            &mut install_actions,
            "plugins_page",
            format!("<a class=\"button\" href=\"{cancel_href}\">Cancel and go back</a>"),
        );

        let filtered_actions = apply_filters(
            ctx,
            "install_plugin_overwrite_actions",
            Value::Array(install_actions),
            &[
                Value::Array(PhpArray::new()),
                Value::Array(string_map_to_php_array(&env.new_plugin_data)),
            ],
        );
        let actions = php_array_values_strings(&filtered_actions);
        if !actions.is_empty() {
            out.push_str(
                "<p class=\"update-from-upload-expired hidden\">The uploaded file has expired. Please go back and upload it again.</p>",
            );
            out.push_str(&format!(
                "<p class=\"update-from-upload-actions\">{}</p>",
                actions.join(" ")
            ));
        }

        Some(out)
    }
}

// ---------------------------------------------------------------------------
// 6. Theme_Installer_Skin (5 methods + 3 hooks)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub(crate) struct ThemeInfoInput {
    pub stylesheet_dir: String,
    pub template: String,
    pub is_block_theme: bool,
    pub headers: BTreeMap<String, String>,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ThemeAfterEnv {
    pub destination_name: String,
    pub theme_info: Option<ThemeInfoInput>,
    pub active_template: String,
    pub is_network_admin: bool,
    pub can_edit_theme_options: bool,
    pub can_customize: bool,
    pub can_switch_themes: bool,
    pub can_manage_network_themes: bool,
    pub admin_url_base: String,
    pub self_admin_url_base: String,
    pub nonce_token: String,
    pub all_themes: Vec<(String, ThemeInfoInput)>,
    pub new_theme_data: BTreeMap<String, String>,
    pub php_version: String,
    pub wp_version: String,
}

#[derive(Debug, Default)]
pub(crate) struct ThemeInstallerSkin {
    pub base: WpUpgraderSkin,
    pub api: Option<InstallerApiInfo>,
    pub install_type: String,
    pub url: String,
    pub overwrite: String,
    is_downgrading: bool,
}

impl ThemeInstallerSkin {
    /// Port of `Theme_Installer_Skin::__construct`.
    pub(crate) fn construct(args: &PhpArray, api: Option<InstallerApiInfo>) -> Self {
        let mut merged = PhpArray::new();
        for (k, v) in [
            ("type", "web"),
            ("url", ""),
            ("theme", ""),
            ("nonce", ""),
            ("title", ""),
            ("overwrite", ""),
        ] {
            merged.insert(
                Key::String(k.as_bytes().to_vec()),
                Value::String(v.as_bytes().to_vec()),
            );
        }
        for (k, v) in args.iter() {
            merged.insert(k.clone(), v.clone());
        }
        let get = |k: &[u8]| {
            merged
                .get(&Key::String(k.to_vec()))
                .map(php_string)
                .unwrap_or_default()
        };
        let install_type = get(b"type");
        let url = get(b"url");
        let overwrite = get(b"overwrite");
        Self {
            base: WpUpgraderSkin::construct(&merged),
            api,
            install_type,
            url,
            overwrite,
            is_downgrading: false,
        }
    }

    /// Port of `Theme_Installer_Skin::before`.
    pub(crate) fn before(&mut self) {
        if let Some(api) = &self.api {
            let fmt = self
                .base
                .upgrader_strings
                .get("process_success_specific")
                .cloned()
                .unwrap_or_default();
            let formatted = wp_vsprintf(&fmt, &[api.name.clone(), api.version.clone()]);
            self.base
                .upgrader_strings
                .insert("process_success".to_owned(), formatted);
        }
    }

    /// Port of `Theme_Installer_Skin::hide_process_failed`.
    pub(crate) fn hide_process_failed(&self, wp_error: &SkinWpError) -> bool {
        self.install_type == "upload"
            && self.overwrite.is_empty()
            && wp_error.first_error_code() == "folder_exists"
    }

    /// Port of `Theme_Installer_Skin::after`.
    pub(crate) fn after<C: EscapeContext + UrlContext>(
        &mut self,
        ctx: &mut C,
        env: &ThemeAfterEnv,
    ) -> String {
        if let Some(overwrite_html) = self.do_overwrite(ctx, env) {
            return overwrite_html;
        }

        if env.destination_name.is_empty() {
            return String::new();
        }

        let Some(theme_info) = &env.theme_info else {
            return String::new();
        };

        let name = theme_info
            .headers
            .get("Name")
            .map(String::as_str)
            .unwrap_or("");
        let stylesheet = &env.destination_name;
        let template = &theme_info.template;

        let activate_base = add_query_arg_str(
            ctx,
            &[
                ("action", "activate"),
                ("template", &urlencode(template)),
                ("stylesheet", &urlencode(stylesheet)),
            ],
            &format!("{}themes.php", env.admin_url_base),
        );
        let activate_link = wp_nonce_url_str(ctx, &activate_base, &env.nonce_token);

        let mut install_actions = PhpArray::new();

        if env.can_edit_theme_options && (theme_info.is_block_theme || env.can_customize) {
            let return_page = if self.install_type == "web" {
                "theme-install.php"
            } else {
                "themes.php"
            };
            let return_url = urlencode(&format!("{}{return_page}", env.admin_url_base));
            let customize_url = if theme_info.is_block_theme {
                add_query_arg_str(
                    ctx,
                    &[
                        ("wp_theme_preview", &urlencode(stylesheet)),
                        ("return", &return_url),
                    ],
                    &format!("{}site-editor.php", env.admin_url_base),
                )
            } else {
                add_query_arg_str(
                    ctx,
                    &[("theme", &urlencode(stylesheet)), ("return", &return_url)],
                    &format!("{}customize.php", env.admin_url_base),
                )
            };
            insert_str_action(
                &mut install_actions,
                "preview",
                format!(
                    "<a href=\"{}\" class=\"hide-if-no-customize load-customize\"><span aria-hidden=\"true\">Live Preview</span><span class=\"screen-reader-text\">Live Preview &#8220;{name}&#8221;</span></a>",
                    esc_url_str(ctx, &customize_url)
                ),
            );
        }

        insert_str_action(
            &mut install_actions,
            "activate",
            format!(
                "<a href=\"{}\" class=\"activatelink\"><span aria-hidden=\"true\">Activate</span><span class=\"screen-reader-text\">Activate &#8220;{name}&#8221;</span></a>",
                esc_url_str(ctx, &activate_link)
            ),
        );

        if env.is_network_admin && env.can_manage_network_themes {
            let enable_href = wp_nonce_url_str(
                ctx,
                &format!(
                    "themes.php?action=enable&amp;theme={}",
                    urlencode(stylesheet)
                ),
                &env.nonce_token,
            );
            insert_str_action(
                &mut install_actions,
                "network_enable",
                format!(
                    "<a href=\"{}\" target=\"_parent\">Network Enable</a>",
                    esc_url_str(ctx, &enable_href)
                ),
            );
        }

        if self.install_type == "web" {
            insert_str_action(
                &mut install_actions,
                "themes_page",
                format!(
                    "<a href=\"{}theme-install.php\" target=\"_parent\">Go to Theme Installer</a>",
                    env.self_admin_url_base
                ),
            );
        } else if env.can_switch_themes || env.can_edit_theme_options {
            insert_str_action(
                &mut install_actions,
                "themes_page",
                format!(
                    "<a href=\"{}themes.php\" target=\"_parent\">Go to Themes page</a>",
                    env.self_admin_url_base
                ),
            );
        }

        if !self.base.result.is_truthy()
            || self.base.result.is_error()
            || env.is_network_admin
            || !env.can_switch_themes
        {
            remove_str_action(&mut install_actions, "activate");
            remove_str_action(&mut install_actions, "preview");
        } else if env.active_template == *stylesheet {
            remove_str_action(&mut install_actions, "activate");
        }

        let filtered = apply_filters(
            ctx,
            "install_theme_complete_actions",
            Value::Array(install_actions),
            &[
                Value::Array(PhpArray::new()),
                Value::String(stylesheet.as_bytes().to_vec()),
                Value::String(name.as_bytes().to_vec()),
            ],
        );
        let actions = php_array_values_strings(&filtered);
        if !actions.is_empty() {
            self.base.feedback(ctx, &actions.join(" | "), &[])
        } else {
            String::new()
        }
    }

    /// Port of `Theme_Installer_Skin::do_overwrite`.
    pub(crate) fn do_overwrite<C: EscapeContext>(
        &mut self,
        ctx: &mut C,
        env: &ThemeAfterEnv,
    ) -> Option<String> {
        if self.install_type != "upload" {
            return None;
        }
        let err = self.base.result.as_error()?;
        if err.first_error_code() != "folder_exists" {
            return None;
        }

        let folder_raw = err.get_error_data("folder_exists").unwrap_or("");
        let folder = folder_raw.trim_end_matches('/');

        let mut current_theme_data: Option<&ThemeInfoInput> = None;
        for (_, theme) in &env.all_themes {
            let norm = String::from_utf8_lossy(&wp_normalize_path(theme.stylesheet_dir.as_bytes()))
                .into_owned();
            if norm.trim_end_matches('/') == folder {
                current_theme_data = Some(theme);
            }
        }

        let current_theme_data = current_theme_data?;
        if env.new_theme_data.is_empty() {
            return None;
        }

        let mut out = format!(
            "<h2 class=\"update-from-upload-heading\">{}</h2>",
            esc_html_str(ctx, "This theme is already installed.")
        );

        if let Some(err_msg) = &current_theme_data.error_message {
            out.push_str(&self.base.feedback(
                ctx,
                "current_theme_has_errors",
                std::slice::from_ref(err_msg),
            ));
        }

        let cur_ver = current_theme_data
            .headers
            .get("Version")
            .map(String::as_str)
            .unwrap_or("");
        let new_ver = env
            .new_theme_data
            .get("Version")
            .map(String::as_str)
            .unwrap_or("");
        self.is_downgrading =
            php_version_compare(cur_ver.as_bytes(), new_ver.as_bytes()) == Ordering::Greater;

        let is_invalid_parent = env
            .new_theme_data
            .get("Template")
            .filter(|s| !s.is_empty() && s.as_str() != "0")
            .is_some_and(|tpl| !env.all_themes.iter().any(|(slug, _)| slug == tpl));

        let rows = [
            ("Name", "Theme name"),
            ("Version", "Version"),
            ("Author", "Author"),
            ("RequiresWP", "Required WordPress version"),
            ("RequiresPHP", "Required PHP version"),
            ("Template", "Parent theme"),
        ];

        let mut table = String::from("<table class=\"update-from-upload-comparison\"><tbody>");
        table.push_str(&format!(
            "<tr><th></th><th>{}</th><th>{}</th></tr>",
            esc_html_str(ctx, "Installed"),
            esc_html_str(ctx, "Uploaded")
        ));

        for (field, label) in rows {
            let old_value = current_theme_data
                .headers
                .get(field)
                .filter(|s| !s.is_empty() && s.as_str() != "0")
                .map(String::as_str)
                .unwrap_or("-");
            let mut new_value = env
                .new_theme_data
                .get(field)
                .filter(|s| !s.is_empty() && s.as_str() != "0")
                .cloned()
                .unwrap_or_else(|| "-".to_owned());

            if old_value == new_value && new_value == "-" && field == "Template" {
                continue;
            }

            let diff_field = field != "Version" && new_value != old_value;
            let diff_version = field == "Version" && self.is_downgrading;
            let mut invalid_parent = false;
            if field == "Template" && is_invalid_parent {
                invalid_parent = true;
                new_value.push_str(" (not found)");
            }

            table.push_str(&format!(
                "<tr><td class=\"name-label\">{label}</td><td>{}</td>",
                wp_strip_all_tags_str(old_value)
            ));
            table.push_str(if diff_field || diff_version || invalid_parent {
                "<td class=\"warning\">"
            } else {
                "<td>"
            });
            table.push_str(&format!("{}</td></tr>", wp_strip_all_tags_str(&new_value)));
        }
        table.push_str("</tbody></table>");

        let filtered_table = apply_filters(
            ctx,
            "install_theme_overwrite_comparison",
            Value::String(table.into_bytes()),
            &[
                Value::Array(string_map_to_php_array(&current_theme_data.headers)),
                Value::Array(string_map_to_php_array(&env.new_theme_data)),
            ],
        );
        out.push_str(&php_string(&filtered_table));

        let mut install_actions = PhpArray::new();
        let mut can_update = true;
        let mut blocked_message = format!(
            "<p>{}</p><ul class=\"ul-disc\">",
            esc_html_str(ctx, "The theme cannot be updated due to the following:")
        );

        let req_php_val = env
            .new_theme_data
            .get("RequiresPHP")
            .map(|s| Value::String(s.as_bytes().to_vec()))
            .unwrap_or(Value::Null);
        let req_wp_val = env
            .new_theme_data
            .get("RequiresWP")
            .map(|s| Value::String(s.as_bytes().to_vec()))
            .unwrap_or(Value::Null);

        if !is_php_version_compatible(&req_php_val, &env.php_version) {
            let req_php = env
                .new_theme_data
                .get("RequiresPHP")
                .map(String::as_str)
                .unwrap_or("");
            let error = format!(
                "The PHP version on your server is {}, however the uploaded theme requires {req_php}.",
                env.php_version
            );
            blocked_message.push_str(&format!("<li>{}</li>", esc_html_str(ctx, &error)));
            can_update = false;
        }

        if !is_wp_version_compatible(&req_wp_val, &env.wp_version) {
            let req_wp = env
                .new_theme_data
                .get("RequiresWP")
                .map(String::as_str)
                .unwrap_or("");
            let wp_ver_esc = esc_html_str(ctx, &env.wp_version);
            let error = format!(
                "Your WordPress version is {wp_ver_esc}, however the uploaded theme requires {req_wp}."
            );
            blocked_message.push_str(&format!("<li>{}</li>", esc_html_str(ctx, &error)));
            can_update = false;
        }
        blocked_message.push_str("</ul>");

        if can_update {
            let backup_url =
                "https://developer.wordpress.org/advanced-administration/security/backup/";
            let warning = if self.is_downgrading {
                format!(
                    "You are uploading an older version of the installed theme. You can continue to install the older version, but be sure to <a href=\"{backup_url}\">back up your database and files</a> first."
                )
            } else {
                format!(
                    "You are updating a theme. Be sure to <a href=\"{backup_url}\">back up your database and files</a> first."
                )
            };
            out.push_str(&format!(
                "<p class=\"update-from-upload-notice\">{warning}</p>"
            ));

            let overwrite = if self.is_downgrading {
                "downgrade-theme"
            } else {
                "update-theme"
            };
            let overwrite_url = add_query_arg_str(ctx, &[("overwrite", overwrite)], &self.url);
            let href = wp_nonce_url_str(ctx, &overwrite_url, &env.nonce_token);
            insert_str_action(
                &mut install_actions,
                "overwrite_theme",
                format!(
                    "<a class=\"button button-primary update-from-upload-overwrite\" href=\"{href}\" target=\"_parent\">Replace installed with uploaded</a>"
                ),
            );
        } else {
            out.push_str(&blocked_message);
        }

        let cancel_url = add_query_arg_str(
            ctx,
            &[("action", "upload-theme-cancel-overwrite")],
            &self.url,
        );
        let cancel_href = wp_nonce_url_str(ctx, &cancel_url, &env.nonce_token);
        insert_str_action(
            &mut install_actions,
            "themes_page",
            format!(
                "<a class=\"button\" href=\"{cancel_href}\" target=\"_parent\">Cancel and go back</a>"
            ),
        );

        let filtered_actions = apply_filters(
            ctx,
            "install_theme_overwrite_actions",
            Value::Array(install_actions),
            &[
                Value::Array(PhpArray::new()),
                Value::Array(string_map_to_php_array(&env.new_theme_data)),
            ],
        );
        let actions = php_array_values_strings(&filtered_actions);
        if !actions.is_empty() {
            out.push_str(
                "<p class=\"update-from-upload-expired hidden\">The uploaded file has expired. Please go back and upload it again.</p>",
            );
            out.push_str(&format!(
                "<p class=\"update-from-upload-actions\">{}</p>",
                actions.join(" ")
            ));
        }

        Some(out)
    }
}
