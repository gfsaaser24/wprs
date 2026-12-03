//! comment-template.php tags that return or print one field of a comment:
//! `get_comment_ID`, `comment_ID`, `get_comment_author_IP`, `comment_author_IP`,
//! `get_comment_author_email`, `comment_author_email`,
//! `get_comment_author_email_link`, `comment_author_email_link`,
//! `get_comment_author_url_link`, `comment_author_url_link`, `comment_author_url`,
//! `comment_author`, `get_comment_author_link`, `comment_author_link`,
//! `comment_type`, `comment_date` and `pings_open`.
//!
//! Each takes the comment (or post) row PHP would resolve with `get_comment()`
//! from its argument or the global `$comment`; the echoing tags append to the
//! innermost output buffer.
use crate::classic::echo;
use crate::comments::{self as c, comment_value, esc_html, field, filter, filter_string, text};
use crate::{ThemeContext, ThemeError};
use std::sync::Arc;
use wprs_feeds::content;
use wprs_formatting::strings::{Mt19937, antispambot_seeded};
use wprs_hooks::{Callback, Registry, apply_filters};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::{Row, wp_query::post_id};

/// The generator `antispambot()` draws from (`mt_rand()`), seeded on first use
/// as PHP seeds it, or explicitly with [`seed_rng`].
#[derive(Default)]
pub struct CommentRng(Option<Mt19937>);

impl std::fmt::Debug for CommentRng {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CommentRng")
    }
}

/// `mt_srand( $seed )`.
pub fn seed_rng<C: ThemeContext>(ctx: &mut C, seed: u32) {
    ctx.theme_state().features.get_mut::<CommentRng>().0 = Some(Mt19937::new(seed));
}

fn antispambot_cb<C: ThemeContext>(ctx: &mut C, args: &[Value]) -> Value {
    let email = args.first().map(Value::to_string_bytes).unwrap_or_default();
    let state = ctx.theme_state().features.get_mut::<CommentRng>();
    let rng = state.0.get_or_insert_with(|| {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos() ^ (d.as_secs() as u32));
        Mt19937::new(nanos)
    });
    Value::String(antispambot_seeded(&email, 0, rng))
}

/// default-filters.php: `add_filter( 'comment_email', 'antispambot' )`.
pub fn register_defaults<C: ThemeContext + 'static>(registry: &mut Registry<C>) {
    registry.add(
        "comment_email",
        "antispambot",
        10,
        Callback {
            function: Arc::new(antispambot_cb::<C>),
            accepted_args: 1,
        },
    );
}

/// PHP `empty()` for a string field: `''` and `'0'`.
fn empty(value: &[u8]) -> bool {
    value.is_empty() || value == b"0"
}

fn replace_all(haystack: &[u8], needle: &[u8], with: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(haystack.len());
    let mut at = 0;
    while at < haystack.len() {
        if haystack[at..].starts_with(needle) {
            out.extend_from_slice(with);
            at += needle.len();
        } else {
            out.push(haystack[at]);
            at += 1;
        }
    }
    out
}

fn id_arg(comment: &Row) -> Value {
    text(&field(comment, "comment_ID"))
}

/// get_comment_excerpt( $comment ).
pub fn get_comment_excerpt<C: ThemeContext>(
    ctx: &mut C,
    comment: &Row,
) -> Result<Vec<u8>, ThemeError> {
    let post_id_val = c::int(&field(comment, "comment_post_ID"));
    let protected = match c::get_post(ctx, post_id_val)? {
        Some(post) => content::post_password_required(ctx, &post),
        None => false,
    };
    let text_value = if protected {
        b"Password protected".to_vec()
    } else {
        let raw = replace_all(
            &replace_all(&field(comment, "comment_content"), b"\n", b" "),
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
        &[id_arg(comment), comment_value(comment)],
    )
}

/// comment_excerpt( $comment ).
pub fn comment_excerpt<C: ThemeContext>(ctx: &mut C, comment: &Row) -> Result<(), ThemeError> {
    let excerpt = get_comment_excerpt(ctx, comment)?;
    let filtered = filter_string(ctx, "comment_excerpt", &excerpt, &[id_arg(comment)])?;
    echo(ctx, filtered);
    Ok(())
}

/// get_comment_ID().
pub fn get_comment_id<C: ThemeContext>(ctx: &mut C, comment: &Row) -> Result<Vec<u8>, ThemeError> {
    let mut id = field(comment, "comment_ID");
    if empty(&id) {
        id = b"0".to_vec();
    }
    filter_string(ctx, "get_comment_ID", &id, &[comment_value(comment)])
}

/// comment_ID().
pub fn comment_id<C: ThemeContext>(ctx: &mut C, comment: &Row) -> Result<(), ThemeError> {
    let id = get_comment_id(ctx, comment)?;
    echo(ctx, id);
    Ok(())
}

/// get_comment_author_IP().
pub fn get_comment_author_ip<C: ThemeContext>(
    ctx: &mut C,
    comment: &Row,
) -> Result<Vec<u8>, ThemeError> {
    filter_string(
        ctx,
        "get_comment_author_IP",
        &field(comment, "comment_author_IP"),
        &[id_arg(comment), comment_value(comment)],
    )
}

/// comment_author_IP().
pub fn comment_author_ip<C: ThemeContext>(ctx: &mut C, comment: &Row) -> Result<(), ThemeError> {
    let ip = get_comment_author_ip(ctx, comment)?;
    let escaped = esc_html(ctx, &ip)?;
    echo(ctx, escaped);
    Ok(())
}

/// get_comment_author_email().
pub fn get_comment_author_email<C: ThemeContext>(
    ctx: &mut C,
    comment: &Row,
) -> Result<Vec<u8>, ThemeError> {
    filter_string(
        ctx,
        "get_comment_author_email",
        &field(comment, "comment_author_email"),
        &[id_arg(comment), comment_value(comment)],
    )
}

/// comment_author_email().
pub fn comment_author_email<C: ThemeContext>(ctx: &mut C, comment: &Row) -> Result<(), ThemeError> {
    let email = get_comment_author_email(ctx, comment)?;
    let filtered = filter_string(ctx, "author_email", &email, &[id_arg(comment)])?;
    echo(ctx, filtered);
    Ok(())
}

/// get_comment_author_email_link( $link_text, $before, $after, $comment ).
pub fn get_comment_author_email_link<C: ThemeContext>(
    ctx: &mut C,
    link_text: &[u8],
    before: &[u8],
    after: &[u8],
    comment: &Row,
) -> Result<Vec<u8>, ThemeError> {
    let email = filter_string(
        ctx,
        "comment_email",
        &field(comment, "comment_author_email"),
        &[comment_value(comment)],
    )?;
    if empty(&email) || email == b"@" {
        return Ok(Vec::new());
    }
    let display = if link_text.is_empty() {
        &email[..]
    } else {
        link_text
    };
    let mut mailto = b"mailto:".to_vec();
    mailto.extend_from_slice(&email);
    let href = content::esc_url(ctx, &mailto)?;
    let label = esc_html(ctx, display)?;
    let mut link = before.to_vec();
    link.extend_from_slice(b"<a href=\"");
    link.extend_from_slice(&href);
    link.extend_from_slice(b"\">");
    link.extend_from_slice(&label);
    link.extend_from_slice(b"</a>");
    link.extend_from_slice(after);
    Ok(link)
}

/// comment_author_email_link( $link_text, $before, $after, $comment ).
pub fn comment_author_email_link<C: ThemeContext>(
    ctx: &mut C,
    link_text: &[u8],
    before: &[u8],
    after: &[u8],
    comment: &Row,
) -> Result<(), ThemeError> {
    let link = get_comment_author_email_link(ctx, link_text, before, after, comment)?;
    if !empty(&link) {
        echo(ctx, link);
    }
    Ok(())
}

/// get_comment_author_url_link( $link_text, $before, $after, $comment ).
pub fn get_comment_author_url_link<C: ThemeContext>(
    ctx: &mut C,
    link_text: &[u8],
    before: &[u8],
    after: &[u8],
    comment: &Row,
) -> Result<Vec<u8>, ThemeError> {
    let url = c::comment_author_url(ctx, comment)?;
    let display = if link_text.is_empty() {
        &url[..]
    } else {
        link_text
    };
    let display = replace_all(display, b"http://www.", b"");
    let mut display = replace_all(&display, b"http://", b"");
    if display.ends_with(b"/") {
        display.pop();
    }
    let mut link = before.to_vec();
    link.extend_from_slice(b"<a href=\"");
    link.extend_from_slice(&url);
    link.extend_from_slice(b"\" rel=\"external\">");
    link.extend_from_slice(&display);
    link.extend_from_slice(b"</a>");
    link.extend_from_slice(after);
    filter_string(ctx, "get_comment_author_url_link", &link, &[])
}

/// comment_author_url_link( $link_text, $before, $after, $comment ).
pub fn comment_author_url_link<C: ThemeContext>(
    ctx: &mut C,
    link_text: &[u8],
    before: &[u8],
    after: &[u8],
    comment: &Row,
) -> Result<(), ThemeError> {
    let link = get_comment_author_url_link(ctx, link_text, before, after, comment)?;
    echo(ctx, link);
    Ok(())
}

/// comment_author_url().
pub fn comment_author_url_echo<C: ThemeContext>(
    ctx: &mut C,
    comment: &Row,
) -> Result<(), ThemeError> {
    let url = c::comment_author_url(ctx, comment)?;
    let filtered = filter_string(ctx, "comment_url", &url, &[id_arg(comment)])?;
    echo(ctx, filtered);
    Ok(())
}

/// comment_author().
pub fn comment_author_echo<C: ThemeContext>(ctx: &mut C, comment: &Row) -> Result<(), ThemeError> {
    let author = c::comment_author(ctx, comment)?;
    let filtered = filter_string(ctx, "comment_author", &author, &[id_arg(comment)])?;
    echo(ctx, filtered);
    Ok(())
}

/// get_comment_author_link().
pub fn get_comment_author_link<C: ThemeContext>(
    ctx: &mut C,
    comment: &Row,
) -> Result<Vec<u8>, ThemeError> {
    let url = c::comment_author_url(ctx, comment)?;
    let author = c::comment_author(ctx, comment)?;
    let link = if empty(&url) || url == b"http://" {
        author.clone()
    } else {
        let mut rel_arr = PhpArray::new();
        rel_arr.insert(Key::Int(0), text(b"ugc"));
        if !wprs_feeds::clickable::is_internal_link(ctx, &url)? {
            rel_arr.insert(Key::Int(1), text(b"external"));
            rel_arr.insert(Key::Int(2), text(b"nofollow"));
        }
        let filtered_rel = apply_filters(
            ctx,
            "comment_author_link_rel",
            Value::Array(rel_arr),
            &[comment_value(comment)],
        );
        let rel_parts: Vec<Vec<u8>> = match filtered_rel {
            Value::Array(arr) => arr.iter().map(|(_, v)| v.to_string_bytes()).collect(),
            other => vec![other.to_string_bytes()],
        };
        let rel = content::esc_attr(ctx, &rel_parts.join(&b' '))?;
        let mut link = b"<a href=\"".to_vec();
        link.extend_from_slice(&url);
        link.extend_from_slice(b"\" class=\"url\"");
        if !rel.is_empty() && rel != b"0" {
            link.extend_from_slice(b" rel=\"");
            link.extend_from_slice(&rel);
            link.push(b'"');
        }
        link.push(b'>');
        link.extend_from_slice(&author);
        link.extend_from_slice(b"</a>");
        link
    };
    filter_string(
        ctx,
        "get_comment_author_link",
        &link,
        &[text(&author), id_arg(comment)],
    )
}

/// comment_author_link().
pub fn comment_author_link<C: ThemeContext>(ctx: &mut C, comment: &Row) -> Result<(), ThemeError> {
    let link = get_comment_author_link(ctx, comment)?;
    echo(ctx, link);
    Ok(())
}

/// comment_type( $comment_text, $trackback_text, $pingback_text ); `None` is PHP `false`.
pub fn comment_type<C: ThemeContext>(
    ctx: &mut C,
    comment: &Row,
    comment_text: Option<&[u8]>,
    trackback_text: Option<&[u8]>,
    pingback_text: Option<&[u8]>,
) -> Result<(), ThemeError> {
    let kind = c::comment_type(ctx, comment)?;
    let out = match &kind[..] {
        b"trackback" => trackback_text.unwrap_or(b"Trackback"),
        b"pingback" => pingback_text.unwrap_or(b"Pingback"),
        _ => comment_text.unwrap_or(b"Comment"),
    };
    echo(ctx, out);
    Ok(())
}

/// comment_date( $format, $comment_id ).
pub fn comment_date<C: ThemeContext>(
    ctx: &mut C,
    format: &str,
    comment: &Row,
) -> Result<(), ThemeError> {
    let date = c::comment_date(ctx, format, comment)?;
    echo(ctx, date);
    Ok(())
}

/// pings_open( $post ).
pub fn pings_open<C: ThemeContext>(ctx: &mut C, post: Option<&Row>) -> Result<Value, ThemeError> {
    let open = post.is_some_and(|post| field(post, "ping_status") == b"open");
    let id = post.map_or(0, post_id);
    filter(ctx, "pings_open", Value::Bool(open), &[Value::Int(id)])
}

/// get_comment_text( $comment_id, $args ). A reply inside a comment feed gets
/// a link to its parent, which is not ported.
pub fn get_comment_text<C: ThemeContext>(
    ctx: &mut C,
    comment: &Row,
    args: Value,
) -> Result<Vec<u8>, ThemeError> {
    let in_comment_feed = crate::classic::conditional::main_query(ctx)?
        .flags
        .is_comment_feed;
    if in_comment_feed && !empty(&field(comment, "comment_parent")) {
        return Err(ThemeError::Unsupported(
            "get_comment_text reply prefix in comment feeds".into(),
        ));
    }
    filter_string(
        ctx,
        "get_comment_text",
        &field(comment, "comment_content"),
        &[comment_value(comment), args],
    )
}

/// comment_text( $comment_id, $args ).
pub fn comment_text<C: ThemeContext>(
    ctx: &mut C,
    comment: &Row,
    args: Value,
) -> Result<(), ThemeError> {
    let body = get_comment_text(ctx, comment, args.clone())?;
    let out = filter_string(ctx, "comment_text", &body, &[comment_value(comment), args])?;
    echo(ctx, out);
    Ok(())
}

/// get_comment_time( $format, $gmt, $translate, $comment_id ) for the default
/// translation and a date format that is not a timestamp.
pub fn get_comment_time<C: ThemeContext>(
    ctx: &mut C,
    format: &[u8],
    gmt: bool,
    translate: bool,
    comment: &Row,
) -> Result<Vec<u8>, ThemeError> {
    if !translate {
        return Err(ThemeError::Unsupported(
            "get_comment_time without translation".into(),
        ));
    }
    let date = field(
        comment,
        if gmt {
            "comment_date_gmt"
        } else {
            "comment_date"
        },
    );
    let pattern = if empty(format) {
        String::from_utf8_lossy(&c::option_bytes(ctx, "time_format")?).into_owned()
    } else {
        String::from_utf8_lossy(format).into_owned()
    };
    if pattern == "G" || pattern == "U" {
        return Err(ThemeError::Unsupported(
            "timestamp comment time formats".into(),
        ));
    }
    let datetime = crate::date::post_datetime(ctx, &date)?;
    let formatted = crate::date::format(ctx, &datetime, &pattern)?;
    filter_string(
        ctx,
        "get_comment_time",
        formatted.as_bytes(),
        &[
            text(format),
            Value::Bool(gmt),
            Value::Bool(translate),
            comment_value(comment),
        ],
    )
}

/// comment_time( $format, $comment_id ).
pub fn comment_time<C: ThemeContext>(
    ctx: &mut C,
    format: &[u8],
    comment: &Row,
) -> Result<(), ThemeError> {
    let time = get_comment_time(ctx, format, false, true, comment)?;
    echo(ctx, time);
    Ok(())
}

/// get_comments_link( $post ); `post_arg` is the argument as the caller passed it.
pub fn get_comments_link<C: ThemeContext>(
    ctx: &mut C,
    post: &Row,
    post_arg: Value,
) -> Result<Vec<u8>, ThemeError> {
    let number = c::get_comments_number(ctx, Some(post))?;
    let mut link = content::get_permalink(ctx, post)?;
    link.extend_from_slice(if number.to_bool() {
        b"#comments"
    } else {
        b"#respond"
    });
    filter_string(ctx, "get_comments_link", &link, &[post_arg])
}

/// comments_link() for the global post.
pub fn comments_link<C: ThemeContext>(ctx: &mut C, post: &Row) -> Result<(), ThemeError> {
    let link = get_comments_link(ctx, post, Value::Int(0))?;
    let escaped = content::esc_url(ctx, &link)?;
    echo(ctx, escaped);
    Ok(())
}

/// get_comments_number_text( $zero, $one, $more, $post ) in English, where the
/// declension switch is off; `None` is PHP `false`.
pub fn get_comments_number_text<C: ThemeContext>(
    ctx: &mut C,
    zero: Option<&[u8]>,
    one: Option<&[u8]>,
    more: Option<&[u8]>,
    post: Option<&Row>,
) -> Result<Vec<u8>, ThemeError> {
    let number = c::get_comments_number(ctx, post)?.to_int();
    let formatted = c::number_format_i18n(number);
    let out = if number > 1 {
        match more {
            None => format!("{formatted} Comments").into_bytes(),
            Some(more) => replace_all(more, b"%", formatted.as_bytes()),
        }
    } else if number == 0 {
        zero.unwrap_or(b"No Comments").to_vec()
    } else {
        one.unwrap_or(b"1 Comment").to_vec()
    };
    filter_string(ctx, "comments_number", &out, &[Value::Int(number)])
}

/// comments_number( $zero, $one, $more, $post ).
pub fn comments_number<C: ThemeContext>(
    ctx: &mut C,
    zero: Option<&[u8]>,
    one: Option<&[u8]>,
    more: Option<&[u8]>,
    post: Option<&Row>,
) -> Result<(), ThemeError> {
    let text = get_comments_number_text(ctx, zero, one, more, post)?;
    echo(ctx, text);
    Ok(())
}

/// get_trackback_url() for the global post.
pub fn get_trackback_url<C: ThemeContext>(ctx: &mut C, post: &Row) -> Result<Vec<u8>, ThemeError> {
    let url = if c::option(ctx, "permalink_structure")?.to_bool() {
        let mut url = wprs_feeds::permalinks::trailingslashit(content::get_permalink(ctx, post)?);
        url.extend(wprs_feeds::permalinks::user_trailingslashit(
            ctx,
            b"trackback".to_vec(),
            "single_trackback",
        )?);
        url
    } else {
        let mut url = c::option_bytes(ctx, "siteurl")?;
        url.extend_from_slice(b"/wp-trackback.php?p=");
        url.extend_from_slice(post_id(post).to_string().as_bytes());
        url
    };
    filter_string(ctx, "trackback_url", &url, &[])
}

/// trackback_url() with the default echo.
pub fn trackback_url<C: ThemeContext>(ctx: &mut C, post: &Row) -> Result<(), ThemeError> {
    let url = get_trackback_url(ctx, post)?;
    echo(ctx, url);
    Ok(())
}

/// get_post_reply_link( $args, $post ): `false` (None) when comments are closed.
pub fn get_post_reply_link<C: ThemeContext>(
    ctx: &mut C,
    args: &wprs_php::PhpArray,
    post: &Row,
) -> Result<Option<Vec<u8>>, ThemeError> {
    let arg = |name: &str, default: &[u8]| {
        args.get_bytes(name.as_bytes())
            .map_or_else(|| default.to_vec(), Value::to_string_bytes)
    };
    let add_below = arg("add_below", b"post");
    let respond_id = arg("respond_id", b"respond");
    let reply_text = arg("reply_text", b"Leave a Comment");
    if !c::comments_open(ctx, Some(post))? {
        return Ok(None);
    }
    if c::option(ctx, "comment_registration")?.to_bool() {
        return Err(ThemeError::Unsupported(
            "post reply links that require login".into(),
        ));
    }
    let id = post_id(post).to_string();
    let mut link = b"<a rel='nofollow' class='comment-reply-link' href='".to_vec();
    link.extend(content::get_permalink(ctx, post)?);
    link.push(b'#');
    link.extend_from_slice(&respond_id);
    link.extend_from_slice(b"' onclick='return addComment.moveForm( \"");
    link.extend_from_slice(&add_below);
    link.push(b'-');
    link.extend_from_slice(id.as_bytes());
    link.extend_from_slice(b"\", \"0\", \"");
    link.extend_from_slice(&respond_id);
    link.extend_from_slice(b"\", \"");
    link.extend_from_slice(id.as_bytes());
    link.extend_from_slice(b"\" )'>");
    link.extend_from_slice(&reply_text);
    link.extend_from_slice(b"</a>");
    let mut out = arg("before", b"");
    out.extend(link);
    out.extend(arg("after", b""));
    filter_string(
        ctx,
        "post_comments_link",
        &out,
        &[content::post_value(post)],
    )
    .map(Some)
}

/// post_reply_link( $args, $post ).
pub fn post_reply_link<C: ThemeContext>(
    ctx: &mut C,
    args: &wprs_php::PhpArray,
    post: &Row,
) -> Result<(), ThemeError> {
    if let Some(link) = get_post_reply_link(ctx, args, post)? {
        echo(ctx, link);
    }
    Ok(())
}

/// get_comment_id_fields( $post ): `None` is PHP's empty string for a missing post.
pub fn get_comment_id_fields<C: ThemeContext>(
    ctx: &mut C,
    post: Option<&Row>,
) -> Result<Vec<u8>, ThemeError> {
    let Some(post) = post else {
        return Ok(Vec::new());
    };
    let id = post_id(post);
    let reply_to = c::reply_id(ctx, post)?;
    let mut fields = format!(
        "<input type='hidden' name='comment_post_ID' value='{id}' id='comment_post_ID' />\n"
    )
    .into_bytes();
    fields.extend(
        format!(
            "<input type='hidden' name='comment_parent' id='comment_parent' value='{reply_to}' />\n"
        )
        .into_bytes(),
    );
    filter_string(
        ctx,
        "comment_id_fields",
        &fields,
        &[Value::Int(id), Value::Int(reply_to)],
    )
}

/// comment_id_fields( $post ).
pub fn comment_id_fields<C: ThemeContext>(
    ctx: &mut C,
    post: Option<&Row>,
) -> Result<(), ThemeError> {
    let fields = get_comment_id_fields(ctx, post)?;
    echo(ctx, fields);
    Ok(())
}

/// get_cancel_comment_reply_link( $link_text, $post ).
pub fn get_cancel_comment_reply_link<C: ThemeContext>(
    ctx: &mut C,
    link_text: &[u8],
    post: Option<&Row>,
) -> Result<Vec<u8>, ThemeError> {
    let link_text: &[u8] = if empty(link_text) {
        b"Click here to cancel reply."
    } else {
        link_text
    };
    let reply_to = match post {
        Some(post) => c::reply_id(ctx, post)?,
        None => 0,
    };
    let style: &[u8] = if reply_to != 0 {
        b""
    } else {
        b" style=\"display:none;\""
    };
    let uri = ctx.request_uri();
    let url = c::add_query_arg(
        ctx,
        &[
            (b"replytocom".to_vec(), Value::Bool(false)),
            (b"unapproved".to_vec(), Value::Bool(false)),
            (b"moderation-hash".to_vec(), Value::Bool(false)),
        ],
        &uri,
    )?;
    let url = [content::esc_url(ctx, &url)?, b"#respond".to_vec()].concat();
    let link = [
        b"<a rel=\"nofollow\" id=\"cancel-comment-reply-link\" href=\"".as_slice(),
        &url,
        b"\"",
        style,
        b">",
        link_text,
        b"</a>",
    ]
    .concat();
    filter_string(
        ctx,
        "cancel_comment_reply_link",
        &link,
        &[text(&url), text(link_text)],
    )
}

/// cancel_comment_reply_link( $link_text ) for the global post.
pub fn cancel_comment_reply_link<C: ThemeContext>(
    ctx: &mut C,
    link_text: &[u8],
    post: Option<&Row>,
) -> Result<(), ThemeError> {
    let link = get_cancel_comment_reply_link(ctx, link_text, post)?;
    echo(ctx, link);
    Ok(())
}

/// comment_reply_link( $args, $comment ) with the `depth`, `max_depth`,
/// `add_below`, `before` and `after` arguments (the rest default).
pub fn comment_reply_link<C: ThemeContext>(
    ctx: &mut C,
    comment: &Row,
    args: &wprs_php::PhpArray,
) -> Result<(), ThemeError> {
    let arg = |name: &str, default: &[u8]| {
        args.get_bytes(name.as_bytes())
            .map_or_else(|| default.to_vec(), Value::to_string_bytes)
    };
    let number = |name: &str| args.get_bytes(name.as_bytes()).map_or(0, Value::to_int);
    let link = c::reply_link_with(
        ctx,
        comment,
        number("depth"),
        number("max_depth"),
        &arg("add_below", b"comment"),
        &arg("before", b""),
        &arg("after", b""),
    )?;
    if let Some(link) = link {
        echo(ctx, link);
    }
    Ok(())
}

/// trackback_rdf() for the global post, for a request whose user agent is not
/// the W3C validator.
pub fn trackback_rdf<C: ThemeContext>(ctx: &mut C, post: &Row) -> Result<(), ThemeError> {
    echo(
        ctx,
        b"<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"\n\t\t\txmlns:dc=\"http://purl.org/dc/elements/1.1/\"\n\t\t\txmlns:trackback=\"http://madskills.com/public/xml/rss/module/trackback/\">\n\t\t<rdf:Description rdf:about=\"",
    );
    crate::classic::post::the_permalink(ctx)?;
    echo(ctx, b"\"\n    dc:identifier=\"");
    crate::classic::post::the_permalink(ctx)?;
    echo(ctx, b"\"\n    dc:title=\"");
    let title = crate::classic::post::get_the_title(ctx)?;
    let title = wprs_php::tags::strip_tags(&title);
    let title = wprs_formatting::texturize::wptexturize(ctx, &title)
        .map_err(|e| ThemeError::Unsupported(format!("wptexturize: {e}")))?;
    echo(ctx, replace_all(&title, b"--", b"&#x2d;&#x2d;"));
    echo(ctx, b"\"\n    trackback:ping=\"");
    let ping = get_trackback_url(ctx, post)?;
    echo(ctx, ping);
    echo(ctx, b"\" />\n</rdf:RDF>");
    Ok(())
}

/// comments_popup_link( $zero, $one, $more, $css_class, $none ); `None` is PHP `false`.
pub fn comments_popup_link<C: ThemeContext>(
    ctx: &mut C,
    post: &Row,
    zero: Option<&[u8]>,
    one: Option<&[u8]>,
    more: Option<&[u8]>,
    css_class: &[u8],
    none: Option<&[u8]>,
) -> Result<(), ThemeError> {
    let title = crate::classic::post::get_the_title(ctx)?;
    let number = c::get_comments_number(ctx, Some(post))?.to_int();
    let with_title = |prefix: &[u8], suffix: &[u8]| [prefix, &title, suffix].concat();
    let span = b"<span class=\"screen-reader-text\"> on ";
    let zero = zero.map_or_else(
        || with_title(&[b"No Comments".as_slice(), span].concat(), b"</span>"),
        <[u8]>::to_vec,
    );
    let one = one.map_or_else(
        || with_title(&[b"1 Comment".as_slice(), span].concat(), b"</span>"),
        <[u8]>::to_vec,
    );
    let more = more.map_or_else(
        || {
            let noun: &[u8] = if number == 1 {
                b" Comment"
            } else {
                b" Comments"
            };
            let head = [c::number_format_i18n(number).as_bytes(), noun, span].concat();
            with_title(&head, b"</span>")
        },
        <[u8]>::to_vec,
    );
    let none = none.map_or_else(
        || with_title(&[b"Comments Off".as_slice(), span].concat(), b"</span>"),
        <[u8]>::to_vec,
    );
    let is_closed = number == 0
        && !c::comments_open(ctx, Some(post))?
        && !pings_open(ctx, Some(post))?.to_bool();
    if is_closed {
        let class = if empty(css_class) {
            Vec::new()
        } else {
            [
                b" class=\"".as_slice(),
                &content::esc_attr(ctx, css_class)?,
                b"\"",
            ]
            .concat()
        };
        echo(
            ctx,
            [b"<span".as_slice(), &class, b">", &none, b"</span>"].concat(),
        );
        return Ok(());
    }
    if content::post_password_required(ctx, post) {
        echo(ctx, b"Enter your password to view comments.");
        return Ok(());
    }
    let comments_link = if number == 0 {
        let respond = [content::get_permalink(ctx, post)?, b"#respond".to_vec()].concat();
        filter_string(ctx, "respond_link", &respond, &[Value::Int(post_id(post))])?
    } else {
        get_comments_link(ctx, post, Value::Int(0))?
    };
    let attributes = filter_string(ctx, "comments_popup_link_attributes", b"", &[])?;
    let class = if empty(css_class) {
        Vec::new()
    } else {
        [b" class=\"".as_slice(), css_class, b"\" "].concat()
    };
    let text_out = get_comments_number_text(ctx, Some(&zero), Some(&one), Some(&more), Some(post))?;
    let href = content::esc_url(ctx, &comments_link)?;
    echo(
        ctx,
        [
            b"<a href=\"".as_slice(),
            &href,
            b"\"",
            &class,
            &attributes,
            b">",
            &text_out,
            b"</a>",
        ]
        .concat(),
    );
    Ok(())
}

const COMMENT_QUERY_HOOKS: [&str; 7] = [
    "get_comment",
    "pre_get_comments",
    "comments_pre_query",
    "comments_clauses",
    "the_comments",
    "found_comments_query",
    "parse_comment_query",
];

/// get_comment_count( $post_id ): the approved, awaiting_moderation, spam,
/// trash, post-trashed, all and total_comments counts. The 'note' comment
/// type is left out, as WP_Comment_Query does.
pub fn get_comment_count<C: ThemeContext>(
    ctx: &mut C,
    post_id: i64,
) -> Result<Vec<(&'static str, i64)>, ThemeError> {
    c::require_unhooked(ctx, &COMMENT_QUERY_HOOKS)?;
    let prefix = ctx.table_prefix();
    let post = if post_id > 0 {
        format!(" AND comment_post_ID = {post_id}")
    } else {
        String::new()
    };
    let rows = ctx.query_rows(&format!(
        "SELECT comment_approved, COUNT(*) FROM {prefix}comments WHERE comment_type NOT IN ('note'){post} GROUP BY comment_approved"
    ))?;
    let (mut approved, mut hold, mut spam, mut trash, mut post_trashed) = (0, 0, 0, 0, 0);
    for row in rows {
        let mut cols = row.into_iter().map(|(_, v)| v.unwrap_or_default());
        let status = cols.next().unwrap_or_default();
        let total = Value::String(cols.next().unwrap_or_default()).to_int();
        match status.as_slice() {
            b"1" => approved += total,
            b"0" => hold += total,
            b"spam" => spam += total,
            b"trash" => trash += total,
            b"post-trashed" => post_trashed += total,
            _ => {}
        }
    }
    let all = approved + hold;
    Ok(vec![
        ("approved", approved),
        ("awaiting_moderation", hold),
        ("spam", spam),
        ("trash", trash),
        ("post-trashed", post_trashed),
        ("all", all),
        ("total_comments", all + spam),
    ])
}

/// get_approved_comments( $post_id, $args ) with the `order` (ASC or DESC),
/// `number` and `offset` arguments; other WP_Comment_Query arguments refuse.
pub fn get_approved_comments<C: ThemeContext>(
    ctx: &mut C,
    post_id: i64,
    args: &wprs_php::PhpArray,
) -> Result<Vec<Row>, ThemeError> {
    if post_id == 0 {
        return Ok(Vec::new());
    }
    let mut order = "ASC";
    let (mut number, mut offset) = (0i64, 0i64);
    for (key, value) in args.iter() {
        match (key, value) {
            (wprs_php::Key::String(k), Value::String(v)) if k == b"order" => {
                order = match v.to_ascii_uppercase().as_slice() {
                    b"ASC" => "ASC",
                    b"DESC" => "DESC",
                    _ => return Err(ThemeError::Unsupported("comment query order".into())),
                };
            }
            (wprs_php::Key::String(k), v) if k == b"number" => number = v.to_int().max(0),
            (wprs_php::Key::String(k), v) if k == b"offset" => offset = v.to_int().max(0),
            _ => {
                return Err(ThemeError::Unsupported(
                    "get_approved_comments query arguments".into(),
                ));
            }
        }
    }
    c::require_unhooked(ctx, &COMMENT_QUERY_HOOKS)?;
    let prefix = ctx.table_prefix();
    let mut sql = format!(
        "SELECT * FROM {prefix}comments WHERE comment_approved = '1' AND comment_post_ID = {post_id} AND comment_type NOT IN ('note') ORDER BY {prefix}comments.comment_date_gmt {order}"
    );
    if number > 0 {
        sql.push_str(&format!(" LIMIT {offset},{number}"));
    }
    Ok(wprs_query::cache::cached_comment_rows(
        ctx,
        &format!("get_approved_comments:{sql}"),
        &sql,
    )?)
}

/// get_lastcommentmodified( $timezone ): `None` is PHP `false`.
pub fn get_lastcommentmodified<C: ThemeContext>(
    ctx: &mut C,
    timezone: &[u8],
) -> Result<Option<Vec<u8>>, ThemeError> {
    let timezone = timezone.to_ascii_lowercase();
    let key = Value::String([b"lastcommentmodified:".as_slice(), &timezone].concat());
    if let Ok(found) = ctx.cache().get(&key, b"timeinfo", false)
        && found.found
    {
        return Ok(Some(found.value.to_string_bytes()));
    }
    let prefix = ctx.table_prefix();
    let sql = match &timezone[..] {
        b"gmt" => format!(
            "SELECT comment_date_gmt FROM {prefix}comments WHERE comment_approved = '1' ORDER BY comment_date_gmt DESC LIMIT 1"
        ),
        b"blog" => format!(
            "SELECT comment_date FROM {prefix}comments WHERE comment_approved = '1' ORDER BY comment_date_gmt DESC LIMIT 1"
        ),
        b"server" => format!(
            "SELECT DATE_ADD(comment_date_gmt, INTERVAL '0' SECOND) FROM {prefix}comments WHERE comment_approved = '1' ORDER BY comment_date_gmt DESC LIMIT 1"
        ),
        _ => return Ok(None),
    };
    let date = ctx.query_column(&sql)?.into_iter().next();
    match date {
        Some(date) if !empty(&date) => {
            let _ = ctx
                .cache()
                .set(&key, Value::String(date.clone()), b"timeinfo", 0);
            Ok(Some(date))
        }
        _ => Ok(None),
    }
}
