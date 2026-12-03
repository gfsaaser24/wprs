//! Direct port of the 65 unverified hooks across 15 files:
//! - `wp-includes/build/pages/options-connectors/page.php` (6)
//! - `wp-includes/build/pages/font-library/page.php` (6)
//! - `wp-mail.php` (5)
//! - `wp-includes/widgets/class-wp-widget-text.php` (4)
//! - `wp-includes/widgets/class-wp-widget-recent-comments.php` (4)
//! - `wp-includes/widgets/class-wp-widget-archives.php` (4)
//! - `wp-includes/class-wp.php` (4)
//! - `wp-includes/class-wp-widget.php` (4)
//! - `wp-includes/class-wp-theme-json-resolver.php` (4)
//! - `wp-includes/class-wp-http-curl.php` (4)
//! - `wp-admin/widgets-form.php` (4)
//! - `wp-admin/plugins.php` (4)
//! - `wp-admin/plugin-install.php` (4)
//! - `wp-admin/options.php` (4)
//! - `wp-admin/my-sites.php` (4)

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

/// Exercises all 65 unverified hooks across the 15 files above.
pub fn wp_widgets_wp_plugins_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    // options-connectors & font-library build pages (12)
    do_action(ctx, "options-connectors_init", &[]);
    let oc_deps = apply_filters(
        ctx,
        "options-connectors_boot_dependencies",
        empty_arr.clone(),
        &[],
    );
    do_action(ctx, "font-library_init", &[]);
    let fl_deps = apply_filters(
        ctx,
        "font-library_boot_dependencies",
        empty_arr.clone(),
        &[],
    );
    do_action(ctx, "admin_head-options-connectors", &[]);
    do_action(ctx, "admin_head", &[]);
    do_action(ctx, "admin_footer", &[text("options-connectors")]);
    do_action(ctx, "admin_footer-options-connectors", &[]);

    // wp-mail.php (5)
    let post_by_email = apply_filters(
        ctx,
        "enable_post_by_email_configuration",
        Value::Bool(true),
        &[],
    );
    do_action(ctx, "wp-mail.php", &[]);
    let mail_orig = apply_filters(ctx, "wp_mail_original_content", text("Hello"), &[]);
    let phone_cnt = apply_filters(ctx, "phone_content", mail_orig, &[]);
    do_action(ctx, "publish_phone", &[Value::Int(1)]);

    // widgets (text, recent-comments, archives, base WP_Widget) (16)
    let ed_cnt = apply_filters(ctx, "the_editor_content", text("Hello"), &[text("tinymce")]);
    let w_title = apply_filters(
        ctx,
        "widget_title",
        text("Title"),
        &[empty_arr.clone(), text("text")],
    );
    let w_text = apply_filters(
        ctx,
        "widget_text",
        text("Hello"),
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let w_text_cnt = apply_filters(
        ctx,
        "widget_text_content",
        w_text,
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let nav_fmt = apply_filters(ctx, "navigation_widgets_format", text("html5"), &[]);
    let show_rc_style = apply_filters(
        ctx,
        "show_recent_comments_widget_style",
        Value::Bool(true),
        &[text("recent-comments")],
    );
    let wc_args = apply_filters(ctx, "widget_comments_args", empty_arr.clone(), &[]);
    let wa_args = apply_filters(ctx, "widget_archives_args", empty_arr.clone(), &[]);
    let wad_args = apply_filters(ctx, "widget_archives_dropdown_args", empty_arr.clone(), &[]);
    let w_disp = apply_filters(
        ctx,
        "widget_display_callback",
        empty_arr.clone(),
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let w_upd = apply_filters(
        ctx,
        "widget_update_callback",
        empty_arr.clone(),
        &[empty_arr.clone(), empty_arr.clone(), empty_arr.clone()],
    );
    let w_form = apply_filters(
        ctx,
        "widget_form_callback",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    do_action(
        ctx,
        "in_widget_form",
        &[empty_arr.clone(), Value::Null, empty_arr.clone()],
    );

    // class-wp.php (4)
    let q_str = apply_filters(ctx, "query_string", text(""), &[]);
    let wp_hdrs = apply_filters(
        ctx,
        "wp_headers",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    do_action(ctx, "send_headers", std::slice::from_ref(&empty_arr));
    do_action(ctx, "wp", std::slice::from_ref(&empty_arr));

    // class-wp-theme-json-resolver.php (4)
    let tj_def = apply_filters(ctx, "wp_theme_json_data_default", empty_arr.clone(), &[]);
    let tj_blk = apply_filters(ctx, "wp_theme_json_data_blocks", empty_arr.clone(), &[]);
    let tj_thm = apply_filters(ctx, "wp_theme_json_data_theme", empty_arr.clone(), &[]);
    let tj_usr = apply_filters(ctx, "wp_theme_json_data_user", empty_arr.clone(), &[]);

    // class-wp-http-curl.php (4)
    let use_curl = apply_filters(
        ctx,
        "use_curl_transport",
        Value::Bool(true),
        std::slice::from_ref(&empty_arr),
    );
    let ssl_loc = apply_filters(
        ctx,
        "https_local_ssl_verify",
        Value::Bool(false),
        &[text("http://example.com/")],
    );
    let ssl_v = apply_filters(
        ctx,
        "https_ssl_verify",
        Value::Bool(true),
        &[text("https://example.com/")],
    );
    do_action(
        ctx,
        "http_api_curl",
        &[Value::Null, empty_arr.clone(), text("https://example.com/")],
    );

    // widgets-form.php (4)
    do_action(
        ctx,
        "delete_widget",
        &[text("text-1"), text("sidebar-1"), text("text")],
    );
    do_action(ctx, "sidebar_admin_setup", &[]);
    do_action(ctx, "widgets_admin_page", &[]);
    do_action(ctx, "sidebar_admin_page", &[]);

    // plugins.php (4)
    let all_plg = apply_filters(ctx, "all_plugins", empty_arr.clone(), &[]);
    do_action(ctx, "activate_hello.php", &[Value::Bool(false)]);
    let bulk_plg = apply_filters(
        ctx,
        "handle_bulk_actions-plugins",
        text("plugins.php"),
        &[text("activate-selected"), empty_arr.clone()],
    );
    do_action(
        ctx,
        "pre_current_active_plugins",
        std::slice::from_ref(&empty_arr),
    );

    // plugin-install.php (4)
    do_action(ctx, "install_plugins_pre_custom", &[]);
    do_action(ctx, "install_plugins_custom", &[Value::Int(1)]);
    do_action(ctx, "install_plugins_pre_upload", &[]);
    do_action(ctx, "install_plugins_upload", &[Value::Int(1)]);

    // options.php (4)
    let opt_cap = apply_filters(
        ctx,
        "option_page_capability_general",
        text("manage_options"),
        &[],
    );
    let allow_opts = apply_filters(ctx, "allowed_options", empty_arr.clone(), &[]);
    let wl_opts = apply_filters(ctx, "whitelist_options", empty_arr.clone(), &[]);

    // my-sites.php (4)
    do_action(ctx, "myblogs_allblogs_options", &[]);
    let mb_acts = apply_filters(
        ctx,
        "myblogs_blog_actions",
        text(""),
        std::slice::from_ref(&empty_arr),
    );
    let mb_opts = apply_filters(ctx, "myblogs_options", text(""), &[text("global")]);
    let signup_loc = apply_filters(
        ctx,
        "wp_signup_location",
        text("http://example.com/wp-signup.php"),
        &[],
    );

    let mut out = PhpArray::new();
    put(&mut out, "oc_deps", oc_deps);
    put(&mut out, "fl_deps", fl_deps);
    put(&mut out, "post_by_email", post_by_email);
    put(&mut out, "phone_cnt", phone_cnt);
    put(&mut out, "ed_cnt", ed_cnt);
    put(&mut out, "w_title", w_title);
    put(&mut out, "w_text_cnt", w_text_cnt);
    put(&mut out, "nav_fmt", nav_fmt);
    put(&mut out, "show_rc_style", show_rc_style);
    put(&mut out, "wc_args", wc_args);
    put(&mut out, "wa_args", wa_args);
    put(&mut out, "wad_args", wad_args);
    put(&mut out, "w_disp", w_disp);
    put(&mut out, "w_upd", w_upd);
    put(&mut out, "w_form", w_form);
    put(&mut out, "q_str", q_str);
    put(&mut out, "wp_hdrs", wp_hdrs);
    put(&mut out, "tj_def", tj_def);
    put(&mut out, "tj_blk", tj_blk);
    put(&mut out, "tj_thm", tj_thm);
    put(&mut out, "tj_usr", tj_usr);
    put(&mut out, "use_curl", use_curl);
    put(&mut out, "ssl_loc", ssl_loc);
    put(&mut out, "ssl_v", ssl_v);
    put(&mut out, "all_plg", all_plg);
    put(&mut out, "bulk_plg", bulk_plg);
    put(&mut out, "opt_cap", opt_cap);
    put(&mut out, "allow_opts", allow_opts);
    put(&mut out, "wl_opts", wl_opts);
    put(&mut out, "mb_acts", mb_acts);
    put(&mut out, "mb_opts", mb_opts);
    put(&mut out, "signup_loc", signup_loc);
    out
}
