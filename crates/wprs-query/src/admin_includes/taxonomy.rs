//! Category and tag helpers from pinned `wp-admin/includes/taxonomy.php`.

use wprs_formatting::{deep::wp_slash, escaping::EscapeContext, query_arg::wp_parse_args};
use wprs_hooks::apply_filters;
use wprs_model::taxonomy_api::{_make_cat_compat, TaxonomyRegistry};
use wprs_model::{
    post_api::post_type_exists,
    taxonomy_api::{is_taxonomy_hierarchical, taxonomy_exists},
};
use wprs_php::{Key, PhpArray, Value};

use crate::{
    QueryContext, QueryError,
    taxonomy_functions::{
        Output, get_object_term_cache, get_term, is_wp_error, php_empty, term_exists,
        term_is_ancestor_of_db, wp_error, wp_get_object_terms,
    },
    term_writes::{wp_insert_term, wp_update_term},
};

fn put(arr: &mut PhpArray, key: &str, value: Value) {
    arr.insert(Key::from_bytes(key.as_bytes().to_vec()), value);
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn get_in(arr: &PhpArray, key: &str) -> Value {
    arr.get_bytes(key.as_bytes())
        .cloned()
        .unwrap_or(Value::Null)
}

fn php_trim_is_empty(value: &Value) -> bool {
    value
        .to_string_bytes()
        .iter()
        .all(|c| matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0b))
}

/// `category_exists( $cat_name, $category_parent = null )`.
pub fn category_exists<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    cat_name: &Value,
    category_parent: &Value,
) -> Result<Value, QueryError> {
    let id = term_exists(ctx, reg, cat_name, b"category", category_parent)?;
    Ok(match &id {
        Value::Array(a) => get_in(a, "term_id"),
        _ => id,
    })
}

/// `get_category_to_edit( $id )`.
pub fn get_category_to_edit<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    id: &Value,
) -> Result<Value, QueryError> {
    let mut category = get_term(ctx, reg, id, b"category", Output::Object, b"edit")?;
    _make_cat_compat(&mut category);
    Ok(category)
}

/// `wp_create_category( $category_name, $category_parent = 0 )`.
pub fn wp_create_category<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    category_name: &Value,
    category_parent: &Value,
) -> Result<Value, QueryError> {
    let id = category_exists(ctx, reg, category_name, category_parent)?;
    if id.to_bool() {
        return Ok(Value::Int(id.to_int()));
    }
    let mut catarr = PhpArray::new();
    put(&mut catarr, "cat_name", category_name.clone());
    put(&mut catarr, "category_parent", category_parent.clone());
    wp_insert_category(ctx, reg, &Value::Array(catarr), false)
}

/// `wp_create_categories( $categories, $post_id = 0 )`; a non-zero `$post_id` needs
/// `wp_set_post_categories()`, which is not part of this module.
pub fn wp_create_categories<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    categories: &Value,
    post_id: i64,
) -> Result<Value, QueryError> {
    let mut cat_ids = Vec::new();
    if let Value::Array(list) = categories {
        for (_, category) in list.iter() {
            let id = category_exists(ctx, reg, category, &Value::Null)?;
            if id.to_bool() {
                cat_ids.push(id);
            } else {
                let id = wp_create_category(ctx, reg, category, &Value::Int(0))?;
                if id.to_bool() {
                    cat_ids.push(id);
                }
            }
        }
    }
    if post_id != 0 {
        return Err(QueryError::Unsupported("wp_set_post_categories"));
    }
    let mut out = PhpArray::new();
    for (i, id) in cat_ids.into_iter().enumerate() {
        out.insert(Key::Int(i as i64), id);
    }
    Ok(Value::Array(out))
}

/// `wp_insert_category( $catarr, $wp_error = false )`.
pub fn wp_insert_category<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    catarr: &Value,
    wp_error_flag: bool,
) -> Result<Value, QueryError> {
    let mut defaults = PhpArray::new();
    put(&mut defaults, "cat_ID", Value::Int(0));
    put(&mut defaults, "taxonomy", text("category"));
    put(&mut defaults, "cat_name", text(""));
    put(&mut defaults, "category_description", text(""));
    put(&mut defaults, "category_nicename", text(""));
    put(&mut defaults, "category_parent", text(""));
    let catarr = wp_parse_args(ctx, catarr, &Value::Array(defaults));
    if php_trim_is_empty(&get_in(&catarr, "cat_name")) {
        return Ok(if wp_error_flag {
            wp_error("cat_name", "You did not enter a category name.", None)
        } else {
            Value::Int(0)
        });
    }
    let cat_id = get_in(&catarr, "cat_ID").to_int();
    let update = cat_id != 0;
    let taxonomy = get_in(&catarr, "taxonomy").to_string_bytes();
    let name = get_in(&catarr, "cat_name");
    let description = get_in(&catarr, "category_description");
    let slug = get_in(&catarr, "category_nicename");
    let mut parent = get_in(&catarr, "category_parent").to_int();
    if parent < 0 {
        parent = 0;
    }
    if parent == 0
        || php_empty(&term_exists(
            ctx,
            reg,
            &Value::Int(parent),
            &taxonomy,
            &Value::Null,
        )?)
        || (cat_id != 0
            && term_is_ancestor_of_db(
                ctx,
                reg,
                &Value::Int(cat_id),
                &Value::Int(parent),
                &taxonomy,
            )?)
    {
        parent = 0;
    }
    let mut args = PhpArray::new();
    put(&mut args, "name", name.clone());
    put(&mut args, "slug", slug);
    put(&mut args, "parent", Value::Int(parent));
    put(&mut args, "description", description);
    let result = if update {
        wp_update_term(ctx, reg, cat_id, &taxonomy, &Value::Array(args))?
    } else {
        wp_insert_term(ctx, reg, &name, &taxonomy, &Value::Array(args))?
    };
    if is_wp_error(&result) {
        return Ok(if wp_error_flag { result } else { Value::Int(0) });
    }
    Ok(match &result {
        Value::Array(a) => get_in(a, "term_id"),
        _ => Value::Int(0),
    })
}

/// `wp_update_category( $catarr )`.
pub fn wp_update_category<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    catarr: &Value,
) -> Result<Value, QueryError> {
    let Value::Array(catarr_arr) = catarr else {
        return Ok(Value::Bool(false));
    };
    let cat_id = get_in(catarr_arr, "cat_ID").to_int();
    if let Some(parent) = catarr_arr.get_bytes(b"category_parent")
        && !matches!(parent, Value::Null)
        && cat_id == parent.to_int()
    {
        return Ok(Value::Bool(false));
    }
    let mut category = get_term(
        ctx,
        reg,
        &Value::Int(cat_id),
        b"category",
        Output::ArrayA,
        b"raw",
    )?;
    _make_cat_compat(&mut category);
    let category = wp_slash(category);
    let mut merged = match category {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    };
    for (k, v) in catarr_arr.iter() {
        merged.insert(k.clone(), v.clone());
    }
    wp_insert_category(ctx, reg, &Value::Array(merged), false)
}

/// `tag_exists( $tag_name )`.
pub fn tag_exists<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    tag_name: &Value,
) -> Result<Value, QueryError> {
    term_exists(ctx, reg, tag_name, b"post_tag", &Value::Null)
}

/// `wp_create_term( $tag_name, $taxonomy = 'post_tag' )`.
pub fn wp_create_term<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    tag_name: &Value,
    taxonomy: &[u8],
) -> Result<Value, QueryError> {
    let id = term_exists(ctx, reg, tag_name, taxonomy, &Value::Null)?;
    if id.to_bool() && !php_empty(&id) {
        return Ok(id);
    }
    wp_insert_term(ctx, reg, tag_name, taxonomy, &Value::Array(PhpArray::new()))
}

/// `wp_create_tag( $tag_name )`.
pub fn wp_create_tag<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    tag_name: &Value,
) -> Result<Value, QueryError> {
    wp_create_term(ctx, reg, tag_name, b"post_tag")
}

/// `get_tags_to_edit( $post_id, $taxonomy = 'post_tag' )`.
pub fn get_tags_to_edit<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    post_id: &Value,
    taxonomy: &[u8],
) -> Result<Value, QueryError> {
    get_terms_to_edit(ctx, reg, post_id, taxonomy)
}

/// `get_terms_to_edit( $post_id, $taxonomy = 'post_tag' )`.
pub fn get_terms_to_edit<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    post_id: &Value,
    taxonomy: &[u8],
) -> Result<Value, QueryError> {
    let post_id = post_id.to_int();
    if post_id == 0 {
        return Ok(Value::Bool(false));
    }
    let mut terms = get_object_term_cache(ctx, reg, post_id, taxonomy)?;
    if matches!(terms, Value::Bool(false)) {
        terms = wp_get_object_terms(
            ctx,
            reg,
            &Value::Int(post_id),
            &Value::String(taxonomy.to_vec()),
            &Value::Array(PhpArray::new()),
        )?;
        let mut ids = PhpArray::new();
        if let Value::Array(list) = &terms {
            for (k, term) in list.iter() {
                if let Value::Object { properties, .. } = term {
                    ids.insert(
                        k.clone(),
                        properties
                            .get_bytes(b"term_id")
                            .cloned()
                            .unwrap_or(Value::Null),
                    );
                }
            }
        }
        let group = format!("{}_relationships", String::from_utf8_lossy(taxonomy));
        let _ = ctx
            .cache()
            .add(&Value::Int(post_id), Value::Array(ids), group.as_bytes(), 0);
    }
    if php_empty(&terms) {
        return Ok(Value::Bool(false));
    }
    if is_wp_error(&terms) {
        return Ok(terms);
    }
    let mut names: Vec<Vec<u8>> = Vec::new();
    if let Value::Array(list) = &terms {
        for (_, term) in list.iter() {
            if let Value::Object { properties, .. } = term {
                names.push(
                    properties
                        .get_bytes(b"name")
                        .map(Value::to_string_bytes)
                        .unwrap_or_default(),
                );
            }
        }
    }
    let joined = names.join(&b","[..]);
    let escaped = wprs_formatting::escaping::esc_attr(ctx, &joined)?;
    Ok(apply_filters(
        ctx,
        "terms_to_edit",
        escaped,
        &[Value::String(taxonomy.to_vec())],
    ))
}

/// `wp_count_terms( $args = array(), $deprecated = '' )`.
pub fn wp_count_terms<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    args: &Value,
    deprecated: &Value,
) -> Result<Value, QueryError> {
    let legacy = args.to_bool()
        && !php_empty(args)
        && match args {
            Value::String(_) => taxonomy_exists(reg, args),
            Value::Array(_) => wprs_php::functions_php::wp_is_numeric_array(args),
            _ => false,
        };
    let mut defaults = PhpArray::new();
    put(&mut defaults, "hide_empty", Value::Bool(false));
    let args = if legacy {
        put(&mut defaults, "taxonomy", args.clone());
        deprecated.clone()
    } else {
        args.clone()
    };
    let mut parsed = wp_parse_args(ctx, &args, &Value::Array(defaults));
    if let Some(ignore) = parsed.get_bytes(b"ignore_empty").cloned() {
        put(&mut parsed, "hide_empty", ignore);
        parsed.remove(&Key::from_bytes(b"ignore_empty".to_vec()));
    }
    put(&mut parsed, "fields", text("count"));
    crate::taxonomy_functions::get_terms(ctx, reg, &Value::Array(parsed), &text(""))
}

/// `get_post_ancestors( $post )` for a post id: the `post_parent` chain.
fn post_ancestors<C: QueryContext>(ctx: &mut C, id: i64) -> Result<Vec<i64>, QueryError> {
    let prefix = ctx.table_prefix();
    let parent_of = |ctx: &mut C, id: i64| -> Result<Option<i64>, QueryError> {
        let rows = ctx.query_column(&format!(
            "SELECT post_parent FROM {prefix}posts WHERE ID = {id}"
        ))?;
        Ok(rows.first().map(|b| Value::String(b.clone()).to_int()))
    };
    let Some(parent) = parent_of(ctx, id)? else {
        return Ok(Vec::new());
    };
    if parent == 0 || parent == id {
        return Ok(Vec::new());
    }
    let mut ancestors = vec![parent];
    let mut current = parent;
    while let Some(next) = parent_of(ctx, current)? {
        if next == 0 || next == id || ancestors.contains(&next) {
            break;
        }
        current = next;
        ancestors.push(next);
    }
    Ok(ancestors)
}

/// `get_ancestors( $object_id = 0, $object_type = '', $resource_type = '' )`.
pub fn get_ancestors<C: QueryContext + EscapeContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    object_id: &Value,
    object_type: &[u8],
    resource_type: &[u8],
) -> Result<Value, QueryError> {
    let object_id = object_id.to_int();
    let mut ancestors: Vec<i64> = Vec::new();
    let finish = |ctx: &mut C, ancestors: Vec<i64>, resource: &[u8]| {
        let mut list = PhpArray::new();
        for (i, a) in ancestors.into_iter().enumerate() {
            list.insert(Key::Int(i as i64), Value::Int(a));
        }
        apply_filters(
            ctx,
            "get_ancestors",
            Value::Array(list),
            &[
                Value::Int(object_id),
                Value::String(object_type.to_vec()),
                Value::String(resource.to_vec()),
            ],
        )
    };
    if object_id == 0 {
        return Ok(finish(ctx, ancestors, resource_type));
    }
    let mut resource: Vec<u8> = resource_type.to_vec();
    if resource.is_empty() || resource == b"0" {
        let type_value = Value::String(object_type.to_vec());
        if is_taxonomy_hierarchical(reg, &type_value) {
            resource = b"taxonomy".to_vec();
        } else if post_type_exists(&type_value) {
            resource = b"post_type".to_vec();
        }
    }
    if resource == b"taxonomy" {
        let mut term = get_term(
            ctx,
            reg,
            &Value::Int(object_id),
            object_type,
            Output::Object,
            b"raw",
        )?;
        loop {
            if is_wp_error(&term) {
                break;
            }
            let parent = match &term {
                Value::Object { properties, .. } => {
                    properties.get_bytes(b"parent").map_or(0, Value::to_int)
                }
                _ => 0,
            };
            if parent == 0 || ancestors.contains(&parent) {
                break;
            }
            ancestors.push(parent);
            term = get_term(
                ctx,
                reg,
                &Value::Int(parent),
                object_type,
                Output::Object,
                b"raw",
            )?;
        }
    } else if resource == b"post_type" {
        ancestors = post_ancestors(ctx, object_id)?;
    }
    Ok(finish(ctx, ancestors, &resource))
}
