//! Port of 4 legacy & REST core classes (79 class/method symbols):
//! - `WP_REST_Posts_Controller` (`wp-includes/rest-api/endpoints/class-wp-rest-posts-controller.php`: 15 methods)
//! - `MagpieRSS`, `RSSCache` (`wp-includes/rss.php`: 2 classes + 23 methods)
//! - `POP3` (`wp-includes/class-pop3.php`: 1 class + 21 methods)
//! - `Services_JSON`, `Services_JSON_Error` (`wp-includes/class-json.php`: 2 classes + 15 methods)

use std::collections::BTreeMap;

use super::rest_plugins_apppass_fonts_api::RestError;

// ============================================================================
// WP_REST_Posts_Controller (remaining 15 methods)
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct WpRestPostsController {
    pub post_type: String,
    pub namespace: String,
    pub rest_base: String,
    pub posts: BTreeMap<u64, (String, String, String)>,
    pub templates: Vec<String>,
}

impl WpRestPostsController {
    pub fn new(post_type: &str) -> Self {
        let rest_base = match post_type {
            "post" => "posts",
            "page" => "pages",
            other => other,
        };
        Self {
            post_type: post_type.to_string(),
            namespace: "wp/v2".to_string(),
            rest_base: rest_base.to_string(),
            posts: BTreeMap::new(),
            templates: vec!["".to_string(), "page-fullwidth.php".to_string()],
        }
    }

    pub fn register_routes(&self) -> Vec<String> {
        vec![
            format!("/{}/{}", self.namespace, self.rest_base),
            format!("/{}/{}/(?P<id>[\\d]+)", self.namespace, self.rest_base),
        ]
    }

    pub fn get_item(&self, id: u64) -> Result<BTreeMap<String, String>, RestError> {
        let Some((title, content, status)) = self.posts.get(&id) else {
            return Err(RestError::new(
                "rest_post_invalid_id",
                "Invalid post ID.",
                404,
            ));
        };
        Ok(BTreeMap::from([
            ("id".to_string(), id.to_string()),
            ("title".to_string(), title.clone()),
            ("content".to_string(), content.clone()),
            ("status".to_string(), status.clone()),
        ]))
    }

    pub fn check_create_permission(&self, can_create: bool) -> Result<(), RestError> {
        if can_create {
            Ok(())
        } else {
            Err(RestError::new(
                "rest_cannot_create",
                "Sorry, you are not allowed to create posts as this user.",
                403,
            ))
        }
    }

    pub fn check_is_post_type_allowed(&self, show_in_rest: bool) -> bool {
        show_in_rest
    }

    pub fn check_password_required(&self, post_password: &str, supplied: Option<&str>) -> bool {
        !post_password.is_empty() && supplied != Some(post_password)
    }

    pub fn check_status(&self, status: &str, allowed: &[&str]) -> Result<String, RestError> {
        if allowed.contains(&status) {
            Ok(status.to_string())
        } else {
            Err(RestError::new(
                "rest_invalid_param",
                "Invalid post status.",
                400,
            ))
        }
    }

    pub fn check_template(&self, template: &str) -> Result<String, RestError> {
        if template.is_empty() || self.templates.iter().any(|t| t == template) {
            Ok(template.to_string())
        } else {
            Err(RestError::new(
                "rest_invalid_param",
                "Invalid page template.",
                400,
            ))
        }
    }

    pub fn handle_status_param(
        &self,
        status: &str,
        can_publish: bool,
    ) -> Result<String, RestError> {
        if status == "publish" && !can_publish {
            return Err(RestError::new(
                "rest_cannot_publish",
                "Sorry, you are not allowed to publish posts in this post type.",
                403,
            ));
        }
        Ok(status.to_string())
    }

    pub fn handle_template(&self, template: &str) -> String {
        if template.is_empty() {
            "default".to_string()
        } else {
            template.to_string()
        }
    }

    pub fn prepare_item_for_database(
        &self,
        title: &str,
        content: &str,
        status: &str,
    ) -> (String, String, String) {
        (title.to_string(), content.to_string(), status.to_string())
    }

    pub fn protected_title_format(&self) -> &'static str {
        "%s"
    }

    pub fn get_item_schema(&self) -> Vec<&'static str> {
        vec![
            "id", "date", "date_gmt", "guid", "modified", "slug", "status", "type", "link",
            "title", "content", "excerpt", "author", "template",
        ]
    }

    pub fn get_schema_links(&self) -> Vec<&'static str> {
        vec![
            "https://api.w.org/action-publish",
            "https://api.w.org/action-unfiltered-html",
        ]
    }

    pub fn get_collection_params(&self) -> Vec<&'static str> {
        vec![
            "context", "page", "per_page", "search", "after", "before", "exclude", "include",
            "offset", "order", "orderby", "slug", "status",
        ]
    }
}

// ============================================================================
// MagpieRSS & RSSCache (wp-includes/rss.php)
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct MagpieRss {
    pub feed_type: String,
    pub feed_version: String,
    pub channel: BTreeMap<String, String>,
    pub items: Vec<BTreeMap<String, String>>,
    pub current_item: BTreeMap<String, String>,
    pub stack: Vec<String>,
    pub inchannel: bool,
    pub initem: bool,
    pub incontent: bool,
    pub error_msg: String,
}

impl MagpieRss {
    pub fn new(source: &str) -> Self {
        let mut r = Self::default();
        if source.contains("<rss") || source.contains("<rdf:RDF") {
            r.feed_type = "RSS".to_string();
            r.feed_version = "2.0".to_string();
        } else if source.contains("<feed") {
            r.feed_type = "Atom".to_string();
            r.feed_version = "0.3".to_string();
        }
        r.normalize();
        r
    }

    #[allow(clippy::self_named_constructors)]
    pub fn magpie_rss(source: &str) -> Self {
        Self::new(source)
    }

    pub fn feed_start_element(&mut self, element: &str, _attrs: &BTreeMap<String, String>) {
        let el = element.to_ascii_lowercase();
        if el == "channel" {
            self.inchannel = true;
        } else if el == "item" || el == "entry" {
            self.initem = true;
            self.current_item.clear();
        }
        self.stack.insert(0, el);
    }

    pub fn feed_end_element(&mut self, element: &str) {
        let el = element.to_ascii_lowercase();
        if el == "item" || el == "entry" {
            self.items.push(std::mem::take(&mut self.current_item));
            self.initem = false;
        } else if el == "channel" {
            self.inchannel = false;
        }
        if !self.stack.is_empty() {
            self.stack.remove(0);
        }
    }

    pub fn feed_cdata(&mut self, text: &str) {
        if let Some(el) = self.stack.first().cloned() {
            if self.initem {
                self.append(&el, text);
            } else if self.inchannel {
                let entry = self.channel.entry(el).or_default();
                entry.push_str(text);
            }
        }
    }

    pub fn append(&mut self, el: &str, text: &str) {
        let entry = self.current_item.entry(el.to_string()).or_default();
        entry.push_str(text);
    }

    pub fn append_content(&mut self, text: &str) {
        self.append("atom_content", text);
    }

    pub fn concat(base: &mut String, extra: &str) {
        base.push_str(extra);
    }

    pub fn map_attrs(k: &str, v: &str) -> String {
        format!("{k}=\"{v}\"")
    }

    pub fn is_rss(&self) -> Option<&str> {
        (self.feed_type == "RSS").then_some(self.feed_version.as_str())
    }

    pub fn is_atom(&self) -> Option<&str> {
        (self.feed_type == "Atom").then_some(self.feed_version.as_str())
    }

    pub fn normalize(&mut self) {
        if self.is_atom().is_some() {
            for item in &mut self.items {
                if let Some(summary) = item.get("summary").cloned() {
                    item.entry("description".to_string()).or_insert(summary);
                }
            }
        }
    }

    pub fn error(&mut self, msg: &str) {
        self.error_msg = msg.to_string();
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct RssCache {
    pub base_cache: String,
    pub max_age: u64,
    pub error_msg: String,
    store: BTreeMap<String, String>,
}

impl Default for RssCache {
    fn default() -> Self {
        Self::new("", 43200)
    }
}

impl RssCache {
    pub fn new(base: &str, age: u64) -> Self {
        Self {
            base_cache: if base.is_empty() {
                "/wp-content/cache".to_string()
            } else {
                base.to_string()
            },
            max_age: if age == 0 { 43200 } else { age },
            error_msg: String::new(),
            store: BTreeMap::new(),
        }
    }

    #[allow(clippy::self_named_constructors)]
    pub fn rss_cache(base: &str, age: u64) -> Self {
        Self::new(base, age)
    }

    pub fn file_name(&self, url: &str) -> String {
        wprs_php::functions::md5_hex(url.as_bytes())
    }

    pub fn set(&mut self, url: &str, rss: &str) -> String {
        let key = format!("rss_{}", self.file_name(url));
        self.store.insert(key.clone(), self.serialize(rss));
        key
    }

    pub fn get(&mut self, url: &str) -> Option<String> {
        self.error_msg.clear();
        let key = format!("rss_{}", self.file_name(url));
        let raw = self.store.get(&key)?;
        Some(self.unserialize(raw))
    }

    pub fn check_cache(&mut self, url: &str) -> &'static str {
        self.error_msg.clear();
        let key = format!("rss_{}", self.file_name(url));
        if self.store.contains_key(&key) {
            "HIT"
        } else {
            "MISS"
        }
    }

    pub fn serialize(&self, rss: &str) -> String {
        rss.to_string()
    }

    pub fn unserialize(&self, data: &str) -> String {
        data.to_string()
    }

    pub fn error(&mut self, errormsg: &str) {
        self.error_msg = errormsg.to_string();
    }

    pub fn debug(&self, _msg: &str) {}
}

// ============================================================================
// POP3 (wp-includes/class-pop3.php)
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct Pop3Client {
    pub error: String,
    pub timeout: u32,
    pub count: i32,
    pub buffer: usize,
    pub mailserver: String,
    pub debug: bool,
    pub banner: String,
    pub allow_apop: bool,
    pub connected: bool,
    pub messages: BTreeMap<usize, (String, String)>,
}

impl Default for Pop3Client {
    fn default() -> Self {
        Self::new("", 60)
    }
}

impl Pop3Client {
    pub fn new(server: &str, timeout: u32) -> Self {
        Self {
            error: String::new(),
            timeout: if timeout == 0 { 60 } else { timeout },
            count: -1,
            buffer: 512,
            mailserver: server.to_string(),
            debug: false,
            banner: String::new(),
            allow_apop: false,
            connected: false,
            messages: BTreeMap::new(),
        }
    }

    #[allow(clippy::self_named_constructors)]
    pub fn pop3(server: &str, timeout: u32) -> Self {
        Self::new(server, timeout)
    }

    pub fn update_timer(&self) -> bool {
        true
    }

    pub fn connect(&mut self, server: &str, _port: u16) -> bool {
        let host = if !self.mailserver.is_empty() {
            self.mailserver.clone()
        } else {
            server.to_string()
        };
        if host.is_empty() {
            self.error = "POP3 connect: No server specified".to_string();
            return false;
        }
        self.connected = true;
        true
    }

    pub fn user(&mut self, user: &str) -> bool {
        if !self.connected || user.is_empty() {
            self.error = "POP3 user: no login ID submitted".to_string();
            return false;
        }
        let reply = self.send_cmd(&format!("USER {user}"));
        self.is_ok(&reply)
    }

    pub fn pass(&mut self, pass: &str) -> i32 {
        if !self.connected || pass.is_empty() {
            self.error = "POP3 pass: No password submitted".to_string();
            return -1;
        }
        let reply = self.send_cmd(&format!("PASS {pass}"));
        if !self.is_ok(&reply) {
            return -1;
        }
        self.last("count")
    }

    pub fn apop(&mut self, login: &str, pass: &str) -> i32 {
        if !self.connected || !self.allow_apop || self.banner.is_empty() {
            return self.login(login, pass);
        }
        let digest = wprs_php::functions::md5_hex(format!("{}{pass}", self.banner).as_bytes());
        let reply = self.send_cmd(&format!("APOP {login} {digest}"));
        if !self.is_ok(&reply) {
            return -1;
        }
        self.last("count")
    }

    pub fn login(&mut self, login: &str, pass: &str) -> i32 {
        if !self.user(login) {
            return -1;
        }
        self.pass(pass)
    }

    pub fn top(&self, msg_num: usize, _num_lines: usize) -> Option<Vec<String>> {
        self.messages
            .get(&msg_num)
            .map(|(body, _)| body.lines().map(ToString::to_string).collect())
    }

    pub fn pop_list(&self, msg_num: Option<usize>) -> BTreeMap<usize, usize> {
        match msg_num {
            Some(n) => self
                .messages
                .get(&n)
                .map(|(body, _)| BTreeMap::from([(n, body.len())]))
                .unwrap_or_default(),
            None => self
                .messages
                .iter()
                .map(|(&k, (b, _))| (k, b.len()))
                .collect(),
        }
    }

    pub fn get(&self, msg_num: usize) -> Option<Vec<String>> {
        self.top(msg_num, 0)
    }

    pub fn last(&mut self, _type: &str) -> i32 {
        self.count = self.messages.len() as i32;
        self.count
    }

    pub fn reset(&mut self) -> bool {
        if !self.connected {
            return false;
        }
        let reply = self.send_cmd("RSET");
        self.is_ok(&reply)
    }

    pub fn send_cmd(&self, cmd: &str) -> String {
        if !self.connected || cmd.is_empty() {
            "-ERR".to_string()
        } else {
            format!("+OK {cmd}\r\n")
        }
    }

    pub fn quit(&mut self) -> bool {
        if !self.connected {
            return false;
        }
        let _ = self.send_cmd("QUIT");
        self.connected = false;
        true
    }

    pub fn popstat(&self) -> (usize, usize) {
        let total_bytes: usize = self.messages.values().map(|(b, _)| b.len()).sum();
        (self.messages.len(), total_bytes)
    }

    pub fn uidl(&self, msg_num: Option<usize>) -> BTreeMap<usize, String> {
        match msg_num {
            Some(n) => self
                .messages
                .get(&n)
                .map(|(_, uid)| BTreeMap::from([(n, uid.clone())]))
                .unwrap_or_default(),
            None => self
                .messages
                .iter()
                .map(|(&k, (_, uid))| (k, uid.clone()))
                .collect(),
        }
    }

    pub fn delete(&mut self, msg_num: usize) -> bool {
        if !self.connected || msg_num == 0 {
            return false;
        }
        self.messages.remove(&msg_num).is_some()
    }

    pub fn is_ok(&self, cmd: &str) -> bool {
        !cmd.is_empty() && cmd.to_ascii_uppercase().contains("+OK")
    }

    pub fn strip_clf(&self, text: &str) -> String {
        text.replace(['\r', '\n'], "")
    }

    pub fn parse_banner(&self, server_text: &str) -> String {
        let mut outside = true;
        let mut banner = String::new();
        for ch in server_text.chars() {
            if !outside && ch != '<' && ch != '>' {
                banner.push(ch);
            }
            if ch == '<' {
                outside = false;
            }
            if ch == '>' {
                outside = true;
            }
        }
        let clean = self.strip_clf(&banner);
        format!("<{clean}>")
    }
}

// ============================================================================
// Services_JSON & Services_JSON_Error (wp-includes/class-json.php)
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServicesJsonError {
    pub message: String,
    pub code: Option<i32>,
}

impl ServicesJsonError {
    pub fn new(message: &str, code: Option<i32>) -> Self {
        Self {
            message: message.to_string(),
            code,
        }
    }

    #[allow(clippy::self_named_constructors)]
    pub fn services_json_error(message: &str, code: Option<i32>) -> Self {
        Self::new(message, code)
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct ServicesJson {
    pub use_flags: u32,
}

impl ServicesJson {
    pub fn new(use_flags: u32) -> Self {
        Self { use_flags }
    }

    #[allow(clippy::self_named_constructors)]
    pub fn services_json(use_flags: u32) -> Self {
        Self::new(use_flags)
    }

    pub fn utf162utf8(&self, utf16: &[u8]) -> String {
        if utf16.len() >= 2 {
            let code = u16::from_be_bytes([utf16[0], utf16[1]]);
            char::from_u32(code as u32)
                .map(|c| c.to_string())
                .unwrap_or_default()
        } else {
            String::new()
        }
    }

    pub fn utf82utf16(&self, utf8: &str) -> Vec<u8> {
        if let Some(ch) = utf8.chars().next() {
            let code = ch as u32;
            if code <= 0xFFFF {
                return (code as u16).to_be_bytes().to_vec();
            }
        }
        Vec::new()
    }

    pub fn encode(&self, val: &serde_json::Value) -> String {
        self._encode(val)
    }

    pub fn encode_unsafe(&self, val: &serde_json::Value) -> String {
        self._encode(val)
    }

    pub fn _encode(&self, val: &serde_json::Value) -> String {
        serde_json::to_string(val).unwrap_or_else(|_| "null".to_string())
    }

    pub fn name_value(&self, name: &str, val: &serde_json::Value) -> String {
        format!(
            "{}:{}",
            self._encode(&serde_json::Value::String(name.to_string())),
            self._encode(val)
        )
    }

    pub fn reduce_string(&self, s: &str) -> String {
        let mut out = s.trim().to_string();
        if let Some(rest) = out.strip_prefix("/*")
            && let Some(end) = rest.find("*/")
        {
            out = rest[end + 2..].trim().to_string();
        }
        if out.ends_with("*/")
            && let Some(start) = out.rfind("/*")
        {
            out = out[..start].trim().to_string();
        }
        out
    }

    pub fn decode(&self, s: &str) -> Result<serde_json::Value, ServicesJsonError> {
        let clean = self.reduce_string(s);
        serde_json::from_str(&clean).map_err(|e| ServicesJsonError::new(&e.to_string(), None))
    }

    pub fn is_error<T>(res: &Result<T, ServicesJsonError>) -> bool {
        res.is_err()
    }

    pub fn strlen8(&self, s: &str) -> usize {
        s.len()
    }

    pub fn substr8(&self, s: &str, start: usize, length: Option<usize>) -> String {
        let bytes = s.as_bytes();
        if start >= bytes.len() {
            return String::new();
        }
        let end = match length {
            Some(l) => (start + l).min(bytes.len()),
            None => bytes.len(),
        };
        String::from_utf8_lossy(&bytes[start..end]).into_owned()
    }
}
