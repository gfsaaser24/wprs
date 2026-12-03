//! Direct port of `wp-admin/includes/class-file-upload-upgrader.php`.

use std::path::Path;
use wprs_formatting::strings::sanitize_file_name;
use wprs_php::{Key, PhpArray, Value};

use crate::Ctx;
use crate::admin::file_ops::wp_handle_upload;
use crate::admin::filesystem_direct::wp_zip_file_is_valid;

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn is_empty_val(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Bool(b) => !b,
        Value::Int(n) => *n == 0,
        Value::Float(f) => *f == 0.0,
        Value::String(s) => s.is_empty() || s == b"0",
        Value::Array(a) => a.is_empty(),
        Value::Object { .. } => false,
    }
}

fn is_php_numeric(v: &Value) -> bool {
    match v {
        Value::Int(_) | Value::Float(_) => true,
        Value::String(b) => {
            let s = String::from_utf8_lossy(b);
            let t = s.trim();
            !t.is_empty() && t.parse::<f64>().is_ok()
        }
        _ => false,
    }
}

/// `wp-admin/includes/class-file-upload-upgrader.php::File_Upload_Upgrader`.
#[derive(Debug, Clone)]
pub struct FileUploadUpgrader {
    pub package: Vec<u8>,
    pub filename: Vec<u8>,
    pub id: i64,
}

impl FileUploadUpgrader {
    /// `File_Upload_Upgrader::__construct( $form, $urlholder )`.
    ///
    /// Returns `Err(message)` where PHP calls `wp_die( $message )`.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        ctx: &mut Ctx,
        form: &str,
        urlholder: &str,
        files: &PhpArray,
        get: &PhpArray,
        upload_path: &[u8],
        upload_url: &[u8],
        abspath: &[u8],
        admin_base_url: &str,
    ) -> Result<Self, String> {
        let form_file_name_empty = files
            .get_bytes(form.as_bytes())
            .and_then(|v| match v {
                Value::Array(a) => a.get_bytes(b"name"),
                _ => None,
            })
            .is_none_or(is_empty_val);

        let urlholder_empty = get.get_bytes(urlholder.as_bytes()).is_none_or(is_empty_val);

        if form_file_name_empty && urlholder_empty {
            return Err("Please select a file".to_owned());
        }

        if !files.is_empty() {
            let file_val = files
                .get_bytes(form.as_bytes())
                .cloned()
                .unwrap_or(Value::Array(PhpArray::new()));

            let mut overrides = PhpArray::new();
            overrides.insert(key("test_form"), Value::Bool(false));
            overrides.insert(key("test_type"), Value::Bool(false));

            let uploaded = wp_handle_upload(
                ctx,
                &file_val,
                &Value::Array(overrides),
                None,
                upload_path,
                upload_url,
                abspath,
            );

            let Value::Array(file_arr) = uploaded else {
                return Err("Upload failed.".to_owned());
            };

            if let Some(err) = file_arr.get_bytes(b"error") {
                return Err(String::from_utf8_lossy(&err.to_string_bytes()).into_owned());
            }

            let file_path = file_arr
                .get_bytes(b"file")
                .map(Value::to_string_bytes)
                .unwrap_or_default();
            let file_url = file_arr
                .get_bytes(b"url")
                .map(Value::to_string_bytes)
                .unwrap_or_default();
            let file_type = file_arr
                .get_bytes(b"type")
                .map(Value::to_string_bytes)
                .unwrap_or_default();

            if form == "pluginzip" || form == "themezip" {
                let valid = wp_zip_file_is_valid(ctx, &file_path);
                if matches!(valid, Value::Bool(false) | Value::Null | Value::Int(0)) {
                    let _ = std::fs::remove_file(String::from_utf8_lossy(&file_path).as_ref());

                    if form == "pluginzip" {
                        let plugins_page = format!(
                            "<a href=\"{}plugin-install.php\">Return to the Plugin Installer</a>",
                            admin_base_url
                        );
                        return Err(format!("Incompatible Archive.<br />{plugins_page}"));
                    }
                    if form == "themezip" {
                        let themes_page = format!(
                            "<a href=\"{}theme-install.php\" target=\"_parent\">Return to the Theme Installer</a>",
                            admin_base_url
                        );
                        return Err(format!("Incompatible Archive.<br />{themes_page}"));
                    }
                }
            }

            let filename = match &file_val {
                Value::Array(a) => a
                    .get_bytes(b"name")
                    .map(Value::to_string_bytes)
                    .unwrap_or_default(),
                _ => Vec::new(),
            };

            let mut attachment = PhpArray::new();
            attachment.insert(key("post_title"), Value::String(filename.clone()));
            attachment.insert(key("post_content"), Value::String(file_url.clone()));
            attachment.insert(key("post_mime_type"), Value::String(file_type));
            attachment.insert(key("guid"), Value::String(file_url));
            attachment.insert(key("context"), text("upgrader"));
            attachment.insert(key("post_status"), text("private"));

            let id = wprs_rest::media_writes::wp_insert_attachment_array(
                ctx,
                &attachment,
                &file_path,
                0,
            )
            .map_err(|e| format!("{e:?}"))?;

            let mut cron_args = PhpArray::new();
            cron_args.insert(Key::Int(0), Value::Int(id));
            let now = wprs_auth::cookie::AuthContext::now(ctx);
            let _ = crate::cron_api::wp_schedule_single_event(
                ctx,
                Value::Int(now + 7200),
                text("upgrader_scheduled_cleanup"),
                Value::Array(cron_args),
                false,
            );

            Ok(Self {
                package: file_path,
                filename,
                id,
            })
        } else if let Some(val) = get.get_bytes(urlholder.as_bytes())
            && is_php_numeric(val)
        {
            let id = val.to_int();
            let prefix = ctx.database.prefix().to_owned();
            let rows = ctx
                .database
                .query_rows(
                    &mut ctx.connection,
                    &format!("SELECT ID, post_title FROM {prefix}posts WHERE ID = {id} LIMIT 1"),
                )
                .map_err(|e| format!("{e:?}"))?;
            let Some(row) = rows.into_iter().next() else {
                return Err("Please select a file".to_owned());
            };
            let title = row
                .into_iter()
                .nth(1)
                .and_then(|(_, v)| v)
                .unwrap_or_default();
            let package = match wprs_rest::media_writes::get_attached_file(ctx, id) {
                Ok(Some(p)) => p.into_os_string().into_encoded_bytes(),
                Ok(None) => Vec::new(),
                Err(_) => {
                    let meta_rows = ctx
                        .database
                        .query_rows(
                            &mut ctx.connection,
                            &format!(
                                "SELECT meta_value FROM {prefix}postmeta WHERE post_id = {id} AND meta_key = '_wp_attached_file' ORDER BY meta_id LIMIT 1"
                            ),
                        )
                        .map_err(|e| format!("{e:?}"))?;
                    let raw_file = meta_rows
                        .into_iter()
                        .next()
                        .and_then(|r| r.into_iter().next())
                        .and_then(|(_, v)| v)
                        .unwrap_or_default();
                    if raw_file.is_empty() || raw_file.starts_with(b"/") {
                        raw_file
                    } else if !upload_path.is_empty() {
                        let mut p = upload_path.to_vec();
                        if !p.ends_with(b"/") {
                            p.push(b'/');
                        }
                        p.extend_from_slice(&raw_file);
                        p
                    } else {
                        raw_file
                    }
                }
            };

            Ok(Self {
                package,
                filename: title,
                id,
            })
        } else {
            let raw = get
                .get_bytes(urlholder.as_bytes())
                .map(Value::to_string_bytes)
                .unwrap_or_default();
            let filename = sanitize_file_name(ctx, &raw, "en_US", &[], &[])
                .map(|v| v.to_string_bytes())
                .unwrap_or(raw);
            let basedir_str = String::from_utf8_lossy(upload_path);
            let fname_str = String::from_utf8_lossy(&filename);
            let pkg_str = format!("{basedir_str}/{fname_str}");

            let real_pkg = std::fs::canonicalize(&pkg_str).ok();
            let real_base = std::fs::canonicalize(basedir_str.as_ref()).ok();
            let valid_path = match (real_pkg, real_base) {
                (Some(p), Some(b)) => p
                    .to_string_lossy()
                    .starts_with(b.to_string_lossy().as_ref()),
                _ => false,
            };
            if !valid_path {
                return Err("Please select a file".to_owned());
            }

            Ok(Self {
                package: pkg_str.into_bytes(),
                filename,
                id: 0,
            })
        }
    }

    /// `File_Upload_Upgrader::cleanup(): bool`.
    pub fn cleanup(&self, ctx: &mut Ctx) -> bool {
        if self.id != 0 {
            let _ = wprs_rest::media_writes::wp_delete_attachment(ctx, self.id);
            true
        } else {
            let pkg = String::from_utf8_lossy(&self.package);
            if Path::new(pkg.as_ref()).exists() {
                std::fs::remove_file(pkg.as_ref()).is_ok()
            } else {
                true
            }
        }
    }
}
