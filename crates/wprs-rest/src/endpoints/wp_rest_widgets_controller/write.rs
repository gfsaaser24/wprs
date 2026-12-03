//! WP_REST_Widgets_Controller::create_item(), update_item() and save_widget()
//! for the block widget (`WP_Widget_Block`, id_base `block`), plus moving any
//! core widget to another sidebar.
//!
//! The other core classes' update() methods are not ported: saving an
//! instance or form data for them raises Unsupported. An id_base that no
//! class registers answers with the controller's 400 errors.
use crate::handlers::{self, Handler, Validate, Validator};
use crate::params::{Invalid, invalid_response};
use crate::sidebars::{CORE_WIDGETS, registered_widget_ids, retrieve_widgets};
use crate::widgets::{assign_widget_to_sidebar, find_widgets_sidebar, parse_widget_id, prepare};
use crate::{
    Matched, Outcome, RestContext, RestError, RestErrorResponse, RestResponse, assoc,
    require_unhooked, text,
};
use wprs_php::{Key, PhpArray, Value};

pub(crate) const COLLECTION: &str = "/wp/v2/widgets";
pub(crate) const ITEM: &str = r#"/wp/v2/widgets/(?P<id>[\w\-]+)"#;

fn unsupported<T>(part: impl Into<String>) -> Result<T, RestError> {
    Err(RestError::Unsupported(part.into()))
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

/// A request argument, null counting as absent (WP_REST_Request::offsetGet
/// skips null values).
fn arg<'a>(args: &'a PhpArray, name: &str) -> Option<&'a Value> {
    match args.get(&key(name)) {
        None | Some(Value::Null) => None,
        Some(value) => Some(value),
    }
}

fn invalid_type(name: &'static str, expected: &str) -> Invalid {
    Invalid {
        name,
        code: "rest_invalid_type",
        message: format!("{name} is not of type {expected}."),
        data: assoc(vec![("param", text(name.as_bytes()))]),
    }
}

/// The argument checks of the create and update endpoints, in the schema's
/// order: id, id_base, sidebar, instance, form_data.
fn validate_body<C: RestContext>(
    _: &mut C,
    request: &Validate<'_>,
) -> Result<Option<RestResponse>, RestError> {
    let mut invalid = Vec::new();
    for name in ["id_base", "sidebar"] {
        if let Some(value) = arg(request.args, name)
            && !matches!(value, Value::String(_))
        {
            invalid.push(invalid_type(name, "string"));
        }
    }
    match arg(request.args, "instance") {
        None => {}
        Some(Value::String(s)) if s.is_empty() => {}
        Some(Value::Array(instance)) => {
            for name in ["encoded", "hash"] {
                if let Some(value) = instance.get(&key(name))
                    && !matches!(value, Value::String(_) | Value::Null)
                {
                    return unsupported("a non-string widget instance encoded or hash");
                }
            }
            if let Some(raw) = instance.get(&key("raw"))
                && !matches!(raw, Value::Array(_) | Value::Null)
            {
                return unsupported("a non-object widget instance raw");
            }
        }
        Some(_) => invalid.push(invalid_type("instance", "object")),
    }
    if let Some(value) = arg(request.args, "form_data")
        && !matches!(value, Value::String(_))
    {
        invalid.push(invalid_type("form_data", "string"));
    }
    Ok((!invalid.is_empty()).then(|| invalid_response(invalid)))
}

fn error(code: &'static str, message: &'static str, status: u16) -> RestErrorResponse {
    RestErrorResponse {
        code,
        message,
        status,
    }
}

/// base64_decode( $data ) without strict mode.
fn base64_decode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for &byte in data {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => continue,
        };
        acc = (acc << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

/// unserialize() of a signed widget instance: an array, or Unsupported.
fn unserialize_strings(data: &[u8]) -> Result<PhpArray, RestError> {
    match wprs_php::storage::php_unserialize(data) {
        Ok(Value::Array(instance)) => Ok(instance),
        _ => unsupported("an encoded widget instance that is not an array"),
    }
}

/// `hash_equals( wp_hash( $serialized ), $hash )` and unserialize() of a
/// signed instance; None when the hash does not match.
pub(crate) fn decode_signed<C: RestContext>(
    ctx: &mut C,
    encoded: &[u8],
    hash: &[u8],
) -> Result<Option<PhpArray>, RestError> {
    let serialized = base64_decode(encoded);
    let expected = wprs_auth::cookie::wp_hash(ctx, &serialized, "auth")
        .map_err(|e| RestError::Unsupported(e.to_string()))?;
    let equal = expected.len() == hash.len()
        && expected
            .bytes()
            .zip(hash.iter())
            .fold(0, |acc, (a, b)| acc | (a ^ b))
            == 0;
    if !equal {
        return Ok(None);
    }
    unserialize_strings(&serialized).map(Some)
}

/// WP_Widget::get_settings() for an existing option.
fn load_settings<C: RestContext>(ctx: &mut C, option: &str) -> Result<PhpArray, RestError> {
    let mut settings = match wprs_options::get(ctx, option, None)? {
        Value::Bool(false) => return unsupported(format!("the missing {option} option")),
        Value::Array(settings) => settings,
        _ => PhpArray::new(),
    };
    if !settings.is_empty() && settings.get(&key("_multiwidget")).is_none() {
        return unsupported("wp_convert_widget_settings()");
    }
    settings.remove(&key("_multiwidget"));
    settings.remove(&key("__i__"));
    Ok(settings)
}

/// next_widget_id_number( $id_base ): one above the highest registered
/// `<id_base>-<n>`, at least 2.
fn next_widget_id_number<C: RestContext>(ctx: &mut C, id_base: &[u8]) -> Result<i64, RestError> {
    let mut number = 1;
    let prefix = [id_base, b"-"].concat();
    for id in registered_widget_ids(ctx)? {
        if let Some(rest) = id.strip_prefix(prefix.as_slice())
            && !rest.is_empty()
            && rest.iter().all(u8::is_ascii_digit)
        {
            number = number.max(Value::String(rest.to_vec()).to_int());
        }
    }
    Ok(number + 1)
}

/// Widget ids registered by `_register_one()` without being saved.
#[derive(Debug, Default)]
pub(crate) struct PendingWidgets(pub(crate) Vec<Vec<u8>>);

/// What save_widget() does with the request arguments.
enum Saved {
    /// A WP_Error.
    Error(RestErrorResponse),
    /// The widget id the form saved.
    Id(Vec<u8>),
}

/// save_widget() for a widget with id `existing`, or a new one of `id_base`.
fn save_widget<C: RestContext>(
    ctx: &mut C,
    args: &PhpArray,
    existing: Option<&[u8]>,
    sidebar_id: &[u8],
) -> Result<Saved, RestError> {
    let (id, id_base, number, is_class) = if let Some(id) = existing {
        let (id_base, number) = parse_widget_id(id);
        let is_class = CORE_WIDGETS.iter().any(|(b, _, _)| b.as_bytes() == id_base);
        (id.to_vec(), id_base, number, is_class)
    } else {
        let id_base = match arg(args, "id_base") {
            Some(Value::String(base)) if Value::String(base.clone()).to_bool() => base.clone(),
            _ => {
                return Ok(Saved::Error(error(
                    "rest_invalid_widget",
                    "Widget type (id_base) is required.",
                    400,
                )));
            }
        };
        let is_class = CORE_WIDGETS.iter().any(|(b, _, _)| b.as_bytes() == id_base);
        if is_class {
            let number = next_widget_id_number(ctx, &id_base)?;
            let id = [id_base.as_slice(), b"-", number.to_string().as_bytes()].concat();
            (id, id_base, Some(number), true)
        } else {
            (id_base.clone(), id_base, None, false)
        }
    };
    // $wp_registered_widget_updates: one entry per core widget class.
    if !is_class {
        return Ok(Saved::Error(error(
            "rest_invalid_widget",
            "The provided widget type (id_base) cannot be updated.",
            400,
        )));
    }
    if !crate::widget_update::ported(&id_base) {
        return unsupported("saving widgets of this core class");
    }
    let Some(number) = number else {
        return unsupported("saving a block widget without a number");
    };
    // The number the instance is saved under: the widget's own, except for
    // form_data, which names its own (WP_Widget::update_callback()).
    let mut save_number = number;
    let new_instance = if let Some(instance) = arg(args, "instance") {
        let instance = match instance {
            Value::Array(instance) => instance,
            _ => {
                return Ok(Saved::Error(error(
                    "rest_invalid_widget",
                    "The provided instance is invalid. Must contain raw OR encoded and hash.",
                    400,
                )));
            }
        };
        if let Some(raw) = arg(instance, "raw") {
            // show_instance_in_rest: true for the block widget.
            match raw {
                Value::Array(raw) => raw.clone(),
                _ => return unsupported("a non-array raw widget instance"),
            }
        } else if let (Some(Value::String(encoded)), Some(Value::String(hash))) =
            (arg(instance, "encoded"), arg(instance, "hash"))
        {
            match decode_signed(ctx, encoded, hash)? {
                Some(instance) => instance,
                None => {
                    return Ok(Saved::Error(error(
                        "rest_invalid_widget",
                        "The provided instance is malformed.",
                        400,
                    )));
                }
            }
        } else {
            return Ok(Saved::Error(error(
                "rest_invalid_widget",
                "The provided instance is invalid. Must contain raw OR encoded and hash.",
                400,
            )));
        }
    } else if let Some(form_data) = arg(args, "form_data") {
        let form = wprs_php::functions::parse_str_arrays(match form_data {
            Value::String(form) => form,
            _ => return unsupported("non-string form_data"),
        });
        require_unhooked(ctx, "wp_parse_str")?;
        for name in [
            "delete_widget",
            "the-widget-id",
            "id_base",
            "multi_number",
            "widget_number",
        ] {
            if form.get(&key(name)).is_some() {
                return unsupported(format!("form_data carrying {name}"));
            }
        }
        // update_callback() runs only for `widget-<id_base>`, once, for the
        // first instance; its key must be the widget's number.
        let posted_key = format!("widget-{}", String::from_utf8_lossy(&id_base));
        let Some(Value::Array(posted)) = form.get(&key(&posted_key)) else {
            return unsupported("widget form_data without its widget-<id_base> array");
        };
        let mut first = posted.iter();
        match first.next() {
            Some((Key::Int(n), Value::Array(instance))) => {
                save_number = *n;
                instance.clone()
            }
            _ => return unsupported("widget form_data with a non-integer number"),
        }
    } else {
        return unsupported("saving a block widget without an instance or form_data");
    };
    let _ = sidebar_id;
    require_unhooked(ctx, "widget_update_callback")?;
    let option = format!("widget_{}", String::from_utf8_lossy(&id_base));
    let mut settings = load_settings(ctx, &option)?;
    let old_instance = match settings.get(&Key::Int(save_number)) {
        None => PhpArray::new(),
        Some(Value::Array(old)) => old.clone(),
        Some(_) => return unsupported("a non-array widget instance"),
    };
    let instance = crate::widget_update::update(ctx, &id_base, &new_instance, old_instance)?;
    settings.insert(Key::Int(save_number), Value::Array(instance));
    // save_settings(): _multiwidget goes last.
    settings.insert(key("_multiwidget"), Value::Int(1));
    wprs_options::update(ctx, &option, Value::Array(settings), &Value::Null)?;
    // $widget_object->_register_one( $number ): registers for the rest of
    // the request, saved or not.
    let pending = &mut ctx.theme_state().features.get_mut::<PendingWidgets>().0;
    if !pending.contains(&id) {
        pending.push(id.clone());
    }
    require_unhooked(ctx, "rest_after_save_widget")?;
    Ok(Saved::Id(id))
}

/// WP_REST_Widgets_Controller::create_item().
pub(crate) fn create_item<C: RestContext + 'static>(ctx: &mut C, args: &PhpArray) -> Outcome {
    if args.get(&key("id")).is_some() {
        return unsupported("an id in a widget create request");
    }
    let sidebar_id = match arg(args, "sidebar") {
        Some(Value::String(sidebar)) => sidebar.clone(),
        _ => b"wp_inactive_widgets".to_vec(),
    };
    let widget_id = match save_widget(ctx, args, None, &sidebar_id)? {
        Saved::Error(error) => return Ok(Err(error)),
        Saved::Id(id) => id,
    };
    assign_widget_to_sidebar(ctx, &widget_id, &sidebar_id)?;
    let requested = crate::params::requested_fields(args)?;
    let mut response = match prepare(ctx, &widget_id, &sidebar_id, requested.as_deref(), true)? {
        Ok(response) => response,
        Err(error) => return Ok(Err(error)),
    };
    response.status = 201;
    Ok(Ok(response))
}

/// WP_REST_Widgets_Controller::update_item().
pub(crate) fn update_item<C: RestContext + 'static>(
    ctx: &mut C,
    matched: &Matched,
    args: &PhpArray,
) -> Outcome {
    retrieve_widgets(ctx)?;
    let widget_id = matched.param("id").unwrap_or_default().to_vec();
    let mut sidebar_id = find_widgets_sidebar(ctx, &widget_id)?;
    let (id_base, _) = parse_widget_id(&widget_id);
    let is_class = CORE_WIDGETS.iter().any(|(b, _, _)| b.as_bytes() == id_base);
    if sidebar_id.is_none() && is_class {
        return Ok(Err(error(
            "rest_widget_not_found",
            "No widget was found with that id.",
            404,
        )));
    }
    if args.get(&key("instance")).is_some() || args.get(&key("form_data")).is_some() {
        let current = sidebar_id.clone().unwrap_or_default();
        match save_widget(ctx, args, Some(&widget_id), &current)? {
            Saved::Error(error) => return Ok(Err(error)),
            Saved::Id(_) => {}
        }
    }
    if args.get(&key("sidebar")).is_some() {
        let requested = match arg(args, "sidebar") {
            Some(Value::String(sidebar)) => sidebar.clone(),
            _ => return unsupported("a null sidebar on a widget update"),
        };
        if sidebar_id.as_deref() != Some(requested.as_slice()) {
            assign_widget_to_sidebar(ctx, &widget_id, &requested)?;
            sidebar_id = Some(requested);
        }
    }
    let requested = crate::params::requested_fields(args)?;
    prepare(
        ctx,
        &widget_id,
        &sidebar_id.unwrap_or_default(),
        requested.as_deref(),
        true,
    )
}

/// This module's REST handlers (see `crate::handlers`).
pub(crate) fn handlers<C: RestContext + 'static>() -> Vec<Handler<C>> {
    vec![
        Handler::new(COLLECTION, handlers::CREATABLE, |ctx, c| {
            create_item(ctx, c.args)
        }),
        Handler::new(ITEM, handlers::EDITABLE, |ctx, c| {
            update_item(ctx, c.matched, c.args)
        }),
    ]
}

/// The argument checks of the write endpoints.
pub(crate) fn validators<C: RestContext>() -> Vec<Validator<C>> {
    vec![
        Validator::new(COLLECTION, handlers::CREATABLE, validate_body::<C>),
        Validator::new(ITEM, handlers::EDITABLE, validate_body::<C>),
    ]
}
