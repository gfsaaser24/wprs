//! Attachment images: get_the_post_thumbnail, wp_get_attachment_image and the
//! image_downsize / srcset / sizes helpers they use (wp-includes/media.php,
//! post.php, post-thumbnail-template.php). Front end only: is_admin() and
//! is_ssl() are false, so the display context and plain scheme apply.
use crate::{ThemeContext, ThemeError};
use wprs_feeds::content;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::Row;

fn unsupported<T>(part: &str) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}
fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}
fn text(value: &[u8]) -> Value {
    Value::String(value.to_vec())
}
fn require_unhooked<C: ThemeContext>(ctx: &mut C, hooks: &[&str]) -> Result<(), ThemeError> {
    for hook in hooks {
        if ctx.hooks().has(hook, None, None).to_bool() {
            return Err(ThemeError::Unsupported(format!("{hook} callbacks")));
        }
    }
    Ok(())
}

pub(crate) fn post_meta<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    name: &str,
) -> Result<Option<Vec<u8>>, ThemeError> {
    if ctx.cache().has_meta(wprs_query::cache::MetaGroup::Post, id) {
        return Ok(wprs_query::cache::get_meta_single(
            ctx,
            wprs_query::cache::MetaGroup::Post,
            id,
            name.as_bytes(),
        )?);
    }
    let prefix = ctx.table_prefix();
    Ok(ctx
        .query_column(&format!(
            "SELECT meta_value FROM {prefix}postmeta WHERE post_id = {id} AND meta_key = '{name}' ORDER BY meta_id ASC LIMIT 1"
        ))?
        .into_iter()
        .next())
}

/// wp_get_upload_dir()['baseurl'] with the default upload_path settings.
fn upload_baseurl<C: ThemeContext>(ctx: &mut C) -> Result<Vec<u8>, ThemeError> {
    require_unhooked(ctx, &["upload_dir"])?;
    for name in ["upload_path", "upload_url_path"] {
        if wprs_options::get(ctx, name, None)?.to_bool() {
            return unsupported("custom upload paths");
        }
    }
    // WP_CONTENT_URL is get_option( 'siteurl' ) . '/wp-content'.
    let Value::String(mut url) = wprs_options::get(ctx, "siteurl", None)? else {
        return unsupported("non-string siteurl");
    };
    url.extend(b"/wp-content/uploads");
    Ok(url)
}

fn basename(path: &[u8]) -> &[u8] {
    let path = path.strip_suffix(b"/").unwrap_or(path);
    path.rsplit(|b| *b == b'/').next().unwrap_or(path)
}

/// _wp_get_attachment_relative_path.
pub fn relative_path(file: &[u8]) -> Vec<u8> {
    wprs_media::srcset::relative_path(file)
}

fn replace(haystack: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    content::replace(haystack, from, to)
}

fn int(value: Option<&Value>) -> i64 {
    value.map_or(0, Value::to_int)
}

fn array(value: Option<&Value>) -> Option<&PhpArray> {
    match value {
        Some(Value::Array(array)) => Some(array),
        _ => None,
    }
}

fn bytes(value: Option<&Value>) -> Option<Vec<u8>> {
    match value {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Int(n)) => Some(n.to_string().into_bytes()),
        _ => None,
    }
}

struct Attachment {
    post: Row,
    /// get_attached_file() relative value (_wp_attached_file).
    file: Vec<u8>,
    /// wp_get_attachment_metadata(), when it is a non-empty array.
    meta: Option<PhpArray>,
}

fn attachment<C: ThemeContext>(ctx: &mut C, id: i64) -> Result<Option<Attachment>, ThemeError> {
    let Some(post) = crate::comments::get_post(ctx, id)? else {
        return Ok(None);
    };
    if content::field(&post, "post_type") != b"attachment" {
        return Ok(None);
    }
    require_unhooked(ctx, &["get_attached_file"])?;
    let file = post_meta(ctx, id, "_wp_attached_file")?.unwrap_or_default();
    if file.starts_with(b"/") || file.get(1) == Some(&b':') {
        return unsupported("absolute attached file paths");
    }
    let stored = match post_meta(ctx, id, "_wp_attachment_metadata")? {
        Some(stored) => wprs_php::storage::decode_stored(&stored),
        None => Value::String(Vec::new()),
    };
    // wp_get_attachment_metadata(): false unless the stored value is a non-empty array,
    // then its filter, then a non-array `sizes` becomes an empty array.
    let meta = match stored {
        Value::Array(stored) if !stored.is_empty() => {
            match wprs_hooks::apply_filters(
                ctx,
                "wp_get_attachment_metadata",
                Value::Array(stored),
                &[Value::Int(id)],
            ) {
                Value::Array(mut meta) => {
                    if meta
                        .get(&key("sizes"))
                        .is_some_and(|s| !matches!(s, Value::Array(_)))
                    {
                        meta.insert(key("sizes"), Value::Array(PhpArray::new()));
                    }
                    (!meta.is_empty()).then_some(meta)
                }
                _ => None,
            }
        }
        _ => None,
    };
    Ok(Some(Attachment { post, file, meta }))
}

/// wp_attachment_is( 'image' ) once the attached file exists: an image/
/// MIME type, or for other types `'image' === $ext`, which no extension is
/// (only the 'import' MIME type checks the extension list).
fn is_image(attachment: &Attachment) -> Result<bool, ThemeError> {
    if attachment.file.is_empty() || attachment.file == b"0" {
        return Ok(false);
    }
    let mime = content::field(&attachment.post, "post_mime_type");
    if mime.starts_with(b"image/") {
        return Ok(true);
    }
    if mime == b"import" {
        return unsupported("image detection from the file extension");
    }
    Ok(false)
}

/// wp_get_attachment_url for the default upload directory.
fn attachment_url<C: ThemeContext>(
    ctx: &mut C,
    attachment: &Attachment,
) -> Result<Vec<u8>, ThemeError> {
    let url = attachment_url_unfiltered(ctx, attachment)?;
    filter_attachment_url(
        ctx,
        Value::String(content::field(&attachment.post, "ID")).to_int(),
        url,
    )
}

/// `apply_filters( 'wp_get_attachment_url', $url, $post->ID )`; a falsy result is an empty URL.
fn filter_attachment_url<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    url: Vec<u8>,
) -> Result<Vec<u8>, ThemeError> {
    let filtered = wprs_hooks::apply_filters(
        ctx,
        "wp_get_attachment_url",
        Value::String(url),
        &[Value::Int(id)],
    );
    Ok(if filtered.to_bool() {
        filtered.to_string_bytes()
    } else {
        Vec::new()
    })
}

fn attachment_url_unfiltered<C: ThemeContext>(
    ctx: &mut C,
    attachment: &Attachment,
) -> Result<Vec<u8>, ThemeError> {
    if attachment.file.is_empty() || attachment.file == b"0" {
        // The pre-2.7 fallback on the GUID (get_the_guid).
        require_unhooked(ctx, &["get_the_guid"])?;
        return Ok(content::field(&attachment.post, "guid"));
    }
    let mut url = upload_baseurl(ctx)?;
    if attachment
        .file
        .windows(18)
        .any(|w| w == b"wp-content/uploads")
    {
        url.push(b'/');
        url.extend(relative_path(&attachment.file));
        while url.ends_with(b"/") {
            url.pop();
        }
        url.push(b'/');
        url.extend(basename(&attachment.file));
        return Ok(url);
    }
    url.push(b'/');
    url.extend(&attachment.file);
    Ok(url)
}

/// wp_get_attachment_url: the uploads URL of the attached file, else the
/// GUID; `None` stands for PHP's false.
pub fn wp_get_attachment_url<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
) -> Result<Option<Vec<u8>>, ThemeError> {
    let Some(attachment) = attachment(ctx, id)? else {
        return Ok(None);
    };
    let url = if attachment.file.is_empty() || attachment.file == b"0" {
        let guid = crate::classic::post_template::get_the_guid(ctx, &Value::Int(id))?;
        filter_attachment_url(ctx, id, guid)?
    } else {
        attachment_url(ctx, &attachment)?
    };
    Ok((!url.is_empty() && url != b"0").then_some(url))
}

/// wp_get_additional_image_sizes() at the front end: only the two sizes core
/// registers on init (the bundled themes add none).
fn additional_size(size: &[u8]) -> Option<(i64, i64)> {
    match size {
        b"1536x1536" => Some((1536, 1536)),
        b"2048x2048" => Some((2048, 2048)),
        _ => None,
    }
}

fn option_int<C: ThemeContext>(ctx: &mut C, name: &str) -> Result<i64, ThemeError> {
    Ok(wprs_options::get(ctx, name, None)?.to_int())
}

/// image_constrain_size_for_editor( $width, $height, $size, 'display' ) with
/// no $content_width.
fn constrain_for_editor<C: ThemeContext>(
    ctx: &mut C,
    width: i64,
    height: i64,
    size: &[u8],
) -> Result<(i64, i64), ThemeError> {
    // $content_width (a classic theme's) and the theme's add_image_size()
    // registrations; the context is 'display' on the front end.
    let content_width = ctx.feed_state().content_width.unwrap_or(0);
    let theme_size = ctx
        .theme_state()
        .classic
        .image_sizes
        .iter()
        .find(|(name, ..)| name.as_bytes() == size)
        .map(|(_, w, h, _)| (*w, *h));
    let limit = |max: i64| {
        if content_width > 0 {
            content_width.min(max)
        } else {
            max
        }
    };
    let (max_width, max_height) = match size {
        b"thumb" | b"thumbnail" => {
            let w = option_int(ctx, "thumbnail_size_w")?;
            let h = option_int(ctx, "thumbnail_size_h")?;
            if w == 0 && h == 0 { (128, 96) } else { (w, h) }
        }
        b"medium" => (
            option_int(ctx, "medium_size_w")?,
            option_int(ctx, "medium_size_h")?,
        ),
        b"medium_large" => (
            limit(option_int(ctx, "medium_large_size_w")?),
            option_int(ctx, "medium_large_size_h")?,
        ),
        b"large" => (
            limit(option_int(ctx, "large_size_w")?),
            option_int(ctx, "large_size_h")?,
        ),
        other => theme_size
            .or_else(|| {
                let name = std::str::from_utf8(other).ok()?;
                if crate::classic::is_core_image_size_removed(ctx, name) {
                    None
                } else {
                    additional_size(other)
                }
            })
            .unwrap_or((width, height)),
    };
    let mut max = PhpArray::new();
    max.insert(Key::Int(0), Value::Int(max_width));
    max.insert(Key::Int(1), Value::Int(max_height));
    let filtered = wprs_hooks::apply_filters(
        ctx,
        "editor_max_image_size",
        Value::Array(max),
        &[Value::String(size.to_vec()), text(b"display")],
    );
    let (max_width, max_height) = match &filtered {
        Value::Array(a) => (
            a.get(&Key::Int(0)).map_or(0, Value::to_int),
            a.get(&Key::Int(1)).map_or(0, Value::to_int),
        ),
        _ => (0, 0),
    };
    constrain_dimensions(ctx, width, height, max_width, max_height)
}

/// wp_constrain_dimensions.
fn constrain_dimensions<C: ThemeContext>(
    ctx: &mut C,
    width: i64,
    height: i64,
    max_width: i64,
    max_height: i64,
) -> Result<(i64, i64), ThemeError> {
    if max_width == 0 && max_height == 0 {
        return Ok((width, height));
    }
    let (mut width_ratio, mut height_ratio) = (1.0_f64, 1.0_f64);
    let (mut did_width, mut did_height) = (false, false);
    if max_width > 0 && width > 0 && width > max_width {
        width_ratio = max_width as f64 / width as f64;
        did_width = true;
    }
    if max_height > 0 && height > 0 && height > max_height {
        height_ratio = max_height as f64 / height as f64;
        did_height = true;
    }
    let smaller = width_ratio.min(height_ratio);
    let larger = width_ratio.max(height_ratio);
    let ratio = if (width as f64 * larger).round() as i64 > max_width
        || (height as f64 * larger).round() as i64 > max_height
    {
        smaller
    } else {
        larger
    };
    let mut w = ((width as f64 * ratio).round() as i64).max(1);
    let mut h = ((height as f64 * ratio).round() as i64).max(1);
    if did_width && w == max_width - 1 {
        w = max_width;
    }
    if did_height && h == max_height - 1 {
        h = max_height;
    }
    let mut pair = PhpArray::new();
    pair.insert(Key::Int(0), Value::Int(w));
    pair.insert(Key::Int(1), Value::Int(h));
    let filtered = wprs_hooks::apply_filters(
        ctx,
        "wp_constrain_dimensions",
        Value::Array(pair),
        &[
            Value::Int(width),
            Value::Int(height),
            Value::Int(max_width),
            Value::Int(max_height),
        ],
    );
    Ok(match &filtered {
        Value::Array(a) => (
            a.get(&Key::Int(0)).map_or(0, Value::to_int),
            a.get(&Key::Int(1)).map_or(0, Value::to_int),
        ),
        _ => (0, 0),
    })
}

/// wp_image_matches_ratio.
fn matches_ratio<C: ThemeContext>(
    ctx: &mut C,
    source_width: i64,
    source_height: i64,
    target_width: i64,
    target_height: i64,
) -> Result<bool, ThemeError> {
    let (constrained, expected) = if source_width > target_width {
        (
            constrain_dimensions(ctx, source_width, source_height, target_width, 0)?,
            (target_width, target_height),
        )
    } else {
        (
            constrain_dimensions(ctx, target_width, target_height, source_width, 0)?,
            (source_width, source_height),
        )
    };
    Ok((constrained.0 - expected.0).abs() <= 1 && (constrained.1 - expected.1).abs() <= 1)
}

/// image_downsize for a named size: ( url, width, height ).
fn image_downsize<C: ThemeContext>(
    ctx: &mut C,
    attachment: &Attachment,
    size: &[u8],
) -> Result<Option<(Vec<u8>, i64, i64)>, ThemeError> {
    let image = is_image(attachment)?;
    let att_id = Value::String(content::field(&attachment.post, "ID")).to_int();
    let out = wprs_hooks::apply_filters(
        ctx,
        "image_downsize",
        Value::Bool(false),
        &[Value::Int(att_id), Value::String(size.to_vec())],
    );
    if out.to_bool() {
        if let Value::Array(a) = &out
            && let Some(Value::String(url)) = a.get(&Key::Int(0))
        {
            return Ok(Some((
                url.clone(),
                a.get(&Key::Int(1)).map_or(0, Value::to_int),
                a.get(&Key::Int(2)).map_or(0, Value::to_int),
            )));
        }
        return unsupported("an image_downsize filter result that is not an image array");
    }
    let empty = PhpArray::new();
    let meta = attachment.meta.as_ref().unwrap_or(&empty);
    if !image {
        // A non-image uses a rendered preview in sizes['full'], if any.
        let full = array(meta.get(&key("sizes")))
            .and_then(|sizes| array(sizes.get(&key("full"))))
            .is_some_and(|full| !full.is_empty());
        if full {
            return unsupported("downsizing non-image attachments with previews");
        }
        return Ok(None);
    }
    let mut url = attachment_url(ctx, attachment)?;
    let url_basename = basename(&url).to_vec();
    let (mut width, mut height) = (0, 0);
    // image_get_intermediate_size for a string size.
    let intermediate_val = image_get_intermediate_size_with_meta(
        ctx,
        att_id,
        &Value::String(size.to_vec()),
        attachment.meta.as_ref(),
    )?;
    if let Value::Array(data) = intermediate_val
        && !data.is_empty()
    {
        let file = bytes(data.get(&key("file"))).unwrap_or_default();
        url = replace(&url, &url_basename, &file);
        width = int(data.get(&key("width")));
        height = int(data.get(&key("height")));
    } else if size == b"thumbnail" && meta.get(&key("thumb")).is_some() {
        return unsupported("legacy thumb metadata");
    }
    if width == 0
        && height == 0
        && let (Some(w), Some(h)) = (meta.get(&key("width")), meta.get(&key("height")))
    {
        width = w.to_int();
        height = h.to_int();
    }
    if url.is_empty() {
        return Ok(None);
    }
    let (width, height) = constrain_for_editor(ctx, width, height, size)?;
    Ok(Some((url, width, height)))
}

/// wp_calculate_image_srcset for the unedited image metadata.
pub(crate) fn calculate_srcset<C: ThemeContext>(
    ctx: &mut C,
    size: (i64, i64),
    src: &[u8],
    meta: &PhpArray,
) -> Result<Option<Vec<u8>>, ThemeError> {
    calculate_srcset_for(ctx, size, src, meta, 0)
}

/// wp_calculate_image_srcset( $size_array, $image_src, $image_meta, $attachment_id ).
pub(crate) fn calculate_srcset_for<C: ThemeContext>(
    ctx: &mut C,
    size: (i64, i64),
    src: &[u8],
    meta_in: &PhpArray,
    attachment_id: i64,
) -> Result<Option<Vec<u8>>, ThemeError> {
    let mut size_array = PhpArray::new();
    size_array.insert(Key::Int(0), Value::Int(size.0));
    size_array.insert(Key::Int(1), Value::Int(size.1));
    let filtered_meta = wprs_hooks::apply_filters(
        ctx,
        "wp_calculate_image_srcset_meta",
        Value::Array(meta_in.clone()),
        &[
            Value::Array(size_array.clone()),
            Value::String(src.to_vec()),
            Value::Int(attachment_id),
        ],
    );
    let Value::Array(meta_owned) = filtered_meta else {
        return Ok(None);
    };
    let meta = &meta_owned;
    let Some(sizes) = array(meta.get(&key("sizes"))).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let Some(file) = bytes(meta.get(&key("file"))).filter(|f| f.len() >= 4) else {
        return Ok(None);
    };
    let (image_width, image_height) = size;
    if image_width < 1 {
        return Ok(None);
    }
    let image_basename = basename(&file).to_vec();
    let mut candidates: Vec<(i64, i64, Vec<u8>)> = Vec::new();
    for (_, image) in sizes.iter() {
        let Value::Array(image) = image else { continue };
        candidates.push((
            int(image.get(&key("width"))),
            int(image.get(&key("height"))),
            bytes(image.get(&key("file"))).unwrap_or_default(),
        ));
    }
    let thumbnail_gif = array(sizes.get(&key("thumbnail")))
        .and_then(|t| bytes(t.get(&key("mime-type"))))
        .is_some_and(|mime| mime == b"image/gif");
    if !thumbnail_gif {
        candidates.push((
            int(meta.get(&key("width"))),
            int(meta.get(&key("height"))),
            image_basename,
        ));
    } else if src.windows(file.len()).any(|w| w == file.as_slice()) {
        return Ok(None);
    }
    let mut dirname = relative_path(&file);
    if !dirname.is_empty() && !dirname.ends_with(b"/") {
        dirname.push(b'/');
    }
    let mut base = upload_baseurl(ctx)?;
    if !base.ends_with(b"/") {
        base.push(b'/');
    }
    base.extend(&dirname);
    let src_hash = wprs_media::srcset::edit_hash(basename(src)).map(<[u8]>::to_vec);
    let max_width_value = wprs_hooks::apply_filters(
        ctx,
        "max_srcset_image_width",
        Value::Int(2048),
        &[Value::Array(size_array.clone())],
    );
    let max_width = if max_width_value.to_bool() {
        max_width_value.to_int()
    } else {
        i64::MAX
    };
    // Keyed by width, in PHP array order.
    let mut sources: Vec<(i64, Vec<u8>)> = Vec::new();
    let mut src_matched = false;
    for (width, height, file) in candidates {
        let mut is_src = false;
        let needle = [dirname.as_slice(), &file].concat();
        if !src_matched && !needle.is_empty() && src.windows(needle.len()).any(|w| w == needle) {
            src_matched = true;
            is_src = true;
        }
        if let Some(hash) = &src_hash {
            // ! strpos( $image['file'], $hash ): also skips a match at 0.
            let found = file.windows(hash.len()).position(|w| w == hash.as_slice());
            if !matches!(found, Some(at) if at > 0) {
                continue;
            }
        }
        if max_width != i64::MAX && width > max_width && !is_src {
            continue;
        }
        if matches_ratio(ctx, image_width, image_height, width, height)? {
            let url = [base.as_slice(), &file].concat();
            if is_src {
                sources.retain(|(w, _)| *w != width);
                sources.insert(0, (width, url));
            } else if let Some(existing) = sources.iter_mut().find(|(w, _)| *w == width) {
                existing.1 = url;
            } else {
                sources.push((width, url));
            }
        }
    }
    let mut source_array = PhpArray::new();
    for (width, url) in sources {
        let mut source = PhpArray::new();
        source.insert(key("url"), Value::String(url));
        source.insert(key("descriptor"), text(b"w"));
        source.insert(key("value"), Value::Int(width));
        source_array.insert(Key::Int(width), Value::Array(source));
    }
    let filtered_sources = wprs_hooks::apply_filters(
        ctx,
        "wp_calculate_image_srcset",
        Value::Array(source_array),
        &[
            Value::Array(size_array),
            Value::String(src.to_vec()),
            Value::Array(meta_owned.clone()),
            Value::Int(attachment_id),
        ],
    );
    let Value::Array(filtered_sources) = filtered_sources else {
        return Ok(None);
    };
    if !src_matched || filtered_sources.iter().count() < 2 {
        return Ok(None);
    }
    let mut srcset = Vec::new();
    for (_, source) in filtered_sources.iter() {
        let Value::Array(source) = source else {
            continue;
        };
        let url = source
            .get(&key("url"))
            .map(Value::to_string_bytes)
            .unwrap_or_default();
        srcset.extend(replace(&url, b" ", b"%20"));
        srcset.push(b' ');
        srcset.extend(
            source
                .get(&key("value"))
                .map(Value::to_string_bytes)
                .unwrap_or_default(),
        );
        srcset.extend(
            source
                .get(&key("descriptor"))
                .map(Value::to_string_bytes)
                .unwrap_or_default(),
        );
        srcset.extend(b", ");
    }
    while srcset.last().is_some_and(|b| *b == b' ' || *b == b',') {
        srcset.pop();
    }
    Ok(Some(srcset))
}

/// wp_get_attachment_image( $id, $size, false, $attr ).
pub fn wp_get_attachment_image<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    size: &[u8],
    attr: &[(Vec<u8>, Vec<u8>)],
    post_thumbnail: bool,
) -> Result<Vec<u8>, ThemeError> {
    let attr: Vec<(Vec<u8>, Value)> = attr
        .iter()
        .map(|(name, value)| (name.clone(), text(value)))
        .collect();
    wp_get_attachment_image_with(ctx, id, size, &attr, post_thumbnail)
}

/// is_numeric() for an attribute value.
fn numeric(value: &Value) -> Option<i64> {
    match value {
        Value::Int(n) => Some(*n),
        Value::Float(f) => Some(*f as i64),
        Value::String(_) => value.numeric_value().map(|v| v.to_int()),
        _ => None,
    }
}

/// wp_get_attachment_image( $id, $size, false, $attr ) with PHP-typed
/// attribute values (`'loading' => false` omits the attribute). With
/// `post_thumbnail`, _wp_post_thumbnail_class_filter (which
/// get_the_post_thumbnail() adds for the call) runs after the other
/// wp_get_attachment_image_attributes callbacks.
pub fn wp_get_attachment_image_with<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    size: &[u8],
    attr: &[(Vec<u8>, Value)],
    post_thumbnail: bool,
) -> Result<Vec<u8>, ThemeError> {
    wp_get_attachment_image_resized(ctx, id, size, attr, post_thumbnail, None)
}

/// wp_get_attachment_image_with() under the site-logo block's
/// `wp_get_attachment_image_src` filter: with a non-empty `width` and a
/// source image of known size, the returned width is `width` and the height
/// keeps the ratio.
pub fn wp_get_attachment_image_resized<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    size: &[u8],
    attr: &[(Vec<u8>, Value)],
    post_thumbnail: bool,
    logo_width: Option<f64>,
) -> Result<Vec<u8>, ThemeError> {
    let size_val = text(size);
    let Some(attachment) = attachment(ctx, id)? else {
        return apply_wp_get_attachment_image(
            ctx,
            Vec::new(),
            id,
            size_val,
            false,
            attr_to_value(attr),
        );
    };
    let Some((src, mut width, mut height)) = wp_get_attachment_image_src(ctx, id, size)? else {
        return apply_wp_get_attachment_image(
            ctx,
            Vec::new(),
            id,
            size_val,
            false,
            attr_to_value(attr),
        );
    };
    if let Some(wanted) = logo_width
        && wanted != 0.0
        && width != 0
        && height != 0
    {
        let adjusted = wanted / (width as f64 / height as f64);
        width = wanted as i64;
        height = adjusted as i64;
    }
    let (html, escaped_attrs) = image_tag(
        ctx,
        id,
        &attachment,
        (src, width, height),
        size,
        size_val.clone(),
        attr,
        post_thumbnail,
    )?;
    apply_wp_get_attachment_image(ctx, html, id, size_val, false, Value::Array(escaped_attrs))
}

/// implode( 'x', $size ) for an array image size.
pub(crate) fn implode_size(arr: &PhpArray) -> Result<Vec<u8>, ThemeError> {
    let mut out = Vec::new();
    for (i, (_, value)) in arr.iter().enumerate() {
        if i > 0 {
            out.push(b'x');
        }
        match value {
            Value::String(s) => out.extend(s),
            Value::Int(n) => out.extend(n.to_string().as_bytes()),
            Value::Bool(true) => out.push(b'1'),
            Value::Bool(false) | Value::Null => {}
            Value::Float(_) => return unsupported("float image size array elements"),
            _ => return unsupported("non-scalar image size array elements"),
        }
    }
    Ok(out)
}

fn size_dim(value: Option<&Value>) -> Result<i64, ThemeError> {
    match value {
        None | Some(Value::Null | Value::Bool(false)) => Ok(0),
        Some(Value::Int(n)) => Ok(*n),
        Some(Value::Bool(true)) => Ok(1),
        Some(v @ Value::String(_)) => Ok(v.to_int()),
        Some(Value::Float(_)) => unsupported("float image size array dimensions"),
        Some(_) => unsupported("non-scalar image size array dimensions"),
    }
}

/// wp_get_attachment_image( $id, $size, false, $attr ) accepting either a
/// registered size name or a PHP array size (width, height).
pub fn wp_get_attachment_image_value<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    size: &Value,
    attr: &[(Vec<u8>, Value)],
    post_thumbnail: bool,
) -> Result<Vec<u8>, ThemeError> {
    wp_get_attachment_image_full(ctx, id, size, false, attr, post_thumbnail)
}

/// image_get_intermediate_size( $id, array( $width, $height ) ): the
/// smallest generated size at least as large with the same ratio, else the
/// thumbnail when it is large enough, as ( file, width, height ) constrained
/// to the request.
fn intermediate_size_dims<C: ThemeContext>(
    ctx: &mut C,
    meta: &PhpArray,
    size: (i64, i64),
    strict_zero: bool,
) -> Result<Option<(Vec<u8>, i64, i64)>, ThemeError> {
    let Some(sizes) = array(meta.get(&key("sizes"))).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let (mut full_width, mut full_height) =
        (int(meta.get(&key("width"))), int(meta.get(&key("height"))));
    if meta.get(&key("file")).is_none()
        && let Some(full) = array(sizes.get(&key("full")))
    {
        full_width = int(full.get(&key("width")));
        full_height = int(full.get(&key("height")));
    }
    // $candidates[ width * height ] = $data, in insertion order.
    let mut candidates: Vec<(i64, &PhpArray)> = Vec::new();
    let mut add = |area: i64, data| match candidates.iter_mut().find(|(a, _)| *a == area) {
        Some(entry) => entry.1 = data,
        None => candidates.push((area, data)),
    };
    for (_, data) in sizes.iter() {
        let Value::Array(data) = data else {
            return unsupported("non-array image size metadata");
        };
        let (width, height) = (int(data.get(&key("width"))), int(data.get(&key("height"))));
        if width == size.0 && height == size.1 {
            add(width * height, data);
            break;
        }
        if width >= size.0 && height >= size.1 {
            let same_ratio = if strict_zero {
                matches_ratio(ctx, width, height, full_width, full_height)?
            } else {
                matches_ratio(ctx, width, height, size.0, size.1)?
            };
            if same_ratio {
                add(width * height, data);
            }
        }
    }
    // ksort() then array_shift(): the smallest area.
    let data = if let Some((_, data)) = candidates.iter().min_by_key(|(area, _)| *area) {
        *data
    } else if let Some(thumbnail) = array(sizes.get(&key("thumbnail"))).filter(|t| !t.is_empty())
        && size.0 <= int(thumbnail.get(&key("width")))
        && size.1 <= int(thumbnail.get(&key("width")))
    {
        thumbnail
    } else {
        return Ok(None);
    };
    let (width, height) = constrain_dimensions(
        ctx,
        int(data.get(&key("width"))),
        int(data.get(&key("height"))),
        size.0,
        size.1,
    )?;
    let Some(file) = bytes(data.get(&key("file"))) else {
        return unsupported("intermediate size without a file");
    };
    Ok(Some((file, width, height)))
}

/// image_downsize( $id, $size ) for a PHP array `$size`.
fn image_downsize_array<C: ThemeContext>(
    ctx: &mut C,
    attachment: &Attachment,
    arr: &PhpArray,
) -> Result<Option<(Vec<u8>, i64, i64)>, ThemeError> {
    if arr.is_empty() {
        // ! $size makes image_get_intermediate_size() return false, and
        // image_constrain_size_for_editor() constrains with (null, null) => (0, 0).
        let image = is_image(attachment)?;
        require_unhooked(
            ctx,
            &[
                "image_downsize",
                "image_get_intermediate_size",
                "editor_max_image_size",
            ],
        )?;
        let empty = PhpArray::new();
        let meta = attachment.meta.as_ref().unwrap_or(&empty);
        if !image {
            let full = array(meta.get(&key("sizes")))
                .and_then(|sizes| array(sizes.get(&key("full"))))
                .is_some_and(|full| !full.is_empty());
            if full {
                return unsupported("downsizing non-image attachments with previews");
            }
            return Ok(None);
        }
        let url = attachment_url(ctx, attachment)?;
        if url.is_empty() {
            return Ok(None);
        }
        let (width, height) = match (meta.get(&key("width")), meta.get(&key("height"))) {
            (Some(w), Some(h)) => (w.to_int(), h.to_int()),
            _ => (0, 0),
        };
        return Ok(Some((url, width, height)));
    }
    let v0 = arr.get(&Key::Int(0));
    let v1 = arr.get(&Key::Int(1));
    let dims = (size_dim(v0)?, size_dim(v1)?);
    let strict_zero = matches!(v0, Some(Value::Int(0))) || matches!(v1, Some(Value::Int(0)));
    image_downsize_dims_inner(ctx, attachment, dims, strict_zero)
}

/// image_downsize( $id, array( $width, $height ) ).
fn image_downsize_dims<C: ThemeContext>(
    ctx: &mut C,
    attachment: &Attachment,
    size: (i64, i64),
) -> Result<Option<(Vec<u8>, i64, i64)>, ThemeError> {
    image_downsize_dims_inner(ctx, attachment, size, size.0 == 0 || size.1 == 0)
}

fn image_downsize_dims_inner<C: ThemeContext>(
    ctx: &mut C,
    attachment: &Attachment,
    size: (i64, i64),
    strict_zero: bool,
) -> Result<Option<(Vec<u8>, i64, i64)>, ThemeError> {
    let image = is_image(attachment)?;
    require_unhooked(
        ctx,
        &[
            "image_downsize",
            "image_get_intermediate_size",
            "editor_max_image_size",
        ],
    )?;
    let empty = PhpArray::new();
    let meta = attachment.meta.as_ref().unwrap_or(&empty);
    if !image {
        let full = array(meta.get(&key("sizes")))
            .and_then(|sizes| array(sizes.get(&key("full"))))
            .is_some_and(|full| !full.is_empty());
        if full {
            return unsupported("downsizing non-image attachments with previews");
        }
        return Ok(None);
    }
    let mut url = attachment_url(ctx, attachment)?;
    let url_basename = basename(&url).to_vec();
    let (mut width, mut height) = (0, 0);
    if let Some((file, w, h)) = intermediate_size_dims(ctx, meta, size, strict_zero)? {
        url = replace(&url, &url_basename, &file);
        width = w;
        height = h;
    }
    if width == 0
        && height == 0
        && let (Some(w), Some(h)) = (meta.get(&key("width")), meta.get(&key("height")))
    {
        width = w.to_int();
        height = h.to_int();
    }
    if url.is_empty() {
        return Ok(None);
    }
    // image_constrain_size_for_editor( $width, $height, $size ) for an
    // array size: the requested width and height are the maximum.
    let (width, height) = constrain_dimensions(ctx, width, height, size.0, size.1)?;
    Ok(Some((url, width, height)))
}

/// wp_get_attachment_image( $id, array( $width, $height ), $icon, $attr ).
/// `icon` is wp_mime_type_icon( $id, '.svg' ) when `$icon` is true; an SVG
/// icon is 48 by 64.
pub fn wp_get_attachment_image_dims<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    size: (i64, i64),
    icon: Option<Vec<u8>>,
    attr: &[(Vec<u8>, Vec<u8>)],
) -> Result<Vec<u8>, ThemeError> {
    require_unhooked(
        ctx,
        &[
            "wp_get_attachment_image_src",
            "wp_get_attachment_image_context",
            "wp_img_tag_add_auto_sizes",
            "wp_get_attachment_image",
        ],
    )?;
    let icon_flag = icon.is_some();
    let Some(attachment) = attachment(ctx, id)? else {
        return Ok(Vec::new());
    };
    let Some(image) = image_src_dims(ctx, &attachment, size, icon)? else {
        return Ok(Vec::new());
    };
    let class = format!("{}x{}", size.0, size.1);
    let attr: Vec<(Vec<u8>, Value)> = attr
        .iter()
        .map(|(name, value)| (name.clone(), text(value)))
        .collect();
    // $size is array( $width, $height ).
    let mut size_arg = PhpArray::new();
    size_arg.insert(Key::Int(0), Value::Int(size.0));
    size_arg.insert(Key::Int(1), Value::Int(size.1));
    let (html, escaped_attrs) = image_tag(
        ctx,
        id,
        &attachment,
        image,
        class.as_bytes(),
        Value::Array(size_arg.clone()),
        &attr,
        false,
    )?;
    apply_wp_get_attachment_image(
        ctx,
        html,
        id,
        Value::Array(size_arg),
        icon_flag,
        Value::Array(escaped_attrs),
    )
}

/// wp_get_attachment_image_src( $id, array( $width, $height ), $icon ):
/// `icon` is wp_mime_type_icon()'s URL when the icon fallback is on.
pub fn wp_get_attachment_image_src_dims<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    size: (i64, i64),
    icon: Option<Vec<u8>>,
) -> Result<Option<(Vec<u8>, i64, i64)>, ThemeError> {
    require_unhooked(ctx, &["wp_get_attachment_image_src"])?;
    let Some(attachment) = attachment(ctx, id)? else {
        return Ok(None);
    };
    image_src_dims(ctx, &attachment, size, icon)
}

/// image_downsize(), then the mime type icon (wp_getimagesize of the SVG
/// icons gives 48x64).
fn image_src_dims<C: ThemeContext>(
    ctx: &mut C,
    attachment: &Attachment,
    size: (i64, i64),
    icon: Option<Vec<u8>>,
) -> Result<Option<(Vec<u8>, i64, i64)>, ThemeError> {
    if let Some(image) = image_downsize_dims(ctx, attachment, size)? {
        return Ok(Some(image));
    }
    require_unhooked(ctx, &["icon_dir"])?;
    match icon {
        Some(src) if !src.is_empty() => {
            if !src.to_ascii_lowercase().ends_with(b".svg") {
                return unsupported("raster mime type icons");
            }
            Ok(Some((src, 48, 64)))
        }
        _ => Ok(None),
    }
}

fn attr_to_value(attr: &[(Vec<u8>, Value)]) -> Value {
    if attr.is_empty() {
        return Value::String(Vec::new());
    }
    let mut a = PhpArray::new();
    for (k, v) in attr {
        a.insert(Key::from_bytes(k.clone()), v.clone());
    }
    Value::Array(a)
}

fn apply_wp_get_attachment_image<C: ThemeContext>(
    ctx: &mut C,
    html: Vec<u8>,
    id: i64,
    size: Value,
    icon: bool,
    attr: Value,
) -> Result<Vec<u8>, ThemeError> {
    let filtered = wprs_hooks::apply_filters(
        ctx,
        "wp_get_attachment_image",
        Value::String(html),
        &[Value::Int(id), size, Value::Bool(icon), attr],
    );
    crate::classic::take_hook_error(ctx)?;
    Ok(filtered.to_string_bytes())
}

/// The rest of wp_get_attachment_image() once the source is known.
#[allow(clippy::too_many_arguments)]
fn image_tag<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    attachment: &Attachment,
    (src, mut width, mut height): (Vec<u8>, i64, i64),
    size: &[u8],
    size_arg: Value,
    attr: &[(Vec<u8>, Value)],
    post_thumbnail: bool,
) -> Result<(Vec<u8>, PhpArray), ThemeError> {
    let alt = post_meta(ctx, id, "_wp_attachment_image_alt")?.unwrap_or_default();
    // trim( strip_tags( get_post_meta( $attachment_id, '_wp_attachment_image_alt', true ) ) ).
    let alt = wprs_php::tags::strip_tags(&alt);
    let alt = wprs_formatting::protocols::trim(&alt).to_vec();
    let class = [b"attachment-".as_slice(), size, b" size-", size].concat();
    // wp_parse_args( $attr, $default_attr ): defaults first, then new keys.
    let mut attrs = PhpArray::new();
    attrs.insert(key("src"), text(&src));
    attrs.insert(key("class"), text(&class));
    attrs.insert(key("alt"), text(&alt));
    for (name, value) in attr {
        attrs.insert(Key::from_bytes(name.clone()), value.clone());
    }
    if attrs.get(&key("width")).and_then(numeric).is_none() {
        attrs.insert(key("width"), Value::Int(width));
    }
    if attrs.get(&key("height")).and_then(numeric).is_none() {
        attrs.insert(key("height"), Value::Int(height));
    }
    let default_context = if post_thumbnail {
        text(b"the_post_thumbnail")
    } else {
        text(b"wp_get_attachment_image")
    };
    let context =
        wprs_hooks::apply_filters(ctx, "wp_get_attachment_image_context", default_context, &[]);
    crate::classic::take_hook_error(ctx)?;
    let loading =
        wprs_feeds::media::wp_get_loading_optimization_attributes(ctx, "img", &attrs, &context)?;
    for (name, value) in loading.iter() {
        attrs.insert(name.clone(), value.clone());
    }
    let decoding_ok = matches!(attrs.get(&key("decoding")), Some(Value::String(v)) if matches!(v.as_slice(), b"async" | b"sync" | b"auto"));
    if !decoding_ok {
        attrs.remove(&key("decoding"));
    }
    for name in ["loading", "fetchpriority"] {
        if attrs.get(&key(name)).is_some_and(|v| !v.to_bool()) {
            attrs.remove(&key(name));
        }
    }
    if !attrs.get(&key("srcset")).is_some_and(Value::to_bool)
        && let Some(meta) = &attachment.meta
    {
        let size_array = (width.abs(), height.abs());
        let srcset = calculate_srcset_for(ctx, size_array, &src, meta, id)?;
        let mut size_val = PhpArray::new();
        size_val.insert(Key::Int(0), Value::Int(size_array.0));
        size_val.insert(Key::Int(1), Value::Int(size_array.1));
        let sizes =
            wp_calculate_image_sizes(ctx, &Value::Array(size_val), Some(&src), Some(meta), id)?;
        let has_sizes = attrs.get(&key("sizes")).is_some_and(Value::to_bool);
        if let Some(srcset) = srcset
            && (sizes.is_some() || has_sizes)
        {
            attrs.insert(key("srcset"), text(&srcset));
            if !has_sizes {
                attrs.insert(key("sizes"), sizes.map_or(Value::Bool(false), |s| text(&s)));
            }
        }
    }
    let add_auto_sizes =
        wprs_hooks::apply_filters(ctx, "wp_img_tag_add_auto_sizes", Value::Bool(true), &[])
            .to_bool();
    crate::classic::take_hook_error(ctx)?;
    let lazy = matches!(attrs.get(&key("loading")), Some(Value::String(v)) if v == b"lazy");
    if add_auto_sizes
        && lazy
        && let Some(Value::String(sizes)) = attrs.get(&key("sizes"))
        && !wprs_feeds::media::sizes_includes_valid_auto(sizes)
    {
        let sizes = [b"auto, ".as_slice(), sizes].concat();
        attrs.insert(key("sizes"), text(&sizes));
    }
    let filtered = wprs_hooks::apply_filters(
        ctx,
        "wp_get_attachment_image_attributes",
        Value::Array(attrs),
        &[content::post_value(&attachment.post), size_arg],
    );
    crate::classic::take_hook_error(ctx)?;
    let Value::Array(mut attrs) = filtered else {
        return unsupported("non-array wp_get_attachment_image_attributes results");
    };
    // _wp_post_thumbnail_class_filter.
    if post_thumbnail && let Some(Value::String(class)) = attrs.get(&key("class")) {
        let class = [class.as_slice(), b" wp-post-image"].concat();
        attrs.insert(key("class"), text(&class));
    }
    if let Some(w) = attrs.get(&key("width")).and_then(numeric) {
        width = w.abs();
    }
    if let Some(h) = attrs.get(&key("height")).and_then(numeric) {
        height = h.abs();
    }
    attrs.remove(&key("width"));
    attrs.remove(&key("height"));
    width = width.abs();
    height = height.abs();
    let hwstring = wprs_media::srcset::image_hwstring(width, height);
    let mut html = b"<img".to_vec();
    let hw_trimmed = hwstring.strip_suffix(b" ").unwrap_or(&hwstring);
    if !hw_trimmed.is_empty() {
        html.push(b' ');
        html.extend(hw_trimmed);
    }
    let mut escaped_attrs = PhpArray::new();
    for (name, value) in attrs.iter() {
        let name_bytes = match name {
            Key::String(s) => s.clone(),
            Key::Int(n) => n.to_string().into_bytes(),
        };
        let value = match value {
            Value::String(s) => s.clone(),
            Value::Int(n) => n.to_string().into_bytes(),
            Value::Bool(true) => b"1".to_vec(),
            Value::Bool(false) | Value::Null => Vec::new(),
            Value::Float(_) => return unsupported("float image attributes"),
            _ => return unsupported("non-scalar image attributes"),
        };
        let escaped = content::esc_attr(ctx, &value)?;
        escaped_attrs.insert(name.clone(), Value::String(escaped.clone()));
        html.extend(b" ");
        html.extend(&name_bytes);
        html.extend(b"=\"");
        html.extend(&escaped);
        html.extend(b"\"");
    }
    html.extend(b" />");
    Ok((html, escaped_attrs))
}

/// get_the_post_thumbnail( $post, $size, $attr ) for a thumbnail ID already
/// read through get_post_thumbnail_id().
pub(crate) fn get_the_post_thumbnail<C: ThemeContext>(
    ctx: &mut C,
    thumbnail_id: i64,
    size: &[u8],
    attr: &[(Vec<u8>, Vec<u8>)],
) -> Result<Vec<u8>, ThemeError> {
    require_unhooked(
        ctx,
        &[
            "post_thumbnail_size",
            "begin_fetch_post_thumbnail_html",
            "end_fetch_post_thumbnail_html",
            "post_thumbnail_html",
        ],
    )?;
    if thumbnail_id == 0 {
        return Ok(Vec::new());
    }
    wp_get_attachment_image(ctx, thumbnail_id, size, attr, true)
}

/// get_attached_file()'s stored relative path (_wp_attached_file), for an
/// existing attachment.
pub fn attached_file<C: ThemeContext>(ctx: &mut C, id: i64) -> Result<Option<Vec<u8>>, ThemeError> {
    Ok(attachment(ctx, id)?.map(|a| a.file))
}

/// wp_get_attachment_metadata(): the decoded metadata when it is a
/// non-empty array.
pub fn wp_get_attachment_metadata<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
) -> Result<Option<PhpArray>, ThemeError> {
    Ok(attachment(ctx, id)?.and_then(|a| a.meta))
}

/// wp_attachment_is_image.
pub fn wp_attachment_is_image<C: ThemeContext>(ctx: &mut C, id: i64) -> Result<bool, ThemeError> {
    match attachment(ctx, id)? {
        Some(attachment) => is_image(&attachment),
        None => Ok(false),
    }
}

/// `image_downsize( $id, $size )` for a named size: the `[ url, width, height ]` triple, or
/// `None` when it returns `false`.
fn image_downsize_by_id<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    size: &[u8],
) -> Result<Option<(Vec<u8>, i64, i64)>, ThemeError> {
    Ok(match attachment(ctx, id)? {
        Some(attachment) => image_downsize(ctx, &attachment, size)?,
        None => {
            // image_downsize() still applies its filter for an id that is not an attachment.
            let out = wprs_hooks::apply_filters(
                ctx,
                "image_downsize",
                Value::Bool(false),
                &[Value::Int(id), Value::String(size.to_vec())],
            );
            match &out {
                Value::Array(a) if out.to_bool() => match a.get(&Key::Int(0)) {
                    Some(Value::String(url)) => Some((
                        url.clone(),
                        a.get(&Key::Int(1)).map_or(0, Value::to_int),
                        a.get(&Key::Int(2)).map_or(0, Value::to_int),
                    )),
                    _ => None,
                },
                _ => None,
            }
        }
    })
}

/// `image_downsize()` result: `[ url, width, height, is_intermediate ]`.
pub type DownsizeInfo = (Vec<u8>, i64, i64, bool);

/// `image_downsize( $id, $size )` as PHP returns it: `[ url, width, height, is_intermediate ]`.
pub fn image_downsize_info<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    size: &[u8],
) -> Result<Option<DownsizeInfo>, ThemeError> {
    let Some((url, w, h)) = image_downsize_by_id(ctx, id, size)? else {
        return Ok(None);
    };
    let intermediate = !size.is_empty() && attachment_has_intermediate(ctx, id, size)?;
    Ok(Some((url, w, h, intermediate)))
}

/// wp_get_attachment_image_src( $id, $size ) without the icon fallback.
pub fn wp_get_attachment_image_src<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    size: &[u8],
) -> Result<Option<(Vec<u8>, i64, i64)>, ThemeError> {
    let image = image_downsize_by_id(ctx, id, size)?;
    // The filter receives array( $url, $width, $height, $is_intermediate ) or false.
    let value = match &image {
        Some((url, w, h)) => {
            let mut a = PhpArray::new();
            a.insert(Key::Int(0), Value::String(url.clone()));
            a.insert(Key::Int(1), Value::Int(*w));
            a.insert(Key::Int(2), Value::Int(*h));
            let intermediate = !size.is_empty() && attachment_has_intermediate(ctx, id, size)?;
            a.insert(Key::Int(3), Value::Bool(intermediate));
            Value::Array(a)
        }
        None => Value::Bool(false),
    };
    let source = wprs_hooks::apply_filters(
        ctx,
        "wp_get_attachment_image_src",
        value,
        &[
            Value::Int(id),
            Value::String(size.to_vec()),
            Value::Bool(false),
        ],
    );
    Ok(match &source {
        Value::Array(a) => match a.get(&Key::Int(0)) {
            Some(Value::String(url)) => Some((
                url.clone(),
                a.get(&Key::Int(1)).map_or(0, Value::to_int),
                a.get(&Key::Int(2)).map_or(0, Value::to_int),
            )),
            _ => None,
        },
        _ => None,
    })
}

/// Whether `$meta['sizes'][ $size ]` exists, i.e. whether image_downsize() used an intermediate size.
fn attachment_has_intermediate<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    size: &[u8],
) -> Result<bool, ThemeError> {
    let Some(attachment) = attachment(ctx, id)? else {
        return Ok(false);
    };
    let empty = PhpArray::new();
    let meta = attachment.meta.as_ref().unwrap_or(&empty);
    Ok(is_image(&attachment)?
        && array(meta.get(&key("sizes")))
            .and_then(|sizes| array(sizes.get(&Key::from_bytes(size.to_vec()))))
            .is_some_and(|data| !data.is_empty()))
}

/// media.php::_wp_get_image_size_from_meta.
pub fn get_image_size_from_meta(size_name: &[u8], meta: &PhpArray) -> Option<(i64, i64)> {
    if size_name == b"full" {
        return Some((
            int(meta.get(&key("width"))).abs(),
            int(meta.get(&key("height"))).abs(),
        ));
    }
    let sizes = array(meta.get(&key("sizes")))?;
    let entry = array(sizes.get(&Key::from_bytes(size_name.to_vec()))).filter(|d| !d.is_empty())?;
    Some((
        int(entry.get(&key("width"))).abs(),
        int(entry.get(&key("height"))).abs(),
    ))
}

/// media.php::wp_calculate_image_srcset.
pub fn wp_calculate_image_srcset<C: ThemeContext>(
    ctx: &mut C,
    size: (i64, i64),
    src: &[u8],
    meta: &PhpArray,
    attachment_id: i64,
) -> Result<Option<Vec<u8>>, ThemeError> {
    calculate_srcset_for(ctx, size, src, meta, attachment_id)
}

/// media.php::wp_calculate_image_sizes.
pub fn wp_calculate_image_sizes<C: ThemeContext>(
    ctx: &mut C,
    size: &Value,
    image_src: Option<&[u8]>,
    image_meta: Option<&PhpArray>,
    attachment_id: i64,
) -> Result<Option<Vec<u8>>, ThemeError> {
    let mut meta_for_filter: Option<PhpArray> = image_meta.cloned();
    let width = match size {
        Value::Array(arr) => arr.get(&Key::Int(0)).map_or(0, |v| v.to_int().abs()),
        Value::String(s) => {
            let loaded;
            let meta = match image_meta {
                Some(m) if !m.is_empty() => Some(m),
                _ if attachment_id != 0 => {
                    loaded = wp_get_attachment_metadata(ctx, attachment_id)?;
                    loaded.as_ref()
                }
                _ => image_meta,
            };
            meta_for_filter = meta.cloned();
            meta.and_then(|m| get_image_size_from_meta(s, m))
                .map_or(0, |(w, _)| w.abs())
        }
        _ => 0,
    };
    if width == 0 {
        return Ok(None);
    }
    let sizes = format!("(max-width: {width}px) 100vw, {width}px").into_bytes();
    let filtered = wprs_hooks::apply_filters(
        ctx,
        "wp_calculate_image_sizes",
        Value::String(sizes),
        &[
            size.clone(),
            image_src.map_or(Value::Null, |s| Value::String(s.to_vec())),
            meta_for_filter.map_or(Value::Null, Value::Array),
            Value::Int(attachment_id),
        ],
    );
    Ok(Some(filtered.to_string_bytes()))
}

/// post.php::wp_mime_type_icon( $attachment_id, '.svg' ) for an attachment.
fn mime_type_icon_for_attachment<C: ThemeContext>(
    ctx: &mut C,
    attachment: &Attachment,
) -> Result<Vec<u8>, ThemeError> {
    require_unhooked(ctx, &["wp_mime_type_icon", "ext2type", "icon_dir"])?;
    const ICONS: [&str; 9] = [
        "archive",
        "audio",
        "code",
        "default",
        "document",
        "interactive",
        "spreadsheet",
        "text",
        "video",
    ];
    const EXT2TYPE: &[(&str, &[&str])] = &[
        (
            "image",
            &[
                "jpg", "jpeg", "jpe", "gif", "png", "bmp", "tif", "tiff", "ico", "heic", "heif",
                "webp", "avif",
            ],
        ),
        (
            "audio",
            &[
                "aac", "ac3", "aif", "aiff", "flac", "m3a", "m4a", "m4b", "mka", "mp1", "mp2",
                "mp3", "ogg", "oga", "ram", "wav", "wma",
            ],
        ),
        (
            "video",
            &[
                "3g2", "3gp", "3gpp", "asf", "avi", "divx", "dv", "flv", "m4v", "mkv", "mov",
                "mp4", "mpeg", "mpg", "mpv", "ogm", "ogv", "qt", "rm", "vob", "wmv",
            ],
        ),
        (
            "document",
            &[
                "doc", "docx", "docm", "dotm", "odt", "pages", "pdf", "xps", "oxps", "rtf", "wp",
                "wpd", "psd", "xcf",
            ],
        ),
        (
            "spreadsheet",
            &["numbers", "ods", "xls", "xlsx", "xlsm", "xlsb"],
        ),
        (
            "interactive",
            &[
                "swf", "key", "ppt", "pptx", "pptm", "pps", "ppsx", "ppsm", "sldx", "sldm", "odp",
            ],
        ),
        ("text", &["asc", "csv", "tsv", "txt"]),
        (
            "archive",
            &[
                "bz2", "cab", "dmg", "gz", "rar", "sea", "sit", "sqx", "tar", "tgz", "zip", "7z",
            ],
        ),
        ("code", &["css", "htm", "html", "php", "js"]),
    ];
    let mut candidates: Vec<String> = Vec::new();
    let file = String::from_utf8_lossy(&attachment.file).into_owned();
    let ext = match file.find('.') {
        Some(at) if at > 0 && !file[at + 1..].is_empty() => {
            let rest = &file[at + 1..];
            rest.rsplit('.').next().unwrap_or(rest).to_string()
        }
        _ => file,
    };
    if !ext.is_empty() {
        candidates.push(ext.clone());
        let lower = ext.to_ascii_lowercase();
        if let Some((ty, _)) = EXT2TYPE
            .iter()
            .find(|(_, exts)| exts.contains(&lower.as_str()))
        {
            candidates.push((*ty).to_string());
        }
    }
    let mime =
        String::from_utf8_lossy(&content::field(&attachment.post, "post_mime_type")).into_owned();
    if !mime.is_empty() {
        let slash = mime.find('/');
        candidates.push(slash.map_or(String::new(), |at| mime[..at].to_string()));
        candidates.push(slash.map_or(mime.clone(), |at| mime[at + 1..].to_string()));
        candidates.push(mime.replace('/', "_"));
    }
    let matched: Vec<&str> = ICONS
        .iter()
        .copied()
        .filter(|icon| candidates.iter().any(|c| c == icon))
        .collect();
    if matched.len() > 1 {
        return unsupported("mime type icons with several matches");
    }
    let icon = matched.first().copied().unwrap_or("default");
    let Value::String(mut site) = wprs_options::get(ctx, "siteurl", None)? else {
        return unsupported("non-string siteurl");
    };
    site.extend(format!("/wp-includes/images/media/{icon}.svg").as_bytes());
    Ok(site)
}

/// post.php::wp_mime_type_icon( $mime = 0, $preferred_ext = '.png' ): the
/// icon URL. Only the two formats the media directory holds (`.png`,
/// `.svg`) are supported, and a mime type that several icons match is
/// refused, since PHP then picks by directory read order.
pub fn wp_mime_type_icon<C: ThemeContext>(
    ctx: &mut C,
    mime: &Value,
    preferred_ext: &Value,
) -> Result<Value, ThemeError> {
    const ICONS: [&str; 9] = [
        "archive",
        "audio",
        "code",
        "default",
        "document",
        "interactive",
        "spreadsheet",
        "text",
        "video",
    ];
    require_unhooked(ctx, &["includes_url"])?;
    // A preferred extension without its leading dot gets one (lower-cased).
    let preferred = match preferred_ext {
        Value::String(text) if !text.is_empty() && text != b"0" => {
            if text.starts_with(b".") {
                text.clone()
            } else {
                [b".".as_slice(), &text.to_ascii_lowercase()].concat()
            }
        }
        _ => return unsupported("mime type icons without a preferred extension"),
    };
    let ext = match preferred.as_slice() {
        b".png" => "png",
        b".svg" => "svg",
        _ => return unsupported("mime type icons of other preferred extensions"),
    };
    let mut post_mimes: Vec<Vec<u8>> = Vec::new();
    let mime_text: Vec<u8>;
    if let Some(numeric) = mime.numeric_value() {
        let id = numeric.to_int();
        let mut found_mime = Vec::new();
        if let Some(post) = crate::comments::get_post(ctx, id)? {
            let post_id = Value::String(content::field(&post, "ID")).to_int();
            require_unhooked(ctx, &["get_attached_file"])?;
            let file = post_meta(ctx, post_id, "_wp_attached_file")?.unwrap_or_default();
            if file.starts_with(b"/") || file.get(1) == Some(&b':') {
                return unsupported("absolute attached file paths");
            }
            // preg_replace( '/^.+?\.([^.]+)$/', '$1', $file ).
            let found = file
                .iter()
                .enumerate()
                .skip(1)
                .find(|(i, b)| {
                    **b == b'.' && !file[i + 1..].is_empty() && !file[i + 1..].contains(&b'.')
                })
                .map(|(i, _)| file[i + 1..].to_vec());
            let ext_found = found.unwrap_or(file);
            if !ext_found.is_empty() && ext_found != b"0" {
                post_mimes.push(ext_found.clone());
                if let Some(group) = wprs_media::mime::ext2type(&ext_found) {
                    post_mimes.push(group.as_bytes().to_vec());
                }
            }
            found_mime = content::field(&post, "post_mime_type");
        }
        mime_text = found_mime;
    } else {
        mime_text = mime.to_string_bytes();
        post_mimes.push(mime_text.clone());
    }
    if !mime_text.is_empty() && mime_text != b"0" {
        // substr( $mime, 0, strpos( $mime, '/' ) ) and substr( $mime, strpos + 1 ):
        // a missing slash reads as false, i.e. 0 and 1.
        let slash = mime_text.iter().position(|b| *b == b'/');
        post_mimes.push(mime_text[..slash.unwrap_or(0)].to_vec());
        post_mimes.push(mime_text[slash.map_or(1, |at| at + 1).min(mime_text.len())..].to_vec());
        post_mimes.push(
            mime_text
                .iter()
                .map(|b| if *b == b'/' { b'_' } else { *b })
                .collect(),
        );
    }
    // wp_match_mime_types( icon names, $post_mimes ) lists the candidates each
    // icon name matches; an icon is only used when such a candidate is the icon
    // name itself (`isset( $types[ $wild ] )`).
    let matched: Vec<&str> = ICONS
        .iter()
        .copied()
        .filter(|icon| icon != &"default")
        .filter(|icon| {
            post_mimes
                .iter()
                .any(|real| real.as_slice() == icon.as_bytes())
        })
        .collect();
    if matched.len() > 1 {
        return unsupported("mime type icons with several matches");
    }
    let icon = matched.first().copied().unwrap_or("default");
    let Value::String(mut default_uri) = wprs_options::get(ctx, "siteurl", None)? else {
        return unsupported("non-string siteurl");
    };
    default_uri.extend(b"/wp-includes/images/media");
    const DEFAULT_ICON_DIR: &[u8] = b"__wprs_default_icon_dir__";
    let icon_dir = wprs_hooks::apply_filters(
        ctx,
        "icon_dir",
        Value::String(DEFAULT_ICON_DIR.to_vec()),
        &[],
    );
    let icon_dir_uri =
        wprs_hooks::apply_filters(ctx, "icon_dir_uri", Value::String(default_uri), &[]);
    let mut dirs_arr = PhpArray::new();
    dirs_arr.insert(Key::from_bytes(icon_dir.to_string_bytes()), icon_dir_uri);
    let dirs = wprs_hooks::apply_filters(ctx, "icon_dirs", Value::Array(dirs_arr), &[]);
    let mut resolved_uri: Option<Vec<u8>> = None;
    if let Value::Array(dirs) = dirs {
        for (k, v) in dirs.iter() {
            let dir_bytes = match k {
                Key::String(b) => b.as_slice(),
                Key::Int(_) => continue,
            };
            if dir_bytes == DEFAULT_ICON_DIR {
                let mut uri = v.to_string_bytes();
                uri.extend(format!("/{icon}.{ext}").as_bytes());
                resolved_uri = Some(uri);
                break;
            }
        }
    }
    let icon_value = match resolved_uri {
        Some(uri) => Value::String(uri),
        None => Value::Bool(false),
    };
    // apply_filters( 'wp_mime_type_icon', $icon, $mime, $post_id ): $mime is the
    // post's mime type (or 0 without a post) for a numeric argument.
    let (filter_mime, post_id) = match mime.numeric_value() {
        Some(numeric) => match crate::comments::get_post(ctx, numeric.to_int())? {
            Some(post) => (
                Value::String(content::field(&post, "post_mime_type")),
                Value::Int(Value::String(content::field(&post, "ID")).to_int()),
            ),
            None => (Value::Int(0), Value::Int(0)),
        },
        None => (mime.clone(), Value::Int(0)),
    };
    Ok(wprs_hooks::apply_filters(
        ctx,
        "wp_mime_type_icon",
        icon_value,
        &[filter_mime, post_id],
    ))
}

/// `(url, width, height, is_intermediate)` returned by `image_downsize()` and
/// `wp_get_attachment_image_src()`.
pub type ImageSrc = (Vec<u8>, i64, i64, bool);

/// image_downsize( $id, $size ) returning `(url, width, height, is_intermediate)`.
fn image_downsize_value<C: ThemeContext>(
    ctx: &mut C,
    attachment: &Attachment,
    size: &Value,
) -> Result<Option<ImageSrc>, ThemeError> {
    let empty = PhpArray::new();
    let meta = attachment.meta.as_ref().unwrap_or(&empty);
    match size {
        Value::Array(arr) => {
            let Some((url, width, height)) = image_downsize_array(ctx, attachment, arr)? else {
                return Ok(None);
            };
            let is_intermediate = if arr.is_empty() {
                false
            } else {
                let v0 = arr.get(&Key::Int(0));
                let v1 = arr.get(&Key::Int(1));
                let dims = (size_dim(v0)?, size_dim(v1)?);
                let strict_zero =
                    matches!(v0, Some(Value::Int(0))) || matches!(v1, Some(Value::Int(0)));
                intermediate_size_dims(ctx, meta, dims, strict_zero)?.is_some()
            };
            Ok(Some((url, width, height, is_intermediate)))
        }
        other => {
            let size_bytes = match other {
                Value::String(s) => s.clone(),
                Value::Int(n) => n.to_string().into_bytes(),
                Value::Bool(true) => b"1".to_vec(),
                Value::Bool(false) | Value::Null => Vec::new(),
                Value::Float(_) => return unsupported("float image sizes"),
                _ => return unsupported("non-scalar image sizes"),
            };
            let Some((url, width, height)) = image_downsize(ctx, attachment, &size_bytes)? else {
                return Ok(None);
            };
            let is_intermediate = !size_bytes.is_empty()
                && size_bytes != b"0"
                && array(meta.get(&key("sizes")))
                    .and_then(|sizes| array(sizes.get(&Key::from_bytes(size_bytes))))
                    .is_some_and(|data| !data.is_empty());
            Ok(Some((url, width, height, is_intermediate)))
        }
    }
}

/// media.php::get_image_tag( $id, $alt, $title, $align, $size = 'medium' ).
pub fn get_image_tag<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    alt: &[u8],
    title: &[u8],
    align: &[u8],
    size: &Value,
) -> Result<Vec<u8>, ThemeError> {
    let (img_src, width, height) = match attachment(ctx, id)? {
        Some(att) => match image_downsize_value(ctx, &att, size)? {
            Some((src, w, h, _)) => (src, w, h),
            None => (Vec::new(), 0, 0),
        },
        None => {
            let out = wprs_hooks::apply_filters(
                ctx,
                "image_downsize",
                Value::Bool(false),
                &[Value::Int(id), size.clone()],
            );
            match &out {
                Value::Array(a) if out.to_bool() => match a.get(&Key::Int(0)) {
                    Some(Value::String(url)) => (
                        url.clone(),
                        a.get(&Key::Int(1)).map_or(0, Value::to_int),
                        a.get(&Key::Int(2)).map_or(0, Value::to_int),
                    ),
                    _ => (Vec::new(), 0, 0),
                },
                _ => (Vec::new(), 0, 0),
            }
        }
    };
    let hwstring = wprs_media::srcset::image_hwstring(width, height);
    let title_attr = if !title.is_empty() && title != b"0" {
        let mut t = b"title=\"".to_vec();
        t.extend(content::esc_attr(ctx, title)?);
        t.extend_from_slice(b"\" ");
        t
    } else {
        Vec::new()
    };
    let value_bytes = |v: &Value| -> Vec<u8> {
        match v {
            Value::String(s) => s.clone(),
            Value::Int(n) => n.to_string().into_bytes(),
            Value::Float(f) => f.to_string().into_bytes(),
            Value::Bool(true) => b"1".to_vec(),
            _ => Vec::new(),
        }
    };
    let size_class = match size {
        Value::Array(arr) => {
            let mut joined = Vec::new();
            for (i, (_, v)) in arr.iter().enumerate() {
                if i > 0 {
                    joined.push(b'x');
                }
                joined.extend(value_bytes(v));
            }
            joined
        }
        other => value_bytes(other),
    };
    let mut class = b"align".to_vec();
    class.extend(content::esc_attr(ctx, align)?);
    class.extend_from_slice(b" size-");
    class.extend(content::esc_attr(ctx, &size_class)?);
    class.extend_from_slice(b" wp-image-");
    class.extend(id.to_string().as_bytes());
    let class = wprs_hooks::apply_filters(
        ctx,
        "get_image_tag_class",
        Value::String(class),
        &[Value::Int(id), Value::String(align.to_vec()), size.clone()],
    )
    .to_string_bytes();
    let mut html = b"<img src=\"".to_vec();
    html.extend(content::esc_url(ctx, &img_src)?);
    html.extend_from_slice(b"\" alt=\"");
    html.extend(content::esc_attr(ctx, alt)?);
    html.extend_from_slice(b"\" ");
    html.extend(&title_attr);
    html.extend(hwstring);
    html.extend_from_slice(b"class=\"");
    html.extend(&class);
    html.extend_from_slice(b"\" />");
    let html = wprs_hooks::apply_filters(
        ctx,
        "get_image_tag",
        Value::String(html),
        &[
            Value::Int(id),
            Value::String(alt.to_vec()),
            Value::String(title_attr),
            Value::String(align.to_vec()),
            size.clone(),
        ],
    )
    .to_string_bytes();
    Ok(html)
}

/// media.php::wp_get_attachment_image_src( $id, $size, $icon ) returning
/// `(url, width, height, is_intermediate)`.
pub fn wp_get_attachment_image_src_value<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    size: &Value,
    icon: bool,
) -> Result<Option<ImageSrc>, ThemeError> {
    let image = match attachment(ctx, id)? {
        Some(attachment) => {
            if let Some(downsize) = image_downsize_value(ctx, &attachment, size)? {
                Some(downsize)
            } else if icon {
                let src = mime_type_icon_for_attachment(ctx, &attachment)?;
                if !src.is_empty() {
                    Some((src, 48, 64, false))
                } else {
                    None
                }
            } else {
                None
            }
        }
        None => {
            let out = wprs_hooks::apply_filters(
                ctx,
                "image_downsize",
                Value::Bool(false),
                &[Value::Int(id), size.clone()],
            );
            match &out {
                Value::Array(a) if out.to_bool() => match a.get(&Key::Int(0)) {
                    Some(Value::String(url)) => Some((
                        url.clone(),
                        a.get(&Key::Int(1)).map_or(0, Value::to_int),
                        a.get(&Key::Int(2)).map_or(0, Value::to_int),
                        a.get(&Key::Int(3)).is_some_and(Value::to_bool),
                    )),
                    _ => None,
                },
                _ => None,
            }
        }
    };
    let value = match &image {
        Some((url, w, h, inter)) => {
            let mut a = PhpArray::new();
            a.insert(Key::Int(0), Value::String(url.clone()));
            a.insert(Key::Int(1), Value::Int(*w));
            a.insert(Key::Int(2), Value::Int(*h));
            a.insert(Key::Int(3), Value::Bool(*inter));
            Value::Array(a)
        }
        None => Value::Bool(false),
    };
    let source = wprs_hooks::apply_filters(
        ctx,
        "wp_get_attachment_image_src",
        value,
        &[Value::Int(id), size.clone(), Value::Bool(icon)],
    );
    Ok(match &source {
        Value::Array(a) => match a.get(&Key::Int(0)) {
            Some(Value::String(url)) => Some((
                url.clone(),
                a.get(&Key::Int(1)).map_or(0, Value::to_int),
                a.get(&Key::Int(2)).map_or(0, Value::to_int),
                a.get(&Key::Int(3)).is_some_and(Value::to_bool),
            )),
            _ => None,
        },
        _ => None,
    })
}

/// media.php::wp_get_attachment_image_url( $id, $size, $icon ).
pub fn wp_get_attachment_image_url_value<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    size: &Value,
    icon: bool,
) -> Result<Option<Vec<u8>>, ThemeError> {
    Ok(wp_get_attachment_image_src_value(ctx, id, size, icon)?.map(|(url, ..)| url))
}

/// media.php::wp_get_attachment_image_srcset( $id, $size, $image_meta ).
pub fn wp_get_attachment_image_srcset<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    size: &Value,
    image_meta: Option<&PhpArray>,
) -> Result<Option<Vec<u8>>, ThemeError> {
    let Some((src, width, height, _)) = wp_get_attachment_image_src_value(ctx, id, size, false)?
    else {
        return Ok(None);
    };
    let loaded;
    let meta = match image_meta {
        Some(m) => m,
        None => {
            loaded = wp_get_attachment_metadata(ctx, id)?;
            let Some(m) = loaded.as_ref() else {
                return Ok(None);
            };
            m
        }
    };
    calculate_srcset(ctx, (width.abs(), height.abs()), &src, meta)
}

/// media.php::wp_get_attachment_image_sizes( $id, $size, $image_meta ).
pub fn wp_get_attachment_image_sizes<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    size: &Value,
    image_meta: Option<&PhpArray>,
) -> Result<Option<Vec<u8>>, ThemeError> {
    let Some((src, width, height, _)) = wp_get_attachment_image_src_value(ctx, id, size, false)?
    else {
        return Ok(None);
    };
    let loaded;
    let meta = match image_meta {
        Some(m) => Some(m),
        None => {
            loaded = wp_get_attachment_metadata(ctx, id)?;
            loaded.as_ref()
        }
    };
    let mut size_arr = PhpArray::new();
    size_arr.insert(Key::Int(0), Value::Int(width.abs()));
    size_arr.insert(Key::Int(1), Value::Int(height.abs()));
    wp_calculate_image_sizes(ctx, &Value::Array(size_arr), Some(&src), meta, id)
}

/// media.php::wp_get_attachment_image( $id, $size, $icon, $attr ).
pub fn wp_get_attachment_image_full<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    size: &Value,
    icon: bool,
    attr: &[(Vec<u8>, Value)],
    post_thumbnail: bool,
) -> Result<Vec<u8>, ThemeError> {
    let Some((src, width, height, _)) = wp_get_attachment_image_src_value(ctx, id, size, icon)?
    else {
        return apply_wp_get_attachment_image(
            ctx,
            Vec::new(),
            id,
            size.clone(),
            icon,
            attr_to_value(attr),
        );
    };
    let Some(attachment) = attachment(ctx, id)? else {
        return apply_wp_get_attachment_image(
            ctx,
            Vec::new(),
            id,
            size.clone(),
            icon,
            attr_to_value(attr),
        );
    };
    let size_class = match size {
        Value::Array(arr) => implode_size(arr)?,
        Value::String(s) => s.clone(),
        Value::Int(n) => n.to_string().into_bytes(),
        Value::Bool(true) => b"1".to_vec(),
        Value::Bool(false) | Value::Null => Vec::new(),
        Value::Float(_) => return unsupported("float image sizes"),
        _ => return unsupported("non-scalar image sizes"),
    };
    let (html, escaped_attrs) = image_tag(
        ctx,
        id,
        &attachment,
        (src, width, height),
        &size_class,
        size.clone(),
        attr,
        post_thumbnail,
    )?;
    apply_wp_get_attachment_image(
        ctx,
        html,
        id,
        size.clone(),
        icon,
        Value::Array(escaped_attrs),
    )
}

/// wp_get_attachment_image_url( $id, array( $width, $height ) ): the URL
/// image_downsize picks for a box (image_get_intermediate_size's array
/// branch, else the full image).
pub fn image_url_for_box<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    width: i64,
    height: i64,
) -> Result<Option<Vec<u8>>, ThemeError> {
    require_unhooked(
        ctx,
        &[
            "wp_get_attachment_image_src",
            "image_downsize",
            "image_get_intermediate_size",
        ],
    )?;
    let Some(attachment) = attachment(ctx, id)? else {
        return Ok(None);
    };
    if !is_image(&attachment)? {
        return unsupported("site icons that are not images");
    }
    let empty = PhpArray::new();
    let meta = attachment.meta.clone().unwrap_or_default();
    let meta = if attachment.meta.is_some() {
        &meta
    } else {
        &empty
    };
    let mut url = attachment_url(ctx, &attachment)?;
    let url_basename = basename(&url).to_vec();
    let mut candidates: Vec<(i64, Vec<u8>)> = Vec::new();
    if let Some(sizes) = array(meta.get(&key("sizes"))) {
        if meta.get(&key("file")).is_none() {
            return unsupported("intermediate sizes without a file");
        }
        for (_, data) in sizes.iter() {
            let Value::Array(data) = data else { continue };
            let (w, h) = (int(data.get(&key("width"))), int(data.get(&key("height"))));
            let Some(file) = bytes(data.get(&key("file"))) else {
                continue;
            };
            if w == width && h == height {
                candidates.retain(|(area, _)| *area != w * h);
                candidates.push((w * h, file));
                break;
            }
            if w >= width && h >= height && matches_ratio(ctx, w, h, width, height)? {
                // $candidates[ area ] = $data: a later size of the same area wins.
                candidates.retain(|(area, _)| *area != w * h);
                candidates.push((w * h, file));
            }
        }
        if !candidates.is_empty() {
            candidates.sort_by_key(|(area, _)| *area);
        } else if let Some(thumb) = array(sizes.get(&key("thumbnail")))
            && int(thumb.get(&key("width"))) >= width
            && int(thumb.get(&key("width"))) >= height
            && let Some(file) = bytes(thumb.get(&key("file")))
        {
            candidates.push((0, file));
        }
    }
    if let Some((_, file)) = candidates.first() {
        url = replace(&url, &url_basename, file);
    }
    Ok(Some(url))
}

fn php_dirname(path: &[u8]) -> &[u8] {
    let trimmed = match path.iter().rposition(|&b| b != b'/') {
        Some(pos) => &path[..=pos],
        None => return if path.is_empty() { b"" } else { b"/" },
    };
    match trimmed.iter().rposition(|&b| b == b'/') {
        Some(0) => b"/",
        Some(pos) => {
            let parent = &trimmed[..pos];
            match parent.iter().rposition(|&b| b != b'/') {
                Some(p) => &parent[..=p],
                None => b"/",
            }
        }
        None => b".",
    }
}

fn php_path_join(base: &[u8], path: &[u8]) -> Vec<u8> {
    if path.starts_with(b"/")
        || path.starts_with(b"\\")
        || (path.len() >= 2 && path[0].is_ascii_alphabetic() && path[1] == b':')
    {
        return path.to_vec();
    }
    let b = match base.iter().rposition(|&c| c != b'/') {
        Some(pos) => &base[..=pos],
        None => b"",
    };
    let p = match path.iter().position(|&c| c != b'/') {
        Some(pos) => &path[pos..],
        None => b"",
    };
    let mut out = Vec::with_capacity(b.len() + 1 + p.len());
    out.extend_from_slice(b);
    out.push(b'/');
    out.extend_from_slice(p);
    out
}

/// `image_get_intermediate_size( $post_id, $size = 'thumbnail' )` (wp-includes/media.php).
pub fn image_get_intermediate_size<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    size: &Value,
) -> Result<Value, ThemeError> {
    let Some(post) = crate::comments::get_post(ctx, id)? else {
        return Ok(Value::Bool(false));
    };
    if content::field(&post, "post_type") != b"attachment" {
        return Ok(Value::Bool(false));
    }
    let stored = match post_meta(ctx, id, "_wp_attachment_metadata")? {
        Some(stored) => wprs_php::storage::decode_stored(&stored),
        None => Value::String(Vec::new()),
    };
    let meta = match stored {
        Value::Array(stored) if !stored.is_empty() => {
            match wprs_hooks::apply_filters(
                ctx,
                "wp_get_attachment_metadata",
                Value::Array(stored),
                &[Value::Int(id)],
            ) {
                Value::Array(mut meta) => {
                    if meta
                        .get(&key("sizes"))
                        .is_some_and(|s| !matches!(s, Value::Array(_)))
                    {
                        meta.insert(key("sizes"), Value::Array(PhpArray::new()));
                    }
                    (!meta.is_empty()).then_some(meta)
                }
                _ => None,
            }
        }
        _ => None,
    };
    image_get_intermediate_size_with_meta(ctx, id, size, meta.as_ref())
}

fn image_get_intermediate_size_with_meta<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    size: &Value,
    meta: Option<&PhpArray>,
) -> Result<Value, ThemeError> {
    let Some(meta) = meta else {
        return Ok(Value::Bool(false));
    };
    if !size.to_bool() {
        return Ok(Value::Bool(false));
    }
    let Some(sizes) = array(meta.get(&key("sizes"))).filter(|s| !s.is_empty()) else {
        return Ok(Value::Bool(false));
    };
    let mut data: PhpArray;
    match size {
        Value::Array(arr) => {
            let v0 = arr.get(&Key::Int(0));
            let v1 = arr.get(&Key::Int(1));
            let dims = (size_dim(v0)?, size_dim(v1)?);
            let strict_zero =
                matches!(v0, Some(Value::Int(0))) || matches!(v1, Some(Value::Int(0)));
            let Some((file, w, h)) = intermediate_size_dims(ctx, meta, dims, strict_zero)? else {
                return Ok(Value::Bool(false));
            };
            // Find the matching candidate entry to preserve mime-type and other fields.
            let mut matched: Option<PhpArray> = None;
            for (_, entry) in sizes.iter() {
                if let Value::Array(d) = entry
                    && bytes(d.get(&key("file"))).as_deref() == Some(file.as_slice())
                {
                    matched = Some(d.clone());
                    break;
                }
            }
            data = matched.unwrap_or_default();
            data.insert(key("file"), Value::String(file));
            data.insert(key("width"), Value::Int(w));
            data.insert(key("height"), Value::Int(h));
        }
        other => {
            let size_bytes = match other {
                Value::String(b) => b.clone(),
                Value::Int(n) => n.to_string().into_bytes(),
                Value::Bool(true) => b"1".to_vec(),
                _ => Vec::new(),
            };
            let Some(found) =
                array(sizes.get(&Key::from_bytes(size_bytes))).filter(|d| !d.is_empty())
            else {
                return Ok(Value::Bool(false));
            };
            data = found.clone();
        }
    }
    if data.is_empty() {
        return Ok(Value::Bool(false));
    }
    let has_path = data.get(&key("path")).is_some_and(Value::to_bool);
    if !has_path
        && let Some(file) = bytes(data.get(&key("file"))).filter(|f| !f.is_empty())
        && let Some(meta_file) = bytes(meta.get(&key("file"))).filter(|f| !f.is_empty())
    {
        let file_url = wp_get_attachment_url(ctx, id)
            .ok()
            .flatten()
            .unwrap_or_default();
        let path_joined = php_path_join(php_dirname(&meta_file), &file);
        let url_joined = php_path_join(php_dirname(&file_url), &file);
        data.insert(key("path"), Value::String(path_joined));
        data.insert(key("url"), Value::String(url_joined));
    }
    Ok(wprs_hooks::apply_filters(
        ctx,
        "image_get_intermediate_size",
        Value::Array(data),
        &[Value::Int(id), size.clone()],
    ))
}

/// `image_get_intermediate_size( $post_id, $size )`: returns the matched
/// intermediate size's `file` basename, or `None` when no intermediate size
/// matches.
pub fn image_get_intermediate_size_file<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    size: &Value,
) -> Result<Option<Vec<u8>>, ThemeError> {
    match image_get_intermediate_size(ctx, id, size)? {
        Value::Array(data) if !data.is_empty() => Ok(bytes(data.get(&key("file")))),
        _ => Ok(None),
    }
}

/// wp-includes/media.php::wp_get_audio_extensions().
pub fn wp_get_audio_extensions<C: ThemeContext>(
    ctx: &mut C,
) -> Result<Vec<&'static str>, ThemeError> {
    require_unhooked(ctx, &["wp_audio_extensions"])?;
    Ok(wprs_media::mime::audio_extensions().to_vec())
}

/// wp-includes/media.php::wp_get_video_extensions().
pub fn wp_get_video_extensions<C: ThemeContext>(
    ctx: &mut C,
) -> Result<Vec<&'static str>, ThemeError> {
    require_unhooked(ctx, &["wp_video_extensions"])?;
    Ok(wprs_media::mime::video_extensions().to_vec())
}

/// wp-includes/media.php::wp_max_upload_size().
pub fn wp_max_upload_size<C: ThemeContext>(ctx: &mut C) -> Result<i64, ThemeError> {
    require_unhooked(ctx, &["upload_size_limit"])?;
    Ok(wprs_media::mime::DEFAULT_MAX_UPLOAD_SIZE)
}

/// wp-includes/media.php::wp_get_attachment_id3_keys( $attachment, $context ).
pub fn wp_get_attachment_id3_keys<C: ThemeContext>(
    ctx: &mut C,
    context: &str,
) -> Result<Vec<(&'static str, &'static str)>, ThemeError> {
    require_unhooked(ctx, &["wp_get_attachment_id3_keys"])?;
    Ok(wprs_media::id3::attachment_id3_keys(context))
}

fn wp_post_value(row: &Row) -> Value {
    let mut v = content::post_value(row);
    if let Value::Object { properties, .. } = &mut v {
        for field in ["ID", "post_parent", "menu_order"] {
            if let Some(val) = properties.get(&key(field)) {
                let n = val.to_int();
                properties.insert(key(field), Value::Int(n));
            }
        }
        properties.insert(key("filter"), text(b"raw"));
    }
    v
}

/// wp-includes/media.php::get_attached_media( $type, $post = 0 ).
pub fn get_attached_media<C: ThemeContext>(
    ctx: &mut C,
    media_type: &str,
    post_id: i64,
) -> Result<Vec<Row>, ThemeError> {
    if post_id <= 0 {
        return Ok(Vec::new());
    }
    let Some(post) = crate::comments::get_post(ctx, post_id)? else {
        return Ok(Vec::new());
    };
    let parent_id = wprs_query::wp_query::post_id(&post);
    let post_val = wp_post_value(&post);
    let mut args = PhpArray::new();
    args.insert(key("post_parent"), Value::Int(parent_id));
    args.insert(key("post_type"), text(b"attachment"));
    args.insert(key("post_mime_type"), text(media_type.as_bytes()));
    args.insert(key("posts_per_page"), Value::Int(-1));
    args.insert(key("orderby"), text(b"menu_order"));
    args.insert(key("order"), text(b"ASC"));
    let filtered_args = wprs_hooks::apply_filters(
        ctx,
        "get_attached_media_args",
        Value::Array(args),
        &[text(media_type.as_bytes()), post_val.clone()],
    );
    let mut vars = match filtered_args {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    };
    // get_children() defaults.
    if vars.get(&key("post_status")).is_none() {
        vars.insert(key("post_status"), text(b"any"));
    }
    if vars.get(&key("suppress_filters")).is_none() {
        vars.insert(key("suppress_filters"), Value::Bool(true));
    }
    if vars.get(&key("ignore_sticky_posts")).is_none() {
        vars.insert(key("ignore_sticky_posts"), Value::Bool(true));
    }
    if vars.get(&key("no_found_rows")).is_none() {
        vars.insert(key("no_found_rows"), Value::Bool(true));
    }
    let mut query = wprs_query::wp_query::WpQuery::default();
    query
        .query(ctx, vars)
        .map_err(|e| ThemeError::Unsupported(format!("get_attached_media query: {e}")))?;
    let mut children = PhpArray::new();
    for row in &query.posts {
        let cid = wprs_query::wp_query::post_id(row);
        children.insert(Key::Int(cid), wp_post_value(row));
    }
    let _ = wprs_hooks::apply_filters(
        ctx,
        "get_attached_media",
        Value::Array(children),
        &[text(media_type.as_bytes()), post_val],
    );
    Ok(query.posts)
}

/// wp-includes/media.php::get_attached_media( $type, $post = 0 ) returning
/// the filtered PHP array (keyed by attachment ID).
pub fn get_attached_media_value<C: ThemeContext>(
    ctx: &mut C,
    media_type: &str,
    post_id: i64,
) -> Result<Value, ThemeError> {
    if post_id <= 0 {
        return Ok(Value::Array(PhpArray::new()));
    }
    let Some(post) = crate::comments::get_post(ctx, post_id)? else {
        return Ok(Value::Array(PhpArray::new()));
    };
    let parent_id = wprs_query::wp_query::post_id(&post);
    let post_val = wp_post_value(&post);
    let mut args = PhpArray::new();
    args.insert(key("post_parent"), Value::Int(parent_id));
    args.insert(key("post_type"), text(b"attachment"));
    args.insert(key("post_mime_type"), text(media_type.as_bytes()));
    args.insert(key("posts_per_page"), Value::Int(-1));
    args.insert(key("orderby"), text(b"menu_order"));
    args.insert(key("order"), text(b"ASC"));
    let filtered_args = wprs_hooks::apply_filters(
        ctx,
        "get_attached_media_args",
        Value::Array(args),
        &[text(media_type.as_bytes()), post_val.clone()],
    );
    let mut vars = match filtered_args {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    };
    if vars.get(&key("post_status")).is_none() {
        vars.insert(key("post_status"), text(b"any"));
    }
    if vars.get(&key("suppress_filters")).is_none() {
        vars.insert(key("suppress_filters"), Value::Bool(true));
    }
    if vars.get(&key("ignore_sticky_posts")).is_none() {
        vars.insert(key("ignore_sticky_posts"), Value::Bool(true));
    }
    if vars.get(&key("no_found_rows")).is_none() {
        vars.insert(key("no_found_rows"), Value::Bool(true));
    }
    let mut query = wprs_query::wp_query::WpQuery::default();
    query
        .query(ctx, vars)
        .map_err(|e| ThemeError::Unsupported(format!("get_attached_media query: {e}")))?;
    let mut children = PhpArray::new();
    for row in &query.posts {
        let cid = wprs_query::wp_query::post_id(row);
        children.insert(Key::Int(cid), wp_post_value(row));
    }
    let filtered = wprs_hooks::apply_filters(
        ctx,
        "get_attached_media",
        Value::Array(children),
        &[text(media_type.as_bytes()), post_val],
    );
    Ok(match filtered {
        Value::Array(a) => Value::Array(a),
        Value::Null => Value::Array(PhpArray::new()),
        other => {
            let mut a = PhpArray::new();
            a.insert(Key::Int(0), other);
            Value::Array(a)
        }
    })
}

/// wp-includes/media.php::get_attachment_taxonomies( $attachment, $output = 'names' ).
///
/// `extra_taxonomies` holds any runtime-registered `(taxonomy_name, object_types)`
/// pairs in addition to core's static `wprs_model::registry::TAXONOMIES`.
pub fn get_attachment_taxonomies<C: ThemeContext>(
    ctx: &mut C,
    attachment_id: i64,
    mime_override: Option<&str>,
    extra_taxonomies: &[(&str, &[&str])],
) -> Result<Vec<String>, ThemeError> {
    let (id, mime) = if let Some(m) = mime_override {
        (attachment_id, m.to_string())
    } else {
        if attachment_id <= 0 {
            return Ok(Vec::new());
        }
        let Some(post) = crate::comments::get_post(ctx, attachment_id)? else {
            return Ok(Vec::new());
        };
        let mime = String::from_utf8_lossy(&content::field(&post, "post_mime_type")).into_owned();
        (wprs_query::wp_query::post_id(&post), mime)
    };
    let file = if id > 0 {
        post_meta(ctx, id, "_wp_attached_file")?
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default()
    } else {
        String::new()
    };
    let objects = wprs_media::mime::attachment_taxonomy_object_types(&file, &mime);
    let mut out = Vec::new();
    for obj in &objects {
        for tax in wprs_model::registry::object_taxonomies(obj) {
            if !out.iter().any(|existing: &String| existing == tax) {
                out.push(tax.to_string());
            }
        }
        for (name, obj_types) in extra_taxonomies {
            if obj_types.contains(&obj.as_str())
                && !out.iter().any(|existing: &String| existing == *name)
            {
                out.push((*name).to_string());
            }
        }
    }
    Ok(out)
}

/// wp-includes/media.php::get_media_embedded_in_content( $content, $types = null ).
pub fn get_media_embedded_in_content<C: ThemeContext>(
    ctx: &mut C,
    content: &[u8],
    types: Option<&[&str]>,
) -> Result<Vec<Vec<u8>>, ThemeError> {
    require_unhooked(ctx, &["media_embedded_in_content_allowed_types"])?;
    Ok(wprs_media::embed::get_media_embedded_in_content(
        content, types,
    ))
}

/// wp-includes/media.php::get_adjacent_image_link( $prev = true, $size = 'thumbnail', $text = false ).
pub fn get_adjacent_image_link<C: ThemeContext>(
    ctx: &mut C,
    prev: bool,
    size: &Value,
    link_text: &Value,
) -> Result<Vec<u8>, ThemeError> {
    let filter_name = if prev {
        "previous_image_link"
    } else {
        "next_image_link"
    };
    let Some(post) = ctx.feed_state().post.clone() else {
        return Ok(Vec::new());
    };
    let current_id = wprs_query::wp_query::post_id(&post);
    let post_parent = Value::String(content::field(&post, "post_parent")).to_int();

    let mut vars = PhpArray::new();
    vars.insert(key("post_parent"), Value::Int(post_parent));
    vars.insert(key("post_status"), text(b"inherit"));
    vars.insert(key("post_type"), text(b"attachment"));
    vars.insert(key("post_mime_type"), text(b"image"));
    vars.insert(key("posts_per_page"), Value::Int(-1));
    vars.insert(key("order"), text(b"ASC"));
    vars.insert(key("orderby"), text(b"menu_order ID"));
    vars.insert(key("suppress_filters"), Value::Bool(true));
    vars.insert(key("ignore_sticky_posts"), Value::Bool(true));
    vars.insert(key("no_found_rows"), Value::Bool(true));

    let mut query = wprs_query::wp_query::WpQuery::default();
    query
        .query(ctx, vars)
        .map_err(|e| ThemeError::Unsupported(format!("get_adjacent_image_link query: {e}")))?;
    let attachments = query.posts;
    let mut output = Vec::new();
    let mut attachment_id = 0;
    let mut k: isize = 0;
    for (idx, attachment) in attachments.iter().enumerate() {
        k = idx as isize;
        if wprs_query::wp_query::post_id(attachment) == current_id {
            break;
        }
    }
    if !attachments.is_empty() {
        let target = if prev { k - 1 } else { k + 1 };
        if target >= 0 && (target as usize) < attachments.len() {
            let target_att = &attachments[target as usize];
            attachment_id = wprs_query::wp_query::post_id(target_att);
            let alt = crate::classic::post::get_the_title_of(ctx, target_att)?;
            output = crate::gallery_shortcode::attachment_link_with_text(
                ctx,
                target_att,
                size,
                true,
                link_text,
                &[(b"alt".to_vec(), Value::String(alt))],
            )?;
        }
    }
    Ok(wprs_hooks::apply_filters(
        ctx,
        filter_name,
        Value::String(output),
        &[Value::Int(attachment_id), size.clone(), link_text.clone()],
    )
    .to_string_bytes())
}

/// wp-includes/media.php::adjacent_image_link( $prev = true, $size = 'thumbnail', $text = false ).
pub fn adjacent_image_link<C: ThemeContext>(
    ctx: &mut C,
    prev: bool,
    size: &Value,
    link_text: &Value,
) -> Result<(), ThemeError> {
    let out = get_adjacent_image_link(ctx, prev, size, link_text)?;
    crate::classic::echo(ctx, out);
    Ok(())
}

/// wp-includes/media.php::get_previous_image_link( $size = 'thumbnail', $text = false ).
pub fn get_previous_image_link<C: ThemeContext>(
    ctx: &mut C,
    size: &Value,
    link_text: &Value,
) -> Result<Vec<u8>, ThemeError> {
    get_adjacent_image_link(ctx, true, size, link_text)
}

/// wp-includes/media.php::previous_image_link( $size = 'thumbnail', $text = false ).
pub fn previous_image_link<C: ThemeContext>(
    ctx: &mut C,
    size: &Value,
    link_text: &Value,
) -> Result<(), ThemeError> {
    adjacent_image_link(ctx, true, size, link_text)
}

/// wp-includes/media.php::get_next_image_link( $size = 'thumbnail', $text = false ).
pub fn get_next_image_link<C: ThemeContext>(
    ctx: &mut C,
    size: &Value,
    link_text: &Value,
) -> Result<Vec<u8>, ThemeError> {
    get_adjacent_image_link(ctx, false, size, link_text)
}

/// wp-includes/media.php::next_image_link( $size = 'thumbnail', $text = false ).
pub fn next_image_link<C: ThemeContext>(
    ctx: &mut C,
    size: &Value,
    link_text: &Value,
) -> Result<(), ThemeError> {
    adjacent_image_link(ctx, false, size, link_text)
}
