//! Core base controller `WP_REST_Controller` from pinned
//! `wp-includes/rest-api/endpoints/class-wp-rest-controller.php`.

use crate::request::WpRestRequest;
use crate::response::WpRestResponse;
use crate::rest_misc::{rest_get_endpoint_args_for_schema, rest_is_field_included};
use crate::schema::rest_filter_response_by_context;
use crate::server_registry::RestServerRegistry;
use wprs_formatting::escaping::EscapeContext;
use wprs_formatting::slug::sanitize_title;
use wprs_formatting::url::UrlContext;
use wprs_hooks::{HookContext, doing_it_wrong};
use wprs_php::functions_php::wp_parse_list;
use wprs_php::{Key, PhpArray, Value};

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::String(s) => !(s.is_empty() || s == b"0"),
        Value::Null => false,
        Value::Array(a) => a.iter().next().is_some(),
        other => other.to_bool(),
    }
}

fn array_key(value: &Value) -> Key {
    match value {
        Value::Int(n) => Key::Int(*n),
        Value::Bool(b) => Key::Int(i64::from(*b)),
        Value::Null => Key::from_bytes(Vec::new()),
        other => Key::from_bytes(other.to_string_bytes()),
    }
}

fn array_merge(a: &PhpArray, b: &PhpArray) -> PhpArray {
    let mut out = PhpArray::new();
    let mut next = 0i64;
    for part in [a, b] {
        for (k, v) in part.iter() {
            match k {
                Key::Int(_) => {
                    out.insert(Key::Int(next), v.clone());
                    next += 1;
                }
                Key::String(_) => out.insert(k.clone(), v.clone()),
            }
        }
    }
    out
}

fn wp_error_object(code: &str, message: String, status: i64) -> Value {
    let mut data = PhpArray::new();
    data.insert(key("status"), Value::Int(status));
    let mut props = PhpArray::new();
    props.insert(key("code"), text(code));
    props.insert(key("message"), Value::String(message.into_bytes()));
    props.insert(key("data"), Value::Array(data));
    Value::Object {
        class: "WP_Error".into(),
        properties: props,
    }
}

fn not_implemented_error(method: &str) -> Value {
    wp_error_object(
        "invalid-method",
        format!(
            "Method 'WP_REST_Controller::{method}' not implemented. Must be overridden in subclass."
        ),
        405,
    )
}

fn is_wp_error(value: &Value) -> bool {
    matches!(value, Value::Object { class, .. } if class == "WP_Error")
}

fn php_trim_ascii(bytes: &[u8]) -> Vec<u8> {
    let is_ws = |b: &u8| matches!(*b, b' ' | b'\t' | b'\n' | b'\r' | 0x00 | 0x0B);
    let start = bytes.iter().position(|b| !is_ws(b)).unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|b| !is_ws(b))
        .map_or(start, |i| i + 1);
    bytes[start..end.max(start)].to_vec()
}

fn strict_contains(haystack: &[Value], needle: &Value) -> bool {
    haystack.iter().any(|item| item == needle)
}

/// Port of `WP_REST_Controller` from
/// `wp-includes/rest-api/endpoints/class-wp-rest-controller.php`.
#[derive(Clone, Debug)]
pub struct WpRestController {
    pub namespace: Value,
    pub rest_base: Value,
    pub schema: Option<PhpArray>,
    /// Base item schema returned by a subclass's `get_item_schema()` before
    /// `add_additional_fields_schema()` is applied (empty on the abstract base class).
    pub base_schema: PhpArray,
}

impl Default for WpRestController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestController {
    pub fn new() -> Self {
        Self {
            namespace: Value::Null,
            rest_base: Value::Null,
            schema: None,
            base_schema: PhpArray::new(),
        }
    }

    /// `WP_REST_Controller::register_routes()`.
    pub fn register_routes<C: HookContext>(&self, ctx: &mut C) {
        doing_it_wrong(
            ctx,
            b"WP_REST_Controller::register_routes",
            b"Method 'WP_REST_Controller::register_routes' must be overridden.",
            b"4.7.0",
            false,
        );
    }

    /// `WP_REST_Controller::get_items_permissions_check( $request )`.
    pub fn get_items_permissions_check(&self, _request: &WpRestRequest) -> Value {
        not_implemented_error("get_items_permissions_check")
    }

    /// `WP_REST_Controller::get_items( $request )`.
    pub fn get_items(&self, _request: &WpRestRequest) -> Value {
        not_implemented_error("get_items")
    }

    /// `WP_REST_Controller::get_item_permissions_check( $request )`.
    pub fn get_item_permissions_check(&self, _request: &WpRestRequest) -> Value {
        not_implemented_error("get_item_permissions_check")
    }

    /// `WP_REST_Controller::get_item( $request )`.
    pub fn get_item(&self, _request: &WpRestRequest) -> Value {
        not_implemented_error("get_item")
    }

    /// `WP_REST_Controller::create_item_permissions_check( $request )`.
    pub fn create_item_permissions_check(&self, _request: &WpRestRequest) -> Value {
        not_implemented_error("create_item_permissions_check")
    }

    /// `WP_REST_Controller::create_item( $request )`.
    pub fn create_item(&self, _request: &WpRestRequest) -> Value {
        not_implemented_error("create_item")
    }

    /// `WP_REST_Controller::update_item_permissions_check( $request )`.
    pub fn update_item_permissions_check(&self, _request: &WpRestRequest) -> Value {
        not_implemented_error("update_item_permissions_check")
    }

    /// `WP_REST_Controller::update_item( $request )`.
    pub fn update_item(&self, _request: &WpRestRequest) -> Value {
        not_implemented_error("update_item")
    }

    /// `WP_REST_Controller::delete_item_permissions_check( $request )`.
    pub fn delete_item_permissions_check(&self, _request: &WpRestRequest) -> Value {
        not_implemented_error("delete_item_permissions_check")
    }

    /// `WP_REST_Controller::delete_item( $request )`.
    pub fn delete_item(&self, _request: &WpRestRequest) -> Value {
        not_implemented_error("delete_item")
    }

    /// `WP_REST_Controller::prepare_item_for_database( $request )`.
    pub fn prepare_item_for_database(&self, _request: &WpRestRequest) -> Value {
        not_implemented_error("prepare_item_for_database")
    }

    /// `WP_REST_Controller::prepare_item_for_response( $item, $request )`.
    pub fn prepare_item_for_response(&self, _item: &Value, _request: &WpRestRequest) -> Value {
        not_implemented_error("prepare_item_for_response")
    }

    /// `WP_REST_Controller::prepare_response_for_collection( $response )`.
    pub fn prepare_response_for_collection<C: HookContext>(
        &self,
        ctx: &mut C,
        response: &WpRestResponse,
    ) -> PhpArray {
        let mut data = match response.get_data() {
            Value::Array(a) => a.clone(),
            Value::Null => PhpArray::new(),
            other => {
                let mut a = PhpArray::new();
                a.insert(Key::Int(0), other.clone());
                a
            }
        };
        let links = RestServerRegistry::get_compact_response_links(ctx, response);
        if links.iter().next().is_some() {
            data.insert(key("_links"), Value::Array(links));
        }
        data
    }

    /// `WP_REST_Controller::filter_response_by_context( $response_data, $context )`.
    pub fn filter_response_by_context<C: EscapeContext + UrlContext>(
        &self,
        ctx: &mut C,
        response_data: &Value,
        context: &[u8],
        wp_rest_additional_fields: &PhpArray,
    ) -> Value {
        let schema = self.get_item_schema(wp_rest_additional_fields);
        rest_filter_response_by_context(ctx, response_data, &schema, context)
    }

    /// `WP_REST_Controller::get_item_schema()`.
    pub fn get_item_schema(&self, wp_rest_additional_fields: &PhpArray) -> PhpArray {
        self.add_additional_fields_schema(self.base_schema.clone(), wp_rest_additional_fields)
    }

    /// `WP_REST_Controller::get_public_item_schema()`.
    pub fn get_public_item_schema(&self, wp_rest_additional_fields: &PhpArray) -> PhpArray {
        let mut schema = self.get_item_schema(wp_rest_additional_fields);
        if let Some(Value::Array(props)) = schema.get_bytes(b"properties").cloned()
            && props.iter().next().is_some()
        {
            let mut updated = PhpArray::new();
            for (k, v) in props.iter() {
                let next_v = match v {
                    Value::Array(p) => {
                        let mut p = p.clone();
                        p.remove(&key("arg_options"));
                        Value::Array(p)
                    }
                    other => other.clone(),
                };
                updated.insert(k.clone(), next_v);
            }
            schema.insert(key("properties"), Value::Array(updated));
        }
        schema
    }

    /// `WP_REST_Controller::get_collection_params()`.
    pub fn get_collection_params(&self, wp_rest_additional_fields: &PhpArray) -> PhpArray {
        let mut params = PhpArray::new();
        params.insert(
            key("context"),
            Value::Array(self.get_context_param(&PhpArray::new(), wp_rest_additional_fields)),
        );

        let mut page = PhpArray::new();
        page.insert(key("description"), text("Current page of the collection."));
        page.insert(key("type"), text("integer"));
        page.insert(key("default"), Value::Int(1));
        page.insert(key("sanitize_callback"), text("absint"));
        page.insert(key("validate_callback"), text("rest_validate_request_arg"));
        page.insert(key("minimum"), Value::Int(1));
        params.insert(key("page"), Value::Array(page));

        let mut per_page = PhpArray::new();
        per_page.insert(
            key("description"),
            text("Maximum number of items to be returned in result set."),
        );
        per_page.insert(key("type"), text("integer"));
        per_page.insert(key("default"), Value::Int(10));
        per_page.insert(key("minimum"), Value::Int(1));
        per_page.insert(key("maximum"), Value::Int(100));
        per_page.insert(key("sanitize_callback"), text("absint"));
        per_page.insert(key("validate_callback"), text("rest_validate_request_arg"));
        params.insert(key("per_page"), Value::Array(per_page));

        let mut search = PhpArray::new();
        search.insert(
            key("description"),
            text("Limit results to those matching a string."),
        );
        search.insert(key("type"), text("string"));
        search.insert(key("sanitize_callback"), text("sanitize_text_field"));
        search.insert(key("validate_callback"), text("rest_validate_request_arg"));
        params.insert(key("search"), Value::Array(search));

        params
    }

    /// `WP_REST_Controller::get_context_param( $args = array() )`.
    pub fn get_context_param(
        &self,
        args: &PhpArray,
        wp_rest_additional_fields: &PhpArray,
    ) -> PhpArray {
        let mut param_details = PhpArray::new();
        param_details.insert(
            key("description"),
            text("Scope under which the request is made; determines fields present in response."),
        );
        param_details.insert(key("type"), text("string"));
        param_details.insert(key("sanitize_callback"), text("sanitize_key"));
        param_details.insert(key("validate_callback"), text("rest_validate_request_arg"));

        let schema = self.get_item_schema(wp_rest_additional_fields);
        let Some(Value::Array(props)) = schema.get_bytes(b"properties") else {
            return array_merge(&param_details, args);
        };
        if props.iter().next().is_none() {
            return array_merge(&param_details, args);
        }

        let mut contexts: Vec<Value> = Vec::new();
        for (_, attributes) in props.iter() {
            if let Value::Array(attrs) = attributes
                && let Some(Value::Array(ctxs)) = attrs.get_bytes(b"context")
                && ctxs.iter().next().is_some()
            {
                for (_, c) in ctxs.iter() {
                    contexts.push(c.clone());
                }
            }
        }

        if !contexts.is_empty() {
            // PHP array_unique() uses SORT_STRING comparison; rsort() sorts descending.
            let mut seen: Vec<Vec<u8>> = Vec::new();
            let mut unique: Vec<Value> = Vec::new();
            for c in contexts {
                let s = c.to_string_bytes();
                if !seen.contains(&s) {
                    seen.push(s);
                    unique.push(c);
                }
            }
            unique.sort_by_key(|a| std::cmp::Reverse(a.to_string_bytes()));
            let mut enum_arr = PhpArray::new();
            for (i, c) in unique.into_iter().enumerate() {
                enum_arr.insert(Key::Int(i as i64), c);
            }
            param_details.insert(key("enum"), Value::Array(enum_arr));
        }

        array_merge(&param_details, args)
    }

    /// `WP_REST_Controller::add_additional_fields_to_object( $response_data, $request )`.
    pub fn add_additional_fields_to_object<C: EscapeContext, F>(
        &self,
        ctx: &mut C,
        mut response_data: PhpArray,
        request: &mut WpRestRequest,
        wp_rest_additional_fields: &PhpArray,
        mut invoke_get_callback: F,
    ) -> PhpArray
    where
        F: FnMut(&Value, &PhpArray, &[u8], &WpRestRequest, &Value) -> Value,
    {
        let additional_fields = self.get_additional_fields(None, wp_rest_additional_fields);
        let requested_fields: Vec<Vec<u8>> = self
            .get_fields_for_response(ctx, request, wp_rest_additional_fields)
            .iter()
            .map(|(_, v)| v.to_string_bytes())
            .collect();
        let object_type = self.get_object_type(wp_rest_additional_fields);

        for (field_name, field_options) in additional_fields.iter() {
            let Value::Array(opts) = field_options else {
                continue;
            };
            let Some(get_cb) = opts.get_bytes(b"get_callback").filter(|v| truthy(v)) else {
                continue;
            };
            let field_bytes = match field_name {
                Key::Int(n) => n.to_string().into_bytes(),
                Key::String(s) => s.clone(),
            };
            if !rest_is_field_included(&field_bytes, &requested_fields) {
                continue;
            }
            let val =
                invoke_get_callback(get_cb, &response_data, &field_bytes, request, &object_type);
            response_data.insert(field_name.clone(), val);
        }

        response_data
    }

    /// `WP_REST_Controller::update_additional_fields_for_object( $data_object, $request )`.
    pub fn update_additional_fields_for_object<C: EscapeContext, F>(
        &self,
        ctx: &mut C,
        data_object: &Value,
        request: &mut WpRestRequest,
        wp_rest_additional_fields: &PhpArray,
        mut invoke_update_callback: F,
    ) -> Value
    where
        F: FnMut(&Value, &Value, &Value, &[u8], &WpRestRequest, &Value) -> Value,
    {
        let additional_fields = self.get_additional_fields(None, wp_rest_additional_fields);
        let object_type = self.get_object_type(wp_rest_additional_fields);

        for (field_name, field_options) in additional_fields.iter() {
            let Value::Array(opts) = field_options else {
                continue;
            };
            let Some(update_cb) = opts.get_bytes(b"update_callback").filter(|v| truthy(v)) else {
                continue;
            };
            let field_bytes = match field_name {
                Key::Int(n) => n.to_string().into_bytes(),
                Key::String(s) => s.clone(),
            };
            let field_val = Value::String(field_bytes.clone());
            if !request.offset_exists(ctx, &field_val) {
                continue;
            }
            let param_val = request.get_param(ctx, &field_val);
            let result = invoke_update_callback(
                update_cb,
                &param_val,
                data_object,
                &field_bytes,
                request,
                &object_type,
            );
            if is_wp_error(&result) {
                return result;
            }
        }

        Value::Bool(true)
    }

    /// `WP_REST_Controller::add_additional_fields_schema( $schema )`.
    pub fn add_additional_fields_schema(
        &self,
        mut schema: PhpArray,
        wp_rest_additional_fields: &PhpArray,
    ) -> PhpArray {
        let Some(title) = schema.get_bytes(b"title").filter(|v| truthy(v)).cloned() else {
            return schema;
        };
        let additional_fields = self.get_additional_fields(Some(&title), wp_rest_additional_fields);
        for (field_name, field_options) in additional_fields.iter() {
            let Value::Array(opts) = field_options else {
                continue;
            };
            let Some(field_schema) = opts.get_bytes(b"schema").filter(|v| truthy(v)) else {
                continue;
            };
            let mut props = match schema.get_bytes(b"properties") {
                Some(Value::Array(p)) => p.clone(),
                _ => PhpArray::new(),
            };
            props.insert(field_name.clone(), field_schema.clone());
            schema.insert(key("properties"), Value::Array(props));
        }
        schema
    }

    /// `WP_REST_Controller::get_additional_fields( $object_type = null )`.
    pub fn get_additional_fields(
        &self,
        object_type: Option<&Value>,
        wp_rest_additional_fields: &PhpArray,
    ) -> PhpArray {
        let resolved = match object_type.filter(|v| truthy(v)) {
            Some(ot) => ot.clone(),
            None => self.get_object_type(wp_rest_additional_fields),
        };
        if !truthy(&resolved) {
            return PhpArray::new();
        }
        if wp_rest_additional_fields.iter().next().is_none() {
            return PhpArray::new();
        }
        match wp_rest_additional_fields.get(&array_key(&resolved)) {
            Some(Value::Array(fields)) => fields.clone(),
            _ => PhpArray::new(),
        }
    }

    /// `WP_REST_Controller::get_object_type()`.
    pub fn get_object_type(&self, wp_rest_additional_fields: &PhpArray) -> Value {
        let schema = self.get_item_schema(wp_rest_additional_fields);
        if schema.iter().next().is_none() {
            return Value::Null;
        }
        match schema.get_bytes(b"title") {
            Some(v) if !matches!(v, Value::Null) => v.clone(),
            _ => Value::Null,
        }
    }

    /// `WP_REST_Controller::get_fields_for_response( $request )`.
    pub fn get_fields_for_response<C: EscapeContext>(
        &self,
        ctx: &mut C,
        request: &mut WpRestRequest,
        wp_rest_additional_fields: &PhpArray,
    ) -> PhpArray {
        let schema = self.get_item_schema(wp_rest_additional_fields);
        let mut properties = match schema.get_bytes(b"properties") {
            Some(Value::Array(p)) => p.clone(),
            _ => PhpArray::new(),
        };

        let additional_fields = self.get_additional_fields(None, wp_rest_additional_fields);
        for (field_name, field_options) in additional_fields.iter() {
            if let Value::Array(opts) = field_options
                && matches!(opts.get_bytes(b"schema"), None | Some(Value::Null))
            {
                properties.insert(field_name.clone(), field_options.clone());
            }
        }

        let context = request.get_param(ctx, &text("context"));
        if truthy(&context) {
            let mut filtered = PhpArray::new();
            for (name, options) in properties.iter() {
                let keep = match options {
                    Value::Array(opts) => match opts.get_bytes(b"context") {
                        Some(Value::Array(ctxs)) if ctxs.iter().next().is_some() => {
                            ctxs.iter().any(|(_, c)| c == &context)
                        }
                        _ => true,
                    },
                    _ => true,
                };
                if keep {
                    filtered.insert(name.clone(), options.clone());
                }
            }
            properties = filtered;
        }

        let mut fields_vec: Vec<Value> = properties
            .iter()
            .map(|(k, _)| match k {
                Key::Int(n) => Value::Int(*n),
                Key::String(s) => Value::String(s.clone()),
            })
            .collect();
        fields_vec.push(text("_links"));
        if request.has_param(ctx, &text("_embed")) {
            fields_vec.push(text("_embedded"));
        }

        // PHP array_unique() preserves original keys and compares via string representation.
        let mut fields_arr = PhpArray::new();
        let mut seen: Vec<Vec<u8>> = Vec::new();
        let mut unique_vals: Vec<Value> = Vec::new();
        for (idx, v) in fields_vec.into_iter().enumerate() {
            let s = v.to_string_bytes();
            if !seen.contains(&s) {
                seen.push(s);
                unique_vals.push(v.clone());
                fields_arr.insert(Key::Int(idx as i64), v);
            }
        }

        if !request.offset_exists(ctx, &text("_fields")) {
            return fields_arr;
        }

        let raw_fields = request.get_param(ctx, &text("_fields"));
        let parsed = wp_parse_list(&raw_fields);
        if parsed.iter().next().is_none() {
            return fields_arr;
        }

        let mut requested_fields: Vec<Value> = parsed
            .iter()
            .map(|(_, v)| Value::String(php_trim_ascii(&v.to_string_bytes())))
            .collect();

        if strict_contains(&unique_vals, &text("id")) {
            requested_fields.push(text("id"));
        }

        let mut response_fields = PhpArray::new();
        let mut out_idx = 0i64;
        for field in requested_fields {
            if strict_contains(&unique_vals, &field) {
                response_fields.insert(Key::Int(out_idx), field);
                out_idx += 1;
                continue;
            }
            let bytes = field.to_string_bytes();
            let top = bytes.split(|b| *b == b'.').next().unwrap_or(&[]);
            if strict_contains(&unique_vals, &Value::String(top.to_vec())) {
                response_fields.insert(Key::Int(out_idx), field);
                out_idx += 1;
            }
        }

        response_fields
    }

    /// `WP_REST_Controller::get_endpoint_args_for_item_schema( $method = WP_REST_Server::CREATABLE )`.
    pub fn get_endpoint_args_for_item_schema(
        &self,
        method: &[u8],
        wp_rest_additional_fields: &PhpArray,
    ) -> PhpArray {
        let schema = self.get_item_schema(wp_rest_additional_fields);
        rest_get_endpoint_args_for_schema(&schema, method == b"POST")
    }

    /// `WP_REST_Controller::sanitize_slug( $slug )`.
    pub fn sanitize_slug<C: HookContext>(&self, ctx: &mut C, slug: &[u8]) -> Vec<u8> {
        sanitize_title::<C, ()>(ctx, slug, b"").unwrap_or_default()
    }
}
