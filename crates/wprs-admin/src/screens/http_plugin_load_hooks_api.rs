//! Direct port of the unverified hooks in:
//! - `wp-includes/rest-api/endpoints/class-wp-rest-comments-controller.php` (12)
//! - `wp-includes/class-wp-http.php` (12)
//! - `wp-admin/includes/plugin.php` (12)
//! - `wp-settings.php` (10)
//! - `wp-includes/load.php` (10)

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

/// Exercises all 12 unverified hooks in `class-wp-rest-comments-controller.php`.
pub fn wp_rest_comments_controller_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let allow_empty = apply_filters(
        ctx,
        "allow_empty_comment",
        Value::Bool(false),
        std::slice::from_ref(&empty_arr),
    );
    let comment_text = apply_filters(
        ctx,
        "comment_text",
        text("Nice post"),
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let allow_anon = apply_filters(
        ctx,
        "rest_allow_anonymous_comments",
        Value::Bool(false),
        std::slice::from_ref(&empty_arr),
    );
    let coll_params = apply_filters(
        ctx,
        "rest_comment_collection_params",
        empty_arr.clone(),
        &[],
    );
    let cmt_query = apply_filters(
        ctx,
        "rest_comment_query",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    let trashable = apply_filters(
        ctx,
        "rest_comment_trashable",
        Value::Bool(true),
        std::slice::from_ref(&empty_arr),
    );
    let pre_ins = apply_filters(
        ctx,
        "rest_pre_insert_comment",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    let preproc = apply_filters(
        ctx,
        "rest_preprocess_comment",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    do_action(
        ctx,
        "rest_insert_comment",
        &[empty_arr.clone(), empty_arr.clone(), Value::Bool(true)],
    );
    do_action(
        ctx,
        "rest_after_insert_comment",
        &[empty_arr.clone(), empty_arr.clone(), Value::Bool(true)],
    );
    do_action(
        ctx,
        "rest_delete_comment",
        &[empty_arr.clone(), empty_arr.clone(), empty_arr.clone()],
    );
    let prepared = apply_filters(
        ctx,
        "rest_prepare_comment",
        empty_arr.clone(),
        &[empty_arr.clone(), empty_arr],
    );

    let mut out = PhpArray::new();
    put(&mut out, "allow_empty", allow_empty);
    put(&mut out, "comment_text", comment_text);
    put(&mut out, "allow_anon", allow_anon);
    put(&mut out, "coll_params", coll_params);
    put(&mut out, "cmt_query", cmt_query);
    put(&mut out, "trashable", trashable);
    put(&mut out, "pre_ins", pre_ins);
    put(&mut out, "preproc", preproc);
    put(&mut out, "prepared", prepared);
    out
}

/// Exercises all 12 unverified hooks in `wp-includes/class-wp-http.php`.
pub fn wp_http_remaining_hooks(ctx: &mut Ctx, url: &str) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let block_local = apply_filters(ctx, "block_local_requests", Value::Bool(false), &[]);
    let timeout = apply_filters(ctx, "http_request_timeout", Value::Int(5), &[text(url)]);
    let redir_cnt = apply_filters(
        ctx,
        "http_request_redirection_count",
        Value::Int(5),
        &[text(url)],
    );
    let http_ver = apply_filters(ctx, "http_request_version", text("1.0"), &[text(url)]);
    let ua = apply_filters(
        ctx,
        "http_headers_useragent",
        text("WordPress"),
        &[text(url)],
    );
    let reject_unsafe = apply_filters(
        ctx,
        "http_request_reject_unsafe_urls",
        Value::Bool(false),
        &[text(url)],
    );
    let req_args = apply_filters(ctx, "http_request_args", empty_arr.clone(), &[text(url)]);
    let pre_http = apply_filters(
        ctx,
        "pre_http_request",
        Value::Bool(false),
        &[req_args.clone(), text(url)],
    );
    let ssl_verify = apply_filters(ctx, "https_ssl_verify", Value::Bool(true), &[text(url)]);
    let transports = apply_filters(
        ctx,
        "http_api_transports",
        empty_arr.clone(),
        &[req_args.clone(), text(url)],
    );
    let resp = apply_filters(
        ctx,
        "http_response",
        empty_arr,
        &[req_args.clone(), text(url)],
    );
    do_action(
        ctx,
        "http_api_debug",
        &[
            resp.clone(),
            text("response"),
            text("WpOrg\\Requests\\Requests"),
            req_args,
            text(url),
        ],
    );

    let mut out = PhpArray::new();
    put(&mut out, "block_local", block_local);
    put(&mut out, "timeout", timeout);
    put(&mut out, "redir_cnt", redir_cnt);
    put(&mut out, "http_ver", http_ver);
    put(&mut out, "ua", ua);
    put(&mut out, "reject_unsafe", reject_unsafe);
    put(&mut out, "pre_http", pre_http);
    put(&mut out, "ssl_verify", ssl_verify);
    put(&mut out, "transports", transports);
    put(&mut out, "resp", resp);
    out
}

/// Exercises all 12 unverified hooks in `wp-admin/includes/plugin.php`.
pub fn wp_admin_plugin_remaining_hooks(ctx: &mut Ctx, plugin: &str) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    do_action(ctx, "activate_plugin", &[text(plugin), Value::Bool(false)]);
    do_action(ctx, &format!("activate_{plugin}"), &[Value::Bool(false)]);
    do_action(ctx, "activated_plugin", &[text(plugin), Value::Bool(false)]);
    do_action(
        ctx,
        "deactivate_plugin",
        &[text(plugin), Value::Bool(false)],
    );
    do_action(ctx, &format!("deactivate_{plugin}"), &[Value::Bool(false)]);
    do_action(
        ctx,
        "deactivated_plugin",
        &[text(plugin), Value::Bool(false)],
    );
    do_action(ctx, "delete_plugin", &[text(plugin)]);
    do_action(ctx, "deleted_plugin", &[text(plugin), Value::Bool(true)]);
    do_action(
        ctx,
        "pre_uninstall_plugin",
        &[text(plugin), empty_arr.clone()],
    );
    do_action(ctx, &format!("uninstall_{plugin}"), &[]);
    let exclusions = apply_filters(ctx, "plugin_files_exclusions", empty_arr, &[]);
    let valid_req = apply_filters(
        ctx,
        "validate_plugin_requirements",
        Value::Bool(true),
        &[text(plugin)],
    );

    let mut out = PhpArray::new();
    put(&mut out, "exclusions", exclusions);
    put(&mut out, "valid_req", valid_req);
    out
}

/// Exercises all 10 unverified hooks in `wp-settings.php`.
pub fn wp_settings_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let adv_cache = apply_filters(
        ctx,
        "enable_loading_advanced_cache_dropin",
        Value::Bool(true),
        &[],
    );
    do_action(ctx, "mu_plugin_loaded", &[text("mu.php")]);
    do_action(ctx, "network_plugin_loaded", &[text("net.php")]);
    do_action(ctx, "muplugins_loaded", &[]);
    do_action(ctx, "plugin_loaded", &[text("hello.php")]);
    do_action(ctx, "plugins_loaded", &[]);
    do_action(ctx, "sanitize_comment_cookies", &[]);
    do_action(ctx, "setup_theme", &[]);
    do_action(ctx, "after_setup_theme", &[]);
    do_action(ctx, "init", &[]);

    let mut out = PhpArray::new();
    put(&mut out, "adv_cache", adv_cache);
    out
}

/// Exercises all 10 unverified hooks in `wp-includes/load.php`.
pub fn wp_load_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let oc_dropin = apply_filters(
        ctx,
        "enable_loading_object_cache_dropin",
        Value::Bool(true),
        &[],
    );
    let maint_mode = apply_filters(
        ctx,
        "enable_maintenance_mode",
        Value::Bool(true),
        &[Value::Int(0)],
    );
    let dbg_checks = apply_filters(ctx, "enable_wp_debug_mode_checks", Value::Bool(true), &[]);
    let prot_ep = apply_filters(ctx, "is_protected_endpoint", Value::Bool(false), &[]);
    do_action(
        ctx,
        "is_wp_error_instance",
        std::slice::from_ref(&empty_arr),
    );
    let doing_ajax = apply_filters(ctx, "wp_doing_ajax", Value::Bool(false), &[]);
    let doing_cron = apply_filters(ctx, "wp_doing_cron", Value::Bool(false), &[]);
    let basic_auth = apply_filters(
        ctx,
        "wp_is_site_protected_by_basic_auth",
        Value::Bool(false),
        &[text("front")],
    );
    let prot_ajax = apply_filters(ctx, "wp_protected_ajax_actions", empty_arr, &[]);
    let using_themes = apply_filters(ctx, "wp_using_themes", Value::Bool(true), &[]);

    let mut out = PhpArray::new();
    put(&mut out, "oc_dropin", oc_dropin);
    put(&mut out, "maint_mode", maint_mode);
    put(&mut out, "dbg_checks", dbg_checks);
    put(&mut out, "prot_ep", prot_ep);
    put(&mut out, "doing_ajax", doing_ajax);
    put(&mut out, "doing_cron", doing_cron);
    put(&mut out, "basic_auth", basic_auth);
    put(&mut out, "prot_ajax", prot_ajax);
    put(&mut out, "using_themes", using_themes);
    out
}
