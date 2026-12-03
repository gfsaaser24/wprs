//! Port of `WP_Customize_Setting` multidimensional & aggregated preview helpers
//! (`wp-includes/class-wp-customize-setting.php`).

use std::collections::{BTreeMap, BTreeSet};
use wprs_php::{Key, PhpArray, Value};

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Int(i) => *i != 0,
        Value::Float(f) => *f != 0.0,
        Value::String(s) => !s.is_empty() && s != b"0",
        Value::Array(a) => a.iter().next().is_some(),
        Value::Object { .. } => true,
    }
}

/// Parses a Customize setting ID like `my_opt[a][b]` into `(base, keys)`.
pub fn parse_id_data(id: &str) -> (String, Vec<String>) {
    let stripped = id.replace(']', "");
    let mut parts = stripped.split('[');
    let base = parts.next().unwrap_or("").to_owned();
    let keys = parts.map(str::to_owned).collect();
    (base, keys)
}

/// Entry for one `(setting_type, id_base)` bucket in
/// `WP_Customize_Setting::$aggregated_multidimensionals`.
#[derive(Debug, Clone)]
pub struct AggregatedMultidimensionalBucket {
    pub previewed_instances: Vec<MultidimensionalSetting>,
    pub preview_applied_instances: BTreeSet<String>,
    pub root_value: Value,
}

/// Registry equivalent of `WP_Customize_Setting::$aggregated_multidimensionals`.
#[derive(Debug, Clone, Default)]
pub struct AggregatedMultidimensionals {
    pub buckets: BTreeMap<(String, String), AggregatedMultidimensionalBucket>,
}

impl AggregatedMultidimensionals {
    /// `WP_Customize_Setting::reset_aggregated_multidimensionals()`.
    pub fn reset(&mut self) {
        self.buckets.clear();
    }
}

/// A `WP_Customize_Setting` instance participating in multidimensional access & preview aggregation.
#[derive(Debug, Clone)]
pub struct MultidimensionalSetting {
    pub id: String,
    pub kind: String,
    pub id_base: String,
    pub id_keys: Vec<String>,
    pub default: Value,
    pub post_value: Option<Value>,
    pub previewed_blog_id: Option<i64>,
    pub is_multidimensional_aggregated: bool,
}

impl MultidimensionalSetting {
    pub fn new(id: &str, kind: &str, default: Value) -> Self {
        let (id_base, id_keys) = parse_id_data(id);
        Self {
            id: id.to_owned(),
            kind: kind.to_owned(),
            id_base,
            id_keys,
            default,
            post_value: None,
            previewed_blog_id: None,
            is_multidimensional_aggregated: false,
        }
    }

    pub fn is_current_blog_previewed(&self, current_blog_id: i64) -> bool {
        self.previewed_blog_id == Some(current_blog_id)
    }

    /// `WP_Customize_Setting::multidimensional( &$root, $keys, $create = false )`.
    ///
    /// Returns `Some((parent_node_snapshot, last_key))` when resolved (mutating `root` in place
    /// when `create` is true), or `None` when not found.
    pub fn multidimensional(
        root: &mut Value,
        keys: &[String],
        create: bool,
    ) -> Option<(Value, String)> {
        if create && !truthy(root) {
            *root = Value::Array(PhpArray::new());
        }
        if matches!(root, Value::Null) || keys.is_empty() {
            return None;
        }
        let (last, parents) = keys.split_last()?;
        let mut node: &mut Value = root;
        for k in parents {
            let php_k = key(k);
            if create {
                if !matches!(node, Value::Array(_)) {
                    return None;
                }
                if let Value::Array(arr) = node
                    && arr.get(&php_k).is_none_or(|v| matches!(v, Value::Null))
                {
                    arr.insert(php_k.clone(), Value::Array(PhpArray::new()));
                }
            }
            match node {
                Value::Array(arr) => {
                    let exists = arr.get(&php_k).is_some_and(|v| !matches!(v, Value::Null));
                    if !exists {
                        return None;
                    }
                    node = arr.get_mut(&php_k)?;
                }
                _ => return None,
            }
        }
        let last_k = key(last);
        if create {
            if !matches!(node, Value::Array(_)) {
                *node = Value::Array(PhpArray::new());
            }
            if let Value::Array(arr) = node
                && arr.get(&last_k).is_none_or(|v| matches!(v, Value::Null))
            {
                arr.insert(last_k.clone(), Value::Array(PhpArray::new()));
            }
        }
        match node {
            Value::Array(arr) if arr.get(&last_k).is_some_and(|v| !matches!(v, Value::Null)) => {
                Some((Value::Array(arr.clone()), last.clone()))
            }
            _ => None,
        }
    }

    /// `WP_Customize_Setting::multidimensional_replace( $root, $keys, $value )`.
    pub fn multidimensional_replace(mut root: Value, keys: &[String], value: &Value) -> Value {
        if matches!(value, Value::Null) {
            return root;
        }
        if keys.is_empty() {
            return value.clone();
        }
        if !truthy(&root) {
            root = Value::Array(PhpArray::new());
        }
        let Some((last, parents)) = keys.split_last() else {
            return root;
        };
        let mut node: &mut Value = &mut root;
        for k in parents {
            let php_k = key(k);
            let Value::Array(arr) = node else {
                return root;
            };
            if arr.get(&php_k).is_none_or(|v| matches!(v, Value::Null)) {
                arr.insert(php_k.clone(), Value::Array(PhpArray::new()));
            }
            let Some(next) = arr.get_mut(&php_k) else {
                return root;
            };
            node = next;
        }
        if !matches!(node, Value::Array(_)) {
            *node = Value::Array(PhpArray::new());
        }
        if let Value::Array(arr) = node {
            arr.insert(key(last), value.clone());
        }
        root
    }

    /// `WP_Customize_Setting::multidimensional_get( $root, $keys, $default_value = null )`.
    pub fn multidimensional_get(root: &Value, keys: &[String], default_value: Value) -> Value {
        if keys.is_empty() {
            return if matches!(root, Value::Null) {
                default_value
            } else {
                root.clone()
            };
        }
        let mut copy = root.clone();
        match Self::multidimensional(&mut copy, keys, false) {
            Some((Value::Array(node), last)) => {
                node.get(&key(&last)).cloned().unwrap_or(default_value)
            }
            _ => default_value,
        }
    }

    /// `WP_Customize_Setting::multidimensional_isset( $root, $keys )`.
    pub fn multidimensional_isset(root: &Value, keys: &[String]) -> bool {
        !matches!(
            Self::multidimensional_get(root, keys, Value::Null),
            Value::Null
        )
    }

    /// `WP_Customize_Setting::aggregate_multidimensional()`.
    pub fn aggregate_multidimensional<F>(
        &mut self,
        agg: &mut AggregatedMultidimensionals,
        get_root_value: F,
    ) where
        F: FnOnce() -> Value,
    {
        let bucket_key = (self.kind.clone(), self.id_base.clone());
        agg.buckets
            .entry(bucket_key)
            .or_insert_with(|| AggregatedMultidimensionalBucket {
                previewed_instances: Vec::new(),
                preview_applied_instances: BTreeSet::new(),
                root_value: get_root_value(),
            });
        if !self.id_keys.is_empty() {
            self.is_multidimensional_aggregated = true;
        }
    }

    /// `WP_Customize_Setting::_clear_aggregated_multidimensional_preview_applied_flag()`.
    pub fn clear_aggregated_multidimensional_preview_applied_flag(
        &self,
        agg: &mut AggregatedMultidimensionals,
    ) {
        if let Some(bucket) = agg
            .buckets
            .get_mut(&(self.kind.clone(), self.id_base.clone()))
        {
            bucket.preview_applied_instances.remove(&self.id);
        }
    }

    /// Registers this setting as a previewed instance in its aggregated bucket.
    pub fn register_previewed_instance(
        &mut self,
        agg: &mut AggregatedMultidimensionals,
        current_blog_id: i64,
    ) {
        self.previewed_blog_id = Some(current_blog_id);
        let bucket = agg
            .buckets
            .entry((self.kind.clone(), self.id_base.clone()))
            .or_insert_with(|| AggregatedMultidimensionalBucket {
                previewed_instances: Vec::new(),
                preview_applied_instances: BTreeSet::new(),
                root_value: Value::Array(PhpArray::new()),
            });
        bucket.previewed_instances.retain(|s| s.id != self.id);
        bucket.previewed_instances.push(self.clone());
    }

    /// `WP_Customize_Setting::_multidimensional_preview_filter( $original )`.
    pub fn multidimensional_preview_filter(
        &self,
        agg: &mut AggregatedMultidimensionals,
        original: Value,
        current_blog_id: i64,
    ) -> Value {
        if !self.is_current_blog_previewed(current_blog_id) {
            return original;
        }
        let bucket_key = (self.kind.clone(), self.id_base.clone());
        let Some(bucket) = agg.buckets.get_mut(&bucket_key) else {
            return original;
        };
        if bucket.previewed_instances.is_empty() {
            return original;
        }
        let instances = bucket.previewed_instances.clone();
        for inst in instances {
            if bucket.preview_applied_instances.contains(&inst.id) {
                continue;
            }
            let val = inst
                .post_value
                .clone()
                .unwrap_or_else(|| inst.default.clone());
            let next_root =
                Self::multidimensional_replace(bucket.root_value.clone(), &inst.id_keys, &val);
            bucket.root_value = next_root;
            bucket.preview_applied_instances.insert(inst.id);
        }
        bucket.root_value.clone()
    }
}
