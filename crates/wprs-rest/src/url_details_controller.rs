//! Port of `WP_REST_URL_Details_Controller` from pinned
//! `wp-includes/rest-api/endpoints/class-wp-rest-url-details-controller.php`.

use crate::controller::WpRestController;
use crate::request::WpRestRequest;
use crate::response::WpRestResponse;
use crate::rest_misc::rest_is_field_included;
use crate::search_controller::RestOutcome;
use crate::server_registry::{RestServerRegistry, register_rest_route};
use crate::sidebars_controller::{pack_response, unpack_response};
use wprs_formatting::escaping::EscapeContext;
use wprs_formatting::html401::html_entity_decode_quotes;
use wprs_formatting::links::make_absolute_url;
use wprs_formatting::text::strip_all_tags;
use wprs_formatting::url::UrlContext;
use wprs_formatting::url_parse::wp_parse_url;
use wprs_hooks::apply_filters;
use wprs_php::functions::md5_hex;
use wprs_php::pcre::{preg_match, preg_match_all};
use wprs_php::{Key, PhpArray, Value};

/// `150 * KB_IN_BYTES`.
const DEFAULT_LIMIT_RESPONSE_SIZE: i64 = 150 * 1024;
/// `HOUR_IN_SECONDS`.
const DEFAULT_CACHE_TTL: i64 = 3600;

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

fn is_wp_error(v: &Value) -> bool {
    matches!(v, Value::Object { class, .. } if class == "WP_Error")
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

fn request_placeholder() -> Value {
    Value::Object {
        class: "WP_REST_Request".into(),
        properties: PhpArray::new(),
    }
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

fn untrailingslashit(mut bytes: Vec<u8>) -> Vec<u8> {
    while matches!(bytes.last(), Some(b'/' | b'\\')) {
        bytes.pop();
    }
    bytes
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Host context required by [`WpRestUrlDetailsController`].
pub trait RestUrlDetailsContext: EscapeContext + UrlContext {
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

    /// `edit_posts` capability for each `show_in_rest => true` post type.
    fn rest_post_type_edit_caps(&self) -> Vec<String>;

    /// `get_bloginfo( 'version' )`.
    fn bloginfo_version(&self) -> String;

    /// `get_bloginfo( 'url' )`.
    fn bloginfo_url(&self) -> String;

    /// `wp_safe_remote_get( $url, $args )`: returns either `(status_code, body_bytes)` or a `WP_Error`.
    fn safe_remote_get(&mut self, url: &[u8], args: &PhpArray) -> Result<(i64, Vec<u8>), Value>;

    /// `get_site_transient( $key )`.
    fn get_site_transient(&self, transient_key: &str) -> Value;

    /// `set_site_transient( $key, $value, $expiration )`.
    fn set_site_transient(&mut self, transient_key: &str, value: Value, expiration: i64) -> bool;
}

/// Port of `WP_REST_URL_Details_Controller`.
#[derive(Clone, Debug)]
pub struct WpRestUrlDetailsController {
    pub base: WpRestController,
}

impl Default for WpRestUrlDetailsController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestUrlDetailsController {
    /// `WP_REST_URL_Details_Controller::__construct()`.
    pub fn new() -> Self {
        let mut base = WpRestController::new();
        base.namespace = text("wp-block-editor/v1");
        base.rest_base = text("url-details");
        base.base_schema = Self::build_base_schema();
        Self { base }
    }

    fn auth_required_code<C: RestUrlDetailsContext>(ctx: &C) -> i64 {
        if ctx.is_user_logged_in() { 403 } else { 401 }
    }

    fn build_base_schema() -> PhpArray {
        let ctx_all = list_of_strs(&["view", "edit", "embed"]);
        let properties = assoc(vec![
            (
                "title",
                Value::Array(assoc(vec![
                    (
                        "description",
                        text("The contents of the <title> element from the URL."),
                    ),
                    ("type", text("string")),
                    ("context", ctx_all.clone()),
                    ("readonly", Value::Bool(true)),
                ])),
            ),
            (
                "icon",
                Value::Array(assoc(vec![
                    (
                        "description",
                        text(
                            "The favicon image link of the <link rel=\"icon\"> element from the URL.",
                        ),
                    ),
                    ("type", text("string")),
                    ("format", text("uri")),
                    ("context", ctx_all.clone()),
                    ("readonly", Value::Bool(true)),
                ])),
            ),
            (
                "description",
                Value::Array(assoc(vec![
                    (
                        "description",
                        text(
                            "The content of the <meta name=\"description\"> element from the URL.",
                        ),
                    ),
                    ("type", text("string")),
                    ("context", ctx_all.clone()),
                    ("readonly", Value::Bool(true)),
                ])),
            ),
            (
                "image",
                Value::Array(assoc(vec![
                    (
                        "description",
                        text(
                            "The Open Graph image link of the <meta property=\"og:image\"> or <meta property=\"og:image:url\"> element from the URL.",
                        ),
                    ),
                    ("type", text("string")),
                    ("format", text("uri")),
                    ("context", ctx_all),
                    ("readonly", Value::Bool(true)),
                ])),
            ),
        ]);

        assoc(vec![
            ("$schema", text("http://json-schema.org/draft-04/schema#")),
            ("title", text("url-details")),
            ("type", text("object")),
            ("properties", Value::Array(properties)),
        ])
    }

    /// `WP_REST_URL_Details_Controller::register_routes()`.
    pub fn register_routes<C: RestUrlDetailsContext>(
        &mut self,
        ctx: &mut C,
        server: &mut RestServerRegistry,
    ) {
        let init_done = ctx.rest_api_init_done();
        let base_path =
            Value::String([b"/".as_slice(), &self.base.rest_base.to_string_bytes()].concat());

        let url_arg = assoc(vec![
            ("required", Value::Bool(true)),
            ("description", text("The URL to process.")),
            ("validate_callback", text("wp_http_validate_url")),
            ("sanitize_callback", text("sanitize_url")),
            ("type", text("string")),
            ("format", text("uri")),
        ]);
        let args = assoc(vec![("url", Value::Array(url_arg))]);

        // Note: in pinned WP 7.1.4, `'schema'` is placed inside the inner endpoint array.
        let endpoint = assoc(vec![
            ("methods", text("GET")),
            (
                "callback",
                instance_callable("WP_REST_URL_Details_Controller", "parse_url_details"),
            ),
            ("args", Value::Array(args)),
            (
                "permission_callback",
                instance_callable("WP_REST_URL_Details_Controller", "permissions_check"),
            ),
            (
                "schema",
                instance_callable("WP_REST_URL_Details_Controller", "get_public_item_schema"),
            ),
        ]);

        let mut route_args = PhpArray::new();
        route_args.insert(Key::Int(0), Value::Array(endpoint));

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

    /// `WP_REST_URL_Details_Controller::get_item_schema()`.
    pub fn get_item_schema<C: RestUrlDetailsContext>(&mut self, ctx: &C) -> PhpArray {
        let additional = ctx.additional_fields();
        if let Some(cached) = self.base.schema.clone() {
            return self.base.add_additional_fields_schema(cached, additional);
        }
        let schema = Self::build_base_schema();
        self.base.base_schema = schema.clone();
        self.base.schema = Some(schema.clone());
        self.base.add_additional_fields_schema(schema, additional)
    }

    /// `WP_REST_URL_Details_Controller::get_public_item_schema()`.
    pub fn get_public_item_schema<C: RestUrlDetailsContext>(&mut self, ctx: &C) -> PhpArray {
        let _ = self.get_item_schema(ctx);
        self.base.get_public_item_schema(ctx.additional_fields())
    }

    /// `WP_REST_URL_Details_Controller::parse_url_details( $request )`.
    pub fn parse_url_details<C: RestUrlDetailsContext>(
        &mut self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> RestOutcome {
        let raw_url = request.get_param(ctx, &text("url")).to_string_bytes();
        let url_bytes = untrailingslashit(raw_url);
        let url_val = Value::String(url_bytes.clone());

        if php_empty(&url_val) {
            return RestOutcome::Error(wp_error_object("rest_invalid_url", "Invalid URL", 404));
        }

        let cache_key = self.build_cache_key_for_url(&url_bytes);
        let cached_response = self.get_cache(ctx, &cache_key);

        let remote_url_response = if !php_empty(&cached_response) {
            cached_response
        } else {
            let fetched = self.get_remote_url(ctx, &url_bytes);
            if is_wp_error(&fetched) || php_empty(&fetched) {
                return if is_wp_error(&fetched) {
                    RestOutcome::Error(fetched)
                } else {
                    RestOutcome::Response(WpRestResponse::new(
                        fetched,
                        &Value::Int(200),
                        Value::Array(PhpArray::new()),
                    ))
                };
            }
            self.set_cache(ctx, &cache_key, fetched.clone());
            fetched
        };

        let remote_bytes = remote_url_response.to_string_bytes();
        let html_head = self.get_document_head(&remote_bytes);
        let meta_elements = self.get_meta_with_content_elements(&html_head);

        let _ = self.get_item_schema(ctx);
        let mut data = assoc(vec![
            ("title", Value::String(self.get_title(&html_head))),
            ("icon", Value::String(self.get_icon(&html_head, &url_bytes))),
            (
                "description",
                Value::String(self.get_description(&meta_elements)),
            ),
            (
                "image",
                Value::String(self.get_image(&meta_elements, &url_bytes)),
            ),
        ]);

        let additional = ctx.additional_fields().clone();
        let fields_arr = self.base.get_fields_for_response(ctx, request, &additional);
        let fields: Vec<Vec<u8>> = fields_arr
            .iter()
            .map(|(_, v)| v.to_string_bytes())
            .collect();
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

        let response = WpRestResponse::new(
            Value::Array(data),
            &Value::Int(200),
            Value::Array(PhpArray::new()),
        );
        let filtered = apply_filters(
            ctx,
            "rest_prepare_url_details",
            pack_response(&response),
            &[url_val, request_placeholder(), remote_url_response],
        );
        if is_wp_error(&filtered) {
            return RestOutcome::Error(filtered);
        }
        RestOutcome::Response(unpack_response(filtered, response))
    }

    /// `WP_REST_URL_Details_Controller::permissions_check()`.
    pub fn permissions_check<C: RestUrlDetailsContext>(&self, ctx: &C) -> Value {
        if ctx.current_user_can("edit_posts") {
            return Value::Bool(true);
        }

        for cap in ctx.rest_post_type_edit_caps() {
            if ctx.current_user_can(&cap) {
                return Value::Bool(true);
            }
        }

        wp_error_object(
            "rest_cannot_view_url_details",
            "Sorry, you are not allowed to process remote URLs.",
            Self::auth_required_code(ctx),
        )
    }

    /// `WP_REST_URL_Details_Controller::get_remote_url( $url )`.
    pub fn get_remote_url<C: RestUrlDetailsContext>(&self, ctx: &mut C, url: &[u8]) -> Value {
        let modified_user_agent = format!(
            "WP-URLDetails/{} (+{})",
            ctx.bloginfo_version(),
            ctx.bloginfo_url()
        );
        let args = assoc(vec![
            (
                "limit_response_size",
                Value::Int(DEFAULT_LIMIT_RESPONSE_SIZE),
            ),
            ("user-agent", text(&modified_user_agent)),
        ]);

        let filtered_args = apply_filters(
            ctx,
            "rest_url_details_http_request_args",
            Value::Array(args.clone()),
            &[Value::String(url.to_vec())],
        );
        let effective_args = match filtered_args {
            Value::Array(a) => a,
            _ => args,
        };

        let (status_code, body) = match ctx.safe_remote_get(url, &effective_args) {
            Ok(pair) => pair,
            Err(_) => {
                return wp_error_object(
                    "no_response",
                    "URL not found. Response returned a non-200 status code for this URL.",
                    404,
                );
            }
        };

        if status_code != 200 {
            return wp_error_object(
                "no_response",
                "URL not found. Response returned a non-200 status code for this URL.",
                404,
            );
        }

        let body_val = Value::String(body);
        if php_empty(&body_val) {
            return wp_error_object(
                "no_content",
                "Unable to retrieve body from response at this URL.",
                404,
            );
        }

        body_val
    }

    /// `WP_REST_URL_Details_Controller::get_title( $html )`.
    pub fn get_title(&self, html: &[u8]) -> Vec<u8> {
        let pattern = br"#<title[^>]*>(.*?)<\s*/\s*title>#is";
        let Ok(Some(groups)) = preg_match(pattern, html) else {
            return Vec::new();
        };
        let Some((a, b)) = groups.get(1).copied().flatten() else {
            return Vec::new();
        };
        let matched = &html[a..b];
        if matched.is_empty() || matched == b"0" {
            return Vec::new();
        }
        let trimmed = php_trim_ascii(matched);
        self.prepare_metadata_for_output(&trimmed)
    }

    /// `WP_REST_URL_Details_Controller::get_icon( $html, $url )`.
    pub fn get_icon(&self, html: &[u8], url: &[u8]) -> Vec<u8> {
        let elem_pattern =
            br#"#<link\s[^>]*rel=(?:["']??)\s*(?:icon|shortcut icon|icon shortcut)\s*(?:["']??)[^>]*\/?>#isU"#;
        let Ok(Some(elem_groups)) = preg_match(elem_pattern, html) else {
            return Vec::new();
        };
        let Some((ea, eb)) = elem_groups.first().copied().flatten() else {
            return Vec::new();
        };
        let element = php_trim_ascii(&html[ea..eb]);
        if element.is_empty() || element == b"0" {
            return Vec::new();
        }

        let href_pattern = br#"#href=(["']??)([^" >]*?)\1[^>]*#isU"#;
        let Ok(Some(icon_groups)) = preg_match(href_pattern, &element) else {
            return Vec::new();
        };
        let Some((ia, ib)) = icon_groups.get(2).copied().flatten() else {
            return Vec::new();
        };
        let raw_icon = &element[ia..ib];
        if raw_icon.is_empty() || raw_icon == b"0" {
            return Vec::new();
        }
        let icon = php_trim_ascii(raw_icon);

        if let Value::Array(parsed_icon) = wp_parse_url(&icon, -1)
            && matches!(parsed_icon.get(&key("scheme")), Some(Value::String(s)) if s == b"data")
        {
            return icon;
        }

        if url.is_empty() {
            return icon;
        }

        if let Value::Array(parsed_url) = wp_parse_url(url, -1)
            && let (Some(Value::String(scheme)), Some(Value::String(host))) =
                (parsed_url.get(&key("scheme")), parsed_url.get(&key("host")))
        {
            let mut root_url = Vec::with_capacity(scheme.len() + 3 + host.len() + 1);
            root_url.extend_from_slice(scheme);
            root_url.extend_from_slice(b"://");
            root_url.extend_from_slice(host);
            root_url.push(b'/');
            return make_absolute_url(&icon, &root_url);
        }

        icon
    }

    /// `WP_REST_URL_Details_Controller::get_description( $meta_elements )`.
    pub fn get_description(&self, meta_elements: &PhpArray) -> Vec<u8> {
        let first = meta_elements.get(&Key::Int(0)).unwrap_or(&Value::Null);
        if php_empty(first) {
            return Vec::new();
        }

        let description = self.get_metadata_from_meta_element(
            meta_elements,
            "name",
            "(?:description|og:description)",
        );

        if description.is_empty() {
            return Vec::new();
        }

        self.prepare_metadata_for_output(&description)
    }

    /// `WP_REST_URL_Details_Controller::get_image( $meta_elements, $url )`.
    pub fn get_image(&self, meta_elements: &PhpArray, url: &[u8]) -> Vec<u8> {
        let image = self.get_metadata_from_meta_element(
            meta_elements,
            "property",
            "(?:og:image|og:image:url)",
        );

        if image.is_empty() {
            return Vec::new();
        }

        if let Value::Array(parsed_url) = wp_parse_url(url, -1)
            && let (Some(Value::String(scheme)), Some(Value::String(host))) =
                (parsed_url.get(&key("scheme")), parsed_url.get(&key("host")))
        {
            let mut root_url = Vec::with_capacity(scheme.len() + 3 + host.len() + 1);
            root_url.extend_from_slice(scheme);
            root_url.extend_from_slice(b"://");
            root_url.extend_from_slice(host);
            root_url.push(b'/');
            return make_absolute_url(&image, &root_url);
        }

        image
    }

    /// `WP_REST_URL_Details_Controller::prepare_metadata_for_output( $metadata )`.
    pub fn prepare_metadata_for_output(&self, metadata: &[u8]) -> Vec<u8> {
        let decoded = html_entity_decode_quotes(metadata);
        strip_all_tags::<()>(&Value::String(decoded), false).unwrap_or_default()
    }

    /// `WP_REST_URL_Details_Controller::build_cache_key_for_url( $url )`.
    pub fn build_cache_key_for_url(&self, url: &[u8]) -> String {
        format!("g_url_details_response_{}", md5_hex(url))
    }

    /// `WP_REST_URL_Details_Controller::get_cache( $key )`.
    pub fn get_cache<C: RestUrlDetailsContext>(&self, ctx: &C, cache_key: &str) -> Value {
        ctx.get_site_transient(cache_key)
    }

    /// `WP_REST_URL_Details_Controller::set_cache( $key, $data = '' )`.
    pub fn set_cache<C: RestUrlDetailsContext>(
        &self,
        ctx: &mut C,
        cache_key: &str,
        data: Value,
    ) -> bool {
        let filtered = apply_filters(
            ctx,
            "rest_url_details_cache_expiration",
            Value::Int(DEFAULT_CACHE_TTL),
            &[],
        );
        let expiration = filtered.to_int();
        ctx.set_site_transient(cache_key, data, expiration)
    }

    /// `WP_REST_URL_Details_Controller::get_document_head( $html )`.
    pub fn get_document_head(&self, html: &[u8]) -> Vec<u8> {
        let Some(head_start) = find_subslice(html, b"<head") else {
            return html.to_vec();
        };

        let head_end = match find_subslice(html, b"</head>") {
            Some(pos) => pos,
            None => match find_subslice(html, b"<body") {
                Some(pos) => pos,
                None => return html.to_vec(),
            },
        };

        // Match PHP's exact `substr( $head_html, $head_start, $head_end ) . '</head>'`.
        let slice_end = head_start.saturating_add(head_end).min(html.len());
        let mut out = Vec::with_capacity(slice_end.saturating_sub(head_start) + b"</head>".len());
        out.extend_from_slice(&html[head_start..slice_end]);
        out.extend_from_slice(b"</head>");
        out
    }

    /// `WP_REST_URL_Details_Controller::get_meta_with_content_elements( $html )`.
    pub fn get_meta_with_content_elements(&self, html: &[u8]) -> PhpArray {
        let pattern = br#"#<meta\s[^>]*content=(["']??)(.*)\1[^>]*\/?>#isU"#;
        let matches = preg_match_all(pattern, html).unwrap_or_default();

        let mut g0 = PhpArray::new();
        let mut g1 = PhpArray::new();
        let mut g2 = PhpArray::new();

        for (idx, groups) in matches.iter().enumerate() {
            let i = idx as i64;
            let s0 = groups
                .first()
                .copied()
                .flatten()
                .map(|(a, b)| html[a..b].to_vec())
                .unwrap_or_default();
            let s1 = groups
                .get(1)
                .copied()
                .flatten()
                .map(|(a, b)| html[a..b].to_vec())
                .unwrap_or_default();
            let s2 = groups
                .get(2)
                .copied()
                .flatten()
                .map(|(a, b)| html[a..b].to_vec())
                .unwrap_or_default();
            g0.insert(Key::Int(i), Value::String(s0));
            g1.insert(Key::Int(i), Value::String(s1));
            g2.insert(Key::Int(i), Value::String(s2));
        }

        let mut out = PhpArray::new();
        out.insert(Key::Int(0), Value::Array(g0));
        out.insert(Key::Int(1), Value::Array(g1));
        out.insert(Key::Int(2), Value::Array(g2));
        out
    }

    /// `WP_REST_URL_Details_Controller::get_metadata_from_meta_element( $meta_elements, $attr, $attr_value )`.
    pub fn get_metadata_from_meta_element(
        &self,
        meta_elements: &PhpArray,
        attr: &str,
        attr_value: &str,
    ) -> Vec<u8> {
        let Some(Value::Array(elems)) = meta_elements.get(&Key::Int(0)) else {
            return Vec::new();
        };
        if elems.iter().next().is_none() {
            return Vec::new();
        }
        let contents = match meta_elements.get(&Key::Int(2)) {
            Some(Value::Array(a)) => Some(a),
            _ => None,
        };

        let pattern = format!("#{attr}=([\"']??)\\s*{attr_value}\\s*\\1#isU");
        let pattern_bytes = pattern.as_bytes();

        for (index, element) in elems.iter() {
            let elem_bytes = element.to_string_bytes();
            if let Ok(Some(m)) = preg_match(pattern_bytes, &elem_bytes)
                && !m.is_empty()
            {
                if let Some(Value::String(content)) = contents.and_then(|c| c.get(index)) {
                    return php_trim_ascii(content);
                }
                return Vec::new();
            }
        }

        Vec::new()
    }
}
