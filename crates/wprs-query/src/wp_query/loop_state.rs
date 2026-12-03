//! The Loop: `WP_Query::have_posts`, `the_post`, `next_post`, `rewind_posts`,
//! `setup_postdata`, `generate_postdata`, `reset_postdata`, and the
//! `query.php` functions over them (`in_the_loop`, `wp_reset_postdata`,
//! `wp_reset_query`, `query_posts`). The query's loop counters live in
//! [`LoopState`]; the globals `setup_postdata()` writes live in [`Postdata`].

use wprs_hooks::{apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

use crate::{
    QueryContext, QueryError, Row,
    query_tags::{flag, get_query_var},
    wp_query::{WpQuery, get_queried_object, post_field},
};

#[derive(Debug, Clone)]
pub struct LoopState {
    pub current_post: i64,
    pub in_the_loop: bool,
    pub before_loop: bool,
    /// `$this->post`.
    pub post: Option<Row>,
    /// `$this->current_comment` and `$this->comment` (the comment ID).
    pub current_comment: i64,
    pub comment: Option<i64>,
}

impl Default for LoopState {
    fn default() -> Self {
        Self {
            current_post: -1,
            in_the_loop: false,
            before_loop: true,
            post: None,
            current_comment: -1,
            comment: None,
        }
    }
}

/// The globals `setup_postdata()` sets, and `$post`.
#[derive(Debug, Clone)]
pub struct Postdata {
    pub post: Option<Row>,
    pub id: Option<i64>,
    /// The author's user ID, or `None` for `false`.
    pub authordata: Option<i64>,
    pub currentday: Value,
    pub currentmonth: Value,
    pub page: Value,
    pub pages: Vec<Vec<u8>>,
    pub multipage: i64,
    pub more: i64,
    pub numpages: i64,
    pub set: bool,
}

impl Default for Postdata {
    fn default() -> Self {
        Self {
            post: None,
            id: None,
            authordata: None,
            currentday: Value::Null,
            currentmonth: Value::Null,
            page: Value::Null,
            pages: Vec::new(),
            multipage: 0,
            more: 0,
            numpages: 0,
            set: false,
        }
    }
}

/// `WP_Query::have_posts()`.
pub fn have_posts<C: QueryContext>(ctx: &mut C, query: &WpQuery, state: &mut LoopState) -> bool {
    if state.current_post + 1 < query.post_count {
        return true;
    } else if state.current_post + 1 == query.post_count && query.post_count > 0 {
        do_action(ctx, "loop_end", &[Value::Null]);
        rewind_posts(query, state);
    } else if query.post_count == 0 {
        state.before_loop = false;
        do_action(ctx, "loop_no_results", &[Value::Null]);
    }
    state.in_the_loop = false;
    false
}

/// `WP_Query::rewind_posts()`.
pub fn rewind_posts(query: &WpQuery, state: &mut LoopState) {
    state.current_post = -1;
    if query.post_count > 0 {
        state.post = query.posts.first().cloned();
    }
}

/// `WP_Query::next_post()`.
pub fn next_post(query: &WpQuery, state: &mut LoopState) -> Option<Row> {
    state.current_post += 1;
    state.post = usize::try_from(state.current_post)
        .ok()
        .and_then(|i| query.posts.get(i).cloned());
    state.post.clone()
}

/// `WP_Query::the_post()` for whole-post queries.
pub fn the_post<C: QueryContext>(
    ctx: &mut C,
    query: &WpQuery,
    state: &mut LoopState,
    data: &mut Postdata,
) -> Result<(), QueryError> {
    if !matches!(query.vars.get_bytes(b"fields"), Some(Value::String(f)) if f == b"all") {
        return Err(QueryError::Unsupported(
            "the_post for queries with a fields argument",
        ));
    }
    if !state.in_the_loop {
        crate::cache::update_post_author_caches(ctx, &query.posts)?;
    }
    state.in_the_loop = true;
    state.before_loop = false;
    if state.current_post == -1 {
        do_action(ctx, "loop_start", &[Value::Null]);
    }
    let post = next_post(query, state);
    data.post = post.clone();
    if let Some(post) = post {
        setup_postdata(ctx, query, data, &post)?;
    }
    Ok(())
}

/// `WP_Query::generate_postdata( $post )`: `None` is `false`.
pub fn generate_postdata<C: QueryContext>(
    ctx: &mut C,
    query: &WpQuery,
    post: &Row,
) -> Result<Postdata, QueryError> {
    let int = |name: &str| post_field(post, name).map_or(0, |v| Value::String(v.to_vec()).to_int());
    let id = int("ID");
    let author = int("post_author");
    let authordata = if author > 0 && crate::cache::get_user(ctx, author)?.is_some() {
        Some(author)
    } else {
        None
    };
    let mut currentday = Value::Bool(false);
    let mut currentmonth = Value::Bool(false);
    let post_date = post_field(post, "post_date").unwrap_or_default();
    if !post_date.is_empty() && post_date != b"0000-00-00 00:00:00" {
        let slice = |from: usize, len: usize| -> Vec<u8> {
            post_date
                .get(from..(from + len).min(post_date.len()))
                .unwrap_or_default()
                .to_vec()
        };
        let month = slice(5, 2);
        let mut day = slice(8, 2);
        day.push(b'.');
        day.extend_from_slice(&month);
        day.push(b'.');
        day.extend(slice(2, 2));
        currentmonth = Value::String(month);
        currentday = Value::String(day);
    }
    let mut page = get_query_var(
        query,
        &Value::String(b"page".to_vec()),
        &Value::String(Vec::new()),
    );
    if !page.to_bool() {
        page = Value::Int(1);
    }
    let main_page = {
        let queried = get_queried_object(ctx, query)?.1;
        queried == id && (flag(query, "is_page") || flag(query, "is_single"))
    };
    let mut more = if main_page || flag(query, "is_feed") {
        1
    } else {
        0
    };
    let mut content = post_field(post, "post_content")
        .unwrap_or_default()
        .to_vec();
    let marker: &[u8] = b"<!--nextpage-->";
    let pages: Vec<Vec<u8>> = if content.windows(marker.len()).any(|w| w == marker) {
        for (from, to) in [
            (&b"\n<!--nextpage-->\n"[..], &b"<!--nextpage-->"[..]),
            (b"\n<!--nextpage-->", b"<!--nextpage-->"),
            (b"<!--nextpage-->\n", b"<!--nextpage-->"),
            (b"<!-- wp:nextpage -->", b""),
            (b"<!-- /wp:nextpage -->", b""),
        ] {
            content = replace(&content, from, to);
        }
        if content.starts_with(marker) {
            content = content[15..].to_vec();
        }
        split(&content, marker)
    } else {
        vec![content]
    };
    let mut list = PhpArray::new();
    for (i, p) in pages.iter().enumerate() {
        list.insert(Key::Int(i as i64), Value::String(p.clone()));
    }
    let filtered = apply_filters(
        ctx,
        "content_pagination",
        Value::Array(list),
        &[Value::Null],
    );
    let pages: Vec<Vec<u8>> = match filtered {
        Value::Array(list) => list.iter().map(|(_, v)| v.to_string_bytes()).collect(),
        _ => Vec::new(),
    };
    let numpages = pages.len() as i64;
    let multipage = if numpages > 1 {
        if greater_than_one(&page) {
            more = 1;
        }
        1
    } else {
        0
    };
    Ok(Postdata {
        post: None,
        id: Some(id),
        authordata,
        currentday,
        currentmonth,
        page,
        pages,
        multipage,
        more,
        numpages,
        set: true,
    })
}

/// `$page > 1` for a number or numeric string; other strings compare with "1".
fn greater_than_one(page: &Value) -> bool {
    match page.numeric_value() {
        Some(n) => n.to_float() > 1.0,
        None => page.to_string_bytes().as_slice() > b"1".as_slice(),
    }
}

fn replace(subject: &[u8], search: &[u8], with: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(subject.len());
    let mut i = 0;
    while i < subject.len() {
        if subject[i..].starts_with(search) {
            out.extend_from_slice(with);
            i += search.len();
        } else {
            out.push(subject[i]);
            i += 1;
        }
    }
    out
}

fn split(subject: &[u8], separator: &[u8]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i + separator.len() <= subject.len() {
        if subject[i..].starts_with(separator) {
            out.push(subject[start..i].to_vec());
            i += separator.len();
            start = i;
        } else {
            i += 1;
        }
    }
    out.push(subject[start..].to_vec());
    out
}

/// `WP_Query::setup_postdata( $post )` for a post row: the globals it sets
/// and the `the_post` action.
pub fn setup_postdata<C: QueryContext>(
    ctx: &mut C,
    query: &WpQuery,
    data: &mut Postdata,
    post: &Row,
) -> Result<bool, QueryError> {
    let elements = generate_postdata(ctx, query, post)?;
    let keep = data.post.clone();
    *data = Postdata {
        post: keep,
        ..elements
    };
    do_action(ctx, "the_post", &[Value::Null, Value::Null]);
    Ok(true)
}

/// `WP_Query::reset_postdata()`.
pub fn reset_postdata<C: QueryContext>(
    ctx: &mut C,
    query: &WpQuery,
    state: &LoopState,
    data: &mut Postdata,
) -> Result<(), QueryError> {
    if let Some(post) = state.post.clone() {
        data.post = Some(post.clone());
        setup_postdata(ctx, query, data, &post)?;
    }
    Ok(())
}

/// `WP_Query::have_comments()`.
pub fn have_comments(query: &WpQuery, state: &mut LoopState) -> bool {
    let count = query.comments.len() as i64;
    if state.current_comment + 1 < count {
        return true;
    } else if state.current_comment + 1 == count {
        rewind_comments(query, state);
    }
    false
}

/// `WP_Query::rewind_comments()`.
pub fn rewind_comments(query: &WpQuery, state: &mut LoopState) {
    state.current_comment = -1;
    if !query.comments.is_empty() {
        state.comment = query.comments.first().copied();
    }
}

/// `WP_Query::next_comment()`: the comment ID.
pub fn next_comment(query: &WpQuery, state: &mut LoopState) -> Option<i64> {
    state.current_comment += 1;
    state.comment = usize::try_from(state.current_comment)
        .ok()
        .and_then(|i| query.comments.get(i).copied());
    state.comment
}

/// `WP_Query::the_comment()`: `$comment` becomes the next comment.
pub fn the_comment<C: QueryContext>(
    ctx: &mut C,
    query: &WpQuery,
    state: &mut LoopState,
    global_comment: &mut Option<i64>,
) {
    *global_comment = next_comment(query, state);
    if state.current_comment == 0 {
        do_action(ctx, "comment_loop_start", &[]);
    }
}
