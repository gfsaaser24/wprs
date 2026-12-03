//! Direct ports of:
//! - `wp-includes/customize/class-wp-customize-selective-refresh.php` (`WP_Customize_Selective_Refresh`)
//! - `wp-includes/customize/class-wp-customize-partial.php` (`WP_Customize_Partial`)

#![allow(dead_code)]

use crate::Ctx;
use std::collections::HashMap;
use std::sync::Arc;
use wprs_hooks::{Callback, apply_filters};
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

pub type PartialRenderFn = Arc<dyn Fn(&WpCustomizePartial, &Value) -> Value + Send + Sync>;

/// `wp-includes/customize/class-wp-customize-partial.php` (`WP_Customize_Partial`).
#[derive(Clone)]
pub struct WpCustomizePartial {
    pub id: String,
    pub id_data_base: String,
    pub id_data_keys: Vec<String>,
    pub partial_type: String,
    pub selector: Option<String>,
    pub settings: Vec<String>,
    pub primary_setting: Option<String>,
    pub capability: Option<String>,
    pub container_inclusive: bool,
    pub fallback_refresh: bool,
    pub render_fn: Option<PartialRenderFn>,
}

impl std::fmt::Debug for WpCustomizePartial {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WpCustomizePartial")
            .field("id", &self.id)
            .field("type", &self.partial_type)
            .field("selector", &self.selector)
            .field("settings", &self.settings)
            .finish()
    }
}

impl WpCustomizePartial {
    /// `WP_Customize_Partial::__construct( $component, $id, $args )`.
    pub fn new(id: &str, args: &PhpArray) -> Self {
        let stripped = id.replace(']', "");
        let mut parts: Vec<String> = stripped.split('[').map(ToString::to_string).collect();
        let base = if parts.is_empty() {
            String::new()
        } else {
            parts.remove(0)
        };

        let partial_type = args
            .get_bytes(b"type")
            .map(|v| lossy(&v.to_string_bytes()))
            .unwrap_or_else(|| "default".to_string());
        let selector = args
            .get_bytes(b"selector")
            .map(|v| lossy(&v.to_string_bytes()));
        let capability = args
            .get_bytes(b"capability")
            .map(|v| lossy(&v.to_string_bytes()));
        let container_inclusive = args
            .get_bytes(b"container_inclusive")
            .is_some_and(Value::to_bool);
        let fallback_refresh = args
            .get_bytes(b"fallback_refresh")
            .is_none_or(Value::to_bool);

        let settings = match args.get_bytes(b"settings") {
            None => vec![id.to_string()],
            Some(Value::String(b)) => vec![lossy(b)],
            Some(Value::Array(a)) => a.iter().map(|(_, v)| lossy(&v.to_string_bytes())).collect(),
            Some(other) => vec![lossy(&other.to_string_bytes())],
        };

        let primary_setting = args
            .get_bytes(b"primary_setting")
            .map(|v| lossy(&v.to_string_bytes()))
            .filter(|s| !s.is_empty())
            .or_else(|| settings.first().cloned());

        Self {
            id: id.to_string(),
            id_data_base: base,
            id_data_keys: parts,
            partial_type,
            selector,
            settings,
            primary_setting,
            capability,
            container_inclusive,
            fallback_refresh,
            render_fn: None,
        }
    }

    /// `WP_Customize_Partial::id_data()`.
    pub fn id_data(&self) -> PhpArray {
        let mut keys_arr = PhpArray::new();
        for (i, k) in self.id_data_keys.iter().enumerate() {
            keys_arr.insert(Key::Int(i as i64), text(k));
        }
        let mut out = PhpArray::new();
        put(&mut out, "keys", Value::Array(keys_arr));
        put(&mut out, "base", text(&self.id_data_base));
        out
    }

    /// `WP_Customize_Partial::render_callback( $partial, $context )`.
    pub fn render_callback(&self, _context: &Value) -> Value {
        Value::Bool(false)
    }

    /// `WP_Customize_Partial::render( $container_context )`.
    pub fn render(&self, ctx: &mut Ctx, container_context: &Value) -> Value {
        let rendered = if let Some(cb) = &self.render_fn {
            cb(self, container_context)
        } else {
            self.render_callback(container_context)
        };

        let partial_obj = self.to_php_object();
        let rendered = apply_filters(
            ctx,
            "customize_partial_render",
            rendered,
            &[partial_obj.clone(), container_context.clone()],
        );
        apply_filters(
            ctx,
            &format!("customize_partial_render_{}", self.id),
            rendered,
            &[partial_obj, container_context.clone()],
        )
    }

    /// `WP_Customize_Partial::json()`.
    pub fn json(&self) -> PhpArray {
        let mut settings_arr = PhpArray::new();
        for (i, s) in self.settings.iter().enumerate() {
            settings_arr.insert(Key::Int(i as i64), text(s));
        }
        let mut out = PhpArray::new();
        put(&mut out, "settings", Value::Array(settings_arr));
        put(
            &mut out,
            "primarySetting",
            self.primary_setting
                .as_deref()
                .map_or(Value::Bool(false), text),
        );
        put(
            &mut out,
            "selector",
            self.selector.as_deref().map_or(Value::Null, text),
        );
        put(&mut out, "type", text(&self.partial_type));
        put(
            &mut out,
            "fallbackRefresh",
            Value::Bool(self.fallback_refresh),
        );
        put(
            &mut out,
            "containerInclusive",
            Value::Bool(self.container_inclusive),
        );
        out
    }

    /// `WP_Customize_Partial::check_capabilities()`.
    pub fn check_capabilities<F, G>(&self, current_user_can: F, setting_can: G) -> bool
    where
        F: Fn(&str) -> bool,
        G: Fn(&str) -> bool,
    {
        if let Some(cap) = &self.capability
            && !cap.is_empty()
            && !current_user_can(cap)
        {
            return false;
        }
        for sid in &self.settings {
            if !setting_can(sid) {
                return false;
            }
        }
        true
    }

    fn to_php_object(&self) -> Value {
        let mut props = PhpArray::new();
        put(&mut props, "id", text(&self.id));
        put(&mut props, "type", text(&self.partial_type));
        Value::Object {
            class: "WP_Customize_Partial".into(),
            properties: props,
        }
    }
}

/// `wp-includes/customize/class-wp-customize-selective-refresh.php` (`WP_Customize_Selective_Refresh`).
#[derive(Clone, Debug, Default)]
pub struct WpCustomizeSelectiveRefresh {
    pub partials: HashMap<String, WpCustomizePartial>,
    pub partial_order: Vec<String>,
    pub triggered_errors: Vec<PhpArray>,
    pub current_partial_id: Option<String>,
    pub preview_script_enqueued: bool,
}

impl WpCustomizeSelectiveRefresh {
    pub const RENDER_QUERY_VAR: &'static str = "wp_customize_render_partials";

    /// `WP_Customize_Selective_Refresh::__construct( $manager )`.
    pub fn new(ctx: &mut Ctx) -> Self {
        ctx.hooks.add(
            "customize_preview_init",
            "WP_Customize_Selective_Refresh::init_preview",
            10,
            Callback {
                accepted_args: 1,
                function: Arc::new(|_, args| args.first().cloned().unwrap_or(Value::Null)),
            },
        );
        Self::default()
    }

    /// `WP_Customize_Selective_Refresh::partials()`.
    pub fn partials(&self) -> Vec<&WpCustomizePartial> {
        self.partial_order
            .iter()
            .filter_map(|id| self.partials.get(id))
            .collect()
    }

    /// `WP_Customize_Selective_Refresh::add_partial( $id, $args )`.
    pub fn add_partial(&mut self, ctx: &mut Ctx, id: &str, args: &PhpArray) -> WpCustomizePartial {
        let filtered_args = apply_filters(
            ctx,
            "customize_dynamic_partial_args",
            Value::Array(args.clone()),
            &[text(id)],
        );
        let effective_args = match filtered_args {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        };
        let _class = apply_filters(
            ctx,
            "customize_dynamic_partial_class",
            text("WP_Customize_Partial"),
            &[text(id), Value::Array(effective_args.clone())],
        );
        let partial = WpCustomizePartial::new(id, &effective_args);
        if !self.partials.contains_key(id) {
            self.partial_order.push(id.to_string());
        }
        self.partials.insert(id.to_string(), partial.clone());
        partial
    }

    /// `WP_Customize_Selective_Refresh::get_partial( $id )`.
    pub fn get_partial(&self, id: &str) -> Option<&WpCustomizePartial> {
        self.partials.get(id)
    }

    /// `WP_Customize_Selective_Refresh::remove_partial( $id )`.
    pub fn remove_partial(&mut self, id: &str) {
        self.partials.remove(id);
        self.partial_order.retain(|x| x != id);
    }

    /// `WP_Customize_Selective_Refresh::init_preview()`.
    pub fn init_preview(&self, ctx: &mut Ctx) {
        let noop = Callback {
            accepted_args: 1,
            function: Arc::new(|_, args| args.first().cloned().unwrap_or(Value::Null)),
        };
        ctx.hooks.add(
            "template_redirect",
            "WP_Customize_Selective_Refresh::handle_render_partials_request",
            10,
            noop.clone(),
        );
        ctx.hooks.add(
            "wp_enqueue_scripts",
            "WP_Customize_Selective_Refresh::enqueue_preview_scripts",
            10,
            noop,
        );
    }

    /// `WP_Customize_Selective_Refresh::enqueue_preview_scripts()`.
    pub fn enqueue_preview_scripts(&mut self, ctx: &mut Ctx) {
        self.preview_script_enqueued = true;
        ctx.hooks.add(
            "wp_footer",
            "WP_Customize_Selective_Refresh::export_preview_data",
            1000,
            Callback {
                accepted_args: 1,
                function: Arc::new(|_, args| args.first().cloned().unwrap_or(Value::Null)),
            },
        );
    }

    /// `WP_Customize_Selective_Refresh::add_dynamic_partials( $partial_ids )`.
    pub fn add_dynamic_partials(
        &mut self,
        ctx: &mut Ctx,
        partial_ids: &[String],
    ) -> Vec<WpCustomizePartial> {
        let mut added = Vec::new();
        for pid in partial_ids {
            if self.get_partial(pid).is_some() {
                continue;
            }
            let partial_args = apply_filters(
                ctx,
                "customize_dynamic_partial_args",
                Value::Bool(false),
                &[text(pid)],
            );
            let Value::Array(args_arr) = partial_args else {
                continue;
            };
            let _class = apply_filters(
                ctx,
                "customize_dynamic_partial_class",
                text("WP_Customize_Partial"),
                &[text(pid), Value::Array(args_arr.clone())],
            );
            let partial = WpCustomizePartial::new(pid, &args_arr);
            if !self.partials.contains_key(pid) {
                self.partial_order.push(pid.clone());
            }
            self.partials.insert(pid.clone(), partial.clone());
            added.push(partial);
        }
        added
    }

    /// `WP_Customize_Selective_Refresh::handle_error( $errno, $errstr, $errfile, $errline )`.
    pub fn handle_error(
        &mut self,
        errno: i64,
        errstr: &str,
        errfile: Option<&str>,
        errline: Option<i64>,
    ) -> bool {
        let mut err = PhpArray::new();
        put(
            &mut err,
            "partial",
            self.current_partial_id.as_deref().map_or(Value::Null, text),
        );
        put(&mut err, "error_number", Value::Int(errno));
        put(&mut err, "error_string", text(errstr));
        put(&mut err, "error_file", errfile.map_or(Value::Null, text));
        put(
            &mut err,
            "error_line",
            errline.map_or(Value::Null, Value::Int),
        );
        self.triggered_errors.push(err);
        true
    }
}
