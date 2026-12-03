//! Port of the 22 remaining functions and 2 hooks (`enable_maintenance_mode`,
//! `enable_loading_object_cache_dropin`) in `wp-includes/load.php`.

use crate::{HookContext, apply_filters};
use std::path::Path;
use wprs_php::Value;

/// `load.php::wp_check_php_mysql_versions()`
pub fn wp_check_php_mysql_versions(
    php_version: &str,
    required_php_version: &str,
    required_extensions: &[&str],
    loaded_extensions: &[&str],
    has_mysqli: bool,
    has_db_dropin: bool,
    wp_version: &str,
) -> Result<(), String> {
    if version_lt(php_version, required_php_version) {
        return Err(format!(
            "Your server is running PHP version {php_version} but WordPress {wp_version} requires at least {required_php_version}."
        ));
    }
    let mut missing = Vec::new();
    for ext in required_extensions {
        if !loaded_extensions
            .iter()
            .any(|e| e.eq_ignore_ascii_case(ext))
        {
            missing.push(format!(
                "WordPress {wp_version} requires the <code>{ext}</code> PHP extension."
            ));
        }
    }
    if !missing.is_empty() {
        return Err(missing.join("<br>"));
    }
    if !has_mysqli && !has_db_dropin {
        return Err("mysql_not_found".to_string());
    }
    Ok(())
}

fn parse_ver_parts(v: &str) -> Vec<u64> {
    v.split(['.', '-', '+'])
        .map(|p| p.parse::<u64>().unwrap_or(0))
        .collect()
}

fn version_lt(a: &str, b: &str) -> bool {
    let pa = parse_ver_parts(a);
    let pb = parse_ver_parts(b);
    let n = pa.len().max(pb.len());
    for i in 0..n {
        let xa = pa.get(i).copied().unwrap_or(0);
        let xb = pb.get(i).copied().unwrap_or(0);
        if xa != xb {
            return xa < xb;
        }
    }
    false
}

/// `load.php::wp_favicon_request()`
pub fn wp_favicon_request(request_uri: &str) -> Option<&'static str> {
    if request_uri == "/favicon.ico" {
        Some("image/vnd.microsoft.icon")
    } else {
        None
    }
}

/// `load.php::wp_is_maintenance_mode()` with `enable_maintenance_mode` filter hook.
pub fn wp_is_maintenance_mode_filtered<C: HookContext>(
    ctx: &mut C,
    maintenance_file_exists: bool,
    installing: bool,
    upgrading: i64,
    now: i64,
    scrape_key: Option<&str>,
    scrape_nonce: Option<&str>,
) -> bool {
    if !maintenance_file_exists || installing {
        return false;
    }
    if (now - upgrading) >= 600 {
        return false;
    }
    if let (Some(k), Some(n)) = (scrape_key, scrape_nonce) {
        let expected_key = md5_hex(upgrading.to_string().as_bytes());
        if expected_key == k && n.parse::<i64>().ok() == Some(upgrading) {
            return false;
        }
    }
    apply_filters(
        ctx,
        "enable_maintenance_mode",
        Value::Bool(true),
        &[Value::Int(upgrading)],
    )
    .to_bool()
}

/// `load.php::wp_maintenance()`
pub fn wp_maintenance(
    in_maintenance: bool,
    has_maintenance_dropin: bool,
) -> Option<(u16, &'static str, &'static str)> {
    if !in_maintenance {
        return None;
    }
    if has_maintenance_dropin {
        return Some((503, "", "dropin"));
    }
    Some((
        503,
        "Retry-After: 600",
        "Briefly unavailable for scheduled maintenance. Check back in a minute.",
    ))
}

/// `load.php::timer_float()`
pub fn timer_float(now_secs: f64, request_time_float: f64) -> f64 {
    now_secs - request_time_float
}

/// `load.php::timer_start()`
pub fn timer_start(timestart: &mut f64, now_secs: f64) -> bool {
    *timestart = now_secs;
    true
}

/// `load.php::timer_stop( $display = 0, $precision = 3 )`
pub fn timer_stop(timestart: f64, now_secs: f64, precision: usize) -> String {
    let diff = now_secs - timestart;
    format!("{diff:.precision$}")
}

/// `load.php::wp_set_lang_dir()`
pub fn wp_set_lang_dir(
    wp_content_dir: &str,
    abspath_wpinc: &str,
    content_lang_is_dir: bool,
    inc_lang_is_dir: bool,
) -> (String, String) {
    let content = wp_content_dir.trim_end_matches('/');
    let inc = abspath_wpinc.trim_end_matches('/');
    if content_lang_is_dir || !inc_lang_is_dir {
        (
            format!("{content}/languages"),
            "wp-content/languages".to_string(),
        )
    } else {
        (
            format!("{inc}/languages"),
            "wp-includes/languages".to_string(),
        )
    }
}

/// `load.php::require_wp_db()`
pub fn require_wp_db(wpdb_exists: bool, has_db_dropin: bool, db_name: &str) -> (bool, String) {
    if wpdb_exists {
        return (false, db_name.to_string());
    }
    let source = if has_db_dropin { "db.php" } else { "wpdb" };
    (true, format!("{source}:{db_name}"))
}

/// Exact `$wpdb->field_types` map from `wp-includes/load.php::wp_set_wpdb_vars()`.
pub const WPDB_INT_FIELD_TYPES: &[&str] = &[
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

/// `load.php::wp_set_wpdb_vars()`
pub fn wp_set_wpdb_vars(table_prefix: &str) -> Result<usize, String> {
    if table_prefix.is_empty()
        || !table_prefix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err("invalid_table_prefix".to_string());
    }
    Ok(WPDB_INT_FIELD_TYPES.len())
}

/// Global cache groups registered by `wp_start_object_cache()`.
pub const OBJECT_CACHE_GLOBAL_GROUPS: &[&str] = &[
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
];

/// Non-persistent cache groups registered by `wp_start_object_cache()`.
pub const OBJECT_CACHE_NON_PERSISTENT_GROUPS: &[&str] = &["counts", "plugins", "theme_json"];

/// `load.php::wp_start_object_cache()` (dispatches `enable_loading_object_cache_dropin`).
pub fn wp_start_object_cache<C: HookContext>(
    ctx: &mut C,
    first_init: &mut bool,
    has_object_cache_dropin: bool,
) -> (bool, usize, usize) {
    let mut using_ext = false;
    if *first_init
        && apply_filters(
            ctx,
            "enable_loading_object_cache_dropin",
            Value::Bool(true),
            &[],
        )
        .to_bool()
        && has_object_cache_dropin
    {
        using_ext = true;
    }
    *first_init = false;
    (
        using_ext,
        OBJECT_CACHE_GLOBAL_GROUPS.len(),
        OBJECT_CACHE_NON_PERSISTENT_GROUPS.len(),
    )
}

/// `load.php::wp_not_installed()`
pub fn wp_not_installed(
    is_installed: bool,
    installing: bool,
    is_multisite: bool,
    guess_url: &str,
) -> Option<Result<String, String>> {
    if is_installed || installing {
        return None;
    }
    if is_multisite {
        return Some(Err(
            "The site you have requested is not installed properly. Please contact the system administrator."
                .to_string(),
        ));
    }
    Some(Ok(format!(
        "{}/wp-admin/install.php",
        guess_url.trim_end_matches('/')
    )))
}

/// `load.php::wp_get_mu_plugins()`
pub fn wp_get_mu_plugins(mu_plugin_dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(mu_plugin_dir) else {
        return Vec::new();
    };
    let base = mu_plugin_dir.to_string_lossy();
    let base_trimmed = base.trim_end_matches('/');
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".php") {
            out.push(format!("{base_trimmed}/{name}"));
        }
    }
    out.sort();
    out
}

/// `load.php::wp_get_active_and_valid_plugins()`
pub fn wp_get_active_and_valid_plugins(
    active_plugins: &[&str],
    plugin_dir: &Path,
    installing: bool,
) -> Vec<String> {
    if active_plugins.is_empty() || installing {
        return Vec::new();
    }
    let base = plugin_dir.to_string_lossy();
    let base_trimmed = base.trim_end_matches('/');
    let mut out = Vec::new();
    for plugin in active_plugins {
        if !plugin.contains("..")
            && !plugin.starts_with('/')
            && !plugin.contains(":\\")
            && plugin.ends_with(".php")
            && plugin_dir.join(plugin).exists()
        {
            out.push(format!("{base_trimmed}/{plugin}"));
        }
    }
    out
}

/// `load.php::wp_skip_paused_plugins( array $plugins )`
pub fn wp_skip_paused_plugins(
    plugins: &[&str],
    plugin_dir: &str,
    paused_slugs: &[&str],
) -> Vec<String> {
    if paused_slugs.is_empty() {
        return plugins.iter().map(|s| (*s).to_string()).collect();
    }
    let dir_prefix = format!("{}/", plugin_dir.trim_end_matches('/'));
    plugins
        .iter()
        .filter(|p| {
            let rel = p.strip_prefix(&dir_prefix).unwrap_or(p);
            let slug = rel.split('/').next().unwrap_or(rel);
            !paused_slugs.contains(&slug)
        })
        .map(|s| (*s).to_string())
        .collect()
}

/// `load.php::wp_get_active_and_valid_themes()`
pub fn wp_get_active_and_valid_themes(
    installing: bool,
    pagenow: &str,
    is_child_theme: bool,
    stylesheet_path: &str,
    template_path: &str,
) -> Vec<String> {
    if installing && pagenow != "wp-activate.php" {
        return Vec::new();
    }
    let mut themes = Vec::new();
    if is_child_theme {
        themes.push(stylesheet_path.to_string());
    }
    themes.push(template_path.to_string());
    themes
}

/// `load.php::wp_skip_paused_themes( array $themes )`
pub fn wp_skip_paused_themes(themes: &[&str], paused_slugs: &[&str]) -> Vec<String> {
    if paused_slugs.is_empty() {
        return themes.iter().map(|s| (*s).to_string()).collect();
    }
    themes
        .iter()
        .filter(|t| {
            let base = t.trim_end_matches('/').rsplit('/').next().unwrap_or(t);
            !paused_slugs.contains(&base)
        })
        .map(|s| (*s).to_string())
        .collect()
}

/// `load.php::wp_set_internal_encoding()`
pub fn wp_set_internal_encoding(blog_charset: &str) -> String {
    let trimmed = blog_charset.trim();
    if trimmed.is_empty() {
        return "UTF-8".to_string();
    }
    match trimmed.to_ascii_uppercase().as_str() {
        "UTF-8" | "UTF8" | "ISO-8859-1" | "ASCII" | "WINDOWS-1252" => trimmed.to_string(),
        _ => "UTF-8".to_string(),
    }
}

/// `load.php::wp_clone( $input_object )`
pub fn wp_clone<T: Clone>(input: &T) -> T {
    input.clone()
}

/// `load.php::is_login()`
pub fn is_login(login_url: &str, script_name: &str) -> bool {
    if script_name.is_empty() {
        return true;
    }
    login_url
        .to_ascii_lowercase()
        .contains(&script_name.to_ascii_lowercase())
}

/// `load.php::wp_load_translations_early()`
pub fn wp_load_translations_early(loaded: &mut bool, did_init: bool) -> bool {
    if *loaded {
        return false;
    }
    *loaded = true;
    !did_init
}

/// `load.php::wp_start_scraping_edited_file_errors()`
pub fn wp_start_scraping_edited_file_errors(
    scrape_key: Option<&str>,
    scrape_nonce: Option<&str>,
    stored_transient: Option<&str>,
) -> (&'static str, Option<String>) {
    let (Some(raw_key), Some(nonce)) = (scrape_key, scrape_nonce) else {
        return ("noop", None);
    };
    let key: String = raw_key
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(32)
        .collect();
    if key.is_empty() || nonce.is_empty() {
        return ("noop", None);
    }
    let Some(transient) = stored_transient else {
        return ("noop", None);
    };
    if transient != nonce {
        let payload = format!(
            "###### wp_scraping_result_start:{key} ######{{\"code\":\"scrape_nonce_failure\",\"message\":\"Scrape key check failed. Please try again.\"}}###### wp_scraping_result_end:{key} ######"
        );
        return ("mismatch", Some(payload));
    }
    ("started", Some(key))
}

/// `load.php::wp_finalize_scraping_edited_file_errors( $scrape_key )`
pub fn wp_finalize_scraping_edited_file_errors(
    scrape_key: &str,
    fatal_error_json: Option<&str>,
    abspath: &str,
) -> String {
    let body = match fatal_error_json {
        Some(err) => err.replace(abspath, ""),
        None => "true".to_string(),
    };
    format!(
        "\n###### wp_scraping_result_start:{scrape_key} ######\n{body}\n###### wp_scraping_result_end:{scrape_key} ######\n"
    )
}

/// Minimal RFC 1321 MD5 hex digest for `wp-includes/load.php` & `default-constants.php`.
pub(crate) fn md5_hex_for_compat(data: &[u8]) -> String {
    md5_hex(data)
}

fn md5_hex(data: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let (mut a0, mut b0, mut c0, mut d0): (u32, u32, u32, u32) =
        (0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476);
    for chunk in msg.as_chunks::<64>().0 {
        let mut m = [0u32; 16];
        for (i, w) in m.iter_mut().enumerate() {
            *w = u32::from_le_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | (!b & d), i),
                16..=31 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let temp = d;
            d = c;
            c = b;
            b = b.wrapping_add(
                a.wrapping_add(f)
                    .wrapping_add(K[i])
                    .wrapping_add(m[g])
                    .rotate_left(S[i]),
            );
            a = temp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut digest = [0u8; 16];
    digest[0..4].copy_from_slice(&a0.to_le_bytes());
    digest[4..8].copy_from_slice(&b0.to_le_bytes());
    digest[8..12].copy_from_slice(&c0.to_le_bytes());
    digest[12..16].copy_from_slice(&d0.to_le_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}
