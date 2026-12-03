//! `wp-admin/includes/class-wp-upgrader.php` and `class-core-upgrader.php`
//! local methods and hooks.
//!
//! Ported from pinned WordPress 7.1.4 (offline/local DB, lock, string,
//! version-decision, and hook logic; remote downloads are not performed).

use crate::admin_extras::md5_hex;
use crate::update::WP_VERSION;
use crate::upgrade_helpers::UpgradeDbContext;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use wprs_hooks::{apply_filters, do_action};
use wprs_model::ModelError;
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn str_val(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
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

fn php_basename(path: &str, suffix: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    let base = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    if !suffix.is_empty() && base.ends_with(suffix) && base.len() > suffix.len() {
        base[..base.len() - suffix.len()].to_owned()
    } else {
        base.to_owned()
    }
}

/// Temporary backup descriptor (`WP_Upgrader::move_to_temp_backup_dir` / `restore_temp_backup` / `delete_temp_backup`).
#[derive(Clone, Debug, Default)]
pub struct TempBackup {
    pub slug: String,
    pub src: String,
    pub dir: String,
}

/// Arguments for [`WpUpgrader::install_package`].
#[derive(Clone, Debug)]
pub struct InstallPackageArgs {
    pub source: String,
    pub destination: String,
    pub clear_destination: bool,
    pub clear_working: bool,
    pub abort_if_destination_exists: bool,
    pub hook_extra: PhpArray,
    pub temp_backup: Option<TempBackup>,
}

impl Default for InstallPackageArgs {
    fn default() -> Self {
        Self {
            source: String::new(),
            destination: String::new(),
            clear_destination: false,
            clear_working: false,
            abort_if_destination_exists: true,
            hook_extra: PhpArray::new(),
            temp_backup: None,
        }
    }
}

/// Options for [`WpUpgrader::run`].
#[derive(Clone, Debug)]
pub struct RunOptions {
    pub package: String,
    pub destination: String,
    pub clear_destination: bool,
    pub clear_working: bool,
    pub abort_if_destination_exists: bool,
    pub is_multi: bool,
    pub hook_extra: PhpArray,
    pub temp_backup: Option<TempBackup>,
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            package: String::new(),
            destination: String::new(),
            clear_destination: false,
            clear_working: true,
            abort_if_destination_exists: true,
            is_multi: false,
            hook_extra: PhpArray::new(),
            temp_backup: None,
        }
    }
}

/// Core update offer passed to [`CoreUpgrader::upgrade`].
#[derive(Clone, Debug, Default)]
pub struct CoreOffer {
    pub response: String,
    pub version: String,
    pub current: String,
    pub partial_version: String,
    pub new_bundled: String,
    pub package_full: String,
    pub package_no_content: String,
    pub package_partial: String,
    pub package_new_bundled: String,
    pub package_rollback: String,
}

/// Options for [`CoreUpgrader::upgrade`].
#[derive(Clone, Debug)]
pub struct CoreUpgradeArgs {
    pub pre_check_md5: bool,
    pub attempt_rollback: bool,
    pub do_rollback: bool,
    pub allow_relaxed_file_ownership: bool,
}

impl Default for CoreUpgradeArgs {
    fn default() -> Self {
        Self {
            pre_check_md5: true,
            attempt_rollback: false,
            do_rollback: false,
            allow_relaxed_file_ownership: false,
        }
    }
}

/// Language pack update offer for [`LanguagePackUpgrader::bulk_upgrade_local`].
#[derive(Clone, Debug, Default)]
pub struct LangUpdateOffer {
    pub kind: String,
    pub slug: String,
    pub language: String,
    pub version: String,
    pub package: String,
}

fn trailingslashit_str(s: &str) -> String {
    format!("{}/", s.trim_end_matches(['/', '\\']))
}

fn sanitize_zip_rel_path(name: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for comp in Path::new(name).components() {
        match comp {
            Component::Normal(p) => out.push(p),
            Component::CurDir => {}
            _ => return None,
        }
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

/// Pure-Rust extractor for standard stored (method 0) PKZIP archives used by offline upgrader tests.
pub fn extract_stored_zip(zip_path: &Path, dest_dir: &Path) -> Result<(), String> {
    let data = std::fs::read(zip_path).map_err(|e| format!("read zip failed: {e}"))?;
    if data.len() < 4 || &data[0..4] != b"PK\x03\x04" {
        return Err("incompatible_archive".to_owned());
    }
    std::fs::create_dir_all(dest_dir).map_err(|e| format!("mkdir failed: {e}"))?;
    let mut pos = 0_usize;
    let mut extracted = 0_usize;
    while pos + 30 <= data.len() && &data[pos..pos + 4] == b"PK\x03\x04" {
        let method = u16::from_le_bytes([data[pos + 8], data[pos + 9]]);
        let comp_size = u32::from_le_bytes([
            data[pos + 18],
            data[pos + 19],
            data[pos + 20],
            data[pos + 21],
        ]) as usize;
        let name_len = u16::from_le_bytes([data[pos + 26], data[pos + 27]]) as usize;
        let extra_len = u16::from_le_bytes([data[pos + 28], data[pos + 29]]) as usize;
        let name_start = pos + 30;
        let data_start = name_start + name_len + extra_len;
        let data_end = data_start + comp_size;
        if data_end > data.len() {
            return Err("incompatible_archive".to_owned());
        }
        let name = std::str::from_utf8(&data[name_start..name_start + name_len])
            .map_err(|_| "incompatible_archive".to_owned())?;
        if method != 0 {
            return Err("incompatible_archive".to_owned());
        }
        if name.ends_with('/') {
            if let Some(rel) = sanitize_zip_rel_path(name.trim_end_matches('/')) {
                std::fs::create_dir_all(dest_dir.join(rel))
                    .map_err(|e| format!("mkdir failed: {e}"))?;
            }
        } else if let Some(rel) = sanitize_zip_rel_path(name) {
            let full = dest_dir.join(rel);
            if let Some(parent) = full.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("mkdir failed: {e}"))?;
            }
            std::fs::write(&full, &data[data_start..data_end])
                .map_err(|e| format!("write failed: {e}"))?;
            extracted += 1;
        }
        pos = data_end;
    }
    if extracted == 0 {
        return Err("incompatible_archive".to_owned());
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &to)?;
        } else {
            std::fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}

fn move_dir_local(src: &Path, dst: &Path) -> std::io::Result<()> {
    if dst.exists() {
        let _ = std::fs::remove_dir_all(dst);
    }
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    match std::fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            copy_dir_recursive(src, dst)?;
            std::fs::remove_dir_all(src)?;
            Ok(())
        }
    }
}

/// Port of `WP_Upgrader` (`wp-admin/includes/class-wp-upgrader.php`).
#[derive(Clone, Debug)]
pub struct WpUpgrader {
    pub strings: PhpArray,
    pub abspath: String,
    pub wp_content_dir: String,
    pub wp_plugin_dir: String,
    pub result: Value,
    pub temp_backups: Vec<TempBackup>,
    pub temp_restores: Vec<TempBackup>,
}

impl Default for WpUpgrader {
    fn default() -> Self {
        Self::new()
    }
}

impl WpUpgrader {
    /// `WP_Upgrader::__construct()`.
    pub fn new() -> Self {
        Self {
            strings: PhpArray::new(),
            abspath: String::new(),
            wp_content_dir: String::new(),
            wp_plugin_dir: String::new(),
            result: Value::Null,
            temp_backups: Vec::new(),
            temp_restores: Vec::new(),
        }
    }

    /// `WP_Upgrader::init()`.
    pub fn init(&mut self) -> &PhpArray {
        self.generic_strings()
    }

    /// `WP_Upgrader::generic_strings()`.
    pub fn generic_strings(&mut self) -> &PhpArray {
        let pairs: &[(&str, &str)] = &[
            ("bad_request", "Invalid data provided."),
            ("fs_unavailable", "Could not access filesystem."),
            ("fs_error", "Filesystem error."),
            (
                "fs_no_root_dir",
                "Unable to locate WordPress root directory.",
            ),
            (
                "fs_no_content_dir",
                "Unable to locate WordPress content directory (wp-content).",
            ),
            (
                "fs_no_plugins_dir",
                "Unable to locate WordPress plugin directory.",
            ),
            (
                "fs_no_themes_dir",
                "Unable to locate WordPress theme directory.",
            ),
            ("fs_no_folder", "Unable to locate needed folder (%s)."),
            ("no_package", "Package not available."),
            ("download_failed", "Download failed."),
            ("installing_package", "Installing the latest version&#8230;"),
            ("no_files", "The package contains no files."),
            ("folder_exists", "Destination folder already exists."),
            ("mkdir_failed", "Could not create directory."),
            (
                "incompatible_archive",
                "The package could not be installed.",
            ),
            (
                "files_not_writable",
                "The update cannot be installed because some files could not be copied. This is usually due to inconsistent file permissions.",
            ),
            ("dir_not_readable", "A directory could not be read."),
            ("maintenance_start", "Enabling Maintenance mode&#8230;"),
            ("maintenance_end", "Disabling Maintenance mode&#8230;"),
            (
                "temp_backup_mkdir_failed",
                "Could not create the upgrade-temp-backup directory.",
            ),
            (
                "temp_backup_move_failed",
                "Could not move the old version to the upgrade-temp-backup directory.",
            ),
            (
                "temp_backup_restore_failed",
                "Could not restore the original version of %s.",
            ),
            (
                "temp_backup_delete_failed",
                "Could not delete the temporary backup directory for %s.",
            ),
        ];
        for (k, v) in pairs {
            self.strings.insert(key(k), str_val(v));
        }
        &self.strings
    }

    /// `WP_Upgrader::create_lock()`.
    pub fn create_lock<C: UpgradeDbContext>(
        ctx: &mut C,
        lock_name: &str,
        release_timeout: Option<i64>,
    ) -> Result<bool, ModelError> {
        let timeout = release_timeout.filter(|&t| t > 0).unwrap_or(3600);
        let lock_option = format!("{lock_name}.lock");
        let now = ctx.unix_time().unwrap_or(0);
        let options_table = ctx.upgrade_table("options")?;
        let now_str = now.to_string();
        let sql = format!(
            "INSERT IGNORE INTO {options_table} ( `option_name`, `option_value`, `autoload` ) VALUES ({}, {}, 'off') /* LOCK */",
            sql_quote(lock_option.as_bytes()),
            sql_quote(now_str.as_bytes()),
        );
        let inserted = ctx.upgrade_execute(&sql)?;
        if inserted == 0 {
            let existing = wprs_options::get(ctx, &lock_option, None)?;
            if !existing.to_bool() {
                return Ok(false);
            }
            if existing.to_int() > now - timeout {
                return Ok(false);
            }
            Self::release_lock(ctx, lock_name)?;
            return Self::create_lock(ctx, lock_name, Some(timeout));
        }
        // Clear any stale `notoptions` entry and fire option update hooks.
        ctx.cache().flush();
        let _ = wprs_options::update(ctx, &lock_option, Value::Int(now), &Value::Bool(false))?;
        Ok(true)
    }

    /// `WP_Upgrader::release_lock()`.
    pub fn release_lock<C: UpgradeDbContext>(
        ctx: &mut C,
        lock_name: &str,
    ) -> Result<bool, ModelError> {
        Ok(wprs_options::delete(ctx, &format!("{lock_name}.lock"))?)
    }

    /// `WP_Upgrader::flatten_dirlist()`.
    pub fn flatten_dirlist(nested_files: &PhpArray, path: &str) -> PhpArray {
        let mut files = PhpArray::new();
        for (k, details) in nested_files.iter() {
            let name = match k {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(i) => i.to_string(),
            };
            let full_key = format!("{path}{name}");
            files.insert(key(&full_key), details.clone());
            if let Value::Array(det_arr) = details
                && let Some(Value::Array(sub_files)) = det_arr.get(&key("files"))
                && !sub_files.is_empty()
            {
                let children = Self::flatten_dirlist(sub_files, &format!("{full_key}/"));
                for (ck, cv) in children.iter() {
                    // PHP `$files = $files + $children` keeps existing keys from `$files`.
                    if files.get(ck).is_none() {
                        files.insert(ck.clone(), cv.clone());
                    }
                }
            }
        }
        files
    }

    /// `WP_Upgrader::get_working_dir_name()`.
    pub fn get_working_dir_name(package: &str) -> Result<String, ModelError> {
        let step1 = php_basename(package, ".tmp");
        let name = php_basename(&step1, ".zip");
        let suffix =
            wprs_auth::pluggable::generate_password(16).map_err(|_| ModelError::Password)?;
        Ok(format!("{name}-{suffix}"))
    }

    /// `WP_Upgrader::download_package()` (pre-download filter, local file passthrough, empty error).
    pub fn download_package<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        package: &str,
        hook_extra: &PhpArray,
    ) -> Result<Value, ModelError> {
        let reply = apply_filters(
            ctx,
            "upgrader_pre_download",
            Value::Bool(false),
            &[
                str_val(package),
                Value::Null,
                Value::Array(hook_extra.clone()),
            ],
        );
        if reply != Value::Bool(false) {
            return Ok(reply);
        }

        let lower = package.to_ascii_lowercase();
        let is_remote = lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("ftp://");
        if !is_remote && !package.is_empty() && Path::new(package).exists() {
            return Ok(str_val(package));
        }

        if package.is_empty() || package == "0" {
            let msg = self
                .strings
                .get(&key("no_package"))
                .cloned()
                .unwrap_or_else(|| str_val(""));
            let mut err = PhpArray::new();
            err.insert(key("error_code"), str_val("no_package"));
            err.insert(key("error_message"), msg);
            return Ok(Value::Array(err));
        }

        Err(ModelError::Unsupported(
            "remote download_package is disabled offline",
        ))
    }

    /// `WP_Upgrader::schedule_temp_backup_cleanup()`.
    pub fn schedule_temp_backup_cleanup<C: UpgradeDbContext>(
        ctx: &mut C,
    ) -> Result<(), ModelError> {
        let mut crons = match wprs_options::get(ctx, "cron", None)? {
            Value::Array(a) => a,
            _ => {
                let mut a = PhpArray::new();
                a.insert(key("version"), Value::Int(2));
                a
            }
        };
        let hook_key = key("wp_delete_temp_updater_backups");
        let empty_sig = key("40cd750bba9870f18aada2478b24840a");
        let already = crons.iter().any(|(_, v)| {
            if let Value::Array(hooks) = v
                && let Some(Value::Array(sigs)) = hooks.get(&hook_key)
            {
                sigs.get(&empty_sig).is_some()
            } else {
                false
            }
        });
        if already {
            return Ok(());
        }
        let now = ctx.unix_time().unwrap_or(0);
        let mut event = PhpArray::new();
        event.insert(key("schedule"), str_val("weekly"));
        event.insert(key("args"), Value::Array(PhpArray::new()));
        event.insert(key("interval"), Value::Int(604_800));
        let mut sigs = PhpArray::new();
        sigs.insert(empty_sig, Value::Array(event));
        let mut ts_hooks = match crons.get(&Key::Int(now)) {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };
        ts_hooks.insert(hook_key, Value::Array(sigs));
        crons.insert(Key::Int(now), Value::Array(ts_hooks));
        wprs_options::update(ctx, "cron", Value::Array(crons), &Value::Bool(true))?;
        Ok(())
    }

    fn string_or(&self, k: &str) -> String {
        self.strings
            .get(&key(k))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default()
    }

    /// `WP_Upgrader::fs_connect()`.
    pub fn fs_connect(&self, directories: &[&str]) -> Value {
        for &dir in directories {
            if dir.is_empty() {
                continue;
            }
            if dir == self.abspath {
                if self.abspath.is_empty() || !Path::new(&self.abspath).is_dir() {
                    return wp_error_val("fs_no_root_dir", &self.string_or("fs_no_root_dir"), None);
                }
            } else if dir == self.wp_content_dir {
                if self.wp_content_dir.is_empty() || !Path::new(&self.wp_content_dir).is_dir() {
                    return wp_error_val(
                        "fs_no_content_dir",
                        &self.string_or("fs_no_content_dir"),
                        None,
                    );
                }
            } else if dir == self.wp_plugin_dir {
                if self.wp_plugin_dir.is_empty() || !Path::new(&self.wp_plugin_dir).is_dir() {
                    return wp_error_val(
                        "fs_no_plugins_dir",
                        &self.string_or("fs_no_plugins_dir"),
                        None,
                    );
                }
            } else if !Path::new(dir).exists() {
                let tpl = self.string_or("fs_no_folder");
                let msg = tpl.replacen("%s", &php_basename(dir, ""), 1);
                return wp_error_val("fs_no_folder", &msg, None);
            }
        }
        Value::Bool(true)
    }

    /// `WP_Upgrader::unpack_package()`.
    pub fn unpack_package(
        &mut self,
        package: &str,
        delete_package: bool,
    ) -> Result<Value, ModelError> {
        if self.wp_content_dir.is_empty() || !Path::new(&self.wp_content_dir).is_dir() {
            return Ok(wp_error_val(
                "fs_no_content_dir",
                &self.string_or("fs_no_content_dir"),
                None,
            ));
        }
        let upgrade_folder = PathBuf::from(&self.wp_content_dir).join("upgrade");
        if upgrade_folder.is_dir()
            && let Ok(entries) = std::fs::read_dir(&upgrade_folder)
        {
            for entry in entries.flatten() {
                if entry.file_name() == "index.php" {
                    continue;
                }
                let p = entry.path();
                if p.is_dir() {
                    let _ = std::fs::remove_dir_all(&p);
                } else {
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
        let _ = std::fs::create_dir_all(&upgrade_folder);
        let idx = upgrade_folder.join("index.php");
        if !idx.exists() {
            let _ = std::fs::write(&idx, "<?php\n// Silence is golden.\n");
        }

        let working_name = Self::get_working_dir_name(package)?;
        let working_dir = upgrade_folder.join(&working_name);
        if working_dir.is_dir() {
            let _ = std::fs::remove_dir_all(&working_dir);
        }

        let res = extract_stored_zip(Path::new(package), &working_dir);
        if delete_package {
            let _ = std::fs::remove_file(package);
        }
        match res {
            Ok(()) => Ok(str_val(&working_dir.to_string_lossy())),
            Err(err_msg) => {
                let _ = std::fs::remove_dir_all(&working_dir);
                Ok(wp_error_val(
                    "incompatible_archive",
                    &self.string_or("incompatible_archive"),
                    Some(&err_msg),
                ))
            }
        }
    }

    /// `WP_Upgrader::clear_destination()`.
    pub fn clear_destination(&self, remote_destination: &str) -> Value {
        let p = Path::new(remote_destination);
        if !p.exists() {
            return Value::Bool(true);
        }
        let removed = if p.is_dir() {
            std::fs::remove_dir_all(p)
        } else {
            std::fs::remove_file(p)
        };
        if removed.is_err() {
            return wp_error_val(
                "remove_old_failed",
                &self.string_or("remove_old_failed"),
                None,
            );
        }
        Value::Bool(true)
    }

    /// `WP_Upgrader::install_package()`.
    pub fn install_package<C: UpgradeDbContext>(
        &mut self,
        ctx: &mut C,
        args: &InstallPackageArgs,
    ) -> Result<Value, ModelError> {
        if args.source.is_empty()
            || args.source.trim() != args.source
            || args.destination.is_empty()
            || args.destination.trim() != args.destination
        {
            return Ok(wp_error_val(
                "bad_request",
                &self.string_or("bad_request"),
                None,
            ));
        }

        let res = apply_filters(
            ctx,
            "upgrader_pre_install",
            Value::Bool(true),
            &[Value::Array(args.hook_extra.clone())],
        );
        if is_error_val(&res) {
            return Ok(res);
        }

        let remote_source = args.source.clone();
        let local_destination = args.destination.clone();

        let Ok(read_iter) = std::fs::read_dir(&remote_source) else {
            return Ok(wp_error_val(
                "source_read_failed",
                &self.string_or("fs_error"),
                Some(&self.string_or("dir_not_readable")),
            ));
        };
        let mut source_files: Vec<String> = read_iter
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        source_files.sort();

        let mut source = if source_files.len() == 1
            && Path::new(&remote_source).join(&source_files[0]).is_dir()
        {
            format!(
                "{}{}/",
                trailingslashit_str(&remote_source),
                source_files[0]
            )
        } else if source_files.is_empty() {
            return Ok(wp_error_val(
                "incompatible_archive_empty",
                &self.string_or("incompatible_archive"),
                Some(&self.string_or("no_files")),
            ));
        } else {
            trailingslashit_str(&remote_source)
        };

        let sel = apply_filters(
            ctx,
            "upgrader_source_selection",
            str_val(&source),
            &[
                str_val(&remote_source),
                Value::Null,
                Value::Array(args.hook_extra.clone()),
            ],
        );
        if is_error_val(&sel) {
            return Ok(sel);
        }
        source = String::from_utf8_lossy(&sel.to_string_bytes()).into_owned();

        if let Some(ref tb) = args.temp_backup {
            let mv = self.move_to_temp_backup_dir(tb);
            if is_error_val(&mv) {
                return Ok(mv);
            }
            self.temp_backups.push(tb.clone());
        }

        if source != remote_source {
            let Ok(iter2) = std::fs::read_dir(&source) else {
                return Ok(wp_error_val(
                    "new_source_read_failed",
                    &self.string_or("fs_error"),
                    Some(&self.string_or("dir_not_readable")),
                ));
            };
            source_files = iter2
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            source_files.sort();
        }

        let protected = [
            self.abspath.as_str(),
            self.wp_content_dir.as_str(),
            self.wp_plugin_dir.as_str(),
        ];
        let mut destination = local_destination.clone();
        let mut remote_destination = local_destination.clone();
        if protected
            .iter()
            .any(|p| !p.is_empty() && p.trim_end_matches('/') == destination.trim_end_matches('/'))
        {
            let base = php_basename(&source, "");
            remote_destination = format!("{}{base}/", trailingslashit_str(&remote_destination));
            destination = format!("{}{base}/", trailingslashit_str(&destination));
        }

        if args.clear_destination {
            let removed = self.clear_destination(&remote_destination);
            let removed = apply_filters(
                ctx,
                "upgrader_clear_destination",
                removed,
                &[
                    str_val(&local_destination),
                    str_val(&remote_destination),
                    Value::Array(args.hook_extra.clone()),
                ],
            );
            if is_error_val(&removed) {
                return Ok(removed);
            }
        } else if args.abort_if_destination_exists && Path::new(&remote_destination).exists() {
            let non_empty = std::fs::read_dir(&remote_destination)
                .map(|mut it| it.next().is_some())
                .unwrap_or(false);
            if non_empty {
                let _ = std::fs::remove_dir_all(&remote_source);
                return Ok(wp_error_val(
                    "folder_exists",
                    &self.string_or("folder_exists"),
                    Some(&remote_destination),
                ));
            }
        }

        let dest_empty_or_missing = !Path::new(&remote_destination).exists()
            || std::fs::read_dir(&remote_destination)
                .map(|mut it| it.next().is_none())
                .unwrap_or(true);
        let io_res = if args.clear_working && dest_empty_or_missing {
            move_dir_local(Path::new(&source), Path::new(&remote_destination))
        } else {
            copy_dir_recursive(Path::new(&source), Path::new(&remote_destination))
        };
        if args.clear_working {
            let _ = std::fs::remove_dir_all(&remote_source);
        }
        if io_res.is_err() {
            return Ok(wp_error_val(
                "copy_failed",
                &self.string_or("fs_error"),
                None,
            ));
        }

        let trimmed_dest_name = destination
            .strip_prefix(&local_destination)
            .unwrap_or(&destination)
            .trim_matches('/');
        let destination_name = if trimmed_dest_name == "." {
            String::new()
        } else {
            php_basename(trimmed_dest_name, "")
        };

        let mut files_arr = PhpArray::new();
        for (i, f) in source_files.iter().enumerate() {
            files_arr.insert(Key::Int(i as i64), str_val(f));
        }
        let mut res_arr = PhpArray::new();
        res_arr.insert(key("source"), str_val(&source));
        res_arr.insert(key("source_files"), Value::Array(files_arr));
        res_arr.insert(key("destination"), str_val(&destination));
        res_arr.insert(key("destination_name"), str_val(&destination_name));
        res_arr.insert(key("local_destination"), str_val(&local_destination));
        res_arr.insert(key("remote_destination"), str_val(&remote_destination));
        res_arr.insert(
            key("clear_destination"),
            Value::Bool(args.clear_destination),
        );
        self.result = Value::Array(res_arr);

        let post_res = apply_filters(
            ctx,
            "upgrader_post_install",
            Value::Bool(true),
            &[Value::Array(args.hook_extra.clone()), self.result.clone()],
        );
        if is_error_val(&post_res) {
            self.result = post_res.clone();
            return Ok(post_res);
        }
        Ok(self.result.clone())
    }

    /// `WP_Upgrader::run()`.
    pub fn run<C: UpgradeDbContext>(
        &mut self,
        ctx: &mut C,
        options: &RunOptions,
    ) -> Result<Value, ModelError> {
        let mut opts_arr = PhpArray::new();
        opts_arr.insert(key("package"), str_val(&options.package));
        opts_arr.insert(key("destination"), str_val(&options.destination));
        opts_arr.insert(
            key("clear_destination"),
            Value::Bool(options.clear_destination),
        );
        opts_arr.insert(key("clear_working"), Value::Bool(options.clear_working));
        opts_arr.insert(
            key("abort_if_destination_exists"),
            Value::Bool(options.abort_if_destination_exists),
        );
        opts_arr.insert(key("is_multi"), Value::Bool(options.is_multi));
        opts_arr.insert(key("hook_extra"), Value::Array(options.hook_extra.clone()));
        let filtered_opts =
            apply_filters(ctx, "upgrader_package_options", Value::Array(opts_arr), &[]);

        let (pkg, dest, clear_dest, clear_work, abort_exists, is_multi, hook_extra) =
            if let Value::Array(ref a) = filtered_opts {
                (
                    a.get(&key("package"))
                        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                        .unwrap_or_else(|| options.package.clone()),
                    a.get(&key("destination"))
                        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                        .unwrap_or_else(|| options.destination.clone()),
                    a.get(&key("clear_destination"))
                        .map(Value::to_bool)
                        .unwrap_or(options.clear_destination),
                    a.get(&key("clear_working"))
                        .map(Value::to_bool)
                        .unwrap_or(options.clear_working),
                    a.get(&key("abort_if_destination_exists"))
                        .map(Value::to_bool)
                        .unwrap_or(options.abort_if_destination_exists),
                    a.get(&key("is_multi"))
                        .map(Value::to_bool)
                        .unwrap_or(options.is_multi),
                    match a.get(&key("hook_extra")) {
                        Some(Value::Array(h)) => h.clone(),
                        _ => options.hook_extra.clone(),
                    },
                )
            } else {
                (
                    options.package.clone(),
                    options.destination.clone(),
                    options.clear_destination,
                    options.clear_working,
                    options.abort_if_destination_exists,
                    options.is_multi,
                    options.hook_extra.clone(),
                )
            };

        let fs_res = self.fs_connect(&[self.wp_content_dir.as_str(), dest.as_str()]);
        if matches!(fs_res, Value::Bool(false)) || is_error_val(&fs_res) {
            return Ok(fs_res);
        }

        let download = self.download_package(ctx, &pkg, &hook_extra)?;
        if is_error_val(&download) {
            return Ok(download);
        }
        let dl_path = String::from_utf8_lossy(&download.to_string_bytes()).into_owned();
        let delete_package = dl_path != pkg;

        let working = self.unpack_package(&dl_path, delete_package)?;
        if is_error_val(&working) {
            return Ok(working);
        }
        let working_dir = String::from_utf8_lossy(&working.to_string_bytes()).into_owned();

        let install_res = self.install_package(
            ctx,
            &InstallPackageArgs {
                source: working_dir,
                destination: dest,
                clear_destination: clear_dest,
                clear_working: clear_work,
                abort_if_destination_exists: abort_exists,
                hook_extra: hook_extra.clone(),
                temp_backup: options.temp_backup.clone(),
            },
        )?;

        let result = apply_filters(
            ctx,
            "upgrader_install_package_result",
            install_res,
            &[Value::Array(hook_extra.clone())],
        );
        self.result = result.clone();

        if is_error_val(&result)
            && let Some(ref tb) = options.temp_backup
        {
            self.temp_restores.push(tb.clone());
        }

        if !is_multi {
            do_action(
                ctx,
                "upgrader_process_complete",
                &[Value::Null, Value::Array(hook_extra)],
            );
        }
        Ok(result)
    }

    /// `WP_Upgrader::maintenance_mode()`.
    pub fn maintenance_mode(&self, enable: bool, now: i64) -> bool {
        if self.abspath.is_empty() {
            return false;
        }
        let file = PathBuf::from(&self.abspath).join(".maintenance");
        if enable {
            let content = format!("<?php $upgrading = {now}; ?>");
            let _ = std::fs::remove_file(&file);
            std::fs::write(&file, content).is_ok()
        } else if file.exists() {
            std::fs::remove_file(&file).is_ok()
        } else {
            true
        }
    }

    /// `WP_Upgrader::move_to_temp_backup_dir()`.
    pub fn move_to_temp_backup_dir(&self, args: &TempBackup) -> Value {
        if args.slug.is_empty() || args.src.is_empty() || args.dir.is_empty() || args.slug == "." {
            return Value::Bool(false);
        }
        if self.wp_content_dir.is_empty() || !Path::new(&self.wp_content_dir).is_dir() {
            return wp_error_val(
                "fs_no_content_dir",
                &self.string_or("fs_no_content_dir"),
                None,
            );
        }
        let dest_dir = PathBuf::from(&self.wp_content_dir).join("upgrade-temp-backup");
        let sub_dir = dest_dir.join(&args.dir);
        if !sub_dir.is_dir() && std::fs::create_dir_all(&sub_dir).is_err() {
            return wp_error_val(
                "fs_temp_backup_mkdir",
                &self.string_or("temp_backup_mkdir_failed"),
                None,
            );
        }
        let src = PathBuf::from(&args.src).join(&args.slug);
        let dest = sub_dir.join(&args.slug);
        if dest.is_dir() {
            let _ = std::fs::remove_dir_all(&dest);
        }
        if move_dir_local(&src, &dest).is_err() {
            return wp_error_val(
                "fs_temp_backup_move",
                &self.string_or("temp_backup_move_failed"),
                None,
            );
        }
        Value::Bool(true)
    }

    /// `WP_Upgrader::restore_temp_backup()`.
    pub fn restore_temp_backup(&self, temp_backups: &[TempBackup]) -> Value {
        let list = if temp_backups.is_empty() {
            &self.temp_restores[..]
        } else {
            temp_backups
        };
        for args in list {
            if args.slug.is_empty() || args.src.is_empty() || args.dir.is_empty() {
                return Value::Bool(false);
            }
            if self.wp_content_dir.is_empty() || !Path::new(&self.wp_content_dir).is_dir() {
                return wp_error_val(
                    "fs_no_content_dir",
                    &self.string_or("fs_no_content_dir"),
                    None,
                );
            }
            let src = PathBuf::from(&self.wp_content_dir)
                .join("upgrade-temp-backup")
                .join(&args.dir)
                .join(&args.slug);
            let dest = PathBuf::from(&args.src).join(&args.slug);
            if src.is_dir() {
                if dest.is_dir() && std::fs::remove_dir_all(&dest).is_err() {
                    let msg = self
                        .string_or("temp_backup_restore_failed")
                        .replacen("%s", &args.slug, 1);
                    return wp_error_val("fs_temp_backup_delete", &msg, None);
                }
                if move_dir_local(&src, &dest).is_err() {
                    let msg = self
                        .string_or("temp_backup_restore_failed")
                        .replacen("%s", &args.slug, 1);
                    return wp_error_val("fs_temp_backup_delete", &msg, None);
                }
            }
        }
        Value::Bool(true)
    }

    /// `WP_Upgrader::delete_temp_backup()`.
    pub fn delete_temp_backup(&self, temp_backups: &[TempBackup]) -> Value {
        let list = if temp_backups.is_empty() {
            &self.temp_backups[..]
        } else {
            temp_backups
        };
        for args in list {
            if args.slug.is_empty() || args.dir.is_empty() {
                return Value::Bool(false);
            }
            if self.wp_content_dir.is_empty() || !Path::new(&self.wp_content_dir).is_dir() {
                return wp_error_val(
                    "fs_no_content_dir",
                    &self.string_or("fs_no_content_dir"),
                    None,
                );
            }
            let dir = PathBuf::from(&self.wp_content_dir)
                .join("upgrade-temp-backup")
                .join(&args.dir)
                .join(&args.slug);
            if !dir.exists() || std::fs::remove_dir_all(&dir).is_err() {
                let msg = self
                    .string_or("temp_backup_delete_failed")
                    .replacen("%s", &args.slug, 1);
                return wp_error_val("temp_backup_delete_failed", &msg, None);
            }
        }
        Value::Bool(true)
    }
}

/// Port of `Core_Upgrader` (`wp-admin/includes/class-core-upgrader.php`).
#[derive(Clone, Debug, Default)]
pub struct CoreUpgrader {
    pub base: WpUpgrader,
}

impl CoreUpgrader {
    pub fn new() -> Self {
        Self {
            base: WpUpgrader::new(),
        }
    }

    /// `Core_Upgrader::upgrade_strings()`.
    pub fn upgrade_strings(&mut self) -> &PhpArray {
        let pairs: &[(&str, &str)] = &[
            ("up_to_date", "WordPress is at the latest version."),
            ("locked", "Another update is currently in progress."),
            ("no_package", "Update package not available."),
            (
                "downloading_package",
                "Downloading update from <span class=\"code pre\">%s</span>&#8230;",
            ),
            ("unpack_package", "Unpacking the update&#8230;"),
            ("copy_failed", "Could not copy files."),
            (
                "copy_failed_space",
                "Could not copy files. You may have run out of disk space.",
            ),
            (
                "start_rollback",
                "Attempting to restore the previous version.",
            ),
            (
                "rollback_was_required",
                "Due to an error during updating, WordPress has been restored to your previous version.",
            ),
        ];
        for (k, v) in pairs {
            self.base.strings.insert(key(k), str_val(v));
        }
        &self.base.strings
    }

    /// `Core_Upgrader::should_update_to_version()`.
    pub fn should_update_to_version<C: UpgradeDbContext>(
        ctx: &mut C,
        offered_ver: &str,
    ) -> Result<bool, ModelError> {
        Self::should_update_to_version_for(ctx, WP_VERSION, offered_ver)
    }

    /// `Core_Upgrader::should_update_to_version()` with an explicit current version (supports testing dev versions).
    pub fn should_update_to_version_for<C: UpgradeDbContext>(
        ctx: &mut C,
        wp_version: &str,
        offered_ver: &str,
    ) -> Result<bool, ModelError> {
        let branch_of =
            |v: &str| -> String { v.split(['.', '-']).take(2).collect::<Vec<_>>().join(".") };
        let current_branch = branch_of(wp_version);
        let new_branch = branch_of(offered_ver);
        let current_is_dev = wp_version.find('-').is_some_and(|idx| idx > 0);

        let opt_eq = |v: Value, expected: &str| -> bool {
            match v {
                Value::String(b) => b == expected.as_bytes(),
                _ => false,
            }
        };
        let mut upgrade_dev = opt_eq(
            wprs_options::get(ctx, "auto_update_core_dev", Some(str_val("enabled")))?,
            "enabled",
        );
        let mut upgrade_minor = opt_eq(
            wprs_options::get(ctx, "auto_update_core_minor", Some(str_val("enabled")))?,
            "enabled",
        );
        let mut upgrade_major = opt_eq(
            wprs_options::get(ctx, "auto_update_core_major", Some(str_val("unset")))?,
            "enabled",
        );

        if let Some(const_val) = ctx.upgrade_constant_str("WP_AUTO_UPDATE_CORE") {
            if matches!(
                const_val.as_str(),
                "beta" | "rc" | "development" | "branch-development"
            ) {
                upgrade_dev = true;
                upgrade_minor = true;
                upgrade_major = true;
            } else if const_val == "minor" {
                upgrade_dev = false;
                upgrade_minor = true;
                upgrade_major = false;
            }
        }

        if offered_ver == wp_version {
            return Ok(false);
        }
        if version_cmp(wp_version, offered_ver) == std::cmp::Ordering::Greater {
            return Ok(false);
        }

        if let Value::Array(failure_data) = wprs_options::get(ctx, "auto_core_update_failed", None)?
        {
            if failure_data
                .get(&key("critical"))
                .is_some_and(Value::to_bool)
            {
                return Ok(false);
            }
            let fail_current = failure_data
                .get(&key("current"))
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_default();
            if wp_version == fail_current && offered_ver.contains(".1.next.minor") {
                return Ok(false);
            }
            let retry = failure_data.get(&key("retry")).is_some_and(Value::to_bool);
            let fail_attempted = failure_data
                .get(&key("attempted"))
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_default();
            if !retry && wp_version == fail_current && offered_ver == fail_attempted {
                return Ok(false);
            }
        }

        if current_is_dev
            && !apply_filters(
                ctx,
                "allow_dev_auto_core_updates",
                Value::Bool(upgrade_dev),
                &[],
            )
            .to_bool()
        {
            return Ok(false);
        }

        if current_branch == new_branch {
            return Ok(apply_filters(
                ctx,
                "allow_minor_auto_core_updates",
                Value::Bool(upgrade_minor),
                &[],
            )
            .to_bool());
        }

        if version_cmp(&new_branch, &current_branch) == std::cmp::Ordering::Greater {
            return Ok(apply_filters(
                ctx,
                "allow_major_auto_core_updates",
                Value::Bool(upgrade_major),
                &[],
            )
            .to_bool());
        }

        Ok(false)
    }

    /// `Core_Upgrader::check_files()`.
    pub fn check_files(&self, checksums: Option<&BTreeMap<String, String>>) -> bool {
        let Some(map) = checksums else {
            return false;
        };
        let base = Path::new(&self.base.abspath);
        for (file, expected) in map {
            if file.starts_with("wp-content") {
                continue;
            }
            let full = base.join(file);
            let Ok(bytes) = std::fs::read(&full) else {
                return false;
            };
            if md5_hex(&bytes) != *expected {
                return false;
            }
        }
        true
    }

    /// `Core_Upgrader::upgrade()` (up-to-date, lock, feedback, local zip, and completion hooks).
    pub fn upgrade<C: UpgradeDbContext>(
        &mut self,
        ctx: &mut C,
        current: &CoreOffer,
        args: &CoreUpgradeArgs,
        checksums: Option<&BTreeMap<String, String>>,
    ) -> Result<Value, ModelError> {
        self.base.init();
        self.upgrade_strings();

        if current.response.is_empty() || current.response == "latest" {
            return Ok(wp_error_val(
                "up_to_date",
                &self.base.string_or("up_to_date"),
                None,
            ));
        }

        let fs_res = self.base.fs_connect(&[
            self.base.abspath.as_str(),
            self.base.wp_content_dir.as_str(),
        ]);
        if matches!(fs_res, Value::Bool(false)) || is_error_val(&fs_res) {
            return Ok(fs_res);
        }

        let partial = if args.do_rollback {
            false
        } else {
            !(args.pre_check_md5 && !self.check_files(checksums))
        };

        let to_download = if args.do_rollback && !current.package_rollback.is_empty() {
            &current.package_rollback
        } else if !current.package_partial.is_empty()
            && current.response != "reinstall"
            && WP_VERSION == current.partial_version
            && partial
        {
            &current.package_partial
        } else if !current.package_new_bundled.is_empty()
            && version_cmp(WP_VERSION, &current.new_bundled) == std::cmp::Ordering::Less
        {
            &current.package_new_bundled
        } else if !current.package_no_content.is_empty() {
            &current.package_no_content
        } else {
            &current.package_full
        };

        if !WpUpgrader::create_lock(ctx, "core_updater", Some(15 * 60))? {
            return Ok(wp_error_val("locked", &self.base.string_or("locked"), None));
        }

        let mut download = self
            .base
            .download_package(ctx, to_download, &PhpArray::new())?;
        if let Value::Array(ref err) = download
            && let Some(soft) = err.get(&key("softfail-filename"))
        {
            let msg = err
                .get(&key("error_message"))
                .cloned()
                .unwrap_or_else(|| str_val(""));
            let _ = apply_filters(ctx, "update_feedback", msg, &[]);
            download = soft.clone();
        }
        if is_error_val(&download) {
            let _ = WpUpgrader::release_lock(ctx, "core_updater")?;
            return Ok(download);
        }

        let dl_path = String::from_utf8_lossy(&download.to_string_bytes()).into_owned();
        let working = self.base.unpack_package(&dl_path, false)?;
        if is_error_val(&working) {
            let _ = WpUpgrader::release_lock(ctx, "core_updater")?;
            return Ok(working);
        }
        let working_dir = String::from_utf8_lossy(&working.to_string_bytes()).into_owned();
        let update_core_src =
            PathBuf::from(&working_dir).join("wordpress/wp-admin/includes/update-core.php");
        if !update_core_src.exists() {
            let _ = std::fs::remove_dir_all(&working_dir);
            let _ = WpUpgrader::release_lock(ctx, "core_updater")?;
            return Ok(wp_error_val(
                "copy_failed_for_update_core_file",
                "The update cannot be installed because some files could not be copied. This is usually due to inconsistent file permissions.",
                Some("wp-admin/includes/update-core.php"),
            ));
        }
        let _ = apply_filters(
            ctx,
            "update_feedback",
            str_val("Verifying the unpacked files&#8230;"),
            &[],
        );
        let _ = std::fs::remove_dir_all(&working_dir);
        let result = str_val(&current.version);

        let mut extra = PhpArray::new();
        extra.insert(key("action"), str_val("update"));
        extra.insert(key("type"), str_val("core"));
        do_action(
            ctx,
            "upgrader_process_complete",
            &[Value::Null, Value::Array(extra)],
        );
        let _ = wprs_options::site_transients::delete(ctx, "update_core")?;
        let _ = WpUpgrader::release_lock(ctx, "core_updater")?;
        Ok(result)
    }
}

fn wp_error_val(code: &str, message: &str, data: Option<&str>) -> Value {
    let mut err = PhpArray::new();
    err.insert(key("error_code"), str_val(code));
    err.insert(key("error_message"), str_val(message));
    if let Some(d) = data {
        err.insert(key("error_data"), str_val(d));
    }
    Value::Array(err)
}

fn is_error_val(v: &Value) -> bool {
    match v {
        Value::Array(a) => a.get(&key("error_code")).is_some(),
        Value::Object { class, .. } => class == "WP_Error",
        _ => false,
    }
}

fn is_wp_version_compatible(required: &str) -> bool {
    if required.is_empty() {
        return true;
    }
    let clean_wp = WP_VERSION.split('-').next().unwrap_or(WP_VERSION);
    version_cmp(clean_wp, required) != std::cmp::Ordering::Less
}

fn wp_doing_cron<C: UpgradeDbContext>(ctx: &mut C) -> bool {
    let defined = ctx.upgrade_constant_defined("DOING_CRON");
    apply_filters(ctx, "wp_doing_cron", Value::Bool(defined), &[]).to_bool()
}

fn is_plugin_active<C: UpgradeDbContext>(ctx: &mut C, plugin: &str) -> Result<bool, ModelError> {
    if plugin.is_empty() {
        return Ok(false);
    }
    let active = wprs_options::get(ctx, "active_plugins", Some(Value::Array(PhpArray::new())))?;
    if let Value::Array(arr) = active {
        for (_, v) in arr.iter() {
            if v.to_string_bytes() == plugin.as_bytes() {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn deactivate_plugin_silently<C: UpgradeDbContext>(
    ctx: &mut C,
    plugin: &str,
) -> Result<(), ModelError> {
    let active = wprs_options::get(ctx, "active_plugins", Some(Value::Array(PhpArray::new())))?;
    if let Value::Array(arr) = active {
        let mut updated = PhpArray::new();
        let mut changed = false;
        for (k, v) in arr.iter() {
            if v.to_string_bytes() == plugin.as_bytes() {
                changed = true;
            } else {
                updated.insert(k.clone(), v.clone());
            }
        }
        if changed {
            wprs_options::update(ctx, "active_plugins", Value::Array(updated), &Value::Null)?;
        }
    }
    Ok(())
}

fn active_stylesheet<C: UpgradeDbContext>(ctx: &mut C) -> Result<String, ModelError> {
    let raw = wprs_options::get(ctx, "stylesheet", Some(str_val("")))?;
    let filtered = apply_filters(ctx, "stylesheet", raw, &[]);
    Ok(String::from_utf8_lossy(&filtered.to_string_bytes()).into_owned())
}

fn transient_has_response<C: UpgradeDbContext>(
    ctx: &mut C,
    transient_name: &str,
    item_key: &str,
) -> Result<bool, ModelError> {
    let current = wprs_options::site_transients::get(ctx, transient_name)?;
    let props = match &current {
        Value::Object { properties, .. } => Some(properties),
        Value::Array(a) => match a.get(&key("__php_properties")) {
            Some(Value::Array(p)) => Some(p),
            _ => Some(a),
        },
        _ => None,
    };
    let Some(props) = props else {
        return Ok(false);
    };
    let Some(Value::Array(resp)) = props.get(&key("response")) else {
        return Ok(false);
    };
    Ok(resp.get(&key(item_key)).is_some())
}

/// Port of `Plugin_Upgrader` (`wp-admin/includes/class-plugin-upgrader.php`).
#[derive(Clone, Debug)]
pub struct PluginUpgrader {
    pub base: WpUpgrader,
    pub result: Value,
    pub bulk: bool,
    pub new_plugin_data: PhpArray,
}

impl Default for PluginUpgrader {
    fn default() -> Self {
        Self::new()
    }
}

impl PluginUpgrader {
    pub fn new() -> Self {
        Self {
            base: WpUpgrader::new(),
            result: Value::Null,
            bulk: false,
            new_plugin_data: PhpArray::new(),
        }
    }

    /// `Plugin_Upgrader::upgrade_strings()`.
    pub fn upgrade_strings(&mut self) -> &PhpArray {
        let pairs: &[(&str, &str)] = &[
            ("up_to_date", "The plugin is at the latest version."),
            ("no_package", "Update package not available."),
            (
                "downloading_package",
                "Downloading update from <span class=\"code pre\">%s</span>&#8230;",
            ),
            ("unpack_package", "Unpacking the update&#8230;"),
            (
                "remove_old",
                "Removing the old version of the plugin&#8230;",
            ),
            ("remove_old_failed", "Could not remove the old plugin."),
            ("process_failed", "Plugin update failed."),
            ("process_success", "Plugin updated successfully."),
            ("process_bulk_success", "Plugins updated successfully."),
        ];
        for (k, v) in pairs {
            self.base.strings.insert(key(k), str_val(v));
        }
        &self.base.strings
    }

    /// `Plugin_Upgrader::install_strings()`.
    pub fn install_strings(&mut self, skin_overwrite: Option<&str>) -> &PhpArray {
        let pairs: &[(&str, &str)] = &[
            ("no_package", "Installation package not available."),
            (
                "downloading_package",
                "Downloading installation package from <span class=\"code pre\">%s</span>&#8230;",
            ),
            ("unpack_package", "Unpacking the package&#8230;"),
            ("installing_package", "Installing the plugin&#8230;"),
            ("remove_old", "Removing the current plugin&#8230;"),
            ("remove_old_failed", "Could not remove the current plugin."),
            ("no_files", "The plugin contains no files."),
            ("process_failed", "Plugin installation failed."),
            ("process_success", "Plugin installed successfully."),
            (
                "process_success_specific",
                "Successfully installed the plugin <strong>%1$s %2$s</strong>.",
            ),
        ];
        for (k, v) in pairs {
            self.base.strings.insert(key(k), str_val(v));
        }
        match skin_overwrite {
            Some("update-plugin") => {
                self.base.strings.insert(
                    key("installing_package"),
                    str_val("Updating the plugin&#8230;"),
                );
                self.base
                    .strings
                    .insert(key("process_failed"), str_val("Plugin update failed."));
                self.base.strings.insert(
                    key("process_success"),
                    str_val("Plugin updated successfully."),
                );
            }
            Some("downgrade-plugin") => {
                self.base.strings.insert(
                    key("installing_package"),
                    str_val("Downgrading the plugin&#8230;"),
                );
                self.base
                    .strings
                    .insert(key("process_failed"), str_val("Plugin downgrade failed."));
                self.base.strings.insert(
                    key("process_success"),
                    str_val("Plugin downgraded successfully."),
                );
            }
            _ => {}
        }
        &self.base.strings
    }

    /// `Plugin_Upgrader::check_package()`.
    pub fn check_package<C: UpgradeDbContext>(&mut self, ctx: &mut C, source: Value) -> Value {
        self.new_plugin_data = PhpArray::new();
        if is_error_val(&source) {
            return source;
        }
        let source_str = String::from_utf8_lossy(&source.to_string_bytes()).into_owned();
        let dir = Path::new(&source_str);
        if !dir.is_dir() {
            return source;
        }

        let mut php_files: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
            .ok()
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|ext| ext == "php"))
            .collect();
        php_files.sort();

        let mut default_headers = PhpArray::new();
        for (k, v) in [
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
        ] {
            default_headers.insert(key(k), str_val(v));
        }

        for file in php_files {
            if let Some(p) = file.to_str() {
                let data =
                    wprs_hooks::get_file_data(ctx, p.as_bytes(), &default_headers, b"plugin");
                let has_name = data
                    .get(&key("Name"))
                    .is_some_and(|v| !v.to_string_bytes().is_empty());
                if has_name {
                    self.new_plugin_data = data;
                    break;
                }
            }
        }

        let incompat = self
            .base
            .strings
            .get(&key("incompatible_archive"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();

        if self.new_plugin_data.is_empty() {
            return wp_error_val(
                "incompatible_archive_no_plugins",
                &incompat,
                Some("No valid plugins were found."),
            );
        }

        let requires_wp = self
            .new_plugin_data
            .get(&key("RequiresWP"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        if !is_wp_version_compatible(&requires_wp) {
            let err = format!(
                "Your WordPress version is {WP_VERSION}, however the uploaded plugin requires {requires_wp}."
            );
            return wp_error_val("incompatible_wp_required_version", &incompat, Some(&err));
        }

        source
    }

    /// `Plugin_Upgrader::plugin_info()`.
    pub fn plugin_info(&self) -> Value {
        let Value::Array(res) = &self.result else {
            return Value::Bool(false);
        };
        let Some(dest) = res.get(&key("destination_name")) else {
            return Value::Bool(false);
        };
        if dest.to_string_bytes().is_empty() {
            return Value::Bool(false);
        }
        // wprs has no PHP plugin files (SPEC §2.3).
        Value::Bool(false)
    }

    /// `Plugin_Upgrader::deactivate_plugin_before_upgrade()`.
    pub fn deactivate_plugin_before_upgrade<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        response: Value,
        plugin_args: &PhpArray,
    ) -> Result<Value, ModelError> {
        if is_error_val(&response) {
            return Ok(response);
        }
        if wp_doing_cron(ctx) {
            return Ok(response);
        }
        let plugin = plugin_args
            .get(&key("plugin"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        if plugin.is_empty() {
            let bad = self
                .base
                .strings
                .get(&key("bad_request"))
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_default();
            return Ok(wp_error_val("bad_request", &bad, None));
        }
        if is_plugin_active(ctx, &plugin)? {
            deactivate_plugin_silently(ctx, &plugin)?;
        }
        Ok(response)
    }

    /// `Plugin_Upgrader::active_before()`.
    pub fn active_before<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        response: Value,
        plugin_args: &PhpArray,
    ) -> Result<Value, ModelError> {
        if is_error_val(&response) || !wp_doing_cron(ctx) {
            return Ok(response);
        }
        let plugin = plugin_args
            .get(&key("plugin"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        if !is_plugin_active(ctx, &plugin)? {
            return Ok(response);
        }
        Ok(response)
    }

    /// `Plugin_Upgrader::active_after()`.
    pub fn active_after<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        response: Value,
        plugin_args: &PhpArray,
    ) -> Result<Value, ModelError> {
        if is_error_val(&response) || !wp_doing_cron(ctx) {
            return Ok(response);
        }
        let plugin = plugin_args
            .get(&key("plugin"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        if !is_plugin_active(ctx, &plugin)? {
            return Ok(response);
        }
        Ok(response)
    }

    /// `Plugin_Upgrader::delete_old_plugin()`.
    pub fn delete_old_plugin(
        &self,
        removed: Value,
        _local_destination: &str,
        _remote_destination: &str,
        plugin_args: &PhpArray,
    ) -> Value {
        if is_error_val(&removed) {
            return removed;
        }
        let plugin = plugin_args
            .get(&key("plugin"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        if plugin.is_empty() {
            return wp_error_val("bad_request", &self.base.string_or("bad_request"), None);
        }
        let plugins_dir = trailingslashit_str(&self.base.wp_plugin_dir);
        let full = PathBuf::from(&plugins_dir).join(&plugin);
        let this_plugin_dir = full
            .parent()
            .map(|p| trailingslashit_str(&p.to_string_lossy()))
            .unwrap_or_else(|| plugins_dir.clone());
        if !Path::new(&this_plugin_dir).exists() {
            return removed;
        }
        let deleted = if plugin.contains('/') && this_plugin_dir != plugins_dir {
            std::fs::remove_dir_all(&this_plugin_dir).is_ok()
        } else {
            std::fs::remove_file(&full).is_ok()
        };
        if !deleted {
            return wp_error_val(
                "remove_old_failed",
                &self.base.string_or("remove_old_failed"),
                None,
            );
        }
        Value::Bool(true)
    }

    /// `Plugin_Upgrader::install()`.
    pub fn install<C: UpgradeDbContext>(
        &mut self,
        ctx: &mut C,
        package: &str,
        clear_update_cache: bool,
        overwrite_package: bool,
    ) -> Result<Value, ModelError> {
        self.base.init();
        self.install_strings(None);

        let mut hook_extra = PhpArray::new();
        hook_extra.insert(key("type"), str_val("plugin"));
        hook_extra.insert(key("action"), str_val("install"));

        let run_res = self.base.run(
            ctx,
            &RunOptions {
                package: package.to_owned(),
                destination: self.base.wp_plugin_dir.clone(),
                clear_destination: overwrite_package,
                clear_working: true,
                abort_if_destination_exists: !overwrite_package,
                is_multi: false,
                hook_extra,
                temp_backup: None,
            },
        )?;
        self.result = run_res.clone();

        if !self.result.to_bool() || is_error_val(&self.result) {
            return Ok(self.result.clone());
        }

        if clear_update_cache {
            let _ = wprs_options::site_transients::delete(ctx, "update_plugins")?;
        }
        if overwrite_package {
            do_action(
                ctx,
                "upgrader_overwrote_package",
                &[
                    str_val(package),
                    Value::Array(self.new_plugin_data.clone()),
                    str_val("plugin"),
                ],
            );
        }
        Ok(Value::Bool(true))
    }

    /// `Plugin_Upgrader::bulk_upgrade()`.
    pub fn bulk_upgrade<C: UpgradeDbContext>(
        &mut self,
        ctx: &mut C,
        plugins: &[String],
        clear_update_cache: bool,
    ) -> Result<Value, ModelError> {
        self.base.init();
        self.bulk = true;
        self.upgrade_strings();

        let fs_res = self.base.fs_connect(&[
            self.base.wp_content_dir.as_str(),
            self.base.wp_plugin_dir.as_str(),
        ]);
        if matches!(fs_res, Value::Bool(false)) || is_error_val(&fs_res) {
            return Ok(Value::Bool(false));
        }

        let current = wprs_options::site_transients::get(ctx, "update_plugins")?;
        let resp_map = match &current {
            Value::Object { properties, .. } => properties.get(&key("response")),
            Value::Array(a) => match a.get(&key("__php_properties")) {
                Some(Value::Array(p)) => p.get(&key("response")),
                _ => a.get(&key("response")),
            },
            _ => None,
        };

        let mut results = PhpArray::new();
        for plugin in plugins {
            let entry = match resp_map {
                Some(Value::Array(r)) => r.get(&key(plugin)),
                _ => None,
            };
            let Some(upgrade_val) = entry else {
                results.insert(key(plugin), Value::Bool(true));
                continue;
            };
            let props = match upgrade_val {
                Value::Object { properties, .. } => Some(properties),
                Value::Array(a) => match a.get(&key("__php_properties")) {
                    Some(Value::Array(p)) => Some(p),
                    _ => Some(a),
                },
                _ => None,
            };
            let req_wp = props
                .and_then(|p| p.get(&key("requires")))
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_default();
            let req_php = props
                .and_then(|p| p.get(&key("requires_php")))
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_default();
            let pkg = props
                .and_then(|p| p.get(&key("package")))
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_default();

            let res = if !req_wp.is_empty() && !is_wp_version_compatible(&req_wp) {
                wp_error_val(
                    "incompatible_wp_required_version",
                    &format!(
                        "Your WordPress version is {WP_VERSION}, however the new plugin version requires {req_wp}."
                    ),
                    None,
                )
            } else if !req_php.is_empty()
                && version_cmp("8.3.0", &req_php) == std::cmp::Ordering::Less
            {
                wp_error_val(
                    "incompatible_php_required_version",
                    &format!(
                        "The PHP version on your server is 8.3.0, however the new plugin version requires {req_php}."
                    ),
                    None,
                )
            } else {
                let mut hook_extra = PhpArray::new();
                hook_extra.insert(key("plugin"), str_val(plugin));
                self.base.run(
                    ctx,
                    &RunOptions {
                        package: pkg,
                        destination: self.base.wp_plugin_dir.clone(),
                        clear_destination: true,
                        clear_working: true,
                        abort_if_destination_exists: false,
                        is_multi: true,
                        hook_extra,
                        temp_backup: None,
                    },
                )?
            };
            results.insert(key(plugin), res.clone());
            if matches!(res, Value::Bool(false)) {
                break;
            }
        }

        if clear_update_cache {
            let _ = wprs_options::site_transients::delete(ctx, "update_plugins")?;
        }

        let mut plugins_arr = PhpArray::new();
        for (i, p) in plugins.iter().enumerate() {
            plugins_arr.insert(Key::Int(i as i64), str_val(p));
        }
        let mut extra = PhpArray::new();
        extra.insert(key("action"), str_val("update"));
        extra.insert(key("type"), str_val("plugin"));
        extra.insert(key("bulk"), Value::Bool(true));
        extra.insert(key("plugins"), Value::Array(plugins_arr));
        do_action(
            ctx,
            "upgrader_process_complete",
            &[Value::Null, Value::Array(extra)],
        );

        Ok(Value::Array(results))
    }

    /// `Plugin_Upgrader::upgrade()` (local up-to-date check; remote downloads refuse).
    pub fn upgrade<C: UpgradeDbContext>(
        &mut self,
        ctx: &mut C,
        plugin: &str,
    ) -> Result<Value, ModelError> {
        self.base.generic_strings();
        self.upgrade_strings();
        if !transient_has_response(ctx, "update_plugins", plugin)? {
            self.result = Value::Bool(false);
            return Ok(Value::Bool(false));
        }
        Err(ModelError::Unsupported(
            "remote Plugin_Upgrader::upgrade is disabled offline",
        ))
    }
}

/// Port of `Theme_Upgrader` (`wp-admin/includes/class-theme-upgrader.php`).
#[derive(Clone, Debug)]
pub struct ThemeUpgrader {
    pub base: WpUpgrader,
    pub result: Value,
    pub bulk: bool,
    pub new_theme_data: PhpArray,
}

impl Default for ThemeUpgrader {
    fn default() -> Self {
        Self::new()
    }
}

impl ThemeUpgrader {
    pub fn new() -> Self {
        Self {
            base: WpUpgrader::new(),
            result: Value::Null,
            bulk: false,
            new_theme_data: PhpArray::new(),
        }
    }

    /// `Theme_Upgrader::upgrade_strings()`.
    pub fn upgrade_strings(&mut self) -> &PhpArray {
        let pairs: &[(&str, &str)] = &[
            ("up_to_date", "The theme is at the latest version."),
            ("no_package", "Update package not available."),
            (
                "downloading_package",
                "Downloading update from <span class=\"code pre\">%s</span>&#8230;",
            ),
            ("unpack_package", "Unpacking the update&#8230;"),
            ("remove_old", "Removing the old version of the theme&#8230;"),
            ("remove_old_failed", "Could not remove the old theme."),
            ("process_failed", "Theme update failed."),
            ("process_success", "Theme updated successfully."),
        ];
        for (k, v) in pairs {
            self.base.strings.insert(key(k), str_val(v));
        }
        &self.base.strings
    }

    /// `Theme_Upgrader::install_strings()`.
    pub fn install_strings(&mut self, skin_overwrite: Option<&str>) -> &PhpArray {
        let pairs: &[(&str, &str)] = &[
            ("no_package", "Installation package not available."),
            (
                "downloading_package",
                "Downloading installation package from <span class=\"code pre\">%s</span>&#8230;",
            ),
            ("unpack_package", "Unpacking the package&#8230;"),
            ("installing_package", "Installing the theme&#8230;"),
            ("remove_old", "Removing the old version of the theme&#8230;"),
            ("remove_old_failed", "Could not remove the old theme."),
            ("no_files", "The theme contains no files."),
            ("process_failed", "Theme installation failed."),
            ("process_success", "Theme installed successfully."),
            (
                "process_success_specific",
                "Successfully installed the theme <strong>%1$s %2$s</strong>.",
            ),
            (
                "parent_theme_search",
                "This theme requires a parent theme. Checking if it is installed&#8230;",
            ),
            (
                "parent_theme_prepare_install",
                "Preparing to install <strong>%1$s %2$s</strong>&#8230;",
            ),
            (
                "parent_theme_currently_installed",
                "The parent theme, <strong>%1$s %2$s</strong>, is currently installed.",
            ),
            (
                "parent_theme_install_success",
                "Successfully installed the parent theme, <strong>%1$s %2$s</strong>.",
            ),
            (
                "parent_theme_not_found",
                "<strong>The parent theme could not be found.</strong> You will need to install the parent theme, <strong>%s</strong>, before you can use this child theme.",
            ),
            (
                "current_theme_has_errors",
                "The active theme has the following error: \"%s\".",
            ),
        ];
        for (k, v) in pairs {
            self.base.strings.insert(key(k), str_val(v));
        }
        match skin_overwrite {
            Some("update-theme") => {
                self.base.strings.insert(
                    key("installing_package"),
                    str_val("Updating the theme&#8230;"),
                );
                self.base
                    .strings
                    .insert(key("process_failed"), str_val("Theme update failed."));
                self.base.strings.insert(
                    key("process_success"),
                    str_val("Theme updated successfully."),
                );
            }
            Some("downgrade-theme") => {
                self.base.strings.insert(
                    key("installing_package"),
                    str_val("Downgrading the theme&#8230;"),
                );
                self.base
                    .strings
                    .insert(key("process_failed"), str_val("Theme downgrade failed."));
                self.base.strings.insert(
                    key("process_success"),
                    str_val("Theme downgraded successfully."),
                );
            }
            _ => {}
        }
        &self.base.strings
    }

    /// `Theme_Upgrader::hide_activate_preview_actions()`.
    pub fn hide_activate_preview_actions(actions: &PhpArray) -> PhpArray {
        let mut out = actions.clone();
        out.remove(&key("activate"));
        out.remove(&key("preview"));
        out
    }

    /// `Theme_Upgrader::check_package()`.
    pub fn check_package<C: UpgradeDbContext>(&mut self, ctx: &mut C, source: Value) -> Value {
        self.new_theme_data = PhpArray::new();
        if is_error_val(&source) {
            return source;
        }
        let source_str = String::from_utf8_lossy(&source.to_string_bytes()).into_owned();
        let dir = Path::new(&source_str);
        if !dir.is_dir() {
            return source;
        }

        let incompat = self
            .base
            .strings
            .get(&key("incompatible_archive"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();

        let style_path = dir.join("style.css");
        if !style_path.exists() {
            return wp_error_val(
                "incompatible_archive_theme_no_style",
                &incompat,
                Some("The theme is missing the <code>style.css</code> stylesheet."),
            );
        }

        let mut headers = PhpArray::new();
        for (k, v) in [
            ("Name", "Theme Name"),
            ("Version", "Version"),
            ("Author", "Author"),
            ("Template", "Template"),
            ("RequiresWP", "Requires at least"),
            ("RequiresPHP", "Requires PHP"),
        ] {
            headers.insert(key(k), str_val(v));
        }

        let new_theme_data =
            wprs_hooks::get_file_data(ctx, style_path.to_string_lossy().as_bytes(), &headers, b"");

        let name = new_theme_data
            .get(&key("Name"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        if name.is_empty() {
            return wp_error_val(
                "incompatible_archive_theme_no_name",
                &incompat,
                Some(
                    "The <code>style.css</code> stylesheet does not contain a valid theme header.",
                ),
            );
        }

        let template = new_theme_data
            .get(&key("Template"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        if template.is_empty()
            && !dir.join("index.php").exists()
            && !dir.join("templates/index.html").exists()
            && !dir.join("block-templates/index.html").exists()
        {
            return wp_error_val(
                "incompatible_archive_theme_no_index",
                &incompat,
                Some(
                    "Template is missing. Standalone themes need to have a <code>templates/index.html</code> or <code>index.php</code> template file. <a href=\"https://developer.wordpress.org/themes/advanced-topics/child-themes/\">Child themes</a> need to have a <code>Template</code> header in the <code>style.css</code> stylesheet.",
                ),
            );
        }

        let requires_wp = new_theme_data
            .get(&key("RequiresWP"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        if !is_wp_version_compatible(&requires_wp) {
            let err = format!(
                "Your WordPress version is {WP_VERSION}, however the uploaded theme requires {requires_wp}."
            );
            return wp_error_val("incompatible_wp_required_version", &incompat, Some(&err));
        }

        self.new_theme_data = new_theme_data;
        source
    }

    /// `Theme_Upgrader::theme_info()`.
    pub fn theme_info<C: UpgradeDbContext>(&self, ctx: &mut C, theme: Option<&str>) -> Value {
        let slug = match theme {
            Some(s) if !s.is_empty() => s.to_owned(),
            _ => match &self.result {
                Value::Array(res) => match res.get(&key("destination_name")) {
                    Some(v) if !v.to_string_bytes().is_empty() => {
                        String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
                    }
                    _ => return Value::Bool(false),
                },
                _ => return Value::Bool(false),
            },
        };
        let Some((name, stylesheet, template, exists)) = ctx.upgrade_theme_info(&slug) else {
            return Value::Bool(false);
        };
        let mut out = PhpArray::new();
        out.insert(key("name"), str_val(&name));
        out.insert(key("stylesheet"), str_val(&stylesheet));
        out.insert(key("template"), str_val(&template));
        out.insert(key("exists"), Value::Bool(exists));
        Value::Array(out)
    }

    /// `Theme_Upgrader::current_before()`.
    pub fn current_before<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        response: Value,
        theme_args: &PhpArray,
    ) -> Result<Value, ModelError> {
        if is_error_val(&response) {
            return Ok(response);
        }
        let theme = theme_args
            .get(&key("theme"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        if active_stylesheet(ctx)? != theme {
            return Ok(response);
        }
        Ok(response)
    }

    /// `Theme_Upgrader::current_after()`.
    pub fn current_after<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        response: Value,
        theme_args: &PhpArray,
    ) -> Result<Value, ModelError> {
        if is_error_val(&response) {
            return Ok(response);
        }
        let theme = theme_args
            .get(&key("theme"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        if active_stylesheet(ctx)? != theme {
            return Ok(response);
        }
        Ok(response)
    }

    /// `Theme_Upgrader::upgrade()` (local up-to-date check; remote downloads refuse).
    pub fn upgrade<C: UpgradeDbContext>(
        &mut self,
        ctx: &mut C,
        theme: &str,
    ) -> Result<Value, ModelError> {
        self.base.generic_strings();
        self.upgrade_strings();
        if !transient_has_response(ctx, "update_themes", theme)? {
            self.result = Value::Bool(false);
            return Ok(Value::Bool(false));
        }
        Err(ModelError::Unsupported(
            "remote Theme_Upgrader::upgrade is disabled offline",
        ))
    }
}

/// `wp-includes/update.php::wp_get_translation_updates()`.
pub fn wp_get_translation_updates<C: UpgradeDbContext>(
    ctx: &mut C,
) -> Result<Vec<Value>, ModelError> {
    let mut updates = Vec::new();
    for transient_name in ["update_core", "update_plugins", "update_themes"] {
        let val = wprs_options::site_transients::get(ctx, transient_name)?;
        let props = match &val {
            Value::Object { properties, .. } => Some(properties),
            Value::Array(a) => match a.get(&key("__php_properties")) {
                Some(Value::Array(p)) => Some(p),
                _ => Some(a),
            },
            _ => None,
        };
        let Some(props) = props else {
            continue;
        };
        let Some(Value::Array(translations)) = props.get(&key("translations")) else {
            continue;
        };
        for (_, item) in translations.iter() {
            let item_obj = match item {
                Value::Object { .. } => item.clone(),
                Value::Array(a) => {
                    if let Some(Value::Array(p)) = a.get(&key("__php_properties")) {
                        Value::Object {
                            class: "stdClass".into(),
                            properties: p.clone(),
                        }
                    } else {
                        Value::Object {
                            class: "stdClass".into(),
                            properties: a.clone(),
                        }
                    }
                }
                _ => continue,
            };
            updates.push(item_obj);
        }
    }
    Ok(updates)
}

/// Port of `Language_Pack_Upgrader` (`wp-admin/includes/class-language-pack-upgrader.php`).
#[derive(Clone, Debug)]
pub struct LanguagePackUpgrader {
    pub base: WpUpgrader,
    pub result: Value,
    pub bulk: bool,
}

impl Default for LanguagePackUpgrader {
    fn default() -> Self {
        Self::new()
    }
}

impl LanguagePackUpgrader {
    pub fn new() -> Self {
        Self {
            base: WpUpgrader::new(),
            result: Value::Null,
            bulk: true,
        }
    }

    /// `Language_Pack_Upgrader::upgrade_strings()`.
    pub fn upgrade_strings(&mut self) -> &PhpArray {
        let pairs: &[(&str, &str)] = &[
            (
                "starting_upgrade",
                "Some of your translations need updating. Sit tight for a few more seconds while they are updated as well.",
            ),
            ("up_to_date", "Your translations are all up to date."),
            ("no_package", "Update package not available."),
            (
                "downloading_package",
                "Downloading translation from <span class=\"code pre\">%s</span>&#8230;",
            ),
            ("unpack_package", "Unpacking the update&#8230;"),
            ("process_failed", "Translation update failed."),
            ("process_success", "Translation updated successfully."),
            (
                "remove_old",
                "Removing the old version of the translation&#8230;",
            ),
            ("remove_old_failed", "Could not remove the old translation."),
        ];
        for (k, v) in pairs {
            self.base.strings.insert(key(k), str_val(v));
        }
        &self.base.strings
    }

    /// `Language_Pack_Upgrader::get_name_for_update()`.
    pub fn get_name_for_update<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        update: &PhpArray,
    ) -> String {
        let kind = update
            .get(&key("type"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        let slug = update
            .get(&key("slug"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        match kind.as_str() {
            "core" => "WordPress".to_owned(),
            "theme" => match ctx.upgrade_theme_info(&slug) {
                Some((name, _, _, true)) => name,
                _ => String::new(),
            },
            "plugin" => String::new(),
            _ => String::new(),
        }
    }

    /// `Language_Pack_Upgrader::check_package()`.
    pub fn check_package(&self, source: Value, remote_source: &str) -> Value {
        if is_error_val(&source) {
            return source;
        }
        let mut po = false;
        let mut mo = false;
        let mut php = false;
        if let Ok(entries) = std::fs::read_dir(remote_source) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let s = name.to_string_lossy();
                if s.ends_with(".po") {
                    po = true;
                } else if s.ends_with(".mo") {
                    mo = true;
                } else if s.ends_with(".l10n.php") {
                    php = true;
                }
            }
        }
        if php || (mo && po) {
            return source;
        }
        let incompat = self
            .base
            .strings
            .get(&key("incompatible_archive"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        wp_error_val(
            "incompatible_archive_pomo",
            &incompat,
            Some(
                "The language pack is missing either the <code>.po</code>, <code>.mo</code>, or <code>.l10n.php</code> files.",
            ),
        )
    }

    /// `Language_Pack_Upgrader::async_upgrade()`.
    pub fn async_upgrade<C: UpgradeDbContext>(
        ctx: &mut C,
        is_self_recursion: bool,
        wp_content_dir: &str,
    ) -> Result<bool, ModelError> {
        if is_self_recursion {
            return Ok(false);
        }
        let language_updates = wp_get_translation_updates(ctx)?;
        if language_updates.is_empty() {
            return Ok(false);
        }
        let vcs = crate::wp_automatic_updater::WpAutomaticUpdater::new(wp_content_dir);
        if vcs.is_vcs_checkout(ctx, wp_content_dir) {
            return Ok(false);
        }
        let mut remaining = Vec::new();
        for update in language_updates {
            let autoupdate = match &update {
                Value::Object { properties, .. } => properties
                    .get(&key("autoupdate"))
                    .is_some_and(Value::to_bool),
                Value::Array(a) => a.get(&key("autoupdate")).is_some_and(Value::to_bool),
                _ => false,
            };
            let allowed = apply_filters(
                ctx,
                "async_update_translation",
                Value::Bool(autoupdate),
                std::slice::from_ref(&update),
            )
            .to_bool();
            if allowed {
                remaining.push(update);
            }
        }
        if remaining.is_empty() {
            return Ok(false);
        }
        Err(ModelError::Unsupported(
            "remote Language_Pack_Upgrader::async_upgrade download is disabled offline",
        ))
    }

    /// `Language_Pack_Upgrader::clear_destination()`.
    pub fn clear_destination(
        &self,
        remote_destination: &str,
        wp_lang_dir: &str,
        update_type: &str,
        slug: &str,
        language: &str,
    ) -> Value {
        let dest = trailingslashit_str(remote_destination);
        let lang_dir = trailingslashit_str(wp_lang_dir);
        let mut candidates: Vec<PathBuf> = Vec::new();

        if update_type == "core" {
            for prefix in ["", "admin-", "admin-network-", "continents-cities-"] {
                for ext in [".po", ".mo", ".l10n.php"] {
                    candidates.push(PathBuf::from(format!("{dest}{prefix}{language}{ext}")));
                }
            }
            if let Ok(entries) = std::fs::read_dir(&lang_dir) {
                let want_prefix = format!("{language}-");
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if name.starts_with(&want_prefix) && name.ends_with(".json") {
                        candidates.push(PathBuf::from(format!("{dest}{name}")));
                    }
                }
            }
        } else {
            for ext in [".po", ".mo", ".l10n.php"] {
                candidates.push(PathBuf::from(format!("{dest}{slug}-{language}{ext}")));
            }
            let sub_dir = format!("{lang_dir}{update_type}s/");
            if let Ok(entries) = std::fs::read_dir(&sub_dir) {
                let want_prefix = format!("{slug}-{language}-");
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if name.starts_with(&want_prefix) && name.ends_with(".json") {
                        candidates.push(PathBuf::from(format!("{dest}{name}")));
                    }
                }
            }
        }

        let existing: Vec<PathBuf> = candidates.into_iter().filter(|p| p.exists()).collect();
        if existing.is_empty() {
            return Value::Bool(true);
        }
        for file in existing {
            if std::fs::remove_file(&file).is_err() {
                return wp_error_val(
                    "remove_old_failed",
                    &self.base.string_or("remove_old_failed"),
                    None,
                );
            }
        }
        Value::Bool(true)
    }

    /// `Language_Pack_Upgrader::bulk_upgrade()` local package path (fires `upgrader_process_complete`).
    pub fn bulk_upgrade_local<C: UpgradeDbContext>(
        &mut self,
        ctx: &mut C,
        language_updates: &[LangUpdateOffer],
        wp_lang_dir: &str,
        clear_update_cache: bool,
    ) -> Result<Value, ModelError> {
        self.base.init();
        self.upgrade_strings();
        if language_updates.is_empty() {
            return Ok(Value::Bool(true));
        }

        let _ = std::fs::create_dir_all(wp_lang_dir);
        let mut results = PhpArray::new();
        let mut summary = PhpArray::new();

        for (i, upd) in language_updates.iter().enumerate() {
            let destination = match upd.kind.as_str() {
                "plugin" => format!("{}/plugins", wp_lang_dir.trim_end_matches('/')),
                "theme" => format!("{}/themes", wp_lang_dir.trim_end_matches('/')),
                _ => wp_lang_dir.trim_end_matches('/').to_owned(),
            };
            let _ = std::fs::create_dir_all(&destination);
            let _ = self.clear_destination(
                &destination,
                wp_lang_dir,
                &upd.kind,
                &upd.slug,
                &upd.language,
            );

            let mut hook_extra = PhpArray::new();
            hook_extra.insert(key("language_update_type"), str_val(&upd.kind));

            let run_res = self.base.run(
                ctx,
                &RunOptions {
                    package: upd.package.clone(),
                    destination,
                    clear_destination: false,
                    clear_working: true,
                    abort_if_destination_exists: false,
                    is_multi: true,
                    hook_extra,
                    temp_backup: None,
                },
            )?;
            self.result = run_res.clone();
            results.insert(Key::Int(i as i64), run_res);

            let mut item = PhpArray::new();
            item.insert(key("language"), str_val(&upd.language));
            item.insert(key("type"), str_val(&upd.kind));
            item.insert(
                key("slug"),
                str_val(if upd.slug.is_empty() {
                    "default"
                } else {
                    &upd.slug
                }),
            );
            item.insert(key("version"), str_val(&upd.version));
            summary.insert(Key::Int(i as i64), Value::Array(item));
        }

        let mut extra = PhpArray::new();
        extra.insert(key("action"), str_val("update"));
        extra.insert(key("type"), str_val("translation"));
        extra.insert(key("bulk"), Value::Bool(true));
        extra.insert(key("translations"), Value::Array(summary));
        do_action(
            ctx,
            "upgrader_process_complete",
            &[Value::Null, Value::Array(extra)],
        );

        if clear_update_cache {
            let _ = wprs_options::site_transients::delete(ctx, "update_core")?;
            let _ = wprs_options::site_transients::delete(ctx, "update_plugins")?;
            let _ = wprs_options::site_transients::delete(ctx, "update_themes")?;
        }
        Ok(Value::Array(results))
    }

    /// `Language_Pack_Upgrader::bulk_upgrade()` (local up-to-date path).
    pub fn bulk_upgrade<C: UpgradeDbContext>(
        &mut self,
        ctx: &mut C,
        language_updates: Option<Vec<Value>>,
    ) -> Result<Value, ModelError> {
        self.base.generic_strings();
        self.upgrade_strings();
        let updates = match language_updates {
            Some(v) if !v.is_empty() => v,
            _ => wp_get_translation_updates(ctx)?,
        };
        if updates.is_empty() {
            return Ok(Value::Bool(true));
        }
        Err(ModelError::Unsupported(
            "remote Language_Pack_Upgrader::bulk_upgrade download is disabled offline",
        ))
    }

    /// `Language_Pack_Upgrader::upgrade()`.
    pub fn upgrade<C: UpgradeDbContext>(
        &mut self,
        ctx: &mut C,
        update: Option<Value>,
    ) -> Result<Value, ModelError> {
        let updates = update.map(|u| vec![u]);
        let results = self.bulk_upgrade(ctx, updates)?;
        match results {
            Value::Array(a) => Ok(a.get(&Key::Int(0)).cloned().unwrap_or(Value::Null)),
            other => Ok(other),
        }
    }
}

/// `Language_Pack_Upgrader_Skin::bulk_footer()` — applies `update_translations_complete_actions`.
pub fn language_pack_skin_complete_actions<C: UpgradeDbContext>(
    ctx: &mut C,
    update_actions: PhpArray,
) -> Value {
    apply_filters(
        ctx,
        "update_translations_complete_actions",
        Value::Array(update_actions),
        &[],
    )
}

/// `Plugin_Upgrader_Skin::after()` — applies `update_plugin_complete_actions`.
pub fn plugin_skin_complete_actions<C: UpgradeDbContext>(
    ctx: &mut C,
    update_actions: PhpArray,
    plugin: &str,
) -> Value {
    apply_filters(
        ctx,
        "update_plugin_complete_actions",
        Value::Array(update_actions),
        &[str_val(plugin)],
    )
}

/// `Theme_Upgrader_Skin::after()` — applies `update_theme_complete_actions`.
pub fn theme_skin_complete_actions<C: UpgradeDbContext>(
    ctx: &mut C,
    update_actions: PhpArray,
    theme: &str,
) -> Value {
    apply_filters(
        ctx,
        "update_theme_complete_actions",
        Value::Array(update_actions),
        &[str_val(theme)],
    )
}
