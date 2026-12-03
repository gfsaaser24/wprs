//! Ports of `wp-includes/rest-api/search/` and
//! `wp-includes/rest-api/endpoints/class-wp-rest-search-controller.php`:
//! - `WP_REST_Search_Handler` (`class-wp-rest-search-handler.php`)
//! - `WP_REST_Post_Search_Handler` (`class-wp-rest-post-search-handler.php`)
//! - `WP_REST_Term_Search_Handler` (`class-wp-rest-term-search-handler.php`)
//! - `WP_REST_Post_Format_Search_Handler` (`class-wp-rest-post-format-search-handler.php`)
//! - `WP_REST_Search_Controller` (`class-wp-rest-search-controller.php`)

use crate::controller::WpRestController;
use crate::request::WpRestRequest;
use crate::response::WpRestResponse;
use crate::rest_misc::rest_is_field_included;
use crate::schema::{rest_sanitize_value_from_schema, rest_validate_value_from_schema};
use crate::server_registry::{RestServerRegistry, register_rest_route};
use std::sync::Arc;
use wprs_formatting::deep::urlencode_deep;
use wprs_formatting::escaping::EscapeContext;
use wprs_formatting::query_arg::add_query_arg;
use wprs_formatting::slug::sanitize_title;
use wprs_formatting::url::UrlContext;
use wprs_hooks::{Callback, apply_filters, deprecated_function, doing_it_wrong};
use wprs_model::rest_schema::{RestTypeInfo, rest_get_route_for_post, rest_get_route_for_term};
use wprs_php::functions_php::wp_parse_list;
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

fn truthy(v: &Value) -> bool {
    !php_empty(v)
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

fn request_placeholder() -> Value {
    Value::Object {
        class: "WP_REST_Request".into(),
        properties: PhpArray::new(),
    }
}

fn array_unique_string_preserve_keys(arr: &PhpArray) -> PhpArray {
    let mut seen: Vec<Vec<u8>> = Vec::new();
    let mut out = PhpArray::new();
    for (k, v) in arr.iter() {
        let s = v.to_string_bytes();
        if !seen.contains(&s) {
            seen.push(s);
            out.insert(k.clone(), v.clone());
        }
    }
    out
}

fn array_merge_sequential(a: &PhpArray, b: &PhpArray) -> PhpArray {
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

fn in_array_strict(needle: &Value, haystack: &PhpArray) -> bool {
    haystack.iter().any(|(_, v)| v == needle)
}

fn stripos_found(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    let h = haystack.to_ascii_lowercase();
    let n = needle.to_ascii_lowercase();
    h.windows(n.len()).any(|w| w == n.as_slice())
}

fn php_array_slice(items: &[Value], offset: i64, length: i64) -> PhpArray {
    let len = items.len() as i64;
    let start = if offset < 0 {
        (len + offset).max(0) as usize
    } else {
        offset.min(len) as usize
    };
    let end = if length < 0 {
        (len + length).max(start as i64) as usize
    } else {
        start.saturating_add(length as usize).min(items.len())
    };
    let mut out = PhpArray::new();
    for (idx, item) in items[start..end].iter().enumerate() {
        out.insert(Key::Int(idx as i64), item.clone());
    }
    out
}

fn wp_parse_slug_list<C: EscapeContext>(ctx: &mut C, input: &Value) -> PhpArray {
    let parsed = wp_parse_list(input);
    let mut mapped = PhpArray::new();
    for (k, v) in parsed.iter() {
        let s = v.to_string_bytes();
        let slug = sanitize_title::<C, ()>(ctx, &s, b"").unwrap_or_default();
        mapped.insert(k.clone(), Value::String(slug));
    }
    array_unique_string_preserve_keys(&mapped)
}

fn rest_parse_request_arg<C: EscapeContext + UrlContext>(
    ctx: &mut C,
    value: &Value,
    request: &WpRestRequest,
    param: &[u8],
) -> Value {
    let args = match request.get_attributes() {
        Value::Array(attrs) => match attrs.get_bytes(b"args") {
            Some(Value::Array(all_args)) => match all_args.get_bytes(param) {
                Some(Value::Array(a)) => a.clone(),
                _ => return value.clone(),
            },
            _ => return value.clone(),
        },
        _ => return value.clone(),
    };
    if let Err(err) = rest_validate_value_from_schema(ctx, value, &args, param) {
        return err.to_value();
    }
    rest_sanitize_value_from_schema(ctx, value, &args, param)
}

/// Minimal post record needed by `WP_REST_Post_Search_Handler`.
#[derive(Clone, Debug)]
pub struct SearchPostRecord {
    pub id: i64,
    pub post_type: Vec<u8>,
}

/// Minimal term record needed by `WP_REST_Term_Search_Handler`.
#[derive(Clone, Debug)]
pub struct SearchTermRecord {
    pub term_id: i64,
    pub name: Vec<u8>,
    pub taxonomy: Vec<u8>,
}

/// Environment hooks needed by `WP_REST_Search_Handler` subclasses and `WP_REST_Search_Controller`.
pub trait RestSearchContext: EscapeContext + UrlContext {
    /// `get_post_types( array( 'public' => true, 'show_in_rest' => true ), 'names' )`.
    fn get_public_rest_post_types(&self) -> Vec<Vec<u8>>;
    /// `get_taxonomies( array( 'public' => true, 'show_in_rest' => true ), 'names' )`.
    fn get_public_rest_taxonomies(&self) -> Vec<Vec<u8>>;
    /// Execute a `WP_Query` with `$query_args`, returning `(found_post_ids, found_posts)`.
    fn search_query_posts(&mut self, query_args: &PhpArray) -> (Vec<i64>, i64);
    /// `get_post( $id )`.
    fn get_search_post(&self, id: i64) -> Option<SearchPostRecord>;
    /// `post_type_supports( $post_type, 'title' )`.
    fn post_type_supports_title(&self, post_type: &[u8]) -> bool;
    /// `get_the_title( $post_id )` (honoring `protected_title_format` / `private_title_format` hooks).
    fn get_the_title_for_search(&mut self, post_id: i64) -> Vec<u8>;
    /// `get_permalink( $post_id )`.
    fn get_permalink_for_search(&mut self, post_id: i64) -> Vec<u8>;
    /// REST route metadata for a post type (for `rest_get_route_for_post`).
    fn rest_type_info_for_post_type(&self, post_type: &[u8]) -> Option<RestTypeInfo>;
    /// Execute a `WP_Term_Query` + `wp_count_terms`, returning `(term_ids, total_count_value)`.
    fn search_query_terms(&mut self, query_args: &PhpArray) -> (Vec<i64>, Value);
    /// `get_term( $id )`.
    fn get_search_term(&self, id: i64) -> Option<SearchTermRecord>;
    /// `get_term_link( $id )`.
    fn get_term_link_for_search(&mut self, id: i64) -> Vec<u8>;
    /// REST route metadata for a taxonomy (for `rest_get_route_for_term`).
    fn rest_type_info_for_taxonomy(&self, taxonomy: &[u8]) -> Option<RestTypeInfo>;
    /// `get_post_format_strings()`: ordered `(slug, label)` pairs.
    fn get_post_format_strings(&self) -> Vec<(Vec<u8>, Vec<u8>)>;
    /// `get_post_format_string( $slug )`.
    fn get_post_format_string(&self, slug: &[u8]) -> Vec<u8> {
        let strings = self.get_post_format_strings();
        if slug.is_empty() {
            return strings
                .iter()
                .find(|(k, _)| k == b"standard")
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| b"Standard".to_vec());
        }
        strings
            .iter()
            .find(|(k, _)| k.as_slice() == slug)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    }
    /// `get_post_format_link( $slug )`: `None` represents PHP `false`.
    fn get_post_format_link(&mut self, slug: &[u8]) -> Option<Vec<u8>>;
    /// `rest_url( $path )`.
    fn rest_url_for_search(&mut self, path: &[u8]) -> Vec<u8>;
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
    /// `WP_DEBUG` flag for `_deprecated_function` / `_doing_it_wrong`.
    fn wp_debug(&self) -> bool {
        false
    }
    /// `did_action( 'rest_api_init' ) > 0`.
    fn rest_api_init_done(&self) -> bool {
        true
    }
}

/// Constants from `WP_REST_Search_Handler`.
pub const RESULT_IDS: &str = "ids";
pub const RESULT_TOTAL: &str = "total";

/// Core base trait representing `WP_REST_Search_Handler`
/// (`wp-includes/rest-api/search/class-wp-rest-search-handler.php`).
pub trait WpRestSearchHandler {
    /// `WP_REST_Search_Handler::get_type()`.
    fn get_type(&self) -> &[u8];

    /// `WP_REST_Search_Handler::get_subtypes()`.
    fn get_subtypes(&self) -> &PhpArray;

    /// `WP_REST_Search_Handler::search_items( WP_REST_Request $request )`.
    fn search_items<C: RestSearchContext + 'static>(
        &self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> PhpArray;

    /// `WP_REST_Search_Handler::prepare_item( $id, array $fields )`.
    fn prepare_item<C: RestSearchContext + 'static>(
        &self,
        ctx: &mut C,
        id: &Value,
        fields: &[Vec<u8>],
    ) -> PhpArray;

    /// `WP_REST_Search_Handler::prepare_item_links( $id )`.
    fn prepare_item_links<C: RestSearchContext + 'static>(
        &self,
        ctx: &mut C,
        id: &Value,
    ) -> PhpArray;
}

/// Custom/concrete search handler for testing the abstract `WP_REST_Search_Handler` contract
/// (including malformed `search_items` return values).
#[derive(Clone, Debug)]
pub struct WpRestCustomSearchHandler {
    pub object_type: Vec<u8>,
    pub subtypes: PhpArray,
    pub search_result: PhpArray,
    pub items: Vec<(Value, PhpArray)>,
    pub links: Vec<(Value, PhpArray)>,
}

impl WpRestCustomSearchHandler {
    pub fn new(object_type: Vec<u8>, subtypes: Vec<Vec<u8>>) -> Self {
        let mut sub_arr = PhpArray::new();
        for (i, s) in subtypes.into_iter().enumerate() {
            sub_arr.insert(Key::Int(i as i64), Value::String(s));
        }
        Self {
            object_type,
            subtypes: sub_arr,
            search_result: PhpArray::new(),
            items: Vec::new(),
            links: Vec::new(),
        }
    }
}

impl WpRestSearchHandler for WpRestCustomSearchHandler {
    fn get_type(&self) -> &[u8] {
        &self.object_type
    }

    fn get_subtypes(&self) -> &PhpArray {
        &self.subtypes
    }

    fn search_items<C: RestSearchContext + 'static>(
        &self,
        _ctx: &mut C,
        _request: &mut WpRestRequest,
    ) -> PhpArray {
        self.search_result.clone()
    }

    fn prepare_item<C: RestSearchContext + 'static>(
        &self,
        _ctx: &mut C,
        id: &Value,
        fields: &[Vec<u8>],
    ) -> PhpArray {
        let mut out = PhpArray::new();
        if let Some((_, item)) = self.items.iter().find(|(k, _)| k == id) {
            for (k, v) in item.iter() {
                let kb = match k {
                    Key::Int(n) => n.to_string().into_bytes(),
                    Key::String(s) => s.clone(),
                };
                if fields.iter().any(|f| f == &kb) {
                    out.insert(k.clone(), v.clone());
                }
            }
        }
        out
    }

    fn prepare_item_links<C: RestSearchContext + 'static>(
        &self,
        _ctx: &mut C,
        id: &Value,
    ) -> PhpArray {
        self.links
            .iter()
            .find(|(k, _)| k == id)
            .map(|(_, l)| l.clone())
            .unwrap_or_default()
    }
}

/// Port of `WP_REST_Post_Search_Handler`
/// (`wp-includes/rest-api/search/class-wp-rest-post-search-handler.php`).
#[derive(Clone, Debug)]
pub struct WpRestPostSearchHandler {
    object_type: Vec<u8>,
    subtypes: PhpArray,
}

impl WpRestPostSearchHandler {
    /// `WP_REST_Post_Search_Handler::__construct()`.
    pub fn new<C: RestSearchContext>(ctx: &C) -> Self {
        let mut subtypes = PhpArray::new();
        for (i, pt) in ctx.get_public_rest_post_types().into_iter().enumerate() {
            // `array_diff( array_values( ... ), array( 'attachment' ) )` preserves keys.
            if pt != b"attachment" {
                subtypes.insert(Key::Int(i as i64), Value::String(pt));
            }
        }
        Self {
            object_type: b"post".to_vec(),
            subtypes,
        }
    }

    /// `WP_REST_Post_Search_Handler::protected_title_format()`.
    pub fn protected_title_format(&self) -> Vec<u8> {
        b"%s".to_vec()
    }

    /// `WP_REST_Post_Search_Handler::detect_rest_item_route( $post )`.
    pub fn detect_rest_item_route<C: RestSearchContext>(
        &self,
        ctx: &mut C,
        post: &SearchPostRecord,
    ) -> Value {
        deprecated_function(
            ctx,
            b"WP_REST_Post_Search_Handler::detect_rest_item_route",
            b"5.5.0",
            b"rest_get_route_for_post()",
            ctx.wp_debug(),
        );
        let type_info = ctx.rest_type_info_for_post_type(&post.post_type);
        rest_get_route_for_post(ctx, post.id, type_info.as_ref())
    }
}

impl WpRestSearchHandler for WpRestPostSearchHandler {
    fn get_type(&self) -> &[u8] {
        &self.object_type
    }

    fn get_subtypes(&self) -> &PhpArray {
        &self.subtypes
    }

    /// `WP_REST_Post_Search_Handler::search_items( WP_REST_Request $request )`.
    fn search_items<C: RestSearchContext + 'static>(
        &self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> PhpArray {
        let req_subtypes = request.get_param(ctx, &text(WpRestSearchController::PROP_SUBTYPE));
        let post_types = match &req_subtypes {
            Value::Array(arr) if in_array_strict(&text(WpRestSearchController::TYPE_ANY), arr) => {
                Value::Array(self.subtypes.clone())
            }
            other => other.clone(),
        };

        let page = request.get_param(ctx, &text("page")).to_int();
        let per_page = request.get_param(ctx, &text("per_page")).to_int();

        let mut query_args = PhpArray::new();
        query_args.insert(key("post_type"), post_types);
        query_args.insert(key("post_status"), text("publish"));
        query_args.insert(key("paged"), Value::Int(page));
        query_args.insert(key("posts_per_page"), Value::Int(per_page));
        query_args.insert(key("ignore_sticky_posts"), Value::Bool(true));

        let search = request.get_param(ctx, &text("search"));
        if !php_empty(&search) {
            query_args.insert(key("s"), search);
        }
        let exclude = request.get_param(ctx, &text("exclude"));
        if !php_empty(&exclude) {
            query_args.insert(key("post__not_in"), exclude);
        }
        let include = request.get_param(ctx, &text("include"));
        if !php_empty(&include) {
            query_args.insert(key("post__in"), include);
        }

        let filtered = apply_filters(
            ctx,
            "rest_post_search_query",
            Value::Array(query_args),
            &[request_placeholder()],
        );
        let final_args = match filtered {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        };

        let (found_ids, total) = ctx.search_query_posts(&final_args);
        let mut ids_arr = PhpArray::new();
        for (i, id) in found_ids.into_iter().enumerate() {
            ids_arr.insert(Key::Int(i as i64), Value::Int(id));
        }
        let mut out = PhpArray::new();
        out.insert(key(RESULT_IDS), Value::Array(ids_arr));
        out.insert(key(RESULT_TOTAL), Value::Int(total));
        out
    }

    /// `WP_REST_Post_Search_Handler::prepare_item( $id, array $fields )`.
    fn prepare_item<C: RestSearchContext + 'static>(
        &self,
        ctx: &mut C,
        id: &Value,
        fields: &[Vec<u8>],
    ) -> PhpArray {
        let Some(post) = ctx.get_search_post(id.to_int()) else {
            return PhpArray::new();
        };

        let mut data = PhpArray::new();
        if fields
            .iter()
            .any(|f| f == WpRestSearchController::PROP_ID.as_bytes())
        {
            data.insert(key(WpRestSearchController::PROP_ID), Value::Int(post.id));
        }

        if fields
            .iter()
            .any(|f| f == WpRestSearchController::PROP_TITLE.as_bytes())
        {
            let title = if ctx.post_type_supports_title(&post.post_type) {
                let tag_id = "WP_REST_Post_Search_Handler::protected_title_format";
                for hook in ["protected_title_format", "private_title_format"] {
                    ctx.hooks().add(
                        hook,
                        tag_id,
                        10,
                        Callback {
                            accepted_args: 1,
                            function: Arc::new(|_, _| text("%s")),
                        },
                    );
                }
                let t = ctx.get_the_title_for_search(post.id);
                for hook in ["protected_title_format", "private_title_format"] {
                    ctx.hooks().remove(hook, tag_id, 10);
                }
                t
            } else {
                Vec::new()
            };
            data.insert(
                key(WpRestSearchController::PROP_TITLE),
                Value::String(title),
            );
        }

        if fields
            .iter()
            .any(|f| f == WpRestSearchController::PROP_URL.as_bytes())
        {
            let url = ctx.get_permalink_for_search(post.id);
            data.insert(key(WpRestSearchController::PROP_URL), Value::String(url));
        }

        if fields
            .iter()
            .any(|f| f == WpRestSearchController::PROP_TYPE.as_bytes())
        {
            data.insert(
                key(WpRestSearchController::PROP_TYPE),
                Value::String(self.object_type.clone()),
            );
        }

        if fields
            .iter()
            .any(|f| f == WpRestSearchController::PROP_SUBTYPE.as_bytes())
        {
            data.insert(
                key(WpRestSearchController::PROP_SUBTYPE),
                Value::String(post.post_type),
            );
        }

        data
    }

    /// `WP_REST_Post_Search_Handler::prepare_item_links( $id )`.
    fn prepare_item_links<C: RestSearchContext + 'static>(
        &self,
        ctx: &mut C,
        id: &Value,
    ) -> PhpArray {
        let Some(post) = ctx.get_search_post(id.to_int()) else {
            return PhpArray::new();
        };

        let mut links = PhpArray::new();
        let type_info = ctx.rest_type_info_for_post_type(&post.post_type);
        let item_route = rest_get_route_for_post(ctx, post.id, type_info.as_ref());
        if !php_empty(&item_route) {
            let href = ctx.rest_url_for_search(&item_route.to_string_bytes());
            let mut self_link = PhpArray::new();
            self_link.insert(key("href"), Value::String(href));
            self_link.insert(key("embeddable"), Value::Bool(true));
            links.insert(key("self"), Value::Array(self_link));
        }

        let about_path = [b"wp/v2/types/".as_slice(), &post.post_type].concat();
        let about_href = ctx.rest_url_for_search(&about_path);
        let mut about_link = PhpArray::new();
        about_link.insert(key("href"), Value::String(about_href));
        links.insert(key("about"), Value::Array(about_link));

        links
    }
}

/// Port of `WP_REST_Term_Search_Handler`
/// (`wp-includes/rest-api/search/class-wp-rest-term-search-handler.php`).
#[derive(Clone, Debug)]
pub struct WpRestTermSearchHandler {
    object_type: Vec<u8>,
    subtypes: PhpArray,
}

impl WpRestTermSearchHandler {
    /// `WP_REST_Term_Search_Handler::__construct()`.
    pub fn new<C: RestSearchContext>(ctx: &C) -> Self {
        let mut subtypes = PhpArray::new();
        for (i, tax) in ctx.get_public_rest_taxonomies().into_iter().enumerate() {
            subtypes.insert(Key::Int(i as i64), Value::String(tax));
        }
        Self {
            object_type: b"term".to_vec(),
            subtypes,
        }
    }
}

impl WpRestSearchHandler for WpRestTermSearchHandler {
    fn get_type(&self) -> &[u8] {
        &self.object_type
    }

    fn get_subtypes(&self) -> &PhpArray {
        &self.subtypes
    }

    /// `WP_REST_Term_Search_Handler::search_items( WP_REST_Request $request )`.
    fn search_items<C: RestSearchContext + 'static>(
        &self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> PhpArray {
        let req_subtypes = request.get_param(ctx, &text(WpRestSearchController::PROP_SUBTYPE));
        let taxonomies = match &req_subtypes {
            Value::Array(arr) if in_array_strict(&text(WpRestSearchController::TYPE_ANY), arr) => {
                Value::Array(self.subtypes.clone())
            }
            other => other.clone(),
        };

        let page = request.get_param(ctx, &text("page")).to_int();
        let per_page = request.get_param(ctx, &text("per_page")).to_int();

        let mut query_args = PhpArray::new();
        query_args.insert(key("taxonomy"), taxonomies);
        query_args.insert(key("hide_empty"), Value::Bool(false));
        query_args.insert(key("offset"), Value::Int((page - 1) * per_page));
        query_args.insert(key("number"), Value::Int(per_page));

        let search = request.get_param(ctx, &text("search"));
        if !php_empty(&search) {
            query_args.insert(key("search"), search);
        }
        let exclude = request.get_param(ctx, &text("exclude"));
        if !php_empty(&exclude) {
            query_args.insert(key("exclude"), exclude);
        }
        let include = request.get_param(ctx, &text("include"));
        if !php_empty(&include) {
            query_args.insert(key("include"), include);
        }

        let filtered = apply_filters(
            ctx,
            "rest_term_search_query",
            Value::Array(query_args),
            &[request_placeholder()],
        );
        let final_args = match filtered {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        };

        let (found_ids, raw_total) = ctx.search_query_terms(&final_args);
        let total = if !truthy(&raw_total) {
            Value::Int(0)
        } else {
            raw_total
        };

        let mut ids_arr = PhpArray::new();
        for (i, id) in found_ids.into_iter().enumerate() {
            ids_arr.insert(Key::Int(i as i64), Value::Int(id));
        }
        let mut out = PhpArray::new();
        out.insert(key(RESULT_IDS), Value::Array(ids_arr));
        out.insert(key(RESULT_TOTAL), total);
        out
    }

    /// `WP_REST_Term_Search_Handler::prepare_item( $id, array $fields )`.
    fn prepare_item<C: RestSearchContext + 'static>(
        &self,
        ctx: &mut C,
        id: &Value,
        fields: &[Vec<u8>],
    ) -> PhpArray {
        let term_id = id.to_int();
        let Some(term) = ctx.get_search_term(term_id) else {
            return PhpArray::new();
        };

        let mut data = PhpArray::new();
        if fields
            .iter()
            .any(|f| f == WpRestSearchController::PROP_ID.as_bytes())
        {
            data.insert(key(WpRestSearchController::PROP_ID), Value::Int(term_id));
        }
        if fields
            .iter()
            .any(|f| f == WpRestSearchController::PROP_TITLE.as_bytes())
        {
            data.insert(
                key(WpRestSearchController::PROP_TITLE),
                Value::String(term.name),
            );
        }
        if fields
            .iter()
            .any(|f| f == WpRestSearchController::PROP_URL.as_bytes())
        {
            let url = ctx.get_term_link_for_search(term_id);
            data.insert(key(WpRestSearchController::PROP_URL), Value::String(url));
        }
        if fields
            .iter()
            .any(|f| f == WpRestSearchController::PROP_TYPE.as_bytes())
        {
            data.insert(
                key(WpRestSearchController::PROP_TYPE),
                Value::String(term.taxonomy),
            );
        }

        data
    }

    /// `WP_REST_Term_Search_Handler::prepare_item_links( $id )`.
    fn prepare_item_links<C: RestSearchContext + 'static>(
        &self,
        ctx: &mut C,
        id: &Value,
    ) -> PhpArray {
        let term_id = id.to_int();
        let Some(term) = ctx.get_search_term(term_id) else {
            return PhpArray::new();
        };

        let mut links = PhpArray::new();
        let type_info = ctx.rest_type_info_for_taxonomy(&term.taxonomy);
        let item_route = rest_get_route_for_term(ctx, term.term_id, type_info.as_ref());
        if truthy(&item_route) {
            let href = ctx.rest_url_for_search(&item_route.to_string_bytes());
            let mut self_link = PhpArray::new();
            self_link.insert(key("href"), Value::String(href));
            self_link.insert(key("embeddable"), Value::Bool(true));
            links.insert(key("self"), Value::Array(self_link));
        }

        let about_path = [b"wp/v2/taxonomies/".as_slice(), &term.taxonomy].concat();
        let about_href = ctx.rest_url_for_search(&about_path);
        let mut about_link = PhpArray::new();
        about_link.insert(key("href"), Value::String(about_href));
        links.insert(key("about"), Value::Array(about_link));

        links
    }
}

/// Port of `WP_REST_Post_Format_Search_Handler`
/// (`wp-includes/rest-api/search/class-wp-rest-post-format-search-handler.php`).
#[derive(Clone, Debug)]
pub struct WpRestPostFormatSearchHandler {
    object_type: Vec<u8>,
    subtypes: PhpArray,
}

impl Default for WpRestPostFormatSearchHandler {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestPostFormatSearchHandler {
    /// `WP_REST_Post_Format_Search_Handler::__construct()`.
    pub fn new() -> Self {
        Self {
            object_type: b"post-format".to_vec(),
            subtypes: PhpArray::new(),
        }
    }
}

impl WpRestSearchHandler for WpRestPostFormatSearchHandler {
    fn get_type(&self) -> &[u8] {
        &self.object_type
    }

    fn get_subtypes(&self) -> &PhpArray {
        &self.subtypes
    }

    /// `WP_REST_Post_Format_Search_Handler::search_items( WP_REST_Request $request )`.
    fn search_items<C: RestSearchContext + 'static>(
        &self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> PhpArray {
        let format_strings = ctx.get_post_format_strings();
        let format_slugs: Vec<Vec<u8>> = format_strings.into_iter().map(|(s, _)| s).collect();

        let mut query_args = PhpArray::new();
        let search = request.get_param(ctx, &text("search"));
        if !php_empty(&search) {
            query_args.insert(key("search"), search);
        }

        let filtered = apply_filters(
            ctx,
            "rest_post_format_search_query",
            Value::Array(query_args),
            &[request_placeholder()],
        );
        let final_args = match filtered {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        };

        let search_filter = final_args
            .get_bytes(b"search")
            .filter(|v| !php_empty(v))
            .map(Value::to_string_bytes);

        let mut found_ids: Vec<Value> = Vec::new();
        for format_slug in format_slugs {
            if let Some(ref needle) = search_filter {
                let format_string = ctx.get_post_format_string(&format_slug);
                let slug_match = stripos_found(&format_slug, needle);
                let string_match = stripos_found(&format_string, needle);
                if !slug_match && !string_match {
                    continue;
                }
            }
            if ctx.get_post_format_link(&format_slug).is_some() {
                found_ids.push(Value::String(format_slug));
            }
        }

        let page = request.get_param(ctx, &text("page")).to_int();
        let per_page = request.get_param(ctx, &text("per_page")).to_int();

        let total = found_ids.len() as i64;
        let sliced = php_array_slice(&found_ids, (page - 1) * per_page, per_page);

        let mut out = PhpArray::new();
        out.insert(key(RESULT_IDS), Value::Array(sliced));
        out.insert(key(RESULT_TOTAL), Value::Int(total));
        out
    }

    /// `WP_REST_Post_Format_Search_Handler::prepare_item( $id, array $fields )`.
    fn prepare_item<C: RestSearchContext + 'static>(
        &self,
        ctx: &mut C,
        id: &Value,
        fields: &[Vec<u8>],
    ) -> PhpArray {
        let slug = id.to_string_bytes();
        let mut data = PhpArray::new();

        if fields
            .iter()
            .any(|f| f == WpRestSearchController::PROP_ID.as_bytes())
        {
            data.insert(key(WpRestSearchController::PROP_ID), id.clone());
        }
        if fields
            .iter()
            .any(|f| f == WpRestSearchController::PROP_TITLE.as_bytes())
        {
            let title = ctx.get_post_format_string(&slug);
            data.insert(
                key(WpRestSearchController::PROP_TITLE),
                Value::String(title),
            );
        }
        if fields
            .iter()
            .any(|f| f == WpRestSearchController::PROP_URL.as_bytes())
        {
            let url = match ctx.get_post_format_link(&slug) {
                Some(u) => Value::String(u),
                None => Value::Bool(false),
            };
            data.insert(key(WpRestSearchController::PROP_URL), url);
        }
        if fields
            .iter()
            .any(|f| f == WpRestSearchController::PROP_TYPE.as_bytes())
        {
            data.insert(
                key(WpRestSearchController::PROP_TYPE),
                Value::String(self.object_type.clone()),
            );
        }

        data
    }

    /// `WP_REST_Post_Format_Search_Handler::prepare_item_links( $id )`.
    fn prepare_item_links<C: RestSearchContext + 'static>(
        &self,
        _ctx: &mut C,
        _id: &Value,
    ) -> PhpArray {
        PhpArray::new()
    }
}

/// Heterogeneous search handler enum registered on `WpRestSearchController`.
#[derive(Clone, Debug)]
pub enum SearchHandler {
    Post(WpRestPostSearchHandler),
    Term(WpRestTermSearchHandler),
    PostFormat(WpRestPostFormatSearchHandler),
    Custom(WpRestCustomSearchHandler),
}

impl SearchHandler {
    pub fn get_type(&self) -> &[u8] {
        match self {
            Self::Post(h) => &h.object_type,
            Self::Term(h) => &h.object_type,
            Self::PostFormat(h) => &h.object_type,
            Self::Custom(h) => &h.object_type,
        }
    }

    pub fn get_subtypes(&self) -> &PhpArray {
        match self {
            Self::Post(h) => &h.subtypes,
            Self::Term(h) => &h.subtypes,
            Self::PostFormat(h) => &h.subtypes,
            Self::Custom(h) => &h.subtypes,
        }
    }

    pub fn search_items<C: RestSearchContext + 'static>(
        &self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> PhpArray {
        match self {
            Self::Post(h) => h.search_items(ctx, request),
            Self::Term(h) => h.search_items(ctx, request),
            Self::PostFormat(h) => h.search_items(ctx, request),
            Self::Custom(h) => h.search_items(ctx, request),
        }
    }

    pub fn prepare_item<C: RestSearchContext + 'static>(
        &self,
        ctx: &mut C,
        id: &Value,
        fields: &[Vec<u8>],
    ) -> PhpArray {
        match self {
            Self::Post(h) => h.prepare_item(ctx, id, fields),
            Self::Term(h) => h.prepare_item(ctx, id, fields),
            Self::PostFormat(h) => h.prepare_item(ctx, id, fields),
            Self::Custom(h) => h.prepare_item(ctx, id, fields),
        }
    }

    pub fn prepare_item_links<C: RestSearchContext + 'static>(
        &self,
        ctx: &mut C,
        id: &Value,
    ) -> PhpArray {
        match self {
            Self::Post(h) => h.prepare_item_links(ctx, id),
            Self::Term(h) => h.prepare_item_links(ctx, id),
            Self::PostFormat(h) => h.prepare_item_links(ctx, id),
            Self::Custom(h) => h.prepare_item_links(ctx, id),
        }
    }
}

/// Entry passed to `WP_REST_Search_Controller::__construct( array $search_handlers )`.
#[derive(Clone, Debug)]
pub enum SearchHandlerInput {
    Valid(SearchHandler),
    Invalid,
}

/// Result of a controller method that returns `WP_REST_Response|WP_Error`.
#[derive(Clone, Debug)]
pub enum RestOutcome {
    Response(WpRestResponse),
    Error(Value),
}

/// Port of `WP_REST_Search_Controller`
/// (`wp-includes/rest-api/endpoints/class-wp-rest-search-controller.php`).
#[derive(Clone, Debug)]
pub struct WpRestSearchController {
    pub base: WpRestController,
    search_handlers: Vec<(Vec<u8>, SearchHandler)>,
}

impl WpRestSearchController {
    pub const PROP_ID: &'static str = "id";
    pub const PROP_TITLE: &'static str = "title";
    pub const PROP_URL: &'static str = "url";
    pub const PROP_TYPE: &'static str = "type";
    pub const PROP_SUBTYPE: &'static str = "subtype";
    pub const TYPE_ANY: &'static str = "any";

    /// `WP_REST_Search_Controller::__construct( array $search_handlers )`.
    pub fn new<C: RestSearchContext>(
        ctx: &mut C,
        search_handlers: Vec<SearchHandlerInput>,
    ) -> Self {
        let mut base = WpRestController::new();
        base.namespace = text("wp/v2");
        base.rest_base = text("search");

        let mut map: Vec<(Vec<u8>, SearchHandler)> = Vec::new();
        for entry in search_handlers {
            match entry {
                SearchHandlerInput::Invalid => {
                    doing_it_wrong(
                        ctx,
                        b"WP_REST_Search_Controller::__construct",
                        b"REST search handlers must extend the WP_REST_Search_Handler class.",
                        b"5.0.0",
                        ctx.wp_debug(),
                    );
                }
                SearchHandlerInput::Valid(handler) => {
                    let ty = handler.get_type().to_vec();
                    if let Some((_, existing)) = map.iter_mut().find(|(k, _)| k == &ty) {
                        *existing = handler;
                    } else {
                        map.push((ty, handler));
                    }
                }
            }
        }

        let mut controller = Self {
            base,
            search_handlers: map,
        };
        let schema = controller.build_base_schema();
        controller.base.base_schema = schema;
        controller
    }

    fn collect_types_and_subtypes(&self) -> (PhpArray, PhpArray) {
        let mut types_raw = PhpArray::new();
        let mut subtypes_raw = PhpArray::new();
        for (i, (_, handler)) in self.search_handlers.iter().enumerate() {
            types_raw.insert(
                Key::Int(i as i64),
                Value::String(handler.get_type().to_vec()),
            );
            subtypes_raw = array_merge_sequential(&subtypes_raw, handler.get_subtypes());
        }
        (
            array_unique_string_preserve_keys(&types_raw),
            array_unique_string_preserve_keys(&subtypes_raw),
        )
    }

    fn build_base_schema(&self) -> PhpArray {
        let (types, subtypes) = self.collect_types_and_subtypes();
        let mut ctx_ve = PhpArray::new();
        ctx_ve.insert(Key::Int(0), text("view"));
        ctx_ve.insert(Key::Int(1), text("embed"));

        let mut id_types = PhpArray::new();
        id_types.insert(Key::Int(0), text("integer"));
        id_types.insert(Key::Int(1), text("string"));

        let mut props = PhpArray::new();

        let mut p_id = PhpArray::new();
        p_id.insert(
            key("description"),
            text("Unique identifier for the object."),
        );
        p_id.insert(key("type"), Value::Array(id_types));
        p_id.insert(key("context"), Value::Array(ctx_ve.clone()));
        p_id.insert(key("readonly"), Value::Bool(true));
        props.insert(key(Self::PROP_ID), Value::Array(p_id));

        let mut p_title = PhpArray::new();
        p_title.insert(key("description"), text("The title for the object."));
        p_title.insert(key("type"), text("string"));
        p_title.insert(key("context"), Value::Array(ctx_ve.clone()));
        p_title.insert(key("readonly"), Value::Bool(true));
        props.insert(key(Self::PROP_TITLE), Value::Array(p_title));

        let mut p_url = PhpArray::new();
        p_url.insert(key("description"), text("URL to the object."));
        p_url.insert(key("type"), text("string"));
        p_url.insert(key("format"), text("uri"));
        p_url.insert(key("context"), Value::Array(ctx_ve.clone()));
        p_url.insert(key("readonly"), Value::Bool(true));
        props.insert(key(Self::PROP_URL), Value::Array(p_url));

        let mut p_type = PhpArray::new();
        p_type.insert(key("description"), text("Object type."));
        p_type.insert(key("type"), text("string"));
        p_type.insert(key("enum"), Value::Array(types));
        p_type.insert(key("context"), Value::Array(ctx_ve.clone()));
        p_type.insert(key("readonly"), Value::Bool(true));
        props.insert(key(Self::PROP_TYPE), Value::Array(p_type));

        let mut p_subtype = PhpArray::new();
        p_subtype.insert(key("description"), text("Object subtype."));
        p_subtype.insert(key("type"), text("string"));
        p_subtype.insert(key("enum"), Value::Array(subtypes));
        p_subtype.insert(key("context"), Value::Array(ctx_ve));
        p_subtype.insert(key("readonly"), Value::Bool(true));
        props.insert(key(Self::PROP_SUBTYPE), Value::Array(p_subtype));

        let mut schema = PhpArray::new();
        schema.insert(
            key("$schema"),
            text("http://json-schema.org/draft-04/schema#"),
        );
        schema.insert(key("title"), text("search-result"));
        schema.insert(key("type"), text("object"));
        schema.insert(key("properties"), Value::Array(props));
        schema
    }

    /// `WP_REST_Search_Controller::register_routes()`.
    pub fn register_routes<C: RestSearchContext>(
        &mut self,
        ctx: &mut C,
        server: &mut RestServerRegistry,
    ) {
        let mut endpoint = PhpArray::new();
        endpoint.insert(key("methods"), text("GET"));
        endpoint.insert(
            key("callback"),
            instance_callable("WP_REST_Search_Controller", "get_items"),
        );
        endpoint.insert(
            key("permission_callback"),
            instance_callable("WP_REST_Search_Controller", "get_items_permission_check"),
        );
        endpoint.insert(key("args"), Value::Array(self.get_collection_params(ctx)));

        let mut route_args = PhpArray::new();
        route_args.insert(Key::Int(0), Value::Array(endpoint));
        route_args.insert(
            key("schema"),
            instance_callable("WP_REST_Search_Controller", "get_public_item_schema"),
        );

        let route =
            Value::String([b"/".as_slice(), &self.base.rest_base.to_string_bytes()].concat());
        let init_done = ctx.rest_api_init_done();
        register_rest_route(
            ctx,
            server,
            &self.base.namespace,
            &route,
            &Value::Array(route_args),
            false,
            init_done,
        );
    }

    /// `WP_REST_Search_Controller::get_items_permission_check( $request )`.
    pub fn get_items_permission_check(&self, _request: &WpRestRequest) -> Value {
        Value::Bool(true)
    }

    /// `WP_REST_Search_Controller::get_item_schema()`.
    pub fn get_item_schema<C: RestSearchContext>(&mut self, ctx: &C) -> PhpArray {
        let schema = match &self.base.schema {
            Some(cached) => cached.clone(),
            None => {
                let s = self.build_base_schema();
                self.base.schema = Some(s.clone());
                self.base.base_schema = s.clone();
                s
            }
        };
        self.base
            .add_additional_fields_schema(schema, ctx.additional_fields())
    }

    /// `WP_REST_Search_Controller::get_collection_params()`.
    pub fn get_collection_params<C: RestSearchContext>(&mut self, ctx: &C) -> PhpArray {
        // Ensure base_schema is synced before parent::get_collection_params calls get_context_param.
        let _ = self.get_item_schema(ctx);
        let (types, subtypes) = self.collect_types_and_subtypes();
        let mut query_params = self.base.get_collection_params(ctx.additional_fields());

        if let Some(Value::Array(mut ctx_param)) = query_params.get_bytes(b"context").cloned() {
            ctx_param.insert(key("default"), text("view"));
            query_params.insert(key("context"), Value::Array(ctx_param));
        }

        let first_type = types.get(&Key::Int(0)).cloned().unwrap_or(Value::Null);
        let mut type_param = PhpArray::new();
        type_param.insert(key("default"), first_type);
        type_param.insert(
            key("description"),
            text("Limit results to items of an object type."),
        );
        type_param.insert(key("type"), text("string"));
        type_param.insert(key("enum"), Value::Array(types));
        query_params.insert(key(Self::PROP_TYPE), Value::Array(type_param));

        let mut any_arr = PhpArray::new();
        any_arr.insert(Key::Int(0), text(Self::TYPE_ANY));
        let subtype_enum = array_merge_sequential(&subtypes, &any_arr);
        let mut subtype_items = PhpArray::new();
        subtype_items.insert(key("enum"), Value::Array(subtype_enum));
        subtype_items.insert(key("type"), text("string"));

        let mut subtype_param = PhpArray::new();
        subtype_param.insert(key("default"), text(Self::TYPE_ANY));
        subtype_param.insert(
            key("description"),
            text("Limit results to items of one or more object subtypes."),
        );
        subtype_param.insert(key("type"), text("array"));
        subtype_param.insert(key("items"), Value::Array(subtype_items));
        subtype_param.insert(
            key("sanitize_callback"),
            instance_callable("WP_REST_Search_Controller", "sanitize_subtypes"),
        );
        query_params.insert(key(Self::PROP_SUBTYPE), Value::Array(subtype_param));

        let mut int_items = PhpArray::new();
        int_items.insert(key("type"), text("integer"));

        let mut exclude_param = PhpArray::new();
        exclude_param.insert(
            key("description"),
            text("Ensure result set excludes specific IDs."),
        );
        exclude_param.insert(key("type"), text("array"));
        exclude_param.insert(key("items"), Value::Array(int_items.clone()));
        exclude_param.insert(key("default"), Value::Array(PhpArray::new()));
        query_params.insert(key("exclude"), Value::Array(exclude_param));

        let mut include_param = PhpArray::new();
        include_param.insert(
            key("description"),
            text("Limit result set to specific IDs."),
        );
        include_param.insert(key("type"), text("array"));
        include_param.insert(key("items"), Value::Array(int_items));
        include_param.insert(key("default"), Value::Array(PhpArray::new()));
        query_params.insert(key("include"), Value::Array(include_param));

        query_params
    }

    /// `WP_REST_Search_Controller::get_search_handler( $request )`.
    pub fn get_search_handler<C: RestSearchContext>(
        &self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> Result<&SearchHandler, Value> {
        let ty = request.get_param(ctx, &text(Self::PROP_TYPE));
        let Value::String(ty_bytes) = ty else {
            return Err(wp_error_object(
                "rest_search_invalid_type",
                "Invalid type parameter.",
                400,
            ));
        };
        if ty_bytes.is_empty() || ty_bytes == b"0" {
            return Err(wp_error_object(
                "rest_search_invalid_type",
                "Invalid type parameter.",
                400,
            ));
        }
        self.search_handlers
            .iter()
            .find(|(k, _)| k == &ty_bytes)
            .map(|(_, h)| h)
            .ok_or_else(|| {
                wp_error_object("rest_search_invalid_type", "Invalid type parameter.", 400)
            })
    }

    /// `WP_REST_Search_Controller::sanitize_subtypes( $subtypes, $request, $parameter )`.
    pub fn sanitize_subtypes<C: RestSearchContext>(
        &self,
        ctx: &mut C,
        subtypes: &Value,
        request: &mut WpRestRequest,
        parameter: &[u8],
    ) -> Value {
        let parsed = wp_parse_slug_list(ctx, subtypes);
        let parsed = rest_parse_request_arg(ctx, &Value::Array(parsed), request, parameter);
        if is_wp_error(&parsed) {
            return parsed;
        }
        let Value::Array(subtypes_arr) = parsed else {
            return parsed;
        };

        if in_array_strict(&text(Self::TYPE_ANY), &subtypes_arr) {
            let mut any_only = PhpArray::new();
            any_only.insert(Key::Int(0), text(Self::TYPE_ANY));
            return Value::Array(any_only);
        }

        let handler = match self.get_search_handler(ctx, request) {
            Ok(h) => h,
            Err(err) => return err,
        };

        let allowed: Vec<Vec<u8>> = handler
            .get_subtypes()
            .iter()
            .map(|(_, v)| v.to_string_bytes())
            .collect();
        let mut out = PhpArray::new();
        for (k, v) in subtypes_arr.iter() {
            let s = v.to_string_bytes();
            if allowed.contains(&s) {
                out.insert(k.clone(), v.clone());
            }
        }
        Value::Array(out)
    }

    /// `WP_REST_Search_Controller::prepare_item_for_response( $item, $request )`.
    pub fn prepare_item_for_response<C: RestSearchContext + 'static>(
        &mut self,
        ctx: &mut C,
        item: &Value,
        request: &mut WpRestRequest,
    ) -> WpRestResponse {
        let handler = match self.get_search_handler(ctx, request) {
            Ok(h) => h.clone(),
            Err(_) => {
                return WpRestResponse::new(
                    Value::Null,
                    &Value::Int(200),
                    Value::Array(PhpArray::new()),
                );
            }
        };

        let additional = ctx.additional_fields().clone();
        let fields_arr = self.base.get_fields_for_response(ctx, request, &additional);
        let fields: Vec<Vec<u8>> = fields_arr
            .iter()
            .map(|(_, v)| v.to_string_bytes())
            .collect();

        let mut data = handler.prepare_item(ctx, item, &fields);
        let additional_fields = self.base.get_additional_fields(None, &additional);
        let object_type = self.base.get_object_type(&additional);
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
            if !rest_is_field_included(&field_bytes, &fields) {
                continue;
            }
            let val =
                ctx.invoke_additional_field_get(get_cb, &data, &field_bytes, request, &object_type);
            data.insert(field_name.clone(), val);
        }

        let ctx_param = request.get_param(ctx, &text("context"));
        let context = if !php_empty(&ctx_param) {
            ctx_param.to_string_bytes()
        } else {
            b"view".to_vec()
        };
        let filtered =
            self.base
                .filter_response_by_context(ctx, &Value::Array(data), &context, &additional);

        let mut response =
            WpRestResponse::new(filtered, &Value::Int(200), Value::Array(PhpArray::new()));

        if rest_is_field_included(b"_links", &fields)
            || rest_is_field_included(b"_embedded", &fields)
        {
            let mut links = handler.prepare_item_links(ctx, item);
            let coll_path = [
                self.base.namespace.to_string_bytes(),
                b"/".to_vec(),
                self.base.rest_base.to_string_bytes(),
            ]
            .concat();
            let coll_href = ctx.rest_url_for_search(&coll_path);
            let mut coll_link = PhpArray::new();
            coll_link.insert(key("href"), Value::String(coll_href));
            links.insert(key("collection"), Value::Array(coll_link));
            response.add_links(&links);
        }

        response
    }

    /// `WP_REST_Search_Controller::get_items( $request )`.
    pub fn get_items<C: RestSearchContext + 'static>(
        &mut self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> RestOutcome {
        let handler = match self.get_search_handler(ctx, request) {
            Ok(h) => h.clone(),
            Err(err) => return RestOutcome::Error(err),
        };

        let result = handler.search_items(ctx, request);
        let ids_valid = matches!(
            result.get_bytes(RESULT_IDS.as_bytes()),
            Some(Value::Array(_))
        );
        let total_valid = result
            .get_bytes(RESULT_TOTAL.as_bytes())
            .is_some_and(|v| !matches!(v, Value::Null));
        if !ids_valid || !total_valid {
            return RestOutcome::Error(wp_error_object(
                "rest_search_handler_error",
                "Internal search handler error.",
                500,
            ));
        }

        let ids = match result.get_bytes(RESULT_IDS.as_bytes()) {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };

        let is_head = request.is_method(b"HEAD");
        let mut results = PhpArray::new();
        if !is_head {
            for (idx, (_, id)) in ids.iter().enumerate() {
                let data = self.prepare_item_for_response(ctx, id, request);
                let item = self.base.prepare_response_for_collection(ctx, &data);
                results.insert(Key::Int(idx as i64), Value::Array(item));
            }
        }

        let total = result
            .get_bytes(RESULT_TOTAL.as_bytes())
            .map_or(0, Value::to_int);
        let page = request.get_param(ctx, &text("page")).to_int();
        let per_page = request.get_param(ctx, &text("per_page")).to_int();
        let max_pages = if per_page > 0 {
            ((total as f64) / (per_page as f64)).ceil() as i64
        } else {
            0
        };

        if page > max_pages && total > 0 {
            return RestOutcome::Error(wp_error_object(
                "rest_search_invalid_page_number",
                "The page number requested is larger than the number of pages available.",
                400,
            ));
        }

        let mut response = if is_head {
            WpRestResponse::new(
                Value::Array(PhpArray::new()),
                &Value::Int(200),
                Value::Array(PhpArray::new()),
            )
        } else {
            WpRestResponse::new(
                Value::Array(results),
                &Value::Int(200),
                Value::Array(PhpArray::new()),
            )
        };
        response.header(&text("X-WP-Total"), &Value::Int(total), true);
        response.header(&text("X-WP-TotalPages"), &Value::Int(max_pages), true);

        let query_params = request.get_query_params().clone();
        let encoded = urlencode_deep(query_params);
        let coll_path = [
            self.base.namespace.to_string_bytes(),
            b"/".to_vec(),
            self.base.rest_base.to_string_bytes(),
        ]
        .concat();
        let coll_url = ctx.rest_url_for_search(&coll_path);
        let arg_pairs: Vec<(Vec<u8>, Value)> = match encoded {
            Value::Array(a) => a
                .iter()
                .map(|(k, v)| {
                    let kb = match k {
                        Key::Int(n) => n.to_string().into_bytes(),
                        Key::String(s) => s.clone(),
                    };
                    (kb, v.clone())
                })
                .collect(),
            _ => Vec::new(),
        };
        let base = add_query_arg(ctx, &arg_pairs, &coll_url).unwrap_or(coll_url);

        if page > 1
            && let Ok(prev_link) =
                add_query_arg(ctx, &[(b"page".to_vec(), Value::Int(page - 1))], &base)
        {
            response.link_header(b"prev", &prev_link, &PhpArray::new());
        }
        if page < max_pages
            && let Ok(next_link) =
                add_query_arg(ctx, &[(b"page".to_vec(), Value::Int(page + 1))], &base)
        {
            response.link_header(b"next", &next_link, &PhpArray::new());
        }

        RestOutcome::Response(response)
    }
}
