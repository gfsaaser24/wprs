//! `wp-includes/post-template.php` functions over a post and the query:
//! `get_the_ID`, `has_excerpt`, `get_post_parent`, `has_post_parent`,
//! `get_page_template_slug`, `is_page_template` and `post_custom`.
//!
//! `global` is `$GLOBALS['post']`, which `get_post()` falls back to for an
//! empty argument.

use wprs_php::{Key, PhpArray, Value};

use crate::{
    QueryContext, QueryError, Row, cache,
    wp_query::{WpQuery, post_field, post_id},
};

/// `get_post( $post )` for an ID argument, a `WP_Post`, or the global post.
fn resolve<C: QueryContext>(
    ctx: &mut C,
    post: &Value,
    global: Option<&Row>,
) -> Result<Option<Row>, QueryError> {
    match post {
        Value::Object { properties, .. } => {
            let id = properties
                .get(&Key::from_bytes(b"ID".to_vec()))
                .map_or(0, Value::to_int);
            cache::get_post(ctx, id)
        }
        other if !other.to_bool() => Ok(global.cloned()),
        other => cache::get_post(ctx, other.to_int()),
    }
}

/// `get_the_ID()`: the global post's ID, or `false`.
pub fn get_the_id(global: Option<&Row>) -> Value {
    global.map_or(Value::Bool(false), |row| Value::Int(post_id(row)))
}

/// `has_excerpt( $post )`.
pub fn has_excerpt<C: QueryContext>(
    ctx: &mut C,
    post: &Value,
    global: Option<&Row>,
) -> Result<bool, QueryError> {
    let Some(row) = resolve(ctx, post, global)? else {
        return Ok(false);
    };
    Ok(post_field(&row, "post_excerpt").is_some_and(|e| !e.is_empty() && e != b"0"))
}

/// `get_post_parent( $post )`.
pub fn get_post_parent<C: QueryContext>(
    ctx: &mut C,
    post: &Value,
    global: Option<&Row>,
) -> Result<Option<Row>, QueryError> {
    let Some(row) = resolve(ctx, post, global)? else {
        return Ok(None);
    };
    let parent = post_field(&row, "post_parent").map_or(0, |v| Value::String(v.to_vec()).to_int());
    if parent == 0 {
        return Ok(None);
    }
    cache::get_post(ctx, parent)
}

/// `has_post_parent( $post )`.
pub fn has_post_parent<C: QueryContext>(
    ctx: &mut C,
    post: &Value,
    global: Option<&Row>,
) -> Result<bool, QueryError> {
    Ok(get_post_parent(ctx, post, global)?.is_some())
}

/// `get_page_template_slug( $post )`: `false` without a post, `''` for the
/// default template.
pub fn get_page_template_slug<C: QueryContext>(
    ctx: &mut C,
    post: &Value,
    global: Option<&Row>,
) -> Result<Value, QueryError> {
    let Some(row) = resolve(ctx, post, global)? else {
        return Ok(Value::Bool(false));
    };
    let stored = cache::get_meta_single(
        ctx,
        wprs_cache::MetaGroup::Post,
        post_id(&row),
        b"_wp_page_template",
    )?;
    let template = stored.map_or(Value::String(Vec::new()), |v| wprs_php::decode_stored(&v));
    if !template.to_bool() || matches!(&template, Value::String(t) if t == b"default") {
        return Ok(Value::String(Vec::new()));
    }
    Ok(template)
}

/// `is_page_template( $template )` for the queried object.
pub fn is_page_template<C: QueryContext>(
    ctx: &mut C,
    query: &WpQuery,
    template: &Value,
) -> Result<bool, QueryError> {
    if !crate::query_tags::is_singular(ctx, query, &Value::String(Vec::new()))? {
        return Ok(false);
    }
    let (_, queried) = crate::wp_query::get_queried_object(ctx, query)?;
    let page_template = get_page_template_slug(ctx, &Value::Int(queried), None)?;
    if !template.to_bool() {
        return Ok(page_template.to_bool());
    }
    let same = |a: &Value, b: &Value| match (a, b) {
        (Value::String(x), Value::String(y)) => x == y,
        _ => false,
    };
    if same(template, &page_template) {
        return Ok(true);
    }
    if let Value::Array(list) = template {
        let default = list
            .iter()
            .any(|(_, v)| matches!(v, Value::String(s) if s == b"default"));
        if (default && !page_template.to_bool())
            || list.iter().any(|(_, v)| same(v, &page_template))
        {
            return Ok(true);
        }
    }
    Ok(matches!(template, Value::String(t) if t == b"default") && !page_template.to_bool())
}

/// `post_custom( $key )` for the global post: one raw value, the list of
/// them, or `false`.
pub fn post_custom<C: QueryContext>(
    ctx: &mut C,
    key: &[u8],
    global: Option<&Row>,
) -> Result<Value, QueryError> {
    let id = global.map_or(0, post_id);
    let values = cache::get_meta_values(ctx, wprs_cache::MetaGroup::Post, id, key)?;
    Ok(match values.len() {
        0 => Value::Bool(false),
        1 => Value::String(php_raw(&values[0])),
        _ => {
            let mut list = PhpArray::new();
            for (i, v) in values.into_iter().enumerate() {
                list.insert(Key::Int(i as i64), Value::String(php_raw(&v)));
            }
            Value::Array(list)
        }
    })
}

/// A stored meta value as PHP's raw column holds it: arrays and objects are
/// stored as JSON here and serialized in PHP, and a string that looks like
/// JSON is stored quoted.
pub fn php_raw(stored: &[u8]) -> Vec<u8> {
    match wprs_php::decode_stored(stored) {
        value @ (Value::Array(_) | Value::Object { .. }) => {
            wprs_php::storage::php_serialize(&value).unwrap_or_else(|_| stored.to_vec())
        }
        other => other.to_string_bytes(),
    }
}
