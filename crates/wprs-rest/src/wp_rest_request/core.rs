//! `WP_REST_Request` from pinned wp-includes/rest-api/class-wp-rest-request.php
//! (everything except `from_url`, which `url.rs` covers): method, headers,
//! parameter groups in `get_parameter_order()` order, JSON and form body
//! parsing, `sanitize_params()` and `has_valid_params()`.
//!
//! Argument callbacks are the named built-ins a route registers most often
//! (`rest_parse_request_arg`, `rest_validate_request_arg`,
//! `rest_sanitize_request_arg`, `__return_true`, `__return_false`, `absint`,
//! `is_numeric`); any other callback is refused with [`RequestError::Unsupported`].

use crate::schema::{WpError, rest_sanitize_value_from_schema, rest_validate_value_from_schema};
use wprs_formatting::{escaping::EscapeContext, url::UrlContext};
use wprs_hooks::apply_filters;
use wprs_php::{Key, PhpArray, Value, functions::parse_str_arrays, functions::trim_default, pcre};

#[derive(Debug)]
pub enum RequestError {
    Unsupported(String),
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn key_value(k: &Key) -> Value {
    match k {
        Key::Int(n) => Value::Int(*n),
        Key::String(s) => Value::String(s.clone()),
    }
}

fn bytes(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn is_empty(value: &Value) -> bool {
    match value {
        Value::String(s) => s.is_empty() || s == b"0",
        other => !other.to_bool(),
    }
}

/// PHP `(array)` for the values headers and params can hold.
fn to_array(value: &Value) -> PhpArray {
    match value {
        Value::Array(a) => a.clone(),
        Value::Null => PhpArray::new(),
        other => {
            let mut a = PhpArray::new();
            a.insert(Key::Int(0), other.clone());
            a
        }
    }
}

/// `array_merge( $a, $b )`: string keys overwrite, integer keys renumber.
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

fn section_get<'a>(section: &'a Value, k: &Key) -> Option<&'a Value> {
    match section {
        Value::Array(a) => a.get(k).filter(|v| !matches!(v, Value::Null)),
        _ => None,
    }
}

/// The key a parameter name addresses.
fn param_key(name: &Value) -> Key {
    match name {
        Value::Int(n) => Key::Int(*n),
        other => Key::from_bytes(other.to_string_bytes()),
    }
}

#[derive(Clone, Debug)]
pub struct WpRestRequest {
    method: Vec<u8>,
    url: Value,
    get: Value,
    post: Value,
    files: Value,
    json: Value,
    defaults: Value,
    headers: PhpArray,
    body: Value,
    route: Value,
    attributes: Value,
    parsed_json: bool,
    parsed_body: bool,
}

impl WpRestRequest {
    /// `new WP_REST_Request( $method, $route, $attributes )`.
    pub fn new(method: &[u8], route: Value, attributes: Value) -> Self {
        let mut request = Self {
            method: Vec::new(),
            url: Value::Array(PhpArray::new()),
            get: Value::Array(PhpArray::new()),
            post: Value::Array(PhpArray::new()),
            files: Value::Array(PhpArray::new()),
            json: Value::Null,
            defaults: Value::Array(PhpArray::new()),
            headers: PhpArray::new(),
            body: Value::Null,
            route: Value::Null,
            attributes: Value::Null,
            parsed_json: false,
            parsed_body: false,
        };
        request.set_method(method);
        request.route = route;
        request.attributes = attributes;
        request
    }

    pub fn get_method(&self) -> &[u8] {
        &self.method
    }

    pub fn set_method(&mut self, method: &[u8]) {
        self.method = method.to_ascii_uppercase();
    }

    pub fn is_method(&self, method: &[u8]) -> bool {
        self.method == method.to_ascii_uppercase()
    }

    pub fn get_headers(&self) -> &PhpArray {
        &self.headers
    }

    /// `WP_REST_Request::canonicalize_header_name( $key )`.
    pub fn canonicalize_header_name(name: &[u8]) -> Vec<u8> {
        name.to_ascii_lowercase()
            .into_iter()
            .map(|b| if b == b'-' { b'_' } else { b })
            .collect()
    }

    fn header_key(name: &[u8]) -> Key {
        Key::from_bytes(Self::canonicalize_header_name(name))
    }

    pub fn get_header(&self, name: &[u8]) -> Option<Vec<u8>> {
        match self.headers.get(&Self::header_key(name)) {
            Some(Value::Array(values)) => Some(
                values
                    .iter()
                    .map(|(_, v)| v.to_string_bytes())
                    .collect::<Vec<_>>()
                    .join(&b','),
            ),
            _ => None,
        }
    }

    pub fn get_header_as_array(&self, name: &[u8]) -> Option<PhpArray> {
        match self.headers.get(&Self::header_key(name)) {
            Some(Value::Array(values)) => Some(values.clone()),
            _ => None,
        }
    }

    pub fn set_header(&mut self, name: &[u8], value: &Value) {
        self.headers
            .insert(Self::header_key(name), Value::Array(to_array(value)));
    }

    pub fn add_header(&mut self, name: &[u8], value: &Value) {
        let k = Self::header_key(name);
        let current = match self.headers.get(&k) {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };
        self.headers
            .insert(k, Value::Array(array_merge(&current, &to_array(value))));
    }

    pub fn remove_header(&mut self, name: &[u8]) {
        self.headers.remove(&Self::header_key(name));
    }

    /// `set_headers( $headers, $override )`; `override_all` is `true === $override`.
    pub fn set_headers(&mut self, headers: &PhpArray, override_all: bool) {
        if override_all {
            self.headers = PhpArray::new();
        }
        for (k, v) in headers.iter() {
            let name = match k {
                Key::Int(n) => n.to_string().into_bytes(),
                Key::String(s) => s.clone(),
            };
            self.set_header(&name, v);
        }
    }

    /// `get_content_type()`: `value`, `type`, `subtype` and `parameters`, or `None`.
    pub fn get_content_type(&self) -> Option<PhpArray> {
        let value = self.get_header(b"Content-Type")?;
        if is_empty(&Value::String(value.clone())) {
            return None;
        }
        let (mut value, parameters) = match value.iter().position(|b| *b == b';') {
            Some(at) if at > 0 => (value[..at].to_vec(), value[at + 1..].to_vec()),
            _ => (value, Vec::new()),
        };
        value = value.to_ascii_lowercase();
        let slash = value.iter().position(|b| *b == b'/')?;
        let (kind, subtype) = (value[..slash].to_vec(), value[slash + 1..].to_vec());
        let mut data = PhpArray::new();
        for (name, v) in [
            ("value", value.clone()),
            ("type", kind),
            ("subtype", subtype),
            ("parameters", parameters),
        ] {
            data.insert(key(name), Value::String(trim_default(&v).to_vec()));
        }
        Some(data)
    }

    pub fn is_json_content_type(&self) -> bool {
        let Some(content_type) = self.get_content_type() else {
            return false;
        };
        let value = content_type
            .get_bytes(b"value")
            .map(Value::to_string_bytes)
            .unwrap_or_default();
        wp_is_json_media_type(&value)
    }

    /// `parse_json_params()`.
    pub fn parse_json_params(&mut self) -> Result<(), WpError> {
        if self.parsed_json {
            return Ok(());
        }
        self.parsed_json = true;
        if !self.is_json_content_type() || is_empty(&self.body) {
            return Ok(());
        }
        let body = self.body.to_string_bytes();
        match serde_json::from_slice::<serde_json::Value>(&body) {
            Ok(parsed) => {
                self.json = Value::from_json(parsed);
                Ok(())
            }
            Err(_) => {
                self.parsed_json = false;
                let mut data = PhpArray::new();
                data.insert(key("status"), Value::Int(400));
                data.insert(key("json_error_code"), Value::Int(4));
                data.insert(key("json_error_message"), bytes("Syntax error"));
                Err(WpError {
                    code: "rest_invalid_json".into(),
                    message: b"Invalid JSON body passed.".to_vec(),
                    data: Value::Array(data),
                })
            }
        }
    }

    /// `parse_body_params()`.
    pub fn parse_body_params(&mut self) {
        if self.parsed_body {
            return;
        }
        self.parsed_body = true;
        if let Some(content_type) = self.get_content_type()
            && content_type
                .get_bytes(b"value")
                .map(Value::to_string_bytes)
                .as_deref()
                != Some(b"application/x-www-form-urlencoded")
        {
            return;
        }
        let parsed = parse_str_arrays(&self.body.to_string_bytes());
        self.post = Value::Array(array_merge(&parsed, &to_array(&self.post)));
    }

    /// `get_parameter_order()`.
    pub fn get_parameter_order<C: EscapeContext>(&mut self, ctx: &mut C) -> Vec<Vec<u8>> {
        let mut order: Vec<Value> = Vec::new();
        if self.is_json_content_type() {
            order.push(bytes("JSON"));
        }
        let _ = self.parse_json_params();
        if self.method != b"POST" && !is_empty(&self.body) {
            self.parse_body_params();
        }
        if [&b"POST"[..], b"PUT", b"PATCH", b"DELETE"].contains(&self.method.as_slice()) {
            order.push(bytes("POST"));
        }
        order.extend([bytes("GET"), bytes("URL"), bytes("defaults")]);
        let mut list = PhpArray::new();
        for (i, v) in order.into_iter().enumerate() {
            list.insert(Key::Int(i as i64), v);
        }
        let request = Value::Object {
            class: "WP_REST_Request".into(),
            properties: PhpArray::new(),
        };
        match apply_filters(
            ctx,
            "rest_request_parameter_order",
            Value::Array(list),
            &[request],
        ) {
            Value::Array(a) => a.iter().map(|(_, v)| v.to_string_bytes()).collect(),
            _ => Vec::new(),
        }
    }

    fn section(&self, name: &[u8]) -> &Value {
        match name {
            b"JSON" => &self.json,
            b"POST" => &self.post,
            b"GET" => &self.get,
            b"URL" => &self.url,
            b"FILES" => &self.files,
            _ => &self.defaults,
        }
    }

    fn section_mut(&mut self, name: &[u8]) -> &mut Value {
        match name {
            b"JSON" => &mut self.json,
            b"POST" => &mut self.post,
            b"GET" => &mut self.get,
            b"URL" => &mut self.url,
            b"FILES" => &mut self.files,
            _ => &mut self.defaults,
        }
    }

    pub fn get_param<C: EscapeContext>(&mut self, ctx: &mut C, name: &Value) -> Value {
        let k = param_key(name);
        for kind in self.get_parameter_order(ctx) {
            if let Some(v) = section_get(self.section(&kind), &k) {
                return v.clone();
            }
        }
        Value::Null
    }

    pub fn has_param<C: EscapeContext>(&mut self, ctx: &mut C, name: &Value) -> bool {
        let k = param_key(name);
        for kind in self.get_parameter_order(ctx) {
            if let Value::Array(a) = self.section(&kind)
                && a.get(&k).is_some()
            {
                return true;
            }
        }
        false
    }

    pub fn set_param<C: EscapeContext>(&mut self, ctx: &mut C, name: &Value, value: &Value) {
        let k = param_key(name);
        let order = self.get_parameter_order(ctx);
        let mut found = false;
        for kind in &order {
            if kind == b"defaults" {
                continue;
            }
            if let Value::Array(a) = self.section_mut(kind)
                && a.get(&k).is_some()
            {
                a.insert(k.clone(), value.clone());
                found = true;
            }
        }
        if !found && let Some(first) = order.first() {
            let section = self.section_mut(first);
            if !matches!(section, Value::Array(_)) {
                *section = Value::Array(PhpArray::new());
            }
            if let Value::Array(a) = section {
                a.insert(k, value.clone());
            }
        }
    }

    /// `offsetExists( $offset )`.
    pub fn offset_exists<C: EscapeContext>(&mut self, ctx: &mut C, name: &Value) -> bool {
        let k = param_key(name);
        for kind in self.get_parameter_order(ctx) {
            if section_get(self.section(&kind), &k).is_some() {
                return true;
            }
        }
        false
    }

    pub fn unset_param<C: EscapeContext>(&mut self, ctx: &mut C, name: &Value) {
        let k = param_key(name);
        for kind in self.get_parameter_order(ctx) {
            if let Value::Array(a) = self.section_mut(&kind) {
                a.remove(&k);
            }
        }
    }

    pub fn get_params<C: EscapeContext>(
        &mut self,
        ctx: &mut C,
        permalink_structure: bool,
    ) -> PhpArray {
        let mut order = self.get_parameter_order(ctx);
        order.reverse();
        let mut params = PhpArray::new();
        for kind in order {
            for (k, v) in to_array(self.section(&kind)).iter() {
                params.insert(k.clone(), v.clone());
            }
        }
        if !permalink_structure {
            params.remove(&key("rest_route"));
        }
        params
    }

    pub fn get_url_params(&self) -> &Value {
        &self.url
    }
    pub fn set_url_params(&mut self, params: Value) {
        self.url = params;
    }
    pub fn get_query_params(&self) -> &Value {
        &self.get
    }
    pub fn set_query_params(&mut self, params: Value) {
        self.get = params;
    }
    pub fn get_body_params(&self) -> &Value {
        &self.post
    }
    pub fn set_body_params(&mut self, params: Value) {
        self.post = params;
    }
    pub fn get_file_params(&self) -> &Value {
        &self.files
    }
    pub fn set_file_params(&mut self, params: Value) {
        self.files = params;
    }
    pub fn get_default_params(&self) -> &Value {
        &self.defaults
    }
    pub fn set_default_params(&mut self, params: Value) {
        self.defaults = params;
    }
    pub fn get_body(&self) -> &Value {
        &self.body
    }
    /// `set_body( $data )`: resets lazy parsing.
    pub fn set_body(&mut self, data: Value) {
        self.body = data;
        self.parsed_json = false;
        self.parsed_body = false;
        self.json = Value::Null;
    }
    pub fn get_json_params(&mut self) -> Value {
        let _ = self.parse_json_params();
        self.json.clone()
    }
    pub fn get_route(&self) -> &Value {
        &self.route
    }
    pub fn set_route(&mut self, route: Value) {
        self.route = route;
    }
    pub fn get_attributes(&self) -> &Value {
        &self.attributes
    }
    pub fn set_attributes(&mut self, attributes: Value) {
        self.attributes = attributes;
    }

    fn arg_schema(&self, name: &Key) -> Option<PhpArray> {
        match &self.attributes {
            Value::Array(attrs) => match attrs.get_bytes(b"args") {
                Some(Value::Array(args)) => match args.get(name) {
                    Some(Value::Array(a)) => Some(a.clone()),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        }
    }

    /// Calls an argument callback as `call_user_func( $cb, $value, $request, $param )`.
    fn call<C: EscapeContext + UrlContext>(
        &self,
        ctx: &mut C,
        callback: &Value,
        value: &Value,
        param: &Key,
    ) -> Result<Value, RequestError> {
        let name = match callback {
            Value::String(s) => s.clone(),
            _ => return Err(RequestError::Unsupported("non-string callback".into())),
        };
        let param_bytes = key_value(param).to_string_bytes();
        let embed = |r: Result<(), WpError>| match r {
            Ok(()) => Value::Bool(true),
            Err(e) => e.to_value(),
        };
        Ok(match &name[..] {
            b"__return_true" => Value::Bool(true),
            b"__return_false" => Value::Bool(false),
            b"absint" => Value::Int(value.to_int().unsigned_abs() as i64),
            b"is_numeric" => Value::Bool(value.numeric_value().is_some()),
            b"rest_validate_request_arg" => match self.arg_schema(param) {
                Some(args) => embed(rest_validate_value_from_schema(
                    ctx,
                    value,
                    &args,
                    &param_bytes,
                )),
                None => Value::Bool(true),
            },
            b"rest_sanitize_request_arg" => match self.arg_schema(param) {
                Some(args) => rest_sanitize_value_from_schema(ctx, value, &args, &param_bytes),
                None => value.clone(),
            },
            b"rest_parse_request_arg" => match self.arg_schema(param) {
                Some(args) => {
                    match rest_validate_value_from_schema(ctx, value, &args, &param_bytes) {
                        Ok(()) => rest_sanitize_value_from_schema(ctx, value, &args, &param_bytes),
                        Err(e) => e.to_value(),
                    }
                }
                None => value.clone(),
            },
            other => {
                return Err(RequestError::Unsupported(format!(
                    "REST argument callback {}",
                    String::from_utf8_lossy(other)
                )));
            }
        })
    }

    /// `sanitize_params()`.
    pub fn sanitize_params<C: EscapeContext + UrlContext>(
        &mut self,
        ctx: &mut C,
    ) -> Result<Result<(), WpError>, RequestError> {
        let attributes = to_array(&self.attributes);
        let args = match attributes.get_bytes(b"args") {
            Some(Value::Array(a)) if a.iter().next().is_some() => a.clone(),
            _ => return Ok(Ok(())),
        };
        let order = self.get_parameter_order(ctx);
        let mut invalid_params = PhpArray::new();
        let mut invalid_details = PhpArray::new();
        for kind in order {
            let section = to_array(self.section(&kind));
            if section.iter().next().is_none() {
                continue;
            }
            for (k, value) in section.iter() {
                let Some(Value::Array(param_args)) =
                    args.get(k).filter(|v| !matches!(v, Value::Null))
                else {
                    continue;
                };
                let mut callback = param_args.get_bytes(b"sanitize_callback").cloned();
                if callback.is_none() && param_args.get_bytes(b"type").is_some_and(|t| !is_empty(t))
                {
                    callback = Some(bytes("rest_parse_request_arg"));
                }
                let Some(callback) = callback.filter(|c| !is_empty(c)) else {
                    continue;
                };
                let sanitized = self.call(ctx, &callback, value, k)?;
                if let Value::Object { class, properties } = &sanitized
                    && class == "WP_Error"
                {
                    invalid_params.insert(
                        k.clone(),
                        properties
                            .get_bytes(b"message")
                            .cloned()
                            .unwrap_or(Value::Null),
                    );
                    invalid_details.insert(k.clone(), Value::Array(error_details(properties)));
                } else if let Value::Array(a) = self.section_mut(&kind) {
                    a.insert(k.clone(), sanitized);
                }
            }
        }
        invalid_error(invalid_params, invalid_details)
    }

    /// `has_valid_params()`.
    pub fn has_valid_params<C: EscapeContext + UrlContext>(
        &mut self,
        ctx: &mut C,
    ) -> Result<Result<(), WpError>, RequestError> {
        if let Err(error) = self.parse_json_params() {
            return Ok(Err(error));
        }
        let attributes = to_array(&self.attributes);
        let args = match attributes.get_bytes(b"args") {
            Some(Value::Array(a)) if !is_empty(&Value::Array(a.clone())) => a.clone(),
            _ => PhpArray::new(),
        };
        let mut required: Vec<Vec<u8>> = Vec::new();
        for (k, arg) in args.iter() {
            let param = self.get_param(ctx, &key_value(k));
            if let Value::Array(a) = arg
                && matches!(a.get_bytes(b"required"), Some(Value::Bool(true)))
                && matches!(param, Value::Null)
            {
                required.push(key_value(k).to_string_bytes());
            }
        }
        if !required.is_empty() {
            let mut list = PhpArray::new();
            for (i, name) in required.iter().enumerate() {
                list.insert(Key::Int(i as i64), Value::String(name.clone()));
            }
            let mut data = PhpArray::new();
            data.insert(key("status"), Value::Int(400));
            data.insert(key("params"), Value::Array(list));
            return Ok(Err(WpError {
                code: "rest_missing_callback_param".into(),
                message: [
                    b"Missing parameter(s): ".as_slice(),
                    &required.join(&b", "[..]),
                ]
                .concat(),
                data: Value::Array(data),
            }));
        }
        let mut invalid_params = PhpArray::new();
        let mut invalid_details = PhpArray::new();
        for (k, arg) in args.iter() {
            let param = self.get_param(ctx, &key_value(k));
            let Value::Array(arg) = arg else { continue };
            let Some(callback) = arg.get_bytes(b"validate_callback").filter(|c| !is_empty(c))
            else {
                continue;
            };
            if matches!(param, Value::Null) {
                continue;
            }
            let check = self.call(ctx, callback, &param, k)?;
            if matches!(check, Value::Bool(false)) {
                invalid_params.insert(k.clone(), bytes("Invalid parameter."));
            }
            if let Value::Object { class, properties } = &check
                && class == "WP_Error"
            {
                invalid_params.insert(
                    k.clone(),
                    properties
                        .get_bytes(b"message")
                        .cloned()
                        .unwrap_or(Value::Null),
                );
                invalid_details.insert(k.clone(), Value::Array(error_details(properties)));
            }
        }
        if let Err(error) = invalid_error(invalid_params, invalid_details)? {
            return Ok(Err(error));
        }
        if let Some(callback) = attributes
            .get_bytes(b"validate_callback")
            .filter(|c| !matches!(c, Value::Null))
        {
            let check = self.call(ctx, callback, &Value::Null, &key(""))?;
            if let Value::Object { class, properties } = &check
                && class == "WP_Error"
            {
                return Ok(Err(WpError {
                    code: properties
                        .get_bytes(b"code")
                        .map(|c| String::from_utf8_lossy(&c.to_string_bytes()).into_owned())
                        .unwrap_or_default(),
                    message: properties
                        .get_bytes(b"message")
                        .map(Value::to_string_bytes)
                        .unwrap_or_default(),
                    data: properties
                        .get_bytes(b"data")
                        .cloned()
                        .unwrap_or(Value::Null),
                }));
            }
            if matches!(check, Value::Bool(false)) {
                let mut data = PhpArray::new();
                data.insert(key("status"), Value::Int(400));
                return Ok(Err(WpError {
                    code: "rest_invalid_params".into(),
                    message: b"Invalid parameters.".to_vec(),
                    data: Value::Array(data),
                }));
            }
        }
        Ok(Ok(()))
    }
}

/// `rest_convert_error_to_response( $error )->get_data()` for a single error.
fn error_details(properties: &PhpArray) -> PhpArray {
    let mut out = PhpArray::new();
    for name in ["code", "message", "data"] {
        out.insert(
            key(name),
            properties
                .get_bytes(name.as_bytes())
                .cloned()
                .unwrap_or(Value::Null),
        );
    }
    out
}

fn invalid_error(params: PhpArray, details: PhpArray) -> Result<Result<(), WpError>, RequestError> {
    if params.iter().next().is_none() {
        return Ok(Ok(()));
    }
    let names: Vec<Vec<u8>> = params
        .iter()
        .map(|(k, _)| key_value(k).to_string_bytes())
        .collect();
    let mut data = PhpArray::new();
    data.insert(key("status"), Value::Int(400));
    data.insert(key("params"), Value::Array(params));
    data.insert(key("details"), Value::Array(details));
    Ok(Err(WpError {
        code: "rest_invalid_param".into(),
        message: [
            b"Invalid parameter(s): ".as_slice(),
            &names.join(&b", "[..]),
        ]
        .concat(),
        data: Value::Array(data),
    }))
}

/// wp-includes/load.php::wp_is_json_media_type( $media_type ).
pub fn wp_is_json_media_type(media_type: &[u8]) -> bool {
    matches!(
        pcre::preg_match(
            b"/(^|\\s|,)application\\/([\\w!#\\$&-\\^\\.\\+]+\\+)?json(\\+oembed)?($|\\s|;|,)/i",
            media_type
        ),
        Ok(Some(_))
    )
}

/// What `WP_REST_Request::from_url()` returns after `rest_request_from_url`.
pub enum FromUrl {
    Request(Box<WpRestRequest>),
    /// `false`, or what a `rest_request_from_url` callback returned instead.
    Other(Value),
}

/// `WP_REST_Request::from_url( $url )`; `api_root` is `rest_url()` and `pretty` is
/// `get_option( 'permalink_structure' )` being set. URLs whose parse needs more than
/// the query and fragment split (an authority after the REST root) report `Err`.
pub fn from_url<C: EscapeContext>(
    ctx: &mut C,
    url: &[u8],
    api_root: &[u8],
    pretty: bool,
) -> Result<FromUrl, &'static str> {
    let without_fragment = url.split(|b| *b == b'#').next().unwrap_or(url);
    let query = without_fragment
        .iter()
        .position(|b| *b == b'?')
        .map(|q| &without_fragment[q + 1..])
        .unwrap_or(b"");
    let mut query_params = if query.is_empty() {
        PhpArray::new()
    } else {
        match wprs_formatting::query_arg::wp_parse_str(ctx, query) {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        }
    };
    let mut route: Option<Value> = None;
    if pretty && url.starts_with(api_root) {
        let root = api_root.strip_suffix(b"/").unwrap_or(api_root);
        let part = &url[root.len()..];
        if part.starts_with(b"//") {
            return Err("an authority in the REST route part");
        }
        let path_end = part
            .iter()
            .position(|b| *b == b'?' || *b == b'#')
            .unwrap_or(part.len());
        route = Some(Value::String(part[..path_end].to_vec()));
    } else if let Some(r) = query_params
        .get_bytes(b"rest_route")
        .filter(|v| !matches!(v, Value::Null))
        .cloned()
        .filter(|v| match v {
            Value::String(s) => !(s.is_empty() || s == b"0"),
            Value::Array(a) => a.iter().next().is_some(),
            other => other.to_bool(),
        })
    {
        route = Some(r);
        query_params.remove(&Key::from_bytes(b"rest_route".to_vec()));
    }
    let request = match route.filter(|r| match r {
        Value::String(s) => !(s.is_empty() || s == b"0"),
        Value::Array(a) => a.iter().next().is_some(),
        other => other.to_bool(),
    }) {
        Some(route) => {
            let mut request = WpRestRequest::new(b"GET", route, Value::Array(PhpArray::new()));
            request.set_query_params(Value::Array(query_params));
            Some(request)
        }
        None => None,
    };
    let marker = Value::Object {
        class: "WP_REST_Request".into(),
        properties: PhpArray::new(),
    };
    let passed = if request.is_some() {
        marker.clone()
    } else {
        Value::Bool(false)
    };
    let filtered = apply_filters(
        ctx,
        "rest_request_from_url",
        passed.clone(),
        &[Value::String(url.to_vec())],
    );
    Ok(match request {
        Some(request) if filtered == marker => FromUrl::Request(Box::new(request)),
        _ => FromUrl::Other(filtered),
    })
}
