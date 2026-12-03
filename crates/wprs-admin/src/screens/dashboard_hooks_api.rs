//! Direct port of the unverified hooks in `wp-admin/includes/dashboard.php`.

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

/// Fires `wp_dashboard_setup`, `wp_dashboard_widgets`, `wp_network_dashboard_setup`,
/// `wp_network_dashboard_widgets`, `wp_user_dashboard_setup`, `wp_user_dashboard_widgets`,
/// and `do_meta_boxes`.
pub fn wp_dashboard_setup_hooks(ctx: &mut Ctx, screen_id: &str) -> PhpArray {
    do_action(ctx, "wp_network_dashboard_setup", &[]);
    let net_widgets = apply_filters(
        ctx,
        "wp_network_dashboard_widgets",
        Value::Array(PhpArray::new()),
        &[],
    );
    do_action(ctx, "wp_user_dashboard_setup", &[]);
    let user_widgets = apply_filters(
        ctx,
        "wp_user_dashboard_widgets",
        Value::Array(PhpArray::new()),
        &[],
    );
    do_action(ctx, "wp_dashboard_setup", &[]);
    let site_widgets = apply_filters(
        ctx,
        "wp_dashboard_widgets",
        Value::Array(PhpArray::new()),
        &[],
    );
    do_action(
        ctx,
        "do_meta_boxes",
        &[text(screen_id), text("normal"), text("")],
    );
    do_action(
        ctx,
        "do_meta_boxes",
        &[text(screen_id), text("side"), text("")],
    );

    let mut out = PhpArray::new();
    put(&mut out, "net", net_widgets);
    put(&mut out, "user", user_widgets);
    put(&mut out, "site", site_widgets);
    out
}

/// Fires `dashboard_glance_items`, `privacy_on_link_title`, `privacy_on_link_text`,
/// `rightnow_end`, `activity_box_end`, `wpmuadminresult`, `mu_rightnow_end`, `mu_activity_box_end`.
pub fn wp_dashboard_right_now_hooks(ctx: &mut Ctx) -> PhpArray {
    let elements = apply_filters(
        ctx,
        "dashboard_glance_items",
        Value::Array(PhpArray::new()),
        &[],
    );
    let privacy_title = apply_filters(ctx, "privacy_on_link_title", text(""), &[]);
    let privacy_text = apply_filters(
        ctx,
        "privacy_on_link_text",
        text("Search engines discouraged"),
        &[],
    );
    do_action(ctx, "rightnow_end", &[]);
    do_action(ctx, "activity_box_end", &[]);
    do_action(ctx, "wpmuadminresult", &[]);
    do_action(ctx, "mu_rightnow_end", &[]);
    do_action(ctx, "mu_activity_box_end", &[]);

    let mut out = PhpArray::new();
    put(&mut out, "elements", elements);
    put(&mut out, "privacy_title", privacy_title);
    put(&mut out, "privacy_text", privacy_text);
    out
}

/// Fires `enter_title_here`, `dashboard_recent_drafts_query_args`,
/// `dashboard_recent_posts_query_args`, `comment_row_actions`,
/// `dashboard_primary_link`, `dashboard_primary_feed`, `dashboard_primary_title`,
/// `dashboard_secondary_link`, `dashboard_secondary_feed`, `dashboard_secondary_title`,
/// `dashboard_secondary_items`, and `browse-happy-notice`.
pub fn wp_dashboard_widget_hooks(ctx: &mut Ctx) -> PhpArray {
    let mut post_props = PhpArray::new();
    put(&mut post_props, "ID", Value::Int(0));
    let post_obj = Value::Object {
        class: "WP_Post".into(),
        properties: post_props,
    };
    let title_placeholder = apply_filters(ctx, "enter_title_here", text("Title"), &[post_obj]);

    let mut drafts_q = PhpArray::new();
    put(&mut drafts_q, "post_type", text("post"));
    put(&mut drafts_q, "post_status", text("draft"));
    let drafts_args = apply_filters(
        ctx,
        "dashboard_recent_drafts_query_args",
        Value::Array(drafts_q),
        &[],
    );

    let mut posts_q = PhpArray::new();
    put(&mut posts_q, "post_type", text("post"));
    put(&mut posts_q, "post_status", text("publish"));
    let posts_args = apply_filters(
        ctx,
        "dashboard_recent_posts_query_args",
        Value::Array(posts_q),
        &[],
    );

    let mut comment_props = PhpArray::new();
    put(&mut comment_props, "comment_ID", text("1"));
    let comment_obj = Value::Object {
        class: "WP_Comment".into(),
        properties: comment_props,
    };
    let row_actions = apply_filters(
        ctx,
        "comment_row_actions",
        Value::Array(PhpArray::new()),
        &[comment_obj],
    );

    let primary_link = apply_filters(
        ctx,
        "dashboard_primary_link",
        text("https://wordpress.org/news/"),
        &[],
    );
    let primary_feed = apply_filters(
        ctx,
        "dashboard_primary_feed",
        text("https://wordpress.org/news/feed/"),
        &[],
    );
    let primary_title = apply_filters(ctx, "dashboard_primary_title", text("WordPress Blog"), &[]);
    let secondary_link = apply_filters(
        ctx,
        "dashboard_secondary_link",
        text("https://planet.wordpress.org/"),
        &[],
    );
    let secondary_feed = apply_filters(
        ctx,
        "dashboard_secondary_feed",
        text("https://planet.wordpress.org/feed/"),
        &[],
    );
    let secondary_title = apply_filters(
        ctx,
        "dashboard_secondary_title",
        text("Other WordPress News"),
        &[],
    );
    let secondary_items = apply_filters(ctx, "dashboard_secondary_items", Value::Int(3), &[]);
    let browse_happy = apply_filters(
        ctx,
        "browse-happy-notice",
        text(""),
        &[Value::Array(PhpArray::new())],
    );

    let mut out = PhpArray::new();
    put(&mut out, "title_placeholder", title_placeholder);
    put(&mut out, "drafts_args", drafts_args);
    put(&mut out, "posts_args", posts_args);
    put(&mut out, "row_actions", row_actions);
    put(&mut out, "primary_link", primary_link);
    put(&mut out, "primary_feed", primary_feed);
    put(&mut out, "primary_title", primary_title);
    put(&mut out, "secondary_link", secondary_link);
    put(&mut out, "secondary_feed", secondary_feed);
    put(&mut out, "secondary_title", secondary_title);
    put(&mut out, "secondary_items", secondary_items);
    put(&mut out, "browse_happy", browse_happy);
    out
}
