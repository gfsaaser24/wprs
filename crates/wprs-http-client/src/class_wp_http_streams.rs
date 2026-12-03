//! Port of `WP_Http_Streams` and `WP_HTTP_Fsockopen` (`wp-includes/class-wp-http-streams.php`).

use wprs_hooks::{HookContext, apply_filters};
use wprs_php::{PhpArray, Value};

use crate::{HttpContext, HttpError, HttpResponse, RequestArgs, is_ip_address, wp_remote_request};

/// Parsed X.509 certificate metadata for `WP_Http_Streams::verify_ssl_certificate`.
#[derive(Debug, Clone, Default)]
pub struct ParsedCertificate {
    pub subject_alt_name: Option<String>,
    pub common_name: Option<String>,
}

/// Rust port of `WP_Http_Streams`.
#[derive(Debug, Clone, Default)]
pub struct WpHttpStreams;

impl WpHttpStreams {
    pub fn new() -> Self {
        Self
    }

    /// `WP_Http_Streams::test( $args = array() )`
    pub fn test<C: HookContext>(ctx: &mut C, args: &PhpArray) -> bool {
        apply_filters(
            ctx,
            "use_streams_transport",
            Value::Bool(true),
            &[Value::Array(args.clone())],
        )
        .to_bool()
    }

    /// `WP_Http_Streams::verify_ssl_certificate( $stream, $host )`
    ///
    /// Matches WordPress's SAN (`DNS:` / `IP:`) and CN fallback + single-label
    /// wildcard matching (`*.example.com` matches `a.example.com` but not
    /// `a.b.example.com` or bare `example.com`, and IPs never match wildcards).
    pub fn verify_ssl_certificate(cert: Option<&ParsedCertificate>, host: &str) -> bool {
        let Some(cert) = cert else {
            return false;
        };

        let host_type = if is_ip_address(host).is_some() {
            "ip"
        } else {
            "dns"
        };

        let mut certificate_hostnames: Vec<String> = Vec::new();
        if let Some(san) = cert.subject_alt_name.as_deref().filter(|s| !s.is_empty()) {
            for entry in san.split(',') {
                let entry = entry.trim();
                if let Some((match_type, match_host)) = entry.split_once(':')
                    && match_type.trim().eq_ignore_ascii_case(host_type)
                {
                    certificate_hostnames.push(match_host.trim().to_ascii_lowercase());
                }
            }
        } else if let Some(cn) = cert.common_name.as_deref().filter(|s| !s.is_empty()) {
            certificate_hostnames.push(cn.to_ascii_lowercase());
        }

        let host_lower = host.to_ascii_lowercase();
        if certificate_hostnames.contains(&host_lower) {
            return true;
        }

        if host_type == "ip" {
            return false;
        }

        // Domain must be at least 2 dots deep for wildcard support.
        if host.matches('.').count() < 2 {
            return false;
        }

        if let Some((_, rest)) = host.split_once('.') {
            let wildcard_host = format!("*.{}", rest.to_ascii_lowercase());
            return certificate_hostnames.contains(&wildcard_host);
        }

        false
    }

    /// `WP_Http_Streams::request( $url, $args = array() )`
    pub fn request<C: HttpContext>(
        &self,
        ctx: &mut C,
        url: &str,
        args: RequestArgs,
    ) -> Result<HttpResponse, HttpError> {
        let _ssl_verify = apply_filters(
            ctx,
            "https_ssl_verify",
            Value::Bool(args.sslverify),
            &[Value::String(url.as_bytes().to_vec())],
        )
        .to_bool();

        wp_remote_request(ctx, url, args)
    }
}

/// Deprecated compatibility subclass `WP_HTTP_Fsockopen extends WP_Http_Streams`.
pub type WpHttpFsockopen = WpHttpStreams;
