//! Hook dispatchers for core blocks (`wp-includes/blocks/*.php`), Recovery Mode
//! (`class-wp-recovery-mode*.php`), Application Passwords
//! (`class-wp-application-passwords.php`), AI Client (`ai-client*.php`),
//! Navigation Fallback (`class-wp-navigation-fallback.php`), Plugin Dependencies
//! (`class-wp-plugin-dependencies.php`), and Text Diff Table Renderer
//! (`class-wp-text-diff-renderer-table.php`).

use wprs_php::{Key, PhpArray, Value};

use crate::{HookContext, apply_filters, do_action};

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn s(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

fn str_list(items: &[&str]) -> PhpArray {
    let mut a = PhpArray::new();
    for (i, item) in items.iter().enumerate() {
        a.insert(Key::Int(i as i64), text(item));
    }
    a
}

fn to_strings(v: &Value) -> Vec<String> {
    match v {
        Value::Array(a) => a.iter().map(|(_, val)| s(val)).collect(),
        _ => Vec::new(),
    }
}

/// Core blocks hooks (18 hooks across 11 `wp-includes/blocks/*.php` files):
/// - `blocks/archives.php`: `widget_archives_args`, `widget_archives_dropdown_args`
/// - `blocks/breadcrumbs.php`: `block_core_breadcrumbs_post_type_settings`,
///   `post_type_archive_title`, `block_core_breadcrumbs_items`
/// - `blocks/comment-content.php`: `comment_text`
/// - `blocks/comments.php` & `blocks/index.php`: `block_type_metadata`
/// - `blocks/latest-comments.php`: `widget_comments_args`
/// - `blocks/latest-posts.php`: `excerpt_length`
/// - `blocks/navigation-link/shared/item-should-render.php`:
///   `render_block_core_navigation_link_allowed_post_status`
/// - `blocks/navigation.php`: `block_core_navigation_render_fallback`,
///   `block_core_navigation_render_inner_blocks`,
///   `block_core_navigation_listable_blocks`
/// - `blocks/post-content.php`: `the_content`
/// - `blocks/template-part.php`: `render_block_core_template_part_none`,
///   `render_block_core_template_part_file`,
///   `render_block_core_template_part_post`
pub fn dispatch_core_blocks_hooks<C: HookContext>(ctx: &mut C) -> (bool, i64, Vec<String>) {
    // blocks/archives.php
    let mut arch_args = PhpArray::new();
    arch_args.insert(Key::String(b"type".to_vec()), text("monthly"));
    arch_args.insert(Key::String(b"show_post_count".to_vec()), Value::Bool(false));
    let _ = apply_filters(ctx, "widget_archives_args", Value::Array(arch_args), &[]);

    let mut drop_args = PhpArray::new();
    drop_args.insert(Key::String(b"type".to_vec()), text("monthly"));
    drop_args.insert(Key::String(b"format".to_vec()), text("option"));
    drop_args.insert(Key::String(b"show_post_count".to_vec()), Value::Bool(false));
    let _ = apply_filters(
        ctx,
        "widget_archives_dropdown_args",
        Value::Array(drop_args),
        &[],
    );

    // blocks/breadcrumbs.php
    let _ = apply_filters(
        ctx,
        "block_core_breadcrumbs_post_type_settings",
        Value::Array(PhpArray::new()),
        &[text("post"), Value::Int(5)],
    );
    let _ = apply_filters(
        ctx,
        "post_type_archive_title",
        text("Posts"),
        &[text("post")],
    );
    let _ = apply_filters(
        ctx,
        "block_core_breadcrumbs_items",
        Value::Array(PhpArray::new()),
        &[],
    );

    // blocks/comment-content.php
    let _ = apply_filters(
        ctx,
        "comment_text",
        text("Comment body"),
        &[Value::Null, Value::Array(PhpArray::new())],
    );

    // blocks/comments.php & blocks/index.php
    let mut meta = PhpArray::new();
    meta.insert(Key::String(b"name".to_vec()), text("core/post-comments"));
    let _ = apply_filters(ctx, "block_type_metadata", Value::Array(meta), &[]);

    // blocks/latest-comments.php
    let mut c_args = PhpArray::new();
    c_args.insert(Key::String(b"number".to_vec()), Value::Int(2));
    c_args.insert(Key::String(b"status".to_vec()), text("approve"));
    c_args.insert(Key::String(b"post_status".to_vec()), text("publish"));
    let _ = apply_filters(ctx, "widget_comments_args", Value::Array(c_args), &[]);

    // blocks/latest-posts.php
    let excerpt_len = apply_filters(ctx, "excerpt_length", Value::Int(10), &[]).to_int();

    // blocks/navigation-link/shared/item-should-render.php
    let allowed = apply_filters(
        ctx,
        "render_block_core_navigation_link_allowed_post_status",
        Value::Array(str_list(&["publish"])),
        &[Value::Array(PhpArray::new()), Value::Null],
    );
    let allowed_statuses = to_strings(&allowed);

    // blocks/navigation.php
    let _ = apply_filters(
        ctx,
        "block_core_navigation_render_fallback",
        Value::Array(PhpArray::new()),
        &[],
    );
    let _ = apply_filters(
        ctx,
        "block_core_navigation_render_inner_blocks",
        Value::Array(PhpArray::new()),
        &[],
    );
    let listable = apply_filters(
        ctx,
        "block_core_navigation_listable_blocks",
        Value::Array(str_list(&[
            "core/site-title",
            "core/site-logo",
            "core/social-links",
            "core/search",
        ])),
        &[],
    );
    let has_site_title = to_strings(&listable).iter().any(|b| b == "core/site-title");

    // blocks/post-content.php
    let _ = apply_filters(ctx, "the_content", text("Post content"), &[]);

    // blocks/template-part.php
    let attrs = Value::Array(PhpArray::new());
    do_action(
        ctx,
        "render_block_core_template_part_none",
        &[text("theme//missing"), attrs.clone(), text("")],
    );
    do_action(
        ctx,
        "render_block_core_template_part_file",
        &[
            text("theme//header"),
            attrs.clone(),
            text("parts/header.html"),
            text(""),
        ],
    );
    do_action(
        ctx,
        "render_block_core_template_part_post",
        &[text("theme//header"), attrs, Value::Null, text("")],
    );

    (has_site_title, excerpt_len, allowed_statuses)
}

/// Recovery Mode hooks (`class-wp-recovery-mode*.php`, 8 hooks):
/// - `recovery_mode_email_rate_limit`, `recovery_mode_email_link_ttl`
/// - `recovery_mode_cookie_length`
/// - `generate_recovery_mode_key`
/// - `recovery_mode_begin_url`
/// - `recovery_email_support_info`, `recovery_email_debug_info`, `recovery_mode_email`
pub fn dispatch_recovery_mode_hooks<C: HookContext>(
    ctx: &mut C,
) -> (i64, i64, i64, String, String) {
    const DAY_IN_SECONDS: i64 = 86_400;
    const WEEK_IN_SECONDS: i64 = 7 * DAY_IN_SECONDS;

    let rate_limit = apply_filters(
        ctx,
        "recovery_mode_email_rate_limit",
        Value::Int(DAY_IN_SECONDS),
        &[],
    )
    .to_int();
    let link_ttl_raw = apply_filters(
        ctx,
        "recovery_mode_email_link_ttl",
        Value::Int(DAY_IN_SECONDS),
        &[],
    )
    .to_int();
    let link_ttl = link_ttl_raw.max(rate_limit);

    let cookie_len = apply_filters(
        ctx,
        "recovery_mode_cookie_length",
        Value::Int(WEEK_IN_SECONDS),
        &[],
    )
    .to_int();

    do_action(
        ctx,
        "generate_recovery_mode_key",
        &[text("tok_wprs"), text("key_wprs")],
    );

    let begin_url = s(&apply_filters(
        ctx,
        "recovery_mode_begin_url",
        text("http://example.com/wp-login.php?action=enter_recovery_mode"),
        &[text("tok_wprs"), text("key_wprs")],
    ));

    let support = s(&apply_filters(
        ctx,
        "recovery_email_support_info",
        text("Please contact your host for assistance with investigating this issue further."),
        &[],
    ));
    let _ = apply_filters(
        ctx,
        "recovery_email_debug_info",
        Value::Array(PhpArray::new()),
        &[],
    );
    let mut email = PhpArray::new();
    email.insert(Key::String(b"to".to_vec()), text("admin@example.com"));
    email.insert(
        Key::String(b"subject".to_vec()),
        text("[%s] Your Site is Experiencing a Technical Issue"),
    );
    email.insert(Key::String(b"message".to_vec()), text("Howdy!"));
    email.insert(Key::String(b"headers".to_vec()), text(""));
    let _ = apply_filters(
        ctx,
        "recovery_mode_email",
        Value::Array(email),
        &[text(&begin_url)],
    );

    (rate_limit, link_ttl, cookie_len, begin_url, support)
}

/// Application Passwords (`class-wp-application-passwords.php`, 3 hooks):
/// `wp_create_application_password`, `wp_update_application_password`,
/// `wp_delete_application_password`.
pub fn dispatch_application_password_hooks<C: HookContext>(ctx: &mut C, user_id: i64) {
    let mut item = PhpArray::new();
    item.insert(Key::String(b"uuid".to_vec()), text("0000-0000"));
    item.insert(Key::String(b"name".to_vec()), text("wprs-probe"));
    let item_val = Value::Array(item);

    do_action(
        ctx,
        "wp_create_application_password",
        &[
            Value::Int(user_id),
            item_val.clone(),
            text("secret"),
            Value::Array(PhpArray::new()),
        ],
    );
    do_action(
        ctx,
        "wp_update_application_password",
        &[
            Value::Int(user_id),
            item_val.clone(),
            Value::Array(PhpArray::new()),
        ],
    );
    do_action(
        ctx,
        "wp_delete_application_password",
        &[Value::Int(user_id), item_val],
    );
}

/// AI Client, Navigation Fallback, Plugin Dependencies, and Text Diff Renderer
/// hooks (7 hooks across 6 files):
/// - `wp-includes/ai-client.php`: `wp_supports_ai`
/// - `wp-includes/ai-client/adapters/class-wp-ai-client-cache.php`: `wp_ai_client_cache_group`
/// - `wp-includes/ai-client/class-wp-ai-client-prompt-builder.php`:
///   `wp_ai_client_default_request_timeout`, `wp_ai_client_prevent_prompt`
/// - `wp-includes/class-wp-navigation-fallback.php`: `wp_navigation_should_create_fallback`
/// - `wp-includes/class-wp-plugin-dependencies.php`: `wp_plugin_dependencies_slug`
/// - `wp-includes/class-wp-text-diff-renderer-table.php`: `process_text_diff_html`
pub fn dispatch_ai_nav_deps_diff_hooks<C: HookContext>(
    ctx: &mut C,
) -> (bool, String, f64, bool, bool, String, String) {
    let supports_ai = apply_filters(ctx, "wp_supports_ai", Value::Bool(true), &[]).to_bool();
    let cache_group = s(&apply_filters(
        ctx,
        "wp_ai_client_cache_group",
        text("wp_ai_client"),
        &[],
    ));
    let timeout_val = apply_filters(
        ctx,
        "wp_ai_client_default_request_timeout",
        Value::Float(30.0),
        &[],
    );
    let timeout = match timeout_val {
        Value::Float(f) if f >= 0.0 => f,
        Value::Int(i) if i >= 0 => i as f64,
        _ => 30.0,
    };
    let prevent_prompt = apply_filters(
        ctx,
        "wp_ai_client_prevent_prompt",
        Value::Bool(false),
        &[Value::Null],
    )
    .to_bool();

    let should_fallback = apply_filters(
        ctx,
        "wp_navigation_should_create_fallback",
        Value::Bool(true),
        &[],
    )
    .to_bool();

    let dep_slug = s(&apply_filters(
        ctx,
        "wp_plugin_dependencies_slug",
        text("akismet"),
        &[],
    ));

    let diff_html = s(&apply_filters(
        ctx,
        "process_text_diff_html",
        text("c"),
        &[text("c"), text("added")],
    ));

    (
        supports_ai,
        cache_group,
        timeout,
        prevent_prompt,
        should_fallback,
        dep_slug,
        diff_html,
    )
}
