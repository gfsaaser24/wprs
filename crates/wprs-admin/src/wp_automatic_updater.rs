//! `wp-admin/includes/class-wp-automatic-updater.php` — `WP_Automatic_Updater`.
//!
//! Ported from pinned WordPress 7.1.4 (local directory/VCS checks, notification
//! decision & email builders, and hooks; external downloads/loopbacks are not
//! performed).

use crate::update::{
    WP_VERSION, get_plugin_updates, get_preferred_from_update_core, get_theme_updates,
};
use crate::upgrade_helpers::{__get_option, UpgradeDbContext};
use std::path::Path;
use wprs_formatting::strings::untrailingslashit;
use wprs_hooks::apply_filters;
use wprs_mail::MailContext;
use wprs_model::ModelError;
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn obj_props(val: &Value) -> Option<&PhpArray> {
    match val {
        Value::Object { properties, .. } => Some(properties),
        Value::Array(arr) => match arr.get(&key("__php_properties")) {
            Some(Value::Array(props)) => Some(props),
            _ => Some(arr),
        },
        _ => None,
    }
}

fn prop_str(val: &Value, name: &str) -> String {
    obj_props(val)
        .and_then(|p| p.get(&key(name)))
        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
        .unwrap_or_default()
}

fn prop_bool(val: &Value, name: &str) -> bool {
    obj_props(val)
        .and_then(|p| p.get(&key(name)))
        .is_some_and(Value::to_bool)
}

fn version_cmp_au(a: &str, b: &str) -> std::cmp::Ordering {
    let parse = |s: &str| -> Vec<u64> {
        s.split('.')
            .map(|p| {
                p.chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse::<u64>()
                    .unwrap_or(0)
            })
            .collect()
    };
    let va = parse(a);
    let vb = parse(b);
    let len = va.len().max(vb.len());
    for i in 0..len {
        let pa = va.get(i).copied().unwrap_or(0);
        let pb = vb.get(i).copied().unwrap_or(0);
        if pa != pb {
            return pa.cmp(&pb);
        }
    }
    std::cmp::Ordering::Equal
}

fn wp_specialchars_decode_quotes(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&#039;", "'")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn wp_specialchars_decode_default(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn home_url_str<C: UpgradeDbContext>(ctx: &mut C, path: &str) -> Result<String, ModelError> {
    let home = __get_option(ctx, "home")?;
    let base = String::from_utf8_lossy(&home.to_string_bytes()).into_owned();
    let trimmed = base.trim_end_matches('/');
    if path.is_empty() {
        Ok(trimmed.to_owned())
    } else if path.starts_with('/') {
        Ok(format!("{trimmed}{path}"))
    } else {
        Ok(format!("{trimmed}/{path}"))
    }
}

fn admin_url_str<C: UpgradeDbContext>(ctx: &mut C, path: &str) -> Result<String, ModelError> {
    let siteurl = __get_option(ctx, "siteurl")?;
    let base = String::from_utf8_lossy(&siteurl.to_string_bytes()).into_owned();
    let trimmed = base.trim_end_matches('/');
    Ok(format!("{trimmed}/wp-admin/{path}"))
}

fn version_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let parse = |s: &str| -> Vec<u64> {
        s.split('.')
            .map(|p| {
                p.chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse::<u64>()
                    .unwrap_or(0)
            })
            .collect()
    };
    let va = parse(a);
    let vb = parse(b);
    let len = va.len().max(vb.len());
    for i in 0..len {
        let pa = va.get(i).copied().unwrap_or(0);
        let pb = vb.get(i).copied().unwrap_or(0);
        if pa != pb {
            return pa.cmp(&pb);
        }
    }
    std::cmp::Ordering::Equal
}

/// Represents a `WP_Error` passed to `after_core_update`, `send_email`, or `send_debug_email`.
#[derive(Clone, Debug, Default)]
pub struct UpdateError {
    pub code: String,
    pub message: String,
    pub data: Vec<String>,
}

/// Result entry inside `WP_Automatic_Updater::$update_results`.
#[derive(Clone, Debug)]
pub struct UpdateResultEntry {
    pub name: String,
    pub messages: Vec<String>,
    pub item: Value,
    pub result_ok: bool,
    pub error: Option<UpdateError>,
}

/// Port of `WP_Automatic_Updater` (`wp-admin/includes/class-wp-automatic-updater.php`).
#[derive(Clone, Debug, Default)]
pub struct WpAutomaticUpdater {
    pub abspath: String,
    pub open_basedir: String,
    pub update_results_core: Vec<UpdateResultEntry>,
    pub update_results_plugin: Vec<UpdateResultEntry>,
    pub update_results_theme: Vec<UpdateResultEntry>,
    pub update_results_translation: Vec<UpdateResultEntry>,
}

impl WpAutomaticUpdater {
    pub fn new(abspath: impl Into<String>) -> Self {
        Self {
            abspath: abspath.into(),
            ..Self::default()
        }
    }

    /// `WP_Automatic_Updater::is_disabled()`.
    pub fn is_disabled<C: UpgradeDbContext>(&self, ctx: &mut C) -> bool {
        crate::update::automatic_updater_is_disabled(ctx)
    }

    /// `WP_Automatic_Updater::is_allowed_dir()`.
    pub fn is_allowed_dir(&self, dir: &Value) -> bool {
        let Value::String(bytes) = dir else {
            return false;
        };
        let s = String::from_utf8_lossy(bytes);
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return false;
        }
        if self.open_basedir.is_empty() {
            return true;
        }
        for basedir in self.open_basedir.split(':') {
            let b = basedir.trim();
            if !b.is_empty() && trimmed.starts_with(b) {
                return true;
            }
        }
        false
    }

    /// `WP_Automatic_Updater::is_vcs_checkout()`.
    pub fn is_vcs_checkout<C: UpgradeDbContext>(&self, ctx: &mut C, context: &str) -> bool {
        let ctx_untrailed =
            String::from_utf8_lossy(&untrailingslashit(context.as_bytes())).into_owned();
        let mut context_dirs = vec![ctx_untrailed];
        if !self.abspath.is_empty() && self.abspath != context {
            let abs_untrailed =
                String::from_utf8_lossy(&untrailingslashit(self.abspath.as_bytes())).into_owned();
            context_dirs.push(abs_untrailed);
        }

        let mut check_dirs: Vec<String> = Vec::new();
        for dir in context_dirs {
            let mut cur = dir;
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
        }

        const VCS_DIRS: &[&str] = &[".svn", ".git", ".hg", ".bzr"];
        let mut checkout = false;
        'outer: for vcs in VCS_DIRS {
            for check_dir in &check_dirs {
                if !self.is_allowed_dir(&Value::String(check_dir.as_bytes().to_vec())) {
                    continue;
                }
                let base = check_dir.trim_end_matches(['/', '\\']);
                let candidate = format!("{base}/{vcs}");
                if Path::new(&candidate).is_dir() {
                    checkout = true;
                    break 'outer;
                }
            }
        }

        apply_filters(
            ctx,
            "automatic_updates_is_vcs_checkout",
            Value::Bool(checkout),
            &[Value::String(context.as_bytes().to_vec())],
        )
        .to_bool()
    }

    /// `WP_Automatic_Updater::has_fatal_error()` (returns false when `.maintenance` is absent).
    pub fn has_fatal_error(&self) -> bool {
        let maintenance = Path::new(&self.abspath).join(".maintenance");
        maintenance.exists()
    }

    /// `WP_Automatic_Updater::has_fatal_error()` loopback SSL verify filter (`https_local_ssl_verify`).
    pub fn check_local_ssl_verify<C: UpgradeDbContext>(&self, ctx: &mut C, url: &str) -> bool {
        apply_filters(
            ctx,
            "https_local_ssl_verify",
            Value::Bool(false),
            &[Value::String(url.as_bytes().to_vec())],
        )
        .to_bool()
    }

    /// `WP_Automatic_Updater::should_update()`.
    pub fn should_update<C: UpgradeDbContext + MailContext>(
        &self,
        ctx: &mut C,
        kind: &str,
        item: &Value,
        context: &str,
    ) -> Result<bool, ModelError> {
        if self.is_disabled(ctx) {
            return Ok(false);
        }

        if self.is_vcs_checkout(ctx, context) {
            if kind == "core" {
                let _ = self.send_core_update_notification_email(ctx, item)?;
            }
            return Ok(false);
        }

        let mut update = match kind {
            "core" => {
                let offered = prop_str(item, "current");
                crate::wp_upgrader::CoreUpgrader::should_update_to_version(ctx, &offered)?
            }
            "plugin" | "theme" => {
                let mut u = prop_bool(item, "autoupdate");
                if !u && crate::update::wp_is_auto_update_enabled_for_type(ctx, kind) {
                    let opt_name = format!("auto_update_{kind}s");
                    let list =
                        wprs_options::get(ctx, &opt_name, Some(Value::Array(PhpArray::new())))?;
                    let item_key = prop_str(item, kind);
                    if let Value::Array(arr) = list {
                        u = arr
                            .iter()
                            .any(|(_, v)| v.to_string_bytes() == item_key.as_bytes());
                    }
                }
                u
            }
            _ => prop_bool(item, "autoupdate"),
        };

        if prop_bool(item, "disable_autoupdate") {
            update = false;
        }

        update = apply_filters(
            ctx,
            &format!("auto_update_{kind}"),
            Value::Bool(update),
            std::slice::from_ref(item),
        )
        .to_bool();

        if !update {
            if kind == "core" {
                let _ = self.send_core_update_notification_email(ctx, item)?;
            }
            return Ok(false);
        }

        if kind == "core" {
            let req_php = prop_str(item, "php_version");
            if !req_php.is_empty() && version_cmp_au("8.3.0", &req_php) == std::cmp::Ordering::Less
            {
                return Ok(false);
            }
            let req_mysql = prop_str(item, "mysql_version");
            if !req_mysql.is_empty() {
                let rows = ctx.upgrade_query_rows("SELECT VERSION()")?;
                let db_ver = rows
                    .first()
                    .and_then(|r| r.first())
                    .and_then(|(_, v)| v.as_deref())
                    .map(|b| String::from_utf8_lossy(b).into_owned())
                    .unwrap_or_default();
                let clean_db = db_ver.split('-').next().unwrap_or(&db_ver);
                if version_cmp_au(clean_db, &req_mysql) == std::cmp::Ordering::Less {
                    return Ok(false);
                }
            }
        }

        if matches!(kind, "plugin" | "theme") {
            let req_php = prop_str(item, "requires_php");
            if !req_php.is_empty() && version_cmp_au("8.3.0", &req_php) == std::cmp::Ordering::Less
            {
                return Ok(false);
            }
        }

        Ok(true)
    }

    /// `WP_Automatic_Updater::update()` (checks `should_update`; refuses offline execution).
    pub fn update<C: UpgradeDbContext + MailContext>(
        &mut self,
        ctx: &mut C,
        kind: &str,
        item: &Value,
    ) -> Result<Value, ModelError> {
        let context = self.abspath.clone();
        if !self.should_update(ctx, kind, item, &context)? {
            return Ok(Value::Bool(false));
        }
        wprs_hooks::do_action(
            ctx,
            "pre_auto_update",
            &[
                Value::String(kind.as_bytes().to_vec()),
                item.clone(),
                Value::String(context.into_bytes()),
            ],
        );
        Err(ModelError::Unsupported(
            "remote WP_Automatic_Updater::update is disabled offline",
        ))
    }

    /// `WP_Automatic_Updater::run()` (disabled, lock, debug email, and completion hooks).
    pub fn run<C: UpgradeDbContext + MailContext>(
        &mut self,
        ctx: &mut C,
    ) -> Result<bool, ModelError> {
        if self.is_disabled(ctx) {
            return Ok(false);
        }
        if !crate::wp_upgrader::WpUpgrader::create_lock(ctx, "auto_updater", None)? {
            return Ok(false);
        }

        let has_results = !self.update_results_core.is_empty()
            || !self.update_results_plugin.is_empty()
            || !self.update_results_theme.is_empty()
            || !self.update_results_translation.is_empty();
        if has_results {
            let development_version = WP_VERSION.contains('-');
            if apply_filters(
                ctx,
                "automatic_updates_send_debug_email",
                Value::Bool(development_version),
                &[],
            )
            .to_bool()
            {
                self.send_debug_email(ctx)?;
            }
            if let Some(core_res) = self.update_results_core.first() {
                self.after_core_update(ctx, &core_res.item, core_res.error.as_ref())?;
            } else if !self.update_results_plugin.is_empty()
                || !self.update_results_theme.is_empty()
            {
                self.after_plugin_theme_update(ctx)?;
            }
            wprs_hooks::do_action(
                ctx,
                "automatic_updates_complete",
                &[Value::Array(PhpArray::new())],
            );
        }

        let _ = crate::wp_upgrader::WpUpgrader::release_lock(ctx, "auto_updater")?;
        Ok(true)
    }

    /// `WP_Automatic_Updater::send_core_update_notification_email()`.
    pub fn send_core_update_notification_email<C: UpgradeDbContext + MailContext>(
        &self,
        ctx: &mut C,
        item: &Value,
    ) -> Result<bool, ModelError> {
        let admin_email = String::from_utf8_lossy(
            &wprs_options::get(ctx, "admin_email", None)?.to_string_bytes(),
        )
        .into_owned();
        let current = prop_str(item, "current");

        if let Value::Array(notified) = wprs_options::get(ctx, "auto_core_update_notified", None)? {
            let n_email = notified
                .get(&key("email"))
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_default();
            let n_ver = notified
                .get(&key("version"))
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_default();
            if n_email == admin_email && n_ver == current {
                return Ok(false);
            }
        }

        let notify = obj_props(item)
            .and_then(|p| p.get(&key("notify_email")))
            .is_some_and(Value::to_bool);
        let should_notify = apply_filters(
            ctx,
            "send_core_update_notification_email",
            Value::Bool(notify),
            std::slice::from_ref(item),
        )
        .to_bool();
        if !should_notify {
            return Ok(false);
        }

        self.send_email(ctx, "manual", item, None)?;
        Ok(true)
    }

    /// `WP_Automatic_Updater::after_core_update()`.
    pub fn after_core_update<C: UpgradeDbContext + MailContext>(
        &self,
        ctx: &mut C,
        core_update: &Value,
        error: Option<&UpdateError>,
    ) -> Result<(), ModelError> {
        let Some(err) = error else {
            self.send_email(ctx, "success", core_update, None)?;
            return Ok(());
        };

        let error_code = err.code.as_str();
        let critical = error_code == "disk_full"
            || error_code.contains("__copy_dir")
            || error_code.contains("do_rollback");

        let current = prop_str(core_update, "current");
        let now = ctx.unix_time().unwrap_or(0);

        if critical {
            let mut critical_data = PhpArray::new();
            critical_data.insert(key("attempted"), Value::String(current.into_bytes()));
            critical_data.insert(
                key("current"),
                Value::String(WP_VERSION.as_bytes().to_vec()),
            );
            critical_data.insert(
                key("error_code"),
                Value::String(error_code.as_bytes().to_vec()),
            );
            critical_data.insert(key("error_data"), Value::String(Vec::new()));
            critical_data.insert(key("timestamp"), Value::Int(now));
            critical_data.insert(key("critical"), Value::Bool(true));
            wprs_options::update(
                ctx,
                "auto_core_update_failed",
                Value::Array(critical_data),
                &Value::Null,
            )?;
            self.send_email(ctx, "critical", core_update, Some(err))?;
            return Ok(());
        }

        let mut send = true;
        let transient_failures = [
            "incompatible_archive",
            "download_failed",
            "insane_distro",
            "locked",
        ];
        let is_transient = transient_failures.contains(&error_code);
        let prev_failed = wprs_options::get(ctx, "auto_core_update_failed", None)?;
        if is_transient && !prev_failed.to_bool() {
            send = false;
        }

        let admin_email = String::from_utf8_lossy(
            &wprs_options::get(ctx, "admin_email", None)?.to_string_bytes(),
        )
        .into_owned();
        if let Value::Array(notified) = wprs_options::get(ctx, "auto_core_update_notified", None)? {
            let n_type = notified
                .get(&key("type"))
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_default();
            let n_email = notified
                .get(&key("email"))
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_default();
            let n_ver = notified
                .get(&key("version"))
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_default();
            if n_type == "fail" && n_email == admin_email && n_ver == current {
                send = false;
            }
        }

        let mut failed_data = PhpArray::new();
        failed_data.insert(key("attempted"), Value::String(current.into_bytes()));
        failed_data.insert(
            key("current"),
            Value::String(WP_VERSION.as_bytes().to_vec()),
        );
        failed_data.insert(
            key("error_code"),
            Value::String(error_code.as_bytes().to_vec()),
        );
        failed_data.insert(key("error_data"), Value::String(Vec::new()));
        failed_data.insert(key("timestamp"), Value::Int(now));
        failed_data.insert(key("retry"), Value::Bool(is_transient));
        wprs_options::update(
            ctx,
            "auto_core_update_failed",
            Value::Array(failed_data),
            &Value::Null,
        )?;

        if send {
            self.send_email(ctx, "fail", core_update, Some(err))?;
        }
        Ok(())
    }

    /// `WP_Automatic_Updater::send_email()`.
    pub fn send_email<C: UpgradeDbContext + MailContext>(
        &self,
        ctx: &mut C,
        email_type: &str,
        core_update: &Value,
        error: Option<&UpdateError>,
    ) -> Result<(), ModelError> {
        let admin_email = String::from_utf8_lossy(
            &wprs_options::get(ctx, "admin_email", None)?.to_string_bytes(),
        )
        .into_owned();
        let cu_current = prop_str(core_update, "current");
        let cu_version = prop_str(core_update, "version");
        let now = ctx.unix_time().unwrap_or(0);

        let mut notified = PhpArray::new();
        notified.insert(key("type"), Value::String(email_type.as_bytes().to_vec()));
        notified.insert(key("email"), Value::String(admin_email.as_bytes().to_vec()));
        notified.insert(
            key("version"),
            Value::String(cu_current.as_bytes().to_vec()),
        );
        notified.insert(key("timestamp"), Value::Int(now));
        wprs_options::update(
            ctx,
            "auto_core_update_notified",
            Value::Array(notified),
            &Value::Null,
        )?;

        let pref = get_preferred_from_update_core(ctx)?;
        let next_update = if pref == Value::Bool(false) {
            core_update.clone()
        } else {
            pref
        };
        let next_response = prop_str(&next_update, "response");
        let next_version = prop_str(&next_update, "version");
        let next_current = prop_str(&next_update, "current");

        let newer_version_available = next_response == "upgrade"
            && version_cmp(&next_version, &cu_version) == std::cmp::Ordering::Greater;

        let result_val = match error {
            Some(e) => {
                let mut ep = PhpArray::new();
                ep.insert(key("code"), Value::String(e.code.as_bytes().to_vec()));
                Value::Object {
                    class: "WP_Error".into(),
                    properties: ep,
                }
            }
            None => Value::Null,
        };

        if email_type != "manual" {
            let should_send = apply_filters(
                ctx,
                "auto_core_update_send_email",
                Value::Bool(true),
                &[
                    Value::String(email_type.as_bytes().to_vec()),
                    core_update.clone(),
                    result_val.clone(),
                ],
            )
            .to_bool();
            if !should_send {
                return Ok(());
            }
        }

        let blogname =
            String::from_utf8_lossy(&wprs_options::get(ctx, "blogname", None)?.to_string_bytes())
                .into_owned();
        let decoded_blogname = wp_specialchars_decode_quotes(&blogname);
        let version_for_subject = if email_type == "success" {
            cu_current.as_str()
        } else {
            next_current.as_str()
        };

        let subject = match email_type {
            "success" => format!(
                "[{decoded_blogname}] Your site has updated to WordPress {version_for_subject}"
            ),
            "fail" | "manual" => format!(
                "[{decoded_blogname}] WordPress {version_for_subject} is available. Please update!"
            ),
            "critical" => {
                format!("[{decoded_blogname}] URGENT: Your site may be down due to a failed update")
            }
            _ => return Ok(()),
        };

        let home = home_url_str(ctx, "")?;
        let update_core_url = admin_url_str(ctx, "update-core.php")?;
        let about_url = admin_url_str(ctx, "about.php")?;
        let mut body = String::new();

        match email_type {
            "success" => {
                body.push_str(&format!(
                    "Howdy! Your site at {home} has been updated automatically to WordPress {cu_current}.\n\n"
                ));
                if !newer_version_available {
                    body.push_str("No further action is needed on your part. ");
                }
                let about_version = cu_current.split('-').next().unwrap_or(&cu_current);
                body.push_str(&format!(
                    "For more on version {about_version}, see the About WordPress screen:\n{about_url}"
                ));
                if newer_version_available {
                    body.push_str(&format!(
                        "\n\nWordPress {next_current} is also now available. Updating is easy and only takes a few moments:\n{update_core_url}"
                    ));
                }
            }
            "fail" | "manual" => {
                body.push_str(&format!(
                    "Please update your site at {home} to WordPress {next_current}.\n\n"
                ));
                if email_type == "fail" && !newer_version_available {
                    body.push_str(
                        "An attempt was made, but your site could not be updated automatically. ",
                    );
                }
                body.push_str(&format!(
                    "Updating is easy and only takes a few moments:\n{update_core_url}"
                ));
            }
            "critical" => {
                if newer_version_available {
                    body.push_str(&format!(
                        "Your site at {home} experienced a critical failure while trying to update WordPress to version {cu_current}."
                    ));
                } else {
                    body.push_str(&format!(
                        "Your site at {home} experienced a critical failure while trying to update to the latest version of WordPress, {cu_current}."
                    ));
                }
                body.push_str("\n\nThis means your site may be offline or broken. Don't panic; this can be fixed.");
                body.push_str(&format!(
                    "\n\nPlease check out your site now. It's possible that everything is working. If it says you need to update, you should do so:\n{update_core_url}"
                ));
            }
            _ => return Ok(()),
        }

        let support_email = prop_str(core_update, "support_email");
        let critical_support = email_type == "critical" && !support_email.is_empty();
        if critical_support {
            body.push_str(&format!(
                "\n\nThe WordPress team is willing to help you. Forward this email to {support_email} and the team will work with you to make sure your site is working."
            ));
        } else {
            body.push_str("\n\nIf you experience any issues or need support, the volunteers in the WordPress.org support forums may be able to help.\nhttps://wordpress.org/support/forums/");
        }

        if email_type != "success" || newer_version_available {
            body.push_str("\n\nKeeping your site updated is important for security. It also makes the internet a safer place for you and your readers.");
        }
        if critical_support {
            body.push_str(" Reach out to WordPress Core developers to ensure you'll never have this problem again.");
        }

        if email_type == "success" && !newer_version_available {
            let has_plugin = !get_plugin_updates(ctx, &PhpArray::new())?.is_empty();
            let has_theme = !get_theme_updates(ctx)?.is_empty();
            if has_plugin || has_theme {
                let net_admin = admin_url_str(ctx, "")?;
                body.push_str(&format!(
                    "\n\nYou also have some plugins or themes with updates available. Update them now:\n{net_admin}"
                ));
            }
        }

        body.push_str("\n\nThe WordPress Team\n");

        if email_type == "critical"
            && let Some(err) = error
        {
            body.push_str(&format!(
                "\n***\n\nYour site was running version {WP_VERSION}. Some data that describes the error your site encountered has been put together. Your hosting company, support forum volunteers, or a friendly developer may be able to use this information to help you:"
            ));
            body.push_str(&format!("\n\nError code: {}", err.code));
            if err.code != "rollback_was_required" {
                if !err.message.is_empty() {
                    body.push('\n');
                    body.push_str(&err.message);
                }
                if !err.data.is_empty() {
                    body.push('\n');
                    body.push_str(&err.data.join(", "));
                }
            }
            body.push('\n');
        }

        let mut email = PhpArray::new();
        email.insert(key("to"), Value::String(admin_email.into_bytes()));
        email.insert(key("subject"), Value::String(subject.into_bytes()));
        email.insert(key("body"), Value::String(body.into_bytes()));
        email.insert(key("headers"), Value::String(Vec::new()));

        let filtered = apply_filters(
            ctx,
            "auto_core_update_email",
            Value::Array(email),
            &[
                Value::String(email_type.as_bytes().to_vec()),
                core_update.clone(),
                result_val,
            ],
        );
        self.dispatch_wp_mail(ctx, filtered)?;
        Ok(())
    }

    /// `WP_Automatic_Updater::after_plugin_theme_update()`.
    pub fn after_plugin_theme_update<C: UpgradeDbContext + MailContext>(
        &self,
        ctx: &mut C,
    ) -> Result<(), ModelError> {
        let mut succ_plugins: Vec<UpdateResultEntry> = Vec::new();
        let mut fail_plugins: Vec<UpdateResultEntry> = Vec::new();
        let mut succ_themes: Vec<UpdateResultEntry> = Vec::new();
        let mut fail_themes: Vec<UpdateResultEntry> = Vec::new();

        if !self.update_results_plugin.is_empty() {
            let enabled = apply_filters(
                ctx,
                "auto_plugin_update_send_email",
                Value::Bool(true),
                &[Value::Array(PhpArray::new())],
            )
            .to_bool();
            if enabled {
                for entry in &self.update_results_plugin {
                    if entry.result_ok && entry.error.is_none() {
                        succ_plugins.push(entry.clone());
                    } else {
                        fail_plugins.push(entry.clone());
                    }
                }
            }
        }

        if !self.update_results_theme.is_empty() {
            let enabled = apply_filters(
                ctx,
                "auto_theme_update_send_email",
                Value::Bool(true),
                &[Value::Array(PhpArray::new())],
            )
            .to_bool();
            if enabled {
                for entry in &self.update_results_theme {
                    if entry.result_ok && entry.error.is_none() {
                        succ_themes.push(entry.clone());
                    } else {
                        fail_themes.push(entry.clone());
                    }
                }
            }
        }

        let has_succ = !succ_plugins.is_empty() || !succ_themes.is_empty();
        let has_fail = !fail_plugins.is_empty() || !fail_themes.is_empty();
        if !has_succ && !has_fail {
            return Ok(());
        }

        let kind = if !has_fail {
            "success"
        } else if !has_succ {
            "fail"
        } else {
            "mixed"
        };
        self.send_plugin_theme_email(
            ctx,
            kind,
            &succ_plugins,
            &succ_themes,
            &fail_plugins,
            &fail_themes,
        )
    }

    /// `WP_Automatic_Updater::send_plugin_theme_email()`.
    pub fn send_plugin_theme_email<C: UpgradeDbContext + MailContext>(
        &self,
        ctx: &mut C,
        email_type: &str,
        succ_plugins: &[UpdateResultEntry],
        succ_themes: &[UpdateResultEntry],
        fail_plugins: &[UpdateResultEntry],
        fail_themes: &[UpdateResultEntry],
    ) -> Result<(), ModelError> {
        let sp = !succ_plugins.is_empty();
        let st = !succ_themes.is_empty();
        let fp = !fail_plugins.is_empty();
        let ft = !fail_themes.is_empty();
        if !sp && !st && !fp && !ft {
            return Ok(());
        }

        let mut past_failure_emails = match wprs_options::get(
            ctx,
            "auto_plugin_theme_update_emails",
            Some(Value::Array(PhpArray::new())),
        )? {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        };

        if email_type == "fail" {
            let mut unique_failures = false;
            for (kind, list) in [("plugin", fail_plugins), ("theme", fail_themes)] {
                for entry in list {
                    let id = prop_str(&entry.item, kind);
                    let new_ver = prop_str(&entry.item, "new_version");
                    match past_failure_emails.get(&key(&id)) {
                        None => unique_failures = true,
                        Some(prev) => {
                            let prev_s =
                                String::from_utf8_lossy(&prev.to_string_bytes()).into_owned();
                            if version_cmp(&prev_s, &new_ver) == std::cmp::Ordering::Less {
                                unique_failures = true;
                            }
                        }
                    }
                }
            }
            if !unique_failures {
                return Ok(());
            }
        }

        let home = home_url_str(ctx, "")?;
        let mut body: Vec<String> = Vec::new();
        let subject_tpl = match email_type {
            "success" => {
                if sp && st {
                    body.push(format!(
                        "Howdy! Some plugins and themes have automatically updated to their latest versions on your site at {home}. No further action is needed on your part."
                    ));
                    "[%s] Some plugins and themes have automatically updated"
                } else if sp {
                    body.push(format!(
                        "Howdy! Some plugins have automatically updated to their latest versions on your site at {home}. No further action is needed on your part."
                    ));
                    "[%s] Some plugins were automatically updated"
                } else {
                    body.push(format!(
                        "Howdy! Some themes have automatically updated to their latest versions on your site at {home}. No further action is needed on your part."
                    ));
                    "[%s] Some themes were automatically updated"
                }
            }
            "fail" | "mixed" => {
                if fp && ft {
                    body.push(format!(
                        "Howdy! Plugins and themes failed to update on your site at {home}."
                    ));
                    "[%s] Some plugins and themes have failed to update"
                } else if fp {
                    body.push(format!(
                        "Howdy! Plugins failed to update on your site at {home}."
                    ));
                    "[%s] Some plugins have failed to update"
                } else {
                    body.push(format!(
                        "Howdy! Themes failed to update on your site at {home}."
                    ));
                    "[%s] Some themes have failed to update"
                }
            }
            _ => return Ok(()),
        };

        if matches!(email_type, "fail" | "mixed") {
            body.push("\n".into());
            body.push("Please check your site now. It\u{2019}s possible that everything is working. If there are updates available, you should update.".into());
            body.push("\n".into());

            if fp {
                body.push("The following plugins failed to update. If there was a fatal error in the update, the previously installed version has been restored.".into());
                for item in fail_plugins {
                    let item_url_raw = prop_str(&item.item, "url");
                    let item_url = if item_url_raw.is_empty() {
                        String::new()
                    } else {
                        format!(" : {item_url_raw}")
                    };
                    let cur_v = prop_str(&item.item, "current_version");
                    let new_v = prop_str(&item.item, "new_version");
                    let line = if !cur_v.is_empty() && cur_v != "0" {
                        format!(
                            "- {} (from version {cur_v} to {new_v}){item_url}",
                            item.name
                        )
                    } else {
                        format!("- {} version {new_v}{item_url}", item.name)
                    };
                    body.push(line);
                    let id = prop_str(&item.item, "plugin");
                    past_failure_emails.insert(key(&id), Value::String(new_v.into_bytes()));
                }
                body.push("\n".into());
            }

            if ft {
                body.push("These themes failed to update:".into());
                for item in fail_themes {
                    let cur_v = prop_str(&item.item, "current_version");
                    let new_v = prop_str(&item.item, "new_version");
                    let line = if !cur_v.is_empty() && cur_v != "0" {
                        format!("- {} (from version {cur_v} to {new_v})", item.name)
                    } else {
                        format!("- {} version {new_v}", item.name)
                    };
                    body.push(line);
                    let id = prop_str(&item.item, "theme");
                    past_failure_emails.insert(key(&id), Value::String(new_v.into_bytes()));
                }
                body.push("\n".into());
            }
        }

        if matches!(email_type, "success" | "mixed") {
            body.push("\n".into());
            if sp {
                body.push("These plugins are now up to date:".into());
                for item in succ_plugins {
                    let item_url_raw = prop_str(&item.item, "url");
                    let item_url = if item_url_raw.is_empty() {
                        String::new()
                    } else {
                        format!(" : {item_url_raw}")
                    };
                    let cur_v = prop_str(&item.item, "current_version");
                    let new_v = prop_str(&item.item, "new_version");
                    let line = if !cur_v.is_empty() && cur_v != "0" {
                        format!(
                            "- {} (from version {cur_v} to {new_v}){item_url}",
                            item.name
                        )
                    } else {
                        format!("- {} version {new_v}{item_url}", item.name)
                    };
                    body.push(line);
                    let id = prop_str(&item.item, "plugin");
                    past_failure_emails.remove(&key(&id));
                }
                body.push("\n".into());
            }

            if st {
                body.push("These themes are now up to date:".into());
                for item in succ_themes {
                    let cur_v = prop_str(&item.item, "current_version");
                    let new_v = prop_str(&item.item, "new_version");
                    let line = if !cur_v.is_empty() && cur_v != "0" {
                        format!("- {} (from version {cur_v} to {new_v})", item.name)
                    } else {
                        format!("- {} version {new_v}", item.name)
                    };
                    body.push(line);
                    let id = prop_str(&item.item, "theme");
                    past_failure_emails.remove(&key(&id));
                }
                body.push("\n".into());
            }
        }

        if fp {
            let url = admin_url_str(ctx, "plugins.php")?;
            body.push(format!(
                "To manage plugins on your site, visit the Plugins page: {url}"
            ));
            body.push("\n".into());
        }
        if ft {
            let url = admin_url_str(ctx, "themes.php")?;
            body.push(format!(
                "To manage themes on your site, visit the Themes page: {url}"
            ));
            body.push("\n".into());
        }

        body.push("If you experience any issues or need support, the volunteers in the WordPress.org support forums may be able to help.".into());
        body.push("https://wordpress.org/support/forums/".into());
        body.push("\nThe WordPress Team".into());

        let blogname =
            String::from_utf8_lossy(&wprs_options::get(ctx, "blogname", None)?.to_string_bytes())
                .into_owned();
        let site_title = if !blogname.is_empty() {
            wp_specialchars_decode_quotes(&blogname)
        } else {
            extract_host(&home)
        };

        let admin_email = String::from_utf8_lossy(
            &wprs_options::get(ctx, "admin_email", None)?.to_string_bytes(),
        )
        .into_owned();
        let subject = subject_tpl.replacen("%s", &site_title, 1);
        let body_joined = body.join("\n");

        let mut email = PhpArray::new();
        email.insert(key("to"), Value::String(admin_email.into_bytes()));
        email.insert(key("subject"), Value::String(subject.into_bytes()));
        email.insert(key("body"), Value::String(body_joined.into_bytes()));
        email.insert(key("headers"), Value::String(Vec::new()));

        let filtered = apply_filters(
            ctx,
            "auto_plugin_theme_update_email",
            Value::Array(email),
            &[
                Value::String(email_type.as_bytes().to_vec()),
                Value::Array(PhpArray::new()),
                Value::Array(PhpArray::new()),
            ],
        );
        let sent = self.dispatch_wp_mail(ctx, filtered)?;
        if sent {
            wprs_options::update(
                ctx,
                "auto_plugin_theme_update_emails",
                Value::Array(past_failure_emails),
                &Value::Null,
            )?;
        }
        Ok(())
    }

    /// `WP_Automatic_Updater::send_debug_email()`.
    pub fn send_debug_email<C: UpgradeDbContext + MailContext>(
        &self,
        ctx: &mut C,
    ) -> Result<(), ModelError> {
        let mut body: Vec<String> = Vec::new();
        let mut failures: i64 = 0;

        let net_home = home_url_str(ctx, "/")?;
        body.push(format!("WordPress site: {net_home}"));

        if let Some(core_res) = self.update_results_core.first() {
            if core_res.result_ok && core_res.error.is_none() {
                body.push(format!(
                    "SUCCESS: WordPress was successfully updated to {}",
                    core_res.name
                ));
            } else {
                body.push(format!(
                    "FAILED: WordPress failed to update to {}",
                    core_res.name
                ));
                failures += 1;
            }
            body.push(String::new());
        }

        let groups: [(&str, &str, &str, &[UpdateResultEntry]); 3] = [
            (
                "plugin",
                "The following plugins were successfully updated:",
                "The following plugins failed to update:",
                &self.update_results_plugin,
            ),
            (
                "theme",
                "The following themes were successfully updated:",
                "The following themes failed to update:",
                &self.update_results_theme,
            ),
            (
                "translation",
                "The following translations were successfully updated:",
                "The following translations failed to update:",
                &self.update_results_translation,
            ),
        ];

        for (_, ok_hdr, fail_hdr, items) in groups {
            if items.is_empty() {
                continue;
            }
            // PHP's `wp_list_filter( $items, array( 'result' => true ) )` uses loose
            // equality (`==`), under which a `WP_Error` object is truthy (`== true`)
            // and only falsy results (`false`) are excluded from `$success_items`.
            let successes: Vec<&UpdateResultEntry> = items
                .iter()
                .filter(|it| it.result_ok || it.error.is_some())
                .collect();
            if !successes.is_empty() {
                body.push(ok_hdr.to_owned());
                for it in &successes {
                    body.push(format!(" * SUCCESS: {}", it.name));
                }
            }
            if successes.len() != items.len() {
                body.push(fail_hdr.to_owned());
                for it in items {
                    if !it.result_ok || it.error.is_some() {
                        body.push(format!(" * FAILED: {}", it.name));
                        failures += 1;
                    }
                }
            }
            body.push(String::new());
        }

        let blogname =
            String::from_utf8_lossy(&wprs_options::get(ctx, "blogname", None)?.to_string_bytes())
                .into_owned();
        let site_title = if !blogname.is_empty() {
            wp_specialchars_decode_quotes(&blogname)
        } else {
            let home = home_url_str(ctx, "")?;
            extract_host(&home)
        };

        let subject = if failures > 0 {
            body.push(
                "BETA TESTING?\n=============\n\nThis debugging email is sent when you are using a development version of WordPress.\n\nIf you think these failures might be due to a bug in WordPress, could you report it?\n * Open a thread in the support forums: https://wordpress.org/support/forum/alphabeta\n * Or, if you're comfortable writing a bug report: https://core.trac.wordpress.org/\n\nThanks! -- The WordPress Team"
                    .to_owned(),
            );
            body.push(String::new());
            format!("[{site_title}] Background Update Failed")
        } else {
            format!("[{site_title}] Background Update Finished")
        };

        body.push("UPDATE LOG\n==========".to_owned());
        body.push(String::new());

        for list in [
            &self.update_results_core,
            &self.update_results_plugin,
            &self.update_results_theme,
            &self.update_results_translation,
        ] {
            for update in list {
                body.push(update.name.clone());
                body.push("-".repeat(update.name.len()));
                for m in &update.messages {
                    body.push(format!("  {}", m.replace("&#8230;", "...")));
                }
                if let Some(err) = &update.error {
                    body.push(format!("  Error: [{}] {}", err.code, err.message));
                    if !err.data.is_empty() {
                        body.push(format!("         {}", err.data.join(", ")));
                    }
                }
                body.push(String::new());
            }
        }

        let admin_email = String::from_utf8_lossy(
            &wprs_options::get(ctx, "admin_email", None)?.to_string_bytes(),
        )
        .into_owned();
        let mut email = PhpArray::new();
        email.insert(key("to"), Value::String(admin_email.into_bytes()));
        email.insert(key("subject"), Value::String(subject.into_bytes()));
        email.insert(key("body"), Value::String(body.join("\n").into_bytes()));
        email.insert(key("headers"), Value::String(Vec::new()));

        let filtered = apply_filters(
            ctx,
            "automatic_updates_debug_email",
            Value::Array(email),
            &[Value::Int(failures), Value::Array(PhpArray::new())],
        );
        self.dispatch_wp_mail(ctx, filtered)?;
        Ok(())
    }

    fn dispatch_wp_mail<C: UpgradeDbContext + MailContext>(
        &self,
        ctx: &mut C,
        filtered: Value,
    ) -> Result<bool, ModelError> {
        let Value::Array(arr) = filtered else {
            return Err(ModelError::Unsupported("non-array automatic updater email"));
        };
        let to = arr
            .get(&key("to"))
            .cloned()
            .unwrap_or(Value::String(Vec::new()));
        let subj_raw = arr
            .get(&key("subject"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        let subject = Value::String(wp_specialchars_decode_default(&subj_raw).into_bytes());
        let body = arr
            .get(&key("body"))
            .cloned()
            .unwrap_or(Value::String(Vec::new()));
        let headers = arr
            .get(&key("headers"))
            .cloned()
            .unwrap_or(Value::String(Vec::new()));
        let sent = wprs_mail::wp_mail(
            ctx,
            to,
            subject,
            body,
            headers,
            Value::Array(PhpArray::new()),
        )
        .map_err(|_| ModelError::Unsupported("wp_mail refused in WP_Automatic_Updater"))?;
        Ok(sent.to_bool())
    }
}

fn php_dirname(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return if path.starts_with('/') {
            "/".into()
        } else {
            ".".into()
        };
    }
    match trimmed.rfind('/') {
        None => ".".into(),
        Some(0) => "/".into(),
        Some(idx) => {
            let parent = trimmed[..idx].trim_end_matches('/');
            if parent.is_empty() {
                "/".into()
            } else {
                parent.into()
            }
        }
    }
}

fn extract_host(url: &str) -> String {
    let after_scheme = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    let authority = after_scheme.split('/').next().unwrap_or("");
    authority.split(':').next().unwrap_or("").to_owned()
}
