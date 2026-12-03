//! WP_REST_Search_Controller::get_items with WP_REST_Post_Search_Handler
//! (rest-api/endpoints/class-wp-rest-search-controller.php,
//! rest-api/search/class-wp-rest-post-search-handler.php).
//!
//! WP_REST_Term_Search_Handler and WP_REST_Post_Format_Search_Handler
//! (rest-api/search/), and the controller's `subtype` sanitizer.
use crate::posts::check_read_permission;
use crate::url::{add_query_arg, rest_url};
use crate::{
    Links, Outcome, RestContext, RestError, RestErrorResponse, RestResponse, add_link, assoc,
    for_collection, list, require_unhooked, text, unsupported,
};
use std::sync::Arc;
use wprs_feeds::content;
use wprs_hooks::Callback;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::Row;
use wprs_query::wp_query::{WpQuery, post_field, post_id};

/// WP_REST_Post_Search_Handler's subtypes: public, show_in_rest post types
/// other than attachments, in registration order.
const POST_SUBTYPES: &[&str] = &["post", "page"];
/// WP_REST_Term_Search_Handler's subtypes: public, show_in_rest taxonomies.
const TERM_SUBTYPES: &[&str] = &["category", "post_tag"];
/// The `subtype` items enum: every handler's subtypes, then `any`.
pub(crate) const SUBTYPE_ENUM: &[&str] = &["post", "page", "category", "post_tag", "any"];

/// The subtypes of the handler registered for a `type`, if any.
pub(crate) fn handler_subtypes(ty: &[u8]) -> Option<&'static [&'static str]> {
    match ty {
        b"post" => Some(POST_SUBTYPES),
        b"term" => Some(TERM_SUBTYPES),
        b"post-format" => Some(&[]),
        _ => None,
    }
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

/// WP_REST_Post_Search_Handler::protected_title_format around get_the_title.
fn title_format_override<C: RestContext + 'static>(ctx: &mut C, add: bool) {
    for hook in ["protected_title_format", "private_title_format"] {
        if add {
            ctx.hooks().add(
                hook,
                "WP_REST_Post_Search_Handler::protected_title_format",
                10,
                Callback {
                    accepted_args: 1,
                    function: Arc::new(|_, _| text(b"%s")),
                },
            );
        } else {
            ctx.hooks().remove(
                hook,
                "WP_REST_Post_Search_Handler::protected_title_format",
                10,
            );
        }
    }
}

/// WP_REST_Search_Controller::prepare_item_for_response with the post handler.
fn prepare_item<C: RestContext + 'static>(
    ctx: &mut C,
    post: &Row,
) -> Result<RestResponse, RestError> {
    let id = post_id(post);
    let post_type = post_field(post, "post_type").unwrap_or_default().to_vec();
    if !POST_SUBTYPES.iter().any(|t| t.as_bytes() == post_type) {
        return unsupported("search results outside the core post types");
    }
    // Both core subtypes support titles.
    title_format_override(ctx, true);
    let title = content::get_the_title(ctx, post);
    title_format_override(ctx, false);
    let title = title?;
    let url = content::get_permalink(ctx, post)?;
    let data = assoc(vec![
        ("id", Value::Int(id)),
        ("title", text(&title)),
        ("url", text(&url)),
        ("type", text(b"post")),
        ("subtype", text(&post_type)),
    ]);
    let mut response = RestResponse::new(data);
    // prepare_item_links, then the controller's collection link.
    require_unhooked(ctx, "rest_route_for_post")?;
    let rest_base = if post_type == b"page" {
        "pages"
    } else {
        "posts"
    };
    let mut links = Links::new();
    let self_url = rest_url(ctx, format!("/wp/v2/{rest_base}/{id}").as_bytes())?;
    add_link(
        &mut links,
        "self",
        self_url,
        vec![("embeddable".into(), Value::Bool(true))],
    );
    let about = rest_url(
        ctx,
        format!("wp/v2/types/{}", String::from_utf8_lossy(&post_type)).as_bytes(),
    )?;
    add_link(&mut links, "about", about, Vec::new());
    let collection = rest_url(ctx, b"wp/v2/search")?;
    add_link(&mut links, "collection", collection, Vec::new());
    response.links = links;
    Ok(response)
}

/// WP_REST_Search_Controller::get_items.
pub(crate) fn get_items<C: RestContext + 'static>(
    ctx: &mut C,
    q: &crate::params::Query,
) -> Outcome {
    let subtypes: Vec<Vec<u8>> = q
        .list("subtype")
        .map_or_else(|| vec![b"any".to_vec()], <[Vec<u8>]>::to_vec);
    let any = subtypes.iter().any(|s| s == b"any");
    let (items, total) = match q.string("type").unwrap_or(b"post") {
        b"post" => post_items(ctx, q, any, &subtypes)?,
        b"term" => term_items(ctx, q, any, &subtypes)?,
        b"post-format" => format_items(ctx, q)?,
        _ => return unsupported("unregistered REST search handlers"),
    };
    finish(ctx, q, items, total)
}

/// The `search` argument when `! empty()` (already sanitize_text_field'd).
fn search_arg<C: RestContext>(
    ctx: &mut C,
    q: &crate::params::Query,
) -> Result<Option<Vec<u8>>, RestError> {
    let Some(search) = q.string("search") else {
        return Ok(None);
    };
    let search = wprs_formatting::text::sanitize_text_field(ctx, text(search))
        .map_err(|e| RestError::Unsupported(e.to_string()))?;
    Ok(match search {
        Value::String(s) if !s.is_empty() && s != b"0" => Some(s),
        _ => None,
    })
}

/// WP_REST_Post_Search_Handler::search_items and prepare_item.
fn post_items<C: RestContext + 'static>(
    ctx: &mut C,
    q: &crate::params::Query,
    any: bool,
    subtypes: &[Vec<u8>],
) -> Result<(Vec<Value>, i64), RestError> {
    let post_types: Vec<Value> = if any {
        POST_SUBTYPES.iter().map(|t| text(t.as_bytes())).collect()
    } else {
        subtypes.iter().map(|t| text(t)).collect()
    };
    if post_types.is_empty() {
        return unsupported("post searches with an empty subtype list");
    }
    let mut args: Vec<(&str, Value)> = vec![
        ("post_type", list(post_types)),
        ("post_status", text(b"publish")),
        ("paged", Value::Int(q.page)),
        ("posts_per_page", Value::Int(q.per_page)),
        ("ignore_sticky_posts", Value::Bool(true)),
    ];
    if let Some(search) = search_arg(ctx, q)? {
        args.push(("s", Value::String(search)));
    }
    for (name, var) in [("exclude", "post__not_in"), ("include", "post__in")] {
        if let Some(ids) = q.ints(name)
            && !ids.is_empty()
        {
            args.push((var, list(ids.iter().map(|id| Value::Int(*id)).collect())));
        }
    }
    require_unhooked(ctx, "rest_post_search_query")?;
    let mut vars = PhpArray::new();
    for (name, value) in args {
        vars.insert(key(name), value);
    }
    let mut query = WpQuery::default();
    query.query(ctx, vars)?;
    let mut items = Vec::new();
    for post in query.posts.clone() {
        // Published core posts are always readable; anything else would need
        // the posts controller's visibility rules, which search does not apply.
        if !check_read_permission(ctx, &post)? {
            return unsupported("unreadable REST search results");
        }
        let response = prepare_item(ctx, &post)?;
        items.push(for_collection(ctx, response)?);
    }
    Ok((items, query.found_posts))
}

fn sql_text(bytes: &[u8]) -> Result<String, RestError> {
    String::from_utf8(wprs_db::esc_sql(bytes))
        .map_err(|_| RestError::Unsupported("non-UTF-8 term search values".into()))
}

/// WP_REST_Term_Search_Handler::search_items (WP_Term_Query ordered by
/// name, then wp_count_terms) and prepare_item / prepare_item_links.
fn term_items<C: RestContext + 'static>(
    ctx: &mut C,
    q: &crate::params::Query,
    any: bool,
    subtypes: &[Vec<u8>],
) -> Result<(Vec<Value>, i64), RestError> {
    let taxonomies: Vec<Vec<u8>> = if any {
        TERM_SUBTYPES
            .iter()
            .map(|t| t.as_bytes().to_vec())
            .collect()
    } else {
        subtypes.to_vec()
    };
    if taxonomies.is_empty() {
        return unsupported("term searches with an empty subtype list");
    }
    for name in [
        "rest_term_search_query",
        "get_term",
        "get_category",
        "get_post_tag",
        "get_terms",
        "get_terms_args",
        "get_terms_defaults",
        "get_terms_orderby",
        "get_terms_fields",
        "terms_clauses",
        "terms_pre_query",
        "pre_get_terms",
        "parse_term_query",
        "get_terms_sql",
        "list_terms_exclusions",
        "wp_count_terms",
        "rest_route_for_term",
        "rest_route_for_taxonomy_items",
    ] {
        require_unhooked(ctx, name)?;
    }
    let prefix = ctx.table_prefix();
    let per_page = q.per_page;
    let offset = ((q.page - 1) * per_page).unsigned_abs() as i64;
    // wp_parse_id_list: absint, unique; include overrides exclude.
    let id_list = |name: &str| {
        let mut out: Vec<i64> = Vec::new();
        for id in q.ints(name).unwrap_or_default() {
            let id = id.unsigned_abs() as i64;
            if !out.contains(&id) {
                out.push(id);
            }
        }
        out
    };
    let include = id_list("include");
    let exclude = if include.is_empty() {
        id_list("exclude")
    } else {
        Vec::new()
    };
    let joined = |ids: &[i64]| ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    let names = taxonomies
        .iter()
        .map(|t| sql_text(t))
        .collect::<Result<Vec<_>, _>>()?;
    let mut wheres = vec![format!("tt.taxonomy IN ('{}')", names.join("', '"))];
    if !include.is_empty() {
        wheres.push(format!("t.term_id IN ( {} )", joined(&include)));
    }
    if !exclude.is_empty() {
        wheres.push(format!("t.term_id NOT IN ({})", joined(&exclude)));
    }
    if let Some(search) = search_arg(ctx, q)? {
        let mut like = Vec::new();
        for c in &search {
            if matches!(c, b'_' | b'%' | b'\\') {
                like.push(b'\\');
            }
            like.push(*c);
        }
        let like = sql_text(&[b"%".as_slice(), &like, b"%"].concat())?;
        wheres.push(format!(
            "((t.name LIKE '{like}') OR (t.slug LIKE '{like}'))"
        ));
    }
    let from = format!(
        "FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE {}",
        wheres.join(" AND ")
    );
    // A hierarchical taxonomy keeps the query unlimited ('hierarchical' is
    // true by default) and slices the results afterwards.
    let hierarchical = taxonomies.iter().any(|t| t == b"category");
    let limit = match (hierarchical, offset) {
        (true, _) => String::new(),
        (false, 0) => format!(" LIMIT {per_page}"),
        (false, offset) => format!(" LIMIT {offset},{per_page}"),
    };
    let mut ids: Vec<i64> = ctx
        .query_column(&format!(
            "SELECT t.term_id {from} ORDER BY t.name ASC{limit}"
        ))?
        .iter()
        .map(|id| Value::String(id.clone()).to_int())
        .collect();
    if hierarchical {
        ids = ids
            .into_iter()
            .skip(offset as usize)
            .take(per_page as usize)
            .collect();
    }
    let total = ctx
        .query_column(&format!("SELECT COUNT(*) {from}"))?
        .first()
        .map_or(0, |n| Value::String(n.clone()).to_int());
    let mut items = Vec::new();
    for id in ids {
        // get_term( $id ) without a taxonomy.
        let rows = ctx.query_rows(&format!(
            "SELECT t.*, tt.* FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE t.term_id = {id}"
        ))?;
        let [term] = rows.as_slice() else {
            return unsupported("shared terms in REST search results");
        };
        let taxonomy = post_field(term, "taxonomy").unwrap_or_default().to_vec();
        let name = post_field(term, "name").unwrap_or_default().to_vec();
        let url = wprs_feeds::permalinks::get_term_link(ctx, term)?;
        let data = assoc(vec![
            ("id", Value::Int(id)),
            ("title", text(&name)),
            ("url", text(&url)),
            ("type", text(&taxonomy)),
        ]);
        let mut response = RestResponse::new(data);
        let base = match taxonomy.as_slice() {
            b"category" => "categories",
            b"post_tag" => "tags",
            _ => return unsupported("search results in other taxonomies"),
        };
        let mut links = Links::new();
        let href = rest_url(ctx, format!("/wp/v2/{base}/{id}").as_bytes())?;
        add_link(
            &mut links,
            "self",
            href,
            vec![("embeddable".into(), Value::Bool(true))],
        );
        let about = rest_url(
            ctx,
            format!("wp/v2/taxonomies/{}", String::from_utf8_lossy(&taxonomy)).as_bytes(),
        )?;
        add_link(&mut links, "about", about, Vec::new());
        let collection = rest_url(ctx, b"wp/v2/search")?;
        add_link(&mut links, "collection", collection, Vec::new());
        response.links = links;
        items.push(for_collection(ctx, response)?);
    }
    Ok((items, total))
}

/// get_post_format_strings(), untranslated.
const FORMATS: &[(&str, &str)] = &[
    ("standard", "Standard"),
    ("aside", "Aside"),
    ("chat", "Chat"),
    ("gallery", "Gallery"),
    ("link", "Link"),
    ("image", "Image"),
    ("quote", "Quote"),
    ("status", "Status"),
    ("video", "Video"),
    ("audio", "Audio"),
];

/// PHP 8 stripos: ASCII case-insensitive substring search.
fn stripos(haystack: &[u8], needle: &[u8]) -> bool {
    needle.is_empty()
        || haystack
            .to_ascii_lowercase()
            .windows(needle.len())
            .any(|w| w == needle.to_ascii_lowercase().as_slice())
}

/// WP_REST_Post_Format_Search_Handler::search_items and prepare_item.
fn format_items<C: RestContext + 'static>(
    ctx: &mut C,
    q: &crate::params::Query,
) -> Result<(Vec<Value>, i64), RestError> {
    match wprs_options::get(ctx, "WPLANG", None)? {
        Value::Bool(false) => {}
        Value::String(locale) if locale.is_empty() || locale == b"en_US" => {}
        _ => return unsupported("translated post format strings"),
    }
    for name in [
        "rest_post_format_search_query",
        "get_term",
        "get_post_format",
        "get_terms",
    ] {
        require_unhooked(ctx, name)?;
    }
    let search = search_arg(ctx, q)?;
    let prefix = ctx.table_prefix();
    let mut found: Vec<(&str, &str, Vec<u8>)> = Vec::new();
    for (slug, label) in FORMATS {
        if let Some(search) = &search
            && !stripos(slug.as_bytes(), search)
            && !stripos(label.as_bytes(), search)
        {
            continue;
        }
        // get_post_format_link: get_term_by( 'slug', "post-format-$slug" ).
        let rows = ctx.query_rows(&format!(
            "SELECT t.*, tt.* FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE tt.taxonomy = 'post_format' AND t.slug = 'post-format-{slug}' LIMIT 1"
        ))?;
        let Some(term) = rows.first() else { continue };
        let link = wprs_feeds::permalinks::get_term_link(ctx, term)?;
        found.push((slug, label, link));
    }
    let total = found.len() as i64;
    let start = ((q.page - 1) * q.per_page).max(0) as usize;
    let mut items = Vec::new();
    for (slug, label, link) in found.into_iter().skip(start).take(q.per_page as usize) {
        let data = assoc(vec![
            ("id", text(slug.as_bytes())),
            ("title", text(label.as_bytes())),
            ("url", text(&link)),
            ("type", text(b"post-format")),
        ]);
        let mut response = RestResponse::new(data);
        let mut links = Links::new();
        let collection = rest_url(ctx, b"wp/v2/search")?;
        add_link(&mut links, "collection", collection, Vec::new());
        response.links = links;
        items.push(for_collection(ctx, response)?);
    }
    Ok((items, total))
}

/// The controller's totals, page check and pagination links.
fn finish<C: RestContext + 'static>(
    ctx: &mut C,
    q: &crate::params::Query,
    items: Vec<Value>,
    total: i64,
) -> Outcome {
    let page = q.page;
    let max_pages = (total + q.per_page - 1) / q.per_page;
    if page > max_pages && total > 0 {
        return Ok(Err(RestErrorResponse {
            code: "rest_search_invalid_page_number",
            message: "The page number requested is larger than the number of pages available.",
            status: 400,
        }));
    }
    let mut response = RestResponse::new(list(items));
    response.header("X-WP-Total", total.to_string(), true);
    response.header("X-WP-TotalPages", max_pages.to_string(), true);
    // $base = add_query_arg( urlencode_deep( $request_params ), rest_url( 'wp/v2/search' ) ).
    let collection = rest_url(ctx, b"wp/v2/search")?;
    let encoded: Vec<(Vec<u8>, Value)> = crate::url::urlencode_flat(&q.raw)?
        .iter()
        .map(|(k, v)| {
            let name = match k {
                Key::Int(n) => n.to_string().into_bytes(),
                Key::String(s) => s.clone(),
            };
            (name, v.clone())
        })
        .collect();
    let base = add_query_arg(ctx, &encoded, &collection)?;
    if page > 1 {
        let prev = add_query_arg(ctx, &[(b"page".to_vec(), Value::Int(page - 1))], &base)?;
        response.link_header("prev", &prev, &[]);
    }
    if page < max_pages {
        let next = add_query_arg(ctx, &[(b"page".to_vec(), Value::Int(page + 1))], &base)?;
        response.link_header("next", &next, &[]);
    }
    Ok(Ok(response))
}

/// This module's REST handlers (see `crate::handlers`).
pub(crate) fn handlers<C: RestContext + 'static>() -> Vec<crate::handlers::Handler<C>> {
    use crate::handlers::{Handler, READABLE};
    vec![Handler::new("/wp/v2/search", READABLE, |ctx, c| {
        get_items(ctx, c.query)
    })]
}

/// The permission_callback of each endpoint.
pub(crate) fn permissions<C: RestContext>() -> Vec<crate::handlers::Permission<C>> {
    use crate::handlers::{Permission, READABLE};
    vec![Permission::new("/wp/v2/search", READABLE, |_, _| {
        Ok(Ok(()))
    })]
}
