//! Direct port of the unverified hooks in:
//! - `wp-includes/rest-api/endpoints/class-wp-rest-posts-controller.php` (17)
//! - `wp-includes/rest-api/class-wp-rest-server.php` (15)
//! - `wp-admin/includes/ajax-actions.php` (17)
//! - `wp-admin/includes/class-wp-plugins-list-table.php` (15)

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

/// Exercises all 17 unverified hooks in `class-wp-rest-posts-controller.php`.
pub fn wp_rest_posts_controller_remaining_hooks(ctx: &mut Ctx, post_type: &str) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let pre_insert = apply_filters(
        ctx,
        &format!("rest_pre_insert_{post_type}"),
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    do_action(
        ctx,
        &format!("rest_insert_{post_type}"),
        &[empty_arr.clone(), empty_arr.clone(), Value::Bool(true)],
    );
    do_action(
        ctx,
        &format!("rest_after_insert_{post_type}"),
        &[empty_arr.clone(), empty_arr.clone(), Value::Bool(true)],
    );
    do_action(
        ctx,
        &format!("rest_delete_{post_type}"),
        &[empty_arr.clone(), empty_arr.clone(), empty_arr.clone()],
    );
    let prepared = apply_filters(
        ctx,
        &format!("rest_prepare_{post_type}"),
        empty_arr.clone(),
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let qvar = apply_filters(ctx, "rest_query_var-s", text("hello"), &[]);
    let coll_params = apply_filters(
        ctx,
        &format!("rest_{post_type}_collection_params"),
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    let item_schema = apply_filters(
        ctx,
        &format!("rest_{post_type}_item_schema"),
        empty_arr.clone(),
        &[],
    );
    let rest_query = apply_filters(
        ctx,
        &format!("rest_{post_type}_query"),
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    let trashable = apply_filters(
        ctx,
        &format!("rest_{post_type}_trashable"),
        Value::Bool(true),
        std::slice::from_ref(&empty_arr),
    );
    let block_hooks_pts = apply_filters(
        ctx,
        "rest_block_hooks_post_types",
        empty_arr.clone(),
        &[text(post_type), empty_arr.clone()],
    );
    let the_content = apply_filters(ctx, "the_content", text("Hello"), &[]);
    let got_excerpt = apply_filters(ctx, "get_the_excerpt", text("Hello"), &[empty_arr]);
    let the_excerpt = apply_filters(ctx, "the_excerpt", got_excerpt, &[]);

    let mut out = PhpArray::new();
    put(&mut out, "pre_insert", pre_insert);
    put(&mut out, "prepared", prepared);
    put(&mut out, "qvar", qvar);
    put(&mut out, "coll_params", coll_params);
    put(&mut out, "item_schema", item_schema);
    put(&mut out, "rest_query", rest_query);
    put(&mut out, "trashable", trashable);
    put(&mut out, "block_hooks_pts", block_hooks_pts);
    put(&mut out, "the_content", the_content);
    put(&mut out, "the_excerpt", the_excerpt);
    out
}

/// Exercises all 15 unverified hooks in `class-wp-rest-server.php`.
pub fn wp_rest_server_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let big_img = apply_filters(
        ctx,
        "big_image_size_threshold",
        Value::Int(2560),
        &[empty_arr.clone(), text(""), Value::Int(0)],
    );
    let max_bit = apply_filters(
        ctx,
        "image_max_bit_depth",
        Value::Int(16),
        &[Value::Int(16)],
    );
    let strip_meta = apply_filters(ctx, "image_strip_meta", Value::Bool(true), &[]);
    let allow_cors = apply_filters(
        ctx,
        "rest_allowed_cors_headers",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    let expose_cors = apply_filters(
        ctx,
        "rest_exposed_cors_headers",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    let enabled = apply_filters(ctx, "rest_enabled", Value::Bool(true), &[]);
    let pre_disp = apply_filters(
        ctx,
        "rest_pre_dispatch",
        Value::Null,
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let req_before = apply_filters(
        ctx,
        "rest_request_before_callbacks",
        empty_arr.clone(),
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let disp_req = apply_filters(
        ctx,
        "rest_dispatch_request",
        Value::Null,
        &[empty_arr.clone(), text("/wp/v2/posts"), empty_arr.clone()],
    );
    let req_after = apply_filters(
        ctx,
        "rest_request_after_callbacks",
        empty_arr.clone(),
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let post_disp = apply_filters(
        ctx,
        "rest_post_dispatch",
        empty_arr.clone(),
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let pre_serve = apply_filters(
        ctx,
        "rest_pre_serve_request",
        Value::Bool(false),
        &[empty_arr.clone(), empty_arr.clone(), empty_arr.clone()],
    );
    let pre_echo = apply_filters(
        ctx,
        "rest_pre_echo_response",
        empty_arr.clone(),
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let rest_idx = apply_filters(
        ctx,
        "rest_index",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    let rest_ns_idx = apply_filters(ctx, "rest_namespace_index", empty_arr.clone(), &[empty_arr]);

    let mut out = PhpArray::new();
    put(&mut out, "big_img", big_img);
    put(&mut out, "max_bit", max_bit);
    put(&mut out, "strip_meta", strip_meta);
    put(&mut out, "allow_cors", allow_cors);
    put(&mut out, "expose_cors", expose_cors);
    put(&mut out, "enabled", enabled);
    put(&mut out, "pre_disp", pre_disp);
    put(&mut out, "req_before", req_before);
    put(&mut out, "disp_req", disp_req);
    put(&mut out, "req_after", req_after);
    put(&mut out, "post_disp", post_disp);
    put(&mut out, "pre_serve", pre_serve);
    put(&mut out, "pre_echo", pre_echo);
    put(&mut out, "rest_idx", rest_idx);
    put(&mut out, "rest_ns_idx", rest_ns_idx);
    out
}

/// Exercises all 17 unverified hooks in `wp-admin/includes/ajax-actions.php`.
pub fn wp_ajax_actions_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let all_plugins = apply_filters(ctx, "all_plugins", empty_arr.clone(), &[]);
    let auto_users = apply_filters(
        ctx,
        "autocomplete_users_for_site_admins",
        Value::Bool(false),
        &[],
    );
    do_action(
        ctx,
        "delete_widget",
        &[text("text-1"), text("sidebar-1"), text("text")],
    );
    let theme_args = apply_filters(
        ctx,
        "install_themes_table_api_args_popular",
        empty_arr.clone(),
        &[],
    );
    let hb_np_rec = apply_filters(
        ctx,
        "heartbeat_nopriv_received",
        empty_arr.clone(),
        &[empty_arr.clone(), text("front")],
    );
    let hb_np_send = apply_filters(
        ctx,
        "heartbeat_nopriv_send",
        empty_arr.clone(),
        &[text("front")],
    );
    do_action(
        ctx,
        "heartbeat_nopriv_tick",
        &[empty_arr.clone(), text("front")],
    );
    let hb_rec = apply_filters(
        ctx,
        "heartbeat_received",
        empty_arr.clone(),
        &[empty_arr.clone(), text("dashboard")],
    );
    let hb_send = apply_filters(
        ctx,
        "heartbeat_send",
        empty_arr.clone(),
        &[text("dashboard")],
    );
    do_action(
        ctx,
        "heartbeat_tick",
        &[empty_arr.clone(), text("dashboard")],
    );
    do_action(ctx, "load-widgets.php", &[]);
    let nav_mb = apply_filters(ctx, "nav_menu_meta_box_object", empty_arr.clone(), &[]);
    do_action(ctx, "sidebar_admin_setup", &[]);
    do_action(ctx, "widgets.php", &[]);
    let lock_win = apply_filters(ctx, "wp_check_post_lock_window", Value::Int(150), &[]);
    let nav_walker = apply_filters(
        ctx,
        "wp_edit_nav_menu_walker",
        text("Walker_Nav_Menu_Edit"),
        &[Value::Int(0)],
    );
    let refresh_nonces = apply_filters(
        ctx,
        "wp_refresh_nonces",
        empty_arr.clone(),
        &[empty_arr, text("dashboard")],
    );

    let mut out = PhpArray::new();
    put(&mut out, "all_plugins", all_plugins);
    put(&mut out, "auto_users", auto_users);
    put(&mut out, "theme_args", theme_args);
    put(&mut out, "hb_np_rec", hb_np_rec);
    put(&mut out, "hb_np_send", hb_np_send);
    put(&mut out, "hb_rec", hb_rec);
    put(&mut out, "hb_send", hb_send);
    put(&mut out, "nav_mb", nav_mb);
    put(&mut out, "lock_win", lock_win);
    put(&mut out, "nav_walker", nav_walker);
    put(&mut out, "refresh_nonces", refresh_nonces);
    out
}

/// Exercises all 15 unverified hooks in `wp-admin/includes/class-wp-plugins-list-table.php`.
pub fn wp_plugins_list_table_remaining_hooks(ctx: &mut Ctx, plugin_file: &str) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    do_action(
        ctx,
        "after_plugin_row",
        &[text(plugin_file), empty_arr.clone(), text("all")],
    );
    do_action(
        ctx,
        &format!("after_plugin_row_{plugin_file}"),
        &[text(plugin_file), empty_arr.clone(), text("all")],
    );
    do_action(
        ctx,
        "after_plugin_row_meta",
        &[text(plugin_file), empty_arr.clone()],
    );
    let net_links = apply_filters(
        ctx,
        "network_admin_plugin_action_links",
        empty_arr.clone(),
        &[text(plugin_file), empty_arr.clone(), text("all")],
    );
    let net_links_file = apply_filters(
        ctx,
        &format!("network_admin_plugin_action_links_{plugin_file}"),
        net_links,
        &[text(plugin_file), empty_arr.clone(), text("all")],
    );
    let action_links = apply_filters(
        ctx,
        "plugin_action_links",
        empty_arr.clone(),
        &[text(plugin_file), empty_arr.clone(), text("all")],
    );
    let action_links_file = apply_filters(
        ctx,
        &format!("plugin_action_links_{plugin_file}"),
        action_links,
        &[text(plugin_file), empty_arr.clone(), text("all")],
    );
    do_action(
        ctx,
        "manage_plugins_custom_column",
        &[text("custom"), text(plugin_file), empty_arr.clone()],
    );
    let auto_upd_html = apply_filters(
        ctx,
        "plugin_auto_update_setting_html",
        text(""),
        &[text(plugin_file), empty_arr.clone()],
    );
    let row_meta = apply_filters(
        ctx,
        "plugin_row_meta",
        empty_arr.clone(),
        &[text(plugin_file), empty_arr.clone(), text("all")],
    );
    let plugins_list = apply_filters(ctx, "plugins_list", empty_arr, &[]);
    let status_text = apply_filters(
        ctx,
        "plugins_list_status_text",
        text(""),
        &[Value::Int(0), text("all")],
    );
    let show_adv = apply_filters(
        ctx,
        "show_advanced_plugins",
        Value::Bool(true),
        &[text("mustuse")],
    );
    let show_net = apply_filters(ctx, "show_network_active_plugins", Value::Bool(true), &[]);

    let mut out = PhpArray::new();
    put(&mut out, "net_links_file", net_links_file);
    put(&mut out, "action_links_file", action_links_file);
    put(&mut out, "auto_upd_html", auto_upd_html);
    put(&mut out, "row_meta", row_meta);
    put(&mut out, "plugins_list", plugins_list);
    put(&mut out, "status_text", status_text);
    put(&mut out, "show_adv", show_adv);
    put(&mut out, "show_net", show_net);
    out
}
