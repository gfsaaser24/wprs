//! The request-environment helpers of wp-includes/load.php (7.1.4) over a
//! `$_SERVER` / `$_GET` array: wp_fix_server_vars(),
//! wp_populate_basic_auth_from_authorization_header(), is_ssl(),
//! wp_is_json_request(), wp_is_jsonp_request(), wp_is_json_media_type() and
//! wp_is_xml_request().
use crate::pcre::{preg_match, preg_replace};
use crate::value::{Key, PhpArray, Value};

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn get<'a>(server: &'a PhpArray, name: &str) -> Option<&'a Value> {
    server.get(&key(name)).filter(|v| **v != Value::Null)
}

fn text(value: &Value) -> Vec<u8> {
    value.to_string_bytes()
}

/// PHP base64_decode() in its default (non-strict) mode for the characters
/// the basic-auth pattern admits.
fn base64_decode(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut bits: u32 = 0;
    let mut count = 0;
    for &c in input {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => continue,
        };
        bits = (bits << 6) | u32::from(v);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    out
}

/// wp_populate_basic_auth_from_authorization_header()
pub fn wp_populate_basic_auth_from_authorization_header(server: &mut PhpArray) {
    if get(server, "HTTP_AUTHORIZATION").is_none()
        && get(server, "REDIRECT_HTTP_AUTHORIZATION").is_none()
    {
        return;
    }
    if get(server, "PHP_AUTH_USER").is_some() || get(server, "PHP_AUTH_PW").is_some() {
        return;
    }
    let header = text(
        get(server, "HTTP_AUTHORIZATION")
            .or_else(|| get(server, "REDIRECT_HTTP_AUTHORIZATION"))
            .expect("checked above"),
    );
    if !matches!(
        preg_match(br"%^Basic [a-z\d/+]*={0,2}$%i", &header),
        Ok(Some(_))
    ) {
        return;
    }
    let userpass = base64_decode(header.get(6..).unwrap_or(&[]));
    let Some(colon) = userpass.iter().position(|b| *b == b':') else {
        return;
    };
    server.insert(
        key("PHP_AUTH_USER"),
        Value::String(userpass[..colon].to_vec()),
    );
    server.insert(
        key("PHP_AUTH_PW"),
        Value::String(userpass[colon + 1..].to_vec()),
    );
}

/// wp_fix_server_vars(): `sapi` is PHP_SAPI. Returns the new `$PHP_SELF`.
pub fn wp_fix_server_vars(server: &mut PhpArray, sapi: &str) -> Value {
    // array_merge( $defaults, $_SERVER )
    let mut merged = PhpArray::new();
    merged.insert(key("SERVER_SOFTWARE"), Value::String(Vec::new()));
    merged.insert(key("REQUEST_URI"), Value::String(Vec::new()));
    let mut next = 0;
    for (k, v) in server.iter() {
        match k {
            Key::Int(_) => {
                merged.insert(Key::Int(next), v.clone());
                next += 1;
            }
            Key::String(_) => merged.insert(k.clone(), v.clone()),
        }
    }
    *server = merged;
    let request_uri = get(server, "REQUEST_URI").cloned().unwrap_or(Value::Null);
    let software = text(get(server, "SERVER_SOFTWARE").unwrap_or(&Value::Null));
    if !request_uri.to_bool() || (sapi != "cgi-fcgi" && software.starts_with(b"Microsoft-IIS/")) {
        if let Some(original) = get(server, "HTTP_X_ORIGINAL_URL").cloned() {
            server.insert(key("REQUEST_URI"), original);
        } else if let Some(rewrite) = get(server, "HTTP_X_REWRITE_URL").cloned() {
            server.insert(key("REQUEST_URI"), rewrite);
        } else {
            if get(server, "PATH_INFO").is_none()
                && let Some(orig) = get(server, "ORIG_PATH_INFO").cloned()
            {
                server.insert(key("PATH_INFO"), orig);
            }
            if let Some(path_info) = get(server, "PATH_INFO").cloned() {
                let script_name = server
                    .get(&key("SCRIPT_NAME"))
                    .cloned()
                    .unwrap_or(Value::Null);
                if path_info == script_name {
                    server.insert(key("REQUEST_URI"), path_info);
                } else {
                    let joined = [text(&script_name), text(&path_info)].concat();
                    server.insert(key("REQUEST_URI"), Value::String(joined));
                }
            }
            if let Some(query) = get(server, "QUERY_STRING").filter(|q| q.to_bool()).cloned() {
                let mut uri = text(server.get(&key("REQUEST_URI")).unwrap_or(&Value::Null));
                uri.push(b'?');
                uri.extend(text(&query));
                server.insert(key("REQUEST_URI"), Value::String(uri));
            }
        }
    }
    if get(server, "SCRIPT_FILENAME").is_some_and(|f| text(f).ends_with(b"php.cgi")) {
        let translated = server
            .get(&key("PATH_TRANSLATED"))
            .cloned()
            .unwrap_or(Value::Null);
        server.insert(key("SCRIPT_FILENAME"), translated);
    }
    if get(server, "SCRIPT_NAME").is_some_and(|n| text(n).windows(7).any(|w| w == b"php.cgi")) {
        server.remove(&key("PATH_INFO"));
    }
    let mut php_self = server.get(&key("PHP_SELF")).cloned().unwrap_or(Value::Null);
    if !php_self.to_bool() {
        let uri = text(server.get(&key("REQUEST_URI")).unwrap_or(&Value::Null));
        let stripped = preg_replace(br"/(\?.*)?$/", b"", &uri, None)
            .map(|(s, _)| s)
            .unwrap_or(uri);
        server.insert(key("PHP_SELF"), Value::String(stripped.clone()));
        php_self = Value::String(stripped);
    }
    wp_populate_basic_auth_from_authorization_header(server);
    php_self
}

/// is_ssl()
pub fn is_ssl(server: &PhpArray) -> bool {
    if let Some(https) = get(server, "HTTPS") {
        let value = text(https);
        return value.eq_ignore_ascii_case(b"on") || value == b"1";
    }
    get(server, "SERVER_PORT").is_some_and(|p| text(p) == b"443")
}

/// wp_is_json_media_type( $media_type )
pub fn wp_is_json_media_type(media_type: &[u8]) -> bool {
    matches!(
        preg_match(
            br"/(^|\s|,)application\/([\w!#\$&-\^\.\+]+\+)?json(\+oembed)?($|\s|;|,)/i",
            media_type
        ),
        Ok(Some(_))
    )
}

/// wp_is_json_request()
pub fn wp_is_json_request(server: &PhpArray) -> bool {
    get(server, "HTTP_ACCEPT").is_some_and(|v| wp_is_json_media_type(&text(v)))
        || get(server, "CONTENT_TYPE").is_some_and(|v| wp_is_json_media_type(&text(v)))
}

/// wp_is_jsonp_request(): `jsonp_enabled` is the `rest_jsonp_enabled` filter.
pub fn wp_is_jsonp_request(get_vars: &PhpArray, jsonp_enabled: bool) -> bool {
    let Some(callback) = get(get_vars, "_jsonp") else {
        return false;
    };
    if !crate::functions_php::wp_check_jsonp_callback(callback) {
        return false;
    }
    jsonp_enabled
}

/// wp_is_xml_request()
pub fn wp_is_xml_request(server: &PhpArray) -> bool {
    const ACCEPTED: [&[u8]; 6] = [
        b"text/xml",
        b"application/rss+xml",
        b"application/atom+xml",
        b"application/rdf+xml",
        b"text/xml+oembed",
        b"application/xml+oembed",
    ];
    if let Some(accept) = get(server, "HTTP_ACCEPT") {
        let accept = text(accept);
        if ACCEPTED
            .iter()
            .any(|t| accept.windows(t.len()).any(|w| w == *t))
        {
            return true;
        }
    }
    matches!(get(server, "CONTENT_TYPE"), Some(Value::String(s)) if ACCEPTED.contains(&s.as_slice()))
}
