//! WP_REST_Attachments_Controller reads (rest-api/endpoints/
//! class-wp-rest-attachments-controller.php): the media fields added to the
//! posts controller's response, prepare_links' attached-to link and
//! post-template.php::prepend_attachment / wp_get_attachment_link for the
//! rendered description. Video and audio attachments, image previews of
//! non-images and the edit context refuse.
use crate::url::rest_url;
use crate::{Links, RestContext, RestError, add_link, assoc, require_unhooked, text, unsupported};
use wprs_feeds::content;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::Row;
use wprs_query::wp_query::post_id;

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn basename(path: &[u8]) -> &[u8] {
    let path = path.strip_suffix(b"/").unwrap_or(path);
    path.rsplit(|b| *b == b'/').next().unwrap_or(path)
}

/// Installs the full post-template.php::prepend_attachment over the feeds
/// placeholder for this request.
pub(crate) fn install_prepend_attachment<C: RestContext + 'static>(ctx: &mut C) {
    ctx.hooks().add(
        "the_content",
        "prepend_attachment",
        10,
        wprs_theme::classic::post_template::prepend_attachment_callback::<C>(),
    );
}

/// The attached-to link prepare_links adds for an attachment with a parent.
pub(crate) fn attached_to_link<C: RestContext>(
    ctx: &mut C,
    post: &Row,
    links: &mut Links,
) -> Result<(), RestError> {
    let parent = Value::String(content::field(post, "post_parent")).to_int();
    if parent == 0 {
        return Ok(());
    }
    let Some(parent) = crate::posts::get_post(ctx, parent)? else {
        return Ok(());
    };
    require_unhooked(ctx, "rest_route_for_post")?;
    let parent_type = content::field(&parent, "post_type");
    let base = match parent_type.as_slice() {
        b"post" => "posts",
        b"page" => "pages",
        b"attachment" => "media",
        _ => return unsupported("attached-to links for other post types"),
    };
    let parent_id = post_id(&parent);
    let href = rest_url(ctx, format!("/wp/v2/{base}/{parent_id}").as_bytes())?;
    add_link(
        links,
        "https://api.w.org/attached-to",
        href,
        vec![
            ("embeddable".into(), Value::Bool(true)),
            ("post_type".into(), text(&parent_type)),
            ("id".into(), Value::Int(parent_id)),
        ],
    );
    Ok(())
}

fn empty_object() -> Value {
    Value::Object {
        class: "stdClass".into(),
        properties: PhpArray::new(),
    }
}

/// The fields WP_REST_Attachments_Controller::prepare_item_for_response adds
/// in the view context, after the posts controller's own.
pub(crate) fn media_fields<C: RestContext>(
    ctx: &mut C,
    post: &Row,
    description: Vec<u8>,
    caption: Vec<u8>,
    alt: Vec<u8>,
    edit: bool,
) -> Result<Vec<(&'static str, Value)>, RestError> {
    require_unhooked(ctx, "wp_get_attachment_metadata")?;
    let id = post_id(post);
    let mime = content::field(post, "post_mime_type");
    let is_image = wprs_theme::attachment::wp_attachment_is_image(ctx, id)?;
    let meta = wprs_theme::attachment::wp_get_attachment_metadata(ctx, id)?;
    let media_details = match meta.clone() {
        None => empty_object(),
        Some(mut meta) => {
            let sizes = match meta.get(&key("sizes")) {
                Some(Value::Array(sizes)) if !sizes.is_empty() => Some(sizes.clone()),
                _ => None,
            };
            match sizes {
                Some(sizes) => {
                    let mut out = PhpArray::new();
                    for (size, data) in sizes.iter() {
                        let Value::Array(mut data) = data.clone() else {
                            return unsupported("non-array image size metadata");
                        };
                        if let Some(mime_type) = data.remove(&key("mime-type")) {
                            data.insert(key("mime_type"), mime_type);
                        }
                        let name = match size {
                            Key::Int(n) => n.to_string().into_bytes(),
                            Key::String(s) => s.clone(),
                        };
                        if let Some((src, _, _)) =
                            wprs_theme::attachment::wp_get_attachment_image_src(ctx, id, &name)?
                        {
                            data.insert(key("source_url"), text(&src));
                        }
                        out.insert(size.clone(), Value::Array(data));
                    }
                    if let Some((src, width, height)) =
                        wprs_theme::attachment::wp_get_attachment_image_src(ctx, id, b"full")?
                    {
                        out.insert(
                            key("full"),
                            assoc(vec![
                                ("file", text(basename(&src))),
                                ("width", Value::Int(width)),
                                ("height", Value::Int(height)),
                                ("mime_type", text(&mime)),
                                ("source_url", text(&src)),
                            ]),
                        );
                    }
                    meta.insert(key("sizes"), Value::Array(out));
                }
                None => meta.insert(key("sizes"), empty_object()),
            }
            Value::Array(meta)
        }
    };
    let parent = Value::String(content::field(post, "post_parent")).to_int();
    let source_url = match wprs_theme::attachment::wp_get_attachment_url(ctx, id)? {
        Some(url) => text(&url),
        None => Value::Bool(false),
    };
    // get_attachment_filename / wp_get_original_image_path.
    let file = wprs_theme::attachment::attached_file(ctx, id)?.unwrap_or_default();
    let original = meta
        .as_ref()
        .and_then(|m| match m.get(&key("original_image")) {
            Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        })
        .filter(|_| is_image);
    let filename = match (&original, file.is_empty()) {
        (Some(original), _) => text(basename(original)),
        (None, false) => text(basename(&file)),
        (None, true) => Value::Null,
    };
    // get_attachment_filesize: the metadata size, else the file on disk.
    let filesize = match meta.as_ref().and_then(|m| m.get(&key("filesize"))) {
        Some(size) if size.numeric_value().is_some_and(|n| n.to_int() > 0) => {
            Value::Int(size.to_int())
        }
        // No attached file: nothing is readable.
        _ if original.is_none() && file.is_empty() => Value::Null,
        _ if original.is_none() => {
            // wp_filesize( get_attached_file() ) when the file is readable.
            for hook in ["pre_wp_filesize", "wp_filesize"] {
                require_unhooked(ctx, hook)?;
            }
            let Some(basedir) = ctx.uploads_basedir() else {
                return unsupported("uploads without a configured content directory");
            };
            let relative = String::from_utf8_lossy(&file).into_owned();
            if relative.starts_with('/') || relative.contains(":/") || relative.contains("..") {
                return unsupported("attached files outside the upload folder");
            }
            match std::fs::metadata(basedir.join(relative)) {
                Ok(m) if m.is_file() => Value::Int(m.len() as i64),
                _ => Value::Null,
            }
        }
        _ => return unsupported("attachment file sizes read from disk for original images"),
    };
    let rich = |raw: &str, rendered: &[u8]| {
        if edit {
            assoc(vec![
                ("raw", text(&content::field(post, raw))),
                ("rendered", text(rendered)),
            ])
        } else {
            assoc(vec![("rendered", text(rendered))])
        }
    };
    let missing = if edit {
        Some(missing_image_sizes(ctx, id, is_image, meta.as_ref())?)
    } else {
        None
    };
    let mut fields = vec![
        ("description", rich("post_content", &description)),
        ("caption", rich("post_excerpt", &caption)),
        ("alt_text", text(&alt)),
        (
            "media_type",
            text(if is_image { b"image" } else { b"file" }),
        ),
        ("mime_type", text(&mime)),
        ("media_details", media_details),
        (
            "post",
            if parent != 0 {
                Value::Int(parent)
            } else {
                Value::Null
            },
        ),
        ("source_url", source_url),
    ];
    if let Some(missing) = missing {
        fields.push(("missing_image_sizes", missing));
    }
    fields.push(("filename", filename));
    fields.push(("filesize", filesize));
    if edit && is_image {
        for hook in [
            "image_editor_output_format",
            "image_save_progressive",
            "wp_editor_set_quality",
            "jpeg_quality",
        ] {
            require_unhooked(ctx, hook)?;
        }
        let orientation = meta
            .as_ref()
            .and_then(|m| match m.get(&key("image_meta")) {
                Some(Value::Array(image_meta)) => image_meta.get(&key("orientation")).cloned(),
                _ => None,
            })
            .map_or(0, |o| o.to_int());
        fields.push((
            "exif_orientation",
            Value::Int(if orientation > 0 { orientation } else { 1 }),
        ));
        fields.push(("image_output_format", Value::Null));
        fields.push(("image_save_progressive", Value::Bool(false)));
        // wp_get_image_encode_quality: 86 for WebP, else 82, for every size.
        let quality = if mime == b"image/webp" { 86 } else { 82 };
        fields.push((
            "image_quality",
            assoc(vec![
                ("default", Value::Int(quality)),
                ("sizes", crate::list(Vec::new())),
            ]),
        ));
    }
    Ok(fields)
}

/// array_keys( wp_get_missing_image_subsizes( $id ) ).
fn missing_image_sizes<C: RestContext>(
    ctx: &mut C,
    attachment_id: i64,
    is_image: bool,
    meta: Option<&PhpArray>,
) -> Result<Value, RestError> {
    require_unhooked(ctx, "wp_get_missing_image_subsizes")?;
    if !is_image {
        return Ok(crate::list(Vec::new()));
    }
    let registered = crate::media_writes::registered_subsizes(ctx)?;
    let Some(meta) = meta else {
        return Ok(crate::list(
            registered.iter().map(|s| text(s.name.as_bytes())).collect(),
        ));
    };
    let mut width = meta.get(&key("width")).map_or(0, Value::to_int);
    let mut height = meta.get(&key("height")).map_or(0, Value::to_int);
    // The originally uploaded image's dimensions (wp_get_original_image_path).
    if let Some(Value::String(original)) = meta.get(&key("original_image"))
        && !original.is_empty()
        && original != b"0"
    {
        require_unhooked(ctx, "wp_get_original_image_path")?;
        let attached =
            wprs_theme::attachment::attached_file(ctx, attachment_id)?.unwrap_or_default();
        let Some(basedir) = ctx.uploads_basedir() else {
            return unsupported("uploads without a configured content directory");
        };
        let dir = match attached.iter().rposition(|b| *b == b'/') {
            Some(at) => String::from_utf8_lossy(&attached[..at]).into_owned(),
            None => String::new(),
        };
        let original = String::from_utf8_lossy(original).into_owned();
        if original.contains('/') || dir.split('/').any(|p| p == "..") {
            return unsupported("original image paths outside the upload folder");
        }
        let path = basedir.join(dir).join(original);
        if let Ok(data) = std::fs::read(&path)
            && let Some(size) = wprs_media::image::getimagesize(&data)?
        {
            width = size.width;
            height = size.height;
        }
    }
    let existing = match meta.get(&key("sizes")) {
        Some(Value::Array(sizes)) => sizes.clone(),
        _ => PhpArray::new(),
    };
    let mut missing = Vec::new();
    for size in registered {
        if wprs_media::editor::resize_dimensions_crop(
            width,
            height,
            size.width,
            size.height,
            size.crop,
        )
        .is_some()
            && existing.get(&key(&size.name)).is_none()
        {
            missing.push(text(size.name.as_bytes()));
        }
    }
    Ok(crate::list(missing))
}

/// Fields the attachments controller keeps in the embed context.
pub(crate) const EMBED: &[(&str, &[&str])] = &[
    ("id", &[]),
    ("date", &[]),
    ("slug", &[]),
    ("type", &[]),
    ("link", &[]),
    ("title", &["rendered"]),
    ("author", &[]),
    ("featured_media", &[]),
    ("caption", &["rendered"]),
    ("alt_text", &[]),
    ("media_type", &[]),
    ("mime_type", &[]),
    ("media_details", &[]),
    ("source_url", &[]),
];
