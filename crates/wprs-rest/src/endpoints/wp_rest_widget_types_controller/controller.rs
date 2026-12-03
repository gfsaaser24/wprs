//! Port of `WP_REST_Widget_Types_Controller` from pinned
//! `wp-includes/rest-api/endpoints/class-wp-rest-widget-types-controller.php`.

use crate::controller::WpRestController;
use crate::request::WpRestRequest;
use crate::response::WpRestResponse;
use crate::rest_misc::rest_is_field_included;
use crate::schema::rest_sanitize_value_from_schema;
use crate::search_controller::RestOutcome;
use crate::server_registry::{RestServerRegistry, register_rest_route};
use crate::sidebars_controller::{pack_response, unpack_response};
use crate::widgets_controller::{base64_decode, base64_encode, hash_equals};
use wprs_formatting::escaping::EscapeContext;
use wprs_formatting::html401::html_entity_decode_quotes;
use wprs_formatting::kses::KsesContext;
use wprs_formatting::url::UrlContext;
use wprs_hooks::{apply_filters, do_action};
use wprs_model::widgets_api::{WidgetRegistry, wp_parse_widget_id};
use wprs_php::storage::{php_serialize, php_unserialize};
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

fn php_trim(bytes: &[u8]) -> Vec<u8> {
    let is_ws = |b: &u8| matches!(b, b' ' | b'\n' | b'\r' | b'\t' | 0x0b | 0x00);
    let start = bytes.iter().position(|b| !is_ws(b)).unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|b| !is_ws(b))
        .map_or(start, |i| i + 1);
    bytes[start..end].to_vec()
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

fn closure_value() -> Value {
    Value::Object {
        class: "Closure".into(),
        properties: PhpArray::new(),
    }
}

fn is_numeric_value(v: &Value) -> bool {
    match v {
        Value::Int(_) | Value::Float(_) => true,
        Value::String(_) => v.numeric_value().is_some(),
        _ => false,
    }
}

fn strict_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::String(x), Value::String(y)) => x == y,
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Null, Value::Null) => true,
        (Value::Float(x), Value::Float(y)) => x == y,
        _ => false,
    }
}

fn request_object<C: EscapeContext>(ctx: &mut C, request: &mut WpRestRequest) -> Value {
    let mut props = PhpArray::new();
    props.insert(key("context"), request.get_param(ctx, &text("context")));
    props.insert(key("id"), request.get_param(ctx, &text("id")));
    Value::Object {
        class: "WP_REST_Request".into(),
        properties: props,
    }
}

/// Environment hooks required by `WP_REST_Widget_Types_Controller`.
pub trait RestWidgetTypesContext: EscapeContext + UrlContext + KsesContext {
    /// Widget and sidebar registries.
    fn widget_registry(&self) -> &WidgetRegistry;
    /// `current_user_can( $capability )`.
    fn current_user_can(&self, capability: &[u8]) -> bool;
    /// `is_user_logged_in()`.
    fn is_user_logged_in(&self) -> bool;
    /// `rest_url( $path )`.
    fn rest_url_for_widget_types(&mut self, path: &[u8]) -> Vec<u8>;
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
    /// Whether `$wp_widget_factory->get_widget_object( $id_base )` exists.
    fn has_widget_object(&self, id_base: &[u8]) -> bool;
    /// `! empty( $widget_object->widget_options['show_instance_in_rest'] )`.
    fn widget_object_show_instance_in_rest(&self, id_base: &[u8]) -> bool;
    /// `$wp_widget_factory->get_widget_key( $id_base )`.
    fn widget_object_key(&self, id_base: &[u8]) -> Option<Vec<u8>>;
    /// `$widget_object->_set( $number )`.
    fn widget_object_set_number(&mut self, id_base: &[u8], number: i64);
    /// Object representation of `$widget_object` for hook arguments.
    fn widget_object_value(&self, id_base: &[u8]) -> Value;
    /// `$widget_object->update( $new_instance, $old_instance )`.
    fn widget_object_update(
        &mut self,
        id_base: &[u8],
        new_instance: &Value,
        old_instance: &Value,
    ) -> Value;
    /// Captured output and return value of `$widget_object->form( $instance )`.
    fn widget_object_form(&mut self, id_base: &[u8], instance: &Value) -> (Vec<u8>, Value);
    /// Drain any output appended during `in_widget_form` callbacks.
    fn take_in_widget_form_output(&mut self) -> Vec<u8>;
    /// Captured output of `the_widget( $widget_key, $instance )`.
    fn render_the_widget(&mut self, widget_key: &[u8], instance: &Value) -> Vec<u8>;
    /// `wp_hash( $data )` (default `'auth'` scheme).
    fn wp_hash_auth(&mut self, data: &[u8]) -> Vec<u8>;
}

/// Port of `WP_REST_Widget_Types_Controller`
/// (`wp-includes/rest-api/endpoints/class-wp-rest-widget-types-controller.php`).
#[derive(Clone, Debug)]
pub struct WpRestWidgetTypesController {
    pub base: WpRestController,
}

impl Default for WpRestWidgetTypesController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestWidgetTypesController {
    /// `WP_REST_Widget_Types_Controller::__construct()`.
    pub fn new() -> Self {
        let mut base = WpRestController::new();
        base.namespace = text("wp/v2");
        base.rest_base = text("widget-types");
        base.base_schema = Self::build_base_schema();
        Self { base }
    }

    fn build_base_schema() -> PhpArray {
        let mut ctx_eve = PhpArray::new();
        ctx_eve.insert(Key::Int(0), text("embed"));
        ctx_eve.insert(Key::Int(1), text("view"));
        ctx_eve.insert(Key::Int(2), text("edit"));

        let mut ctx_vee = PhpArray::new();
        ctx_vee.insert(Key::Int(0), text("view"));
        ctx_vee.insert(Key::Int(1), text("edit"));
        ctx_vee.insert(Key::Int(2), text("embed"));

        let mut props = PhpArray::new();

        let mut p_id = PhpArray::new();
        p_id.insert(
            key("description"),
            text("Unique slug identifying the widget type."),
        );
        p_id.insert(key("type"), text("string"));
        p_id.insert(key("context"), Value::Array(ctx_eve.clone()));
        p_id.insert(key("readonly"), Value::Bool(true));
        props.insert(key("id"), Value::Array(p_id));

        let mut p_name = PhpArray::new();
        p_name.insert(
            key("description"),
            text("Human-readable name identifying the widget type."),
        );
        p_name.insert(key("type"), text("string"));
        p_name.insert(key("default"), text(""));
        p_name.insert(key("context"), Value::Array(ctx_eve.clone()));
        p_name.insert(key("readonly"), Value::Bool(true));
        props.insert(key("name"), Value::Array(p_name));

        let mut p_desc = PhpArray::new();
        p_desc.insert(key("description"), text("Description of the widget."));
        p_desc.insert(key("type"), text("string"));
        p_desc.insert(key("default"), text(""));
        p_desc.insert(key("context"), Value::Array(ctx_vee.clone()));
        props.insert(key("description"), Value::Array(p_desc));

        let mut p_multi = PhpArray::new();
        p_multi.insert(
            key("description"),
            text("Whether the widget supports multiple instances"),
        );
        p_multi.insert(key("type"), text("boolean"));
        p_multi.insert(key("context"), Value::Array(ctx_vee));
        p_multi.insert(key("readonly"), Value::Bool(true));
        props.insert(key("is_multi"), Value::Array(p_multi));

        let mut p_cls = PhpArray::new();
        p_cls.insert(key("description"), text("Class name"));
        p_cls.insert(key("type"), text("string"));
        p_cls.insert(key("default"), text(""));
        p_cls.insert(key("context"), Value::Array(ctx_eve));
        p_cls.insert(key("readonly"), Value::Bool(true));
        props.insert(key("classname"), Value::Array(p_cls));

        let mut schema = PhpArray::new();
        schema.insert(
            key("$schema"),
            text("http://json-schema.org/draft-04/schema#"),
        );
        schema.insert(key("title"), text("widget-type"));
        schema.insert(key("type"), text("object"));
        schema.insert(key("properties"), Value::Array(props));
        schema
    }

    /// `WP_REST_Widget_Types_Controller::register_routes()`.
    pub fn register_routes<C: RestWidgetTypesContext>(
        &mut self,
        ctx: &mut C,
        server: &mut RestServerRegistry,
    ) {
        let additional = ctx.additional_fields().clone();
        let init_done = ctx.rest_api_init_done();
        let rb = self.base.rest_base.to_string_bytes();

        // 1. Collection: /widget-types
        let mut coll_ep = PhpArray::new();
        coll_ep.insert(key("methods"), text("GET"));
        coll_ep.insert(
            key("callback"),
            instance_callable("WP_REST_Widget_Types_Controller", "get_items"),
        );
        coll_ep.insert(
            key("permission_callback"),
            instance_callable(
                "WP_REST_Widget_Types_Controller",
                "get_items_permissions_check",
            ),
        );
        coll_ep.insert(
            key("args"),
            Value::Array(self.get_collection_params(&additional)),
        );

        let mut coll_route = PhpArray::new();
        coll_route.insert(Key::Int(0), Value::Array(coll_ep));
        coll_route.insert(
            key("schema"),
            instance_callable("WP_REST_Widget_Types_Controller", "get_public_item_schema"),
        );

        register_rest_route(
            ctx,
            server,
            &self.base.namespace,
            &Value::String([b"/".as_slice(), &rb].concat()),
            &Value::Array(coll_route),
            false,
            init_done,
        );

        // 2. Item: /widget-types/(?P<id>[a-zA-Z0-9_-]+)
        let mut id_arg = PhpArray::new();
        id_arg.insert(key("description"), text("The widget type id."));
        id_arg.insert(key("type"), text("string"));
        let mut item_common_args = PhpArray::new();
        item_common_args.insert(key("id"), Value::Array(id_arg));

        let mut item_ep = PhpArray::new();
        item_ep.insert(key("methods"), text("GET"));
        item_ep.insert(
            key("callback"),
            instance_callable("WP_REST_Widget_Types_Controller", "get_item"),
        );
        item_ep.insert(
            key("permission_callback"),
            instance_callable(
                "WP_REST_Widget_Types_Controller",
                "get_item_permissions_check",
            ),
        );
        item_ep.insert(
            key("args"),
            Value::Array(self.get_collection_params(&additional)),
        );

        let mut item_route = PhpArray::new();
        item_route.insert(key("args"), Value::Array(item_common_args));
        item_route.insert(Key::Int(0), Value::Array(item_ep));
        item_route.insert(
            key("schema"),
            instance_callable("WP_REST_Widget_Types_Controller", "get_public_item_schema"),
        );

        register_rest_route(
            ctx,
            server,
            &self.base.namespace,
            &Value::String([b"/".as_slice(), &rb, b"/(?P<id>[a-zA-Z0-9_-]+)"].concat()),
            &Value::Array(item_route),
            false,
            init_done,
        );

        // 3. Encode: /widget-types/(?P<id>[a-zA-Z0-9_-]+)/encode
        let mut enc_id_arg = PhpArray::new();
        enc_id_arg.insert(key("description"), text("The widget type id."));
        enc_id_arg.insert(key("type"), text("string"));
        enc_id_arg.insert(key("required"), Value::Bool(true));

        let mut enc_inst_arg = PhpArray::new();
        enc_inst_arg.insert(
            key("description"),
            text("Current instance settings of the widget."),
        );
        enc_inst_arg.insert(key("type"), text("object"));

        let mut enc_form_arg = PhpArray::new();
        enc_form_arg.insert(
            key("description"),
            text("Serialized widget form data to encode into instance settings."),
        );
        enc_form_arg.insert(key("type"), text("string"));
        enc_form_arg.insert(key("sanitize_callback"), closure_value());

        let mut enc_common_args = PhpArray::new();
        enc_common_args.insert(key("id"), Value::Array(enc_id_arg.clone()));
        enc_common_args.insert(key("instance"), Value::Array(enc_inst_arg.clone()));
        enc_common_args.insert(key("form_data"), Value::Array(enc_form_arg));

        let mut enc_ep = PhpArray::new();
        enc_ep.insert(key("methods"), text("POST"));
        enc_ep.insert(
            key("permission_callback"),
            instance_callable(
                "WP_REST_Widget_Types_Controller",
                "get_item_permissions_check",
            ),
        );
        enc_ep.insert(
            key("callback"),
            instance_callable("WP_REST_Widget_Types_Controller", "encode_form_data"),
        );

        let mut enc_route = PhpArray::new();
        enc_route.insert(key("args"), Value::Array(enc_common_args));
        enc_route.insert(Key::Int(0), Value::Array(enc_ep));

        register_rest_route(
            ctx,
            server,
            &self.base.namespace,
            &Value::String([b"/".as_slice(), &rb, b"/(?P<id>[a-zA-Z0-9_-]+)/encode"].concat()),
            &Value::Array(enc_route),
            false,
            init_done,
        );

        // 4. Render: /widget-types/(?P<id>[a-zA-Z0-9_-]+)/render
        let mut ren_args = PhpArray::new();
        ren_args.insert(key("id"), Value::Array(enc_id_arg));
        ren_args.insert(key("instance"), Value::Array(enc_inst_arg));

        let mut ren_ep = PhpArray::new();
        ren_ep.insert(key("methods"), text("POST"));
        ren_ep.insert(
            key("permission_callback"),
            instance_callable(
                "WP_REST_Widget_Types_Controller",
                "get_item_permissions_check",
            ),
        );
        ren_ep.insert(
            key("callback"),
            instance_callable("WP_REST_Widget_Types_Controller", "render"),
        );
        ren_ep.insert(key("args"), Value::Array(ren_args));

        let mut ren_route = PhpArray::new();
        ren_route.insert(Key::Int(0), Value::Array(ren_ep));

        register_rest_route(
            ctx,
            server,
            &self.base.namespace,
            &Value::String([b"/".as_slice(), &rb, b"/(?P<id>[a-zA-Z0-9_-]+)/render"].concat()),
            &Value::Array(ren_route),
            false,
            init_done,
        );
    }

    /// `WP_REST_Widget_Types_Controller::check_read_permission()`.
    pub fn check_read_permission<C: RestWidgetTypesContext>(&self, ctx: &C) -> Value {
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

    /// `WP_REST_Widget_Types_Controller::get_items_permissions_check( $request )`.
    pub fn get_items_permissions_check<C: RestWidgetTypesContext>(
        &self,
        ctx: &C,
        _request: &WpRestRequest,
    ) -> Value {
        self.check_read_permission(ctx)
    }

    /// `WP_REST_Widget_Types_Controller::get_item_permissions_check( $request )`.
    pub fn get_item_permissions_check<C: RestWidgetTypesContext>(
        &self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> Value {
        let check = self.check_read_permission(ctx);
        if is_wp_error(&check) {
            return check;
        }
        let widget_id = request.get_param(ctx, &text("id"));
        let widget_type = self.get_widget(ctx, &widget_id);
        if is_wp_error(&widget_type) {
            return widget_type;
        }
        Value::Bool(true)
    }

    /// `WP_REST_Widget_Types_Controller::get_widgets()`.
    pub fn get_widgets<C: RestWidgetTypesContext>(&self, ctx: &C) -> PhpArray {
        let mut unsorted: Vec<(Vec<u8>, Value)> = Vec::new();
        for (_, widget_val) in ctx.widget_registry().widgets.iter() {
            let Value::Array(mut widget) = widget_val.clone() else {
                continue;
            };
            let raw_id = widget
                .get_bytes(b"id")
                .map(Value::to_string_bytes)
                .unwrap_or_default();
            let parsed = wp_parse_widget_id(&raw_id);
            let id_base_val = parsed
                .get_bytes(b"id_base")
                .cloned()
                .unwrap_or_else(|| text(""));
            let id_base_bytes = id_base_val.to_string_bytes();
            let is_multi = ctx.has_widget_object(&id_base_bytes);

            widget.insert(key("id"), id_base_val);
            widget.insert(key("is_multi"), Value::Bool(is_multi));

            if let Some(name_v) = widget
                .get_bytes(b"name")
                .filter(|v| !matches!(v, Value::Null))
                .cloned()
            {
                let decoded = html_entity_decode_quotes(&name_v.to_string_bytes());
                widget.insert(key("name"), Value::String(decoded));
            }
            if let Some(desc_v) = widget
                .get_bytes(b"description")
                .filter(|v| !matches!(v, Value::Null))
                .cloned()
            {
                let decoded = html_entity_decode_quotes(&desc_v.to_string_bytes());
                widget.insert(key("description"), Value::String(decoded));
            }

            widget.remove(&key("callback"));

            let mut classname = Vec::new();
            if let Some(cn_val) = widget.get_bytes(b"classname").cloned() {
                match cn_val {
                    Value::Array(arr) => {
                        for (_, cn) in arr.iter() {
                            match cn {
                                Value::String(s) => {
                                    classname.push(b'_');
                                    classname.extend_from_slice(s);
                                }
                                Value::Object { class, .. } => {
                                    classname.push(b'_');
                                    classname.extend_from_slice(class.as_bytes());
                                }
                                _ => {}
                            }
                        }
                    }
                    Value::String(s) => {
                        classname.push(b'_');
                        classname.extend_from_slice(&s);
                    }
                    Value::Object { properties, .. } => {
                        for (_, cn) in properties.iter() {
                            if let Value::String(s) = cn {
                                classname.push(b'_');
                                classname.extend_from_slice(s);
                            }
                        }
                    }
                    _ => {}
                }
            }
            let trimmed_start = classname
                .iter()
                .position(|&b| b != b'_')
                .unwrap_or(classname.len());
            widget.insert(
                key("classname"),
                Value::String(classname[trimmed_start..].to_vec()),
            );

            if let Some(pos) = unsorted.iter().position(|(k, _)| *k == id_base_bytes) {
                unsorted[pos].1 = Value::Array(widget);
            } else {
                unsorted.push((id_base_bytes, Value::Array(widget)));
            }
        }

        unsorted.sort_by(|a, b| a.0.cmp(&b.0));

        let mut widgets = PhpArray::new();
        for (k, v) in unsorted {
            widgets.insert(Key::from_bytes(k), v);
        }
        widgets
    }

    /// `WP_REST_Widget_Types_Controller::get_widget( $id )`.
    pub fn get_widget<C: RestWidgetTypesContext>(&self, ctx: &C, id: &Value) -> Value {
        let widgets = self.get_widgets(ctx);
        for (_, widget_val) in widgets.iter() {
            if let Value::Array(w) = widget_val
                && let Some(wid) = w.get_bytes(b"id")
                && strict_eq(id, wid)
            {
                return widget_val.clone();
            }
        }
        wp_error_object("rest_widget_type_invalid", "Invalid widget type.", 404)
    }

    /// `WP_REST_Widget_Types_Controller::get_items( $request )`.
    pub fn get_items<C: RestWidgetTypesContext>(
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

        let widgets = self.get_widgets(ctx);
        let mut data = PhpArray::new();
        let mut idx = 0i64;
        for (_, widget_val) in widgets.iter() {
            let Value::Array(widget) = widget_val else {
                continue;
            };
            let resp = self.prepare_item_for_response(ctx, widget, request);
            let item = self.base.prepare_response_for_collection(ctx, &resp);
            data.insert(Key::Int(idx), Value::Array(item));
            idx += 1;
        }

        WpRestResponse::new(
            Value::Array(data),
            &Value::Int(200),
            Value::Array(PhpArray::new()),
        )
    }

    /// `WP_REST_Widget_Types_Controller::get_item( $request )`.
    pub fn get_item<C: RestWidgetTypesContext>(
        &mut self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> RestOutcome {
        let widget_id = request.get_param(ctx, &text("id"));
        let widget_type = self.get_widget(ctx, &widget_id);
        if is_wp_error(&widget_type) {
            return RestOutcome::Error(widget_type);
        }
        let Value::Array(wt_arr) = widget_type else {
            return RestOutcome::Error(wp_error_object(
                "rest_widget_type_invalid",
                "Invalid widget type.",
                404,
            ));
        };
        RestOutcome::Response(self.prepare_item_for_response(ctx, &wt_arr, request))
    }

    /// `WP_REST_Widget_Types_Controller::prepare_item_for_response( $item, $request )`.
    pub fn prepare_item_for_response<C: RestWidgetTypesContext>(
        &mut self,
        ctx: &mut C,
        widget_type: &PhpArray,
        request: &mut WpRestRequest,
    ) -> WpRestResponse {
        if request.is_method(b"HEAD") {
            let empty_resp = WpRestResponse::new(
                Value::Array(PhpArray::new()),
                &Value::Int(200),
                Value::Array(PhpArray::new()),
            );
            let packed = pack_response(&empty_resp);
            let req_arg = request_object(ctx, request);
            let filtered = apply_filters(
                ctx,
                "rest_prepare_widget_type",
                packed,
                &[Value::Array(widget_type.clone()), req_arg],
            );
            return unpack_response(filtered, empty_resp);
        }

        let additional = ctx.additional_fields().clone();
        let fields_arr = self.base.get_fields_for_response(ctx, request, &additional);
        let fields: Vec<Vec<u8>> = fields_arr
            .iter()
            .map(|(_, v)| v.to_string_bytes())
            .collect();

        let mut data = PhpArray::new();
        data.insert(
            key("id"),
            widget_type
                .get_bytes(b"id")
                .cloned()
                .unwrap_or_else(|| text("")),
        );

        let schema = self.get_item_schema(ctx);
        let props = match schema.get_bytes(b"properties") {
            Some(Value::Array(p)) => p.clone(),
            _ => PhpArray::new(),
        };

        let extra_fields = [
            "name",
            "description",
            "is_multi",
            "classname",
            "widget_class",
            "option_name",
            "customize_selective_refresh",
        ];

        for extra_field in extra_fields {
            if !rest_is_field_included(extra_field.as_bytes(), &fields) {
                continue;
            }
            let prop_schema = match props.get_bytes(extra_field.as_bytes()) {
                Some(Value::Array(p)) => p.clone(),
                _ => PhpArray::new(),
            };
            let field_val = if let Some(v) = widget_type
                .get_bytes(extra_field.as_bytes())
                .filter(|v| !matches!(v, Value::Null))
            {
                v.clone()
            } else if let Some(def) = prop_schema.get_bytes(b"default") {
                def.clone()
            } else {
                text("")
            };
            let sanitized = rest_sanitize_value_from_schema(ctx, &field_val, &prop_schema, b"");
            data.insert(key(extra_field), sanitized);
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
            let links = self.prepare_links(ctx, widget_type);
            response.add_links(&links);
        }

        let packed = pack_response(&response);
        let req_arg = request_object(ctx, request);
        let filtered = apply_filters(
            ctx,
            "rest_prepare_widget_type",
            packed,
            &[Value::Array(widget_type.clone()), req_arg],
        );
        unpack_response(filtered, response)
    }

    /// `WP_REST_Widget_Types_Controller::prepare_links( $widget_type )`.
    pub fn prepare_links<C: RestWidgetTypesContext>(
        &self,
        ctx: &mut C,
        widget_type: &PhpArray,
    ) -> PhpArray {
        let id = widget_type
            .get_bytes(b"id")
            .map(Value::to_string_bytes)
            .unwrap_or_default();
        let ns = self.base.namespace.to_string_bytes();
        let rb = self.base.rest_base.to_string_bytes();

        let coll_path = [ns.as_slice(), b"/", &rb].concat();
        let mut coll = PhpArray::new();
        coll.insert(
            key("href"),
            Value::String(ctx.rest_url_for_widget_types(&coll_path)),
        );

        let self_path = [ns.as_slice(), b"/", &rb, b"/", &id].concat();
        let mut self_link = PhpArray::new();
        self_link.insert(
            key("href"),
            Value::String(ctx.rest_url_for_widget_types(&self_path)),
        );

        let mut links = PhpArray::new();
        links.insert(key("collection"), Value::Array(coll));
        links.insert(key("self"), Value::Array(self_link));
        links
    }

    /// `WP_REST_Widget_Types_Controller::get_item_schema()`.
    pub fn get_item_schema<C: RestWidgetTypesContext>(&mut self, ctx: &C) -> PhpArray {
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

    /// `WP_REST_Widget_Types_Controller::encode_form_data( $request )`.
    pub fn encode_form_data<C: RestWidgetTypesContext>(
        &mut self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> RestOutcome {
        let id_val = request.get_param(ctx, &text("id"));
        let id = id_val.to_string_bytes();

        if !ctx.has_widget_object(&id) {
            return RestOutcome::Error(wp_error_object(
                "rest_invalid_widget",
                "Cannot preview a widget that does not extend WP_Widget.",
                400,
            ));
        }

        let number = if request.offset_exists(ctx, &text("number")) {
            let num_v = request.get_param(ctx, &text("number"));
            if is_numeric_value(&num_v) {
                num_v.to_int()
            } else {
                -1
            }
        } else {
            -1
        };
        ctx.widget_object_set_number(&id, number);

        let mut instance = Value::Array(PhpArray::new());
        if let Value::Array(inst_param) = request.get_param(ctx, &text("instance"))
            && let (Some(enc), Some(hash)) = (
                inst_param
                    .get_bytes(b"encoded")
                    .filter(|v| !matches!(v, Value::Null)),
                inst_param
                    .get_bytes(b"hash")
                    .filter(|v| !matches!(v, Value::Null)),
            )
        {
            let serialized = base64_decode(&enc.to_string_bytes());
            let expected = ctx.wp_hash_auth(&serialized);
            if !hash_equals(&expected, &hash.to_string_bytes()) {
                return RestOutcome::Error(wp_error_object(
                    "rest_invalid_widget",
                    "The provided instance is malformed.",
                    400,
                ));
            }
            instance = php_unserialize(&serialized).unwrap_or(Value::Bool(false));
        }

        let widget_field_key = [b"widget-".as_slice(), &id].concat();
        if let Value::Array(form_data) = request.get_param(ctx, &text("form_data"))
            && let Some(Value::Array(posted)) = form_data.get_bytes(&widget_field_key)
        {
            let new_instance = posted
                .iter()
                .next()
                .map(|(_, v)| v.clone())
                .unwrap_or(Value::Null);
            let old_instance = instance;
            let updated = ctx.widget_object_update(&id, &new_instance, &old_instance);
            let widget_obj_val = ctx.widget_object_value(&id);
            instance = apply_filters(
                ctx,
                "widget_update_callback",
                updated,
                &[new_instance, old_instance, widget_obj_val],
            );
        }

        let serialized = php_serialize(&instance).unwrap_or_else(|_| b"a:0:{}".to_vec());
        let hash = ctx.wp_hash_auth(&serialized);
        let widget_key = ctx.widget_object_key(&id).unwrap_or_default();

        let form_html = self.get_widget_form(ctx, &id, &instance);
        let preview_html = self.get_widget_preview(ctx, &widget_key, &instance);

        let mut inst_out = PhpArray::new();
        inst_out.insert(key("encoded"), Value::String(base64_encode(&serialized)));
        inst_out.insert(key("hash"), Value::String(hash));
        if ctx.widget_object_show_instance_in_rest(&id) {
            let raw = if php_empty(&instance) {
                Value::Object {
                    class: "stdClass".into(),
                    properties: PhpArray::new(),
                }
            } else {
                instance
            };
            inst_out.insert(key("raw"), raw);
        }

        let mut resp_data = PhpArray::new();
        resp_data.insert(key("form"), Value::String(php_trim(&form_html)));
        resp_data.insert(key("preview"), Value::String(php_trim(&preview_html)));
        resp_data.insert(key("instance"), Value::Array(inst_out));

        RestOutcome::Response(WpRestResponse::new(
            Value::Array(resp_data),
            &Value::Int(200),
            Value::Array(PhpArray::new()),
        ))
    }

    /// `WP_REST_Widget_Types_Controller::get_widget_preview( $widget, $instance )`.
    pub fn get_widget_preview<C: RestWidgetTypesContext>(
        &self,
        ctx: &mut C,
        widget_key: &[u8],
        instance: &Value,
    ) -> Vec<u8> {
        ctx.render_the_widget(widget_key, instance)
    }

    /// `WP_REST_Widget_Types_Controller::get_widget_form( $widget_object, $instance )`.
    pub fn get_widget_form<C: RestWidgetTypesContext>(
        &self,
        ctx: &mut C,
        id_base: &[u8],
        instance: &Value,
    ) -> Vec<u8> {
        let widget_obj_val = ctx.widget_object_value(id_base);
        let filtered_instance = apply_filters(
            ctx,
            "widget_form_callback",
            instance.clone(),
            std::slice::from_ref(&widget_obj_val),
        );
        if matches!(filtered_instance, Value::Bool(false)) {
            return Vec::new();
        }
        let (mut out, ret) = ctx.widget_object_form(id_base, &filtered_instance);
        let _ = ctx.take_in_widget_form_output();
        do_action(
            ctx,
            "in_widget_form",
            &[widget_obj_val, ret, filtered_instance],
        );
        out.extend_from_slice(&ctx.take_in_widget_form_output());
        out
    }

    /// `WP_REST_Widget_Types_Controller::get_collection_params()`.
    pub fn get_collection_params(&self, wp_rest_additional_fields: &PhpArray) -> PhpArray {
        let mut ctx_default = PhpArray::new();
        ctx_default.insert(key("default"), text("view"));
        let mut params = PhpArray::new();
        params.insert(
            key("context"),
            Value::Array(
                self.base
                    .get_context_param(&ctx_default, wp_rest_additional_fields),
            ),
        );
        params
    }
}
