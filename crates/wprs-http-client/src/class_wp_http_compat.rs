//! Port of remaining `WP_Http` methods (`wp-includes/class-wp-http.php`):
//! `_dispatch_request`, `browser_redirect_compatibility`, `chunkTransferDecode`,
//! `parse_url`, `processHeaders`, `processResponse`.

use std::collections::BTreeMap;
use url::Url;
use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

use crate::{HttpContext, HttpError, HttpResponse, RequestArgs, WpHttpCookie, wp_remote_request};

/// Result of `WP_Http::processHeaders()`.
#[derive(Debug, Clone)]
pub struct ProcessedHeaders {
    pub code: i64,
    pub message: String,
    pub headers: BTreeMap<String, Vec<String>>,
    pub cookies: Vec<WpHttpCookie>,
}

/// Rust port of the remaining `WP_Http` helper methods.
pub struct WpHttpCompat;

impl WpHttpCompat {
    /// `WP_Http::processResponse( $response )`
    pub fn process_response(response: &str) -> (String, String) {
        match response.split_once("\r\n\r\n") {
            Some((h, b)) => (h.to_string(), b.to_string()),
            None => (response.to_string(), String::new()),
        }
    }

    /// `WP_Http::processHeaders( $headers, $url = '' )`
    pub fn process_headers(raw_headers: &str, url: &str) -> ProcessedHeaders {
        // Normalize CRLF -> LF and unfold LWS continuation lines.
        let normalized = raw_headers.replace("\r\n", "\n");
        let mut unfolded = String::with_capacity(normalized.len());
        let bytes = normalized.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'\n'
                && i + 1 < bytes.len()
                && (bytes[i + 1] == b' ' || bytes[i + 1] == b'\t')
            {
                unfolded.push(' ');
                i += 2;
            } else {
                unfolded.push(bytes[i] as char);
                i += 1;
            }
        }
        let mut lines: Vec<&str> = unfolded.split('\n').collect();

        // If redirected, start from the last status line (non-empty line without ':').
        for idx in (0..lines.len()).rev() {
            if !lines[idx].is_empty() && !lines[idx].contains(':') {
                lines = lines.split_off(idx);
                break;
            }
        }

        let mut code = 0i64;
        let mut message = String::new();
        let mut headers: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut cookies: Vec<WpHttpCookie> = Vec::new();

        for line in lines {
            if line.is_empty() {
                continue;
            }
            if !line.contains(':') {
                let mut parts = line.splitn(3, ' ');
                let _proto = parts.next();
                if let Some(c) = parts.next() {
                    code = c.parse::<i64>().unwrap_or(0);
                }
                if let Some(m) = parts.next() {
                    message = m.to_string();
                }
                continue;
            }
            if let Some((k, v)) = line.split_once(':') {
                let key = k.to_ascii_lowercase();
                let val = v.trim().to_string();
                if key == "set-cookie"
                    && let Some(cookie) = WpHttpCookie::parse_set_cookie(&val, url)
                {
                    cookies.push(cookie);
                }
                headers.entry(key).or_default().push(val);
            }
        }

        ProcessedHeaders {
            code,
            message,
            headers,
            cookies,
        }
    }

    /// `WP_Http::chunkTransferDecode( $body )`
    pub fn chunk_transfer_decode(body: &str) -> String {
        let trimmed = body.trim();
        let has_leading_hex = |s: &str| -> Option<(usize, usize)> {
            let crlf = s.find("\r\n")?;
            let line = &s[..crlf];
            let hex_len = line.bytes().take_while(|b| b.is_ascii_hexdigit()).count();
            if hex_len == 0 {
                return None;
            }
            let len = usize::from_str_radix(&line[..hex_len], 16).ok()?;
            Some((len, crlf + 2))
        };

        if has_leading_hex(trimmed).is_none() {
            return body.to_string();
        }

        let mut remaining = body;
        let mut parsed = String::new();
        loop {
            let Some((len, header_len)) = has_leading_hex(remaining) else {
                return body.to_string();
            };
            if len == 0 {
                return body.to_string();
            }
            let after_hdr = &remaining[header_len..];
            let take = len.min(after_hdr.len());
            parsed.push_str(&after_hdr[..take]);
            remaining = &after_hdr[take..];
            // End of the document.
            if remaining.trim() == "0" {
                return parsed;
            }
        }
    }

    /// `WP_Http::browser_redirect_compatibility( $location, $headers, $data, &$options, $original )`
    pub fn browser_redirect_compatibility(status_code: u16, method: &mut String) {
        if status_code == 302 {
            *method = "GET".to_string();
        }
    }

    /// `WP_Http::parse_url( $url )` (deprecated 4.4.0 -> `wp_parse_url()`)
    pub fn parse_url<C: HookContext>(ctx: &mut C, raw_url: &str) -> Option<PhpArray> {
        do_action(
            ctx,
            "deprecated_function_run",
            &[
                Value::String(b"WP_Http::parse_url".to_vec()),
                Value::String(b"wp_parse_url()".to_vec()),
                Value::String(b"4.4.0".to_vec()),
            ],
        );
        let parsed = Url::parse(raw_url).ok()?;
        let mut out = PhpArray::new();
        out.insert(
            Key::from_bytes(b"scheme".to_vec()),
            Value::String(parsed.scheme().as_bytes().to_vec()),
        );
        if let Some(host) = parsed.host_str() {
            out.insert(
                Key::from_bytes(b"host".to_vec()),
                Value::String(host.as_bytes().to_vec()),
            );
        }
        if let Some(port) = parsed.port() {
            out.insert(
                Key::from_bytes(b"port".to_vec()),
                Value::Int(i64::from(port)),
            );
        }
        if !parsed.path().is_empty() {
            out.insert(
                Key::from_bytes(b"path".to_vec()),
                Value::String(parsed.path().as_bytes().to_vec()),
            );
        }
        if let Some(q) = parsed.query() {
            out.insert(
                Key::from_bytes(b"query".to_vec()),
                Value::String(q.as_bytes().to_vec()),
            );
        }
        if let Some(f) = parsed.fragment() {
            out.insert(
                Key::from_bytes(b"fragment".to_vec()),
                Value::String(f.as_bytes().to_vec()),
            );
        }
        Some(out)
    }

    /// `WP_Http::_dispatch_request( $url, $args )` (deprecated 5.1.0)
    pub fn dispatch_request<C: HttpContext>(
        ctx: &mut C,
        url: &str,
        args: RequestArgs,
    ) -> Result<HttpResponse, HttpError> {
        let use_curl = apply_filters(ctx, "use_curl_transport", Value::Bool(true), &[]).to_bool();
        let use_streams =
            apply_filters(ctx, "use_streams_transport", Value::Bool(true), &[]).to_bool();
        if !use_curl && !use_streams {
            return Err(HttpError::new(
                "http_failure",
                "There are no HTTP transports available which can complete the requested request.",
            ));
        }
        wp_remote_request(ctx, url, args)
    }
}
