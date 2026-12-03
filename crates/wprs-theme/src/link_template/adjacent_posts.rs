//! link-template.php: adjacent posts and their links (get_adjacent_post,
//! get_{next,previous}_post, the *_post_link and *_post_rel_link families,
//! _navigation_markup and the post navigation). The current post is the
//! global post (`feed_state().post`); the main query supplies is_attachment().

use crate::{ThemeContext, ThemeError};
use wprs_feeds::content;
use wprs_hooks::apply_filters;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::Row;
use wprs_query::wp_query::post_id;

fn unsupported<T>(part: &str) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

fn require_unhooked<C: ThemeContext>(ctx: &mut C, hooks: &[&str]) -> Result<(), ThemeError> {
    crate::comments::require_unhooked(ctx, hooks)
}

fn quote(value: &[u8]) -> Result<String, ThemeError> {
    String::from_utf8(wprs_db::esc_sql(value))
        .map(|s| format!("'{s}'"))
        .map_err(|_| ThemeError::Unsupported("non-UTF-8 SQL values".into()))
}

/// The `read_private_posts` capability of the post type's capability set.
fn read_private_cap(post_type: &[u8]) -> String {
    match post_type {
        b"page" => "read_private_pages".into(),
        b"wp_block" => "read_private_blocks".into(),
        b"wp_template" => "read_private_templates".into(),
        b"wp_template_part" => "read_private_template_parts".into(),
        b"wp_global_styles" => "read_private_global_styles".into(),
        b"wp_navigation" => "read_private_navigations".into(),
        b"wp_font_family" => "read_private_font_families".into(),
        b"wp_font_face" => "read_private_font_faces".into(),
        other if wprs_model::registry::post_type(other).is_some() => "read_private_posts".into(),
        other => format!("read_private_{}s", String::from_utf8_lossy(other)),
    }
}

/// `explode( ',', $excluded_terms )` mapped through intval().
fn parse_excluded(excluded: &str) -> Vec<i64> {
    if excluded.is_empty() || excluded == "0" {
        return Vec::new();
    }
    let parts: Vec<&str> = if excluded.contains(" and ") {
        excluded.split(" and ").collect()
    } else {
        excluded.split(',').collect()
    };
    parts
        .into_iter()
        .map(|p| Value::String(p.as_bytes().to_vec()).to_int())
        .collect()
}

/// get_adjacent_post( $in_same_term, $excluded_terms, $previous, $taxonomy ) for `post`.
pub fn get_adjacent_post<C: ThemeContext>(
    ctx: &mut C,
    post: &Row,
    in_same_term: bool,
    excluded_terms: &str,
    previous: bool,
    taxonomy: &str,
) -> Result<Option<Row>, ThemeError> {
    let adjacent = if previous { "previous" } else { "next" };
    require_unhooked(
        ctx,
        &[
            &format!("get_{adjacent}_post_excluded_terms"),
            &format!("get_{adjacent}_post_join"),
            &format!("get_{adjacent}_post_where"),
            &format!("get_{adjacent}_post_sort"),
        ],
    )?;
    let Some(tax) = wprs_model::registry::taxonomy(taxonomy.as_bytes()) else {
        return Ok(None);
    };
    let excluded = parse_excluded(excluded_terms);
    let p = ctx.table_prefix();
    let post_type = content::field(post, "post_type");
    let mut join = String::new();
    let mut filter = String::new();
    if in_same_term || !excluded.is_empty() {
        if in_same_term {
            join.push_str(&format!(
                " INNER JOIN {p}term_relationships AS tr ON p.ID = tr.object_id INNER JOIN {p}term_taxonomy AS tt ON tr.term_taxonomy_id = tt.term_taxonomy_id"
            ));
            filter.push_str(&format!(
                "AND tt.taxonomy = {}",
                quote(taxonomy.as_bytes())?
            ));
            if !tax
                .object_type
                .iter()
                .any(|t| t.as_bytes() == post_type.as_slice())
            {
                return Ok(None);
            }
            let ids = ctx.query_column(&format!(
                "SELECT t.term_id FROM {p}terms AS t INNER JOIN {p}term_taxonomy AS tt ON t.term_id = tt.term_id INNER JOIN {p}term_relationships AS tr ON tr.term_taxonomy_id = tt.term_taxonomy_id WHERE tt.taxonomy IN ({}) AND tr.object_id IN ({}) ORDER BY t.name ASC",
                quote(taxonomy.as_bytes())?,
                post_id(post)
            ))?;
            let terms: Vec<i64> = ids
                .iter()
                .map(|id| Value::String(id.clone()).to_int())
                .filter(|id| !excluded.contains(id))
                .collect();
            if terms.is_empty() {
                return Ok(None);
            }
            let list: Vec<String> = terms.iter().map(i64::to_string).collect();
            filter.push_str(&format!(" AND tt.term_id IN ({})", list.join(",")));
        }
        if !excluded.is_empty() {
            let list: Vec<String> = excluded.iter().map(i64::to_string).collect();
            filter.push_str(&format!(
                " AND p.ID NOT IN ( SELECT tr.object_id FROM {p}term_relationships tr LEFT JOIN {p}term_taxonomy tt ON (tr.term_taxonomy_id = tt.term_taxonomy_id) WHERE tt.term_id IN ({}) )",
                list.join(",")
            ));
        }
    }
    let user = ctx.current_user_id();
    if user != 0 {
        let cap = read_private_cap(&post_type);
        if ctx.theme_can(&cap, &[])? {
            filter.push_str(" AND ( p.post_status = 'publish' OR p.post_status = 'private' )");
        } else {
            filter.push_str(&format!(
                " AND ( p.post_status = 'publish' OR (p.post_author = {user} AND p.post_status = 'private') )"
            ));
        }
    } else {
        filter.push_str(" AND p.post_status = 'publish'");
    }
    let (op, order) = if previous {
        ("<", "DESC")
    } else {
        (">", "ASC")
    };
    let date = quote(&content::field(post, "post_date"))?;
    let id = post_id(post);
    let query = format!(
        "SELECT p.ID FROM {p}posts AS p {join} WHERE (p.post_date {op} {date} OR (p.post_date = {date} AND p.ID {op} {id})) AND p.post_type = {} {filter} ORDER BY p.post_date {order}, p.ID {order} LIMIT 1",
        quote(&post_type)?
    );
    let Some(found) = ctx.query_column(&query)?.into_iter().next() else {
        return Ok(None);
    };
    let found = Value::String(found).to_int();
    Ok(ctx
        .query_rows(&format!(
            "SELECT * FROM {p}posts WHERE ID = {found} LIMIT 1"
        ))?
        .into_iter()
        .next())
}

fn is_attachment<C: ThemeContext>(ctx: &mut C) -> bool {
    ctx.theme_state()
        .main
        .as_ref()
        .is_some_and(|main| main.flags.is_attachment)
}

fn global_post<C: ThemeContext>(ctx: &mut C) -> Option<Row> {
    ctx.feed_state().post.clone()
}

/// get_next_post() / get_previous_post() for the global post.
pub fn get_next_post<C: ThemeContext>(
    ctx: &mut C,
    in_same_term: bool,
    excluded_terms: &str,
    taxonomy: &str,
) -> Result<Option<Row>, ThemeError> {
    match global_post(ctx) {
        Some(post) => get_adjacent_post(ctx, &post, in_same_term, excluded_terms, false, taxonomy),
        None => Ok(None),
    }
}

/// get_previous_post().
pub fn get_previous_post<C: ThemeContext>(
    ctx: &mut C,
    in_same_term: bool,
    excluded_terms: &str,
    taxonomy: &str,
) -> Result<Option<Row>, ThemeError> {
    match global_post(ctx) {
        Some(post) => get_adjacent_post(ctx, &post, in_same_term, excluded_terms, true, taxonomy),
        None => Ok(None),
    }
}

/// The post a link points at: the parent of an attachment for the previous
/// link, otherwise the adjacent post.
fn link_target<C: ThemeContext>(
    ctx: &mut C,
    in_same_term: bool,
    excluded_terms: &str,
    previous: bool,
    taxonomy: &str,
) -> Result<Option<Row>, ThemeError> {
    let Some(post) = global_post(ctx) else {
        // get_post()->post_parent on null is a warning; get_adjacent_post() gives null.
        return if previous && is_attachment(ctx) {
            unsupported("attachment links without a global post")
        } else {
            Ok(None)
        };
    };
    if previous && is_attachment(ctx) {
        let parent = Value::String(content::field(&post, "post_parent")).to_int();
        // get_post( 0 ) falls back to the global post.
        if parent == 0 {
            return Ok(Some(post));
        }
        return crate::comments::get_post(ctx, parent);
    }
    get_adjacent_post(ctx, &post, in_same_term, excluded_terms, previous, taxonomy)
}

fn mysql_date<C: ThemeContext>(ctx: &mut C, post: &Row) -> Result<Vec<u8>, ThemeError> {
    let pattern = crate::date::date_format(ctx)?;
    let date = crate::date::post_datetime(ctx, &content::field(post, "post_date"))?;
    Ok(crate::date::format(ctx, &date, &pattern)?.into_bytes())
}

/// get_adjacent_post_link( $format, $link, $in_same_term, $excluded_terms, $previous, $taxonomy ).
pub fn get_adjacent_post_link<C: ThemeContext>(
    ctx: &mut C,
    format: &[u8],
    link: &[u8],
    in_same_term: bool,
    excluded_terms: &str,
    previous: bool,
    taxonomy: &str,
) -> Result<Vec<u8>, ThemeError> {
    let adjacent = if previous { "previous" } else { "next" };
    require_unhooked(ctx, &[&format!("{adjacent}_post_link")])?;
    let Some(post) = link_target(ctx, in_same_term, excluded_terms, previous, taxonomy)? else {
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
    let id = post_id(&post);
    let title = match apply_filters(ctx, "the_title", Value::String(title), &[Value::Int(id)]) {
        Value::String(s) => s,
        _ => return unsupported("non-string the_title result"),
    };
    let date = mysql_date(ctx, &post)?;
    let permalink = content::get_permalink(ctx, &post)?;
    let rel: &[u8] = if previous { b"prev" } else { b"next" };
    let inlink = content::replace(link, b"%title", &title);
    let inlink = content::replace(&inlink, b"%date", &date);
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

/// get_next_post_link() / get_previous_post_link() / next_post_link() /
/// previous_post_link(): `format` and `link` default as in PHP when `None`.
pub fn get_next_post_link<C: ThemeContext>(
    ctx: &mut C,
    format: Option<&str>,
    link: Option<&str>,
    in_same_term: bool,
    excluded_terms: &str,
    taxonomy: &str,
) -> Result<Vec<u8>, ThemeError> {
    get_adjacent_post_link(
        ctx,
        format.unwrap_or("%link &raquo;").as_bytes(),
        link.unwrap_or("%title").as_bytes(),
        in_same_term,
        excluded_terms,
        false,
        taxonomy,
    )
}

/// get_previous_post_link().
pub fn get_previous_post_link<C: ThemeContext>(
    ctx: &mut C,
    format: Option<&str>,
    link: Option<&str>,
    in_same_term: bool,
    excluded_terms: &str,
    taxonomy: &str,
) -> Result<Vec<u8>, ThemeError> {
    get_adjacent_post_link(
        ctx,
        format.unwrap_or("&laquo; %link").as_bytes(),
        link.unwrap_or("%title").as_bytes(),
        in_same_term,
        excluded_terms,
        true,
        taxonomy,
    )
}

/// adjacent_post_link() and its next/previous wrappers: echo the link.
pub fn echo_link<C: ThemeContext>(ctx: &mut C, link: Vec<u8>) {
    crate::classic::echo(ctx, link);
}

/// get_adjacent_post_rel_link( $title, $in_same_term, $excluded_terms, $previous, $taxonomy ).
pub fn get_adjacent_post_rel_link<C: ThemeContext>(
    ctx: &mut C,
    title: &str,
    in_same_term: bool,
    excluded_terms: &str,
    previous: bool,
    taxonomy: &str,
) -> Result<Option<Vec<u8>>, ThemeError> {
    let adjacent = if previous { "previous" } else { "next" };
    require_unhooked(ctx, &[&format!("{adjacent}_post_rel_link")])?;
    let Some(post) = link_target(ctx, in_same_term, excluded_terms, previous, taxonomy)? else {
        return Ok(None);
    };
    let mut post_title = content::the_title_attribute(ctx, &post)?;
    if post_title.is_empty() || post_title == b"0" {
        post_title = if previous {
            b"Previous Post".to_vec()
        } else {
            b"Next Post".to_vec()
        };
    }
    let date = mysql_date(ctx, &post)?;
    let title = content::replace(title.as_bytes(), b"%title", &post_title);
    let title = content::replace(&title, b"%date", &date);
    let permalink = content::get_permalink(ctx, &post)?;
    let attr = content::esc_attr(ctx, &title)?;
    Ok(Some(
        [
            if previous {
                b"<link rel='prev' title='".as_slice()
            } else {
                b"<link rel='next' title='"
            },
            &attr,
            b"' href='",
            &permalink,
            b"' />\n",
        ]
        .concat(),
    ))
}

/// adjacent_posts_rel_link(): the previous then the next link.
pub fn adjacent_posts_rel_link<C: ThemeContext>(
    ctx: &mut C,
    title: &str,
    in_same_term: bool,
    excluded_terms: &str,
    taxonomy: &str,
) -> Result<Vec<u8>, ThemeError> {
    let mut out =
        get_adjacent_post_rel_link(ctx, title, in_same_term, excluded_terms, true, taxonomy)?
            .unwrap_or_default();
    out.extend(
        get_adjacent_post_rel_link(ctx, title, in_same_term, excluded_terms, false, taxonomy)?
            .unwrap_or_default(),
    );
    Ok(out)
}

/// adjacent_posts_rel_link_wp_head().
pub fn adjacent_posts_rel_link_wp_head<C: ThemeContext>(
    ctx: &mut C,
) -> Result<Vec<u8>, ThemeError> {
    let main = crate::classic::conditional::main_query(ctx)?;
    if !main.flags.is_single || main.flags.is_attachment {
        return Ok(Vec::new());
    }
    adjacent_posts_rel_link(ctx, "%title", false, "", "category")
}

/// _navigation_markup( $links, $css_class, $screen_reader_text, $aria_label ).
pub fn navigation_markup<C: ThemeContext>(
    ctx: &mut C,
    links: &[u8],
    css_class: &str,
    screen_reader_text: &str,
    aria_label: &str,
) -> Result<Vec<u8>, ThemeError> {
    let empty = |s: &str| s.is_empty() || s == "0";
    let screen_reader_text = if empty(screen_reader_text) {
        "Posts navigation"
    } else {
        screen_reader_text
    };
    let aria_label = if empty(aria_label) {
        screen_reader_text
    } else {
        aria_label
    };
    let default_template = b"\n\t<nav class=\"navigation %1$s\" aria-label=\"%4$s\">\n\t\t<h2 class=\"screen-reader-text\">%2$s</h2>\n\t\t<div class=\"nav-links\">%3$s</div>\n\t</nav>";
    let filtered = wprs_hooks::apply_filters(
        ctx,
        "navigation_markup_template",
        Value::String(default_template.to_vec()),
        &[Value::String(css_class.as_bytes().to_vec())],
    );
    let template = match filtered {
        Value::String(s) => s,
        Value::Null | Value::Bool(false) => Vec::new(),
        other => other.to_string_bytes(),
    };
    let class = crate::page::sanitize_html_class_plain(css_class.as_bytes());
    let text = crate::classic::general::esc_html(ctx, screen_reader_text.as_bytes())?;
    let aria = crate::classic::general::esc_attr(ctx, aria_label.as_bytes())?;
    let args: [&[u8]; 4] = [&class, &text, links, &aria];
    let mut out = Vec::with_capacity(template.len() + links.len() + 64);
    let mut i = 0;
    let mut next_seq = 0usize;
    while i < template.len() {
        if template[i] == b'%' {
            if i + 1 < template.len() && template[i + 1] == b'%' {
                out.push(b'%');
                i += 2;
                continue;
            }
            if i + 1 < template.len() && template[i + 1] == b's' {
                if let Some(arg) = args.get(next_seq) {
                    out.extend_from_slice(arg);
                }
                next_seq += 1;
                i += 2;
                continue;
            }
            if i + 3 < template.len()
                && (b'1'..=b'4').contains(&template[i + 1])
                && template[i + 2] == b'$'
                && template[i + 3] == b's'
            {
                let idx = (template[i + 1] - b'1') as usize;
                out.extend_from_slice(args[idx]);
                i += 4;
                continue;
            }
        }
        out.push(template[i]);
        i += 1;
    }
    Ok(out)
}

/// get_the_post_navigation( $args ) with every argument given (`None` keeps the default).
#[derive(Default)]
pub struct NavigationArgs<'a> {
    pub prev_text: Option<&'a str>,
    pub next_text: Option<&'a str>,
    pub in_same_term: bool,
    pub excluded_terms: &'a str,
    pub taxonomy: Option<&'a str>,
    pub screen_reader_text: Option<&'a str>,
    pub aria_label: Option<&'a str>,
    pub class: Option<&'a str>,
}

/// get_the_post_navigation().
pub fn get_the_post_navigation<C: ThemeContext>(
    ctx: &mut C,
    args: &NavigationArgs,
) -> Result<Vec<u8>, ThemeError> {
    fn filled(s: Option<&str>) -> Option<&str> {
        s.filter(|s| !s.is_empty() && *s != "0")
    }
    let screen_reader_text = filled(args.screen_reader_text);
    let aria_label = match filled(args.aria_label) {
        Some(label) => label,
        None if screen_reader_text.is_some() => screen_reader_text.unwrap_or_default(),
        None => args.aria_label.unwrap_or("Posts"),
    };
    let taxonomy = args.taxonomy.unwrap_or("category");
    let previous = get_previous_post_link(
        ctx,
        Some("<div class=\"nav-previous\">%link</div>"),
        Some(args.prev_text.unwrap_or("%title")),
        args.in_same_term,
        args.excluded_terms,
        taxonomy,
    )?;
    let next = get_next_post_link(
        ctx,
        Some("<div class=\"nav-next\">%link</div>"),
        Some(args.next_text.unwrap_or("%title")),
        args.in_same_term,
        args.excluded_terms,
        taxonomy,
    )?;
    let truthy = |b: &[u8]| !b.is_empty() && b != b"0";
    if truthy(&previous) || truthy(&next) {
        return navigation_markup(
            ctx,
            &[previous, next].concat(),
            args.class.unwrap_or("post-navigation"),
            screen_reader_text.unwrap_or("Post navigation"),
            aria_label,
        );
    }
    Ok(Vec::new())
}

fn var(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn list(values: impl IntoIterator<Item = Value>) -> Value {
    let mut array = PhpArray::new();
    for (index, value) in values.into_iter().enumerate() {
        array.insert(Key::Int(index as i64), value);
    }
    Value::Array(array)
}

/// get_boundary_post( $in_same_term, $excluded_terms, $start, $taxonomy ): the
/// get_posts() result for the global post (empty when there is none).
pub fn get_boundary_post<C: ThemeContext>(
    ctx: &mut C,
    in_same_term: bool,
    excluded_terms: &str,
    start: bool,
    taxonomy: &str,
) -> Result<Vec<Row>, ThemeError> {
    let main = crate::classic::conditional::main_query(ctx)?;
    let Some(post) = global_post(ctx) else {
        return Ok(Vec::new());
    };
    if !main.flags.is_single
        || main.flags.is_attachment
        || wprs_model::registry::taxonomy(taxonomy.as_bytes()).is_none()
    {
        return Ok(Vec::new());
    }
    let mut vars = PhpArray::new();
    let mut set = |name: &str, value: Value| vars.insert(var(name), value);
    set("posts_per_page", Value::Int(1));
    set(
        "order",
        Value::String(if start {
            b"ASC".to_vec()
        } else {
            b"DESC".to_vec()
        }),
    );
    set("update_post_term_cache", Value::Bool(false));
    set("update_post_meta_cache", Value::Bool(false));
    let excluded = parse_excluded(excluded_terms);
    if in_same_term || !excluded.is_empty() {
        let mut terms: Vec<i64> = Vec::new();
        if in_same_term {
            let p = ctx.table_prefix();
            terms = ctx
                .query_column(&format!(
                    "SELECT t.term_id FROM {p}terms AS t INNER JOIN {p}term_taxonomy AS tt ON t.term_id = tt.term_id INNER JOIN {p}term_relationships AS tr ON tr.term_taxonomy_id = tt.term_taxonomy_id WHERE tt.taxonomy IN ({}) AND tr.object_id IN ({}) ORDER BY t.name ASC",
                    quote(taxonomy.as_bytes())?,
                    post_id(&post)
                ))?
                .into_iter()
                .map(|id| Value::String(id).to_int())
                .collect();
        }
        let inverse: Vec<i64> = excluded
            .iter()
            .filter(|id| !terms.contains(id))
            .map(|id| id * -1)
            .collect();
        let merged: Vec<Value> = terms
            .iter()
            .chain(&inverse)
            .map(|id| Value::Int(*id))
            .collect();
        let mut clause = PhpArray::new();
        clause.insert(var("taxonomy"), Value::String(taxonomy.as_bytes().to_vec()));
        clause.insert(var("terms"), list(merged));
        set("tax_query", list([Value::Array(clause)]));
    }
    // get_posts() defaults, then WP_Query::query().
    set("numberposts", Value::Int(5));
    set("category", Value::Int(0));
    set("orderby", Value::String(b"date".to_vec()));
    set("include", list([]));
    set("exclude", list([]));
    set("meta_key", Value::String(Vec::new()));
    set("meta_value", Value::String(Vec::new()));
    set("post_type", Value::String(b"post".to_vec()));
    set("suppress_filters", Value::Bool(true));
    set("ignore_sticky_posts", Value::Bool(true));
    set("no_found_rows", Value::Bool(true));
    let mut query = wprs_query::wp_query::WpQuery::default();
    query
        .query(ctx, vars)
        .map_err(|e| ThemeError::Unsupported(e.to_string()))?;
    Ok(query.posts)
}
