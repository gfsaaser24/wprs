//! taxonomy.php object-term writes for mixed term values: term_exists(),
//! wp_set_object_terms(), wp_remove_object_terms() and
//! wp_delete_object_term_relationships() (WordPress 6.8).

use crate::post_save::{object_tt_ids, update_term_count};
use crate::post_writes::{model_error, title_slug};
use crate::term_writes::{TermError, query_name, unslash};
use crate::{RestContext, RestError, require_unhooked};
use wprs_db::Field;
use wprs_php::Value;

/// One `$terms` element: PHP int, or a string (a slug or name).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObjectTerm {
    Id(i64),
    Name(Vec<u8>),
}

fn int(bytes: &[u8]) -> i64 {
    Value::String(bytes.to_vec()).to_int()
}

fn quoted(value: &[u8]) -> String {
    format!("'{}'", String::from_utf8_lossy(&wprs_db::esc_sql(value)))
}

/// The first (term_id, term_taxonomy_id) of get_terms( taxonomy, $where,
/// orderby term_id ASC, number 1 ).
fn first_term<C: RestContext>(
    ctx: &mut C,
    taxonomy: &str,
    clause: &str,
) -> Result<Option<(i64, i64)>, RestError> {
    let prefix = ctx.table_prefix();
    let rows = ctx.query_rows(&format!(
        "SELECT t.term_id, tt.term_taxonomy_id FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE tt.taxonomy IN ({}) AND {clause} ORDER BY t.term_id ASC LIMIT 1",
        quoted(taxonomy.as_bytes())
    ))?;
    Ok(rows.first().map(|row| {
        let get = |i: usize| row.get(i).and_then(|(_, v)| v.as_deref()).map_or(0, int);
        (get(0), get(1))
    }))
}

/// term_exists( $term, $taxonomy ): (term_id, term_taxonomy_id).
pub fn term_exists<C: RestContext>(
    ctx: &mut C,
    term: &ObjectTerm,
    taxonomy: &str,
) -> Result<Option<(i64, i64)>, RestError> {
    for hook in [
        "term_exists_default_query_args",
        "get_terms_args",
        "terms_clauses",
    ] {
        require_unhooked(ctx, hook)?;
    }
    match term {
        ObjectTerm::Id(0) => Ok(None),
        ObjectTerm::Id(id) => first_term(ctx, taxonomy, &format!("t.term_id IN ({id})")),
        ObjectTerm::Name(name) => {
            let name = php_trim(&unslash(name));
            if name.is_empty() {
                return Ok(None);
            }
            let slug = title_slug(ctx, &name, b"")?;
            if let Some(found) =
                first_term(ctx, taxonomy, &format!("t.slug IN ({})", quoted(&slug)))?
            {
                return Ok(Some(found));
            }
            let name = query_name(ctx, &name)?;
            first_term(ctx, taxonomy, &format!("t.name IN ({})", quoted(&name)))
        }
    }
}

/// PHP trim()'s default character list.
fn php_trim(value: &[u8]) -> Vec<u8> {
    let ws = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\0' | 0x0b);
    let start = value.iter().position(|b| !ws(b)).unwrap_or(value.len());
    let end = value.iter().rposition(|b| !ws(b)).map_or(start, |i| i + 1);
    value[start..end].to_vec()
}

fn relationship_hooks<C: RestContext>(ctx: &mut C) -> Result<(), RestError> {
    for hook in [
        "add_term_relationship",
        "added_term_relationship",
        "delete_term_relationships",
        "deleted_term_relationships",
        "set_object_terms",
        "wp_get_object_terms",
        "get_object_terms",
        "wp_get_object_terms_args",
        "pre_insert_term",
    ] {
        require_unhooked(ctx, hook)?;
    }
    Ok(())
}

/// wp_set_object_terms( $object_id, $terms, $taxonomy, $append ) for a
/// registered post taxonomy. Ok(Err) is the WP_Error wp_insert_term()
/// returned for a missing string term (earlier terms stay set).
pub fn wp_set_object_terms_mixed<C: RestContext>(
    ctx: &mut C,
    object_id: i64,
    terms: &[ObjectTerm],
    taxonomy: &str,
    append: bool,
) -> Result<Result<Vec<i64>, TermError>, RestError> {
    Ok(
        wp_set_object_terms_typed(ctx, object_id, terms, taxonomy, append)?
            .map(|ids| ids.into_iter().map(|(id, _)| id).collect()),
    )
}

/// [`wp_set_object_terms_mixed`] with the type of each returned
/// term_taxonomy_id: `true` for an ID `wp_insert_term()` returned (an int in
/// PHP), `false` for one `term_exists()` read from the database (a string).
pub fn wp_set_object_terms_typed<C: RestContext>(
    ctx: &mut C,
    object_id: i64,
    terms: &[ObjectTerm],
    taxonomy: &str,
    append: bool,
) -> Result<Result<Vec<(i64, bool)>, TermError>, RestError> {
    relationship_hooks(ctx)?;
    let old = if append {
        Vec::new()
    } else {
        object_tt_ids(ctx, object_id, taxonomy)?
    };
    let prefix = ctx.table_prefix();
    let mut tt_ids = Vec::new();
    let mut inserted = Vec::new();
    let mut new = Vec::new();
    for term in terms {
        if let ObjectTerm::Name(name) = term
            && php_trim(name).is_empty()
        {
            continue;
        }
        let mut was_inserted = false;
        let tt_id = match term_exists(ctx, term, taxonomy)? {
            Some((_, tt_id)) => tt_id,
            None => match term {
                ObjectTerm::Id(_) => continue,
                ObjectTerm::Name(name) => {
                    // wp_insert_term() wp_unslash()es its (slashed) input.
                    let name = unslash(name);
                    match crate::wp_insert_term(ctx, taxonomy, &name, b"", b"", 0)? {
                        Ok(term_id) => {
                            was_inserted = true;
                            match first_term(ctx, taxonomy, &format!("t.term_id IN ({term_id})"))? {
                                Some((_, tt_id)) => tt_id,
                                None => return Err(RestError::Database),
                            }
                        }
                        Err(e) => return Ok(Err(e)),
                    }
                }
            },
        };
        tt_ids.push(tt_id);
        inserted.push(was_inserted);
        if !ctx
            .query_column(&format!("SELECT term_taxonomy_id FROM {prefix}term_relationships WHERE object_id = {object_id} AND term_taxonomy_id = {tt_id}"))?
            .is_empty()
        {
            continue;
        }
        ctx.insert_row(
            "term_relationships",
            &[
                ("object_id", Field::Int(object_id)),
                ("term_taxonomy_id", Field::Int(tt_id)),
            ],
        )
        .map_err(model_error)?;
        new.push(tt_id);
    }
    if !new.is_empty() {
        update_term_count(ctx, &new, taxonomy)?;
    }
    if !append {
        let delete: Vec<i64> = old.into_iter().filter(|tt| !tt_ids.contains(tt)).collect();
        if !delete.is_empty() {
            let list = delete
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join("', '");
            let term_ids: Vec<ObjectTerm> = ctx
                .query_column(&format!(
                    "SELECT tt.term_id FROM {prefix}term_taxonomy AS tt WHERE tt.taxonomy = {} AND tt.term_taxonomy_id IN ('{list}')",
                    quoted(taxonomy.as_bytes())
                ))?
                .iter()
                .map(|id| ObjectTerm::Id(int(id)))
                .collect();
            wp_remove_object_terms(ctx, object_id, &term_ids, taxonomy)?;
        }
    }
    Ok(Ok(tt_ids.into_iter().zip(inserted).collect()))
}

/// wp_remove_object_terms( $object_id, $terms, $taxonomy ): whether rows
/// were deleted.
pub fn wp_remove_object_terms<C: RestContext>(
    ctx: &mut C,
    object_id: i64,
    terms: &[ObjectTerm],
    taxonomy: &str,
) -> Result<bool, RestError> {
    relationship_hooks(ctx)?;
    let mut tt_ids = Vec::new();
    for term in terms {
        if let ObjectTerm::Name(name) = term
            && php_trim(name).is_empty()
        {
            continue;
        }
        if let Some((_, tt_id)) = term_exists(ctx, term, taxonomy)? {
            tt_ids.push(tt_id);
        }
    }
    if tt_ids.is_empty() {
        return Ok(false);
    }
    let list = tt_ids
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join("', '");
    let prefix = ctx.table_prefix();
    let before = ctx.query_column(&format!(
        "SELECT term_taxonomy_id FROM {prefix}term_relationships WHERE object_id = {object_id} AND term_taxonomy_id IN ('{list}')"
    ))?;
    ctx.query_column(&format!(
        "DELETE FROM {prefix}term_relationships WHERE object_id = {object_id} AND term_taxonomy_id IN ('{list}')"
    ))?;
    update_term_count(ctx, &tt_ids, taxonomy)?;
    Ok(!before.is_empty())
}

/// wp_delete_object_term_relationships( $object_id, $taxonomy ).
pub fn wp_delete_object_term_relationships<C: RestContext>(
    ctx: &mut C,
    object_id: i64,
    taxonomy: &str,
) -> Result<(), RestError> {
    let prefix = ctx.table_prefix();
    let term_ids: Vec<ObjectTerm> = ctx
        .query_column(&format!(
            "SELECT t.term_id FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id INNER JOIN {prefix}term_relationships AS tr ON tr.term_taxonomy_id = tt.term_taxonomy_id WHERE tt.taxonomy IN ({}) AND tr.object_id IN ({object_id}) ORDER BY t.name ASC",
            quoted(taxonomy.as_bytes())
        ))?
        .iter()
        .map(|id| ObjectTerm::Id(int(id)))
        .collect();
    wp_remove_object_terms(ctx, object_id, &term_ids, taxonomy)?;
    Ok(())
}
