//! Plugin, theme, file-editor, and plugin-dependency Ajax actions of
//! wp-admin/includes/ajax-actions.php and wp-includes/class-wp-plugin-dependencies.php:
//! - POST `install-theme`, `update-theme`, `delete-theme`
//! - POST `install-plugin`, `activate-plugin`, `update-plugin`, `delete-plugin`
//! - POST `search-plugins`, `search-install-plugins`
//! - POST `edit-theme-plugin-file`
//! - POST `check_plugin_dependencies`
use super::options::{Request, unslash};
use super::page::{lossy, wp_json_encode};
use super::terms::{ajax_die, ajax_nonce_ok, ajax_prelude, ajax_response};
use super::{Result, require_unhooked, unsupported};
use crate::Ctx;
use serde_json::{Value as JsonValue, json};
use wprs_feeds::Response;
use wprs_php::{Key, Value};

const POST_ACTIONS: [&str; 11] = [
    "install-theme",
    "update-theme",
    "delete-theme",
    "install-plugin",
    "activate-plugin",
    "update-plugin",
    "delete-plugin",
    "search-plugins",
    "search-install-plugins",
    "edit-theme-plugin-file",
    "check_plugin_dependencies",
];

fn posted_action(ctx: &Ctx) -> Option<&'static str> {
    if ctx.method != "POST" {
        return None;
    }
    let post = wprs_php::functions::parse_str_arrays(&ctx.rest_body.0);
    match post.get(&Key::String(b"action".to_vec())) {
        Some(Value::String(a)) => POST_ACTIONS.iter().copied().find(|n| n.as_bytes() == a),
        _ => None,
    }
}

pub(crate) fn serve(ctx: &mut Ctx, query: &str) -> Result<Option<Response>> {
    let Some(action) = posted_action(ctx) else {
        return Ok(None);
    };
    if !ctx.rest_body.1.as_ref().is_some_and(|v| {
        v.split(|b| *b == b';').next().is_some_and(|v| {
            v.trim_ascii()
                .eq_ignore_ascii_case(b"application/x-www-form-urlencoded")
        })
    }) {
        return unsupported("admin-ajax.php bodies outside form encoding");
    }
    let get = wprs_php::functions::parse_str_arrays(query.as_bytes());
    let post =
        crate::login::add_magic_quotes(wprs_php::functions::parse_str_arrays(&ctx.rest_body.0));
    let request = Request { get, post };
    ajax_prelude(ctx, action)?;
    let response = match action {
        "install-theme" => wp_ajax_install_theme(ctx, &request)?,
        "update-theme" => wp_ajax_update_theme(ctx, &request)?,
        "delete-theme" => wp_ajax_delete_theme(ctx, &request)?,
        "install-plugin" => wp_ajax_install_plugin(ctx, &request)?,
        "activate-plugin" => wp_ajax_activate_plugin(ctx, &request)?,
        "update-plugin" => wp_ajax_update_plugin(ctx, &request)?,
        "delete-plugin" => wp_ajax_delete_plugin(ctx, &request)?,
        "search-plugins" => wp_ajax_search_plugins(ctx, &request)?,
        "search-install-plugins" => wp_ajax_search_install_plugins(ctx, &request)?,
        "edit-theme-plugin-file" => wp_ajax_edit_theme_plugin_file(ctx, &request)?,
        "check_plugin_dependencies" => check_plugin_dependencies_during_ajax(ctx, &request)?,
        _ => unreachable!(),
    };
    Ok(Some(response))
}

fn posted_str(request: &Request, name: &str) -> Result<Option<String>> {
    match request.post.get(&Key::String(name.as_bytes().to_vec())) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(lossy(&unslash(s)))),
        Some(_) => unsupported(&format!("array {name} field in admin-ajax.php")),
    }
}

fn posted_nonempty(request: &Request, name: &str) -> Result<Option<String>> {
    Ok(posted_str(request, name)?.filter(|s| !s.is_empty() && s != "0"))
}

fn can(ctx: &mut Ctx, cap: &str, args: &[Value]) -> Result<bool> {
    wprs_auth::capabilities::current_user_can(ctx, cap.as_bytes(), args).map_err(|e| e.to_string())
}

fn send_json(ctx: &mut Ctx, value: &JsonValue) -> Result<Response> {
    require_unhooked(ctx, "wp_send_json")?;
    let body = wp_json_encode(value);
    ajax_response(ctx, 200, "application/json", body.into_bytes())
}

fn send_json_error(ctx: &mut Ctx, data: JsonValue) -> Result<Response> {
    send_json(ctx, &json!({ "success": false, "data": data }))
}

fn sanitize_key(s: &str) -> String {
    s.to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_' || *c == '-')
        .collect()
}

fn sanitize_theme_slug(s: &str) -> String {
    // preg_replace( '/[^A-z0-9_\-]/', '', $s ) — PHP's [A-z] includes ASCII 65..=122 (including '_').
    s.chars()
        .filter(|c| matches!(*c, 'A'..='z' | '0'..='9' | '-'))
        .collect()
}

fn validate_file(file: &str) -> i32 {
    if file.contains("..") || file.contains("./") {
        return 1;
    }
    if file.as_bytes().get(1) == Some(&b':') {
        return 2;
    }
    0
}

fn plugin_basename(file: &str) -> String {
    file.replace('\\', "/").trim_matches('/').to_string()
}

fn theme_exists(slug: &str) -> bool {
    if slug.is_empty() || validate_file(slug) != 0 {
        return false;
    }
    if let Some(root) = crate::login::INSTALL_ROOT.get() {
        super::content_subdir(root, "themes")
            .join(slug)
            .join("style.css")
            .is_file()
    } else {
        false
    }
}

/// wp_ajax_install_theme() in wp-admin/includes/ajax-actions.php.
fn wp_ajax_install_theme(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    if !ajax_nonce_ok(ctx, request, "updates", "")? {
        return ajax_die(ctx, 403, "-1");
    }
    let Some(raw_slug) = posted_nonempty(request, "slug")? else {
        return send_json_error(
            ctx,
            json!({
                "slug": "",
                "errorCode": "no_theme_specified",
                "errorMessage": "No theme specified.",
            }),
        );
    };
    let slug = sanitize_key(&raw_slug);
    if !can(ctx, "install_themes", &[])? {
        return send_json_error(
            ctx,
            json!({
                "install": "theme",
                "slug": slug,
                "errorMessage": "Sorry, you are not allowed to install themes on this site.",
            }),
        );
    }
    unsupported("wp_ajax_install_theme remote WordPress.org theme installation")
}

/// wp_ajax_update_theme() in wp-admin/includes/ajax-actions.php.
fn wp_ajax_update_theme(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    if !ajax_nonce_ok(ctx, request, "updates", "")? {
        return ajax_die(ctx, 403, "-1");
    }
    let Some(raw_slug) = posted_nonempty(request, "slug")? else {
        return send_json_error(
            ctx,
            json!({
                "slug": "",
                "errorCode": "no_theme_specified",
                "errorMessage": "No theme specified.",
            }),
        );
    };
    let stylesheet = sanitize_theme_slug(&raw_slug);
    if !can(ctx, "update_themes", &[])? {
        return send_json_error(
            ctx,
            json!({
                "update": "theme",
                "slug": stylesheet,
                "oldVersion": "",
                "newVersion": "",
                "errorMessage": "Sorry, you are not allowed to update themes for this site.",
            }),
        );
    }
    unsupported("wp_ajax_update_theme remote theme upgrade")
}

/// wp_ajax_delete_theme() in wp-admin/includes/ajax-actions.php.
fn wp_ajax_delete_theme(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    if !ajax_nonce_ok(ctx, request, "updates", "")? {
        return ajax_die(ctx, 403, "-1");
    }
    let Some(raw_slug) = posted_nonempty(request, "slug")? else {
        return send_json_error(
            ctx,
            json!({
                "slug": "",
                "errorCode": "no_theme_specified",
                "errorMessage": "No theme specified.",
            }),
        );
    };
    let stylesheet = sanitize_theme_slug(&raw_slug);
    if !can(ctx, "delete_themes", &[])? {
        return send_json_error(
            ctx,
            json!({
                "delete": "theme",
                "slug": stylesheet,
                "errorMessage": "Sorry, you are not allowed to delete themes on this site.",
            }),
        );
    }
    if !theme_exists(&stylesheet) {
        return send_json_error(
            ctx,
            json!({
                "delete": "theme",
                "slug": stylesheet,
                "errorMessage": "The requested theme does not exist.",
            }),
        );
    }
    unsupported("wp_ajax_delete_theme filesystem theme deletion")
}

/// wp_ajax_install_plugin() in wp-admin/includes/ajax-actions.php.
fn wp_ajax_install_plugin(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    if !ajax_nonce_ok(ctx, request, "updates", "")? {
        return ajax_die(ctx, 403, "-1");
    }
    let Some(raw_slug) = posted_nonempty(request, "slug")? else {
        return send_json_error(
            ctx,
            json!({
                "slug": "",
                "errorCode": "no_plugin_specified",
                "errorMessage": "No plugin specified.",
            }),
        );
    };
    let slug = sanitize_key(&raw_slug);
    if !can(ctx, "install_plugins", &[])? {
        return send_json_error(
            ctx,
            json!({
                "install": "plugin",
                "slug": slug,
                "errorMessage": "Sorry, you are not allowed to install plugins on this site.",
            }),
        );
    }
    unsupported("wp_ajax_install_plugin remote WordPress.org plugin installation")
}

/// wp_ajax_activate_plugin() in wp-admin/includes/ajax-actions.php.
fn wp_ajax_activate_plugin(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    if !ajax_nonce_ok(ctx, request, "updates", "")? {
        return ajax_die(ctx, 403, "-1");
    }
    let (Some(name), Some(slug), Some(plugin)) = (
        posted_nonempty(request, "name")?,
        posted_nonempty(request, "slug")?,
        posted_nonempty(request, "plugin")?,
    ) else {
        return send_json_error(
            ctx,
            json!({
                "slug": "",
                "pluginName": "",
                "plugin": "",
                "errorCode": "no_plugin_specified",
                "errorMessage": "No plugin specified.",
            }),
        );
    };
    if !can(
        ctx,
        "activate_plugin",
        &[Value::String(plugin.as_bytes().to_vec())],
    )? {
        return send_json_error(
            ctx,
            json!({
                "activate": "plugin",
                "slug": slug,
                "pluginName": name,
                "plugin": plugin,
                "errorMessage": "Sorry, you are not allowed to activate plugins on this site.",
            }),
        );
    }
    unsupported("wp_ajax_activate_plugin plugin activation")
}

/// wp_ajax_update_plugin() in wp-admin/includes/ajax-actions.php.
fn wp_ajax_update_plugin(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    if !ajax_nonce_ok(ctx, request, "updates", "")? {
        return ajax_die(ctx, 403, "-1");
    }
    let (Some(raw_plugin), Some(raw_slug)) = (
        posted_nonempty(request, "plugin")?,
        posted_nonempty(request, "slug")?,
    ) else {
        return send_json_error(
            ctx,
            json!({
                "slug": "",
                "errorCode": "no_plugin_specified",
                "errorMessage": "No plugin specified.",
            }),
        );
    };
    let plugin = plugin_basename(&raw_plugin);
    let slug = sanitize_key(&raw_slug);
    if !can(ctx, "update_plugins", &[])? || validate_file(&plugin) != 0 {
        return send_json_error(
            ctx,
            json!({
                "update": "plugin",
                "slug": slug,
                "oldVersion": "",
                "newVersion": "",
                "errorMessage": "Sorry, you are not allowed to update plugins for this site.",
            }),
        );
    }
    unsupported("wp_ajax_update_plugin remote plugin upgrade")
}

/// wp_ajax_delete_plugin() in wp-admin/includes/ajax-actions.php.
fn wp_ajax_delete_plugin(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    if !ajax_nonce_ok(ctx, request, "updates", "")? {
        return ajax_die(ctx, 403, "-1");
    }
    let (Some(raw_slug), Some(raw_plugin)) = (
        posted_nonempty(request, "slug")?,
        posted_nonempty(request, "plugin")?,
    ) else {
        return send_json_error(
            ctx,
            json!({
                "slug": "",
                "errorCode": "no_plugin_specified",
                "errorMessage": "No plugin specified.",
            }),
        );
    };
    let plugin = plugin_basename(&raw_plugin);
    let slug = sanitize_key(&raw_slug);
    if !can(ctx, "delete_plugins", &[])? || validate_file(&plugin) != 0 {
        return send_json_error(
            ctx,
            json!({
                "delete": "plugin",
                "slug": slug,
                "errorMessage": "Sorry, you are not allowed to delete plugins for this site.",
            }),
        );
    }
    unsupported("wp_ajax_delete_plugin filesystem plugin deletion")
}

/// wp_ajax_search_plugins() in wp-admin/includes/ajax-actions.php.
fn wp_ajax_search_plugins(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    if !ajax_nonce_ok(ctx, request, "updates", "")? {
        return ajax_die(ctx, 403, "-1");
    }
    if !can(ctx, "activate_plugins", &[])? {
        return send_json_error(
            ctx,
            json!({
                "errorMessage": "Sorry, you are not allowed to manage plugins for this site.",
            }),
        );
    }
    unsupported("wp_ajax_search_plugins list table rendering")
}

/// wp_ajax_search_install_plugins() in wp-admin/includes/ajax-actions.php.
fn wp_ajax_search_install_plugins(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    if !ajax_nonce_ok(ctx, request, "updates", "")? {
        return ajax_die(ctx, 403, "-1");
    }
    if !can(ctx, "install_plugins", &[])? {
        return send_json_error(
            ctx,
            json!({
                "errorMessage": "Sorry, you are not allowed to manage plugins for this site.",
            }),
        );
    }
    unsupported("wp_ajax_search_install_plugins WordPress.org search")
}

/// wp_ajax_edit_theme_plugin_file() in wp-admin/includes/ajax-actions.php.
fn wp_ajax_edit_theme_plugin_file(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    let Some(file) = posted_nonempty(request, "file")? else {
        return send_json_error(ctx, json!({ "code": "missing_file", "message": "" }));
    };
    if validate_file(&file) != 0 {
        return send_json_error(ctx, json!({ "code": "bad_file", "message": "" }));
    }
    if posted_str(request, "newcontent")?.is_none() {
        return send_json_error(ctx, json!({ "code": "missing_content", "message": "" }));
    }
    let Some(nonce) = posted_str(request, "nonce")? else {
        return send_json_error(ctx, json!({ "code": "missing_nonce", "message": "" }));
    };
    if let Some(_plugin) = posted_nonempty(request, "plugin")? {
        if !can(ctx, "edit_plugins", &[])? {
            return send_json_error(
                ctx,
                json!({
                    "code": "unauthorized",
                    "message": "Sorry, you are not allowed to edit plugins for this site.",
                }),
            );
        }
        if !super::media_ajax::verify_nonce(ctx, nonce.as_bytes(), &format!("edit-plugin_{file}"))?
        {
            return send_json_error(ctx, json!({ "code": "nonce_failure", "message": "" }));
        }
        return unsupported("wp_ajax_edit_theme_plugin_file plugin file write");
    }
    if let Some(stylesheet) = posted_nonempty(request, "theme")? {
        if validate_file(&stylesheet) != 0 {
            return send_json_error(ctx, json!({ "code": "bad_theme_path", "message": "" }));
        }
        if !can(ctx, "edit_themes", &[])? {
            return send_json_error(
                ctx,
                json!({
                    "code": "unauthorized",
                    "message": "Sorry, you are not allowed to edit templates for this site.",
                }),
            );
        }
        if !theme_exists(&stylesheet) {
            return send_json_error(
                ctx,
                json!({
                    "code": "non_existent_theme",
                    "message": "The requested theme does not exist.",
                }),
            );
        }
        if !super::media_ajax::verify_nonce(
            ctx,
            nonce.as_bytes(),
            &format!("edit-theme_{stylesheet}_{file}"),
        )? {
            return send_json_error(ctx, json!({ "code": "nonce_failure", "message": "" }));
        }
        return unsupported("wp_ajax_edit_theme_plugin_file theme file write");
    }
    send_json_error(
        ctx,
        json!({ "code": "missing_theme_or_plugin", "message": "" }),
    )
}

/// WP_Plugin_Dependencies::check_plugin_dependencies_during_ajax().
fn check_plugin_dependencies_during_ajax(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    if !ajax_nonce_ok(ctx, request, "updates", "")? {
        return ajax_die(ctx, 403, "-1");
    }
    let Some(raw_slug) = posted_nonempty(request, "slug")? else {
        return send_json_error(
            ctx,
            json!({
                "slug": "",
                "pluginName": "",
                "errorCode": "no_plugin_specified",
                "errorMessage": "No plugin specified.",
            }),
        );
    };
    let slug = sanitize_key(&raw_slug);
    let installed_dir = crate::login::INSTALL_ROOT
        .get()
        .map(|r| r.join("wp-content/plugins").join(&slug))
        .is_some_and(|p| p.exists());
    let installed_file = crate::login::INSTALL_ROOT
        .get()
        .map(|r| r.join("wp-content/plugins").join(format!("{slug}.php")))
        .is_some_and(|p| p.is_file());
    if !installed_dir && !installed_file {
        return send_json_error(
            ctx,
            json!({
                "slug": slug,
                "errorCode": "plugin_not_installed",
                "errorMessage": "The plugin is not installed.",
            }),
        );
    }
    unsupported("check_plugin_dependencies_during_ajax for installed plugins")
}
