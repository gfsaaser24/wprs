//! `WP_HTTP_Response` and `WP_REST_Response` from pinned
//! wp-includes/class-wp-http-response.php and
//! wp-includes/rest-api/class-wp-rest-response.php.

use crate::rest_misc::ErrorEntry;
use wprs_hooks::{HookContext, apply_filters};
use wprs_php::{Key, PhpArray, Value, absint};

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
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
        other => Key::from_bytes(other.to_string_bytes()),
    }
}

fn append(list: &mut PhpArray, item: Value) {
    let next = list
        .iter()
        .filter_map(|(k, _)| if let Key::Int(n) = k { Some(*n) } else { None })
        .max()
        .map_or(0, |n| n + 1);
    list.insert(Key::Int(next), item);
}

/// A `WP_REST_Response` (its `WP_HTTP_Response` parent included).
#[derive(Clone, Debug)]
pub struct WpRestResponse {
    data: Value,
    headers: Value,
    status: i64,
    links: PhpArray,
    matched_route: Value,
    matched_handler: Value,
}

impl WpRestResponse {
    /// `new WP_REST_Response( $data, $status, $headers )`.
    pub fn new(data: Value, status: &Value, headers: Value) -> Self {
        Self {
            data,
            headers,
            status: absint(status).to_int(),
            links: PhpArray::new(),
            matched_route: Value::String(Vec::new()),
            matched_handler: Value::Null,
        }
    }

    pub fn get_data(&self) -> &Value {
        &self.data
    }
    pub fn set_data(&mut self, data: Value) {
        self.data = data;
    }
    pub fn get_headers(&self) -> &Value {
        &self.headers
    }
    pub fn set_headers(&mut self, headers: Value) {
        self.headers = headers;
    }
    pub fn get_status(&self) -> i64 {
        self.status
    }
    pub fn set_status(&mut self, code: &Value) {
        self.status = absint(code).to_int();
    }

    /// `header( $key, $value, $replace )`.
    pub fn header(&mut self, name: &Value, value: &Value, replace: bool) {
        let k = array_key(name);
        let mut headers = match &self.headers {
            Value::Array(a) => a.clone(),
            _ => PhpArray::new(),
        };
        let existing = headers
            .get(&k)
            .filter(|v| !matches!(v, Value::Null))
            .cloned();
        match existing {
            Some(old) if !replace => {
                let joined = [
                    old.to_string_bytes(),
                    b", ".to_vec(),
                    value.to_string_bytes(),
                ]
                .concat();
                headers.insert(k, Value::String(joined));
            }
            _ => headers.insert(k, value.clone()),
        }
        self.headers = Value::Array(headers);
    }

    /// `add_link( $rel, $href, $attributes )`.
    pub fn add_link(&mut self, rel: &Value, href: &Value, attributes: &Value) {
        let k = array_key(rel);
        let mut group = match self.links.get(&k) {
            Some(Value::Array(g)) if g.iter().next().is_some() => g.clone(),
            _ => PhpArray::new(),
        };
        let mut attrs = match attributes {
            Value::Array(a) => a.clone(),
            _ => PhpArray::new(),
        };
        if attrs
            .get_bytes(b"href")
            .is_some_and(|v| !matches!(v, Value::Null))
        {
            attrs.remove(&key("href"));
        }
        let mut link = PhpArray::new();
        link.insert(key("href"), href.clone());
        link.insert(key("attributes"), Value::Array(attrs));
        append(&mut group, Value::Array(link));
        self.links.insert(k, Value::Array(group));
    }

    /// `remove_link( $rel, $href )`; `None` is `$href = null`.
    pub fn remove_link(&mut self, rel: &Value, href: Option<&Value>) {
        let k = array_key(rel);
        let Some(Value::Array(group)) = self.links.get(&k).cloned() else {
            return;
        };
        let remaining = match href.filter(|h| truthy(h)) {
            Some(href) => {
                let mut kept = PhpArray::new();
                for (i, link) in group.iter() {
                    let same = match link {
                        Value::Array(l) => l.get_bytes(b"href").is_some_and(|h| href.loose_eq(h)),
                        _ => false,
                    };
                    if !same {
                        kept.insert(i.clone(), link.clone());
                    }
                }
                kept
            }
            None => PhpArray::new(),
        };
        if remaining.iter().next().is_none() {
            self.links.remove(&k);
        } else {
            self.links.insert(k, Value::Array(remaining));
        }
    }

    /// `add_links( $links )`.
    pub fn add_links(&mut self, links: &PhpArray) {
        for (rel, set) in links.iter() {
            let rel = match rel {
                Key::Int(n) => Value::Int(*n),
                Key::String(s) => Value::String(s.clone()),
            };
            let Value::Array(set) = set else { continue };
            let singles: Vec<PhpArray> = if set
                .get_bytes(b"href")
                .is_some_and(|v| !matches!(v, Value::Null))
            {
                vec![set.clone()]
            } else {
                set.iter()
                    .filter_map(|(_, v)| {
                        if let Value::Array(a) = v {
                            Some(a.clone())
                        } else {
                            None
                        }
                    })
                    .collect()
            };
            for attributes in singles {
                let href = attributes
                    .get_bytes(b"href")
                    .cloned()
                    .unwrap_or(Value::Null);
                self.add_link(&rel, &href, &Value::Array(attributes));
            }
        }
    }

    pub fn get_links(&self) -> &PhpArray {
        &self.links
    }

    /// `link_header( $rel, $link, $other )`.
    pub fn link_header(&mut self, rel: &[u8], link: &[u8], other: &PhpArray) {
        let mut header = [b"<".as_slice(), link, b">; rel=\"", rel, b"\""].concat();
        for (k, v) in other.iter() {
            let name = match k {
                Key::Int(n) => n.to_string().into_bytes(),
                Key::String(s) => s.clone(),
            };
            let value = if name == b"title" {
                [b"\"".as_slice(), &v.to_string_bytes(), b"\""].concat()
            } else {
                v.to_string_bytes()
            };
            header = [header, b"; ".to_vec(), name, b"=".to_vec(), value].concat();
        }
        self.header(
            &Value::String(b"Link".to_vec()),
            &Value::String(header),
            false,
        );
    }

    pub fn get_matched_route(&self) -> &Value {
        &self.matched_route
    }
    pub fn set_matched_route(&mut self, route: Value) {
        self.matched_route = route;
    }
    pub fn get_matched_handler(&self) -> &Value {
        &self.matched_handler
    }
    pub fn set_matched_handler(&mut self, handler: Value) {
        self.matched_handler = handler;
    }

    pub fn is_error(&self) -> bool {
        self.status >= 400
    }

    /// `as_error()`: the `WP_Error::add()` calls it makes, or `None` for null.
    pub fn as_error(&self) -> Option<Vec<ErrorEntry>> {
        if !self.is_error() {
            return None;
        }
        let entry = |code: &Value, message: &Value, data: &Value| ErrorEntry {
            code: code.to_string_bytes(),
            message: message.to_string_bytes(),
            data: data.clone(),
        };
        let mut entries = Vec::new();
        if let Value::Array(data) = &self.data {
            let get =
                |a: &PhpArray, n: &str| a.get_bytes(n.as_bytes()).cloned().unwrap_or(Value::Null);
            entries.push(entry(
                &get(data, "code"),
                &get(data, "message"),
                &get(data, "data"),
            ));
            if let Some(Value::Array(additional)) =
                data.get_bytes(b"additional_errors").filter(|v| truthy(v))
            {
                for (_, err) in additional.iter() {
                    if let Value::Array(e) = err {
                        entries.push(entry(&get(e, "code"), &get(e, "message"), &get(e, "data")));
                    }
                }
            }
        } else {
            let mut data = PhpArray::new();
            data.insert(key("status"), Value::Int(self.status));
            entries.push(entry(
                &Value::Int(self.status),
                &Value::String(Vec::new()),
                &Value::Array(data),
            ));
        }
        Some(entries)
    }

    /// `get_curies()`.
    pub fn get_curies<C: HookContext>(&self, ctx: &mut C) -> Value {
        let mut wp = PhpArray::new();
        wp.insert(key("name"), Value::String(b"wp".to_vec()));
        wp.insert(
            key("href"),
            Value::String(b"https://api.w.org/{rel}".to_vec()),
        );
        wp.insert(key("templated"), Value::Bool(true));
        let mut curies = PhpArray::new();
        curies.insert(Key::Int(0), Value::Array(wp));
        let additional = apply_filters(
            ctx,
            "rest_response_link_curies",
            Value::Array(PhpArray::new()),
            &[],
        );
        let mut out = PhpArray::new();
        let mut next = 0i64;
        for part in [Value::Array(curies), additional] {
            if let Value::Array(a) = part {
                for (k, v) in a.iter() {
                    match k {
                        Key::Int(_) => {
                            out.insert(Key::Int(next), v.clone());
                            next += 1;
                        }
                        Key::String(_) => out.insert(k.clone(), v.clone()),
                    }
                }
            }
        }
        Value::Array(out)
    }
}
