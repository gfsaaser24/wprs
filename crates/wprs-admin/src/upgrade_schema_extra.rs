//! Remaining `wp-admin/includes/upgrade.php` (12) and `wp-admin/includes/schema.php` (10)
//! single-site / network-setup routines and hooks.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::Path;

use crate::upgrade_helpers::{
    __get_option, UpgradeDbContext, UpgradeRow, add_clean_index, db_delta, deslash,
    get_alloptions_110, maybe_convert_table_to_utf8mb4, translate_level_to_role,
    wp_should_upgrade_global_tables,
};
use crate::upgrade_historical::{populate_roles_160, populate_roles_210, populate_roles_230};
use wprs_formatting::comment::stripslashes;
use wprs_formatting::slug::sanitize_title;
use wprs_hooks::{apply_filters, do_action};
use wprs_model::ModelError;
use wprs_php::{Key, PhpArray, Value};

fn k(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn sv(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn val_str(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

fn col_bytes<'a>(row: &'a UpgradeRow, name: &str) -> Option<&'a [u8]> {
    row.iter()
        .find(|(c, _)| c.eq_ignore_ascii_case(name))
        .and_then(|(_, v)| v.as_deref())
}

fn col_str(row: &UpgradeRow, name: &str) -> String {
    col_bytes(row, name)
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .unwrap_or_default()
}

fn col_i64(row: &UpgradeRow, name: &str) -> i64 {
    col_str(row, name).trim().parse::<i64>().unwrap_or(0)
}

fn sql_quote(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() + 2);
    out.push('\'');
    for &b in bytes {
        match b {
            b'\'' => out.push_str("\\'"),
            b'\\' => out.push_str("\\\\"),
            b'\0' => out.push_str("\\0"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            _ => out.push(b as char),
        }
    }
    out.push('\'');
    out
}

fn addslashes_bytes(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len() + 8);
    for &b in input {
        if matches!(b, b'\'' | b'"' | b'\\' | b'\0') {
            out.push(b'\\');
        }
        out.push(if b == b'\0' { b'0' } else { b });
    }
    out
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

fn wp_sanitize_slug<C: UpgradeDbContext>(ctx: &mut C, title: &str) -> String {
    sanitize_title::<_, ()>(ctx, title.as_bytes(), b"")
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default()
}

fn is_valid_email(email: &str) -> bool {
    if email.len() < 6 {
        return false;
    }
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    if local.is_empty() || domain.is_empty() || domain.contains('@') || !domain.contains('.') {
        return false;
    }
    !local.contains(' ') && !domain.contains(' ')
}

fn wp_serialize_php(v: &Value) -> String {
    wprs_php::php_serialize(v)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default()
}

// =========================================================================
// 1. Pretty permalinks probe (`wp_install_maybe_enable_pretty_permalinks`)
// =========================================================================

/// `wp-admin/includes/upgrade.php::wp_install_maybe_enable_pretty_permalinks()`.
///
/// Checks `permalink_structure`; if empty, tries standard and `/index.php` structures,
/// querying the site's `hello-world` permalink through `pre_http_request` and matching
/// the `X-Pingback` response header against `siteurl + "/xmlrpc.php"`.
pub fn wp_install_maybe_enable_pretty_permalinks<C: UpgradeDbContext>(
    ctx: &mut C,
) -> Result<bool, ModelError> {
    let cur = wprs_options::get(ctx, "permalink_structure", None)?;
    if cur.to_bool() {
        return Ok(true);
    }

    let siteurl = val_str(&wprs_options::get(ctx, "siteurl", None)?);
    let expected_pingback = format!("{}/xmlrpc.php", siteurl.trim_end_matches('/'));
    let home = val_str(&wprs_options::get(ctx, "home", None)?);
    let home_base = home.trim_end_matches('/');

    let structures = [
        "/%year%/%monthnum%/%day%/%postname%/",
        "/index.php/%year%/%monthnum%/%day%/%postname%/",
    ];

    for structure in structures {
        wprs_options::update(ctx, "permalink_structure", sv(structure), &Value::Null)?;
        do_action(ctx, "permalink_structure_changed", &[sv(""), sv(structure)]);

        let test_url = if structure.starts_with("/index.php/") {
            format!("{home_base}/index.php/hello-world/")
        } else {
            format!("{home_base}/hello-world/")
        };

        let mut req_args = PhpArray::new();
        req_args.insert(k("timeout"), Value::Int(5));
        let pre = apply_filters(
            ctx,
            "pre_http_request",
            Value::Bool(false),
            &[Value::Array(req_args), sv(&test_url)],
        );

        let x_pingback = extract_response_header(&pre, "x-pingback");
        if !x_pingback.is_empty() && x_pingback == expected_pingback {
            return Ok(true);
        }
    }

    wprs_options::update(ctx, "permalink_structure", sv(""), &Value::Null)?;
    Ok(false)
}

fn extract_response_header(resp: &Value, header_lower: &str) -> String {
    let Value::Array(arr) = resp else {
        return String::new();
    };
    let Some(Value::Array(headers)) = arr.get(&k("headers")) else {
        return String::new();
    };
    for (hk, hv) in headers.iter() {
        if let Key::String(b) = hk
            && String::from_utf8_lossy(b).eq_ignore_ascii_case(header_lower)
        {
            return val_str(hv);
        }
    }
    String::new()
}

// =========================================================================
// 2. Site-theme creation (`make_site_theme*`)
// =========================================================================

/// `wp-admin/includes/upgrade.php::make_site_theme_from_oldschool()`.
pub fn make_site_theme_from_oldschool<C: UpgradeDbContext>(
    ctx: &mut C,
    theme_name: &str,
    template: &str,
    home_path: &str,
    abspath: &str,
    wp_content_dir: &str,
    default_theme: &str,
) -> Result<bool, ModelError> {
    let home = home_path.trim_end_matches('/');
    let abs = abspath.trim_end_matches('/');
    let site_dir = format!("{}/themes/{template}", wp_content_dir.trim_end_matches('/'));
    let default_dir = format!(
        "{}/themes/{default_theme}",
        wp_content_dir.trim_end_matches('/')
    );

    if !Path::new(&format!("{home}/index.php")).exists() {
        return Ok(false);
    }

    let files = [
        ("index.php", "index.php"),
        ("wp-layout.css", "style.css"),
        ("wp-comments.php", "comments.php"),
        ("wp-comments-popup.php", "comments-popup.php"),
    ];

    for (oldfile, newfile) in files {
        let oldpath = if oldfile == "index.php" { home } else { abs };
        let src = format!("{oldpath}/{oldfile}");
        let dst = format!("{site_dir}/{newfile}");

        if oldfile == "index.php" {
            let Ok(index_content) = fs::read_to_string(&src) else {
                return Ok(false);
            };
            if index_content.contains("WP_USE_THEMES") {
                if fs::copy(format!("{default_dir}/{oldfile}"), &dst).is_err() {
                    return Ok(false);
                }
                continue;
            }
        }

        if fs::copy(&src, &dst).is_err() {
            return Ok(false);
        }

        if let Ok(raw) = fs::read_to_string(&dst) {
            let mut rewritten = String::with_capacity(raw.len() + 32);
            for line in raw.split('\n') {
                let mut l = line.to_owned();
                if l.contains("require") && l.contains("wp-blog-header") {
                    l = format!("//{l}");
                }
                l = l.replace(
                    "<?php echo __get_option('siteurl'); ?>/wp-layout.css",
                    "<?php bloginfo('stylesheet_url'); ?>",
                );
                l = l.replace(
                    "<?php include(ABSPATH . 'wp-comments.php'); ?>",
                    "<?php comments_template(); ?>",
                );
                rewritten.push_str(&l);
                rewritten.push('\n');
            }
            let _ = fs::write(&dst, rewritten);
        }
    }

    let siteurl = val_str(&__get_option(ctx, "siteurl")?);
    let header = format!(
        "/*\nTheme Name: {theme_name}\nTheme URI: {siteurl}\nDescription: A theme automatically created by the update.\nVersion: 1.0\nAuthor: Moi\n*/\n"
    );
    let style_path = format!("{site_dir}/style.css");
    if let Ok(existing) = fs::read_to_string(&style_path)
        && !existing.is_empty()
    {
        let _ = fs::write(&style_path, format!("{header}{existing}"));
    }

    Ok(true)
}

/// `wp-admin/includes/upgrade.php::make_site_theme_from_default()`.
///
/// Mirrors pinned WordPress: returns `Some(false)` on `mkdir` failure, `None` (PHP `void`/`null`)
/// when completing normally or returning early on copy error.
pub fn make_site_theme_from_default<C: UpgradeDbContext>(
    ctx: &mut C,
    theme_name: &str,
    template: &str,
    wp_content_dir: &str,
    default_theme: &str,
) -> Result<Value, ModelError> {
    let site_dir = format!("{}/themes/{template}", wp_content_dir.trim_end_matches('/'));
    let default_dir = format!(
        "{}/themes/{default_theme}",
        wp_content_dir.trim_end_matches('/')
    );

    if let Ok(entries) = fs::read_dir(&default_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                continue;
            }
            let fname = entry.file_name();
            let dst = Path::new(&site_dir).join(&fname);
            if fs::copy(&path, &dst).is_err() {
                return Ok(Value::Null);
            }
        }
    }

    let style_path = format!("{site_dir}/style.css");
    if let Ok(raw) = fs::read_to_string(&style_path) {
        let url_opt = val_str(&__get_option(ctx, "url")?);
        let headers = [
            ("Theme Name:", theme_name.to_owned()),
            ("Theme URI:", url_opt),
            ("Description:", "Your theme.".to_owned()),
            ("Version:", "1".to_owned()),
            ("Author:", "You".to_owned()),
        ];
        let mut out = String::with_capacity(raw.len() + 64);
        for line in raw.split('\n') {
            let mut l = line.to_owned();
            for (h, v) in &headers {
                if l.contains(h) {
                    l = format!("{h} {v}");
                    break;
                }
            }
            out.push_str(&l);
            out.push('\n');
        }
        let _ = fs::write(&style_path, out);
    }

    let images_dst = format!("{site_dir}/images");
    if fs::create_dir(&images_dst).is_err() {
        return Ok(Value::Bool(false));
    }

    let images_src = format!("{default_dir}/images");
    if let Ok(entries) = fs::read_dir(&images_src) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                continue;
            }
            let dst = Path::new(&images_dst).join(entry.file_name());
            if fs::copy(&path, &dst).is_err() {
                return Ok(Value::Null);
            }
        }
    }

    Ok(Value::Null)
}

/// `wp-admin/includes/upgrade.php::make_site_theme()`.
pub fn make_site_theme<C: UpgradeDbContext>(
    ctx: &mut C,
    home_path: &str,
    abspath: &str,
    wp_content_dir: &str,
    default_theme: &str,
) -> Result<Value, ModelError> {
    let theme_name = val_str(&__get_option(ctx, "blogname")?);
    let template = wp_sanitize_slug(ctx, &theme_name);
    let themes_dir = format!("{}/themes", wp_content_dir.trim_end_matches('/'));
    let site_dir = format!("{themes_dir}/{template}");

    if Path::new(&site_dir).is_dir() {
        return Ok(Value::Bool(false));
    }
    if fs::create_dir(&site_dir).is_err() {
        return Ok(Value::Bool(false));
    }

    let layout_file = format!("{}/wp-layout.css", abspath.trim_end_matches('/'));
    if Path::new(&layout_file).exists() {
        if !make_site_theme_from_oldschool(
            ctx,
            &theme_name,
            &template,
            home_path,
            abspath,
            wp_content_dir,
            default_theme,
        )? {
            return Ok(Value::Bool(false));
        }
    } else {
        let res = make_site_theme_from_default(
            ctx,
            &theme_name,
            &template,
            wp_content_dir,
            default_theme,
        )?;
        if !res.to_bool() {
            return Ok(Value::Bool(false));
        }
    }

    let current_template = val_str(&__get_option(ctx, "template")?);
    if current_template == default_theme {
        wprs_options::update(ctx, "template", sv(&template), &Value::Null)?;
        wprs_options::update(ctx, "stylesheet", sv(&template), &Value::Null)?;
    }

    Ok(sv(&template))
}

// =========================================================================
// 3. Historical pre-2.5 upgrade routines (`upgrade_100` .. `upgrade_230`)
// =========================================================================

/// `wp-admin/includes/upgrade.php::upgrade_100()`.
pub fn upgrade_100<C: UpgradeDbContext>(ctx: &mut C) -> Result<(), ModelError> {
    let prefix = ctx.upgrade_prefix().to_owned();
    let posts_tbl = ctx.upgrade_table("posts")?;
    let options_tbl = ctx.upgrade_table("options")?;
    let categories_tbl = format!("{prefix}categories");
    let post2cat_tbl = format!("{prefix}post2cat");

    let posts = ctx.upgrade_query_rows(&format!(
        "SELECT ID, post_title, post_name FROM {posts_tbl} WHERE post_name = ''"
    ))?;
    for row in posts {
        if col_str(&row, "post_name").is_empty() {
            let id = col_i64(&row, "ID");
            let newtitle = wp_sanitize_slug(ctx, &col_str(&row, "post_title"));
            ctx.upgrade_execute(&format!(
                "UPDATE {posts_tbl} SET post_name = {} WHERE ID = {id}",
                sql_quote(newtitle.as_bytes())
            ))?;
        }
    }

    let cats = ctx.upgrade_query_rows(&format!(
        "SELECT cat_ID, cat_name, category_nicename FROM {categories_tbl}"
    ))?;
    for row in cats {
        if col_str(&row, "category_nicename").is_empty() {
            let cat_id = col_i64(&row, "cat_ID");
            let newtitle = wp_sanitize_slug(ctx, &col_str(&row, "cat_name"));
            ctx.upgrade_execute(&format!(
                "UPDATE {categories_tbl} SET category_nicename = {} WHERE cat_ID = {cat_id}",
                sql_quote(newtitle.as_bytes())
            ))?;
        }
    }

    let like_name = format!("{}%", esc_like("links_rating_image"));
    let like_val = format!("{}%", esc_like("wp-links/links-images/"));
    ctx.upgrade_execute(&format!(
        "UPDATE {options_tbl} \
         SET option_value = REPLACE(option_value, 'wp-links/links-images/', 'wp-images/links/') \
         WHERE option_name LIKE {} AND option_value LIKE {}",
        sql_quote(like_name.as_bytes()),
        sql_quote(like_val.as_bytes())
    ))?;

    let done_rows =
        ctx.upgrade_query_rows(&format!("SELECT DISTINCT post_id FROM {post2cat_tbl}"))?;
    let catwhere = if done_rows.is_empty() {
        String::new()
    } else {
        let ids: Vec<String> = done_rows
            .iter()
            .map(|r| col_i64(r, "post_id").to_string())
            .collect();
        format!(" AND ID NOT IN ({})", ids.join(","))
    };

    let allposts = ctx.upgrade_query_rows(&format!(
        "SELECT ID, post_category FROM {posts_tbl} WHERE post_category != '0'{catwhere}"
    ))?;
    for row in allposts {
        let pid = col_i64(&row, "ID");
        let pcat = col_i64(&row, "post_category");
        if pcat == 0 {
            continue;
        }
        let existing = ctx.upgrade_query_rows(&format!(
            "SELECT * FROM {post2cat_tbl} WHERE post_id = {pid} AND category_id = {pcat}"
        ))?;
        if existing.is_empty() {
            ctx.upgrade_execute(&format!(
                "INSERT INTO {post2cat_tbl} (post_id, category_id) VALUES ({pid}, {pcat})"
            ))?;
        }
    }

    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_101()`.
pub fn upgrade_101<C: UpgradeDbContext>(ctx: &mut C) -> Result<(), ModelError> {
    let prefix = ctx.upgrade_prefix().to_owned();
    let posts_tbl = format!("{prefix}posts");
    let comments_tbl = format!("{prefix}comments");
    let links_tbl = format!("{prefix}links");
    let categories_tbl = format!("{prefix}categories");

    add_clean_index(ctx, &posts_tbl, "post_name")?;
    add_clean_index(ctx, &posts_tbl, "post_status")?;
    add_clean_index(ctx, &categories_tbl, "category_nicename")?;
    add_clean_index(ctx, &comments_tbl, "comment_approved")?;
    add_clean_index(ctx, &comments_tbl, "comment_post_ID")?;
    add_clean_index(ctx, &links_tbl, "link_category")?;
    add_clean_index(ctx, &links_tbl, "link_visible")?;
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_110()`.
pub fn upgrade_110<C: UpgradeDbContext>(ctx: &mut C) -> Result<(), ModelError> {
    let users_tbl = ctx.upgrade_table("users")?;
    let posts_tbl = ctx.upgrade_table("posts")?;
    let comments_tbl = ctx.upgrade_table("comments")?;

    let users = ctx.upgrade_query_rows(&format!(
        "SELECT ID, user_nickname, user_nicename FROM {users_tbl}"
    ))?;
    for row in users {
        if col_str(&row, "user_nicename").is_empty() {
            let uid = col_i64(&row, "ID");
            let newname = wp_sanitize_slug(ctx, &col_str(&row, "user_nickname"));
            ctx.upgrade_execute(&format!(
                "UPDATE {users_tbl} SET user_nicename = {} WHERE ID = {uid}",
                sql_quote(newname.as_bytes())
            ))?;
        }
    }

    let all_options = get_alloptions_110(ctx)?;
    let time_difference: f64 = all_options
        .get(&k("time_difference"))
        .map(|v| val_str(v).trim().parse::<f64>().unwrap_or(0.0))
        .unwrap_or(0.0);

    // Since gmdate('Z') is 0 in UTC, diff_gmt_weblogger = -time_difference and gmt_offset = time_difference.
    let diff_gmt_weblogger = -time_difference;
    let gmt_offset = -diff_gmt_weblogger;
    let gmt_val = if (gmt_offset - gmt_offset.trunc()).abs() < f64::EPSILON {
        Value::Int(gmt_offset as i64)
    } else {
        Value::Float(gmt_offset)
    };
    wprs_options::add(ctx, "gmt_offset", gmt_val, &Value::Null)?;

    let max_rows =
        ctx.upgrade_query_rows(&format!("SELECT MAX(post_date_gmt) AS m FROM {posts_tbl}"))?;
    let max_gmt = max_rows
        .first()
        .map(|r| col_str(r, "m"))
        .unwrap_or_default();
    let got_gmt_fields = max_gmt != "0000-00-00 00:00:00";

    if !got_gmt_fields {
        let add_hours = diff_gmt_weblogger as i64;
        let add_minutes = (60.0 * (diff_gmt_weblogger - (add_hours as f64))) as i64;
        let interval = format!("{add_hours}:{add_minutes}");
        ctx.upgrade_execute(&format!(
            "UPDATE {posts_tbl} SET post_date_gmt = DATE_ADD(post_date, INTERVAL '{interval}' HOUR_MINUTE)"
        ))?;
        ctx.upgrade_execute(&format!("UPDATE {posts_tbl} SET post_modified = post_date"))?;
        ctx.upgrade_execute(&format!(
            "UPDATE {posts_tbl} SET post_modified_gmt = DATE_ADD(post_modified, INTERVAL '{interval}' HOUR_MINUTE) WHERE post_modified != '0000-00-00 00:00:00'"
        ))?;
        ctx.upgrade_execute(&format!(
            "UPDATE {comments_tbl} SET comment_date_gmt = DATE_ADD(comment_date, INTERVAL '{interval}' HOUR_MINUTE)"
        ))?;
        ctx.upgrade_execute(&format!(
            "UPDATE {users_tbl} SET user_registered = DATE_ADD(user_registered, INTERVAL '{interval}' HOUR_MINUTE)"
        ))?;
    }

    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_130()`.
pub fn upgrade_130<C: UpgradeDbContext>(
    ctx: &mut C,
    home_path: &str,
    abspath: &str,
    wp_content_dir: &str,
    default_theme: &str,
) -> Result<(), ModelError> {
    let prefix = ctx.upgrade_prefix().to_owned();
    let posts_tbl = ctx.upgrade_table("posts")?;
    let comments_tbl = ctx.upgrade_table("comments")?;
    let links_tbl = ctx.upgrade_table("links")?;
    let options_tbl = ctx.upgrade_table("options")?;
    let home = val_str(&wprs_options::get(ctx, "home", None)?);

    let posts = ctx.upgrade_query_rows(&format!(
        "SELECT ID, post_title, post_content, post_excerpt, guid, post_date, post_name, post_status, post_author FROM {posts_tbl}"
    ))?;
    for row in posts {
        let id = col_i64(&row, "ID");
        let post_content =
            addslashes_bytes(&deslash(col_bytes(&row, "post_content").unwrap_or(b"")));
        let post_title = addslashes_bytes(&deslash(col_bytes(&row, "post_title").unwrap_or(b"")));
        let post_excerpt =
            addslashes_bytes(&deslash(col_bytes(&row, "post_excerpt").unwrap_or(b"")));
        let existing_guid = col_str(&row, "guid");
        let guid = if existing_guid.is_empty() {
            format!("{}/?p={id}", home.trim_end_matches('/'))
        } else {
            existing_guid
        };
        ctx.upgrade_execute(&format!(
            "UPDATE {posts_tbl} SET post_title = {}, post_content = {}, post_excerpt = {}, guid = {} WHERE ID = {id}",
            sql_quote(&post_title),
            sql_quote(&post_content),
            sql_quote(&post_excerpt),
            sql_quote(guid.as_bytes())
        ))?;
    }

    let comments = ctx.upgrade_query_rows(&format!(
        "SELECT comment_ID, comment_author, comment_content FROM {comments_tbl}"
    ))?;
    for row in comments {
        let cid = col_i64(&row, "comment_ID");
        let comment_content = deslash(col_bytes(&row, "comment_content").unwrap_or(b""));
        let comment_author = deslash(col_bytes(&row, "comment_author").unwrap_or(b""));
        ctx.upgrade_execute(&format!(
            "UPDATE {comments_tbl} SET comment_content = {}, comment_author = {} WHERE comment_ID = {cid}",
            sql_quote(&comment_content),
            sql_quote(&comment_author)
        ))?;
    }

    let links = ctx.upgrade_query_rows(&format!(
        "SELECT link_id, link_name, link_description FROM {links_tbl}"
    ))?;
    for row in links {
        let lid = col_i64(&row, "link_id");
        let link_name = deslash(col_bytes(&row, "link_name").unwrap_or(b""));
        let link_description = deslash(col_bytes(&row, "link_description").unwrap_or(b""));
        ctx.upgrade_execute(&format!(
            "UPDATE {links_tbl} SET link_name = {}, link_description = {} WHERE link_id = {lid}",
            sql_quote(&link_name),
            sql_quote(&link_description)
        ))?;
    }

    let active_plugins = __get_option(ctx, "active_plugins")?;
    if !matches!(active_plugins, Value::Array(_)) {
        let text = val_str(&active_plugins);
        let trimmed = text.trim();
        let mut arr = PhpArray::new();
        for (idx, part) in trimmed.split('\n').enumerate() {
            arr.insert(Key::Int(idx as i64), sv(part));
        }
        wprs_options::update(ctx, "active_plugins", Value::Array(arr), &Value::Null)?;
    }

    for obsolete in [
        "optionvalues",
        "optiontypes",
        "optiongroups",
        "optiongroup_options",
    ] {
        ctx.upgrade_execute(&format!("DROP TABLE IF EXISTS {prefix}{obsolete}"))?;
    }

    ctx.upgrade_execute(&format!(
        "UPDATE {comments_tbl} SET comment_type='trackback', comment_content = REPLACE(comment_content, '<trackback />', '') WHERE comment_content LIKE '<trackback />%'"
    ))?;
    ctx.upgrade_execute(&format!(
        "UPDATE {comments_tbl} SET comment_type='pingback', comment_content = REPLACE(comment_content, '<pingback />', '') WHERE comment_content LIKE '<pingback />%'"
    ))?;

    let dup_rows = ctx.upgrade_query_rows(&format!(
        "SELECT option_name, COUNT(option_name) AS dupes FROM {options_tbl} GROUP BY option_name"
    ))?;
    for row in dup_rows {
        let dupes = col_i64(&row, "dupes");
        if dupes > 1 {
            let oname = col_str(&row, "option_name");
            let limit = dupes - 1;
            let ids = ctx.upgrade_query_rows(&format!(
                "SELECT option_id FROM {options_tbl} WHERE option_name = {} LIMIT {limit}",
                sql_quote(oname.as_bytes())
            ))?;
            if !ids.is_empty() {
                let id_list: Vec<String> = ids
                    .iter()
                    .map(|r| col_i64(r, "option_id").to_string())
                    .collect();
                ctx.upgrade_execute(&format!(
                    "DELETE FROM {options_tbl} WHERE option_id IN ({})",
                    id_list.join(",")
                ))?;
            }
        }
    }

    let _ = make_site_theme(ctx, home_path, abspath, wp_content_dir, default_theme)?;
    Ok(())
}

fn upsert_user_meta<C: UpgradeDbContext>(
    ctx: &mut C,
    user_id: i64,
    meta_key: &str,
    meta_value: &str,
) -> Result<(), ModelError> {
    let um = ctx.upgrade_table("usermeta")?;
    let existing = ctx.upgrade_query_rows(&format!(
        "SELECT umeta_id FROM {um} WHERE user_id = {user_id} AND meta_key = {} LIMIT 1",
        sql_quote(meta_key.as_bytes())
    ))?;
    if existing.is_empty() {
        ctx.upgrade_execute(&format!(
            "INSERT INTO {um} (user_id, meta_key, meta_value) VALUES ({user_id}, {}, {})",
            sql_quote(meta_key.as_bytes()),
            sql_quote(meta_value.as_bytes())
        ))?;
    } else {
        ctx.upgrade_execute(&format!(
            "UPDATE {um} SET meta_value = {} WHERE user_id = {user_id} AND meta_key = {}",
            sql_quote(meta_value.as_bytes()),
            sql_quote(meta_key.as_bytes())
        ))?;
    }
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_160()`.
pub fn upgrade_160<C: UpgradeDbContext>(
    ctx: &mut C,
    wp_current_db_version: i64,
) -> Result<(), ModelError> {
    populate_roles_160(ctx)?;

    let prefix = ctx.upgrade_prefix().to_owned();
    let users_tbl = ctx.upgrade_table("users")?;
    let um_tbl = ctx.upgrade_table("usermeta")?;
    let comments_tbl = ctx.upgrade_table("comments")?;
    let posts_tbl = ctx.upgrade_table("posts")?;
    let pm_tbl = ctx.upgrade_table("postmeta")?;

    let users = ctx.upgrade_query_rows(&format!("SELECT * FROM {users_tbl}"))?;
    let reset_caps = ctx.upgrade_constant_defined("RESET_CAPS");

    for row in users {
        let uid = col_i64(&row, "ID");
        let first = col_str(&row, "user_firstname");
        let last = col_str(&row, "user_lastname");
        let nick = col_str(&row, "user_nickname");
        let level_s = col_str(&row, "user_level");
        let icq = col_str(&row, "user_icq");
        let aim = col_str(&row, "user_aim");
        let msn = col_str(&row, "user_msn");
        let yim = col_str(&row, "user_yim");
        let desc = col_str(&row, "user_description");

        if !first.is_empty() {
            upsert_user_meta(ctx, uid, "first_name", &first)?;
        }
        if !last.is_empty() {
            upsert_user_meta(ctx, uid, "last_name", &last)?;
        }
        if !nick.is_empty() {
            upsert_user_meta(ctx, uid, "nickname", &nick)?;
        }
        if !level_s.is_empty() && level_s != "0" {
            upsert_user_meta(ctx, uid, &format!("{prefix}user_level"), &level_s)?;
        }
        if !icq.is_empty() {
            upsert_user_meta(ctx, uid, "icq", &icq)?;
        }
        if !aim.is_empty() {
            upsert_user_meta(ctx, uid, "aim", &aim)?;
        }
        if !msn.is_empty() {
            upsert_user_meta(ctx, uid, "msn", &msn)?;
        }
        // Preserve WP's historic quirk: `yim` copies `user_icq` when `user_yim` is non-empty.
        if !yim.is_empty() {
            upsert_user_meta(ctx, uid, "yim", &icq)?;
        }
        if !desc.is_empty() {
            upsert_user_meta(ctx, uid, "description", &desc)?;
        }

        if let Some(idmode_bytes) = col_bytes(&row, "user_idmode") {
            let idmode = String::from_utf8_lossy(idmode_bytes).into_owned();
            let display = match idmode.as_str() {
                "nickname" | "" => nick.clone(),
                "login" => col_str(&row, "user_login"),
                "firstname" => first.clone(),
                "lastname" => last.clone(),
                "namefl" => format!("{first} {last}"),
                "namelf" => format!("{last} {first}"),
                _ => String::new(),
            };
            ctx.upgrade_execute(&format!(
                "UPDATE {users_tbl} SET display_name = {} WHERE ID = {uid}",
                sql_quote(display.as_bytes())
            ))?;
        }

        let cap_key = format!("{prefix}capabilities");
        let existing_caps = ctx.upgrade_query_rows(&format!(
            "SELECT meta_value FROM {um_tbl} WHERE user_id = {uid} AND meta_key = {}",
            sql_quote(cap_key.as_bytes())
        ))?;
        if existing_caps.is_empty() || reset_caps {
            let lvl_rows = ctx.upgrade_query_rows(&format!(
                "SELECT meta_value FROM {um_tbl} WHERE user_id = {uid} AND meta_key = {} LIMIT 1",
                sql_quote(format!("{prefix}user_level").as_bytes())
            ))?;
            let lvl_val = lvl_rows
                .first()
                .map(|r| sv(&col_str(r, "meta_value")))
                .unwrap_or_else(|| sv(""));
            let role = translate_level_to_role(&lvl_val);
            let mut cap_arr = PhpArray::new();
            cap_arr.insert(k(role), Value::Bool(true));
            upsert_user_meta(
                ctx,
                uid,
                &cap_key,
                &wp_serialize_php(&Value::Array(cap_arr)),
            )?;
        }
    }

    for old in [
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
    ] {
        let _ = ctx.upgrade_execute(&format!("ALTER TABLE {users_tbl} DROP {old}"));
    }

    let counts = ctx.upgrade_query_rows(&format!(
        "SELECT comment_post_ID, COUNT(*) AS c FROM {comments_tbl} WHERE comment_approved = '1' GROUP BY comment_post_ID"
    ))?;
    for row in counts {
        let pid = col_i64(&row, "comment_post_ID");
        let c = col_i64(&row, "c");
        ctx.upgrade_execute(&format!(
            "UPDATE {posts_tbl} SET comment_count = {c} WHERE ID = {pid}"
        ))?;
    }

    if wp_current_db_version > 2541 && wp_current_db_version <= 3091 {
        let objs = ctx.upgrade_query_rows(&format!(
            "SELECT ID, post_type FROM {posts_tbl} WHERE post_status = 'object'"
        ))?;
        for row in objs {
            let oid = col_i64(&row, "ID");
            let mime = col_str(&row, "post_type");
            ctx.upgrade_execute(&format!(
                "UPDATE {posts_tbl} SET post_status = 'attachment', post_mime_type = {}, post_type = '' WHERE ID = {oid}",
                sql_quote(mime.as_bytes())
            ))?;
            let mrows = ctx.upgrade_query_rows(&format!(
                "SELECT meta_value FROM {pm_tbl} WHERE post_id = {oid} AND meta_key = 'imagedata' LIMIT 1"
            ))?;
            if let Some(mval) = mrows.first().and_then(|r| col_bytes(r, "meta_value"))
                && let Ok(Value::Array(a)) = wprs_php::php_unserialize(mval)
                && let Some(file_v) = a.get(&k("file"))
            {
                let file_s = val_str(file_v);
                if !file_s.is_empty() {
                    ctx.upgrade_execute(&format!(
                        "INSERT INTO {pm_tbl} (post_id, meta_key, meta_value) VALUES ({oid}, '_wp_attached_file', {})",
                        sql_quote(file_s.as_bytes())
                    ))?;
                }
            }
        }
    }

    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_210()`.
pub fn upgrade_210<C: UpgradeDbContext>(
    ctx: &mut C,
    wp_current_db_version: i64,
    now_utc: &str,
) -> Result<(), ModelError> {
    let posts_tbl = ctx.upgrade_table("posts")?;

    if wp_current_db_version < 3506 {
        let posts = ctx.upgrade_query_rows(&format!("SELECT ID, post_status FROM {posts_tbl}"))?;
        for row in posts {
            let pid = col_i64(&row, "ID");
            let mut status = col_str(&row, "post_status");
            let mut ptype = "post".to_owned();
            if status == "static" {
                status = "publish".to_owned();
                ptype = "page".to_owned();
            } else if status == "attachment" {
                status = "inherit".to_owned();
                ptype = "attachment".to_owned();
            }
            ctx.upgrade_execute(&format!(
                "UPDATE {posts_tbl} SET post_status = {}, post_type = {} WHERE ID = {pid}",
                sql_quote(status.as_bytes()),
                sql_quote(ptype.as_bytes())
            ))?;
        }
    }

    if wp_current_db_version < 3845 {
        populate_roles_210(ctx)?;
    }

    if wp_current_db_version < 3531 {
        ctx.upgrade_execute(&format!(
            "UPDATE {posts_tbl} SET post_status = 'future' WHERE post_status = 'publish' AND post_date_gmt > {}",
            sql_quote(now_utc.as_bytes())
        ))?;
    }

    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_230()`.
pub fn upgrade_230<C: UpgradeDbContext>(
    ctx: &mut C,
    wp_current_db_version: i64,
) -> Result<(), ModelError> {
    if wp_current_db_version < 5200 {
        populate_roles_230(ctx)?;
    }

    let prefix = ctx.upgrade_prefix().to_owned();
    let cats_tbl = format!("{prefix}categories");
    let post2cat_tbl = format!("{prefix}post2cat");
    let link2cat_tbl = format!("{prefix}link2cat");
    let linkcats_tbl = format!("{prefix}linkcategories");
    let terms_tbl = ctx.upgrade_table("terms")?;
    let tt_tbl = ctx.upgrade_table("term_taxonomy")?;
    let tr_tbl = ctx.upgrade_table("term_relationships")?;
    let links_tbl = ctx.upgrade_table("links")?;
    let posts_tbl = ctx.upgrade_table("posts")?;

    let mut tt_ids: HashMap<(i64, String), i64> = HashMap::new();
    let mut have_tags = false;

    let categories =
        ctx.upgrade_query_rows(&format!("SELECT * FROM {cats_tbl} ORDER BY cat_ID"))?;
    for cat in categories {
        let term_id = col_i64(&cat, "cat_ID");
        let name = col_str(&cat, "cat_name");
        let description = col_str(&cat, "category_description");
        let mut slug = col_str(&cat, "category_nicename");
        let parent = col_i64(&cat, "category_parent");
        let mut term_group: i64 = 0;

        let exists = ctx.upgrade_query_rows(&format!(
            "SELECT term_id, term_group FROM {terms_tbl} WHERE slug = {}",
            sql_quote(slug.as_bytes())
        ))?;
        if let Some(first) = exists.first() {
            term_group = col_i64(first, "term_group");
            let existing_id = col_i64(first, "term_id");
            let mut num = 2i64;
            let alt_slug = loop {
                let candidate = format!("{slug}-{num}");
                num += 1;
                let chk = ctx.upgrade_query_rows(&format!(
                    "SELECT slug FROM {terms_tbl} WHERE slug = {}",
                    sql_quote(candidate.as_bytes())
                ))?;
                if chk.is_empty() {
                    break candidate;
                }
            };
            slug = alt_slug;
            if term_group == 0 {
                let max_rows = ctx.upgrade_query_rows(&format!(
                    "SELECT MAX(term_group) AS mg FROM {terms_tbl} GROUP BY term_group"
                ))?;
                term_group = max_rows.first().map(|r| col_i64(r, "mg")).unwrap_or(0) + 1;
                ctx.upgrade_execute(&format!(
                    "UPDATE {terms_tbl} SET term_group = {term_group} WHERE term_id = {existing_id}"
                ))?;
            }
        }

        ctx.upgrade_execute(&format!(
            "INSERT INTO {terms_tbl} (term_id, name, slug, term_group) VALUES ({term_id}, {}, {}, {term_group})",
            sql_quote(name.as_bytes()),
            sql_quote(slug.as_bytes())
        ))?;

        let mut count = 0i64;
        let cat_count = col_i64(&cat, "category_count");
        if cat_count != 0 {
            count = cat_count;
            let tt_id = insert_term_taxonomy(
                ctx,
                &tt_tbl,
                term_id,
                "category",
                &description,
                parent,
                count,
            )?;
            tt_ids.insert((term_id, "category".into()), tt_id);
        }
        let link_count = col_i64(&cat, "link_count");
        if link_count != 0 {
            count = link_count;
            let tt_id = insert_term_taxonomy(
                ctx,
                &tt_tbl,
                term_id,
                "link_category",
                &description,
                parent,
                count,
            )?;
            tt_ids.insert((term_id, "link_category".into()), tt_id);
        }
        let tag_count = col_i64(&cat, "tag_count");
        if tag_count != 0 {
            have_tags = true;
            count = tag_count;
            let tt_id = insert_term_taxonomy(
                ctx,
                &tt_tbl,
                term_id,
                "post_tag",
                &description,
                parent,
                count,
            )?;
            tt_ids.insert((term_id, "post_tag".into()), tt_id);
        }
        if count == 0 {
            let tt_id =
                insert_term_taxonomy(ctx, &tt_tbl, term_id, "category", &description, parent, 0)?;
            tt_ids.insert((term_id, "category".into()), tt_id);
        }
    }

    let select_cols = if have_tags {
        "post_id, category_id, rel_type"
    } else {
        "post_id, category_id"
    };
    let p2c_rows = ctx.upgrade_query_rows(&format!(
        "SELECT {select_cols} FROM {post2cat_tbl} GROUP BY post_id, category_id"
    ))?;
    for row in p2c_rows {
        let post_id = col_i64(&row, "post_id");
        let term_id = col_i64(&row, "category_id");
        let taxonomy = if col_str(&row, "rel_type") == "tag" {
            "tag"
        } else {
            "category"
        };
        if let Some(&tt_id) = tt_ids.get(&(term_id, taxonomy.into()))
            && tt_id != 0
        {
            ctx.upgrade_execute(&format!(
                "INSERT INTO {tr_tbl} (object_id, term_taxonomy_id) VALUES ({post_id}, {tt_id})"
            ))?;
        }
    }

    if wp_current_db_version < 3570 {
        let mut link_cat_id_map: HashMap<i64, i64> = HashMap::new();
        let mut link_tt_ids: HashMap<i64, i64> = HashMap::new();
        let mut default_link_cat = 0i64;

        let link_cats =
            ctx.upgrade_query_rows(&format!("SELECT cat_id, cat_name FROM {linkcats_tbl}"))?;
        for row in link_cats {
            let cat_id = col_i64(&row, "cat_id");
            let name = col_str(&row, "cat_name");
            let slug = wp_sanitize_slug(ctx, &name);
            let exists = ctx.upgrade_query_rows(&format!(
                "SELECT term_id, term_group FROM {terms_tbl} WHERE slug = {}",
                sql_quote(slug.as_bytes())
            ))?;
            let term_id = if let Some(first) = exists.first() {
                col_i64(first, "term_id")
            } else {
                ctx.upgrade_execute(&format!(
                    "INSERT INTO {terms_tbl} (name, slug, term_group) VALUES ({}, {}, 0)",
                    sql_quote(name.as_bytes()),
                    sql_quote(slug.as_bytes())
                ))?;
                last_insert_id(ctx)?
            };
            link_cat_id_map.insert(cat_id, term_id);
            default_link_cat = term_id;
            let tt_id = insert_term_taxonomy(ctx, &tt_tbl, term_id, "link_category", "", 0, 0)?;
            link_tt_ids.insert(term_id, tt_id);
        }

        let links =
            ctx.upgrade_query_rows(&format!("SELECT link_id, link_category FROM {links_tbl}"))?;
        for row in links {
            let link_id = col_i64(&row, "link_id");
            let lcat = col_i64(&row, "link_category");
            if lcat == 0 {
                continue;
            }
            if let Some(&tid) = link_cat_id_map.get(&lcat)
                && let Some(&tt_id) = link_tt_ids.get(&tid)
                && tt_id != 0
            {
                ctx.upgrade_execute(&format!(
                    "INSERT INTO {tr_tbl} (object_id, term_taxonomy_id) VALUES ({link_id}, {tt_id})"
                ))?;
            }
        }
        wprs_options::update(
            ctx,
            "default_link_category",
            Value::Int(default_link_cat),
            &Value::Null,
        )?;
    } else {
        let links = ctx.upgrade_query_rows(&format!(
            "SELECT link_id, category_id FROM {link2cat_tbl} GROUP BY link_id, category_id"
        ))?;
        for row in links {
            let link_id = col_i64(&row, "link_id");
            let term_id = col_i64(&row, "category_id");
            if let Some(&tt_id) = tt_ids.get(&(term_id, "link_category".into()))
                && tt_id != 0
            {
                ctx.upgrade_execute(&format!(
                    "INSERT INTO {tr_tbl} (object_id, term_taxonomy_id) VALUES ({link_id}, {tt_id})"
                ))?;
            }
        }
    }

    if wp_current_db_version < 4772 {
        ctx.upgrade_execute(&format!("DROP TABLE IF EXISTS {linkcats_tbl}"))?;
    }

    let all_tt =
        ctx.upgrade_query_rows(&format!("SELECT term_taxonomy_id, taxonomy FROM {tt_tbl}"))?;
    for row in all_tt {
        let ttid = col_i64(&row, "term_taxonomy_id");
        let tax = col_str(&row, "taxonomy");
        let cnt_rows = if tax == "post_tag" || tax == "category" {
            ctx.upgrade_query_rows(&format!(
                "SELECT COUNT(*) AS c FROM {tr_tbl}, {posts_tbl} \
                 WHERE {posts_tbl}.ID = {tr_tbl}.object_id \
                 AND post_status = 'publish' AND post_type = 'post' \
                 AND term_taxonomy_id = {ttid}"
            ))?
        } else {
            ctx.upgrade_query_rows(&format!(
                "SELECT COUNT(*) AS c FROM {tr_tbl} WHERE term_taxonomy_id = {ttid}"
            ))?
        };
        let c = cnt_rows.first().map(|r| col_i64(r, "c")).unwrap_or(0);
        ctx.upgrade_execute(&format!(
            "UPDATE {tt_tbl} SET count = {c} WHERE term_taxonomy_id = {ttid}"
        ))?;
    }

    Ok(())
}

fn insert_term_taxonomy<C: UpgradeDbContext>(
    ctx: &mut C,
    tt_tbl: &str,
    term_id: i64,
    taxonomy: &str,
    description: &str,
    parent: i64,
    count: i64,
) -> Result<i64, ModelError> {
    ctx.upgrade_execute(&format!(
        "INSERT INTO {tt_tbl} (term_id, taxonomy, description, parent, count) VALUES ({term_id}, {}, {}, {parent}, {count})",
        sql_quote(taxonomy.as_bytes()),
        sql_quote(description.as_bytes())
    ))?;
    last_insert_id(ctx)
}

fn last_insert_id<C: UpgradeDbContext>(ctx: &mut C) -> Result<i64, ModelError> {
    let rows = ctx.upgrade_query_rows("SELECT LAST_INSERT_ID() AS id")?;
    Ok(rows.first().map(|r| col_i64(r, "id")).unwrap_or(0))
}

// =========================================================================
// 4. Schema network installation & population (`schema.php` + `upgrade_network`)
// =========================================================================

/// `wp-admin/includes/schema.php::install_network()`.
pub fn install_network<C: UpgradeDbContext>(ctx: &mut C) -> Result<PhpArray, ModelError> {
    let prefix = ctx.upgrade_prefix().to_owned();
    let cc = ctx.upgrade_charset_collate();
    let sql = crate::upgrade_helpers::network_install_schema(&prefix, &cc);
    db_delta(ctx, &sv(&sql), true)
}

/// `wp-admin/includes/schema.php::populate_network_meta()`.
pub fn populate_network_meta<C: UpgradeDbContext>(
    ctx: &mut C,
    network_id: i64,
    meta: PhpArray,
    current_user_id: i64,
    current_user_login: &str,
    current_user_email: &str,
    default_theme: &str,
) -> Result<(), ModelError> {
    let prefix = ctx.upgrade_prefix().to_owned();
    let sitemeta_tbl = format!("{prefix}sitemeta");
    let users_tbl = ctx.upgrade_table("users")?;
    let um_tbl = ctx.upgrade_table("usermeta")?;

    let mut email = meta.get(&k("admin_email")).map(val_str).unwrap_or_default();
    let subdomain_install: i64 = meta
        .get(&k("subdomain_install"))
        .map(|v| if v.to_bool() { 1 } else { 0 })
        .unwrap_or(0);

    let (site_user_id, site_user_login, site_user_email) = if !email.is_empty() {
        let rows = ctx.upgrade_query_rows(&format!(
            "SELECT ID, user_login, user_email FROM {users_tbl} WHERE user_email = {} LIMIT 1",
            sql_quote(email.as_bytes())
        ))?;
        if let Some(r) = rows.first() {
            (
                col_i64(r, "ID"),
                col_str(r, "user_login"),
                col_str(r, "user_email"),
            )
        } else {
            (
                current_user_id,
                current_user_login.to_owned(),
                current_user_email.to_owned(),
            )
        }
    } else {
        (
            current_user_id,
            current_user_login.to_owned(),
            current_user_email.to_owned(),
        )
    };
    if email.is_empty() {
        email = site_user_email;
    }

    let template = val_str(&wprs_options::get(ctx, "template", None)?);
    let stylesheet = val_str(&wprs_options::get(ctx, "stylesheet", None)?);
    let mut allowed_themes = PhpArray::new();
    allowed_themes.insert(k(&stylesheet), Value::Bool(true));
    if template != stylesheet {
        allowed_themes.insert(k(&template), Value::Bool(true));
    }
    if default_theme != stylesheet && default_theme != template {
        allowed_themes.insert(k(default_theme), Value::Bool(true));
    }

    let mut admin_logins: Vec<String> = vec![site_user_login];
    let cap_key = format!("{prefix}capabilities");
    let admin_rows = ctx.upgrade_query_rows(&format!(
        "SELECT u.user_login FROM {users_tbl} u \
         INNER JOIN {um_tbl} m ON u.ID = m.user_id \
         WHERE m.meta_key = {} AND m.meta_value LIKE '%\"administrator\"%'",
        sql_quote(cap_key.as_bytes())
    ))?;
    for row in admin_rows {
        let login = col_str(&row, "user_login");
        if !admin_logins.contains(&login) {
            admin_logins.push(login);
        }
    }
    let mut site_admins = PhpArray::new();
    for (i, login) in admin_logins.iter().enumerate() {
        site_admins.insert(Key::Int(i as i64), sv(login));
    }

    let mut illegal = vec![
        "www",
        "web",
        "root",
        "admin",
        "main",
        "invite",
        "administrator",
        "files",
    ];
    if subdomain_install == 0 {
        illegal.push("blog");
    }
    let mut illegal_arr = PhpArray::new();
    for (i, name) in illegal.iter().enumerate() {
        illegal_arr.insert(Key::Int(i as i64), sv(name));
    }

    let siteurl = val_str(&wprs_options::get(ctx, "siteurl", None)?);
    let initial_db = wprs_options::get(ctx, "initial_db_version", None)?;
    let db_ver: i64 = wprs_db::DB_VERSION.parse().unwrap_or(61245);

    let mut sitemeta = PhpArray::new();
    sitemeta.insert(k("site_name"), sv("My Network"));
    sitemeta.insert(k("admin_email"), sv(&email));
    sitemeta.insert(k("admin_user_id"), Value::Int(site_user_id));
    sitemeta.insert(k("registration"), sv("none"));
    sitemeta.insert(k("upload_filetypes"), sv("jpg jpeg png gif pdf"));
    sitemeta.insert(k("blog_upload_space"), Value::Int(100));
    sitemeta.insert(k("fileupload_maxk"), Value::Int(1500));
    sitemeta.insert(k("site_admins"), Value::Array(site_admins));
    sitemeta.insert(k("allowedthemes"), Value::Array(allowed_themes));
    sitemeta.insert(k("illegal_names"), Value::Array(illegal_arr));
    sitemeta.insert(k("wpmu_upgrade_site"), Value::Int(db_ver));
    sitemeta.insert(
        k("welcome_email"),
        sv("Welcome USERNAME to SITE_NAME at BLOG_URL"),
    );
    sitemeta.insert(k("first_post"), sv("Welcome to %s."));
    sitemeta.insert(k("siteurl"), sv(&format!("{siteurl}/")));
    sitemeta.insert(k("add_new_users"), sv("0"));
    sitemeta.insert(k("upload_space_check_disabled"), sv("1"));
    sitemeta.insert(k("subdomain_install"), Value::Int(subdomain_install));
    sitemeta.insert(k("ms_files_rewriting"), sv("0"));
    sitemeta.insert(k("user_count"), Value::Bool(false));
    sitemeta.insert(k("initial_db_version"), initial_db);
    sitemeta.insert(k("active_sitewide_plugins"), Value::Array(PhpArray::new()));
    sitemeta.insert(k("WPLANG"), sv("en_US"));

    // wp_parse_args($meta, $sitemeta)
    for (mk, mv) in meta.iter() {
        sitemeta.insert(mk.clone(), mv.clone());
    }

    let filtered = apply_filters(
        ctx,
        "populate_network_meta",
        Value::Array(sitemeta),
        &[Value::Int(network_id)],
    );
    let Value::Array(final_meta) = filtered else {
        return Ok(());
    };

    let mut tuples = Vec::new();
    for (mk, mv) in final_meta.iter() {
        let key_s = match mk {
            Key::String(b) => String::from_utf8_lossy(b).into_owned(),
            Key::Int(i) => i.to_string(),
        };
        let val_s = match mv {
            Value::Array(_) => wp_serialize_php(mv),
            _ => val_str(mv),
        };
        tuples.push(format!(
            "( {network_id}, {}, {})",
            sql_quote(key_s.as_bytes()),
            sql_quote(val_s.as_bytes())
        ));
    }
    if !tuples.is_empty() {
        ctx.upgrade_execute(&format!(
            "INSERT INTO {sitemeta_tbl} ( site_id, meta_key, meta_value ) VALUES {}",
            tuples.join(", ")
        ))?;
    }
    Ok(())
}

/// `wp-admin/includes/schema.php::populate_network()`.
///
/// Returns `Value::Bool(true)` on success, or an error array `{ "error_codes": [...] }`.
#[allow(clippy::too_many_arguments)]
pub fn populate_network<C: UpgradeDbContext>(
    ctx: &mut C,
    network_id: i64,
    domain: &str,
    email: &str,
    site_name: &str,
    path: &str,
    subdomain_install: bool,
    current_user_id: i64,
    current_user_login: &str,
    current_user_email: &str,
    default_theme: &str,
) -> Result<Value, ModelError> {
    do_action(
        ctx,
        "before_populate_network",
        &[
            Value::Int(network_id),
            sv(domain),
            sv(email),
            sv(site_name),
            sv(path),
            Value::Bool(subdomain_install),
        ],
    );

    let prefix = ctx.upgrade_prefix().to_owned();
    let site_tbl = format!("{prefix}site");
    let sitemeta_tbl = format!("{prefix}sitemeta");
    let blogs_tbl = format!("{prefix}blogs");

    let mut err_codes: Vec<&'static str> = Vec::new();
    if domain.is_empty() {
        err_codes.push("empty_domain");
    }
    if site_name.is_empty() {
        err_codes.push("empty_sitename");
    }
    let existing = ctx.upgrade_query_rows(&format!(
        "SELECT id FROM {site_tbl} WHERE id = {network_id}"
    ))?;
    if existing.first().map(|r| col_i64(r, "id")) == Some(network_id) {
        err_codes.push("siteid_exists");
    }
    if !is_valid_email(email) {
        err_codes.push("invalid_email");
    }

    if !err_codes.is_empty() {
        let mut codes_arr = PhpArray::new();
        for (i, c) in err_codes.iter().enumerate() {
            codes_arr.insert(Key::Int(i as i64), sv(c));
        }
        let mut err = PhpArray::new();
        err.insert(k("error_codes"), Value::Array(codes_arr));
        return Ok(Value::Array(err));
    }

    let final_net_id = if network_id == 1 {
        ctx.upgrade_execute(&format!(
            "INSERT INTO {site_tbl} (domain, path) VALUES ({}, {})",
            sql_quote(domain.as_bytes()),
            sql_quote(path.as_bytes())
        ))?;
        last_insert_id(ctx)?
    } else {
        ctx.upgrade_execute(&format!(
            "INSERT INTO {site_tbl} (id, domain, path) VALUES ({network_id}, {}, {})",
            sql_quote(domain.as_bytes()),
            sql_quote(path.as_bytes())
        ))?;
        network_id
    };

    let mut meta = PhpArray::new();
    meta.insert(k("admin_email"), sv(email));
    meta.insert(k("site_name"), sv(site_name));
    meta.insert(k("subdomain_install"), Value::Bool(subdomain_install));
    populate_network_meta(
        ctx,
        final_net_id,
        meta,
        current_user_id,
        current_user_login,
        current_user_email,
        default_theme,
    )?;

    // Single-site upgrade to multisite path:
    ctx.upgrade_execute(&format!(
        "INSERT INTO {blogs_tbl} (site_id, blog_id, domain, path, registered) VALUES ({final_net_id}, 1, {}, {}, NOW())",
        sql_quote(domain.as_bytes()),
        sql_quote(path.as_bytes())
    ))?;
    let blog_id = last_insert_id(ctx)?;

    let admin_rows = ctx.upgrade_query_rows(&format!(
        "SELECT meta_value FROM {sitemeta_tbl} WHERE meta_key = 'admin_user_id' AND site_id = {final_net_id} LIMIT 1"
    ))?;
    let site_user_id = admin_rows
        .first()
        .map(|r| col_i64(r, "meta_value"))
        .unwrap_or(0);
    if site_user_id > 0 {
        upsert_user_meta(ctx, site_user_id, "source_domain", domain)?;
        upsert_user_meta(ctx, site_user_id, "primary_blog", &blog_id.to_string())?;
    }

    ctx.upgrade_execute(&format!(
        "INSERT INTO {sitemeta_tbl} (site_id, meta_key, meta_value) VALUES ({final_net_id}, 'main_site', {})",
        sql_quote(blog_id.to_string().as_bytes())
    ))?;

    let new_struct = if subdomain_install {
        "/%year%/%monthnum%/%day%/%postname%/"
    } else {
        "/blog/%year%/%monthnum%/%day%/%postname%/"
    };
    wprs_options::update(ctx, "permalink_structure", sv(new_struct), &Value::Null)?;

    do_action(
        ctx,
        "after_upgrade_to_multisite",
        &[
            Value::Int(final_net_id),
            sv(domain),
            sv(email),
            sv(site_name),
            sv(path),
            Value::Bool(subdomain_install),
        ],
    );

    if !subdomain_install {
        return Ok(Value::Bool(true));
    }

    let probe_url = format!("http://wprsdns.{domain}");
    let mut req_args = PhpArray::new();
    req_args.insert(k("timeout"), Value::Int(5));
    req_args.insert(k("httpversion"), sv("1.1"));
    let resp = apply_filters(
        ctx,
        "pre_http_request",
        Value::Bool(false),
        &[Value::Array(req_args), sv(&probe_url)],
    );
    let vhost_ok = response_code(&resp) == 200;
    if !vhost_ok {
        let mut codes_arr = PhpArray::new();
        codes_arr.insert(Key::Int(0), sv("no_wildcard_dns"));
        let mut err = PhpArray::new();
        err.insert(k("error_codes"), Value::Array(codes_arr));
        return Ok(Value::Array(err));
    }

    do_action(
        ctx,
        "after_populate_network",
        &[
            Value::Int(final_net_id),
            sv(domain),
            sv(email),
            sv(site_name),
            sv(path),
            Value::Bool(subdomain_install),
        ],
    );

    Ok(Value::Bool(true))
}

fn response_code(resp: &Value) -> i64 {
    let Value::Array(arr) = resp else {
        return 0;
    };
    let Some(Value::Array(r)) = arr.get(&k("response")) else {
        return 0;
    };
    r.get(&k("code")).map(Value::to_int).unwrap_or(0)
}

/// `wp-admin/includes/schema.php::populate_site_meta()`.
pub fn populate_site_meta<C: UpgradeDbContext>(
    ctx: &mut C,
    site_id: i64,
    meta: PhpArray,
    is_multisite: bool,
) -> Result<(), ModelError> {
    if !is_multisite {
        return Ok(());
    }
    let prefix = ctx.upgrade_prefix().to_owned();
    let blogmeta_tbl = format!("{prefix}blogmeta");

    let exists = ctx.upgrade_query_rows(&format!(
        "SHOW TABLES LIKE {}",
        sql_quote(blogmeta_tbl.as_bytes())
    ))?;
    if exists.is_empty() || meta.is_empty() {
        return Ok(());
    }

    let filtered = apply_filters(
        ctx,
        "populate_site_meta",
        Value::Array(meta),
        &[Value::Int(site_id)],
    );
    let Value::Array(site_meta) = filtered else {
        return Ok(());
    };

    let mut tuples = Vec::new();
    for (mk, mv) in site_meta.iter() {
        let key_s = match mk {
            Key::String(b) => String::from_utf8_lossy(b).into_owned(),
            Key::Int(i) => i.to_string(),
        };
        let val_s = match mv {
            Value::Array(_) => wp_serialize_php(mv),
            _ => val_str(mv),
        };
        tuples.push(format!(
            "( {site_id}, {}, {})",
            sql_quote(key_s.as_bytes()),
            sql_quote(val_s.as_bytes())
        ));
    }
    if !tuples.is_empty() {
        ctx.upgrade_execute(&format!(
            "INSERT INTO {blogmeta_tbl} ( blog_id, meta_key, meta_value ) VALUES {}",
            tuples.join(", ")
        ))?;
    }
    Ok(())
}

fn get_site_opt<C: UpgradeDbContext>(ctx: &mut C, opt: &str) -> Result<Value, ModelError> {
    Ok(wprs_options::get(ctx, opt, Some(Value::Bool(false)))?)
}

fn update_site_opt<C: UpgradeDbContext>(
    ctx: &mut C,
    opt: &str,
    val: Value,
) -> Result<(), ModelError> {
    if matches!(
        opt,
        "illegal_names" | "limited_email_domains" | "banned_email_domains" | "WPLANG"
    ) {
        let opt_tbl = ctx.upgrade_table("options")?;
        let encoded = wprs_php::encode_stored(&val).map_err(|_| ModelError::Database)?;
        let exists = ctx.upgrade_query_rows(&format!(
            "SELECT option_id FROM {opt_tbl} WHERE option_name = {} LIMIT 1",
            sql_quote(opt.as_bytes())
        ))?;
        if exists.is_empty() {
            ctx.upgrade_execute(&format!(
                "INSERT INTO {opt_tbl} (option_name, option_value, autoload) VALUES ({}, {}, 'off')",
                sql_quote(opt.as_bytes()),
                sql_quote(&encoded)
            ))?;
        } else {
            ctx.upgrade_execute(&format!(
                "UPDATE {opt_tbl} SET option_value = {} WHERE option_name = {}",
                sql_quote(&encoded),
                sql_quote(opt.as_bytes())
            ))?;
        }
        return Ok(());
    }
    wprs_options::update(ctx, opt, val, &Value::Null)?;
    Ok(())
}

fn delete_site_opt<C: UpgradeDbContext>(ctx: &mut C, opt: &str) -> Result<(), ModelError> {
    wprs_options::delete(ctx, opt)?;
    Ok(())
}

/// `wp-admin/includes/upgrade.php::upgrade_network()`.
pub fn upgrade_network<C: UpgradeDbContext>(
    ctx: &mut C,
    wp_current_db_version: i64,
    db_charset: &str,
    is_multisite: bool,
) -> Result<(), ModelError> {
    let prefix = ctx.upgrade_prefix().to_owned();
    let sitemeta_tbl = format!("{prefix}sitemeta");
    let um_tbl = ctx.upgrade_table("usermeta")?;
    let site_tbl = format!("{prefix}site");
    let signups_tbl = format!("{prefix}signups");

    if wp_current_db_version < 11549 {
        let wpmu_p = get_site_opt(ctx, "wpmu_sitewide_plugins")?;
        let active_p = get_site_opt(ctx, "active_sitewide_plugins")?;
        if wpmu_p.to_bool() {
            let mut merged = match active_p {
                Value::Array(a) => a,
                _ => PhpArray::new(),
            };
            if let Value::Array(wp_a) = wpmu_p {
                for (mk, mv) in wp_a.iter() {
                    merged.insert(mk.clone(), mv.clone());
                }
            }
            update_site_opt(ctx, "active_sitewide_plugins", Value::Array(merged))?;
        }
        delete_site_opt(ctx, "wpmu_sitewide_plugins")?;
        delete_site_opt(ctx, "deactivated_sitewide_plugins")?;

        let sm_exists = ctx.upgrade_query_rows(&format!(
            "SHOW TABLES LIKE {}",
            sql_quote(sitemeta_tbl.as_bytes())
        ))?;
        if !sm_exists.is_empty() {
            let mut start = 0usize;
            loop {
                let rows = ctx.upgrade_query_rows(&format!(
                    "SELECT meta_key, meta_value FROM {sitemeta_tbl} ORDER BY meta_id LIMIT {start}, 20"
                ))?;
                if rows.is_empty() {
                    break;
                }
                for row in &rows {
                    let mk = col_str(row, "meta_key");
                    let raw = col_bytes(row, "meta_value").unwrap_or(b"");
                    if wprs_php::php_unserialize(raw).is_err() {
                        let unslashed = stripslashes(raw);
                        if unslashed != raw {
                            update_site_opt(ctx, &mk, Value::String(unslashed))?;
                        }
                    }
                }
                start += 20;
            }
        }
    }

    if wp_current_db_version < 13576 {
        update_site_opt(ctx, "global_terms_enabled", sv("1"))?;
    }

    if wp_current_db_version < 19390 {
        update_site_opt(ctx, "initial_db_version", Value::Int(wp_current_db_version))?;
    }

    if wp_current_db_version < 19470
        && matches!(
            get_site_opt(ctx, "active_sitewide_plugins")?,
            Value::Bool(false)
        )
    {
        update_site_opt(
            ctx,
            "active_sitewide_plugins",
            Value::Array(PhpArray::new()),
        )?;
    }

    if wp_current_db_version < 20148 {
        let allowedthemes = get_site_opt(ctx, "allowedthemes")?;
        let allowed_themes = get_site_opt(ctx, "allowed_themes")?;
        if matches!(allowedthemes, Value::Bool(false))
            && let Value::Array(at) = allowed_themes
            && !at.is_empty()
        {
            update_site_opt(ctx, "allowedthemes", Value::Array(PhpArray::new()))?;
            delete_site_opt(ctx, "allowed_themes")?;
        }
    }

    if wp_current_db_version < 21823 {
        update_site_opt(ctx, "ms_files_rewriting", sv("1"))?;
    }

    if wp_current_db_version < 24448
        && let Value::Array(inames) = get_site_opt(ctx, "illegal_names")?
        && inames.iter().count() == 1
        && let Some((_, first_v)) = inames.iter().next()
    {
        let joined = val_str(first_v);
        let mut split_arr = PhpArray::new();
        for (i, part) in joined.split(' ').enumerate() {
            split_arr.insert(Key::Int(i as i64), sv(part));
        }
        update_site_opt(ctx, "illegal_names", Value::Array(split_arr))?;
    }

    if wp_current_db_version < 31351
        && db_charset == "utf8mb4"
        && wp_should_upgrade_global_tables(ctx)
    {
        let _ = ctx.upgrade_execute(&format!(
            "ALTER TABLE {um_tbl} DROP INDEX meta_key, ADD INDEX meta_key(meta_key(191))"
        ));
        let _ = ctx.upgrade_execute(&format!(
            "ALTER TABLE {site_tbl} DROP INDEX domain, ADD INDEX domain(domain(140),path(51))"
        ));
        let _ = ctx.upgrade_execute(&format!(
            "ALTER TABLE {sitemeta_tbl} DROP INDEX meta_key, ADD INDEX meta_key(meta_key(191))"
        ));
        let _ = ctx.upgrade_execute(&format!(
            "ALTER TABLE {signups_tbl} DROP INDEX domain_path, ADD INDEX domain_path(domain(140),path(51))"
        ));

        for t in [
            format!("{prefix}users"),
            format!("{prefix}usermeta"),
            format!("{prefix}blogs"),
            format!("{prefix}blogmeta"),
            signups_tbl.clone(),
            site_tbl.clone(),
            sitemeta_tbl.clone(),
            format!("{prefix}registration_log"),
        ] {
            let chk =
                ctx.upgrade_query_rows(&format!("SHOW TABLES LIKE {}", sql_quote(t.as_bytes())))?;
            if !chk.is_empty() {
                let _ = maybe_convert_table_to_utf8mb4(ctx, &t);
            }
        }
    }

    if wp_current_db_version < 33055
        && db_charset == "utf8mb4"
        && wp_should_upgrade_global_tables(ctx)
        && let Ok(indexes) = ctx.upgrade_query_rows(&format!("SHOW INDEXES FROM {signups_tbl}"))
    {
        let needs = indexes.iter().any(|r| {
            col_str(r, "Key_name") == "domain_path"
                && col_str(r, "Column_name") == "domain"
                && col_str(r, "Sub_part") != "140"
        });
        if needs {
            let _ = ctx.upgrade_execute(&format!(
                "ALTER TABLE {signups_tbl} DROP INDEX domain_path, ADD INDEX domain_path(domain(140),path(51))"
            ));
        }
    }

    if wp_current_db_version < 44467 {
        delete_site_opt(ctx, "site_meta_supported")?;
        if is_multisite {
            let blogmeta_tbl = format!("{prefix}blogmeta");
            let has_bm = !ctx
                .upgrade_query_rows(&format!(
                    "SHOW TABLES LIKE {}",
                    sql_quote(blogmeta_tbl.as_bytes())
                ))?
                .is_empty();
            update_site_opt(
                ctx,
                "site_meta_supported",
                sv(if has_bm { "1" } else { "0" }),
            )?;
        }
    }

    let _ = BTreeSet::<String>::new();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn email_validation_basics() {
        assert!(is_valid_email("admin@example.com"));
        assert!(!is_valid_email("bad"));
        assert!(!is_valid_email("a@b"));
        assert!(!is_valid_email("a@b.c"));
    }

    #[test]
    fn addslashes_escapes_quotes_and_backslashes() {
        assert_eq!(addslashes_bytes(b"a'b\"c\\d"), b"a\\'b\\\"c\\\\d");
    }
}
