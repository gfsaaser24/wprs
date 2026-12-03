//! Ports of:
//! - `WP_REST_Block_Patterns_Controller` from pinned
//!   `wp-includes/rest-api/endpoints/class-wp-rest-block-patterns-controller.php`
//! - `WP_REST_Block_Pattern_Categories_Controller` from pinned
//!   `wp-includes/rest-api/endpoints/class-wp-rest-block-pattern-categories-controller.php`

use crate::controller::WpRestController;
use crate::request::WpRestRequest;
use crate::response::WpRestResponse;
use crate::rest_misc::rest_is_field_included;
use crate::search_controller::RestOutcome;
use crate::server_registry::{RestServerRegistry, register_rest_route};
use std::collections::HashSet;
use wprs_blocks::registries::{BlockPatternCategoriesRegistry, BlockPatternsRegistry};
use wprs_blocks::{Block, Parser};
use wprs_formatting::escaping::EscapeContext;
use wprs_formatting::text::sanitize_fields;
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

fn php_trim_ascii(bytes: &[u8]) -> &[u8] {
    let is_ws = |b: &u8| matches!(*b, b' ' | b'\t' | b'\n' | b'\r' | 0x00 | 0x0B);
    let start = bytes.iter().position(|b| !is_ws(b)).unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|b| !is_ws(b))
        .map_or(start, |i| i + 1);
    &bytes[start..end.max(start)]
}

/// Host context required by [`WpRestBlockPatternsController`] and
/// [`WpRestBlockPatternCategoriesController`].
pub trait RestBlockPatternsContext: EscapeContext + UrlContext + 'static {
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
    fn rest_post_type_edit_caps(&self) -> Vec<String>;

    fn block_patterns_registry(&self) -> &BlockPatternsRegistry;
    fn block_patterns_registry_mut(&mut self) -> &mut BlockPatternsRegistry;
    fn block_pattern_categories_registry(&self) -> &BlockPatternCategoriesRegistry;

    /// Hook for `_load_remote_block_patterns()`, `_load_remote_featured_patterns()`,
    /// `_register_remote_theme_patterns()` (no-op in offline wprs per SPEC §6.21).
    fn load_remote_block_patterns(&mut self) {}
}

fn sanitize_text_value<C: EscapeContext>(ctx: &mut C, val: &Value) -> Value {
    match val {
        Value::Array(arr) => {
            let mut out = PhpArray::new();
            for (k, v) in arr.iter() {
                let s = sanitize_fields(ctx, v, false).unwrap_or_default();
                out.insert(k.clone(), Value::String(s));
            }
            Value::Array(out)
        }
        other => {
            let s = sanitize_fields(ctx, other, false).unwrap_or_default();
            Value::String(s)
        }
    }
}

/// Port of `resolve_pattern_blocks( $blocks )` against a [`BlockPatternsRegistry`].
fn resolve_pattern_blocks_in_registry<C: RestBlockPatternsContext>(
    ctx: &mut C,
    mut blocks: Vec<Block>,
    inner_content: &mut Option<Vec<Option<Vec<u8>>>>,
    seen_refs: &mut HashSet<Vec<u8>>,
) -> Vec<Block> {
    let mut i = 0usize;
    while i < blocks.len() {
        if blocks[i].name.as_deref() == Some(b"core/pattern") {
            let slug_bytes = match &blocks[i].attrs {
                Value::Array(attrs) => match attrs.get(&key("slug")) {
                    Some(v) if !php_empty(v) => Some(v.to_string_bytes()),
                    _ => None,
                },
                _ => None,
            };
            let Some(slug) = slug_bytes else {
                i += 1;
                continue;
            };

            if seen_refs.contains(&slug) {
                blocks.remove(i);
                continue;
            }

            let mut reg = std::mem::take(ctx.block_patterns_registry_mut());
            let pattern = reg.get_registered(ctx, &Value::String(slug.clone()));
            *ctx.block_patterns_registry_mut() = reg;
            let Value::Array(pattern_arr) = pattern else {
                i += 1;
                continue;
            };

            let raw_content = pattern_arr
                .get(&key("content"))
                .map(|v| v.to_string_bytes())
                .unwrap_or_default();
            let mut blocks_to_insert = Parser::new(php_trim_ascii(&raw_content)).parse();

            if blocks_to_insert.len() == 1 {
                let mut block_metadata = match &blocks_to_insert[0].attrs {
                    Value::Array(attrs) => match attrs.get(&key("metadata")) {
                        Some(Value::Array(m)) => m.clone(),
                        _ => PhpArray::new(),
                    },
                    _ => PhpArray::new(),
                };
                block_metadata.insert(key("patternName"), Value::String(slug.clone()));

                for (meta_key, pattern_key) in [
                    ("name", "title"),
                    ("description", "description"),
                    ("categories", "categories"),
                ] {
                    let candidate = pattern_arr
                        .get(&key(pattern_key))
                        .filter(|v| !matches!(v, Value::Null))
                        .or_else(|| {
                            block_metadata
                                .get(&key(meta_key))
                                .filter(|v| !matches!(v, Value::Null))
                        })
                        .cloned();
                    if let Some(val) = candidate
                        && !php_empty(&val)
                    {
                        let sanitized = sanitize_text_value(ctx, &val);
                        block_metadata.insert(key(meta_key), sanitized);
                    }
                }

                let mut attrs_arr = match &blocks_to_insert[0].attrs {
                    Value::Array(a) => a.clone(),
                    _ => PhpArray::new(),
                };
                attrs_arr.insert(key("metadata"), Value::Array(block_metadata));
                blocks_to_insert[0].attrs = Value::Array(attrs_arr);
            }

            seen_refs.insert(slug.clone());
            let prev_inner = inner_content.take();
            let resolved =
                resolve_pattern_blocks_in_registry(ctx, blocks_to_insert, inner_content, seen_refs);
            *inner_content = prev_inner;
            seen_refs.remove(&slug);

            let inserted_len = resolved.len();
            blocks.splice(i..=i, resolved);

            if let Some(ic) = inner_content.as_mut() {
                let null_indices: Vec<usize> = ic
                    .iter()
                    .enumerate()
                    .filter_map(|(idx, slot)| slot.is_none().then_some(idx))
                    .collect();
                if let Some(&content_index) = null_indices.get(i) {
                    ic.splice(
                        content_index..=content_index,
                        std::iter::repeat_n(None, inserted_len),
                    );
                }
            }

            i += inserted_len;
        } else {
            if !blocks[i].inner_blocks.is_empty() {
                let prev_inner = inner_content.take();
                *inner_content = Some(blocks[i].inner_content.clone());
                let child_blocks = std::mem::take(&mut blocks[i].inner_blocks);
                blocks[i].inner_blocks =
                    resolve_pattern_blocks_in_registry(ctx, child_blocks, inner_content, seen_refs);
                if let Some(updated_ic) = inner_content.take() {
                    blocks[i].inner_content = updated_ic;
                }
                *inner_content = prev_inner;
            }
            i += 1;
        }
    }
    blocks
}

/// Port of `WP_REST_Block_Patterns_Controller`.
#[derive(Clone, Debug)]
pub struct WpRestBlockPatternsController {
    pub base: WpRestController,
    pub remote_patterns_loaded: bool,
}

impl Default for WpRestBlockPatternsController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestBlockPatternsController {
    /// `WP_REST_Block_Patterns_Controller::__construct()`.
    pub fn new() -> Self {
        let mut base = WpRestController::new();
        base.namespace = text("wp/v2");
        base.rest_base = text("block-patterns/patterns");
        base.base_schema = Self::build_base_schema();
        Self {
            base,
            remote_patterns_loaded: false,
        }
    }

    fn auth_required_code<C: RestBlockPatternsContext>(ctx: &C) -> i64 {
        if ctx.is_user_logged_in() { 403 } else { 401 }
    }

    fn build_base_schema() -> PhpArray {
        let ctx_all = list_of_strs(&["view", "edit", "embed"]);
        let prop = |desc: &str, ty: &str| -> Value {
            Value::Array(assoc(vec![
                ("description", text(desc)),
                ("type", text(ty)),
                ("readonly", Value::Bool(true)),
                ("context", ctx_all.clone()),
            ]))
        };

        let source_prop = Value::Array(assoc(vec![
            (
                "description",
                text("Where the pattern comes from e.g. core"),
            ),
            ("type", text("string")),
            ("readonly", Value::Bool(true)),
            ("context", ctx_all.clone()),
            (
                "enum",
                list_of_strs(&[
                    "core",
                    "plugin",
                    "theme",
                    "pattern-directory/core",
                    "pattern-directory/theme",
                    "pattern-directory/featured",
                ]),
            ),
        ]));

        let properties = assoc(vec![
            ("name", prop("The pattern name.", "string")),
            (
                "title",
                prop("The pattern title, in human readable format.", "string"),
            ),
            ("content", prop("The pattern content.", "string")),
            (
                "description",
                prop("The pattern detailed description.", "string"),
            ),
            (
                "viewport_width",
                prop("The pattern viewport width for inserter preview.", "number"),
            ),
            (
                "inserter",
                prop(
                    "Determines whether the pattern is visible in inserter.",
                    "boolean",
                ),
            ),
            ("categories", prop("The pattern category slugs.", "array")),
            ("keywords", prop("The pattern keywords.", "array")),
            (
                "block_types",
                prop(
                    "Block types that the pattern is intended to be used with.",
                    "array",
                ),
            ),
            (
                "post_types",
                prop(
                    "An array of post types that the pattern is restricted to be used with.",
                    "array",
                ),
            ),
            (
                "template_types",
                prop(
                    "An array of template types where the pattern fits.",
                    "array",
                ),
            ),
            ("source", source_prop),
        ]);

        assoc(vec![
            ("$schema", text("http://json-schema.org/draft-04/schema#")),
            ("title", text("block-pattern")),
            ("type", text("object")),
            ("properties", Value::Array(properties)),
        ])
    }

    /// `WP_REST_Block_Patterns_Controller::register_routes()`.
    pub fn register_routes<C: RestBlockPatternsContext>(
        &mut self,
        ctx: &mut C,
        server: &mut RestServerRegistry,
    ) {
        let init_done = ctx.rest_api_init_done();
        let base_path =
            Value::String([b"/".as_slice(), &self.base.rest_base.to_string_bytes()].concat());

        let endpoint = assoc(vec![
            ("methods", text("GET")),
            (
                "callback",
                instance_callable("WP_REST_Block_Patterns_Controller", "get_items"),
            ),
            (
                "permission_callback",
                instance_callable(
                    "WP_REST_Block_Patterns_Controller",
                    "get_items_permissions_check",
                ),
            ),
        ]);

        let mut route_args = PhpArray::new();
        route_args.insert(Key::Int(0), Value::Array(endpoint));
        route_args.insert(
            key("schema"),
            instance_callable(
                "WP_REST_Block_Patterns_Controller",
                "get_public_item_schema",
            ),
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

    /// `WP_REST_Block_Patterns_Controller::get_items_permissions_check( $request )`.
    pub fn get_items_permissions_check<C: RestBlockPatternsContext>(
        &self,
        ctx: &C,
        _request: &WpRestRequest,
    ) -> Value {
        if ctx.current_user_can("edit_posts") {
            return Value::Bool(true);
        }

        for cap in ctx.rest_post_type_edit_caps() {
            if ctx.current_user_can(&cap) {
                return Value::Bool(true);
            }
        }

        wp_error_object(
            "rest_cannot_view",
            "Sorry, you are not allowed to view the registered block patterns.",
            Self::auth_required_code(ctx),
        )
    }

    /// `WP_REST_Block_Patterns_Controller::get_items( $request )`.
    pub fn get_items<C: RestBlockPatternsContext>(
        &mut self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> RestOutcome {
        if !self.remote_patterns_loaded {
            ctx.load_remote_block_patterns();
            self.remote_patterns_loaded = true;
        }

        let mut reg = std::mem::take(ctx.block_patterns_registry_mut());
        let patterns = reg.get_all_registered(ctx, false);
        *ctx.block_patterns_registry_mut() = reg;

        let mut response = PhpArray::new();
        let mut idx = 0i64;
        for (_, pattern_val) in patterns.iter() {
            if let Value::Array(pattern_arr) = pattern_val {
                let migrated = self.migrate_pattern_categories(pattern_arr.clone());
                let prepared = self.prepare_item_for_response(ctx, migrated, request);
                if let RestOutcome::Response(resp) = prepared {
                    let item = self.base.prepare_response_for_collection(ctx, &resp);
                    response.insert(Key::Int(idx), Value::Array(item));
                    idx += 1;
                }
            }
        }

        RestOutcome::Response(WpRestResponse::new(
            Value::Array(response),
            &Value::Int(200),
            Value::Array(PhpArray::new()),
        ))
    }

    /// `WP_REST_Block_Patterns_Controller::migrate_pattern_categories( $pattern )`.
    pub fn migrate_pattern_categories(&self, mut pattern: PhpArray) -> PhpArray {
        let Some(Value::Array(cats)) = pattern.get(&key("categories")).cloned() else {
            return pattern;
        };

        let mut migrated = PhpArray::new();
        for (index, cat) in cats.iter() {
            let new_val = match cat {
                Value::String(s) if s == b"buttons" => text("call-to-action"),
                Value::String(s) if s == b"columns" => text("text"),
                Value::String(s) if s == b"query" => text("posts"),
                other => other.clone(),
            };
            migrated.insert(index.clone(), new_val);
        }
        pattern.insert(key("categories"), Value::Array(migrated));
        pattern
    }

    /// `WP_REST_Block_Patterns_Controller::prepare_item_for_response( $item, $request )`.
    pub fn prepare_item_for_response<C: RestBlockPatternsContext>(
        &mut self,
        ctx: &mut C,
        mut item: PhpArray,
        request: &mut WpRestRequest,
    ) -> RestOutcome {
        let raw_content = item
            .get(&key("content"))
            .map(|v| v.to_string_bytes())
            .unwrap_or_default();
        let parsed = Parser::new(&raw_content).parse();
        let mut inner_content = None;
        let mut seen = HashSet::new();
        let resolved =
            resolve_pattern_blocks_in_registry(ctx, parsed, &mut inner_content, &mut seen);
        let serialized = wprs_blocks::serialize::blocks(&resolved).unwrap_or_default();
        item.insert(key("content"), Value::String(serialized));

        let _ = self.get_item_schema(ctx);
        let additional = ctx.additional_fields().clone();
        let fields_arr = self.base.get_fields_for_response(ctx, request, &additional);
        let fields: Vec<Vec<u8>> = fields_arr
            .iter()
            .map(|(_, v)| v.to_string_bytes())
            .collect();

        let keys = [
            ("name", "name"),
            ("title", "title"),
            ("content", "content"),
            ("description", "description"),
            ("viewportWidth", "viewport_width"),
            ("inserter", "inserter"),
            ("categories", "categories"),
            ("keywords", "keywords"),
            ("blockTypes", "block_types"),
            ("postTypes", "post_types"),
            ("templateTypes", "template_types"),
            ("source", "source"),
        ];

        let mut data = PhpArray::new();
        for (item_key, rest_key) in keys {
            if let Some(val) = item.get(&key(item_key))
                && !matches!(val, Value::Null)
                && rest_is_field_included(rest_key.as_bytes(), &fields)
            {
                data.insert(key(rest_key), val.clone());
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

        let filtered =
            self.base
                .filter_response_by_context(ctx, &Value::Array(data), &context, &additional);

        RestOutcome::Response(WpRestResponse::new(
            filtered,
            &Value::Int(200),
            Value::Array(PhpArray::new()),
        ))
    }

    /// `WP_REST_Block_Patterns_Controller::get_item_schema()`.
    pub fn get_item_schema<C: RestBlockPatternsContext>(&mut self, ctx: &C) -> PhpArray {
        let additional = ctx.additional_fields();
        if let Some(cached) = self.base.schema.clone() {
            return self.base.add_additional_fields_schema(cached, additional);
        }
        let schema = Self::build_base_schema();
        self.base.base_schema = schema.clone();
        self.base.schema = Some(schema.clone());
        self.base.add_additional_fields_schema(schema, additional)
    }

    /// `WP_REST_Block_Patterns_Controller::get_public_item_schema()`.
    pub fn get_public_item_schema<C: RestBlockPatternsContext>(&mut self, ctx: &C) -> PhpArray {
        let _ = self.get_item_schema(ctx);
        self.base.get_public_item_schema(ctx.additional_fields())
    }
}

/// Port of `WP_REST_Block_Pattern_Categories_Controller`.
#[derive(Clone, Debug)]
pub struct WpRestBlockPatternCategoriesController {
    pub base: WpRestController,
}

impl Default for WpRestBlockPatternCategoriesController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestBlockPatternCategoriesController {
    /// `WP_REST_Block_Pattern_Categories_Controller::__construct()`.
    pub fn new() -> Self {
        let mut base = WpRestController::new();
        base.namespace = text("wp/v2");
        base.rest_base = text("block-patterns/categories");
        base.base_schema = Self::build_base_schema();
        Self { base }
    }

    fn auth_required_code<C: RestBlockPatternsContext>(ctx: &C) -> i64 {
        if ctx.is_user_logged_in() { 403 } else { 401 }
    }

    fn build_base_schema() -> PhpArray {
        let ctx_all = list_of_strs(&["view", "edit", "embed"]);
        let properties = assoc(vec![
            (
                "name",
                Value::Array(assoc(vec![
                    ("description", text("The category name.")),
                    ("type", text("string")),
                    ("readonly", Value::Bool(true)),
                    ("context", ctx_all.clone()),
                ])),
            ),
            (
                "label",
                Value::Array(assoc(vec![
                    (
                        "description",
                        text("The category label, in human readable format."),
                    ),
                    ("type", text("string")),
                    ("readonly", Value::Bool(true)),
                    ("context", ctx_all.clone()),
                ])),
            ),
            (
                "description",
                Value::Array(assoc(vec![
                    (
                        "description",
                        text("The category description, in human readable format."),
                    ),
                    ("type", text("string")),
                    ("readonly", Value::Bool(true)),
                    ("context", ctx_all),
                ])),
            ),
        ]);

        assoc(vec![
            ("$schema", text("http://json-schema.org/draft-04/schema#")),
            ("title", text("block-pattern-category")),
            ("type", text("object")),
            ("properties", Value::Array(properties)),
        ])
    }

    /// `WP_REST_Block_Pattern_Categories_Controller::register_routes()`.
    pub fn register_routes<C: RestBlockPatternsContext>(
        &mut self,
        ctx: &mut C,
        server: &mut RestServerRegistry,
    ) {
        let init_done = ctx.rest_api_init_done();
        let base_path =
            Value::String([b"/".as_slice(), &self.base.rest_base.to_string_bytes()].concat());

        let endpoint = assoc(vec![
            ("methods", text("GET")),
            (
                "callback",
                instance_callable("WP_REST_Block_Pattern_Categories_Controller", "get_items"),
            ),
            (
                "permission_callback",
                instance_callable(
                    "WP_REST_Block_Pattern_Categories_Controller",
                    "get_items_permissions_check",
                ),
            ),
        ]);

        let mut route_args = PhpArray::new();
        route_args.insert(Key::Int(0), Value::Array(endpoint));
        route_args.insert(
            key("schema"),
            instance_callable(
                "WP_REST_Block_Pattern_Categories_Controller",
                "get_public_item_schema",
            ),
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

    /// `WP_REST_Block_Pattern_Categories_Controller::get_items_permissions_check( $request )`.
    pub fn get_items_permissions_check<C: RestBlockPatternsContext>(
        &self,
        ctx: &C,
        _request: &WpRestRequest,
    ) -> Value {
        if ctx.current_user_can("edit_posts") {
            return Value::Bool(true);
        }

        for cap in ctx.rest_post_type_edit_caps() {
            if ctx.current_user_can(&cap) {
                return Value::Bool(true);
            }
        }

        wp_error_object(
            "rest_cannot_view",
            "Sorry, you are not allowed to view the registered block pattern categories.",
            Self::auth_required_code(ctx),
        )
    }

    /// `WP_REST_Block_Pattern_Categories_Controller::get_items( $request )`.
    pub fn get_items<C: RestBlockPatternsContext>(
        &mut self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> RestOutcome {
        if request.is_method(b"HEAD") {
            return RestOutcome::Response(WpRestResponse::new(
                Value::Array(PhpArray::new()),
                &Value::Int(200),
                Value::Array(PhpArray::new()),
            ));
        }

        let categories = ctx
            .block_pattern_categories_registry()
            .get_all_registered(false);
        let mut response = PhpArray::new();
        let mut idx = 0i64;
        for (_, cat_val) in categories.iter() {
            if let Value::Array(cat_arr) = cat_val {
                let prepared = self.prepare_item_for_response(ctx, cat_arr, request);
                if let RestOutcome::Response(resp) = prepared {
                    let item = self.base.prepare_response_for_collection(ctx, &resp);
                    response.insert(Key::Int(idx), Value::Array(item));
                    idx += 1;
                }
            }
        }

        RestOutcome::Response(WpRestResponse::new(
            Value::Array(response),
            &Value::Int(200),
            Value::Array(PhpArray::new()),
        ))
    }

    /// `WP_REST_Block_Pattern_Categories_Controller::prepare_item_for_response( $item, $request )`.
    pub fn prepare_item_for_response<C: RestBlockPatternsContext>(
        &mut self,
        ctx: &mut C,
        item: &PhpArray,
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
        for k in ["name", "label", "description"] {
            if let Some(val) = item.get(&key(k))
                && !matches!(val, Value::Null)
                && rest_is_field_included(k.as_bytes(), &fields)
            {
                data.insert(key(k), val.clone());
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

        let filtered =
            self.base
                .filter_response_by_context(ctx, &Value::Array(data), &context, &additional);

        RestOutcome::Response(WpRestResponse::new(
            filtered,
            &Value::Int(200),
            Value::Array(PhpArray::new()),
        ))
    }

    /// `WP_REST_Block_Pattern_Categories_Controller::get_item_schema()`.
    pub fn get_item_schema<C: RestBlockPatternsContext>(&mut self, ctx: &C) -> PhpArray {
        let additional = ctx.additional_fields();
        if let Some(cached) = self.base.schema.clone() {
            return self.base.add_additional_fields_schema(cached, additional);
        }
        let schema = Self::build_base_schema();
        self.base.base_schema = schema.clone();
        self.base.schema = Some(schema.clone());
        self.base.add_additional_fields_schema(schema, additional)
    }

    /// `WP_REST_Block_Pattern_Categories_Controller::get_public_item_schema()`.
    pub fn get_public_item_schema<C: RestBlockPatternsContext>(&mut self, ctx: &C) -> PhpArray {
        let _ = self.get_item_schema(ctx);
        self.base.get_public_item_schema(ctx.additional_fields())
    }
}
