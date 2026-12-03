//! wp-admin/plugins.php: WP_Plugins_List_Table and the plugin actions.
//!
//! wprs runs no PHP plugins and none are compiled into the binary, so the
//! installed plugin list is empty (SPEC §2.3, §7.4): the plugin directory
//! holds only the stock `index.php`. Every action that names a plugin takes
//! WordPress's path for a plugin that is not installed (validate_plugin()
//! fails, deactivation finds nothing active); the actions that would load,
//! delete or update plugin code refuse. An `active_plugins` list naming a
//! plugin refuses: that plugin's code cannot run.
use super::list_table::{self, Column};
use super::options::{Request, unslash};
use super::page::{self, Admin, esc_attr, esc_html, esc_url, lossy, nonce};
use super::routes::Screen;
use super::{Result, require_unhooked, unsupported};
use crate::Ctx;
use wprs_feeds::Response;
use wprs_php::{Key, PhpArray, Value};

/// The arguments plugins.php and its list table read.
const KNOWN: [&str; 23] = [
    "action",
    "plugin",
    "s",
    "plugin_status",
    "paged",
    "_wpnonce",
    "_wp_http_referer",
    "checked",
    "verify-delete",
    "clear-recent-list",
    "bulk_action",
    "error",
    "main",
    "charsout",
    "_error_nonce",
    "deleted",
    "activate",
    "activate-multi",
    "deactivate",
    "deactivate-multi",
    "resume",
    "orderby",
    "order",
];

/// The temporary arguments plugins.php strips from REQUEST_URI.
const TEMPORARY_ARGS: [&str; 11] = [
    "error",
    "deleted",
    "activate",
    "activate-multi",
    "deactivate",
    "deactivate-multi",
    "enabled-auto-update",
    "disabled-auto-update",
    "enabled-auto-update-multi",
    "disabled-auto-update-multi",
    "_error_nonce",
];

fn get(request: &Request, name: &str) -> Option<Value> {
    request
        .get
        .get(&Key::from_bytes(name.as_bytes().to_vec()))
        .cloned()
}

fn text(value: Option<Value>, name: &str) -> Result<Option<Vec<u8>>> {
    match value {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(_) => unsupported(&format!("array {name} arguments")),
    }
}

/// trim() with PHP's default character list.
fn php_trim(value: &[u8]) -> &[u8] {
    let is_ws = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0b);
    let start = value.iter().position(|b| !is_ws(b)).unwrap_or(value.len());
    let end = value
        .iter()
        .rposition(|b| !is_ws(b))
        .map_or(start, |i| i + 1);
    &value[start..end]
}

/// plugin_basename( trim( $plugin ) ): normalise, drop a leading plugins or
/// mu-plugins directory, trim slashes.
fn plugin_basename(plugin: &[u8], root: &std::path::Path) -> Vec<u8> {
    let file = wprs_theme::classic::hierarchy::normalize_path(php_trim(plugin));
    let mut file = file.as_slice();
    for dir in ["wp-content/plugins", "wp-content/mu-plugins"] {
        let dir = root.join(dir);
        let dir = wprs_theme::classic::hierarchy::normalize_path(dir.to_string_lossy().as_bytes());
        if let Some(rest) = file
            .strip_prefix(dir.as_slice())
            .and_then(|rest| rest.strip_prefix(b"/"))
        {
            file = rest;
            break;
        }
    }
    let start = file.iter().position(|&b| b != b'/').unwrap_or(file.len());
    let end = file
        .iter()
        .rposition(|&b| b != b'/')
        .map_or(start, |i| i + 1);
    file[start..end].to_vec()
}

/// validate_plugin() for a site without plugins: the message of its
/// WP_Error. `plugin` is the request value (trimmed here, as PHP does).
fn invalid_plugin(plugin: &[u8]) -> Result<&'static str> {
    use std::os::unix::ffi::OsStrExt;
    let root = crate::login::INSTALL_ROOT
        .get()
        .cloned()
        .unwrap_or_default();
    let plugin = plugin_basename(plugin, &root);
    if validate_file(&plugin) != 0 {
        return Ok("Invalid plugin path.");
    }
    // file_exists( WP_PLUGIN_DIR . '/' . $plugin ).
    let dir = root.join("wp-content/plugins");
    let path = if plugin.is_empty() {
        dir
    } else {
        dir.join(std::ffi::OsStr::from_bytes(&plugin))
    };
    // An install's plugins folder holds index.php; the checkout has none.
    let virtual_entry = plugin.is_empty() || plugin == b"index.php";
    if !virtual_entry && (plugin.contains(&0) || !path.exists()) {
        return Ok("Plugin file does not exist.");
    }
    // get_plugins() lists only plugin files with a header; an existing
    // directory or index.php is never one. Any other file could be.
    if virtual_entry || path.is_dir() {
        return Ok("The plugin does not have a valid header.");
    }
    unsupported("activating existing plugin files")
}

/// validate_file( $file ) without an allowed-file list: 0 when valid.
fn validate_file(file: &[u8]) -> i32 {
    wprs_php::functions_php::validate_file(file, &[])
}

/// plugins.php `delete-selected` with `verify-delete`: update.php is required,
/// then delete_plugins() runs and its result is stored in
/// `plugins_delete_result_<user>`. Only plugins in folders that do not exist
/// are reachable: the direct filesystem deletes nothing and reports success
/// (the filesystem method is assumed to be `direct`, as in the reference
/// instance). Returns `$plugins_to_delete`.
fn delete_plugins(ctx: &mut Ctx, plugins: &[Vec<u8>]) -> Result<usize> {
    for hook in [
        "update-custom_delete-selected",
        "admin_xml_ns",
        "extra_plugin_headers",
        "request_filesystem_credentials",
        "filesystem_method",
        "delete_plugin",
        "deleted_plugin",
        "pre_set_site_transient_update_plugins",
        "expiration_of_site_transient_update_plugins",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let root = crate::login::INSTALL_ROOT
        .get()
        .cloned()
        .unwrap_or_default();
    let plugin_dir = root.join("wp-content/plugins");
    // wp_get_installed_translations( 'plugins' ): language packs are not ported.
    if std::fs::read_dir(root.join("wp-content/languages/plugins"))
        .is_ok_and(|mut d| d.next().is_some())
    {
        return unsupported("deleting plugins with plugin language packs installed");
    }
    let uninstallable = page::option(ctx, "uninstall_plugins")?;
    for plugin in plugins {
        let plain = !plugin.is_empty()
            && plugin
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'/'))
            && !plugin.starts_with(b".")
            && !plugin.starts_with(b"/")
            && !plugin.ends_with(b"/")
            && !plugin.windows(2).any(|w| w == b"//");
        // A bare file name is deleted in the plugins folder itself.
        if !plain || !plugin.contains(&b'/') {
            return unsupported("deleting plugins named by a bare or unusual file name");
        }
        let name = lossy(plugin);
        let folder = plugin_dir.join(std::path::Path::new(&name).parent().unwrap_or(&plugin_dir));
        if folder.exists() {
            return unsupported("deleting installed plugins");
        }
        // is_uninstallable_plugin(): get_option( 'uninstall_plugins' ).
        match &uninstallable {
            Value::Bool(false) | Value::Null => {}
            Value::Array(a) if a.get(&Key::from_bytes(plugin.clone())).is_none() => {}
            _ => return unsupported("uninstallable plugins"),
        }
    }
    // Remove deleted plugins from the plugin updates list.
    let current =
        wprs_options::site_transients::get(ctx, "update_plugins").map_err(|e| e.to_string())?;
    if current.to_bool() {
        let Some((_, properties)) = super::themes::stored_object(&current) else {
            return unsupported("a non-object update_plugins transient");
        };
        match properties.get(&Key::from_bytes(b"response".to_vec())) {
            Some(Value::Array(a))
                if plugins
                    .iter()
                    .all(|p| a.get(&Key::from_bytes(p.clone())).is_none()) => {}
            None => {}
            _ => return unsupported("deleting plugins with stored update offers"),
        }
        // set_site_transient() with an unchanged value updates nothing.
    }
    let key = format!("plugins_delete_result_{}", ctx.current_user);
    wprs_options::update(ctx, &key, Value::Bool(true), &Value::Bool(false))
        .map_err(|e| e.to_string())?;
    Ok(plugins.len())
}

/// plugins.php `delete-selected` before `verify-delete`: update.php is
/// required (wp-a11y), then the confirmation page. None of the plugins is
/// installed, so the list of plugins to remove is empty (get_plugins() of a
/// missing folder; get_plugin_data() of a missing file lists nothing).
fn delete_confirmation(
    ctx: &mut Ctx,
    admin: &mut Admin,
    request: &Request,
    plugins: &[Vec<u8>],
) -> Result<Response> {
    for hook in [
        "update-custom_delete-selected",
        "admin_xml_ns",
        "extra_plugin_headers",
    ] {
        require_unhooked(ctx, hook)?;
    }
    for plugin in plugins {
        // dirname() of a name in the plugin folder is '.', where
        // get_plugin_data() reads the file itself: only the stock index.php
        // exists, and a missing file warns.
        if !plugin.contains(&b'/') {
            return unsupported("deleting plugins named by a bare file name");
        }
    }
    admin.enqueue_script("wp-a11y")?;
    admin.enqueue_script("jquery")?;
    admin.parent_file = "plugins.php".into();
    admin.title = "Installed Plugins".into();
    super::themes::update_settings(ctx, admin)?;
    screen_options(ctx, admin, false)?;
    let menu_html = super::menu::output(ctx, admin)?;
    let mut body = page::header(ctx, admin, &menu_html)?;
    let uri = esc_url(ctx, &ctx.request_uri.clone())?;
    let mut out = String::from(
        "\t\t\t\t<div class=\"wrap\">\n\t\t\t\t\t\t\t\t\t<h1>Delete Plugins</h1>\n\t\t\t\t\t\t\t\t\t<p>You are about to remove the following plugins:</p>\n\t\t\t\t\t\t\t\t<ul class=\"ul-disc\">\n\t\t\t\t\t\t\t\t\t</ul>\n\t\t\t\t<p>\n\t\t\t\tAre you sure you want to delete these files?\t\t\t\t</p>\n",
    );
    out.push_str(&format!(
        "\t\t\t\t<form method=\"post\" action=\"{uri}\" style=\"display:inline;\">\n\t\t\t\t\t<input type=\"hidden\" name=\"verify-delete\" value=\"1\" />\n\t\t\t\t\t<input type=\"hidden\" name=\"action\" value=\"delete-selected\" />\n\t\t\t\t\t"
    ));
    for plugin in plugins {
        let value = esc_attr(ctx, plugin)?;
        out.push_str(&format!(
            "<input type=\"hidden\" name=\"checked[]\" value=\"{value}\" />"
        ));
    }
    out.push_str("\t\t\t\t\t");
    out.push_str(&super::profile::nonce_field(
        ctx,
        "bulk-plugins",
        "_wpnonce",
    )?);
    out.push_str("\t\t\t\t\t<input type=\"submit\" name=\"submit\" id=\"submit\" class=\"button\" value=\"Yes, delete these files\"  />\t\t\t\t</form>\n");
    // $referer = wp_get_referer(); action="<?php echo $referer ? esc_url( $referer ) : ''; ?>".
    let return_to = match super::terms::wp_get_referer(ctx, request)? {
        Some(referer) => esc_url(ctx, &referer)?,
        None => String::new(),
    };
    out.push_str(&format!("\t\t\t\t<form method=\"post\" action=\"{return_to}\" style=\"display:inline;\">\n\t\t\t\t\t<input type=\"submit\" name=\"submit\" id=\"submit\" class=\"button\" value=\"No, return me to the plugin list\"  />\t\t\t\t</form>\n\t\t\t\t</div>\n\t\t\t\t"));
    body.extend(out.into_bytes());
    body.extend(page::footer(ctx, admin)?);
    let headers = page::response_headers(ctx, admin)?;
    Ok(Response {
        status: 200,
        headers,
        body,
    })
}

/// The Screen Options tab of the plugins list table.
fn screen_options(ctx: &mut Ctx, admin: &mut Admin, per_page_option: bool) -> Result<()> {
    let per_page = {
        let stored = page::user_option(ctx, admin.user_id, "plugins_per_page")?;
        require_unhooked(ctx, "plugins_per_page")?;
        match stored {
            Value::Bool(false) | Value::Null => 999,
            Value::String(s) if s.is_empty() => 999,
            other => {
                let n = other.to_int();
                if n < 1 { 999 } else { n }
            }
        }
    };
    let hidden = list_table::hidden_columns(ctx, "plugins", "name")?;
    admin.screen.options = Some(if per_page_option {
        list_table::screen_options(&COLUMNS, &hidden, "name", "plugins_per_page", per_page)
    } else {
        list_table::screen_options_columns(&COLUMNS, &hidden, "name")
    });
    Ok(())
}

struct State {
    status: String,
    page: i64,
    /// urlencode( wp_unslash( $_REQUEST['s'] ) ).
    s: String,
}

impl State {
    fn query(&self) -> String {
        format!(
            "plugin_status={}&paged={}&s={}",
            self.status, self.page, self.s
        )
    }
}

/// check_admin_referer( $action ): Some(response) is the wp_nonce_ays() page.
fn check_referer(
    ctx: &mut Ctx,
    admin: &Admin,
    request: &Request,
    action: &[u8],
) -> Result<Option<Response>> {
    require_unhooked(ctx, "check_admin_referer")?;
    let nonce = request
        .request_slashed("_wpnonce")
        .map(|n| unslash(&n))
        .unwrap_or_default();
    if super::media_ajax::verify_nonce(ctx, &nonce, &lossy(action))? {
        return Ok(None);
    }
    let referer = super::options::nonce_ays_referer(ctx, request);
    super::options::nonce_ays(ctx, admin, referer.as_deref()).map(Some)
}

fn redirect(ctx: &mut Ctx, admin: &Admin, path: &str) -> Result<Response> {
    let location = crate::login::admin_url(ctx, path, "admin")?;
    let headers = page::response_headers(ctx, admin)?;
    crate::login::redirect(ctx, headers, location, 302)
}

/// `(array) get_option( 'recently_activated' )` as (plugin, time) pairs.
fn recently_activated(ctx: &mut Ctx) -> Result<PhpArray> {
    Ok(match page::option(ctx, "recently_activated")? {
        Value::Array(a) => a,
        Value::Null => PhpArray::new(),
        // ( array ) false is array( false ).
        other => {
            let mut a = PhpArray::new();
            a.insert(Key::Int(0), other);
            a
        }
    })
}

fn save_recently_activated(ctx: &mut Ctx, value: PhpArray) -> Result<()> {
    wprs_options::update(
        ctx,
        "recently_activated",
        Value::Array(value),
        &Value::Bool(false),
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// The `$_POST['checked']` (or $_REQUEST) plugin list, unslashed.
fn checked(request: &Request, from_request: bool) -> Result<Vec<Vec<u8>>> {
    let value = request
        .post
        .get(&Key::from_bytes(b"checked".to_vec()))
        .or_else(|| {
            if from_request {
                request.get.get(&Key::from_bytes(b"checked".to_vec()))
            } else {
                None
            }
        });
    match value {
        None => Ok(Vec::new()),
        Some(Value::String(s)) => Ok(vec![unslash(s)]),
        Some(Value::Array(a)) => a
            .iter()
            .map(|(_, v)| match v {
                Value::String(s) => Ok(unslash(s)),
                _ => unsupported("nested checked plugin lists"),
            })
            .collect(),
        Some(_) => unsupported("non-string checked plugins"),
    }
}

fn active_plugin_list(ctx: &mut Ctx) -> Result<Vec<String>> {
    match page::option(ctx, "active_plugins")? {
        Value::Array(a) => {
            let mut out = Vec::with_capacity(a.len());
            for (_, v) in a.iter() {
                let Value::String(bytes) = v else {
                    return unsupported("non-string active_plugins entries");
                };
                out.push(lossy(bytes));
            }
            Ok(out)
        }
        _ => unsupported("a non-array active_plugins option"),
    }
}

fn save_active_plugins(ctx: &mut Ctx, mut list: Vec<String>) -> Result<()> {
    list.sort();
    list.dedup();
    let mut arr = PhpArray::new();
    for (i, file) in list.into_iter().enumerate() {
        arr.insert(Key::Int(i as i64), Value::String(file.into_bytes()));
    }
    wprs_options::update(
        ctx,
        "active_plugins",
        Value::Array(arr),
        &Value::Bool(false),
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn resolve_installed_plugin(ctx: &Ctx, plugin: &[u8]) -> Option<wprs_sdk::PluginMeta> {
    let root = crate::login::INSTALL_ROOT
        .get()
        .cloned()
        .unwrap_or_default();
    let base = lossy(&plugin_basename(plugin, &root));
    ctx.installed_plugins()
        .into_iter()
        .find(|meta| meta.file == base || meta.slug == base)
}

/// The plugins.php `$action` switch. None continues to the screen.
fn action_request(
    ctx: &mut Ctx,
    admin: &mut Admin,
    request: &Request,
    action: &[u8],
    plugin: &[u8],
    state: &State,
) -> Result<Option<Response>> {
    let die = |ctx: &mut Ctx, admin: &Admin, message: &str| {
        super::screens::die(ctx, admin, message, None, 500).map(Some)
    };
    let back = format!("plugins.php?{}", state.query());
    match action {
        b"activate" => {
            if !admin.can(ctx, "activate_plugins")? {
                return die(
                    ctx,
                    admin,
                    "Sorry, you are not allowed to activate this plugin.",
                );
            }
            let nonce_action = [b"activate-plugin_".as_slice(), plugin].concat();
            if let Some(ays) = check_referer(ctx, admin, request, &nonce_action)? {
                return Ok(Some(ays));
            }
            if let Some(meta) = resolve_installed_plugin(ctx, plugin) {
                let mut active = active_plugin_list(ctx)?;
                if !active.iter().any(|f| f == &meta.file) {
                    active.push(meta.file.clone());
                    save_active_plugins(ctx, active)?;
                    let registry = std::sync::Arc::clone(&ctx.plugins);
                    let _ = registry.activate(&meta.file, ctx);
                }
                let mut recent = recently_activated(ctx)?;
                recent.remove(&Key::from_bytes(meta.file.as_bytes().to_vec()));
                save_recently_activated(ctx, recent)?;
                return redirect(
                    ctx,
                    admin,
                    &format!("plugins.php?activate=true&{}", state.query()),
                )
                .map(Some);
            }
            // activate_plugin(): validate_plugin() fails before any load.
            let message = invalid_plugin(plugin)?;
            die(ctx, admin, message)
        }
        b"activate-selected" => {
            if !admin.can(ctx, "activate_plugins")? {
                return die(
                    ctx,
                    admin,
                    "Sorry, you are not allowed to activate plugins for this site.",
                );
            }
            if let Some(ays) = check_referer(ctx, admin, request, b"bulk-plugins")? {
                return Ok(Some(ays));
            }
            let plugins = checked(request, false)?;
            if plugins.is_empty() {
                return redirect(ctx, admin, &back).map(Some);
            }
            let mut active = active_plugin_list(ctx)?;
            let mut changed = false;
            for plugin in &plugins {
                if let Some(meta) = resolve_installed_plugin(ctx, plugin) {
                    if !active.iter().any(|f| f == &meta.file) {
                        active.push(meta.file.clone());
                        changed = true;
                        let registry = std::sync::Arc::clone(&ctx.plugins);
                        let _ = registry.activate(&meta.file, ctx);
                    }
                } else {
                    invalid_plugin(plugin)?;
                }
            }
            if changed {
                save_active_plugins(ctx, active)?;
            }
            let mut recent = recently_activated(ctx)?;
            for plugin in &plugins {
                recent.remove(&Key::from_bytes(plugin.clone()));
            }
            save_recently_activated(ctx, recent)?;
            redirect(
                ctx,
                admin,
                &format!("plugins.php?activate-multi=true&{}", state.query()),
            )
            .map(Some)
        }
        b"deactivate" => {
            if !admin.can(ctx, "activate_plugins")? {
                return die(
                    ctx,
                    admin,
                    "Sorry, you are not allowed to deactivate this plugin.",
                );
            }
            let nonce_action = [b"deactivate-plugin_".as_slice(), plugin].concat();
            if let Some(ays) = check_referer(ctx, admin, request, &nonce_action)? {
                return Ok(Some(ays));
            }
            if let Some(meta) = resolve_installed_plugin(ctx, plugin) {
                let mut active = active_plugin_list(ctx)?;
                let before = active.len();
                active.retain(|f| f != &meta.file);
                if active.len() != before {
                    save_active_plugins(ctx, active)?;
                    let registry = std::sync::Arc::clone(&ctx.plugins);
                    let _ = registry.deactivate(&meta.file, ctx);
                }
            }
            // deactivate_plugins(): recently_activated keeps the name as it came in.
            let now = wprs_auth::cookie::AuthContext::now(ctx);
            let mut recent = PhpArray::new();
            recent.insert(Key::from_bytes(plugin.to_vec()), Value::Int(now));
            for (k, v) in recently_activated(ctx)?.iter() {
                if recent.get(k).is_none() {
                    recent.insert(k.clone(), v.clone());
                }
            }
            save_recently_activated(ctx, recent)?;
            redirect(
                ctx,
                admin,
                &format!("plugins.php?deactivate=true&{}", state.query()),
            )
            .map(Some)
        }
        b"deactivate-selected" => {
            if !admin.can(ctx, "activate_plugins")? {
                return die(
                    ctx,
                    admin,
                    "Sorry, you are not allowed to deactivate plugins for this site.",
                );
            }
            if let Some(ays) = check_referer(ctx, admin, request, b"bulk-plugins")? {
                return Ok(Some(ays));
            }
            let plugins = checked(request, false)?;
            let mut active = active_plugin_list(ctx)?;
            let mut deactivated = Vec::new();
            for plugin in &plugins {
                if let Some(meta) = resolve_installed_plugin(ctx, plugin)
                    && active.iter().any(|f| f == &meta.file)
                {
                    active.retain(|f| f != &meta.file);
                    let registry = std::sync::Arc::clone(&ctx.plugins);
                    let _ = registry.deactivate(&meta.file, ctx);
                    deactivated.push(meta.file);
                }
            }
            if !deactivated.is_empty() {
                save_active_plugins(ctx, active)?;
                let now = wprs_auth::cookie::AuthContext::now(ctx);
                let mut recent = recently_activated(ctx)?;
                for file in deactivated {
                    recent.insert(Key::from_bytes(file.into_bytes()), Value::Int(now));
                }
                save_recently_activated(ctx, recent)?;
                return redirect(
                    ctx,
                    admin,
                    &format!("plugins.php?deactivate-multi=true&{}", state.query()),
                )
                .map(Some);
            }
            redirect(ctx, admin, &back).map(Some)
        }
        b"delete-selected" => {
            if !admin.can(ctx, "delete_plugins")? {
                return die(
                    ctx,
                    admin,
                    "Sorry, you are not allowed to delete plugins for this site.",
                );
            }
            if let Some(ays) = check_referer(ctx, admin, request, b"bulk-plugins")? {
                return Ok(Some(ays));
            }
            let plugins = checked(request, true)?;
            if plugins.is_empty() {
                return redirect(ctx, admin, &back).map(Some);
            }
            // is_plugin_inactive(): nothing is active (checked in serve()).
            // validate_file(): bail on all if any path is invalid.
            if plugins.iter().any(|p| validate_file(p) != 0) {
                return redirect(ctx, admin, &back).map(Some);
            }
            if request.request_value("verify-delete").is_some() {
                let count = delete_plugins(ctx, &plugins)?;
                return redirect(
                    ctx,
                    admin,
                    &format!("plugins.php?deleted={count}&{}", state.query()),
                )
                .map(Some);
            }
            delete_confirmation(ctx, admin, request, &plugins).map(Some)
        }
        b"clear-recent-list" => {
            save_recently_activated(ctx, PhpArray::new())?;
            Ok(None)
        }
        b"enable-auto-update"
        | b"disable-auto-update"
        | b"enable-auto-update-selected"
        | b"disable-auto-update-selected" => {
            // wp_is_auto_update_enabled_for_type( 'plugin' ) is false.
            die(
                ctx,
                admin,
                "Sorry, you are not allowed to manage plugins automatic updates.",
            )
        }
        b"update-selected" | b"error_scrape" | b"resume" => {
            unsupported("plugin update, error-scrape and resume actions")
        }
        _ => {
            if request
                .post
                .get(&Key::from_bytes(b"checked".to_vec()))
                .is_some()
            {
                return unsupported("bulk actions registered by plugins");
            }
            Ok(None)
        }
    }
}

const COLUMNS: [Column; 3] = [
    Column {
        key: "cb",
        label: "<input type=\"checkbox\" />",
        sort: None,
    },
    Column {
        key: "name",
        label: "Plugin",
        sort: None,
    },
    Column {
        key: "description",
        label: "Description",
        sort: None,
    },
];

/// The screens this module serves.
pub(crate) const SCREENS: &[Screen] = &[Screen::get_post("plugins.php", |ctx, _, query| {
    serve(ctx, query)
})];

pub(crate) fn serve(ctx: &mut Ctx, query: &str) -> Result<Response> {
    let request = Request::parse_with_lists(ctx, query, &["checked"])?;
    for (key, _) in request.get.iter().chain(request.post.iter()) {
        let key = match key {
            Key::String(k) => lossy(k),
            Key::Int(n) => n.to_string(),
        };
        if !KNOWN.contains(&key.as_str()) {
            return unsupported(&format!("plugins.php with the {key} argument"));
        }
    }
    let mut admin = match super::screens::bootstrap(ctx, "plugins.php", "")? {
        Ok(admin) => admin,
        Err(denied) => return Ok(denied),
    };
    for hook in [
        "all_plugins",
        "plugins_list",
        "show_network_active_plugins",
        "plugins_list_status_text",
        "pre_current_active_plugins",
        "plugin_action_links",
        "manage_plugins_columns",
        "views_plugins",
        "bulk_actions-plugins",
        "plugins_update_check_locales",
        "plugin_auto_update_setting_html",
        "wp_admin_notice",
        "wp_admin_notice_args",
        "wp_admin_notice_markup",
        "sanitize_key",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let installed = ctx.installed_plugins();
    // load-plugins.php: wp_update_plugins() (an hour's timeout) for the
    // plugin list; wp_plugin_update_rows() finds no updates.
    super::themes::offline_update_check(ctx, "update_plugins", 3600, &[])?;
    if !admin.can(ctx, "activate_plugins")? {
        return super::screens::die(
            ctx,
            &admin,
            "Sorry, you are not allowed to manage plugins for this site.",
            None,
            500,
        );
    }
    let active_list = active_plugin_list(ctx)?;
    if active_list
        .iter()
        .any(|file| !installed.iter().any(|meta| meta.file == *file))
    {
        return unsupported("active plugins (no plugin code can run)");
    }
    // WP_Plugins_List_Table::__construct().
    let status = match text(request.request_value("plugin_status"), "plugin_status")? {
        Some(s) => lossy(&s)
            .to_ascii_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect(),
        None => "all".to_string(),
    };
    let s_raw = text(request.request_value_slashed("s"), "s")?;
    if let Some(s) = &s_raw {
        // $_SERVER['REQUEST_URI'] = add_query_arg( 's', wp_unslash( $s ) ).
        let uri = ctx.request_uri.clone();
        ctx.request_uri = wprs_formatting::query_arg::add_query_arg(
            ctx,
            &[(b"s".to_vec(), Value::String(unslash(s)))],
            &uri,
        )
        .map_err(|e| e.to_string())?;
    }
    let paged = match text(request.request_value("paged"), "paged")? {
        Some(p) => Value::String(p).to_int().abs(),
        None => 0,
    };
    let page = paged.max(1);
    let action = match request.request_value("action") {
        _ if request
            .post
            .get(&Key::from_bytes(b"clear-recent-list".to_vec()))
            .is_some() =>
        {
            Some(b"clear-recent-list".to_vec())
        }
        Some(Value::String(a)) if a != b"-1" => Some(a),
        Some(Value::String(_)) | None => None,
        Some(_) => return unsupported("array plugin actions"),
    };
    // wp_unslash( $_REQUEST['plugin'] ): only the POST half of the request is
    // held slashed; the GET half is already the value wp_unslash() returns.
    let plugin = match (
        request
            .post
            .get(&Key::from_bytes(b"plugin".to_vec()))
            .cloned(),
        request
            .get
            .get(&Key::from_bytes(b"plugin".to_vec()))
            .cloned(),
    ) {
        (Some(Value::String(p)), _) => unslash(&p),
        (Some(_), _) => return unsupported("array plugin arguments"),
        (None, Some(Value::String(p))) => p,
        (None, Some(_)) => return unsupported("array plugin arguments"),
        (None, None) => Vec::new(),
    };
    let s = s_raw
        .as_ref()
        .map(|s| lossy(&wprs_formatting::query_arg::urlencode(&unslash(s))))
        .unwrap_or_default();
    let uri = ctx.request_uri.clone();
    if lossy(&uri).contains('?') {
        let removable: Vec<(Vec<u8>, Value)> = TEMPORARY_ARGS
            .iter()
            .map(|k| (k.as_bytes().to_vec(), Value::Bool(false)))
            .collect();
        ctx.request_uri = wprs_formatting::query_arg::add_query_arg(ctx, &removable, &uri)
            .map_err(|e| e.to_string())?;
    }
    admin.enqueue_script("updates")?;
    dependencies_initialize(ctx)?;
    let state = State { status, page, s };
    if let Some(action) = &action
        && let Some(response) = action_request(ctx, &mut admin, &request, action, &plugin, &state)?
    {
        return Ok(response);
    }
    // prepare_items(): recently activated entries older than a week go.
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    let mut recent = match page::option(ctx, "recently_activated")? {
        Value::Array(a) => a,
        Value::Bool(false) => PhpArray::new(),
        _ => return unsupported("a non-array recently_activated option"),
    };
    let keys: Vec<Key> = recent.iter().map(|(k, _)| k.clone()).collect();
    for k in keys {
        if !matches!(recent.get(&k), Some(Value::Int(t)) if t + 7 * 86_400 >= now) {
            recent.remove(&k);
        }
    }
    save_recently_activated(ctx, recent)?;
    let mut status = state.status.clone();
    if s_raw.as_ref().is_some_and(|s| !s.is_empty()) {
        status = "search".into();
    }
    if installed.is_empty() {
        // Every list is empty: an unknown or empty status falls back to all.
        if !matches!(status.as_str(), "all" | "search") {
            status = "all".into();
        }
    } else if !matches!(status.as_str(), "all" | "active" | "inactive" | "search") {
        status = "all".into();
    }
    let active_now = active_plugin_list(ctx)?;
    super::themes::update_settings(ctx, &mut admin)?;
    let counts_json = if installed.is_empty() {
        "{\"all\":[],\"search\":[],\"active\":[],\"inactive\":[],\"recently_activated\":[],\"upgrade\":[],\"mustuse\":[],\"dropins\":[],\"paused\":[]}".to_string()
    } else {
        let all_files: Vec<&str> = installed.iter().map(|m| m.file.as_str()).collect();
        let act_files: Vec<&str> = installed
            .iter()
            .filter(|m| active_now.iter().any(|f| f == &m.file))
            .map(|m| m.file.as_str())
            .collect();
        let inact_files: Vec<&str> = installed
            .iter()
            .filter(|m| !active_now.iter().any(|f| f == &m.file))
            .map(|m| m.file.as_str())
            .collect();
        serde_json::json!({
            "all": all_files,
            "search": [],
            "active": act_files,
            "inactive": inact_files,
            "recently_activated": [],
            "upgrade": [],
            "mustuse": [],
            "dropins": [],
            "paused": []
        })
        .to_string()
    };
    super::themes::item_counts(ctx, &mut admin, Some(&counts_json))?;
    admin.enqueue_script("plugin-install")?;
    admin.enqueue_script("thickbox")?;
    admin.enqueue_style("thickbox")?;
    screen_options(ctx, &mut admin, true)?;
    let hidden = list_table::hidden_columns(ctx, "plugins", "name")?;
    let plugin_dir = crate::login::INSTALL_ROOT
        .get()
        .ok_or("no install root")?
        .join("wp-content/plugins");
    let plugin_dir = lossy(plugin_dir.to_string_lossy().as_bytes());
    admin.screen.add_help(("overview".into(), "Overview".into(), "<p>Plugins extend and expand the functionality of WordPress. Once a plugin is installed, you may activate it or deactivate it here.</p><p>The search for installed plugins will search for terms in their name, description, or author. <span id=\"live-search-desc\" class=\"hide-if-no-js\">The search results will be updated as you type.</span></p><p>If you would like to see more plugins to choose from, click on the &#8220;Add Plugin&#8221; button and you will be able to browse or search for additional plugins from the <a href=\"https://wordpress.org/plugins/\">WordPress Plugin Directory</a>. Plugins in the WordPress Plugin Directory are designed and developed by third parties, and are compatible with the license WordPress uses. Oh, and they are free!</p>".into()));
    admin.screen.add_help(("compatibility-problems".into(), "Troubleshooting".into(), format!("<p>Most of the time, plugins play nicely with the core of WordPress and with other plugins. Sometimes, though, a plugin&#8217;s code will get in the way of another plugin, causing compatibility issues. If your site starts doing strange things, this may be the problem. Try deactivating all your plugins and re-activating them in various combinations until you isolate which one(s) caused the issue.</p><p>If something goes wrong with a plugin and you cannot use WordPress, delete or rename that file in the <code>{plugin_dir}</code> directory and it will be automatically deactivated.</p>")));
    if admin.can(ctx, "install_plugins")? {
        admin.screen.add_help(("plugins-dependencies".into(), "Dependencies".into(), "<p>Plugin Dependencies aims to make the process of installing and activating add-ons (dependents) and the plugins they rely on (dependencies) consistent and easy.</p><p>If a required plugin is deleted, a notice will be displayed on the Plugin administration screen informing the user that there is some missing dependencies to install and/or activate. Additionally, each plugin whose dependencies are not met will have an error notice on their plugin row.</p><p>If a dependent plugin is missing some dependencies, its activation button will be disabled until the required dependencies are activated.</p>".into()));
    }
    admin.screen.set_help_sidebar("<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/manage-plugins/\">Documentation on Managing Plugins</a></p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>".into());
    admin.title = "Plugins".into();
    admin.parent_file = "plugins.php".into();
    let menu_html = super::menu::output(ctx, &mut admin)?;
    let mut body = page::header(ctx, &mut admin, &menu_html)?;
    let mut out = notices(ctx, &request, &plugin, action.as_deref())?;
    out.push_str("<div class=\"wrap\">\n<h1 class=\"wp-heading-inline\">\nPlugins</h1>\n\n");
    if admin.can(ctx, "install_plugins")? {
        let url = crate::login::admin_url(ctx, "plugin-install.php", "admin")?;
        let url = esc_url(ctx, &url)?;
        out.push_str(&format!(
            "\t<a href=\"{url}\" class=\"page-title-action\">Add Plugin</a>\n\t"
        ));
    }
    if !state.s.is_empty() {
        let shown = esc_html(ctx, &wprs_php::functions::urldecode(state.s.as_bytes()))?;
        out.push_str(&format!(
            "<span class=\"subtitle\">Search results for: <strong>{shown}</strong></span>"
        ));
    }
    out.push_str("\n<hr class=\"wp-header-end\">\n\n\n");
    if !installed.is_empty() {
        let total_all = installed.len();
        let total_active = installed
            .iter()
            .filter(|m| active_now.iter().any(|f| f == &m.file))
            .count();
        let total_inactive = total_all - total_active;
        let mut views = Vec::new();
        let all_cls = if status == "all" {
            " class=\"current\" aria-current=\"page\""
        } else {
            ""
        };
        views.push(format!(
            "<li class='all'><a href='plugins.php?plugin_status=all'{all_cls}>All <span class=\"count\">({total_all})</span></a></li>"
        ));
        if total_active > 0 {
            let cls = if status == "active" {
                " class=\"current\" aria-current=\"page\""
            } else {
                ""
            };
            views.push(format!(
                "<li class='active'><a href='plugins.php?plugin_status=active'{cls}>Active <span class=\"count\">({total_active})</span></a></li>"
            ));
        }
        if total_inactive > 0 {
            let cls = if status == "inactive" {
                " class=\"current\" aria-current=\"page\""
            } else {
                ""
            };
            views.push(format!(
                "<li class='inactive'><a href='plugins.php?plugin_status=inactive'{cls}>Inactive <span class=\"count\">({total_inactive})</span></a></li>"
            ));
        }
        out.push_str(
            "<h2 class='screen-reader-text'>Filter plugins list</h2><ul class='subsubsub'>\n\t",
        );
        out.push_str(&views.join(" |\n\t"));
        out.push_str("\n</ul>");
    }
    out.push_str("<form class=\"search-form search-plugins\" method=\"get\">\n");
    if !installed.is_empty() || s_raw.as_ref().is_some_and(|s| !s.is_empty() && *s != b"0") {
        // search_box(): _admin_search_query().
        let value = match s_raw.as_ref().filter(|s| !s.is_empty() && *s != b"0") {
            Some(s) => esc_attr(ctx, &unslash(s))?,
            None => String::new(),
        };
        out.push_str(&format!("\t\t<p class=\"search-box\">\n\t\t\t<label for=\"plugin-search-input\">Search installed plugins</label>\n\t\t\t<input type=\"search\" id=\"plugin-search-input\" class=\"wp-filter-search\" name=\"s\" value=\"{value}\" />\n\t\t\t<input type=\"submit\" id=\"search-submit\" class=\"button hide-if-js\" value=\"Search installed plugins\"  />\t\t</p>\n\t\t"));
    }
    out.push_str("</form>\n\n<form method=\"post\" id=\"bulk-action-form\">\n\n");
    let status_attr = esc_attr(ctx, status.as_bytes())?;
    out.push_str(&format!(
        "<input type=\"hidden\" name=\"plugin_status\" value=\"{status_attr}\" />\n<input type=\"hidden\" name=\"paged\" value=\"{page}\" />\n\n",
    ));
    out.push_str(&display(
        ctx,
        &mut admin,
        &request,
        &status,
        &hidden,
        &installed,
        &active_now,
    )?);
    out.push_str("\t\t</form>\n\n\t<span class=\"spinner\"></span>\n</div>\n\n");
    out.push_str(&super::dashboard::fill(ctx, super::themes::UPDATE_NOTICES)?);
    body.extend(out.into_bytes());
    body.extend(page::footer(ctx, &mut admin)?);
    let headers = page::response_headers(ctx, &admin)?;
    Ok(Response {
        status: 200,
        headers,
        body,
    })
}

/// The notices plugins.php prints after admin-header.php.
fn notices(
    ctx: &mut Ctx,
    request: &Request,
    plugin: &[u8],
    action: Option<&[u8]>,
) -> Result<String> {
    let isset = |name: &str| get(request, name).is_some();
    let updated = |message: &str| {
        format!(
            "<div id=\"message\" class=\"notice is-dismissible updated\"><p>{message}</p></div>"
        )
    };
    if isset("error") {
        let message = if isset("main") {
            "You cannot delete a plugin while it is active on the main site.".to_string()
        } else if let Some(chars) = get(request, "charsout") {
            // _n() casts the number with (int) before choosing the form, and
            // sprintf's %d reads the numeric prefix.
            let n = chars.to_int();
            let singular = n == 1;
            let noun = if singular { "character" } else { "characters" };
            format!(
                "The plugin generated {n} {noun} of <strong>unexpected output</strong> during activation. If you notice &#8220;headers already sent&#8221; messages, problems with syndication feeds or other issues, try deactivating or removing this plugin."
            )
        } else if matches!(get(request, "error"), Some(Value::String(e)) if e == b"resuming") {
            "Plugin could not be resumed because it triggered a <strong>fatal error</strong>."
                .to_string()
        } else {
            "Plugin could not be activated because it triggered a <strong>fatal error</strong>."
                .to_string()
        };
        if !isset("main")
            && !isset("charsout")
            && let Some(Value::String(n)) = get(request, "_error_nonce")
            && super::media_ajax::verify_nonce(
                ctx,
                &n,
                &format!("plugin-activation-error_{}", lossy(plugin)),
            )?
        {
            return unsupported("the plugin activation error frame");
        }
        if matches!(get(request, "charsout"), Some(v) if !matches!(v, Value::String(_))) {
            return unsupported("non-string charsout arguments");
        }
        return Ok(format!(
            "<div id=\"message\" class=\"notice error\"><p>{message}</p></div>"
        ));
    }
    if isset("deleted") {
        let key = format!("plugins_delete_result_{}", ctx.current_user);
        let result = page::option(ctx, &key)?;
        wprs_options::delete(ctx, &key).map_err(|e| e.to_string())?;
        if super::themes::stored_object(&result).is_some() {
            return unsupported("stored plugin delete errors");
        }
        let one = get(request, "deleted").is_some_and(|d| d.to_int() == 1);
        return Ok(updated(if one {
            "The selected plugin has been deleted."
        } else {
            "The selected plugins have been deleted."
        }));
    }
    let message = if isset("activate") {
        "Plugin activated."
    } else if isset("activate-multi") {
        "Selected plugins activated."
    } else if isset("deactivate") {
        "Plugin deactivated."
    } else if isset("deactivate-multi") {
        "Selected plugins deactivated."
    } else if action == Some(b"update-selected") {
        "All selected plugins are up to date."
    } else if isset("resume") {
        "Plugin resumed."
    } else {
        return Ok(String::new());
    };
    Ok(updated(message))
}

/// WP_List_Table::display() of the plugin table.
fn display(
    ctx: &mut Ctx,
    admin: &mut Admin,
    request: &Request,
    status: &str,
    hidden: &[String],
    installed: &[wprs_sdk::PluginMeta],
    active_list: &[String],
) -> Result<String> {
    let referer = esc_attr(ctx, &ctx.request_uri.clone())?;
    let nonce_val = nonce(ctx, "bulk-plugins")?;
    let mut out = format!(
        "<input type=\"hidden\" id=\"_wpnonce\" name=\"_wpnonce\" value=\"{nonce_val}\" /><input type=\"hidden\" name=\"_wp_http_referer\" value=\"{referer}\" />"
    );
    let mut actions = vec![
        ("activate-selected", "Activate"),
        ("deactivate-selected", "Deactivate"),
    ];
    if admin.can(ctx, "update_plugins")? {
        actions.push(("update-selected", "Update"));
    }
    if admin.can(ctx, "delete_plugins")? {
        actions.push(("delete-selected", "Delete"));
    }
    let s = request.request_value_slashed("s");
    let search_needle = match &s {
        Some(Value::String(raw)) if !raw.is_empty() && raw != b"0" => {
            Some(lossy(&wprs_php::functions::urldecode(&unslash(raw))).to_ascii_lowercase())
        }
        _ => None,
    };
    let visible: Vec<&wprs_sdk::PluginMeta> = installed
        .iter()
        .filter(|meta| {
            let is_active = active_list.iter().any(|f| f == &meta.file);
            match status {
                "active" => is_active,
                "inactive" => !is_active,
                "search" => match &search_needle {
                    Some(needle) => {
                        meta.name.to_ascii_lowercase().contains(needle)
                            || meta.description.to_ascii_lowercase().contains(needle)
                            || meta.author.to_ascii_lowercase().contains(needle)
                    }
                    None => true,
                },
                _ => true,
            }
        })
        .collect();
    let total_items = visible.len() as i64;
    let total_pages = i64::from(!visible.is_empty());
    let bulk_class = if visible.is_empty() {
        "alignleft actions bulkactions hidden"
    } else {
        "alignleft actions bulkactions"
    };
    out.push_str(&format!(
        "\t<div class=\"tablenav top\">\n\n\t\t\t\t<div class=\"{bulk_class}\">\n\t\t\t"
    ));
    out.push_str(&list_table::bulk_actions(ctx, &actions, "top")?);
    out.push_str("\t\t</div>\n\t\t");
    out.push_str(&list_table::pagination(
        ctx,
        total_items,
        total_pages,
        1,
        "top",
        "Plugins list navigation",
    )?);
    out.push_str("\n\t\t<br class=\"clear\" />\n\t</div>\n\t\t");
    let sort = list_table::current_sort(None, None);
    let head = list_table::column_headers(ctx, &COLUMNS, hidden, "name", &sort, 1)?;
    let foot = list_table::column_headers(ctx, &COLUMNS, hidden, "name", &sort, 2)?;
    let colspan = list_table::column_count(&COLUMNS, hidden);
    let mut rows_html = String::new();
    if visible.is_empty() {
        let no_items = match s {
            Some(Value::String(s)) if !s.is_empty() && s != b"0" => {
                let shown = esc_html(ctx, &wprs_php::functions::urldecode(&unslash(&s)))?;
                let mut text = format!("No plugins found for: <strong>{shown}</strong>.");
                if admin.can(ctx, "install_plugins")? {
                    let encoded = lossy(&wprs_formatting::query_arg::urlencode(shown.as_bytes()));
                    let url = crate::login::admin_url(
                        ctx,
                        &format!("plugin-install.php?tab=search&s={encoded}"),
                        "admin",
                    )?;
                    let url = esc_url(ctx, &url)?;
                    text.push_str(&format!(
                        " <a href=\"{url}\">Search for plugins in the WordPress Plugin Directory.</a>"
                    ));
                }
                text
            }
            _ => "No plugins are currently available.".to_string(),
        };
        rows_html.push_str(&format!(
            "<tr class=\"no-items\"><td class=\"colspanchange\" colspan=\"{colspan}\">{no_items}</td></tr>"
        ));
    } else {
        for meta in &visible {
            let is_active = active_list.iter().any(|f| f == &meta.file);
            let row_class = if is_active { "active" } else { "inactive" };
            let slug_attr = esc_attr(ctx, meta.slug.as_bytes())?;
            let file_attr = esc_attr(ctx, meta.file.as_bytes())?;
            let name_html = esc_html(ctx, meta.name.as_bytes())?;
            let encoded_file = lossy(&wprs_formatting::query_arg::urlencode(meta.file.as_bytes()));
            let action_link = if is_active {
                let n = nonce(ctx, &format!("deactivate-plugin_{}", meta.file))?;
                let url = esc_url(
                    ctx,
                    format!(
                        "plugins.php?action=deactivate&plugin={encoded_file}&plugin_status={status}&paged=1&_wpnonce={n}"
                    )
                    .as_bytes(),
                )?;
                format!(
                    "<span class='deactivate'><a href=\"{url}\" id=\"deactivate-{slug_attr}\" aria-label=\"Deactivate {name_html}\">Deactivate</a></span>"
                )
            } else {
                let n = nonce(ctx, &format!("activate-plugin_{}", meta.file))?;
                let url = esc_url(
                    ctx,
                    format!(
                        "plugins.php?action=activate&plugin={encoded_file}&plugin_status={status}&paged=1&_wpnonce={n}"
                    )
                    .as_bytes(),
                )?;
                format!(
                    "<span class='activate'><a href=\"{url}\" id=\"activate-{slug_attr}\" class=\"edit\" aria-label=\"Activate {name_html}\">Activate</a></span>"
                )
            };
            let mut meta_parts = Vec::new();
            if !meta.version.is_empty() {
                let ver = esc_html(ctx, meta.version.as_bytes())?;
                meta_parts.push(format!("Version {ver}"));
            }
            if !meta.author.is_empty() {
                let author = esc_html(ctx, meta.author.as_bytes())?;
                if !meta.author_uri.is_empty() {
                    let uri = esc_url(ctx, meta.author_uri.as_bytes())?;
                    meta_parts.push(format!("By <a href=\"{uri}\">{author}</a>"));
                } else {
                    meta_parts.push(format!("By {author}"));
                }
            }
            if !meta.plugin_uri.is_empty() {
                let uri = esc_url(ctx, meta.plugin_uri.as_bytes())?;
                meta_parts.push(format!("<a href=\"{uri}\">Visit plugin site</a>"));
            }
            let desc_html = meta.description.as_str();
            let meta_line = meta_parts.join(" | ");
            rows_html.push_str(&format!(
                "<tr class=\"{row_class}\" data-slug=\"{slug_attr}\" data-plugin=\"{file_attr}\">\
                 <th scope='row' class='check-column'><input type='checkbox' name='checked[]' value='{file_attr}' id='checkbox_{slug_attr}' /><label for='checkbox_{slug_attr}'><span class='screen-reader-text'>Select {name_html}</span></label></th>\
                 <td class='plugin-title column-primary'><strong>{name_html}</strong><div class=\"row-actions visible\">{action_link}</div></td>\
                 <td class='column-description desc'><div class='plugin-description'><p>{desc_html}</p></div><div class='{row_class} second plugin-version-author-uri'>{meta_line}</div></td>\
                 </tr>\n"
            ));
        }
    }
    out.push_str(&format!(
        "<h2 class='screen-reader-text'>Plugins list</h2><table class=\"wp-list-table widefat plugins\">\n\t\t\t<thead>\n\t<tr>\n\t\t{head}\t</tr>\n\t</thead>\n\n\t<tbody id=\"the-list\"\n\t\t\t\t>\n\t\t{rows_html}\t</tbody>\n\n\t<tfoot>\n\t<tr>\n\t\t{foot}\t</tr>\n\t</tfoot>\n\n</table>\n"
    ));
    if !visible.is_empty() {
        out.push_str("\t<div class=\"tablenav bottom\">\n\n\t\t\t\t<div class=\"alignleft actions bulkactions\">\n\t\t\t");
        out.push_str(&list_table::bulk_actions(ctx, &actions, "bottom")?);
        out.push_str("\t\t</div>\n\t\t");
        out.push_str(&list_table::pagination(
            ctx,
            total_items,
            total_pages,
            1,
            "bottom",
            "Plugins list navigation",
        )?);
        out.push_str("\n\t\t<br class=\"clear\" />\n\t</div>\n\t\t");
    }
    Ok(out)
}

/// WP_Plugin_Dependencies::initialize(): no plugin declares dependencies;
/// the (empty) API data is stored on plugins.php and plugin-install.php.
pub(crate) fn dependencies_initialize(ctx: &mut Ctx) -> Result<()> {
    require_unhooked(ctx, "wp_plugin_dependencies_slug")?;
    let stored = wprs_options::site_transients::get(ctx, "wp_plugin_dependencies_plugin_data")
        .map_err(|e| e.to_string())?;
    match stored {
        Value::Array(a) if !a.is_empty() => {
            return unsupported("stored plugin dependency data");
        }
        _ => {}
    }
    wprs_options::site_transients::set(
        ctx,
        "wp_plugin_dependencies_plugin_data",
        Value::Array(PhpArray::new()),
        &Value::Int(0),
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}
