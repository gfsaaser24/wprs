//! Port of `wp-includes/customize/class-wp-customize-partial.php` and
//! `wp-includes/customize/class-wp-customize-selective-refresh.php`.

use std::collections::BTreeMap;
use wprs_hooks::{HookContext, apply_filters, do_action};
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

/// Split multidimensional Customizer ID `"base[k1][k2]"` into `(base, keys)`,
/// matching `preg_split( '/\[/', str_replace( ']', '', $id ) )`.
pub fn parse_id_data(id: &str) -> (String, Vec<String>) {
    let stripped = id.replace(']', "");
    let mut parts = stripped.split('[').map(str::to_owned);
    let base = parts.next().unwrap_or_default();
    let keys: Vec<String> = parts.collect();
    (base, keys)
}

/// `WP_Customize_Partial` (`wp-includes/customize/class-wp-customize-partial.php`).
#[derive(Debug, Clone)]
pub struct CustomizePartial {
    pub id: String,
    pub id_base: String,
    pub id_keys: Vec<String>,
    pub kind: String,
    pub selector: Option<String>,
    pub settings: Vec<String>,
    pub primary_setting: Option<String>,
    pub capability: Option<String>,
    pub render_callback: Option<String>,
    pub container_inclusive: bool,
    pub fallback_refresh: bool,
}

impl CustomizePartial {
    /// `WP_Customize_Partial::__construct( $component, $id, $args = array() )`.
    pub fn new(id: &str, args: &PhpArray) -> Self {
        let (id_base, id_keys) = parse_id_data(id);
        let get_str = |name: &str| {
            args.get(&key(name))
                .filter(|v| !matches!(v, Value::Null))
                .map(php_str)
        };
        let kind = get_str("type").unwrap_or_else(|| "default".to_owned());
        let selector = get_str("selector");
        let capability = get_str("capability");
        let render_callback = get_str("render_callback").filter(|s| !s.is_empty());
        let container_inclusive = args
            .get(&key("container_inclusive"))
            .is_some_and(Value::to_bool);
        let fallback_refresh = args
            .get(&key("fallback_refresh"))
            .is_none_or(Value::to_bool);

        let settings: Vec<String> = match args.get(&key("settings")) {
            None | Some(Value::Null) => vec![id.to_owned()],
            Some(Value::String(s)) => vec![String::from_utf8_lossy(s).into_owned()],
            Some(Value::Array(arr)) => arr.iter().map(|(_, v)| php_str(v)).collect(),
            Some(other) => vec![php_str(other)],
        };

        let primary_setting = match get_str("primary_setting") {
            Some(s) if !s.is_empty() && s != "0" => Some(s),
            _ => settings.first().cloned(),
        };

        Self {
            id: id.to_owned(),
            id_base,
            id_keys,
            kind,
            selector,
            settings,
            primary_setting,
            capability,
            render_callback,
            container_inclusive,
            fallback_refresh,
        }
    }

    /// `WP_Customize_Partial::id_data()`.
    pub fn id_data(&self) -> Value {
        let mut keys_arr = PhpArray::new();
        for (i, k) in self.id_keys.iter().enumerate() {
            keys_arr.insert(Key::Int(i as i64), text(k));
        }
        let mut out = PhpArray::new();
        out.insert(key("keys"), Value::Array(keys_arr));
        out.insert(key("base"), text(&self.id_base));
        Value::Array(out)
    }

    /// `WP_Customize_Partial::render_callback( $partial, $context = array() )`.
    pub fn default_render_callback(&self, _context: &Value) -> Value {
        Value::Bool(false)
    }

    /// `WP_Customize_Partial::render( $container_context = array() )`.
    pub fn render<C, F>(&self, ctx: &mut C, container_context: &Value, mut invoke: F) -> Value
    where
        C: HookContext,
        F: FnMut(&str, &Self, &Value) -> Value,
    {
        let mut rendered = match &self.render_callback {
            Some(cb) => invoke(cb, self, container_context),
            None => self.default_render_callback(container_context),
        };
        let partial_val = self.to_php_object();
        rendered = apply_filters(
            ctx,
            "customize_partial_render",
            rendered,
            &[partial_val.clone(), container_context.clone()],
        );
        let dyn_hook = format!("customize_partial_render_{}", self.id);
        apply_filters(
            ctx,
            &dyn_hook,
            rendered,
            &[partial_val, container_context.clone()],
        )
    }

    /// `WP_Customize_Partial::json()`.
    pub fn json(&self) -> Value {
        let mut settings_arr = PhpArray::new();
        for (i, s) in self.settings.iter().enumerate() {
            settings_arr.insert(Key::Int(i as i64), text(s));
        }
        let mut out = PhpArray::new();
        out.insert(key("settings"), Value::Array(settings_arr));
        out.insert(
            key("primarySetting"),
            self.primary_setting
                .as_deref()
                .map(text)
                .unwrap_or(Value::Bool(false)),
        );
        out.insert(
            key("selector"),
            self.selector.as_deref().map(text).unwrap_or(Value::Null),
        );
        out.insert(key("type"), text(&self.kind));
        out.insert(key("fallbackRefresh"), Value::Bool(self.fallback_refresh));
        out.insert(
            key("containerInclusive"),
            Value::Bool(self.container_inclusive),
        );
        Value::Array(out)
    }

    /// `WP_Customize_Partial::check_capabilities()`.
    pub fn check_capabilities<F, G>(&self, can_cap: F, setting_allowed: G) -> bool
    where
        F: Fn(&str) -> bool,
        G: Fn(&str) -> bool,
    {
        if let Some(cap) = &self.capability
            && !cap.is_empty()
            && cap != "0"
            && !can_cap(cap)
        {
            return false;
        }
        for setting_id in &self.settings {
            if !setting_allowed(setting_id) {
                return false;
            }
        }
        true
    }

    fn to_php_object(&self) -> Value {
        let mut props = PhpArray::new();
        props.insert(key("id"), text(&self.id));
        props.insert(key("type"), text(&self.kind));
        Value::Object {
            class: "WP_Customize_Partial".to_owned(),
            properties: props,
        }
    }
}

/// Recorded error entry from `WP_Customize_Selective_Refresh::handle_error()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggeredError {
    pub partial: Option<String>,
    pub error_number: i64,
    pub error_string: String,
    pub error_file: Option<String>,
    pub error_line: Option<i64>,
}

/// `WP_Customize_Selective_Refresh`
/// (`wp-includes/customize/class-wp-customize-selective-refresh.php`).
#[derive(Debug, Clone, Default)]
pub struct CustomizeSelectiveRefresh {
    pub partials: BTreeMap<String, CustomizePartial>,
    pub partial_order: Vec<String>,
    pub triggered_errors: Vec<TriggeredError>,
    pub current_partial_id: Option<String>,
    pub preview_initialized: bool,
    pub scripts_enqueued: Vec<String>,
    pub registered_actions: Vec<(String, String, i64)>,
}

impl CustomizeSelectiveRefresh {
    pub const RENDER_QUERY_VAR: &'static str = "wp_customize_render_partials";

    /// `WP_Customize_Selective_Refresh::__construct( $manager )`.
    pub fn new() -> Self {
        let mut s = Self::default();
        s.registered_actions.push((
            "customize_preview_init".to_owned(),
            "init_preview".to_owned(),
            10,
        ));
        s
    }

    /// `WP_Customize_Selective_Refresh::partials()`.
    pub fn partials(&self) -> Vec<&CustomizePartial> {
        self.partial_order
            .iter()
            .filter_map(|id| self.partials.get(id))
            .collect()
    }

    /// `WP_Customize_Selective_Refresh::add_partial( $id, $args = array() )`.
    pub fn add_partial<C: HookContext>(
        &mut self,
        ctx: &mut C,
        id: &str,
        args: &PhpArray,
    ) -> CustomizePartial {
        let filtered_args = apply_filters(
            ctx,
            "customize_dynamic_partial_args",
            Value::Array(args.clone()),
            &[text(id)],
        );
        let resolved_args = match filtered_args {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        };
        let _class = apply_filters(
            ctx,
            "customize_dynamic_partial_class",
            text("WP_Customize_Partial"),
            &[text(id), Value::Array(resolved_args.clone())],
        );
        let partial = CustomizePartial::new(id, &resolved_args);
        if !self.partials.contains_key(&partial.id) {
            self.partial_order.push(partial.id.clone());
        }
        self.partials.insert(partial.id.clone(), partial.clone());
        partial
    }

    /// `WP_Customize_Selective_Refresh::get_partial( $id )`.
    pub fn get_partial(&self, id: &str) -> Option<&CustomizePartial> {
        self.partials.get(id)
    }

    /// `WP_Customize_Selective_Refresh::remove_partial( $id )`.
    pub fn remove_partial(&mut self, id: &str) {
        self.partials.remove(id);
        self.partial_order.retain(|x| x != id);
    }

    /// `WP_Customize_Selective_Refresh::add_dynamic_partials( $partial_ids )`.
    pub fn add_dynamic_partials<C: HookContext>(
        &mut self,
        ctx: &mut C,
        partial_ids: &[String],
    ) -> Vec<CustomizePartial> {
        let mut added = Vec::new();
        for partial_id in partial_ids {
            if self.get_partial(partial_id).is_some() {
                continue;
            }
            let partial_args = apply_filters(
                ctx,
                "customize_dynamic_partial_args",
                Value::Bool(false),
                &[text(partial_id)],
            );
            if partial_args == Value::Bool(false) {
                continue;
            }
            let resolved_args = match partial_args {
                Value::Array(a) => a,
                _ => PhpArray::new(),
            };
            let _class = apply_filters(
                ctx,
                "customize_dynamic_partial_class",
                text("WP_Customize_Partial"),
                &[text(partial_id), Value::Array(resolved_args.clone())],
            );
            let partial = CustomizePartial::new(partial_id, &resolved_args);
            if !self.partials.contains_key(&partial.id) {
                self.partial_order.push(partial.id.clone());
            }
            self.partials.insert(partial.id.clone(), partial.clone());
            added.push(partial);
        }
        added
    }

    /// `WP_Customize_Selective_Refresh::init_preview()`.
    pub fn init_preview<C: HookContext>(&mut self, ctx: &mut C) {
        self.preview_initialized = true;
        self.registered_actions.push((
            "template_redirect".to_owned(),
            "handle_render_partials_request".to_owned(),
            10,
        ));
        self.registered_actions.push((
            "wp_enqueue_scripts".to_owned(),
            "enqueue_preview_scripts".to_owned(),
            10,
        ));
        do_action(ctx, "customize_selective_refresh_init_preview", &[]);
    }

    /// `WP_Customize_Selective_Refresh::enqueue_preview_scripts()`.
    pub fn enqueue_preview_scripts(&mut self) {
        if !self
            .scripts_enqueued
            .iter()
            .any(|s| s == "customize-selective-refresh")
        {
            self.scripts_enqueued
                .push("customize-selective-refresh".to_owned());
        }
        self.registered_actions.push((
            "wp_footer".to_owned(),
            "export_preview_data".to_owned(),
            1000,
        ));
    }

    /// `WP_Customize_Selective_Refresh::handle_error( $errno, $errstr, $errfile = null, $errline = null )`.
    pub fn handle_error(
        &mut self,
        errno: i64,
        errstr: &str,
        errfile: Option<&str>,
        errline: Option<i64>,
    ) -> bool {
        self.triggered_errors.push(TriggeredError {
            partial: self.current_partial_id.clone(),
            error_number: errno,
            error_string: errstr.to_owned(),
            error_file: errfile.map(str::to_owned),
            error_line: errline,
        });
        true
    }
}
