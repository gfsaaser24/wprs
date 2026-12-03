//! The screen-preference Ajax actions of wp-admin/includes/ajax-actions.php:
//! wp_ajax_closed_postboxes(), wp_ajax_hidden_columns(),
//! wp_ajax_meta_box_order() and wp_ajax_update_welcome_panel(). Each stores
//! a user meta value that the screens read back (postbox order, closed and
//! hidden boxes, hidden list-table columns, the welcome panel).
use super::options::{Request, unslash};
use super::terms::{ajax_die, ajax_nonce_ok, ajax_prelude, ajax_response};
use super::{Result, require_unhooked, unsupported};
use crate::Ctx;
use wprs_feeds::Response;
use wprs_model::meta::{self, MetaType};
use wprs_php::{Key, PhpArray, Value};

const ACTIONS: [&str; 15] = [
    "health-check-get-sizes",
    "health-check-dotorg-communication",
    "health-check-is-in-debug-mode",
    "health-check-background-updates",
    "health-check-loopback-requests",
    "get-revision-diffs",
    "health-check-site-status-result",
    "closed-postboxes",
    "hidden-columns",
    "meta-box-order",
    "update-welcome-panel",
    "get-community-events",
    "press-this-save-post",
    "press-this-add-category",
    "check_plugin_dependencies",
];

fn is_form_urlencoded(content_type: Option<&[u8]>) -> bool {
    content_type.is_some_and(|v| {
        v.split(|b| *b == b';').next().is_some_and(|v| {
            v.trim_ascii()
                .eq_ignore_ascii_case(b"application/x-www-form-urlencoded")
        })
    })
}

/// `$_POST['action']` when it names one of these core actions.
fn posted_action(ctx: &Ctx) -> Option<&'static str> {
    if ctx.method != "POST" || !is_form_urlencoded(ctx.rest_body.1.as_deref()) {
        return None;
    }
    let post = wprs_php::functions::parse_str_arrays(&ctx.rest_body.0);
    match post.get(&Key::String(b"action".to_vec())) {
        Some(Value::String(a)) => ACTIONS.iter().copied().find(|n| n.as_bytes() == a),
        _ => None,
    }
}

/// admin-ajax.php for these actions; None leaves the request to the other
/// handlers.
pub(crate) fn serve(ctx: &mut Ctx, query: &str) -> Result<Option<Response>> {
    if ctx.method == "GET"
        && let Some(get) = wprs_php::functions::parse_str(query.as_bytes())
        && matches!(get.get(&Key::String(b"action".to_vec())), Some(Value::String(a)) if a == b"dashboard-widgets")
    {
        ajax_prelude(ctx, "dashboard-widgets")?;
        return dashboard_widgets(ctx, &get).map(Some);
    }
    let Some(action) = posted_action(ctx) else {
        return Ok(None);
    };
    let get = wprs_php::functions::parse_str(query.as_bytes()).ok_or("unparseable query string")?;
    let post =
        crate::login::add_magic_quotes(wprs_php::functions::parse_str_arrays(&ctx.rest_body.0));
    let request = Request { get, post };
    ajax_prelude(ctx, action)?;
    let response = match action {
        "closed-postboxes" => closed_postboxes(ctx, &request)?,
        "hidden-columns" => hidden_columns(ctx, &request)?,
        "meta-box-order" => meta_box_order(ctx, &request)?,
        "get-community-events" => community_events(ctx, &request)?,
        "health-check-site-status-result" => site_status_result(ctx, &request)?,
        "health-check-get-sizes" => health_check_sizes(ctx, &request)?,
        "health-check-dotorg-communication"
        | "health-check-is-in-debug-mode"
        | "health-check-background-updates"
        | "health-check-loopback-requests" => health_check_test(ctx, &request, action)?,
        "get-revision-diffs" => {
            let reply = super::revision::ajax_diffs(ctx, &request)?;
            json(ctx, super::page::wp_json_encode(&reply).as_bytes())?
        }
        "press-this-save-post" | "press-this-add-category" => press_this_ajax(ctx)?,
        "check_plugin_dependencies" => check_plugin_dependencies(ctx, &request)?,
        _ => update_welcome_panel(ctx, &request)?,
    };
    Ok(Some(response))
}

fn posted<'a>(request: &'a Request, name: &str) -> Option<&'a Value> {
    request.post.get(&Key::String(name.as_bytes().to_vec()))
}

/// `$_POST[$name]` as a string where PHP would use it as one.
fn posted_text(request: &Request, name: &str) -> Result<Option<Vec<u8>>> {
    match posted(request, name) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => unsupported(&format!("array {name} fields in screen Ajax actions")),
    }
}

/// `$page = $_POST['page'] ?? ''` and the `sanitize_key( $page ) !== $page`
/// check; None is the wp_die( 0 ) branch.
fn page(ctx: &mut Ctx, request: &Request) -> Result<Option<String>> {
    let page = match posted(request, "page") {
        None => Vec::new(),
        Some(Value::String(s)) => s.clone(),
        // sanitize_key() of an array is '', never identical to the array.
        Some(_) => return Ok(None),
    };
    let key = super::ajax::sanitize_key(ctx, &Value::String(page.clone()))?;
    if key.as_bytes() != page.as_slice() {
        return Ok(None);
    }
    Ok(Some(key))
}

/// explode( ',', $value ) with the original indices, unslashed for
/// update_user_meta(); `filter` is array_filter()'s falsy-value removal.
fn exploded(value: &[u8], filter: bool, keep: impl Fn(&[u8]) -> bool) -> PhpArray {
    let mut out = PhpArray::new();
    for (i, part) in value.split(|b| *b == b',').enumerate() {
        if filter && (part.is_empty() || part == b"0") {
            continue;
        }
        if !keep(part) {
            continue;
        }
        out.insert(Key::Int(i as i64), Value::String(unslash(part)));
    }
    out
}

fn update_user_meta(ctx: &mut Ctx, key: &str, value: Value) -> Result<()> {
    let user = ctx.current_user;
    meta::update(ctx, MetaType::User, user, key.as_bytes(), value).map_err(|e| e.to_string())?;
    Ok(())
}

fn require_meta_hooks(ctx: &mut Ctx, key: &str) -> Result<()> {
    for hook in [
        format!("sanitize_user_meta_{key}"),
        format!("sanitize_user_meta_{key}_for_user"),
        "update_user_metadata".into(),
        "add_user_metadata".into(),
        "update_user_meta".into(),
        "updated_user_meta".into(),
        "add_user_meta".into(),
        "added_user_meta".into(),
    ] {
        require_unhooked(ctx, &hook)?;
    }
    Ok(())
}

/// wp_ajax_closed_postboxes().
fn closed_postboxes(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    if !ajax_nonce_ok(ctx, request, "closedpostboxes", "closedpostboxesnonce")? {
        return ajax_die(ctx, 403, "-1");
    }
    let closed = posted_text(request, "closed")?;
    let hidden = posted_text(request, "hidden")?;
    let Some(page) = page(ctx, request)? else {
        return ajax_die(ctx, 200, "0");
    };
    let closed = closed.map_or_else(PhpArray::new, |c| exploded(&c, true, |_| true));
    // Postboxes that are always shown.
    let always = [
        &b"submitdiv"[..],
        b"linksubmitdiv",
        b"manage-menu",
        b"create-menu",
    ];
    let hidden = hidden.map_or_else(PhpArray::new, |h| {
        exploded(&h, true, |part| !always.contains(&unslash(part).as_slice()))
    });
    let closed_key = format!("closedpostboxes_{page}");
    let hidden_key = format!("metaboxhidden_{page}");
    require_meta_hooks(ctx, &closed_key)?;
    require_meta_hooks(ctx, &hidden_key)?;
    update_user_meta(ctx, &closed_key, Value::Array(closed))?;
    update_user_meta(ctx, &hidden_key, Value::Array(hidden))?;
    ajax_die(ctx, 200, "1")
}

/// wp_ajax_hidden_columns().
fn hidden_columns(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    if !ajax_nonce_ok(ctx, request, "screen-options-nonce", "screenoptionnonce")? {
        return ajax_die(ctx, 403, "-1");
    }
    let Some(page) = page(ctx, request)? else {
        return ajax_die(ctx, 200, "0");
    };
    let hidden = match posted(request, "hidden") {
        Some(Value::String(h)) if !h.is_empty() && h != b"0" => exploded(h, false, |_| true),
        Some(Value::Array(a)) if !a.is_empty() => {
            return unsupported("array hidden fields in screen Ajax actions");
        }
        _ => PhpArray::new(),
    };
    let key = format!("manage{page}columnshidden");
    require_meta_hooks(ctx, &key)?;
    update_user_meta(ctx, &key, Value::Array(hidden))?;
    ajax_die(ctx, 200, "1")
}

/// wp_unslash() of a posted value, deep.
fn unslash_deep(value: &Value) -> Value {
    match value {
        Value::String(s) => Value::String(unslash(s)),
        Value::Array(a) => {
            let mut out = PhpArray::new();
            for (k, v) in a.iter() {
                out.insert(k.clone(), unslash_deep(v));
            }
            Value::Array(out)
        }
        other => other.clone(),
    }
}

/// wp_ajax_meta_box_order().
fn meta_box_order(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    if !ajax_nonce_ok(ctx, request, "meta-box-order", "")? {
        return ajax_die(ctx, 403, "-1");
    }
    // ( array ) $_POST['order'].
    let order = match posted(request, "order") {
        None => None,
        Some(Value::Array(a)) => Some(a.clone()),
        Some(scalar) => {
            let mut a = PhpArray::new();
            a.insert(Key::Int(0), scalar.clone());
            Some(a)
        }
    };
    // 'auto' unless posted; anything else is cast to int.
    let columns = match posted(request, "page_columns") {
        None => Value::String(b"auto".to_vec()),
        Some(Value::String(s)) if s == b"auto" => Value::String(s.clone()),
        Some(Value::String(s)) => Value::Int(Value::String(s.clone()).to_int()),
        Some(_) => return unsupported("array page_columns fields"),
    };
    let Some(page) = page(ctx, request)? else {
        return ajax_die(ctx, 200, "0");
    };
    if let Some(order) = order.filter(|o| !o.is_empty()) {
        let key = format!("meta-box-order_{page}");
        require_meta_hooks(ctx, &key)?;
        update_user_meta(ctx, &key, unslash_deep(&Value::Array(order)))?;
    }
    if columns.to_bool() {
        let key = format!("screen_layout_{page}");
        require_meta_hooks(ctx, &key)?;
        update_user_meta(ctx, &key, columns)?;
    }
    // wp_send_json_success().
    json(ctx, b"{\"success\":true}")
}

/// wp_send_json() in an Ajax request: the JSON Content-Type replaces
/// admin-ajax.php's text/html one; the die handler sends no new status.
fn json(ctx: &mut Ctx, body: &[u8]) -> Result<Response> {
    require_unhooked(ctx, "wp_send_json")?;
    ajax_response(ctx, 200, "application/json", body.to_vec())
}

/// wp_ajax_update_welcome_panel().
fn update_welcome_panel(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    if !ajax_nonce_ok(ctx, request, "welcome-panel-nonce", "welcomepanelnonce")? {
        return ajax_die(ctx, 403, "-1");
    }
    if !wprs_auth::capabilities::current_user_can(ctx, b"edit_theme_options", &[])
        .map_err(|e| e.to_string())?
    {
        return ajax_die(ctx, 200, "-1");
    }
    let visible = posted(request, "visible").is_some_and(Value::to_bool);
    require_meta_hooks(ctx, "show_welcome_panel")?;
    update_user_meta(ctx, "show_welcome_panel", Value::Int(i64::from(visible)))?;
    ajax_die(ctx, 200, "1")
}

/// The error WordPress's HTTP API returns for a request it does not make:
/// wprs never contacts wordpress.org (SPEC §6.21), which WordPress shows as
/// a blocked request.
pub(crate) fn blocked(url: &str) -> String {
    format!("User has blocked requests through HTTP to the URL: {url}.")
}

/// wp_ajax_dashboard_widgets(): the Events and News widget's feeds.
fn dashboard_widgets(ctx: &mut Ctx, get: &PhpArray) -> Result<Response> {
    let widget = match get.get(&Key::String(b"widget".to_vec())) {
        Some(Value::String(w)) => w.clone(),
        _ => return unsupported("dashboard-widgets without a widget"),
    };
    let mut out = Vec::new();
    if widget == b"dashboard_primary" {
        out = super::dashboard::primary_feeds(ctx, true)?.into_bytes();
    }
    // wp_die(): an empty message.
    ajax_response(ctx, 200, "text/html", out)
}

/// wp_ajax_get_community_events() with the events API out of reach.
fn community_events(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    if !ajax_nonce_ok(ctx, request, "community_events", "")? {
        return ajax_die(ctx, 403, "-1");
    }
    let user = ctx.current_user;
    if super::page::user_option(ctx, user, "community-events-location")?.to_bool() {
        return unsupported("saved community event locations");
    }
    // get_events(): no cached events without a location; the request fails.
    let error = blocked("https://api.wordpress.org/events/1.0/").replace('/', "\\/");
    json(
        ctx,
        format!("{{\"success\":false,\"data\":{{\"error\":\"{error}\"}}}}").as_bytes(),
    )
}

/// wp_ajax_health_check_site_status_result(): the counts the Site Health
/// screen's script reports, stored as wp_json_encode( $_POST['counts'] ).
fn site_status_result(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    if !ajax_nonce_ok(ctx, request, "health-check-site-status-result", "")? {
        return ajax_die(ctx, 403, "-1");
    }
    if !wprs_auth::capabilities::current_user_can(ctx, b"view_site_health_checks", &[])
        .map_err(|e| e.to_string())?
    {
        return json(ctx, b"{\"success\":false}");
    }
    // wp_json_encode( $_POST['counts'] ).
    let encoded = match posted(request, "counts") {
        Some(value) => {
            let Some(bytes) = wprs_php::functions_php::wp_json_encode(value, 0, 512) else {
                return unsupported("unencodable site health counts");
            };
            bytes
        }
        None => b"null".to_vec(),
    };
    for hook in [
        "pre_set_transient_health-check-site-status-result",
        "set_transient_health-check-site-status-result",
        "expiration_of_transient_health-check-site-status-result",
    ] {
        require_unhooked(ctx, hook)?;
    }
    wprs_options::transients::set(
        ctx,
        "health-check-site-status-result",
        Value::String(encoded),
        &Value::Int(0),
    )
    .map_err(|e| e.to_string())?;
    json(ctx, b"{\"success\":true}")
}

/// The deprecated wp_ajax_health_check_{dotorg_communication,
/// background_updates,loopback_requests}(): _doing_it_wrong(), then the
/// test as wp_send_json_success().
fn health_check_test(ctx: &mut Ctx, request: &Request, action: &str) -> Result<Response> {
    require_unhooked(ctx, "doing_it_wrong_run")?;
    require_unhooked(ctx, "doing_it_wrong_trigger_error")?;
    if !ajax_nonce_ok(ctx, request, "health-check-site-status", "")? {
        return ajax_die(ctx, 403, "-1");
    }
    if !wprs_auth::capabilities::current_user_can(ctx, b"view_site_health_checks", &[])
        .map_err(|e| e.to_string())?
    {
        return json(ctx, b"{\"success\":false}");
    }
    let check = action.trim_start_matches("health-check-").replace('-', "_");
    let result = super::site_health::async_test(ctx, &check)?;
    let reply = serde_json::json!({"success": true, "data": result});
    json(ctx, super::page::wp_json_encode(&reply).as_bytes())
}

/// The deprecated wp_ajax_health_check_get_sizes().
fn health_check_sizes(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    require_unhooked(ctx, "doing_it_wrong_run")?;
    require_unhooked(ctx, "doing_it_wrong_trigger_error")?;
    if !ajax_nonce_ok(ctx, request, "health-check-site-status-result", "")? {
        return ajax_die(ctx, 403, "-1");
    }
    if !wprs_auth::capabilities::current_user_can(ctx, b"view_site_health_checks", &[])
        .map_err(|e| e.to_string())?
    {
        return json(ctx, b"{\"success\":false}");
    }
    let reply = match super::site_health::directory_sizes(ctx)? {
        Ok(sizes) => serde_json::json!({"success": true, "data": sizes}),
        Err(sizes) => serde_json::json!({"success": false, "data": sizes}),
    };
    json(ctx, super::page::wp_json_encode(&reply).as_bytes())
}

/// JSON payload for deprecated `wp_ajax_press_this_save_post()` and
/// `wp_ajax_press_this_add_category()` when the Press This plugin is absent.
pub fn press_this_ajax_payload() -> serde_json::Value {
    serde_json::json!({
        "success": false,
        "data": {
            "errorMessage": "The Press This plugin is required."
        }
    })
}

/// Deprecated `wp_ajax_press_this_save_post()` and `wp_ajax_press_this_add_category()`.
fn press_this_ajax(ctx: &mut Ctx) -> Result<Response> {
    require_unhooked(ctx, "deprecated_function_run")?;
    require_unhooked(ctx, "deprecated_function_trigger_error")?;
    let reply = press_this_ajax_payload();
    json(ctx, super::page::wp_json_encode(&reply).as_bytes())
}

/// JSON payload for `WP_Plugin_Dependencies::check_plugin_dependencies_during_ajax()`
/// when no PHP plugins are installed.
pub fn check_plugin_dependencies_payload(slug: Option<&str>) -> serde_json::Value {
    match slug {
        None | Some("") | Some("0") => serde_json::json!({
            "success": false,
            "data": {
                "slug": "",
                "pluginName": "",
                "errorCode": "no_plugin_specified",
                "errorMessage": "No plugin specified."
            }
        }),
        Some(raw) => {
            let sanitized: String = raw
                .to_ascii_lowercase()
                .chars()
                .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_' || *c == '-')
                .collect();
            serde_json::json!({
                "success": false,
                "data": {
                    "slug": sanitized,
                    "errorCode": "plugin_not_installed",
                    "errorMessage": "The plugin is not installed."
                }
            })
        }
    }
}

/// `WP_Plugin_Dependencies::check_plugin_dependencies_during_ajax()`.
fn check_plugin_dependencies(ctx: &mut Ctx, request: &Request) -> Result<Response> {
    if !ajax_nonce_ok(ctx, request, "updates", "")? {
        return ajax_die(ctx, 403, "-1");
    }
    let raw_slug = posted_text(request, "slug")?;
    let unslashed = raw_slug.map(|b| String::from_utf8_lossy(&unslash(&b)).into_owned());
    let reply = check_plugin_dependencies_payload(unslashed.as_deref());
    json(ctx, super::page::wp_json_encode(&reply).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_check_is_in_debug_mode_registered_and_payload_matches_wp() {
        assert!(ACTIONS.contains(&"health-check-is-in-debug-mode"));
        let data = super::super::site_health::is_in_debug_mode();
        assert_eq!(data["test"], "is_in_debug_mode");
        assert_eq!(data["status"], "good");
        assert_eq!(data["badge"]["label"], "Security");
        assert_eq!(data["badge"]["color"], "blue");
        assert_eq!(
            data["label"],
            "Your site is not set to output debug information"
        );
    }

    #[test]
    fn form_urlencoded_detection_rejects_non_form_content_types() {
        assert!(is_form_urlencoded(Some(
            b"application/x-www-form-urlencoded"
        )));
        assert!(is_form_urlencoded(Some(
            b"application/x-www-form-urlencoded; charset=UTF-8"
        )));
        assert!(!is_form_urlencoded(Some(b"application/json")));
        assert!(!is_form_urlencoded(Some(b"text/plain")));
        assert!(!is_form_urlencoded(None));
    }
}
