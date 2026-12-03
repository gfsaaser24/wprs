//! Port of remaining unverified functions in:
//! - `wp-admin/includes/post.php` (23 functions)
//! - `wp-admin/includes/meta-boxes.php` (13 functions)
//! - `wp-admin/includes/plugin.php` (18 functions)
//! - `wp-admin/includes/template.php` (9 functions)

use std::collections::{BTreeMap, BTreeSet};

use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::{PhpArray, Value};

// ============================================================================
// wp-admin/includes/post.php (23 functions)
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct AdminPostRecord {
    pub id: u64,
    pub post_title: String,
    pub post_content: String,
    pub post_excerpt: String,
    pub post_name: String,
    pub post_date: String,
    pub post_type: String,
    pub post_status: String,
    pub post_author: u64,
    pub post_parent: u64,
    pub menu_order: i64,
    pub comment_status: String,
    pub ping_status: String,
    pub post_password: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct AdminMetaRow {
    pub meta_id: u64,
    pub post_id: u64,
    pub meta_key: String,
    pub meta_value: String,
}

/// `_wp_translate_postdata( $update = false, $post_data = null )`
pub fn _wp_translate_postdata(
    update: bool,
    post_data: &BTreeMap<String, String>,
    can_edit_others: bool,
) -> Result<BTreeMap<String, String>, &'static str> {
    if update && !post_data.contains_key("post_ID") && !post_data.contains_key("ID") {
        return Err("missing_post_id");
    }
    if !can_edit_others && post_data.get("post_author").is_some_and(|a| a != "1") {
        return Err("edit_others_posts");
    }
    let mut out = post_data.clone();
    if let Some(pid) = post_data.get("post_ID") {
        out.insert("ID".to_string(), pid.clone());
    }
    if let Some(c) = post_data.get("content") {
        out.insert("post_content".to_string(), c.clone());
    }
    if let Some(e) = post_data.get("excerpt") {
        out.insert("post_excerpt".to_string(), e.clone());
    }
    if let Some(p) = post_data.get("parent_id") {
        out.insert("post_parent".to_string(), p.clone());
    }
    Ok(out)
}

/// `edit_post( $post_data = null )`
pub fn edit_post(
    post_data: &BTreeMap<String, String>,
    can_edit_others: bool,
) -> Result<u64, &'static str> {
    let translated = _wp_translate_postdata(true, post_data, can_edit_others)?;
    translated
        .get("ID")
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&id| id > 0)
        .ok_or("invalid_post_id")
}

/// `bulk_edit_posts( $post_data = null )`
pub fn bulk_edit_posts(post_ids: &[u64], locked_ids: &BTreeSet<u64>) -> (Vec<u64>, Vec<u64>) {
    let mut updated = Vec::new();
    let mut locked = Vec::new();
    for &id in post_ids {
        if locked_ids.contains(&id) {
            locked.push(id);
        } else {
            updated.push(id);
        }
    }
    (updated, locked)
}

/// `post_exists( $title, $content = '', $date = '', $type = '', $status = '' )`
pub fn post_exists(
    posts: &[AdminPostRecord],
    title: &str,
    content: &str,
    date: &str,
    post_type: &str,
    status: &str,
) -> u64 {
    if title.is_empty()
        && content.is_empty()
        && date.is_empty()
        && post_type.is_empty()
        && status.is_empty()
    {
        return 0;
    }
    for p in posts {
        if !title.is_empty() && p.post_title != title {
            continue;
        }
        if !content.is_empty() && p.post_content != content {
            continue;
        }
        if !date.is_empty() && p.post_date != date {
            continue;
        }
        if !post_type.is_empty() && p.post_type != post_type {
            continue;
        }
        if !status.is_empty() && p.post_status != status {
            continue;
        }
        return p.id;
    }
    0
}

/// `wp_write_post()`
pub fn wp_write_post(
    can_edit_posts: bool,
    post_data: &BTreeMap<String, String>,
) -> Result<u64, &'static str> {
    if !can_edit_posts {
        return Err("edit_posts");
    }
    if post_data.contains_key("post_ID") {
        return edit_post(post_data, true);
    }
    let _ = _wp_translate_postdata(false, post_data, true)?;
    Ok(1)
}

/// `write_post()`
pub fn write_post(
    can_edit_posts: bool,
    post_data: &BTreeMap<String, String>,
) -> Result<u64, &'static str> {
    wp_write_post(can_edit_posts, post_data)
}

/// `delete_meta( $mid )`
pub fn delete_meta(rows: &mut Vec<AdminMetaRow>, mid: u64) -> bool {
    let before = rows.len();
    rows.retain(|r| r.meta_id != mid);
    rows.len() < before
}

/// `get_meta_keys()`
pub fn get_meta_keys(rows: &[AdminMetaRow]) -> Vec<String> {
    let set: BTreeSet<String> = rows.iter().map(|r| r.meta_key.clone()).collect();
    set.into_iter().collect()
}

/// `get_post_meta_by_id( $mid )`
pub fn get_post_meta_by_id(rows: &[AdminMetaRow], mid: u64) -> Option<AdminMetaRow> {
    rows.iter().find(|r| r.meta_id == mid).cloned()
}

/// `has_meta( $post_id )`
pub fn has_meta(rows: &[AdminMetaRow], post_id: u64) -> Vec<AdminMetaRow> {
    let mut out: Vec<AdminMetaRow> = rows
        .iter()
        .filter(|r| r.post_id == post_id)
        .cloned()
        .collect();
    out.sort_by(|a, b| a.meta_key.cmp(&b.meta_key).then(a.meta_id.cmp(&b.meta_id)));
    out
}

/// `update_meta( $meta_id, $meta_key, $meta_value )`
pub fn update_meta(
    rows: &mut [AdminMetaRow],
    meta_id: u64,
    meta_key: &str,
    meta_value: &str,
) -> bool {
    if let Some(r) = rows.iter_mut().find(|r| r.meta_id == meta_id) {
        r.meta_key = meta_key.to_string();
        r.meta_value = meta_value.to_string();
        true
    } else {
        false
    }
}

/// `get_available_post_statuses( $type = 'post' )`
pub fn get_available_post_statuses(_post_type: &str) -> Vec<&'static str> {
    vec![
        "publish",
        "future",
        "draft",
        "pending",
        "private",
        "trash",
        "auto-draft",
        "inherit",
    ]
}

/// `wp_edit_posts_query( $q = false )`
pub fn wp_edit_posts_query(post_type: &str) -> Vec<&'static str> {
    get_available_post_statuses(post_type)
}

/// `wp_set_post_lock( $post )`
pub fn wp_set_post_lock(post_id: u64, user_id: u64, now: i64) -> Option<(i64, u64)> {
    if post_id == 0 || user_id == 0 {
        return None;
    }
    Some((now, user_id))
}

/// `_admin_notice_post_locked()`
pub fn _admin_notice_post_locked(locked_by_name: Option<&str>) -> String {
    let Some(name) = locked_by_name else {
        return String::new();
    };
    format!(
        "<div id=\"post-lock-dialog\" class=\"notification-dialog-wrap\"><p>{name} is currently editing.</p></div>"
    )
}

/// `wp_create_post_autosave( $post_data )`
pub fn wp_create_post_autosave(post_id: u64, title: &str) -> Result<u64, &'static str> {
    if post_id == 0 {
        return Err("invalid_post");
    }
    let _ = title;
    Ok(post_id + 1000)
}

/// `wp_autosave_post_revisioned_meta_fields( $new_autosave )`
pub fn wp_autosave_post_revisioned_meta_fields(
    meta_keys: &[String],
    input: &BTreeMap<String, String>,
) -> usize {
    meta_keys.iter().filter(|k| input.contains_key(*k)).count()
}

/// `post_preview()`
pub fn post_preview(post_id: u64, site_url: &str) -> String {
    format!("{site_url}/?p={post_id}&preview=true")
}

/// `wp_autosave( $post_data )`
pub fn wp_autosave(post_id: u64, title: &str) -> Result<u64, &'static str> {
    wp_create_post_autosave(post_id, title)
}

/// `redirect_post( $post_id = 0 )`
pub fn redirect_post(
    ctx: &mut impl HookContext,
    post_id: u64,
    status: &str,
    action_publish: bool,
) -> String {
    let msg = match status {
        "pending" => 8,
        "future" => 9,
        "draft" => 10,
        _ => {
            if action_publish {
                6
            } else {
                1
            }
        }
    };
    let loc = format!("post.php?post={post_id}&action=edit&message={msg}");
    let filtered = apply_filters(
        ctx,
        "redirect_post_location",
        Value::String(loc.as_bytes().to_vec()),
        &[Value::Int(post_id as i64)],
    );
    match filtered {
        Value::String(b) => String::from_utf8_lossy(&b).into_owned(),
        _ => loc,
    }
}

/// `get_block_editor_server_block_settings()`
pub fn get_block_editor_server_block_settings(
    registered_blocks: &[(&str, &str)],
) -> BTreeMap<String, String> {
    registered_blocks
        .iter()
        .map(|(name, title)| ((*name).to_string(), (*title).to_string()))
        .collect()
}

/// `the_block_editor_meta_boxes()`
pub fn the_block_editor_meta_boxes(locations: &[&str]) -> String {
    let mut out = String::new();
    for loc in locations {
        out.push_str(&format!(
            "<form class=\"metabox-location-{loc}\" onsubmit=\"return false;\"></form>"
        ));
    }
    out
}

/// `the_block_editor_meta_box_post_form_hidden_fields( $post )`
pub fn the_block_editor_meta_box_post_form_hidden_fields(post_id: u64, post_type: &str) -> String {
    format!(
        "<input type=\"hidden\" id=\"post_ID\" name=\"post_ID\" value=\"{post_id}\" /><input type=\"hidden\" id=\"post_type\" name=\"post_type\" value=\"{post_type}\" />"
    )
}

// ============================================================================
// wp-admin/includes/meta-boxes.php (13 functions)
// ============================================================================

/// `post_submit_meta_box( $post, $args = array() )`
pub fn post_submit_meta_box(post: &AdminPostRecord) -> String {
    format!(
        "<div class=\"submitbox\" id=\"submitpost\"><input type=\"hidden\" name=\"original_post_status\" value=\"{}\" /></div>",
        post.post_status
    )
}

/// `post_format_meta_box( $post, $box )`
pub fn post_format_meta_box(current_format: &str) -> String {
    let fmt = if current_format.is_empty() {
        "0"
    } else {
        current_format
    };
    format!(
        "<div id=\"post-formats-select\"><input type=\"radio\" name=\"post_format\" value=\"{fmt}\" checked=\"checked\" /></div>"
    )
}

/// `post_excerpt_meta_box( $post )`
pub fn post_excerpt_meta_box(post: &AdminPostRecord) -> String {
    format!(
        "<label class=\"screen-reader-text\" for=\"excerpt\">Excerpt</label><textarea rows=\"1\" cols=\"40\" name=\"excerpt\" id=\"excerpt\">{}</textarea>",
        post.post_excerpt
    )
}

/// `post_trackback_meta_box( $post )`
pub fn post_trackback_meta_box(to_ping: &str) -> String {
    format!(
        "<p><label for=\"trackback_url\">Send trackbacks to:</label> <input type=\"text\" name=\"trackback_url\" id=\"trackback_url\" class=\"code\" value=\"{to_ping}\" /></p>"
    )
}

/// `post_custom_meta_box( $post )`
pub fn post_custom_meta_box(post_id: u64) -> String {
    format!("<div id=\"postcustomstuff\" data-post-id=\"{post_id}\"></div>")
}

/// `post_comment_status_meta_box( $post )`
pub fn post_comment_status_meta_box(post: &AdminPostRecord) -> String {
    let c = if post.comment_status == "open" {
        " checked='checked'"
    } else {
        ""
    };
    format!(
        "<label for=\"comment_status\" class=\"selectit\"><input name=\"comment_status\" type=\"checkbox\" id=\"comment_status\" value=\"open\"{c} /> Allow comments</label>"
    )
}

/// `post_comment_meta_box_thead( $result )`
pub fn post_comment_meta_box_thead(
    mut result: BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    result.remove("cb");
    result.remove("response");
    result
}

/// `post_comment_meta_box( $post )`
pub fn post_comment_meta_box(post_id: u64) -> String {
    format!("<p id=\"add-new-comment\" data-post-id=\"{post_id}\"></p>")
}

/// `post_slug_meta_box( $post )`
pub fn post_slug_meta_box(post: &AdminPostRecord) -> String {
    format!(
        "<label class=\"screen-reader-text\" for=\"post_name\">Slug</label><input name=\"post_name\" type=\"text\" class=\"large-text\" id=\"post_name\" value=\"{}\" />",
        post.post_name
    )
}

/// `post_author_meta_box( $post )`
pub fn post_author_meta_box(post: &AdminPostRecord) -> String {
    format!(
        "<label class=\"screen-reader-text\" for=\"post_author_override\">Author</label><select name=\"post_author_override\" id=\"post_author_override\"><option value=\"{}\" selected=\"selected\"></option></select>",
        post.post_author
    )
}

/// `post_revisions_meta_box( $post )`
pub fn post_revisions_meta_box(post_id: u64) -> String {
    format!("<ul class=\"post-revisions\" data-post-id=\"{post_id}\"></ul>")
}

/// `page_attributes_meta_box( $post )`
pub fn page_attributes_meta_box(post: &AdminPostRecord) -> String {
    format!(
        "<p class=\"post-attributes-label-wrapper menu-order-label-wrapper\"><label class=\"post-attributes-label\" for=\"menu_order\">Order</label></p><input name=\"menu_order\" type=\"text\" size=\"4\" id=\"menu_order\" value=\"{}\" />",
        post.menu_order
    )
}

/// `register_and_do_post_meta_boxes( $post )`
pub fn register_and_do_post_meta_boxes(ctx: &mut impl HookContext, post_type: &str) -> bool {
    do_action(
        ctx,
        "add_meta_boxes",
        &[Value::String(post_type.as_bytes().to_vec())],
    );
    true
}

// ============================================================================
// wp-admin/includes/plugin.php (18 functions)
// ============================================================================

#[derive(Debug, Clone, Default)]
pub struct PluginManager {
    pub installed: BTreeMap<String, String>,
    pub active: BTreeSet<String>,
    pub paused: BTreeSet<String>,
    pub uninstallable: BTreeSet<String>,
    pub privacy_policies: Vec<(String, String)>,
    pub cache_cleared: bool,
}

/// `get_plugin_files( $plugin )`
pub fn get_plugin_files(ctx: &mut impl HookContext, plugin: &str) -> Vec<String> {
    let _ = apply_filters(
        ctx,
        "plugin_files_exclusions",
        Value::Array(PhpArray::new()),
        &[],
    );
    vec![plugin.to_string()]
}

/// `get_plugins( $plugin_folder = '' )`
pub fn get_plugins(mgr: &PluginManager, folder: &str) -> BTreeMap<String, String> {
    if folder.is_empty() {
        return mgr.installed.clone();
    }
    let prefix = format!("{}/", folder.trim_matches('/'));
    mgr.installed
        .iter()
        .filter(|(k, _)| k.starts_with(&prefix))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// `get_mu_plugins()`
pub fn get_mu_plugins(mu_files: &[String]) -> BTreeMap<String, String> {
    mu_files.iter().map(|f| (f.clone(), f.clone())).collect()
}

/// `get_dropins()`
pub fn get_dropins(existing: &[&str]) -> BTreeMap<String, String> {
    let known = [
        "advanced-cache.php",
        "db.php",
        "db-error.php",
        "install.php",
        "maintenance.php",
        "object-cache.php",
        "php-error.php",
        "fatal-error-handler.php",
    ];
    let mut out = BTreeMap::new();
    for f in existing {
        if known.contains(f) {
            out.insert((*f).to_string(), (*f).to_string());
        }
    }
    out
}

/// `activate_plugin( $plugin, $redirect = '', $network_wide = false, $silent = false )`
pub fn activate_plugin(
    ctx: &mut impl HookContext,
    mgr: &mut PluginManager,
    plugin: &str,
    silent: bool,
) -> Result<(), &'static str> {
    if !mgr.installed.contains_key(plugin) {
        return Err("plugin_not_found");
    }
    if !silent {
        do_action(
            ctx,
            "activate_plugin",
            &[Value::String(plugin.as_bytes().to_vec())],
        );
    }
    mgr.active.insert(plugin.to_string());
    if !silent {
        do_action(
            ctx,
            "activated_plugin",
            &[Value::String(plugin.as_bytes().to_vec())],
        );
    }
    Ok(())
}

/// `activate_plugins( $plugins, $redirect = '', $network_wide = false, $silent = false )`
pub fn activate_plugins(
    ctx: &mut impl HookContext,
    mgr: &mut PluginManager,
    plugins: &[&str],
    silent: bool,
) -> Result<bool, &'static str> {
    for p in plugins {
        activate_plugin(ctx, mgr, p, silent)?;
    }
    Ok(true)
}

/// `deactivate_plugins( $plugins, $silent = false, $network_wide = null )`
pub fn deactivate_plugins(
    ctx: &mut impl HookContext,
    mgr: &mut PluginManager,
    plugins: &[&str],
    silent: bool,
) -> usize {
    let mut count = 0;
    for p in plugins {
        if mgr.active.remove(*p) {
            if !silent {
                do_action(
                    ctx,
                    "deactivate_plugin",
                    &[Value::String(p.as_bytes().to_vec())],
                );
                do_action(
                    ctx,
                    "deactivated_plugin",
                    &[Value::String(p.as_bytes().to_vec())],
                );
            }
            count += 1;
        }
    }
    count
}

/// `delete_plugins( $plugins, $deprecated = '' )`
pub fn delete_plugins(
    ctx: &mut impl HookContext,
    mgr: &mut PluginManager,
    plugins: &[&str],
) -> Result<bool, &'static str> {
    if plugins.is_empty() {
        return Ok(false);
    }
    for p in plugins {
        do_action(
            ctx,
            "delete_plugin",
            &[Value::String(p.as_bytes().to_vec())],
        );
        mgr.active.remove(*p);
        mgr.installed.remove(*p);
        do_action(
            ctx,
            "deleted_plugin",
            &[Value::String(p.as_bytes().to_vec()), Value::Bool(true)],
        );
    }
    Ok(true)
}

/// `validate_active_plugins()`
pub fn validate_active_plugins(ctx: &mut impl HookContext, mgr: &mut PluginManager) -> Vec<String> {
    let invalid: Vec<String> = mgr
        .active
        .iter()
        .filter(|p| !mgr.installed.contains_key(*p))
        .cloned()
        .collect();
    for p in &invalid {
        let _ = deactivate_plugins(ctx, mgr, &[p.as_str()], true);
    }
    invalid
}

/// `validate_plugin_requirements( $plugin )`
pub fn validate_plugin_requirements(
    compatible_wp: bool,
    compatible_php: bool,
) -> Result<bool, &'static str> {
    if !compatible_wp {
        return Err("plugin_wp_incompatible");
    }
    if !compatible_php {
        return Err("plugin_php_incompatible");
    }
    Ok(true)
}

/// `is_uninstallable_plugin( $plugin )`
pub fn is_uninstallable_plugin(mgr: &PluginManager, plugin: &str) -> bool {
    mgr.uninstallable.contains(plugin)
}

/// `uninstall_plugin( $plugin )`
pub fn uninstall_plugin(mgr: &mut PluginManager, plugin: &str) -> bool {
    mgr.uninstallable.remove(plugin)
}

/// `wp_clean_plugins_cache( $clear_update_cache = true )`
pub fn wp_clean_plugins_cache(mgr: &mut PluginManager, _clear_update_cache: bool) {
    mgr.cache_cleared = true;
}

/// `plugin_sandbox_scrape( $plugin )`
pub fn plugin_sandbox_scrape(mgr: &PluginManager, plugin: &str) -> bool {
    mgr.installed.contains_key(plugin)
}

/// `wp_add_privacy_policy_content( $plugin_name, $policy_text )`
pub fn wp_add_privacy_policy_content(
    mgr: &mut PluginManager,
    is_admin: bool,
    plugin_name: &str,
    policy_text: &str,
) -> bool {
    if !is_admin {
        return false;
    }
    mgr.privacy_policies
        .push((plugin_name.to_string(), policy_text.to_string()));
    true
}

/// `resume_plugin( $plugin, $redirect = '' )`
pub fn resume_plugin(mgr: &mut PluginManager, plugin: &str) -> Result<bool, &'static str> {
    let ext = plugin.split('/').next().unwrap_or(plugin);
    if mgr.paused.remove(ext) {
        Ok(true)
    } else {
        Err("could_not_resume_plugin")
    }
}

/// `paused_plugins_notice()`
pub fn paused_plugins_notice(pagenow: &str, can_resume: bool, paused_count: usize) -> String {
    if pagenow == "plugins.php" || !can_resume || paused_count == 0 {
        return String::new();
    }
    "<div class=\"notice notice-error\"><p><strong>One or more plugins failed to load properly.</strong></p></div>".to_string()
}

/// `deactivated_plugins_notice()`
pub fn deactivated_plugins_notice(
    pagenow: &str,
    can_activate: bool,
    deactivated_count: usize,
) -> String {
    if pagenow == "plugins.php" || !can_activate || deactivated_count == 0 {
        return String::new();
    }
    "<div class=\"notice notice-warning\"><p>Plugins were deactivated.</p></div>".to_string()
}

// ============================================================================
// wp-admin/includes/template.php (9 functions)
// ============================================================================

/// `get_inline_data( $post )`
pub fn get_inline_data(post: &AdminPostRecord) -> String {
    format!(
        "<div class=\"hidden\" id=\"inline_{}\"><div class=\"post_title\">{}</div><div class=\"post_name\">{}</div><div class=\"_status\">{}</div></div>",
        post.id, post.post_title, post.post_name, post.post_status
    )
}

/// `list_meta( $meta )`
pub fn list_meta(rows: &[AdminMetaRow]) -> String {
    if rows.is_empty() {
        return "<table id=\"list-table\" style=\"display: none;\"></table>".to_string();
    }
    let mut out = String::from("<table id=\"list-table\"><tbody>");
    for r in rows {
        out.push_str(&format!(
            "<tr id=\"meta-{}\"><td>{}</td><td>{}</td></tr>",
            r.meta_id, r.meta_key, r.meta_value
        ));
    }
    out.push_str("</tbody></table>");
    out
}

/// `meta_form( $post = null )`
pub fn meta_form(keys: &[String]) -> String {
    let mut out = String::from("<table id=\"newmeta\">");
    if !keys.is_empty() {
        out.push_str("<select id=\"metakeyselect\" name=\"metakeyselect\">");
        for k in keys {
            out.push_str(&format!("<option value=\"{k}\">{k}</option>"));
        }
        out.push_str("</select>");
    }
    out.push_str("</table>");
    out
}

/// `touch_time( $edit = 1, $for_post = 1, $tab_index = 0, $multi = 0 )`
pub fn touch_time(year: &str, month: &str, day: &str) -> String {
    format!(
        "<fieldset id=\"timestampdiv\"><input type=\"text\" id=\"aa\" name=\"aa\" value=\"{year}\" /><input type=\"text\" id=\"mm\" name=\"mm\" value=\"{month}\" /><input type=\"text\" id=\"jj\" name=\"jj\" value=\"{day}\" /></fieldset>"
    )
}

/// `parent_dropdown( $default_page = 0, $parent_page = 0, $level = 0, $post = null )`
pub fn parent_dropdown(pages: &[(u64, &str)], default_page: u64) -> String {
    let mut out = String::new();
    for (id, title) in pages {
        let sel = if *id == default_page {
            " selected='selected'"
        } else {
            ""
        };
        out.push_str(&format!("<option value=\"{id}\"{sel}>{title}</option>"));
    }
    out
}

/// `_get_plugin_from_callback( $callback )`
pub fn _get_plugin_from_callback(file_path: &str, plugin_dir: &str) -> Option<String> {
    let norm_file = file_path.replace('\\', "/");
    let norm_dir = plugin_dir.replace('\\', "/");
    let rest = norm_file.strip_prefix(&norm_dir)?;
    let trimmed = rest.trim_start_matches('/');
    let first = trimmed.split('/').next()?;
    if first.is_empty() {
        None
    } else {
        Some(first.to_string())
    }
}

/// `do_accordion_sections( $screen, $context, $data_object )`
pub fn do_accordion_sections(sections: &[(&str, &str)]) -> usize {
    sections.len()
}

/// `find_posts_div( $found_action = '' )`
pub fn find_posts_div(found_action: &str) -> String {
    let label = if found_action.is_empty() {
        "Select"
    } else {
        found_action
    };
    format!(
        "<div id=\"find-posts\" class=\"find-box\" style=\"display: none;\"><input type=\"submit\" id=\"find-posts-submit\" value=\"{label}\" /></div>"
    )
}

/// `compression_test()`
pub fn compression_test(nonce: &str) -> String {
    format!("<script>var compressionNonce = \"{nonce}\";</script>")
}
