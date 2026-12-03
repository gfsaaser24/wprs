//! HTTP client contract from `wp-includes/SimplePie/src/HTTP/Client.php`.

use super::super::sniffer;
use super::client_exception::ClientException;
use crate::requests::Thrown;
use crate::{HttpContext, HttpResponse, RequestArgs, make_absolute_url, wp_safe_remote_get};

pub const METHOD_GET: &str = "GET";

/// The request and response boundary used by SimplePie feed fetching.
pub trait Client {
    fn request(
        &mut self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
    ) -> Result<FeedResponse, Thrown>;
}

pub struct FeedResponse {
    pub http: HttpResponse,
    pub permanent_uri: String,
    pub requested_uri: String,
}

impl sniffer::Response for FeedResponse {
    fn has_header(&self, name: &str) -> bool {
        self.http.headers.get(name).is_some()
    }

    fn get_header_line(&self, name: &str) -> Vec<u8> {
        self.http
            .headers
            .get(name)
            .map(|value| value.as_vec().join(", ").into_bytes())
            .unwrap_or_default()
    }

    fn get_body_content(&self) -> Vec<u8> {
        self.http.body.clone()
    }
}

/// WordPress's feed transport validates each hop using the safe HTTP API.
pub struct WordPressClient<'a, C> {
    ctx: &'a mut C,
    timeout: f64,
}

impl<'a, C: HttpContext> WordPressClient<'a, C> {
    pub fn new(ctx: &'a mut C, timeout: f64) -> Self {
        Self { ctx, timeout }
    }
}

impl<C: HttpContext> Client for WordPressClient<'_, C> {
    fn request(
        &mut self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
    ) -> Result<FeedResponse, Thrown> {
        if method != METHOD_GET {
            return Err(Thrown {
                class: "InvalidArgumentException",
                message: "SimplePie HTTP client only supports GET".into(),
            });
        }
        let mut requested_uri = url.to_owned();
        let mut permanent_uri = requested_uri.clone();
        let mut saw_permanent_redirect = false;
        for redirects in 0..=5 {
            let response = wp_safe_remote_get(
                self.ctx,
                &requested_uri,
                RequestArgs {
                    timeout: Some(self.timeout),
                    redirection: Some(0),
                    headers: headers.to_vec(),
                    ..RequestArgs::default()
                },
            )
            .map_err(|error| ClientException::new(error.message))?;
            if matches!(response.response.code, 300 | 301 | 302 | 303 | 307 | 308)
                && let Some(location) = response.headers.get("location")
            {
                if redirects == 5 {
                    return Err(ClientException::new("Too many redirects.").into());
                }
                requested_uri = make_absolute_url(location.as_str(), &requested_uri);
                if response.response.code == 301 && !saw_permanent_redirect {
                    permanent_uri = requested_uri.clone();
                    saw_permanent_redirect = true;
                }
                continue;
            }
            return Ok(FeedResponse {
                http: response,
                permanent_uri,
                requested_uri,
            });
        }
        unreachable!("redirects are bounded")
    }
}
