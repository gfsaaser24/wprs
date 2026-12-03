//! comment-template.php for classic templates: comments_template(),
//! have_comments(), get_comments_number(), wp_list_comments() with
//! Walker_Comment's html5 markup, and comment_form( $args ).
use super::{echo, take_hook_error};
use crate::comments::{self as c, Thread};
use crate::{ThemeContext, ThemeError};
use wprs_feeds::content;
use wprs_hooks::apply_filters;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::Row;

fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

/// `$wp_query->comments` as comments_template() set it.
#[derive(Default)]
pub struct CommentsState {
    pub(crate) threads: Option<Vec<Thread>>,
    pub(crate) max_pages: i64,
}

impl std::fmt::Debug for CommentsState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommentsState")
            .field("loaded", &self.threads.is_some())
            .field("max_pages", &self.max_pages)
            .finish()
    }
}

fn count(threads: &[Thread]) -> usize {
    threads.iter().map(|t| 1 + count(&t.children)).sum()
}

/// comments_template( '/comments.php' ): queries the post's comments and
/// includes the theme's comments.php.
pub fn comments_template<C: ThemeContext + 'static>(ctx: &mut C) -> Result<(), ThemeError> {
    let main = super::conditional::main_query(ctx)?;
    let Some(post) = ctx.feed_state().post.clone() else {
        return Ok(());
    };
    if !(main.flags.is_single || main.flags.is_page) {
        return Ok(());
    }
    let vars = c::build_query_vars(ctx, Some(&post))?;
    let mut top_level_args = PhpArray::new();
    top_level_args.insert(Key::from_bytes(b"count".to_vec()), Value::Bool(true));
    top_level_args.insert(Key::from_bytes(b"orderby".to_vec()), Value::Bool(false));
    top_level_args.insert(Key::from_bytes(b"post_id".to_vec()), Value::Int(vars.post));
    top_level_args.insert(
        Key::from_bytes(b"status".to_vec()),
        Value::String(b"approve".to_vec()),
    );
    let _ = apply_filters(
        ctx,
        "comments_template_top_level_query_args",
        Value::Array(top_level_args),
        &[],
    );
    take_hook_error(ctx)?;
    let mut query_args = PhpArray::new();
    query_args.insert(
        Key::from_bytes(b"orderby".to_vec()),
        Value::String(b"comment_date_gmt".to_vec()),
    );
    query_args.insert(
        Key::from_bytes(b"order".to_vec()),
        Value::String(b"ASC".to_vec()),
    );
    query_args.insert(
        Key::from_bytes(b"status".to_vec()),
        Value::String(b"approve".to_vec()),
    );
    query_args.insert(Key::from_bytes(b"post_id".to_vec()), Value::Int(vars.post));
    let _ = apply_filters(
        ctx,
        "comments_template_query_args",
        Value::Array(query_args),
        &[],
    );
    take_hook_error(ctx)?;
    let threads = c::query_comments(ctx, &vars)?;
    let max_pages = if vars.number != 0 {
        c::max_num_pages(ctx, &vars)?
    } else {
        0
    };
    let mut comments_arr = PhpArray::new();
    fn push_threads(arr: &mut PhpArray, threads: &[Thread], idx: &mut i64) {
        for t in threads {
            arr.insert(Key::Int(*idx), c::comment_value(&t.comment));
            *idx += 1;
            push_threads(arr, &t.children, idx);
        }
    }
    let mut idx = 0;
    push_threads(&mut comments_arr, &threads, &mut idx);
    let _ = apply_filters(
        ctx,
        "comments_array",
        Value::Array(comments_arr),
        &[Value::Int(vars.post)],
    );
    take_hook_error(ctx)?;
    // set_query_var( 'cpage', ... ) when the request has no comment page and
    // the comments span several pages.
    let cpage = main
        .vars
        .get(&Key::from_bytes(b"cpage".to_vec()))
        .cloned()
        .unwrap_or(Value::String(Vec::new()));
    if cpage == Value::String(Vec::new()) && max_pages > 1 {
        // set_query_var( 'cpage', ... ); get_comment_pages_count() returns
        // max_num_comment_pages for the loaded comments.
        let newest = c::option(ctx, "default_comments_page")? == Value::String(b"newest".to_vec());
        let page = if newest { max_pages } else { 1 };
        if let Some(main) = ctx.theme_state().main.as_mut() {
            main.vars
                .insert(Key::from_bytes(b"cpage".to_vec()), Value::Int(page));
        }
    }
    ctx.theme_state().classic.comments = CommentsState {
        threads: Some(threads),
        max_pages,
    };
    let Some(active) = super::active(ctx)? else {
        let theme_template = b"/comments.php".to_vec();
        let _ = apply_filters(ctx, "comments_template", Value::String(theme_template), &[]);
        take_hook_error(ctx)?;
        return Ok(());
    };
    // The stylesheet's comments.php, then the template's.
    let name = b"comments.php".to_vec();
    let mut located = None;
    for theme in [active.stylesheet, active.template] {
        let candidate = super::Located::Theme {
            theme: theme.stylesheet(),
            name: name.clone(),
        };
        let path = candidate.path(ctx);
        if super::resolve_path(ctx, active, &path)?.is_some() {
            located = Some(candidate);
            break;
        }
    }
    let default_path = located
        .as_ref()
        .map(|l| l.path(ctx))
        .unwrap_or_else(|| b"/comments.php".to_vec());
    let _ = apply_filters(ctx, "comments_template", Value::String(default_path), &[]);
    take_hook_error(ctx)?;
    let Some(located) = located else {
        return unsupported("theme-compat/comments.php");
    };
    super::include(ctx, active, &located, false, &PhpArray::new())
}

/// have_comments().
pub fn have_comments<C: ThemeContext>(ctx: &mut C) -> bool {
    ctx.theme_state()
        .classic
        .comments
        .threads
        .as_ref()
        .is_some_and(|t| !t.is_empty())
}

/// get_comments_number() for the global post, as PHP returns it (a numeric
/// string unless a filter changed its type).
pub fn get_comments_number<C: ThemeContext>(ctx: &mut C) -> Result<Value, ThemeError> {
    let post = ctx.feed_state().post.clone();
    let number = c::get_comments_number(ctx, post.as_ref())?;
    take_hook_error(ctx)?;
    Ok(number)
}

/// comments_open() for the global post.
pub fn comments_open<C: ThemeContext>(ctx: &mut C) -> Result<bool, ThemeError> {
    super::conditional::comments_open(ctx)
}

/// get_comment_author_link( $comment ).
pub(crate) fn comment_author_link<C: ThemeContext>(
    ctx: &mut C,
    comment: &Row,
) -> Result<Vec<u8>, ThemeError> {
    let url = c::comment_author_url(ctx, comment)?;
    let author = c::comment_author(ctx, comment)?;
    let link = if url.is_empty() || url == b"0" || url == b"http://" {
        author.clone()
    } else {
        c::require_unhooked(ctx, &["comment_author_link_rel", "wp_internal_hosts"])?;
        let home = content::home_url(ctx, b"")?;
        let host = |u: &[u8]| -> Vec<u8> {
            let rest = u
                .strip_prefix(b"https://")
                .or_else(|| u.strip_prefix(b"http://"))
                .unwrap_or(u);
            rest.iter()
                .take_while(|b| !matches!(b, b'/' | b'?' | b'#' | b':'))
                .map(u8::to_ascii_lowercase)
                .collect()
        };
        let internal = host(&url) == host(&home);
        let rel: &[u8] = if internal {
            b"ugc"
        } else {
            b"ugc external nofollow"
        };
        [
            b"<a href=\"".as_slice(),
            &url,
            b"\" class=\"url\" rel=\"",
            rel,
            b"\">",
            &author,
            b"</a>",
        ]
        .concat()
    };
    let id = c::field(comment, "comment_ID");
    c::filter_string(
        ctx,
        "get_comment_author_link",
        &link,
        &[c::text(&author), c::text(&id)],
    )
}

/// edit_comment_link( $text, $before, $after ) for a comment.
pub fn edit_comment_link<C: ThemeContext>(
    ctx: &mut C,
    comment: &Row,
    text: &[u8],
    before: &[u8],
    after: &[u8],
) -> Result<(), ThemeError> {
    let id = c::int(&c::field(comment, "comment_ID"));
    if !ctx.theme_can("edit_comment", &[Value::Int(id)])? {
        return Ok(());
    }
    // get_edit_comment_link( $comment ) in the display context.
    let mut location = super::post::admin_url(ctx, "comment.php?action=editcomment&amp;c=")?;
    location.extend(id.to_string().as_bytes());
    let location = apply_filters(
        ctx,
        "get_edit_comment_link",
        Value::String(location),
        &[Value::Int(id), Value::String(b"display".to_vec())],
    );
    take_hook_error(ctx)?;
    let Value::String(location) = location else {
        return unsupported("non-string get_edit_comment_link results");
    };
    let href = content::esc_url(ctx, &location)?;
    let link = [
        b"<a class=\"comment-edit-link\" href=\"".as_slice(),
        &href,
        b"\">",
        text,
        b"</a>",
    ]
    .concat();
    let link = apply_filters(
        ctx,
        "edit_comment_link",
        Value::String(link),
        &[Value::Int(id), Value::String(text.to_vec())],
    );
    take_hook_error(ctx)?;
    let Value::String(link) = link else {
        return unsupported("non-string edit_comment_link results");
    };
    echo(ctx, [before, link.as_slice(), after].concat());
    Ok(())
}

/// wp_list_comments( array( 'avatar_size' => ..., 'style' => 'ol',
/// 'short_ping' => ... ) ) over the comments comments_template() loaded.
pub fn wp_list_comments<C: ThemeContext>(
    ctx: &mut C,
    avatar_size: i64,
    short_ping: bool,
) -> Result<(), ThemeError> {
    let mut args = PhpArray::new();
    args.insert(
        Key::from_bytes(b"avatar_size".to_vec()),
        Value::Int(avatar_size),
    );
    args.insert(
        Key::from_bytes(b"style".to_vec()),
        Value::String(b"ol".to_vec()),
    );
    args.insert(
        Key::from_bytes(b"short_ping".to_vec()),
        Value::Bool(short_ping),
    );
    super::comment_walker::wp_list_comments_args(ctx, &Value::Array(args), None)?;
    Ok(())
}

/// the_comments_pagination( $args ) with `mid_size`, `prev_text`,
/// `next_text` and `before_page_number`.
pub fn the_comments_pagination<C: ThemeContext>(
    ctx: &mut C,
    mid_size: i64,
    prev_text: &[u8],
    next_text: &[u8],
    before_page_number: &[u8],
) -> Result<(), ThemeError> {
    let main = super::conditional::main_query(ctx)?;
    if !main.flags.is_singular {
        return Ok(());
    }
    c::require_unhooked(ctx, &["navigation_markup_template"])?;
    let page = main
        .vars
        .get(&Key::from_bytes(b"cpage".to_vec()))
        .map_or(0, Value::to_int);
    let page = if page == 0 { 1 } else { page };
    let max_page = ctx.theme_state().classic.comments.max_pages;
    let Some(post) = ctx.feed_state().post.clone() else {
        return Ok(());
    };
    let base = c::comments_pagination_base(ctx, &post)?;
    let links = crate::query_loop::paginate_links(
        ctx,
        &base,
        b"",
        max_page,
        page,
        Some(mid_size),
        Vec::new(),
        &crate::query_loop::Paginate {
            prev_next: Some((prev_text, next_text)),
            before_page_number,
            after_page_number: b"",
            add_fragment: b"#comments",
        },
    )?;
    let Some(links) = links.filter(|l| !l.is_empty()) else {
        return Ok(());
    };
    echo(
        ctx,
        [
            b"\n\t<nav class=\"navigation comments-pagination\" aria-label=\"Comments pagination\">\n\t\t<h2 class=\"screen-reader-text\">Comments pagination</h2>\n\t\t<div class=\"nav-links\">".as_slice(),
            &links,
            b"</div>\n\t</nav>",
        ]
        .concat(),
    );
    Ok(())
}

/// comment_form( $args ) for the global post.
pub fn comment_form<C: ThemeContext>(ctx: &mut C, args: PhpArray) -> Result<(), ThemeError> {
    let Some(post) = ctx.feed_state().post.clone() else {
        return Ok(());
    };
    let html = c::comment_form_with(ctx, &post, args, false)?;
    echo(ctx, html);
    Ok(())
}

/// The comment count `count()` of the loaded comments.
pub fn loaded_comment_count<C: ThemeContext>(ctx: &mut C) -> usize {
    ctx.theme_state()
        .classic
        .comments
        .threads
        .as_ref()
        .map_or(0, |t| count(t))
}
