//! `wp-admin/includes/class-wp-site-health-auto-updates.php` — `WP_Site_Health_Auto_Updates`.
//!
//! Ported from pinned WordPress 7.1.4.

use crate::update::WP_VERSION;
use crate::upgrade_helpers::UpgradeDbContext;
use crate::wp_automatic_updater::WpAutomaticUpdater;
use std::path::Path;
use wprs_hooks::apply_filters;
use wprs_model::ModelError;
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn str_val(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn php_esc_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#039;")
}

fn php_var_export(v: &Value) -> String {
    match v {
        Value::Null => "NULL".to_owned(),
        Value::Bool(true) => "true".to_owned(),
        Value::Bool(false) => "false".to_owned(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => format!("{f}"),
        Value::String(b) => {
            let s = String::from_utf8_lossy(b);
            let escaped = s.replace('\\', "\\\\").replace('\'', "\\'");
            format!("'{escaped}'")
        }
        Value::Array(_) | Value::Object { .. } => "array ()".to_owned(),
    }
}

fn result_entry(description: &str, severity: &str) -> Value {
    let mut arr = PhpArray::new();
    arr.insert(key("description"), str_val(description));
    arr.insert(key("severity"), str_val(severity));
    Value::Array(arr)
}

fn php_dirname(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return "/".to_owned();
    }
    match trimmed.rfind(['/', '\\']) {
        None => ".".to_owned(),
        Some(0) => "/".to_owned(),
        Some(pos) => trimmed[..pos].to_owned(),
    }
}

/// Port of `WP_Site_Health_Auto_Updates`.
#[derive(Debug, Default)]
pub struct WpSiteHealthAutoUpdates;

impl WpSiteHealthAutoUpdates {
    /// `WP_Site_Health_Auto_Updates::__construct()`.
    pub fn new() -> Self {
        Self
    }

    /// `WP_Site_Health_Auto_Updates::run_tests()`.
    pub fn run_tests<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        abspath: &str,
        wp_version_check_attached: bool,
        fs_direct: bool,
        checksums: Option<&[String]>,
    ) -> Result<PhpArray, ModelError> {
        let raw_tests = [
            self.test_constants(
                ctx,
                "WP_AUTO_UPDATE_CORE",
                &[
                    Value::Bool(true),
                    str_val("beta"),
                    str_val("rc"),
                    str_val("development"),
                    str_val("branch-development"),
                    str_val("minor"),
                ],
            ),
            self.test_wp_version_check_attached(wp_version_check_attached),
            self.test_filters_automatic_updater_disabled(ctx),
            self.test_wp_automatic_updates_disabled(ctx),
            self.test_if_failed_update(ctx)?,
            self.test_vcs_abspath(ctx, abspath),
            self.test_check_wp_filesystem_method(fs_direct),
            self.test_all_files_writable(abspath, fs_direct, checksums),
            self.test_accepts_dev_updates(ctx, WP_VERSION),
            self.test_accepts_minor_updates(ctx),
        ];

        let mut out = PhpArray::new();
        for (idx, item) in raw_tests.into_iter().enumerate() {
            if !item.to_bool() {
                continue;
            }
            if let Value::Array(mut props) = item {
                let sev_empty = props.get(&key("severity")).is_none_or(|v| !v.to_bool());
                if sev_empty {
                    props.insert(key("severity"), str_val("warning"));
                }
                out.insert(
                    Key::Int(idx as i64),
                    Value::Object {
                        class: "stdClass".into(),
                        properties: props,
                    },
                );
            }
        }
        Ok(out)
    }

    /// `WP_Site_Health_Auto_Updates::test_constants()`.
    pub fn test_constants<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        constant: &str,
        acceptable_values: &[Value],
    ) -> Value {
        if !ctx.upgrade_constant_defined(constant) {
            return Value::Null;
        }
        let val = match ctx.upgrade_constant_str(constant) {
            Some(s) if s == "true" => Value::Bool(true),
            Some(s) if s == "false" => Value::Bool(false),
            Some(s) => str_val(&s),
            None => Value::Null,
        };
        let accepted = acceptable_values.iter().any(|a| a == &val);
        if !accepted {
            let exported = php_esc_html(&php_var_export(&val));
            return result_entry(
                &format!(
                    "The <code>{constant}</code> constant is defined as <code>{exported}</code>"
                ),
                "fail",
            );
        }
        Value::Null
    }

    /// `WP_Site_Health_Auto_Updates::test_wp_version_check_attached()`.
    pub fn test_wp_version_check_attached(&self, has_filter: bool) -> Value {
        if !has_filter {
            return result_entry(
                "A plugin has prevented updates by disabling <code>wp_version_check()</code>.",
                "fail",
            );
        }
        Value::Null
    }

    /// `WP_Site_Health_Auto_Updates::test_filters_automatic_updater_disabled()`.
    pub fn test_filters_automatic_updater_disabled<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
    ) -> Value {
        if apply_filters(ctx, "automatic_updater_disabled", Value::Bool(false), &[]).to_bool() {
            return result_entry(
                "The <code>automatic_updater_disabled</code> filter is enabled.",
                "fail",
            );
        }
        Value::Null
    }

    /// `WP_Site_Health_Auto_Updates::test_wp_automatic_updates_disabled()`.
    pub fn test_wp_automatic_updates_disabled<C: UpgradeDbContext>(&self, ctx: &mut C) -> Value {
        let auto_updates = WpAutomaticUpdater::new("");
        if !auto_updates.is_disabled(ctx) {
            return Value::Bool(false);
        }
        result_entry("All automatic updates are disabled.", "fail")
    }

    /// `WP_Site_Health_Auto_Updates::test_if_failed_update()`.
    pub fn test_if_failed_update<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
    ) -> Result<Value, ModelError> {
        let failed = wprs_options::get(ctx, "auto_core_update_failed", None)?;
        if !failed.to_bool() {
            return Ok(Value::Bool(false));
        }
        let Value::Array(arr) = failed else {
            return Ok(Value::Bool(false));
        };
        let error_code = arr
            .get(&key("error_code"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        let is_critical = arr.get(&key("critical")).is_some_and(Value::to_bool);
        if is_critical {
            let desc = format!(
                "A previous automatic background update ended with a critical failure, so updates are now disabled. You would have received an email because of this. When you've been able to update using the \"Update now\" button on Dashboard > Updates, this error will be cleared for future update attempts. The error code was <code>{error_code}</code>."
            );
            return Ok(result_entry(&desc, "warning"));
        }
        let has_retry = arr.get(&key("retry")).is_some_and(Value::to_bool);
        let mut desc = "A previous automatic background update could not occur.".to_owned();
        if !has_retry {
            desc.push_str(" You would have received an email because of this.");
        }
        desc.push_str(&format!(
            " Another attempt will be made with the next release. The error code was <code>{error_code}</code>."
        ));
        Ok(result_entry(&desc, "warning"))
    }

    /// `WP_Site_Health_Auto_Updates::test_vcs_abspath()`.
    pub fn test_vcs_abspath<C: UpgradeDbContext>(&self, ctx: &mut C, abspath: &str) -> Value {
        let vcs_dirs = [".svn", ".git", ".hg", ".bzr"];
        let mut check_dirs = Vec::new();
        let mut cur = abspath.to_owned();
        loop {
            if !check_dirs.contains(&cur) {
                check_dirs.push(cur.clone());
            }
            let parent = php_dirname(&cur);
            if parent == cur {
                break;
            }
            cur = parent;
        }

        let updater = WpAutomaticUpdater::new(abspath);
        let mut found: Option<(String, &str)> = None;
        'outer: for vcs_dir in vcs_dirs {
            for check_dir in &check_dirs {
                if !updater.is_allowed_dir(&str_val(check_dir)) {
                    continue;
                }
                let candidate = format!("{}/{}", check_dir.trim_end_matches(['/', '\\']), vcs_dir);
                if Path::new(&candidate).is_dir() {
                    found = Some((check_dir.clone(), vcs_dir));
                    break 'outer;
                }
            }
        }

        if let Some((check_dir, vcs_dir)) = found {
            let is_vcs = apply_filters(
                ctx,
                "automatic_updates_is_vcs_checkout",
                Value::Bool(true),
                &[str_val(abspath)],
            )
            .to_bool();
            if !is_vcs {
                return result_entry(
                    &format!(
                        "The folder <code>{check_dir}</code> was detected as being under version control (<code>{vcs_dir}</code>), but the <code>automatic_updates_is_vcs_checkout</code> filter is allowing updates."
                    ),
                    "info",
                );
            }
            return result_entry(
                &format!(
                    "The folder <code>{check_dir}</code> was detected as being under version control (<code>{vcs_dir}</code>)."
                ),
                "warning",
            );
        }

        result_entry("No version control systems were detected.", "pass")
    }

    /// `WP_Site_Health_Auto_Updates::test_check_wp_filesystem_method()`.
    pub fn test_check_wp_filesystem_method(&self, success: bool) -> Value {
        if !success {
            return result_entry(
                "Your installation of WordPress prompts for FTP credentials to perform updates. (Your site is performing updates over FTP due to file ownership. Talk to your hosting company.)",
                "fail",
            );
        }
        result_entry(
            "Your installation of WordPress does not require FTP credentials to perform updates.",
            "pass",
        )
    }

    /// `WP_Site_Health_Auto_Updates::test_all_files_writable()`.
    pub fn test_all_files_writable(
        &self,
        abspath: &str,
        fs_direct: bool,
        checksums: Option<&[String]>,
    ) -> Value {
        if !fs_direct {
            return Value::Bool(false);
        }
        let Some(files) = checksums else {
            return result_entry(
                &format!(
                    "Couldn't retrieve a list of the checksums for WordPress {WP_VERSION}. This could mean that connections are failing to WordPress.org."
                ),
                "warning",
            );
        };
        if files.is_empty() {
            return result_entry(
                &format!(
                    "Couldn't retrieve a list of the checksums for WordPress {WP_VERSION}. This could mean that connections are failing to WordPress.org."
                ),
                "warning",
            );
        }
        let mut unwritable = Vec::new();
        for file in files {
            if file.starts_with("wp-content") {
                continue;
            }
            let full = format!("{abspath}{file}");
            let p = Path::new(&full);
            if !p.exists() {
                continue;
            }
            let writable = std::fs::metadata(p).is_ok_and(|m| !m.permissions().readonly());
            if !writable {
                unwritable.push(file.clone());
            }
        }
        if !unwritable.is_empty() {
            if unwritable.len() > 20 {
                unwritable.truncate(20);
                unwritable.push("...".to_owned());
            }
            return result_entry(
                &format!(
                    "Some files are not writable by WordPress: <ul><li>{}</li></ul>",
                    unwritable.join("</li><li>")
                ),
                "fail",
            );
        }
        result_entry("All of your WordPress files are writable.", "pass")
    }

    /// `WP_Site_Health_Auto_Updates::test_accepts_dev_updates()`.
    pub fn test_accepts_dev_updates<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        wp_version: &str,
    ) -> Value {
        if !wp_version.contains('-') {
            return Value::Bool(false);
        }
        if ctx.upgrade_constant_defined("WP_AUTO_UPDATE_CORE") {
            let val = ctx
                .upgrade_constant_str("WP_AUTO_UPDATE_CORE")
                .unwrap_or_default();
            if val == "minor" || val == "false" {
                return result_entry(
                    "WordPress development updates are blocked by the <code>WP_AUTO_UPDATE_CORE</code> constant.",
                    "fail",
                );
            }
        }
        if !apply_filters(ctx, "allow_dev_auto_core_updates", str_val(wp_version), &[]).to_bool() {
            return result_entry(
                "WordPress development updates are blocked by the <code>allow_dev_auto_core_updates</code> filter.",
                "fail",
            );
        }
        Value::Null
    }

    /// `WP_Site_Health_Auto_Updates::test_accepts_minor_updates()`.
    pub fn test_accepts_minor_updates<C: UpgradeDbContext>(&self, ctx: &mut C) -> Value {
        if ctx.upgrade_constant_defined("WP_AUTO_UPDATE_CORE")
            && ctx.upgrade_constant_str("WP_AUTO_UPDATE_CORE").as_deref() == Some("false")
        {
            return result_entry(
                "WordPress security and maintenance releases are blocked by <code>define( 'WP_AUTO_UPDATE_CORE', false );</code>.",
                "fail",
            );
        }
        if !apply_filters(ctx, "allow_minor_auto_core_updates", Value::Bool(true), &[]).to_bool() {
            return result_entry(
                "WordPress security and maintenance releases are blocked by the <code>allow_minor_auto_core_updates</code> filter.",
                "fail",
            );
        }
        Value::Null
    }
}
