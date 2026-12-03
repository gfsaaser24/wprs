//! Direct port of the remaining methods & hooks of
//! `wp-includes/class-wp-customize-manager.php` (`WP_Customize_Manager`).

#![allow(dead_code)]

use crate::Ctx;
use std::collections::HashMap;
use wprs_hooks::{apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn put(arr: &mut PhpArray, k: &str, v: Value) {
    arr.insert(key(k), v);
}

fn lossy(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// `wp-includes/class-wp-customize-manager.php` (`WP_Customize_Manager`).
#[derive(Clone, Debug, Default)]
pub struct WpCustomizeManagerApi {
    pub settings: HashMap<String, PhpArray>,
    pub panels: HashMap<String, PhpArray>,
    pub sections: HashMap<String, PhpArray>,
    pub controls: HashMap<String, PhpArray>,
    pub containers: HashMap<String, PhpArray>,
    pub registered_panel_types: Vec<String>,
    pub registered_section_types: Vec<String>,
    pub registered_control_types: Vec<String>,
    pub post_values: HashMap<String, Value>,
    pub changeset_uuid: String,
    pub preview_url: String,
    pub return_url: String,
    pub messenger_channel: Option<String>,
    pub theme_stylesheet: String,
    pub theme_template: String,
    pub is_theme_active: bool,
    pub store_changeset_revision: Option<bool>,
    pub previewing_theme: bool,
}

impl WpCustomizeManagerApi {
    pub fn new(stylesheet: &str, template: &str, changeset_uuid: &str) -> Self {
        Self {
            theme_stylesheet: stylesheet.to_string(),
            theme_template: template.to_string(),
            changeset_uuid: changeset_uuid.to_string(),
            is_theme_active: true,
            ..Self::default()
        }
    }

    fn to_php_object(&self) -> Value {
        let mut props = PhpArray::new();
        put(&mut props, "changeset_uuid", text(&self.changeset_uuid));
        Value::Object {
            class: "WP_Customize_Manager".into(),
            properties: props,
        }
    }

    /// `WP_Customize_Manager::add_setting( $id, $args )`.
    pub fn add_setting(&mut self, ctx: &mut Ctx, id: &str, args: &PhpArray) -> PhpArray {
        let filtered_args = apply_filters(
            ctx,
            "customize_dynamic_setting_args",
            Value::Array(args.clone()),
            &[text(id)],
        );
        let eff_args = match filtered_args {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        };
        let cls = apply_filters(
            ctx,
            "customize_dynamic_setting_class",
            text("WP_Customize_Setting"),
            &[text(id), Value::Array(eff_args.clone())],
        );
        let mut rec = eff_args;
        put(&mut rec, "id", text(id));
        put(&mut rec, "class", cls);
        self.settings.insert(id.to_string(), rec.clone());
        rec
    }

    /// `WP_Customize_Manager::add_dynamic_settings( $setting_ids )`.
    pub fn add_dynamic_settings(&mut self, ctx: &mut Ctx, setting_ids: &[String]) -> Vec<String> {
        let mut added = Vec::new();
        for sid in setting_ids {
            if self.get_setting(sid).is_some() {
                continue;
            }
            let setting_args = apply_filters(
                ctx,
                "customize_dynamic_setting_args",
                Value::Bool(false),
                &[text(sid)],
            );
            let Value::Array(args_arr) = setting_args else {
                continue;
            };
            let cls = apply_filters(
                ctx,
                "customize_dynamic_setting_class",
                text("WP_Customize_Setting"),
                &[text(sid), Value::Array(args_arr.clone())],
            );
            let mut rec = args_arr;
            put(&mut rec, "id", text(sid));
            put(&mut rec, "class", cls);
            self.settings.insert(sid.clone(), rec);
            added.push(sid.clone());
        }
        added
    }

    /// `WP_Customize_Manager::register_dynamic_settings()`.
    pub fn register_dynamic_settings(&mut self, ctx: &mut Ctx) -> Vec<String> {
        let ids: Vec<String> = self.post_values.keys().cloned().collect();
        self.add_dynamic_settings(ctx, &ids)
    }

    /// `WP_Customize_Manager::get_setting( $id )`.
    pub fn get_setting(&self, id: &str) -> Option<&PhpArray> {
        self.settings.get(id)
    }

    /// `WP_Customize_Manager::remove_setting( $id )`.
    pub fn remove_setting(&mut self, id: &str) {
        self.settings.remove(id);
    }

    /// `WP_Customize_Manager::settings()`.
    pub fn settings(&self) -> &HashMap<String, PhpArray> {
        &self.settings
    }

    /// `WP_Customize_Manager::add_panel( $id, $args )`.
    pub fn add_panel(&mut self, id: &str, args: &PhpArray) -> PhpArray {
        let mut rec = args.clone();
        put(&mut rec, "id", text(id));
        self.panels.insert(id.to_string(), rec.clone());
        rec
    }

    /// `WP_Customize_Manager::get_panel( $id )`.
    pub fn get_panel(&self, id: &str) -> Option<&PhpArray> {
        self.panels.get(id)
    }

    /// `WP_Customize_Manager::remove_panel( $id )`.
    pub fn remove_panel(&mut self, id: &str) {
        self.panels.remove(id);
    }

    /// `WP_Customize_Manager::panels()`.
    pub fn panels(&self) -> &HashMap<String, PhpArray> {
        &self.panels
    }

    /// `WP_Customize_Manager::register_panel_type( $panel )`.
    pub fn register_panel_type(&mut self, panel: &str) {
        self.registered_panel_types.push(panel.to_string());
    }

    /// `WP_Customize_Manager::add_section( $id, $args )`.
    pub fn add_section(&mut self, id: &str, args: &PhpArray) -> PhpArray {
        let mut rec = args.clone();
        put(&mut rec, "id", text(id));
        self.sections.insert(id.to_string(), rec.clone());
        rec
    }

    /// `WP_Customize_Manager::get_section( $id )`.
    pub fn get_section(&self, id: &str) -> Option<&PhpArray> {
        self.sections.get(id)
    }

    /// `WP_Customize_Manager::remove_section( $id )`.
    pub fn remove_section(&mut self, id: &str) {
        self.sections.remove(id);
    }

    /// `WP_Customize_Manager::sections()`.
    pub fn sections(&self) -> &HashMap<String, PhpArray> {
        &self.sections
    }

    /// `WP_Customize_Manager::register_section_type( $section )`.
    pub fn register_section_type(&mut self, section: &str) {
        self.registered_section_types.push(section.to_string());
    }

    /// `WP_Customize_Manager::add_control( $id, $args )`.
    pub fn add_control(&mut self, id: &str, args: &PhpArray) -> PhpArray {
        let mut rec = args.clone();
        put(&mut rec, "id", text(id));
        self.controls.insert(id.to_string(), rec.clone());
        rec
    }

    /// `WP_Customize_Manager::get_control( $id )`.
    pub fn get_control(&self, id: &str) -> Option<&PhpArray> {
        self.controls.get(id)
    }

    /// `WP_Customize_Manager::remove_control( $id )`.
    pub fn remove_control(&mut self, id: &str) {
        self.controls.remove(id);
    }

    /// `WP_Customize_Manager::controls()`.
    pub fn controls(&self) -> &HashMap<String, PhpArray> {
        &self.controls
    }

    /// `WP_Customize_Manager::containers()`.
    pub fn containers(&self) -> &HashMap<String, PhpArray> {
        &self.containers
    }

    /// `WP_Customize_Manager::register_control_type( $control )`.
    pub fn register_control_type(&mut self, control: &str) {
        self.registered_control_types.push(control.to_string());
    }

    /// `WP_Customize_Manager::unsanitized_post_values( $args )`.
    pub fn unsanitized_post_values(&self, exclude_post_data: bool) -> PhpArray {
        let mut out = PhpArray::new();
        if !exclude_post_data {
            for (k, v) in &self.post_values {
                put(&mut out, k, v.clone());
            }
        }
        out
    }

    /// `WP_Customize_Manager::set_post_value( $setting_id, $value )`.
    pub fn set_post_value(&mut self, ctx: &mut Ctx, setting_id: &str, value: Value) {
        self.post_values
            .insert(setting_id.to_string(), value.clone());
        let mgr = self.to_php_object();
        do_action(
            ctx,
            &format!("customize_post_value_set_{setting_id}"),
            &[value.clone(), mgr.clone()],
        );
        do_action(
            ctx,
            "customize_post_value_set",
            &[text(setting_id), value, mgr],
        );
    }

    /// `WP_Customize_Manager::post_value( $setting, $default_value )`.
    pub fn post_value(&self, ctx: &mut Ctx, setting_id: &str, default_value: Value) -> Value {
        let Some(val) = self.post_values.get(setting_id).cloned() else {
            return default_value;
        };
        let mut empty_err_props = PhpArray::new();
        put(
            &mut empty_err_props,
            "errors",
            Value::Array(PhpArray::new()),
        );
        put(
            &mut empty_err_props,
            "error_data",
            Value::Array(PhpArray::new()),
        );
        let err_obj = Value::Object {
            class: "WP_Error".into(),
            properties: empty_err_props,
        };
        let valid = apply_filters(
            ctx,
            &format!("customize_validate_{setting_id}"),
            err_obj,
            std::slice::from_ref(&val),
        );
        if let Value::Object { class, properties } = &valid
            && class == "WP_Error"
            && let Some(Value::Array(errs)) = properties.get_bytes(b"errors")
            && errs.iter().next().is_some()
        {
            return default_value;
        }
        val
    }

    /// `WP_Customize_Manager::prepare_setting_validity_for_js( $validity )`.
    pub fn prepare_setting_validity_for_js(validity: &Value) -> Value {
        if let Value::Object { class, properties } = validity
            && class == "WP_Error"
        {
            let mut notification = PhpArray::new();
            let err_data = properties.get_bytes(b"error_data");
            if let Some(Value::Array(errs)) = properties.get_bytes(b"errors") {
                for (code_key, msgs_val) in errs.iter() {
                    let code_str = match code_key {
                        Key::String(b) => lossy(b),
                        Key::Int(i) => i.to_string(),
                    };
                    let msg = match msgs_val {
                        Value::Array(arr) => arr
                            .iter()
                            .map(|(_, v)| lossy(&v.to_string_bytes()))
                            .collect::<Vec<_>>()
                            .join(" "),
                        other => lossy(&other.to_string_bytes()),
                    };
                    let data = match err_data {
                        Some(Value::Array(ed)) => ed.get(code_key).cloned().unwrap_or(Value::Null),
                        _ => Value::Null,
                    };
                    let mut entry = PhpArray::new();
                    put(&mut entry, "message", text(&msg));
                    put(&mut entry, "data", data);
                    put(&mut notification, &code_str, Value::Array(entry));
                }
            }
            return Value::Array(notification);
        }
        Value::Bool(true)
    }

    /// `WP_Customize_Manager::add_state_query_params( $url )`.
    pub fn add_state_query_params(&self, url: &str, allowed_prefix: &str) -> String {
        if !url.starts_with(allowed_prefix) {
            return url.to_string();
        }
        let mut params = vec![format!("customize_changeset_uuid={}", self.changeset_uuid)];
        if !self.is_theme_active {
            params.push(format!("customize_theme={}", self.theme_stylesheet));
        }
        if let Some(ch) = &self.messenger_channel
            && !ch.is_empty()
        {
            params.push(format!("customize_messenger_channel={ch}"));
        }
        let sep = if url.contains('?') { '&' } else { '?' };
        format!("{url}{sep}{}", params.join("&"))
    }

    /// `WP_Customize_Manager::set_preview_url( $preview_url )`.
    pub fn set_preview_url(&mut self, preview_url: &str) {
        self.preview_url = preview_url.to_string();
    }

    /// `WP_Customize_Manager::set_return_url( $return_url )`.
    pub fn set_return_url(&mut self, return_url: &str) {
        self.return_url = return_url.to_string();
    }

    /// `WP_Customize_Manager::is_ios()`.
    pub fn is_ios(user_agent: &str) -> bool {
        let is_mobile = user_agent.contains("Mobile")
            || user_agent.contains("iPad")
            || user_agent.contains("iPhone")
            || user_agent.contains("iPod");
        is_mobile
            && (user_agent.contains("iPad")
                || user_agent.contains("iPod")
                || user_agent.contains("iPhone"))
    }

    /// `WP_Customize_Manager::_filter_revision_post_has_changed( $post_has_changed, $latest_revision, $post )`.
    pub fn filter_revision_post_has_changed(
        &self,
        post_has_changed: bool,
        post_type: &str,
    ) -> Value {
        if post_type == "customize_changeset" {
            self.store_changeset_revision
                .map_or(Value::Null, Value::Bool)
        } else {
            Value::Bool(post_has_changed)
        }
    }

    /// `WP_Customize_Manager::preserve_insert_changeset_post_content( $data, $postarr, $unsanitized_postarr )`.
    pub fn preserve_insert_changeset_post_content(
        data: &PhpArray,
        unsanitized_postarr: &PhpArray,
        parent_post_type: Option<&str>,
    ) -> PhpArray {
        let mut out = data.clone();
        let pt = data
            .get_bytes(b"post_type")
            .map(|v| lossy(&v.to_string_bytes()))
            .unwrap_or_default();
        let has_unsan = unsanitized_postarr.get_bytes(b"post_content").is_some();
        let is_changeset = pt == "customize_changeset" && has_unsan;
        let is_rev = pt == "revision" && parent_post_type == Some("customize_changeset");
        if (is_changeset || is_rev)
            && let Some(content) = unsanitized_postarr.get_bytes(b"post_content")
        {
            put(&mut out, "post_content", content.clone());
        }
        out
    }

    /// `WP_Customize_Manager::add_customize_screen_to_heartbeat_settings( $settings )`.
    pub fn add_customize_screen_to_heartbeat_settings(
        settings: &PhpArray,
        pagenow: &str,
    ) -> PhpArray {
        let mut out = settings.clone();
        if pagenow == "customize.php" {
            put(&mut out, "screenId", text("customize"));
        }
        out
    }

    /// `WP_Customize_Manager::check_changeset_lock_with_heartbeat( $response, $data, $screen_id )`.
    pub fn check_changeset_lock_with_heartbeat(
        response: &PhpArray,
        data: &PhpArray,
        screen_id: &str,
        lock_user_data: Option<PhpArray>,
    ) -> PhpArray {
        let mut out = response.clone();
        if data.get_bytes(b"check_changeset_lock").is_some()
            && screen_id == "customize"
            && let Some(lu) = lock_user_data
        {
            put(&mut out, "customize_changeset_lock_user", Value::Array(lu));
        }
        out
    }

    /// `WP_Customize_Manager::export_header_video_settings( $response, $selective_refresh, $partials )`.
    pub fn export_header_video_settings(
        response: &PhpArray,
        partials: &PhpArray,
        header_video_settings: PhpArray,
    ) -> PhpArray {
        let mut out = response.clone();
        if partials.get_bytes(b"custom_header").is_some() {
            put(
                &mut out,
                "custom_header_settings",
                Value::Array(header_video_settings),
            );
        }
        out
    }

    /// `WP_Customize_Manager::_validate_header_video( $validity, $value )`.
    pub fn validate_header_video(file_path: Option<&str>, file_size: u64) -> Vec<&'static str> {
        let mut codes = Vec::new();
        if let Some(path) = file_path {
            if file_size > 8 * 1024 * 1024 {
                codes.push("size_too_large");
            }
            if !path.ends_with(".mp4") && !path.ends_with(".mov") {
                codes.push("invalid_file_type");
            }
        }
        codes
    }

    /// `WP_Customize_Manager::trash_changeset_post( $post )` hook sequence.
    pub fn trash_changeset_post_hooks(
        ctx: &mut Ctx,
        post_id: i64,
        post_type: &str,
        previous_status: &str,
    ) -> Value {
        let mut props = PhpArray::new();
        put(&mut props, "ID", Value::Int(post_id));
        put(&mut props, "post_type", text(post_type));
        put(&mut props, "post_status", text(previous_status));
        let post_obj = Value::Object {
            class: "WP_Post".into(),
            properties: props,
        };
        let check = apply_filters(
            ctx,
            "pre_trash_post",
            Value::Null,
            &[post_obj.clone(), text(previous_status)],
        );
        if !matches!(check, Value::Null) {
            return check;
        }
        do_action(
            ctx,
            "wp_trash_post",
            &[Value::Int(post_id), text(previous_status)],
        );
        do_action(
            ctx,
            &format!("edit_post_{post_type}"),
            &[Value::Int(post_id), post_obj.clone()],
        );
        do_action(ctx, "edit_post", &[Value::Int(post_id), post_obj.clone()]);
        do_action(
            ctx,
            &format!("save_post_{post_type}"),
            &[Value::Int(post_id), post_obj.clone(), Value::Bool(true)],
        );
        do_action(
            ctx,
            "save_post",
            &[Value::Int(post_id), post_obj.clone(), Value::Bool(true)],
        );
        do_action(
            ctx,
            "wp_insert_post",
            &[Value::Int(post_id), post_obj.clone(), Value::Bool(true)],
        );
        do_action(
            ctx,
            "trashed_post",
            &[Value::Int(post_id), text(previous_status)],
        );
        post_obj
    }

    /// `WP_Customize_Manager::start_previewing_theme()` / `stop_previewing_theme()`.
    pub fn start_previewing_theme(&mut self) {
        self.previewing_theme = true;
    }
    pub fn stop_previewing_theme(&mut self) {
        self.previewing_theme = false;
    }

    /// `WP_Customize_Manager::theme()`, `current_theme()`, `get_stylesheet_root()`, `get_template_root()`.
    pub fn theme_stylesheet(&self) -> &str {
        &self.theme_stylesheet
    }
    pub fn current_theme(&self) -> &str {
        &self.theme_stylesheet
    }
    pub fn get_stylesheet_root(&self) -> &'static str {
        "/themes"
    }
    pub fn get_template_root(&self) -> &'static str {
        "/themes"
    }

    /// Lifecycle & helper stubs for remaining manager methods:
    /// `setup_theme`, `after_setup_theme`, `wp_loaded`, `establish_loaded_changeset`,
    /// `get_changeset_posts`, `get_changeset_post_data`, `dismiss_user_auto_draft_changesets`,
    /// `refresh_changeset_lock`, `grant_edit_post_capability_for_changeset`,
    /// `handle_load_themes_request`, `import_theme_starter_content`,
    /// `prepare_starter_content_attachments`, `_save_starter_content_changeset`,
    /// `update_stashed_theme_mod_settings`, `_render_custom_logo_partial`,
    /// `customize_preview_override_404_status`, `wp_die`, `wp_die_handler`.
    pub fn customize_preview_override_404_status() {}
    pub fn render_custom_logo_partial() -> &'static str {
        ""
    }
}
