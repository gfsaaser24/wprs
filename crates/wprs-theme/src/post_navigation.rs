//! blocks/post-navigation-link.php with link-template.php's adjacent posts.
use crate::blocks::{attribute, wrapper};
use crate::{ThemeContext, ThemeError};
use wprs_blocks::Block;
use wprs_feeds::content;
use wprs_hooks::apply_filters;
use wprs_php::Value;
use wprs_query::Row;

fn unsupported<T>(part: &str) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

fn require_unhooked<C: ThemeContext>(ctx: &mut C, hook: &str) -> Result<(), ThemeError> {
    if ctx.hooks().has(hook, None, None).to_bool() {
        return unsupported(&format!("{hook} callbacks"));
    }
    Ok(())
}

fn quote(value: &[u8]) -> Result<String, ThemeError> {
    let escaped = wprs_db::esc_sql(value);
    String::from_utf8(escaped)
        .map(|s| format!("'{s}'"))
        .map_err(|_| ThemeError::Unsupported("non-UTF-8 SQL values".into()))
}

/// get_adjacent_post( false, '', $previous ) for an anonymous request.
fn adjacent_post<C: ThemeContext>(ctx: &mut C, previous: bool) -> Result<Option<Row>, ThemeError> {
    let Some(post) = ctx.feed_state().post.clone() else {
        return Ok(None);
    };
    let adjacent = if previous { "previous" } else { "next" };
    for hook in [
        format!("get_{adjacent}_post_excluded_terms"),
        format!("get_{adjacent}_post_join"),
        format!("get_{adjacent}_post_where"),
        format!("get_{adjacent}_post_sort"),
    ] {
        require_unhooked(ctx, &hook)?;
    }
    let user = ctx.current_user_id();
    let mut status = "p.post_status = 'publish'".to_string();
    if user != 0 {
        let cap = if content::field(&post, "post_type") == b"page" {
            "read_private_pages"
        } else {
            "read_private_posts"
        };
        if ctx.theme_can(cap, &[])? {
            status = "(p.post_status = 'publish' OR p.post_status = 'private')".into();
        } else {
            status = format!(
                "(p.post_status = 'publish' OR (p.post_status = 'private' AND p.post_author = {user}))"
            );
        }
    }
    let date = quote(&content::field(&post, "post_date"))?;
    let id = wprs_query::wp_query::post_id(&post);
    let post_type = quote(&content::field(&post, "post_type"))?;
    let (op, order) = if previous {
        ("<", "DESC")
    } else {
        (">", "ASC")
    };
    let p = ctx.table_prefix();
    let query = format!(
        "SELECT p.ID FROM {p}posts AS p  WHERE (p.post_date {op} {date} OR (p.post_date = {date} AND p.ID {op} {id})) AND p.post_type = {post_type}  AND {status} ORDER BY p.post_date {order}, p.ID {order} LIMIT 1"
    );
    let Some(found) = ctx.query_column(&query)?.into_iter().next() else {
        return Ok(None);
    };
    let found = Value::String(found).to_int();
    let rows = ctx.query_rows(&format!(
        "SELECT * FROM {p}posts WHERE ID = {found} LIMIT 1"
    ))?;
    Ok(rows.into_iter().next())
}

/// get_adjacent_post_link( $format, $link, false, '', $previous ).
pub(crate) fn adjacent_post_link<C: ThemeContext>(
    ctx: &mut C,
    format: &[u8],
    link: &[u8],
    previous: bool,
) -> Result<Vec<u8>, ThemeError> {
    let adjacent = if previous { "previous" } else { "next" };
    require_unhooked(ctx, &format!("{adjacent}_post_link"))?;
    let main = ctx.theme_state().main.clone().unwrap_or_default();
    if previous && main.flags.is_attachment {
        return unsupported("attachment parent post links");
    }
    let Some(post) = adjacent_post(ctx, previous)? else {
        return Ok(Vec::new());
    };
    let mut title = content::field(&post, "post_title");
    if title.is_empty() || title == b"0" {
        title = if previous {
            b"Previous Post".to_vec()
        } else {
            b"Next Post".to_vec()
        };
    }
    let id = wprs_query::wp_query::post_id(&post);
    let title = match apply_filters(ctx, "the_title", Value::String(title), &[Value::Int(id)]) {
        Value::String(s) => s,
        _ => return unsupported("non-string the_title result"),
    };
    if link.windows(5).any(|w| w == b"%date") {
        return unsupported("%date in adjacent post links");
    }
    let permalink = content::get_permalink(ctx, &post)?;
    let rel: &[u8] = if previous { b"prev" } else { b"next" };
    let inlink = content::replace(link, b"%title", &title);
    let inlink = [
        b"<a href=\"".as_slice(),
        &permalink,
        b"\" rel=\"",
        rel,
        b"\">",
        &inlink,
        b"</a>",
    ]
    .concat();
    Ok(content::replace(format, b"%link", &inlink))
}

fn plain(label: &[u8]) -> Result<Vec<u8>, ThemeError> {
    if label.iter().any(|c| matches!(c, b'<' | b'>' | b'&')) {
        return unsupported("post navigation labels with markup or entities");
    }
    Ok(label.to_vec())
}

/// render_block_core_post_navigation_link.
pub fn render<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<Vec<u8>, ThemeError> {
    let main = ctx.theme_state().main.clone().unwrap_or_default();
    if !main.flags.is_singular {
        return Ok(Vec::new());
    }
    let kind = match attribute(block, &["type"]) {
        Some(Value::String(s)) => s.clone(),
        None => b"next".to_vec(),
        Some(_) => return Ok(Vec::new()),
    };
    let next = match kind.as_slice() {
        b"next" => true,
        b"previous" => false,
        _ => return Ok(Vec::new()),
    };
    let kind = String::from_utf8_lossy(&kind).into_owned();
    let mut classes = format!("post-navigation-link-{kind}");
    if let Some(Value::String(align)) = attribute(block, &["textAlign"]) {
        classes.push_str(&format!(
            " has-text-align-{}",
            String::from_utf8_lossy(align)
        ));
    }
    let attributes = wrapper(ctx, block, classes.as_bytes())?;
    let mut format = b"%link".to_vec();
    let mut link = if next {
        b"Next".to_vec()
    } else {
        b"Previous".to_vec()
    };
    let mut label = Vec::new();
    if let Some(Value::String(given)) = attribute(block, &["label"])
        && !given.is_empty()
        && given != b"0"
    {
        label = plain(given)?;
        link = label.clone();
    }
    let truthy = |name: &str| attribute(block, &[name]).is_some_and(Value::to_bool);
    if truthy("showTitle") {
        if !truthy("linkLabel") {
            if !label.is_empty() {
                format = [
                    b"<span class=\"post-navigation-link__label\">".as_slice(),
                    &label,
                    b"</span> %link",
                ]
                .concat();
            }
            link = b"%title".to_vec();
        } else if !label.is_empty() {
            link = [
                b"<span class=\"post-navigation-link__label\">".as_slice(),
                &label,
                b"</span> <span class=\"post-navigation-link__title\">%title</span>",
            ]
            .concat();
        } else {
            let prefix: &[u8] = if next { b"Next:" } else { b"Previous:" };
            link = [
                b"<span class=\"post-navigation-link__label\">".as_slice(),
                prefix,
                b"</span> <span class=\"post-navigation-link__title\">%title</span>",
            ]
            .concat();
        }
    }
    if let Some(Value::String(arrow)) = attribute(block, &["arrow"]) {
        let symbol = match (arrow.as_slice(), next) {
            (b"arrow", true) => Some("→"),
            (b"arrow", false) => Some("←"),
            (b"chevron", true) => Some("»"),
            (b"chevron", false) => Some("«"),
            _ => None,
        };
        if let Some(symbol) = symbol {
            let arrow = String::from_utf8_lossy(arrow);
            format = if next {
                format!("%link<span class=\"wp-block-post-navigation-link__arrow-next is-arrow-{arrow}\" aria-hidden=\"true\">{symbol}</span>").into_bytes()
            } else {
                format!("<span class=\"wp-block-post-navigation-link__arrow-previous is-arrow-{arrow}\" aria-hidden=\"true\">{symbol}</span>%link").into_bytes()
            };
        }
    }
    if matches!(attribute(block, &["taxonomy"]), Some(Value::String(t)) if !t.is_empty() && t != b"0")
    {
        return unsupported("post navigation links in the same term");
    }
    let content = adjacent_post_link(ctx, &format, &link, !next)?;
    Ok([b"<div ".as_slice(), &attributes, b">", &content, b"</div>"].concat())
}

/// The dynamic blocks this module renders (their render_callback).
pub(crate) fn renderers<C: crate::ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    use crate::blocks::Renderer;
    vec![Renderer::new(
        b"core/post-navigation-link",
        |ctx, block, _| render(ctx, block),
    )]
}
