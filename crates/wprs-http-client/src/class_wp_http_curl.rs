//! Port of `WP_Http_Curl` (`wp-includes/class-wp-http-curl.php`).

use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

use crate::{HttpContext, HttpError, HttpResponse, RequestArgs, wp_remote_request};

/// Rust port of `WP_Http_Curl`.
#[derive(Debug, Clone, Default)]
pub struct WpHttpCurl {
    pub headers: String,
    pub body: Vec<u8>,
    pub max_body_length: Option<usize>,
    pub bytes_written_total: usize,
}

impl WpHttpCurl {
    pub fn new() -> Self {
        Self::default()
    }

    /// `WP_Http_Curl::stream_headers( $handle, $headers )`
    pub fn stream_headers(&mut self, headers: &str) -> usize {
        self.headers.push_str(headers);
        headers.len()
    }

    /// `WP_Http_Curl::stream_body( $handle, $data )`
    pub fn stream_body(&mut self, data: &[u8]) -> usize {
        let mut data_length = data.len();
        if let Some(max_len) = self.max_body_length
            && max_len > 0
            && self.bytes_written_total + data_length > max_len
        {
            data_length = max_len.saturating_sub(self.bytes_written_total);
        }
        let slice = &data[..data_length];
        self.body.extend_from_slice(slice);
        self.bytes_written_total += data_length;
        data_length
    }

    /// `WP_Http_Curl::test( $args = array() )`
    pub fn test<C: HookContext>(ctx: &mut C, args: &PhpArray) -> bool {
        apply_filters(
            ctx,
            "use_curl_transport",
            Value::Bool(true),
            &[Value::Array(args.clone())],
        )
        .to_bool()
    }

    /// `WP_Http_Curl::request( $url, $args = array() )`
    pub fn request<C: HttpContext>(
        &mut self,
        ctx: &mut C,
        url: &str,
        args: RequestArgs,
    ) -> Result<HttpResponse, HttpError> {
        self.headers.clear();
        self.body.clear();
        self.bytes_written_total = 0;
        self.max_body_length = args.limit_response_size;

        let _ssl_verify = apply_filters(
            ctx,
            "https_ssl_verify",
            Value::Bool(args.sslverify),
            &[Value::String(url.as_bytes().to_vec())],
        )
        .to_bool();

        let mut args_php = PhpArray::new();
        args_php.insert(
            Key::from_bytes(b"method".to_vec()),
            Value::String(args.method.as_bytes().to_vec()),
        );
        do_action(
            ctx,
            "http_api_curl",
            &[
                Value::Null,
                Value::Array(args_php),
                Value::String(url.as_bytes().to_vec()),
            ],
        );

        wp_remote_request(ctx, url, args)
    }
}
