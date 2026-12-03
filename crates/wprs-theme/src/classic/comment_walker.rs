//! `wp_list_comments()` and `Walker_Comment` (wp-includes/class-walker-comment.php)
//! with `Walker::paged_walk()` / `Walker::display_element()` for comments.
//! Custom walkers, `callback` / `end-callback` and `reply_text`-style reply
//! arguments report `Unsupported`.

use super::echo;
use crate::comments::{self as c};
use crate::{ThemeContext, ThemeError};
use wprs_feeds::content;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::Row;

fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn text(s: &[u8]) -> Value {
    Value::String(s.to_vec())
}

fn empty(value: &Value) -> bool {
    match value {
        Value::String(s) => s.is_empty() || s == b"0",
        Value::Array(a) => a.iter().next().is_none(),
        Value::Null => true,
        other => !other.to_bool(),
    }
}

/// The parsed `wp_list_comments()` arguments the walker reads.
pub(crate) struct WalkArgs {
    pub(crate) all: PhpArray,
    pub(crate) style: Vec<u8>,
    pub(crate) html5: bool,
    pub(crate) short_ping: bool,
    pub(crate) avatar_size: Value,
    pub(crate) max_depth: Value,
}

impl WalkArgs {
    fn max_depth_int(&self) -> i64 {
        self.max_depth.to_int()
    }

    fn tag(&self) -> &'static [u8] {
        if self.style == b"div" { b"div" } else { b"li" }
    }
}

/// get_comment_link( $comment, $args ) inside the comment loop.
fn comment_link_args<C: ThemeContext>(
    ctx: &mut C,
    comment: &Row,
    args: &PhpArray,
) -> Result<Vec<u8>, ThemeError> {
    let get = |name: &str| args.get_bytes(name.as_bytes()).cloned();
    let cpage = match get("cpage").filter(|v| !matches!(v, Value::Null)) {
        Some(cpage) => cpage,
        None => {
            let page_comments = c::option(ctx, "page_comments")?.to_bool();
            let mut per_page = get("per_page").unwrap_or_else(|| text(b""));
            let mut page = get("page").unwrap_or_else(|| text(b""));
            if per_page == text(b"") && page_comments {
                per_page = c::option(ctx, "comments_per_page")?;
            }
            if empty(&per_page) {
                page = Value::Int(0);
            }
            let mut cpage = page;
            if cpage == text(b"") {
                if !ctx.theme_state().comments.in_loop {
                    return unsupported("get_comment_link page lookup with list arguments");
                }
                let var = super::post::get_query_var(ctx, "cpage")?.unwrap_or(Value::Null);
                cpage = Value::Int(var.to_int());
            }
            if c::option_bytes(ctx, "default_comments_page")? == b"oldest" && cpage == Value::Int(1)
            {
                cpage = text(b"");
            }
            cpage
        }
    };
    let post_id = c::int(&c::field(comment, "comment_post_ID"));
    let Some(post) = c::get_post(ctx, post_id)? else {
        return unsupported("comment links without a post");
    };
    let mut link = content::get_permalink(ctx, &post)?;
    let rewrite = wprs_feeds::permalinks::rewrite(ctx)?;
    if !empty(&cpage) && c::option(ctx, "page_comments")?.to_bool() {
        link = if rewrite.using_permalinks() {
            [
                wprs_feeds::permalinks::trailingslashit(link).as_slice(),
                rewrite.comments_pagination_base.as_bytes(),
                b"-",
                &cpage.to_string_bytes(),
            ]
            .concat()
        } else {
            c::add_query_arg(ctx, &[(b"cpage".to_vec(), cpage.clone())], &link)?
        };
    }
    if rewrite.using_permalinks() {
        link = wprs_feeds::permalinks::user_trailingslashit(ctx, link, "comment")?;
    }
    link.extend_from_slice(b"#comment-");
    link.extend(c::field(comment, "comment_ID"));
    c::require_unhooked(ctx, &["get_comment_link"])?;
    Ok(link)
}

/// get_comment_time( $format ) for the global comment.
fn comment_time<C: ThemeContext>(
    ctx: &mut C,
    comment: &Row,
    format: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    crate::comment_tags::get_comment_time(ctx, format, false, true, comment)
}

/// comment_text( $comment, $args ) with Walker_Comment::filter_comment_text() hooked
/// for comments of type 'comment'.
fn comment_text<C: ThemeContext>(
    ctx: &mut C,
    comment: &Row,
    args: Value,
    show_pending_links: bool,
) -> Result<Vec<u8>, ThemeError> {
    let value = c::comment_value(comment);
    let raw = c::filter(
        ctx,
        "get_comment_text",
        c::text(&c::field(comment, "comment_content")),
        &[value.clone(), args],
    )?;
    let raw = c::string(raw, "get_comment_text")?;
    let mut rendered = content::comment_text(ctx, &raw, value)?;
    let filtered = c::field(comment, "comment_type") == b"comment";
    if filtered && c::field(comment, "comment_approved") == b"0" && !show_pending_links {
        rendered = c::kses_strip(ctx, &rendered)?;
    }
    Ok(rendered)
}

fn avatar<C: ThemeContext>(ctx: &mut C, comment: &Row, args: &WalkArgs) -> Result<(), ThemeError> {
    if args.avatar_size != Value::Int(0) {
        let html = c::get_avatar(ctx, comment, args.avatar_size.to_int(), b"", b"")?;
        echo(ctx, html);
    }
    Ok(())
}

fn reply<C: ThemeContext>(
    ctx: &mut C,
    comment: &Row,
    depth: i64,
    args: &WalkArgs,
    add_below: &[u8],
) -> Result<(), ThemeError> {
    if let Some(link) = c::reply_link_with(
        ctx,
        comment,
        depth,
        args.max_depth_int(),
        add_below,
        b"<div class=\"reply\">",
        b"</div>",
    )? {
        echo(ctx, link);
    }
    Ok(())
}

fn commenter_state<C: ThemeContext>(ctx: &mut C) -> Result<(bool, &'static [u8]), ThemeError> {
    let commenter = c::current_commenter(ctx)?;
    let show_pending_links = !commenter.author.is_empty() && commenter.author != b"0";
    let note: &[u8] = if commenter.email.is_empty() || commenter.email == b"0" {
        b"Your comment is awaiting moderation. This is a preview; your comment will be visible after it has been approved."
    } else {
        b"Your comment is awaiting moderation."
    };
    Ok((show_pending_links, note))
}

fn classes<C: ThemeContext>(
    ctx: &mut C,
    comment: &Row,
    has_children: bool,
) -> Result<Vec<u8>, ThemeError> {
    let list = c::comment_classes(ctx, comment, has_children.then_some(b"parent".as_slice()))?;
    Ok(list.join(&b' '))
}

/// Walker_Comment::html5_comment().
fn html5_comment<C: ThemeContext>(
    ctx: &mut C,
    comment: &Row,
    depth: i64,
    has_children: bool,
    args: &WalkArgs,
) -> Result<(), ThemeError> {
    let tag = args.tag();
    let (show_pending_links, moderation_note) = commenter_state(ctx)?;
    let id = c::field(comment, "comment_ID");
    let classes = classes(ctx, comment, has_children)?;
    echo(
        ctx,
        [
            b"\t\t<".as_slice(),
            tag,
            b" id=\"comment-",
            &id,
            b"\" class=\"",
            &classes,
            b"\">\n\t\t\t<article id=\"div-comment-",
            &id,
            b"\" class=\"comment-body\">\n\t\t\t\t<footer class=\"comment-meta\">\n\t\t\t\t\t<div class=\"comment-author vcard\">\n\t\t\t\t\t\t",
        ]
        .concat(),
    );
    avatar(ctx, comment, args)?;
    let pending = c::field(comment, "comment_approved") == b"0";
    let author = if pending && !show_pending_links {
        c::comment_author(ctx, comment)?
    } else {
        super::comment_template::comment_author_link(ctx, comment)?
    };
    echo(
        ctx,
        [
            b"\t\t\t\t\t\t<b class=\"fn\">".as_slice(),
            &author,
            b"</b> <span class=\"says\">says:</span>\t\t\t\t\t</div><!-- .comment-author -->\n\n\t\t\t\t\t<div class=\"comment-metadata\">\n\t\t\t\t\t\t",
        ]
        .concat(),
    );
    let link = comment_link_args(ctx, comment, &args.all)?;
    let link = content::esc_url(ctx, &link)?;
    let datetime = comment_time(ctx, comment, b"c")?;
    let date = c::comment_date(ctx, "", comment)?;
    let time = comment_time(ctx, comment, b"")?;
    echo(
        ctx,
        [
            b"<a href=\"".as_slice(),
            &link,
            b"\"><time datetime=\"",
            &datetime,
            b"\">",
            &date,
            b" at ",
            &time,
            b"</time></a>",
        ]
        .concat(),
    );
    super::comment_template::edit_comment_link(
        ctx,
        comment,
        b"Edit",
        b" <span class=\"edit-link\">",
        b"</span>",
    )?;
    echo(
        ctx,
        "\t\t\t\t\t</div><!-- .comment-metadata -->\n\n\t\t\t\t\t",
    );
    if pending {
        echo(
            ctx,
            [
                b"\t\t\t\t\t<em class=\"comment-awaiting-moderation\">".as_slice(),
                moderation_note,
                b"</em>\n\t\t\t\t\t",
            ]
            .concat(),
        );
    }
    echo(
        ctx,
        "\t\t\t\t</footer><!-- .comment-meta -->\n\n\t\t\t\t<div class=\"comment-content\">\n\t\t\t\t\t",
    );
    let rendered = comment_text(
        ctx,
        comment,
        Value::Array(PhpArray::new()),
        show_pending_links,
    )?;
    echo(ctx, rendered);
    echo(ctx, "\t\t\t\t</div><!-- .comment-content -->\n\n\t\t\t\t");
    if c::field(comment, "comment_approved") == b"1" || show_pending_links {
        reply(ctx, comment, depth, args, b"div-comment")?;
    }
    echo(ctx, "\t\t\t</article><!-- .comment-body -->\n\t\t");
    Ok(())
}

/// Walker_Comment::comment(): the xhtml markup.
fn xhtml_comment<C: ThemeContext>(
    ctx: &mut C,
    comment: &Row,
    depth: i64,
    has_children: bool,
    args: &WalkArgs,
) -> Result<(), ThemeError> {
    let div = args.style == b"div";
    let (tag, add_below): (&[u8], &[u8]) = if div {
        (b"div", b"comment")
    } else {
        (b"li", b"div-comment")
    };
    let (show_pending_links, moderation_note) = commenter_state(ctx)?;
    let id = c::field(comment, "comment_ID");
    let classes = classes(ctx, comment, has_children)?;
    echo(
        ctx,
        [
            b"\t\t<".as_slice(),
            tag,
            b" class=\"",
            &classes,
            b"\" id=\"comment-",
            &id,
            b"\">\n\t\t",
        ]
        .concat(),
    );
    if !div {
        echo(
            ctx,
            [
                b"\t\t<div id=\"div-comment-".as_slice(),
                &id,
                b"\" class=\"comment-body\">\n\t\t",
            ]
            .concat(),
        );
    }
    echo(ctx, "\t\t<div class=\"comment-author vcard\">\n\t\t\t");
    avatar(ctx, comment, args)?;
    let pending = c::field(comment, "comment_approved") == b"0";
    let author = if pending && !show_pending_links {
        c::comment_author(ctx, comment)?
    } else {
        super::comment_template::comment_author_link(ctx, comment)?
    };
    echo(
        ctx,
        [
            b"\t\t\t<cite class=\"fn\">".as_slice(),
            &author,
            b"</cite> <span class=\"says\">says:</span>\t\t</div>\n\t\t",
        ]
        .concat(),
    );
    if pending {
        echo(
            ctx,
            [
                b"\t\t<em class=\"comment-awaiting-moderation\">".as_slice(),
                moderation_note,
                b"</em>\n\t\t<br />\n\t\t",
            ]
            .concat(),
        );
    }
    echo(
        ctx,
        "\n\t\t<div class=\"comment-meta commentmetadata\">\n\t\t\t",
    );
    let link = comment_link_args(ctx, comment, &args.all)?;
    let link = content::esc_url(ctx, &link)?;
    let date = c::comment_date(ctx, "", comment)?;
    let time = comment_time(ctx, comment, b"")?;
    echo(
        ctx,
        [
            b"<a href=\"".as_slice(),
            &link,
            b"\">",
            &date,
            b" at ",
            &time,
            b"</a>",
        ]
        .concat(),
    );
    super::comment_template::edit_comment_link(ctx, comment, b"(Edit)", b" &nbsp;&nbsp;", b"")?;
    echo(ctx, "\t\t</div>\n\n\t\t");
    let mut text_args = args.all.clone();
    text_args.insert(key("add_below"), text(add_below));
    text_args.insert(key("depth"), Value::Int(depth));
    text_args.insert(key("max_depth"), args.max_depth.clone());
    let rendered = comment_text(ctx, comment, Value::Array(text_args), show_pending_links)?;
    echo(ctx, rendered);
    echo(ctx, "\n\t\t");
    reply(ctx, comment, depth, args, add_below)?;
    echo(ctx, "\n\t\t");
    if !div {
        echo(ctx, "\t\t</div>\n\t\t");
    }
    echo(ctx, "\t\t");
    Ok(())
}

/// Walker_Comment::ping().
fn ping<C: ThemeContext>(ctx: &mut C, comment: &Row, args: &WalkArgs) -> Result<(), ThemeError> {
    let tag = args.tag();
    let id = c::field(comment, "comment_ID");
    let classes = classes(ctx, comment, false)?;
    let author = super::comment_template::comment_author_link(ctx, comment)?;
    echo(
        ctx,
        [
            b"\t\t<".as_slice(),
            tag,
            b" id=\"comment-",
            &id,
            b"\" class=\"",
            &classes,
            b"\">\n\t\t\t<div class=\"comment-body\">\n\t\t\t\tPingback: ",
            &author,
            b" ",
        ]
        .concat(),
    );
    super::comment_template::edit_comment_link(
        ctx,
        comment,
        b"Edit",
        b"<span class=\"edit-link\">",
        b"</span>",
    )?;
    echo(ctx, "\t\t\t</div>\n\t\t");
    Ok(())
}

/// Walker_Comment::start_el().
fn start_el<C: ThemeContext>(
    ctx: &mut C,
    comment: &Row,
    depth: i64,
    has_children: bool,
    args: &WalkArgs,
) -> Result<(), ThemeError> {
    let depth = depth + 1;
    ctx.theme_state().comments.depth = depth;
    let kind = c::field(comment, "comment_type");
    if matches!(kind.as_slice(), b"pingback" | b"trackback") && args.short_ping {
        ping(ctx, comment, args)
    } else if args.html5 {
        html5_comment(ctx, comment, depth, has_children, args)
    } else {
        xhtml_comment(ctx, comment, depth, has_children, args)
    }
}

/// Walker_Comment::start_lvl() / end_lvl().
fn level<C: ThemeContext>(ctx: &mut C, depth: i64, args: &WalkArgs, start: bool) {
    ctx.theme_state().comments.depth = depth + 1;
    let markup: &[u8] = match (args.style.as_slice(), start) {
        (b"div", _) => b"",
        (b"ol", true) => b"<ol class=\"children\">\n",
        (b"ol", false) => b"</ol><!-- .children -->\n",
        (_, true) => b"<ul class=\"children\">\n",
        (_, false) => b"</ul><!-- .children -->\n",
    };
    echo(ctx, markup);
}

/// Walker_Comment::end_el().
fn end_el<C: ThemeContext>(ctx: &mut C, args: &WalkArgs) {
    if args.style == b"div" {
        echo(ctx, "</div><!-- #comment-## -->\n");
    } else {
        echo(ctx, "</li><!-- #comment-## -->\n");
    }
}

/// `$children_elements`: parent ID => children, in first-seen order.
type Children = Vec<(i64, Vec<Row>)>;

fn children_of(children: &Children, id: i64) -> Option<&Vec<Row>> {
    children.iter().find(|(p, _)| *p == id).map(|(_, c)| c)
}

fn unset(children: &mut Children, id: i64) {
    children.retain(|(p, _)| *p != id);
}

fn row_id(row: &Row) -> i64 {
    c::int(&c::field(row, "comment_ID"))
}

/// Walker_Comment::display_element() over Walker::display_element().
fn display_element<C: ThemeContext>(
    ctx: &mut C,
    element: &Row,
    children: &mut Children,
    max_depth: i64,
    depth: i64,
    args: &WalkArgs,
) -> Result<(), ThemeError> {
    let id = row_id(element);
    let has_children = children_of(children, id).is_some_and(|c| !c.is_empty());
    start_el(ctx, element, depth, has_children, args)?;
    let mut new_level = false;
    if (max_depth == 0 || max_depth > depth + 1)
        && let Some(kids) = children_of(children, id).cloned()
    {
        for child in &kids {
            if !new_level {
                new_level = true;
                level(ctx, depth, args, true);
            }
            display_element(ctx, child, children, max_depth, depth + 1, args)?;
        }
        unset(children, id);
    }
    if new_level {
        level(ctx, depth, args, false);
    }
    end_el(ctx, args);
    if max_depth <= depth + 1
        && let Some(kids) = children_of(children, id).cloned()
    {
        for child in &kids {
            display_element(ctx, child, children, max_depth, depth, args)?;
        }
        unset(children, id);
    }
    Ok(())
}

/// Walker::unset_children().
fn unset_children(element: &Row, children: &mut Children) {
    let id = row_id(element);
    if let Some(kids) = children_of(children, id).cloned() {
        for child in &kids {
            unset_children(child, children);
        }
    }
    unset(children, id);
}

/// Walker::paged_walk( $elements, $max_depth, $page_num, $per_page, $args ).
fn paged_walk<C: ThemeContext>(
    ctx: &mut C,
    elements: &[Row],
    max_depth: i64,
    page_num: i64,
    per_page: i64,
    args: &WalkArgs,
) -> Result<(), ThemeError> {
    if elements.is_empty() || max_depth < -1 {
        return Ok(());
    }
    let reverse_top = !empty(
        &args
            .all
            .get_bytes(b"reverse_top_level")
            .cloned()
            .unwrap_or(Value::Null),
    );
    let reverse_children = !empty(
        &args
            .all
            .get_bytes(b"reverse_children")
            .cloned()
            .unwrap_or(Value::Null),
    );
    let paging = !(page_num < 1 || per_page < 0);
    let mut start = if paging { (page_num - 1) * per_page } else { 0 };
    let mut count: i64 = -1;
    if max_depth == -1 {
        let total_top = elements.len() as i64;
        let mut end = if paging { start + per_page } else { total_top };
        let mut list: Vec<Row> = elements.to_vec();
        if reverse_top {
            list.reverse();
            let old_start = start;
            start = total_top - end;
            end = total_top - old_start;
        }
        let mut none: Children = Vec::new();
        for e in &list {
            count += 1;
            if count < start {
                continue;
            }
            if count >= end {
                break;
            }
            display_element(ctx, e, &mut none, 1, 0, args)?;
        }
        return Ok(());
    }
    let mut top: Vec<Row> = Vec::new();
    let mut children: Children = Vec::new();
    for e in elements {
        let parent = c::field(e, "comment_parent");
        if parent.is_empty() || parent == b"0" {
            top.push(e.clone());
        } else {
            let p = c::int(&parent);
            match children.iter_mut().find(|(k, _)| *k == p) {
                Some((_, list)) => list.push(e.clone()),
                None => children.push((p, vec![e.clone()])),
            }
        }
    }
    let total_top = top.len() as i64;
    let mut end = if paging { start + per_page } else { total_top };
    if reverse_top {
        top.reverse();
        let old_start = start;
        start = total_top - end;
        end = total_top - old_start;
    }
    if reverse_children {
        for (_, list) in children.iter_mut() {
            list.reverse();
        }
    }
    for e in &top {
        count += 1;
        if end >= total_top && count < start {
            unset_children(e, &mut children);
        }
        if count < start {
            continue;
        }
        if count >= end {
            break;
        }
        display_element(ctx, e, &mut children, max_depth, 0, args)?;
    }
    if end >= total_top && !children.is_empty() {
        let orphans: Vec<Row> = children.iter().flat_map(|(_, l)| l.clone()).collect();
        let mut none: Children = Vec::new();
        for op in &orphans {
            display_element(ctx, op, &mut none, 1, 0, args)?;
        }
    }
    Ok(())
}

/// The comments `comments_template()` loaded, flattened depth first as `$wp_query->comments`.
fn loaded_comments<C: ThemeContext>(ctx: &mut C) -> Option<Vec<Row>> {
    fn flatten(threads: &[crate::comments::Thread], out: &mut Vec<Row>) {
        for t in threads {
            out.push(t.comment.clone());
            flatten(&t.children, out);
        }
    }
    let threads = ctx.theme_state().classic.comments.threads.as_ref()?;
    let mut out = Vec::new();
    flatten(threads, &mut out);
    Some(out)
}

fn by_type(comments: Vec<Row>, kind: &Value) -> Vec<Row> {
    let wanted = kind.to_string_bytes();
    let groups = wprs_model::comment_api::separate_comments(&comments, |r| {
        r.iter()
            .find(|(k, _)| k == "comment_type")
            .and_then(|(_, v)| v.as_deref())
            .unwrap_or(b"")
    });
    groups
        .into_iter()
        .find(|(k, _)| *k == wanted)
        .map(|(_, idx)| idx.into_iter().map(|i| comments[i].clone()).collect())
        .unwrap_or_default()
}

/// `wp_list_comments( $args, $comments )`: `Some(output)` when `echo` is false.
pub fn wp_list_comments_args<C: ThemeContext>(
    ctx: &mut C,
    args: &Value,
    comments: Option<Vec<Row>>,
) -> Result<Option<Vec<u8>>, ThemeError> {
    ctx.theme_state().comments = Default::default();
    ctx.theme_state().comments.in_loop = true;
    ctx.theme_state().comments.depth = 1;
    let result = list(ctx, args, comments);
    ctx.theme_state().comments.in_loop = false;
    result
}

fn list<C: ThemeContext>(
    ctx: &mut C,
    args: &Value,
    comments: Option<Vec<Row>>,
) -> Result<Option<Vec<u8>>, ThemeError> {
    // A bundled block theme supports html5 comment lists (_add_default_theme_supports).
    let html5 = if super::active(ctx)?.is_some() {
        super::supports::current_theme_supports(ctx, "html5", &[text(b"comment-list")])?
    } else {
        crate::bundled::active(ctx)?;
        true
    };
    let mut defaults = PhpArray::new();
    for (name, value) in [
        ("walker", Value::Null),
        ("max_depth", text(b"")),
        ("style", text(b"ul")),
        ("callback", Value::Null),
        ("end-callback", Value::Null),
        ("type", text(b"all")),
        ("page", text(b"")),
        ("per_page", text(b"")),
        ("avatar_size", Value::Int(32)),
        ("reverse_top_level", Value::Null),
        ("reverse_children", text(b"")),
        ("format", text(if html5 { b"html5" } else { b"xhtml" })),
        ("short_ping", Value::Bool(false)),
        ("echo", Value::Bool(true)),
    ] {
        defaults.insert(key(name), value);
    }
    let mut parsed = wprs_formatting::query_arg::wp_parse_args(ctx, args, &Value::Array(defaults));
    let filtered_args = wprs_hooks::apply_filters(
        ctx,
        "wp_list_comments_args",
        Value::Array(parsed.clone()),
        &[],
    );
    super::take_hook_error(ctx)?;
    if let Value::Array(arr) = filtered_args {
        parsed = arr;
    }
    for name in [
        "reply_text",
        "reply_to_text",
        "login_text",
        "respond_id",
        "show_reply_to_text",
    ] {
        if parsed.get_bytes(name.as_bytes()).is_some() {
            return unsupported(format!("wp_list_comments( {name} )"));
        }
    }
    let arg =
        |p: &PhpArray, name: &str| p.get_bytes(name.as_bytes()).cloned().unwrap_or(Value::Null);
    for name in ["walker", "callback", "end-callback"] {
        if !empty(&arg(&parsed, name)) {
            return unsupported(format!("wp_list_comments( {name} )"));
        }
    }
    let kind = arg(&parsed, "type");
    let all = kind == text(b"all");
    let selected: Vec<Row> = match comments {
        Some(comments) => {
            if comments.is_empty() {
                return Ok(None);
            }
            if all {
                comments
            } else {
                by_type(comments, &kind)
            }
        }
        None => {
            if !empty(&arg(&parsed, "page")) || !empty(&arg(&parsed, "per_page")) {
                return unsupported("wp_list_comments page arguments without comments");
            }
            let Some(loaded) = loaded_comments(ctx) else {
                return Ok(None);
            };
            if loaded.is_empty() {
                return Ok(None);
            }
            let chosen = if all { loaded } else { by_type(loaded, &kind) };
            if ctx.theme_state().classic.comments.max_pages != 0 {
                let newest = c::option_bytes(ctx, "default_comments_page")? == b"newest";
                let cpage = super::post::get_query_var(ctx, "cpage")?.map_or(0, |v| v.to_int());
                let value = if newest || cpage != 1 {
                    Value::Int(cpage)
                } else {
                    text(b"")
                };
                parsed.insert(key("cpage"), value);
                parsed.insert(key("page"), Value::Int(0));
                parsed.insert(key("per_page"), Value::Int(0));
            }
            chosen
        }
    };
    if selected.is_empty() {
        return Ok(None);
    }
    if arg(&parsed, "per_page") == text(b"") && c::option(ctx, "page_comments")?.to_bool() {
        let var = super::post::get_query_var(ctx, "comments_per_page")?.unwrap_or(Value::Null);
        parsed.insert(key("per_page"), var);
    }
    if empty(&arg(&parsed, "per_page")) {
        parsed.insert(key("per_page"), Value::Int(0));
        parsed.insert(key("page"), Value::Int(0));
    }
    if arg(&parsed, "max_depth") == text(b"") {
        let depth = if c::option(ctx, "thread_comments")?.to_bool() {
            c::option(ctx, "thread_comments_depth")?
        } else {
            Value::Int(-1)
        };
        parsed.insert(key("max_depth"), depth);
    }
    if arg(&parsed, "page") == text(b"") {
        let var = super::post::get_query_var(ctx, "cpage")?.unwrap_or(text(b""));
        parsed.insert(key("page"), var);
    }
    let page = arg(&parsed, "page").to_int();
    let per_page = arg(&parsed, "per_page").to_int();
    parsed.insert(
        key("page"),
        Value::Int(if page == 0 && per_page != 0 { 1 } else { page }),
    );
    parsed.insert(key("per_page"), Value::Int(per_page));
    if matches!(arg(&parsed, "reverse_top_level"), Value::Null) {
        let desc = c::option_bytes(ctx, "comment_order")? == b"desc";
        parsed.insert(key("reverse_top_level"), Value::Bool(desc));
    }
    let walk = WalkArgs {
        style: arg(&parsed, "style").to_string_bytes(),
        html5: arg(&parsed, "format") == text(b"html5"),
        short_ping: !empty(&arg(&parsed, "short_ping")),
        avatar_size: arg(&parsed, "avatar_size"),
        max_depth: arg(&parsed, "max_depth"),
        all: parsed.clone(),
    };
    super::ob_start(ctx);
    let walked = paged_walk(
        ctx,
        &selected,
        walk.max_depth_int(),
        arg(&parsed, "page").to_int(),
        arg(&parsed, "per_page").to_int(),
        &walk,
    );
    let output = super::ob_get_clean(ctx).unwrap_or_default();
    walked?;
    if empty(&arg(&parsed, "echo")) {
        Ok(Some(output))
    } else {
        echo(ctx, output);
        Ok(None)
    }
}
