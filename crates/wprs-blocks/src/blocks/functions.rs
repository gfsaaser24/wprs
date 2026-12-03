//! Pure helpers of wp-includes/blocks.php: asset handles and paths, serialized
//! parent block extraction and the old typography metadata shape.
use wprs_php::{Key, PhpArray, Value};

/// block-i18n.json as `get_block_metadata_i18n_schema()` decodes it.
const I18N_SCHEMA: &str = include_str!("../block-i18n.json");

/// get_block_metadata_i18n_schema(): the decoded object.
pub fn get_block_metadata_i18n_schema() -> Value {
    static SCHEMA: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    SCHEMA
        .get_or_init(|| {
            Value::from_json(serde_json::from_str(I18N_SCHEMA).expect("block-i18n.json is valid"))
        })
        .clone()
}

/// The schema as compact JSON, in document order.
pub fn get_block_metadata_i18n_schema_json() -> String {
    static SCHEMA_JSON: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SCHEMA_JSON
        .get_or_init(|| {
            let parsed: serde_json::Value =
                serde_json::from_str(I18N_SCHEMA).expect("block-i18n.json is valid");
            parsed.to_string()
        })
        .clone()
}

/// remove_block_asset_path_prefix( $asset_handle_or_path )
pub fn remove_block_asset_path_prefix(asset_handle_or_path: &[u8]) -> Vec<u8> {
    let Some(path) = asset_handle_or_path.strip_prefix(b"file:") else {
        return asset_handle_or_path.to_vec();
    };
    path.strip_prefix(b"./").unwrap_or(path).to_vec()
}

/// generate_block_asset_handle( $block_name, $field_name, $index ). A
/// non-core block with an unknown field is a PHP warning; `None` here.
pub fn generate_block_asset_handle(
    block_name: &[u8],
    field_name: &[u8],
    index: i64,
) -> Option<Vec<u8>> {
    let mut handle;
    if block_name.starts_with(b"core/") {
        // str_replace( 'core/', 'wp-block-', ... ) replaces every occurrence.
        let name = String::from_utf8_lossy(block_name).replace("core/", "wp-block-");
        handle = name.into_bytes();
        if field_name.starts_with(b"editor") {
            handle.extend_from_slice(b"-editor");
        }
        if field_name.starts_with(b"view") {
            handle.extend_from_slice(b"-view");
        }
        if field_name.to_ascii_lowercase().ends_with(b"scriptmodule") {
            handle.extend_from_slice(b"-script-module");
        }
    } else {
        let mapped: &[u8] = match field_name {
            b"editorScript" => b"editor-script",
            b"editorStyle" => b"editor-style",
            b"script" => b"script",
            b"style" => b"style",
            b"viewScript" => b"view-script",
            b"viewScriptModule" => b"view-script-module",
            b"viewStyle" => b"view-style",
            _ => return None,
        };
        handle = block_name
            .iter()
            .map(|&c| if c == b'/' { b'-' } else { c })
            .collect();
        handle.push(b'-');
        handle.extend_from_slice(mapped);
    }
    if index > 0 {
        handle.extend_from_slice(format!("-{}", index + 1).as_bytes());
    }
    Some(handle)
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn rfind(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).rposition(|w| w == needle)
}

/// PHP substr( $string, $start, $length ) for integer arguments.
fn substr(string: &[u8], start: i64, length: i64) -> Vec<u8> {
    let len = string.len() as i64;
    let start = if start < 0 {
        (len + start).max(0)
    } else {
        start.min(len)
    };
    let end = if length < 0 {
        len + length
    } else {
        (start + length).min(len)
    };
    if end <= start {
        return Vec::new();
    }
    string[start as usize..end as usize].to_vec()
}

/// The `-->` and `<!--` positions of the serialized-block functions; `false`
/// (a missing marker) counts as 0 in PHP arithmetic.
fn markers(serialized: &[u8]) -> (i64, i64) {
    let start = find(serialized, b"-->").map_or(0, |p| p as i64) + 3;
    let end = rfind(serialized, b"<!--").map_or(0, |p| p as i64);
    (start, end)
}

/// remove_serialized_parent_block( $serialized_block )
pub fn remove_serialized_parent_block(serialized: &[u8]) -> Vec<u8> {
    let (start, end) = markers(serialized);
    substr(serialized, start, end - start)
}

/// extract_serialized_parent_block( $serialized_block )
pub fn extract_serialized_parent_block(serialized: &[u8]) -> Vec<u8> {
    let (start, end) = markers(serialized);
    // substr( $s, 0, $start ) . substr( $s, $end )
    let mut out = substr(serialized, 0, start);
    out.extend(substr(serialized, end, serialized.len() as i64));
    out
}

const TYPOGRAPHY_KEYS: &[&str] = &[
    "__experimentalFontFamily",
    "__experimentalFontStyle",
    "__experimentalFontWeight",
    "__experimentalLetterSpacing",
    "__experimentalTextDecoration",
    "__experimentalTextTransform",
    "fontSize",
    "lineHeight",
];

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

/// wp_migrate_old_typography_shape( $metadata ). The `_doing_it_wrong()`
/// messages come back with the result as (function, message).
pub fn wp_migrate_old_typography_shape(metadata: &Value) -> (Value, Vec<(String, String)>) {
    let mut notices = Vec::new();
    let Value::Array(meta) = metadata else {
        return (metadata.clone(), notices);
    };
    let supports_set = meta
        .get(&key("supports"))
        .is_some_and(|v| *v != Value::Null);
    if !supports_set {
        return (metadata.clone(), notices);
    }
    let mut meta = meta.clone();
    for typography_key in TYPOGRAPHY_KEYS {
        let support_for_key = match meta.get(&key("supports")) {
            Some(Value::Array(supports)) => supports.get(&key(typography_key)).cloned(),
            _ => None,
        };
        let Some(support_for_key) = support_for_key.filter(|v| *v != Value::Null) else {
            continue;
        };
        let name = match meta.get(&key("name")) {
            Some(Value::String(s)) => String::from_utf8_lossy(s).into_owned(),
            _ => String::new(),
        };
        notices.push((
            "register_block_type_from_metadata()".to_string(),
            format!(
                "Block \"{name}\" is declaring <code>{typography_key}</code> support in <code>block.json</code> file under <code>supports.{typography_key}</code>. <code>{typography_key}</code> support is now declared under <code>supports.typography.{typography_key}</code>."
            ),
        ));
        if let Some(supports) = meta.get_mut(&key("supports")) {
            let mut path = PhpArray::new();
            path.insert(Key::Int(0), Value::String(b"typography".to_vec()));
            path.insert(
                Key::Int(1),
                Value::String(typography_key.as_bytes().to_vec()),
            );
            wprs_php::functions_php::_wp_array_set(supports, &Value::Array(path), support_for_key);
            if let Value::Array(supports) = supports {
                supports.remove(&key(typography_key));
            }
        }
    }
    (Value::Array(meta), notices)
}

/// `blocks.php::register_block_type_from_metadata()`: dispatches
/// `block_type_metadata` and `block_type_metadata_settings`.
pub fn apply_block_type_metadata_filters<C: wprs_hooks::HookContext>(
    ctx: &mut C,
    metadata: PhpArray,
    settings: PhpArray,
) -> (PhpArray, PhpArray) {
    let filtered_meta = match wprs_hooks::apply_filters(
        ctx,
        "block_type_metadata",
        Value::Array(metadata.clone()),
        &[],
    ) {
        Value::Array(a) => a,
        _ => metadata,
    };
    let filtered_settings = match wprs_hooks::apply_filters(
        ctx,
        "block_type_metadata_settings",
        Value::Array(settings.clone()),
        &[Value::Array(filtered_meta.clone())],
    ) {
        Value::Array(a) => a,
        _ => settings,
    };
    (filtered_meta, filtered_settings)
}
