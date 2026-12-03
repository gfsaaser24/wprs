//! WordPress HTTP proxy support (`wp-includes/class-wp-http-proxy.php`).

use wprs_hooks::apply_filters;
use wprs_php::{Key, PhpArray, Value};

use crate::validate::{ParsedUrlParts, parse_url_parts};
use crate::{HttpConfig, HttpContext};

/// Core class used to implement HTTP API proxy support (`WP_HTTP_Proxy`).
#[derive(Debug, Clone)]
pub struct WpHttpProxy {
    config: HttpConfig,
}

impl WpHttpProxy {
    /// Create a proxy helper from an explicit [`HttpConfig`].
    pub fn from_config(config: HttpConfig) -> Self {
        Self { config }
    }

    /// Create a proxy helper from the current request context.
    pub fn new<C: HttpContext>(ctx: &C) -> Self {
        Self::from_config(ctx.http_config())
    }

    /// Whether proxy connection should be used (`WP_PROXY_HOST` and `WP_PROXY_PORT`).
    pub fn is_enabled(&self) -> bool {
        self.config
            .proxy_host
            .as_deref()
            .is_some_and(|h| !h.is_empty())
            && self.config.proxy_port.is_some_and(|p| p > 0)
    }

    /// Whether authentication should be used (`WP_PROXY_USERNAME` and `WP_PROXY_PASSWORD`).
    pub fn use_authentication(&self) -> bool {
        self.config.proxy_username.is_some() && self.config.proxy_password.is_some()
    }

    /// Retrieve the host for the proxy server.
    pub fn host(&self) -> &str {
        self.config.proxy_host.as_deref().unwrap_or("")
    }

    /// Retrieve the port for the proxy server.
    pub fn port(&self) -> u16 {
        self.config.proxy_port.unwrap_or(0)
    }

    /// Retrieve the username for proxy authentication.
    pub fn username(&self) -> &str {
        self.config.proxy_username.as_deref().unwrap_or("")
    }

    /// Retrieve the password for proxy authentication.
    pub fn password(&self) -> &str {
        self.config.proxy_password.as_deref().unwrap_or("")
    }

    /// Retrieve authentication string (`username:password`).
    pub fn authentication(&self) -> String {
        format!("{}:{}", self.username(), self.password())
    }

    /// Retrieve the `Proxy-Authorization` header value (`Basic ...`).
    pub fn authentication_header_value(&self) -> String {
        format!("Basic {}", base64_encode(self.authentication().as_bytes()))
    }

    /// Retrieve full header line for proxy authentication.
    pub fn authentication_header(&self) -> String {
        format!(
            "Proxy-Authorization: {}",
            self.authentication_header_value()
        )
    }

    /// Determines whether the request should be sent through a proxy.
    pub fn send_through_proxy<C: HttpContext>(&self, ctx: &mut C, uri: &str) -> bool {
        let Some(check) = parse_url_parts(uri) else {
            return true;
        };
        let Some(ref check_host) = check.host else {
            return true;
        };

        let site_url = ctx.site_url();
        let home = parse_url_parts(&site_url);

        let check_val = parsed_url_to_value(&check);
        let home_val = home
            .as_ref()
            .map(parsed_url_to_value)
            .unwrap_or(Value::Bool(false));
        let filtered = apply_filters(
            ctx,
            "pre_http_send_through_proxy",
            Value::Null,
            &[Value::String(uri.as_bytes().to_vec()), check_val, home_val],
        );
        if !matches!(filtered, Value::Null) {
            return filtered.to_bool();
        }

        if check_host == "localhost"
            || home
                .as_ref()
                .and_then(|h| h.host.as_deref())
                .is_some_and(|h| h == check_host)
        {
            return false;
        }

        let Some(ref bypass_raw) = self.config.proxy_bypass_hosts else {
            return true;
        };

        let bypass_hosts = split_bypass_hosts(bypass_raw);
        if bypass_raw.contains('*') {
            let mut patterns = Vec::with_capacity(bypass_hosts.len());
            for host in &bypass_hosts {
                let escaped = preg_quote(host).replace(r"\*", ".+");
                patterns.push(escaped);
            }
            let regex = format!("/^({})$/i", patterns.join("|"));
            !wprs_php::pcre::preg_match(regex.as_bytes(), check_host.as_bytes())
                .ok()
                .flatten()
                .is_some()
        } else {
            !bypass_hosts.iter().any(|h| h == check_host)
        }
    }
}

fn split_bypass_hosts(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b',' {
            out.push(raw[start..i].to_string());
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            start = i;
        } else {
            i += 1;
        }
    }
    out.push(raw[start..].to_string());
    out
}

fn preg_quote(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if matches!(
            ch,
            '.' | '\\'
                | '+'
                | '*'
                | '?'
                | '['
                | '^'
                | ']'
                | '$'
                | '('
                | ')'
                | '{'
                | '}'
                | '='
                | '!'
                | '<'
                | '>'
                | '|'
                | ':'
                | '-'
                | '#'
                | '/'
        ) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn parsed_url_to_value(parsed: &ParsedUrlParts) -> Value {
    let mut arr = PhpArray::new();
    if let Some(ref s) = parsed.scheme {
        arr.insert(
            Key::String(b"scheme".to_vec()),
            Value::String(s.as_bytes().to_vec()),
        );
    }
    if let Some(ref h) = parsed.host {
        arr.insert(
            Key::String(b"host".to_vec()),
            Value::String(h.as_bytes().to_vec()),
        );
    }
    if let Some(p) = parsed.port {
        arr.insert(Key::String(b"port".to_vec()), Value::Int(i64::from(p)));
    }
    if let Some(ref u) = parsed.user {
        arr.insert(
            Key::String(b"user".to_vec()),
            Value::String(u.as_bytes().to_vec()),
        );
    }
    if let Some(ref p) = parsed.pass {
        arr.insert(
            Key::String(b"pass".to_vec()),
            Value::String(p.as_bytes().to_vec()),
        );
    }
    if let Some(ref p) = parsed.path {
        arr.insert(
            Key::String(b"path".to_vec()),
            Value::String(p.as_bytes().to_vec()),
        );
    }
    if let Some(ref q) = parsed.query {
        arr.insert(
            Key::String(b"query".to_vec()),
            Value::String(q.as_bytes().to_vec()),
        );
    }
    if let Some(ref f) = parsed.fragment {
        arr.insert(
            Key::String(b"fragment".to_vec()),
            Value::String(f.as_bytes().to_vec()),
        );
    }
    Value::Array(arr)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RequestArgs, wp_remote_get, wp_remote_retrieve_body};
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::thread;
    use wprs_hooks::{HookContext, Hooks, Registry};

    struct ProxyTestCtx {
        hooks: Hooks<Self>,
        config: HttpConfig,
        site_url: String,
    }

    impl HookContext for ProxyTestCtx {
        fn hooks(&mut self) -> &mut Hooks<Self> {
            &mut self.hooks
        }
    }

    impl HttpContext for ProxyTestCtx {
        fn home_url(&mut self) -> String {
            self.site_url.clone()
        }
        fn site_url(&mut self) -> String {
            self.site_url.clone()
        }
        fn wp_version(&self) -> &str {
            "7.1.4"
        }
        fn http_config(&self) -> HttpConfig {
            self.config.clone()
        }
        fn temp_dir(&self) -> PathBuf {
            std::env::temp_dir()
        }
    }

    #[test]
    fn proxy_enabled_auth_and_bypass() {
        let mut ctx = ProxyTestCtx {
            hooks: Hooks::new(Arc::new(Registry::default())),
            config: HttpConfig {
                proxy_host: Some("127.0.0.1".into()),
                proxy_port: Some(8080),
                proxy_username: Some("alice".into()),
                proxy_password: Some("s3cret".into()),
                proxy_bypass_hosts: Some("bypass.example, *.internal.test".into()),
                ..Default::default()
            },
            site_url: "http://mysite.test".into(),
        };

        let proxy = WpHttpProxy::new(&ctx);
        assert!(proxy.is_enabled());
        assert!(proxy.use_authentication());
        assert_eq!(
            proxy.authentication_header(),
            "Proxy-Authorization: Basic YWxpY2U6czNjcmV0"
        );

        assert!(!proxy.send_through_proxy(&mut ctx, "http://localhost/path"));
        assert!(!proxy.send_through_proxy(&mut ctx, "http://mysite.test/wp-cron.php"));
        assert!(!proxy.send_through_proxy(&mut ctx, "http://bypass.example/api"));
        assert!(!proxy.send_through_proxy(&mut ctx, "https://sub.INTERNAL.test/ok"));
        assert!(proxy.send_through_proxy(&mut ctx, "https://example.com/resource"));
    }

    #[test]
    fn http_request_routes_through_proxy_with_basic_auth() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock proxy");
        let port = listener.local_addr().unwrap().port();

        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut lines = Vec::new();
            loop {
                let mut line = String::new();
                let n = reader.read_line(&mut line).unwrap();
                if n == 0 || line == "\r\n" || line == "\n" {
                    break;
                }
                lines.push(line.trim_end_matches(['\r', '\n']).to_string());
            }
            let req_line = lines.first().cloned().unwrap_or_default();
            let auth = lines
                .iter()
                .find(|l| l.to_ascii_lowercase().starts_with("proxy-authorization:"))
                .cloned()
                .unwrap_or_default();
            let body = format!("{req_line}|{auth}");
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream.write_all(resp.as_bytes()).unwrap();
        });

        let mut ctx = ProxyTestCtx {
            hooks: Hooks::new(Arc::new(Registry::default())),
            config: HttpConfig {
                proxy_host: Some("127.0.0.1".into()),
                proxy_port: Some(port),
                proxy_username: Some("user".into()),
                proxy_password: Some("pass".into()),
                ..Default::default()
            },
            site_url: "http://mysite.test".into(),
        };

        let resp = wp_remote_get(
            &mut ctx,
            "http://example.com/hello?a=1",
            RequestArgs::default(),
        )
        .expect("proxied GET should succeed");
        let body = String::from_utf8_lossy(wp_remote_retrieve_body(&resp)).into_owned();
        handle.join().unwrap();

        assert!(body.starts_with("GET http://example.com/hello?a=1 HTTP/"));
        assert!(body.contains("Proxy-Authorization: Basic dXNlcjpwYXNz"));
    }
}
