//! Small `wp-includes/post.php` writers: `set_post_type`, `add_ping`,
//! `update_attached_file`, `wp_update_attachment_metadata` and
//! `delete_post_meta_by_key`.

use crate::post_writes::model_error;
use crate::{RestContext, RestError};
use wprs_db::Field;
use wprs_hooks::apply_filters;
use wprs_model::meta::{self, MetaType};
use wprs_php::{Key, PhpArray, Value};

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn int_value(rows: u64) -> Value {
    Value::Int(rows as i64)
}

/// `set_post_type( $post_id, $post_type = 'post' )`: the rows `$wpdb->update`
/// reports.
pub fn set_post_type<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
    post_type: &[u8],
) -> Result<Value, RestError> {
    // sanitize_post_field( 'post_type', $post_type, $post_id, 'db' )
    // The default `pre_post_type` filter is sanitize_key.
    let mut value = wprs_formatting::strings::sanitize_key(ctx, post_type);
    value = apply_filters(ctx, "pre_post_type", value, &[]);
    value = apply_filters(ctx, "post_type_pre", value, &[]);
    let rows = ctx
        .update_rows(
            "posts",
            &[("post_type", Field::Text(value.to_string_bytes()))],
            &[("ID", Field::Int(post_id))],
        )
        .map_err(model_error)?;
    wprs_query::cache::clean_post_cache(ctx, &[post_id]);
    Ok(int_value(rows))
}

/// `add_ping( $post_id, $uri )`: `Value::Bool( false )` for a missing post,
/// otherwise the rows updated.
pub fn add_ping<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
    uri: &Value,
) -> Result<Value, RestError> {
    let Some(post) = crate::posts::get_post(ctx, post_id)? else {
        return Ok(Value::Bool(false));
    };
    let field = |name: &str| {
        post.iter()
            .find(|(k, _)| k == name)
            .and_then(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    let pinged = field("pinged");
    let trimmed = wprs_php::functions::trim_default(&pinged);
    // preg_split( '/\s/', $pung ) then merge or append.
    let mut pung: Vec<Vec<u8>> = trimmed
        .split(|b| matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r'))
        .map(<[u8]>::to_vec)
        .collect();
    match uri {
        Value::Array(list) => pung.extend(list.iter().map(|(_, v)| v.to_string_bytes())),
        other => pung.push(other.to_string_bytes()),
    }
    let new = Value::String(pung.join(&b'\n'));
    let new = apply_filters(ctx, "add_ping", new, &[]);
    let id = Value::String(field("ID")).to_int();
    let rows = ctx
        .update_rows(
            "posts",
            &[("pinged", Field::Text(new.to_string_bytes()))],
            &[("ID", Field::Int(id))],
        )
        .map_err(model_error)?;
    wprs_query::cache::clean_post_cache(ctx, &[id]);
    Ok(int_value(rows))
}

/// `update_attached_file( $attachment_id, $file )`; `basedir` is the uploads
/// base directory `_wp_relative_upload_path()` strips.
pub fn update_attached_file<C: RestContext>(
    ctx: &mut C,
    attachment_id: i64,
    file: &Value,
    basedir: &[u8],
) -> Result<Value, RestError> {
    if crate::posts::get_post(ctx, attachment_id)?.is_none() {
        return Ok(Value::Bool(false));
    }
    let file = apply_filters(
        ctx,
        "update_attached_file",
        file.clone(),
        &[Value::Int(attachment_id)],
    );
    let relative =
        wprs_model::post_api::_wp_relative_upload_path(ctx, &file.to_string_bytes(), basedir);
    let uid = u64::try_from(attachment_id).unwrap_or(0);
    if relative.to_bool() {
        meta::update_value(ctx, MetaType::Post, uid, b"_wp_attached_file", relative)
            .map_err(model_error)
    } else {
        Ok(Value::Bool(
            meta::delete(ctx, MetaType::Post, uid, b"_wp_attached_file").map_err(model_error)?,
        ))
    }
}

/// `wp_update_attachment_metadata( $attachment_id, $data )`.
pub fn wp_update_attachment_metadata<C: RestContext>(
    ctx: &mut C,
    attachment_id: i64,
    data: &Value,
) -> Result<Value, RestError> {
    let Some(post) = crate::posts::get_post(ctx, attachment_id)? else {
        return Ok(Value::Bool(false));
    };
    let post_id = Value::String(
        post.iter()
            .find(|(k, _)| k == "ID")
            .and_then(|(_, v)| v.clone())
            .unwrap_or_default(),
    )
    .to_int();
    let data = apply_filters(
        ctx,
        "wp_update_attachment_metadata",
        data.clone(),
        &[Value::Int(post_id)],
    );
    let uid = u64::try_from(post_id).unwrap_or(0);
    if data.to_bool() {
        meta::update_value(ctx, MetaType::Post, uid, b"_wp_attachment_metadata", data)
            .map_err(model_error)
    } else {
        Ok(Value::Bool(
            meta::delete(ctx, MetaType::Post, uid, b"_wp_attachment_metadata")
                .map_err(model_error)?,
        ))
    }
}

/// `delete_post_meta_by_key( $post_meta_key )`:
/// `delete_metadata( 'post', null, $key, '', true )`.
pub fn delete_post_meta_by_key<C: RestContext>(
    ctx: &mut C,
    key: &[u8],
) -> Result<Value, RestError> {
    if key.is_empty() || key == b"0" {
        return Ok(Value::Bool(false));
    }
    let check = apply_filters(
        ctx,
        "delete_post_metadata",
        Value::Null,
        &[
            Value::Int(0),
            Value::String(key.to_vec()),
            Value::String(Vec::new()),
            Value::Bool(true),
        ],
    );
    if !matches!(check, Value::Null) {
        return Ok(Value::Bool(check.to_bool()));
    }
    let filter = [("meta_key", Field::text(key))];
    let ids = ctx
        .select_column("postmeta", "meta_id", &filter, "meta_id")
        .map_err(model_error)?;
    if ids.is_empty() {
        return Ok(Value::Bool(false));
    }
    let objects = ctx
        .select_column("postmeta", "post_id", &filter, "meta_id")
        .map_err(model_error)?;
    let mut meta_ids = PhpArray::new();
    for (i, id) in ids.iter().enumerate() {
        meta_ids.insert(Key::Int(i as i64), Value::String(id.clone()));
    }
    let meta_ids = Value::Array(meta_ids);
    let args = [
        meta_ids.clone(),
        Value::Int(0),
        Value::String(key.to_vec()),
        Value::String(Vec::new()),
    ];
    wprs_hooks::do_action(ctx, "delete_post_meta", &args);
    wprs_hooks::do_action(ctx, "delete_postmeta", std::slice::from_ref(&meta_ids));
    wprs_model::take_deferred(ctx).map_err(model_error)?;
    let count = ctx.delete_rows("postmeta", &filter).map_err(model_error)?;
    if count == 0 {
        return Ok(Value::Bool(false));
    }
    for object in objects {
        let object_id = Value::String(object).to_int();
        wprs_query::cache::clean_meta_cache(ctx, wprs_query::cache::MetaGroup::Post, object_id);
    }
    wprs_hooks::do_action(ctx, "deleted_post_meta", &args);
    wprs_hooks::do_action(ctx, "deleted_postmeta", std::slice::from_ref(&meta_ids));
    Ok(Value::Bool(true))
}

fn php_empty(value: &Value) -> bool {
    !value.to_bool()
}

/// `new WP_Error( $code, $message )` as `get_object_vars()` shows it.
fn wp_error(code: &str, message: &str) -> Value {
    let mut messages = PhpArray::new();
    messages.insert(Key::Int(0), Value::String(message.as_bytes().to_vec()));
    let mut errors = PhpArray::new();
    errors.insert(
        Key::from_bytes(code.as_bytes().to_vec()),
        Value::Array(messages),
    );
    let mut properties = PhpArray::new();
    properties.insert(Key::from_bytes(b"errors".to_vec()), Value::Array(errors));
    properties.insert(
        Key::from_bytes(b"error_data".to_vec()),
        Value::Array(PhpArray::new()),
    );
    Value::Object {
        class: "WP_Error".to_owned(),
        properties,
    }
}

/// `wp_set_post_terms( $post_id, $terms, $taxonomy, $append )` for the core
/// post taxonomies (`category`, `post_tag`, `post_format`).
pub fn wp_set_post_terms<C: RestContext>(
    ctx: &mut C,
    post_id: &Value,
    terms: &Value,
    taxonomy: &str,
    append: bool,
) -> Result<Value, RestError> {
    let post_id = post_id.to_int();
    if post_id == 0 {
        return Ok(Value::Bool(false));
    }
    let mut list: Vec<Value> = if php_empty(terms) {
        Vec::new()
    } else if let Value::Array(items) = terms {
        items.iter().map(|(_, v)| v.clone()).collect()
    } else {
        let text = terms.to_string_bytes();
        let trimmed: &[u8] = {
            let is_trim = |b: &u8| matches!(*b, b' ' | b'\n' | b'\t' | b'\r' | 0 | 0x0b | b',');
            let start = text.iter().position(|b| !is_trim(b)).unwrap_or(text.len());
            let end = text
                .iter()
                .rposition(|b| !is_trim(b))
                .map_or(start, |i| i + 1);
            &text[start..end]
        };
        trimmed
            .split(|b| *b == b',')
            .map(|part| Value::String(part.to_vec()))
            .collect()
    };
    if taxonomy == "category" {
        // is_taxonomy_hierarchical(): array_unique( array_map( 'intval', ... ) ).
        let mut ids: Vec<i64> = Vec::new();
        for term in &list {
            let id = term.to_int();
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        list = ids.into_iter().map(Value::Int).collect();
    }
    let terms: Vec<crate::object_terms::ObjectTerm> = list
        .iter()
        .map(|term| match term {
            Value::Int(id) => crate::object_terms::ObjectTerm::Id(*id),
            other => crate::object_terms::ObjectTerm::Name(other.to_string_bytes()),
        })
        .collect();
    match crate::object_terms::wp_set_object_terms_typed(ctx, post_id, &terms, taxonomy, append)? {
        Ok(ids) => {
            let mut out = PhpArray::new();
            for (i, (id, inserted)) in ids.into_iter().enumerate() {
                // wp_insert_term() gives ints; term_exists() gives database strings.
                let id = if inserted {
                    Value::Int(id)
                } else {
                    Value::String(id.to_string().into_bytes())
                };
                out.insert(Key::Int(i as i64), id);
            }
            Ok(Value::Array(out))
        }
        Err(error) => Ok(wp_error(error.code, &error.message)),
    }
}

/// `wp_set_post_tags( $post_id, $tags, $append )`.
pub fn wp_set_post_tags<C: RestContext>(
    ctx: &mut C,
    post_id: &Value,
    tags: &Value,
    append: bool,
) -> Result<Value, RestError> {
    wp_set_post_terms(ctx, post_id, tags, "post_tag", append)
}

/// `wp_add_post_tags( $post_id, $tags )`.
pub fn wp_add_post_tags<C: RestContext>(
    ctx: &mut C,
    post_id: &Value,
    tags: &Value,
) -> Result<Value, RestError> {
    wp_set_post_tags(ctx, post_id, tags, true)
}

/// `wp_set_post_categories( $post_id, $post_categories, $append )`.
pub fn wp_set_post_categories<C: RestContext>(
    ctx: &mut C,
    post_id: &Value,
    categories: &Value,
    append: bool,
) -> Result<Value, RestError> {
    let id = post_id.to_int();
    let (post_type, post_status) = match crate::posts::get_post(ctx, id)? {
        Some(row) => {
            let field = |name: &str| {
                row.iter()
                    .find(|(k, _)| k == name)
                    .and_then(|(_, v)| v.clone())
                    .unwrap_or_default()
            };
            (field("post_type"), field("post_status"))
        }
        None => (Vec::new(), Vec::new()),
    };
    let mut list: Vec<Value> = match categories {
        Value::Array(items) => items.iter().map(|(_, v)| v.clone()).collect(),
        Value::Null => Vec::new(),
        other => vec![other.clone()],
    };
    let mut append = append;
    if list.is_empty() {
        let extra = apply_filters(
            ctx,
            "default_category_post_types",
            Value::Array(PhpArray::new()),
            &[],
        );
        let mut types: Vec<Vec<u8>> = match extra {
            Value::Array(items) => items.iter().map(|(_, v)| v.to_string_bytes()).collect(),
            _ => Vec::new(),
        };
        types.push(b"post".to_vec());
        if types.contains(&post_type) && post_type == b"post" && post_status != b"auto-draft" {
            let default = wprs_options::get(ctx, "default_category", None)?;
            list = vec![default];
            append = false;
        }
    } else if list.len() == 1 && list[0] == Value::String(Vec::new()) {
        return Ok(Value::Bool(true));
    }
    let mut array = PhpArray::new();
    for (i, v) in list.into_iter().enumerate() {
        array.insert(Key::Int(i as i64), v);
    }
    wp_set_post_terms(ctx, post_id, &Value::Array(array), "category", append)
}

fn object_field(post: &Value, name: &str) -> Value {
    match post {
        Value::Object { properties, .. } | Value::Array(properties) => properties
            .get_bytes(name.as_bytes())
            .cloned()
            .unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

fn is_text(value: &Value, expected: &[u8]) -> bool {
    matches!(value, Value::String(s) if s == expected)
}

/// The meta values as `(array) get_post_meta( $post_id, $key )`.
fn meta_list<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
    key: &str,
) -> Result<Vec<Value>, RestError> {
    let prefix = ctx.table_prefix();
    Ok(ctx
        .query_column(&format!(
            "SELECT meta_value FROM {prefix}postmeta WHERE post_id = {post_id} AND meta_key = '{key}' ORDER BY meta_id ASC"
        ))?
        .into_iter()
        .map(|v| wprs_php::decode_stored(&v))
        .collect())
}

/// `is_post_type_hierarchical( $post_type )` for the core types.
fn hierarchical(post_type: &Value) -> bool {
    wprs_model::post_api::is_post_type_hierarchical(post_type)
}

fn publishable(post: &Value) -> bool {
    let status = object_field(post, "post_status");
    let post_type = object_field(post, "post_type");
    (is_text(&status, b"publish")
        || (is_text(&post_type, b"attachment") && is_text(&status, b"inherit")))
        && !hierarchical(&post_type)
}

/// `wp_check_for_changed_slugs( $post_id, $post, $post_before )`.
pub fn wp_check_for_changed_slugs<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
    post: &Value,
    post_before: &Value,
) -> Result<(), RestError> {
    let name = object_field(post, "post_name");
    let before = object_field(post_before, "post_name");
    if name == before {
        return Ok(());
    }
    if !publishable(post) {
        return Ok(());
    }
    let old_slugs = meta_list(ctx, post_id, "_wp_old_slug")?;
    let uid = u64::try_from(post_id).unwrap_or(0);
    if before.to_bool() && !old_slugs.contains(&before) {
        meta::add(ctx, MetaType::Post, uid, b"_wp_old_slug", before, false).map_err(model_error)?;
    }
    if old_slugs.contains(&name) {
        meta::delete_matching(ctx, MetaType::Post, uid, b"_wp_old_slug", Some(&name))
            .map_err(model_error)?;
    }
    Ok(())
}

/// `gmdate( 'Y-m-d', strtotime( $date ) )` for a `Y-m-d H:i:s` string.
fn date_part(date: &Value) -> Result<Vec<u8>, RestError> {
    let text = date.to_string_bytes();
    let ok = text.len() >= 10
        && text[..10].iter().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                *b == b'-'
            } else {
                b.is_ascii_digit()
            }
        });
    let year = Value::String(text.get(..4).unwrap_or_default().to_vec()).to_int();
    let month = Value::String(text.get(5..7).unwrap_or_default().to_vec()).to_int();
    let day = Value::String(text.get(8..10).unwrap_or_default().to_vec()).to_int();
    if !ok || year == 0 || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return Err(RestError::Unsupported(
            "strtotime outside valid Y-m-d dates".into(),
        ));
    }
    Ok(text[..10].to_vec())
}

/// `wp_check_for_changed_dates( $post_id, $post, $post_before )`.
pub fn wp_check_for_changed_dates<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
    post: &Value,
    post_before: &Value,
) -> Result<(), RestError> {
    let previous = Value::String(date_part(&object_field(post_before, "post_date"))?);
    let new = Value::String(date_part(&object_field(post, "post_date"))?);
    if new == previous {
        return Ok(());
    }
    if !publishable(post) {
        return Ok(());
    }
    let old_dates = meta_list(ctx, post_id, "_wp_old_date")?;
    let uid = u64::try_from(post_id).unwrap_or(0);
    if previous.to_bool() && !old_dates.contains(&previous) {
        meta::add(ctx, MetaType::Post, uid, b"_wp_old_date", previous, false)
            .map_err(model_error)?;
    }
    if old_dates.contains(&new) {
        meta::delete_matching(ctx, MetaType::Post, uid, b"_wp_old_date", Some(&new))
            .map_err(model_error)?;
    }
    Ok(())
}

/// `wp_delete_auto_drafts()`: force-deletes the auto-drafts older than seven days.
pub fn wp_delete_auto_drafts<C: RestContext>(ctx: &mut C) -> Result<(), RestError> {
    let prefix = ctx.table_prefix();
    let ids = ctx.query_column(&format!(
        "SELECT ID FROM {prefix}posts WHERE post_status = 'auto-draft' AND DATE_SUB( NOW(), INTERVAL 7 DAY ) > post_date"
    ))?;
    for id in ids {
        crate::wp_delete_post(ctx, Value::String(id).to_int(), true)?;
    }
    Ok(())
}

/// `( name, supports editor, show_in_rest, embeddable )` for the core post types.
const CORE_TYPES: &[(&str, bool, bool, bool)] = &[
    ("post", true, true, true),
    ("page", true, true, true),
    ("attachment", false, true, true),
    ("revision", false, false, false),
    ("nav_menu_item", true, true, false),
    ("custom_css", false, false, false),
    ("customize_changeset", false, false, false),
    ("oembed_cache", true, false, false),
    ("user_request", true, false, false),
    ("wp_block", true, true, false),
    ("wp_template", true, true, false),
    ("wp_template_part", true, true, false),
    ("wp_global_styles", true, true, false),
    ("wp_navigation", true, true, false),
    ("wp_font_family", false, true, false),
    ("wp_font_face", false, true, false),
];

fn core_type(post_type: &Value) -> Option<&'static (&'static str, bool, bool, bool)> {
    let Value::String(name) = post_type else {
        return None;
    };
    CORE_TYPES
        .iter()
        .find(|t| t.0.as_bytes() == name.as_slice())
}

/// `use_block_editor_for_post_type( $post_type )`.
pub fn use_block_editor_for_post_type<C: RestContext>(ctx: &mut C, post_type: &Value) -> Value {
    let Some(&(_, editor, show_in_rest, _)) = core_type(post_type) else {
        return Value::Bool(false);
    };
    if !editor || !show_in_rest {
        return Value::Bool(false);
    }
    apply_filters(
        ctx,
        "use_block_editor_for_post_type",
        Value::Bool(true),
        std::slice::from_ref(post_type),
    )
}

fn post_type_of<C: RestContext>(ctx: &mut C, post_id: i64) -> Result<Option<Value>, RestError> {
    Ok(crate::posts::get_post(ctx, post_id)?.map(|row| {
        Value::String(
            row.iter()
                .find(|(k, _)| k == "post_type")
                .and_then(|(_, v)| v.clone())
                .unwrap_or_default(),
        )
    }))
}

/// `use_block_editor_for_post( $post )` for a post ID outside wp-admin.
pub fn use_block_editor_for_post<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
) -> Result<Value, RestError> {
    let Some(post_type) = post_type_of(ctx, post_id)? else {
        return Ok(Value::Bool(false));
    };
    let use_block_editor = use_block_editor_for_post_type(ctx, &post_type);
    Ok(apply_filters(
        ctx,
        "use_block_editor_for_post",
        use_block_editor,
        &[Value::Int(post_id)],
    ))
}

/// `is_post_embeddable( $post )` for a post ID.
pub fn is_post_embeddable<C: RestContext>(ctx: &mut C, post_id: i64) -> Result<Value, RestError> {
    let Some(post_type) = post_type_of(ctx, post_id)? else {
        return Ok(Value::Bool(false));
    };
    let Some(&(_, _, _, embeddable)) = core_type(&post_type) else {
        return Ok(Value::Bool(false));
    };
    Ok(apply_filters(
        ctx,
        "is_post_embeddable",
        Value::Bool(embeddable),
        &[Value::Int(post_id)],
    ))
}

/// `wp_untrash_post_set_previous_status( $new_status, $post_id, $previous_status )`.
pub fn wp_untrash_post_set_previous_status(previous_status: &Value) -> Value {
    previous_status.clone()
}

/// `_reset_front_page_settings_for_post( $post_id )` for an existing post.
pub fn reset_front_page_settings_for_post<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
) -> Result<(), RestError> {
    let Some(post_type) = post_type_of(ctx, post_id)? else {
        return Ok(());
    };
    let none = Value::Null;
    if matches!(&post_type, Value::String(t) if t == b"page") {
        if wprs_options::get(ctx, "page_on_front", None)?.to_int() == post_id {
            wprs_options::update(ctx, "show_on_front", text("posts"), &none)?;
            wprs_options::update(ctx, "page_on_front", Value::Int(0), &none)?;
        }
        if wprs_options::get(ctx, "page_for_posts", None)?.to_int() == post_id {
            wprs_options::update(ctx, "page_for_posts", Value::Int(0), &none)?;
        }
    }
    // unstick_post( $post->ID )
    if let Value::Array(stickies) = wprs_options::get(ctx, "sticky_posts", None)? {
        let mut ids: Vec<i64> = Vec::new();
        for (_, value) in stickies.iter() {
            let n = value.to_int();
            if !ids.contains(&n) {
                ids.push(n);
            }
        }
        if let Some(at) = ids.iter().position(|n| *n == post_id) {
            ids.remove(at);
            let mut list = PhpArray::new();
            for (i, n) in ids.into_iter().enumerate() {
                list.insert(Key::Int(i as i64), Value::Int(n));
            }
            wprs_options::update(ctx, "sticky_posts", Value::Array(list), &none)?;
        }
    }
    Ok(())
}

/// `_reset_privacy_policy_page_for_post( $post_id )`.
pub fn reset_privacy_policy_page_for_post<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
) -> Result<(), RestError> {
    let is_page = matches!(post_type_of(ctx, post_id)?, Some(Value::String(t)) if t == b"page");
    if is_page && wprs_options::get(ctx, "wp_page_for_privacy_policy", None)?.to_int() == post_id {
        wprs_options::update(
            ctx,
            "wp_page_for_privacy_policy",
            Value::Int(0),
            &Value::Null,
        )?;
    }
    Ok(())
}

/// `get_private_posts_cap_sql( $post_type )`: `get_posts_by_author_sql( $post_type, false )`.
pub fn get_private_posts_cap_sql<C: RestContext>(
    ctx: &mut C,
    post_type: &Value,
) -> Result<Value, RestError> {
    let types: Vec<Value> = match post_type {
        Value::Array(list) => list.iter().map(|(_, v)| v.clone()).collect(),
        other => vec![other.clone()],
    };
    let user = i64::try_from(wprs_auth::capabilities::CapabilityContext::current_user_id(
        ctx,
    ))
    .unwrap_or(0);
    let mut clauses: Vec<String> = Vec::new();
    for post_type in types {
        let Value::String(name) = &post_type else {
            continue;
        };
        let Some(caps) = wprs_auth::capabilities::post_type(name) else {
            continue;
        };
        let read_private = caps
            .get("read_private_posts")
            .unwrap_or("read_private_posts");
        let filtered = wprs_hooks::apply_filters_deprecated(
            ctx,
            "pub_priv_sql_capability",
            &[Value::String(Vec::new())],
            b"3.2.0",
            b"",
            b"",
            false,
        );
        let can = if filtered.to_bool() {
            true
        } else {
            wprs_auth::capabilities::current_user_can(ctx, read_private.as_bytes(), &[])
                .map_err(|_| RestError::Database)?
        };
        let mut status_sql = "post_status = 'publish'".to_owned();
        if can {
            status_sql.push_str(" OR post_status = 'private'");
        } else if user != 0 {
            status_sql.push_str(&format!(
                " OR post_status = 'private' AND post_author = {user}"
            ));
        }
        clauses.push(format!(
            "( post_type = '{}' AND ( {status_sql} ) )",
            String::from_utf8_lossy(name)
        ));
    }
    if clauses.is_empty() {
        return Ok(text("1 = 0"));
    }
    Ok(Value::String(
        format!("( {} )", clauses.join(" OR ")).into_bytes(),
    ))
}

/// `wp_get_post_parent_id( $id )`: the parent, or `None` for `false`.
fn post_parent_of<C: RestContext>(ctx: &mut C, id: i64) -> Result<Option<i64>, RestError> {
    Ok(crate::posts::get_post(ctx, id)?.map(|row| {
        Value::String(
            row.iter()
                .find(|(k, _)| k == "post_parent")
                .and_then(|(_, v)| v.clone())
                .unwrap_or_default(),
        )
        .to_int()
    }))
}

/// `wp_find_hierarchy_loop_tortoise_hare()` over the post parent callback.
fn tortoise_hare<C: RestContext>(
    ctx: &mut C,
    start: i64,
    override_: &[(i64, i64)],
    return_loop: bool,
) -> Result<(Option<i64>, Vec<i64>), RestError> {
    let step = |ctx: &mut C, id: i64| -> Result<Option<i64>, RestError> {
        // `$override[ $id ] ?? callback( $id )`: false and 0 both end the walk.
        if let Some((_, parent)) = override_.iter().find(|(k, _)| *k == id) {
            return Ok(Some(*parent).filter(|p| *p != 0));
        }
        Ok(post_parent_of(ctx, id)?.filter(|p| *p != 0))
    };
    let (mut tortoise, mut hare) = (start, start);
    let mut found: Vec<i64> = Vec::new();
    while tortoise != 0 {
        let Some(evanescent) = step(ctx, hare)? else {
            break;
        };
        let Some(next_hare) = step(ctx, evanescent)? else {
            break;
        };
        hare = next_hare;
        if return_loop {
            for id in [tortoise, evanescent, hare] {
                if !found.contains(&id) {
                    found.push(id);
                }
            }
        }
        if tortoise == evanescent || tortoise == hare {
            return Ok((Some(tortoise), found));
        }
        tortoise = step(ctx, tortoise)?.unwrap_or(0);
    }
    Ok((None, found))
}

/// `wp_find_hierarchy_loop( 'wp_get_post_parent_id', $start, $start_parent )`: the
/// IDs in the loop (in discovery order), empty for none.
pub fn wp_find_hierarchy_loop<C: RestContext>(
    ctx: &mut C,
    start: i64,
    start_parent: i64,
) -> Result<Vec<i64>, RestError> {
    let override_ = [(start, start_parent)];
    let (member, _) = tortoise_hare(ctx, start, &override_, false)?;
    let Some(member) = member.filter(|m| *m != 0) else {
        return Ok(Vec::new());
    };
    Ok(tortoise_hare(ctx, member, &override_, true)?.1)
}

/// `wp_check_post_hierarchy_for_loops( $post_parent, $post_id )`. Breaking a loop
/// moves its members to the top level (`wp_update_post` with `post_parent` 0).
pub fn wp_check_post_hierarchy_for_loops<C: RestContext>(
    ctx: &mut C,
    post_parent: i64,
    post_id: i64,
) -> Result<i64, RestError> {
    if post_parent == 0 {
        return Ok(0);
    }
    if post_id == 0 {
        return Ok(post_parent);
    }
    if post_parent == post_id {
        return Ok(0);
    }
    let members = wp_find_hierarchy_loop(ctx, post_id, post_parent)?;
    if members.is_empty() {
        return Ok(post_parent);
    }
    if members.contains(&post_id) {
        return Ok(0);
    }
    for member in members {
        let Some(mut post) = crate::posts::get_post(ctx, member)? else {
            continue;
        };
        let field = |post: &wprs_query::Row, name: &str| {
            post.iter()
                .find(|(k, _)| k == name)
                .and_then(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        if field(&post, "post_type") != b"page" {
            return Err(RestError::Unsupported(
                "loop members other than pages".into(),
            ));
        }
        let now = wprs_auth::cookie::AuthContext::now(ctx);
        let slug = crate::post_save::unique_post_slug(
            ctx,
            field(&post, "post_name"),
            member,
            &field(&post, "post_status"),
            &crate::posts::PAGE,
            0,
        )?;
        let local = crate::post_writes::site_time(ctx, now)?;
        ctx.update_rows(
            "posts",
            &[
                ("post_parent", Field::Int(0)),
                ("post_name", Field::Text(slug)),
                ("post_modified", Field::Text(local)),
                (
                    "post_modified_gmt",
                    Field::Text(wprs_php::date::gmdate_mysql(now).into_bytes()),
                ),
            ],
            &[("ID", Field::Int(member))],
        )
        .map_err(model_error)?;
        for (name, value) in [
            ("post_parent", b"0".to_vec()),
            ("post_modified", crate::post_writes::site_time(ctx, now)?),
            (
                "post_modified_gmt",
                wprs_php::date::gmdate_mysql(now).into_bytes(),
            ),
        ] {
            crate::post_writes::set(&mut post, name, value);
        }
        // wp_update_post() -> wp_save_post_revision(): pages keep revisions.
        crate::post_updates::save_revision(ctx, member, &post)?;
        wprs_query::cache::clean_post_cache(ctx, &[member]);
    }
    Ok(post_parent)
}

/// `wp_get_post_terms( $post_id, $taxonomy, $args )` for a single post with
/// `fields` of `all` (term rows), `ids`, `names`, `slugs` or `tt_ids` and
/// `orderby` of name, slug, term_id or count.
pub fn wp_get_post_terms<C: RestContext>(
    ctx: &mut C,
    post_id: &Value,
    taxonomy: &[u8],
    args: &Value,
) -> Result<Value, RestError> {
    let mut defaults = PhpArray::new();
    defaults.insert(Key::from_bytes(b"fields".to_vec()), text("all"));
    let parsed = wprs_formatting::query_arg::wp_parse_args(ctx, args, &Value::Array(defaults));
    let get = |name: &str| parsed.get_bytes(name.as_bytes()).cloned();
    let fields = match get("fields") {
        Some(Value::String(f)) => String::from_utf8_lossy(&f).into_owned(),
        _ => "all".to_owned(),
    };
    let orderby = match get("orderby") {
        Some(Value::String(o)) => String::from_utf8_lossy(&o).to_ascii_lowercase(),
        _ => "name".to_owned(),
    };
    let order = match get("order") {
        Some(Value::String(o)) if o.eq_ignore_ascii_case(b"desc") => "DESC",
        _ => "ASC",
    };
    let column = match orderby.as_str() {
        "name" => "t.name",
        "slug" => "t.slug",
        "term_id" | "id" => "t.term_id",
        "count" => "tt.count",
        _ => return Err(RestError::Unsupported("wp_get_post_terms orderby".into())),
    };
    if !matches!(
        fields.as_str(),
        "all" | "ids" | "names" | "slugs" | "tt_ids"
    ) || (get("number").is_some()
        || get("offset").is_some()
        || get("hide_empty").is_some()
        || get("include").is_some()
        || get("exclude").is_some()
        || get("search").is_some())
    {
        return Err(RestError::Unsupported("wp_get_post_terms arguments".into()));
    }
    let taxonomy_name = String::from_utf8_lossy(taxonomy).into_owned();
    if !matches!(
        taxonomy_name.as_str(),
        "category" | "post_tag" | "post_format" | "nav_menu" | "link_category"
    ) {
        let mut messages = PhpArray::new();
        messages.insert(Key::Int(0), text("Invalid taxonomy."));
        let mut errors = PhpArray::new();
        errors.insert(
            Key::from_bytes(b"invalid_taxonomy".to_vec()),
            Value::Array(messages),
        );
        let mut properties = PhpArray::new();
        properties.insert(Key::from_bytes(b"errors".to_vec()), Value::Array(errors));
        properties.insert(
            Key::from_bytes(b"error_data".to_vec()),
            Value::Array(PhpArray::new()),
        );
        return Ok(Value::Object {
            class: "WP_Error".to_owned(),
            properties,
        });
    }
    let prefix = ctx.table_prefix();
    let id = post_id.to_int();
    let rows = ctx.query_rows(&format!(
        "SELECT t.*, tt.* FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON tt.term_id = t.term_id INNER JOIN {prefix}term_relationships AS tr ON tr.term_taxonomy_id = tt.term_taxonomy_id WHERE tt.taxonomy IN ('{taxonomy_name}') AND tr.object_id IN ({id}) ORDER BY {column} {order}"
    ))?;
    let field = |row: &wprs_query::Row, name: &str| {
        row.iter()
            .find(|(k, _)| k == name)
            .and_then(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    let mut out = PhpArray::new();
    for (i, row) in rows.iter().enumerate() {
        let value = match fields.as_str() {
            "ids" => Value::Int(Value::String(field(row, "term_id")).to_int()),
            "tt_ids" => Value::Int(Value::String(field(row, "term_taxonomy_id")).to_int()),
            "names" => Value::String(field(row, "name")),
            "slugs" => Value::String(field(row, "slug")),
            _ => {
                let mut term = PhpArray::new();
                for (k, v) in [
                    (
                        "term_id",
                        Value::Int(Value::String(field(row, "term_id")).to_int()),
                    ),
                    ("name", Value::String(field(row, "name"))),
                    ("slug", Value::String(field(row, "slug"))),
                    ("taxonomy", Value::String(field(row, "taxonomy"))),
                ] {
                    term.insert(Key::from_bytes(k.as_bytes().to_vec()), v);
                }
                Value::Array(term)
            }
        };
        out.insert(Key::Int(i as i64), value);
    }
    Ok(Value::Array(out))
}

/// `wp_get_post_tags( $post_id, $args )`.
pub fn wp_get_post_tags<C: RestContext>(
    ctx: &mut C,
    post_id: &Value,
    args: &Value,
) -> Result<Value, RestError> {
    wp_get_post_terms(ctx, post_id, b"post_tag", args)
}

/// `wp_add_trashed_suffix_to_post_name_for_post( $post )`: the post's new
/// slug. A missing post leaves only the bare suffix, as in PHP.
pub fn wp_add_trashed_suffix_to_post_name_for_post<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
) -> Result<Vec<u8>, RestError> {
    let Some(post) = crate::posts::get_post(ctx, post_id)? else {
        return Ok(b"__trashed".to_vec());
    };
    let name = wprs_query::wp_query::post_field(&post, "post_name")
        .unwrap_or_default()
        .to_vec();
    if name.ends_with(b"__trashed") {
        return Ok(name);
    }
    let id = wprs_query::wp_query::post_id(&post);
    meta::add(
        ctx,
        MetaType::Post,
        u64::try_from(id).unwrap_or(0),
        b"_wp_desired_post_slug",
        Value::String(name.clone()),
        false,
    )
    .map_err(model_error)?;
    let mut new_name = wprs_model::post_api::_truncate_post_slug(&name, 191);
    new_name.extend_from_slice(b"__trashed");
    ctx.update_rows(
        "posts",
        &[("post_name", Field::Text(new_name.clone()))],
        &[("ID", Field::Int(id))],
    )
    .map_err(model_error)?;
    wprs_query::post_functions::clean_post_cache(ctx, &Value::Int(id))?;
    Ok(new_name)
}

/// `wp_add_trashed_suffix_to_post_name_for_trashed_posts( $post_name, $post_id )`.
pub fn wp_add_trashed_suffix_to_post_name_for_trashed_posts<C: RestContext>(
    ctx: &mut C,
    post_name: &[u8],
    post_id: i64,
) -> Result<(), RestError> {
    let key = |name: &str| Key::from_bytes(name.as_bytes().to_vec());
    let mut exclude = PhpArray::new();
    exclude.insert(Key::Int(0), Value::Int(post_id));
    let mut args = PhpArray::new();
    args.insert(key("name"), Value::String(post_name.to_vec()));
    args.insert(key("post_status"), Value::String(b"trash".to_vec()));
    args.insert(key("post_type"), Value::String(b"any".to_vec()));
    args.insert(key("nopaging"), Value::Bool(true));
    args.insert(key("post__not_in"), Value::Array(exclude));
    let posts = wprs_query::post_functions::get_posts(ctx, &Value::Array(args))?;
    for post in posts {
        let id = wprs_query::wp_query::post_id(&post);
        wp_add_trashed_suffix_to_post_name_for_post(ctx, id)?;
    }
    Ok(())
}

/// `wp_trash_post_comments( $post )`: `Null` when there is nothing to do,
/// otherwise the rows `$wpdb->update` reports.
pub fn wp_trash_post_comments<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
) -> Result<Value, RestError> {
    let Some(post) = crate::posts::get_post(ctx, post_id)? else {
        return Ok(Value::Null);
    };
    let id = wprs_query::wp_query::post_id(&post);
    wprs_hooks::do_action(ctx, "trash_post_comments", &[Value::Int(id)]);
    let prefix = ctx.table_prefix();
    let rows = ctx.query_rows(&format!(
        "SELECT comment_ID, comment_approved FROM {prefix}comments WHERE comment_post_ID = {id}"
    ))?;
    if rows.is_empty() {
        return Ok(Value::Null);
    }
    let mut statuses = PhpArray::new();
    let mut comment_ids = Vec::new();
    for row in &rows {
        let comment_id = Value::String(
            wprs_query::wp_query::post_field(row, "comment_ID")
                .unwrap_or_default()
                .to_vec(),
        )
        .to_int();
        let approved = wprs_query::wp_query::post_field(row, "comment_approved")
            .unwrap_or_default()
            .to_vec();
        statuses.insert(Key::Int(comment_id), Value::String(approved));
        comment_ids.push(comment_id);
    }
    meta::add(
        ctx,
        MetaType::Post,
        u64::try_from(id).unwrap_or(0),
        b"_wp_trash_meta_comments_status",
        Value::Array(statuses.clone()),
        false,
    )
    .map_err(model_error)?;
    let updated = ctx
        .update_rows(
            "comments",
            &[("comment_approved", Field::text("post-trashed"))],
            &[("comment_post_ID", Field::Int(id))],
        )
        .map_err(model_error)?;
    crate::require_unhooked(ctx, "clean_comment_cache")?;
    wprs_query::cache::clean_comment_cache(ctx, &comment_ids);
    wprs_hooks::do_action(
        ctx,
        "trashed_post_comments",
        &[Value::Int(id), Value::Array(statuses)],
    );
    Ok(int_value(updated))
}

/// `wp_untrash_post_comments( $post )`: `Null` for a missing post or after
/// restoring, `true` when no statuses were saved.
pub fn wp_untrash_post_comments<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
) -> Result<Value, RestError> {
    let Some(post) = crate::posts::get_post(ctx, post_id)? else {
        return Ok(Value::Null);
    };
    let id = wprs_query::wp_query::post_id(&post);
    crate::require_unhooked(ctx, "get_post_metadata")?;
    let statuses = meta_list(ctx, id, "_wp_trash_meta_comments_status")?
        .into_iter()
        .next()
        .unwrap_or(Value::Bool(false));
    let Value::Array(statuses) = statuses else {
        return Ok(Value::Bool(true));
    };
    if statuses.iter().next().is_none() {
        return Ok(Value::Bool(true));
    }
    wprs_hooks::do_action(ctx, "untrash_post_comments", &[Value::Int(id)]);
    // Group the comment IDs by their saved status, in first-seen order.
    let mut groups: Vec<(Vec<u8>, Vec<i64>)> = Vec::new();
    let mut comment_ids = Vec::new();
    for (comment_id, status) in statuses.iter() {
        let comment_id = match comment_id {
            Key::Int(n) => *n,
            Key::String(s) => Value::String(s.clone()).to_int(),
        };
        comment_ids.push(comment_id);
        let status = status.to_string_bytes();
        match groups.iter_mut().find(|(s, _)| *s == status) {
            Some((_, list)) => list.push(comment_id),
            None => groups.push((status, vec![comment_id])),
        }
    }
    for (status, list) in groups {
        let status = if status == b"post-trashed" {
            b"0".to_vec()
        } else {
            status
        };
        // UPDATE comments SET comment_approved = %s WHERE comment_ID IN (...)
        for comment_id in list {
            ctx.update_rows(
                "comments",
                &[("comment_approved", Field::Text(status.clone()))],
                &[("comment_ID", Field::Int(comment_id))],
            )
            .map_err(model_error)?;
        }
    }
    crate::require_unhooked(ctx, "clean_comment_cache")?;
    wprs_query::cache::clean_comment_cache(ctx, &comment_ids);
    meta::delete(
        ctx,
        MetaType::Post,
        u64::try_from(id).unwrap_or(0),
        b"_wp_trash_meta_comments_status",
    )
    .map_err(model_error)?;
    wprs_hooks::do_action(ctx, "untrashed_post_comments", &[Value::Int(id)]);
    Ok(Value::Null)
}

fn row_text(row: &wprs_query::Row, name: &str) -> Vec<u8> {
    wprs_query::wp_query::post_field(row, name)
        .unwrap_or_default()
        .to_vec()
}

/// `_transition_post_status( $new_status, $old_status, $post )`.
pub fn _transition_post_status<C: RestContext>(
    ctx: &mut C,
    new_status: &[u8],
    old_status: &[u8],
    post_id: i64,
) -> Result<(), RestError> {
    // A missing post still clears the status caches, with an empty post type.
    let post = crate::posts::get_post(ctx, post_id)?;
    let id = post.as_ref().map_or(0, wprs_query::wp_query::post_id);
    let post_type = post
        .as_ref()
        .map(|post| row_text(post, "post_type"))
        .unwrap_or_default();
    if let (Some(post), true) = (&post, old_status != b"publish" && new_status == b"publish") {
        // Reset GUID if transitioning to publish and it is empty.
        if row_text(post, "guid").is_empty() {
            let link = wprs_feeds::permalinks::get_permalink(ctx, post)
                .map_err(|_| RestError::Database)?;
            ctx.update_rows(
                "posts",
                &[("guid", Field::Text(link))],
                &[("ID", Field::Int(id))],
            )
            .map_err(model_error)?;
        }
        wprs_hooks::do_action_deprecated(
            ctx,
            "private_to_published",
            &[Value::Int(id)],
            b"2.3.0",
            b"private_to_publish",
            b"",
            false,
        );
    }
    // If published posts changed clear the lastpostmodified cache.
    if new_status == b"publish" || old_status == b"publish" {
        for timezone in ["server", "gmt", "blog"] {
            for key in [
                format!("lastpostmodified:{timezone}"),
                format!("lastpostdate:{timezone}"),
                format!(
                    "lastpostdate:{timezone}:{}",
                    String::from_utf8_lossy(&post_type)
                ),
            ] {
                let _ = ctx
                    .cache()
                    .delete(&Value::String(key.into_bytes()), b"timeinfo");
            }
        }
    }
    if new_status != old_status {
        for perm in [&b""[..], b"readable"] {
            // `readable` only differs for a logged-in user without read_private_posts.
            let uid = wprs_query::QueryContext::current_user_id(ctx);
            let can_read = match wprs_auth::capabilities::post_type(&post_type) {
                Some(caps) => wprs_auth::capabilities::current_user_can(
                    ctx,
                    caps.get("read_private_posts")
                        .unwrap_or("read_private_posts")
                        .as_bytes(),
                    &[],
                )
                .map_err(|_| RestError::Database)?,
                None => false,
            };
            let key = wprs_model::post_api::_count_posts_cache_key(&post_type, perm, uid, can_read);
            let _ = ctx.cache().delete(&Value::String(key), b"counts");
        }
    }
    // Always clears the hook in case the post status bounced from future to draft.
    if post.is_some() {
        crate::cron::clear_scheduled_hook(ctx, "publish_future_post", &[id])?;
    }
    Ok(())
}

/// `_publish_post_hook( $post_id )` outside XML-RPC and imports.
pub fn _publish_post_hook<C: RestContext>(ctx: &mut C, post_id: i64) -> Result<(), RestError> {
    let uid = u64::try_from(post_id).unwrap_or(0);
    if wprs_options::get(ctx, "default_pingback_flag", None)?.to_bool() {
        meta::add(
            ctx,
            MetaType::Post,
            uid,
            b"_pingme",
            Value::String(b"1".to_vec()),
            true,
        )
        .map_err(model_error)?;
    }
    meta::add(
        ctx,
        MetaType::Post,
        uid,
        b"_encloseme",
        Value::String(b"1".to_vec()),
        true,
    )
    .map_err(model_error)?;
    // get_to_ping( $post_id ): the sanitized to_ping URLs, filtered.
    let to_ping = match crate::posts::get_post(ctx, post_id)? {
        None => Value::Bool(false),
        Some(post) => {
            let raw = row_text(&post, "to_ping");
            let sanitized = wprs_formatting::links::sanitize_trackback_urls(ctx, &raw)
                .map_err(|_| RestError::Database)?
                .to_string_bytes();
            let mut list = PhpArray::new();
            for part in sanitized
                .split(|b| matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r'))
                .filter(|part| !part.is_empty())
            {
                let next = list.iter().count() as i64;
                list.insert(Key::Int(next), Value::String(part.to_vec()));
            }
            apply_filters(ctx, "get_to_ping", Value::Array(list), &[])
        }
    };
    if matches!(&to_ping, Value::Array(list) if list.iter().next().is_some()) {
        meta::add(
            ctx,
            MetaType::Post,
            uid,
            b"_trackbackme",
            Value::String(b"1".to_vec()),
            false,
        )
        .map_err(model_error)?;
    }
    if !crate::cron::next_scheduled(ctx, "do_pings", &[])? {
        let now = wprs_auth::cookie::AuthContext::now(ctx);
        crate::cron::schedule_single_event(ctx, now, "do_pings", &[])?;
    }
    Ok(())
}

/// `_future_post_hook( $deprecated, $post )`.
pub fn _future_post_hook<C: RestContext>(ctx: &mut C, post_id: i64) -> Result<(), RestError> {
    let Some(post) = crate::posts::get_post(ctx, post_id)? else {
        return Ok(());
    };
    let id = wprs_query::wp_query::post_id(&post);
    crate::cron::clear_scheduled_hook(ctx, "publish_future_post", &[id])?;
    let gmt = crate::post_save::gmt_from_date(ctx, &row_text(&post, "post_date"))?;
    let at = crate::post_save::timestamp(&gmt)?;
    crate::cron::schedule_single_event(ctx, at, "publish_future_post", &[id])
}

/// `_update_term_count_on_transition_post_status( $new_status, $old_status, $post )`.
pub fn _update_term_count_on_transition_post_status<C: RestContext>(
    ctx: &mut C,
    new_status: &[u8],
    old_status: &[u8],
    post_id: i64,
) -> Result<(), RestError> {
    if new_status == old_status {
        return Ok(());
    }
    let Some(post) = crate::posts::get_post(ctx, post_id)? else {
        return Ok(());
    };
    let id = wprs_query::wp_query::post_id(&post);
    let post_type = String::from_utf8_lossy(&row_text(&post, "post_type")).into_owned();
    for taxonomy in wprs_model::registry::object_taxonomies(&post_type) {
        let counted = crate::post_save::counted_post_statuses(ctx, taxonomy);
        // Recount only when exactly one of the two statuses is counted.
        let old_counted = counted.iter().any(|s| s == old_status);
        let new_counted = counted.iter().any(|s| s == new_status);
        if old_counted == new_counted {
            continue;
        }
        let tt_ids = crate::post_save::object_tt_ids(ctx, id, taxonomy)?;
        crate::post_save::update_term_count(ctx, &tt_ids, taxonomy)?;
    }
    Ok(())
}

/// Check support: the named post.php transition callback.
pub fn wp_transition_hooks<C: RestContext>(
    ctx: &mut C,
    which: &str,
    new_status: &[u8],
    old_status: &[u8],
    post_id: i64,
) -> Result<(), RestError> {
    match which {
        "_transition_post_status" => _transition_post_status(ctx, new_status, old_status, post_id),
        "_publish_post_hook" => _publish_post_hook(ctx, post_id),
        "_future_post_hook" => _future_post_hook(ctx, post_id),
        "_update_term_count_on_transition_post_status" => {
            _update_term_count_on_transition_post_status(ctx, new_status, old_status, post_id)
        }
        _ => Err(RestError::Unsupported("unknown transition callback".into())),
    }
}

/// `( meta_key, meta_value )` of one postmeta row.
type MetaPair = (Vec<u8>, Vec<u8>);

fn post_meta_pairs<C: RestContext>(ctx: &mut C, post_id: i64) -> Result<Vec<MetaPair>, RestError> {
    let prefix = ctx.table_prefix();
    let rows = ctx.query_rows(&format!(
        "SELECT meta_key, meta_value FROM {prefix}postmeta WHERE post_id = {post_id} ORDER BY meta_id ASC"
    ))?;
    Ok(rows
        .iter()
        .map(|row| (row_text(row, "meta_key"), row_text(row, "meta_value")))
        .collect())
}

/// `WP_Post::__isset( $key )`.
pub fn wp_post_isset<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
    key: &[u8],
) -> Result<bool, RestError> {
    if matches!(
        key,
        b"ancestors" | b"page_template" | b"post_category" | b"tags_input"
    ) {
        return Ok(true);
    }
    crate::require_unhooked(ctx, "get_post_metadata")?;
    // metadata_exists( 'post', $this->ID, $key ): the key as the cache holds it.
    Ok(post_meta_pairs(ctx, post_id)?.iter().any(|(k, _)| k == key))
}

/// `get_post_meta( $post_id, $key, true )` from the pairs of one post.
fn single_meta(pairs: &[MetaPair], key: &[u8]) -> Value {
    pairs
        .iter()
        .find(|(k, _)| k == key)
        .map_or(Value::String(Vec::new()), |(_, v)| {
            wprs_php::decode_stored(v)
        })
}

/// `WP_Post::__get( $key )` on a post fetched with `get_post()` (filter `raw`).
pub fn wp_post_get<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
    key: &[u8],
) -> Result<Value, RestError> {
    crate::require_unhooked(ctx, "get_post_metadata")?;
    let Some(post) = crate::posts::get_post(ctx, post_id)? else {
        return Ok(Value::Null);
    };
    let id = wprs_query::wp_query::post_id(&post);
    let post_type = row_text(&post, "post_type");
    if key.is_empty() || key == b"0" {
        // get_post_meta( $id, '' ): every key with its raw values.
        let mut all = PhpArray::new();
        for (k, v) in post_meta_pairs(ctx, id)? {
            let slot = Key::from_bytes(k);
            let mut list = match all.get(&slot) {
                Some(Value::Array(list)) => list.clone(),
                _ => PhpArray::new(),
            };
            let next = list.iter().count() as i64;
            list.insert(Key::Int(next), Value::String(v));
            all.insert(slot, Value::Array(list));
        }
        return Ok(Value::Array(all));
    }
    match key {
        // __isset( 'page_template' ) is always true.
        b"page_template" => Ok(single_meta(
            &post_meta_pairs(ctx, id)?,
            b"_wp_page_template",
        )),
        b"post_category" | b"tags_input" => {
            let (taxonomy, fields): (&[u8], &str) = if key == b"post_category" {
                (b"category", "ids")
            } else {
                (b"post_tag", "names")
            };
            let in_taxonomy =
                wprs_model::registry::object_taxonomies(&String::from_utf8_lossy(&post_type))
                    .iter()
                    .any(|name| name.as_bytes() == taxonomy);
            if !in_taxonomy {
                return Ok(Value::Array(PhpArray::new()));
            }
            let mut args = PhpArray::new();
            args.insert(Key::from_bytes(b"fields".to_vec()), text(fields));
            let terms = wp_get_post_terms(ctx, &Value::Int(id), taxonomy, &Value::Array(args))?;
            Ok(match terms {
                Value::Array(list) => Value::Array(list),
                _ => Value::Array(PhpArray::new()),
            })
        }
        b"ancestors" => {
            let mut out = PhpArray::new();
            for (i, ancestor) in wprs_query::post_functions::post_ancestors(ctx, &post)?
                .into_iter()
                .enumerate()
            {
                out.insert(Key::Int(i as i64), Value::Int(ancestor));
            }
            Ok(Value::Array(out))
        }
        _ => Ok(single_meta(&post_meta_pairs(ctx, id)?, key)),
    }
}

/// `get_post( $id )->to_array()`.
pub fn wp_post_to_array<C: RestContext>(ctx: &mut C, post_id: i64) -> Result<Value, RestError> {
    let Some(post) = crate::posts::get_post(ctx, post_id)? else {
        return Ok(Value::Null);
    };
    let id = wprs_query::wp_query::post_id(&post);
    let mut vars =
        wprs_query::post_functions::post_vars(&wprs_query::post_functions::wp_post_value(&post));
    for key in ["ancestors", "page_template", "post_category", "tags_input"] {
        let value = wp_post_get(ctx, id, key.as_bytes())?;
        vars.insert(Key::from_bytes(key.as_bytes().to_vec()), value);
    }
    Ok(Value::Array(vars))
}

/// `array_unique( array_map( 'intval', get_option( 'sticky_posts' ) ) )` as a
/// list, or None when the option is not an array.
fn sticky_ids<C: RestContext>(ctx: &mut C) -> Result<Option<Vec<i64>>, RestError> {
    let Value::Array(list) = wprs_options::get(ctx, "sticky_posts", None)? else {
        return Ok(None);
    };
    let mut ids = Vec::new();
    for (_, value) in list.iter() {
        let id = value.to_int();
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Ok(Some(ids))
}

fn id_list(ids: &[i64]) -> Value {
    let mut list = PhpArray::new();
    for (i, id) in ids.iter().enumerate() {
        list.insert(Key::Int(i as i64), Value::Int(*id));
    }
    Value::Array(list)
}

/// `stick_post( $post_id )`.
pub fn stick_post<C: RestContext>(ctx: &mut C, post_id: i64) -> Result<(), RestError> {
    let mut ids = sticky_ids(ctx)?.unwrap_or_default();
    if ids.contains(&post_id) {
        return Ok(());
    }
    ids.push(post_id);
    if wprs_options::update(ctx, "sticky_posts", id_list(&ids), &Value::Null)? {
        wprs_hooks::do_action(ctx, "post_stuck", &[Value::Int(post_id)]);
    }
    Ok(())
}

/// `unstick_post( $post_id )`.
pub fn unstick_post<C: RestContext>(ctx: &mut C, post_id: i64) -> Result<(), RestError> {
    let Some(mut ids) = sticky_ids(ctx)? else {
        return Ok(());
    };
    let Some(at) = ids.iter().position(|id| *id == post_id) else {
        return Ok(());
    };
    ids.remove(at);
    if wprs_options::update(ctx, "sticky_posts", id_list(&ids), &Value::Null)? {
        wprs_hooks::do_action(ctx, "post_unstuck", &[Value::Int(post_id)]);
    }
    Ok(())
}

/// `wp_count_posts( $type, $perm )`: a stdClass of status => count, from the
/// `counts` cache group when it is there.
pub fn wp_count_posts<C: RestContext>(
    ctx: &mut C,
    post_type: &[u8],
    perm: &[u8],
) -> Result<Value, RestError> {
    let type_value = Value::String(post_type.to_vec());
    if !wprs_model::post_api::post_type_exists(&type_value) {
        return Ok(Value::Object {
            class: "stdClass".into(),
            properties: PhpArray::new(),
        });
    }
    let uid = wprs_query::QueryContext::current_user_id(ctx);
    let can_read = match wprs_auth::capabilities::post_type(post_type) {
        Some(caps) if uid > 0 => wprs_auth::capabilities::current_user_can(
            ctx,
            caps.get("read_private_posts")
                .unwrap_or("read_private_posts")
                .as_bytes(),
            &[],
        )
        .map_err(|_| RestError::Database)?,
        _ => false,
    };
    let cache_key = Value::String(wprs_model::post_api::_count_posts_cache_key(
        post_type, perm, uid, can_read,
    ));
    let stati: Vec<&str> = wprs_model::registry::POST_STATUSES
        .iter()
        .map(|s| s.name)
        .collect();
    let cached = ctx
        .cache()
        .get(&cache_key, b"counts", false)
        .ok()
        .filter(|l| l.found)
        .map(|l| l.value);
    let counts = match cached {
        Some(Value::Object {
            class,
            mut properties,
        }) => {
            for status in &stati {
                let key = Key::from_bytes(status.as_bytes().to_vec());
                if properties.get(&key).is_none() {
                    properties.insert(key, Value::Int(0));
                }
            }
            Value::Object { class, properties }
        }
        _ => {
            let prefix = ctx.table_prefix();
            let quoted = String::from_utf8_lossy(&wprs_db::esc_sql(post_type)).into_owned();
            let mut sql = format!(
                "SELECT post_status, COUNT( * ) AS num_posts FROM {prefix}posts WHERE post_type = '{quoted}'"
            );
            if perm == b"readable" && uid > 0 && !can_read {
                sql.push_str(&format!(
                    " AND (post_status != 'private' OR ( post_author = {uid} AND post_status = 'private' ))"
                ));
            }
            sql.push_str(" GROUP BY post_status");
            let rows = ctx.query_rows(&sql)?;
            let mut properties = PhpArray::new();
            for status in &stati {
                properties.insert(Key::from_bytes(status.as_bytes().to_vec()), Value::Int(0));
            }
            for row in &rows {
                properties.insert(
                    Key::from_bytes(row_text(row, "post_status")),
                    Value::String(row_text(row, "num_posts")),
                );
            }
            let counts = Value::Object {
                class: "stdClass".into(),
                properties,
            };
            let _ = ctx.cache().set(&cache_key, counts.clone(), b"counts", 0);
            counts
        }
    };
    Ok(apply_filters(
        ctx,
        "wp_count_posts",
        counts,
        &[
            Value::String(post_type.to_vec()),
            Value::String(perm.to_vec()),
        ],
    ))
}
