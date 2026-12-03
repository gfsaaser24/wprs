//! blocks/latest-comments.php::render_block_core_latest_comments.
//!
//! Comment query filter callbacks, `widget_comments_args` callbacks,
//! date filter callbacks and translated locales refuse explicitly.
use crate::blocks::{escaped, wrapper};
use crate::comments::{
    comment_author, comment_author_url, comment_link, comment_value, field, filter_string,
    get_avatar, get_post, int, text,
};
use crate::widgets::{attributes, default_locale, get, require_unhooked, truthy, unsupported};
use crate::{ThemeContext, ThemeError};
use wprs_blocks::Block;
use wprs_feeds::{content, permalinks};
use wprs_hooks::apply_filters;
use wprs_php::{PhpArray, Value};
use wprs_query::Row;

/// get_comments( array( 'number' => $n, 'status' => 'approve',
/// 'post_status' => 'publish' ) ).
pub(crate) fn latest_comments<C: ThemeContext>(
    ctx: &mut C,
    number: i64,
) -> Result<Vec<Row>, ThemeError> {
    let prefix = ctx.table_prefix();
    let limits = if number > 0 {
        format!("LIMIT 0,{number}")
    } else {
        String::new()
    };
    let ids = ctx.query_column(&format!(
        "SELECT  {prefix}comments.comment_ID FROM {prefix}comments JOIN {prefix}posts ON {prefix}posts.ID = {prefix}comments.comment_post_ID WHERE ( comment_approved = '1' ) AND comment_type NOT IN ('note') AND  {prefix}posts.post_status IN ('publish') ORDER BY {prefix}comments.comment_date_gmt DESC {limits}"
    ))?;
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<i64> = ids.into_iter().map(|id| int(&id)).collect();
    let list = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    let rows = ctx.query_rows(&format!(
        "SELECT * FROM {prefix}comments WHERE comment_ID IN ({list})"
    ))?;
    Ok(ids
        .iter()
        .filter_map(|id| {
            rows.iter()
                .find(|row| int(&field(row, "comment_ID")) == *id)
                .cloned()
        })
        .collect())
}

/// get_comment_excerpt( $comment ).
fn comment_excerpt<C: ThemeContext>(
    ctx: &mut C,
    comment: &Row,
    protected: bool,
) -> Result<Vec<u8>, ThemeError> {
    let text_value = if protected {
        b"Password protected".to_vec()
    } else {
        let raw = content::replace(
            &content::replace(&field(comment, "comment_content"), b"\n", b" "),
            b"\r",
            b" ",
        );
        wprs_php::tags::strip_tags(&raw)
    };
    let length = apply_filters(ctx, "comment_excerpt_length", Value::Int(20), &[]).to_int();
    let excerpt =
        wprs_formatting::chars::wp_trim_words(ctx, &text_value, length, Some(b"&hellip;"))
            .map_err(|e| ThemeError::Unsupported(format!("wp_trim_words: {e:?}")))?;
    filter_string(
        ctx,
        "get_comment_excerpt",
        &excerpt,
        &[text(&field(comment, "comment_ID")), comment_value(comment)],
    )
}

fn wpautop(text: &[u8]) -> Result<Vec<u8>, ThemeError> {
    wprs_formatting::autop::wpautop(text, true)
        .map_err(|e| ThemeError::Unsupported(format!("wpautop: {e:?}")))
}

fn item<C: ThemeContext>(
    ctx: &mut C,
    comment: &Row,
    display_avatar: bool,
    display_date: bool,
    display_content: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    let mut out = b"<li class=\"wp-block-latest-comments__comment\">".to_vec();
    if display_avatar {
        out.extend(get_avatar(
            ctx,
            comment,
            48,
            b"",
            b"wp-block-latest-comments__comment-avatar",
        )?);
    }
    out.extend(b"<article><footer class=\"wp-block-latest-comments__comment-meta\">");
    let mut author_url = comment_author_url(ctx, comment)?;
    let user = int(&field(comment, "user_id"));
    if author_url.is_empty() && user != 0 {
        author_url = permalinks::get_author_posts_url(ctx, user, b"")?;
    }
    let author = comment_author(ctx, comment)?;
    let author_markup = if !author_url.is_empty() && author_url != b"0" {
        [
            b"<a class=\"wp-block-latest-comments__comment-author\" href=\"".as_slice(),
            &content::esc_url(ctx, &author_url)?,
            b"\">",
            &author,
            b"</a>",
        ]
        .concat()
    } else {
        [
            b"<span class=\"wp-block-latest-comments__comment-author\">".as_slice(),
            &author,
            b"</span>",
        ]
        .concat()
    };
    let post_id = int(&field(comment, "comment_post_ID"));
    let post = get_post(ctx, post_id)?;
    let link = comment_link(ctx, comment)?;
    let mut title = match &post {
        Some(post) => content::get_the_title(ctx, post)?,
        None => return unsupported("latest comment without a post"),
    };
    if title.is_empty() || title == b"0" {
        title = wprs_feeds::i18n::translate(ctx, "(no title)")?.into_bytes();
    }
    let mut post_link = Vec::new();
    post_link.extend(b"<a class=\"wp-block-latest-comments__comment-link\" href=\"");
    post_link.extend(content::esc_url(ctx, &link)?);
    post_link.extend(b"\">");
    post_link.extend(title);
    post_link.extend(b"</a>");
    let on_tpl = wprs_feeds::i18n::translate(ctx, "%1$s on %2$s")?;
    let author_str = String::from_utf8_lossy(&author_markup);
    let post_link_str = String::from_utf8_lossy(&post_link);
    out.extend(wprs_feeds::i18n::sprintf_str(&on_tpl, &[&author_str, &post_link_str]).as_bytes());
    if display_date {
        let date = crate::date::post_datetime(ctx, &field(comment, "comment_date"))?;
        let iso = crate::date::format(ctx, &date, "c")?;
        let pattern = crate::date::date_format(ctx)?;
        let local = crate::date::format(ctx, &date, &pattern)?;
        out.extend(b"<time datetime=\"");
        out.extend(escaped(ctx, iso.as_bytes())?);
        out.extend(b"\" class=\"wp-block-latest-comments__comment-date\">");
        out.extend(local.as_bytes());
        out.extend(b"</time>");
    }
    out.extend(b"</footer>");
    let protected = post
        .as_ref()
        .is_some_and(|post| content::post_password_required(ctx, post));
    match display_content {
        b"full" => {
            let text_value = if protected {
                b"Password protected".to_vec()
            } else {
                filter_string(
                    ctx,
                    "get_comment_text",
                    &field(comment, "comment_content"),
                    &[comment_value(comment), Value::Array(PhpArray::new())],
                )?
            };
            out.extend(b"<div class=\"wp-block-latest-comments__comment-excerpt\">");
            out.extend(wpautop(&text_value)?);
            out.extend(b"</div>");
        }
        b"excerpt" => {
            let excerpt = comment_excerpt(ctx, comment, protected)?;
            out.extend(b"<div class=\"wp-block-latest-comments__comment-excerpt\">");
            out.extend(wpautop(&excerpt)?);
            out.extend(b"</div>");
        }
        _ => {}
    }
    out.extend(b"</article></li>");
    Ok(out)
}

pub fn render<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<Vec<u8>, ThemeError> {
    default_locale(ctx)?;
    require_unhooked(
        ctx,
        &[
            "widget_comments_args",
            "get_comment",
            "pre_get_comments",
            "comments_pre_query",
            "comments_clauses",
            "the_comments",
            "parse_comment_query",
            "get_comment_date",
            "date_i18n",
            "wp_date",
        ],
    )?;
    let attrs = attributes(block)?;
    let display_content = match attrs.get(&crate::widgets::key("displayExcerpt")) {
        Some(value) if !matches!(value, Value::Null) => {
            if value.to_bool() {
                b"excerpt".to_vec()
            } else {
                b"none".to_vec()
            }
        }
        _ => match get(&attrs, "displayContent") {
            Value::String(s) => s,
            Value::Null => b"excerpt".to_vec(),
            _ => return unsupported("non-string latest comments displayContent"),
        },
    };
    let number = get(&attrs, "commentsToShow");
    if !matches!(number, Value::Int(_) | Value::Float(_) | Value::String(_)) {
        return unsupported("non-scalar latest comments commentsToShow");
    }
    let display_avatar = truthy(&attrs, "displayAvatar");
    let display_date = truthy(&attrs, "displayDate");
    // WP_Comment_Query absint()s the number.
    let comments = latest_comments(ctx, number.to_int().abs())?;
    let mut items = Vec::new();
    for comment in &comments {
        items.extend(item(
            ctx,
            comment,
            display_avatar,
            display_date,
            &display_content,
        )?);
    }
    let mut classes: Vec<&[u8]> = Vec::new();
    if display_avatar {
        classes.push(b"has-avatars");
    }
    if display_date {
        classes.push(b"has-dates");
    }
    if display_content != b"none" {
        classes.push(b"has-excerpts");
    }
    if comments.is_empty() {
        classes.push(b"no-comments");
    }
    let wrapper_attributes = wrapper(ctx, block, &classes.join(&b' '))?;
    if comments.is_empty() {
        return Ok(crate::blocks::wrap(
            "div",
            &wrapper_attributes,
            wprs_feeds::i18n::translate(ctx, "No comments to show.")?.as_bytes(),
        ));
    }
    Ok(crate::blocks::wrap("ol", &wrapper_attributes, &items))
}

/// The dynamic blocks this module renders (their render_callback).
pub(crate) fn renderers<C: crate::ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    use crate::blocks::Renderer;
    vec![Renderer::new(b"core/latest-comments", |ctx, block, _| {
        render(ctx, block)
    })]
}
