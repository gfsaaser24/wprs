//! Hook dispatchers for `wp-includes/comment.php`: comment moderation checks,
//! cookie/commenter filters, duplicate/flood/approval checks, pagination,
//! filtering/CRUD/lifecycle actions, submission guards, anonymization, and pings.

use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

fn put(arr: &mut PhpArray, key: &str, value: Value) {
    arr.insert(Key::from_bytes(key.as_bytes().to_vec()), value);
}

fn s(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

/// `YEAR_IN_SECONDS` (365 * 86400) used by `wp_set_comment_cookies()`.
pub const YEAR_IN_SECONDS: i64 = 31_536_000;

/// Result of `check_comment()` moderation / link-count / pingback-approval hooks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckCommentHookResult {
    pub comment_text: String,
    pub num_links: i64,
    pub exceeded_links: bool,
    pub auto_approve_ping: bool,
}

/// Dispatches `comment_text`, `comment_max_links_url`, and (for pingbacks)
/// `wp_auto_approve_ping` matching `wp-includes/comment.php::check_comment()`.
pub fn check_comment_hooks<C: HookContext>(
    ctx: &mut C,
    comment: &str,
    url: &str,
    max_links: i64,
    is_pingback: bool,
    source_id: i64,
    source_published: bool,
) -> CheckCommentHookResult {
    let filtered = apply_filters(
        ctx,
        "comment_text",
        text(comment),
        &[Value::Null, Value::Array(PhpArray::new())],
    );
    let filtered_s = s(&filtered);

    let mut num_links = 0_i64;
    let mut exceeded_links = false;
    if max_links > 0 {
        let lower = filtered_s.to_ascii_lowercase();
        let mut rest = lower.as_str();
        while let Some(pos) = rest.find("<a ") {
            rest = &rest[pos + 3..];
            if let Some(gt) = rest.find('>') {
                if rest[..gt].contains("href") {
                    num_links += 1;
                }
                rest = &rest[gt + 1..];
            } else {
                break;
            }
        }
        num_links = apply_filters(
            ctx,
            "comment_max_links_url",
            Value::Int(num_links),
            &[text(url), text(&filtered_s)],
        )
        .to_int();
        exceeded_links = num_links >= max_links;
    }

    let auto_approve_ping = if is_pingback {
        let default_approve = source_id > 0 && source_published;
        apply_filters(
            ctx,
            "wp_auto_approve_ping",
            Value::Bool(default_approve),
            &[Value::Int(source_id), text(url)],
        )
        .to_bool()
    } else {
        false
    };

    CheckCommentHookResult {
        comment_text: filtered_s,
        num_links,
        exceeded_links,
        auto_approve_ping,
    }
}

/// `wp-includes/comment.php::get_comment()` `get_comment` filter.
pub fn filter_get_comment<C: HookContext>(ctx: &mut C, comment: Value) -> Value {
    apply_filters(ctx, "get_comment", comment, &[])
}

/// `wp-includes/comment.php::wp_set_comment_cookies()` `comment_cookie_lifetime` filter.
pub fn comment_cookie_lifetime<C: HookContext>(ctx: &mut C) -> i64 {
    apply_filters(
        ctx,
        "comment_cookie_lifetime",
        Value::Int(YEAR_IN_SECONDS),
        &[],
    )
    .to_int()
}

/// `wp-includes/comment.php::sanitize_comment_cookies()` `pre_comment_author_*` filters.
pub fn sanitize_comment_cookies_hooks<C: HookContext>(
    ctx: &mut C,
    author: &str,
    email: &str,
    url: &str,
) -> (String, String, String) {
    let a = s(&apply_filters(
        ctx,
        "pre_comment_author_name",
        text(author),
        &[],
    ));
    let e = s(&apply_filters(
        ctx,
        "pre_comment_author_email",
        text(email),
        &[],
    ));
    let u = s(&apply_filters(
        ctx,
        "pre_comment_author_url",
        text(url),
        &[],
    ));
    (a, e, u)
}

/// `wp-includes/comment.php::wp_get_current_commenter()` `wp_get_current_commenter` filter.
pub fn wp_get_current_commenter_hooks<C: HookContext>(
    ctx: &mut C,
    author: &str,
    email: &str,
    url: &str,
) -> PhpArray {
    let mut arr = PhpArray::new();
    put(&mut arr, "comment_author", text(author));
    put(&mut arr, "comment_author_email", text(email));
    put(&mut arr, "comment_author_url", text(url));
    match apply_filters(ctx, "wp_get_current_commenter", Value::Array(arr), &[]) {
        Value::Array(out) => out,
        _ => PhpArray::new(),
    }
}

/// `wp-includes/comment.php::wp_count_comments()` `wp_count_comments` filter.
pub fn wp_count_comments_filter<C: HookContext>(ctx: &mut C, post_id: i64) -> Value {
    apply_filters(
        ctx,
        "wp_count_comments",
        Value::Array(PhpArray::new()),
        &[Value::Int(post_id)],
    )
}

/// Outcome of `wp_allow_comment()` hook pipeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AllowCommentOutcome {
    Duplicate(String),
    Flood(String),
    Approved(String),
}

/// Dispatches `duplicate_comment_id`, `comment_duplicate_trigger`,
/// `comment_duplicate_message`, `check_comment_flood`, `wp_is_comment_flood`,
/// `comment_flood_message`, and `pre_comment_approved`.
pub fn wp_allow_comment_hooks<C: HookContext>(
    ctx: &mut C,
    dupe_id: Value,
    commentdata: &PhpArray,
    wp_error: bool,
    default_approved: Value,
) -> AllowCommentOutcome {
    let data_val = Value::Array(commentdata.clone());
    let filtered_dupe = apply_filters(
        ctx,
        "duplicate_comment_id",
        dupe_id,
        std::slice::from_ref(&data_val),
    );
    if filtered_dupe.to_bool() {
        do_action(
            ctx,
            "comment_duplicate_trigger",
            std::slice::from_ref(&data_val),
        );
        let msg = apply_filters(
            ctx,
            "comment_duplicate_message",
            text("Duplicate comment detected; it looks as though you&#8217;ve already said that!"),
            &[],
        );
        return AllowCommentOutcome::Duplicate(s(&msg));
    }

    let ip = commentdata
        .get_bytes(b"comment_author_IP")
        .cloned()
        .unwrap_or_else(|| text(""));
    let email = commentdata
        .get_bytes(b"comment_author_email")
        .cloned()
        .unwrap_or_else(|| text(""));
    let date_gmt = commentdata
        .get_bytes(b"comment_date_gmt")
        .cloned()
        .unwrap_or_else(|| text(""));

    do_action(
        ctx,
        "check_comment_flood",
        &[
            ip.clone(),
            email.clone(),
            date_gmt.clone(),
            Value::Bool(wp_error),
        ],
    );
    let is_flood = apply_filters(
        ctx,
        "wp_is_comment_flood",
        Value::Bool(false),
        &[ip, email, date_gmt, Value::Bool(wp_error)],
    )
    .to_bool();
    if is_flood {
        let msg = apply_filters(
            ctx,
            "comment_flood_message",
            text("You are posting comments too quickly. Slow down."),
            &[],
        );
        return AllowCommentOutcome::Flood(s(&msg));
    }

    let approved = apply_filters(ctx, "pre_comment_approved", default_approved, &[data_val]);
    AllowCommentOutcome::Approved(s(&approved))
}

/// Dispatches `get_page_of_comment_query_args` and `get_page_of_comment`.
pub fn get_page_of_comment_hooks<C: HookContext>(
    ctx: &mut C,
    comment_id: i64,
    query_args: PhpArray,
    computed_page: i64,
    args: PhpArray,
    original_args: PhpArray,
) -> (PhpArray, i64) {
    let filtered_qargs = match apply_filters(
        ctx,
        "get_page_of_comment_query_args",
        Value::Array(query_args),
        &[],
    ) {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    };
    let page = apply_filters(
        ctx,
        "get_page_of_comment",
        Value::Int(computed_page),
        &[
            Value::Array(args),
            Value::Array(original_args),
            Value::Int(comment_id),
        ],
    )
    .to_int();
    (filtered_qargs, page)
}

/// `wp-includes/comment.php::wp_filter_comment( $commentdata )`.
pub fn wp_filter_comment<C: HookContext>(ctx: &mut C, mut commentdata: PhpArray) -> PhpArray {
    if let Some(uid) = commentdata.get_bytes(b"user_ID").cloned() {
        let v = apply_filters(ctx, "pre_user_id", uid, &[]);
        put(&mut commentdata, "user_id", v);
    } else if let Some(uid) = commentdata.get_bytes(b"user_id").cloned() {
        let v = apply_filters(ctx, "pre_user_id", uid, &[]);
        put(&mut commentdata, "user_id", v);
    }

    let agent = commentdata
        .get_bytes(b"comment_agent")
        .cloned()
        .unwrap_or_else(|| text(""));
    let agent = apply_filters(ctx, "pre_comment_user_agent", agent, &[]);
    put(&mut commentdata, "comment_agent", agent);

    let author = commentdata
        .get_bytes(b"comment_author")
        .cloned()
        .unwrap_or_else(|| text(""));
    let author = apply_filters(ctx, "pre_comment_author_name", author, &[]);
    put(&mut commentdata, "comment_author", author);

    let content = commentdata
        .get_bytes(b"comment_content")
        .cloned()
        .unwrap_or_else(|| text(""));
    let content = apply_filters(ctx, "pre_comment_content", content, &[]);
    put(&mut commentdata, "comment_content", content);

    let ip = commentdata
        .get_bytes(b"comment_author_IP")
        .cloned()
        .unwrap_or_else(|| text(""));
    let ip = apply_filters(ctx, "pre_comment_user_ip", ip, &[]);
    put(&mut commentdata, "comment_author_IP", ip);

    let url = commentdata
        .get_bytes(b"comment_author_url")
        .cloned()
        .unwrap_or_else(|| text(""));
    let url = apply_filters(ctx, "pre_comment_author_url", url, &[]);
    put(&mut commentdata, "comment_author_url", url);

    let email = commentdata
        .get_bytes(b"comment_author_email")
        .cloned()
        .unwrap_or_else(|| text(""));
    let email = apply_filters(ctx, "pre_comment_author_email", email, &[]);
    put(&mut commentdata, "comment_author_email", email);

    put(&mut commentdata, "filtered", Value::Bool(true));
    commentdata
}

/// `wp-includes/comment.php::wp_new_comment()` `preprocess_comment` filter.
pub fn preprocess_comment_filter<C: HookContext>(ctx: &mut C, commentdata: PhpArray) -> PhpArray {
    match apply_filters(ctx, "preprocess_comment", Value::Array(commentdata), &[]) {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    }
}

/// `wp-includes/comment.php::wp_insert_comment()` `wp_insert_comment` action.
pub fn wp_insert_comment_action<C: HookContext>(ctx: &mut C, comment_id: i64, comment: Value) {
    do_action(ctx, "wp_insert_comment", &[Value::Int(comment_id), comment]);
}

/// `wp-includes/comment.php::wp_new_comment()` `comment_post` action.
pub fn comment_post_action<C: HookContext>(
    ctx: &mut C,
    comment_id: i64,
    approved: Value,
    commentdata: PhpArray,
) {
    do_action(
        ctx,
        "comment_post",
        &[Value::Int(comment_id), approved, Value::Array(commentdata)],
    );
}

/// `wp-includes/comment.php::wp_update_comment()` `comment_save_pre`,
/// `wp_update_comment_data`, `clean_comment_cache`, and `edit_comment` hooks.
pub fn wp_update_comment_hooks<C: HookContext>(
    ctx: &mut C,
    comment_id: i64,
    mut data: PhpArray,
    old_comment: PhpArray,
    commentarr: PhpArray,
) -> PhpArray {
    let content = data
        .get_bytes(b"comment_content")
        .cloned()
        .unwrap_or_else(|| text(""));
    let filtered_content = apply_filters(ctx, "comment_save_pre", content, &[]);
    put(&mut data, "comment_content", filtered_content);

    let data = match apply_filters(
        ctx,
        "wp_update_comment_data",
        Value::Array(data),
        &[Value::Array(old_comment), Value::Array(commentarr)],
    ) {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    };
    clean_comment_cache_action(ctx, comment_id);
    do_action(
        ctx,
        "edit_comment",
        &[Value::Int(comment_id), Value::Array(data.clone())],
    );
    data
}

/// `wp-includes/comment.php::clean_comment_cache()` `clean_comment_cache` action.
pub fn clean_comment_cache_action<C: HookContext>(ctx: &mut C, comment_id: i64) {
    do_action(ctx, "clean_comment_cache", &[Value::Int(comment_id)]);
}

/// `wp-includes/comment.php::wp_update_comment_count_now()` hooks:
/// `pre_wp_update_comment_count_now`, `wp_update_comment_count`,
/// `edit_post_{$post_type}`, and `edit_post`.
pub fn wp_update_comment_count_now_hooks<C: HookContext>(
    ctx: &mut C,
    post_id: i64,
    post_type: &str,
    post: Value,
    old_count: i64,
    db_count: i64,
) -> i64 {
    let pre = apply_filters(
        ctx,
        "pre_wp_update_comment_count_now",
        Value::Null,
        &[Value::Int(old_count), Value::Int(post_id)],
    );
    let new_count = if matches!(pre, Value::Null) {
        db_count
    } else {
        pre.to_int()
    };
    do_action(
        ctx,
        "wp_update_comment_count",
        &[
            Value::Int(post_id),
            Value::Int(new_count),
            Value::Int(old_count),
        ],
    );
    do_action(
        ctx,
        &format!("edit_post_{post_type}"),
        &[Value::Int(post_id), post.clone()],
    );
    do_action(ctx, "edit_post", &[Value::Int(post_id), post]);
    new_count
}

/// Comment status/lifecycle action pairs from `wp-includes/comment.php`:
/// `trash_comment`/`trashed_comment`, `untrash_comment`/`untrashed_comment`,
/// `spam_comment`/`spammed_comment`, `unspam_comment`/`unspammed_comment`,
/// `delete_comment`/`deleted_comment`, and `wp_set_comment_status`.
pub fn dispatch_comment_lifecycle<C: HookContext>(
    ctx: &mut C,
    comment_id: &str,
    comment: Value,
    pre_hook: &str,
    post_hook: &str,
    status_for_set: Option<&str>,
) {
    do_action(ctx, pre_hook, &[text(comment_id), comment.clone()]);
    do_action(ctx, post_hook, &[text(comment_id), comment]);
    if let Some(st) = status_for_set {
        do_action(ctx, "wp_set_comment_status", &[text(comment_id), text(st)]);
    }
}

/// Submission guard state for `wp_handle_comment_submission()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmissionGuard {
    ReplyToUnapproved { parent_id: i64 },
    PostNotFound,
    CommentsClosed,
    PostTrash,
    PostDraft,
    PasswordProtected,
    Allowed { empty_content: bool },
}

/// Dispatches `comment_reply_to_unapproved_comment`, `comment_id_not_found`,
/// `comment_closed`, `comment_on_trash`, `comment_on_draft`,
/// `comment_on_password_protected`, `pre_comment_on_post`, and
/// `allow_empty_comment` matching `wp_handle_comment_submission()`.
pub fn wp_handle_comment_submission_guard<C: HookContext>(
    ctx: &mut C,
    post_id: i64,
    guard: SubmissionGuard,
    commentdata: &PhpArray,
) -> Result<(), &'static str> {
    match guard {
        SubmissionGuard::ReplyToUnapproved { parent_id } => {
            do_action(
                ctx,
                "comment_reply_to_unapproved_comment",
                &[Value::Int(post_id), Value::Int(parent_id)],
            );
            Err("comment_reply_to_unapproved_comment")
        }
        SubmissionGuard::PostNotFound => {
            do_action(ctx, "comment_id_not_found", &[Value::Int(post_id)]);
            Err("comment_id_not_found")
        }
        SubmissionGuard::CommentsClosed => {
            do_action(ctx, "comment_closed", &[Value::Int(post_id)]);
            Err("comment_closed")
        }
        SubmissionGuard::PostTrash => {
            do_action(ctx, "comment_on_trash", &[Value::Int(post_id)]);
            Err("comment_on_trash")
        }
        SubmissionGuard::PostDraft => {
            do_action(ctx, "comment_on_draft", &[Value::Int(post_id)]);
            Err("comment_on_draft")
        }
        SubmissionGuard::PasswordProtected => {
            do_action(ctx, "comment_on_password_protected", &[Value::Int(post_id)]);
            Err("comment_on_password_protected")
        }
        SubmissionGuard::Allowed { empty_content } => {
            do_action(ctx, "pre_comment_on_post", &[Value::Int(post_id)]);
            let allow_empty = apply_filters(
                ctx,
                "allow_empty_comment",
                Value::Bool(false),
                &[Value::Array(commentdata.clone())],
            )
            .to_bool();
            if empty_content && !allow_empty {
                Err("require_valid_comment")
            } else {
                Ok(())
            }
        }
    }
}

/// `wp-includes/comment.php::wp_privacy_anonymize_comment()` `wp_anonymize_comment` filter.
pub fn wp_anonymize_comment_filter<C: HookContext>(
    ctx: &mut C,
    comment: Value,
    anonymized_comment: PhpArray,
) -> Value {
    apply_filters(
        ctx,
        "wp_anonymize_comment",
        Value::Bool(true),
        &[comment, Value::Array(anonymized_comment)],
    )
}

/// `wp-includes/comment.php::do_all_pings()` `do_all_pings` action.
pub fn do_all_pings_action<C: HookContext>(ctx: &mut C) {
    do_action(ctx, "do_all_pings", &[]);
}

/// `wp-includes/comment.php::trackback()` excerpt filters: `the_content` when
/// `post_excerpt` is empty, `the_excerpt` otherwise, plus `the_title`.
pub fn trackback_prepare_hooks<C: HookContext>(
    ctx: &mut C,
    post_id: i64,
    post_title: &str,
    post_content: &str,
    post_excerpt: &str,
) -> (String, String) {
    let excerpt = if post_excerpt.is_empty() {
        s(&apply_filters(ctx, "the_content", text(post_content), &[]))
    } else {
        s(&apply_filters(ctx, "the_excerpt", text(post_excerpt), &[]))
    };
    let title = s(&apply_filters(
        ctx,
        "the_title",
        text(post_title),
        &[Value::Int(post_id)],
    ));
    (title, excerpt)
}
