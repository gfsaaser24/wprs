//! Core utility Ajax actions of wp-admin/includes/ajax-actions.php:
//! - POST: `date_format`, `time_format`, `wp-remove-post-lock`,
//!   `destroy-sessions`, `get-permalink`
//! - GET: `ajax-tag-search`, `autocomplete-user`, `wp-compression-test`
use super::options::{Request, unslash};
use super::page::{esc_attr, esc_html, lossy, wp_json_encode};
use super::terms::{ajax_die, ajax_nonce_ok, ajax_prelude, ajax_response};
use super::{Result, require_unhooked, unsupported};
use crate::{Ctx, login};
use chrono::DateTime;
use wprs_auth::cookie::SessionStore as _;
use wprs_feeds::Response;
use wprs_model::meta::{self, MetaType};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::QueryContext as _;

const POST_ACTIONS: [&str; 13] = [
    "date_format",
    "time_format",
    "wp-remove-post-lock",
    "destroy-sessions",
    "get-permalink",
    "dismiss-wp-pointer",
    "save-user-color-scheme",
    "save-wporg-username",
    "get-tagcloud",
    "delete-link",
    "send-password-reset",
    "generate-password",
    "toggle-auto-updates",
];

const GET_ACTIONS: [&str; 4] = [
    "ajax-tag-search",
    "autocomplete-user",
    "wp-compression-test",
    "logged-in",
];

/// `$_POST['action']` when it names one of these core POST actions.
fn posted_action(ctx: &Ctx) -> Option<&'static str> {
    if ctx.method != "POST" {
        return None;
    }
    let post = wprs_php::functions::parse_str_arrays(&ctx.rest_body.0);
    match post.get(&Key::String(b"action".to_vec())) {
        Some(Value::String(a)) => POST_ACTIONS.iter().copied().find(|n| n.as_bytes() == a),
        _ => None,
    }
}

/// `$_GET['action']` when it names one of these core GET actions.
fn query_action(ctx: &Ctx, query: &str) -> Option<&'static str> {
    if ctx.method != "GET" {
        return None;
    }
    let get = wprs_php::functions::parse_str_arrays(query.as_bytes());
    match get.get(&Key::String(b"action".to_vec())) {
        Some(Value::String(a)) => GET_ACTIONS.iter().copied().find(|n| n.as_bytes() == a),
        _ => None,
    }
}

/// admin-ajax.php for these utility actions; `None` leaves the request to the
/// other handlers.
pub(crate) fn serve(ctx: &mut Ctx, query: &str) -> Result<Option<Response>> {
    if let Some(action) = query_action(ctx, query) {
        let get = wprs_php::functions::parse_str_arrays(query.as_bytes());
        let request = Request {
            get,
            post: PhpArray::new(),
        };
        ajax_prelude(ctx, action)?;
        let response = match action {
            "ajax-tag-search" => ajax_tag_search(ctx, &request)?,
            "autocomplete-user" => autocomplete_user(ctx)?,
            "wp-compression-test" => wp_compression_test(ctx, &request)?,
            "logged-in" => ajax_die(ctx, 200, "1")?,
            _ => unreachable!(),
        };
        return Ok(Some(response));
    }
    let Some(action) = posted_action(ctx) else {
        return Ok(None);
    };
    if !ctx.rest_body.1.as_ref().is_some_and(|v| {
        v.split(|b| *b == b';').next().is_some_and(|v| {
            v.trim_ascii()
                .eq_ignore_ascii_case(b"application/x-www-form-urlencoded")
        })
    }) {
        return unsupported("admin-ajax.php bodies outside form encoding");
    }
    let get = wprs_php::functions::parse_str_arrays(query.as_bytes());
    let post =
        crate::login::add_magic_quotes(wprs_php::functions::parse_str_arrays(&ctx.rest_body.0));
    let request = Request { get, post };
    ajax_prelude(ctx, action)?;
    let response = match action {
        "date_format" => format_date_or_time(ctx, &request, "date_format")?,
        "time_format" => format_date_or_time(ctx, &request, "time_format")?,
        "wp-remove-post-lock" => remove_post_lock(ctx, &request)?,
        "destroy-sessions" => destroy_sessions(ctx, &request)?,
        "get-permalink" => get_permalink(ctx, &request)?,
        "dismiss-wp-pointer" => dismiss_wp_pointer(ctx, &request)?,
        "save-user-color-scheme" => save_user_color_scheme(ctx, &request)?,
        "save-wporg-username" => save_wporg_username(ctx, &request)?,
        "get-tagcloud" => get_tagcloud(ctx, &request)?,
        "delete-link" => delete_link_ajax(ctx, &request)?,
        "send-password-reset" => send_password_reset_ajax(ctx, &request)?,
        "generate-password" => generate_password_ajax(ctx)?,
        "toggle-auto-updates" => toggle_auto_updates_ajax(ctx, &request)?,
        _ => unreachable!(),
    };
    Ok(Some(response))
}

fn posted<'a>(request: &'a Request, name: &str) -> Option<&'a Value> {
    request.post.get(&Key::String(name.as_bytes().to_vec()))
}

fn query_val<'a>(request: &'a Request, name: &str) -> Option<&'a Value> {
    request.get.get(&Key::String(name.as_bytes().to_vec()))
}

fn posted_text(request: &Request, name: &str) -> Result<Option<Vec<u8>>> {
    match posted(request, name) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => unsupported(&format!("array {name} field in admin-ajax.php")),
    }
}

fn query_text(request: &Request, name: &str) -> Result<Option<Vec<u8>>> {
    match query_val(request, name) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => unsupported(&format!("array {name} query param in admin-ajax.php")),
    }
}

fn can(ctx: &mut Ctx, cap: &str, args: &[Value]) -> Result<bool> {
    wprs_auth::capabilities::current_user_can(ctx, cap.as_bytes(), args).map_err(|e| e.to_string())
}

fn json(ctx: &mut Ctx, body: &[u8]) -> Result<Response> {
    require_unhooked(ctx, "wp_send_json")?;
    ajax_response(ctx, 200, "application/json", body.to_vec())
}

/// wp_ajax_generate_password() and wp_ajax_nopriv_generate_password().
pub(crate) fn generate_password_ajax(ctx: &mut Ctx) -> Result<Response> {
    let pw = wprs_auth::pluggable::generate_password_special(24).map_err(|e| e.to_string())?;
    let body = wp_json_encode(&serde_json::json!({ "success": true, "data": pw }));
    json(ctx, body.as_bytes())
}

/// wp_ajax_date_format() and wp_ajax_time_format().
fn format_date_or_time(ctx: &mut Ctx, request: &Request, option: &str) -> Result<Response> {
    require_unhooked(ctx, &format!("sanitize_option_{option}"))?;
    let raw = posted_text(request, "date")?.unwrap_or_default();
    let unslashed = unslash(&raw);
    let sanitized = wprs_formatting::sanitize_option(ctx, option, Value::String(unslashed))
        .map_err(|e| match e {
            wprs_formatting::SanitizeError::Unsupported(part) => {
                format!("wp-admin behavior is not implemented: sanitize_option {part}")
            }
            wprs_formatting::SanitizeError::Context(error) => error.to_string(),
        })?;
    let format = match sanitized {
        Value::String(s) => lossy(&s),
        _ => String::new(),
    };
    if format.is_empty() {
        return ajax_die(ctx, 200, "");
    }
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    let formatted = super::general::date_i18n(ctx, &format, now, false)?;
    ajax_die(ctx, 200, &formatted)
}

/// wp_ajax_wp_remove_post_lock().
fn remove_post_lock(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    let post_id_val = posted_text(request, "post_ID")?;
    let active_lock_val = posted_text(request, "active_post_lock")?;
    let is_empty = |v: &Option<Vec<u8>>| v.as_deref().is_none_or(|b| b.is_empty() || b == b"0");
    if is_empty(&post_id_val) || is_empty(&active_lock_val) {
        return ajax_die(ctx, 200, "0");
    }
    let post_id = Value::String(post_id_val.unwrap_or_default()).to_int();
    let p = ctx.table_prefix();
    let exists = ctx
        .query_rows(&format!(
            "SELECT ID FROM {p}posts WHERE ID = {post_id} LIMIT 1"
        ))
        .map_err(|e| e.to_string())?;
    if exists.is_empty() {
        return ajax_die(ctx, 200, "0");
    }
    if !ajax_nonce_ok(ctx, request, &format!("update-post_{post_id}"), "")? {
        return ajax_die(ctx, 403, "-1");
    }
    if !can(ctx, "edit_post", &[Value::Int(post_id)])? {
        return ajax_die(ctx, 200, "-1");
    }
    let active_lock_bytes = active_lock_val.unwrap_or_default();
    let active_lock: Vec<u64> = active_lock_bytes
        .split(|&b| b == b':')
        .map(|part| Value::String(part.to_vec()).to_int().unsigned_abs())
        .collect();
    if active_lock.get(1).copied() != Some(ctx.current_user) {
        return ajax_die(ctx, 200, "0");
    }
    for hook in [
        "wp_check_post_lock_window",
        "update_post_metadata",
        "update_post_meta",
        "updated_post_meta",
        "sanitize_post_meta__edit_lock",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    let new_lock = format!("{}:{}", now - 150 + 5, active_lock[1]);
    let prev_lock = active_lock
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(":");
    ctx.query_rows(&format!(
        "UPDATE {p}postmeta SET meta_value = '{new_lock}' WHERE post_id = {post_id} AND meta_key = '_edit_lock' AND meta_value = '{prev_lock}'"
    ))
    .map_err(|e| e.to_string())?;
    ajax_die(ctx, 200, "1")
}

/// wp_ajax_destroy_sessions().
fn destroy_sessions(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    require_unhooked(ctx, "session_token_manager")?;
    let user_id = posted_text(request, "user_id")?.map_or(0, |b| Value::String(b).to_int());
    let nonce = posted_text(request, "nonce")?.unwrap_or_default();
    let p = ctx.table_prefix();
    let user_row = if user_id > 0 {
        ctx.query_rows(&format!(
            "SELECT ID, display_name FROM {p}users WHERE ID = {user_id} LIMIT 1"
        ))
        .map_err(|e| e.to_string())?
        .into_iter()
        .next()
    } else {
        None
    };
    let valid_user = match user_row {
        Some(row) => {
            let can_edit = can(ctx, "edit_user", &[Value::Int(user_id)])?;
            let nonce_ok = can_edit
                && super::media_ajax::verify_nonce(ctx, &nonce, &format!("update-user_{user_id}"))?;
            if nonce_ok {
                let display_name = row
                    .iter()
                    .find(|(c, _)| c == "display_name")
                    .and_then(|(_, v)| v.clone())
                    .unwrap_or_default();
                Some(display_name)
            } else {
                None
            }
        }
        None => None,
    };
    let Some(display_name) = valid_user else {
        let reply = serde_json::json!({
            "success": false,
            "data": {
                "message": "Could not log out user sessions. Please try again."
            }
        });
        return json(ctx, wp_json_encode(&reply).as_bytes());
    };
    for hook in [
        "update_user_metadata",
        "add_user_metadata",
        "delete_user_metadata",
        "update_user_meta",
        "updated_user_meta",
        "delete_user_meta",
        "deleted_user_meta",
        "sanitize_user_meta_session_tokens",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let uid = user_id as u64;
    let message = if ctx.current_user == uid {
        // WP_Session_Tokens::destroy_others( wp_get_session_token() ).
        let siteurl = super::page::option_bytes(ctx, "siteurl")?;
        let names = wprs_auth::cookie::CookieNames::new(&siteurl);
        let logged_in = ctx
            .cookies
            .iter()
            .find(|(n, _)| n == names.logged_in.as_bytes())
            .map(|(_, v)| v.as_slice());
        let token = wprs_auth::cookie::session_token(logged_in);
        let verifier = wprs_auth::cookie::sha256_hex(&token);
        let existing = match ctx.session_tokens(uid).map_err(|e| e.to_string())? {
            Value::Array(s) => s,
            _ => PhpArray::new(),
        };
        let now = wprs_auth::cookie::AuthContext::now(ctx);
        let keep = existing
            .get(&Key::String(verifier.as_bytes().to_vec()))
            .and_then(|old| match old {
                Value::Int(exp) if *exp >= now => {
                    let mut fields = PhpArray::new();
                    fields.insert(Key::String(b"expiration".to_vec()), Value::Int(*exp));
                    Some(Value::Array(fields))
                }
                Value::Array(fields)
                    if fields
                        .get(&Key::String(b"expiration".to_vec()))
                        .is_some_and(|v| v.to_int() >= now) =>
                {
                    Some(Value::Array(fields.clone()))
                }
                _ => None,
            });
        if let Some(session) = keep {
            let mut only = PhpArray::new();
            only.insert(Key::String(verifier.into_bytes()), session);
            meta::update(
                ctx,
                MetaType::User,
                uid,
                b"session_tokens",
                Value::Array(only),
            )
            .map_err(|e| e.to_string())?;
        } else {
            meta::delete(ctx, MetaType::User, uid, b"session_tokens").map_err(|e| e.to_string())?;
        }
        "You are now logged out everywhere else.".to_string()
    } else {
        // WP_Session_Tokens::destroy_all().
        meta::delete(ctx, MetaType::User, uid, b"session_tokens").map_err(|e| e.to_string())?;
        format!("{} has been logged out.", lossy(&display_name))
    };
    let reply = serde_json::json!({
        "success": true,
        "data": {
            "message": message
        }
    });
    json(ctx, wp_json_encode(&reply).as_bytes())
}

/// wp_ajax_autocomplete_user(): single-site always dies with -1.
fn autocomplete_user(ctx: &mut Ctx) -> Result<Response> {
    ajax_die(ctx, 200, "-1")
}

/// Built-in taxonomy `assign_terms` capability.
fn taxonomy_assign_cap(tax: &str) -> Option<&'static str> {
    match tax {
        "category" | "post_format" | "wp_pattern_category" => Some("edit_posts"),
        "post_tag" => Some("assign_post_tags"),
        "nav_menu" | "wp_theme" | "wp_template_part_area" => Some("edit_theme_options"),
        "link_category" => Some("manage_links"),
        _ => None,
    }
}

/// wpdb::esc_like() followed by SQL single-quote escaping.
fn sql_like(text: &[u8]) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for &b in text {
        match b {
            b'\\' => out.push_str("\\\\\\\\"),
            b'%' => out.push_str("\\\\%"),
            b'_' => out.push_str("\\\\_"),
            b'\'' => out.push_str("\\'"),
            0 => out.push_str("\\0"),
            _ => out.push(b as char),
        }
    }
    out
}

/// PHP trim()'s default whitespace bytes.
fn php_trim(value: &[u8]) -> &[u8] {
    let ws = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0B);
    let start = value.iter().position(|b| !ws(b)).unwrap_or(value.len());
    let end = value.iter().rposition(|b| !ws(b)).map_or(start, |e| e + 1);
    &value[start..end]
}

/// wp_ajax_ajax_tag_search().
fn ajax_tag_search(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    let Some(tax_raw) = query_text(request, "tax")? else {
        return ajax_die(ctx, 200, "0");
    };
    let taxonomy = super::ajax::sanitize_key(ctx, &Value::String(tax_raw))?;
    let Some(assign_cap) = taxonomy_assign_cap(&taxonomy) else {
        return ajax_die(ctx, 200, "0");
    };
    if !can(ctx, assign_cap, &[])? {
        return ajax_die(ctx, 200, "-1");
    }
    let q = query_text(request, "q")?.unwrap_or_default();
    let tail = match q.iter().rposition(|&b| b == b',') {
        Some(pos) => &q[pos + 1..],
        None => &q,
    };
    let search = php_trim(tail);
    for hook in ["term_search_min_chars", "ajax_term_search_results"] {
        require_unhooked(ctx, hook)?;
    }
    if search.len() < 2 {
        return ajax_die(ctx, 200, "");
    }
    let number =
        query_text(request, "number")?.map_or(0, |b| Value::String(b).to_int().unsigned_abs());
    let p = ctx.table_prefix();
    let like = sql_like(search);
    let limit = if number > 0 {
        format!(" LIMIT {number}")
    } else {
        String::new()
    };
    let rows = ctx
        .query_rows(&format!(
            "SELECT t.name FROM {p}terms AS t INNER JOIN {p}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE tt.taxonomy = '{taxonomy}' AND t.name LIKE '%{like}%' ORDER BY t.name ASC{limit}"
        ))
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        if i > 0 {
            out.push(b'\n');
        }
        if let Some((_, Some(name))) = row.iter().find(|(c, _)| c == "name") {
            out.extend_from_slice(name);
        }
    }
    ajax_response(ctx, 200, "text/html", out)
}

/// wp_ajax_get_permalink().
fn get_permalink(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    if !ajax_nonce_ok(ctx, request, "getpermalink", "getpermalinknonce")? {
        return ajax_die(ctx, 403, "-1");
    }
    let post_id = posted_text(request, "post_id")?.map_or(0, |b| Value::String(b).to_int());
    if post_id == 0 {
        return ajax_die(ctx, 200, "");
    }
    if !can(ctx, "edit_post", &[Value::Int(post_id)])? {
        return ajax_die(ctx, 200, "-1");
    }
    require_unhooked(ctx, "preview_post_link")?;
    let p = ctx.table_prefix();
    let Some(post) = ctx
        .query_rows(&format!(
            "SELECT * FROM {p}posts WHERE ID = {post_id} LIMIT 1"
        ))
        .map_err(|e| e.to_string())?
        .into_iter()
        .next()
    else {
        return ajax_die(ctx, 200, "");
    };
    let post_type = post
        .iter()
        .find(|(c, _)| c == "post_type")
        .and_then(|(_, v)| v.as_deref())
        .unwrap_or_default();
    if !matches!(post_type, b"post" | b"page" | b"attachment") {
        return ajax_die(ctx, 200, "");
    }
    let link = wprs_feeds::content::get_permalink(ctx, &post).map_err(|e| e.to_string())?;
    let preview =
        login::add_query_arg(ctx, &[("preview", Value::String(b"true".to_vec()))], &link)?;
    ajax_die(ctx, 200, &lossy(&preview))
}

const COMPRESSION_TEST_STR: &str = "\"wpCompressionTest Lorem ipsum dolor sit amet consectetuer mollis sapien urna ut a. Eu nonummy condimentum fringilla tempor pretium platea vel nibh netus Maecenas. Hac molestie amet justo quis pellentesque est ultrices interdum nibh Morbi. Cras mattis pretium Phasellus ante ipsum ipsum ut sociis Suspendisse Lorem. Ante et non molestie. Porta urna Vestibulum egestas id congue nibh eu risus gravida sit. Ac augue auctor Ut et non a elit massa id sodales. Elit eu Nulla at nibh adipiscing mattis lacus mauris at tempus. Netus nibh quis suscipit nec feugiat eget sed lorem et urna. Pellentesque lacus at ut massa consectetuer ligula ut auctor semper Pellentesque. Ut metus massa nibh quam Curabitur molestie nec mauris congue. Volutpat molestie elit justo facilisis neque ac risus Ut nascetur tristique. Vitae sit lorem tellus et quis Phasellus lacus tincidunt nunc Fusce. Pharetra wisi Suspendisse mus sagittis libero lacinia Integer consequat ac Phasellus. Et urna ac cursus tortor aliquam Aliquam amet tellus volutpat Vestibulum. Justo interdum condimentum In augue congue tellus sollicitudin Quisque quis nibh.\"";

/// wp_ajax_wp_compression_test().
fn wp_compression_test(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    if !can(ctx, "manage_options", &[])? {
        return ajax_die(ctx, 200, "-1");
    }
    let Some(test) = query_text(request, "test")? else {
        return ajax_die(ctx, 200, "0");
    };
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    let last_modified = DateTime::from_timestamp(now, 0)
        .ok_or("timestamp out of range")?
        .format("%a, %d %b %Y %H:%M:%S GMT")
        .to_string();
    let js_headers =
        |ctx: &mut Ctx, status: u16, body: Vec<u8>, after_nocache: bool| -> Result<Response> {
            let mut resp = ajax_response(ctx, status, "text/html", body)?;
            resp.headers.retain(|(k, _)| {
                !k.eq_ignore_ascii_case("Content-Type")
                    && !k.eq_ignore_ascii_case("Expires")
                    && (after_nocache || !k.eq_ignore_ascii_case("Cache-Control"))
            });
            resp.headers
                .push(("Expires".into(), "Wed, 11 Jan 1984 05:00:00 GMT".into()));
            if !after_nocache {
                resp.headers
                    .push(("Last-Modified".into(), last_modified.clone()));
                resp.headers.push((
                    "Cache-Control".into(),
                    "no-cache, must-revalidate, max-age=0".into(),
                ));
            }
            resp.headers.push((
                "Content-Type".into(),
                "application/javascript; charset=UTF-8".into(),
            ));
            Ok(resp)
        };
    match test.as_slice() {
        b"1" => js_headers(ctx, 200, COMPRESSION_TEST_STR.as_bytes().to_vec(), false),
        b"2" => {
            let Some(accept) = ctx.http_accept_encoding.as_deref() else {
                return js_headers(ctx, 200, b"-1".to_vec(), true);
            };
            let accept_lower = String::from_utf8_lossy(accept).to_ascii_lowercase();
            let force_gzip = ctx
                .wp_constants
                .get("ENFORCE_GZIP")
                .is_some_and(crate::config::Constant::to_bool);
            if accept_lower.contains("gzip") || (!force_gzip && accept_lower.contains("deflate")) {
                return unsupported("wp-compression-test test=2 compressed output");
            }
            js_headers(ctx, 200, b"-1".to_vec(), true)
        }
        b"no" | b"yes" => {
            // wp_die() / _ajax_wp_die_handler() does not overwrite Content-Type,
            // while wp_die() (via nocache_headers()) restores Cache-Control and
            // removes Last-Modified when exiting with a non-empty message.
            if !ajax_nonce_ok(ctx, request, "update_can_compress_scripts", "")? {
                return js_headers(ctx, 403, b"-1".to_vec(), true);
            }
            let val = if test == b"yes" { 1 } else { 0 };
            wprs_options::update(
                ctx,
                "can_compress_scripts",
                Value::Int(val),
                &Value::Bool(true),
            )
            .map_err(|e| e.to_string())?;
            js_headers(ctx, 200, b"0".to_vec(), true)
        }
        _ => js_headers(ctx, 200, b"0".to_vec(), true),
    }
}

/// wp_ajax_dismiss_wp_pointer().
fn dismiss_wp_pointer(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    let Some(pointer) = posted_text(request, "pointer")? else {
        return ajax_die(ctx, 200, "0");
    };
    let sanitized = super::ajax::sanitize_key(ctx, &Value::String(pointer.clone()))?;
    if sanitized.as_bytes() != pointer.as_slice() {
        return ajax_die(ctx, 200, "0");
    }
    let uid = ctx.current_user;
    let existing = match super::page::user_meta(ctx, uid, "dismissed_wp_pointers")? {
        Some(Value::String(s)) => s,
        _ => Vec::new(),
    };
    let mut dismissed: Vec<Vec<u8>> = existing
        .split(|&b| b == b',')
        .filter(|part| !part.is_empty() && *part != b"0")
        .map(<[u8]>::to_vec)
        .collect();
    if dismissed.iter().any(|p| p == &pointer) {
        return ajax_die(ctx, 200, "0");
    }
    dismissed.push(pointer);
    let joined = dismissed.join(&b',');
    meta::update(
        ctx,
        MetaType::User,
        uid,
        b"dismissed_wp_pointers",
        Value::String(joined),
    )
    .map_err(|e| e.to_string())?;
    ajax_die(ctx, 200, "1")
}

const ADMIN_COLOR_SCHEMES: [&str; 9] = [
    "fresh",
    "light",
    "modern",
    "blue",
    "coffee",
    "ectoplasm",
    "midnight",
    "ocean",
    "sunrise",
];

/// wp_ajax_save_user_color_scheme().
fn save_user_color_scheme(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    if !ajax_nonce_ok(ctx, request, "save-color-scheme", "nonce")? {
        return ajax_die(ctx, 403, "-1");
    }
    let raw = posted_text(request, "color_scheme")?.unwrap_or_default();
    let scheme = super::ajax::sanitize_key(ctx, &Value::String(raw))?;
    if !ADMIN_COLOR_SCHEMES.contains(&scheme.as_str()) {
        return json(ctx, b"{\"success\":false}");
    }
    let uid = ctx.current_user;
    let prev = match super::page::user_meta(ctx, uid, "admin_color")? {
        Some(Value::String(s)) => lossy(&s),
        _ => String::new(),
    };
    meta::update(
        ctx,
        MetaType::User,
        uid,
        b"admin_color",
        Value::String(scheme.as_bytes().to_vec()),
    )
    .map_err(|e| e.to_string())?;
    let mut data = serde_json::Map::new();
    data.insert(
        "previousScheme".into(),
        serde_json::Value::String(format!("admin-color-{prev}")),
    );
    data.insert(
        "currentScheme".into(),
        serde_json::Value::String(format!("admin-color-{scheme}")),
    );
    let mut out = serde_json::Map::new();
    out.insert("success".into(), serde_json::Value::Bool(true));
    out.insert("data".into(), serde_json::Value::Object(data));
    let body = wp_json_encode(&serde_json::Value::Object(out));
    json(ctx, body.as_bytes())
}

/// wp_ajax_save_wporg_username().
fn save_wporg_username(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    if !can(ctx, "install_themes", &[])? && !can(ctx, "install_plugins", &[])? {
        return json(ctx, b"{\"success\":false}");
    }
    let uid = ctx.current_user;
    if !ajax_nonce_ok(ctx, request, &format!("save_wporg_username_{uid}"), "")? {
        return ajax_die(ctx, 403, "-1");
    }
    let raw = match request.request_value("username") {
        Some(Value::String(s)) => unslash(&s),
        Some(_) => return unsupported("array username in save-wporg-username"),
        None => Vec::new(),
    };
    if raw.is_empty() || raw == b"0" {
        return json(ctx, b"{\"success\":false}");
    }
    let prefix = ctx.table_prefix();
    let had_row = !ctx
        .query_column(&format!(
            "SELECT umeta_id FROM {prefix}usermeta WHERE user_id = {uid} AND meta_key = 'wporg_favorites' LIMIT 1"
        ))
        .map_err(|e| e.to_string())?
        .is_empty();
    let updated = meta::update(
        ctx,
        MetaType::User,
        uid,
        b"wporg_favorites",
        Value::String(raw),
    )
    .map_err(|e| e.to_string())?;
    let data = if updated && !had_row {
        let new_id = ctx
            .query_column(&format!(
                "SELECT umeta_id FROM {prefix}usermeta WHERE user_id = {uid} AND meta_key = 'wporg_favorites' ORDER BY umeta_id DESC LIMIT 1"
            ))
            .map_err(|e| e.to_string())?
            .into_iter()
            .next()
            .map_or(0, |b| Value::String(b).to_int());
        serde_json::Value::Number(new_id.into())
    } else {
        serde_json::Value::Bool(updated)
    };
    let mut out = serde_json::Map::new();
    out.insert("success".into(), serde_json::Value::Bool(true));
    out.insert("data".into(), data);
    let body = wp_json_encode(&serde_json::Value::Object(out));
    json(ctx, body.as_bytes())
}

/// wp_ajax_get_tagcloud().
fn get_tagcloud(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    let Some(raw_tax) = posted_text(request, "tax")? else {
        return ajax_die(ctx, 200, "0");
    };
    let tax = super::ajax::sanitize_key(ctx, &Value::String(raw_tax))?;
    let (assign_cap, not_found) = match tax.as_str() {
        "post_tag" => ("assign_post_tags", "No tags found."),
        "category" => ("assign_categories", "No categories found."),
        "post_format" | "nav_menu" | "link_category" | "wp_theme" | "wp_template_part_area" => {
            ("edit_posts", "No tags found.")
        }
        "wp_pattern_category" => ("edit_posts", "No pattern categories found."),
        _ => return ajax_die(ctx, 200, "0"),
    };
    if !can(ctx, assign_cap, &[])? {
        return ajax_die(ctx, 200, "-1");
    }
    for hook in [
        "get_terms",
        "tag_cloud_sort",
        "wp_generate_tag_cloud_data",
        "wp_generate_tag_cloud",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let prefix = ctx.table_prefix();
    let rows = ctx
        .query_rows(&format!(
            "SELECT t.term_id, t.name, tt.count \
             FROM {prefix}terms AS t \
             INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id \
             WHERE tt.taxonomy = '{tax}' AND tt.count > 0 \
             ORDER BY tt.count DESC, t.name ASC \
             LIMIT 45"
        ))
        .map_err(|e| e.to_string())?;
    if rows.is_empty() {
        return ajax_die(ctx, 200, not_found);
    }
    let mut tags: Vec<(Vec<u8>, Vec<u8>, i64)> = rows
        .into_iter()
        .map(|row| {
            let mut id = Vec::new();
            let mut name = Vec::new();
            let mut count = 0i64;
            for (col, val) in row {
                let bytes = val.unwrap_or_default();
                match col.as_str() {
                    "term_id" => id = bytes,
                    "name" => name = bytes,
                    "count" => count = Value::String(bytes).to_int(),
                    _ => {}
                }
            }
            (id, name, count)
        })
        .collect();
    tags.sort_by(|a, b| strnatcasecmp(&a.1, &b.1));
    let counts: Vec<i64> = tags
        .iter()
        .map(|(_, _, c)| ((*c as f64 + 1.0).log10() * 100.0).round() as i64)
        .collect();
    let min = counts.iter().copied().min().unwrap_or(0);
    let mut spread = counts.iter().copied().max().unwrap_or(0) - min;
    if spread <= 0 {
        spread = 1;
    }
    let font_step = (22.0_f64 - 8.0_f64) / spread as f64;
    let mut items = Vec::with_capacity(tags.len());
    for (idx, ((id, name, real_count), count)) in tags.iter().zip(counts.iter()).enumerate() {
        let font_size = 8.0_f64 + (*count - min) as f64 * font_step;
        let size = format!("{}pt", format_php_float(font_size));
        let class = format!(
            "tag-cloud-link tag-link-{} tag-link-position-{}",
            lossy(id),
            idx + 1
        );
        let formatted_count = format!(
            "{} {}",
            super::edit::number(*real_count),
            if *real_count == 1 { "item" } else { "items" }
        );
        let aria = format!("{} ({formatted_count})", lossy(name));
        let item = format!(
            "<a href=\"#\" role=\"button\" class=\"{}\" style=\"font-size: {};\" aria-label=\"{}\">{}</a>",
            esc_attr(ctx, class.as_bytes())?,
            esc_attr(ctx, size.as_bytes())?,
            esc_attr(ctx, aria.as_bytes())?,
            esc_html(ctx, name)?,
        );
        items.push(item);
    }
    let html = format!(
        "<ul class='wp-tag-cloud' role='list'>\n\t<li>{}</li>\n</ul>\n",
        items.join("</li>\n\t<li>")
    );
    ajax_die(ctx, 200, &html)
}

fn format_php_float(v: f64) -> String {
    if (v - v.round()).abs() < 1e-12 {
        format!("{}", v.round() as i64)
    } else {
        let s = format!("{v:.12}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

pub(crate) fn strnatcasecmp(a: &[u8], b: &[u8]) -> std::cmp::Ordering {
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let (si, sj) = (i, j);
            while i < a.len() && a[i].is_ascii_digit() {
                i += 1;
            }
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let na = std::str::from_utf8(&a[si..i])
                .unwrap_or("")
                .trim_start_matches('0');
            let nb = std::str::from_utf8(&b[sj..j])
                .unwrap_or("")
                .trim_start_matches('0');
            let ord = na.len().cmp(&nb.len()).then_with(|| na.cmp(nb));
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
        } else {
            let ord = a[i].to_ascii_lowercase().cmp(&b[j].to_ascii_lowercase());
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
            i += 1;
            j += 1;
        }
    }
    a.len().cmp(&b.len())
}

/// wp_ajax_delete_link().
fn delete_link_ajax(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    let id = posted_text(request, "id")?.map_or(0, |b| Value::String(b).to_int());
    if !ajax_nonce_ok(ctx, request, &format!("delete-bookmark_{id}"), "")? {
        return ajax_die(ctx, 403, "-1");
    }
    if !can(ctx, "manage_links", &[])? {
        return ajax_die(ctx, 200, "-1");
    }
    super::links::delete(ctx, id)?;
    ajax_die(ctx, 200, "1")
}

/// wp_ajax_send_password_reset().
fn send_password_reset_ajax(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    let user_id = posted_text(request, "user_id")?.map_or(0, |b| Value::String(b).to_int());
    if !ajax_nonce_ok(
        ctx,
        request,
        &format!("reset-password-for-{user_id}"),
        "nonce",
    )? {
        return ajax_die(ctx, 403, "-1");
    }
    if !can(ctx, "edit_user", &[Value::Int(user_id)])? {
        return send_json(
            ctx,
            false,
            serde_json::Value::String("Cannot send password reset, permission denied.".into()),
        );
    }
    let p = ctx.table_prefix();
    let rows = ctx
        .query_rows(&format!(
            "SELECT user_login, display_name FROM {p}users WHERE ID = {user_id} LIMIT 1"
        ))
        .map_err(|e| e.to_string())?;
    let (user_login, display_name) = match rows.first() {
        Some(row) => {
            let login = row
                .iter()
                .find(|(c, _)| c == "user_login")
                .and_then(|(_, v)| v.clone())
                .unwrap_or_default();
            let display = row
                .iter()
                .find(|(c, _)| c == "display_name")
                .and_then(|(_, v)| v.clone())
                .unwrap_or_default();
            (login, display)
        }
        None => (Vec::new(), Vec::new()),
    };
    match login::retrieve_password_error(ctx, &user_login)? {
        None => send_json(
            ctx,
            true,
            serde_json::Value::String(format!(
                "A password reset link was emailed to {}.",
                lossy(&display_name)
            )),
        ),
        Some(err) => send_json(ctx, false, serde_json::Value::String(err)),
    }
}

fn send_json(ctx: &mut Ctx, success: bool, data: serde_json::Value) -> Result<Response> {
    require_unhooked(ctx, "wp_send_json")?;
    let mut obj = serde_json::Map::new();
    obj.insert("success".into(), serde_json::Value::Bool(success));
    obj.insert("data".into(), data);
    let body = wp_json_encode(&serde_json::Value::Object(obj)).into_bytes();
    ajax_response(ctx, 200, "application/json", body)
}

fn send_json_success_empty(ctx: &mut Ctx) -> Result<Response> {
    require_unhooked(ctx, "wp_send_json")?;
    let mut obj = serde_json::Map::new();
    obj.insert("success".into(), serde_json::Value::Bool(true));
    let body = wp_json_encode(&serde_json::Value::Object(obj)).into_bytes();
    ajax_response(ctx, 200, "application/json", body)
}

fn send_json_error_msg(ctx: &mut Ctx, message: &str) -> Result<Response> {
    let mut data = serde_json::Map::new();
    data.insert("error".into(), serde_json::Value::String(message.into()));
    send_json(ctx, false, serde_json::Value::Object(data))
}

/// wp_ajax_toggle_auto_updates().
fn toggle_auto_updates_ajax(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    if !ajax_nonce_ok(ctx, request, "updates", "")? {
        return ajax_die(ctx, 403, "-1");
    }
    let item_type = posted_text(request, "type")?;
    let raw_asset = posted_text(request, "asset")?;
    let state = posted_text(request, "state")?;
    let is_empty = |v: &Option<Vec<u8>>| {
        v.as_ref()
            .is_none_or(|b| b.is_empty() || b.as_slice() == b"0")
    };
    if is_empty(&item_type) || is_empty(&raw_asset) || is_empty(&state) {
        return send_json_error_msg(ctx, "Invalid data. No selected item.");
    }
    let decoded_asset = wprs_php::functions::urldecode(raw_asset.as_deref().unwrap_or_default());
    let asset = match wprs_formatting::text::sanitize_text_field(ctx, Value::String(decoded_asset))
        .map_err(|e| e.to_string())?
    {
        Value::String(s) => s,
        _ => return unsupported("non-string sanitize_text_field result"),
    };
    let state = state.unwrap_or_default();
    if state != b"enable" && state != b"disable" {
        return send_json_error_msg(ctx, "Invalid data. Unknown state.");
    }
    let item_type = item_type.unwrap_or_default();
    let (option, all_keys): (&str, Vec<Vec<u8>>) = match item_type.as_slice() {
        b"plugin" => {
            if !can(ctx, "update_plugins", &[])? {
                return send_json_error_msg(ctx, "Sorry, you are not allowed to modify plugins.");
            }
            require_unhooked(ctx, "all_plugins")?;
            ("auto_update_plugins", Vec::new())
        }
        b"theme" => {
            if !can(ctx, "update_themes", &[])? {
                return send_json_error_msg(ctx, "Sorry, you are not allowed to modify themes.");
            }
            let themes = super::themes::installed(ctx)?;
            (
                "auto_update_themes",
                themes
                    .into_iter()
                    .map(|t| t.stylesheet.as_bytes().to_vec())
                    .collect(),
            )
        }
        _ => return send_json_error_msg(ctx, "Invalid data. Unknown type."),
    };
    if !all_keys.iter().any(|k| k == &asset) {
        return send_json_error_msg(ctx, "Invalid data. The item does not exist.");
    }
    let existing = match wprs_options::site::get(ctx, option, Value::Array(PhpArray::new()))
        .map_err(|e| e.to_string())?
    {
        Value::Array(a) => a,
        other => {
            let mut a = PhpArray::new();
            if !matches!(other, Value::Null) {
                a.insert(Key::Int(0), other);
            }
            a
        }
    };
    let mut updated = PhpArray::new();
    let mut next_int: i64 = 0;
    for (k, _) in existing.iter() {
        if let Key::Int(i) = k {
            next_int = next_int.max(i.saturating_add(1));
        }
    }
    let val_bytes = |v: &Value| -> Vec<u8> {
        match v {
            Value::String(s) => s.clone(),
            Value::Int(i) => i.to_string().into_bytes(),
            _ => Vec::new(),
        }
    };
    if state == b"disable" {
        for (k, v) in existing.iter() {
            let s = val_bytes(v);
            if s != asset && all_keys.iter().any(|valid| valid == &s) {
                updated.insert(k.clone(), v.clone());
            }
        }
    } else {
        let mut seen = Vec::new();
        for (k, v) in existing.iter() {
            let s = val_bytes(v);
            if !seen.iter().any(|prev| prev == &s) {
                seen.push(s.clone());
                if all_keys.iter().any(|valid| valid == &s) {
                    updated.insert(k.clone(), v.clone());
                }
            }
        }
        if !seen.iter().any(|prev| prev == &asset) {
            updated.insert(Key::Int(next_int), Value::String(asset));
        }
    }
    wprs_options::site::update(ctx, option, Value::Array(updated)).map_err(|e| e.to_string())?;
    send_json_success_empty(ctx)
}
