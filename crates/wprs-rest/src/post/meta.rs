//! wp-includes/post.php post meta API: `add_post_meta`, `update_post_meta` and
//! `delete_post_meta` over the generic metadata layer (`wprs_model::meta`), so
//! every `*_post_metadata` short-circuit, `sanitize_post_meta_*` filter and
//! `add_/added_/update_/updated_/delete_/deleted_post_meta` action fires.
use crate::post_writes::model_error;
use crate::{RestContext, RestError};
use wprs_model::meta::{self, MetaType};
use wprs_php::Value;

/// `wp_is_post_revision( $post_id )`: the parent ID of a revision, else the
/// ID itself (what the three functions below pass on).
fn revision_target<C: RestContext>(ctx: &mut C, post_id: i64) -> Result<i64, RestError> {
    if post_id <= 0 {
        return Ok(post_id);
    }
    let prefix = ctx.table_prefix();
    let rows = ctx.query_rows(&format!(
        "SELECT post_type, post_parent FROM {prefix}posts WHERE ID = {post_id}"
    ))?;
    let Some(row) = rows.first() else {
        return Ok(post_id);
    };
    let field = |name: &str| {
        row.iter()
            .find(|(column, _)| column == name)
            .and_then(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    if field("post_type") == b"revision" {
        Ok(Value::String(field("post_parent")).to_int())
    } else {
        Ok(post_id)
    }
}

fn object_id(post_id: i64) -> u64 {
    post_id.unsigned_abs()
}

/// `add_post_meta( $post_id, $meta_key, $meta_value, $unique )`: the new meta
/// ID, or `false`.
pub fn add_post_meta_value<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
    key: &[u8],
    value: Value,
    unique: bool,
) -> Result<Value, RestError> {
    let target = revision_target(ctx, post_id)?;
    Ok(
        match meta::add(ctx, MetaType::Post, object_id(target), key, value, unique)
            .map_err(model_error)?
        {
            Some(meta_id) => Value::Int(meta_id as i64),
            None => Value::Bool(false),
        },
    )
}

/// `update_post_meta( $post_id, $meta_key, $meta_value )`: the new meta ID
/// when the key was absent, `true` after an update, `false` otherwise.
pub fn update_post_meta_value<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
    key: &[u8],
    value: Value,
) -> Result<Value, RestError> {
    let target = revision_target(ctx, post_id)?;
    meta::update_value(ctx, MetaType::Post, object_id(target), key, value).map_err(model_error)
}

/// `delete_post_meta( $post_id, $meta_key, $meta_value )`; `None` is the
/// default empty `$meta_value` (delete every row of the key).
pub fn delete_post_meta_value<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
    key: &[u8],
    value: Option<&Value>,
) -> Result<bool, RestError> {
    let target = revision_target(ctx, post_id)?;
    meta::delete_matching(ctx, MetaType::Post, object_id(target), key, value).map_err(model_error)
}
