//! Historical WordPress DB upgrade routines (`wp-admin/includes/upgrade.php`
//! `upgrade_230_options_table` .. `upgrade_460`) and role population helpers
//! (`wp-admin/includes/schema.php` `populate_roles_160` .. `populate_roles_300`).
//!
//! Ported from pinned WordPress 7.1.4.

use crate::upgrade_helpers::{
    UpgradeDbContext, maybe_convert_table_to_utf8mb4, wp_should_upgrade_global_tables,
};
use wprs_model::ModelError;
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn str_val(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn user_roles_option_name<C: UpgradeDbContext>(ctx: &C) -> String {
    format!("{}user_roles", ctx.upgrade_prefix())
}

fn load_roles<C: UpgradeDbContext>(ctx: &mut C) -> Result<PhpArray, ModelError> {
    let opt = user_roles_option_name(ctx);
    Ok(match wprs_options::get(ctx, &opt, None)? {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    })
}

fn save_roles<C: UpgradeDbContext>(ctx: &mut C, roles: PhpArray) -> Result<(), ModelError> {
    let opt = user_roles_option_name(ctx);
    wprs_options::update(ctx, &opt, Value::Array(roles), &Value::Null)?;
    Ok(())
}

fn add_role_entry(roles: &mut PhpArray, slug: &str, display_name: &str) {
    if roles.get(&key(slug)).is_some() {
        return;
    }
    let mut entry = PhpArray::new();
    entry.insert(key("name"), str_val(display_name));
    entry.insert(key("capabilities"), Value::Array(PhpArray::new()));
    roles.insert(key(slug), Value::Array(entry));
}

fn add_role_caps(roles: &mut PhpArray, slug: &str, caps: &[&str]) {
    let Some(Value::Array(mut entry)) = roles.get(&key(slug)).cloned() else {
        return;
    };
    let mut cap_map = match entry.get(&key("capabilities")).cloned() {
        Some(Value::Array(a)) => a,
        _ => PhpArray::new(),
    };
    for cap in caps {
        cap_map.insert(key(cap), Value::Bool(true));
    }
    entry.insert(key("capabilities"), Value::Array(cap_map));
    roles.insert(key(slug), Value::Array(entry));
}

/// `wp-admin/includes/schema.php::populate_roles_160()`.
pub fn populate_roles_160<C: UpgradeDbContext>(ctx: &mut C) -> Result<(), ModelError> {
    let mut roles = load_roles(ctx)?;
    add_role_entry(&mut roles, "administrator", "Administrator");
    add_role_entry(&mut roles, "editor", "Editor");
    add_role_entry(&mut roles, "author", "Author");
    add_role_entry(&mut roles, "contributor", "Contributor");
    add_role_entry(&mut roles, "subscriber", "Subscriber");

    add_role_caps(
        &mut roles,
        "administrator",
        &[
            "switch_themes",
            "edit_themes",
            "activate_plugins",
            "edit_plugins",
            "edit_users",
            "edit_files",
            "manage_options",
            "moderate_comments",
            "manage_categories",
            "manage_links",
            "upload_files",
            "import",
            "unfiltered_html",
            "edit_posts",
            "edit_others_posts",
            "edit_published_posts",
            "publish_posts",
            "edit_pages",
            "read",
            "level_10",
            "level_9",
            "level_8",
            "level_7",
            "level_6",
            "level_5",
            "level_4",
            "level_3",
            "level_2",
            "level_1",
            "level_0",
        ],
    );

    add_role_caps(
        &mut roles,
        "editor",
        &[
            "moderate_comments",
            "manage_categories",
            "manage_links",
            "upload_files",
            "unfiltered_html",
            "edit_posts",
            "edit_others_posts",
            "edit_published_posts",
            "publish_posts",
            "edit_pages",
            "read",
            "level_7",
            "level_6",
            "level_5",
            "level_4",
            "level_3",
            "level_2",
            "level_1",
            "level_0",
        ],
    );

    add_role_caps(
        &mut roles,
        "author",
        &[
            "upload_files",
            "edit_posts",
            "edit_published_posts",
            "publish_posts",
            "read",
            "level_2",
            "level_1",
            "level_0",
        ],
    );

    add_role_caps(
        &mut roles,
        "contributor",
        &["edit_posts", "read", "level_1", "level_0"],
    );

    add_role_caps(&mut roles, "subscriber", &["read", "level_0"]);

    save_roles(ctx, roles)
}

/// `wp-admin/includes/schema.php::populate_roles_210()`.
pub fn populate_roles_210<C: UpgradeDbContext>(ctx: &mut C) -> Result<(), ModelError> {
    let mut roles = load_roles(ctx)?;
    for slug in ["administrator", "editor"] {
        add_role_caps(
            &mut roles,
            slug,
            &[
                "edit_others_pages",
                "edit_published_pages",
                "publish_pages",
                "delete_pages",
                "delete_others_pages",
                "delete_published_pages",
                "delete_posts",
                "delete_others_posts",
                "delete_published_posts",
                "delete_private_posts",
                "edit_private_posts",
                "read_private_posts",
                "delete_private_pages",
                "edit_private_pages",
                "read_private_pages",
            ],
        );
    }
    add_role_caps(
        &mut roles,
        "administrator",
        &["delete_users", "create_users"],
    );
    add_role_caps(
        &mut roles,
        "author",
        &["delete_posts", "delete_published_posts"],
    );
    add_role_caps(&mut roles, "contributor", &["delete_posts"]);
    save_roles(ctx, roles)
}

/// `wp-admin/includes/schema.php::populate_roles_230()`.
pub fn populate_roles_230<C: UpgradeDbContext>(ctx: &mut C) -> Result<(), ModelError> {
    let mut roles = load_roles(ctx)?;
    add_role_caps(&mut roles, "administrator", &["unfiltered_upload"]);
    save_roles(ctx, roles)
}

/// `wp-admin/includes/schema.php::populate_roles_250()`.
pub fn populate_roles_250<C: UpgradeDbContext>(ctx: &mut C) -> Result<(), ModelError> {
    let mut roles = load_roles(ctx)?;
    add_role_caps(&mut roles, "administrator", &["edit_dashboard"]);
    save_roles(ctx, roles)
}

/// `wp-admin/includes/schema.php::populate_roles_260()`.
pub fn populate_roles_260<C: UpgradeDbContext>(ctx: &mut C) -> Result<(), ModelError> {
    let mut roles = load_roles(ctx)?;
    add_role_caps(
        &mut roles,
        "administrator",
        &["update_plugins", "delete_plugins"],
    );
    save_roles(ctx, roles)
}

/// `wp-admin/includes/schema.php::populate_roles_270()`.
pub fn populate_roles_270<C: UpgradeDbContext>(ctx: &mut C) -> Result<(), ModelError> {
    let mut roles = load_roles(ctx)?;
    add_role_caps(
        &mut roles,
        "administrator",
        &["install_plugins", "update_themes"],
    );
    save_roles(ctx, roles)
}

/// `wp-admin/includes/schema.php::populate_roles_280()`.
pub fn populate_roles_280<C: UpgradeDbContext>(ctx: &mut C) -> Result<(), ModelError> {
    let mut roles = load_roles(ctx)?;
    add_role_caps(&mut roles, "administrator", &["install_themes"]);
    save_roles(ctx, roles)
}

/// `wp-admin/includes/schema.php::populate_roles_300()`.
pub fn populate_roles_300<C: UpgradeDbContext>(ctx: &mut C) -> Result<(), ModelError> {
    let mut roles = load_roles(ctx)?;
    add_role_caps(
        &mut roles,
        "administrator",
        &[
            "update_core",
            "list_users",
            "remove_users",
            "promote_users",
            "edit_theme_options",
            "delete_themes",
            "export",
        ],
    );
    save_roles(ctx, roles)
}

fn clear_cron_hook_empty_args<C: UpgradeDbContext>(
    ctx: &mut C,
    hook_name: &str,
) -> Result<(), ModelError> {
    let Value::Array(mut crons) = wprs_options::get(ctx, "cron", None)? else {
        return Ok(());
    };
    let hk = key(hook_name);
    let empty_sig = key("40cd750bba9870f18aada2478b24840a");
    let timestamps: Vec<Key> = crons.iter().map(|(k, _)| k.clone()).collect();
    let mut changed = false;
    for ts in timestamps {
        let Some(Value::Array(mut hooks)) = crons.get(&ts).cloned() else {
            continue;
        };
        if let Some(Value::Array(mut sigs)) = hooks.get(&hk).cloned()
            && sigs.remove(&empty_sig).is_some()
        {
            changed = true;
            if sigs.is_empty() {
                hooks.remove(&hk);
            } else {
                hooks.insert(hk.clone(), Value::Array(sigs));
            }
            if hooks.is_empty() {
                crons.remove(&ts);
            } else {
                crons.insert(ts, Value::Array(hooks));
            }
        }
    }
    if changed {
        crons.insert(key("version"), Value::Int(2));
        wprs_options::update(ctx, "cron", Value::Array(crons), &Value::Bool(true))?;
    }
    Ok(())
}

fn schedule_single_empty_args<C: UpgradeDbContext>(
    ctx: &mut C,
    timestamp: i64,
    hook_name: &str,
) -> Result<(), ModelError> {
    let mut crons = match wprs_options::get(ctx, "cron", None)? {
        Value::Array(a) => a,
        _ => {
            let mut a = PhpArray::new();
            a.insert(key("version"), Value::Int(2));
            a
        }
    };
    let hk = key(hook_name);
    let empty_sig = key("40cd750bba9870f18aada2478b24840a");
    let mut entry = PhpArray::new();
    entry.insert(key("schedule"), Value::Bool(false));
    entry.insert(key("args"), Value::Array(PhpArray::new()));
    let mut at_time = match crons.get(&Key::Int(timestamp)) {
        Some(Value::Array(a)) => a.clone(),
        _ => PhpArray::new(),
    };
    let mut at_hook = match at_time.get(&hk) {
        Some(Value::Array(a)) => a.clone(),
        _ => PhpArray::new(),
    };
    at_hook.insert(empty_sig, Value::Array(entry));
    at_time.insert(hk, Value::Array(at_hook));
    crons.insert(Key::Int(timestamp), Value::Array(at_time));
    crons.insert(key("version"), Value::Int(2));
    wprs_options::update(ctx, "cron", Value::Array(crons), &Value::Bool(true))?;
    Ok(())
}

fn esc_like(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

fn sql_str_literal(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        match ch {
            '\'' => out.push_str("\\'"),
            '\\' => out.push_str("\\\\"),
            _ => out.push(ch),
        }
    }
    out.push('\'');
    out
}

/// `wp-admin/includes/upgrade.php::upgrade_230_options_table()`.
pub fn upgrade_230_options_table<C: UpgradeDbContext>(ctx: &mut C) -> Result<(), ModelError> {
    let options = ctx.upgrade_table("options")?;
    for old in [
        "option_can_override",
        "option_type",
        "option_width",
        "option_height",
        "option_description",
        "option_admin_level",
    ] {
        let _ = ctx.upgrade_execute(&format!("ALTER TABLE {options} DROP {old}"));
    }
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_230_old_tables()`.
pub fn upgrade_230_old_tables<C: UpgradeDbContext>(ctx: &mut C) -> Result<(), ModelError> {
    let prefix = ctx.upgrade_prefix().to_owned();
    for tbl in ["categories", "link2cat", "post2cat"] {
        let _ = ctx.upgrade_execute(&format!("DROP TABLE IF EXISTS {prefix}{tbl}"))?;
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
pub fn upgrade_250<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 6689 {
        populate_roles_250(ctx)?;
    }
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_252()`.
pub fn upgrade_252<C: UpgradeDbContext>(ctx: &mut C) -> Result<(), ModelError> {
    let users = ctx.upgrade_table("users")?;
    let _ = ctx.upgrade_execute(&format!("UPDATE {users} SET user_activation_key = ''"))?;
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_260()`.
pub fn upgrade_260<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 8000 {
        populate_roles_260(ctx)?;
    }
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_270()`.
pub fn upgrade_270<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 8980 {
        populate_roles_270(ctx)?;
    }
    if current_db_version < 8921 {
        let posts = ctx.upgrade_table("posts")?;
        let _ = ctx.upgrade_execute(&format!(
            "UPDATE {posts} SET post_date = post_modified WHERE post_date = '0000-00-00 00:00:00'"
        ));
    }
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_280()`.
pub fn upgrade_280<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 10360 {
        populate_roles_280(ctx)?;
    }
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_290()`.
pub fn upgrade_290<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 11958
        && wprs_options::get(ctx, "thread_comments_depth", None)?.to_int() == 1
    {
        wprs_options::update(ctx, "thread_comments_depth", Value::Int(2), &Value::Null)?;
        wprs_options::update(ctx, "thread_comments", Value::Int(0), &Value::Null)?;
    }
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_300()`.
pub fn upgrade_300<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 15093 {
        populate_roles_300(ctx)?;
    }
    if wp_should_upgrade_global_tables(ctx) {
        let usermeta = ctx.upgrade_table("usermeta")?;
        let pref = esc_like(ctx.upgrade_prefix());
        let p1 = sql_str_literal(&format!("{pref}%{}%", esc_like("meta-box-hidden")));
        let p2 = sql_str_literal(&format!("{pref}%{}%", esc_like("closedpostboxes")));
        let p3 = sql_str_literal(&format!(
            "{pref}%{}%{}%",
            esc_like("manage-"),
            esc_like("-columns-hidden")
        ));
        let p4 = sql_str_literal(&format!("{pref}%{}%", esc_like("meta-box-order")));
        let p5 = sql_str_literal(&format!("{pref}%{}%", esc_like("metaboxorder")));
        let p6 = sql_str_literal(&format!("{pref}%{}%", esc_like("screen_layout")));
        let sql = format!(
            "DELETE FROM {usermeta} \
             WHERE meta_key LIKE {p1} \
             OR meta_key LIKE {p2} \
             OR meta_key LIKE {p3} \
             OR meta_key LIKE {p4} \
             OR meta_key LIKE {p5} \
             OR meta_key LIKE {p6} \
             OR meta_key = 'manageedittagscolumnshidden' \
             OR meta_key = 'managecategoriescolumnshidden' \
             OR meta_key = 'manageedit-tagscolumnshidden' \
             OR meta_key = 'manageeditcolumnshidden' \
             OR meta_key = 'categories_per_page' \
             OR meta_key = 'edit_tags_per_page'"
        );
        let _ = ctx.upgrade_execute(&sql)?;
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
    let options = ctx.upgrade_table("options")?;
    let comments = ctx.upgrade_table("comments")?;
    if current_db_version < 19798 {
        let _ = ctx.upgrade_execute(&format!("ALTER TABLE {options} DROP COLUMN blog_id"));
    }
    if current_db_version < 19799 {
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
        let rows = ctx.upgrade_query_rows(&format!(
            "SELECT autoload FROM {options} WHERE option_name = 'uninstall_plugins' LIMIT 1"
        ))?;
        let is_yes = rows
            .first()
            .and_then(|r| r.first())
            .and_then(|(_, v)| v.as_deref())
            .is_some_and(|b| b == b"yes");
        if is_yes {
            let val = wprs_options::get(ctx, "uninstall_plugins", None)?;
            wprs_options::delete(ctx, "uninstall_plugins")?;
            wprs_options::add(ctx, "uninstall_plugins", val, &Value::Bool(false))?;
        }
    }
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_350()`.
pub fn upgrade_350<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 22006 {
        let links = ctx.upgrade_table("links")?;
        let has_links = !ctx
            .upgrade_query_rows(&format!("SELECT link_id FROM {links} LIMIT 1"))?
            .is_empty();
        if has_links {
            wprs_options::update(ctx, "link_manager_enabled", Value::Int(1), &Value::Null)?;
        }
    }
    if current_db_version < 22422 {
        let terms = ctx.upgrade_table("terms")?;
        let tt = ctx.upgrade_table("term_taxonomy")?;
        let tr = ctx.upgrade_table("term_relationships")?;
        let rows = ctx.upgrade_query_rows(&format!(
            "SELECT t.term_id, tt.term_taxonomy_id FROM {terms} t \
             INNER JOIN {tt} tt ON t.term_id = tt.term_id \
             WHERE t.slug = 'post-format-standard' AND tt.taxonomy = 'post_format' LIMIT 1"
        ))?;
        if let Some(row) = rows.first() {
            let term_id = row
                .first()
                .and_then(|(_, v)| v.as_deref())
                .and_then(|b| std::str::from_utf8(b).ok())
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or(0);
            let tt_id = row
                .get(1)
                .and_then(|(_, v)| v.as_deref())
                .and_then(|b| std::str::from_utf8(b).ok())
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or(0);
            if tt_id > 0 {
                let _ = ctx.upgrade_execute(&format!(
                    "DELETE FROM {tr} WHERE term_taxonomy_id = {tt_id}"
                ))?;
                let _ = ctx.upgrade_execute(&format!(
                    "DELETE FROM {tt} WHERE term_taxonomy_id = {tt_id}"
                ))?;
            }
            if term_id > 0 {
                let still_used = !ctx
                    .upgrade_query_rows(&format!(
                        "SELECT term_id FROM {tt} WHERE term_id = {term_id} LIMIT 1"
                    ))?
                    .is_empty();
                if !still_used {
                    let _ = ctx.upgrade_execute(&format!(
                        "DELETE FROM {terms} WHERE term_id = {term_id}"
                    ))?;
                }
            }
        }
    }
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_370()`.
pub fn upgrade_370<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 25824 {
        clear_cron_hook_empty_args(ctx, "wp_auto_updates_maybe_update")?;
    }
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_372()`.
pub fn upgrade_372<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 26148 {
        clear_cron_hook_empty_args(ctx, "wp_maybe_auto_update")?;
    }
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_380()`.
pub fn upgrade_380<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 26691
        && let Value::Array(arr) =
            wprs_options::get(ctx, "active_plugins", Some(Value::Array(PhpArray::new())))?
    {
        let mut updated = PhpArray::new();
        let mut changed = false;
        for (k, v) in arr.iter() {
            if v.to_string_bytes() == b"mp6/mp6.php" {
                changed = true;
            } else {
                updated.insert(k.clone(), v.clone());
            }
        }
        if changed {
            wprs_options::update(ctx, "active_plugins", Value::Array(updated), &Value::Null)?;
        }
    }
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_400()`.
pub fn upgrade_400<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 29630 && wprs_options::get(ctx, "WPLANG", None)? == Value::Bool(false) {
        wprs_options::update(ctx, "WPLANG", str_val(""), &Value::Null)?;
    }
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_430_fix_comments()`.
pub fn upgrade_430_fix_comments<C: UpgradeDbContext>(ctx: &mut C) -> Result<(), ModelError> {
    let comments = ctx.upgrade_table("comments")?;
    let commentmeta = ctx.upgrade_table("commentmeta")?;
    let cols = ctx.upgrade_query_rows(&format!(
        "SHOW FULL COLUMNS FROM {comments} LIKE 'comment_content'"
    ))?;
    let col_type = cols
        .first()
        .and_then(|row| row.iter().find(|(k, _)| k.eq_ignore_ascii_case("Type")))
        .and_then(|(_, v)| v.as_deref())
        .map(|b| String::from_utf8_lossy(b).to_ascii_lowercase())
        .unwrap_or_default();

    let byte_length: i64 = if col_type.starts_with("tinytext") {
        255
    } else if col_type.starts_with("text") {
        65_535
    } else if col_type.starts_with("mediumtext") {
        16_777_215
    } else if col_type.starts_with("longtext") {
        4_294_967_295
    } else {
        65_535
    };

    let allowed_length = byte_length - 10;
    let rows = ctx.upgrade_query_rows(&format!(
        "SELECT `comment_ID` FROM {comments} \
         WHERE `comment_date_gmt` > '2015-04-26' \
         AND LENGTH(`comment_content`) >= {allowed_length} \
         AND (`comment_content` LIKE '%<%' OR `comment_content` LIKE '%>%')"
    ))?;
    for row in rows {
        let id = row
            .first()
            .and_then(|(_, v)| v.as_deref())
            .and_then(|b| std::str::from_utf8(b).ok())
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);
        if id > 0 {
            let _ = ctx.upgrade_execute(&format!(
                "DELETE FROM {commentmeta} WHERE `comment_id` = {id}"
            ))?;
            let _ =
                ctx.upgrade_execute(&format!("DELETE FROM {comments} WHERE `comment_ID` = {id}"))?;
        }
    }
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
        let ts = ctx.unix_time().unwrap_or(0) + 60;
        schedule_single_empty_args(ctx, ts, "wp_split_shared_term_batch")?;
    }
    if current_db_version < 33055 {
        let include_global = wp_should_upgrade_global_tables(ctx);
        let mut table_names: Vec<&str> = vec![
            "posts",
            "comments",
            "links",
            "options",
            "postmeta",
            "terms",
            "term_taxonomy",
            "term_relationships",
            "termmeta",
            "commentmeta",
        ];
        if include_global {
            table_names.extend(["users", "usermeta"]);
        }
        for name in table_names {
            if let Ok(tbl) = ctx.upgrade_table(name) {
                let _ = maybe_convert_table_to_utf8mb4(ctx, &tbl);
            }
        }
    }
    Ok(())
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
        ))?;
    }
    let mut roles = load_roles(ctx)?;
    let role_keys: Vec<Key> = roles.iter().map(|(k, _)| k.clone()).collect();
    let mut changed = false;
    for rk in role_keys {
        let Some(Value::Array(mut entry)) = roles.get(&rk).cloned() else {
            continue;
        };
        if let Some(Value::Array(mut caps)) = entry.get(&key("capabilities")).cloned()
            && caps.get(&key("add_users")).is_some_and(Value::to_bool)
        {
            caps.remove(&key("add_users"));
            entry.insert(key("capabilities"), Value::Array(caps));
            roles.insert(rk, Value::Array(entry));
            changed = true;
        }
    }
    if changed {
        save_roles(ctx, roles)?;
    }
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_450()`.
pub fn upgrade_450<C: UpgradeDbContext>(
    ctx: &mut C,
    current_db_version: i64,
) -> Result<(), ModelError> {
    if current_db_version < 36180 {
        clear_cron_hook_empty_args(ctx, "wp_maybe_auto_update")?;
    }
    Ok(())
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
        && let Value::Array(uninstall) = wprs_options::get(
            ctx,
            "uninstall_plugins",
            Some(Value::Array(PhpArray::new())),
        )?
        && !uninstall.is_empty()
    {
        let mut cleaned = PhpArray::new();
        for (k, callback) in uninstall.iter() {
            let is_obj_cb = match callback {
                Value::Array(cb_arr) => match cb_arr.get(&Key::Int(0)) {
                    Some(Value::Object { .. }) => true,
                    Some(Value::Array(a)) => a.get(&key("__php_properties")).is_some(),
                    _ => false,
                },
                _ => false,
            };
            if !is_obj_cb {
                cleaned.insert(k.clone(), callback.clone());
            }
        }
        wprs_options::update(
            ctx,
            "uninstall_plugins",
            Value::Array(cleaned),
            &Value::Null,
        )?;
    }
    Ok(())
}
