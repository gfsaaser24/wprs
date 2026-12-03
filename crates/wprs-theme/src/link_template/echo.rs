//! link-template.php: echoing link helpers for the global post and for terms
//! (permalink_anchor, the_shortlink, post_comments_feed_link, the_feed_link,
//! edit_term_link, edit_tag_link).

use crate::{ThemeContext, ThemeError};
use wprs_feeds::{content, permalinks};
use wprs_php::Value;
use wprs_query::Row;
use wprs_query::wp_query::post_id;

fn empty(text: &[u8]) -> bool {
    text.is_empty() || text == b"0"
}

fn echo<C: ThemeContext>(ctx: &mut C, bytes: Vec<u8>) {
    crate::classic::echo(ctx, bytes);
}

fn global_post<C: ThemeContext>(ctx: &mut C) -> Result<Row, ThemeError> {
    ctx.feed_state()
        .post
        .clone()
        .ok_or_else(|| ThemeError::Unsupported("link helpers without a global post".into()))
}

/// permalink_anchor( $mode ).
pub fn permalink_anchor<C: ThemeContext>(ctx: &mut C, mode: &str) -> Result<(), ThemeError> {
    let post = global_post(ctx)?;
    let id = post_id(&post);
    if mode.eq_ignore_ascii_case("title") {
        let title = wprs_formatting::slug::sanitize_title::<_, ()>(
            ctx,
            &content::field(&post, "post_title"),
            b"",
        )
        .map_err(|e| ThemeError::Unsupported(format!("sanitize_title: {e:?}")))?;
        echo(
            ctx,
            [
                b"<a id=\"".as_slice(),
                &title,
                format!("-{id}\"></a>").as_bytes(),
            ]
            .concat(),
        );
    } else {
        echo(ctx, format!("<a id=\"post-{id}\"></a>").into_bytes());
    }
    Ok(())
}

/// wp_get_shortlink( $post->ID ) in the `post` context.
fn shortlink<C: ThemeContext>(ctx: &mut C, post: &Row) -> Result<Vec<u8>, ThemeError> {
    let id = post_id(post);
    crate::page::wp_get_shortlink(ctx, id, "post", true, Some(post))
}

/// the_shortlink( $text, $title, $before, $after ).
pub fn the_shortlink<C: ThemeContext>(
    ctx: &mut C,
    text: &str,
    before: &str,
    after: &str,
) -> Result<(), ThemeError> {
    the_shortlink_with_title(ctx, text, "", before, after)
}

/// the_shortlink( $text, $title, $before, $after ) with explicit `$title`.
pub fn the_shortlink_with_title<C: ThemeContext>(
    ctx: &mut C,
    text: &str,
    title: &str,
    before: &str,
    after: &str,
) -> Result<(), ThemeError> {
    let post = global_post(ctx)?;
    let text = if empty(text.as_bytes()) {
        "This is the short link."
    } else {
        text
    };
    let shortlink = shortlink(ctx, &post)?;
    if !empty(&shortlink) {
        let href = content::esc_url(ctx, &shortlink)?;
        let link = [
            b"<a rel=\"shortlink\" href=\"".as_slice(),
            &href,
            b"\">",
            text.as_bytes(),
            b"</a>",
        ]
        .concat();
        let filtered = wprs_hooks::apply_filters(
            ctx,
            "the_shortlink",
            Value::String(link),
            &[
                Value::String(shortlink),
                Value::String(text.as_bytes().to_vec()),
                Value::String(title.as_bytes().to_vec()),
            ],
        );
        let link = match filtered {
            Value::String(s) => s,
            Value::Null | Value::Bool(false) => Vec::new(),
            other => other.to_string_bytes(),
        };
        echo(ctx, [before.as_bytes(), &link, after.as_bytes()].concat());
    }
    Ok(())
}

/// post_comments_feed_link( $link_text, $post_id, $feed ); a zero `post_id`
/// is the global post and an empty `feed` the default feed.
pub fn post_comments_feed_link<C: ThemeContext>(
    ctx: &mut C,
    link_text: &str,
    post_id_arg: i64,
    feed: &str,
) -> Result<(), ThemeError> {
    let post = if post_id_arg.abs() == 0 {
        ctx.feed_state().post.clone()
    } else {
        permalinks::post_row(ctx, post_id_arg.abs())?
    };
    let effective_feed = if empty(feed.as_bytes()) { "rss2" } else { feed };
    let url = match post {
        Some(post) => permalinks::get_post_comments_feed_link_for(ctx, &post, effective_feed)?,
        None => Vec::new(),
    };
    let link_text = if empty(link_text.as_bytes()) {
        "Comments Feed"
    } else {
        link_text
    };
    let href = content::esc_url(ctx, &url)?;
    let link = [
        b"<a href=\"".as_slice(),
        &href,
        b"\">",
        link_text.as_bytes(),
        b"</a>",
    ]
    .concat();
    let filtered = wprs_hooks::apply_filters(
        ctx,
        "post_comments_feed_link_html",
        Value::String(link),
        &[
            Value::Int(post_id_arg),
            Value::String(feed.as_bytes().to_vec()),
        ],
    )
    .to_string_bytes();
    echo(ctx, filtered);
    Ok(())
}

/// the_feed_link( $anchor, $feed ).
pub fn the_feed_link<C: ThemeContext>(
    ctx: &mut C,
    anchor: &str,
    feed: &str,
) -> Result<(), ThemeError> {
    let url = permalinks::get_feed_link(ctx, feed)?;
    let href = content::esc_url(ctx, &url)?;
    let link = [
        b"<a href=\"".as_slice(),
        &href,
        b"\">",
        anchor.as_bytes(),
        b"</a>",
    ]
    .concat();
    let filtered = wprs_hooks::apply_filters(
        ctx,
        "the_feed_link",
        Value::String(link),
        &[Value::String(feed.as_bytes().to_vec())],
    )
    .to_string_bytes();
    echo(ctx, filtered);
    Ok(())
}

/// edit_term_link( $link, $before, $after, $term_id, false ): the markup, or
/// None when the term is missing or not editable.
pub fn edit_term_link<C: ThemeContext>(
    ctx: &mut C,
    link: &str,
    before: &str,
    after: &str,
    term_id: i64,
) -> Result<Option<Vec<u8>>, ThemeError> {
    let Some(term) = permalinks::term_row(ctx, term_id, "")? else {
        return Ok(None);
    };
    let id = Value::String(content::field(&term, "term_id")).to_int();
    if !ctx.query_can("edit_term", &[Value::Int(id)])? {
        return Ok(None);
    }
    let link = if empty(link.as_bytes()) {
        "Edit This"
    } else {
        link
    };
    let taxonomy = String::from_utf8_lossy(&content::field(&term, "taxonomy")).into_owned();
    let href = permalinks::get_edit_term_link(ctx, id, &taxonomy)?.unwrap_or_default();
    let anchor = [
        b"<a href=\"",
        href.as_slice(),
        b"\">",
        link.as_bytes(),
        b"</a>",
    ]
    .concat();
    let filtered = wprs_hooks::apply_filters(
        ctx,
        "edit_term_link",
        Value::String(anchor),
        &[Value::Int(id)],
    )
    .to_string_bytes();
    Ok(Some(
        [before.as_bytes(), filtered.as_slice(), after.as_bytes()].concat(),
    ))
}

/// edit_term_link( ... ) with display: echo.
pub fn echo_edit_term_link<C: ThemeContext>(
    ctx: &mut C,
    link: &str,
    before: &str,
    after: &str,
    term_id: i64,
) -> Result<(), ThemeError> {
    if let Some(out) = edit_term_link(ctx, link, before, after, term_id)? {
        echo(ctx, out);
    }
    Ok(())
}

/// edit_tag_link( $link, $before, $after, $tag ).
pub fn edit_tag_link<C: ThemeContext>(
    ctx: &mut C,
    link: &str,
    before: &str,
    after: &str,
    term_id: i64,
) -> Result<(), ThemeError> {
    let inner = edit_term_link(ctx, link, "", "", term_id)?.unwrap_or_default();
    let filtered = wprs_hooks::apply_filters(ctx, "edit_tag_link", Value::String(inner), &[])
        .to_string_bytes();
    echo(
        ctx,
        [before.as_bytes(), filtered.as_slice(), after.as_bytes()].concat(),
    );
    Ok(())
}

/// wp_get_canonical_url( $post ): false (None) for unpublished posts.
pub fn wp_get_canonical_url<C: ThemeContext>(
    ctx: &mut C,
    post: &Row,
) -> Result<Option<Vec<u8>>, ThemeError> {
    if permalinks::get_post_status(ctx, post)? != b"publish" {
        return Ok(None);
    }
    let mut canonical = content::get_permalink(ctx, post)?;
    let main = crate::classic::conditional::main_query(ctx)?;
    let (_, queried_id) = wprs_query::wp_query::get_queried_object(ctx, &main)
        .map_err(|e| ThemeError::Unsupported(e.to_string()))?;
    if queried_id == post_id(post) {
        let var = |name: &str| {
            main.vars
                .get(&wprs_php::Key::from_bytes(name.as_bytes().to_vec()))
                .cloned()
                .unwrap_or(Value::Int(0))
        };
        let page = var("page").to_int();
        if page >= 2 {
            if crate::page::option(ctx, "permalink_structure")?.is_empty() {
                canonical = wprs_formatting::query_arg::add_query_arg(
                    ctx,
                    &[(b"page".to_vec(), Value::Int(page))],
                    &canonical,
                )
                .map_err(|e| ThemeError::Unsupported(e.0.into()))?;
            } else {
                let tail = permalinks::user_trailingslashit(
                    ctx,
                    page.to_string().into_bytes(),
                    "single_paged",
                )?;
                canonical = permalinks::trailingslashit(canonical);
                canonical.extend(tail);
            }
        }
        let cpage = var("cpage");
        if cpage.to_bool() {
            canonical = crate::comments::comments_pagenum_link_for(ctx, post, cpage.to_int(), 0)?;
        }
    }
    let filtered = wprs_hooks::apply_filters(
        ctx,
        "get_canonical_url",
        Value::String(canonical),
        &[content::post_value(post)],
    );
    match filtered {
        Value::Bool(false) | Value::Null => Ok(None),
        other => Ok(Some(other.to_string_bytes())),
    }
}
