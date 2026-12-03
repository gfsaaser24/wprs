//! The Loop and post-template.php / category-template.php /
//! post-thumbnail-template.php tags for classic templates, over the main
//! query and the global post.
use super::{echo, take_hook_error};
use crate::{ThemeContext, ThemeError};
use wprs_feeds::content;
use wprs_hooks::{apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::{Row, wp_query::post_id};

fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

fn string(value: Value, what: &str) -> Result<Vec<u8>, ThemeError> {
    match value {
        Value::String(s) => Ok(s),
        Value::Null | Value::Bool(false) => Ok(Vec::new()),
        Value::Int(n) => Ok(n.to_string().into_bytes()),
        _ => unsupported(format!("non-string {what} results")),
    }
}

/// The global post (`get_post()`).
pub fn the_post_row<C: ThemeContext>(ctx: &mut C) -> Result<Row, ThemeError> {
    match ctx.feed_state().post.clone() {
        Some(post) => Ok(post),
        None => unsupported("post template tags without a global post"),
    }
}

/// `while ( have_posts() ) { the_post(); ... }` over the main query.
/// `loop_start`, `the_post` and `loop_end` must be unhooked.
pub fn each_post<C: ThemeContext>(
    ctx: &mut C,
    mut body: impl FnMut(&mut C) -> Result<(), ThemeError>,
) -> Result<bool, ThemeError> {
    crate::comments::require_unhooked(
        ctx,
        &["loop_start", "the_post", "loop_end", "loop_no_results"],
    )?;
    let main = super::conditional::main_query(ctx)?;
    if main.posts.is_empty() {
        return Ok(false);
    }
    // update_post_author_caches() and the term caches: cache warming only.
    for post in &main.posts {
        ctx.feed_state().media.in_the_loop = true;
        ctx.feed_state().media.main_loop_started = true;
        ctx.feed_state().post = Some(post.clone());
        content::setup_postdata(ctx, &main, post);
        body(ctx)?;
    }
    // have_posts() at the end: loop_end, rewind_posts(); the global post
    // stays the last one.
    ctx.feed_state().media.in_the_loop = false;
    Ok(true)
}

/// have_posts() before the loop.
pub fn have_posts<C: ThemeContext>(ctx: &mut C) -> Result<bool, ThemeError> {
    Ok(!super::conditional::main_query(ctx)?.posts.is_empty())
}

/// get_the_ID().
pub fn get_the_id<C: ThemeContext>(ctx: &mut C) -> Result<i64, ThemeError> {
    Ok(post_id(&the_post_row(ctx)?))
}

/// get_post_type().
pub fn get_post_type<C: ThemeContext>(ctx: &mut C) -> Result<Vec<u8>, ThemeError> {
    Ok(content::field(&the_post_row(ctx)?, "post_type"))
}

/// post_class(): ` class="..."`.
pub fn post_class<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    let post = the_post_row(ctx)?;
    let main = super::conditional::main_query(ctx)?;
    let classes = crate::query_loop::get_post_class(ctx, &post, &main, None)?;
    echo(ctx, [b"class=\"".as_slice(), &classes, b"\""].concat());
    Ok(())
}

/// get_post_format(): None is `false`.
pub fn get_post_format<C: ThemeContext>(ctx: &mut C) -> Result<Option<Vec<u8>>, ThemeError> {
    let post = the_post_row(ctx)?;
    get_post_format_for(ctx, &post)
}

/// get_post_format( $post ) with an explicit post.
pub fn get_post_format_for<C: ThemeContext>(
    ctx: &mut C,
    post: &wprs_query::Row,
) -> Result<Option<Vec<u8>>, ThemeError> {
    // post_type_supports( $type, 'post-formats' ): only posts.
    if content::field(post, "post_type") != b"post" {
        return Ok(None);
    }
    let terms = wprs_feeds::terms::get_the_terms(ctx, post_id(post), "post_format")?;
    Ok(terms
        .first()
        .map(|term| content::replace(&content::field(term, "slug"), b"post-format-", b"")))
}

/// get_the_title().
pub fn get_the_title<C: ThemeContext>(ctx: &mut C) -> Result<Vec<u8>, ThemeError> {
    let post = the_post_row(ctx)?;
    let title = content::get_the_title(ctx, &post)?;
    take_hook_error(ctx)?;
    Ok(title)
}

/// the_title( $before, $after ).
pub fn the_title<C: ThemeContext>(
    ctx: &mut C,
    before: &[u8],
    after: &[u8],
) -> Result<(), ThemeError> {
    let title = get_the_title(ctx)?;
    if title.is_empty() {
        return Ok(());
    }
    echo(ctx, [before, &title, after].concat());
    Ok(())
}

/// get_permalink().
pub fn get_permalink<C: ThemeContext>(ctx: &mut C) -> Result<Vec<u8>, ThemeError> {
    let post = the_post_row(ctx)?;
    Ok(content::get_permalink(ctx, &post)?)
}

/// the_permalink(): esc_url( apply_filters( 'the_permalink', ... ) ).
pub fn the_permalink<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    let permalink = get_permalink(ctx)?;
    let post = the_post_row(ctx)?;
    let filtered = apply_filters(
        ctx,
        "the_permalink",
        Value::String(permalink),
        &[content::post_value(&post)],
    );
    take_hook_error(ctx)?;
    let url = string(filtered, "the_permalink")?;
    let url = content::esc_url(ctx, &url)?;
    echo(ctx, url);
    Ok(())
}

/// the_excerpt().
pub fn the_excerpt<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    let post = the_post_row(ctx)?;
    let excerpt = content::get_the_excerpt(ctx, &post)?;
    take_hook_error(ctx)?;
    let excerpt = content::the_excerpt(ctx, &excerpt)?;
    take_hook_error(ctx)?;
    echo(ctx, excerpt);
    Ok(())
}

/// get_the_date( $format ): the date_format option when `format` is empty.
pub fn get_the_date<C: ThemeContext>(ctx: &mut C, format: &str) -> Result<Vec<u8>, ThemeError> {
    let post = the_post_row(ctx)?;
    get_the_date_of(ctx, format, &post)
}

/// get_the_date( $format, $post ) for another post.
pub fn get_the_date_of<C: ThemeContext>(
    ctx: &mut C,
    format: &str,
    post: &Row,
) -> Result<Vec<u8>, ThemeError> {
    let post = post.clone();
    let pattern = if format.is_empty() {
        crate::date::date_format(ctx)?
    } else {
        format.to_owned()
    };
    let date = crate::date::post_datetime(ctx, &content::field(&post, "post_date"))?;
    crate::comments::require_unhooked(ctx, &["get_post_time"])?;
    let text = crate::date::format(ctx, &date, &pattern)?;
    let filtered = apply_filters(
        ctx,
        "get_the_date",
        Value::String(text.into_bytes()),
        &[
            Value::String(format.as_bytes().to_vec()),
            content::post_value(&post),
        ],
    );
    take_hook_error(ctx)?;
    string(filtered, "get_the_date")
}

/// is_sticky() for the global post.
pub fn is_sticky<C: ThemeContext>(ctx: &mut C) -> Result<bool, ThemeError> {
    let id = get_the_id(ctx)?;
    let sticky = match wprs_options::get(ctx, "sticky_posts", None)? {
        Value::Array(ids) => ids.iter().any(|(_, v)| v.to_int() == id),
        _ => false,
    };
    let filtered = apply_filters(ctx, "is_sticky", Value::Bool(sticky), &[Value::Int(id)]);
    take_hook_error(ctx)?;
    Ok(filtered.to_bool())
}

fn terms<C: ThemeContext>(ctx: &mut C, taxonomy: &str) -> Result<Vec<Row>, ThemeError> {
    let post = the_post_row(ctx)?;
    crate::comments::require_unhooked(ctx, &["get_the_terms"])?;
    Ok(wprs_feeds::terms::get_the_terms(
        ctx,
        post_id(&post),
        taxonomy,
    )?)
}

/// has_category() / has_tag() for the global post.
pub fn has_term<C: ThemeContext>(ctx: &mut C, taxonomy: &str) -> Result<bool, ThemeError> {
    Ok(!terms(ctx, taxonomy)?.is_empty())
}

/// get_the_category_list( $separator ) with a non-empty separator and no
/// parents.
pub fn get_the_category_list<C: ThemeContext>(
    ctx: &mut C,
    separator: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    if separator.is_empty() {
        return unsupported("get_the_category_list() without a separator");
    }
    crate::comments::require_unhooked(ctx, &["the_category_list", "get_the_categories"])?;
    let post_type = get_post_type(ctx)?;
    let categories = if post_type == b"post" {
        Some(terms(ctx, "category")?)
    } else {
        None
    };
    let list = match categories {
        None => Vec::new(),
        Some(categories) if categories.is_empty() => b"Uncategorized".to_vec(),
        Some(categories) => {
            let pretty = !crate::page::option(ctx, "permalink_structure")?.is_empty();
            let rel: &[u8] = if pretty {
                b"rel=\"category tag\""
            } else {
                b"rel=\"category\""
            };
            let mut list = Vec::new();
            for (i, category) in categories.iter().enumerate() {
                if i > 0 {
                    list.extend(separator);
                }
                let link = wprs_feeds::permalinks::get_term_link(ctx, category)?;
                let link = content::esc_url(ctx, &link)?;
                list.extend(b"<a href=\"");
                list.extend(link);
                list.extend(b"\" ");
                list.extend(rel);
                list.extend(b">");
                list.extend(content::field(category, "name"));
                list.extend(b"</a>");
            }
            list
        }
    };
    let filtered = apply_filters(
        ctx,
        "the_category",
        Value::String(list),
        &[Value::String(separator.to_vec()), Value::String(Vec::new())],
    );
    take_hook_error(ctx)?;
    string(filtered, "the_category")
}

/// get_the_tag_list( $before, $sep, $after ): None is `false`.
pub fn get_the_tag_list<C: ThemeContext>(
    ctx: &mut C,
    before: &[u8],
    separator: &[u8],
    after: &[u8],
) -> Result<Option<Vec<u8>>, ThemeError> {
    let tags = terms(ctx, "post_tag")?;
    let list = if tags.is_empty() {
        None
    } else {
        let mut links = PhpArray::new();
        for (i, tag) in tags.iter().enumerate() {
            let link = wprs_feeds::permalinks::get_term_link(ctx, tag)?;
            let link = content::esc_url(ctx, &link)?;
            links.insert(
                Key::Int(i as i64),
                Value::String(
                    [
                        b"<a href=\"".as_slice(),
                        &link,
                        b"\" rel=\"tag\">",
                        &content::field(tag, "name"),
                        b"</a>",
                    ]
                    .concat(),
                ),
            );
        }
        let filtered = apply_filters(ctx, "term_links-post_tag", Value::Array(links), &[]);
        take_hook_error(ctx)?;
        let Value::Array(links) = filtered else {
            return unsupported("non-array term_links-post_tag results");
        };
        let mut parts = Vec::new();
        for (_, link) in links.iter() {
            parts.push(string(link.clone(), "term_links-post_tag")?);
        }
        Some([before, &parts.join(separator), after].concat())
    };
    let post = the_post_row(ctx)?;
    let filtered = apply_filters(
        ctx,
        "the_tags",
        list.clone().map_or(Value::Bool(false), Value::String),
        &[
            Value::String(before.to_vec()),
            Value::String(separator.to_vec()),
            Value::String(after.to_vec()),
            Value::Int(post_id(&post)),
        ],
    );
    take_hook_error(ctx)?;
    Ok(match filtered {
        Value::String(s) => Some(s),
        Value::Bool(false) | Value::Null => None,
        _ => return unsupported("non-string the_tags results"),
    })
}

/// edit_post_link(): printed only for users who can edit the post.
pub fn edit_post_link<C: ThemeContext>(
    ctx: &mut C,
    text: &[u8],
    before: &[u8],
    after: &[u8],
) -> Result<(), ThemeError> {
    let Some(url) = get_edit_post_link(ctx)? else {
        return Ok(());
    };
    let id = get_the_id(ctx)?;
    let href = content::esc_url(ctx, &url)?;
    let link = [
        b"<a class=\"post-edit-link\" href=\"".as_slice(),
        &href,
        b"\">",
        text,
        b"</a>",
    ]
    .concat();
    let link = apply_filters(
        ctx,
        "edit_post_link",
        Value::String(link),
        &[Value::Int(id), Value::String(text.to_vec())],
    );
    take_hook_error(ctx)?;
    let link = string(link, "edit_post_link")?;
    echo(ctx, [before, link.as_slice(), after].concat());
    Ok(())
}

/// admin_url( $path ) on an http site, with no site_url/admin_url filters.
pub fn admin_url<C: ThemeContext>(ctx: &mut C, path: &str) -> Result<Vec<u8>, ThemeError> {
    crate::comments::require_unhooked(ctx, &["site_url", "admin_url"])?;
    let Value::String(site) = wprs_options::get(ctx, "siteurl", None)? else {
        return unsupported("non-string siteurl");
    };
    if !(site.starts_with(b"http://") || site.starts_with(b"https://")) {
        return unsupported("non-HTTP(S) siteurl for admin URLs");
    }
    Ok([site.as_slice(), b"/wp-admin/", path.as_bytes()].concat())
}

/// get_edit_post_link( $post, 'display' ) for the global post: None for
/// users who cannot edit it.
pub fn get_edit_post_link<C: ThemeContext>(ctx: &mut C) -> Result<Option<Vec<u8>>, ThemeError> {
    let post = the_post_row(ctx)?;
    let id = post_id(&post);
    let post_type = content::field(&post, "post_type");
    if !matches!(post_type.as_slice(), b"post" | b"page" | b"attachment") {
        return unsupported("edit links for other post types");
    }
    if !ctx.theme_can("edit_post", &[Value::Int(id)])? {
        return Ok(None);
    }
    let link = admin_url(ctx, &format!("post.php?post={id}&amp;action=edit"))?;
    let link = apply_filters(
        ctx,
        "get_edit_post_link",
        Value::String(link),
        &[Value::Int(id), Value::String(b"display".to_vec())],
    );
    take_hook_error(ctx)?;
    match link {
        Value::String(link) if !link.is_empty() => Ok(Some(link)),
        Value::String(_) | Value::Null | Value::Bool(false) => Ok(None),
        _ => unsupported("non-string get_edit_post_link results"),
    }
}

/// get_post_thumbnail_id() for the global post: 0 without one.
pub fn get_post_thumbnail_id<C: ThemeContext>(ctx: &mut C) -> Result<i64, ThemeError> {
    let post = the_post_row(ctx)?;
    let id = post_id(&post);
    let thumbnail = wprs_query::cache::get_meta_single(
        ctx,
        wprs_query::cache::MetaGroup::Post,
        id,
        b"_thumbnail_id",
    )?
    .map_or(0, |v| Value::String(v).to_int());
    let filtered = apply_filters(
        ctx,
        "post_thumbnail_id",
        Value::Int(thumbnail),
        &[content::post_value(&post)],
    );
    take_hook_error(ctx)?;
    Ok(filtered.to_int())
}

/// has_post_thumbnail() for the global post.
pub fn has_post_thumbnail<C: ThemeContext>(ctx: &mut C) -> Result<bool, ThemeError> {
    let thumbnail = get_post_thumbnail_id(ctx)?;
    let id = get_the_id(ctx)?;
    let filtered = apply_filters(
        ctx,
        "has_post_thumbnail",
        Value::Bool(thumbnail != 0),
        &[Value::Int(id), Value::Int(thumbnail)],
    );
    take_hook_error(ctx)?;
    Ok(filtered.to_bool())
}

/// `get_post_thumbnail_id( $post )` for an explicit post ID (0 when missing).
pub fn get_post_thumbnail_id_for<C: ThemeContext>(
    ctx: &mut C,
    post_id_val: i64,
) -> Result<i64, ThemeError> {
    let Some(post) = crate::comments::get_post(ctx, post_id_val)? else {
        return Ok(0);
    };
    let id = post_id(&post);
    let thumbnail = wprs_query::cache::get_meta_single(
        ctx,
        wprs_query::cache::MetaGroup::Post,
        id,
        b"_thumbnail_id",
    )?
    .map_or(0, |v| Value::String(v).to_int());
    let filtered = apply_filters(
        ctx,
        "post_thumbnail_id",
        Value::Int(thumbnail),
        &[content::post_value(&post)],
    );
    take_hook_error(ctx)?;
    Ok(filtered.to_int())
}

/// `update_post_thumbnail_cache( $wp_query )`: primes post cache for thumbnail
/// IDs of the given post IDs (returns the list of primed thumbnail IDs).
pub fn update_post_thumbnail_cache<C: ThemeContext>(
    ctx: &mut C,
    post_ids: &[i64],
) -> Result<Vec<i64>, ThemeError> {
    let mut thumb_ids = Vec::new();
    for &pid in post_ids {
        if let Some(raw) = wprs_query::cache::get_meta_single(
            ctx,
            wprs_query::cache::MetaGroup::Post,
            pid,
            b"_thumbnail_id",
        )? {
            let tid = Value::String(raw).to_int();
            if tid > 0 {
                thumb_ids.push(tid);
            }
        }
    }
    if !thumb_ids.is_empty() {
        let _ = wprs_query::cache::prime_post_caches(ctx, &thumb_ids, true);
    }
    Ok(thumb_ids)
}

/// `get_the_post_thumbnail( $post, $size, $attr )` with full hook dispatch
/// (`post_thumbnail_size`, `begin_fetch_post_thumbnail_html`,
/// `end_fetch_post_thumbnail_html`, `post_thumbnail_html`).
pub fn get_the_post_thumbnail_for<C: ThemeContext>(
    ctx: &mut C,
    post_id_val: i64,
    size: &[u8],
    attr: &[(Vec<u8>, Value)],
) -> Result<Vec<u8>, ThemeError> {
    let Some(post) = crate::comments::get_post(ctx, post_id_val)? else {
        return Ok(Vec::new());
    };
    let id = post_id(&post);
    let post_thumbnail_id = get_post_thumbnail_id_for(ctx, id)?;
    let size_val = apply_filters(
        ctx,
        "post_thumbnail_size",
        Value::String(size.to_vec()),
        &[Value::Int(id)],
    );
    take_hook_error(ctx)?;
    let size_bytes = size_val.to_string_bytes();
    let html = if post_thumbnail_id != 0 {
        wprs_hooks::do_action(
            ctx,
            "begin_fetch_post_thumbnail_html",
            &[
                Value::Int(id),
                Value::Int(post_thumbnail_id),
                size_val.clone(),
            ],
        );
        take_hook_error(ctx)?;
        let h = crate::attachment::wp_get_attachment_image_with(
            ctx,
            post_thumbnail_id,
            &size_bytes,
            attr,
            true,
        )?;
        wprs_hooks::do_action(
            ctx,
            "end_fetch_post_thumbnail_html",
            &[
                Value::Int(id),
                Value::Int(post_thumbnail_id),
                size_val.clone(),
            ],
        );
        take_hook_error(ctx)?;
        h
    } else {
        Vec::new()
    };
    let mut attr_arr = PhpArray::new();
    for (k, v) in attr {
        attr_arr.insert(Key::from_bytes(k.clone()), v.clone());
    }
    let filtered = apply_filters(
        ctx,
        "post_thumbnail_html",
        Value::String(html),
        &[
            Value::Int(id),
            Value::Int(post_thumbnail_id),
            size_val,
            Value::Array(attr_arr),
        ],
    );
    take_hook_error(ctx)?;
    Ok(filtered.to_string_bytes())
}

/// the_post_thumbnail( $size, $attr ).
pub fn the_post_thumbnail<C: ThemeContext>(
    ctx: &mut C,
    size: &[u8],
    attr: &[(Vec<u8>, Value)],
) -> Result<(), ThemeError> {
    let id = get_the_id(ctx)?;
    let html = get_the_post_thumbnail_for(ctx, id, size, attr)?;
    echo(ctx, html);
    Ok(())
}

/// `get_the_post_thumbnail_url( $post, $size )` with `post_thumbnail_url` filter.
pub fn get_the_post_thumbnail_url_for<C: ThemeContext>(
    ctx: &mut C,
    post_id_val: i64,
    size: &[u8],
) -> Result<Value, ThemeError> {
    let post_thumbnail_id = get_post_thumbnail_id_for(ctx, post_id_val)?;
    if post_thumbnail_id == 0 {
        return Ok(Value::Bool(false));
    }
    let url = match crate::attachment::wp_get_attachment_image_url_value(
        ctx,
        post_thumbnail_id,
        &Value::String(size.to_vec()),
        false,
    )? {
        Some(bytes) => Value::String(bytes),
        None => Value::Bool(false),
    };
    let filtered = apply_filters(
        ctx,
        "post_thumbnail_url",
        url,
        &[Value::Int(post_id_val), Value::String(size.to_vec())],
    );
    take_hook_error(ctx)?;
    Ok(filtered)
}

/// `the_post_thumbnail_url( $size )` for an explicit post ID (returns echoed bytes).
pub fn the_post_thumbnail_url_for<C: ThemeContext>(
    ctx: &mut C,
    post_id_val: i64,
    size: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    let url = get_the_post_thumbnail_url_for(ctx, post_id_val, size)?;
    if url.to_bool() {
        let escaped = wprs_formatting::url::esc_url(
            ctx,
            Value::String(url.to_string_bytes()),
            Value::Null,
            Value::String(b"display".to_vec()),
        )
        .map_err(|_| ThemeError::Unsupported("esc_url failed".to_string()))?;
        Ok(escaped.to_string_bytes())
    } else {
        Ok(Vec::new())
    }
}

/// `get_the_post_thumbnail_caption( $post )`.
pub fn get_the_post_thumbnail_caption_for<C: ThemeContext>(
    ctx: &mut C,
    post_id_val: i64,
) -> Result<Vec<u8>, ThemeError> {
    let post_thumbnail_id = get_post_thumbnail_id_for(ctx, post_id_val)?;
    if post_thumbnail_id == 0 {
        return Ok(Vec::new());
    }
    Ok(wp_get_attachment_caption(ctx, post_thumbnail_id)?.unwrap_or_default())
}

/// `the_post_thumbnail_caption( $post )` with `the_post_thumbnail_caption` filter.
pub fn the_post_thumbnail_caption_for<C: ThemeContext>(
    ctx: &mut C,
    post_id_val: i64,
) -> Result<Vec<u8>, ThemeError> {
    let caption = get_the_post_thumbnail_caption_for(ctx, post_id_val)?;
    let filtered = apply_filters(
        ctx,
        "the_post_thumbnail_caption",
        Value::String(caption),
        &[],
    );
    take_hook_error(ctx)?;
    Ok(filtered.to_string_bytes())
}

/// wp_get_attachment_caption( $id ): None is `false`.
pub fn wp_get_attachment_caption<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
) -> Result<Option<Vec<u8>>, ThemeError> {
    let Some(post) = crate::comments::get_post(ctx, id)? else {
        return Ok(None);
    };
    if content::field(&post, "post_type") != b"attachment" {
        return Ok(None);
    }
    let caption = content::field(&post, "post_excerpt");
    let filtered = apply_filters(
        ctx,
        "wp_get_attachment_caption",
        Value::String(caption),
        &[Value::Int(id)],
    );
    take_hook_error(ctx)?;
    Ok(Some(string(filtered, "wp_get_attachment_caption")?))
}

/// The global post's author ID.
pub fn author_id<C: ThemeContext>(ctx: &mut C) -> Result<i64, ThemeError> {
    Ok(Value::String(content::field(&the_post_row(ctx)?, "post_author")).to_int())
}

/// do_action() helper for template actions.
pub fn action<C: ThemeContext>(ctx: &mut C, hook: &str, args: &[Value]) -> Result<(), ThemeError> {
    do_action(ctx, hook, args);
    take_hook_error(ctx)
}

/// get_the_posts_pagination( $args ) (`wp-includes/link-template.php`).
pub fn get_the_posts_pagination<C: ThemeContext>(
    ctx: &mut C,
    mut args: PhpArray,
) -> Result<Vec<u8>, ThemeError> {
    let main = super::conditional::main_query(ctx)?;
    if main.max_num_pages <= 1 {
        return Ok(Vec::new());
    }
    let k = |s: &str| Key::from_bytes(s.as_bytes().to_vec());
    let has_nonempty = |a: &PhpArray, name: &str| a.get(&k(name)).is_some_and(Value::to_bool);
    if has_nonempty(&args, "screen_reader_text")
        && !has_nonempty(&args, "aria_label")
        && let Some(v) = args.get(&k("screen_reader_text")).cloned()
    {
        args.insert(k("aria_label"), v);
    }
    let mut defaults = PhpArray::new();
    defaults.insert(k("mid_size"), Value::Int(1));
    defaults.insert(k("prev_text"), Value::String(b"Previous".to_vec()));
    defaults.insert(k("next_text"), Value::String(b"Next".to_vec()));
    defaults.insert(
        k("screen_reader_text"),
        Value::String(b"Posts pagination".to_vec()),
    );
    defaults.insert(k("aria_label"), Value::String(b"Posts pagination".to_vec()));
    defaults.insert(k("class"), Value::String(b"pagination".to_vec()));
    for (dk, dv) in defaults.iter() {
        if args.get(dk).is_none() {
            args.insert(dk.clone(), dv.clone());
        }
    }
    let filtered = apply_filters(
        ctx,
        "the_posts_pagination_args",
        Value::Array(args.clone()),
        &[],
    );
    take_hook_error(ctx)?;
    let args = match filtered {
        Value::Array(arr) => arr,
        _ => args,
    };
    let mid_size = args.get(&k("mid_size")).map_or(1, Value::to_int);
    let prev_text = args
        .get(&k("prev_text"))
        .map(Value::to_string_bytes)
        .unwrap_or_else(|| b"Previous".to_vec());
    let next_text = args
        .get(&k("next_text"))
        .map(Value::to_string_bytes)
        .unwrap_or_else(|| b"Next".to_vec());
    let before_page_number = args
        .get(&k("before_page_number"))
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let after_page_number = args
        .get(&k("after_page_number"))
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let add_fragment = args
        .get(&k("add_fragment"))
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let class_name = args
        .get(&k("class"))
        .map(Value::to_string_bytes)
        .unwrap_or_else(|| b"pagination".to_vec());
    let screen_reader_text = args
        .get(&k("screen_reader_text"))
        .map(Value::to_string_bytes)
        .unwrap_or_else(|| b"Posts pagination".to_vec());
    let aria_label = args
        .get(&k("aria_label"))
        .map(Value::to_string_bytes)
        .unwrap_or_else(|| b"Posts pagination".to_vec());

    let paged = main
        .vars
        .get(&Key::from_bytes(b"paged".to_vec()))
        .map_or(0, Value::to_int);
    let current = if paged != 0 { paged } else { 1 };
    let (base, format) = crate::query_loop::default_base_format(ctx)?;
    let links = crate::query_loop::paginate_links(
        ctx,
        &base,
        &format,
        main.max_num_pages,
        current,
        Some(mid_size),
        Vec::new(),
        &crate::query_loop::Paginate {
            prev_next: Some((&prev_text, &next_text)),
            before_page_number: &before_page_number,
            after_page_number: &after_page_number,
            add_fragment: &add_fragment,
        },
    )?;
    let Some(links) = links.filter(|l| !l.is_empty()) else {
        return Ok(Vec::new());
    };
    let class_esc = wprs_feeds::content::esc_attr(ctx, &class_name)?;
    let aria_esc = wprs_feeds::content::esc_attr(ctx, &aria_label)?;
    let sr_esc = crate::comments::esc_html(ctx, &screen_reader_text)?;
    let default_tpl = b"\n\t<nav class=\"navigation %1$s\" aria-label=\"%4$s\">\n\t\t<h2 class=\"screen-reader-text\">%2$s</h2>\n\t\t<div class=\"nav-links\">%3$s</div>\n\t</nav>";
    let tpl = apply_filters(
        ctx,
        "navigation_markup_template",
        Value::String(default_tpl.to_vec()),
        &[Value::String(class_name)],
    )
    .to_string_bytes();
    take_hook_error(ctx)?;
    let mut out = String::from_utf8_lossy(&tpl).into_owned();
    out = out
        .replace("%1$s", &String::from_utf8_lossy(&class_esc))
        .replace("%2$s", &String::from_utf8_lossy(&sr_esc))
        .replace("%3$s", &String::from_utf8_lossy(&links))
        .replace("%4$s", &String::from_utf8_lossy(&aria_esc));
    Ok(out.into_bytes())
}

/// the_posts_pagination( $args ) with the `mid_size`, `prev_text`,
/// `next_text` and `before_page_number` arguments.
pub fn the_posts_pagination<C: ThemeContext>(
    ctx: &mut C,
    mid_size: i64,
    prev_text: &[u8],
    next_text: &[u8],
    before_page_number: &[u8],
) -> Result<(), ThemeError> {
    let k = |s: &str| Key::from_bytes(s.as_bytes().to_vec());
    let mut args = PhpArray::new();
    args.insert(k("mid_size"), Value::Int(mid_size));
    args.insert(k("prev_text"), Value::String(prev_text.to_vec()));
    args.insert(k("next_text"), Value::String(next_text.to_vec()));
    args.insert(
        k("before_page_number"),
        Value::String(before_page_number.to_vec()),
    );
    let nav = get_the_posts_pagination(ctx, args)?;
    echo(ctx, nav);
    Ok(())
}

/// get_query_var( $name, $default ).
pub fn get_query_var<C: ThemeContext>(
    ctx: &mut C,
    name: &str,
) -> Result<Option<Value>, ThemeError> {
    let main = super::conditional::main_query(ctx)?;
    Ok(main
        .vars
        .get(&Key::from_bytes(name.as_bytes().to_vec()))
        .cloned())
}

/// post_password_required( $post ).
pub fn post_password_required<C: ThemeContext>(ctx: &mut C, post: &Row) -> bool {
    content::post_password_required(ctx, post)
}

/// get_the_content( $more_link_text ) for the global post.
pub fn get_the_content<C: ThemeContext>(
    ctx: &mut C,
    more_link_text: Option<&[u8]>,
) -> Result<Vec<u8>, ThemeError> {
    let post = the_post_row(ctx)?;
    let content = content::get_the_content_with(ctx, more_link_text, false, &post, false)?;
    take_hook_error(ctx)?;
    Ok(content)
}

/// the_content( $more_link_text ).
pub fn the_content<C: ThemeContext>(
    ctx: &mut C,
    more_link_text: Option<&[u8]>,
) -> Result<(), ThemeError> {
    let raw = get_the_content(ctx, more_link_text)?;
    let filtered = content::the_content(ctx, &raw)?;
    take_hook_error(ctx)?;
    echo(ctx, content::replace(&filtered, b"]]>", b"]]&gt;"));
    Ok(())
}

/// apply_filters( 'the_content', $content ) echoed, for blocks a theme
/// renders itself.
pub fn echo_the_content_filter<C: ThemeContext>(
    ctx: &mut C,
    html: &[u8],
) -> Result<(), ThemeError> {
    let filtered = content::the_content(ctx, html)?;
    take_hook_error(ctx)?;
    echo(ctx, filtered);
    Ok(())
}

/// parse_blocks() and render_block() for theme helpers.
pub fn first_blocks<C: ThemeContext>(
    ctx: &mut C,
    content: &[u8],
    matches: impl Fn(&[u8]) -> bool,
    instances: usize,
) -> Result<Vec<u8>, ThemeError> {
    let blocks =
        wprs_blocks::parse_blocks(ctx, content).map_err(|e| ThemeError::Unsupported(e.into()))?;
    let mut out = Vec::new();
    let mut count = 0;
    for block in &blocks {
        let Some(name) = &block.name else {
            continue;
        };
        if matches(name) {
            count += 1;
            out.extend(
                wprs_blocks::render::render_block(ctx, block)
                    .map_err(|e| ThemeError::Unsupported(e.to_string()))?,
            );
            if count >= instances {
                break;
            }
        }
    }
    Ok(out)
}

/// has_block( $block_name, $content ).
pub fn has_block(block_name: &[u8], content_text: &[u8]) -> bool {
    content::has_block(block_name, content_text)
}

/// wp_link_pages( $args ) for the global post, echoed.
pub fn wp_link_pages<C: ThemeContext>(
    ctx: &mut C,
    args: &[(&str, Value)],
) -> Result<(), ThemeError> {
    let post = the_post_row(ctx)?;
    let mut args = args.to_vec();
    args.push(("echo", Value::Int(1)));
    let html = content::wp_link_pages_with(ctx, &post, &args)?;
    take_hook_error(ctx)?;
    echo(ctx, html);
    Ok(())
}

/// the_post_navigation( array( 'prev_text' => ..., 'next_text' => ... ) ).
pub fn the_post_navigation<C: ThemeContext>(
    ctx: &mut C,
    prev_text: &[u8],
    next_text: &[u8],
) -> Result<(), ThemeError> {
    crate::comments::require_unhooked(ctx, &["navigation_markup_template"])?;
    let previous = crate::post_navigation::adjacent_post_link(
        ctx,
        b"<div class=\"nav-previous\">%link</div>",
        prev_text,
        true,
    )?;
    let next = crate::post_navigation::adjacent_post_link(
        ctx,
        b"<div class=\"nav-next\">%link</div>",
        next_text,
        false,
    )?;
    if previous.is_empty() && next.is_empty() {
        return Ok(());
    }
    echo(
        ctx,
        [
            b"\n\t<nav class=\"navigation post-navigation\" aria-label=\"Posts\">\n\t\t<h2 class=\"screen-reader-text\">Post navigation</h2>\n\t\t<div class=\"nav-links\">".as_slice(),
            &previous,
            &next,
            b"</div>\n\t</nav>",
        ]
        .concat(),
    );
    Ok(())
}

/// wp_get_attachment_image( $id, $size ) with no attributes.
pub fn wp_get_attachment_image<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
    size: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    crate::attachment::wp_get_attachment_image_with(ctx, id, size, &[], false)
}

/// wp_get_attachment_url( $id ).
pub fn wp_get_attachment_url<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
) -> Result<Option<Vec<u8>>, ThemeError> {
    crate::attachment::wp_get_attachment_url(ctx, id)
}

/// wp_get_attachment_metadata( $id ): (width, height) when it has both keys.
pub fn attachment_dimensions<C: ThemeContext>(
    ctx: &mut C,
    id: i64,
) -> Result<Option<(i64, i64)>, ThemeError> {
    let Some(meta) = crate::attachment::wp_get_attachment_metadata(ctx, id)? else {
        return Ok(None);
    };
    let get = |name: &str| {
        meta.get(&Key::from_bytes(name.as_bytes().to_vec()))
            .map(Value::to_int)
    };
    Ok(Some((
        get("width").unwrap_or(0).abs(),
        get("height").unwrap_or(0).abs(),
    )))
}

/// get_post( $id ) as a row.
pub fn get_post<C: ThemeContext>(ctx: &mut C, id: i64) -> Result<Option<Row>, ThemeError> {
    crate::comments::get_post(ctx, id)
}

/// get_the_title( $post ) for another post.
pub fn get_the_title_of<C: ThemeContext>(ctx: &mut C, post: &Row) -> Result<Vec<u8>, ThemeError> {
    let title = content::get_the_title(ctx, post)?;
    take_hook_error(ctx)?;
    Ok(title)
}

/// get_permalink( $post ) for another post.
pub fn get_permalink_of<C: ThemeContext>(ctx: &mut C, post: &Row) -> Result<Vec<u8>, ThemeError> {
    Ok(content::get_permalink(ctx, post)?)
}

/// A post row column.
pub fn field(row: &Row, name: &str) -> Vec<u8> {
    content::field(row, name)
}
