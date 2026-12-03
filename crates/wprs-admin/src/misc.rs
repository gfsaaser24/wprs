//! `wp-admin/includes/misc.php` remaining local functions and hooks.
//!
//! Ported from pinned WordPress 7.1.4:
//! `update_recently_edited`, `update_home_siteurl`, `set_screen_options`,
//! `wp_color_scheme_settings`, `wp_admin_viewport_meta`,
//! `wp_refresh_heartbeat_nonces`, `heartbeat_autosave`,
//! `wp_admin_canonical_url`, `wp_check_php_version` (cached/filter path),
//! and hooks `admin_viewport_meta`, `documentation_ignore_functions`,
//! `set-screen-option`, `wp_admin_canonical_url`, `wp_is_php_version_acceptable`.

use crate::upgrade_helpers::UpgradeDbContext;
use wprs_formatting::url::esc_url;
use wprs_hooks::apply_filters;
use wprs_model::ModelError;
use wprs_options::site_transients;
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn str_val(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn sql_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '\0' => out.push_str("\\0"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(c),
        }
    }
    out
}

fn esc_attr_simple(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn sanitize_key_simple(s: &str) -> String {
    s.to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-'))
        .collect()
}

fn json_escape_hex_tag(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '<' => out.push_str("\\u003C"),
            '>' => out.push_str("\\u003E"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `wp-admin/includes/misc.php::update_recently_edited()`.
pub fn update_recently_edited<C: UpgradeDbContext>(
    ctx: &mut C,
    file: &str,
) -> Result<Vec<String>, ModelError> {
    let raw = wprs_options::get(ctx, "recently_edited", None)?;
    let mut oldfiles: Vec<String> = match raw {
        Value::Array(arr) => arr
            .iter()
            .map(|(_, v)| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .collect(),
        Value::Bool(false) | Value::Null => Vec::new(),
        other => {
            let s = String::from_utf8_lossy(&other.to_string_bytes()).into_owned();
            if s.is_empty() { vec![] } else { vec![s] }
        }
    };

    let mut next = Vec::with_capacity(oldfiles.len() + 1);
    next.push(file.to_owned());
    for f in oldfiles.drain(..) {
        if !next.contains(&f) {
            next.push(f);
        }
    }
    if next.len() > 5 {
        next.truncate(5);
    }

    let mut php_arr = PhpArray::new();
    for (i, f) in next.iter().enumerate() {
        php_arr.insert(Key::Int(i as i64), str_val(f));
    }
    wprs_options::update(ctx, "recently_edited", Value::Array(php_arr), &Value::Null)?;
    Ok(next)
}

/// `wp-admin/includes/misc.php::update_home_siteurl()`.
pub fn update_home_siteurl<C: UpgradeDbContext>(
    ctx: &mut C,
    _old_value: &str,
    _value: &str,
    installing: bool,
) -> Result<(), ModelError> {
    if installing {
        return Ok(());
    }
    let _ = wprs_options::delete(ctx, "rewrite_rules")?;
    Ok(())
}

/// `wp-admin/includes/misc.php::wp_doc_link_parse()` — applies `documentation_ignore_functions`.
pub fn filter_documentation_ignore_functions<C: UpgradeDbContext>(
    ctx: &mut C,
    ignore_functions: Vec<String>,
) -> Vec<String> {
    let mut arr = PhpArray::new();
    for (i, f) in ignore_functions.iter().enumerate() {
        arr.insert(Key::Int(i as i64), str_val(f));
    }
    let filtered = apply_filters(
        ctx,
        "documentation_ignore_functions",
        Value::Array(arr),
        &[],
    );
    let mut out = Vec::new();
    if let Value::Array(a) = filtered {
        for (_, v) in a.iter() {
            let s = String::from_utf8_lossy(&v.to_string_bytes()).into_owned();
            if !out.contains(&s) {
                out.push(s);
            }
        }
    }
    out
}

/// `wp-admin/includes/misc.php::set_screen_options()` (core validation, filters, and usermeta write).
pub fn set_screen_options<C: UpgradeDbContext>(
    ctx: &mut C,
    user_id: i64,
    option_in: &str,
    value_in: &Value,
) -> Result<bool, ModelError> {
    if user_id <= 0 {
        return Ok(false);
    }
    if sanitize_key_simple(option_in) != option_in {
        return Ok(false);
    }

    let mut option = option_in.to_owned();
    let mut map_option = option.clone();
    let typ = map_option.replace("edit_", "").replace("_per_page", "");

    const CORE_TAXONOMIES: &[&str] = &[
        "category",
        "post_tag",
        "nav_menu",
        "link_category",
        "post_format",
        "wp_theme",
        "wp_template_part_area",
        "wp_pattern_category",
    ];
    const CORE_POST_TYPES: &[&str] = &[
        "post",
        "page",
        "attachment",
        "revision",
        "nav_menu_item",
        "custom_css",
        "customize_changeset",
        "oembed_cache",
        "user_request",
        "wp_block",
        "wp_template",
        "wp_template_part",
        "wp_global_styles",
        "wp_navigation",
        "wp_font_family",
        "wp_font_face",
    ];

    if CORE_TAXONOMIES.contains(&typ.as_str()) {
        map_option = "edit_tags_per_page".to_owned();
    } else if CORE_POST_TYPES.contains(&typ.as_str()) {
        map_option = "edit_per_page".to_owned();
    } else {
        option = option.replace('-', "_");
    }

    let final_val: Value = match map_option.as_str() {
        "edit_per_page"
        | "users_per_page"
        | "edit_comments_per_page"
        | "upload_per_page"
        | "edit_tags_per_page"
        | "plugins_per_page"
        | "export_personal_data_requests_per_page"
        | "remove_personal_data_requests_per_page"
        | "sites_network_per_page"
        | "users_network_per_page"
        | "site_users_network_per_page"
        | "plugins_network_per_page"
        | "themes_network_per_page"
        | "site_themes_network_per_page" => {
            let n = value_in.to_int();
            if !(1..=999).contains(&n) {
                return Ok(false);
            }
            Value::Int(n)
        }
        _ => {
            let mut screen_option = Value::Bool(false);
            if option.ends_with("_page") || option == "layout_columns" {
                screen_option = apply_filters(
                    ctx,
                    "set-screen-option",
                    screen_option,
                    &[str_val(&option), value_in.clone()],
                );
            }
            let filtered = apply_filters(
                ctx,
                &format!("set_screen_option_{option}"),
                screen_option,
                &[str_val(&option), value_in.clone()],
            );
            if matches!(filtered, Value::Bool(false)) {
                return Ok(false);
            }
            filtered
        }
    };

    let val_str = String::from_utf8_lossy(&final_val.to_string_bytes()).into_owned();
    let usermeta = ctx.upgrade_table("usermeta")?;
    let existing = ctx.upgrade_query_rows(&format!(
        "SELECT umeta_id FROM {usermeta} WHERE user_id = {user_id} AND meta_key = '{}' LIMIT 1",
        sql_escape(&option)
    ))?;
    if existing.is_empty() {
        ctx.upgrade_execute(&format!(
            "INSERT INTO {usermeta} (user_id, meta_key, meta_value) VALUES ({user_id}, '{}', '{}')",
            sql_escape(&option),
            sql_escape(&val_str)
        ))?;
    } else {
        ctx.upgrade_execute(&format!(
            "UPDATE {usermeta} SET meta_value = '{}' WHERE user_id = {user_id} AND meta_key = '{}'",
            sql_escape(&val_str),
            sql_escape(&option)
        ))?;
    }
    Ok(true)
}

/// `wp-admin/includes/misc.php::wp_color_scheme_settings()`.
pub fn wp_color_scheme_settings(icon_colors: Option<&PhpArray>) -> String {
    let mut default_icons = PhpArray::new();
    default_icons.insert(key("base"), str_val("#a7aaad"));
    default_icons.insert(key("focus"), str_val("#72aee6"));
    default_icons.insert(key("current"), str_val("#fff"));

    let icons = match icon_colors {
        Some(a) if !a.is_empty() => a,
        _ => &default_icons,
    };
    let pairs: Vec<String> = icons
        .iter()
        .map(|(k, v)| {
            let ks = match k {
                Key::Int(i) => i.to_string(),
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
            };
            let vs = String::from_utf8_lossy(&v.to_string_bytes()).into_owned();
            format!("{}:{}", json_escape_hex_tag(&ks), json_escape_hex_tag(&vs))
        })
        .collect();
    format!(
        "<script>var _wpColorScheme = {{\"icons\":{{{}}}}};</script>\n",
        pairs.join(",")
    )
}

/// `wp-admin/includes/misc.php::wp_admin_viewport_meta()`.
pub fn wp_admin_viewport_meta<C: UpgradeDbContext>(ctx: &mut C) -> String {
    let raw = apply_filters(
        ctx,
        "admin_viewport_meta",
        str_val("width=device-width,initial-scale=1.0"),
        &[],
    );
    let s = String::from_utf8_lossy(&raw.to_string_bytes()).into_owned();
    if s.is_empty() || s == "0" {
        return String::new();
    }
    format!(
        "<meta name=\"viewport\" content=\"{}\">",
        esc_attr_simple(&s)
    )
}

/// `wp-admin/includes/misc.php::wp_refresh_heartbeat_nonces()`.
pub fn wp_refresh_heartbeat_nonces(
    mut response: PhpArray,
    rest_nonce: &str,
    heartbeat_nonce: &str,
) -> PhpArray {
    response.insert(key("rest_nonce"), str_val(rest_nonce));
    response.insert(key("heartbeat_nonce"), str_val(heartbeat_nonce));
    response
}

/// `wp-admin/includes/misc.php::heartbeat_autosave()`.
pub fn heartbeat_autosave(
    mut response: PhpArray,
    data: &PhpArray,
    saved: Option<&Value>,
    formatted_time: &str,
) -> PhpArray {
    let has_autosave = data.get(&key("wp_autosave")).is_some_and(Value::to_bool);
    if !has_autosave {
        return response;
    }
    let mut entry = PhpArray::new();
    match saved {
        Some(Value::Object { class, properties }) if class == "WP_Error" => {
            let msg = properties
                .get(&key("errors"))
                .and_then(|v| match v {
                    Value::Array(errs) => errs.iter().next().and_then(|(_, list)| match list {
                        Value::Array(m) => m.iter().next().map(|(_, s)| {
                            String::from_utf8_lossy(&s.to_string_bytes()).into_owned()
                        }),
                        _ => None,
                    }),
                    _ => None,
                })
                .unwrap_or_default();
            entry.insert(key("success"), Value::Bool(false));
            entry.insert(key("message"), str_val(&msg));
        }
        None => {
            entry.insert(key("success"), Value::Bool(false));
            entry.insert(key("message"), str_val("Error while saving."));
        }
        Some(v) if !v.to_bool() => {
            entry.insert(key("success"), Value::Bool(false));
            entry.insert(key("message"), str_val("Error while saving."));
        }
        Some(_) => {
            entry.insert(key("success"), Value::Bool(true));
            entry.insert(
                key("message"),
                str_val(&format!("Draft saved at {formatted_time}.")),
            );
        }
    }
    response.insert(key("wp_autosave"), Value::Array(entry));
    response
}

const REMOVABLE_QUERY_ARGS: &[&str] = &[
    "activate",
    "activated",
    "admin_email_remind_later",
    "approved",
    "core-major-auto-updates-saved",
    "deactivate",
    "delete_count",
    "deleted",
    "disabled",
    "doing_wp_cron",
    "enabled",
    "error",
    "hotkeys_highlight_first",
    "hotkeys_highlight_last",
    "ids",
    "locked",
    "message",
    "same",
    "saved",
    "settings-updated",
    "skipped",
    "spammed",
    "trashed",
    "unspammed",
    "untrashed",
    "update",
    "updated",
    "wp-post-new-reload",
];

fn remove_removable_query_args(url: &str) -> String {
    let Some((base, qs)) = url.split_once('?') else {
        return url.to_owned();
    };
    let kept: Vec<&str> = qs
        .split('&')
        .filter(|pair| {
            let k = pair.split('=').next().unwrap_or("");
            !k.is_empty() && !REMOVABLE_QUERY_ARGS.contains(&k)
        })
        .collect();
    if kept.is_empty() {
        base.to_owned()
    } else {
        format!("{base}?{}", kept.join("&"))
    }
}

/// `wp-admin/includes/misc.php::wp_admin_canonical_url()`.
pub fn wp_admin_canonical_url<C: UpgradeDbContext>(ctx: &mut C, current_url: &str) -> String {
    let stripped = remove_removable_query_args(current_url);
    let filtered = apply_filters(ctx, "wp_admin_canonical_url", str_val(&stripped), &[]);
    let escaped = esc_url(ctx, filtered, Value::Null, str_val("display"))
        .unwrap_or_else(|_| str_val(&stripped));
    let href = String::from_utf8_lossy(&escaped.to_string_bytes()).into_owned();
    format!(
        "\t<link id=\"wp-admin-canonical\" rel=\"canonical\" href=\"{href}\" />\n\t<script>\n\t\tif ( window.history.replaceState ) {{\n\t\t\twindow.history.replaceState( null, null, document.getElementById( 'wp-admin-canonical' ).href + window.location.hash );\n\t\t}}\n\t</script>\n\t"
    )
}

/// `wp-admin/includes/misc.php::wp_check_php_version()` — cached transient +
/// `wp_is_php_version_acceptable` filter path (offline, no wordpress.org HTTP).
pub fn wp_check_php_version_cached<C: UpgradeDbContext>(
    ctx: &mut C,
    version: &str,
    transient_md5: &str,
) -> Result<Value, ModelError> {
    let raw = site_transients::get(ctx, &format!("php_check_{transient_md5}"))?;
    let Value::Array(mut response) = raw else {
        return Ok(Value::Bool(false));
    };
    if response
        .get(&key("is_acceptable"))
        .is_some_and(Value::to_bool)
    {
        let acceptable = apply_filters(
            ctx,
            "wp_is_php_version_acceptable",
            Value::Bool(true),
            &[str_val(version)],
        )
        .to_bool();
        response.insert(key("is_acceptable"), Value::Bool(acceptable));
    }
    response.insert(key("is_lower_than_future_minimum"), Value::Bool(false));
    let major: u64 = version
        .split('.')
        .next()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8);
    if major < 8 {
        response.insert(key("is_lower_than_future_minimum"), Value::Bool(true));
        response.insert(key("is_acceptable"), Value::Bool(false));
    }
    Ok(Value::Array(response))
}
