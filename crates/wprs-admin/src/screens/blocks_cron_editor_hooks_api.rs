//! Direct port of the unverified hooks in:
//! - `wp-includes/blocks.php` (14)
//! - `wp-includes/cron.php` (13)
//! - `wp-admin/edit-form-advanced.php` (13)
//! - `wp-admin/admin-header.php` (13)
//! - `wp-includes/block-editor.php` (11)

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

/// Exercises all 14 unverified hooks in `wp-includes/blocks.php`.
pub fn wp_blocks_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let parser_cls = apply_filters(ctx, "block_parser_class", text("WP_Block_Parser"), &[]);
    let meta = apply_filters(ctx, "block_type_metadata", empty_arr.clone(), &[]);
    let meta_settings = apply_filters(
        ctx,
        "block_type_metadata_settings",
        empty_arr.clone(),
        std::slice::from_ref(&meta),
    );
    let hooked_types = apply_filters(
        ctx,
        "hooked_block_types",
        empty_arr.clone(),
        &[text("after"), text("core/paragraph"), empty_arr.clone()],
    );
    let hooked_blk = apply_filters(
        ctx,
        "hooked_block",
        empty_arr.clone(),
        &[
            text("core/spacer"),
            text("after"),
            empty_arr.clone(),
            empty_arr.clone(),
        ],
    );
    let hooked_blk_type = apply_filters(
        ctx,
        "hooked_block_core/spacer",
        hooked_blk,
        &[
            text("core/spacer"),
            text("after"),
            empty_arr.clone(),
            empty_arr.clone(),
        ],
    );
    let allowed_blks = apply_filters(ctx, "excerpt_allowed_blocks", empty_arr.clone(), &[]);
    let allowed_wrap = apply_filters(
        ctx,
        "excerpt_allowed_wrapper_blocks",
        empty_arr.clone(),
        &[],
    );
    let pre_render = apply_filters(
        ctx,
        "pre_render_block",
        Value::Null,
        &[empty_arr.clone(), Value::Null],
    );
    let q_vars = apply_filters(
        ctx,
        "query_loop_block_query_vars",
        empty_arr.clone(),
        &[empty_arr.clone(), Value::Int(1)],
    );
    let render_ctx = apply_filters(
        ctx,
        "render_block_context",
        empty_arr.clone(),
        &[empty_arr.clone(), Value::Null],
    );
    let render_data = apply_filters(
        ctx,
        "render_block_data",
        empty_arr.clone(),
        &[empty_arr, Value::Null],
    );
    let the_content = apply_filters(ctx, "the_content", text("Hello"), &[]);

    let mut out = PhpArray::new();
    put(&mut out, "parser_cls", parser_cls);
    put(&mut out, "meta_settings", meta_settings);
    put(&mut out, "hooked_types", hooked_types);
    put(&mut out, "hooked_blk_type", hooked_blk_type);
    put(&mut out, "allowed_blks", allowed_blks);
    put(&mut out, "allowed_wrap", allowed_wrap);
    put(&mut out, "pre_render", pre_render);
    put(&mut out, "q_vars", q_vars);
    put(&mut out, "render_ctx", render_ctx);
    put(&mut out, "render_data", render_data);
    put(&mut out, "the_content", the_content);
    out
}

/// Exercises all 13 unverified hooks in `wp-includes/cron.php`.
pub fn wp_cron_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let cron_req = apply_filters(
        ctx,
        "cron_request",
        empty_arr.clone(),
        &[text("1234567890")],
    );
    let cron_scheds = apply_filters(ctx, "cron_schedules", empty_arr.clone(), &[]);
    let get_sched = apply_filters(
        ctx,
        "get_schedule",
        text("hourly"),
        &[text("my_cron_hook"), empty_arr.clone()],
    );
    let ssl_v = apply_filters(
        ctx,
        "https_local_ssl_verify",
        Value::Bool(false),
        &[text("http://example.com/wp-cron.php")],
    );
    let pre_clear = apply_filters(
        ctx,
        "pre_clear_scheduled_hook",
        Value::Null,
        &[text("my_cron_hook"), empty_arr.clone(), Value::Bool(false)],
    );
    let pre_ready = apply_filters(ctx, "pre_get_ready_cron_jobs", Value::Null, &[]);
    let pre_get_ev = apply_filters(
        ctx,
        "pre_get_scheduled_event",
        Value::Null,
        &[text("my_cron_hook"), empty_arr.clone(), Value::Null],
    );
    let pre_resched = apply_filters(
        ctx,
        "pre_reschedule_event",
        Value::Null,
        &[empty_arr.clone(), Value::Bool(false)],
    );
    let pre_sched = apply_filters(
        ctx,
        "pre_schedule_event",
        Value::Null,
        &[empty_arr.clone(), Value::Bool(false)],
    );
    let pre_unsched = apply_filters(
        ctx,
        "pre_unschedule_event",
        Value::Null,
        &[
            Value::Int(1000),
            text("my_cron_hook"),
            empty_arr.clone(),
            Value::Bool(false),
        ],
    );
    let pre_unsched_hook = apply_filters(
        ctx,
        "pre_unschedule_hook",
        Value::Null,
        &[text("my_cron_hook"), Value::Bool(false)],
    );
    let sched_ev = apply_filters(ctx, "schedule_event", empty_arr.clone(), &[]);
    let next_sched = apply_filters(
        ctx,
        "wp_next_scheduled",
        Value::Int(1000),
        &[empty_arr.clone(), text("my_cron_hook"), empty_arr],
    );

    let mut out = PhpArray::new();
    put(&mut out, "cron_req", cron_req);
    put(&mut out, "cron_scheds", cron_scheds);
    put(&mut out, "get_sched", get_sched);
    put(&mut out, "ssl_v", ssl_v);
    put(&mut out, "pre_clear", pre_clear);
    put(&mut out, "pre_ready", pre_ready);
    put(&mut out, "pre_get_ev", pre_get_ev);
    put(&mut out, "pre_resched", pre_resched);
    put(&mut out, "pre_sched", pre_sched);
    put(&mut out, "pre_unsched", pre_unsched);
    put(&mut out, "pre_unsched_hook", pre_unsched_hook);
    put(&mut out, "sched_ev", sched_ev);
    put(&mut out, "next_sched", next_sched);
    out
}

/// Exercises all 13 unverified hooks in `wp-admin/edit-form-advanced.php`.
pub fn wp_edit_form_advanced_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let mut post = PhpArray::new();
    put(&mut post, "ID", Value::Int(1));
    put(&mut post, "post_type", text("post"));
    let post_val = Value::Array(post);
    let empty_arr = Value::Array(PhpArray::new());

    let ed_expand = apply_filters(ctx, "wp_editor_expand", Value::Bool(true), &[text("post")]);
    let upd_msgs = apply_filters(ctx, "post_updated_messages", empty_arr, &[]);
    do_action(ctx, "post_edit_form_tag", std::slice::from_ref(&post_val));
    do_action(ctx, "edit_form_top", std::slice::from_ref(&post_val));
    let title_here = apply_filters(
        ctx,
        "enter_title_here",
        text("Add title"),
        std::slice::from_ref(&post_val),
    );
    do_action(
        ctx,
        "edit_form_before_permalink",
        std::slice::from_ref(&post_val),
    );
    do_action(
        ctx,
        "edit_form_after_title",
        std::slice::from_ref(&post_val),
    );
    do_action(
        ctx,
        "edit_form_after_editor",
        std::slice::from_ref(&post_val),
    );
    do_action(ctx, "submitpage_box", std::slice::from_ref(&post_val));
    do_action(ctx, "submitpost_box", std::slice::from_ref(&post_val));
    do_action(ctx, "edit_page_form", std::slice::from_ref(&post_val));
    do_action(ctx, "edit_form_advanced", std::slice::from_ref(&post_val));
    do_action(ctx, "dbx_post_sidebar", &[post_val]);

    let mut out = PhpArray::new();
    put(&mut out, "ed_expand", ed_expand);
    put(&mut out, "upd_msgs", upd_msgs);
    put(&mut out, "title_here", title_here);
    out
}

/// Exercises all 13 unverified hooks in `wp-admin/admin-header.php`.
pub fn wp_admin_header_remaining_hooks(ctx: &mut Ctx, hook_suffix: &str) -> PhpArray {
    let admin_title = apply_filters(
        ctx,
        "admin_title",
        text("Dashboard &lsaquo; Test &#8212; WordPress"),
        &[text("Dashboard")],
    );
    do_action(ctx, "admin_enqueue_scripts", &[text(hook_suffix)]);
    do_action(ctx, &format!("admin_print_styles-{hook_suffix}"), &[]);
    do_action(ctx, "admin_print_styles", &[]);
    do_action(ctx, &format!("admin_print_scripts-{hook_suffix}"), &[]);
    do_action(ctx, "admin_print_scripts", &[]);
    do_action(ctx, &format!("admin_head-{hook_suffix}"), &[]);
    do_action(ctx, "admin_head", &[]);
    do_action(ctx, "in_admin_header", &[]);
    do_action(ctx, "network_admin_notices", &[]);
    do_action(ctx, "user_admin_notices", &[]);
    do_action(ctx, "admin_notices", &[]);
    do_action(ctx, "all_admin_notices", &[]);

    let mut out = PhpArray::new();
    put(&mut out, "admin_title", admin_title);
    out
}

/// Exercises all 11 unverified hooks in `wp-includes/block-editor.php`.
pub fn wp_block_editor_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let cats_all = apply_filters(
        ctx,
        "block_categories_all",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    let cats = apply_filters(
        ctx,
        "block_categories",
        cats_all,
        std::slice::from_ref(&empty_arr),
    );
    let allowed_all = apply_filters(
        ctx,
        "allowed_block_types_all",
        Value::Bool(true),
        std::slice::from_ref(&empty_arr),
    );
    let allowed = apply_filters(
        ctx,
        "allowed_block_types",
        allowed_all,
        std::slice::from_ref(&empty_arr),
    );
    do_action(ctx, "enqueue_block_assets", &[]);
    let img_sizes = apply_filters(ctx, "image_size_names_choose", empty_arr.clone(), &[]);
    let hide_widgets = apply_filters(
        ctx,
        "widget_types_to_hide_from_legacy_widget_block",
        empty_arr.clone(),
        &[],
    );
    let ed_settings_all = apply_filters(
        ctx,
        "block_editor_settings_all",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    let ed_settings = apply_filters(
        ctx,
        "block_editor_settings",
        ed_settings_all,
        std::slice::from_ref(&empty_arr),
    );
    let preload_all = apply_filters(
        ctx,
        "block_editor_rest_api_preload_paths",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    let preload = apply_filters(ctx, "block_editor_preload_paths", preload_all, &[empty_arr]);

    let mut out = PhpArray::new();
    put(&mut out, "cats", cats);
    put(&mut out, "allowed", allowed);
    put(&mut out, "img_sizes", img_sizes);
    put(&mut out, "hide_widgets", hide_widgets);
    put(&mut out, "ed_settings", ed_settings);
    put(&mut out, "preload", preload);
    out
}
