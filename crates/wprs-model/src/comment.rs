//! Core comment API helpers from pinned wp-includes/comment.php:
//! `get_comment_statuses`, `get_default_comment_status`, `separate_comments`,
//! `wp_get_comment_fields_max_lengths`, `wp_check_comment_data_max_lengths`,
//! `wp_check_comment_disallowed_list`, `privacy_ping_filter`,
//! `wp_should_disable_pings_for_environment`,
//! `wp_maybe_disable_xmlrpc_pingback_for_environment`,
//! `wp_cache_set_comments_last_changed`, `wp_lazyload_comment_meta`.
//!
//! Option reads and the environment type arrive as arguments (the caller reads
//! them through the request context); messages are the English source strings
//! because translations are deferred.

use std::sync::Arc;

use wprs_hooks::{
    Callback, HookContext, apply_filters, do_action, do_action_deprecated,
    wp_cache_set_last_changed,
};
use wprs_php::{Key, PhpArray, Value, functions::trim_default, pcre};

use crate::{
    meta_api::{MetaApiContext, register_meta},
    meta_lazyloader::{LazyloaderContext, MetadataLazyloader},
    post_api::{PostTypeSupports, post_type_supports},
};

fn put(arr: &mut PhpArray, key: &str, value: Value) {
    arr.insert(Key::from_bytes(key.as_bytes().to_vec()), value);
}

fn bytes(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

/// PHP `empty()` on a string-typed value: `''` and `'0'`.
fn empty_string(s: &[u8]) -> bool {
    s.is_empty() || s == b"0"
}

/// wp-includes/comment.php::get_comment_statuses() (untranslated source strings).
pub fn get_comment_statuses() -> PhpArray {
    let mut status = PhpArray::new();
    put(&mut status, "hold", bytes("Unapproved"));
    put(&mut status, "approve", bytes("Approved"));
    put(&mut status, "spam", bytes("Spam"));
    put(&mut status, "trash", bytes("Trash"));
    status
}

/// wp-includes/comment.php::get_default_comment_status( $post_type, $comment_type ).
/// `get_option` reads `default_comment_status` or `default_ping_status`.
pub fn get_default_comment_status<C: HookContext>(
    ctx: &mut C,
    supports: &PostTypeSupports,
    post_type: &[u8],
    comment_type: &[u8],
    get_option: impl FnOnce(&str) -> Value,
) -> Value {
    let (feature, option): (&[u8], &str) = match comment_type {
        b"pingback" | b"trackback" => (b"trackbacks", "default_ping_status"),
        _ => (b"comments", "default_comment_status"),
    };
    let status = if post_type == b"page" {
        bytes("closed")
    } else if post_type_supports(supports, post_type, feature) {
        get_option(option)
    } else {
        bytes("closed")
    };
    apply_filters(
        ctx,
        "get_default_comment_status",
        status,
        &[
            Value::String(post_type.to_vec()),
            Value::String(comment_type.to_vec()),
        ],
    )
}

/// wp-includes/comment.php::separate_comments( &$comments ): the comment
/// positions grouped by type, in the order PHP creates the keys (the four
/// fixed ones, then any other type in the order first seen).
pub fn separate_comments<T>(
    comments: &[T],
    comment_type: impl Fn(&T) -> &[u8],
) -> Vec<(Vec<u8>, Vec<usize>)> {
    let mut by_type: Vec<(Vec<u8>, Vec<usize>)> =
        [&b"comment"[..], b"trackback", b"pingback", b"pings"]
            .iter()
            .map(|k| (k.to_vec(), Vec::new()))
            .collect();
    fn slot<'a>(by_type: &'a mut Vec<(Vec<u8>, Vec<usize>)>, key: &[u8]) -> &'a mut Vec<usize> {
        if let Some(at) = by_type.iter().position(|(k, _)| k == key) {
            return &mut by_type[at].1;
        }
        by_type.push((key.to_vec(), Vec::new()));
        &mut by_type.last_mut().expect("just pushed").1
    }
    for (i, comment) in comments.iter().enumerate() {
        let mut kind = comment_type(comment);
        if empty_string(kind) {
            kind = b"comment";
        }
        slot(&mut by_type, kind).push(i);
        if kind == b"trackback" || kind == b"pingback" {
            slot(&mut by_type, b"pings").push(i);
        }
    }
    by_type
}

/// wp-includes/comment.php::wp_get_comment_fields_max_lengths(): the column
/// limits wpdb reports for the stock comments table (tinytext and text are
/// byte columns, so ten bytes are held back), then the filter.
pub fn wp_get_comment_fields_max_lengths<C: HookContext>(ctx: &mut C) -> Value {
    let mut lengths = PhpArray::new();
    put(&mut lengths, "comment_author", Value::Int(245));
    put(&mut lengths, "comment_author_email", Value::Int(100));
    put(&mut lengths, "comment_author_url", Value::Int(200));
    put(&mut lengths, "comment_content", Value::Int(65525));
    apply_filters(
        ctx,
        "wp_get_comment_fields_max_lengths",
        Value::Array(lengths),
        &[],
    )
}

/// The `WP_Error` code, English message and `status` data these checks return.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommentDataError {
    pub code: &'static str,
    pub message: &'static str,
    pub status: i64,
}

/// wp-includes/comment.php::wp_check_comment_data_max_lengths( $comment_data ).
pub fn wp_check_comment_data_max_lengths<C: HookContext>(
    ctx: &mut C,
    comment_data: &PhpArray,
) -> Result<(), CommentDataError> {
    let max_lengths = match wp_get_comment_fields_max_lengths(ctx) {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    };
    let limit = |key: &str| {
        max_lengths
            .get_bytes(key.as_bytes())
            .map_or(0, Value::to_int)
    };
    let too_long = |key: &str| {
        comment_data
            .get_bytes(key.as_bytes())
            .filter(|v| !matches!(v, Value::Null))
            .is_some_and(|v| (v.to_string_bytes().len() as i64) > limit(key))
    };
    let checks = [
        (
            "comment_author",
            "comment_author_column_length",
            "<strong>Error:</strong> Your name is too long.",
        ),
        (
            "comment_author_email",
            "comment_author_email_column_length",
            "<strong>Error:</strong> Your email address is too long.",
        ),
        (
            "comment_author_url",
            "comment_author_url_column_length",
            "<strong>Error:</strong> Your URL is too long.",
        ),
        (
            "comment_content",
            "comment_content_column_length",
            "<strong>Error:</strong> Your comment is too long.",
        ),
    ];
    for (field, code, message) in checks {
        if too_long(field) {
            return Err(CommentDataError {
                code,
                message,
                status: 200,
            });
        }
    }
    Ok(())
}

/// The six strings `wp_check_comment_disallowed_list()` takes.
#[derive(Clone, Copy, Debug)]
pub struct DisallowedListSubject<'a> {
    pub author: &'a [u8],
    pub email: &'a [u8],
    pub url: &'a [u8],
    pub comment: &'a [u8],
    pub user_ip: &'a [u8],
    pub user_agent: &'a [u8],
}

/// wp-includes/comment.php::wp_check_comment_disallowed_list(). `disallowed_keys`
/// is the `disallowed_keys` option and `wp_debug` mirrors `WP_DEBUG`.
/// Subjects that are not valid UTF-8 never match, as with a `u` pattern.
pub fn wp_check_comment_disallowed_list<C: HookContext>(
    ctx: &mut C,
    subject: DisallowedListSubject<'_>,
    disallowed_keys: &[u8],
    wp_debug: bool,
) -> bool {
    let DisallowedListSubject {
        author,
        email,
        url,
        comment,
        user_ip,
        user_agent,
    } = subject;
    let args = [
        Value::String(author.to_vec()),
        Value::String(email.to_vec()),
        Value::String(url.to_vec()),
        Value::String(comment.to_vec()),
        Value::String(user_ip.to_vec()),
        Value::String(user_agent.to_vec()),
    ];
    do_action_deprecated(
        ctx,
        "wp_blacklist_check",
        &args,
        b"5.5.0",
        b"wp_check_comment_disallowed_list",
        b"Please consider writing more inclusive code.",
        wp_debug,
    );
    do_action(ctx, "wp_check_comment_disallowed_list", &args);

    let mod_keys = trim_default(disallowed_keys);
    if mod_keys.is_empty() {
        return false;
    }
    let comment_without_html = wprs_formatting::text::strip_all_tags::<std::convert::Infallible>(
        &Value::String(comment.to_vec()),
        false,
    )
    .unwrap_or_else(|_| comment.to_vec());

    for word in mod_keys.split(|&b| b == b'\n') {
        let word = trim_default(word);
        if empty_string(word) {
            continue;
        }
        let mut pattern = b"#".to_vec();
        pattern.extend(pcre::preg_quote(word, Some(b'#')));
        pattern.extend_from_slice(b"#iu");
        // preg_match() with the `u` modifier is false on a subject that is not valid UTF-8.
        let hit = |subject: &[u8]| {
            std::str::from_utf8(subject).is_ok()
                && matches!(pcre::preg_match(&pattern, subject), Ok(Some(_)))
        };
        if hit(author)
            || hit(email)
            || hit(url)
            || hit(comment)
            || hit(&comment_without_html)
            || hit(user_ip)
            || hit(user_agent)
        {
            return true;
        }
    }
    false
}

/// wp-includes/comment.php::privacy_ping_filter( $sites ).
pub fn privacy_ping_filter(sites: Value, blog_public: &Value) -> Value {
    if matches!(blog_public, Value::String(s) if s == b"0") {
        bytes("")
    } else {
        sites
    }
}

/// wp-includes/comment.php::wp_should_disable_pings_for_environment().
pub fn wp_should_disable_pings_for_environment<C: HookContext>(
    ctx: &mut C,
    environment_type: &[u8],
) -> Value {
    apply_filters(
        ctx,
        "wp_should_disable_pings_for_environment",
        Value::Bool(environment_type != b"production"),
        &[Value::String(environment_type.to_vec())],
    )
}

/// wp-includes/comment.php::wp_maybe_disable_xmlrpc_pingback_for_environment( $methods ).
pub fn wp_maybe_disable_xmlrpc_pingback_for_environment<C: HookContext>(
    ctx: &mut C,
    environment_type: &[u8],
    mut methods: PhpArray,
) -> PhpArray {
    if wp_should_disable_pings_for_environment(ctx, environment_type).to_bool() {
        methods.remove(&Key::from_bytes(b"pingback.ping".to_vec()));
    }
    methods
}

/// wp-includes/comment.php::wp_maybe_disable_trackback_for_environment().
///
/// Hooked to `pre_trackback_post`: when `wp_should_disable_pings_for_environment()`
/// returns truthy, returns `Some((1, "Trackbacks are disabled in non-production environments."))`
/// so `wp-trackback.php` sends `trackback_response( 1, ... )` and terminates.
pub fn wp_maybe_disable_trackback_for_environment<C: HookContext>(
    ctx: &mut C,
    environment_type: &[u8],
) -> Option<(i64, &'static str)> {
    if wp_should_disable_pings_for_environment(ctx, environment_type).to_bool() {
        Some((1, "Trackbacks are disabled in non-production environments."))
    } else {
        None
    }
}

/// wp-includes/comment.php::wp_cache_set_comments_last_changed().
pub fn wp_cache_set_comments_last_changed<C: HookContext>(
    ctx: &mut C,
    time: Vec<u8>,
    get_prev: impl FnOnce(&[u8]) -> Value,
    set_val: impl FnOnce(&[u8], Value),
) -> Vec<u8> {
    wp_cache_set_last_changed(ctx, b"comment", time, get_prev, set_val)
}

/// wp-includes/comment.php::wp_lazyload_comment_meta( array $comment_ids ).
pub fn wp_lazyload_comment_meta<C: LazyloaderContext>(ctx: &mut C, comment_ids: &[i64]) {
    if comment_ids.is_empty() {
        return;
    }
    let _ = MetadataLazyloader::queue_objects(ctx, "comment", comment_ids);
}

/// PHP numeric value of an argument used in arithmetic.
fn number(value: &Value) -> f64 {
    value.to_float()
}

/// wp-includes/comment.php::wp_throttle_comment_flood( $block, $time_lastcomment, $time_newcomment ).
pub fn wp_throttle_comment_flood(
    block: &Value,
    time_lastcomment: &Value,
    time_newcomment: &Value,
) -> Value {
    if block.to_bool() {
        return block.clone();
    }
    Value::Bool(number(time_newcomment) - number(time_lastcomment) < 15.0)
}

/// The array key PHP derives from a status value for `$comment_statuses[ $status ]`.
fn status_key(status: &Value) -> Option<Key> {
    match status {
        Value::Int(i) => Some(Key::Int(*i)),
        Value::String(s) => Some(Key::from_bytes(s.clone())),
        Value::Bool(b) => Some(Key::Int(i64::from(*b))),
        _ => None,
    }
}

/// wp-includes/comment.php::wp_transition_comment_status( $new_status, $old_status, $comment ).
/// `comment` is the `WP_Comment` object the actions receive.
pub fn wp_transition_comment_status<C: HookContext>(
    ctx: &mut C,
    new_status: &Value,
    old_status: &Value,
    comment: &Value,
) {
    let rename = |status: &Value| -> Value {
        match status_key(status) {
            Some(Key::Int(0)) => bytes("unapproved"),
            Some(Key::Int(1)) => bytes("approved"),
            Some(Key::String(ref s)) if s == b"hold" => bytes("unapproved"),
            Some(Key::String(ref s)) if s == b"approve" => bytes("approved"),
            _ => status.clone(),
        }
    };
    let new_status = rename(new_status);
    let old_status = rename(old_status);
    let (new_name, old_name) = (new_status.to_string_bytes(), old_status.to_string_bytes());
    let property = |name: &[u8]| match comment {
        Value::Object { properties, .. } => {
            properties.get_bytes(name).cloned().unwrap_or(Value::Null)
        }
        _ => Value::Null,
    };
    let name = |parts: &[&[u8]]| String::from_utf8_lossy(&parts.concat()).into_owned();
    if new_name != old_name {
        do_action(
            ctx,
            "transition_comment_status",
            &[new_status.clone(), old_status.clone(), comment.clone()],
        );
        do_action(
            ctx,
            &name(&[b"comment_", &old_name, b"_to_", &new_name]),
            std::slice::from_ref(comment),
        );
    }
    let comment_type = property(b"comment_type").to_string_bytes();
    do_action(
        ctx,
        &name(&[b"comment_", &new_name, b"_", &comment_type]),
        &[property(b"comment_ID"), comment.clone()],
    );
}

/// wp-includes/comment.php::_clear_modified_cache_on_transition_comment_status(
/// $new_status, $old_status ): the cache keys to delete from the `timeinfo` group.
pub fn modified_cache_keys_to_clear(new_status: &Value, old_status: &Value) -> Vec<&'static str> {
    let approved = |v: &Value| matches!(v, Value::String(s) if s == b"approved");
    if approved(new_status) || approved(old_status) {
        vec![
            "lastcommentmodified:server",
            "lastcommentmodified:gmt",
            "lastcommentmodified:blog",
        ]
    } else {
        Vec::new()
    }
}

/// The post columns the close-old-posts callbacks read.
#[derive(Clone, Debug)]
pub struct CloseCheckPost<'a> {
    pub post_type: &'a [u8],
    pub post_date_gmt: &'a [u8],
}

/// How many seconds `time() - strtotime( $post_date_gmt )` is (`strtotime`
/// false counts as 0).
fn seconds_since(now: i64, post_date_gmt: &[u8]) -> i64 {
    now - wprs_php::date::parse_mysql_gmt(post_date_gmt).unwrap_or(0)
}

fn in_close_post_types<C: HookContext>(ctx: &mut C, post_type: &[u8]) -> bool {
    let mut default = PhpArray::new();
    default.insert(Key::Int(0), bytes("post"));
    match apply_filters(
        ctx,
        "close_comments_for_post_types",
        Value::Array(default),
        &[],
    ) {
        Value::Array(types) => types
            .iter()
            .any(|(_, t)| matches!(t, Value::String(s) if s == post_type)),
        _ => false,
    }
}

/// wp-includes/comment.php::_close_comments_for_old_post( $open, $post_id ).
/// `now` is `time()`.
pub fn close_comments_for_old_post<C: HookContext>(
    ctx: &mut C,
    open: Value,
    post: &CloseCheckPost<'_>,
    close_comments_for_old_posts: &Value,
    close_comments_days_old: &Value,
    now: i64,
) -> Value {
    if !open.to_bool() || !close_comments_for_old_posts.to_bool() {
        return open;
    }
    let days_old = close_comments_days_old.to_int();
    if days_old == 0 {
        return open;
    }
    if !in_close_post_types(ctx, post.post_type) {
        return open;
    }
    if post.post_date_gmt == b"0000-00-00 00:00:00" {
        return open;
    }
    if seconds_since(now, post.post_date_gmt) > days_old.saturating_mul(86_400) {
        return Value::Bool(false);
    }
    open
}

/// wp-includes/comment.php::_close_comments_for_old_posts( $posts, $query ):
/// whether the first post's comment and ping status become `closed`.
pub fn close_comments_for_old_posts<C: HookContext>(
    ctx: &mut C,
    first_post: Option<&CloseCheckPost<'_>>,
    is_singular: bool,
    close_comments_for_old_posts: &Value,
    close_comments_days_old: &Value,
    now: i64,
) -> bool {
    let Some(post) = first_post else {
        return false;
    };
    if !is_singular || !close_comments_for_old_posts.to_bool() {
        return false;
    }
    if !in_close_post_types(ctx, post.post_type) {
        return false;
    }
    let days_old = close_comments_days_old.to_int();
    if days_old == 0 {
        return false;
    }
    seconds_since(now, post.post_date_gmt) > days_old.saturating_mul(86_400)
}

/// What `get_comment_pages_count()` reads besides the options.
pub struct CommentPagesInput<'a> {
    /// `$comments` (`None` is null).
    pub comments: Option<&'a [Value]>,
    /// `$per_page` (`None` is null).
    pub per_page: Option<i64>,
    /// `$threaded` (`None` is null).
    pub threaded: Option<&'a Value>,
    /// `$wp_query->max_num_comment_pages`.
    pub query_max_num_comment_pages: &'a Value,
    /// `$wp_query->comments`, each given as its `comment_parent`.
    pub query_comments: &'a [Value],
    /// `get_query_var( 'comments_per_page' )`.
    pub query_var_comments_per_page: &'a Value,
}

/// wp-includes/comment.php::get_comment_pages_count(); comments are given by
/// their `comment_parent` (what `Walker_Comment::get_number_of_root_elements` reads).
pub fn get_comment_pages_count(
    input: &CommentPagesInput<'_>,
    get_option: impl Fn(&str) -> Value,
) -> Value {
    if input.comments.is_none()
        && input.per_page.is_none()
        && input.threaded.is_none()
        && input.query_max_num_comment_pages.to_bool()
    {
        return input.query_max_num_comment_pages.clone();
    }
    let mut comments = input.comments.unwrap_or(&[]);
    if comments.is_empty() && !input.query_comments.is_empty() {
        comments = input.query_comments;
    }
    if comments.is_empty() {
        return Value::Int(0);
    }
    if !get_option("page_comments").to_bool() {
        return Value::Int(1);
    }
    let mut per_page = input
        .per_page
        .unwrap_or_else(|| input.query_var_comments_per_page.to_int());
    if per_page == 0 {
        per_page = get_option("comments_per_page").to_int();
    }
    if per_page == 0 {
        return Value::Int(1);
    }
    let threaded = match input.threaded {
        Some(v) => v.to_bool(),
        None => get_option("thread_comments").to_bool(),
    };
    let total = if threaded {
        comments.iter().filter(|c| !c.to_bool()).count()
    } else {
        comments.len()
    };
    Value::Int((total as f64 / per_page as f64).ceil() as i64)
}

/// wp-includes/comment.php::wp_maybe_disable_outgoing_pings_for_environment():
/// outside production the pingback, trackback and generic ping callbacks leave
/// `do_all_pings`.
pub fn wp_maybe_disable_outgoing_pings_for_environment<C: HookContext>(
    ctx: &mut C,
    environment_type: &[u8],
) {
    if wp_should_disable_pings_for_environment(ctx, environment_type).to_bool() {
        for callback in ["do_all_pingbacks", "do_all_trackbacks", "generic_ping"] {
            ctx.hooks().remove_action("do_all_pings", callback, 10);
        }
    }
}

/// The static state of `wp_defer_comment_counting()` and `wp_update_comment_count()`.
#[derive(Clone, Debug, Default)]
pub struct CommentCounting {
    defer: bool,
    deferred: Vec<Value>,
}

/// wp-includes/comment.php::wp_defer_comment_counting( $defer ): `None` is a
/// non-boolean argument. `update_now` is `wp_update_comment_count_now()`.
pub fn wp_defer_comment_counting(
    state: &mut CommentCounting,
    defer: Option<bool>,
    update_now: &mut dyn FnMut(&Value) -> bool,
) -> bool {
    if let Some(defer) = defer {
        state.defer = defer;
        if !defer {
            wp_update_comment_count(state, &Value::Null, true, update_now);
        }
    }
    state.defer
}

/// wp-includes/comment.php::wp_update_comment_count( $post_id, $do_deferred ).
pub fn wp_update_comment_count(
    state: &mut CommentCounting,
    post_id: &Value,
    do_deferred: bool,
    update_now: &mut dyn FnMut(&Value) -> bool,
) -> Value {
    if !post_id.to_bool() && !do_deferred {
        return Value::Bool(false);
    }
    if do_deferred {
        let mut unique: Vec<Value> = Vec::new();
        for id in std::mem::take(&mut state.deferred) {
            if !unique
                .iter()
                .any(|u| u.to_string_bytes() == id.to_string_bytes())
            {
                unique.push(id);
            }
        }
        for id in unique {
            update_now(&id);
        }
    }
    if state.defer {
        state.deferred.push(post_id.clone());
        Value::Bool(true)
    } else if post_id.to_bool() {
        Value::Bool(update_now(post_id))
    } else {
        Value::Null
    }
}

/// What `wp_check_comment_flood()` reads besides its hooks: the caller's
/// capability and the `comment_date_gmt` its database query returned.
pub struct FloodCheck<'a> {
    /// `$is_flood`.
    pub is_flood: &'a Value,
    /// `current_user_can( 'manage_options' ) || current_user_can( 'moderate_comments' )`.
    pub can_moderate: bool,
    /// `$avoid_die`.
    pub avoid_die: bool,
    /// `$date`, the new comment's `comment_date`.
    pub date: &'a [u8],
    /// The `comment_date_gmt` of the author's latest comment in the past hour.
    pub lasttime: Option<&'a [u8]>,
}

/// `wp_die( $comment_flood_message, 429 )` after a flood.
#[derive(Clone, Debug, PartialEq)]
pub struct FloodDie {
    pub message: Value,
}

/// wp-includes/comment.php::wp_check_comment_flood(), with the database read done by the
/// caller and the site timezone UTC (`mysql2date( 'U', ... )`).
pub fn wp_check_comment_flood<C: HookContext>(
    ctx: &mut C,
    check: &FloodCheck<'_>,
) -> Result<Value, FloodDie> {
    if matches!(check.is_flood, Value::Bool(true)) {
        return Ok(check.is_flood.clone());
    }
    if check.can_moderate {
        return Ok(Value::Bool(false));
    }
    if let Some(lasttime) = check.lasttime
        && !empty_string(lasttime)
    {
        let last = Value::Int(wprs_php::date::parse_mysql_gmt(lasttime).unwrap_or(0));
        let new = Value::Int(wprs_php::date::parse_mysql_gmt(check.date).unwrap_or(0));
        let flood_die = apply_filters(
            ctx,
            "comment_flood_filter",
            Value::Bool(false),
            &[last.clone(), new.clone()],
        );
        if flood_die.to_bool() {
            do_action(ctx, "comment_flood_trigger", &[last, new]);
            if check.avoid_die {
                return Ok(Value::Bool(true));
            }
            let message = apply_filters(
                ctx,
                "comment_flood_message",
                bytes("You are posting comments too quickly. Slow down."),
                &[],
            );
            return Err(FloodDie { message });
        }
    }
    Ok(Value::Bool(false))
}

/// wp-includes/comment.php::check_comment_flood_db(): hooks `wp_check_comment_flood`
/// on `wp_is_comment_flood` (priority 10, 5 arguments). The callback itself is
/// evaluated by `wp_check_comment_flood` where the database is at hand, so the
/// registered entry passes the filtered value through.
pub fn check_comment_flood_db<C: HookContext + 'static>(ctx: &mut C) {
    ctx.hooks().add(
        "wp_is_comment_flood",
        "wp_check_comment_flood",
        10,
        Callback {
            function: Arc::new(|_: &mut C, args| args.first().cloned().unwrap_or(Value::Null)),
            accepted_args: 5,
        },
    );
}

/// wp-includes/comment.php::wp_create_initial_comment_meta(): registers
/// `_wp_note_status` for comments. The `auth_callback` is a Closure
/// (`current_user_can( 'edit_comment', $object_id )`); its auth filter is part of
/// the capability registry's default hooks, so `register_meta` attaches nothing
/// for the closure marker here.
pub fn wp_create_initial_comment_meta<C: MetaApiContext + 'static>(ctx: &mut C) {
    let mut values = PhpArray::new();
    values.insert(Key::Int(0), bytes("resolved"));
    values.insert(Key::Int(1), bytes("reopen"));
    let mut schema = PhpArray::new();
    put(&mut schema, "type", bytes("string"));
    put(&mut schema, "enum", Value::Array(values));
    let mut show_in_rest = PhpArray::new();
    put(&mut show_in_rest, "schema", Value::Array(schema));
    let mut args = PhpArray::new();
    put(&mut args, "type", bytes("string"));
    put(&mut args, "description", bytes("Note resolution status"));
    put(&mut args, "single", Value::Bool(true));
    put(&mut args, "show_in_rest", Value::Array(show_in_rest));
    put(
        &mut args,
        "auth_callback",
        Value::Object {
            class: "Closure".to_owned(),
            properties: PhpArray::new(),
        },
    );
    register_meta(
        ctx,
        "comment",
        "_wp_note_status",
        Value::Array(args),
        false,
        Value::Null,
        false,
    );
}
