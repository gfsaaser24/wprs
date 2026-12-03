//! The route registry of `WP_REST_Server` from pinned
//! wp-includes/rest-api/class-wp-rest-server.php: `__construct`, `register_route`,
//! `get_routes`, `get_namespaces`, `get_route_options`, `is_dispatching` and
//! `get_json_encode_options`. The dispatch half lives in the request path.

use wprs_formatting::{escaping::EscapeContext, query_arg::wp_parse_args};
use wprs_hooks::apply_filters;
use wprs_php::{Key, PhpArray, Value};

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn array_key(value: &Value) -> Key {
    match value {
        Value::Int(n) => Key::Int(*n),
        Value::Bool(b) => Key::Int(i64::from(*b)),
        Value::Null => Key::from_bytes(Vec::new()),
        other => Key::from_bytes(other.to_string_bytes()),
    }
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::String(s) => !(s.is_empty() || s == b"0"),
        Value::Null => false,
        Value::Array(a) => a.iter().next().is_some(),
        other => other.to_bool(),
    }
}

fn pairs(items: Vec<(&str, Value)>) -> Value {
    let mut out = PhpArray::new();
    for (k, v) in items {
        out.insert(key(k), v);
    }
    Value::Array(out)
}

fn list(items: Vec<Value>) -> Value {
    let mut out = PhpArray::new();
    for (i, v) in items.into_iter().enumerate() {
        out.insert(Key::Int(i as i64), v);
    }
    Value::Array(out)
}

fn server_object() -> Value {
    Value::Object {
        class: "WP_REST_Server".into(),
        properties: PhpArray::new(),
    }
}

fn server_callback(method: &str) -> Value {
    list(vec![server_object(), text(method)])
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

/// `$endpoints`, `$namespaces`, `$route_options`, `$dispatching_requests`,
/// plus recorded HTTP headers/status emitted by `send_header`/`send_headers`/
/// `remove_header`/`set_status`.
#[derive(Clone, Debug, Default)]
pub struct RestServerRegistry {
    pub endpoints: PhpArray,
    pub namespaces: PhpArray,
    pub route_options: PhpArray,
    pub dispatching: i64,
    pub emitted_headers: Vec<(Vec<u8>, Vec<u8>)>,
    pub status_code: Option<i64>,
    pub status_header_line: Option<Vec<u8>>,
}

impl RestServerRegistry {
    /// `new WP_REST_Server()`.
    pub fn new<C: EscapeContext>(ctx: &mut C) -> Self {
        let max = apply_filters(ctx, "rest_get_max_batch_size", Value::Int(25), &[]);
        let enum_of = |values: &[&str]| list(values.iter().map(|v| text(v)).collect());
        let batch_item = pairs(vec![
            ("type", text("object")),
            (
                "properties",
                pairs(vec![
                    (
                        "method",
                        pairs(vec![
                            ("type", text("string")),
                            ("enum", enum_of(&["POST", "PUT", "PATCH", "DELETE"])),
                            ("default", text("POST")),
                        ]),
                    ),
                    (
                        "path",
                        pairs(vec![
                            ("type", text("string")),
                            ("required", Value::Bool(true)),
                        ]),
                    ),
                    (
                        "body",
                        pairs(vec![
                            ("type", text("object")),
                            ("properties", Value::Array(PhpArray::new())),
                            ("additionalProperties", Value::Bool(true)),
                        ]),
                    ),
                    (
                        "headers",
                        pairs(vec![
                            ("type", text("object")),
                            ("properties", Value::Array(PhpArray::new())),
                            (
                                "additionalProperties",
                                pairs(vec![
                                    ("type", list(vec![text("string"), text("array")])),
                                    ("items", pairs(vec![("type", text("string"))])),
                                ]),
                            ),
                        ]),
                    ),
                ]),
            ),
        ]);
        let index = pairs(vec![
            ("callback", server_callback("get_index")),
            ("methods", text("GET")),
            (
                "args",
                pairs(vec![("context", pairs(vec![("default", text("view"))]))]),
            ),
        ]);
        let batch = pairs(vec![
            ("callback", server_callback("serve_batch_request_v1")),
            ("methods", text("POST")),
            (
                "args",
                pairs(vec![
                    (
                        "validation",
                        pairs(vec![
                            ("type", text("string")),
                            ("enum", enum_of(&["require-all-validate", "normal"])),
                            ("default", text("normal")),
                        ]),
                    ),
                    (
                        "requests",
                        pairs(vec![
                            ("required", Value::Bool(true)),
                            ("type", text("array")),
                            ("maxItems", max),
                            ("items", batch_item),
                        ]),
                    ),
                ]),
            ),
        ]);
        let mut endpoints = PhpArray::new();
        endpoints.insert(key("/"), index);
        endpoints.insert(key("/batch/v1"), batch);
        Self {
            endpoints,
            namespaces: PhpArray::new(),
            route_options: PhpArray::new(),
            dispatching: 0,
            emitted_headers: Vec::new(),
            status_code: None,
            status_header_line: None,
        }
    }

    /// `register_route( $route_namespace, $route, $route_args, $override )`.
    pub fn register_route(
        &mut self,
        route_namespace: &Value,
        route: &Value,
        route_args: &Value,
        override_existing: bool,
    ) {
        let ns_key = array_key(route_namespace);
        if self.namespaces.get(&ns_key).is_none() {
            self.namespaces
                .insert(ns_key.clone(), Value::Array(PhpArray::new()));
            let namespace_arg = pairs(vec![("default", route_namespace.clone())]);
            let args = pairs(vec![
                ("namespace", namespace_arg),
                ("context", pairs(vec![("default", text("view"))])),
            ]);
            let handler = pairs(vec![
                ("methods", text("GET")),
                ("callback", server_callback("get_namespace_index")),
                ("args", args),
            ]);
            let mut index_route = Vec::new();
            index_route.push(b'/');
            index_route.extend(route_namespace.to_string_bytes());
            self.register_route(
                route_namespace,
                &Value::String(index_route),
                &list(vec![handler]),
                false,
            );
        }
        let route_key = array_key(route);
        let mut group = match self.namespaces.get(&ns_key) {
            Some(Value::Array(g)) => g.clone(),
            _ => PhpArray::new(),
        };
        group.insert(route_key.clone(), Value::Bool(true));
        self.namespaces.insert(ns_key, Value::Array(group));
        let mut args = match route_args {
            Value::Array(a) => a.clone(),
            _ => PhpArray::new(),
        };
        args.insert(key("namespace"), route_namespace.clone());
        let existing_empty = self.endpoints.get(&route_key).is_none_or(|v| !truthy(v));
        if override_existing || existing_empty {
            self.endpoints.insert(route_key, Value::Array(args));
        } else if let Some(Value::Array(existing)) = self.endpoints.get(&route_key).cloned() {
            self.endpoints
                .insert(route_key, Value::Array(array_merge(&existing, &args)));
        }
    }

    /// `get_routes( $route_namespace )`.
    pub fn get_routes<C: EscapeContext>(
        &mut self,
        ctx: &mut C,
        route_namespace: &Value,
    ) -> PhpArray {
        let mut endpoints = self.endpoints.clone();
        if truthy(route_namespace) {
            let mut kept = PhpArray::new();
            for (route, entry) in endpoints.iter() {
                let matches = match entry {
                    Value::Array(a) => a
                        .get_bytes(b"namespace")
                        .is_some_and(|ns| ns.loose_eq(route_namespace)),
                    _ => false,
                };
                if matches {
                    kept.insert(route.clone(), entry.clone());
                }
            }
            endpoints = kept;
        }
        let filtered = apply_filters(ctx, "rest_endpoints", Value::Array(endpoints), &[]);
        let Value::Array(endpoints) = filtered else {
            return PhpArray::new();
        };
        let mut defaults = PhpArray::new();
        defaults.insert(key("methods"), text(""));
        defaults.insert(key("accept_json"), Value::Bool(false));
        defaults.insert(key("accept_raw"), Value::Bool(false));
        defaults.insert(key("show_in_index"), Value::Bool(true));
        defaults.insert(key("args"), Value::Array(PhpArray::new()));
        let defaults = Value::Array(defaults);
        let mut out = PhpArray::new();
        for (route, handlers) in endpoints.iter() {
            let mut handlers = match handlers {
                Value::Array(a) => a.clone(),
                other => {
                    out.insert(route.clone(), other.clone());
                    continue;
                }
            };
            if handlers
                .get_bytes(b"callback")
                .is_some_and(|v| !matches!(v, Value::Null))
            {
                let mut wrapped = PhpArray::new();
                wrapped.insert(Key::Int(0), Value::Array(handlers));
                handlers = wrapped;
            }
            let options_slot = match self.route_options.get(route) {
                Some(Value::Array(o)) => o.clone(),
                _ => PhpArray::new(),
            };
            let mut options = options_slot;
            let keys: Vec<Key> = handlers.iter().map(|(k, _)| k.clone()).collect();
            for handler_key in keys {
                let handler = handlers.get(&handler_key).cloned().unwrap_or(Value::Null);
                let numeric = match &handler_key {
                    Key::Int(_) => true,
                    Key::String(s) => Value::String(s.clone()).numeric_value().is_some(),
                };
                if !numeric {
                    options.insert(handler_key.clone(), handler);
                    handlers.remove(&handler_key);
                    continue;
                }
                let mut parsed = wp_parse_args(ctx, &handler, &defaults);
                let methods: Vec<Vec<u8>> = match parsed.get_bytes(b"methods") {
                    Some(Value::String(s)) => s.split(|b| *b == b',').map(<[u8]>::to_vec).collect(),
                    Some(Value::Array(a)) => a.iter().map(|(_, v)| v.to_string_bytes()).collect(),
                    _ => Vec::new(),
                };
                let mut normalized = PhpArray::new();
                for method in methods {
                    let trimmed = wprs_php::functions::trim_default(&method).to_ascii_uppercase();
                    normalized.insert(Key::from_bytes(trimmed), Value::Bool(true));
                }
                parsed.insert(key("methods"), Value::Array(normalized));
                handlers.insert(handler_key, Value::Array(parsed));
            }
            self.route_options
                .insert(route.clone(), Value::Array(options));
            out.insert(route.clone(), Value::Array(handlers));
        }
        out
    }

    /// `get_namespaces()`.
    pub fn get_namespaces(&self) -> PhpArray {
        let mut out = PhpArray::new();
        for (i, (k, _)) in self.namespaces.iter().enumerate() {
            let value = match k {
                Key::Int(n) => Value::Int(*n),
                Key::String(s) => Value::String(s.clone()),
            };
            out.insert(Key::Int(i as i64), value);
        }
        out
    }

    /// `get_route_options( $route )`: `Null` when the route has none.
    pub fn get_route_options(&self, route: &Value) -> Value {
        self.route_options
            .get(&array_key(route))
            .cloned()
            .unwrap_or(Value::Null)
    }

    /// `is_dispatching()`.
    pub fn is_dispatching(&self) -> bool {
        self.dispatching != 0
    }
}

/// `$schema_callback( )`/`rest_url( )` stand-ins for the parts the registry only calls out to.
pub struct RouteDescribers<'a> {
    pub schema: &'a mut dyn FnMut(&Value) -> Value,
    pub rest_url: &'a mut dyn FnMut(&[u8]) -> Vec<u8>,
}

/// `preg_replace( '#\(\?P<(\w+?)>.*?\)#', '{$1}', $route )`.
fn braces_for_named_groups(route: &[u8]) -> Vec<u8> {
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut out = Vec::new();
    let mut i = 0;
    while i < route.len() {
        if route[i..].starts_with(b"(?P<") {
            let name_start = i + 4;
            let mut j = name_start;
            while j < route.len() && is_word(route[j]) {
                j += 1;
            }
            if j > name_start && route.get(j) == Some(&b'>') {
                let mut k = j + 1;
                while k < route.len() && route[k] != b')' && route[k] != b'\n' {
                    k += 1;
                }
                if route.get(k) == Some(&b')') {
                    out.push(b'{');
                    out.extend_from_slice(&route[name_start..j]);
                    out.push(b'}');
                    i = k + 1;
                    continue;
                }
            }
        }
        out.push(route[i]);
        i += 1;
    }
    out
}

fn key_value(k: &Key) -> Value {
    match k {
        Key::Int(n) => Value::Int(*n),
        Key::String(s) => Value::String(s.clone()),
    }
}

impl RestServerRegistry {
    /// `get_data_for_route( $route, $callbacks, $context )`: `Null` hides the route.
    pub fn get_data_for_route(
        &self,
        route: &Value,
        callbacks: &Value,
        context: &Value,
        describers: &mut RouteDescribers<'_>,
    ) -> Value {
        let mut data = PhpArray::new();
        data.insert(key("namespace"), text(""));
        data.insert(key("methods"), Value::Array(PhpArray::new()));
        data.insert(key("endpoints"), Value::Array(PhpArray::new()));
        let mut allow_batch = Value::Bool(false);
        if let Some(Value::Array(options)) = self.route_options.get(&array_key(route)) {
            if let Some(ns) = options
                .get_bytes(b"namespace")
                .filter(|v| !matches!(v, Value::Null))
            {
                data.insert(key("namespace"), ns.clone());
            }
            allow_batch = options
                .get_bytes(b"allow_batch")
                .filter(|v| !matches!(v, Value::Null))
                .cloned()
                .unwrap_or(Value::Bool(false));
            let help = matches!(context, Value::String(c) if c == b"help");
            let schema = options
                .get_bytes(b"schema")
                .filter(|v| !matches!(v, Value::Null));
            if let (Some(schema), true) = (schema, help) {
                data.insert(key("schema"), (describers.schema)(schema));
            }
        }
        let allowed: Vec<Vec<u8>> = allowed_keyword_names();
        let route = braces_for_named_groups(&route.to_string_bytes());
        let callbacks = match callbacks {
            Value::Array(a) => a.clone(),
            _ => PhpArray::new(),
        };
        let mut methods: Vec<Value> = Vec::new();
        let mut endpoints: Vec<Value> = Vec::new();
        let mut links: Option<Value> = None;
        for (_, callback) in callbacks.iter() {
            let Value::Array(callback) = callback else {
                continue;
            };
            if !callback.get_bytes(b"show_in_index").is_some_and(truthy) {
                continue;
            }
            let method_keys: Vec<Value> = match callback.get_bytes(b"methods") {
                Some(Value::Array(m)) => m.iter().map(|(k, _)| key_value(k)).collect(),
                _ => Vec::new(),
            };
            methods.extend(method_keys.iter().cloned());
            let mut endpoint = PhpArray::new();
            endpoint.insert(key("methods"), list(method_keys));
            let callback_batch = callback
                .get_bytes(b"allow_batch")
                .filter(|v| !matches!(v, Value::Null))
                .cloned()
                .unwrap_or_else(|| allow_batch.clone());
            if truthy(&callback_batch) {
                endpoint.insert(key("allow_batch"), callback_batch);
            }
            if let Some(args) = callback
                .get_bytes(b"args")
                .filter(|v| !matches!(v, Value::Null))
            {
                let mut described = PhpArray::new();
                if let Value::Array(args) = args {
                    for (arg_key, opts) in args.iter() {
                        let opts: PhpArray = match opts {
                            Value::String(s) => {
                                let mut o = PhpArray::new();
                                o.insert(Key::from_bytes(s.clone()), Value::Int(0));
                                o
                            }
                            Value::Array(a) => a.clone(),
                            _ => PhpArray::new(),
                        };
                        let mut arg_data = PhpArray::new();
                        for (k, v) in opts.iter() {
                            let name = match k {
                                Key::Int(n) => n.to_string().into_bytes(),
                                Key::String(s) => s.clone(),
                            };
                            if matches!(k, Key::String(_)) && allowed.contains(&name) {
                                arg_data.insert(k.clone(), v.clone());
                            }
                        }
                        arg_data.insert(
                            key("required"),
                            Value::Bool(opts.get_bytes(b"required").is_some_and(truthy)),
                        );
                        described.insert(arg_key.clone(), Value::Array(arg_data));
                    }
                }
                endpoint.insert(key("args"), Value::Array(described));
            }
            endpoints.push(Value::Array(endpoint));
            if !route.contains(&b'{') {
                let href = (describers.rest_url)(&route);
                links = Some(pairs(vec![(
                    "self",
                    list(vec![pairs(vec![("href", Value::String(href))])]),
                )]));
            }
        }
        data.insert(key("methods"), list(methods.clone()));
        data.insert(key("endpoints"), list(endpoints));
        if let Some(links) = links {
            data.insert(key("_links"), links);
        }
        if methods.is_empty() {
            return Value::Null;
        }
        Value::Array(data)
    }

    /// `get_data_for_routes( $routes, $context )`.
    pub fn get_data_for_routes<C: EscapeContext>(
        &self,
        ctx: &mut C,
        routes: &PhpArray,
        context: &Value,
        describers: &mut RouteDescribers<'_>,
    ) -> Value {
        let mut available = PhpArray::new();
        for (route, callbacks) in routes.iter() {
            let data = self.get_data_for_route(&key_value(route), callbacks, context, describers);
            if !truthy(&data) {
                continue;
            }
            let data = apply_filters(ctx, "rest_endpoints_description", data, &[]);
            available.insert(route.clone(), data);
        }
        apply_filters(
            ctx,
            "rest_route_data",
            Value::Array(available),
            &[Value::Array(routes.clone())],
        )
    }
}

/// `get_headers( $server )`.
pub fn get_headers(server: &PhpArray) -> PhpArray {
    let mut headers = PhpArray::new();
    for (k, value) in server.iter() {
        let name = match k {
            Key::Int(n) => n.to_string().into_bytes(),
            Key::String(s) => s.clone(),
        };
        if name.starts_with(b"HTTP_") {
            headers.insert(Key::from_bytes(name[5..].to_vec()), value.clone());
        } else if name == b"REDIRECT_HTTP_AUTHORIZATION"
            && !server.get_bytes(b"HTTP_AUTHORIZATION").is_some_and(truthy)
        {
            headers.insert(key("AUTHORIZATION"), value.clone());
        } else if matches!(
            name.as_slice(),
            b"CONTENT_LENGTH" | b"CONTENT_MD5" | b"CONTENT_TYPE"
        ) {
            headers.insert(Key::from_bytes(name), value.clone());
        }
    }
    headers
}

fn allowed_keyword_names() -> Vec<Vec<u8>> {
    wprs_model::rest_schema::rest_get_allowed_schema_keywords()
        .iter()
        .map(|(_, v)| v.to_string_bytes())
        .collect()
}

/// `get_json_encode_options( $request )`: `JSON_PRETTY_PRINT` (128) for `_pretty`, filtered.
pub fn get_json_encode_options<C: EscapeContext>(ctx: &mut C, has_pretty_param: bool) -> Value {
    let options = if has_pretty_param { 128 } else { 0 };
    apply_filters(
        ctx,
        "rest_json_encode_options",
        Value::Int(options),
        &[Value::Object {
            class: "WP_REST_Request".into(),
            properties: PhpArray::new(),
        }],
    )
}

fn trim_slashes(bytes: &[u8]) -> &[u8] {
    let start = bytes.iter().position(|b| *b != b'/').unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|b| *b != b'/')
        .map_or(start, |p| p + 1);
    &bytes[start..end.max(start)]
}

fn code(text: &[u8]) -> Vec<u8> {
    [b"<code>".as_slice(), text, b"</code>"].concat()
}

fn is_numeric_key(key: &Key) -> bool {
    match key {
        Key::Int(_) => true,
        Key::String(s) => Value::String(s.clone()).numeric_value().is_some(),
    }
}

/// `register_rest_route( $route_namespace, $route, $args, $override )` against `server`;
/// `rest_api_init_done` is `did_action( 'rest_api_init' )`.
pub fn register_rest_route<C: EscapeContext>(
    ctx: &mut C,
    server: &mut RestServerRegistry,
    route_namespace: &Value,
    route: &Value,
    args: &Value,
    override_existing: bool,
    rest_api_init_done: bool,
) -> bool {
    use wprs_hooks::doing_it_wrong;
    let ns = route_namespace.to_string_bytes();
    let rt = route.to_string_bytes();
    if !truthy(route_namespace) {
        let message = [
            b"Routes must be namespaced with plugin or theme name and version. Instead there seems to be an empty namespace '".as_slice(),
            &code(&ns),
            b"' for route '",
            &code(&rt),
            b"'.",
        ]
        .concat();
        doing_it_wrong(ctx, b"register_rest_route", &message, b"4.4.0", false);
        return false;
    }
    if !truthy(route) {
        let message = [
            b"Route must be specified. Instead within the namespace '".as_slice(),
            &code(&ns),
            b"', there seems to be an empty route '",
            &code(&rt),
            b"'.",
        ]
        .concat();
        doing_it_wrong(ctx, b"register_rest_route", &message, b"4.4.0", false);
        return false;
    }
    let clean_namespace = trim_slashes(&ns).to_vec();
    if !matches!(route_namespace, Value::String(s) if *s == clean_namespace) {
        let message = [
            b"Namespace must not start or end with a slash. Instead namespace '".as_slice(),
            &code(&ns),
            b"' for route '",
            &code(&rt),
            b"' seems to contain a slash.",
        ]
        .concat();
        doing_it_wrong(ctx, b"register_rest_route", &message, b"5.4.2", false);
    }
    if !rest_api_init_done {
        let message = [
            b"REST API routes must be registered on the ".as_slice(),
            &code(b"rest_api_init"),
            b" action. Instead route '",
            &code(&rt),
            b"' with namespace '",
            &code(&ns),
            b"' was not registered on this action.",
        ]
        .concat();
        doing_it_wrong(ctx, b"register_rest_route", &message, b"5.1.0", false);
    }
    let mut args = match args {
        Value::Array(a) => a.clone(),
        _ => PhpArray::new(),
    };
    let common_args = match args
        .get_bytes(b"args")
        .filter(|v| !matches!(v, Value::Null))
    {
        Some(common) => {
            let common = common.clone();
            args.remove(&key("args"));
            common
        }
        None => Value::Array(PhpArray::new()),
    };
    if args
        .get_bytes(b"callback")
        .is_some_and(|v| !matches!(v, Value::Null))
    {
        let mut wrapped = PhpArray::new();
        wrapped.insert(Key::Int(0), Value::Array(args));
        args = wrapped;
    }
    let mut defaults = PhpArray::new();
    defaults.insert(key("methods"), text("GET"));
    defaults.insert(key("callback"), Value::Null);
    defaults.insert(key("args"), Value::Array(PhpArray::new()));
    let full_name = [clean_namespace.as_slice(), b"/", trim_slashes(&rt)].concat();
    let keys: Vec<Key> = args.iter().map(|(k, _)| k.clone()).collect();
    for group_key in keys {
        if !is_numeric_key(&group_key) {
            continue;
        }
        let group = match args.get(&group_key) {
            Some(Value::Array(g)) => g.clone(),
            _ => PhpArray::new(),
        };
        let mut merged = array_merge(&defaults, &group);
        let group_args = match merged.get_bytes(b"args") {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };
        let common = match &common_args {
            Value::Array(a) => a.clone(),
            _ => PhpArray::new(),
        };
        let merged_args = array_merge(&common, &group_args);
        merged.insert(key("args"), Value::Array(merged_args.clone()));
        if !merged
            .get_bytes(b"permission_callback")
            .is_some_and(|v| !matches!(v, Value::Null))
        {
            let message = [
                b"The REST API route definition for ".as_slice(),
                &code(&full_name),
                b" is missing the required ",
                &code(b"permission_callback"),
                b" argument. For REST API routes that are intended to be public, use ",
                &code(b"__return_true"),
                b" as the permission callback.",
            ]
            .concat();
            doing_it_wrong(ctx, b"register_rest_route", &message, b"5.5.0", false);
        }
        if merged_args
            .iter()
            .any(|(_, a)| !matches!(a, Value::Array(_)))
        {
            let message = [
                b"REST API ".as_slice(),
                &code(b"$args"),
                b" should be an array of arrays. Non-array value detected for ",
                &code(&full_name),
                b".",
            ]
            .concat();
            doing_it_wrong(ctx, b"register_rest_route", &message, b"6.1.0", false);
        }
        args.insert(group_key, Value::Array(merged));
    }
    let full_route = [b"/".as_slice(), &full_name].concat();
    server.register_route(
        &Value::String(clean_namespace),
        &Value::String(full_route),
        &Value::Array(args),
        override_existing,
    );
    true
}

/// `WP_REST_Server::check_authentication()`.
pub fn check_authentication<C: EscapeContext>(ctx: &mut C) -> Value {
    apply_filters(ctx, "rest_authentication_errors", Value::Null, &[])
}

/// `wp_is_rest_endpoint()`: `serving` is `wp_is_serving_rest_request()`, `dispatching` the
/// global server's `is_dispatching()` (`None` without a server).
pub fn wp_is_rest_endpoint<C: EscapeContext>(
    ctx: &mut C,
    serving: bool,
    dispatching: Option<bool>,
) -> bool {
    let is = serving || dispatching.unwrap_or(false);
    truthy(&apply_filters(
        ctx,
        "wp_is_rest_endpoint",
        Value::Bool(is),
        &[],
    ))
}

/// What `rest_handle_options_request()` returns.
pub enum OptionsOutcome {
    /// The filtered `$response`, unchanged.
    Unchanged,
    /// A new `WP_REST_Response`: its data and matched route.
    Response { data: Value, matched_route: Value },
}

/// `rest_handle_options_request( $response, $handler, $request )`.
pub fn rest_handle_options_request<C: EscapeContext>(
    ctx: &mut C,
    response: &Value,
    server: &mut RestServerRegistry,
    request: &mut crate::request::WpRestRequest,
    describers: &mut RouteDescribers<'_>,
) -> Result<OptionsOutcome, crate::schema::WpError> {
    if truthy(response) || request.get_method() != b"OPTIONS" {
        return Ok(OptionsOutcome::Unchanged);
    }
    let routes = server.get_routes(ctx, &Value::String(Vec::new()));
    let path = request.get_route().to_string_bytes();
    for (route, endpoints) in routes.iter() {
        let route_text = match route {
            Key::Int(n) => n.to_string().into_bytes(),
            Key::String(s) => s.clone(),
        };
        let pattern = [b"@^".as_slice(), &route_text, b"$@i"].concat();
        let Ok(regex) = wprs_php::pcre::compile(&pattern) else {
            continue;
        };
        let Ok(Some(caps)) = regex.captures(&path) else {
            continue;
        };
        let last = (0..caps.len())
            .rev()
            .find(|i| caps.get(*i).is_some())
            .unwrap_or(0);
        let mut url_params = PhpArray::new();
        for (i, name) in regex.capture_names().iter().enumerate() {
            if let Some(name) = name
                && i <= last
            {
                let value = caps.get(i).map_or_else(Vec::new, |m| m.as_bytes().to_vec());
                url_params.insert(
                    Key::from_bytes(name.as_bytes().to_vec()),
                    Value::String(value),
                );
            }
        }
        if let Value::Array(endpoints) = endpoints {
            for (_, endpoint) in endpoints.iter() {
                request.set_url_params(Value::Array(url_params.clone()));
                request.set_attributes(endpoint.clone());
            }
        }
        let route_value = match route {
            Key::Int(n) => Value::Int(*n),
            Key::String(s) => Value::String(s.clone()),
        };
        let data = server.get_data_for_route(&route_value, endpoints, &text("help"), describers);
        return Ok(OptionsOutcome::Response {
            data,
            matched_route: route_value,
        });
    }
    Ok(OptionsOutcome::Response {
        data: Value::Array(PhpArray::new()),
        matched_route: text(""),
    })
}

fn pcre_quote(input: &[u8], delimiter: u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len() + 8);
    for &b in input {
        if matches!(
            b,
            b'.' | b'\\'
                | b'+'
                | b'*'
                | b'?'
                | b'['
                | b'^'
                | b']'
                | b'$'
                | b'('
                | b')'
                | b'{'
                | b'}'
                | b'='
                | b'!'
                | b'<'
                | b'>'
                | b'|'
                | b':'
                | b'-'
                | b'#'
        ) || b == delimiter
        {
            out.push(b'\\');
        }
        out.push(b);
    }
    out
}

fn replace_subslice(haystack: &[u8], needle: &[u8], replacement: &[u8]) -> Vec<u8> {
    if needle.is_empty() {
        return haystack.to_vec();
    }
    let mut out = Vec::with_capacity(haystack.len());
    let mut i = 0;
    while i < haystack.len() {
        if haystack[i..].starts_with(needle) {
            out.extend_from_slice(replacement);
            i += needle.len();
        } else {
            out.push(haystack[i]);
            i += 1;
        }
    }
    out
}

fn collapse_lws(value: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(value.len());
    let mut in_ws = false;
    for &b in value {
        if matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C) {
            if !in_ws {
                out.push(b' ');
                in_ws = true;
            }
        } else {
            out.push(b);
            in_ws = false;
        }
    }
    out
}

impl RestServerRegistry {
    /// `WP_REST_Server::set_status( $code )`.
    pub fn set_status<C: wprs_hooks::HookContext>(
        &mut self,
        ctx: &mut C,
        code: &Value,
        protocol: &str,
        headers_sent: bool,
    ) {
        if let Some((header_line, status)) =
            wprs_hooks::status_header(ctx, code, b"", protocol, headers_sent)
        {
            self.status_code = Some(status);
            self.status_header_line = Some(header_line);
        }
    }

    /// `WP_REST_Server::send_header( $key, $value )`.
    /// Collapses linear whitespace (`/\s+/` -> `' '`) and replaces any existing
    /// header matching `$key` case-insensitively (appending at the end like PHP `header()`).
    pub fn send_header(&mut self, header_key: &[u8], value: &[u8]) {
        let sanitized = collapse_lws(value);
        self.emitted_headers
            .retain(|(k, _)| !k.eq_ignore_ascii_case(header_key));
        self.emitted_headers.push((header_key.to_vec(), sanitized));
    }

    /// `WP_REST_Server::send_headers( $headers )`.
    pub fn send_headers(&mut self, headers: &PhpArray) {
        for (k, v) in headers.iter() {
            let key_bytes = match k {
                Key::Int(n) => n.to_string().into_bytes(),
                Key::String(s) => s.clone(),
            };
            self.send_header(&key_bytes, &v.to_string_bytes());
        }
    }

    /// `WP_REST_Server::remove_header( $key )`.
    /// Matches PHP `header_remove( $key )`: removes any header matching `$key`
    /// case-insensitively; an empty string removes nothing.
    pub fn remove_header(&mut self, header_key: &[u8]) {
        if header_key.is_empty() {
            return;
        }
        self.emitted_headers
            .retain(|(k, _)| !k.eq_ignore_ascii_case(header_key));
    }

    /// Emitted headers formatted as `"Name: Value"`, matching PHP `headers_list()`.
    pub fn emitted_headers_list(&self) -> Vec<Vec<u8>> {
        self.emitted_headers
            .iter()
            .map(|(k, v)| [k.as_slice(), b": ", v.as_slice()].concat())
            .collect()
    }

    /// `WP_REST_Server::json_error( $code, $message, $status = null )`.
    pub fn json_error<C: wprs_hooks::HookContext>(
        &mut self,
        ctx: &mut C,
        code: &Value,
        message: &Value,
        status: Option<&Value>,
        protocol: &str,
        headers_sent: bool,
    ) -> Value {
        if let Some(st) = status.filter(|v| truthy(v)) {
            self.set_status(ctx, st, protocol, headers_sent);
        }
        let mut error = PhpArray::new();
        error.insert(key("code"), code.clone());
        error.insert(key("message"), message.clone());
        match wprs_php::functions_php::wp_json_encode(&Value::Array(error), 0, 512) {
            Some(bytes) => Value::String(bytes),
            None => Value::Bool(false),
        }
    }

    /// `WP_REST_Server::get_json_last_error()` given PHP's `json_last_error()` code.
    pub fn get_json_last_error(json_error_code: i64) -> Value {
        let msg = match json_error_code {
            0 => return Value::Bool(false),
            1 => "Maximum stack depth exceeded",
            2 => "State mismatch (invalid or malformed JSON)",
            3 => "Control character error, possibly incorrectly encoded",
            4 => "Syntax error",
            5 => "Malformed UTF-8 characters, possibly incorrectly encoded",
            6 => "Recursion detected",
            7 => "Inf and NaN cannot be JSON encoded",
            8 => "Type is not supported",
            9 => "The decoded property name is invalid",
            10 => "Single unpaired UTF-16 surrogate in unicode escape",
            _ => "Unknown error",
        };
        text(msg)
    }

    /// `WP_REST_Server::get_raw_data()`.
    /// Uses cached `$HTTP_RAW_POST_DATA` if set, otherwise reads `php://input` and caches it.
    pub fn get_raw_data(http_raw_post_data: &mut Option<Vec<u8>>, php_input: &[u8]) -> Vec<u8> {
        if http_raw_post_data.is_none() {
            *http_raw_post_data = Some(php_input.to_vec());
        }
        http_raw_post_data.clone().unwrap_or_default()
    }

    /// `WP_REST_Server::get_response_links( $response )` (without dynamic targetHints lookup).
    pub fn get_response_links(response: &crate::response::WpRestResponse) -> PhpArray {
        let links = response.get_links();
        if links.iter().next().is_none() {
            return PhpArray::new();
        }
        let mut data = PhpArray::new();
        for (rel, items) in links.iter() {
            let mut list_items = PhpArray::new();
            let mut idx = 0i64;
            if let Value::Array(group) = items {
                for (_, item) in group.iter() {
                    if let Value::Array(entry) = item {
                        let mut attrs = match entry.get_bytes(b"attributes") {
                            Some(Value::Array(a)) => a.clone(),
                            _ => PhpArray::new(),
                        };
                        let href = entry.get_bytes(b"href").cloned().unwrap_or(Value::Null);
                        attrs.insert(key("href"), href);
                        list_items.insert(Key::Int(idx), Value::Array(attrs));
                        idx += 1;
                    }
                }
            }
            data.insert(rel.clone(), Value::Array(list_items));
        }
        data
    }

    /// `WP_REST_Server::get_compact_response_links( $response )`.
    pub fn get_compact_response_links<C: wprs_hooks::HookContext>(
        ctx: &mut C,
        response: &crate::response::WpRestResponse,
    ) -> PhpArray {
        let mut links = Self::get_response_links(response);
        if links.iter().next().is_none() {
            return PhpArray::new();
        }
        let curies_val = response.get_curies(ctx);
        let curies: Vec<PhpArray> = match curies_val {
            Value::Array(a) => a
                .iter()
                .filter_map(|(_, v)| {
                    if let Value::Array(c) = v {
                        Some(c.clone())
                    } else {
                        None
                    }
                })
                .collect(),
            _ => Vec::new(),
        };
        let mut used_curies: Vec<(Vec<u8>, PhpArray)> = Vec::new();
        let snapshot: Vec<(Key, Value)> =
            links.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        for (rel_key, items) in snapshot {
            let rel_bytes = match &rel_key {
                Key::Int(n) => n.to_string().into_bytes(),
                Key::String(s) => s.clone(),
            };
            for curie in &curies {
                let Some(href_bytes) = curie.get_bytes(b"href").map(Value::to_string_bytes) else {
                    continue;
                };
                let Some(name_bytes) = curie.get_bytes(b"name").map(Value::to_string_bytes) else {
                    continue;
                };
                let prefix = match href_bytes.windows(5).position(|w| w == b"{rel}") {
                    Some(pos) => &href_bytes[..pos],
                    None => &[],
                };
                if !rel_bytes.starts_with(prefix) {
                    continue;
                }
                let quoted = pcre_quote(&href_bytes, b'!');
                let pattern_body = replace_subslice(&quoted, b"\\{rel\\}", b"(.+)");
                let pattern = [b"!".as_slice(), &pattern_body, b"!"].concat();
                if let Ok(regex) = wprs_php::pcre::compile(&pattern)
                    && let Ok(Some(caps)) = regex.captures(&rel_bytes)
                    && let Some(m) = caps.get(1)
                {
                    let new_rel = [name_bytes.as_slice(), b":", m.as_bytes()].concat();
                    if let Some((_, existing)) =
                        used_curies.iter_mut().find(|(n, _)| *n == name_bytes)
                    {
                        *existing = curie.clone();
                    } else {
                        used_curies.push((name_bytes, curie.clone()));
                    }
                    links.remove(&rel_key);
                    links.insert(Key::from_bytes(new_rel), items);
                    break;
                }
            }
        }
        if !used_curies.is_empty() {
            let mut curie_list = PhpArray::new();
            for (i, (_, c)) in used_curies.into_iter().enumerate() {
                curie_list.insert(Key::Int(i as i64), Value::Array(c));
            }
            links.insert(key("curies"), Value::Array(curie_list));
        }
        links
    }

    /// `WP_REST_Server::response_to_data( $response, $embed )` (for non-embedded or empty-embed responses).
    pub fn response_to_data<C: wprs_hooks::HookContext>(
        &self,
        ctx: &mut C,
        response: &crate::response::WpRestResponse,
        _embed: &Value,
    ) -> Value {
        let mut data = response.get_data().clone();
        let links = Self::get_compact_response_links(ctx, response);
        if links.iter().next().is_some() {
            let mut arr = match data {
                Value::Array(a) => a,
                _ => PhpArray::new(),
            };
            arr.insert(key("_links"), Value::Array(links));
            data = Value::Array(arr);
        }
        data
    }

    /// `WP_REST_Server::envelope_response( $response, $embed )`.
    pub fn envelope_response<C: wprs_hooks::HookContext>(
        &self,
        ctx: &mut C,
        response: &crate::response::WpRestResponse,
        embed: &Value,
    ) -> crate::response::WpRestResponse {
        let mut envelope = PhpArray::new();
        envelope.insert(key("body"), self.response_to_data(ctx, response, embed));
        envelope.insert(key("status"), Value::Int(response.get_status()));
        envelope.insert(key("headers"), response.get_headers().clone());

        let filtered = apply_filters(
            ctx,
            "rest_envelope_response",
            Value::Array(envelope),
            &[Value::Object {
                class: "WP_REST_Response".into(),
                properties: PhpArray::new(),
            }],
        );

        crate::response::WpRestResponse::new(
            filtered,
            &Value::Int(200),
            Value::Array(PhpArray::new()),
        )
    }
}
