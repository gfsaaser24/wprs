//! Direct ports of the WordPress 7.1.4 Icons API registries, helper functions,
//! and REST controllers:
//!
//! - `wp-includes/class-wp-icon-collections-registry.php`
//! - `wp-includes/class-wp-icons-registry.php`
//! - `wp-includes/icons.php`
//! - `wp-includes/rest-api/endpoints/class-wp-rest-icons-controller.php`
//! - `wp-includes/rest-api/endpoints/class-wp-rest-icon-collections-controller.php`

use crate::{RestContext, RestError};
use indexmap::IndexMap;
use serde::Deserialize;
use std::path::Path;
use wprs_formatting::kses::{KsesContext, kses_context};
use wprs_hooks::{HookContext, do_action};
use wprs_html::tag_processor::{AttributeValue, Query, TagProcessor};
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

fn list_str(items: &[&str]) -> Value {
    let mut arr = PhpArray::new();
    for (i, s) in items.iter().enumerate() {
        arr.insert(Key::Int(i as i64), text(s));
    }
    Value::Array(arr)
}

fn doing_it_wrong<C: HookContext>(ctx: &mut C, function_name: &str, message: &str, version: &str) {
    do_action(
        ctx,
        "doing_it_wrong_run",
        &[text(function_name), text(message), text(version)],
    );
}

fn trigger_error<C: HookContext>(ctx: &mut C, function_name: &str, message: &str) {
    do_action(
        ctx,
        "wp_trigger_error_run",
        &[text(function_name), text(message), Value::Int(1024)], // E_USER_NOTICE = 1024
    );
}

fn wp_error(code: &str, message: &str, status: i64) -> Value {
    let mut errors = PhpArray::new();
    let mut msgs = PhpArray::new();
    msgs.insert(Key::Int(0), text(message));
    put(&mut errors, code, Value::Array(msgs));

    let mut err_data_inner = PhpArray::new();
    put(&mut err_data_inner, "status", Value::Int(status));
    let mut error_data = PhpArray::new();
    put(&mut error_data, code, Value::Array(err_data_inner));

    let mut props = PhpArray::new();
    put(&mut props, "errors", Value::Array(errors));
    put(&mut props, "error_data", Value::Array(error_data));
    Value::Object {
        class: "WP_Error".into(),
        properties: props,
    }
}

/// Validates `/^[a-z0-9](?:[a-z0-9_-]*[a-z0-9])?$/`.
fn is_valid_icon_slug(s: &[u8]) -> bool {
    if s.is_empty() {
        return false;
    }
    let is_alnum = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    if !is_alnum(s[0]) || !is_alnum(s[s.len() - 1]) {
        return false;
    }
    s.iter().all(|&b| is_alnum(b) || b == b'_' || b == b'-')
}

fn php_empty_bytes(b: &[u8]) -> bool {
    b.is_empty() || b == b"0"
}

fn php_stripos(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    haystack
        .windows(needle.len())
        .any(|w| w.eq_ignore_ascii_case(needle))
}

fn php_is_numeric_val(v: &Value) -> Option<i64> {
    match v {
        Value::Int(n) => Some(n.abs()),
        Value::Float(f) => Some((*f as i64).abs()),
        Value::String(b) => {
            let s = std::str::from_utf8(b).ok()?.trim();
            if s.is_empty() {
                return None;
            }
            if let Ok(n) = s.parse::<i64>() {
                Some(n.abs())
            } else if let Ok(f) = s.parse::<f64>()
                && f.is_finite()
            {
                Some((f as i64).abs())
            } else {
                None
            }
        }
        _ => None,
    }
}

/// `wp-includes/class-wp-icon-collections-registry.php::WP_Icon_Collections_Registry`.
#[derive(Debug, Default, Clone)]
pub struct WpIconCollectionsRegistry {
    registered_collections: IndexMap<String, PhpArray>,
}

impl WpIconCollectionsRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// `WP_Icon_Collections_Registry::get_instance()`.
    pub fn get_instance(slot: &mut Option<Self>) -> &mut Self {
        slot.get_or_insert_with(Self::new)
    }

    /// `WP_Icon_Collections_Registry::register( $collection_slug, $collection_properties )`.
    pub fn register<C: HookContext>(
        &mut self,
        ctx: &mut C,
        collection_slug: &Value,
        collection_properties: &Value,
    ) -> bool {
        let Value::String(slug_bytes) = collection_slug else {
            doing_it_wrong(
                ctx,
                "WP_Icon_Collections_Registry::register",
                "Icon collection slug must be a string.",
                "7.1.0",
            );
            return false;
        };

        if !is_valid_icon_slug(slug_bytes) {
            doing_it_wrong(
                ctx,
                "WP_Icon_Collections_Registry::register",
                "Icon collection slug must start and end with a lowercase letter or digit and contain only lowercase letters, digits, hyphens, and underscores.",
                "7.1.0",
            );
            return false;
        }

        let slug = String::from_utf8_lossy(slug_bytes).into_owned();
        if self.is_registered(Some(&slug)) {
            doing_it_wrong(
                ctx,
                "WP_Icon_Collections_Registry::register",
                "Icon collection is already registered.",
                "7.1.0",
            );
            return false;
        }

        let Value::Array(props) = collection_properties else {
            doing_it_wrong(
                ctx,
                "WP_Icon_Collections_Registry::register",
                "Icon collection properties must be an array.",
                "7.1.0",
            );
            return false;
        };

        for (k, _) in props.iter() {
            let key_str = match k {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(n) => n.to_string(),
            };
            if key_str != "label" && key_str != "description" {
                doing_it_wrong(
                    ctx,
                    "WP_Icon_Collections_Registry::register",
                    &format!("Invalid icon collection property: \"{key_str}\"."),
                    "7.1.0",
                );
                return false;
            }
        }

        match props.get_bytes(b"label") {
            Some(Value::String(_)) => {}
            _ => {
                doing_it_wrong(
                    ctx,
                    "WP_Icon_Collections_Registry::register",
                    "Icon collection label must be a string.",
                    "7.1.0",
                );
                return false;
            }
        }

        if let Some(desc) = props.get_bytes(b"description")
            && !matches!(desc, Value::Null | Value::String(_))
        {
            doing_it_wrong(
                ctx,
                "WP_Icon_Collections_Registry::register",
                "Icon collection description must be a string.",
                "7.1.0",
            );
            return false;
        }

        // array_merge( array( 'description' => '' ), $collection_properties, array( 'slug' => $collection_slug ) )
        let mut collection = PhpArray::new();
        put(&mut collection, "description", text(""));
        for (k, v) in props.iter() {
            collection.insert(k.clone(), v.clone());
        }
        put(&mut collection, "slug", text(&slug));

        self.registered_collections.insert(slug, collection);
        true
    }

    /// `WP_Icon_Collections_Registry::unregister( $collection_slug )`.
    pub fn unregister<C: HookContext>(
        &mut self,
        ctx: &mut C,
        icons_registry: &mut WpIconsRegistry,
        collection_slug: &str,
    ) -> bool {
        if !self.is_registered(Some(collection_slug)) {
            doing_it_wrong(
                ctx,
                "WP_Icon_Collections_Registry::unregister",
                &format!("Icon collection \"{collection_slug}\" not found."),
                "7.1.0",
            );
            return false;
        }

        let to_remove: Vec<String> = icons_registry
            .registered_icons
            .iter()
            .filter_map(|(name, icon)| {
                let col = icon.get_bytes(b"collection").and_then(|v| match v {
                    Value::String(b) => Some(b.as_slice()),
                    _ => None,
                });
                if col == Some(collection_slug.as_bytes()) {
                    Some(name.clone())
                } else {
                    None
                }
            })
            .collect();

        for name in to_remove {
            icons_registry.unregister(ctx, &name);
        }

        self.registered_collections.shift_remove(collection_slug);
        true
    }

    /// `WP_Icon_Collections_Registry::get_registered( $collection_slug )`.
    pub fn get_registered(&self, collection_slug: &str) -> Option<&PhpArray> {
        self.registered_collections.get(collection_slug)
    }

    /// `WP_Icon_Collections_Registry::get_all_registered()`.
    pub fn get_all_registered(&self) -> Vec<PhpArray> {
        self.registered_collections.values().cloned().collect()
    }

    /// `WP_Icon_Collections_Registry::is_registered( $collection_slug )`.
    pub fn is_registered(&self, collection_slug: Option<&str>) -> bool {
        collection_slug.is_some_and(|s| self.registered_collections.contains_key(s))
    }
}

/// `wp-includes/class-wp-icons-registry.php::WP_Icons_Registry`.
#[derive(Debug, Default, Clone)]
pub struct WpIconsRegistry {
    registered_icons: IndexMap<String, PhpArray>,
}

impl WpIconsRegistry {
    /// `WP_Icons_Registry::__construct()`.
    pub fn new() -> Self {
        Self::default()
    }

    /// `WP_Icons_Registry::get_instance()`.
    pub fn get_instance(slot: &mut Option<Self>) -> &mut Self {
        slot.get_or_insert_with(Self::new)
    }

    /// `WP_Icons_Registry::sanitize_icon_content( $icon_content )`.
    pub fn sanitize_icon_content<C: KsesContext>(
        &self,
        ctx: &mut C,
        icon_content: &[u8],
    ) -> Vec<u8> {
        let mut svg_attrs = PhpArray::new();
        for a in [
            "class",
            "xmlns",
            "width",
            "height",
            "viewbox",
            "aria-hidden",
            "role",
            "focusable",
        ] {
            put(&mut svg_attrs, a, Value::Bool(true));
        }

        let mut path_attrs = PhpArray::new();
        for a in ["fill", "fill-rule", "d", "transform"] {
            put(&mut path_attrs, a, Value::Bool(true));
        }

        let mut polygon_attrs = PhpArray::new();
        for a in ["fill", "fill-rule", "points", "transform", "focusable"] {
            put(&mut polygon_attrs, a, Value::Bool(true));
        }

        let mut allowed_tags = PhpArray::new();
        put(&mut allowed_tags, "svg", Value::Array(svg_attrs));
        put(&mut allowed_tags, "path", Value::Array(path_attrs));
        put(&mut allowed_tags, "polygon", Value::Array(polygon_attrs));

        kses_context(ctx, icon_content, &Value::Array(allowed_tags)).unwrap_or_default()
    }

    /// `WP_Icons_Registry::register( $icon_name, $icon_properties )`.
    pub fn register<C: KsesContext>(
        &mut self,
        ctx: &mut C,
        collections: &WpIconCollectionsRegistry,
        icon_name: &Value,
        icon_properties: &PhpArray,
    ) -> bool {
        let Value::String(name_bytes) = icon_name else {
            doing_it_wrong(
                ctx,
                "WP_Icons_Registry::register",
                "Icon name must be a string.",
                "7.0.0",
            );
            return false;
        };

        let Some(slash_pos) = name_bytes.iter().position(|&b| b == b'/') else {
            doing_it_wrong(
                ctx,
                "WP_Icons_Registry::register",
                "Icon name must be namespaced in the form \"collection/icon-name\".",
                "7.1.0",
            );
            return false;
        };

        let collection_bytes = &name_bytes[..slash_pos];
        let unqualified_bytes = &name_bytes[slash_pos + 1..];

        if unqualified_bytes.iter().any(|b| b.is_ascii_uppercase()) {
            doing_it_wrong(
                ctx,
                "WP_Icons_Registry::register",
                "Icon names must not contain uppercase characters.",
                "7.1.0",
            );
            return false;
        }

        if !is_valid_icon_slug(unqualified_bytes) {
            doing_it_wrong(
                ctx,
                "WP_Icons_Registry::register",
                "Icon names must start and end with a lowercase letter or digit and contain only lowercase letters, digits, hyphens, and underscores.",
                "7.1.0",
            );
            return false;
        }

        for (k, _) in icon_properties.iter() {
            let key_str = match k {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(n) => n.to_string(),
            };
            if key_str != "label" && key_str != "content" && key_str != "file_path" {
                doing_it_wrong(
                    ctx,
                    "WP_Icons_Registry::register",
                    &format!("Invalid icon property: \"{key_str}\"."),
                    "7.0.0",
                );
                return false;
            }
        }

        let collection = String::from_utf8_lossy(collection_bytes).into_owned();
        if !collections.is_registered(Some(&collection)) {
            doing_it_wrong(
                ctx,
                "WP_Icons_Registry::register",
                &format!("Icon collection \"{collection}\" is not registered."),
                "7.1.0",
            );
            return false;
        }

        match icon_properties.get_bytes(b"label") {
            Some(Value::String(_)) => {}
            _ => {
                doing_it_wrong(
                    ctx,
                    "WP_Icons_Registry::register",
                    "Icon label must be a string.",
                    "7.0.0",
                );
                return false;
            }
        }

        let has_content =
            matches!(icon_properties.get_bytes(b"content"), Some(v) if !matches!(v, Value::Null));
        let has_file_path =
            matches!(icon_properties.get_bytes(b"file_path"), Some(v) if !matches!(v, Value::Null));
        if (!has_content && !has_file_path) || (has_content && has_file_path) {
            doing_it_wrong(
                ctx,
                "WP_Icons_Registry::register",
                "Icons must provide either `content` or `file_path`.",
                "7.0.0",
            );
            return false;
        }

        let mut props = icon_properties.clone();
        if has_content {
            let Some(Value::String(raw_content)) = icon_properties.get_bytes(b"content") else {
                doing_it_wrong(
                    ctx,
                    "WP_Icons_Registry::register",
                    "Icon content must be a string.",
                    "7.0.0",
                );
                return false;
            };

            let sanitized = self.sanitize_icon_content(ctx, raw_content);
            if php_empty_bytes(&sanitized) {
                doing_it_wrong(
                    ctx,
                    "WP_Icons_Registry::register",
                    "Icon content does not contain valid SVG markup.",
                    "7.0.0",
                );
                return false;
            }
            put(&mut props, "content", Value::String(sanitized));
        }

        let unqualified = String::from_utf8_lossy(unqualified_bytes);
        let qualified_name = format!("{collection}/{unqualified}");

        if self.is_registered(&qualified_name) {
            doing_it_wrong(
                ctx,
                "WP_Icons_Registry::register",
                "Icon is already registered.",
                "7.1.0",
            );
            return false;
        }

        put(&mut props, "name", text(&qualified_name));
        put(&mut props, "collection", text(&collection));

        self.registered_icons.insert(qualified_name, props);
        true
    }

    /// `WP_Icons_Registry::unregister( $icon_name )`.
    pub fn unregister<C: HookContext>(&mut self, ctx: &mut C, icon_name: &str) -> bool {
        if !self.is_registered(icon_name) {
            doing_it_wrong(
                ctx,
                "WP_Icons_Registry::unregister",
                &format!("Icon \"{icon_name}\" is not registered."),
                "7.1.0",
            );
            return false;
        }
        self.registered_icons.shift_remove(icon_name);
        true
    }

    /// `WP_Icons_Registry::get_content( $icon_name )`.
    pub fn get_content<C: KsesContext>(&mut self, ctx: &mut C, icon_name: &str) -> Option<Vec<u8>> {
        let existing = self
            .registered_icons
            .get(icon_name)
            .and_then(|icon| icon.get_bytes(b"content"))
            .and_then(|v| match v {
                Value::String(b) => Some(b.clone()),
                _ => None,
            });
        if existing.is_some() {
            return existing;
        }

        let file_path_val = self
            .registered_icons
            .get(icon_name)
            .and_then(|icon| icon.get_bytes(b"file_path"))
            .cloned();

        let file_path = match file_path_val {
            Some(Value::String(b)) => Some(String::from_utf8_lossy(&b).into_owned()),
            _ => None,
        };

        let canonical = file_path
            .as_deref()
            .and_then(|p| std::fs::canonicalize(Path::new(p)).ok());

        let valid_bytes = canonical.and_then(|p| {
            let s = p.to_str()?;
            if !s.ends_with(".svg") || !p.is_file() {
                return None;
            }
            std::fs::read(&p).ok()
        });

        let Some(raw) = valid_bytes else {
            trigger_error(
                ctx,
                "WP_Icons_Registry::get_content",
                "Icon file is missing or unreadable.",
            );
            return None;
        };

        let sanitized = self.sanitize_icon_content(ctx, &raw);
        if php_empty_bytes(&sanitized) {
            trigger_error(
                ctx,
                "WP_Icons_Registry::get_content",
                "Icon content does not contain valid SVG markup.",
            );
            return None;
        }

        if let Some(icon) = self.registered_icons.get_mut(icon_name) {
            put(icon, "content", Value::String(sanitized.clone()));
        }
        Some(sanitized)
    }

    /// `WP_Icons_Registry::get_registered_icon( $icon_name )`.
    pub fn get_registered_icon<C: KsesContext>(
        &mut self,
        ctx: &mut C,
        icon_name: &str,
    ) -> Option<PhpArray> {
        if !self.is_registered(icon_name) {
            return None;
        }

        let has_content = self
            .registered_icons
            .get(icon_name)
            .and_then(|i| i.get_bytes(b"content"))
            .is_some_and(|v| !matches!(v, Value::Null));

        let content_val = if has_content {
            self.registered_icons
                .get(icon_name)
                .and_then(|i| i.get_bytes(b"content"))
                .cloned()
                .unwrap_or(Value::Null)
        } else {
            match self.get_content(ctx, icon_name) {
                Some(b) => Value::String(b),
                None => Value::Null,
            }
        };

        let mut icon = self.registered_icons.get(icon_name)?.clone();
        put(&mut icon, "content", content_val);
        Some(icon)
    }

    /// `WP_Icons_Registry::get_registered_icons( $search = '' )`.
    pub fn get_registered_icons<C: KsesContext>(
        &mut self,
        ctx: &mut C,
        search: &str,
    ) -> Vec<PhpArray> {
        let search_bytes = search.as_bytes();
        let filter_active = !php_empty_bytes(search_bytes);

        let names: Vec<String> = self
            .registered_icons
            .iter()
            .filter_map(|(name, icon)| {
                if filter_active {
                    let icon_name = icon
                        .get_bytes(b"name")
                        .map(Value::to_string_bytes)
                        .unwrap_or_default();
                    let icon_label = icon
                        .get_bytes(b"label")
                        .map(Value::to_string_bytes)
                        .unwrap_or_default();
                    if !php_stripos(&icon_name, search_bytes)
                        && !php_stripos(&icon_label, search_bytes)
                    {
                        return None;
                    }
                }
                Some(name.clone())
            })
            .collect();

        let mut out = Vec::with_capacity(names.len());
        for name in names {
            if let Some(icon) = self.get_registered_icon(ctx, &name) {
                out.push(icon);
            }
        }
        out
    }

    /// `WP_Icons_Registry::is_registered( $icon_name )`.
    pub fn is_registered(&self, icon_name: &str) -> bool {
        self.registered_icons.contains_key(icon_name)
    }
}

/// `wp-includes/icons.php::wp_register_icon_collection( $slug, $args )`.
pub fn wp_register_icon_collection<C: HookContext>(
    ctx: &mut C,
    collections: &mut WpIconCollectionsRegistry,
    slug: &Value,
    args: &Value,
) -> bool {
    collections.register(ctx, slug, args)
}

/// `wp-includes/icons.php::wp_unregister_icon_collection( $slug )`.
pub fn wp_unregister_icon_collection<C: HookContext>(
    ctx: &mut C,
    collections: &mut WpIconCollectionsRegistry,
    icons: &mut WpIconsRegistry,
    slug: &str,
) -> bool {
    collections.unregister(ctx, icons, slug)
}

/// `wp-includes/icons.php::wp_register_icon( $icon_name, $args )`.
pub fn wp_register_icon<C: KsesContext>(
    ctx: &mut C,
    icons: &mut WpIconsRegistry,
    collections: &WpIconCollectionsRegistry,
    icon_name: &Value,
    args: &PhpArray,
) -> bool {
    icons.register(ctx, collections, icon_name, args)
}

/// `wp-includes/icons.php::wp_unregister_icon( $icon_name )`.
pub fn wp_unregister_icon<C: HookContext>(
    ctx: &mut C,
    icons: &mut WpIconsRegistry,
    icon_name: &str,
) -> bool {
    icons.unregister(ctx, icon_name)
}

/// `wp-includes/icons.php::_wp_register_default_icon_collections()`.
pub fn _wp_register_default_icon_collections<C: HookContext>(
    ctx: &mut C,
    collections: &mut WpIconCollectionsRegistry,
) {
    let mut args = PhpArray::new();
    put(&mut args, "label", text("WordPress"));
    put(&mut args, "description", text("Default icon collection."));
    wp_register_icon_collection(ctx, collections, &text("core"), &Value::Array(args));
}

#[derive(Deserialize)]
struct PinnedIcon {
    name: String,
    label: String,
    content: String,
}

/// `wp-includes/icons.php::_wp_register_default_icons()`.
pub fn _wp_register_default_icons<C: KsesContext>(
    ctx: &mut C,
    icons: &mut WpIconsRegistry,
    collections: &WpIconCollectionsRegistry,
) {
    let pinned: Vec<PinnedIcon> =
        serde_json::from_str(include_str!("../data/icons.json")).expect("pinned icons");
    for icon in pinned {
        let mut props = PhpArray::new();
        put(&mut props, "label", text(&icon.label));
        put(&mut props, "content", text(&icon.content));
        wp_register_icon(ctx, icons, collections, &text(&icon.name), &props);
    }
}

/// `wp-includes/icons.php::wp_get_icon( $name, $args = array() )`.
pub fn wp_get_icon<C: KsesContext>(
    ctx: &mut C,
    icons: &mut WpIconsRegistry,
    name: &str,
    args: &PhpArray,
) -> Vec<u8> {
    let Some(icon) = icons.get_registered_icon(ctx, name) else {
        return Vec::new();
    };
    let svg = match icon.get_bytes(b"content") {
        Some(Value::String(b)) if !php_empty_bytes(b) => b.clone(),
        _ => return Vec::new(),
    };

    let size_val = args.get_bytes(b"size").cloned().unwrap_or(Value::Int(24));
    let class_bytes = args
        .get_bytes(b"class")
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let label_bytes = args
        .get_bytes(b"label")
        .map(Value::to_string_bytes)
        .unwrap_or_default();

    let mut processor = TagProcessor::new(svg);
    let svg_query = Query {
        tag_name: Some(b"svg".to_vec()),
        ..Query::default()
    };
    if !processor.next_tag(Some(&svg_query)) {
        return Vec::new();
    }

    if let Some(size) = php_is_numeric_val(&size_val) {
        let s = size.to_string();
        processor.set_attribute(b"width", AttributeValue::Text(s.as_bytes().to_vec()));
        processor.set_attribute(b"height", AttributeValue::Text(s.as_bytes().to_vec()));
    }

    if !php_empty_bytes(&class_bytes) {
        let class_str = String::from_utf8_lossy(&class_bytes);
        for cls in class_str.split_whitespace() {
            processor.add_class(cls.as_bytes());
        }
    }

    if !php_empty_bytes(&label_bytes) {
        processor.set_attribute(b"role", AttributeValue::Text(b"img".to_vec()));
        processor.set_attribute(b"aria-label", AttributeValue::Text(label_bytes));
        processor.remove_attribute(b"aria-hidden");
        processor.remove_attribute(b"focusable");
    } else {
        processor.set_attribute(b"aria-hidden", AttributeValue::Text(b"true".to_vec()));
        processor.set_attribute(b"focusable", AttributeValue::Text(b"false".to_vec()));
        processor.remove_attribute(b"role");
        processor.remove_attribute(b"aria-label");
    }

    processor.get_updated_html()
}

fn rest_context_param(default_view: bool) -> PhpArray {
    let mut ctx = PhpArray::new();
    put(
        &mut ctx,
        "description",
        text("Scope under which the request is made; determines fields present in response."),
    );
    put(&mut ctx, "type", text("string"));
    put(&mut ctx, "sanitize_callback", text("sanitize_key"));
    put(
        &mut ctx,
        "validate_callback",
        text("rest_validate_request_arg"),
    );
    put(&mut ctx, "enum", list_str(&["view", "embed", "edit"]));
    if default_view {
        put(&mut ctx, "default", text("view"));
    }
    ctx
}

fn base_collection_params() -> PhpArray {
    let mut page = PhpArray::new();
    put(
        &mut page,
        "description",
        text("Current page of the collection."),
    );
    put(&mut page, "type", text("integer"));
    put(&mut page, "default", Value::Int(1));
    put(&mut page, "sanitize_callback", text("absint"));
    put(
        &mut page,
        "validate_callback",
        text("rest_validate_request_arg"),
    );
    put(&mut page, "minimum", Value::Int(1));

    let mut per_page = PhpArray::new();
    put(
        &mut per_page,
        "description",
        text("Maximum number of items to be returned in result set."),
    );
    put(&mut per_page, "type", text("integer"));
    put(&mut per_page, "default", Value::Int(10));
    put(&mut per_page, "minimum", Value::Int(1));
    put(&mut per_page, "maximum", Value::Int(100));
    put(&mut per_page, "sanitize_callback", text("absint"));
    put(
        &mut per_page,
        "validate_callback",
        text("rest_validate_request_arg"),
    );

    let mut search = PhpArray::new();
    put(
        &mut search,
        "description",
        text("Limit results to those matching a string."),
    );
    put(&mut search, "type", text("string"));
    put(
        &mut search,
        "sanitize_callback",
        text("sanitize_text_field"),
    );
    put(
        &mut search,
        "validate_callback",
        text("rest_validate_request_arg"),
    );

    let mut params = PhpArray::new();
    put(
        &mut params,
        "context",
        Value::Array(rest_context_param(true)),
    );
    put(&mut params, "page", Value::Array(page));
    put(&mut params, "per_page", Value::Array(per_page));
    put(&mut params, "search", Value::Array(search));
    params
}

fn field_included(field: &str, request: &PhpArray) -> bool {
    let Some(fields_val) = request.get_bytes(b"_fields") else {
        return true;
    };
    let s = String::from_utf8_lossy(&fields_val.to_string_bytes()).into_owned();
    if s.is_empty() {
        return true;
    }
    s.split(',').any(|part| {
        let p = part.trim();
        p == field || p.starts_with(&format!("{field}."))
    })
}

/// `wp-includes/rest-api/endpoints/class-wp-rest-icons-controller.php::WP_REST_Icons_Controller`.
#[derive(Debug, Clone)]
pub struct WpRestIconsController {
    pub namespace: String,
    pub rest_base: String,
}

impl Default for WpRestIconsController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestIconsController {
    /// `WP_REST_Icons_Controller::__construct()`.
    pub fn new() -> Self {
        Self {
            namespace: "wp/v2".to_owned(),
            rest_base: "icons".to_owned(),
        }
    }

    /// `WP_REST_Icons_Controller::register_routes()`.
    pub fn register_routes(&self) -> Value {
        let base = format!("/{}/{}", self.namespace, self.rest_base);
        let scoped = format!("{}/(?P<collection>[a-z0-9](?:[a-z0-9_-]*[a-z0-9])?)", base);
        let item = format!(
            "{}/(?P<name>[a-z0-9](?:[a-z0-9_-]*[a-z0-9])?/[a-z0-9](?:[a-z0-9_-]*[a-z0-9])?)",
            base
        );

        let mut routes = PhpArray::new();

        let mut r1 = PhpArray::new();
        put(&mut r1, "methods", text("GET"));
        put(&mut r1, "callback", text("get_items"));
        put(
            &mut r1,
            "permission_callback",
            text("get_items_permissions_check"),
        );
        put(&mut r1, "args", self.get_collection_params());
        put(&mut routes, &base, Value::Array(r1));

        let mut r2_args = PhpArray::new();
        let mut col_arg = PhpArray::new();
        put(
            &mut col_arg,
            "description",
            text("Limit results to icons belonging to the given collection slug."),
        );
        put(&mut col_arg, "type", text("string"));
        put(
            &mut col_arg,
            "pattern",
            text("^[a-z0-9]([a-z0-9_-]*[a-z0-9])?$"),
        );
        put(&mut r2_args, "collection", Value::Array(col_arg));
        for (k, v) in base_collection_params().iter() {
            r2_args.insert(k.clone(), v.clone());
        }
        let mut r2 = PhpArray::new();
        put(&mut r2, "methods", text("GET"));
        put(&mut r2, "callback", text("get_items"));
        put(
            &mut r2,
            "permission_callback",
            text("get_items_permissions_check"),
        );
        put(&mut r2, "args", Value::Array(r2_args));
        put(&mut routes, &scoped, Value::Array(r2));

        let mut name_arg = PhpArray::new();
        put(&mut name_arg, "description", text("Icon name."));
        put(&mut name_arg, "type", text("string"));
        let mut r3_args = PhpArray::new();
        put(&mut r3_args, "name", Value::Array(name_arg));
        put(
            &mut r3_args,
            "context",
            Value::Array(rest_context_param(true)),
        );
        let mut r3 = PhpArray::new();
        put(&mut r3, "methods", text("GET"));
        put(&mut r3, "callback", text("get_item"));
        put(
            &mut r3,
            "permission_callback",
            text("get_item_permissions_check"),
        );
        put(&mut r3, "args", Value::Array(r3_args));
        put(&mut routes, &item, Value::Array(r3));

        Value::Array(routes)
    }

    /// `WP_REST_Icons_Controller::get_items_permissions_check( $request )`.
    pub fn get_items_permissions_check<C: RestContext>(
        &self,
        ctx: &mut C,
    ) -> Result<Value, RestError> {
        if crate::discovery::can_edit_rest_posts(ctx)? {
            return Ok(Value::Bool(true));
        }
        Ok(wp_error(
            "rest_cannot_view",
            "Sorry, you are not allowed to view the registered icons.",
            crate::auth_required_code(ctx) as i64,
        ))
    }

    /// `WP_REST_Icons_Controller::get_item_permissions_check( $request )`.
    pub fn get_item_permissions_check<C: RestContext>(
        &self,
        ctx: &mut C,
    ) -> Result<Value, RestError> {
        let check = self.get_items_permissions_check(ctx)?;
        if matches!(check, Value::Object { ref class, .. } if class == "WP_Error") {
            return Ok(check);
        }
        Ok(Value::Bool(true))
    }

    /// `WP_REST_Icons_Controller::get_icon( $name )`.
    pub fn get_icon<C: KsesContext>(
        &self,
        ctx: &mut C,
        icons: &mut WpIconsRegistry,
        name: &str,
    ) -> Value {
        match icons.get_registered_icon(ctx, name) {
            Some(icon) => Value::Array(icon),
            None => wp_error(
                "rest_icon_not_found",
                &format!("Icon not found: \"{name}\"."),
                404,
            ),
        }
    }

    /// `WP_REST_Icons_Controller::prepare_item_for_response( $item, $request )`.
    pub fn prepare_item_for_response(&self, item: &PhpArray, request: &PhpArray) -> Value {
        let mut data = PhpArray::new();
        for field in ["name", "label", "content", "collection"] {
            if let Some(val) = item.get_bytes(field.as_bytes())
                && !matches!(val, Value::Null)
                && field_included(field, request)
            {
                put(&mut data, field, val.clone());
            }
        }
        Value::Array(data)
    }

    /// `WP_REST_Icons_Controller::get_items( $request )`.
    pub fn get_items<C: KsesContext>(
        &self,
        ctx: &mut C,
        collections: &WpIconCollectionsRegistry,
        icons: &mut WpIconsRegistry,
        request: &PhpArray,
    ) -> Value {
        let collection = request.get_bytes(b"collection").and_then(|v| match v {
            Value::Null => None,
            other => Some(String::from_utf8_lossy(&other.to_string_bytes()).into_owned()),
        });

        if let Some(ref col) = collection
            && !collections.is_registered(Some(col))
        {
            return wp_error(
                "rest_icon_collection_not_found",
                &format!("Icon collection not found: \"{col}\"."),
                404,
            );
        }

        let search = request
            .get_bytes(b"search")
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();

        let registered = icons.get_registered_icons(ctx, &search);
        let mut response = PhpArray::new();
        let mut idx = 0i64;
        for icon in registered {
            if let Some(ref col) = collection {
                let icon_col = icon.get_bytes(b"collection").and_then(|v| match v {
                    Value::String(b) => Some(b.as_slice()),
                    _ => None,
                });
                if icon_col != Some(col.as_bytes()) {
                    continue;
                }
            }
            let prepared = self.prepare_item_for_response(&icon, request);
            response.insert(Key::Int(idx), prepared);
            idx += 1;
        }
        Value::Array(response)
    }

    /// `WP_REST_Icons_Controller::get_item( $request )`.
    pub fn get_item<C: KsesContext>(
        &self,
        ctx: &mut C,
        icons: &mut WpIconsRegistry,
        request: &PhpArray,
    ) -> Value {
        let name = request
            .get_bytes(b"name")
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        let icon = self.get_icon(ctx, icons, &name);
        match icon {
            Value::Array(arr) => self.prepare_item_for_response(&arr, request),
            err => err,
        }
    }

    /// `WP_REST_Icons_Controller::get_item_schema()`.
    pub fn get_item_schema(&self) -> Value {
        let make_prop = |desc: &str| {
            let mut p = PhpArray::new();
            put(&mut p, "description", text(desc));
            put(&mut p, "type", text("string"));
            put(&mut p, "readonly", Value::Bool(true));
            put(&mut p, "context", list_str(&["view", "edit", "embed"]));
            Value::Array(p)
        };

        let mut props = PhpArray::new();
        put(&mut props, "name", make_prop("The icon name."));
        put(&mut props, "label", make_prop("The icon label."));
        put(
            &mut props,
            "content",
            make_prop("The icon content (SVG markup)."),
        );
        put(
            &mut props,
            "collection",
            make_prop("The slug of the collection this icon belongs to."),
        );

        let mut schema = PhpArray::new();
        put(
            &mut schema,
            "$schema",
            text("http://json-schema.org/draft-04/schema#"),
        );
        put(&mut schema, "title", text("icon"));
        put(&mut schema, "type", text("object"));
        put(&mut schema, "properties", Value::Array(props));
        Value::Array(schema)
    }

    /// `WP_REST_Icons_Controller::get_collection_params()`.
    pub fn get_collection_params(&self) -> Value {
        let mut params = base_collection_params();
        let mut collection = PhpArray::new();
        put(
            &mut collection,
            "description",
            text("Limit results to icons belonging to the given collection slug."),
        );
        put(&mut collection, "type", text("string"));
        put(
            &mut collection,
            "pattern",
            text("^[a-z0-9]([a-z0-9_-]*[a-z0-9])?$"),
        );
        put(&mut params, "collection", Value::Array(collection));
        Value::Array(params)
    }
}

/// `wp-includes/rest-api/endpoints/class-wp-rest-icon-collections-controller.php::WP_REST_Icon_Collections_Controller`.
#[derive(Debug, Clone)]
pub struct WpRestIconCollectionsController {
    pub namespace: String,
    pub rest_base: String,
}

impl Default for WpRestIconCollectionsController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestIconCollectionsController {
    /// `WP_REST_Icon_Collections_Controller::__construct()`.
    pub fn new() -> Self {
        Self {
            namespace: "wp/v2".to_owned(),
            rest_base: "icon-collections".to_owned(),
        }
    }

    /// `WP_REST_Icon_Collections_Controller::register_routes()`.
    pub fn register_routes(&self) -> Value {
        let base = format!("/{}/{}", self.namespace, self.rest_base);
        let item = format!("{}/(?P<slug>[a-z0-9](?:[a-z0-9_-]*[a-z0-9])?)", base);

        let mut routes = PhpArray::new();

        let mut r1 = PhpArray::new();
        put(&mut r1, "methods", text("GET"));
        put(&mut r1, "callback", text("get_items"));
        put(
            &mut r1,
            "permission_callback",
            text("get_items_permissions_check"),
        );
        put(&mut r1, "args", self.get_collection_params());
        put(&mut routes, &base, Value::Array(r1));

        let mut slug_arg = PhpArray::new();
        put(&mut slug_arg, "description", text("Icon collection slug."));
        put(&mut slug_arg, "type", text("string"));
        let mut r2_args = PhpArray::new();
        put(&mut r2_args, "slug", Value::Array(slug_arg));
        put(
            &mut r2_args,
            "context",
            Value::Array(rest_context_param(true)),
        );
        let mut r2 = PhpArray::new();
        put(&mut r2, "methods", text("GET"));
        put(&mut r2, "callback", text("get_item"));
        put(
            &mut r2,
            "permission_callback",
            text("get_item_permissions_check"),
        );
        put(&mut r2, "args", Value::Array(r2_args));
        put(&mut routes, &item, Value::Array(r2));

        Value::Array(routes)
    }

    /// `WP_REST_Icon_Collections_Controller::get_items_permissions_check( $request )`.
    pub fn get_items_permissions_check<C: RestContext>(
        &self,
        ctx: &mut C,
    ) -> Result<Value, RestError> {
        if crate::discovery::can_edit_rest_posts(ctx)? {
            return Ok(Value::Bool(true));
        }
        Ok(wp_error(
            "rest_cannot_view",
            "Sorry, you are not allowed to view the registered icon collections.",
            crate::auth_required_code(ctx) as i64,
        ))
    }

    /// `WP_REST_Icon_Collections_Controller::get_item_permissions_check( $request )`.
    pub fn get_item_permissions_check<C: RestContext>(
        &self,
        ctx: &mut C,
    ) -> Result<Value, RestError> {
        let check = self.get_items_permissions_check(ctx)?;
        if matches!(check, Value::Object { ref class, .. } if class == "WP_Error") {
            return Ok(check);
        }
        Ok(Value::Bool(true))
    }

    /// `WP_REST_Icon_Collections_Controller::get_icon_collection( $slug )`.
    pub fn get_icon_collection(
        &self,
        collections: &WpIconCollectionsRegistry,
        slug: &str,
    ) -> Value {
        match collections.get_registered(slug) {
            Some(col) => Value::Array(col.clone()),
            None => wp_error(
                "rest_icon_collection_not_found",
                &format!("Icon collection not found: \"{slug}\"."),
                404,
            ),
        }
    }

    /// `WP_REST_Icon_Collections_Controller::prepare_item_for_response( $item, $request )`.
    pub fn prepare_item_for_response(&self, item: &PhpArray, request: &PhpArray) -> Value {
        let mut data = PhpArray::new();
        for field in ["slug", "label", "description"] {
            if let Some(val) = item.get_bytes(field.as_bytes())
                && !matches!(val, Value::Null)
                && field_included(field, request)
            {
                put(&mut data, field, val.clone());
            }
        }
        Value::Array(data)
    }

    /// `WP_REST_Icon_Collections_Controller::get_items( $request )`.
    pub fn get_items(&self, collections: &WpIconCollectionsRegistry, request: &PhpArray) -> Value {
        let mut response = PhpArray::new();
        for (i, col) in collections.get_all_registered().iter().enumerate() {
            let prepared = self.prepare_item_for_response(col, request);
            response.insert(Key::Int(i as i64), prepared);
        }
        Value::Array(response)
    }

    /// `WP_REST_Icon_Collections_Controller::get_item( $request )`.
    pub fn get_item(&self, collections: &WpIconCollectionsRegistry, request: &PhpArray) -> Value {
        let slug = request
            .get_bytes(b"slug")
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        match self.get_icon_collection(collections, &slug) {
            Value::Array(arr) => self.prepare_item_for_response(&arr, request),
            err => err,
        }
    }

    /// `WP_REST_Icon_Collections_Controller::get_item_schema()`.
    pub fn get_item_schema(&self) -> Value {
        let make_prop = |desc: &str| {
            let mut p = PhpArray::new();
            put(&mut p, "description", text(desc));
            put(&mut p, "type", text("string"));
            put(&mut p, "readonly", Value::Bool(true));
            put(&mut p, "context", list_str(&["view", "edit", "embed"]));
            Value::Array(p)
        };

        let mut props = PhpArray::new();
        put(&mut props, "slug", make_prop("The icon collection slug."));
        put(&mut props, "label", make_prop("The icon collection label."));
        put(
            &mut props,
            "description",
            make_prop("The icon collection description."),
        );

        let mut schema = PhpArray::new();
        put(
            &mut schema,
            "$schema",
            text("http://json-schema.org/draft-04/schema#"),
        );
        put(&mut schema, "title", text("icon-collection"));
        put(&mut schema, "type", text("object"));
        put(&mut schema, "properties", Value::Array(props));
        Value::Array(schema)
    }

    /// `WP_REST_Icon_Collections_Controller::get_collection_params()`.
    pub fn get_collection_params(&self) -> Value {
        Value::Array(base_collection_params())
    }
}
