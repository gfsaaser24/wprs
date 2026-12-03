//! wp-includes/category-template.php (7.1.4) and its walkers
//! (class-walker-category.php, class-walker-category-dropdown.php):
//! category and tag links, parents lists, post term lists, has_term(),
//! term descriptions, wp_generate_tag_cloud() and the category tree walks,
//! with the taxonomy.php helpers they call (WP_Term::get_instance(),
//! get_term(), get_term_field(), get_ancestors(), is_object_in_term()).
//!
//! Refused explicitly: callable arguments (walker objects, topic count
//! callbacks other than the defaults), Walker_Category feed links, and
//! object-valued filters with callbacks attached.
use crate::Ctx;
use crate::walker::{self, Walker, empty, property};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::Row;

type Result<T> = std::result::Result<T, String>;

fn err(e: impl std::fmt::Debug) -> String {
    format!("{e:?}")
}

fn text(s: &[u8]) -> Value {
    Value::String(s.to_vec())
}

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

/// A WP_Error as the oracle prints it.
fn wp_error(code: &str, message: &str) -> Value {
    let mut properties = PhpArray::new();
    properties.insert(key("code"), text(code.as_bytes()));
    properties.insert(key("message"), text(message.as_bytes()));
    Value::Object {
        class: "WP_Error".into(),
        properties,
    }
}

fn is_error(v: &Value) -> bool {
    matches!(v, Value::Object { class, .. } if class == "WP_Error")
}

fn hooked(ctx: &mut Ctx, name: &str) -> bool {
    wprs_hooks::HookContext::hooks(ctx)
        .has(name, None, None)
        .to_bool()
}

fn refuse_hooked(ctx: &mut Ctx, names: &[&str]) -> Result<()> {
    for name in names {
        if hooked(ctx, name) {
            return Err(format!("{name} callbacks"));
        }
    }
    Ok(())
}

fn filter(ctx: &mut Ctx, name: &str, value: Value, args: &[Value]) -> Value {
    wprs_hooks::apply_filters(ctx, name, value, args)
}

/// apply_filters( 'list_cats', $name, $category ): default-filters.php adds
/// wptexturize; it runs here when the registry does not hold it.
fn list_cats(ctx: &mut Ctx, name: Vec<u8>, category: &Value) -> Result<Value> {
    let registered = wprs_hooks::HookContext::hooks(ctx)
        .has("list_cats", Some("wptexturize"), Some(10))
        .to_bool();
    let name = if registered {
        name
    } else {
        wprs_formatting::texturize::wptexturize(ctx, &name).map_err(err)?
    };
    Ok(filter(
        ctx,
        "list_cats",
        Value::String(name),
        std::slice::from_ref(category),
    ))
}

/// _post_format_get_term(), default-filters.php's `get_post_format`
/// callback: a post format term is named by get_post_format_string().
fn post_format_name(mut row: Row) -> Row {
    if field(&row, "taxonomy") != b"post_format" {
        return row;
    }
    let slug = field(&row, "slug");
    let format = String::from_utf8_lossy(&slug).replace("post-format-", "");
    let name: &str = match format.as_str() {
        "" | "standard" => "Standard",
        "aside" => "Aside",
        "chat" => "Chat",
        "gallery" => "Gallery",
        "link" => "Link",
        "image" => "Image",
        "quote" => "Quote",
        "status" => "Status",
        "video" => "Video",
        "audio" => "Audio",
        _ => "",
    };
    if let Some(slot) = row.iter_mut().find(|(k, _)| k == "name") {
        slot.1 = Some(name.as_bytes().to_vec());
    }
    row
}

fn field(row: &Row, name: &str) -> Vec<u8> {
    row.iter()
        .find(|(k, _)| k == name)
        .and_then(|(_, v)| v.clone())
        .unwrap_or_default()
}

fn int_field(row: &Row, name: &str) -> i64 {
    Value::String(field(row, name)).to_int().max(0)
}

const TERM_FIELDS: [&str; 10] = [
    "term_id",
    "name",
    "slug",
    "term_group",
    "term_taxonomy_id",
    "taxonomy",
    "description",
    "parent",
    "count",
    "filter",
];

/// new WP_Term( sanitize_term( $row, $taxonomy, 'raw' ) )
pub(crate) fn term_object(row: &Row) -> Value {
    let mut properties = PhpArray::new();
    for name in TERM_FIELDS {
        let value = match name {
            "term_id" | "term_group" | "term_taxonomy_id" | "parent" | "count" => {
                Value::Int(int_field(row, name))
            }
            "filter" => text(b"raw"),
            _ => Value::String(field(row, name)),
        };
        properties.insert(key(name), value);
    }
    Value::Object {
        class: "WP_Term".into(),
        properties,
    }
}

/// A term object's fields as a row (for the link builders).
fn object_row(term: &Value) -> Row {
    TERM_FIELDS
        .iter()
        .map(|name| {
            let v = property(term, name);
            let bytes = match v {
                Value::Null => None,
                other => Some(other.to_string_bytes()),
            };
            ((*name).to_string(), bytes)
        })
        .collect()
}

/// The outcome of WP_Term::get_instance() and get_term().
#[derive(Debug, Clone)]
pub(crate) enum Lookup {
    Term(Row),
    None,
    Error(&'static str, &'static str),
}

fn taxonomy_exists(name: &[u8]) -> bool {
    wprs_model::registry::taxonomy(name).is_some()
}

/// WP_Term::get_instance( $term_id, $taxonomy )
fn get_instance(ctx: &mut Ctx, term_id: i64, taxonomy: &[u8]) -> Result<Lookup> {
    if term_id == 0 {
        return Ok(Lookup::None);
    }
    if let Some(row) = ctx.cache.get_term(term_id)
        && (taxonomy.is_empty() || field(&row, "taxonomy") == taxonomy)
    {
        return Ok(Lookup::Term(row));
    }
    let prefix = wprs_query::QueryContext::table_prefix(ctx);
    let rows = wprs_query::QueryContext::query_rows(
        ctx,
        &format!(
            "SELECT t.*, tt.* FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE t.term_id = {term_id}"
        ),
    )
    .map_err(err)?;
    if rows.is_empty() {
        return Ok(Lookup::None);
    }
    let mut found: Option<Row> = None;
    if !taxonomy.is_empty() {
        found = rows
            .iter()
            .find(|r| field(r, "taxonomy") == taxonomy)
            .cloned();
    } else if rows.len() == 1 {
        found = Some(rows[0].clone());
    } else {
        for row in &rows {
            if !taxonomy_exists(&field(row, "taxonomy")) {
                continue;
            }
            if found.is_some() {
                return Ok(Lookup::Error(
                    "ambiguous_term_id",
                    "Term ID is shared between multiple taxonomies",
                ));
            }
            found = Some(row.clone());
        }
    }
    let Some(found) = found else {
        return Ok(Lookup::None);
    };
    if !taxonomy_exists(&field(&found, "taxonomy")) {
        return Ok(Lookup::Error("invalid_taxonomy", "Invalid taxonomy."));
    }
    if rows.len() == 1 {
        ctx.cache.add_term(term_id, found.clone());
    }
    Ok(Lookup::Term(found))
}

/// get_term( $term, $taxonomy ) with OBJECT output and the raw filter.
pub(crate) fn get_term(ctx: &mut Ctx, term: &Value, taxonomy: &[u8]) -> Result<Lookup> {
    if empty(term) {
        return Ok(Lookup::Error("invalid_term", "Empty Term."));
    }
    if !taxonomy.is_empty() && !taxonomy_exists(taxonomy) {
        return Ok(Lookup::Error("invalid_taxonomy", "Invalid taxonomy."));
    }
    let found = match term {
        Value::Object { class, .. } if class == "WP_Term" => Lookup::Term(object_row(term)),
        Value::Object { .. } => {
            let current = property(term, "filter");
            if empty(&current) || current == text(b"raw") {
                Lookup::Term(object_row(term))
            } else {
                get_instance(ctx, property(term, "term_id").to_int(), b"")?
            }
        }
        Value::Array(_) => return Err("get_term() with an array".into()),
        other => get_instance(ctx, other.to_int(), taxonomy)?,
    };
    if let Lookup::Term(row) = &found {
        let taxonomy = String::from_utf8_lossy(&field(row, "taxonomy")).into_owned();
        if taxonomy == "post_format" {
            refuse_hooked(ctx, &["get_term"])?;
            return Ok(Lookup::Term(post_format_name(row.clone())));
        }
        refuse_hooked(ctx, &["get_term", &format!("get_{taxonomy}")])?;
    }
    Ok(found)
}

/// get_term_link( $term, $taxonomy ): the URL or a WP_Error.
pub(crate) fn get_term_link(ctx: &mut Ctx, term: &Value, taxonomy: &[u8]) -> Result<Value> {
    let looked = match term {
        Value::Object { .. } => get_term(ctx, term, taxonomy)?,
        Value::Int(_) => get_term(ctx, term, taxonomy)?,
        _ => return Err("get_term_link() by slug".into()),
    };
    let row = match looked {
        Lookup::Term(row) => row,
        Lookup::None => return Ok(wp_error("invalid_term", "Empty Term.")),
        Lookup::Error(code, message) => return Ok(wp_error(code, message)),
    };
    let link = wprs_feeds::permalinks::get_term_link(ctx, &row).map_err(err)?;
    Ok(Value::String(link))
}

fn esc_url(ctx: &mut Ctx, url: &[u8]) -> Result<Vec<u8>> {
    wprs_feeds::content::esc_url(ctx, url).map_err(err)
}

fn esc_attr(ctx: &mut Ctx, value: &[u8]) -> Result<Vec<u8>> {
    wprs_feeds::content::esc_attr(ctx, value).map_err(err)
}

/// get_category_link( $category )
pub(crate) fn get_category_link(ctx: &mut Ctx, category: &Value) -> Result<Value> {
    let category = match category {
        Value::Object { .. } => category.clone(),
        other => Value::Int(other.to_int()),
    };
    let link = get_term_link(ctx, &category, b"")?;
    Ok(if is_error(&link) { text(b"") } else { link })
}

/// get_ancestors( $term_id, $taxonomy, 'taxonomy' )
fn get_ancestors(ctx: &mut Ctx, term_id: i64, taxonomy: &[u8]) -> Result<Vec<i64>> {
    let mut ancestors: Vec<i64> = Vec::new();
    refuse_hooked(ctx, &["get_ancestors"])?;
    if term_id == 0 {
        return Ok(ancestors);
    }
    let mut term = get_term(ctx, &Value::Int(term_id), taxonomy)?;
    while let Lookup::Term(row) = &term {
        let parent = int_field(row, "parent");
        if parent == 0 || ancestors.contains(&parent) {
            break;
        }
        ancestors.push(parent);
        term = get_term(ctx, &Value::Int(parent), taxonomy)?;
    }
    Ok(ancestors)
}

/// wp_validate_boolean()
fn validate_boolean(value: &Value) -> bool {
    match value {
        Value::Bool(b) => *b,
        Value::String(s) if s.eq_ignore_ascii_case(b"false") => false,
        other => other.to_bool(),
    }
}

/// wp_parse_args( $args, $defaults ) for an array or an empty string.
fn parse_args(args: &Value, defaults: &[(&str, Value)]) -> Result<PhpArray> {
    let mut out = PhpArray::new();
    for (name, value) in defaults {
        out.insert(key(name), value.clone());
    }
    match args {
        Value::Array(given) => {
            for (k, v) in given.iter() {
                out.insert(k.clone(), v.clone());
            }
        }
        Value::String(s) if s.is_empty() => {}
        Value::Null => {}
        _ => return Err("wp_parse_args() with a query string".into()),
    }
    Ok(out)
}

fn arg(args: &PhpArray, name: &str) -> Value {
    args.get(&key(name)).cloned().unwrap_or(Value::Null)
}

/// get_term_parents_list( $term_id, $taxonomy, $args )
pub(crate) fn get_term_parents_list(
    ctx: &mut Ctx,
    term_id: &Value,
    taxonomy: &[u8],
    args: &Value,
) -> Result<Value> {
    let mut list = Vec::new();
    let term = match get_term(ctx, term_id, taxonomy)? {
        Lookup::Error(code, message) => return Ok(wp_error(code, message)),
        Lookup::None => return Ok(Value::String(list)),
        Lookup::Term(row) => row,
    };
    let term_id = int_field(&term, "term_id");
    let mut args = parse_args(
        args,
        &[
            ("format", text(b"name")),
            ("separator", text(b"/")),
            ("link", Value::Bool(true)),
            ("inclusive", Value::Bool(true)),
        ],
    )?;
    for name in ["link", "inclusive"] {
        let v = validate_boolean(&arg(&args, name));
        args.insert(key(name), Value::Bool(v));
    }
    let mut parents = get_ancestors(ctx, term_id, taxonomy)?;
    if arg(&args, "inclusive").to_bool() {
        parents.insert(0, term_id);
    }
    let separator = arg(&args, "separator").to_string_bytes();
    let slug_format = arg(&args, "format") == text(b"slug");
    for id in parents.iter().rev() {
        let Lookup::Term(parent) = get_term(ctx, &Value::Int(*id), taxonomy)? else {
            return Err("get_term_parents_list() over a missing ancestor".into());
        };
        let name = field(&parent, if slug_format { "slug" } else { "name" });
        if arg(&args, "link").to_bool() {
            let link = get_term_link(ctx, &Value::Int(int_field(&parent, "term_id")), taxonomy)?;
            if is_error(&link) {
                return Err("esc_url() of a WP_Error".into());
            }
            let link = esc_url(ctx, &link.to_string_bytes())?;
            list.extend_from_slice(b"<a href=\"");
            list.extend_from_slice(&link);
            list.extend_from_slice(b"\">");
            list.extend_from_slice(&name);
            list.extend_from_slice(b"</a>");
            list.extend_from_slice(&separator);
        } else {
            list.extend_from_slice(&name);
            list.extend_from_slice(&separator);
        }
    }
    Ok(Value::String(list))
}

/// get_category_parents( $category_id, $link, $separator, $nicename )
pub(crate) fn get_category_parents(
    ctx: &mut Ctx,
    category_id: &Value,
    link: &Value,
    separator: &Value,
    nicename: &Value,
) -> Result<Value> {
    let mut args = PhpArray::new();
    args.insert(key("separator"), separator.clone());
    args.insert(key("link"), link.clone());
    args.insert(
        key("format"),
        text(if nicename.to_bool() { b"slug" } else { b"name" }),
    );
    get_term_parents_list(ctx, category_id, b"category", &Value::Array(args))
}

/// get_post( $post ): the post row for a positive ID (no global post here).
fn post_row(ctx: &mut Ctx, post: &Value) -> Result<Option<Row>> {
    let id = match post {
        Value::Int(_) | Value::String(_) | Value::Float(_) => post.to_int(),
        _ => 0,
    };
    if id <= 0 {
        return Ok(None);
    }
    let prefix = wprs_query::QueryContext::table_prefix(ctx);
    let rows = wprs_query::QueryContext::query_rows(
        ctx,
        &format!("SELECT ID, post_type FROM {prefix}posts WHERE ID = {id}"),
    )
    .map_err(err)?;
    Ok(rows.into_iter().next())
}

/// The object's terms: get_object_term_cache() or wp_get_object_terms().
enum ObjectTerms {
    List(Vec<Row>),
    Error(&'static str, &'static str),
}

fn object_terms(ctx: &mut Ctx, id: i64, taxonomy: &[u8]) -> Result<ObjectTerms> {
    // wp_get_object_terms(): an empty taxonomy list is no terms.
    if taxonomy.is_empty() || taxonomy == b"0" {
        return Ok(ObjectTerms::List(Vec::new()));
    }
    if !taxonomy_exists(taxonomy) {
        return Ok(ObjectTerms::Error("invalid_taxonomy", "Invalid taxonomy."));
    }
    let taxonomy = String::from_utf8_lossy(taxonomy).into_owned();
    let rows = wprs_feeds::terms::get_the_terms(ctx, id, &taxonomy).map_err(err)?;
    Ok(ObjectTerms::List(
        rows.into_iter().map(post_format_name).collect(),
    ))
}

fn list(values: Vec<Value>) -> Value {
    let mut array = PhpArray::new();
    for (i, v) in values.into_iter().enumerate() {
        array.insert(Key::Int(i as i64), v);
    }
    Value::Array(array)
}

/// get_the_terms( $post, $taxonomy ): false, a WP_Error or the term list.
pub(crate) fn get_the_terms(ctx: &mut Ctx, post: &Value, taxonomy: &[u8]) -> Result<Value> {
    let Some(post) = post_row(ctx, post)? else {
        return Ok(Value::Bool(false));
    };
    let id = int_field(&post, "ID");
    let terms = match object_terms(ctx, id, taxonomy)? {
        ObjectTerms::Error(code, message) => wp_error(code, message),
        ObjectTerms::List(rows) => list(rows.iter().map(term_object).collect()),
    };
    let terms = filter(
        ctx,
        "get_the_terms",
        terms,
        &[Value::Int(id), Value::String(taxonomy.to_vec())],
    );
    if empty(&terms) {
        return Ok(Value::Bool(false));
    }
    Ok(terms)
}

fn objects(value: &Value) -> Vec<Value> {
    match value {
        Value::Array(a) => a.iter().map(|(_, v)| v.clone()).collect(),
        _ => Vec::new(),
    }
}

/// _make_cat_compat( $category )
fn make_cat_compat(category: &mut Value) {
    if let Value::Object { properties, class } = category
        && class != "WP_Error"
    {
        let get = |p: &PhpArray, n: &str| p.get(&key(n)).cloned().unwrap_or(Value::Null);
        let pairs = [
            ("cat_ID", "term_id"),
            ("category_count", "count"),
            ("category_description", "description"),
            ("cat_name", "name"),
            ("category_nicename", "slug"),
            ("category_parent", "parent"),
        ];
        for (to, from) in pairs {
            let v = get(properties, from);
            properties.insert(key(to), v);
        }
    }
}

/// get_the_category( $post_id )
pub(crate) fn get_the_category(ctx: &mut Ctx, post_id: &Value) -> Result<Value> {
    let categories = get_the_terms(ctx, post_id, b"category")?;
    let mut categories = if !categories.to_bool() || is_error(&categories) {
        Vec::new()
    } else {
        objects(&categories)
    };
    for category in categories.iter_mut() {
        make_cat_compat(category);
    }
    Ok(filter(
        ctx,
        "get_the_categories",
        list(categories),
        std::slice::from_ref(post_id),
    ))
}

/// get_the_category_by_ID( $cat_id )
pub(crate) fn get_the_category_by_id(ctx: &mut Ctx, cat_id: &Value) -> Result<Value> {
    Ok(match get_term(ctx, &Value::Int(cat_id.to_int()), b"")? {
        Lookup::Error(code, message) => wp_error(code, message),
        Lookup::None => text(b""),
        Lookup::Term(row) => Value::String(field(&row, "name")),
    })
}

fn using_permalinks(ctx: &mut Ctx) -> Result<bool> {
    let structure = wprs_options::get(ctx, "permalink_structure", None).map_err(err)?;
    Ok(structure.to_bool())
}

/// get_the_category_list( $separator, $parents, $post_id )
pub(crate) fn get_the_category_list(
    ctx: &mut Ctx,
    separator: &Value,
    parents: &Value,
    post_id: &Value,
) -> Result<Value> {
    let in_taxonomy = match post_row(ctx, post_id)? {
        Some(post) => {
            let post_type = String::from_utf8_lossy(&field(&post, "post_type")).into_owned();
            wprs_model::registry::object_taxonomies(&post_type).contains(&"category")
        }
        None => false,
    };
    if !in_taxonomy {
        return Ok(filter(
            ctx,
            "the_category",
            text(b""),
            &[separator.clone(), parents.clone()],
        ));
    }
    let categories = get_the_category(ctx, post_id)?;
    let categories = filter(
        ctx,
        "the_category_list",
        categories,
        std::slice::from_ref(post_id),
    );
    let categories = objects(&categories);
    if categories.is_empty() {
        return Ok(filter(
            ctx,
            "the_category",
            text(b"Uncategorized"),
            &[separator.clone(), parents.clone()],
        ));
    }
    let rel: &[u8] = if using_permalinks(ctx)? {
        b"rel=\"category tag\""
    } else {
        b"rel=\"category\""
    };
    let sep = separator.to_string_bytes();
    let mode = parents.to_string_bytes().to_ascii_lowercase();
    let mut thelist: Vec<u8> = Vec::new();
    let link_of = |ctx: &mut Ctx, category: &Value| -> Result<Vec<u8>> {
        let link = get_category_link(ctx, &property(category, "term_id"))?;
        esc_url(ctx, &link.to_string_bytes())
    };
    let ul = sep.is_empty() && matches!(separator, Value::String(_));
    if ul {
        thelist.extend_from_slice(b"<ul class=\"post-categories\">");
    }
    for (i, category) in categories.iter().enumerate() {
        let name = property(category, "name").to_string_bytes();
        let parent = property(category, "parent");
        if ul {
            thelist.extend_from_slice(b"\n\t<li>");
        } else if i > 0 {
            thelist.extend_from_slice(&sep);
        }
        let close: &[u8] = if ul { b"</a></li>" } else { b"</a>" };
        match mode.as_slice() {
            b"multiple" => {
                if parent.to_bool() {
                    let parents_list = get_category_parents(
                        ctx,
                        &parent,
                        &Value::Bool(true),
                        separator,
                        &Value::Bool(false),
                    )?;
                    thelist.extend_from_slice(&parents_list.to_string_bytes());
                }
                let link = link_of(ctx, category)?;
                thelist.extend_from_slice(b"<a href=\"");
                thelist.extend_from_slice(&link);
                thelist.extend_from_slice(b"\" ");
                thelist.extend_from_slice(rel);
                thelist.extend_from_slice(b">");
                thelist.extend_from_slice(&name);
                thelist.extend_from_slice(close);
            }
            b"single" => {
                let link = link_of(ctx, category)?;
                thelist.extend_from_slice(b"<a href=\"");
                thelist.extend_from_slice(&link);
                // The list form has two spaces before rel.
                thelist.extend_from_slice(if ul { b"\"  " } else { b"\" " });
                thelist.extend_from_slice(rel);
                thelist.extend_from_slice(b">");
                if parent.to_bool() {
                    let parents_list = get_category_parents(
                        ctx,
                        &parent,
                        &Value::Bool(false),
                        separator,
                        &Value::Bool(false),
                    )?;
                    thelist.extend_from_slice(&parents_list.to_string_bytes());
                }
                thelist.extend_from_slice(&name);
                thelist.extend_from_slice(close);
            }
            _ => {
                let link = link_of(ctx, category)?;
                thelist.extend_from_slice(b"<a href=\"");
                thelist.extend_from_slice(&link);
                thelist.extend_from_slice(b"\" ");
                thelist.extend_from_slice(rel);
                thelist.extend_from_slice(b">");
                thelist.extend_from_slice(&name);
                thelist.extend_from_slice(close);
            }
        }
    }
    if ul {
        thelist.extend_from_slice(b"</ul>");
    }
    Ok(filter(
        ctx,
        "the_category",
        Value::String(thelist),
        &[separator.clone(), parents.clone()],
    ))
}

/// has_term( $term, $taxonomy, $post )
pub(crate) fn has_term(ctx: &mut Ctx, term: &Value, taxonomy: &[u8], post: &Value) -> Result<bool> {
    let Some(post) = post_row(ctx, post)? else {
        return Ok(false);
    };
    let id = int_field(&post, "ID");
    // is_object_in_term( $post->ID, $taxonomy, $term )
    let rows = match object_terms(ctx, id, taxonomy)? {
        ObjectTerms::Error(..) => return Ok(false),
        ObjectTerms::List(rows) => rows,
    };
    if rows.is_empty() {
        return Ok(false);
    }
    if empty(term) {
        return Ok(true);
    }
    let terms: Vec<Value> = match term {
        Value::Array(a) => a.iter().map(|(_, v)| v.clone()).collect(),
        other => vec![other.clone()],
    };
    let ints: Vec<i64> = terms
        .iter()
        .filter_map(|t| match t {
            Value::Int(n) => Some(*n),
            _ => None,
        })
        .collect();
    let strs: Vec<Value> = if ints.is_empty() {
        terms.clone()
    } else {
        // array_diff() compares string forms.
        let int_strings: Vec<Vec<u8>> = ints.iter().map(|n| n.to_string().into_bytes()).collect();
        terms
            .iter()
            .filter(|t| !int_strings.contains(&t.to_string_bytes()))
            .cloned()
            .collect()
    };
    for row in &rows {
        let term_id = int_field(row, "term_id");
        if !ints.is_empty() && ints.contains(&term_id) {
            return Ok(true);
        }
        if !strs.is_empty() {
            let numeric: Vec<i64> = strs
                .iter()
                .filter(|s| s.numeric_value().is_some())
                .map(Value::to_int)
                .collect();
            if numeric.contains(&term_id) {
                return Ok(true);
            }
            let name = Value::String(field(row, "name"));
            let slug = Value::String(field(row, "slug"));
            if strs.contains(&name) || strs.contains(&slug) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// in_category( $category, $post )
pub(crate) fn in_category(ctx: &mut Ctx, category: &Value, post: &Value) -> Result<bool> {
    if empty(category) {
        return Ok(false);
    }
    has_term(ctx, category, b"category", post)
}

/// get_term_field( 'description', $term ) in the display context.
fn term_description_field(ctx: &mut Ctx, term: &Value) -> Result<Value> {
    let row = match get_term(ctx, term, b"")? {
        Lookup::Error(code, message) => return Ok(wp_error(code, message)),
        Lookup::None => return Ok(text(b"")),
        Lookup::Term(row) => row,
    };
    let description = field(&row, "description");
    let term_id = int_field(&row, "term_id");
    let taxonomy = field(&row, "taxonomy");
    // sanitize_term_field( 'description', ..., 'display' ): the
    // default-filters.php term_description callbacks, then the hooks.
    let pcre = |e: wprs_php::pcre::PcreError| format!("{e:?}");
    let value = wprs_formatting::texturize::wptexturize(ctx, &description).map_err(pcre)?;
    let value = wprs_formatting::chars::convert_chars(&value).map_err(pcre)?;
    let value = wprs_formatting::autop::wpautop(&value, true).map_err(pcre)?;
    let value = wprs_formatting::autop::shortcode_unautop(ctx, &value).map_err(pcre)?;
    let taxonomy_text = Value::String(taxonomy.clone());
    let value = filter(
        ctx,
        "term_description",
        Value::String(value),
        &[Value::Int(term_id), taxonomy_text, text(b"display")],
    );
    let name = [taxonomy.as_slice(), b"_description"].concat();
    Ok(filter(
        ctx,
        &String::from_utf8_lossy(&name),
        value,
        &[Value::Int(term_id), text(b"display")],
    ))
}

/// term_description( $term ) (no queried term here).
pub(crate) fn term_description(ctx: &mut Ctx, term: &Value) -> Result<Value> {
    let description = term_description_field(ctx, term)?;
    Ok(if is_error(&description) {
        text(b"")
    } else {
        description
    })
}

/// get_the_term_list( $post_id, $taxonomy, $before, $sep, $after )
pub(crate) fn get_the_term_list(
    ctx: &mut Ctx,
    post_id: &Value,
    taxonomy: &[u8],
    before: &Value,
    sep: &Value,
    after: &Value,
) -> Result<Value> {
    let terms = get_the_terms(ctx, post_id, taxonomy)?;
    if is_error(&terms) {
        return Ok(terms);
    }
    if empty(&terms) {
        return Ok(Value::Bool(false));
    }
    let mut links = Vec::new();
    for term in objects(&terms) {
        let link = get_term_link(ctx, &term, taxonomy)?;
        if is_error(&link) {
            return Ok(link);
        }
        let link = esc_url(ctx, &link.to_string_bytes())?;
        let mut a = b"<a href=\"".to_vec();
        a.extend_from_slice(&link);
        a.extend_from_slice(b"\" rel=\"tag\">");
        a.extend_from_slice(&property(&term, "name").to_string_bytes());
        a.extend_from_slice(b"</a>");
        links.push(Value::String(a));
    }
    let name = format!("term_links-{}", String::from_utf8_lossy(taxonomy));
    let links = filter(ctx, &name, list(links), &[]);
    let joined: Vec<Vec<u8>> = objects(&links).iter().map(Value::to_string_bytes).collect();
    Ok(Value::String(
        [
            before.to_string_bytes(),
            joined.join(sep.to_string_bytes().as_slice()),
            after.to_string_bytes(),
        ]
        .concat(),
    ))
}

/// get_the_tags( $post )
pub(crate) fn get_the_tags(ctx: &mut Ctx, post: &Value) -> Result<Value> {
    let terms = get_the_terms(ctx, post, b"post_tag")?;
    Ok(filter(ctx, "get_the_tags", terms, &[]))
}

/// get_the_tag_list( $before, $sep, $after, $post_id )
pub(crate) fn get_the_tag_list(
    ctx: &mut Ctx,
    before: &Value,
    sep: &Value,
    after: &Value,
    post_id: &Value,
) -> Result<Value> {
    let list = get_the_term_list(ctx, post_id, b"post_tag", before, sep, after)?;
    Ok(filter(
        ctx,
        "the_tags",
        list,
        &[before.clone(), sep.clone(), after.clone(), post_id.clone()],
    ))
}

/// the_terms(): ( return value, echoed output ).
pub(crate) fn the_terms(
    ctx: &mut Ctx,
    post_id: &Value,
    taxonomy: &[u8],
    before: &Value,
    sep: &Value,
    after: &Value,
) -> Result<(Value, Vec<u8>)> {
    let list = get_the_term_list(ctx, post_id, taxonomy, before, sep, after)?;
    if is_error(&list) {
        return Ok((Value::Bool(false), Vec::new()));
    }
    let out = filter(
        ctx,
        "the_terms",
        list,
        &[
            Value::String(taxonomy.to_vec()),
            before.clone(),
            sep.clone(),
            after.clone(),
        ],
    );
    Ok((Value::Null, out.to_string_bytes()))
}

/// default_topic_count_scale( $count )
pub(crate) fn default_topic_count_scale(count: &Value) -> Result<i64> {
    let n = match count.to_number() {
        Value::Int(n) => n as f64 + 1.0,
        Value::Float(f) => f + 1.0,
        _ => return Err("default_topic_count_scale() of a non-number".into()),
    };
    let scaled = (n.log10() * 100.0).round();
    if !scaled.is_finite() {
        return Err("default_topic_count_scale() of a non-finite value".into());
    }
    Ok(scaled as i64)
}

/// _wp_object_name_sort_cb( $a, $b )
pub(crate) fn object_name_sort(a: &Value, b: &Value) -> i64 {
    match wprs_php::functions::strnatcmp_ex(
        &property(a, "name").to_string_bytes(),
        &property(b, "name").to_string_bytes(),
        true,
    ) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

/// _wp_object_count_sort_cb( $a, $b )
pub(crate) fn object_count_sort(a: &Value, b: &Value) -> Value {
    subtract(&property(a, "count"), &property(b, "count"))
}

/// PHP `$a - $b` on numbers.
fn subtract(a: &Value, b: &Value) -> Value {
    match (a.to_number(), b.to_number()) {
        (Value::Int(x), Value::Int(y)) => match x.checked_sub(y) {
            Some(n) => Value::Int(n),
            None => Value::Float(x as f64 - y as f64),
        },
        (x, y) => Value::Float(x.to_float() - y.to_float()),
    }
}

fn add(a: &Value, b: &Value) -> Value {
    match (a.to_number(), b.to_number()) {
        (Value::Int(x), Value::Int(y)) => match x.checked_add(y) {
            Some(n) => Value::Int(n),
            None => Value::Float(x as f64 + y as f64),
        },
        (x, y) => Value::Float(x.to_float() + y.to_float()),
    }
}

fn multiply(a: &Value, b: &Value) -> Value {
    match (a.to_number(), b.to_number()) {
        (Value::Int(x), Value::Int(y)) => match x.checked_mul(y) {
            Some(n) => Value::Int(n),
            None => Value::Float(x as f64 * y as f64),
        },
        (x, y) => Value::Float(x.to_float() * y.to_float()),
    }
}

fn divide(a: &Value, b: &Value) -> Result<Value> {
    match (a.to_number(), b.to_number()) {
        (_, Value::Int(0)) => Err("division by zero".into()),
        (Value::Int(x), Value::Int(y)) if x % y == 0 => Ok(Value::Int(x / y)),
        (x, y) => {
            let d = y.to_float();
            if d == 0.0 {
                return Err("division by zero".into());
            }
            Ok(Value::Float(x.to_float() / d))
        }
    }
}

/// PHP numeric comparison of two numbers.
fn compare(a: &Value, b: &Value) -> std::cmp::Ordering {
    match (a.to_number(), b.to_number()) {
        (Value::Int(x), Value::Int(y)) => x.cmp(&y),
        (x, y) => x
            .to_float()
            .partial_cmp(&y.to_float())
            .unwrap_or(std::cmp::Ordering::Equal),
    }
}

/// `(string)` of a number.
fn number_string(v: &Value) -> Result<Vec<u8>> {
    match v {
        Value::Float(f) => wprs_theme::php_float(*f)
            .map(String::into_bytes)
            .map_err(err),
        other => Ok(other.to_string_bytes()),
    }
}

/// _n_noop() picked by translate_nooped_plural() (English).
fn nooped(singular: &[u8], plural: &[u8], count: &Value) -> Vec<u8> {
    if count.to_int() == 1 {
        singular.to_vec()
    } else {
        plural.to_vec()
    }
}

/// wp_generate_tag_cloud( $tags, $args )
pub(crate) fn wp_generate_tag_cloud(ctx: &mut Ctx, tags: &Value, args: &Value) -> Result<Value> {
    let args = parse_args(
        args,
        &[
            ("smallest", Value::Int(8)),
            ("largest", Value::Int(22)),
            ("unit", text(b"pt")),
            ("number", Value::Int(0)),
            ("format", text(b"flat")),
            ("separator", text(b"\n")),
            ("orderby", text(b"name")),
            ("order", text(b"ASC")),
            ("topic_count_text", Value::Null),
            ("topic_count_text_callback", Value::Null),
            (
                "topic_count_scale_callback",
                text(b"default_topic_count_scale"),
            ),
            ("filter", Value::Int(1)),
            ("show_count", Value::Int(0)),
        ],
    )?;
    let array_format = arg(&args, "format") == text(b"array");
    let empty_return = if array_format {
        Value::Array(PhpArray::new())
    } else {
        text(b"")
    };
    let Value::Array(tag_array) = tags else {
        return if empty(tags) {
            Ok(empty_return)
        } else {
            Err("non-array tags".into())
        };
    };
    if tag_array.is_empty() {
        return Ok(empty_return);
    }
    // ( singular, plural ) for translate_nooped_plural().
    let plural: (Vec<u8>, Vec<u8>) = {
        let topic_count_text = arg(&args, "topic_count_text");
        let callback = arg(&args, "topic_count_text_callback");
        if topic_count_text != Value::Null {
            match &topic_count_text {
                Value::Array(a) => (
                    a.get(&key("singular"))
                        .map(Value::to_string_bytes)
                        .unwrap_or_default(),
                    a.get(&key("plural"))
                        .map(Value::to_string_bytes)
                        .unwrap_or_default(),
                ),
                _ => return Err("topic_count_text that is not a nooped plural".into()),
            }
        } else if !empty(&callback) {
            if callback == text(b"default_topic_count_text") {
                (b"%s item".to_vec(), b"%s items".to_vec())
            } else {
                return Err("topic_count_text_callback callables".into());
            }
        } else if arg(&args, "single_text") != Value::Null
            && arg(&args, "multiple_text") != Value::Null
        {
            (
                arg(&args, "single_text").to_string_bytes(),
                arg(&args, "multiple_text").to_string_bytes(),
            )
        } else {
            (b"%s item".to_vec(), b"%s items".to_vec())
        }
    };
    if arg(&args, "topic_count_scale_callback") != text(b"default_topic_count_scale") {
        return Err("topic_count_scale_callback callables".into());
    }
    let original = Value::Array(tag_array.clone());
    let sorted = filter(
        ctx,
        "tag_cloud_sort",
        original.clone(),
        &[Value::Array(args.clone())],
    );
    if empty(&sorted) {
        return Ok(empty_return);
    }
    let order = arg(&args, "order");
    let mut tags: Vec<(Key, Value)> = tag_array
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    if sorted != original {
        let Value::Array(sorted_array) = &sorted else {
            return Err("a tag_cloud_sort result that is not an array".into());
        };
        tags = sorted_array
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
    } else {
        if order == text(b"RAND") {
            return Err("order RAND".into());
        }
        if arg(&args, "orderby") == text(b"name") {
            tags.sort_by(|a, b| object_name_sort(&a.1, &b.1).cmp(&0));
        } else {
            let mut failure = None;
            tags.sort_by(|a, b| {
                let d = subtract(&property(&a.1, "count"), &property(&b.1, "count"));
                // usort casts the callback's result with php_get_long().
                match d {
                    Value::Int(n) => n.cmp(&0),
                    Value::Float(f) => {
                        if f.is_nan() {
                            failure = Some("NaN sort result".to_string());
                        }
                        (f as i64).cmp(&0)
                    }
                    _ => std::cmp::Ordering::Equal,
                }
            });
            if let Some(e) = failure {
                return Err(e);
            }
        }
        if order == text(b"DESC") {
            tags.reverse();
        }
    }
    let number = arg(&args, "number");
    if compare(&number, &Value::Int(0)) == std::cmp::Ordering::Greater {
        let n = number.to_int().max(0) as usize;
        tags.truncate(n);
        // array_slice() renumbers integer keys.
        let mut next = 0i64;
        for (k, _) in tags.iter_mut() {
            if let Key::Int(_) = k {
                *k = Key::Int(next);
                next += 1;
            }
        }
    }
    let mut counts: Vec<Value> = Vec::new();
    let mut real_counts: Vec<Value> = Vec::new();
    for (_, tag) in &tags {
        let count = property(tag, "count");
        counts.push(Value::Int(default_topic_count_scale(&count)?));
        real_counts.push(count);
    }
    let min = counts
        .iter()
        .min_by(|a, b| compare(a, b))
        .cloned()
        .unwrap_or(Value::Int(0));
    let max = counts
        .iter()
        .max_by(|a, b| compare(a, b))
        .cloned()
        .unwrap_or(Value::Int(0));
    let mut spread = subtract(&max, &min);
    if compare(&spread, &Value::Int(0)) != std::cmp::Ordering::Greater {
        spread = Value::Int(1);
    }
    let smallest = arg(&args, "smallest");
    let mut font_spread = subtract(&arg(&args, "largest"), &smallest);
    if compare(&font_spread, &Value::Int(0)) == std::cmp::Ordering::Less {
        font_spread = Value::Int(1);
    }
    let font_step = divide(&font_spread, &spread)?;
    let show_count = arg(&args, "show_count").to_bool();
    let aria_label = show_count || font_spread != Value::Int(0);
    let unit = arg(&args, "unit").to_string_bytes();
    let mut tags_data: Vec<Value> = Vec::new();
    for ((tag_key, tag), (count, real_count)) in
        tags.iter().zip(counts.iter().zip(real_counts.iter()))
    {
        let tag_id = match property(tag, "id") {
            Value::Null => match tag_key {
                Key::Int(n) => Value::Int(*n),
                Key::String(s) => Value::String(s.clone()),
            },
            other => other,
        };
        let template = nooped(&plural.0, &plural.1, real_count);
        let formatted_number =
            wprs_formatting::numbers::number_format_i18n(ctx, real_count, &Value::Int(0));
        let formatted_count =
            wprs_php::sprintf::vsprintf(&template, &[formatted_number]).map_err(err)?;
        let link = property(tag, "link");
        let role: &[u8] = if link != text(b"#") {
            b""
        } else {
            b" role=\"button\""
        };
        let name = property(tag, "name");
        let font_size = add(&smallest, &multiply(&subtract(count, &min), &font_step));
        let aria = if aria_label {
            let a = esc_attr(ctx, &name.to_string_bytes())?;
            let b = esc_attr(ctx, &formatted_count)?;
            [b" aria-label=\"".as_slice(), &a, b" (", &b, b")\""].concat()
        } else {
            Vec::new()
        };
        let show = if show_count {
            [
                b"<span class=\"tag-link-count\"> (".as_slice(),
                &number_string(real_count)?,
                b")</span>",
            ]
            .concat()
        } else {
            Vec::new()
        };
        let class = [
            b"tag-cloud-link tag-link-".as_slice(),
            &number_string(&tag_id)?,
        ]
        .concat();
        let mut entry = PhpArray::new();
        for (field, value) in [
            ("id", tag_id),
            ("url", link),
            ("role", Value::String(role.to_vec())),
            ("name", name),
            ("formatted_count", Value::String(formatted_count)),
            ("slug", property(tag, "slug")),
            ("real_count", real_count.clone()),
            ("class", Value::String(class)),
            ("font_size", font_size),
            ("aria_label", Value::String(aria)),
            ("show_count", Value::String(show)),
        ] {
            entry.insert(key(field), value);
        }
        tags_data.push(Value::Array(entry));
    }
    let tags_data = filter(ctx, "wp_generate_tag_cloud_data", list(tags_data), &[]);
    let Value::Array(tags_data) = tags_data else {
        return Err("a wp_generate_tag_cloud_data result that is not an array".into());
    };
    let mut links: Vec<Vec<u8>> = Vec::new();
    for (position, tag_data) in tags_data.iter() {
        let Value::Array(tag_data) = tag_data else {
            return Err("tag cloud data that is not an array".into());
        };
        let Key::Int(position) = position else {
            return Err("a non-integer tag cloud data key".into());
        };
        let text_of = |name: &str| arg(tag_data, name).to_string_bytes();
        let class = [
            text_of("class"),
            b" tag-link-position-".to_vec(),
            (position + 1).to_string().into_bytes(),
        ]
        .concat();
        let size: Vec<u8> = number_string(&arg(tag_data, "font_size"))?
            .into_iter()
            .map(|b| if b == b',' { b'.' } else { b })
            .chain(unit.iter().copied())
            .collect();
        let url = esc_url(ctx, &text_of("url"))?;
        let class = esc_attr(ctx, &class)?;
        let size = esc_attr(ctx, &size)?;
        let name = wprs_theme::classic::general::esc_html(ctx, &text_of("name")).map_err(err)?;
        links.push(
            [
                b"<a href=\"".as_slice(),
                &url,
                b"\"",
                &text_of("role"),
                b" class=\"",
                &class,
                b"\" style=\"font-size: ",
                &size,
                b";\"",
                &text_of("aria_label"),
                b">",
                &name,
                &text_of("show_count"),
                b"</a>",
            ]
            .concat(),
        );
    }
    let result = match arg(&args, "format").to_string_bytes().as_slice() {
        b"array" => list(links.into_iter().map(Value::String).collect()),
        b"list" => {
            let mut out = b"<ul class='wp-tag-cloud' role='list'>\n\t<li>".to_vec();
            out.extend_from_slice(&links.join(&b"</li>\n\t<li>"[..]));
            out.extend_from_slice(b"</li>\n</ul>\n");
            Value::String(out)
        }
        _ => Value::String(links.join(arg(&args, "separator").to_string_bytes().as_slice())),
    };
    if arg(&args, "filter").to_bool() {
        let mut final_tags = PhpArray::new();
        for (tag_key, tag) in &tags {
            final_tags.insert(tag_key.clone(), tag.clone());
        }
        return Ok(filter(
            ctx,
            "wp_generate_tag_cloud",
            result,
            &[Value::Array(final_tags), Value::Array(args.clone())],
        ));
    }
    Ok(result)
}

/// Walker_Category
#[derive(Default)]
pub(crate) struct WalkerCategory {
    has_children: bool,
}

fn style_is_list(args: &[Value]) -> bool {
    walker::options(args).get(&key("style")) == Some(&text(b"list"))
}

impl Walker for WalkerCategory {
    fn id_field(&self) -> &str {
        "term_id"
    }
    fn parent_field(&self) -> &str {
        "parent"
    }
    fn set_has_children(&mut self, has_children: bool) {
        self.has_children = has_children;
    }
    fn start_lvl(
        &mut self,
        _ctx: &mut Ctx,
        output: &mut Vec<u8>,
        depth: i64,
        args: &[Value],
    ) -> walker::Result<()> {
        if !style_is_list(args) {
            return Ok(());
        }
        output.extend(std::iter::repeat_n(b'\t', depth.max(0) as usize));
        output.extend_from_slice(b"<ul class='children'>\n");
        Ok(())
    }
    fn end_lvl(
        &mut self,
        _ctx: &mut Ctx,
        output: &mut Vec<u8>,
        depth: i64,
        args: &[Value],
    ) -> walker::Result<()> {
        if !style_is_list(args) {
            return Ok(());
        }
        output.extend(std::iter::repeat_n(b'\t', depth.max(0) as usize));
        output.extend_from_slice(b"</ul>\n");
        Ok(())
    }
    fn start_el(
        &mut self,
        ctx: &mut Ctx,
        output: &mut Vec<u8>,
        category: &Value,
        depth: i64,
        args: &[Value],
    ) -> walker::Result<()> {
        let options = walker::options(args);
        let opt = |name: &str| options.get(&key(name)).cloned().unwrap_or(Value::Null);
        let escaped = esc_attr(ctx, &property(category, "name").to_string_bytes())?;
        let cat_name = list_cats(ctx, escaped, category)?;
        if cat_name == text(b"") {
            return Ok(());
        }
        let cat_name = cat_name.to_string_bytes();
        let mut atts: Vec<(Vec<u8>, Value)> = Vec::new();
        atts.push((b"href".to_vec(), get_term_link(ctx, category, b"")?));
        let description = property(category, "description");
        if opt("use_desc_for_title").to_bool() && !empty(&description) {
            let described = filter(
                ctx,
                "category_description",
                description,
                std::slice::from_ref(category),
            );
            atts.push((
                b"title".to_vec(),
                Value::String(wprs_php::tags::strip_tags(&described.to_string_bytes())),
            ));
        }
        let mut atts_arr = PhpArray::new();
        for (name, value) in atts {
            atts_arr.insert(Key::from_bytes(name), value);
        }
        let filtered_atts = filter(
            ctx,
            "category_list_link_attributes",
            Value::Array(atts_arr),
            &[
                category.clone(),
                Value::Int(depth),
                Value::Array(options.clone()),
                Value::Int(0),
            ],
        );
        let atts_iter: Vec<(Vec<u8>, Value)> = match filtered_atts {
            Value::Array(a) => a
                .iter()
                .map(|(k, v)| {
                    let name = match k {
                        Key::String(b) => b.clone(),
                        Key::Int(n) => n.to_string().into_bytes(),
                    };
                    (name, v.clone())
                })
                .collect(),
            _ => Vec::new(),
        };
        let mut attributes = Vec::new();
        for (name, value) in &atts_iter {
            let scalar = matches!(
                value,
                Value::String(_) | Value::Int(_) | Value::Float(_) | Value::Bool(_)
            );
            if scalar && *value != text(b"") && *value != Value::Bool(false) {
                let v = if name == b"href" {
                    esc_url(ctx, &value.to_string_bytes())?
                } else {
                    esc_attr(ctx, &value.to_string_bytes())?
                };
                attributes.push(b' ');
                attributes.extend_from_slice(name);
                attributes.extend_from_slice(b"=\"");
                attributes.extend_from_slice(&v);
                attributes.push(b'"');
            }
        }
        let mut link = [b"<a".as_slice(), &attributes, b">", &cat_name, b"</a>"].concat();
        if !empty(&opt("feed_image")) || !empty(&opt("feed")) {
            return Err("Walker_Category feed links".into());
        }
        if !empty(&opt("show_count")) {
            let count = wprs_formatting::numbers::number_format_i18n(
                ctx,
                &property(category, "count"),
                &Value::Int(0),
            );
            link.extend_from_slice(b" (");
            link.extend_from_slice(&count.to_string_bytes());
            link.push(b')');
        }
        if opt("style") == text(b"list") {
            output.extend_from_slice(b"\t<li");
            let term_id = property(category, "term_id");
            let mut classes: Vec<Value> = vec![
                text(b"cat-item"),
                Value::String([b"cat-item-".as_slice(), &term_id.to_string_bytes()].concat()),
            ];
            let current = opt("current_category");
            if !empty(&current) {
                let taxonomy = property(category, "taxonomy").to_string_bytes();
                for current_term in current_terms(ctx, &taxonomy, &current)? {
                    let current_id = Value::Int(int_field(&current_term, "term_id"));
                    let current_parent = Value::Int(int_field(&current_term, "parent"));
                    if term_id == current_id {
                        classes.push(text(b"current-cat"));
                        link = replace_all(&link, b"<a", b"<a aria-current=\"page\"");
                    } else if term_id == current_parent {
                        classes.push(text(b"current-cat-parent"));
                    }
                    let mut walking = current_term.clone();
                    while int_field(&walking, "parent") != 0 {
                        if term_id == Value::Int(int_field(&walking, "parent")) {
                            classes.push(text(b"current-cat-ancestor"));
                            break;
                        }
                        match get_term(ctx, &Value::Int(int_field(&walking, "parent")), &taxonomy)?
                        {
                            Lookup::Term(row) => walking = row,
                            _ => return Err("missing ancestor of the current category".into()),
                        }
                    }
                }
            }
            let mut cls_arr = PhpArray::new();
            for (i, c) in classes.into_iter().enumerate() {
                cls_arr.insert(Key::Int(i as i64), c);
            }
            let filtered_cls = filter(
                ctx,
                "category_css_class",
                Value::Array(cls_arr),
                &[
                    category.clone(),
                    Value::Int(depth),
                    Value::Array(options.clone()),
                ],
            );
            let joined: Vec<Vec<u8>> = match filtered_cls {
                Value::Array(a) => a.iter().map(|(_, v)| v.to_string_bytes()).collect(),
                _ => Vec::new(),
            };
            let joined = joined.join(&b' ');
            if !joined.is_empty() && joined != b"0" {
                output.extend_from_slice(b" class=\"");
                output.extend_from_slice(&esc_attr(ctx, &joined)?);
                output.push(b'"');
            }
            output.push(b'>');
            output.extend_from_slice(&link);
            output.push(b'\n');
        } else if let Some(separator) = options
            .get(&key("separator"))
            .filter(|v| **v != Value::Null)
        {
            output.push(b'\t');
            output.extend_from_slice(&link);
            output.extend_from_slice(&separator.to_string_bytes());
            output.push(b'\n');
        } else {
            output.push(b'\t');
            output.extend_from_slice(&link);
            output.extend_from_slice(b"<br />\n");
        }
        let _ = depth;
        Ok(())
    }
    fn end_el(
        &mut self,
        _ctx: &mut Ctx,
        output: &mut Vec<u8>,
        _element: &Value,
        _depth: i64,
        args: &[Value],
    ) -> walker::Result<()> {
        if style_is_list(args) {
            output.extend_from_slice(b"</li>\n");
        }
        Ok(())
    }
}

fn replace_all(haystack: &[u8], needle: &[u8], with: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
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

/// get_terms( taxonomy, include => $current, hide_empty => false ): the
/// included terms of the taxonomy, by name.
fn current_terms(ctx: &mut Ctx, taxonomy: &[u8], include: &Value) -> Result<Vec<Row>> {
    refuse_hooked(
        ctx,
        &[
            "get_terms_defaults",
            "get_terms_args",
            "pre_get_terms",
            "terms_clauses",
            "terms_pre_query",
            "get_terms",
            "get_terms_orderby",
            "list_terms_exclusions",
            "get_terms_fields",
        ],
    )?;
    if !taxonomy_exists(taxonomy) {
        return Err("current_category in an unregistered taxonomy".into());
    }
    // wp_parse_id_list()
    let raw: Vec<Value> = match include {
        Value::Array(a) => a.iter().map(|(_, v)| v.clone()).collect(),
        other => other
            .to_string_bytes()
            .split(|b| b" ,".contains(b) || b.is_ascii_whitespace())
            .filter(|s| !s.is_empty())
            .map(|s| Value::String(s.to_vec()))
            .collect(),
    };
    let mut ids: Vec<i64> = Vec::new();
    for v in raw {
        let id = v.to_int().abs();
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let list = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    let prefix = wprs_query::QueryContext::table_prefix(ctx);
    let taxonomy = String::from_utf8_lossy(taxonomy).into_owned();
    wprs_query::QueryContext::query_rows(
        ctx,
        &format!(
            "SELECT t.*, tt.* FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE tt.taxonomy IN ('{taxonomy}') AND t.term_id IN ( {list} ) ORDER BY t.name ASC"
        ),
    )
    .map_err(err)
}

/// Walker_CategoryDropdown
#[derive(Default)]
pub(crate) struct WalkerCategoryDropdown {
    has_children: bool,
}

impl Walker for WalkerCategoryDropdown {
    fn id_field(&self) -> &str {
        "term_id"
    }
    fn parent_field(&self) -> &str {
        "parent"
    }
    fn set_has_children(&mut self, has_children: bool) {
        self.has_children = has_children;
    }
    fn start_el(
        &mut self,
        ctx: &mut Ctx,
        output: &mut Vec<u8>,
        category: &Value,
        depth: i64,
        args: &[Value],
    ) -> walker::Result<()> {
        let options = walker::options(args);
        let opt = |name: &str| options.get(&key(name)).cloned().unwrap_or(Value::Null);
        let pad = b"&nbsp;".repeat((depth * 3).max(0) as usize);
        let cat_name = list_cats(ctx, property(category, "name").to_string_bytes(), category)?;
        let value_field = match opt("value_field") {
            Value::Null => "term_id".to_string(),
            v => {
                let name = String::from_utf8_lossy(&v.to_string_bytes()).into_owned();
                if property(category, &name) != Value::Null {
                    name
                } else {
                    "term_id".to_string()
                }
            }
        };
        let value = property(category, &value_field);
        output.extend_from_slice(format!("\t<option class=\"level-{depth}\" value=\"").as_bytes());
        output.extend_from_slice(&esc_attr(ctx, &value.to_string_bytes())?);
        output.push(b'"');
        if value.to_string_bytes() == opt("selected").to_string_bytes() {
            output.extend_from_slice(b" selected=\"selected\"");
        }
        output.push(b'>');
        output.extend_from_slice(&pad);
        output.extend_from_slice(&cat_name.to_string_bytes());
        if opt("show_count").to_bool() {
            let count = wprs_formatting::numbers::number_format_i18n(
                ctx,
                &property(category, "count"),
                &Value::Int(0),
            );
            output.extend_from_slice(b"&nbsp;&nbsp;(");
            output.extend_from_slice(&count.to_string_bytes());
            output.push(b')');
        }
        output.extend_from_slice(b"</option>\n");
        Ok(())
    }
}

/// walk_category_tree( $categories, $depth, $args, ... )
pub(crate) fn walk_category_tree(ctx: &mut Ctx, args: &[Value]) -> Result<Vec<u8>> {
    if let Some(Value::Array(options)) = args.get(2)
        && options.get(&key("walker")).is_some_and(|w| !empty(w))
    {
        return Err("walker objects".into());
    }
    let elements = args.first().map(objects).unwrap_or_default();
    let depth = args.get(1).map_or(0, Value::to_int);
    walker::walk(
        &mut WalkerCategory::default(),
        ctx,
        &elements,
        depth,
        args.get(2..).unwrap_or(&[]),
    )
}

/// walk_category_dropdown_tree( $categories, $depth, $args, ... )
pub(crate) fn walk_category_dropdown_tree(ctx: &mut Ctx, args: &[Value]) -> Result<Vec<u8>> {
    if let Some(Value::Array(options)) = args.get(2)
        && options.get(&key("walker")).is_some_and(|w| !empty(w))
    {
        return Err("walker objects".into());
    }
    let elements = args.first().map(objects).unwrap_or_default();
    let depth = args.get(1).map_or(0, Value::to_int);
    walker::walk(
        &mut WalkerCategoryDropdown::default(),
        ctx,
        &elements,
        depth,
        args.get(2..).unwrap_or(&[]),
    )
}

/// `the_tags( $before = null, $sep = ', ', $after = '' )` (returns echoed output).
pub(crate) fn the_tags(
    ctx: &mut Ctx,
    post_id: &Value,
    before: &Value,
    sep: &Value,
    after: &Value,
) -> Result<Vec<u8>> {
    let before = if matches!(before, Value::Null) {
        text(b"Tags: ")
    } else {
        before.clone()
    };
    let list = get_the_tag_list(ctx, &before, sep, after, post_id)?;
    if is_error(&list) {
        return Ok(Vec::new());
    }
    Ok(list.to_string_bytes())
}

/// `wp_tag_cloud( $args = '' )` -> `(return_value, echoed_output)`.
pub(crate) fn wp_tag_cloud(
    ctx: &mut Ctx,
    reg: &wprs_model::taxonomy_api::TaxonomyRegistry,
    args: &Value,
) -> Result<(Value, Vec<u8>)> {
    let parsed = parse_args(
        args,
        &[
            ("smallest", Value::Int(8)),
            ("largest", Value::Int(22)),
            ("unit", text(b"pt")),
            ("number", Value::Int(45)),
            ("format", text(b"flat")),
            ("separator", text(b"\n")),
            ("orderby", text(b"name")),
            ("order", text(b"ASC")),
            ("exclude", text(b"")),
            ("include", text(b"")),
            ("link", text(b"view")),
            ("taxonomy", text(b"post_tag")),
            ("post_type", text(b"")),
            ("echo", Value::Bool(true)),
            ("show_count", Value::Int(0)),
        ],
    )?;

    let mut qargs = parsed.clone();
    qargs.insert(key("orderby"), text(b"count"));
    qargs.insert(key("order"), text(b"DESC"));
    let tags =
        wprs_query::taxonomy_functions::get_terms(ctx, reg, &Value::Array(qargs), &Value::Null)
            .map_err(err)?;
    if is_error(&tags) {
        return Ok((Value::Null, Vec::new()));
    }
    let Value::Array(tag_arr) = tags else {
        return Ok((Value::Null, Vec::new()));
    };
    if tag_arr.is_empty() {
        return Ok((Value::Null, Vec::new()));
    }
    let mut enriched = PhpArray::new();
    for (k, tag) in tag_arr.iter() {
        let mut obj = tag.clone();
        if let Value::Object { properties, .. } = &mut obj {
            let tid = properties.get(&key("term_id")).map_or(0, Value::to_int);
            let tax = properties
                .get(&key("taxonomy"))
                .map(Value::to_string_bytes)
                .unwrap_or_default();
            let link = get_term_link(ctx, &Value::Int(tid), &tax)?;
            if is_error(&link) {
                return Ok((Value::Null, Vec::new()));
            }
            properties.insert(key("link"), link);
            properties.insert(key("id"), Value::Int(tid));
        }
        enriched.insert(k.clone(), obj);
    }
    let parsed_val = Value::Array(parsed.clone());
    let cloud = wp_generate_tag_cloud(ctx, &Value::Array(enriched), &parsed_val)?;
    let ret = filter(ctx, "wp_tag_cloud", cloud, &[parsed_val]);
    let format = parsed
        .get(&key("format"))
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let echo = parsed.get(&key("echo")).is_some_and(Value::to_bool);
    if format == b"array" || !echo {
        Ok((ret, Vec::new()))
    } else {
        Ok((Value::Null, ret.to_string_bytes()))
    }
}

/// `wp_list_categories( $args = '' )` -> `(return_value, echoed_output)`.
pub(crate) fn wp_list_categories(
    ctx: &mut Ctx,
    reg: &wprs_model::taxonomy_api::TaxonomyRegistry,
    args: &Value,
) -> Result<(Value, Vec<u8>)> {
    let mut parsed = parse_args(
        args,
        &[
            ("child_of", Value::Int(0)),
            ("current_category", Value::Int(0)),
            ("depth", Value::Int(0)),
            ("echo", Value::Int(1)),
            ("exclude", text(b"")),
            ("exclude_tree", text(b"")),
            ("feed", text(b"")),
            ("feed_image", text(b"")),
            ("feed_type", text(b"")),
            ("hide_empty", Value::Int(1)),
            ("hide_title_if_empty", Value::Bool(false)),
            ("hierarchical", Value::Bool(true)),
            ("order", text(b"ASC")),
            ("orderby", text(b"name")),
            ("separator", text(b"<br />")),
            ("show_count", Value::Int(0)),
            ("show_option_all", text(b"")),
            ("show_option_none", text(b"No categories")),
            ("style", text(b"list")),
            ("taxonomy", text(b"category")),
            ("title_li", text(b"Categories")),
            ("use_desc_for_title", Value::Int(0)),
        ],
    )?;

    let show_count = parsed.get(&key("show_count")).is_some_and(Value::to_bool);
    let hierarchical = parsed.get(&key("hierarchical")).is_some_and(Value::to_bool);
    if parsed.get(&key("pad_counts")).is_none() && show_count && hierarchical {
        parsed.insert(key("pad_counts"), Value::Bool(true));
    }
    if hierarchical {
        let mut excl = PhpArray::new();
        let mut idx = 0i64;
        for fld in ["exclude_tree", "exclude"] {
            if let Some(v) = parsed.get(&key(fld))
                && v.to_bool()
            {
                for part in v
                    .to_string_bytes()
                    .split(|b| matches!(b, b',' | b' ' | b'\t' | b'\n' | b'\r'))
                {
                    if !part.is_empty() {
                        let id = Value::String(part.to_vec()).to_int().abs();
                        excl.insert(Key::Int(idx), Value::Int(id));
                        idx += 1;
                    }
                }
            }
        }
        parsed.insert(key("exclude_tree"), Value::Array(excl));
        parsed.insert(key("exclude"), text(b""));
    }
    let taxonomy = parsed
        .get(&key("taxonomy"))
        .map(Value::to_string_bytes)
        .unwrap_or_else(|| b"category".to_vec());
    if parsed.get(&key("class")).is_none() {
        let cls = if taxonomy == b"category" {
            b"categories".to_vec()
        } else {
            taxonomy.clone()
        };
        parsed.insert(key("class"), Value::String(cls));
    }
    if reg.get(&taxonomy).is_none() {
        return Ok((Value::Bool(false), Vec::new()));
    }
    let categories = wprs_query::taxonomy_functions::get_terms(
        ctx,
        reg,
        &Value::Array(parsed.clone()),
        &Value::Null,
    )
    .map_err(err)?;
    let cat_empty = match &categories {
        Value::Array(a) => a.is_empty(),
        _ => true,
    };
    let style = parsed
        .get(&key("style"))
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let title_li = parsed
        .get(&key("title_li"))
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let hide_title = parsed
        .get(&key("hide_title_if_empty"))
        .is_some_and(Value::to_bool);
    let show_none = parsed
        .get(&key("show_option_none"))
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let mut output = Vec::new();
    let wrap_title =
        !empty(&Value::String(title_li.clone())) && style == b"list" && (!cat_empty || !hide_title);
    if wrap_title {
        let cls = parsed
            .get(&key("class"))
            .map(Value::to_string_bytes)
            .unwrap_or_default();
        let esc_cls = esc_attr(ctx, &cls)?;
        output.extend_from_slice(b"<li class=\"");
        output.extend_from_slice(&esc_cls);
        output.extend_from_slice(b"\">");
        output.extend_from_slice(&title_li);
        output.extend_from_slice(b"<ul>");
    }
    if cat_empty {
        if !empty(&Value::String(show_none.clone())) {
            if style == b"list" {
                output.extend_from_slice(b"<li class=\"cat-item-none\">");
                output.extend_from_slice(&show_none);
                output.extend_from_slice(b"</li>");
            } else {
                output.extend_from_slice(&show_none);
            }
        }
    } else {
        let depth = if hierarchical {
            parsed.get(&key("depth")).map_or(0, Value::to_int)
        } else {
            -1
        };
        let walked = walk_category_tree(
            ctx,
            &[categories, Value::Int(depth), Value::Array(parsed.clone())],
        )?;
        output.extend_from_slice(&walked);
    }
    if wrap_title {
        output.extend_from_slice(b"</ul></li>");
    }
    let html = filter(
        ctx,
        "wp_list_categories",
        Value::String(output),
        std::slice::from_ref(args),
    );
    if parsed.get(&key("echo")).is_some_and(Value::to_bool) {
        Ok((Value::Null, html.to_string_bytes()))
    } else {
        Ok((html, Vec::new()))
    }
}

/// `wp_dropdown_categories( $args = '' )` -> `(return_value, echoed_output)`.
pub(crate) fn wp_dropdown_categories(
    ctx: &mut Ctx,
    reg: &wprs_model::taxonomy_api::TaxonomyRegistry,
    args: &Value,
) -> Result<(Value, Vec<u8>)> {
    let mut parsed = parse_args(
        args,
        &[
            ("show_option_all", text(b"")),
            ("show_option_none", text(b"")),
            ("orderby", text(b"id")),
            ("order", text(b"ASC")),
            ("show_count", Value::Int(0)),
            ("hide_empty", Value::Int(1)),
            ("child_of", Value::Int(0)),
            ("exclude", text(b"")),
            ("echo", Value::Int(1)),
            ("selected", Value::Int(0)),
            ("hierarchical", Value::Int(0)),
            ("name", text(b"cat")),
            ("id", text(b"")),
            ("class", text(b"postform")),
            ("depth", Value::Int(0)),
            ("tab_index", Value::Int(0)),
            ("taxonomy", text(b"category")),
            ("hide_if_empty", Value::Bool(false)),
            ("option_none_value", Value::Int(-1)),
            ("value_field", text(b"term_id")),
            ("required", Value::Bool(false)),
            ("aria_describedby", text(b"")),
        ],
    )?;

    let show_count = parsed.get(&key("show_count")).is_some_and(Value::to_bool);
    let hierarchical = parsed.get(&key("hierarchical")).is_some_and(Value::to_bool);
    if parsed.get(&key("pad_counts")).is_none() && show_count && hierarchical {
        parsed.insert(key("pad_counts"), Value::Bool(true));
    }
    let mut qargs = parsed.clone();
    qargs.remove(&key("name"));
    let categories =
        wprs_query::taxonomy_functions::get_terms(ctx, reg, &Value::Array(qargs), &Value::Null)
            .map_err(err)?;
    let cat_empty = match &categories {
        Value::Array(a) => a.is_empty(),
        _ => true,
    };
    let name = esc_attr(
        ctx,
        &parsed
            .get(&key("name"))
            .map(Value::to_string_bytes)
            .unwrap_or_default(),
    )?;
    let class = esc_attr(
        ctx,
        &parsed
            .get(&key("class"))
            .map(Value::to_string_bytes)
            .unwrap_or_default(),
    )?;
    let raw_id = parsed
        .get(&key("id"))
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let id = if !empty(&Value::String(raw_id.clone())) {
        esc_attr(ctx, &raw_id)?
    } else {
        name.clone()
    };
    let required = if parsed.get(&key("required")).is_some_and(Value::to_bool) {
        b"required".as_slice()
    } else {
        b""
    };
    let tab_index = parsed.get(&key("tab_index")).map_or(0, Value::to_int);
    let tab_attr = if tab_index > 0 {
        format!(" tabindex=\"{tab_index}\"").into_bytes()
    } else {
        Vec::new()
    };
    let aria_raw = parsed
        .get(&key("aria_describedby"))
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let aria_attr = if !empty(&Value::String(aria_raw.clone())) {
        let mut a = b" aria-describedby=\"".to_vec();
        a.extend_from_slice(&esc_attr(ctx, &aria_raw)?);
        a.push(b'"');
        a
    } else {
        Vec::new()
    };
    let hide_if_empty = parsed
        .get(&key("hide_if_empty"))
        .is_some_and(Value::to_bool);
    let opt_none_val = parsed
        .get(&key("option_none_value"))
        .cloned()
        .unwrap_or(Value::Int(-1));
    let mut output = Vec::new();
    if !hide_if_empty || !cat_empty {
        output.extend_from_slice(b"<select ");
        output.extend_from_slice(required);
        output.extend_from_slice(b" name='");
        output.extend_from_slice(&name);
        output.extend_from_slice(b"' id='");
        output.extend_from_slice(&id);
        output.extend_from_slice(b"' class='");
        output.extend_from_slice(&class);
        output.push(b'\'');
        output.extend_from_slice(&tab_attr);
        output.extend_from_slice(&aria_attr);
        output.extend_from_slice(b">\n");
    }
    let show_none = parsed
        .get(&key("show_option_none"))
        .cloned()
        .unwrap_or(text(b""));
    let show_all = parsed
        .get(&key("show_option_all"))
        .cloned()
        .unwrap_or(text(b""));
    let selected_val = parsed
        .get(&key("selected"))
        .cloned()
        .unwrap_or(Value::Int(0));
    if cat_empty && !hide_if_empty && !empty(&show_none) {
        let label = filter(ctx, "list_cats", show_none.clone(), &[Value::Null]).to_string_bytes();
        let esc_v = esc_attr(ctx, &opt_none_val.to_string_bytes())?;
        output.extend_from_slice(b"\t<option value='");
        output.extend_from_slice(&esc_v);
        output.extend_from_slice(b"' selected='selected'>");
        output.extend_from_slice(&label);
        output.extend_from_slice(b"</option>\n");
    }
    if !cat_empty {
        if !empty(&show_all) {
            let label = filter(ctx, "list_cats", show_all, &[Value::Null]).to_string_bytes();
            let sel = if selected_val.to_string_bytes() == b"0" {
                b" selected='selected'".as_slice()
            } else {
                b""
            };
            output.extend_from_slice(b"\t<option value='0'");
            output.extend_from_slice(sel);
            output.push(b'>');
            output.extend_from_slice(&label);
            output.extend_from_slice(b"</option>\n");
        }
        if !empty(&show_none) {
            let label = filter(ctx, "list_cats", show_none, &[Value::Null]).to_string_bytes();
            let esc_v = esc_attr(ctx, &opt_none_val.to_string_bytes())?;
            let sel = if opt_none_val.to_string_bytes() == selected_val.to_string_bytes() {
                b" selected='selected'".as_slice()
            } else {
                b""
            };
            output.extend_from_slice(b"\t<option value='");
            output.extend_from_slice(&esc_v);
            output.push(b'\'');
            output.extend_from_slice(sel);
            output.push(b'>');
            output.extend_from_slice(&label);
            output.extend_from_slice(b"</option>\n");
        }
        let depth = if hierarchical {
            parsed.get(&key("depth")).map_or(0, Value::to_int)
        } else {
            -1
        };
        let walked = walk_category_dropdown_tree(
            ctx,
            &[categories, Value::Int(depth), Value::Array(parsed.clone())],
        )?;
        output.extend_from_slice(&walked);
    }
    if !hide_if_empty || !cat_empty {
        output.extend_from_slice(b"</select>\n");
    }
    let out = filter(
        ctx,
        "wp_dropdown_cats",
        Value::String(output),
        &[Value::Array(parsed.clone())],
    );
    let echoed = if parsed.get(&key("echo")).is_some_and(Value::to_bool) {
        out.to_string_bytes()
    } else {
        Vec::new()
    };
    Ok((out, echoed))
}
