//! Core Metadata API from pinned wp-includes/meta.php:
//! `_get_meta_table`, `_wp_register_meta_args_allowed_list`, `sanitize_meta`,
//! `register_meta`, `unregister_meta_key`, `get_registered_meta_keys`,
//! `registered_meta_key_exists`, `filter_default_metadata`, `get_metadata_default`,
//! `get_metadata_raw`, `get_metadata`, `get_registered_metadata`, `metadata_exists`,
//! `get_metadata_by_mid`, `update_metadata_by_mid`, `delete_metadata_by_mid`,
//! `delete_metadata`, `update_meta_cache`.

use std::sync::Arc;
use wprs_auth::capabilities::is_protected_meta;
use wprs_cache::ObjectCache;
use wprs_formatting::{deep::wp_unslash, query_arg::wp_parse_args};
use wprs_hooks::{Callback, HookContext, apply_filters, do_action, doing_it_wrong};
use wprs_php::{
    Key, PhpArray, Value,
    functions_php::{maybe_serialize, maybe_unserialize},
};

/// A single row from a `{$type}meta` table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetaRow {
    pub meta_id: i64,
    pub object_id: i64,
    pub meta_key: Vec<u8>,
    pub meta_value: Vec<u8>,
}

/// Global `$wp_meta_keys` registry: `[object_type][object_subtype][meta_key] => args`.
#[derive(Clone, Debug, Default)]
pub struct MetaRegistry {
    pub keys: PhpArray,
}

/// Storage and environment context for `wp-includes/meta.php`.
pub trait MetaApiContext: HookContext {
    fn meta_registry(&mut self) -> &mut MetaRegistry;
    fn object_cache(&mut self) -> &mut ObjectCache;

    /// Table prefix (e.g. `"wp_"`).
    fn table_prefix(&self) -> &str {
        "wp_"
    }

    /// Whether multisite is active (controls whether `blogmeta` is a known table).
    fn is_multisite(&self) -> bool {
        false
    }

    /// Whether WordPress is currently installing (`wp_installing()`).
    fn wp_installing(&self) -> bool {
        false
    }

    /// Whether `WP_DEBUG` is enabled (for `_doing_it_wrong`).
    fn wp_debug(&self) -> bool {
        false
    }

    /// Resolve a custom `$wpdb->{$type}meta` table if any beyond core tables.
    fn custom_meta_table(&self, _meta_type: &str) -> Option<String> {
        None
    }

    /// Whether a post type supports a given feature (`post_type_supports`).
    fn post_type_supports(&self, post_type: &str, feature: &str) -> bool {
        matches!((post_type, feature), ("post" | "page", "revisions"))
    }

    /// Resolve `get_object_subtype($object_type, $object_id)` before its filter.
    fn lookup_object_subtype(&mut self, object_type: &str, object_id: i64) -> String;

    /// Fetch all meta rows for `object_ids` in `meta_type`, ordered by `$id_column ASC`.
    fn meta_select_for_objects(&mut self, meta_type: &str, object_ids: &[i64]) -> Vec<MetaRow>;

    /// Fetch a single meta row by `meta_id`.
    fn meta_select_by_mid(&mut self, meta_type: &str, meta_id: i64) -> Option<MetaRow>;

    /// Update a single meta row by `meta_id`. Returns `true` if a row actually changed
    /// (matching `$wpdb->update` returning affected row count > 0).
    fn meta_update_by_mid(
        &mut self,
        meta_type: &str,
        meta_id: i64,
        meta_key: &[u8],
        meta_value: &[u8],
    ) -> bool;

    /// Delete a single meta row by `meta_id`. Returns `true` if deleted.
    fn meta_delete_by_mid(&mut self, meta_type: &str, meta_id: i64) -> bool;

    /// Select rows matching `meta_key`, optional `object_id` (`None` for `delete_all`),
    /// and optional `meta_value`. Ordered by `$id_column ASC`.
    fn meta_select_matching(
        &mut self,
        meta_type: &str,
        object_id: Option<i64>,
        meta_key: &[u8],
        meta_value: Option<&[u8]>,
    ) -> Vec<MetaRow>;

    /// Delete rows by their `meta_id`s. Returns number of deleted rows.
    fn meta_delete_by_mids(&mut self, meta_type: &str, meta_ids: &[i64]) -> usize;

    /// Insert a new meta row and return its newly assigned `meta_id`, or `None` on failure.
    fn meta_insert(
        &mut self,
        _meta_type: &str,
        _object_id: i64,
        _meta_key: &[u8],
        _meta_value: &[u8],
    ) -> Option<i64> {
        None
    }

    /// Update matching rows for `(meta_type, object_id, meta_key)` and optional `prev_value`.
    /// Returns number of affected rows (`None` or `Some(0)` indicates failure / no update).
    fn meta_update_matching(
        &mut self,
        _meta_type: &str,
        _object_id: i64,
        _meta_key: &[u8],
        _meta_value: &[u8],
        _prev_value: Option<&[u8]>,
    ) -> Option<usize> {
        None
    }

    /// Register a callback on a filter hook when `register_meta` attaches
    /// `sanitize_callback` or `auth_callback`.
    fn register_meta_callback(&mut self, hook: &str, callback: &Value, accepted_args: i64)
    where
        Self: Sized + 'static,
    {
        if let Some(id_bytes) = wprs_hooks::filter_build_unique_id(hook.as_bytes(), callback, 10) {
            let id = String::from_utf8_lossy(&id_bytes).into_owned();
            let cb_name = match callback {
                Value::String(b) => Some(b.clone()),
                _ => None,
            };
            self.hooks().add(
                hook,
                &id,
                10,
                Callback {
                    function: Arc::new(move |_: &mut Self, args| match cb_name.as_deref() {
                        Some(b"__return_true") => Value::Bool(true),
                        Some(b"__return_false") => Value::Bool(false),
                        _ => args.first().cloned().unwrap_or(Value::Null),
                    }),
                    accepted_args,
                },
            );
        }
    }

    /// Remove a callback from a filter hook when `unregister_meta_key` detaches it.
    fn unregister_meta_callback(&mut self, hook: &str, callback: &Value) {
        if let Some(id_bytes) = wprs_hooks::filter_build_unique_id(hook.as_bytes(), callback, 10) {
            let id = String::from_utf8_lossy(&id_bytes).into_owned();
            self.hooks().remove(hook, &id, 10);
        }
    }
}

fn s(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn sb(bytes: &[u8]) -> Value {
    Value::String(bytes.to_vec())
}

fn is_php_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Bool(b) => !*b,
        Value::Int(n) => *n == 0,
        Value::Float(f) => *f == 0.0,
        Value::String(bytes) => bytes.is_empty() || bytes == b"0",
        Value::Array(arr) => arr.is_empty(),
        Value::Object { .. } => false,
    }
}

fn is_php_numeric(value: &Value) -> bool {
    match value {
        Value::Int(_) | Value::Float(_) => true,
        Value::String(b) => {
            let trimmed = std::str::from_utf8(b).ok().map(str::trim);
            match trimmed {
                Some(s) if !s.is_empty() => s.parse::<f64>().is_ok_and(f64::is_finite),
                _ => false,
            }
        }
        _ => false,
    }
}

fn php_numeric_to_f64(value: &Value) -> Option<f64> {
    match value {
        Value::Int(n) => Some(*n as f64),
        Value::Float(f) if f.is_finite() => Some(*f),
        Value::String(b) => {
            let s = std::str::from_utf8(b).ok()?.trim();
            if s.is_empty() {
                return None;
            }
            s.parse::<f64>().ok().filter(|f| f.is_finite())
        }
        _ => None,
    }
}

fn php_absint(value: &Value) -> i64 {
    let n = match value {
        Value::Int(i) => *i,
        Value::Float(f) => *f as i64,
        Value::Bool(b) => i64::from(*b),
        Value::String(b) => {
            let s = String::from_utf8_lossy(b);
            let t = s.trim_start();
            let mut end = 0;
            let bytes = t.as_bytes();
            if end < bytes.len() && (bytes[end] == b'+' || bytes[end] == b'-') {
                end += 1;
            }
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
            t[..end].parse::<i64>().unwrap_or(0)
        }
        _ => 0,
    };
    n.saturating_abs()
}

fn is_wp_numeric_array(value: &Value) -> bool {
    match value {
        Value::Array(arr) => arr.iter().all(|(k, _)| matches!(k, Key::Int(_))),
        _ => false,
    }
}

fn php_to_string_bytes(value: &Value) -> Vec<u8> {
    match value {
        Value::Null | Value::Bool(false) => Vec::new(),
        Value::Bool(true) => b"1".to_vec(),
        Value::Int(n) => n.to_string().into_bytes(),
        Value::Float(f) => f.to_string().into_bytes(),
        Value::String(b) => b.clone(),
        Value::Array(_) => b"Array".to_vec(),
        Value::Object { .. } => Vec::new(),
    }
}

fn value_as_meta_type(value: &Value) -> Option<String> {
    if is_php_empty(value) {
        return None;
    }
    let bytes = php_to_string_bytes(value);
    if bytes.is_empty() || bytes == b"0" {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn id_column_for(meta_type: &str) -> &'static str {
    if meta_type == "user" {
        "umeta_id"
    } else {
        "meta_id"
    }
}

fn object_column_for(meta_type: &str) -> String {
    format!("{meta_type}_id")
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_' || *c == '-')
        .collect()
}

/// wp-includes/meta.php::_get_meta_table.
pub fn _get_meta_table<C: MetaApiContext>(ctx: &C, meta_type: &str) -> Option<String> {
    let prefix = ctx.table_prefix();
    match meta_type {
        "post" => Some(format!("{prefix}postmeta")),
        "comment" => Some(format!("{prefix}commentmeta")),
        "term" => Some(format!("{prefix}termmeta")),
        "user" => Some(format!("{prefix}usermeta")),
        "blog" if ctx.is_multisite() => Some(format!("{prefix}blogmeta")),
        _ => ctx.custom_meta_table(meta_type),
    }
}

/// wp-includes/meta.php::_wp_register_meta_args_allowed_list.
pub fn _wp_register_meta_args_allowed_list(args: &PhpArray, default_args: &PhpArray) -> PhpArray {
    let mut out = PhpArray::new();
    for (k, v) in args.iter() {
        if default_args.get(k).is_some() {
            out.insert(k.clone(), v.clone());
        }
    }
    out
}

/// wp-includes/meta.php::get_object_subtype (via `MetaApiContext`).
pub fn get_object_subtype<C: MetaApiContext>(
    ctx: &mut C,
    object_type: &str,
    object_id: i64,
) -> String {
    let raw = ctx.lookup_object_subtype(object_type, object_id);
    let filtered = apply_filters(
        ctx,
        &format!("get_object_subtype_{object_type}"),
        s(&raw),
        &[Value::Int(object_id)],
    );
    String::from_utf8_lossy(&php_to_string_bytes(&filtered)).into_owned()
}

/// wp-includes/meta.php::sanitize_meta.
pub fn sanitize_meta<C: MetaApiContext>(
    ctx: &mut C,
    meta_key: &[u8],
    meta_value: Value,
    object_type: &str,
    object_subtype: &str,
) -> Value {
    let key_str = String::from_utf8_lossy(meta_key);
    let subtype_non_empty = !object_subtype.is_empty() && object_subtype != "0";
    if subtype_non_empty {
        let specific = format!("sanitize_{object_type}_meta_{key_str}_for_{object_subtype}");
        if ctx.hooks().has(&specific, None, None).to_bool() {
            return apply_filters(
                ctx,
                &specific,
                meta_value,
                &[sb(meta_key), s(object_type), s(object_subtype)],
            );
        }
    }
    let general = format!("sanitize_{object_type}_meta_{key_str}");
    apply_filters(ctx, &general, meta_value, &[sb(meta_key), s(object_type)])
}

/// Minimal `rest_validate_value_from_schema` check used by `register_meta`
/// when validating `$args['default']` against the registered type/schema.
fn validate_meta_default_value(value: &Value, schema: &PhpArray) -> bool {
    let Some(ty) = schema.get_bytes(b"type") else {
        return true;
    };
    let types: Vec<String> = match ty {
        Value::String(b) => vec![String::from_utf8_lossy(b).into_owned()],
        Value::Array(arr) => arr
            .iter()
            .filter_map(|(_, v)| match v {
                Value::String(b) => Some(String::from_utf8_lossy(b).into_owned()),
                _ => None,
            })
            .collect(),
        _ => return true,
    };
    if types.is_empty() {
        return true;
    }
    types.iter().any(|t| match t.as_str() {
        "string" => matches!(value, Value::String(_)),
        "boolean" => match value {
            Value::Bool(_) => true,
            Value::Int(0 | 1) => true,
            Value::String(b) => {
                matches!(
                    String::from_utf8_lossy(b).to_ascii_lowercase().as_str(),
                    "true" | "false" | "0" | "1"
                )
            }
            _ => false,
        },
        "integer" => match value {
            Value::Int(_) => true,
            Value::Float(f) => f.is_finite() && f.fract() == 0.0,
            Value::String(b) => {
                let s = String::from_utf8_lossy(b);
                let trimmed = s.trim();
                !trimmed.is_empty()
                    && trimmed
                        .parse::<f64>()
                        .is_ok_and(|f| f.is_finite() && f.fract() == 0.0)
            }
            _ => false,
        },
        "number" => is_php_numeric(value),
        "array" => match value {
            Value::Array(arr) => {
                if !is_wp_numeric_array(value) {
                    return false;
                }
                if let Some(Value::Array(items_schema)) = schema.get_bytes(b"items") {
                    arr.iter()
                        .all(|(_, item)| validate_meta_default_value(item, items_schema))
                } else {
                    true
                }
            }
            _ => false,
        },
        "object" => {
            matches!(value, Value::Array(_) | Value::Object { .. })
                || matches!(value, Value::String(b) if b.is_empty())
        }
        "null" => matches!(value, Value::Null),
        _ => true,
    })
}

fn is_callable_marker(value: &Value) -> bool {
    match value {
        Value::String(b) => !b.is_empty(),
        Value::Array(arr) => arr.iter().count() == 2,
        _ => false,
    }
}

/// wp-includes/meta.php::register_meta.
pub fn register_meta<C: MetaApiContext + 'static>(
    ctx: &mut C,
    object_type: &str,
    meta_key: &str,
    mut args: Value,
    args_is_callable: bool,
    deprecated: Value,
    deprecated_is_callable: bool,
) -> bool {
    let mut defaults = PhpArray::new();
    defaults.insert(Key::from_bytes(b"object_subtype".to_vec()), s(""));
    defaults.insert(Key::from_bytes(b"type".to_vec()), s("string"));
    defaults.insert(Key::from_bytes(b"label".to_vec()), s(""));
    defaults.insert(Key::from_bytes(b"description".to_vec()), s(""));
    defaults.insert(Key::from_bytes(b"default".to_vec()), s(""));
    defaults.insert(Key::from_bytes(b"single".to_vec()), Value::Bool(false));
    defaults.insert(Key::from_bytes(b"sanitize_callback".to_vec()), Value::Null);
    defaults.insert(Key::from_bytes(b"auth_callback".to_vec()), Value::Null);
    defaults.insert(
        Key::from_bytes(b"show_in_rest".to_vec()),
        Value::Bool(false),
    );
    defaults.insert(
        Key::from_bytes(b"revisions_enabled".to_vec()),
        Value::Bool(false),
    );

    let mut has_old_sanitize_cb = false;
    let mut has_old_auth_cb = false;

    if args_is_callable {
        let mut wrapped = PhpArray::new();
        wrapped.insert(Key::from_bytes(b"sanitize_callback".to_vec()), args);
        args = Value::Array(wrapped);
        has_old_sanitize_cb = true;
    } else if !matches!(args, Value::Array(_)) {
        let mut wrapped = PhpArray::new();
        if !matches!(args, Value::Null) {
            wrapped.insert(Key::Int(0), args);
        }
        args = Value::Array(wrapped);
    }

    if deprecated_is_callable {
        if let Value::Array(ref mut arr) = args {
            arr.insert(Key::from_bytes(b"auth_callback".to_vec()), deprecated);
        }
        has_old_auth_cb = true;
    }

    let defaults_val = Value::Array(defaults.clone());
    let filtered = apply_filters(
        ctx,
        "register_meta_args",
        args,
        &[defaults_val, s(object_type), s(meta_key)],
    );
    defaults.remove(&Key::from_bytes(b"default".to_vec()));
    let mut parsed = wp_parse_args(ctx, &filtered, &Value::Array(defaults));

    let show_in_rest = parsed.get_bytes(b"show_in_rest");
    let is_array_type =
        matches!(parsed.get_bytes(b"type"), Some(Value::String(b)) if b == b"array");
    let show_in_rest_enabled = !matches!(show_in_rest, Some(Value::Bool(false)) | None);
    if show_in_rest_enabled && is_array_type {
        let has_items = match show_in_rest {
            Some(Value::Array(sir)) => match sir.get_bytes(b"schema") {
                Some(Value::Array(schema)) => schema
                    .get_bytes(b"items")
                    .is_some_and(|v| !matches!(v, Value::Null)),
                _ => false,
            },
            _ => false,
        };
        if !has_items {
            doing_it_wrong(
                ctx,
                b"register_meta",
                b"When registering an \"array\" meta type to show in the REST API, you must specify the schema for each array item in \"show_in_rest.schema.items\".",
                b"5.3.0",
                ctx.wp_debug(),
            );
            return false;
        }
    }

    let object_subtype = match parsed.get_bytes(b"object_subtype") {
        Some(v) if !is_php_empty(v) => {
            String::from_utf8_lossy(&php_to_string_bytes(v)).into_owned()
        }
        _ => String::new(),
    };

    if parsed
        .get_bytes(b"revisions_enabled")
        .is_some_and(|v| !is_php_empty(v))
    {
        if object_type != "post" {
            doing_it_wrong(
                ctx,
                b"register_meta",
                b"Meta keys cannot enable revisions support unless the object type supports revisions.",
                b"6.4.0",
                ctx.wp_debug(),
            );
            return false;
        } else if !object_subtype.is_empty()
            && !ctx.post_type_supports(&object_subtype, "revisions")
        {
            doing_it_wrong(
                ctx,
                b"register_meta",
                b"Meta keys cannot enable revisions support unless the object subtype supports revisions.",
                b"6.4.0",
                ctx.wp_debug(),
            );
            return false;
        }
    }

    let auth_empty = parsed.get_bytes(b"auth_callback").is_none_or(is_php_empty);
    if auth_empty {
        let cb = if is_protected_meta(ctx, meta_key.as_bytes(), object_type).unwrap_or(false) {
            s("__return_false")
        } else {
            s("__return_true")
        };
        parsed.insert(Key::from_bytes(b"auth_callback".to_vec()), cb);
    }

    if let Some(cb) = parsed.get_bytes(b"sanitize_callback").cloned()
        && is_callable_marker(&cb)
    {
        if !object_subtype.is_empty() {
            let hook = format!("sanitize_{object_type}_meta_{meta_key}_for_{object_subtype}");
            ctx.register_meta_callback(&hook, &cb, 4);
        } else {
            let hook = format!("sanitize_{object_type}_meta_{meta_key}");
            ctx.register_meta_callback(&hook, &cb, 3);
        }
    }

    if let Some(cb) = parsed.get_bytes(b"auth_callback").cloned()
        && is_callable_marker(&cb)
    {
        if !object_subtype.is_empty() {
            let hook = format!("auth_{object_type}_meta_{meta_key}_for_{object_subtype}");
            ctx.register_meta_callback(&hook, &cb, 6);
        } else {
            let hook = format!("auth_{object_type}_meta_{meta_key}");
            ctx.register_meta_callback(&hook, &cb, 6);
        }
    }

    if let Some(default_val) = parsed.get_bytes(b"default").cloned() {
        let mut schema = parsed.clone();
        if let Some(Value::Array(sir)) = parsed.get_bytes(b"show_in_rest")
            && let Some(Value::Array(rest_schema)) = sir.get_bytes(b"schema")
        {
            for (k, v) in rest_schema.iter() {
                schema.insert(k.clone(), v.clone());
            }
        }
        if !validate_meta_default_value(&default_val, &schema) {
            doing_it_wrong(
                ctx,
                b"register_meta",
                b"When registering a default meta value the data must match the type provided.",
                b"5.5.0",
                ctx.wp_debug(),
            );
            return false;
        }
        let default_hook = format!("default_{object_type}_metadata");
        if !ctx
            .hooks()
            .has(&default_hook, Some("filter_default_metadata"), None)
            .to_bool()
        {
            ctx.hooks().add(
                &default_hook,
                "filter_default_metadata",
                10,
                Callback {
                    function: Arc::new(|ctx: &mut C, args| {
                        let val = args.first().cloned().unwrap_or(Value::Null);
                        let oid = args.get(1).map(php_absint).unwrap_or(0);
                        let mkey = args
                            .get(2)
                            .map(|v| String::from_utf8_lossy(&php_to_string_bytes(v)).into_owned())
                            .unwrap_or_default();
                        let single = args.get(3).is_some_and(Value::to_bool);
                        let mtype = args
                            .get(4)
                            .map(|v| String::from_utf8_lossy(&php_to_string_bytes(v)).into_owned())
                            .unwrap_or_default();
                        filter_default_metadata(ctx, val, oid, &mkey, single, &mtype)
                    }),
                    accepted_args: 5,
                },
            );
        }
    }

    if !has_old_auth_cb && !has_old_sanitize_cb {
        parsed.remove(&Key::from_bytes(b"object_subtype".to_vec()));
        let ot_key = Key::from_bytes(object_type.as_bytes().to_vec());
        let st_key = Key::from_bytes(object_subtype.as_bytes().to_vec());
        let mk_key = Key::from_bytes(meta_key.as_bytes().to_vec());
        let registry = &mut ctx.meta_registry().keys;
        if !matches!(registry.get(&ot_key), Some(Value::Array(_))) {
            registry.insert(ot_key.clone(), Value::Array(PhpArray::new()));
        }
        if let Some(Value::Array(by_subtype)) = registry.get_mut(&ot_key) {
            if !matches!(by_subtype.get(&st_key), Some(Value::Array(_))) {
                by_subtype.insert(st_key.clone(), Value::Array(PhpArray::new()));
            }
            if let Some(Value::Array(by_key)) = by_subtype.get_mut(&st_key) {
                by_key.insert(mk_key, Value::Array(parsed));
            }
        }
        return true;
    }

    false
}

/// wp-includes/meta.php::get_registered_meta_keys.
pub fn get_registered_meta_keys<C: MetaApiContext>(
    ctx: &mut C,
    object_type: &str,
    object_subtype: &str,
) -> PhpArray {
    let ot_key = Key::from_bytes(object_type.as_bytes().to_vec());
    let st_key = Key::from_bytes(object_subtype.as_bytes().to_vec());
    match ctx.meta_registry().keys.get(&ot_key) {
        Some(Value::Array(by_subtype)) => match by_subtype.get(&st_key) {
            Some(Value::Array(by_key)) => by_key.clone(),
            _ => PhpArray::new(),
        },
        _ => PhpArray::new(),
    }
}

/// wp-includes/meta.php::registered_meta_key_exists.
pub fn registered_meta_key_exists<C: MetaApiContext>(
    ctx: &mut C,
    object_type: &str,
    meta_key: &str,
    object_subtype: &str,
) -> bool {
    let meta_keys = get_registered_meta_keys(ctx, object_type, object_subtype);
    meta_keys
        .get_bytes(meta_key.as_bytes())
        .is_some_and(|v| !matches!(v, Value::Null))
}

/// wp-includes/meta.php::unregister_meta_key.
pub fn unregister_meta_key<C: MetaApiContext>(
    ctx: &mut C,
    object_type: &str,
    meta_key: &str,
    object_subtype: &str,
) -> bool {
    if !registered_meta_key_exists(ctx, object_type, meta_key, object_subtype) {
        return false;
    }
    let ot_key = Key::from_bytes(object_type.as_bytes().to_vec());
    let st_key = Key::from_bytes(object_subtype.as_bytes().to_vec());
    let mk_key = Key::from_bytes(meta_key.as_bytes().to_vec());

    let args = ctx
        .meta_registry()
        .keys
        .get(&ot_key)
        .and_then(|v| match v {
            Value::Array(a) => a.get(&st_key),
            _ => None,
        })
        .and_then(|v| match v {
            Value::Array(a) => a.get(&mk_key),
            _ => None,
        })
        .cloned();

    if let Some(Value::Array(args_arr)) = args {
        if let Some(cb) = args_arr.get_bytes(b"sanitize_callback")
            && is_callable_marker(cb)
        {
            let hook = if !object_subtype.is_empty() && object_subtype != "0" {
                format!("sanitize_{object_type}_meta_{meta_key}_for_{object_subtype}")
            } else {
                format!("sanitize_{object_type}_meta_{meta_key}")
            };
            ctx.unregister_meta_callback(&hook, cb);
        }
        if let Some(cb) = args_arr.get_bytes(b"auth_callback")
            && is_callable_marker(cb)
        {
            let hook = if !object_subtype.is_empty() && object_subtype != "0" {
                format!("auth_{object_type}_meta_{meta_key}_for_{object_subtype}")
            } else {
                format!("auth_{object_type}_meta_{meta_key}")
            };
            ctx.unregister_meta_callback(&hook, cb);
        }
    }

    let registry = &mut ctx.meta_registry().keys;
    let mut remove_type = false;
    if let Some(Value::Array(by_subtype)) = registry.get_mut(&ot_key) {
        let mut remove_subtype = false;
        if let Some(Value::Array(by_key)) = by_subtype.get_mut(&st_key) {
            by_key.remove(&mk_key);
            if by_key.is_empty() {
                remove_subtype = true;
            }
        }
        if remove_subtype {
            by_subtype.remove(&st_key);
        }
        if by_subtype.is_empty() {
            remove_type = true;
        }
    }
    if remove_type {
        registry.remove(&ot_key);
    }

    true
}

/// wp-includes/meta.php::filter_default_metadata.
pub fn filter_default_metadata<C: MetaApiContext>(
    ctx: &mut C,
    value: Value,
    object_id: i64,
    meta_key: &str,
    single: bool,
    meta_type: &str,
) -> Value {
    if ctx.wp_installing() {
        return value;
    }
    let ot_key = Key::from_bytes(meta_type.as_bytes().to_vec());
    let mut defaults: Vec<(String, PhpArray)> = Vec::new();
    if let Some(Value::Array(by_subtype)) = ctx.meta_registry().keys.get(&ot_key) {
        for (st_k, meta_data) in by_subtype.iter() {
            let st_name = match st_k {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(n) => n.to_string(),
            };
            if let Value::Array(md) = meta_data {
                for (mk_k, args_v) in md.iter() {
                    let mk_name = match mk_k {
                        Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                        Key::Int(n) => n.to_string(),
                    };
                    if mk_name == meta_key
                        && let Value::Array(args_arr) = args_v
                        && args_arr
                            .get(&Key::from_bytes(b"default".to_vec()))
                            .is_some()
                    {
                        defaults.push((st_name.clone(), args_arr.clone()));
                    }
                }
            }
        }
    }
    if defaults.is_empty() {
        return value;
    }

    let metadata = if let Some((_, m)) = defaults.iter().find(|(st, _)| st.is_empty()) {
        m.clone()
    } else {
        let sub_type = get_object_subtype(ctx, meta_type, object_id);
        match defaults.iter().find(|(st, _)| st == &sub_type) {
            Some((_, m)) => m.clone(),
            None => return value,
        }
    };

    let def = metadata
        .get_bytes(b"default")
        .cloned()
        .unwrap_or(Value::Null);
    if single {
        def
    } else {
        let mut arr = PhpArray::new();
        arr.insert(Key::Int(0), def);
        Value::Array(arr)
    }
}

/// wp-includes/meta.php::get_metadata_default.
pub fn get_metadata_default<C: MetaApiContext>(
    ctx: &mut C,
    meta_type: &str,
    object_id: i64,
    meta_key: &str,
    single: bool,
) -> Value {
    let initial = if single {
        s("")
    } else {
        Value::Array(PhpArray::new())
    };
    let mut value = apply_filters(
        ctx,
        &format!("default_{meta_type}_metadata"),
        initial,
        &[
            Value::Int(object_id),
            s(meta_key),
            Value::Bool(single),
            s(meta_type),
        ],
    );
    if !single && !is_wp_numeric_array(&value) {
        let mut arr = PhpArray::new();
        arr.insert(Key::Int(0), value);
        value = Value::Array(arr);
    }
    value
}

/// wp-includes/meta.php::update_meta_cache.
pub fn update_meta_cache<C: MetaApiContext>(
    ctx: &mut C,
    meta_type: &Value,
    object_ids: &Value,
) -> Value {
    let Some(mt) = value_as_meta_type(meta_type) else {
        return Value::Bool(false);
    };
    if is_php_empty(object_ids) {
        return Value::Bool(false);
    }
    if _get_meta_table(ctx, &mt).is_none() {
        return Value::Bool(false);
    }

    let ids: Vec<i64> = match object_ids {
        Value::Array(arr) => arr.iter().map(|(_, v)| php_intval(v)).collect(),
        other => {
            let raw = String::from_utf8_lossy(&php_to_string_bytes(other)).into_owned();
            let cleaned: String = raw
                .chars()
                .filter(|c| c.is_ascii_digit() || *c == ',')
                .collect();
            cleaned
                .split(',')
                .map(|part| part.parse::<i64>().unwrap_or(0))
                .collect()
        }
    };

    let mut ids_arr = PhpArray::new();
    for (idx, id) in ids.iter().enumerate() {
        ids_arr.insert(Key::Int(idx as i64), Value::Int(*id));
    }
    let check = apply_filters(
        ctx,
        &format!("update_{mt}_metadata_cache"),
        Value::Null,
        &[Value::Array(ids_arr)],
    );
    if !matches!(check, Value::Null) {
        return Value::Bool(check.to_bool());
    }

    let cache_group = format!("{mt}_meta");
    let mut non_cached_ids: Vec<i64> = Vec::new();
    let mut cache = PhpArray::new();

    for &id in &ids {
        let key_val = Value::Int(id);
        let lookup = ctx
            .object_cache()
            .get(&key_val, cache_group.as_bytes(), false);
        match lookup {
            Ok(l) if l.found && !matches!(l.value, Value::Bool(false)) => {
                cache.insert(Key::Int(id), l.value);
            }
            _ => {
                non_cached_ids.push(id);
            }
        }
    }

    if non_cached_ids.is_empty() {
        return Value::Array(cache);
    }

    let rows = ctx.meta_select_for_objects(&mt, &non_cached_ids);
    for row in rows {
        let mpid = Key::Int(row.object_id);
        let mkey = Key::from_bytes(row.meta_key);
        if !matches!(cache.get(&mpid), Some(Value::Array(_))) {
            cache.insert(mpid.clone(), Value::Array(PhpArray::new()));
        }
        if let Some(Value::Array(obj_map)) = cache.get_mut(&mpid) {
            if !matches!(obj_map.get(&mkey), Some(Value::Array(_))) {
                obj_map.insert(mkey.clone(), Value::Array(PhpArray::new()));
            }
            if let Some(Value::Array(vals)) = obj_map.get_mut(&mkey) {
                let next = vals.iter().count() as i64;
                vals.insert(Key::Int(next), Value::String(row.meta_value));
            }
        }
    }

    for &id in &non_cached_ids {
        let k = Key::Int(id);
        if cache.get(&k).is_none() {
            cache.insert(k.clone(), Value::Array(PhpArray::new()));
        }
        if let Some(entry) = cache.get(&k).cloned() {
            let _ = ctx
                .object_cache()
                .add(&Value::Int(id), entry, cache_group.as_bytes(), 0);
        }
    }

    Value::Array(cache)
}

fn php_intval(value: &Value) -> i64 {
    match value {
        Value::Int(n) => *n,
        Value::Float(f) => *f as i64,
        Value::Bool(b) => i64::from(*b),
        Value::String(b) => {
            let s = String::from_utf8_lossy(b);
            let t = s.trim_start();
            let mut end = 0;
            let bytes = t.as_bytes();
            if end < bytes.len() && (bytes[end] == b'+' || bytes[end] == b'-') {
                end += 1;
            }
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
            t[..end].parse::<i64>().unwrap_or(0)
        }
        Value::Array(a) => i64::from(!a.is_empty()),
        Value::Object { .. } => 1,
        Value::Null => 0,
    }
}

/// wp-includes/meta.php::get_metadata_raw.
pub fn get_metadata_raw<C: MetaApiContext>(
    ctx: &mut C,
    meta_type: &Value,
    object_id: &Value,
    meta_key: &str,
    single: bool,
) -> Value {
    let Some(mt) = value_as_meta_type(meta_type) else {
        return Value::Bool(false);
    };
    if !is_php_numeric(object_id) {
        return Value::Bool(false);
    }
    let oid = php_absint(object_id);
    if oid == 0 {
        return Value::Bool(false);
    }

    let check = apply_filters(
        ctx,
        &format!("get_{mt}_metadata"),
        Value::Null,
        &[Value::Int(oid), s(meta_key), Value::Bool(single), s(&mt)],
    );
    if !matches!(check, Value::Null) {
        if single && let Value::Array(arr) = check {
            return arr.get(&Key::Int(0)).cloned().unwrap_or(Value::Null);
        }
        return check;
    }

    let cache_group = format!("{mt}_meta");
    let cached = ctx
        .object_cache()
        .get(&Value::Int(oid), cache_group.as_bytes(), false)
        .ok()
        .filter(|l| l.found)
        .map(|l| l.value)
        .unwrap_or(Value::Bool(false));

    let meta_cache = if is_php_empty(&cached) {
        let mut one = PhpArray::new();
        one.insert(Key::Int(0), Value::Int(oid));
        match update_meta_cache(ctx, &s(&mt), &Value::Array(one)) {
            Value::Array(all) => all.get(&Key::Int(oid)).cloned().unwrap_or(Value::Null),
            _ => Value::Null,
        }
    } else {
        cached
    };

    if meta_key.is_empty() || meta_key == "0" {
        return meta_cache;
    }

    if let Value::Array(ref map) = meta_cache
        && let Some(Value::Array(vals)) = map.get_bytes(meta_key.as_bytes())
    {
        if single {
            let first = vals.get(&Key::Int(0)).cloned().unwrap_or(Value::Null);
            return maybe_unserialize(&first);
        } else {
            let mut out = PhpArray::new();
            for (k, v) in vals.iter() {
                out.insert(k.clone(), maybe_unserialize(v));
            }
            return Value::Array(out);
        }
    }

    Value::Null
}

/// wp-includes/meta.php::get_metadata.
pub fn get_metadata<C: MetaApiContext>(
    ctx: &mut C,
    meta_type: &Value,
    object_id: &Value,
    meta_key: &str,
    single: bool,
) -> Value {
    let value = get_metadata_raw(ctx, meta_type, object_id, meta_key, single);
    if !matches!(value, Value::Null) {
        return value;
    }
    let mt = value_as_meta_type(meta_type).unwrap_or_default();
    let oid = php_absint(object_id);
    get_metadata_default(ctx, &mt, oid, meta_key, single)
}

/// wp-includes/meta.php::get_registered_metadata.
pub fn get_registered_metadata<C: MetaApiContext>(
    ctx: &mut C,
    object_type: &str,
    object_id: i64,
    meta_key: &str,
) -> Value {
    let mut object_subtype = get_object_subtype(ctx, object_type, object_id);

    if !meta_key.is_empty() && meta_key != "0" {
        if !object_subtype.is_empty()
            && !registered_meta_key_exists(ctx, object_type, meta_key, &object_subtype)
        {
            object_subtype.clear();
        }
        if !registered_meta_key_exists(ctx, object_type, meta_key, &object_subtype) {
            return Value::Bool(false);
        }
        let meta_keys = get_registered_meta_keys(ctx, object_type, &object_subtype);
        let single = match meta_keys.get_bytes(meta_key.as_bytes()) {
            Some(Value::Array(data)) => data.get_bytes(b"single").is_some_and(Value::to_bool),
            _ => false,
        };
        return get_metadata(
            ctx,
            &s(object_type),
            &Value::Int(object_id),
            meta_key,
            single,
        );
    }

    let data = get_metadata(ctx, &s(object_type), &Value::Int(object_id), "", false);
    if is_php_empty(&data) {
        return Value::Array(PhpArray::new());
    }
    let Value::Array(data_arr) = data else {
        return Value::Array(PhpArray::new());
    };

    let mut meta_keys = get_registered_meta_keys(ctx, object_type, "");
    if !object_subtype.is_empty() {
        let sub_keys = get_registered_meta_keys(ctx, object_type, &object_subtype);
        for (k, v) in sub_keys.iter() {
            meta_keys.insert(k.clone(), v.clone());
        }
    }

    let mut out = PhpArray::new();
    for (k, v) in data_arr.iter() {
        if meta_keys.get(k).is_some() {
            out.insert(k.clone(), v.clone());
        }
    }
    Value::Array(out)
}

/// wp-includes/meta.php::metadata_exists.
pub fn metadata_exists<C: MetaApiContext>(
    ctx: &mut C,
    meta_type: &Value,
    object_id: &Value,
    meta_key: &str,
) -> bool {
    let Some(mt) = value_as_meta_type(meta_type) else {
        return false;
    };
    if !is_php_numeric(object_id) {
        return false;
    }
    let oid = php_absint(object_id);
    if oid == 0 {
        return false;
    }

    let check = apply_filters(
        ctx,
        &format!("get_{mt}_metadata"),
        Value::Null,
        &[Value::Int(oid), s(meta_key), Value::Bool(true), s(&mt)],
    );
    if !matches!(check, Value::Null) {
        return check.to_bool();
    }

    let cache_group = format!("{mt}_meta");
    let cached = ctx
        .object_cache()
        .get(&Value::Int(oid), cache_group.as_bytes(), false)
        .ok()
        .filter(|l| l.found)
        .map(|l| l.value)
        .unwrap_or(Value::Bool(false));

    let meta_cache = if is_php_empty(&cached) {
        let mut one = PhpArray::new();
        one.insert(Key::Int(0), Value::Int(oid));
        match update_meta_cache(ctx, &s(&mt), &Value::Array(one)) {
            Value::Array(all) => all.get(&Key::Int(oid)).cloned().unwrap_or(Value::Null),
            _ => Value::Null,
        }
    } else {
        cached
    };

    match meta_cache {
        Value::Array(map) => map
            .get_bytes(meta_key.as_bytes())
            .is_some_and(|v| !matches!(v, Value::Null)),
        _ => false,
    }
}

fn parse_valid_mid(meta_id: &Value) -> Option<i64> {
    let f = php_numeric_to_f64(meta_id)?;
    if f.floor() != f {
        return None;
    }
    let id = f as i64;
    if id <= 0 {
        return None;
    }
    Some(id)
}

/// wp-includes/meta.php::get_metadata_by_mid.
pub fn get_metadata_by_mid<C: MetaApiContext>(
    ctx: &mut C,
    meta_type: &Value,
    meta_id: &Value,
) -> Value {
    let Some(mt) = value_as_meta_type(meta_type) else {
        return Value::Bool(false);
    };
    let Some(mid) = parse_valid_mid(meta_id) else {
        return Value::Bool(false);
    };
    if _get_meta_table(ctx, &mt).is_none() {
        return Value::Bool(false);
    }

    let check = apply_filters(
        ctx,
        &format!("get_{mt}_metadata_by_mid"),
        Value::Null,
        &[Value::Int(mid)],
    );
    if !matches!(check, Value::Null) {
        return check;
    }

    let Some(row) = ctx.meta_select_by_mid(&mt, mid) else {
        return Value::Bool(false);
    };

    let id_col = id_column_for(&mt);
    let obj_col = object_column_for(&mt);
    let unserialized = maybe_unserialize(&Value::String(row.meta_value));

    let mut props = PhpArray::new();
    props.insert(
        Key::from_bytes(id_col.as_bytes().to_vec()),
        s(&row.meta_id.to_string()),
    );
    props.insert(
        Key::from_bytes(obj_col.as_bytes().to_vec()),
        s(&row.object_id.to_string()),
    );
    props.insert(
        Key::from_bytes(b"meta_key".to_vec()),
        Value::String(row.meta_key),
    );
    props.insert(Key::from_bytes(b"meta_value".to_vec()), unserialized);
    Value::Object {
        class: "stdClass".into(),
        properties: props,
    }
}

/// wp-includes/meta.php::update_metadata_by_mid.
pub fn update_metadata_by_mid<C: MetaApiContext>(
    ctx: &mut C,
    meta_type: &Value,
    meta_id: &Value,
    meta_value: Value,
    meta_key: Value,
) -> bool {
    let Some(mt) = value_as_meta_type(meta_type) else {
        return false;
    };
    let Some(mid) = parse_valid_mid(meta_id) else {
        return false;
    };
    if _get_meta_table(ctx, &mt).is_none() {
        return false;
    }

    let column = object_column_for(&mt);

    let check = apply_filters(
        ctx,
        &format!("update_{mt}_metadata_by_mid"),
        Value::Null,
        &[Value::Int(mid), meta_value.clone(), meta_key.clone()],
    );
    if !matches!(check, Value::Null) {
        return check.to_bool();
    }

    let meta = get_metadata_by_mid(ctx, &s(&mt), &Value::Int(mid));
    let Value::Object { properties, .. } = meta else {
        return false;
    };

    let original_key = properties
        .get_bytes(b"meta_key")
        .map(php_to_string_bytes)
        .unwrap_or_default();
    let object_id_val = properties
        .get_bytes(column.as_bytes())
        .cloned()
        .unwrap_or(Value::Null);
    let object_id_int = php_intval(&object_id_val);

    let final_key: Vec<u8> = match meta_key {
        Value::Bool(false) => original_key,
        Value::String(b) => b,
        _ => return false,
    };

    let meta_subtype = get_object_subtype(ctx, &mt, object_id_int);
    let raw_meta_value = meta_value.clone();
    let sanitized = sanitize_meta(ctx, &final_key, meta_value, &mt, &meta_subtype);
    let serialized_val = maybe_serialize(&sanitized);
    let serialized_bytes = php_to_string_bytes(&serialized_val);

    do_action(
        ctx,
        &format!("update_{mt}_meta"),
        &[
            Value::Int(mid),
            object_id_val.clone(),
            Value::String(final_key.clone()),
            raw_meta_value.clone(),
        ],
    );
    if mt == "post" {
        do_action(
            ctx,
            "update_postmeta",
            &[
                Value::Int(mid),
                object_id_val.clone(),
                Value::String(final_key.clone()),
                serialized_val.clone(),
            ],
        );
    }

    if !ctx.meta_update_by_mid(&mt, mid, &final_key, &serialized_bytes) {
        return false;
    }

    let cache_group = format!("{mt}_meta");
    let _ = ctx
        .object_cache()
        .delete(&object_id_val, cache_group.as_bytes());

    do_action(
        ctx,
        &format!("updated_{mt}_meta"),
        &[
            Value::Int(mid),
            object_id_val.clone(),
            Value::String(final_key.clone()),
            raw_meta_value,
        ],
    );
    if mt == "post" {
        do_action(
            ctx,
            "updated_postmeta",
            &[
                Value::Int(mid),
                object_id_val,
                Value::String(final_key),
                serialized_val,
            ],
        );
    }

    true
}

/// wp-includes/meta.php::delete_metadata_by_mid.
pub fn delete_metadata_by_mid<C: MetaApiContext>(
    ctx: &mut C,
    meta_type: &Value,
    meta_id: &Value,
) -> bool {
    let Some(mt) = value_as_meta_type(meta_type) else {
        return false;
    };
    let Some(mid) = parse_valid_mid(meta_id) else {
        return false;
    };
    if _get_meta_table(ctx, &mt).is_none() {
        return false;
    }

    let column = object_column_for(&mt);

    let check = apply_filters(
        ctx,
        &format!("delete_{mt}_metadata_by_mid"),
        Value::Null,
        &[Value::Int(mid)],
    );
    if !matches!(check, Value::Null) {
        return check.to_bool();
    }

    let meta = get_metadata_by_mid(ctx, &s(&mt), &Value::Int(mid));
    let Value::Object { properties, .. } = meta else {
        return false;
    };

    let object_id = properties
        .get_bytes(column.as_bytes())
        .map(php_intval)
        .unwrap_or(0);
    let mkey = properties
        .get_bytes(b"meta_key")
        .cloned()
        .unwrap_or_else(|| s(""));
    let mval = properties
        .get_bytes(b"meta_value")
        .cloned()
        .unwrap_or(Value::Null);

    let mut ids_arr = PhpArray::new();
    ids_arr.insert(Key::Int(0), Value::Int(mid));
    let args = [Value::Array(ids_arr), Value::Int(object_id), mkey, mval];

    do_action(ctx, &format!("delete_{mt}_meta"), &args);
    if mt == "post" || mt == "comment" {
        do_action(ctx, &format!("delete_{mt}meta"), &[Value::Int(mid)]);
    }

    let deleted = ctx.meta_delete_by_mid(&mt, mid);

    let cache_group = format!("{mt}_meta");
    let _ = ctx
        .object_cache()
        .delete(&Value::Int(object_id), cache_group.as_bytes());

    do_action(ctx, &format!("deleted_{mt}_meta"), &args);
    if mt == "post" || mt == "comment" {
        do_action(ctx, &format!("deleted_{mt}meta"), &[Value::Int(mid)]);
    }

    deleted
}

/// wp-includes/meta.php::delete_metadata.
pub fn delete_metadata<C: MetaApiContext>(
    ctx: &mut C,
    meta_type: &Value,
    object_id: &Value,
    meta_key: &Value,
    meta_value: Value,
    delete_all: bool,
) -> bool {
    let Some(mt) = value_as_meta_type(meta_type) else {
        return false;
    };
    if is_php_empty(meta_key) || (!is_php_numeric(object_id) && !delete_all) {
        return false;
    }
    let oid = php_absint(object_id);
    if oid == 0 && !delete_all {
        return false;
    }
    if _get_meta_table(ctx, &mt).is_none() {
        return false;
    }

    let unslashed_key = wp_unslash(meta_key.clone());
    let key_bytes = php_to_string_bytes(&unslashed_key);
    let unslashed_val = wp_unslash(meta_value);

    let check = apply_filters(
        ctx,
        &format!("delete_{mt}_metadata"),
        Value::Null,
        &[
            Value::Int(oid),
            Value::String(key_bytes.clone()),
            unslashed_val.clone(),
            Value::Bool(delete_all),
        ],
    );
    if !matches!(check, Value::Null) {
        return check.to_bool();
    }

    let serialized_val = maybe_serialize(&unslashed_val);
    let value_filter: Option<Vec<u8>> = match &serialized_val {
        Value::Null | Value::Bool(false) => None,
        Value::String(b) if b.is_empty() => None,
        other => Some(php_to_string_bytes(other)),
    };

    let rows = ctx.meta_select_matching(
        &mt,
        if delete_all { None } else { Some(oid) },
        &key_bytes,
        value_filter.as_deref(),
    );
    if rows.is_empty() {
        return false;
    }

    let meta_ids_int: Vec<i64> = rows.iter().map(|r| r.meta_id).collect();
    let mut meta_ids_arr = PhpArray::new();
    for (idx, mid) in meta_ids_int.iter().enumerate() {
        meta_ids_arr.insert(Key::Int(idx as i64), s(&mid.to_string()));
    }
    let meta_ids_val = Value::Array(meta_ids_arr);
    let args = [
        meta_ids_val.clone(),
        Value::Int(oid),
        Value::String(key_bytes),
        unslashed_val,
    ];

    do_action(ctx, &format!("delete_{mt}_meta"), &args);
    if mt == "post" {
        do_action(ctx, "delete_postmeta", std::slice::from_ref(&meta_ids_val));
    }

    let count = ctx.meta_delete_by_mids(&mt, &meta_ids_int);
    if count == 0 {
        return false;
    }

    let cache_group = format!("{mt}_meta");
    if delete_all {
        for r in &rows {
            let _ = ctx
                .object_cache()
                .delete(&Value::Int(r.object_id), cache_group.as_bytes());
        }
    } else {
        let _ = ctx
            .object_cache()
            .delete(&Value::Int(oid), cache_group.as_bytes());
    }

    do_action(ctx, &format!("deleted_{mt}_meta"), &args);
    if mt == "post" {
        do_action(ctx, "deleted_postmeta", &[meta_ids_val]);
    }

    true
}

/// wp-includes/meta.php::add_metadata.
pub fn add_metadata<C: MetaApiContext>(
    ctx: &mut C,
    meta_type: &Value,
    object_id: &Value,
    meta_key: &Value,
    meta_value: Value,
    unique: bool,
) -> Value {
    let Some(mt) = value_as_meta_type(meta_type) else {
        return Value::Bool(false);
    };
    if is_php_empty(meta_key) || !is_php_numeric(object_id) {
        return Value::Bool(false);
    }
    let oid = php_absint(object_id);
    if oid == 0 {
        return Value::Bool(false);
    }
    if _get_meta_table(ctx, &mt).is_none() {
        return Value::Bool(false);
    }

    let meta_subtype = get_object_subtype(ctx, &mt, oid);
    let unslashed_key = wp_unslash(meta_key.clone());
    let key_bytes = php_to_string_bytes(&unslashed_key);
    let unslashed_val = wp_unslash(meta_value);
    let sanitized_val = sanitize_meta(ctx, &key_bytes, unslashed_val, &mt, &meta_subtype);

    let check = apply_filters(
        ctx,
        &format!("add_{mt}_metadata"),
        Value::Null,
        &[
            Value::Int(oid),
            Value::String(key_bytes.clone()),
            sanitized_val.clone(),
            Value::Bool(unique),
        ],
    );
    if !matches!(check, Value::Null) {
        return check;
    }

    if unique
        && !ctx
            .meta_select_matching(&mt, Some(oid), &key_bytes, None)
            .is_empty()
    {
        return Value::Bool(false);
    }

    let raw_meta_value = sanitized_val;
    let serialized_val = maybe_serialize(&raw_meta_value);
    let serialized_bytes = php_to_string_bytes(&serialized_val);

    do_action(
        ctx,
        &format!("add_{mt}_meta"),
        &[
            Value::Int(oid),
            Value::String(key_bytes.clone()),
            raw_meta_value.clone(),
        ],
    );

    let Some(mid) = ctx.meta_insert(&mt, oid, &key_bytes, &serialized_bytes) else {
        return Value::Bool(false);
    };

    let cache_group = format!("{mt}_meta");
    let _ = ctx
        .object_cache()
        .delete(&Value::Int(oid), cache_group.as_bytes());

    do_action(
        ctx,
        &format!("added_{mt}_meta"),
        &[
            Value::Int(mid),
            Value::Int(oid),
            Value::String(key_bytes),
            raw_meta_value,
        ],
    );

    Value::Int(mid)
}

/// wp-includes/meta.php::update_metadata.
pub fn update_metadata<C: MetaApiContext>(
    ctx: &mut C,
    meta_type: &Value,
    object_id: &Value,
    meta_key: &Value,
    meta_value: Value,
    prev_value: Value,
) -> Value {
    let Some(mt) = value_as_meta_type(meta_type) else {
        return Value::Bool(false);
    };
    if is_php_empty(meta_key) || !is_php_numeric(object_id) {
        return Value::Bool(false);
    }
    let oid = php_absint(object_id);
    if oid == 0 {
        return Value::Bool(false);
    }
    if _get_meta_table(ctx, &mt).is_none() {
        return Value::Bool(false);
    }

    let meta_subtype = get_object_subtype(ctx, &mt, oid);
    let raw_meta_key = meta_key.clone();
    let unslashed_key = wp_unslash(meta_key.clone());
    let key_bytes = php_to_string_bytes(&unslashed_key);
    let passed_value = meta_value.clone();
    let unslashed_val = wp_unslash(meta_value);
    let sanitized_val = sanitize_meta(ctx, &key_bytes, unslashed_val, &mt, &meta_subtype);

    let check = apply_filters(
        ctx,
        &format!("update_{mt}_metadata"),
        Value::Null,
        &[
            Value::Int(oid),
            Value::String(key_bytes.clone()),
            sanitized_val.clone(),
            prev_value.clone(),
        ],
    );
    if !matches!(check, Value::Null) {
        return Value::Bool(check.to_bool());
    }

    if is_php_empty(&prev_value) {
        let old_value = get_metadata_raw(
            ctx,
            &s(&mt),
            &Value::Int(oid),
            &String::from_utf8_lossy(&key_bytes),
            false,
        );
        if let Value::Array(arr) = old_value
            && arr.iter().count() == 1
            && arr.get(&Key::Int(0)) == Some(&sanitized_val)
        {
            return Value::Bool(false);
        }
    }

    let existing = ctx.meta_select_matching(&mt, Some(oid), &key_bytes, None);
    if existing.is_empty() {
        return add_metadata(
            ctx,
            meta_type,
            object_id,
            &raw_meta_key,
            passed_value,
            false,
        );
    }

    let raw_meta_value = sanitized_val;
    let serialized_val = maybe_serialize(&raw_meta_value);
    let serialized_bytes = php_to_string_bytes(&serialized_val);

    let prev_filter: Option<Vec<u8>> = if !is_php_empty(&prev_value) {
        let ser_prev = maybe_serialize(&prev_value);
        Some(php_to_string_bytes(&ser_prev))
    } else {
        None
    };

    let meta_ids: Vec<i64> = existing.iter().map(|r| r.meta_id).collect();
    for &mid in &meta_ids {
        do_action(
            ctx,
            &format!("update_{mt}_meta"),
            &[
                Value::Int(mid),
                Value::Int(oid),
                Value::String(key_bytes.clone()),
                raw_meta_value.clone(),
            ],
        );
        if mt == "post" {
            do_action(
                ctx,
                "update_postmeta",
                &[
                    Value::Int(mid),
                    Value::Int(oid),
                    Value::String(key_bytes.clone()),
                    serialized_val.clone(),
                ],
            );
        }
    }

    let updated = ctx.meta_update_matching(
        &mt,
        oid,
        &key_bytes,
        &serialized_bytes,
        prev_filter.as_deref(),
    );
    if updated.is_none_or(|n| n == 0) {
        return Value::Bool(false);
    }

    let cache_group = format!("{mt}_meta");
    let _ = ctx
        .object_cache()
        .delete(&Value::Int(oid), cache_group.as_bytes());

    for &mid in &meta_ids {
        do_action(
            ctx,
            &format!("updated_{mt}_meta"),
            &[
                Value::Int(mid),
                Value::Int(oid),
                Value::String(key_bytes.clone()),
                raw_meta_value.clone(),
            ],
        );
        if mt == "post" {
            do_action(
                ctx,
                "updated_postmeta",
                &[
                    Value::Int(mid),
                    Value::Int(oid),
                    Value::String(key_bytes.clone()),
                    serialized_val.clone(),
                ],
            );
        }
    }

    Value::Bool(true)
}
