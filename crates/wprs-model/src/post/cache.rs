//! Post cache helpers and the initial post meta registration from pinned
//! `wp-includes/post.php`: `update_post_cache`, `update_postmeta_cache`,
//! `clean_attachment_cache` and `wp_create_initial_post_meta`.

use wprs_cache::ObjectCache;
use wprs_formatting::escaping::EscapeError;
use wprs_hooks::{HookContext, do_action};
use wprs_php::{Key, PhpArray, Value};

use crate::{
    meta_api::{MetaApiContext, update_meta_cache},
    post_api::register_post_meta,
    post_read::{PostApiContext, sanitize_post},
    taxonomy_api::{TaxonomyRegistry, clean_object_term_cache},
};

fn put(arr: &mut PhpArray, key: &str, value: Value) {
    arr.insert(Key::from_bytes(key.as_bytes().to_vec()), value);
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

/// `wp-includes/post.php::update_post_cache( &$posts )` for a list of post objects.
pub fn update_post_cache<C: PostApiContext>(
    ctx: &mut C,
    cache: &mut ObjectCache,
    posts: &[Value],
) -> Result<(), EscapeError<C::Error>> {
    if posts.is_empty() {
        return Ok(());
    }
    let mut data: Vec<(Key, Value)> = Vec::new();
    for post in posts {
        let filter = match post {
            Value::Object { properties, .. } => properties.get_bytes(b"filter").cloned(),
            _ => None,
        };
        let raw = matches!(&filter, Some(Value::String(f)) if f == b"raw");
        let post = if raw {
            post.clone()
        } else {
            sanitize_post(ctx, post.clone(), b"raw")?
        };
        let id = match &post {
            Value::Object { properties, .. } => {
                properties.get_bytes(b"ID").cloned().unwrap_or(Value::Null)
            }
            _ => Value::Null,
        };
        // `$data[ $post->ID ] = $post`: a repeated ID replaces the earlier post in place.
        let id = Key::from_bytes(id.to_string_bytes());
        let slot = data.iter().position(|(k, _)| *k == id);
        match slot {
            Some(i) => data[i].1 = post,
            None => data.push((id, post)),
        }
    }
    for (id, post) in data {
        let id = match id {
            Key::Int(n) => Value::Int(n),
            Key::String(bytes) => Value::String(bytes),
        };
        let _ = cache.add(&id, post, b"posts", 0);
    }
    Ok(())
}

/// `wp-includes/post.php::update_postmeta_cache( $post_ids )`.
pub fn update_postmeta_cache<C: MetaApiContext>(ctx: &mut C, post_ids: &Value) -> Value {
    update_meta_cache(ctx, &text("post"), post_ids)
}

/// `wp-includes/post.php::clean_attachment_cache( $id, $clean_terms = false )`.
/// `suspend_invalidation` is `$_wp_suspend_cache_invalidation`.
pub fn clean_attachment_cache<C: HookContext>(
    ctx: &mut C,
    cache: &mut ObjectCache,
    registry: &TaxonomyRegistry,
    suspend_invalidation: bool,
    id: &Value,
    clean_terms: bool,
    time: Vec<u8>,
) {
    if suspend_invalidation {
        return;
    }
    let id = Value::Int(id.to_int());
    let _ = cache.delete(&id, b"posts");
    let _ = cache.delete(&id, b"post_meta");
    if clean_terms {
        clean_object_term_cache(
            ctx,
            cache,
            registry,
            suspend_invalidation,
            &id,
            &text("attachment"),
            time,
        );
    }
    do_action(ctx, "clean_attachment_cache", &[id]);
}

/// `wp-includes/post.php::wp_create_initial_post_meta()`.
pub fn wp_create_initial_post_meta<C: MetaApiContext + 'static>(ctx: &mut C) {
    let mut values = PhpArray::new();
    values.insert(Key::Int(0), text("partial"));
    values.insert(Key::Int(1), text("unsynced"));
    let mut schema = PhpArray::new();
    put(&mut schema, "type", text("string"));
    put(&mut schema, "enum", Value::Array(values));
    let mut show_in_rest = PhpArray::new();
    put(&mut show_in_rest, "schema", Value::Array(schema));
    let mut args = PhpArray::new();
    put(&mut args, "sanitize_callback", text("sanitize_text_field"));
    put(&mut args, "single", Value::Bool(true));
    put(&mut args, "type", text("string"));
    put(&mut args, "show_in_rest", Value::Array(show_in_rest));
    register_post_meta(ctx, "wp_block", "wp_pattern_sync_status", &args);
}
