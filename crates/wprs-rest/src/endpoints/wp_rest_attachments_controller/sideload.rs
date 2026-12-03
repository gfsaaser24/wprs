//! WP_REST_Attachments_Controller's client-side media processing routes
//! (WordPress 7.1), registered only while
//! wp_is_client_side_media_processing_enabled(): POST
//! /wp/v2/media/{id}/sideload stores one image the browser generated for an
//! attachment, and POST /wp/v2/media/{id}/finalize writes the collected
//! sub-size metadata in one update.
//!
//! The source-format original (`source_original`) and the animated-GIF
//! video companion (`animated_video`) carry non-image files and refuse.
use crate::media_writes::{
    self, RawUpload, SideloadTarget, UploadedFile, relative_upload_path,
    update_attachment_metadata, update_meta,
};
use crate::posts;
use crate::{
    Matched, Outcome, RestContext, RestError, RestErrorResponse, RestResponse, assoc, list,
    require_unhooked, text, unsupported,
};
use std::path::{Path, PathBuf};
use wprs_db::Field;
use wprs_php::{Key, PhpArray, Value};

/// WP_REST_Attachments_Controller::META_KEY_SIDELOAD_FILE_NAME.
const SIDELOAD_FILE_NAME: &str = "_wp_sideloaded_file";

pub(crate) const SIDELOAD_ROUTE: &str = r"/wp/v2/media/(?P<id>[\d]+)/sideload";
pub(crate) const FINALIZE_ROUTE: &str = r"/wp/v2/media/(?P<id>[\d]+)/finalize";
pub(crate) const POST_PROCESS_ROUTE: &str = r"/wp/v2/media/(?P<id>[\d]+)/post-process";

/// get_special_image_sizes().
const SPECIAL_SIZES: &[&str] = &[
    "original",
    "scaled",
    "source_original",
    "animated_video",
    "animated_video_poster",
];

/// A string value's bytes (image size names are validated strings).
fn bytes_of(value: &Value) -> Vec<u8> {
    match value {
        Value::String(s) => s.clone(),
        Value::Int(n) => n.to_string().into_bytes(),
        _ => Vec::new(),
    }
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn id_of(matched: &Matched) -> i64 {
    Value::String(matched.param("id").unwrap_or_default().to_vec()).to_int()
}

/// WP_REST_Request::has_valid_params for the two routes: the missing
/// required `image_size`, then each argument's validate_callback.
/// Some(response) is the rest_missing_callback_param / rest_invalid_param
/// error.
pub(crate) fn validate_params<C: RestContext>(
    ctx: &mut C,
    route: &str,
    args: &PhpArray,
) -> Result<Option<RestResponse>, RestError> {
    let mut invalid: Vec<(String, &'static str, String)> = Vec::new();
    if route == POST_PROCESS_ROUTE {
        // action: required, enum( 'create-image-subsizes' ).
        let Some(action) = args.get(&key("action")) else {
            let mut response = RestResponse::new(assoc(vec![
                ("code", text(b"rest_missing_callback_param")),
                ("message", text(b"Missing parameter(s): action")),
                (
                    "data",
                    assoc(vec![
                        ("status", Value::Int(400)),
                        ("params", list(vec![text(b"action")])),
                    ]),
                ),
            ]));
            response.status = 400;
            return Ok(Some(response));
        };
        match action {
            Value::String(s) if s == b"create-image-subsizes" => {}
            Value::String(_) => invalid.push((
                "action".into(),
                "rest_not_in_enum",
                "action is not create-image-subsizes.".into(),
            )),
            _ => return unsupported("non-string post-process actions"),
        }
    } else if route == SIDELOAD_ROUTE {
        let Some(size) = args.get(&key("image_size")) else {
            let mut response = RestResponse::new(assoc(vec![
                ("code", text(b"rest_missing_callback_param")),
                ("message", text(b"Missing parameter(s): image_size")),
                (
                    "data",
                    assoc(vec![
                        ("status", Value::Int(400)),
                        ("params", list(vec![text(b"image_size")])),
                    ]),
                ),
            ]));
            response.status = 400;
            return Ok(Some(response));
        };
        if let Err(message) = validate_size_names(ctx, size, "image_size")? {
            invalid.push(("image_size".into(), "rest_not_in_enum", message));
        }
        if let Some(value) = args.get(&key("convert_format")) {
            boolean(value, "convert_format")?;
        }
    } else {
        if let Some(value) = args.get(&key("sub_sizes")) {
            let entries = sub_size_entries(value)?;
            for (index, entry) in entries.iter().enumerate() {
                let param = format!("sub_sizes[{index}][image_size]");
                let Some(size) = entry.get(&key("image_size")) else {
                    return unsupported("finalize sub-sizes without image_size");
                };
                if let Err(message) = validate_size_names(ctx, size, &param)? {
                    invalid.push(("sub_sizes".into(), "rest_not_in_enum", message));
                    break;
                }
            }
        }
    }
    if invalid.is_empty() {
        return Ok(None);
    }
    let names: Vec<&str> = invalid.iter().map(|(name, _, _)| name.as_str()).collect();
    let mut params = PhpArray::new();
    let mut details = PhpArray::new();
    for (name, code, message) in &invalid {
        params.insert(key(name), text(message.as_bytes()));
        details.insert(
            key(name),
            assoc(vec![
                ("code", text(code.as_bytes())),
                ("message", text(message.as_bytes())),
                ("data", Value::Null),
            ]),
        );
    }
    let message = format!("Invalid parameter(s): {}", names.join(", "));
    let mut response = RestResponse::new(assoc(vec![
        ("code", text(b"rest_invalid_param")),
        ("message", text(message.as_bytes())),
        (
            "data",
            assoc(vec![
                ("status", Value::Int(400)),
                ("params", Value::Array(params)),
                ("details", Value::Array(details)),
            ]),
        ),
    ]));
    response.status = 400;
    Ok(Some(response))
}

/// A `type => boolean` argument: rest_is_boolean values only.
fn boolean(value: &Value, name: &str) -> Result<bool, RestError> {
    match value {
        Value::Bool(b) => Ok(*b),
        Value::Int(n) if *n == 0 || *n == 1 => Ok(*n == 1),
        Value::String(s) => match s.to_ascii_lowercase().as_slice() {
            b"true" | b"1" => Ok(true),
            b"false" | b"0" => Ok(false),
            _ => unsupported(format!("invalid boolean REST argument {name}")),
        },
        _ => unsupported(format!("invalid boolean REST argument {name}")),
    }
}

/// The `sub_sizes` entries: a list of objects.
fn sub_size_entries(value: &Value) -> Result<Vec<PhpArray>, RestError> {
    let Value::Array(items) = value else {
        return unsupported("finalize sub_sizes outside arrays");
    };
    if items.iter().count() > 100 {
        return unsupported("finalize sub_sizes past maxItems");
    }
    let mut out = Vec::new();
    for (index, (k, item)) in items.iter().enumerate() {
        if *k != Key::Int(index as i64) {
            return unsupported("finalize sub_sizes outside lists");
        }
        let Value::Array(entry) = item else {
            return unsupported("finalize sub-size entries outside objects");
        };
        for (name, value) in entry.iter() {
            let Key::String(name) = name else {
                return unsupported("finalize sub-size entries with numeric keys");
            };
            let ok = match name.as_slice() {
                b"width" | b"height" | b"filesize" => matches!(value, Value::Int(n) if *n >= 1),
                b"file" | b"original_image" => {
                    matches!(value, Value::String(s) if !s.is_empty())
                }
                b"mime_type" => matches!(value, Value::String(s) if s.starts_with(b"image/")),
                b"image_size" => true,
                _ => false,
            };
            if !ok {
                return unsupported(format!(
                    "finalize sub-size member {} outside its schema",
                    String::from_utf8_lossy(name)
                ));
            }
        }
        out.push(entry.clone());
    }
    Ok(out)
}

/// The sizes validate_image_size_names() accepts: registered sub-sizes and
/// `full` (regular), and the special sizes.
fn regular_sizes<C: RestContext>(ctx: &mut C) -> Result<Vec<String>, RestError> {
    require_unhooked(ctx, "intermediate_image_sizes")?;
    let mut names: Vec<String> = media_writes::registered_subsizes(ctx)?
        .into_iter()
        .map(|s| s.name)
        .collect();
    names.push("full".into());
    names.retain(|n| !SPECIAL_SIZES.contains(&n.as_str()));
    Ok(names)
}

/// The argument schema check (string or non-empty array of non-empty
/// strings), then validate_image_size_names(). Err(message) is the
/// rest_not_in_enum error.
fn validate_size_names<C: RestContext>(
    ctx: &mut C,
    value: &Value,
    param: &str,
) -> Result<Result<(), String>, RestError> {
    let regular = regular_sizes(ctx)?;
    let (items, special_allowed): (Vec<Vec<u8>>, bool) = match value {
        Value::String(s) if !s.is_empty() => (vec![s.clone()], true),
        Value::Array(items) if !items.is_empty() => {
            let mut names = Vec::new();
            for (index, (k, item)) in items.iter().enumerate() {
                if *k != Key::Int(index as i64) {
                    return unsupported("image size lists with keys");
                }
                match item {
                    Value::String(s) if !s.is_empty() => names.push(s.clone()),
                    _ => return unsupported("image size lists outside non-empty strings"),
                }
            }
            (names, false)
        }
        _ => return unsupported("image_size values outside its schema"),
    };
    for item in items {
        let name = String::from_utf8_lossy(&item);
        let valid = regular.iter().any(|r| *r == name)
            || (special_allowed && SPECIAL_SIZES.contains(&name.as_ref()));
        if !valid {
            return Ok(Err(format!("{param} contains an invalid image size.")));
        }
    }
    Ok(Ok(()))
}

/// edit_media_item_permissions_check (also sideload_item_permissions_check).
pub(crate) fn permission<C: RestContext>(
    ctx: &mut C,
    matched: &Matched,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    if !crate::can(ctx, b"upload_files", &[])? {
        return Ok(Err(RestErrorResponse {
            code: "rest_cannot_edit_image",
            message: "Sorry, you are not allowed to upload media on this site.",
            status: crate::auth_required_code(ctx),
        }));
    }
    posts::write_permission(ctx, &posts::ATTACHMENT, matched, false)
}

fn error(code: &'static str, message: &'static str, status: u16) -> Outcome {
    Ok(Err(RestErrorResponse {
        code,
        message,
        status,
    }))
}

fn meta_values<C: RestContext>(
    ctx: &mut C,
    id: i64,
    name: &str,
) -> Result<Vec<Vec<u8>>, RestError> {
    let prefix = ctx.table_prefix();
    let quoted = String::from_utf8_lossy(&wprs_db::esc_sql(name.as_bytes())).into_owned();
    Ok(ctx.query_column(&format!(
        "SELECT meta_value FROM {prefix}postmeta WHERE post_id = {id} AND meta_key = '{quoted}' ORDER BY meta_id"
    ))?)
}

/// get_post_meta( $id, '_wp_attached_file', true ).
fn attached_file_meta<C: RestContext>(ctx: &mut C, id: i64) -> Result<Vec<u8>, RestError> {
    require_unhooked(ctx, "get_post_metadata")?;
    Ok(meta_values(ctx, id, "_wp_attached_file")?
        .into_iter()
        .next()
        .unwrap_or_default())
}

/// get_attached_file( $id, true ): the uploads path of a relative
/// `_wp_attached_file`.
fn attached_file<C: RestContext>(ctx: &mut C, id: i64) -> Result<Option<PathBuf>, RestError> {
    let file = attached_file_meta(ctx, id)?;
    if file.is_empty() {
        return Ok(None);
    }
    if file.starts_with(b"/") || file.contains(&b'\\') || file.contains(&b':') {
        return unsupported("absolute attached file paths");
    }
    let Some(basedir) = ctx.uploads_basedir() else {
        return unsupported("uploads without a configured content directory");
    };
    Ok(Some(PathBuf::from(format!(
        "{}/{}",
        basedir.display(),
        String::from_utf8_lossy(&file)
    ))))
}

/// get_attachment_upload_subdir( $attached_file ).
fn upload_subdir(attached: &Path, basedir: &Path) -> Option<Vec<u8>> {
    let base = basedir.to_string_lossy().trim_end_matches('/').to_string();
    let dir = attached.parent()?.to_string_lossy().into_owned();
    if dir != base && !dir.starts_with(&format!("{base}/")) {
        return None;
    }
    let subdir = dir[base.len()..].to_string();
    if subdir.split('/').any(|part| part == "..") {
        return None;
    }
    Some(subdir.into_bytes())
}

/// wp_get_attachment_metadata( $id, true ).
fn attachment_metadata<C: RestContext>(ctx: &mut C, id: i64) -> Result<Option<Value>, RestError> {
    require_unhooked(ctx, "get_post_metadata")?;
    Ok(meta_values(ctx, id, "_wp_attachment_metadata")?
        .into_iter()
        .next()
        .map(|stored| wprs_php::storage::decode_stored(&stored)))
}

/// add_post_meta( $id, '_wp_sideloaded_file', wp_slash( $name ) ).
fn add_provenance<C: RestContext>(ctx: &mut C, id: i64, name: &[u8]) -> Result<(), RestError> {
    for hook in [
        "add_post_metadata",
        "sanitize_post_meta__wp_sideloaded_file",
        "sanitize_post_meta__wp_sideloaded_file_for_attachment",
        "add_post_meta",
        "added_post_meta",
    ] {
        require_unhooked(ctx, hook)?;
    }
    ctx.insert_row(
        "postmeta",
        &[
            ("post_id", Field::Int(id)),
            ("meta_key", Field::text(SIDELOAD_FILE_NAME)),
            ("meta_value", Field::Text(name.to_vec())),
        ],
    )
    .map_err(|e| RestError::Unsupported(e.to_string()))?;
    Ok(())
}

/// delete_post_meta( $id, '_wp_sideloaded_file', wp_slash( $name ) ).
fn delete_provenance<C: RestContext>(ctx: &mut C, id: i64, name: &[u8]) -> Result<(), RestError> {
    for hook in [
        "delete_post_metadata",
        "delete_post_meta",
        "deleted_post_meta",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let prefix = ctx.table_prefix();
    let value = String::from_utf8_lossy(&wprs_db::esc_sql(name)).into_owned();
    ctx.query_column(&format!(
        "DELETE FROM {prefix}postmeta WHERE post_id = {id} AND meta_key = '{SIDELOAD_FILE_NAME}' AND meta_value = '{value}'"
    ))?;
    Ok(())
}

/// wp_attachment_is( 'image' ) || wp_attachment_is( 'pdf' ).
fn image_or_pdf<C: RestContext>(
    ctx: &mut C,
    post: &wprs_query::Row,
    id: i64,
) -> Result<bool, RestError> {
    let file = attached_file_meta(ctx, id)?;
    if file.is_empty() {
        return Ok(false);
    }
    let mime = crate::post_writes::field(post, "post_mime_type");
    if mime.starts_with(b"image/") {
        return Ok(true);
    }
    // wp_check_filetype( $file ): the extension `pdf` for application/pdf.
    let ext = wprs_media::filename::extension(&file).to_ascii_lowercase();
    if mime == b"import" {
        return unsupported("imported attachments");
    }
    Ok(ext == b"pdf")
}

/// validate_image_dimensions( $width, $height, $image_size, $attachment_id ).
fn validate_dimensions<C: RestContext>(
    ctx: &mut C,
    width: i64,
    height: i64,
    size: &str,
    id: i64,
) -> Result<Result<(), (&'static str, String)>, RestError> {
    if width <= 0 || height <= 0 {
        return Ok(Err((
            "rest_upload_invalid_dimensions",
            "Uploaded image must have positive dimensions.".into(),
        )));
    }
    if size == "original" {
        if let Some(Value::Array(meta)) = attachment_metadata(ctx, id)?
            && let (Some(w), Some(h)) = (meta.get(&key("width")), meta.get(&key("height")))
        {
            let (w, h) = (w.to_int(), h.to_int());
            if !((width == w && height == h) || (width == h && height == w)) {
                return Ok(Err((
                    "rest_upload_dimension_mismatch",
                    format!(
                        "Uploaded image dimensions ({width}x{height}) do not match original image dimensions ({w}x{h})."
                    ),
                )));
            }
        }
        return Ok(Ok(()));
    }
    if matches!(size, "full" | "scaled" | "animated_video_poster") {
        return Ok(Ok(()));
    }
    let Some(registered) = media_writes::registered_subsizes(ctx)?
        .into_iter()
        .find(|s| s.name == size)
    else {
        return Ok(Err((
            "rest_upload_unknown_size",
            "Unknown image size.".into(),
        )));
    };
    let exceeds = |value: i64, max: i64| max > 0 && value > max + 1;
    if exceeds(width, registered.width) {
        return Ok(Err((
            "rest_upload_dimension_mismatch",
            format!(
                "Uploaded image width ({width}) exceeds maximum for \"{size}\" size ({}).",
                registered.width
            ),
        )));
    }
    if exceeds(height, registered.height) {
        return Ok(Err((
            "rest_upload_dimension_mismatch",
            format!(
                "Uploaded image height ({height}) exceeds maximum for \"{size}\" size ({}).",
                registered.height
            ),
        )));
    }
    Ok(Ok(()))
}

fn error_with_message(code: &str, message: &str, status: u16) -> Outcome {
    let mut response = RestResponse::new(assoc(vec![
        ("code", text(code.as_bytes())),
        ("message", text(message.as_bytes())),
        (
            "data",
            assoc(vec![("status", Value::Int(i64::from(status)))]),
        ),
    ]));
    response.status = status;
    Ok(Ok(response))
}

/// WP_REST_Attachments_Controller::sideload_item.
pub(crate) fn sideload<C: RestContext + 'static>(
    ctx: &mut C,
    matched: &Matched,
    args: &PhpArray,
    raw: RawUpload<'_>,
    file: Option<&UploadedFile>,
) -> Outcome {
    let id = id_of(matched);
    let Some(post) = posts::get_post(ctx, id)? else {
        return error("rest_post_invalid_id", "Invalid post ID.", 404);
    };
    if !image_or_pdf(ctx, &post, id)? {
        return error(
            "rest_post_invalid_id",
            "Invalid post ID. Only images and PDFs can be sideloaded.",
            400,
        );
    }
    let Some(basedir) = ctx.uploads_basedir() else {
        return unsupported("uploads without a configured content directory");
    };
    let attached = attached_file(ctx, id)?;
    let subdir = attached.as_deref().and_then(|a| upload_subdir(a, &basedir));
    let (Some(attached), Some(subdir)) = (attached, subdir) else {
        return error(
            "rest_sideload_attachment_not_in_uploads",
            "The attachment is not stored in the uploads directory, so a file cannot be sideloaded for it.",
            403,
        );
    };
    // convert_format=false: image_editor_output_format returns an empty
    // array; nothing wprs accepts is converted either way.
    if let Some(value) = args.get(&key("convert_format")) {
        boolean(value, "convert_format")?;
    }
    let image_size = args
        .get(&key("image_size"))
        .cloned()
        .ok_or_else(|| RestError::Unsupported("sideload without image_size".into()))?;
    let size_names: Vec<String> = match &image_size {
        Value::String(s) => vec![String::from_utf8_lossy(s).into_owned()],
        Value::Array(items) => items
            .iter()
            .map(|(_, v)| String::from_utf8_lossy(&bytes_of(v)).into_owned())
            .collect(),
        _ => return unsupported("image_size values outside its schema"),
    };
    if let Value::String(s) = &image_size
        && matches!(s.as_slice(), b"source_original" | b"animated_video")
    {
        return unsupported("sideloading source-format originals and animated-GIF videos");
    }
    let attachment_filename =
        wprs_media::filename::basename(attached.to_string_lossy().as_bytes()).to_vec();
    let target = SideloadTarget {
        subdir,
        attachment_filename: attachment_filename.clone(),
    };
    let (handled, _) = match media_writes::receive_upload(ctx, &raw, file, None, Some(&target))? {
        Ok(received) => received,
        Err(error) => return Ok(Err(error)),
    };
    let path = handled.file.clone();
    let remove = |path: &Path| {
        let _ = std::fs::remove_file(path);
    };
    let data = std::fs::read(&path)
        .map_err(|e| RestError::Unsupported(format!("reading the sideloaded file: {e}")))?;
    let Some(size) = wprs_media::image::getimagesize(&data)? else {
        remove(&path);
        return error(
            "rest_upload_invalid_image",
            "Could not read image dimensions. The file may be corrupted or an unsupported format.",
            400,
        );
    };
    for name in &size_names {
        if let Err((code, message)) = validate_dimensions(ctx, size.width, size.height, name, id)? {
            remove(&path);
            return error_with_message(code, &message, 400);
        }
    }
    let basename = wprs_media::filename::basename(path.to_string_lossy().as_bytes()).to_vec();
    let filesize = data.len() as i64;
    let mut out = PhpArray::new();
    out.insert(key("image_size"), image_size.clone());
    let scalar = match &image_size {
        Value::String(s) => Some(s.as_slice()),
        _ => None,
    };
    match scalar {
        Some(b"animated_video_poster") => {
            out.insert(key("file"), Value::String(basename.clone()));
        }
        Some(b"scaled" | b"original") => {
            out.insert(
                key("original_image"),
                Value::String(attachment_filename.clone()),
            );
            if filesize == 0 {
                remove(&path);
                return error(
                    "rest_sideload_invalid_image",
                    "Unable to read the sideloaded image file.",
                    500,
                );
            }
            if attached != path {
                require_unhooked(ctx, "update_attached_file")?;
                let relative = relative_upload_path(&path, &basedir);
                update_meta(ctx, id, "_wp_attached_file", &Value::String(relative))?;
            }
            out.insert(key("width"), Value::Int(size.width));
            out.insert(key("height"), Value::Int(size.height));
            out.insert(key("filesize"), Value::Int(filesize));
            out.insert(
                key("file"),
                Value::String(relative_upload_path(&path, &basedir)),
            );
        }
        _ => {
            // A regular size, or an array of regular sizes sharing the file.
            out.insert(key("width"), Value::Int(size.width));
            out.insert(key("height"), Value::Int(size.height));
            out.insert(key("file"), Value::String(basename.clone()));
            out.insert(key("mime_type"), text(handled.mime.as_bytes()));
            out.insert(key("filesize"), Value::Int(filesize));
        }
    }
    for name in ["file", "original_image"] {
        if let Some(Value::String(value)) = out.get(&key(name)).cloned()
            && !value.is_empty()
        {
            add_provenance(ctx, id, &value)?;
        }
    }
    Ok(Ok(RestResponse::new(Value::Array(out))))
}

/// get_sideloaded_file_names( $id, $include_provenance ).
fn sideloaded_file_names<C: RestContext>(
    ctx: &mut C,
    id: i64,
    include_provenance: bool,
) -> Result<Vec<Vec<u8>>, RestError> {
    let mut allowed: Vec<Vec<u8>> = Vec::new();
    if include_provenance {
        require_unhooked(ctx, "get_post_metadata")?;
        for stored in meta_values(ctx, id, SIDELOAD_FILE_NAME)? {
            if let Value::String(name) = wprs_php::storage::decode_stored(&stored)
                && !name.is_empty()
            {
                allowed.push(name);
            }
        }
    }
    let attached = attached_file_meta(ctx, id)?;
    if !attached.is_empty() {
        allowed.push(attached.clone());
        allowed.push(wprs_media::filename::basename(&attached).to_vec());
    }
    if let Some(Value::Array(meta)) = attachment_metadata(ctx, id)? {
        let mut stored: Vec<Option<Value>> = [
            "file",
            "original_image",
            "source_image",
            "animated_video",
            "animated_video_poster",
        ]
        .iter()
        .map(|k| meta.get(&key(k)).cloned())
        .collect();
        if let Some(Value::Array(sizes)) = meta.get(&key("sizes")) {
            for (_, size) in sizes.iter() {
                stored.push(match size {
                    Value::Array(size) => size.get(&key("file")).cloned(),
                    _ => None,
                });
            }
        }
        for name in stored.into_iter().flatten() {
            if let Value::String(name) = name
                && !name.is_empty()
            {
                allowed.push(name.clone());
                allowed.push(wprs_media::filename::basename(&name).to_vec());
            }
        }
    }
    let mut unique: Vec<Vec<u8>> = Vec::new();
    for name in allowed {
        if !unique.contains(&name) {
            unique.push(name);
        }
    }
    Ok(unique)
}

/// WP_REST_Attachments_Controller::finalize_item.
pub(crate) fn finalize<C: RestContext + 'static>(
    ctx: &mut C,
    matched: &Matched,
    args: &PhpArray,
) -> Outcome {
    let id = id_of(matched);
    if posts::get_post(ctx, id)?.is_none() {
        return error("rest_post_invalid_id", "Invalid post ID.", 404);
    }
    if args.get(&key("_fields")).is_some() {
        return unsupported("finalize responses with _fields");
    }
    let sub_sizes = match args.get(&key("sub_sizes")) {
        Some(value) => sub_size_entries(value)?,
        None => Vec::new(),
    };
    // validate_sub_size_provenance.
    let allowed = sideloaded_file_names(ctx, id, true)?;
    for entry in &sub_sizes {
        for name in ["file", "original_image"] {
            let Some(value) = entry.get(&key(name)) else {
                continue;
            };
            let known = matches!(value, Value::String(s) if allowed.contains(s));
            if !known {
                return error(
                    "rest_invalid_sub_size_file",
                    "Invalid sub-size file name. File names must have been produced by a prior sideload for this attachment.",
                    400,
                );
            }
        }
    }
    for hook in [
        "wp_get_attachment_metadata",
        "wp_generate_attachment_metadata",
        "wp_update_attachment_metadata",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let mut metadata = match attachment_metadata(ctx, id)? {
        Some(Value::Array(meta)) => meta,
        _ => PhpArray::new(),
    };
    let nonempty = |entry: &PhpArray, name: &str| -> Option<Value> {
        entry.get(&key(name)).filter(|v| v.to_bool()).cloned()
    };
    let or_zero = |entry: &PhpArray, name: &str| -> Value {
        entry.get(&key(name)).cloned().unwrap_or(Value::Int(0))
    };
    let size_entry = |entry: &PhpArray, file: Value| -> Value {
        assoc(vec![
            ("width", or_zero(entry, "width")),
            ("height", or_zero(entry, "height")),
            ("file", file),
            (
                "mime-type",
                entry.get(&key("mime_type")).cloned().unwrap_or(text(b"")),
            ),
            ("filesize", or_zero(entry, "filesize")),
        ])
    };
    for entry in &sub_sizes {
        let image_size = entry
            .get(&key("image_size"))
            .cloned()
            .unwrap_or(Value::Null);
        if let Value::Array(names) = &image_size {
            if names
                .iter()
                .any(|(_, n)| SPECIAL_SIZES.iter().any(|s| bytes_of(n) == s.as_bytes()))
            {
                return error(
                    "rest_invalid_sub_size_name",
                    "A grouped sub-size entry may only name regular image sizes.",
                    400,
                );
            }
            let Some(file) = nonempty(entry, "file") else {
                continue;
            };
            let sizes = sizes_of(&mut metadata);
            for (_, name) in names.iter() {
                sizes.insert(
                    Key::from_bytes(bytes_of(name)),
                    size_entry(entry, file.clone()),
                );
            }
            continue;
        }
        let name = bytes_of(&image_size);
        let Some(file) = nonempty(entry, "file") else {
            continue;
        };
        match name.as_slice() {
            b"original" | b"scaled" => {
                if let Some(original) = nonempty(entry, "original_image") {
                    metadata.insert(key("original_image"), original);
                }
                metadata.insert(key("width"), or_zero(entry, "width"));
                metadata.insert(key("height"), or_zero(entry, "height"));
                metadata.insert(key("filesize"), or_zero(entry, "filesize"));
                metadata.insert(key("file"), file);
                if let Some(Value::Array(image_meta)) = metadata.get_mut(&key("image_meta"))
                    && image_meta
                        .get(&key("orientation"))
                        .is_some_and(Value::to_bool)
                {
                    image_meta.insert(key("orientation"), Value::Int(1));
                }
            }
            b"source_original" => {
                metadata.insert(key("source_image"), file);
            }
            b"animated_video" => {
                metadata.insert(key("animated_video"), file);
            }
            b"animated_video_poster" => {
                metadata.insert(key("animated_video_poster"), file);
            }
            _ => {
                let sizes = sizes_of(&mut metadata);
                sizes.insert(Key::from_bytes(name.clone()), size_entry(entry, file));
            }
        }
    }
    update_attachment_metadata(ctx, id, metadata)?;
    // Drop the provenance rows this request consumed.
    let recoverable = sideloaded_file_names(ctx, id, false)?;
    let mut consumed: Vec<Vec<u8>> = Vec::new();
    for entry in &sub_sizes {
        for name in ["file", "original_image"] {
            if let Some(Value::String(value)) = entry.get(&key(name))
                && recoverable.contains(value)
                && !consumed.contains(value)
            {
                consumed.push(value.clone());
            }
        }
    }
    for name in consumed {
        delete_provenance(ctx, id, &name)?;
    }
    if posts::get_post(ctx, id)?.is_none() {
        return error("rest_post_invalid_id", "Invalid post ID.", 404);
    }
    let mut response = posts::written_response(ctx, &posts::ATTACHMENT, id)?;
    response.status = 200;
    Ok(Ok(response))
}

/// `$metadata['sizes'] = $metadata['sizes'] ?? array()`, as a mutable array.
fn sizes_of(metadata: &mut PhpArray) -> &mut PhpArray {
    let present = matches!(metadata.get(&key("sizes")), Some(Value::Array(_)));
    if !present {
        metadata.insert(key("sizes"), Value::Array(PhpArray::new()));
    }
    match metadata.get_mut(&key("sizes")) {
        Some(Value::Array(sizes)) => sizes,
        _ => unreachable!("sizes was just made an array"),
    }
}

/// WP_REST_Attachments_Controller::post_process_item(): the
/// create-image-subsizes action, then the attachment in the edit context.
pub(crate) fn post_process<C: RestContext + 'static>(ctx: &mut C, matched: &Matched) -> Outcome {
    let id = id_of(matched);
    if posts::get_post(ctx, id)?.is_none() {
        return error("rest_post_invalid_id", "Invalid post ID.", 404);
    }
    crate::media_writes::update_image_subsizes(ctx, id)?;
    let mut response = posts::written_response(ctx, &posts::ATTACHMENT, id)?;
    response.status = 200;
    Ok(Ok(response))
}

/// wp_get_attachment_metadata( $id ) as an array (None for none or empty).
pub(crate) fn attachment_metadata_array<C: RestContext>(
    ctx: &mut C,
    id: i64,
) -> Result<Option<PhpArray>, RestError> {
    Ok(match attachment_metadata(ctx, id)? {
        Some(Value::Array(meta)) if !meta.is_empty() => Some(meta),
        _ => None,
    })
}

/// get_attached_file( $id ).
pub(crate) fn attached_file_path<C: RestContext>(
    ctx: &mut C,
    id: i64,
) -> Result<Option<PathBuf>, RestError> {
    attached_file(ctx, id)
}

/// get_post_meta( $id, $key, true ) for a plain string value.
pub(crate) fn meta_value<C: RestContext>(
    ctx: &mut C,
    id: i64,
    name: &str,
) -> Result<Vec<u8>, RestError> {
    Ok(meta_values(ctx, id, name)?
        .into_iter()
        .next()
        .unwrap_or_default())
}

/// This module's REST handlers (see `crate::handlers`).
pub(crate) fn handlers<C: RestContext + 'static>() -> Vec<crate::handlers::Handler<C>> {
    use crate::handlers::{CREATABLE, Handler};
    use crate::media_writes::RawUpload;
    vec![
        Handler::new(SIDELOAD_ROUTE, CREATABLE, |ctx, c| {
            let (body, content_type) = ctx.request_body();
            let body = if c.multipart.is_some() {
                Vec::new()
            } else {
                body.to_vec()
            };
            let content_type = content_type.map(<[u8]>::to_vec);
            let raw = RawUpload {
                body: &body,
                content_type: content_type.as_deref(),
                disposition: ctx.request_header("content-disposition"),
                md5: ctx.request_header("content-md5"),
            };
            let file = c.multipart.and_then(|m| m.file.as_ref());
            sideload(ctx, c.matched, c.args, raw, file)
        }),
        Handler::new(FINALIZE_ROUTE, CREATABLE, |ctx, c| {
            finalize(ctx, c.matched, c.args)
        }),
        Handler::new(POST_PROCESS_ROUTE, CREATABLE, |ctx, c| {
            post_process(ctx, c.matched)
        }),
    ]
}

/// The argument check of each endpoint.
pub(crate) fn validators<C: RestContext>() -> Vec<crate::handlers::Validator<C>> {
    use crate::handlers::{CREATABLE, Validator};
    [SIDELOAD_ROUTE, FINALIZE_ROUTE, POST_PROCESS_ROUTE]
        .into_iter()
        .map(|route| {
            Validator::new(route, CREATABLE, |ctx, v| {
                validate_params(ctx, v.route, v.args)
            })
        })
        .collect()
}

/// The permission_callback of each endpoint.
pub(crate) fn permissions<C: RestContext>() -> Vec<crate::handlers::Permission<C>> {
    use crate::handlers::{CREATABLE, Permission};
    vec![
        Permission::new(SIDELOAD_ROUTE, CREATABLE, |ctx, c| {
            permission(ctx, c.matched)
        }),
        Permission::new(FINALIZE_ROUTE, CREATABLE, |ctx, c| {
            permission(ctx, c.matched)
        }),
        // post_process_item_permissions_check(): update_item_permissions_check().
        Permission::new(POST_PROCESS_ROUTE, CREATABLE, |ctx, c| {
            crate::posts::write_permission(ctx, &crate::posts::ATTACHMENT, c.matched, false)
        }),
    ]
}
