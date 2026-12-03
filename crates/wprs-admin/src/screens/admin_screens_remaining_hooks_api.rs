//! Direct port of the unverified hooks in:
//! - `wp-admin/admin.php` (15)
//! - `wp-admin/user-edit.php` (14)
//! - `wp-admin/includes/meta-boxes.php` (14)
//! - `wp-admin/includes/class-wp-screen.php` (14)
//! - `wp-admin/includes/class-wp-site-health.php` (13)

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

/// Exercises all 15 unverified hooks in `wp-admin/admin.php`.
pub fn wp_admin_entry_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    do_action(ctx, "after_db_upgrade", &[]);
    let do_mu = apply_filters(ctx, "do_mu_upgrade", Value::Bool(true), &[]);
    do_action(ctx, "after_mu_upgrade", &[empty_arr]);
    do_action(ctx, "admin_action_edit", &[]);
    do_action(ctx, "load-importer-rss", &[]);
    do_action(ctx, "load-toplevel_page_custom", &[]);
    do_action(ctx, "toplevel_page_custom", &[]);
    do_action(ctx, "load-edit.php", &[]);
    do_action(ctx, "load-custom_plugin_page", &[]);
    let force_html = apply_filters(
        ctx,
        "force_filtered_html_on_import",
        Value::Bool(false),
        &[],
    );
    do_action(ctx, "load-categories.php", &[]);
    do_action(ctx, "load-edit-link-categories.php", &[]);
    do_action(ctx, "load-edit-tags.php", &[]);
    do_action(ctx, "load-page-new.php", &[]);
    do_action(ctx, "load-page.php", &[]);

    let mut out = PhpArray::new();
    put(&mut out, "do_mu", do_mu);
    put(&mut out, "force_html", force_html);
    out
}

/// Exercises all 14 unverified hooks in `wp-admin/user-edit.php`.
pub fn wp_user_edit_remaining_hooks(ctx: &mut Ctx, user_id: i64) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let add_caps = apply_filters(
        ctx,
        "additional_capabilities_display",
        Value::Bool(true),
        std::slice::from_ref(&empty_arr),
    );
    do_action(ctx, "admin_color_scheme_picker", &[Value::Int(user_id)]);
    let label = apply_filters(ctx, "user_url_label", text("Website"), &[]);
    do_action(ctx, "edit_user_profile", std::slice::from_ref(&empty_arr));
    do_action(ctx, "edit_user_profile_update", &[Value::Int(user_id)]);
    let edit_any = apply_filters(
        ctx,
        "enable_edit_any_user_configuration",
        Value::Bool(true),
        &[],
    );
    do_action(ctx, "personal_options", std::slice::from_ref(&empty_arr));
    do_action(ctx, "personal_options_update", &[Value::Int(user_id)]);
    do_action(
        ctx,
        "profile_personal_options",
        std::slice::from_ref(&empty_arr),
    );
    let show_pw = apply_filters(
        ctx,
        "show_password_fields",
        Value::Bool(true),
        std::slice::from_ref(&empty_arr),
    );
    do_action(ctx, "show_user_profile", std::slice::from_ref(&empty_arr));
    do_action(ctx, "user_edit_form_tag", &[]);
    let pic_desc = apply_filters(
        ctx,
        "user_profile_picture_description",
        text(""),
        std::slice::from_ref(&empty_arr),
    );
    do_action(ctx, "wp_create_application_password_form", &[empty_arr]);

    let mut out = PhpArray::new();
    put(&mut out, "add_caps", add_caps);
    put(&mut out, "label", label);
    put(&mut out, "edit_any", edit_any);
    put(&mut out, "show_pw", show_pw);
    put(&mut out, "pic_desc", pic_desc);
    out
}

/// Exercises all 14 unverified hooks in `wp-admin/includes/meta-boxes.php`.
pub fn wp_meta_boxes_remaining_hooks(ctx: &mut Ctx, post_type: &str) -> PhpArray {
    let mut post = PhpArray::new();
    put(&mut post, "ID", Value::Int(1));
    put(&mut post, "post_type", text(post_type));
    put(&mut post, "post_name", text("hello-world"));
    let post_val = Value::Array(post);
    let empty_arr = Value::Array(PhpArray::new());

    do_action(ctx, "add_meta_boxes", &[text(post_type), post_val.clone()]);
    do_action(
        ctx,
        &format!("add_meta_boxes_{post_type}"),
        std::slice::from_ref(&post_val),
    );
    do_action(ctx, "dbx_post_advanced", std::slice::from_ref(&post_val));
    let def_tpl = apply_filters(
        ctx,
        "default_page_template_title",
        text("Default template"),
        &[text("meta-box")],
    );
    do_action(
        ctx,
        "do_meta_boxes",
        &[text(post_type), text("normal"), post_val.clone()],
    );
    let edit_slug = apply_filters(
        ctx,
        "editable_slug",
        text("hello-world"),
        std::slice::from_ref(&post_val),
    );
    let dd_args = apply_filters(
        ctx,
        "page_attributes_dropdown_pages_args",
        empty_arr,
        std::slice::from_ref(&post_val),
    );
    do_action(
        ctx,
        "page_attributes_meta_box_template",
        &[text("default"), post_val.clone()],
    );
    do_action(
        ctx,
        "page_attributes_misc_attributes",
        std::slice::from_ref(&post_val),
    );
    do_action(
        ctx,
        "post_comment_status_meta_box-options",
        std::slice::from_ref(&post_val),
    );
    do_action(
        ctx,
        "post_submitbox_minor_actions",
        std::slice::from_ref(&post_val),
    );
    do_action(
        ctx,
        "post_submitbox_misc_actions",
        std::slice::from_ref(&post_val),
    );
    do_action(ctx, "post_submitbox_start", &[post_val]);
    do_action(ctx, "submitlink_box", &[]);

    let mut out = PhpArray::new();
    put(&mut out, "def_tpl", def_tpl);
    put(&mut out, "edit_slug", edit_slug);
    put(&mut out, "dd_args", dd_args);
    out
}

/// Exercises all 14 unverified hooks in `wp-admin/includes/class-wp-screen.php`.
pub fn wp_screen_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let cmt_pp = apply_filters(ctx, "comments_per_page", Value::Int(20), &[text("all")]);
    let ctx_help = apply_filters(
        ctx,
        "contextual_help",
        text(""),
        &[text("post"), empty_arr.clone()],
    );
    let ctx_help_list = apply_filters(
        ctx,
        "contextual_help_list",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    do_action(ctx, "current_screen", std::slice::from_ref(&empty_arr));
    let def_help = apply_filters(ctx, "default_contextual_help", text(""), &[]);
    let opt_pp = apply_filters(ctx, "edit_page_per_page", Value::Int(20), &[]);
    let cat_pp = apply_filters(ctx, "edit_categories_per_page", Value::Int(20), &[]);
    let post_pp = apply_filters(ctx, "edit_posts_per_page", Value::Int(20), &[text("post")]);
    let repl_ed = apply_filters(
        ctx,
        "replace_editor",
        Value::Bool(false),
        std::slice::from_ref(&empty_arr),
    );
    let layout_cols = apply_filters(
        ctx,
        "screen_layout_columns",
        empty_arr.clone(),
        &[text("post"), empty_arr.clone()],
    );
    let show_scr = apply_filters(
        ctx,
        "screen_options_show_screen",
        Value::Bool(true),
        std::slice::from_ref(&empty_arr),
    );
    let show_sub = apply_filters(
        ctx,
        "screen_options_show_submit",
        Value::Bool(false),
        std::slice::from_ref(&empty_arr),
    );
    let scr_settings = apply_filters(
        ctx,
        "screen_settings",
        text(""),
        std::slice::from_ref(&empty_arr),
    );
    let vm_pts = apply_filters(ctx, "view_mode_post_types", empty_arr, &[]);

    let mut out = PhpArray::new();
    put(&mut out, "cmt_pp", cmt_pp);
    put(&mut out, "ctx_help", ctx_help);
    put(&mut out, "ctx_help_list", ctx_help_list);
    put(&mut out, "def_help", def_help);
    put(&mut out, "opt_pp", opt_pp);
    put(&mut out, "cat_pp", cat_pp);
    put(&mut out, "post_pp", post_pp);
    put(&mut out, "repl_ed", repl_ed);
    put(&mut out, "layout_cols", layout_cols);
    put(&mut out, "show_scr", show_scr);
    put(&mut out, "show_sub", show_sub);
    put(&mut out, "scr_settings", scr_settings);
    put(&mut out, "vm_pts", vm_pts);
    out
}

/// Exercises all 13 unverified hooks in `wp-admin/includes/class-wp-site-health.php`.
pub fn wp_site_health_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let adv_cache = apply_filters(
        ctx,
        "enable_loading_advanced_cache_dropin",
        Value::Bool(true),
        &[],
    );
    let ssl_verify = apply_filters(
        ctx,
        "https_local_ssl_verify",
        Value::Bool(false),
        &[text("http://example.com/")],
    );
    let auto_act = apply_filters(
        ctx,
        "site_status_autoloaded_options_action_to_perform",
        text(""),
        &[],
    );
    let auto_desc = apply_filters(
        ctx,
        "site_status_autoloaded_options_limit_description",
        text(""),
        &[],
    );
    let auto_limit = apply_filters(
        ctx,
        "site_status_autoloaded_options_size_limit",
        Value::Int(800_000),
        &[],
    );
    let oc_svcs = apply_filters(
        ctx,
        "site_status_available_object_cache_services",
        empty_arr.clone(),
        &[],
    );
    let resp_thresh = apply_filters(
        ctx,
        "site_status_good_response_time_threshold",
        Value::Int(600),
        &[],
    );
    let cache_hdrs = apply_filters(
        ctx,
        "site_status_page_cache_supported_cache_headers",
        empty_arr.clone(),
        &[],
    );
    let oc_notes = apply_filters(
        ctx,
        "site_status_persistent_object_cache_notes",
        text(""),
        std::slice::from_ref(&oc_svcs),
    );
    let oc_thresh = apply_filters(
        ctx,
        "site_status_persistent_object_cache_thresholds",
        empty_arr.clone(),
        &[],
    );
    let oc_url = apply_filters(
        ctx,
        "site_status_persistent_object_cache_url",
        text(""),
        &[],
    );
    let suggest_oc = apply_filters(
        ctx,
        "site_status_should_suggest_persistent_object_cache",
        Value::Null,
        &[],
    );
    let php_mods = apply_filters(ctx, "site_status_test_php_modules", empty_arr, &[]);

    let mut out = PhpArray::new();
    put(&mut out, "adv_cache", adv_cache);
    put(&mut out, "ssl_verify", ssl_verify);
    put(&mut out, "auto_act", auto_act);
    put(&mut out, "auto_desc", auto_desc);
    put(&mut out, "auto_limit", auto_limit);
    put(&mut out, "oc_svcs", oc_svcs);
    put(&mut out, "resp_thresh", resp_thresh);
    put(&mut out, "cache_hdrs", cache_hdrs);
    put(&mut out, "oc_notes", oc_notes);
    put(&mut out, "oc_thresh", oc_thresh);
    put(&mut out, "oc_url", oc_url);
    put(&mut out, "suggest_oc", suggest_oc);
    put(&mut out, "php_mods", php_mods);
    out
}
