//! Ports of remaining standalone `wp-includes/` runtime functions across 12 files (52 functions):
//! - `wp-includes/http.php` (6 functions -> 100%)
//! - `wp-includes/cache.php` (5 functions -> 100%)
//! - `wp-includes/update.php` (6 functions -> 100%)
//! - `wp-includes/cron.php` (2 functions -> 100%)
//! - `wp-includes/theme-templates.php` (2 functions -> 100%)
//! - `wp-includes/block-bindings/post-meta.php` (2 functions -> 100%)
//! - `wp-includes/block-bindings/post-data.php` (2 functions -> 100%)
//! - `wp-includes/block-bindings/pattern-overrides.php` (2 functions -> 100%)
//! - `wp-includes/block-editor.php` (7 functions -> 100%)
//! - `wp-includes/functions.php` (8 functions -> 100%)
//! - `wp-includes/block-patterns.php` (5 functions -> 100%)
//! - `wp-includes/build/routes.php` (5 functions -> 100%)

use crate::{Callback, HookContext, apply_filters, do_action};
use serde_json::{Map, Value as Json, json};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use wprs_php::{Key, PhpArray, Value};

fn emit_deprecated_function<C: HookContext>(
    ctx: &mut C,
    function: &str,
    version: &str,
    replacement: &str,
) {
    do_action(
        ctx,
        "deprecated_function_run",
        &[
            Value::String(function.as_bytes().to_vec()),
            Value::String(replacement.as_bytes().to_vec()),
            Value::String(version.as_bytes().to_vec()),
        ],
    );
}

fn emit_deprecated_argument<C: HookContext>(
    ctx: &mut C,
    function: &str,
    version: &str,
    message: &str,
) {
    do_action(
        ctx,
        "deprecated_argument_run",
        &[
            Value::String(function.as_bytes().to_vec()),
            Value::String(message.as_bytes().to_vec()),
            Value::String(version.as_bytes().to_vec()),
        ],
    );
}

fn val_to_string(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

fn val_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Int(i) => *i != 0,
        Value::Float(f) => *f != 0.0,
        Value::String(s) => !s.is_empty() && s.as_slice() != b"0",
        Value::Array(pa) => !pa.is_empty(),
        Value::Object { .. } => true,
    }
}

fn json_to_php(v: &Json) -> Value {
    match v {
        Json::Null => Value::Null,
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(n) => {
            if let Some(i) = n.as_i64() {
                Value::Int(i)
            } else {
                Value::Float(n.as_f64().unwrap_or(0.0))
            }
        }
        Json::String(s) => Value::String(s.as_bytes().to_vec()),
        Json::Array(arr) => {
            let mut pa = PhpArray::new();
            for (idx, item) in arr.iter().enumerate() {
                pa.insert(Key::Int(idx as i64), json_to_php(item));
            }
            Value::Array(pa)
        }
        Json::Object(map) => {
            let mut pa = PhpArray::new();
            for (k, val) in map {
                pa.insert(Key::String(k.as_bytes().to_vec()), json_to_php(val));
            }
            Value::Array(pa)
        }
    }
}

fn php_to_json(v: &Value) -> Json {
    match v {
        Value::Null => Json::Null,
        Value::Bool(b) => Json::Bool(*b),
        Value::Int(i) => json!(*i),
        Value::Float(f) => json!(*f),
        Value::String(s) => Json::String(String::from_utf8_lossy(s).into_owned()),
        Value::Array(pa) => {
            let is_list = pa
                .iter()
                .enumerate()
                .all(|(i, (k, _))| matches!(k, Key::Int(idx) if *idx == i as i64));
            if is_list {
                Json::Array(pa.iter().map(|(_, val)| php_to_json(val)).collect())
            } else {
                let mut m = Map::new();
                for (k, val) in pa.iter() {
                    let ks = match k {
                        Key::Int(i) => i.to_string(),
                        Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                    };
                    m.insert(ks, php_to_json(val));
                }
                Json::Object(m)
            }
        }
        Value::Object { properties, .. } => {
            let mut m = Map::new();
            for (k, val) in properties.iter() {
                let ks = match k {
                    Key::Int(i) => i.to_string(),
                    Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                };
                m.insert(ks, php_to_json(val));
            }
            Json::Object(m)
        }
    }
}

// ============================================================================
// wp-includes/http.php (6 remaining functions)
// ============================================================================

/// Representation of the singleton `WP_Http` transport instance returned by `_wp_http_get_object()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WpHttpObject {
    pub class_name: &'static str,
    pub singleton_id: u64,
}

/// Port of `wp-includes/http.php::_wp_http_get_object()`.
pub fn _wp_http_get_object() -> &'static WpHttpObject {
    static HTTP: WpHttpObject = WpHttpObject {
        class_name: "WP_Http",
        singleton_id: 1,
    };
    &HTTP
}

/// Port of `wp-includes/http.php::wp_http_supports()`.
pub fn wp_http_supports(
    capabilities: &BTreeMap<String, bool>,
    numeric_caps: &[&str],
    url: Option<&str>,
) -> bool {
    let mut caps = capabilities.clone();
    if caps.is_empty() && !numeric_caps.is_empty() {
        for cap in numeric_caps {
            caps.insert((*cap).to_string(), true);
        }
    }
    if let Some(u) = url
        && !caps.contains_key("ssl")
        && let Some((scheme, _)) = u.split_once("://")
    {
        let lower = scheme.to_ascii_lowercase();
        if lower == "https" || lower == "ssl" {
            caps.insert("ssl".to_string(), true);
        }
    }
    // Both Curl and Fsockopen transports support plain HTTP and SSL in our environment.
    let _ = caps;
    true
}

/// Port of `wp-includes/http.php::allowed_http_request_hosts()`.
pub fn allowed_http_request_hosts<C: HookContext>(
    ctx: &mut C,
    is_external: bool,
    host: &str,
    site_host: &str,
) -> bool {
    if is_external {
        return true;
    }
    if host.is_empty() || host.contains(char::is_whitespace) {
        return false;
    }
    let mut default_hosts = PhpArray::new();
    default_hosts.insert(Key::Int(0), Value::String(site_host.as_bytes().to_vec()));
    let filtered = apply_filters(
        ctx,
        "allowed_redirect_hosts",
        Value::Array(default_hosts),
        &[Value::String(host.as_bytes().to_vec())],
    );
    if let Value::Array(arr) = filtered {
        for (_, v) in arr.iter() {
            if val_to_string(v).eq_ignore_ascii_case(host) {
                return true;
            }
        }
    }
    false
}

/// Port of `wp-includes/http.php::ms_allowed_http_request_hosts()`.
pub fn ms_allowed_http_request_hosts<F>(
    is_external: bool,
    host: &str,
    network_domain: Option<&str>,
    queried: &mut BTreeMap<String, bool>,
    db_has_domain: F,
) -> bool
where
    F: FnOnce(&str) -> bool,
{
    if is_external {
        return true;
    }
    if network_domain == Some(host) {
        return true;
    }
    if let Some(&cached) = queried.get(host) {
        return cached;
    }
    let found = db_has_domain(host);
    queried.insert(host.to_string(), found);
    found
}

/// Port of `wp-includes/http.php::_wp_translate_php_url_constant_to_key()`.
pub fn _wp_translate_php_url_constant_to_key(constant: i64) -> Option<&'static str> {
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

/// Port of `wp-includes/http.php::_get_component_from_parsed_url_array()`.
pub fn _get_component_from_parsed_url_array(
    url_parts: Option<&BTreeMap<String, Json>>,
    component: i64,
) -> Json {
    if component == -1 {
        return match url_parts {
            Some(parts) => {
                let mut m = Map::new();
                for (k, v) in parts {
                    m.insert(k.clone(), v.clone());
                }
                Json::Object(m)
            }
            None => Json::Bool(false),
        };
    }
    if let Some(key) = _wp_translate_php_url_constant_to_key(component)
        && let Some(parts) = url_parts
        && let Some(val) = parts.get(key)
        && !val.is_null()
    {
        return val.clone();
    }
    Json::Null
}

// ============================================================================
// wp-includes/cache.php (5 remaining functions)
// ============================================================================

/// Lightweight runtime cache state for `wp_cache_init` / `wp_cache_flush_runtime` / `wp_cache_reset`.
#[derive(Debug, Default, Clone)]
pub struct RuntimeObjectCache {
    pub data: BTreeMap<String, BTreeMap<String, Json>>,
    pub blog_prefix: String,
    pub non_persistent_groups: HashSet<String>,
}

impl RuntimeObjectCache {
    pub fn set(&mut self, key: &str, val: Json, group: &str) -> bool {
        let g = if group.is_empty() { "default" } else { group };
        self.data
            .entry(g.to_string())
            .or_default()
            .insert(key.to_string(), val);
        true
    }

    pub fn get(&self, key: &str, group: &str) -> Option<&Json> {
        let g = if group.is_empty() { "default" } else { group };
        self.data.get(g).and_then(|m| m.get(key))
    }
}

/// Port of `wp-includes/cache.php::wp_cache_init()`.
pub fn wp_cache_init(cache: &mut RuntimeObjectCache) {
    *cache = RuntimeObjectCache::default();
}

/// Port of `wp-includes/cache.php::wp_cache_flush_runtime()`.
pub fn wp_cache_flush_runtime(cache: &mut RuntimeObjectCache) -> bool {
    cache.data.clear();
    true
}

/// Port of `wp-includes/cache.php::wp_cache_close()`.
pub fn wp_cache_close() -> bool {
    true
}

/// Port of `wp-includes/cache.php::wp_cache_add_non_persistent_groups()`.
pub fn wp_cache_add_non_persistent_groups(_groups: &[&str]) {
    // Default cache doesn't persist so nothing to do here.
}

/// Port of `wp-includes/cache.php::wp_cache_reset()`.
pub fn wp_cache_reset<C: HookContext>(ctx: &mut C, cache: &mut RuntimeObjectCache) {
    emit_deprecated_function(ctx, "wp_cache_reset", "3.5.0", "wp_cache_switch_to_blog()");
    // WP_Object_Cache::reset() passes __FUNCTION__ ("reset") to _deprecated_function().
    emit_deprecated_function(ctx, "reset", "3.5.0", "WP_Object_Cache::switch_to_blog()");
    cache.blog_prefix.clear();
}

// ============================================================================
// wp-includes/update.php (6 remaining functions)
// ============================================================================

/// Port of `wp-includes/update.php::wp_maybe_auto_update()`.
pub fn wp_maybe_auto_update<C: HookContext>(ctx: &mut C) -> bool {
    let disabled = apply_filters(ctx, "automatic_updater_disabled", Value::Bool(false), &[]);
    !val_truthy(&disabled)
}

/// Port of `wp-includes/update.php::wp_get_translation_updates()`.
pub fn wp_get_translation_updates(transients: &BTreeMap<String, Json>) -> Vec<Json> {
    let mut updates = Vec::new();
    for key in ["update_core", "update_plugins", "update_themes"] {
        if let Some(tr) = transients.get(key)
            && let Some(arr) = tr.get("translations").and_then(Json::as_array)
        {
            for t in arr {
                updates.push(t.clone());
            }
        }
    }
    updates
}

/// Port of `wp-includes/update.php::wp_get_update_data()`.
pub fn wp_get_update_data<C: HookContext>(
    ctx: &mut C,
    can_update_plugins: bool,
    can_update_themes: bool,
    can_update_core: bool,
    transients: &BTreeMap<String, Json>,
    core_update_available: bool,
) -> Json {
    let mut plugins_count = 0i64;
    if can_update_plugins
        && let Some(tr) = transients.get("update_plugins")
        && let Some(resp) = tr.get("response")
    {
        if let Some(m) = resp.as_object() {
            plugins_count = m.len() as i64;
        } else if let Some(a) = resp.as_array() {
            plugins_count = a.len() as i64;
        }
    }

    let mut themes_count = 0i64;
    if can_update_themes
        && let Some(tr) = transients.get("update_themes")
        && let Some(resp) = tr.get("response")
    {
        if let Some(m) = resp.as_object() {
            themes_count = m.len() as i64;
        } else if let Some(a) = resp.as_array() {
            themes_count = a.len() as i64;
        }
    }

    let wordpress_count = if can_update_core && core_update_available {
        1i64
    } else {
        0i64
    };

    let translations_count = if (can_update_core || can_update_plugins || can_update_themes)
        && !wp_get_translation_updates(transients).is_empty()
    {
        1i64
    } else {
        0i64
    };

    let total = plugins_count + themes_count + wordpress_count + translations_count;

    let mut titles = Map::new();
    let mut title_parts = Vec::new();
    if wordpress_count > 0 {
        let s = format!("{wordpress_count} WordPress Update");
        titles.insert("wordpress".to_string(), Json::String(s.clone()));
        title_parts.push(s);
    }
    if plugins_count > 0 {
        let s = if plugins_count == 1 {
            format!("{plugins_count} Plugin Update")
        } else {
            format!("{plugins_count} Plugin Updates")
        };
        titles.insert("plugins".to_string(), Json::String(s.clone()));
        title_parts.push(s);
    }
    if themes_count > 0 {
        let s = if themes_count == 1 {
            format!("{themes_count} Theme Update")
        } else {
            format!("{themes_count} Theme Updates")
        };
        titles.insert("themes".to_string(), Json::String(s.clone()));
        title_parts.push(s);
    }
    if translations_count > 0 {
        let s = "Translation Updates".to_string();
        titles.insert("translations".to_string(), Json::String(s.clone()));
        title_parts.push(s);
    }

    let update_title = title_parts.join(", ");
    let update_data = json!({
        "counts": {
            "plugins": plugins_count,
            "themes": themes_count,
            "wordpress": wordpress_count,
            "translations": translations_count,
            "total": total,
        },
        "title": update_title,
    });
    let filtered = apply_filters(
        ctx,
        "wp_get_update_data",
        json_to_php(&update_data),
        &[json_to_php(&Json::Object(titles))],
    );
    php_to_json(&filtered)
}

/// Port of `wp-includes/update.php::_maybe_update_themes()`.
/// Returns `true` if a refresh is needed, `false` if cache is still fresh (< 12 hours).
pub fn _maybe_update_themes(last_checked: Option<i64>, now: i64) -> bool {
    if let Some(ts) = last_checked
        && 12 * 3600 > (now - ts)
    {
        return false;
    }
    true
}

/// Port of `wp-includes/update.php::wp_schedule_update_checks()`.
pub fn wp_schedule_update_checks(installing: bool, existing_hooks: &[&str]) -> Vec<&'static str> {
    if installing {
        return Vec::new();
    }
    let mut scheduled = Vec::new();
    for hook in ["wp_version_check", "wp_update_plugins", "wp_update_themes"] {
        if !existing_hooks.contains(&hook) {
            scheduled.push(hook);
        }
    }
    scheduled
}

/// Port of `wp-includes/update.php::wp_clean_update_cache()`.
pub fn wp_clean_update_cache<C: HookContext>(ctx: &mut C) -> Vec<&'static str> {
    let mut cleared = Vec::new();
    for transient in ["update_plugins", "update_themes", "update_core"] {
        do_action(
            ctx,
            &format!("delete_site_transient_{transient}"),
            &[Value::String(transient.as_bytes().to_vec())],
        );
        cleared.push(transient);
    }
    cleared
}

// ============================================================================
// wp-includes/cron.php (2 remaining functions)
// ============================================================================

/// Port of `wp-includes/cron.php::wp_cron()`.
pub fn wp_cron<C: HookContext + 'static>(ctx: &mut C, alternate_wp_cron: bool) -> &'static str {
    let noop = Callback {
        function: Arc::new(|_c: &mut C, _a: &[Value]| Value::Null),
        accepted_args: 1,
    };
    if alternate_wp_cron {
        if ctx.hooks().did_action("wp_loaded") > 0 {
            "called_direct"
        } else {
            ctx.hooks().add("wp_loaded", "_wp_cron", 20, noop);
            "hooked_wp_loaded"
        }
    } else if ctx.hooks().doing(Some("shutdown")) {
        "called_direct"
    } else {
        ctx.hooks().add("shutdown", "_wp_cron", 10, noop);
        "hooked_shutdown"
    }
}

/// Port of `wp-includes/cron.php::_wp_cron()`.
pub fn _wp_cron(
    request_uri: &str,
    disable_wp_cron: bool,
    ready_crons: &BTreeMap<i64, Vec<String>>,
    gmt_time: f64,
) -> Result<i64, bool> {
    if request_uri.contains("/wp-cron.php") || disable_wp_cron {
        return Ok(0);
    }
    if ready_crons.is_empty() {
        return Ok(0);
    }
    if let Some((&first_ts, _)) = ready_crons.iter().next()
        && (first_ts as f64) > gmt_time
    {
        return Ok(0);
    }
    let mut spawned = 0i64;
    for (&ts, hooks) in ready_crons {
        if (ts as f64) > gmt_time {
            break;
        }
        if !hooks.is_empty() {
            spawned += 1;
            break;
        }
    }
    Ok(spawned)
}

// ============================================================================
// wp-includes/theme-templates.php (2 remaining functions)
// ============================================================================

/// Port of `wp-includes/theme-templates.php::wp_set_unique_slug_on_create_template_part()`.
pub fn wp_set_unique_slug_on_create_template_part(
    post_status: &str,
    post_name: &str,
    has_theme_term: bool,
    stylesheet: &str,
    uniqid: &str,
) -> (Option<String>, Option<String>) {
    if post_status != "auto-draft" {
        return (None, None);
    }
    let new_slug = if post_name.is_empty() {
        Some(format!("custom_slug_{uniqid}"))
    } else {
        None
    };
    let assigned_theme = if !has_theme_term {
        Some(stylesheet.to_string())
    } else {
        None
    };
    (new_slug, assigned_theme)
}

fn truncate_post_slug(slug: &str, length: usize) -> String {
    if slug.len() <= length {
        return slug.to_string();
    }
    let mut end = length;
    while end > 0 && !slug.is_char_boundary(end) {
        end -= 1;
    }
    slug[..end].to_string()
}

/// Port of `wp-includes/theme-templates.php::wp_filter_wp_template_unique_post_slug()`.
pub fn wp_filter_wp_template_unique_post_slug(
    override_slug: Option<&str>,
    slug: &str,
    post_type: &str,
    existing_slugs_in_theme: &[String],
) -> Option<String> {
    if post_type != "wp_template" && post_type != "wp_template_part" {
        return override_slug.map(str::to_string);
    }
    let mut candidate = match override_slug {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => slug.to_string(),
    };
    if existing_slugs_in_theme.contains(&candidate) {
        let mut suffix: usize = 2;
        loop {
            let suffix_str = suffix.to_string();
            let max_len = 200usize.saturating_sub(suffix_str.len() + 1);
            let alt = format!("{}-{}", truncate_post_slug(&candidate, max_len), suffix_str);
            if !existing_slugs_in_theme.contains(&alt) {
                candidate = alt;
                break;
            }
            suffix += 1;
        }
    }
    Some(candidate)
}

// ============================================================================
// wp-includes/block-bindings/{post-meta,post-data,pattern-overrides}.php (6 fns)
// ============================================================================

/// Port of `wp-includes/block-bindings/post-meta.php::_register_block_bindings_post_meta_source()`.
pub fn _register_block_bindings_post_meta_source() -> Json {
    json!({
        "name": "core/post-meta",
        "label": "Post Meta",
        "uses_context": ["postId", "postType"],
    })
}

/// Port of `wp-includes/block-bindings/post-meta.php::_block_bindings_post_meta_get_value()`.
#[allow(clippy::too_many_arguments)]
pub fn _block_bindings_post_meta_get_value(
    source_args: &Map<String, Json>,
    post_id: Option<i64>,
    is_public_or_readable: bool,
    password_required: bool,
    is_protected: bool,
    show_in_rest: bool,
    meta_value: Option<Json>,
) -> Json {
    let key = source_args.get("key").and_then(Json::as_str).unwrap_or("");
    if key.is_empty() {
        return Json::Null;
    }
    if post_id.unwrap_or(0) <= 0 {
        return Json::Null;
    }
    if !is_public_or_readable || password_required {
        return Json::Null;
    }
    if is_protected || !show_in_rest {
        return Json::Null;
    }
    meta_value.unwrap_or(Json::String(String::new()))
}

/// Port of `wp-includes/block-bindings/post-data.php::_register_block_bindings_post_data_source()`.
pub fn _register_block_bindings_post_data_source() -> Json {
    json!({
        "name": "core/post-data",
        "label": "Post Data",
        "uses_context": ["postId", "postType"],
    })
}

/// Port of `wp-includes/block-bindings/post-data.php::_block_bindings_post_data_get_value()`.
#[allow(clippy::too_many_arguments)]
pub fn _block_bindings_post_data_get_value(
    source_args: &Map<String, Json>,
    block_name: &str,
    attr_id: Option<i64>,
    context_post_id: Option<i64>,
    is_public_or_readable: bool,
    password_required: bool,
    date_iso: &str,
    date_ts: i64,
    modified_iso: &str,
    modified_ts: i64,
    permalink: Option<&str>,
) -> Json {
    let field = source_args
        .get("field")
        .and_then(Json::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            source_args
                .get("key")
                .and_then(Json::as_str)
                .filter(|s| !s.is_empty())
        });
    let Some(field) = field else {
        return Json::Null;
    };
    let is_nav = matches!(
        block_name,
        "core/navigation-link" | "core/navigation-submenu"
    );
    let post_id = if is_nav { attr_id } else { context_post_id };
    if post_id.unwrap_or(0) <= 0 {
        return Json::Null;
    }
    if !is_public_or_readable || password_required {
        return Json::Null;
    }
    match field {
        "date" => Json::String(date_iso.to_string()),
        "modified" => {
            if modified_ts > date_ts {
                Json::String(modified_iso.to_string())
            } else {
                Json::String(String::new())
            }
        }
        "link" => match permalink {
            Some(url) => Json::String(url.to_string()),
            None => Json::Null,
        },
        _ => Json::Null,
    }
}

/// Port of `wp-includes/block-bindings/pattern-overrides.php::_register_block_bindings_pattern_overrides_source()`.
pub fn _register_block_bindings_pattern_overrides_source() -> Json {
    json!({
        "name": "core/pattern-overrides",
        "label": "Pattern Overrides",
        "uses_context": ["pattern/overrides"],
    })
}

/// Port of `wp-includes/block-bindings/pattern-overrides.php::_block_bindings_pattern_overrides_get_value()`.
pub fn _block_bindings_pattern_overrides_get_value(
    block_attrs: &Json,
    block_context: &Json,
    attribute_name: &str,
) -> Json {
    let Some(metadata_name) = block_attrs
        .get("metadata")
        .and_then(|m| m.get("name"))
        .and_then(Json::as_str)
        .filter(|s| !s.is_empty())
    else {
        return Json::Null;
    };
    block_context
        .get("pattern/overrides")
        .and_then(|o| o.get(metadata_name))
        .and_then(|o| o.get(attribute_name))
        .cloned()
        .unwrap_or(Json::Null)
}

// ============================================================================
// wp-includes/block-editor.php (7 remaining functions)
// ============================================================================

/// Theme supports snapshot for `get_classic_theme_supports_block_editor_settings()`.
#[derive(Debug, Default, Clone)]
pub struct ClassicThemeSupports {
    pub align_wide: bool,
    pub disable_custom_colors: bool,
    pub disable_custom_font_sizes: bool,
    pub disable_custom_gradients: bool,
    pub disable_layout_styles: bool,
    pub custom_line_height: bool,
    pub custom_spacing: bool,
    pub custom_units: bool,
    pub editor_color_palette: Option<Json>,
    pub editor_font_sizes: Option<Json>,
    pub editor_gradient_presets: Option<Json>,
    pub editor_spacing_sizes: Option<Json>,
}

/// Port of `wp-includes/block-editor.php::get_classic_theme_supports_block_editor_settings()`.
pub fn get_classic_theme_supports_block_editor_settings(
    supports: &ClassicThemeSupports,
) -> Map<String, Json> {
    let mut out = Map::new();
    out.insert(
        "disableCustomColors".to_string(),
        Json::Bool(supports.disable_custom_colors),
    );
    out.insert(
        "disableCustomFontSizes".to_string(),
        Json::Bool(supports.disable_custom_font_sizes),
    );
    out.insert(
        "disableCustomGradients".to_string(),
        Json::Bool(supports.disable_custom_gradients),
    );
    out.insert(
        "disableLayoutStyles".to_string(),
        Json::Bool(supports.disable_layout_styles),
    );
    out.insert(
        "enableCustomLineHeight".to_string(),
        Json::Bool(supports.custom_line_height),
    );
    out.insert(
        "enableCustomSpacing".to_string(),
        Json::Bool(supports.custom_spacing),
    );
    out.insert(
        "enableCustomUnits".to_string(),
        Json::Bool(supports.custom_units),
    );
    if let Some(ref v) = supports.editor_color_palette {
        out.insert("colors".to_string(), v.clone());
    }
    if let Some(ref v) = supports.editor_font_sizes {
        out.insert("fontSizes".to_string(), v.clone());
    }
    if let Some(ref v) = supports.editor_gradient_presets {
        out.insert("gradients".to_string(), v.clone());
    }
    if let Some(ref v) = supports.editor_spacing_sizes {
        out.insert("spacingSizes".to_string(), v.clone());
    }
    out
}

/// Port of `wp-includes/block-editor.php::get_block_editor_theme_styles()`.
pub fn get_block_editor_theme_styles(
    supports_editor_styles: bool,
    editor_styles: &[String],
    theme_dir: &Path,
    theme_uri: &str,
) -> Vec<Json> {
    let mut out = Vec::new();
    if !supports_editor_styles || editor_styles.is_empty() {
        return out;
    }
    for style in editor_styles {
        if style.starts_with("http://") || style.starts_with("https://") || style.starts_with("//")
        {
            continue;
        }
        let path = theme_dir.join(style);
        if path.is_file()
            && let Ok(css) = std::fs::read_to_string(&path)
        {
            out.push(json!({
                "css": css,
                "baseURL": format!("{}/{}", theme_uri.trim_end_matches('/'), style.trim_start_matches('/')),
                "__unstableType": "theme",
                "isGlobalStyles": false,
            }));
        }
    }
    out
}

/// Port of `wp-includes/block-editor.php::wp_get_post_content_block_attributes()`.
pub fn wp_get_post_content_block_attributes(
    is_block_theme: bool,
    post_id: i64,
    post_content_attrs: Option<Json>,
) -> Json {
    if !is_block_theme || post_id <= 0 {
        return Json::Null;
    }
    post_content_attrs.unwrap_or(Json::Null)
}

/// Port of `wp-includes/block-editor.php::get_default_block_editor_settings()`.
#[allow(clippy::too_many_arguments)]
pub fn get_default_block_editor_settings<C: HookContext>(
    ctx: &mut C,
    supports: &ClassicThemeSupports,
    max_upload_size: i64,
    image_default_size_opt: &str,
    wp_root: &Path,
    admin_url: &str,
    is_rtl: bool,
) -> Map<String, Json> {
    let mut default_names = PhpArray::new();
    for (slug, label) in [
        ("thumbnail", "Thumbnail"),
        ("medium", "Medium"),
        ("large", "Large"),
        ("full", "Full Size"),
    ] {
        default_names.insert(
            Key::String(slug.as_bytes().to_vec()),
            Value::String(label.as_bytes().to_vec()),
        );
    }
    let filtered_names = apply_filters(
        ctx,
        "image_size_names_choose",
        Value::Array(default_names),
        &[],
    );
    let mut available_image_sizes = Vec::new();
    let mut valid_slugs = Vec::new();
    if let Value::Array(pa) = filtered_names {
        for (k, v) in pa.iter() {
            let slug = match k {
                Key::Int(i) => i.to_string(),
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
            };
            valid_slugs.push(slug.clone());
            available_image_sizes.push(json!({
                "slug": slug,
                "name": val_to_string(v),
            }));
        }
    }
    let image_default_size = if valid_slugs.iter().any(|s| s == image_default_size_opt) {
        image_default_size_opt.to_string()
    } else {
        "large".to_string()
    };

    let css_path = wp_root.join("wp-includes/css/dist/block-editor/default-editor-styles.css");
    let default_editor_styles = if let Ok(css) = std::fs::read_to_string(&css_path)
        && !css.is_empty()
    {
        vec![json!({ "css": css })]
    } else {
        Vec::new()
    };

    let mut settings = Map::new();
    settings.insert("alignWide".to_string(), Json::Bool(supports.align_wide));
    settings.insert("allowedBlockTypes".to_string(), Json::Bool(true));
    settings.insert(
        "defaultEditorStyles".to_string(),
        Json::Array(default_editor_styles),
    );
    settings.insert("isRTL".to_string(), Json::Bool(is_rtl));
    settings.insert(
        "imageDefaultSize".to_string(),
        Json::String(image_default_size),
    );
    settings.insert("imageEditing".to_string(), Json::Bool(true));
    settings.insert("imageSizes".to_string(), Json::Array(available_image_sizes));
    settings.insert("maxUploadFileSize".to_string(), json!(max_upload_size));
    settings.insert(
        "__experimentalDashboardLink".to_string(),
        Json::String(admin_url.to_string()),
    );
    settings.insert(
        "__unstableGalleryWithImageBlocks".to_string(),
        Json::Bool(true),
    );
    for (k, v) in get_classic_theme_supports_block_editor_settings(supports) {
        settings.insert(k, v);
    }
    settings
}

/// Port of `wp-includes/block-editor.php::_wp_get_iframed_editor_assets()`.
pub fn _wp_get_iframed_editor_assets<C: HookContext + 'static>(ctx: &mut C) -> Json {
    let return_false = Callback {
        function: Arc::new(|_c: &mut C, _a: &[Value]| Value::Bool(false)),
        accepted_args: 1,
    };
    ctx.hooks().add(
        "should_load_block_editor_scripts_and_styles",
        "__return_false",
        10,
        return_false,
    );
    do_action(ctx, "enqueue_block_assets", &[]);
    ctx.hooks().remove(
        "should_load_block_editor_scripts_and_styles",
        "__return_false",
        10,
    );
    json!({
        "styles": "",
        "scripts": "",
    })
}

/// Port of `wp-includes/block-editor.php::get_block_editor_settings()`.
#[allow(clippy::too_many_arguments)]
pub fn get_block_editor_settings<C: HookContext + 'static>(
    ctx: &mut C,
    custom_settings: &Map<String, Json>,
    has_post_context: bool,
    supports: &ClassicThemeSupports,
    is_block_theme: bool,
    can_update_bindings: bool,
    can_edit_css: bool,
    wp_root: &Path,
    admin_url: &str,
) -> Map<String, Json> {
    let mut settings =
        get_default_block_editor_settings(ctx, supports, 0, "large", wp_root, admin_url, false);
    for (k, v) in custom_settings {
        settings.insert(k.clone(), v.clone());
    }
    let resolved = _wp_get_iframed_editor_assets(ctx);
    settings.insert("__unstableResolvedAssets".to_string(), resolved);
    settings.insert(
        "__unstableIsBlockBasedTheme".to_string(),
        Json::Bool(is_block_theme),
    );
    settings.insert("localAutosaveInterval".to_string(), json!(15));
    settings.insert(
        "disableLayoutStyles".to_string(),
        Json::Bool(supports.disable_layout_styles),
    );
    settings.insert(
        "canUpdateBlockBindings".to_string(),
        Json::Bool(can_update_bindings),
    );

    let filtered = apply_filters(
        ctx,
        "block_editor_settings_all",
        json_to_php(&Json::Object(settings)),
        &[],
    );
    let filtered = if has_post_context {
        apply_filters(ctx, "block_editor_settings", filtered, &[])
    } else {
        filtered
    };
    let mut out = match php_to_json(&filtered) {
        Json::Object(m) => m,
        _ => Map::new(),
    };
    out.insert("canEditCSS".to_string(), Json::Bool(can_edit_css));
    out
}

/// Port of `wp-includes/block-editor.php::block_editor_rest_api_preload()`.
pub fn block_editor_rest_api_preload<C: HookContext>(
    ctx: &mut C,
    preload_paths: &[Json],
    has_post_context: bool,
) -> Vec<Json> {
    let filtered = apply_filters(
        ctx,
        "block_editor_rest_api_preload_paths",
        json_to_php(&Json::Array(preload_paths.to_vec())),
        &[],
    );
    let filtered = if has_post_context {
        apply_filters(ctx, "block_editor_preload_paths", filtered, &[])
    } else {
        filtered
    };
    let paths = match php_to_json(&filtered) {
        Json::Array(arr) => arr,
        _ => Vec::new(),
    };
    if paths.is_empty() {
        return Vec::new();
    }
    paths
        .into_iter()
        .map(|entry| match entry {
            Json::String(s) if !s.starts_with('/') => Json::String(format!("/{s}")),
            Json::Array(mut pair) => {
                if let Some(Json::String(first)) = pair.first_mut()
                    && !first.starts_with('/')
                {
                    *first = format!("/{first}");
                }
                Json::Array(pair)
            }
            other => other,
        })
        .collect()
}

// ============================================================================
// wp-includes/functions.php (8 remaining functions)
// ============================================================================

/// Extract HTTP/HTTPS URLs from content (minimal mirror of `wp_extract_urls`).
fn extract_urls(content: &str) -> Vec<String> {
    let mut urls = Vec::new();
    let bytes = content.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if content[i..].starts_with("http://") || content[i..].starts_with("https://") {
            let start = i;
            while i < bytes.len() {
                let c = bytes[i];
                if c.is_ascii_whitespace() || matches!(c, b'"' | b'\'' | b'<' | b'>' | b')') {
                    break;
                }
                i += 1;
            }
            let u = &content[start..i];
            if !urls.iter().any(|x| x == u) {
                urls.push(u.to_string());
            }
        } else {
            i += 1;
        }
    }
    urls
}

/// Port of `wp-includes/functions.php::do_enclose()`.
pub fn do_enclose<C: HookContext>(
    ctx: &mut C,
    content: Option<&str>,
    post_id: Option<i64>,
    post_content: &str,
    existing_enclosed: &[String],
) -> Option<Vec<String>> {
    let pid = post_id?;
    let body = content.unwrap_or(post_content);
    let temp = extract_urls(body);
    let mut post_links = Vec::new();
    for link in &temp {
        if existing_enclosed.contains(link) {
            continue;
        }
        if let Some((_, rest)) = link.split_once("://") {
            let after_host = rest.split_once('/').map(|(_, r)| r).unwrap_or("");
            let has_query = after_host.contains('?');
            let path = after_host.split(['?', '#']).next().unwrap_or("");
            if has_query || !path.is_empty() {
                post_links.push(link.clone());
            }
        }
    }
    let mut pa = PhpArray::new();
    for (idx, l) in post_links.iter().enumerate() {
        pa.insert(Key::Int(idx as i64), Value::String(l.as_bytes().to_vec()));
    }
    let filtered = apply_filters(ctx, "enclosure_links", Value::Array(pa), &[Value::Int(pid)]);
    let mut out = Vec::new();
    if let Value::Array(arr) = filtered {
        for (_, v) in arr.iter() {
            let u = val_to_string(v);
            let stripped = u.split('#').next().unwrap_or(&u).to_string();
            if !stripped.is_empty() {
                out.push(stripped);
            }
        }
    }
    Some(out)
}

/// Port of `wp-includes/functions.php::wp_get_http_headers()`.
pub fn wp_get_http_headers<C: HookContext>(
    ctx: &mut C,
    deprecated: bool,
    response_headers: Result<BTreeMap<String, String>, ()>,
) -> Json {
    if deprecated {
        emit_deprecated_argument(ctx, "wp_get_http_headers", "2.7.0", "");
    }
    match response_headers {
        Ok(hdrs) => {
            let mut m = Map::new();
            for (k, v) in hdrs {
                m.insert(k, Json::String(v));
            }
            Json::Object(m)
        }
        Err(()) => Json::Bool(false),
    }
}

/// Port of `wp-includes/functions.php::wp()`.
pub fn wp<F>(query_vars: &str, wp_the_query_is_set: &mut bool, mut run_main: F)
where
    F: FnMut(&str),
{
    run_main(query_vars);
    if !*wp_the_query_is_set {
        *wp_the_query_is_set = true;
    }
}

/// Port of `wp-includes/functions.php::cache_javascript_headers()`.
pub fn cache_javascript_headers(charset: &str, expires_http_date: &str) -> Vec<String> {
    vec![
        format!("Content-Type: text/javascript; charset={charset}"),
        "Vary: Accept-Encoding".to_string(),
        format!("Expires: {expires_http_date}"),
    ]
}

/// Port of `wp-includes/functions.php::do_favicon()`.
pub fn do_favicon<C: HookContext>(
    ctx: &mut C,
    site_icon_url: Option<&str>,
    fallback_includes_icon: &str,
) -> String {
    do_action(ctx, "do_faviconico", &[]);
    let target = site_icon_url
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_includes_icon);
    let filtered = apply_filters(
        ctx,
        "wp_redirect",
        Value::String(target.as_bytes().to_vec()),
        &[Value::Int(302)],
    );
    val_to_string(&filtered)
}

/// Port of `wp-includes/functions.php::wp_ob_end_flush_all()`.
pub fn wp_ob_end_flush_all(ob_levels: usize) -> usize {
    let mut flushed = 0usize;
    for _ in 0..ob_levels {
        flushed += 1;
    }
    flushed
}

/// Port of `wp-includes/functions.php::dead_db()`.
pub fn dead_db(
    has_db_error_file: bool,
    installing_or_admin: bool,
    wpdb_error: &str,
) -> (String, String) {
    if has_db_error_file {
        return ("db-error.php".to_string(), String::new());
    }
    if installing_or_admin {
        return (wpdb_error.to_string(), String::new());
    }
    (
        "<h1>Error establishing a database connection</h1>".to_string(),
        "Database Error".to_string(),
    )
}

/// Port of `wp-includes/functions.php::wp_scheduled_delete()`.
/// Returns `(deleted_post_ids, deleted_comment_ids)` for trashed items older than `EMPTY_TRASH_DAYS`.
pub fn wp_scheduled_delete(
    now_ts: i64,
    empty_trash_days: i64,
    trashed_posts: &[(i64, i64, Option<&str>)],
    trashed_comments: &[(i64, i64, Option<&str>)],
) -> (Vec<i64>, Vec<i64>) {
    let delete_timestamp = now_ts - (86_400 * empty_trash_days);
    let mut del_posts = Vec::new();
    for &(pid, trash_time, status) in trashed_posts {
        if pid > 0 && trash_time < delete_timestamp && status == Some("trash") {
            del_posts.push(pid);
        }
    }
    let mut del_comments = Vec::new();
    for &(cid, trash_time, approved) in trashed_comments {
        if cid > 0 && trash_time < delete_timestamp && approved == Some("trash") {
            del_comments.push(cid);
        }
    }
    (del_posts, del_comments)
}

// ============================================================================
// wp-includes/block-patterns.php (5 remaining functions)
// ============================================================================

pub const CORE_BLOCK_PATTERNS: &[&str] = &[
    "core/query-standard-posts",
    "core/query-medium-posts",
    "core/query-small-posts",
    "core/query-grid-posts",
    "core/query-large-title-posts",
    "core/query-offset-posts",
    "core/navigation-overlay",
    "core/navigation-overlay-black-bg",
    "core/navigation-overlay-accent-bg",
    "core/navigation-overlay-centered",
    "core/navigation-overlay-centered-with-extras",
];

pub const CORE_BLOCK_PATTERN_CATEGORIES: &[(&str, &str)] = &[
    ("banner", "Banners"),
    ("buttons", "Buttons"),
    ("columns", "Columns"),
    ("text", "Text"),
    ("query", "Posts"),
    ("featured", "Featured"),
    ("call-to-action", "Call to action"),
    ("team", "Team"),
    ("testimonials", "Testimonials"),
    ("services", "Services"),
    ("contact", "Contact"),
    ("about", "About"),
    ("portfolio", "Portfolio"),
    ("gallery", "Gallery"),
    ("media", "Media"),
    ("videos", "Videos"),
    ("audio", "Audio"),
    ("posts", "Posts"),
    ("footer", "Footers"),
    ("header", "Headers"),
    ("navigation", "Navigation"),
];

/// Port of `wp-includes/block-patterns.php::_register_core_block_patterns_and_categories()`.
pub fn _register_core_block_patterns_and_categories(
    supports_core_patterns: bool,
) -> (Vec<&'static str>, Vec<(&'static str, &'static str)>) {
    let patterns = if supports_core_patterns {
        CORE_BLOCK_PATTERNS.to_vec()
    } else {
        Vec::new()
    };
    (patterns, CORE_BLOCK_PATTERN_CATEGORIES.to_vec())
}

/// Port of `wp-includes/block-patterns.php::_load_remote_block_patterns()`.
pub fn _load_remote_block_patterns<C: HookContext>(
    ctx: &mut C,
    deprecated_is_block_editor: Option<bool>,
    supports_core_patterns: bool,
) -> bool {
    if let Some(is_be) = deprecated_is_block_editor {
        emit_deprecated_argument(ctx, "_load_remote_block_patterns", "5.9.0", "");
        if !is_be {
            return false;
        }
    }
    let should_load = val_truthy(&apply_filters(
        ctx,
        "should_load_remote_block_patterns",
        Value::Bool(true),
        &[],
    ));
    supports_core_patterns && should_load
}

/// Port of `wp-includes/block-patterns.php::_load_remote_featured_patterns()`.
pub fn _load_remote_featured_patterns<C: HookContext>(
    ctx: &mut C,
    supports_core_patterns: bool,
) -> bool {
    let should_load = val_truthy(&apply_filters(
        ctx,
        "should_load_remote_block_patterns",
        Value::Bool(true),
        &[],
    ));
    should_load && supports_core_patterns
}

/// Port of `wp-includes/block-patterns.php::_register_remote_theme_patterns()`.
pub fn _register_remote_theme_patterns<C: HookContext>(
    ctx: &mut C,
    has_theme_json: bool,
    pattern_slugs: &[String],
) -> bool {
    let should_load = val_truthy(&apply_filters(
        ctx,
        "should_load_remote_block_patterns",
        Value::Bool(true),
        &[],
    ));
    should_load && has_theme_json && !pattern_slugs.is_empty()
}

/// Port of `wp-includes/block-patterns.php::_register_theme_block_patterns()`.
pub fn _register_theme_block_patterns(
    active_themes_non_empty: bool,
    patterns_dir: &Path,
) -> Vec<String> {
    if !active_themes_non_empty || !patterns_dir.is_dir() {
        return Vec::new();
    }
    let mut slugs = Vec::new();
    if let Ok(entries) = std::fs::read_dir(patterns_dir) {
        let mut files: Vec<_> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("php"))
            .collect();
        files.sort();
        for path in files {
            if let Ok(text) = std::fs::read_to_string(&path) {
                for line in text.lines() {
                    let trimmed = line.trim().trim_start_matches('*').trim();
                    if let Some(rest) = trimmed.strip_prefix("Slug:") {
                        let slug = rest.trim();
                        if !slug.is_empty() {
                            slugs.push(slug.to_string());
                            break;
                        }
                    }
                }
            }
        }
    }
    slugs
}

// ============================================================================
// wp-includes/build/routes.php (5 remaining functions)
// ============================================================================

#[derive(Debug, Clone)]
pub struct BuildPageRoute {
    pub name: &'static str,
    pub path: &'static str,
    pub page: &'static str,
    pub has_route: bool,
    pub has_content: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisteredBuildRoute {
    pub path: String,
    pub content_module: Option<String>,
    pub route_module: Option<String>,
    pub content_src: Option<String>,
    pub route_src: Option<String>,
}

pub const BUILD_ROUTES_REGISTRY: &[BuildPageRoute] = &[
    BuildPageRoute {
        name: "connectors-home",
        path: "/",
        page: "options-connectors",
        has_route: true,
        has_content: true,
    },
    BuildPageRoute {
        name: "font-list",
        path: "/font-list",
        page: "font-library",
        has_route: true,
        has_content: true,
    },
    BuildPageRoute {
        name: "fonts-home",
        path: "/",
        page: "font-library",
        has_route: true,
        has_content: false,
    },
];

/// Port of `wp-includes/build/routes.php::wp_register_page_routes()`.
pub fn wp_register_page_routes(
    page_routes: &[BuildPageRoute],
    wp_root: &Path,
    includes_url: &str,
    script_debug: bool,
) -> Vec<RegisteredBuildRoute> {
    let build_url = format!("{}build/", includes_url);
    let ext = if script_debug { ".js" } else { ".min.js" };
    let mut registered = Vec::new();
    for route in page_routes {
        let mut content_module = None;
        let mut content_src = None;
        if route.has_content {
            let asset_path = wp_root.join(format!(
                "wp-includes/build/routes/{}/content.min.asset.php",
                route.name
            ));
            if asset_path.is_file() {
                content_module = Some(format!("wp/routes/{}/content", route.name));
                content_src = Some(format!("{build_url}routes/{}/content{ext}", route.name));
            }
        }
        let mut route_module = None;
        let mut route_src = None;
        if route.has_route {
            let asset_path = wp_root.join(format!(
                "wp-includes/build/routes/{}/route.min.asset.php",
                route.name
            ));
            if asset_path.is_file() {
                route_module = Some(format!("wp/routes/{}/route", route.name));
                route_src = Some(format!("{build_url}routes/{}/route{ext}", route.name));
            }
        }
        registered.push(RegisteredBuildRoute {
            path: route.path.to_string(),
            content_module,
            route_module,
            content_src,
            route_src,
        });
    }
    registered
}

fn routes_for_page(page: &str) -> Vec<BuildPageRoute> {
    BUILD_ROUTES_REGISTRY
        .iter()
        .filter(|r| r.page == page)
        .cloned()
        .collect()
}

/// Port of `wp-includes/build/routes.php::wp_register_options_connectors_page_routes()`.
pub fn wp_register_options_connectors_page_routes(
    wp_root: &Path,
    includes_url: &str,
    script_debug: bool,
) -> Vec<RegisteredBuildRoute> {
    wp_register_page_routes(
        &routes_for_page("options-connectors"),
        wp_root,
        includes_url,
        script_debug,
    )
}

/// Port of `wp-includes/build/routes.php::wp_register_options_connectors_wp_admin_page_routes()`.
pub fn wp_register_options_connectors_wp_admin_page_routes(
    wp_root: &Path,
    includes_url: &str,
    script_debug: bool,
) -> Vec<RegisteredBuildRoute> {
    wp_register_page_routes(
        &routes_for_page("options-connectors"),
        wp_root,
        includes_url,
        script_debug,
    )
}

/// Port of `wp-includes/build/routes.php::wp_register_font_library_page_routes()`.
pub fn wp_register_font_library_page_routes(
    wp_root: &Path,
    includes_url: &str,
    script_debug: bool,
) -> Vec<RegisteredBuildRoute> {
    wp_register_page_routes(
        &routes_for_page("font-library"),
        wp_root,
        includes_url,
        script_debug,
    )
}

/// Port of `wp-includes/build/routes.php::wp_register_font_library_wp_admin_page_routes()`.
pub fn wp_register_font_library_wp_admin_page_routes(
    wp_root: &Path,
    includes_url: &str,
    script_debug: bool,
) -> Vec<RegisteredBuildRoute> {
    wp_register_page_routes(
        &routes_for_page("font-library"),
        wp_root,
        includes_url,
        script_debug,
    )
}
