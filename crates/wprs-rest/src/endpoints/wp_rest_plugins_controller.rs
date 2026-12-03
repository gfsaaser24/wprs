//! WP_REST_Plugins_Controller for the compiled-in plugin model (SPEC §2.3).
use crate::handlers::{self, Check, Handler, Permission, Verdict};
use crate::params::{self, Arg, Invalid};
use crate::{
    Matched, Outcome, RestContext, RestError, RestErrorResponse, RestResponse, assoc,
    auth_required_code, can, list, require_unhooked, text,
};
use wprs_php::{Key, PhpArray, Value};
use wprs_theme::classic::hierarchy::{normalize_path, validate_file};

pub(crate) const COLLECTION: &str = "/wp/v2/plugins";
const ITEM: &str = r"/wp/v2/plugins/(?P<plugin>[^.\/]+(?:\/[^.\/]+)?)";
const MANAGE: &str = "Sorry, you are not allowed to manage plugins for this site.";
const STATES: &[&str] = &["inactive", "active"];
const SLUG_PATTERN: &str = r"[\w\-]+";

pub(crate) fn is_route(route: &str) -> bool {
    matches!(route, COLLECTION | ITEM)
}

pub(crate) fn args(route: &str, method: &str) -> Option<Vec<(&'static str, Arg)>> {
    match (route, method) {
        (COLLECTION, "POST") => Some(vec![
            ("slug", Arg::PluginSlug),
            ("status", Arg::PluginStatus),
        ]),
        (COLLECTION, _) => Some(vec![
            ("context", Arg::Context),
            ("search", Arg::Text),
            ("status", Arg::EnumList(STATES)),
        ]),
        (ITEM, _) => {
            let mut args = vec![("context", Arg::Context), ("plugin", Arg::PluginPath)];
            if matches!(method, "POST" | "PUT" | "PATCH") {
                args.push(("status", Arg::PluginStatus));
            }
            Some(args)
        }
        _ => None,
    }
}

fn plugin_arg<'a>(args: &'a PhpArray, matched: &'a Matched) -> Option<&'a [u8]> {
    match args.get(&Key::from_bytes(b"plugin".to_vec())) {
        None | Some(Value::Null) => matched.param("plugin"),
        Some(Value::String(file)) => Some(file),
        _ => None,
    }
}

fn basename(file: &[u8]) -> Vec<u8> {
    let normalized = normalize_path(file);
    let start = normalized.iter().position(|&byte| byte != b'/');
    let end = normalized.iter().rposition(|&byte| byte != b'/');
    start
        .zip(end)
        .map_or_else(Vec::new, |(start, end)| normalized[start..=end].to_vec())
}

pub(crate) fn path_error(value: &Value) -> Option<Invalid> {
    match value {
        Value::Null => None,
        Value::String(file)
            if std::str::from_utf8(file).is_ok()
                && file.iter().any(|byte| !matches!(byte, b'.' | b'/'))
                && validate_file(&basename(file)) == 0 =>
        {
            None
        }
        _ => Some(Invalid::plain("plugin", "Invalid parameter.")),
    }
}

pub(crate) fn slug_error(value: &Value) -> Option<Invalid> {
    let Value::String(slug) = value else {
        return Some(params::invalid_string("slug"));
    };
    // The schema pattern is unanchored.
    if matches!(
        wprs_php::pcre::preg_match(format!("#{SLUG_PATTERN}#u").as_bytes(), slug),
        Ok(Some(_))
    ) {
        return None;
    }
    Some(Invalid {
        name: "slug",
        code: "rest_invalid_pattern",
        message: format!("slug does not match pattern {SLUG_PATTERN}."),
        data: Value::Null,
    })
}

pub(crate) fn status_error(value: &Value) -> Option<Invalid> {
    params::string_enum_error("status", value, STATES)
}

fn not_found() -> RestErrorResponse {
    RestErrorResponse {
        code: "rest_plugin_not_found",
        message: "Plugin not found.",
        status: 404,
    }
}

fn denied<C: RestContext>(ctx: &C, code: &'static str, message: &'static str) -> RestErrorResponse {
    RestErrorResponse {
        code,
        message,
        status: auth_required_code(ctx),
    }
}

fn list_permission<C: RestContext>(ctx: &mut C, _: &Check<'_>) -> Verdict {
    if !can(ctx, b"activate_plugins", &[])? {
        return Ok(Err(denied(ctx, "rest_cannot_view_plugins", MANAGE)));
    }
    Ok(Ok(()))
}

fn create_permission<C: RestContext>(ctx: &mut C, request: &Check<'_>) -> Verdict {
    if !can(ctx, b"install_plugins", &[])? {
        return Ok(Err(denied(
            ctx,
            "rest_cannot_install_plugin",
            "Sorry, you are not allowed to install plugins on this site.",
        )));
    }
    if matches!(request.args.get(&Key::from_bytes(b"status".to_vec())), Some(Value::String(status)) if status == b"active")
        && !can(ctx, b"activate_plugins", &[])?
    {
        return Ok(Err(denied(
            ctx,
            "rest_cannot_activate_plugin",
            "Sorry, you are not allowed to activate plugins.",
        )));
    }
    Ok(Ok(()))
}

fn item_permission<C: RestContext>(
    ctx: &mut C,
    request: &Check<'_>,
    read: bool,
    delete: bool,
) -> Verdict {
    if !can(ctx, b"activate_plugins", &[])? {
        let code = if read {
            "rest_cannot_view_plugin"
        } else {
            "rest_cannot_manage_plugins"
        };
        return Ok(Err(denied(ctx, code, MANAGE)));
    }
    if delete && !can(ctx, b"delete_plugins", &[])? {
        return Ok(Err(denied(
            ctx,
            "rest_cannot_manage_plugins",
            "Sorry, you are not allowed to delete plugins for this site.",
        )));
    }
    if ctx.has_compiled_plugins() {
        return crate::unsupported("managing compiled Rust plugins");
    }
    let args = if request.args.is_empty() {
        &request.query.raw
    } else {
        request.args
    };
    let Some(file) = plugin_arg(args, request.matched) else {
        return Ok(Err(not_found()));
    };
    let file = crate::string_of(
        wprs_formatting::text::sanitize_text_field(ctx, text(&[file, b".php"].concat()))
            .map_err(|error| RestError::Unsupported(error.to_string()))?,
        "the sanitized plugin name",
    )?;
    if basename(&file) != b"index.php" {
        return Ok(Err(not_found()));
    }
    Ok(Ok(()))
}

fn get_items<C: RestContext>(ctx: &mut C, _: &handlers::Call<'_>) -> Outcome {
    require_unhooked(ctx, "extra_plugin_headers")?;
    if ctx.has_compiled_plugins() {
        return crate::unsupported("listing compiled Rust plugins");
    }
    Ok(Ok(RestResponse::new(list(vec![]))))
}

fn get_item<C: RestContext>(ctx: &mut C, _: &handlers::Call<'_>) -> Outcome {
    // The reference's index.php exists but has no plugin header.
    require_unhooked(ctx, "extra_plugin_headers")?;
    Ok(Err(not_found()))
}

fn create_item<C: RestContext>(ctx: &mut C, request: &handlers::Call<'_>) -> Outcome {
    for hook in ["plugins_api_args", "plugins_api", "plugins_api_result"] {
        require_unhooked(ctx, hook)?;
    }
    // SPEC §6.21 keeps the directory offline. Match plugins_api() after its
    // outbound request fails, before the upgrader touches the filesystem.
    let Some(slug @ Value::String(_)) = request.args.get(&Key::from_bytes(b"slug".to_vec())) else {
        return crate::unsupported("REST plugin installation without a validated slug");
    };
    let user = wprs_auth::capabilities::CapabilityContext::current_user_id(ctx);
    let user = i64::try_from(user).map_err(|error| RestError::Unsupported(error.to_string()))?;
    let locale = crate::users::user_locale(ctx, user)?;
    let Value::Array(args) = assoc(vec![
        ("action", text(b"plugin_information")),
        (
            "request",
            assoc(vec![
                ("slug", slug.clone()),
                (
                    "fields",
                    assoc(vec![
                        ("sections", Value::Bool(false)),
                        ("language_packs", Value::Bool(true)),
                    ]),
                ),
                ("locale", Value::String(locale)),
                ("wp_version", text(b"7.1")),
            ]),
        ),
    ]) else {
        unreachable!()
    };
    let query = wprs_formatting::query_arg::build_query(&args)
        .map_err(|error| RestError::Unsupported(error.to_string()))?;
    let additional = [
        b"User has blocked requests through HTTP to the URL: http://api.wordpress.org/plugins/info/1.2/?".as_slice(),
        &query,
        b".",
    ]
    .concat();
    let mut response = RestResponse::new(assoc(vec![
        ("code", text(b"plugins_api_failed")),
        ("message", text(b"An unexpected error occurred. Something may be wrong with WordPress.org or this server&#8217;s configuration. If you continue to have problems, please try the <a href=\"https://wordpress.org/support/forums/\">support forums</a>.")),
        ("data", assoc(vec![("status", Value::Int(500))])),
        ("additional_data", list(vec![Value::String(additional)])),
    ]));
    response.status = 500;
    Ok(Ok(response))
}

pub(crate) fn handlers<C: RestContext>() -> Vec<Handler<C>> {
    vec![
        Handler::new(COLLECTION, handlers::READABLE, get_items::<C>),
        Handler::new(COLLECTION, handlers::CREATABLE, create_item::<C>),
        Handler::new(ITEM, handlers::READABLE, get_item::<C>),
        Handler::new(ITEM, handlers::EDITABLE, get_item::<C>),
        Handler::new(ITEM, handlers::DELETABLE, get_item::<C>),
    ]
}

pub(crate) fn permissions<C: RestContext>() -> Vec<Permission<C>> {
    vec![
        Permission::new(COLLECTION, handlers::READABLE, list_permission::<C>),
        Permission::new(COLLECTION, handlers::CREATABLE, create_permission::<C>),
        Permission::new(ITEM, handlers::READABLE, |ctx, req| {
            item_permission(ctx, req, true, false)
        }),
        Permission::new(ITEM, handlers::EDITABLE, |ctx, req| {
            item_permission(ctx, req, false, false)
        }),
        Permission::new(ITEM, handlers::DELETABLE, |ctx, req| {
            item_permission(ctx, req, false, true)
        }),
    ]
}
