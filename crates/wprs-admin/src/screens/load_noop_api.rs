//! Port of remaining `wp-includes/load.php` (43 functions) and
//! `wp-admin/includes/noop.php` (19 functions).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::Value;

// ============================================================================
// wp-includes/load.php (43 functions)
// ============================================================================

#[derive(Debug, Clone, Default)]
pub struct LoadState {
    pub timestart: f64,
    pub timeend: f64,
    pub using_ext_object_cache: bool,
    pub first_cache_init: bool,
    pub installing: Option<bool>,
    pub early_translations_loaded: bool,
}

impl LoadState {
    pub fn new() -> Self {
        Self {
            first_cache_init: true,
            ..Default::default()
        }
    }
}

/// Compare dotted version strings (simplified `version_compare`).
fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let parse = |s: &str| -> Vec<u64> {
        s.split('.')
            .map(|p| {
                p.chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse::<u64>()
                    .unwrap_or(0)
            })
            .collect()
    };
    let va = parse(a);
    let vb = parse(b);
    let n = va.len().max(vb.len());
    for i in 0..n {
        let x = va.get(i).copied().unwrap_or(0);
        let y = vb.get(i).copied().unwrap_or(0);
        match x.cmp(&y) {
            std::cmp::Ordering::Equal => continue,
            ord => return ord,
        }
    }
    std::cmp::Ordering::Equal
}

/// `wp_check_php_mysql_versions()`
pub fn wp_check_php_mysql_versions(
    php_version: &str,
    required_php_version: &str,
    wp_version: &str,
    required_extensions: &[&str],
    loaded_extensions: &BTreeSet<String>,
    has_mysqli: bool,
    has_db_dropin: bool,
) -> Result<(), (u16, String)> {
    if compare_versions(required_php_version, php_version) == std::cmp::Ordering::Greater {
        return Err((
            500,
            format!(
                "Your server is running PHP version {php_version} but WordPress {wp_version} requires at least {required_php_version}."
            ),
        ));
    }

    let mut missing = Vec::new();
    for ext in required_extensions {
        if !loaded_extensions.contains(*ext) {
            missing.push(format!(
                "WordPress {wp_version} requires the <code>{ext}</code> PHP extension."
            ));
        }
    }
    if !missing.is_empty() {
        return Err((500, missing.join("<br>")));
    }

    if !has_mysqli && !has_db_dropin {
        return Err((
            500,
            "Your PHP installation appears to be missing the MySQL extension which is required by WordPress.".to_string(),
        ));
    }

    Ok(())
}

/// `wp_get_development_mode()`
pub fn wp_get_development_mode(configured: &str) -> &'static str {
    match configured {
        "core" => "core",
        "plugin" => "plugin",
        "theme" => "theme",
        "all" => "all",
        _ => "",
    }
}

/// `wp_is_development_mode( $mode )`
pub fn wp_is_development_mode(configured: &str, mode: &str) -> bool {
    let current = wp_get_development_mode(configured);
    if current.is_empty() {
        return false;
    }
    if current == "all" {
        return true;
    }
    mode == current
}

/// `wp_favicon_request()`
pub fn wp_favicon_request(request_uri: &str) -> Option<&'static str> {
    if request_uri == "/favicon.ico" {
        Some("image/vnd.microsoft.icon")
    } else {
        None
    }
}

/// `wp_is_maintenance_mode()`
pub fn wp_is_maintenance_mode(
    ctx: &mut impl HookContext,
    upgrading: Option<i64>,
    now: i64,
    installing: bool,
    scrape_key: Option<&str>,
    scrape_nonce: Option<&str>,
) -> bool {
    let Some(ts) = upgrading else {
        return false;
    };
    if installing {
        return false;
    }
    if now - ts >= 600 {
        return false;
    }
    if let (Some(key), Some(nonce)) = (scrape_key, scrape_nonce) {
        let digest = wprs_php::functions::md5_hex(ts.to_string().as_bytes());
        if digest == key && nonce.parse::<i64>().ok() == Some(ts) {
            return false;
        }
    }
    let filtered = apply_filters(
        ctx,
        "enable_maintenance_mode",
        Value::Bool(true),
        &[Value::Int(ts)],
    );
    filtered.to_bool()
}

/// `wp_maintenance()`
pub fn wp_maintenance(
    ctx: &mut impl HookContext,
    upgrading: Option<i64>,
    now: i64,
    installing: bool,
    has_dropin: bool,
) -> Option<(u16, &'static str)> {
    if !wp_is_maintenance_mode(ctx, upgrading, now, installing, None, None) {
        return None;
    }
    if has_dropin {
        return Some((200, "dropin"));
    }
    Some((
        503,
        "Briefly unavailable for scheduled maintenance. Check back in a minute.",
    ))
}

/// `timer_float()`
pub fn timer_float(request_time_float: f64, now: f64) -> f64 {
    now - request_time_float
}

/// `timer_start()`
pub fn timer_start(state: &mut LoadState, now: f64) -> bool {
    state.timestart = now;
    true
}

/// `timer_stop( $display = 0, $precision = 3 )`
pub fn timer_stop(
    state: &mut LoadState,
    now: f64,
    display: bool,
    precision: usize,
) -> (String, Option<String>) {
    state.timeend = now;
    let total = state.timeend - state.timestart;
    let formatted = format!("{total:.precision$}");
    let echoed = if display {
        Some(formatted.clone())
    } else {
        None
    };
    (formatted, echoed)
}

#[derive(Debug, Clone, Default)]
pub struct DebugConfig {
    pub wp_debug: bool,
    pub wp_debug_display: Option<bool>,
    pub wp_debug_log: Option<String>,
    pub wp_content_dir: String,
    pub suppress_display: bool,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DebugResult {
    pub checked: bool,
    pub display_errors: Option<bool>,
    pub log_path: Option<String>,
}

/// `wp_debug_mode()`
pub fn wp_debug_mode(ctx: &mut impl HookContext, cfg: &DebugConfig) -> DebugResult {
    let enabled = apply_filters(ctx, "enable_wp_debug_mode_checks", Value::Bool(true), &[]);
    if !enabled.to_bool() {
        return DebugResult::default();
    }
    let mut res = DebugResult {
        checked: true,
        display_errors: None,
        log_path: None,
    };
    if cfg.wp_debug {
        if let Some(disp) = cfg.wp_debug_display {
            res.display_errors = Some(disp);
        }
        if let Some(ref log) = cfg.wp_debug_log {
            let lower = log.to_ascii_lowercase();
            if lower == "true" || lower == "1" {
                res.log_path = Some(format!("{}/debug.log", cfg.wp_content_dir));
            } else if !log.is_empty() && lower != "false" && lower != "0" {
                res.log_path = Some(log.clone());
            }
        }
    }
    if cfg.suppress_display {
        res.display_errors = Some(false);
    }
    res
}

/// `wp_set_lang_dir()`
pub fn wp_set_lang_dir(
    existing_lang_dir: Option<&str>,
    wp_content_dir: &str,
    abspath: &str,
    wpinc: &str,
    content_lang_is_dir: bool,
    wpinc_lang_is_dir: bool,
) -> (String, String) {
    if let Some(dir) = existing_lang_dir {
        return (dir.to_string(), "wp-content/languages".to_string());
    }
    if content_lang_is_dir || !wpinc_lang_is_dir {
        (
            format!("{wp_content_dir}/languages"),
            "wp-content/languages".to_string(),
        )
    } else {
        (
            format!("{abspath}{wpinc}/languages"),
            format!("{wpinc}/languages"),
        )
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbInitConfig {
    pub db_user: String,
    pub db_name: String,
    pub db_host: String,
    pub initialized: bool,
}

/// `require_wp_db()`
pub fn require_wp_db(
    db_user: &str,
    db_name: &str,
    db_host: &str,
    already_set: bool,
) -> DbInitConfig {
    DbInitConfig {
        db_user: db_user.to_string(),
        db_name: db_name.to_string(),
        db_host: db_host.to_string(),
        initialized: !already_set,
    }
}

/// `wp_set_wpdb_vars()`
pub fn wp_set_wpdb_vars(
    table_prefix: &str,
    has_db_error: bool,
) -> Result<BTreeMap<String, &'static str>, &'static str> {
    if has_db_error {
        return Err("dead_db");
    }
    if table_prefix.is_empty()
        || !table_prefix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err("invalid_prefix");
    }
    let fields = [
        "post_author",
        "post_parent",
        "menu_order",
        "term_id",
        "term_group",
        "term_taxonomy_id",
        "parent",
        "count",
        "object_id",
        "term_order",
        "ID",
        "comment_ID",
        "comment_post_ID",
        "comment_parent",
        "user_id",
        "link_id",
        "link_owner",
        "link_rating",
        "option_id",
        "blog_id",
        "meta_id",
        "post_id",
        "user_status",
        "umeta_id",
        "comment_karma",
        "comment_count",
        "active",
        "cat_id",
        "deleted",
        "lang_id",
        "mature",
        "public",
        "site_id",
        "spam",
    ];
    let mut map = BTreeMap::new();
    for f in fields {
        map.insert(f.to_string(), "%d");
    }
    Ok(map)
}

/// `wp_using_ext_object_cache( $using = null )`
pub fn wp_using_ext_object_cache(state: &mut LoadState, using: Option<bool>) -> bool {
    let current = state.using_ext_object_cache;
    if let Some(u) = using {
        state.using_ext_object_cache = u;
    }
    current
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct ObjectCacheInitResult {
    pub using_ext: bool,
    pub global_groups: Vec<&'static str>,
    pub non_persistent_groups: Vec<&'static str>,
}

/// `wp_start_object_cache()`
pub fn wp_start_object_cache(
    ctx: &mut impl HookContext,
    state: &mut LoadState,
    has_dropin: bool,
) -> ObjectCacheInitResult {
    if state.first_cache_init {
        let enable = apply_filters(
            ctx,
            "enable_loading_object_cache_dropin",
            Value::Bool(true),
            &[],
        );
        if enable.to_bool() && has_dropin {
            wp_using_ext_object_cache(state, Some(true));
        }
    }
    state.first_cache_init = false;
    ObjectCacheInitResult {
        using_ext: state.using_ext_object_cache,
        global_groups: vec![
            "blog-details",
            "blog-id-cache",
            "blog-lookup",
            "blog_meta",
            "global-posts",
            "image_editor",
            "networks",
            "network-queries",
            "sites",
            "site-details",
            "site-options",
            "site-queries",
            "site-transient",
            "theme_files",
            "translation_files",
            "rss",
            "users",
            "user-queries",
            "user_meta",
            "useremail",
            "userlogins",
            "userslugs",
        ],
        non_persistent_groups: vec!["counts", "plugins", "theme_json"],
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotInstalledAction {
    Continue,
    DieMultisite,
    Redirect(String),
}

/// `wp_not_installed()`
pub fn wp_not_installed(
    is_blog_installed: bool,
    installing: bool,
    multisite: bool,
    guess_url: &str,
) -> NotInstalledAction {
    if is_blog_installed || installing {
        return NotInstalledAction::Continue;
    }
    if multisite {
        return NotInstalledAction::DieMultisite;
    }
    NotInstalledAction::Redirect(format!("{guess_url}/wp-admin/install.php"))
}

/// `wp_get_mu_plugins()`
pub fn wp_get_mu_plugins(mu_plugin_dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(mu_plugin_dir) else {
        return out;
    };
    let dir_str = mu_plugin_dir.to_string_lossy();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".php") {
            out.push(format!("{dir_str}/{name}"));
        }
    }
    out.sort();
    out
}

/// `wp_skip_paused_plugins( array $plugins )`
pub fn wp_skip_paused_plugins(plugins: &[String], paused: &BTreeSet<String>) -> Vec<String> {
    if paused.is_empty() {
        return plugins.to_vec();
    }
    plugins
        .iter()
        .filter(|p| {
            let trimmed = p.trim_start_matches('/');
            let first = trimmed.split('/').next().unwrap_or(trimmed);
            !paused.contains(first)
        })
        .cloned()
        .collect()
}

/// `wp_get_active_and_valid_plugins()`
pub fn wp_get_active_and_valid_plugins(
    active_plugins: &[String],
    plugin_dir: &Path,
    installing: bool,
    recovery_mode: bool,
    paused: &BTreeSet<String>,
) -> Vec<String> {
    if active_plugins.is_empty() || installing {
        return Vec::new();
    }
    let dir_str = plugin_dir.to_string_lossy();
    let mut plugins = Vec::new();
    for plugin in active_plugins {
        if plugin.contains("..") || plugin.contains("./") || !plugin.ends_with(".php") {
            continue;
        }
        let full = plugin_dir.join(plugin);
        if full.exists() {
            plugins.push(format!("{dir_str}/{plugin}"));
        }
    }
    if recovery_mode {
        plugins = wp_skip_paused_plugins(&plugins, paused);
    }
    plugins
}

/// `wp_skip_paused_themes( array $themes )`
pub fn wp_skip_paused_themes(themes: &[String], paused: &BTreeSet<String>) -> Vec<String> {
    if paused.is_empty() {
        return themes.to_vec();
    }
    themes
        .iter()
        .filter(|t| {
            let base = Path::new(t)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("");
            !paused.contains(base)
        })
        .cloned()
        .collect()
}

/// `wp_get_active_and_valid_themes()`
pub fn wp_get_active_and_valid_themes(
    stylesheet_path: &str,
    template_path: &str,
    installing: bool,
    pagenow: &str,
    recovery_mode: bool,
    paused: &BTreeSet<String>,
) -> Vec<String> {
    if installing && pagenow != "wp-activate.php" {
        return Vec::new();
    }
    let mut themes = Vec::new();
    if stylesheet_path != template_path {
        themes.push(stylesheet_path.to_string());
    }
    themes.push(template_path.to_string());
    if recovery_mode {
        themes = wp_skip_paused_themes(&themes, paused);
    }
    themes
}

/// `wp_is_recovery_mode()`
pub fn wp_is_recovery_mode(active: bool) -> bool {
    active
}

/// `is_protected_ajax_action()`
pub fn is_protected_ajax_action(
    ctx: &mut impl HookContext,
    doing_ajax: bool,
    action: Option<&str>,
) -> bool {
    if !doing_ajax {
        return false;
    }
    let Some(act) = action else {
        return false;
    };
    let defaults = [
        "edit-theme-plugin-file",
        "heartbeat",
        "install-plugin",
        "install-theme",
        "search-plugins",
        "search-install-plugins",
        "update-plugin",
        "update-theme",
        "activate-plugin",
    ];
    let mut arr = wprs_php::PhpArray::new();
    for (i, a) in defaults.iter().enumerate() {
        arr.insert(
            wprs_php::Key::Int(i as i64),
            Value::String(a.as_bytes().to_vec()),
        );
    }
    let filtered = apply_filters(ctx, "wp_protected_ajax_actions", Value::Array(arr), &[]);
    if let Value::Array(list) = filtered {
        for (_, v) in list.iter() {
            if let Value::String(b) = v
                && b.as_slice() == act.as_bytes()
            {
                return true;
            }
        }
    }
    false
}

/// `is_protected_endpoint()`
pub fn is_protected_endpoint(
    ctx: &mut impl HookContext,
    pagenow: &str,
    in_admin: bool,
    doing_ajax: bool,
    ajax_action: Option<&str>,
) -> bool {
    if pagenow == "wp-login.php" {
        return true;
    }
    if in_admin && !doing_ajax {
        return true;
    }
    if is_protected_ajax_action(ctx, doing_ajax, ajax_action) {
        return true;
    }
    apply_filters(ctx, "is_protected_endpoint", Value::Bool(false), &[]).to_bool()
}

/// `wp_set_internal_encoding()`
pub fn wp_set_internal_encoding(blog_charset: &str) -> String {
    let trimmed = blog_charset.trim();
    if trimmed.is_empty() {
        "UTF-8".to_string()
    } else {
        trimmed.to_string()
    }
}

/// `shutdown_action_hook()`
pub fn shutdown_action_hook(ctx: &mut impl HookContext) -> bool {
    do_action(ctx, "shutdown", &[]);
    true
}

/// `wp_clone( $input_object )`
pub fn wp_clone<T: Clone>(input_object: &T) -> T {
    input_object.clone()
}

/// `is_login()`
pub fn is_login(login_url: &str, script_name: &str) -> bool {
    login_url
        .to_ascii_lowercase()
        .contains(&script_name.to_ascii_lowercase())
}

/// `is_admin()`
pub fn is_admin(screen_in_admin: Option<&str>, wp_admin_const: Option<bool>) -> bool {
    if let Some(s) = screen_in_admin {
        return !s.is_empty();
    }
    wp_admin_const.unwrap_or(false)
}

/// `is_blog_admin()`
pub fn is_blog_admin(screen_in_admin: Option<&str>, wp_blog_admin_const: Option<bool>) -> bool {
    if let Some(s) = screen_in_admin {
        return s == "site";
    }
    wp_blog_admin_const.unwrap_or(false)
}

/// `is_network_admin()`
pub fn is_network_admin(
    screen_in_admin: Option<&str>,
    wp_network_admin_const: Option<bool>,
) -> bool {
    if let Some(s) = screen_in_admin {
        return s == "network";
    }
    wp_network_admin_const.unwrap_or(false)
}

/// `is_user_admin()`
pub fn is_user_admin(screen_in_admin: Option<&str>, wp_user_admin_const: Option<bool>) -> bool {
    if let Some(s) = screen_in_admin {
        return s == "user";
    }
    wp_user_admin_const.unwrap_or(false)
}

/// `is_multisite()`
pub fn is_multisite(
    multisite_const: Option<bool>,
    subdomain_install: bool,
    vhost: bool,
    sunrise: bool,
) -> bool {
    if let Some(m) = multisite_const {
        return m;
    }
    subdomain_install || vhost || sunrise
}

/// `get_current_blog_id()`
pub fn get_current_blog_id(blog_id: i64) -> u64 {
    blog_id.unsigned_abs()
}

/// `get_current_network_id()`
pub fn get_current_network_id(
    multisite: bool,
    current_network_id: Option<i64>,
    main_network_id: i64,
) -> u64 {
    if !multisite {
        return 1;
    }
    current_network_id.unwrap_or(main_network_id).unsigned_abs()
}

/// `wp_load_translations_early()`
pub fn wp_load_translations_early(
    state: &mut LoadState,
    did_init: bool,
    wplang: Option<&str>,
    local_package: Option<&str>,
    locations: &[&Path],
) -> Option<String> {
    if state.early_translations_loaded {
        return None;
    }
    state.early_translations_loaded = true;
    if did_init {
        return None;
    }
    let mut locales = Vec::new();
    if let Some(l) = wplang {
        if l.is_empty() {
            return None;
        }
        locales.push(l);
    }
    if let Some(lp) = local_package {
        locales.push(lp);
    }
    for locale in locales {
        for loc in locations {
            let mo = loc.join(format!("{locale}.mo"));
            if mo.exists() {
                return Some(mo.to_string_lossy().into_owned());
            }
        }
    }
    None
}

/// `wp_installing( $is_installing = null )`
pub fn wp_installing(state: &mut LoadState, const_val: bool, is_installing: Option<bool>) -> bool {
    let cur = *state.installing.get_or_insert(const_val);
    if let Some(new_val) = is_installing {
        state.installing = Some(new_val);
        return cur;
    }
    cur
}

/// `wp_doing_ajax()`
pub fn wp_doing_ajax(ctx: &mut impl HookContext, doing_ajax_const: bool) -> bool {
    apply_filters(ctx, "wp_doing_ajax", Value::Bool(doing_ajax_const), &[]).to_bool()
}

/// `wp_using_themes()`
pub fn wp_using_themes(ctx: &mut impl HookContext, use_themes_const: bool) -> bool {
    apply_filters(ctx, "wp_using_themes", Value::Bool(use_themes_const), &[]).to_bool()
}

/// `wp_doing_cron()`
pub fn wp_doing_cron(ctx: &mut impl HookContext, doing_cron_const: bool) -> bool {
    apply_filters(ctx, "wp_doing_cron", Value::Bool(doing_cron_const), &[]).to_bool()
}

/// `is_wp_error( $thing )`
pub fn is_wp_error(ctx: &mut impl HookContext, is_err: bool) -> bool {
    if is_err {
        do_action(ctx, "is_wp_error_instance", &[]);
    }
    is_err
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScrapeStartResult {
    Ignored,
    NonceFailure(String),
    Started(String),
}

/// `wp_start_scraping_edited_file_errors()`
pub fn wp_start_scraping_edited_file_errors(
    scrape_key: Option<&str>,
    scrape_nonce: Option<&str>,
    transient: Option<&str>,
) -> ScrapeStartResult {
    let (Some(raw_key), Some(nonce)) = (scrape_key, scrape_nonce) else {
        return ScrapeStartResult::Ignored;
    };
    let key: String = raw_key
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_' || *c == '-')
        .take(32)
        .collect();
    if key.is_empty() || nonce.is_empty() {
        return ScrapeStartResult::Ignored;
    }
    let Some(expected) = transient else {
        return ScrapeStartResult::Ignored;
    };
    if expected != nonce {
        let msg = format!(
            "###### wp_scraping_result_start:{key} ######{{\"code\":\"scrape_nonce_failure\",\"message\":\"Scrape key check failed. Please try again.\"}}###### wp_scraping_result_end:{key} ######"
        );
        return ScrapeStartResult::NonceFailure(msg);
    }
    ScrapeStartResult::Started(key)
}

/// `wp_finalize_scraping_edited_file_errors( $scrape_key )`
pub fn wp_finalize_scraping_edited_file_errors(
    scrape_key: &str,
    last_error_json: Option<&str>,
) -> String {
    let body = last_error_json.unwrap_or("true");
    format!(
        "\n###### wp_scraping_result_start:{scrape_key} ######\n{body}\n###### wp_scraping_result_end:{scrape_key} ######\n"
    )
}

// ============================================================================
// wp-admin/includes/noop.php (19 functions)
// ============================================================================

pub mod noop {
    use std::path::Path;

    /// `__()`
    pub fn __() {}
    /// `_x()`
    pub fn _x() {}
    /// `add_filter()`
    pub fn add_filter() {}
    /// `has_filter()`
    pub fn has_filter() -> bool {
        false
    }
    /// `esc_attr()`
    pub fn esc_attr() {}
    /// `apply_filters()`
    pub fn apply_filters() {}
    /// `get_option()`
    pub fn get_option() {}
    /// `is_lighttpd_before_150()`
    pub fn is_lighttpd_before_150() {}
    /// `add_action()`
    pub fn add_action() {}
    /// `did_action()`
    pub fn did_action() {}
    /// `do_action_ref_array()`
    pub fn do_action_ref_array() {}
    /// `get_bloginfo()`
    pub fn get_bloginfo() {}
    /// `is_admin()`
    pub fn is_admin() -> bool {
        true
    }
    /// `site_url()`
    pub fn site_url() {}
    /// `admin_url()`
    pub fn admin_url() {}
    /// `home_url()`
    pub fn home_url() {}
    /// `includes_url()`
    pub fn includes_url() {}
    /// `wp_guess_url()`
    pub fn wp_guess_url() {}
    /// `get_file( $path )`
    pub fn get_file(path: &Path) -> String {
        let Ok(canon) = std::fs::canonicalize(path) else {
            return String::new();
        };
        if !canon.is_file() {
            return String::new();
        }
        std::fs::read_to_string(canon).unwrap_or_default()
    }
}
