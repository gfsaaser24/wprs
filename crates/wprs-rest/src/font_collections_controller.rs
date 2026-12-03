//! Port of `WP_REST_Font_Collections_Controller` from pinned
//! `wp-includes/rest-api/endpoints/class-wp-rest-font-collections-controller.php`.

use crate::controller::WpRestController;
use crate::request::WpRestRequest;
use crate::response::WpRestResponse;
use crate::rest_misc::rest_is_field_included;
use crate::search_controller::RestOutcome;
use crate::server_registry::{RestServerRegistry, register_rest_route};
use crate::sidebars_controller::{pack_response, unpack_response};
use wprs_formatting::deep::urlencode_deep;
use wprs_formatting::escaping::EscapeContext;
use wprs_formatting::query_arg::add_query_arg;
use wprs_formatting::url::UrlContext;
use wprs_hooks::apply_filters;
use wprs_php::{Key, PhpArray, Value};

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn assoc(entries: Vec<(&str, Value)>) -> PhpArray {
    let mut arr = PhpArray::new();
    for (k, v) in entries {
        arr.insert(key(k), v);
    }
    arr
}

fn list_of_strs(items: &[&str]) -> Value {
    let mut arr = PhpArray::new();
    for (i, item) in items.iter().enumerate() {
        arr.insert(Key::Int(i as i64), text(item));
    }
    Value::Array(arr)
}

fn php_empty(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Bool(b) => !*b,
        Value::Int(n) => *n == 0,
        Value::Float(f) => *f == 0.0,
        Value::String(s) => s.is_empty() || s == b"0",
        Value::Array(a) => a.iter().next().is_none(),
        Value::Object { .. } => false,
    }
}

fn wp_error_object(code: &str, message: &str, status: i64) -> Value {
    let data = assoc(vec![("status", Value::Int(status))]);
    let props = assoc(vec![
        ("code", text(code)),
        ("message", text(message)),
        ("data", Value::Array(data)),
    ]);
    Value::Object {
        class: "WP_Error".into(),
        properties: props,
    }
}

fn wp_error_add_status(mut err: Value, status: i64) -> Value {
    if let Value::Object {
        ref class,
        ref mut properties,
    } = err
        && class == "WP_Error"
    {
        properties.insert(
            key("data"),
            Value::Array(assoc(vec![("status", Value::Int(status))])),
        );
    }
    err
}

fn instance_callable(class: &str, method: &str) -> Value {
    let mut arr = PhpArray::new();
    arr.insert(
        Key::Int(0),
        Value::Object {
            class: class.into(),
            properties: PhpArray::new(),
        },
    );
    arr.insert(Key::Int(1), text(method));
    Value::Array(arr)
}

fn request_placeholder() -> Value {
    Value::Object {
        class: "WP_REST_Request".into(),
        properties: PhpArray::new(),
    }
}

fn array_to_query_pairs(arr: &PhpArray) -> Vec<(Vec<u8>, Value)> {
    arr.iter()
        .map(|(k, v)| {
            let kb = match k {
                Key::Int(n) => n.to_string().into_bytes(),
                Key::String(s) => s.clone(),
            };
            (kb, v.clone())
        })
        .collect()
}

/// Representation of a `WP_Font_Collection` consumed by [`WpRestFontCollectionsController`].
#[derive(Clone, Debug)]
pub struct RestFontCollection {
    pub slug: String,
    /// `Ok(data)` where `data` has `name`, `description`, `font_families`, `categories`;
    /// or `Err(wp_error)` when `WP_Font_Collection::get_data()` returns a `WP_Error`.
    pub data: Result<PhpArray, Value>,
}

impl RestFontCollection {
    fn as_hook_value(&self) -> Value {
        Value::Object {
            class: "WP_Font_Collection".into(),
            properties: assoc(vec![("slug", text(&self.slug))]),
        }
    }
}

/// Host context required by [`WpRestFontCollectionsController`].
pub trait RestFontCollectionsContext: EscapeContext + UrlContext {
    fn additional_fields(&self) -> &PhpArray;
    fn invoke_additional_field_get(
        &mut self,
        callback: &Value,
        object: &PhpArray,
        field_name: &[u8],
        request: &WpRestRequest,
        object_type: &Value,
    ) -> Value;
    fn rest_api_init_done(&self) -> bool {
        true
    }

    fn is_user_logged_in(&self) -> bool;
    fn current_user_can(&self, cap: &str) -> bool;
    fn rest_url(&mut self, path: &str) -> String;

    /// `WP_Font_Library::get_instance()->get_font_collections()`.
    fn get_font_collections(&self) -> Vec<RestFontCollection>;

    /// `WP_Font_Library::get_instance()->get_font_collection( $slug )`.
    fn get_font_collection(&self, slug: &str) -> Option<RestFontCollection>;
}

/// Port of `WP_REST_Font_Collections_Controller`.
#[derive(Clone, Debug)]
pub struct WpRestFontCollectionsController {
    pub base: WpRestController,
    schema_cached: bool,
}

impl Default for WpRestFontCollectionsController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestFontCollectionsController {
    /// `WP_REST_Font_Collections_Controller::__construct()`.
    pub fn new() -> Self {
        let mut base = WpRestController::new();
        base.rest_base = text("font-collections");
        base.namespace = text("wp/v2");
        base.base_schema = Self::build_base_schema();
        Self {
            base,
            schema_cached: false,
        }
    }

    fn auth_required_code<C: RestFontCollectionsContext>(ctx: &C) -> i64 {
        if ctx.is_user_logged_in() { 403 } else { 401 }
    }

    fn build_base_schema() -> PhpArray {
        let properties = assoc(vec![
            (
                "slug",
                Value::Array(assoc(vec![
                    (
                        "description",
                        text("Unique identifier for the font collection."),
                    ),
                    ("type", text("string")),
                    ("context", list_of_strs(&["view", "edit", "embed"])),
                    ("readonly", Value::Bool(true)),
                ])),
            ),
            (
                "name",
                Value::Array(assoc(vec![
                    ("description", text("The name for the font collection.")),
                    ("type", text("string")),
                    ("context", list_of_strs(&["view", "edit", "embed"])),
                ])),
            ),
            (
                "description",
                Value::Array(assoc(vec![
                    (
                        "description",
                        text("The description for the font collection."),
                    ),
                    ("type", text("string")),
                    ("context", list_of_strs(&["view", "edit", "embed"])),
                ])),
            ),
            (
                "font_families",
                Value::Array(assoc(vec![
                    (
                        "description",
                        text("The font families for the font collection."),
                    ),
                    ("type", text("array")),
                    ("context", list_of_strs(&["view", "edit", "embed"])),
                ])),
            ),
            (
                "categories",
                Value::Array(assoc(vec![
                    (
                        "description",
                        text("The categories for the font collection."),
                    ),
                    ("type", text("array")),
                    ("context", list_of_strs(&["view", "edit", "embed"])),
                ])),
            ),
        ]);

        assoc(vec![
            ("$schema", text("http://json-schema.org/draft-04/schema#")),
            ("title", text("font-collection")),
            ("type", text("object")),
            ("properties", Value::Array(properties)),
        ])
    }

    /// `WP_REST_Font_Collections_Controller::register_routes()`.
    pub fn register_routes<C: RestFontCollectionsContext>(
        &mut self,
        ctx: &mut C,
        server: &mut RestServerRegistry,
    ) {
        let init_done = ctx.rest_api_init_done();
        let rest_base =
            String::from_utf8_lossy(&self.base.rest_base.to_string_bytes()).into_owned();

        let col_ep = assoc(vec![
            ("methods", text("GET")),
            (
                "callback",
                instance_callable("WP_REST_Font_Collections_Controller", "get_items"),
            ),
            (
                "permission_callback",
                instance_callable(
                    "WP_REST_Font_Collections_Controller",
                    "get_items_permissions_check",
                ),
            ),
            ("args", Value::Array(self.get_collection_params(ctx))),
        ]);
        let mut col_route_args = PhpArray::new();
        col_route_args.insert(Key::Int(0), Value::Array(col_ep));
        col_route_args.insert(
            key("schema"),
            instance_callable(
                "WP_REST_Font_Collections_Controller",
                "get_public_item_schema",
            ),
        );
        register_rest_route(
            ctx,
            server,
            &self.base.namespace,
            &text(&format!("/{rest_base}")),
            &Value::Array(col_route_args),
            false,
            init_done,
        );

        let additional = ctx.additional_fields().clone();
        let context_param = self
            .base
            .get_context_param(&assoc(vec![("default", text("view"))]), &additional);
        let item_ep = assoc(vec![
            ("methods", text("GET")),
            (
                "callback",
                instance_callable("WP_REST_Font_Collections_Controller", "get_item"),
            ),
            (
                "permission_callback",
                instance_callable(
                    "WP_REST_Font_Collections_Controller",
                    "get_items_permissions_check",
                ),
            ),
            (
                "args",
                Value::Array(assoc(vec![("context", Value::Array(context_param))])),
            ),
        ]);
        let mut item_route_args = PhpArray::new();
        item_route_args.insert(Key::Int(0), Value::Array(item_ep));
        item_route_args.insert(
            key("schema"),
            instance_callable(
                "WP_REST_Font_Collections_Controller",
                "get_public_item_schema",
            ),
        );
        register_rest_route(
            ctx,
            server,
            &self.base.namespace,
            &text(&format!("/{rest_base}/(?P<slug>[\\/\\w-]+)")),
            &Value::Array(item_route_args),
            false,
            init_done,
        );
    }

    /// `WP_REST_Font_Collections_Controller::get_items( $request )`.
    pub fn get_items<C: RestFontCollectionsContext>(
        &mut self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> RestOutcome {
        let collections_all = ctx.get_font_collections();

        let page_val = request.get_param(ctx, &text("page"));
        let page = if matches!(page_val, Value::Null) {
            1
        } else {
            page_val.to_int()
        };
        let per_page_val = request.get_param(ctx, &text("per_page"));
        let per_page = if matches!(per_page_val, Value::Null) {
            10
        } else {
            per_page_val.to_int()
        };
        let total_items = collections_all.len() as i64;
        let max_pages = if per_page > 0 {
            ((total_items as f64) / (per_page as f64)).ceil() as i64
        } else {
            0
        };

        if page > max_pages && total_items > 0 {
            return RestOutcome::Error(wp_error_object(
                "rest_post_invalid_page_number",
                "The page number requested is larger than the number of pages available.",
                400,
            ));
        }

        let offset = ((page - 1) * per_page).max(0) as usize;
        let take_n = per_page.max(0) as usize;
        let collections_page = if offset < collections_all.len() {
            let end = (offset + take_n).min(collections_all.len());
            &collections_all[offset..end]
        } else {
            &[]
        };

        let is_head_request = request.is_method(b"HEAD");

        let mut items = PhpArray::new();
        let mut idx = 0i64;
        for collection in collections_page {
            let prepared = self.prepare_item_for_response(ctx, collection, request);
            let RestOutcome::Response(item_resp) = prepared else {
                // Skip invalid collections and continue loading valid ones.
                continue;
            };
            if is_head_request {
                continue;
            }
            let col_item = self.base.prepare_response_for_collection(ctx, &item_resp);
            items.insert(Key::Int(idx), Value::Array(col_item));
            idx += 1;
        }

        let mut response = if is_head_request {
            WpRestResponse::new(
                Value::Array(PhpArray::new()),
                &Value::Int(200),
                Value::Array(PhpArray::new()),
            )
        } else {
            WpRestResponse::new(
                Value::Array(items),
                &Value::Int(200),
                Value::Array(PhpArray::new()),
            )
        };

        response.header(&text("X-WP-Total"), &Value::Int(total_items), true);
        response.header(&text("X-WP-TotalPages"), &Value::Int(max_pages), true);

        let ns_str = String::from_utf8_lossy(&self.base.namespace.to_string_bytes()).into_owned();
        let base_str = String::from_utf8_lossy(&self.base.rest_base.to_string_bytes()).into_owned();
        let collection_url = ctx.rest_url(&format!("{ns_str}/{base_str}"));
        let encoded_qp = urlencode_deep(request.get_query_params().clone());
        let qp_pairs = match encoded_qp {
            Value::Array(a) => array_to_query_pairs(&a),
            _ => Vec::new(),
        };
        let base_url = add_query_arg(ctx, &qp_pairs, collection_url.as_bytes())
            .unwrap_or_else(|_| collection_url.into_bytes());

        if page > 1 {
            let mut prev_page = page - 1;
            if prev_page > max_pages {
                prev_page = max_pages;
            }
            let prev_link =
                add_query_arg(ctx, &[(b"page".to_vec(), Value::Int(prev_page))], &base_url)
                    .unwrap_or_else(|_| base_url.clone());
            response.link_header(b"prev", &prev_link, &PhpArray::new());
        }
        if max_pages > page {
            let next_page = page + 1;
            let next_link =
                add_query_arg(ctx, &[(b"page".to_vec(), Value::Int(next_page))], &base_url)
                    .unwrap_or_else(|_| base_url.clone());
            response.link_header(b"next", &next_link, &PhpArray::new());
        }

        RestOutcome::Response(response)
    }

    /// `WP_REST_Font_Collections_Controller::get_item( $request )`.
    pub fn get_item<C: RestFontCollectionsContext>(
        &mut self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> RestOutcome {
        let slug_val = request.get_param(ctx, &text("slug"));
        let slug = if matches!(slug_val, Value::Null) {
            String::new()
        } else {
            String::from_utf8_lossy(&slug_val.to_string_bytes()).into_owned()
        };
        let Some(collection) = ctx.get_font_collection(&slug) else {
            return RestOutcome::Error(wp_error_object(
                "rest_font_collection_not_found",
                "Font collection not found.",
                404,
            ));
        };

        self.prepare_item_for_response(ctx, &collection, request)
    }

    /// `WP_REST_Font_Collections_Controller::prepare_item_for_response( $item, $request )`.
    pub fn prepare_item_for_response<C: RestFontCollectionsContext>(
        &mut self,
        ctx: &mut C,
        item: &RestFontCollection,
        request: &mut WpRestRequest,
    ) -> RestOutcome {
        let additional = ctx.additional_fields().clone();
        let fields_arr = self.base.get_fields_for_response(ctx, request, &additional);
        let fields: Vec<Vec<u8>> = fields_arr
            .iter()
            .map(|(_, v)| v.to_string_bytes())
            .collect();
        let mut data = PhpArray::new();

        if rest_is_field_included(b"slug", &fields) {
            data.insert(key("slug"), text(&item.slug));
        }

        let data_fields: [&[u8]; 4] = [b"name", b"description", b"font_families", b"categories"];
        let needs_data = fields.iter().any(|f| data_fields.contains(&f.as_slice()));
        if needs_data {
            let collection_data = match &item.data {
                Ok(d) => d,
                Err(err) => {
                    return RestOutcome::Error(wp_error_add_status(err.clone(), 500));
                }
            };

            if request.is_method(b"HEAD") {
                let empty_resp = WpRestResponse::new(
                    Value::Array(PhpArray::new()),
                    &Value::Int(200),
                    Value::Array(PhpArray::new()),
                );
                let filtered = apply_filters(
                    ctx,
                    "rest_prepare_font_collection",
                    pack_response(&empty_resp),
                    &[item.as_hook_value(), request_placeholder()],
                );
                return RestOutcome::Response(unpack_response(filtered, empty_resp));
            }

            for field in data_fields {
                if rest_is_field_included(field, &fields) {
                    let fk = Key::from_bytes(field.to_vec());
                    let fv = collection_data.get(&fk).cloned().unwrap_or(Value::Null);
                    data.insert(fk, fv);
                }
            }
        }

        if request.is_method(b"HEAD") {
            let empty_resp = WpRestResponse::new(
                Value::Array(PhpArray::new()),
                &Value::Int(200),
                Value::Array(PhpArray::new()),
            );
            let filtered = apply_filters(
                ctx,
                "rest_prepare_font_collection",
                pack_response(&empty_resp),
                &[item.as_hook_value(), request_placeholder()],
            );
            return RestOutcome::Response(unpack_response(filtered, empty_resp));
        }

        let mut response = WpRestResponse::new(
            Value::Array(data),
            &Value::Int(200),
            Value::Array(PhpArray::new()),
        );

        if rest_is_field_included(b"_links", &fields) {
            let links = self.prepare_links(ctx, item);
            response.add_links(&links);
        }

        let ctx_val = request.get_param(ctx, &text("context"));
        let context = if !php_empty(&ctx_val) {
            ctx_val.to_string_bytes()
        } else {
            b"view".to_vec()
        };

        let mut resp_data = match response.get_data() {
            Value::Array(a) => a.clone(),
            _ => PhpArray::new(),
        };
        let additional_fields = self.base.get_additional_fields(None, &additional);
        let object_type = self.base.get_object_type(&additional);
        for (field_name, field_options) in additional_fields.iter() {
            let Value::Array(opts) = field_options else {
                continue;
            };
            let Some(get_cb) = opts.get_bytes(b"get_callback").filter(|v| !php_empty(v)) else {
                continue;
            };
            let field_bytes = match field_name {
                Key::Int(n) => n.to_string().into_bytes(),
                Key::String(s) => s.clone(),
            };
            if !rest_is_field_included(&field_bytes, &fields) {
                continue;
            }
            let val = ctx.invoke_additional_field_get(
                get_cb,
                &resp_data,
                &field_bytes,
                request,
                &object_type,
            );
            resp_data.insert(field_name.clone(), val);
        }
        let filtered_data = self.base.filter_response_by_context(
            ctx,
            &Value::Array(resp_data),
            &context,
            &additional,
        );
        response.set_data(filtered_data);

        let filtered = apply_filters(
            ctx,
            "rest_prepare_font_collection",
            pack_response(&response),
            &[item.as_hook_value(), request_placeholder()],
        );
        RestOutcome::Response(unpack_response(filtered, response))
    }

    /// `WP_REST_Font_Collections_Controller::get_item_schema()`.
    pub fn get_item_schema<C: RestFontCollectionsContext>(&mut self, ctx: &C) -> PhpArray {
        if !self.schema_cached {
            self.base.base_schema = Self::build_base_schema();
            self.schema_cached = true;
        }
        self.base.get_item_schema(ctx.additional_fields())
    }

    /// `WP_REST_Font_Collections_Controller::get_public_item_schema()`.
    pub fn get_public_item_schema<C: RestFontCollectionsContext>(&mut self, ctx: &C) -> PhpArray {
        let _ = self.get_item_schema(ctx);
        self.base.get_public_item_schema(ctx.additional_fields())
    }

    /// `WP_REST_Font_Collections_Controller::prepare_links( $collection )`.
    pub fn prepare_links<C: RestFontCollectionsContext>(
        &self,
        ctx: &mut C,
        collection: &RestFontCollection,
    ) -> PhpArray {
        let ns_str = String::from_utf8_lossy(&self.base.namespace.to_string_bytes()).into_owned();
        let base_str = String::from_utf8_lossy(&self.base.rest_base.to_string_bytes()).into_owned();
        let self_href = ctx.rest_url(&format!("{ns_str}/{base_str}/{}", collection.slug));
        let col_href = ctx.rest_url(&format!("{ns_str}/{base_str}"));

        assoc(vec![
            (
                "self",
                Value::Array(assoc(vec![("href", text(&self_href))])),
            ),
            (
                "collection",
                Value::Array(assoc(vec![("href", text(&col_href))])),
            ),
        ])
    }

    /// `WP_REST_Font_Collections_Controller::get_collection_params()`.
    pub fn get_collection_params<C: RestFontCollectionsContext>(&self, ctx: &mut C) -> PhpArray {
        let additional = ctx.additional_fields().clone();
        let mut query_params = self.base.get_collection_params(&additional);
        let context_param = self
            .base
            .get_context_param(&assoc(vec![("default", text("view"))]), &additional);
        query_params.insert(key("context"), Value::Array(context_param));
        query_params.remove(&key("search"));

        match apply_filters(
            ctx,
            "rest_font_collections_collection_params",
            Value::Array(query_params.clone()),
            &[],
        ) {
            Value::Array(a) => a,
            _ => query_params,
        }
    }

    /// `WP_REST_Font_Collections_Controller::get_items_permissions_check( $request )`.
    pub fn get_items_permissions_check<C: RestFontCollectionsContext>(
        &self,
        ctx: &C,
        _request: &WpRestRequest,
    ) -> Value {
        if ctx.current_user_can("edit_theme_options") {
            return Value::Bool(true);
        }

        wp_error_object(
            "rest_cannot_read",
            "Sorry, you are not allowed to access font collections.",
            Self::auth_required_code(ctx),
        )
    }
}
