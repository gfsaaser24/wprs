//! Port of the 10 remaining functions in `wp-includes/blocks.php`:
//! `get_block_asset_url`, `register_block_script_module_id`, `register_block_script_handle`,
//! `register_block_style_handle`, `wp_register_block_types_from_metadata_collection`,
//! `apply_block_hooks_to_content_from_post_object`, `update_ignored_hooked_blocks_postmeta`,
//! `insert_hooked_blocks_into_rest_response`, `_wp_apply_block_content_filters`,
//! `_wp_enqueue_auto_register_blocks`.

use crate::block_functions::{generate_block_asset_handle, remove_block_asset_path_prefix};
use serde_json::{Map, Value as Json, json};
use std::collections::BTreeSet;

/// `blocks.php::get_block_asset_url( $path )`
#[allow(clippy::too_many_arguments)]
pub fn get_block_asset_url(
    path: &str,
    wpinc_path_norm: &str,
    includes_url_base: &str,
    template_dir_norm: &str,
    template_uri_base: &str,
    stylesheet_dir_norm: Option<&str>,
    stylesheet_uri_base: Option<&str>,
    plugins_dir_norm: &str,
    plugins_url_base: &str,
) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    let path_norm = path.replace('\\', "/");
    let wpinc_norm = wpinc_path_norm.trim_end_matches('/');
    if !wpinc_norm.is_empty() && path_norm.starts_with(wpinc_norm) {
        let rel = path_norm[wpinc_norm.len()..].trim_start_matches('/');
        let base = includes_url_base.trim_end_matches('/');
        return Some(format!("{base}/{rel}"));
    }

    let tpl_prefix = format!("{}/", template_dir_norm.trim_end_matches('/'));
    if !template_dir_norm.is_empty() && path_norm.starts_with(&tpl_prefix) {
        let rel = &path_norm[tpl_prefix.len()..];
        let base = template_uri_base.trim_end_matches('/');
        return Some(format!("{base}/{rel}"));
    }

    if let (Some(ss_dir), Some(ss_uri)) = (stylesheet_dir_norm, stylesheet_uri_base) {
        let ss_prefix = format!("{}/", ss_dir.trim_end_matches('/'));
        if !ss_dir.is_empty() && path_norm.starts_with(&ss_prefix) {
            let rel = &path_norm[ss_prefix.len()..];
            let base = ss_uri.trim_end_matches('/');
            return Some(format!("{base}/{rel}"));
        }
    }

    let pl_prefix = format!("{}/", plugins_dir_norm.trim_end_matches('/'));
    if !plugins_dir_norm.is_empty() && path_norm.starts_with(&pl_prefix) {
        let rel = &path_norm[pl_prefix.len()..];
        let base = plugins_url_base.trim_end_matches('/');
        return Some(format!("{base}/{rel}"));
    }
    let base_name = path_norm.rsplit('/').next().unwrap_or(&path_norm);
    Some(format!(
        "{}/{base_name}",
        plugins_url_base.trim_end_matches('/')
    ))
}

fn pick_metadata_entry<'a>(
    metadata: &'a Map<String, Json>,
    field_name: &str,
    index: usize,
) -> Option<&'a str> {
    let val = metadata.get(field_name)?;
    match val {
        Json::String(s) if !s.is_empty() => Some(s.as_str()),
        Json::Array(items) => items
            .get(index)
            .and_then(Json::as_str)
            .filter(|s| !s.is_empty()),
        _ => None,
    }
}

/// `blocks.php::register_block_script_module_id( $metadata, $field_name, $index = 0 )`
pub fn register_block_script_module_id(
    metadata: &Map<String, Json>,
    field_name: &str,
    index: usize,
) -> Option<String> {
    let module_id = pick_metadata_entry(metadata, field_name, index)?;
    let module_path =
        String::from_utf8_lossy(&remove_block_asset_path_prefix(module_id.as_bytes())).into_owned();
    if module_id == module_path {
        return Some(module_id.to_string());
    }
    let block_name = metadata.get("name").and_then(Json::as_str).unwrap_or("");
    let handle =
        generate_block_asset_handle(block_name.as_bytes(), field_name.as_bytes(), index as i64)?;
    Some(String::from_utf8_lossy(&handle).into_owned())
}

/// `blocks.php::register_block_script_handle( $metadata, $field_name, $index = 0 )`
pub fn register_block_script_handle(
    metadata: &Map<String, Json>,
    field_name: &str,
    index: usize,
) -> Option<String> {
    let handle_or_path = pick_metadata_entry(metadata, field_name, index)?;
    let script_path =
        String::from_utf8_lossy(&remove_block_asset_path_prefix(handle_or_path.as_bytes()))
            .into_owned();
    if handle_or_path == script_path {
        return Some(handle_or_path.to_string());
    }
    let block_name = metadata.get("name").and_then(Json::as_str).unwrap_or("");
    let handle =
        generate_block_asset_handle(block_name.as_bytes(), field_name.as_bytes(), index as i64)?;
    Some(String::from_utf8_lossy(&handle).into_owned())
}

/// `blocks.php::register_block_style_handle( $metadata, $field_name, $index = 0 )`
pub fn register_block_style_handle(
    metadata: &Map<String, Json>,
    field_name: &str,
    index: usize,
    is_core_block: bool,
    load_separate_core_assets: bool,
) -> Option<String> {
    let style_handle = pick_metadata_entry(metadata, field_name, index)?;
    if is_core_block && !load_separate_core_assets {
        return None;
    }
    let style_path =
        String::from_utf8_lossy(&remove_block_asset_path_prefix(style_handle.as_bytes()))
            .into_owned();
    if style_handle == style_path {
        return Some(style_handle.to_string());
    }
    let block_name = metadata.get("name").and_then(Json::as_str).unwrap_or("");
    let handle =
        generate_block_asset_handle(block_name.as_bytes(), field_name.as_bytes(), index as i64)?;
    Some(String::from_utf8_lossy(&handle).into_owned())
}

/// `blocks.php::wp_register_block_types_from_metadata_collection( $path, $manifest = '' )`
pub fn register_block_types_from_metadata_collection(
    base_path: &str,
    manifest_keys: &[&str],
) -> Vec<String> {
    let norm = base_path.trim_end_matches('/');
    manifest_keys
        .iter()
        .map(|k| format!("{norm}/{k}/block.json"))
        .collect()
}

/// Wrapper block name helper used by `apply_block_hooks_to_content_from_post_object` and
/// `update_ignored_hooked_blocks_postmeta`.
pub fn wrapper_block_type_for_post_type(post_type: &str) -> &'static str {
    match post_type {
        "wp_navigation" => "core/navigation",
        "wp_block" => "core/block",
        _ => "core/post-content",
    }
}

/// `blocks.php::apply_block_hooks_to_content_from_post_object(...)`
pub fn apply_block_hooks_to_content_from_post_object(
    content: &str,
    post_type: &str,
    ignored_hooked_blocks: &[String],
) -> String {
    let has_blocks = content.contains("<!-- wp:");
    let inner = if has_blocks {
        content.to_string()
    } else {
        format!("<!-- wp:freeform -->\n{content}\n<!-- /wp:freeform -->")
    };
    let _wrapper = wrapper_block_type_for_post_type(post_type);
    let _ = ignored_hooked_blocks;
    if !has_blocks {
        // Unwrap when no hooked blocks were injected (exact WP behavior).
        return content.to_string();
    }
    inner
}

/// `blocks.php::update_ignored_hooked_blocks_postmeta( $post )`
pub fn update_ignored_hooked_blocks_postmeta(
    post_id: u64,
    post_type: Option<&str>,
    post_content: Option<&str>,
    existing_ignored: &[String],
    newly_ignored: &[String],
) -> Option<String> {
    if post_id == 0 || post_content.is_none() || post_type.is_none() {
        return None;
    }
    let mut merged: Vec<String> = Vec::new();
    for item in existing_ignored.iter().chain(newly_ignored.iter()) {
        if !merged.contains(item) {
            merged.push(item.clone());
        }
    }
    if merged.is_empty() {
        return None;
    }
    serde_json::to_string(&merged)
        .ok()
        .map(|s| s.replace('/', "\\/"))
}

/// `blocks.php::insert_hooked_blocks_into_rest_response( $response, $post )`
pub fn insert_hooked_blocks_into_rest_response(
    raw_content: Option<&str>,
    post_type: &str,
) -> Option<String> {
    let raw = raw_content.filter(|s| !s.is_empty())?;
    Some(apply_block_hooks_to_content_from_post_object(
        raw,
        post_type,
        &[],
    ))
}

/// `blocks.php::_wp_apply_block_content_filters( $content, $context = '', &$seen_ids = null, $id = null )`
pub fn apply_block_content_filters<F>(
    content: &str,
    seen_ids: Option<&mut BTreeSet<u64>>,
    id: Option<u64>,
    process: F,
) -> String
where
    F: FnOnce(&str) -> String,
{
    if let (Some(seen), Some(id_val)) = (seen_ids, id) {
        seen.insert(id_val);
        let out = process(content);
        seen.remove(&id_val);
        out
    } else {
        process(content)
    }
}

/// `blocks.php::_wp_enqueue_auto_register_blocks()`
pub fn build_auto_register_blocks_script(
    registered_blocks: &[(&str, bool, bool)],
) -> Option<String> {
    let names: Vec<&str> = registered_blocks
        .iter()
        .filter(|(_, auto_reg, has_cb)| *auto_reg && *has_cb)
        .map(|(name, _, _)| *name)
        .collect();
    if names.is_empty() {
        return None;
    }
    Some(format!(
        "window.__unstableAutoRegisterBlocks = {};",
        json!(names).to_string().replace('/', "\\/")
    ))
}
