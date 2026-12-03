//! `wp-admin/includes/plugin.php` offline/local functions and hooks.
//!
//! Ported from pinned WordPress 7.1.4:
//! `get_plugin_files`, `get_plugins`, `get_mu_plugins`, `get_dropins`,
//! `activate_plugin`, `activate_plugins`, `deactivate_plugins`,
//! `delete_plugins`, `validate_active_plugins`, `validate_plugin_requirements`,
//! `is_uninstallable_plugin`, `uninstall_plugin`, `wp_clean_plugins_cache`,
//! `resume_plugin`, `paused_plugins_notice`, `deactivated_plugins_notice`,
//! `wp_add_privacy_policy_content`, and their hooks.

use crate::update::WP_VERSION;
use crate::upgrade_helpers::{__get_option, UpgradeDbContext};
use std::cmp::Ordering;
use std::path::Path;
use wprs_formatting::url::esc_url;
use wprs_hooks::{apply_filters, do_action, get_file_data, plugin_basename};
use wprs_model::ModelError;
use wprs_options::site_transients;
use wprs_php::functions_php::validate_file;
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn str_val(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn arr_push(arr: &mut PhpArray, val: Value) {
    let mut next = 0i64;
    for (k, _) in arr.iter() {
        if let Key::Int(i) = k
            && *i >= next
        {
            next = *i + 1;
        }
    }
    arr.insert(Key::Int(next), val);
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

fn is_wp_error(val: &Value) -> bool {
    matches!(val, Value::Object { class, .. } if class == "WP_Error")
}

/// Natural case-insensitive comparison matching PHP `strnatcasecmp()`.
pub fn strnatcasecmp(a: &str, b: &str) -> Ordering {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let (mut i, mut j) = (0, 0);
    loop {
        while i < ab.len() && ab[i].is_ascii_whitespace() {
            i += 1;
        }
        while j < bb.len() && bb[j].is_ascii_whitespace() {
            j += 1;
        }
        if i >= ab.len() || j >= bb.len() {
            return (i < ab.len()).cmp(&(j < bb.len()));
        }
        if ab[i].is_ascii_digit() && bb[j].is_ascii_digit() {
            let si = i;
            while i < ab.len() && ab[i].is_ascii_digit() {
                i += 1;
            }
            let sj = j;
            while j < bb.len() && bb[j].is_ascii_digit() {
                j += 1;
            }
            let na = std::str::from_utf8(&ab[si..i]).unwrap_or("0");
            let nb = std::str::from_utf8(&bb[sj..j]).unwrap_or("0");
            let ta = na.trim_start_matches('0');
            let tb = nb.trim_start_matches('0');
            let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
            if ord != Ordering::Equal {
                return ord;
            }
        } else {
            let ca = ab[i].to_ascii_lowercase();
            let cb = bb[j].to_ascii_lowercase();
            if ca != cb {
                return ca.cmp(&cb);
            }
            i += 1;
            j += 1;
        }
    }
}

fn php_dirname(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/".to_owned();
    }
    match trimmed.rfind('/') {
        None => ".".to_owned(),
        Some(0) => "/".to_owned(),
        Some(pos) => trimmed[..pos].to_owned(),
    }
}

fn version_normalize(v: &str) -> Vec<u64> {
    let core = v.split(['-', '+']).next().unwrap_or(v);
    let mut parts: Vec<u64> = core
        .split('.')
        .map(|p| p.parse::<u64>().unwrap_or(0))
        .collect();
    while parts.len() < 3 {
        parts.push(0);
    }
    parts
}

fn is_version_compatible(required: &str, current: &str) -> bool {
    let req = required.trim();
    if req.is_empty() {
        return true;
    }
    let req_parts = version_normalize(req);
    let cur_parts = version_normalize(current);
    cur_parts >= req_parts
}

/// Parses plugin headers from a file without markup or translation
/// (`get_plugin_data($file, false, false)`).
pub fn get_plugin_data_raw<C: UpgradeDbContext>(
    ctx: &mut C,
    plugin_file: &str,
    wp_plugin_dir: &str,
    mu_plugin_dir: &str,
) -> PhpArray {
    let mut default_headers = PhpArray::new();
    for (k, h) in [
        ("Name", "Plugin Name"),
        ("PluginURI", "Plugin URI"),
        ("Version", "Version"),
        ("Description", "Description"),
        ("Author", "Author"),
        ("AuthorURI", "Author URI"),
        ("TextDomain", "Text Domain"),
        ("DomainPath", "Domain Path"),
        ("Network", "Network"),
        ("RequiresWP", "Requires at least"),
        ("RequiresPHP", "Requires PHP"),
        ("UpdateURI", "Update URI"),
        ("RequiresPlugins", "Requires Plugins"),
        ("_sitewide", "Site Wide Only"),
    ] {
        default_headers.insert(key(k), str_val(h));
    }

    let mut data = get_file_data(ctx, plugin_file.as_bytes(), &default_headers, b"plugin");

    let net_str = data
        .get(&key("Network"))
        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
        .unwrap_or_default();
    let sw_str = data
        .get(&key("_sitewide"))
        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
        .unwrap_or_default();
    let effective_net = if net_str.is_empty() && !sw_str.is_empty() {
        sw_str
    } else {
        net_str
    };
    data.insert(
        key("Network"),
        Value::Bool(effective_net.eq_ignore_ascii_case("true")),
    );
    data.remove(&key("_sitewide"));

    let td_empty = data
        .get(&key("TextDomain"))
        .is_none_or(|v| v.to_string_bytes().is_empty());
    if td_empty {
        let base = plugin_basename(
            plugin_file.as_bytes(),
            wp_plugin_dir.as_bytes(),
            mu_plugin_dir.as_bytes(),
            &[],
        );
        let base_s = String::from_utf8_lossy(&base);
        let slug = php_dirname(&base_s);
        if slug != "." && !slug.contains('/') {
            data.insert(key("TextDomain"), str_val(&slug));
        }
    }

    let name = data
        .get(&key("Name"))
        .cloned()
        .unwrap_or_else(|| str_val(""));
    let author = data
        .get(&key("Author"))
        .cloned()
        .unwrap_or_else(|| str_val(""));
    data.insert(key("Title"), name);
    data.insert(key("AuthorName"), author);
    data
}

fn list_files_recursive(dir: &Path, levels: usize, exclusions: &[String], out: &mut Vec<String>) {
    if levels == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut items: Vec<_> = entries.filter_map(Result::ok).collect();
    items.sort_by_key(|e| e.file_name());
    for entry in items {
        let fname = entry.file_name().to_string_lossy().into_owned();
        if fname.starts_with('.') || exclusions.iter().any(|ex| ex == &fname) {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            list_files_recursive(&path, levels - 1, exclusions, out);
        } else {
            out.push(path.to_string_lossy().into_owned());
        }
    }
}

/// `wp-admin/includes/plugin.php::get_plugin_files()`.
pub fn get_plugin_files<C: UpgradeDbContext>(
    ctx: &mut C,
    plugin: &str,
    wp_plugin_dir: &str,
    mu_plugin_dir: &str,
) -> PhpArray {
    let plugin_file = format!("{wp_plugin_dir}/{plugin}");
    let dir = php_dirname(&plugin_file);
    let main_base = String::from_utf8_lossy(&plugin_basename(
        plugin_file.as_bytes(),
        wp_plugin_dir.as_bytes(),
        mu_plugin_dir.as_bytes(),
        &[],
    ))
    .into_owned();
    let mut files = vec![main_base];

    if Path::new(&dir).is_dir() && dir != wp_plugin_dir {
        let mut default_ex = PhpArray::new();
        for ex in ["CVS", "node_modules", "vendor", "bower_components"] {
            arr_push(&mut default_ex, str_val(ex));
        }
        let filtered = apply_filters(
            ctx,
            "plugin_files_exclusions",
            Value::Array(default_ex),
            &[],
        );
        let mut exclusions = Vec::new();
        if let Value::Array(arr) = filtered {
            for (_, v) in arr.iter() {
                exclusions.push(String::from_utf8_lossy(&v.to_string_bytes()).into_owned());
            }
        }
        let mut found = Vec::new();
        list_files_recursive(Path::new(&dir), 100, &exclusions, &mut found);
        for f in found {
            let b = String::from_utf8_lossy(&plugin_basename(
                f.as_bytes(),
                wp_plugin_dir.as_bytes(),
                mu_plugin_dir.as_bytes(),
                &[],
            ))
            .into_owned();
            if !files.contains(&b) {
                files.push(b);
            }
        }
    }

    let mut out = PhpArray::new();
    for f in files {
        arr_push(&mut out, str_val(&f));
    }
    out
}

/// `wp-admin/includes/plugin.php::get_plugins()`.
pub fn get_plugins<C: UpgradeDbContext>(
    ctx: &mut C,
    plugin_folder: &str,
    wp_plugin_dir: &str,
    mu_plugin_dir: &str,
) -> PhpArray {
    let plugin_root = if plugin_folder.is_empty() {
        wp_plugin_dir.to_owned()
    } else {
        format!("{wp_plugin_dir}{plugin_folder}")
    };

    let mut plugin_files = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&plugin_root) {
        for entry in entries.filter_map(Result::ok) {
            let fname = entry.file_name().to_string_lossy().into_owned();
            if fname.starts_with('.') {
                continue;
            }
            let full = entry.path();
            if full.is_dir() {
                if let Ok(subentries) = std::fs::read_dir(&full) {
                    for sub in subentries.filter_map(Result::ok) {
                        let sname = sub.file_name().to_string_lossy().into_owned();
                        if !sname.starts_with('.') && sname.ends_with(".php") {
                            plugin_files.push(format!("{fname}/{sname}"));
                        }
                    }
                }
            } else if fname.ends_with(".php") {
                plugin_files.push(fname);
            }
        }
    }

    if plugin_files.is_empty() {
        return PhpArray::new();
    }

    let mut collected: Vec<(String, String, PhpArray)> = Vec::new();
    for pf in plugin_files {
        let full_path = format!("{plugin_root}/{pf}");
        if !Path::new(&full_path).is_file() {
            continue;
        }
        let data = get_plugin_data_raw(ctx, &full_path, wp_plugin_dir, mu_plugin_dir);
        let name = data
            .get(&key("Name"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        let base = String::from_utf8_lossy(&plugin_basename(
            pf.as_bytes(),
            wp_plugin_dir.as_bytes(),
            mu_plugin_dir.as_bytes(),
            &[],
        ))
        .into_owned();
        collected.push((base, name, data));
    }

    collected.sort_by(|a, b| strnatcasecmp(&a.1, &b.1).then_with(|| a.0.cmp(&b.0)));

    let mut out = PhpArray::new();
    for (base, _, data) in collected {
        out.insert(key(&base), Value::Array(data));
    }
    out
}

/// `wp-admin/includes/plugin.php::get_mu_plugins()`.
pub fn get_mu_plugins<C: UpgradeDbContext>(
    ctx: &mut C,
    mu_plugin_dir: &str,
    wp_plugin_dir: &str,
) -> PhpArray {
    let dir = Path::new(mu_plugin_dir);
    if !dir.is_dir() {
        return PhpArray::new();
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return PhpArray::new();
    };
    let mut collected: Vec<(String, String, PhpArray)> = Vec::new();
    for entry in entries.filter_map(Result::ok) {
        let fname = entry.file_name().to_string_lossy().into_owned();
        if !fname.ends_with(".php") {
            continue;
        }
        let full_path = format!("{mu_plugin_dir}/{fname}");
        let Ok(meta) = std::fs::metadata(&full_path) else {
            continue;
        };
        if fname == "index.php" && meta.len() <= 30 {
            continue;
        }
        let mut data = get_plugin_data_raw(ctx, &full_path, wp_plugin_dir, mu_plugin_dir);
        let name = data
            .get(&key("Name"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        let final_name = if name.is_empty() {
            data.insert(key("Name"), str_val(&fname));
            fname.clone()
        } else {
            name
        };
        collected.push((fname, final_name, data));
    }

    collected.sort_by(|a, b| strnatcasecmp(&a.1, &b.1).then_with(|| a.0.cmp(&b.0)));
    let mut out = PhpArray::new();
    for (fname, _, data) in collected {
        out.insert(key(&fname), Value::Array(data));
    }
    out
}

const SINGLE_SITE_DROPINS: &[&str] = &[
    "advanced-cache.php",
    "db.php",
    "db-error.php",
    "install.php",
    "maintenance.php",
    "object-cache.php",
    "php-error.php",
    "fatal-error-handler.php",
];

/// `wp-admin/includes/plugin.php::get_dropins()`.
pub fn get_dropins<C: UpgradeDbContext>(
    ctx: &mut C,
    wp_content_dir: &str,
    wp_plugin_dir: &str,
    mu_plugin_dir: &str,
) -> PhpArray {
    let Ok(entries) = std::fs::read_dir(wp_content_dir) else {
        return PhpArray::new();
    };
    let mut collected: Vec<(String, PhpArray)> = Vec::new();
    for entry in entries.filter_map(Result::ok) {
        let fname = entry.file_name().to_string_lossy().into_owned();
        if !SINGLE_SITE_DROPINS.contains(&fname.as_str()) {
            continue;
        }
        let full_path = format!("{wp_content_dir}/{fname}");
        if !Path::new(&full_path).is_file() {
            continue;
        }
        let mut data = get_plugin_data_raw(ctx, &full_path, wp_plugin_dir, mu_plugin_dir);
        let name_empty = data
            .get(&key("Name"))
            .is_none_or(|v| v.to_string_bytes().is_empty());
        if name_empty {
            data.insert(key("Name"), str_val(&fname));
        }
        collected.push((fname, data));
    }
    collected.sort_by(|a, b| strnatcasecmp(&a.0, &b.0));
    let mut out = PhpArray::new();
    for (fname, data) in collected {
        out.insert(key(&fname), Value::Array(data));
    }
    out
}

/// `wp-admin/includes/plugin.php::validate_plugin()`.
pub fn validate_plugin<C: UpgradeDbContext>(
    ctx: &mut C,
    plugin: &str,
    wp_plugin_dir: &str,
    mu_plugin_dir: &str,
) -> Value {
    if validate_file(plugin.as_bytes(), &[]) != 0 {
        return wp_error_val("plugin_invalid", "Invalid plugin path.");
    }
    if !Path::new(&format!("{wp_plugin_dir}/{plugin}")).exists() {
        return wp_error_val("plugin_not_found", "Plugin file does not exist.");
    }
    let installed = get_plugins(ctx, "", wp_plugin_dir, mu_plugin_dir);
    if installed.get(&key(plugin)).is_none() {
        return wp_error_val(
            "no_plugin_header",
            "The plugin does not have a valid header.",
        );
    }
    Value::Int(0)
}

/// `wp-admin/includes/plugin.php::validate_plugin_requirements()`.
pub fn validate_plugin_requirements<C: UpgradeDbContext>(
    ctx: &mut C,
    plugin: &str,
    wp_plugin_dir: &str,
    mu_plugin_dir: &str,
    php_version: &str,
) -> Value {
    let full = format!("{wp_plugin_dir}/{plugin}");
    let headers = get_plugin_data_raw(ctx, &full, wp_plugin_dir, mu_plugin_dir);
    let name = headers
        .get(&key("Name"))
        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
        .unwrap_or_default();
    let req_wp = headers
        .get(&key("RequiresWP"))
        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
        .unwrap_or_default();
    let req_php = headers
        .get(&key("RequiresPHP"))
        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
        .unwrap_or_default();

    let compatible_wp = is_version_compatible(&req_wp, WP_VERSION);
    let compatible_php = is_version_compatible(&req_php, php_version);

    let php_url = "https://wordpress.org/documentation/article/update-php/";
    let php_update_msg = format!("</p><p><a href=\"{php_url}\">Learn more about updating PHP</a>.");

    if !compatible_wp && !compatible_php {
        return wp_error_val(
            "plugin_wp_php_incompatible",
            &format!(
                "<p><strong>Error:</strong> Current versions of WordPress ({WP_VERSION}) and PHP ({php_version}) do not meet minimum requirements for {name}. The plugin requires WordPress {req_wp} and PHP {req_php}.{php_update_msg}</p>"
            ),
        );
    }
    if !compatible_php {
        return wp_error_val(
            "plugin_php_incompatible",
            &format!(
                "<p><strong>Error:</strong> Current PHP version ({php_version}) does not meet minimum requirements for {name}. The plugin requires PHP {req_php}.{php_update_msg}</p>"
            ),
        );
    }
    if !compatible_wp {
        return wp_error_val(
            "plugin_wp_incompatible",
            &format!(
                "<p><strong>Error:</strong> Current WordPress version ({WP_VERSION}) does not meet minimum requirements for {name}. The plugin requires WordPress {req_wp}.</p>"
            ),
        );
    }

    apply_filters(
        ctx,
        "validate_plugin_requirements",
        Value::Bool(true),
        &[str_val(plugin)],
    )
}

/// `wp-admin/includes/plugin.php::is_uninstallable_plugin()`.
pub fn is_uninstallable_plugin<C: UpgradeDbContext>(
    ctx: &mut C,
    plugin: &str,
    wp_plugin_dir: &str,
    mu_plugin_dir: &str,
) -> Result<bool, ModelError> {
    let file = String::from_utf8_lossy(&plugin_basename(
        plugin.as_bytes(),
        wp_plugin_dir.as_bytes(),
        mu_plugin_dir.as_bytes(),
        &[],
    ))
    .into_owned();
    let opt = wprs_options::get(
        ctx,
        "uninstall_plugins",
        Some(Value::Array(PhpArray::new())),
    )?;
    if let Value::Array(arr) = opt
        && arr.get(&key(&file)).is_some()
    {
        return Ok(true);
    }
    let uninstall_path = format!("{wp_plugin_dir}/{}/uninstall.php", php_dirname(&file));
    Ok(Path::new(&uninstall_path).exists())
}

/// `wp-admin/includes/plugin.php::uninstall_plugin()` (offline hook & option path).
pub fn uninstall_plugin<C: UpgradeDbContext>(
    ctx: &mut C,
    plugin: &str,
    wp_plugin_dir: &str,
    mu_plugin_dir: &str,
) -> Result<Value, ModelError> {
    let file = String::from_utf8_lossy(&plugin_basename(
        plugin.as_bytes(),
        wp_plugin_dir.as_bytes(),
        mu_plugin_dir.as_bytes(),
        &[],
    ))
    .into_owned();
    let raw = wprs_options::get(
        ctx,
        "uninstall_plugins",
        Some(Value::Array(PhpArray::new())),
    )?;
    let mut uninstallable = match raw {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    };

    do_action(
        ctx,
        "pre_uninstall_plugin",
        &[str_val(plugin), Value::Array(uninstallable.clone())],
    );

    let uninstall_path = format!("{wp_plugin_dir}/{}/uninstall.php", php_dirname(&file));
    if Path::new(&uninstall_path).exists() {
        if uninstallable.remove(&key(&file)).is_some() {
            wprs_options::update(
                ctx,
                "uninstall_plugins",
                Value::Array(uninstallable),
                &Value::Null,
            )?;
        }
        return Ok(Value::Bool(true));
    }

    if uninstallable.remove(&key(&file)).is_some() {
        wprs_options::update(
            ctx,
            "uninstall_plugins",
            Value::Array(uninstallable),
            &Value::Null,
        )?;
        do_action(ctx, &format!("uninstall_{file}"), &[]);
    }
    Ok(Value::Null)
}

fn get_active_plugins_vec<C: UpgradeDbContext>(ctx: &mut C) -> Result<Vec<String>, ModelError> {
    let raw = wprs_options::get(ctx, "active_plugins", Some(Value::Array(PhpArray::new())))?;
    let mut out = Vec::new();
    if let Value::Array(arr) = raw {
        for (_, v) in arr.iter() {
            out.push(String::from_utf8_lossy(&v.to_string_bytes()).into_owned());
        }
    }
    Ok(out)
}

fn save_active_plugins_vec<C: UpgradeDbContext>(
    ctx: &mut C,
    plugins: &[String],
) -> Result<(), ModelError> {
    let mut arr = PhpArray::new();
    for (idx, p) in plugins.iter().enumerate() {
        arr.insert(Key::Int(idx as i64), str_val(p));
    }
    wprs_options::update(ctx, "active_plugins", Value::Array(arr), &Value::Null)?;
    Ok(())
}

/// `wp-admin/includes/plugin.php::activate_plugin()` (single-site, no PHP eval).
pub fn activate_plugin<C: UpgradeDbContext>(
    ctx: &mut C,
    plugin: &str,
    wp_plugin_dir: &str,
    mu_plugin_dir: &str,
    php_version: &str,
    silent: bool,
) -> Result<Value, ModelError> {
    let plugin = String::from_utf8_lossy(&plugin_basename(
        plugin.trim().as_bytes(),
        wp_plugin_dir.as_bytes(),
        mu_plugin_dir.as_bytes(),
        &[],
    ))
    .into_owned();

    let valid = validate_plugin(ctx, &plugin, wp_plugin_dir, mu_plugin_dir);
    if is_wp_error(&valid) {
        return Ok(valid);
    }
    let req = validate_plugin_requirements(ctx, &plugin, wp_plugin_dir, mu_plugin_dir, php_version);
    if is_wp_error(&req) {
        return Ok(req);
    }

    let current = get_active_plugins_vec(ctx)?;
    if !current.contains(&plugin) {
        if !silent {
            do_action(
                ctx,
                "activate_plugin",
                &[str_val(&plugin), Value::Bool(false)],
            );
            do_action(ctx, &format!("activate_{plugin}"), &[Value::Bool(false)]);
        }
        let mut updated = get_active_plugins_vec(ctx)?;
        updated.push(plugin.clone());
        updated.sort();
        save_active_plugins_vec(ctx, &updated)?;
        if !silent {
            do_action(
                ctx,
                "activated_plugin",
                &[str_val(&plugin), Value::Bool(false)],
            );
        }
    }

    Ok(Value::Null)
}

/// `wp-admin/includes/plugin.php::activate_plugins()`.
pub fn activate_plugins<C: UpgradeDbContext>(
    ctx: &mut C,
    plugins: &[String],
    wp_plugin_dir: &str,
    mu_plugin_dir: &str,
    php_version: &str,
    silent: bool,
) -> Result<Value, ModelError> {
    let mut errors = PhpArray::new();
    for p in plugins {
        let res = activate_plugin(ctx, p, wp_plugin_dir, mu_plugin_dir, php_version, silent)?;
        if is_wp_error(&res) {
            errors.insert(key(p), res);
        }
    }
    if !errors.is_empty() {
        return Ok(wp_error_val(
            "plugins_invalid",
            "One of the plugins is invalid.",
        ));
    }
    Ok(Value::Bool(true))
}

/// `wp-admin/includes/plugin.php::deactivate_plugins()` (single-site).
pub fn deactivate_plugins<C: UpgradeDbContext>(
    ctx: &mut C,
    plugins: &[String],
    wp_plugin_dir: &str,
    mu_plugin_dir: &str,
    silent: bool,
) -> Result<(), ModelError> {
    let mut current = get_active_plugins_vec(ctx)?;
    let mut do_blog = false;

    for raw in plugins {
        let plugin = String::from_utf8_lossy(&plugin_basename(
            raw.trim().as_bytes(),
            wp_plugin_dir.as_bytes(),
            mu_plugin_dir.as_bytes(),
            &[],
        ))
        .into_owned();
        if !current.contains(&plugin) {
            continue;
        }
        if !silent {
            do_action(
                ctx,
                "deactivate_plugin",
                &[str_val(&plugin), Value::Bool(false)],
            );
        }
        if let Some(pos) = current.iter().position(|x| x == &plugin) {
            current.remove(pos);
            do_blog = true;
        }
        if !silent {
            do_action(ctx, &format!("deactivate_{plugin}"), &[Value::Bool(false)]);
            do_action(
                ctx,
                "deactivated_plugin",
                &[str_val(&plugin), Value::Bool(false)],
            );
        }
    }

    if do_blog {
        save_active_plugins_vec(ctx, &current)?;
    }
    Ok(())
}

/// `wp-admin/includes/plugin.php::validate_active_plugins()`.
pub fn validate_active_plugins<C: UpgradeDbContext>(
    ctx: &mut C,
    wp_plugin_dir: &str,
    mu_plugin_dir: &str,
) -> Result<PhpArray, ModelError> {
    let raw = wprs_options::get(ctx, "active_plugins", Some(Value::Array(PhpArray::new())))?;
    let plugins = match raw {
        Value::Array(arr) => {
            let mut v = Vec::new();
            for (_, item) in arr.iter() {
                v.push(String::from_utf8_lossy(&item.to_string_bytes()).into_owned());
            }
            v
        }
        _ => {
            wprs_options::update(
                ctx,
                "active_plugins",
                Value::Array(PhpArray::new()),
                &Value::Null,
            )?;
            Vec::new()
        }
    };

    let mut invalid = PhpArray::new();
    for p in plugins {
        let res = validate_plugin(ctx, &p, wp_plugin_dir, mu_plugin_dir);
        if is_wp_error(&res) {
            invalid.insert(key(&p), res);
            deactivate_plugins(ctx, &[p], wp_plugin_dir, mu_plugin_dir, true)?;
        }
    }
    Ok(invalid)
}

/// `wp-admin/includes/plugin.php::delete_plugins()` (direct local filesystem).
pub fn delete_plugins<C: UpgradeDbContext>(
    ctx: &mut C,
    plugins: &[String],
    wp_plugin_dir: &str,
    mu_plugin_dir: &str,
) -> Result<Value, ModelError> {
    if plugins.is_empty() {
        return Ok(Value::Bool(false));
    }
    let plugins_dir_slash = format!("{}/", wp_plugin_dir.trim_end_matches('/'));
    let mut errors = Vec::new();

    for plugin_file in plugins {
        if is_uninstallable_plugin(ctx, plugin_file, wp_plugin_dir, mu_plugin_dir)? {
            let _ = uninstall_plugin(ctx, plugin_file, wp_plugin_dir, mu_plugin_dir)?;
        }
        do_action(ctx, "delete_plugin", &[str_val(plugin_file)]);

        let full = format!("{plugins_dir_slash}{plugin_file}");
        let this_plugin_dir = format!("{}/", php_dirname(&full).trim_end_matches('/'));
        let deleted = if plugin_file.contains('/') && this_plugin_dir != plugins_dir_slash {
            std::fs::remove_dir_all(&this_plugin_dir).is_ok()
        } else {
            std::fs::remove_file(&full).is_ok()
        };

        do_action(
            ctx,
            "deleted_plugin",
            &[str_val(plugin_file), Value::Bool(deleted)],
        );
        if !deleted {
            errors.push(plugin_file.clone());
        }
    }

    let current = site_transients::get(ctx, "update_plugins")?;
    if current.to_bool() {
        let mut updated = current;
        if let Value::Object {
            ref mut properties, ..
        } = updated
            && let Some(Value::Array(resp)) = properties.get_mut(&key("response"))
        {
            for p in plugins {
                if !errors.contains(p) {
                    resp.remove(&key(p));
                }
            }
        }
        site_transients::set(ctx, "update_plugins", updated, &Value::Int(0))?;
    }

    if !errors.is_empty() {
        let joined = errors.join(", ");
        let msg = if errors.len() == 1 {
            format!("Could not fully remove the plugin {joined}.")
        } else {
            format!("Could not fully remove the plugins {joined}.")
        };
        return Ok(wp_error_val("could_not_remove_plugin", &msg));
    }

    Ok(Value::Bool(true))
}

/// `wp-admin/includes/plugin.php::wp_clean_plugins_cache()`.
pub fn wp_clean_plugins_cache<C: UpgradeDbContext>(
    ctx: &mut C,
    clear_update_cache: bool,
) -> Result<(), ModelError> {
    if clear_update_cache {
        let _ = site_transients::delete(ctx, "update_plugins")?;
    }
    Ok(())
}

/// `wp-admin/includes/plugin.php::resume_plugin()` (storage-backed).
pub fn resume_plugin(plugin: &str, recovery_active: bool, paused_plugins: &mut PhpArray) -> Value {
    if !recovery_active {
        return wp_error_val("could_not_resume_plugin", "Could not resume the plugin.");
    }
    let ext = plugin.split('/').next().unwrap_or(plugin);
    paused_plugins.remove(&key(ext));
    Value::Bool(true)
}

/// `wp-admin/includes/plugin.php::paused_plugins_notice()`.
pub fn paused_plugins_notice<C: UpgradeDbContext>(
    ctx: &mut C,
    pagenow: &str,
    paused_plugins: Option<&PhpArray>,
) -> Result<String, ModelError> {
    if pagenow == "plugins.php" {
        return Ok(String::new());
    }
    if !ctx.upgrade_current_user_can("resume_plugins") {
        return Ok(String::new());
    }
    let Some(paused) = paused_plugins else {
        return Ok(String::new());
    };
    if paused.is_empty() {
        return Ok(String::new());
    }
    let siteurl = __get_option(ctx, "siteurl")?;
    let base = String::from_utf8_lossy(&siteurl.to_string_bytes()).into_owned();
    let raw_url = format!(
        "{}/wp-admin/plugins.php?plugin_status=paused",
        base.trim_end_matches('/')
    );
    let escaped_val = esc_url(ctx, str_val(&raw_url), Value::Null, str_val("display"))
        .unwrap_or_else(|_| str_val(&raw_url));
    let url = String::from_utf8_lossy(&escaped_val.to_string_bytes()).into_owned();
    Ok(format!(
        "<div class=\"notice notice-error\"><p><strong>One or more plugins failed to load properly.</strong><br>You can find more details and make changes on the Plugins screen.</p><p><a href=\"{url}\">Go to the Plugins screen</a></p></div>"
    ))
}

/// `wp-admin/includes/plugin.php::deactivated_plugins_notice()`.
pub fn deactivated_plugins_notice<C: UpgradeDbContext>(
    ctx: &mut C,
    pagenow: &str,
) -> Result<String, ModelError> {
    if pagenow == "plugins.php" {
        return Ok(String::new());
    }
    if !ctx.upgrade_current_user_can("activate_plugins") {
        return Ok(String::new());
    }
    let raw = wprs_options::get(ctx, "wp_force_deactivated_plugins", None)?;
    if matches!(raw, Value::Bool(false)) {
        wprs_options::update(
            ctx,
            "wp_force_deactivated_plugins",
            Value::Array(PhpArray::new()),
            &Value::Bool(false),
        )?;
        return Ok(String::new());
    }
    let Value::Array(list) = raw else {
        return Ok(String::new());
    };
    if list.is_empty() {
        return Ok(String::new());
    }

    let siteurl = __get_option(ctx, "siteurl")?;
    let base = String::from_utf8_lossy(&siteurl.to_string_bytes()).into_owned();
    let raw_url = format!(
        "{}/wp-admin/plugins.php?plugin_status=inactive",
        base.trim_end_matches('/')
    );
    let escaped_val = esc_url(ctx, str_val(&raw_url), Value::Null, str_val("display"))
        .unwrap_or_else(|_| str_val(&raw_url));
    let url = String::from_utf8_lossy(&escaped_val.to_string_bytes()).into_owned();

    let mut out = String::new();
    for (_, item) in list.iter() {
        let Value::Array(p) = item else {
            continue;
        };
        let plugin_name = p
            .get(&key("plugin_name"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        let ver_deact = p
            .get(&key("version_deactivated"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        let ver_compat = p
            .get(&key("version_compatible"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();

        let explanation = if !ver_compat.is_empty() && !ver_deact.is_empty() {
            format!(
                "{plugin_name} {ver_deact} was deactivated due to incompatibility with WordPress {WP_VERSION}, please upgrade to {plugin_name} {ver_compat} or later."
            )
        } else {
            format!(
                "{plugin_name} {ver_deact} was deactivated due to incompatibility with WordPress {WP_VERSION}."
            )
        };
        out.push_str(&format!(
            "<div class=\"notice notice-warning\"><p><strong>{plugin_name} plugin deactivated during WordPress upgrade.</strong><br>{explanation}</p><p><a href=\"{url}\">Go to the Plugins screen</a></p></div>"
        ));
    }

    wprs_options::update(
        ctx,
        "wp_force_deactivated_plugins",
        Value::Array(PhpArray::new()),
        &Value::Bool(false),
    )?;
    Ok(out)
}

/// `wp-admin/includes/plugin.php::wp_add_privacy_policy_content()`.
pub fn wp_add_privacy_policy_content(
    plugin_name: &str,
    policy_text: &str,
    is_admin: bool,
    did_admin_init: bool,
    entries: &mut Vec<(String, String)>,
) -> bool {
    if !is_admin || !did_admin_init {
        return false;
    }
    entries.push((plugin_name.to_owned(), policy_text.to_owned()));
    true
}
