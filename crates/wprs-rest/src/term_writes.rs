//! class-wp-rest-terms-controller.php create_item/update_item/delete_item and
//! their permission checks, with taxonomy.php wp_insert_term, wp_update_term,
//! wp_delete_term, wp_unique_term_slug and clean_term_cache's taxonomy
//! cleanup (the `{$taxonomy}_children` option), for categories and tags.
use crate::post_writes::{model_error, param};
use crate::terms::{self, Taxonomy};
use crate::{
    Matched, Outcome, RestContext, RestError, RestErrorResponse, RestResponse, assoc, list,
    require_unhooked, text, unsupported,
};
use wprs_db::Field;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::Row;

fn field(row: &Row, name: &str) -> Vec<u8> {
    row.iter()
        .find(|(column, _)| column == name)
        .and_then(|(_, value)| value.clone())
        .unwrap_or_default()
}

fn int(bytes: &[u8]) -> i64 {
    Value::String(bytes.to_vec()).to_int()
}

pub(crate) fn quoted(value: &[u8]) -> String {
    format!("'{}'", String::from_utf8_lossy(&wprs_db::esc_sql(value)))
}

fn escape_error<E: std::fmt::Debug>(error: E) -> RestError {
    RestError::Unsupported(format!("term field sanitization: {error:?}"))
}

/// The ported request fields: strings and an integer parent.
fn check_args(args: &PhpArray) -> Result<(), RestError> {
    for name in ["name", "slug", "description"] {
        match param(args, name) {
            None | Some(Value::String(_)) => {}
            Some(_) => return unsupported(format!("REST term {name} outside strings")),
        }
        if let Some(Value::String(value)) = param(args, name)
            && value.contains(&b'\\')
        {
            return unsupported("REST term fields with backslashes (slashing filters)");
        }
    }
    match param(args, "parent") {
        None | Some(Value::Int(_)) => {}
        Some(_) => return unsupported("REST term parent outside integers"),
    }
    match param(args, "meta") {
        None => {}
        Some(Value::Array(meta)) if meta.is_empty() => {}
        Some(_) => return unsupported("REST term meta writes"),
    }
    Ok(())
}

fn require_term_write_hooks<C: RestContext>(ctx: &mut C, tax: &Taxonomy) -> Result<(), RestError> {
    for hook in [
        "pre_insert_term",
        "pre_term_name",
        "pre_term_slug",
        "pre_term_description",
        "pre_term_parent",
        "pre_term_term_id",
        "pre_term_term_group",
        "pre_term_term_taxonomy_id",
        "pre_term_count",
        "pre_term_taxonomy",
        "pre_term_alias_of",
        // wp_kses_allowed_html runs inside wprs_formatting::kses::data, which
        // applies its callbacks (the default _wp_kses_allow_note_mention_span).
        "wp_insert_term_data",
        "wp_insert_term_duplicate_term_check",
        "term_id_filter",
        "create_term",
        "created_term",
        "saved_term",
        "edit_terms",
        "edited_terms",
        "edit_term",
        "edited_term",
        "edit_term_taxonomy",
        "edited_term_taxonomy",
        "edit_term_taxonomies",
        "edited_term_taxonomies",
        "wp_update_term_data",
        "wp_update_term_parent",
        "pre_delete_term",
        "delete_term",
        "delete_term_taxonomy",
        "deleted_term_taxonomy",
        "clean_term_cache",
        "clean_taxonomy_cache",
        "wp_unique_term_slug",
        "wp_unique_term_slug_is_bad_slug",
        "sanitize_title",
    ] {
        require_unhooked(ctx, hook)?;
    }
    for hook in [
        format!("pre_{}_name", tax.name),
        format!("pre_{}_slug", tax.name),
        format!("pre_{}_description", tax.name),
        format!("pre_{}_parent", tax.name),
        format!("create_{}", tax.name),
        format!("created_{}", tax.name),
        format!("saved_{}", tax.name),
        format!("edit_{}", tax.name),
        format!("edited_{}", tax.name),
        format!("delete_{}", tax.name),
        format!("rest_pre_insert_{}", tax.name),
        format!("rest_insert_{}", tax.name),
        format!("rest_after_insert_{}", tax.name),
        format!("rest_delete_{}", tax.name),
    ] {
        require_unhooked(ctx, &hook)?;
    }
    Ok(())
}

/// PHP addslashes() (wp_slash() of a string).
fn addslashes(value: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(value.len());
    for b in value {
        match b {
            b'\'' | b'"' | b'\\' => out.extend([b'\\', *b]),
            0 => out.extend(b"\\0"),
            _ => out.push(*b),
        }
    }
    out
}

/// PHP stripslashes() (wp_unslash() of a string).
fn stripslashes(value: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(value.len());
    let mut i = 0;
    while i < value.len() {
        if value[i] == b'\\' {
            i += 1;
            match value.get(i) {
                Some(b'0') => out.push(0),
                Some(&b) => out.push(b),
                None => {}
            }
        } else {
            out.push(value[i]);
        }
        i += 1;
    }
    out
}

/// The pre_term_name defaults on the slashed value wp_insert_term() and
/// wp_update_term() receive (sanitize_text_field, wp_filter_kses,
/// _wp_specialchars), then the wp_unslash() that follows: from and to
/// unslashed bytes.
fn sanitize_name<C: RestContext>(ctx: &mut C, name: &[u8]) -> Result<Vec<u8>, RestError> {
    let Value::String(name) =
        wprs_formatting::text::sanitize_text_field(ctx, Value::String(addslashes(name)))
            .map_err(escape_error)?
    else {
        return unsupported("non-string sanitize_text_field result");
    };
    // wp_filter_kses: addslashes( wp_kses( stripslashes( $data ) ) ).
    let name = wprs_formatting::kses::data(ctx, &stripslashes(&name)).map_err(escape_error)?;
    let name = wprs_formatting::escaping::specialchars(
        ctx,
        &addslashes(&name),
        &Value::Int(0),
        &Value::Bool(false),
        false,
    )
    .map_err(escape_error)?;
    Ok(stripslashes(&name))
}

/// WP_Term_Query's `name` argument: sanitize_term_field( 'name', $name,
/// 0, $taxonomy, 'db' ) on the unslashed name (the pre_term_name
/// defaults), then stripslashes().
pub(crate) fn query_name<C: RestContext>(ctx: &mut C, name: &[u8]) -> Result<Vec<u8>, RestError> {
    let Value::String(name) =
        wprs_formatting::text::sanitize_text_field(ctx, Value::String(name.to_vec()))
            .map_err(escape_error)?
    else {
        return unsupported("non-string sanitize_text_field result");
    };
    let name = wprs_formatting::kses::data(ctx, &stripslashes(&name)).map_err(escape_error)?;
    let name = wprs_formatting::escaping::specialchars(
        ctx,
        &addslashes(&name),
        &Value::Int(0),
        &Value::Bool(false),
        false,
    )
    .map_err(escape_error)?;
    Ok(stripslashes(&name))
}

/// wp_unslash() of a string.
pub(crate) fn unslash(value: &[u8]) -> Vec<u8> {
    stripslashes(value)
}

/// pre_term_description: wp_filter_kses, whose context is the current
/// filter (the anchor policy adds rel and target).
fn sanitize_description<C: RestContext>(ctx: &mut C, value: &[u8]) -> Result<Vec<u8>, RestError> {
    wprs_formatting::kses::kses_context(ctx, value, &text(b"pre_term_description"))
        .map_err(escape_error)
}

fn sanitize_slug<C: RestContext>(
    ctx: &mut C,
    slug: &[u8],
    fallback: &[u8],
) -> Result<Vec<u8>, RestError> {
    crate::post_writes::title_slug(ctx, slug, fallback)
}

/// clean_taxonomy_cache: a hierarchical taxonomy's `{$taxonomy}_children`
/// option is deleted and rebuilt by _get_term_hierarchy.
pub(crate) fn clean_taxonomy_cache<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
) -> Result<(), RestError> {
    if !tax.hierarchical {
        return Ok(());
    }
    let option = format!("{}_children", tax.name);
    wprs_options::delete(ctx, &option)?;
    let prefix = ctx.table_prefix();
    let rows = ctx.query_rows(&format!(
        "SELECT t.term_id, tt.parent FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE tt.taxonomy IN ('{}') ORDER BY t.term_id ASC",
        tax.name
    ))?;
    let mut children = PhpArray::new();
    for row in rows {
        let parent = int(&field(&row, "parent"));
        if parent <= 0 {
            continue;
        }
        let mut kids = match children.get(&Key::Int(parent)) {
            Some(Value::Array(kids)) => kids.clone(),
            _ => PhpArray::new(),
        };
        let next = kids.iter().count() as i64;
        kids.insert(Key::Int(next), Value::Int(int(&field(&row, "term_id"))));
        children.insert(Key::Int(parent), Value::Array(kids));
    }
    wprs_options::update(ctx, &option, Value::Array(children), &Value::Null)?;
    Ok(())
}

/// get_term_by( 'slug', $slug, $taxonomy ).
fn term_by_slug<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
    slug: &[u8],
) -> Result<Option<Row>, RestError> {
    let prefix = ctx.table_prefix();
    Ok(ctx
        .query_rows(&format!(
            "SELECT t.*, tt.* FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE tt.taxonomy = '{}' AND t.slug = {} LIMIT 1",
            tax.name,
            quoted(slug)
        ))?
        .into_iter()
        .next())
}

/// wp_unique_term_slug.
fn unique_term_slug<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
    slug: Vec<u8>,
    parent: i64,
    term_id: i64,
) -> Result<Vec<u8>, RestError> {
    if term_by_slug(ctx, tax, &slug)?.is_none() {
        return Ok(slug);
    }
    let prefix = ctx.table_prefix();
    // A child term in a hierarchical taxonomy: add parent slugs until the
    // slug no longer names a term.
    let mut slug = slug;
    if tax.hierarchical && parent != 0 {
        let mut suffix = Vec::new();
        let mut the_parent = parent;
        while the_parent != 0 {
            let Some(parent_term) = terms::get_term(ctx, tax, the_parent)? else {
                break;
            };
            suffix.push(b'-');
            suffix.extend(field(&parent_term, "slug"));
            let candidate = [slug.as_slice(), &suffix].concat();
            // term_exists( $slug ): any taxonomy, by slug, then by name.
            let candidate_slug = sanitize_slug(ctx, &candidate, b"")?;
            let exists = !ctx
                .query_column(&format!(
                    "SELECT term_id FROM {prefix}terms WHERE slug = {} OR name = {} LIMIT 1",
                    quoted(&candidate_slug),
                    quoted(&candidate)
                ))?
                .is_empty();
            if !exists {
                break;
            }
            let grandparent = int(&field(&parent_term, "parent"));
            if grandparent == 0 {
                break;
            }
            the_parent = grandparent;
        }
        slug.extend(suffix);
    }
    let exclude = if term_id != 0 {
        format!(" AND term_id != {term_id}")
    } else {
        String::new()
    };
    if ctx
        .query_column(&format!(
            "SELECT slug FROM {prefix}terms WHERE slug = {}{exclude}",
            quoted(&slug)
        ))?
        .is_empty()
    {
        return Ok(slug);
    }
    let mut number = 2;
    loop {
        let mut candidate = slug.clone();
        candidate.extend_from_slice(format!("-{number}").as_bytes());
        if ctx
            .query_column(&format!(
                "SELECT slug FROM {prefix}terms WHERE slug = {}",
                quoted(&candidate)
            ))?
            .is_empty()
        {
            return Ok(candidate);
        }
        number += 1;
    }
}

fn not_hierarchical() -> RestErrorResponse {
    RestErrorResponse {
        code: "rest_taxonomy_not_hierarchical",
        message: "Cannot set parent term, taxonomy is not hierarchical.",
        status: 400,
    }
}

/// The parent checks shared by create_item and update_item.
fn check_parent<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
    args: &PhpArray,
) -> Result<Result<Option<i64>, RestErrorResponse>, RestError> {
    let Some(parent) = param(args, "parent") else {
        return Ok(Ok(None));
    };
    if !tax.hierarchical {
        return Ok(Err(not_hierarchical()));
    }
    let parent = parent.to_int();
    let Some(term) = terms::get_term(ctx, tax, parent)? else {
        return Ok(Err(RestErrorResponse {
            code: "rest_term_invalid",
            message: "Parent term does not exist.",
            status: 400,
        }));
    };
    Ok(Ok(Some(int(&field(&term, "term_id")))))
}

fn written<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
    term_id: i64,
) -> Result<RestResponse, RestError> {
    let term = terms::get_term(ctx, tax, term_id)?.ok_or(RestError::Database)?;
    terms::prepare_item(ctx, tax, &term, None)
}

pub(crate) fn create_permission<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    // edit_terms for hierarchical taxonomies, assign_terms otherwise.
    let cap: &[u8] = if tax.hierarchical {
        tax.edit_terms
    } else {
        tax.assign_terms
    };
    if crate::can(ctx, cap, &[])? {
        return Ok(Ok(()));
    }
    Ok(Err(RestErrorResponse {
        code: "rest_cannot_create",
        message: "Sorry, you are not allowed to create terms in this taxonomy.",
        status: crate::auth_required_code(ctx),
    }))
}

pub(crate) fn write_permission<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
    matched: &Matched,
    delete: bool,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    let id = int(matched.param("id").unwrap_or_default());
    let Some(term) = terms::get_term(ctx, tax, id)? else {
        return Ok(Err(terms::invalid()));
    };
    let term_id = int(&field(&term, "term_id"));
    let (cap, code, message): (&[u8], _, _) = if delete {
        (
            b"delete_term",
            "rest_cannot_delete",
            "Sorry, you are not allowed to delete this term.",
        )
    } else {
        (
            b"edit_term",
            "rest_cannot_update",
            "Sorry, you are not allowed to edit this term.",
        )
    };
    if crate::can(ctx, cap, &[Value::Int(term_id)])? {
        return Ok(Ok(()));
    }
    Ok(Err(RestErrorResponse {
        code,
        message,
        status: crate::auth_required_code(ctx),
    }))
}

fn string_arg(args: &PhpArray, name: &str) -> Option<Vec<u8>> {
    match param(args, name) {
        Some(Value::String(value)) => Some(value.clone()),
        _ => None,
    }
}

/// A WP_Error without a status: rest_convert_error_to_response sends 500
/// with null data.
fn bare_error(code: &str, message: &str) -> RestResponse {
    let mut response = RestResponse::new(assoc(vec![
        ("code", text(code.as_bytes())),
        ("message", text(message.as_bytes())),
        ("data", Value::Null),
    ]));
    response.status = 500;
    response
}

/// The term_exists error with its term_id data.
fn term_exists_error(message: &str, term_id: i64) -> RestResponse {
    let mut response = RestResponse::new(assoc(vec![
        ("code", text(b"term_exists")),
        ("message", text(message.as_bytes())),
        (
            "data",
            assoc(vec![
                ("status", Value::Int(400)),
                ("term_id", Value::Int(term_id)),
            ]),
        ),
        (
            "additional_data",
            list(vec![Value::Int(term_id), Value::Int(term_id)]),
        ),
    ]));
    response.status = 400;
    response
}

/// A WP_Error a term write returns: code, message and the term_exists
/// error's term ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TermError {
    pub code: &'static str,
    pub message: String,
    pub term_id: Option<i64>,
}

fn term_error(code: &'static str, message: &str) -> TermError {
    TermError {
        code,
        message: message.into(),
        term_id: None,
    }
}

/// PHP trim()'s default character list.
fn php_trim(value: &[u8]) -> &[u8] {
    let ws = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0B);
    let start = value.iter().position(|b| !ws(b)).unwrap_or(value.len());
    let end = value.iter().rposition(|b| !ws(b)).map_or(start, |e| e + 1);
    &value[start..end]
}

/// term_exists( (int) $id ) in any taxonomy.
fn term_id_exists<C: RestContext>(ctx: &mut C, id: i64) -> Result<bool, RestError> {
    let prefix = ctx.table_prefix();
    Ok(!ctx
        .query_column(&format!(
            "SELECT term_id FROM {prefix}terms WHERE term_id = {id}"
        ))?
        .is_empty())
}

/// taxonomy.php::wp_insert_term( $name, $taxonomy, array( slug,
/// description, parent ) ) for unslashed values: the new term ID.
pub(crate) fn insert_term<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
    name: &[u8],
    slug: &[u8],
    description: &[u8],
    parent: i64,
) -> Result<Result<i64, TermError>, RestError> {
    insert_term_cleaning(ctx, tax, name, slug, description, parent, true)
}

/// wp_insert_term(), with clean_term_cache() skipped when `clean` is false
/// (under wp_suspend_cache_invalidation( true )).
fn insert_term_cleaning<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
    name: &[u8],
    slug: &[u8],
    description: &[u8],
    parent: i64,
    clean: bool,
) -> Result<Result<i64, TermError>, RestError> {
    require_term_write_hooks(ctx, tax)?;
    if php_trim(&addslashes(name)).is_empty() {
        return Ok(Err(term_error(
            "empty_term_name",
            "A name is required for this term.",
        )));
    }
    if parent > 0 && !term_id_exists(ctx, parent)? {
        return Ok(Err(term_error(
            "missing_parent",
            "Parent term does not exist.",
        )));
    }
    // sanitize_term( $args, $taxonomy, 'db' ).
    let name = sanitize_name(ctx, name)?;
    let description = sanitize_description(ctx, description)?;
    let parent = parent.max(0);
    let slug_arg = sanitize_slug(ctx, slug, b"")?;
    if name.is_empty() {
        return Ok(Err(term_error("invalid_term_name", "Invalid term name.")));
    }
    let slug_provided = !slug_arg.is_empty() && slug_arg != b"0";
    let slug = if slug_provided {
        slug_arg
    } else {
        sanitize_slug(ctx, &name, b"")?
    };
    let prefix = ctx.table_prefix();
    let matches = ctx.query_rows(&format!(
        "SELECT t.term_id, t.name, t.slug FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE tt.taxonomy IN ('{}') AND t.name IN ({}) AND tt.parent = {parent} ORDER BY t.name ASC",
        tax.name,
        quoted(&name)
    ))?;
    if let Some(name_match) = matches
        .iter()
        .find(|row| field(row, "name").eq_ignore_ascii_case(&name))
    {
        let slug_match = term_by_slug(ctx, tax, &slug)?;
        if !slug_provided || field(name_match, "slug") == slug || slug_match.is_some() {
            let match_id = int(&field(name_match, "term_id"));
            if !tax.hierarchical {
                return Ok(Err(TermError {
                    code: "term_exists",
                    message: "A term with the name provided already exists in this taxonomy."
                        .into(),
                    term_id: Some(match_id),
                }));
            }
            let siblings = ctx.query_rows(&format!(
                "SELECT t.term_id, t.name, t.slug FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE tt.taxonomy IN ('{}') AND tt.parent = {parent}",
                tax.name
            ))?;
            let existing = if (!slug_provided || field(name_match, "slug") == slug)
                && siblings.iter().any(|row| field(row, "name") == name)
            {
                Some(match_id)
            } else if let Some(slug_match) = &slug_match
                && siblings.iter().any(|row| field(row, "slug") == slug)
            {
                Some(int(&field(slug_match, "term_id")))
            } else {
                None
            };
            if let Some(existing) = existing {
                return Ok(Err(TermError {
                    code: "term_exists",
                    message: "A term with the name provided already exists with this parent."
                        .into(),
                    term_id: Some(existing),
                }));
            }
        }
    }
    let slug = unique_term_slug(ctx, tax, slug, parent, 0)?;
    let term_id = ctx
        .insert_row(
            "terms",
            &[
                ("name", Field::Text(name.clone())),
                ("slug", Field::Text(slug.clone())),
                ("term_group", Field::Int(0)),
            ],
        )
        .map_err(model_error)? as i64;
    if slug.is_empty() {
        let slug = term_id.to_string().into_bytes();
        ctx.update_rows(
            "terms",
            &[("slug", Field::Text(slug))],
            &[("term_id", Field::Int(term_id))],
        )
        .map_err(model_error)?;
    }
    ctx.insert_row(
        "term_taxonomy",
        &[
            ("term_id", Field::Int(term_id)),
            ("taxonomy", Field::text(tax.name)),
            ("description", Field::Text(description)),
            ("parent", Field::Int(parent)),
            ("count", Field::Int(0)),
        ],
    )
    .map_err(model_error)?;
    let duplicate = ctx.query_column(&format!(
        "SELECT t.term_id FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON ( tt.term_id = t.term_id ) WHERE t.slug = {} AND tt.parent = {parent} AND tt.taxonomy = '{}' AND t.term_id < {term_id}",
        quoted(&slug),
        tax.name
    ))?;
    if !duplicate.is_empty() {
        return unsupported("wp_insert_term duplicate-term rollback");
    }
    if clean {
        clean_taxonomy_cache(ctx, tax)?;
    }
    Ok(Ok(term_id))
}

pub(crate) fn create<C: RestContext>(ctx: &mut C, tax: &Taxonomy, args: &PhpArray) -> Outcome {
    check_args(args)?;
    require_term_write_hooks(ctx, tax)?;
    let parent = match check_parent(ctx, tax, args)? {
        Ok(parent) => parent.unwrap_or(0),
        Err(error) => return Ok(Err(error)),
    };
    // The schema's sanitize callbacks: sanitize_text_field and sanitize_title.
    let raw_name = string_arg(args, "name").unwrap_or_default();
    let Value::String(name) =
        wprs_formatting::text::sanitize_text_field(ctx, Value::String(raw_name))
            .map_err(escape_error)?
    else {
        return unsupported("non-string sanitize_text_field result");
    };
    let slug_arg = match string_arg(args, "slug") {
        Some(slug) => sanitize_slug(ctx, &slug, b"")?,
        None => Vec::new(),
    };
    let description = string_arg(args, "description").unwrap_or_default();
    let term_id = match insert_term(ctx, tax, &name, &slug_arg, &description, parent)? {
        Ok(term_id) => term_id,
        Err(error) => return Ok(Ok(rest_term_error(&error))),
    };
    let mut response = written(ctx, tax, term_id)?;
    response.status = 201;
    response.header(
        "Location",
        String::from_utf8_lossy(&crate::url::rest_url(
            ctx,
            format!("wp/v2/{}/{term_id}", tax.rest_base).as_bytes(),
        )?)
        .into_owned(),
        true,
    );
    Ok(Ok(response))
}

/// A term write's WP_Error as the REST server sends it.
fn rest_term_error(error: &TermError) -> RestResponse {
    match error.term_id {
        Some(term_id) => term_exists_error(&error.message, term_id),
        None => bare_error(error.code, &error.message),
    }
}

/// The wp_update_term() arguments a caller passes: None keeps the stored
/// value.
#[derive(Debug, Clone, Default)]
pub struct TermUpdate {
    pub name: Option<Vec<u8>>,
    pub slug: Option<Vec<u8>>,
    pub description: Option<Vec<u8>>,
    pub parent: Option<i64>,
}

/// wp_check_term_hierarchy_for_loops(), the default wp_update_term_parent
/// callback.
fn check_hierarchy_for_loops<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
    parent: i64,
    term_id: i64,
) -> Result<i64, RestError> {
    if parent == 0 || parent == term_id {
        return Ok(0);
    }
    let mut seen = vec![parent];
    let mut current = parent;
    loop {
        let Some(row) = terms::get_term(ctx, tax, current)? else {
            return Ok(parent);
        };
        let next = int(&field(&row, "parent"));
        if next == 0 {
            return Ok(parent);
        }
        // Setting this parent would close a loop through the term itself.
        if next == term_id {
            return Ok(0);
        }
        if seen.contains(&next) {
            return unsupported("wp_check_term_hierarchy_for_loops breaking an existing loop");
        }
        seen.push(next);
        current = next;
    }
}

/// taxonomy.php::wp_update_term( $term_id, $taxonomy, $args ) for an
/// existing term of the taxonomy and unslashed values.
pub(crate) fn update_term<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
    id: i64,
    update: &TermUpdate,
) -> Result<Result<i64, TermError>, RestError> {
    require_term_write_hooks(ctx, tax)?;
    let Some(term) = terms::get_term(ctx, tax, id)? else {
        return Ok(Err(term_error("invalid_term", "Empty Term.")));
    };
    let stored = |name: &str| field(&term, name);
    let name = update.name.clone().unwrap_or_else(|| stored("name"));
    let slug_arg = update.slug.clone().unwrap_or_else(|| stored("slug"));
    let description = update
        .description
        .clone()
        .unwrap_or_else(|| stored("description"));
    let prefix = ctx.table_prefix();
    if ctx
        .query_column(&format!(
            "SELECT COUNT(*) FROM {prefix}term_taxonomy WHERE term_id = {id}"
        ))?
        .first()
        .is_some_and(|count| count != b"1")
    {
        return unsupported("updating shared terms (_split_shared_term)");
    }
    // sanitize_term( $args, $taxonomy, 'db' ) on the merged arguments.
    let name = sanitize_name(ctx, &name)?;
    let description = sanitize_description(ctx, &description)?;
    let slug_arg = sanitize_slug(ctx, &slug_arg, b"")?;
    let old_parent = int(&stored("parent"));
    let parent = update.parent.unwrap_or(old_parent).max(0);
    if php_trim(&name).is_empty() {
        return Ok(Err(term_error(
            "empty_term_name",
            "A name is required for this term.",
        )));
    }
    if parent > 0 && !term_id_exists(ctx, parent)? {
        return Ok(Err(term_error(
            "missing_parent",
            "Parent term does not exist.",
        )));
    }
    let empty_slug = slug_arg.is_empty() || slug_arg == b"0";
    let mut slug = if empty_slug {
        sanitize_slug(ctx, &name, b"")?
    } else {
        slug_arg
    };
    let parent = check_hierarchy_for_loops(ctx, tax, parent, id)?;
    if let Some(duplicate) = term_by_slug(ctx, tax, &slug)?
        && int(&field(&duplicate, "term_id")) != id
    {
        if empty_slug || parent != old_parent {
            slug = unique_term_slug(ctx, tax, slug, parent, id)?;
        } else {
            let message = format!(
                "The slug &#8220;{}&#8221; is already in use by another term.",
                String::from_utf8_lossy(&slug)
            );
            return Ok(Err(TermError {
                code: "duplicate_term_slug",
                message,
                term_id: None,
            }));
        }
    }
    let tt_id = int(&stored("term_taxonomy_id"));
    ctx.update_rows(
        "terms",
        &[
            ("name", Field::Text(name)),
            ("slug", Field::Text(slug.clone())),
            ("term_group", Field::Int(int(&stored("term_group")))),
        ],
        &[("term_id", Field::Int(id))],
    )
    .map_err(model_error)?;
    if slug.is_empty() {
        ctx.update_rows(
            "terms",
            &[("slug", Field::Text(id.to_string().into_bytes()))],
            &[("term_id", Field::Int(id))],
        )
        .map_err(model_error)?;
    }
    ctx.update_rows(
        "term_taxonomy",
        &[
            ("term_id", Field::Int(id)),
            ("taxonomy", Field::text(tax.name)),
            ("description", Field::Text(description)),
            ("parent", Field::Int(parent)),
        ],
        &[("term_taxonomy_id", Field::Int(tt_id))],
    )
    .map_err(model_error)?;
    clean_taxonomy_cache(ctx, tax)?;
    Ok(Ok(id))
}

pub(crate) fn update<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
    matched: &Matched,
    args: &PhpArray,
) -> Outcome {
    check_args(args)?;
    require_term_write_hooks(ctx, tax)?;
    let id = int(matched.param("id").unwrap_or_default());
    terms::get_term(ctx, tax, id)?.ok_or(RestError::Database)?;
    let requested_parent = match check_parent(ctx, tax, args)? {
        Ok(parent) => parent,
        Err(error) => return Ok(Err(error)),
    };
    let prepared = ["name", "slug", "description", "parent"]
        .iter()
        .any(|name| param(args, name).is_some());
    if prepared {
        // The schema's sanitize callbacks.
        let name = match string_arg(args, "name") {
            Some(name) => {
                let Value::String(name) =
                    wprs_formatting::text::sanitize_text_field(ctx, Value::String(name))
                        .map_err(escape_error)?
                else {
                    return unsupported("non-string sanitize_text_field result");
                };
                Some(name)
            }
            None => None,
        };
        let slug = match string_arg(args, "slug") {
            Some(slug) => Some(sanitize_slug(ctx, &slug, b"")?),
            None => None,
        };
        let update = TermUpdate {
            name,
            slug,
            description: string_arg(args, "description"),
            parent: requested_parent,
        };
        if let Err(error) = update_term(ctx, tax, id, &update)? {
            return Ok(Ok(rest_term_error(&error)));
        }
    }
    Ok(Ok(written(ctx, tax, id)?))
}

/// What wp_delete_term() returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deleted {
    /// false: the term does not exist in the taxonomy.
    Missing,
    /// 0: the default category is never deleted.
    Default,
    /// true.
    Deleted,
}

/// taxonomy.php::wp_delete_term( $term, $taxonomy ) without arguments.
pub(crate) fn delete_term<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
    id: i64,
) -> Result<Deleted, RestError> {
    require_term_write_hooks(ctx, tax)?;
    let Some(term) = terms::get_term(ctx, tax, id)? else {
        return Ok(Deleted::Missing);
    };
    let tt_id = int(&field(&term, "term_taxonomy_id"));
    let prefix = ctx.table_prefix();
    let mut default = None;
    if tax.name == "category" {
        let default_id = wprs_options::get(ctx, "default_category", None)?.to_int();
        if default_id == id {
            return Ok(Deleted::Default);
        }
        if term_id_exists_in(ctx, tax, default_id)? {
            default = Some(default_id);
        }
    }
    if tax.hierarchical {
        ctx.update_rows(
            "term_taxonomy",
            &[("parent", Field::Int(int(&field(&term, "parent"))))],
            &[
                ("parent", Field::Int(id)),
                ("taxonomy", Field::text(tax.name)),
            ],
        )
        .map_err(model_error)?;
        clean_taxonomy_cache(ctx, tax)?;
    }
    let objects = ctx.query_column(&format!(
        "SELECT object_id FROM {prefix}term_relationships WHERE term_taxonomy_id = {tt_id}"
    ))?;
    for object in objects {
        let object = int(&object);
        let mut post_terms: Vec<i64> = ctx
            .query_column(&format!(
                "SELECT t.term_id FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id INNER JOIN {prefix}term_relationships AS tr ON tr.term_taxonomy_id = tt.term_taxonomy_id WHERE tt.taxonomy = '{}' AND tr.object_id = {object}",
                tax.name
            ))?
            .iter()
            .map(|id| int(id))
            .collect();
        match default {
            None => post_terms.retain(|term| *term != id),
            Some(default) if post_terms.len() == 1 => post_terms = vec![default],
            Some(_) => post_terms.retain(|term| *term != id),
        }
        crate::post_save::set_object_terms(ctx, object, &post_terms, tax.name)?;
    }
    // delete_metadata_by_mid( 'term', $mid ) for each of the term's meta rows.
    for hook in [
        "delete_term_metadata_by_mid",
        "delete_term_meta",
        "deleted_term_meta",
    ] {
        require_unhooked(ctx, hook)?;
    }
    ctx.query_column(&format!(
        "DELETE FROM {prefix}termmeta WHERE term_id = {id}"
    ))?;
    ctx.query_column(&format!(
        "DELETE FROM {prefix}term_taxonomy WHERE term_taxonomy_id = {tt_id}"
    ))?;
    if ctx
        .query_column(&format!(
            "SELECT COUNT(*) FROM {prefix}term_taxonomy WHERE term_id = {id}"
        ))?
        .first()
        .is_some_and(|count| count == b"0")
    {
        ctx.query_column(&format!("DELETE FROM {prefix}terms WHERE term_id = {id}"))?;
    }
    clean_taxonomy_cache(ctx, tax)?;
    delete_tax_menu_items(ctx, tax, id)?;
    Ok(Deleted::Deleted)
}

/// _wp_delete_tax_menu_item (delete_term): wp_delete_post( $id, true ) for
/// each menu item wp_get_associated_nav_menu_items() finds for the term.
fn delete_tax_menu_items<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
    id: i64,
) -> Result<(), RestError> {
    for item in associated_nav_menu_items(ctx, id, Some(tax.name))? {
        delete_menu_item_post(ctx, item)?;
    }
    Ok(())
}

/// _wp_delete_post_menu_item (delete_post): wp_delete_post( $id, true ) for
/// each post_type menu item wp_get_associated_nav_menu_items() finds for
/// the post (a custom link's own _menu_item_object_id does not count).
pub(crate) fn delete_post_menu_items<C: RestContext>(
    ctx: &mut C,
    id: i64,
) -> Result<(), RestError> {
    for item in associated_nav_menu_items(ctx, id, None)? {
        delete_menu_item_post(ctx, item)?;
    }
    Ok(())
}

/// wp_get_associated_nav_menu_items( $id, 'post_type' ) with `None`, or
/// ( $id, 'taxonomy', $taxonomy ) with the taxonomy.
fn associated_nav_menu_items<C: RestContext>(
    ctx: &mut C,
    id: i64,
    taxonomy: Option<&str>,
) -> Result<Vec<i64>, RestError> {
    let prefix = ctx.table_prefix();
    // WP_Query post_status 'any' leaves out trash and auto-draft.
    let items = ctx.query_column(&format!(
        "SELECT DISTINCT p.ID FROM {prefix}posts AS p INNER JOIN {prefix}postmeta AS m ON m.post_id = p.ID WHERE p.post_type = 'nav_menu_item' AND p.post_status NOT IN ('trash', 'auto-draft') AND m.meta_key = '_menu_item_object_id' AND m.meta_value = '{id}' ORDER BY p.ID"
    ))?;
    let mut found = Vec::new();
    for item in items {
        let item = int(&item);
        let meta = |key: &str| {
            format!(
                "SELECT meta_value FROM {prefix}postmeta WHERE post_id = {item} AND meta_key = '{key}' ORDER BY meta_id LIMIT 1"
            )
        };
        let item_type = ctx.query_column(&meta("_menu_item_type"))?;
        let item_type = item_type.first().map(Vec::as_slice);
        let matches = match taxonomy {
            None => item_type == Some(b"post_type"),
            Some(taxonomy) => {
                let object = ctx.query_column(&meta("_menu_item_object"))?;
                item_type == Some(b"taxonomy")
                    && object.first().map(Vec::as_slice) == Some(taxonomy.as_bytes())
            }
        };
        if matches {
            found.push(item);
        }
    }
    Ok(found)
}

/// wp_delete_post( $item, true ) for a nav_menu_item, through the generic
/// post deletion (its hooks, comments, meta, menu relationship and the menu
/// items pointing at it).
pub fn delete_menu_item_post<C: RestContext>(ctx: &mut C, item: i64) -> Result<(), RestError> {
    crate::post_deletes::wp_delete_post(ctx, item, true)?;
    Ok(())
}

fn delete_menu_item_rows<C: RestContext>(ctx: &mut C, item: i64) -> Result<(), RestError> {
    delete_menu_item_post(ctx, item)
}

/// The refusals of [`delete_post_menu_items`] for post `id`, without any
/// write, so the post's deletion refuses before its first write.
pub(crate) fn delete_post_menu_items_check<C: RestContext>(
    ctx: &mut C,
    id: i64,
) -> Result<(), RestError> {
    for item in associated_nav_menu_items(ctx, id, None)? {
        menu_item_delete_check(ctx, item)?;
    }
    Ok(())
}

/// The refusals of [`delete_menu_item_post`].
fn menu_item_delete_check<C: RestContext>(ctx: &mut C, item: i64) -> Result<(), RestError> {
    crate::post_deletes::menu_item_delete_checks(ctx, item)
}

/// term_exists( $id, $taxonomy ).
fn term_id_exists_in<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
    id: i64,
) -> Result<bool, RestError> {
    Ok(terms::get_term(ctx, tax, id)?.is_some())
}

/// The taxonomies whose term writes are ported.
fn core_taxonomy(name: &str) -> Result<&'static Taxonomy, RestError> {
    match name {
        "category" => Ok(&terms::CATEGORY),
        "post_tag" => Ok(&terms::POST_TAG),
        "link_category" => Ok(&terms::LINK_CATEGORY),
        "wp_pattern_category" => Ok(&terms::WP_PATTERN_CATEGORY),
        _ => unsupported(format!("term writes in the {name} taxonomy")),
    }
}

/// wp_insert_term() for categories and tags, from unslashed values.
pub fn wp_insert_term<C: RestContext>(
    ctx: &mut C,
    taxonomy: &str,
    name: &[u8],
    slug: &[u8],
    description: &[u8],
    parent: i64,
) -> Result<Result<i64, TermError>, RestError> {
    let tax = core_taxonomy(taxonomy)?;
    insert_term(ctx, tax, name, slug, description, parent)
}

/// wp_insert_term() under wp_suspend_cache_invalidation( true ): no
/// clean_term_cache() per term. Pair it with [`clean_term_cache`].
pub fn wp_insert_term_suspended<C: RestContext>(
    ctx: &mut C,
    taxonomy: &str,
    name: &[u8],
    slug: &[u8],
    parent: i64,
) -> Result<Result<i64, TermError>, RestError> {
    let tax = core_taxonomy(taxonomy)?;
    insert_term_cleaning(ctx, tax, name, slug, b"", parent, false)
}

/// clean_term_cache( $ids, $taxonomy ) for a core taxonomy: its
/// clean_taxonomy_cache(), whatever the IDs.
pub fn clean_term_cache<C: RestContext>(ctx: &mut C, taxonomy: &str) -> Result<(), RestError> {
    let tax = core_taxonomy(taxonomy)?;
    clean_taxonomy_cache(ctx, tax)
}

/// wp_update_term() for categories and tags, from unslashed values.
pub fn wp_update_term<C: RestContext>(
    ctx: &mut C,
    taxonomy: &str,
    id: i64,
    update: &TermUpdate,
) -> Result<Result<i64, TermError>, RestError> {
    let tax = core_taxonomy(taxonomy)?;
    update_term(ctx, tax, id, update)
}

/// wp_delete_term() for categories and tags.
pub fn wp_delete_term<C: RestContext>(
    ctx: &mut C,
    taxonomy: &str,
    id: i64,
) -> Result<Deleted, RestError> {
    let tax = core_taxonomy(taxonomy)?;
    delete_term(ctx, tax, id)
}

fn force(args: &PhpArray) -> Result<bool, RestError> {
    match param(args, "force") {
        None => Ok(false),
        Some(Value::Bool(value)) => Ok(*value),
        Some(Value::String(value)) if value == b"true" || value == b"1" => Ok(true),
        Some(Value::String(value)) if value == b"false" || value == b"0" => Ok(false),
        _ => unsupported("REST force argument outside booleans"),
    }
}

pub(crate) fn delete<C: RestContext>(
    ctx: &mut C,
    tax: &Taxonomy,
    matched: &Matched,
    args: &PhpArray,
) -> Outcome {
    require_term_write_hooks(ctx, tax)?;
    let id = int(matched.param("id").unwrap_or_default());
    let term = terms::get_term(ctx, tax, id)?.ok_or(RestError::Database)?;
    if !force(args)? {
        return Ok(Err(RestErrorResponse {
            code: "rest_trash_not_supported",
            message: "Terms do not support trashing. Set 'force=true' to delete.",
            status: 501,
        }));
    }
    let previous = terms::prepare_item(ctx, tax, &term, None)?;
    if delete_term(ctx, tax, id)? != Deleted::Deleted {
        return Ok(Err(RestErrorResponse {
            code: "rest_cannot_delete",
            message: "The term cannot be deleted.",
            status: 500,
        }));
    }
    let mut response = RestResponse::new(assoc(vec![
        ("deleted", Value::Bool(true)),
        ("previous", previous.data),
    ]));
    response.status = 200;
    Ok(Ok(response))
}

/// This module's REST handlers (see `crate::handlers`).
pub(crate) fn handlers<C: RestContext + 'static>() -> Vec<crate::handlers::Handler<C>> {
    use crate::handlers::{CREATABLE, DELETABLE, EDITABLE, Handler};
    use crate::terms;
    vec![
        Handler::new("/wp/v2/categories", CREATABLE, |ctx, c| {
            create(ctx, &terms::CATEGORY, c.args)
        }),
        Handler::new(r"/wp/v2/categories/(?P<id>[\d]+)", EDITABLE, |ctx, c| {
            update(ctx, &terms::CATEGORY, c.matched, c.args)
        }),
        Handler::new(r"/wp/v2/categories/(?P<id>[\d]+)", DELETABLE, |ctx, c| {
            delete(ctx, &terms::CATEGORY, c.matched, c.args)
        }),
        Handler::new("/wp/v2/tags", CREATABLE, |ctx, c| {
            create(ctx, &terms::POST_TAG, c.args)
        }),
        Handler::new(r"/wp/v2/tags/(?P<id>[\d]+)", EDITABLE, |ctx, c| {
            update(ctx, &terms::POST_TAG, c.matched, c.args)
        }),
        Handler::new(r"/wp/v2/tags/(?P<id>[\d]+)", DELETABLE, |ctx, c| {
            delete(ctx, &terms::POST_TAG, c.matched, c.args)
        }),
        Handler::new("/wp/v2/wp_pattern_category", CREATABLE, |ctx, c| {
            create(ctx, &terms::WP_PATTERN_CATEGORY, c.args)
        }),
        Handler::new(
            r"/wp/v2/wp_pattern_category/(?P<id>[\d]+)",
            EDITABLE,
            |ctx, c| update(ctx, &terms::WP_PATTERN_CATEGORY, c.matched, c.args),
        ),
        Handler::new(
            r"/wp/v2/wp_pattern_category/(?P<id>[\d]+)",
            DELETABLE,
            |ctx, c| delete(ctx, &terms::WP_PATTERN_CATEGORY, c.matched, c.args),
        ),
        Handler::new(r"/wp/v2/menus/(?P<id>[\d]+)", DELETABLE, |ctx, c| {
            delete_menu(ctx, c.matched, c.args)
        }),
        Handler::new("/wp/v2/menus", CREATABLE, |ctx, c| create_menu(ctx, c.args)),
        Handler::new(r"/wp/v2/menus/(?P<id>[\d]+)", EDITABLE, |ctx, c| {
            update_menu(ctx, c.matched, c.args)
        }),
    ]
}

/// The argument check of each endpoint: `name` is required on create.
pub(crate) fn validators<C: RestContext>() -> Vec<crate::handlers::Validator<C>> {
    use crate::handlers::{CREATABLE, EDITABLE, Validator, missing_params_response};
    fn check<C>(
        _: &mut C,
        v: &crate::handlers::Validate<'_>,
    ) -> Result<Option<RestResponse>, RestError> {
        Ok(v.args
            .get(&Key::from_bytes(b"name".to_vec()))
            .is_none()
            .then(|| missing_params_response(&["name"])))
    }
    // The menus `name` requirement comes first, then the `locations` and
    // `auto_add` validate_callbacks.
    fn menu_check<C: RestContext>(
        ctx: &mut C,
        v: &crate::handlers::Validate<'_>,
    ) -> Result<Option<RestResponse>, RestError> {
        if v.method == "POST"
            && v.route == "/wp/v2/menus"
            && let Some(response) = check(ctx, v)?
        {
            return Ok(Some(response));
        }
        validate_menu_params(ctx, v.args)
    }
    vec![
        Validator::new("/wp/v2/categories", CREATABLE, check),
        Validator::new("/wp/v2/tags", CREATABLE, check),
        Validator::new("/wp/v2/menus", CREATABLE, menu_check),
        Validator::new(r"/wp/v2/menus/(?P<id>[\d]+)", EDITABLE, menu_check),
    ]
}

/// The permission_callback of each endpoint.
pub(crate) fn permissions<C: RestContext>() -> Vec<crate::handlers::Permission<C>> {
    use crate::handlers::{CREATABLE, DELETABLE, EDITABLE, Permission};
    use crate::terms;
    vec![
        Permission::new("/wp/v2/categories", CREATABLE, |ctx, _| {
            create_permission(ctx, &terms::CATEGORY)
        }),
        Permission::new(r"/wp/v2/categories/(?P<id>[\d]+)", EDITABLE, |ctx, c| {
            write_permission(ctx, &terms::CATEGORY, c.matched, false)
        }),
        Permission::new(r"/wp/v2/categories/(?P<id>[\d]+)", DELETABLE, |ctx, c| {
            write_permission(ctx, &terms::CATEGORY, c.matched, true)
        }),
        Permission::new("/wp/v2/tags", CREATABLE, |ctx, _| {
            create_permission(ctx, &terms::POST_TAG)
        }),
        Permission::new(r"/wp/v2/tags/(?P<id>[\d]+)", EDITABLE, |ctx, c| {
            write_permission(ctx, &terms::POST_TAG, c.matched, false)
        }),
        Permission::new(r"/wp/v2/tags/(?P<id>[\d]+)", DELETABLE, |ctx, c| {
            write_permission(ctx, &terms::POST_TAG, c.matched, true)
        }),
        Permission::new("/wp/v2/menus", CREATABLE, |ctx, _| {
            create_permission(ctx, &terms::NAV_MENU)
        }),
        Permission::new(r"/wp/v2/menus/(?P<id>[\d]+)", EDITABLE, |ctx, c| {
            write_permission(ctx, &terms::NAV_MENU, c.matched, false)
        }),
        Permission::new(r"/wp/v2/menus/(?P<id>[\d]+)", DELETABLE, |ctx, c| {
            write_permission(ctx, &terms::NAV_MENU, c.matched, true)
        }),
        Permission::new("/wp/v2/wp_pattern_category", CREATABLE, |ctx, _| {
            create_permission(ctx, &terms::WP_PATTERN_CATEGORY)
        }),
        Permission::new(
            r"/wp/v2/wp_pattern_category/(?P<id>[\d]+)",
            EDITABLE,
            |ctx, c| write_permission(ctx, &terms::WP_PATTERN_CATEGORY, c.matched, false),
        ),
        Permission::new(
            r"/wp/v2/wp_pattern_category/(?P<id>[\d]+)",
            DELETABLE,
            |ctx, c| write_permission(ctx, &terms::WP_PATTERN_CATEGORY, c.matched, true),
        ),
    ]
}

/// WP_REST_Menus_Controller::delete_item: wp_delete_nav_menu() deletes the
/// menu's items, the term, and resets the locations that held the menu.
pub(crate) fn delete_menu<C: RestContext>(
    ctx: &mut C,
    matched: &Matched,
    args: &PhpArray,
) -> Outcome {
    let tax = &terms::NAV_MENU;
    require_term_write_hooks(ctx, tax)?;
    let id = int(matched.param("id").unwrap_or_default());
    let term = terms::get_term(ctx, tax, id)?.ok_or(RestError::Database)?;
    if !force(args)? {
        return Ok(Err(RestErrorResponse {
            code: "rest_trash_not_supported",
            message: "Menus do not support trashing. Set 'force=true' to delete.",
            status: 501,
        }));
    }
    let previous = terms::prepare_item(ctx, tax, &term, None)?;
    if wp_delete_nav_menu(ctx, id)? != Deleted::Deleted {
        return Ok(Err(RestErrorResponse {
            code: "rest_cannot_delete",
            message: "The menu cannot be deleted.",
            status: 500,
        }));
    }
    let mut response = RestResponse::new(assoc(vec![
        ("deleted", Value::Bool(true)),
        ("previous", previous.data),
    ]));
    response.status = 200;
    Ok(Ok(response))
}

/// wp_delete_nav_menu() for a menu term ID.
pub fn wp_delete_nav_menu<C: RestContext>(ctx: &mut C, id: i64) -> Result<Deleted, RestError> {
    require_term_write_hooks(ctx, &terms::NAV_MENU)?;
    for hook in [
        "wp_delete_nav_menu",
        "wp_get_nav_menu_object",
        "pre_set_theme_mod_nav_menu_locations",
    ] {
        require_unhooked(ctx, hook)?;
    }
    if terms::get_term(ctx, &terms::NAV_MENU, id)?.is_none() {
        return Ok(Deleted::Missing);
    }
    // get_objects_in_term( $menu->term_id, 'nav_menu' ), then
    // wp_delete_post( $item ) for each.
    let prefix = ctx.table_prefix();
    let objects = ctx.query_column(&format!(
        "SELECT tr.object_id FROM {prefix}term_relationships AS tr INNER JOIN {prefix}term_taxonomy AS tt ON tr.term_taxonomy_id = tt.term_taxonomy_id WHERE tt.taxonomy IN ('nav_menu') AND tt.term_id IN ({id}) ORDER BY tr.object_id ASC"
    ))?;
    let mut items = Vec::new();
    for object in objects {
        let item = int(&object);
        let post_type = ctx.query_column(&format!(
            "SELECT post_type FROM {prefix}posts WHERE ID = {item}"
        ))?;
        match post_type.first().map(Vec::as_slice) {
            Some(b"nav_menu_item") => {
                menu_item_delete_check(ctx, item)?;
                items.push(item);
            }
            // wp_delete_post() of a missing post returns early.
            None => {}
            Some(_) => return unsupported("deleting menus holding posts other than menu items"),
        }
    }
    for item in items {
        delete_menu_item_rows(ctx, item)?;
    }
    let deleted = delete_term(ctx, &terms::NAV_MENU, id)?;
    // Remove this menu from any locations: $menu_id === $menu->term_id.
    let mut locations = wprs_theme::classic::menus::get_nav_menu_locations(ctx)?;
    let held: Vec<Key> = locations
        .iter()
        .filter(|(_, menu_id)| **menu_id == Value::Int(id))
        .map(|(location, _)| location.clone())
        .collect();
    for location in held {
        locations.insert(location, Value::Int(0));
    }
    set_nav_menu_locations(ctx, locations)?;
    Ok(deleted)
}

/// set_theme_mod( 'nav_menu_locations', $locations ) on the active theme.
pub(crate) fn set_nav_menu_locations<C: RestContext>(
    ctx: &mut C,
    locations: PhpArray,
) -> Result<(), RestError> {
    require_unhooked(ctx, "pre_set_theme_mod_nav_menu_locations")?;
    let mut mods = wprs_theme::classic::mods::get_theme_mods(ctx)?;
    mods.insert(
        Key::from_bytes(b"nav_menu_locations".to_vec()),
        Value::Array(locations),
    );
    let stylesheet = crate::string_of(wprs_options::get(ctx, "stylesheet", None)?, "stylesheet")?;
    wprs_options::update(
        ctx,
        &format!("theme_mods_{}", String::from_utf8_lossy(&stylesheet)),
        Value::Array(mods),
        &Value::Null,
    )?;
    Ok(())
}

/// The `locations` argument as strings; other shapes are not ported.
fn menu_locations_arg(args: &PhpArray) -> Result<Option<Vec<Vec<u8>>>, RestError> {
    match param(args, "locations") {
        None => Ok(None),
        Some(Value::Array(values)) => values
            .iter()
            .map(|(_, value)| match value {
                Value::String(location) => Ok(location.clone()),
                _ => unsupported("REST menu locations outside strings"),
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Some),
        Some(_) => unsupported("REST menu locations outside arrays"),
    }
}

/// The `auto_add` argument after rest_sanitize_boolean.
fn menu_auto_add_arg(args: &PhpArray) -> Result<Option<bool>, RestError> {
    match param(args, "auto_add") {
        None => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(Value::String(value)) if value == b"true" || value == b"1" => Ok(Some(true)),
        Some(Value::String(value)) if value == b"false" || value == b"0" => Ok(Some(false)),
        Some(_) => unsupported("REST menu auto_add outside booleans"),
    }
}

/// The menus `locations` validate_callback (has_valid_params): every
/// location must be registered.
pub(crate) fn validate_menu_params<C: RestContext>(
    ctx: &mut C,
    args: &PhpArray,
) -> Result<Option<RestResponse>, RestError> {
    menu_auto_add_arg(args)?;
    let Some(locations) = menu_locations_arg(args)? else {
        return Ok(None);
    };
    let registered: Vec<Vec<u8>> = ctx
        .theme_state()
        .classic
        .nav_menus
        .iter()
        .map(|(location, _)| location.as_bytes().to_vec())
        .collect();
    let Some(invalid) = locations.into_iter().find(|l| !registered.contains(l)) else {
        return Ok(None);
    };
    let mut response = RestResponse::new(assoc(vec![
        ("code", text(b"rest_invalid_param")),
        ("message", text(b"Invalid parameter(s): locations")),
        (
            "data",
            assoc(vec![
                ("status", Value::Int(400)),
                (
                    "params",
                    assoc(vec![("locations", text(b"Invalid menu location."))]),
                ),
                (
                    "details",
                    assoc(vec![(
                        "locations",
                        assoc(vec![
                            ("code", text(b"rest_invalid_menu_location")),
                            ("message", text(b"Invalid menu location.")),
                            ("data", assoc(vec![("location", text(&invalid))])),
                        ]),
                    )]),
                ),
            ]),
        ),
    ]));
    response.status = 400;
    Ok(Some(response))
}

/// wp_get_nav_menu_object( $menu ) for a string argument (a menu ID, slug
/// or name, as WP-CLI passes it): the menu's term ID.
pub fn wp_get_nav_menu_object_id<C: RestContext>(
    ctx: &mut C,
    menu: &[u8],
) -> Result<Option<i64>, RestError> {
    let tax = &terms::NAV_MENU;
    require_unhooked(ctx, "wp_get_nav_menu_object")?;
    // `$menu && ! $menu_obj`: '' and '0' are false.
    if menu.is_empty() || menu == b"0" {
        return Ok(None);
    }
    // get_term( $menu, 'nav_menu' ): WP_Term::get_instance( (int) $menu ).
    let id = int(menu);
    if terms::get_term(ctx, tax, id)?.is_some() {
        return Ok(Some(id));
    }
    // get_term_by( 'slug', $menu, 'nav_menu' ): get_terms() sanitizes it.
    let slug = crate::post_writes::title_slug(ctx, menu, b"")?;
    let prefix = ctx.table_prefix();
    let found = ctx.query_column(&format!(
        "SELECT t.term_id FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE tt.taxonomy = 'nav_menu' AND t.slug = {} LIMIT 1",
        quoted(&slug)
    ))?;
    if let Some(id) = found.first() {
        return Ok(Some(int(id)));
    }
    menu_by_name(ctx, menu)
}

/// get_term_by( 'name', $name, 'nav_menu' ): the matching menu's ID.
fn menu_by_name<C: RestContext>(ctx: &mut C, name: &[u8]) -> Result<Option<i64>, RestError> {
    if name.is_empty() {
        return Ok(None);
    }
    // get_terms() sanitizes the name with the 'db' term filters.
    let name = sanitize_name(ctx, name)?;
    let prefix = ctx.table_prefix();
    Ok(ctx
        .query_column(&format!(
            "SELECT t.term_id FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE tt.taxonomy = 'nav_menu' AND t.name = {} LIMIT 1",
            quoted(&name)
        ))?
        .first()
        .map(|id| int(id)))
}

/// What wp_update_nav_menu_object() returned.
enum MenuWrite {
    Saved(i64),
    /// The menu_exists error (message), with the conflicting menu's ID.
    Exists(String, i64),
    Failed(TermError),
}

/// nav-menu.php::wp_update_nav_menu_object( $menu_id, $menu_data ) for
/// unslashed data: `menu-name`, `description` and `parent`.
fn update_nav_menu_object<C: RestContext>(
    ctx: &mut C,
    menu_id: i64,
    name: &[u8],
    description: Option<&[u8]>,
    parent: i64,
) -> Result<MenuWrite, RestError> {
    let tax = &terms::NAV_MENU;
    require_unhooked(ctx, "wp_get_nav_menu_object")?;
    if let Some(existing) = menu_by_name(ctx, name)?
        && existing != menu_id
    {
        let Value::String(escaped) =
            wprs_formatting::escaping::esc_html(ctx, name).map_err(escape_error)?
        else {
            return unsupported("non-string esc_html result");
        };
        let message = format!(
            "The menu name <strong>{}</strong> conflicts with another menu name. Please try another.",
            String::from_utf8_lossy(&escaped)
        );
        return Ok(MenuWrite::Exists(message, existing));
    }
    let description = description.unwrap_or_default();
    if menu_id == 0 || terms::get_term(ctx, tax, menu_id)?.is_none() {
        require_unhooked(ctx, "wp_create_nav_menu")?;
        return Ok(
            match insert_term(ctx, tax, name, b"", description, parent)? {
                Ok(id) => MenuWrite::Saved(id),
                Err(error) => MenuWrite::Failed(error),
            },
        );
    }
    require_unhooked(ctx, "wp_update_nav_menu")?;
    let update = TermUpdate {
        name: Some(name.to_vec()),
        // 'slug' => null: wp_update_term() derives it from the name.
        slug: Some(Vec::new()),
        description: Some(description.to_vec()),
        parent: Some(parent),
    };
    Ok(match update_term(ctx, tax, menu_id, &update)? {
        Ok(id) => MenuWrite::Saved(id),
        Err(error) => MenuWrite::Failed(error),
    })
}

/// Save the name and default term fields from the classic menu form.
pub fn wp_update_nav_menu_name<C: RestContext>(
    ctx: &mut C,
    menu_id: i64,
    name: &[u8],
) -> Result<Result<i64, TermError>, RestError> {
    require_term_write_hooks(ctx, &terms::NAV_MENU)?;
    Ok(match update_nav_menu_object(ctx, menu_id, name, None, 0)? {
        MenuWrite::Saved(id) => Ok(id),
        MenuWrite::Exists(message, id) => Err(TermError {
            code: "menu_exists",
            message,
            term_id: Some(id),
        }),
        MenuWrite::Failed(error) => Err(error),
    })
}

/// WP_REST_Menus_Controller::handle_locations.
fn handle_menu_locations<C: RestContext>(
    ctx: &mut C,
    menu_id: i64,
    args: &PhpArray,
) -> Result<(), RestError> {
    let Some(locations) = menu_locations_arg(args)? else {
        return Ok(());
    };
    // validate_menu_params already rejected unregistered locations.
    let mut assigned = wprs_theme::classic::menus::get_nav_menu_locations(ctx)?;
    let held: Vec<Key> = assigned
        .iter()
        .filter(|(_, term_id)| **term_id == Value::Int(menu_id))
        .map(|(location, _)| location.clone())
        .collect();
    for location in held {
        assigned.remove(&location);
    }
    // array_merge( $assigned_menu, $new_locations ).
    for location in locations {
        assigned.insert(Key::from_bytes(location), Value::Int(menu_id));
    }
    set_nav_menu_locations(ctx, assigned)
}

/// WP_REST_Menus_Controller::handle_auto_add.
fn handle_menu_auto_add<C: RestContext>(
    ctx: &mut C,
    menu_id: i64,
    args: &PhpArray,
) -> Result<(), RestError> {
    let Some(auto_add) = menu_auto_add_arg(args)? else {
        return Ok(());
    };
    // (array) get_option( 'nav_menu_options', array( 'auto_add' => array() ) ).
    let mut options = match wprs_options::get(ctx, "nav_menu_options", None)? {
        Value::Bool(false) => PhpArray::new(),
        Value::Array(options) => options,
        _ => return unsupported("non-array nav_menu_options"),
    };
    let key = Key::from_bytes(b"auto_add".to_vec());
    let ids: Vec<Value> = match options.get(&key) {
        None => Vec::new(),
        Some(Value::Array(ids)) => ids.iter().map(|(_, v)| v.clone()).collect(),
        Some(_) => return unsupported("nav_menu_options with a non-array auto_add"),
    };
    // array_search( $menu_id, $auto_add, true ).
    let found = ids.iter().position(|v| *v == Value::Int(menu_id));
    let ids = match (auto_add, found) {
        (true, None) => ids.into_iter().chain([Value::Int(menu_id)]).collect(),
        // array_splice() renumbers the list.
        (false, Some(i)) => ids
            .into_iter()
            .enumerate()
            .filter(|(at, _)| *at != i)
            .map(|(_, v)| v)
            .collect(),
        _ => ids,
    };
    options.insert(key, list(ids));
    wprs_options::update(ctx, "nav_menu_options", Value::Array(options), &Value::Null)?;
    require_unhooked(ctx, "wp_update_nav_menu")?;
    Ok(())
}

/// WP_REST_Menus_Controller::create_item.
pub(crate) fn create_menu<C: RestContext>(ctx: &mut C, args: &PhpArray) -> Outcome {
    let tax = &terms::NAV_MENU;
    check_args(args)?;
    require_term_write_hooks(ctx, tax)?;
    if param(args, "parent").is_some() {
        return Ok(Err(not_hierarchical()));
    }
    let raw_name = string_arg(args, "name").unwrap_or_default();
    let Value::String(name) =
        wprs_formatting::text::sanitize_text_field(ctx, Value::String(raw_name))
            .map_err(escape_error)?
    else {
        return unsupported("non-string sanitize_text_field result");
    };
    let description = string_arg(args, "description");
    let term_id = match update_nav_menu_object(ctx, 0, &name, description.as_deref(), 0)? {
        MenuWrite::Saved(id) => id,
        MenuWrite::Exists(message, existing) => {
            let mut response = RestResponse::new(assoc(vec![
                ("code", text(b"menu_exists")),
                ("message", text(message.as_bytes())),
                (
                    "data",
                    assoc(vec![
                        ("status", Value::Int(400)),
                        ("term_id", Value::Int(existing)),
                    ]),
                ),
                ("additional_data", list(vec![Value::Int(existing)])),
            ]));
            response.status = 400;
            return Ok(Ok(response));
        }
        MenuWrite::Failed(error) => {
            if error.term_id.is_some() {
                return unsupported("nav menu creation hitting term_exists");
            }
            // $term->add_data( array( 'status' => 400 ) ).
            let mut response = RestResponse::new(assoc(vec![
                ("code", text(error.code.as_bytes())),
                ("message", text(error.message.as_bytes())),
                ("data", assoc(vec![("status", Value::Int(400))])),
            ]));
            response.status = 400;
            return Ok(Ok(response));
        }
    };
    handle_menu_locations(ctx, term_id, args)?;
    handle_menu_auto_add(ctx, term_id, args)?;
    let mut response = written(ctx, tax, term_id)?;
    response.status = 201;
    response.header(
        "Location",
        String::from_utf8_lossy(&crate::url::rest_url(
            ctx,
            format!("wp/v2/{}/{term_id}", tax.rest_base).as_bytes(),
        )?)
        .into_owned(),
        true,
    );
    Ok(Ok(response))
}

/// WP_REST_Menus_Controller::update_item.
pub(crate) fn update_menu<C: RestContext>(
    ctx: &mut C,
    matched: &Matched,
    args: &PhpArray,
) -> Outcome {
    let tax = &terms::NAV_MENU;
    check_args(args)?;
    require_term_write_hooks(ctx, tax)?;
    let id = int(matched.param("id").unwrap_or_default());
    let term = terms::get_term(ctx, tax, id)?.ok_or(RestError::Database)?;
    if param(args, "parent").is_some() {
        return Ok(Err(not_hierarchical()));
    }
    // prepare_item_for_database(): only name, description, slug and parent.
    let prepared = ["name", "slug", "description", "parent"]
        .iter()
        .any(|name| param(args, name).is_some());
    if prepared {
        let name = match string_arg(args, "name") {
            Some(name) => {
                let Value::String(name) =
                    wprs_formatting::text::sanitize_text_field(ctx, Value::String(name))
                        .map_err(escape_error)?
                else {
                    return unsupported("non-string sanitize_text_field result");
                };
                name
            }
            // wp_update_nav_menu_object() requires the menu-name.
            None => field(&term, "name"),
        };
        let description = string_arg(args, "description");
        match update_nav_menu_object(ctx, id, &name, description.as_deref(), 0)? {
            MenuWrite::Saved(_) => {}
            MenuWrite::Exists(message, _) => return Ok(Ok(bare_error("menu_exists", &message))),
            MenuWrite::Failed(error) => return Ok(Ok(rest_term_error(&error))),
        }
    }
    handle_menu_locations(ctx, id, args)?;
    handle_menu_auto_add(ctx, id, args)?;
    Ok(Ok(written(ctx, tax, id)?))
}
