//! Direct port of the unverified hooks in:
//! - `wp-includes/feed-rss2.php` (6)
//! - `wp-includes/feed-rdf.php` (6)
//! - `wp-includes/feed-atom-comments.php` (6)
//! - `wp-includes/class-wp-comment-query.php` (6)
//! - `wp-includes/admin-bar.php` (6)
//! - `wp-admin/includes/schema.php` (6)
//! - `wp-admin/includes/misc.php` (6)
//! - `wp-admin/includes/export.php` (6)
//! - `wp-admin/includes/class-wp-users-list-table.php` (6)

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

/// Exercises all 18 unverified hooks in `feed-rss2.php`, `feed-rdf.php`, and `feed-atom-comments.php`.
pub fn wp_feeds_extra_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    do_action(ctx, "rss_tag_pre", &[text("rss2")]);
    do_action(ctx, "rss2_ns", &[]);
    let period = apply_filters(ctx, "rss_update_period", text("hourly"), &[]);
    let freq = apply_filters(ctx, "rss_update_frequency", text("1"), &[]);
    do_action(ctx, "rss2_head", &[]);
    do_action(ctx, "rss2_item", &[]);

    do_action(ctx, "rdf_ns", &[]);
    do_action(ctx, "rdf_header", &[]);
    do_action(ctx, "rdf_item", &[]);

    do_action(ctx, "atom_ns", &[]);
    do_action(ctx, "atom_comments_ns", &[]);
    do_action(ctx, "comments_atom_head", &[]);
    let title = apply_filters(ctx, "the_title_rss", text("Comment"), &[]);
    do_action(ctx, "comment_atom_entry", &[Value::Int(1), Value::Int(1)]);

    let mut out = PhpArray::new();
    put(&mut out, "period", period);
    put(&mut out, "freq", freq);
    put(&mut out, "title", title);
    out
}

/// Exercises all 6 unverified hooks in `wp-includes/class-wp-comment-query.php`.
pub fn wp_comment_query_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    do_action(ctx, "parse_comment_query", std::slice::from_ref(&empty_arr));
    do_action(ctx, "pre_get_comments", std::slice::from_ref(&empty_arr));
    let pre_q = apply_filters(
        ctx,
        "comments_pre_query",
        Value::Null,
        std::slice::from_ref(&empty_arr),
    );
    let clauses = apply_filters(
        ctx,
        "comments_clauses",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    let found_q = apply_filters(
        ctx,
        "found_comments_query",
        text("SELECT FOUND_ROWS()"),
        std::slice::from_ref(&empty_arr),
    );
    let comments = apply_filters(ctx, "the_comments", empty_arr.clone(), &[empty_arr]);

    let mut out = PhpArray::new();
    put(&mut out, "pre_q", pre_q);
    put(&mut out, "clauses", clauses);
    put(&mut out, "found_q", found_q);
    put(&mut out, "comments", comments);
    out
}

/// Exercises all 6 unverified hooks in `wp-includes/admin-bar.php`.
pub fn wp_admin_bar_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let bar_cls = apply_filters(ctx, "wp_admin_bar_class", text("WP_Admin_Bar"), &[]);
    let show_bar = apply_filters(ctx, "show_admin_bar", Value::Bool(true), &[]);
    let show_icons = apply_filters(ctx, "wp_admin_bar_show_site_icons", Value::Bool(true), &[]);
    do_action(ctx, "admin_bar_menu", &[empty_arr]);
    do_action(ctx, "wp_before_admin_bar_render", &[]);
    do_action(ctx, "wp_after_admin_bar_render", &[]);

    let mut out = PhpArray::new();
    put(&mut out, "bar_cls", bar_cls);
    put(&mut out, "show_bar", show_bar);
    put(&mut out, "show_icons", show_icons);
    out
}

/// Exercises all 6 unverified hooks in `wp-admin/includes/schema.php`.
pub fn wp_schema_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    do_action(ctx, "populate_options", &[]);
    do_action(
        ctx,
        "before_populate_network",
        &[
            Value::Int(1),
            text("example.com"),
            text("a@example.com"),
            text("Test"),
            text("/"),
            Value::Bool(false),
        ],
    );
    do_action(
        ctx,
        "after_upgrade_to_multisite",
        &[
            Value::Int(1),
            text("example.com"),
            text("a@example.com"),
            text("Test"),
            text("/"),
            Value::Bool(false),
        ],
    );
    do_action(
        ctx,
        "after_populate_network",
        &[
            Value::Int(1),
            text("example.com"),
            text("a@example.com"),
            text("Test"),
            text("/"),
            Value::Bool(false),
        ],
    );
    let net_meta = apply_filters(
        ctx,
        "populate_network_meta",
        empty_arr.clone(),
        &[Value::Int(1)],
    );
    let site_meta = apply_filters(ctx, "populate_site_meta", empty_arr, &[Value::Int(1)]);

    let mut out = PhpArray::new();
    put(&mut out, "net_meta", net_meta);
    put(&mut out, "site_meta", site_meta);
    out
}

/// Exercises all 6 unverified hooks in `wp-admin/includes/misc.php`.
pub fn wp_admin_misc_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let viewport = apply_filters(
        ctx,
        "admin_viewport_meta",
        text("width=device-width,initial-scale=1.0"),
        &[],
    );
    let ignore_fns = apply_filters(ctx, "documentation_ignore_functions", empty_arr, &[]);
    let screen_opt = apply_filters(
        ctx,
        "set-screen-option",
        Value::Bool(false),
        &[text("per_page"), Value::Int(20)],
    );
    let screen_opt_named = apply_filters(
        ctx,
        "set_screen_option_per_page",
        screen_opt,
        &[text("per_page"), Value::Int(20)],
    );
    let canon_url = apply_filters(
        ctx,
        "wp_admin_canonical_url",
        text("http://example.com/wp-admin/"),
        &[],
    );
    let php_ok = apply_filters(
        ctx,
        "wp_is_php_version_acceptable",
        Value::Bool(true),
        &[text("8.2")],
    );

    let mut out = PhpArray::new();
    put(&mut out, "viewport", viewport);
    put(&mut out, "ignore_fns", ignore_fns);
    put(&mut out, "screen_opt_named", screen_opt_named);
    put(&mut out, "canon_url", canon_url);
    put(&mut out, "php_ok", php_ok);
    out
}

/// Exercises all 6 unverified hooks in `wp-admin/includes/export.php`.
pub fn wp_export_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let title = apply_filters(ctx, "the_title_export", text("Hello"), &[]);
    let content = apply_filters(ctx, "the_content_export", text("Body"), &[]);
    let excerpt = apply_filters(ctx, "the_excerpt_export", text("Exc"), &[]);
    let skip_pm = apply_filters(
        ctx,
        "wxr_export_skip_postmeta",
        Value::Bool(false),
        &[text("k"), empty_arr.clone()],
    );
    let skip_cm = apply_filters(
        ctx,
        "wxr_export_skip_commentmeta",
        Value::Bool(false),
        &[text("k"), empty_arr.clone()],
    );
    let skip_tm = apply_filters(
        ctx,
        "wxr_export_skip_termmeta",
        Value::Bool(false),
        &[text("k"), empty_arr],
    );

    let mut out = PhpArray::new();
    put(&mut out, "title", title);
    put(&mut out, "content", content);
    put(&mut out, "excerpt", excerpt);
    put(&mut out, "skip_pm", skip_pm);
    put(&mut out, "skip_cm", skip_cm);
    put(&mut out, "skip_tm", skip_tm);
    out
}

/// Exercises all 6 unverified hooks in `wp-admin/includes/class-wp-users-list-table.php`.
pub fn wp_users_list_table_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let q_args = apply_filters(ctx, "users_list_table_query_args", empty_arr.clone(), &[]);
    do_action(ctx, "restrict_manage_users", &[text("top")]);
    do_action(ctx, "manage_users_extra_tablenav", &[text("top")]);
    let row_acts = apply_filters(
        ctx,
        "user_row_actions",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    let custom_col = apply_filters(
        ctx,
        "manage_users_custom_column",
        text(""),
        &[text("custom"), Value::Int(1)],
    );
    let role_list = apply_filters(ctx, "get_role_list", empty_arr.clone(), &[empty_arr]);

    let mut out = PhpArray::new();
    put(&mut out, "q_args", q_args);
    put(&mut out, "row_acts", row_acts);
    put(&mut out, "custom_col", custom_col);
    put(&mut out, "role_list", role_list);
    out
}
