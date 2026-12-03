//! Port of `WP_Customize_Manager` registry, post-value, URL/state, and validation
//! methods (`wp-includes/class-wp-customize-manager.php`) plus
//! `WP_Customize_Filter_Setting::update()`
//! (`wp-includes/customize/class-wp-customize-filter-setting.php`).

use std::collections::BTreeMap;
use wprs_formatting::escaping::EscapeContext;
use wprs_formatting::slug::sanitize_title;
use wprs_formatting::strings::sanitize_key;
use wprs_formatting::text::sanitize_text_field;
use wprs_formatting::url::{UrlContext, sanitize_url};
use wprs_formatting::url_parse::wp_parse_url;
use wprs_hooks::{HookContext, apply_filters, deprecated_function, do_action};
use wprs_php::functions_php::{maybe_serialize, maybe_unserialize, wp_json_encode};
use wprs_php::storage::is_serialized;
use wprs_php::{Key, PhpArray, Value};

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn php_str(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

/// `WP_Customize_Filter_Setting::update( $value )`: always returns `true`.
pub fn filter_setting_update(_value: &Value) -> bool {
    true
}

/// Registered setting descriptor inside `WP_Customize_Manager::$settings`.
#[derive(Debug, Clone)]
pub struct CustomizeSettingEntry {
    pub id: String,
    pub kind: String,
    pub capability: String,
    pub default: Value,
    pub transport: String,
    pub args: PhpArray,
}

impl CustomizeSettingEntry {
    pub fn new(id: &str, args: &PhpArray) -> Self {
        let get_str = |name: &str, default: &str| {
            args.get(&key(name))
                .filter(|v| !matches!(v, Value::Null))
                .map(php_str)
                .unwrap_or_else(|| default.to_owned())
        };
        Self {
            id: id.to_owned(),
            kind: get_str("type", "theme_mod"),
            capability: get_str("capability", "edit_theme_options"),
            default: args
                .get(&key("default"))
                .cloned()
                .unwrap_or_else(|| text("")),
            transport: get_str("transport", "refresh"),
            args: args.clone(),
        }
    }
}

/// Registered panel / section / control descriptor inside `WP_Customize_Manager`.
#[derive(Debug, Clone)]
pub struct CustomizeComponentEntry {
    pub id: String,
    pub kind: String,
    pub priority: i64,
    pub title: String,
    pub section: String,
    pub panel: String,
    pub args: PhpArray,
}

impl CustomizeComponentEntry {
    pub fn new(id: &str, default_kind: &str, default_priority: i64, args: &PhpArray) -> Self {
        let get_str = |name: &str, default: &str| {
            args.get(&key(name))
                .filter(|v| !matches!(v, Value::Null))
                .map(php_str)
                .unwrap_or_else(|| default.to_owned())
        };
        let priority = args
            .get(&key("priority"))
            .map(Value::to_int)
            .unwrap_or(default_priority);
        Self {
            id: id.to_owned(),
            kind: get_str("type", default_kind),
            priority,
            title: get_str("title", ""),
            section: get_str("section", ""),
            panel: get_str("panel", ""),
            args: args.clone(),
        }
    }
}

/// `WP_Customize_Manager` state & registries (`wp-includes/class-wp-customize-manager.php`).
#[derive(Debug, Clone, Default)]
pub struct CustomizeManager {
    pub stylesheet: String,
    pub original_stylesheet: String,
    pub template: String,
    pub theme_name: String,
    pub template_root: String,
    pub stylesheet_root: String,
    pub changeset_uuid: String,
    pub messenger_channel: Option<String>,
    pub preview_url: String,
    pub return_url: String,
    pub store_changeset_revision: bool,
    pub components: Vec<String>,
    pub settings: BTreeMap<String, CustomizeSettingEntry>,
    pub setting_order: Vec<String>,
    pub panels: BTreeMap<String, CustomizeComponentEntry>,
    pub panel_order: Vec<String>,
    pub sections: BTreeMap<String, CustomizeComponentEntry>,
    pub section_order: Vec<String>,
    pub controls: BTreeMap<String, CustomizeComponentEntry>,
    pub control_order: Vec<String>,
    pub containers: BTreeMap<String, CustomizeComponentEntry>,
    pub container_order: Vec<String>,
    pub registered_panel_types: Vec<String>,
    pub registered_section_types: Vec<String>,
    pub registered_control_types: Vec<String>,
    pub post_values: Option<PhpArray>,
    pub changeset_data: PhpArray,
    pub previewing: bool,
    pub changeset_post_id: Option<i64>,
    pub branching: bool,
    pub settings_previewed: bool,
    pub pending_starter_content_settings_ids: Vec<String>,
    pub saved_starter_content_changeset: bool,
    pub preview_theme_filters_attached: bool,
}

impl CustomizeManager {
    pub fn new(stylesheet: &str, template: &str, theme_name: &str) -> Self {
        Self {
            stylesheet: stylesheet.to_owned(),
            original_stylesheet: stylesheet.to_owned(),
            template: template.to_owned(),
            theme_name: theme_name.to_owned(),
            template_root: "/themes".to_owned(),
            stylesheet_root: "/themes".to_owned(),
            components: vec!["widgets".to_owned(), "nav_menus".to_owned()],
            ..Default::default()
        }
    }

    pub fn is_theme_active(&self) -> bool {
        self.stylesheet == self.original_stylesheet
    }

    /// `WP_Customize_Manager::theme()`.
    pub fn theme_name(&self) -> &str {
        &self.theme_name
    }

    /// `WP_Customize_Manager::current_theme( $current_theme )`.
    pub fn current_theme(&self, _current_theme: &Value) -> Value {
        text(&self.theme_name)
    }

    /// `WP_Customize_Manager::get_template_root()`.
    pub fn get_template_root(&self) -> &str {
        &self.template_root
    }

    /// `WP_Customize_Manager::get_stylesheet_root()`.
    pub fn get_stylesheet_root(&self) -> &str {
        &self.stylesheet_root
    }

    /// `WP_Customize_Manager::settings()`.
    pub fn settings(&self) -> Vec<&CustomizeSettingEntry> {
        self.setting_order
            .iter()
            .filter_map(|id| self.settings.get(id))
            .collect()
    }

    /// `WP_Customize_Manager::panels()`.
    pub fn panels(&self) -> Vec<&CustomizeComponentEntry> {
        self.panel_order
            .iter()
            .filter_map(|id| self.panels.get(id))
            .collect()
    }

    /// `WP_Customize_Manager::sections()`.
    pub fn sections(&self) -> Vec<&CustomizeComponentEntry> {
        self.section_order
            .iter()
            .filter_map(|id| self.sections.get(id))
            .collect()
    }

    /// `WP_Customize_Manager::controls()`.
    pub fn controls(&self) -> Vec<&CustomizeComponentEntry> {
        self.control_order
            .iter()
            .filter_map(|id| self.controls.get(id))
            .collect()
    }

    /// `WP_Customize_Manager::containers()`.
    pub fn containers(&self) -> Vec<&CustomizeComponentEntry> {
        self.container_order
            .iter()
            .filter_map(|id| self.containers.get(id))
            .collect()
    }

    /// `WP_Customize_Manager::add_setting( $id, $args = array() )`.
    pub fn add_setting<C: HookContext>(
        &mut self,
        ctx: &mut C,
        id: &str,
        args: &PhpArray,
    ) -> CustomizeSettingEntry {
        let filtered_args = apply_filters(
            ctx,
            "customize_dynamic_setting_args",
            Value::Array(args.clone()),
            &[text(id)],
        );
        let resolved = match filtered_args {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        };
        let _class = apply_filters(
            ctx,
            "customize_dynamic_setting_class",
            text("WP_Customize_Setting"),
            &[text(id), Value::Array(resolved.clone())],
        );
        let entry = CustomizeSettingEntry::new(id, &resolved);
        if !self.settings.contains_key(&entry.id) {
            self.setting_order.push(entry.id.clone());
        }
        self.settings.insert(entry.id.clone(), entry.clone());
        entry
    }

    /// `WP_Customize_Manager::add_dynamic_settings( $setting_ids )`.
    pub fn add_dynamic_settings<C: HookContext>(
        &mut self,
        ctx: &mut C,
        setting_ids: &[String],
    ) -> Vec<CustomizeSettingEntry> {
        let mut added = Vec::new();
        for id in setting_ids {
            if self.get_setting(id).is_some() {
                continue;
            }
            let setting_args = apply_filters(
                ctx,
                "customize_dynamic_setting_args",
                Value::Bool(false),
                &[text(id)],
            );
            if setting_args == Value::Bool(false) {
                continue;
            }
            let resolved = match setting_args {
                Value::Array(a) => a,
                _ => PhpArray::new(),
            };
            let _class = apply_filters(
                ctx,
                "customize_dynamic_setting_class",
                text("WP_Customize_Setting"),
                &[text(id), Value::Array(resolved.clone())],
            );
            let entry = CustomizeSettingEntry::new(id, &resolved);
            if !self.settings.contains_key(&entry.id) {
                self.setting_order.push(entry.id.clone());
            }
            self.settings.insert(entry.id.clone(), entry.clone());
            added.push(entry);
        }
        added
    }

    /// `WP_Customize_Manager::get_setting( $id )`.
    pub fn get_setting(&self, id: &str) -> Option<&CustomizeSettingEntry> {
        self.settings.get(id)
    }

    /// `WP_Customize_Manager::remove_setting( $id )`.
    pub fn remove_setting(&mut self, id: &str) {
        self.settings.remove(id);
        self.setting_order.retain(|x| x != id);
    }

    /// `WP_Customize_Manager::add_panel( $id, $args = array() )`.
    pub fn add_panel(&mut self, id: &str, args: &PhpArray) -> CustomizeComponentEntry {
        let entry = CustomizeComponentEntry::new(id, "default", 160, args);
        if !self.panels.contains_key(&entry.id) {
            self.panel_order.push(entry.id.clone());
        }
        self.panels.insert(entry.id.clone(), entry.clone());
        entry
    }

    /// `WP_Customize_Manager::get_panel( $id )`.
    pub fn get_panel(&self, id: &str) -> Option<&CustomizeComponentEntry> {
        self.panels.get(id)
    }

    /// `WP_Customize_Manager::remove_panel( $id )`.
    pub fn remove_panel(&mut self, id: &str) {
        self.panels.remove(id);
        self.panel_order.retain(|x| x != id);
    }

    /// `WP_Customize_Manager::register_panel_type( $panel )`.
    pub fn register_panel_type(&mut self, panel: &str) {
        self.registered_panel_types.push(panel.to_owned());
    }

    /// `WP_Customize_Manager::add_section( $id, $args = array() )`.
    pub fn add_section(&mut self, id: &str, args: &PhpArray) -> CustomizeComponentEntry {
        let entry = CustomizeComponentEntry::new(id, "default", 160, args);
        if !self.sections.contains_key(&entry.id) {
            self.section_order.push(entry.id.clone());
        }
        self.sections.insert(entry.id.clone(), entry.clone());
        entry
    }

    /// `WP_Customize_Manager::get_section( $id )`.
    pub fn get_section(&self, id: &str) -> Option<&CustomizeComponentEntry> {
        self.sections.get(id)
    }

    /// `WP_Customize_Manager::remove_section( $id )`.
    pub fn remove_section(&mut self, id: &str) {
        self.sections.remove(id);
        self.section_order.retain(|x| x != id);
    }

    /// `WP_Customize_Manager::register_section_type( $section )`.
    pub fn register_section_type(&mut self, section: &str) {
        self.registered_section_types.push(section.to_owned());
    }

    /// `WP_Customize_Manager::add_control( $id, $args = array() )`.
    pub fn add_control(&mut self, id: &str, args: &PhpArray) -> CustomizeComponentEntry {
        let entry = CustomizeComponentEntry::new(id, "text", 10, args);
        if !self.controls.contains_key(&entry.id) {
            self.control_order.push(entry.id.clone());
        }
        self.controls.insert(entry.id.clone(), entry.clone());
        entry
    }

    /// `WP_Customize_Manager::get_control( $id )`.
    pub fn get_control(&self, id: &str) -> Option<&CustomizeComponentEntry> {
        self.controls.get(id)
    }

    /// `WP_Customize_Manager::remove_control( $id )`.
    pub fn remove_control(&mut self, id: &str) {
        self.controls.remove(id);
        self.control_order.retain(|x| x != id);
    }

    /// `WP_Customize_Manager::register_control_type( $control )`.
    pub fn register_control_type(&mut self, control: &str) {
        self.registered_control_types.push(control.to_owned());
    }

    /// `WP_Customize_Manager::unsanitized_post_values( $args = array() )`.
    pub fn unsanitized_post_values(
        &mut self,
        exclude_changeset: bool,
        exclude_post_data: bool,
    ) -> PhpArray {
        let mut values = PhpArray::new();
        if !exclude_changeset {
            for (k, param) in self.changeset_data.iter() {
                let Value::Array(setting_params) = param else {
                    continue;
                };
                let Some(val) = setting_params.get(&key("value")) else {
                    continue;
                };
                let setting_id = match k {
                    Key::Int(i) => i.to_string(),
                    Key::String(s) => String::from_utf8_lossy(s).into_owned(),
                };
                let is_theme_mod = setting_params
                    .get(&key("type"))
                    .is_some_and(|v| v.to_string_bytes() == b"theme_mod");
                if is_theme_mod {
                    if let Some((sheet, inner)) = setting_id.split_once("::")
                        && sheet == self.stylesheet
                    {
                        values.insert(key(inner), val.clone());
                    }
                } else {
                    values.insert(key(&setting_id), val.clone());
                }
            }
        }
        if !exclude_post_data {
            if self.post_values.is_none() {
                self.post_values = Some(PhpArray::new());
            }
            if let Some(pv) = &self.post_values {
                for (k, v) in pv.iter() {
                    values.insert(k.clone(), v.clone());
                }
            }
        }
        values
    }

    /// `WP_Customize_Manager::set_post_value( $setting_id, $value )`.
    pub fn set_post_value<C: HookContext>(&mut self, ctx: &mut C, setting_id: &str, value: Value) {
        let _ = self.unsanitized_post_values(false, false);
        if let Some(pv) = &mut self.post_values {
            pv.insert(key(setting_id), value.clone());
        }
        let dyn_hook = format!("customize_post_value_set_{setting_id}");
        do_action(ctx, &dyn_hook, &[value.clone(), Value::Null]);
        do_action(
            ctx,
            "customize_post_value_set",
            &[text(setting_id), value, Value::Null],
        );
    }

    /// `WP_Customize_Manager::post_value( $setting, $default_value = null )`.
    pub fn post_value(
        &mut self,
        setting_id: &str,
        default_value: Value,
        can_customize: bool,
    ) -> Value {
        let post_values = self.unsanitized_post_values(false, !can_customize);
        let Some(val) = post_values.get(&key(setting_id)).cloned() else {
            return default_value;
        };
        if matches!(val, Value::Null) {
            return default_value;
        }
        val
    }

    /// `WP_Customize_Manager::prepare_setting_validity_for_js( $validity )`.
    pub fn prepare_setting_validity_for_js(validity: &Value) -> Value {
        let Value::Object { class, properties } = validity else {
            return Value::Bool(true);
        };
        if class != "WP_Error" {
            return Value::Bool(true);
        }
        let mut notification = PhpArray::new();
        let errors = match properties.get(&key("errors")) {
            Some(Value::Array(e)) => e,
            _ => return Value::Array(notification),
        };
        let error_data = match properties.get(&key("error_data")) {
            Some(Value::Array(d)) => Some(d),
            _ => None,
        };
        for (code, msgs) in errors.iter() {
            let joined = match msgs {
                Value::Array(list) => list
                    .iter()
                    .map(|(_, m)| php_str(m))
                    .collect::<Vec<_>>()
                    .join(" "),
                other => php_str(other),
            };
            let data = error_data
                .and_then(|d| d.get(code).cloned())
                .unwrap_or(Value::Null);
            let mut item = PhpArray::new();
            item.insert(key("message"), text(&joined));
            item.insert(key("data"), data);
            notification.insert(code.clone(), Value::Array(item));
        }
        Value::Array(notification)
    }

    /// `WP_Customize_Manager::is_ios()`.
    pub fn is_ios(user_agent: &str) -> bool {
        let is_mobile = user_agent.contains("Mobile")
            || user_agent.contains("Android")
            || user_agent.contains("Silk/")
            || user_agent.contains("Kindle")
            || user_agent.contains("BlackBerry")
            || user_agent.contains("Opera Mini")
            || user_agent.contains("Opera Mobi");
        is_mobile
            && (user_agent.contains("iPad")
                || user_agent.contains("iPod")
                || user_agent.contains("iPhone"))
    }

    /// `WP_Customize_Manager::set_preview_url( $preview_url )`.
    pub fn set_preview_url<C: UrlContext>(
        &mut self,
        ctx: &mut C,
        preview_url: &str,
        home_slash: &str,
        allowed_hosts: &[String],
    ) {
        let sanitized = sanitize_url(ctx, text(preview_url), Value::Null)
            .map(|v| php_str(&v))
            .unwrap_or_default();
        self.preview_url = validate_redirect_simple(&sanitized, home_slash, allowed_hosts);
    }

    /// `WP_Customize_Manager::set_return_url( $return_url )`.
    pub fn set_return_url<C: UrlContext>(
        &mut self,
        ctx: &mut C,
        return_url: &str,
        fallback: &str,
        allowed_hosts: &[String],
    ) {
        let sanitized = sanitize_url(ctx, text(return_url), Value::Null)
            .map(|v| php_str(&v))
            .unwrap_or_default();
        self.return_url = validate_redirect_simple(&sanitized, fallback, allowed_hosts);
    }

    /// `WP_Customize_Manager::add_state_query_params( $url )`.
    pub fn add_state_query_params<C: HookContext>(
        &self,
        ctx: &mut C,
        url: &str,
        allowed_urls: &[String],
    ) -> String {
        let orig = wp_parse_url(url.as_bytes(), -1);
        let part = |v: &Value, name: &str| match v {
            Value::Array(a) => a.get(&key(name)).map(php_str),
            _ => None,
        };
        let (Some(orig_scheme), Some(orig_host), Some(orig_path)) = (
            part(&orig, "scheme"),
            part(&orig, "host"),
            part(&orig, "path"),
        ) else {
            return url.to_owned();
        };
        let mut is_allowed = false;
        for allowed_url in allowed_urls {
            let parsed = wp_parse_url(allowed_url.as_bytes(), -1);
            if let (Some(a_scheme), Some(a_host), Some(a_path)) = (
                part(&parsed, "scheme"),
                part(&parsed, "host"),
                part(&parsed, "path"),
            ) && a_scheme == orig_scheme
                && a_host == orig_host
                && orig_path.starts_with(&a_path)
            {
                is_allowed = true;
                break;
            }
        }
        if !is_allowed {
            return url.to_owned();
        }
        let mut params: Vec<(Vec<u8>, Value)> = vec![(
            b"customize_changeset_uuid".to_vec(),
            text(&self.changeset_uuid),
        )];
        if !self.is_theme_active() {
            params.push((b"customize_theme".to_vec(), text(&self.stylesheet)));
        }
        if let Some(ch) = &self.messenger_channel
            && !ch.is_empty()
        {
            params.push((b"customize_messenger_channel".to_vec(), text(ch)));
        }
        match wprs_formatting::query_arg::add_query_arg(ctx, &params, url.as_bytes()) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(_) => url.to_owned(),
        }
    }

    /// `WP_Customize_Manager::customize_preview_override_404_status()`.
    pub fn customize_preview_override_404_status<C: EscapeContext>(ctx: &mut C) {
        deprecated_function(
            ctx,
            b"WP_Customize_Manager::customize_preview_override_404_status",
            b"4.7.0",
            b"",
            false,
        );
    }

    /// `WP_Customize_Manager::add_customize_screen_to_heartbeat_settings( $settings )`.
    pub fn add_customize_screen_to_heartbeat_settings(
        mut settings: PhpArray,
        pagenow: &str,
    ) -> PhpArray {
        if pagenow == "customize.php" {
            settings.insert(key("screenId"), text("customize"));
        }
        settings
    }

    /// `WP_Customize_Manager::_filter_revision_post_has_changed( $post_has_changed, $latest_revision, $post )`.
    pub fn filter_revision_post_has_changed(
        &self,
        post_has_changed: bool,
        post_type: &str,
    ) -> bool {
        if post_type == "customize_changeset" {
            self.store_changeset_revision
        } else {
            post_has_changed
        }
    }

    /// `WP_Customize_Manager::grant_edit_post_capability_for_changeset( $caps, $cap, $user_id, $args )`.
    pub fn grant_edit_post_capability_for_changeset(
        caps: Vec<String>,
        cap: &str,
        post_type: Option<&str>,
    ) -> Vec<String> {
        if cap == "edit_post" && post_type == Some("customize_changeset") {
            // map_meta_cap( $post_type_obj->cap->edit_post ('customize'), $user_id ) -> ['edit_theme_options'].
            return vec!["edit_theme_options".to_owned()];
        }
        caps
    }

    pub fn is_preview(&self) -> bool {
        self.previewing
    }

    /// `WP_Customize_Manager::wp_die( $ajax_message, $message = null )`.
    ///
    /// Returns the message that `wp_die()` receives (or the ajax message when `doing_ajax`).
    pub fn wp_die_message(
        &self,
        ajax_message: &Value,
        message: Option<&str>,
        doing_ajax: bool,
        customize_url: &str,
    ) -> Value {
        if doing_ajax {
            return ajax_message.clone();
        }
        let mut msg = match message {
            Some(m) if !m.is_empty() => m.to_owned(),
            _ => "An error occurred while customizing. Please refresh the page and try again."
                .to_owned(),
        };
        if let Some(ref ch) = self.messenger_channel
            && !ch.is_empty()
        {
            let mut margs = PhpArray::new();
            margs.insert(key("channel"), text(ch));
            margs.insert(key("url"), text(customize_url));
            let mut settings = PhpArray::new();
            settings.insert(key("messengerArgs"), Value::Array(margs));
            settings.insert(key("error"), ajax_message.clone());
            // JSON_HEX_TAG (1) | JSON_UNESCAPED_SLASHES (64)
            let encoded = wp_json_encode(&Value::Array(settings), 1 | 64, 512).unwrap_or_default();
            let json_str = String::from_utf8_lossy(&encoded);
            msg.push_str(&format!(
                "<script>\n( function( api, settings ) {{\n\tvar preview = new api.Messenger( settings.messengerArgs );\n\tpreview.send( 'iframe-loading-error', settings.error );\n}} )( wp.customize, {json_str} );\n//# sourceURL=WP_Customize_Manager%3A%3Awp_die\n</script>\n"
            ));
        }
        text(&msg)
    }

    /// `WP_Customize_Manager::wp_die_handler()` (deprecated 4.7.0).
    pub fn wp_die_handler<C: EscapeContext>(
        ctx: &mut C,
        doing_ajax: bool,
        has_post_customized: bool,
    ) -> &'static str {
        deprecated_function(
            ctx,
            b"WP_Customize_Manager::wp_die_handler",
            b"4.7.0",
            b"",
            false,
        );
        if doing_ajax || has_post_customized {
            "_ajax_wp_die_handler"
        } else {
            "_default_wp_die_handler"
        }
    }

    /// `WP_Customize_Manager::start_previewing_theme()`.
    pub fn start_previewing_theme<C: HookContext>(&mut self, ctx: &mut C) -> bool {
        if self.is_preview() {
            return false;
        }
        self.previewing = true;
        if !self.is_theme_active() {
            self.preview_theme_filters_attached = true;
        }
        do_action(ctx, "start_previewing_theme", &[]);
        true
    }

    /// `WP_Customize_Manager::stop_previewing_theme()`.
    pub fn stop_previewing_theme<C: HookContext>(&mut self, ctx: &mut C) -> bool {
        if !self.is_preview() {
            return false;
        }
        self.previewing = false;
        if !self.is_theme_active() {
            self.preview_theme_filters_attached = false;
        }
        do_action(ctx, "stop_previewing_theme", &[]);
        true
    }

    /// `WP_Customize_Manager::setup_theme()`.
    ///
    /// Returns `Ok(SetupThemeOutcome)` or `Err((ajax_code, message, status_code))`.
    #[allow(clippy::too_many_arguments)]
    pub fn setup_theme<C: HookContext>(
        &mut self,
        ctx: &mut C,
        pagenow: &str,
        is_logged_in: bool,
        can_customize: bool,
        can_switch_themes: bool,
        has_post_data_nonce: bool,
        theme_error: Option<&str>,
        theme_allowed: bool,
        fresh_site: bool,
    ) -> Result<SetupThemeOutcome, (i64, String, u16)> {
        if pagenow == "customize.php" && !can_customize {
            if !is_logged_in {
                return Err((0, "auth_redirect".to_owned(), 302));
            }
            return Err((
                -1,
                "<h1>You need a higher level of permission.</h1><p>Sorry, you are not allowed to customize this site.</p>".to_owned(),
                403,
            ));
        }
        if !self.changeset_uuid.is_empty() && !is_uuid_v4_or_any(&self.changeset_uuid) {
            return Err((-1, "Invalid changeset UUID".to_owned(), 200));
        }
        let mut cleared_post_data = false;
        if !can_customize || !has_post_data_nonce {
            cleared_post_data = true;
        }
        if !can_customize && self.changeset_post_id.is_none() {
            let code = if self
                .messenger_channel
                .as_deref()
                .is_some_and(|s| !s.is_empty())
            {
                0
            } else {
                -1
            };
            return Err((code, "Non-existent changeset UUID.".to_owned(), 200));
        }
        let hide_admin_bar = self
            .messenger_channel
            .as_deref()
            .is_some_and(|s| !s.is_empty());
        let mut after_setup_hooks = Vec::new();
        if self.is_theme_active() {
            after_setup_hooks.push(("after_setup_theme", 10));
        } else {
            if !can_switch_themes {
                return Err((
                    -1,
                    "Sorry, you are not allowed to edit theme options on this site.".to_owned(),
                    200,
                ));
            }
            if let Some(err) = theme_error {
                return Err((-1, err.to_owned(), 200));
            }
            if !theme_allowed {
                return Err((-1, "The requested theme does not exist.".to_owned(), 200));
            }
        }
        after_setup_hooks.push(("establish_loaded_changeset", 5));
        if fresh_site && pagenow == "customize.php" {
            after_setup_hooks.push(("import_theme_starter_content", 100));
        }
        self.start_previewing_theme(ctx);
        Ok(SetupThemeOutcome {
            cleared_post_data,
            hide_admin_bar,
            after_setup_hooks,
        })
    }

    /// `WP_Customize_Manager::establish_loaded_changeset()`.
    pub fn establish_loaded_changeset<FUnpub, FGen, FLock>(
        &mut self,
        pagenow: &str,
        is_admin: bool,
        can_customize: bool,
        find_latest_unpublished: FUnpub,
        generate_uuid: FGen,
        set_lock: FLock,
    ) -> String
    where
        FUnpub: FnOnce() -> Option<String>,
        FGen: FnOnce() -> String,
        FLock: FnOnce(Option<i64>),
    {
        if self.changeset_uuid.is_empty() {
            let mut uuid: Option<String> = None;
            if !self.branching
                && self.is_theme_active()
                && can_customize
                && let Some(candidate) = find_latest_unpublished()
                && is_uuid_v4_or_any(&candidate)
            {
                uuid = Some(candidate);
            }
            self.changeset_uuid = uuid.unwrap_or_else(generate_uuid);
        }
        if is_admin && pagenow == "customize.php" {
            set_lock(self.changeset_post_id);
        }
        self.changeset_uuid.clone()
    }

    /// `WP_Customize_Manager::after_setup_theme()`.
    ///
    /// Returns `Some("themes.php?broken=true")` if it would redirect, `None` otherwise.
    pub fn after_setup_theme(
        doing_ajax: bool,
        has_post_customized: bool,
        current_theme_valid: bool,
    ) -> Option<&'static str> {
        let doing_ajax_or_is_customized = doing_ajax || has_post_customized;
        if !doing_ajax_or_is_customized && !current_theme_valid {
            Some("themes.php?broken=true")
        } else {
            None
        }
    }

    /// `WP_Customize_Manager::wp_loaded()`.
    pub fn wp_loaded<C: HookContext>(&mut self, ctx: &mut C, is_admin: bool) -> bool {
        self.register_panel_type("WP_Customize_Panel");
        self.register_panel_type("WP_Customize_Themes_Panel");
        self.register_section_type("WP_Customize_Section");
        self.register_section_type("WP_Customize_Sidebar_Section");
        self.register_section_type("WP_Customize_Themes_Section");
        self.register_control_type("WP_Customize_Color_Control");
        self.register_control_type("WP_Customize_Media_Control");
        self.register_control_type("WP_Customize_Upload_Control");
        self.register_control_type("WP_Customize_Image_Control");
        self.register_control_type("WP_Customize_Background_Image_Control");
        self.register_control_type("WP_Customize_Background_Position_Control");
        self.register_control_type("WP_Customize_Cropped_Image_Control");
        self.register_control_type("WP_Customize_Site_Icon_Control");
        self.register_control_type("WP_Customize_Theme_Control");
        self.register_control_type("WP_Customize_Code_Editor_Control");
        self.register_control_type("WP_Customize_Date_Time_Control");

        do_action(ctx, "customize_register", &[]);
        self.is_preview() && !is_admin
    }

    /// `WP_Customize_Manager::register_dynamic_settings()`.
    pub fn register_dynamic_settings<C: HookContext>(
        &mut self,
        ctx: &mut C,
        can_customize: bool,
    ) -> Vec<CustomizeSettingEntry> {
        let post_vals = self.unsanitized_post_values(false, !can_customize);
        let ids: Vec<String> = post_vals
            .iter()
            .map(|(k, _)| match k {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(i) => i.to_string(),
            })
            .collect();
        self.add_dynamic_settings(ctx, &ids)
    }

    /// `WP_Customize_Manager::get_changeset_posts( $args = array() )`.
    ///
    /// Builds the normalized `get_posts()` query arguments.
    pub fn build_get_changeset_posts_args(args: &PhpArray, current_user_id: i64) -> PhpArray {
        let mut default_args = PhpArray::new();
        default_args.insert(key("exclude_restore_dismissed"), Value::Bool(true));
        default_args.insert(key("posts_per_page"), Value::Int(-1));
        default_args.insert(key("post_type"), text("customize_changeset"));
        default_args.insert(key("post_status"), text("auto-draft"));
        default_args.insert(key("order"), text("DESC"));
        default_args.insert(key("orderby"), text("date"));
        default_args.insert(key("no_found_rows"), Value::Bool(true));
        default_args.insert(key("cache_results"), Value::Bool(true));
        default_args.insert(key("update_post_meta_cache"), Value::Bool(false));
        default_args.insert(key("update_post_term_cache"), Value::Bool(false));
        default_args.insert(key("lazy_load_term_meta"), Value::Bool(false));
        if current_user_id > 0 {
            default_args.insert(key("author"), Value::Int(current_user_id));
        }
        for (k, v) in args.iter() {
            default_args.insert(k.clone(), v.clone());
        }
        let exclude = default_args
            .get(&key("exclude_restore_dismissed"))
            .is_some_and(|v| !matches!(v, Value::Bool(false) | Value::Null | Value::Int(0)));
        if exclude {
            default_args.remove(&key("exclude_restore_dismissed"));
            let mut clause = PhpArray::new();
            clause.insert(key("key"), text("_customize_restore_dismissed"));
            clause.insert(key("compare"), text("NOT EXISTS"));
            let mut mq = PhpArray::new();
            mq.insert(Key::Int(0), Value::Array(clause));
            default_args.insert(key("meta_query"), Value::Array(mq));
        }
        default_args
    }

    /// `WP_Customize_Manager::dismiss_user_auto_draft_changesets()`.
    pub fn dismiss_user_auto_draft_changesets<FD>(
        &self,
        auto_draft_ids: &[i64],
        mut mark_dismissed: FD,
    ) -> i64
    where
        FD: FnMut(i64) -> bool,
    {
        let mut dismissed = 0i64;
        for &id in auto_draft_ids {
            if Some(id) == self.changeset_post_id {
                continue;
            }
            if mark_dismissed(id) {
                dismissed += 1;
            }
        }
        dismissed
    }

    /// `WP_Customize_Manager::get_changeset_post_data( $post_id )`.
    pub fn get_changeset_post_data<FL, FP>(
        post_id: i64,
        lookup_post: FL,
        lookup_parent_type: FP,
    ) -> Result<PhpArray, &'static str>
    where
        FL: FnOnce(i64) -> Option<(String, i64, String)>, // (post_type, post_parent, post_content)
        FP: FnOnce(i64) -> Option<String>,
    {
        if post_id == 0 {
            return Err("empty_post_id");
        }
        let Some((post_type, post_parent, post_content)) = lookup_post(post_id) else {
            return Err("missing_post");
        };
        if post_type == "revision" {
            if lookup_parent_type(post_parent).as_deref() != Some("customize_changeset") {
                return Err("wrong_post_type");
            }
        } else if post_type != "customize_changeset" {
            return Err("wrong_post_type");
        }
        let parsed: serde_json::Value =
            serde_json::from_str(&post_content).map_err(|_| "json_parse_error")?;
        match parsed {
            serde_json::Value::Object(_) | serde_json::Value::Array(_) => {
                match json_value_to_php(&parsed) {
                    Value::Array(a) => Ok(a),
                    _ => Err("expected_array"),
                }
            }
            _ => Err("expected_array"),
        }
    }

    /// `WP_Customize_Manager::preserve_insert_changeset_post_content( $data, $postarr, $unsanitized_postarr )`.
    pub fn preserve_insert_changeset_post_content<FP>(
        mut data: PhpArray,
        unsanitized_postarr: &PhpArray,
        get_parent_post_type: FP,
    ) -> PhpArray
    where
        FP: FnOnce(i64) -> Option<String>,
    {
        let post_type = data.get(&key("post_type")).map(php_str);
        let has_unsan = unsanitized_postarr.get(&key("post_content")).is_some();
        let is_changeset = post_type.as_deref() == Some("customize_changeset") && has_unsan;
        let is_changeset_rev = post_type.as_deref() == Some("revision") && {
            let parent = data
                .get(&key("post_parent"))
                .map(Value::to_int)
                .unwrap_or(0);
            parent != 0 && get_parent_post_type(parent).as_deref() == Some("customize_changeset")
        };
        if (is_changeset || is_changeset_rev)
            && let Some(raw_content) = unsanitized_postarr.get(&key("post_content"))
        {
            data.insert(key("post_content"), raw_content.clone());
        }
        data
    }

    /// `WP_Customize_Manager::trash_changeset_post()` hook dispatch.
    ///
    /// Fires `pre_trash_post`, `wp_trash_post`, `edit_post`, `save_post`,
    /// `wp_insert_post`, and `trashed_post` in exact WordPress order.
    pub fn trash_changeset_post_with_hooks<C: HookContext, FUpdate>(
        ctx: &mut C,
        post_id: i64,
        post_type: &str,
        previous_status: &str,
        empty_trash_days: i64,
        update_to_trash: FUpdate,
    ) -> Value
    where
        FUpdate: FnOnce(i64),
    {
        if empty_trash_days == 0 {
            return Value::Bool(true);
        }
        if previous_status == "trash" {
            return Value::Bool(false);
        }
        let mut post_arr = PhpArray::new();
        post_arr.insert(key("ID"), Value::Int(post_id));
        post_arr.insert(key("post_type"), text(post_type));
        post_arr.insert(key("post_status"), text(previous_status));

        let check = apply_filters(
            ctx,
            "pre_trash_post",
            Value::Null,
            &[Value::Array(post_arr.clone()), text(previous_status)],
        );
        if !matches!(check, Value::Null) {
            return check;
        }
        do_action(
            ctx,
            "wp_trash_post",
            &[Value::Int(post_id), text(previous_status)],
        );
        update_to_trash(post_id);
        post_arr.insert(key("post_status"), text("trash"));

        let post_val = Value::Array(post_arr.clone());
        do_action(
            ctx,
            &format!("edit_post_{post_type}"),
            &[Value::Int(post_id), post_val.clone()],
        );
        do_action(ctx, "edit_post", &[Value::Int(post_id), post_val.clone()]);
        do_action(
            ctx,
            &format!("save_post_{post_type}"),
            &[Value::Int(post_id), post_val.clone(), Value::Bool(true)],
        );
        do_action(
            ctx,
            "save_post",
            &[Value::Int(post_id), post_val.clone(), Value::Bool(true)],
        );
        do_action(
            ctx,
            "wp_insert_post",
            &[Value::Int(post_id), post_val.clone(), Value::Bool(true)],
        );
        do_action(
            ctx,
            "trashed_post",
            &[Value::Int(post_id), text(previous_status)],
        );
        post_val
    }

    /// `WP_Customize_Manager::refresh_changeset_lock( $changeset_post_id )`.
    pub fn refresh_changeset_lock<FG, FU>(
        changeset_post_id: i64,
        current_user_id: i64,
        now: i64,
        get_edit_lock: FG,
        update_edit_lock: FU,
    ) -> bool
    where
        FG: FnOnce(i64) -> String,
        FU: FnOnce(i64, &str),
    {
        if changeset_post_id == 0 {
            return false;
        }
        let lock = get_edit_lock(changeset_post_id);
        let parts: Vec<&str> = lock.split(':').collect();
        if parts.len() >= 2 && !parts[1].is_empty() {
            let user_id = parts[1].parse::<i64>().unwrap_or(0);
            if user_id == current_user_id {
                update_edit_lock(changeset_post_id, &format!("{now}:{user_id}"));
                return true;
            }
        }
        false
    }

    /// `WP_Customize_Manager::check_changeset_lock_with_heartbeat( $response, $data, $screen_id )`.
    #[allow(clippy::too_many_arguments)]
    pub fn check_changeset_lock_with_heartbeat<FFind, FCap, FCheck, FUser, FRefresh>(
        &self,
        mut response: PhpArray,
        data: &PhpArray,
        screen_id: &str,
        find_changeset_post_id: FFind,
        can_edit_changeset: FCap,
        check_post_lock: FCheck,
        get_lock_user_data: FUser,
        refresh_lock: FRefresh,
    ) -> PhpArray
    where
        FFind: FnOnce(&str) -> Option<i64>,
        FCap: FnOnce(i64) -> bool,
        FCheck: FnOnce(i64) -> Option<i64>,
        FUser: FnOnce(i64) -> Option<PhpArray>,
        FRefresh: FnOnce(i64),
    {
        let changeset_post_id = match data.get(&key("changeset_uuid")) {
            Some(v) => find_changeset_post_id(&php_str(v)),
            None => self.changeset_post_id,
        };
        if data.get(&key("check_changeset_lock")).is_some()
            && screen_id == "customize"
            && let Some(pid) = changeset_post_id
            && pid > 0
            && can_edit_changeset(pid)
        {
            if let Some(lock_user_id) = check_post_lock(pid) {
                let user_data = get_lock_user_data(lock_user_id)
                    .map(Value::Array)
                    .unwrap_or(Value::Null);
                response.insert(key("customize_changeset_lock_user"), user_data);
            } else {
                refresh_lock(pid);
            }
        }
        response
    }

    /// `WP_Customize_Manager::update_stashed_theme_mod_settings( $inactive_theme_mod_settings )`.
    pub fn update_stashed_theme_mod_settings<FG, FU>(
        &self,
        inactive_theme_mod_settings: &PhpArray,
        get_stashed: FG,
        update_stashed: FU,
    ) -> Value
    where
        FG: FnOnce() -> Value,
        FU: FnOnce(&PhpArray) -> bool,
    {
        let mut stashed = match get_stashed() {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        };
        stashed.remove(&key(&self.stylesheet));

        for (stylesheet_k, mods_val) in inactive_theme_mod_settings.iter() {
            let mut cur = match stashed.get(stylesheet_k) {
                Some(Value::Array(a)) => a.clone(),
                _ => PhpArray::new(),
            };
            if let Value::Array(mods) = mods_val {
                for (mk, mv) in mods.iter() {
                    cur.insert(mk.clone(), mv.clone());
                }
            }
            stashed.insert(stylesheet_k.clone(), Value::Array(cur));
        }
        if !update_stashed(&stashed) {
            Value::Bool(false)
        } else {
            Value::Array(stashed)
        }
    }

    /// `WP_Customize_Manager::prepare_starter_content_attachments( $attachments )`.
    pub fn prepare_starter_content_attachments<C: HookContext, FResolve, FCheck>(
        ctx: &mut C,
        attachments: &PhpArray,
        mut resolve_file: FResolve,
        mut check_filetype: FCheck,
    ) -> PhpArray
    where
        FResolve: FnMut(&str) -> Option<String>,
        FCheck: FnMut(&str) -> Option<String>,
    {
        let mut prepared = PhpArray::new();
        for (symbol, att_val) in attachments.iter() {
            let Value::Array(att) = att_val else {
                continue;
            };
            let file = att.get(&key("file")).map(php_str).unwrap_or_default();
            if file.is_empty() || file == "http://" || file == "https://" {
                continue;
            }
            let Some(file_path) = resolve_file(&file) else {
                continue;
            };
            let file_name = file.rsplit(['/', '\\']).next().unwrap_or(&file).to_owned();
            if check_filetype(&file_name).is_none_or(|t| t.is_empty()) {
                continue;
            }
            let mut out = att.clone();
            let has_name = out
                .get(&key("post_name"))
                .is_some_and(|v| !php_str(v).is_empty());
            if !has_name {
                let title = out.get(&key("post_title")).map(php_str).unwrap_or_default();
                let base = if !title.is_empty() {
                    title
                } else {
                    match file_name.rfind('.') {
                        Some(dot)
                            if file_name[dot + 1..]
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b == b'_') =>
                        {
                            file_name[..dot].to_owned()
                        }
                        _ => file_name.clone(),
                    }
                };
                let slug = sanitize_title::<C, ()>(ctx, base.as_bytes(), b"")
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .unwrap_or(base);
                out.insert(key("post_name"), text(&slug));
            }
            out.insert(key("file_name"), text(&file_name));
            out.insert(key("file_path"), text(&file_path));
            prepared.insert(symbol.clone(), Value::Array(out));
        }
        prepared
    }

    /// `WP_Customize_Manager::import_theme_starter_content( $starter_content )`.
    ///
    /// Imports `options` and `theme_mods` starter content into post values and records
    /// pending starter-content setting IDs (handling `{{symbol}}` placeholders).
    pub fn import_theme_starter_content<C: HookContext>(
        &mut self,
        ctx: &mut C,
        starter_content: &PhpArray,
        changeset_status: Option<&str>,
        symbol_ids: &BTreeMap<String, i64>,
    ) {
        if let Some(st) = changeset_status
            && st != "auto-draft"
        {
            return;
        }
        for section in ["options", "theme_mods"] {
            let Some(Value::Array(entries)) = starter_content.get(&key(section)) else {
                continue;
            };
            for (k, val) in entries.iter() {
                let name = match k {
                    Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                    Key::Int(i) => i.to_string(),
                };
                let resolved = resolve_starter_symbol(val, symbol_ids);
                let Some(resolved) = resolved else {
                    continue;
                };
                let existing = self.changeset_data.get(&key(&name));
                let allow_overwrite = match existing {
                    None => true,
                    Some(Value::Array(e)) => e.get(&key("starter_content")).is_some_and(|v| {
                        !matches!(v, Value::Bool(false) | Value::Null | Value::Int(0))
                    }),
                    _ => false,
                };
                if allow_overwrite {
                    self.set_post_value(ctx, &name, resolved);
                    self.pending_starter_content_settings_ids.push(name);
                }
            }
        }
    }

    /// `WP_Customize_Manager::_save_starter_content_changeset()`.
    pub fn save_starter_content_changeset<F>(&mut self, save_fn: F) -> bool
    where
        F: FnOnce(&[String]),
    {
        if self.pending_starter_content_settings_ids.is_empty() {
            return false;
        }
        save_fn(&self.pending_starter_content_settings_ids);
        self.saved_starter_content_changeset = true;
        self.pending_starter_content_settings_ids.clear();
        true
    }

    /// `WP_Customize_Manager::handle_load_themes_request()`.
    pub fn handle_load_themes_request<C: EscapeContext, FInstalled>(
        ctx: &mut C,
        nonce_ok: bool,
        can_switch_themes: bool,
        can_install_themes: bool,
        post: &PhpArray,
        load_installed: FInstalled,
    ) -> (Option<bool>, Value)
    where
        FInstalled: FnOnce() -> Vec<PhpArray>,
    {
        if !nonce_ok || !can_switch_themes {
            return (None, Value::Int(-1));
        }
        let raw_action = post
            .get(&key("theme_action"))
            .map(php_str)
            .unwrap_or_default();
        if raw_action.is_empty() {
            return (Some(false), text("missing_theme_action"));
        }
        let theme_action = php_str(&sanitize_key(ctx, raw_action.as_bytes()));
        let _search = post
            .get(&key("search"))
            .map(|v| {
                sanitize_text_field(ctx, v.clone())
                    .map(|s| php_str(&s))
                    .unwrap_or_default()
            })
            .unwrap_or_default();
        let _page = post
            .get(&key("page"))
            .map(|v| v.to_int().abs())
            .unwrap_or(1);

        if theme_action == "installed" {
            let customized_theme = post.get(&key("customized_theme")).map(php_str);
            let mut list = PhpArray::new();
            for (i, mut theme) in load_installed().into_iter().enumerate() {
                let tid = theme.get(&key("id")).map(php_str).unwrap_or_default();
                theme.insert(key("type"), text("installed"));
                theme.insert(
                    key("active"),
                    Value::Bool(customized_theme.as_deref() == Some(tid.as_str())),
                );
                list.insert(Key::Int(i as i64), Value::Array(theme));
            }
            let mut out = PhpArray::new();
            out.insert(key("themes"), Value::Array(list));
            (Some(true), Value::Array(out))
        } else if theme_action == "wporg" {
            if !can_install_themes {
                return (None, Value::Int(-1));
            }
            // Outbound wordpress.org requests are disabled by standing deviation.
            (Some(false), Value::Null)
        } else {
            let mut out = PhpArray::new();
            out.insert(key("themes"), Value::Array(PhpArray::new()));
            (Some(true), Value::Array(out))
        }
    }

    /// `WP_Customize_Manager::export_header_video_settings( $response, $selective_refresh, $partials )`.
    pub fn export_header_video_settings<F>(
        mut response: PhpArray,
        partials: &PhpArray,
        get_header_video_settings: F,
    ) -> PhpArray
    where
        F: FnOnce() -> PhpArray,
    {
        if partials.get(&key("custom_header")).is_some() {
            response.insert(
                key("custom_header_settings"),
                Value::Array(get_header_video_settings()),
            );
        }
        response
    }

    /// `WP_Customize_Manager::_validate_header_video( $validity, $value )`.
    ///
    /// Returns list of `(code, message)` validation errors added to `$validity`.
    pub fn validate_header_video(
        video_path: Option<&str>,
        file_size: Option<u64>,
    ) -> Vec<(&'static str, &'static str)> {
        const EIGHT_MB: u64 = 8 * 1024 * 1024;
        let mut errors = Vec::new();
        if let Some(path) = video_path
            && !path.is_empty()
        {
            if file_size.is_some_and(|sz| sz > EIGHT_MB) {
                errors.push((
                    "size_too_large",
                    "This video file is too large to use as a header video. Try a shorter video or optimize the compression settings and re-upload a file that is less than 8MB. Or, upload your video to YouTube and link it with the option below.",
                ));
            }
            if !path.ends_with(".mp4") && !path.ends_with(".mov") {
                errors.push((
                    "invalid_file_type",
                    "Only <code>.mp4</code> or <code>.mov</code> files may be used for header video. Please convert your video file and try again, or, upload your video to YouTube and link it with the option below.",
                ));
            }
        }
        errors
    }

    /// `WP_Customize_Manager::_render_custom_logo_partial()`.
    pub fn render_custom_logo_partial<F>(get_custom_logo: F) -> String
    where
        F: FnOnce() -> String,
    {
        get_custom_logo()
    }
}

/// Outcome of `WP_Customize_Manager::setup_theme()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupThemeOutcome {
    pub cleared_post_data: bool,
    pub hide_admin_bar: bool,
    pub after_setup_hooks: Vec<(&'static str, i64)>,
}

fn is_uuid_v4_or_any(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (i, &b) in bytes.iter().enumerate() {
        if matches!(i, 8 | 13 | 18 | 23) {
            if b != b'-' {
                return false;
            }
        } else if !b.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

fn resolve_starter_symbol(value: &Value, symbol_ids: &BTreeMap<String, i64>) -> Option<Value> {
    let ser = maybe_serialize(value);
    let ser_bytes = ser.to_string_bytes();
    if is_serialized(&ser_bytes, true) {
        let s = String::from_utf8_lossy(&ser_bytes).into_owned();
        if let Some(start) = s.find("\"{{")
            && let Some(end_rel) = s[start + 3..].find("}}\"")
        {
            let symbol = &s[start + 3..start + 3 + end_rel];
            let id = *symbol_ids.get(symbol)?;
            // Find `s:<len>:"{{symbol}}"` prefix before `start`.
            let prefix_slice = &s[..start];
            if let Some(s_pos) = prefix_slice.rfind("s:") {
                let mut replaced = String::new();
                replaced.push_str(&s[..s_pos]);
                replaced.push_str(&format!("i:{id}"));
                replaced.push_str(&s[start + 3 + end_rel + 3..]);
                return Some(maybe_unserialize(&text(&replaced)));
            }
        }
        return Some(maybe_unserialize(&ser));
    }
    let s = php_str(&ser);
    if let Some(inner) = s.strip_prefix("{{").and_then(|r| r.strip_suffix("}}")) {
        let id = *symbol_ids.get(inner)?;
        return Some(Value::Int(id));
    }
    Some(maybe_unserialize(&ser))
}

fn json_value_to_php(v: &serde_json::Value) -> Value {
    match v {
        serde_json::Value::Null => Value::Null,
        serde_json::Value::Bool(b) => Value::Bool(*b),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Value::Int(i)
            } else {
                Value::Float(n.as_f64().unwrap_or(0.0))
            }
        }
        serde_json::Value::String(s) => text(s),
        serde_json::Value::Array(items) => {
            let mut a = PhpArray::new();
            for (i, item) in items.iter().enumerate() {
                a.insert(Key::Int(i as i64), json_value_to_php(item));
            }
            Value::Array(a)
        }
        serde_json::Value::Object(map) => {
            let mut a = PhpArray::new();
            for (k, val) in map {
                a.insert(key(k), json_value_to_php(val));
            }
            Value::Array(a)
        }
    }
}

fn validate_redirect_simple(location: &str, fallback: &str, allowed_hosts: &[String]) -> String {
    let trimmed = location.trim();
    if trimmed.is_empty() {
        return fallback.to_owned();
    }
    if trimmed.starts_with('/') && !trimmed.starts_with("//") {
        return trimmed.to_owned();
    }
    let parsed = wp_parse_url(trimmed.as_bytes(), -1);
    let Value::Array(map) = parsed else {
        return fallback.to_owned();
    };
    let scheme = map.get(&key("scheme")).map(php_str).unwrap_or_default();
    let host = map.get(&key("host")).map(php_str).unwrap_or_default();
    if !scheme.is_empty() && scheme != "http" && scheme != "https" {
        return fallback.to_owned();
    }
    if !host.is_empty() && !allowed_hosts.iter().any(|h| h.eq_ignore_ascii_case(&host)) {
        return fallback.to_owned();
    }
    trimmed.to_owned()
}
