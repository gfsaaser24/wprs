//! wp-admin/media-upload.php: the legacy (pre-3.5.0) media upload popup
//! (`wp_iframe`, `media_upload_tabs`, `update_gallery_tab`,
//! `the_media_upload_tabs`, `media_upload_header`, `wp_media_upload_handler`,
//! `media_upload_type_form`).
use super::options::Request;
use super::page::{self, Admin, esc_attr, esc_url, lossy};
use super::routes::Screen;
use super::{Result, media, require_unhooked, screens, text, unsupported};
use crate::{Ctx, login};
use wprs_feeds::Response;
use wprs_php::{Key, Value};
use wprs_query::QueryContext as _;

pub(crate) const SCREENS: &[Screen] = &[Screen::get("media-upload.php", handle)];

const KNOWN_QUERY: &[&str] = &["type", "tab", "post_id", "action", "ID", "chromeless"];

fn handle(ctx: &mut Ctx, _pagenow: &'static str, query: &str) -> Result<Response> {
    let request = Request::parse(ctx, query)?;
    for (key, value) in request.get.iter() {
        let name = match key {
            Key::String(s) => lossy(s),
            Key::Int(n) => n.to_string(),
        };
        if !KNOWN_QUERY.contains(&name.as_str()) {
            return unsupported(&format!("media-upload.php with {name} query argument"));
        }
        if !matches!(value, Value::String(_)) {
            return unsupported("media-upload.php with array query arguments");
        }
    }
    let get_str = |name: &str| -> Option<String> {
        match request.get.get(&Key::from_bytes(name.as_bytes().to_vec())) {
            Some(Value::String(s)) => Some(lossy(s)),
            _ => None,
        }
    };
    let mut admin = match screens::bootstrap(ctx, "media-upload.php", "")? {
        Ok(admin) => admin,
        Err(denied) => return Ok(denied),
    };
    if !admin.can(ctx, "upload_files")? {
        return screens::die(
            ctx,
            &admin,
            "Sorry, you are not allowed to upload files.",
            None,
            403,
        );
    }
    admin.enqueue_script("plupload-handlers")?;
    admin.enqueue_script("image-edit")?;
    admin.enqueue_script("set-post-thumbnail")?;
    admin.enqueue_style("imgareaselect")?;
    admin.enqueue_script("media-gallery")?;

    let id = get_str("ID").map_or(0, |s| text(s.as_bytes()).to_int());
    let post_id = get_str("post_id").map_or(0, |s| text(s.as_bytes()).to_int());
    let has_post_id_param = request
        .get
        .get(&Key::from_bytes(b"post_id".to_vec()))
        .is_some();
    let action = get_str("action");
    if action.as_deref() == Some("edit") && id == 0 {
        return screens::die(
            ctx,
            &admin,
            "<h1>An error occurred during the upload process.</h1><p>Invalid item ID. You can view all media items in the <a href=\"upload.php\">Media Library</a>.</p>",
            None,
            403,
        );
    }
    if post_id != 0
        && !wprs_auth::capabilities::user_can(
            ctx,
            admin.user_id as i64,
            b"edit_post",
            &[Value::Int(post_id)],
        )
        .map_err(|e| e.to_string())?
    {
        return screens::die(
            ctx,
            &admin,
            "<h1>You need a higher level of permission.</h1><p>Sorry, you are not allowed to edit this item.</p>",
            None,
            403,
        );
    }

    for hook in [
        "media_upload_default_type",
        "media_upload_default_tab",
        "media_upload_tabs",
        "media_upload_form_url",
    ] {
        require_unhooked(ctx, hook)?;
    }

    let media_type = get_str("type").unwrap_or_else(|| "file".into());
    let tab = get_str("tab").unwrap_or_else(|| "type".into());
    let chromeless = get_str("chromeless").is_some_and(|s| !s.is_empty() && s != "0");

    let tabs = media_upload_tabs(ctx, has_post_id_param, post_id)?;
    let tab_known = tabs.iter().any(|(k, _)| k == &tab);

    if tab == "type" || !tab_known {
        if !matches!(media_type.as_str(), "image" | "audio" | "video" | "file") {
            return unsupported(&format!("media-upload.php type={media_type}"));
        }
        let body = render_type_form(ctx, &admin, &tabs, &media_type, &tab, post_id, chromeless)?;
        page::wp_iframe(
            ctx,
            &mut admin,
            "media_upload_type_form",
            Some("media-upload"),
            &body,
        )
    } else {
        unsupported(&format!("media-upload.php tab={tab}"))
    }
}

/// media_upload_tabs() with update_gallery_tab().
fn media_upload_tabs(
    ctx: &mut Ctx,
    has_post_id_param: bool,
    post_id: i64,
) -> Result<Vec<(String, String)>> {
    let mut tabs = vec![
        ("type".into(), "From Computer".into()),
        ("type_url".into(), "From URL".into()),
    ];
    if has_post_id_param && post_id > 0 {
        let p = ctx.table_prefix();
        let rows = ctx
            .query_column(&format!(
                "SELECT count(*) FROM {p}posts WHERE post_type = 'attachment' AND post_status != 'trash' AND post_parent = {post_id}"
            ))
            .map_err(|e| e.to_string())?;
        let count = rows.first().map_or(0, |v| text(v).to_int());
        if count > 0 {
            tabs.push((
                "gallery".into(),
                format!("Gallery (<span id='attachments-count'>{count}</span>)"),
            ));
        }
    }
    tabs.push(("library".into(), "Media Library".into()));
    Ok(tabs)
}

/// media_upload_header() + media_upload_type_form( 'image' ).
fn render_type_form(
    ctx: &mut Ctx,
    admin: &Admin,
    tabs: &[(String, String)],
    media_type: &str,
    tab: &str,
    post_id: i64,
    chromeless: bool,
) -> Result<String> {
    let mut out = format!("<script>post_id = {post_id};</script>");
    if !chromeless {
        out.push_str("<div id=\"media-upload-header\">");
        out.push_str(&the_media_upload_tabs(ctx, tabs, tab)?);
        out.push_str("</div>");
    }
    // wp_media_upload_handler() always calls media_upload_type_form( 'image', ... ).
    let form_type = "image";
    let form_action_url = login::admin_url(
        ctx,
        &format!("media-upload.php?type={form_type}&tab=type&post_id={post_id}"),
        "admin",
    )?;
    let form_action_url = esc_url(ctx, &form_action_url)?;
    let html_uploader = admin
        .user_settings
        .split('&')
        .any(|pair| pair.starts_with("uploader=") && pair != "uploader=" && pair != "uploader=0");
    let mut form_class = String::from("media-upload-form type-form validate");
    if html_uploader {
        form_class.push_str(" html-uploader");
    }
    let nonce_field = super::profile::nonce_field(ctx, "media-form", "_wpnonce")?;
    let upload_form = media::upload_form_html(ctx, post_id, media_type, tab)?;
    out.push_str(&format!(
        "\t<form enctype=\"multipart/form-data\" method=\"post\" action=\"{form_action_url}\" class=\"{form_class}\" id=\"{form_type}-form\">\n\t\t<input type=\"submit\" name=\"save\" id=\"save\" class=\"button hidden\" value=\"Save Changes\"  />\t<input type=\"hidden\" name=\"post_id\" id=\"post_id\" value=\"{post_id}\" />\n\t\t{nonce_field}\n\t<h3 class=\"media-title\">Add media files from your computer</h3>\n\n\t{upload_form}\n\t<script>\n\tjQuery(function($){{\n\t\tvar preloaded = $(\".media-item.preloaded\");\n\t\tif ( preloaded.length > 0 ) {{\n\t\t\tpreloaded.each(function(){{prepareMediaItem({{id:this.id.replace(/[^0-9]/g, '')}},'');}});\n\t\t}}\n\t\tupdateMediaForm();\n\t}});\n\t</script>\n\t<div id=\"media-items\">\n\t\t</div>\n\n\t<p class=\"savebutton ml-submit\">\n\t\t<input type=\"submit\" name=\"save\" id=\"save\" class=\"button\" value=\"Save all changes\"  />\t</p>\n\t</form>\n\t"
    ));
    Ok(out)
}

/// the_media_upload_tabs().
fn the_media_upload_tabs(ctx: &mut Ctx, tabs: &[(String, String)], tab: &str) -> Result<String> {
    let mut out = String::from("<ul id='sidemenu'>\n");
    let current = if tabs.iter().any(|(k, _)| k == tab) {
        tab
    } else {
        "type"
    };
    let uri = ctx.request_uri.clone();
    for (callback, label) in tabs {
        let class = if current == callback {
            " class='current'"
        } else {
            ""
        };
        let args = [
            (b"tab".to_vec(), text(callback.as_bytes())),
            (b"s".to_vec(), Value::Bool(false)),
            (b"paged".to_vec(), Value::Bool(false)),
            (b"post_mime_type".to_vec(), Value::Bool(false)),
            (b"m".to_vec(), Value::Bool(false)),
        ];
        let href = wprs_formatting::query_arg::add_query_arg(ctx, &args, &uri)
            .map_err(|e| e.to_string())?;
        let href = esc_url(ctx, &href)?;
        let id = esc_attr(ctx, format!("tab-{callback}").as_bytes())?;
        out.push_str(&format!(
            "\t<li id='{id}'><a href='{href}'{class}>{label}</a></li>\n"
        ));
    }
    out.push_str("</ul>\n");
    Ok(out)
}
