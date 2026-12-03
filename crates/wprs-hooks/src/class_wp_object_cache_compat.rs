//! Port of remaining `WP_Object_Cache` methods (`wp-includes/class-wp-object-cache.php`):
//! `__get`, `__set`, `__isset`, `__unset`, `is_valid_key`, `_exists`, `reset`, `stats`.

use indexmap::IndexMap;
use std::collections::{BTreeMap, BTreeSet};
use wprs_php::{Key, PhpArray, Value};

use crate::{HookContext, do_action};

/// Rust port of `WP_Object_Cache` magic/utility methods.
#[derive(Debug, Clone, Default)]
pub struct WpObjectCacheCompat {
    pub cache: IndexMap<String, IndexMap<String, Value>>,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub global_groups: BTreeSet<String>,
    pub blog_prefix: String,
    pub multisite: bool,
    props: BTreeMap<String, Value>,
}

impl WpObjectCacheCompat {
    pub fn new() -> Self {
        Self::default()
    }

    /// `WP_Object_Cache::__get( $name )`
    pub fn magic_get(&self, name: &str) -> Value {
        match name {
            "cache_hits" => Value::Int(self.cache_hits as i64),
            "cache_misses" => Value::Int(self.cache_misses as i64),
            "blog_prefix" => Value::String(self.blog_prefix.as_bytes().to_vec()),
            "multisite" => Value::Bool(self.multisite),
            other => self.props.get(other).cloned().unwrap_or(Value::Null),
        }
    }

    /// `WP_Object_Cache::__set( $name, $value )`
    pub fn magic_set(&mut self, name: &str, value: Value) {
        match name {
            "cache_hits" => self.cache_hits = value.to_int().max(0) as u64,
            "cache_misses" => self.cache_misses = value.to_int().max(0) as u64,
            "blog_prefix" => {
                self.blog_prefix = String::from_utf8_lossy(&value.to_string_bytes()).into_owned();
            }
            "multisite" => self.multisite = value.to_bool(),
            other => {
                self.props.insert(other.to_string(), value);
            }
        }
    }

    /// `WP_Object_Cache::__isset( $name )`
    pub fn magic_isset(&self, name: &str) -> bool {
        match name {
            "cache_hits" | "cache_misses" | "blog_prefix" | "multisite" | "cache"
            | "global_groups" => true,
            other => self.props.get(other).is_some_and(|v| *v != Value::Null),
        }
    }

    /// `WP_Object_Cache::__unset( $name )`
    pub fn magic_unset(&mut self, name: &str) {
        self.props.remove(name);
    }

    /// `WP_Object_Cache::is_valid_key( $key )`
    pub fn is_valid_key<C: HookContext>(&self, ctx: &mut C, key: &Value, caller: &str) -> bool {
        if matches!(key, Value::Int(_)) {
            return true;
        }
        if let Value::String(b) = key {
            let s = String::from_utf8_lossy(b);
            if !s.trim().is_empty() {
                return true;
            }
            do_action(
                ctx,
                "doing_it_wrong_run",
                &[
                    Value::String(format!("WP_Object_Cache::{caller}").into_bytes()),
                    Value::String(b"Cache key must not be an empty string.".to_vec()),
                    Value::String(b"6.1.0".to_vec()),
                ],
            );
            return false;
        }
        let typ = match key {
            Value::Null => "NULL",
            Value::Bool(_) => "boolean",
            Value::Float(_) => "double",
            Value::Array(_) => "array",
            Value::Object { .. } => "object",
            Value::Int(_) | Value::String(_) => unreachable!(),
        };
        let msg = format!("Cache key must be an integer or a non-empty string, {typ} given.");
        do_action(
            ctx,
            "doing_it_wrong_run",
            &[
                Value::String(format!("WP_Object_Cache::{caller}").into_bytes()),
                Value::String(msg.into_bytes()),
                Value::String(b"6.1.0".to_vec()),
            ],
        );
        false
    }

    /// `WP_Object_Cache::_exists( $key, $group )`
    pub fn _exists(&self, key: &str, group: &str) -> bool {
        self.cache.get(group).is_some_and(|g| g.contains_key(key))
    }

    pub fn set(&mut self, key: &str, value: Value, group: &str) {
        let g = if group.is_empty() { "default" } else { group };
        self.cache
            .entry(g.to_string())
            .or_default()
            .insert(key.to_string(), value);
    }

    pub fn add_global_groups(&mut self, groups: &[&str]) {
        for g in groups {
            self.global_groups.insert((*g).to_string());
        }
    }

    /// `WP_Object_Cache::reset()` (deprecated 3.5.0)
    pub fn reset<C: HookContext>(&mut self, ctx: &mut C) {
        do_action(
            ctx,
            "deprecated_function_run",
            &[
                Value::String(b"reset".to_vec()),
                Value::String(b"WP_Object_Cache::switch_to_blog()".to_vec()),
                Value::String(b"3.5.0".to_vec()),
            ],
        );
        self.cache.retain(|g, _| self.global_groups.contains(g));
    }

    /// `WP_Object_Cache::stats()`
    pub fn stats(&self) -> String {
        let mut out = String::new();
        out.push_str("<p>");
        out.push_str(&format!(
            "<strong>Cache Hits:</strong> {}<br />",
            self.cache_hits
        ));
        out.push_str(&format!(
            "<strong>Cache Misses:</strong> {}<br />",
            self.cache_misses
        ));
        out.push_str("</p><ul>");
        for (group, entries) in &self.cache {
            let mut arr = PhpArray::new();
            for (k, v) in entries {
                arr.insert(Key::from_bytes(k.as_bytes().to_vec()), v.clone());
            }
            let serialized_len = wprs_php::php_serialize(&Value::Array(arr))
                .unwrap_or_default()
                .len();
            let kb = (serialized_len as f64) / 1024.0;
            let esc_group = group
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;");
            out.push_str(&format!(
                "<li><strong>Group:</strong> {esc_group} - ( {kb:.2}k )</li>"
            ));
        }
        out.push_str("</ul>");
        out
    }
}
