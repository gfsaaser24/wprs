//! Permission callbacks of controllers whose handlers are not ported.
//!
//! Every one of these checks a capability that a logged-out request lacks, so
//! the response is the controller's WP_Error with rest_authorization_required_code().
//! A request that passes the check reaches a handler that is `Unsupported`.
use crate::{RestContext, RestError, RestErrorResponse, auth_required_code, can};

type Check = Result<Result<(), RestErrorResponse>, RestError>;

fn require<C: RestContext>(
    ctx: &mut C,
    caps: &[&[u8]],
    code: &'static str,
    message: &'static str,
) -> Check {
    for cap in caps {
        if !can(ctx, cap, &[])? {
            return Ok(Err(RestErrorResponse {
                code,
                message,
                status: auth_required_code(ctx),
            }));
        }
    }
    Ok(Ok(()))
}

/// The edit_posts check shared by the pattern directory controller.
/// Only logged-out requests reach these controllers, so they lack the edit
/// capability of every REST post type unless a capability filter adds it.
fn edit_posts<C: RestContext>(ctx: &mut C, code: &'static str, message: &'static str) -> Check {
    require(ctx, &[b"edit_posts"], code, message)
}

/// The permission_callback of a gated route, or None when the route is not in this module.
fn rule(route: &str, method: &str) -> Option<Rule> {
    Some(match (route, method) {
        ("/wp/v2/pattern-directory/patterns", "GET") => Rule::EditPosts(
            "rest_pattern_directory_cannot_view",
            "Sorry, you are not allowed to browse the local block pattern directory.",
        ),
        ("/wp/v2/block-directory/search", "GET") => Rule::Require(
            &[b"install_plugins", b"activate_plugins"],
            "rest_block_directory_cannot_view",
            "Sorry, you are not allowed to browse the block directory.",
        ),
        ("/wp-block-editor/v1/export", "GET") => Rule::Require(
            &[b"export"],
            "rest_cannot_export_templates",
            "Sorry, you are not allowed to export templates and template parts.",
        ),
        (
            "/wp-abilities/v1/categories"
            | "/wp-abilities/v1/abilities"
            | r#"/wp-abilities/v1/categories/(?P<slug>[a-z0-9]+(?:-[a-z0-9]+)*)"#
            | r#"/wp-abilities/v1/abilities/(?P<name>[a-zA-Z0-9\-\/]+)"#,
            "GET",
        ) => Rule::Read,
        _ => return None,
    })
}

/// Every gated route whose handler was previously stubbed has now been ported.
pub(crate) fn handlers<C: RestContext + 'static>() -> Vec<crate::handlers::Handler<C>> {
    Vec::new()
}

/// What a gated route's permission_callback checks.
enum Rule {
    /// [`edit_posts`] with the controller's error.
    EditPosts(&'static str, &'static str),
    /// Every capability, else the controller's error.
    Require(&'static [&'static [u8]], &'static str, &'static str),
    /// The abilities read check (`read`; a bool false becomes rest_forbidden).
    Read,
}

fn check<C: RestContext>(ctx: &mut C, c: &crate::handlers::Check<'_>, method: &str) -> Check {
    let Some(rule) = rule(c.route, method) else {
        return crate::unsupported(format!("REST route {method} {}", c.route));
    };
    match rule {
        Rule::EditPosts(code, message) => edit_posts(ctx, code, message),
        Rule::Require(caps, code, message) => require(ctx, caps, code, message),
        Rule::Read => {
            if can(ctx, b"read", &[])? {
                Ok(Ok(()))
            } else {
                let mut error = crate::forbidden();
                error.status = auth_required_code(ctx);
                Ok(Err(error))
            }
        }
    }
}

/// The permission_callback of every gated route and method (see
/// `crate::handlers`): the routes of the reference's route table that
/// [`rule`] covers.
pub(crate) fn permissions<C: RestContext>() -> Vec<crate::handlers::Permission<C>> {
    use crate::handlers::{Permission, PermissionCallback};
    fn callback<C: RestContext>(method: &str) -> Option<PermissionCallback<C>> {
        Some(match method {
            "GET" => |ctx, c| check(ctx, c, "GET"),
            "POST" => |ctx, c| check(ctx, c, "POST"),
            "PUT" => |ctx, c| check(ctx, c, "PUT"),
            "PATCH" => |ctx, c| check(ctx, c, "PATCH"),
            "DELETE" => |ctx, c| check(ctx, c, "DELETE"),
            _ => return None,
        })
    }
    let mut out = Vec::new();
    for (route, methods) in crate::routes::ROUTES {
        for (i, method) in methods.iter().enumerate() {
            if rule(route, method).is_some()
                && let Some(callback) = callback::<C>(method)
            {
                out.push(Permission::new(route, &methods[i..=i], callback));
            }
        }
    }
    out
}

/// Whether `context=edit` is accepted on a gated route: every one of these
/// checks a capability a logged-out request lacks (the permission callback
/// does not read the context), and a logged-in request reaches a handler that
/// is `Unsupported`.
pub(crate) fn edit_context(route: &str) -> bool {
    matches!(
        route,
        "/wp/v2/plugins"
            | "/wp-abilities/v1/categories"
            | "/wp-abilities/v1/abilities"
            | "/wp/v2/pattern-directory/patterns"
    ) || route.starts_with("/wp/v2/plugins/")
        || crate::application_passwords::is_route(route)
}

/// The registered argument names of a gated route whose validation is not
/// ported (the others are in `params::gated_args`); a request that supplies
/// one is `Unsupported`.
pub(crate) fn unported_args(route: &str) -> Option<&'static [&'static str]> {
    Some(match route {
        "/wp-block-editor/v1/export" => &[],
        // The item route registers `name` only (the URL's); `input` of /run
        // accepts every JSON type.
        r if r.starts_with("/wp-abilities/v1/abilities/") => &[],
        _ => return None,
    })
}

/// Required arguments (has_valid_params reports a missing one before the
/// permission callback runs).
pub(crate) fn required_args(route: &str, method: &str) -> &'static [&'static str] {
    match (route, method) {
        ("/wp/v2/block-directory/search", "GET") => &["term"],
        ("/wp/v2/menus" | "/wp/v2/wp_pattern_category", "POST") => &["name"],
        (crate::application_passwords::COLLECTION, "POST") => &["name"],
        (r"/wp/v2/media/(?P<id>[\d]+)/edit", "POST") => &["src"],
        _ => &[],
    }
}
