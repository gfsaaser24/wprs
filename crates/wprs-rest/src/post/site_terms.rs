//! wp_set_post_terms( $id, $names, $taxonomy ) by term name for the
//! internal site editor taxonomies (wp_theme, wp_template_part_area):
//! term_exists() then wp_insert_term() for a missing name, then
//! wp_set_object_terms().
use crate::post_writes::model_error;
use crate::{RestContext, RestError, require_unhooked, unsupported};
use wprs_db::Field;

fn quoted(value: &str) -> String {
    let mut out = String::from("X'");
    for byte in value.bytes() {
        out.push_str(&format!("{byte:02x}"));
    }
    out.push('\'');
    out
}

/// The term ID of `name` in the taxonomy, inserting the term when it does
/// not exist. Names are limited to the plain subset whose sanitize_title()
/// slug is the name itself.
pub(crate) fn ensure_term<C: RestContext>(
    ctx: &mut C,
    taxonomy: &str,
    name: &str,
) -> Result<i64, RestError> {
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
    {
        return unsupported("site editor term names outside the plain slug subset");
    }
    for hook in [
        "pre_insert_term",
        "wp_insert_term_data",
        "wp_insert_term_duplicate_term_check",
        "create_term",
        "created_term",
        "saved_term",
        "edit_terms",
        "edited_terms",
        "term_id_filter",
        &format!("create_{taxonomy}"),
        &format!("created_{taxonomy}"),
        &format!("saved_{taxonomy}"),
        &format!("pre_{taxonomy}_name"),
        "pre_term_name",
        "pre_term_slug",
        &format!("pre_{taxonomy}_slug"),
        "get_terms",
        "get_term",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let p = ctx.table_prefix();
    // term_exists(): by slug, then by name.
    for column in ["slug", "name"] {
        let found = ctx.query_column(&format!(
            "SELECT t.term_id FROM {p}terms AS t INNER JOIN {p}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE tt.taxonomy = {} AND t.{column} = {} ORDER BY t.term_id ASC LIMIT 1",
            quoted(taxonomy),
            quoted(name)
        ))?;
        if let Some(id) = found.first() {
            return Ok(String::from_utf8_lossy(id).parse().unwrap_or(0));
        }
    }
    let term_id = ctx
        .insert_row(
            "terms",
            &[
                ("name", Field::text(name)),
                ("slug", Field::text(name)),
                ("term_group", Field::Int(0)),
            ],
        )
        .map_err(model_error)? as i64;
    ctx.insert_row(
        "term_taxonomy",
        &[
            ("term_id", Field::Int(term_id)),
            ("taxonomy", Field::text(taxonomy)),
            ("description", Field::text("")),
            ("parent", Field::Int(0)),
            ("count", Field::Int(0)),
        ],
    )
    .map_err(model_error)?;
    Ok(term_id)
}

/// wp_set_post_terms( $id, array( $name ), $taxonomy ) (replacing).
pub(crate) fn set_post_term<C: RestContext>(
    ctx: &mut C,
    id: i64,
    taxonomy: &str,
    name: &str,
) -> Result<(), RestError> {
    let term = ensure_term(ctx, taxonomy, name)?;
    crate::post_save::set_object_terms(ctx, id, &[term], taxonomy)
}

/// wp_insert_post's tax_input branch: terms are set only when the current
/// user can assign them (the internal taxonomies' assign_terms is edit_posts).
pub(crate) fn tax_input<C: RestContext>(
    ctx: &mut C,
    id: i64,
    taxonomy: &str,
    name: &str,
) -> Result<(), RestError> {
    if crate::can(ctx, b"edit_posts", &[])? {
        set_post_term(ctx, id, taxonomy, name)?;
    }
    Ok(())
}
