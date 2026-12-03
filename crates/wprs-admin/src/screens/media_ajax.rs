//! wp-admin/admin-ajax.php media actions for logged-in users: the
//! wp_ajax_query-attachments action (ajax-actions.php) the Media Library
//! grid and the media modal use to load attachments, and
//! save-attachment, and wp_prepare_attachment_for_js (media.php).
use super::page::{Admin, lossy, nonce, option, option_bytes};
use super::{Result, require_unhooked, unsupported};
use crate::{Ctx, login};
use serde_json::{Map, Value as Json, json};
use wprs_auth::cookie::AuthContext as _;
use wprs_feeds::Response;
use wprs_hooks::HookContext as _;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::{QueryContext as _, Row};
use wprs_rest::RestContext as _;

/// One `$_REQUEST` entry: `name`, `name[sub]`, or a list item
/// `query[post__in][]` / `query[post__not_in][]` (`list`).
#[derive(Clone)]
struct Field {
    name: Vec<u8>,
    sub: Option<Vec<u8>>,
    value: Vec<u8>,
    list: bool,
}

/// application/x-www-form-urlencoded pairs with at most one `[sub]` level.
fn form(bytes: &[u8]) -> Result<Vec<Field>> {
    let mut out = Vec::new();
    for pair in bytes.split(|c| *c == b'&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = match pair.iter().position(|c| *c == b'=') {
            Some(at) => (&pair[..at], &pair[at + 1..]),
            None => (pair, &b""[..]),
        };
        let key = wprs_php::functions::urldecode(k);
        let value = wprs_php::functions::urldecode(v);
        // query[post__in][] and query[post__not_in][]: the ID lists.
        let mut listed = false;
        for list in [&b"query[post__in]"[..], &b"query[post__not_in]"[..]] {
            if let Some(rest) = key.strip_prefix(list)
                && (rest == b"[]"
                    || (rest.len() > 2
                        && rest.starts_with(b"[")
                        && rest.ends_with(b"]")
                        && rest[1..rest.len() - 1].iter().all(u8::is_ascii_digit)))
            {
                out.push(Field {
                    name: b"query".to_vec(),
                    sub: Some(list[6..list.len() - 1].to_vec()),
                    value: value.clone(),
                    list: true,
                });
                listed = true;
            }
        }
        if listed {
            continue;
        }
        let (name, sub) = match key.iter().position(|c| *c == b'[') {
            Some(open) if key.ends_with(b"]") && !key[open + 1..key.len() - 1].contains(&b'[') => (
                key[..open].to_vec(),
                Some(key[open + 1..key.len() - 1].to_vec()),
            ),
            Some(_) => return unsupported("admin-ajax.php nested request arguments"),
            None => (key, None),
        };
        if name.is_empty() || name.iter().any(|b| matches!(b, b'.' | b' ' | b']')) {
            return unsupported("admin-ajax.php request names PHP rewrites");
        }
        out.push(Field {
            name,
            sub,
            value,
            list: false,
        });
    }
    Ok(out)
}

fn can(ctx: &mut Ctx, cap: &str, args: &[Value]) -> Result<bool> {
    wprs_auth::capabilities::current_user_can(ctx, cap.as_bytes(), args).map_err(|e| e.to_string())
}

/// admin-ajax.php for a request carrying authentication cookies.
/// None for any action other than the media ones.
/// Multipart POST to admin-ajax.php: wp_ajax_upload_attachment().
fn serve_multipart_upload(
    ctx: &mut Ctx,
    query: &str,
    content_type: &[u8],
) -> Result<Option<Response>> {
    let body = ctx.rest_body.0.clone();
    let parsed =
        wprs_rest::media_writes::parse_multipart_files(&body, content_type, b"async-upload")
            .map_err(|e| e.to_string())?;
    let mut request: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    if let Some(get) = wprs_php::functions::parse_str(query.as_bytes()) {
        for (key, value) in get.iter() {
            if let (Key::String(key), Value::String(value)) = (key, value) {
                request.push((key.clone(), value.clone()));
            }
        }
    }
    let mut post_action = None;
    for (name, value) in &parsed.fields {
        if name == b"action" {
            post_action = Some(value.clone());
        }
        request.retain(|(n, _)| n != name);
        request.push((name.clone(), value.clone()));
    }
    if post_action.as_deref() != Some(b"upload-attachment") {
        return Ok(None);
    }
    if let Some(constant) = ctx.unported_login_constant {
        return Err(format!("admin-ajax.php with {constant}"));
    }
    match option(ctx, "siteurl")? {
        Value::String(url) if url.starts_with(b"http://") || url.starts_with(b"https://") => (),
        _ => return unsupported("admin-ajax.php for non-HTTP(S) site URLs"),
    }
    for hook in [
        "determine_current_user",
        "nocache_headers",
        "admin_init",
        "wp_ajax_upload-attachment",
        "wp_prepare_attachment_for_js",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let user_id = super::auth_cookie_user(ctx)?;
    let Some(user_id) = user_id else {
        return unsupported("admin-ajax.php with invalid authentication cookies");
    };
    ctx.current_user = user_id;
    let mut admin = Admin::new(ctx, "admin-ajax.php")?;
    super::screens::admin_init(ctx, &mut admin)?;
    let charset = lossy(&option_bytes(ctx, "blog_charset")?);
    let mut headers: Vec<(String, String)> = vec![
        (
            "Content-Type".into(),
            format!("text/html; charset={charset}"),
        ),
        ("X-Robots-Tag".into(), "noindex".into()),
        ("X-Content-Type-Options".into(), "nosniff".into()),
        ("Expires".into(), "Wed, 11 Jan 1984 05:00:00 GMT".into()),
        (
            "Cache-Control".into(),
            "no-cache, must-revalidate, max-age=0, no-store, private".into(),
        ),
        ("X-Frame-Options".into(), "SAMEORIGIN".into()),
        (
            "Referrer-Policy".into(),
            "strict-origin-when-cross-origin".into(),
        ),
    ];
    let field = |name: &str| {
        request
            .iter()
            .find(|(n, _)| n == name.as_bytes())
            .map(|(_, v)| v.clone())
    };
    let (id, status, body) =
        super::media::upload_attachment_body(ctx, &mut admin, &field, parsed.file)?;
    if let Some(id) = id {
        headers.push(("X-WP-Upload-Attachment-ID".into(), id.to_string()));
    }
    Ok(Some(Response {
        status,
        headers,
        body,
    }))
}

pub(crate) fn serve(ctx: &mut Ctx, query: &str) -> Result<Option<Response>> {
    if !matches!(ctx.method.as_str(), "GET" | "POST") {
        return Ok(None);
    }
    // Multipart POST: wp_ajax_upload_attachment().
    if ctx.method == "POST"
        && let Some(content_type) = ctx.rest_body.1.clone()
        && content_type
            .split(|b| *b == b';')
            .next()
            .is_some_and(|t| t.trim_ascii().eq_ignore_ascii_case(b"multipart/form-data"))
    {
        return serve_multipart_upload(ctx, query, &content_type);
    }
    // $_REQUEST['action'], read without the full form parse so other
    // actions are left to their own handlers.
    let mut peeked = None;
    let mut post_action = None;
    let body = if ctx.method == "POST" {
        ctx.rest_body.0.clone()
    } else {
        Vec::new()
    };
    for (is_post, source) in [(false, query.as_bytes()), (true, body.as_slice())] {
        for pair in source.split(|b| *b == b'&') {
            let (k, v) = match pair.iter().position(|b| *b == b'=') {
                Some(at) => (&pair[..at], &pair[at + 1..]),
                None => (pair, &b""[..]),
            };
            if wprs_php::functions::urldecode(k) == b"action" {
                let decoded = wprs_php::functions::urldecode(v);
                if is_post {
                    post_action = Some(decoded.clone());
                }
                peeked = Some(decoded);
            }
        }
    }
    let is_media_action = match peeked.as_deref() {
        Some(b"query-attachments" | b"save-attachment" | b"get-attachment" | b"delete-post") => {
            true
        }
        Some(b"media-create-image-subsizes") => {
            ctx.method == "POST" && post_action.as_deref() == Some(b"media-create-image-subsizes")
        }
        Some(b"upload-attachment") => {
            ctx.method == "POST" && post_action.as_deref() == Some(b"upload-attachment")
        }
        _ => false,
    };
    if !is_media_action {
        return Ok(None);
    }
    let mut request = form(query.as_bytes())?;
    let mut post_fields = Vec::new();
    if ctx.method == "POST" {
        let (body, content_type) = ctx.rest_body.clone();
        let form_type = content_type.as_deref().is_some_and(|t| {
            t.split(|b| *b == b';').next().is_some_and(|t| {
                t.trim_ascii()
                    .eq_ignore_ascii_case(b"application/x-www-form-urlencoded")
            })
        });
        if !body.is_empty() && !form_type {
            return unsupported("admin-ajax.php bodies outside form encoding");
        }
        // $_REQUEST: POST values override GET ones (request_order 'GP').
        post_fields = form(&body)?;
        request.retain(|f| !post_fields.iter().any(|p| p.name == f.name));
        request.extend(post_fields.clone());
    }
    let action = request
        .iter()
        .find(|f| f.name == b"action" && f.sub.is_none())
        .map(|f| f.value.clone())
        .unwrap_or_default();
    if action.is_empty() || action == b"0" {
        return unsupported("logged-in admin-ajax.php without an action");
    }
    if !matches!(
        action.as_slice(),
        b"query-attachments"
            | b"save-attachment"
            | b"get-attachment"
            | b"delete-post"
            | b"media-create-image-subsizes"
            | b"upload-attachment"
    ) {
        return unsupported(&format!("admin-ajax.php action {}", lossy(&action)));
    }
    if let Some(constant) = ctx.unported_login_constant {
        return Err(format!("admin-ajax.php with {constant}"));
    }
    match option(ctx, "siteurl")? {
        Value::String(url) if url.starts_with(b"http://") || url.starts_with(b"https://") => (),
        _ => return unsupported("admin-ajax.php for non-HTTP(S) site URLs"),
    }
    for hook in [
        "determine_current_user",
        "nocache_headers",
        "admin_init",
        "wp_ajax_query-attachments",
        "wp_ajax_save-attachment",
        "wp_ajax_get-attachment",
        "wp_ajax_delete-post",
        "wp_ajax_media-create-image-subsizes",
        "wp_ajax_upload-attachment",
        "ajax_query_attachments_args",
        "wp_prepare_attachment_for_js",
    ] {
        require_unhooked(ctx, hook)?;
    }
    // is_user_logged_in(): in wp-admin the auth cookie decides.
    let user_id = super::auth_cookie_user(ctx)?;
    let Some(user_id) = user_id else {
        return unsupported("admin-ajax.php with invalid authentication cookies");
    };
    ctx.current_user = user_id;
    // do_action( 'admin_init' ): the core callbacks.
    let mut admin = Admin::new(ctx, "admin-ajax.php")?;
    super::screens::admin_init(ctx, &mut admin)?;
    let charset = lossy(&option_bytes(ctx, "blog_charset")?);
    let mut headers: Vec<(String, String)> = vec![
        ("X-Robots-Tag".into(), "noindex".into()),
        ("X-Content-Type-Options".into(), "nosniff".into()),
        ("Expires".into(), "Wed, 11 Jan 1984 05:00:00 GMT".into()),
        (
            "Cache-Control".into(),
            "no-cache, must-revalidate, max-age=0, no-store, private".into(),
        ),
        ("X-Frame-Options".into(), "SAMEORIGIN".into()),
        (
            "Referrer-Policy".into(),
            "strict-origin-when-cross-origin".into(),
        ),
    ];
    if action == b"get-attachment" || action == b"delete-post" {
        let (json, status, body) = if action == b"get-attachment" {
            let body = get_attachment(ctx, &request)?;
            (true, 200, body)
        } else {
            let (status, body) = delete_post(ctx, &request)?;
            (false, status, body)
        };
        let content_type = if json {
            format!("application/json; charset={charset}")
        } else {
            // wp_die( $n ): admin-ajax.php's text/html.
            format!("text/html; charset={charset}")
        };
        headers.insert(0, ("Content-Type".into(), content_type));
        return Ok(Some(Response {
            status,
            headers,
            body,
        }));
    }
    if action == b"upload-attachment" {
        let field = |name: &str| {
            request
                .iter()
                .rev()
                .find(|f| f.name == name.as_bytes() && f.sub.is_none())
                .map(|f| f.value.clone())
        };
        let (id, status, body) =
            super::media::upload_attachment_body(ctx, &mut admin, &field, None)?;
        if let Some(id) = id {
            headers.push(("X-WP-Upload-Attachment-ID".into(), id.to_string()));
        }
        headers.insert(
            0,
            (
                "Content-Type".into(),
                format!("text/html; charset={charset}"),
            ),
        );
        return Ok(Some(Response {
            status,
            headers,
            body,
        }));
    }
    if action == b"media-create-image-subsizes" {
        let (json, status, body) =
            media_create_image_subsizes(ctx, &request, &post_fields, &mut headers)?;
        let content_type = if json {
            format!("application/json; charset={charset}")
        } else {
            format!("text/html; charset={charset}")
        };
        headers.insert(0, ("Content-Type".into(), content_type));
        return Ok(Some(Response {
            status,
            headers,
            body,
        }));
    }
    if action == b"save-attachment" {
        let (status, body) = save_attachment(ctx, &request)?;
        let content_type = if status == 403 {
            // wp_die( -1, 403 ): admin-ajax.php's text/html.
            format!("text/html; charset={charset}")
        } else {
            format!("application/json; charset={charset}")
        };
        headers.insert(0, ("Content-Type".into(), content_type));
        return Ok(Some(Response {
            status,
            headers,
            body,
        }));
    }
    let query: Vec<(Vec<u8>, Vec<u8>)> = request
        .iter()
        .filter(|f| f.name == b"query" && !f.list)
        .filter_map(|f| f.sub.clone().map(|s| (s, f.value.clone())))
        .collect();
    let lists: Vec<(Vec<u8>, Vec<u8>)> = request
        .iter()
        .filter(|f| f.name == b"query" && f.list)
        .filter_map(|f| f.sub.clone().map(|s| (s, f.value.clone())))
        .collect();
    if request
        .iter()
        .any(|f| f.name == b"query" && f.sub.is_none())
    {
        return unsupported("query-attachments with a scalar query");
    }
    let body = query_attachments(ctx, &query, &lists, &mut headers)?;
    // wp_send_json(): the JSON Content-Type replaces the text/html one.
    headers.insert(
        0,
        (
            "Content-Type".into(),
            format!("application/json; charset={charset}"),
        ),
    );
    Ok(Some(Response {
        status: 200,
        headers,
        body: serde_json::to_vec(&body).map_err(|e| e.to_string())?,
    }))
}

/// wp_verify_nonce( $nonce, $action ) for the logged-in user (either tick).
pub(crate) fn verify_nonce(ctx: &mut Ctx, nonce: &[u8], action: &str) -> Result<bool> {
    let siteurl = option_bytes(ctx, "siteurl")?;
    let names = wprs_auth::cookie::CookieNames::new(&siteurl);
    let cookie = ctx
        .cookies
        .iter()
        .find(|(n, _)| n == names.logged_in.as_bytes())
        .map(|(_, v)| v.clone());
    let token = wprs_auth::cookie::session_token(cookie.as_deref());
    let user = ctx.current_user;
    let result = wprs_auth::cookie::wp_verify_nonce(
        ctx,
        nonce,
        &Value::String(action.as_bytes().to_vec()),
        user,
        &token,
    )
    .map_err(|e| e.to_string())?;
    Ok(result.is_some())
}

/// $_REQUEST[ $name ] as a scalar.
fn scalar(request: &[Field], name: &str) -> Option<Vec<u8>> {
    request
        .iter()
        .find(|f| f.name == name.as_bytes() && f.sub.is_none())
        .map(|f| f.value.clone())
}

/// wp_ajax_get_attachment(): the attachment's JS object, or
/// {"success":false}.
fn get_attachment(ctx: &mut Ctx, request: &[Field]) -> Result<Vec<u8>> {
    let failure = b"{\"success\":false}".to_vec();
    let Some(id) = scalar(request, "id") else {
        return Ok(failure);
    };
    let id = Value::String(id).to_int().abs();
    if id == 0 {
        return Ok(failure);
    }
    let Some(post) = wprs_theme::comments::get_post(ctx, id).map_err(|e| e.to_string())? else {
        return Ok(failure);
    };
    if field(&post, "post_type") != b"attachment" || !can(ctx, "upload_files", &[])? {
        return Ok(failure);
    }
    let Some(attachment) = prepare_attachment_for_js(ctx, &post)? else {
        return Ok(failure);
    };
    serde_json::to_vec(&json!({"success": true, "data": attachment})).map_err(|e| e.to_string())
}

/// wp_ajax_delete_post( 'delete-post' ) for attachments: the status and
/// the wp_die() body.
fn delete_post(ctx: &mut Ctx, request: &[Field]) -> Result<(u16, Vec<u8>)> {
    if ctx.method != "POST" {
        return unsupported("delete-post without a POST body");
    }
    // (int) $_POST['id'].
    let id = scalar(request, "id").map_or(0, |v| Value::String(v).to_int());
    // check_ajax_referer( "delete-post_$id" ): _ajax_nonce, then _wpnonce.
    require_unhooked(ctx, "check_ajax_referer")?;
    let sent = scalar(request, "_ajax_nonce")
        .or_else(|| scalar(request, "_wpnonce"))
        .unwrap_or_default();
    if !verify_nonce(ctx, &sent, &format!("delete-post_{id}"))? {
        return Ok((403, b"-1".to_vec()));
    }
    if !can(ctx, "delete_post", &[Value::Int(id)])? {
        return Ok((200, b"-1".to_vec()));
    }
    let Some(post) = wprs_theme::comments::get_post(ctx, id).map_err(|e| e.to_string())? else {
        return Ok((200, b"1".to_vec()));
    };
    if field(&post, "post_type") != b"attachment" {
        return unsupported("delete-post for other post types");
    }
    // wp_delete_post() of an attachment: wp_delete_attachment( $id ), which
    // deletes (MEDIA_TRASH is off).
    require_unhooked(ctx, "pre_delete_post")?;
    wprs_rest::media_writes::wp_delete_attachment(ctx, id).map_err(|e| e.to_string())?;
    Ok((200, b"1".to_vec()))
}

/// wp_ajax_media_create_image_subsizes().
fn media_create_image_subsizes(
    ctx: &mut Ctx,
    request: &[Field],
    post_fields: &[Field],
    headers: &mut Vec<(String, String)>,
) -> Result<(bool, u16, Vec<u8>)> {
    let json_error = |message: &str| -> Result<(bool, u16, Vec<u8>)> {
        let body = serde_json::to_vec(&json!({
            "success": false,
            "data": { "message": message },
        }))
        .map_err(|e| e.to_string())?;
        Ok((true, 200, body))
    };
    // check_ajax_referer( 'media-form' ).
    require_unhooked(ctx, "check_ajax_referer")?;
    let sent = scalar(request, "_ajax_nonce")
        .or_else(|| scalar(request, "_wpnonce"))
        .unwrap_or_default();
    if !verify_nonce(ctx, &sent, "media-form")? {
        return Ok((false, 403, b"-1".to_vec()));
    }
    if !can(ctx, "upload_files", &[])? {
        return json_error("Sorry, you are not allowed to upload files.");
    }
    if post_fields
        .iter()
        .any(|f| f.name == b"attachment_id" && f.sub.is_some())
    {
        return unsupported("media-create-image-subsizes with non-scalar attachment_id");
    }
    let attachment_id_raw = scalar(post_fields, "attachment_id").unwrap_or_default();
    if attachment_id_raw.is_empty() || attachment_id_raw == b"0" {
        return json_error("Upload failed. Please reload and try again.");
    }
    let attachment_id = Value::String(attachment_id_raw).to_int();
    let cleanup = scalar(post_fields, "_wp_upload_failed_cleanup")
        .is_some_and(|v| !v.is_empty() && v != b"0");
    if cleanup {
        let is_image = wprs_theme::attachment::wp_attachment_is_image(ctx, attachment_id)
            .map_err(|e| e.to_string())?;
        if is_image
            && can(ctx, "delete_post", &[Value::Int(attachment_id)])?
            && let Some(attachment) =
                wprs_theme::comments::get_post(ctx, attachment_id).map_err(|e| e.to_string())?
        {
            let gmt_bytes = field(&attachment, "post_date_gmt");
            let gmt = String::from_utf8_lossy(&gmt_bytes);
            if let Ok(parsed) = chrono::NaiveDateTime::parse_from_str(&gmt, "%Y-%m-%d %H:%M:%S") {
                let ts = parsed.and_utc().timestamp();
                if ctx.now() - ts < 600 {
                    wprs_rest::media_writes::wp_delete_attachment(ctx, attachment_id)
                        .map_err(|e| e.to_string())?;
                    return Ok((true, 200, b"{\"success\":true}".to_vec()));
                }
            }
        }
    }
    headers.push((
        "X-WP-Upload-Attachment-ID".into(),
        attachment_id.to_string(),
    ));
    wprs_rest::media_writes::update_image_subsizes(ctx, attachment_id)
        .map_err(|e| e.to_string())?;
    let legacy = scalar(post_fields, "_legacy_support").is_some_and(|v| !v.is_empty() && v != b"0");
    let response = if legacy {
        json!({ "id": attachment_id })
    } else {
        let attachment =
            match wprs_theme::comments::get_post(ctx, attachment_id).map_err(|e| e.to_string())? {
                Some(post) if field(&post, "post_type") == b"attachment" => {
                    prepare_attachment_for_js(ctx, &post)?
                }
                _ => None,
            };
        let Some(attachment) = attachment else {
            return json_error("Upload failed.");
        };
        attachment
    };
    let body = serde_json::to_vec(&json!({ "success": true, "data": response }))
        .map_err(|e| e.to_string())?;
    Ok((true, 200, body))
}

/// wp_ajax_save_attachment() (MEDIA_TRASH is off, so `status` changes are
/// ignored): the status and body it sends.
fn save_attachment(ctx: &mut Ctx, request: &[Field]) -> Result<(u16, Vec<u8>)> {
    let scalar = |name: &str| {
        request
            .iter()
            .find(|f| f.name == name.as_bytes() && f.sub.is_none())
            .map(|f| f.value.clone())
    };
    let failure = Ok((200, b"{\"success\":false}".to_vec()));
    let has_changes = request.iter().any(|f| f.name == b"changes");
    let Some(id) = scalar("id") else {
        return failure;
    };
    if !has_changes {
        return failure;
    }
    if request
        .iter()
        .any(|f| f.name == b"changes" && f.sub.is_none())
    {
        return unsupported("save-attachment with scalar changes");
    }
    // absint().
    let id = Value::String(id).to_int().abs();
    if id == 0 {
        return failure;
    }
    // check_ajax_referer( "update-post_$id", 'nonce' ).
    require_unhooked(ctx, "check_ajax_referer")?;
    let sent = scalar("nonce").unwrap_or_default();
    if !verify_nonce(ctx, &sent, &format!("update-post_{id}"))? {
        return Ok((403, b"-1".to_vec()));
    }
    if !can(ctx, "edit_post", &[Value::Int(id)])? {
        return failure;
    }
    let Some(before) = wprs_theme::comments::get_post(ctx, id).map_err(|e| e.to_string())? else {
        return failure;
    };
    if field(&before, "post_type") != b"attachment" {
        return failure;
    }
    let mime = field(&before, "post_mime_type");
    let change = |key: &str| {
        request
            .iter()
            .find(|f| f.name == b"changes" && f.sub.as_deref() == Some(key.as_bytes()))
            .map(|f| f.value.clone())
    };
    let mut title = field(&before, "post_title");
    let mut excerpt = field(&before, "post_excerpt");
    let mut content = field(&before, "post_content");
    let mut parent = Value::String(field(&before, "post_parent")).to_int();
    // wp_update_post() unslashes the stored fields along with the slashed
    // request values.
    if [&title, &excerpt, &content]
        .iter()
        .any(|v| v.contains(&b'\\'))
    {
        return unsupported("save-attachment on stored text with backslashes");
    }
    for key in ["title", "caption", "description", "alt", "parent"] {
        if change(key).is_some_and(|v| v.contains(&b'\\')) {
            return unsupported("save-attachment changes with backslashes");
        }
    }
    if let Some(value) = change("parent") {
        if value.is_empty() || !value.iter().all(u8::is_ascii_digit) {
            return unsupported("non-numeric save-attachment parents");
        }
        parent = Value::String(value).to_int();
    }
    if let Some(value) = change("title") {
        title = value;
    }
    if let Some(value) = change("caption") {
        excerpt = value;
    }
    if let Some(value) = change("description") {
        content = value;
    }
    if let Some(alt) = change("alt") {
        let current = meta(ctx, id, "_wp_attachment_image_alt")?;
        // get_post_meta( ..., true ) is '' without a row.
        let same = match &current {
            Some(Value::String(v)) => *v == alt,
            None => alt.is_empty(),
            Some(_) => false,
        };
        if !same {
            // wp_strip_all_tags( $alt, true ).
            if alt.contains(&b'<') {
                return unsupported("save-attachment alt text with tags");
            }
            let text = lossy(&alt);
            let collapsed = text
                .split([' ', '\t', '\r', '\n'])
                .filter(|w| !w.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            wprs_rest::media_writes::set_meta(
                ctx,
                id,
                "_wp_attachment_image_alt",
                &Value::String(collapsed.trim().as_bytes().to_vec()),
            )
            .map_err(|e| e.to_string())?;
        }
    }
    // wp_attachment_is( 'audio' ): the 'edit' ID3 keys into the metadata.
    let attached = meta_text(ctx, id, "_wp_attached_file")?;
    let ext = wprs_media::filename::extension(attached.as_bytes()).to_ascii_lowercase();
    if mime.starts_with(b"audio/")
        && matches!(ext.as_slice(), b"mp3" | b"ogg" | b"flac" | b"m4a" | b"wav")
    {
        for hook in [
            "wp_get_attachment_id3_keys",
            "wp_update_attachment_metadata",
            "wp_get_attachment_metadata",
        ] {
            require_unhooked(ctx, hook)?;
        }
        let (mut changed, mut id3) = match meta(ctx, id, "_wp_attachment_metadata")? {
            Some(Value::Array(a)) => (false, a),
            _ => (true, PhpArray::new()),
        };
        for key in ["artist", "album"] {
            let Some(value) = change(key) else {
                continue;
            };
            if value.contains(&b'\\') || !wprs_rest::media_writes::simple_utf8_text(&value) {
                return unsupported("save-attachment ID3 values sanitize_text_field changes");
            }
            changed = true;
            id3.insert(
                Key::from_bytes(key.as_bytes().to_vec()),
                Value::String(value),
            );
        }
        if changed {
            wprs_rest::media_writes::update_attachment_metadata(ctx, id, id3)
                .map_err(|e| e.to_string())?;
        }
    }
    let slug = field(&before, "post_name");
    wprs_rest::media_writes::update_attachment_post(
        ctx, id, &before, title, excerpt, content, parent, slug,
    )
    .map_err(|e| e.to_string())?;
    Ok((200, b"{\"success\":true}".to_vec()))
}

/// wp_ajax_query_attachments().
fn query_attachments(
    ctx: &mut Ctx,
    query: &[(Vec<u8>, Vec<u8>)],
    lists: &[(Vec<u8>, Vec<u8>)],
    headers: &mut Vec<(String, String)>,
) -> Result<Json> {
    if !can(ctx, "upload_files", &[])? {
        return Ok(json!({"success": false}));
    }
    let mut vars = PhpArray::new();
    let mut trash = false;
    for (name, value) in query {
        match name.as_slice() {
            b"order" | b"orderby" | b"posts_per_page" | b"paged" | b"year" | b"monthnum" => {
                vars.insert(Key::from_bytes(name.clone()), Value::String(value.clone()));
            }
            b"post_mime_type" => {
                if !matches!(
                    value.as_slice(),
                    b"image" | b"audio" | b"video" | b"application" | b"text"
                ) {
                    return unsupported(
                        "query-attachments post_mime_type values other than a type",
                    );
                }
                vars.insert(Key::from_bytes(name.clone()), Value::String(value.clone()));
            }
            // Ignored by array_intersect_key() unless it is a listed key;
            // post_status only matters for MEDIA_TRASH (false).
            b"post_status" => trash = value == b"trash",
            b"s" | b"post_parent" | b"author" => {
                vars.insert(Key::from_bytes(name.clone()), Value::String(value.clone()));
            }
            b"post__in" | b"post__not_in" => {
                return unsupported(&format!("scalar query-attachments {}", lossy(name)));
            }
            _ => {}
        }
    }
    let _ = trash;
    let mut status = String::from("inherit");
    if can(ctx, "read_private_posts", &[])? {
        status.push_str(",private");
    }
    vars.insert(
        Key::from_bytes(b"post_type".to_vec()),
        Value::String(b"attachment".to_vec()),
    );
    vars.insert(
        Key::from_bytes(b"post_status".to_vec()),
        Value::String(status.into_bytes()),
    );
    for name in [&b"post__in"[..], &b"post__not_in"[..]] {
        let items: Vec<&Vec<u8>> = lists
            .iter()
            .filter(|(n, _)| n == name)
            .map(|(_, v)| v)
            .collect();
        if items.is_empty() {
            continue;
        }
        let mut list = PhpArray::new();
        for (index, item) in items.into_iter().enumerate() {
            list.insert(Key::Int(index as i64), Value::String(item.clone()));
        }
        vars.insert(Key::from_bytes(name.to_vec()), Value::Array(list));
    }
    // isset( $query['s'] ): wp_allow_query_attachment_by_filename.
    let by_filename = vars.get(&Key::from_bytes(b"s".to_vec())).is_some();
    let mut q = wprs_query::wp_query::WpQuery::new_main(false);
    q.admin = true;
    q.allow_query_attachment_by_filename = by_filename;
    q.query(ctx, vars.clone()).map_err(|e| e.to_string())?;
    let posts = q.posts.clone();
    let mut total = q.found_posts;
    let per_page = q
        .vars
        .get(&Key::from_bytes(b"posts_per_page".to_vec()))
        .map_or(0, Value::to_int);
    if total < 1 {
        // Out of bounds: run the query again without `paged` for the count.
        vars.remove(&Key::from_bytes(b"paged".to_vec()));
        let mut count = wprs_query::wp_query::WpQuery::new_main(false);
        count.admin = true;
        count.allow_query_attachment_by_filename = by_filename;
        count.query(ctx, vars).map_err(|e| e.to_string())?;
        total = count.found_posts;
    }
    let max_pages = if per_page != 0 {
        (total + per_page - 1) / per_page
    } else {
        0
    };
    headers.push(("X-WP-Total".into(), total.to_string()));
    headers.push(("X-WP-TotalPages".into(), max_pages.to_string()));
    let mut data = Vec::new();
    for post in &posts {
        if let Some(item) = prepare_attachment_for_js(ctx, post)? {
            data.push(item);
        }
    }
    Ok(json!({"success": true, "data": data}))
}

fn field(row: &Row, name: &str) -> Vec<u8> {
    row.iter()
        .find(|(n, _)| n == name)
        .and_then(|(_, v)| v.clone())
        .unwrap_or_default()
}

fn text_of(bytes: &[u8]) -> Result<String> {
    String::from_utf8(bytes.to_vec()).map_err(|_| "non-UTF-8 attachment text".into())
}

fn meta(ctx: &mut Ctx, id: i64, key: &str) -> Result<Option<Value>> {
    let p = ctx.table_prefix();
    let rows = ctx
        .query_column(&format!(
            "SELECT meta_value FROM {p}postmeta WHERE post_id = {id} AND meta_key = '{key}' ORDER BY meta_id LIMIT 1"
        ))
        .map_err(|e| e.to_string())?;
    Ok(rows.first().map(|v| wprs_php::storage::decode_stored(v)))
}

fn meta_text(ctx: &mut Ctx, id: i64, key: &str) -> Result<String> {
    Ok(match meta(ctx, id, key)? {
        Some(Value::String(s)) => text_of(&s)?,
        Some(Value::Int(n)) => n.to_string(),
        None => String::new(),
        Some(_) => return unsupported(&format!("structured {key} meta")),
    })
}

fn get(array: &PhpArray, key: &str) -> Option<Value> {
    array
        .get(&Key::from_bytes(key.as_bytes().to_vec()))
        .cloned()
}

fn to_json(value: &Value) -> Result<Json> {
    Ok(match value {
        Value::Null => Json::Null,
        Value::Bool(b) => Json::Bool(*b),
        Value::Int(n) => json!(n),
        Value::Float(f) => json!(f),
        Value::String(s) => Json::String(text_of(s)?),
        Value::Array(a) => {
            let mut map = Map::new();
            for (k, v) in a.iter() {
                let key = match k {
                    Key::Int(n) => n.to_string(),
                    Key::String(s) => text_of(s)?,
                };
                map.insert(key, to_json(v)?);
            }
            Json::Object(map)
        }
        _ => return unsupported("objects in attachment metadata"),
    })
}

/// size_format( $bytes ) with no decimals.
pub(crate) fn size_format(bytes: i64) -> String {
    for (unit, mag) in [
        ("TB", 1i64 << 40),
        ("GB", 1 << 30),
        ("MB", 1 << 20),
        ("KB", 1 << 10),
        ("B", 1),
    ] {
        if bytes >= mag {
            // number_format_i18n( $bytes / $mag, 0 ): rounded half up,
            // with thousands separators.
            let value = (bytes as f64 / mag as f64).round() as i64;
            let digits = value.to_string();
            let mut out = String::new();
            for (i, c) in digits.chars().enumerate() {
                if i > 0 && (digits.len() - i).is_multiple_of(3) {
                    out.push(',');
                }
                out.push(c);
            }
            return format!("{out} {unit}");
        }
    }
    "0 B".into()
}

/// mysql2date( 'F j, Y', $date ).
fn date_formatted(date: &[u8]) -> Result<String> {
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
    let date = text_of(date)?;
    let parsed = chrono::NaiveDateTime::parse_from_str(&date, "%Y-%m-%d %H:%M:%S")
        .map_err(|_| "attachment dates outside MySQL datetimes".to_string())?;
    use chrono::Datelike as _;
    Ok(format!(
        "{} {}, {}",
        MONTHS[parsed.month0() as usize],
        parsed.day(),
        parsed.year()
    ))
}

/// strtotime( $gmt ) * 1000.
fn timestamp_ms(date: &[u8]) -> Result<i64> {
    let date = text_of(date)?;
    let parsed = chrono::NaiveDateTime::parse_from_str(&date, "%Y-%m-%d %H:%M:%S")
        .map_err(|_| "attachment GMT dates outside MySQL datetimes".to_string())?;
    Ok(parsed.and_utc().timestamp() * 1000)
}

/// wp_mime_type_icon( $attachment_id, '.svg' ).
pub(crate) fn mime_type_icon(ctx: &mut Ctx, file: &[u8], mime: &[u8]) -> Result<String> {
    require_unhooked(ctx, "wp_mime_type_icon")?;
    require_unhooked(ctx, "ext2type")?;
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
    // preg_replace( '/^.+?\.([^.]+)$/', '$1', $file ).
    let file = lossy(file);
    let ext = match file.find('.') {
        Some(at) if at > 0 && !file[at + 1..].is_empty() => {
            let rest = &file[at + 1..];
            rest.rsplit('.').next().unwrap_or(rest).to_string()
        }
        _ => file.clone(),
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
    let mime = lossy(mime);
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
        return unsupported("mime type icons with several matches (readdir order)");
    }
    let icon = matched.first().copied().unwrap_or("default");
    let site = lossy(&option_bytes(ctx, "siteurl")?);
    Ok(format!("{site}/wp-includes/images/media/{icon}.svg"))
}

/// get_edit_post_link( $id, 'raw' ) for the core types with post.php.
fn edit_post_link(ctx: &mut Ctx, id: i64, post_type: &[u8]) -> Result<Json> {
    if !matches!(post_type, b"post" | b"page" | b"attachment" | b"wp_block") {
        return unsupported("edit links of other post types");
    }
    if !can(ctx, "edit_post", &[Value::Int(id)])? {
        return Ok(Json::Null);
    }
    require_unhooked(ctx, "get_edit_post_link")?;
    let url = login::admin_url(ctx, &format!("post.php?post={id}&action=edit"), "admin")?;
    Ok(Json::String(lossy(&url)))
}

/// wp_prepare_attachment_for_js( $attachment ).
pub(crate) fn prepare_attachment_for_js(ctx: &mut Ctx, post: &Row) -> Result<Option<Json>> {
    prepare_attachment_for_js_inner(ctx, post, false)
}

/// wp_prepare_attachment_for_js( $attachment ) with
/// `WP_Site_Icon::additional_sizes()` attached to `image_size_names_choose`.
pub(crate) fn prepare_attachment_for_js_site_icon(
    ctx: &mut Ctx,
    post: &Row,
) -> Result<Option<Json>> {
    prepare_attachment_for_js_inner(ctx, post, true)
}

fn prepare_attachment_for_js_inner(
    ctx: &mut Ctx,
    post: &Row,
    site_icon: bool,
) -> Result<Option<Json>> {
    if field(post, "post_type") != b"attachment" {
        return Ok(None);
    }
    let id = Value::String(field(post, "ID")).to_int();
    let raw_meta = meta(ctx, id, "_wp_attachment_metadata")?.unwrap_or(Value::Bool(false));
    let meta_value = Some(wprs_hooks::apply_filters(
        ctx,
        "wp_get_attachment_metadata",
        raw_meta,
        &[Value::Int(id)],
    ));
    let meta_array = match &meta_value {
        Some(Value::Array(a)) if !a.is_empty() => Some(a.clone()),
        None | Some(Value::Array(_)) => None,
        Some(v) if !v.to_bool() => None,
        Some(_) => return unsupported("scalar attachment metadata"),
    };
    let mime = field(post, "post_mime_type");
    let (ty, subtype) = match mime.iter().position(|b| *b == b'/') {
        Some(at) => (text_of(&mime[..at])?, text_of(&mime[at + 1..])?),
        None => (text_of(&mime)?, String::new()),
    };
    let file = meta_text(ctx, id, "_wp_attached_file")?;
    if file.starts_with('/') || file.contains("..") {
        return unsupported("attachments with an absolute attached file");
    }
    let site = lossy(&option_bytes(ctx, "siteurl")?);
    let base = format!("{site}/wp-content/uploads/");
    // wp_get_attachment_url(): the uploads URL of the attached file, else
    // the GUID (get_the_guid).
    let url = if file.is_empty() {
        require_unhooked(ctx, "get_the_guid")?;
        text_of(&field(post, "guid"))?
    } else {
        format!("{base}{file}")
    };
    let base_url = match url.rfind('/') {
        Some(at) => url[..=at].to_string(),
        None => String::new(),
    };
    let filename = file.rsplit('/').next().unwrap_or(&file).to_string();
    let link = wprs_feeds::permalinks::get_attachment_link(ctx, post).map_err(|e| e.to_string())?;
    let author = text_of(&field(post, "post_author"))?;
    let parent = Value::String(field(post, "post_parent")).to_int();
    let mut out = Map::new();
    out.insert("id".into(), json!(id));
    out.insert(
        "title".into(),
        Json::String(text_of(&field(post, "post_title"))?),
    );
    out.insert("filename".into(), Json::String(filename));
    out.insert("url".into(), Json::String(url.clone()));
    out.insert("link".into(), Json::String(lossy(&link)));
    out.insert(
        "alt".into(),
        Json::String(meta_text(ctx, id, "_wp_attachment_image_alt")?),
    );
    out.insert("author".into(), Json::String(author.clone()));
    out.insert(
        "description".into(),
        Json::String(text_of(&field(post, "post_content"))?),
    );
    out.insert(
        "caption".into(),
        Json::String(text_of(&field(post, "post_excerpt"))?),
    );
    out.insert(
        "name".into(),
        Json::String(text_of(&field(post, "post_name"))?),
    );
    out.insert(
        "status".into(),
        Json::String(text_of(&field(post, "post_status"))?),
    );
    out.insert("uploadedTo".into(), json!(parent));
    out.insert(
        "date".into(),
        json!(timestamp_ms(&field(post, "post_date_gmt"))?),
    );
    out.insert(
        "modified".into(),
        json!(timestamp_ms(&field(post, "post_modified_gmt"))?),
    );
    out.insert(
        "menuOrder".into(),
        json!(Value::String(field(post, "menu_order")).to_int()),
    );
    out.insert("mime".into(), Json::String(text_of(&mime)?));
    out.insert("type".into(), Json::String(ty.clone()));
    out.insert("subtype".into(), Json::String(subtype));
    out.insert(
        "icon".into(),
        Json::String(mime_type_icon(ctx, file.as_bytes(), &mime)?),
    );
    out.insert(
        "dateFormatted".into(),
        Json::String(date_formatted(&field(post, "post_date"))?),
    );
    let mut nonces = json!({"update": false, "delete": false, "edit": false});
    // The 'nonces' key sits here in the response array literal.
    out.insert("nonces".into(), Json::Null);
    out.insert("editLink".into(), Json::Bool(false));
    out.insert("meta".into(), Json::Bool(false));
    // The author.
    let p = ctx.table_prefix();
    let author_id = Value::String(author.into_bytes()).to_int();
    let rows = ctx
        .query_column(&format!(
            "SELECT display_name FROM {p}users WHERE ID = {author_id}"
        ))
        .map_err(|e| e.to_string())?;
    match rows.first() {
        Some(display) => {
            let mut name = text_of(display)?;
            if name.is_empty() {
                name = meta_user_nickname(ctx, author_id)?;
            }
            if name.contains('&') {
                return unsupported("author names with entities (html_entity_decode)");
            }
            out.insert("authorName".into(), Json::String(name));
            out.insert(
                "authorLink".into(),
                Json::String(edit_user_link(ctx, author_id)?),
            );
        }
        None => {
            out.insert("authorName".into(), Json::String("(no author)".into()));
        }
    }
    if parent != 0 {
        let rows = ctx
            .query_rows(&format!(
                "SELECT post_title, post_type FROM {p}posts WHERE ID = {parent}"
            ))
            .map_err(|e| e.to_string())?;
        if let Some(row) = rows.first()
            && can(ctx, "read_post", &[Value::Int(parent)])?
        {
            let title = text_of(&field(row, "post_title"))?;
            out.insert(
                "uploadedToTitle".into(),
                Json::String(if title.is_empty() {
                    "(no title)".into()
                } else {
                    title
                }),
            );
            let link = edit_post_link(ctx, parent, &field(row, "post_type"))?;
            out.insert("uploadedToLink".into(), link);
        }
    }
    // The file size.
    let filesize = meta_array
        .as_ref()
        .and_then(|m| get(m, "filesize"))
        .map(|v| v.to_int())
        .filter(|n| *n > 0);
    let bytes = match filesize {
        Some(n) => Some(n),
        None => match ctx.uploads_basedir() {
            Some(dir) if !file.is_empty() => std::fs::metadata(dir.join(&file))
                .ok()
                .map(|m| m.len() as i64),
            _ => None,
        },
    };
    if let Some(bytes) = bytes.filter(|b| *b != 0) {
        out.insert("filesizeInBytes".into(), json!(bytes));
        out.insert(
            "filesizeHumanReadable".into(),
            Json::String(size_format(bytes)),
        );
    }
    out.insert(
        "context".into(),
        Json::String(meta_text(ctx, id, "_wp_attachment_context")?),
    );
    if can(ctx, "edit_post", &[Value::Int(id)])? {
        nonces["update"] = Json::String(nonce(ctx, &format!("update-post_{id}"))?);
        nonces["edit"] = Json::String(nonce(ctx, &format!("image_editor-{id}"))?);
        out.insert("editLink".into(), edit_post_link(ctx, id, b"attachment")?);
    }
    if can(ctx, "delete_post", &[Value::Int(id)])? {
        nonces["delete"] = Json::String(nonce(ctx, &format!("delete-post_{id}"))?);
    }
    out.insert("nonces".into(), nonces);
    if let Some(meta) = &meta_array {
        let sizes_meta = match get(meta, "sizes") {
            Some(Value::Array(s)) => s,
            _ => PhpArray::new(),
        };
        if ty == "image" || !sizes_meta.is_empty() {
            for hook in ["image_downsize", "editor_max_image_size"] {
                require_unhooked(ctx, hook)?;
            }
            let mut sizes = Map::new();
            let chosen_owned: Vec<String> = if site_icon {
                vec![
                    "site_icon-270".into(),
                    "site_icon-192".into(),
                    "site_icon-180".into(),
                    "site_icon-64".into(),
                    "site_icon-32".into(),
                ]
            } else {
                let mut defaults = PhpArray::new();
                defaults.insert(
                    Key::from_bytes(b"thumbnail".to_vec()),
                    Value::String(b"Thumbnail".to_vec()),
                );
                defaults.insert(
                    Key::from_bytes(b"medium".to_vec()),
                    Value::String(b"Medium".to_vec()),
                );
                defaults.insert(
                    Key::from_bytes(b"large".to_vec()),
                    Value::String(b"Large".to_vec()),
                );
                defaults.insert(
                    Key::from_bytes(b"full".to_vec()),
                    Value::String(b"Full Size".to_vec()),
                );
                let filtered = wprs_hooks::apply_filters(
                    ctx,
                    "image_size_names_choose",
                    Value::Array(defaults),
                    &[],
                );
                match filtered {
                    Value::Array(arr) => arr
                        .iter()
                        .filter_map(|(k, _)| {
                            let name = match k {
                                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                                Key::Int(n) => n.to_string(),
                            };
                            if name == "full" { None } else { Some(name) }
                        })
                        .collect(),
                    _ => Vec::new(),
                }
            };
            for size_str in &chosen_owned {
                let size = size_str.as_str();
                let Some(Value::Array(size_meta)) = get(&sizes_meta, size) else {
                    continue;
                };
                let (w, h) = (
                    get(&size_meta, "width").map_or(0, |v| v.to_int()),
                    get(&size_meta, "height").map_or(0, |v| v.to_int()),
                );
                // image_constrain_size_for_editor( ..., 'edit' ): no
                // $content_width in wp-admin; custom sizes are unconstrained.
                let (width, height) = if matches!(size, "thumbnail" | "medium" | "large") {
                    let max_w = option(ctx, &format!("{size}_size_w"))?.to_int();
                    let max_h = option(ctx, &format!("{size}_size_h"))?.to_int();
                    wprs_media::editor::constrain_dimensions(w, h, max_w, max_h)
                } else {
                    (w, h)
                };
                let file = match get(&size_meta, "file") {
                    Some(Value::String(f)) => text_of(&f)?,
                    _ => return unsupported("sub-sizes without a file name"),
                };
                sizes.insert(
                    size.into(),
                    json!({
                        "height": height,
                        "width": width,
                        "url": format!("{base_url}{file}"),
                        "orientation": if height > width { "portrait" } else { "landscape" },
                    }),
                );
            }
            if ty == "image" {
                if let Some(original) = get(meta, "original_image").filter(|v| v.to_bool()) {
                    // wp_get_original_image_url() / _path(): path_join( dirname(), name ).
                    for hook in ["wp_get_original_image_url", "wp_get_original_image_path"] {
                        require_unhooked(ctx, hook)?;
                    }
                    let name = match &original {
                        Value::String(s) if !s.contains(&b'/') => text_of(s)?,
                        _ => {
                            return unsupported(
                                "original images outside the attachment's directory",
                            );
                        }
                    };
                    out.insert(
                        "originalImageURL".into(),
                        Json::String(format!("{base_url}{name}")),
                    );
                    out.insert("originalImageName".into(), Json::String(name));
                }
                let mut full = Map::new();
                full.insert("url".into(), Json::String(url.clone()));
                if let (Some(h), Some(w)) = (get(meta, "height"), get(meta, "width")) {
                    let (hj, wj) = (to_json(&h)?, to_json(&w)?);
                    full.insert("height".into(), hj);
                    full.insert("width".into(), wj);
                    full.insert(
                        "orientation".into(),
                        Json::String(
                            if h.to_int() > w.to_int() {
                                "portrait"
                            } else {
                                "landscape"
                            }
                            .into(),
                        ),
                    );
                }
                for (k, v) in &full {
                    out.insert(k.clone(), v.clone());
                }
                sizes.insert("full".into(), Json::Object(full));
            } else if get(&sizes_meta, "full").is_some() {
                return unsupported("PDF full-size previews in the media modal");
            }
            out.insert("sizes".into(), Json::Object(sizes));
        }
    }
    if let Some(meta) = meta_array.as_ref().filter(|_| ty == "video") {
        for key in ["width", "height"] {
            if let Some(v) = get(meta, key) {
                out.insert(key.into(), json!(v.to_int()));
            }
        }
    }
    if let Some(meta) = meta_array
        .as_ref()
        .filter(|_| ty == "audio" || ty == "video")
    {
        if let Some(length) = get(meta, "length_formatted") {
            out.insert("fileLength".into(), to_json(&length)?);
            out.insert(
                "fileLengthHumanReadable".into(),
                match &length {
                    Value::String(s) => match human_readable_duration(s) {
                        Some(h) => Json::String(h),
                        None => Json::Bool(false),
                    },
                    _ => Json::Bool(false),
                },
            );
        }
        // wp_get_attachment_id3_keys( $attachment, 'js' ).
        require_unhooked(ctx, "wp_get_attachment_id3_keys")?;
        let mut id3 = Map::new();
        for key in ["artist", "album", "bitrate", "bitrate_mode"] {
            let value = match get(meta, key) {
                Some(v) if v.to_bool() => to_json(&v)?,
                _ => Json::Bool(false),
            };
            id3.insert(key.into(), value);
        }
        out.insert("meta".into(), Json::Object(id3));
        let thumbnail = meta_value_int(ctx, id, "_thumbnail_id")?;
        if thumbnail != 0 {
            // get_post_thumbnail_id() through post_thumbnail_id.
            require_unhooked(ctx, "post_thumbnail_id")?;
            for (key, size) in [("image", b"full".as_slice()), ("thumb", b"thumbnail")] {
                if let Some((src, width, height)) =
                    wprs_theme::attachment::wp_get_attachment_image_src(ctx, thumbnail, size)
                        .map_err(|e| e.to_string())?
                {
                    out.insert(
                        key.into(),
                        json!({"src": lossy(&src), "width": width, "height": height}),
                    );
                }
            }
        } else {
            let src = mime_type_icon(ctx, file.as_bytes(), &mime)?;
            let icon = json!({"src": src, "width": 48, "height": 64});
            out.insert("image".into(), icon.clone());
            out.insert("thumb".into(), icon);
        }
    }
    // get_compat_media_markup(): no attachment taxonomies or fields.
    for hook in [
        "get_media_item_args",
        "attachment_fields_to_edit",
        "media_meta",
    ] {
        require_unhooked(ctx, hook)?;
    }
    if !wprs_model::registry::TAXONOMIES
        .iter()
        .all(|t| !t.object_type.iter().any(|o| o.starts_with("attachment")))
    {
        return unsupported("attachment taxonomies");
    }
    out.insert("compat".into(), json!({"item": "", "meta": ""}));
    let states = media_states(ctx, id)?;
    if !states.is_empty() {
        out.insert("mediaStates".into(), Json::String(states.join(", ")));
    }
    if ctx
        .hooks()
        .has("wp_prepare_attachment_for_js", None, None)
        .to_bool()
    {
        let mut resp_arr = PhpArray::new();
        for (k, v) in &out {
            resp_arr.insert(Key::from_bytes(k.as_bytes().to_vec()), json_to_value(v));
        }
        let meta_arg = meta_array.map(Value::Array).unwrap_or(Value::Bool(false));
        let filtered = wprs_hooks::apply_filters(
            ctx,
            "wp_prepare_attachment_for_js",
            Value::Array(resp_arr),
            &[Value::Int(id), meta_arg],
        );
        if let Value::Array(arr) = filtered {
            return Ok(Some(to_json(&Value::Array(arr))?));
        }
    }
    Ok(Some(Json::Object(out)))
}

fn json_to_value(j: &Json) -> Value {
    match j {
        Json::Null => Value::Null,
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(n) => {
            if let Some(i) = n.as_i64() {
                Value::Int(i)
            } else if let Some(f) = n.as_f64() {
                Value::Float(f)
            } else {
                Value::Int(0)
            }
        }
        Json::String(s) => Value::String(s.as_bytes().to_vec()),
        Json::Array(items) => {
            let mut a = PhpArray::new();
            for (i, item) in items.iter().enumerate() {
                a.insert(Key::Int(i as i64), json_to_value(item));
            }
            Value::Array(a)
        }
        Json::Object(map) => {
            let mut a = PhpArray::new();
            for (k, v) in map {
                a.insert(Key::from_bytes(k.as_bytes().to_vec()), json_to_value(v));
            }
            Value::Array(a)
        }
    }
}

/// get_media_states( $post ) for a block theme (no custom header or
/// background support).
pub(crate) fn media_states(ctx: &mut Ctx, id: i64) -> Result<Vec<&'static str>> {
    require_unhooked(ctx, "display_media_states")?;
    let mut states = Vec::new();
    if option(ctx, "site_icon")?.to_int() == id {
        states.push("Site Icon");
    }
    let stylesheet = lossy(&option_bytes(ctx, "stylesheet")?);
    if let Value::Array(mods) = option(ctx, &format!("theme_mods_{stylesheet}"))?
        && get(&mods, "custom_logo").is_some_and(|v| v.to_int() == id)
    {
        states.push("Logo");
    }
    Ok(states)
}

/// The `nickname` user meta.
fn meta_user_nickname(ctx: &mut Ctx, user_id: i64) -> Result<String> {
    let p = ctx.table_prefix();
    let rows = ctx
        .query_column(&format!(
            "SELECT meta_value FROM {p}usermeta WHERE user_id = {user_id} AND meta_key = 'nickname' ORDER BY umeta_id LIMIT 1"
        ))
        .map_err(|e| e.to_string())?;
    rows.first().map_or(Ok(String::new()), |n| text_of(n))
}

/// get_edit_user_link( $user_id ).
pub(crate) fn edit_user_link(ctx: &mut Ctx, user_id: i64) -> Result<String> {
    if user_id == 0 || !can(ctx, "edit_user", &[Value::Int(user_id)])? {
        return Ok(String::new());
    }
    require_unhooked(ctx, "get_edit_user_link")?;
    if u64::try_from(user_id).ok() == Some(ctx.current_user) {
        require_unhooked(ctx, "edit_profile_url")?;
        return Ok(lossy(&login::admin_url(ctx, "profile.php", "admin")?));
    }
    let url = login::admin_url(ctx, "user-edit.php", "admin")?;
    let url = login::add_query_arg(ctx, &[("user_id", Value::Int(user_id))], &url)?;
    Ok(lossy(&url))
}

/// get_post_thumbnail_id(): the integer `_thumbnail_id` meta, 0 when unset.
fn meta_value_int(ctx: &mut Ctx, id: i64, key: &str) -> Result<i64> {
    Ok(match meta(ctx, id, key)? {
        Some(v) => v.to_int(),
        None => 0,
    })
}

pub(crate) use wprs_php::functions_php::human_readable_duration;
