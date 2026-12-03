//! `wp-admin/includes/update-core.php` offline/local helpers and hooks.
//!
//! Ported from pinned WordPress 7.1.4:
//! `_upgrade_422_find_genericons_files_in_folder`, `_upgrade_422_remove_genericons`,
//! `_upgrade_440_force_deactivate_incompatible_plugins`,
//! `_upgrade_core_deactivate_incompatible_plugins`, and the `update_feedback` /
//! `_core_updated_successfully` hooks.

use crate::plugin::deactivate_plugins;
use crate::upgrade_helpers::UpgradeDbContext;
use std::path::Path;
use wprs_hooks::{apply_filters, do_action};
use wprs_model::ModelError;
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn str_val(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn version_parts(v: &str) -> (Vec<u64>, Option<String>) {
    let mut split = v.splitn(2, '-');
    let nums = split
        .next()
        .unwrap_or("")
        .split('.')
        .map(|p| p.parse::<u64>().unwrap_or(0))
        .collect();
    let suffix = split.next().map(str::to_owned);
    (nums, suffix)
}

fn php_version_lt(a: &str, b: &str) -> bool {
    let (mut na, sa) = version_parts(a);
    let (mut nb, sb) = version_parts(b);
    let len = na.len().max(nb.len());
    na.resize(len, 0);
    nb.resize(len, 0);
    match na.cmp(&nb) {
        std::cmp::Ordering::Less => true,
        std::cmp::Ordering::Greater => false,
        std::cmp::Ordering::Equal => match (sa, sb) {
            (Some(_), None) => true,
            (None, Some(_)) => false,
            (Some(x), Some(y)) => x < y,
            (None, None) => false,
        },
    }
}

fn php_version_lte(a: &str, b: &str) -> bool {
    a == b || php_version_lt(a, b)
}

/// `wp-admin/includes/update-core.php::_upgrade_422_find_genericons_files_in_folder()`.
pub fn upgrade_422_find_genericons_files_in_folder(directory: &str) -> Vec<String> {
    let dir_slash = format!("{}/", directory.trim_end_matches('/'));
    let mut files = Vec::new();
    let example_path = format!("{dir_slash}example.html");
    if Path::new(&example_path).exists()
        && std::fs::read_to_string(&example_path)
            .is_ok_and(|c| c.contains("<title>Genericons</title>"))
    {
        files.push(example_path);
    }

    if let Ok(entries) = std::fs::read_dir(&dir_slash) {
        let mut subdirs: Vec<String> = entries
            .filter_map(Result::ok)
            .filter(|e| e.path().is_dir())
            .map(|e| e.path().to_string_lossy().into_owned())
            .filter(|p| !p.contains("node_modules"))
            .filter(|p| {
                Path::new(p)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| !n.starts_with('.'))
            })
            .collect();
        subdirs.sort();
        for sub in subdirs {
            files.extend(upgrade_422_find_genericons_files_in_folder(&sub));
        }
    }
    files
}

/// `wp-admin/includes/update-core.php::_upgrade_422_remove_genericons()`.
pub fn upgrade_422_remove_genericons(theme_dirs: &[String], plugin_dir: &str) -> usize {
    let mut affected = Vec::new();
    for td in theme_dirs {
        affected.extend(upgrade_422_find_genericons_files_in_folder(td));
    }
    affected.extend(upgrade_422_find_genericons_files_in_folder(plugin_dir));

    let mut removed = 0usize;
    for file in affected {
        if Path::new(&file).exists()
            && (std::fs::remove_file(&file).is_ok() || std::fs::write(&file, "").is_ok())
        {
            removed += 1;
        }
    }
    removed
}

/// `wp-admin/includes/update-core.php::_upgrade_440_force_deactivate_incompatible_plugins()`.
pub fn upgrade_440_force_deactivate_incompatible_plugins<C: UpgradeDbContext>(
    ctx: &mut C,
    wp_plugin_dir: &str,
    mu_plugin_dir: &str,
) -> Result<(), ModelError> {
    if ctx.upgrade_constant_defined("REST_API_VERSION") {
        let ver = ctx
            .upgrade_constant_str("REST_API_VERSION")
            .unwrap_or_default();
        if php_version_lte(&ver, "2.0-beta4") {
            deactivate_plugins(
                ctx,
                &["rest-api/plugin.php".to_owned()],
                wp_plugin_dir,
                mu_plugin_dir,
                true,
            )?;
        }
    }
    Ok(())
}

/// `wp-admin/includes/update-core.php::_upgrade_core_deactivate_incompatible_plugins()`.
pub fn upgrade_core_deactivate_incompatible_plugins<C: UpgradeDbContext>(
    ctx: &mut C,
    wp_plugin_dir: &str,
    mu_plugin_dir: &str,
) -> Result<(), ModelError> {
    if ctx.upgrade_constant_defined("GUTENBERG_VERSION") {
        let ver = ctx
            .upgrade_constant_str("GUTENBERG_VERSION")
            .unwrap_or_default();
        if php_version_lt(&ver, "17.6") {
            let mut g_entry = PhpArray::new();
            g_entry.insert(key("plugin_name"), str_val("Gutenberg"));
            g_entry.insert(key("version_deactivated"), str_val(&ver));
            g_entry.insert(key("version_compatible"), str_val("17.6"));

            let raw = wprs_options::get(
                ctx,
                "wp_force_deactivated_plugins",
                Some(Value::Array(PhpArray::new())),
            )?;
            let mut deactivated = match raw {
                Value::Array(a) => a,
                _ => PhpArray::new(),
            };
            deactivated.insert(key("gutenberg"), Value::Array(g_entry));
            wprs_options::update(
                ctx,
                "wp_force_deactivated_plugins",
                Value::Array(deactivated),
                &Value::Bool(false),
            )?;
            deactivate_plugins(
                ctx,
                &["gutenberg/gutenberg.php".to_owned()],
                wp_plugin_dir,
                mu_plugin_dir,
                true,
            )?;
        }
    }
    Ok(())
}

/// `wp-admin/includes/update-core.php` — applies `update_feedback` filter.
pub fn apply_update_feedback<C: UpgradeDbContext>(ctx: &mut C, feedback: &str) -> String {
    let val = apply_filters(ctx, "update_feedback", str_val(feedback), &[]);
    String::from_utf8_lossy(&val.to_string_bytes()).into_owned()
}

/// `wp-admin/includes/update-core.php` — dispatches `_core_updated_successfully`.
pub fn do_core_updated_successfully<C: UpgradeDbContext>(ctx: &mut C, wp_version: &str) {
    do_action(ctx, "_core_updated_successfully", &[str_val(wp_version)]);
}
