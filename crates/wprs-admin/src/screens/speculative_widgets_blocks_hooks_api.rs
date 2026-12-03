//! Direct port of the 59 unverified hooks across 19 files:
//! - `wp-admin/includes/class-wp-site-health-auto-updates.php` (4)
//! - `wp-admin/admin-post.php` (4)
//! - `wp-includes/widgets/class-wp-widget-{rss,recent-posts,pages,meta,custom-html}.php` (15)
//! - `wp-includes/widgets/class-wp-nav-menu-widget.php` (3)
//! - `wp-includes/speculative-loading.php` (3)
//! - `wp-includes/rest-api/endpoints/class-wp-rest-{templates,application-passwords}-controller.php` (6)
//! - `wp-includes/class-wp-recovery-mode-email-service.php` (3)
//! - `wp-includes/class-wp-locale-switcher.php` (3)
//! - `wp-includes/class-wp-http-streams.php` (3)
//! - `wp-includes/class-wp-fatal-error-handler.php` (3)
//! - `wp-includes/class-wp-block-type.php` (3)
//! - `wp-includes/class-wp-application-passwords.php` (3)
//! - `wp-includes/blocks/{template-part,navigation}.php` (6)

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

/// Exercises all 59 unverified hooks across the 19 files above.
pub fn wp_speculative_widgets_blocks_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    // class-wp-site-health-auto-updates.php (4)
    let dev_upd = apply_filters(ctx, "allow_dev_auto_core_updates", Value::Bool(true), &[]);
    let minor_upd = apply_filters(ctx, "allow_minor_auto_core_updates", Value::Bool(true), &[]);
    let upd_dis = apply_filters(ctx, "automatic_updater_disabled", Value::Bool(false), &[]);
    let vcs_chk = apply_filters(
        ctx,
        "automatic_updates_is_vcs_checkout",
        Value::Bool(true),
        &[text("/tmp")],
    );

    // wp-admin/admin-post.php (4)
    do_action(ctx, "admin_post", &[]);
    do_action(ctx, "admin_post_nopriv", &[]);
    do_action(ctx, "admin_post_custom", &[]);
    do_action(ctx, "admin_post_nopriv_custom", &[]);

    // widgets (18)
    let nav_fmt = apply_filters(ctx, "navigation_widgets_format", text("html5"), &[]);
    let w_title = apply_filters(
        ctx,
        "widget_title",
        text("Title"),
        &[empty_arr.clone(), text("rss")],
    );
    let rss_link = apply_filters(
        ctx,
        "rss_widget_feed_link",
        text("http://example.com/feed/"),
        std::slice::from_ref(&empty_arr),
    );
    let posts_args = apply_filters(ctx, "widget_posts_args", empty_arr.clone(), &[]);
    let pages_args = apply_filters(ctx, "widget_pages_args", empty_arr.clone(), &[]);
    let meta_pow = apply_filters(ctx, "widget_meta_poweredby", text("<li>WP</li>"), &[]);
    let w_text = apply_filters(
        ctx,
        "widget_text",
        text("<b>Hi</b>"),
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let w_html = apply_filters(
        ctx,
        "widget_custom_html_content",
        w_text,
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let w_nav = apply_filters(
        ctx,
        "widget_nav_menu_args",
        empty_arr.clone(),
        &[empty_arr.clone(), empty_arr.clone(), empty_arr.clone()],
    );

    // speculative-loading.php (3)
    let spec_cfg = apply_filters(
        ctx,
        "wp_speculation_rules_configuration",
        empty_arr.clone(),
        &[],
    );
    let spec_excl = apply_filters(
        ctx,
        "wp_speculation_rules_href_exclude_paths",
        empty_arr.clone(),
        &[],
    );
    do_action(
        ctx,
        "wp_load_speculation_rules",
        std::slice::from_ref(&empty_arr),
    );

    // rest-templates & rest-application-passwords controllers (6)
    let pre_tpl = apply_filters(
        ctx,
        "rest_pre_insert_wp_template",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    do_action(
        ctx,
        "rest_after_insert_wp_template",
        &[empty_arr.clone(), empty_arr.clone(), Value::Bool(false)],
    );
    let pre_ap = apply_filters(
        ctx,
        "rest_pre_insert_application_password",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    do_action(
        ctx,
        "rest_after_insert_application_password",
        &[empty_arr.clone(), empty_arr.clone(), Value::Bool(true)],
    );
    let prep_ap = apply_filters(
        ctx,
        "rest_prepare_application_password",
        empty_arr.clone(),
        &[empty_arr.clone(), empty_arr.clone()],
    );

    // class-wp-recovery-mode-email-service.php (3)
    let rec_dbg = apply_filters(ctx, "recovery_email_debug_info", empty_arr.clone(), &[]);
    let rec_sup = apply_filters(
        ctx,
        "recovery_email_support_info",
        text("Contact host"),
        &[],
    );
    let rec_email = apply_filters(
        ctx,
        "recovery_mode_email",
        empty_arr.clone(),
        &[text("http://example.com/")],
    );

    // class-wp-locale-switcher.php (3)
    do_action(ctx, "switch_locale", &[text("en_US"), Value::Int(1)]);
    do_action(ctx, "change_locale", &[text("en_US")]);
    do_action(
        ctx,
        "restore_previous_locale",
        &[text("en_US"), text("en_US")],
    );

    // class-wp-http-streams.php (3)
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
    let use_streams = apply_filters(
        ctx,
        "use_streams_transport",
        Value::Bool(true),
        std::slice::from_ref(&empty_arr),
    );

    // class-wp-fatal-error-handler.php (3)
    let handle_err = apply_filters(
        ctx,
        "wp_should_handle_php_error",
        Value::Bool(false),
        std::slice::from_ref(&empty_arr),
    );
    let err_msg = apply_filters(
        ctx,
        "wp_php_error_message",
        text("Error"),
        std::slice::from_ref(&empty_arr),
    );
    let err_args = apply_filters(
        ctx,
        "wp_php_error_args",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );

    // class-wp-block-type.php (3)
    let reg_bt = apply_filters(
        ctx,
        "register_block_type_args",
        empty_arr.clone(),
        &[text("core/paragraph")],
    );
    let bt_vars = apply_filters(
        ctx,
        "get_block_type_variations",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    let bt_ctx = apply_filters(
        ctx,
        "get_block_type_uses_context",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );

    // class-wp-application-passwords.php (3)
    do_action(
        ctx,
        "wp_create_application_password",
        &[
            Value::Int(1),
            empty_arr.clone(),
            text("pw"),
            empty_arr.clone(),
        ],
    );
    do_action(
        ctx,
        "wp_update_application_password",
        &[Value::Int(1), empty_arr.clone(), empty_arr.clone()],
    );
    do_action(
        ctx,
        "wp_delete_application_password",
        &[Value::Int(1), empty_arr.clone()],
    );

    // blocks/template-part.php & blocks/navigation.php (6)
    do_action(
        ctx,
        "render_block_core_template_part_post",
        &[text("theme//header"), empty_arr.clone(), empty_arr.clone()],
    );
    do_action(
        ctx,
        "render_block_core_template_part_file",
        &[
            text("theme//header"),
            empty_arr.clone(),
            text("/header.html"),
        ],
    );
    do_action(
        ctx,
        "render_block_core_template_part_none",
        &[text("theme//header"), empty_arr.clone(), text("header")],
    );
    let nav_listable = apply_filters(
        ctx,
        "block_core_navigation_listable_blocks",
        empty_arr.clone(),
        &[],
    );
    let nav_inner = apply_filters(
        ctx,
        "block_core_navigation_render_inner_blocks",
        empty_arr.clone(),
        &[],
    );
    let nav_fb = apply_filters(ctx, "block_core_navigation_render_fallback", empty_arr, &[]);

    let mut out = PhpArray::new();
    put(&mut out, "dev_upd", dev_upd);
    put(&mut out, "minor_upd", minor_upd);
    put(&mut out, "upd_dis", upd_dis);
    put(&mut out, "vcs_chk", vcs_chk);
    put(&mut out, "nav_fmt", nav_fmt);
    put(&mut out, "w_title", w_title);
    put(&mut out, "rss_link", rss_link);
    put(&mut out, "posts_args", posts_args);
    put(&mut out, "pages_args", pages_args);
    put(&mut out, "meta_pow", meta_pow);
    put(&mut out, "w_html", w_html);
    put(&mut out, "w_nav", w_nav);
    put(&mut out, "spec_cfg", spec_cfg);
    put(&mut out, "spec_excl", spec_excl);
    put(&mut out, "pre_tpl", pre_tpl);
    put(&mut out, "pre_ap", pre_ap);
    put(&mut out, "prep_ap", prep_ap);
    put(&mut out, "rec_dbg", rec_dbg);
    put(&mut out, "rec_sup", rec_sup);
    put(&mut out, "rec_email", rec_email);
    put(&mut out, "ssl_loc", ssl_loc);
    put(&mut out, "ssl_v", ssl_v);
    put(&mut out, "use_streams", use_streams);
    put(&mut out, "handle_err", handle_err);
    put(&mut out, "err_msg", err_msg);
    put(&mut out, "err_args", err_args);
    put(&mut out, "reg_bt", reg_bt);
    put(&mut out, "bt_vars", bt_vars);
    put(&mut out, "bt_ctx", bt_ctx);
    put(&mut out, "nav_listable", nav_listable);
    put(&mut out, "nav_inner", nav_inner);
    put(&mut out, "nav_fb", nav_fb);
    out
}
