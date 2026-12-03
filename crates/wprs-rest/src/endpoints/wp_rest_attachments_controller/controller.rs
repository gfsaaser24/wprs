//! Direct port of `WP_REST_Attachments_Controller` from pinned WordPress 7.1.4:
//! `wp-includes/rest-api/endpoints/class-wp-rest-attachments-controller.php`.

use crate::media_writes;
use crate::url::rest_url;
use crate::{RestContext, RestError, auth_required_code, can};
use std::path::{Path, PathBuf};
use wprs_db::Field;
use wprs_hooks::{apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::Row;

/// `WP_REST_Attachments_Controller::IMAGE_SIZE_SOURCE_ORIGINAL`.
pub const IMAGE_SIZE_SOURCE_ORIGINAL: &str = "source_original";
/// `WP_REST_Attachments_Controller::META_KEY_SOURCE_IMAGE`.
pub const META_KEY_SOURCE_IMAGE: &str = "source_image";
/// `WP_REST_Attachments_Controller::META_KEY_SIDELOAD_FILE_NAME`.
pub const META_KEY_SIDELOAD_FILE_NAME: &str = "_wp_sideloaded_file";

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn bytes(b: &[u8]) -> Value {
    Value::String(b.to_vec())
}

fn put(arr: &mut PhpArray, k: &str, v: Value) {
    arr.insert(key(k), v);
}

fn list_str(items: &[&str]) -> Value {
    let mut arr = PhpArray::new();
    for (i, s) in items.iter().enumerate() {
        arr.insert(Key::Int(i as i64), text(s));
    }
    Value::Array(arr)
}

fn empty_stdclass() -> Value {
    Value::Object {
        class: "stdClass".into(),
        properties: PhpArray::new(),
    }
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

fn wp_error(code: &str, message: &str, data: Option<Value>) -> Value {
    let mut errors = PhpArray::new();
    let mut msgs = PhpArray::new();
    msgs.insert(Key::Int(0), text(message));
    put(&mut errors, code, Value::Array(msgs));

    let mut error_data = PhpArray::new();
    if let Some(d) = data {
        put(&mut error_data, code, d);
    }

    let mut props = PhpArray::new();
    put(&mut props, "errors", Value::Array(errors));
    put(&mut props, "error_data", Value::Array(error_data));
    Value::Object {
        class: "WP_Error".into(),
        properties: props,
    }
}

fn is_wp_error(v: &Value) -> bool {
    matches!(v, Value::Object { class, .. } if class == "WP_Error")
}

fn error_status_data(status: u16) -> Value {
    let mut d = PhpArray::new();
    put(&mut d, "status", Value::Int(i64::from(status)));
    Value::Array(d)
}

fn req_get<'a>(req: &'a PhpArray, k: &str) -> Option<&'a Value> {
    req.get_bytes(k.as_bytes())
        .filter(|v| !matches!(v, Value::Null))
}

fn wp_basename_str(path: &str) -> String {
    let p = path.trim_end_matches(['/', '\\']);
    p.rsplit(['/', '\\']).next().unwrap_or(p).to_string()
}

fn normalize_path(path: &str) -> String {
    let mut s = path.replace('\\', "/");
    while s.contains("//") {
        s = s.replace("//", "/");
    }
    s
}

fn dirname_php(path: &str) -> String {
    let p = path.trim_end_matches('/');
    match p.rfind('/') {
        Some(0) => "/".to_string(),
        Some(pos) => p[..pos].to_string(),
        None => ".".to_string(),
    }
}

fn row_field(row: &Row, col: &str) -> Vec<u8> {
    row.iter()
        .find(|(k, _)| k == col)
        .and_then(|(_, v)| v.clone())
        .unwrap_or_default()
}

fn row_str(row: &Row, col: &str) -> String {
    String::from_utf8_lossy(&row_field(row, col)).into_owned()
}

fn row_int(row: &Row, col: &str) -> i64 {
    Value::String(row_field(row, col)).to_int()
}

fn row_to_wp_post(row: &Row) -> Value {
    let mut props = PhpArray::new();
    put(&mut props, "ID", Value::Int(row_int(row, "ID")));
    for col in [
        "post_author",
        "post_date",
        "post_date_gmt",
        "post_content",
        "post_title",
        "post_excerpt",
        "post_status",
        "comment_status",
        "ping_status",
        "post_password",
        "post_name",
        "to_ping",
        "pinged",
        "post_modified",
        "post_modified_gmt",
        "post_content_filtered",
        "guid",
        "post_type",
        "post_mime_type",
        "comment_count",
    ] {
        put(&mut props, col, bytes(&row_field(row, col)));
    }
    put(
        &mut props,
        "post_parent",
        Value::Int(row_int(row, "post_parent")),
    );
    put(
        &mut props,
        "menu_order",
        Value::Int(row_int(row, "menu_order")),
    );
    put(&mut props, "filter", text("raw"));
    Value::Object {
        class: "WP_Post".into(),
        properties: props,
    }
}

fn get_post_row<C: RestContext>(ctx: &mut C, id: i64) -> Result<Option<Row>, RestError> {
    if id <= 0 {
        return Ok(None);
    }
    let prefix = ctx.table_prefix();
    let rows = ctx.query_rows(&format!(
        "SELECT * FROM {prefix}posts WHERE ID = {id} LIMIT 1"
    ))?;
    Ok(rows.into_iter().next())
}

fn get_post_meta_values<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
    meta_key: &str,
) -> Result<Vec<Vec<u8>>, RestError> {
    let prefix = ctx.table_prefix();
    let quoted = String::from_utf8_lossy(&wprs_db::esc_sql(meta_key.as_bytes())).into_owned();
    Ok(ctx.query_column(&format!(
        "SELECT meta_value FROM {prefix}postmeta WHERE post_id = {post_id} AND meta_key = '{quoted}' ORDER BY meta_id"
    ))?)
}

fn get_post_meta_single<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
    meta_key: &str,
) -> Result<Option<Vec<u8>>, RestError> {
    Ok(get_post_meta_values(ctx, post_id, meta_key)?
        .into_iter()
        .next())
}

fn add_post_meta_raw<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
    meta_key: &str,
    meta_value: &[u8],
) -> Result<(), RestError> {
    ctx.insert_row(
        "postmeta",
        &[
            ("post_id", Field::Int(post_id)),
            ("meta_key", Field::text(meta_key)),
            ("meta_value", Field::Text(meta_value.to_vec())),
        ],
    )
    .map_err(|e| RestError::Unsupported(e.to_string()))?;
    Ok(())
}

fn update_post_meta_raw<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
    meta_key: &str,
    meta_value: &[u8],
) -> Result<(), RestError> {
    let prefix = ctx.table_prefix();
    let k = String::from_utf8_lossy(&wprs_db::esc_sql(meta_key.as_bytes())).into_owned();
    let v = String::from_utf8_lossy(&wprs_db::esc_sql(meta_value)).into_owned();
    let existing = ctx.query_column(&format!(
        "SELECT meta_id FROM {prefix}postmeta WHERE post_id = {post_id} AND meta_key = '{k}' LIMIT 1"
    ))?;
    if existing.is_empty() {
        add_post_meta_raw(ctx, post_id, meta_key, meta_value)?;
    } else {
        ctx.query_column(&format!(
            "UPDATE {prefix}postmeta SET meta_value = '{v}' WHERE post_id = {post_id} AND meta_key = '{k}'"
        ))?;
    }
    Ok(())
}

fn delete_post_meta_val<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
    meta_key: &str,
    meta_value: Option<&[u8]>,
) -> Result<(), RestError> {
    let prefix = ctx.table_prefix();
    let k = String::from_utf8_lossy(&wprs_db::esc_sql(meta_key.as_bytes())).into_owned();
    if let Some(val) = meta_value {
        let v = String::from_utf8_lossy(&wprs_db::esc_sql(val)).into_owned();
        ctx.query_column(&format!(
            "DELETE FROM {prefix}postmeta WHERE post_id = {post_id} AND meta_key = '{k}' AND meta_value = '{v}'"
        ))?;
    } else {
        ctx.query_column(&format!(
            "DELETE FROM {prefix}postmeta WHERE post_id = {post_id} AND meta_key = '{k}'"
        ))?;
    }
    Ok(())
}

fn get_attachment_metadata_value<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
) -> Result<Option<Value>, RestError> {
    Ok(
        get_post_meta_single(ctx, post_id, "_wp_attachment_metadata")?
            .map(|raw| wprs_php::storage::decode_stored(&raw)),
    )
}

fn get_attached_file_meta<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
) -> Result<Option<String>, RestError> {
    Ok(get_post_meta_single(ctx, post_id, "_wp_attached_file")?
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .filter(|s| !s.is_empty()))
}

fn get_attached_file_path_with_base<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
    uploads_basedir: Option<&Path>,
) -> Result<Option<String>, RestError> {
    let Some(file) = get_attached_file_meta(ctx, post_id)? else {
        return Ok(None);
    };
    if file.starts_with('/') || (file.len() >= 2 && file.as_bytes()[1] == b':') {
        return Ok(Some(file));
    }
    if let Some(base) = uploads_basedir {
        return Ok(Some(format!(
            "{}/{}",
            base.to_string_lossy().trim_end_matches('/'),
            file.trim_start_matches('/')
        )));
    }
    if let Some(base) = ctx.uploads_basedir() {
        return Ok(Some(format!(
            "{}/{}",
            base.to_string_lossy().trim_end_matches('/'),
            file.trim_start_matches('/')
        )));
    }
    Ok(Some(file))
}

fn wp_attachment_is_kind<C: RestContext>(
    ctx: &mut C,
    kind: &str,
    row: &Row,
) -> Result<bool, RestError> {
    let id = row_int(row, "ID");
    let mime = row_str(row, "post_mime_type");
    let attached = get_attached_file_meta(ctx, id)?.unwrap_or_default();
    let ext = attached
        .rsplit('.')
        .next()
        .filter(|_| attached.contains('.'))
        .unwrap_or("")
        .to_ascii_lowercase();
    let ok = match kind {
        "image" => {
            mime.starts_with("image/")
                || matches!(
                    ext.as_str(),
                    "jpg" | "jpeg" | "jpe" | "gif" | "png" | "webp" | "avif" | "heic" | "heif"
                )
        }
        "audio" => {
            mime.starts_with("audio/")
                || matches!(ext.as_str(), "mp3" | "ogg" | "flac" | "m4a" | "wav")
        }
        "video" => {
            mime.starts_with("video/")
                || matches!(ext.as_str(), "mp4" | "m4v" | "webm" | "ogv" | "flv")
        }
        "pdf" => mime == "application/pdf" || ext == "pdf",
        _ => false,
    };
    Ok(ok)
}

fn wp_image_editor_supports_mime(mime: &str) -> bool {
    matches!(
        mime,
        "image/jpeg" | "image/png" | "image/gif" | "image/webp" | "image/avif"
    )
}

fn allowed_mimes<C: RestContext>(ctx: &mut C) -> PhpArray {
    let unfiltered = can(ctx, b"unfiltered_html", &[]).unwrap_or(false);
    match wprs_hooks::get_allowed_mime_types(
        ctx,
        wprs_media::mime::MIME_TYPES,
        unfiltered,
        Value::Null,
    ) {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    }
}

fn check_filetype_ext<C: RestContext>(
    ctx: &mut C,
    filename: &str,
) -> (Option<String>, Option<String>) {
    let allowed = allowed_mimes(ctx);
    let lower = filename.to_ascii_lowercase();
    for (k, v) in allowed.iter() {
        let exts_s = match k {
            Key::String(b) => String::from_utf8_lossy(b).into_owned(),
            Key::Int(n) => n.to_string(),
        };
        let mime_s = String::from_utf8_lossy(&v.to_string_bytes()).into_owned();
        for ext in exts_s.split('|') {
            if lower.ends_with(&format!(".{ext}")) {
                return (Some(ext.to_string()), Some(mime_s));
            }
        }
    }
    (None, None)
}

fn is_valid_image_bytes(data: &[u8]) -> Option<(i64, i64, &'static str)> {
    // PNG
    if data.len() >= 24 && &data[..8] == b"\x89PNG\r\n\x1a\n" {
        let w = u32::from_be_bytes([data[16], data[17], data[18], data[19]]) as i64;
        let h = u32::from_be_bytes([data[20], data[21], data[22], data[23]]) as i64;
        if w > 0 && h > 0 {
            return Some((w, h, "image/png"));
        }
    }
    // GIF
    if data.len() >= 10 && (&data[..6] == b"GIF87a" || &data[..6] == b"GIF89a") {
        let w = u16::from_le_bytes([data[6], data[7]]) as i64;
        let h = u16::from_le_bytes([data[8], data[9]]) as i64;
        if w > 0 && h > 0 {
            return Some((w, h, "image/gif"));
        }
    }
    // BMP
    if data.len() >= 26 && &data[..2] == b"BM" {
        let w = i32::from_le_bytes([data[18], data[19], data[20], data[21]]).unsigned_abs() as i64;
        let h = i32::from_le_bytes([data[22], data[23], data[24], data[25]]).unsigned_abs() as i64;
        if w > 0 && h > 0 {
            return Some((w, h, "image/bmp"));
        }
    }
    // JPEG (SOF0/SOF2)
    if data.len() >= 4 && data[0] == 0xFF && data[1] == 0xD8 {
        let mut i = 2;
        while i + 9 < data.len() {
            if data[i] != 0xFF {
                i += 1;
                continue;
            }
            let marker = data[i + 1];
            if marker == 0xC0 || marker == 0xC2 {
                let h = u16::from_be_bytes([data[i + 5], data[i + 6]]) as i64;
                let w = u16::from_be_bytes([data[i + 7], data[i + 8]]) as i64;
                if w > 0 && h > 0 {
                    return Some((w, h, "image/jpeg"));
                }
                break;
            }
            if marker == 0xD9 || marker == 0xDA {
                break;
            }
            if i + 3 < data.len() {
                let len = u16::from_be_bytes([data[i + 2], data[i + 3]]) as usize;
                if len < 2 {
                    break;
                }
                i += 2 + len;
            } else {
                break;
            }
        }
    }
    None
}

/// Port of `WP_REST_Attachments_Controller`.
pub struct WpRestAttachmentsController {
    pub post_type: String,
    pub namespace: String,
    pub rest_base: String,
    pub allow_batch: bool,
    pub schema: Option<PhpArray>,
}

impl Default for WpRestAttachmentsController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestAttachmentsController {
    pub fn new() -> Self {
        Self {
            post_type: "attachment".to_string(),
            namespace: "wp/v2".to_string(),
            rest_base: "media".to_string(),
            allow_batch: false,
            schema: None,
        }
    }

    /// `WP_REST_Attachments_Controller::register_routes()`.
    pub fn register_routes(&self, client_side_media_processing: bool) -> Vec<String> {
        let mut routes = vec![
            format!("/{}/{}", self.namespace, self.rest_base),
            format!("/{}/{}/(?P<id>[\\d]+)", self.namespace, self.rest_base),
            format!(
                "/{}/{}/(?P<id>[\\d]+)/post-process",
                self.namespace, self.rest_base
            ),
            format!("/{}/{}/(?P<id>[\\d]+)/edit", self.namespace, self.rest_base),
        ];
        if client_side_media_processing {
            routes.push(format!(
                "/{}/{}/(?P<id>[\\d]+)/sideload",
                self.namespace, self.rest_base
            ));
            routes.push(format!(
                "/{}/{}/(?P<id>[\\d]+)/finalize",
                self.namespace, self.rest_base
            ));
        }
        routes
    }

    /// `WP_REST_Attachments_Controller::get_media_types()`.
    pub fn get_media_types<C: RestContext>(&self, ctx: &mut C) -> PhpArray {
        let mut media_types = PhpArray::new();
        for (_ext, mime_val) in allowed_mimes(ctx).iter() {
            let mime = String::from_utf8_lossy(&mime_val.to_string_bytes()).into_owned();
            let category = mime.split('/').next().unwrap_or("").to_string();
            let k = key(&category);
            let mut bucket = match media_types.get(&k) {
                Some(Value::Array(a)) => a.clone(),
                _ => PhpArray::new(),
            };
            let idx = bucket.iter().count() as i64;
            bucket.insert(Key::Int(idx), text(&mime));
            media_types.insert(k, Value::Array(bucket));
        }
        media_types
    }

    /// `WP_REST_Attachments_Controller::get_collection_params()`.
    pub fn get_collection_params<C: RestContext>(&self, ctx: &mut C) -> PhpArray {
        let mut params = PhpArray::new();

        let mut context = PhpArray::new();
        put(&mut context, "default", text("view"));
        put(&mut params, "context", Value::Array(context));

        let mut status = PhpArray::new();
        put(&mut status, "default", text("inherit"));
        put(
            &mut status,
            "description",
            text("Limit result set to posts assigned one or more statuses."),
        );
        put(&mut status, "type", text("array"));
        let mut status_items = PhpArray::new();
        put(
            &mut status_items,
            "enum",
            list_str(&["inherit", "private", "trash"]),
        );
        put(&mut status_items, "type", text("string"));
        put(&mut status, "items", Value::Array(status_items));
        put(&mut params, "status", Value::Array(status));

        let mt_map = self.get_media_types(ctx);
        let mut mt_keys = PhpArray::new();
        for (i, (k, _)) in mt_map.iter().enumerate() {
            let s = match k {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(n) => n.to_string(),
            };
            mt_keys.insert(Key::Int(i as i64), text(&s));
        }

        let mut media_type = PhpArray::new();
        put(&mut media_type, "default", Value::Null);
        put(
            &mut media_type,
            "description",
            text("Limit result set to attachments of a particular media type or media types."),
        );
        put(&mut media_type, "type", text("array"));
        let mut mt_items = PhpArray::new();
        put(&mut mt_items, "type", text("string"));
        put(&mut mt_items, "enum", Value::Array(mt_keys));
        put(&mut media_type, "items", Value::Array(mt_items));
        put(&mut params, "media_type", Value::Array(media_type));

        let mut mime_type = PhpArray::new();
        put(&mut mime_type, "default", Value::Null);
        put(
            &mut mime_type,
            "description",
            text("Limit result set to attachments of a particular MIME type or MIME types."),
        );
        put(&mut mime_type, "type", text("array"));
        let mut mime_items = PhpArray::new();
        put(&mut mime_items, "type", text("string"));
        put(&mut mime_type, "items", Value::Array(mime_items));
        put(&mut params, "mime_type", Value::Array(mime_type));

        params
    }

    /// `WP_REST_Attachments_Controller::get_item_schema()`.
    pub fn get_item_schema<C: RestContext>(&mut self, ctx: &mut C) -> Result<PhpArray, RestError> {
        if let Some(ref s) = self.schema {
            return Ok(s.clone());
        }
        let mut schema = PhpArray::new();
        put(
            &mut schema,
            "$schema",
            text("http://json-schema.org/draft-04/schema#"),
        );
        put(&mut schema, "title", text("attachment"));
        put(&mut schema, "type", text("object"));

        let mut props = PhpArray::new();

        // Attachment-specific properties matching class-wp-rest-attachments-controller.php
        let mut alt_text = PhpArray::new();
        put(
            &mut alt_text,
            "description",
            text("Alternative text to display when attachment is not displayed."),
        );
        put(&mut alt_text, "type", text("string"));
        put(
            &mut alt_text,
            "context",
            list_str(&["view", "edit", "embed"]),
        );
        put(&mut props, "alt_text", Value::Array(alt_text));

        let mut caption = PhpArray::new();
        put(&mut caption, "description", text("The attachment caption."));
        put(&mut caption, "type", text("object"));
        put(
            &mut caption,
            "context",
            list_str(&["view", "edit", "embed"]),
        );
        let mut cap_props = PhpArray::new();
        let mut cap_raw = PhpArray::new();
        put(
            &mut cap_raw,
            "description",
            text("Caption for the attachment, as it exists in the database."),
        );
        put(&mut cap_raw, "type", text("string"));
        put(&mut cap_raw, "context", list_str(&["edit"]));
        put(&mut cap_props, "raw", Value::Array(cap_raw));
        let mut cap_ren = PhpArray::new();
        put(
            &mut cap_ren,
            "description",
            text("HTML caption for the attachment, transformed for display."),
        );
        put(&mut cap_ren, "type", text("string"));
        put(
            &mut cap_ren,
            "context",
            list_str(&["view", "edit", "embed"]),
        );
        put(&mut cap_ren, "readonly", Value::Bool(true));
        put(&mut cap_props, "rendered", Value::Array(cap_ren));
        put(&mut caption, "properties", Value::Array(cap_props));
        put(&mut props, "caption", Value::Array(caption));

        let mut description = PhpArray::new();
        put(
            &mut description,
            "description",
            text("The attachment description."),
        );
        put(&mut description, "type", text("object"));
        put(&mut description, "context", list_str(&["view", "edit"]));
        let mut desc_props = PhpArray::new();
        let mut desc_raw = PhpArray::new();
        put(
            &mut desc_raw,
            "description",
            text("Description for the attachment, as it exists in the database."),
        );
        put(&mut desc_raw, "type", text("string"));
        put(&mut desc_raw, "context", list_str(&["edit"]));
        put(&mut desc_props, "raw", Value::Array(desc_raw));
        let mut desc_ren = PhpArray::new();
        put(
            &mut desc_ren,
            "description",
            text("HTML description for the attachment, transformed for display."),
        );
        put(&mut desc_ren, "type", text("string"));
        put(&mut desc_ren, "context", list_str(&["view", "edit"]));
        put(&mut desc_ren, "readonly", Value::Bool(true));
        put(&mut desc_props, "rendered", Value::Array(desc_ren));
        put(&mut description, "properties", Value::Array(desc_props));
        put(&mut props, "description", Value::Array(description));

        let mut media_type = PhpArray::new();
        put(&mut media_type, "description", text("Attachment type."));
        put(&mut media_type, "type", text("string"));
        put(&mut media_type, "enum", list_str(&["image", "file"]));
        put(
            &mut media_type,
            "context",
            list_str(&["view", "edit", "embed"]),
        );
        put(&mut media_type, "readonly", Value::Bool(true));
        put(&mut props, "media_type", Value::Array(media_type));

        let mut mime_type = PhpArray::new();
        put(
            &mut mime_type,
            "description",
            text("The attachment MIME type."),
        );
        put(&mut mime_type, "type", text("string"));
        put(
            &mut mime_type,
            "context",
            list_str(&["view", "edit", "embed"]),
        );
        put(&mut mime_type, "readonly", Value::Bool(true));
        put(&mut props, "mime_type", Value::Array(mime_type));

        let mut media_details = PhpArray::new();
        put(
            &mut media_details,
            "description",
            text("Details about the media file, specific to its type."),
        );
        put(&mut media_details, "type", text("object"));
        put(
            &mut media_details,
            "context",
            list_str(&["view", "edit", "embed"]),
        );
        put(&mut media_details, "readonly", Value::Bool(true));
        put(&mut props, "media_details", Value::Array(media_details));

        let mut post_prop = PhpArray::new();
        put(
            &mut post_prop,
            "description",
            text("The ID for the associated post of the attachment."),
        );
        put(&mut post_prop, "type", text("integer"));
        put(&mut post_prop, "context", list_str(&["view", "edit"]));
        put(&mut props, "post", Value::Array(post_prop));

        let mut source_url = PhpArray::new();
        put(
            &mut source_url,
            "description",
            text("URL to the original attachment file."),
        );
        put(&mut source_url, "type", text("string"));
        put(&mut source_url, "format", text("uri"));
        put(
            &mut source_url,
            "context",
            list_str(&["view", "edit", "embed"]),
        );
        put(&mut source_url, "readonly", Value::Bool(true));
        put(&mut props, "source_url", Value::Array(source_url));

        let mut missing_sizes = PhpArray::new();
        put(
            &mut missing_sizes,
            "description",
            text("List of the missing image sizes of the attachment."),
        );
        put(&mut missing_sizes, "type", text("array"));
        let mut ms_items = PhpArray::new();
        put(&mut ms_items, "type", text("string"));
        put(&mut missing_sizes, "items", Value::Array(ms_items));
        put(&mut missing_sizes, "context", list_str(&["edit"]));
        put(&mut missing_sizes, "readonly", Value::Bool(true));
        put(
            &mut props,
            "missing_image_sizes",
            Value::Array(missing_sizes),
        );

        let mut filename = PhpArray::new();
        put(
            &mut filename,
            "description",
            text("Original attachment file name."),
        );
        put(&mut filename, "type", text("string"));
        put(&mut filename, "context", list_str(&["view", "edit"]));
        put(&mut filename, "readonly", Value::Bool(true));
        put(&mut props, "filename", Value::Array(filename));

        let mut filesize = PhpArray::new();
        put(
            &mut filesize,
            "description",
            text("Attachment file size in bytes."),
        );
        put(&mut filesize, "type", list_str(&["integer", "null"]));
        put(&mut filesize, "context", list_str(&["view", "edit"]));
        put(&mut filesize, "readonly", Value::Bool(true));
        put(&mut props, "filesize", Value::Array(filesize));

        let mut exif = PhpArray::new();
        put(
            &mut exif,
            "description",
            text(
                "EXIF orientation value. Values 1-8 follow the EXIF specification, where 1 means no rotation needed.",
            ),
        );
        put(&mut exif, "type", text("integer"));
        put(&mut exif, "context", list_str(&["edit"]));
        put(&mut exif, "readonly", Value::Bool(true));
        put(&mut props, "exif_orientation", Value::Array(exif));

        let mut size_quality_props = PhpArray::new();
        for s in media_writes::registered_subsizes(ctx)? {
            let mut sq = PhpArray::new();
            put(&mut sq, "type", text("integer"));
            put(&mut sq, "minimum", Value::Int(1));
            put(&mut sq, "maximum", Value::Int(100));
            put(&mut size_quality_props, &s.name, Value::Array(sq));
        }
        let mut img_q = PhpArray::new();
        put(
            &mut img_q,
            "description",
            text(
                "Encode quality (1-100) from the wp_editor_set_quality filter, resolved against the output MIME type. The \"default\" value applies to the full-size image; \"sizes\" lists per-registered-size overrides where the filtered value differs from \"default\".",
            ),
        );
        put(&mut img_q, "type", text("object"));
        put(&mut img_q, "context", list_str(&["edit"]));
        put(&mut img_q, "readonly", Value::Bool(true));
        let mut img_q_props = PhpArray::new();
        let mut q_def = PhpArray::new();
        put(&mut q_def, "type", text("integer"));
        put(&mut q_def, "minimum", Value::Int(1));
        put(&mut q_def, "maximum", Value::Int(100));
        put(&mut img_q_props, "default", Value::Array(q_def));
        let mut q_sizes = PhpArray::new();
        put(&mut q_sizes, "type", text("object"));
        put(&mut q_sizes, "properties", Value::Array(size_quality_props));
        put(&mut img_q_props, "sizes", Value::Array(q_sizes));
        put(&mut img_q, "properties", Value::Array(img_q_props));
        put(&mut props, "image_quality", Value::Array(img_q));

        let mut out_fmt = PhpArray::new();
        put(
            &mut out_fmt,
            "description",
            text(
                "The output MIME type this image should be converted to, based on the image_editor_output_format filter. Null if no conversion is needed.",
            ),
        );
        put(&mut out_fmt, "type", list_str(&["string", "null"]));
        put(&mut out_fmt, "context", list_str(&["edit"]));
        put(&mut out_fmt, "readonly", Value::Bool(true));
        put(&mut props, "image_output_format", Value::Array(out_fmt));

        let mut prog = PhpArray::new();
        put(
            &mut prog,
            "description",
            text("Whether to use progressive/interlaced encoding when saving this image."),
        );
        put(&mut prog, "type", text("boolean"));
        put(&mut prog, "context", list_str(&["edit"]));
        put(&mut prog, "readonly", Value::Bool(true));
        put(&mut props, "image_save_progressive", Value::Array(prog));

        put(&mut schema, "properties", Value::Array(props));
        self.schema = Some(schema.clone());
        Ok(schema)
    }

    /// `WP_REST_Attachments_Controller::get_endpoint_args_for_item_schema()`.
    pub fn get_endpoint_args_for_item_schema(&self, method: &str) -> PhpArray {
        let mut args = PhpArray::new();
        if method != "POST" {
            return args;
        }
        let mut gen_sub = PhpArray::new();
        put(&mut gen_sub, "type", text("boolean"));
        put(&mut gen_sub, "default", Value::Bool(true));
        put(
            &mut gen_sub,
            "description",
            text("Whether to generate image sub sizes."),
        );
        put(&mut args, "generate_sub_sizes", Value::Array(gen_sub));

        let mut conv = PhpArray::new();
        put(&mut conv, "type", text("boolean"));
        put(&mut conv, "default", Value::Bool(true));
        put(
            &mut conv,
            "description",
            text("Whether to convert image formats."),
        );
        put(&mut args, "convert_format", Value::Array(conv));

        let mut url = PhpArray::new();
        put(&mut url, "type", text("string"));
        put(&mut url, "format", text("uri"));
        put(
            &mut url,
            "description",
            text(
                "URL of an external image to sideload into the media library, instead of uploading a file.",
            ),
        );
        put(&mut args, "url", Value::Array(url));
        args
    }

    /// Validates the `url` argument callback registered by `get_endpoint_args_for_item_schema`.
    pub fn validate_url_arg<C: RestContext>(&self, ctx: &mut C, url: &str) -> Value {
        if wprs_http_client::validate::wp_http_validate_url(ctx, url).is_none() {
            return wp_error(
                "rest_invalid_url",
                "Invalid URL. Provide a valid, publicly reachable HTTP or HTTPS image URL.",
                Some(error_status_data(400)),
            );
        }
        Value::Bool(true)
    }

    /// `WP_REST_Attachments_Controller::get_filename_from_disposition()`.
    pub fn get_filename_from_disposition(disposition_header: &[Vec<u8>]) -> Option<Vec<u8>> {
        let mut filename: Option<Vec<u8>> = None;
        for raw in disposition_header {
            let value = String::from_utf8_lossy(raw);
            let value = value.trim();
            let Some((_, attr_parts)) = value.split_once(';') else {
                continue;
            };
            let mut attributes = std::collections::HashMap::<String, String>::new();
            for part in attr_parts.split(';') {
                let Some((k, v)) = part.split_once('=') else {
                    continue;
                };
                attributes.insert(k.trim().to_string(), v.trim().to_string());
            }
            let Some(fname) = attributes.get("filename") else {
                continue;
            };
            if fname.is_empty() || fname == "0" {
                continue;
            }
            let mut f = fname.trim().to_string();
            if f.starts_with('"') && f.ends_with('"') {
                if f.len() >= 2 {
                    f = f[1..f.len() - 1].to_string();
                } else {
                    f.clear();
                }
            }
            filename = Some(f.into_bytes());
        }
        filename
    }

    /// `WP_REST_Attachments_Controller::get_special_image_sizes()`.
    pub fn get_special_image_sizes() -> Vec<&'static str> {
        vec![
            "original",
            "scaled",
            IMAGE_SIZE_SOURCE_ORIGINAL,
            "animated_video",
            "animated_video_poster",
        ]
    }

    /// `WP_REST_Attachments_Controller::dimension_exceeds_max()`.
    pub fn dimension_exceeds_max(&self, value: i64, max: i64, tolerance: i64) -> bool {
        max > 0 && value > max + tolerance
    }

    /// `WP_REST_Attachments_Controller::validate_image_size_names()`.
    pub fn validate_image_size_names<C: RestContext>(
        ctx: &mut C,
        value: &Value,
        param: &str,
    ) -> Result<Value, RestError> {
        let special = Self::get_special_image_sizes();
        let mut regular: Vec<String> = media_writes::registered_subsizes(ctx)?
            .into_iter()
            .map(|s| s.name)
            .collect();
        regular.push("full".to_string());
        regular.retain(|n| !special.contains(&n.as_str()));

        let (items, valid_sizes): (Vec<Value>, Vec<String>) = match value {
            Value::String(_) => {
                let mut valid = regular;
                valid.extend(special.into_iter().map(str::to_string));
                (vec![value.clone()], valid)
            }
            Value::Array(arr) => {
                let items = arr.iter().map(|(_, v)| v.clone()).collect();
                (items, regular)
            }
            _ => {
                return Ok(wp_error(
                    "rest_invalid_type",
                    &format!("{param} must be a string or an array of strings."),
                    None,
                ));
            }
        };

        for item in items {
            let ok = match &item {
                Value::String(b) => {
                    let s = String::from_utf8_lossy(b);
                    valid_sizes.iter().any(|v| v == s.as_ref())
                }
                _ => false,
            };
            if !ok {
                return Ok(wp_error(
                    "rest_not_in_enum",
                    &format!("{param} contains an invalid image size."),
                    None,
                ));
            }
        }

        Ok(Value::Bool(true))
    }

    /// `WP_REST_Attachments_Controller::validate_image_dimensions()`.
    pub fn validate_image_dimensions<C: RestContext>(
        &self,
        ctx: &mut C,
        width: i64,
        height: i64,
        image_size: &str,
        attachment_id: i64,
    ) -> Result<Value, RestError> {
        if width <= 0 || height <= 0 {
            return Ok(wp_error(
                "rest_upload_invalid_dimensions",
                "Uploaded image must have positive dimensions.",
                Some(error_status_data(400)),
            ));
        }
        if image_size == "original" {
            if let Some(Value::Array(meta)) = get_attachment_metadata_value(ctx, attachment_id)?
                && let (Some(ew), Some(eh)) = (meta.get(&key("width")), meta.get(&key("height")))
            {
                let expected_w = ew.to_int();
                let expected_h = eh.to_int();
                let matches = width == expected_w && height == expected_h;
                let transposes = width == expected_h && height == expected_w;
                if !matches && !transposes {
                    return Ok(wp_error(
                        "rest_upload_dimension_mismatch",
                        &format!(
                            "Uploaded image dimensions ({width}x{height}) do not match original image dimensions ({expected_w}x{expected_h})."
                        ),
                        Some(error_status_data(400)),
                    ));
                }
            }
            return Ok(Value::Bool(true));
        }
        if matches!(image_size, "full" | "scaled" | "animated_video_poster") {
            return Ok(Value::Bool(true));
        }
        let Some(reg) = media_writes::registered_subsizes(ctx)?
            .into_iter()
            .find(|s| s.name == image_size)
        else {
            return Ok(wp_error(
                "rest_upload_unknown_size",
                "Unknown image size.",
                Some(error_status_data(400)),
            ));
        };
        let tolerance = 1;
        if self.dimension_exceeds_max(width, reg.width, tolerance) {
            return Ok(wp_error(
                "rest_upload_dimension_mismatch",
                &format!(
                    "Uploaded image width ({width}) exceeds maximum for \"{image_size}\" size ({}).",
                    reg.width
                ),
                Some(error_status_data(400)),
            ));
        }
        if self.dimension_exceeds_max(height, reg.height, tolerance) {
            return Ok(wp_error(
                "rest_upload_dimension_mismatch",
                &format!(
                    "Uploaded image height ({height}) exceeds maximum for \"{image_size}\" size ({}).",
                    reg.height
                ),
                Some(error_status_data(400)),
            ));
        }
        Ok(Value::Bool(true))
    }

    /// `WP_REST_Attachments_Controller::filter_wp_unique_filename()`.
    pub fn filter_wp_unique_filename(
        filename: &str,
        dir: &str,
        number: &Value,
        attachment_filename: Option<&str>,
    ) -> String {
        let Value::Int(num) = *number else {
            return filename.to_string();
        };
        let Some(att_fn) = attachment_filename.filter(|s| !s.is_empty()) else {
            return filename.to_string();
        };
        let Some((name, ext)) = filename.rsplit_once('.') else {
            return filename.to_string();
        };
        if name.is_empty() || ext.is_empty() {
            return filename.to_string();
        }
        let orig_name = att_fn
            .rsplit_once('.')
            .map(|(stem, _)| stem)
            .unwrap_or(att_fn);

        let suffix = format!("-{num}");
        let Some(before_num) = name.strip_suffix(&suffix) else {
            return filename.to_string();
        };
        let Some((m1, m2)) = before_num.rsplit_once('-') else {
            return filename.to_string();
        };
        let is_dim_or_scaled = m2 == "scaled"
            || m2.split_once('x').is_some_and(|(a, b)| {
                !a.is_empty()
                    && !b.is_empty()
                    && a.bytes().all(|c| c.is_ascii_digit())
                    && b.bytes().all(|c| c.is_ascii_digit())
            });
        if is_dim_or_scaled && m1 == orig_name {
            let without_suffix = format!("{m1}-{m2}.{ext}");
            if !Path::new(dir).join(&without_suffix).exists() {
                return without_suffix;
            }
        }
        filename.to_string()
    }

    /// `WP_REST_Attachments_Controller::get_attachment_upload_subdir()`.
    pub fn get_attachment_upload_subdir(
        &self,
        uploads_basedir: &str,
        attached_file: &str,
    ) -> Option<String> {
        if uploads_basedir.is_empty() {
            return None;
        }
        let basedir = normalize_path(uploads_basedir)
            .trim_end_matches('/')
            .to_string();
        let file_dir = normalize_path(&dirname_php(&normalize_path(attached_file)));
        let prefix = format!("{basedir}/");
        if file_dir != basedir && !file_dir.starts_with(&prefix) {
            return None;
        }
        let subdir = &file_dir[basedir.len()..];
        if subdir.split('/').any(|p| p == "..") {
            return None;
        }
        Some(subdir.to_string())
    }

    /// `WP_REST_Attachments_Controller::get_sideloaded_file_names()`.
    pub fn get_sideloaded_file_names<C: RestContext>(
        &self,
        ctx: &mut C,
        attachment_id: i64,
        include_provenance: bool,
    ) -> Result<Vec<String>, RestError> {
        let mut allowed: Vec<String> = Vec::new();
        let mut push_unique = |s: String| {
            if !s.is_empty() && !allowed.contains(&s) {
                allowed.push(s);
            }
        };

        if include_provenance {
            for raw in get_post_meta_values(ctx, attachment_id, META_KEY_SIDELOAD_FILE_NAME)? {
                let s = String::from_utf8_lossy(&raw).into_owned();
                push_unique(s);
            }
        }

        if let Some(attached) = get_attached_file_meta(ctx, attachment_id)? {
            let base = wp_basename_str(&attached);
            push_unique(attached);
            push_unique(base);
        }

        if let Some(Value::Array(meta)) = get_attachment_metadata_value(ctx, attachment_id)? {
            let mut stored: Vec<String> = Vec::new();
            for k in [
                "file",
                "original_image",
                META_KEY_SOURCE_IMAGE,
                "animated_video",
                "animated_video_poster",
            ] {
                if let Some(Value::String(b)) = meta.get(&key(k)) {
                    let s = String::from_utf8_lossy(b).into_owned();
                    if !s.is_empty() {
                        stored.push(s);
                    }
                }
            }
            if let Some(Value::Array(sizes)) = meta.get(&key("sizes")) {
                for (_, size_val) in sizes.iter() {
                    if let Value::Array(sz) = size_val
                        && let Some(Value::String(b)) = sz.get(&key("file"))
                    {
                        let s = String::from_utf8_lossy(b).into_owned();
                        if !s.is_empty() {
                            stored.push(s);
                        }
                    }
                }
            }
            for name in stored {
                let base = wp_basename_str(&name);
                push_unique(name);
                push_unique(base);
            }
        }

        Ok(allowed)
    }

    /// `WP_REST_Attachments_Controller::validate_sub_size_provenance()`.
    pub fn validate_sub_size_provenance<C: RestContext>(
        &self,
        ctx: &mut C,
        attachment_id: i64,
        sub_sizes: &[PhpArray],
    ) -> Result<Value, RestError> {
        let allowed = self.get_sideloaded_file_names(ctx, attachment_id, true)?;
        for sub_size in sub_sizes {
            for k in ["file", "original_image"] {
                let Some(val) = sub_size.get(&key(k)) else {
                    continue;
                };
                if matches!(val, Value::Null) {
                    continue;
                }
                let ok = match val {
                    Value::String(b) => {
                        let s = String::from_utf8_lossy(b);
                        allowed.iter().any(|a| a == s.as_ref())
                    }
                    _ => false,
                };
                if !ok {
                    return Ok(wp_error(
                        "rest_invalid_sub_size_file",
                        "Invalid sub-size file name. File names must have been produced by a prior sideload for this attachment.",
                        Some(error_status_data(400)),
                    ));
                }
            }
        }
        Ok(Value::Bool(true))
    }

    /// `WP_REST_Attachments_Controller::check_upload_size()` (single-site: always true).
    pub fn check_upload_size(&self, _file: &PhpArray) -> Value {
        Value::Bool(true)
    }

    /// `WP_REST_Attachments_Controller::remove_client_side_media_processing_filters()`.
    pub fn remove_client_side_media_processing_filters<C: RestContext>(&self, ctx: &mut C) {
        let hooks = ctx.hooks();
        hooks.remove(
            "intermediate_image_sizes_advanced",
            "__return_empty_array",
            100,
        );
        hooks.remove(
            "fallback_intermediate_image_sizes",
            "__return_empty_array",
            100,
        );
        hooks.remove("wp_image_maybe_exif_rotate", "__return_false", 100);
        hooks.remove("image_editor_output_format", "__return_empty_array", 100);
        hooks.remove("big_image_size_threshold", "__return_false", 100);
    }

    /// `WP_REST_Attachments_Controller::create_item_permissions_check()`.
    pub fn create_item_permissions_check<C: RestContext>(
        &self,
        ctx: &mut C,
        request: &PhpArray,
        files: &PhpArray,
        client_side_enabled: bool,
    ) -> Result<Value, RestError> {
        if let Some(id_val) = req_get(request, "id")
            && !is_empty_val(id_val)
        {
            return Ok(wp_error(
                "rest_post_exists",
                "Cannot create existing post.",
                Some(error_status_data(400)),
            ));
        }

        // Parent checks $post_type->cap->create_posts which for 'attachment' is 'upload_files'.
        if !can(ctx, b"upload_files", &[])? {
            return Ok(wp_error(
                "rest_cannot_create",
                "Sorry, you are not allowed to create posts as this user.",
                Some(error_status_data(auth_required_code(ctx))),
            ));
        }

        if let Some(post_val) = req_get(request, "post")
            && !is_empty_val(post_val)
        {
            let post_id = post_val.to_int();
            if !can(ctx, b"edit_post", &[Value::Int(post_id)])? {
                return Ok(wp_error(
                    "rest_cannot_edit",
                    "Sorry, you are not allowed to upload media to this post.",
                    Some(error_status_data(auth_required_code(ctx))),
                ));
            }
        }

        let file_type = match files.get(&key("file")) {
            Some(Value::Array(f)) => f.get(&key("type")).cloned().unwrap_or(Value::Null),
            _ => Value::Null,
        };

        let mut prevent = apply_filters(
            ctx,
            "wp_prevent_unsupported_mime_type_uploads",
            Value::Bool(true),
            std::slice::from_ref(&file_type),
        )
        .to_bool();

        if client_side_enabled
            && matches!(
                request.get(&key("generate_sub_sizes")),
                Some(Value::Bool(false))
            )
        {
            prevent = false;
        }

        if let Value::String(ref ft_bytes) = file_type {
            let ft = String::from_utf8_lossy(ft_bytes);
            if prevent && matches!(ft.as_ref(), "image/heic" | "image/heif") {
                prevent = false;
            }
            if prevent
                && ft.starts_with("image/")
                && ft != "image/svg+xml"
                && !wp_image_editor_supports_mime(&ft)
            {
                return Ok(wp_error(
                    "rest_upload_image_type_not_supported",
                    "The web server cannot generate responsive image sizes for this image. Convert it to JPEG or PNG before uploading.",
                    Some(error_status_data(400)),
                ));
            }
        }

        Ok(Value::Bool(true))
    }

    /// `WP_REST_Attachments_Controller::sideload_item_permissions_check()`.
    pub fn sideload_item_permissions_check<C: RestContext>(
        &self,
        ctx: &mut C,
        request: &PhpArray,
    ) -> Result<Value, RestError> {
        if !can(ctx, b"upload_files", &[])? {
            return Ok(wp_error(
                "rest_cannot_edit_image",
                "Sorry, you are not allowed to upload media on this site.",
                Some(error_status_data(auth_required_code(ctx))),
            ));
        }
        let id = req_get(request, "id").map_or(0, Value::to_int);
        let Some(row) = get_post_row(ctx, id)? else {
            return Ok(wp_error(
                "rest_post_invalid_id",
                "Invalid post ID.",
                Some(error_status_data(404)),
            ));
        };
        if row_str(&row, "post_type") != "attachment" {
            return Ok(wp_error(
                "rest_post_invalid_id",
                "Invalid post ID.",
                Some(error_status_data(404)),
            ));
        }
        if !can(ctx, b"edit_post", &[Value::Int(id)])? {
            return Ok(wp_error(
                "rest_cannot_edit",
                "Sorry, you are not allowed to edit this post.",
                Some(error_status_data(auth_required_code(ctx))),
            ));
        }
        Ok(Value::Bool(true))
    }

    /// `WP_REST_Attachments_Controller::prepare_item_for_database()`.
    pub fn prepare_item_for_database<C: RestContext>(
        &self,
        _ctx: &mut C,
        request: &PhpArray,
    ) -> Value {
        let mut props = PhpArray::new();
        if let Some(id_val) = req_get(request, "id") {
            let id = id_val.to_int();
            if id > 0 {
                put(&mut props, "ID", Value::Int(id));
            }
        }
        if let Some(title) = req_get(request, "title") {
            match title {
                Value::String(s) => put(&mut props, "post_title", bytes(s)),
                Value::Array(a) => {
                    if let Some(Value::String(raw)) = a.get(&key("raw")) {
                        put(&mut props, "post_title", bytes(raw));
                    }
                }
                _ => {}
            }
        }
        if let Some(slug) = req_get(request, "slug") {
            put(&mut props, "post_name", bytes(&slug.to_string_bytes()));
        }
        if let Some(status) = req_get(request, "status") {
            put(&mut props, "post_status", bytes(&status.to_string_bytes()));
        }
        if let Some(author) = req_get(request, "author") {
            put(&mut props, "post_author", Value::Int(author.to_int()));
        }
        if let Some(cs) = req_get(request, "comment_status") {
            put(&mut props, "comment_status", bytes(&cs.to_string_bytes()));
        }
        if let Some(ps) = req_get(request, "ping_status") {
            put(&mut props, "ping_status", bytes(&ps.to_string_bytes()));
        }
        put(&mut props, "post_type", text("attachment"));
        put(&mut props, "page_template", Value::Null);

        // Attachment-specific fields:
        if let Some(caption) = req_get(request, "caption") {
            match caption {
                Value::String(s) => put(&mut props, "post_excerpt", bytes(s)),
                Value::Array(a) => {
                    if let Some(Value::String(raw)) = a.get(&key("raw")) {
                        put(&mut props, "post_excerpt", bytes(raw));
                    }
                }
                _ => {}
            }
        }
        if let Some(description) = req_get(request, "description") {
            match description {
                Value::String(s) => put(&mut props, "post_content", bytes(s)),
                Value::Array(a) => {
                    if let Some(Value::String(raw)) = a.get(&key("raw")) {
                        put(&mut props, "post_content", bytes(raw));
                    }
                }
                _ => {}
            }
        }
        if let Some(post_parent) = req_get(request, "post") {
            put(&mut props, "post_parent", Value::Int(post_parent.to_int()));
        }

        Value::Object {
            class: "stdClass".into(),
            properties: props,
        }
    }

    /// `WP_REST_Attachments_Controller::handle_featured_media()`.
    #[allow(clippy::too_many_arguments)]
    pub fn handle_featured_media<C: RestContext>(
        &self,
        ctx: &mut C,
        featured_media: i64,
        post_id: i64,
        theme_supports_thumbnails: bool,
        post_type_supports_thumbnail: bool,
        audio_thumb_support: bool,
        video_thumb_support: bool,
    ) -> Result<Value, RestError> {
        let Some(row) = get_post_row(ctx, post_id)? else {
            return Ok(wp_error(
                "rest_no_featured_media",
                "This site does not support post thumbnails on attachments with MIME type .",
                Some(error_status_data(400)),
            ));
        };
        let mime = row_str(&row, "post_mime_type");
        let mut thumbnail_support = theme_supports_thumbnails && post_type_supports_thumbnail;
        if !thumbnail_support && !mime.is_empty() {
            if wp_attachment_is_kind(ctx, "audio", &row)? {
                thumbnail_support = audio_thumb_support;
            } else if wp_attachment_is_kind(ctx, "video", &row)? {
                thumbnail_support = video_thumb_support;
            }
        }
        if thumbnail_support {
            if featured_media > 0 {
                update_post_meta_raw(
                    ctx,
                    post_id,
                    "_thumbnail_id",
                    featured_media.to_string().as_bytes(),
                )?;
                return Ok(Value::Bool(true));
            }
            delete_post_meta_val(ctx, post_id, "_thumbnail_id", None)?;
            return Ok(Value::Bool(true));
        }
        Ok(wp_error(
            "rest_no_featured_media",
            &format!(
                "This site does not support post thumbnails on attachments with MIME type {mime}."
            ),
            Some(error_status_data(400)),
        ))
    }

    /// `WP_REST_Attachments_Controller::upload_from_data()`.
    pub fn upload_from_data<C: RestContext>(
        &self,
        ctx: &mut C,
        data: &[u8],
        headers: &PhpArray,
        uploads_dir: &Path,
        uploads_url: &str,
    ) -> Result<Value, RestError> {
        if data.is_empty() {
            return Ok(wp_error(
                "rest_upload_no_data",
                "No data supplied.",
                Some(error_status_data(400)),
            ));
        }
        let content_type_hdr = match headers.get(&key("content_type")) {
            Some(Value::Array(a)) if !a.is_empty() => a.clone(),
            _ => {
                return Ok(wp_error(
                    "rest_upload_no_content_type",
                    "No Content-Type supplied.",
                    Some(error_status_data(400)),
                ));
            }
        };
        let disp_hdr = match headers.get(&key("content_disposition")) {
            Some(Value::Array(a)) if !a.is_empty() => a
                .iter()
                .map(|(_, v)| v.to_string_bytes())
                .collect::<Vec<_>>(),
            _ => {
                return Ok(wp_error(
                    "rest_upload_no_content_disposition",
                    "No Content-Disposition supplied.",
                    Some(error_status_data(400)),
                ));
            }
        };
        let Some(filename_bytes) = Self::get_filename_from_disposition(&disp_hdr) else {
            return Ok(wp_error(
                "rest_upload_invalid_disposition",
                "Invalid Content-Disposition supplied. Content-Disposition needs to be formatted as `attachment; filename=\"image.png\"` or similar.",
                Some(error_status_data(400)),
            ));
        };
        if filename_bytes.is_empty() {
            return Ok(wp_error(
                "rest_upload_invalid_disposition",
                "Invalid Content-Disposition supplied. Content-Disposition needs to be formatted as `attachment; filename=\"image.png\"` or similar.",
                Some(error_status_data(400)),
            ));
        }

        if let Some(Value::Array(md5_arr)) = headers.get(&key("content_md5"))
            && let Some((_, first)) = md5_arr.iter().next()
        {
            let expected = String::from_utf8_lossy(&first.to_string_bytes())
                .trim()
                .to_string();
            let actual = wprs_php::functions::md5_hex(data);
            if expected != actual {
                return Ok(wp_error(
                    "rest_upload_hash_mismatch",
                    "Content hash did not match expected.",
                    Some(error_status_data(412)),
                ));
            }
        }

        let _supplied_type = content_type_hdr
            .iter()
            .next()
            .map(|(_, v)| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();

        let filename = String::from_utf8_lossy(&filename_bytes).into_owned();
        let (ext_opt, mime_opt) = check_filetype_ext(ctx, &filename);
        let Some(mime) = mime_opt.filter(|_| ext_opt.is_some()) else {
            return Ok(wp_error(
                "rest_upload_sideload_error",
                "Sorry, you are not allowed to upload this file type.",
                Some(error_status_data(500)),
            ));
        };
        if matches!(
            mime.as_str(),
            "image/png" | "image/jpeg" | "image/gif" | "image/bmp"
        ) && is_valid_image_bytes(data).is_none()
        {
            return Ok(wp_error(
                "rest_upload_sideload_error",
                "Sorry, you are not allowed to upload this file type.",
                Some(error_status_data(500)),
            ));
        }

        let _ = std::fs::create_dir_all(uploads_dir);
        let unique = wprs_media::filename::unique_filename(
            uploads_dir,
            filename.as_bytes(),
            uploads_dir,
            &[],
            "",
        )
        .unwrap_or_else(|_| filename.as_bytes().to_vec());
        let unique_name = String::from_utf8_lossy(&unique).into_owned();
        let unique_name = apply_filters(
            ctx,
            "wp_unique_filename",
            text(&unique_name),
            &[text(&uploads_dir.to_string_lossy())],
        );
        let unique_name = String::from_utf8_lossy(&unique_name.to_string_bytes()).into_owned();
        let dest = uploads_dir.join(&unique_name);
        if std::fs::write(&dest, data).is_err() {
            return Ok(wp_error(
                "rest_upload_file_error",
                "Could not open file handle.",
                Some(error_status_data(500)),
            ));
        }
        ctx.on_upload_written(&dest, data);

        let mut out = PhpArray::new();
        put(&mut out, "file", text(&dest.to_string_lossy()));
        put(
            &mut out,
            "url",
            text(&format!(
                "{}/{}",
                uploads_url.trim_end_matches('/'),
                unique_name
            )),
        );
        put(&mut out, "type", text(&mime));
        Ok(Value::Array(out))
    }

    /// `WP_REST_Attachments_Controller::upload_from_file()`.
    pub fn upload_from_file<C: RestContext>(
        &self,
        ctx: &mut C,
        files: &PhpArray,
        headers: &PhpArray,
        uploads_dir: &Path,
        uploads_url: &str,
    ) -> Result<Value, RestError> {
        if files.is_empty() {
            return Ok(wp_error(
                "rest_upload_no_data",
                "No data supplied.",
                Some(error_status_data(400)),
            ));
        }
        let Some(Value::Array(file_entry)) = files.get(&key("file")) else {
            return Ok(wp_error(
                "rest_upload_no_data",
                "No data supplied.",
                Some(error_status_data(400)),
            ));
        };
        let tmp_name = file_entry
            .get(&key("tmp_name"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        let orig_name = file_entry
            .get(&key("name"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();

        let data = match std::fs::read(&tmp_name) {
            Ok(d) => d,
            Err(_) => {
                return Ok(wp_error(
                    "rest_upload_unknown_error",
                    "Specified file failed upload test.",
                    Some(error_status_data(500)),
                ));
            }
        };

        if let Some(Value::Array(md5_arr)) = headers.get(&key("content_md5"))
            && let Some((_, first)) = md5_arr.iter().next()
        {
            let expected = String::from_utf8_lossy(&first.to_string_bytes())
                .trim()
                .to_string();
            let actual = wprs_php::functions::md5_hex(&data);
            if expected != actual {
                return Ok(wp_error(
                    "rest_upload_hash_mismatch",
                    "Content hash did not match expected.",
                    Some(error_status_data(412)),
                ));
            }
        }

        let (ext_opt, mime_opt) = check_filetype_ext(ctx, &orig_name);
        let Some(mime) = mime_opt.filter(|_| ext_opt.is_some()) else {
            return Ok(wp_error(
                "rest_upload_unknown_error",
                "Sorry, you are not allowed to upload this file type.",
                Some(error_status_data(500)),
            ));
        };

        let _ = std::fs::create_dir_all(uploads_dir);
        let unique = wprs_media::filename::unique_filename(
            uploads_dir,
            orig_name.as_bytes(),
            uploads_dir,
            &[],
            "",
        )
        .unwrap_or_else(|_| orig_name.as_bytes().to_vec());
        let unique_name = String::from_utf8_lossy(&unique).into_owned();
        let dest = uploads_dir.join(&unique_name);
        if std::fs::write(&dest, &data).is_err() {
            return Ok(wp_error(
                "rest_upload_unknown_error",
                "The uploaded file could not be moved.",
                Some(error_status_data(500)),
            ));
        }
        ctx.on_upload_written(&dest, &data);

        let mut out = PhpArray::new();
        put(&mut out, "file", text(&dest.to_string_lossy()));
        put(
            &mut out,
            "url",
            text(&format!(
                "{}/{}",
                uploads_url.trim_end_matches('/'),
                unique_name
            )),
        );
        put(&mut out, "type", text(&mime));
        Ok(Value::Array(out))
    }

    /// `WP_REST_Attachments_Controller::insert_attachment()`.
    #[allow(clippy::too_many_arguments)]
    pub fn insert_attachment<C: RestContext>(
        &self,
        ctx: &mut C,
        request: &PhpArray,
        files: &PhpArray,
        headers: &PhpArray,
        body: &[u8],
        uploads_dir: &Path,
        uploads_url: &str,
        uploads_basedir: &Path,
    ) -> Result<Value, RestError> {
        let uploaded = if !files.is_empty() {
            self.upload_from_file(ctx, files, headers, uploads_dir, uploads_url)?
        } else {
            self.upload_from_data(ctx, body, headers, uploads_dir, uploads_url)?
        };
        if is_wp_error(&uploaded) {
            return Ok(uploaded);
        }
        let Value::Array(ref up_arr) = uploaded else {
            return Ok(uploaded);
        };
        let file = up_arr
            .get(&key("file"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        let url = up_arr
            .get(&key("url"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        let mime = up_arr
            .get(&key("type"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();

        let prepared = self.prepare_item_for_database(ctx, request);
        let Value::Object {
            properties: mut att_props,
            ..
        } = prepared
        else {
            return Ok(prepared);
        };
        put(&mut att_props, "post_mime_type", text(&mime));
        put(&mut att_props, "guid", text(&url));

        let has_title = att_props
            .get(&key("post_title"))
            .is_some_and(|v| !is_empty_val(v));
        if !has_title {
            let mut title = String::new();
            if let Some(Value::Array(f)) = files.get(&key("file"))
                && let Some(Value::String(nb)) = f.get(&key("name"))
            {
                let name = String::from_utf8_lossy(nb);
                if let Some((stem, _)) = name.rsplit_once('.')
                    && !stem.is_empty()
                {
                    title = stem.to_string();
                }
            }
            if title.is_empty() {
                let base = wp_basename_str(&file);
                title = base
                    .rsplit_once('.')
                    .map(|(stem, _)| stem.to_string())
                    .unwrap_or(base);
            }
            put(&mut att_props, "post_title", text(&title));
        }

        let title_str = att_props
            .get(&key("post_title"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        let excerpt_str = att_props
            .get(&key("post_excerpt"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        let content_str = att_props
            .get(&key("post_content"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        let parent_id = att_props.get(&key("post_parent")).map_or(0, Value::to_int);
        let author_id = att_props.get(&key("post_author")).map_or_else(
            || (wprs_auth::capabilities::CapabilityContext::current_user_id(ctx) as i64).max(1),
            Value::to_int,
        );
        let slug = att_props
            .get(&key("post_name"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                let s =
                    wprs_formatting::slug::sanitize_title::<_, ()>(ctx, title_str.as_bytes(), b"")
                        .unwrap_or_else(|_| title_str.as_bytes().to_vec());
                String::from_utf8_lossy(&s).into_owned()
            });

        let now = "2026-11-27 00:00:00";
        let id = ctx
            .insert_row(
                "posts",
                &[
                    ("post_author", Field::Int(author_id)),
                    ("post_date", Field::text(now)),
                    ("post_date_gmt", Field::text(now)),
                    ("post_content", Field::text(&content_str)),
                    ("post_title", Field::text(&title_str)),
                    ("post_excerpt", Field::text(&excerpt_str)),
                    ("post_status", Field::text("inherit")),
                    ("comment_status", Field::text("open")),
                    ("ping_status", Field::text("closed")),
                    ("post_password", Field::text("")),
                    ("post_name", Field::text(&slug)),
                    ("to_ping", Field::text("")),
                    ("pinged", Field::text("")),
                    ("post_modified", Field::text(now)),
                    ("post_modified_gmt", Field::text(now)),
                    ("post_content_filtered", Field::text("")),
                    ("post_parent", Field::Int(parent_id)),
                    ("guid", Field::text(&url)),
                    ("menu_order", Field::Int(0)),
                    ("post_type", Field::text("attachment")),
                    ("post_mime_type", Field::text(&mime)),
                    ("comment_count", Field::Int(0)),
                ],
            )
            .map_err(|e| RestError::Unsupported(e.to_string()))? as i64;

        let rel = media_writes::relative_upload_path(Path::new(&file), uploads_basedir);
        update_post_meta_raw(ctx, id, "_wp_attached_file", &rel)?;

        if let Some(row) = get_post_row(ctx, id)? {
            let post_obj = row_to_wp_post(&row);
            do_action(
                ctx,
                "rest_insert_attachment",
                &[post_obj, Value::Array(request.clone()), Value::Bool(true)],
            );
        }

        let mut out = PhpArray::new();
        put(&mut out, "attachment_id", Value::Int(id));
        put(&mut out, "file", text(&file));
        Ok(Value::Array(out))
    }

    /// `WP_REST_Attachments_Controller::create_item_from_url()`.
    pub fn create_item_from_url<C: RestContext>(
        &self,
        ctx: &mut C,
        request: &PhpArray,
    ) -> Result<Value, RestError> {
        if !can(ctx, b"upload_files", &[])? {
            return Ok(wp_error(
                "rest_cannot_create",
                "Sorry, you are not allowed to upload media on this site.",
                Some(error_status_data(auth_required_code(ctx))),
            ));
        }
        let url_str = req_get(request, "url")
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();

        let url_path = url::Url::parse(&url_str)
            .ok()
            .map(|u| u.path().to_string())
            .unwrap_or_default();
        let trimmed_path = url_path.trim_end_matches('/');
        let filename = if trimmed_path.is_empty() {
            String::new()
        } else {
            wp_basename_str(trimmed_path)
        };
        if filename.is_empty() {
            return Ok(wp_error(
                "rest_invalid_url",
                "Could not determine a filename from the provided URL.",
                Some(error_status_data(400)),
            ));
        }
        let (_, mime_opt) = check_filetype_ext(ctx, &filename);
        let is_img = mime_opt.as_deref().is_some_and(|m| m.starts_with("image/"));
        if !is_img {
            return Ok(wp_error(
                "rest_invalid_url",
                "The provided URL does not point to a supported image file.",
                Some(error_status_data(400)),
            ));
        }

        // Respect pre_http_request filter (mirrors download_url -> wp_safe_remote_get -> WP_Http::request).
        let pre = apply_filters(
            ctx,
            "pre_http_request",
            Value::Bool(false),
            &[Value::Array(PhpArray::new()), text(&url_str)],
        );
        if is_wp_error(&pre) {
            return Ok(pre);
        }

        // Validate host/scheme via wp_http_validate_url (mirrors download_url -> wp_safe_remote_get).
        if wprs_http_client::validate::wp_http_validate_url(ctx, &url_str).is_none() {
            return Ok(wp_error(
                "http_request_failed",
                "A valid URL was not provided.",
                None,
            ));
        }
        Ok(wp_error(
            "http_request_failed",
            "Remote HTTP download is disabled in offline mode.",
            None,
        ))
    }

    /// `WP_REST_Attachments_Controller::create_item()`.
    #[allow(clippy::too_many_arguments)]
    pub fn create_item<C: RestContext>(
        &self,
        ctx: &mut C,
        request: &PhpArray,
        files: &PhpArray,
        headers: &PhpArray,
        body: &[u8],
        uploads_dir: &Path,
        uploads_url: &str,
        uploads_basedir: &Path,
    ) -> Result<Value, RestError> {
        if let Some(post_val) = req_get(request, "post")
            && !is_empty_val(post_val)
            && let Some(parent_row) = get_post_row(ctx, post_val.to_int())?
        {
            let pt = row_str(&parent_row, "post_type");
            if pt == "revision" || pt == "attachment" {
                return Ok(wp_error(
                    "rest_invalid_param",
                    "Invalid parent type.",
                    Some(error_status_data(400)),
                ));
            }
        }

        if let Some(url_val) = req_get(request, "url")
            && !is_empty_val(url_val)
        {
            let resp = self.create_item_from_url(ctx, request)?;
            self.remove_client_side_media_processing_filters(ctx);
            return Ok(resp);
        }

        let insert = self.insert_attachment(
            ctx,
            request,
            files,
            headers,
            body,
            uploads_dir,
            uploads_url,
            uploads_basedir,
        )?;
        if is_wp_error(&insert) {
            self.remove_client_side_media_processing_filters(ctx);
            return Ok(insert);
        }
        let Value::Array(ref ins_arr) = insert else {
            return Ok(insert);
        };
        let attachment_id = ins_arr.get(&key("attachment_id")).map_or(0, Value::to_int);
        let file = ins_arr
            .get(&key("file"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();

        if let Some(alt) = req_get(request, "alt_text") {
            let sanitized = wprs_formatting::text::sanitize_text_field(ctx, alt.clone())
                .unwrap_or_else(|_| alt.clone());
            update_post_meta_raw(
                ctx,
                attachment_id,
                "_wp_attachment_image_alt",
                &sanitized.to_string_bytes(),
            )?;
        }

        if let Some(row) = get_post_row(ctx, attachment_id)? {
            let post_obj = row_to_wp_post(&row);
            do_action(
                ctx,
                "rest_after_insert_attachment",
                &[post_obj, Value::Array(request.clone()), Value::Bool(true)],
            );
        }

        // Generate basic attachment metadata and run wp_generate_attachment_metadata filter.
        let mut meta = PhpArray::new();
        let rel = media_writes::relative_upload_path(Path::new(&file), uploads_basedir);
        if let Ok(data) = std::fs::read(&file)
            && let Some((w, h, _)) = is_valid_image_bytes(&data)
        {
            put(&mut meta, "width", Value::Int(w));
            put(&mut meta, "height", Value::Int(h));
            put(&mut meta, "file", bytes(&rel));
            put(&mut meta, "filesize", Value::Int(data.len() as i64));
            put(&mut meta, "sizes", Value::Array(PhpArray::new()));
        }
        let filtered_meta = apply_filters(
            ctx,
            "wp_generate_attachment_metadata",
            Value::Array(meta),
            &[Value::Int(attachment_id), text("create")],
        );
        let serialized = wprs_php::storage::encode_stored(&filtered_meta)
            .map_err(|e| RestError::Unsupported(e.to_string()))?;
        update_post_meta_raw(ctx, attachment_id, "_wp_attachment_metadata", &serialized)?;

        self.remove_client_side_media_processing_filters(ctx);

        let mut resp_req = request.clone();
        put(&mut resp_req, "context", text("edit"));
        let mut resp =
            self.prepare_item_for_response(ctx, attachment_id, &resp_req, Some(uploads_basedir))?;
        if let Value::Array(ref mut r) = resp {
            put(r, "status", Value::Int(201));
            let loc = rest_url(
                ctx,
                format!("/{}/{}/{}", self.namespace, self.rest_base, attachment_id).as_bytes(),
            )?;
            let mut hdrs = match r.get(&key("headers")) {
                Some(Value::Array(h)) => h.clone(),
                _ => PhpArray::new(),
            };
            put(&mut hdrs, "Location", bytes(&loc));
            put(r, "headers", Value::Array(hdrs));
        }
        Ok(resp)
    }

    /// `WP_REST_Attachments_Controller::update_item()`.
    pub fn update_item<C: RestContext>(
        &self,
        ctx: &mut C,
        request: &PhpArray,
        uploads_basedir: Option<&Path>,
    ) -> Result<Value, RestError> {
        if let Some(post_val) = req_get(request, "post")
            && !is_empty_val(post_val)
            && let Some(parent_row) = get_post_row(ctx, post_val.to_int())?
        {
            let pt = row_str(&parent_row, "post_type");
            if pt == "revision" || pt == "attachment" {
                return Ok(wp_error(
                    "rest_invalid_param",
                    "Invalid parent type.",
                    Some(error_status_data(400)),
                ));
            }
        }

        let id = req_get(request, "id").map_or(0, Value::to_int);
        let Some(existing) = get_post_row(ctx, id)? else {
            return Ok(wp_error(
                "rest_post_invalid_id",
                "Invalid post ID.",
                Some(error_status_data(404)),
            ));
        };
        if row_str(&existing, "post_type") != "attachment" {
            return Ok(wp_error(
                "rest_post_invalid_id",
                "Invalid post ID.",
                Some(error_status_data(404)),
            ));
        }

        let prepared = self.prepare_item_for_database(ctx, request);
        if let Value::Object { properties, .. } = prepared {
            let prefix = ctx.table_prefix();
            let mut sets: Vec<String> = Vec::new();
            for col in [
                "post_title",
                "post_excerpt",
                "post_content",
                "post_name",
                "comment_status",
                "ping_status",
            ] {
                if let Some(v) = properties.get(&key(col)) {
                    let esc = String::from_utf8_lossy(&wprs_db::esc_sql(&v.to_string_bytes()))
                        .into_owned();
                    sets.push(format!("{col} = '{esc}'"));
                }
            }
            if let Some(v) = properties.get(&key("post_parent")) {
                sets.push(format!("post_parent = {}", v.to_int()));
            }
            if let Some(v) = properties.get(&key("post_author")) {
                sets.push(format!("post_author = {}", v.to_int()));
            }
            if !sets.is_empty() {
                ctx.query_column(&format!(
                    "UPDATE {prefix}posts SET {} WHERE ID = {id}",
                    sets.join(", ")
                ))?;
            }
        }

        if let Some(alt) = req_get(request, "alt_text") {
            let sanitized = wprs_formatting::text::sanitize_text_field(ctx, alt.clone())
                .unwrap_or_else(|_| alt.clone());
            update_post_meta_raw(
                ctx,
                id,
                "_wp_attachment_image_alt",
                &sanitized.to_string_bytes(),
            )?;
        }

        if let Some(updated_row) = get_post_row(ctx, id)? {
            let post_obj = row_to_wp_post(&updated_row);
            do_action(
                ctx,
                "rest_after_insert_attachment",
                &[post_obj, Value::Array(request.clone()), Value::Bool(false)],
            );
        }

        let mut resp_req = request.clone();
        put(&mut resp_req, "context", text("edit"));
        self.prepare_item_for_response(ctx, id, &resp_req, uploads_basedir)
    }

    /// Fires `wp_edited_image_metadata` filter (used by `edit_media_item`).
    pub fn filter_edited_image_metadata<C: RestContext>(
        &self,
        ctx: &mut C,
        new_image_meta: Value,
        new_attachment_id: i64,
        attachment_id: i64,
    ) -> Value {
        apply_filters(
            ctx,
            "wp_edited_image_metadata",
            new_image_meta,
            &[Value::Int(new_attachment_id), Value::Int(attachment_id)],
        )
    }

    /// `WP_REST_Attachments_Controller::prepare_item_for_response()`.
    pub fn prepare_item_for_response<C: RestContext>(
        &self,
        ctx: &mut C,
        post_id: i64,
        request: &PhpArray,
        uploads_basedir: Option<&Path>,
    ) -> Result<Value, RestError> {
        let Some(row) = get_post_row(ctx, post_id)? else {
            return Ok(wp_error(
                "rest_post_invalid_id",
                "Invalid post ID.",
                Some(error_status_data(404)),
            ));
        };
        let post_obj = row_to_wp_post(&row);
        let context = req_get(request, "context")
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_else(|| "view".to_string());
        let is_edit = context == "edit";

        let mut data = PhpArray::new();
        put(&mut data, "id", Value::Int(post_id));
        put(&mut data, "slug", bytes(&row_field(&row, "post_name")));
        put(&mut data, "status", bytes(&row_field(&row, "post_status")));
        put(&mut data, "type", bytes(&row_field(&row, "post_type")));
        put(
            &mut data,
            "author",
            Value::Int(row_int(&row, "post_author")),
        );

        let mut title = PhpArray::new();
        if is_edit {
            put(&mut title, "raw", bytes(&row_field(&row, "post_title")));
        }
        put(
            &mut title,
            "rendered",
            bytes(&row_field(&row, "post_title")),
        );
        put(&mut data, "title", Value::Array(title));

        // description -> apply_filters( 'the_content', $post->post_content )
        let raw_content = row_field(&row, "post_content");
        let rendered_content = apply_filters(ctx, "the_content", bytes(&raw_content), &[]);
        if context != "embed" {
            let mut desc = PhpArray::new();
            if is_edit {
                put(&mut desc, "raw", bytes(&raw_content));
            }
            put(&mut desc, "rendered", rendered_content);
            put(&mut data, "description", Value::Array(desc));
        }

        // caption -> apply_filters( 'get_the_excerpt', ... ) -> apply_filters( 'the_excerpt', ... )
        let raw_excerpt = row_field(&row, "post_excerpt");
        let cap1 = apply_filters(
            ctx,
            "get_the_excerpt",
            bytes(&raw_excerpt),
            std::slice::from_ref(&post_obj),
        );
        let cap2 = apply_filters(ctx, "the_excerpt", cap1, &[]);
        let mut caption = PhpArray::new();
        if is_edit {
            put(&mut caption, "raw", bytes(&raw_excerpt));
        }
        put(&mut caption, "rendered", cap2);
        put(&mut data, "caption", Value::Array(caption));

        let alt =
            get_post_meta_single(ctx, post_id, "_wp_attachment_image_alt")?.unwrap_or_default();
        put(&mut data, "alt_text", bytes(&alt));

        let is_image = wp_attachment_is_kind(ctx, "image", &row)?;
        put(
            &mut data,
            "media_type",
            text(if is_image { "image" } else { "file" }),
        );

        let mime = row_str(&row, "post_mime_type");
        put(&mut data, "mime_type", text(&mime));

        let meta_opt = get_attachment_metadata_value(ctx, post_id)?;
        let media_details = match meta_opt.clone() {
            Some(Value::Array(mut m)) if !m.is_empty() => {
                if let Some(Value::Array(sizes)) = m.get(&key("sizes")).cloned()
                    && !sizes.is_empty()
                {
                    let mut out_sizes = PhpArray::new();
                    for (sk, sv) in sizes.iter() {
                        if let Value::Array(mut sd) = sv.clone() {
                            if let Some(mt) = sd.remove(&key("mime-type")) {
                                sd.insert(key("mime_type"), mt);
                            }
                            let sname = match sk {
                                Key::String(b) => b.clone(),
                                Key::Int(n) => n.to_string().into_bytes(),
                            };
                            if let Some((src, _, _)) =
                                wprs_theme::attachment::wp_get_attachment_image_src(
                                    ctx, post_id, &sname,
                                )?
                            {
                                sd.insert(key("source_url"), bytes(&src));
                            }
                            out_sizes.insert(sk.clone(), Value::Array(sd));
                        } else {
                            out_sizes.insert(sk.clone(), sv.clone());
                        }
                    }
                    if let Some((src, w, h)) =
                        wprs_theme::attachment::wp_get_attachment_image_src(ctx, post_id, b"full")?
                    {
                        let mut full = PhpArray::new();
                        let src_s = String::from_utf8_lossy(&src).into_owned();
                        put(&mut full, "file", text(&wp_basename_str(&src_s)));
                        put(&mut full, "width", Value::Int(w));
                        put(&mut full, "height", Value::Int(h));
                        put(&mut full, "mime_type", text(&mime));
                        put(&mut full, "source_url", bytes(&src));
                        put(&mut out_sizes, "full", Value::Array(full));
                    }
                    put(&mut m, "sizes", Value::Array(out_sizes));
                } else {
                    put(&mut m, "sizes", empty_stdclass());
                }
                Value::Array(m)
            }
            _ => empty_stdclass(),
        };
        put(&mut data, "media_details", media_details);

        if context != "embed" {
            let parent = row_int(&row, "post_parent");
            put(
                &mut data,
                "post",
                if parent > 0 {
                    Value::Int(parent)
                } else {
                    Value::Null
                },
            );
        }

        let source_url = wprs_theme::attachment::wp_get_attachment_url(ctx, post_id)?
            .map(|u| bytes(&u))
            .unwrap_or(Value::Bool(false));
        put(&mut data, "source_url", source_url);

        if is_edit {
            // missing_image_sizes (with fallback_intermediate_image_sizes for PDF)
            let mut missing = PhpArray::new();
            if mime == "application/pdf" {
                let mut existing_sizes: Vec<String> = Vec::new();
                if let Some(Value::Array(ref m)) = meta_opt
                    && let Some(Value::Array(sizes)) = m.get(&key("sizes"))
                {
                    for (k, _) in sizes.iter() {
                        if let Key::String(b) = k {
                            existing_sizes.push(String::from_utf8_lossy(b).into_owned());
                        }
                    }
                }
                let fallback_default = list_str(&["thumbnail", "medium", "large"]);
                let meta_arg = meta_opt
                    .clone()
                    .unwrap_or_else(|| Value::Array(PhpArray::new()));
                let filtered = apply_filters(
                    ctx,
                    "fallback_intermediate_image_sizes",
                    fallback_default,
                    &[meta_arg],
                );
                let registered: Vec<String> = media_writes::registered_subsizes(ctx)?
                    .into_iter()
                    .map(|s| s.name)
                    .collect();
                let mut fb_names: Vec<String> = Vec::new();
                if let Value::Array(a) = filtered {
                    for (_, v) in a.iter() {
                        fb_names.push(String::from_utf8_lossy(&v.to_string_bytes()).into_owned());
                    }
                }
                let mut idx = 0i64;
                for rname in registered {
                    if fb_names.contains(&rname) && !existing_sizes.contains(&rname) {
                        missing.insert(Key::Int(idx), text(&rname));
                        idx += 1;
                    }
                }
            }
            put(&mut data, "missing_image_sizes", Value::Array(missing));
        }

        if context != "embed" {
            let attached_path = get_attached_file_path_with_base(ctx, post_id, uploads_basedir)?;
            let fname_val = attached_path
                .as_deref()
                .map(|p| text(&wp_basename_str(p)))
                .unwrap_or(Value::Null);
            put(&mut data, "filename", fname_val);

            let fsize_val = if let Some(Value::Array(ref m)) = meta_opt
                && let Some(fs) = m.get(&key("filesize"))
                && fs.to_int() > 0
            {
                Value::Int(fs.to_int())
            } else if let Some(ref p) = attached_path
                && let Ok(md) = std::fs::metadata(p)
            {
                Value::Int(md.len() as i64)
            } else {
                Value::Null
            };
            put(&mut data, "filesize", fsize_val);
        }

        if is_edit && is_image {
            let mut orientation = 1i64;
            if let Some(Value::Array(ref m)) = meta_opt
                && let Some(Value::Array(im)) = m.get(&key("image_meta"))
                && let Some(ori) = im.get(&key("orientation"))
                && ori.to_int() > 0
            {
                orientation = ori.to_int();
            }
            put(&mut data, "exif_orientation", Value::Int(orientation));

            let attached_path = get_attached_file_path_with_base(ctx, post_id, uploads_basedir)?
                .unwrap_or_default();

            let mut default_formats = PhpArray::new();
            put(&mut default_formats, &mime, text(&mime));
            let filtered_formats = apply_filters(
                ctx,
                "image_editor_output_format",
                Value::Array(default_formats),
                &[text(&attached_path), text(&mime)],
            );
            let output_mime = match &filtered_formats {
                Value::Array(a) => a
                    .get(&key(&mime))
                    .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                    .unwrap_or_else(|| mime.clone()),
                _ => mime.clone(),
            };
            put(
                &mut data,
                "image_output_format",
                if output_mime != mime {
                    text(&output_mime)
                } else {
                    Value::Null
                },
            );

            let progressive = apply_filters(
                ctx,
                "image_save_progressive",
                Value::Bool(false),
                &[text(&mime)],
            )
            .to_bool();
            put(
                &mut data,
                "image_save_progressive",
                Value::Bool(progressive),
            );

            let full_quality = wprs_media::editor::wp_get_image_encode_quality(&output_mime, None);
            let mut size_quality = PhpArray::new();
            for s in media_writes::registered_subsizes(ctx)? {
                let q = wprs_media::editor::wp_get_image_encode_quality(&output_mime, None);
                if q != full_quality {
                    put(&mut size_quality, &s.name, Value::Int(q));
                }
            }
            let mut iq = PhpArray::new();
            put(&mut iq, "default", Value::Int(full_quality));
            put(&mut iq, "sizes", Value::Array(size_quality));
            put(&mut data, "image_quality", Value::Array(iq));
        }

        let mut resp = PhpArray::new();
        put(&mut resp, "data", Value::Array(data));
        put(&mut resp, "status", Value::Int(200));
        put(&mut resp, "headers", Value::Array(PhpArray::new()));

        let filtered = apply_filters(
            ctx,
            "rest_prepare_attachment",
            Value::Array(resp),
            &[post_obj, Value::Array(request.clone())],
        );
        Ok(filtered)
    }

    /// `WP_REST_Attachments_Controller::sideload_item()`.
    #[allow(clippy::too_many_arguments)]
    pub fn sideload_item<C: RestContext>(
        &self,
        ctx: &mut C,
        request: &PhpArray,
        files: &PhpArray,
        headers: &PhpArray,
        body: &[u8],
        uploads_basedir: &Path,
        uploads_baseurl: &str,
    ) -> Result<Value, RestError> {
        let attachment_id = req_get(request, "id").map_or(0, Value::to_int);
        let Some(row) = get_post_row(ctx, attachment_id)? else {
            return Ok(wp_error(
                "rest_post_invalid_id",
                "Invalid post ID.",
                Some(error_status_data(404)),
            ));
        };
        if row_str(&row, "post_type") != "attachment" {
            return Ok(wp_error(
                "rest_post_invalid_id",
                "Invalid post ID.",
                Some(error_status_data(404)),
            ));
        }
        if !wp_attachment_is_kind(ctx, "image", &row)? && !wp_attachment_is_kind(ctx, "pdf", &row)?
        {
            return Ok(wp_error(
                "rest_post_invalid_id",
                "Invalid post ID. Only images and PDFs can be sideloaded.",
                Some(error_status_data(400)),
            ));
        }

        let attached_file =
            get_attached_file_path_with_base(ctx, attachment_id, Some(uploads_basedir))?
                .unwrap_or_default();
        let basedir_str = uploads_basedir.to_string_lossy().into_owned();
        let subdir = if attached_file.is_empty() {
            None
        } else {
            self.get_attachment_upload_subdir(&basedir_str, &attached_file)
        };
        let Some(subdir) = subdir else {
            return Ok(wp_error(
                "rest_sideload_attachment_not_in_uploads",
                "The attachment is not stored in the uploads directory, so a file cannot be sideloaded for it.",
                Some(error_status_data(403)),
            ));
        };

        let target_dir = PathBuf::from(format!("{}{}", basedir_str.trim_end_matches('/'), subdir));
        let target_url = format!("{}{}", uploads_baseurl.trim_end_matches('/'), subdir);
        let attachment_filename = wp_basename_str(&attached_file);

        let att_fn_for_cb = attachment_filename.clone();
        ctx.hooks().add(
            "wp_unique_filename",
            "wprs_sideload_unique_fn",
            10,
            wprs_hooks::Callback {
                accepted_args: 2,
                function: std::sync::Arc::new(move |_, args| {
                    let fname = args
                        .first()
                        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                        .unwrap_or_default();
                    let dir = args
                        .get(1)
                        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                        .unwrap_or_default();
                    // Extract numeric suffix if present (matches wp_unique_filename's $number).
                    let stem = fname.rsplit_once('.').map(|(s, _)| s).unwrap_or(&fname);
                    let num = stem
                        .rsplit_once('-')
                        .and_then(|(_, n)| n.parse::<i64>().ok())
                        .map(Value::Int)
                        .unwrap_or_else(|| text(""));
                    text(&Self::filter_wp_unique_filename(
                        &fname,
                        &dir,
                        &num,
                        Some(&att_fn_for_cb),
                    ))
                }),
            },
        );

        let uploaded = if !files.is_empty() {
            self.upload_from_file(ctx, files, headers, &target_dir, &target_url)?
        } else {
            self.upload_from_data(ctx, body, headers, &target_dir, &target_url)?
        };
        ctx.hooks()
            .remove("wp_unique_filename", "wprs_sideload_unique_fn", 10);
        if is_wp_error(&uploaded) {
            return Ok(uploaded);
        }
        let Value::Array(ref up_arr) = uploaded else {
            return Ok(uploaded);
        };
        let mime_type = up_arr
            .get(&key("type"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        let path = up_arr
            .get(&key("file"))
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();

        let image_size = req_get(request, "image_size")
            .cloned()
            .unwrap_or(Value::Null);
        let image_size_str = match &image_size {
            Value::String(b) => Some(String::from_utf8_lossy(b).into_owned()),
            _ => None,
        };

        let skip_dim_read = matches!(
            image_size_str.as_deref(),
            Some(IMAGE_SIZE_SOURCE_ORIGINAL) | Some("animated_video")
        );

        let mut dims: Option<(i64, i64)> = None;
        if !skip_dim_read {
            let file_bytes = std::fs::read(&path).unwrap_or_default();
            let Some((w, h, _)) = is_valid_image_bytes(&file_bytes) else {
                let _ = std::fs::remove_file(&path);
                return Ok(wp_error(
                    "rest_upload_invalid_image",
                    "Could not read image dimensions. The file may be corrupted or an unsupported format.",
                    Some(error_status_data(400)),
                ));
            };
            dims = Some((w, h));
            let names: Vec<String> = match &image_size {
                Value::Array(a) => a
                    .iter()
                    .map(|(_, v)| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                    .collect(),
                _ => image_size_str.clone().into_iter().collect(),
            };
            for sz_name in names {
                let valid = self.validate_image_dimensions(ctx, w, h, &sz_name, attachment_id)?;
                if is_wp_error(&valid) {
                    let _ = std::fs::remove_file(&path);
                    return Ok(valid);
                }
            }
        }

        let filesize = std::fs::metadata(&path)
            .map(|m| m.len() as i64)
            .unwrap_or(0);
        let mut sub_size_data = PhpArray::new();
        put(&mut sub_size_data, "image_size", image_size.clone());

        if matches!(image_size, Value::Array(_)) {
            let (w, h) = dims.unwrap_or((0, 0));
            put(&mut sub_size_data, "width", Value::Int(w));
            put(&mut sub_size_data, "height", Value::Int(h));
            put(&mut sub_size_data, "file", text(&wp_basename_str(&path)));
            put(&mut sub_size_data, "mime_type", text(&mime_type));
            put(&mut sub_size_data, "filesize", Value::Int(filesize));
        } else if matches!(
            image_size_str.as_deref(),
            Some(IMAGE_SIZE_SOURCE_ORIGINAL)
                | Some("animated_video")
                | Some("animated_video_poster")
        ) {
            put(&mut sub_size_data, "file", text(&wp_basename_str(&path)));
        } else if matches!(image_size_str.as_deref(), Some("scaled") | Some("original")) {
            put(
                &mut sub_size_data,
                "original_image",
                text(&attachment_filename),
            );
            let Some((w, h)) = dims.filter(|_| filesize > 0) else {
                let _ = std::fs::remove_file(&path);
                return Ok(wp_error(
                    "rest_sideload_invalid_image",
                    "Unable to read the sideloaded image file.",
                    Some(error_status_data(500)),
                ));
            };
            let rel = media_writes::relative_upload_path(Path::new(&path), uploads_basedir);
            if attached_file != path {
                update_post_meta_raw(ctx, attachment_id, "_wp_attached_file", &rel)?;
            }
            put(&mut sub_size_data, "width", Value::Int(w));
            put(&mut sub_size_data, "height", Value::Int(h));
            put(&mut sub_size_data, "filesize", Value::Int(filesize));
            put(&mut sub_size_data, "file", bytes(&rel));
        } else {
            let (w, h) = dims.unwrap_or((0, 0));
            put(&mut sub_size_data, "width", Value::Int(w));
            put(&mut sub_size_data, "height", Value::Int(h));
            put(&mut sub_size_data, "file", text(&wp_basename_str(&path)));
            put(&mut sub_size_data, "mime_type", text(&mime_type));
            put(&mut sub_size_data, "filesize", Value::Int(filesize));
        }

        for prov_key in ["file", "original_image"] {
            if let Some(Value::String(b)) = sub_size_data.get(&key(prov_key))
                && !b.is_empty()
            {
                add_post_meta_raw(ctx, attachment_id, META_KEY_SIDELOAD_FILE_NAME, b)?;
            }
        }

        Ok(Value::Array(sub_size_data))
    }

    /// `WP_REST_Attachments_Controller::finalize_item()`.
    pub fn finalize_item<C: RestContext>(
        &self,
        ctx: &mut C,
        request: &PhpArray,
        uploads_basedir: Option<&Path>,
    ) -> Result<Value, RestError> {
        let attachment_id = req_get(request, "id").map_or(0, Value::to_int);
        let Some(row) = get_post_row(ctx, attachment_id)? else {
            return Ok(wp_error(
                "rest_post_invalid_id",
                "Invalid post ID.",
                Some(error_status_data(404)),
            ));
        };
        if row_str(&row, "post_type") != "attachment" {
            return Ok(wp_error(
                "rest_post_invalid_id",
                "Invalid post ID.",
                Some(error_status_data(404)),
            ));
        }

        let sub_sizes: Vec<PhpArray> = match req_get(request, "sub_sizes") {
            Some(Value::Array(arr)) => arr
                .iter()
                .filter_map(|(_, v)| match v {
                    Value::Array(a) => Some(a.clone()),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };

        let prov = self.validate_sub_size_provenance(ctx, attachment_id, &sub_sizes)?;
        if is_wp_error(&prov) {
            return Ok(prov);
        }

        let mut metadata = match get_attachment_metadata_value(ctx, attachment_id)? {
            Some(Value::Array(m)) => m,
            _ => PhpArray::new(),
        };

        let special = Self::get_special_image_sizes();

        for sub_size in &sub_sizes {
            let Some(image_size) = sub_size.get(&key("image_size")) else {
                continue;
            };
            if let Value::Array(names_arr) = image_size {
                let names: Vec<String> = names_arr
                    .iter()
                    .map(|(_, v)| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                    .collect();
                if names.iter().any(|n| special.contains(&n.as_str())) {
                    return Ok(wp_error(
                        "rest_invalid_sub_size_name",
                        "A grouped sub-size entry may only name regular image sizes.",
                        Some(error_status_data(400)),
                    ));
                }
                let Some(file_val) = sub_size.get(&key("file")).filter(|v| !is_empty_val(v)) else {
                    continue;
                };
                let mut sizes = match metadata.get(&key("sizes")) {
                    Some(Value::Array(s)) => s.clone(),
                    _ => PhpArray::new(),
                };
                for name in names {
                    let mut entry = PhpArray::new();
                    put(
                        &mut entry,
                        "width",
                        Value::Int(sub_size.get(&key("width")).map_or(0, Value::to_int)),
                    );
                    put(
                        &mut entry,
                        "height",
                        Value::Int(sub_size.get(&key("height")).map_or(0, Value::to_int)),
                    );
                    put(&mut entry, "file", file_val.clone());
                    put(
                        &mut entry,
                        "mime-type",
                        sub_size
                            .get(&key("mime_type"))
                            .cloned()
                            .unwrap_or_else(|| text("")),
                    );
                    put(
                        &mut entry,
                        "filesize",
                        Value::Int(sub_size.get(&key("filesize")).map_or(0, Value::to_int)),
                    );
                    put(&mut sizes, &name, Value::Array(entry));
                }
                put(&mut metadata, "sizes", Value::Array(sizes));
                continue;
            }

            let sz_name = String::from_utf8_lossy(&image_size.to_string_bytes()).into_owned();
            let Some(file_val) = sub_size.get(&key("file")).filter(|v| !is_empty_val(v)) else {
                continue;
            };

            if sz_name == "original" || sz_name == "scaled" {
                if let Some(orig) = sub_size
                    .get(&key("original_image"))
                    .filter(|v| !is_empty_val(v))
                {
                    put(&mut metadata, "original_image", orig.clone());
                }
                put(
                    &mut metadata,
                    "width",
                    Value::Int(sub_size.get(&key("width")).map_or(0, Value::to_int)),
                );
                put(
                    &mut metadata,
                    "height",
                    Value::Int(sub_size.get(&key("height")).map_or(0, Value::to_int)),
                );
                put(
                    &mut metadata,
                    "filesize",
                    Value::Int(sub_size.get(&key("filesize")).map_or(0, Value::to_int)),
                );
                put(&mut metadata, "file", file_val.clone());

                if let Some(Value::Array(mut im)) = metadata.get(&key("image_meta")).cloned()
                    && im
                        .get(&key("orientation"))
                        .is_some_and(|v| !is_empty_val(v))
                {
                    put(&mut im, "orientation", Value::Int(1));
                    put(&mut metadata, "image_meta", Value::Array(im));
                }
            } else if sz_name == IMAGE_SIZE_SOURCE_ORIGINAL {
                put(&mut metadata, META_KEY_SOURCE_IMAGE, file_val.clone());
            } else if sz_name == "animated_video" {
                put(&mut metadata, "animated_video", file_val.clone());
            } else if sz_name == "animated_video_poster" {
                put(&mut metadata, "animated_video_poster", file_val.clone());
            } else {
                let mut sizes = match metadata.get(&key("sizes")) {
                    Some(Value::Array(s)) => s.clone(),
                    _ => PhpArray::new(),
                };
                let mut entry = PhpArray::new();
                put(
                    &mut entry,
                    "width",
                    Value::Int(sub_size.get(&key("width")).map_or(0, Value::to_int)),
                );
                put(
                    &mut entry,
                    "height",
                    Value::Int(sub_size.get(&key("height")).map_or(0, Value::to_int)),
                );
                put(&mut entry, "file", file_val.clone());
                put(
                    &mut entry,
                    "mime-type",
                    sub_size
                        .get(&key("mime_type"))
                        .cloned()
                        .unwrap_or_else(|| text("")),
                );
                put(
                    &mut entry,
                    "filesize",
                    Value::Int(sub_size.get(&key("filesize")).map_or(0, Value::to_int)),
                );
                put(&mut sizes, &sz_name, Value::Array(entry));
                put(&mut metadata, "sizes", Value::Array(sizes));
            }
        }

        let filtered_meta = apply_filters(
            ctx,
            "wp_generate_attachment_metadata",
            Value::Array(metadata),
            &[Value::Int(attachment_id), text("update")],
        );
        let serialized = wprs_php::storage::encode_stored(&filtered_meta)
            .map_err(|e| RestError::Unsupported(e.to_string()))?;
        update_post_meta_raw(ctx, attachment_id, "_wp_attachment_metadata", &serialized)?;

        let recoverable = self.get_sideloaded_file_names(ctx, attachment_id, false)?;
        let mut consumed: Vec<String> = Vec::new();
        for sub_size in &sub_sizes {
            for k in ["file", "original_image"] {
                if let Some(Value::String(b)) = sub_size.get(&key(k)) {
                    let s = String::from_utf8_lossy(b).into_owned();
                    if recoverable.contains(&s) && !consumed.contains(&s) {
                        consumed.push(s);
                    }
                }
            }
        }
        for file_name in consumed {
            delete_post_meta_val(
                ctx,
                attachment_id,
                META_KEY_SIDELOAD_FILE_NAME,
                Some(file_name.as_bytes()),
            )?;
        }

        let mut resp_req = PhpArray::new();
        put(&mut resp_req, "context", text("edit"));
        self.prepare_item_for_response(ctx, attachment_id, &resp_req, uploads_basedir)
    }
}
