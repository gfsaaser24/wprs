//! Port of WP_Internal_Pointers, WP_Community_Events, WP_Importer (+ get_cli_args),
//! WP_AI_Client_Cache, WP_HTTP_Requests_Response, WP_Navigation_Fallback,
//! PasswordHash (phpass), and WP_Hook ArrayAccess/Iterator/build_preinitialized_hooks.

use std::collections::BTreeMap;

use wprs_php::functions::md5_hex;
use wprs_php::{Key, PhpArray, Value};

fn md5_raw(data: &[u8]) -> [u8; 16] {
    let hex = md5_hex(data);
    let mut out = [0u8; 16];
    let bytes = hex.as_bytes();
    for i in 0..16 {
        let hi = (bytes[i * 2] as char).to_digit(16).unwrap_or(0) as u8;
        let lo = (bytes[i * 2 + 1] as char).to_digit(16).unwrap_or(0) as u8;
        out[i] = (hi << 4) | lo;
    }
    out
}

// =========================================================================
// 1. WP_Internal_Pointers (wp-admin/includes/class-wp-internal-pointers.php)
// =========================================================================

pub struct WpInternalPointers;

impl WpInternalPointers {
    pub fn enqueue_scripts(_hook_suffix: &str) -> bool {
        // Core currently has no active pointers registered in $registered_pointers.
        false
    }

    pub fn print_js(pointer_id: &str, selector: &str, args: &BTreeMap<String, String>) -> String {
        if pointer_id.is_empty()
            || selector.is_empty()
            || args.is_empty()
            || args.get("content").is_none_or(String::is_empty)
        {
            return String::new();
        }
        let content = args.get("content").map(String::as_str).unwrap_or("");
        format!(
            "<script>(function($){{var options={{\"content\":\"{}\"}};$('{}').first().pointer(options).pointer('open');}})(jQuery);</script>",
            content.replace('"', "\\\""),
            selector
        )
    }

    pub fn pointer_wp330_toolbar() {}
    pub fn pointer_wp330_media_uploader() {}
    pub fn pointer_wp330_saving_widgets() {}
    pub fn pointer_wp340_customize_current_theme_link() {}
    pub fn pointer_wp340_choose_image_from_library() {}
    pub fn pointer_wp350_media() {}
    pub fn pointer_wp360_revisions() {}
    pub fn pointer_wp360_locks() {}
    pub fn pointer_wp390_widgets() {}
    pub fn pointer_wp410_dfw() {}
    pub fn pointer_wp496_privacy() {}
}

// =========================================================================
// 2. WP_Community_Events (wp-admin/includes/class-wp-community-events.php)
// =========================================================================

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct WpCommunityEvents {
    pub user_id: u64,
    pub user_location: Option<BTreeMap<String, String>>,
    pub cached_transients: BTreeMap<String, Vec<BTreeMap<String, String>>>,
}

impl WpCommunityEvents {
    pub fn new(user_id: i64, user_location: Option<BTreeMap<String, String>>) -> Self {
        Self {
            user_id: user_id.unsigned_abs(),
            user_location,
            cached_transients: BTreeMap::new(),
        }
    }

    pub fn get_unsafe_client_ip(server: &BTreeMap<String, String>) -> Option<String> {
        let headers = [
            "HTTP_CLIENT_IP",
            "HTTP_X_FORWARDED_FOR",
            "HTTP_X_FORWARDED",
            "HTTP_X_CLUSTER_CLIENT_IP",
            "HTTP_FORWARDED_FOR",
            "HTTP_FORWARDED",
            "REMOTE_ADDR",
        ];
        let mut client_ip = None;
        for h in headers {
            if let Some(val) = server.get(h) {
                let first = val.split(',').next().unwrap_or("").trim();
                if !first.is_empty() {
                    client_ip = Some(first.to_string());
                }
                break;
            }
        }
        let ip = client_ip?;
        // Anonymize IPv4 last octet (matches wp_privacy_anonymize_ip($ip, true)).
        let parts: Vec<&str> = ip.split('.').collect();
        if parts.len() == 4 && parts.iter().all(|p| p.parse::<u8>().is_ok()) {
            let anon = format!("{}.{}.{}.0", parts[0], parts[1], parts[2]);
            if anon == "0.0.0.0" {
                return None;
            }
            return Some(anon);
        }
        if ip == "::" || ip == "0.0.0.0" {
            return None;
        }
        Some(ip)
    }

    pub fn coordinates_match(a: &BTreeMap<String, String>, b: &BTreeMap<String, String>) -> bool {
        match (
            a.get("latitude"),
            a.get("longitude"),
            b.get("latitude"),
            b.get("longitude"),
        ) {
            (Some(la), Some(loa), Some(lb), Some(lob)) => la == lb && loa == lob,
            _ => false,
        }
    }

    pub fn get_events_transient_key(location: &BTreeMap<String, String>) -> Option<String> {
        if let Some(ip) = location.get("ip") {
            let hash = md5_hex(ip.as_bytes());
            return Some(format!("community-events-{hash}"));
        }
        if let (Some(lat), Some(lon)) = (location.get("latitude"), location.get("longitude")) {
            let combined = format!("{lat}{lon}");
            let hash = md5_hex(combined.as_bytes());
            return Some(format!("community-events-{hash}"));
        }
        None
    }

    pub fn get_request_args(
        &self,
        search: &str,
        timezone: &str,
        locale: &str,
        server: &BTreeMap<String, String>,
    ) -> BTreeMap<String, String> {
        let mut body = BTreeMap::new();
        body.insert("number".to_string(), "5".to_string());
        if let Some(ip) = Self::get_unsafe_client_ip(server) {
            body.insert("ip".to_string(), ip);
        }
        if search.is_empty()
            && let Some(loc) = &self.user_location
            && let (Some(lat), Some(lon)) = (loc.get("latitude"), loc.get("longitude"))
        {
            body.insert("latitude".to_string(), lat.clone());
            body.insert("longitude".to_string(), lon.clone());
        } else {
            body.insert("locale".to_string(), locale.to_string());
            if !timezone.is_empty() {
                body.insert("timezone".to_string(), timezone.to_string());
            }
            if !search.is_empty() {
                body.insert("location".to_string(), search.to_string());
            }
        }
        body
    }

    pub fn cache_events(
        &mut self,
        location: &BTreeMap<String, String>,
        events: Vec<BTreeMap<String, String>>,
    ) -> bool {
        if let Some(key) = Self::get_events_transient_key(location) {
            self.cached_transients.insert(key, events);
            true
        } else {
            false
        }
    }

    pub fn get_cached_events(&self, now: i64) -> Option<Vec<BTreeMap<String, String>>> {
        let loc = self.user_location.as_ref()?;
        let key = Self::get_events_transient_key(loc)?;
        let events = self.cached_transients.get(&key)?;
        Some(Self::trim_events(events, now))
    }

    pub fn get_events(
        &self,
        location_search: &str,
        now: i64,
    ) -> Option<Vec<BTreeMap<String, String>>> {
        if location_search.is_empty()
            && let Some(cached) = self.get_cached_events(now)
        {
            return Some(cached);
        }
        None
    }

    pub fn trim_events(
        events: &[BTreeMap<String, String>],
        now: i64,
    ) -> Vec<BTreeMap<String, String>> {
        let mut future: Vec<BTreeMap<String, String>> = Vec::new();
        for ev in events {
            let end_time: i64 = ev
                .get("end_unix_timestamp")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            if now < end_time {
                let mut cloned = ev.clone();
                if let Some(title) = cloned.get("title") {
                    let decoded = title
                        .replace("&amp;", "&")
                        .replace("&quot;", "\"")
                        .replace("&#039;", "'")
                        .replace("&lt;", "<")
                        .replace("&gt;", ">");
                    cloned.insert("title".to_string(), decoded);
                }
                future.push(cloned);
            }
        }

        let future_wordcamps: Vec<BTreeMap<String, String>> = future
            .iter()
            .filter(|e| e.get("type").map(String::as_str) == Some("wordcamp"))
            .cloned()
            .collect();

        let mut trimmed: Vec<BTreeMap<String, String>> = future.into_iter().take(3).collect();
        let has_wc = trimmed
            .iter()
            .any(|e| e.get("type").map(String::as_str) == Some("wordcamp"));
        if !future_wordcamps.is_empty() && !has_wc {
            trimmed.pop();
            trimmed.push(future_wordcamps[0].clone());
        }
        trimmed
    }

    pub fn format_event_data_time(
        mut events: Vec<BTreeMap<String, String>>,
    ) -> Vec<BTreeMap<String, String>> {
        for ev in &mut events {
            let date = ev.get("date").cloned().unwrap_or_default();
            ev.insert("formatted_date".to_string(), date);
            ev.insert("formatted_time".to_string(), String::new());
        }
        events
    }

    pub fn maybe_log_events_response(_message: &str, _details: &BTreeMap<String, String>) {}
}

// =========================================================================
// 3. WP_Importer + get_cli_args (wp-admin/includes/class-wp-importer.php)
// =========================================================================

#[derive(Debug, Default)]
pub struct WpImporter {
    pub queries: Vec<String>,
    pub actions_count: usize,
    pub blog_id: i64,
    pub user_id: i64,
}

impl WpImporter {
    pub fn get_imported_posts(
        &self,
        importer_name: &str,
        blog_id: &str,
        postmeta: &[(i64, String, String)],
    ) -> BTreeMap<String, i64> {
        let meta_key = format!("{importer_name}_{blog_id}_permalink");
        let mut out = BTreeMap::new();
        for (post_id, key, val) in postmeta {
            if key == &meta_key {
                out.insert(val.clone(), *post_id);
            }
        }
        out
    }

    pub fn count_imported_posts(
        &self,
        importer_name: &str,
        blog_id: &str,
        postmeta: &[(i64, String, String)],
    ) -> usize {
        let meta_key = format!("{importer_name}_{blog_id}_permalink");
        postmeta.iter().filter(|(_, k, _)| k == &meta_key).count()
    }

    pub fn get_imported_comments(
        &self,
        blog_id: i64,
        comments: &[(i64, String)],
    ) -> BTreeMap<i64, i64> {
        let mut out = BTreeMap::new();
        for (comment_id, agent) in comments {
            let mut parts = agent.splitn(2, '-');
            let b_id: i64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            let src_id: i64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            if b_id == blog_id {
                out.insert(src_id, *comment_id);
            }
        }
        out
    }

    pub fn set_blog(&mut self, blog_id: i64) -> i64 {
        self.blog_id = blog_id;
        blog_id
    }

    pub fn set_user(&mut self, user_id: i64) -> i64 {
        self.user_id = user_id;
        user_id
    }

    pub fn cmpr_strlen(&self, a: &str, b: &str) -> isize {
        b.len() as isize - a.len() as isize
    }

    pub fn get_page(
        &self,
        url: &str,
        username: &str,
        password: &str,
        head: bool,
    ) -> BTreeMap<String, String> {
        let mut args = BTreeMap::new();
        args.insert("url".to_string(), url.to_string());
        if head {
            args.insert("method".to_string(), "HEAD".to_string());
        }
        if !username.is_empty() && !password.is_empty() {
            args.insert("auth".to_string(), "Basic".to_string());
        }
        args
    }

    pub fn bump_request_timeout(&self, _val: i64) -> i64 {
        60
    }

    pub fn is_user_over_quota(&self) -> bool {
        false
    }

    pub fn min_whitespace(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut in_ws = false;
        for ch in text.chars() {
            if matches!(ch, '\r' | '\n' | '\t' | ' ') {
                if !in_ws {
                    out.push(' ');
                    in_ws = true;
                }
            } else {
                out.push(ch);
                in_ws = false;
            }
        }
        out
    }

    pub fn stop_the_insanity(&mut self) {
        self.queries.clear();
        self.actions_count = 0;
    }
}

pub fn get_cli_args(argv: &[String], param: &str) -> Option<Value> {
    let mut out: BTreeMap<String, Value> = BTreeMap::new();
    let mut last_arg: Option<String> = None;
    for arg in argv.iter().skip(1) {
        if let Some(rest) = arg.strip_prefix("--") {
            let mut parts = rest.splitn(2, '=');
            let raw_key = parts.next().unwrap_or("");
            let key: String = raw_key
                .chars()
                .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
                .collect();
            let val = match parts.next() {
                Some(v) => Value::String(v.as_bytes().to_vec()),
                None => Value::Bool(true),
            };
            out.insert(key.clone(), val);
            last_arg = Some(key);
        } else if let Some(rest) = arg.strip_prefix('-')
            && !rest.is_empty()
            && rest.chars().all(|c| c.is_ascii_alphanumeric())
        {
            let mut last_k = String::new();
            for ch in rest.chars() {
                last_k = ch.to_string();
                out.insert(last_k.clone(), Value::Bool(true));
            }
            last_arg = Some(last_k);
        } else if let Some(ref k) = last_arg {
            out.insert(k.clone(), Value::String(arg.as_bytes().to_vec()));
        }
    }
    out.remove(param)
}

// =========================================================================
// 4. WP_AI_Client_Cache (wp-includes/ai-client/adapters/class-wp-ai-client-cache.php)
// =========================================================================

#[derive(Debug, Default)]
pub struct WpAiClientCache {
    pub store: BTreeMap<String, Value>,
    pub group: String,
    pub supports_flush_group: bool,
}

impl WpAiClientCache {
    pub fn new() -> Self {
        Self {
            store: BTreeMap::new(),
            group: "wp_ai_client".to_string(),
            supports_flush_group: true,
        }
    }

    pub fn get_cache_group(&self) -> &str {
        &self.group
    }

    pub fn get(&self, key: &str, default_value: Value) -> Value {
        self.store.get(key).cloned().unwrap_or(default_value)
    }

    pub fn set(&mut self, key: &str, value: Value, ttl: Option<i64>) -> bool {
        let _expire = Self::ttl_to_seconds(ttl);
        self.store.insert(key.to_string(), value);
        true
    }

    pub fn delete(&mut self, key: &str) -> bool {
        self.store.remove(key).is_some()
    }

    pub fn clear(&mut self) -> bool {
        if !self.supports_flush_group {
            return false;
        }
        self.store.clear();
        true
    }

    pub fn get_multiple(&self, keys: &[String], default_value: Value) -> BTreeMap<String, Value> {
        let keys_arr = Self::iterable_to_array(keys);
        let mut out = BTreeMap::new();
        for k in keys_arr {
            out.insert(k.clone(), self.get(&k, default_value.clone()));
        }
        out
    }

    pub fn set_multiple(&mut self, values: &[(String, Value)], ttl: Option<i64>) -> bool {
        let _expire = Self::ttl_to_seconds(ttl);
        for (k, v) in values {
            self.store.insert(k.clone(), v.clone());
        }
        true
    }

    pub fn delete_multiple(&mut self, keys: &[String]) -> bool {
        let mut ok = true;
        for k in keys {
            if !self.delete(k) {
                ok = false;
            }
        }
        ok
    }

    pub fn has(&self, key: &str) -> bool {
        self.store.contains_key(key)
    }

    pub fn ttl_to_seconds(ttl: Option<i64>) -> i64 {
        match ttl {
            None => 0,
            Some(v) => v.max(0),
        }
    }

    pub fn iterable_to_array<T: Clone>(items: &[T]) -> Vec<T> {
        items.to_vec()
    }
}

// =========================================================================
// 5. WP_HTTP_Requests_Response (wp-includes/class-wp-http-requests-response.php)
// =========================================================================

#[derive(Debug, Clone, Default)]
pub struct WpHttpRequestsResponse {
    pub status_code: i64,
    pub body: String,
    pub headers: BTreeMap<String, Vec<String>>,
    pub cookies: Vec<BTreeMap<String, String>>,
    pub filename: String,
}

impl WpHttpRequestsResponse {
    pub fn new(status_code: i64, body: &str, filename: &str) -> Self {
        Self {
            status_code,
            body: body.to_string(),
            headers: BTreeMap::new(),
            cookies: Vec::new(),
            filename: filename.to_string(),
        }
    }

    pub fn get_response_object(&self) -> &Self {
        self
    }

    pub fn get_headers(&self) -> BTreeMap<String, Value> {
        let mut out = BTreeMap::new();
        for (k, vals) in &self.headers {
            if vals.len() == 1 {
                out.insert(k.clone(), Value::String(vals[0].as_bytes().to_vec()));
            } else {
                let mut arr = PhpArray::new();
                for (idx, v) in vals.iter().enumerate() {
                    arr.insert(Key::Int(idx as i64), Value::String(v.as_bytes().to_vec()));
                }
                out.insert(k.clone(), Value::Array(arr));
            }
        }
        out
    }

    pub fn set_headers(&mut self, headers: BTreeMap<String, Vec<String>>) {
        self.headers.clear();
        for (k, v) in headers {
            self.headers.insert(k.to_ascii_lowercase(), v);
        }
    }

    pub fn header(&mut self, key: &str, value: &str, replace: bool) {
        let k = key.to_ascii_lowercase();
        if replace {
            self.headers.insert(k, vec![value.to_string()]);
        } else {
            self.headers.entry(k).or_default().push(value.to_string());
        }
    }

    pub fn get_status(&self) -> i64 {
        self.status_code
    }

    pub fn set_status(&mut self, code: i64) {
        self.status_code = code.abs();
    }

    pub fn get_data(&self) -> &str {
        &self.body
    }

    pub fn set_data(&mut self, data: &str) {
        self.body = data.to_string();
    }

    pub fn get_cookies(&self) -> Vec<BTreeMap<String, String>> {
        self.cookies.clone()
    }

    pub fn to_array(&self) -> BTreeMap<String, Value> {
        let mut out = BTreeMap::new();
        let mut h_arr = PhpArray::new();
        for (k, v) in self.get_headers() {
            h_arr.insert(Key::from_bytes(k.into_bytes()), v);
        }
        out.insert("headers".to_string(), Value::Array(h_arr));
        out.insert(
            "body".to_string(),
            Value::String(self.body.as_bytes().to_vec()),
        );
        let mut resp = PhpArray::new();
        resp.insert(
            Key::from_bytes(b"code".to_vec()),
            Value::Int(self.status_code),
        );
        let msg = match self.status_code {
            200 => "OK",
            201 => "Created",
            404 => "Not Found",
            _ => "",
        };
        resp.insert(
            Key::from_bytes(b"message".to_vec()),
            Value::String(msg.as_bytes().to_vec()),
        );
        out.insert("response".to_string(), Value::Array(resp));
        out.insert(
            "filename".to_string(),
            Value::String(self.filename.as_bytes().to_vec()),
        );
        out
    }
}

// =========================================================================
// 6. WP_Navigation_Fallback (wp-includes/class-wp-navigation-fallback.php)
// =========================================================================

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct NavMenuTerm {
    pub term_id: i64,
    pub name: String,
    pub slug: String,
}

pub struct WpNavigationFallback;

impl WpNavigationFallback {
    pub fn update_wp_navigation_post_schema(
        mut schema: BTreeMap<String, Vec<String>>,
    ) -> BTreeMap<String, Vec<String>> {
        for key in [
            "status",
            "content",
            "content.raw",
            "content.rendered",
            "content.block_version",
            "title.raw",
        ] {
            schema
                .entry(key.to_string())
                .or_default()
                .push("embed".to_string());
        }
        schema
    }

    pub fn get_most_recently_created_nav_menu(menus: &[NavMenuTerm]) -> Option<NavMenuTerm> {
        let mut sorted = menus.to_vec();
        sorted.sort_by_key(|a| std::cmp::Reverse(a.term_id));
        sorted.into_iter().next()
    }

    pub fn get_nav_menu_with_primary_slug(menus: &[NavMenuTerm]) -> Option<NavMenuTerm> {
        menus.iter().find(|m| m.slug == "primary").cloned()
    }

    pub fn get_nav_menu_at_primary_location(
        locations: &BTreeMap<String, i64>,
        menus: &[NavMenuTerm],
    ) -> Option<NavMenuTerm> {
        let primary_id = locations.get("primary")?;
        menus.iter().find(|m| m.term_id == *primary_id).cloned()
    }

    pub fn get_fallback_classic_menu(
        locations: &BTreeMap<String, i64>,
        menus: &[NavMenuTerm],
    ) -> Option<NavMenuTerm> {
        if menus.is_empty() {
            return None;
        }
        if let Some(m) = Self::get_nav_menu_at_primary_location(locations, menus) {
            return Some(m);
        }
        if let Some(m) = Self::get_nav_menu_with_primary_slug(menus) {
            return Some(m);
        }
        Self::get_most_recently_created_nav_menu(menus)
    }

    pub fn get_default_fallback_blocks(page_list_registered: bool) -> &'static str {
        if page_list_registered {
            "<!-- wp:page-list /-->"
        } else {
            ""
        }
    }

    pub fn create_default_fallback(page_list_registered: bool) -> String {
        Self::get_default_fallback_blocks(page_list_registered).to_string()
    }

    pub fn create_classic_menu_fallback(
        locations: &BTreeMap<String, i64>,
        menus: &[NavMenuTerm],
    ) -> Option<String> {
        let menu = Self::get_fallback_classic_menu(locations, menus)?;
        Some(menu.slug)
    }

    pub fn get_most_recently_published_navigation(nav_posts: &[i64]) -> Option<i64> {
        nav_posts.first().copied()
    }

    pub fn get_fallback(
        should_create: bool,
        nav_posts: &[i64],
        locations: &BTreeMap<String, i64>,
        menus: &[NavMenuTerm],
        page_list_registered: bool,
    ) -> Option<String> {
        if let Some(id) = Self::get_most_recently_published_navigation(nav_posts) {
            return Some(format!("post:{id}"));
        }
        if !should_create {
            return None;
        }
        if let Some(slug) = Self::create_classic_menu_fallback(locations, menus) {
            return Some(format!("classic:{slug}"));
        }
        Some(Self::create_default_fallback(page_list_registered))
    }
}

// =========================================================================
// 7. PasswordHash (wp-includes/class-phpass.php)
// =========================================================================

#[allow(dead_code)]
pub struct PasswordHash {
    pub itoa64: &'static [u8],
    pub iteration_count_log2: u32,
    pub portable_hashes: bool,
    pub random_state: String,
}

impl PasswordHash {
    const ITOA64: &'static [u8] =
        b"./0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

    pub fn new(iteration_count_log2: u32, portable_hashes: bool) -> Self {
        let count = if !(4..=31).contains(&iteration_count_log2) {
            8
        } else {
            iteration_count_log2
        };
        Self {
            itoa64: Self::ITOA64,
            iteration_count_log2: count,
            portable_hashes,
            random_state: "wprs-phpass".to_string(),
        }
    }

    #[allow(clippy::self_named_constructors, non_snake_case)]
    pub fn PasswordHash(iteration_count_log2: u32, portable_hashes: bool) -> Self {
        Self::new(iteration_count_log2, portable_hashes)
    }

    pub fn get_random_bytes(&mut self, count: usize) -> Vec<u8> {
        let mut output = Vec::with_capacity(count);
        let mut i = 0;
        while i < count {
            self.random_state = md5_hex(self.random_state.as_bytes());
            let digest = md5_raw(self.random_state.as_bytes());
            output.extend_from_slice(&digest);
            i += 16;
        }
        output.truncate(count);
        output
    }

    pub fn encode64(&self, input: &[u8], count: usize) -> String {
        let mut output = String::new();
        let mut i = 0usize;
        loop {
            let mut value = input[i] as usize;
            i += 1;
            output.push(self.itoa64[value & 0x3f] as char);
            if i < count {
                value |= (input[i] as usize) << 8;
            }
            output.push(self.itoa64[(value >> 6) & 0x3f] as char);
            if i >= count {
                break;
            }
            i += 1;
            if i < count {
                value |= (input[i] as usize) << 16;
            }
            output.push(self.itoa64[(value >> 12) & 0x3f] as char);
            if i >= count {
                break;
            }
            i += 1;
            output.push(self.itoa64[(value >> 18) & 0x3f] as char);
            if i >= count {
                break;
            }
        }
        output
    }

    pub fn gensalt_private(&self, input: &[u8]) -> String {
        let mut output = String::from("$P$");
        let idx = (self.iteration_count_log2 + 5).min(30) as usize;
        output.push(self.itoa64[idx] as char);
        output.push_str(&self.encode64(input, 6));
        output
    }

    pub fn crypt_private(&self, password: &str, setting: &str) -> String {
        let mut output = if setting.starts_with("*0") {
            "*1".to_string()
        } else {
            "*0".to_string()
        };
        if setting.len() < 12 {
            return output;
        }
        let id = &setting[0..3];
        if id != "$P$" && id != "$H$" {
            return output;
        }
        let count_byte = setting.as_bytes()[3];
        let count_log2 = match self.itoa64.iter().position(|&b| b == count_byte) {
            Some(pos) if (7..=30).contains(&pos) => pos,
            _ => return output,
        };
        let mut count = 1usize << count_log2;
        let salt = &setting.as_bytes()[4..12];
        let pw = password.as_bytes();

        let mut buf = Vec::with_capacity(salt.len() + pw.len());
        buf.extend_from_slice(salt);
        buf.extend_from_slice(pw);
        let mut hash = md5_raw(&buf);
        while count > 0 {
            let mut next = Vec::with_capacity(16 + pw.len());
            next.extend_from_slice(&hash);
            next.extend_from_slice(pw);
            hash = md5_raw(&next);
            count -= 1;
        }
        output = setting[0..12].to_string();
        output.push_str(&self.encode64(&hash, 16));
        output
    }

    pub fn gensalt_blowfish(&self, input: &[u8]) -> String {
        const BCRYPT_ITOA64: &[u8] =
            b"./ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
        let mut output = format!("$2a${:02}$", self.iteration_count_log2);
        let mut i = 0usize;
        loop {
            let mut c1 = input[i] as usize;
            i += 1;
            output.push(BCRYPT_ITOA64[c1 >> 2] as char);
            c1 = (c1 & 0x03) << 4;
            if i >= 16 {
                output.push(BCRYPT_ITOA64[c1] as char);
                break;
            }
            let c2 = input[i] as usize;
            i += 1;
            c1 |= c2 >> 4;
            output.push(BCRYPT_ITOA64[c1] as char);
            c1 = (c2 & 0x0f) << 2;

            let c3 = input[i] as usize;
            i += 1;
            c1 |= c3 >> 6;
            output.push(BCRYPT_ITOA64[c1] as char);
            output.push(BCRYPT_ITOA64[c3 & 0x3f] as char);
        }
        output
    }

    #[allow(non_snake_case)]
    pub fn HashPassword(&mut self, password: &str) -> String {
        if password.len() > 4096 {
            return "*".to_string();
        }
        let random = self.get_random_bytes(6);
        let hash = self.crypt_private(password, &self.gensalt_private(&random));
        if hash.len() == 34 {
            hash
        } else {
            "*".to_string()
        }
    }

    #[allow(non_snake_case)]
    pub fn CheckPassword(&self, password: &str, stored_hash: &str) -> bool {
        if password.len() > 4096 {
            return false;
        }
        let hash = self.crypt_private(password, stored_hash);
        hash == stored_hash
    }
}

// =========================================================================
// 8. WP_Hook ArrayAccess/Iterator/build_preinitialized_hooks (wp-includes/class-wp-hook.php)
// =========================================================================

#[derive(Debug, Clone, Default)]
pub struct WpHookCompat {
    pub callbacks: BTreeMap<i64, Vec<String>>,
    pub priorities: Vec<i64>,
    pub cursor: usize,
}

impl WpHookCompat {
    pub fn build_preinitialized_hooks(
        filters: &BTreeMap<String, BTreeMap<i64, Vec<String>>>,
    ) -> BTreeMap<String, Self> {
        let mut normalized = BTreeMap::new();
        for (name, groups) in filters {
            let mut hook = Self::default();
            for (&prio, cbs) in groups {
                hook.offset_set(Some(prio), cbs.clone());
            }
            normalized.insert(name.clone(), hook);
        }
        normalized
    }

    pub fn offset_exists(&self, offset: i64) -> bool {
        self.callbacks.contains_key(&offset)
    }

    pub fn offset_get(&self, offset: i64) -> Option<&Vec<String>> {
        self.callbacks.get(&offset)
    }

    pub fn offset_set(&mut self, offset: Option<i64>, value: Vec<String>) {
        let key = offset.unwrap_or_else(|| self.callbacks.keys().next_back().map_or(0, |k| k + 1));
        self.callbacks.insert(key, value);
        self.priorities = self.callbacks.keys().copied().collect();
    }

    pub fn offset_unset(&mut self, offset: i64) {
        self.callbacks.remove(&offset);
        self.priorities = self.callbacks.keys().copied().collect();
    }

    pub fn rewind(&mut self) {
        self.cursor = 0;
    }

    pub fn valid(&self) -> bool {
        self.cursor < self.priorities.len()
    }

    pub fn key(&self) -> Option<i64> {
        self.priorities.get(self.cursor).copied()
    }

    pub fn current(&self) -> Option<&Vec<String>> {
        let k = self.key()?;
        self.callbacks.get(&k)
    }

    pub fn next_item(&mut self) -> Option<&Vec<String>> {
        self.cursor += 1;
        self.current()
    }
}
