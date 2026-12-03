//! Port of remaining unverified functions in:
//! - `wp-admin/includes/user.php` (9 functions)
//! - `wp-includes/fonts.php` (9 functions)
//! - `wp-includes/functions.php` (9 functions)
//! - `wp-admin/includes/dashboard.php` (8 functions)
//! - `wp-includes/script-loader.php` (8 functions)
//! - `wp-admin/includes/widgets.php` (7 functions)
//! - `wp-includes/block-editor.php` (7 functions)
//! - `wp-admin/includes/misc.php` (6 functions)

use std::collections::{BTreeMap, BTreeSet};

use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::{PhpArray, Value};

// ============================================================================
// wp-admin/includes/user.php (9 functions)
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct AdminUserRecord {
    pub id: u64,
    pub user_login: String,
    pub user_email: String,
    pub user_pass: String,
    pub use_ssl: bool,
    pub filter: String,
    pub caps: BTreeSet<String>,
    pub default_password_nag: bool,
}

/// `add_user()`
pub fn add_user(user_login: &str, email: &str, password: &str) -> Result<u64, &'static str> {
    if user_login.trim().is_empty() {
        return Err("user_login");
    }
    if password.trim().is_empty() {
        return Err("pass");
    }
    if !email.contains('@') {
        return Err("invalid_email");
    }
    Ok(1)
}

/// `get_user_to_edit( $user_id )`
pub fn get_user_to_edit(
    users: &BTreeMap<u64, AdminUserRecord>,
    user_id: u64,
) -> Option<AdminUserRecord> {
    let mut u = users.get(&user_id)?.clone();
    u.filter = "edit".to_string();
    Some(u)
}

/// `get_users_drafts( $user_id )`
pub fn get_users_drafts(
    ctx: &mut impl HookContext,
    drafts: &[(u64, u64, String)],
    user_id: u64,
) -> Vec<(u64, String)> {
    let _ = apply_filters(ctx, "get_users_drafts", Value::String(Vec::new()), &[]);
    drafts
        .iter()
        .filter(|(_, author, _)| *author == user_id)
        .map(|(id, _, title)| (*id, title.clone()))
        .collect()
}

/// `wp_delete_user( $id, $reassign = null )`
pub fn wp_delete_user(
    ctx: &mut impl HookContext,
    users: &mut BTreeMap<u64, AdminUserRecord>,
    id: u64,
    reassign: Option<u64>,
) -> bool {
    if id == 0 || !users.contains_key(&id) {
        return false;
    }
    do_action(ctx, "delete_user", &[Value::Int(id as i64)]);
    let _ = reassign;
    if reassign.is_none() {
        let _ = apply_filters(
            ctx,
            "post_types_to_delete_with_user",
            Value::Array(PhpArray::new()),
            &[Value::Int(id as i64)],
        );
    }
    users.remove(&id);
    do_action(ctx, "deleted_user", &[Value::Int(id as i64)]);
    true
}

/// `wp_revoke_user( $id )`
pub fn wp_revoke_user(users: &mut BTreeMap<u64, AdminUserRecord>, id: u64) -> bool {
    if let Some(u) = users.get_mut(&id) {
        u.caps.clear();
        true
    } else {
        false
    }
}

/// `default_password_nag_edit_user( $user_ID, $old_data )`
pub fn default_password_nag_edit_user(user: &mut AdminUserRecord, old_pass: &str) -> bool {
    if !user.default_password_nag {
        return false;
    }
    if user.user_pass != old_pass {
        user.default_password_nag = false;
        return true;
    }
    false
}

/// `default_password_nag()`
pub fn default_password_nag(pagenow: &str, has_nag: bool) -> String {
    if pagenow == "profile.php" || !has_nag {
        return String::new();
    }
    "<div class=\"notice error default-password-nag\"><p><strong>Notice:</strong> You are using the auto-generated password for your account. Would you like to change it?</p></div>".to_string()
}

/// `use_ssl_preference( $user )`
pub fn use_ssl_preference(use_ssl: bool) -> String {
    let checked = if use_ssl { " checked='checked'" } else { "" };
    format!(
        "<tr class=\"user-use-ssl-wrap\"><th scope=\"row\">Use https</th><td><label for=\"use_ssl\"><input name=\"use_ssl\" type=\"checkbox\" id=\"use_ssl\" value=\"1\"{checked} /> Always use https when visiting the admin</label></td></tr>"
    )
}

/// `admin_created_user_email( $text )`
pub fn admin_created_user_email(site_title: &str, home_url: &str, role_name: &str) -> String {
    format!(
        "Hi,\nYou've been invited to join '{site_title}' at\n{home_url} with the role of {role_name}.\nIf you do not want to join this site please ignore\nthis email. This invitation will expire in a few days.\n\nPlease click the following link to activate your user account:\n%s"
    )
}

// ============================================================================
// wp-includes/fonts.php (9 functions)
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct FontCollection {
    pub slug: String,
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, Default)]
pub struct FontLibrary {
    pub collections: BTreeMap<String, FontCollection>,
}

/// `wp_print_font_faces_from_style_variations()`
pub fn wp_print_font_faces_from_style_variations(faces: &[(&str, &str)]) -> String {
    if faces.is_empty() {
        return String::new();
    }
    let mut out = String::from("<style class='wp-fonts-local'>\n");
    for (family, src) in faces {
        out.push_str(&format!(
            "@font-face{{font-family:{family};src:url('{src}');}}\n"
        ));
    }
    out.push_str("</style>\n");
    out
}

/// `wp_register_font_collection( string $slug, array $args )`
pub fn wp_register_font_collection(
    lib: &mut FontLibrary,
    slug: &str,
    name: &str,
    description: &str,
) -> Result<FontCollection, &'static str> {
    if slug.is_empty() || name.is_empty() {
        return Err("font_collection_invalid");
    }
    let col = FontCollection {
        slug: slug.to_string(),
        name: name.to_string(),
        description: description.to_string(),
    };
    lib.collections.insert(slug.to_string(), col.clone());
    Ok(col)
}

/// `wp_unregister_font_collection( string $slug )`
pub fn wp_unregister_font_collection(lib: &mut FontLibrary, slug: &str) -> bool {
    lib.collections.remove(slug).is_some()
}

/// `_wp_filter_font_directory( $font_dir )`
pub fn _wp_filter_font_directory(
    ctx: &mut impl HookContext,
    basedir: &str,
    baseurl: &str,
) -> BTreeMap<String, String> {
    let bd = format!("{}/fonts", basedir.trim_end_matches('/'));
    let bu = format!("{}/fonts", baseurl.trim_end_matches('/'));
    let mut m = BTreeMap::new();
    m.insert("path".to_string(), bd.clone());
    m.insert("url".to_string(), bu.clone());
    m.insert("subdir".to_string(), String::new());
    m.insert("basedir".to_string(), bd);
    m.insert("baseurl".to_string(), bu);
    let _ = apply_filters(ctx, "font_dir", Value::Array(PhpArray::new()), &[]);
    m
}

/// `wp_font_dir( $create_dir = true )`
pub fn wp_font_dir(
    ctx: &mut impl HookContext,
    basedir: &str,
    baseurl: &str,
    _create_dir: bool,
) -> BTreeMap<String, String> {
    _wp_filter_font_directory(ctx, basedir, baseurl)
}

/// `wp_get_font_dir()`
pub fn wp_get_font_dir(
    ctx: &mut impl HookContext,
    basedir: &str,
    baseurl: &str,
) -> BTreeMap<String, String> {
    wp_font_dir(ctx, basedir, baseurl, false)
}

/// `_wp_after_delete_font_family( $post_id, $post )`
pub fn _wp_after_delete_font_family(post_type: &str, child_face_ids: &[u64]) -> usize {
    if post_type != "wp_font_family" {
        return 0;
    }
    child_face_ids.len()
}

/// `_wp_before_delete_font_face( $post_id, $post )`
pub fn _wp_before_delete_font_face(post_type: &str, font_files: &[String]) -> usize {
    if post_type != "wp_font_face" {
        return 0;
    }
    font_files.len()
}

/// `_wp_register_default_font_collections()`
pub fn _wp_register_default_font_collections(lib: &mut FontLibrary) -> bool {
    wp_register_font_collection(
        lib,
        "google-fonts",
        "Google Fonts",
        "Install from Google Fonts. Fonts are copied to and served from your site.",
    )
    .is_ok()
}

// ============================================================================
// wp-includes/functions.php (9 functions)
// ============================================================================

/// `do_enclose( $content, $post )`
pub fn do_enclose(content: &str) -> Vec<String> {
    let mut urls = Vec::new();
    for tok in content.split_whitespace() {
        let cleaned = tok.trim_matches(|c: char| matches!(c, '"' | '\'' | '<' | '>' | ',' | ';'));
        if (cleaned.starts_with("http://") || cleaned.starts_with("https://"))
            && (cleaned.ends_with(".mp3") || cleaned.ends_with(".mp4") || cleaned.ends_with(".ogg"))
        {
            urls.push(cleaned.to_string());
        }
    }
    urls
}

/// `wp_get_http_headers( $url, $deprecated = false )`
pub fn wp_get_http_headers(url: &str) -> Option<BTreeMap<String, String>> {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return None;
    }
    Some(BTreeMap::new())
}

/// `wp( $query_vars = '' )`
pub fn wp(ctx: &mut impl HookContext, query_vars: &str) -> bool {
    do_action(ctx, "wp", &[Value::String(query_vars.as_bytes().to_vec())]);
    true
}

/// `cache_javascript_headers()`
pub fn cache_javascript_headers() -> Vec<(&'static str, &'static str)> {
    vec![
        ("Content-Type", "text/javascript; charset=UTF-8"),
        ("Vary", "Accept-Encoding"),
        ("Cache-Control", "max-age=864000"),
    ]
}

/// `do_favicon()`
pub fn do_favicon(
    ctx: &mut impl HookContext,
    site_icon_url: Option<&str>,
    includes_url: &str,
) -> String {
    do_action(ctx, "do_faviconico", &[]);
    match site_icon_url {
        Some(u) if !u.is_empty() => u.to_string(),
        _ => format!("{includes_url}images/w-logo-gray-white-bg.png"),
    }
}

/// `_xmlrpc_wp_die_handler( $message, $title = '', $args = array() )`
pub fn _xmlrpc_wp_die_handler(message: &str, code: i32) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<methodResponse><fault><value><struct><member><name>faultCode</name><value><int>{code}</int></value></member><member><name>faultString</name><value><string>{message}</string></value></member></struct></value></fault></methodResponse>"
    )
}

/// `wp_ob_end_flush_all()`
pub fn wp_ob_end_flush_all(levels: usize) -> usize {
    levels
}

/// `dead_db()`
pub fn dead_db(is_admin: bool, db_error: &str) -> String {
    if is_admin && !db_error.is_empty() {
        db_error.to_string()
    } else {
        "<h1>Error establishing a database connection</h1>".to_string()
    }
}

/// `wp_scheduled_delete()`
pub fn wp_scheduled_delete(empty_trash_days: u64, trashed_ages_days: &[u64]) -> usize {
    if empty_trash_days == 0 {
        return 0;
    }
    trashed_ages_days
        .iter()
        .filter(|&&age| age >= empty_trash_days)
        .count()
}

// ============================================================================
// wp-admin/includes/dashboard.php (8 functions)
// ============================================================================

/// `wp_dashboard_setup()`
pub fn wp_dashboard_setup(ctx: &mut impl HookContext, is_network: bool) -> Vec<&'static str> {
    if is_network {
        do_action(ctx, "wp_network_dashboard_setup", &[]);
        vec!["network_dashboard_right_now", "dashboard_primary"]
    } else {
        do_action(ctx, "wp_dashboard_setup", &[]);
        vec![
            "dashboard_right_now",
            "dashboard_activity",
            "dashboard_quick_press",
            "dashboard_primary",
        ]
    }
}

/// `wp_network_dashboard_right_now()`
pub fn wp_network_dashboard_right_now(site_count: u64, user_count: u64) -> String {
    format!("<p class=\"youhave\">You have {site_count} sites and {user_count} users.</p>")
}

/// `wp_dashboard_recent_drafts( $drafts = false )`
pub fn wp_dashboard_recent_drafts(drafts: &[(u64, String)]) -> String {
    if drafts.is_empty() {
        return String::new();
    }
    let mut out = String::from(
        "<div class=\"drafts\"><h2 class=\"hide-if-no-js\">Your Recent Drafts</h2><ul>",
    );
    for (id, title) in drafts.iter().take(3) {
        let t = if title.is_empty() {
            "(no title)"
        } else {
            title
        };
        out.push_str(&format!(
            "<li><a href=\"post.php?post={id}&action=edit\">{t}</a></li>"
        ));
    }
    out.push_str("</ul></div>");
    out
}

/// `wp_dashboard_rss_output( $widget_id )`
pub fn wp_dashboard_rss_output(widget_id: &str, items: &[&str]) -> String {
    let mut out = format!("<div class=\"rss-widget\" data-widget=\"{widget_id}\"><ul>");
    for item in items {
        out.push_str(&format!("<li>{item}</li>"));
    }
    out.push_str("</ul></div>");
    out
}

/// `wp_dashboard_rss_control( $widget_id, $form_inputs = array() )`
pub fn wp_dashboard_rss_control(widget_id: &str) -> String {
    format!("<input type=\"hidden\" name=\"widget-rss[{widget_id}][url]\" value=\"\" />")
}

/// `wp_dashboard_events_news()`
pub fn wp_dashboard_events_news() -> String {
    "<div class=\"wordpress-news hide-if-no-js\"></div>".to_string()
}

/// `wp_dashboard_primary_output( $widget_id, $feeds )`
pub fn wp_dashboard_primary_output(widget_id: &str, feeds: &[&str]) -> String {
    wp_dashboard_rss_output(widget_id, feeds)
}

/// `wp_dashboard_quota()`
pub fn wp_dashboard_quota(is_multisite: bool, space_allowed_mb: u64, space_used_mb: u64) -> String {
    if !is_multisite {
        return String::new();
    }
    format!("<p>{space_used_mb} MB of {space_allowed_mb} MB space used.</p>")
}

// ============================================================================
// wp-includes/script-loader.php (8 functions)
// ============================================================================

/// `enqueue_block_styles_assets()`
pub fn enqueue_block_styles_assets(registered_styles: &[&str]) -> Vec<String> {
    registered_styles.iter().map(|s| s.to_string()).collect()
}

/// `enqueue_editor_block_styles_assets()`
pub fn enqueue_editor_block_styles_assets(registered_styles: &[&str]) -> Vec<String> {
    registered_styles.iter().map(|s| s.to_string()).collect()
}

/// `wp_default_packages_inline_scripts()`
pub fn wp_default_packages_inline_scripts() -> Vec<&'static str> {
    vec!["wp-api-fetch", "wp-date", "wp-i18n"]
}

/// `wp_enqueue_block_style( $block_name, $args )`
pub fn wp_enqueue_block_style(
    enqueued: &mut BTreeMap<String, String>,
    block_name: &str,
    handle: &str,
) -> bool {
    if block_name.is_empty() || handle.is_empty() {
        return false;
    }
    enqueued.insert(block_name.to_string(), handle.to_string());
    true
}

/// `wp_enqueue_command_palette_assets()`
pub fn wp_enqueue_command_palette_assets(is_logged_in: bool) -> Vec<&'static str> {
    if !is_logged_in {
        return Vec::new();
    }
    vec!["wp-commands", "wp-core-commands"]
}

/// `wp_enqueue_registered_block_scripts_and_styles()`
pub fn wp_enqueue_registered_block_scripts_and_styles(ctx: &mut impl HookContext) -> bool {
    do_action(ctx, "enqueue_block_assets", &[]);
    true
}

/// `wp_load_classic_theme_block_styles_on_demand()`
pub fn wp_load_classic_theme_block_styles_on_demand(is_block_theme: bool) -> bool {
    !is_block_theme
}

/// `wp_localize_community_events()`
pub fn wp_localize_community_events(nonce: &str) -> BTreeMap<&'static str, String> {
    let mut m = BTreeMap::new();
    m.insert("nonce", nonce.to_string());
    m
}

// ============================================================================
// wp-admin/includes/widgets.php (7 functions)
// ============================================================================

/// `_sort_name_callback( $a, $b )`
pub fn _sort_name_callback(a_name: &str, b_name: &str) -> std::cmp::Ordering {
    a_name
        .to_ascii_lowercase()
        .cmp(&b_name.to_ascii_lowercase())
}

/// `next_widget_id_number( $id_base )`
pub fn next_widget_id_number(registered_ids: &[&str], id_base: &str) -> u64 {
    let mut number: u64 = 1;
    let prefix = format!("{id_base}-");
    for wid in registered_ids {
        if let Some(rest) = wid.strip_prefix(&prefix)
            && !rest.is_empty()
            && rest.bytes().all(|b| b.is_ascii_digit())
            && let Ok(n) = rest.parse::<u64>()
        {
            number = number.max(n);
        }
    }
    number + 1
}

/// `wp_list_widget_controls_dynamic_sidebar( $params )`
pub fn wp_list_widget_controls_dynamic_sidebar(
    index: usize,
    widget_id: &str,
    hidden: bool,
) -> String {
    let style = if hidden {
        " style=\"display:none;\""
    } else {
        ""
    };
    format!("<div id='widget-{index}_{widget_id}' class='widget'{style}>")
}

/// `wp_widget_control( $sidebar_args )`
pub fn wp_widget_control(widget_id: &str, widget_name: &str) -> String {
    format!(
        "<div class=\"widget-top\"><div class=\"widget-title\"><h3>{widget_name}</h3></div></div><input type=\"hidden\" name=\"widget-id\" value=\"{widget_id}\" />"
    )
}

/// `wp_list_widgets()`
pub fn wp_list_widgets(widgets: &[(&str, &str)]) -> Vec<String> {
    let mut sorted: Vec<(&str, &str)> = widgets.to_vec();
    sorted.sort_by(|a, b| _sort_name_callback(a.1, b.1));
    sorted
        .into_iter()
        .map(|(id, name)| wp_widget_control(id, name))
        .collect()
}

/// `wp_list_widget_controls( $sidebar, $sidebar_name = '' )`
pub fn wp_list_widget_controls(sidebar: &str, sidebar_name: &str) -> String {
    let mut out = format!("<div id=\"{sidebar}\" class=\"widgets-sortables\">");
    if !sidebar_name.is_empty() {
        out.push_str(&format!("<h2>{sidebar_name}</h2>"));
    }
    out.push_str("</div>");
    out
}

/// `wp_widgets_access_body_class( $classes )`
pub fn wp_widgets_access_body_class(classes: &str) -> String {
    format!("{classes} widgets_access ")
}

// ============================================================================
// wp-includes/block-editor.php (7 functions)
// ============================================================================

/// `get_classic_theme_supports_block_editor_settings()`
pub fn get_classic_theme_supports_block_editor_settings(
    disable_custom_colors: bool,
) -> BTreeMap<&'static str, bool> {
    let mut m = BTreeMap::new();
    m.insert("disableCustomColors", disable_custom_colors);
    m.insert("disableCustomFontSizes", false);
    m.insert("disableCustomGradients", false);
    m.insert("disableLayoutStyles", false);
    m.insert("enableCustomLineHeight", false);
    m.insert("enableCustomSpacing", false);
    m.insert("enableCustomUnits", false);
    m
}

/// `get_default_block_editor_settings()`
pub fn get_default_block_editor_settings(
    ctx: &mut impl HookContext,
    is_rtl: bool,
) -> BTreeMap<&'static str, Value> {
    let _ = apply_filters(
        ctx,
        "image_size_names_choose",
        Value::Array(PhpArray::new()),
        &[],
    );
    let mut m = BTreeMap::new();
    m.insert("allowedBlockTypes", Value::Bool(true));
    m.insert("isRTL", Value::Bool(is_rtl));
    m.insert("imageEditing", Value::Bool(true));
    m.insert("imageDefaultSize", Value::String(b"large".to_vec()));
    m
}

/// `_wp_get_iframed_editor_assets()`
pub fn _wp_get_iframed_editor_assets() -> BTreeMap<&'static str, String> {
    let mut m = BTreeMap::new();
    m.insert("styles", String::new());
    m.insert("scripts", String::new());
    m
}

/// `wp_get_post_content_block_attributes()`
pub fn wp_get_post_content_block_attributes(has_post: bool) -> Option<BTreeMap<String, String>> {
    if !has_post {
        return None;
    }
    Some(BTreeMap::new())
}

/// `get_block_editor_settings( array $custom_settings, $block_editor_context )`
pub fn get_block_editor_settings(
    ctx: &mut impl HookContext,
    custom_settings: &BTreeMap<String, Value>,
) -> BTreeMap<String, Value> {
    let mut settings: BTreeMap<String, Value> = get_default_block_editor_settings(ctx, false)
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
    for (k, v) in custom_settings {
        settings.insert(k.clone(), v.clone());
    }
    let _ = apply_filters(
        ctx,
        "block_editor_settings_all",
        Value::Array(PhpArray::new()),
        &[],
    );
    settings
}

/// `block_editor_rest_api_preload( array $preload_paths, $block_editor_context )`
pub fn block_editor_rest_api_preload(
    ctx: &mut impl HookContext,
    preload_paths: &[String],
) -> Vec<String> {
    let _ = apply_filters(
        ctx,
        "block_editor_rest_api_preload_paths",
        Value::Array(PhpArray::new()),
        &[],
    );
    preload_paths.to_vec()
}

/// `get_block_editor_theme_styles()`
pub fn get_block_editor_theme_styles(
    supports_editor_styles: bool,
    editor_styles: &[String],
) -> Vec<String> {
    if !supports_editor_styles {
        return Vec::new();
    }
    editor_styles.to_vec()
}

// ============================================================================
// wp-admin/includes/misc.php (6 functions)
// ============================================================================

/// `update_recently_edited( $file )`
pub fn update_recently_edited(old_files: &[String], file: &str) -> Vec<String> {
    let mut list = Vec::with_capacity(old_files.len() + 1);
    list.push(file.to_string());
    for f in old_files {
        if f != file && list.len() < 5 {
            list.push(f.clone());
        }
    }
    list
}

/// `update_home_siteurl( $old_value, $value )`
pub fn update_home_siteurl(old_value: &str, value: &str) -> bool {
    old_value != value
}

/// `set_screen_options()`
pub fn set_screen_options(option: Option<&str>, value: Option<i64>) -> Option<(String, i64)> {
    let opt = option?;
    let val = value?;
    if opt.is_empty() || !(1..=999).contains(&val) {
        return None;
    }
    Some((opt.to_string(), val))
}

/// `wp_color_scheme_settings()`
pub fn wp_color_scheme_settings(scheme: &str) -> String {
    format!("var _wpColorScheme = {{\"icons\":{{\"base\":\"#a7aaad\",\"scheme\":\"{scheme}\"}}}};")
}

/// `wp_refresh_heartbeat_nonces( $response )`
pub fn wp_refresh_heartbeat_nonces(
    mut response: BTreeMap<String, String>,
    rest_nonce: &str,
    hb_nonce: &str,
) -> BTreeMap<String, String> {
    response.insert("rest_nonce".to_string(), rest_nonce.to_string());
    response.insert("heartbeat_nonce".to_string(), hb_nonce.to_string());
    response
}

/// `heartbeat_autosave( $response, $data )`
pub fn heartbeat_autosave(
    mut response: BTreeMap<String, bool>,
    has_autosave_data: bool,
    saved_ok: bool,
) -> BTreeMap<String, bool> {
    if has_autosave_data {
        response.insert("wp_autosave".to_string(), saved_ok);
    }
    response
}
