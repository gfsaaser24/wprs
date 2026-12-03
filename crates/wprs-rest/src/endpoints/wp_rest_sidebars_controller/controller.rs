//! Port of `WP_REST_Sidebars_Controller` from pinned
//! `wp-includes/rest-api/endpoints/class-wp-rest-sidebars-controller.php`.

use crate::controller::WpRestController;
use crate::request::WpRestRequest;
use crate::response::WpRestResponse;
use crate::rest_misc::rest_is_field_included;
use crate::schema::rest_validate_value_from_schema;
use crate::search_controller::RestOutcome;
use crate::server_registry::{RestServerRegistry, register_rest_route};
use wprs_formatting::escaping::EscapeContext;
use wprs_formatting::kses::KsesContext;
use wprs_formatting::query_arg::add_query_arg;
use wprs_formatting::url::UrlContext;
use wprs_hooks::{apply_filters, do_action};
use wprs_model::widgets_api::{
    WidgetRegistry, wp_get_sidebar, wp_get_sidebars_widgets, wp_set_sidebars_widgets,
    wp_sidebar_description,
};
use wprs_php::{Key, PhpArray, Value};

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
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

fn is_wp_error(v: &Value) -> bool {
    matches!(v, Value::Object { class, .. } if class == "WP_Error")
}

fn wp_error_object(code: &str, message: &str, status: i64) -> Value {
    let mut data = PhpArray::new();
    data.insert(key("status"), Value::Int(status));
    let mut props = PhpArray::new();
    props.insert(key("code"), text(code));
    props.insert(key("message"), text(message));
    props.insert(key("data"), Value::Array(data));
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

fn array_key(value: &Value) -> Key {
    match value {
        Value::Int(n) => Key::Int(*n),
        Value::Bool(b) => Key::Int(i64::from(*b)),
        Value::Null => Key::from_bytes(Vec::new()),
        other => Key::from_bytes(other.to_string_bytes()),
    }
}

fn key_to_value(k: &Key) -> Value {
    match k {
        Key::Int(n) => Value::Int(*n),
        Key::String(s) => Value::String(s.clone()),
    }
}

fn in_array_strict(needle: &Value, haystack: &PhpArray) -> bool {
    haystack.iter().any(|(_, v)| v == needle)
}

fn request_placeholder() -> Value {
    Value::Object {
        class: "WP_REST_Request".into(),
        properties: PhpArray::new(),
    }
}

/// Pack a `WpRestResponse` into a `Value::Object` for hook callbacks (such as `rest_prepare_sidebar`).
pub fn pack_response(response: &WpRestResponse) -> Value {
    let mut props = PhpArray::new();
    props.insert(key("data"), response.get_data().clone());
    props.insert(key("status"), Value::Int(response.get_status()));
    props.insert(key("headers"), response.get_headers().clone());
    props.insert(key("links"), Value::Array(response.get_links().clone()));
    Value::Object {
        class: "WP_REST_Response".into(),
        properties: props,
    }
}

/// Unpack a `Value::Object` (class `WP_REST_Response`) back into a `WpRestResponse`.
pub fn unpack_response(value: Value, fallback: WpRestResponse) -> WpRestResponse {
    let Value::Object { class, properties } = value else {
        return fallback;
    };
    if class != "WP_REST_Response" {
        return fallback;
    }
    let data = properties
        .get_bytes(b"data")
        .cloned()
        .unwrap_or(Value::Null);
    let status = properties
        .get_bytes(b"status")
        .cloned()
        .unwrap_or(Value::Int(200));
    let headers = properties
        .get_bytes(b"headers")
        .cloned()
        .unwrap_or_else(|| Value::Array(PhpArray::new()));
    let mut resp = WpRestResponse::new(data, &status, headers);
    if let Some(Value::Array(links)) = properties.get_bytes(b"links") {
        // Restore raw link entries preserving rel groups.
        for (rel_k, group_v) in links.iter() {
            let rel = key_to_value(rel_k);
            if let Value::Array(group) = group_v {
                for (_, item) in group.iter() {
                    if let Value::Array(entry) = item {
                        let href = entry
                            .get_bytes(b"href")
                            .cloned()
                            .unwrap_or_else(|| text(""));
                        let attrs = entry
                            .get_bytes(b"attributes")
                            .cloned()
                            .unwrap_or_else(|| Value::Array(PhpArray::new()));
                        resp.add_link(&rel, &href, &attrs);
                    }
                }
            }
        }
    }
    resp
}

/// Environment hooks required by `WP_REST_Sidebars_Controller`.
pub trait RestSidebarsContext: EscapeContext + UrlContext + KsesContext {
    /// Widget and sidebar registries (`$wp_registered_sidebars`, `$wp_registered_widgets`, `sidebars_widgets`).
    fn widget_registry(&self) -> &WidgetRegistry;
    fn widget_registry_mut(&mut self) -> &mut WidgetRegistry;
    /// Core `retrieve_widgets()` call (maps sidebars_widgets / reconciles lost widgets).
    fn run_retrieve_widgets(&mut self);
    /// `current_user_can( $capability )`.
    fn current_user_can(&self, capability: &[u8]) -> bool;
    /// `is_user_logged_in()`.
    fn is_user_logged_in(&self) -> bool;
    /// `wp_is_block_theme()`.
    fn is_block_theme(&self) -> bool;
    /// `rest_url( $path )`.
    fn rest_url_for_sidebars(&mut self, path: &[u8]) -> Vec<u8>;
    /// `$wp_rest_additional_fields`.
    fn additional_fields(&self) -> &PhpArray;
    /// Invoke an additional field's `get_callback`.
    fn invoke_additional_field_get(
        &mut self,
        callback: &Value,
        object: &PhpArray,
        field_name: &[u8],
        request: &WpRestRequest,
        object_type: &Value,
    ) -> Value;
    /// `did_action( 'rest_api_init' ) > 0`.
    fn rest_api_init_done(&self) -> bool {
        true
    }
}

/// Port of `WP_REST_Sidebars_Controller`
/// (`wp-includes/rest-api/endpoints/class-wp-rest-sidebars-controller.php`).
#[derive(Clone, Debug)]
pub struct WpRestSidebarsController {
    pub base: WpRestController,
    widgets_retrieved: bool,
}

impl Default for WpRestSidebarsController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestSidebarsController {
    /// `WP_REST_Sidebars_Controller::__construct()`.
    pub fn new() -> Self {
        let mut base = WpRestController::new();
        base.namespace = text("wp/v2");
        base.rest_base = text("sidebars");
        base.base_schema = Self::build_base_schema();
        Self {
            base,
            widgets_retrieved: false,
        }
    }

    pub fn widgets_retrieved(&self) -> bool {
        self.widgets_retrieved
    }

    fn build_base_schema() -> PhpArray {
        let mut ctx_all = PhpArray::new();
        ctx_all.insert(Key::Int(0), text("embed"));
        ctx_all.insert(Key::Int(1), text("view"));
        ctx_all.insert(Key::Int(2), text("edit"));

        let mut props = PhpArray::new();

        let add_str_prop = |props: &mut PhpArray, name: &str, desc: &str, default: Option<&str>| {
            let mut p = PhpArray::new();
            p.insert(key("description"), text(desc));
            p.insert(key("type"), text("string"));
            if let Some(d) = default {
                p.insert(key("default"), text(d));
            }
            p.insert(key("context"), Value::Array(ctx_all.clone()));
            p.insert(key("readonly"), Value::Bool(true));
            props.insert(key(name), Value::Array(p));
        };

        add_str_prop(&mut props, "id", "ID of sidebar.", None);
        add_str_prop(
            &mut props,
            "name",
            "Unique name identifying the sidebar.",
            None,
        );
        add_str_prop(&mut props, "description", "Description of sidebar.", None);
        add_str_prop(
            &mut props,
            "class",
            "Extra CSS class to assign to the sidebar in the Widgets interface.",
            None,
        );
        add_str_prop(
            &mut props,
            "before_widget",
            "HTML content to prepend to each widget's HTML output when assigned to this sidebar. Default is an opening list item element.",
            Some(""),
        );
        add_str_prop(
            &mut props,
            "after_widget",
            "HTML content to append to each widget's HTML output when assigned to this sidebar. Default is a closing list item element.",
            Some(""),
        );
        add_str_prop(
            &mut props,
            "before_title",
            "HTML content to prepend to the sidebar title when displayed. Default is an opening h2 element.",
            Some(""),
        );
        add_str_prop(
            &mut props,
            "after_title",
            "HTML content to append to the sidebar title when displayed. Default is a closing h2 element.",
            Some(""),
        );

        let mut status_enum = PhpArray::new();
        status_enum.insert(Key::Int(0), text("active"));
        status_enum.insert(Key::Int(1), text("inactive"));
        let mut p_status = PhpArray::new();
        p_status.insert(key("description"), text("Status of sidebar."));
        p_status.insert(key("type"), text("string"));
        p_status.insert(key("enum"), Value::Array(status_enum));
        p_status.insert(key("context"), Value::Array(ctx_all.clone()));
        p_status.insert(key("readonly"), Value::Bool(true));
        props.insert(key("status"), Value::Array(p_status));

        let mut widget_item_types = PhpArray::new();
        widget_item_types.insert(Key::Int(0), text("object"));
        widget_item_types.insert(Key::Int(1), text("string"));
        let mut widget_items = PhpArray::new();
        widget_items.insert(key("type"), Value::Array(widget_item_types));

        let mut p_widgets = PhpArray::new();
        p_widgets.insert(key("description"), text("Nested widgets."));
        p_widgets.insert(key("type"), text("array"));
        p_widgets.insert(key("items"), Value::Array(widget_items));
        p_widgets.insert(key("default"), Value::Array(PhpArray::new()));
        p_widgets.insert(key("context"), Value::Array(ctx_all));
        props.insert(key("widgets"), Value::Array(p_widgets));

        let mut schema = PhpArray::new();
        schema.insert(
            key("$schema"),
            text("http://json-schema.org/draft-04/schema#"),
        );
        schema.insert(key("title"), text("sidebar"));
        schema.insert(key("type"), text("object"));
        schema.insert(key("properties"), Value::Array(props));
        schema
    }

    /// `WP_REST_Sidebars_Controller::register_routes()`.
    pub fn register_routes<C: RestSidebarsContext>(
        &mut self,
        ctx: &mut C,
        server: &mut RestServerRegistry,
    ) {
        let additional = ctx.additional_fields().clone();
        let init_done = ctx.rest_api_init_done();
        let mut ctx_default = PhpArray::new();
        ctx_default.insert(key("default"), text("view"));

        // Collection route: /wp/v2/sidebars
        let mut coll_args = PhpArray::new();
        coll_args.insert(
            key("context"),
            Value::Array(self.base.get_context_param(&ctx_default, &additional)),
        );
        let mut coll_ep = PhpArray::new();
        coll_ep.insert(key("methods"), text("GET"));
        coll_ep.insert(
            key("callback"),
            instance_callable("WP_REST_Sidebars_Controller", "get_items"),
        );
        coll_ep.insert(
            key("permission_callback"),
            instance_callable("WP_REST_Sidebars_Controller", "get_items_permissions_check"),
        );
        coll_ep.insert(key("args"), Value::Array(coll_args));

        let mut coll_route = PhpArray::new();
        coll_route.insert(Key::Int(0), Value::Array(coll_ep));
        coll_route.insert(
            key("schema"),
            instance_callable("WP_REST_Sidebars_Controller", "get_public_item_schema"),
        );

        let base_path =
            Value::String([b"/".as_slice(), &self.base.rest_base.to_string_bytes()].concat());
        register_rest_route(
            ctx,
            server,
            &self.base.namespace,
            &base_path,
            &Value::Array(coll_route),
            false,
            init_done,
        );

        // Item route: /wp/v2/sidebars/(?P<id>[\w-]+)
        let mut id_arg = PhpArray::new();
        id_arg.insert(key("description"), text("The id of a registered sidebar"));
        id_arg.insert(key("type"), text("string"));

        let mut item_get_args = PhpArray::new();
        item_get_args.insert(key("id"), Value::Array(id_arg));
        item_get_args.insert(
            key("context"),
            Value::Array(self.base.get_context_param(&ctx_default, &additional)),
        );

        let mut item_get = PhpArray::new();
        item_get.insert(key("methods"), text("GET"));
        item_get.insert(
            key("callback"),
            instance_callable("WP_REST_Sidebars_Controller", "get_item"),
        );
        item_get.insert(
            key("permission_callback"),
            instance_callable("WP_REST_Sidebars_Controller", "get_item_permissions_check"),
        );
        item_get.insert(key("args"), Value::Array(item_get_args));

        let mut item_edit = PhpArray::new();
        item_edit.insert(key("methods"), text("POST, PUT, PATCH"));
        item_edit.insert(
            key("callback"),
            instance_callable("WP_REST_Sidebars_Controller", "update_item"),
        );
        item_edit.insert(
            key("permission_callback"),
            instance_callable(
                "WP_REST_Sidebars_Controller",
                "update_item_permissions_check",
            ),
        );
        item_edit.insert(
            key("args"),
            Value::Array(
                self.base
                    .get_endpoint_args_for_item_schema(b"POST, PUT, PATCH", &additional),
            ),
        );

        let mut item_route = PhpArray::new();
        item_route.insert(Key::Int(0), Value::Array(item_get));
        item_route.insert(Key::Int(1), Value::Array(item_edit));
        item_route.insert(
            key("schema"),
            instance_callable("WP_REST_Sidebars_Controller", "get_public_item_schema"),
        );

        let item_path = Value::String(
            [
                b"/".as_slice(),
                &self.base.rest_base.to_string_bytes(),
                b"/(?P<id>[\\w-]+)",
            ]
            .concat(),
        );
        register_rest_route(
            ctx,
            server,
            &self.base.namespace,
            &item_path,
            &Value::Array(item_route),
            false,
            init_done,
        );
    }

    /// `WP_REST_Sidebars_Controller::retrieve_widgets()`.
    pub fn retrieve_widgets<C: RestSidebarsContext>(&mut self, ctx: &mut C) {
        if !self.widgets_retrieved {
            ctx.run_retrieve_widgets();
            self.widgets_retrieved = true;
        }
    }

    /// `WP_REST_Sidebars_Controller::get_sidebar( $id )`.
    pub fn get_sidebar<C: RestSidebarsContext>(&self, ctx: &C, id: &Value) -> Option<Value> {
        wp_get_sidebar(ctx.widget_registry(), id)
    }

    /// `WP_REST_Sidebars_Controller::check_read_permission( $sidebar )`.
    pub fn check_read_permission(&self, sidebar: &PhpArray) -> bool {
        sidebar
            .get_bytes(b"show_in_rest")
            .is_some_and(|v| !php_empty(v))
    }

    /// `WP_REST_Sidebars_Controller::do_permissions_check()`.
    pub fn do_permissions_check<C: RestSidebarsContext>(&self, ctx: &C) -> Value {
        if !ctx.current_user_can(b"edit_theme_options") {
            let status = if ctx.is_user_logged_in() { 403 } else { 401 };
            return wp_error_object(
                "rest_cannot_manage_widgets",
                "Sorry, you are not allowed to manage widgets on this site.",
                status,
            );
        }
        Value::Bool(true)
    }

    /// `WP_REST_Sidebars_Controller::get_items_permissions_check( $request )`.
    pub fn get_items_permissions_check<C: RestSidebarsContext>(
        &mut self,
        ctx: &mut C,
        _request: &WpRestRequest,
    ) -> Value {
        self.retrieve_widgets(ctx);
        let mut reg = ctx.widget_registry().clone();
        let sidebars_widgets = wp_get_sidebars_widgets(ctx, &mut reg);
        *ctx.widget_registry_mut() = reg;
        if let Value::Array(sw) = sidebars_widgets {
            for (id_k, _) in sw.iter() {
                let id_v = key_to_value(id_k);
                if let Some(Value::Array(sidebar)) = self.get_sidebar(ctx, &id_v)
                    && self.check_read_permission(&sidebar)
                {
                    return Value::Bool(true);
                }
            }
        }
        self.do_permissions_check(ctx)
    }

    /// `WP_REST_Sidebars_Controller::get_item_permissions_check( $request )`.
    pub fn get_item_permissions_check<C: RestSidebarsContext>(
        &mut self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> Value {
        self.retrieve_widgets(ctx);
        let id = request.get_param(ctx, &text("id"));
        if let Some(Value::Array(sidebar)) = self.get_sidebar(ctx, &id)
            && self.check_read_permission(&sidebar)
        {
            return Value::Bool(true);
        }
        self.do_permissions_check(ctx)
    }

    /// `WP_REST_Sidebars_Controller::update_item_permissions_check( $request )`.
    pub fn update_item_permissions_check<C: RestSidebarsContext>(
        &self,
        ctx: &C,
        _request: &WpRestRequest,
    ) -> Value {
        self.do_permissions_check(ctx)
    }

    /// `WP_REST_Sidebars_Controller::get_items( $request )`.
    pub fn get_items<C: RestSidebarsContext>(
        &mut self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> WpRestResponse {
        if request.is_method(b"HEAD") {
            return WpRestResponse::new(
                Value::Array(PhpArray::new()),
                &Value::Int(200),
                Value::Array(PhpArray::new()),
            );
        }

        self.retrieve_widgets(ctx);
        let mut data = PhpArray::new();
        let permissions_check = self.do_permissions_check(ctx);
        let perm_is_err = is_wp_error(&permissions_check);

        let mut reg = ctx.widget_registry().clone();
        let sidebars_widgets = wp_get_sidebars_widgets(ctx, &mut reg);
        *ctx.widget_registry_mut() = reg;

        let mut out_idx = 0i64;
        if let Value::Array(sw) = sidebars_widgets {
            for (id_k, _) in sw.iter() {
                let id_v = key_to_value(id_k);
                let Some(Value::Array(sidebar)) = self.get_sidebar(ctx, &id_v) else {
                    continue;
                };
                if perm_is_err && !self.check_read_permission(&sidebar) {
                    continue;
                }
                let resp = self.prepare_item_for_response(ctx, &sidebar, request);
                let item = self.base.prepare_response_for_collection(ctx, &resp);
                data.insert(Key::Int(out_idx), Value::Array(item));
                out_idx += 1;
            }
        }

        WpRestResponse::new(
            Value::Array(data),
            &Value::Int(200),
            Value::Array(PhpArray::new()),
        )
    }

    /// `WP_REST_Sidebars_Controller::get_item( $request )`.
    pub fn get_item<C: RestSidebarsContext>(
        &mut self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> RestOutcome {
        self.retrieve_widgets(ctx);
        let id = request.get_param(ctx, &text("id"));
        let Some(Value::Array(sidebar)) = self.get_sidebar(ctx, &id) else {
            return RestOutcome::Error(wp_error_object(
                "rest_sidebar_not_found",
                "No sidebar exists with that id.",
                404,
            ));
        };
        RestOutcome::Response(self.prepare_item_for_response(ctx, &sidebar, request))
    }

    /// `WP_REST_Sidebars_Controller::update_item( $request )`.
    pub fn update_item<C: RestSidebarsContext>(
        &mut self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> WpRestResponse {
        let req_id = request.get_param(ctx, &text("id"));
        if request.offset_exists(ctx, &text("widgets")) {
            let req_widgets_val = request.get_param(ctx, &text("widgets"));
            let req_widgets = match &req_widgets_val {
                Value::Array(a) => a.clone(),
                _ => PhpArray::new(),
            };
            let mut reg = ctx.widget_registry().clone();
            let sw_val = wp_get_sidebars_widgets(ctx, &mut reg);
            *ctx.widget_registry_mut() = reg;
            let mut sidebars = match sw_val {
                Value::Array(a) => a,
                _ => PhpArray::new(),
            };

            let snapshot = sidebars.clone();
            let mut next_inactive = match sidebars.get_bytes(b"wp_inactive_widgets") {
                Some(Value::Array(w)) => w
                    .iter()
                    .filter_map(|(k, _)| match k {
                        Key::Int(n) => Some(*n + 1),
                        Key::String(_) => None,
                    })
                    .max()
                    .unwrap_or(0)
                    .max(0),
                _ => 0,
            };

            for (sidebar_k, widgets_v) in snapshot.iter() {
                let sidebar_id_val = key_to_value(sidebar_k);
                let Value::Array(widgets_arr) = widgets_v else {
                    continue;
                };
                for (i, widget_id) in widgets_arr.iter() {
                    if sidebar_id_val != req_id
                        && in_array_strict(widget_id, &req_widgets)
                        && let Some(Value::Array(cur)) = sidebars.get(sidebar_k).cloned()
                    {
                        let mut cur = cur;
                        cur.remove(i);
                        sidebars.insert(sidebar_k.clone(), Value::Array(cur));
                    }
                    if sidebar_id_val == req_id && !in_array_strict(widget_id, &req_widgets) {
                        let mut inactive = match sidebars.get_bytes(b"wp_inactive_widgets").cloned()
                        {
                            Some(Value::Array(w)) => w,
                            _ => PhpArray::new(),
                        };
                        inactive.insert(Key::Int(next_inactive), widget_id.clone());
                        next_inactive += 1;
                        sidebars.insert(key("wp_inactive_widgets"), Value::Array(inactive));
                    }
                }
            }

            sidebars.insert(array_key(&req_id), req_widgets_val);
            wp_set_sidebars_widgets(ctx.widget_registry_mut(), &Value::Array(sidebars));
        }

        request.set_param(ctx, &text("context"), &text("edit"));
        let sidebar = match self.get_sidebar(ctx, &req_id) {
            Some(Value::Array(s)) => s,
            _ => PhpArray::new(),
        };

        let mut req_props = PhpArray::new();
        req_props.insert(key("context"), request.get_param(ctx, &text("context")));
        let req_obj = Value::Object {
            class: "WP_REST_Request".into(),
            properties: req_props,
        };
        do_action(
            ctx,
            "rest_save_sidebar",
            &[Value::Array(sidebar.clone()), req_obj],
        );

        self.prepare_item_for_response(ctx, &sidebar, request)
    }

    /// `WP_REST_Sidebars_Controller::prepare_links( $sidebar )`.
    pub fn prepare_links<C: RestSidebarsContext>(
        &self,
        ctx: &mut C,
        sidebar: &PhpArray,
    ) -> PhpArray {
        let id = sidebar
            .get_bytes(b"id")
            .cloned()
            .unwrap_or_else(|| text(""));
        let id_bytes = id.to_string_bytes();
        let ns = self.base.namespace.to_string_bytes();
        let rb = self.base.rest_base.to_string_bytes();

        let coll_path = [ns.as_slice(), b"/", &rb].concat();
        let coll_href = ctx.rest_url_for_sidebars(&coll_path);
        let mut coll = PhpArray::new();
        coll.insert(key("href"), Value::String(coll_href));

        let self_path = [ns.as_slice(), b"/", &rb, b"/", &id_bytes].concat();
        let self_href = ctx.rest_url_for_sidebars(&self_path);
        let mut self_link = PhpArray::new();
        self_link.insert(key("href"), Value::String(self_href));

        let widgets_base = ctx.rest_url_for_sidebars(b"/wp/v2/widgets");
        let widgets_href =
            add_query_arg(ctx, &[(b"sidebar".to_vec(), id)], &widgets_base).unwrap_or(widgets_base);
        let mut widget_link = PhpArray::new();
        widget_link.insert(key("href"), Value::String(widgets_href));
        widget_link.insert(key("embeddable"), Value::Bool(true));

        let mut links = PhpArray::new();
        links.insert(key("collection"), Value::Array(coll));
        links.insert(key("self"), Value::Array(self_link));
        links.insert(key("https://api.w.org/widget"), Value::Array(widget_link));
        links
    }

    /// `WP_REST_Sidebars_Controller::get_item_schema()`.
    pub fn get_item_schema<C: RestSidebarsContext>(&mut self, ctx: &C) -> PhpArray {
        let schema = match &self.base.schema {
            Some(cached) => cached.clone(),
            None => {
                let s = Self::build_base_schema();
                self.base.schema = Some(s.clone());
                self.base.base_schema = s.clone();
                s
            }
        };
        self.base
            .add_additional_fields_schema(schema, ctx.additional_fields())
    }

    /// `WP_REST_Sidebars_Controller::prepare_item_for_response( $item, $request )`.
    pub fn prepare_item_for_response<C: RestSidebarsContext>(
        &mut self,
        ctx: &mut C,
        raw_sidebar: &PhpArray,
        request: &mut WpRestRequest,
    ) -> WpRestResponse {
        if request.is_method(b"HEAD") {
            let empty_resp = WpRestResponse::new(
                Value::Array(PhpArray::new()),
                &Value::Int(200),
                Value::Array(PhpArray::new()),
            );
            let packed = pack_response(&empty_resp);
            let filtered = apply_filters(
                ctx,
                "rest_prepare_sidebar",
                packed,
                &[Value::Array(raw_sidebar.clone()), request_placeholder()],
            );
            return unpack_response(filtered, empty_resp);
        }

        let id = raw_sidebar.get_bytes(b"id").cloned().unwrap_or(Value::Null);
        let id_key = array_key(&id);

        let mut sidebar = PhpArray::new();
        sidebar.insert(key("id"), id.clone());

        let registered = ctx
            .widget_registry()
            .sidebars
            .get(&id_key)
            .filter(|v| !matches!(v, Value::Null))
            .cloned();

        if let Some(Value::Array(reg_sb)) = registered {
            sidebar.insert(key("status"), text("active"));
            sidebar.insert(
                key("name"),
                reg_sb
                    .get_bytes(b"name")
                    .cloned()
                    .unwrap_or_else(|| text("")),
            );
            let desc = if reg_sb
                .get_bytes(b"description")
                .is_some_and(|v| !matches!(v, Value::Null))
            {
                let reg_clone = ctx.widget_registry().clone();
                wp_sidebar_description(ctx, &reg_clone, &id).unwrap_or(Value::Null)
            } else {
                text("")
            };
            sidebar.insert(key("description"), desc);
            for field in [
                "class",
                "before_widget",
                "after_widget",
                "before_title",
                "after_title",
            ] {
                sidebar.insert(
                    key(field),
                    reg_sb
                        .get_bytes(field.as_bytes())
                        .cloned()
                        .unwrap_or_else(|| text("")),
                );
            }
        } else {
            sidebar.insert(key("status"), text("inactive"));
            sidebar.insert(
                key("name"),
                raw_sidebar
                    .get_bytes(b"name")
                    .cloned()
                    .unwrap_or(Value::Null),
            );
            sidebar.insert(key("description"), text(""));
            sidebar.insert(key("class"), text(""));
        }

        if ctx.is_block_theme() {
            sidebar.insert(key("status"), text("inactive"));
        }

        let additional = ctx.additional_fields().clone();
        let fields_arr = self.base.get_fields_for_response(ctx, request, &additional);
        let fields: Vec<Vec<u8>> = fields_arr
            .iter()
            .map(|(_, v)| v.to_string_bytes())
            .collect();

        if rest_is_field_included(b"widgets", &fields) {
            let mut reg = ctx.widget_registry().clone();
            let sw = wp_get_sidebars_widgets(ctx, &mut reg);
            *ctx.widget_registry_mut() = reg;
            let raw_widgets = match sw {
                Value::Array(sw_arr) => match sw_arr.get(&id_key) {
                    Some(Value::Array(w)) => w.clone(),
                    _ => PhpArray::new(),
                },
                _ => PhpArray::new(),
            };
            let mut filtered_widgets = PhpArray::new();
            let mut w_idx = 0i64;
            for (_, widget_id) in raw_widgets.iter() {
                let wk = array_key(widget_id);
                if ctx
                    .widget_registry()
                    .widgets
                    .get(&wk)
                    .is_some_and(|v| !matches!(v, Value::Null))
                {
                    filtered_widgets.insert(Key::Int(w_idx), widget_id.clone());
                    w_idx += 1;
                }
            }
            sidebar.insert(key("widgets"), Value::Array(filtered_widgets));
        }

        let schema = self.get_item_schema(ctx);
        let mut data = PhpArray::new();
        if let Some(Value::Array(props)) = schema.get_bytes(b"properties") {
            for (prop_k, prop_v) in props.iter() {
                let Value::Array(prop_arr) = prop_v else {
                    continue;
                };
                if let Some(val) = sidebar.get(prop_k).filter(|v| !matches!(v, Value::Null))
                    && rest_validate_value_from_schema(ctx, val, prop_arr, b"").is_ok()
                {
                    data.insert(prop_k.clone(), val.clone());
                } else if let Some(def) = prop_arr
                    .get_bytes(b"default")
                    .filter(|v| !matches!(v, Value::Null))
                {
                    data.insert(prop_k.clone(), def.clone());
                }
            }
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
        let filtered_data =
            self.base
                .filter_response_by_context(ctx, &Value::Array(data), &context, &additional);

        let mut response = WpRestResponse::new(
            filtered_data,
            &Value::Int(200),
            Value::Array(PhpArray::new()),
        );

        if rest_is_field_included(b"_links", &fields)
            || rest_is_field_included(b"_embedded", &fields)
        {
            let links = self.prepare_links(ctx, &sidebar);
            response.add_links(&links);
        }

        let packed = pack_response(&response);
        let filtered = apply_filters(
            ctx,
            "rest_prepare_sidebar",
            packed,
            &[Value::Array(raw_sidebar.clone()), request_placeholder()],
        );
        unpack_response(filtered, response)
    }
}
