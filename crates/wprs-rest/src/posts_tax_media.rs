//! Direct ports of taxonomy and featured-media methods on `WP_REST_Posts_Controller`
//! from pinned WordPress 7.1.4:
//! `wp-includes/rest-api/endpoints/class-wp-rest-posts-controller.php`.
//!
//! Covers:
//! - `WP_REST_Posts_Controller::handle_featured_media()`
//! - `WP_REST_Posts_Controller::handle_terms()`
//! - `WP_REST_Posts_Controller::check_assign_terms_permission()`
//! - `WP_REST_Posts_Controller::prepare_tax_query()`
//! - `WP_REST_Posts_Controller::prepare_taxonomy_limit_schema()`

use crate::{RestContext, RestError, can};
use wprs_model::meta::{self, MetaType};
use wprs_model::taxonomy_api::{TaxonomyObject, TaxonomyRegistry, get_object_taxonomies};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::cache::{MetaGroup, clean_meta_cache};
use wprs_query::taxonomy_functions::{self as tf, Output};
use wprs_query::term_writes as tw;

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn put(arr: &mut PhpArray, k: &str, v: Value) {
    arr.insert(key(k), v);
}

fn list_str(items: &[&str]) -> Value {
    let mut arr = PhpArray::new();
    for (i, s) in items.iter().enumerate() {
        arr.insert(Key::Int(i as i64), text(s));
    }
    Value::Array(arr)
}

fn wp_error(code: &str, message: &str, data: Option<Value>) -> Value {
    let mut errors = PhpArray::new();
    let mut msgs = PhpArray::new();
    msgs.insert(Key::Int(0), text(message));
    errors.insert(key(code), Value::Array(msgs));
    let mut error_data = PhpArray::new();
    if let Some(d) = data {
        error_data.insert(key(code), d);
    }
    let mut props = PhpArray::new();
    put(&mut props, "errors", Value::Array(errors));
    put(&mut props, "error_data", Value::Array(error_data));
    Value::Object {
        class: "WP_Error".into(),
        properties: props,
    }
}

fn error_status_data(status: i64) -> Value {
    let mut data = PhpArray::new();
    put(&mut data, "status", Value::Int(status));
    Value::Array(data)
}

fn is_wp_error(v: &Value) -> bool {
    matches!(v, Value::Object { class, .. } if class == "WP_Error")
}

fn is_empty_val(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Bool(b) => !b,
        Value::Int(n) => *n == 0,
        Value::Float(f) => *f == 0.0,
        Value::String(s) => s.is_empty() || s == b"0",
        Value::Array(a) => a.is_empty(),
        Value::Object { .. } => false,
    }
}

fn post_exists<C: RestContext>(ctx: &mut C, id: i64) -> Result<bool, RestError> {
    if id <= 0 {
        return Ok(false);
    }
    let prefix = ctx.table_prefix();
    let rows = ctx.query_column(&format!(
        "SELECT ID FROM {prefix}posts WHERE ID = {id} LIMIT 1"
    ))?;
    Ok(!rows.is_empty())
}

/// `set_post_thumbnail( $post_id, $thumbnail_id )` (wp-includes/post.php).
fn set_post_thumbnail<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
    thumbnail_id: i64,
) -> Result<bool, RestError> {
    let tid = thumbnail_id.abs();
    if !post_exists(ctx, post_id)? || tid == 0 || !post_exists(ctx, tid)? {
        return Ok(false);
    }
    let html = wprs_theme::attachment::wp_get_attachment_image(ctx, tid, b"thumbnail", &[], false)
        .map_err(|e| RestError::Unsupported(e.to_string()))?;
    let changed = if !html.is_empty() {
        meta::update(
            ctx,
            MetaType::Post,
            post_id as u64,
            b"_thumbnail_id",
            Value::Int(tid),
        )
        .map_err(|e| RestError::Unsupported(e.to_string()))?
    } else {
        meta::delete(ctx, MetaType::Post, post_id as u64, b"_thumbnail_id")
            .map_err(|e| RestError::Unsupported(e.to_string()))?
    };
    clean_meta_cache(ctx, MetaGroup::Post, post_id);
    Ok(changed)
}

/// `delete_post_thumbnail( $post_id )` (wp-includes/post.php).
fn delete_post_thumbnail<C: RestContext>(ctx: &mut C, post_id: i64) -> Result<bool, RestError> {
    if !post_exists(ctx, post_id)? {
        return Ok(false);
    }
    let deleted = meta::delete(ctx, MetaType::Post, post_id as u64, b"_thumbnail_id")
        .map_err(|e| RestError::Unsupported(e.to_string()))?;
    clean_meta_cache(ctx, MetaGroup::Post, post_id);
    Ok(deleted)
}

/// Mirrors PHP `rest_is_array()` for a `Value` in `prepare_tax_query()`.
fn rest_is_list_array(v: &Value) -> bool {
    match v {
        Value::Array(arr) => {
            if arr.is_empty() {
                return true;
            }
            arr.iter()
                .enumerate()
                .all(|(i, (k, _))| matches!(k, Key::Int(n) if *n == i as i64))
        }
        _ => false,
    }
}

/// Mirrors PHP `rest_is_object()` for a `Value` in `prepare_tax_query()`.
fn rest_is_assoc_object(v: &Value) -> bool {
    match v {
        Value::Array(arr) => !arr.is_empty() && !rest_is_list_array(v),
        Value::Object { .. } => true,
        _ => false,
    }
}

fn rest_base(tax: &TaxonomyObject) -> String {
    if !is_empty_val(&tax.rest_base) {
        String::from_utf8_lossy(&tax.rest_base.to_string_bytes()).into_owned()
    } else {
        String::from_utf8_lossy(&tax.name).into_owned()
    }
}

fn show_in_rest_taxonomies<'a>(
    reg: &'a TaxonomyRegistry,
    post_type: &str,
) -> Vec<&'a TaxonomyObject> {
    let names = get_object_taxonomies(reg, &text(post_type), b"names");
    names
        .iter()
        .filter_map(|(_, v)| match v {
            Value::String(b) => reg.get(b),
            _ => None,
        })
        .filter(|tax| tax.show_in_rest)
        .collect()
}

/// Direct port of `WP_REST_Posts_Controller` taxonomy and featured-media methods.
#[derive(Debug, Clone)]
pub struct WpRestPostsController {
    pub post_type: String,
}

impl WpRestPostsController {
    pub fn new(post_type: &str) -> Self {
        Self {
            post_type: post_type.to_string(),
        }
    }

    /// `WP_REST_Posts_Controller::handle_featured_media( $featured_media, $post_id )`.
    pub fn handle_featured_media<C: RestContext>(
        &self,
        ctx: &mut C,
        featured_media: i64,
        post_id: i64,
    ) -> Result<Value, RestError> {
        if featured_media != 0 {
            if set_post_thumbnail(ctx, post_id, featured_media)? {
                Ok(Value::Bool(true))
            } else {
                Ok(wp_error(
                    "rest_invalid_featured_media",
                    "Invalid featured media ID.",
                    Some(error_status_data(400)),
                ))
            }
        } else {
            Ok(Value::Bool(delete_post_thumbnail(ctx, post_id)?))
        }
    }

    /// `WP_REST_Posts_Controller::handle_terms( $post_id, $request )`.
    pub fn handle_terms<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        post_id: i64,
        request: &PhpArray,
    ) -> Result<Value, RestError> {
        for taxonomy in show_in_rest_taxonomies(reg, &self.post_type) {
            let base = rest_base(taxonomy);
            let Some(val) = request.get(&key(&base)) else {
                continue;
            };
            if matches!(val, Value::Null) {
                continue;
            }
            let result = tw::wp_set_object_terms(ctx, reg, post_id, val, &taxonomy.name, false)
                .map_err(|e| RestError::Unsupported(e.to_string()))?;
            if is_wp_error(&result) {
                return Ok(result);
            }
        }
        Ok(Value::Null)
    }

    /// `WP_REST_Posts_Controller::check_assign_terms_permission( $request )`.
    pub fn check_assign_terms_permission<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        request: &PhpArray,
    ) -> Result<bool, RestError> {
        for taxonomy in show_in_rest_taxonomies(reg, &self.post_type) {
            let base = rest_base(taxonomy);
            let Some(val) = request.get(&key(&base)) else {
                continue;
            };
            if matches!(val, Value::Null) {
                continue;
            }
            let items: Vec<Value> = match val {
                Value::Array(arr) => arr.iter().map(|(_, v)| v.clone()).collect(),
                other => vec![other.clone()],
            };
            for term_val in items {
                let term_id = term_val.to_int();
                let term = tf::get_term(
                    ctx,
                    reg,
                    &Value::Int(term_id),
                    &taxonomy.name,
                    Output::Object,
                    b"raw",
                )
                .map_err(|e| RestError::Unsupported(e.to_string()))?;
                if matches!(term, Value::Null | Value::Bool(false)) || is_wp_error(&term) {
                    continue;
                }
                if !can(ctx, b"assign_term", &[Value::Int(term_id)])? {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    /// `WP_REST_Posts_Controller::prepare_tax_query( array $args, WP_REST_Request $request )`.
    pub fn prepare_tax_query(
        &self,
        reg: &TaxonomyRegistry,
        mut args: PhpArray,
        request: &PhpArray,
    ) -> PhpArray {
        let mut tax_query = PhpArray::new();
        let mut has_tax_query = false;

        if let Some(relation) = request.get(&key("tax_relation"))
            && !is_empty_val(relation)
        {
            put(&mut tax_query, "relation", relation.clone());
            has_tax_query = true;
        }

        let mut next_idx: i64 = 0;
        for taxonomy in show_in_rest_taxonomies(reg, &self.post_type) {
            let base = rest_base(taxonomy);
            let exclude_key = format!("{base}_exclude");

            if let Some(tax_include) = request.get(&key(&base))
                && !is_empty_val(tax_include)
            {
                let mut terms = Value::Array(PhpArray::new());
                let mut include_children = false;
                let mut operator = "IN";

                if rest_is_list_array(tax_include) {
                    terms = tax_include.clone();
                } else if rest_is_assoc_object(tax_include)
                    && let Value::Array(obj) = tax_include
                {
                    if let Some(t) = obj.get(&key("terms"))
                        && !is_empty_val(t)
                    {
                        terms = t.clone();
                    }
                    if let Some(ic) = obj.get(&key("include_children")) {
                        include_children = !is_empty_val(ic);
                    }
                    if let Some(Value::String(op)) = obj.get(&key("operator"))
                        && op == b"AND"
                    {
                        operator = "AND";
                    }
                }

                if !is_empty_val(&terms) {
                    let mut clause = PhpArray::new();
                    put(
                        &mut clause,
                        "taxonomy",
                        Value::String(taxonomy.name.clone()),
                    );
                    put(&mut clause, "field", text("term_id"));
                    put(&mut clause, "terms", terms);
                    put(
                        &mut clause,
                        "include_children",
                        Value::Bool(include_children),
                    );
                    put(&mut clause, "operator", text(operator));
                    tax_query.insert(Key::Int(next_idx), Value::Array(clause));
                    next_idx += 1;
                    has_tax_query = true;
                }
            }

            if let Some(tax_exclude) = request.get(&key(&exclude_key))
                && !is_empty_val(tax_exclude)
            {
                let mut terms = Value::Array(PhpArray::new());
                let mut include_children = false;

                if rest_is_list_array(tax_exclude) {
                    terms = tax_exclude.clone();
                } else if rest_is_assoc_object(tax_exclude)
                    && let Value::Array(obj) = tax_exclude
                {
                    if let Some(t) = obj.get(&key("terms"))
                        && !is_empty_val(t)
                    {
                        terms = t.clone();
                    }
                    if let Some(ic) = obj.get(&key("include_children")) {
                        include_children = !is_empty_val(ic);
                    }
                }

                if !is_empty_val(&terms) {
                    let mut clause = PhpArray::new();
                    put(
                        &mut clause,
                        "taxonomy",
                        Value::String(taxonomy.name.clone()),
                    );
                    put(&mut clause, "field", text("term_id"));
                    put(&mut clause, "terms", terms);
                    put(
                        &mut clause,
                        "include_children",
                        Value::Bool(include_children),
                    );
                    put(&mut clause, "operator", text("NOT IN"));
                    tax_query.insert(Key::Int(next_idx), Value::Array(clause));
                    next_idx += 1;
                    has_tax_query = true;
                }
            }
        }

        if has_tax_query {
            put(&mut args, "tax_query", Value::Array(tax_query));
        }
        args
    }

    /// `WP_REST_Posts_Controller::prepare_taxonomy_limit_schema( array $query_params )`.
    pub fn prepare_taxonomy_limit_schema(
        &self,
        reg: &TaxonomyRegistry,
        mut query_params: PhpArray,
    ) -> PhpArray {
        let taxonomies = show_in_rest_taxonomies(reg, &self.post_type);
        if taxonomies.is_empty() {
            return query_params;
        }

        let mut tax_relation = PhpArray::new();
        put(
            &mut tax_relation,
            "description",
            text("Limit result set based on relationship between multiple taxonomies."),
        );
        put(&mut tax_relation, "type", text("string"));
        put(&mut tax_relation, "enum", list_str(&["AND", "OR"]));
        put(
            &mut query_params,
            "tax_relation",
            Value::Array(tax_relation),
        );

        let build_schema = |desc: String, is_include: bool, hierarchical: bool| -> Value {
            let mut items_int = PhpArray::new();
            put(&mut items_int, "type", text("integer"));

            let mut list_variant = PhpArray::new();
            put(&mut list_variant, "title", text("Term ID List"));
            put(
                &mut list_variant,
                "description",
                text("Match terms with the listed IDs."),
            );
            put(&mut list_variant, "type", text("array"));
            put(&mut list_variant, "items", Value::Array(items_int.clone()));

            let mut terms_prop = PhpArray::new();
            put(&mut terms_prop, "description", text("Term IDs."));
            put(&mut terms_prop, "type", text("array"));
            put(&mut terms_prop, "items", Value::Array(items_int));
            put(&mut terms_prop, "default", Value::Array(PhpArray::new()));

            let mut props = PhpArray::new();
            put(&mut props, "terms", Value::Array(terms_prop));

            if hierarchical {
                let mut ic_prop = PhpArray::new();
                put(
                    &mut ic_prop,
                    "description",
                    text("Whether to include child terms in the terms limiting the result set."),
                );
                put(&mut ic_prop, "type", text("boolean"));
                put(&mut ic_prop, "default", Value::Bool(false));
                put(&mut props, "include_children", Value::Array(ic_prop));
            }

            if is_include {
                let mut op_prop = PhpArray::new();
                put(
                    &mut op_prop,
                    "description",
                    text("Whether items must be assigned all or any of the specified terms."),
                );
                put(&mut op_prop, "type", text("string"));
                put(&mut op_prop, "enum", list_str(&["AND", "OR"]));
                put(&mut op_prop, "default", text("OR"));
                put(&mut props, "operator", Value::Array(op_prop));
            }

            let mut obj_variant = PhpArray::new();
            put(&mut obj_variant, "title", text("Term ID Taxonomy Query"));
            put(
                &mut obj_variant,
                "description",
                text("Perform an advanced term query."),
            );
            put(&mut obj_variant, "type", text("object"));
            put(&mut obj_variant, "properties", Value::Array(props));
            put(&mut obj_variant, "additionalProperties", Value::Bool(false));

            let mut one_of = PhpArray::new();
            one_of.insert(Key::Int(0), Value::Array(list_variant));
            one_of.insert(Key::Int(1), Value::Array(obj_variant));

            let mut schema = PhpArray::new();
            put(&mut schema, "description", text(&desc));
            put(&mut schema, "type", list_str(&["object", "array"]));
            put(&mut schema, "oneOf", Value::Array(one_of));
            Value::Array(schema)
        };

        for taxonomy in taxonomies {
            let base = rest_base(taxonomy);
            let base_exclude = format!("{base}_exclude");
            let inc_desc = format!(
                "Limit result set to items with specific terms assigned in the {base} taxonomy."
            );
            let exc_desc = format!(
                "Limit result set to items except those with specific terms assigned in the {base} taxonomy."
            );
            put(
                &mut query_params,
                &base,
                build_schema(inc_desc, true, taxonomy.hierarchical),
            );
            put(
                &mut query_params,
                &base_exclude,
                build_schema(exc_desc, false, taxonomy.hierarchical),
            );
        }

        query_params
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepare_taxonomy_limit_schema_for_post_and_page() {
        let reg = TaxonomyRegistry::with_core_defaults();
        let post_ctrl = WpRestPostsController::new("post");
        let schema = post_ctrl.prepare_taxonomy_limit_schema(&reg, PhpArray::new());
        assert!(schema.get(&key("tax_relation")).is_some());
        assert!(schema.get(&key("categories")).is_some());
        assert!(schema.get(&key("categories_exclude")).is_some());
        assert!(schema.get(&key("tags")).is_some());
        assert!(schema.get(&key("tags_exclude")).is_some());

        // Page has no show_in_rest taxonomies by default.
        let page_ctrl = WpRestPostsController::new("page");
        let page_schema = page_ctrl.prepare_taxonomy_limit_schema(&reg, PhpArray::new());
        assert!(page_schema.is_empty());
    }

    #[test]
    fn prepare_tax_query_list_and_object_clauses() {
        let reg = TaxonomyRegistry::with_core_defaults();
        let ctrl = WpRestPostsController::new("post");
        let mut req = PhpArray::new();
        put(&mut req, "tax_relation", text("OR"));
        let mut cats = PhpArray::new();
        cats.insert(Key::Int(0), Value::Int(1));
        cats.insert(Key::Int(1), Value::Int(2));
        put(&mut req, "categories", Value::Array(cats));

        let mut tags_obj = PhpArray::new();
        let mut tag_ids = PhpArray::new();
        tag_ids.insert(Key::Int(0), Value::Int(5));
        put(&mut tags_obj, "terms", Value::Array(tag_ids));
        put(&mut tags_obj, "operator", text("AND"));
        put(&mut req, "tags", Value::Array(tags_obj));

        let out = ctrl.prepare_tax_query(&reg, PhpArray::new(), &req);
        let Some(Value::Array(tq)) = out.get(&key("tax_query")) else {
            panic!("expected tax_query");
        };
        assert_eq!(tq.get(&key("relation")), Some(&text("OR")));
        assert!(tq.get(&Key::Int(0)).is_some());
        assert!(tq.get(&Key::Int(1)).is_some());
    }
}
