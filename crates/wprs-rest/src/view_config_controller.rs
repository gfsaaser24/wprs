//! Port of `WP_REST_View_Config_Controller` from pinned
//! `wp-includes/rest-api/endpoints/class-wp-rest-view-config-controller.php`.

use crate::controller::WpRestController;
use crate::request::WpRestRequest;
use crate::response::WpRestResponse;
use crate::search_controller::RestOutcome;
use crate::server_registry::{RestServerRegistry, register_rest_route};
use wprs_formatting::escaping::EscapeContext;
use wprs_formatting::url::UrlContext;
use wprs_php::{Key, PhpArray, Value};

/// `WP_View_Config_Data::LATEST_VERSION`.
pub const VIEW_CONFIG_LATEST_VERSION: i64 = 1;

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn list_of_strs(items: &[&str]) -> Value {
    let mut arr = PhpArray::new();
    for (i, item) in items.iter().enumerate() {
        arr.insert(Key::Int(i as i64), text(item));
    }
    Value::Array(arr)
}

fn assoc(entries: Vec<(&str, Value)>) -> PhpArray {
    let mut arr = PhpArray::new();
    for (k, v) in entries {
        arr.insert(key(k), v);
    }
    arr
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

fn array_merge3(a: &PhpArray, b: &PhpArray, c: &PhpArray) -> PhpArray {
    let ab = array_merge(a, b);
    array_merge(&ab, c)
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

fn value_as_type_list(value: Option<&Value>) -> Vec<Value> {
    match value {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(arr)) => arr.iter().map(|(_, v)| v.clone()).collect(),
        Some(other) => vec![other.clone()],
    }
}

fn empty_stdclass() -> Value {
    Value::Object {
        class: "stdClass".into(),
        properties: PhpArray::new(),
    }
}

/// Host context required by [`WpRestViewConfigController`].
pub trait RestViewConfigContext: EscapeContext + UrlContext {
    /// `$wp_rest_additional_fields`.
    fn additional_fields(&self) -> &PhpArray;

    /// `did_action( 'rest_api_init' ) > 0`.
    fn rest_api_init_done(&self) -> bool {
        true
    }

    /// Whether the current user is logged in (for `rest_authorization_required_code()`).
    fn is_user_logged_in(&self) -> bool;

    /// `current_user_can( $capability )`.
    fn current_user_can(&self, cap: &str) -> bool;

    /// `get_post_type_object( $name )`: returns `(show_in_rest, edit_posts_cap)` when registered.
    fn post_type_view_config_cap(&self, name: &str) -> Option<(bool, String)>;

    /// `get_taxonomy( $name )`: returns `(show_in_rest, manage_terms_cap)` when registered.
    fn taxonomy_view_config_cap(&self, name: &str) -> Option<(bool, String)>;

    /// `wp_get_entity_view_config( $kind, $name )`.
    fn get_entity_view_config(&mut self, kind: &str, name: &str) -> PhpArray;
}

/// Port of `WP_REST_View_Config_Controller`.
#[derive(Clone, Debug)]
pub struct WpRestViewConfigController {
    pub base: WpRestController,
}

impl Default for WpRestViewConfigController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestViewConfigController {
    /// `WP_REST_View_Config_Controller::__construct()`.
    pub fn new() -> Self {
        let mut base = WpRestController::new();
        base.namespace = text("wp/v2");
        base.rest_base = text("view-config");
        let ctrl = Self { base };
        let schema = ctrl.build_base_schema();
        let mut ctrl = ctrl;
        ctrl.base.base_schema = schema;
        ctrl
    }

    fn auth_required_code<C: RestViewConfigContext>(ctx: &C) -> i64 {
        if ctx.is_user_logged_in() { 403 } else { 401 }
    }

    /// `WP_REST_View_Config_Controller::register_routes()`.
    pub fn register_routes<C: RestViewConfigContext>(
        &mut self,
        ctx: &mut C,
        server: &mut RestServerRegistry,
    ) {
        let init_done = ctx.rest_api_init_done();
        let base_path =
            Value::String([b"/".as_slice(), &self.base.rest_base.to_string_bytes()].concat());

        let kind_arg = assoc(vec![
            ("description", text("Entity kind.")),
            ("type", text("string")),
            ("required", Value::Bool(true)),
        ]);
        let name_arg = assoc(vec![
            ("description", text("Entity name.")),
            ("type", text("string")),
            ("required", Value::Bool(true)),
        ]);
        let args = assoc(vec![
            ("kind", Value::Array(kind_arg)),
            ("name", Value::Array(name_arg)),
        ]);

        let endpoint = assoc(vec![
            ("methods", text("GET")),
            (
                "callback",
                instance_callable("WP_REST_View_Config_Controller", "get_items"),
            ),
            (
                "permission_callback",
                instance_callable(
                    "WP_REST_View_Config_Controller",
                    "get_items_permissions_check",
                ),
            ),
            ("args", Value::Array(args)),
        ]);

        let mut route_args = PhpArray::new();
        route_args.insert(Key::Int(0), Value::Array(endpoint));
        route_args.insert(
            key("schema"),
            instance_callable("WP_REST_View_Config_Controller", "get_public_item_schema"),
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

    /// `WP_REST_View_Config_Controller::get_items_permissions_check( $request )`.
    pub fn get_items_permissions_check<C: RestViewConfigContext>(
        &self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> Value {
        let kind = request.get_param(ctx, &text("kind"));
        let name = request.get_param(ctx, &text("name"));

        let Some(capability) = self.get_required_capability(ctx, &kind, &name) else {
            return wp_error_object(
                "rest_view_config_invalid_entity",
                "Invalid entity kind or name.",
                404,
            );
        };

        if !ctx.current_user_can(&capability) {
            return wp_error_object(
                "rest_cannot_read",
                "Sorry, you are not allowed to read view config.",
                Self::auth_required_code(ctx),
            );
        }

        Value::Bool(true)
    }

    /// `WP_REST_View_Config_Controller::get_required_capability( $kind, $name )`.
    pub fn get_required_capability<C: RestViewConfigContext>(
        &self,
        ctx: &C,
        kind: &Value,
        name: &Value,
    ) -> Option<String> {
        let kind_str = match kind {
            Value::Null => String::new(),
            other => String::from_utf8_lossy(&other.to_string_bytes()).into_owned(),
        };
        let name_str = match name {
            Value::Null => String::new(),
            other => String::from_utf8_lossy(&other.to_string_bytes()).into_owned(),
        };

        match kind_str.as_str() {
            "postType" => {
                if let Some((show_in_rest, cap)) = ctx.post_type_view_config_cap(&name_str)
                    && show_in_rest
                {
                    return Some(cap);
                }
                None
            }
            "taxonomy" => {
                if let Some((show_in_rest, cap)) = ctx.taxonomy_view_config_cap(&name_str)
                    && show_in_rest
                {
                    return Some(cap);
                }
                None
            }
            "root" => Some("manage_options".to_string()),
            _ => Some("edit_posts".to_string()),
        }
    }

    /// `WP_REST_View_Config_Controller::get_items( $request )`.
    pub fn get_items<C: RestViewConfigContext>(
        &mut self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> RestOutcome {
        let kind_val = request.get_param(ctx, &text("kind"));
        let name_val = request.get_param(ctx, &text("name"));
        let kind_str = String::from_utf8_lossy(&kind_val.to_string_bytes()).into_owned();
        let name_str = String::from_utf8_lossy(&name_val.to_string_bytes()).into_owned();

        let config = ctx.get_entity_view_config(&kind_str, &name_str);
        let schema = self.get_item_schema(ctx);
        let props = match schema.get(&key("properties")) {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };

        let get_cfg =
            |field: &str| -> Value { config.get(&key(field)).cloned().unwrap_or(Value::Null) };
        let get_schema =
            |field: &str| -> Value { props.get(&key(field)).cloned().unwrap_or(Value::Null) };

        let response = assoc(vec![
            ("kind", kind_val),
            ("name", name_val),
            ("version", Value::Int(VIEW_CONFIG_LATEST_VERSION)),
            (
                "default_view",
                self.cast_empty_objects(get_cfg("default_view"), &get_schema("default_view")),
            ),
            (
                "default_layouts",
                self.cast_empty_objects(get_cfg("default_layouts"), &get_schema("default_layouts")),
            ),
            (
                "view_list",
                self.cast_empty_objects(get_cfg("view_list"), &get_schema("view_list")),
            ),
            (
                "form",
                self.cast_empty_objects(get_cfg("form"), &get_schema("form")),
            ),
        ]);

        RestOutcome::Response(WpRestResponse::new(
            Value::Array(response),
            &Value::Int(200),
            Value::Array(PhpArray::new()),
        ))
    }

    /// `WP_REST_View_Config_Controller::cast_empty_objects( $value, $schema )`.
    pub fn cast_empty_objects(&self, value: Value, schema: &Value) -> Value {
        let Value::Array(mut arr) = value else {
            return value;
        };
        let Value::Array(schema_arr) = schema else {
            return Value::Array(arr);
        };

        let one_of = schema_arr
            .get(&key("oneOf"))
            .filter(|v| !matches!(v, Value::Null));
        let any_of = schema_arr
            .get(&key("anyOf"))
            .filter(|v| !matches!(v, Value::Null));
        if one_of.is_some() || any_of.is_some() {
            if arr.iter().next().is_none()
                && let Some(Value::Array(branches)) = one_of.or(any_of)
            {
                for (_, branch) in branches.iter() {
                    if let Value::Array(branch_arr) = branch {
                        let types = value_as_type_list(branch_arr.get(&key("type")));
                        if types.iter().any(|t| *t == text("object")) {
                            return empty_stdclass();
                        }
                    }
                }
            }
            return Value::Array(arr);
        }

        let types = value_as_type_list(schema_arr.get(&key("type")));

        if types.iter().any(|t| *t == text("array"))
            && let Some(items_schema) = schema_arr
                .get(&key("items"))
                .filter(|v| !matches!(v, Value::Null))
        {
            let mut out = PhpArray::new();
            for (index, item) in arr.iter() {
                out.insert(
                    index.clone(),
                    self.cast_empty_objects(item.clone(), items_schema),
                );
            }
            return Value::Array(out);
        }

        if types.iter().any(|t| *t == text("object")) {
            let props_arr = match schema_arr.get(&key("properties")) {
                Some(Value::Array(p)) => Some(p),
                _ => None,
            };
            if let Some(properties) = props_arr {
                for (prop_key, prop_schema) in properties.iter() {
                    if let Some(existing) = arr.get(prop_key).cloned() {
                        let cast = self.cast_empty_objects(existing, prop_schema);
                        arr.insert(prop_key.clone(), cast);
                    }
                }
            }
            if let Some(addl @ Value::Array(_)) = schema_arr.get(&key("additionalProperties")) {
                let keys: Vec<(Key, Value)> =
                    arr.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                for (k, item) in keys {
                    let in_props = props_arr
                        .is_some_and(|p| p.get(&k).is_some_and(|v| !matches!(v, Value::Null)));
                    if in_props {
                        continue;
                    }
                    let cast = self.cast_empty_objects(item, addl);
                    arr.insert(k, cast);
                }
            }

            if arr.iter().next().is_none() {
                return empty_stdclass();
            }
        }

        Value::Array(arr)
    }

    fn build_base_schema(&self) -> PhpArray {
        let view_base_properties = self.get_view_base_schema();

        let default_view_props = array_merge(
            &assoc(vec![
                ("type", Value::Array(assoc(vec![("type", text("string"))]))),
                ("layout", Value::Array(self.get_combined_layout_schema())),
            ]),
            &view_base_properties,
        );

        let table_layout = self.get_table_layout_schema();
        let list_layout = self.get_list_layout_schema();
        let grid_layout = self.get_grid_layout_schema();

        let make_layout_entry = |layout_schema: &PhpArray| -> Value {
            Value::Array(assoc(vec![
                ("type", text("object")),
                (
                    "properties",
                    Value::Array(array_merge(
                        &view_base_properties,
                        &assoc(vec![("layout", Value::Array(layout_schema.clone()))]),
                    )),
                ),
            ]))
        };

        let default_layouts_props = assoc(vec![
            ("table", make_layout_entry(&table_layout)),
            ("list", make_layout_entry(&list_layout)),
            ("grid", make_layout_entry(&grid_layout)),
            ("activity", make_layout_entry(&list_layout)),
            ("pickerGrid", make_layout_entry(&grid_layout)),
            ("pickerTable", make_layout_entry(&table_layout)),
        ]);

        let view_list_item_view_props = array_merge(
            &assoc(vec![
                ("type", Value::Array(assoc(vec![("type", text("string"))]))),
                ("layout", Value::Array(self.get_combined_layout_schema())),
            ]),
            &view_base_properties,
        );

        let view_list_items = assoc(vec![
            ("type", text("object")),
            (
                "properties",
                Value::Array(assoc(vec![
                    ("title", Value::Array(assoc(vec![("type", text("string"))]))),
                    ("slug", Value::Array(assoc(vec![("type", text("string"))]))),
                    (
                        "view",
                        Value::Array(assoc(vec![
                            ("type", text("object")),
                            ("properties", Value::Array(view_list_item_view_props)),
                        ])),
                    ),
                ])),
            ),
        ]);

        let properties = assoc(vec![
            (
                "kind",
                Value::Array(assoc(vec![
                    ("description", text("Entity kind.")),
                    ("type", text("string")),
                    ("readonly", Value::Bool(true)),
                ])),
            ),
            (
                "name",
                Value::Array(assoc(vec![
                    ("description", text("Entity name.")),
                    ("type", text("string")),
                    ("readonly", Value::Bool(true)),
                ])),
            ),
            (
                "version",
                Value::Array(assoc(vec![
                    (
                        "description",
                        text("The schema version of the configuration."),
                    ),
                    ("type", text("integer")),
                    ("readonly", Value::Bool(true)),
                ])),
            ),
            (
                "default_view",
                Value::Array(assoc(vec![
                    ("description", text("Default view configuration.")),
                    ("type", text("object")),
                    ("readonly", Value::Bool(true)),
                    ("properties", Value::Array(default_view_props)),
                ])),
            ),
            (
                "default_layouts",
                Value::Array(assoc(vec![
                    ("description", text("Default layout configurations.")),
                    ("type", text("object")),
                    ("readonly", Value::Bool(true)),
                    ("properties", Value::Array(default_layouts_props)),
                ])),
            ),
            (
                "view_list",
                Value::Array(assoc(vec![
                    ("description", text("List of default views.")),
                    ("type", text("array")),
                    ("readonly", Value::Bool(true)),
                    ("items", Value::Array(view_list_items)),
                ])),
            ),
            (
                "form",
                Value::Array(assoc(vec![
                    ("description", text("Default form configuration.")),
                    ("type", text("object")),
                    ("readonly", Value::Bool(true)),
                    ("properties", Value::Array(self.get_form_schema())),
                ])),
            ),
        ]);

        assoc(vec![
            ("$schema", text("http://json-schema.org/draft-04/schema#")),
            ("title", text("view-config")),
            ("type", text("object")),
            ("properties", Value::Array(properties)),
        ])
    }

    /// `WP_REST_View_Config_Controller::get_item_schema()`.
    pub fn get_item_schema<C: RestViewConfigContext>(&mut self, ctx: &C) -> PhpArray {
        let additional = ctx.additional_fields();
        if let Some(cached) = self.base.schema.clone() {
            return self.base.add_additional_fields_schema(cached, additional);
        }
        let schema = self.build_base_schema();
        self.base.base_schema = schema.clone();
        self.base.schema = Some(schema.clone());
        self.base.add_additional_fields_schema(schema, additional)
    }

    /// `WP_REST_View_Config_Controller::get_public_item_schema()`.
    pub fn get_public_item_schema<C: RestViewConfigContext>(&mut self, ctx: &C) -> PhpArray {
        let _ = self.get_item_schema(ctx);
        self.base.get_public_item_schema(ctx.additional_fields())
    }

    /// `WP_REST_View_Config_Controller::get_view_base_schema()`.
    pub fn get_view_base_schema(&self) -> PhpArray {
        let filter_item_props = assoc(vec![
            ("field", Value::Array(assoc(vec![("type", text("string"))]))),
            (
                "operator",
                Value::Array(assoc(vec![
                    ("type", text("string")),
                    (
                        "enum",
                        list_of_strs(&[
                            "is",
                            "isNot",
                            "isAny",
                            "isNone",
                            "isAll",
                            "isNotAll",
                            "lessThan",
                            "greaterThan",
                            "lessThanOrEqual",
                            "greaterThanOrEqual",
                            "before",
                            "after",
                        ]),
                    ),
                ])),
            ),
            ("value", Value::Array(PhpArray::new())),
            (
                "isLocked",
                Value::Array(assoc(vec![("type", text("boolean"))])),
            ),
        ]);

        let sort_props = assoc(vec![
            ("field", Value::Array(assoc(vec![("type", text("string"))]))),
            (
                "direction",
                Value::Array(assoc(vec![
                    ("type", text("string")),
                    ("enum", list_of_strs(&["asc", "desc"])),
                ])),
            ),
        ]);

        let group_by_props = assoc(vec![
            ("field", Value::Array(assoc(vec![("type", text("string"))]))),
            (
                "direction",
                Value::Array(assoc(vec![
                    ("type", text("string")),
                    ("enum", list_of_strs(&["asc", "desc"])),
                ])),
            ),
            (
                "showLabel",
                Value::Array(assoc(vec![
                    ("type", text("boolean")),
                    ("default", Value::Bool(true)),
                ])),
            ),
        ]);

        assoc(vec![
            (
                "filters",
                Value::Array(assoc(vec![
                    ("type", text("array")),
                    (
                        "items",
                        Value::Array(assoc(vec![
                            ("type", text("object")),
                            ("properties", Value::Array(filter_item_props)),
                        ])),
                    ),
                ])),
            ),
            (
                "sort",
                Value::Array(assoc(vec![
                    ("type", text("object")),
                    ("properties", Value::Array(sort_props)),
                ])),
            ),
            (
                "perPage",
                Value::Array(assoc(vec![("type", text("integer"))])),
            ),
            (
                "fields",
                Value::Array(assoc(vec![
                    ("type", text("array")),
                    ("items", Value::Array(assoc(vec![("type", text("string"))]))),
                ])),
            ),
            (
                "titleField",
                Value::Array(assoc(vec![("type", text("string"))])),
            ),
            (
                "mediaField",
                Value::Array(assoc(vec![("type", text("string"))])),
            ),
            (
                "descriptionField",
                Value::Array(assoc(vec![("type", text("string"))])),
            ),
            (
                "showTitle",
                Value::Array(assoc(vec![("type", text("boolean"))])),
            ),
            (
                "showMedia",
                Value::Array(assoc(vec![("type", text("boolean"))])),
            ),
            (
                "showDescription",
                Value::Array(assoc(vec![("type", text("boolean"))])),
            ),
            (
                "showLevels",
                Value::Array(assoc(vec![("type", text("boolean"))])),
            ),
            (
                "groupBy",
                Value::Array(assoc(vec![
                    ("type", text("object")),
                    ("properties", Value::Array(group_by_props)),
                ])),
            ),
            (
                "infiniteScrollEnabled",
                Value::Array(assoc(vec![("type", text("boolean"))])),
            ),
        ])
    }

    /// `WP_REST_View_Config_Controller::get_column_style_schema()`.
    pub fn get_column_style_schema(&self) -> PhpArray {
        let str_or_num = list_of_strs(&["string", "number"]);
        assoc(vec![
            ("type", text("object")),
            (
                "properties",
                Value::Array(assoc(vec![
                    (
                        "width",
                        Value::Array(assoc(vec![("type", str_or_num.clone())])),
                    ),
                    (
                        "maxWidth",
                        Value::Array(assoc(vec![("type", str_or_num.clone())])),
                    ),
                    ("minWidth", Value::Array(assoc(vec![("type", str_or_num)]))),
                    (
                        "align",
                        Value::Array(assoc(vec![
                            ("type", text("string")),
                            ("enum", list_of_strs(&["start", "center", "end"])),
                        ])),
                    ),
                ])),
            ),
        ])
    }

    /// `WP_REST_View_Config_Controller::get_table_layout_schema()`.
    pub fn get_table_layout_schema(&self) -> PhpArray {
        assoc(vec![
            ("type", text("object")),
            (
                "properties",
                Value::Array(assoc(vec![
                    (
                        "styles",
                        Value::Array(assoc(vec![
                            ("type", text("object")),
                            (
                                "additionalProperties",
                                Value::Array(self.get_column_style_schema()),
                            ),
                        ])),
                    ),
                    (
                        "density",
                        Value::Array(assoc(vec![
                            ("type", text("string")),
                            (
                                "enum",
                                list_of_strs(&["compact", "balanced", "comfortable"]),
                            ),
                        ])),
                    ),
                    (
                        "enableMoving",
                        Value::Array(assoc(vec![("type", text("boolean"))])),
                    ),
                ])),
            ),
        ])
    }

    /// `WP_REST_View_Config_Controller::get_list_layout_schema()`.
    pub fn get_list_layout_schema(&self) -> PhpArray {
        assoc(vec![
            ("type", text("object")),
            (
                "properties",
                Value::Array(assoc(vec![(
                    "density",
                    Value::Array(assoc(vec![
                        ("type", text("string")),
                        (
                            "enum",
                            list_of_strs(&["compact", "balanced", "comfortable"]),
                        ),
                    ])),
                )])),
            ),
        ])
    }

    /// `WP_REST_View_Config_Controller::get_combined_layout_schema()`.
    pub fn get_combined_layout_schema(&self) -> PhpArray {
        let get_props = |s: PhpArray| match s.get(&key("properties")) {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };
        let table_props = get_props(self.get_table_layout_schema());
        let grid_props = get_props(self.get_grid_layout_schema());
        let list_props = get_props(self.get_list_layout_schema());
        assoc(vec![
            ("type", text("object")),
            (
                "properties",
                Value::Array(array_merge3(&table_props, &grid_props, &list_props)),
            ),
        ])
    }

    /// `WP_REST_View_Config_Controller::get_grid_layout_schema()`.
    pub fn get_grid_layout_schema(&self) -> PhpArray {
        assoc(vec![
            ("type", text("object")),
            (
                "properties",
                Value::Array(assoc(vec![
                    (
                        "badgeFields",
                        Value::Array(assoc(vec![
                            ("type", text("array")),
                            ("items", Value::Array(assoc(vec![("type", text("string"))]))),
                        ])),
                    ),
                    (
                        "previewSize",
                        Value::Array(assoc(vec![("type", text("number"))])),
                    ),
                    (
                        "density",
                        Value::Array(assoc(vec![
                            ("type", text("string")),
                            (
                                "enum",
                                list_of_strs(&["compact", "balanced", "comfortable"]),
                            ),
                        ])),
                    ),
                ])),
            ),
        ])
    }

    /// `WP_REST_View_Config_Controller::get_form_layout_schema()`.
    pub fn get_form_layout_schema(&self) -> PhpArray {
        let regular_layout = Value::Array(assoc(vec![
            ("type", text("object")),
            (
                "properties",
                Value::Array(assoc(vec![
                    (
                        "type",
                        Value::Array(assoc(vec![
                            ("type", text("string")),
                            ("enum", list_of_strs(&["regular"])),
                        ])),
                    ),
                    (
                        "labelPosition",
                        Value::Array(assoc(vec![
                            ("type", text("string")),
                            ("enum", list_of_strs(&["top", "side", "none"])),
                        ])),
                    ),
                ])),
            ),
        ]));

        let mut open_as_one_of = PhpArray::new();
        open_as_one_of.insert(
            Key::Int(0),
            Value::Array(assoc(vec![
                ("type", text("string")),
                ("enum", list_of_strs(&["dropdown", "modal"])),
            ])),
        );
        open_as_one_of.insert(
            Key::Int(1),
            Value::Array(assoc(vec![
                ("type", text("object")),
                (
                    "properties",
                    Value::Array(assoc(vec![
                        (
                            "type",
                            Value::Array(assoc(vec![
                                ("type", text("string")),
                                ("enum", list_of_strs(&["dropdown", "modal"])),
                            ])),
                        ),
                        (
                            "applyLabel",
                            Value::Array(assoc(vec![("type", text("string"))])),
                        ),
                        (
                            "cancelLabel",
                            Value::Array(assoc(vec![("type", text("string"))])),
                        ),
                    ])),
                ),
            ])),
        );

        let mut panel_summary_one_of = PhpArray::new();
        panel_summary_one_of.insert(
            Key::Int(0),
            Value::Array(assoc(vec![("type", text("string"))])),
        );
        panel_summary_one_of.insert(
            Key::Int(1),
            Value::Array(assoc(vec![
                ("type", text("array")),
                ("items", Value::Array(assoc(vec![("type", text("string"))]))),
            ])),
        );

        let panel_layout = Value::Array(assoc(vec![
            ("type", text("object")),
            (
                "properties",
                Value::Array(assoc(vec![
                    (
                        "type",
                        Value::Array(assoc(vec![
                            ("type", text("string")),
                            ("enum", list_of_strs(&["panel"])),
                        ])),
                    ),
                    (
                        "labelPosition",
                        Value::Array(assoc(vec![
                            ("type", text("string")),
                            ("enum", list_of_strs(&["top", "side", "none"])),
                        ])),
                    ),
                    (
                        "openAs",
                        Value::Array(assoc(vec![("oneOf", Value::Array(open_as_one_of))])),
                    ),
                    (
                        "summary",
                        Value::Array(assoc(vec![("oneOf", Value::Array(panel_summary_one_of))])),
                    ),
                    (
                        "editVisibility",
                        Value::Array(assoc(vec![
                            ("type", text("string")),
                            ("enum", list_of_strs(&["always", "on-hover"])),
                        ])),
                    ),
                ])),
            ),
        ]));

        let mut card_summary_item_one_of = PhpArray::new();
        card_summary_item_one_of.insert(
            Key::Int(0),
            Value::Array(assoc(vec![("type", text("string"))])),
        );
        card_summary_item_one_of.insert(
            Key::Int(1),
            Value::Array(assoc(vec![
                ("type", text("object")),
                (
                    "properties",
                    Value::Array(assoc(vec![
                        ("id", Value::Array(assoc(vec![("type", text("string"))]))),
                        (
                            "visibility",
                            Value::Array(assoc(vec![
                                ("type", text("string")),
                                ("enum", list_of_strs(&["always", "when-collapsed"])),
                            ])),
                        ),
                    ])),
                ),
            ])),
        );

        let mut card_summary_one_of = PhpArray::new();
        card_summary_one_of.insert(
            Key::Int(0),
            Value::Array(assoc(vec![("type", text("string"))])),
        );
        card_summary_one_of.insert(
            Key::Int(1),
            Value::Array(assoc(vec![
                ("type", text("array")),
                (
                    "items",
                    Value::Array(assoc(vec![(
                        "oneOf",
                        Value::Array(card_summary_item_one_of),
                    )])),
                ),
            ])),
        );

        let card_layout = Value::Array(assoc(vec![
            ("type", text("object")),
            (
                "properties",
                Value::Array(assoc(vec![
                    (
                        "type",
                        Value::Array(assoc(vec![
                            ("type", text("string")),
                            ("enum", list_of_strs(&["card"])),
                        ])),
                    ),
                    (
                        "withHeader",
                        Value::Array(assoc(vec![("type", text("boolean"))])),
                    ),
                    (
                        "isOpened",
                        Value::Array(assoc(vec![("type", text("boolean"))])),
                    ),
                    (
                        "isCollapsible",
                        Value::Array(assoc(vec![("type", text("boolean"))])),
                    ),
                    (
                        "summary",
                        Value::Array(assoc(vec![("oneOf", Value::Array(card_summary_one_of))])),
                    ),
                ])),
            ),
        ]));

        let row_layout = Value::Array(assoc(vec![
            ("type", text("object")),
            (
                "properties",
                Value::Array(assoc(vec![
                    (
                        "type",
                        Value::Array(assoc(vec![
                            ("type", text("string")),
                            ("enum", list_of_strs(&["row"])),
                        ])),
                    ),
                    (
                        "alignment",
                        Value::Array(assoc(vec![
                            ("type", text("string")),
                            ("enum", list_of_strs(&["start", "center", "end"])),
                        ])),
                    ),
                    (
                        "styles",
                        Value::Array(assoc(vec![
                            ("type", text("object")),
                            (
                                "additionalProperties",
                                Value::Array(assoc(vec![
                                    ("type", text("object")),
                                    (
                                        "properties",
                                        Value::Array(assoc(vec![(
                                            "flex",
                                            Value::Array(assoc(vec![(
                                                "type",
                                                list_of_strs(&["string", "number"]),
                                            )])),
                                        )])),
                                    ),
                                ])),
                            ),
                        ])),
                    ),
                ])),
            ),
        ]));

        let details_layout = Value::Array(assoc(vec![
            ("type", text("object")),
            (
                "properties",
                Value::Array(assoc(vec![
                    (
                        "type",
                        Value::Array(assoc(vec![
                            ("type", text("string")),
                            ("enum", list_of_strs(&["details"])),
                        ])),
                    ),
                    (
                        "summary",
                        Value::Array(assoc(vec![("type", text("string"))])),
                    ),
                ])),
            ),
        ]));

        let mut variants = PhpArray::new();
        variants.insert(Key::Int(0), regular_layout);
        variants.insert(Key::Int(1), panel_layout);
        variants.insert(Key::Int(2), card_layout);
        variants.insert(Key::Int(3), row_layout);
        variants.insert(Key::Int(4), details_layout);

        assoc(vec![("oneOf", Value::Array(variants))])
    }

    /// `WP_REST_View_Config_Controller::get_form_field_schema()`.
    pub fn get_form_field_schema(&self) -> PhpArray {
        let mut children_one_of = PhpArray::new();
        children_one_of.insert(
            Key::Int(0),
            Value::Array(assoc(vec![("type", text("string"))])),
        );
        children_one_of.insert(
            Key::Int(1),
            Value::Array(assoc(vec![("type", text("object"))])),
        );

        let field_obj = Value::Array(assoc(vec![
            ("type", text("object")),
            (
                "properties",
                Value::Array(assoc(vec![
                    ("id", Value::Array(assoc(vec![("type", text("string"))]))),
                    ("label", Value::Array(assoc(vec![("type", text("string"))]))),
                    (
                        "description",
                        Value::Array(assoc(vec![("type", text("string"))])),
                    ),
                    ("layout", Value::Array(self.get_form_layout_schema())),
                    (
                        "children",
                        Value::Array(assoc(vec![
                            ("type", text("array")),
                            (
                                "items",
                                Value::Array(assoc(vec![("oneOf", Value::Array(children_one_of))])),
                            ),
                        ])),
                    ),
                ])),
            ),
        ]));

        let mut one_of = PhpArray::new();
        one_of.insert(
            Key::Int(0),
            Value::Array(assoc(vec![("type", text("string"))])),
        );
        one_of.insert(Key::Int(1), field_obj);

        assoc(vec![("oneOf", Value::Array(one_of))])
    }

    /// `WP_REST_View_Config_Controller::get_form_schema()`.
    pub fn get_form_schema(&self) -> PhpArray {
        assoc(vec![
            ("layout", Value::Array(self.get_form_layout_schema())),
            (
                "fields",
                Value::Array(assoc(vec![
                    ("type", text("array")),
                    ("items", Value::Array(self.get_form_field_schema())),
                ])),
            ),
        ])
    }
}
