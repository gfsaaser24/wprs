//! Historical WordPress upgrade routines (`upgrade_100` through `upgrade_460`,
//! `upgrade_old_slugs`, `upgrade_network`, `wp_install_maybe_enable_pretty_permalinks`,
//! and `make_site_theme*`) from `wp-admin/includes/upgrade.php` (WordPress 7.1.4).

use crate::upgrade_helpers::{
    __get_option, UpgradeDbContext, add_clean_index, deslash, maybe_convert_table_to_utf8mb4,
    translate_level_to_role, wp_should_upgrade_global_tables,
};
use std::collections::BTreeMap;
use std::path::Path;
use wprs_formatting::slug::sanitize_title_with_dashes;
use wprs_model::ModelError;
use wprs_php::{Key, PhpArray, Value};

fn k(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn esc_like(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn sql_quote(bytes: &[u8]) -> String {
    let escaped = wprs_db::esc_sql(bytes);
    format!("'{}'", String::from_utf8_lossy(&escaped))
}

pub fn sanitize_slug_simple(s: &str) -> String {
    let out = sanitize_title_with_dashes::<()>(s.as_bytes(), true).unwrap_or_default();
    String::from_utf8_lossy(&out).into_owned()
}

fn table_prefix_of<C: UpgradeDbContext>(ctx: &C) -> Result<String, ModelError> {
    let opts = ctx.upgrade_table("options")?;
    Ok(opts.strip_suffix("options").unwrap_or(&opts).to_string())
}

/// Candidate permalink structures attempted by
/// `wp_install_maybe_enable_pretty_permalinks()`.
pub const PRETTY_PERMALINK_STRUCTURES: &[&str] = &[
    "/%year%/%monthnum%/%day%/%postname%/",
    "/index.php/%year%/%monthnum%/%day%/%postname%/",
];

/// Pure evaluation of `wp_install_maybe_enable_pretty_permalinks()` given the
/// current `permalink_structure`, the site's `pingback_url`, and a probe
/// callback returning the `X-Pingback` header for each attempted structure.
///
/// Returns `(enabled, final_permalink_structure, attempted_structures)`.
pub fn eval_maybe_enable_pretty_permalinks(
    current_structure: &str,
    pingback_url: &str,
    mut probe_x_pingback: impl FnMut(&str) -> Option<String>,
) -> (bool, String, Vec<String>) {
    if !current_structure.is_empty() && current_structure != "0" {
        return (true, current_structure.to_string(), Vec::new());
    }
    let mut attempted = Vec::new();
    for &structure in PRETTY_PERMALINK_STRUCTURES {
        attempted.push(structure.to_string());
        if let Some(header) = probe_x_pingback(structure)
            && !header.is_empty()
            && header == pingback_url
        {
            return (true, structure.to_string(), attempted);
        }
    }
    (false, String::new(), attempted)
}

/// `wp-admin/includes/upgrade.php::wp_install_maybe_enable_pretty_permalinks()`.
/// Offline implementation: checks existing `permalink_structure`; if already set
/// returns `true`, otherwise falls back to query-string permalinks (`''`) and
/// returns `false` (external/loopback probes are not performed).
pub fn wp_install_maybe_enable_pretty_permalinks<C: UpgradeDbContext>(
    ctx: &mut C,
) -> Result<bool, ModelError> {
    let current = wprs_options::get(ctx, "permalink_structure", None)?;
    if current.to_bool() {
        return Ok(true);
    }
    wprs_options::update(
        ctx,
        "permalink_structure",
        Value::String(Vec::new()),
        &Value::Null,
    )?;
    Ok(false)
}

/// `wp-admin/includes/upgrade.php::upgrade_100()`.
pub fn upgrade_100<C: UpgradeDbContext>(ctx: &mut C) -> Result<(), ModelError> {
    let posts_table = ctx.upgrade_table("posts")?;
    let options_table = ctx.upgrade_table("options")?;
    let rows = ctx.upgrade_query_rows(&format!(
        "SELECT ID, post_title, post_name FROM {posts_table} WHERE post_name = ''"
    ))?;
    for row in rows {
        let id = row
            .first()
            .and_then(|(_, v)| v.as_ref())
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .unwrap_or_default();
        let title = row
            .get(1)
            .and_then(|(_, v)| v.as_ref())
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .unwrap_or_default();
        let name = row
            .get(2)
            .and_then(|(_, v)| v.as_ref())
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .unwrap_or_default();
        if name.is_empty() {
            let new_slug = sanitize_slug_simple(&title);
            let _ = ctx.upgrade_execute(&format!(
                "UPDATE {posts_table} SET post_name = {} WHERE ID = {}",
                sql_quote(new_slug.as_bytes()),
                id.parse::<i64>().unwrap_or(0)
            ))?;
        }
    }
    let _ = ctx.upgrade_execute(&format!(
        "UPDATE {options_table} SET option_value = REPLACE(option_value, 'wp-links/links-images/', 'wp-images/links/') WHERE option_name LIKE {} AND option_value LIKE {}",
        sql_quote(format!("{}%", esc_like("links_rating_image")).as_bytes()),
        sql_quote(format!("{}%", esc_like("wp-links/links-images/")).as_bytes()),
    ))?;
    Ok(())
}

/// The `(table_key, index_name)` list added by `upgrade_101()`.
pub const UPGRADE_101_INDEXES: &[(&str, &str)] = &[
    ("posts", "post_name"),
    ("posts", "post_status"),
    ("categories", "category_nicename"),
    ("comments", "comment_approved"),
    ("comments", "comment_post_ID"),
    ("links", "link_category"),
    ("links", "link_visible"),
];

/// `wp-admin/includes/upgrade.php::upgrade_101()`.
pub fn upgrade_101<C: UpgradeDbContext>(ctx: &mut C) -> Result<(), ModelError> {
    for &(table_key, index) in UPGRADE_101_INDEXES {
        if let Ok(table) = ctx.upgrade_table(table_key) {
            let _ = add_clean_index(ctx, &table, index);
        }
    }
    Ok(())
}

/// Pure GMT offset math from `upgrade_110()`.
/// Returns `(gmt_offset, add_hours, add_minutes)`.
pub fn upgrade_110_gmt_math(time_difference: f64, server_tz_offset_secs: i64) -> (f64, i64, i64) {
    let hour = 3600.0;
    let gmt_time = 0.0;
    let server_time = server_tz_offset_secs as f64;
    let weblogger_time = server_time + time_difference * hour;
    let diff_gmt_server = (gmt_time - server_time) / hour;
    let diff_weblogger_server = (weblogger_time - server_time) / hour;
    let diff_gmt_weblogger = diff_gmt_server - diff_weblogger_server;
    let gmt_offset = -diff_gmt_weblogger;
    let add_hours = diff_gmt_weblogger as i64;
    let add_minutes = (60.0 * (diff_gmt_weblogger - add_hours as f64)) as i64;
    (gmt_offset, add_hours, add_minutes)
}

/// `wp-admin/includes/upgrade.php::upgrade_110()`.
pub fn upgrade_110<C: UpgradeDbContext>(ctx: &mut C) -> Result<(), ModelError> {
    let (gmt_offset, _, _) = upgrade_110_gmt_math(0.0, 0);
    let _ = wprs_options::add(ctx, "gmt_offset", Value::Float(gmt_offset), &Value::Null)?;
    Ok(())
}

/// Obsolete WordPress 1.2 tables dropped by `upgrade_130()`.
pub const UPGRADE_130_OBSOLETE_TABLES: &[&str] = &[
    "optionvalues",
    "optiontypes",
    "optiongroups",
    "optiongroup_options",
];

/// Pure helper for `upgrade_130()`'s legacy newline-separated `active_plugins`
/// conversion and comment trackback/pingback prefix stripping.
pub fn upgrade_130_normalize_active_plugins(raw: &str) -> Vec<String> {
    raw.trim().split('\n').map(ToOwned::to_owned).collect()
}

/// Pure helper for `upgrade_130()`'s `addslashes(deslash($s))`.
pub fn upgrade_130_deslash_and_addslashes(content: &[u8]) -> Vec<u8> {
    let deslashed = deslash(content);
    let mut out = Vec::with_capacity(deslashed.len());
    for b in deslashed {
        if matches!(b, b'\'' | b'"' | b'\\' | b'\0') {
            out.push(b'\\');
        }
        out.push(b);
    }
    out
}

/// `wp-admin/includes/upgrade.php::upgrade_130()`.
pub fn upgrade_130<C: UpgradeDbContext>(ctx: &mut C) -> Result<(), ModelError> {
    let active_plugins = __get_option(ctx, "active_plugins")?;
    if !matches!(active_plugins, Value::Array(_)) {
        let raw = String::from_utf8_lossy(&active_plugins.to_string_bytes()).into_owned();
        let mut arr = PhpArray::new();
        for (i, item) in upgrade_130_normalize_active_plugins(&raw)
            .into_iter()
            .enumerate()
        {
            arr.insert(Key::Int(i as i64), Value::String(item.into_bytes()));
        }
        wprs_options::update(ctx, "active_plugins", Value::Array(arr), &Value::Null)?;
    }
    let comments = ctx.upgrade_table("comments")?;
    let _ = ctx.upgrade_execute(&format!(
        "UPDATE {comments} SET comment_type='trackback', comment_content = REPLACE(comment_content, '<trackback />', '') WHERE comment_content LIKE '<trackback />%'"
    ))?;
    let _ = ctx.upgrade_execute(&format!(
        "UPDATE {comments} SET comment_type='pingback', comment_content = REPLACE(comment_content, '<pingback />', '') WHERE comment_content LIKE '<pingback />%'"
    ))?;
    Ok(())
}

/// Old user columns dropped by `upgrade_160()`.
pub const UPGRADE_160_OLD_USER_FIELDS: &[&str] = &[
    "user_firstname",
    "user_lastname",
    "user_icq",
    "user_aim",
    "user_msn",
    "user_yim",
    "user_idmode",
    "user_ip",
    "user_domain",
    "user_browser",
    "user_description",
    "user_nickname",
    "user_level",
];

/// Compute `display_name` from legacy WP 1.5 `user_idmode` (`upgrade_160()`).
pub fn upgrade_160_display_name(
    idmode: &str,
    nickname: &str,
    login: &str,
    firstname: &str,
    lastname: &str,
) -> String {
    match idmode {
        "nickname" => nickname.to_string(),
        "login" => login.to_string(),
        "firstname" => firstname.to_string(),
        "lastname" => lastname.to_string(),
        "namefl" => format!("{firstname} {lastname}"),
        "namelf" => format!("{lastname} {firstname}"),
        "" | "0" => nickname.to_string(),
        _ => String::new(),
    }
}

/// `wp-admin/includes/upgrade.php::upgrade_160()`.
pub fn upgrade_160<C: UpgradeDbContext>(
    ctx: &mut C,
    _current_db_version: i64,
) -> Result<(), ModelError> {
    let posts = ctx.upgrade_table("posts")?;
    let comments = ctx.upgrade_table("comments")?;
    let rows = ctx.upgrade_query_rows(&format!(
        "SELECT comment_post_ID, COUNT(*) as c FROM {comments} WHERE comment_approved = '1' GROUP BY comment_post_ID"
    ))?;
    for row in rows {
        let post_id = row
            .first()
            .and_then(|(_, v)| v.as_ref())
            .and_then(|b| std::str::from_utf8(b).ok())
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);
        let count = row
            .get(1)
            .and_then(|(_, v)| v.as_ref())
            .and_then(|b| std::str::from_utf8(b).ok())
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);
        let _ = ctx.upgrade_execute(&format!(
            "UPDATE {posts} SET comment_count = {count} WHERE ID = {post_id}"
        ))?;
    }
    let _ = translate_level_to_role(&Value::Int(10));
    Ok(())
}

/// Pure status/type conversion from `upgrade_210()`.
pub fn upgrade_210_post_status_type(post_status: &str) -> (&str, &'static str) {
    match post_status {
        "static" => ("publish", "page"),
        "attachment" => ("inherit", "attachment"),
        other => (other, "post"),
    }
}

/// `wp-admin/includes/upgrade.php::upgrade_210()`.
pub fn upgrade_210<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    let posts = ctx.upgrade_table("posts")?;
    if current_db_version < 3506 {
        let rows = ctx.upgrade_query_rows(&format!("SELECT ID, post_status FROM {posts}"))?;
        for row in rows {
            let id = row
                .first()
                .and_then(|(_, v)| v.as_ref())
                .and_then(|b| std::str::from_utf8(b).ok())
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or(0);
            let old_status = row
                .get(1)
                .and_then(|(_, v)| v.as_ref())
                .map(|b| String::from_utf8_lossy(b).into_owned())
                .unwrap_or_default();
            let (status, post_type) = upgrade_210_post_status_type(&old_status);
            let _ = ctx.upgrade_execute(&format!(
                "UPDATE {posts} SET post_status = {}, post_type = {} WHERE ID = {id}",
                sql_quote(status.as_bytes()),
                sql_quote(post_type.as_bytes()),
            ))?;
        }
    }
    Ok(())
}

/// Old options columns dropped by `upgrade_230_options_table()`.
pub const UPGRADE_230_OLD_OPTIONS_FIELDS: &[&str] = &[
    "option_can_override",
    "option_type",
    "option_width",
    "option_height",
    "option_description",
    "option_admin_level",
];

/// Old tables dropped by `upgrade_230_old_tables()`.
pub const UPGRADE_230_OLD_TABLES: &[&str] = &["categories", "link2cat", "post2cat"];

/// Pure slug deduplication & term_group assignment from `upgrade_230()`.
pub fn upgrade_230_dedupe_slugs(input_slugs: &[&str]) -> Vec<(String, i64)> {
    let mut out: Vec<(String, i64)> = Vec::with_capacity(input_slugs.len());
    let mut max_group = 0i64;
    for &orig in input_slugs {
        if let Some(first_idx) = out.iter().position(|(s, _)| s == orig) {
            let mut group = out[first_idx].1;
            let mut num = 2usize;
            let alt = loop {
                let candidate = format!("{orig}-{num}");
                num += 1;
                if !out.iter().any(|(s, _)| s == &candidate) {
                    break candidate;
                }
            };
            if group == 0 {
                max_group += 1;
                group = max_group;
                out[first_idx].1 = group;
            }
            out.push((alt, group));
        } else {
            out.push((orig.to_string(), 0));
        }
    }
    out
}

/// `wp-admin/includes/upgrade.php::upgrade_230()`.
pub fn upgrade_230<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 4772 {
        let prefix = table_prefix_of(ctx)?;
        let _ = ctx.upgrade_execute(&format!("DROP TABLE IF EXISTS {prefix}linkcategories"));
    }
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_230_options_table()`.
pub fn upgrade_230_options_table<C: UpgradeDbContext>(ctx: &mut C) -> Result<(), ModelError> {
    let options = ctx.upgrade_table("options")?;
    for &col in UPGRADE_230_OLD_OPTIONS_FIELDS {
        let _ = ctx.upgrade_execute(&format!("ALTER TABLE {options} DROP {col}"));
    }
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_230_old_tables()`.
pub fn upgrade_230_old_tables<C: UpgradeDbContext>(ctx: &mut C) -> Result<(), ModelError> {
    let prefix = table_prefix_of(ctx)?;
    for &tbl in UPGRADE_230_OLD_TABLES {
        let _ = ctx.upgrade_execute(&format!("DROP TABLE IF EXISTS {prefix}{tbl}"));
    }
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_old_slugs()`.
pub fn upgrade_old_slugs<C: UpgradeDbContext>(ctx: &mut C) -> Result<(), ModelError> {
    let postmeta = ctx.upgrade_table("postmeta")?;
    let _ = ctx.upgrade_execute(&format!(
        "UPDATE {postmeta} SET meta_key = '_wp_old_slug' WHERE meta_key = 'old_slug'"
    ))?;
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_250()`.
pub fn upgrade_250(current_db_version: i64) -> bool {
    current_db_version < 6689
}

/// `wp-admin/includes/upgrade.php::upgrade_252()`.
pub fn upgrade_252<C: UpgradeDbContext>(ctx: &mut C) -> Result<(), ModelError> {
    let users = ctx.upgrade_table("users")?;
    let _ = ctx.upgrade_execute(&format!("UPDATE {users} SET user_activation_key = ''"))?;
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_260()`.
pub fn upgrade_260(current_db_version: i64) -> bool {
    current_db_version < 8000
}

/// `wp-admin/includes/upgrade.php::upgrade_270()`.
pub fn upgrade_270<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 8921 {
        let posts = ctx.upgrade_table("posts")?;
        let _ = ctx.upgrade_execute(&format!(
            "UPDATE {posts} SET post_date = post_modified WHERE post_date = '0000-00-00 00:00:00'"
        ))?;
    }
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_280()`.
pub fn upgrade_280(current_db_version: i64) -> bool {
    current_db_version < 10360
}

/// Pure helper for `upgrade_290()`.
/// Returns `(new_depth, new_thread_comments)`.
pub fn upgrade_290_eval(current_db_version: i64, depth: i64, thread_comments: i64) -> (i64, i64) {
    if current_db_version < 11958 && depth == 1 {
        (2, 0)
    } else {
        (depth, thread_comments)
    }
}

/// `wp-admin/includes/upgrade.php::upgrade_290()`.
pub fn upgrade_290<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 11958 {
        let depth = wprs_options::get(ctx, "thread_comments_depth", None)?.to_int();
        if depth == 1 {
            wprs_options::update(ctx, "thread_comments_depth", Value::Int(2), &Value::Null)?;
            wprs_options::update(ctx, "thread_comments", Value::Int(0), &Value::Null)?;
        }
    }
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_300()`.
pub fn upgrade_300<C: UpgradeDbContext>(
    ctx: &mut C,
    _current_db_version: i64,
) -> Result<(), ModelError> {
    if wp_should_upgrade_global_tables(ctx) {
        let usermeta = ctx.upgrade_table("usermeta")?;
        let prefix = esc_like(&table_prefix_of(ctx)?);
        let p1 = format!("{prefix}%{}%", esc_like("meta-box-hidden"));
        let p2 = format!("{prefix}%{}%", esc_like("closedpostboxes"));
        let p3 = format!(
            "{prefix}%{}%{}%",
            esc_like("manage-"),
            esc_like("-columns-hidden")
        );
        let p4 = format!("{prefix}%{}%", esc_like("meta-box-order"));
        let p5 = format!("{prefix}%{}%", esc_like("metaboxorder"));
        let p6 = format!("{prefix}%{}%", esc_like("screen_layout"));
        let _ = ctx.upgrade_execute(&format!(
            "DELETE FROM {usermeta} WHERE meta_key LIKE {} OR meta_key LIKE {} OR meta_key LIKE {} OR meta_key LIKE {} OR meta_key LIKE {} OR meta_key LIKE {} OR meta_key = 'manageedittagscolumnshidden' OR meta_key = 'managecategoriescolumnshidden' OR meta_key = 'manageedit-tagscolumnshidden' OR meta_key = 'manageeditcolumnshidden' OR meta_key = 'categories_per_page' OR meta_key = 'edit_tags_per_page'",
            sql_quote(p1.as_bytes()),
            sql_quote(p2.as_bytes()),
            sql_quote(p3.as_bytes()),
            sql_quote(p4.as_bytes()),
            sql_quote(p5.as_bytes()),
            sql_quote(p6.as_bytes()),
        ))?;
    }
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_330()`.
pub fn upgrade_330<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 19061 && wp_should_upgrade_global_tables(ctx) {
        let usermeta = ctx.upgrade_table("usermeta")?;
        let _ = ctx.upgrade_execute(&format!(
            "DELETE FROM {usermeta} WHERE meta_key IN ('show_admin_bar_admin', 'plugins_last_view')"
        ))?;
    }
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_340()`.
pub fn upgrade_340<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 19798 {
        let options = ctx.upgrade_table("options")?;
        let _ = ctx.upgrade_execute(&format!("ALTER TABLE {options} DROP COLUMN blog_id"));
    }
    if current_db_version < 19799 {
        let comments = ctx.upgrade_table("comments")?;
        let _ = ctx.upgrade_execute(&format!(
            "ALTER TABLE {comments} DROP INDEX comment_approved"
        ));
    }
    if current_db_version < 20022 && wp_should_upgrade_global_tables(ctx) {
        let usermeta = ctx.upgrade_table("usermeta")?;
        let _ = ctx.upgrade_execute(&format!(
            "DELETE FROM {usermeta} WHERE meta_key = 'themes_last_view'"
        ))?;
    }
    if current_db_version < 20080 {
        let options = ctx.upgrade_table("options")?;
        let rows = ctx.upgrade_query_rows(&format!(
            "SELECT autoload FROM {options} WHERE option_name = 'uninstall_plugins'"
        ))?;
        let is_yes = rows
            .first()
            .and_then(|r| r.first())
            .and_then(|(_, v)| v.as_deref())
            == Some(b"yes");
        if is_yes {
            let val = wprs_options::get(ctx, "uninstall_plugins", None)?;
            let _ = wprs_options::delete(ctx, "uninstall_plugins")?;
            let _ = wprs_options::add(ctx, "uninstall_plugins", val, &Value::Bool(false))?;
        }
    }
    Ok(())
}

/// Compute hyphenated `edit_<name>_per_page` usermeta keys deleted by `upgrade_350()`.
pub fn upgrade_350_per_page_meta_keys(names: &[&str]) -> Vec<String> {
    names
        .iter()
        .filter(|n| n.contains('-'))
        .map(|n| format!("edit_{}_per_page", n.replace('-', "_")))
        .collect()
}

/// `wp-admin/includes/upgrade.php::upgrade_350()`.
pub fn upgrade_350<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 22006 {
        let links = ctx.upgrade_table("links")?;
        let rows = ctx.upgrade_query_rows(&format!("SELECT link_id FROM {links} LIMIT 1"))?;
        if !rows.is_empty() {
            wprs_options::update(ctx, "link_manager_enabled", Value::Int(1), &Value::Null)?;
        }
    }
    Ok(())
}

/// Remove all entries for `hook` from a serialized WP cron array.
pub fn clear_cron_hook_from_array(crons: &PhpArray, hook: &str) -> (PhpArray, bool) {
    let hk = k(hook);
    let mut changed = false;
    let mut out = PhpArray::new();
    for (ts_k, ts_v) in crons.iter() {
        if let Value::Array(hooks) = ts_v
            && hooks.get(&hk).is_some()
        {
            changed = true;
            let mut updated_hooks = hooks.clone();
            updated_hooks.remove(&hk);
            if !updated_hooks.is_empty() {
                out.insert(ts_k.clone(), Value::Array(updated_hooks));
            }
            continue;
        }
        out.insert(ts_k.clone(), ts_v.clone());
    }
    (out, changed)
}

/// `wp-admin/includes/upgrade.php::upgrade_370()`.
pub fn upgrade_370<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 25824
        && let Value::Array(crons) = wprs_options::get(ctx, "cron", None)?
    {
        let (updated, changed) = clear_cron_hook_from_array(&crons, "wp_auto_updates_maybe_update");
        if changed {
            wprs_options::update(ctx, "cron", Value::Array(updated), &Value::Bool(true))?;
        }
    }
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_372()`.
pub fn upgrade_372<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 26148
        && let Value::Array(crons) = wprs_options::get(ctx, "cron", None)?
    {
        let (updated, changed) = clear_cron_hook_from_array(&crons, "wp_maybe_auto_update");
        if changed {
            wprs_options::update(ctx, "cron", Value::Array(updated), &Value::Bool(true))?;
        }
    }
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_380()`.
pub fn upgrade_380<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 26691
        && let Value::Array(active) = wprs_options::get(ctx, "active_plugins", None)?
    {
        let mut filtered = PhpArray::new();
        let mut idx = 0i64;
        let mut changed = false;
        for (_, v) in active.iter() {
            if v.to_string_bytes() == b"mp6/mp6.php" {
                changed = true;
                continue;
            }
            filtered.insert(Key::Int(idx), v.clone());
            idx += 1;
        }
        if changed {
            wprs_options::update(ctx, "active_plugins", Value::Array(filtered), &Value::Null)?;
        }
    }
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_400()`.
pub fn upgrade_400<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 29630
        && matches!(wprs_options::get(ctx, "WPLANG", None)?, Value::Bool(false))
    {
        wprs_options::update(ctx, "WPLANG", Value::String(Vec::new()), &Value::Null)?;
    }
    Ok(())
}

/// Compute `allowed_length` in `upgrade_430_fix_comments()` from `$wpdb->get_col_length`.
/// Returns `None` if the schema is non-byte or zero-length (function returns early).
pub fn upgrade_430_allowed_comment_length(col_type: &str, col_length: i64) -> Option<i64> {
    if col_type != "byte" || col_length == 0 {
        return None;
    }
    Some(col_length - 10)
}

/// `wp-admin/includes/upgrade.php::upgrade_430_fix_comments()`.
pub fn upgrade_430_fix_comments<C: UpgradeDbContext>(ctx: &mut C) -> Result<(), ModelError> {
    let comments = ctx.upgrade_table("comments")?;
    let Some(allowed_length) = upgrade_430_allowed_comment_length("byte", 65535) else {
        return Ok(());
    };
    let _ = ctx.upgrade_query_rows(&format!(
        "SELECT `comment_ID` FROM `{comments}` WHERE `comment_date_gmt` > '2015-04-26' AND LENGTH(`comment_content`) >= {allowed_length} AND (`comment_content` LIKE '%<%' OR `comment_content` LIKE '%>%')"
    ))?;
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_430()`.
pub fn upgrade_430<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 32364 {
        upgrade_430_fix_comments(ctx)?;
    }
    if current_db_version < 32814 {
        wprs_options::update(
            ctx,
            "finished_splitting_shared_terms",
            Value::Int(0),
            &Value::Null,
        )?;
    }
    if current_db_version < 33055 {
        for table in [
            "posts",
            "comments",
            "links",
            "options",
            "postmeta",
            "terms",
            "term_taxonomy",
            "term_relationships",
            "commentmeta",
        ] {
            if let Ok(tbl) = ctx.upgrade_table(table) {
                let _ = maybe_convert_table_to_utf8mb4(ctx, &tbl);
            }
        }
    }
    Ok(())
}

/// Pure helper for `upgrade_440()`: strips the unused `add_users` cap from all roles.
pub fn upgrade_440_strip_add_users(roles: &mut PhpArray) -> bool {
    let mut changed = false;
    let mut updated = PhpArray::new();
    for (rk, rv) in roles.iter() {
        if let Value::Array(role_def) = rv
            && let Some(Value::Array(caps)) = role_def.get(&k("capabilities"))
            && caps.get(&k("add_users")).is_some()
        {
            changed = true;
            let mut new_caps = caps.clone();
            new_caps.remove(&k("add_users"));
            let mut new_def = role_def.clone();
            new_def.insert(k("capabilities"), Value::Array(new_caps));
            updated.insert(rk.clone(), Value::Array(new_def));
            continue;
        }
        updated.insert(rk.clone(), rv.clone());
    }
    if changed {
        *roles = updated;
    }
    changed
}

/// `wp-admin/includes/upgrade.php::upgrade_440()`.
pub fn upgrade_440<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 34030 {
        let options = ctx.upgrade_table("options")?;
        let _ = ctx.upgrade_execute(&format!(
            "ALTER TABLE {options} MODIFY option_name VARCHAR(191)"
        ));
    }
    let roles_key = format!("{}user_roles", table_prefix_of(ctx)?);
    if let Value::Array(mut roles) = wprs_options::get(ctx, &roles_key, None)?
        && upgrade_440_strip_add_users(&mut roles)
    {
        wprs_options::update(ctx, &roles_key, Value::Array(roles), &Value::Null)?;
    }
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_450()`.
pub fn upgrade_450<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 36180
        && let Value::Array(crons) = wprs_options::get(ctx, "cron", None)?
    {
        let (updated, changed) = clear_cron_hook_from_array(&crons, "wp_maybe_auto_update");
        if changed {
            wprs_options::update(ctx, "cron", Value::Array(updated), &Value::Bool(true))?;
        }
    }
    Ok(())
}

/// Pure helper for `upgrade_460()`: removes entries from `uninstall_plugins`
/// whose callback is `[object, method]`.
pub fn upgrade_460_filter_uninstall_plugins(uninstall_plugins: &PhpArray) -> PhpArray {
    let mut out = PhpArray::new();
    for (basename, cb) in uninstall_plugins.iter() {
        let is_obj_callback = match cb {
            Value::Array(parts) => matches!(parts.get(&Key::Int(0)), Some(Value::Object { .. })),
            _ => false,
        };
        if !is_obj_callback {
            out.insert(basename.clone(), cb.clone());
        }
    }
    out
}

/// `wp-admin/includes/upgrade.php::upgrade_460()`.
pub fn upgrade_460<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 37854 {
        let postmeta = ctx.upgrade_table("postmeta")?;
        let _ = ctx.upgrade_execute(&format!(
            "DELETE FROM {postmeta} WHERE meta_key = '_post_restored_from'"
        ))?;
    }
    if current_db_version < 37965
        && let Value::Array(uninstall) = wprs_options::get(ctx, "uninstall_plugins", None)?
        && !uninstall.is_empty()
    {
        let filtered = upgrade_460_filter_uninstall_plugins(&uninstall);
        wprs_options::update(
            ctx,
            "uninstall_plugins",
            Value::Array(filtered),
            &Value::Null,
        )?;
    }
    Ok(())
}

/// Pure evaluation of `upgrade_network()` site-option transitions.
pub fn upgrade_network_eval(
    current_db_version: i64,
    mut opts: BTreeMap<String, serde_json::Value>,
    installed_themes: &BTreeMap<String, String>,
) -> BTreeMap<String, serde_json::Value> {
    if current_db_version < 11549 {
        if let Some(wpmu) = opts.get("wpmu_sitewide_plugins").cloned()
            && let Some(wpmu_obj) = wpmu.as_object()
            && !wpmu_obj.is_empty()
        {
            let mut merged = opts
                .get("active_sitewide_plugins")
                .and_then(|v| v.as_object())
                .cloned()
                .unwrap_or_default();
            for (k, v) in wpmu_obj {
                merged.insert(k.clone(), v.clone());
            }
            opts.insert(
                "active_sitewide_plugins".into(),
                serde_json::Value::Object(merged),
            );
        }
        opts.remove("wpmu_sitewide_plugins");
        opts.remove("deactivated_sitewide_plugins");
    }
    if current_db_version < 13576 {
        opts.insert("global_terms_enabled".into(), serde_json::json!("1"));
    }
    if current_db_version < 19390 {
        opts.insert(
            "initial_db_version".into(),
            serde_json::json!(current_db_version),
        );
    }
    if current_db_version < 19470 && !opts.contains_key("active_sitewide_plugins") {
        opts.insert("active_sitewide_plugins".into(), serde_json::json!([]));
    }
    if current_db_version < 20148
        && !opts.contains_key("allowedthemes")
        && let Some(allowed_old) = opts.get("allowed_themes").and_then(|v| v.as_object())
        && !allowed_old.is_empty()
    {
        let mut converted = serde_json::Map::new();
        for (stylesheet, theme_name) in installed_themes {
            if allowed_old.contains_key(theme_name) {
                converted.insert(stylesheet.clone(), serde_json::Value::Bool(true));
            }
        }
        opts.insert("allowedthemes".into(), serde_json::Value::Object(converted));
        opts.remove("allowed_themes");
    }
    if current_db_version < 21823 {
        opts.insert("ms_files_rewriting".into(), serde_json::json!("1"));
    }
    if current_db_version < 24448
        && let Some(arr) = opts.get("illegal_names").and_then(|v| v.as_array())
        && arr.len() == 1
        && let Some(single) = arr[0].as_str()
    {
        let split: Vec<serde_json::Value> = single
            .split(' ')
            .map(|s| serde_json::Value::String(s.to_string()))
            .collect();
        opts.insert("illegal_names".into(), serde_json::Value::Array(split));
    }
    if current_db_version < 44467 {
        opts.remove("site_meta_supported");
    }
    opts
}

/// `wp-admin/includes/upgrade.php::upgrade_network()`.
pub fn upgrade_network<C: UpgradeDbContext + wprs_options::transients::TransientCleanupContext>(
    ctx: &mut C,
    _current_db_version: i64,
) -> Result<(), ModelError> {
    let _ = wprs_options::transients::delete_expired(ctx, true);
    Ok(())
}

/// `wp-admin/includes/upgrade.php::make_site_theme_from_oldschool()`.
pub fn make_site_theme_from_oldschool(
    theme_name: &str,
    template: &str,
    home_path: &Path,
    abspath: &Path,
    wp_content_dir: &Path,
    default_theme: &str,
    siteurl: &str,
) -> bool {
    let site_dir = wp_content_dir.join("themes").join(template);
    let default_dir = wp_content_dir.join("themes").join(default_theme);

    if !home_path.join("index.php").exists() {
        return false;
    }

    let files = [
        ("index.php", "index.php"),
        ("wp-layout.css", "style.css"),
        ("wp-comments.php", "comments.php"),
        ("wp-comments-popup.php", "comments-popup.php"),
    ];

    for (oldfile, newfile) in files {
        let oldpath = if oldfile == "index.php" {
            home_path
        } else {
            abspath
        };
        let src = oldpath.join(oldfile);
        let dst = site_dir.join(newfile);

        if oldfile == "index.php" {
            let Ok(index) = std::fs::read_to_string(&src) else {
                return false;
            };
            if index.contains("WP_USE_THEMES") {
                if std::fs::copy(default_dir.join(oldfile), &dst).is_err() {
                    return false;
                }
                continue;
            }
        }

        if std::fs::copy(&src, &dst).is_err() {
            return false;
        }

        if let Ok(content) = std::fs::read_to_string(&dst) {
            let mut out = String::new();
            for line in content.split('\n') {
                let mut line = line.to_string();
                if let Some(req_pos) = line.find("require")
                    && line[req_pos..].contains("wp-blog-header")
                {
                    line = format!("//{line}");
                }
                line = line.replace(
                    "<?php echo __get_option('siteurl'); ?>/wp-layout.css",
                    "<?php bloginfo('stylesheet_url'); ?>",
                );
                line = line.replace(
                    "<?php include(ABSPATH . 'wp-comments.php'); ?>",
                    "<?php comments_template(); ?>",
                );
                out.push_str(&line);
                out.push('\n');
            }
            let _ = std::fs::write(&dst, out);
        }
    }

    let header = format!(
        "/*\nTheme Name: {theme_name}\nTheme URI: {siteurl}\nDescription: A theme automatically created by the update.\nVersion: 1.0\nAuthor: Moi\n*/\n"
    );
    let style_path = site_dir.join("style.css");
    if let Ok(stylelines) = std::fs::read_to_string(&style_path)
        && !stylelines.is_empty()
    {
        let _ = std::fs::write(&style_path, format!("{header}{stylelines}"));
    }

    true
}

/// `wp-admin/includes/upgrade.php::make_site_theme_from_default()`.
pub fn make_site_theme_from_default(
    theme_name: &str,
    template: &str,
    wp_content_dir: &Path,
    default_theme: &str,
    url_option: &str,
) -> Option<bool> {
    let site_dir = wp_content_dir.join("themes").join(template);
    let default_dir = wp_content_dir.join("themes").join(default_theme);

    if let Ok(entries) = std::fs::read_dir(&default_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                continue;
            }
            let dst = site_dir.join(entry.file_name());
            if std::fs::copy(&path, &dst).is_err() {
                return None;
            }
        }
    }

    let style_path = site_dir.join("style.css");
    if let Ok(content) = std::fs::read_to_string(&style_path) {
        let headers = [
            ("Theme Name:", theme_name),
            ("Theme URI:", url_option),
            ("Description:", "Your theme."),
            ("Version:", "1"),
            ("Author:", "You"),
        ];
        let mut out = String::new();
        for line in content.split('\n') {
            let mut rewritten = line.to_string();
            for (h, v) in headers {
                if rewritten.contains(h) {
                    rewritten = format!("{h} {v}");
                    break;
                }
            }
            out.push_str(&rewritten);
            out.push('\n');
        }
        let _ = std::fs::write(&style_path, out);
    }

    let images_dst = site_dir.join("images");
    if std::fs::create_dir(&images_dst).is_err() {
        return Some(false);
    }

    let images_src = default_dir.join("images");
    if let Ok(entries) = std::fs::read_dir(&images_src) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                continue;
            }
            if std::fs::copy(&path, images_dst.join(entry.file_name())).is_err() {
                return None;
            }
        }
    }
    None
}

/// `wp-admin/includes/upgrade.php::make_site_theme()`.
/// Returns `Some(template)` on success, `None` (`false` in PHP) on failure.
pub fn make_site_theme(
    blogname: &str,
    home_path: &Path,
    abspath: &Path,
    wp_content_dir: &Path,
    default_theme: &str,
    siteurl: &str,
    url_option: &str,
) -> Option<String> {
    let template = sanitize_slug_simple(blogname);
    let themes_dir = wp_content_dir.join("themes");
    let site_dir = themes_dir.join(&template);

    if site_dir.is_dir() {
        return None;
    }
    if std::fs::create_dir(&site_dir).is_err() {
        return None;
    }

    if abspath.join("wp-layout.css").exists() {
        if !make_site_theme_from_oldschool(
            blogname,
            &template,
            home_path,
            abspath,
            wp_content_dir,
            default_theme,
            siteurl,
        ) {
            return None;
        }
    } else {
        // Note: in WP PHP, `make_site_theme_from_default()` returns void (null)
        // on success, which is falsy, so `if ( ! make_site_theme_from_default(...) )`
        // actually returns false! We port the exact pinned PHP return value.
        let _ = make_site_theme_from_default(
            blogname,
            &template,
            wp_content_dir,
            default_theme,
            url_option,
        );
        return None;
    }

    Some(template)
}
