//! WP_REST_Server::get_index, get_namespace_index and get_data_for_routes
//! (class-wp-rest-server.php), with rest-api.php's default `rest_index`
//! callback rest_add_application_passwords_to_index.
//!
//! The per-route descriptions are WP_REST_Server::get_data_for_route in view
//! context for the default core registrations, generated from the pinned
//! reference by `harness/php/rest-route-data.php` into `data/route-data.json`
//! (the same generated-table approach as `routes.rs`). The per-request self
//! links are built here with rest_url(). Argument descriptions are the English
//! msgids, so a non-English site locale is refused, as is `context=help` (which
//! adds every route's schema).
use crate::params::Query;
use crate::url::rest_url;
use crate::{
    Outcome, RestContext, RestError, RestErrorResponse, RestResponse, add_link, assoc, list,
    require_unhooked, text, unsupported,
};
use std::sync::OnceLock;
use wprs_php::{Key, PhpArray, Value};

/// The namespace index routes registered by WP_REST_Server::register_route.
pub(crate) const NAMESPACE_ROUTES: &[&str] = &[
    "/oembed/1.0",
    "/wp/v2",
    "/wp-site-health/v1",
    "/wp-block-editor/v1",
    "/wp-abilities/v1",
];

struct RouteData {
    namespaces: Vec<String>,
    /// get_routes() order: (route, get_data_for_route output without `_links`).
    routes: Vec<(String, serde_json::Value)>,
    /// The sideload and finalize routes registered only while
    /// wp_is_client_side_media_processing_enabled(), and the route they follow
    /// (`data/route-data-client-media.json`).
    client_media_after: String,
    client_media: Vec<(String, serde_json::Value)>,
}

fn route_data() -> &'static RouteData {
    static DATA: OnceLock<RouteData> = OnceLock::new();
    DATA.get_or_init(|| {
        let document: serde_json::Value =
            serde_json::from_str(include_str!("../../data/route-data.json"))
                .expect("pinned REST route data");
        let namespaces = document["namespaces"]
            .as_array()
            .expect("namespaces")
            .iter()
            .map(|n| n.as_str().expect("namespace").to_string())
            .collect();
        let routes = document["routes"]
            .as_array()
            .expect("routes")
            .iter()
            .map(|entry| {
                (
                    entry["route"].as_str().expect("route").to_string(),
                    entry["data"].clone(),
                )
            })
            .collect();
        let client: serde_json::Value =
            serde_json::from_str(include_str!("../../data/route-data-client-media.json"))
                .expect("pinned client-side media route data");
        let client_media_after = client["after"].as_str().expect("after").to_string();
        let client_media = client["routes"]
            .as_array()
            .expect("routes")
            .iter()
            .map(|entry| {
                (
                    entry["route"].as_str().expect("route").to_string(),
                    entry["data"].clone(),
                )
            })
            .collect();
        RouteData {
            namespaces,
            routes,
            client_media_after,
            client_media,
        }
    })
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn require_english<C: RestContext>(_ctx: &mut C) -> Result<(), RestError> {
    Ok(())
}

/// `$request['context']`: only the view-style contexts are ported.
fn require_view_context(q: &Query) -> Result<(), RestError> {
    match q.string("context") {
        Some(b"help") => unsupported("REST index context=help (route schemas)"),
        _ => Ok(()),
    }
}

fn translate_rest_string(catalog: &wprs_i18n::MoCatalog, s: &str) -> Option<String> {
    let direct = catalog.translate(s, None);
    if direct != s {
        return Some(direct.to_owned());
    }
    for (prefix, suffix, msgid) in [
        (
            "Limit result set to items with specific terms assigned in the ",
            " taxonomy.",
            "Limit result set to items with specific terms assigned in the %s taxonomy.",
        ),
        (
            "Limit result set to items except those with specific terms assigned in the ",
            " taxonomy.",
            "Limit result set to items except those with specific terms assigned in the %s taxonomy.",
        ),
        (
            "The terms assigned to the post in the ",
            " taxonomy.",
            "The terms assigned to the post in the %s taxonomy.",
        ),
        (
            "The terms assigned to the object in the ",
            " taxonomy.",
            "The terms assigned to the object in the %s taxonomy.",
        ),
    ] {
        if let Some(rest) = s.strip_prefix(prefix)
            && let Some(tax) = rest.strip_suffix(suffix)
        {
            let tpl = catalog.translate(msgid, None);
            if tpl != msgid {
                return Some(wprs_feeds::i18n::sprintf_str(tpl, &[tax]));
            }
        }
    }
    None
}

fn translate_route_descriptions(catalog: &wprs_i18n::MoCatalog, arr: &mut PhpArray) {
    let keys: Vec<Key> = arr.iter().map(|(k, _)| k.clone()).collect();
    for k in keys {
        let is_translatable = matches!(&k, Key::String(s) if s == b"description" || s == b"title");
        if let Some(val) = arr.get_mut(&k) {
            match val {
                Value::String(bytes) if is_translatable => {
                    if let Ok(s) = std::str::from_utf8(bytes)
                        && let Some(translated) = translate_rest_string(catalog, s)
                    {
                        *bytes = translated.into_bytes();
                    }
                }
                Value::Array(sub) => translate_route_descriptions(catalog, sub),
                _ => {}
            }
        }
    }
}

/// WP_REST_Server::get_data_for_routes over get_routes(), optionally limited
/// to one namespace's routes (array_intersect_key with $this->namespaces[$ns]).
fn data_for_routes<C: RestContext>(
    ctx: &mut C,
    namespace: Option<&str>,
) -> Result<Value, RestError> {
    require_unhooked(ctx, "rest_endpoints")?;
    require_unhooked(ctx, "rest_endpoints_description")?;
    require_unhooked(ctx, "rest_route_data")?;
    let loaded_locale = wprs_feeds::i18n::loaded_locale(ctx)?;
    let translate_desc = loaded_locale.locale != "en_US" && !loaded_locale.catalog.is_empty();
    let mut available = PhpArray::new();
    let all = route_data();
    let client_media = client_side_media_processing(ctx)?;
    let mut routes: Vec<&(String, serde_json::Value)> = Vec::new();
    for entry in &all.routes {
        routes.push(entry);
        if client_media && entry.0 == all.client_media_after {
            routes.extend(all.client_media.iter());
        }
    }
    for (route, data) in routes {
        if namespace.is_some_and(|ns| data["namespace"].as_str() != Some(ns)) {
            continue;
        }
        let Value::Array(mut data) = Value::from_json(data.clone()) else {
            return unsupported("non-array REST route data");
        };
        if translate_desc {
            translate_route_descriptions(&loaded_locale.catalog, &mut data);
        }
        if route.starts_with("/wp/v2/users") {
            add_user_locales(ctx, &mut data)?;
        }
        // preg_replace( '#\(\?P<(\w+?)>.*?\)#', '{$1}', $route ): only routes
        // without a named URL parameter get a self link.
        if !route.contains("(?P<") {
            let href = rest_url(ctx, route.as_bytes())?;
            data.insert(
                key("_links"),
                assoc(vec![(
                    "self",
                    list(vec![assoc(vec![("href", text(&href))])]),
                )]),
            );
        }
        available.insert(key(route), Value::Array(data));
    }
    Ok(Value::Array(available))
}

/// WP_REST_Users_Controller's `locale` schema enum is
/// array_merge( array( '', 'en_US' ), get_available_languages() ); the
/// generated data holds the part without installed languages.
fn add_user_locales<C: RestContext>(ctx: &mut C, data: &mut PhpArray) -> Result<(), RestError> {
    let Some(Value::Array(endpoints)) = data.get_mut(&key("endpoints")) else {
        return Ok(());
    };
    let mut languages: Option<Vec<Vec<u8>>> = None;
    let indexes: Vec<Key> = endpoints.iter().map(|(k, _)| k.clone()).collect();
    for index in indexes {
        let Some(Value::Array(endpoint)) = endpoints.get_mut(&index) else {
            continue;
        };
        let Some(Value::Array(args)) = endpoint.get_mut(&key("args")) else {
            continue;
        };
        let Some(Value::Array(locale)) = args.get_mut(&key("locale")) else {
            continue;
        };
        let Some(Value::Array(values)) = locale.get_mut(&key("enum")) else {
            continue;
        };
        if values.iter().count() != 2 {
            return unsupported("unexpected generated user locale enum");
        }
        if languages.is_none() {
            languages = Some(ctx.available_languages().map_err(RestError::Unsupported)?);
        }
        for language in languages.as_deref().unwrap_or_default() {
            let next = Key::Int(values.iter().count() as i64);
            values.insert(next, text(language));
        }
    }
    Ok(())
}

/// rest_is_field_included.
pub(crate) fn field_included(field: &[u8], fields: &[Vec<u8>]) -> bool {
    fields.iter().any(|accepted| {
        accepted == field
            || (accepted.starts_with(field) && accepted.get(field.len()) == Some(&b'.'))
            || (field.starts_with(accepted) && field.get(accepted.len()) == Some(&b'.'))
    })
}

/// wp_timezone_override_offset, the core `pre_option_gmt_offset` filter.
fn gmt_offset<C: RestContext>(ctx: &mut C) -> Result<Value, RestError> {
    require_unhooked(ctx, "pre_option_gmt_offset")?;
    require_unhooked(ctx, "option_gmt_offset")?;
    if let Value::String(zone) = wprs_options::get(ctx, "timezone_string", None)?
        && !zone.is_empty()
    {
        let Some(zone) = std::str::from_utf8(&zone)
            .ok()
            .and_then(|zone| zone.parse::<chrono_tz::Tz>().ok())
        else {
            return unsupported("REST index with an invalid timezone_string");
        };
        use chrono::{Offset, TimeZone};
        let now = wprs_auth::cookie::AuthContext::now(ctx);
        let Some(instant) = chrono::DateTime::from_timestamp(now, 0) else {
            return unsupported("REST index request time");
        };
        let seconds = zone
            .offset_from_utc_datetime(&instant.naive_utc())
            .fix()
            .local_minus_utc();
        let hours = (f64::from(seconds) / 3600.0 * 100.0).round() / 100.0;
        return Ok(Value::Float(hours));
    }
    Ok(wprs_options::get(ctx, "gmt_offset", None)?)
}

fn option_string<C: RestContext>(ctx: &mut C, name: &str) -> Result<Value, RestError> {
    Ok(wprs_options::get(ctx, name, None)?)
}

/// get_theme_mod( 'custom_logo', 0 ) with the site-logo block's core
/// _override_custom_logo_theme_mod filter.
fn site_logo_id<C: RestContext>(ctx: &mut C) -> Result<i64, RestError> {
    require_unhooked(ctx, "theme_mod_custom_logo")?;
    let site_logo = wprs_options::get(ctx, "site_logo", None)?;
    if !matches!(site_logo, Value::Bool(false)) {
        return Ok(site_logo.to_int());
    }
    let Value::String(stylesheet) = wprs_options::get(ctx, "stylesheet", None)? else {
        return unsupported("non-string stylesheet option");
    };
    let mods_name = format!("theme_mods_{}", String::from_utf8_lossy(&stylesheet));
    Ok(match wprs_options::get(ctx, &mods_name, None)? {
        Value::Array(mods) => mods.get(&key("custom_logo")).map_or(0, Value::to_int),
        _ => 0,
    })
}

/// WP_REST_Server::add_image_to_index.
fn add_image<C: RestContext>(
    ctx: &mut C,
    data: &mut PhpArray,
    links: &mut crate::Links,
    image_id: i64,
    name: &str,
) -> Result<(), RestError> {
    data.insert(key(name), Value::Int(image_id));
    if image_id != 0 {
        // rest_get_route_for_post( $image_id ).
        let p = ctx.table_prefix();
        let kind = ctx.query_column(&format!(
            "SELECT post_type FROM {p}posts WHERE ID = {image_id}"
        ))?;
        if kind.first().map(Vec::as_slice) != Some(b"attachment".as_slice()) {
            return unsupported("REST index images that are not attachments");
        }
        require_unhooked(ctx, "rest_route_for_post")?;
        let href = rest_url(ctx, format!("/wp/v2/media/{image_id}").as_bytes())?;
        add_link(
            links,
            "https://api.w.org/featuredmedia",
            href,
            vec![
                ("embeddable".into(), Value::Bool(true)),
                ("type".into(), text(name.as_bytes())),
            ],
        );
    }
    Ok(())
}

/// WP_REST_Server::add_site_icon_to_index.
fn add_site_icon<C: RestContext>(
    ctx: &mut C,
    data: &mut PhpArray,
    links: &mut crate::Links,
) -> Result<(), RestError> {
    let icon = wprs_options::get(ctx, "site_icon", None)?.to_int();
    add_image(ctx, data, links, icon, "site_icon")?;
    let url = wprs_theme::page::site_icon_url(ctx, 512)?;
    data.insert(key("site_icon_url"), text(&url));
    Ok(())
}

/// media.php::wp_is_client_side_media_processing_enabled for an HTTP request.
pub(crate) fn client_side_media_processing<C: RestContext>(ctx: &mut C) -> Result<bool, RestError> {
    require_unhooked(ctx, "wp_client_side_media_processing_enabled")?;
    let host = wprs_feeds::FeedContext::request_host(ctx);
    let host = host.split(|c| *c == b':').next().unwrap_or_default();
    let host = host.to_ascii_lowercase();
    Ok(host == b"localhost" || host.ends_with(b".localhost"))
}

/// WP_REST_Server::add_active_theme_link_to_index's capability checks:
/// switch_themes, manage_network_themes, edit_posts, then each REST post
/// type's edit_posts capability (edit_pages, edit_theme_options for the
/// core types).
fn should_add_active_theme_link<C: RestContext>(ctx: &mut C) -> Result<bool, RestError> {
    for cap in [
        b"switch_themes".as_slice(),
        b"manage_network_themes",
        b"edit_posts",
        b"edit_pages",
        b"edit_theme_options",
    ] {
        if crate::can(ctx, cap, &[])? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// WP_REST_Server::get_index.
pub(crate) fn get_index<C: RestContext>(ctx: &mut C, q: &Query) -> Outcome {
    require_english(ctx)?;
    require_view_context(q)?;
    require_unhooked(ctx, "rest_index")?;
    let mut data = PhpArray::new();
    for (name, option) in [
        ("name", "blogname"),
        ("description", "blogdescription"),
        ("url", "siteurl"),
    ] {
        let value = option_string(ctx, option)?;
        data.insert(key(name), value);
    }
    let home = wprs_feeds::links::home_url(ctx, b"", Value::Null)?;
    data.insert(key("home"), text(&home));
    let offset = gmt_offset(ctx)?;
    data.insert(key("gmt_offset"), offset);
    let zone = option_string(ctx, "timezone_string")?;
    data.insert(key("timezone_string"), zone);
    for name in ["page_for_posts", "page_on_front"] {
        let value = wprs_options::get(ctx, name, None)?.to_int();
        data.insert(key(name), Value::Int(value));
    }
    let show = option_string(ctx, "show_on_front")?;
    data.insert(key("show_on_front"), show);
    data.insert(
        key("namespaces"),
        list(
            route_data()
                .namespaces
                .iter()
                .map(|n| text(n.as_bytes()))
                .collect(),
        ),
    );
    // rest_add_application_passwords_to_index adds the authorization endpoint
    // when wp_is_application_passwords_available() is true.
    let mut authentication = PhpArray::new();
    if crate::application_passwords::available(ctx)? {
        let siteurl = match wprs_options::get(ctx, "siteurl", None)? {
            Value::String(s) => String::from_utf8_lossy(&s).trim_end_matches('/').to_owned(),
            _ => String::new(),
        };
        let auth_url = format!("{siteurl}/wp-admin/authorize-application.php");
        authentication.insert(
            key("application-passwords"),
            assoc(vec![(
                "endpoints",
                assoc(vec![("authorization", text(auth_url.as_bytes()))]),
            )]),
        );
    }
    data.insert(key("authentication"), Value::Array(authentication));
    let routes = data_for_routes(ctx, None)?;
    data.insert(key("routes"), routes);
    // Media processing settings for users who can upload files.
    if client_side_media_processing(ctx)? && crate::can(ctx, b"upload_files", &[])? {
        // Image sizes keyed by name for client-side media processing.
        require_unhooked(ctx, "intermediate_image_sizes")?;
        let mut sizes = PhpArray::new();
        for size in crate::media_writes::registered_subsizes(ctx)? {
            let crop = match size.crop {
                wprs_media::editor::Crop::None => Value::Bool(false),
                wprs_media::editor::Crop::Center => Value::Bool(true),
                wprs_media::editor::Crop::Position(x, y) => crate::list(vec![
                    Value::String(x.as_str().as_bytes().to_vec()),
                    Value::String(y.as_str().as_bytes().to_vec()),
                ]),
            };
            sizes.insert(
                key(&size.name),
                assoc(vec![
                    ("width", Value::Int(size.width)),
                    ("height", Value::Int(size.height)),
                    ("crop", crop),
                ]),
            );
        }
        data.insert(key("image_sizes"), Value::Array(sizes));
        for hook in [
            "big_image_size_threshold",
            "image_strip_meta",
            "image_max_bit_depth",
        ] {
            require_unhooked(ctx, hook)?;
        }
        data.insert(key("image_size_threshold"), Value::Int(2560));
        data.insert(key("image_strip_meta"), Value::Bool(true));
        data.insert(key("image_max_bit_depth"), Value::Int(16));
    }

    // $fields = wp_parse_list( $request['_fields'] ?? '' ).
    let mut fields: Vec<Vec<u8>> = match q.raw.get(&key("_fields")) {
        None => Vec::new(),
        Some(Value::String(s)) => s
            .split(|c| matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0c | 0x0b | b','))
            .filter(|p| !p.is_empty())
            .map(<[u8]>::to_vec)
            .collect(),
        Some(_) => return unsupported("non-string _fields on the REST index"),
    };
    if fields.is_empty() {
        fields.push(b"_links".to_vec());
    }
    if q.raw.get(&key("_embed")).is_some() {
        fields.push(b"_embedded".to_vec());
    }
    let mut response_links = crate::Links::new();
    if field_included(b"_links", &fields) || field_included(b"_embedded", &fields) {
        add_link(
            &mut response_links,
            "help",
            b"https://developer.wordpress.org/rest-api/".to_vec(),
            Vec::new(),
        );
        if should_add_active_theme_link(ctx)? {
            require_unhooked(ctx, "stylesheet")?;
            let Value::String(stylesheet) = wprs_options::get(ctx, "stylesheet", None)? else {
                return unsupported("non-string stylesheet option");
            };
            let href = rest_url(ctx, &[b"wp/v2/themes/".as_slice(), &stylesheet].concat())?;
            add_link(
                &mut response_links,
                "https://api.w.org/active-theme",
                href,
                Vec::new(),
            );
        }
        let logo = site_logo_id(ctx)?;
        add_image(ctx, &mut data, &mut response_links, logo, "site_logo")?;
        add_site_icon(ctx, &mut data, &mut response_links)?;
    } else {
        // The image links stay even when `_fields` does not name `_links`.
        if field_included(b"site_logo", &fields) {
            let logo = site_logo_id(ctx)?;
            add_image(ctx, &mut data, &mut response_links, logo, "site_logo")?;
        }
        if field_included(b"site_icon", &fields) || field_included(b"site_icon_url", &fields) {
            add_site_icon(ctx, &mut data, &mut response_links)?;
        }
    }
    let mut response = RestResponse::new(Value::Array(data));
    response.links = response_links;
    response.links_checked = true;
    Ok(Ok(response))
}

/// WP_REST_Server::get_namespace_index.
pub(crate) fn get_namespace_index<C: RestContext>(ctx: &mut C, route: &str, q: &Query) -> Outcome {
    require_english(ctx)?;
    require_view_context(q)?;
    require_unhooked(ctx, "rest_namespace_index")?;
    // $request['namespace']: a query value overrides the route default.
    let namespace = match q.raw.get(&key("namespace")) {
        None => route.trim_start_matches('/').to_string(),
        Some(Value::String(s)) => String::from_utf8_lossy(s).into_owned(),
        Some(Value::Int(n)) => n.to_string(),
        Some(_) => return unsupported("non-scalar REST namespace parameter"),
    };
    if !route_data().namespaces.contains(&namespace) {
        return Ok(Err(RestErrorResponse {
            code: "rest_invalid_namespace",
            message: "The specified namespace could not be found.",
            status: 404,
        }));
    }
    let routes = data_for_routes(ctx, Some(&namespace))?;
    let data = assoc(vec![
        ("namespace", text(namespace.as_bytes())),
        ("routes", routes),
    ]);
    let mut response = RestResponse::new(data);
    let up = rest_url(ctx, b"/")?;
    add_link(&mut response.links, "up", up, Vec::new());
    // No `_fields` check: the link is always output.
    response.links_checked = true;
    Ok(Ok(response))
}

/// The generated view-context data of one route (get_data_for_route
/// without `_links`), for the OPTIONS handler.
pub(crate) fn route_entry(route: &str) -> Option<&'static serde_json::Value> {
    route_data()
        .routes
        .iter()
        .find(|(r, _)| r == route)
        .map(|(_, data)| data)
}

/// The endpoint's registered enum from WP_REST_Controller::get_context_param.
pub(crate) fn context_enum(route: &str, method: &str) -> Option<Vec<&'static str>> {
    let endpoint = route_entry(route)?["endpoints"]
        .as_array()?
        .iter()
        .find(|entry| {
            entry["methods"]
                .as_array()
                .is_some_and(|methods| methods.iter().any(|registered| registered == method))
        })?;
    endpoint["args"]["context"]["enum"]
        .as_array()?
        .iter()
        .map(serde_json::Value::as_str)
        .collect()
}

pub(crate) fn require_english_descriptions<C: RestContext>(ctx: &mut C) -> Result<(), RestError> {
    require_english(ctx)
}

/// This module's REST handlers (see `crate::handlers`).
pub(crate) fn handlers<C: RestContext + 'static>() -> Vec<crate::handlers::Handler<C>> {
    use crate::handlers::{Handler, READABLE};
    let mut handlers = vec![Handler::new("/", READABLE, |ctx, c| {
        get_index(ctx, c.query)
    })];
    for route in NAMESPACE_ROUTES {
        handlers.push(Handler::new(route, READABLE, |ctx, c| {
            get_namespace_index(ctx, c.route, c.query)
        }));
    }
    handlers
}
