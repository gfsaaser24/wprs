//! `wp-admin/includes/class-wp-debug-data.php` remaining plugin/mu-plugin/dropin
//! methods and auto-update debug string hooks.
//!
//! Ported from pinned WordPress 7.1.4:
//! `WP_Debug_Data::check_for_updates`, `get_wp_dropins`, `get_wp_mu_plugins`,
//! `get_wp_plugins_active`, `get_wp_plugins_inactive`, `get_wp_plugins_raw_data`,
//! and hooks `plugin_auto_update_debug_string` and `theme_auto_update_debug_string`.

use crate::plugin::{get_dropins, get_mu_plugins, get_plugins};
use crate::update::wp_is_auto_update_enabled_for_type;
use crate::upgrade_helpers::UpgradeDbContext;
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

fn dropin_description(name: &str) -> &'static str {
    match name {
        "advanced-cache.php" => "Advanced caching plugin.",
        "db.php" => "Custom database class.",
        "db-error.php" => "Custom database error message.",
        "install.php" => "Custom installation script.",
        "maintenance.php" => "Custom maintenance message.",
        "object-cache.php" => "External object cache.",
        "php-error.php" => "Custom PHP error message.",
        "fatal-error-handler.php" => "Custom PHP fatal error handler.",
        _ => "",
    }
}

fn sanitize_text_simple(s: &str) -> String {
    let mut no_tags = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => no_tags.push(c),
            _ => {}
        }
    }
    no_tags.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn format_version_author(version: &str, author: &str) -> (String, String) {
    if !version.is_empty() && !author.is_empty() {
        (
            format!("Version {version} by {author}"),
            format!("version: {version}, author: {author}"),
        )
    } else if !author.is_empty() {
        (
            format!("By {author}"),
            format!("author: {author}, version: (undefined)"),
        )
    } else if !version.is_empty() {
        (
            format!("Version {version}"),
            format!("author: (undefined), version: {version}"),
        )
    } else {
        (
            "No version or author information is available.".to_owned(),
            "author: (undefined), version: (undefined)".to_owned(),
        )
    }
}

/// Port of remaining `WP_Debug_Data` methods.
pub struct WpDebugData;

impl WpDebugData {
    /// `WP_Debug_Data::check_for_updates()` (offline no-op when remote API is disabled).
    pub fn check_for_updates<C: UpgradeDbContext>(ctx: &mut C) -> Result<(), ModelError> {
        let _ = crate::update::wp_clean_update_cache(ctx);
        Ok(())
    }

    /// `WP_Debug_Data::get_wp_dropins()`.
    pub fn get_wp_dropins<C: UpgradeDbContext>(
        ctx: &mut C,
        abspath: &str,
        wp_content_dir: &str,
        wp_plugin_dir: &str,
        mu_plugin_dir: &str,
    ) -> PhpArray {
        let dropins = get_dropins(ctx, wp_content_dir, wp_plugin_dir, mu_plugin_dir);
        let mut fields = PhpArray::new();
        for (dk, _) in dropins.iter() {
            let name = match dk {
                Key::Int(i) => i.to_string(),
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
            };
            let mut entry = PhpArray::new();
            entry.insert(key("label"), str_val(&name));
            entry.insert(key("value"), str_val(dropin_description(&name)));
            entry.insert(key("debug"), str_val("true"));
            fields.insert(key(&sanitize_text_simple(&name)), Value::Array(entry));
        }

        let rel_content = wp_content_dir.replace(abspath, "");
        let mut out = PhpArray::new();
        out.insert(key("label"), str_val("Drop-ins"));
        out.insert(key("show_count"), Value::Bool(true));
        out.insert(
            key("description"),
            str_val(&format!(
                "Drop-ins are single files, found in the <code>{rel_content}</code> directory, that replace or enhance WordPress features in ways that are not possible for traditional plugins."
            )),
        );
        out.insert(key("fields"), Value::Array(fields));
        out
    }

    /// `WP_Debug_Data::get_wp_mu_plugins()`.
    pub fn get_wp_mu_plugins<C: UpgradeDbContext>(
        ctx: &mut C,
        mu_plugin_dir: &str,
        wp_plugin_dir: &str,
    ) -> PhpArray {
        let mu_plugins = get_mu_plugins(ctx, mu_plugin_dir, wp_plugin_dir);
        let mut fields = PhpArray::new();
        for (_, pv) in mu_plugins.iter() {
            let Value::Array(plugin) = pv else { continue };
            let name = plugin
                .get(&key("Name"))
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_default();
            let version = plugin
                .get(&key("Version"))
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_default();
            let author = plugin
                .get(&key("Author"))
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_default();
            let (val_s, dbg_s) = format_version_author(&version, &author);
            let mut entry = PhpArray::new();
            entry.insert(key("label"), str_val(&name));
            entry.insert(key("value"), str_val(&val_s));
            entry.insert(key("debug"), str_val(&dbg_s));
            fields.insert(key(&sanitize_text_simple(&name)), Value::Array(entry));
        }

        let mut out = PhpArray::new();
        out.insert(key("label"), str_val("Must Use Plugins"));
        out.insert(key("show_count"), Value::Bool(true));
        out.insert(key("fields"), Value::Array(fields));
        out
    }

    /// `WP_Debug_Data::get_wp_plugins_raw_data()`.
    pub fn get_wp_plugins_raw_data<C: UpgradeDbContext>(
        ctx: &mut C,
        wp_plugin_dir: &str,
        mu_plugin_dir: &str,
    ) -> Result<PhpArray, ModelError> {
        let plugins = get_plugins(ctx, "", wp_plugin_dir, mu_plugin_dir);
        let active_raw =
            wprs_options::get(ctx, "active_plugins", Some(Value::Array(PhpArray::new())))?;
        let active_list: Vec<String> = match active_raw {
            Value::Array(a) => a
                .iter()
                .map(|(_, v)| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .collect(),
            _ => Vec::new(),
        };

        let transient = site_transients::get(ctx, "update_plugins")?;
        let resp_map = match &transient {
            Value::Object { properties, .. } => properties.get(&key("response")),
            Value::Array(a) => a.get(&key("response")),
            _ => None,
        };

        let auto_updates_enabled = wp_is_auto_update_enabled_for_type(ctx, "plugin");
        let auto_updates: Vec<String> = if auto_updates_enabled {
            match wprs_options::get(
                ctx,
                "auto_update_plugins",
                Some(Value::Array(PhpArray::new())),
            )? {
                Value::Array(a) => a
                    .iter()
                    .map(|(_, v)| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                    .collect(),
                _ => Vec::new(),
            }
        } else {
            Vec::new()
        };

        let mut active_fields = PhpArray::new();
        let mut inactive_fields = PhpArray::new();

        for (pk, pv) in plugins.iter() {
            let plugin_path = match pk {
                Key::Int(i) => i.to_string(),
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
            };
            let Value::Array(plugin) = pv else { continue };
            let name = plugin
                .get(&key("Name"))
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_default();
            let version = plugin
                .get(&key("Version"))
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_default();
            let author = plugin
                .get(&key("Author"))
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_default();

            let (mut val_s, mut dbg_s) = format_version_author(&version, &author);

            if let Some(Value::Array(resp)) = resp_map
                && let Some(upd_v) = resp.get(&key(&plugin_path))
            {
                let upd_props = match upd_v {
                    Value::Object { properties, .. } => Some(properties),
                    Value::Array(a) => Some(a),
                    _ => None,
                };
                if let Some(up) = upd_props
                    && let Some(nv) = up.get(&key("new_version"))
                {
                    let nvs = String::from_utf8_lossy(&nv.to_string_bytes()).into_owned();
                    val_s.push_str(&format!(" (Latest version: {nvs})"));
                    dbg_s.push_str(&format!(" (latest version: {nvs})"));
                }
            }

            if auto_updates_enabled {
                let enabled = auto_updates.contains(&plugin_path);
                let default_au = if enabled {
                    "Auto-updates enabled"
                } else {
                    "Auto-updates disabled"
                };
                let filtered = apply_filters(
                    ctx,
                    "plugin_auto_update_debug_string",
                    str_val(default_au),
                    &[
                        str_val(&plugin_path),
                        Value::Array(plugin.clone()),
                        Value::Bool(enabled),
                    ],
                );
                let au_s = String::from_utf8_lossy(&filtered.to_string_bytes()).into_owned();
                val_s.push_str(&format!(" | {au_s}"));
                dbg_s.push_str(&format!(", {au_s}"));
            }

            let mut entry = PhpArray::new();
            entry.insert(key("label"), str_val(&name));
            entry.insert(key("value"), str_val(&val_s));
            entry.insert(key("debug"), str_val(&dbg_s));

            if active_list.contains(&plugin_path) {
                active_fields.insert(key(&sanitize_text_simple(&name)), Value::Array(entry));
            } else {
                inactive_fields.insert(key(&sanitize_text_simple(&name)), Value::Array(entry));
            }
        }

        let mut out = PhpArray::new();
        out.insert(key("wp-plugins-active"), Value::Array(active_fields));
        out.insert(key("wp-plugins-inactive"), Value::Array(inactive_fields));
        Ok(out)
    }

    /// `WP_Debug_Data::get_wp_plugins_active()`.
    pub fn get_wp_plugins_active<C: UpgradeDbContext>(
        ctx: &mut C,
        wp_plugin_dir: &str,
        mu_plugin_dir: &str,
    ) -> Result<PhpArray, ModelError> {
        let raw = Self::get_wp_plugins_raw_data(ctx, wp_plugin_dir, mu_plugin_dir)?;
        let fields = raw
            .get(&key("wp-plugins-active"))
            .cloned()
            .unwrap_or_else(|| Value::Array(PhpArray::new()));
        let mut out = PhpArray::new();
        out.insert(key("label"), str_val("Active Plugins"));
        out.insert(key("show_count"), Value::Bool(true));
        out.insert(key("fields"), fields);
        Ok(out)
    }

    /// `WP_Debug_Data::get_wp_plugins_inactive()`.
    pub fn get_wp_plugins_inactive<C: UpgradeDbContext>(
        ctx: &mut C,
        wp_plugin_dir: &str,
        mu_plugin_dir: &str,
    ) -> Result<PhpArray, ModelError> {
        let raw = Self::get_wp_plugins_raw_data(ctx, wp_plugin_dir, mu_plugin_dir)?;
        let fields = raw
            .get(&key("wp-plugins-inactive"))
            .cloned()
            .unwrap_or_else(|| Value::Array(PhpArray::new()));
        let mut out = PhpArray::new();
        out.insert(key("label"), str_val("Inactive Plugins"));
        out.insert(key("show_count"), Value::Bool(true));
        out.insert(key("fields"), fields);
        Ok(out)
    }

    /// Applies the `theme_auto_update_debug_string` filter for a theme.
    pub fn theme_auto_update_debug_string<C: UpgradeDbContext>(
        ctx: &mut C,
        theme_slug: &str,
        enabled: bool,
    ) -> String {
        let default_s = if enabled {
            "Auto-updates enabled"
        } else {
            "Auto-updates disabled"
        };
        let filtered = apply_filters(
            ctx,
            "theme_auto_update_debug_string",
            str_val(default_s),
            &[str_val(theme_slug), Value::Bool(enabled)],
        );
        String::from_utf8_lossy(&filtered.to_string_bytes()).into_owned()
    }
}
