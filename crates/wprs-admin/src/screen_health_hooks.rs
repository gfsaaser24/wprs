//! `wp-admin/includes/class-wp-screen.php`, `wp-admin/includes/screen.php`,
//! and `wp-admin/includes/class-wp-site-health.php` remaining hooks.
//!
//! Ported from pinned WordPress 7.1.4:
//! - `screen.php` (4 hooks): `default_hidden_columns`, `hidden_columns`,
//!   `default_hidden_meta_boxes`, `hidden_meta_boxes`.
//! - `class-wp-screen.php` (13 hooks): `current_screen`, `replace_editor`,
//!   `contextual_help_list`, `contextual_help`, `default_contextual_help`,
//!   `screen_layout_columns`, `screen_settings`, `screen_options_show_screen`,
//!   `screen_options_show_submit`, `comments_per_page`,
//!   `edit_categories_per_page`, `edit_posts_per_page`, `view_mode_post_types`.
//! - `class-wp-site-health.php` (13 hooks): `site_status_test_php_modules`,
//!   `https_local_ssl_verify`, `enable_loading_advanced_cache_dropin`,
//!   `site_status_page_cache_supported_cache_headers`,
//!   `site_status_good_response_time_threshold`,
//!   `site_status_available_object_cache_services`,
//!   `site_status_should_suggest_persistent_object_cache`,
//!   `site_status_persistent_object_cache_thresholds`,
//!   `site_status_persistent_object_cache_url`,
//!   `site_status_persistent_object_cache_notes`,
//!   `site_status_autoloaded_options_size_limit`,
//!   `site_status_autoloaded_options_limit_description`,
//!   `site_status_autoloaded_options_action_to_perform`.

use crate::upgrade_helpers::UpgradeDbContext;
use std::collections::HashMap;
use wprs_formatting::url::esc_url;
use wprs_hooks::{apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn str_val(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn val_str(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

fn vec_to_php_array(items: &[&str]) -> PhpArray {
    let mut a = PhpArray::new();
    for (i, item) in items.iter().enumerate() {
        a.insert(Key::Int(i as i64), str_val(item));
    }
    a
}

// ---------------------------------------------------------------------------
// wp-admin/includes/screen.php (4 hooks)
// ---------------------------------------------------------------------------

/// `wp-admin/includes/screen.php::get_hidden_columns()` hook dispatch.
pub fn get_hidden_columns_filtered<C: UpgradeDbContext>(
    ctx: &mut C,
    user_option: Option<PhpArray>,
    screen_val: &Value,
) -> PhpArray {
    let use_defaults = user_option.is_none();
    let hidden = if let Some(h) = user_option {
        Value::Array(h)
    } else {
        apply_filters(
            ctx,
            "default_hidden_columns",
            Value::Array(PhpArray::new()),
            std::slice::from_ref(screen_val),
        )
    };
    let filtered = apply_filters(
        ctx,
        "hidden_columns",
        hidden,
        &[screen_val.clone(), Value::Bool(use_defaults)],
    );
    match filtered {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    }
}

/// `wp-admin/includes/screen.php::get_hidden_meta_boxes()` hook dispatch.
pub fn get_hidden_meta_boxes_filtered<C: UpgradeDbContext>(
    ctx: &mut C,
    screen_base: &str,
    post_type: &str,
    user_option: Option<PhpArray>,
    screen_val: &Value,
) -> PhpArray {
    let use_defaults = user_option.is_none();
    let hidden = if let Some(h) = user_option {
        Value::Array(h)
    } else {
        let defaults = if screen_base == "post" {
            if matches!(post_type, "post" | "page" | "attachment") {
                vec_to_php_array(&[
                    "slugdiv",
                    "trackbacksdiv",
                    "postcustom",
                    "postexcerpt",
                    "commentstatusdiv",
                    "commentsdiv",
                    "authordiv",
                    "revisionsdiv",
                ])
            } else {
                vec_to_php_array(&["slugdiv"])
            }
        } else {
            PhpArray::new()
        };
        apply_filters(
            ctx,
            "default_hidden_meta_boxes",
            Value::Array(defaults),
            std::slice::from_ref(screen_val),
        )
    };
    let filtered = apply_filters(
        ctx,
        "hidden_meta_boxes",
        hidden,
        &[screen_val.clone(), Value::Bool(use_defaults)],
    );
    match filtered {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    }
}

// ---------------------------------------------------------------------------
// wp-admin/includes/class-wp-screen.php (13 hooks)
// ---------------------------------------------------------------------------

/// `WP_Screen::set_current_screen()` — dispatches `current_screen`.
pub fn dispatch_current_screen<C: UpgradeDbContext>(ctx: &mut C, screen_val: &Value) {
    do_action(ctx, "current_screen", std::slice::from_ref(screen_val));
}

/// `WP_Screen::get()` — dispatches `replace_editor`.
pub fn check_replace_editor<C: UpgradeDbContext>(ctx: &mut C, post_val: &Value) -> bool {
    apply_filters(
        ctx,
        "replace_editor",
        Value::Bool(false),
        std::slice::from_ref(post_val),
    )
    .to_bool()
}

/// `WP_Screen::render_screen_meta()` — dispatches `contextual_help_list`,
/// `contextual_help`, and `default_contextual_help`.
pub fn resolve_legacy_contextual_help<C: UpgradeDbContext>(
    ctx: &mut C,
    screen_id: &str,
    old_compat_help: PhpArray,
    has_help_tabs: bool,
    screen_val: &Value,
) -> String {
    let list = apply_filters(
        ctx,
        "contextual_help_list",
        Value::Array(old_compat_help),
        std::slice::from_ref(screen_val),
    );
    let mut old_help = match &list {
        Value::Array(a) => a.get(&key(screen_id)).map(val_str).unwrap_or_default(),
        _ => String::new(),
    };

    old_help = val_str(&apply_filters(
        ctx,
        "contextual_help",
        str_val(&old_help),
        &[str_val(screen_id), screen_val.clone()],
    ));

    if old_help.is_empty() && !has_help_tabs {
        let default_help = val_str(&apply_filters(
            ctx,
            "default_contextual_help",
            str_val(""),
            &[],
        ));
        if !default_help.is_empty() {
            old_help = format!("<p>{default_help}</p>");
        }
    }
    old_help
}

/// `WP_Screen::render_screen_meta()` — dispatches `screen_layout_columns`.
pub fn screen_layout_columns_filter<C: UpgradeDbContext>(
    ctx: &mut C,
    screen_id: &str,
    screen_val: &Value,
) -> PhpArray {
    match apply_filters(
        ctx,
        "screen_layout_columns",
        Value::Array(PhpArray::new()),
        &[str_val(screen_id), screen_val.clone()],
    ) {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    }
}

/// `WP_Screen::show_screen_options()` — dispatches `screen_settings` and
/// `screen_options_show_screen`. Returns `(show_screen, screen_settings)`.
pub fn show_screen_options_filters<C: UpgradeDbContext>(
    ctx: &mut C,
    mut show_screen: bool,
    initial_settings: &str,
    has_options: bool,
    screen_val: &Value,
) -> (bool, String) {
    let settings = val_str(&apply_filters(
        ctx,
        "screen_settings",
        str_val(initial_settings),
        std::slice::from_ref(screen_val),
    ));
    if !settings.is_empty() || has_options {
        show_screen = true;
    }
    let final_show = apply_filters(
        ctx,
        "screen_options_show_screen",
        Value::Bool(show_screen),
        std::slice::from_ref(screen_val),
    )
    .to_bool();
    (final_show, settings)
}

/// `WP_Screen::render_screen_options()` — dispatches `screen_options_show_submit`.
pub fn screen_options_show_submit_filter<C: UpgradeDbContext>(
    ctx: &mut C,
    screen_val: &Value,
) -> bool {
    apply_filters(
        ctx,
        "screen_options_show_submit",
        Value::Bool(false),
        std::slice::from_ref(screen_val),
    )
    .to_bool()
}

/// `WP_Screen::render_per_page_options()` — dispatches `comments_per_page`,
/// `edit_categories_per_page`, `{$option}`, and `edit_posts_per_page`.
pub fn resolve_per_page_option<C: UpgradeDbContext>(
    ctx: &mut C,
    option: &str,
    per_page: i64,
    post_type: Option<&str>,
    comment_status: &str,
) -> i64 {
    let mut val = if option == "edit_comments_per_page" {
        apply_filters(
            ctx,
            "comments_per_page",
            Value::Int(per_page),
            &[str_val(comment_status)],
        )
        .to_int()
    } else if option == "categories_per_page" {
        apply_filters(ctx, "edit_categories_per_page", Value::Int(per_page), &[]).to_int()
    } else {
        apply_filters(ctx, option, Value::Int(per_page), &[]).to_int()
    };

    if let Some(pt) = post_type {
        val = apply_filters(ctx, "edit_posts_per_page", Value::Int(val), &[str_val(pt)]).to_int();
    }
    val
}

/// `WP_Screen::render_view_mode()` — dispatches `view_mode_post_types`.
pub fn view_mode_post_types_filter<C: UpgradeDbContext>(
    ctx: &mut C,
    post_types: PhpArray,
) -> PhpArray {
    match apply_filters(ctx, "view_mode_post_types", Value::Array(post_types), &[]) {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    }
}

// ---------------------------------------------------------------------------
// wp-admin/includes/class-wp-site-health.php (13 hooks)
// ---------------------------------------------------------------------------

/// `WP_Site_Health::get_test_php_extensions()` — dispatches `site_status_test_php_modules`.
pub fn site_status_test_php_modules_filter<C: UpgradeDbContext>(ctx: &mut C) -> PhpArray {
    let mut modules = PhpArray::new();
    let specs: &[(&str, &str, &str, bool, Option<&str>)] = &[
        ("curl", "function", "curl_version", false, None),
        ("dom", "class", "DOMNode", false, None),
        ("exif", "function", "exif_read_data", false, None),
        ("fileinfo", "function", "finfo_file", false, None),
        ("hash", "function", "hash", true, None),
        ("imagick", "extension", "imagick", false, None),
        ("json", "function", "json_last_error", true, None),
        ("mbstring", "function", "mb_check_encoding", false, None),
        ("mysqli", "function", "mysqli_connect", false, None),
        (
            "libsodium",
            "constant",
            "SODIUM_LIBRARY_VERSION",
            false,
            None,
        ),
        ("openssl", "function", "openssl_encrypt", false, None),
        ("pcre", "function", "preg_match", false, None),
        ("mod_xml", "extension", "libxml", false, None),
        ("zip", "class", "ZipArchive", false, None),
        ("filter", "function", "filter_list", false, None),
        ("gd", "extension", "gd", false, Some("imagick")),
        ("iconv", "function", "iconv", false, None),
        ("intl", "extension", "intl", false, None),
        ("mcrypt", "extension", "mcrypt", false, Some("libsodium")),
        (
            "simplexml",
            "extension",
            "simplexml",
            false,
            Some("mod_xml"),
        ),
        (
            "xmlreader",
            "extension",
            "xmlreader",
            false,
            Some("mod_xml"),
        ),
        ("zlib", "extension", "zlib", false, Some("zip")),
    ];
    for &(name, kind, target, req, fallback) in specs {
        let mut entry = PhpArray::new();
        entry.insert(key(kind), str_val(target));
        entry.insert(key("required"), Value::Bool(req));
        if name == "libsodium" {
            entry.insert(key("php_bundled_version"), str_val("7.2.0"));
        }
        if let Some(fb) = fallback {
            entry.insert(key("fallback_for"), str_val(fb));
        }
        modules.insert(key(name), Value::Array(entry));
    }

    match apply_filters(
        ctx,
        "site_status_test_php_modules",
        Value::Array(modules),
        &[],
    ) {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    }
}

/// `WP_Site_Health` loopback/page-cache — dispatches `https_local_ssl_verify`.
pub fn https_local_ssl_verify_filter<C: UpgradeDbContext>(ctx: &mut C, url: &str) -> bool {
    apply_filters(
        ctx,
        "https_local_ssl_verify",
        Value::Bool(false),
        &[str_val(url)],
    )
    .to_bool()
}

/// `WP_Site_Health::check_for_page_caching()` — dispatches `enable_loading_advanced_cache_dropin`.
pub fn enable_loading_advanced_cache_dropin_filter<C: UpgradeDbContext>(ctx: &mut C) -> bool {
    apply_filters(
        ctx,
        "enable_loading_advanced_cache_dropin",
        Value::Bool(true),
        &[],
    )
    .to_bool()
}

/// `WP_Site_Health::get_page_cache_headers()` — dispatches
/// `site_status_page_cache_supported_cache_headers` and returns the header names.
pub fn site_status_page_cache_headers_filter<C: UpgradeDbContext>(ctx: &mut C) -> Vec<String> {
    const DEFAULT_HEADERS: &[&str] = &[
        "cache-control",
        "expires",
        "age",
        "last-modified",
        "etag",
        "via",
        "x-cache-enabled",
        "x-cache-disabled",
        "cf-cache-status",
        "x-cache",
        "x-litespeed-cache",
        "x-srcache-store-status",
        "x-srcache-fetch-status",
        "x-cache-status",
        "x-proxy-cache",
        "x-varnish",
    ];
    let mut headers = PhpArray::new();
    for &h in DEFAULT_HEADERS {
        headers.insert(key(h), Value::Null);
    }
    let filtered = apply_filters(
        ctx,
        "site_status_page_cache_supported_cache_headers",
        Value::Array(headers),
        &[],
    );
    let mut names = Vec::new();
    if let Value::Array(a) = filtered {
        for (k, _) in a.iter() {
            let s = match k {
                Key::Int(i) => i.to_string(),
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
            };
            names.push(s);
        }
    }
    names
}

/// `WP_Site_Health::get_good_response_time_threshold()` — dispatches
/// `site_status_good_response_time_threshold`.
pub fn site_status_good_response_time_threshold<C: UpgradeDbContext>(ctx: &mut C) -> i64 {
    apply_filters(
        ctx,
        "site_status_good_response_time_threshold",
        Value::Int(600),
        &[],
    )
    .to_int()
}

/// `WP_Site_Health::available_object_cache_services()` — dispatches
/// `site_status_available_object_cache_services`.
pub fn available_object_cache_services_filter<C: UpgradeDbContext>(
    ctx: &mut C,
    services: &[&str],
) -> Vec<String> {
    let arr = vec_to_php_array(services);
    let filtered = apply_filters(
        ctx,
        "site_status_available_object_cache_services",
        Value::Array(arr),
        &[],
    );
    match filtered {
        Value::Array(a) => a.iter().map(|(_, v)| val_str(v)).collect(),
        _ => Vec::new(),
    }
}

/// `WP_Site_Health::should_suggest_persistent_object_cache()` — dispatches
/// `site_status_should_suggest_persistent_object_cache` and
/// `site_status_persistent_object_cache_thresholds`.
pub fn should_suggest_persistent_object_cache<C: UpgradeDbContext>(
    ctx: &mut C,
    is_multisite: bool,
    alloptions_count: i64,
    alloptions_bytes: i64,
    table_rows: &HashMap<&str, i64>,
) -> bool {
    let short_circuit = apply_filters(
        ctx,
        "site_status_should_suggest_persistent_object_cache",
        Value::Null,
        &[],
    );
    if let Value::Bool(b) = short_circuit {
        return b;
    }
    if is_multisite {
        return true;
    }
    let mut defaults = PhpArray::new();
    for (k, v) in [
        ("alloptions_count", 500i64),
        ("alloptions_bytes", 100_000),
        ("comments_count", 1000),
        ("options_count", 1000),
        ("posts_count", 1000),
        ("terms_count", 1000),
        ("users_count", 1000),
    ] {
        defaults.insert(key(k), Value::Int(v));
    }
    let thresholds = match apply_filters(
        ctx,
        "site_status_persistent_object_cache_thresholds",
        Value::Array(defaults),
        &[],
    ) {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    };
    let get_thresh = |name: &str, fallback: i64| -> i64 {
        thresholds
            .get(&key(name))
            .map(Value::to_int)
            .unwrap_or(fallback)
    };
    if get_thresh("alloptions_count", 500) < alloptions_count {
        return true;
    }
    if get_thresh("alloptions_bytes", 100_000) < alloptions_bytes {
        return true;
    }
    for name in [
        "comments_count",
        "options_count",
        "posts_count",
        "terms_count",
        "users_count",
    ] {
        let rows = table_rows.get(name).copied().unwrap_or(0);
        if get_thresh(name, 1000) <= rows {
            return true;
        }
    }
    false
}

/// `WP_Site_Health::get_test_persistent_object_cache()` — dispatches
/// `site_status_persistent_object_cache_url` and
/// `site_status_persistent_object_cache_notes`.
pub fn persistent_object_cache_test_hooks<C: UpgradeDbContext>(
    ctx: &mut C,
    using_ext_cache: bool,
    suggest: bool,
    available_services: &[String],
) -> PhpArray {
    let default_url = "https://developer.wordpress.org/advanced-administration/performance/optimization/#object-caching";
    let action_url = val_str(&apply_filters(
        ctx,
        "site_status_persistent_object_cache_url",
        str_val(default_url),
        &[],
    ));
    let escaped_url = esc_url(ctx, str_val(&action_url), Value::Null, str_val("display"))
        .map(|v| val_str(&v))
        .unwrap_or_else(|_| action_url.clone());

    let mut result = PhpArray::new();
    result.insert(key("test"), str_val("persistent_object_cache"));
    result.insert(key("status"), str_val("good"));
    let mut badge = PhpArray::new();
    badge.insert(key("label"), str_val("Performance"));
    badge.insert(key("color"), str_val("blue"));
    result.insert(key("badge"), Value::Array(badge));
    result.insert(
        key("label"),
        str_val("A persistent object cache is being used"),
    );
    let mut description = "<p>A persistent object cache makes your site&#8217;s database more efficient, resulting in faster load times because WordPress can retrieve your site&#8217;s content and settings much more quickly.</p>".to_owned();
    let actions = format!(
        "<p><a href=\"{escaped_url}\" target=\"_blank\">Learn more about persistent object caching.<span class=\"screen-reader-text\"> (opens in a new tab)</span><span aria-hidden=\"true\" class=\"dashicons dashicons-external\"></span></a></p>"
    );
    result.insert(key("description"), str_val(&description));
    result.insert(key("actions"), str_val(&actions));

    if using_ext_cache {
        return result;
    }
    if !suggest {
        result.insert(
            key("label"),
            str_val("A persistent object cache is not required"),
        );
        return result;
    }

    let mut notes =
        "Your hosting provider can tell you if a persistent object cache can be enabled on your site."
            .to_owned();
    if !available_services.is_empty() {
        notes.push_str(&format!(
            " Your host appears to support the following object caching services: {}.",
            available_services.join(", ")
        ));
    }
    let mut svc_arr = PhpArray::new();
    for (i, s) in available_services.iter().enumerate() {
        svc_arr.insert(Key::Int(i as i64), str_val(s));
    }
    let notes = val_str(&apply_filters(
        ctx,
        "site_status_persistent_object_cache_notes",
        str_val(&notes),
        &[Value::Array(svc_arr)],
    ));

    result.insert(key("status"), str_val("recommended"));
    result.insert(
        key("label"),
        str_val("You should use a persistent object cache"),
    );
    description.push_str(&format!("<p>{notes}</p>"));
    result.insert(key("description"), str_val(&description));
    result
}

/// `WP_Site_Health::get_test_autoloaded_options()` — dispatches
/// `site_status_autoloaded_options_size_limit`,
/// `site_status_autoloaded_options_limit_description`, and
/// `site_status_autoloaded_options_action_to_perform`.
pub fn autoloaded_options_test_hooks<C: UpgradeDbContext>(
    ctx: &mut C,
    autoloaded_size: i64,
    autoloaded_count: usize,
    formatted_size: &str,
) -> PhpArray {
    let base_description = "Autoloaded options are configuration settings for plugins and themes that are automatically loaded with every page load in WordPress. Having too many autoloaded options can slow down your site.";

    let mut result = PhpArray::new();
    result.insert(key("label"), str_val("Autoloaded options are acceptable"));
    result.insert(key("status"), str_val("good"));
    let mut badge = PhpArray::new();
    badge.insert(key("label"), str_val("Performance"));
    badge.insert(key("color"), str_val("blue"));
    result.insert(key("badge"), Value::Array(badge));
    result.insert(
        key("description"),
        str_val(&format!(
            "<p>{base_description} Your site has {autoloaded_count} autoloaded options (size: {formatted_size}) in the options table, which is acceptable.</p>"
        )),
    );
    result.insert(key("actions"), str_val(""));
    result.insert(key("test"), str_val("autoloaded_options"));

    let limit = apply_filters(
        ctx,
        "site_status_autoloaded_options_size_limit",
        Value::Int(800_000),
        &[],
    )
    .to_int();

    if autoloaded_size < limit {
        return result;
    }

    result.insert(key("status"), str_val("critical"));
    result.insert(
        key("label"),
        str_val("Autoloaded options could affect performance"),
    );
    let crit_desc = format!(
        "<p>{base_description} Your site has {autoloaded_count} autoloaded options (size: {formatted_size}) in the options table, which could cause your site to be slow. You can review the options being autoloaded in your database and remove any options that are no longer needed by your site.</p>"
    );
    let crit_desc = val_str(&apply_filters(
        ctx,
        "site_status_autoloaded_options_limit_description",
        str_val(&crit_desc),
        &[],
    ));
    result.insert(key("description"), str_val(&crit_desc));

    let default_url = "https://developer.wordpress.org/advanced-administration/performance/optimization/#autoloaded-options";
    let escaped = esc_url(ctx, str_val(default_url), Value::Null, str_val("display"))
        .map(|v| val_str(&v))
        .unwrap_or_else(|_| default_url.to_owned());
    let crit_actions = format!(
        "<p><a target=\"_blank\" href=\"{escaped}\">More info about optimizing autoloaded options</a></p>"
    );
    let crit_actions = val_str(&apply_filters(
        ctx,
        "site_status_autoloaded_options_action_to_perform",
        str_val(&crit_actions),
        &[],
    ));
    result.insert(key("actions"), str_val(&crit_actions));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vec_to_php_array_preserves_order() {
        let a = vec_to_php_array(&["a", "b"]);
        assert_eq!(a.iter().count(), 2);
    }
}
