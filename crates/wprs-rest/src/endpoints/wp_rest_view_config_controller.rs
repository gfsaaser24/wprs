//! WP_REST_View_Config_Controller (`/wp/v2/view-config`): the DataViews
//! configuration of an entity. wp_get_entity_view_config() depends only on
//! registrations and translations, so the reference's responses are bundled
//! (harness/php/view-config-data.php); other kinds take the generic default.
use crate::{
    Outcome, RestContext, RestError, RestErrorResponse, RestResponse, can, require_unhooked,
    unsupported,
};
use std::sync::OnceLock;
use wprs_php::{Key, PhpArray, Value};

fn data() -> &'static serde_json::Value {
    static DATA: OnceLock<serde_json::Value> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/view-config.json"))
            .expect("pinned view config data")
    })
}

fn entity(kind: &[u8], name: &[u8]) -> Option<&'static serde_json::Value> {
    data()["entities"].as_array()?.iter().find_map(|e| {
        (e["kind"].as_str()?.as_bytes() == kind && e["name"].as_str()?.as_bytes() == name)
            .then(|| &e["response"])
    })
}

/// The JSON response as PHP values: empty objects stay stdClass objects
/// (cast_empty_objects), other objects become associative arrays.
fn value(json: &serde_json::Value) -> Value {
    match json {
        serde_json::Value::Object(map) if map.is_empty() => Value::Object {
            class: "stdClass".into(),
            properties: PhpArray::new(),
        },
        serde_json::Value::Object(map) => {
            let mut array = PhpArray::new();
            for (k, v) in map {
                array.insert(Key::from_bytes(k.as_bytes().to_vec()), value(v));
            }
            Value::Array(array)
        }
        serde_json::Value::Array(items) => {
            let mut array = PhpArray::new();
            for (i, v) in items.iter().enumerate() {
                array.insert(Key::Int(i as i64), value(v));
            }
            Value::Array(array)
        }
        other => Value::from_json(other.clone()),
    }
}

fn param<'a>(q: &'a crate::params::Query, name: &str) -> Result<&'a [u8], RestError> {
    match q.raw.get(&Key::from_bytes(name.as_bytes().to_vec())) {
        Some(Value::String(s)) => Ok(s),
        _ => unsupported(format!("view-config requests without a string {name}")),
    }
}

/// get_items_permissions_check with get_required_capability.
pub(crate) fn permission<C: RestContext>(
    ctx: &mut C,
    q: &crate::params::Query,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    // rest_send_allow_header also runs this for requests missing an
    // argument: a missing value is null.
    let optional = |name: &str| -> Result<Option<&[u8]>, RestError> {
        match q.raw.get(&Key::from_bytes(name.as_bytes().to_vec())) {
            None => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.as_slice())),
            Some(_) => unsupported(format!("view-config requests with a non-string {name}")),
        }
    };
    let kind = optional("kind")?.unwrap_or_default();
    // A null name resolves no post type or taxonomy; the other kinds ignore it.
    let name = match optional("name")? {
        Some(name) => name,
        None if matches!(kind, b"postType" | b"taxonomy") => {
            return Ok(Err(RestErrorResponse {
                code: "rest_view_config_invalid_entity",
                message: "Invalid entity kind or name.",
                status: 404,
            }));
        }
        None => b"",
    };
    let capability = match kind {
        b"postType" => match entity(kind, name) {
            Some(_) => {
                let name = String::from_utf8_lossy(name);
                let Some(args) = crate::type_objects::post_type_args(&name) else {
                    return unsupported(format!("post type caps of {name}"));
                };
                Some(crate::type_objects::edit_posts_cap(args))
            }
            None => None,
        },
        b"taxonomy" => match entity(kind, name) {
            Some(_) => wprs_auth::capabilities::TAXONOMIES
                .iter()
                .find(|(t, _)| t.as_bytes() == name)
                .map(|(_, caps)| caps[0].to_string()),
            None => None,
        },
        b"root" => Some("manage_options".to_string()),
        _ => Some("edit_posts".to_string()),
    };
    let Some(capability) = capability else {
        return Ok(Err(RestErrorResponse {
            code: "rest_view_config_invalid_entity",
            message: "Invalid entity kind or name.",
            status: 404,
        }));
    };
    if !can(ctx, capability.as_bytes(), &[])? {
        return Ok(Err(RestErrorResponse {
            code: "rest_cannot_read",
            message: "Sorry, you are not allowed to read view config.",
            status: crate::auth_required_code(ctx),
        }));
    }
    Ok(Ok(()))
}

/// get_items.
pub(crate) fn get_items<C: RestContext>(ctx: &mut C, q: &crate::params::Query) -> Outcome {
    let kind = param(q, "kind")?.to_vec();
    let name = param(q, "name")?.to_vec();
    let hook = format!(
        "get_entity_view_config_{}_{}",
        String::from_utf8_lossy(&kind),
        String::from_utf8_lossy(&name)
    )
    .to_lowercase();
    // Core's own callbacks are part of the bundled data; others refuse.
    if entity(&kind, &name).is_none() || !matches!(kind.as_slice(), b"postType") {
        require_unhooked(ctx, &hook)?;
    }
    let response = match entity(&kind, &name) {
        Some(response) => value(response),
        None => {
            let mut generic = data()["generic"].clone();
            generic["kind"] = serde_json::Value::String(String::from_utf8_lossy(&kind).into());
            generic["name"] = serde_json::Value::String(String::from_utf8_lossy(&name).into());
            value(&generic)
        }
    };
    Ok(Ok(RestResponse::new(response)))
}

/// This module's REST handlers (see `crate::handlers`).
pub(crate) fn handlers<C: RestContext + 'static>() -> Vec<crate::handlers::Handler<C>> {
    use crate::handlers::{Handler, READABLE};
    vec![Handler::new("/wp/v2/view-config", READABLE, |ctx, c| {
        get_items(ctx, c.query)
    })]
}

/// The argument check of each endpoint: `kind` and `name` are required.
pub(crate) fn validators<C: RestContext>() -> Vec<crate::handlers::Validator<C>> {
    use crate::handlers::{READABLE, Validator, missing_params_response};
    vec![Validator::new("/wp/v2/view-config", READABLE, |_, v| {
        let missing: Vec<&str> = ["kind", "name"]
            .into_iter()
            .filter(|name| {
                v.args
                    .get(&Key::from_bytes(name.as_bytes().to_vec()))
                    .is_none()
            })
            .collect();
        Ok((!missing.is_empty()).then(|| missing_params_response(&missing)))
    })]
}

/// The permission_callback of each endpoint.
pub(crate) fn permissions<C: RestContext>() -> Vec<crate::handlers::Permission<C>> {
    use crate::handlers::{Permission, READABLE};
    vec![Permission::new("/wp/v2/view-config", READABLE, |ctx, c| {
        permission(ctx, c.query)
    })]
}
