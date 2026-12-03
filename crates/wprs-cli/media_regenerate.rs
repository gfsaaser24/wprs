//! `wp media regenerate` (wp-cli/media-command Media_Command::regenerate,
//! WP-CLI 2.11.0), single site.

use super::format::{arg_string, truthy};
use super::{Arg, Assoc, Cli, Halt, unsupported};
use std::path::{Path, PathBuf};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::{QueryContext, Row};

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

/// Utils\get_flag_value(), as PHP truthiness.
pub(super) fn flag(assoc: &Assoc, name: &str) -> bool {
    assoc.get(name).is_some_and(|v| truthy(&arg_string(v)))
}

pub(super) fn query_error(e: wprs_query::QueryError) -> Halt {
    match e {
        wprs_query::QueryError::Unsupported(what) => unsupported(format_args!("{what}")),
        other => super::error(&format!("wprs: {other:?}")),
    }
}

/// The counters process_regeneration() updates by reference.
#[derive(Default)]
struct Tally {
    successes: usize,
    errors: usize,
    skips: usize,
}

/// The run's options, as Media_Command::regenerate() resolves them.
struct Options {
    image_size: String,
    skip_delete: bool,
    only_missing: bool,
    delete_unknown: bool,
}

/// Hooks whose callbacks would change what regeneration reads or writes.
pub(super) const UNHOOKED: &[&str] = &[
    "intermediate_image_sizes",
    "intermediate_image_sizes_advanced",
    "fallback_intermediate_image_sizes",
    "wp_generate_attachment_metadata",
    "wp_update_attachment_metadata",
    "wp_get_attachment_metadata",
    "get_attached_file",
    "wp_get_original_image_path",
    "image_resize_dimensions",
    "wp_image_editors",
    "big_image_size_threshold",
];

/// Media_Command::regenerate().
pub(super) fn regenerate(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    // get_attached_file() resolves against ABSPATH's wp-content/uploads.
    let _ = crate::login::INSTALL_ROOT.set(cli.root.clone());
    for hook in UNHOOKED {
        crate::admin::require_unhooked(&mut cli.ctx, hook).map_err(unsupported)?;
    }
    let image_size = match assoc.get("image_size") {
        Some(Arg::Str(s)) => s.clone(),
        Some(other) => arg_string(other),
        None => String::new(),
    };
    // in_array( $image_size, get_intermediate_image_sizes(), true ).
    if truthy(&image_size) {
        let names = intermediate_image_sizes(cli)?;
        if !names.contains(&image_size) {
            return Err(cli.error(&format!("Unknown image size \"{image_size}\".")));
        }
    }
    if args.is_empty() && !flag(assoc, "yes") {
        if truthy(&image_size) {
            super::confirm(&format!(
                "Do you really want to regenerate the \"{image_size}\" image size for all images?"
            ))?;
        } else {
            super::confirm("Do you really want to regenerate all images?")?;
        }
    }
    let mut skip_delete = flag(assoc, "skip-delete");
    let only_missing = flag(assoc, "only-missing");
    if only_missing {
        skip_delete = true;
    }
    let delete_unknown = flag(assoc, "delete-unknown");
    if delete_unknown {
        skip_delete = false;
    }
    let options = Options {
        image_size: if truthy(&image_size) {
            image_size
        } else {
            String::new()
        },
        skip_delete,
        only_missing,
        delete_unknown,
    };

    let images = get_images(cli, args)?;
    let count = images.len();
    if count == 0 {
        cli.warning("No images found.");
        return Ok(());
    }
    let noun = if count == 1 { "image" } else { "images" };
    cli.log(format!("Found {count} {noun} to regenerate.").as_bytes());

    let mut tally = Tally::default();
    for (index, id) in images.into_iter().enumerate() {
        let progress = format!("{}/{count}", index + 1);
        process_regeneration(cli, id, &options, &progress, &mut tally)?;
    }
    super::report_batch(
        cli,
        "image",
        "regenerate",
        count,
        tally.successes,
        tally.errors,
        Some(tally.skips),
    )
}

/// get_intermediate_image_sizes(): core's default size names, core's
/// additional sizes, then the active theme's add_image_size() names (even
/// those registered at 0x0).
fn intermediate_image_sizes(cli: &mut Cli) -> Result<Vec<String>, Halt> {
    crate::admin::require_unhooked(&mut cli.ctx, "intermediate_image_sizes")
        .map_err(unsupported)?;
    let mut names: Vec<String> = [
        "thumbnail",
        "medium",
        "medium_large",
        "large",
        "1536x1536",
        "2048x2048",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    wprs_theme::classic::load_theme(&mut cli.ctx).map_err(super::menu::theme_error)?;
    let theme_sizes = wprs_theme::ThemeContext::theme_state(&mut cli.ctx)
        .classic
        .image_sizes
        .clone();
    for (name, ..) in theme_sizes {
        // array_keys( $_wp_additional_image_sizes ): a re-registered core
        // additional size keeps its place.
        if name != "1536x1536" && name != "2048x2048" {
            names.push(name);
        }
    }
    Ok(names)
}

/// wp_list_pluck( get_registered_image_sizes(), 'name' ).
fn registered_size_names(cli: &mut Cli) -> Result<Vec<String>, Halt> {
    Ok(super::media::registered_subsizes(cli)?
        .into_iter()
        .map(|s| s.name)
        .collect())
}

/// Media_Command::get_images(): a WP_Query for attachment IDs with `image`
/// plus any additional MIME types, in any status that is not excluded from search.
pub(super) fn get_images_with_mimes(
    cli: &mut Cli,
    args: &[String],
    additional_mime_types: &[&str],
) -> Result<Vec<i64>, Halt> {
    let list = |items: Vec<Value>| {
        let mut array = PhpArray::new();
        for (i, item) in items.into_iter().enumerate() {
            array.insert(Key::Int(i as i64), item);
        }
        Value::Array(array)
    };
    let mut mimes = vec![Value::String(b"image".to_vec())];
    for mime in additional_mime_types {
        mimes.push(Value::String(mime.as_bytes().to_vec()));
    }
    let mut vars = PhpArray::new();
    vars.insert(key("post_type"), Value::String(b"attachment".to_vec()));
    vars.insert(
        key("post__in"),
        list(
            args.iter()
                .map(|a| Value::String(a.as_bytes().to_vec()))
                .collect(),
        ),
    );
    vars.insert(key("post_mime_type"), list(mimes));
    vars.insert(key("post_status"), Value::String(b"any".to_vec()));
    vars.insert(key("posts_per_page"), Value::Int(-1));
    vars.insert(key("fields"), Value::String(b"ids".to_vec()));
    vars.insert(key("update_post_meta_cache"), Value::Bool(false));
    vars.insert(key("update_post_term_cache"), Value::Bool(false));
    let mut query = wprs_query::wp_query::WpQuery::default();
    query.query(&mut cli.ctx, vars).map_err(query_error)?;
    Ok(query
        .posts
        .iter()
        .map(wprs_query::wp_query::post_id)
        .collect())
}

fn get_images(cli: &mut Cli, args: &[String]) -> Result<Vec<i64>, Halt> {
    get_images_with_mimes(cli, args, &["application/pdf"])
}

pub(super) fn meta_values(cli: &mut Cli, id: i64, meta_key: &str) -> Result<Vec<Vec<u8>>, Halt> {
    let prefix = cli.ctx.table_prefix();
    let quoted = String::from_utf8_lossy(&wprs_db::esc_sql(meta_key.as_bytes())).into_owned();
    cli.ctx
        .query_column(&format!(
            "SELECT meta_value FROM {prefix}postmeta WHERE post_id = {id} AND meta_key = '{quoted}' ORDER BY meta_id"
        ))
        .map_err(query_error)
}

/// wp_get_attachment_metadata( $id ): the unserialized meta, or false.
pub(super) fn attachment_metadata(cli: &mut Cli, id: i64) -> Result<Option<Value>, Halt> {
    Ok(meta_values(cli, id, "_wp_attachment_metadata")?
        .into_iter()
        .next()
        .map(|raw| wprs_php::storage::decode_stored(&raw)))
}

pub(super) fn post_row(cli: &mut Cli, id: i64) -> Result<Row, Halt> {
    wprs_query::cache::get_post(&mut cli.ctx, id)
        .map_err(query_error)?
        .ok_or_else(|| super::error("wprs: the attachment vanished."))
}

/// Media_Command::get_attached_file(): wp_get_original_image_path(), then
/// get_attached_file().
pub(super) fn attached_file(cli: &mut Cli, post: &Row, id: i64) -> Result<Option<PathBuf>, Halt> {
    let file = wprs_rest::media_writes::get_attached_file(&mut cli.ctx, id)
        .map_err(super::term::rest_error)?;
    let is_image = super::post::row_text(post, "post_mime_type").starts_with(b"image/");
    if is_image
        && let Some(file) = &file
        && let Some(Value::Array(meta)) = attachment_metadata(cli, id)?
        && let Some(original) = meta.get(&key("original_image"))
        && original.to_bool()
    {
        let Value::String(name) = original else {
            return Err(unsupported("non-string original_image metadata"));
        };
        // path_join( dirname( $image_file ), $original_image ).
        let name = String::from_utf8_lossy(name).into_owned();
        if name.starts_with('/') {
            return Ok(Some(PathBuf::from(name)));
        }
        let dir = file.parent().unwrap_or(Path::new("."));
        return Ok(Some(dir.join(name)));
    }
    Ok(file)
}

/// Attachment description used by Media_Command::process_regeneration() and
/// Media_Command::process_orientation_fix().
pub(super) fn att_desc(cli: &mut Cli, post: &Row, id: i64) -> Result<String, Halt> {
    let title = wprs_feeds::content::get_the_title(&mut cli.ctx, post)
        .map_err(|e| unsupported(format_args!("get_the_title here ({e:?})")))?;
    let title = String::from_utf8_lossy(&title).into_owned();
    Ok(if title.is_empty() {
        if meta_values(cli, id, "_cover_hash")?.is_empty() {
            format!("\"(no title)\" (ID {id})")
        } else {
            format!("cover attachment (ID {id})")
        }
    } else {
        format!("\"{title}\" (ID {id})")
    })
}

/// Media_Command::process_regeneration().
fn process_regeneration(
    cli: &mut Cli,
    id: i64,
    options: &Options,
    progress: &str,
    tally: &mut Tally,
) -> Result<(), Halt> {
    let post = post_row(cli, id)?;
    let att_desc = att_desc(cli, &post, id)?;
    let thumbnail_desc = if options.image_size.is_empty() {
        "thumbnail".to_string()
    } else {
        format!("\"{}\" thumbnail", options.image_size)
    };

    let fullsizepath = match attached_file(cli, &post, id)? {
        Some(path) if path.exists() => path,
        _ => {
            cli.warning(&format!("Can't find {att_desc}."));
            tally.errors += 1;
            return Ok(());
        }
    };
    let mime = String::from_utf8_lossy(super::post::row_text(&post, "post_mime_type")).into_owned();
    if mime == "application/pdf" {
        return Err(unsupported("media regenerate for PDF attachments"));
    }
    let original_meta = attachment_metadata(cli, id)?;

    if options.delete_unknown {
        delete_unknown_image_sizes(cli, id, &fullsizepath, original_meta)?;
        cli.log(format!("{progress} Deleted unknown image sizes for {att_desc}.").as_bytes());
        tally.successes += 1;
        return Ok(());
    }

    let needs = needs_regeneration(cli, id, &fullsizepath, options, original_meta.clone())?;
    if options.only_missing && !needs {
        cli.log(
            format!("{progress} No {thumbnail_desc} regeneration needed for {att_desc}.")
                .as_bytes(),
        );
        tally.successes += 1;
        return Ok(());
    }

    if !options.image_size.is_empty() {
        return Err(unsupported(
            "media regenerate --image_size sub-size generation",
        ));
    }
    // wp_generate_attachment_metadata() makes core's sizes only.
    let core_sizes = wprs_rest::media_writes::registered_subsizes(&mut cli.ctx)
        .map_err(super::term::rest_error)?;
    if super::media::registered_subsizes(cli)? != core_sizes {
        return Err(unsupported(
            "media regenerate with theme-registered image sizes",
        ));
    }
    let Some(basedir) = wprs_rest::RestContext::uploads_basedir(&cli.ctx) else {
        return Err(unsupported(
            "uploads without a configured content directory",
        ));
    };
    let metadata = wprs_rest::media_writes::generate_attachment_metadata(
        &mut cli.ctx,
        id,
        &fullsizepath,
        &mime,
        &basedir,
    )
    .map_err(super::term::rest_error)?;
    if metadata.is_empty() {
        cli.warning(&format!("No metadata. (ID {id})"));
        cli.log(format!("{progress} Couldn't regenerate thumbnails for {att_desc}.").as_bytes());
        tally.errors += 1;
        return Ok(());
    }
    if metadata.iter().count() == 1 && metadata.get(&key("filesize")).is_some() {
        cli.warning(&format!("Read error while retrieving metadata. (ID {id})"));
        cli.log(format!("{progress} Couldn't regenerate thumbnails for {att_desc}.").as_bytes());
        tally.errors += 1;
        return Ok(());
    }
    wprs_rest::media_writes::update_attachment_metadata(&mut cli.ctx, id, metadata)
        .map_err(super::term::rest_error)?;
    cli.log(format!("{progress} Regenerated thumbnails for {att_desc}.").as_bytes());
    tally.successes += 1;
    Ok(())
}

/// The `sizes` member of attachment metadata as (name, size info) pairs.
fn meta_sizes(meta: &PhpArray) -> PhpArray {
    match meta.get(&key("sizes")) {
        Some(Value::Array(sizes)) => sizes.clone(),
        _ => PhpArray::new(),
    }
}

fn size_file(info: &Value) -> Vec<u8> {
    match info {
        Value::Array(info) => info
            .get(&key("file"))
            .map(|v| match v {
                Value::String(s) => s.clone(),
                other => other.to_int().to_string().into_bytes(),
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// `dirname( $fullsizepath ) . '/' . $size_info['file']`.
fn intermediate_path(fullsizepath: &Path, file: &[u8]) -> PathBuf {
    let dir = fullsizepath.parent().unwrap_or(Path::new("/"));
    PathBuf::from(format!(
        "{}/{}",
        dir.to_string_lossy(),
        String::from_utf8_lossy(file)
    ))
}

/// Media_Command::remove_old_images().
fn remove_old_images(meta: &PhpArray, fullsizepath: &Path, image_size: &str) {
    let mut sizes = meta_sizes(meta);
    if sizes.is_empty() {
        return;
    }
    if !image_size.is_empty() {
        match sizes.get(&key(image_size)) {
            Some(info) if info.to_bool() => {
                let info = info.clone();
                sizes = PhpArray::new();
                sizes.insert(key(image_size), info);
            }
            _ => return,
        }
    }
    for (_, info) in sizes.iter() {
        let path = intermediate_path(fullsizepath, &size_file(info));
        if path == fullsizepath {
            continue;
        }
        if path.exists() {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// Media_Command::needs_regeneration() for an image the GD editor loads.
fn needs_regeneration(
    cli: &mut Cli,
    id: i64,
    fullsizepath: &Path,
    options: &Options,
    metadata: Option<Value>,
) -> Result<bool, Halt> {
    let had_metadata = matches!(metadata, Some(Value::Array(_)));
    let image_sizes =
        intermediate_sizes_for_attachment(cli, id, fullsizepath, had_metadata, options)?;
    let mut meta = match metadata {
        Some(Value::Array(meta)) => meta,
        _ => PhpArray::new(),
    };
    if !matches!(meta.get(&key("sizes")), Some(Value::Array(_))) {
        meta.insert(key("sizes"), Value::Array(PhpArray::new()));
    }
    if !options.skip_delete {
        remove_old_images(&meta, fullsizepath, &options.image_size);
    }
    let mut sizes = meta_sizes(&meta);
    if !options.image_size.is_empty() {
        if !image_sizes
            .iter()
            .any(|(name, _, _)| *name == options.image_size)
        {
            return Ok(false);
        }
        match sizes.get(&key(&options.image_size)) {
            Some(info) if info.to_bool() => {
                let info = info.clone();
                sizes = PhpArray::new();
                sizes.insert(key(&options.image_size), info);
            }
            _ => return Ok(true),
        }
    }
    // image_sizes_differ().
    for (name, width, height) in &image_sizes {
        let Some(Value::Array(info)) = sizes.get(&key(name)) else {
            return Ok(true);
        };
        if info.get(&key("width")) != Some(&Value::Int(*width))
            || info.get(&key("height")) != Some(&Value::Int(*height))
        {
            return Ok(true);
        }
    }
    for (_, info) in sizes.iter() {
        let path = intermediate_path(fullsizepath, &size_file(info));
        if path == fullsizepath {
            continue;
        }
        if !path.exists() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Media_Command::get_intermediate_image_sizes_for_attachment(): the sizes
/// image_resize_dimensions() can make from the file, as (name, w, h).
fn intermediate_sizes_for_attachment(
    cli: &mut Cli,
    _id: i64,
    fullsizepath: &Path,
    _had_metadata: bool,
    options: &Options,
) -> Result<Vec<(String, i64, i64)>, Halt> {
    let data = std::fs::read(fullsizepath)
        .map_err(|e| unsupported(format_args!("reading the attachment file ({e})")))?;
    // wp_get_image_editor() with GD: JPEG, PNG and GIF here.
    let size = match wprs_media::image::getimagesize(&data) {
        Ok(Some(size)) if matches!(size.mime, "image/jpeg" | "image/png" | "image/gif") => size,
        _ => {
            return Err(unsupported(
                "media regenerate for images the GD editor may not load",
            ));
        }
    };
    let (width, height) = (size.width, size.height);
    let mut out = Vec::new();
    // get_intermediate_sizes(), then intermediate_image_sizes_advanced
    // (WP-CLI's own --image_size filter when set).
    for sub in super::media::registered_subsizes(cli)? {
        if !options.image_size.is_empty() && sub.name != options.image_size {
            continue;
        }
        let dims = wprs_media::editor::resize_dimensions_crop(
            width, height, sub.width, sub.height, sub.crop,
        );
        if (width != sub.width || height != sub.height)
            && let Some(dims) = dims
        {
            out.push((sub.name, dims.dst_w, dims.dst_h));
        }
    }
    Ok(out)
}

/// Media_Command::delete_unknown_image_sizes().
fn delete_unknown_image_sizes(
    cli: &mut Cli,
    id: i64,
    fullsizepath: &Path,
    original_meta: Option<Value>,
) -> Result<(), Halt> {
    let names = registered_size_names(cli)?;
    let mut meta = match original_meta {
        Some(Value::Array(meta)) => meta,
        Some(Value::Bool(false)) | None => {
            // wp_update_attachment_metadata( $id, false ) returns false.
            return Ok(());
        }
        Some(_) => return Err(unsupported("non-array attachment metadata")),
    };
    if let Some(Value::Array(sizes)) = meta.get(&key("sizes")).cloned() {
        let mut remaining = sizes.clone();
        for (name, info) in sizes.iter() {
            let name = match name {
                Key::String(s) => String::from_utf8_lossy(s).into_owned(),
                Key::Int(n) => n.to_string(),
            };
            if name == "full" || names.contains(&name) {
                continue;
            }
            let path = intermediate_path(fullsizepath, &size_file(info));
            if path == fullsizepath {
                continue;
            }
            if path.exists() {
                let _ = std::fs::remove_file(&path);
            }
            remaining.remove(&key(&name));
        }
        meta.insert(key("sizes"), Value::Array(remaining));
    }
    wprs_rest::media_writes::update_attachment_metadata(&mut cli.ctx, id, meta)
        .map_err(super::term::rest_error)
}
