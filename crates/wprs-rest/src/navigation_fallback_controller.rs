//! Port of `WP_REST_Navigation_Fallback_Controller` from pinned
//! `wp-includes/rest-api/endpoints/class-wp-rest-navigation-fallback-controller.php`.

use crate::controller::WpRestController;
use crate::request::WpRestRequest;
use crate::response::WpRestResponse;
use crate::rest_misc::rest_is_field_included;
use crate::search_controller::RestOutcome;
use crate::server_registry::{RestServerRegistry, register_rest_route};
use wprs_formatting::escaping::EscapeContext;
use wprs_formatting::url::UrlContext;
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

/// Host context required by [`WpRestNavigationFallbackController`].
pub trait RestNavigationFallbackContext: EscapeContext + UrlContext {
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

    /// Returns `(create_posts_cap, edit_posts_cap)` for `get_post_type_object( $post_type )`.
    fn post_type_nav_caps(&self, post_type: &str) -> (String, String);

    /// `WP_Navigation_Fallback::get_fallback()`: returns the fallback `wp_navigation` post ID, if any.
    fn get_fallback_navigation_post_id(&mut self) -> Option<i64>;

    /// `rest_get_route_for_post( $post_id )`.
    fn rest_route_for_post(&self, post_id: i64) -> String;

    /// `rest_url( $path )`.
    fn rest_url(&mut self, path: &str) -> String;
}

/// Port of `WP_REST_Navigation_Fallback_Controller`.
#[derive(Clone, Debug)]
pub struct WpRestNavigationFallbackController {
    pub base: WpRestController,
    pub post_type: String,
}

impl Default for WpRestNavigationFallbackController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestNavigationFallbackController {
    /// `WP_REST_Navigation_Fallback_Controller::__construct()`.
    pub fn new() -> Self {
        let mut base = WpRestController::new();
        base.namespace = text("wp-block-editor/v1");
        base.rest_base = text("navigation-fallback");
        base.base_schema = Self::build_base_schema();
        Self {
            base,
            post_type: "wp_navigation".to_string(),
        }
    }

    fn auth_required_code<C: RestNavigationFallbackContext>(ctx: &C) -> i64 {
        if ctx.is_user_logged_in() { 403 } else { 401 }
    }

    fn build_base_schema() -> PhpArray {
        let properties = assoc(vec![(
            "id",
            Value::Array(assoc(vec![
                (
                    "description",
                    text("The unique identifier for the Navigation Menu."),
                ),
                ("type", text("integer")),
                ("context", list_of_strs(&["view", "edit", "embed"])),
                ("readonly", Value::Bool(true)),
            ])),
        )]);

        assoc(vec![
            ("$schema", text("http://json-schema.org/draft-04/schema#")),
            ("title", text("navigation-fallback")),
            ("type", text("object")),
            ("properties", Value::Array(properties)),
        ])
    }

    /// `WP_REST_Navigation_Fallback_Controller::register_routes()`.
    pub fn register_routes<C: RestNavigationFallbackContext>(
        &mut self,
        ctx: &mut C,
        server: &mut RestServerRegistry,
    ) {
        let init_done = ctx.rest_api_init_done();
        let base_path =
            Value::String([b"/".as_slice(), &self.base.rest_base.to_string_bytes()].concat());

        let additional = ctx.additional_fields().clone();
        let _ = self.get_item_schema(ctx);
        let args = self
            .base
            .get_endpoint_args_for_item_schema(b"GET", &additional);

        let endpoint = assoc(vec![
            ("methods", text("GET")),
            (
                "callback",
                instance_callable("WP_REST_Navigation_Fallback_Controller", "get_item"),
            ),
            (
                "permission_callback",
                instance_callable(
                    "WP_REST_Navigation_Fallback_Controller",
                    "get_item_permissions_check",
                ),
            ),
            ("args", Value::Array(args)),
        ]);

        let mut route_args = PhpArray::new();
        route_args.insert(Key::Int(0), Value::Array(endpoint));
        // Note: pinned WP 7.1.4 uses `get_item_schema` (not `get_public_item_schema`) here.
        route_args.insert(
            key("schema"),
            instance_callable("WP_REST_Navigation_Fallback_Controller", "get_item_schema"),
        );

        register_rest_route(
            ctx,
            server,
            &self.base.namespace,
            &base_path,
            &Value::Array(route_args),
            false,
            init_done,
        );
    }

    /// `WP_REST_Navigation_Fallback_Controller::get_item_permissions_check( $request )`.
    pub fn get_item_permissions_check<C: RestNavigationFallbackContext>(
        &self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> Value {
        let (create_cap, edit_cap) = ctx.post_type_nav_caps(&self.post_type);

        if !ctx.current_user_can(&create_cap)
            || !ctx.current_user_can("edit_theme_options")
            || !ctx.current_user_can("edit_posts")
        {
            return wp_error_object(
                "rest_cannot_create",
                "Sorry, you are not allowed to create Navigation Menus as this user.",
                Self::auth_required_code(ctx),
            );
        }

        if request.get_param(ctx, &text("context")) == text("edit")
            && !ctx.current_user_can(&edit_cap)
        {
            return wp_error_object(
                "rest_forbidden_context",
                "Sorry, you are not allowed to edit Navigation Menus as this user.",
                Self::auth_required_code(ctx),
            );
        }

        Value::Bool(true)
    }

    /// `WP_REST_Navigation_Fallback_Controller::get_item( $request )`.
    pub fn get_item<C: RestNavigationFallbackContext>(
        &mut self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> RestOutcome {
        let Some(post_id) = ctx.get_fallback_navigation_post_id() else {
            return RestOutcome::Error(wp_error_object(
                "no_fallback_menu",
                "No fallback menu found.",
                404,
            ));
        };

        self.prepare_item_for_response(ctx, post_id, request)
    }

    /// `WP_REST_Navigation_Fallback_Controller::get_item_schema()`.
    pub fn get_item_schema<C: RestNavigationFallbackContext>(&mut self, ctx: &C) -> PhpArray {
        let additional = ctx.additional_fields();
        if let Some(cached) = self.base.schema.clone() {
            return self.base.add_additional_fields_schema(cached, additional);
        }
        let schema = Self::build_base_schema();
        self.base.base_schema = schema.clone();
        self.base.schema = Some(schema.clone());
        self.base.add_additional_fields_schema(schema, additional)
    }

    /// `WP_REST_Navigation_Fallback_Controller::prepare_item_for_response( $item, $request )`.
    pub fn prepare_item_for_response<C: RestNavigationFallbackContext>(
        &mut self,
        ctx: &mut C,
        post_id: i64,
        request: &mut WpRestRequest,
    ) -> RestOutcome {
        let _ = self.get_item_schema(ctx);
        let additional = ctx.additional_fields().clone();
        let fields_arr = self.base.get_fields_for_response(ctx, request, &additional);
        let fields: Vec<Vec<u8>> = fields_arr
            .iter()
            .map(|(_, v)| v.to_string_bytes())
            .collect();

        let mut data = PhpArray::new();
        if rest_is_field_included(b"id", &fields) {
            data.insert(key("id"), Value::Int(post_id));
        }

        let ctx_param = request.get_param(ctx, &text("context"));
        let context = if !php_empty(&ctx_param) {
            ctx_param.to_string_bytes()
        } else {
            b"view".to_vec()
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
            let val =
                ctx.invoke_additional_field_get(get_cb, &data, &field_bytes, request, &object_type);
            data.insert(field_name.clone(), val);
        }

        let filtered =
            self.base
                .filter_response_by_context(ctx, &Value::Array(data), &context, &additional);

        let mut response =
            WpRestResponse::new(filtered, &Value::Int(200), Value::Array(PhpArray::new()));

        if rest_is_field_included(b"_links", &fields)
            || rest_is_field_included(b"_embedded", &fields)
        {
            let links = self.prepare_links(ctx, post_id);
            response.add_links(&links);
        }

        RestOutcome::Response(response)
    }

    /// `WP_REST_Navigation_Fallback_Controller::prepare_links( $post )`.
    pub fn prepare_links<C: RestNavigationFallbackContext>(
        &self,
        ctx: &mut C,
        post_id: i64,
    ) -> PhpArray {
        let route = ctx.rest_route_for_post(post_id);
        let href = ctx.rest_url(&route);
        assoc(vec![(
            "self",
            Value::Array(assoc(vec![
                ("href", text(&href)),
                ("embeddable", Value::Bool(true)),
            ])),
        )])
    }
}
