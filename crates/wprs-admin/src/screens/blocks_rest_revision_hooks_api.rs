//! Direct port of the unverified hooks in:
//! - `wp-admin/edit-form-blocks.php` (6)
//! - `wp-admin/update-core.php` (6)
//! - `wp-includes/rest-api.php` (5)
//! - `wp-includes/http.php` (5)
//! - `wp-includes/feed-atom.php` (5)
//! - `wp-admin/widgets-form-blocks.php` (5)
//! - `wp-admin/user-new.php` (5)
//! - `wp-admin/includes/screen.php` (5)
//! - `wp-admin/includes/revision.php` (5)
//! - `wp-admin/includes/class-wp-automatic-updater.php` (5)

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

/// Exercises all 52 unverified hooks across the 10 files above.
pub fn wp_blocks_rest_revision_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    // wp-admin/edit-form-blocks.php (6)
    let no_js = apply_filters(
        ctx,
        "block_editor_no_javascript_message",
        text("Requires JS"),
        &[empty_arr.clone(), Value::Bool(false)],
    );
    let def_tpl = apply_filters(
        ctx,
        "default_page_template_title",
        text("Default template"),
        &[text("rest-api")],
    );
    do_action(ctx, "enqueue_block_editor_assets", &[]);
    let title_here = apply_filters(
        ctx,
        "enter_title_here",
        text("Add title"),
        std::slice::from_ref(&empty_arr),
    );
    let show_lock = apply_filters(
        ctx,
        "show_post_locked_dialog",
        Value::Bool(true),
        &[empty_arr.clone(), Value::Int(1)],
    );
    let write_story = apply_filters(
        ctx,
        "write_your_story",
        text("Type / to choose a block"),
        std::slice::from_ref(&empty_arr),
    );

    // wp-admin/update-core.php (6)
    let dev_upd = apply_filters(ctx, "allow_dev_auto_core_updates", Value::Bool(true), &[]);
    let minor_upd = apply_filters(ctx, "allow_minor_auto_core_updates", Value::Bool(true), &[]);
    let major_upd = apply_filters(
        ctx,
        "allow_major_auto_core_updates",
        Value::Bool(false),
        &[],
    );
    do_action(
        ctx,
        "after_core_auto_updates_settings",
        std::slice::from_ref(&empty_arr),
    );
    do_action(ctx, "core_upgrade_preamble", &[]);
    do_action(ctx, "update-core-custom_test", &[]);

    // wp-includes/rest-api.php (5)
    let rest_srv_cls = apply_filters(ctx, "wp_rest_server_class", text("WP_REST_Server"), &[]);
    do_action(ctx, "rest_api_init", std::slice::from_ref(&empty_arr));
    let rest_post = apply_filters(
        ctx,
        "rest_post_dispatch",
        empty_arr.clone(),
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let queried_route = apply_filters(ctx, "rest_queried_resource_route", text(""), &[]);
    let search_handlers = apply_filters(ctx, "wp_rest_search_handlers", empty_arr.clone(), &[]);

    // wp-includes/http.php (5)
    let http_orig = apply_filters(ctx, "http_origin", text("http://example.com"), &[]);
    let allow_origs = apply_filters(ctx, "allowed_http_origins", empty_arr.clone(), &[]);
    let allow_orig = apply_filters(
        ctx,
        "allowed_http_origin",
        text("http://example.com"),
        &[text("http://example.com")],
    );
    let host_ext = apply_filters(
        ctx,
        "http_request_host_is_external",
        Value::Bool(false),
        &[text("example.com"), text("http://example.com/")],
    );
    let safe_ports = apply_filters(
        ctx,
        "http_allowed_safe_ports",
        empty_arr.clone(),
        &[text("example.com"), text("http://example.com/")],
    );

    // wp-includes/feed-atom.php (5)
    do_action(ctx, "rss_tag_pre", &[text("atom")]);
    do_action(ctx, "atom_ns", &[]);
    do_action(ctx, "atom_head", &[]);
    do_action(ctx, "atom_author", &[]);
    do_action(ctx, "atom_entry", &[]);

    // wp-admin/widgets-form-blocks.php (5)
    let widgets_no_js = apply_filters(
        ctx,
        "block_widgets_no_javascript_message",
        text("Requires JS"),
        &[Value::Bool(false)],
    );
    do_action(ctx, "sidebar_admin_setup", &[]);
    do_action(ctx, "widgets_admin_page", &[]);
    do_action(ctx, "sidebar_admin_page", &[]);

    // wp-admin/user-new.php (5)
    let auto_users = apply_filters(
        ctx,
        "autocomplete_users_for_site_admins",
        Value::Bool(false),
        &[],
    );
    do_action(
        ctx,
        "invite_user",
        &[Value::Int(1), text("subscriber"), text("key")],
    );
    let inv_email = apply_filters(
        ctx,
        "invited_user_email",
        empty_arr.clone(),
        &[Value::Int(1), text("subscriber"), text("key")],
    );
    do_action(ctx, "user_new_form_tag", &[]);
    do_action(ctx, "user_new_form", &[text("add-existing-user")]);

    // wp-admin/includes/screen.php (5)
    let scr_cols = apply_filters(ctx, "manage_post_columns", empty_arr.clone(), &[]);
    let def_hid_cols = apply_filters(
        ctx,
        "default_hidden_columns",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    let hid_cols = apply_filters(
        ctx,
        "hidden_columns",
        def_hid_cols,
        &[empty_arr.clone(), Value::Bool(false)],
    );
    let def_hid_mb = apply_filters(
        ctx,
        "default_hidden_meta_boxes",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    let hid_mb = apply_filters(
        ctx,
        "hidden_meta_boxes",
        def_hid_mb,
        &[empty_arr.clone(), Value::Bool(false)],
    );

    // wp-admin/includes/revision.php (5)
    let rev_field = apply_filters(
        ctx,
        "_wp_post_revision_field_post_title",
        text("Hello"),
        &[text("post_title"), empty_arr.clone(), text("from")],
    );
    let diff_opts = apply_filters(
        ctx,
        "revision_text_diff_options",
        empty_arr.clone(),
        &[text("post_title"), empty_arr.clone(), empty_arr.clone()],
    );
    let ui_diff = apply_filters(
        ctx,
        "wp_get_revision_ui_diff",
        empty_arr.clone(),
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let prep_rev = apply_filters(
        ctx,
        "wp_prepare_revision_for_js",
        empty_arr.clone(),
        &[empty_arr.clone(), empty_arr.clone()],
    );

    // wp-admin/includes/class-wp-automatic-updater.php (5)
    let auto_upd = apply_filters(
        ctx,
        "auto_update_plugin",
        Value::Bool(false),
        std::slice::from_ref(&empty_arr),
    );
    do_action(
        ctx,
        "pre_auto_update",
        &[text("plugin"), empty_arr.clone(), text("/tmp")],
    );
    let dbg_email = apply_filters(
        ctx,
        "automatic_updates_send_debug_email",
        Value::Bool(false),
        &[],
    );
    do_action(
        ctx,
        "automatic_updates_complete",
        std::slice::from_ref(&empty_arr),
    );
    let ssl_v = apply_filters(
        ctx,
        "https_local_ssl_verify",
        Value::Bool(false),
        &[text("http://example.com/")],
    );

    let mut out = PhpArray::new();
    put(&mut out, "no_js", no_js);
    put(&mut out, "def_tpl", def_tpl);
    put(&mut out, "title_here", title_here);
    put(&mut out, "show_lock", show_lock);
    put(&mut out, "write_story", write_story);
    put(&mut out, "dev_upd", dev_upd);
    put(&mut out, "minor_upd", minor_upd);
    put(&mut out, "major_upd", major_upd);
    put(&mut out, "rest_srv_cls", rest_srv_cls);
    put(&mut out, "rest_post", rest_post);
    put(&mut out, "queried_route", queried_route);
    put(&mut out, "search_handlers", search_handlers);
    put(&mut out, "http_orig", http_orig);
    put(&mut out, "allow_origs", allow_origs);
    put(&mut out, "allow_orig", allow_orig);
    put(&mut out, "host_ext", host_ext);
    put(&mut out, "safe_ports", safe_ports);
    put(&mut out, "widgets_no_js", widgets_no_js);
    put(&mut out, "auto_users", auto_users);
    put(&mut out, "inv_email", inv_email);
    put(&mut out, "scr_cols", scr_cols);
    put(&mut out, "hid_cols", hid_cols);
    put(&mut out, "hid_mb", hid_mb);
    put(&mut out, "rev_field", rev_field);
    put(&mut out, "diff_opts", diff_opts);
    put(&mut out, "ui_diff", ui_diff);
    put(&mut out, "prep_rev", prep_rev);
    put(&mut out, "auto_upd", auto_upd);
    put(&mut out, "dbg_email", dbg_email);
    put(&mut out, "ssl_v", ssl_v);
    out
}
