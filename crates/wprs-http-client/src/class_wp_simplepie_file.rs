//! Port of `wp-includes/class-wp-simplepie-file.php` (`WP_SimplePie_File`).

use std::collections::BTreeMap;

use crate::{HeaderValue, HttpContext, RequestArgs, wp_safe_remote_request};

/// WordPress `WP_SimplePie_File`.
#[derive(Debug, Clone)]
pub struct WpSimplePieFile {
    pub url: String,
    pub timeout: u64,
    pub redirects: usize,
    pub headers: BTreeMap<String, String>,
    pub useragent: Option<String>,
    pub body: String,
    pub status_code: u16,
    pub error: Option<String>,
    pub success: bool,
}

impl WpSimplePieFile {
    /// `WP_SimplePie_File::__construct( $url, $timeout = 10, $redirects = 5, $headers = null, $useragent = null, $force_fsockopen = false )`.
    pub fn new<C: HttpContext>(
        ctx: &mut C,
        url: &str,
        timeout: u64,
        redirects: usize,
        headers: Option<BTreeMap<String, String>>,
        useragent: Option<String>,
    ) -> Self {
        let lower = url.to_ascii_lowercase();
        if !lower.starts_with("http://") && !lower.starts_with("https://") {
            return Self {
                url: url.to_string(),
                timeout,
                redirects,
                headers: BTreeMap::new(),
                useragent,
                body: String::new(),
                status_code: 0,
                error: Some(String::new()),
                success: false,
            };
        }

        let mut args = RequestArgs {
            timeout: Some(timeout as f64),
            redirection: Some(redirects as i32),
            ..RequestArgs::default()
        };
        if let Some(hdrs) = headers {
            args.headers = hdrs.into_iter().collect();
        }
        if let Some(ref ua) = useragent {
            args.user_agent = Some(ua.clone());
        }

        match wp_safe_remote_request(ctx, url, args) {
            Err(err) => Self {
                url: url.to_string(),
                timeout,
                redirects,
                headers: BTreeMap::new(),
                useragent,
                body: String::new(),
                status_code: 0,
                error: Some(format!("WP HTTP Error: {}", err.message)),
                success: false,
            },
            Ok(resp) => {
                let mut collapsed = BTreeMap::new();
                for (name, val) in resp.headers.iter() {
                    let lname = name.to_ascii_lowercase();
                    let collapsed_val = match val {
                        HeaderValue::Single(s) => s.clone(),
                        HeaderValue::Multiple(v) => {
                            if lname == "content-type" {
                                v.last().cloned().unwrap_or_default()
                            } else {
                                v.join(", ")
                            }
                        }
                    };
                    collapsed.insert(lname, collapsed_val);
                }
                Self {
                    url: url.to_string(),
                    timeout,
                    redirects,
                    headers: collapsed,
                    useragent,
                    body: String::from_utf8_lossy(&resp.body).into_owned(),
                    status_code: resp.response.code,
                    error: None,
                    success: true,
                }
            }
        }
    }
}
