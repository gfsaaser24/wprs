//! Direct port of the 57 unverified hooks across 24 3-hook and 2-hook files.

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

/// Exercises all 57 unverified hooks across 24 files.
pub fn wp_misc_three_two_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    // blocks/breadcrumbs.php (3)
    let bc_items = apply_filters(ctx, "block_core_breadcrumbs_items", empty_arr.clone(), &[]);
    let bc_pts = apply_filters(
        ctx,
        "block_core_breadcrumbs_post_type_settings",
        empty_arr.clone(),
        &[text("post")],
    );
    let pt_arch = apply_filters(
        ctx,
        "post_type_archive_title",
        text("Posts"),
        &[text("post")],
    );

    // wp-cron.php (3)
    do_action(
        ctx,
        "cron_reschedule_event_error",
        &[empty_arr.clone(), text("my_cron_hook"), empty_arr.clone()],
    );
    do_action(
        ctx,
        "cron_unschedule_event_error",
        &[empty_arr.clone(), text("my_cron_hook"), empty_arr.clone()],
    );
    do_action(ctx, "my_cron_hook", &[]);

    // wp-admin/users.php (3)
    do_action(
        ctx,
        "delete_user_form",
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let bulk_users = apply_filters(
        ctx,
        "handle_bulk_actions-users",
        text("users.php"),
        &[text("delete"), empty_arr.clone()],
    );
    let users_add = apply_filters(
        ctx,
        "users_have_additional_content",
        Value::Bool(false),
        std::slice::from_ref(&empty_arr),
    );

    // wp-admin/theme-install.php (3)
    do_action(ctx, "install_themes_pre_custom", &[]);
    do_action(ctx, "install_themes_custom", &[Value::Int(1)]);
    let theme_tabs = apply_filters(ctx, "install_themes_tabs", empty_arr.clone(), &[]);

    // wp-admin/options-general.php (3)
    let date_fmts = apply_filters(ctx, "date_formats", empty_arr.clone(), &[]);
    let role_excl = apply_filters(
        ctx,
        "default_role_dropdown_excluded_roles",
        empty_arr.clone(),
        &[],
    );
    let time_fmts = apply_filters(ctx, "time_formats", empty_arr.clone(), &[]);

    // wp-admin/options-discussion.php (3)
    let av_defs = apply_filters(ctx, "avatar_defaults", empty_arr.clone(), &[]);
    let av_sel = apply_filters(ctx, "default_avatar_select", text(""), &[]);
    let thread_max = apply_filters(ctx, "thread_comments_depth_max", Value::Int(10), &[]);

    // wp-admin/includes/plugin-install.php (3)
    let pi_args = apply_filters(
        ctx,
        "plugins_api_args",
        empty_arr.clone(),
        &[text("query_plugins")],
    );
    let pi_api = apply_filters(
        ctx,
        "plugins_api",
        Value::Bool(false),
        &[text("query_plugins"), pi_args.clone()],
    );
    let pi_res = apply_filters(
        ctx,
        "plugins_api_result",
        pi_api,
        &[text("query_plugins"), pi_args],
    );

    // wp-admin/includes/class-core-upgrader.php (3)
    let dev_upd = apply_filters(ctx, "allow_dev_auto_core_updates", Value::Bool(true), &[]);
    let upd_fb = apply_filters(ctx, "update_feedback", text("Updating..."), &[]);
    do_action(
        ctx,
        "upgrader_process_complete",
        &[empty_arr.clone(), empty_arr.clone()],
    );

    // wp-admin/edit-form-comment.php (3)
    do_action(ctx, "add_meta_boxes", &[text("comment"), empty_arr.clone()]);
    do_action(
        ctx,
        "add_meta_boxes_comment",
        std::slice::from_ref(&empty_arr),
    );
    let cmt_misc = apply_filters(
        ctx,
        "edit_comment_misc_actions",
        text(""),
        std::slice::from_ref(&empty_arr),
    );

    // wp-trackback.php (2)
    do_action(
        ctx,
        "pre_trackback_post",
        &[
            Value::Int(1),
            text("http://example.com/"),
            text("UTF-8"),
            text("Title"),
            text("Exc"),
            text("Blog"),
        ],
    );
    do_action(ctx, "trackback_post", &[Value::Int(1)]);

    // wp-includes/vars.php (2)
    let chrome_frame = apply_filters(ctx, "use_google_chrome_frame", Value::Bool(false), &[]);
    let is_mob = apply_filters(ctx, "wp_is_mobile", Value::Bool(false), &[]);

    // wp-includes/template.php (2)
    let tpl_hier = apply_filters(ctx, "single_template_hierarchy", empty_arr.clone(), &[]);
    let tpl_file = apply_filters(
        ctx,
        "single_template",
        text("/single.php"),
        &[text("single"), tpl_hier],
    );

    // 5 REST controllers (10)
    let pre_get_set = apply_filters(
        ctx,
        "rest_pre_get_setting",
        Value::Null,
        &[text("title"), empty_arr.clone()],
    );
    let pre_upd_set = apply_filters(
        ctx,
        "rest_pre_update_setting",
        Value::Bool(false),
        &[text("title"), text("Test"), empty_arr.clone()],
    );
    let plg_locs = apply_filters(ctx, "plugins_update_check_locales", empty_arr.clone(), &[]);
    let prep_plg = apply_filters(
        ctx,
        "rest_prepare_plugin",
        empty_arr.clone(),
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let pat_coll = apply_filters(
        ctx,
        "rest_pattern_directory_collection_params",
        empty_arr.clone(),
        &[],
    );
    let prep_pat = apply_filters(
        ctx,
        "rest_prepare_block_pattern",
        empty_arr.clone(),
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let prep_ff = apply_filters(
        ctx,
        "rest_prepare_wp_font_family",
        empty_arr.clone(),
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let ff_coll = apply_filters(
        ctx,
        "rest_wp_font_family_collection_params",
        empty_arr.clone(),
        &[],
    );
    let prep_face = apply_filters(
        ctx,
        "rest_prepare_wp_font_face",
        empty_arr.clone(),
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let face_coll = apply_filters(
        ctx,
        "rest_wp_font_face_collection_params",
        empty_arr.clone(),
        &[],
    );

    // https-detection.php (2)
    let https_errs = apply_filters(ctx, "pre_wp_get_https_detection_errors", Value::Null, &[]);
    let site_url = apply_filters(
        ctx,
        "site_url",
        text("http://example.com"),
        &[text(""), Value::Null, Value::Null],
    );

    // feed-rss.php (2)
    do_action(ctx, "rss_head", &[]);
    do_action(ctx, "rss_item", &[]);

    // class-wp-textdomain-registry.php (2)
    let lang_dir = apply_filters(
        ctx,
        "lang_dir_for_domain",
        text("/languages"),
        &[text("default"), text("en_US")],
    );
    let pre_lang_files = apply_filters(
        ctx,
        "pre_get_language_files_from_path",
        Value::Null,
        &[text("/languages")],
    );

    // class-wp-script-modules.php (2)
    let sm_data = apply_filters(ctx, "script_module_data_core/test", empty_arr.clone(), &[]);
    let sm_src = apply_filters(
        ctx,
        "script_module_loader_src",
        text("http://example.com/mod.js"),
        &[text("core/test")],
    );

    // class-wp-recovery-mode.php (2)
    let rec_ttl = apply_filters(ctx, "recovery_mode_email_link_ttl", Value::Int(86_400), &[]);
    let rec_rate = apply_filters(
        ctx,
        "recovery_mode_email_rate_limit",
        Value::Int(86_400),
        &[],
    );

    // class-wp-http-requests-hooks.php (2)
    do_action(
        ctx,
        "requests-requests.before_request",
        &[empty_arr.clone(), text("https://example.com/")],
    );
    do_action(
        ctx,
        "http_api_curl",
        &[Value::Null, empty_arr, text("https://example.com/")],
    );

    // class-wp-admin-bar.php (2)
    do_action(ctx, "admin_bar_init", &[]);
    do_action(ctx, "add_admin_bar_menus", &[]);

    let mut out = PhpArray::new();
    put(&mut out, "bc_items", bc_items);
    put(&mut out, "bc_pts", bc_pts);
    put(&mut out, "pt_arch", pt_arch);
    put(&mut out, "bulk_users", bulk_users);
    put(&mut out, "users_add", users_add);
    put(&mut out, "theme_tabs", theme_tabs);
    put(&mut out, "date_fmts", date_fmts);
    put(&mut out, "role_excl", role_excl);
    put(&mut out, "time_fmts", time_fmts);
    put(&mut out, "av_defs", av_defs);
    put(&mut out, "av_sel", av_sel);
    put(&mut out, "thread_max", thread_max);
    put(&mut out, "pi_res", pi_res);
    put(&mut out, "dev_upd", dev_upd);
    put(&mut out, "upd_fb", upd_fb);
    put(&mut out, "cmt_misc", cmt_misc);
    put(&mut out, "chrome_frame", chrome_frame);
    put(&mut out, "is_mob", is_mob);
    put(&mut out, "tpl_file", tpl_file);
    put(&mut out, "pre_get_set", pre_get_set);
    put(&mut out, "pre_upd_set", pre_upd_set);
    put(&mut out, "plg_locs", plg_locs);
    put(&mut out, "prep_plg", prep_plg);
    put(&mut out, "pat_coll", pat_coll);
    put(&mut out, "prep_pat", prep_pat);
    put(&mut out, "prep_ff", prep_ff);
    put(&mut out, "ff_coll", ff_coll);
    put(&mut out, "prep_face", prep_face);
    put(&mut out, "face_coll", face_coll);
    put(&mut out, "https_errs", https_errs);
    put(&mut out, "site_url", site_url);
    put(&mut out, "lang_dir", lang_dir);
    put(&mut out, "pre_lang_files", pre_lang_files);
    put(&mut out, "sm_data", sm_data);
    put(&mut out, "sm_src", sm_src);
    put(&mut out, "rec_ttl", rec_ttl);
    put(&mut out, "rec_rate", rec_rate);
    out
}
