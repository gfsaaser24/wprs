//! wp-admin/media-new.php (GET): the uploader screen with
//! wp-admin/includes/media.php::media_upload_form and its core
//! `post-plupload-upload-ui` / `post-html-upload-ui` callbacks.
use super::page::{self, Admin, lossy, php_json};
use super::{Result, require_unhooked};
use crate::{Ctx, login};

/// wp_max_upload_size(): min( upload_max_filesize, post_max_size ) of the
/// reference's PHP defaults (2M and 8M); wprs has no php.ini.
pub(crate) const MAX_UPLOAD_SIZE: i64 = 2 * 1024 * 1024;

/// size_format( $bytes ) for whole binary units.
fn size_format(bytes: i64) -> String {
    for (unit, size) in [
        ("TB", 1i64 << 40),
        ("GB", 1 << 30),
        ("MB", 1 << 20),
        ("KB", 1 << 10),
    ] {
        if bytes >= size {
            let value = bytes as f64 / size as f64;
            return if value.fract() == 0.0 {
                format!("{value:.0} {unit}")
            } else {
                format!("{value} {unit}")
            };
        }
    }
    format!("{bytes} B")
}

/// media-new.php up to admin-header.php. Err(message) is the wp_die().
pub(crate) fn prepare(ctx: &mut Ctx, admin: &mut Admin) -> Result<std::result::Result<(), String>> {
    if !admin.can(ctx, "upload_files")? {
        return Ok(Err("Sorry, you are not allowed to upload files.".into()));
    }
    admin.enqueue_script("plupload-handlers")?;
    admin.title = "Upload Media".into();
    admin.parent_file = "upload.php".into();
    admin.screen.add_help((
        "overview".into(),
        "Overview".into(),
        "<p>You can upload media files here without creating a post first. This allows you to upload files to use with posts and pages later and/or to get a web link for a particular file that you can share. There are three options for uploading files:</p><ul><li><strong>Drag and drop</strong> your files into the area below. Multiple files are allowed.</li><li>Clicking <strong>Select Files</strong> opens a navigation window showing you files in your operating system. Selecting <strong>Open</strong> after clicking on the file you want activates a progress bar on the uploader screen.</li><li>Revert to the <strong>Browser Uploader</strong> by clicking the link below the drag and drop box.</li></ul>".into(),
    ));
    admin.screen.set_help_sidebar("<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/media-add-new-screen/\">Documentation on Uploading Media Files</a></p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>".into());
    Ok(Ok(()))
}

/// script-loader.php's $uploader_l10n, localized as pluploadL10n.
pub(crate) fn apply_plupload_handlers_l10n(scripts: &mut wprs_scripts::Dependencies) -> Result<()> {
    let strings: &[(&str, &str)] = &[
        (
            "queue_limit_exceeded",
            "You have attempted to queue too many files.",
        ),
        (
            "file_exceeds_size_limit",
            "%s exceeds the maximum upload size for this site.",
        ),
        ("zero_byte_file", "This file is empty. Please try another."),
        (
            "invalid_filetype",
            "This file cannot be processed by the web server.",
        ),
        (
            "not_an_image",
            "This file is not an image. Please try another.",
        ),
        (
            "image_memory_exceeded",
            "Memory exceeded. Please try another smaller file.",
        ),
        (
            "image_dimensions_exceeded",
            "This is larger than the maximum size. Please try another.",
        ),
        (
            "default_error",
            "An error occurred in the upload. Please try again later.",
        ),
        (
            "missing_upload_url",
            "There was a configuration error. Please contact the server administrator.",
        ),
        ("upload_limit_exceeded", "You may only upload 1 file."),
        (
            "http_error",
            "Unexpected response from the server. The file may have been uploaded successfully. Check in the Media Library or reload the page.",
        ),
        (
            "http_error_image",
            "The server cannot process the image. This can happen if the server is busy or does not have enough resources to complete the task. Uploading a smaller image may help. Suggested maximum size is 2560 pixels.",
        ),
        ("upload_failed", "Upload failed."),
        (
            "big_upload_failed",
            "Please try uploading this file with the %1$sbrowser uploader%2$s.",
        ),
        (
            "big_upload_queued",
            "%s exceeds the maximum upload size for the multi-file uploader when used in your browser.",
        ),
        ("io_error", "IO error."),
        ("security_error", "Security error."),
        ("file_cancelled", "File canceled."),
        ("upload_stopped", "Upload stopped."),
        ("dismiss", "Dismiss"),
        ("crunching", "Crunching&hellip;"),
        ("deleted", "moved to the Trash."),
        ("error_uploading", "&#8220;%s&#8221; has failed to upload."),
        (
            "unsupported_image",
            "The server cannot process HEIC images. Convert it to JPEG before uploading.",
        ),
        (
            "noneditable_image",
            "The web server cannot generate responsive image sizes for this image. Convert it to JPEG or PNG before uploading.",
        ),
        (
            "file_url_copied",
            "The file URL has been copied to your clipboard",
        ),
    ];
    let values = strings
        .iter()
        .map(|(key, value)| (key.to_string(), wprs_scripts::L10n::Text(value.to_string())))
        .collect();
    scripts
        .localize("plupload-handlers", "pluploadL10n", values)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// `wp-admin/includes/media.php::media_upload_form()` over-quota check:
/// when `is_multisite && !is_upload_space_available`, fires `upload_ui_over_quota`
/// and returns `true` so the caller bails out of rendering the upload form.
pub(crate) fn check_upload_ui_over_quota(
    ctx: &mut Ctx,
    is_multisite: bool,
    is_upload_space_available: bool,
) -> bool {
    if is_multisite && !is_upload_space_available {
        wprs_hooks::do_action(ctx, "upload_ui_over_quota", &[]);
        return true;
    }
    false
}

/// wp-admin/includes/media.php::media_upload_form() markup shared by
/// media-new.php and media-upload.php.
pub(crate) fn upload_form_html(
    ctx: &mut Ctx,
    post_id: i64,
    media_type: &str,
    tab: &str,
) -> Result<String> {
    for hook in [
        "pre-upload-ui",
        "pre-plupload-upload-ui",
        "pre-html-upload-ui",
        "post-upload-ui",
        "upload_post_params",
        "plupload_init",
        "upload_size_limit",
        "wp_prevent_unsupported_mime_type_uploads",
        "wp_image_editors",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let upload_url = lossy(&login::admin_url(ctx, "async-upload.php", "admin")?);
    let nonce = page::nonce(ctx, "media-form")?;
    let large_h = match page::option(ctx, "large_size_h")?.to_int().abs() {
        0 => 1024,
        n => n,
    };
    let large_w = match page::option(ctx, "large_size_w")?.to_int().abs() {
        0 => 1024,
        n => n,
    };
    let init = serde_json::json!({
        "browse_button": "plupload-browse-button",
        "container": "plupload-upload-ui",
        "drop_element": "drag-drop-area",
        "file_data_name": "async-upload",
        "url": upload_url,
        "filters": {"max_file_size": format!("{MAX_UPLOAD_SIZE}b")},
        "multipart_params": {"post_id": post_id, "_wpnonce": nonce, "type": media_type, "tab": tab, "short": "1"},
    });
    let size = size_format(MAX_UPLOAD_SIZE);
    Ok(format!(
        "\t<div id=\"media-upload-notice\">\n\t</div>\n\t<div id=\"media-upload-error\">\n\t</div>\n\t\t<script>\n\t\tvar resize_height = {large_h}, resize_width = {large_w},\n\twpUploaderInit = {init};\n\t</script>\n\n\t<div id=\"plupload-upload-ui\" class=\"hide-if-no-js\">\n\t\t<div id=\"drag-drop-area\">\n\t\t<div class=\"drag-drop-inside\">\n\t\t<p class=\"drag-drop-info\">Drop files to upload</p>\n\t\t<p>or</p>\n\t\t<p class=\"drag-drop-buttons\"><input id=\"plupload-browse-button\" type=\"button\" value=\"Select Files\" class=\"button\" /></p>\n\t\t</div>\n\t</div>\n\t\t<p class=\"upload-flash-bypass\">\n\tYou are using the multi-file uploader. Problems? Try the <button type=\"button\" class=\"button-link\">browser uploader</button> instead.\t</p>\n\t\t</div>\n\n\t<div id=\"html-upload-ui\" class=\"hide-if-js\">\n\t\t<p id=\"async-upload-wrap\">\n\t\t<label class=\"screen-reader-text\" for=\"async-upload\">\n\t\t\tUpload\t\t</label>\n\t\t<input type=\"file\" name=\"async-upload\" id=\"async-upload\" />\n\t\t<input type=\"submit\" name=\"html-upload\" id=\"html-upload\" class=\"button button-primary\" value=\"Upload\"  />\t\t<a href=\"#\" onclick=\"try{{top.tb_remove();}}catch(e){{}}; return false;\">Cancel</a>\n\t</p>\n\t<div class=\"clear\"></div>\n\t\t<p class=\"upload-html-bypass hide-if-no-js\">\n\tYou are using the browser&#8217;s built-in file uploader. The WordPress uploader includes multiple file selection and drag and drop capability. <button type=\"button\" class=\"button-link\">Switch to the multi-file uploader</button>.\t</p>\n\t\t</div>\n\n<p class=\"max-upload-size\">\n\tMaximum upload file size: {size}.</p>\n\t",
        init = php_json(&init),
    ))
}

/// media-new.php after admin-header.php.
pub(crate) fn render(ctx: &mut Ctx, admin: &mut Admin) -> Result<String> {
    let form_url = lossy(&login::admin_url(ctx, "media-new.php", "admin")?);
    let user_settings = admin.user_settings.clone();
    let html_uploader = user_settings
        .split('&')
        .any(|pair| pair.starts_with("uploader=") && pair != "uploader=" && pair != "uploader=0");
    let mut form_class = String::from("wp-upload-form media-upload-form type-form validate");
    if html_uploader {
        form_class.push_str(" html-uploader");
    }
    let form_inner = upload_form_html(ctx, 0, "", "")?;
    let field = super::profile::nonce_field(ctx, "media-form", "_wpnonce")?;
    Ok(format!(
        "<div class=\"wrap\">\n\t<h1>Upload Media</h1>\n\n\t<form enctype=\"multipart/form-data\" method=\"post\" action=\"{form_url}\" class=\"{form_class}\" id=\"file-form\">\n\n\t{form_inner}\n\t<script>\n\tvar post_id = 0, shortform = 3;\n\t</script>\n\t<input type=\"hidden\" name=\"post_id\" id=\"post_id\" value=\"0\" />\n\t{field}\t<div id=\"media-items\" class=\"hide-if-no-js\"></div>\n\t</form>\n</div>\n\n"
    ))
}

/// wp-admin/async-upload.php after admin.php for the media-new.php uploader
/// (no `action`, no `fetch`): check_admin_referer( 'media-form' ),
/// wp-admin/async-upload.php: wp_ajax_upload_attachment() for
/// action=upload-attachment, the fetch=3 item markup, else
/// media_handle_upload( 'async-upload', $post_id ) and the short-form
/// response (the attachment ID). Upload errors (whose markup carries
/// uniqid() values) and the fetch=1/2 and long forms refuse.
pub(crate) fn async_upload(
    ctx: &mut Ctx,
    admin: &mut Admin,
    query: &str,
) -> Result<wprs_feeds::Response> {
    use wprs_rest::media_writes;
    let rest_err = |e: wprs_rest::RestError| e.to_string();
    let (body, content_type) = (ctx.rest_body.0.clone(), ctx.rest_body.1.clone());
    let content_type = content_type.unwrap_or_default();
    let media_type = content_type
        .split(|b| *b == b';')
        .next()
        .map(|t| t.trim_ascii().to_ascii_lowercase())
        .unwrap_or_default();
    let is_multipart = media_type == b"multipart/form-data";
    let is_form = media_type == b"application/x-www-form-urlencoded";
    if !is_multipart && !is_form && !body.is_empty() {
        return super::unsupported(
            "async-upload.php requests without a multipart or form-urlencoded body",
        );
    }
    // $_REQUEST: the query string, then the POST fields.
    let mut request: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    if let Some(get) = wprs_php::functions::parse_str(query.as_bytes()) {
        for (key, value) in get.iter() {
            if let (wprs_php::Key::String(key), wprs_php::Value::String(value)) = (key, value) {
                request.push((key.clone(), value.clone()));
            }
        }
    }
    let uploaded_file = if is_multipart {
        let parsed = media_writes::parse_multipart_files(&body, &content_type, b"async-upload")
            .map_err(rest_err)?;
        for (name, value) in &parsed.fields {
            request.retain(|(n, _)| n != name);
            request.push((name.clone(), value.clone()));
        }
        parsed.file
    } else {
        if is_form && let Some(post) = wprs_php::functions::parse_str(&body) {
            for (key, value) in post.iter() {
                if let (wprs_php::Key::String(key), wprs_php::Value::String(value)) = (key, value) {
                    request.retain(|(n, _)| n != key);
                    request.push((key.clone(), value.clone()));
                }
            }
        }
        None
    };
    let field = |name: &str| {
        request
            .iter()
            .find(|(n, _)| n == name.as_bytes())
            .map(|(_, v)| v.clone())
    };
    if let Some(action) = field("action") {
        if action != b"upload-attachment" {
            return super::unsupported("async-upload.php actions other than upload-attachment");
        }
        return upload_attachment(ctx, admin, &field, uploaded_file);
    }
    if !admin.can(ctx, "upload_files")? {
        return super::unsupported("the async-upload.php upload_files wp_die()");
    }
    // (int) $_REQUEST['attachment_id'] && $_REQUEST['fetch'].
    let attachment_id = field("attachment_id").map_or(0, |v| wprs_php::Value::String(v).to_int());
    let fetch = field("fetch").unwrap_or_default();
    if attachment_id != 0 && !(fetch.is_empty() || fetch == b"0") {
        if fetch != b"3" {
            return super::unsupported("async-upload.php fetch=1/2 (get_media_item)");
        }
        return fetch_item(ctx, admin, attachment_id);
    }
    if !is_multipart {
        return super::unsupported("async-upload.php file uploads without a multipart body");
    }
    let parsed_file = uploaded_file;
    // check_admin_referer( 'media-form' ).
    let nonce = field("_wpnonce").unwrap_or_default();
    if !super::media_ajax::verify_nonce(ctx, &nonce, "media-form")? {
        return super::unsupported("async-upload.php nonce failures (wp_nonce_ays)");
    }
    for hook in [
        "check_admin_referer",
        "async_upload_image",
        "async_upload_file",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let mut post_id = 0;
    if let Some(value) = field("post_id") {
        post_id = wprs_php::Value::String(value).to_int().abs();
        let exists = post_row(ctx, post_id)?;
        let editable = match &exists {
            Some(_) => wprs_auth::capabilities::current_user_can(
                ctx,
                b"edit_post",
                &[wprs_php::Value::Int(post_id)],
            )
            .map_err(|e| e.to_string())?,
            None => false,
        };
        if !editable {
            post_id = 0;
        }
    }
    let Some(file) = parsed_file else {
        return super::unsupported("async-upload.php without a file");
    };
    let id = match media_handle_upload(ctx, &file, post_id)? {
        Ok(id) => id,
        Err(message) => {
            let body = upload_error_notice(ctx, &file.name, &message)?;
            return text_response(ctx, admin, None, body, 200);
        }
    };
    if field("short").is_none_or(|s| s.is_empty() || s == b"0") {
        return super::unsupported("the long async-upload.php response (get_media_item)");
    }
    text_response(ctx, admin, Some(id), id.to_string().into_bytes(), 200)
}

/// The text/plain response async-upload.php sends.
fn text_response(
    ctx: &mut Ctx,
    admin: &mut Admin,
    attachment: Option<i64>,
    body: Vec<u8>,
    status: u16,
) -> Result<wprs_feeds::Response> {
    let mut headers = page::response_headers(ctx, admin)?;
    let charset = lossy(&page::option_bytes(ctx, "blog_charset")?);
    headers.retain(|(name, _)| name != "Content-Type");
    if let Some(id) = attachment {
        headers.push(("X-WP-Upload-Attachment-ID".into(), id.to_string()));
    }
    headers.push((
        "Content-Type".into(),
        format!("text/plain; charset={charset}"),
    ));
    Ok(wprs_feeds::Response {
        status,
        headers,
        body,
    })
}

/// media_handle_upload( 'async-upload', $post_id ): the attachment ID, or
/// Err( message ) for _wp_handle_upload()'s errors.
fn media_handle_upload(
    ctx: &mut Ctx,
    file: &wprs_rest::media_writes::UploadedFile,
    post_id: i64,
) -> Result<std::result::Result<i64, String>> {
    use wprs_rest::media_writes;
    let rest_err = |e: wprs_rest::RestError| e.to_string();
    if std::str::from_utf8(&file.name).is_err() || file.name.contains(&b'/') {
        return super::unsupported("upload names outside UTF-8");
    }
    // Backdate to a non-page parent.
    let mut time = None;
    if post_id != 0
        && let Some(post) = post_row(ctx, post_id)?
    {
        let field = |name: &str| {
            post.iter()
                .find(|(n, _)| n == name)
                .and_then(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        let date = field("post_date");
        if field("post_type") != b"page"
            && wprs_php::Value::String(date.get(..4).unwrap_or_default().to_vec()).to_int() > 0
        {
            time = Some(date);
        }
    }
    let handled =
        match media_writes::handle_upload(ctx, &file.name, &file.data, time.as_deref(), None)
            .map_err(rest_err)?
        {
            Ok(handled) => handled,
            Err(message) => return Ok(Err(message.to_string())),
        };
    // $title = sanitize_text_field( wp_basename( $name, ".$ext" ) ).
    let ext = wprs_media::filename::extension(&file.name).to_vec();
    let suffix = [b".".as_slice(), &ext].concat();
    let base = wprs_media::filename::basename(&file.name);
    let title = match base.strip_suffix(suffix.as_slice()) {
        Some(stem) if !stem.is_empty() => stem.to_vec(),
        _ => base.to_vec(),
    };
    if !media_writes::simple_utf8_text(&title) {
        return super::unsupported("upload titles that sanitize_text_field changes");
    }
    // Image EXIF/IPTC data for the title and excerpt.
    let (meta_title, meta_caption) =
        media_writes::upload_meta_defaults(&handled.file).map_err(rest_err)?;
    let title = meta_title.unwrap_or(title);
    // Audio: wp_read_audio_metadata()'s ID3 title and the description
    // built from its title, album, artist, year, track and genre.
    let mut title = title;
    let content = if handled.mime.starts_with("audio/") {
        let data =
            std::fs::read(&handled.file).map_err(|e| format!("reading the uploaded file: {e}"))?;
        let tags = match handled.mime {
            "audio/mpeg" => {
                if let Err(e) = wprs_media::id3::read_audio_metadata(&data) {
                    return super::unsupported(&e.to_string());
                }
                wprs_media::id3::audio_tags(&data).map_err(|e| e.to_string())?
            }
            "audio/wav" => {
                if let Err(e) = wprs_media::id3::read_wav_metadata(&data) {
                    return super::unsupported(&e.to_string());
                }
                Vec::new()
            }
            _ => return super::unsupported("audio uploads other than MP3 and WAV"),
        };
        let tag = |name: &str| {
            tags.iter()
                .find(|(n, v)| *n == name && !v.is_empty() && v != "0")
                .map(|(_, v)| v.as_bytes().to_vec())
        };
        if let Some(tagged) = tag("title") {
            title = tagged;
        }
        let mut content: Vec<u8> = Vec::new();
        let (album, artist) = (tag("album"), tag("artist"));
        if !title.is_empty() && title != b"0" {
            let quoted = [b"\"".as_slice(), &title, b"\""].concat();
            content.extend(match (&album, &artist) {
                (Some(album), Some(artist)) => {
                    [quoted.as_slice(), b" from ", album, b" by ", artist, b"."].concat()
                }
                (Some(album), None) => [quoted.as_slice(), b" from ", album, b"."].concat(),
                (None, Some(artist)) => [quoted.as_slice(), b" by ", artist, b"."].concat(),
                (None, None) => [quoted.as_slice(), b"."].concat(),
            });
        } else if let Some(album) = &album {
            content.extend(match &artist {
                Some(artist) => [album.as_slice(), b" by ", artist, b"."].concat(),
                None => [album.as_slice(), b"."].concat(),
            });
        } else if let Some(artist) = &artist {
            content.extend([artist.as_slice(), b"."].concat());
        }
        if let Some(year) = tag("year") {
            // sprintf( 'Released: %d.' ).
            let year = wprs_php::Value::String(year).to_int();
            content.extend(format!(" Released: {year}.").as_bytes());
        }
        if let Some(track) = tag("track_number") {
            // explode( '/', ... ): the reader has already split "n/total".
            let numeric = |v: &[u8]| {
                wprs_php::Value::String(v.to_vec())
                    .numeric_value()
                    .is_some()
            };
            if numeric(&track) {
                if wprs_php::Value::String(track.clone())
                    .to_int()
                    .to_string()
                    .into_bytes()
                    != track
                {
                    return super::unsupported("track numbers number_format_i18n would change");
                }
                content.extend(format!(" Track {}.", String::from_utf8_lossy(&track)).as_bytes());
            }
        }
        if let Some(genre) = tag("genre") {
            content.extend([b" Genre: ".as_slice(), &genre, b"."].concat());
        }
        content
    } else {
        Vec::new()
    };
    let fields = media_writes::AttachmentFields {
        title: Some(title),
        excerpt: Some(meta_caption.unwrap_or_default()),
        content: Some(content),
        parent: Some(post_id),
    };
    let id = media_writes::insert_attachment_post(
        ctx,
        &fields,
        handled.mime,
        &handled.url,
        &handled.file,
        &handled.dir.basedir,
    )
    .map_err(rest_err)?;
    let meta = media_writes::generate_attachment_metadata(
        ctx,
        id,
        &handled.file,
        handled.mime,
        &handled.dir.basedir,
    )
    .map_err(rest_err)?;
    media_writes::update_attachment_metadata(ctx, id, meta).map_err(rest_err)?;
    Ok(Ok(id))
}

/// wp_ajax_upload_attachment() (DOING_AJAX): JSON on text/plain, with the
/// nosniff and no-cache headers.
/// wp_ajax_upload_attachment() core logic, shared by async-upload.php
/// (text/plain) and admin-ajax.php (text/html). Returns (attachment_id, status, body).
pub(crate) fn upload_attachment_body(
    ctx: &mut Ctx,
    admin: &mut Admin,
    field: &dyn Fn(&str) -> Option<Vec<u8>>,
    file: Option<wprs_rest::media_writes::UploadedFile>,
) -> Result<(Option<i64>, u16, Vec<u8>)> {
    require_unhooked(ctx, "check_ajax_referer")?;
    // check_ajax_referer( 'media-form' ): _ajax_nonce, then _wpnonce.
    let nonce = field("_ajax_nonce")
        .or_else(|| field("_wpnonce"))
        .unwrap_or_default();
    if !super::media_ajax::verify_nonce(ctx, &nonce, "media-form")? {
        // wp_die( -1, 403 ).
        return Ok((None, 403, b"-1".to_vec()));
    }
    let Some(file) = file else {
        return super::unsupported("upload-attachment without a file");
    };
    let name = lossy(&file.name);
    let failure = |ctx: &mut Ctx, message: &str| -> Result<(Option<i64>, u16, Vec<u8>)> {
        let filename = page::esc_html(ctx, name.as_bytes())?;
        let json = page::wp_json_encode(&serde_json::json!({
            "success": false,
            "data": {"message": message, "filename": filename},
        }));
        Ok((None, 200, json.into_bytes()))
    };
    if !admin.can(ctx, "upload_files")? {
        return failure(ctx, "Sorry, you are not allowed to upload files.");
    }
    let mut post_id = 0;
    if let Some(value) = field("post_id") {
        if value.is_empty() || !value.iter().all(u8::is_ascii_digit) {
            return super::unsupported("non-numeric upload-attachment post IDs");
        }
        post_id = wprs_php::Value::String(value).to_int();
        let allowed = post_id > 0
            && wprs_auth::capabilities::current_user_can(
                ctx,
                b"edit_post",
                &[wprs_php::Value::Int(post_id)],
            )
            .map_err(|e| e.to_string())?;
        if !allowed {
            return failure(
                ctx,
                "Sorry, you are not allowed to attach files to this post.",
            );
        }
    }
    if field("post_data").is_some() {
        return super::unsupported("upload-attachment post_data");
    }
    let id = match media_handle_upload(ctx, &file, post_id)? {
        Ok(id) => id,
        Err(message) => return failure(ctx, &message),
    };
    let Some(post) = post_row(ctx, id)? else {
        return Err("uploaded attachment vanished".into());
    };
    let Some(attachment) = super::media_ajax::prepare_attachment_for_js(ctx, &post)? else {
        return Ok((Some(id), 200, Vec::new()));
    };
    let json = page::wp_json_encode(&serde_json::json!({"success": true, "data": attachment}));
    Ok((Some(id), 200, json.into_bytes()))
}

fn upload_attachment(
    ctx: &mut Ctx,
    admin: &mut Admin,
    field: &dyn Fn(&str) -> Option<Vec<u8>>,
    file: Option<wprs_rest::media_writes::UploadedFile>,
) -> Result<wprs_feeds::Response> {
    let (id, status, body) = upload_attachment_body(ctx, admin, field, file)?;
    let mut response = text_response(ctx, admin, id, body, status)?;
    if id.is_some() && !response.body.is_empty() {
        // send_nosniff_header() and nocache_headers() run before the upload.
        response
            .headers
            .push(("X-Content-Type-Options".into(), "nosniff".into()));
    }
    Ok(response)
}

/// async-upload.php's fetch=3 markup (the media-new.php item row).
fn fetch_item(ctx: &mut Ctx, admin: &mut Admin, id: i64) -> Result<wprs_feeds::Response> {
    let Some(post) = post_row(ctx, id)? else {
        return super::unsupported("async-upload.php fetch for missing posts");
    };
    let get = |name: &str| {
        post.iter()
            .find(|(n, _)| n == name)
            .and_then(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    if get("post_type") != b"attachment" {
        return super::unsupported("the async-upload.php invalid post type wp_die()");
    }
    // wp_get_attachment_image_src( $id, 'thumbnail', true ).
    let file = wprs_theme::attachment::attached_file(ctx, id)
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    let mut out = String::from(
        "\t\t\t<div class=\"media-item-wrapper\">\n\t\t\t\t<div class=\"attachment-details\">\n\t\t\t\t\t",
    );
    let thumb = match wprs_theme::attachment::wp_get_attachment_image_src(ctx, id, b"thumbnail")
        .map_err(|e| e.to_string())?
    {
        Some((src, _, _)) => src,
        None => {
            let icon = super::media_ajax::mime_type_icon(ctx, &file, &get("post_mime_type"))?;
            if icon.is_empty() {
                return super::unsupported("attachments without an icon");
            }
            icon.into_bytes()
        }
    };
    let thumb = page::esc_url(ctx, &thumb)?;
    out.push_str(&format!(
        "<img class=\"pinkynail\" src=\"{thumb}\" alt=\"\" />"
    ));
    let file_url = wprs_theme::attachment::wp_get_attachment_url(ctx, id)
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    let basename = wprs_media::filename::basename(&file).to_vec();
    let title = get("post_title");
    let title = if title.is_empty() {
        basename.clone()
    } else {
        title
    };
    let excerpt = super::comments_list::html_excerpt_len(&title, 60)?;
    let excerpt = page::esc_html(ctx, excerpt.as_bytes())?;
    let basename = page::esc_html(ctx, &basename)?;
    out.push_str(&format!("\t\t\t\t\t<div class=\"filename new\">\n\t\t\t\t\t\t<span class=\"media-list-title word-wrap-break-word\"><strong>{excerpt}</strong></span>\n\t\t\t\t\t\t<span class=\"media-list-subtitle word-wrap-break-word\">{basename}</span>\n\t\t\t\t\t\t<div class=\"attachment-tools\">\n\t\t\t\t\t\t\t"));
    if wprs_auth::capabilities::current_user_can(ctx, b"edit_post", &[wprs_php::Value::Int(id)])
        .map_err(|e| e.to_string())?
    {
        require_unhooked(ctx, "get_edit_post_link")?;
        let link = login::admin_url(ctx, &format!("post.php?post={id}&action=edit"), "admin")?;
        let link = page::esc_url(ctx, &link)?;
        out.push_str(&format!(
            "<a class=\"edit-attachment\" href=\"{link}\">Edit</a>"
        ));
    } else {
        out.push_str("<span class=\"edit-attachment\">Success</span>");
    }
    let file_url = page::esc_url(ctx, &file_url)?;
    out.push_str(&format!("\t\t\t\t\t\t\t<span class=\"media-item-copy-container copy-to-clipboard-container edit-attachment\">\n\t\t\t\t\t\t\t\t<button type=\"button\" class=\"button button-small copy-attachment-url\"\n\t\t\t\t\t\t\t\t\tdata-clipboard-text=\"{file_url}\"\n\t\t\t\t\t\t\t\t>Copy URL to clipboard</button>\n\t\t\t\t\t\t\t\t<span class=\"success hidden\" aria-hidden=\"true\">Copied!</span>\n\t\t\t\t\t\t\t</span>\n\t\t\t\t\t\t</div>\n\t\t\t\t\t</div>\n\t\t\t\t</div>\n\t\t\t</div>\n\t\t\t"));
    text_response(ctx, admin, None, out.into_bytes(), 200)
}

/// get_post( $id ) as a raw row.
fn post_row(ctx: &mut Ctx, id: i64) -> Result<Option<wprs_query::Row>> {
    use wprs_query::QueryContext as _;
    if id <= 0 {
        return Ok(None);
    }
    let prefix = ctx.table_prefix();
    Ok(ctx
        .query_rows(&format!(
            "SELECT * FROM {prefix}posts WHERE ID = {id} LIMIT 1"
        ))
        .map_err(|e| e.to_string())?
        .into_iter()
        .next())
}

/// PHP uniqid( $prefix ): the prefix and the wall clock as 8 hex digits of
/// seconds and 5 of microseconds. PHP sleeps a microsecond per call so two
/// calls differ; `after` carries the previous value for that.
fn uniqid(prefix: &str, after: &mut u128) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_micros());
    let micros = now.max(*after + 1);
    *after = micros;
    format!(
        "{prefix}{:08x}{:05x}",
        micros / 1_000_000,
        micros % 1_000_000
    )
}

/// async-upload.php's media_handle_upload() error: wp_admin_notice() with
/// the dismiss button, then the wp.a11y speak and dismiss script.
fn upload_error_notice(ctx: &mut Ctx, name: &[u8], message: &str) -> Result<Vec<u8>> {
    for hook in [
        "wp_admin_notice_args",
        "wp_admin_notice_markup",
        "wp_admin_notice",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let mut clock = 0;
    let button = uniqid("dismiss-", &mut clock);
    let description = uniqid("error-description-", &mut clock);
    let file = page::esc_html(ctx, name)?;
    let error = page::esc_html(ctx, message.as_bytes())?;
    let notice = format!(
        "<div id=\"{description}\" class=\"notice error-div error\"><button type=\"button\" id=\"{button}\" class=\"dismiss button-link\" aria-describedby=\"{description}\">Dismiss</button> <strong>&#8220;{file}&#8221; has failed to upload.</strong><br />{error}</div>"
    );
    let Ok(name) = std::str::from_utf8(name) else {
        return super::unsupported("upload names outside UTF-8");
    };
    let speak = wprs_scripts::json_string(&format!("{name} has failed to upload."));
    let script = format!(
        "<script>_.delay(function() {{wp.a11y.speak({speak});}}, 1500);jQuery( 'button#{button}' ).on( 'click', function() {{jQuery(this).parents('div.media-item').slideUp(200, function(){{jQuery(this).remove();wp.a11y.speak( wp.i18n.__( 'Error dismissed.' ) );jQuery( '#plupload-browse-button' ).trigger( 'focus' );}})}});</script>\n"
    );
    Ok([notice.into_bytes(), script.into_bytes()].concat())
}

/// Parses a creation time string from Matroska/WebM metadata using UTC,
/// mirroring PHP `strtotime()` in WordPress (where UTC is the default timezone).
fn parse_creation_time(raw: &[u8]) -> Option<i64> {
    let text = std::str::from_utf8(raw).ok()?.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(text) {
        return Some(dt.timestamp());
    }
    for fmt in [
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S",
    ] {
        if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(text, fmt) {
            return Some(dt.and_utc().timestamp());
        }
    }
    if let Ok(date) = chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d") {
        return Some(date.and_hms_opt(0, 0, 0)?.and_utc().timestamp());
    }
    None
}

/// Nested lookup into a PHP array by string/int keys, returning `Some` only
/// when the target exists and is not `Value::Null` (matching PHP `isset()`).
fn php_isset<'a>(
    mut cur: &'a wprs_php::Value,
    path: &[wprs_php::Key],
) -> Option<&'a wprs_php::Value> {
    for key in path {
        let wprs_php::Value::Array(arr) = cur else {
            return None;
        };
        cur = arr.get(key)?;
    }
    if matches!(cur, wprs_php::Value::Null) {
        None
    } else {
        Some(cur)
    }
}

/// `wp_get_media_creation_timestamp( $metadata )` (`wp-admin/includes/media.php`).
///
/// Returns `Some(unix_timestamp)` when a creation date can be determined, or
/// `None` (PHP `false`) otherwise.
pub(crate) fn wp_get_media_creation_timestamp(metadata: &wprs_php::Value) -> Option<i64> {
    use wprs_php::{Key, Value};
    let Value::Array(arr) = metadata else {
        return None;
    };
    let fileformat = arr.get_bytes(b"fileformat")?;
    if !fileformat.to_bool() {
        return None;
    }
    let k = |s: &[u8]| Key::from_bytes(s.to_vec());
    match fileformat.to_string_bytes().as_slice() {
        b"asf" => php_isset(
            metadata,
            &[
                k(b"asf"),
                k(b"file_properties_object"),
                k(b"creation_date_unix"),
            ],
        )
        .map(Value::to_int),
        b"matroska" | b"webm" => {
            if let Some(v) = php_isset(
                metadata,
                &[
                    k(b"matroska"),
                    k(b"comments"),
                    k(b"creation_time"),
                    Key::Int(0),
                ],
            ) {
                parse_creation_time(&v.to_string_bytes())
            } else {
                php_isset(
                    metadata,
                    &[k(b"matroska"), k(b"info"), Key::Int(0), k(b"DateUTC_unix")],
                )
                .map(Value::to_int)
            }
        }
        b"quicktime" | b"mp4" => php_isset(
            metadata,
            &[
                k(b"quicktime"),
                k(b"moov"),
                k(b"subatoms"),
                Key::Int(0),
                k(b"creation_time_unix"),
            ],
        )
        .map(Value::to_int),
        _ => None,
    }
}

/// `wp_kses_post_deep( $data )` (`wp-includes/kses.php`): applies `wp_kses_post`
/// recursively to strings inside PHP arrays, leaving other scalar types alone.
fn wp_kses_post_deep(ctx: &mut Ctx, value: &wprs_php::Value) -> Result<wprs_php::Value> {
    use wprs_php::{PhpArray, Value};
    match value {
        Value::String(bytes) => {
            let cleaned =
                wprs_formatting::kses::kses_context(ctx, bytes, &Value::String(b"post".to_vec()))
                    .map_err(|e| format!("wp_kses_post: {e:?}"))?;
            Ok(Value::String(cleaned))
        }
        Value::Array(arr) => {
            let mut out = PhpArray::new();
            for (k, v) in arr.iter() {
                out.insert(k.clone(), wp_kses_post_deep(ctx, v)?);
            }
            Ok(Value::Array(out))
        }
        other => Ok(other.clone()),
    }
}

/// `wp_add_id3_tag_data( &$metadata, $data )` (`wp-admin/includes/media.php`).
pub(crate) fn wp_add_id3_tag_data(
    ctx: &mut Ctx,
    metadata: &mut wprs_php::PhpArray,
    data: &wprs_php::Value,
) -> Result<()> {
    use wprs_php::{Key, PhpArray, Value};
    let Value::Array(root) = data else {
        return Ok(());
    };
    for version in [b"id3v2".as_slice(), b"id3v1".as_slice()] {
        let Some(Value::Array(ver_arr)) = root.get_bytes(version) else {
            continue;
        };
        let Some(Value::Array(comments)) = ver_arr.get_bytes(b"comments") else {
            continue;
        };
        if comments.is_empty() {
            continue;
        }
        for (key, list) in comments.iter() {
            let is_length = matches!(key, Key::String(s) if s == b"length");
            if is_length || !list.to_bool() {
                continue;
            }
            let mut value = if let Value::Array(arr) = list {
                let first = arr.iter().next().map(|(_, v)| v).unwrap_or(&Value::Null);
                wp_kses_post_deep(ctx, first)?
            } else {
                let cleaned = wprs_formatting::kses::kses_context(
                    ctx,
                    &list.to_string_bytes(),
                    &Value::String(b"post".to_vec()),
                )
                .map_err(|e| format!("wp_kses_post: {e:?}"))?;
                Value::String(cleaned)
            };
            if matches!(key, Key::String(s) if s == b"terms_of_use")
                && let Value::String(ref mut bytes) = value
                && bytes.starts_with(b"yright notice.")
            {
                let mut fixed = Vec::with_capacity(3 + bytes.len());
                fixed.extend_from_slice(b"Cop");
                fixed.extend_from_slice(bytes);
                *bytes = fixed;
            }
            metadata.insert(key.clone(), value);
        }
        break;
    }

    let apic = root
        .get_bytes(b"id3v2")
        .and_then(|v| match v {
            Value::Array(a) => a.get_bytes(b"APIC"),
            _ => None,
        })
        .filter(|v| v.to_bool());
    if let Some(Value::Array(apic_arr)) = apic {
        if let Some((_, Value::Array(image))) = apic_arr.iter().next()
            && let Some(img_data) = image.get_bytes(b"data")
            && img_data.to_bool()
        {
            let mut img = PhpArray::new();
            img.insert(Key::from_bytes(b"data".to_vec()), img_data.clone());
            img.insert(
                Key::from_bytes(b"mime".to_vec()),
                image
                    .get_bytes(b"image_mime")
                    .cloned()
                    .unwrap_or(Value::Null),
            );
            img.insert(
                Key::from_bytes(b"width".to_vec()),
                image
                    .get_bytes(b"image_width")
                    .cloned()
                    .unwrap_or(Value::Null),
            );
            img.insert(
                Key::from_bytes(b"height".to_vec()),
                image
                    .get_bytes(b"image_height")
                    .cloned()
                    .unwrap_or(Value::Null),
            );
            metadata.insert(Key::from_bytes(b"image".to_vec()), Value::Array(img));
        }
    } else if let Some(Value::Array(comments)) = root.get_bytes(b"comments")
        && let Some(Value::Array(pic_arr)) = comments.get_bytes(b"picture")
        && !pic_arr.is_empty()
        && let Some((_, Value::Array(image))) = pic_arr.iter().next()
        && let Some(img_data) = image.get_bytes(b"data")
        && img_data.to_bool()
    {
        let mut img = PhpArray::new();
        img.insert(Key::from_bytes(b"data".to_vec()), img_data.clone());
        img.insert(
            Key::from_bytes(b"mime".to_vec()),
            image
                .get_bytes(b"image_mime")
                .cloned()
                .unwrap_or(Value::Null),
        );
        metadata.insert(Key::from_bytes(b"image".to_vec()), Value::Array(img));
    }
    Ok(())
}

fn audio_value_to_php(value: wprs_media::id3::AudioValue) -> wprs_php::Value {
    use wprs_media::id3::AudioValue;
    use wprs_php::{Key, PhpArray, Value};
    match value {
        AudioValue::Int(n) => Value::Int(n),
        AudioValue::Float(f) => Value::Float(f),
        AudioValue::Bool(b) => Value::Bool(b),
        AudioValue::Text(t) => Value::String(t.into_bytes()),
        AudioValue::Array(items) => {
            let mut arr = PhpArray::new();
            for (name, val) in items {
                arr.insert(
                    Key::from_bytes(name.as_bytes().to_vec()),
                    audio_value_to_php(val),
                );
            }
            Value::Array(arr)
        }
    }
}

/// `wp_read_video_metadata( $file )` (`wp-admin/includes/media.php`).
///
/// Returns `Ok(None)` when `$file` does not exist (PHP `false`).
pub(crate) fn wp_read_video_metadata(
    ctx: &mut Ctx,
    file: &std::path::Path,
) -> Result<Option<wprs_php::PhpArray>> {
    if !file.exists() {
        return Ok(None);
    }
    let data = std::fs::read(file).map_err(|e| format!("wp_read_video_metadata: {e}"))?;
    let pairs = wprs_media::id3::read_video_metadata(&data).unwrap_or_default();
    let mut meta = wprs_php::PhpArray::new();
    for (name, value) in pairs {
        meta.insert(
            wprs_php::Key::from_bytes(name.as_bytes().to_vec()),
            audio_value_to_php(value),
        );
    }
    let file_format = meta
        .get(&wprs_php::Key::from_bytes(b"fileformat".to_vec()))
        .cloned()
        .unwrap_or(wprs_php::Value::Null);
    let filtered = wprs_hooks::apply_filters(
        ctx,
        "wp_read_video_metadata",
        wprs_php::Value::Array(meta),
        &[
            wprs_php::Value::String(file.to_string_lossy().as_bytes().to_vec()),
            file_format,
            wprs_php::Value::Array(wprs_php::PhpArray::new()),
        ],
    );
    match filtered {
        wprs_php::Value::Array(a) => Ok(Some(a)),
        wprs_php::Value::Bool(false) => Ok(None),
        _ => Ok(Some(wprs_php::PhpArray::new())),
    }
}

/// `_cleanup_image_add_caption( $matches )` (`wp-admin/includes/media.php`).
///
/// Replaces any run of `\r`, `\n`, or `\t` with a single space.
pub(crate) fn _cleanup_image_add_caption(matched: &str) -> String {
    let mut out = String::with_capacity(matched.len());
    let mut in_ws = false;
    for ch in matched.chars() {
        if matches!(ch, '\r' | '\n' | '\t') {
            if !in_ws {
                out.push(' ');
                in_ws = true;
            }
        } else {
            in_ws = false;
            out.push(ch);
        }
    }
    out
}

/// Matches `/width=["']([0-9]+)/` and returns the captured digits.
fn extract_width_attr(html: &str) -> Option<&str> {
    let bytes = html.as_bytes();
    let needle = b"width=";
    let mut i = 0;
    while i + needle.len() + 2 <= bytes.len() {
        if &bytes[i..i + needle.len()] == needle && matches!(bytes[i + needle.len()], b'"' | b'\'')
        {
            let digits_start = i + needle.len() + 1;
            let mut digits_end = digits_start;
            while digits_end < bytes.len() && bytes[digits_end].is_ascii_digit() {
                digits_end += 1;
            }
            if digits_end > digits_start {
                return Some(&html[digits_start..digits_end]);
            }
        }
        i += 1;
    }
    None
}

/// Applies `preg_replace_callback('/<[a-zA-Z0-9]+(?: [^<>]+>)*/', '_cleanup_image_add_caption', $caption)`.
fn cleanup_caption_tags(caption: &str) -> String {
    let bytes = caption.as_bytes();
    let mut out = String::with_capacity(caption.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_alphanumeric() {
            let start = i;
            let mut end = i + 1;
            while end < bytes.len() && bytes[end].is_ascii_alphanumeric() {
                end += 1;
            }
            loop {
                if end < bytes.len() && bytes[end] == b' ' {
                    let mut j = end + 1;
                    while j < bytes.len() && bytes[j] != b'<' && bytes[j] != b'>' {
                        j += 1;
                    }
                    if j > end + 1 && j < bytes.len() && bytes[j] == b'>' {
                        end = j + 1;
                        continue;
                    }
                }
                break;
            }
            out.push_str(&_cleanup_image_add_caption(&caption[start..end]));
            i = end;
        } else {
            let ch = caption[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

/// Applies `preg_replace('/[ \n\t]*\n[ \t]*/', '<br />', $caption)`.
fn replace_caption_newlines(caption: &str) -> String {
    let bytes = caption.as_bytes();
    let mut out = String::with_capacity(caption.len());
    let mut i = 0;
    while i < bytes.len() {
        if matches!(bytes[i], b' ' | b'\n' | b'\t') {
            let start = i;
            let mut has_newline = false;
            while i < bytes.len() && matches!(bytes[i], b' ' | b'\n' | b'\t') {
                if bytes[i] == b'\n' {
                    has_newline = true;
                }
                i += 1;
            }
            if has_newline {
                out.push_str("<br />");
            } else {
                out.push_str(&caption[start..i]);
            }
        } else {
            let ch = caption[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

/// Applies `preg_replace('/(class=["\'][^\'"]*)align(none|left|right|center)\s?/', '$1', $html)`.
fn strip_align_class(html: &str) -> String {
    let bytes = html.as_bytes();
    let mut out = String::with_capacity(html.len());
    let mut i = 0;
    let aligns: [&[u8]; 4] = [b"alignnone", b"alignleft", b"alignright", b"aligncenter"];
    while i < bytes.len() {
        if i + 7 <= bytes.len()
            && &bytes[i..i + 6] == b"class="
            && matches!(bytes[i + 6], b'"' | b'\'')
        {
            let span_start = i + 7;
            let mut span_end = span_start;
            while span_end < bytes.len() && !matches!(bytes[span_end], b'"' | b'\'') {
                span_end += 1;
            }
            // Greedy `[^'"]*` matches the rightmost `align(none|left|right|center)` in the span.
            let mut found: Option<(usize, usize)> = None;
            let mut pos = span_start;
            while pos < span_end {
                for tok in aligns {
                    if pos + tok.len() <= span_end && &bytes[pos..pos + tok.len()] == tok {
                        let mut tok_end = pos + tok.len();
                        if tok_end < bytes.len()
                            && matches!(bytes[tok_end], b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
                        {
                            tok_end += 1;
                        }
                        found = Some((pos, tok_end));
                    }
                }
                pos += 1;
            }
            if let Some((del_start, del_end)) = found {
                out.push_str(&html[i..del_start]);
                i = del_end;
                continue;
            }
        }
        let ch = html[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// `image_add_caption( $html, $id, $caption, $title, $align, $url, $size, $alt = '' )`
/// (`wp-admin/includes/media.php`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn image_add_caption(
    ctx: &mut Ctx,
    html: &str,
    id: i64,
    caption: &str,
    _title: &str,
    align: &str,
    _url: &str,
    _size: &wprs_php::Value,
    _alt: &str,
) -> Result<String> {
    let caption = wprs_hooks::apply_filters(
        ctx,
        "image_add_caption_text",
        wprs_php::Value::String(caption.as_bytes().to_vec()),
        &[wprs_php::Value::Int(id)],
    );
    if !caption.to_bool()
        || wprs_hooks::apply_filters(
            ctx,
            "disable_captions",
            wprs_php::Value::String(Vec::new()),
            &[],
        )
        .to_bool()
    {
        return Ok(html.to_string());
    }
    let caption = lossy(&caption.to_string_bytes());
    let caption = caption.as_str();
    let id_attr = if id > 0 {
        format!("attachment_{id}")
    } else {
        String::new()
    };
    let Some(width) = extract_width_attr(html) else {
        return Ok(html.to_string());
    };
    let caption = caption.replace("\r\n", "\n").replace('\r', "\n");
    let caption = cleanup_caption_tags(&caption);
    let caption = replace_caption_newlines(&caption);
    let html = strip_align_class(html);
    let align = if align.is_empty() || align == "0" {
        "none"
    } else {
        align
    };
    let shortcode = format!(
        "[caption id=\"{id_attr}\" align=\"align{align}\" width=\"{width}\"]{html} {caption}[/caption]"
    );
    let filtered = wprs_hooks::apply_filters(
        ctx,
        "image_add_caption_shortcode",
        wprs_php::Value::String(shortcode.into_bytes()),
        &[wprs_php::Value::String(html.as_bytes().to_vec())],
    );
    Ok(lossy(&filtered.to_string_bytes()))
}

/// `get_image_send_to_editor( $id, $caption, $title, $align, $url = '', $rel = false, $size = 'medium', $alt = '' )`
/// (`wp-admin/includes/media.php`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn get_image_send_to_editor(
    ctx: &mut Ctx,
    id: i64,
    caption: &str,
    title: &str,
    align: &str,
    url: &str,
    rel: &wprs_php::Value,
    size: &wprs_php::Value,
    alt: &str,
) -> Result<String> {
    for hook in [
        "get_image_tag_class",
        "get_image_tag",
        "image_send_to_editor",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let mut html = lossy(
        &wprs_theme::attachment::get_image_tag(
            ctx,
            id,
            alt.as_bytes(),
            b"",
            align.as_bytes(),
            size,
        )
        .map_err(|e| e.to_string())?,
    );
    let rel_attr = if rel.to_bool() {
        if let wprs_php::Value::String(bytes) = rel {
            format!(" rel=\"{}\"", page::esc_attr(ctx, bytes)?)
        } else {
            format!(" rel=\"attachment wp-att-{id}\"")
        }
    } else {
        String::new()
    };
    if !url.is_empty() && url != "0" {
        html = format!(
            "<a href=\"{}\"{rel_attr}>{html}</a>",
            page::esc_url(ctx, url.as_bytes())?
        );
    }
    // Default `image_send_to_editor` filter (priority 20): `image_add_caption`.
    image_add_caption(ctx, &html, id, caption, title, align, url, size, alt)
}

/// `image_media_send_to_editor( $html, $attachment_id, $attachment )`
/// (`wp-admin/includes/media.php`).
pub(crate) fn image_media_send_to_editor(
    ctx: &mut Ctx,
    html: &str,
    attachment_id: i64,
    attachment: &wprs_php::PhpArray,
) -> Result<String> {
    use wprs_php::Value;
    let Some(post) =
        wprs_theme::comments::get_post(ctx, attachment_id).map_err(|e| e.to_string())?
    else {
        return Ok(html.to_string());
    };
    let mime = post
        .iter()
        .find(|(k, _)| k == "post_mime_type")
        .and_then(|(_, v)| v.as_deref())
        .unwrap_or_default();
    if !mime.starts_with(b"image") {
        return Ok(html.to_string());
    }
    let url_val = attachment
        .get_bytes(b"url")
        .map(|v| lossy(&v.to_string_bytes()))
        .unwrap_or_default();
    let align_val = attachment
        .get_bytes(b"align")
        .filter(|v| v.to_bool())
        .map(|v| lossy(&v.to_string_bytes()))
        .unwrap_or_else(|| "none".to_string());
    let size_val = attachment
        .get_bytes(b"image-size")
        .filter(|v| v.to_bool())
        .cloned()
        .unwrap_or_else(|| Value::String(b"medium".to_vec()));
    let alt_val = attachment
        .get_bytes(b"image_alt")
        .filter(|v| v.to_bool())
        .map(|v| lossy(&v.to_string_bytes()))
        .unwrap_or_default();
    let att_link =
        wprs_feeds::permalinks::get_attachment_link(ctx, &post).map_err(|e| e.to_string())?;
    let rel = url_val.contains("attachment_id") || att_link == url_val.as_bytes();
    let caption = attachment
        .get_bytes(b"post_excerpt")
        .map(|v| lossy(&v.to_string_bytes()))
        .unwrap_or_default();
    let title = attachment
        .get_bytes(b"post_title")
        .map(|v| lossy(&v.to_string_bytes()))
        .unwrap_or_default();
    get_image_send_to_editor(
        ctx,
        attachment_id,
        &caption,
        &title,
        &align_val,
        &url_val,
        &Value::Bool(rel),
        &size_val,
        &alt_val,
    )
}

/// `media_send_to_editor( $html )` (`wp-admin/includes/media.php`).
///
/// Returns the `<script>` markup that PHP echoes before calling `exit;`.
pub(crate) fn media_send_to_editor(html: &str) -> String {
    let encoded = php_json(&serde_json::Value::String(html.to_string()));
    format!(
        "\t<script>\n\tvar win = window.dialogArguments || opener || parent || top;\n\twin.send_to_editor( {encoded} );\n\t</script>\n\t"
    )
}

#[cfg(test)]
mod tests {
    use wprs_php::Value;

    #[test]
    fn sizes() {
        assert_eq!(super::size_format(2 * 1024 * 1024), "2 MB");
        assert_eq!(super::size_format(1536), "1.5 KB");
    }

    #[test]
    fn cleanup_and_caption_helpers() {
        assert_eq!(
            super::_cleanup_image_add_caption("<a\n\thref=\"x\"\r\nclass=\"y\">"),
            "<a href=\"x\" class=\"y\">"
        );
        assert_eq!(
            super::extract_width_attr("<img src=\"a.jpg\" width=\"300\" height=\"200\" />"),
            Some("300")
        );
        assert_eq!(
            super::extract_width_attr("<img width='auto' width='120' />"),
            Some("120")
        );
        assert_eq!(
            super::strip_align_class("<img class=\"alignleft size-medium wp-image-1\" />"),
            "<img class=\"size-medium wp-image-1\" />"
        );
        assert_eq!(
            super::replace_caption_newlines("Line 1 \n\t Line 2\n\nLine 3"),
            "Line 1<br />Line 2<br />Line 3"
        );
        assert_eq!(
            super::media_send_to_editor("<img src=\"/a.jpg\" />"),
            "\t<script>\n\tvar win = window.dialogArguments || opener || parent || top;\n\twin.send_to_editor( \"\\u003Cimg src=\\\"/a.jpg\\\" /\\u003E\" );\n\t</script>\n\t"
        );
    }

    #[test]
    fn media_creation_timestamp() {
        let asf = Value::from_json(serde_json::json!({
            "fileformat": "asf",
            "asf": {"file_properties_object": {"creation_date_unix": 1700000000}}
        }));
        assert_eq!(
            super::wp_get_media_creation_timestamp(&asf),
            Some(1700000000)
        );

        let mkv = Value::from_json(serde_json::json!({
            "fileformat": "matroska",
            "matroska": {"comments": {"creation_time": ["2023-05-15T10:20:30Z"]}}
        }));
        assert_eq!(
            super::wp_get_media_creation_timestamp(&mkv),
            Some(1684146030)
        );

        let mp4 = Value::from_json(serde_json::json!({
            "fileformat": "mp4",
            "quicktime": {"moov": {"subatoms": [{"creation_time_unix": 1600000000}]}}
        }));
        assert_eq!(
            super::wp_get_media_creation_timestamp(&mp4),
            Some(1600000000)
        );

        let empty = Value::from_json(serde_json::json!({}));
        assert_eq!(super::wp_get_media_creation_timestamp(&empty), None);
    }
}
