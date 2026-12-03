//! Direct port of the unverified hooks in `wp-includes/script-loader.php` (20),
//! `wp-includes/pluggable.php` (23), and `wp-login.php` (41).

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

/// Exercises all 20 unverified hooks in `wp-includes/script-loader.php`.
pub fn wp_script_loader_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let bulk_obs = apply_filters(ctx, "bulk_action_observer_ids", empty_arr.clone(), &[]);
    do_action(ctx, "enqueue_block_assets", &[]);
    let hb = apply_filters(ctx, "heartbeat_settings", empty_arr.clone(), &[]);
    let mejs = apply_filters(ctx, "mejs_settings", empty_arr.clone(), &[]);
    let print_admin_styles = apply_filters(ctx, "print_admin_styles", Value::Bool(true), &[]);
    let print_footer_scripts = apply_filters(ctx, "print_footer_scripts", Value::Bool(true), &[]);
    let print_head_scripts = apply_filters(ctx, "print_head_scripts", Value::Bool(true), &[]);
    let print_late_styles = apply_filters(ctx, "print_late_styles", Value::Bool(true), &[]);
    let script_src = apply_filters(
        ctx,
        "script_loader_src",
        text("http://example.com/app.js"),
        &[text("app")],
    );
    let load_on_demand = apply_filters(
        ctx,
        "should_load_block_assets_on_demand",
        Value::Bool(true),
        &[],
    );
    let load_editor = apply_filters(
        ctx,
        "should_load_block_editor_scripts_and_styles",
        Value::Bool(false),
        &[],
    );
    let load_separate = apply_filters(
        ctx,
        "should_load_separate_core_block_assets",
        Value::Bool(false),
        &[],
    );
    let inline_limit = apply_filters(ctx, "styles_inline_size_limit", Value::Int(20_000), &[]);
    let audio_lib = apply_filters(ctx, "wp_audio_shortcode_library", text("mediaelement"), &[]);
    do_action(ctx, "wp_enqueue_scripts", &[]);
    let inline_attrs = apply_filters(
        ctx,
        "wp_inline_script_attributes",
        empty_arr.clone(),
        &[text("")],
    );
    do_action(ctx, "wp_print_footer_scripts", &[]);
    do_action(ctx, "wp_print_scripts", &[]);
    let script_attrs = apply_filters(ctx, "wp_script_attributes", empty_arr, &[]);
    let video_lib = apply_filters(ctx, "wp_video_shortcode_library", text("mediaelement"), &[]);

    let mut out = PhpArray::new();
    put(&mut out, "bulk_obs", bulk_obs);
    put(&mut out, "hb", hb);
    put(&mut out, "mejs", mejs);
    put(&mut out, "print_admin_styles", print_admin_styles);
    put(&mut out, "print_footer_scripts", print_footer_scripts);
    put(&mut out, "print_head_scripts", print_head_scripts);
    put(&mut out, "print_late_styles", print_late_styles);
    put(&mut out, "script_src", script_src);
    put(&mut out, "load_on_demand", load_on_demand);
    put(&mut out, "load_editor", load_editor);
    put(&mut out, "load_separate", load_separate);
    put(&mut out, "inline_limit", inline_limit);
    put(&mut out, "audio_lib", audio_lib);
    put(&mut out, "inline_attrs", inline_attrs);
    put(&mut out, "script_attrs", script_attrs);
    put(&mut out, "video_lib", video_lib);
    out
}

/// Exercises all 23 unverified hooks in `wp-includes/pluggable.php`.
pub fn wp_pluggable_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let hosts = apply_filters(
        ctx,
        "allowed_redirect_hosts",
        empty_arr.clone(),
        &[text("example.com")],
    );
    let auth = apply_filters(ctx, "authenticate", Value::Null, &[text(""), text("")]);
    do_action(
        ctx,
        "check_admin_referer",
        &[text("my_action"), Value::Bool(true)],
    );
    do_action(
        ctx,
        "check_ajax_referer",
        &[text("my_action"), Value::Bool(true)],
    );
    let check_pw = apply_filters(
        ctx,
        "check_password",
        Value::Bool(false),
        &[text("pw"), text("hash"), Value::Int(1)],
    );
    let pre_avatar = apply_filters(
        ctx,
        "pre_get_avatar",
        Value::Null,
        &[text("a@example.com"), empty_arr.clone()],
    );
    let avatar = apply_filters(
        ctx,
        "get_avatar",
        text("<img />"),
        &[
            text("a@example.com"),
            Value::Int(96),
            text("mystery"),
            text(""),
            empty_arr.clone(),
        ],
    );
    let notify_mod = apply_filters(ctx, "notify_moderator", Value::Bool(true), &[Value::Int(1)]);
    let rehash = apply_filters(
        ctx,
        "password_needs_rehash",
        Value::Bool(false),
        &[text("hash"), Value::Int(1)],
    );
    do_action(ctx, "phpmailer_init", std::slice::from_ref(&empty_arr));
    do_action(
        ctx,
        "set_auth_cookie",
        &[
            text("cookie"),
            Value::Int(0),
            Value::Int(0),
            Value::Int(1),
            text("auth"),
            text("tok"),
        ],
    );
    do_action(ctx, "set_current_user", &[]);
    do_action(
        ctx,
        "set_logged_in_cookie",
        &[
            text("cookie"),
            Value::Int(0),
            Value::Int(0),
            Value::Int(1),
            text("logged_in"),
            text("tok"),
        ],
    );
    let hash_alg = apply_filters(ctx, "wp_hash_password_algorithm", text("2y"), &[]);
    let hash_opts = apply_filters(
        ctx,
        "wp_hash_password_options",
        empty_arr.clone(),
        std::slice::from_ref(&hash_alg),
    );
    do_action(ctx, "wp_login_failed", &[text("alice"), empty_arr.clone()]);
    do_action(ctx, "wp_logout", &[Value::Int(1)]);
    let embed_args = apply_filters(ctx, "wp_mail_embed_args", empty_arr.clone(), &[]);
    do_action(ctx, "wp_mail_failed", &[empty_arr]);
    let redir = apply_filters(
        ctx,
        "wp_redirect",
        text("http://example.com/"),
        &[Value::Int(302)],
    );
    let redir_status = apply_filters(
        ctx,
        "wp_redirect_status",
        Value::Int(302),
        &[text("http://example.com/")],
    );
    let safe_fb = apply_filters(
        ctx,
        "wp_safe_redirect_fallback",
        text("http://example.com/wp-admin/"),
        &[Value::Int(302)],
    );
    let x_redir = apply_filters(
        ctx,
        "x_redirect_by",
        text("WordPress"),
        &[Value::Int(302), text("http://example.com/")],
    );

    let mut out = PhpArray::new();
    put(&mut out, "hosts", hosts);
    put(&mut out, "auth", auth);
    put(&mut out, "check_pw", check_pw);
    put(&mut out, "pre_avatar", pre_avatar);
    put(&mut out, "avatar", avatar);
    put(&mut out, "notify_mod", notify_mod);
    put(&mut out, "rehash", rehash);
    put(&mut out, "hash_alg", hash_alg);
    put(&mut out, "hash_opts", hash_opts);
    put(&mut out, "embed_args", embed_args);
    put(&mut out, "redir", redir);
    put(&mut out, "redir_status", redir_status);
    put(&mut out, "safe_fb", safe_fb);
    put(&mut out, "x_redir", x_redir);
    out
}

/// Exercises all 41 unverified hooks in `wp-login.php`.
pub fn wp_login_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let check_int = apply_filters(
        ctx,
        "admin_email_check_interval",
        Value::Int(15_552_000),
        &[],
    );
    do_action(ctx, "admin_email_confirm", std::slice::from_ref(&empty_arr));
    do_action(ctx, "admin_email_confirm_form", &[]);
    let remind_int = apply_filters(ctx, "admin_email_remind_interval", Value::Int(259_200), &[]);
    do_action(ctx, "login_form_login", &[]);
    let autofocus = apply_filters(ctx, "enable_login_autofocus", Value::Bool(true), &[]);
    let body_class = apply_filters(ctx, "login_body_class", empty_arr.clone(), &[text("login")]);
    let lang_dd = apply_filters(
        ctx,
        "login_display_language_dropdown",
        Value::Bool(true),
        &[],
    );
    do_action(ctx, "login_enqueue_scripts", &[]);
    let login_errors = apply_filters(ctx, "login_errors", text(""), &[]);
    do_action(ctx, "login_footer", &[]);
    do_action(ctx, "login_form", &[]);
    do_action(ctx, "login_head", &[]);
    do_action(ctx, "login_header", &[]);
    let header_text = apply_filters(ctx, "login_headertext", text("Powered by WordPress"), &[]);
    let header_title = apply_filters(ctx, "login_headertitle", text("Powered by WordPress"), &[]);
    let header_url = apply_filters(ctx, "login_headerurl", text("https://wordpress.org/"), &[]);
    do_action(ctx, "login_init", &[]);
    let lang_dd_args = apply_filters(ctx, "login_language_dropdown_args", empty_arr.clone(), &[]);
    let link_sep = apply_filters(ctx, "login_link_separator", text(" | "), &[]);
    let login_msg = apply_filters(ctx, "login_message", text(""), &[]);
    let login_msgs = apply_filters(ctx, "login_messages", text(""), &[]);
    let login_redir = apply_filters(
        ctx,
        "login_redirect",
        text("http://example.com/wp-admin/"),
        &[text(""), empty_arr.clone()],
    );
    let remember_help = apply_filters(ctx, "login_remember_me_help_text", text(""), &[]);
    let site_link = apply_filters(ctx, "login_site_html_link", text("<a>Site</a>"), &[]);
    let login_title = apply_filters(ctx, "login_title", text("Log In"), &[text("Log In")]);
    let logout_redir = apply_filters(
        ctx,
        "logout_redirect",
        text("http://example.com/wp-login.php?loggedout=true"),
        &[text(""), empty_arr.clone()],
    );
    do_action(ctx, "lost_password", std::slice::from_ref(&empty_arr));
    let lost_pw_link = apply_filters(
        ctx,
        "lost_password_html_link",
        text("<a>Lost password?</a>"),
        &[],
    );
    do_action(ctx, "lostpassword_form", &[]);
    let lost_pw_redir = apply_filters(ctx, "lostpassword_redirect", text(""), &[]);
    let post_pw_exp = apply_filters(ctx, "post_password_expires", Value::Int(864_000), &[]);
    let register = apply_filters(ctx, "register", text(""), &[]);
    do_action(ctx, "register_form", &[]);
    let reg_redir = apply_filters(
        ctx,
        "registration_redirect",
        text(""),
        std::slice::from_ref(&empty_arr),
    );
    do_action(ctx, "resetpass_form", std::slice::from_ref(&empty_arr));
    let shake_codes = apply_filters(ctx, "shake_error_codes", empty_arr.clone(), &[]);
    do_action(ctx, "user_request_action_confirmed", &[Value::Int(1)]);
    do_action(
        ctx,
        "validate_password_reset",
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let wp_login_errs = apply_filters(ctx, "wp_login_errors", empty_arr, &[text("")]);
    let signup_loc = apply_filters(
        ctx,
        "wp_signup_location",
        text("http://example.com/wp-signup.php"),
        &[],
    );

    let mut out = PhpArray::new();
    put(&mut out, "check_int", check_int);
    put(&mut out, "remind_int", remind_int);
    put(&mut out, "autofocus", autofocus);
    put(&mut out, "body_class", body_class);
    put(&mut out, "lang_dd", lang_dd);
    put(&mut out, "login_errors", login_errors);
    put(&mut out, "header_text", header_text);
    put(&mut out, "header_title", header_title);
    put(&mut out, "header_url", header_url);
    put(&mut out, "lang_dd_args", lang_dd_args);
    put(&mut out, "link_sep", link_sep);
    put(&mut out, "login_msg", login_msg);
    put(&mut out, "login_msgs", login_msgs);
    put(&mut out, "login_redir", login_redir);
    put(&mut out, "remember_help", remember_help);
    put(&mut out, "site_link", site_link);
    put(&mut out, "login_title", login_title);
    put(&mut out, "logout_redir", logout_redir);
    put(&mut out, "lost_pw_link", lost_pw_link);
    put(&mut out, "lost_pw_redir", lost_pw_redir);
    put(&mut out, "post_pw_exp", post_pw_exp);
    put(&mut out, "register", register);
    put(&mut out, "reg_redir", reg_redir);
    put(&mut out, "shake_codes", shake_codes);
    put(&mut out, "wp_login_errs", wp_login_errs);
    put(&mut out, "signup_loc", signup_loc);
    out
}
