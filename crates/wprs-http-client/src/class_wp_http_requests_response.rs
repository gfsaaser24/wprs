//! Port of `wp-includes/class-wp-http-requests-response.php`
//! (`WP_HTTP_Requests_Response`) and `wp-includes/class-wp-http-requests-hooks.php`
//! (`WP_HTTP_Requests_Hooks`).

use std::collections::BTreeMap;

use serde_json::{Map, Value as Json, json};
use wprs_hooks::{HookContext, do_action};
use wprs_php::Value;

use crate::cookie::WpHttpCookie;

/// Underlying Requests response object wrapped by [`WpHttpRequestsResponse`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RequestsResponseData {
    pub body: String,
    pub status_code: u16,
    pub headers: BTreeMap<String, Vec<String>>,
    pub cookies: Vec<WpHttpCookie>,
}

/// WordPress `WP_HTTP_Requests_Response`.
#[derive(Debug, Clone, Default)]
pub struct WpHttpRequestsResponse {
    response: RequestsResponseData,
    filename: String,
}

impl WpHttpRequestsResponse {
    /// `WP_HTTP_Requests_Response::__construct( WpOrg\Requests\Response $response, $filename = '' )`.
    pub fn new(response: RequestsResponseData, filename: impl Into<String>) -> Self {
        Self {
            response,
            filename: filename.into(),
        }
    }

    /// `WP_HTTP_Requests_Response::get_response_object()`.
    pub fn get_response_object(&self) -> &RequestsResponseData {
        &self.response
    }

    /// `WP_HTTP_Requests_Response::get_headers()`.
    /// Single-valued headers return a string; multi-valued headers return a list.
    pub fn get_headers(&self) -> Map<String, Json> {
        let mut out = Map::new();
        for (k, vals) in &self.response.headers {
            if vals.len() == 1 {
                out.insert(k.to_ascii_lowercase(), Json::String(vals[0].clone()));
            } else {
                out.insert(
                    k.to_ascii_lowercase(),
                    Json::Array(vals.iter().cloned().map(Json::String).collect()),
                );
            }
        }
        out
    }

    /// `WP_HTTP_Requests_Response::set_headers( $headers )`.
    pub fn set_headers(&mut self, headers: BTreeMap<String, Vec<String>>) {
        self.response.headers = headers
            .into_iter()
            .map(|(k, v)| (k.to_ascii_lowercase(), v))
            .collect();
    }

    /// `WP_HTTP_Requests_Response::header( $key, $value, $replace = true )`.
    pub fn header(&mut self, key: &str, value: &str, replace: bool) {
        let k = key.to_ascii_lowercase();
        if replace {
            self.response.headers.insert(k, vec![value.to_string()]);
        } else {
            self.response
                .headers
                .entry(k)
                .or_default()
                .push(value.to_string());
        }
    }

    /// `WP_HTTP_Requests_Response::get_status()`.
    pub fn get_status(&self) -> u16 {
        self.response.status_code
    }

    /// `WP_HTTP_Requests_Response::set_status( $code )`.
    pub fn set_status(&mut self, code: i64) {
        self.response.status_code = code.unsigned_abs() as u16;
    }

    /// `WP_HTTP_Requests_Response::get_data()`.
    pub fn get_data(&self) -> &str {
        &self.response.body
    }

    /// `WP_HTTP_Requests_Response::set_data( $data )`.
    pub fn set_data(&mut self, data: impl Into<String>) {
        self.response.body = data.into();
    }

    /// `WP_HTTP_Requests_Response::get_cookies()`.
    pub fn get_cookies(&self) -> Vec<WpHttpCookie> {
        self.response.cookies.clone()
    }

    /// `WP_HTTP_Requests_Response::to_array()`.
    pub fn to_array(&self) -> Json {
        let code = self.get_status();
        let cookies: Vec<Json> = self
            .get_cookies()
            .into_iter()
            .map(|c| {
                json!({
                    "name": c.name,
                    "value": c.value,
                    "expires": c.expires,
                    "path": c.path,
                    "domain": c.domain,
                })
            })
            .collect();
        json!({
            "headers": Json::Object(self.get_headers()),
            "body": self.get_data(),
            "response": {
                "code": code,
                "message": status_header_desc(code),
            },
            "cookies": cookies,
            "filename": self.filename,
        })
    }
}

fn status_header_desc(code: u16) -> &'static str {
    match code {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        301 => "Moved Permanently",
        302 => "Found",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "",
    }
}

/// WordPress `WP_HTTP_Requests_Hooks`.
#[derive(Debug, Clone)]
pub struct WpHttpRequestsHooks {
    pub url: String,
    pub request: Value,
    registered: BTreeMap<String, usize>,
}

impl WpHttpRequestsHooks {
    /// `WP_HTTP_Requests_Hooks::__construct( $url, $request )`.
    pub fn new(url: impl Into<String>, request: Value) -> Self {
        Self {
            url: url.into(),
            request,
            registered: BTreeMap::new(),
        }
    }

    pub fn register(&mut self, hook: &str) {
        *self.registered.entry(hook.to_string()).or_insert(0) += 1;
    }

    /// `WP_HTTP_Requests_Hooks::dispatch( $hook, $parameters = array() )`.
    pub fn dispatch<C: HookContext>(&self, ctx: &mut C, hook: &str, parameters: &[Value]) -> bool {
        let had_local = self.registered.get(hook).copied().unwrap_or(0) > 0;
        if hook == "curl.before_send" {
            let first = parameters.first().cloned().unwrap_or(Value::Null);
            do_action(
                ctx,
                "http_api_curl",
                &[
                    first,
                    self.request.clone(),
                    Value::String(self.url.as_bytes().to_vec()),
                ],
            );
        }
        let wp_hook = format!("requests-{hook}");
        do_action(ctx, &wp_hook, parameters);
        had_local
    }
}
