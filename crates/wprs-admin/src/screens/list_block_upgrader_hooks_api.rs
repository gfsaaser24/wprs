//! Direct port of the unverified hooks in:
//! - `wp-includes/feed-rss2-comments.php` (8)
//! - `wp-admin/includes/class-wp-list-table.php` (8)
//! - `wp-includes/rest-api/endpoints/class-wp-rest-users-controller.php` (7)
//! - `wp-includes/class-wp-block.php` (7)
//! - `wp-includes/capabilities.php` (7)
//! - `wp-admin/includes/class-wp-upgrader.php` (7)
//! - `wp-admin/includes/class-wp-plugin-install-list-table.php` (7)
//! - `wp-admin/admin-footer.php` (7)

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

/// Exercises all 8 unverified hooks in `wp-includes/feed-rss2-comments.php`.
pub fn wp_feed_rss2_comments_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    do_action(ctx, "rss_tag_pre", &[text("rss2-comments")]);
    do_action(ctx, "rss2_ns", &[]);
    do_action(ctx, "rss2_comments_ns", &[]);
    let period = apply_filters(ctx, "rss_update_period", text("hourly"), &[]);
    let freq = apply_filters(ctx, "rss_update_frequency", text("1"), &[]);
    do_action(ctx, "commentsrss2_head", &[]);
    let title = apply_filters(ctx, "the_title_rss", text("Comment on Hello"), &[]);
    do_action(ctx, "commentrss2_item", &[Value::Int(1), Value::Int(1)]);

    let mut out = PhpArray::new();
    put(&mut out, "period", period);
    put(&mut out, "freq", freq);
    put(&mut out, "title", title);
    out
}

/// Exercises all 8 unverified hooks in `wp-admin/includes/class-wp-list-table.php`.
pub fn wp_list_table_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let views = apply_filters(ctx, "views_edit-post", empty_arr.clone(), &[]);
    let bulk = apply_filters(ctx, "bulk_actions-edit-post", empty_arr.clone(), &[]);
    let disable_months = apply_filters(
        ctx,
        "disable_months_dropdown",
        Value::Bool(false),
        &[text("post")],
    );
    let pre_months = apply_filters(
        ctx,
        "pre_months_dropdown_query",
        Value::Bool(false),
        &[text("post")],
    );
    let months = apply_filters(
        ctx,
        "months_dropdown_results",
        empty_arr.clone(),
        &[text("post")],
    );
    let per_page = apply_filters(ctx, "edit_post_per_page", Value::Int(20), &[]);
    let primary = apply_filters(
        ctx,
        "list_table_primary_column",
        text("title"),
        &[text("edit-post")],
    );
    let sortable = apply_filters(ctx, "manage_edit-post_sortable_columns", empty_arr, &[]);

    let mut out = PhpArray::new();
    put(&mut out, "views", views);
    put(&mut out, "bulk", bulk);
    put(&mut out, "disable_months", disable_months);
    put(&mut out, "pre_months", pre_months);
    put(&mut out, "months", months);
    put(&mut out, "per_page", per_page);
    put(&mut out, "primary", primary);
    put(&mut out, "sortable", sortable);
    out
}

/// Exercises all 7 unverified hooks in `class-wp-rest-users-controller.php`.
pub fn wp_rest_users_controller_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let q = apply_filters(
        ctx,
        "rest_user_query",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    let pre_ins = apply_filters(
        ctx,
        "rest_pre_insert_user",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    do_action(
        ctx,
        "rest_insert_user",
        &[empty_arr.clone(), empty_arr.clone(), Value::Bool(true)],
    );
    do_action(
        ctx,
        "rest_after_insert_user",
        &[empty_arr.clone(), empty_arr.clone(), Value::Bool(true)],
    );
    do_action(
        ctx,
        "rest_delete_user",
        &[empty_arr.clone(), empty_arr.clone(), empty_arr.clone()],
    );
    let prep = apply_filters(
        ctx,
        "rest_prepare_user",
        empty_arr.clone(),
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let coll = apply_filters(ctx, "rest_user_collection_params", empty_arr, &[]);

    let mut out = PhpArray::new();
    put(&mut out, "q", q);
    put(&mut out, "pre_ins", pre_ins);
    put(&mut out, "prep", prep);
    put(&mut out, "coll", coll);
    out
}

/// Exercises all 7 unverified hooks in `wp-includes/class-wp-block.php`.
pub fn wp_block_class_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let inter = apply_filters(
        ctx,
        "interactivity_process_directives",
        Value::Bool(true),
        &[],
    );
    let pre = apply_filters(
        ctx,
        "pre_render_block",
        Value::Null,
        &[empty_arr.clone(), Value::Null],
    );
    let data = apply_filters(
        ctx,
        "render_block_data",
        empty_arr.clone(),
        &[empty_arr.clone(), Value::Null],
    );
    let bctx = apply_filters(
        ctx,
        "render_block_context",
        empty_arr.clone(),
        &[empty_arr.clone(), Value::Null],
    );
    let rendered = apply_filters(
        ctx,
        "render_block",
        text("<p>Hi</p>"),
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let rendered_name = apply_filters(
        ctx,
        "render_block_core/paragraph",
        rendered,
        &[empty_arr.clone(), empty_arr],
    );
    let empty_assets = apply_filters(
        ctx,
        "enqueue_empty_block_content_assets",
        Value::Bool(false),
        &[text("core/paragraph")],
    );

    let mut out = PhpArray::new();
    put(&mut out, "inter", inter);
    put(&mut out, "pre", pre);
    put(&mut out, "data", data);
    put(&mut out, "bctx", bctx);
    put(&mut out, "rendered_name", rendered_name);
    put(&mut out, "empty_assets", empty_assets);
    out
}

/// Exercises all 7 unverified hooks in `wp-includes/capabilities.php`.
pub fn wp_capabilities_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let auth1 = apply_filters(
        ctx,
        "auth_post_meta_my_key",
        Value::Bool(true),
        &[
            text("my_key"),
            Value::Int(1),
            Value::Int(1),
            empty_arr.clone(),
        ],
    );
    let auth2 = apply_filters(
        ctx,
        "auth_post_meta_my_key_for_post",
        auth1,
        &[
            text("my_key"),
            Value::Int(1),
            Value::Int(1),
            empty_arr.clone(),
        ],
    );
    let auth3 = apply_filters(
        ctx,
        "auth_post_post_meta_my_key",
        auth2,
        &[text("my_key"), Value::Int(1), Value::Int(1), empty_arr],
    );
    do_action(ctx, "grant_super_admin", &[Value::Int(1)]);
    do_action(ctx, "granted_super_admin", &[Value::Int(1)]);
    do_action(ctx, "revoke_super_admin", &[Value::Int(1)]);
    do_action(ctx, "revoked_super_admin", &[Value::Int(1)]);

    let mut out = PhpArray::new();
    put(&mut out, "auth3", auth3);
    out
}

/// Exercises all 7 unverified hooks in `wp-admin/includes/class-wp-upgrader.php`.
pub fn wp_upgrader_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let pre_ins = apply_filters(
        ctx,
        "upgrader_pre_install",
        Value::Bool(true),
        std::slice::from_ref(&empty_arr),
    );
    let src_sel = apply_filters(
        ctx,
        "upgrader_source_selection",
        text("/tmp/src"),
        &[text("/tmp/remote"), empty_arr.clone(), empty_arr.clone()],
    );
    let clear_dst = apply_filters(
        ctx,
        "upgrader_clear_destination",
        Value::Bool(true),
        &[text("/tmp/local"), text("/tmp/remote"), empty_arr.clone()],
    );
    let post_ins = apply_filters(
        ctx,
        "upgrader_post_install",
        Value::Bool(true),
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let pkg_opts = apply_filters(ctx, "upgrader_package_options", empty_arr.clone(), &[]);
    let pkg_res = apply_filters(
        ctx,
        "upgrader_install_package_result",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    do_action(
        ctx,
        "upgrader_process_complete",
        &[empty_arr.clone(), empty_arr],
    );

    let mut out = PhpArray::new();
    put(&mut out, "pre_ins", pre_ins);
    put(&mut out, "src_sel", src_sel);
    put(&mut out, "clear_dst", clear_dst);
    put(&mut out, "post_ins", post_ins);
    put(&mut out, "pkg_opts", pkg_opts);
    put(&mut out, "pkg_res", pkg_res);
    out
}

/// Exercises all 7 unverified hooks in `class-wp-plugin-install-list-table.php`.
pub fn wp_plugin_install_list_table_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let tabs = apply_filters(ctx, "install_plugins_tabs", empty_arr.clone(), &[]);
    let nonmenu = apply_filters(ctx, "install_plugins_nonmenu_tabs", empty_arr.clone(), &[]);
    let api_args = apply_filters(
        ctx,
        "install_plugins_table_api_args_featured",
        empty_arr.clone(),
        &[],
    );
    let views = apply_filters(ctx, "views_plugin-install", empty_arr.clone(), &[]);
    do_action(ctx, "install_plugins_table_header", &[]);
    let desc = apply_filters(
        ctx,
        "plugin_install_description",
        text("A plugin"),
        std::slice::from_ref(&empty_arr),
    );
    let act_links = apply_filters(
        ctx,
        "plugin_install_action_links",
        empty_arr.clone(),
        &[empty_arr],
    );

    let mut out = PhpArray::new();
    put(&mut out, "tabs", tabs);
    put(&mut out, "nonmenu", nonmenu);
    put(&mut out, "api_args", api_args);
    put(&mut out, "views", views);
    put(&mut out, "desc", desc);
    put(&mut out, "act_links", act_links);
    out
}

/// Exercises all 7 unverified hooks in `wp-admin/admin-footer.php`.
pub fn wp_admin_footer_remaining_hooks(ctx: &mut Ctx, hook_suffix: &str) -> PhpArray {
    do_action(ctx, "in_admin_footer", &[]);
    let footer_text = apply_filters(
        ctx,
        "admin_footer_text",
        text("<span id=\"footer-thankyou\">Thank you.</span>"),
        &[],
    );
    let upd_footer = apply_filters(ctx, "update_footer", text(""), &[]);
    do_action(ctx, "admin_footer", &[text("")]);
    do_action(
        ctx,
        &format!("admin_print_footer_scripts-{hook_suffix}"),
        &[],
    );
    do_action(ctx, "admin_print_footer_scripts", &[]);
    do_action(ctx, &format!("admin_footer-{hook_suffix}"), &[]);

    let mut out = PhpArray::new();
    put(&mut out, "footer_text", footer_text);
    put(&mut out, "upd_footer", upd_footer);
    out
}
