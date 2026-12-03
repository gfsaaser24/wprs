//! WP_REST_Terms_Controller view-context reads of the category and post_tag
//! taxonomies for a logged-out request with default collection parameters,
//! including get_terms/wp_count_terms and get_term_link on plain permalinks.
use crate::url::{add_query_arg, rest_url};
use crate::{
    Links, Matched, Outcome, RestContext, RestError, RestErrorResponse, RestResponse, add_link,
    assoc, for_collection, list, require_unhooked, string_of, text,
};
use wprs_hooks::apply_filters;
use wprs_php::Value;
use wprs_query::Row;
use wprs_query::wp_query::post_field;

/// The registration facts of a core taxonomy that its controller reads.
pub(crate) struct Taxonomy {
    pub name: &'static str,
    pub rest_base: &'static str,
    pub hierarchical: bool,
    /// The query_var used by get_term_link on plain permalinks ('' for `cat`).
    pub query_var: &'static str,
    /// object_type with each type's REST collection route.
    pub object_types: &'static [&'static str],
    /// $taxonomy->cap->edit_terms and ->assign_terms.
    pub edit_terms: &'static [u8],
    pub assign_terms: &'static [u8],
    /// Served by WP_REST_Menus_Controller (nav_menu).
    pub menus: bool,
}
pub(crate) const CATEGORY: Taxonomy = Taxonomy {
    name: "category",
    rest_base: "categories",
    hierarchical: true,
    query_var: "category_name",
    object_types: &["/wp/v2/posts"],
    edit_terms: b"manage_categories",
    assign_terms: b"edit_posts",
    menus: false,
};
pub(crate) const POST_TAG: Taxonomy = Taxonomy {
    name: "post_tag",
    rest_base: "tags",
    hierarchical: false,
    query_var: "tag",
    object_types: &["/wp/v2/posts"],
    edit_terms: b"manage_categories",
    assign_terms: b"edit_posts",
    menus: false,
};
/// link_category: not in REST; its admin screens write through the cores.
pub(crate) const LINK_CATEGORY: Taxonomy = Taxonomy {
    name: "link_category",
    rest_base: "",
    hierarchical: false,
    query_var: "",
    object_types: &[],
    edit_terms: b"manage_links",
    assign_terms: b"manage_links",
    menus: false,
};
/// wp_pattern_category: not public and registered with query_var false.
pub(crate) const WP_PATTERN_CATEGORY: Taxonomy = Taxonomy {
    name: "wp_pattern_category",
    rest_base: "wp_pattern_category",
    hierarchical: false,
    query_var: "",
    object_types: &["/wp/v2/blocks"],
    edit_terms: b"manage_categories",
    assign_terms: b"edit_posts",
    menus: false,
};

/// wp_template_part_area: only reached as the taxonomy of a term it shares
/// with wp_pattern_category (the term cache keeps the last taxonomy row).
const WP_TEMPLATE_PART_AREA: Taxonomy = Taxonomy {
    name: "wp_template_part_area",
    rest_base: "",
    hierarchical: false,
    query_var: "",
    object_types: &["/wp/v2/template-parts"],
    edit_terms: b"manage_categories",
    assign_terms: b"edit_posts",
    menus: false,
};

/// The taxonomy `$term->taxonomy` names: the request's, or for a term the
/// cache resolved to another of its taxonomy rows, that one.
fn row_taxonomy<'a>(tax: &'a Taxonomy, term: &Row) -> Result<&'a Taxonomy, RestError> {
    let name = field(term, "taxonomy");
    if name.is_empty() || name == tax.name.as_bytes() {
        Ok(tax)
    } else if name == WP_TEMPLATE_PART_AREA.name.as_bytes() {
        Ok(&WP_TEMPLATE_PART_AREA)
    } else {
        crate::unsupported("terms shared with taxonomies other than wp_template_part_area")
    }
}

/// nav_menu: not public, query_var false, edit_theme_options for every
/// term capability; its object type is nav_menu_item (/wp/v2/menu-items).
pub(crate) const NAV_MENU: Taxonomy = Taxonomy {
    name: "nav_menu",
    rest_base: "menus",
    hierarchical: false,
    query_var: "",
    object_types: &["/wp/v2/menu-items"],
    edit_terms: b"edit_theme_options",
    assign_terms: b"edit_theme_options",
    menus: true,
};

fn field(row: &Row, name: &str) -> Vec<u8> {
    post_field(row, name).unwrap_or_default().to_vec()
}
fn int(bytes: &[u8]) -> i64 {
    Value::String(bytes.to_vec()).to_int()
}

/// The registrations above by taxonomy name.
pub(crate) fn by_name(name: &[u8]) -> Option<&'static Taxonomy> {
    [
        &CATEGORY,
        &POST_TAG,
        &LINK_CATEGORY,
        &WP_PATTERN_CATEGORY,
        &NAV_MENU,
    ]
    .into_iter()
    .find(|tax| tax.name.as_bytes() == name)
}

pub(crate) fn invalid() -> RestErrorResponse {
    RestErrorResponse {
        code: "rest_term_invalid",
        message: "Term does not exist.",
        status: 404,
    }
}

fn require_term_filters_unhooked<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
) -> Result<(), RestError> {
    for name in [
        "get_term",
        &format!("get_{}", tax.name),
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
    ] {
        require_unhooked(ctx, name)?;
    }
    Ok(())
}

/// get_term((int) $id, $taxonomy) restricted to the taxonomy.
pub(crate) fn get_term<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
    id: i64,
) -> Result<Option<Row>, RestError> {
    if id <= 0 {
        return Ok(None);
    }
    require_term_filters_unhooked(ctx, tax)?;
    Ok(wprs_query::cache::get_term(ctx, id, Some(tax.name))?)
}

pub(crate) fn get_item_permission<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
    matched: &Matched,
    q: &crate::params::Query,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    let id = int(matched.param("id").unwrap_or_default());
    let Some(term) = get_term(ctx, tax, id)? else {
        return Ok(Err(invalid()));
    };
    let term_id = int(&field(&term, "term_id"));
    if q.edit && !crate::can(ctx, b"edit_term", &[Value::Int(term_id)])? {
        return Ok(Err(RestErrorResponse {
            code: "rest_forbidden_context",
            message: "Sorry, you are not allowed to edit this term.",
            status: crate::auth_required_code(ctx),
        }));
    }
    Ok(Ok(()))
}

/// taxonomy.php::get_term_link on plain permalinks.
pub(crate) fn term_link<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
    term: &Row,
) -> Result<Vec<u8>, RestError> {
    if wprs_options::get(ctx, "permalink_structure", None)?.to_bool() {
        return Ok(wprs_feeds::permalinks::get_term_link(ctx, term)?);
    }
    require_unhooked(ctx, "pre_term_link")?;
    let tax = row_taxonomy(tax, term)?;
    if tax.query_var.is_empty()
        && !matches!(tax.name, "wp_pattern_category" | "wp_template_part_area")
    {
        // get_term_link reads $taxonomy->query_var of a taxonomy whose
        // get_taxonomy() lookup fails for non-public ones: PHP warnings.
        return crate::unsupported("term links for taxonomies without a query var");
    }
    let id = int(&field(term, "term_id"));
    let path = if tax.name == "category" {
        format!("?cat={id}").into_bytes()
    } else if tax.query_var.is_empty() {
        // wp_pattern_category is registered (query_var false): the
        // "?taxonomy=$taxonomy&term=$slug" branch.
        [
            format!("?taxonomy={}&term=", tax.name).as_bytes(),
            &field(term, "slug"),
        ]
        .concat()
    } else {
        [
            format!("?{}=", tax.query_var).as_bytes(),
            &field(term, "slug"),
        ]
        .concat()
    };
    let link = wprs_feeds::links::home_url(ctx, &path, Value::Null)?;
    let compat = match tax.name {
        "post_tag" => Some("tag_link"),
        "category" => Some("category_link"),
        _ => None,
    };
    let mut link = text(&link);
    if let Some(filter) = compat {
        link = apply_filters(ctx, filter, link, &[Value::Int(id)]);
    }
    let term_value = crate::posts::row_object(term, "WP_Term");
    string_of(
        apply_filters(
            ctx,
            "term_link",
            link,
            &[term_value, text(tax.name.as_bytes())],
        ),
        "term_link",
    )
}

/// WP_REST_Terms_Controller::prepare_item_for_response in view context.
pub(crate) fn prepare_item<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
    term: &Row,
    requested: Option<&[Vec<u8>]>,
) -> Result<RestResponse, RestError> {
    require_unhooked(ctx, &format!("rest_prepare_{}", tax.name))?;
    if tax.menus {
        return prepare_menu(ctx, tax, term, requested);
    }
    let id = int(&field(term, "term_id"));
    // rest_is_field_included( 'link', $fields ).
    let link = match requested {
        Some(fields) if !crate::index::field_included(b"link", fields) => None,
        _ => Some(term_link(ctx, tax, term)?),
    };
    let mut fields = vec![
        ("id", Value::Int(id)),
        ("count", Value::Int(int(&field(term, "count")))),
        ("description", text(&field(term, "description"))),
    ];
    if let Some(link) = link {
        fields.push(("link", text(&link)));
    }
    fields.extend([
        ("name", text(&field(term, "name"))),
        ("slug", text(&field(term, "slug"))),
        ("taxonomy", {
            let name = field(term, "taxonomy");
            text(if name.is_empty() {
                tax.name.as_bytes()
            } else {
                &name
            })
        }),
    ]);
    if tax.hierarchical {
        fields.push(("parent", Value::Int(int(&field(term, "parent")))));
    }
    // No term meta is registered for these taxonomies.
    fields.push(("meta", list(Vec::new())));
    let mut response = RestResponse::new(assoc(fields));
    // rest_is_field_included( '_links' ) (or '_embedded').
    if requested.is_none_or(|f| {
        f.is_empty()
            || crate::index::field_included(b"_links", f)
            || crate::index::field_included(b"_embedded", f)
    }) {
        response.links = prepare_links(ctx, tax, term)?;
    }
    Ok(response)
}

/// WP_REST_Menus_Controller::prepare_item_for_response: the terms schema
/// without count, link and taxonomy, plus locations and auto_add.
fn prepare_menu<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
    term: &Row,
    requested: Option<&[Vec<u8>]>,
) -> Result<RestResponse, RestError> {
    require_unhooked(ctx, "wp_get_nav_menu_object")?;
    let id = int(&field(term, "term_id"));
    let included = |name: &[u8]| requested.is_none_or(|f| crate::index::field_included(name, f));
    let mut fields = vec![
        ("id", Value::Int(id)),
        ("description", text(&field(term, "description"))),
        ("name", text(&field(term, "name"))),
        ("slug", text(&field(term, "slug"))),
        // No term meta is registered for nav_menu.
        ("meta", list(Vec::new())),
    ];
    let locations = menu_locations(ctx, id)?;
    if included(b"locations") {
        fields.push((
            "locations",
            list(locations.iter().map(|l| text(l)).collect()),
        ));
    }
    if included(b"auto_add") {
        fields.push(("auto_add", Value::Bool(menu_auto_add(ctx, id)?)));
    }
    let mut response = RestResponse::new(assoc(fields));
    if requested.is_none_or(|f| {
        f.is_empty()
            || crate::index::field_included(b"_links", f)
            || crate::index::field_included(b"_embedded", f)
    }) {
        let base = format!("/wp/v2/{}", tax.rest_base);
        let mut links = Links::new();
        // rest_get_route_for_term(): the menus item route.
        let href = rest_url(ctx, format!("{base}/{id}").as_bytes())?;
        add_link(&mut links, "self", href, Vec::new());
        let href = rest_url(ctx, base.as_bytes())?;
        add_link(&mut links, "collection", href, Vec::new());
        let href = rest_url(ctx, format!("wp/v2/taxonomies/{}", tax.name).as_bytes())?;
        add_link(&mut links, "about", href, Vec::new());
        for route in tax.object_types {
            let collection = rest_url(ctx, route.as_bytes())?;
            let href = add_query_arg(
                ctx,
                &[(tax.rest_base.as_bytes().to_vec(), Value::Int(id))],
                &collection,
            )?;
            add_link(&mut links, "https://api.w.org/post_type", href, Vec::new());
        }
        for location in &locations {
            let mut route = b"wp/v2/menu-locations/".to_vec();
            route.extend_from_slice(location);
            let href = rest_url(ctx, &route)?;
            add_link(
                &mut links,
                "https://api.w.org/menu-location",
                href,
                vec![("embeddable".into(), Value::Bool(true))],
            );
        }
        response.links = links;
    }
    Ok(response)
}

/// WP_REST_Menus_Controller::get_menu_auto_add.
fn menu_auto_add<C: RestContext>(ctx: &mut C, id: i64) -> Result<bool, RestError> {
    let option = wprs_options::get(ctx, "nav_menu_options", None)?;
    let options = match option {
        // get_option( 'nav_menu_options', array( 'auto_add' => array() ) ).
        Value::Bool(false) => return Ok(false),
        Value::Array(options) => options,
        _ => return crate::unsupported("non-array nav_menu_options"),
    };
    match options.get(&wprs_php::Key::from_bytes(b"auto_add".to_vec())) {
        // in_array( $menu_id, $auto_add, true ).
        Some(Value::Array(ids)) => Ok(ids.iter().any(|(_, v)| *v == Value::Int(id))),
        _ => crate::unsupported("nav_menu_options without an auto_add list"),
    }
}

/// WP_REST_Menus_Controller::get_menu_locations from the active theme's
/// nav_menu_locations mod.
fn menu_locations<C: RestContext>(ctx: &mut C, id: i64) -> Result<Vec<Vec<u8>>, RestError> {
    require_unhooked(ctx, "theme_mod_nav_menu_locations")?;
    let Value::String(stylesheet) = wprs_options::get(ctx, "stylesheet", None)? else {
        return crate::unsupported("non-string stylesheet option");
    };
    let mods_name = format!("theme_mods_{}", String::from_utf8_lossy(&stylesheet));
    let locations = match wprs_options::get(ctx, &mods_name, None)? {
        Value::Array(mods) => mods
            .get(&wprs_php::Key::from_bytes(b"nav_menu_locations".to_vec()))
            .cloned(),
        _ => None,
    };
    let mut out = Vec::new();
    match locations {
        None | Some(Value::Bool(false)) => {}
        Some(Value::Array(locations)) => {
            for (location, assigned) in locations.iter() {
                // $menu_id === $assigned_menu_id.
                if *assigned == Value::Int(id) {
                    out.push(match location {
                        wprs_php::Key::String(s) => s.clone(),
                        wprs_php::Key::Int(n) => n.to_string().into_bytes(),
                    });
                }
            }
        }
        Some(_) => return crate::unsupported("non-array nav_menu_locations theme mods"),
    }
    Ok(out)
}

/// WP_REST_Menus_Controller::check_has_read_only_access.
pub(crate) fn check_menu_read_access<C: RestContext>(
    ctx: &mut C,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    require_unhooked(ctx, "rest_menu_read_access")?;
    // edit_theme_options, edit_posts, then each REST post type's edit_posts
    // capability (edit_pages is the only one not already checked).
    for cap in [&b"edit_theme_options"[..], b"edit_posts", b"edit_pages"] {
        if crate::can(ctx, cap, &[])? {
            return Ok(Ok(()));
        }
    }
    Ok(Err(RestErrorResponse {
        code: "rest_cannot_view",
        message: "Sorry, you are not allowed to view menus.",
        status: crate::auth_required_code(ctx),
    }))
}

/// Fields the menus controller keeps in the embed context.
const MENU_EMBED: &[(&str, &[&str])] = &[("id", &[]), ("name", &[]), ("slug", &[])];

fn prepare_links<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
    term: &Row,
) -> Result<Links, RestError> {
    // $term->taxonomy: a shared term resolves to the last of its taxonomy
    // rows through the term cache.
    let term_tax = row_taxonomy(tax, term)?;
    if tax.query_var.is_empty() && tax.name != "wp_pattern_category" {
        return crate::unsupported("links of terms in non-public taxonomies");
    }
    let id = int(&field(term, "term_id"));
    let base = format!("/wp/v2/{}", tax.rest_base);
    let mut links = Links::new();
    // rest_get_route_for_term(): '' (the API root) for a taxonomy that is
    // not in REST.
    let route = if std::ptr::eq(term_tax, tax) {
        format!("{base}/{id}")
    } else {
        String::new()
    };
    let href = rest_url(ctx, route.as_bytes())?;
    add_link(&mut links, "self", href, Vec::new());
    let href = rest_url(ctx, base.as_bytes())?;
    add_link(&mut links, "collection", href, Vec::new());
    let href = rest_url(ctx, format!("wp/v2/taxonomies/{}", tax.name).as_bytes())?;
    add_link(&mut links, "about", href, Vec::new());
    let parent = int(&field(term, "parent"));
    if parent != 0
        && let Some(parent) = get_term(ctx, term_tax, parent)?
    {
        let parent_id = int(&field(&parent, "term_id"));
        let href = rest_url(ctx, format!("{base}/{parent_id}").as_bytes())?;
        add_link(
            &mut links,
            "up",
            href,
            vec![("embeddable".into(), Value::Bool(true))],
        );
    }
    for route in term_tax.object_types {
        let collection = rest_url(ctx, route.as_bytes())?;
        let href = add_query_arg(
            ctx,
            &[(tax.rest_base.as_bytes().to_vec(), Value::Int(id))],
            &collection,
        )?;
        add_link(&mut links, "https://api.w.org/post_type", href, Vec::new());
    }
    Ok(links)
}

/// Fields the terms controller keeps in the embed context.
const EMBED: &[(&str, &[&str])] = &[
    ("id", &[]),
    ("link", &[]),
    ("name", &[]),
    ("slug", &[]),
    ("taxonomy", &[]),
];

/// WP_REST_Terms_Controller::get_items_permissions_check (logged-out).
pub(crate) fn get_items_permission<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
    q: &crate::params::Query,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    // $tax_obj->cap->edit_terms.
    if q.edit && !crate::can(ctx, tax.edit_terms, &[])? {
        return Ok(Err(RestErrorResponse {
            code: "rest_forbidden_context",
            message: "Sorry, you are not allowed to edit terms in this taxonomy.",
            status: crate::auth_required_code(ctx),
        }));
    }
    let Some(&post_id) = q.post.as_ref().and_then(|p| p.first()) else {
        return Ok(Ok(()));
    };
    if post_id == 0 {
        return Ok(Ok(()));
    }
    let post = if post_id > 0 {
        crate::posts::get_post(ctx, post_id)?
    } else {
        None
    };
    let Some(post) = post else {
        return Ok(Err(RestErrorResponse {
            code: "rest_post_invalid_id",
            message: "Invalid post ID.",
            status: 400,
        }));
    };
    if !check_read_terms_permission_for_post(ctx, tax, &post)? {
        return Ok(Err(RestErrorResponse {
            code: "rest_forbidden_context",
            message: "Sorry, you are not allowed to view terms for this post.",
            status: crate::auth_required_code(ctx),
        }));
    }
    Ok(Ok(()))
}

/// WP_REST_Terms_Controller::check_read_terms_permission_for_post:
/// is_object_in_taxonomy, then is_post_publicly_viewable, then read_post.
fn check_read_terms_permission_for_post<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
    post: &Row,
) -> Result<bool, RestError> {
    let post_type = field(post, "post_type");
    let post_type = String::from_utf8_lossy(&post_type);
    if !wprs_model::registry::object_taxonomies(&post_type).contains(&tax.name) {
        return Ok(false);
    }
    for filter in ["is_post_type_viewable", "is_post_status_viewable"] {
        require_unhooked(ctx, filter)?;
    }
    // Core statuses are _builtin without publicly_queryable: public, and
    // neither internal nor protected.
    let status = wprs_query::wp_query::get_post_status(ctx, post)?;
    let viewable = wprs_model::registry::post_type(post_type.as_bytes())
        .is_some_and(wprs_model::registry::is_post_type_viewable)
        && wprs_model::registry::post_status(&status)
            .is_some_and(|s| s.public && !s.internal && !s.protected);
    if viewable {
        return Ok(true);
    }
    let id = int(&field(post, "ID"));
    crate::can(ctx, b"read_post", &[Value::Int(id)])
}

pub(crate) fn get_item<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
    matched: &Matched,
    q: &crate::params::Query,
) -> Outcome {
    let id = int(matched.param("id").unwrap_or_default());
    let Some(term) = get_term(ctx, tax, id)? else {
        return Ok(Err(invalid()));
    };
    let requested = crate::params::requested_fields(&q.raw)?;
    let mut response = prepare_item(ctx, tax, &term, requested.as_deref())?;
    if q.embed {
        let embed = if tax.menus { MENU_EMBED } else { EMBED };
        response.data = crate::embed_view(response.data, embed);
    }
    Ok(Ok(response))
}

fn slug_text(slug: &[u8], save: bool) -> Result<Vec<u8>, RestError> {
    wprs_formatting::slug::sanitize_title_with_dashes::<std::convert::Infallible>(slug, save)
        .map_err(|e| RestError::Unsupported(e.to_string()))
}

fn sql(bytes: &[u8]) -> Result<String, RestError> {
    String::from_utf8(wprs_db::esc_sql(bytes))
        .map_err(|_| RestError::Unsupported("non-UTF-8 term query values".into()))
}

/// wp_parse_id_list: absint each, unique, original order.
fn id_list(ids: &[i64]) -> Vec<i64> {
    let mut out: Vec<i64> = Vec::new();
    for id in ids {
        let id = id.unsigned_abs() as i64;
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// _get_term_hierarchy from the stored `{$taxonomy}_children` option.
fn term_hierarchy<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
) -> Result<Vec<(i64, Vec<i64>)>, RestError> {
    let Value::Array(children) = wprs_options::get(ctx, &format!("{}_children", tax.name), None)?
    else {
        return crate::unsupported("rebuilding a missing term hierarchy option");
    };
    Ok(children
        .iter()
        .map(|(parent, kids)| {
            let parent = match parent {
                wprs_php::Key::Int(n) => *n,
                wprs_php::Key::String(s) => int(s),
            };
            let kids = match kids {
                Value::Array(kids) => kids.iter().map(|(_, k)| k.to_int()).collect(),
                _ => Vec::new(),
            };
            (parent, kids)
        })
        .collect())
}

/// get_term_children over a loaded hierarchy.
fn term_children(hierarchy: &[(i64, Vec<i64>)], term_id: i64) -> Vec<i64> {
    let Some((_, kids)) = hierarchy.iter().find(|(p, _)| *p == term_id) else {
        return Vec::new();
    };
    let mut children = kids.clone();
    for child in kids {
        if *child == term_id {
            continue;
        }
        if hierarchy.iter().any(|(p, _)| p == child) {
            children.extend(term_children(hierarchy, *child));
        }
    }
    children
}

/// WP_REST_Terms_Controller::get_items through get_terms / wp_get_object_terms
/// and wp_count_terms (WP_Term_Query::get_terms without meta queries).
pub(crate) fn get_items<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
    q: &crate::params::Query,
) -> Outcome {
    require_unhooked(ctx, &format!("rest_{}_query", tax.name))?;
    require_term_filters_unhooked(ctx, tax)?;
    require_unhooked(ctx, "sanitize_title")?;
    let prefix = ctx.table_prefix();
    let per_page = q.per_page;
    let offset = match q.ints("offset") {
        Some([offset]) if *offset != 0 => *offset,
        _ => (q.page - 1) * per_page,
    };
    // WP_Term_Query::parse_query: absint( offset ).
    let offset = offset.unsigned_abs() as i64;
    // wp_get_object_terms for a `post` filter (object_ids in WP_Term_Query).
    let object = q
        .post
        .as_ref()
        .and_then(|p| p.first())
        .copied()
        .filter(|id| *id != 0);
    let parent: Option<i64> = if tax.hierarchical {
        match q.ints("parent") {
            Some([0]) => Some(0),
            Some([parent]) => Some(*parent),
            _ => None,
        }
    } else {
        None
    };
    // object_ids forces hide_empty off.
    let hide_empty = object.is_none() && q.bool("hide_empty").unwrap_or(false);
    let hierarchy_checked = match parent {
        Some(parent) if parent != 0 => {
            let hierarchy = term_hierarchy(ctx, tax)?;
            Some(hierarchy.iter().any(|(p, _)| *p == parent))
        }
        _ => None,
    };
    let include = id_list(q.ints("include").unwrap_or_default());
    let exclude = if include.is_empty() {
        id_list(q.ints("exclude").unwrap_or_default())
    } else {
        Vec::new()
    };
    let raw_slugs: Vec<Vec<u8>> = q.slugs.clone().unwrap_or_default();
    // orderby, parsed before the slugs are sanitized.
    let orderby = match q.string("orderby").unwrap_or(b"name") {
        b"include_slugs" => b"slug__in".as_slice(),
        other => other,
    };
    let orderby = match orderby {
        b"name" | b"slug" | b"term_group" => {
            format!("t.{}", String::from_utf8_lossy(orderby))
        }
        b"count" | b"description" => format!("tt.{}", String::from_utf8_lossy(orderby)),
        b"include" if !include.is_empty() => format!(
            "FIELD( t.term_id, {} )",
            include
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(",")
        ),
        b"slug__in" if !raw_slugs.is_empty() => {
            let mut slugs = Vec::new();
            for slug in &raw_slugs {
                slugs.push(sql(&slug_text(slug, false)?)?);
            }
            format!("FIELD( t.slug, '{}')", slugs.join("', '"))
        }
        b"id" | b"" => "t.term_id".to_string(),
        _ => "t.name".to_string(),
    };
    let order = match q.string("order").unwrap_or(b"asc") {
        o if o.eq_ignore_ascii_case(b"ASC") => "ASC",
        _ => "DESC",
    };
    let mut wheres = vec![format!("tt.taxonomy IN ('{}')", tax.name)];
    if !include.is_empty() {
        wheres.push(format!(
            "t.term_id IN ( {} )",
            include
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(",")
        ));
    }
    if !exclude.is_empty() {
        wheres.push(format!(
            "t.term_id NOT IN ({})",
            exclude
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(",")
        ));
    }
    if !raw_slugs.is_empty() {
        let mut slugs = Vec::new();
        for slug in &raw_slugs {
            let clean = wprs_formatting::slug::sanitize_title::<_, std::convert::Infallible>(
                ctx, slug, b"",
            )
            .map_err(|e| RestError::Unsupported(e.to_string()))?;
            slugs.push(String::from_utf8_lossy(&clean).into_owned());
        }
        wheres.push(format!("t.slug IN ('{}')", slugs.join("', '")));
    }
    if let Some(id) = object {
        wheres.push(format!("tr.object_id IN ({id})"));
    }
    if let Some(parent) = parent {
        wheres.push(format!("tt.parent = '{parent}'"));
    }
    let search = q
        .string("search")
        .filter(|s| !s.is_empty() && *s != b"0")
        .map(<[u8]>::to_vec);
    let search_where = match &search {
        Some(search) => {
            // $wpdb->esc_like then prepare( '%s' ).
            let mut like = Vec::new();
            for c in search {
                if matches!(c, b'_' | b'%' | b'\\') {
                    like.push(b'\\');
                }
                like.push(*c);
            }
            let like = sql(&[b"%".as_slice(), &like, b"%"].concat())?;
            Some(format!(
                "((t.name LIKE '{like}') OR (t.slug LIKE '{like}'))"
            ))
        }
        None => None,
    };
    let mut join = format!("INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id");
    if object.is_some() {
        join += &format!(
            " INNER JOIN {prefix}term_relationships AS tr ON tr.term_taxonomy_id = tt.term_taxonomy_id"
        );
    }
    let distinct = if object.is_some() { "DISTINCT " } else { "" };
    let hierarchical = tax.hierarchical;
    // The items query: hierarchical taxonomies skip the count clause and LIMIT.
    let mut item_wheres = wheres.clone();
    if hide_empty && !hierarchical {
        item_wheres.push("tt.count > 0".into());
    }
    if let Some(search) = &search_where {
        item_wheres.push(search.clone());
    }
    let limit = if per_page != 0 && !hierarchical && parent.is_none() {
        if offset != 0 {
            format!(" LIMIT {offset},{per_page}")
        } else {
            format!(" LIMIT {per_page}")
        }
    } else {
        String::new()
    };
    let order_sql = if orderby.is_empty() {
        String::new()
    } else {
        format!(" ORDER BY {orderby} {order}")
    };
    let mut ids: Vec<i64> = if hierarchy_checked == Some(false) {
        Vec::new()
    } else {
        ctx.query_column(&format!(
            "SELECT {distinct}t.term_id FROM {prefix}terms AS t {join} WHERE {}{order_sql}{limit}",
            item_wheres.join(" AND ")
        ))?
        .iter()
        .map(|id| int(id))
        .collect()
    };
    let mut rows = Vec::new();
    if !ids.is_empty() {
        let joined = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
        rows = ctx.query_rows(&format!(
            "SELECT t.*, tt.* FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE t.term_id IN ({joined})"
        ))?;
    }
    // Make sure empty categories that have children are shown.
    if hierarchical && hide_empty && !ids.is_empty() {
        let hierarchy = term_hierarchy(ctx, tax)?;
        let mut kept = Vec::new();
        for id in &ids {
            let count = rows
                .iter()
                .find(|r| int(&field(r, "term_id")) == *id)
                .map_or(0, |r| int(&field(r, "count")));
            if count != 0 {
                kept.push(*id);
                continue;
            }
            let children = term_children(&hierarchy, *id);
            let mut child_has_posts = false;
            for child in children {
                if let Some(child) = get_term(ctx, tax, child)?
                    && int(&field(&child, "count")) != 0
                {
                    child_has_posts = true;
                    break;
                }
            }
            if child_has_posts {
                kept.push(*id);
            }
        }
        ids = kept;
    }
    // Hierarchical queries are not limited, so offset/number apply now.
    if hierarchical && per_page != 0 {
        ids = ids
            .into_iter()
            .skip(offset as usize)
            .take(per_page as usize)
            .collect();
    }
    // wp_count_terms: the same query with fields=count (never hierarchical).
    let total = if hierarchy_checked == Some(false) {
        0
    } else {
        let mut count_wheres = wheres.clone();
        if hide_empty {
            count_wheres.push("tt.count > 0".into());
        }
        if let Some(search) = &search_where {
            count_wheres.push(search.clone());
        }
        ctx.query_column(&format!(
            "SELECT {distinct}COUNT(*) FROM {prefix}terms AS t {join} WHERE {}",
            count_wheres.join(" AND ")
        ))?
        .first()
        .map_or(0, |n| int(n))
    };
    let requested = crate::params::requested_fields(&q.raw)?;
    let mut items = Vec::new();
    for id in &ids {
        // _prime_term_caches() stores one object per term_id: the last
        // taxonomy row of a shared term wins.
        if let Some(term) = rows.iter().rfind(|r| int(&field(r, "term_id")) == *id) {
            if q.edit {
                // map_meta_cap's get_term( $id ) reads that primed cache
                // entry, so a shared term is checked with the capabilities
                // of the taxonomy of that row.
                // get_taxonomy( $term->taxonomy ) fails: do_not_allow.
                if !wprs_auth::capabilities::taxonomy_registered(&field(term, "taxonomy")) {
                    continue;
                }
                let term_tax = row_taxonomy(tax, term)?;
                let allowed = if std::ptr::eq(term_tax, tax) {
                    crate::can(ctx, b"edit_term", &[Value::Int(*id)])?
                } else {
                    crate::can(ctx, term_tax.edit_terms, &[Value::Int(*id)])?
                };
                if !allowed {
                    continue;
                }
            }
            let mut response = prepare_item(ctx, tax, term, requested.as_deref())?;
            if q.embed {
                let embed = if tax.menus { MENU_EMBED } else { EMBED };
                response.data = crate::embed_view(response.data, embed);
            }
            items.push(for_collection(ctx, response)?);
        }
    }
    let mut response = RestResponse::new(list(items));
    response.header("X-WP-Total", total.to_string(), true);
    let max_pages = (total + per_page - 1) / per_page;
    response.header("X-WP-TotalPages", max_pages.to_string(), true);
    let page = (offset as f64 / per_page as f64 + 1.0).ceil() as i64;
    let route = format!("/wp/v2/{}", tax.rest_base);
    crate::pagination_links(ctx, &mut response, q, route.as_bytes(), page, max_pages)?;
    Ok(Ok(response))
}

/// This module's REST handlers (see `crate::handlers`).
pub(crate) fn handlers<C: RestContext + 'static>() -> Vec<crate::handlers::Handler<C>> {
    use crate::handlers::{Handler, READABLE};
    vec![
        Handler::new("/wp/v2/categories", READABLE, |ctx, c| {
            get_items(ctx, &CATEGORY, c.query)
        }),
        Handler::new(r"/wp/v2/categories/(?P<id>[\d]+)", READABLE, |ctx, c| {
            get_item(ctx, &CATEGORY, c.matched, c.query)
        }),
        Handler::new("/wp/v2/tags", READABLE, |ctx, c| {
            get_items(ctx, &POST_TAG, c.query)
        }),
        Handler::new(r"/wp/v2/tags/(?P<id>[\d]+)", READABLE, |ctx, c| {
            get_item(ctx, &POST_TAG, c.matched, c.query)
        }),
        Handler::new("/wp/v2/menus", READABLE, |ctx, c| {
            get_items(ctx, &NAV_MENU, c.query)
        }),
        Handler::new(r"/wp/v2/menus/(?P<id>[\d]+)", READABLE, |ctx, c| {
            get_item(ctx, &NAV_MENU, c.matched, c.query)
        }),
        Handler::new("/wp/v2/wp_pattern_category", READABLE, |ctx, c| {
            get_items(ctx, &WP_PATTERN_CATEGORY, c.query)
        }),
        Handler::new(
            r"/wp/v2/wp_pattern_category/(?P<id>[\d]+)",
            READABLE,
            |ctx, c| get_item(ctx, &WP_PATTERN_CATEGORY, c.matched, c.query),
        ),
    ]
}

/// The permission_callback of each endpoint.
pub(crate) fn permissions<C: RestContext>() -> Vec<crate::handlers::Permission<C>> {
    use crate::handlers::{Permission, READABLE};
    vec![
        Permission::new("/wp/v2/categories", READABLE, |ctx, c| {
            get_items_permission(ctx, &CATEGORY, c.query)
        }),
        Permission::new(r"/wp/v2/categories/(?P<id>[\d]+)", READABLE, |ctx, c| {
            get_item_permission(ctx, &CATEGORY, c.matched, c.query)
        }),
        Permission::new("/wp/v2/tags", READABLE, |ctx, c| {
            get_items_permission(ctx, &POST_TAG, c.query)
        }),
        Permission::new(r"/wp/v2/tags/(?P<id>[\d]+)", READABLE, |ctx, c| {
            get_item_permission(ctx, &POST_TAG, c.matched, c.query)
        }),
        // WP_REST_Menus_Controller: the terms checks, then read-only access.
        Permission::new(
            "/wp/v2/menus",
            READABLE,
            |ctx, c| match get_items_permission(ctx, &NAV_MENU, c.query)? {
                Ok(()) => check_menu_read_access(ctx),
                denied => Ok(denied),
            },
        ),
        Permission::new(
            r"/wp/v2/menus/(?P<id>[\d]+)",
            READABLE,
            |ctx, c| match get_item_permission(ctx, &NAV_MENU, c.matched, c.query)? {
                Ok(()) => check_menu_read_access(ctx),
                denied => Ok(denied),
            },
        ),
        Permission::new("/wp/v2/wp_pattern_category", READABLE, |ctx, c| {
            get_items_permission(ctx, &WP_PATTERN_CATEGORY, c.query)
        }),
        Permission::new(
            r"/wp/v2/wp_pattern_category/(?P<id>[\d]+)",
            READABLE,
            |ctx, c| get_item_permission(ctx, &WP_PATTERN_CATEGORY, c.matched, c.query),
        ),
    ]
}
