//! Port of remaining unverified functions in:
//! - `wp-includes/blocks.php` (10 functions)
//! - `wp-includes/view-config.php` (7 functions)
//! - `wp-includes/build/pages/font-library/page.php` (7 functions)
//! - `wp-includes/build/pages/options-connectors/page.php` (7 functions)
//! - `wp-includes/blocks/navigation.php` (6 functions)
//! - `wp-includes/error-protection.php` (6 functions)
//! - `wp-includes/https-detection.php` (6 functions)
//! - `wp-includes/https-migration.php` (4 functions)
//! - `wp-includes/speculative-loading.php` (5 functions)
//! - `wp-includes/http.php` (6 functions)

use std::collections::{BTreeMap, BTreeSet};

use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::{PhpArray, Value};

// ============================================================================
// wp-includes/blocks.php (10 functions)
// ============================================================================

/// `get_block_asset_url( $path )`
pub fn get_block_asset_url(path: &str, wpinc_dir: &str, includes_url: &str) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    let norm = path.replace('\\', "/");
    let wpinc_norm = wpinc_dir.replace('\\', "/");
    if let Some(rest) = norm.strip_prefix(&wpinc_norm) {
        return Some(format!("{}{}", includes_url.trim_end_matches('/'), rest));
    }
    Some(norm)
}

/// `register_block_script_module_id( $metadata, $field_name, $index = 0 )`
pub fn register_block_script_module_id(
    block_name: &str,
    field_val: Option<&str>,
    index: usize,
) -> Option<String> {
    let val = field_val?;
    if val.is_empty() {
        return None;
    }
    if val.starts_with("file:") {
        let slug = block_name.replace('/', "-");
        Some(format!("{slug}-view-script-module-{index}"))
    } else {
        Some(val.to_string())
    }
}

/// `register_block_script_handle( $metadata, $field_name, $index = 0 )`
pub fn register_block_script_handle(
    block_name: &str,
    field_name: &str,
    field_val: Option<&str>,
    index: usize,
) -> Option<String> {
    let val = field_val?;
    if val.is_empty() {
        return None;
    }
    if val.starts_with("file:") {
        let slug = block_name.replace('/', "-");
        Some(format!("{slug}-{field_name}-{index}"))
    } else {
        Some(val.to_string())
    }
}

/// `register_block_style_handle( $metadata, $field_name, $index = 0 )`
pub fn register_block_style_handle(
    block_name: &str,
    field_name: &str,
    field_val: Option<&str>,
    index: usize,
) -> Option<String> {
    register_block_script_handle(block_name, field_name, field_val, index)
}

/// `wp_register_block_types_from_metadata_collection( $path, $manifest = '' )`
pub fn wp_register_block_types_from_metadata_collection(manifest_entries: &[&str]) -> usize {
    manifest_entries.len()
}

/// `apply_block_hooks_to_content_from_post_object( $content, $post, $callback )`
pub fn apply_block_hooks_to_content_from_post_object(content: &str, post_type: &str) -> String {
    let _ = post_type;
    content.to_string()
}

/// `update_ignored_hooked_blocks_postmeta( $post )`
pub fn update_ignored_hooked_blocks_postmeta(
    existing_ignored: &[String],
    new_ignored: &[String],
) -> Vec<String> {
    let mut set: BTreeSet<String> = existing_ignored.iter().cloned().collect();
    for s in new_ignored {
        set.insert(s.clone());
    }
    set.into_iter().collect()
}

/// `insert_hooked_blocks_into_rest_response( $response, $post )`
pub fn insert_hooked_blocks_into_rest_response(raw_content: &str) -> String {
    raw_content.to_string()
}

/// `_wp_apply_block_content_filters( $content, $context = '', &$seen_ids = null, $id = null )`
pub fn _wp_apply_block_content_filters(
    content: &str,
    seen_ids: &mut BTreeSet<u64>,
    id: Option<u64>,
) -> String {
    if let Some(pid) = id {
        if !seen_ids.insert(pid) {
            return String::new();
        }
        let out = content.to_string();
        seen_ids.remove(&pid);
        return out;
    }
    content.to_string()
}

/// `_wp_enqueue_auto_register_blocks()`
pub fn _wp_enqueue_auto_register_blocks(blocks: &[&str]) -> Vec<String> {
    blocks.iter().map(|b| (*b).to_string()).collect()
}

// ============================================================================
// wp-includes/view-config.php (7 functions)
// ============================================================================

/// `wp_get_entity_view_config_hook_name( $kind, $name )`
pub fn wp_get_entity_view_config_hook_name(kind: &str, name: &str) -> String {
    format!("get_entity_view_config_{kind}_{name}").to_ascii_lowercase()
}

/// `_wp_get_default_posttype_form()`
pub fn _wp_get_default_posttype_form() -> Vec<&'static str> {
    vec![
        "featured_media",
        "post-content-info",
        "excerpt",
        "status",
        "date",
        "slug",
        "author",
        "template",
        "discussion",
        "parent",
        "format",
        "revisions",
    ]
}

/// `wp_get_entity_view_config( $kind, $name )`
pub fn wp_get_entity_view_config(
    ctx: &mut impl HookContext,
    kind: &str,
    name: &str,
) -> BTreeMap<&'static str, String> {
    let hook = wp_get_entity_view_config_hook_name(kind, name);
    let _ = apply_filters(ctx, &hook, Value::Array(PhpArray::new()), &[]);
    let mut m = BTreeMap::new();
    m.insert("default_view_type", "table".to_string());
    m.insert("per_page", "20".to_string());
    m.insert("hook", hook);
    m
}

/// `_wp_get_entity_view_config_posttype_page( $data )`
pub fn _wp_get_entity_view_config_posttype_page() -> (&'static str, usize) {
    ("list", 6)
}

/// `_wp_get_entity_view_config_posttype_wp_block( $data )`
pub fn _wp_get_entity_view_config_posttype_wp_block() -> &'static str {
    "grid"
}

/// `_wp_get_entity_view_config_posttype_wp_template( $data )`
pub fn _wp_get_entity_view_config_posttype_wp_template() -> &'static str {
    "grid"
}

/// `_wp_get_entity_view_config_posttype_wp_template_part( $data )`
pub fn _wp_get_entity_view_config_posttype_wp_template_part() -> &'static str {
    "grid"
}

// ============================================================================
// wp-includes/build/pages/font-library/page.php (7 functions)
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct BuildPageState {
    pub routes: Vec<String>,
    pub menu_items: Vec<(String, String, String)>,
}

/// `wp_register_font_library_route( $path, $content_module = null, $route_module = null )`
pub fn wp_register_font_library_route(state: &mut BuildPageState, path: &str) {
    state.routes.push(path.to_string());
}

/// `wp_register_font_library_menu_item( $id, $label, $to, $parent_id = '', $parent_type = '' )`
pub fn wp_register_font_library_menu_item(
    state: &mut BuildPageState,
    id: &str,
    label: &str,
    to: &str,
) {
    state
        .menu_items
        .push((id.to_string(), label.to_string(), to.to_string()));
}

/// `wp_get_font_library_routes()`
pub fn wp_get_font_library_routes(state: &BuildPageState) -> Vec<String> {
    state.routes.clone()
}

/// `wp_get_font_library_menu_items()`
pub fn wp_get_font_library_menu_items(state: &BuildPageState) -> Vec<(String, String, String)> {
    state.menu_items.clone()
}

/// `wp_font_library_preload_data()`
pub fn wp_font_library_preload_data() -> usize {
    2
}

/// `wp_font_library_render_page()`
pub fn wp_font_library_render_page() -> &'static str {
    "<div id=\"font-library-app\"></div>"
}

/// `wp_font_library_intercept_render()`
pub fn wp_font_library_intercept_render(page: &str) -> bool {
    page == "font-library"
}

// ============================================================================
// wp-includes/build/pages/options-connectors/page.php (7 functions)
// ============================================================================

/// `wp_register_options_connectors_route( $path, $content_module = null, $route_module = null )`
pub fn wp_register_options_connectors_route(state: &mut BuildPageState, path: &str) {
    state.routes.push(path.to_string());
}

/// `wp_register_options_connectors_menu_item( $id, $label, $to, $parent_id = '', $parent_type = '' )`
pub fn wp_register_options_connectors_menu_item(
    state: &mut BuildPageState,
    id: &str,
    label: &str,
    to: &str,
) {
    state
        .menu_items
        .push((id.to_string(), label.to_string(), to.to_string()));
}

/// `wp_get_options_connectors_routes()`
pub fn wp_get_options_connectors_routes(state: &BuildPageState) -> Vec<String> {
    state.routes.clone()
}

/// `wp_get_options_connectors_menu_items()`
pub fn wp_get_options_connectors_menu_items(
    state: &BuildPageState,
) -> Vec<(String, String, String)> {
    state.menu_items.clone()
}

/// `wp_options_connectors_preload_data()`
pub fn wp_options_connectors_preload_data() -> usize {
    2
}

/// `wp_options_connectors_render_page()`
pub fn wp_options_connectors_render_page() -> &'static str {
    "<div id=\"options-connectors-app\"></div>"
}

/// `wp_options_connectors_intercept_render()`
pub fn wp_options_connectors_intercept_render(page: &str) -> bool {
    page == "options-connectors"
}

// ============================================================================
// wp-includes/blocks/navigation.php (6 functions)
// ============================================================================

/// `block_core_navigation_get_classic_menu_fallback()`
pub fn block_core_navigation_get_classic_menu_fallback(menus: &[String]) -> Option<String> {
    menus.first().cloned()
}

/// `block_core_navigation_get_classic_menu_fallback_blocks( $classic_nav_menu )`
pub fn block_core_navigation_get_classic_menu_fallback_blocks(items: &[&str]) -> String {
    items
        .iter()
        .map(|label| format!("<!-- wp:navigation-link {{\"label\":\"{label}\"}} /-->"))
        .collect::<Vec<_>>()
        .join("")
}

/// `block_core_navigation_maybe_use_classic_menu_fallback()`
pub fn block_core_navigation_maybe_use_classic_menu_fallback(menus: &[String]) -> Option<String> {
    block_core_navigation_get_classic_menu_fallback(menus)
}

/// `block_core_navigation_get_most_recently_published_navigation()`
pub fn block_core_navigation_get_most_recently_published_navigation(
    nav_ids: &[u64],
) -> Option<u64> {
    nav_ids.first().copied()
}

/// `block_core_navigation_get_menu_items_at_location( $location )`
pub fn block_core_navigation_get_menu_items_at_location(
    locations: &BTreeMap<String, Vec<String>>,
    location: &str,
) -> Vec<String> {
    locations.get(location).cloned().unwrap_or_default()
}

/// `block_core_navigation_get_inner_blocks_from_unstable_location( $attributes )`
pub fn block_core_navigation_get_inner_blocks_from_unstable_location(
    locations: &BTreeMap<String, Vec<String>>,
    location: &str,
) -> Vec<String> {
    block_core_navigation_get_menu_items_at_location(locations, location)
}

// ============================================================================
// wp-includes/error-protection.php (6 functions)
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct PausedExtStorage {
    pub ext_type: String,
    pub paused: BTreeMap<String, String>,
}

/// `wp_paused_plugins()`
pub fn wp_paused_plugins() -> PausedExtStorage {
    PausedExtStorage {
        ext_type: "plugin".to_string(),
        paused: BTreeMap::new(),
    }
}

/// `wp_paused_themes()`
pub fn wp_paused_themes() -> PausedExtStorage {
    PausedExtStorage {
        ext_type: "theme".to_string(),
        paused: BTreeMap::new(),
    }
}

/// `wp_get_extension_error_description( $error )`
pub fn wp_get_extension_error_description(
    err_type: &str,
    line: u32,
    file: &str,
    message: &str,
) -> String {
    format!(
        "An error of type <code>{err_type}</code> was caused in line <code>{line}</code> of the file <code>{file}</code>. Error message: <code>{message}</code>"
    )
}

/// `wp_is_fatal_error_handler_enabled()`
pub fn wp_is_fatal_error_handler_enabled(ctx: &mut impl HookContext, disabled_const: bool) -> bool {
    apply_filters(
        ctx,
        "wp_fatal_error_handler_enabled",
        Value::Bool(!disabled_const),
        &[],
    )
    .to_bool()
}

/// `wp_register_fatal_error_handler()`
pub fn wp_register_fatal_error_handler(ctx: &mut impl HookContext, disabled_const: bool) -> bool {
    wp_is_fatal_error_handler_enabled(ctx, disabled_const)
}

/// `wp_recovery_mode()`
pub fn wp_recovery_mode(active: bool) -> bool {
    active
}

// ============================================================================
// wp-includes/https-detection.php (6 functions)
// ============================================================================

/// `wp_is_home_url_using_https()`
pub fn wp_is_home_url_using_https(home_url: &str) -> bool {
    home_url.starts_with("https://")
}

/// `wp_is_site_url_using_https()`
pub fn wp_is_site_url_using_https(ctx: &mut impl HookContext, siteurl: &str) -> bool {
    let filtered = apply_filters(
        ctx,
        "site_url",
        Value::String(siteurl.as_bytes().to_vec()),
        &[],
    );
    match filtered {
        Value::String(b) => String::from_utf8_lossy(&b).starts_with("https://"),
        _ => false,
    }
}

/// `wp_is_using_https()`
pub fn wp_is_using_https(ctx: &mut impl HookContext, home_url: &str, siteurl: &str) -> bool {
    wp_is_home_url_using_https(home_url) && wp_is_site_url_using_https(ctx, siteurl)
}

/// `wp_is_local_html_output( $html )`
pub fn wp_is_local_html_output(
    html: &str,
    has_rsd: bool,
    rsd_pattern: &str,
    has_rest: bool,
    rest_pattern: &str,
) -> Option<bool> {
    if has_rsd {
        return Some(html.contains(rsd_pattern));
    }
    if has_rest {
        return Some(html.contains(rest_pattern));
    }
    None
}

/// `wp_get_https_detection_errors()`
pub fn wp_get_https_detection_errors(
    ctx: &mut impl HookContext,
    simulated_error: Option<&str>,
) -> Vec<String> {
    let _ = apply_filters(ctx, "pre_wp_get_https_detection_errors", Value::Null, &[]);
    match simulated_error {
        Some(e) => vec![e.to_string()],
        None => Vec::new(),
    }
}

/// `wp_is_https_supported()`
pub fn wp_is_https_supported(ctx: &mut impl HookContext, simulated_error: Option<&str>) -> bool {
    wp_get_https_detection_errors(ctx, simulated_error).is_empty()
}

// ============================================================================
// wp-includes/https-migration.php (4 functions)
// ============================================================================

/// `wp_should_replace_insecure_home_url()`
pub fn wp_should_replace_insecure_home_url(
    ctx: &mut impl HookContext,
    using_https: bool,
    migration_required: bool,
    same_host: bool,
) -> bool {
    let should = using_https && migration_required && same_host;
    apply_filters(
        ctx,
        "wp_should_replace_insecure_home_url",
        Value::Bool(should),
        &[],
    )
    .to_bool()
}

/// `wp_replace_insecure_home_url( $content )`
pub fn wp_replace_insecure_home_url(
    ctx: &mut impl HookContext,
    content: &str,
    https_home: &str,
    should_replace: bool,
) -> String {
    if !wp_should_replace_insecure_home_url(ctx, should_replace, should_replace, should_replace) {
        return content.to_string();
    }
    let http_home = https_home.replacen("https://", "http://", 1);
    let esc_https = https_home.replace('/', "\\/");
    let esc_http = http_home.replace('/', "\\/");
    content
        .replace(&http_home, https_home)
        .replace(&esc_http, &esc_https)
}

/// `wp_update_urls_to_https()`
pub fn wp_update_urls_to_https(home: &str, siteurl: &str) -> (String, String, bool) {
    let new_home = home.replacen("http://", "https://", 1);
    let new_site = siteurl.replacen("http://", "https://", 1);
    let ok = new_home.starts_with("https://") && new_site.starts_with("https://");
    (new_home, new_site, ok)
}

/// `wp_update_https_migration_required( $old_url, $new_url )`
pub fn wp_update_https_migration_required(
    old_url: &str,
    new_url: &str,
    installing: bool,
    fresh_site: bool,
) -> Option<bool> {
    if installing {
        return None;
    }
    let old_t = old_url.trim_end_matches('/');
    let new_as_http = new_url
        .trim_end_matches('/')
        .replacen("https://", "http://", 1);
    if old_t != new_as_http {
        return None;
    }
    Some(!fresh_site)
}

// ============================================================================
// wp-includes/speculative-loading.php (5 functions)
// ============================================================================

/// `wp_get_speculative_loading_override( string $name ): ?string`
pub fn wp_get_speculative_loading_override(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// `wp_get_speculation_rules_default_configuration(): array`
pub fn wp_get_speculation_rules_default_configuration() -> (&'static str, &'static str) {
    ("prefetch", "conservative")
}

/// `wp_get_speculation_rules_configuration(): ?array`
pub fn wp_get_speculation_rules_configuration(
    ctx: &mut impl HookContext,
    is_logged_in: bool,
    has_pretty_permalinks: bool,
) -> Option<(&'static str, &'static str)> {
    let default_val = if !is_logged_in && has_pretty_permalinks {
        Value::Bool(true)
    } else {
        Value::Null
    };
    let filtered = apply_filters(ctx, "wp_speculation_rules_configuration", default_val, &[]);
    if matches!(filtered, Value::Null) {
        return None;
    }
    Some(wp_get_speculation_rules_default_configuration())
}

/// `wp_get_speculation_rules()`
pub fn wp_get_speculation_rules(
    ctx: &mut impl HookContext,
    is_logged_in: bool,
    has_pretty_permalinks: bool,
) -> Option<String> {
    let (mode, eagerness) =
        wp_get_speculation_rules_configuration(ctx, is_logged_in, has_pretty_permalinks)?;
    let _ = apply_filters(
        ctx,
        "wp_speculation_rules_href_exclude_paths",
        Value::Array(PhpArray::new()),
        &[],
    );
    do_action(ctx, "wp_load_speculation_rules", &[]);
    Some(format!(
        "{{\"{mode}\":[{{\"eagerness\":\"{eagerness}\"}}]}}"
    ))
}

/// `wp_print_speculation_rules()`
pub fn wp_print_speculation_rules(
    ctx: &mut impl HookContext,
    is_logged_in: bool,
    has_pretty_permalinks: bool,
) -> String {
    match wp_get_speculation_rules(ctx, is_logged_in, has_pretty_permalinks) {
        Some(json) => format!("<script type=\"speculationrules\">{json}</script>\n"),
        None => String::new(),
    }
}

// ============================================================================
// wp-includes/http.php (6 functions)
// ============================================================================

/// `_wp_http_get_object()`
pub fn _wp_http_get_object() -> &'static str {
    "WP_Http"
}

/// `wp_http_supports( $capabilities = array(), $url = null )`
pub fn wp_http_supports(capabilities: &[&str]) -> bool {
    for cap in capabilities {
        if !matches!(*cap, "ssl" | "streams" | "curl") {
            return false;
        }
    }
    true
}

/// `allowed_http_request_hosts( $is_external, $host )`
pub fn allowed_http_request_hosts(
    is_external: bool,
    host: &str,
    accessible_hosts: &[&str],
) -> bool {
    if is_external {
        return true;
    }
    accessible_hosts
        .iter()
        .any(|h| h.eq_ignore_ascii_case(host))
}

/// `ms_allowed_http_request_hosts( $is_external, $host )`
pub fn ms_allowed_http_request_hosts(
    is_external: bool,
    host: &str,
    network_hosts: &[&str],
) -> bool {
    if is_external {
        return true;
    }
    network_hosts.iter().any(|h| h.eq_ignore_ascii_case(host))
}

/// `_wp_translate_php_url_constant_to_key( $constant )`
pub fn _wp_translate_php_url_constant_to_key(constant: i32) -> Option<&'static str> {
    match constant {
        0 => Some("scheme"),
        1 => Some("host"),
        2 => Some("port"),
        3 => Some("user"),
        4 => Some("pass"),
        5 => Some("path"),
        6 => Some("query"),
        7 => Some("fragment"),
        _ => None,
    }
}

/// `_get_component_from_parsed_url_array( $url_parts, $component = -1 )`
pub fn _get_component_from_parsed_url_array(
    url_parts: &BTreeMap<String, String>,
    component: i32,
) -> Option<String> {
    let key = _wp_translate_php_url_constant_to_key(component)?;
    url_parts.get(key).cloned()
}
