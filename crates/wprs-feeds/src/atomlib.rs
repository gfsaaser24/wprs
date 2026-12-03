//! Port of `wp-includes/atomlib.php` (`AtomFeed`, `AtomEntry`, `AtomParser`).

use std::collections::BTreeMap;

/// `AtomFeed` from `wp-includes/atomlib.php`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AtomFeed {
    pub links: Vec<BTreeMap<String, String>>,
    pub categories: Vec<BTreeMap<String, String>>,
    pub entries: Vec<AtomEntry>,
    pub fields: BTreeMap<String, AtomField>,
}

/// `AtomEntry` from `wp-includes/atomlib.php`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AtomEntry {
    pub links: Vec<BTreeMap<String, String>>,
    pub categories: Vec<BTreeMap<String, String>>,
    pub fields: BTreeMap<String, AtomField>,
}

/// Dynamic field stored on `AtomFeed` or `AtomEntry`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AtomField {
    Simple(String),
    Content(String, String),
    Attrs(BTreeMap<String, String>),
}

#[derive(Debug, Clone)]
enum InContentItem {
    Header(String, usize, String),
    Markup(String, usize, String),
    Text(String),
}

enum CurrentTarget {
    Feed,
    Entry(AtomEntry),
    None,
}

/// `AtomParser` from `wp-includes/atomlib.php`.
pub struct AtomParser {
    pub ns: String,
    pub atom_content_elements: Vec<&'static str>,
    pub atom_simple_elements: Vec<&'static str>,
    pub debug: bool,
    pub depth: usize,
    pub indent: usize,
    in_content: Vec<InContentItem>,
    pub ns_contexts: Vec<Vec<(String, String)>>,
    pub ns_decls: Vec<(String, String)>,
    pub content_ns_decls: Vec<(String, String)>,
    pub content_ns_contexts: Vec<Vec<(String, String)>>,
    pub is_xhtml: bool,
    pub is_html: bool,
    pub is_text: bool,
    pub skipped_div: bool,
    pub feed: AtomFeed,
    current: CurrentTarget,
    pub error: Option<String>,
    pub content: String,
    pub debug_log: String,
}

impl Default for AtomParser {
    fn default() -> Self {
        Self::new()
    }
}

impl AtomParser {
    /// `AtomParser::__construct()`.
    pub fn new() -> Self {
        Self {
            ns: "http://www.w3.org/2005/Atom".to_string(),
            atom_content_elements: vec!["content", "summary", "title", "subtitle", "rights"],
            atom_simple_elements: vec!["id", "updated", "published", "draft"],
            debug: false,
            depth: 0,
            indent: 2,
            in_content: Vec::new(),
            ns_contexts: Vec::new(),
            ns_decls: Vec::new(),
            content_ns_decls: Vec::new(),
            content_ns_contexts: Vec::new(),
            is_xhtml: false,
            is_html: false,
            is_text: true,
            skipped_div: false,
            feed: AtomFeed::default(),
            current: CurrentTarget::None,
            error: None,
            content: String::new(),
            debug_log: String::new(),
        }
    }

    /// PHP4 constructor alias `AtomParser::AtomParser()`.
    #[allow(clippy::self_named_constructors)]
    pub fn atom_parser() -> Self {
        Self::new()
    }

    /// `AtomParser::map_attrs( $k, $v )`.
    pub fn map_attrs(k: &str, v: &str) -> String {
        format!("{k}=\"{v}\"")
    }

    /// `AtomParser::map_xmlns( $p, $n )`.
    pub fn map_xmlns(_p: usize, n: &(String, String)) -> String {
        let mut xd = "xmlns".to_string();
        if !n.0.is_empty() {
            xd.push(':');
            xd.push_str(&n.0);
        }
        format!("{xd}=\"{}\"", n.1)
    }

    /// `AtomParser::_p( $msg )`.
    pub fn p_debug(&mut self, msg: &str) {
        if self.debug {
            self.debug_log
                .push_str(&" ".repeat(self.depth * self.indent));
            self.debug_log.push_str(msg);
            self.debug_log.push('\n');
        }
    }

    /// `AtomParser::error_handler( $log_level, $log_text, $error_file, $error_line )`.
    pub fn error_handler(&mut self, _level: i64, log_text: &str, _file: &str, _line: i64) {
        self.error = Some(log_text.to_string());
    }

    /// `AtomParser::parse()` on an XML string.
    pub fn parse(&mut self, xml: &str) -> bool {
        self.ns_contexts.insert(0, Vec::new());
        self.content.clear();
        if self.debug {
            self.content.push_str(xml);
        }

        let bytes = xml.as_bytes();
        let mut pos = 0usize;
        while pos < bytes.len() {
            if bytes[pos] == b'<' {
                if xml[pos..].starts_with("<?") {
                    if let Some(end) = xml[pos + 2..].find("?>") {
                        pos += 2 + end + 2;
                        continue;
                    }
                    self.error = Some("Unclosed processing instruction".into());
                    return false;
                }
                if xml[pos..].starts_with("<!--") {
                    if let Some(end) = xml[pos + 4..].find("-->") {
                        pos += 4 + end + 3;
                        continue;
                    }
                    self.error = Some("Unclosed comment".into());
                    return false;
                }
                if xml[pos..].starts_with("<![CDATA[") {
                    if let Some(end) = xml[pos + 9..].find("]]>") {
                        let data = &xml[pos + 9..pos + 9 + end];
                        self.cdata(data);
                        pos += 9 + end + 3;
                        continue;
                    }
                    self.error = Some("Unclosed CDATA".into());
                    return false;
                }
                let Some(gt_rel) = xml[pos + 1..].find('>') else {
                    self.error = Some("Unclosed tag".into());
                    return false;
                };
                let inside = xml[pos + 1..pos + 1 + gt_rel].trim();
                pos += gt_rel + 2;

                if let Some(close_name) = inside.strip_prefix('/') {
                    let qname = self.resolve_qname(close_name.trim(), false);
                    self.end_element(&qname);
                } else {
                    let self_closing = inside.ends_with('/');
                    let body = inside.trim_end_matches('/').trim();
                    let (raw_name, raw_attrs) = parse_tag_header(body);
                    // Extract xmlns declarations first.
                    let mut attrs = BTreeMap::new();
                    for (k, v) in &raw_attrs {
                        if k == "xmlns" {
                            self.start_ns("", v);
                        } else if let Some(pfx) = k.strip_prefix("xmlns:") {
                            self.start_ns(pfx, v);
                        }
                    }
                    let qname = self.resolve_qname(&raw_name, false);
                    for (k, v) in raw_attrs {
                        if k == "xmlns" || k.starts_with("xmlns:") {
                            continue;
                        }
                        let ak = if k.contains(':') {
                            self.resolve_qname(&k, true)
                        } else {
                            k
                        };
                        attrs.insert(ak, xml_unescape(&v));
                    }
                    self.start_element(&qname, &attrs);
                    if self_closing {
                        self.end_element(&qname);
                    }
                }
            } else {
                let next_lt = xml[pos..].find('<').map_or(bytes.len(), |i| pos + i);
                let chunk = &xml[pos..next_lt];
                if !chunk.is_empty() {
                    self.cdata(&xml_unescape(chunk));
                }
                pos = next_lt;
            }
        }
        self._default("");
        self.end_ns("");
        self.depth == 0
    }

    fn resolve_qname(&self, name: &str, is_attr: bool) -> String {
        if let Some((pfx, local)) = name.split_once(':') {
            for (p, u) in &self.ns_decls {
                if p == pfx {
                    return format!("{u}:{local}");
                }
            }
            for ctx in &self.ns_contexts {
                for (p, u) in ctx {
                    if p == pfx {
                        return format!("{u}:{local}");
                    }
                }
            }
            return name.to_string();
        }
        if is_attr {
            return name.to_string();
        }
        for (p, u) in &self.ns_decls {
            if p.is_empty() {
                return format!("{u}:{name}");
            }
        }
        for ctx in &self.ns_contexts {
            for (p, u) in ctx {
                if p.is_empty() {
                    return format!("{u}:{name}");
                }
            }
        }
        name.to_string()
    }

    /// `AtomParser::start_element( $parser, $name, $attrs )`.
    pub fn start_element(&mut self, name: &str, attrs: &BTreeMap<String, String>) {
        let tag = name.rsplit(':').next().unwrap_or(name);
        if name == format!("{}:feed", self.ns) {
            self.current = CurrentTarget::Feed;
        } else if name == format!("{}:entry", self.ns) {
            self.current = CurrentTarget::Entry(AtomEntry::default());
        }

        self.p_debug(&format!("start_element('{name}')"));
        let decls = std::mem::take(&mut self.ns_decls);
        self.ns_contexts.insert(0, decls);
        self.depth += 1;

        if !self.in_content.is_empty() {
            self.content_ns_decls.clear();
            let mut attrs_prefix = Vec::new();
            for (k, v) in attrs {
                let (_, aname) = self.ns_to_prefix(k, true);
                attrs_prefix.push(Self::map_attrs(&aname, &self.xml_escape(v)));
            }
            let attrs_str = if attrs_prefix.is_empty() {
                String::new()
            } else {
                format!(" {}", attrs_prefix.join(" "))
            };
            let (mapping, ename) = self.ns_to_prefix(name, false);
            if let Some(m) = mapping
                && !self.is_declared_content_ns(&m)
            {
                self.content_ns_decls.push(m);
            }
            let mut xmlns_str = String::new();
            if !self.content_ns_decls.is_empty() {
                self.content_ns_contexts
                    .insert(0, self.content_ns_decls.clone());
                let parts: Vec<String> = self.content_ns_contexts[0]
                    .iter()
                    .enumerate()
                    .map(|(i, n)| Self::map_xmlns(i, n))
                    .collect();
                if !parts.is_empty() {
                    xmlns_str = format!(" {}", parts.join(" "));
                }
            }
            self.in_content.push(InContentItem::Markup(
                tag.to_string(),
                self.depth,
                format!("<{ename}{xmlns_str}{attrs_str}>"),
            ));
        } else if self.atom_content_elements.contains(&tag)
            || self.atom_simple_elements.contains(&tag)
        {
            self.in_content.clear();
            let t_attr = attrs.get("type").map(String::as_str);
            self.is_xhtml = t_attr == Some("xhtml");
            self.is_html = matches!(t_attr, Some("html" | "text/html"));
            self.is_text = t_attr.is_none() || t_attr == Some("text");
            let ty = if self.is_xhtml {
                "XHTML"
            } else if self.is_html {
                "HTML"
            } else if self.is_text {
                "TEXT"
            } else {
                t_attr.unwrap_or("TEXT")
            };
            if attrs.contains_key("src") {
                self.set_current_field(tag, AtomField::Attrs(attrs.clone()));
            } else {
                self.in_content.push(InContentItem::Header(
                    tag.to_string(),
                    self.depth,
                    ty.to_string(),
                ));
            }
        } else if tag == "link" {
            match &mut self.current {
                CurrentTarget::Feed => self.feed.links.push(attrs.clone()),
                CurrentTarget::Entry(e) => e.links.push(attrs.clone()),
                CurrentTarget::None => {}
            }
        } else if tag == "category" {
            match &mut self.current {
                CurrentTarget::Feed => self.feed.categories.push(attrs.clone()),
                CurrentTarget::Entry(e) => e.categories.push(attrs.clone()),
                CurrentTarget::None => {}
            }
        }
    }

    /// `AtomParser::end_element( $parser, $name )`.
    pub fn end_element(&mut self, name: &str) {
        let tag = name.rsplit(':').next().unwrap_or(name);
        if !self.in_content.is_empty() {
            let matches_outer = matches!(
                self.in_content.first(),
                Some(InContentItem::Header(t, d, _)) if t == tag && *d == self.depth
            );
            let matches_last = matches!(
                self.in_content.last(),
                Some(InContentItem::Markup(t, d, _)) if t == tag && *d == self.depth
            );
            if matches_outer {
                let items = std::mem::take(&mut self.in_content);
                let mut iter = items.into_iter();
                let origtype = match iter.next() {
                    Some(InContentItem::Header(_, _, ty)) => ty,
                    _ => String::new(),
                };
                let mut joined = String::new();
                for item in iter {
                    match item {
                        InContentItem::Markup(_, _, s) => joined.push_str(&s),
                        InContentItem::Text(s) => {
                            if self.is_xhtml || self.is_text {
                                joined.push_str(&self.xml_escape(&s));
                            } else {
                                joined.push_str(&s);
                            }
                        }
                        InContentItem::Header(_, _, _) => {}
                    }
                }
                if self.atom_content_elements.contains(&tag) {
                    self.set_current_field(tag, AtomField::Content(origtype, joined));
                } else {
                    self.set_current_field(tag, AtomField::Simple(joined));
                }
            } else if matches_last {
                if let Some(InContentItem::Markup(_, _, open)) = self.in_content.last_mut()
                    && open.ends_with('>')
                {
                    open.pop();
                    open.push_str("/>");
                }
            } else {
                let (_, ename) = self.ns_to_prefix(name, false);
                self.in_content.push(InContentItem::Markup(
                    tag.to_string(),
                    self.depth,
                    format!("</{ename}>"),
                ));
            }
        }

        if !self.ns_contexts.is_empty() {
            self.ns_contexts.remove(0);
        }
        self.depth = self.depth.saturating_sub(1);

        if name == format!("{}:entry", self.ns)
            && let CurrentTarget::Entry(entry) =
                std::mem::replace(&mut self.current, CurrentTarget::None)
        {
            self.feed.entries.push(entry);
        }
        self.p_debug(&format!("end_element('{name}')"));
    }

    /// `AtomParser::start_ns( $parser, $prefix, $uri )`.
    pub fn start_ns(&mut self, prefix: &str, uri: &str) {
        self.p_debug(&format!("starting: {prefix}:{uri}"));
        self.ns_decls.push((prefix.to_string(), uri.to_string()));
    }

    /// `AtomParser::end_ns( $parser, $prefix )`.
    pub fn end_ns(&mut self, prefix: &str) {
        self.p_debug(&format!("ending: #{prefix}#"));
    }

    /// `AtomParser::cdata( $parser, $data )`.
    pub fn cdata(&mut self, data: &str) {
        self.p_debug(&format!("data: #{}#", data.trim().replace('\n', "\\n")));
        if !self.in_content.is_empty() {
            self.in_content.push(InContentItem::Text(data.to_string()));
        }
    }

    /// `AtomParser::_default( $parser, $data )`.
    pub fn _default(&mut self, _data: &str) {}

    /// `AtomParser::ns_to_prefix( $qname, $attr = false )`.
    pub fn ns_to_prefix(&self, qname: &str, attr: bool) -> (Option<(String, String)>, String) {
        if let Some((ns, local)) = qname.rsplit_once(':') {
            for ctx in &self.ns_contexts {
                for mapping in ctx {
                    if mapping.1 == ns && !mapping.0.is_empty() {
                        return (Some(mapping.clone()), format!("{}:{local}", mapping.0));
                    }
                }
            }
            if attr {
                return (None, local.to_string());
            }
            for ctx in &self.ns_contexts {
                for mapping in ctx {
                    if mapping.0.is_empty() {
                        return (Some(mapping.clone()), local.to_string());
                    }
                }
            }
            return (None, local.to_string());
        }
        (None, qname.to_string())
    }

    /// `AtomParser::is_declared_content_ns( $new_mapping )`.
    pub fn is_declared_content_ns(&self, new_mapping: &(String, String)) -> bool {
        self.content_ns_contexts
            .iter()
            .any(|ctx| ctx.iter().any(|m| m == new_mapping))
    }

    /// `AtomParser::xml_escape( $content )`.
    pub fn xml_escape(&self, content: &str) -> String {
        content
            .replace('&', "&amp;")
            .replace('"', "&quot;")
            .replace('\'', "&apos;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }

    fn set_current_field(&mut self, tag: &str, field: AtomField) {
        match &mut self.current {
            CurrentTarget::Feed => {
                self.feed.fields.insert(tag.to_string(), field);
            }
            CurrentTarget::Entry(e) => {
                e.fields.insert(tag.to_string(), field);
            }
            CurrentTarget::None => {}
        }
    }
}

fn parse_tag_header(body: &str) -> (String, Vec<(String, String)>) {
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
            attrs.push((k, v));
        }
    }
    (name, attrs)
}

fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}
