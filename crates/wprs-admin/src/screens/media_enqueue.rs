//! wp_enqueue_media() (wp-includes/media.php), the media scripts'
//! localized data (wp_default_scripts, wp_plupload_default_settings) and the
//! media templates it prints on admin_footer (wp-includes/media-template.php).
use super::edit_form_blocks::json;
use super::page::{Admin, lossy, nonce, option, option_bytes};
use super::{Result, require_unhooked, text, unsupported};
use crate::{Ctx, login};
use std::sync::OnceLock;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::QueryContext as _;

const MEDIA_VIEWS_L10N: &str = include_str!("templates/media_views_l10n.json");
const PLUPLOAD_L10N: &str = include_str!("templates/plupload_l10n.json");
const MEJS_L10N: &str = include_str!("templates/mejs_l10n.json");
pub(crate) const MEDIA_TEMPLATES: &str = include_str!("templates/media_templates.html");

pub(crate) fn plupload_l10n_json() -> &'static str {
    static CACHED: OnceLock<String> = OnceLock::new();
    CACHED.get_or_init(|| json(&parse(PLUPLOAD_L10N)).expect("pinned plupload strings"))
}

pub(crate) fn mejs_l10n_script() -> &'static str {
    static CACHED: OnceLock<String> = OnceLock::new();
    CACHED.get_or_init(|| {
        format!(
            "var mejsL10n = {};",
            json(&parse(MEJS_L10N)).expect("pinned mejs strings")
        )
    })
}

fn media_views_l10n_prefix(is_page: bool) -> &'static str {
    static CACHED: OnceLock<(String, String)> = OnceLock::new();
    let (post_prefix, page_prefix) = CACHED.get_or_init(|| {
        let build = |insert: &str, uploaded: &str| {
            let replaced = MEDIA_VIEWS_L10N
                .replace("{insert_into_item}", insert)
                .replace("{uploaded_to_this_item}", uploaded);
            let encoded = json(&parse(&replaced)).expect("pinned media views strings");
            encoded
                .strip_suffix('}')
                .expect("media views JSON object")
                .to_owned()
        };
        (
            build("Insert into post", "Uploaded to this post"),
            build("Insert into page", "Uploaded to this page"),
        )
    });
    if is_page { page_prefix } else { post_prefix }
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}
fn assoc(pairs: Vec<(&str, Value)>) -> Value {
    let mut array = PhpArray::new();
    for (name, value) in pairs {
        array.insert(key(name), value);
    }
    Value::Array(array)
}
fn list(items: Vec<Value>) -> Value {
    let mut array = PhpArray::new();
    for (i, item) in items.into_iter().enumerate() {
        array.insert(Key::Int(i as i64), item);
    }
    Value::Array(array)
}
fn parse(source: &str) -> Value {
    Value::from_json(serde_json::from_str(source).expect("pinned media strings"))
}

/// wp_get_audio_extensions(), wp_get_video_extensions().
const AUDIO: [&str; 5] = ["mp3", "ogg", "flac", "m4a", "wav"];
const VIDEO: [&str; 5] = ["mp4", "m4v", "webm", "ogv", "flv"];

/// get_post_mime_types() labels (wp_list_pluck( ..., 0 )).
pub(crate) const POST_MIME_TYPES: &[(&str, &str)] = &[
    ("image", "Images"),
    ("audio", "Audio"),
    ("video", "Video"),
    (
        "application/msword,application/vnd.openxmlformats-officedocument.wordprocessingml.document,application/vnd.ms-word.document.macroEnabled.12,application/vnd.ms-word.template.macroEnabled.12,application/vnd.oasis.opendocument.text,application/vnd.apple.pages,application/pdf,application/vnd.ms-xpsdocument,application/oxps,application/rtf,application/wordperfect,application/octet-stream",
        "Documents",
    ),
    (
        "application/vnd.apple.numbers,application/vnd.oasis.opendocument.spreadsheet,application/vnd.ms-excel,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet,application/vnd.ms-excel.sheet.macroEnabled.12,application/vnd.ms-excel.sheet.binary.macroEnabled.12",
        "Spreadsheets",
    ),
    (
        "application/x-gzip,application/rar,application/x-tar,application/zip,application/x-7z-compressed",
        "Archives",
    ),
];

/// get_allowed_mime_types() as ordered (extension pattern, MIME type) pairs.
fn allowed_mimes(ctx: &mut Ctx, admin: &mut Admin) -> Result<Vec<(String, String)>> {
    let Value::Array(mimes) = super::block_editor_settings::allowed_mime_types_value(ctx, admin)?
    else {
        return Err("allowed mime types".into());
    };
    Ok(mimes
        .iter()
        .map(|(k, v)| {
            let k = match k {
                Key::String(s) => lossy(s),
                Key::Int(n) => n.to_string(),
            };
            let v = match v {
                Value::String(s) => lossy(s),
                _ => String::new(),
            };
            (k, v)
        })
        .collect())
}

/// wp_enqueue_media( array( 'post' => $post_id ) ).
pub(crate) fn wp_enqueue_media(ctx: &mut Ctx, admin: &mut Admin, post: Option<i64>) -> Result<()> {
    for hook in [
        "media_upload_tabs",
        "media_library_show_audio_playlist",
        "media_library_show_video_playlist",
        "media_library_months_with_files",
        "media_library_infinite_scrolling",
        "disable_captions",
        "media_view_settings",
        "media_view_strings",
        "wp_enqueue_media",
        "post_mime_types",
        "plupload_default_settings",
        "plupload_default_params",
        "big_image_size_threshold",
        "wp_image_editors",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let props = assoc(vec![
        ("link", option(ctx, "image_default_link_type")?),
        ("align", option(ctx, "image_default_align")?),
        ("size", option(ctx, "image_default_size")?),
    ]);
    let mimes = allowed_mimes(ctx, admin)?;
    let mut ext_mimes = Vec::new();
    for ext in AUDIO.iter().chain(VIDEO.iter()) {
        // preg_match( '#' . $ext . '#i', $ext_preg ): a substring test.
        if let Some((_, mime)) = mimes
            .iter()
            .find(|(pattern, _)| pattern.to_ascii_lowercase().contains(ext))
        {
            ext_mimes.push((*ext, text(mime.as_bytes())));
        }
    }
    // The attachment months, newest first.
    let p = ctx.table_prefix();
    let rows = ctx
        .query_rows(&format!(
            "SELECT DISTINCT YEAR( post_date ) AS year, MONTH( post_date ) AS month FROM {p}posts WHERE post_type = 'attachment' ORDER BY post_date DESC"
        ))
        .map_err(|e| e.to_string())?;
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let mut months = Vec::new();
    for row in rows {
        let year = lossy(&wprs_feeds::content::field(&row, "year"));
        let month = lossy(&wprs_feeds::content::field(&row, "month"));
        let index: usize = month.parse().map_err(|_| "attachment month".to_string())?;
        let name = MONTHS
            .get(index.wrapping_sub(1))
            .ok_or("attachment month")?;
        let year_number: i64 = year.parse().map_err(|_| "attachment year".to_string())?;
        months.push(assoc(vec![
            ("year", text(year.as_bytes())),
            ("month", text(month.as_bytes())),
            ("text", text(format!("{name} {year_number}").as_bytes())),
        ]));
    }
    let infinite = !matches!(
        super::page::user_option(ctx, admin.user_id, "infinite_scrolling")?,
        Value::String(s) if s == b"false"
    );
    let tab_url = login::admin_url(ctx, "media-upload.php", "admin")?;
    let tab_url = login::add_query_arg(ctx, &[("chromeless", Value::Bool(true))], &tab_url)?;
    let mut mime_types = PhpArray::new();
    for (mime, label) in POST_MIME_TYPES {
        mime_types.insert(key(mime), text(label.as_bytes()));
    }
    let send = nonce(ctx, "media-send-to-editor")?;
    let thumb = nonce(ctx, "set-attachment-thumbnail")?;
    // $settings['post'] only for a post argument.
    let post_settings = match post {
        Some(post_id) => {
            let update = nonce(ctx, &format!("update-post_{post_id}"))?;
            // Posts and pages support thumbnails, as the theme does.
            let featured = ctx
                .query_column(&format!(
                    "SELECT meta_value FROM {p}postmeta WHERE post_id = {post_id} AND meta_key = '_thumbnail_id' ORDER BY meta_id LIMIT 1"
                ))
                .map_err(|e| e.to_string())?;
            let featured = match featured.first() {
                Some(v) if text(v).to_bool() => text(v),
                _ => Value::Int(-1),
            };
            Some(assoc(vec![
                ("id", Value::Int(post_id)),
                ("nonce", text(update.as_bytes())),
                ("featuredImageId", featured),
            ]))
        }
        None => None,
    };
    let proxy = login::admin_url(ctx, "", "admin")?;
    let _ = proxy;
    // rest_url( 'oembed/1.0/proxy' ): /wp-json/ under pretty permalinks.
    let oembed =
        wprs_feeds::permalinks::rest_url(ctx, "oembed/1.0/proxy").map_err(|e| e.to_string())?;
    // The $content_width global a classic theme sets.
    let content_width = match wprs_feeds::FeedContext::feed_state(ctx).content_width {
        Some(width) => Value::Int(width),
        None => Value::Null,
    };
    let settings = assoc(vec![
        ("tabs", Value::Array(PhpArray::new())),
        ("tabUrl", Value::String(tab_url)),
        ("mimeTypes", Value::Array(mime_types)),
        ("captions", Value::Bool(true)),
        (
            "nonce",
            assoc(vec![
                ("sendToEditor", text(send.as_bytes())),
                ("setAttachmentThumbnail", text(thumb.as_bytes())),
            ]),
        ),
        (
            "post",
            post_settings
                .clone()
                .unwrap_or_else(|| assoc(vec![("id", Value::Int(0))])),
        ),
        ("defaultProps", props),
        (
            "attachmentCounts",
            assoc(vec![("audio", Value::Int(1)), ("video", Value::Int(1))]),
        ),
        ("oEmbedProxyUrl", Value::String(oembed)),
        (
            "embedExts",
            list(
                AUDIO
                    .iter()
                    .chain(VIDEO.iter())
                    .map(|e| text(e.as_bytes()))
                    .collect(),
            ),
        ),
        ("embedMimes", assoc(ext_mimes)),
        ("contentWidth", content_width),
        ("months", list(months)),
        ("mediaTrash", Value::Int(0)),
        ("infiniteScrolling", Value::Int(i64::from(infinite))),
    ]);
    let prefix = media_views_l10n_prefix(admin.typenow == "page");
    let settings_json = json(&settings)?;
    let mut views_json = String::with_capacity(prefix.len() + 13 + settings_json.len());
    views_json.push_str(prefix);
    views_json.push_str(",\"settings\":");
    views_json.push_str(&settings_json);
    views_json.push('}');
    admin.enqueue_script("media-editor")?;
    admin
        .scripts
        .localize_raw("media-views", "_wpMediaViewsL10n", &views_json);
    admin.enqueue_script("media-audiovideo")?;
    admin.enqueue_style("media-views")?;
    admin.enqueue_script("mce-view")?;
    admin.enqueue_script("image-edit")?;
    admin.enqueue_style("imgareaselect")?;
    plupload_default_settings(ctx, admin, &mimes)?;
    admin.media_templates = true;
    Ok(())
}

/// Localizes `mediaelement-core` and `mediaelement` on a script registry.
pub(crate) fn localize_mediaelement_scripts(
    ctx: &mut Ctx,
    scripts: &mut wprs_scripts::Dependencies,
) -> Result<()> {
    scripts.add_inline_script("mediaelement-core", mejs_l10n_script(), false);
    require_unhooked(ctx, "mejs_settings")?;
    scripts.localize_raw(
        "mediaelement",
        "_wpmejsSettings",
        "{\"pluginPath\":\"/wp-includes/js/mediaelement/\",\"classPrefix\":\"mejs-\",\"stretching\":\"responsive\",\"audioShortcodeLibrary\":\"mediaelement\",\"videoShortcodeLibrary\":\"mediaelement\"}",
    );
    Ok(())
}

/// The dynamic part of `wp_default_scripts` localizations of the media scripts
/// (the static `media-models`, `wp-plupload`, `mediaelement-core`, and
/// `mediaelement` payloads are pre-baked into the `OnceLock` admin script base).
pub(crate) fn localize_media_scripts_dynamic(ctx: &mut Ctx, admin: &mut Admin) -> Result<()> {
    require_unhooked(ctx, "mejs_settings")?;
    // mce-view: array_keys( $shortcode_tags ).
    let tags: Vec<Value> = wprs_formatting::texturize::TexturizeContext::shortcode_tags(ctx)
        .iter()
        .map(|t| text(t))
        .collect();
    admin.scripts.localize_raw(
        "mce-view",
        "mceViewL10n",
        &json(&assoc(vec![("shortcodes", list(tags))]))?,
    );
    Ok(())
}

/// wp_plupload_default_settings().
fn plupload_default_settings(
    ctx: &mut Ctx,
    admin: &mut Admin,
    mimes: &[(String, String)],
) -> Result<()> {
    let mut extensions = Vec::new();
    for (pattern, _) in mimes {
        extensions.extend(pattern.split('|').map(str::to_string));
    }
    let is_mobile = wprs_theme::ThemeContext::theme_state(ctx).mobile;
    let upload_nonce = nonce(ctx, "media-form")?;
    let mut default_entries = vec![
        ("file_data_name", text(b"async-upload")),
        ("url", text(b"/wp-admin/async-upload.php")),
        (
            "filters",
            assoc(vec![
                (
                    "max_file_size",
                    text(format!("{}b", super::block_editor_settings::MAX_UPLOAD_SIZE).as_bytes()),
                ),
                (
                    "mime_types",
                    list(vec![assoc(vec![(
                        "extensions",
                        text(extensions.join(",").as_bytes()),
                    )])]),
                ),
            ]),
        ),
        (
            "multipart_params",
            assoc(vec![
                ("action", text(b"upload-attachment")),
                ("_wpnonce", text(upload_nonce.as_bytes())),
            ]),
        ),
    ];
    let ua = ctx.user_agent.as_deref().unwrap_or_default();
    let can_upload = wprs_php::functions_php::_device_can_upload(is_mobile, ua);
    // iOS 7.x video upload workaround from wp-includes/media.php.
    if is_mobile
        && wprs_php::contains_bytes(ua, b"OS 7_")
        && wprs_php::contains_bytes(ua, b"like Mac OS X")
    {
        default_entries.push(("multi_selection", Value::Bool(false)));
    }
    let defaults = assoc(default_entries);
    let settings = assoc(vec![
        ("defaults", defaults),
        (
            "browser",
            assoc(vec![
                ("mobile", Value::Bool(is_mobile)),
                ("supported", Value::Bool(can_upload)),
            ]),
        ),
        ("limitExceeded", Value::Bool(false)),
    ]);
    let script = format!("var _wpPluploadSettings = {};", json(&settings)?);
    // $wp_scripts->add_data( 'wp-plupload', 'data', "$data\n$script" ).
    admin.scripts.append_data("wp-plupload", &script);
    Ok(())
}

/// esc_js() for text that has been through esc_html(): its numeric
/// apostrophes become quotes, which addslashes() escapes.
fn esc_js_text(ctx: &mut Ctx, text: &str) -> Result<String> {
    require_unhooked(ctx, "js_escape")?;
    if text.contains('\\') {
        return unsupported("esc_js of text with backslashes");
    }
    let bytes = text.as_bytes();
    let mut plain = String::new();
    let mut i = 0;
    'outer: while i < bytes.len() {
        // preg_match( '/&#(x)?0*(?(1)27|39);?/i' )
        if bytes[i..].starts_with(b"&#") {
            let mut j = i + 2;
            let hex = matches!(bytes.get(j), Some(b'x' | b'X'));
            if hex {
                j += 1;
            }
            while bytes.get(j) == Some(&b'0') {
                j += 1;
            }
            let digits: &[u8] = if hex { b"27" } else { b"39" };
            if bytes[j..].starts_with(digits) {
                j += 2;
                if bytes.get(j) == Some(&b';') {
                    j += 1;
                }
                plain.push('\'');
                i = j;
                continue 'outer;
            }
        }
        let ch = text[i..].chars().next().ok_or("invalid UTF-8")?;
        plain.push(ch);
        i += ch.len_utf8();
    }
    let plain = plain.replace('\r', "");
    Ok(plain
        .replace('\'', "\\'")
        .replace('"', "\\\"")
        .replace('\n', "\\n"))
}

/// wp_print_media_templates() for a desktop browser.
/// `deprecated`: $_GET['error'] is 'deprecated' (the media.php redirect).
pub(crate) fn print_media_templates(ctx: &mut Ctx, deprecated: bool) -> Result<String> {
    require_unhooked(ctx, "image_size_names_choose")?;
    for hook in [
        "pre-upload-ui",
        "pre-plupload-upload-ui",
        "post-plupload-upload-ui",
        "post-upload-ui",
        "print_media_templates",
        "upload_ui_over_quota",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let is_mobile = wprs_theme::ThemeContext::theme_state(ctx).mobile;
    let ua = ctx.user_agent.as_deref().unwrap_or_default();
    if !wprs_php::functions_php::_device_can_upload(is_mobile, ua) {
        return unsupported("media templates for devices that cannot upload");
    }
    let site = lossy(&option_bytes(ctx, "siteurl")?);
    let view = if option_bytes(ctx, "wp_attachment_pages_enabled")? == b"1" {
        "View attachment page"
    } else {
        "View media file"
    };
    // esc_js( get_bloginfo( 'name' ) ) in the site icon preview template.
    let title = crate::login::bloginfo_display(ctx, "name", "blogname")?;
    let title = esc_js_text(ctx, &lossy(&title))?;
    let mut html = MEDIA_TEMPLATES
        .replace("{site}", &site)
        .replace("{view_media_text}", view)
        .replace("{site_title}", &title);
    if deprecated {
        let anchor = "<div class=\"attachment-media-view {{ data.orientation }}\">\n\t\t\t\t\t\t<h2 class=\"screen-reader-text\">Attachment Preview</h2>";
        if !html.contains(anchor) {
            return Err("media templates without the two-column details".into());
        }
        html = html.replacen(anchor, "<div class=\"attachment-media-view {{ data.orientation }}\">\n\t\t\t<div id=\"message\" class=\"notice error\"><p>The Edit Media screen is deprecated as of WordPress 6.3. Please use the Media Library instead.</p></div>\t\t\t<h2 class=\"screen-reader-text\">Attachment Preview</h2>", 1);
    }
    if !super::cross_origin::enabled(ctx) {
        return Ok(html);
    }
    let html = super::cross_origin::media_templates(html.as_bytes());
    String::from_utf8(html).map_err(|e| e.to_string())
}
