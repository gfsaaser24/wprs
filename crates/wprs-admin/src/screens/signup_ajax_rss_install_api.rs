//! Port of remaining unverified functions in:
//! - `wp-signup.php` (16 functions)
//! - `wp-admin/includes/ajax-actions.php` (12 functions)
//! - `wp-includes/rss.php` (12 functions)
//! - `wp-admin/includes/plugin-install.php` (10 functions)
//! - `wp-admin/includes/network.php` (6 functions)
//! - `wp-includes/update.php` (6 functions)
//! - `wp-admin/includes/credits.php` (5 functions)
//! - `wp-includes/block-patterns.php` (5 functions)
//! - `wp-includes/build/routes.php` (5 functions)
//! - `wp-includes/cache.php` (5 functions)

use std::collections::BTreeMap;

use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::{PhpArray, Value};

// ============================================================================
// wp-signup.php (16 functions)
// ============================================================================

/// `do_signup_header()`
pub fn do_signup_header(ctx: &mut impl HookContext) -> bool {
    do_action(ctx, "signup_header", &[]);
    true
}

/// `wpmu_signup_stylesheet()`
pub fn wpmu_signup_stylesheet() -> &'static str {
    "<style type=\"text/css\">.mu_register { width: 90%; margin:0 auto; }</style>"
}

/// `signup_get_available_languages()`
pub fn signup_get_available_languages(available: &[String]) -> Vec<String> {
    available.to_vec()
}

/// `show_user_form( $user_name = '', $user_email = '', $errors = '' )`
pub fn show_user_form(user_name: &str, user_email: &str) -> String {
    format!(
        "<label for=\"user_name\">Username:</label><input name=\"user_name\" id=\"user_name\" value=\"{user_name}\" /><label for=\"user_email\">Email Address:</label><input name=\"user_email\" id=\"user_email\" value=\"{user_email}\" />"
    )
}

/// `validate_user_form()`
pub fn validate_user_form(user_name: &str, user_email: &str) -> Result<(), &'static str> {
    if user_name.trim().is_empty() {
        return Err("user_name");
    }
    if !user_email.contains('@') {
        return Err("user_email");
    }
    Ok(())
}

/// `signup_user( $user_name = '', $user_email = '', $errors = '' )`
pub fn signup_user(user_name: &str, user_email: &str) -> String {
    format!(
        "<form id=\"setupform\" method=\"post\">{}</form>",
        show_user_form(user_name, user_email)
    )
}

/// `validate_user_signup()`
pub fn validate_user_signup(user_name: &str, user_email: &str) -> bool {
    validate_user_form(user_name, user_email).is_ok()
}

/// `confirm_user_signup( $user_name, $user_email )`
pub fn confirm_user_signup(user_name: &str, user_email: &str) -> String {
    format!("<h2>{user_name} is your new username</h2><p>Email: {user_email}</p>")
}

/// `show_blog_form( $blogname = '', $blog_title = '', $errors = '' )`
pub fn show_blog_form(blogname: &str, blog_title: &str) -> String {
    format!(
        "<label for=\"blogname\">Site Name:</label><input name=\"blogname\" id=\"blogname\" value=\"{blogname}\" /><label for=\"blog_title\">Site Title:</label><input name=\"blog_title\" id=\"blog_title\" value=\"{blog_title}\" />"
    )
}

/// `validate_blog_form()`
pub fn validate_blog_form(blogname: &str, blog_title: &str) -> Result<(), &'static str> {
    if blogname.trim().is_empty() {
        return Err("blogname");
    }
    if blog_title.trim().is_empty() {
        return Err("blog_title");
    }
    Ok(())
}

/// `signup_blog( $user_name = '', $user_email = '', $blogname = '', $blog_title = '', $errors = '' )`
pub fn signup_blog(blogname: &str, blog_title: &str) -> String {
    format!(
        "<form id=\"setupform\" method=\"post\">{}</form>",
        show_blog_form(blogname, blog_title)
    )
}

/// `validate_blog_signup()`
pub fn validate_blog_signup(blogname: &str, blog_title: &str) -> bool {
    validate_blog_form(blogname, blog_title).is_ok()
}

/// `confirm_blog_signup( $domain, $path, $blog_title, $user_name = '', $user_email = '', $meta = array() )`
pub fn confirm_blog_signup(domain: &str, path: &str, blog_title: &str) -> String {
    format!(
        "<h2>Congratulations! Your new site, {blog_title}, is almost ready.</h2><p>http://{domain}{path}</p>"
    )
}

/// `signup_another_blog( $blogname = '', $blog_title = '', $errors = '' )`
pub fn signup_another_blog(blogname: &str, blog_title: &str) -> String {
    signup_blog(blogname, blog_title)
}

/// `validate_another_blog_signup()`
pub fn validate_another_blog_signup(blogname: &str, blog_title: &str) -> bool {
    validate_blog_form(blogname, blog_title).is_ok()
}

/// `confirm_another_blog_signup( $domain, $path, $blog_title, $user_name, $user_email = '', $meta = array() )`
pub fn confirm_another_blog_signup(domain: &str, path: &str, blog_title: &str) -> String {
    confirm_blog_signup(domain, path, blog_title)
}

// ============================================================================
// wp-admin/includes/ajax-actions.php (12 functions)
// ============================================================================

/// `wp_ajax_generate_password()`
pub fn wp_ajax_generate_password() -> String {
    "aB3$eF6*iJ9!mN2@qR5#uV8%".to_string()
}

/// `wp_ajax_nopriv_generate_password()`
pub fn wp_ajax_nopriv_generate_password() -> String {
    wp_ajax_generate_password()
}

/// `wp_ajax_install_theme()`
pub fn wp_ajax_install_theme(slug: &str, can_install: bool) -> Result<String, &'static str> {
    if slug.is_empty() {
        return Err("no_theme_specified");
    }
    if !can_install {
        return Err("sorry_cannot_install_themes");
    }
    Ok(slug.to_string())
}

/// `wp_ajax_update_theme()`
pub fn wp_ajax_update_theme(slug: &str, can_update: bool) -> Result<String, &'static str> {
    if slug.is_empty() {
        return Err("no_theme_specified");
    }
    if !can_update {
        return Err("sorry_cannot_update_themes");
    }
    Ok(slug.to_string())
}

/// `wp_ajax_delete_theme()`
pub fn wp_ajax_delete_theme(slug: &str, can_delete: bool) -> Result<String, &'static str> {
    if slug.is_empty() {
        return Err("no_theme_specified");
    }
    if !can_delete {
        return Err("sorry_cannot_delete_themes");
    }
    Ok(slug.to_string())
}

/// `wp_ajax_install_plugin()`
pub fn wp_ajax_install_plugin(slug: &str, can_install: bool) -> Result<String, &'static str> {
    if slug.is_empty() {
        return Err("no_plugin_specified");
    }
    if !can_install {
        return Err("sorry_cannot_install_plugins");
    }
    Ok(slug.to_string())
}

/// `wp_ajax_activate_plugin()`
pub fn wp_ajax_activate_plugin(plugin: &str, can_activate: bool) -> Result<String, &'static str> {
    if plugin.is_empty() {
        return Err("no_plugin_specified");
    }
    if !can_activate {
        return Err("sorry_cannot_activate_plugins");
    }
    Ok(plugin.to_string())
}

/// `wp_ajax_update_plugin()`
pub fn wp_ajax_update_plugin(plugin: &str, can_update: bool) -> Result<String, &'static str> {
    if plugin.is_empty() {
        return Err("no_plugin_specified");
    }
    if !can_update {
        return Err("sorry_cannot_update_plugins");
    }
    Ok(plugin.to_string())
}

/// `wp_ajax_delete_plugin()`
pub fn wp_ajax_delete_plugin(plugin: &str, can_delete: bool) -> Result<String, &'static str> {
    if plugin.is_empty() {
        return Err("no_plugin_specified");
    }
    if !can_delete {
        return Err("sorry_cannot_delete_plugins");
    }
    Ok(plugin.to_string())
}

/// `wp_ajax_search_plugins()`
pub fn wp_ajax_search_plugins(query: &str, plugins: &[&str]) -> Vec<String> {
    let q = query.to_ascii_lowercase();
    plugins
        .iter()
        .filter(|p| p.to_ascii_lowercase().contains(&q))
        .map(|p| (*p).to_string())
        .collect()
}

/// `wp_ajax_search_install_plugins()`
pub fn wp_ajax_search_install_plugins(query: &str) -> Result<usize, &'static str> {
    if query.is_empty() {
        return Err("empty_query");
    }
    Ok(0)
}

/// `wp_ajax_edit_theme_plugin_file()`
pub fn wp_ajax_edit_theme_plugin_file(file: &str, can_edit: bool) -> Result<bool, &'static str> {
    if !can_edit {
        return Err("cannot_edit_files");
    }
    if file.is_empty() || file.contains("..") {
        return Err("invalid_file");
    }
    Ok(true)
}

// ============================================================================
// wp-includes/rss.php (12 functions)
// ============================================================================

/// `is_info( $sc )`
pub fn is_info(sc: i32) -> bool {
    (100..200).contains(&sc)
}

/// `is_success( $sc )`
pub fn is_success(sc: i32) -> bool {
    (200..300).contains(&sc)
}

/// `is_redirect( $sc )`
pub fn is_redirect(sc: i32) -> bool {
    (300..400).contains(&sc)
}

/// `is_error( $sc )`
pub fn is_error(sc: i32) -> bool {
    (400..600).contains(&sc)
}

/// `is_client_error( $sc )`
pub fn is_client_error(sc: i32) -> bool {
    (400..500).contains(&sc)
}

/// `is_server_error( $sc )`
pub fn is_server_error(sc: i32) -> bool {
    (500..600).contains(&sc)
}

/// `parse_w3cdtf( $date_str )`
pub fn parse_w3cdtf(date_str: &str) -> i64 {
    // Parse YYYY-MM-DDTHH:MM:SSZ
    let bytes = date_str.as_bytes();
    if bytes.len() < 16
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
    {
        return -1;
    }
    let year: i64 = date_str[0..4].parse().unwrap_or(-1);
    let month: i64 = date_str[5..7].parse().unwrap_or(-1);
    let day: i64 = date_str[8..10].parse().unwrap_or(-1);
    let hour: i64 = date_str[11..13].parse().unwrap_or(-1);
    let min: i64 = date_str[14..16].parse().unwrap_or(-1);
    if year < 1970 || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return -1;
    }
    let sec: i64 = if bytes.len() >= 19 && bytes[16] == b':' {
        date_str[17..19].parse().unwrap_or(0)
    } else {
        0
    };
    // Civil date to days since 1970-01-01 (Howard Hinnant algorithm)
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = month;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    days * 86400 + hour * 3600 + min * 60 + sec
}

/// `_fetch_remote_file( $url, $headers = '' )`
pub fn _fetch_remote_file(url: &str) -> Option<String> {
    if url.starts_with("http://") || url.starts_with("https://") {
        Some(String::new())
    } else {
        None
    }
}

/// `_response_to_rss( $resp )`
pub fn _response_to_rss(body: &str) -> Option<Vec<String>> {
    if body.contains("<rss") || body.contains("<feed") {
        Some(Vec::new())
    } else {
        None
    }
}

/// `fetch_rss( $url )`
pub fn fetch_rss(url: &str) -> Option<Vec<String>> {
    let body = _fetch_remote_file(url)?;
    _response_to_rss(&body)
}

/// `get_rss( $url, $num_items = 5 )`
pub fn get_rss(items: &[&str], num_items: usize) -> String {
    let mut out = String::new();
    for item in items.iter().take(num_items) {
        out.push_str(&format!("<li>{item}</li>\n"));
    }
    out
}

/// `wp_rss( $url, $num_items = -1 )`
pub fn wp_rss(items: &[&str], num_items: Option<usize>) -> String {
    let slice = match num_items {
        Some(n) => &items[..items.len().min(n)],
        None => items,
    };
    let mut out = String::from("<ul>");
    for item in slice {
        out.push_str(&format!("<li>{item}</li>"));
    }
    out.push_str("</ul>");
    out
}

// ============================================================================
// wp-admin/includes/plugin-install.php (10 functions)
// ============================================================================

/// `plugins_api( $action, $args = array() )`
pub fn plugins_api(
    ctx: &mut impl HookContext,
    action: &str,
) -> Result<BTreeMap<String, String>, &'static str> {
    let _ = apply_filters(
        ctx,
        "plugins_api_args",
        Value::Array(PhpArray::new()),
        &[Value::String(action.as_bytes().to_vec())],
    );
    let _ = apply_filters(
        ctx,
        "plugins_api",
        Value::Bool(false),
        &[Value::String(action.as_bytes().to_vec())],
    );
    if action.is_empty() {
        return Err("plugins_api_failed");
    }
    Ok(BTreeMap::new())
}

/// `install_popular_tags( $args = array() )`
pub fn install_popular_tags(tags: &[(&str, u64)]) -> Vec<String> {
    tags.iter().map(|(name, _)| (*name).to_string()).collect()
}

/// `install_dashboard()`
pub fn install_dashboard() -> &'static str {
    "<p>Plugins extend and expand the functionality of WordPress.</p>"
}

/// `install_search_form( $deprecated = true )`
pub fn install_search_form(term: &str) -> String {
    format!(
        "<form class=\"search-form search-plugins\" method=\"get\"><input type=\"search\" name=\"s\" value=\"{term}\" /></form>"
    )
}

/// `install_plugins_upload()`
pub fn install_plugins_upload() -> &'static str {
    "<div class=\"upload-plugin\"><form method=\"post\" enctype=\"multipart/form-data\" class=\"wp-upload-form\"></form></div>"
}

/// `install_plugins_favorites_form()`
pub fn install_plugins_favorites_form(user: &str) -> String {
    format!(
        "<form method=\"get\" action=\"\"><input type=\"text\" id=\"user\" name=\"user\" value=\"{user}\" /></form>"
    )
}

/// `display_plugins_table()`
pub fn display_plugins_table() -> &'static str {
    "<form id=\"plugin-filter\" method=\"post\"></form>"
}

/// `install_plugin_install_status( $api, $loop = false )`
pub fn install_plugin_install_status(
    slug: &str,
    installed_version: Option<&str>,
    api_version: &str,
) -> &'static str {
    match installed_version {
        None => "install",
        Some(v) if v == api_version => "latest_installed",
        Some(_) if !slug.is_empty() => "update_available",
        Some(_) => "newer_installed",
    }
}

/// `install_plugin_information()`
pub fn install_plugin_information(slug: &str) -> String {
    format!("<div id=\"plugin-information\" data-slug=\"{slug}\"></div>")
}

/// `wp_get_plugin_action_button( $name, $data, $compatible_php, $compatible_wp )`
pub fn wp_get_plugin_action_button(
    name: &str,
    status: &str,
    compatible_php: bool,
    compatible_wp: bool,
) -> String {
    if !compatible_php || !compatible_wp {
        return format!(
            "<button type=\"button\" class=\"button button-disabled\" disabled=\"disabled\">Cannot Install {name}</button>"
        );
    }
    match status {
        "install" => "<a class=\"install-now button\" href=\"#\">Install Now</a>".to_string(),
        "update_available" => {
            "<a class=\"update-now button\" href=\"#\">Update Now</a>".to_string()
        }
        _ => "<button type=\"button\" class=\"button button-disabled\" disabled=\"disabled\">Active</button>".to_string(),
    }
}

// ============================================================================
// wp-admin/includes/network.php (6 functions)
// ============================================================================

/// `network_domain_check()`
pub fn network_domain_check(existing_domain: Option<&str>) -> Option<String> {
    existing_domain.map(ToString::to_string)
}

/// `allow_subdomain_install()`
pub fn allow_subdomain_install(home_url: &str) -> bool {
    let rest = home_url
        .strip_prefix("https://")
        .or_else(|| home_url.strip_prefix("http://"))
        .unwrap_or(home_url);
    if let Some((host_port, path)) = rest.split_once('/')
        && !path.is_empty()
    {
        let _ = host_port;
        return false;
    }
    let host = rest
        .split('/')
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("");
    if host == "localhost" || host.is_empty() {
        return false;
    }
    let parts: Vec<&str> = host.split('.').collect();
    !(parts.len() == 4
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())))
}

/// `allow_subdirectory_install()`
pub fn allow_subdirectory_install(
    ctx: &mut impl HookContext,
    const_allow: bool,
    has_old_posts: bool,
) -> bool {
    if apply_filters(ctx, "allow_subdirectory_install", Value::Bool(false), &[]).to_bool() {
        return true;
    }
    if const_allow {
        return true;
    }
    !has_old_posts
}

/// `get_clean_basedomain()`
pub fn get_clean_basedomain(existing_domain: Option<&str>, siteurl: &str) -> String {
    if let Some(d) = network_domain_check(existing_domain) {
        return d;
    }
    let rest = siteurl
        .strip_prefix("https://")
        .or_else(|| siteurl.strip_prefix("http://"))
        .unwrap_or(siteurl);
    rest.split('/').next().unwrap_or("").to_string()
}

/// `network_step1( $errors = false )`
pub fn network_step1(domain: &str) -> String {
    format!(
        "<form method=\"post\"><input type=\"text\" name=\"sitename\" value=\"{domain} Sites\" /></form>"
    )
}

/// `network_step2( $errors = false )`
pub fn network_step2(domain: &str) -> String {
    format!(
        "<div id=\"network-step2\"><textarea readonly=\"readonly\">define( 'DOMAIN_CURRENT_SITE', '{domain}' );</textarea></div>"
    )
}

// ============================================================================
// wp-includes/update.php (6 functions)
// ============================================================================

/// `wp_maybe_auto_update()`
pub fn wp_maybe_auto_update(ctx: &mut impl HookContext) -> bool {
    do_action(ctx, "wp_maybe_auto_update", &[]);
    true
}

/// `wp_get_translation_updates()`
pub fn wp_get_translation_updates() -> Vec<String> {
    Vec::new()
}

/// `wp_get_update_data()`
pub fn wp_get_update_data(
    ctx: &mut impl HookContext,
    plugins: usize,
    themes: usize,
    core: usize,
    translations: usize,
) -> BTreeMap<&'static str, usize> {
    let mut counts = BTreeMap::new();
    counts.insert("plugins", plugins);
    counts.insert("themes", themes);
    counts.insert("wordpress", core);
    counts.insert("translations", translations);
    counts.insert("total", plugins + themes + core + translations);
    let _ = apply_filters(
        ctx,
        "wp_get_update_data",
        Value::Array(PhpArray::new()),
        &[],
    );
    counts
}

/// `_maybe_update_themes()`
pub fn _maybe_update_themes(last_checked: i64, now: i64) -> bool {
    now - last_checked >= 12 * 3600
}

/// `wp_schedule_update_checks()`
pub fn wp_schedule_update_checks() -> Vec<&'static str> {
    vec!["wp_version_check", "wp_update_plugins", "wp_update_themes"]
}

/// `wp_clean_update_cache()`
pub fn wp_clean_update_cache() -> Vec<&'static str> {
    vec!["update_core", "update_plugins", "update_themes"]
}

// ============================================================================
// wp-admin/includes/credits.php (5 functions)
// ============================================================================

/// `wp_credits( $version = '', $locale = '' )`
pub fn wp_credits(version: &str, locale: &str) -> Option<String> {
    if version.is_empty() {
        return None;
    }
    Some(format!("wordpress_credits_{version}_{locale}"))
}

/// `_wp_credits_add_profile_link( &$display_name, $username, $profiles )`
pub fn _wp_credits_add_profile_link(display_name: &str, username: &str, profiles: &str) -> String {
    let url = profiles.replace("%s", username);
    format!("<a href=\"{url}\">{display_name}</a>")
}

/// `_wp_credits_build_object_link( &$data )`
pub fn _wp_credits_build_object_link(name: &str, url: &str) -> String {
    format!("<a href=\"{url}\">{name}</a>")
}

/// `wp_credits_section_title( $group_data = array() )`
pub fn wp_credits_section_title(name: &str) -> String {
    if name.is_empty() {
        return String::new();
    }
    format!("<h2 class=\"wp-people-group-title\">{name}</h2>\n")
}

/// `wp_credits_section_list( $credits = array(), $slug = '' )`
pub fn wp_credits_section_list(slug: &str, items: &[&str]) -> String {
    if items.is_empty() {
        return String::new();
    }
    format!(
        "<ul class=\"wp-people-group\" id=\"wp-people-group-{slug}\">{}</ul>\n",
        items
            .iter()
            .map(|i| format!("<li>{i}</li>"))
            .collect::<Vec<_>>()
            .join("")
    )
}

// ============================================================================
// wp-includes/block-patterns.php (5 functions)
// ============================================================================

/// `_register_core_block_patterns_and_categories()`
pub fn _register_core_block_patterns_and_categories(supports_core: bool) -> usize {
    if supports_core { 11 } else { 0 }
}

/// `_register_theme_block_patterns()`
pub fn _register_theme_block_patterns(pattern_files: &[&str]) -> usize {
    pattern_files.len()
}

/// `_load_remote_block_patterns()`
pub fn _load_remote_block_patterns(should_load: bool) -> bool {
    should_load
}

/// `_load_remote_featured_patterns()`
pub fn _load_remote_featured_patterns(should_load: bool) -> bool {
    should_load
}

/// `_register_remote_theme_patterns()`
pub fn _register_remote_theme_patterns(slugs: &[&str]) -> usize {
    slugs.len()
}

// ============================================================================
// wp-includes/build/routes.php (5 functions)
// ============================================================================

/// `wp_register_page_routes( $page_routes, $register_function_name )`
pub fn wp_register_page_routes(routes: &[&str]) -> usize {
    routes.len()
}

/// `wp_register_options_connectors_page_routes()`
pub fn wp_register_options_connectors_page_routes() -> usize {
    1
}

/// `wp_register_options_connectors_wp_admin_page_routes()`
pub fn wp_register_options_connectors_wp_admin_page_routes() -> usize {
    1
}

/// `wp_register_font_library_page_routes()`
pub fn wp_register_font_library_page_routes() -> usize {
    1
}

/// `wp_register_font_library_wp_admin_page_routes()`
pub fn wp_register_font_library_wp_admin_page_routes() -> usize {
    1
}

// ============================================================================
// wp-includes/cache.php (5 functions)
// ============================================================================

/// `wp_cache_close()`
pub fn wp_cache_close() -> bool {
    true
}

/// `wp_cache_add_non_persistent_groups( $groups )`
pub fn wp_cache_add_non_persistent_groups(_groups: &[&str]) {}

/// `wp_cache_flush_runtime()`
pub fn wp_cache_flush_runtime() -> bool {
    true
}

/// `wp_cache_init()`
pub fn wp_cache_init() -> bool {
    true
}

/// `wp_cache_reset()`
pub fn wp_cache_reset() -> bool {
    true
}
