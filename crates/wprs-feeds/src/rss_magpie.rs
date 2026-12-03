//! Port of `wp-includes/rss.php` (deprecated MagpieRSS 0.51, `RSSCache`, and feed helpers).

use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use std::collections::BTreeMap;
use wprs_hooks::{HookContext, do_action};
use wprs_options::transients::{self, TransientContext};
use wprs_php::{Value, functions::md5_hex, php_serialize, php_unserialize};

pub const RSS: &str = "RSS";
pub const ATOM: &str = "Atom";

const CONTENT_CONSTRUCTS: &[&str] = &[
    "content",
    "summary",
    "info",
    "title",
    "tagline",
    "copyright",
];

/// A field in a `MagpieRSS` channel/item/textinput/image map: either a plain string or a
/// namespace-grouped map of strings (`$item[$ns][$el]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MagpieField {
    Text(String),
    Ns(BTreeMap<String, String>),
}

impl MagpieField {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Text(s) => Some(s),
            Self::Ns(_) => None,
        }
    }
}

/// Rust port of `MagpieRSS` (`wp-includes/rss.php`).
#[derive(Debug, Clone, Default)]
pub struct MagpieRss {
    pub current_item: BTreeMap<String, MagpieField>,
    pub items: Vec<BTreeMap<String, MagpieField>>,
    pub channel: BTreeMap<String, MagpieField>,
    pub textinput: BTreeMap<String, MagpieField>,
    pub image: BTreeMap<String, MagpieField>,
    pub feed_type: Option<String>,
    pub feed_version: Option<String>,
    pub stack: Vec<String>,
    pub inchannel: bool,
    pub initem: bool,
    pub incontent: Option<String>,
    pub intextinput: bool,
    pub inimage: bool,
    pub current_field: String,
    pub current_namespace: Option<String>,
    pub error_msg: Option<String>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub from_cache: bool,
}

impl MagpieRss {
    /// `MagpieRSS::__construct( $source )` / PHP4 `MagpieRSS::MagpieRSS()`.
    pub fn parse(source: &str) -> Self {
        let mut rss = Self::default();
        rss.parse_xml(source);
        rss.normalize();
        rss
    }

    fn parse_xml(&mut self, xml: &str) {
        let bytes = xml.as_bytes();
        let len = bytes.len();
        let mut i = 0usize;

        while i < len {
            if bytes[i] == b'<' {
                if xml[i..].starts_with("<!--") {
                    if let Some(end) = xml[i + 4..].find("-->") {
                        i = i + 4 + end + 3;
                        continue;
                    }
                    self.error("Unclosed comment");
                    return;
                }
                if xml[i..].starts_with("<![CDATA[") {
                    if let Some(end) = xml[i + 9..].find("]]>") {
                        let data = &xml[i + 9..i + 9 + end];
                        self.feed_cdata(data);
                        i = i + 9 + end + 3;
                        continue;
                    }
                    self.error("Unclosed CDATA");
                    return;
                }
                if xml[i..].starts_with("<?") {
                    if let Some(end) = xml[i + 2..].find("?>") {
                        i = i + 2 + end + 2;
                        continue;
                    }
                    self.error("Unclosed processing instruction");
                    return;
                }
                if xml[i..].starts_with("<!") {
                    if let Some(end) = xml[i + 2..].find('>') {
                        i = i + 2 + end + 1;
                        continue;
                    }
                    return;
                }

                let Some(gt) = xml[i + 1..].find('>') else {
                    self.error("Unclosed tag");
                    return;
                };
                let inner = &xml[i + 1..i + 1 + gt];
                i = i + 1 + gt + 1;

                if let Some(closing) = inner.strip_prefix('/') {
                    let tag = closing.trim();
                    self.feed_end_element(tag);
                } else {
                    let self_closing = inner.ends_with('/');
                    let body = if self_closing {
                        inner[..inner.len() - 1].trim()
                    } else {
                        inner.trim()
                    };
                    let (name, attrs) = parse_xml_tag(body);
                    if !name.is_empty() {
                        self.feed_start_element(&name, attrs);
                        if self_closing {
                            self.feed_end_element(&name);
                        }
                    }
                }
            } else {
                let next_lt = xml[i..].find('<').map_or(len, |off| i + off);
                let text = unescape_xml(&xml[i..next_lt]);
                self.feed_cdata(&text);
                i = next_lt;
            }
        }
    }

    /// `MagpieRSS::feed_start_element( $p, $element, &$attrs )`
    pub fn feed_start_element(&mut self, element: &str, raw_attrs: Vec<(String, String)>) {
        let element = element.to_ascii_lowercase();
        let mut el = element.clone();
        let mut attrs: Vec<(String, String)> = raw_attrs
            .into_iter()
            .map(|(k, v)| (k.to_ascii_lowercase(), v))
            .collect();

        let mut ns: Option<String> = None;
        if let Some(colon) = element.find(':')
            && colon > 0
        {
            ns = Some(element[..colon].to_string());
            el = element[colon + 1..].to_string();
        }
        if let Some(ref ns_s) = ns
            && ns_s != "rdf"
        {
            self.current_namespace = Some(ns_s.clone());
        }

        let attr_get = |attrs: &[(String, String)], key: &str| -> Option<String> {
            attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
        };

        if self.feed_type.is_none() {
            if el == "rdf" {
                self.feed_type = Some(RSS.to_string());
                self.feed_version = Some("1.0".to_string());
            } else if el == "rss" {
                self.feed_type = Some(RSS.to_string());
                self.feed_version = attr_get(&attrs, "version");
            } else if el == "feed" {
                self.feed_type = Some(ATOM.to_string());
                self.feed_version = attr_get(&attrs, "version");
                self.inchannel = true;
            }
            return;
        }

        if el == "channel" {
            self.inchannel = true;
        } else if el == "item" || el == "entry" {
            self.initem = true;
            if let Some(about) = attr_get(&attrs, "rdf:about") {
                self.current_item
                    .insert("about".to_string(), MagpieField::Text(about));
            }
        } else if self.feed_type.as_deref() == Some(RSS)
            && self.current_namespace.is_none()
            && el == "textinput"
        {
            self.intextinput = true;
        } else if self.feed_type.as_deref() == Some(RSS)
            && self.current_namespace.is_none()
            && el == "image"
        {
            self.inimage = true;
        } else if self.feed_type.as_deref() == Some(ATOM)
            && CONTENT_CONSTRUCTS.contains(&el.as_str())
        {
            if el == "content" {
                el = "atom_content".to_string();
            }
            self.incontent = Some(el);
        } else if self.feed_type.as_deref() == Some(ATOM) && self.incontent.is_some() {
            let attrs_str = attrs
                .drain(..)
                .map(|(k, v)| Self::map_attrs(&k, &v))
                .collect::<Vec<_>>()
                .join(" ");
            self.append_content(&format!("<{element} {attrs_str}>"));
            self.stack.insert(0, el);
        } else if self.feed_type.as_deref() == Some(ATOM) && el == "link" {
            let rel = attr_get(&attrs, "rel").unwrap_or_default();
            let link_el = if rel == "alternate" {
                "link".to_string()
            } else {
                format!("link_{rel}")
            };
            let href = attr_get(&attrs, "href").unwrap_or_default();
            self.append(&link_el, &href);
        } else {
            self.stack.insert(0, el);
        }
    }

    /// `MagpieRSS::feed_cdata( $p, $text )`
    pub fn feed_cdata(&mut self, text: &str) {
        if self.feed_type.as_deref() == Some(ATOM) && self.incontent.is_some() {
            self.append_content(text);
        } else {
            let current_el: String = self
                .stack
                .iter()
                .rev()
                .cloned()
                .collect::<Vec<_>>()
                .join("_");
            self.append(&current_el, text);
        }
    }

    /// `MagpieRSS::feed_end_element( $p, $el )`
    pub fn feed_end_element(&mut self, el: &str) {
        let el = el.to_ascii_lowercase();
        if el == "item" || el == "entry" {
            let item = std::mem::take(&mut self.current_item);
            self.items.push(item);
            self.initem = false;
        } else if self.feed_type.as_deref() == Some(RSS)
            && self.current_namespace.is_none()
            && el == "textinput"
        {
            self.intextinput = false;
        } else if self.feed_type.as_deref() == Some(RSS)
            && self.current_namespace.is_none()
            && el == "image"
        {
            self.inimage = false;
        } else if self.feed_type.as_deref() == Some(ATOM)
            && CONTENT_CONSTRUCTS.contains(&el.as_str())
        {
            self.incontent = None;
        } else if el == "channel" || el == "feed" {
            self.inchannel = false;
        } else if self.feed_type.as_deref() == Some(ATOM) && self.incontent.is_some() {
            if self.stack.first().map(String::as_str) == Some(el.as_str()) {
                self.append_content(&format!("</{el}>"));
            } else {
                self.append_content(&format!("<{el} />"));
            }
            if !self.stack.is_empty() {
                self.stack.remove(0);
            }
        } else if !self.stack.is_empty() {
            self.stack.remove(0);
        }
        self.current_namespace = None;
    }

    /// `MagpieRSS::concat( &$str1, $str2 = "" )`
    pub fn concat(str1: &mut String, str2: &str) {
        str1.push_str(str2);
    }

    /// `MagpieRSS::append_content( $text )`
    pub fn append_content(&mut self, text: &str) {
        let Some(field) = self.incontent.clone() else {
            return;
        };
        if self.initem {
            append_text(&mut self.current_item, &field, text);
        } else if self.inchannel {
            append_text(&mut self.channel, &field, text);
        }
    }

    /// `MagpieRSS::append( $el, $text )`
    pub fn append(&mut self, el: &str, text: &str) {
        if el.is_empty() || el == "0" {
            return;
        }
        if let Some(ns) = self.current_namespace.clone() {
            if self.initem {
                append_ns(&mut self.current_item, &ns, el, text);
            } else if self.inchannel {
                append_ns(&mut self.channel, &ns, el, text);
            } else if self.intextinput {
                append_ns(&mut self.textinput, &ns, el, text);
            } else if self.inimage {
                append_ns(&mut self.image, &ns, el, text);
            }
        } else if self.initem {
            append_text(&mut self.current_item, el, text);
        } else if self.intextinput {
            append_text(&mut self.textinput, el, text);
        } else if self.inimage {
            append_text(&mut self.image, el, text);
        } else if self.inchannel {
            append_text(&mut self.channel, el, text);
        }
    }

    /// `MagpieRSS::normalize()`
    pub fn normalize(&mut self) {
        if self.is_atom().is_some() {
            if let Some(tagline) = self.channel.get("tagline").cloned() {
                self.channel.insert("description".to_string(), tagline);
            }
            for item in &mut self.items {
                if let Some(summary) = item.get("summary").cloned() {
                    item.insert("description".to_string(), summary);
                }
                if let Some(MagpieField::Text(ac)) = item.get("atom_content").cloned() {
                    append_ns(item, "content", "encoded", &ac);
                }
            }
        } else if self.is_rss().is_some() {
            if let Some(desc) = self.channel.get("description").cloned() {
                self.channel.insert("tagline".to_string(), desc);
            }
            for item in &mut self.items {
                if let Some(desc) = item.get("description").cloned() {
                    item.insert("summary".to_string(), desc);
                }
                if let Some(MagpieField::Ns(map)) = item.get("content")
                    && let Some(enc) = map.get("encoded").cloned()
                {
                    item.insert("atom_content".to_string(), MagpieField::Text(enc));
                }
            }
        }
    }

    /// `MagpieRSS::is_rss()`
    pub fn is_rss(&self) -> Option<&str> {
        if self.feed_type.as_deref() == Some(RSS) {
            self.feed_version.as_deref()
        } else {
            None
        }
    }

    /// `MagpieRSS::is_atom()`
    pub fn is_atom(&self) -> Option<&str> {
        if self.feed_type.as_deref() == Some(ATOM) {
            self.feed_version.as_deref()
        } else {
            None
        }
    }

    /// `MagpieRSS::map_attrs( $k, $v )`
    pub fn map_attrs(k: &str, v: &str) -> String {
        format!("{k}=\"{v}\"")
    }

    /// `MagpieRSS::error( $errormsg, $lvl = E_USER_WARNING )`
    pub fn error(&mut self, errormsg: &str) {
        self.error_msg = Some(errormsg.to_string());
    }
}

fn append_text(map: &mut BTreeMap<String, MagpieField>, key: &str, text: &str) {
    match map.get_mut(key) {
        Some(MagpieField::Text(s)) => MagpieRss::concat(s, text),
        _ => {
            map.insert(key.to_string(), MagpieField::Text(text.to_string()));
        }
    }
}

fn append_ns(map: &mut BTreeMap<String, MagpieField>, ns: &str, el: &str, text: &str) {
    match map.get_mut(ns) {
        Some(MagpieField::Ns(inner)) => {
            inner
                .entry(el.to_string())
                .and_modify(|s| MagpieRss::concat(s, text))
                .or_insert_with(|| text.to_string());
        }
        _ => {
            let mut inner = BTreeMap::new();
            inner.insert(el.to_string(), text.to_string());
            map.insert(ns.to_string(), MagpieField::Ns(inner));
        }
    }
}

/// Rust port of `RSSCache` (`wp-includes/rss.php`).
#[derive(Debug, Clone)]
pub struct RssCache {
    pub base_cache: String,
    pub max_age: i64,
    pub error: String,
}

impl RssCache {
    /// `RSSCache::__construct( $base = '', $age = '' )` / PHP4 `RSSCache::RSSCache()`.
    pub fn new(base: &str, age: Option<i64>) -> Self {
        Self {
            base_cache: if base.is_empty() {
                "wp-content/cache".to_string()
            } else {
                base.to_string()
            },
            max_age: age.filter(|&a| a != 0).unwrap_or(43200),
            error: String::new(),
        }
    }

    /// `RSSCache::set( $url, $rss )`
    pub fn set<C: TransientContext>(
        &self,
        ctx: &mut C,
        url: &str,
        rss: Value,
    ) -> Result<String, String> {
        let cache_option = format!("rss_{}", self.file_name(url));
        transients::set(ctx, &cache_option, rss, &Value::Int(self.max_age))
            .map_err(|e| format!("{e:?}"))?;
        Ok(cache_option)
    }

    /// `RSSCache::get( $url )`
    pub fn get<C: TransientContext>(
        &mut self,
        ctx: &mut C,
        url: &str,
    ) -> Result<Option<Value>, String> {
        self.error.clear();
        let cache_option = format!("rss_{}", self.file_name(url));
        let val = transients::get(ctx, &cache_option).map_err(|e| format!("{e:?}"))?;
        if matches!(val, Value::Bool(false)) {
            self.debug(&format!(
                "Cache does not contain: {url} (cache option: {cache_option})"
            ));
            return Ok(None);
        }
        Ok(Some(val))
    }

    /// `RSSCache::check_cache( $url )`
    pub fn check_cache<C: TransientContext>(
        &mut self,
        ctx: &mut C,
        url: &str,
    ) -> Result<&'static str, String> {
        self.error.clear();
        let cache_option = format!("rss_{}", self.file_name(url));
        let val = transients::get(ctx, &cache_option).map_err(|e| format!("{e:?}"))?;
        if val.to_bool() { Ok("HIT") } else { Ok("MISS") }
    }

    /// `RSSCache::serialize( $rss )`
    pub fn serialize(&self, rss: &Value) -> Result<Vec<u8>, String> {
        php_serialize(rss).map_err(|e| format!("{e:?}"))
    }

    /// `RSSCache::unserialize( $data )`
    pub fn unserialize(&self, data: &[u8]) -> Result<Value, String> {
        php_unserialize(data).map_err(|e| format!("{e:?}"))
    }

    /// `RSSCache::file_name( $url )`
    pub fn file_name(&self, url: &str) -> String {
        md5_hex(url.as_bytes())
    }

    /// `RSSCache::error( $errormsg, $lvl = E_USER_WARNING )`
    pub fn error(&mut self, errormsg: &str) {
        self.error = errormsg.to_string();
    }

    /// `RSSCache::debug( $debugmsg, $lvl = E_USER_NOTICE )`
    pub fn debug(&mut self, _debugmsg: &str) {
        // Only logs when MAGPIE_DEBUG is truthy (default 0).
    }
}

/// Snoopy-style response object returned by `_fetch_remote_file()`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RssRemoteResponse {
    pub status: i64,
    pub response_code: i64,
    pub headers: Vec<String>,
    pub results: String,
    pub error: Option<String>,
}

/// `do_action( 'load_feed_engine' )` fired when `wp-includes/rss.php` loads.
pub fn fire_load_feed_engine<C: HookContext>(ctx: &mut C) {
    do_action(ctx, "load_feed_engine", &[]);
}

/// `is_info( $sc )`
pub fn is_info(sc: i64) -> bool {
    (100..200).contains(&sc)
}

/// `is_success( $sc )`
pub fn is_success(sc: i64) -> bool {
    (200..300).contains(&sc)
}

/// `is_redirect( $sc )`
pub fn is_redirect(sc: i64) -> bool {
    (300..400).contains(&sc)
}

/// `is_error( $sc )`
pub fn is_error(sc: i64) -> bool {
    (400..600).contains(&sc)
}

/// `is_client_error( $sc )`
pub fn is_client_error(sc: i64) -> bool {
    (400..500).contains(&sc)
}

/// `is_server_error( $sc )`
pub fn is_server_error(sc: i64) -> bool {
    (500..600).contains(&sc)
}

/// `_response_to_rss( $resp )`
pub fn response_to_rss(resp: &RssRemoteResponse) -> Option<MagpieRss> {
    let mut rss = MagpieRss::parse(&resp.results);
    if rss.error_msg.is_some() {
        return None;
    }
    for h in &resp.headers {
        let (field, val) = match h.split_once(": ") {
            Some((f, v)) => (f, v),
            None => (h.as_str(), ""),
        };
        if field == "etag" {
            rss.etag = Some(val.to_string());
        }
        if field == "last-modified" {
            rss.last_modified = Some(val.to_string());
        }
    }
    Some(rss)
}

/// `_fetch_remote_file( $url, $headers = "" )` adapter taking a pre-fetched HTTP response.
pub fn fetch_remote_file_from_parts(
    status: i64,
    headers: Vec<(String, String)>,
    body: String,
    err: Option<String>,
) -> RssRemoteResponse {
    if let Some(msg) = err {
        return RssRemoteResponse {
            status: 500,
            response_code: 500,
            headers: Vec::new(),
            results: String::new(),
            error: Some(format!("{msg}\n")),
        };
    }
    let return_headers = headers
        .into_iter()
        .map(|(k, v)| format!("{k}: {v}"))
        .collect();
    RssRemoteResponse {
        status,
        response_code: status,
        headers: return_headers,
        results: body,
        error: None,
    }
}

/// `fetch_rss( $url )` given a fetcher closure returning `RssRemoteResponse`.
pub fn fetch_rss_with<F>(url: &str, fetch: F) -> Option<MagpieRss>
where
    F: FnOnce(&str) -> RssRemoteResponse,
{
    let resp = fetch(url);
    if is_success(resp.status) {
        response_to_rss(&resp)
    } else {
        None
    }
}

/// `wp_rss( $url, $num_items = -1 )` — renders `<ul><li>...</li></ul>` or error notice.
pub fn format_wp_rss(rss: Option<&MagpieRss>, num_items: i64) -> String {
    let Some(rss) = rss else {
        return "An error has occurred, which probably means the feed is down. Try again later."
            .to_string();
    };
    let mut out = String::from("<ul>");
    let slice = if num_items >= 0 {
        &rss.items[..rss.items.len().min(num_items as usize)]
    } else {
        &rss.items
    };
    for item in slice {
        let link = item.get("link").and_then(MagpieField::as_str).unwrap_or("");
        let desc = item
            .get("description")
            .and_then(MagpieField::as_str)
            .unwrap_or("");
        let title = item
            .get("title")
            .and_then(MagpieField::as_str)
            .unwrap_or("");
        let desc_clean = strip_simple_tags(desc);
        out.push_str(&format!(
            "<li><a href=\"{}\" title=\"{}\">{}</a></li>",
            esc_html_basic(link),
            esc_html_basic(&desc_clean),
            esc_html_basic(title),
        ));
    }
    out.push_str("</ul>");
    out
}

/// `get_rss( $url, $num_items = 5 )` — renders `<li>...</li>` items or `None` on failure.
pub fn format_get_rss(rss: Option<&MagpieRss>, num_items: usize) -> Option<String> {
    let rss = rss?;
    let mut out = String::new();
    for item in rss.items.iter().take(num_items) {
        let link = item.get("link").and_then(MagpieField::as_str).unwrap_or("");
        let desc = item
            .get("description")
            .and_then(MagpieField::as_str)
            .unwrap_or("");
        let title = item
            .get("title")
            .and_then(MagpieField::as_str)
            .unwrap_or("");
        out.push_str("<li>\n");
        out.push_str(&format!("<a href='{link}' title='{desc}'>"));
        out.push_str(&esc_html_basic(title));
        out.push_str("</a><br />\n</li>\n");
    }
    Some(out)
}

/// `parse_w3cdtf( $date_str )` (`wp-includes/rss.php` lines 843-883).
pub fn parse_w3cdtf(date_str: &str) -> i64 {
    // Pattern: /(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})(:(\d{2}))?(?:([-+])(\d{2}):?(\d{2})|(Z))?/
    let b = date_str.as_bytes();
    for start in 0..b.len() {
        if start + 16 > b.len() {
            break;
        }
        if b[start + 4] != b'-'
            || b[start + 7] != b'-'
            || b[start + 10] != b'T'
            || b[start + 13] != b':'
        {
            continue;
        }
        let Ok(year) = date_str[start..start + 4].parse::<i32>() else {
            continue;
        };
        let Ok(month) = date_str[start + 5..start + 7].parse::<u32>() else {
            continue;
        };
        let Ok(day) = date_str[start + 8..start + 10].parse::<u32>() else {
            continue;
        };
        let Ok(hours) = date_str[start + 11..start + 13].parse::<u32>() else {
            continue;
        };
        let Ok(minutes) = date_str[start + 14..start + 16].parse::<u32>() else {
            continue;
        };
        let mut pos = start + 16;
        let mut seconds = 0u32;
        if pos + 3 <= b.len()
            && b[pos] == b':'
            && let Ok(sec) = date_str[pos + 1..pos + 3].parse::<u32>()
        {
            seconds = sec;
            pos += 3;
        }

        let Some(date) = NaiveDate::from_ymd_opt(year, month, day) else {
            return -1;
        };
        let Some(time) = NaiveTime::from_hms_opt(hours, minutes, seconds) else {
            return -1;
        };
        let epoch = NaiveDateTime::new(date, time).and_utc().timestamp();

        let mut offset = 0i64;
        if pos < b.len() && b[pos] == b'Z' {
            // UTC
        } else if pos + 5 <= b.len() && (b[pos] == b'+' || b[pos] == b'-') {
            let sign = b[pos];
            if let Ok(tz_hour) = date_str[pos + 1..pos + 3].parse::<i64>() {
                let min_start = if pos + 3 < b.len() && b[pos + 3] == b':' {
                    pos + 4
                } else {
                    pos + 3
                };
                if min_start + 2 <= b.len()
                    && let Ok(tz_min) = date_str[min_start..min_start + 2].parse::<i64>()
                {
                    let mut offset_secs = (tz_hour * 60 + tz_min) * 60;
                    if sign == b'+' {
                        offset_secs = -offset_secs;
                    }
                    offset = offset_secs;
                }
            }
        }
        return epoch + offset;
    }
    -1
}

fn parse_xml_tag(body: &str) -> (String, Vec<(String, String)>) {
    let mut chars = body.chars().peekable();
    let mut name = String::new();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            break;
        }
        name.push(c);
        chars.next();
    }
    let mut attrs = Vec::new();
    loop {
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        if chars.peek().is_none() {
            break;
        }
        let mut k = String::new();
        while let Some(&c) = chars.peek() {
            if c == '=' || c.is_whitespace() {
                break;
            }
            k.push(c);
            chars.next();
        }
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        if chars.peek() != Some(&'=') {
            break;
        }
        chars.next();
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        let quote = match chars.peek().copied() {
            Some(q @ ('"' | '\'')) => {
                chars.next();
                q
            }
            _ => break,
        };
        let mut v = String::new();
        for c in chars.by_ref() {
            if c == quote {
                break;
            }
            v.push(c);
        }
        if !k.is_empty() {
            attrs.push((k, unescape_xml(&v)));
        }
    }
    (name, attrs)
}

fn unescape_xml(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn strip_simple_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

fn esc_html_basic(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#039;")
}
