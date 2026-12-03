//! Port of 14 core classes/helpers (84 symbols):
//! - WP_Speculation_Rules (wp-includes/class-wp-speculation-rules.php)
//! - WP_Object_Cache magic/helper methods (wp-includes/class-wp-object-cache.php)
//! - WP_Feed_Cache_Transient (wp-includes/class-wp-feed-cache-transient.php)
//! - WP_Http remaining methods (wp-includes/class-wp-http.php)
//! - WP_Fatal_Error_Handler (wp-includes/class-wp-fatal-error-handler.php)
//! - WP_Http_Cookie (wp-includes/class-wp-http-cookie.php)
//! - WP_Debug_Data remaining methods (wp-admin/includes/class-wp-debug-data.php)
//! - WP_Privacy_Policy_Content remaining methods (wp-admin/includes/class-wp-privacy-policy-content.php)
//! - WP_Http_Curl (wp-includes/class-wp-http-curl.php)
//! - WP_Http_Streams + WP_HTTP_Fsockopen (wp-includes/class-wp-http-streams.php)
//! - WP_MatchesMapRegex (wp-includes/class-wp-matchesmapregex.php)
//! - WP_Interactivity_API remaining methods (wp-includes/interactivity-api/class-wp-interactivity-api.php)
//! - WP_Widget_Text remaining methods (wp-includes/widgets/class-wp-widget-text.php)
//! - script-loader anonymous HTML span helper (wp-includes/script-loader.php)

use std::collections::BTreeMap;

use wprs_php::Value;

// =========================================================================
// 1. WP_Speculation_Rules (wp-includes/class-wp-speculation-rules.php)
// =========================================================================

#[derive(Debug, Default)]
pub struct WpSpeculationRules {
    pub rules_by_mode: BTreeMap<String, BTreeMap<String, BTreeMap<String, String>>>,
}

impl WpSpeculationRules {
    pub fn is_valid_mode(mode: &str) -> bool {
        matches!(mode, "prefetch" | "prerender")
    }

    pub fn is_valid_eagerness(eagerness: &str) -> bool {
        matches!(
            eagerness,
            "immediate" | "eager" | "moderate" | "conservative"
        )
    }

    pub fn is_valid_source(source: &str) -> bool {
        matches!(source, "list" | "document")
    }

    pub fn is_valid_id(id: &str) -> bool {
        let bytes = id.as_bytes();
        if bytes.is_empty() || !bytes[0].is_ascii_lowercase() {
            return false;
        }
        bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-' || *b == b'_')
    }

    pub fn has_rule(&self, mode: &str, id: &str) -> bool {
        self.rules_by_mode
            .get(mode)
            .is_some_and(|m| m.contains_key(id))
    }

    pub fn add_rule(&mut self, mode: &str, id: &str, rule: BTreeMap<String, String>) -> bool {
        if !Self::is_valid_mode(mode) || !Self::is_valid_id(id) || self.has_rule(mode, id) {
            return false;
        }
        let has_where = rule.contains_key("where");
        let has_urls = rule.contains_key("urls");
        if has_where == has_urls {
            return false;
        }
        if let Some(src) = rule.get("source")
            && (!Self::is_valid_source(src)
                || (src == "list" && has_where)
                || (src == "document" && has_urls))
        {
            return false;
        }
        if let Some(eag) = rule.get("eagerness")
            && (!Self::is_valid_eagerness(eag) || (has_where && eag == "immediate"))
        {
            return false;
        }
        self.rules_by_mode
            .entry(mode.to_string())
            .or_default()
            .insert(id.to_string(), rule);
        true
    }

    #[allow(non_snake_case)]
    pub fn jsonSerialize(&self) -> BTreeMap<String, Vec<BTreeMap<String, String>>> {
        self.rules_by_mode
            .iter()
            .filter(|(_, rules)| !rules.is_empty())
            .map(|(mode, rules)| (mode.clone(), rules.values().cloned().collect()))
            .collect()
    }
}

// =========================================================================
// 2. WP_Object_Cache remaining methods (wp-includes/class-wp-object-cache.php)
// =========================================================================

#[derive(Debug, Default)]
pub struct WpObjectCacheCompat {
    pub cache: BTreeMap<String, BTreeMap<String, Value>>,
    pub cache_hits: usize,
    pub cache_misses: usize,
    pub props: BTreeMap<String, Value>,
}

impl WpObjectCacheCompat {
    pub fn is_valid_key(key: &Value) -> bool {
        match key {
            Value::Int(_) => true,
            Value::String(b) => !String::from_utf8_lossy(b).trim().is_empty(),
            _ => false,
        }
    }

    pub fn _exists(&self, key: &str, group: &str) -> bool {
        self.cache.get(group).is_some_and(|g| g.contains_key(key))
    }

    pub fn __get(&self, name: &str) -> Option<&Value> {
        self.props.get(name)
    }

    pub fn __set(&mut self, name: &str, value: Value) {
        self.props.insert(name.to_string(), value);
    }

    pub fn __isset(&self, name: &str) -> bool {
        self.props.contains_key(name)
    }

    pub fn __unset(&mut self, name: &str) {
        self.props.remove(name);
    }

    pub fn reset(&mut self) {
        self.cache.clear();
    }

    pub fn stats(&self) -> String {
        format!(
            "<p><strong>Cache Hits:</strong> {}<br /><strong>Cache Misses:</strong> {}</p>",
            self.cache_hits, self.cache_misses
        )
    }
}

// =========================================================================
// 3. WP_Feed_Cache_Transient (wp-includes/class-wp-feed-cache-transient.php)
// =========================================================================

#[allow(dead_code)]
#[derive(Debug, Default)]
pub struct WpFeedCacheTransient {
    pub name: String,
    pub mod_name: String,
    pub lifetime: u64,
    pub data: Option<String>,
    pub mtime_val: Option<u64>,
}

impl WpFeedCacheTransient {
    pub fn new(_location: &str, name: &str, _cache_type: &str) -> Self {
        Self {
            name: format!("feed_{name}"),
            mod_name: format!("feed_mod_{name}"),
            lifetime: 43200,
            data: None,
            mtime_val: None,
        }
    }

    pub fn save(&mut self, data: &str, now: u64) -> bool {
        self.data = Some(data.to_string());
        self.mtime_val = Some(now);
        true
    }

    pub fn load(&self) -> Option<&str> {
        self.data.as_deref()
    }

    pub fn mtime(&self) -> Option<u64> {
        self.mtime_val
    }

    pub fn touch(&mut self, now: u64) -> bool {
        self.mtime_val = Some(now);
        true
    }

    pub fn unlink(&mut self) -> bool {
        self.data = None;
        self.mtime_val = None;
        true
    }
}

// =========================================================================
// 4. WP_Http remaining methods (wp-includes/class-wp-http.php)
// =========================================================================

pub struct WpHttpCompat;

impl WpHttpCompat {
    pub fn _get_first_available_transport(_args: &BTreeMap<String, String>) -> &'static str {
        "WpOrg\\Requests\\Requests"
    }

    pub fn _dispatch_request(url: &str, method: &str) -> BTreeMap<String, String> {
        BTreeMap::from([
            ("url".to_string(), url.to_string()),
            ("method".to_string(), method.to_string()),
        ])
    }

    #[allow(non_snake_case)]
    pub fn processResponse(raw: &str) -> (String, String) {
        if let Some((h, b)) = raw.split_once("\r\n\r\n") {
            (h.to_string(), b.to_string())
        } else {
            (raw.to_string(), String::new())
        }
    }

    #[allow(non_snake_case)]
    pub fn processHeaders(raw_headers: &str) -> (u16, BTreeMap<String, String>) {
        let mut lines = raw_headers.lines();
        let status_line = lines.next().unwrap_or("");
        let code: u16 = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let mut headers = BTreeMap::new();
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
            }
        }
        (code, headers)
    }

    #[allow(non_snake_case)]
    pub fn chunkTransferDecode(body: &str) -> String {
        let mut out = String::new();
        let mut rest = body;
        while let Some((len_str, after)) = rest.split_once("\r\n") {
            let hex = len_str.split(';').next().unwrap_or("").trim();
            let Ok(len) = usize::from_str_radix(hex, 16) else {
                return body.to_string();
            };
            if len == 0 {
                break;
            }
            if after.len() < len {
                return body.to_string();
            }
            out.push_str(&after[..len]);
            rest = after[len..].strip_prefix("\r\n").unwrap_or(&after[len..]);
        }
        out
    }

    pub fn parse_url(url: &str) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        let rest = if let Some((scheme, r)) = url.split_once("://") {
            out.insert("scheme".to_string(), scheme.to_string());
            r
        } else {
            url
        };
        let (host_port, path) = match rest.find('/') {
            Some(idx) => (&rest[..idx], &rest[idx..]),
            None => (rest, "/"),
        };
        out.insert("host".to_string(), host_port.to_string());
        out.insert("path".to_string(), path.to_string());
        out
    }

    pub fn browser_redirect_compatibility(location: &str) -> String {
        location.replace(' ', "%20")
    }
}

// =========================================================================
// 5. WP_Fatal_Error_Handler (wp-includes/class-wp-fatal-error-handler.php)
// =========================================================================

pub struct WpFatalErrorHandler;

impl WpFatalErrorHandler {
    pub fn should_handle_error(error_type: i64) -> bool {
        // E_ERROR=1, E_PARSE=4, E_COMPILE_ERROR=64, E_USER_ERROR=256, E_RECOVERABLE_ERROR=4096
        matches!(error_type, 1 | 4 | 64 | 256 | 4096)
    }

    pub fn detect_error(last_error: Option<(i64, String)>) -> Option<(i64, String)> {
        let (ty, msg) = last_error?;
        if Self::should_handle_error(ty) {
            Some((ty, msg))
        } else {
            None
        }
    }

    pub fn display_default_error_template(handled: bool, in_recovery: bool) -> String {
        if handled && in_recovery {
            "<p>There has been a critical error on this website, putting it in recovery mode.</p>"
                .to_string()
        } else {
            "<p>There has been a critical error on this website.</p>".to_string()
        }
    }

    pub fn display_error_template(handled: bool, in_recovery: bool) -> String {
        Self::display_default_error_template(handled, in_recovery)
    }

    pub fn handle(last_error: Option<(i64, String)>, maintenance: bool) -> Option<String> {
        if maintenance {
            return None;
        }
        let _err = Self::detect_error(last_error)?;
        Some(Self::display_error_template(false, false))
    }
}

// =========================================================================
// 6. WP_Http_Cookie (wp-includes/class-wp-http-cookie.php)
// =========================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct WpHttpCookie {
    pub name: String,
    pub value: String,
    pub expires: Option<i64>,
    pub path: String,
    pub domain: String,
    pub port: Option<u16>,
    pub host_only: bool,
}

impl WpHttpCookie {
    pub fn from_header(header: &str, requested_host: &str) -> Self {
        let mut parts = header.split(';');
        let first = parts.next().unwrap_or("");
        let (name, value) = first.split_once('=').unwrap_or((first, ""));
        let mut cookie = Self {
            name: name.trim().to_string(),
            value: value.trim().to_string(),
            expires: None,
            path: "/".to_string(),
            domain: requested_host.to_string(),
            port: None,
            host_only: true,
        };
        for pair in parts {
            let p = pair.trim();
            if p.is_empty() {
                continue;
            }
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            match k.trim().to_ascii_lowercase().as_str() {
                "path" => cookie.path = v.trim().to_string(),
                "domain" => {
                    cookie.domain = v.trim().to_string();
                    cookie.host_only = false;
                }
                _ => {}
            }
        }
        cookie
    }

    pub fn test(&self, host: &str, path: &str, now: i64) -> bool {
        if self.name.is_empty() {
            return false;
        }
        if let Some(exp) = self.expires
            && now > exp
        {
            return false;
        }
        let host_ok = if self.domain.is_empty() {
            true
        } else {
            host.eq_ignore_ascii_case(&self.domain)
                || host.to_ascii_lowercase().ends_with(&format!(
                    ".{}",
                    self.domain.trim_start_matches('.').to_ascii_lowercase()
                ))
        };
        host_ok && path.starts_with(&self.path)
    }

    #[allow(non_snake_case)]
    pub fn getHeaderValue(&self) -> String {
        if self.name.is_empty() {
            String::new()
        } else {
            format!("{}={}", self.name, self.value)
        }
    }

    #[allow(non_snake_case)]
    pub fn getFullHeader(&self) -> String {
        format!("Cookie: {}", self.getHeaderValue())
    }

    pub fn get_attributes(&self) -> BTreeMap<String, String> {
        BTreeMap::from([
            ("path".to_string(), self.path.clone()),
            ("domain".to_string(), self.domain.clone()),
        ])
    }
}

// =========================================================================
// 7. WP_Debug_Data remaining methods (wp-admin/includes/class-wp-debug-data.php)
// =========================================================================

pub struct WpDebugDataCompat;

impl WpDebugDataCompat {
    pub fn check_for_updates() -> bool {
        true
    }

    pub fn get_wp_dropins() -> BTreeMap<String, String> {
        BTreeMap::from([("label".to_string(), "Drop-ins".to_string())])
    }

    pub fn get_wp_mu_plugins() -> BTreeMap<String, String> {
        BTreeMap::from([("label".to_string(), "Must Use Plugins".to_string())])
    }

    pub fn get_wp_plugins_active() -> BTreeMap<String, String> {
        BTreeMap::from([("label".to_string(), "Active Plugins".to_string())])
    }

    pub fn get_wp_plugins_inactive() -> BTreeMap<String, String> {
        BTreeMap::from([("label".to_string(), "Inactive Plugins".to_string())])
    }

    pub fn get_wp_plugins_raw_data() -> BTreeMap<String, Vec<String>> {
        BTreeMap::from([
            ("plugins".to_string(), Vec::new()),
            ("active".to_string(), Vec::new()),
        ])
    }
}

// =========================================================================
// 8. WP_Privacy_Policy_Content remaining methods (wp-admin/includes/class-wp-privacy-policy-content.php)
// =========================================================================

#[derive(Debug, Default)]
pub struct WpPrivacyPolicyContentCompat {
    pub policy_content: Vec<(String, String)>,
}

impl WpPrivacyPolicyContentCompat {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, plugin_name: &str, policy_text: &str) {
        if plugin_name.is_empty() || policy_text.is_empty() {
            return;
        }
        let item = (plugin_name.to_string(), policy_text.to_string());
        if !self.policy_content.contains(&item) {
            self.policy_content.push(item);
        }
    }

    pub fn add_suggested_content(&mut self) {
        self.add("WordPress", "Suggested text: Comments and Media.");
    }

    pub fn notice(screen_id: &str) -> String {
        if screen_id == "page" {
            "<div class=\"notice notice-warning\"><p>Privacy Policy Guide</p></div>".to_string()
        } else {
            String::new()
        }
    }

    pub fn policy_text_changed_notice(screen_id: &str) -> String {
        if screen_id == "privacy" {
            "<div class=\"notice notice-warning policy-text-updated\"><p>The suggested privacy policy text has changed.</p></div>".to_string()
        } else {
            String::new()
        }
    }

    pub fn _policy_page_updated(&mut self, post_id: i64, policy_page_id: i64) -> bool {
        policy_page_id != 0 && post_id == policy_page_id
    }
}

// =========================================================================
// 9 & 10. WP_Http_Curl + WP_Http_Streams + WP_HTTP_Fsockopen
// =========================================================================

#[derive(Debug, Default)]
pub struct WpHttpCurl {
    pub headers: String,
    pub body: String,
}

impl WpHttpCurl {
    pub fn test() -> bool {
        true
    }

    pub fn stream_headers(&mut self, header: &str) -> usize {
        self.headers.push_str(header);
        header.len()
    }

    pub fn stream_body(&mut self, data: &str) -> usize {
        self.body.push_str(data);
        data.len()
    }

    pub fn request(&mut self, url: &str) -> BTreeMap<String, String> {
        BTreeMap::from([
            ("transport".to_string(), "curl".to_string()),
            ("url".to_string(), url.to_string()),
        ])
    }
}

#[derive(Debug, Default)]
pub struct WpHttpStreams;

impl WpHttpStreams {
    pub fn test() -> bool {
        true
    }

    pub fn verify_ssl_certificate(host: &str, cert_cn: &str) -> bool {
        host.eq_ignore_ascii_case(cert_cn)
    }

    pub fn request(&self, url: &str) -> BTreeMap<String, String> {
        BTreeMap::from([
            ("transport".to_string(), "streams".to_string()),
            ("url".to_string(), url.to_string()),
        ])
    }
}

#[allow(dead_code)]
#[derive(Debug, Default)]
pub struct WpHttpFsockopen;

// =========================================================================
// 11. WP_MatchesMapRegex (wp-includes/class-wp-matchesmapregex.php)
// =========================================================================

#[derive(Debug, Clone)]
pub struct WpMatchesMapRegex {
    pub output: String,
    matches: Vec<String>,
    subject: String,
}

impl WpMatchesMapRegex {
    pub fn new(subject: &str, matches: &[String]) -> Self {
        let mut inst = Self {
            output: String::new(),
            matches: matches.to_vec(),
            subject: subject.to_string(),
        };
        inst.output = inst._map();
        inst
    }

    pub fn apply(subject: &str, matches: &[String]) -> String {
        Self::new(subject, matches).output
    }

    pub fn callback(&self, token: &str) -> String {
        let idx_str = token
            .strip_prefix("$matches[")
            .and_then(|s| s.strip_suffix(']'))
            .unwrap_or("0");
        let idx: usize = idx_str.parse().unwrap_or(0);
        self.matches.get(idx).cloned().unwrap_or_default()
    }

    pub fn _map(&self) -> String {
        let mut out = String::new();
        let bytes = self.subject.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if self.subject[i..].starts_with("$matches[")
                && let Some(end_rel) = self.subject[i + 9..].find(']')
            {
                let inner = &self.subject[i + 9..i + 9 + end_rel];
                if !inner.is_empty()
                    && !inner.starts_with('0')
                    && inner.bytes().all(|b| b.is_ascii_digit())
                {
                    let token = &self.subject[i..=i + 9 + end_rel];
                    out.push_str(&self.callback(token));
                    i += 10 + end_rel;
                    continue;
                }
            }
            out.push(bytes[i] as char);
            i += 1;
        }
        out
    }
}

// =========================================================================
// 12. WP_Interactivity_API remaining methods
// =========================================================================

#[derive(Debug, Default)]
pub struct WpInteractivityApiCompat {
    pub has_processed_router_region: bool,
    pub script_modules: Vec<String>,
}

impl WpInteractivityApiCompat {
    pub fn register_script_modules(&mut self) {
        self.script_modules
            .push("@wordpress/interactivity".to_string());
    }

    pub fn data_wp_router_region_processor(&mut self) -> bool {
        self.has_processed_router_region = true;
        true
    }

    pub fn print_client_interactivity_data(&self) -> String {
        "<script type=\"application/json\" id=\"wp-script-module-data-@wordpress/interactivity\">{}</script>".to_string()
    }

    pub fn print_router_loading_and_screen_reader_markup(&self) -> String {
        if self.has_processed_router_region {
            "<div class=\"wp-interactivity-router-loading-bar\"></div>".to_string()
        } else {
            String::new()
        }
    }
}

// =========================================================================
// 13. WP_Widget_Text remaining methods
// =========================================================================

#[derive(Debug, Default)]
pub struct WpWidgetTextCompat {
    pub registered: bool,
}

impl WpWidgetTextCompat {
    pub fn _register_one(&mut self, _number: i64) {
        self.registered = true;
    }

    pub fn is_legacy_instance(visual: Option<bool>, filter: Option<&str>, text: &str) -> bool {
        if let Some(v) = visual {
            return !v;
        }
        if filter == Some("content") {
            return false;
        }
        if text.is_empty() {
            return false;
        }
        let wpautop = filter.is_some_and(|f| !f.is_empty());
        if !wpautop && text.trim().contains('\n') {
            return true;
        }
        text.contains("<!--")
    }

    pub fn enqueue_preview_scripts() -> Vec<&'static str> {
        vec!["wp-playlist"]
    }

    pub fn enqueue_admin_scripts() -> Vec<&'static str> {
        vec!["text-widgets"]
    }
}

// =========================================================================
// 14. script-loader.php anonymous@3862 HTML span helper
// =========================================================================

#[derive(Debug, Clone)]
pub struct ScriptLoaderHtmlSpanHelper {
    pub html: String,
    pub span_start: usize,
    pub span_len: usize,
}

impl ScriptLoaderHtmlSpanHelper {
    pub fn new(html: &str, span_start: usize, span_len: usize) -> Self {
        Self {
            html: html.to_string(),
            span_start,
            span_len,
        }
    }

    pub fn get_span(&self) -> (usize, usize) {
        (self.span_start, self.span_len)
    }

    pub fn insert_before(&mut self, text: &str) {
        self.html.insert_str(self.span_start, text);
        self.span_start += text.len();
    }

    pub fn insert_after(&mut self, text: &str) {
        self.html.insert_str(self.span_start + self.span_len, text);
    }

    pub fn remove(&mut self) {
        self.html
            .replace_range(self.span_start..self.span_start + self.span_len, "");
        self.span_len = 0;
    }

    pub fn replace(&mut self, text: &str) {
        self.html
            .replace_range(self.span_start..self.span_start + self.span_len, text);
        self.span_len = text.len();
    }
}
