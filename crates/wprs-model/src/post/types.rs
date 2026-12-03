//! Post type helpers from pinned `wp-includes/post.php`:
//! `get_post_type_labels`, `get_post_type_capabilities` and
//! `_post_type_meta_capabilities`.

use wprs_hooks::{HookContext, apply_filters};
use wprs_php::{Key, PhpArray, Value};

use crate::taxonomy_api::{_get_custom_object_labels, normalize_object_labels};

fn put(arr: &mut PhpArray, key: &str, value: Value) {
    arr.insert(Key::from_bytes(key.as_bytes().to_vec()), value);
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn pair(post: Option<&str>, page: Option<&str>) -> Value {
    let mut arr = PhpArray::new();
    arr.insert(Key::Int(0), post.map_or(Value::Null, text));
    arr.insert(Key::Int(1), page.map_or(Value::Null, text));
    Value::Array(arr)
}

/// `WP_Post_Type::get_default_labels()` (English strings) with the
/// `menu_name` entry `get_post_type_labels()` adds.
pub fn default_post_type_labels() -> PhpArray {
    let rows: &[(&str, Option<&str>, Option<&str>)] = &[
        ("name", Some("Posts"), Some("Pages")),
        ("singular_name", Some("Post"), Some("Page")),
        ("add_new", Some("Add"), Some("Add")),
        ("add_new_item", Some("Add Post"), Some("Add Page")),
        ("edit_item", Some("Edit Post"), Some("Edit Page")),
        ("new_item", Some("New Post"), Some("New Page")),
        ("view_item", Some("View Post"), Some("View Page")),
        ("view_items", Some("View Posts"), Some("View Pages")),
        ("search_items", Some("Search Posts"), Some("Search Pages")),
        (
            "not_found",
            Some("No posts found."),
            Some("No pages found."),
        ),
        (
            "not_found_in_trash",
            Some("No posts found in Trash."),
            Some("No pages found in Trash."),
        ),
        ("parent_item_colon", None, Some("Parent Page:")),
        ("all_items", Some("All Posts"), Some("All Pages")),
        ("archives", Some("Post Archives"), Some("Page Archives")),
        (
            "attributes",
            Some("Post Attributes"),
            Some("Page Attributes"),
        ),
        (
            "insert_into_item",
            Some("Insert into post"),
            Some("Insert into page"),
        ),
        (
            "uploaded_to_this_item",
            Some("Uploaded to this post"),
            Some("Uploaded to this page"),
        ),
        (
            "featured_image",
            Some("Featured image"),
            Some("Featured image"),
        ),
        (
            "set_featured_image",
            Some("Set featured image"),
            Some("Set featured image"),
        ),
        (
            "remove_featured_image",
            Some("Remove featured image"),
            Some("Remove featured image"),
        ),
        (
            "use_featured_image",
            Some("Use as featured image"),
            Some("Use as featured image"),
        ),
        (
            "filter_items_list",
            Some("Filter posts list"),
            Some("Filter pages list"),
        ),
        (
            "filter_by_date",
            Some("Filter by date"),
            Some("Filter by date"),
        ),
        (
            "items_list_navigation",
            Some("Posts list navigation"),
            Some("Pages list navigation"),
        ),
        ("items_list", Some("Posts list"), Some("Pages list")),
        (
            "item_published",
            Some("Post published."),
            Some("Page published."),
        ),
        (
            "item_published_privately",
            Some("Post published privately."),
            Some("Page published privately."),
        ),
        (
            "item_reverted_to_draft",
            Some("Post reverted to draft."),
            Some("Page reverted to draft."),
        ),
        ("item_trashed", Some("Post trashed."), Some("Page trashed.")),
        (
            "item_scheduled",
            Some("Post scheduled."),
            Some("Page scheduled."),
        ),
        ("item_updated", Some("Post updated."), Some("Page updated.")),
        ("item_link", Some("Post Link"), Some("Page Link")),
        (
            "item_link_description",
            Some("A link to a post."),
            Some("A link to a page."),
        ),
    ];
    let mut table = PhpArray::new();
    for (key, post, page) in rows {
        put(&mut table, key, pair(*post, *page));
    }
    let name = table.get_bytes(b"name").cloned().unwrap_or(Value::Null);
    put(&mut table, "menu_name", name);
    table
}

fn isset(arr: &PhpArray, key: &str) -> bool {
    arr.get_bytes(key.as_bytes())
        .is_some_and(|v| !matches!(v, Value::Null))
}

/// `wp-includes/post.php::get_post_type_labels( $post_type_object )` for a post
/// type object with the given name, `label`, `hierarchical` and `labels`.
pub fn get_post_type_labels<C: HookContext>(
    ctx: &mut C,
    name: &[u8],
    label: Option<&Value>,
    hierarchical: bool,
    labels_in: &PhpArray,
) -> PhpArray {
    let defaults = default_post_type_labels();
    // `$post_type_object->labels` after `_get_custom_object_labels()` rewrote it.
    let object_labels = normalize_object_labels(name, label, labels_in);
    let mut labels = _get_custom_object_labels(name, label, hierarchical, labels_in, &defaults);

    if !isset(&object_labels, "template_name")
        && let Some(singular) = object_labels
            .get_bytes(b"singular_name")
            .filter(|v| !matches!(v, Value::Null))
    {
        let mut template = b"Single item: ".to_vec();
        template.extend_from_slice(&singular.to_string_bytes());
        put(&mut labels, "template_name", Value::String(template));
    }

    let default_labels = labels.clone();
    let hook = format!("post_type_labels_{}", String::from_utf8_lossy(name));
    let filtered = apply_filters(
        ctx,
        &hook,
        Value::Object {
            class: "stdClass".to_owned(),
            properties: labels,
        },
        &[],
    );

    let mut merged = default_labels;
    if let Value::Object { properties, .. } | Value::Array(properties) = filtered {
        for (k, v) in properties.iter() {
            merged.insert(k.clone(), v.clone());
        }
    }
    merged
}

/// `wp-includes/post.php::_post_type_meta_capabilities( $capabilities )`;
/// `meta_caps` is the `$post_type_meta_caps` global.
pub fn _post_type_meta_capabilities(meta_caps: &mut PhpArray, capabilities: &PhpArray) {
    for (core, custom) in capabilities.iter() {
        let core_name: Vec<u8> = match core {
            Key::String(bytes) => bytes.clone(),
            Key::Int(i) => i.to_string().into_bytes(),
        };
        if [&b"read_post"[..], b"delete_post", b"edit_post"].contains(&core_name.as_slice()) {
            let key = match custom {
                Value::String(bytes) => Key::from_bytes(bytes.clone()),
                other => Key::from_bytes(other.to_string_bytes()),
            };
            meta_caps.insert(key, Value::String(core_name));
        }
    }
}

fn with_suffix(prefix: &str, base: &[u8]) -> Value {
    let mut out = prefix.as_bytes().to_vec();
    out.extend_from_slice(base);
    Value::String(out)
}

/// `array_merge( $a, $b )` for two arrays: string keys overwrite, integer keys
/// are renumbered.
fn array_merge(mut base: PhpArray, extra: &PhpArray) -> PhpArray {
    let mut next = base
        .iter()
        .filter_map(|(k, _)| {
            if let Key::Int(i) = k {
                Some(*i + 1)
            } else {
                None
            }
        })
        .max()
        .unwrap_or(0);
    for (key, value) in extra.iter() {
        match key {
            Key::Int(_) => {
                base.insert(Key::Int(next), value.clone());
                next += 1;
            }
            Key::String(_) => base.insert(key.clone(), value.clone()),
        }
    }
    base
}

/// `wp-includes/post.php::get_post_type_capabilities( $args )`. `capability_type`
/// is `$args->capability_type`, rewritten to its `[ singular, plural ]` form;
/// the returned array is the capability object. `meta_caps` is the
/// `$post_type_meta_caps` global.
pub fn get_post_type_capabilities(
    meta_caps: &mut PhpArray,
    capability_type: &mut Value,
    map_meta_cap: bool,
    capabilities: &PhpArray,
) -> PhpArray {
    if !matches!(capability_type, Value::Array(_)) {
        let base = capability_type.to_string_bytes();
        let mut plural = base.clone();
        plural.push(b's');
        let mut list = PhpArray::new();
        list.insert(Key::Int(0), capability_type.clone());
        list.insert(Key::Int(1), Value::String(plural));
        *capability_type = Value::Array(list);
    }
    let Value::Array(list) = &*capability_type else {
        unreachable!()
    };
    let singular_base = list
        .get(&Key::Int(0))
        .map_or(Vec::new(), Value::to_string_bytes);
    let plural_base = list
        .get(&Key::Int(1))
        .map_or(Vec::new(), Value::to_string_bytes);

    let mut defaults = PhpArray::new();
    put(
        &mut defaults,
        "edit_post",
        with_suffix("edit_", &singular_base),
    );
    put(
        &mut defaults,
        "read_post",
        with_suffix("read_", &singular_base),
    );
    put(
        &mut defaults,
        "delete_post",
        with_suffix("delete_", &singular_base),
    );
    put(
        &mut defaults,
        "edit_posts",
        with_suffix("edit_", &plural_base),
    );
    put(
        &mut defaults,
        "edit_others_posts",
        with_suffix("edit_others_", &plural_base),
    );
    put(
        &mut defaults,
        "delete_posts",
        with_suffix("delete_", &plural_base),
    );
    put(
        &mut defaults,
        "publish_posts",
        with_suffix("publish_", &plural_base),
    );
    put(
        &mut defaults,
        "read_private_posts",
        with_suffix("read_private_", &plural_base),
    );

    if map_meta_cap {
        put(&mut defaults, "read", text("read"));
        put(
            &mut defaults,
            "delete_private_posts",
            with_suffix("delete_private_", &plural_base),
        );
        put(
            &mut defaults,
            "delete_published_posts",
            with_suffix("delete_published_", &plural_base),
        );
        put(
            &mut defaults,
            "delete_others_posts",
            with_suffix("delete_others_", &plural_base),
        );
        put(
            &mut defaults,
            "edit_private_posts",
            with_suffix("edit_private_", &plural_base),
        );
        put(
            &mut defaults,
            "edit_published_posts",
            with_suffix("edit_published_", &plural_base),
        );
    }

    let mut merged = array_merge(defaults, capabilities);
    if !isset(&merged, "create_posts") {
        let edit_posts = merged
            .get_bytes(b"edit_posts")
            .cloned()
            .unwrap_or(Value::Null);
        put(&mut merged, "create_posts", edit_posts);
    }
    if map_meta_cap {
        _post_type_meta_capabilities(meta_caps, &merged);
    }
    merged
}
