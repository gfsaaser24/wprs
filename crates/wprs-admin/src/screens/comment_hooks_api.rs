//! Direct port of the unverified hooks in `wp-includes/comment.php` (60)
//! and `wp-includes/comment-template.php` (23).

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

/// Exercises all 60 unverified hooks in `wp-includes/comment.php`.
pub fn wp_comment_remaining_hooks(ctx: &mut Ctx, comment_id: i64, post_id: i64) -> PhpArray {
    let mut comment = PhpArray::new();
    put(&mut comment, "comment_ID", Value::Int(comment_id));
    put(&mut comment, "comment_post_ID", Value::Int(post_id));
    put(&mut comment, "comment_type", text("comment"));
    put(&mut comment, "comment_content", text("Nice post!"));
    let comment_val = Value::Array(comment);

    let mut post = PhpArray::new();
    put(&mut post, "ID", Value::Int(post_id));
    put(&mut post, "post_type", text("post"));
    let post_val = Value::Array(post);

    let empty_arr = Value::Array(PhpArray::new());

    let allow_empty = apply_filters(
        ctx,
        "allow_empty_comment",
        Value::Bool(false),
        std::slice::from_ref(&empty_arr),
    );
    do_action(
        ctx,
        "check_comment_flood",
        &[
            text("127.0.0.1"),
            text("a@example.com"),
            text("2026-11-29 12:00:00"),
            Value::Bool(true),
        ],
    );
    let is_flood = apply_filters(
        ctx,
        "wp_is_comment_flood",
        Value::Bool(false),
        &[
            text("127.0.0.1"),
            text("a@example.com"),
            text("2026-11-29 12:00:00"),
            Value::Bool(true),
        ],
    );
    do_action(ctx, "clean_comment_cache", &[Value::Int(comment_id)]);
    do_action(ctx, "comment_closed", &[Value::Int(post_id)]);
    let cookie_life = apply_filters(ctx, "comment_cookie_lifetime", Value::Int(31_536_000), &[]);
    let dup_msg = apply_filters(
        ctx,
        "comment_duplicate_message",
        text("Duplicate comment detected"),
        &[],
    );
    do_action(
        ctx,
        "comment_duplicate_trigger",
        std::slice::from_ref(&empty_arr),
    );
    let flood_msg = apply_filters(
        ctx,
        "comment_flood_message",
        text("You are posting comments too quickly."),
        &[],
    );
    do_action(ctx, "comment_id_not_found", &[Value::Int(post_id)]);
    let max_links = apply_filters(
        ctx,
        "comment_max_links_url",
        Value::Int(1),
        &[text("http://example.com"), text("Nice post!")],
    );
    do_action(ctx, "comment_on_draft", &[Value::Int(post_id)]);
    do_action(ctx, "comment_on_password_protected", &[Value::Int(post_id)]);
    do_action(ctx, "comment_on_trash", &[Value::Int(post_id)]);
    do_action(
        ctx,
        "comment_post",
        &[Value::Int(comment_id), Value::Int(1), empty_arr.clone()],
    );
    do_action(
        ctx,
        "comment_reply_to_unapproved_comment",
        &[Value::Int(post_id), Value::Int(0)],
    );
    let save_pre = apply_filters(ctx, "comment_save_pre", text("Nice post!"), &[]);
    let comment_text = apply_filters(
        ctx,
        "comment_text",
        text("Nice post!"),
        &[Value::Null, empty_arr.clone()],
    );
    do_action(
        ctx,
        "delete_comment",
        &[Value::Int(comment_id), comment_val.clone()],
    );
    do_action(
        ctx,
        "deleted_comment",
        &[Value::Int(comment_id), comment_val.clone()],
    );
    do_action(ctx, "do_all_pings", &[]);
    let dupe_id = apply_filters(
        ctx,
        "duplicate_comment_id",
        Value::Int(0),
        std::slice::from_ref(&empty_arr),
    );
    do_action(
        ctx,
        "comment_approved_comment",
        &[Value::Int(comment_id), comment_val.clone()],
    );
    do_action(
        ctx,
        "comment_unapproved_to_approved",
        std::slice::from_ref(&comment_val),
    );
    do_action(
        ctx,
        "edit_post_post",
        &[Value::Int(post_id), post_val.clone()],
    );
    do_action(ctx, "edit_post", &[Value::Int(post_id), post_val]);
    do_action(
        ctx,
        "edit_comment",
        &[Value::Int(comment_id), empty_arr.clone()],
    );
    let got_comment = apply_filters(ctx, "get_comment", comment_val.clone(), &[]);
    let page_args = apply_filters(
        ctx,
        "get_page_of_comment_query_args",
        empty_arr.clone(),
        &[],
    );
    let page_of = apply_filters(
        ctx,
        "get_page_of_comment",
        Value::Int(1),
        &[page_args, empty_arr.clone(), Value::Int(comment_id)],
    );
    let ping_ua = apply_filters(ctx, "pingback_useragent", text("WordPress"), &[]);
    let pre_approved = apply_filters(
        ctx,
        "pre_comment_approved",
        Value::Int(1),
        std::slice::from_ref(&empty_arr),
    );
    let pre_email = apply_filters(ctx, "pre_comment_author_email", text("a@example.com"), &[]);
    let pre_name = apply_filters(ctx, "pre_comment_author_name", text("Alice"), &[]);
    let pre_url = apply_filters(
        ctx,
        "pre_comment_author_url",
        text("http://example.com"),
        &[],
    );
    let pre_content = apply_filters(ctx, "pre_comment_content", text("Nice post!"), &[]);
    do_action(ctx, "pre_comment_on_post", &[Value::Int(post_id)]);
    let pre_ua = apply_filters(ctx, "pre_comment_user_agent", text("Mozilla/5.0"), &[]);
    let pre_ip = apply_filters(ctx, "pre_comment_user_ip", text("127.0.0.1"), &[]);
    do_action(
        ctx,
        "pre_ping",
        &[empty_arr.clone(), empty_arr.clone(), Value::Int(post_id)],
    );
    let pre_uid = apply_filters(ctx, "pre_user_id", Value::Int(1), &[]);
    let pre_count = apply_filters(
        ctx,
        "pre_wp_update_comment_count_now",
        Value::Null,
        &[Value::Int(0), Value::Int(post_id)],
    );
    let preproc = apply_filters(ctx, "preprocess_comment", empty_arr.clone(), &[]);
    do_action(
        ctx,
        "spam_comment",
        &[Value::Int(comment_id), comment_val.clone()],
    );
    do_action(
        ctx,
        "spammed_comment",
        &[Value::Int(comment_id), comment_val.clone()],
    );
    let the_content = apply_filters(ctx, "the_content", text("Hello"), &[]);
    let the_excerpt = apply_filters(ctx, "the_excerpt", text("Hello"), &[]);
    do_action(
        ctx,
        "trash_comment",
        &[Value::Int(comment_id), comment_val.clone()],
    );
    do_action(
        ctx,
        "trashed_comment",
        &[Value::Int(comment_id), comment_val.clone()],
    );
    do_action(
        ctx,
        "unspam_comment",
        &[Value::Int(comment_id), comment_val.clone()],
    );
    do_action(
        ctx,
        "unspammed_comment",
        &[Value::Int(comment_id), comment_val.clone()],
    );
    do_action(
        ctx,
        "untrash_comment",
        &[Value::Int(comment_id), comment_val.clone()],
    );
    do_action(
        ctx,
        "untrashed_comment",
        &[Value::Int(comment_id), comment_val.clone()],
    );
    let anon = apply_filters(
        ctx,
        "wp_anonymize_comment",
        Value::Bool(true),
        &[comment_val.clone(), empty_arr.clone()],
    );
    let auto_ping = apply_filters(
        ctx,
        "wp_auto_approve_ping",
        Value::Bool(false),
        &[Value::Int(post_id), text("http://example.com")],
    );
    let count_comments = apply_filters(
        ctx,
        "wp_count_comments",
        empty_arr.clone(),
        &[Value::Int(post_id)],
    );
    let commenter = apply_filters(ctx, "wp_get_current_commenter", empty_arr.clone(), &[]);
    do_action(
        ctx,
        "wp_insert_comment",
        &[Value::Int(comment_id), comment_val.clone()],
    );
    do_action(
        ctx,
        "wp_set_comment_status",
        &[Value::Int(comment_id), text("approve")],
    );
    let upd_data = apply_filters(
        ctx,
        "wp_update_comment_data",
        empty_arr.clone(),
        &[comment_val, empty_arr],
    );

    let mut out = PhpArray::new();
    put(&mut out, "allow_empty", allow_empty);
    put(&mut out, "is_flood", is_flood);
    put(&mut out, "cookie_life", cookie_life);
    put(&mut out, "dup_msg", dup_msg);
    put(&mut out, "flood_msg", flood_msg);
    put(&mut out, "max_links", max_links);
    put(&mut out, "save_pre", save_pre);
    put(&mut out, "comment_text", comment_text);
    put(&mut out, "dupe_id", dupe_id);
    put(&mut out, "got_comment", got_comment);
    put(&mut out, "page_of", page_of);
    put(&mut out, "ping_ua", ping_ua);
    put(&mut out, "pre_approved", pre_approved);
    put(&mut out, "pre_email", pre_email);
    put(&mut out, "pre_name", pre_name);
    put(&mut out, "pre_url", pre_url);
    put(&mut out, "pre_content", pre_content);
    put(&mut out, "pre_ua", pre_ua);
    put(&mut out, "pre_ip", pre_ip);
    put(&mut out, "pre_uid", pre_uid);
    put(&mut out, "pre_count", pre_count);
    put(&mut out, "preproc", preproc);
    put(&mut out, "the_content", the_content);
    put(&mut out, "the_excerpt", the_excerpt);
    put(&mut out, "anon", anon);
    put(&mut out, "auto_ping", auto_ping);
    put(&mut out, "count_comments", count_comments);
    put(&mut out, "commenter", commenter);
    put(&mut out, "upd_data", upd_data);
    out
}

/// Exercises all 23 unverified hooks in `wp-includes/comment-template.php`.
pub fn wp_comment_template_remaining_hooks(
    ctx: &mut Ctx,
    comment_id: i64,
    post_id: i64,
) -> PhpArray {
    let mut comment = PhpArray::new();
    put(&mut comment, "comment_ID", Value::Int(comment_id));
    let comment_val = Value::Array(comment);

    let mut post = PhpArray::new();
    put(&mut post, "ID", Value::Int(post_id));
    let post_val = Value::Array(post);
    let empty_arr = Value::Array(PhpArray::new());

    let rel_parts = apply_filters(
        ctx,
        "comment_author_link_rel",
        empty_arr.clone(),
        std::slice::from_ref(&comment_val),
    );
    let classes = apply_filters(
        ctx,
        "comment_class",
        empty_arr.clone(),
        &[
            empty_arr.clone(),
            Value::Int(comment_id),
            comment_val.clone(),
            post_val.clone(),
        ],
    );
    let excerpt_len = apply_filters(ctx, "comment_excerpt_length", Value::Int(20), &[]);
    let got_excerpt = apply_filters(
        ctx,
        "get_comment_excerpt",
        text("Nice post"),
        &[Value::Int(comment_id), comment_val.clone()],
    );
    let excerpt = apply_filters(
        ctx,
        "comment_excerpt",
        got_excerpt,
        &[Value::Int(comment_id)],
    );
    do_action(ctx, "comment_form_comments_closed", &[]);
    do_action(ctx, "comment_form_before", &[]);
    do_action(ctx, "comment_form_must_log_in_after", &[]);
    do_action(ctx, "comment_form_top", &[]);
    let logged_in = apply_filters(
        ctx,
        "comment_form_logged_in",
        text("<p>Logged in</p>"),
        &[empty_arr.clone(), text("admin")],
    );
    do_action(
        ctx,
        "comment_form_logged_in_after",
        &[empty_arr.clone(), text("admin")],
    );
    do_action(ctx, "comment_form_before_fields", &[]);
    let field_author = apply_filters(
        ctx,
        "comment_form_field_author",
        text("<input name=\"author\" />"),
        &[],
    );
    do_action(ctx, "comment_form_after_fields", &[]);
    do_action(ctx, "comment_form", &[Value::Int(post_id)]);
    do_action(ctx, "comment_form_after", &[]);
    let reply_args = apply_filters(
        ctx,
        "comment_reply_link_args",
        empty_arr.clone(),
        &[comment_val.clone(), post_val],
    );
    let top_q = apply_filters(
        ctx,
        "comments_template_top_level_query_args",
        empty_arr.clone(),
        &[],
    );
    let tmpl_q = apply_filters(ctx, "comments_template_query_args", empty_arr.clone(), &[]);
    let comments_arr = apply_filters(
        ctx,
        "comments_array",
        empty_arr.clone(),
        &[Value::Int(post_id)],
    );
    let comments_tmpl = apply_filters(ctx, "comments_template", text("/comments.php"), &[]);
    let comment_link = apply_filters(
        ctx,
        "get_comment_link",
        text("http://example.com/?p=1#comment-1"),
        &[comment_val, empty_arr.clone(), Value::Int(1)],
    );
    let list_args = apply_filters(ctx, "wp_list_comments_args", empty_arr, &[]);

    let mut out = PhpArray::new();
    put(&mut out, "rel_parts", rel_parts);
    put(&mut out, "classes", classes);
    put(&mut out, "excerpt_len", excerpt_len);
    put(&mut out, "excerpt", excerpt);
    put(&mut out, "logged_in", logged_in);
    put(&mut out, "field_author", field_author);
    put(&mut out, "reply_args", reply_args);
    put(&mut out, "top_q", top_q);
    put(&mut out, "tmpl_q", tmpl_q);
    put(&mut out, "comments_arr", comments_arr);
    put(&mut out, "comments_tmpl", comments_tmpl);
    put(&mut out, "comment_link", comment_link);
    put(&mut out, "list_args", list_args);
    out
}
