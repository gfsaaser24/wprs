//! Direct ports of the REST taxonomy/term controllers, term meta fields,
//! term search handler, and taxonomy sitemap provider from pinned WordPress 7.1.4:
//!
//! - `wp-includes/rest-api/endpoints/class-wp-rest-taxonomies-controller.php`
//! - `wp-includes/rest-api/endpoints/class-wp-rest-terms-controller.php`
//! - `wp-includes/rest-api/fields/class-wp-rest-term-meta-fields.php`
//! - `wp-includes/rest-api/search/class-wp-rest-term-search-handler.php`
//! - `wp-includes/sitemaps/providers/class-wp-sitemaps-taxonomies.php`

use crate::url::{add_query_arg, rest_url};
use crate::{RestContext, RestError, auth_required_code, can};
use wprs_hooks::{apply_filters, do_action};
use wprs_model::taxonomy_api::{
    TaxonomyObject, TaxonomyRegistry, is_taxonomy_hierarchical, is_taxonomy_viewable,
};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::{
    taxonomy_functions::{self as tf, Output},
    term_admin as ta,
    term_query::TermQuery,
    term_writes as tw,
};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn bytes(b: &[u8]) -> Value {
    Value::String(b.to_vec())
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

fn req_str<'a>(req: &'a PhpArray, k: &str) -> Option<&'a [u8]> {
    req.get_bytes(k.as_bytes()).and_then(|v| match v {
        Value::String(s) => Some(s.as_slice()),
        _ => None,
    })
}

fn req_get<'a>(req: &'a PhpArray, k: &str) -> Option<&'a Value> {
    req.get_bytes(k.as_bytes())
        .filter(|v| !matches!(v, Value::Null))
}

fn wp_error(code: &str, message: &str, data: Option<Value>) -> Value {
    let mut errors = PhpArray::new();
    let mut msgs = PhpArray::new();
    msgs.insert(Key::Int(0), text(message));
    put(&mut errors, code, Value::Array(msgs));

    let mut error_data = PhpArray::new();
    if let Some(d) = data {
        put(&mut error_data, code, d);
    }

    let mut props = PhpArray::new();
    put(&mut props, "errors", Value::Array(errors));
    put(&mut props, "error_data", Value::Array(error_data));
    Value::Object {
        class: "WP_Error".into(),
        properties: props,
    }
}

fn is_wp_error(v: &Value) -> bool {
    matches!(v, Value::Object { class, .. } if class == "WP_Error")
}

fn error_status_data(status: u16) -> Value {
    let mut d = PhpArray::new();
    put(&mut d, "status", Value::Int(i64::from(status)));
    Value::Array(d)
}

fn term_prop_bytes(term: &Value, prop: &str) -> Vec<u8> {
    match term {
        Value::Object { properties, .. } | Value::Array(properties) => properties
            .get_bytes(prop.as_bytes())
            .map(Value::to_string_bytes)
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn term_prop_int(term: &Value, prop: &str) -> i64 {
    match term {
        Value::Object { properties, .. } | Value::Array(properties) => properties
            .get_bytes(prop.as_bytes())
            .map_or(0, Value::to_int),
        _ => 0,
    }
}

fn taxonomy_rest_base(tax: &TaxonomyObject) -> Vec<u8> {
    if !is_empty_val(&tax.rest_base) {
        tax.rest_base.to_string_bytes()
    } else {
        tax.name.clone()
    }
}

fn taxonomy_rest_namespace(tax: &TaxonomyObject) -> Vec<u8> {
    if !is_empty_val(&tax.rest_namespace) {
        tax.rest_namespace.to_string_bytes()
    } else {
        b"wp/v2".to_vec()
    }
}

fn taxonomy_cap_bytes(tax: &TaxonomyObject, cap_name: &str) -> Vec<u8> {
    tax.cap
        .get_bytes(cap_name.as_bytes())
        .map(Value::to_string_bytes)
        .unwrap_or_default()
}

/// `rest_get_route_for_taxonomy_items( $taxonomy )`.
fn rest_route_for_taxonomy_items(reg: &TaxonomyRegistry, taxonomy: &[u8]) -> Option<Vec<u8>> {
    let tax = reg.get(taxonomy)?;
    if !tax.show_in_rest {
        return None;
    }
    let ns = taxonomy_rest_namespace(tax);
    let base = taxonomy_rest_base(tax);
    let mut out = Vec::with_capacity(ns.len() + base.len() + 2);
    out.push(b'/');
    out.extend_from_slice(&ns);
    out.push(b'/');
    out.extend_from_slice(&base);
    Some(out)
}

/// `rest_get_route_for_term( $term )`.
fn rest_route_for_term(reg: &TaxonomyRegistry, term: &Value) -> Option<Vec<u8>> {
    let tax_name = term_prop_bytes(term, "taxonomy");
    let term_id = term_prop_int(term, "term_id");
    let mut route = rest_route_for_taxonomy_items(reg, &tax_name)?;
    route.push(b'/');
    route.extend_from_slice(term_id.to_string().as_bytes());
    Some(route)
}

/// `rest_get_route_for_post_type_items( $post_type )` for core REST-visible post types.
fn rest_route_for_post_type_items(post_type: &[u8]) -> Option<&'static str> {
    match post_type {
        b"post" => Some("/wp/v2/posts"),
        b"page" => Some("/wp/v2/pages"),
        b"attachment" => Some("/wp/v2/media"),
        b"wp_block" => Some("/wp/v2/blocks"),
        b"wp_template" => Some("/wp/v2/templates"),
        b"wp_template_part" => Some("/wp/v2/template-parts"),
        b"wp_navigation" => Some("/wp/v2/navigation"),
        b"wp_font_family" => Some("/wp/v2/font-families"),
        b"wp_font_face" => Some("/wp/v2/font-faces"),
        b"nav_menu_item" => Some("/wp/v2/menu-items"),
        _ => None,
    }
}

fn filter_response_by_context(data: PhpArray, schema: &PhpArray, context: &str) -> PhpArray {
    let Some(Value::Array(props)) = schema.get_bytes(b"properties") else {
        return data;
    };
    let mut out = PhpArray::new();
    for (k, v) in data.iter() {
        let Key::String(field_name) = k else {
            out.insert(k.clone(), v.clone());
            continue;
        };
        let keep = match props.get_bytes(field_name) {
            Some(Value::Array(prop_schema)) => match prop_schema.get_bytes(b"context") {
                Some(Value::Array(ctxs)) => ctxs
                    .iter()
                    .any(|(_, c)| c.to_string_bytes() == context.as_bytes()),
                _ => true,
            },
            _ => true,
        };
        if keep {
            out.insert(k.clone(), v.clone());
        }
    }
    out
}

fn get_context_param(schema: &PhpArray, default_ctx: Option<&str>) -> PhpArray {
    let mut param = PhpArray::new();
    put(
        &mut param,
        "description",
        text("Scope under which the request is made; determines fields present in response."),
    );
    put(&mut param, "type", text("string"));
    put(&mut param, "sanitize_callback", text("sanitize_key"));
    put(
        &mut param,
        "validate_callback",
        text("rest_validate_request_arg"),
    );

    if let Some(Value::Array(props)) = schema.get_bytes(b"properties") {
        let mut ctxs: Vec<String> = Vec::new();
        for (_, attr) in props.iter() {
            if let Value::Array(a) = attr
                && let Some(Value::Array(c_arr)) = a.get_bytes(b"context")
            {
                for (_, c) in c_arr.iter() {
                    let s = String::from_utf8_lossy(&c.to_string_bytes()).into_owned();
                    if !ctxs.contains(&s) {
                        ctxs.push(s);
                    }
                }
            }
        }
        if !ctxs.is_empty() {
            // PHP rsort() on strings sorts descending lexicographically.
            ctxs.sort_by(|a, b| b.cmp(a));
            let mut enum_arr = PhpArray::new();
            for (i, c) in ctxs.into_iter().enumerate() {
                enum_arr.insert(Key::Int(i as i64), text(&c));
            }
            put(&mut param, "enum", Value::Array(enum_arr));
        }
    }

    if let Some(def) = default_ctx {
        put(&mut param, "default", text(def));
    }
    param
}

fn wp_rest_request_obj() -> Value {
    Value::Object {
        class: "WP_REST_Request".into(),
        properties: PhpArray::new(),
    }
}

fn wp_rest_response_obj(data: Value, headers: PhpArray, status: i64) -> Value {
    let mut props = PhpArray::new();
    put(&mut props, "data", data);
    put(&mut props, "headers", Value::Array(headers));
    put(&mut props, "status", Value::Int(status));
    Value::Object {
        class: "WP_REST_Response".into(),
        properties: props,
    }
}

fn normalize_link_entry(entry: &PhpArray) -> PhpArray {
    let mut out = PhpArray::new();
    let mut attrs = PhpArray::new();
    for (k, v) in entry.iter() {
        if let Key::String(b) = k
            && b == b"href"
        {
            put(&mut out, "href", v.clone());
        } else {
            attrs.insert(k.clone(), v.clone());
        }
    }
    put(&mut out, "attributes", Value::Array(attrs));
    out
}

fn normalize_links_for_response(links: &PhpArray) -> PhpArray {
    let mut out = PhpArray::new();
    for (rel, val) in links.iter() {
        let Key::String(rel_bytes) = rel else {
            continue;
        };
        if rel_bytes == b"https://api.w.org/post_type" {
            let mut list = PhpArray::new();
            if let Value::Array(items) = val {
                for (i, (_, item)) in items.iter().enumerate() {
                    if let Value::Array(entry) = item {
                        list.insert(
                            Key::Int(i as i64),
                            Value::Array(normalize_link_entry(entry)),
                        );
                    }
                }
            }
            out.insert(rel.clone(), Value::Array(list));
        } else if let Value::Array(entry) = val {
            out.insert(rel.clone(), Value::Array(normalize_link_entry(entry)));
        }
    }
    out
}

fn make_rest_response(data: Value, status: i64, links: PhpArray, headers: PhpArray) -> PhpArray {
    let mut resp = PhpArray::new();
    put(&mut resp, "data", data);
    put(&mut resp, "status", Value::Int(status));
    put(
        &mut resp,
        "links",
        Value::Array(normalize_links_for_response(&links)),
    );
    put(&mut resp, "headers", Value::Array(headers));
    resp
}

// ============================================================================
// 1. WP_REST_Term_Meta_Fields
// ============================================================================

/// `wp-includes/rest-api/fields/class-wp-rest-term-meta-fields.php`.
#[derive(Clone, Debug)]
pub struct WpRestTermMetaFields {
    pub taxonomy: String,
}

impl WpRestTermMetaFields {
    /// `WP_REST_Term_Meta_Fields::__construct( $taxonomy )`.
    pub fn new(taxonomy: &str) -> Self {
        Self {
            taxonomy: taxonomy.to_owned(),
        }
    }

    /// `WP_REST_Term_Meta_Fields::get_meta_type()`.
    pub fn get_meta_type(&self) -> &'static str {
        "term"
    }

    /// `WP_REST_Term_Meta_Fields::get_meta_subtype()`.
    pub fn get_meta_subtype(&self) -> &str {
        &self.taxonomy
    }

    /// `WP_REST_Term_Meta_Fields::get_rest_field_type()`.
    pub fn get_rest_field_type(&self) -> &str {
        if self.taxonomy == "post_tag" {
            "tag"
        } else {
            &self.taxonomy
        }
    }

    /// `WP_REST_Meta_Fields::get_field_schema()`.
    pub fn get_field_schema(&self) -> PhpArray {
        let mut schema = PhpArray::new();
        put(&mut schema, "description", text("Meta fields."));
        put(&mut schema, "type", text("object"));
        put(&mut schema, "context", list_str(&["view", "edit"]));
        put(&mut schema, "properties", Value::Array(PhpArray::new()));
        schema
    }

    /// `WP_REST_Meta_Fields::get_value( $object_id, $request )` (no custom registered meta).
    pub fn get_value(&self, _term_id: i64) -> PhpArray {
        PhpArray::new()
    }
}

// ============================================================================
// 2. WP_REST_Taxonomies_Controller
// ============================================================================

/// `wp-includes/rest-api/endpoints/class-wp-rest-taxonomies-controller.php`.
#[derive(Clone, Debug)]
pub struct WpRestTaxonomiesController {
    pub namespace: String,
    pub rest_base: String,
}

impl Default for WpRestTaxonomiesController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestTaxonomiesController {
    /// `WP_REST_Taxonomies_Controller::__construct()`.
    pub fn new() -> Self {
        Self {
            namespace: "wp/v2".to_owned(),
            rest_base: "taxonomies".to_owned(),
        }
    }

    /// `WP_REST_Taxonomies_Controller::register_routes()`.
    pub fn register_routes(&self) -> PhpArray {
        let mut routes = PhpArray::new();

        let mut col = PhpArray::new();
        put(&mut col, "methods", text("GET"));
        put(&mut col, "callback", text("get_items"));
        put(
            &mut col,
            "permission_callback",
            text("get_items_permissions_check"),
        );
        put(&mut col, "args", Value::Array(self.get_collection_params()));
        put(
            &mut routes,
            &format!("/{}/{}", self.namespace, self.rest_base),
            Value::Array(col),
        );

        let mut item = PhpArray::new();
        put(&mut item, "methods", text("GET"));
        put(&mut item, "callback", text("get_item"));
        put(
            &mut item,
            "permission_callback",
            text("get_item_permissions_check"),
        );
        let mut item_args = PhpArray::new();
        put(
            &mut item_args,
            "context",
            Value::Array(get_context_param(&self.get_item_schema(), Some("view"))),
        );
        put(&mut item, "args", Value::Array(item_args));
        put(
            &mut routes,
            &format!(
                "/{}/{}/(?P<taxonomy>[\\w-]+)",
                self.namespace, self.rest_base
            ),
            Value::Array(item),
        );

        routes
    }

    /// `WP_REST_Taxonomies_Controller::get_items_permissions_check( $request )`.
    pub fn get_items_permissions_check<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        request: &PhpArray,
    ) -> Result<Value, RestError> {
        if req_str(request, "context") == Some(b"edit") {
            let taxes: Vec<&TaxonomyObject> = match req_str(request, "type") {
                Some(ty) if !ty.is_empty() => reg
                    .iter()
                    .filter(|t| t.object_type.iter().any(|ot| ot == ty))
                    .collect(),
                _ => reg.iter().collect(),
            };
            for tax in taxes {
                if tax.show_in_rest {
                    let cap = taxonomy_cap_bytes(tax, "assign_terms");
                    if !cap.is_empty() && can(ctx, &cap, &[])? {
                        return Ok(Value::Bool(true));
                    }
                }
            }
            return Ok(wp_error(
                "rest_cannot_view",
                "Sorry, you are not allowed to manage terms in this taxonomy.",
                Some(error_status_data(auth_required_code(ctx))),
            ));
        }
        Ok(Value::Bool(true))
    }

    /// `WP_REST_Taxonomies_Controller::get_items( $request )`.
    pub fn get_items<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        request: &PhpArray,
        method: &str,
    ) -> Result<Value, RestError> {
        if method.eq_ignore_ascii_case("HEAD") {
            return Ok(Value::Array(make_rest_response(
                Value::Array(PhpArray::new()),
                200,
                PhpArray::new(),
                PhpArray::new(),
            )));
        }

        let taxes: Vec<TaxonomyObject> = match req_str(request, "type") {
            Some(ty) if !ty.is_empty() => reg
                .iter()
                .filter(|t| t.object_type.iter().any(|ot| ot == ty))
                .cloned()
                .collect(),
            _ => reg.iter().cloned().collect(),
        };

        let is_edit = req_str(request, "context") == Some(b"edit");
        let mut data = PhpArray::new();
        for tax in &taxes {
            if !tax.show_in_rest {
                continue;
            }
            if is_edit {
                let cap = taxonomy_cap_bytes(tax, "assign_terms");
                if cap.is_empty() || !can(ctx, &cap, &[])? {
                    continue;
                }
            }
            let prepared = self.prepare_item_for_response(ctx, tax, request, method)?;
            let item_data = match &prepared {
                Value::Array(r) => r.get_bytes(b"data").cloned().unwrap_or(Value::Null),
                other => other.clone(),
            };
            let tax_key = String::from_utf8_lossy(&tax.name).into_owned();
            put(&mut data, &tax_key, item_data);
        }

        Ok(Value::Array(make_rest_response(
            Value::Array(data),
            200,
            PhpArray::new(),
            PhpArray::new(),
        )))
    }

    /// `WP_REST_Taxonomies_Controller::get_item_permissions_check( $request )`.
    pub fn get_item_permissions_check<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        request: &PhpArray,
    ) -> Result<Value, RestError> {
        let tax_name = req_str(request, "taxonomy").unwrap_or_default();
        if let Some(tax) = reg.get(tax_name) {
            if !tax.show_in_rest {
                return Ok(Value::Bool(false));
            }
            if req_str(request, "context") == Some(b"edit") {
                let cap = taxonomy_cap_bytes(tax, "assign_terms");
                if cap.is_empty() || !can(ctx, &cap, &[])? {
                    return Ok(wp_error(
                        "rest_forbidden_context",
                        "Sorry, you are not allowed to manage terms in this taxonomy.",
                        Some(error_status_data(auth_required_code(ctx))),
                    ));
                }
            }
        }
        Ok(Value::Bool(true))
    }

    /// `WP_REST_Taxonomies_Controller::get_item( $request )`.
    pub fn get_item<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        request: &PhpArray,
        method: &str,
    ) -> Result<Value, RestError> {
        let tax_name = req_str(request, "taxonomy").unwrap_or_default();
        let Some(tax) = reg.get(tax_name).cloned() else {
            return Ok(wp_error(
                "rest_taxonomy_invalid",
                "Invalid taxonomy.",
                Some(error_status_data(404)),
            ));
        };
        self.prepare_item_for_response(ctx, &tax, request, method)
    }

    /// `WP_REST_Taxonomies_Controller::prepare_item_for_response( $item, $request )`.
    pub fn prepare_item_for_response<C: RestContext>(
        &self,
        ctx: &mut C,
        taxonomy: &TaxonomyObject,
        request: &PhpArray,
        method: &str,
    ) -> Result<Value, RestError> {
        if method.eq_ignore_ascii_case("HEAD") {
            let resp_obj =
                wp_rest_response_obj(Value::Array(PhpArray::new()), PhpArray::new(), 200);
            let filtered = apply_filters(
                ctx,
                "rest_prepare_taxonomy",
                resp_obj,
                &[taxonomy.to_value(), wp_rest_request_obj()],
            );
            if is_wp_error(&filtered) {
                return Ok(filtered);
            }
            return Ok(Value::Array(make_rest_response(
                Value::Array(PhpArray::new()),
                200,
                PhpArray::new(),
                PhpArray::new(),
            )));
        }

        let base = taxonomy_rest_base(taxonomy);
        let tax_name_str = String::from_utf8_lossy(&taxonomy.name).into_owned();
        let (caps_val, labels_val) = match crate::type_objects::taxonomy_object(ctx, &tax_name_str)?
        {
            Some(obj) => {
                let caps = match obj.cap {
                    Value::Object { properties, .. } | Value::Array(properties) => {
                        Value::Array(properties)
                    }
                    other => other,
                };
                let labels = match obj.labels {
                    Value::Object { properties, .. } | Value::Array(properties) => {
                        Value::Array(properties)
                    }
                    other => other,
                };
                (caps, labels)
            }
            None => (
                Value::Array(taxonomy.cap.clone()),
                Value::Array(taxonomy.labels.clone()),
            ),
        };
        let mut data = PhpArray::new();
        put(&mut data, "name", bytes(&taxonomy.label));
        put(&mut data, "slug", bytes(&taxonomy.name));
        put(&mut data, "capabilities", caps_val);
        put(&mut data, "description", bytes(&taxonomy.description));
        put(&mut data, "labels", labels_val);
        let mut types_arr = PhpArray::new();
        for (i, t) in taxonomy.object_type.iter().enumerate() {
            types_arr.insert(Key::Int(i as i64), bytes(t));
        }
        put(&mut data, "types", Value::Array(types_arr));
        put(&mut data, "show_cloud", Value::Bool(taxonomy.show_tagcloud));
        put(
            &mut data,
            "hierarchical",
            Value::Bool(taxonomy.hierarchical),
        );
        put(&mut data, "rest_base", bytes(&base));
        put(
            &mut data,
            "rest_namespace",
            bytes(&taxonomy_rest_namespace(taxonomy)),
        );
        let mut visibility = PhpArray::new();
        put(&mut visibility, "public", Value::Bool(taxonomy.public));
        put(
            &mut visibility,
            "publicly_queryable",
            Value::Bool(taxonomy.publicly_queryable),
        );
        put(
            &mut visibility,
            "show_admin_column",
            Value::Bool(taxonomy.show_admin_column),
        );
        put(
            &mut visibility,
            "show_in_nav_menus",
            Value::Bool(taxonomy.show_in_nav_menus),
        );
        put(
            &mut visibility,
            "show_in_quick_edit",
            Value::Bool(taxonomy.show_in_quick_edit),
        );
        put(&mut visibility, "show_ui", Value::Bool(taxonomy.show_ui));
        put(&mut data, "visibility", Value::Array(visibility));

        let context = req_str(request, "context")
            .filter(|s| !s.is_empty())
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .unwrap_or_else(|| "view".to_owned());
        let schema = self.get_item_schema();
        let data = filter_response_by_context(data, &schema, &context);
        let links = self.prepare_links(ctx, taxonomy)?;
        let resp_obj = wp_rest_response_obj(Value::Array(data.clone()), PhpArray::new(), 200);
        let filtered = apply_filters(
            ctx,
            "rest_prepare_taxonomy",
            resp_obj,
            &[taxonomy.to_value(), wp_rest_request_obj()],
        );
        if is_wp_error(&filtered) {
            return Ok(filtered);
        }
        Ok(Value::Array(make_rest_response(
            Value::Array(data),
            200,
            links,
            PhpArray::new(),
        )))
    }

    /// `WP_REST_Taxonomies_Controller::prepare_links( $taxonomy )`.
    pub fn prepare_links<C: RestContext>(
        &self,
        ctx: &mut C,
        taxonomy: &TaxonomyObject,
    ) -> Result<PhpArray, RestError> {
        let mut links = PhpArray::new();

        let col_href = rest_url(
            ctx,
            format!("{}/{}", self.namespace, self.rest_base).as_bytes(),
        )?;
        let mut col = PhpArray::new();
        put(&mut col, "href", bytes(&col_href));
        put(&mut links, "collection", Value::Array(col));

        let ns = taxonomy_rest_namespace(taxonomy);
        let base = taxonomy_rest_base(taxonomy);
        let items_route = if taxonomy.show_in_rest {
            format!(
                "/{}/{}",
                String::from_utf8_lossy(&ns),
                String::from_utf8_lossy(&base)
            )
        } else {
            String::new()
        };
        let items_href = rest_url(ctx, items_route.as_bytes())?;
        let mut items = PhpArray::new();
        put(&mut items, "href", bytes(&items_href));
        put(&mut links, "https://api.w.org/items", Value::Array(items));

        Ok(links)
    }

    /// `WP_REST_Taxonomies_Controller::get_item_schema()`.
    pub fn get_item_schema(&self) -> PhpArray {
        let mut props = PhpArray::new();

        let mut add_prop =
            |name: &str, desc: &str, ty: &str, ctxs: &[&str], extra: Option<PhpArray>| {
                let mut p = PhpArray::new();
                put(&mut p, "description", text(desc));
                put(&mut p, "type", text(ty));
                if let Some(ex) = extra {
                    for (k, v) in ex.iter() {
                        p.insert(k.clone(), v.clone());
                    }
                }
                put(&mut p, "context", list_str(ctxs));
                put(&mut p, "readonly", Value::Bool(true));
                put(&mut props, name, Value::Array(p));
            };

        add_prop(
            "capabilities",
            "All capabilities used by the taxonomy.",
            "object",
            &["edit"],
            None,
        );
        add_prop(
            "description",
            "A human-readable description of the taxonomy.",
            "string",
            &["view", "edit"],
            None,
        );
        add_prop(
            "hierarchical",
            "Whether or not the taxonomy should have children.",
            "boolean",
            &["view", "edit"],
            None,
        );
        add_prop(
            "labels",
            "Human-readable labels for the taxonomy for various contexts.",
            "object",
            &["edit"],
            None,
        );
        add_prop(
            "name",
            "The title for the taxonomy.",
            "string",
            &["view", "edit", "embed"],
            None,
        );
        add_prop(
            "slug",
            "An alphanumeric identifier for the taxonomy.",
            "string",
            &["view", "edit", "embed"],
            None,
        );
        add_prop(
            "show_cloud",
            "Whether or not the term cloud should be displayed.",
            "boolean",
            &["edit"],
            None,
        );
        {
            let mut extra = PhpArray::new();
            let mut items = PhpArray::new();
            put(&mut items, "type", text("string"));
            put(&mut extra, "items", Value::Array(items));
            add_prop(
                "types",
                "Types associated with the taxonomy.",
                "array",
                &["view", "edit"],
                Some(extra),
            );
        }
        add_prop(
            "rest_base",
            "REST base route for the taxonomy.",
            "string",
            &["view", "edit", "embed"],
            None,
        );
        add_prop(
            "rest_namespace",
            "REST namespace route for the taxonomy.",
            "string",
            &["view", "edit", "embed"],
            None,
        );

        let mut vis_props = PhpArray::new();
        for (k, desc) in [
            (
                "public",
                "Whether a taxonomy is intended for use publicly either via the admin interface or by front-end users.",
            ),
            (
                "publicly_queryable",
                "Whether the taxonomy is publicly queryable.",
            ),
            (
                "show_ui",
                "Whether to generate a default UI for managing this taxonomy.",
            ),
            (
                "show_admin_column",
                "Whether to allow automatic creation of taxonomy columns on associated post-types table.",
            ),
            (
                "show_in_nav_menus",
                "Whether to make the taxonomy available for selection in navigation menus.",
            ),
            (
                "show_in_quick_edit",
                "Whether to show the taxonomy in the quick/bulk edit panel.",
            ),
        ] {
            let mut vp = PhpArray::new();
            put(&mut vp, "description", text(desc));
            put(&mut vp, "type", text("boolean"));
            put(&mut vis_props, k, Value::Array(vp));
        }
        let mut vis = PhpArray::new();
        put(
            &mut vis,
            "description",
            text("The visibility settings for the taxonomy."),
        );
        put(&mut vis, "type", text("object"));
        put(&mut vis, "context", list_str(&["edit"]));
        put(&mut vis, "readonly", Value::Bool(true));
        put(&mut vis, "properties", Value::Array(vis_props));
        put(&mut props, "visibility", Value::Array(vis));

        let mut schema = PhpArray::new();
        put(
            &mut schema,
            "$schema",
            text("http://json-schema.org/draft-04/schema#"),
        );
        put(&mut schema, "title", text("taxonomy"));
        put(&mut schema, "type", text("object"));
        put(&mut schema, "properties", Value::Array(props));
        schema
    }

    /// `WP_REST_Taxonomies_Controller::get_collection_params()`.
    pub fn get_collection_params(&self) -> PhpArray {
        let mut params = PhpArray::new();
        put(
            &mut params,
            "context",
            Value::Array(get_context_param(&self.get_item_schema(), Some("view"))),
        );
        let mut ty = PhpArray::new();
        put(
            &mut ty,
            "description",
            text("Limit results to taxonomies associated with a specific post type."),
        );
        put(&mut ty, "type", text("string"));
        put(&mut params, "type", Value::Array(ty));
        params
    }
}

// ============================================================================
// 3. WP_REST_Terms_Controller
// ============================================================================

/// `wp-includes/rest-api/endpoints/class-wp-rest-terms-controller.php`.
#[derive(Clone, Debug)]
pub struct WpRestTermsController {
    pub taxonomy: String,
    pub rest_base: String,
    pub namespace: String,
    pub meta: WpRestTermMetaFields,
}

impl WpRestTermsController {
    /// `WP_REST_Terms_Controller::__construct( $taxonomy )`.
    pub fn new(taxonomy: &str, reg: &TaxonomyRegistry) -> Self {
        let (rest_base, namespace) = match reg.get(taxonomy.as_bytes()) {
            Some(t) => (
                String::from_utf8_lossy(&taxonomy_rest_base(t)).into_owned(),
                String::from_utf8_lossy(&taxonomy_rest_namespace(t)).into_owned(),
            ),
            None => (taxonomy.to_owned(), "wp/v2".to_owned()),
        };
        Self {
            taxonomy: taxonomy.to_owned(),
            rest_base,
            namespace,
            meta: WpRestTermMetaFields::new(taxonomy),
        }
    }

    /// `WP_REST_Terms_Controller::check_is_taxonomy_allowed( $taxonomy )`.
    pub fn check_is_taxonomy_allowed(&self, taxonomy: &str, reg: &TaxonomyRegistry) -> bool {
        reg.get(taxonomy.as_bytes()).is_some_and(|t| t.show_in_rest)
    }

    /// `WP_REST_Terms_Controller::register_routes()`.
    pub fn register_routes(&self, reg: &TaxonomyRegistry) -> PhpArray {
        let mut routes = PhpArray::new();

        let mut col = PhpArray::new();
        put(&mut col, "methods", list_str(&["GET", "POST"]));
        put(&mut col, "allow_batch", Value::Bool(true));
        put(
            &mut routes,
            &format!("/{}/{}", self.namespace, self.rest_base),
            Value::Array(col),
        );

        let mut item = PhpArray::new();
        put(
            &mut item,
            "methods",
            list_str(&["GET", "POST, PUT, PATCH", "DELETE"]),
        );
        put(&mut item, "allow_batch", Value::Bool(true));
        let _ = self.get_item_schema(reg);
        put(
            &mut routes,
            &format!("/{}/{}/(?P<id>[\\d]+)", self.namespace, self.rest_base),
            Value::Array(item),
        );

        routes
    }

    /// `WP_REST_Terms_Controller::get_term( $id )`.
    pub fn get_term<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        id: i64,
    ) -> Result<Value, RestError> {
        let err = || {
            wp_error(
                "rest_term_invalid",
                "Term does not exist.",
                Some(error_status_data(404)),
            )
        };
        if !self.check_is_taxonomy_allowed(&self.taxonomy, reg) || id <= 0 {
            return Ok(err());
        }
        let term = tf::get_term(
            ctx,
            reg,
            &Value::Int(id),
            self.taxonomy.as_bytes(),
            Output::Object,
            b"raw",
        )?;
        if is_empty_val(&term)
            || is_wp_error(&term)
            || term_prop_bytes(&term, "taxonomy") != self.taxonomy.as_bytes()
        {
            return Ok(err());
        }
        Ok(term)
    }

    /// `WP_REST_Terms_Controller::get_item_permissions_check( $request )`.
    pub fn get_item_permissions_check<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        request: &PhpArray,
    ) -> Result<Value, RestError> {
        let id = req_get(request, "id").map_or(0, Value::to_int);
        let term = self.get_term(ctx, reg, id)?;
        if is_wp_error(&term) {
            return Ok(term);
        }
        if req_str(request, "context") == Some(b"edit") {
            let term_id = term_prop_int(&term, "term_id");
            if !can(ctx, b"edit_term", &[Value::Int(term_id)])? {
                return Ok(wp_error(
                    "rest_forbidden_context",
                    "Sorry, you are not allowed to edit this term.",
                    Some(error_status_data(auth_required_code(ctx))),
                ));
            }
        }
        Ok(Value::Bool(true))
    }

    /// `WP_REST_Terms_Controller::get_item( $request )`.
    pub fn get_item<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        request: &PhpArray,
        method: &str,
    ) -> Result<Value, RestError> {
        let id = req_get(request, "id").map_or(0, Value::to_int);
        let term = self.get_term(ctx, reg, id)?;
        if is_wp_error(&term) {
            return Ok(term);
        }
        self.prepare_item_for_response(ctx, reg, &term, request, method)
    }

    /// `WP_REST_Terms_Controller::create_item_permissions_check( $request )`.
    pub fn create_item_permissions_check<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
    ) -> Result<Value, RestError> {
        if !self.check_is_taxonomy_allowed(&self.taxonomy, reg) {
            return Ok(Value::Bool(false));
        }
        let Some(tax) = reg.get(self.taxonomy.as_bytes()) else {
            return Ok(Value::Bool(false));
        };
        let hierarchical = is_taxonomy_hierarchical(reg, &text(&self.taxonomy));
        let needed_cap = if hierarchical {
            taxonomy_cap_bytes(tax, "edit_terms")
        } else {
            taxonomy_cap_bytes(tax, "assign_terms")
        };
        if needed_cap.is_empty() || !can(ctx, &needed_cap, &[])? {
            return Ok(wp_error(
                "rest_cannot_create",
                "Sorry, you are not allowed to create terms in this taxonomy.",
                Some(error_status_data(auth_required_code(ctx))),
            ));
        }
        Ok(Value::Bool(true))
    }

    /// `WP_REST_Terms_Controller::create_item( $request )`.
    pub fn create_item<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        request: &PhpArray,
    ) -> Result<Value, RestError> {
        if let Some(parent_val) = req_get(request, "parent") {
            if !is_taxonomy_hierarchical(reg, &text(&self.taxonomy)) {
                return Ok(wp_error(
                    "rest_taxonomy_not_hierarchical",
                    "Cannot set parent term, taxonomy is not hierarchical.",
                    Some(error_status_data(400)),
                ));
            }
            let parent = tf::get_term(
                ctx,
                reg,
                &Value::Int(parent_val.to_int()),
                self.taxonomy.as_bytes(),
                Output::Object,
                b"raw",
            )?;
            if is_empty_val(&parent) || is_wp_error(&parent) {
                return Ok(wp_error(
                    "rest_term_invalid",
                    "Parent term does not exist.",
                    Some(error_status_data(400)),
                ));
            }
        }

        let prepared = self.prepare_item_for_database(ctx, reg, request)?;
        let (name_val, args_arr) = match &prepared {
            Value::Object { properties, .. } | Value::Array(properties) => (
                properties
                    .get_bytes(b"name")
                    .cloned()
                    .unwrap_or_else(|| text("")),
                properties.clone(),
            ),
            _ => (text(""), PhpArray::new()),
        };

        let inserted = tw::wp_insert_term(
            ctx,
            reg,
            &name_val,
            self.taxonomy.as_bytes(),
            &Value::Array(args_arr),
        )?;
        if is_wp_error(&inserted) {
            // If term_exists, enrich error data with status 400 and term_id.
            if let Value::Object { mut properties, .. } = inserted {
                let term_id = properties
                    .get_bytes(b"error_data")
                    .and_then(|v| match v {
                        Value::Array(ed) => ed.get_bytes(b"term_exists").map(Value::to_int),
                        _ => None,
                    })
                    .unwrap_or(0);
                if term_id > 0 {
                    let mut extra = PhpArray::new();
                    put(&mut extra, "status", Value::Int(400));
                    put(&mut extra, "term_id", Value::Int(term_id));
                    if let Some(Value::Array(ed)) = properties.get_mut(&key("error_data")) {
                        put(ed, "term_exists", Value::Array(extra));
                    }
                }
                return Ok(Value::Object {
                    class: "WP_Error".into(),
                    properties,
                });
            }
            return Ok(inserted);
        }

        let term_id = match &inserted {
            Value::Array(a) => a.get_bytes(b"term_id").map_or(0, Value::to_int),
            _ => 0,
        };
        let term = tf::get_term(
            ctx,
            reg,
            &Value::Int(term_id),
            self.taxonomy.as_bytes(),
            Output::Object,
            b"raw",
        )?;

        do_action(
            ctx,
            &format!("rest_insert_{}", self.taxonomy),
            &[term.clone(), wp_rest_request_obj(), Value::Bool(true)],
        );

        let mut edit_req = request.clone();
        put(&mut edit_req, "context", text("edit"));

        do_action(
            ctx,
            &format!("rest_after_insert_{}", self.taxonomy),
            &[term.clone(), wp_rest_request_obj(), Value::Bool(true)],
        );

        let mut response = self.prepare_item_for_response(ctx, reg, &term, &edit_req, "POST")?;
        let location = rest_url(
            ctx,
            format!("{}/{}/{}", self.namespace, self.rest_base, term_id).as_bytes(),
        )?;
        if let Value::Array(ref mut r) = response {
            put(r, "status", Value::Int(201));
            if let Some(Value::Array(hdrs)) = r.get_mut(&key("headers")) {
                put(hdrs, "Location", bytes(&location));
            }
        }
        Ok(response)
    }

    /// `WP_REST_Terms_Controller::update_item_permissions_check( $request )`.
    pub fn update_item_permissions_check<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        request: &PhpArray,
    ) -> Result<Value, RestError> {
        let id = req_get(request, "id").map_or(0, Value::to_int);
        let term = self.get_term(ctx, reg, id)?;
        if is_wp_error(&term) {
            return Ok(term);
        }
        let term_id = term_prop_int(&term, "term_id");
        if !can(ctx, b"edit_term", &[Value::Int(term_id)])? {
            return Ok(wp_error(
                "rest_cannot_update",
                "Sorry, you are not allowed to edit this term.",
                Some(error_status_data(auth_required_code(ctx))),
            ));
        }
        Ok(Value::Bool(true))
    }

    /// `WP_REST_Terms_Controller::update_item( $request )`.
    pub fn update_item<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        request: &PhpArray,
    ) -> Result<Value, RestError> {
        let id = req_get(request, "id").map_or(0, Value::to_int);
        let term = self.get_term(ctx, reg, id)?;
        if is_wp_error(&term) {
            return Ok(term);
        }

        if let Some(parent_val) = req_get(request, "parent") {
            if !is_taxonomy_hierarchical(reg, &text(&self.taxonomy)) {
                return Ok(wp_error(
                    "rest_taxonomy_not_hierarchical",
                    "Cannot set parent term, taxonomy is not hierarchical.",
                    Some(error_status_data(400)),
                ));
            }
            let parent = tf::get_term(
                ctx,
                reg,
                &Value::Int(parent_val.to_int()),
                self.taxonomy.as_bytes(),
                Output::Object,
                b"raw",
            )?;
            if is_empty_val(&parent) || is_wp_error(&parent) {
                return Ok(wp_error(
                    "rest_term_invalid",
                    "Parent term does not exist.",
                    Some(error_status_data(400)),
                ));
            }
        }

        let term_id = term_prop_int(&term, "term_id");
        let term_tax = term_prop_bytes(&term, "taxonomy");
        let prepared = self.prepare_item_for_database(ctx, reg, request)?;
        let args_arr = match &prepared {
            Value::Object { properties, .. } | Value::Array(properties) => properties.clone(),
            _ => PhpArray::new(),
        };
        if !args_arr.is_empty() {
            let upd = tw::wp_update_term(ctx, reg, term_id, &term_tax, &Value::Array(args_arr))?;
            if is_wp_error(&upd) {
                return Ok(upd);
            }
        }

        let term = tf::get_term(
            ctx,
            reg,
            &Value::Int(term_id),
            self.taxonomy.as_bytes(),
            Output::Object,
            b"raw",
        )?;

        do_action(
            ctx,
            &format!("rest_insert_{}", self.taxonomy),
            &[term.clone(), wp_rest_request_obj(), Value::Bool(false)],
        );

        let mut edit_req = request.clone();
        put(&mut edit_req, "context", text("edit"));

        do_action(
            ctx,
            &format!("rest_after_insert_{}", self.taxonomy),
            &[term.clone(), wp_rest_request_obj(), Value::Bool(false)],
        );

        self.prepare_item_for_response(ctx, reg, &term, &edit_req, "POST")
    }

    /// `WP_REST_Terms_Controller::delete_item_permissions_check( $request )`.
    pub fn delete_item_permissions_check<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        request: &PhpArray,
    ) -> Result<Value, RestError> {
        let id = req_get(request, "id").map_or(0, Value::to_int);
        let term = self.get_term(ctx, reg, id)?;
        if is_wp_error(&term) {
            return Ok(term);
        }
        let term_id = term_prop_int(&term, "term_id");
        if !can(ctx, b"delete_term", &[Value::Int(term_id)])? {
            return Ok(wp_error(
                "rest_cannot_delete",
                "Sorry, you are not allowed to delete this term.",
                Some(error_status_data(auth_required_code(ctx))),
            ));
        }
        Ok(Value::Bool(true))
    }

    /// `WP_REST_Terms_Controller::delete_item( $request )`.
    pub fn delete_item<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        request: &PhpArray,
    ) -> Result<Value, RestError> {
        let id = req_get(request, "id").map_or(0, Value::to_int);
        let term = self.get_term(ctx, reg, id)?;
        if is_wp_error(&term) {
            return Ok(term);
        }

        let force = req_get(request, "force").is_some_and(Value::to_bool);
        if !force {
            return Ok(wp_error(
                "rest_trash_not_supported",
                "Terms do not support trashing. Set 'force=true' to delete.",
                Some(error_status_data(501)),
            ));
        }

        let mut view_req = request.clone();
        put(&mut view_req, "context", text("view"));
        let previous = self.prepare_item_for_response(ctx, reg, &term, &view_req, "DELETE")?;
        let prev_data = match &previous {
            Value::Array(r) => r.get_bytes(b"data").cloned().unwrap_or(Value::Null),
            other => other.clone(),
        };

        let term_id = term_prop_int(&term, "term_id");
        let term_tax = term_prop_bytes(&term, "taxonomy");
        let retval =
            tw::wp_delete_term(ctx, reg, term_id, &term_tax, &Value::Array(PhpArray::new()))?;
        if !retval.to_bool() || is_wp_error(&retval) {
            return Ok(wp_error(
                "rest_cannot_delete",
                "The term cannot be deleted.",
                Some(error_status_data(500)),
            ));
        }

        let mut body = PhpArray::new();
        put(&mut body, "deleted", Value::Bool(true));
        put(&mut body, "previous", prev_data);
        let resp_obj = wp_rest_response_obj(Value::Array(body.clone()), PhpArray::new(), 200);
        let response = Value::Array(make_rest_response(
            Value::Array(body),
            200,
            PhpArray::new(),
            PhpArray::new(),
        ));

        do_action(
            ctx,
            &format!("rest_delete_{}", self.taxonomy),
            &[term, resp_obj, wp_rest_request_obj()],
        );

        Ok(response)
    }

    /// `WP_REST_Terms_Controller::prepare_item_for_database( $request )`.
    pub fn prepare_item_for_database<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        request: &PhpArray,
    ) -> Result<Value, RestError> {
        let schema = self.get_item_schema(reg);
        let props = match schema.get_bytes(b"properties") {
            Some(Value::Array(p)) => p,
            _ => &schema,
        };
        let mut prepared = PhpArray::new();

        for field in ["name", "slug", "taxonomy", "description"] {
            if let Some(val) = req_get(request, field)
                && props.get_bytes(field.as_bytes()).is_some()
            {
                put(&mut prepared, field, val.clone());
            }
        }
        if let Some(parent_val) = req_get(request, "parent")
            && props.get_bytes(b"parent").is_some()
        {
            let requested = parent_val.to_int();
            let mut parent_id = 0i64;
            if requested != 0 {
                let p = tf::get_term(
                    ctx,
                    reg,
                    &Value::Int(requested),
                    self.taxonomy.as_bytes(),
                    Output::Object,
                    b"raw",
                )?;
                if matches!(p, Value::Object { ref class, .. } if class == "WP_Term") {
                    parent_id = term_prop_int(&p, "term_id");
                }
            }
            put(&mut prepared, "parent", Value::Int(parent_id));
        }

        let obj = Value::Object {
            class: "stdClass".into(),
            properties: prepared,
        };
        Ok(apply_filters(
            ctx,
            &format!("rest_pre_insert_{}", self.taxonomy),
            obj,
            &[wp_rest_request_obj()],
        ))
    }

    /// `WP_REST_Terms_Controller::prepare_item_for_response( $item, $request )`.
    pub fn prepare_item_for_response<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        term: &Value,
        request: &PhpArray,
        method: &str,
    ) -> Result<Value, RestError> {
        if method.eq_ignore_ascii_case("HEAD") {
            let resp_obj =
                wp_rest_response_obj(Value::Array(PhpArray::new()), PhpArray::new(), 200);
            let filtered = apply_filters(
                ctx,
                &format!("rest_prepare_{}", self.taxonomy),
                resp_obj,
                &[term.clone(), wp_rest_request_obj()],
            );
            if is_wp_error(&filtered) {
                return Ok(filtered);
            }
            return Ok(Value::Array(make_rest_response(
                Value::Array(PhpArray::new()),
                200,
                PhpArray::new(),
                PhpArray::new(),
            )));
        }

        let schema = self.get_item_schema(reg);
        let props = match schema.get_bytes(b"properties") {
            Some(Value::Array(p)) => p,
            _ => &schema,
        };

        let term_id = term_prop_int(term, "term_id");
        let mut data = PhpArray::new();
        put(&mut data, "id", Value::Int(term_id));
        put(&mut data, "count", Value::Int(term_prop_int(term, "count")));
        put(
            &mut data,
            "description",
            bytes(&term_prop_bytes(term, "description")),
        );
        let link = tf::get_term_link(ctx, reg, term, self.taxonomy.as_bytes())?;
        put(&mut data, "link", link);
        put(&mut data, "name", bytes(&term_prop_bytes(term, "name")));
        put(&mut data, "slug", bytes(&term_prop_bytes(term, "slug")));
        put(
            &mut data,
            "taxonomy",
            bytes(&term_prop_bytes(term, "taxonomy")),
        );
        if props.get_bytes(b"parent").is_some() {
            put(
                &mut data,
                "parent",
                Value::Int(term_prop_int(term, "parent")),
            );
        }
        put(
            &mut data,
            "meta",
            Value::Array(self.meta.get_value(term_id)),
        );

        let context = req_str(request, "context")
            .filter(|s| !s.is_empty())
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .unwrap_or_else(|| "view".to_owned());
        let data = filter_response_by_context(data, &schema, &context);
        let links = self.prepare_links(ctx, reg, term)?;
        let resp_obj = wp_rest_response_obj(Value::Array(data.clone()), PhpArray::new(), 200);
        let filtered = apply_filters(
            ctx,
            &format!("rest_prepare_{}", self.taxonomy),
            resp_obj,
            &[term.clone(), wp_rest_request_obj()],
        );
        if is_wp_error(&filtered) {
            return Ok(filtered);
        }
        Ok(Value::Array(make_rest_response(
            Value::Array(data),
            200,
            links,
            PhpArray::new(),
        )))
    }

    /// `WP_REST_Terms_Controller::prepare_links( $term )`.
    pub fn prepare_links<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        term: &Value,
    ) -> Result<PhpArray, RestError> {
        let mut links = PhpArray::new();

        let self_route = rest_route_for_term(reg, term).unwrap_or_default();
        let mut self_link = PhpArray::new();
        put(&mut self_link, "href", bytes(&rest_url(ctx, &self_route)?));
        put(&mut links, "self", Value::Array(self_link));

        let col_route =
            rest_route_for_taxonomy_items(reg, self.taxonomy.as_bytes()).unwrap_or_default();
        let mut col_link = PhpArray::new();
        put(&mut col_link, "href", bytes(&rest_url(ctx, &col_route)?));
        put(&mut links, "collection", Value::Array(col_link));

        let about_href = rest_url(
            ctx,
            format!("wp/v2/taxonomies/{}", self.taxonomy).as_bytes(),
        )?;
        let mut about_link = PhpArray::new();
        put(&mut about_link, "href", bytes(&about_href));
        put(&mut links, "about", Value::Array(about_link));

        let parent_id = term_prop_int(term, "parent");
        let term_tax = term_prop_bytes(term, "taxonomy");
        if parent_id != 0 {
            let parent_term = tf::get_term(
                ctx,
                reg,
                &Value::Int(parent_id),
                &term_tax,
                Output::Object,
                b"raw",
            )?;
            if !is_empty_val(&parent_term) && !is_wp_error(&parent_term) {
                let up_route = rest_route_for_term(reg, &parent_term).unwrap_or_default();
                let mut up = PhpArray::new();
                put(&mut up, "href", bytes(&rest_url(ctx, &up_route)?));
                put(&mut up, "embeddable", Value::Bool(true));
                put(&mut links, "up", Value::Array(up));
            }
        }

        if let Some(tax_obj) = reg.get(&term_tax)
            && !tax_obj.object_type.is_empty()
        {
            let term_id = term_prop_int(term, "term_id");
            let mut pt_links = PhpArray::new();
            let mut idx = 0i64;
            for pt in &tax_obj.object_type {
                if let Some(rest_path) = rest_route_for_post_type_items(pt) {
                    let base_url = rest_url(ctx, rest_path.as_bytes())?;
                    let href = add_query_arg(
                        ctx,
                        &[(self.rest_base.as_bytes().to_vec(), Value::Int(term_id))],
                        &base_url,
                    )?;
                    let mut entry = PhpArray::new();
                    put(&mut entry, "href", bytes(&href));
                    pt_links.insert(Key::Int(idx), Value::Array(entry));
                    idx += 1;
                }
            }
            if idx > 0 {
                put(
                    &mut links,
                    "https://api.w.org/post_type",
                    Value::Array(pt_links),
                );
            }
        }

        Ok(links)
    }

    /// `WP_REST_Terms_Controller::get_items( $request )`.
    pub fn get_items<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        request: &PhpArray,
        method: &str,
    ) -> Result<Value, RestError> {
        let registered = self.get_collection_params(ctx, reg);
        let mut prepared = PhpArray::new();
        put(&mut prepared, "taxonomy", text(&self.taxonomy));

        for (api_param, wp_param) in [
            ("exclude", "exclude"),
            ("include", "include"),
            ("order", "order"),
            ("orderby", "orderby"),
            ("post", "post"),
            ("hide_empty", "hide_empty"),
            ("per_page", "number"),
            ("search", "search"),
            ("slug", "slug"),
        ] {
            if registered.get_bytes(api_param.as_bytes()).is_some()
                && let Some(v) = req_get(request, api_param)
            {
                put(&mut prepared, wp_param, v.clone());
            }
        }

        if prepared.get_bytes(b"number").is_none() {
            put(&mut prepared, "number", Value::Int(10));
        }

        if let Some(ob) = req_str(request, "orderby")
            && ob == b"include_slugs"
        {
            put(&mut prepared, "orderby", text("slug__in"));
        }

        let per_page = prepared
            .get_bytes(b"number")
            .map_or(10, Value::to_int)
            .max(1);
        let page = req_get(request, "page").map_or(1, Value::to_int).max(1);
        if registered.get_bytes(b"offset").is_some()
            && let Some(off) = req_get(request, "offset")
            && !is_empty_val(off)
        {
            put(&mut prepared, "offset", off.clone());
        } else {
            put(&mut prepared, "offset", Value::Int((page - 1) * per_page));
        }

        let is_hier = reg
            .get(self.taxonomy.as_bytes())
            .is_some_and(|t| t.hierarchical);
        if is_hier
            && registered.get_bytes(b"parent").is_some()
            && let Some(p) = req_get(request, "parent")
        {
            put(&mut prepared, "parent", Value::Int(p.to_int()));
        }

        let is_head = method.eq_ignore_ascii_case("HEAD");
        if is_head {
            put(&mut prepared, "fields", text("ids"));
            put(&mut prepared, "update_term_meta_cache", Value::Bool(false));
        }

        let filtered = apply_filters(
            ctx,
            &format!("rest_{}_query", self.taxonomy),
            Value::Array(prepared),
            &[wp_rest_request_obj()],
        );
        let mut prepared = match filtered {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        };

        let query_result = if let Some(post_val) = prepared
            .get_bytes(b"post")
            .filter(|v| !is_empty_val(v))
            .cloned()
        {
            let res = tf::wp_get_object_terms(
                ctx,
                reg,
                &post_val,
                &text(&self.taxonomy),
                &Value::Array(prepared.clone()),
            )?;
            put(&mut prepared, "object_ids", post_val);
            res
        } else {
            tf::get_terms(ctx, reg, &Value::Array(prepared.clone()), &Value::Null)?
        };

        let mut count_args = prepared.clone();
        count_args.remove(&key("number"));
        count_args.remove(&key("offset"));
        let count_val = ta::wp_count_terms(
            ctx,
            reg,
            &Value::Array(count_args),
            &Value::Array(PhpArray::new()),
        )?;
        let total_terms = if is_empty_val(&count_val) || is_wp_error(&count_val) {
            0
        } else {
            count_val.to_int()
        };

        let mut items = PhpArray::new();
        if !is_head && let Value::Array(terms_arr) = query_result {
            let is_edit = req_str(request, "context") == Some(b"edit");
            let mut idx = 0i64;
            for (_, term) in terms_arr.iter() {
                if is_edit {
                    let tid = term_prop_int(term, "term_id");
                    if !can(ctx, b"edit_term", &[Value::Int(tid)])? {
                        continue;
                    }
                }
                let resp = self.prepare_item_for_response(ctx, reg, term, request, method)?;
                let item_data = match &resp {
                    Value::Array(r) => r.get_bytes(b"data").cloned().unwrap_or(Value::Null),
                    other => other.clone(),
                };
                items.insert(Key::Int(idx), item_data);
                idx += 1;
            }
        }

        let max_pages = if total_terms == 0 {
            0
        } else {
            (total_terms + per_page - 1) / per_page
        };
        let mut headers = PhpArray::new();
        put(&mut headers, "X-WP-Total", Value::Int(total_terms));
        put(&mut headers, "X-WP-TotalPages", Value::Int(max_pages));

        Ok(Value::Array(make_rest_response(
            Value::Array(items),
            200,
            PhpArray::new(),
            headers,
        )))
    }

    /// `WP_REST_Terms_Controller::get_item_schema()`.
    pub fn get_item_schema(&self, reg: &TaxonomyRegistry) -> PhpArray {
        let mut props = PhpArray::new();

        {
            let mut p = PhpArray::new();
            put(
                &mut p,
                "description",
                text("Unique identifier for the term."),
            );
            put(&mut p, "type", text("integer"));
            put(&mut p, "context", list_str(&["view", "embed", "edit"]));
            put(&mut p, "readonly", Value::Bool(true));
            put(&mut props, "id", Value::Array(p));
        }
        {
            let mut p = PhpArray::new();
            put(
                &mut p,
                "description",
                text("Number of published posts for the term."),
            );
            put(&mut p, "type", text("integer"));
            put(&mut p, "context", list_str(&["view", "edit"]));
            put(&mut p, "readonly", Value::Bool(true));
            put(&mut props, "count", Value::Array(p));
        }
        {
            let mut p = PhpArray::new();
            put(&mut p, "description", text("HTML description of the term."));
            put(&mut p, "type", text("string"));
            put(&mut p, "context", list_str(&["view", "edit"]));
            put(&mut props, "description", Value::Array(p));
        }
        {
            let mut p = PhpArray::new();
            put(&mut p, "description", text("URL of the term."));
            put(&mut p, "type", text("string"));
            put(&mut p, "format", text("uri"));
            put(&mut p, "context", list_str(&["view", "embed", "edit"]));
            put(&mut p, "readonly", Value::Bool(true));
            put(&mut props, "link", Value::Array(p));
        }
        {
            let mut p = PhpArray::new();
            put(&mut p, "description", text("HTML title for the term."));
            put(&mut p, "type", text("string"));
            put(&mut p, "context", list_str(&["view", "embed", "edit"]));
            put(&mut p, "required", Value::Bool(true));
            put(&mut props, "name", Value::Array(p));
        }
        {
            let mut p = PhpArray::new();
            put(
                &mut p,
                "description",
                text("An alphanumeric identifier for the term unique to its type."),
            );
            put(&mut p, "type", text("string"));
            put(&mut p, "context", list_str(&["view", "embed", "edit"]));
            put(&mut props, "slug", Value::Array(p));
        }
        {
            let mut p = PhpArray::new();
            put(
                &mut p,
                "description",
                text("Type attribution for the term."),
            );
            put(&mut p, "type", text("string"));
            put(&mut p, "enum", list_str(&[&self.taxonomy]));
            put(&mut p, "context", list_str(&["view", "embed", "edit"]));
            put(&mut p, "readonly", Value::Bool(true));
            put(&mut props, "taxonomy", Value::Array(p));
        }

        if reg
            .get(self.taxonomy.as_bytes())
            .is_some_and(|t| t.hierarchical)
        {
            let mut p = PhpArray::new();
            put(&mut p, "description", text("The parent term ID."));
            put(&mut p, "type", text("integer"));
            put(&mut p, "context", list_str(&["view", "edit"]));
            put(&mut props, "parent", Value::Array(p));
        }

        put(
            &mut props,
            "meta",
            Value::Array(self.meta.get_field_schema()),
        );

        let mut schema = PhpArray::new();
        put(
            &mut schema,
            "$schema",
            text("http://json-schema.org/draft-04/schema#"),
        );
        put(
            &mut schema,
            "title",
            text(if self.taxonomy == "post_tag" {
                "tag"
            } else {
                &self.taxonomy
            }),
        );
        put(&mut schema, "type", text("object"));
        put(&mut schema, "properties", Value::Array(props));
        schema
    }

    /// `WP_REST_Terms_Controller::get_collection_params()`.
    pub fn get_collection_params<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
    ) -> PhpArray {
        let mut params = PhpArray::new();
        put(
            &mut params,
            "context",
            Value::Array(get_context_param(&self.get_item_schema(reg), Some("view"))),
        );

        let mut page = PhpArray::new();
        put(
            &mut page,
            "description",
            text("Current page of the collection."),
        );
        put(&mut page, "type", text("integer"));
        put(&mut page, "default", Value::Int(1));
        put(&mut page, "sanitize_callback", text("absint"));
        put(
            &mut page,
            "validate_callback",
            text("rest_validate_request_arg"),
        );
        put(&mut page, "minimum", Value::Int(1));
        put(&mut params, "page", Value::Array(page));

        let mut per_page = PhpArray::new();
        put(
            &mut per_page,
            "description",
            text("Maximum number of items to be returned in result set."),
        );
        put(&mut per_page, "type", text("integer"));
        put(&mut per_page, "default", Value::Int(10));
        put(&mut per_page, "minimum", Value::Int(1));
        put(&mut per_page, "maximum", Value::Int(100));
        put(&mut per_page, "sanitize_callback", text("absint"));
        put(
            &mut per_page,
            "validate_callback",
            text("rest_validate_request_arg"),
        );
        put(&mut params, "per_page", Value::Array(per_page));

        let mut search = PhpArray::new();
        put(
            &mut search,
            "description",
            text("Limit results to those matching a string."),
        );
        put(&mut search, "type", text("string"));
        put(
            &mut search,
            "sanitize_callback",
            text("sanitize_text_field"),
        );
        put(
            &mut search,
            "validate_callback",
            text("rest_validate_request_arg"),
        );
        put(&mut params, "search", Value::Array(search));

        let int_items = || {
            let mut it = PhpArray::new();
            put(&mut it, "type", text("integer"));
            Value::Array(it)
        };

        let mut exclude = PhpArray::new();
        put(
            &mut exclude,
            "description",
            text("Ensure result set excludes specific IDs."),
        );
        put(&mut exclude, "type", text("array"));
        put(&mut exclude, "items", int_items());
        put(&mut exclude, "default", Value::Array(PhpArray::new()));
        put(&mut params, "exclude", Value::Array(exclude));

        let mut include = PhpArray::new();
        put(
            &mut include,
            "description",
            text("Limit result set to specific IDs."),
        );
        put(&mut include, "type", text("array"));
        put(&mut include, "items", int_items());
        put(&mut include, "default", Value::Array(PhpArray::new()));
        put(&mut params, "include", Value::Array(include));

        let hierarchical = reg
            .get(self.taxonomy.as_bytes())
            .is_some_and(|t| t.hierarchical);

        if !hierarchical {
            let mut offset = PhpArray::new();
            put(
                &mut offset,
                "description",
                text("Offset the result set by a specific number of items."),
            );
            put(&mut offset, "type", text("integer"));
            put(&mut params, "offset", Value::Array(offset));
        }

        let mut order = PhpArray::new();
        put(
            &mut order,
            "description",
            text("Order sort attribute ascending or descending."),
        );
        put(&mut order, "type", text("string"));
        put(&mut order, "default", text("asc"));
        put(&mut order, "enum", list_str(&["asc", "desc"]));
        put(&mut params, "order", Value::Array(order));

        let mut orderby = PhpArray::new();
        put(
            &mut orderby,
            "description",
            text("Sort collection by term attribute."),
        );
        put(&mut orderby, "type", text("string"));
        put(&mut orderby, "default", text("name"));
        put(
            &mut orderby,
            "enum",
            list_str(&[
                "id",
                "include",
                "name",
                "slug",
                "include_slugs",
                "term_group",
                "description",
                "count",
            ]),
        );
        put(&mut params, "orderby", Value::Array(orderby));

        let mut hide_empty = PhpArray::new();
        put(
            &mut hide_empty,
            "description",
            text("Whether to hide terms not assigned to any posts."),
        );
        put(&mut hide_empty, "type", text("boolean"));
        put(&mut hide_empty, "default", Value::Bool(false));
        put(&mut params, "hide_empty", Value::Array(hide_empty));

        if hierarchical {
            let mut parent = PhpArray::new();
            put(
                &mut parent,
                "description",
                text("Limit result set to terms assigned to a specific parent."),
            );
            put(&mut parent, "type", text("integer"));
            put(&mut params, "parent", Value::Array(parent));
        }

        let mut post = PhpArray::new();
        put(
            &mut post,
            "description",
            text("Limit result set to terms assigned to a specific post."),
        );
        put(&mut post, "type", text("integer"));
        put(&mut post, "default", Value::Null);
        put(&mut params, "post", Value::Array(post));

        let mut slug = PhpArray::new();
        put(
            &mut slug,
            "description",
            text("Limit result set to terms with one or more specific slugs."),
        );
        put(&mut slug, "type", text("array"));
        let mut slug_items = PhpArray::new();
        put(&mut slug_items, "type", text("string"));
        put(&mut slug, "items", Value::Array(slug_items));
        put(&mut params, "slug", Value::Array(slug));

        let tax_val = reg
            .get(self.taxonomy.as_bytes())
            .map(TaxonomyObject::to_value)
            .unwrap_or(Value::Bool(false));
        match apply_filters(
            ctx,
            &format!("rest_{}_collection_params", self.taxonomy),
            Value::Array(params),
            &[tax_val],
        ) {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        }
    }
}

// ============================================================================
// 4. WP_REST_Term_Search_Handler
// ============================================================================

/// `wp-includes/rest-api/search/class-wp-rest-term-search-handler.php`.
#[derive(Clone, Debug)]
pub struct WpRestTermSearchHandler {
    pub type_name: String,
    pub subtypes: Vec<String>,
}

impl WpRestTermSearchHandler {
    /// `WP_REST_Term_Search_Handler::__construct()`.
    pub fn new(reg: &TaxonomyRegistry) -> Self {
        let subtypes = reg
            .iter()
            .filter(|t| t.public && t.show_in_rest)
            .map(|t| String::from_utf8_lossy(&t.name).into_owned())
            .collect();
        Self {
            type_name: "term".to_owned(),
            subtypes,
        }
    }

    /// `WP_REST_Term_Search_Handler::search_items( $request )`.
    pub fn search_items<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        request: &PhpArray,
    ) -> Result<PhpArray, RestError> {
        let req_subtypes: Vec<String> = match req_get(request, "subtype") {
            Some(Value::Array(a)) => a
                .iter()
                .map(|(_, v)| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .collect(),
            Some(v) => vec![String::from_utf8_lossy(&v.to_string_bytes()).into_owned()],
            None => vec!["any".to_owned()],
        };
        let taxonomies = if req_subtypes.iter().any(|s| s == "any") {
            self.subtypes.clone()
        } else {
            req_subtypes
        };

        let page = req_get(request, "page").map_or(1, Value::to_int);
        let per_page = req_get(request, "per_page").map_or(10, Value::to_int);

        let mut tax_arr = PhpArray::new();
        for (i, t) in taxonomies.iter().enumerate() {
            tax_arr.insert(Key::Int(i as i64), text(t));
        }

        let mut query_args = PhpArray::new();
        put(&mut query_args, "taxonomy", Value::Array(tax_arr));
        put(&mut query_args, "hide_empty", Value::Bool(false));
        put(&mut query_args, "offset", Value::Int((page - 1) * per_page));
        put(&mut query_args, "number", Value::Int(per_page));

        for field in ["search", "exclude", "include"] {
            if let Some(v) = req_get(request, field)
                && !is_empty_val(v)
            {
                put(&mut query_args, field, v.clone());
            }
        }

        let filtered = apply_filters(
            ctx,
            "rest_term_search_query",
            Value::Array(query_args),
            &[wp_rest_request_obj()],
        );
        let query_args = match filtered {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        };

        let tq = TermQuery::with_query(ctx, reg, &Value::Array(query_args.clone()))?;
        let mut found_ids = PhpArray::new();
        if let Value::Array(terms) = &tq.terms {
            for (i, (_, term)) in terms.iter().enumerate() {
                found_ids.insert(
                    Key::Int(i as i64),
                    Value::Int(term_prop_int(term, "term_id")),
                );
            }
        }

        let mut count_args = query_args;
        count_args.remove(&key("offset"));
        count_args.remove(&key("number"));
        let count_val = ta::wp_count_terms(
            ctx,
            reg,
            &Value::Array(count_args),
            &Value::Array(PhpArray::new()),
        )?;
        let total = if is_empty_val(&count_val) || is_wp_error(&count_val) {
            Value::Int(0)
        } else {
            count_val
        };

        let mut res = PhpArray::new();
        put(&mut res, "ids", Value::Array(found_ids));
        put(&mut res, "total", total);
        Ok(res)
    }

    /// `WP_REST_Term_Search_Handler::prepare_item( $id, $fields )`.
    pub fn prepare_item<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        id: i64,
        fields: &[&str],
    ) -> Result<PhpArray, RestError> {
        let term = tf::get_term(ctx, reg, &Value::Int(id), b"", Output::Object, b"raw")?;
        let mut data = PhpArray::new();
        if fields.contains(&"id") {
            put(&mut data, "id", Value::Int(id));
        }
        if fields.contains(&"title") {
            put(&mut data, "title", bytes(&term_prop_bytes(&term, "name")));
        }
        if fields.contains(&"url") {
            let link = tf::get_term_link(ctx, reg, &Value::Int(id), b"")?;
            put(&mut data, "url", link);
        }
        if fields.contains(&"type") {
            put(
                &mut data,
                "type",
                bytes(&term_prop_bytes(&term, "taxonomy")),
            );
        }
        Ok(data)
    }

    /// `WP_REST_Term_Search_Handler::prepare_item_links( $id )`.
    pub fn prepare_item_links<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        id: i64,
    ) -> Result<PhpArray, RestError> {
        let term = tf::get_term(ctx, reg, &Value::Int(id), b"", Output::Object, b"raw")?;
        let mut links = PhpArray::new();
        if let Some(route) = rest_route_for_term(reg, &term) {
            let mut self_link = PhpArray::new();
            put(&mut self_link, "href", bytes(&rest_url(ctx, &route)?));
            put(&mut self_link, "embeddable", Value::Bool(true));
            put(&mut links, "self", Value::Array(self_link));
        }
        let tax = term_prop_bytes(&term, "taxonomy");
        let about_href = rest_url(
            ctx,
            format!("wp/v2/taxonomies/{}", String::from_utf8_lossy(&tax)).as_bytes(),
        )?;
        let mut about = PhpArray::new();
        put(&mut about, "href", bytes(&about_href));
        put(&mut links, "about", Value::Array(about));
        Ok(links)
    }
}

// ============================================================================
// 5. WP_Sitemaps_Taxonomies
// ============================================================================

/// `wp-includes/sitemaps/providers/class-wp-sitemaps-taxonomies.php`.
#[derive(Clone, Debug)]
pub struct WpSitemapsTaxonomies {
    pub name: String,
    pub object_type: String,
}

impl Default for WpSitemapsTaxonomies {
    fn default() -> Self {
        Self::new()
    }
}

impl WpSitemapsTaxonomies {
    /// `WP_Sitemaps_Taxonomies::__construct()`.
    pub fn new() -> Self {
        Self {
            name: "taxonomies".to_owned(),
            object_type: "term".to_owned(),
        }
    }

    fn max_urls<C: RestContext>(&self, ctx: &mut C) -> i64 {
        let v = apply_filters(
            ctx,
            "wp_sitemaps_max_urls",
            Value::Int(2000),
            &[text(&self.object_type)],
        );
        v.to_int().max(1)
    }

    /// `WP_Sitemaps_Taxonomies::get_object_subtypes()`.
    pub fn get_object_subtypes<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
    ) -> PhpArray {
        let mut taxes = PhpArray::new();
        for tax in reg.iter() {
            if tax.public && is_taxonomy_viewable(reg, &bytes(&tax.name)) {
                let k = String::from_utf8_lossy(&tax.name).into_owned();
                put(&mut taxes, &k, tax.to_value());
            }
        }
        match apply_filters(ctx, "wp_sitemaps_taxonomies", Value::Array(taxes), &[]) {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        }
    }

    /// `WP_Sitemaps_Taxonomies::get_taxonomies_query_args( $taxonomy )`.
    pub fn get_taxonomies_query_args<C: RestContext>(
        &self,
        ctx: &mut C,
        taxonomy: &str,
    ) -> PhpArray {
        let max_urls = self.max_urls(ctx);
        let mut args = PhpArray::new();
        put(&mut args, "taxonomy", text(taxonomy));
        put(&mut args, "orderby", text("term_order"));
        put(&mut args, "number", Value::Int(max_urls));
        put(&mut args, "hide_empty", Value::Bool(true));
        put(&mut args, "hierarchical", Value::Bool(false));
        put(&mut args, "update_term_meta_cache", Value::Bool(false));

        match apply_filters(
            ctx,
            "wp_sitemaps_taxonomies_query_args",
            Value::Array(args),
            &[text(taxonomy)],
        ) {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        }
    }

    /// `WP_Sitemaps_Taxonomies::get_url_list( $page_num, $object_subtype = '' )`.
    pub fn get_url_list<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        page_num: i64,
        object_subtype: &str,
    ) -> Result<Value, RestError> {
        let supported = self.get_object_subtypes(ctx, reg);
        if supported.get_bytes(object_subtype.as_bytes()).is_none() {
            return Ok(Value::Array(PhpArray::new()));
        }

        let pre = apply_filters(
            ctx,
            "wp_sitemaps_taxonomies_pre_url_list",
            Value::Null,
            &[text(object_subtype), Value::Int(page_num)],
        );
        if !matches!(pre, Value::Null) {
            return Ok(pre);
        }

        let max_urls = self.max_urls(ctx);
        let offset = (page_num - 1) * max_urls;
        let mut args = self.get_taxonomies_query_args(ctx, object_subtype);
        put(&mut args, "fields", text("all"));
        put(&mut args, "offset", Value::Int(offset));

        let tq = TermQuery::with_query(ctx, reg, &Value::Array(args))?;
        let mut url_list = PhpArray::new();
        let mut idx = 0i64;
        if let Value::Array(terms) = &tq.terms {
            for (_, term) in terms.iter() {
                let link = tf::get_term_link(ctx, reg, term, object_subtype.as_bytes())?;
                if is_wp_error(&link) {
                    continue;
                }
                let mut entry = PhpArray::new();
                put(&mut entry, "loc", link);
                let tid = term_prop_int(term, "term_id");
                let filtered = apply_filters(
                    ctx,
                    "wp_sitemaps_taxonomies_entry",
                    Value::Array(entry),
                    &[Value::Int(tid), text(object_subtype), term.clone()],
                );
                url_list.insert(Key::Int(idx), filtered);
                idx += 1;
            }
        }
        Ok(Value::Array(url_list))
    }

    /// `WP_Sitemaps_Taxonomies::get_max_num_pages( $object_subtype = '' )`.
    pub fn get_max_num_pages<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        object_subtype: &str,
    ) -> Result<Value, RestError> {
        if object_subtype.is_empty() {
            return Ok(Value::Int(0));
        }
        let pre = apply_filters(
            ctx,
            "wp_sitemaps_taxonomies_pre_max_num_pages",
            Value::Null,
            &[text(object_subtype)],
        );
        if !matches!(pre, Value::Null) {
            return Ok(pre);
        }
        let query_args = self.get_taxonomies_query_args(ctx, object_subtype);
        let count_val = ta::wp_count_terms(
            ctx,
            reg,
            &Value::Array(query_args),
            &Value::Array(PhpArray::new()),
        )?;
        let term_count = if is_wp_error(&count_val) {
            0
        } else {
            count_val.to_int()
        };
        let max_urls = self.max_urls(ctx);
        let pages = if term_count <= 0 {
            0
        } else {
            (term_count + max_urls - 1) / max_urls
        };
        Ok(Value::Int(pages))
    }
}

// ============================================================================
// 6. WP_REST_Menus_Controller
// ============================================================================

/// `wp-includes/rest-api/endpoints/class-wp-rest-menus-controller.php`.
#[derive(Clone, Debug)]
pub struct WpRestMenusController {
    pub parent: WpRestTermsController,
    pub registered_locations: Vec<String>,
}

impl WpRestMenusController {
    /// `WP_REST_Menus_Controller::__construct( 'nav_menu' )`.
    pub fn new(reg: &TaxonomyRegistry, registered_locations: Vec<String>) -> Self {
        Self {
            parent: WpRestTermsController::new("nav_menu", reg),
            registered_locations,
        }
    }

    fn controller_obj() -> Value {
        Value::Object {
            class: "WP_REST_Menus_Controller".into(),
            properties: PhpArray::new(),
        }
    }

    /// `WP_REST_Menus_Controller::get_items_permissions_check( $request )`.
    pub fn get_items_permissions_check<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        request: &PhpArray,
    ) -> Result<Value, RestError> {
        if !self
            .parent
            .check_is_taxonomy_allowed(&self.parent.taxonomy, reg)
        {
            return Ok(Value::Bool(false));
        }
        if req_str(request, "context") == Some(b"edit") {
            let cap = reg
                .get(self.parent.taxonomy.as_bytes())
                .map(|t| taxonomy_cap_bytes(t, "edit_terms"))
                .unwrap_or_default();
            if cap.is_empty() || !can(ctx, &cap, &[])? {
                return Ok(wp_error(
                    "rest_forbidden_context",
                    "Sorry, you are not allowed to edit terms in this taxonomy.",
                    Some(error_status_data(auth_required_code(ctx))),
                ));
            }
        }
        self.check_has_read_only_access(ctx, request)
    }

    /// `WP_REST_Menus_Controller::get_item_permissions_check( $request )`.
    pub fn get_item_permissions_check<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        request: &PhpArray,
    ) -> Result<Value, RestError> {
        let has_perm = self.parent.get_item_permissions_check(ctx, reg, request)?;
        if has_perm != Value::Bool(true) {
            return Ok(has_perm);
        }
        self.check_has_read_only_access(ctx, request)
    }

    /// `WP_REST_Menus_Controller::get_term( $id )`.
    pub fn get_term<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        id: i64,
    ) -> Result<Value, RestError> {
        let term = self.parent.get_term(ctx, reg, id)?;
        if is_wp_error(&term) {
            return Ok(term);
        }
        let term_id = term_prop_int(&term, "term_id");
        let auto_add = self.get_menu_auto_add(ctx, term_id)?;
        let mut out = term;
        if let Value::Object {
            ref mut properties, ..
        } = out
        {
            put(properties, "auto_add", Value::Bool(auto_add));
        }
        Ok(out)
    }

    /// `WP_REST_Menus_Controller::check_has_read_only_access( $request )`.
    pub fn check_has_read_only_access<C: RestContext>(
        &self,
        ctx: &mut C,
        _request: &PhpArray,
    ) -> Result<Value, RestError> {
        let filtered = apply_filters(
            ctx,
            "rest_menu_read_access",
            Value::Bool(false),
            &[wp_rest_request_obj(), Self::controller_obj()],
        );
        if !is_empty_val(&filtered) {
            return Ok(Value::Bool(true));
        }
        if can(ctx, b"edit_theme_options", &[])?
            || can(ctx, b"edit_posts", &[])?
            || can(ctx, b"edit_pages", &[])?
        {
            return Ok(Value::Bool(true));
        }
        Ok(wp_error(
            "rest_cannot_view",
            "Sorry, you are not allowed to view menus.",
            Some(error_status_data(auth_required_code(ctx))),
        ))
    }

    /// `WP_REST_Menus_Controller::prepare_item_for_response( $term, $request )`.
    pub fn prepare_item_for_response<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        term: &Value,
        request: &PhpArray,
        method: &str,
    ) -> Result<Value, RestError> {
        let term_id = term_prop_int(term, "term_id");
        let schema = self.get_item_schema(reg);
        if method.eq_ignore_ascii_case("HEAD") {
            let resp_obj =
                wp_rest_response_obj(Value::Array(PhpArray::new()), PhpArray::new(), 200);
            let filtered = apply_filters(
                ctx,
                &format!("rest_prepare_{}", self.parent.taxonomy),
                resp_obj,
                &[term.clone(), wp_rest_request_obj()],
            );
            if is_wp_error(&filtered) {
                return Ok(filtered);
            }
            return Ok(Value::Array(make_rest_response(
                Value::Array(PhpArray::new()),
                200,
                PhpArray::new(),
                PhpArray::new(),
            )));
        }

        let mut data = PhpArray::new();
        put(&mut data, "id", Value::Int(term_id));
        put(
            &mut data,
            "description",
            bytes(&term_prop_bytes(term, "description")),
        );
        put(&mut data, "name", bytes(&term_prop_bytes(term, "name")));
        put(&mut data, "slug", bytes(&term_prop_bytes(term, "slug")));
        put(
            &mut data,
            "meta",
            Value::Array(self.parent.meta.get_value(term_id)),
        );
        let locs = self.get_menu_locations(ctx, term_id)?;
        let mut locs_arr = PhpArray::new();
        for (i, loc) in locs.iter().enumerate() {
            locs_arr.insert(Key::Int(i as i64), text(loc));
        }
        put(&mut data, "locations", Value::Array(locs_arr));
        put(
            &mut data,
            "auto_add",
            Value::Bool(self.get_menu_auto_add(ctx, term_id)?),
        );

        let context = req_str(request, "context")
            .filter(|s| !s.is_empty())
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .unwrap_or_else(|| "view".to_owned());
        let data = filter_response_by_context(data, &schema, &context);
        let links = self.prepare_links(ctx, reg, term)?;
        let resp_obj = wp_rest_response_obj(Value::Array(data.clone()), PhpArray::new(), 200);
        let filtered = apply_filters(
            ctx,
            &format!("rest_prepare_{}", self.parent.taxonomy),
            resp_obj,
            &[term.clone(), wp_rest_request_obj()],
        );
        if is_wp_error(&filtered) {
            return Ok(filtered);
        }
        Ok(Value::Array(make_rest_response(
            Value::Array(data),
            200,
            links,
            PhpArray::new(),
        )))
    }

    /// `WP_REST_Menus_Controller::prepare_links( $term )`.
    pub fn prepare_links<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        term: &Value,
    ) -> Result<PhpArray, RestError> {
        let mut links = self.parent.prepare_links(ctx, reg, term)?;
        let term_id = term_prop_int(term, "term_id");
        let locs = self.get_menu_locations(ctx, term_id)?;
        if !locs.is_empty() {
            let mut loc_links = PhpArray::new();
            for (i, loc) in locs.iter().enumerate() {
                let href = rest_url(ctx, format!("wp/v2/menu-locations/{loc}").as_bytes())?;
                let mut entry = PhpArray::new();
                put(&mut entry, "href", bytes(&href));
                put(&mut entry, "embeddable", Value::Bool(true));
                loc_links.insert(Key::Int(i as i64), Value::Array(entry));
            }
            put(
                &mut links,
                "https://api.w.org/menu-location",
                Value::Array(loc_links),
            );
        }
        Ok(links)
    }

    /// `WP_REST_Menus_Controller::prepare_item_for_database( $request )`.
    pub fn prepare_item_for_database<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        request: &PhpArray,
    ) -> Result<Value, RestError> {
        let mut prepared = self.parent.prepare_item_for_database(ctx, reg, request)?;
        let schema = self.get_item_schema(reg);
        let has_name_prop = schema
            .get_bytes(b"properties")
            .and_then(|v| match v {
                Value::Array(p) => p.get_bytes(b"name"),
                _ => None,
            })
            .is_some();
        if let Some(name_val) = req_get(request, "name")
            && has_name_prop
            && let Value::Object {
                ref mut properties, ..
            } = prepared
        {
            put(properties, "menu-name", name_val.clone());
        }
        Ok(prepared)
    }

    /// `WP_REST_Menus_Controller::create_item( $request )`.
    pub fn create_item<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        request: &PhpArray,
    ) -> Result<Value, RestError> {
        if req_get(request, "parent").is_some()
            && !is_taxonomy_hierarchical(reg, &text(&self.parent.taxonomy))
        {
            return Ok(wp_error(
                "rest_taxonomy_not_hierarchical",
                "Cannot set parent term, taxonomy is not hierarchical.",
                Some(error_status_data(400)),
            ));
        }

        let prepared = self.prepare_item_for_database(ctx, reg, request)?;
        let (menu_name, args_arr) = match &prepared {
            Value::Object { properties, .. } | Value::Array(properties) => (
                properties
                    .get_bytes(b"menu-name")
                    .or_else(|| properties.get_bytes(b"name"))
                    .cloned()
                    .unwrap_or_else(|| text("")),
                properties.clone(),
            ),
            _ => (text(""), PhpArray::new()),
        };

        // Check duplicate menu name like wp_update_nav_menu_object( 0, ... )
        let existing = tf::get_term_by(
            ctx,
            reg,
            b"name",
            &menu_name,
            self.parent.taxonomy.as_bytes(),
            Output::Object,
            b"raw",
        )?;
        if matches!(existing, Value::Object { ref class, .. } if class == "WP_Term") {
            let existing_id = term_prop_int(&existing, "term_id");
            let name_str = String::from_utf8_lossy(&menu_name.to_string_bytes()).into_owned();
            let mut data = PhpArray::new();
            put(&mut data, "status", Value::Int(400));
            put(&mut data, "term_id", Value::Int(existing_id));
            return Ok(wp_error(
                "menu_exists",
                &format!(
                    "The menu name {name_str} conflicts with another menu name. Please try another."
                ),
                Some(Value::Array(data)),
            ));
        }

        let inserted = tw::wp_insert_term(
            ctx,
            reg,
            &menu_name,
            self.parent.taxonomy.as_bytes(),
            &Value::Array(args_arr),
        )?;
        if is_wp_error(&inserted) {
            return Ok(inserted);
        }
        let term_id = match &inserted {
            Value::Array(a) => a.get_bytes(b"term_id").map_or(0, Value::to_int),
            _ => 0,
        };
        let term = self.get_term(ctx, reg, term_id)?;

        do_action(
            ctx,
            &format!("rest_insert_{}", self.parent.taxonomy),
            &[term.clone(), wp_rest_request_obj(), Value::Bool(true)],
        );

        let loc_res = self.handle_locations(ctx, term_id, request)?;
        if is_wp_error(&loc_res) {
            return Ok(loc_res);
        }
        let _ = self.handle_auto_add(ctx, term_id, request)?;

        let mut view_req = request.clone();
        put(&mut view_req, "context", text("view"));

        do_action(
            ctx,
            &format!("rest_after_insert_{}", self.parent.taxonomy),
            &[term.clone(), wp_rest_request_obj(), Value::Bool(true)],
        );

        let mut response = self.prepare_item_for_response(ctx, reg, &term, &view_req, "POST")?;
        let location = rest_url(
            ctx,
            format!(
                "{}/{}/{}",
                self.parent.namespace, self.parent.rest_base, term_id
            )
            .as_bytes(),
        )?;
        if let Value::Array(ref mut r) = response {
            put(r, "status", Value::Int(201));
            if let Some(Value::Array(hdrs)) = r.get_mut(&key("headers")) {
                put(hdrs, "Location", bytes(&location));
            }
        }
        Ok(response)
    }

    /// `WP_REST_Menus_Controller::update_item( $request )`.
    pub fn update_item<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        request: &PhpArray,
    ) -> Result<Value, RestError> {
        let id = req_get(request, "id").map_or(0, Value::to_int);
        let term = self.get_term(ctx, reg, id)?;
        if is_wp_error(&term) {
            return Ok(term);
        }
        if req_get(request, "parent").is_some()
            && !is_taxonomy_hierarchical(reg, &text(&self.parent.taxonomy))
        {
            return Ok(wp_error(
                "rest_taxonomy_not_hierarchical",
                "Cannot set parent term, taxonomy is not hierarchical.",
                Some(error_status_data(400)),
            ));
        }

        let term_id = term_prop_int(&term, "term_id");
        let prepared = self.prepare_item_for_database(ctx, reg, request)?;
        let mut args_arr = match &prepared {
            Value::Object { properties, .. } | Value::Array(properties) => properties.clone(),
            _ => PhpArray::new(),
        };
        if !args_arr.is_empty() {
            if args_arr.get_bytes(b"name").is_none() {
                let fallback_name = args_arr
                    .get_bytes(b"menu-name")
                    .cloned()
                    .unwrap_or_else(|| bytes(&term_prop_bytes(&term, "name")));
                put(&mut args_arr, "name", fallback_name);
            }
            let upd = tw::wp_update_term(
                ctx,
                reg,
                term_id,
                self.parent.taxonomy.as_bytes(),
                &Value::Array(args_arr),
            )?;
            if is_wp_error(&upd) {
                return Ok(upd);
            }
        }

        let term = tf::get_term(
            ctx,
            reg,
            &Value::Int(term_id),
            self.parent.taxonomy.as_bytes(),
            Output::Object,
            b"raw",
        )?;

        do_action(
            ctx,
            &format!("rest_insert_{}", self.parent.taxonomy),
            &[term.clone(), wp_rest_request_obj(), Value::Bool(false)],
        );

        let loc_res = self.handle_locations(ctx, term_id, request)?;
        if is_wp_error(&loc_res) {
            return Ok(loc_res);
        }
        let _ = self.handle_auto_add(ctx, term_id, request)?;

        let mut view_req = request.clone();
        put(&mut view_req, "context", text("view"));

        do_action(
            ctx,
            &format!("rest_after_insert_{}", self.parent.taxonomy),
            &[term.clone(), wp_rest_request_obj(), Value::Bool(false)],
        );

        self.prepare_item_for_response(ctx, reg, &term, &view_req, "POST")
    }

    /// `WP_REST_Menus_Controller::delete_item( $request )`.
    pub fn delete_item<C: RestContext>(
        &self,
        ctx: &mut C,
        reg: &TaxonomyRegistry,
        request: &PhpArray,
    ) -> Result<Value, RestError> {
        let id = req_get(request, "id").map_or(0, Value::to_int);
        let term = self.get_term(ctx, reg, id)?;
        if is_wp_error(&term) {
            return Ok(term);
        }
        let force = req_get(request, "force").is_some_and(|v| !is_empty_val(v));
        if !force {
            return Ok(wp_error(
                "rest_trash_not_supported",
                "Menus do not support trashing. Set 'force=true' to delete.",
                Some(error_status_data(501)),
            ));
        }

        let mut view_req = request.clone();
        put(&mut view_req, "context", text("view"));
        let previous = self.prepare_item_for_response(ctx, reg, &term, &view_req, "DELETE")?;
        let prev_data = match &previous {
            Value::Array(a) => a
                .get_bytes(b"data")
                .cloned()
                .unwrap_or(Value::Array(PhpArray::new())),
            _ => Value::Array(PhpArray::new()),
        };

        let term_id = term_prop_int(&term, "term_id");
        let del = tw::wp_delete_term(
            ctx,
            reg,
            term_id,
            self.parent.taxonomy.as_bytes(),
            &Value::Array(PhpArray::new()),
        )?;
        if is_empty_val(&del) || is_wp_error(&del) {
            return Ok(wp_error(
                "rest_cannot_delete",
                "The menu cannot be deleted.",
                Some(error_status_data(500)),
            ));
        }

        let mut data = PhpArray::new();
        put(&mut data, "deleted", Value::Bool(true));
        put(&mut data, "previous", prev_data);
        let resp_obj = wp_rest_response_obj(Value::Array(data.clone()), PhpArray::new(), 200);
        do_action(
            ctx,
            &format!("rest_delete_{}", self.parent.taxonomy),
            &[term, resp_obj, wp_rest_request_obj()],
        );
        Ok(Value::Array(make_rest_response(
            Value::Array(data),
            200,
            PhpArray::new(),
            PhpArray::new(),
        )))
    }

    /// `WP_REST_Menus_Controller::get_menu_auto_add( $menu_id )`.
    pub fn get_menu_auto_add<C: RestContext>(
        &self,
        ctx: &mut C,
        menu_id: i64,
    ) -> Result<bool, RestError> {
        let opt = wprs_options::get(ctx, "nav_menu_options", None)?;
        let Value::Array(arr) = opt else {
            return Ok(false);
        };
        let Some(Value::Array(auto_add)) = arr.get_bytes(b"auto_add") else {
            return Ok(false);
        };
        Ok(auto_add.iter().any(|(_, v)| *v == Value::Int(menu_id)))
    }

    /// `WP_REST_Menus_Controller::handle_auto_add( $menu_id, $request )`.
    pub fn handle_auto_add<C: RestContext>(
        &self,
        ctx: &mut C,
        menu_id: i64,
        request: &PhpArray,
    ) -> Result<bool, RestError> {
        let Some(val) = req_get(request, "auto_add") else {
            return Ok(true);
        };
        let auto_add = !is_empty_val(val);
        let mut opt = match wprs_options::get(ctx, "nav_menu_options", None)? {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        };
        let mut ids: Vec<Value> = match opt.get_bytes(b"auto_add") {
            Some(Value::Array(a)) => a.iter().map(|(_, v)| v.clone()).collect(),
            _ => Vec::new(),
        };
        let pos = ids.iter().position(|v| *v == Value::Int(menu_id));
        if auto_add && pos.is_none() {
            ids.push(Value::Int(menu_id));
        } else if !auto_add && let Some(i) = pos {
            ids.remove(i);
        }
        let mut new_ids = PhpArray::new();
        for (i, v) in ids.into_iter().enumerate() {
            new_ids.insert(Key::Int(i as i64), v);
        }
        put(&mut opt, "auto_add", Value::Array(new_ids));
        let updated =
            wprs_options::update(ctx, "nav_menu_options", Value::Array(opt), &Value::Null)?;
        do_action(
            ctx,
            "wp_update_nav_menu",
            &[Value::Int(menu_id), Value::Array(PhpArray::new())],
        );
        Ok(updated)
    }

    /// `WP_REST_Menus_Controller::get_menu_locations( $menu_id )`.
    pub fn get_menu_locations<C: RestContext>(
        &self,
        ctx: &mut C,
        menu_id: i64,
    ) -> Result<Vec<String>, RestError> {
        let stylesheet = wprs_options::get(ctx, "stylesheet", None)?;
        let mods_key = format!(
            "theme_mods_{}",
            String::from_utf8_lossy(&stylesheet.to_string_bytes())
        );
        let mods = wprs_options::get(ctx, &mods_key, None)?;
        let Value::Array(mods_arr) = mods else {
            return Ok(Vec::new());
        };
        let Some(Value::Array(locs)) = mods_arr.get_bytes(b"nav_menu_locations") else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for (k, v) in locs.iter() {
            if *v == Value::Int(menu_id) {
                let loc = match k {
                    Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                    Key::Int(n) => n.to_string(),
                };
                out.push(loc);
            }
        }
        Ok(out)
    }

    /// `WP_REST_Menus_Controller::handle_locations( $menu_id, $request )`.
    pub fn handle_locations<C: RestContext>(
        &self,
        ctx: &mut C,
        menu_id: i64,
        request: &PhpArray,
    ) -> Result<Value, RestError> {
        let Some(locs_val) = req_get(request, "locations") else {
            return Ok(Value::Bool(true));
        };
        let Value::Array(locs_arr) = locs_val else {
            return Ok(Value::Bool(true));
        };
        let mut new_locs = Vec::new();
        for (_, v) in locs_arr.iter() {
            let loc = String::from_utf8_lossy(&v.to_string_bytes()).into_owned();
            if !self.registered_locations.iter().any(|r| r == &loc) {
                let mut err_data = PhpArray::new();
                put(&mut err_data, "status", Value::Int(400));
                put(&mut err_data, "location", text(&loc));
                return Ok(wp_error(
                    "rest_invalid_menu_location",
                    "Invalid menu location.",
                    Some(Value::Array(err_data)),
                ));
            }
            new_locs.push(loc);
        }

        let stylesheet = wprs_options::get(ctx, "stylesheet", None)?;
        let mods_key = format!(
            "theme_mods_{}",
            String::from_utf8_lossy(&stylesheet.to_string_bytes())
        );
        let mut mods_arr = match wprs_options::get(ctx, &mods_key, None)? {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        };
        let mut assigned = match mods_arr.get_bytes(b"nav_menu_locations") {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };
        let to_remove: Vec<Key> = assigned
            .iter()
            .filter(|(_, v)| **v == Value::Int(menu_id))
            .map(|(k, _)| k.clone())
            .collect();
        for k in to_remove {
            assigned.remove(&k);
        }
        for loc in new_locs {
            put(&mut assigned, &loc, Value::Int(menu_id));
        }
        put(&mut mods_arr, "nav_menu_locations", Value::Array(assigned));
        wprs_options::update(ctx, &mods_key, Value::Array(mods_arr), &Value::Null)?;
        Ok(Value::Bool(true))
    }

    /// `WP_REST_Menus_Controller::get_item_schema()`.
    pub fn get_item_schema(&self, reg: &TaxonomyRegistry) -> PhpArray {
        let mut schema = self.parent.get_item_schema(reg);
        if let Some(Value::Array(props)) = schema.get_mut(&key("properties")) {
            props.remove(&key("count"));
            props.remove(&key("link"));
            props.remove(&key("taxonomy"));

            let mut loc_items = PhpArray::new();
            put(&mut loc_items, "type", text("string"));
            let mut loc_prop = PhpArray::new();
            put(
                &mut loc_prop,
                "description",
                text("The locations assigned to the menu."),
            );
            put(&mut loc_prop, "type", text("array"));
            put(&mut loc_prop, "items", Value::Array(loc_items));
            put(&mut loc_prop, "context", list_str(&["view", "edit"]));
            put(props, "locations", Value::Array(loc_prop));

            let mut auto_add_prop = PhpArray::new();
            put(
                &mut auto_add_prop,
                "description",
                text("Whether to automatically add top level pages to this menu."),
            );
            put(&mut auto_add_prop, "context", list_str(&["view", "edit"]));
            put(&mut auto_add_prop, "type", text("boolean"));
            put(props, "auto_add", Value::Array(auto_add_prop));
        }
        schema
    }
}
