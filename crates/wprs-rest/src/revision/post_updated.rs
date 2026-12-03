//! revision.php::wp_save_post_revision for REST post and page updates
//! (the post_updated default callback).
use crate::post_writes::{field, model_error, row_fields, set};
use crate::{RestContext, RestError};
use wprs_db::Field;
use wprs_php::Value;
use wprs_query::Row;

/// wp_post_revision_meta_keys( $post_type ): the registered meta keys with
/// revisions enabled (footnotes, for the REST types that support the
/// editor, custom fields and revisions).
pub(crate) fn revisioned_meta_keys(post_type: &str) -> &'static [&'static str] {
    match post_type {
        "post" | "page" | "wp_block" => &["footnotes"],
        _ => &[],
    }
}

fn meta_values<C: RestContext>(ctx: &mut C, id: i64, key: &str) -> Result<Vec<Vec<u8>>, RestError> {
    let prefix = ctx.table_prefix();
    Ok(ctx.query_column(&format!(
        "SELECT meta_value FROM {prefix}postmeta WHERE post_id = {id} AND meta_key = '{key}' ORDER BY meta_id"
    ))?)
}

pub(crate) fn save_revision<C: RestContext>(
    ctx: &mut C,
    id: i64,
    post: &Row,
) -> Result<(), RestError> {
    save_revision_inner(ctx, id, post, true)
}

pub(crate) fn save_revision_forced<C: RestContext>(
    ctx: &mut C,
    id: i64,
    post: &Row,
) -> Result<(), RestError> {
    save_revision_inner(ctx, id, post, false)
}

fn save_revision_inner<C: RestContext>(
    ctx: &mut C,
    id: i64,
    post: &Row,
    check_for_changes: bool,
) -> Result<(), RestError> {
    let post_type = String::from_utf8_lossy(&field(post, "post_type")).into_owned();
    let meta_keys = revisioned_meta_keys(&post_type);
    if !meta_keys.is_empty() {
        crate::require_unhooked(ctx, "wp_post_revision_meta_keys")?;
        crate::require_unhooked(ctx, "_wp_post_revision_field_footnotes")?;
    }
    let prefix = ctx.table_prefix();
    let latest = if check_for_changes {
        ctx.query_rows(&format!("SELECT * FROM {prefix}posts WHERE post_parent = {id} AND post_type = 'revision' AND post_status = 'inherit' AND post_name LIKE '{id}-revision%' ORDER BY post_date DESC, ID DESC LIMIT 1"))?
    } else {
        Vec::new()
    };
    if let Some(latest) = latest.first() {
        let latest_id = Value::String(field(latest, "ID")).to_int();
        // _wp_post_revision_fields: title, content, excerpt and (filtered in
        // by wp_add_footnotes_to_revision) footnotes, read as single meta.
        let mut changed = ["post_title", "post_content", "post_excerpt"]
            .iter()
            .any(|name| normalize(&field(latest, name)) != normalize(&field(post, name)));
        for key in meta_keys {
            if changed {
                break;
            }
            // get_post_meta( ..., true ) decodes the stored value (SPEC 5.3).
            let single = |values: Vec<Vec<u8>>| match values.into_iter().next() {
                Some(raw) => match wprs_php::decode_stored(&raw) {
                    Value::String(text) => Ok(text),
                    _ => Err(RestError::Unsupported("non-string revisioned meta".into())),
                },
                None => Ok(Vec::new()),
            };
            let ours = single(meta_values(ctx, id, key)?)?;
            let theirs = single(meta_values(ctx, latest_id, key)?)?;
            changed = normalize(&ours) != normalize(&theirs);
        }
        // wp_check_revisioned_meta_fields_have_changed: every value.
        for key in meta_keys {
            if changed {
                break;
            }
            changed = meta_values(ctx, id, key)? != meta_values(ctx, latest_id, key)?;
        }
        if !changed {
            return Ok(());
        }
    }
    let mut revision: Row = Vec::new();
    for name in ["post_title", "post_content", "post_excerpt"] {
        set(&mut revision, name, field(post, name));
    }
    for (name, value) in [
        ("post_parent", id.to_string()),
        ("post_name", format!("{id}-revision-v1")),
        ("post_status", "inherit".into()),
        ("post_type", "revision".into()),
        ("comment_status", "closed".into()),
        ("ping_status", "closed".into()),
        (
            "post_author",
            wprs_auth::capabilities::CapabilityContext::current_user_id(ctx).to_string(),
        ),
    ] {
        set(&mut revision, name, value.into_bytes());
    }
    for name in [
        "post_content_filtered",
        "post_password",
        "to_ping",
        "pinged",
        "post_mime_type",
        "guid",
    ] {
        set(&mut revision, name, Vec::new());
    }
    for (name, original) in [
        ("post_date", "post_modified"),
        ("post_date_gmt", "post_modified_gmt"),
        ("post_modified", "post_modified"),
        ("post_modified_gmt", "post_modified_gmt"),
    ] {
        set(&mut revision, name, field(post, original));
    }
    let mut data_arr = wprs_php::PhpArray::new();
    for (name, value) in &revision {
        if let Some(bytes) = value {
            data_arr.insert(
                wprs_php::Key::from_bytes(name.as_bytes().to_vec()),
                Value::String(bytes.clone()),
            );
        }
    }
    wprs_hooks::do_action(ctx, "pre_post_insert", &[Value::Array(data_arr)]);
    let revision_id = ctx
        .insert_row("posts", &row_fields(&revision))
        .map_err(model_error)? as i64;
    set(&mut revision, "ID", revision_id.to_string().into_bytes());
    let guid =
        wprs_feeds::links::home_url(ctx, format!("?p={revision_id}").as_bytes(), Value::Null)?;
    ctx.update_rows(
        "posts",
        &[("guid", Field::Text(guid))],
        &[("ID", Field::Int(revision_id))],
    )
    .map_err(model_error)?;
    wprs_query::cache::clean_post_cache(ctx, &[revision_id]);
    let rev_val = crate::posts::get_post(ctx, revision_id)?
        .map(|row| wprs_query::post_functions::wp_post_value(&row))
        .unwrap_or(Value::Null);
    wprs_hooks::do_action(
        ctx,
        "transition_post_status",
        &[
            Value::String(b"inherit".to_vec()),
            Value::String(b"new".to_vec()),
            rev_val.clone(),
        ],
    );
    wprs_hooks::do_action(ctx, "new_to_inherit", std::slice::from_ref(&rev_val));
    wprs_hooks::do_action(
        ctx,
        "inherit_revision",
        &[
            Value::Int(revision_id),
            rev_val.clone(),
            Value::String(b"new".to_vec()),
        ],
    );
    let three = [Value::Int(revision_id), rev_val.clone(), Value::Bool(false)];
    wprs_hooks::do_action(ctx, "save_post_revision", &three);
    wprs_hooks::do_action(ctx, "save_post", &three);
    wprs_hooks::do_action(ctx, "wp_insert_post", &three);
    wprs_hooks::do_action(
        ctx,
        "wp_after_insert_post",
        &[
            Value::Int(revision_id),
            rev_val,
            Value::Bool(false),
            Value::Null,
        ],
    );
    // _wp_put_post_revision: wp_save_revisioned_meta_fields copies each
    // revisioned key's values (_wp_copy_post_meta through add_metadata).
    for key in meta_keys {
        for value in meta_values(ctx, id, key)? {
            ctx.insert_row(
                "postmeta",
                &[
                    ("post_id", Field::Int(revision_id)),
                    ("meta_key", Field::text(key)),
                    ("meta_value", Field::Text(value)),
                ],
            )
            .map_err(model_error)?;
        }
    }
    Ok(())
}

/// normalize_whitespace().
pub(crate) fn normalize_whitespace(bytes: &[u8]) -> Vec<u8> {
    normalize(bytes)
}

fn normalize(bytes: &[u8]) -> Vec<u8> {
    let trim = |byte: &u8| matches!(byte, b' ' | b'\t' | b'\r' | b'\n' | 0 | 11);
    let start = bytes
        .iter()
        .position(|byte| !trim(byte))
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|byte| !trim(byte))
        .map_or(start, |at| at + 1);
    let bytes = &bytes[start..end];
    let mut out = Vec::new();
    for byte in bytes
        .iter()
        .copied()
        .map(|byte| if byte == b'\r' { b'\n' } else { byte })
    {
        let byte = if byte == b'\t' { b' ' } else { byte };
        if matches!(byte, b'\n' | b' ') && out.last() == Some(&byte) {
            continue;
        }
        out.push(byte);
    }
    out
}
