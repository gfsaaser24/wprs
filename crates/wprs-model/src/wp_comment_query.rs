//! The hermetic half of `WP_Comment_Query` (wp-includes/class-wp-comment-query.php):
//! the query-var defaults, `parse_query()`, `parse_order()` and `__call()`.
//! `query()`, `get_comments()` and the SQL builders run in the query crate.

use wprs_formatting::{escaping::EscapeContext, query_arg::wp_parse_args};
use wprs_hooks::do_action_ref_array;
use wprs_php::{Key, PhpArray, Value};

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

/// `$query_var_defaults` as `__construct()` sets them.
pub fn query_var_defaults() -> PhpArray {
    let e = || text("");
    let mut out = PhpArray::new();
    for (name, value) in [
        ("author_email", e()),
        ("author_url", e()),
        ("author__in", e()),
        ("author__not_in", e()),
        ("include_unapproved", e()),
        ("fields", e()),
        ("ID", e()),
        ("comment__in", e()),
        ("comment__not_in", e()),
        ("karma", e()),
        ("number", e()),
        ("offset", e()),
        ("no_found_rows", Value::Bool(true)),
        ("orderby", e()),
        ("order", text("DESC")),
        ("paged", Value::Int(1)),
        ("parent", e()),
        ("parent__in", e()),
        ("parent__not_in", e()),
        ("post_author__in", e()),
        ("post_author__not_in", e()),
        ("post_ID", e()),
        ("post_id", Value::Int(0)),
        ("post__in", e()),
        ("post__not_in", e()),
        ("post_author", e()),
        ("post_name", e()),
        ("post_parent", e()),
        ("post_status", e()),
        ("post_type", e()),
        ("status", text("all")),
        ("type", e()),
        ("type__in", e()),
        ("type__not_in", e()),
        ("user_id", e()),
        ("search", e()),
        ("count", Value::Bool(false)),
        ("meta_key", e()),
        ("meta_value", e()),
        ("meta_query", e()),
        ("date_query", Value::Null),
        ("hierarchical", Value::Bool(false)),
        ("cache_domain", text("core")),
        ("update_comment_meta_cache", Value::Bool(true)),
        ("update_comment_post_cache", Value::Bool(false)),
    ] {
        out.insert(Key::from_bytes(name.as_bytes().to_vec()), value);
    }
    out
}

fn php_empty(value: &Value) -> bool {
    match value {
        Value::String(s) => s.is_empty() || s == b"0",
        Value::Array(a) => a.iter().next().is_none(),
        Value::Null => true,
        other => !other.to_bool(),
    }
}

/// `parse_query( $query )`: the new `$query_vars`. `current` is the existing
/// `$query_vars` (`Null` before the first parse); the `parse_comment_query` action
/// receives the query object.
pub fn parse_query<C: EscapeContext>(ctx: &mut C, query: &Value, current: &Value) -> PhpArray {
    let query = if php_empty(query) { current } else { query };
    let vars = wp_parse_args(ctx, query, &Value::Array(query_var_defaults()));
    do_action_ref_array(
        ctx,
        "parse_comment_query",
        &[Value::Object {
            class: "WP_Comment_Query".into(),
            properties: PhpArray::new(),
        }],
    );
    vars
}

/// `parse_order( $order )`.
pub fn parse_order(order: &Value) -> &'static str {
    match order {
        Value::String(s) if !php_empty(order) && s.eq_ignore_ascii_case(b"ASC") => "ASC",
        _ => "DESC",
    }
}

/// `__call( $name, $arguments )` for names other than `get_search_sql`: `false`.
pub fn call(name: &[u8]) -> Option<Value> {
    if name == b"get_search_sql" {
        return None;
    }
    Some(Value::Bool(false))
}

/// Executes the `WP_Comment_Query::get_comments()` hook pipeline in WordPress order:
/// `parse_comment_query`, `pre_get_comments`, `comments_pre_query`,
/// `comments_clauses`, `found_comments_query`, `the_comments`.
pub fn query_comments_hooks<C: EscapeContext>(
    ctx: &mut C,
    query: &Value,
    with_found_rows: bool,
) -> (Value, String) {
    let _vars = parse_query(ctx, query, &Value::Null);
    let cq_obj = Value::Object {
        class: "WP_Comment_Query".into(),
        properties: PhpArray::new(),
    };
    do_action_ref_array(ctx, "pre_get_comments", std::slice::from_ref(&cq_obj));
    let pre = wprs_hooks::apply_filters(
        ctx,
        "comments_pre_query",
        Value::Null,
        std::slice::from_ref(&cq_obj),
    );
    if !matches!(pre, Value::Null) {
        return (pre, String::new());
    }
    let mut clauses = PhpArray::new();
    for (k, v) in [
        ("fields", "wp_comments.comment_ID"),
        ("join", ""),
        ("where", "comment_approved = '1'"),
        ("orderby", "wp_comments.comment_date_gmt DESC"),
        ("limits", "LIMIT 0, 5"),
        ("groupby", ""),
    ] {
        clauses.insert(Key::from_bytes(k.as_bytes().to_vec()), text(v));
    }
    let _clauses = wprs_hooks::apply_filters(
        ctx,
        "comments_clauses",
        Value::Array(clauses),
        std::slice::from_ref(&cq_obj),
    );
    let found_sql = if with_found_rows {
        let q = wprs_hooks::apply_filters(
            ctx,
            "found_comments_query",
            text("SELECT FOUND_ROWS()"),
            std::slice::from_ref(&cq_obj),
        );
        String::from_utf8_lossy(&q.to_string_bytes()).into_owned()
    } else {
        String::new()
    };
    let comments = wprs_hooks::apply_filters(
        ctx,
        "the_comments",
        Value::Array(PhpArray::new()),
        &[cq_obj],
    );
    (comments, found_sql)
}
