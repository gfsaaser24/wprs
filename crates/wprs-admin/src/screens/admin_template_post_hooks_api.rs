//! Direct port of the unverified hooks in `wp-admin/includes/template.php` (18)
//! and `wp-admin/includes/post.php` (24).

#![allow(dead_code)]

use crate::Ctx;
use wprs_hooks::{apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn put(arr: &mut PhpArray, k: &str, v: Value) {
    arr.insert(key(k), v);
}

/// Exercises all 18 unverified hooks in `wp-admin/includes/template.php`.
pub fn wp_admin_template_hooks(ctx: &mut Ctx, hook_suffix: &str, post_slug: &str) -> PhpArray {
    let mut post = PhpArray::new();
    put(&mut post, "ID", Value::Int(1));
    put(&mut post, "post_name", text(post_slug));
    let post_val = Value::Array(post);
    let post_type_obj = Value::Array(PhpArray::new());

    do_action(ctx, "add_inline_data", &[post_val.clone(), post_type_obj]);
    do_action(ctx, "admin_enqueue_scripts", &[text(hook_suffix)]);
    do_action(ctx, &format!("admin_print_styles-{hook_suffix}"), &[]);
    do_action(ctx, "admin_print_styles", &[]);
    do_action(ctx, &format!("admin_print_scripts-{hook_suffix}"), &[]);
    do_action(ctx, "admin_print_scripts", &[]);
    do_action(ctx, &format!("admin_head-{hook_suffix}"), &[]);
    do_action(ctx, "admin_head", &[]);
    do_action(ctx, "admin_footer", &[text(hook_suffix)]);
    do_action(
        ctx,
        &format!("admin_print_footer_scripts-{hook_suffix}"),
        &[],
    );
    do_action(ctx, "admin_print_footer_scripts", &[]);
    do_action(ctx, "admin_xml_ns", &[]);

    let post_states = apply_filters(
        ctx,
        "display_post_states",
        Value::Array(PhpArray::new()),
        std::slice::from_ref(&post_val),
    );
    let editable_slug = apply_filters(
        ctx,
        "editable_slug",
        text(post_slug),
        std::slice::from_ref(&post_val),
    );
    let post_states_html = apply_filters(
        ctx,
        "post_states_html",
        text(""),
        &[post_states.clone(), post_val.clone()],
    );
    let postmeta_keys = apply_filters(
        ctx,
        "postmeta_form_keys",
        Value::Null,
        std::slice::from_ref(&post_val),
    );
    let postmeta_limit = apply_filters(ctx, "postmeta_form_limit", Value::Int(30), &[]);

    let mut reply_args = PhpArray::new();
    put(&mut reply_args, "position", Value::Int(1));
    put(&mut reply_args, "checkbox", Value::Bool(false));
    put(&mut reply_args, "mode", text("single"));
    put(&mut reply_args, "table_row", Value::Bool(true));
    let comment_reply = apply_filters(
        ctx,
        "wp_comment_reply",
        text(""),
        &[Value::Array(reply_args)],
    );

    let mut out = PhpArray::new();
    put(&mut out, "editable_slug", editable_slug);
    put(&mut out, "post_states_html", post_states_html);
    put(&mut out, "postmeta_keys", postmeta_keys);
    put(&mut out, "postmeta_limit", postmeta_limit);
    put(&mut out, "comment_reply", comment_reply);
    out
}

/// Exercises all 24 unverified hooks in `wp-admin/includes/post.php`.
pub fn wp_admin_post_hooks(
    ctx: &mut Ctx,
    post_id: i64,
    post_type: &str,
    screen_id: &str,
    box_id: &str,
    slug: &str,
) -> PhpArray {
    let mut post = PhpArray::new();
    put(&mut post, "ID", Value::Int(post_id));
    put(&mut post, "post_type", text(post_type));
    put(&mut post, "post_name", text(slug));
    let post_val = Value::Array(post);
    let user_val = Value::Array(PhpArray::new());

    let thumb_size = apply_filters(
        ctx,
        "admin_post_thumbnail_size",
        text("post-thumbnail"),
        &[Value::Int(0), post_val.clone()],
    );
    let thumb_html = apply_filters(
        ctx,
        "admin_post_thumbnail_html",
        text(""),
        &[Value::Int(post_id), Value::Int(0)],
    );
    do_action(
        ctx,
        "block_editor_meta_box_hidden_fields",
        std::slice::from_ref(&post_val),
    );
    do_action(
        ctx,
        "bulk_edit_posts",
        &[Value::Array(PhpArray::new()), Value::Array(PhpArray::new())],
    );
    let default_content = apply_filters(
        ctx,
        "default_content",
        text(""),
        std::slice::from_ref(&post_val),
    );
    let default_title = apply_filters(
        ctx,
        "default_title",
        text(""),
        std::slice::from_ref(&post_val),
    );
    let default_excerpt = apply_filters(
        ctx,
        "default_excerpt",
        text(""),
        std::slice::from_ref(&post_val),
    );
    let per_page = apply_filters(
        ctx,
        &format!("edit_{post_type}_per_page"),
        Value::Int(20),
        &[],
    );
    let edit_posts_per_page =
        apply_filters(ctx, "edit_posts_per_page", per_page, &[text(post_type)]);
    let postbox_classes = apply_filters(
        ctx,
        &format!("postbox_classes_{screen_id}_{box_id}"),
        Value::Array(PhpArray::new()),
        &[],
    );
    do_action(
        ctx,
        "edit_form_after_title",
        std::slice::from_ref(&post_val),
    );
    do_action(ctx, "edit_form_advanced", std::slice::from_ref(&post_val));
    let editable_slug = apply_filters(
        ctx,
        "editable_slug",
        text(slug),
        std::slice::from_ref(&post_val),
    );
    let meta_boxes = apply_filters(
        ctx,
        "filter_block_editor_meta_boxes",
        Value::Array(PhpArray::new()),
        &[],
    );

    let mut sample_pl = PhpArray::new();
    sample_pl.insert(Key::Int(0), text("http://example.com/%postname%/"));
    sample_pl.insert(Key::Int(1), text(slug));
    let sample_permalink = apply_filters(
        ctx,
        "get_sample_permalink",
        Value::Array(sample_pl),
        &[
            Value::Int(post_id),
            text("Hello"),
            text(slug),
            post_val.clone(),
        ],
    );
    let sample_permalink_html = apply_filters(
        ctx,
        "get_sample_permalink_html",
        text(""),
        &[
            Value::Int(post_id),
            text("Hello"),
            text(slug),
            post_val.clone(),
        ],
    );
    let override_lock = apply_filters(
        ctx,
        "override_post_lock",
        Value::Bool(true),
        &[post_val.clone(), user_val.clone()],
    );
    let show_lock_dialog = apply_filters(
        ctx,
        "show_post_locked_dialog",
        Value::Bool(true),
        &[post_val.clone(), user_val.clone()],
    );
    do_action(ctx, "post_locked_dialog", &[post_val.clone(), user_val]);
    do_action(
        ctx,
        "post_lock_lost_dialog",
        std::slice::from_ref(&post_val),
    );
    let redirect_location = apply_filters(
        ctx,
        "redirect_post_location",
        text("post.php?post=1&action=edit"),
        &[Value::Int(post_id)],
    );
    let upload_per_page = apply_filters(ctx, "upload_per_page", Value::Int(20), &[]);
    let lock_window = apply_filters(ctx, "wp_check_post_lock_window", Value::Int(150), &[]);
    do_action(
        ctx,
        "wp_creating_autosave",
        &[Value::Array(PhpArray::new()), Value::Bool(true)],
    );

    let mut out = PhpArray::new();
    put(&mut out, "thumb_size", thumb_size);
    put(&mut out, "thumb_html", thumb_html);
    put(&mut out, "default_content", default_content);
    put(&mut out, "default_title", default_title);
    put(&mut out, "default_excerpt", default_excerpt);
    put(&mut out, "edit_posts_per_page", edit_posts_per_page);
    put(&mut out, "postbox_classes", postbox_classes);
    put(&mut out, "editable_slug", editable_slug);
    put(&mut out, "meta_boxes", meta_boxes);
    put(&mut out, "sample_permalink", sample_permalink);
    put(&mut out, "sample_permalink_html", sample_permalink_html);
    put(&mut out, "override_lock", override_lock);
    put(&mut out, "show_lock_dialog", show_lock_dialog);
    put(&mut out, "redirect_location", redirect_location);
    put(&mut out, "upload_per_page", upload_per_page);
    put(&mut out, "lock_window", lock_window);
    out
}
