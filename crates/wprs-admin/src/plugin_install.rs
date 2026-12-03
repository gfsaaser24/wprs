//! `wp-admin/includes/plugin-install.php` offline/local functions and hooks.
//!
//! Ported from pinned WordPress 7.1.4:
//! `plugins_api` (+ `plugins_api_args`, `plugins_api`, `plugins_api_result`),
//! `install_popular_tags`, `install_search_form`, `install_plugins_upload`,
//! `install_plugins_favorites_form`, `install_plugin_install_status`,
//! and `wp_get_plugin_action_button`.

use crate::plugin::get_plugins;
use crate::update::WP_VERSION;
use crate::upgrade_helpers::{__get_option, UpgradeDbContext};
use std::path::Path;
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

fn esc_attr_simple(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn wp_error_val(code: &str, message: &str) -> Value {
    let mut list = PhpArray::new();
    list.insert(Key::Int(0), str_val(message));
    let mut errs = PhpArray::new();
    errs.insert(key(code), Value::Array(list));
    let mut props = PhpArray::new();
    props.insert(key("errors"), Value::Array(errs));
    props.insert(key("error_data"), Value::Array(PhpArray::new()));
    Value::Object {
        class: "WP_Error".into(),
        properties: props,
    }
}

fn is_wp_error(v: &Value) -> bool {
    matches!(v, Value::Object { class, .. } if class == "WP_Error")
}

fn admin_url_str<C: UpgradeDbContext>(ctx: &mut C, path: &str) -> Result<String, ModelError> {
    let siteurl = __get_option(ctx, "siteurl")?;
    let base = String::from_utf8_lossy(&siteurl.to_string_bytes()).into_owned();
    Ok(format!("{}/wp-admin/{path}", base.trim_end_matches('/')))
}

fn version_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let parse = |s: &str| -> Vec<u64> {
        let core = s.split(['-', '+']).next().unwrap_or(s);
        core.split('.')
            .map(|p| p.parse::<u64>().unwrap_or(0))
            .collect()
    };
    let mut pa = parse(a);
    let mut pb = parse(b);
    let len = pa.len().max(pb.len());
    pa.resize(len, 0);
    pb.resize(len, 0);
    pa.cmp(&pb)
}

/// `wp-admin/includes/plugin-install.php::plugins_api()` (filter pipeline;
/// remote wordpress.org HTTP calls are not performed offline).
pub fn plugins_api<C: UpgradeDbContext>(
    ctx: &mut C,
    action: &str,
    args: Value,
) -> Result<Value, ModelError> {
    let mut props = match args {
        Value::Array(a) => a,
        Value::Object { properties, .. } => properties,
        _ => PhpArray::new(),
    };

    if action == "query_plugins" && props.get(&key("per_page")).is_none() {
        props.insert(key("per_page"), Value::Int(24));
    }
    if props.get(&key("locale")).is_none() {
        props.insert(key("locale"), str_val("en_US"));
    }
    if props.get(&key("wp_version")).is_none() {
        let short_ver: String = WP_VERSION.chars().take(3).collect();
        props.insert(key("wp_version"), str_val(&short_ver));
    }

    let obj = Value::Object {
        class: "stdClass".into(),
        properties: props,
    };
    let filtered_args = apply_filters(ctx, "plugins_api_args", obj, &[str_val(action)]);
    let mut res = apply_filters(
        ctx,
        "plugins_api",
        Value::Bool(false),
        &[str_val(action), filtered_args.clone()],
    );

    if matches!(res, Value::Bool(false)) {
        res = wp_error_val(
            "plugins_api_failed",
            "An unexpected error occurred. Something may be wrong with WordPress.org or this server&#8217;s configuration. If you continue to have problems, please try the <a href=\"https://wordpress.org/support/forums/\">support forums</a>.",
        );
    } else if !is_wp_error(&res)
        && let Value::Object {
            ref mut properties, ..
        } = res
    {
        properties.insert(key("external"), Value::Bool(true));
    }

    Ok(apply_filters(
        ctx,
        "plugins_api_result",
        res,
        &[str_val(action), filtered_args],
    ))
}

/// `wp-admin/includes/plugin-install.php::install_popular_tags()`.
pub fn install_popular_tags<C: UpgradeDbContext>(
    ctx: &mut C,
    args: PhpArray,
    cache_key_md5: &str,
) -> Result<Value, ModelError> {
    let tname = format!("poptags_{cache_key_md5}");
    let cached = site_transients::get(ctx, &tname)?;
    if !matches!(cached, Value::Bool(false)) {
        return Ok(cached);
    }
    let tags = plugins_api(ctx, "hot_tags", Value::Array(args))?;
    if is_wp_error(&tags) {
        return Ok(tags);
    }
    site_transients::set(ctx, &tname, tags.clone(), &Value::Int(3 * 3600))?;
    Ok(tags)
}

/// `wp-admin/includes/plugin-install.php::install_search_form()`.
pub fn install_search_form(search_type: &str, term: &str) -> String {
    let sel = |v: &str| {
        if v == search_type {
            " selected='selected'"
        } else {
            ""
        }
    };
    let esc_term = esc_attr_simple(term);
    format!(
        "\t<form class=\"search-form search-plugins\" method=\"get\">\n\t\t<input type=\"hidden\" name=\"tab\" value=\"search\" />\n\t\t<label for=\"search-plugins\">Search Plugins</label>\n\t\t<input type=\"search\" name=\"s\" id=\"search-plugins\" value=\"{esc_term}\" class=\"wp-filter-search\" />\n\t\t<label class=\"screen-reader-text\" for=\"typeselector\">\n\t\t\tSearch plugins by:\t\t</label>\n\t\t<select name=\"type\" id=\"typeselector\">\n\t\t\t<option value=\"term\"{}>Keyword</option>\n\t\t\t<option value=\"author\"{}>Author</option>\n\t\t\t<option value=\"tag\"{}>Tag</option>\n\t\t</select>\n\t\t<input type=\"submit\" id=\"search-submit\" class=\"button hide-if-js\" value=\"Search Plugins\"  />\t</form>\n\t",
        sel("term"),
        sel("author"),
        sel("tag"),
    )
}

/// `wp-admin/includes/plugin-install.php::install_plugins_upload()`.
pub fn install_plugins_upload<C: UpgradeDbContext>(
    ctx: &mut C,
    nonce: &str,
    referer: &str,
) -> Result<String, ModelError> {
    let raw_action = admin_url_str(ctx, "update.php?action=upload-plugin")?;
    let esc_action_val = esc_url(ctx, str_val(&raw_action), Value::Null, str_val("display"))
        .unwrap_or_else(|_| str_val(&raw_action));
    let action_url = String::from_utf8_lossy(&esc_action_val.to_string_bytes()).into_owned();
    let esc_nonce = esc_attr_simple(nonce);
    let esc_ref = esc_attr_simple(referer);
    Ok(format!(
        "<div class=\"upload-plugin\">\n\t<p class=\"install-help\">If you have a plugin in a .zip format, you may install or update it by uploading it here.</p>\n\t<form method=\"post\" enctype=\"multipart/form-data\" class=\"wp-upload-form\" action=\"{action_url}\">\n\t\t<input type=\"hidden\" id=\"_wpnonce\" name=\"_wpnonce\" value=\"{esc_nonce}\" /><input type=\"hidden\" name=\"_wp_http_referer\" value=\"{esc_ref}\" />\t\t<label class=\"screen-reader-text\" for=\"pluginzip\">\n\t\t\tPlugin zip file\t\t</label>\n\t\t<input type=\"file\" id=\"pluginzip\" name=\"pluginzip\" accept=\".zip\" />\n\t\t<input type=\"submit\" name=\"install-plugin-submit\" id=\"install-plugin-submit\" class=\"button\" value=\"Install Now\"  />\t</form>\n</div>\n\t"
    ))
}

/// `wp-admin/includes/plugin-install.php::install_plugins_favorites_form()`.
pub fn install_plugins_favorites_form(user_fav: &str, nonce: &str) -> String {
    let esc_user = esc_attr_simple(user_fav);
    let esc_nonce = esc_attr_simple(nonce);
    format!(
        "\t<p>If you have marked plugins as favorites on WordPress.org, you can browse them here.</p>\n\t<form method=\"get\">\n\t\t<input type=\"hidden\" name=\"tab\" value=\"favorites\" />\n\t\t<p class=\"favorites-username\">\n\t\t\t<label for=\"user\">Your WordPress.org username:</label>\n\t\t\t<input type=\"search\" id=\"user\" name=\"user\" value=\"{esc_user}\" />\n\t\t\t<input type=\"submit\" class=\"button\" value=\"Get Favorites\" />\n\t\t\t<input type=\"hidden\" id=\"wporg-username-nonce\" name=\"_wpnonce\" value=\"{esc_nonce}\" />\n\t\t</p>\n\t</form>\n\t"
    )
}

/// `wp-admin/includes/plugin-install.php::install_plugin_install_status()`.
pub fn install_plugin_install_status<C: UpgradeDbContext>(
    ctx: &mut C,
    api: &PhpArray,
    wp_plugin_dir: &str,
    mu_plugin_dir: &str,
    nonce_token: &str,
    from_param: Option<&str>,
) -> Result<PhpArray, ModelError> {
    let slug = api
        .get(&key("slug"))
        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
        .unwrap_or_default();
    let api_version = api
        .get(&key("version"))
        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
        .unwrap_or_default();

    let mut status = "install".to_owned();
    let mut url: Value = Value::Bool(false);
    let mut update_file: Value = Value::Bool(false);
    let mut version = String::new();

    let update_plugins = site_transients::get(ctx, "update_plugins")?;
    let resp_opt = match &update_plugins {
        Value::Object { properties, .. } => properties.get(&key("response")),
        Value::Array(a) => a.get(&key("response")),
        _ => None,
    };
    if let Some(Value::Array(resp)) = resp_opt {
        for (file_k, plugin_v) in resp.iter() {
            let p_props = match plugin_v {
                Value::Object { properties, .. } => Some(properties),
                Value::Array(a) => Some(a),
                _ => None,
            };
            let Some(pp) = p_props else { continue };
            let p_slug = pp
                .get(&key("slug"))
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_default();
            if p_slug == slug {
                let file_str = match file_k {
                    Key::Int(i) => i.to_string(),
                    Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                };
                status = "update_available".to_owned();
                update_file = str_val(&file_str);
                version = pp
                    .get(&key("new_version"))
                    .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                    .unwrap_or_default();
                if ctx.upgrade_current_user_can("update_plugins") {
                    let raw = admin_url_str(
                        ctx,
                        &format!(
                            "update.php?action=upgrade-plugin&plugin={file_str}&_wpnonce={nonce_token}"
                        ),
                    )?;
                    url = str_val(&esc_attr_simple(&raw));
                }
                break;
            }
        }
    }

    if status == "install" {
        let slug_dir = format!("{wp_plugin_dir}/{slug}");
        if Path::new(&slug_dir).is_dir() {
            let installed = get_plugins(ctx, &format!("/{slug}"), wp_plugin_dir, mu_plugin_dir);
            if installed.is_empty() {
                if ctx.upgrade_current_user_can("install_plugins") {
                    let raw = admin_url_str(
                        ctx,
                        &format!(
                            "update.php?action=install-plugin&plugin={slug}&_wpnonce={nonce_token}"
                        ),
                    )?;
                    url = str_val(&esc_attr_simple(&raw));
                }
            } else if let Some((first_k, first_v)) = installed.iter().next() {
                let k_str = match first_k {
                    Key::Int(i) => i.to_string(),
                    Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                };
                update_file = str_val(&format!("{slug}/{k_str}"));
                let inst_ver = match first_v {
                    Value::Array(a) => a
                        .get(&key("Version"))
                        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                        .unwrap_or_default(),
                    _ => String::new(),
                };
                match version_cmp(&api_version, &inst_ver) {
                    std::cmp::Ordering::Equal => {
                        status = "latest_installed".to_owned();
                    }
                    std::cmp::Ordering::Less => {
                        status = "newer_installed".to_owned();
                        version = inst_ver;
                    }
                    std::cmp::Ordering::Greater => {}
                }
            }
        } else if ctx.upgrade_current_user_can("install_plugins") {
            let raw = admin_url_str(
                ctx,
                &format!("update.php?action=install-plugin&plugin={slug}&_wpnonce={nonce_token}"),
            )?;
            url = str_val(&esc_attr_simple(&raw));
        }
    }

    if let Some(from) = from_param {
        let cur = String::from_utf8_lossy(&url.to_string_bytes()).into_owned();
        url = str_val(&format!("{cur}&amp;from={from}"));
    }

    let mut out = PhpArray::new();
    out.insert(key("status"), str_val(&status));
    out.insert(key("url"), url);
    out.insert(key("version"), str_val(&version));
    out.insert(key("file"), update_file);
    Ok(out)
}

/// `wp-admin/includes/plugin-install.php::wp_get_plugin_action_button()`.
#[allow(clippy::too_many_arguments)]
pub fn wp_get_plugin_action_button<C: UpgradeDbContext>(
    ctx: &mut C,
    name: &str,
    data: &PhpArray,
    compatible_php: bool,
    compatible_wp: bool,
    wp_plugin_dir: &str,
    mu_plugin_dir: &str,
    nonce_token: &str,
) -> Result<String, ModelError> {
    let status =
        install_plugin_install_status(ctx, data, wp_plugin_dir, mu_plugin_dir, nonce_token, None)?;
    let slug = data
        .get(&key("slug"))
        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
        .unwrap_or_default();
    let download_link = data
        .get(&key("download_link"))
        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
        .unwrap_or_default();
    let requires_plugins: Vec<String> = match data.get(&key("requires_plugins")) {
        Some(Value::Array(arr)) => arr
            .iter()
            .map(|(_, v)| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .collect(),
        _ => Vec::new(),
    };

    let installed_plugins = get_plugins(ctx, "", wp_plugin_dir, mu_plugin_dir);
    let active_raw = wprs_options::get(ctx, "active_plugins", Some(Value::Array(PhpArray::new())))?;
    let active_plugins: Vec<String> = match active_raw {
        Value::Array(arr) => arr
            .iter()
            .map(|(_, v)| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .collect(),
        _ => Vec::new(),
    };

    let dep_count = requires_plugins.len();
    let mut inst_dep_count = 0usize;
    let mut act_dep_count = 0usize;
    for dep in &requires_plugins {
        for (k, _) in installed_plugins.iter() {
            let f = match k {
                Key::Int(i) => i.to_string(),
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
            };
            if f.contains('/') && f.split('/').next() == Some(dep.as_str()) {
                inst_dep_count += 1;
            }
        }
        for f in &active_plugins {
            if f.contains('/') && f.split('/').next() == Some(dep.as_str()) {
                act_dep_count += 1;
            }
        }
    }
    let all_deps_installed = inst_dep_count == dep_count;
    let all_deps_active = act_dep_count == dep_count;

    if !ctx.upgrade_current_user_can("install_plugins")
        && !ctx.upgrade_current_user_can("update_plugins")
    {
        return Ok(String::new());
    }

    let status_s = status
        .get(&key("status"))
        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
        .unwrap_or_default();
    let url_val = status
        .get(&key("url"))
        .cloned()
        .unwrap_or(Value::Bool(false));
    let url_truthy = url_val.to_bool();
    let url_s = String::from_utf8_lossy(&url_val.to_string_bytes()).into_owned();
    let file_s = status
        .get(&key("file"))
        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
        .unwrap_or_default();

    let button = match status_s.as_str() {
        "install" => {
            if url_truthy {
                if compatible_php
                    && compatible_wp
                    && all_deps_installed
                    && !download_link.is_empty()
                {
                    let esc_u_val = esc_url(ctx, str_val(&url_s), Value::Null, str_val("display"))
                        .unwrap_or_else(|_| str_val(&url_s));
                    let esc_u = String::from_utf8_lossy(&esc_u_val.to_string_bytes()).into_owned();
                    format!(
                        "<a class=\"install-now button button-compact\" data-slug=\"{}\" href=\"{}\" aria-label=\"{}\" data-name=\"{}\" role=\"button\">Install Now</a>",
                        esc_attr_simple(&slug),
                        esc_u,
                        esc_attr_simple(&format!("Install {name} now")),
                        esc_attr_simple(name),
                    )
                } else {
                    "<button type=\"button\" class=\"install-now button button-compact button-disabled\" disabled=\"disabled\">Install Now</button>".to_owned()
                }
            } else {
                String::new()
            }
        }
        "update_available" => {
            if url_truthy {
                if compatible_php && compatible_wp {
                    let esc_u_val = esc_url(ctx, str_val(&url_s), Value::Null, str_val("display"))
                        .unwrap_or_else(|_| str_val(&url_s));
                    let esc_u = String::from_utf8_lossy(&esc_u_val.to_string_bytes()).into_owned();
                    format!(
                        "<a class=\"update-now button button-compact aria-button-if-js\" data-plugin=\"{}\" data-slug=\"{}\" href=\"{}\" aria-label=\"{}\" data-name=\"{}\" role=\"button\">Update Now</a>",
                        esc_attr_simple(&file_s),
                        esc_attr_simple(&slug),
                        esc_u,
                        esc_attr_simple(&format!("Update {name} now")),
                        esc_attr_simple(name),
                    )
                } else {
                    "<button type=\"button\" class=\"button button-compact button-disabled\" disabled=\"disabled\">Update Now</button>".to_owned()
                }
            } else {
                String::new()
            }
        }
        "latest_installed" | "newer_installed" => {
            if active_plugins.contains(&file_s) {
                "<button type=\"button\" class=\"button button-compact button-disabled\" disabled=\"disabled\">Active</button>".to_owned()
            } else if ctx.upgrade_current_user_can("activate_plugins") {
                if compatible_php && compatible_wp && all_deps_active {
                    let raw = admin_url_str(
                        ctx,
                        &format!(
                            "plugins.php?_wpnonce={nonce_token}&action=activate&plugin={file_s}"
                        ),
                    )?;
                    let esc_u_val = esc_url(ctx, str_val(&raw), Value::Null, str_val("display"))
                        .unwrap_or_else(|_| str_val(&raw));
                    let esc_u = String::from_utf8_lossy(&esc_u_val.to_string_bytes()).into_owned();
                    format!(
                        "<a href=\"{}\" data-name=\"{}\" data-slug=\"{}\" data-plugin=\"{}\" class=\"button button-compact button-primary activate-now\" aria-label=\"{}\" role=\"button\">Activate</a>",
                        esc_u,
                        esc_attr_simple(name),
                        esc_attr_simple(&slug),
                        esc_attr_simple(&file_s),
                        esc_attr_simple(&format!("Activate {name}")),
                    )
                } else {
                    "<button type=\"button\" class=\"button button-compact button-disabled\" disabled=\"disabled\">Activate</button>".to_owned()
                }
            } else {
                "<button type=\"button\" class=\"button button-compact button-disabled\" disabled=\"disabled\">Installed</button>".to_owned()
            }
        }
        _ => String::new(),
    };
    Ok(button)
}
