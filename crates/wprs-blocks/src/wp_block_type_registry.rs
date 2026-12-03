//! WP_Block_Type_Registry for core blocks: block.json metadata parsed once
//! per process. Plugin and theme block registration is not ported yet.
use crate::core_blocks::{CORE_BLOCK_JSON, DYNAMIC, WITHOUT_METADATA};
use std::sync::OnceLock;
use wprs_php::{PhpArray, Value};

const LEGACY_POST_COMMENTS_SUPPORTS: &str = r#"{"html":false,"align":["wide","full"],"typography":{"fontSize":true,"lineHeight":true,"__experimentalFontStyle":true,"__experimentalFontWeight":true,"__experimentalLetterSpacing":true,"__experimentalTextTransform":true,"__experimentalDefaultControls":{"fontSize":true}},"color":{"gradients":true,"link":true,"__experimentalDefaultControls":{"background":true,"text":true}},"inserter":false}"#;

#[derive(Debug, Clone)]
pub struct BlockType {
    pub name: &'static str,
    /// `supports` from block.json (empty when absent).
    pub supports: PhpArray,
    /// Registered with a render_callback (WP_Block_Type::is_dynamic).
    pub dynamic: bool,
    /// Front-end style handles from block.json `style`.
    pub style_handles: Vec<String>,
    /// block.json `providesContext`: (context name, attribute name).
    pub provides_context: Vec<(String, String)>,
    /// block.json attribute defaults (attribute name => default).
    pub attribute_defaults: PhpArray,
    /// block.json `selectors` (WP_Block_Type::$selectors; empty object when
    /// absent), in source order.
    pub selectors: serde_json::Map<String, serde_json::Value>,
}

fn registry() -> &'static Vec<BlockType> {
    static REGISTRY: OnceLock<Vec<BlockType>> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut types: Vec<BlockType> = CORE_BLOCK_JSON
            .iter()
            .map(|(name, source)| {
                let json: serde_json::Value =
                    serde_json::from_str(source).expect("pinned core block.json");
                let supports = match Value::from_json(json["supports"].clone()) {
                    Value::Array(list) => list,
                    _ => PhpArray::new(),
                };
                // register_block_style_handle: a core block's first style is
                // always generate_block_asset_handle() = "wp-block-{name}",
                // and register_block_type_from_metadata supplies that style
                // when block.json has none. Later entries keep their handle.
                // The theme-support "-theme" handle (wp-block-styles with
                // separate core assets) is not ported; the bundled block
                // theme does not declare it.
                let base = format!("wp-block-{}", name.trim_start_matches("core/"));
                let style_handles = match &json["style"] {
                    serde_json::Value::Array(list) => list
                        .iter()
                        .enumerate()
                        .filter_map(|(i, v)| {
                            v.as_str()
                                .map(|h| if i == 0 { base.clone() } else { h.to_string() })
                        })
                        .collect(),
                    _ => vec![base],
                };
                let provides_context = json["providesContext"]
                    .as_object()
                    .map(|map| {
                        map.iter()
                            .filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string())))
                            .collect()
                    })
                    .unwrap_or_default();
                let mut attribute_defaults = PhpArray::new();
                if let Some(attributes) = json["attributes"].as_object() {
                    for (attribute, schema) in attributes {
                        if let Some(default) = schema.get("default") {
                            attribute_defaults.insert(
                                wprs_php::Key::from_bytes(attribute.as_bytes().to_vec()),
                                Value::from_json(default.clone()),
                            );
                        }
                    }
                }
                let selectors = json["selectors"].as_object().cloned().unwrap_or_default();
                BlockType {
                    name,
                    supports,
                    selectors,
                    dynamic: DYNAMIC.contains(name),
                    style_handles,
                    provides_context,
                    attribute_defaults,
                }
            })
            .collect();
        for name in WITHOUT_METADATA {
            assert_eq!(
                *name, "core/post-comments",
                "only the legacy comments block lacks block.json"
            );
            // blocks/comments.php::register_legacy_post_comments_block metadata.
            let supports: serde_json::Value =
                serde_json::from_str(LEGACY_POST_COMMENTS_SUPPORTS).expect("legacy supports");
            types.push(BlockType {
                name,
                supports: match Value::from_json(supports) {
                    Value::Array(list) => list,
                    _ => PhpArray::new(),
                },
                dynamic: DYNAMIC.contains(name),
                provides_context: Vec::new(),
                attribute_defaults: PhpArray::new(),
                selectors: serde_json::Map::new(),
                style_handles: vec![
                    "wp-block-post-comments".into(),
                    "wp-block-buttons".into(),
                    "wp-block-button".into(),
                ],
            });
        }
        types
    })
}

/// WP_Block_Type_Registry::get_registered.
pub fn get_registered(name: &[u8]) -> Option<&'static BlockType> {
    static INDEX: OnceLock<std::collections::HashMap<&'static [u8], &'static BlockType>> =
        OnceLock::new();
    let index = INDEX.get_or_init(|| {
        registry()
            .iter()
            .map(|block_type| (block_type.name.as_bytes(), block_type))
            .collect()
    });
    index.get(name).copied()
}
pub fn all() -> &'static [BlockType] {
    registry()
}

/// functions.php::_wp_array_get.
pub fn array_get<'a>(array: &'a PhpArray, path: &[&str]) -> Option<&'a Value> {
    let (first, rest) = path.split_first()?;
    let value = array.get_bytes(first.as_bytes())?;
    if rest.is_empty() {
        return Some(value);
    }
    match value {
        Value::Array(inner) => array_get(inner, rest),
        _ => None,
    }
}

/// blocks.php::block_has_support.
pub fn block_has_support(block_type: Option<&BlockType>, feature: &[&str], default: bool) -> bool {
    let Some(block_type) = block_type else {
        return default;
    };
    match array_get(&block_type.supports, feature) {
        Some(Value::Bool(true)) | Some(Value::Array(_)) => true,
        Some(_) => false,
        None => default,
    }
}

/// block-supports/utils.php::wp_should_skip_block_supports_serialization.
pub fn should_skip_serialization(
    block_type: Option<&BlockType>,
    feature_set: &str,
    feature: Option<&str>,
) -> bool {
    let Some(block_type) = block_type else {
        return false;
    };
    if feature_set.is_empty() {
        return false;
    }
    match array_get(
        &block_type.supports,
        &[feature_set, "__experimentalSkipSerialization"],
    ) {
        Some(Value::Array(list)) => feature.is_some_and(|f| {
            list.iter()
                .any(|(_, v)| matches!(v, Value::String(s) if s == f.as_bytes()))
        }),
        Some(value) => value.to_bool(),
        None => false,
    }
}

/// Compiled source metadata used by the global style resolver.
/// Registered block types in WP_Block_Type_Registry::get_all_registered order.
pub fn registration_order() -> impl Iterator<Item = &'static BlockType> {
    crate::core_blocks::REGISTRATION_ORDER
        .iter()
        .filter_map(|name| get_registered(name.as_bytes()))
}

/// A core block's pinned block.json, parsed once per process.
pub fn metadata(name: &str) -> Option<&'static serde_json::Value> {
    static PARSED: std::sync::OnceLock<Vec<(&'static str, serde_json::Value)>> =
        std::sync::OnceLock::new();
    PARSED
        .get_or_init(|| {
            CORE_BLOCK_JSON
                .iter()
                .map(|(name, source)| {
                    (
                        *name,
                        serde_json::from_str(source).expect("pinned block metadata"),
                    )
                })
                .collect()
        })
        .iter()
        .find(|(registered, _)| *registered == name)
        .map(|(_, value)| value)
}
