//! Post field readers from pinned `wp-includes/post.php`:
//! `get_post_field`, `get_post_mime_type`, `get_post_status`, `get_post_type`,
//! `sanitize_post`, `sanitize_post_field` and `wp_get_post_parent_id`.
//!
//! The functions work on `WP_Post` values (`Value::Object`). Reading a post
//! by ID, the post meta of its parent and the `$GLOBALS['post']` fallback go
//! through [`PostApiContext`]; the magic `WP_Post` properties (`ancestors`,
//! `page_template`, `post_category`, `tags_input`) need term and meta reads
//! and stay explicit `Unsupported` paths.

use wprs_formatting::escaping::{
    EscapeContext, EscapeError, esc_attr_value, esc_js, format_to_edit,
};
use wprs_hooks::{HookContext, apply_filters, do_action};

use crate::post_api::{
    PostStatusRegistry, get_post_status_object, get_post_type_object, is_post_status_viewable,
};
use wprs_php::{Key, PhpArray, Value, absint};

/// What the post readers need from the request: the `WP_Post::get_instance`
/// lookup (object cache then database), single post meta values, the
/// `user_can_richedit()` result and the `$GLOBALS['post']` fallback.
pub trait PostApiContext: EscapeContext {
    /// `user_can_richedit()`, including its `user_can_richedit` filter.
    fn user_can_richedit(&mut self) -> bool;
    /// `WP_Post::get_instance( $id )`: a `WP_Post` value with filter `raw`,
    /// or `None` when the ID is not positive or no row exists.
    fn get_post_instance(&mut self, id: i64) -> Option<Value>;
    /// `get_post_meta( $id, $key, true )`.
    fn get_post_meta_single(&mut self, id: i64, key: &[u8]) -> Value;
    /// `get_post_meta( $id )`: every key with its list of stored values (the
    /// meta cache holds them as stored, serialized strings included).
    fn get_post_meta_all(&mut self, id: i64) -> PhpArray;
    /// `$GLOBALS['post']` when it is set and not null.
    fn global_post(&mut self) -> Option<Value>;
}

type PostResult<C, T> = Result<T, EscapeError<<C as wprs_formatting::utf8::Utf8Context>::Error>>;

fn put(arr: &mut PhpArray, key: &str, value: Value) {
    arr.insert(Key::from_bytes(key.as_bytes().to_vec()), value);
}

fn is_str(value: Option<&Value>, expected: &str) -> bool {
    is_bytes(value, expected.as_bytes())
}

fn is_bytes(value: Option<&Value>, expected: &[u8]) -> bool {
    matches!(value, Some(Value::String(bytes)) if bytes == expected)
}

/// `isset( $post->$name )`: set and not null.
fn isset(properties: &PhpArray, name: &str) -> bool {
    properties
        .get_bytes(name.as_bytes())
        .is_some_and(|v| !matches!(v, Value::Null))
}

fn prop<'a>(post: &'a Value, name: &str) -> Option<&'a Value> {
    match post {
        Value::Object { properties, .. } => properties.get_bytes(name.as_bytes()),
        _ => None,
    }
}

fn is_wp_post(value: &Value) -> bool {
    matches!(value, Value::Object { class, .. } if class == "WP_Post")
}

/// `new WP_Post( $post )`: the declared public properties with their
/// defaults, then every supplied property in order.
pub fn new_wp_post(supplied: &PhpArray) -> Value {
    let mut properties = PhpArray::new();
    let text = |s: &str| Value::String(s.as_bytes().to_vec());
    put(&mut properties, "ID", Value::Null);
    put(&mut properties, "post_author", text("0"));
    put(&mut properties, "post_date", text("0000-00-00 00:00:00"));
    put(
        &mut properties,
        "post_date_gmt",
        text("0000-00-00 00:00:00"),
    );
    put(&mut properties, "post_content", text(""));
    put(&mut properties, "post_title", text(""));
    put(&mut properties, "post_excerpt", text(""));
    put(&mut properties, "post_status", text("publish"));
    put(&mut properties, "comment_status", text("open"));
    put(&mut properties, "ping_status", text("open"));
    put(&mut properties, "post_password", text(""));
    put(&mut properties, "post_name", text(""));
    put(&mut properties, "to_ping", text(""));
    put(&mut properties, "pinged", text(""));
    put(
        &mut properties,
        "post_modified",
        text("0000-00-00 00:00:00"),
    );
    put(
        &mut properties,
        "post_modified_gmt",
        text("0000-00-00 00:00:00"),
    );
    put(&mut properties, "post_content_filtered", text(""));
    put(&mut properties, "post_parent", Value::Int(0));
    put(&mut properties, "guid", text(""));
    put(&mut properties, "menu_order", Value::Int(0));
    put(&mut properties, "post_type", text("post"));
    put(&mut properties, "post_mime_type", text(""));
    put(&mut properties, "comment_count", text("0"));
    put(&mut properties, "filter", Value::Null);
    for (key, value) in supplied.iter() {
        properties.insert(key.clone(), value.clone());
    }
    Value::Object {
        class: "WP_Post".to_owned(),
        properties,
    }
}

/// The tail of `WP_Post::get_instance()` for a stored row: `sanitize_post(
/// $row, 'raw' )` and `new WP_Post()`.
pub fn wp_post_from_row<C: PostApiContext>(ctx: &mut C, row: &PhpArray) -> PostResult<C, Value> {
    let raw = Value::Object {
        class: "stdClass".to_owned(),
        properties: row.clone(),
    };
    match sanitize_post(ctx, raw, b"raw")? {
        Value::Object { properties, .. } => Ok(new_wp_post(&properties)),
        _ => unreachable!("sanitize_post keeps objects"),
    }
}

const POST_INT_FIELDS: &[&[u8]] = &[b"ID", b"post_parent", b"menu_order"];
const FORMAT_TO_EDIT_FIELDS: &[&[u8]] = &[
    b"post_content",
    b"post_excerpt",
    b"post_title",
    b"post_password",
];

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

fn replace_all(haystack: &[u8], needle: &[u8], with: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(haystack.len());
    let mut i = 0;
    while i < haystack.len() {
        if haystack[i..].starts_with(needle) {
            out.extend_from_slice(with);
            i += needle.len();
        } else {
            out.push(haystack[i]);
            i += 1;
        }
    }
    out
}

/// `wp-includes/post.php::sanitize_post_field( $field, $value, $post_id, $context = 'display' )`.
pub fn sanitize_post_field<C: PostApiContext>(
    ctx: &mut C,
    field: &[u8],
    mut value: Value,
    post_id: &Value,
    context: &[u8],
) -> PostResult<C, Value> {
    let is_int_field = POST_INT_FIELDS.contains(&field);
    if is_int_field {
        value = Value::Int(value.to_int());
    }

    if field == b"ancestors" {
        let list = match value {
            Value::Array(list) => list,
            Value::Null => PhpArray::new(),
            Value::Object { .. } => {
                return Err(EscapeError::Unsupported("sanitize_post_field object cast"));
            }
            scalar => {
                let mut list = PhpArray::new();
                list.insert(Key::Int(0), scalar);
                list
            }
        };
        let mut out = PhpArray::new();
        for (key, item) in list.iter() {
            out.insert(key.clone(), absint(item));
        }
        return Ok(Value::Array(out));
    }

    if context == b"raw" {
        return Ok(value);
    }

    let field_str = String::from_utf8_lossy(field).into_owned();
    let prefixed = contains(field, b"post_");
    let no_prefix = String::from_utf8_lossy(&replace_all(field, b"post_", b"")).into_owned();
    let id_arg = [post_id.clone()];

    if context == b"edit" {
        if prefixed {
            value = apply_filters(ctx, &format!("edit_{field_str}"), value, &id_arg);
            value = apply_filters(ctx, &format!("{no_prefix}_edit_pre"), value, &id_arg);
        } else {
            value = apply_filters(ctx, &format!("edit_post_{field_str}"), value, &id_arg);
        }

        if FORMAT_TO_EDIT_FIELDS.contains(&field) {
            let rich = field == b"post_content" && ctx.user_can_richedit();
            value = format_to_edit(ctx, &value.to_string_bytes(), rich)?;
        } else {
            value = esc_attr_value(ctx, value)?;
        }
    } else if context == b"db" {
        if prefixed {
            value = apply_filters(ctx, &format!("pre_{field_str}"), value, &[]);
            value = apply_filters(ctx, &format!("{no_prefix}_save_pre"), value, &[]);
        } else {
            value = apply_filters(ctx, &format!("pre_post_{field_str}"), value, &[]);
            value = apply_filters(ctx, &format!("{field_str}_pre"), value, &[]);
        }
    } else {
        let args = [post_id.clone(), Value::String(context.to_vec())];
        if prefixed {
            value = apply_filters(ctx, &field_str, value, &args);
        } else {
            value = apply_filters(ctx, &format!("post_{field_str}"), value, &args);
        }
        if context == b"attribute" {
            value = esc_attr_value(ctx, value)?;
        } else if context == b"js" {
            value = esc_js(ctx, &value.to_string_bytes())?;
        }
    }

    if is_int_field {
        value = Value::Int(value.to_int());
    }
    Ok(value)
}

fn sanitize_fields<C: PostApiContext>(
    ctx: &mut C,
    fields: &mut PhpArray,
    context: &[u8],
) -> PostResult<C, ()> {
    if !isset(fields, "ID") {
        put(fields, "ID", Value::Int(0));
    }
    let post_id = Value::Int(fields.get_bytes(b"ID").map_or(0, Value::to_int));
    let keys: Vec<Key> = fields.iter().map(|(k, _)| k.clone()).collect();
    for key in keys {
        let current = fields.get(&key).cloned().unwrap_or(Value::Null);
        let field = match &key {
            Key::Int(i) => i.to_string().into_bytes(),
            Key::String(bytes) => bytes.clone(),
        };
        let sanitized = sanitize_post_field(ctx, &field, current, &post_id, context)?;
        fields.insert(key, sanitized);
    }
    put(fields, "filter", Value::String(context.to_vec()));
    Ok(())
}

/// `wp-includes/post.php::sanitize_post( $post, $context = 'display' )` for an
/// object or array; any other value comes back unchanged.
pub fn sanitize_post<C: PostApiContext>(
    ctx: &mut C,
    post: Value,
    context: &[u8],
) -> PostResult<C, Value> {
    match post {
        Value::Object {
            class,
            mut properties,
        } => {
            if is_bytes(properties.get_bytes(b"filter"), context) {
                return Ok(Value::Object { class, properties });
            }
            sanitize_fields(ctx, &mut properties, context)?;
            Ok(Value::Object { class, properties })
        }
        Value::Array(mut fields) => {
            if is_bytes(fields.get_bytes(b"filter"), context) {
                return Ok(Value::Array(fields));
            }
            sanitize_fields(ctx, &mut fields, context)?;
            Ok(Value::Array(fields))
        }
        other => Ok(other),
    }
}

/// `empty( $value )`.
fn php_empty(value: &Value) -> bool {
    !value.to_bool()
}

/// `get_post( $post )` with the default `OBJECT` output and `raw` filter.
pub fn get_post<C: PostApiContext>(ctx: &mut C, post: &Value) -> PostResult<C, Option<Value>> {
    let mut post = post.clone();
    if php_empty(&post)
        && let Some(global) = ctx.global_post()
    {
        post = global;
    }
    let found = if is_wp_post(&post) {
        Some(post)
    } else if let Value::Object { properties, .. } = &post {
        let filter = properties
            .get_bytes(b"filter")
            .cloned()
            .unwrap_or(Value::Null);
        if php_empty(&filter) {
            match sanitize_post(ctx, post.clone(), b"raw")? {
                Value::Object { properties, .. } => Some(new_wp_post(&properties)),
                _ => None,
            }
        } else if is_str(Some(&filter), "raw") {
            Some(new_wp_post(properties))
        } else if isset(properties, "ID") {
            let id = properties.get_bytes(b"ID").map_or(0, Value::to_int);
            ctx.get_post_instance(id)
        } else {
            None
        }
    } else if post.numeric_value().is_some() {
        ctx.get_post_instance(post.to_int())
    } else {
        None
    };
    let Some(found) = found else {
        return Ok(None);
    };
    // WP_Post::filter( 'raw' )
    if is_str(prop(&found, "filter"), "raw") {
        return Ok(Some(found));
    }
    let id = prop(&found, "ID").map_or(0, Value::to_int);
    Ok(ctx.get_post_instance(id))
}

const MAGIC_POST_PROPERTIES: &[&[u8]] = &[
    b"ancestors",
    b"page_template",
    b"post_category",
    b"tags_input",
];

/// `wp-includes/post.php::get_post_field( $field, $post = null, $context = 'display' )`.
pub fn get_post_field<C: PostApiContext>(
    ctx: &mut C,
    field: &[u8],
    post: &Value,
    context: &[u8],
) -> PostResult<C, Value> {
    let Some(post) = get_post(ctx, post)? else {
        return Ok(Value::String(Vec::new()));
    };
    if MAGIC_POST_PROPERTIES.contains(&field) {
        return Err(EscapeError::Unsupported("WP_Post magic property"));
    }
    let Value::Object { properties, .. } = &post else {
        return Ok(Value::String(Vec::new()));
    };
    let value = match properties.get_bytes(field) {
        Some(value) if !matches!(value, Value::Null) => value.clone(),
        _ => return Ok(Value::String(Vec::new())),
    };
    let id = properties.get_bytes(b"ID").cloned().unwrap_or(Value::Null);
    sanitize_post_field(ctx, field, value, &id, context)
}

/// `wp-includes/post.php::get_post_mime_type( $post = null )`.
pub fn get_post_mime_type<C: PostApiContext>(ctx: &mut C, post: &Value) -> PostResult<C, Value> {
    match get_post(ctx, post)? {
        Some(post) => Ok(prop(&post, "post_mime_type")
            .cloned()
            .unwrap_or(Value::Null)),
        None => Ok(Value::Bool(false)),
    }
}

/// `wp-includes/post.php::get_post_type( $post = null )`.
pub fn get_post_type<C: PostApiContext>(ctx: &mut C, post: &Value) -> PostResult<C, Value> {
    match get_post(ctx, post)? {
        Some(post) => Ok(prop(&post, "post_type").cloned().unwrap_or(Value::Null)),
        None => Ok(Value::Bool(false)),
    }
}

/// `wp-includes/post.php::wp_get_post_parent_id( $post = null )`.
pub fn wp_get_post_parent_id<C: PostApiContext>(ctx: &mut C, post: &Value) -> PostResult<C, Value> {
    match get_post(ctx, post)? {
        Some(post) => Ok(Value::Int(
            prop(&post, "post_parent").map_or(0, Value::to_int),
        )),
        None => Ok(Value::Bool(false)),
    }
}

/// `wp-includes/post.php::get_post_status( $post = null )`.
pub fn get_post_status<C: PostApiContext>(ctx: &mut C, post: &Value) -> PostResult<C, Value> {
    let sample = is_wp_post(post)
        && isset(
            match post {
                Value::Object { properties, .. } => properties,
                _ => unreachable!(),
            },
            "filter",
        )
        && is_str(prop(post, "filter"), "sample");
    let resolved = if sample {
        Some(post.clone())
    } else {
        get_post(ctx, post)?
    };
    let Some(post) = resolved else {
        return Ok(Value::Bool(false));
    };

    let mut post_status = prop(&post, "post_status").cloned().unwrap_or(Value::Null);
    let post_type = prop(&post, "post_type");
    let post_parent = prop(&post, "post_parent").cloned().unwrap_or(Value::Null);
    let id = prop(&post, "ID").cloned().unwrap_or(Value::Null);

    if is_str(post_type, "attachment") && is_str(Some(&post_status), "inherit") {
        let unattached = post_parent == Value::Int(0)
            || get_post(ctx, &post_parent)?.is_none()
            || id == post_parent;
        if unattached {
            post_status = Value::String(b"publish".to_vec());
        } else if is_str(Some(&get_post_status(ctx, &post_parent)?), "trash") {
            let before = ctx.get_post_meta_single(post_parent.to_int(), b"_wp_trash_meta_status");
            post_status = if before.to_bool() {
                before
            } else {
                Value::String(b"publish".to_vec())
            };
        } else {
            post_status = get_post_status(ctx, &post_parent)?;
        }
    } else if is_str(post_type, "attachment")
        && !["private", "trash", "auto-draft"]
            .iter()
            .any(|s| is_str(Some(&post_status), s))
    {
        post_status = Value::String(b"publish".to_vec());
    }

    Ok(apply_filters(ctx, "get_post_status", post_status, &[post]))
}

/// `get_post_custom( $post_id )`: every meta key of the post, or `false`.
fn get_post_custom<C: PostApiContext>(ctx: &mut C, post_id: &Value) -> PostResult<C, Value> {
    let mut id = absint(post_id).to_int();
    let mut numeric = true;
    if id == 0 {
        // get_the_ID(): the global post's ID, false without one.
        match get_post(ctx, &Value::Null)? {
            Some(post) => id = prop(&post, "ID").map_or(0, Value::to_int),
            None => numeric = false,
        }
    }
    if !numeric || id == 0 {
        return Ok(Value::Bool(false));
    }
    Ok(Value::Array(ctx.get_post_meta_all(id)))
}

/// `wp-includes/post.php::get_post_custom_keys( $post_id = 0 )`.
pub fn get_post_custom_keys<C: PostApiContext>(
    ctx: &mut C,
    post_id: &Value,
) -> PostResult<C, Value> {
    let Value::Array(custom) = get_post_custom(ctx, post_id)? else {
        return Ok(Value::Null);
    };
    if custom.is_empty() {
        return Ok(Value::Null);
    }
    let mut keys = PhpArray::new();
    for (i, (key, _)) in custom.iter().enumerate() {
        keys.insert(
            Key::Int(i as i64),
            match key {
                Key::Int(n) => Value::Int(*n),
                Key::String(bytes) => Value::String(bytes.clone()),
            },
        );
    }
    Ok(Value::Array(keys))
}

/// `wp-includes/post.php::get_post_custom_values( $key = '', $post_id = 0 )`.
pub fn get_post_custom_values<C: PostApiContext>(
    ctx: &mut C,
    key: &Value,
    post_id: &Value,
) -> PostResult<C, Value> {
    if !key.to_bool() {
        return Ok(Value::Null);
    }
    let Value::Array(custom) = get_post_custom(ctx, post_id)? else {
        return Ok(Value::Null);
    };
    let key = match key {
        Value::Int(n) => Key::Int(*n),
        other => Key::from_bytes(other.to_string_bytes()),
    };
    Ok(custom.get(&key).cloned().unwrap_or(Value::Null))
}

/// `wp-includes/post.php::get_enclosed( $post_id )`.
pub fn get_enclosed<C: PostApiContext>(ctx: &mut C, post_id: &Value) -> PostResult<C, Value> {
    let mut pung = PhpArray::new();
    if let Value::Array(custom) = get_post_custom(ctx, post_id)? {
        let mut next = 0;
        for (key, values) in custom.iter() {
            let Value::Array(values) = values else {
                continue;
            };
            if !matches!(key, Key::String(bytes) if bytes == b"enclosure") {
                continue;
            }
            for (_, enc) in values.iter() {
                let enc = enc.to_string_bytes();
                let first = enc.split(|&b| b == b'\n').next().unwrap_or(&[]);
                pung.insert(
                    Key::Int(next),
                    Value::String(wprs_php::functions::trim_default(first).to_vec()),
                );
                next += 1;
            }
        }
    }
    Ok(apply_filters(
        ctx,
        "get_enclosed",
        Value::Array(pung),
        std::slice::from_ref(post_id),
    ))
}

/// `preg_split( '/\s/', $text )`: split on every single whitespace byte.
fn split_whitespace_bytes(text: &[u8]) -> Vec<Vec<u8>> {
    text.split(|b| matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r'))
        .map(<[u8]>::to_vec)
        .collect()
}

/// `wp-includes/post.php::get_pung( $post )`.
pub fn get_pung<C: PostApiContext>(ctx: &mut C, post: &Value) -> PostResult<C, Value> {
    let Some(post) = get_post(ctx, post)? else {
        return Ok(Value::Bool(false));
    };
    let pinged = prop(&post, "pinged")
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let trimmed = wprs_php::functions::trim_default(&pinged);
    let mut list = PhpArray::new();
    for (i, part) in split_whitespace_bytes(trimmed).into_iter().enumerate() {
        list.insert(Key::Int(i as i64), Value::String(part));
    }
    Ok(apply_filters(ctx, "get_pung", Value::Array(list), &[]))
}

/// `is_post_type_viewable( $post_type )` for a post type name.
pub fn post_type_viewable<C: HookContext>(ctx: &mut C, post_type: &Value) -> bool {
    let Some(object) = get_post_type_object(post_type) else {
        return false;
    };
    let viewable = object.publicly_queryable || (object.builtin && object.public);
    let mut props = PhpArray::new();
    put(
        &mut props,
        "name",
        Value::String(object.name.as_bytes().to_vec()),
    );
    let filtered = apply_filters(
        ctx,
        "is_post_type_viewable",
        Value::Bool(viewable),
        &[Value::Object {
            class: "WP_Post_Type".to_owned(),
            properties: props,
        }],
    );
    matches!(filtered, Value::Bool(true))
}

/// `wp-includes/post.php::is_post_publicly_viewable( $post = null )`.
pub fn is_post_publicly_viewable<C: PostApiContext>(
    ctx: &mut C,
    registry: &PostStatusRegistry,
    post: &Value,
) -> PostResult<C, bool> {
    let Some(post) = get_post(ctx, post)? else {
        return Ok(false);
    };
    let post_type = get_post_type(ctx, &post)?;
    let post_status = get_post_status(ctx, &post)?;
    Ok(post_type_viewable(ctx, &post_type) && is_post_status_viewable(ctx, registry, &post_status))
}

/// `wp-includes/post.php::wp_transition_post_status( $new_status, $old_status, $post )`.
pub fn wp_transition_post_status<C: HookContext>(
    ctx: &mut C,
    registry: &PostStatusRegistry,
    new_status: &[u8],
    old_status: &[u8],
    post: &Value,
) {
    let new = Value::String(new_status.to_vec());
    let old = Value::String(old_status.to_vec());
    do_action(
        ctx,
        "transition_post_status",
        &[new.clone(), old.clone(), post.clone()],
    );
    let new_status_object = get_post_status_object(registry, &new);
    let old_status_valid = get_post_status_object(registry, &old).is_some() || old_status == b"new";
    let post_type = prop(post, "post_type").cloned().unwrap_or(Value::Null);
    let post_type_object = get_post_type_object(&post_type);
    let new_name = String::from_utf8_lossy(new_status);
    if new_status_object.is_some() && old_status_valid {
        let hook = format!("{}_to_{}", String::from_utf8_lossy(old_status), new_name);
        do_action(ctx, &hook, std::slice::from_ref(post));
    }
    if new_status_object.is_some() && post_type_object.is_some() {
        let hook = format!(
            "{}_{}",
            new_name,
            String::from_utf8_lossy(&post_type.to_string_bytes())
        );
        do_action(
            ctx,
            &hook,
            &[
                prop(post, "ID").cloned().unwrap_or(Value::Null),
                post.clone(),
                old,
            ],
        );
    }
}

/// `wp-includes/post.php::get_post_ancestors( $post )`: the parent chain as a
/// list, stopping at a loop. The IDs keep the type `post_parent` has.
pub fn get_post_ancestors<C: PostApiContext>(ctx: &mut C, post: &Value) -> PostResult<C, Value> {
    let mut ancestors = PhpArray::new();
    let Some(post) = get_post(ctx, post)? else {
        return Ok(Value::Array(ancestors));
    };
    let parent = prop(&post, "post_parent").cloned().unwrap_or(Value::Null);
    let post_id = prop(&post, "ID").cloned().unwrap_or(Value::Null);
    if php_empty(&parent) || parent == post_id {
        return Ok(Value::Array(ancestors));
    }
    let mut seen = vec![parent.clone()];
    ancestors.insert(Key::Int(0), parent.clone());
    let mut id = parent;
    while let Some(ancestor) = get_post(ctx, &id)? {
        let next = prop(&ancestor, "post_parent")
            .cloned()
            .unwrap_or(Value::Null);
        if php_empty(&next) || next == post_id || seen.contains(&next) {
            break;
        }
        ancestors.insert(Key::Int(seen.len() as i64), next.clone());
        seen.push(next.clone());
        id = next;
    }
    Ok(Value::Array(ancestors))
}

/// `wp-includes/post.php::get_page_uri( $page = 0 )`.
pub fn get_page_uri<C: PostApiContext>(ctx: &mut C, page: &Value) -> PostResult<C, Value> {
    let page = if is_wp_post(page) {
        page.clone()
    } else {
        match get_post(ctx, page)? {
            Some(page) => page,
            None => return Ok(Value::Bool(false)),
        }
    };
    let mut uri = prop(&page, "post_name").cloned().unwrap_or(Value::Null);
    // `$page->ancestors` runs get_post_ancestors() and sanitizes with the page's filter.
    let Value::Array(ancestors) = get_post_ancestors(ctx, &page)? else {
        unreachable!()
    };
    let filter = prop(&page, "filter").cloned().unwrap_or(Value::Null);
    let page_id = prop(&page, "ID").cloned().unwrap_or(Value::Null);
    for (_, parent) in ancestors.iter() {
        let parent = if filter.to_bool() {
            let mut single = PhpArray::new();
            single.insert(Key::Int(0), parent.clone());
            let sanitized = sanitize_post_field(
                ctx,
                b"ancestors",
                Value::Array(single),
                &page_id,
                &filter.to_string_bytes(),
            )?;
            match sanitized {
                Value::Array(list) => list.get(&Key::Int(0)).cloned().unwrap_or(Value::Null),
                other => other,
            }
        } else {
            parent.clone()
        };
        if let Some(parent) = get_post(ctx, &parent)? {
            let name = prop(&parent, "post_name").cloned().unwrap_or(Value::Null);
            if name.to_bool() {
                let mut joined = name.to_string_bytes();
                joined.push(b'/');
                joined.extend_from_slice(&uri.to_string_bytes());
                uri = Value::String(joined);
            }
        }
    }
    Ok(apply_filters(ctx, "get_page_uri", uri, &[page]))
}

/// `wp-includes/post.php::get_to_ping( $post )`.
pub fn get_to_ping<C: PostApiContext + wprs_formatting::url::UrlContext>(
    ctx: &mut C,
    post: &Value,
) -> PostResult<C, Value> {
    let Some(post) = get_post(ctx, post)? else {
        return Ok(Value::Bool(false));
    };
    let to_ping = prop(&post, "to_ping")
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let sanitized = wprs_formatting::links::sanitize_trackback_urls(ctx, &to_ping)
        .map_err(|_| EscapeError::Unsupported("sanitize_trackback_urls"))?;
    let mut list = PhpArray::new();
    let sanitized = sanitized.to_string_bytes();
    let parts = sanitized
        .split(|b| matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r'))
        .filter(|part| !part.is_empty());
    for (next, part) in parts.enumerate() {
        list.insert(Key::Int(next as i64), Value::String(part.to_vec()));
    }
    Ok(apply_filters(ctx, "get_to_ping", Value::Array(list), &[]))
}
