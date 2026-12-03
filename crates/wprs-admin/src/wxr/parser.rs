//! WXR 1.0/1.1/1.2 XML parser, matching `WXR_Parser_SimpleXML` in the
//! WordPress Importer plugin (`wordpress-importer/parsers/class-wxr-parser-simplexml.php`).
//!
//! Rejects `<!DOCTYPE` declarations (XXE safety, matching `isset($dom->doctype)`),
//! normalizes XML 1.0 line endings (`\r\n` and `\r` -> `\n`), resolves scoped XML
//! namespaces, decodes XML character and predefined entity references, and casts
//! integer fields using PHP's integer coercion (`wprs_php::Value::to_int`).

use serde::Serialize;
use std::fmt;
use wprs_php::Value;

/// Insertion-ordered map backed by a `Vec`, preserving PHP associative array order
/// without adding a workspace dependency.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OrderMap<V>(Vec<(String, V)>);

impl<V> OrderMap<V> {
    pub fn new() -> Self {
        Self(Vec::new())
    }

    pub fn insert(&mut self, key: String, value: V) {
        if let Some((_, slot)) = self.0.iter_mut().find(|(k, _)| *k == key) {
            *slot = value;
        } else {
            self.0.push((key, value));
        }
    }

    pub fn get(&self, key: &str) -> Option<&V> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> std::slice::Iter<'_, (String, V)> {
        self.0.iter()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.0.len()
    }
}

impl<V> std::ops::Index<&str> for OrderMap<V> {
    type Output = V;
    fn index(&self, key: &str) -> &Self::Output {
        self.get(key).expect("key not found in OrderMap")
    }
}

impl<V: Serialize> Serialize for OrderMap<V> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::{SerializeMap, SerializeSeq};
        // Match PHP `json_encode`: an empty PHP array serializes as `[]`,
        // while a non-empty string-keyed array serializes as `{...}`.
        if self.0.is_empty() {
            let seq = serializer.serialize_seq(Some(0))?;
            return seq.end();
        }
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (k, v) in &self.0 {
            map.serialize_entry(k, v)?;
        }
        map.end()
    }
}

const DC_NS: &str = "http://purl.org/dc/elements/1.1/";
const CONTENT_NS: &str = "http://purl.org/rss/1.0/modules/content/";
const DEFAULT_WP_NS: &str = "http://wordpress.org/export/1.1/";
const DEFAULT_EXCERPT_NS: &str = "http://wordpress.org/export/1.1/excerpt/";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WxrParseError {
    /// Equivalent to `WP_Error('SimpleXML_parse_error', ...)`.
    SimpleXmlError(String),
    /// Equivalent to `WP_Error('WXR_parse_error', ...)`.
    InvalidWxrVersion(String),
}

impl WxrParseError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::SimpleXmlError(_) => "SimpleXML_parse_error",
            Self::InvalidWxrVersion(_) => "WXR_parse_error",
        }
    }

    pub fn message(&self) -> &str {
        match self {
            Self::SimpleXmlError(msg) | Self::InvalidWxrVersion(msg) => msg,
        }
    }
}

impl fmt::Display for WxrParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SimpleXmlError(msg) => write!(f, "SimpleXML_parse_error: {msg}"),
            Self::InvalidWxrVersion(msg) => write!(f, "WXR_parse_error: {msg}"),
        }
    }
}

impl std::error::Error for WxrParseError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WxrDocument {
    pub authors: OrderMap<WxrAuthor>,
    pub posts: Vec<WxrPost>,
    pub categories: Vec<WxrCategory>,
    pub tags: Vec<WxrTag>,
    pub terms: Vec<WxrTerm>,
    pub base_url: String,
    pub base_blog_url: String,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WxrAuthor {
    pub author_id: i64,
    pub author_login: String,
    pub author_email: String,
    pub author_display_name: String,
    pub author_first_name: String,
    pub author_last_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WxrMeta {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WxrCategory {
    pub term_id: i64,
    pub category_nicename: String,
    pub category_parent: String,
    pub cat_name: String,
    pub category_description: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub termmeta: Vec<WxrMeta>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WxrTag {
    pub term_id: i64,
    pub tag_slug: String,
    pub tag_name: String,
    pub tag_description: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub termmeta: Vec<WxrMeta>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WxrTerm {
    pub term_id: i64,
    pub term_taxonomy: String,
    pub slug: String,
    pub term_parent: String,
    pub term_name: String,
    pub term_description: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub termmeta: Vec<WxrMeta>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WxrPostTerm {
    pub name: String,
    pub slug: String,
    pub domain: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WxrComment {
    pub comment_id: i64,
    pub comment_author: String,
    pub comment_author_email: String,
    #[serde(rename = "comment_author_IP")]
    pub comment_author_ip: String,
    pub comment_author_url: String,
    pub comment_date: String,
    pub comment_date_gmt: String,
    pub comment_content: String,
    pub comment_approved: String,
    pub comment_type: String,
    pub comment_parent: String,
    pub comment_user_id: i64,
    pub commentmeta: Vec<WxrMeta>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WxrPost {
    pub post_title: String,
    pub guid: String,
    pub post_author: String,
    pub post_content: String,
    pub post_excerpt: String,
    pub post_id: i64,
    pub post_date: String,
    pub post_date_gmt: String,
    pub comment_status: String,
    pub ping_status: String,
    pub post_name: String,
    pub status: String,
    pub post_parent: i64,
    pub menu_order: i64,
    pub post_type: String,
    pub post_password: String,
    pub is_sticky: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachment_url: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub terms: Vec<WxrPostTerm>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub postmeta: Vec<WxrMeta>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub comments: Vec<WxrComment>,
}

/// Parse WXR XML bytes, matching `WXR_Parser_SimpleXML::parse()`.
pub fn parse_wxr(input: &[u8]) -> Result<WxrDocument, WxrParseError> {
    let text = std::str::from_utf8(input)
        .map_err(|e| WxrParseError::SimpleXmlError(format!("invalid UTF-8: {e}")))?;
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    // XML 1.0 §2.11: normalize CRLF and standalone CR to LF.
    let normalized = normalize_line_endings(text);
    let doc = parse_xml_document(&normalized)?;

    // Root namespaces (`$xml->getDocNamespaces()`).
    let root = &doc.root;
    let wp_ns = root
        .doc_namespaces
        .get("wp")
        .map(String::as_str)
        .unwrap_or(DEFAULT_WP_NS);
    let excerpt_ns = root
        .doc_namespaces
        .get("excerpt")
        .map(String::as_str)
        .unwrap_or(DEFAULT_EXCERPT_NS);

    // XPath `/rss/channel/...` requires the root element to be `rss` in no namespace
    // (or matching local name `rss` with empty ns).
    let channels: Vec<&XmlElement> = if root.ns.is_empty() && root.local == "rss" {
        root.children_named("", "channel").collect()
    } else {
        Vec::new()
    };

    // `/rss/channel/wp:wxr_version`
    let mut wxr_version_val = None;
    for ch in &channels {
        if let Some(el) = ch.first_child(wp_ns, "wxr_version") {
            wxr_version_val = Some(el.text_content());
            break;
        }
    }
    let Some(raw_version) = wxr_version_val else {
        return Err(WxrParseError::InvalidWxrVersion(
            "This does not appear to be a WXR file, missing/invalid WXR version number".into(),
        ));
    };
    let version = php_trim(&raw_version).to_string();
    if !is_wxr_version(&version) {
        return Err(WxrParseError::InvalidWxrVersion(
            "This does not appear to be a WXR file, missing/invalid WXR version number".into(),
        ));
    }

    let base_url = channels
        .iter()
        .find_map(|ch| ch.first_child(wp_ns, "base_site_url"))
        .map(|el| php_trim(&el.text_content()).to_string())
        .unwrap_or_default();

    let base_blog_url = channels
        .iter()
        .find_map(|ch| ch.first_child(wp_ns, "base_blog_url"))
        .map(|el| php_trim(&el.text_content()).to_string())
        .unwrap_or_else(|| base_url.clone());

    let mut authors = OrderMap::new();
    let mut categories = Vec::new();
    let mut tags = Vec::new();
    let mut terms = Vec::new();

    for ch in &channels {
        for author_el in ch.children_named(wp_ns, "author") {
            let login = child_text(author_el, wp_ns, "author_login");
            let author = WxrAuthor {
                author_id: php_int(&child_text(author_el, wp_ns, "author_id")),
                author_login: login.clone(),
                author_email: child_text(author_el, wp_ns, "author_email"),
                author_display_name: child_text(author_el, wp_ns, "author_display_name"),
                author_first_name: child_text(author_el, wp_ns, "author_first_name"),
                author_last_name: child_text(author_el, wp_ns, "author_last_name"),
            };
            authors.insert(login, author);
        }

        for cat_el in ch.children_named(wp_ns, "category") {
            categories.push(WxrCategory {
                term_id: php_int(&child_text(cat_el, wp_ns, "term_id")),
                category_nicename: child_text(cat_el, wp_ns, "category_nicename"),
                category_parent: child_text(cat_el, wp_ns, "category_parent"),
                cat_name: child_text(cat_el, wp_ns, "cat_name"),
                category_description: child_text(cat_el, wp_ns, "category_description"),
                termmeta: extract_meta(cat_el, wp_ns, "termmeta"),
            });
        }

        for tag_el in ch.children_named(wp_ns, "tag") {
            tags.push(WxrTag {
                term_id: php_int(&child_text(tag_el, wp_ns, "term_id")),
                tag_slug: child_text(tag_el, wp_ns, "tag_slug"),
                tag_name: child_text(tag_el, wp_ns, "tag_name"),
                tag_description: child_text(tag_el, wp_ns, "tag_description"),
                termmeta: extract_meta(tag_el, wp_ns, "termmeta"),
            });
        }

        for term_el in ch.children_named(wp_ns, "term") {
            terms.push(WxrTerm {
                term_id: php_int(&child_text(term_el, wp_ns, "term_id")),
                term_taxonomy: child_text(term_el, wp_ns, "term_taxonomy"),
                slug: child_text(term_el, wp_ns, "term_slug"),
                term_parent: child_text(term_el, wp_ns, "term_parent"),
                term_name: child_text(term_el, wp_ns, "term_name"),
                term_description: child_text(term_el, wp_ns, "term_description"),
                termmeta: extract_meta(term_el, wp_ns, "termmeta"),
            });
        }
    }

    // `$xml->channel->item` iterates the first `<channel>` element's `<item>` children.
    let mut posts = Vec::new();
    if let Some(channel) = channels.first() {
        for item in channel.children_named("", "item") {
            let attachment_url = item
                .first_child(wp_ns, "attachment_url")
                .map(XmlElement::text_content);

            let mut item_terms = Vec::new();
            for cat in item.children_named("", "category") {
                if let Some(nicename) = cat.attr("", "nicename") {
                    item_terms.push(WxrPostTerm {
                        name: cat.text_content(),
                        slug: nicename.to_string(),
                        domain: cat.attr("", "domain").unwrap_or_default().to_string(),
                    });
                }
            }

            let postmeta = extract_meta(item, wp_ns, "postmeta");

            let mut comments = Vec::new();
            for comment in item.children_named(wp_ns, "comment") {
                comments.push(WxrComment {
                    comment_id: php_int(&child_text(comment, wp_ns, "comment_id")),
                    comment_author: child_text(comment, wp_ns, "comment_author"),
                    comment_author_email: child_text(comment, wp_ns, "comment_author_email"),
                    comment_author_ip: child_text(comment, wp_ns, "comment_author_IP"),
                    comment_author_url: child_text(comment, wp_ns, "comment_author_url"),
                    comment_date: child_text(comment, wp_ns, "comment_date"),
                    comment_date_gmt: child_text(comment, wp_ns, "comment_date_gmt"),
                    comment_content: child_text(comment, wp_ns, "comment_content"),
                    comment_approved: child_text(comment, wp_ns, "comment_approved"),
                    comment_type: child_text(comment, wp_ns, "comment_type"),
                    comment_parent: child_text(comment, wp_ns, "comment_parent"),
                    comment_user_id: php_int(&child_text(comment, wp_ns, "comment_user_id")),
                    commentmeta: extract_meta(comment, wp_ns, "commentmeta"),
                });
            }

            posts.push(WxrPost {
                post_title: child_text(item, "", "title"),
                guid: child_text(item, "", "guid"),
                post_author: child_text(item, DC_NS, "creator"),
                post_content: child_text(item, CONTENT_NS, "encoded"),
                post_excerpt: child_text(item, excerpt_ns, "encoded"),
                post_id: php_int(&child_text(item, wp_ns, "post_id")),
                post_date: child_text(item, wp_ns, "post_date"),
                post_date_gmt: child_text(item, wp_ns, "post_date_gmt"),
                comment_status: child_text(item, wp_ns, "comment_status"),
                ping_status: child_text(item, wp_ns, "ping_status"),
                post_name: child_text(item, wp_ns, "post_name"),
                status: child_text(item, wp_ns, "status"),
                post_parent: php_int(&child_text(item, wp_ns, "post_parent")),
                menu_order: php_int(&child_text(item, wp_ns, "menu_order")),
                post_type: child_text(item, wp_ns, "post_type"),
                post_password: child_text(item, wp_ns, "post_password"),
                is_sticky: php_int(&child_text(item, wp_ns, "is_sticky")),
                attachment_url,
                terms: item_terms,
                postmeta,
                comments,
            });
        }
    }

    Ok(WxrDocument {
        authors,
        posts,
        categories,
        tags,
        terms,
        base_url,
        base_blog_url,
        version,
    })
}

fn child_text(parent: &XmlElement, ns: &str, local: &str) -> String {
    parent
        .first_child(ns, local)
        .map(XmlElement::text_content)
        .unwrap_or_default()
}

fn extract_meta(parent: &XmlElement, wp_ns: &str, wrapper: &str) -> Vec<WxrMeta> {
    parent
        .children_named(wp_ns, wrapper)
        .map(|meta| WxrMeta {
            key: child_text(meta, wp_ns, "meta_key"),
            value: child_text(meta, wp_ns, "meta_value"),
        })
        .collect()
}

fn php_int(text: &str) -> i64 {
    Value::String(text.as_bytes().to_vec()).to_int()
}

fn php_trim(s: &str) -> &str {
    s.trim_matches([' ', '\t', '\n', '\r', '\0', '\x0B'])
}

/// `/^\d+\.\d+$/`
fn is_wxr_version(s: &str) -> bool {
    let Some((major, minor)) = s.split_once('.') else {
        return false;
    };
    !major.is_empty()
        && !minor.is_empty()
        && major.bytes().all(|b| b.is_ascii_digit())
        && minor.bytes().all(|b| b.is_ascii_digit())
}

fn normalize_line_endings(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(c);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Minimal, strict XML 1.0 + Namespaces DOM parser (pure Rust, no unsafe)
// ---------------------------------------------------------------------------

struct XmlDocument {
    root: XmlElement,
}

struct XmlElement {
    ns: String,
    local: String,
    attrs: Vec<(String, String, String)>, // (ns, local, value)
    children: Vec<XmlNode>,
    doc_namespaces: OrderMap<String>,
}

enum XmlNode {
    Element(XmlElement),
    Text(String),
}

impl XmlElement {
    fn first_child(&self, ns: &str, local: &str) -> Option<&XmlElement> {
        self.children_named(ns, local).next()
    }

    fn children_named<'a, 'b>(
        &'a self,
        ns: &'b str,
        local: &'b str,
    ) -> impl Iterator<Item = &'a XmlElement> + use<'a, 'b> {
        self.children.iter().filter_map(move |node| match node {
            XmlNode::Element(el) if el.ns == ns && el.local == local => Some(el),
            _ => None,
        })
    }

    fn attr(&self, ns: &str, local: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(a_ns, a_local, _)| a_ns == ns && a_local == local)
            .map(|(_, _, val)| val.as_str())
    }

    /// Direct text content of this element (SimpleXML `(string) $el` concatenates
    /// direct text/CDATA children, not descendant elements' text).
    fn text_content(&self) -> String {
        let mut out = String::new();
        for child in &self.children {
            if let XmlNode::Text(t) = child {
                out.push_str(t);
            }
        }
        out
    }
}

struct XmlParser<'a> {
    src: &'a str,
    pos: usize,
    ns_stack: Vec<OrderMap<String>>,
}

impl<'a> XmlParser<'a> {
    fn new(src: &'a str) -> Self {
        let mut base = OrderMap::new();
        base.insert("xml".into(), "http://www.w3.org/XML/1998/namespace".into());
        Self {
            src,
            pos: 0,
            ns_stack: vec![base],
        }
    }

    fn err(&self, msg: impl Into<String>) -> WxrParseError {
        WxrParseError::SimpleXmlError(format!("{} at byte {}", msg.into(), self.pos))
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.rest().bytes().next() {
            if matches!(b, b' ' | b'\t' | b'\n' | b'\r') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn parse_document(&mut self) -> Result<XmlDocument, WxrParseError> {
        self.skip_misc()?;
        if !self.rest().starts_with('<') {
            return Err(self.err("expected root element"));
        }
        let root = self.parse_element(0)?;
        self.skip_misc()?;
        if !self.rest().is_empty() {
            return Err(self.err("trailing content after root element"));
        }
        Ok(XmlDocument { root })
    }

    fn skip_misc(&mut self) -> Result<(), WxrParseError> {
        loop {
            self.skip_ws();
            if self.rest().starts_with("<!--") {
                self.skip_comment()?;
            } else if self.rest().starts_with("<?") {
                self.skip_pi()?;
            } else if self.rest().starts_with("<!DOCTYPE") {
                // Match `isset($dom->doctype)` rejection in WXR_Parser_SimpleXML.
                return Err(self.err("DOCTYPE declarations are not allowed"));
            } else {
                break;
            }
        }
        Ok(())
    }

    fn skip_comment(&mut self) -> Result<(), WxrParseError> {
        self.pos += 4; // "<!--"
        let Some(end) = self.rest().find("-->") else {
            return Err(self.err("unterminated XML comment"));
        };
        if self.rest()[..end].contains("--") {
            return Err(self.err("'--' is not allowed inside XML comments"));
        }
        self.pos += end + 3;
        Ok(())
    }

    fn skip_pi(&mut self) -> Result<(), WxrParseError> {
        self.pos += 2; // "<?"
        let Some(end) = self.rest().find("?>") else {
            return Err(self.err("unterminated processing instruction"));
        };
        self.pos += end + 2;
        Ok(())
    }

    fn parse_name(&mut self) -> Result<&'a str, WxrParseError> {
        let start = self.pos;
        let mut chars = self.rest().char_indices();
        let Some((_, first)) = chars.next() else {
            return Err(self.err("unexpected EOF while reading name"));
        };
        if !is_name_start(first) {
            return Err(self.err(format!("invalid XML name start character '{first}'")));
        }
        let mut end = first.len_utf8();
        for (idx, c) in chars {
            if is_name_char(c) {
                end = idx + c.len_utf8();
            } else {
                break;
            }
        }
        self.pos = start + end;
        Ok(&self.src[start..self.pos])
    }

    fn parse_element(&mut self, depth: usize) -> Result<XmlElement, WxrParseError> {
        if depth > 256 {
            return Err(self.err("XML element nesting exceeds depth limit"));
        }
        if !self.rest().starts_with('<') {
            return Err(self.err("expected '<'"));
        }
        self.pos += 1;
        let raw_name = self.parse_name()?;

        let mut raw_attrs: Vec<(&'a str, String)> = Vec::new();
        let mut scope = OrderMap::new();
        let self_closing;
        loop {
            let before_ws = self.pos;
            self.skip_ws();
            if self.rest().starts_with("/>") {
                self.pos += 2;
                self_closing = true;
                break;
            }
            if self.rest().starts_with('>') {
                self.pos += 1;
                self_closing = false;
                break;
            }
            if self.pos == before_ws {
                return Err(self.err("expected whitespace before attribute"));
            }
            let attr_name = self.parse_name()?;
            self.skip_ws();
            if !self.rest().starts_with('=') {
                return Err(self.err("expected '=' after attribute name"));
            }
            self.pos += 1;
            self.skip_ws();
            let quote = match self.rest().bytes().next() {
                Some(q @ (b'"' | b'\'')) => {
                    self.pos += 1;
                    q as char
                }
                _ => return Err(self.err("expected quoted attribute value")),
            };
            let Some(end) = self.rest().find(quote) else {
                return Err(self.err("unterminated attribute value"));
            };
            let raw_val = &self.rest()[..end];
            if raw_val.contains('<') {
                return Err(self.err("'<' is not allowed in attribute values"));
            }
            self.pos += end + 1;
            let val = decode_xml_text(raw_val, true)
                .map_err(|m| self.err(format!("invalid attribute value: {m}")))?;
            if attr_name == "xmlns" {
                scope.insert(String::new(), val);
            } else if let Some(prefix) = attr_name.strip_prefix("xmlns:") {
                if prefix.is_empty() || prefix.contains(':') {
                    return Err(self.err("invalid xmlns prefix"));
                }
                scope.insert(prefix.to_string(), val);
            } else {
                raw_attrs.push((attr_name, val));
            }
        }

        let doc_namespaces = scope.clone();
        self.ns_stack.push(scope);

        let (el_ns, el_local) = self.resolve_qname(raw_name, true)?;
        let mut attrs = Vec::with_capacity(raw_attrs.len());
        for (a_name, a_val) in raw_attrs {
            let (a_ns, a_local) = self.resolve_qname(a_name, false)?;
            if attrs.iter().any(|(n, l, _)| *n == a_ns && *l == a_local) {
                self.ns_stack.pop();
                return Err(self.err(format!("duplicate attribute '{a_name}'")));
            }
            attrs.push((a_ns, a_local, a_val));
        }

        let mut children = Vec::new();
        if !self_closing {
            loop {
                if self.rest().is_empty() {
                    self.ns_stack.pop();
                    return Err(self.err(format!("unclosed element <{raw_name}>")));
                }
                if self.rest().starts_with("</") {
                    self.pos += 2;
                    let close_name = self.parse_name()?;
                    self.skip_ws();
                    if !self.rest().starts_with('>') {
                        self.ns_stack.pop();
                        return Err(self.err("expected '>' in closing tag"));
                    }
                    self.pos += 1;
                    if close_name != raw_name {
                        self.ns_stack.pop();
                        return Err(self.err(format!(
                            "mismatched closing tag </{close_name}> for <{raw_name}>"
                        )));
                    }
                    break;
                } else if self.rest().starts_with("<![CDATA[") {
                    self.pos += 9;
                    let Some(end) = self.rest().find("]]>") else {
                        self.ns_stack.pop();
                        return Err(self.err("unterminated CDATA section"));
                    };
                    let text = &self.rest()[..end];
                    self.pos += end + 3;
                    children.push(XmlNode::Text(text.to_string()));
                } else if self.rest().starts_with("<!--") {
                    self.skip_comment()?;
                } else if self.rest().starts_with("<?") {
                    self.skip_pi()?;
                } else if self.rest().starts_with("<!") {
                    self.ns_stack.pop();
                    return Err(self.err("unexpected markup declaration inside element"));
                } else if self.rest().starts_with('<') {
                    let child = self.parse_element(depth + 1)?;
                    children.push(XmlNode::Element(child));
                } else {
                    let end = self.rest().find('<').unwrap_or(self.rest().len());
                    let raw_text = &self.rest()[..end];
                    if raw_text.contains("]]>") {
                        self.ns_stack.pop();
                        return Err(self.err("']]>' is not allowed in character data"));
                    }
                    self.pos += end;
                    let decoded = decode_xml_text(raw_text, false)
                        .map_err(|m| self.err(format!("invalid character data: {m}")))?;
                    children.push(XmlNode::Text(decoded));
                }
            }
        }

        self.ns_stack.pop();
        Ok(XmlElement {
            ns: el_ns,
            local: el_local,
            attrs,
            children,
            doc_namespaces,
        })
    }

    fn resolve_qname(
        &self,
        name: &str,
        use_default: bool,
    ) -> Result<(String, String), WxrParseError> {
        if let Some((prefix, local)) = name.split_once(':') {
            if prefix.is_empty() || local.is_empty() || local.contains(':') {
                return Err(self.err(format!("invalid QName '{name}'")));
            }
            for scope in self.ns_stack.iter().rev() {
                if let Some(uri) = scope.get(prefix) {
                    return Ok((uri.clone(), local.to_string()));
                }
            }
            // libxml2/DOMDocument raises a namespace warning but still keeps the
            // local name with empty namespace when a prefix is undeclared; however
            // in strict WXR documents namespaces are declared on `<rss>`.
            Ok((String::new(), local.to_string()))
        } else {
            let ns = if use_default {
                self.ns_stack
                    .iter()
                    .rev()
                    .find_map(|scope| scope.get(""))
                    .cloned()
                    .unwrap_or_default()
            } else {
                String::new()
            };
            Ok((ns, name.to_string()))
        }
    }
}

fn parse_xml_document(src: &str) -> Result<XmlDocument, WxrParseError> {
    XmlParser::new(src).parse_document()
}

fn decode_xml_text(raw: &str, in_attr: bool) -> Result<String, String> {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(amp) = rest.find('&') {
        push_normalized(&mut out, &rest[..amp], in_attr);
        rest = &rest[amp + 1..];
        let Some(semi) = rest.find(';') else {
            return Err("unterminated entity reference".into());
        };
        let entity = &rest[..semi];
        rest = &rest[semi + 1..];
        match entity {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ if entity.starts_with('#') => {
                let code = if let Some(hex) = entity.strip_prefix("#x") {
                    u32::from_str_radix(hex, 16)
                        .map_err(|_| format!("invalid hex char ref '&{entity};'"))?
                } else {
                    entity[1..]
                        .parse::<u32>()
                        .map_err(|_| format!("invalid decimal char ref '&{entity};'"))?
                };
                if !is_valid_xml_char(code) {
                    return Err(format!("disallowed XML character reference '&#{code};'"));
                }
                let ch = char::from_u32(code)
                    .ok_or_else(|| format!("invalid Unicode scalar value {code}"))?;
                out.push(ch);
            }
            _ => return Err(format!("unknown XML entity '&{entity};'")),
        }
    }
    push_normalized(&mut out, rest, in_attr);
    Ok(out)
}

fn push_normalized(out: &mut String, text: &str, in_attr: bool) {
    if !in_attr {
        out.push_str(text);
        return;
    }
    // XML 1.0 §3.3.3 attribute-value normalization: literal whitespace -> space.
    for c in text.chars() {
        if matches!(c, '\t' | '\n' | '\r') {
            out.push(' ');
        } else {
            out.push(c);
        }
    }
}

fn is_valid_xml_char(c: u32) -> bool {
    matches!(
        c,
        0x9 | 0xA | 0xD | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x10000..=0x10FFFF
    )
}

fn is_name_start(c: char) -> bool {
    c == ':'
        || c == '_'
        || c.is_ascii_alphabetic()
        || matches!(
            c as u32,
            0xC0..=0xD6
                | 0xD8..=0xF6
                | 0xF8..=0x2FF
                | 0x370..=0x37D
                | 0x37F..=0x1FFF
                | 0x200C..=0x200D
                | 0x2070..=0x218F
                | 0x2C00..=0x2FEF
                | 0x3001..=0xD7FF
                | 0xF900..=0xFDCF
                | 0xFDF0..=0xFFFD
                | 0x10000..=0xEFFFF
        )
}

fn is_name_char(c: char) -> bool {
    is_name_start(c)
        || c == '-'
        || c == '.'
        || c.is_ascii_digit()
        || matches!(
            c as u32,
            0xB7 | 0x0300..=0x036F | 0x203F..=0x2040
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_WXR: &str = r#"<?xml version="1.0" encoding="UTF-8" ?>
<!-- comment -->
<rss version="2.0"
	xmlns:excerpt="http://wordpress.org/export/1.2/excerpt/"
	xmlns:content="http://purl.org/rss/1.0/modules/content/"
	xmlns:wfw="http://wellformedweb.org/CommentAPI/"
	xmlns:dc="http://purl.org/dc/elements/1.1/"
	xmlns:wp="http://wordpress.org/export/1.2/"
>
<channel>
	<title>Example Site</title>
	<wp:wxr_version>1.2</wp:wxr_version>
	<wp:base_site_url>http://example.org</wp:base_site_url>
	<wp:base_blog_url>http://example.org/blog</wp:base_blog_url>
	<wp:author>
		<wp:author_id>1</wp:author_id>
		<wp:author_login><![CDATA[admin]]></wp:author_login>
		<wp:author_email><![CDATA[admin@example.org]]></wp:author_email>
		<wp:author_display_name><![CDATA[Admin User]]></wp:author_display_name>
		<wp:author_first_name><![CDATA[Ada]]></wp:author_first_name>
		<wp:author_last_name><![CDATA[Lovelace]]></wp:author_last_name>
	</wp:author>
	<wp:category>
		<wp:term_id>2</wp:term_id>
		<wp:category_nicename><![CDATA[news]]></wp:category_nicename>
		<wp:category_parent><![CDATA[]]></wp:category_parent>
		<wp:cat_name><![CDATA[News & Updates]]></wp:cat_name>
		<wp:category_description><![CDATA[All news]]></wp:category_description>
		<wp:termmeta>
			<wp:meta_key><![CDATA[color]]></wp:meta_key>
			<wp:meta_value><![CDATA[blue]]></wp:meta_value>
		</wp:termmeta>
	</wp:category>
	<wp:tag>
		<wp:term_id>3</wp:term_id>
		<wp:tag_slug><![CDATA[rust]]></wp:tag_slug>
		<wp:tag_name><![CDATA[Rust]]></wp:tag_name>
	</wp:tag>
	<item>
		<title>Hello &amp; Welcome</title>
		<guid isPermaLink="false">http://example.org/?p=42</guid>
		<dc:creator><![CDATA[admin]]></dc:creator>
		<content:encoded><![CDATA[Body with ]]]]><![CDATA[> inside]]></content:encoded>
		<excerpt:encoded><![CDATA[Summary]]></excerpt:encoded>
		<wp:post_id>42</wp:post_id>
		<wp:post_date><![CDATA[2026-11-21 10:00:00]]></wp:post_date>
		<wp:post_date_gmt><![CDATA[2026-11-21 10:00:00]]></wp:post_date_gmt>
		<wp:comment_status><![CDATA[open]]></wp:comment_status>
		<wp:ping_status><![CDATA[closed]]></wp:ping_status>
		<wp:post_name><![CDATA[hello-welcome]]></wp:post_name>
		<wp:status><![CDATA[publish]]></wp:status>
		<wp:post_parent>0</wp:post_parent>
		<wp:menu_order>0</wp:menu_order>
		<wp:post_type><![CDATA[post]]></wp:post_type>
		<wp:post_password><![CDATA[]]></wp:post_password>
		<wp:is_sticky>1</wp:is_sticky>
		<category domain="category" nicename="news"><![CDATA[News & Updates]]></category>
		<wp:postmeta>
			<wp:meta_key><![CDATA[_custom]]></wp:meta_key>
			<wp:meta_value><![CDATA[a:1:{i:0;s:2:"hi";}]]></wp:meta_value>
		</wp:postmeta>
		<wp:comment>
			<wp:comment_id>7</wp:comment_id>
			<wp:comment_author><![CDATA[Reader]]></wp:comment_author>
			<wp:comment_author_email><![CDATA[r@example.org]]></wp:comment_author_email>
			<wp:comment_author_url>http://reader.example</wp:comment_author_url>
			<wp:comment_author_IP><![CDATA[127.0.0.1]]></wp:comment_author_IP>
			<wp:comment_date><![CDATA[2026-11-21 11:00:00]]></wp:comment_date>
			<wp:comment_date_gmt><![CDATA[2026-11-21 11:00:00]]></wp:comment_date_gmt>
			<wp:comment_content><![CDATA[Nice post!]]></wp:comment_content>
			<wp:comment_approved><![CDATA[1]]></wp:comment_approved>
			<wp:comment_type><![CDATA[comment]]></wp:comment_type>
			<wp:comment_parent>0</wp:comment_parent>
			<wp:comment_user_id>0</wp:comment_user_id>
		</wp:comment>
	</item>
</channel>
</rss>"#;

    #[test]
    fn parses_sample_wxr() {
        let doc = parse_wxr(SAMPLE_WXR.as_bytes()).expect("valid WXR");
        assert_eq!(doc.version, "1.2");
        assert_eq!(doc.base_url, "http://example.org");
        assert_eq!(doc.base_blog_url, "http://example.org/blog");
        assert_eq!(doc.authors.len(), 1);
        assert_eq!(doc.authors["admin"].author_id, 1);
        assert_eq!(doc.categories.len(), 1);
        assert_eq!(doc.categories[0].termmeta.len(), 1);
        assert_eq!(doc.tags.len(), 1);
        assert_eq!(doc.posts.len(), 1);
        assert_eq!(doc.posts[0].post_title, "Hello & Welcome");
        assert_eq!(doc.posts[0].post_content, "Body with ]]> inside");
        assert_eq!(doc.posts[0].is_sticky, 1);
        assert_eq!(doc.posts[0].terms.len(), 1);
        assert_eq!(doc.posts[0].postmeta.len(), 1);
        assert_eq!(doc.posts[0].comments.len(), 1);
        assert_eq!(doc.posts[0].comments[0].comment_id, 7);
    }

    #[test]
    fn rejects_doctype_and_missing_version() {
        let xxe = b"<?xml version=\"1.0\"?><!DOCTYPE rss [<!ENTITY x \"y\">]><rss/>";
        assert_eq!(parse_wxr(xxe).unwrap_err().code(), "SimpleXML_parse_error");
        let no_ver = b"<rss><channel><title>Hi</title></channel></rss>";
        assert_eq!(parse_wxr(no_ver).unwrap_err().code(), "WXR_parse_error");
        let bad_ver =
            b"<rss xmlns:wp=\"http://wordpress.org/export/1.2/\"><channel><wp:wxr_version>1.2.3</wp:wxr_version></channel></rss>";
        assert_eq!(parse_wxr(bad_ver).unwrap_err().code(), "WXR_parse_error");
    }
}
