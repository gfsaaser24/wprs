//! Term write API from pinned `wp-includes/taxonomy.php`: `wp_insert_term`,
//! `wp_update_term`, `wp_delete_term`, `wp_set_object_terms`,
//! `wp_remove_object_terms`, `wp_delete_object_term_relationships`, the term
//! count updaters and `_split_shared_term`, with every action and filter the
//! PHP functions fire.

use wprs_formatting::{
    deep::{wp_slash, wp_unslash},
    escaping::EscapeContext,
    query_arg::wp_parse_args,
};
use wprs_hooks::{apply_filters, do_action};
use wprs_model::{
    post_api::post_type_exists,
    taxonomy_api::{self as model, TaxonomyObject, TaxonomyRegistry, taxonomy_exists},
};
use wprs_php::{Key, PhpArray, Value};

use crate::{
    QueryContext, QueryError,
    taxonomy_functions::{
        Output, clean_term_cache, get_term, get_term_by, get_terms, is_wp_error, php_empty,
        sanitize_title_save, term_exists, wp_error, wp_get_object_terms, wp_unique_term_slug,
    },
};

/// Request state behind the `static $_deferred` of `wp_update_term_count()` and
/// `wp_defer_term_counting()`.
#[derive(Debug, Default)]
pub struct TermCountState {
    pub defer: bool,
    /// Taxonomy => term_taxonomy_ids, in first-deferred order.
    pub deferred: Vec<(Vec<u8>, Vec<Value>)>,
}

fn put(arr: &mut PhpArray, key: &str, value: Value) {
    arr.insert(Key::from_bytes(key.as_bytes().to_vec()), value);
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn bytes(s: &[u8]) -> Value {
    Value::String(s.to_vec())
}

fn get<'a>(arr: &'a PhpArray, key: &str) -> Option<&'a Value> {
    arr.get_bytes(key.as_bytes())
}

fn list(items: Vec<Value>) -> Value {
    let mut out = PhpArray::new();
    for (i, item) in items.into_iter().enumerate() {
        out.insert(Key::Int(i as i64), item);
    }
    Value::Array(out)
}

fn items(value: &Value) -> Vec<Value> {
    match value {
        Value::Array(a) => a.iter().map(|(_, v)| v.clone()).collect(),
        other => vec![other.clone()],
    }
}

fn first_cell(rows: &[Vec<u8>]) -> i64 {
    rows.first()
        .map_or(0, |b| Value::String(b.clone()).to_int())
}

/// PHP `trim()` with the default character list.
fn php_trim(value: &[u8]) -> &[u8] {
    let is_ws = |c: &u8| matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0b);
    let start = value.iter().position(|c| !is_ws(c)).unwrap_or(value.len());
    let end = value
        .iter()
        .rposition(|c| !is_ws(c))
        .map_or(start, |i| i + 1);
    &value[start..end]
}

fn quote(value: &[u8]) -> Result<String, QueryError> {
    crate::quote(value)
}

/// A `$wpdb->insert()` / `update()` value: `NULL` for null, a quoted string otherwise.
fn sql_value(value: &Value) -> Result<String, QueryError> {
    match value {
        Value::Null => Ok("NULL".to_owned()),
        other => quote(&other.to_string_bytes()),
    }
}

fn column(name: &[u8]) -> Result<String, QueryError> {
    if name.is_empty() || !name.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_') {
        return Err(QueryError::Database);
    }
    Ok(format!("`{}`", String::from_utf8_lossy(name)))
}

/// `$wpdb->insert( $table, $data )`; `None` when MySQL refuses the row.
fn wpdb_insert<C: QueryContext>(
    ctx: &mut C,
    table: &str,
    data: &PhpArray,
) -> Result<Option<i64>, QueryError> {
    let mut columns = Vec::new();
    let mut values = Vec::new();
    for (k, v) in data.iter() {
        let name = match k {
            Key::Int(i) => i.to_string().into_bytes(),
            Key::String(s) => s.clone(),
        };
        let Ok(col) = column(&name) else {
            return Ok(None);
        };
        columns.push(col);
        values.push(sql_value(v)?);
    }
    let prefix = ctx.table_prefix();
    let sql = format!(
        "INSERT INTO {prefix}{table} ({}) VALUES ({})",
        columns.join(", "),
        values.join(", ")
    );
    match ctx.query_execute(&sql) {
        Ok(_) => Ok(Some(first_cell(
            &ctx.query_column("SELECT LAST_INSERT_ID()")?,
        ))),
        Err(_) => Ok(None),
    }
}

/// `$wpdb->update( $table, $data, $where )`.
fn wpdb_update<C: QueryContext>(
    ctx: &mut C,
    table: &str,
    data: &PhpArray,
    where_: &PhpArray,
) -> Result<(), QueryError> {
    let pairs = |arr: &PhpArray, sep: &str| -> Result<String, QueryError> {
        let mut parts = Vec::new();
        for (k, v) in arr.iter() {
            let name = match k {
                Key::Int(i) => i.to_string().into_bytes(),
                Key::String(s) => s.clone(),
            };
            let col = column(&name)?;
            parts.push(match v {
                Value::Null if sep == " AND " => format!("{col} IS NULL"),
                other => format!("{col} = {}", sql_value(other)?),
            });
        }
        Ok(parts.join(sep))
    };
    let prefix = ctx.table_prefix();
    let sql = format!(
        "UPDATE {prefix}{table} SET {} WHERE {}",
        pairs(data, ", ")?,
        pairs(where_, " AND ")?
    );
    let _ = ctx.query_execute(&sql);
    Ok(())
}

fn assoc(pairs: Vec<(&str, Value)>) -> Value {
    let mut arr = PhpArray::new();
    for (k, v) in pairs {
        put(&mut arr, k, v);
    }
    Value::Array(arr)
}

/// `sanitize_title( $title, $fallback_title )`.
fn sanitize_title<C: QueryContext>(
    ctx: &mut C,
    title: &[u8],
    fallback: &Value,
) -> Result<Vec<u8>, QueryError> {
    if title.is_empty() {
        return Ok(fallback.to_string_bytes());
    }
    sanitize_title_save(ctx, title)
}

fn object_prop<'a>(object: &'a Value, name: &str) -> Option<&'a Value> {
    match object {
        Value::Object { properties, .. } => properties.get_bytes(name.as_bytes()),
        _ => None,
    }
}

fn std_class(props: PhpArray) -> Value {
    Value::Object {
        class: "stdClass".to_owned(),
        properties: props,
    }
}

fn row_object(row: &crate::Row) -> Value {
    let mut props = PhpArray::new();
    for (col, val) in row {
        put(
            &mut props,
            col,
            val.clone().map_or(Value::Null, Value::String),
        );
    }
    std_class(props)
}

fn string_eq(a: &Value, b: &Value) -> bool {
    matches!((a, b), (Value::String(x), Value::String(y)) if x == y)
}

/// `wp_update_term_count( $terms, $taxonomy, $do_deferred = false )`.
pub fn wp_update_term_count<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    terms: &Value,
    taxonomy: &[u8],
    do_deferred: bool,
) -> Result<bool, QueryError> {
    if do_deferred {
        let pending: Vec<(Vec<u8>, Vec<Value>)> = match ctx.term_count_state() {
            Some(state) => std::mem::take(&mut state.deferred),
            None => Vec::new(),
        };
        for (tax, ids) in pending {
            wp_update_term_count_now(ctx, reg, &list(ids), &tax)?;
        }
    }
    if php_empty(terms) {
        return Ok(false);
    }
    let terms = items(terms);
    let defer = ctx.term_count_state().is_some_and(|state| state.defer);
    if defer {
        if let Some(state) = ctx.term_count_state() {
            let index = state.deferred.iter().position(|(t, _)| t == taxonomy);
            let index = index.unwrap_or_else(|| {
                state.deferred.push((taxonomy.to_vec(), Vec::new()));
                state.deferred.len() - 1
            });
            let slot = &mut state.deferred[index].1;
            for term in terms {
                let key = term.to_string_bytes();
                if !slot.iter().any(|t| t.to_string_bytes() == key) {
                    slot.push(term);
                }
            }
        }
        return Ok(true);
    }
    wp_update_term_count_now(ctx, reg, &list(terms), taxonomy)
}

/// `wp_update_term_count_now( $terms, $taxonomy )`.
pub fn wp_update_term_count_now<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    terms: &Value,
    taxonomy: &[u8],
) -> Result<bool, QueryError> {
    let ids: Vec<Value> = items(terms)
        .iter()
        .map(|t| Value::Int(t.to_int()))
        .collect();
    let Some(tax) = reg.get(taxonomy).cloned() else {
        return Err(QueryError::Unsupported(
            "wp_update_term_count_now on an unregistered taxonomy",
        ));
    };
    if !php_empty(&tax.update_count_callback) {
        match tax.update_count_callback.to_string_bytes().as_slice() {
            b"_update_post_term_count" => _update_post_term_count(ctx, &list(ids.clone()), &tax)?,
            b"_update_generic_term_count" => {
                crate::taxonomy_functions::_update_generic_term_count(
                    ctx,
                    &list(ids.clone()),
                    &tax,
                )?;
            }
            _ => return Err(QueryError::Unsupported("custom update_count_callback")),
        }
    } else {
        let object_types: Vec<Vec<u8>> = tax
            .object_type
            .iter()
            .map(|t| {
                if t.starts_with(b"attachment:") {
                    b"attachment".to_vec()
                } else {
                    t.clone()
                }
            })
            .collect();
        if object_types.iter().all(|t| post_type_exists(&bytes(t))) {
            _update_post_term_count(ctx, &list(ids.clone()), &tax)?;
        } else {
            crate::taxonomy_functions::_update_generic_term_count(ctx, &list(ids.clone()), &tax)?;
        }
    }
    clean_term_cache(ctx, reg, &list(ids), b"", false, false)?;
    Ok(true)
}

/// `_update_post_term_count( $terms, $taxonomy )`.
pub fn _update_post_term_count<C: QueryContext>(
    ctx: &mut C,
    terms: &Value,
    taxonomy: &TaxonomyObject,
) -> Result<(), QueryError> {
    let mut object_types: Vec<Vec<u8>> = Vec::new();
    for object_type in &taxonomy.object_type {
        let base = object_type
            .split(|c| *c == b':')
            .next()
            .unwrap_or_default()
            .to_vec();
        if !object_types.contains(&base) {
            object_types.push(base);
        }
    }
    let check_attachments = object_types.iter().any(|t| t == b"attachment");
    object_types.retain(|t| t != b"attachment");
    object_types.retain(|t| post_type_exists(&bytes(t)));
    let escape = |values: &[Vec<u8>]| -> String {
        values
            .iter()
            .map(|v| String::from_utf8_lossy(&wprs_db::esc_sql(v)).into_owned())
            .collect::<Vec<_>>()
            .join("', '")
    };
    let statuses = apply_filters(
        ctx,
        "update_post_term_count_statuses",
        list(vec![text("publish")]),
        &[taxonomy.to_value()],
    );
    let statuses: Vec<Vec<u8>> = items(&statuses)
        .iter()
        .map(Value::to_string_bytes)
        .collect();
    let statuses_sql = escape(&statuses);
    let types_sql = escape(&object_types);
    let prefix = ctx.table_prefix();
    for tt_id in items(terms) {
        let tt = tt_id.to_int();
        let mut count = 0i64;
        if check_attachments {
            count += first_cell(&ctx.query_column(&format!(
                "SELECT COUNT(*) FROM {prefix}term_relationships, {prefix}posts p1 WHERE p1.ID = {prefix}term_relationships.object_id AND ( post_status IN ('{statuses_sql}') OR ( post_status = 'inherit' AND post_parent > 0 AND ( SELECT post_status FROM {prefix}posts WHERE ID = p1.post_parent ) IN ('{statuses_sql}') ) ) AND post_type = 'attachment' AND term_taxonomy_id = {tt}"
            ))?);
        }
        if !object_types.is_empty() {
            count += first_cell(&ctx.query_column(&format!(
                "SELECT COUNT(*) FROM {prefix}term_relationships, {prefix}posts WHERE {prefix}posts.ID = {prefix}term_relationships.object_id AND post_status IN ('{statuses_sql}') AND post_type IN ('{types_sql}') AND term_taxonomy_id = {tt}"
            ))?);
        }
        do_action(
            ctx,
            "update_term_count",
            &[tt_id.clone(), bytes(&taxonomy.name), Value::Int(count)],
        );
        do_action(
            ctx,
            "edit_term_taxonomy",
            &[
                tt_id.clone(),
                bytes(&taxonomy.name),
                Value::Array(PhpArray::new()),
            ],
        );
        let _ = ctx.query_execute(&format!(
            "UPDATE {prefix}term_taxonomy SET count = {count} WHERE term_taxonomy_id = {tt}"
        ));
        do_action(
            ctx,
            "edited_term_taxonomy",
            &[tt_id, bytes(&taxonomy.name), Value::Array(PhpArray::new())],
        );
    }
    Ok(())
}

/// `wp_remove_object_terms( $object_id, $terms, $taxonomy )`.
pub fn wp_remove_object_terms<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    object_id: i64,
    terms: &Value,
    taxonomy: &[u8],
) -> Result<Value, QueryError> {
    if !taxonomy_exists(reg, &bytes(taxonomy)) {
        return Ok(wp_error("invalid_taxonomy", "Invalid taxonomy.", None));
    }
    let mut tt_ids = Vec::new();
    for term in items(terms) {
        if php_trim(&term.to_string_bytes()).is_empty() {
            continue;
        }
        let term_info = term_exists(ctx, reg, &term, taxonomy, &Value::Null)?;
        if php_empty(&term_info) && matches!(term, Value::Int(_)) {
            continue;
        }
        if is_wp_error(&term_info) {
            return Ok(term_info);
        }
        let tt = match &term_info {
            Value::Array(a) => get_in(a, "term_taxonomy_id"),
            _ => Value::Null,
        };
        tt_ids.push(tt);
    }
    if tt_ids.is_empty() {
        return Ok(Value::Bool(false));
    }
    let in_tt_ids = tt_ids
        .iter()
        .map(|t| String::from_utf8_lossy(&t.to_string_bytes()).into_owned())
        .collect::<Vec<_>>()
        .join("', '");
    do_action(
        ctx,
        "delete_term_relationships",
        &[Value::Int(object_id), list(tt_ids.clone()), bytes(taxonomy)],
    );
    let prefix = ctx.table_prefix();
    let deleted = ctx
        .query_execute(&format!(
            "DELETE FROM {prefix}term_relationships WHERE object_id = {object_id} AND term_taxonomy_id IN ('{in_tt_ids}')"
        ))
        .unwrap_or(0);
    let group = format!("{}_relationships", String::from_utf8_lossy(taxonomy));
    let _ = ctx.cache().delete(&Value::Int(object_id), group.as_bytes());
    ctx.cache().set_last_changed(b"terms");
    do_action(
        ctx,
        "deleted_term_relationships",
        &[Value::Int(object_id), list(tt_ids.clone()), bytes(taxonomy)],
    );
    wp_update_term_count(ctx, reg, &list(tt_ids), taxonomy, false)?;
    Ok(Value::Bool(deleted > 0))
}

fn get_in(arr: &PhpArray, key: &str) -> Value {
    get(arr, key).cloned().unwrap_or(Value::Null)
}

/// `wp_delete_object_term_relationships( $object_id, $taxonomies )`.
pub fn wp_delete_object_term_relationships<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    object_id: i64,
    taxonomies: &Value,
) -> Result<(), QueryError> {
    for taxonomy in items(taxonomies) {
        let mut args = PhpArray::new();
        put(&mut args, "fields", text("ids"));
        let term_ids = wp_get_object_terms(
            ctx,
            reg,
            &Value::Int(object_id),
            &taxonomy,
            &Value::Array(args),
        )?;
        let Value::Array(term_ids) = term_ids else {
            continue;
        };
        let ints: Vec<Value> = term_ids
            .iter()
            .map(|(_, v)| Value::Int(v.to_int()))
            .collect();
        wp_remove_object_terms(
            ctx,
            reg,
            object_id,
            &list(ints),
            &taxonomy.to_string_bytes(),
        )?;
    }
    Ok(())
}

/// `wp_set_object_terms( $object_id, $terms, $taxonomy, $append = false )`.
pub fn wp_set_object_terms<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    object_id: i64,
    terms_in: &Value,
    taxonomy: &[u8],
    append: bool,
) -> Result<Value, QueryError> {
    if !taxonomy_exists(reg, &bytes(taxonomy)) {
        return Ok(wp_error("invalid_taxonomy", "Invalid taxonomy.", None));
    }
    let terms_value = if php_empty(terms_in) {
        Value::Array(PhpArray::new())
    } else if matches!(terms_in, Value::Array(_)) {
        terms_in.clone()
    } else {
        list(vec![terms_in.clone()])
    };
    let terms: Vec<Value> = items(&terms_value);
    let old_tt_ids = if append {
        Value::Array(PhpArray::new())
    } else {
        let mut args = PhpArray::new();
        put(&mut args, "fields", text("tt_ids"));
        put(&mut args, "orderby", text("none"));
        put(&mut args, "update_term_meta_cache", Value::Bool(false));
        wp_get_object_terms(
            ctx,
            reg,
            &Value::Int(object_id),
            &bytes(taxonomy),
            &Value::Array(args),
        )?
    };
    let mut tt_ids: Vec<Value> = Vec::new();
    let mut new_tt_ids: Vec<Value> = Vec::new();
    let prefix = ctx.table_prefix();
    for term in &terms {
        if php_trim(&term.to_string_bytes()).is_empty() {
            continue;
        }
        let mut term_info = term_exists(ctx, reg, term, taxonomy, &Value::Null)?;
        if php_empty(&term_info) {
            if matches!(term, Value::Int(_)) {
                continue;
            }
            term_info = wp_insert_term(ctx, reg, term, taxonomy, &Value::Array(PhpArray::new()))?;
        }
        if is_wp_error(&term_info) {
            return Ok(term_info);
        }
        let tt_id = match &term_info {
            Value::Array(a) => get_in(a, "term_taxonomy_id"),
            _ => Value::Null,
        };
        tt_ids.push(tt_id.clone());
        let tt = tt_id.to_int();
        let exists = ctx.query_column(&format!(
            "SELECT term_taxonomy_id FROM {prefix}term_relationships WHERE object_id = {object_id} AND term_taxonomy_id = {tt}"
        ))?;
        if first_cell(&exists) != 0 {
            continue;
        }
        do_action(
            ctx,
            "add_term_relationship",
            &[Value::Int(object_id), tt_id.clone(), bytes(taxonomy)],
        );
        let _ = ctx.query_execute(&format!(
            "INSERT INTO {prefix}term_relationships (object_id, term_taxonomy_id) VALUES ({object_id}, {tt})"
        ));
        do_action(
            ctx,
            "added_term_relationship",
            &[Value::Int(object_id), tt_id.clone(), bytes(taxonomy)],
        );
        new_tt_ids.push(tt_id);
    }
    if !new_tt_ids.is_empty() {
        wp_update_term_count(ctx, reg, &list(new_tt_ids), taxonomy, false)?;
    }
    if !append {
        let old: Vec<Value> = items(&old_tt_ids);
        let delete_tt_ids: Vec<Value> = if matches!(old_tt_ids, Value::Array(_)) {
            old.into_iter()
                .filter(|o| {
                    !tt_ids
                        .iter()
                        .any(|t| t.to_string_bytes() == o.to_string_bytes())
                })
                .collect()
        } else {
            Vec::new()
        };
        if !delete_tt_ids.is_empty() {
            let in_delete = delete_tt_ids
                .iter()
                .map(|t| String::from_utf8_lossy(&t.to_string_bytes()).into_owned())
                .collect::<Vec<_>>()
                .join("', '");
            let delete_term_ids: Vec<Value> = ctx
                .query_column(&format!(
                    "SELECT tt.term_id FROM {prefix}term_taxonomy AS tt WHERE tt.taxonomy = {} AND tt.term_taxonomy_id IN ('{in_delete}')",
                    quote(taxonomy)?
                ))?
                .iter()
                .map(|b| Value::Int(Value::String(b.clone()).to_int()))
                .collect();
            let remove =
                wp_remove_object_terms(ctx, reg, object_id, &list(delete_term_ids), taxonomy)?;
            if is_wp_error(&remove) {
                return Ok(remove);
            }
        }
    }
    let sort = reg.get(taxonomy).is_some_and(|t| !php_empty(&t.sort));
    if !append && sort {
        let mut args = PhpArray::new();
        put(&mut args, "fields", text("tt_ids"));
        put(&mut args, "update_term_meta_cache", Value::Bool(false));
        let final_tt_ids = items(&wp_get_object_terms(
            ctx,
            reg,
            &Value::Int(object_id),
            &bytes(taxonomy),
            &Value::Array(args),
        )?);
        let mut values = Vec::new();
        let mut term_order = 0;
        for tt_id in &tt_ids {
            let tt = tt_id.to_int();
            if final_tt_ids
                .iter()
                .any(|f| matches!(f, Value::Int(i) if *i == tt))
            {
                term_order += 1;
                values.push(format!("({object_id}, {tt}, {term_order})"));
            }
        }
        if !values.is_empty() {
            let sql = format!(
                "INSERT INTO {prefix}term_relationships (object_id, term_taxonomy_id, term_order) VALUES {} ON DUPLICATE KEY UPDATE term_order = VALUES(term_order)",
                values.join(",")
            );
            if ctx.query_execute(&sql).is_err() {
                return Ok(wp_error(
                    "db_insert_error",
                    "Could not insert term relationship into the database.",
                    Some(text("")),
                ));
            }
        }
    }
    let group = format!("{}_relationships", String::from_utf8_lossy(taxonomy));
    let _ = ctx.cache().delete(&Value::Int(object_id), group.as_bytes());
    ctx.cache().set_last_changed(b"terms");
    do_action(
        ctx,
        "set_object_terms",
        &[
            Value::Int(object_id),
            terms_value,
            list(tt_ids.clone()),
            bytes(taxonomy),
            Value::Bool(append),
            old_tt_ids,
        ],
    );
    Ok(list(tt_ids))
}

/// `wp_add_object_terms( $object_id, $terms, $taxonomy )`.
pub fn wp_add_object_terms<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    object_id: i64,
    terms: &Value,
    taxonomy: &[u8],
) -> Result<Value, QueryError> {
    wp_set_object_terms(ctx, reg, object_id, terms, taxonomy, true)
}

/// `wp_insert_term( $term, $taxonomy, $args = array() )`.
pub fn wp_insert_term<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    term: &Value,
    taxonomy: &[u8],
    args_in: &Value,
) -> Result<Value, QueryError> {
    if !taxonomy_exists(reg, &bytes(taxonomy)) {
        return Ok(wp_error("invalid_taxonomy", "Invalid taxonomy.", None));
    }
    let term = apply_filters(
        ctx,
        "pre_insert_term",
        term.clone(),
        &[bytes(taxonomy), args_in.clone()],
    );
    if is_wp_error(&term) {
        return Ok(term);
    }
    if matches!(term, Value::Int(0)) {
        return Ok(wp_error("invalid_term_id", "Invalid term ID.", None));
    }
    if php_trim(&term.to_string_bytes()).is_empty() {
        return Ok(wp_error(
            "empty_term_name",
            "A name is required for this term.",
            None,
        ));
    }
    let mut defaults = PhpArray::new();
    put(&mut defaults, "alias_of", text(""));
    put(&mut defaults, "description", text(""));
    put(&mut defaults, "parent", Value::Int(0));
    put(&mut defaults, "slug", text(""));
    let mut args = wp_parse_args(ctx, args_in, &Value::Array(defaults));
    let parent_arg = get_in(&args, "parent");
    if parent_arg.to_int() > 0 {
        let exists = term_exists(
            ctx,
            reg,
            &Value::Int(parent_arg.to_int()),
            b"",
            &Value::Null,
        )?;
        if php_empty(&exists) {
            return Ok(wp_error(
                "missing_parent",
                "Parent term does not exist.",
                None,
            ));
        }
    }
    put(&mut args, "name", term.clone());
    put(&mut args, "taxonomy", bytes(taxonomy));
    let description = get_in(&args, "description").to_string_bytes();
    put(&mut args, "description", bytes(&description));
    let sanitized = model::sanitize_term(ctx, Value::Array(args), taxonomy, b"db")?;
    let Value::Array(args) = sanitized else {
        return Ok(wp_error("invalid_term_name", "Invalid term name.", None));
    };
    let name = wp_unslash(get_in(&args, "name"));
    let description = wp_unslash(get_in(&args, "description"));
    let parent = get_in(&args, "parent").to_int();
    if matches!(&name, Value::String(s) if s.is_empty()) {
        return Ok(wp_error("invalid_term_name", "Invalid term name.", None));
    }
    let slug_provided = !php_empty(&get_in(&args, "slug"));
    let mut slug = if slug_provided {
        get_in(&args, "slug")
    } else {
        Value::String(sanitize_title(ctx, &name.to_string_bytes(), &text(""))?)
    };
    let mut term_group = Value::Int(0);
    let alias_of = get_in(&args, "alias_of");
    if alias_of.to_bool() {
        let alias = get_term_by(
            ctx,
            reg,
            b"slug",
            &alias_of,
            taxonomy,
            Output::Object,
            b"raw",
        )?;
        match (
            object_prop(&alias, "term_group"),
            object_prop(&alias, "term_id"),
        ) {
            (Some(group), _) if !php_empty(group) => term_group = group.clone(),
            (_, Some(id)) if !php_empty(id) => {
                let prefix = ctx.table_prefix();
                let max = first_cell(
                    &ctx.query_column(&format!("SELECT MAX(term_group) FROM {prefix}terms"))?,
                );
                term_group = Value::Int(max + 1);
                let mut update = PhpArray::new();
                put(&mut update, "term_group", term_group.clone());
                wp_update_term(ctx, reg, id.to_int(), taxonomy, &Value::Array(update))?;
            }
            _ => {}
        }
    }
    let mut query = PhpArray::new();
    put(&mut query, "taxonomy", bytes(taxonomy));
    put(&mut query, "name", name.clone());
    put(&mut query, "hide_empty", Value::Bool(false));
    put(&mut query, "parent", get_in(&args, "parent"));
    put(&mut query, "update_term_meta_cache", Value::Bool(false));
    let name_matches = get_terms(ctx, reg, &Value::Array(query), &text(""))?;
    let mut name_match: Option<Value> = None;
    if let Value::Array(matches) = &name_matches {
        let lower_name = name.to_string_bytes().to_ascii_lowercase();
        for (_, candidate) in matches.iter() {
            let candidate_name = object_prop(candidate, "name")
                .map(Value::to_string_bytes)
                .unwrap_or_default();
            if candidate_name.to_ascii_lowercase() == lower_name {
                name_match = Some(candidate.clone());
                break;
            }
        }
    }
    if let Some(name_match) = name_match {
        let slug_match = get_term_by(ctx, reg, b"slug", &slug, taxonomy, Output::Object, b"raw")?;
        let slug_match_found = !php_empty(&slug_match);
        let match_slug = object_prop(&name_match, "slug")
            .cloned()
            .unwrap_or(Value::Null);
        if !slug_provided || string_eq(&match_slug, &slug) || slug_match_found {
            if model::is_taxonomy_hierarchical(reg, &bytes(taxonomy)) {
                let mut query = PhpArray::new();
                put(&mut query, "taxonomy", bytes(taxonomy));
                put(&mut query, "get", text("all"));
                put(&mut query, "parent", Value::Int(parent));
                put(&mut query, "update_term_meta_cache", Value::Bool(false));
                let siblings = get_terms(ctx, reg, &Value::Array(query), &text(""))?;
                let (mut names, mut slugs) = (Vec::new(), Vec::new());
                if let Value::Array(siblings) = &siblings {
                    for (_, sibling) in siblings.iter() {
                        names.push(object_prop(sibling, "name").cloned().unwrap_or(Value::Null));
                        slugs.push(object_prop(sibling, "slug").cloned().unwrap_or(Value::Null));
                    }
                }
                let mut existing: Option<Value> = None;
                if (!slug_provided || string_eq(&match_slug, &slug))
                    && names.iter().any(|n| string_eq(n, &name))
                {
                    existing = Some(name_match.clone());
                } else if slug_match_found && slugs.iter().any(|s| string_eq(s, &slug)) {
                    existing = Some(slug_match.clone());
                }
                if let Some(existing) = existing {
                    return Ok(wp_error(
                        "term_exists",
                        "A term with the name provided already exists with this parent.",
                        object_prop(&existing, "term_id").cloned(),
                    ));
                }
            } else {
                return Ok(wp_error(
                    "term_exists",
                    "A term with the name provided already exists in this taxonomy.",
                    object_prop(&name_match, "term_id").cloned(),
                ));
            }
        }
    }
    let slug_bytes =
        wp_unique_term_slug(ctx, reg, &slug.to_string_bytes(), &std_class(args.clone()))?;
    slug = Value::String(slug_bytes);
    let mut data = PhpArray::new();
    put(&mut data, "name", name.clone());
    put(&mut data, "slug", slug.clone());
    put(&mut data, "term_group", term_group);
    let data = apply_filters(
        ctx,
        "wp_insert_term_data",
        Value::Array(data),
        &[bytes(taxonomy), Value::Array(args.clone())],
    );
    let Value::Array(data) = data else {
        return Ok(wp_error(
            "db_insert_error",
            "Could not insert term into the database.",
            Some(text("")),
        ));
    };
    let Some(term_id) = wpdb_insert(ctx, "terms", &data)? else {
        return Ok(wp_error(
            "db_insert_error",
            "Could not insert term into the database.",
            Some(text("")),
        ));
    };
    if php_empty(&slug) {
        let new_slug = sanitize_title(ctx, &slug.to_string_bytes(), &Value::Int(term_id))?;
        do_action(
            ctx,
            "edit_terms",
            &[
                Value::Int(term_id),
                bytes(taxonomy),
                Value::Array(args.clone()),
            ],
        );
        let mut set = PhpArray::new();
        put(&mut set, "slug", Value::String(new_slug.clone()));
        let mut at = PhpArray::new();
        put(&mut at, "term_id", Value::Int(term_id));
        wpdb_update(ctx, "terms", &set, &at)?;
        slug = Value::String(new_slug);
        do_action(
            ctx,
            "edited_terms",
            &[
                Value::Int(term_id),
                bytes(taxonomy),
                Value::Array(args.clone()),
            ],
        );
    }
    let prefix = ctx.table_prefix();
    let tt_rows = ctx.query_column(&format!(
        "SELECT tt.term_taxonomy_id FROM {prefix}term_taxonomy AS tt INNER JOIN {prefix}terms AS t ON tt.term_id = t.term_id WHERE tt.taxonomy = {} AND t.term_id = {term_id}",
        quote(taxonomy)?
    ))?;
    if let Some(tt) = tt_rows.first()
        && !tt.is_empty()
        && tt != b"0"
    {
        return Ok(assoc(vec![
            ("term_id", Value::Int(term_id)),
            ("term_taxonomy_id", bytes(tt)),
        ]));
    }
    let mut tt_data = PhpArray::new();
    put(&mut tt_data, "term_id", Value::Int(term_id));
    put(&mut tt_data, "taxonomy", bytes(taxonomy));
    put(&mut tt_data, "description", description);
    put(&mut tt_data, "parent", Value::Int(parent));
    put(&mut tt_data, "count", Value::Int(0));
    let Some(tt_id) = wpdb_insert(ctx, "term_taxonomy", &tt_data)? else {
        return Ok(wp_error(
            "db_insert_error",
            "Could not insert term taxonomy into the database.",
            Some(text("")),
        ));
    };
    let duplicate = ctx.query_rows(&format!(
        "SELECT t.term_id, t.slug, tt.term_taxonomy_id, tt.taxonomy FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON ( tt.term_id = t.term_id ) WHERE t.slug = {} AND tt.parent = {parent} AND tt.taxonomy = {} AND t.term_id < {term_id} AND tt.term_taxonomy_id != {tt_id}",
        quote(&slug.to_string_bytes())?,
        quote(taxonomy)?
    ))?;
    let duplicate_term = duplicate.first().map_or(Value::Null, row_object);
    let duplicate_term = apply_filters(
        ctx,
        "wp_insert_term_duplicate_term_check",
        duplicate_term,
        &[
            term.clone(),
            bytes(taxonomy),
            Value::Array(args.clone()),
            Value::Int(tt_id),
        ],
    );
    if !php_empty(&duplicate_term) {
        let _ = ctx.query_execute(&format!(
            "DELETE FROM {prefix}terms WHERE term_id = {term_id}"
        ));
        let _ = ctx.query_execute(&format!(
            "DELETE FROM {prefix}term_taxonomy WHERE term_taxonomy_id = {tt_id}"
        ));
        let dup_term_id = object_prop(&duplicate_term, "term_id").map_or(0, Value::to_int);
        let dup_tt_id = object_prop(&duplicate_term, "term_taxonomy_id").map_or(0, Value::to_int);
        clean_term_cache(ctx, reg, &Value::Int(dup_term_id), taxonomy, true, false)?;
        return Ok(assoc(vec![
            ("term_id", Value::Int(dup_term_id)),
            ("term_taxonomy_id", Value::Int(dup_tt_id)),
        ]));
    }
    let tax_name = String::from_utf8_lossy(taxonomy).into_owned();
    let args_value = Value::Array(args);
    do_action(
        ctx,
        "create_term",
        &[
            Value::Int(term_id),
            Value::Int(tt_id),
            bytes(taxonomy),
            args_value.clone(),
        ],
    );
    do_action(
        ctx,
        &format!("create_{tax_name}"),
        &[Value::Int(term_id), Value::Int(tt_id), args_value.clone()],
    );
    let filtered = apply_filters(
        ctx,
        "term_id_filter",
        Value::Int(term_id),
        &[Value::Int(tt_id), args_value.clone()],
    );
    clean_term_cache(ctx, reg, &filtered, taxonomy, true, false)?;
    do_action(
        ctx,
        "created_term",
        &[
            filtered.clone(),
            Value::Int(tt_id),
            bytes(taxonomy),
            args_value.clone(),
        ],
    );
    do_action(
        ctx,
        &format!("created_{tax_name}"),
        &[filtered.clone(), Value::Int(tt_id), args_value.clone()],
    );
    do_action(
        ctx,
        "saved_term",
        &[
            filtered.clone(),
            Value::Int(tt_id),
            bytes(taxonomy),
            Value::Bool(false),
            args_value.clone(),
        ],
    );
    do_action(
        ctx,
        &format!("saved_{tax_name}"),
        &[
            filtered.clone(),
            Value::Int(tt_id),
            Value::Bool(false),
            args_value,
        ],
    );
    Ok(assoc(vec![
        ("term_id", filtered),
        ("term_taxonomy_id", Value::Int(tt_id)),
    ]))
}

/// `wp_update_term( $term_id, $taxonomy, $args = array() )`.
pub fn wp_update_term<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    term_id: i64,
    taxonomy: &[u8],
    args_in: &Value,
) -> Result<Value, QueryError> {
    if !taxonomy_exists(reg, &bytes(taxonomy)) {
        return Ok(wp_error("invalid_taxonomy", "Invalid taxonomy.", None));
    }
    let mut term_id = term_id;
    let term = get_term(
        ctx,
        reg,
        &Value::Int(term_id),
        taxonomy,
        Output::Object,
        b"raw",
    )?;
    if is_wp_error(&term) {
        return Ok(term);
    }
    if php_empty(&term) {
        return Ok(wp_error("invalid_term", "Empty Term.", None));
    }
    let data = model::wp_term_get_property(ctx, &term, b"data")?;
    let term_array = match &data {
        Value::Object { properties, .. } => properties.clone(),
        _ => PhpArray::new(),
    };
    let term_array = match wp_slash(Value::Array(term_array.clone())) {
        Value::Array(a) => a,
        _ => term_array,
    };
    let mut merged = term_array.clone();
    if let Value::Array(extra) = args_in {
        for (k, v) in extra.iter() {
            merged.insert(k.clone(), v.clone());
        }
    }
    let mut defaults = PhpArray::new();
    put(&mut defaults, "alias_of", text(""));
    put(&mut defaults, "description", text(""));
    put(&mut defaults, "parent", Value::Int(0));
    put(&mut defaults, "slug", text(""));
    let args = wp_parse_args(ctx, &Value::Array(merged), &Value::Array(defaults));
    let sanitized = model::sanitize_term(ctx, Value::Array(args), taxonomy, b"db")?;
    let Value::Array(args) = sanitized else {
        return Ok(wp_error(
            "empty_term_name",
            "A name is required for this term.",
            None,
        ));
    };
    let mut parsed_args = args.clone();
    let name = wp_unslash(get_in(&args, "name"));
    let description = wp_unslash(get_in(&args, "description"));
    put(&mut parsed_args, "name", name.clone());
    put(&mut parsed_args, "description", description.clone());
    if php_trim(&name.to_string_bytes()).is_empty() {
        return Ok(wp_error(
            "empty_term_name",
            "A name is required for this term.",
            None,
        ));
    }
    if get_in(&parsed_args, "parent").to_int() > 0 {
        let exists = term_exists(
            ctx,
            reg,
            &Value::Int(get_in(&parsed_args, "parent").to_int()),
            b"",
            &Value::Null,
        )?;
        if php_empty(&exists) {
            return Ok(wp_error(
                "missing_parent",
                "Parent term does not exist.",
                None,
            ));
        }
    }
    let mut empty_slug = false;
    let mut slug = if php_empty(&get_in(&args, "slug")) {
        empty_slug = true;
        Value::String(sanitize_title(ctx, &name.to_string_bytes(), &text(""))?)
    } else {
        get_in(&args, "slug")
    };
    put(&mut parsed_args, "slug", slug.clone());
    let mut term_group = get(&parsed_args, "term_group")
        .cloned()
        .unwrap_or(Value::Int(0));
    let alias_of = get_in(&args, "alias_of");
    if alias_of.to_bool() {
        let alias = get_term_by(
            ctx,
            reg,
            b"slug",
            &alias_of,
            taxonomy,
            Output::Object,
            b"raw",
        )?;
        match (
            object_prop(&alias, "term_group"),
            object_prop(&alias, "term_id"),
        ) {
            (Some(group), _) if !php_empty(group) => term_group = group.clone(),
            (_, Some(id)) if !php_empty(id) => {
                let prefix = ctx.table_prefix();
                let max = first_cell(
                    &ctx.query_column(&format!("SELECT MAX(term_group) FROM {prefix}terms"))?,
                );
                term_group = Value::Int(max + 1);
                let mut update = PhpArray::new();
                put(&mut update, "term_group", term_group.clone());
                wp_update_term(ctx, reg, id.to_int(), taxonomy, &Value::Array(update))?;
            }
            _ => {}
        }
        put(&mut parsed_args, "term_group", term_group.clone());
    }
    let parent = apply_filters(
        ctx,
        "wp_update_term_parent",
        get_in(&args, "parent"),
        &[
            Value::Int(term_id),
            bytes(taxonomy),
            Value::Array(parsed_args.clone()),
            Value::Array(args.clone()),
        ],
    )
    .to_int();
    let duplicate = get_term_by(ctx, reg, b"slug", &slug, taxonomy, Output::Object, b"raw")?;
    if !php_empty(&duplicate)
        && object_prop(&duplicate, "term_id").is_some_and(|d| *d != Value::Int(term_id))
    {
        if empty_slug || parent != get_in(&term_array, "parent").to_int() {
            slug = Value::String(wp_unique_term_slug(
                ctx,
                reg,
                &slug.to_string_bytes(),
                &std_class(args.clone()),
            )?);
        } else {
            return Ok(wp_error(
                "duplicate_term_slug",
                &format!(
                    "The slug &#8220;{}&#8221; is already in use by another term.",
                    String::from_utf8_lossy(&slug.to_string_bytes())
                ),
                None,
            ));
        }
    }
    let prefix = ctx.table_prefix();
    let tt_id = first_cell(&ctx.query_column(&format!(
        "SELECT tt.term_taxonomy_id FROM {prefix}term_taxonomy AS tt INNER JOIN {prefix}terms AS t ON tt.term_id = t.term_id WHERE tt.taxonomy = {} AND t.term_id = {term_id}",
        quote(taxonomy)?
    ))?);
    let split = _split_shared_term(ctx, reg, &Value::Int(term_id), &Value::Int(tt_id), true)?;
    if !is_wp_error(&split) {
        term_id = split.to_int();
    }
    let args_value = Value::Array(args.clone());
    do_action(
        ctx,
        "edit_terms",
        &[Value::Int(term_id), bytes(taxonomy), args_value.clone()],
    );
    let mut data = PhpArray::new();
    put(&mut data, "name", name.clone());
    put(&mut data, "slug", slug.clone());
    put(&mut data, "term_group", term_group);
    let data = apply_filters(
        ctx,
        "wp_update_term_data",
        Value::Array(data),
        &[Value::Int(term_id), bytes(taxonomy), args_value.clone()],
    );
    let mut at = PhpArray::new();
    put(&mut at, "term_id", Value::Int(term_id));
    if let Value::Array(data) = &data {
        wpdb_update(ctx, "terms", data, &at)?;
    }
    if php_empty(&slug) {
        let new_slug = sanitize_title(ctx, &slug.to_string_bytes(), &Value::Int(term_id))?;
        let mut set = PhpArray::new();
        put(&mut set, "slug", Value::String(new_slug));
        wpdb_update(ctx, "terms", &set, &at)?;
    }
    do_action(
        ctx,
        "edited_terms",
        &[Value::Int(term_id), bytes(taxonomy), args_value.clone()],
    );
    do_action(
        ctx,
        "edit_term_taxonomy",
        &[Value::Int(tt_id), bytes(taxonomy), args_value.clone()],
    );
    let mut tt_set = PhpArray::new();
    put(&mut tt_set, "term_id", Value::Int(term_id));
    put(&mut tt_set, "taxonomy", bytes(taxonomy));
    put(&mut tt_set, "description", description);
    put(&mut tt_set, "parent", Value::Int(parent));
    let mut tt_at = PhpArray::new();
    put(&mut tt_at, "term_taxonomy_id", Value::Int(tt_id));
    wpdb_update(ctx, "term_taxonomy", &tt_set, &tt_at)?;
    do_action(
        ctx,
        "edited_term_taxonomy",
        &[Value::Int(tt_id), bytes(taxonomy), args_value.clone()],
    );
    let tax_name = String::from_utf8_lossy(taxonomy).into_owned();
    do_action(
        ctx,
        "edit_term",
        &[
            Value::Int(term_id),
            Value::Int(tt_id),
            bytes(taxonomy),
            args_value.clone(),
        ],
    );
    do_action(
        ctx,
        &format!("edit_{tax_name}"),
        &[Value::Int(term_id), Value::Int(tt_id), args_value.clone()],
    );
    let filtered = apply_filters(
        ctx,
        "term_id_filter",
        Value::Int(term_id),
        &[Value::Int(tt_id), args_value.clone()],
    );
    clean_term_cache(ctx, reg, &filtered, taxonomy, true, false)?;
    do_action(
        ctx,
        "edited_term",
        &[
            filtered.clone(),
            Value::Int(tt_id),
            bytes(taxonomy),
            args_value.clone(),
        ],
    );
    do_action(
        ctx,
        &format!("edited_{tax_name}"),
        &[filtered.clone(), Value::Int(tt_id), args_value.clone()],
    );
    do_action(
        ctx,
        "saved_term",
        &[
            filtered.clone(),
            Value::Int(tt_id),
            bytes(taxonomy),
            Value::Bool(true),
            args_value.clone(),
        ],
    );
    do_action(
        ctx,
        &format!("saved_{tax_name}"),
        &[
            filtered.clone(),
            Value::Int(tt_id),
            Value::Bool(true),
            args_value,
        ],
    );
    Ok(assoc(vec![
        ("term_id", filtered),
        ("term_taxonomy_id", Value::Int(tt_id)),
    ]))
}

/// `clean_object_term_cache( $object_ids, $object_type )`.
fn clean_object_term_cache<C: QueryContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    object_ids: &Value,
    object_type: &[u8],
) {
    let ids = items(object_ids);
    let taxonomies = model::get_object_taxonomies(reg, &bytes(object_type), b"names");
    for (_, taxonomy) in taxonomies.iter() {
        let group = format!(
            "{}_relationships",
            String::from_utf8_lossy(&taxonomy.to_string_bytes())
        );
        for id in &ids {
            let _ = ctx.cache().delete(id, group.as_bytes());
        }
    }
    ctx.cache().set_last_changed(b"terms");
    do_action(
        ctx,
        "clean_object_term_cache",
        &[list(ids), bytes(object_type)],
    );
}

/// `delete_metadata_by_mid( 'term', $meta_id )`.
fn delete_term_metadata_by_mid<C: QueryContext>(
    ctx: &mut C,
    meta_id: i64,
) -> Result<bool, QueryError> {
    if meta_id <= 0 {
        return Ok(false);
    }
    let check = apply_filters(
        ctx,
        "delete_term_metadata_by_mid",
        Value::Null,
        &[Value::Int(meta_id)],
    );
    if !matches!(check, Value::Null) {
        return Ok(check.to_bool());
    }
    let prefix = ctx.table_prefix();
    let rows = ctx.query_rows(&format!(
        "SELECT * FROM {prefix}termmeta WHERE meta_id = {meta_id}"
    ))?;
    let filtered = apply_filters(
        ctx,
        "get_term_metadata_by_mid",
        Value::Null,
        &[Value::Int(meta_id)],
    );
    let meta = if matches!(filtered, Value::Null) {
        rows.first().map(row_object)
    } else {
        Some(filtered)
    };
    let Some(meta) = meta else {
        return Ok(false);
    };
    let object_id = object_prop(&meta, "term_id").map_or(0, Value::to_int);
    let meta_key = object_prop(&meta, "meta_key")
        .cloned()
        .unwrap_or(Value::Null);
    let meta_value = object_prop(&meta, "meta_value")
        .map(wprs_php::functions_php::maybe_unserialize)
        .unwrap_or(Value::Null);
    let ids = list(vec![Value::Int(meta_id)]);
    do_action(
        ctx,
        "delete_term_meta",
        &[
            ids.clone(),
            Value::Int(object_id),
            meta_key.clone(),
            meta_value.clone(),
        ],
    );
    let result = ctx
        .query_execute(&format!(
            "DELETE FROM {prefix}termmeta WHERE meta_id = {meta_id}"
        ))
        .unwrap_or(0)
        > 0;
    let _ = ctx.cache().delete(&Value::Int(object_id), b"term_meta");
    do_action(
        ctx,
        "deleted_term_meta",
        &[ids, Value::Int(object_id), meta_key, meta_value],
    );
    Ok(result)
}

/// `wp_delete_term( $term, $taxonomy, $args = array() )`.
pub fn wp_delete_term<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    term: i64,
    taxonomy: &[u8],
    args_in: &Value,
) -> Result<Value, QueryError> {
    let ids = term_exists(ctx, reg, &Value::Int(term), taxonomy, &Value::Null)?;
    if php_empty(&ids) {
        return Ok(Value::Bool(false));
    }
    if is_wp_error(&ids) {
        return Ok(ids);
    }
    let tt_id_value = match &ids {
        Value::Array(a) => get_in(a, "term_taxonomy_id"),
        _ => Value::Null,
    };
    let tt_id = tt_id_value.to_int();
    let mut defaults = PhpArray::new();
    if taxonomy == b"category" {
        let default = wprs_options::get(ctx, "default_category", None)?.to_int();
        put(&mut defaults, "default", Value::Int(default));
        if default == term {
            return Ok(Value::Int(0));
        }
    }
    if reg
        .get(taxonomy)
        .is_some_and(|t| !php_empty(&t.default_term))
    {
        let option = format!("default_term_{}", String::from_utf8_lossy(taxonomy));
        let default = wprs_options::get(ctx, &option, None)?.to_int();
        put(&mut defaults, "default", Value::Int(default));
        if default == term {
            return Ok(Value::Int(0));
        }
    }
    let args = wp_parse_args(ctx, args_in, &Value::Array(defaults));
    let mut default: Option<i64> = None;
    if let Some(d) = get(&args, "default") {
        let candidate = d.to_int();
        let exists = term_exists(ctx, reg, &Value::Int(candidate), taxonomy, &Value::Null)?;
        if !php_empty(&exists) {
            default = Some(candidate);
        }
    }
    let force_default = get(&args, "force_default").cloned();
    do_action(ctx, "pre_delete_term", &[Value::Int(term), bytes(taxonomy)]);
    let prefix = ctx.table_prefix();
    if model::is_taxonomy_hierarchical(reg, &bytes(taxonomy)) {
        let term_obj = get_term(
            ctx,
            reg,
            &Value::Int(term),
            taxonomy,
            Output::Object,
            b"raw",
        )?;
        if is_wp_error(&term_obj) {
            return Ok(term_obj);
        }
        let parent = object_prop(&term_obj, "parent")
            .cloned()
            .unwrap_or(Value::Null);
        let obj_term_id = object_prop(&term_obj, "term_id").map_or(0, Value::to_int);
        let edit_rows = ctx.query_rows(&format!(
            "SELECT term_id, term_taxonomy_id FROM {prefix}term_taxonomy WHERE `parent` = {obj_term_id}"
        ))?;
        let field = |row: &crate::Row, name: &str| {
            row.iter()
                .find(|(n, _)| n == name)
                .and_then(|(_, v)| v.clone())
                .map_or(Value::Null, Value::String)
        };
        let edit_tt_ids: Vec<Value> = edit_rows
            .iter()
            .map(|r| field(r, "term_taxonomy_id"))
            .collect();
        do_action(ctx, "edit_term_taxonomies", &[list(edit_tt_ids.clone())]);
        let mut set = PhpArray::new();
        put(&mut set, "parent", parent);
        let mut at = PhpArray::new();
        put(&mut at, "parent", Value::Int(obj_term_id));
        put(&mut at, "taxonomy", bytes(taxonomy));
        wpdb_update(ctx, "term_taxonomy", &set, &at)?;
        let edit_term_ids: Vec<Value> = edit_rows.iter().map(|r| field(r, "term_id")).collect();
        clean_term_cache(ctx, reg, &list(edit_term_ids), taxonomy, true, false)?;
        do_action(ctx, "edited_term_taxonomies", &[list(edit_tt_ids)]);
    }
    let deleted_term = get_term(
        ctx,
        reg,
        &Value::Int(term),
        taxonomy,
        Output::Object,
        b"raw",
    )?;
    let object_ids: Vec<Value> = ctx
        .query_column(&format!(
            "SELECT object_id FROM {prefix}term_relationships WHERE term_taxonomy_id = {tt_id}"
        ))?
        .into_iter()
        .map(Value::String)
        .collect();
    for object_id in &object_ids {
        let oid = object_id.to_int();
        let Some(default) = default else {
            wp_remove_object_terms(ctx, reg, oid, &Value::Int(term), taxonomy)?;
            continue;
        };
        let mut query = PhpArray::new();
        put(&mut query, "fields", text("ids"));
        put(&mut query, "orderby", text("none"));
        let current =
            wp_get_object_terms(ctx, reg, object_id, &bytes(taxonomy), &Value::Array(query))?;
        let current_arr = match &current {
            Value::Array(a) => a.clone(),
            _ => PhpArray::new(),
        };
        let new_terms: Value = if current_arr.iter().count() == 1 {
            list(vec![Value::Int(default)])
        } else {
            let mut kept = PhpArray::new();
            for (k, v) in current_arr.iter() {
                if v.to_int() != term {
                    kept.insert(k.clone(), v.clone());
                }
            }
            if force_default.as_ref().is_some_and(Value::to_bool) {
                // array_merge( $terms, array( $default ) ) renumbers the keys.
                let mut merged: Vec<Value> = kept.iter().map(|(_, v)| v.clone()).collect();
                merged.push(Value::Int(default));
                list(merged)
            } else {
                Value::Array(kept)
            }
        };
        // array_map( 'intval', $terms ) keeps the keys.
        let ints = match new_terms {
            Value::Array(a) => {
                let mut out = PhpArray::new();
                for (k, v) in a.iter() {
                    out.insert(k.clone(), Value::Int(v.to_int()));
                }
                Value::Array(out)
            }
            other => other,
        };
        wp_set_object_terms(ctx, reg, oid, &ints, taxonomy, false)?;
    }
    if let Some(tax_object) = reg.get(taxonomy) {
        for object_type in tax_object.object_type.clone() {
            clean_object_term_cache(ctx, reg, &list(object_ids.clone()), &object_type);
        }
    }
    let meta_ids = ctx.query_column(&format!(
        "SELECT meta_id FROM {prefix}termmeta WHERE term_id = {term} "
    ))?;
    for mid in meta_ids {
        delete_term_metadata_by_mid(ctx, Value::String(mid).to_int())?;
    }
    do_action(
        ctx,
        "delete_term_taxonomy",
        std::slice::from_ref(&tt_id_value),
    );
    let _ = ctx.query_execute(&format!(
        "DELETE FROM {prefix}term_taxonomy WHERE term_taxonomy_id = {tt_id}"
    ));
    do_action(
        ctx,
        "deleted_term_taxonomy",
        std::slice::from_ref(&tt_id_value),
    );
    let remaining = first_cell(&ctx.query_column(&format!(
        "SELECT COUNT(*) FROM {prefix}term_taxonomy WHERE term_id = {term}"
    ))?);
    if remaining == 0 {
        let _ = ctx.query_execute(&format!("DELETE FROM {prefix}terms WHERE term_id = {term}"));
    }
    clean_term_cache(ctx, reg, &Value::Int(term), taxonomy, true, false)?;
    let tax_name = String::from_utf8_lossy(taxonomy).into_owned();
    let object_ids_value = list(object_ids);
    do_action(
        ctx,
        "delete_term",
        &[
            Value::Int(term),
            tt_id_value.clone(),
            bytes(taxonomy),
            deleted_term.clone(),
            object_ids_value.clone(),
        ],
    );
    do_action(
        ctx,
        &format!("delete_{tax_name}"),
        &[
            Value::Int(term),
            tt_id_value,
            deleted_term,
            object_ids_value,
        ],
    );
    Ok(Value::Bool(true))
}

/// `wp_delete_category( $cat_id )`.
pub fn wp_delete_category<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    cat_id: i64,
) -> Result<Value, QueryError> {
    wp_delete_term(
        ctx,
        reg,
        cat_id,
        b"category",
        &Value::Array(PhpArray::new()),
    )
}

/// `wp_check_term_hierarchy_for_loops( $parent_term, $term_id, $taxonomy )`.
pub fn wp_check_term_hierarchy_for_loops<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    parent_term: &Value,
    term_id: &Value,
    taxonomy: &[u8],
) -> Result<Value, QueryError> {
    if !parent_term.to_bool() {
        return Ok(Value::Int(0));
    }
    if parent_term == term_id {
        return Ok(Value::Int(0));
    }
    let loop_members = {
        let mut callback = |node: &Value, args: &[Value]| -> Value {
            let tax = args.first().map(Value::to_string_bytes).unwrap_or_default();
            match get_term(ctx, reg, node, &tax, Output::Object, b"raw") {
                Ok(term) if !is_wp_error(&term) && matches!(term, Value::Object { .. }) => {
                    Value::Int(object_prop(&term, "parent").map_or(0, Value::to_int))
                }
                _ => Value::Bool(false),
            }
        };
        wprs_php::functions_php::wp_find_hierarchy_loop(
            &mut callback,
            term_id,
            Some(parent_term),
            &[bytes(taxonomy)],
        )
    };
    if loop_members.iter().next().is_none() {
        return Ok(parent_term.clone());
    }
    if loop_members.get(&Key::Int(term_id.to_int())).is_some() {
        return Ok(Value::Int(0));
    }
    for (member, _) in loop_members.iter() {
        let id = match member {
            Key::Int(i) => *i,
            Key::String(s) => Value::String(s.clone()).to_int(),
        };
        let mut update = PhpArray::new();
        put(&mut update, "parent", Value::Int(0));
        wp_update_term(ctx, reg, id, taxonomy, &Value::Array(update))?;
    }
    Ok(parent_term.clone())
}

/// `_split_shared_term( $term_id, $term_taxonomy_id, $record = true )`.
pub fn _split_shared_term<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    term_id_in: &Value,
    term_taxonomy_id_in: &Value,
    record: bool,
) -> Result<Value, QueryError> {
    let mut shared_term: Option<Value> = None;
    let mut term_id = term_id_in.to_int();
    if matches!(term_id_in, Value::Object { .. }) {
        shared_term = Some(term_id_in.clone());
        term_id = object_prop(term_id_in, "term_id").map_or(0, Value::to_int);
    }
    let mut term_taxonomy: Option<Value> = None;
    let mut term_taxonomy_id = term_taxonomy_id_in.to_int();
    if matches!(term_taxonomy_id_in, Value::Object { .. }) {
        term_taxonomy = Some(term_taxonomy_id_in.clone());
        term_taxonomy_id =
            object_prop(term_taxonomy_id_in, "term_taxonomy_id").map_or(0, Value::to_int);
    }
    let prefix = ctx.table_prefix();
    let shared_tt_count = first_cell(&ctx.query_column(&format!(
        "SELECT COUNT(*) FROM {prefix}term_taxonomy tt WHERE tt.term_id = {term_id} AND tt.term_taxonomy_id != {term_taxonomy_id}"
    ))?);
    if shared_tt_count == 0 {
        return Ok(Value::Int(term_id));
    }
    let check_term_id = first_cell(&ctx.query_column(&format!(
        "SELECT term_id FROM {prefix}term_taxonomy WHERE term_taxonomy_id = {term_taxonomy_id}"
    ))?);
    if check_term_id != term_id {
        return Ok(Value::Int(check_term_id));
    }
    let shared_term = match shared_term {
        Some(t) => t,
        None => {
            let rows = ctx.query_rows(&format!(
                "SELECT t.* FROM {prefix}terms t WHERE t.term_id = {term_id}"
            ))?;
            rows.first().map_or(Value::Null, row_object)
        }
    };
    let mut new_term_data = PhpArray::new();
    for key in ["name", "slug", "term_group"] {
        put(
            &mut new_term_data,
            key,
            object_prop(&shared_term, key)
                .cloned()
                .unwrap_or(Value::Null),
        );
    }
    let Some(new_term_id) = wpdb_insert(ctx, "terms", &new_term_data)? else {
        return Ok(wp_error(
            "db_insert_error",
            "Could not split shared term.",
            Some(text("")),
        ));
    };
    let mut set = PhpArray::new();
    put(&mut set, "term_id", Value::Int(new_term_id));
    let mut at = PhpArray::new();
    put(&mut at, "term_taxonomy_id", Value::Int(term_taxonomy_id));
    wpdb_update(ctx, "term_taxonomy", &set, &at)?;
    let term_taxonomy = match term_taxonomy {
        Some(t) => t,
        None => {
            let rows = ctx.query_rows(&format!(
                "SELECT * FROM {prefix}term_taxonomy WHERE term_taxonomy_id = {term_taxonomy_id}"
            ))?;
            rows.first().map_or(Value::Null, row_object)
        }
    };
    let tax_name = object_prop(&term_taxonomy, "taxonomy")
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let children = ctx.query_column(&format!(
        "SELECT term_taxonomy_id FROM {prefix}term_taxonomy WHERE parent = {term_id} AND taxonomy = {}",
        quote(&tax_name)?
    ))?;
    if children.is_empty() {
        clean_term_cache(ctx, reg, &Value::Int(new_term_id), &tax_name, false, false)?;
    } else {
        for child in children {
            let child_tt = Value::String(child).to_int();
            let mut set = PhpArray::new();
            put(&mut set, "parent", Value::Int(new_term_id));
            let mut at = PhpArray::new();
            put(&mut at, "term_taxonomy_id", Value::Int(child_tt));
            wpdb_update(ctx, "term_taxonomy", &set, &at)?;
            clean_term_cache(ctx, reg, &Value::Int(child_tt), b"", false, false)?;
        }
    }
    clean_term_cache(ctx, reg, &Value::Int(term_id), &tax_name, false, false)?;
    let mut taxonomies_to_clean: Vec<Vec<u8>> = vec![tax_name.clone()];
    for tax in ctx.query_column(&format!(
        "SELECT taxonomy FROM {prefix}term_taxonomy WHERE term_id = {term_id}"
    ))? {
        taxonomies_to_clean.push(tax);
    }
    for tax in taxonomies_to_clean {
        crate::taxonomy_functions::clean_taxonomy_cache(ctx, reg, &tax)?;
    }
    if record {
        let mut data =
            match wprs_options::get(ctx, "_split_terms", Some(Value::Array(PhpArray::new())))? {
                Value::Array(a) => a,
                _ => PhpArray::new(),
            };
        let key = Key::Int(term_id);
        let mut entry = match data.get(&key) {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };
        entry.insert(Key::from_bytes(tax_name.clone()), Value::Int(new_term_id));
        data.insert(key, Value::Array(entry));
        wprs_options::update(ctx, "_split_terms", Value::Array(data), &Value::Null)?;
    }
    let shared_terms_exist = ctx.query_rows(&format!(
        "SELECT tt.term_id, t.*, count(*) as term_tt_count FROM {prefix}term_taxonomy tt\n\t\t LEFT JOIN {prefix}terms t ON t.term_id = tt.term_id\n\t\t GROUP BY t.term_id\n\t\t HAVING term_tt_count > 1\n\t\t LIMIT 1"
    ))?;
    if shared_terms_exist.is_empty() {
        wprs_options::update(
            ctx,
            "finished_splitting_shared_terms",
            Value::Bool(true),
            &Value::Null,
        )?;
    }
    do_action(
        ctx,
        "split_shared_term",
        &[
            Value::Int(term_id),
            Value::Int(new_term_id),
            Value::Int(term_taxonomy_id),
            Value::String(tax_name),
        ],
    );
    Ok(Value::Int(new_term_id))
}

/// `_wp_check_split_default_terms( $term_id, $new_term_id, $term_taxonomy_id, $taxonomy )`.
pub fn _wp_check_split_default_terms<C: QueryContext>(
    ctx: &mut C,
    term_id: i64,
    new_term_id: i64,
    taxonomy: &[u8],
) -> Result<(), QueryError> {
    if taxonomy != b"category" {
        return Ok(());
    }
    for option in [
        "default_category",
        "default_link_category",
        "default_email_category",
    ] {
        if wprs_options::get(ctx, option, Some(Value::Int(-1)))?.to_int() == term_id {
            wprs_options::update(ctx, option, Value::Int(new_term_id), &Value::Null)?;
        }
    }
    Ok(())
}
