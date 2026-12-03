//! The registered comment meta field from wp_create_initial_comment_meta().
use crate::{RestContext, RestError, RestResponse, assoc, require_unhooked, text};
use wprs_db::Field;
use wprs_php::{Key, PhpArray, Value};

const KEY: &str = "_wp_note_status";

pub(crate) fn validate_params(args: &PhpArray) -> Option<RestResponse> {
    match args.get(&Key::from_bytes(b"meta".to_vec())) {
        None | Some(Value::Null | Value::Array(_)) => None,
        Some(_) => Some(error(
            400,
            b"rest_invalid_param",
            b"Invalid parameter(s): meta",
            vec![
                ("params", assoc(vec![("meta", text(b"Invalid parameter."))])),
                ("details", crate::list(Vec::new())),
            ],
        )),
    }
}

pub(crate) fn value(args: &PhpArray) -> Option<&Value> {
    let Value::Array(meta) = args.get(&Key::from_bytes(b"meta".to_vec()))? else {
        return None;
    };
    meta.get(&Key::from_bytes(KEY.as_bytes().to_vec()))
}

pub(crate) fn is_resolution(value: &Value) -> bool {
    matches!(value, Value::String(bytes) if bytes == b"resolved" || bytes == b"reopen")
}

fn stored_values<C: RestContext>(ctx: &mut C, id: i64) -> Result<Vec<Value>, RestError> {
    require_unhooked(ctx, "get_comment_metadata")?;
    let prefix = ctx.table_prefix();
    let values = ctx.query_column(&format!(
        "SELECT meta_value FROM {prefix}commentmeta WHERE comment_id = {id} AND meta_key = '{KEY}' ORDER BY meta_id"
    ))?;
    Ok(values
        .iter()
        .map(|bytes| wprs_php::decode_stored(bytes))
        .collect())
}

pub(crate) fn response<C: RestContext>(ctx: &mut C, id: i64) -> Result<Value, RestError> {
    let value = stored_values(ctx, id)?.into_iter().next();
    Ok(assoc(vec![(
        KEY,
        value.filter(is_resolution).unwrap_or(Value::Null),
    )]))
}

pub(crate) fn check_hooks<C: RestContext>(
    ctx: &mut C,
    value: Option<&Value>,
) -> Result<(), RestError> {
    let hooks: &[&str] = match value {
        Some(Value::Null) => &[
            "delete_comment_metadata",
            "delete_comment_meta",
            "deleted_comment_meta",
        ],
        Some(value) if is_resolution(value) => &[
            "sanitize_comment_meta__wp_note_status",
            "sanitize_comment_meta__wp_note_status_for_comment",
            "add_comment_metadata",
            "add_comment_meta",
            "added_comment_meta",
            "update_comment_metadata",
            "update_comment_meta",
            "updated_comment_meta",
        ],
        _ => return Ok(()),
    };
    require_unhooked(ctx, "get_comment_metadata")?;
    for hook in hooks {
        require_unhooked(ctx, hook)?;
    }
    Ok(())
}

pub(crate) fn update<C: RestContext>(
    ctx: &mut C,
    id: i64,
    value: Option<&Value>,
) -> Result<Option<RestResponse>, RestError> {
    let Some(value) = value else { return Ok(None) };
    let deleting = matches!(value, Value::Null);
    if !deleting && !is_resolution(value) {
        return Ok(Some(if matches!(value, Value::String(_)) {
            error(
                400,
                b"rest_not_in_enum",
                b"meta._wp_note_status is not one of resolved and reopen.",
                Vec::new(),
            )
        } else {
            let mut response = error(
                400,
                b"rest_invalid_type",
                b"meta._wp_note_status is not of type string.",
                Vec::new(),
            );
            if let Value::Array(body) = &mut response.data {
                body.insert(
                    Key::from_bytes(b"additional_data".to_vec()),
                    crate::list(vec![assoc(vec![("param", text(b"meta._wp_note_status"))])]),
                );
            }
            response
        }));
    }
    let stored = stored_values(ctx, id)?;
    if deleting && !stored.first().is_some_and(is_resolution) {
        return Ok(Some(error(500, b"rest_invalid_stored_value", b"The _wp_note_status property has an invalid stored value, and cannot be updated to null.", Vec::new())));
    }
    if !deleting && stored.as_slice() == std::slice::from_ref(value) {
        return Ok(None);
    }
    let (capability, error_code): (&[u8], &[u8]) = if deleting {
        (b"delete_comment_meta", b"rest_cannot_delete")
    } else {
        (b"edit_comment_meta", b"rest_cannot_update")
    };
    if !crate::can(ctx, capability, &[Value::Int(id), text(KEY.as_bytes())])? {
        return Ok(Some(error(
            crate::auth_required_code(ctx),
            error_code,
            b"Sorry, you are not allowed to edit the _wp_note_status custom field.",
            vec![("key", text(KEY.as_bytes()))],
        )));
    }
    if let Value::String(status) = value {
        let fields = [
            ("comment_id", Field::Int(id)),
            ("meta_key", Field::text(KEY)),
        ];
        let status = ("meta_value", Field::Text(status.clone()));
        if stored.is_empty() {
            let [id, key] = fields;
            ctx.insert_row("commentmeta", &[id, key, status])
        } else {
            ctx.update_rows("commentmeta", &[status], &fields)
        }
        .map_err(crate::post_writes::model_error)?;
    } else {
        let prefix = ctx.table_prefix();
        ctx.query_column(&format!(
            "DELETE FROM {prefix}commentmeta WHERE comment_id = {id} AND meta_key = '{KEY}'"
        ))?;
    }
    let _ = wprs_options::OptionsContext::cache(ctx).delete(&Value::Int(id), b"comment_meta");
    Ok(None)
}

fn error(status: u16, code: &[u8], message: &[u8], mut data: Vec<(&str, Value)>) -> RestResponse {
    data.push(("status", Value::Int(i64::from(status))));
    let mut response = RestResponse::new(assoc(vec![
        ("code", text(code)),
        ("message", text(message)),
        ("data", assoc(data)),
    ]));
    response.status = status;
    response
}
