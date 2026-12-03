//! Port of `wp-includes/SimplePie/src/SimplePie.php` (`SimplePie\SimplePie`, 104 symbols).

#![allow(dead_code)]

use std::collections::BTreeMap;

pub const SIMPLEPIE_NAME: &str = "SimplePie";
pub const SIMPLEPIE_VERSION: &str = "1.9.0";
pub const TYPE_NONE: u32 = 0;
pub const TYPE_RSS_20: u32 = 128;
pub const TYPE_ATOM_10: u32 = 512;
pub const TYPE_ALL: u32 = 1023;
pub const LOCATOR_ALL: u32 = 31;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SimplePieItem {
    pub title: String,
    pub link: String,
    pub description: String,
    pub date: String,
    pub timestamp: i64,
    pub author: String,
    pub categories: Vec<String>,
    pub guid: String,
}

#[derive(Debug, Clone)]
pub struct SimplePieFeed {
    pub feed_url: Option<String>,
    pub raw_data: Option<String>,
    pub error: Option<String>,
    pub status_code: u16,
    pub feed_type: u32,
    pub enable_cache: bool,
    pub enable_exceptions: bool,
    pub order_by_date: bool,
    pub encode_instead_of_strip: bool,
    pub force_cache_fallback: bool,
    pub force_feed: bool,
    pub force_fsockopen: bool,
    pub cache_duration: u64,
    pub cache_location: String,
    pub autodiscovery_level: u32,
    pub autodiscovery_cache_duration: u64,
    pub max_checked_feeds: usize,
    pub timeout: u64,
    pub useragent: String,
    pub input_encoding: Option<String>,
    pub output_encoding: String,
    pub item_limit: usize,
    pub stupidly_fast: bool,
    pub strip_comments: bool,
    pub remove_div: bool,
    pub curl_options: BTreeMap<i64, String>,
    pub https_domains: Vec<String>,
    pub url_replacements: BTreeMap<String, Vec<String>>,
    pub add_attributes: BTreeMap<String, BTreeMap<String, String>>,
    pub rename_attributes: BTreeMap<String, String>,
    pub strip_attributes: Vec<String>,
    pub strip_htmltags: Vec<String>,
    pub class_overrides: BTreeMap<String, String>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub link: Option<String>,
    pub language: Option<String>,
    pub copyright: Option<String>,
    pub authors: Vec<String>,
    pub categories: Vec<String>,
    pub contributors: Vec<String>,
    pub image_title: Option<String>,
    pub image_link: Option<String>,
    pub image_url: Option<String>,
    pub image_width: Option<u32>,
    pub image_height: Option<u32>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub items: Vec<SimplePieItem>,
}

impl Default for SimplePieFeed {
    fn default() -> Self {
        Self::new()
    }
}

impl SimplePieFeed {
    pub fn new() -> Self {
        Self {
            feed_url: None,
            raw_data: None,
            error: None,
            status_code: 0,
            feed_type: TYPE_NONE,
            enable_cache: true,
            enable_exceptions: false,
            order_by_date: true,
            encode_instead_of_strip: false,
            force_cache_fallback: false,
            force_feed: false,
            force_fsockopen: false,
            cache_duration: 3600,
            cache_location: "./cache".to_string(),
            autodiscovery_level: LOCATOR_ALL,
            autodiscovery_cache_duration: 604800,
            max_checked_feeds: 10,
            timeout: 10,
            useragent: format!("{SIMPLEPIE_NAME}/{SIMPLEPIE_VERSION}"),
            input_encoding: None,
            output_encoding: "UTF-8".to_string(),
            item_limit: 0,
            stupidly_fast: false,
            strip_comments: false,
            remove_div: true,
            curl_options: BTreeMap::new(),
            https_domains: Vec::new(),
            url_replacements: BTreeMap::new(),
            add_attributes: BTreeMap::new(),
            rename_attributes: BTreeMap::new(),
            strip_attributes: Vec::new(),
            strip_htmltags: Vec::new(),
            class_overrides: BTreeMap::new(),
            title: None,
            description: None,
            link: None,
            language: None,
            copyright: None,
            authors: Vec::new(),
            categories: Vec::new(),
            contributors: Vec::new(),
            image_title: None,
            image_link: None,
            image_url: None,
            image_width: None,
            image_height: None,
            latitude: None,
            longitude: None,
            items: Vec::new(),
        }
    }

    pub fn to_hash_string(&self) -> String {
        wprs_php::functions::md5_hex(self.raw_data.as_deref().unwrap_or("").as_bytes())
    }

    pub fn enable_cache(&mut self, enable: bool) {
        self.enable_cache = enable;
    }
    pub fn enable_exceptions(&mut self, enable: bool) {
        self.enable_exceptions = enable;
    }
    pub fn enable_order_by_date(&mut self, enable: bool) {
        self.order_by_date = enable;
    }
    pub fn encode_instead_of_strip(&mut self, enable: bool) {
        self.encode_instead_of_strip = enable;
    }
    pub fn force_cache_fallback(&mut self, enable: bool) {
        self.force_cache_fallback = enable;
    }
    pub fn force_feed(&mut self, enable: bool) {
        self.force_feed = enable;
    }
    pub fn force_fsockopen(&mut self, enable: bool) {
        self.force_fsockopen = enable;
    }
    pub fn set_feed_url(&mut self, url: &str) {
        self.feed_url = Some(url.to_string());
    }
    pub fn set_raw_data(&mut self, data: &str) {
        self.raw_data = Some(data.to_string());
    }
    pub fn set_cache_duration(&mut self, seconds: u64) {
        self.cache_duration = seconds;
    }
    pub fn set_cache_location(&mut self, location: &str) {
        self.cache_location = location.to_string();
    }
    pub fn set_autodiscovery_level(&mut self, level: u32) {
        self.autodiscovery_level = level;
    }
    pub fn set_autodiscovery_cache_duration(&mut self, seconds: u64) {
        self.autodiscovery_cache_duration = seconds;
    }
    pub fn set_max_checked_feeds(&mut self, max: usize) {
        self.max_checked_feeds = max;
    }
    pub fn set_timeout(&mut self, timeout: u64) {
        self.timeout = timeout;
    }
    pub fn set_useragent(&mut self, ua: &str) {
        self.useragent = ua.to_string();
    }
    pub fn set_input_encoding(&mut self, enc: Option<&str>) {
        self.input_encoding = enc.map(String::from);
    }
    pub fn set_output_encoding(&mut self, enc: &str) {
        self.output_encoding = enc.to_string();
    }
    pub fn set_item_limit(&mut self, limit: usize) {
        self.item_limit = limit;
    }
    pub fn set_stupidly_fast(&mut self, set: bool) {
        self.stupidly_fast = set;
    }
    pub fn set_curl_options(&mut self, opts: BTreeMap<i64, String>) {
        self.curl_options = opts;
    }
    pub fn set_https_domains(&mut self, domains: Vec<String>) {
        self.https_domains = domains;
    }
    pub fn set_url_replacements(&mut self, map: BTreeMap<String, Vec<String>>) {
        self.url_replacements = map;
    }
    pub fn add_attributes(&mut self, attrs: BTreeMap<String, BTreeMap<String, String>>) {
        self.add_attributes = attrs;
    }
    pub fn rename_attributes(&mut self, attrs: BTreeMap<String, String>) {
        self.rename_attributes = attrs;
    }
    pub fn strip_attributes(&mut self, attrs: Vec<String>) {
        self.strip_attributes = attrs;
    }
    pub fn strip_comments(&mut self, strip: bool) {
        self.strip_comments = strip;
    }
    pub fn strip_htmltags(&mut self, tags: Vec<String>) {
        self.strip_htmltags = tags;
    }
    pub fn remove_div(&mut self, enable: bool) {
        self.remove_div = enable;
    }
    pub fn set_class_override(&mut self, kind: &str, class: &str) -> bool {
        self.class_overrides
            .insert(kind.to_string(), class.to_string());
        true
    }

    pub fn get_cache_filename(&self, url: &str) -> String {
        let mut key = url.to_string();
        if self.force_feed {
            key.push_str("#force_feed");
        }
        wprs_php::functions::md5_hex(key.as_bytes())
    }

    pub fn init(&mut self) -> bool {
        let Some(raw) = self.raw_data.clone() else {
            self.error = Some("No raw data or feed URL provided".to_string());
            return false;
        };
        self.error = None;
        self.items.clear();

        if raw.contains("<rss") {
            self.feed_type = TYPE_RSS_20;
            let channel = extract_between(&raw, "<channel>", "</channel>").unwrap_or(&raw);
            let before_items = channel.split("<item").next().unwrap_or(channel);
            self.title = extract_tag_text(before_items, "title");
            self.description = extract_tag_text(before_items, "description");
            self.link = extract_tag_text(before_items, "link");
            self.language = extract_tag_text(before_items, "language");
            self.copyright = extract_tag_text(before_items, "copyright");
            if let Some(img) = extract_between(before_items, "<image>", "</image>") {
                self.image_title = extract_tag_text(img, "title");
                self.image_link = extract_tag_text(img, "link");
                self.image_url = extract_tag_text(img, "url");
                self.image_width = extract_tag_text(img, "width").and_then(|s| s.parse().ok());
                self.image_height = extract_tag_text(img, "height").and_then(|s| s.parse().ok());
            }
            for part in channel.split("<item").skip(1) {
                let body = part.split_once('>').map(|(_, r)| r).unwrap_or(part);
                let item_xml = body.split("</item>").next().unwrap_or(body);
                let item = SimplePieItem {
                    title: extract_tag_text(item_xml, "title").unwrap_or_default(),
                    link: extract_tag_text(item_xml, "link").unwrap_or_default(),
                    description: extract_tag_text(item_xml, "description").unwrap_or_default(),
                    date: extract_tag_text(item_xml, "pubDate").unwrap_or_default(),
                    timestamp: 0,
                    author: extract_tag_text(item_xml, "author").unwrap_or_default(),
                    categories: extract_all_tag_texts(item_xml, "category"),
                    guid: extract_tag_text(item_xml, "guid").unwrap_or_default(),
                };
                self.items.push(item);
            }
            return true;
        }

        if raw.contains("<feed") {
            self.feed_type = TYPE_ATOM_10;
            let before_entries = raw.split("<entry").next().unwrap_or(&raw);
            self.title = extract_tag_text(before_entries, "title");
            self.description = extract_tag_text(before_entries, "subtitle");
            self.link = extract_link_href(before_entries);
            self.copyright = extract_tag_text(before_entries, "rights");
            for part in raw.split("<entry").skip(1) {
                let body = part.split_once('>').map(|(_, r)| r).unwrap_or(part);
                let entry_xml = body.split("</entry>").next().unwrap_or(body);
                let item = SimplePieItem {
                    title: extract_tag_text(entry_xml, "title").unwrap_or_default(),
                    link: extract_link_href(entry_xml).unwrap_or_default(),
                    description: extract_tag_text(entry_xml, "summary")
                        .or_else(|| extract_tag_text(entry_xml, "content"))
                        .unwrap_or_default(),
                    date: extract_tag_text(entry_xml, "updated").unwrap_or_default(),
                    timestamp: 0,
                    author: extract_tag_text(entry_xml, "name").unwrap_or_default(),
                    categories: Vec::new(),
                    guid: extract_tag_text(entry_xml, "id").unwrap_or_default(),
                };
                self.items.push(item);
            }
            return true;
        }

        self.feed_type = TYPE_NONE;
        self.error =
            Some("This XML document is invalid, likely due to invalid characters.".to_string());
        false
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
    pub fn status_code(&self) -> u16 {
        self.status_code
    }
    pub fn get_type(&self) -> u32 {
        self.feed_type
    }
    pub fn get_encoding(&self) -> &str {
        &self.output_encoding
    }
    pub fn get_raw_data(&self) -> Option<&str> {
        self.raw_data.as_deref()
    }
    pub fn get_title(&self) -> Option<&str> {
        self.title.as_deref()
    }
    pub fn get_description(&self) -> Option<&str> {
        self.description.as_deref()
    }
    pub fn get_link(&self) -> Option<&str> {
        self.link.as_deref()
    }
    pub fn get_permalink(&self) -> Option<&str> {
        self.get_link()
    }
    pub fn get_language(&self) -> Option<&str> {
        self.language.as_deref()
    }
    pub fn get_copyright(&self) -> Option<&str> {
        self.copyright.as_deref()
    }
    pub fn get_image_title(&self) -> Option<&str> {
        self.image_title.as_deref()
    }
    pub fn get_image_link(&self) -> Option<&str> {
        self.image_link.as_deref()
    }
    pub fn get_image_url(&self) -> Option<&str> {
        self.image_url.as_deref()
    }
    pub fn get_image_width(&self) -> Option<u32> {
        self.image_width
    }
    pub fn get_image_height(&self) -> Option<u32> {
        self.image_height
    }
    pub fn get_item_quantity(&self, max: usize) -> usize {
        if max == 0 {
            self.items.len()
        } else {
            self.items.len().min(max)
        }
    }
    pub fn get_items(&self, start: usize, end: usize) -> Vec<SimplePieItem> {
        if start >= self.items.len() {
            return Vec::new();
        }
        if end == 0 {
            self.items[start..].to_vec()
        } else {
            let stop = (start + end).min(self.items.len());
            self.items[start..stop].to_vec()
        }
    }
    pub fn get_item(&self, key: usize) -> Option<&SimplePieItem> {
        self.items.get(key)
    }
    pub fn subscribe_url(&self) -> Option<&str> {
        self.feed_url.as_deref()
    }
    pub fn sort_items(a: &SimplePieItem, b: &SimplePieItem) -> std::cmp::Ordering {
        b.timestamp.cmp(&a.timestamp)
    }
    pub fn merge_items(
        feeds: &[&SimplePieFeed],
        start: usize,
        end: usize,
        limit: usize,
    ) -> Vec<SimplePieItem> {
        let mut all = Vec::new();
        for f in feeds {
            let take = if limit == 0 {
                f.items.len()
            } else {
                limit.min(f.items.len())
            };
            all.extend(f.items[..take].iter().cloned());
        }
        if start >= all.len() {
            return Vec::new();
        }
        if end == 0 {
            all[start..].to_vec()
        } else {
            let stop = (start + end).min(all.len());
            all[start..stop].to_vec()
        }
    }
}

fn extract_between<'a>(haystack: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = haystack.find(open)? + open.len();
    let end = haystack[start..].find(close)? + start;
    Some(&haystack[start..end])
}

fn extract_tag_text(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let idx = xml.find(&open)?;
    let after_open = &xml[idx + open.len()..];
    let gt = after_open.find('>')?;
    let body = &after_open[gt + 1..];
    let end = body.find(&close)?;
    let raw = body[..end].trim();
    let unescaped = if let Some(inner) = raw
        .strip_prefix("<![CDATA[")
        .and_then(|s| s.strip_suffix("]]>"))
    {
        inner
    } else {
        raw
    };
    Some(unescaped.trim().to_string())
}

fn extract_all_tag_texts(xml: &str, tag: &str) -> Vec<String> {
    let mut out = Vec::new();
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut rest = xml;
    while let Some(idx) = rest.find(&open) {
        let after = &rest[idx + open.len()..];
        let Some(gt) = after.find('>') else {
            break;
        };
        let body = &after[gt + 1..];
        let Some(end) = body.find(&close) else {
            break;
        };
        out.push(body[..end].trim().to_string());
        rest = &body[end + close.len()..];
    }
    out
}

fn extract_link_href(xml: &str) -> Option<String> {
    let idx = xml.find("<link")?;
    let rest = &xml[idx..];
    let end = rest.find('>')?;
    let tag = &rest[..end];
    let h = tag.find("href=")?;
    let after = &tag[h + 5..];
    let quote = after.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let inner = &after[1..];
    let q2 = inner.find(quote)?;
    Some(inner[..q2].to_string())
}
