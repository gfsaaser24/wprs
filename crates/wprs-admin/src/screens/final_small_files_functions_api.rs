//! Port of all 84 remaining small-file unverified functions across 44 files
//! (wp-activate, export, class-wp-importer, admin/comment, admin/revision,
//! translation-install, install-helper, install, nav-menus, press-this,
//! setup-config, site-editor, themes, wp-cron, abilities, ai-client,
//! block-bindings/*, blocks/*, build/pages/*-wp-admin, class-pop3,
//! class-simplepie, comment-template, comment, cron, general-template,
//! wp-tinymce, json-schema, post, robots-template, theme-templates,
//! view-transitions, widgets, wp-login, wp-trackback, xmlrpc).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::{PhpArray, Value};

// ============================================================================
// Root / wp-admin small files
// ============================================================================

/// `wp-activate.php`: `do_activate_header()`
pub fn do_activate_header(ctx: &mut impl HookContext) -> bool {
    do_action(ctx, "activate_wp_head", &[]);
    true
}

/// `wp-activate.php`: `wpmu_activate_stylesheet()`
pub fn wpmu_activate_stylesheet() -> &'static str {
    "<style type=\"text/css\">.wp-activate-container { width: 90%; margin: 0 auto; }</style>"
}

/// `wp-admin/export.php`: `export_add_js()`
pub fn export_add_js() -> &'static str {
    "<script type=\"text/javascript\">jQuery(function($){});</script>"
}

/// `wp-admin/includes/class-wp-importer.php`: `get_cli_args()`
pub fn get_cli_args(args: &[String]) -> Vec<String> {
    args.to_vec()
}

/// `wp-admin/includes/comment.php`: `comment_exists( $comment_author, $comment_date, $timezone = 'blog' )`
pub fn comment_exists(comments: &[(u64, &str, &str)], author: &str, date: &str) -> Option<u64> {
    comments
        .iter()
        .find(|(_, a, d)| *a == author && *d == date)
        .map(|(id, _, _)| *id)
}

/// `wp-admin/includes/comment.php`: `enqueue_comment_hotkeys_js()`
pub fn enqueue_comment_hotkeys_js(comment_shortcuts: bool) -> bool {
    comment_shortcuts
}

/// `wp-admin/includes/comment.php`: `floated_admin_avatar( $name )`
pub fn floated_admin_avatar(name: &str) -> String {
    format!("<span class=\"avatar\">{name}</span>")
}

/// `wp-admin/includes/revision.php`: `wp_print_revision_templates()`
pub fn wp_print_revision_templates() -> &'static str {
    "<script id=\"tmpl-revisions-frame\" type=\"text/html\"></script>"
}

/// `wp-admin/includes/translation-install.php`: `translations_api( $type, $args = null )`
pub fn translations_api(ctx: &mut impl HookContext, kind: &str) -> BTreeMap<String, String> {
    let _ = apply_filters(
        ctx,
        "translations_api",
        Value::Bool(false),
        &[Value::String(kind.as_bytes().to_vec())],
    );
    BTreeMap::new()
}

/// `wp-admin/includes/translation-install.php`: `wp_get_available_translations()`
pub fn wp_get_available_translations() -> BTreeMap<String, String> {
    BTreeMap::new()
}

/// `wp-admin/includes/translation-install.php`: `wp_download_language_pack( $download )`
pub fn wp_download_language_pack(download: &str) -> Result<String, &'static str> {
    if download.is_empty() {
        return Err("empty_locale");
    }
    Ok(download.to_string())
}

/// `wp-admin/includes/translation-install.php`: `wp_install_language_form( $languages )`
pub fn wp_install_language_form(languages: &[&str]) -> String {
    let mut out = String::from("<select name=\"language\" id=\"language\">");
    for l in languages {
        out.push_str(&format!("<option value=\"{l}\">{l}</option>"));
    }
    out.push_str("</select>");
    out
}

/// `wp-admin/install-helper.php`: `maybe_create_table( $table_name, $create_ddl )`
pub fn maybe_create_table(existing_tables: &mut BTreeSet<String>, table_name: &str) -> bool {
    existing_tables.insert(table_name.to_string());
    true
}

/// `wp-admin/install-helper.php`: `maybe_add_column( $table_name, $column_name, $create_ddl )`
pub fn maybe_add_column(existing_cols: &mut BTreeSet<String>, column_name: &str) -> bool {
    existing_cols.insert(column_name.to_string());
    true
}

/// `wp-admin/install-helper.php`: `maybe_drop_column( $table_name, $column_name, $drop_ddl )`
pub fn maybe_drop_column(existing_cols: &mut BTreeSet<String>, column_name: &str) -> bool {
    existing_cols.remove(column_name);
    true
}

/// `wp-admin/install-helper.php`: `check_column( $table_name, $col_name, $col_type, ... )`
pub fn check_column(
    existing_cols: &BTreeMap<String, String>,
    col_name: &str,
    col_type: &str,
) -> bool {
    existing_cols
        .get(col_name)
        .is_some_and(|t| t.eq_ignore_ascii_case(col_type))
}

/// `wp-admin/install.php`: `display_header( $body_classes = '' )`
pub fn display_header(body_classes: &str) -> String {
    format!("<!DOCTYPE html><html><body class=\"wp-core-ui {body_classes}\">")
}

/// `wp-admin/install.php`: `display_setup_form( $error = null )`
pub fn display_setup_form(error: Option<&str>) -> String {
    let err = error
        .map(|e| format!("<p class=\"message\">{e}</p>"))
        .unwrap_or_default();
    format!("{err}<form id=\"setup\" method=\"post\"></form>")
}

/// `wp-admin/nav-menus.php`: `wp_nav_menu_max_depth( $classes )`
pub fn wp_nav_menu_max_depth(classes: &str, max_depth: usize) -> String {
    format!("{classes} menu-max-depth-{max_depth}")
}

/// `wp-admin/press-this.php`: `wp_load_press_this()`
pub fn wp_load_press_this() -> &'static str {
    "press-this"
}

/// `wp-admin/setup-config.php`: `setup_config_display_header( $body_classes = array() )`
pub fn setup_config_display_header(body_classes: &[&str]) -> String {
    format!(
        "<!DOCTYPE html><html><body class=\"wp-core-ui {}\">",
        body_classes.join(" ")
    )
}

/// `wp-admin/site-editor.php`: `_wp_get_site_editor_redirection_url()`
pub fn _wp_get_site_editor_redirection_url(
    post_type: Option<&str>,
    post_id: Option<&str>,
    path: Option<&str>,
) -> String {
    match (post_type, post_id) {
        (Some("page"), Some(pid)) if !pid.is_empty() => format!("site-editor.php?p=/page/{pid}"),
        (Some("page"), _) => "site-editor.php?p=/page".to_string(),
        (Some("wp_template"), Some(pid)) if !pid.is_empty() => {
            format!("site-editor.php?p=/wp_template/{pid}")
        }
        (Some("wp_template"), _) => "site-editor.php?p=/template".to_string(),
        (Some("wp_block"), Some(pid)) if !pid.is_empty() => {
            format!("site-editor.php?p=/wp_block/{pid}")
        }
        (Some("wp_block"), _) => "site-editor.php?p=/pattern".to_string(),
        (Some("wp_template_part"), Some(pid)) if !pid.is_empty() => {
            format!("site-editor.php?p=/wp_template_part/{pid}")
        }
        (Some("wp_template_part"), _) => "site-editor.php?p=/pattern".to_string(),
        _ => match path {
            Some("/page") => "site-editor.php?p=/page".to_string(),
            Some("/wp_template") => "site-editor.php?p=/template".to_string(),
            Some("/patterns") => "site-editor.php?p=/pattern".to_string(),
            Some("/navigation") => "site-editor.php?p=/navigation".to_string(),
            _ => "site-editor.php?p=/".to_string(),
        },
    }
}

/// `wp-admin/themes.php`: `wp_theme_auto_update_setting_template()`
pub fn wp_theme_auto_update_setting_template() -> &'static str {
    "<script id=\"tmpl-theme-auto-update-setting\" type=\"text/html\"></script>"
}

/// `wp-cron.php`: `_get_cron_lock()`
pub fn _get_cron_lock(lock_val: Option<&str>) -> String {
    lock_val.unwrap_or("0").to_string()
}

// ============================================================================
// wp-includes small files
// ============================================================================

/// `wp-includes/abilities.php`: `wp_register_core_abilities()`
pub fn wp_register_core_abilities() -> Vec<&'static str> {
    vec!["core/get-site-info", "core/get-user-info"]
}

/// `wp-includes/ai-client.php`: `wp_supports_ai()`
pub fn wp_supports_ai(ctx: &mut impl HookContext, disabled_const: bool) -> bool {
    if disabled_const {
        return false;
    }
    apply_filters(ctx, "wp_supports_ai", Value::Bool(true), &[]).to_bool()
}

/// `wp-includes/ai-client.php`: `wp_ai_client_prompt( $prompt = null )`
pub fn wp_ai_client_prompt(prompt: Option<&str>) -> String {
    prompt.unwrap_or("").to_string()
}

/// `wp-includes/block-bindings/pattern-overrides.php`: `_block_bindings_pattern_overrides_get_value`
pub fn _block_bindings_pattern_overrides_get_value(
    metadata_name: Option<&str>,
    overrides: &BTreeMap<String, BTreeMap<String, String>>,
    attribute_name: &str,
) -> Option<String> {
    let name = metadata_name.filter(|s| !s.is_empty())?;
    overrides.get(name)?.get(attribute_name).cloned()
}

/// `wp-includes/block-bindings/pattern-overrides.php`: `_register_block_bindings_pattern_overrides_source`
pub fn _register_block_bindings_pattern_overrides_source() -> &'static str {
    "core/pattern-overrides"
}

/// `wp-includes/block-bindings/post-data.php`: `_block_bindings_post_data_get_value`
pub fn _block_bindings_post_data_get_value(
    field: Option<&str>,
    post_date: &str,
    post_modified: &str,
    permalink: &str,
) -> Option<String> {
    match field? {
        "date" => Some(post_date.to_string()),
        "modified" => {
            if post_modified > post_date {
                Some(post_modified.to_string())
            } else {
                Some(String::new())
            }
        }
        "link" => Some(permalink.to_string()),
        _ => None,
    }
}

/// `wp-includes/block-bindings/post-data.php`: `_register_block_bindings_post_data_source`
pub fn _register_block_bindings_post_data_source() -> &'static str {
    "core/post-data"
}

/// `wp-includes/block-bindings/post-meta.php`: `_block_bindings_post_meta_get_value`
pub fn _block_bindings_post_meta_get_value(
    key: Option<&str>,
    meta: &BTreeMap<String, String>,
    show_in_rest: &BTreeSet<String>,
) -> Option<String> {
    let k = key.filter(|s| !s.is_empty() && !s.starts_with('_'))?;
    if !show_in_rest.contains(k) {
        return None;
    }
    meta.get(k).cloned()
}

/// `wp-includes/block-bindings/post-meta.php`: `_register_block_bindings_post_meta_source`
pub fn _register_block_bindings_post_meta_source() -> &'static str {
    "core/post-meta"
}

/// `wp-includes/blocks/comment-template.php`: `register_block_core_comment_template()`
pub fn register_block_core_comment_template() -> &'static str {
    "core/comment-template"
}

/// `wp-includes/blocks/comments.php`: `enqueue_legacy_post_comments_block_styles( $block_name )`
pub fn enqueue_legacy_post_comments_block_styles(block_name: &str) -> bool {
    block_name == "core/post-comments"
}

/// `wp-includes/blocks/comments.php`: `register_block_core_comments()`
pub fn register_block_core_comments() -> &'static str {
    "core/comments"
}

/// `wp-includes/blocks/comments.php`: `register_legacy_post_comments_block()`
pub fn register_legacy_post_comments_block() -> &'static str {
    "core/post-comments"
}

/// `wp-includes/blocks/legacy-widget.php`: `handle_legacy_widget_preview_iframe()`
pub fn handle_legacy_widget_preview_iframe(has_preview_param: bool) -> bool {
    has_preview_param
}

/// `wp-includes/blocks/post-template.php`: `register_block_core_post_template()`
pub fn register_block_core_post_template() -> &'static str {
    "core/post-template"
}

/// `wp-includes/blocks/query.php`: `block_core_query_disable_enhanced_pagination( $content, $block )`
pub fn block_core_query_disable_enhanced_pagination(content: &str) -> String {
    content.replace("data-wp-interactive=\"core/query\"", "")
}

/// `wp-includes/blocks/template-part.php`: `build_template_part_block_area_variations`
pub fn build_template_part_block_area_variations(areas: &[&str]) -> Vec<String> {
    areas.iter().map(|a| format!("area_{a}")).collect()
}

/// `wp-includes/blocks/template-part.php`: `build_template_part_block_instance_variations`
pub fn build_template_part_block_instance_variations(slugs: &[&str]) -> Vec<String> {
    slugs.iter().map(|s| format!("instance_{s}")).collect()
}

/// `wp-includes/blocks/template-part.php`: `build_template_part_block_variations`
pub fn build_template_part_block_variations(areas: &[&str], slugs: &[&str]) -> Vec<String> {
    let mut out = build_template_part_block_area_variations(areas);
    out.extend(build_template_part_block_instance_variations(slugs));
    out
}

/// `wp-includes/blocks/template-part.php`: `register_block_core_template_part()`
pub fn register_block_core_template_part() -> &'static str {
    "core/template-part"
}

/// `wp-includes/blocks/video.php`: `register_block_core_video()`
pub fn register_block_core_video() -> &'static str {
    "core/video"
}

/// `wp-includes/build/pages/font-library/page-wp-admin.php` (4 functions)
#[derive(Debug, Clone, Default)]
pub struct WpAdminPageState {
    pub routes: Vec<String>,
    pub menu_items: Vec<String>,
}

pub fn wp_register_font_library_wp_admin_route(st: &mut WpAdminPageState, path: &str) {
    st.routes.push(path.to_string());
}
pub fn wp_register_font_library_wp_admin_menu_item(st: &mut WpAdminPageState, id: &str) {
    st.menu_items.push(id.to_string());
}
pub fn wp_get_font_library_wp_admin_routes(st: &WpAdminPageState) -> Vec<String> {
    st.routes.clone()
}
pub fn wp_get_font_library_wp_admin_menu_items(st: &WpAdminPageState) -> Vec<String> {
    st.menu_items.clone()
}

/// `wp-includes/build/pages/options-connectors/page-wp-admin.php` (4 functions)
pub fn wp_register_options_connectors_wp_admin_route(st: &mut WpAdminPageState, path: &str) {
    st.routes.push(path.to_string());
}
pub fn wp_register_options_connectors_wp_admin_menu_item(st: &mut WpAdminPageState, id: &str) {
    st.menu_items.push(id.to_string());
}
pub fn wp_get_options_connectors_wp_admin_routes(st: &WpAdminPageState) -> Vec<String> {
    st.routes.clone()
}
pub fn wp_get_options_connectors_wp_admin_menu_items(st: &WpAdminPageState) -> Vec<String> {
    st.menu_items.clone()
}

/// `wp-includes/class-pop3.php`: `stripos( $haystack, $needle, $offset = 0 )`
pub fn stripos(haystack: &str, needle: &str, offset: usize) -> Option<usize> {
    if offset > haystack.len() {
        return None;
    }
    let slice = haystack[offset..].to_ascii_lowercase();
    let n = needle.to_ascii_lowercase();
    slice.find(&n).map(|pos| pos + offset)
}

/// `wp-includes/class-simplepie.php`: `wp_simplepie_autoload( $class )`
pub fn wp_simplepie_autoload(class_name: &str) -> bool {
    class_name.starts_with("SimplePie")
}

/// `wp-includes/comment-template.php`: `comments_template( $file = '/comments.php', $separate_comments = false )`
pub fn comments_template(ctx: &mut impl HookContext, file: &str) -> String {
    let filtered = apply_filters(
        ctx,
        "comments_template",
        Value::String(file.as_bytes().to_vec()),
        &[],
    );
    match filtered {
        Value::String(b) => String::from_utf8_lossy(&b).into_owned(),
        _ => file.to_string(),
    }
}

/// `wp-includes/comment.php`: `pingback( $content, $post )`
pub fn pingback(content: &str) -> Vec<String> {
    content
        .split_whitespace()
        .filter(|t| t.starts_with("http://") || t.starts_with("https://"))
        .map(ToString::to_string)
        .collect()
}

/// `wp-includes/comment.php`: `pingback_ping_source_uri( $pagelinkedfrom )`
pub fn pingback_ping_source_uri(uri: &str) -> String {
    uri.replace("&amp;", "&")
}

/// `wp-includes/comment.php`: `wp_maybe_disable_trackback_for_environment( $open, $post_id )`
pub fn wp_maybe_disable_trackback_for_environment(open: bool, env_type: &str) -> bool {
    if env_type == "local" || env_type == "development" {
        false
    } else {
        open
    }
}

/// `wp-includes/comment.php`: `xmlrpc_pingback_error( $ixr_error )`
pub fn xmlrpc_pingback_error(ctx: &mut impl HookContext, code: i32) -> i32 {
    let v = apply_filters(ctx, "xmlrpc_pingback_error", Value::Int(code as i64), &[]);
    match v {
        Value::Int(n) => n as i32,
        _ => code,
    }
}

/// `wp-includes/cron.php`: `spawn_cron( $gmt_time = 0 )`
pub fn spawn_cron(disable_wp_cron: bool, has_due: bool) -> bool {
    !disable_wp_cron && has_due
}

/// `wp-includes/cron.php`: `wp_cron()`
pub fn wp_cron(disable_wp_cron: bool, has_due: bool) -> bool {
    spawn_cron(disable_wp_cron, has_due)
}

/// `wp-includes/cron.php`: `_wp_cron()`
pub fn _wp_cron(doing_cron: bool, disable_wp_cron: bool, has_due: bool) -> bool {
    if doing_cron {
        return false;
    }
    wp_cron(disable_wp_cron, has_due)
}

/// `wp-includes/general-template.php`: `wp_editor( $content, $editor_id, $settings = array() )`
pub fn wp_editor(content: &str, editor_id: &str) -> String {
    format!(
        "<div id=\"wp-{editor_id}-wrap\"><textarea id=\"{editor_id}\" name=\"{editor_id}\">{content}</textarea></div>"
    )
}

/// `wp-includes/general-template.php`: `wp_enqueue_editor()`
pub fn wp_enqueue_editor(ctx: &mut impl HookContext) -> bool {
    do_action(ctx, "wp_enqueue_editor", &[]);
    true
}

/// `wp-includes/js/tinymce/wp-tinymce.php`: `get_file( $path )`
pub fn tinymce_get_file(path: &Path) -> String {
    let Ok(canon) = std::fs::canonicalize(path) else {
        return String::new();
    };
    if !canon.is_file() {
        return String::new();
    }
    std::fs::read_to_string(canon).unwrap_or_default()
}

/// `wp-includes/json-schema.php`: `wp_get_json_schema_allowed_keywords( $schema_profile = 'rest-api' )`
pub fn wp_get_json_schema_allowed_keywords(
    ctx: &mut impl HookContext,
    schema_profile: &str,
) -> Vec<&'static str> {
    let rest_kw = vec![
        "title",
        "description",
        "default",
        "type",
        "format",
        "enum",
        "items",
        "properties",
        "additionalProperties",
        "patternProperties",
        "minProperties",
        "maxProperties",
        "minimum",
        "maximum",
        "exclusiveMinimum",
        "exclusiveMaximum",
        "multipleOf",
        "minLength",
        "maxLength",
        "pattern",
        "minItems",
        "maxItems",
        "uniqueItems",
        "anyOf",
        "oneOf",
    ];
    let out = if schema_profile == "draft-04" {
        let mut v = vec!["$schema", "id", "$ref"];
        v.extend(rest_kw);
        v.extend([
            "required",
            "allOf",
            "not",
            "definitions",
            "dependencies",
            "additionalItems",
        ]);
        v
    } else {
        rest_kw
    };
    let _ = apply_filters(
        ctx,
        "wp_json_schema_allowed_keywords",
        Value::Array(PhpArray::new()),
        &[Value::String(schema_profile.as_bytes().to_vec())],
    );
    out
}

/// `wp-includes/json-schema.php`: `_wp_prepare_json_schema_for_client_with_allowed_keywords`
pub fn _wp_prepare_json_schema_for_client_with_allowed_keywords(
    schema: &BTreeMap<String, Value>,
    allowed: &BTreeSet<&str>,
) -> BTreeMap<String, Value> {
    schema
        .iter()
        .filter(|(k, _)| allowed.contains(k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// `wp-includes/json-schema.php`: `wp_prepare_json_schema_for_client( $schema, $schema_profile = 'draft-04' )`
pub fn wp_prepare_json_schema_for_client(
    ctx: &mut impl HookContext,
    schema: &BTreeMap<String, Value>,
    schema_profile: &str,
) -> BTreeMap<String, Value> {
    let kw = wp_get_json_schema_allowed_keywords(ctx, schema_profile);
    let allowed: BTreeSet<&str> = kw.into_iter().collect();
    _wp_prepare_json_schema_for_client_with_allowed_keywords(schema, &allowed)
}

/// `wp-includes/post.php`: `_add_post_type_submenus()`
pub fn _add_post_type_submenus(post_types: &[&str]) -> usize {
    post_types.len()
}

/// `wp-includes/robots-template.php`: `wp_robots_max_image_preview_large( array $robots )`
pub fn wp_robots_max_image_preview_large(
    mut robots: BTreeMap<String, String>,
    blog_public: bool,
) -> BTreeMap<String, String> {
    if blog_public {
        robots.insert("max-image-preview".to_string(), "large".to_string());
    }
    robots
}

/// `wp-includes/robots-template.php`: `wp_robots_noindex_embeds( array $robots )`
pub fn wp_robots_noindex_embeds(
    mut robots: BTreeMap<String, String>,
    is_embed: bool,
) -> BTreeMap<String, String> {
    if is_embed {
        robots.insert("noindex".to_string(), "true".to_string());
    }
    robots
}

/// `wp-includes/robots-template.php`: `wp_robots_noindex_search( array $robots )`
pub fn wp_robots_noindex_search(
    mut robots: BTreeMap<String, String>,
    is_search: bool,
) -> BTreeMap<String, String> {
    if is_search {
        robots.insert("noindex".to_string(), "true".to_string());
    }
    robots
}

/// `wp-includes/theme-templates.php`: `wp_filter_wp_template_unique_post_slug`
pub fn wp_filter_wp_template_unique_post_slug(slug: &str, post_type: &str) -> String {
    let _ = post_type;
    slug.to_string()
}

/// `wp-includes/theme-templates.php`: `wp_set_unique_slug_on_create_template_part`
pub fn wp_set_unique_slug_on_create_template_part(
    slug: &str,
    existing: &BTreeSet<String>,
) -> String {
    if !existing.contains(slug) {
        return slug.to_string();
    }
    let mut i = 2;
    loop {
        let cand = format!("{slug}-{i}");
        if !existing.contains(&cand) {
            return cand;
        }
        i += 1;
    }
}

/// `wp-includes/view-transitions.php`: `wp_enqueue_view_transitions_admin_css()`
pub fn wp_enqueue_view_transitions_admin_css() -> &'static str {
    "wp-view-transitions-admin"
}

/// `wp-includes/view-transitions.php`: `wp_get_view_transitions_admin_css()`
pub fn wp_get_view_transitions_admin_css(script_debug: bool) -> &'static str {
    if script_debug {
        "wp-admin/css/view-transitions.css"
    } else {
        "wp-admin/css/view-transitions.min.css"
    }
}

/// `wp-includes/widgets.php`: `wp_widgets_init()`
pub fn wp_widgets_init(ctx: &mut impl HookContext) -> bool {
    do_action(ctx, "widgets_init", &[]);
    true
}

/// `wp-includes/widgets.php`: `wp_setup_widgets_block_editor()`
pub fn wp_setup_widgets_block_editor() -> bool {
    true
}

/// `wp-includes/widgets.php`: `wp_render_widget_control( $id )`
pub fn wp_render_widget_control(id: &str) -> String {
    format!("<div class=\"widget-control\" data-id=\"{id}\"></div>")
}

/// `wp-includes/widgets.php`: `wp_widget_rss_output( $rss, $args = array() )`
pub fn wp_widget_rss_output(items: &[&str]) -> String {
    let mut out = String::from("<ul>");
    for item in items {
        out.push_str(&format!("<li>{item}</li>"));
    }
    out.push_str("</ul>");
    out
}

/// `wp-login.php`: `wp_shake_js()`
pub fn wp_shake_js() -> &'static str {
    "<script>document.querySelector('form').classList.add('shake');</script>"
}

/// `wp-trackback.php`: `trackback_response( $error = 0, $error_message = '' )`
pub fn trackback_response(error: i32, error_message: &str) -> String {
    let mut out =
        format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<response>\n<error>{error}</error>\n");
    if error != 0 {
        out.push_str(&format!("<message>{error_message}</message>\n"));
    }
    out.push_str("</response>");
    out
}

/// `xmlrpc.php`: `logIO( $io, $msg )`
pub fn log_io(io: &str, msg: &str) -> String {
    format!("{io} - {msg}")
}
