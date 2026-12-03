//! Core DB-backed Taxonomy and Category APIs from pinned
//! `wp-includes/class-wp-term.php`, `wp-includes/class-wp-taxonomy.php`,
//! `wp-includes/taxonomy.php`, and `wp-includes/category.php`.

use std::collections::{BTreeMap, HashMap, HashSet};
use wprs_formatting::{
    accents::remove_accents, escaping::EscapeContext, query_arg::wp_parse_args,
    slug::sanitize_title_with_dashes,
};
use wprs_hooks::{apply_filters, deprecated_argument, do_action};
use wprs_model::taxonomy_api::{
    self as model, _make_cat_compat, TaxonomyObject, TaxonomyRegistry, TermNode, new_wp_term,
    sanitize_term, taxonomy_exists, wp_term_filter, wp_term_to_array,
};
use wprs_php::{Key, PhpArray, Value};

use crate::{QueryContext, QueryError, Row, rewrite::Rewrite, term_query::TermQuery};

pub use crate::post_functions::Output;

fn put(arr: &mut PhpArray, key: &str, value: Value) {
    arr.insert(Key::from_bytes(key.as_bytes().to_vec()), value);
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn get<'a>(arr: &'a PhpArray, key: &str) -> Option<&'a Value> {
    arr.get_bytes(key.as_bytes())
}

pub(crate) fn php_empty(value: &Value) -> bool {
    match value {
        Value::Array(a) => a.iter().next().is_none(),
        other => !other.to_bool(),
    }
}

pub(crate) fn is_wp_error(value: &Value) -> bool {
    matches!(value, Value::Object { class, .. } if class == "WP_Error")
}

pub fn wp_error(code: &str, message: &str, data: Option<Value>) -> Value {
    let mut messages = PhpArray::new();
    messages.insert(Key::Int(0), text(message));
    let mut errors = PhpArray::new();
    put(&mut errors, code, Value::Array(messages));
    let mut error_data = PhpArray::new();
    if let Some(d) = data {
        put(&mut error_data, code, d);
    }
    let mut properties = PhpArray::new();
    put(&mut properties, "errors", Value::Array(errors));
    put(&mut properties, "error_data", Value::Array(error_data));
    put(
        &mut properties,
        "\0*\0additional_data",
        Value::Array(PhpArray::new()),
    );
    Value::Object {
        class: "WP_Error".to_owned(),
        properties,
    }
}

/// Convert a DB row from `SELECT t.*, tt.* FROM terms AS t INNER JOIN term_taxonomy AS tt ...`
/// into a `stdClass` object with raw string columns as MySQL/wpdb returns them.
pub(crate) fn term_row_to_stdclass(row: &Row) -> Value {
    let mut props = PhpArray::new();
    for (col, val) in row {
        let v = match val {
            Some(bytes) => Value::String(bytes.clone()),
            None => Value::Null,
        };
        put(&mut props, col, v);
    }
    Value::Object {
        class: "stdClass".to_owned(),
        properties: props,
    }
}

/// `sanitize_title( $title, '', 'save' )` handling both ASCII and UTF-8 input.
pub(crate) fn sanitize_title_save<C: QueryContext>(
    ctx: &mut C,
    title: &[u8],
) -> Result<Vec<u8>, QueryError> {
    let no_accents = remove_accents(title, "");
    let slug = sanitize_title_with_dashes::<()>(&no_accents, true)?;
    let filtered = apply_filters(
        ctx,
        "sanitize_title",
        Value::String(slug),
        &[Value::String(title.to_vec()), text("save")],
    );
    Ok(match filtered {
        Value::String(v) => v,
        Value::Bool(false) => Vec::new(),
        other => other.to_string_bytes(),
    })
}

/// `WP_Term::get_instance( $term_id, $taxonomy = null )`.
pub fn wp_term_get_instance<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    term_id: &Value,
    taxonomy: Option<&[u8]>,
) -> Result<Value, QueryError> {
    let term_id = term_id.to_int();
    if term_id == 0 {
        return Ok(Value::Bool(false));
    }
    let taxonomy_non_empty = taxonomy.filter(|t| !t.is_empty());

    let mut cached = match ctx.cache().get(&Value::Int(term_id), b"terms", false) {
        Ok(lookup) if lookup.found => Some(lookup.value),
        _ => None,
    };

    let cache_mismatch = match &cached {
        None => true,
        Some(Value::Bool(false)) | Some(Value::Null) => true,
        Some(Value::Object { properties, .. }) => {
            if let Some(req_tax) = taxonomy_non_empty {
                let cached_tax = properties
                    .get_bytes(b"taxonomy")
                    .map(Value::to_string_bytes)
                    .unwrap_or_default();
                cached_tax.as_slice() != req_tax
            } else {
                false
            }
        }
        Some(_) => true,
    };

    if cache_mismatch {
        let prefix = ctx.table_prefix();
        let sql = format!(
            "SELECT t.*, tt.* FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE t.term_id = {term_id}"
        );
        let rows = ctx.query_rows(&sql)?;
        if rows.is_empty() {
            return Ok(Value::Bool(false));
        }

        let mut matched: Option<Value> = None;
        if let Some(req_tax) = taxonomy_non_empty {
            for row in &rows {
                let obj = term_row_to_stdclass(row);
                let tax = match &obj {
                    Value::Object { properties, .. } => properties
                        .get_bytes(b"taxonomy")
                        .map(Value::to_string_bytes)
                        .unwrap_or_default(),
                    _ => Vec::new(),
                };
                if tax.as_slice() == req_tax {
                    matched = Some(obj);
                    break;
                }
            }
        } else if rows.len() == 1 {
            matched = Some(term_row_to_stdclass(&rows[0]));
        } else {
            for row in &rows {
                let obj = term_row_to_stdclass(row);
                let tax = match &obj {
                    Value::Object { properties, .. } => properties
                        .get_bytes(b"taxonomy")
                        .map(Value::to_string_bytes)
                        .unwrap_or_default(),
                    _ => Vec::new(),
                };
                if !taxonomy_exists(reg, &Value::String(tax)) {
                    continue;
                }
                if matched.is_some() {
                    return Ok(wp_error(
                        "ambiguous_term_id",
                        "Term ID is shared between multiple taxonomies",
                        Some(Value::Int(term_id)),
                    ));
                }
                matched = Some(obj);
            }
        }

        let Some(found) = matched else {
            return Ok(Value::Bool(false));
        };
        let found_tax = match &found {
            Value::Object { properties, .. } => properties
                .get_bytes(b"taxonomy")
                .map(Value::to_string_bytes)
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        if !taxonomy_exists(reg, &Value::String(found_tax.clone())) {
            return Ok(wp_error("invalid_taxonomy", "Invalid taxonomy.", None));
        }

        let sanitized = sanitize_term(ctx, found, &found_tax, b"raw")?;
        if rows.len() == 1 {
            let _ = ctx
                .cache()
                .add(&Value::Int(term_id), sanitized.clone(), b"terms", 0);
        }
        cached = Some(sanitized);
    }

    let Some(Value::Object { properties, .. }) = cached else {
        return Ok(Value::Bool(false));
    };
    let term_obj = new_wp_term(&properties);
    let filter_mode = match &term_obj {
        Value::Object { properties, .. } => properties
            .get_bytes(b"filter")
            .map(Value::to_string_bytes)
            .unwrap_or_else(|| b"raw".to_vec()),
        _ => b"raw".to_vec(),
    };
    Ok(wp_term_filter(ctx, term_obj, &filter_mode)?)
}

/// `wp-includes/taxonomy.php::get_term( $term, $taxonomy = '', $output = OBJECT, $filter = 'raw' )`.
pub fn get_term<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    term: &Value,
    taxonomy: &[u8],
    output: Output,
    filter: &[u8],
) -> Result<Value, QueryError> {
    if php_empty(term) {
        return Ok(wp_error("invalid_term", "Empty Term.", None));
    }
    if !taxonomy.is_empty() && !taxonomy_exists(reg, &Value::String(taxonomy.to_vec())) {
        return Ok(wp_error("invalid_taxonomy", "Invalid taxonomy.", None));
    }

    let resolved = match term {
        Value::Object { class, .. } if class == "WP_Term" => term.clone(),
        Value::Object { properties, .. } => {
            let current = properties
                .get_bytes(b"filter")
                .map(Value::to_string_bytes)
                .unwrap_or_default();
            if current.is_empty() || current == b"raw" {
                let sanitized = sanitize_term(ctx, term.clone(), taxonomy, b"raw")?;
                match sanitized {
                    Value::Object { properties, .. } => new_wp_term(&properties),
                    other => other,
                }
            } else {
                let id = properties
                    .get_bytes(b"term_id")
                    .cloned()
                    .unwrap_or(Value::Null);
                wp_term_get_instance(ctx, reg, &id, None)?
            }
        }
        other => wp_term_get_instance(ctx, reg, other, Some(taxonomy))?,
    };

    if is_wp_error(&resolved) {
        return Ok(resolved);
    }
    let Value::Object { properties, .. } = &resolved else {
        return Ok(Value::Null);
    };

    let resolved_tax = properties
        .get_bytes(b"taxonomy")
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let old = resolved.clone();
    let tax_arg = Value::String(resolved_tax.clone());

    let filtered = apply_filters(ctx, "get_term", resolved, std::slice::from_ref(&tax_arg));
    let hook = format!("get_{}", String::from_utf8_lossy(&resolved_tax));
    let filtered = apply_filters(ctx, &hook, filtered, std::slice::from_ref(&tax_arg));

    let Value::Object { properties, class } = &filtered else {
        return Ok(filtered);
    };
    if class != "WP_Term" {
        return Ok(filtered);
    }

    let current_filter = properties
        .get_bytes(b"filter")
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let final_term = if filtered != old || current_filter != filter {
        let t = properties
            .get_bytes(b"taxonomy")
            .map(Value::to_string_bytes)
            .unwrap_or_default();
        sanitize_term(ctx, filtered, &t, filter)?
    } else {
        filtered
    };

    Ok(match output {
        Output::Object => final_term,
        Output::ArrayA => Value::Array(wp_term_to_array(&final_term)),
        Output::ArrayN => {
            let map = wp_term_to_array(&final_term);
            let mut list = PhpArray::new();
            for (idx, (_, v)) in map.iter().enumerate() {
                list.insert(Key::Int(idx as i64), v.clone());
            }
            Value::Array(list)
        }
    })
}

/// `wp-includes/taxonomy.php::get_terms( $args = array(), $deprecated = '' )`.
pub fn get_terms<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    args: &Value,
    deprecated: &Value,
) -> Result<Value, QueryError> {
    let mut term_query = TermQuery::new();
    let mut defaults = PhpArray::new();
    put(&mut defaults, "suppress_filter", Value::Bool(false));

    let parsed_first = wp_parse_args(ctx, args, &Value::Array(PhpArray::new()));
    let has_intersection = parsed_first
        .iter()
        .any(|(k, _)| term_query.query_var_defaults.get(k).is_some());
    let do_legacy = deprecated.to_bool() || !has_intersection;

    let mut final_args = if do_legacy {
        let mut taxonomies = PhpArray::new();
        match args {
            Value::Array(a) => {
                for (k, v) in a.iter() {
                    taxonomies.insert(k.clone(), v.clone());
                }
            }
            Value::Null => {}
            other => {
                taxonomies.insert(Key::Int(0), other.clone());
            }
        }
        let mut a = wp_parse_args(ctx, deprecated, &Value::Array(defaults));
        put(&mut a, "taxonomy", Value::Array(taxonomies));
        a
    } else {
        let mut a = wp_parse_args(ctx, args, &Value::Array(defaults));
        if let Some(tax) = get(&a, "taxonomy").cloned()
            && !matches!(tax, Value::Null)
        {
            let mut arr = PhpArray::new();
            match tax {
                Value::Array(ta) => arr = ta,
                other => {
                    arr.insert(Key::Int(0), other);
                }
            }
            put(&mut a, "taxonomy", Value::Array(arr));
        }
        a
    };

    if let Some(Value::Array(taxonomies)) = get(&final_args, "taxonomy")
        && taxonomies.iter().next().is_some()
    {
        for (_, tax) in taxonomies.iter() {
            if !taxonomy_exists(reg, tax) {
                return Ok(wp_error("invalid_taxonomy", "Invalid taxonomy.", None));
            }
        }
    }

    let suppress_filter = get(&final_args, "suppress_filter").is_some_and(Value::to_bool);
    final_args.remove(&Key::from_bytes(b"suppress_filter".to_vec()));

    let terms = term_query.query(ctx, reg, &Value::Array(final_args))?;
    if !matches!(terms, Value::Array(_)) || suppress_filter {
        return Ok(terms);
    }

    let qv_tax = get(&term_query.query_vars, "taxonomy")
        .cloned()
        .unwrap_or(Value::Null);
    let qv = Value::Array(term_query.query_vars.clone());
    let q_obj = term_query.to_value();
    Ok(apply_filters(ctx, "get_terms", terms, &[qv_tax, qv, q_obj]))
}

/// `wp-includes/taxonomy.php::get_term_by( $field, $value, $taxonomy = '', $output = OBJECT, $filter = 'raw' )`.
pub fn get_term_by<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    field: &[u8],
    value: &Value,
    taxonomy: &[u8],
    output: Output,
    filter: &[u8],
) -> Result<Value, QueryError> {
    if field != b"term_taxonomy_id" && !taxonomy_exists(reg, &Value::String(taxonomy.to_vec())) {
        return Ok(Value::Bool(false));
    }

    if field == b"slug" || field == b"name" {
        let s = value.to_string_bytes();
        if s.is_empty() {
            return Ok(Value::Bool(false));
        }
    }

    if field == b"id" || field == b"ID" || field == b"term_id" {
        let term = get_term(
            ctx,
            reg,
            &Value::Int(value.to_int()),
            taxonomy,
            output,
            filter,
        )?;
        if is_wp_error(&term) || matches!(term, Value::Null) {
            return Ok(Value::Bool(false));
        }
        return Ok(term);
    }

    let mut args = PhpArray::new();
    put(&mut args, "get", text("all"));
    put(&mut args, "number", Value::Int(1));
    put(&mut args, "taxonomy", Value::String(taxonomy.to_vec()));
    put(&mut args, "update_term_meta_cache", Value::Bool(false));
    put(&mut args, "orderby", text("none"));
    put(&mut args, "suppress_filter", Value::Bool(true));

    match field {
        b"slug" => put(&mut args, "slug", Value::String(value.to_string_bytes())),
        b"name" => put(&mut args, "name", Value::String(value.to_string_bytes())),
        b"term_taxonomy_id" => {
            put(&mut args, "term_taxonomy_id", value.clone());
            args.remove(&Key::from_bytes(b"taxonomy".to_vec()));
        }
        _ => return Ok(Value::Bool(false)),
    }

    let terms = get_terms(ctx, reg, &Value::Array(args), &Value::String(Vec::new()))?;
    let Value::Array(list) = terms else {
        return Ok(Value::Bool(false));
    };
    let Some((_, first)) = list.iter().next() else {
        return Ok(Value::Bool(false));
    };

    let resolved_tax = if field == b"term_taxonomy_id" {
        match first {
            Value::Object { properties, .. } => properties
                .get_bytes(b"taxonomy")
                .map(Value::to_string_bytes)
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    } else {
        taxonomy.to_vec()
    };

    get_term(ctx, reg, first, &resolved_tax, output, filter)
}

/// `wp-includes/taxonomy.php::_get_term_hierarchy( $taxonomy )`.
pub fn _get_term_hierarchy<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    taxonomy: &[u8],
) -> Result<PhpArray, QueryError> {
    if !model::is_taxonomy_hierarchical(reg, &Value::String(taxonomy.to_vec())) {
        return Ok(PhpArray::new());
    }
    let opt_name = format!("{}_children", String::from_utf8_lossy(taxonomy));
    if let Value::Array(existing) = wprs_options::get(ctx, &opt_name, None)? {
        return Ok(existing);
    }

    let mut args = PhpArray::new();
    put(&mut args, "taxonomy", Value::String(taxonomy.to_vec()));
    put(&mut args, "get", text("all"));
    put(&mut args, "orderby", text("id"));
    put(&mut args, "fields", text("id=>parent"));
    put(&mut args, "update_term_meta_cache", Value::Bool(false));

    let terms = get_terms(ctx, reg, &Value::Array(args), &Value::String(Vec::new()))?;
    let mut children_map: Vec<(i64, Vec<i64>)> = Vec::new();
    if let Value::Array(arr) = terms {
        for (k, v) in arr.iter() {
            let term_id = match k {
                Key::Int(n) => *n,
                Key::String(s) => Value::String(s.clone()).to_int(),
            };
            let parent = v.to_int();
            if parent > 0 {
                if let Some((_, list)) = children_map.iter_mut().find(|(p, _)| *p == parent) {
                    list.push(term_id);
                } else {
                    children_map.push((parent, vec![term_id]));
                }
            }
        }
    }

    let mut children = PhpArray::new();
    for (parent, kids) in children_map {
        let mut list = PhpArray::new();
        for (i, kid) in kids.into_iter().enumerate() {
            list.insert(Key::Int(i as i64), Value::Int(kid));
        }
        children.insert(Key::Int(parent), Value::Array(list));
    }
    wprs_options::update(ctx, &opt_name, Value::Array(children.clone()), &Value::Null)?;
    Ok(children)
}

/// Convert a `_get_term_hierarchy` PhpArray into a `HashMap<i64, Vec<i64>>`.
pub(crate) fn hierarchy_to_map(hierarchy: &PhpArray) -> HashMap<i64, Vec<i64>> {
    let mut map = HashMap::new();
    for (k, v) in hierarchy.iter() {
        let parent = match k {
            Key::Int(n) => *n,
            Key::String(s) => Value::String(s.clone()).to_int(),
        };
        if let Value::Array(kids) = v {
            let list: Vec<i64> = kids.iter().map(|(_, kid)| kid.to_int()).collect();
            map.insert(parent, list);
        }
    }
    map
}

/// `wp-includes/taxonomy.php::get_term_children( $term_id, $taxonomy )`.
pub fn get_term_children<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    term_id: i64,
    taxonomy: &[u8],
) -> Result<Value, QueryError> {
    if !taxonomy_exists(reg, &Value::String(taxonomy.to_vec())) {
        return Ok(wp_error("invalid_taxonomy", "Invalid taxonomy.", None));
    }
    let hier = _get_term_hierarchy(ctx, reg, taxonomy)?;
    let map = hierarchy_to_map(&hier);
    let mut out = Vec::new();
    collect_children(&map, term_id, &mut out);
    let mut arr = PhpArray::new();
    for (i, id) in out.into_iter().enumerate() {
        arr.insert(Key::Int(i as i64), Value::Int(id));
    }
    Ok(Value::Array(arr))
}

fn collect_children(map: &HashMap<i64, Vec<i64>>, term_id: i64, out: &mut Vec<i64>) {
    let Some(direct) = map.get(&term_id) else {
        return;
    };
    let mut visited: Vec<i64> = Vec::new();
    for &child in direct {
        out.push(child);
        if child != term_id && map.contains_key(&child) && !visited.contains(&child) {
            visited.push(child);
            collect_children_rec(map, child, out, &mut visited);
        }
    }
}

fn collect_children_rec(
    map: &HashMap<i64, Vec<i64>>,
    term_id: i64,
    out: &mut Vec<i64>,
    visited: &mut Vec<i64>,
) {
    let Some(direct) = map.get(&term_id) else {
        return;
    };
    for &child in direct {
        out.push(child);
        if child != term_id && map.contains_key(&child) && !visited.contains(&child) {
            visited.push(child);
            collect_children_rec(map, child, out, visited);
        }
    }
}

/// `wp-includes/taxonomy.php::_prime_term_caches( $term_ids, $update_meta_cache = true )`.
pub fn _prime_term_caches<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    term_ids: &[i64],
    _update_meta_cache: bool,
) -> Result<Vec<i64>, QueryError> {
    let mut non_cached: Vec<i64> = Vec::new();
    let mut seen: HashSet<i64> = HashSet::new();
    for &id in term_ids {
        if id <= 0 || !seen.insert(id) {
            continue;
        }
        let hit = ctx
            .cache()
            .get(&Value::Int(id), b"terms", false)
            .is_ok_and(|l| l.found);
        if !hit {
            non_cached.push(id);
        }
    }
    if !non_cached.is_empty() {
        let prefix = ctx.table_prefix();
        let list = non_cached
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT t.*, tt.* FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE t.term_id IN ({list})"
        );
        let rows = ctx.query_rows(&sql)?;
        let fresh: Vec<Value> = rows.iter().map(term_row_to_stdclass).collect();
        model::update_term_cache(ctx.cache(), &fresh);
    }
    Ok(non_cached)
}

/// `wp-includes/taxonomy.php::_pad_term_counts( &$terms, $taxonomy )`.
pub fn _pad_term_counts<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    terms: &mut PhpArray,
    taxonomy: &[u8],
) -> Result<(), QueryError> {
    if !model::is_taxonomy_hierarchical(reg, &Value::String(taxonomy.to_vec())) {
        return Ok(());
    }
    let term_hier = _get_term_hierarchy(ctx, reg, taxonomy)?;
    if term_hier.iter().next().is_none() {
        return Ok(());
    }

    // Map term_id -> key in `terms`, and term_taxonomy_id -> term_id.
    let mut keys_by_term_id: HashMap<i64, Key> = HashMap::new();
    let mut parents_by_term_id: HashMap<i64, i64> = HashMap::new();
    let mut tt_to_term: Vec<(i64, i64)> = Vec::new();
    let mut tt_lookup: HashMap<i64, i64> = HashMap::new();
    for (k, v) in terms.iter() {
        if let Value::Object { properties, .. } = v {
            let tid = properties.get_bytes(b"term_id").map_or(0, Value::to_int);
            let ttid = properties
                .get_bytes(b"term_taxonomy_id")
                .map_or(0, Value::to_int);
            let parent = properties.get_bytes(b"parent").map_or(0, Value::to_int);
            keys_by_term_id.insert(tid, k.clone());
            parents_by_term_id.insert(tid, parent);
            if !tt_lookup.contains_key(&ttid) {
                tt_to_term.push((ttid, tid));
            }
            tt_lookup.insert(ttid, tid);
        }
    }
    if tt_to_term.is_empty() {
        return Ok(());
    }

    let Some(tax_obj) = reg.get(taxonomy) else {
        return Ok(());
    };
    let object_types: Vec<String> = tax_obj
        .object_type
        .iter()
        .map(|ot| String::from_utf8_lossy(&wprs_db::esc_sql(ot)).into_owned())
        .collect();
    let tt_list = tt_to_term
        .iter()
        .map(|(ttid, _)| ttid.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let prefix = ctx.table_prefix();
    let sql = format!(
        "SELECT object_id, term_taxonomy_id FROM {prefix}term_relationships INNER JOIN {prefix}posts ON object_id = ID WHERE term_taxonomy_id IN ({tt_list}) AND post_type IN ('{}') AND post_status = 'publish'",
        object_types.join("', '")
    );
    let rows = ctx.query_rows(&sql)?;

    let mut term_items: BTreeMap<i64, HashSet<i64>> = BTreeMap::new();
    for row in &rows {
        let mut obj_id = 0i64;
        let mut ttid = 0i64;
        for (col, val) in row {
            if col == "object_id"
                && let Some(b) = val
            {
                obj_id = Value::String(b.clone()).to_int();
            } else if col == "term_taxonomy_id"
                && let Some(b) = val
            {
                ttid = Value::String(b.clone()).to_int();
            }
        }
        if let Some(&tid) = tt_lookup.get(&ttid) {
            term_items.entry(tid).or_default().insert(obj_id);
        }
    }

    for &(_, term_id) in &tt_to_term {
        let mut child = term_id;
        let mut ancestors: Vec<i64> = Vec::new();
        while let Some(&parent) = parents_by_term_id.get(&child) {
            if parent == 0 {
                break;
            }
            ancestors.push(child);
            if let Some(items) = term_items.get(&term_id).cloned() {
                let entry = term_items.entry(parent).or_default();
                for item_id in items {
                    entry.insert(item_id);
                }
            }
            child = parent;
            if ancestors.contains(&parent) {
                break;
            }
        }
    }

    for (tid, items) in term_items {
        if let Some(key) = keys_by_term_id.get(&tid)
            && let Some(Value::Object { properties, .. }) = terms.get_mut(key)
        {
            put(properties, "count", Value::Int(items.len() as i64));
        }
    }
    Ok(())
}

/// `wp-includes/taxonomy.php::clean_taxonomy_cache( $taxonomy )`.
pub fn clean_taxonomy_cache<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    taxonomy: &[u8],
) -> Result<(), QueryError> {
    let _ = ctx.cache().delete(&text("all_ids"), taxonomy);
    let _ = ctx.cache().delete(&text("get"), taxonomy);
    ctx.cache().set_last_changed(b"terms");

    if model::is_taxonomy_hierarchical(reg, &Value::String(taxonomy.to_vec())) {
        let opt_name = format!("{}_children", String::from_utf8_lossy(taxonomy));
        let _ = wprs_options::delete(ctx, &opt_name)?;
        let _ = _get_term_hierarchy(ctx, reg, taxonomy)?;
    }

    do_action(
        ctx,
        "clean_taxonomy_cache",
        &[Value::String(taxonomy.to_vec())],
    );
    Ok(())
}

/// `wp-includes/taxonomy.php::clean_term_cache( $ids, $taxonomy = '', $clean_taxonomy = true )`.
pub fn clean_term_cache<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    ids_in: &Value,
    taxonomy: &[u8],
    clean_taxonomy: bool,
    suspend_invalidation: bool,
) -> Result<(), QueryError> {
    if suspend_invalidation {
        return Ok(());
    }

    let mut raw_ids: Vec<Value> = match ids_in {
        Value::Array(a) => a.iter().map(|(_, v)| v.clone()).collect(),
        other => vec![other.clone()],
    };

    let mut taxonomies: Vec<Vec<u8>> = Vec::new();
    let final_ids: Vec<Value> = if taxonomy.is_empty() {
        let tt_ids: Vec<String> = raw_ids.iter().map(|v| v.to_int().to_string()).collect();
        let mut resolved_ids: Vec<Value> = Vec::new();
        if !tt_ids.is_empty() {
            let prefix = ctx.table_prefix();
            let sql = format!(
                "SELECT term_id, taxonomy FROM {prefix}term_taxonomy WHERE term_taxonomy_id IN ({})",
                tt_ids.join(", ")
            );
            let rows = ctx.query_rows(&sql)?;
            for row in rows {
                let mut tid = Vec::new();
                let mut tax = Vec::new();
                for (col, val) in row {
                    if col == "term_id" {
                        tid = val.unwrap_or_default();
                    } else if col == "taxonomy" {
                        tax = val.unwrap_or_default();
                    }
                }
                if !taxonomies.contains(&tax) {
                    taxonomies.push(tax);
                }
                resolved_ids.push(Value::String(tid));
            }
        }
        for id in &resolved_ids {
            let _ = ctx.cache().delete(id, b"terms");
        }
        resolved_ids
    } else {
        for id in &raw_ids {
            let _ = ctx.cache().delete(id, b"terms");
        }
        taxonomies.push(taxonomy.to_vec());
        std::mem::take(&mut raw_ids)
    };

    let mut ids_arr = PhpArray::new();
    for (i, id) in final_ids.into_iter().enumerate() {
        ids_arr.insert(Key::Int(i as i64), id);
    }
    let ids_val = Value::Array(ids_arr);

    for tax in taxonomies {
        if clean_taxonomy {
            clean_taxonomy_cache(ctx, reg, &tax)?;
        }
        do_action(
            ctx,
            "clean_term_cache",
            &[
                ids_val.clone(),
                Value::String(tax),
                Value::Bool(clean_taxonomy),
            ],
        );
    }

    ctx.cache().set_last_changed(b"terms");
    Ok(())
}

/// `WP_Taxonomy::add_rewrite_rules()`.
pub fn taxonomy_add_rewrite_rules(
    tax: &TaxonomyObject,
    public_query_vars: &mut Vec<String>,
    rewrite: &mut Rewrite,
    is_admin: bool,
    permalink_structure: &[u8],
) {
    if !matches!(tax.query_var, Value::Bool(false)) {
        let qv = String::from_utf8_lossy(&tax.query_var.to_string_bytes()).into_owned();
        if !public_query_vars.contains(&qv) {
            public_query_vars.push(qv);
        }
    }

    if !matches!(tax.rewrite, Value::Bool(false)) && (is_admin || !permalink_structure.is_empty()) {
        let (rw_hier, rw_slug, with_front, ep_mask) = match &tax.rewrite {
            Value::Array(arr) => {
                let hier = arr.get_bytes(b"hierarchical").is_some_and(Value::to_bool);
                let slug = arr
                    .get_bytes(b"slug")
                    .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                    .unwrap_or_default();
                let wf = arr.get_bytes(b"with_front").is_none_or(Value::to_bool);
                let ep = arr.get_bytes(b"ep_mask").map_or(0, Value::to_int) as u32;
                (hier, slug, wf, ep)
            }
            _ => (false, String::new(), true, 0),
        };
        let tag_regex = if tax.hierarchical && rw_hier {
            "(.+?)"
        } else {
            "([^/]+)"
        };
        let name_str = String::from_utf8_lossy(&tax.name);
        let tag = format!("%{name_str}%");
        let query = if tax.query_var.to_bool() {
            format!(
                "{}=",
                String::from_utf8_lossy(&tax.query_var.to_string_bytes())
            )
        } else {
            format!("taxonomy={name_str}&term=")
        };
        rewrite.add_rewrite_tag(&tag, tag_regex, &query);
        rewrite.add_permastruct_args(
            &name_str,
            &format!("{rw_slug}/%{name_str}%"),
            with_front,
            ep_mask,
        );
    }
}

/// `WP_Taxonomy::remove_rewrite_rules()`.
pub fn taxonomy_remove_rewrite_rules(
    tax: &TaxonomyObject,
    public_query_vars: &mut Vec<String>,
    rewrite: &mut Rewrite,
) {
    if !matches!(tax.query_var, Value::Bool(false)) {
        let qv = String::from_utf8_lossy(&tax.query_var.to_string_bytes()).into_owned();
        public_query_vars.retain(|v| v != &qv);
    }
    if !matches!(tax.rewrite, Value::Bool(false)) {
        let name_str = String::from_utf8_lossy(&tax.name);
        rewrite.remove_rewrite_tag(&format!("%{name_str}%"));
        rewrite.remove_permastruct(&name_str);
    }
}

// ---------------------------------------------------------------------------
// wp-includes/category.php
// ---------------------------------------------------------------------------

/// `wp-includes/category.php::get_categories( $args = '' )`.
pub fn get_categories<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    args_in: &Value,
) -> Result<Value, QueryError> {
    let mut defaults = PhpArray::new();
    put(&mut defaults, "taxonomy", text("category"));
    let mut args = wp_parse_args(ctx, args_in, &Value::Array(defaults));

    let tax_val = get(&args, "taxonomy").cloned().unwrap_or(Value::Null);
    let filtered_tax = apply_filters(
        ctx,
        "get_categories_taxonomy",
        tax_val,
        &[Value::Array(args.clone())],
    );
    put(&mut args, "taxonomy", filtered_tax);

    if matches!(get(&args, "type"), Some(Value::String(t)) if t == b"link") {
        deprecated_argument(
            ctx,
            b"get_categories",
            b"3.0.0",
            b"<code>type => link</code> is deprecated. Use <code>taxonomy => link_category</code> instead.",
            false,
        );
        put(&mut args, "taxonomy", text("link_category"));
    }

    let categories = get_terms(ctx, reg, &Value::Array(args), &Value::String(Vec::new()))?;
    if is_wp_error(&categories) {
        return Ok(Value::Array(PhpArray::new()));
    }

    let mut arr = match categories {
        Value::Array(a) => a,
        Value::Null => PhpArray::new(),
        other => {
            let mut a = PhpArray::new();
            a.insert(Key::Int(0), other);
            a
        }
    };
    let keys: Vec<Key> = arr.iter().map(|(k, _)| k.clone()).collect();
    for k in keys {
        if let Some(entry) = arr.get_mut(&k) {
            _make_cat_compat(entry);
        }
    }
    Ok(Value::Array(arr))
}

/// `wp-includes/category.php::get_category( $category, $output = OBJECT, $filter = 'raw' )`.
pub fn get_category<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    category: &Value,
    output: Output,
    filter: &[u8],
) -> Result<Value, QueryError> {
    let mut cat = get_term(ctx, reg, category, b"category", output, filter)?;
    if is_wp_error(&cat) {
        return Ok(cat);
    }
    _make_cat_compat(&mut cat);
    Ok(cat)
}

fn php_urldecode(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        if input[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if input[i] == b'%'
            && i + 2 < input.len()
            && let (Some(hi), Some(lo)) = (hex_val(input[i + 1]), hex_val(input[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(input[i]);
            i += 1;
        }
    }
    out
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn php_rawurlencode(input: &[u8]) -> Vec<u8> {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = Vec::with_capacity(input.len());
    for &b in input {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b);
        } else {
            out.push(b'%');
            out.push(HEX[(b >> 4) as usize]);
            out.push(HEX[(b & 0x0f) as usize]);
        }
    }
    out
}

fn replace_bytes(haystack: &[u8], needle: &[u8], replacement: &[u8]) -> Vec<u8> {
    if needle.is_empty() {
        return haystack.to_vec();
    }
    let mut out = Vec::with_capacity(haystack.len());
    let mut i = 0;
    while i < haystack.len() {
        if haystack[i..].starts_with(needle) {
            out.extend_from_slice(replacement);
            i += needle.len();
        } else {
            out.push(haystack[i]);
            i += 1;
        }
    }
    out
}

fn php_basename(path: &[u8]) -> &[u8] {
    let trimmed = match path.iter().rposition(|&b| b != b'/') {
        Some(end) => &path[..=end],
        None => return b"",
    };
    match trimmed.iter().rposition(|&b| b == b'/') {
        Some(pos) => &trimmed[pos + 1..],
        None => trimmed,
    }
}

/// `wp-includes/category.php::get_category_by_path( $category_path, $full_match = true, $output = OBJECT )`.
pub fn get_category_by_path<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    category_path: &[u8],
    full_match: bool,
    output: Output,
) -> Result<Value, QueryError> {
    let mut path = php_rawurlencode(&php_urldecode(category_path));
    path = replace_bytes(&path, b"%2F", b"/");
    path = replace_bytes(&path, b"%20", b" ");

    let trimmed = {
        let start = path.iter().position(|&b| b != b'/').unwrap_or(path.len());
        let end = path
            .iter()
            .rposition(|&b| b != b'/')
            .map_or(start, |i| i + 1);
        &path[start..end]
    };
    let mut category_paths = Vec::with_capacity(1 + trimmed.len());
    category_paths.push(b'/');
    category_paths.extend_from_slice(trimmed);

    let leaf_path = sanitize_title_save(ctx, php_basename(&category_paths))?;
    let mut full_path = Vec::new();
    for part in category_paths.split(|&b| b == b'/') {
        if !part.is_empty() {
            full_path.push(b'/');
        }
        full_path.extend_from_slice(&sanitize_title_save(ctx, part)?);
    }

    let mut args = PhpArray::new();
    put(&mut args, "taxonomy", text("category"));
    put(&mut args, "get", text("all"));
    put(&mut args, "slug", Value::String(leaf_path.clone()));

    let categories = get_terms(ctx, reg, &Value::Array(args), &Value::String(Vec::new()))?;
    let Value::Array(cat_list) = categories else {
        return Ok(Value::Null);
    };
    if cat_list.iter().next().is_none() {
        return Ok(Value::Null);
    }

    for (_, category) in cat_list.iter() {
        let mut built_path = Vec::with_capacity(1 + leaf_path.len());
        built_path.push(b'/');
        built_path.extend_from_slice(&leaf_path);
        let mut cur = category.clone();
        loop {
            let (parent, term_id) = match &cur {
                Value::Object { properties, .. } => (
                    properties.get_bytes(b"parent").map_or(0, Value::to_int),
                    properties.get_bytes(b"term_id").map_or(0, Value::to_int),
                ),
                _ => (0, 0),
            };
            if parent == 0 || parent == term_id {
                break;
            }
            cur = get_term(
                ctx,
                reg,
                &Value::Int(parent),
                b"category",
                Output::Object,
                b"raw",
            )?;
            if is_wp_error(&cur) {
                return Ok(cur);
            }
            let slug = match &cur {
                Value::Object { properties, .. } => properties
                    .get_bytes(b"slug")
                    .map(Value::to_string_bytes)
                    .unwrap_or_default(),
                _ => Vec::new(),
            };
            let mut next = Vec::with_capacity(1 + slug.len() + built_path.len());
            next.push(b'/');
            next.extend_from_slice(&slug);
            next.extend_from_slice(&built_path);
            built_path = next;
        }
        if built_path == full_path {
            let term_id = match category {
                Value::Object { properties, .. } => {
                    properties.get_bytes(b"term_id").map_or(0, Value::to_int)
                }
                _ => 0,
            };
            let mut res = get_term(ctx, reg, &Value::Int(term_id), b"category", output, b"raw")?;
            _make_cat_compat(&mut res);
            return Ok(res);
        }
    }

    if !full_match && let Some((_, first)) = cat_list.iter().next() {
        let term_id = match first {
            Value::Object { properties, .. } => {
                properties.get_bytes(b"term_id").map_or(0, Value::to_int)
            }
            _ => 0,
        };
        let mut res = get_term(ctx, reg, &Value::Int(term_id), b"category", output, b"raw")?;
        _make_cat_compat(&mut res);
        return Ok(res);
    }

    Ok(Value::Null)
}

/// `wp-includes/category.php::get_category_by_slug( $slug )`.
pub fn get_category_by_slug<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    slug: &Value,
) -> Result<Value, QueryError> {
    let mut cat = get_term_by(ctx, reg, b"slug", slug, b"category", Output::Object, b"raw")?;
    if cat.to_bool() {
        _make_cat_compat(&mut cat);
    }
    Ok(cat)
}

/// `wp-includes/category.php::get_cat_ID( $cat_name )`.
pub fn get_cat_id<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    cat_name: &Value,
) -> Result<i64, QueryError> {
    let cat = get_term_by(
        ctx,
        reg,
        b"name",
        cat_name,
        b"category",
        Output::Object,
        b"raw",
    )?;
    if let Value::Object { properties, .. } = cat
        && let Some(id) = properties.get_bytes(b"term_id")
    {
        return Ok(id.to_int());
    }
    Ok(0)
}

/// `wp-includes/category.php::get_cat_name( $cat_id )`.
pub fn get_cat_name<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    cat_id: &Value,
) -> Result<Vec<u8>, QueryError> {
    let cat = get_term(
        ctx,
        reg,
        &Value::Int(cat_id.to_int()),
        b"category",
        Output::Object,
        b"raw",
    )?;
    if !cat.to_bool() || is_wp_error(&cat) {
        return Ok(Vec::new());
    }
    Ok(match cat {
        Value::Object { properties, .. } => properties
            .get_bytes(b"name")
            .map(Value::to_string_bytes)
            .unwrap_or_default(),
        _ => Vec::new(),
    })
}

/// `wp-includes/category.php::cat_is_ancestor_of( $cat1, $cat2 )`.
pub fn cat_is_ancestor_of<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    cat1: &Value,
    cat2: &Value,
) -> Result<bool, QueryError> {
    term_is_ancestor_of_db(ctx, reg, cat1, cat2, b"category")
}

/// DB-backed `term_is_ancestor_of( $term1, $term2, $taxonomy )`.
pub fn term_is_ancestor_of_db<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    term1: &Value,
    term2: &Value,
    taxonomy: &[u8],
) -> Result<bool, QueryError> {
    let t1 = if matches!(term1, Value::Object { .. }) {
        term1.clone()
    } else {
        get_term(ctx, reg, term1, taxonomy, Output::Object, b"raw")?
    };
    let t2 = if matches!(term2, Value::Object { .. }) {
        term2.clone()
    } else {
        get_term(ctx, reg, term2, taxonomy, Output::Object, b"raw")?
    };

    let (id1, id2, parent2) = match (&t1, &t2) {
        (Value::Object { properties: p1, .. }, Value::Object { properties: p2, .. })
            if !is_wp_error(&t1) && !is_wp_error(&t2) =>
        {
            (
                p1.get_bytes(b"term_id").map_or(0, Value::to_int),
                p2.get_bytes(b"term_id").map_or(0, Value::to_int),
                p2.get_bytes(b"parent").map_or(0, Value::to_int),
            )
        }
        _ => return Ok(false),
    };
    if id1 == 0 || id2 == 0 || parent2 == 0 {
        return Ok(false);
    }
    if parent2 == id1 {
        return Ok(true);
    }
    // Walk ancestors via DB/cache using model::term_is_ancestor_of logic.
    let mut cur_id = parent2;
    let mut visited = HashSet::new();
    visited.insert(id2);
    while cur_id > 0 && visited.insert(cur_id) {
        let cur = get_term(
            ctx,
            reg,
            &Value::Int(cur_id),
            taxonomy,
            Output::Object,
            b"raw",
        )?;
        let Value::Object { properties, .. } = cur else {
            break;
        };
        if is_wp_error(&Value::Object {
            class: String::new(),
            properties: properties.clone(),
        }) {
            break;
        }
        let parent = properties.get_bytes(b"parent").map_or(0, Value::to_int);
        if parent == id1 {
            return Ok(true);
        }
        if parent == 0 {
            break;
        }
        cur_id = parent;
    }
    let _ = TermNode {
        term_id: id1,
        parent: 0,
    };
    Ok(false)
}

/// `wp-includes/category.php::get_tags( $args = '' )`.
pub fn get_tags<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    args_in: &Value,
) -> Result<Value, QueryError> {
    let mut defaults = PhpArray::new();
    put(&mut defaults, "taxonomy", text("post_tag"));
    let args = wp_parse_args(ctx, args_in, &Value::Array(defaults));

    let tags = get_terms(
        ctx,
        reg,
        &Value::Array(args.clone()),
        &Value::String(Vec::new()),
    )?;
    if php_empty(&tags) {
        Ok(Value::Array(PhpArray::new()))
    } else {
        Ok(apply_filters(ctx, "get_tags", tags, &[Value::Array(args)]))
    }
}

/// `wp-includes/category.php::get_tag( $tag, $output = OBJECT, $filter = 'raw' )`.
pub fn get_tag<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    tag: &Value,
    output: Output,
    filter: &[u8],
) -> Result<Value, QueryError> {
    get_term(ctx, reg, tag, b"post_tag", output, filter)
}

/// `wp-includes/category.php::clean_category_cache( $id )`.
pub fn clean_category_cache<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    id: &Value,
) -> Result<(), QueryError> {
    clean_term_cache(ctx, reg, id, b"category", true, false)
}

// ---------------------------------------------------------------------------
// wp-includes/taxonomy.php — term meta, object terms, links, slugs, counts
// ---------------------------------------------------------------------------

/// `wp-includes/taxonomy.php::wp_term_is_shared( $term_id )`.
pub fn wp_term_is_shared<C: QueryContext>(ctx: &mut C, term_id: i64) -> Result<bool, QueryError> {
    if wprs_options::get(ctx, "finished_splitting_shared_terms", None)?.to_bool() {
        return Ok(false);
    }
    let prefix = ctx.table_prefix();
    let sql = format!("SELECT COUNT(*) FROM {prefix}term_taxonomy WHERE term_id = {term_id}");
    let col = ctx.query_column(&sql)?;
    let count = col.first().map_or(0, |b| Value::String(b.clone()).to_int());
    Ok(count > 1)
}

/// `wp-includes/taxonomy.php::has_term_meta( $term_id )`.
pub fn has_term_meta<C: QueryContext>(ctx: &mut C, term_id: i64) -> Result<Value, QueryError> {
    let db_ver = wprs_options::get(ctx, "db_version", None)?.to_int();
    let check = model::wp_check_term_meta_support_prefilter(db_ver, Value::Null);
    if !matches!(check, Value::Null) {
        return Ok(check);
    }
    let prefix = ctx.table_prefix();
    let sql = format!(
        "SELECT meta_key, meta_value, meta_id, term_id FROM {prefix}termmeta WHERE term_id = {term_id} ORDER BY meta_key,meta_id"
    );
    let rows = ctx.query_rows(&sql)?;
    let mut out = PhpArray::new();
    for (i, row) in rows.into_iter().enumerate() {
        let mut entry = PhpArray::new();
        for (col, val) in row {
            put(&mut entry, &col, val.map_or(Value::Null, Value::String));
        }
        out.insert(Key::Int(i as i64), Value::Array(entry));
    }
    Ok(Value::Array(out))
}

const TERM_META_GROUP: &[u8] = b"term_meta";

/// `$arr[ $key ]`, created as an empty array when unset.
fn slot(arr: &mut PhpArray, key: Key) -> &mut Value {
    if arr.get(&key).is_none() {
        arr.insert(key.clone(), Value::Array(PhpArray::new()));
    }
    arr.get_mut(&key).expect("slot was just inserted")
}

/// PHP `is_numeric()`.
fn php_is_numeric(value: &Value) -> bool {
    match value {
        Value::Int(_) | Value::Float(_) => true,
        Value::String(s) => {
            let t = s.as_slice();
            let ws = |c: &u8| matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c);
            let start = t.iter().position(|c| !ws(c)).unwrap_or(t.len());
            let end = t.iter().rposition(|c| !ws(c)).map_or(start, |i| i + 1);
            let mut t = &t[start..end];
            if matches!(t.first(), Some(b'+' | b'-')) {
                t = &t[1..];
            }
            let digits = t.iter().take_while(|c| c.is_ascii_digit()).count();
            let mut rest = &t[digits..];
            let mut frac = 0;
            if rest.first() == Some(&b'.') {
                frac = rest[1..].iter().take_while(|c| c.is_ascii_digit()).count();
                rest = &rest[1 + frac..];
            }
            if digits + frac == 0 {
                return false;
            }
            if matches!(rest.first(), Some(b'e' | b'E')) {
                let mut r = &rest[1..];
                if matches!(r.first(), Some(b'+' | b'-')) {
                    r = &r[1..];
                }
                let exp = r.iter().take_while(|c| c.is_ascii_digit()).count();
                if exp == 0 {
                    return false;
                }
                rest = &r[exp..];
            }
            rest.is_empty()
        }
        _ => false,
    }
}

/// `absint( $object_id )` after the `is_numeric()` check every meta.php entry point makes.
fn meta_object_id(object_id: &Value) -> Option<i64> {
    if !php_is_numeric(object_id) {
        return None;
    }
    Some(object_id.to_int().checked_abs().unwrap_or(i64::MAX))
}

fn term_meta_not_empty_key(key: &[u8]) -> bool {
    !(key.is_empty() || key == b"0")
}

/// `wp-includes/meta.php::get_object_subtype( 'term', $object_id )`.
fn term_object_subtype<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    object_id: i64,
) -> Result<Value, QueryError> {
    let term = get_term(
        ctx,
        reg,
        &Value::Int(object_id),
        b"",
        Output::Object,
        b"raw",
    )?;
    let subtype = match &term {
        Value::Object { class, properties } if class == "WP_Term" => properties
            .get_bytes(b"taxonomy")
            .cloned()
            .unwrap_or_else(|| text("")),
        _ => text(""),
    };
    Ok(apply_filters(
        ctx,
        "get_object_subtype_term",
        subtype,
        &[Value::Int(object_id)],
    ))
}

/// `wp-includes/meta.php::sanitize_meta( $meta_key, $meta_value, 'term', $object_subtype )`.
fn term_sanitize_meta<C: QueryContext>(
    ctx: &mut C,
    key: &[u8],
    value: Value,
    subtype: &Value,
) -> Value {
    let key_s = String::from_utf8_lossy(key).into_owned();
    if !php_empty(subtype) {
        let sub_s = String::from_utf8_lossy(&subtype.to_string_bytes()).into_owned();
        let name = format!("sanitize_term_meta_{key_s}_for_{sub_s}");
        if ctx.hooks().has(&name, None, None).to_bool() {
            return apply_filters(
                ctx,
                &name,
                value,
                &[Value::String(key.to_vec()), text("term"), subtype.clone()],
            );
        }
    }
    apply_filters(
        ctx,
        &format!("sanitize_term_meta_{key_s}"),
        value,
        &[Value::String(key.to_vec()), text("term")],
    )
}

fn term_meta_sql_value(value: &Value) -> Result<String, QueryError> {
    match value {
        Value::Null => Ok("NULL".to_owned()),
        other => crate::quote(&other.to_string_bytes()),
    }
}

/// `wp-includes/taxonomy.php::update_termmeta_cache( $term_ids )` =
/// `update_meta_cache( 'term', $term_ids )`.
pub fn update_termmeta_cache<C: QueryContext>(
    ctx: &mut C,
    term_ids: &[i64],
) -> Result<Value, QueryError> {
    if term_ids.is_empty() {
        return Ok(Value::Bool(false));
    }
    let mut id_list = PhpArray::new();
    for (i, id) in term_ids.iter().enumerate() {
        id_list.insert(Key::Int(i as i64), Value::Int(*id));
    }
    let check = apply_filters(
        ctx,
        "update_term_metadata_cache",
        Value::Null,
        &[Value::Array(id_list)],
    );
    if !matches!(check, Value::Null) {
        return Ok(Value::Bool(check.to_bool()));
    }
    let keys: Vec<Value> = term_ids.iter().map(|id| Value::Int(*id)).collect();
    let cached = ctx
        .cache()
        .read_multiple(&keys, TERM_META_GROUP, false)
        .map_err(|_| QueryError::Database)?;
    let mut non_cached: Vec<i64> = Vec::new();
    let mut cache = PhpArray::new();
    for (key, value) in cached.iter() {
        let id = match key {
            Key::Int(i) => *i,
            Key::String(s) => Value::String(s.clone()).to_int(),
        };
        if matches!(value, Value::Bool(false)) {
            non_cached.push(id);
        } else {
            cache.insert(Key::Int(id), value.clone());
        }
    }
    if non_cached.is_empty() {
        return Ok(Value::Array(cache));
    }
    let prefix = ctx.table_prefix();
    let list = non_cached
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let rows = ctx.query_rows(&format!(
        "SELECT term_id, meta_key, meta_value FROM {prefix}termmeta WHERE term_id IN ({list}) ORDER BY meta_id ASC"
    ))?;
    for row in rows {
        let field = |name: &str| {
            row.iter()
                .find(|(n, _)| n == name)
                .and_then(|(_, v)| v.clone())
        };
        let mpid = field("term_id").map_or(0, |b| Value::String(b).to_int());
        let mkey = Key::from_bytes(field("meta_key").unwrap_or_default());
        let mval = field("meta_value").map_or(Value::Null, Value::String);
        let obj_slot = slot(&mut cache, Key::Int(mpid));
        if let Value::Array(per_obj) = obj_slot {
            let vals = slot(per_obj, mkey);
            if let Value::Array(list) = vals {
                let next = list.iter().count() as i64;
                list.insert(Key::Int(next), mval);
            }
        }
    }
    let mut data = PhpArray::new();
    for id in &non_cached {
        let entry = slot(&mut cache, Key::Int(*id)).clone();
        data.insert(Key::Int(*id), entry);
    }
    let _ = ctx.cache().write_multiple(&data, TERM_META_GROUP, 0, true);
    Ok(Value::Array(cache))
}

/// `wp-includes/meta.php::get_metadata_raw( 'term', ... )`; `None` is PHP `null`.
fn term_get_metadata_raw<C: QueryContext>(
    ctx: &mut C,
    object_id: &Value,
    key: &[u8],
    single: bool,
) -> Result<Option<Value>, QueryError> {
    let Some(id) = meta_object_id(object_id) else {
        return Ok(Some(Value::Bool(false)));
    };
    if id == 0 {
        return Ok(Some(Value::Bool(false)));
    }
    let check = apply_filters(
        ctx,
        "get_term_metadata",
        Value::Null,
        &[
            Value::Int(id),
            Value::String(key.to_vec()),
            Value::Bool(single),
            text("term"),
        ],
    );
    if !matches!(check, Value::Null) {
        if single && let Value::Array(ref arr) = check {
            return Ok(Some(arr.get(&Key::Int(0)).cloned().unwrap_or(Value::Null)));
        }
        return Ok(Some(check));
    }
    let hit = ctx
        .cache()
        .get(&Value::Int(id), TERM_META_GROUP, false)
        .map_err(|_| QueryError::Database)?;
    let mut meta_cache = if hit.found {
        hit.value
    } else {
        Value::Bool(false)
    };
    if php_empty(&meta_cache) {
        let updated = update_termmeta_cache(ctx, &[id])?;
        meta_cache = match &updated {
            Value::Array(a) => a.get(&Key::Int(id)).cloned().unwrap_or(Value::Null),
            _ => Value::Null,
        };
    }
    if !term_meta_not_empty_key(key) {
        return Ok(Some(meta_cache));
    }
    if let Value::Array(per_obj) = &meta_cache
        && let Some(Value::Array(vals)) = per_obj.get_bytes(key)
    {
        if single {
            let first = vals.get(&Key::Int(0)).cloned().unwrap_or(Value::Null);
            return Ok(Some(wprs_php::functions_php::maybe_unserialize(&first)));
        }
        let mut out = PhpArray::new();
        for (k, v) in vals.iter() {
            out.insert(k.clone(), wprs_php::functions_php::maybe_unserialize(v));
        }
        return Ok(Some(Value::Array(out)));
    }
    Ok(None)
}

/// `wp-includes/taxonomy.php::get_term_meta( $term_id, $key = '', $single = false )`
/// = `get_metadata( 'term', ... )`.
pub fn get_term_meta<C: QueryContext>(
    ctx: &mut C,
    term_id: &Value,
    key: &[u8],
    single: bool,
) -> Result<Value, QueryError> {
    if let Some(value) = term_get_metadata_raw(ctx, term_id, key, single)? {
        return Ok(value);
    }
    // get_metadata_default()
    let default = if single {
        text("")
    } else {
        Value::Array(PhpArray::new())
    };
    let mut value = apply_filters(
        ctx,
        "default_term_metadata",
        default,
        &[
            term_id.clone(),
            Value::String(key.to_vec()),
            Value::Bool(single),
            text("term"),
        ],
    );
    if !single && !wprs_php::functions_php::wp_is_numeric_array(&value) {
        let mut list = PhpArray::new();
        list.insert(Key::Int(0), value);
        value = Value::Array(list);
    }
    Ok(value)
}

fn term_meta_shared_error(term_id: &Value) -> Value {
    wp_error(
        "ambiguous_term_id",
        "Term meta cannot be added to terms that are shared between taxonomies.",
        Some(term_id.clone()),
    )
}

/// `wp-includes/taxonomy.php::add_term_meta( $term_id, $meta_key, $meta_value, $unique = false )`
/// = `add_metadata( 'term', ... )`.
pub fn add_term_meta<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    term_id: &Value,
    meta_key: &[u8],
    meta_value: &Value,
    unique: bool,
) -> Result<Value, QueryError> {
    if wp_term_is_shared(ctx, term_id.to_int())? {
        return Ok(term_meta_shared_error(term_id));
    }
    add_term_metadata(ctx, reg, term_id, meta_key, meta_value, unique)
}

fn add_term_metadata<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    object_id: &Value,
    meta_key: &[u8],
    meta_value: &Value,
    unique: bool,
) -> Result<Value, QueryError> {
    if !term_meta_not_empty_key(meta_key) {
        return Ok(Value::Bool(false));
    }
    let Some(id) = meta_object_id(object_id) else {
        return Ok(Value::Bool(false));
    };
    if id == 0 {
        return Ok(Value::Bool(false));
    }
    let subtype = term_object_subtype(ctx, reg, id)?;
    let key = wprs_formatting::deep::wp_unslash(Value::String(meta_key.to_vec())).to_string_bytes();
    let value = wprs_formatting::deep::wp_unslash(meta_value.clone());
    let value = term_sanitize_meta(ctx, &key, value, &subtype);
    let check = apply_filters(
        ctx,
        "add_term_metadata",
        Value::Null,
        &[
            Value::Int(id),
            Value::String(key.clone()),
            value.clone(),
            Value::Bool(unique),
        ],
    );
    if !matches!(check, Value::Null) {
        return Ok(check);
    }
    let prefix = ctx.table_prefix();
    if unique {
        let count = ctx
            .query_column(&format!(
                "SELECT COUNT(*) FROM {prefix}termmeta WHERE meta_key = {} AND term_id = {id}",
                crate::quote(&key)?
            ))?
            .first()
            .map_or(0, |b| Value::String(b.clone()).to_int());
        if count != 0 {
            return Ok(Value::Bool(false));
        }
    }
    let raw_value = value.clone();
    let stored = wprs_php::functions_php::maybe_serialize(&raw_value);
    do_action(
        ctx,
        "add_term_meta",
        &[
            Value::Int(id),
            Value::String(key.clone()),
            raw_value.clone(),
        ],
    );
    let sql = format!(
        "INSERT INTO {prefix}termmeta (term_id, meta_key, meta_value) VALUES ({id}, {}, {})",
        crate::quote(&key)?,
        term_meta_sql_value(&stored)?
    );
    let Ok(affected) = ctx.query_execute(&sql) else {
        return Ok(Value::Bool(false));
    };
    if affected == 0 {
        return Ok(Value::Bool(false));
    }
    let mid = ctx
        .query_column("SELECT LAST_INSERT_ID()")?
        .first()
        .map_or(0, |b| Value::String(b.clone()).to_int());
    let _ = ctx.cache().delete(&Value::Int(id), TERM_META_GROUP);
    do_action(
        ctx,
        "added_term_meta",
        &[
            Value::Int(mid),
            Value::Int(id),
            Value::String(key),
            raw_value,
        ],
    );
    Ok(Value::Int(mid))
}

/// `wp-includes/taxonomy.php::update_term_meta( $term_id, $meta_key, $meta_value, $prev_value = '' )`
/// = `update_metadata( 'term', ... )`.
pub fn update_term_meta<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    term_id: &Value,
    meta_key: &[u8],
    meta_value: &Value,
    prev_value: &Value,
) -> Result<Value, QueryError> {
    if wp_term_is_shared(ctx, term_id.to_int())? {
        return Ok(term_meta_shared_error(term_id));
    }
    if !term_meta_not_empty_key(meta_key) {
        return Ok(Value::Bool(false));
    }
    let Some(id) = meta_object_id(term_id) else {
        return Ok(Value::Bool(false));
    };
    if id == 0 {
        return Ok(Value::Bool(false));
    }
    let subtype = term_object_subtype(ctx, reg, id)?;
    let key = wprs_formatting::deep::wp_unslash(Value::String(meta_key.to_vec())).to_string_bytes();
    let value = wprs_formatting::deep::wp_unslash(meta_value.clone());
    let value = term_sanitize_meta(ctx, &key, value, &subtype);
    let check = apply_filters(
        ctx,
        "update_term_metadata",
        Value::Null,
        &[
            Value::Int(id),
            Value::String(key.clone()),
            value.clone(),
            prev_value.clone(),
        ],
    );
    if !matches!(check, Value::Null) {
        return Ok(Value::Bool(check.to_bool()));
    }
    if php_empty(prev_value)
        && let Some(Value::Array(old)) = term_get_metadata_raw(ctx, &Value::Int(id), &key, false)?
        && old.iter().count() == 1
        && old.get(&Key::Int(0)) == Some(&value)
    {
        return Ok(Value::Bool(false));
    }
    let prefix = ctx.table_prefix();
    let meta_ids: Vec<i64> = ctx
        .query_column(&format!(
            "SELECT meta_id FROM {prefix}termmeta WHERE meta_key = {} AND term_id = {id}",
            crate::quote(&key)?
        ))?
        .iter()
        .map(|b| Value::String(b.clone()).to_int())
        .collect();
    if meta_ids.is_empty() {
        return add_term_metadata(ctx, reg, term_id, meta_key, meta_value, false);
    }
    let raw_value = value.clone();
    let stored = wprs_php::functions_php::maybe_serialize(&raw_value);
    let mut where_sql = format!("term_id = {id} AND meta_key = {}", crate::quote(&key)?);
    if !php_empty(prev_value) {
        let prev = wprs_php::functions_php::maybe_serialize(prev_value);
        where_sql.push_str(&format!(
            " AND meta_value = {}",
            term_meta_sql_value(&prev)?
        ));
    }
    for meta_id in &meta_ids {
        do_action(
            ctx,
            "update_term_meta",
            &[
                text(&meta_id.to_string()),
                Value::Int(id),
                Value::String(key.clone()),
                raw_value.clone(),
            ],
        );
    }
    let sql = format!(
        "UPDATE {prefix}termmeta SET meta_value = {} WHERE {where_sql}",
        term_meta_sql_value(&stored)?
    );
    let Ok(affected) = ctx.query_execute(&sql) else {
        return Ok(Value::Bool(false));
    };
    if affected == 0 {
        return Ok(Value::Bool(false));
    }
    let _ = ctx.cache().delete(&Value::Int(id), TERM_META_GROUP);
    for meta_id in &meta_ids {
        do_action(
            ctx,
            "updated_term_meta",
            &[
                text(&meta_id.to_string()),
                Value::Int(id),
                Value::String(key.clone()),
                raw_value.clone(),
            ],
        );
    }
    Ok(Value::Bool(true))
}

/// `wp-includes/taxonomy.php::delete_term_meta( $term_id, $meta_key, $meta_value = '' )`
/// = `delete_metadata( 'term', ... )`.
pub fn delete_term_meta<C: QueryContext>(
    ctx: &mut C,
    term_id: &Value,
    meta_key: &[u8],
    meta_value: &Value,
) -> Result<Value, QueryError> {
    if !term_meta_not_empty_key(meta_key) {
        return Ok(Value::Bool(false));
    }
    let Some(id) = meta_object_id(term_id) else {
        return Ok(Value::Bool(false));
    };
    if id == 0 {
        return Ok(Value::Bool(false));
    }
    let key = wprs_formatting::deep::wp_unslash(Value::String(meta_key.to_vec())).to_string_bytes();
    let value = wprs_formatting::deep::wp_unslash(meta_value.clone());
    let check = apply_filters(
        ctx,
        "delete_term_metadata",
        Value::Null,
        &[
            Value::Int(id),
            Value::String(key.clone()),
            value.clone(),
            Value::Bool(false),
        ],
    );
    if !matches!(check, Value::Null) {
        return Ok(Value::Bool(check.to_bool()));
    }
    let stored = wprs_php::functions_php::maybe_serialize(&value);
    let prefix = ctx.table_prefix();
    let mut query = format!(
        "SELECT meta_id FROM {prefix}termmeta WHERE meta_key = {} AND term_id = {id}",
        crate::quote(&key)?
    );
    let has_value = match &stored {
        Value::Null | Value::Bool(false) => false,
        Value::String(s) => !s.is_empty(),
        _ => true,
    };
    if has_value {
        query.push_str(&format!(
            " AND meta_value = {}",
            term_meta_sql_value(&stored)?
        ));
    }
    let meta_ids: Vec<i64> = ctx
        .query_column(&query)?
        .iter()
        .map(|b| Value::String(b.clone()).to_int())
        .collect();
    if meta_ids.is_empty() {
        return Ok(Value::Bool(false));
    }
    let mut id_values = PhpArray::new();
    for (i, mid) in meta_ids.iter().enumerate() {
        id_values.insert(Key::Int(i as i64), text(&mid.to_string()));
    }
    do_action(
        ctx,
        "delete_term_meta",
        &[
            Value::Array(id_values.clone()),
            Value::Int(id),
            Value::String(key.clone()),
            value.clone(),
        ],
    );
    let list = meta_ids
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let Ok(count) = ctx.query_execute(&format!(
        "DELETE FROM {prefix}termmeta WHERE meta_id IN( {list} )"
    )) else {
        return Ok(Value::Bool(false));
    };
    if count == 0 {
        return Ok(Value::Bool(false));
    }
    let _ = ctx
        .cache()
        .read_multiple(&[Value::Int(id)], TERM_META_GROUP, true);
    do_action(
        ctx,
        "deleted_term_meta",
        &[
            Value::Array(id_values),
            Value::Int(id),
            Value::String(key),
            value,
        ],
    );
    Ok(Value::Bool(true))
}

/// `wp-includes/taxonomy.php::get_objects_in_term( $term_ids, $taxonomies, $args = array() )`.
pub fn get_objects_in_term<C: QueryContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    term_ids_in: &Value,
    taxonomies_in: &Value,
    args_in: &Value,
) -> Result<Value, QueryError> {
    let term_ids: Vec<i64> = match term_ids_in {
        Value::Array(a) => a.iter().map(|(_, v)| v.to_int()).collect(),
        other => vec![other.to_int()],
    };
    let taxonomies: Vec<Vec<u8>> = match taxonomies_in {
        Value::Array(a) => a.iter().map(|(_, v)| v.to_string_bytes()).collect(),
        other => vec![other.to_string_bytes()],
    };
    for tax in &taxonomies {
        if !taxonomy_exists(reg, &Value::String(tax.clone())) {
            return Ok(wp_error("invalid_taxonomy", "Invalid taxonomy.", None));
        }
    }

    let mut defaults = PhpArray::new();
    put(&mut defaults, "order", text("ASC"));
    let args = wp_parse_args(ctx, args_in, &Value::Array(defaults));
    let order = if get(&args, "order")
        .map(Value::to_string_bytes)
        .is_some_and(|s| s.eq_ignore_ascii_case(b"desc"))
    {
        "DESC"
    } else {
        "ASC"
    };

    let tax_sql = format!(
        "'{}'",
        taxonomies
            .iter()
            .map(|t| String::from_utf8_lossy(&wprs_db::esc_sql(t)).into_owned())
            .collect::<Vec<_>>()
            .join("', '")
    );
    let tid_sql = format!(
        "'{}'",
        term_ids
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join("', '")
    );

    let prefix = ctx.table_prefix();
    let sql = format!(
        "SELECT tr.object_id FROM {prefix}term_relationships AS tr INNER JOIN {prefix}term_taxonomy AS tt ON tr.term_taxonomy_id = tt.term_taxonomy_id WHERE tt.taxonomy IN ({tax_sql}) AND tt.term_id IN ({tid_sql}) ORDER BY tr.object_id {order}"
    );
    let last_changed = ctx.cache().get_last_changed(b"terms");
    let cache_key = format!(
        "get_objects_in_term:{}",
        wprs_php::functions::md5_hex(sql.as_bytes())
    );
    if let Ok(Some(cached)) =
        ctx.cache()
            .get_salted(&text(&cache_key), b"term-queries", &[last_changed])
    {
        return Ok(match cached {
            Value::Array(a) => Value::Array(a),
            _ => Value::Array(PhpArray::new()),
        });
    }

    let col = ctx.query_column(&sql)?;
    let mut arr = PhpArray::new();
    for (i, b) in col.into_iter().enumerate() {
        arr.insert(Key::Int(i as i64), Value::String(b));
    }
    let val = Value::Array(arr);
    let _ = ctx.cache().set_salted(
        &text(&cache_key),
        val.clone(),
        b"term-queries",
        &[last_changed],
        0,
    );
    Ok(val)
}

/// `wp-includes/taxonomy.php::wp_get_object_terms( $object_ids, $taxonomies, $args = array() )`.
pub fn wp_get_object_terms<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    object_ids_in: &Value,
    taxonomies_in: &Value,
    args_in: &Value,
) -> Result<Value, QueryError> {
    if php_empty(object_ids_in) || php_empty(taxonomies_in) {
        return Ok(Value::Array(PhpArray::new()));
    }
    let mut taxonomies: Vec<Vec<u8>> = match taxonomies_in {
        Value::Array(a) => a.iter().map(|(_, v)| v.to_string_bytes()).collect(),
        other => vec![other.to_string_bytes()],
    };
    for tax in &taxonomies {
        if !taxonomy_exists(reg, &Value::String(tax.clone())) {
            return Ok(wp_error("invalid_taxonomy", "Invalid taxonomy.", None));
        }
    }
    let object_ids: Vec<i64> = match object_ids_in {
        Value::Array(a) => a.iter().map(|(_, v)| v.to_int()).collect(),
        other => vec![other.to_int()],
    };

    let mut defaults = PhpArray::new();
    put(&mut defaults, "update_term_meta_cache", Value::Bool(false));
    let mut args = wp_parse_args(ctx, args_in, &Value::Array(defaults));

    let mut oids_arr = PhpArray::new();
    for (i, &id) in object_ids.iter().enumerate() {
        oids_arr.insert(Key::Int(i as i64), Value::Int(id));
    }
    let mut tax_arr = PhpArray::new();
    for (i, t) in taxonomies.iter().enumerate() {
        tax_arr.insert(Key::Int(i as i64), Value::String(t.clone()));
    }
    let filtered_args = apply_filters(
        ctx,
        "wp_get_object_terms_args",
        Value::Array(args),
        &[Value::Array(oids_arr.clone()), Value::Array(tax_arr)],
    );
    args = match filtered_args {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    };

    let mut terms_out = PhpArray::new();
    if taxonomies.len() > 1 {
        let mut keep = Vec::new();
        for tax in taxonomies {
            let extra = reg.get(&tax).and_then(|t| match &t.args {
                Value::Array(a) => Some(a.clone()),
                _ => None,
            });
            if let Some(t_args) = extra {
                let mut merged = args.clone();
                for (k, v) in t_args.iter() {
                    merged.insert(k.clone(), v.clone());
                }
                if merged != args {
                    let sub = wp_get_object_terms(
                        ctx,
                        reg,
                        &Value::Array(oids_arr.clone()),
                        &Value::String(tax),
                        &Value::Array(merged),
                    )?;
                    if let Value::Array(sub_arr) = sub {
                        for (_, v) in sub_arr.iter() {
                            let idx = terms_out.iter().count() as i64;
                            terms_out.insert(Key::Int(idx), v.clone());
                        }
                    }
                    continue;
                }
            }
            keep.push(tax);
        }
        taxonomies = keep;
    } else if let Some(first_tax) = taxonomies.first()
        && let Some(t_obj) = reg.get(first_tax)
        && let Value::Array(t_args) = &t_obj.args
    {
        for (k, v) in t_args.iter() {
            args.insert(k.clone(), v.clone());
        }
    }

    let mut tax_arr2 = PhpArray::new();
    for (i, t) in taxonomies.iter().enumerate() {
        tax_arr2.insert(Key::Int(i as i64), Value::String(t.clone()));
    }
    put(&mut args, "taxonomy", Value::Array(tax_arr2.clone()));
    put(&mut args, "object_ids", Value::Array(oids_arr.clone()));

    let mut result_val = Value::Array(terms_out);
    if !taxonomies.is_empty() {
        let from_remaining = get_terms(ctx, reg, &Value::Array(args.clone()), &text(""))?;
        let fields = get(&args, "fields")
            .map(Value::to_string_bytes)
            .unwrap_or_default();
        if let (Value::Array(mut cur), Value::Array(rem)) = (result_val, from_remaining) {
            if fields.starts_with(b"id=>") {
                for (k, v) in rem.iter() {
                    if cur.get(k).is_none() {
                        cur.insert(k.clone(), v.clone());
                    }
                }
            } else {
                for (_, v) in rem.iter() {
                    let idx = cur.iter().count() as i64;
                    cur.insert(Key::Int(idx), v.clone());
                }
            }
            result_val = Value::Array(cur);
        } else {
            result_val = Value::Array(PhpArray::new());
        }
    }

    let result_val = apply_filters(
        ctx,
        "get_object_terms",
        result_val,
        &[
            Value::Array(oids_arr),
            Value::Array(tax_arr2),
            Value::Array(args.clone()),
        ],
    );

    let oids_str = object_ids
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let tax_sql = format!(
        "'{}'",
        taxonomies
            .iter()
            .map(|t| String::from_utf8_lossy(&wprs_db::esc_sql(t)).into_owned())
            .collect::<Vec<_>>()
            .join("', '")
    );
    Ok(apply_filters(
        ctx,
        "wp_get_object_terms",
        result_val,
        &[text(&oids_str), text(&tax_sql), Value::Array(args)],
    ))
}

/// `wp-includes/taxonomy.php::is_object_in_term( $object_id, $taxonomy, $terms = null )`.
pub fn is_object_in_term<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    object_id: &Value,
    taxonomy: &[u8],
    terms_in: &Value,
) -> Result<Value, QueryError> {
    let oid = object_id.to_int();
    if oid == 0 {
        return Ok(wp_error("invalid_object", "Invalid object ID.", None));
    }

    let group = format!("{}_relationships", String::from_utf8_lossy(taxonomy));
    let cached = ctx.cache().get(&Value::Int(oid), group.as_bytes(), false);
    let object_terms: Vec<Value> = match cached {
        Ok(l) if l.found => match l.value {
            Value::Array(ids) => {
                let mut list = Vec::new();
                for (_, id) in ids.iter() {
                    let t = get_term(ctx, reg, id, taxonomy, Output::Object, b"raw")?;
                    if is_wp_error(&t) {
                        return Ok(t);
                    }
                    if matches!(t, Value::Object { .. }) {
                        list.push(t);
                    }
                }
                list
            }
            _ => Vec::new(),
        },
        _ => {
            let mut qargs = PhpArray::new();
            put(&mut qargs, "update_term_meta_cache", Value::Bool(false));
            let fetched = wp_get_object_terms(
                ctx,
                reg,
                &Value::Int(oid),
                &Value::String(taxonomy.to_vec()),
                &Value::Array(qargs),
            )?;
            if is_wp_error(&fetched) {
                return Ok(fetched);
            }
            let list: Vec<Value> = match fetched {
                Value::Array(a) => a.iter().map(|(_, v)| v.clone()).collect(),
                _ => Vec::new(),
            };
            let mut plucked = PhpArray::new();
            for (i, t) in list.iter().enumerate() {
                if let Value::Object { properties, .. } = t {
                    let tid = properties.get_bytes(b"term_id").map_or(0, Value::to_int);
                    plucked.insert(Key::Int(i as i64), Value::Int(tid));
                }
            }
            let _ = ctx
                .cache()
                .set(&Value::Int(oid), Value::Array(plucked), group.as_bytes(), 0);
            list
        }
    };

    if object_terms.is_empty() {
        return Ok(Value::Bool(false));
    }
    if php_empty(terms_in) {
        return Ok(Value::Bool(true));
    }

    let terms_list: Vec<Value> = match terms_in {
        Value::Array(a) => a.iter().map(|(_, v)| v.clone()).collect(),
        other => vec![other.clone()],
    };
    let mut ints: Vec<i64> = Vec::new();
    let mut strs: Vec<Vec<u8>> = Vec::new();
    for t in terms_list {
        match t {
            Value::Int(n) => ints.push(n),
            other => strs.push(other.to_string_bytes()),
        }
    }
    let numeric_strs: Vec<i64> = strs
        .iter()
        .filter_map(|s| std::str::from_utf8(s).ok()?.trim().parse::<f64>().ok())
        .map(|f| f as i64)
        .collect();

    for ot in &object_terms {
        let Value::Object { properties, .. } = ot else {
            continue;
        };
        let tid = properties.get_bytes(b"term_id").map_or(0, Value::to_int);
        let name = properties
            .get_bytes(b"name")
            .map(Value::to_string_bytes)
            .unwrap_or_default();
        let slug = properties
            .get_bytes(b"slug")
            .map(Value::to_string_bytes)
            .unwrap_or_default();

        if !ints.is_empty() && ints.contains(&tid) {
            return Ok(Value::Bool(true));
        }
        if !strs.is_empty() {
            if numeric_strs.contains(&tid) {
                return Ok(Value::Bool(true));
            }
            if strs.iter().any(|s| s == &name) {
                return Ok(Value::Bool(true));
            }
            if strs.iter().any(|s| s == &slug) {
                return Ok(Value::Bool(true));
            }
        }
    }
    Ok(Value::Bool(false))
}

/// `wp-includes/taxonomy.php::term_exists( $term, $taxonomy = '', $parent_term = null )`.
pub fn term_exists<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    term: &Value,
    taxonomy: &[u8],
    parent_term: &Value,
) -> Result<Value, QueryError> {
    if matches!(term, Value::Null) {
        return Ok(Value::Null);
    }

    let mut defaults = PhpArray::new();
    put(&mut defaults, "get", text("all"));
    put(&mut defaults, "fields", text("ids"));
    put(&mut defaults, "number", Value::Int(1));
    put(&mut defaults, "update_term_meta_cache", Value::Bool(false));
    put(&mut defaults, "order", text("ASC"));
    put(&mut defaults, "orderby", text("term_id"));
    put(&mut defaults, "suppress_filter", Value::Bool(true));
    if !taxonomy.is_empty() {
        put(&mut defaults, "taxonomy", Value::String(taxonomy.to_vec()));
        put(&mut defaults, "fields", text("all"));
    }

    let filtered = apply_filters(
        ctx,
        "term_exists_default_query_args",
        Value::Array(defaults),
        &[
            term.clone(),
            Value::String(taxonomy.to_vec()),
            parent_term.clone(),
        ],
    );
    defaults = match filtered {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    };

    let parent_is_numeric = matches!(parent_term, Value::Int(_) | Value::Float(_))
        || matches!(parent_term, Value::String(s) if std::str::from_utf8(s).ok().is_some_and(|t| t.trim().parse::<f64>().is_ok()));
    if !taxonomy.is_empty() && parent_is_numeric {
        put(&mut defaults, "parent", Value::Int(parent_term.to_int()));
    }

    let terms = if let Value::Int(tid) = term {
        if *tid == 0 {
            return Ok(Value::Int(0));
        }
        let mut inc = PhpArray::new();
        inc.insert(Key::Int(0), Value::Int(*tid));
        let mut over = PhpArray::new();
        put(&mut over, "include", Value::Array(inc));
        let args = wp_parse_args(ctx, &Value::Array(over), &Value::Array(defaults));
        get_terms(ctx, reg, &Value::Array(args), &text(""))?
    } else {
        let unslashed = wprs_formatting::deep::wp_unslash(term.clone()).to_string_bytes();
        let trimmed = String::from_utf8_lossy(&unslashed)
            .trim()
            .as_bytes()
            .to_vec();
        if trimmed.is_empty() {
            return Ok(Value::Null);
        }
        let slug = sanitize_title_save(ctx, &trimmed)?;
        let mut over = PhpArray::new();
        put(&mut over, "slug", Value::String(slug));
        let args = wp_parse_args(ctx, &Value::Array(over), &Value::Array(defaults.clone()));
        let first = get_terms(ctx, reg, &Value::Array(args), &text(""))?;
        if php_empty(&first) || is_wp_error(&first) {
            let mut over2 = PhpArray::new();
            put(&mut over2, "name", Value::String(trimmed));
            let args2 = wp_parse_args(ctx, &Value::Array(over2), &Value::Array(defaults));
            get_terms(ctx, reg, &Value::Array(args2), &text(""))?
        } else {
            first
        }
    };

    if php_empty(&terms) || is_wp_error(&terms) {
        return Ok(Value::Null);
    }
    let Value::Array(arr) = terms else {
        return Ok(Value::Null);
    };
    let Some((_, first)) = arr.iter().next() else {
        return Ok(Value::Null);
    };

    if !taxonomy.is_empty() {
        let Value::Object { properties, .. } = first else {
            return Ok(Value::Null);
        };
        let tid = properties.get_bytes(b"term_id").map_or(0, Value::to_int);
        let ttid = properties
            .get_bytes(b"term_taxonomy_id")
            .map_or(0, Value::to_int);
        let mut out = PhpArray::new();
        put(
            &mut out,
            "term_id",
            Value::String(tid.to_string().into_bytes()),
        );
        put(
            &mut out,
            "term_taxonomy_id",
            Value::String(ttid.to_string().into_bytes()),
        );
        return Ok(Value::Array(out));
    }

    Ok(Value::String(first.to_string_bytes()))
}

/// `wp-includes/taxonomy.php::wp_unique_term_slug( $slug, $term )`.
pub fn wp_unique_term_slug<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    slug_in: &[u8],
    term: &Value,
) -> Result<Vec<u8>, QueryError> {
    let mut slug = slug_in.to_vec();
    let original_slug = slug.clone();

    let (term_tax, term_parent, term_id) = match term {
        Value::Object { properties, .. } => (
            properties
                .get_bytes(b"taxonomy")
                .map(Value::to_string_bytes)
                .unwrap_or_default(),
            properties.get_bytes(b"parent").map_or(0, Value::to_int),
            properties.get_bytes(b"term_id").map_or(0, Value::to_int),
        ),
        _ => (Vec::new(), 0, 0),
    };

    let mut needs_suffix = true;
    let exists_any = term_exists(ctx, reg, &Value::String(slug.clone()), b"", &Value::Null)?;
    let db_version = wprs_options::get(ctx, "db_version", None)?.to_int();
    if !exists_any.to_bool()
        || (db_version >= 30133
            && !get_term_by(
                ctx,
                reg,
                b"slug",
                &Value::String(slug.clone()),
                &term_tax,
                Output::Object,
                b"raw",
            )?
            .to_bool())
    {
        needs_suffix = false;
    }

    let mut parent_suffix = Vec::new();
    if needs_suffix
        && model::is_taxonomy_hierarchical(reg, &Value::String(term_tax.clone()))
        && term_parent != 0
    {
        let mut the_parent = term_parent;
        while the_parent != 0 {
            let parent_term = get_term(
                ctx,
                reg,
                &Value::Int(the_parent),
                &term_tax,
                Output::Object,
                b"raw",
            )?;
            if is_wp_error(&parent_term) || php_empty(&parent_term) {
                break;
            }
            let (pslug, pparent) = match &parent_term {
                Value::Object { properties, .. } => (
                    properties
                        .get_bytes(b"slug")
                        .map(Value::to_string_bytes)
                        .unwrap_or_default(),
                    properties.get_bytes(b"parent").map_or(0, Value::to_int),
                ),
                _ => break,
            };
            parent_suffix.push(b'-');
            parent_suffix.extend_from_slice(&pslug);
            let mut candidate = slug.clone();
            candidate.extend_from_slice(&parent_suffix);
            if !term_exists(ctx, reg, &Value::String(candidate), b"", &Value::Null)?.to_bool() {
                break;
            }
            if pparent == 0 {
                break;
            }
            the_parent = pparent;
        }
    }

    let is_bad = apply_filters(
        ctx,
        "wp_unique_term_slug_is_bad_slug",
        Value::Bool(needs_suffix),
        &[Value::String(slug.clone()), term.clone()],
    )
    .to_bool();

    if is_bad {
        if !parent_suffix.is_empty() {
            slug.extend_from_slice(&parent_suffix);
        }
        let prefix = ctx.table_prefix();
        let check_sql = if term_id != 0 {
            format!(
                "SELECT slug FROM {prefix}terms WHERE slug = {} AND term_id != {term_id}",
                crate::quote(&slug)?
            )
        } else {
            format!(
                "SELECT slug FROM {prefix}terms WHERE slug = {}",
                crate::quote(&slug)?
            )
        };
        if !ctx.query_column(&check_sql)?.is_empty() {
            let mut num = 2i64;
            loop {
                let mut alt = slug.clone();
                alt.extend_from_slice(format!("-{num}").as_bytes());
                num += 1;
                let alt_sql = format!(
                    "SELECT slug FROM {prefix}terms WHERE slug = {}",
                    crate::quote(&alt)?
                );
                if ctx.query_column(&alt_sql)?.is_empty() {
                    slug = alt;
                    break;
                }
            }
        }
    }

    let final_slug = apply_filters(
        ctx,
        "wp_unique_term_slug",
        Value::String(slug),
        &[term.clone(), Value::String(original_slug)],
    );
    Ok(final_slug.to_string_bytes())
}

/// `wp-includes/taxonomy.php::_update_generic_term_count( $terms, $taxonomy )`.
pub fn _update_generic_term_count<C: QueryContext>(
    ctx: &mut C,
    terms_in: &Value,
    taxonomy: &TaxonomyObject,
) -> Result<(), QueryError> {
    let tt_ids: Vec<i64> = match terms_in {
        Value::Array(a) => a.iter().map(|(_, v)| v.to_int()).collect(),
        other => vec![other.to_int()],
    };
    let prefix = ctx.table_prefix();
    let tax_name = Value::String(taxonomy.name.clone());
    for ttid in tt_ids {
        let sql = format!(
            "SELECT COUNT(*) FROM {prefix}term_relationships WHERE term_taxonomy_id = {ttid}"
        );
        let count_bytes = ctx
            .query_column(&sql)?
            .into_iter()
            .next()
            .unwrap_or_else(|| b"0".to_vec());
        let count_val = Value::String(count_bytes.clone());
        let count_int = count_val.to_int();

        do_action(
            ctx,
            "update_term_count",
            &[Value::Int(ttid), tax_name.clone(), count_val],
        );
        do_action(
            ctx,
            "edit_term_taxonomy",
            &[
                Value::Int(ttid),
                tax_name.clone(),
                Value::Array(PhpArray::new()),
            ],
        );
        let upd = format!(
            "UPDATE {prefix}term_taxonomy SET count = {count_int} WHERE term_taxonomy_id = {ttid}"
        );
        let _ = ctx.query_execute(&upd)?;
        do_action(
            ctx,
            "edited_term_taxonomy",
            &[
                Value::Int(ttid),
                tax_name.clone(),
                Value::Array(PhpArray::new()),
            ],
        );
    }
    Ok(())
}

/// `wp-includes/taxonomy.php::get_term_link( $term, $taxonomy = '' )`.
pub fn get_term_link<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    term_in: &Value,
    taxonomy: &[u8],
) -> Result<Value, QueryError> {
    let term = if matches!(term_in, Value::Object { .. }) {
        term_in.clone()
    } else if matches!(term_in, Value::Int(_)) {
        get_term(ctx, reg, term_in, taxonomy, Output::Object, b"raw")?
    } else {
        get_term_by(ctx, reg, b"slug", term_in, taxonomy, Output::Object, b"raw")?
    };

    let term = if !matches!(term, Value::Object { .. }) {
        wp_error("invalid_term", "Empty Term.", None)
    } else {
        term
    };
    if is_wp_error(&term) {
        return Ok(term);
    }

    let (term_id, term_tax, slug) = match &term {
        Value::Object { properties, .. } => (
            properties.get_bytes(b"term_id").map_or(0, Value::to_int),
            properties
                .get_bytes(b"taxonomy")
                .map(Value::to_string_bytes)
                .unwrap_or_default(),
            properties
                .get_bytes(b"slug")
                .map(Value::to_string_bytes)
                .unwrap_or_default(),
        ),
        _ => (0, Vec::new(), Vec::new()),
    };

    let tax_str = String::from_utf8_lossy(&term_tax);
    let rw = Rewrite::load(ctx)?;
    let initial_link = match rw.extra_permastruct(&tax_str) {
        Some(ps) => text(ps),
        None => Value::Bool(false),
    };
    let filtered_link = apply_filters(
        ctx,
        "pre_term_link",
        initial_link,
        std::slice::from_ref(&term),
    );
    let home = wprs_options::get(ctx, "home", None)?.to_string_bytes();
    let home_base = String::from_utf8_lossy(&home)
        .trim_end_matches('/')
        .to_string();

    let t_obj = reg.get(&term_tax);
    let mut termlink = if php_empty(&filtered_link) {
        let query_part = if term_tax == b"category" {
            format!("?cat={term_id}")
        } else if let Some(qv) =
            t_obj.and_then(|t| t.query_var.to_bool().then(|| t.query_var.to_string_bytes()))
        {
            format!(
                "?{}={}",
                String::from_utf8_lossy(&qv),
                String::from_utf8_lossy(&slug)
            )
        } else {
            format!(
                "?taxonomy={tax_str}&term={}",
                String::from_utf8_lossy(&slug)
            )
        };
        format!("{home_base}/{query_part}")
    } else {
        let mut link = String::from_utf8_lossy(&filtered_link.to_string_bytes()).into_owned();
        let rw_hier = t_obj
            .and_then(|t| match &t.rewrite {
                Value::Array(a) => a.get_bytes(b"hierarchical").map(Value::to_bool),
                _ => None,
            })
            .unwrap_or(false);
        let replacement = if rw_hier {
            let mut slugs = Vec::new();
            let mut cur_id = term_id;
            let mut visited = HashSet::new();
            visited.insert(cur_id);
            let mut cur_parent = match &term {
                Value::Object { properties, .. } => {
                    properties.get_bytes(b"parent").map_or(0, Value::to_int)
                }
                _ => 0,
            };
            while cur_parent != 0 && visited.insert(cur_parent) {
                let anc = get_term(
                    ctx,
                    reg,
                    &Value::Int(cur_parent),
                    &term_tax,
                    Output::Object,
                    b"raw",
                )?;
                if let Value::Object { properties, .. } = anc {
                    slugs.push(
                        String::from_utf8_lossy(
                            &properties
                                .get_bytes(b"slug")
                                .map(Value::to_string_bytes)
                                .unwrap_or_default(),
                        )
                        .into_owned(),
                    );
                    cur_id = cur_parent;
                    let _ = cur_id;
                    cur_parent = properties.get_bytes(b"parent").map_or(0, Value::to_int);
                } else {
                    break;
                }
            }
            slugs.reverse();
            slugs.push(String::from_utf8_lossy(&slug).into_owned());
            slugs.join("/")
        } else {
            String::from_utf8_lossy(&slug).into_owned()
        };
        link = link.replace(&format!("%{tax_str}%"), &replacement);
        let trimmed = link.trim_matches('/');
        if rw.use_trailing_slashes {
            format!("{home_base}/{trimmed}/")
        } else {
            format!("{home_base}/{trimmed}")
        }
    };

    if term_tax == b"post_tag" {
        let f = apply_filters(ctx, "tag_link", text(&termlink), &[Value::Int(term_id)]);
        termlink = String::from_utf8_lossy(&f.to_string_bytes()).into_owned();
    } else if term_tax == b"category" {
        let f = apply_filters(
            ctx,
            "category_link",
            text(&termlink),
            &[Value::Int(term_id)],
        );
        termlink = String::from_utf8_lossy(&f.to_string_bytes()).into_owned();
    }

    Ok(apply_filters(
        ctx,
        "term_link",
        text(&termlink),
        &[term, Value::String(term_tax)],
    ))
}

/// `wp-includes/taxonomy.php::get_post_taxonomies( $post = 0 )`.
pub fn get_post_taxonomies<C: QueryContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    post_in: &Value,
) -> Result<Value, QueryError> {
    let post_type = resolve_post_type(ctx, post_in)?;
    let Some(pt) = post_type else {
        return Ok(Value::Array(PhpArray::new()));
    };
    let mut out = PhpArray::new();
    for (i, tax) in model::get_object_taxonomies(reg, &Value::String(pt), b"names")
        .iter()
        .enumerate()
    {
        out.insert(Key::Int(i as i64), tax.1.clone());
    }
    Ok(Value::Array(out))
}

fn resolve_post_id_and_type<C: QueryContext>(
    ctx: &mut C,
    post_in: &Value,
) -> Result<Option<(i64, Vec<u8>)>, QueryError> {
    if let Value::Object { properties, .. } = post_in {
        let pid = properties.get_bytes(b"ID").map_or(0, Value::to_int);
        let pt = properties
            .get_bytes(b"post_type")
            .map(Value::to_string_bytes)
            .unwrap_or_default();
        if pid > 0 && !pt.is_empty() {
            return Ok(Some((pid, pt)));
        }
    }
    let pid = post_in.to_int();
    if pid <= 0 {
        return Ok(None);
    }
    let prefix = ctx.table_prefix();
    let sql = format!("SELECT ID, post_type FROM {prefix}posts WHERE ID = {pid} LIMIT 1");
    let rows = ctx.query_rows(&sql)?;
    let Some(row) = rows.first() else {
        return Ok(None);
    };
    let mut pt = Vec::new();
    for (col, val) in row {
        if col == "post_type" {
            pt = val.clone().unwrap_or_default();
        }
    }
    Ok(Some((pid, pt)))
}

fn resolve_post_type<C: QueryContext>(
    ctx: &mut C,
    post_in: &Value,
) -> Result<Option<Vec<u8>>, QueryError> {
    Ok(resolve_post_id_and_type(ctx, post_in)?.map(|(_, pt)| pt))
}

/// `wp-includes/taxonomy.php::get_the_taxonomies( $post = 0, $args = array() )`.
pub fn get_the_taxonomies<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    post_in: &Value,
    args_in: &Value,
) -> Result<Value, QueryError> {
    let mut defaults = PhpArray::new();
    put(&mut defaults, "template", text("%s: %l."));
    put(
        &mut defaults,
        "term_template",
        text("<a href=\"%1$s\">%2$s</a>"),
    );
    let args = wp_parse_args(ctx, args_in, &Value::Array(defaults));
    let default_template = get(&args, "template")
        .map(Value::to_string_bytes)
        .unwrap_or_else(|| b"%s: %l.".to_vec());
    let default_term_template = get(&args, "term_template")
        .map(Value::to_string_bytes)
        .unwrap_or_else(|| b"<a href=\"%1$s\">%2$s</a>".to_vec());

    let mut taxonomies_out = PhpArray::new();
    let Some((pid, pt)) = resolve_post_id_and_type(ctx, post_in)? else {
        return Ok(Value::Array(taxonomies_out));
    };

    let tax_names = model::get_object_taxonomies(reg, &Value::String(pt), b"names");
    for (_, tax_val) in tax_names.iter() {
        let tax_bytes = tax_val.to_string_bytes();
        let t_obj = reg.get(&tax_bytes);
        let label = t_obj
            .filter(|t| !t.label.is_empty())
            .map_or_else(|| tax_bytes.clone(), |t| t.label.clone());
        let t_args = t_obj
            .map(|t| t.args.clone())
            .filter(|v| !php_empty(v))
            .unwrap_or_else(|| Value::Array(PhpArray::new()));

        let terms: Vec<Value> = match get_object_term_cache(ctx, reg, pid, &tax_bytes)? {
            Value::Array(a) => a.iter().map(|(_, v)| v.clone()).collect(),
            _ => match wp_get_object_terms(
                ctx,
                reg,
                &Value::Int(pid),
                &Value::String(tax_bytes.clone()),
                &t_args,
            )? {
                Value::Array(a) => a.iter().map(|(_, v)| v.clone()).collect(),
                _ => Vec::new(),
            },
        };

        let mut links = PhpArray::new();
        for (i, term) in terms.iter().enumerate() {
            let link_val = get_term_link(ctx, reg, term, b"")?;
            let link_esc = wprs_formatting::escaping::esc_attr(ctx, &link_val.to_string_bytes())?;
            let name = match term {
                Value::Object { properties, .. } => properties
                    .get_bytes(b"name")
                    .cloned()
                    .unwrap_or_else(|| text("")),
                _ => text(""),
            };
            let formatted = wprs_formatting::strings::wp_sprintf(
                ctx,
                &default_term_template,
                &[link_esc, name],
            )
            .unwrap_or_default();
            links.insert(Key::Int(i as i64), Value::String(formatted));
        }

        if links.iter().next().is_some() {
            let mut terms_arr = PhpArray::new();
            for (i, t) in terms.into_iter().enumerate() {
                terms_arr.insert(Key::Int(i as i64), t);
            }
            let rendered = wprs_formatting::strings::wp_sprintf(
                ctx,
                &default_template,
                &[
                    Value::String(label),
                    Value::Array(links),
                    Value::Array(terms_arr),
                ],
            )
            .unwrap_or_default();
            taxonomies_out.insert(Key::from_bytes(tax_bytes), Value::String(rendered));
        }
    }

    Ok(Value::Array(taxonomies_out))
}

/// `wp-includes/taxonomy.php::the_taxonomies( $args = array() )` returning the echoed bytes.
pub fn the_taxonomies<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    args_in: &Value,
) -> Result<Vec<u8>, QueryError> {
    let mut defaults = PhpArray::new();
    put(&mut defaults, "post", Value::Int(0));
    put(&mut defaults, "before", text(""));
    put(&mut defaults, "sep", text(" "));
    put(&mut defaults, "after", text(""));
    let parsed = wp_parse_args(ctx, args_in, &Value::Array(defaults));

    let post = get(&parsed, "post").cloned().unwrap_or(Value::Int(0));
    let before = get(&parsed, "before")
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let sep = get(&parsed, "sep")
        .map(Value::to_string_bytes)
        .unwrap_or_else(|| b" ".to_vec());
    let after = get(&parsed, "after")
        .map(Value::to_string_bytes)
        .unwrap_or_default();

    let tax_map = get_the_taxonomies(ctx, reg, &post, &Value::Array(parsed))?;
    let mut out = before;
    if let Value::Array(arr) = tax_map {
        for (i, (_, v)) in arr.iter().enumerate() {
            if i > 0 {
                out.extend_from_slice(&sep);
            }
            out.extend_from_slice(&v.to_string_bytes());
        }
    }
    out.extend_from_slice(&after);
    Ok(out)
}

/// `get_object_term_cache( $id, $taxonomy )`: the cached terms of an object, `false` when
/// the relationship cache is empty, or the `WP_Error` of the first term that cannot be read.
pub fn get_object_term_cache<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    id: i64,
    taxonomy: &[u8],
) -> Result<Value, QueryError> {
    let group = format!("{}_relationships", String::from_utf8_lossy(taxonomy));
    let cached = ctx.cache().get(&Value::Int(id), group.as_bytes(), false);
    let Ok(lookup) = cached else {
        return Ok(Value::Bool(false));
    };
    if !lookup.found || matches!(lookup.value, Value::Bool(false)) {
        return Ok(Value::Bool(false));
    }
    let raw: Vec<Value> = match &lookup.value {
        Value::Array(a) => a.iter().map(|(_, v)| v.clone()).collect(),
        other => vec![other.clone()],
    };
    let mut term_ids: Vec<i64> = Vec::new();
    for entry in raw {
        match &entry {
            Value::Int(_) | Value::Float(_) | Value::String(_) if php_is_numeric(&entry) => {
                term_ids.push(entry.to_int());
            }
            Value::Object { properties, .. } => {
                if let Some(term_id) = properties.get_bytes(b"term_id") {
                    term_ids.push(term_id.to_int());
                }
            }
            _ => {}
        }
    }
    _prime_term_caches(ctx, &term_ids, true)?;
    let mut terms = PhpArray::new();
    for (i, term_id) in term_ids.iter().enumerate() {
        let term = get_term(
            ctx,
            reg,
            &Value::Int(*term_id),
            taxonomy,
            Output::Object,
            b"raw",
        )?;
        if is_wp_error(&term) {
            return Ok(term);
        }
        terms.insert(Key::Int(i as i64), term);
    }
    Ok(Value::Array(terms))
}
