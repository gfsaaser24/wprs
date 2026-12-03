//! Port of `wp-includes/class-wp-view-config-data.php` (`WP_View_Config_Data`).

use serde_json::{Map, Value as Json};
use std::collections::HashMap;

use crate::{HookContext, apply_filters};
use wprs_php::{Key, PhpArray, Value};

const CLASS: &str = "WP_View_Config_Data";
const HANDLE: &[u8] = b"\0WP_View_Config_Data\0wprs_handle";

#[derive(Default)]
struct ActiveConfigurations {
    next_handle: i64,
    data: HashMap<i64, WpViewConfigData>,
}

/// WordPress `WP_View_Config_Data` class.
#[derive(Debug, Clone)]
pub struct WpViewConfigData {
    config: Map<String, Json>,
    defaults: Map<String, Json>,
}

impl WpViewConfigData {
    pub const LATEST_VERSION: i64 = 1;
    pub const CONFIG_KEYS: &'static [&'static str] =
        &["default_view", "default_layouts", "view_list", "form"];

    /// `WP_View_Config_Data::__construct( array $config )`.
    pub fn new(config: Map<String, Json>) -> Self {
        Self {
            defaults: config.clone(),
            config,
        }
    }

    /// `WP_View_Config_Data::get_data()`.
    pub fn get_data(&self) -> &Map<String, Json> {
        &self.config
    }

    /// `WP_View_Config_Data::apply_filters( $kind, $name )`.
    pub fn apply_filters<C: HookContext>(
        &mut self,
        ctx: &mut C,
        kind: &str,
        name: &str,
    ) -> Map<String, Json> {
        let hook = crate::core_apis_compat::wp_get_entity_view_config_hook_name(kind, name);
        if !ctx.hooks().observes_filter(&hook) {
            ctx.hooks().record_unobserved_filter(&hook);
            return self.filtered_data();
        }

        let mut entity = PhpArray::new();
        entity.insert(
            Key::String(b"kind".to_vec()),
            Value::String(kind.as_bytes().to_vec()),
        );
        entity.insert(
            Key::String(b"name".to_vec()),
            Value::String(name.as_bytes().to_vec()),
        );
        // Value::Object stores a copy of its properties. Keep the editable
        // container in the request so each callback sees the same object.
        let active = ctx.hooks().features.get_mut::<ActiveConfigurations>();
        active.next_handle += 1;
        let handle = active.next_handle;
        active.data.insert(
            handle,
            Self {
                config: std::mem::take(&mut self.config),
                defaults: std::mem::take(&mut self.defaults),
            },
        );
        let mut properties = PhpArray::new();
        properties.insert(Key::from_bytes(HANDLE.to_vec()), Value::Int(handle));
        let argument = Value::Object {
            class: CLASS.into(),
            properties,
        };
        // WordPress discards the filter's final return value.
        apply_filters(ctx, &hook, argument, &[Value::Array(entity)]);
        *self = ctx
            .hooks()
            .features
            .get_mut::<ActiveConfigurations>()
            .data
            .remove(&handle)
            .expect("the view configuration is active until its filter returns");
        self.filtered_data()
    }

    /// Borrows the shared configuration from a view-config filter argument.
    pub fn from_filter_arg<'ctx, C: HookContext>(
        ctx: &'ctx mut C,
        argument: &Value,
    ) -> Option<&'ctx mut Self> {
        let Value::Object { class, properties } = argument else {
            return None;
        };
        if class != CLASS {
            return None;
        }
        let Value::Int(handle) = properties.get(&Key::from_bytes(HANDLE.to_vec()))? else {
            return None;
        };
        ctx.hooks()
            .features
            .get_mut::<ActiveConfigurations>()
            .data
            .get_mut(handle)
    }

    fn filtered_data(&self) -> Map<String, Json> {
        let mut filtered = Map::new();
        for (k, v) in self.get_data() {
            if Self::CONFIG_KEYS.contains(&k.as_str()) {
                filtered.insert(k.clone(), v.clone());
            }
        }
        filtered
    }

    /// `WP_View_Config_Data::set( array $patch, int $version )`.
    pub fn set(&mut self, patch: &Map<String, Json>, version: i64) -> &mut Self {
        self.apply(patch, version, "WP_View_Config_Data::set", "set")
    }

    /// `WP_View_Config_Data::replace( array $patch, int $version )`.
    pub fn replace(&mut self, patch: &Map<String, Json>, version: i64) -> &mut Self {
        self.apply(patch, version, "WP_View_Config_Data::replace", "replace")
    }

    /// `WP_View_Config_Data::merge( array $patch, int $version )`.
    pub fn merge(&mut self, patch: &Map<String, Json>, version: i64) -> &mut Self {
        self.apply(patch, version, "WP_View_Config_Data::merge", "merge")
    }

    /// `WP_View_Config_Data::remove( array $spec, int $version )`.
    pub fn remove(&mut self, spec: &Json, version: i64) -> &mut Self {
        if version <= 0 || version > Self::LATEST_VERSION {
            return self;
        }
        match spec {
            Json::Array(list) => {
                for item in list {
                    let Some(key) = item.as_str() else {
                        continue;
                    };
                    if !Self::CONFIG_KEYS.contains(&key) {
                        continue;
                    }
                    let reset = self
                        .defaults
                        .get(key)
                        .cloned()
                        .unwrap_or_else(|| Json::Array(Vec::new()));
                    self.config.insert(key.to_string(), reset);
                }
            }
            Json::Object(map) => {
                for (key, subspec) in map {
                    if !Self::CONFIG_KEYS.contains(&key.as_str()) {
                        continue;
                    }
                    if let Some(current) = self.config.get(key).cloned() {
                        let pruned = self.remove_properties(current, subspec);
                        self.config.insert(key.clone(), pruned);
                    }
                }
            }
            _ => {}
        }
        self
    }

    /// `WP_View_Config_Data::apply( array $patch, int $version, $method, $mode )`.
    pub fn apply(
        &mut self,
        patch: &Map<String, Json>,
        version: i64,
        _method: &str,
        mode: &str,
    ) -> &mut Self {
        if version <= 0 || version > Self::LATEST_VERSION {
            return self;
        }
        for (key, value) in patch {
            if !Self::CONFIG_KEYS.contains(&key.as_str()) {
                continue;
            }
            if value.is_null() {
                let reset = self
                    .defaults
                    .get(key)
                    .cloned()
                    .unwrap_or_else(|| Json::Array(Vec::new()));
                self.config.insert(key.clone(), reset);
                continue;
            }
            let updated = if mode == "set" {
                self.strip_nulls(value)
            } else {
                let current = self
                    .config
                    .get(key)
                    .cloned()
                    .unwrap_or_else(|| Json::Array(Vec::new()));
                self.merge_properties(current, value, mode == "replace")
            };
            self.config.insert(key.clone(), updated);
        }
        self
    }

    /// `WP_View_Config_Data::strip_nulls( $value )`.
    pub fn strip_nulls(&self, value: &Json) -> Json {
        match value {
            Json::Array(list) => {
                let out: Vec<Json> = list
                    .iter()
                    .filter(|item| !item.is_null())
                    .map(|item| self.strip_nulls(item))
                    .collect();
                Json::Array(out)
            }
            Json::Object(map) => {
                let mut out = Map::new();
                for (k, v) in map {
                    if !v.is_null() {
                        out.insert(k.clone(), self.strip_nulls(v));
                    }
                }
                Json::Object(out)
            }
            other => other.clone(),
        }
    }

    /// `WP_View_Config_Data::merge_properties( $current, $incoming, $replace_lists )`.
    pub fn merge_properties(&self, current: Json, incoming: &Json, replace_lists: bool) -> Json {
        match incoming {
            Json::Array(inc_list) => {
                let cur_is_nonempty_map = matches!(&current, Json::Object(m) if !m.is_empty());
                if !inc_list.is_empty() && cur_is_nonempty_map {
                    return current;
                }
                if replace_lists {
                    return self.strip_nulls(incoming);
                }
                if inc_list.is_empty() {
                    return current;
                }
                let cur_list = match current {
                    Json::Array(l) => l,
                    _ => Vec::new(),
                };
                Json::Array(self.merge_list_by_identity(cur_list, inc_list))
            }
            Json::Object(inc_map) => {
                if inc_map.is_empty() {
                    if replace_lists {
                        return Json::Array(Vec::new());
                    }
                    return current;
                }
                let cur_is_nonempty_list = matches!(&current, Json::Array(l) if !l.is_empty());
                if cur_is_nonempty_list {
                    return current;
                }
                let mut result = match current {
                    Json::Object(m) => m,
                    _ => Map::new(),
                };
                for (k, v) in inc_map {
                    if v.is_null() {
                        result.remove(k);
                        continue;
                    }
                    let existing = result
                        .get(k)
                        .cloned()
                        .unwrap_or_else(|| Json::Array(Vec::new()));
                    let merged = self.merge_properties(existing, v, replace_lists);
                    result.insert(k.clone(), merged);
                }
                Json::Object(result)
            }
            scalar => scalar.clone(),
        }
    }

    /// `WP_View_Config_Data::remove_properties( $current, $spec )`.
    pub fn remove_properties(&self, current: Json, spec: &Json) -> Json {
        match current {
            Json::Array(mut list) => match spec {
                Json::Array(names) => {
                    for name in names {
                        if let Some(id) = json_scalar_string(name) {
                            list = self.remove_list_member(list, &id);
                        }
                    }
                    Json::Array(list)
                }
                Json::Object(map) => {
                    for (name, subspec) in map {
                        for member in &mut list {
                            if self.list_item_identity(member).as_deref() == Some(name.as_str()) {
                                let prev = std::mem::replace(member, Json::Null);
                                *member = self.remove_properties(prev, subspec);
                                break;
                            }
                        }
                    }
                    Json::Array(list)
                }
                _ => Json::Array(list),
            },
            Json::Object(mut map) => match spec {
                Json::Array(names) => {
                    for name in names {
                        if let Some(k) = json_scalar_string(name) {
                            map.remove(&k);
                        }
                    }
                    Json::Object(map)
                }
                Json::Object(submap) => {
                    for (name, subspec) in submap {
                        if let Some(existing) = map.get(name).cloned() {
                            let pruned = self.remove_properties(existing, subspec);
                            map.insert(name.clone(), pruned);
                        }
                    }
                    Json::Object(map)
                }
                _ => Json::Object(map),
            },
            other => other,
        }
    }

    /// `WP_View_Config_Data::remove_list_member( array $members, $identity )`.
    pub fn remove_list_member(&self, mut members: Vec<Json>, identity: &str) -> Vec<Json> {
        if let Some(pos) = members
            .iter()
            .position(|m| self.list_item_identity(m).as_deref() == Some(identity))
        {
            members.remove(pos);
        }
        members
    }

    /// `WP_View_Config_Data::merge_list_by_identity( array $current, array $incoming )`.
    pub fn merge_list_by_identity(&self, mut current: Vec<Json>, incoming: &[Json]) -> Vec<Json> {
        for item in incoming {
            if item.is_null() {
                continue;
            }
            let identity = self.list_item_identity(item);
            let found = identity.as_deref().and_then(|id| {
                current
                    .iter()
                    .position(|ex| self.list_item_identity(ex).as_deref() == Some(id))
            });
            match found {
                None => current.push(self.strip_nulls(item)),
                Some(idx) => {
                    let prev = std::mem::replace(&mut current[idx], Json::Null);
                    current[idx] = self.merge_properties(prev, item, false);
                }
            }
        }
        current
    }

    /// `WP_View_Config_Data::list_item_identity( $item )`.
    pub fn list_item_identity(&self, item: &Json) -> Option<String> {
        if let Some(s) = json_scalar_string(item) {
            return Some(s);
        }
        if let Json::Object(map) = item {
            for key in ["id", "slug", "field"] {
                if let Some(val) = map.get(key)
                    && let Some(s) = json_scalar_string(val)
                {
                    return Some(s);
                }
            }
        }
        None
    }
}

fn json_scalar_string(v: &Json) -> Option<String> {
    match v {
        Json::String(s) => Some(s.clone()),
        Json::Number(n) => Some(n.to_string()),
        Json::Bool(true) => Some("1".into()),
        Json::Bool(false) => Some(String::new()),
        _ => None,
    }
}
