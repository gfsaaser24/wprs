//! Direct ports of:
//! - `wp-includes/class-wp-customize-setting.php` (multidimensional aggregation + dynamic hooks)
//! - `wp-includes/customize/class-wp-customize-filter-setting.php` (`WP_Customize_Filter_Setting::update`)
//! - `wp-includes/customize/class-wp-customize-custom-css-setting.php` (`customize_value_{$id_base}`)
//! - `wp-includes/class-wp-customize-control.php` (`customize_render_control_{$this->id}`)
//! - `wp-includes/class-wp-customize-panel.php` (`customize_render_panel_{$this->id}`)
//! - `wp-includes/class-wp-customize-section.php` (`customize_render_section_{$this->id}`)

#![allow(dead_code)]

use crate::Ctx;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use wprs_hooks::{Callback, apply_filters, do_action};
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

fn wp_error(code: &str, message: &str) -> Value {
    let mut errors = PhpArray::new();
    let mut msgs = PhpArray::new();
    msgs.insert(Key::Int(0), text(message));
    put(&mut errors, code, Value::Array(msgs));
    let mut props = PhpArray::new();
    put(&mut props, "errors", Value::Array(errors));
    put(&mut props, "error_data", Value::Array(PhpArray::new()));
    Value::Object {
        class: "WP_Error".into(),
        properties: props,
    }
}

fn wp_error_empty() -> Value {
    let mut props = PhpArray::new();
    put(&mut props, "errors", Value::Array(PhpArray::new()));
    put(&mut props, "error_data", Value::Array(PhpArray::new()));
    Value::Object {
        class: "WP_Error".into(),
        properties: props,
    }
}

fn wp_error_has_errors(v: &Value) -> bool {
    if let Value::Object { class, properties } = v
        && class == "WP_Error"
        && let Some(Value::Array(errs)) = properties.get_bytes(b"errors")
    {
        return errs.iter().next().is_some();
    }
    false
}

/// Aggregated multidimensional entry for one `(type, id_base)` pair.
#[derive(Clone, Debug)]
pub struct AggregatedEntry {
    pub previewed_instances: Vec<String>,
    pub preview_applied_instances: HashSet<String>,
    pub root_value: Value,
    pub autoload: Option<bool>,
}

/// Static store mirroring `WP_Customize_Setting::$aggregated_multidimensionals`.
#[derive(Clone, Debug, Default)]
pub struct AggregatedMultidimensionals {
    pub entries: HashMap<(String, String), AggregatedEntry>,
}

impl AggregatedMultidimensionals {
    /// `WP_Customize_Setting::reset_aggregated_multidimensionals()`.
    pub fn reset(&mut self) {
        self.entries.clear();
    }
}

/// `wp-includes/class-wp-customize-setting.php` (`WP_Customize_Setting`).
#[derive(Clone, Debug)]
pub struct WpCustomizeSetting {
    pub id: String,
    pub id_data_base: String,
    pub id_data_keys: Vec<String>,
    pub setting_type: String,
    pub default: Value,
    pub transport: String,
    pub is_previewed: bool,
    pub is_multidimensional_aggregated: bool,
    pub post_value: Option<Value>,
}

impl WpCustomizeSetting {
    pub fn new(id: &str, setting_type: &str, default: Value) -> Self {
        let stripped = id.replace(']', "");
        let mut parts: Vec<String> = stripped.split('[').map(ToString::to_string).collect();
        let base = if parts.is_empty() {
            String::new()
        } else {
            parts.remove(0)
        };
        let rebuilt = if parts.is_empty() {
            base.clone()
        } else {
            format!("{base}[{}]", parts.join("]["))
        };
        Self {
            id: rebuilt,
            id_data_base: base,
            id_data_keys: parts,
            setting_type: setting_type.to_string(),
            default,
            transport: "refresh".to_string(),
            is_previewed: false,
            is_multidimensional_aggregated: false,
            post_value: None,
        }
    }

    fn to_php_object(&self) -> Value {
        let mut props = PhpArray::new();
        put(&mut props, "id", text(&self.id));
        put(&mut props, "type", text(&self.setting_type));
        Value::Object {
            class: "WP_Customize_Setting".into(),
            properties: props,
        }
    }

    /// `WP_Customize_Setting::multidimensional( &$root, $keys, $create )`.
    pub fn multidimensional(root: &mut Value, keys: &[String], create: bool) -> bool {
        if create && !root.to_bool() {
            *root = Value::Array(PhpArray::new());
        }
        if matches!(root, Value::Null) || keys.is_empty() {
            return false;
        }
        let mut node = root;
        for (idx, k) in keys.iter().enumerate() {
            let is_last = idx + 1 == keys.len();
            if create && !matches!(node, Value::Array(_)) {
                *node = Value::Array(PhpArray::new());
            }
            let Value::Array(arr) = node else {
                return false;
            };
            let kk = key(k);
            if arr.get(&kk).is_none() {
                if create {
                    arr.insert(kk.clone(), Value::Array(PhpArray::new()));
                } else {
                    return false;
                }
            }
            if is_last {
                return true;
            }
            let Some(next) = arr.get_mut(&kk) else {
                return false;
            };
            node = next;
        }
        false
    }

    /// `WP_Customize_Setting::multidimensional_replace( $root, $keys, $value )`.
    pub fn multidimensional_replace(mut root: Value, keys: &[String], value: &Value) -> Value {
        if matches!(value, Value::Null) {
            return root;
        }
        if keys.is_empty() {
            return value.clone();
        }
        if !Self::multidimensional(&mut root, keys, true) {
            return root;
        }
        let mut node = &mut root;
        for (idx, k) in keys.iter().enumerate() {
            let is_last = idx + 1 == keys.len();
            let Value::Array(arr) = node else {
                break;
            };
            let kk = key(k);
            if is_last {
                arr.insert(kk, value.clone());
                break;
            }
            let Some(next) = arr.get_mut(&kk) else {
                break;
            };
            node = next;
        }
        root
    }

    /// `WP_Customize_Setting::multidimensional_get( $root, $keys, $default_value )`.
    pub fn multidimensional_get(root: &Value, keys: &[String], default_value: &Value) -> Value {
        if keys.is_empty() {
            return if matches!(root, Value::Null) {
                default_value.clone()
            } else {
                root.clone()
            };
        }
        let mut node = root;
        for k in keys {
            let Value::Array(arr) = node else {
                return default_value.clone();
            };
            let Some(next) = arr.get(&key(k)) else {
                return default_value.clone();
            };
            node = next;
        }
        if matches!(node, Value::Null) {
            default_value.clone()
        } else {
            node.clone()
        }
    }

    /// `WP_Customize_Setting::multidimensional_isset( $root, $keys )`.
    pub fn multidimensional_isset(root: &Value, keys: &[String]) -> bool {
        let res = Self::multidimensional_get(root, keys, &Value::Null);
        !matches!(res, Value::Null)
    }

    /// `WP_Customize_Setting::aggregate_multidimensional()`.
    pub fn aggregate_multidimensional(
        &mut self,
        ctx: &mut Ctx,
        store: &mut AggregatedMultidimensionals,
        initial_root: Value,
    ) {
        let map_key = (self.setting_type.clone(), self.id_data_base.clone());
        store
            .entries
            .entry(map_key)
            .or_insert_with(|| AggregatedEntry {
                previewed_instances: Vec::new(),
                preview_applied_instances: HashSet::new(),
                root_value: initial_root,
                autoload: None,
            });
        if !self.id_data_keys.is_empty() {
            ctx.hooks.add(
                &format!("customize_post_value_set_{}", self.id),
                "WP_Customize_Setting::_clear_aggregated_multidimensional_preview_applied_flag",
                9,
                Callback {
                    accepted_args: 1,
                    function: Arc::new(|_, args| args.first().cloned().unwrap_or(Value::Null)),
                },
            );
            self.is_multidimensional_aggregated = true;
        }
    }

    /// `WP_Customize_Setting::_clear_aggregated_multidimensional_preview_applied_flag()`.
    pub fn clear_aggregated_multidimensional_preview_applied_flag(
        &self,
        store: &mut AggregatedMultidimensionals,
    ) {
        let map_key = (self.setting_type.clone(), self.id_data_base.clone());
        if let Some(entry) = store.entries.get_mut(&map_key) {
            entry.preview_applied_instances.remove(&self.id);
        }
    }

    /// `WP_Customize_Setting::_multidimensional_preview_filter( $original )`.
    pub fn multidimensional_preview_filter(
        &self,
        store: &mut AggregatedMultidimensionals,
        instances: &[&WpCustomizeSetting],
        original: Value,
    ) -> Value {
        let map_key = (self.setting_type.clone(), self.id_data_base.clone());
        let Some(entry) = store.entries.get_mut(&map_key) else {
            return original;
        };
        if entry.previewed_instances.is_empty() {
            return original;
        }
        for inst in instances {
            if !entry.previewed_instances.contains(&inst.id) {
                continue;
            }
            if entry.preview_applied_instances.contains(&inst.id) {
                continue;
            }
            let val = inst
                .post_value
                .clone()
                .unwrap_or_else(|| inst.default.clone());
            let new_root =
                Self::multidimensional_replace(entry.root_value.clone(), &inst.id_data_keys, &val);
            entry.root_value = new_root;
            entry.preview_applied_instances.insert(inst.id.clone());
        }
        entry.root_value.clone()
    }

    /// `WP_Customize_Setting::preview()` — fires `customize_preview_{$this->id}` and `customize_preview_{$this->type}` for custom types.
    pub fn preview_custom(&mut self, ctx: &mut Ctx) -> bool {
        if self.is_previewed {
            return true;
        }
        let obj = self.to_php_object();
        do_action(
            ctx,
            &format!("customize_preview_{}", self.id),
            std::slice::from_ref(&obj),
        );
        do_action(
            ctx,
            &format!("customize_preview_{}", self.setting_type),
            &[obj],
        );
        self.is_previewed = true;
        true
    }

    /// `WP_Customize_Setting::sanitize( $value )` — fires `customize_sanitize_{$this->id}`.
    pub fn sanitize(&self, ctx: &mut Ctx, value: Value) -> Value {
        let obj = self.to_php_object();
        apply_filters(
            ctx,
            &format!("customize_sanitize_{}", self.id),
            value,
            &[obj],
        )
    }

    /// `WP_Customize_Setting::validate( $value )` — fires `customize_validate_{$this->id}`.
    pub fn validate(&self, ctx: &mut Ctx, value: Value) -> Value {
        if let Value::Object { class, .. } = &value
            && class == "WP_Error"
        {
            return value;
        }
        if matches!(value, Value::Null) {
            return wp_error("invalid_value", "Invalid value.");
        }
        let obj = self.to_php_object();
        let validity = apply_filters(
            ctx,
            &format!("customize_validate_{}", self.id),
            wp_error_empty(),
            &[value, obj],
        );
        if matches!(&validity, Value::Object { class, .. } if class == "WP_Error")
            && !wp_error_has_errors(&validity)
        {
            return Value::Bool(true);
        }
        validity
    }

    /// `WP_Customize_Setting::value()` — fires `customize_value_{$id_base}` for custom types.
    pub fn value_custom(&self, ctx: &mut Ctx) -> Value {
        if self.is_previewed
            && let Some(pv) = &self.post_value
        {
            return pv.clone();
        }
        let obj = self.to_php_object();
        apply_filters(
            ctx,
            &format!("customize_value_{}", self.id_data_base),
            self.default.clone(),
            &[obj],
        )
    }

    /// `WP_Customize_Setting::js_value()` — fires `customize_sanitize_js_{$this->id}`.
    pub fn js_value(&self, ctx: &mut Ctx) -> Value {
        let val = self.value_custom(ctx);
        let obj = self.to_php_object();
        apply_filters(
            ctx,
            &format!("customize_sanitize_js_{}", self.id),
            val,
            &[obj],
        )
    }

    /// `WP_Customize_Setting::save()` + `update()` — fires `customize_save_{$id_base}` and `customize_update_{$this->type}`.
    pub fn save_custom(&self, ctx: &mut Ctx) -> bool {
        let Some(val) = self.post_value.clone() else {
            return false;
        };
        let obj = self.to_php_object();
        do_action(
            ctx,
            &format!("customize_save_{}", self.id_data_base),
            std::slice::from_ref(&obj),
        );
        let upd_hook = format!("customize_update_{}", self.setting_type);
        do_action(ctx, &upd_hook, &[val, obj]);
        ctx.hooks.has(&upd_hook, None, None) != Value::Bool(false)
    }
}

/// `WP_Customize_Filter_Setting::update( $value )`.
pub fn filter_setting_update(_value: &Value) -> bool {
    true
}

/// `WP_Customize_Custom_CSS_Setting::value()` — fires `customize_value_{$id_base}`.
pub fn custom_css_setting_value(ctx: &mut Ctx, id_base: &str, value: Value) -> Value {
    let mut props = PhpArray::new();
    put(&mut props, "id", text(id_base));
    let obj = Value::Object {
        class: "WP_Customize_Custom_CSS_Setting".into(),
        properties: props,
    };
    apply_filters(ctx, &format!("customize_value_{id_base}"), value, &[obj])
}

/// `WP_Customize_Control::maybe_render()` dynamic hook `customize_render_control_{$this->id}`.
pub fn render_control_hook(ctx: &mut Ctx, control_id: &str) {
    let mut props = PhpArray::new();
    put(&mut props, "id", text(control_id));
    let obj = Value::Object {
        class: "WP_Customize_Control".into(),
        properties: props,
    };
    do_action(ctx, "customize_render_control", std::slice::from_ref(&obj));
    do_action(
        ctx,
        &format!("customize_render_control_{control_id}"),
        &[obj],
    );
}

/// `WP_Customize_Panel::maybe_render()` dynamic hook `customize_render_panel_{$this->id}`.
pub fn render_panel_hook(ctx: &mut Ctx, panel_id: &str) {
    let mut props = PhpArray::new();
    put(&mut props, "id", text(panel_id));
    let obj = Value::Object {
        class: "WP_Customize_Panel".into(),
        properties: props,
    };
    do_action(ctx, "customize_render_panel", &[obj]);
    do_action(ctx, &format!("customize_render_panel_{panel_id}"), &[]);
}

/// `WP_Customize_Section::maybe_render()` dynamic hook `customize_render_section_{$this->id}`.
pub fn render_section_hook(ctx: &mut Ctx, section_id: &str) {
    let mut props = PhpArray::new();
    put(&mut props, "id", text(section_id));
    let obj = Value::Object {
        class: "WP_Customize_Section".into(),
        properties: props,
    };
    do_action(ctx, "customize_render_section", &[obj]);
    do_action(ctx, &format!("customize_render_section_{section_id}"), &[]);
}
