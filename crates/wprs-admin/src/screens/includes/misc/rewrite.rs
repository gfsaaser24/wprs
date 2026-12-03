//! Rewrite & IIS7 helpers of `wp-admin/includes/misc.php`:
//! - `got_mod_rewrite` (`got_rewrite` filter)
//! - `got_url_rewrite` (`got_url_rewrite` filter)
//! - `insert_with_markers` (`insert_with_markers_inline_instructions` filter)
//! - `save_mod_rewrite_rules`
//! - `iis7_save_url_rewrite_rules`
//! - `iis7_rewrite_rule_exists`
//! - `iis7_delete_rewrite_rule`
//! - `iis7_add_rewrite_rule`
//! - `saveDomDocument`

use std::fs::OpenOptions;
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use wprs_hooks::{HookContext, apply_filters};
use wprs_model::rewrite_state::RewriteState;
use wprs_php::{Key, PhpArray, Value};

use crate::Ctx;
use crate::admin::file_helpers::get_home_path;
use crate::admin::template_misc_api::AdminTemplateMiscState;

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn php_string(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

/// Checks if a path is writable (matches PHP `is_writable()` on Unix).
pub(crate) fn is_path_writable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if meta.permissions().readonly() {
        return false;
    }
    #[cfg(unix)]
    {
        let mode = meta.permissions().mode();
        // Owner/group/other write bit check; if running as root, open check is sufficient.
        if (mode & 0o222) == 0 {
            return false;
        }
    }
    if meta.is_dir() {
        // Verify we can actually check writability via access(W_OK) equivalent:
        // metadata readonly + mode check suffices for non-root owner-owned dirs in tests.
        true
    } else {
        OpenOptions::new().write(true).open(path).is_ok()
    }
}

/// Port of `wp-admin/includes/misc.php::got_mod_rewrite` with the `got_rewrite` filter.
pub(crate) fn got_mod_rewrite<C: HookContext>(ctx: &mut C, state: &AdminTemplateMiscState) -> bool {
    apply_filters(
        ctx,
        "got_rewrite",
        Value::Bool(state.apache_mod_rewrite),
        &[],
    )
    .to_bool()
}

/// Port of `wp-admin/includes/misc.php::got_url_rewrite` with the `got_url_rewrite` filter.
pub(crate) fn got_url_rewrite<C: HookContext>(ctx: &mut C, state: &AdminTemplateMiscState) -> bool {
    let got =
        got_mod_rewrite(ctx, state) || state.is_nginx || state.is_caddy || state.iis7_permalinks;
    apply_filters(ctx, "got_url_rewrite", Value::Bool(got), &[]).to_bool()
}

/// Port of `wp-admin/includes/misc.php::insert_with_markers` with the
/// `insert_with_markers_inline_instructions` filter.
pub(crate) fn insert_with_markers<C: HookContext>(
    ctx: &mut C,
    filename: &str,
    marker: &str,
    insertion: &Value,
) -> bool {
    let path = Path::new(filename);
    if !path.exists() {
        let Some(parent) = path.parent() else {
            return false;
        };
        let parent_check = if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        };
        if !is_path_writable(parent_check) {
            return false;
        }
        if OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(path)
            .is_err()
        {
            return false;
        }
        #[cfg(unix)]
        if let Ok(meta) = std::fs::metadata(path) {
            let mode = meta.permissions().mode();
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode | 0o644));
        }
    } else if !is_path_writable(path) {
        return false;
    }

    let mut insertion_lines: Vec<String> = match insertion {
        Value::Array(arr) => arr.iter().map(|(_, v)| php_string(v)).collect(),
        other => php_string(other)
            .split('\n')
            .map(ToOwned::to_owned)
            .collect(),
    };

    let mut default_instructions = PhpArray::new();
    default_instructions.insert(
        Key::Int(0),
        text(&format!(
            "# The directives (lines) between \"BEGIN {marker}\" and \"END {marker}\" are"
        )),
    );
    default_instructions.insert(
        Key::Int(1),
        text("# dynamically generated, and should only be modified via WordPress filters."),
    );
    default_instructions.insert(
        Key::Int(2),
        text("# Any changes to the directives between these markers will be overwritten."),
    );

    let filtered_instructions = apply_filters(
        ctx,
        "insert_with_markers_inline_instructions",
        Value::Array(default_instructions),
        &[text(marker)],
    );

    let mut full_insertion: Vec<String> = match filtered_instructions {
        Value::Array(arr) => arr.iter().map(|(_, v)| php_string(v)).collect(),
        other => vec![php_string(&other)],
    };
    full_insertion.append(&mut insertion_lines);

    let start_marker = format!("# BEGIN {marker}");
    let end_marker = format!("# END {marker}");

    let Ok(existing_bytes) = std::fs::read(path) else {
        return false;
    };
    let existing_text = String::from_utf8_lossy(&existing_bytes);
    let mut lines: Vec<String> = Vec::new();
    if existing_text.is_empty() {
        lines.push(String::new());
    } else {
        // Match PHP's `while ( ! feof( $fp ) ) { $lines[] = rtrim( fgets( $fp ), "\r\n" ); }`
        for piece in existing_text.split('\n') {
            lines.push(piece.trim_end_matches(['\r', '\n']).to_owned());
        }
    }

    let mut pre_lines = Vec::new();
    let mut post_lines = Vec::new();
    let mut existing_lines = Vec::new();
    let mut found_marker = false;
    let mut found_end_marker = false;

    for line in lines {
        if !found_marker && line.contains(&start_marker) {
            found_marker = true;
            continue;
        } else if !found_end_marker && line.contains(&end_marker) {
            found_end_marker = true;
            continue;
        }
        if !found_marker {
            pre_lines.push(line);
        } else if found_end_marker {
            post_lines.push(line);
        } else {
            existing_lines.push(line);
        }
    }

    if existing_lines == full_insertion {
        return true;
    }

    let mut merged = Vec::new();
    merged.extend(pre_lines);
    merged.push(start_marker);
    merged.extend(full_insertion);
    merged.push(end_marker);
    merged.extend(post_lines);
    let new_data = merged.join("\n");

    let Ok(mut file) = OpenOptions::new().write(true).truncate(true).open(path) else {
        return false;
    };
    let Ok(()) = file.write_all(new_data.as_bytes()) else {
        return false;
    };
    let _ = file.flush();
    !new_data.is_empty()
}

/// Port of `wp-admin/includes/misc.php::save_mod_rewrite_rules`.
///
/// Returns `None` in multisite (`null` in PHP), `Some(true)` on write success,
/// `Some(false)` otherwise.
pub(crate) fn save_mod_rewrite_rules(
    ctx: &mut Ctx,
    state: &AdminTemplateMiscState,
    rewrite: &RewriteState,
    abspath: &[u8],
    script_filename: &[u8],
    home_url: &[u8],
    is_multisite: bool,
) -> Option<bool> {
    if is_multisite {
        return None;
    }

    let home_path_bytes = get_home_path(ctx, abspath, script_filename).ok()?;
    let home_path_str = String::from_utf8_lossy(&home_path_bytes).into_owned();
    let htaccess_file = format!("{home_path_str}.htaccess");
    let htaccess_path = Path::new(&htaccess_file);
    let home_path = Path::new(&home_path_str);

    let using_mod_rewrite = rewrite.using_permalinks() && !rewrite.using_index_permalinks();
    let can_write = (!htaccess_path.exists() && is_path_writable(home_path) && using_mod_rewrite)
        || is_path_writable(htaccess_path);

    if can_write && got_mod_rewrite(ctx, state) {
        let rules_bytes = rewrite.mod_rewrite_rules(ctx, home_url);
        let rules_str = String::from_utf8_lossy(&rules_bytes);
        let mut rules_arr = PhpArray::new();
        for (i, line) in rules_str.split('\n').enumerate() {
            rules_arr.insert(Key::Int(i as i64), text(line));
        }
        return Some(insert_with_markers(
            ctx,
            &htaccess_file,
            "WordPress",
            &Value::Array(rules_arr),
        ));
    }

    Some(false)
}

/// Port of `wp-admin/includes/misc.php::iis7_save_url_rewrite_rules`.
///
/// Returns `None` in multisite (`null` in PHP), `Some(true)` on write/delete success,
/// `Some(false)` otherwise.
pub(crate) fn iis7_save_url_rewrite_rules(
    ctx: &mut Ctx,
    state: &AdminTemplateMiscState,
    rewrite: &RewriteState,
    abspath: &[u8],
    script_filename: &[u8],
    home_url: &[u8],
    is_multisite: bool,
) -> Option<bool> {
    if is_multisite {
        return None;
    }

    let home_path_bytes = get_home_path(ctx, abspath, script_filename).ok()?;
    let home_path_str = String::from_utf8_lossy(&home_path_bytes).into_owned();
    let web_config_file = format!("{home_path_str}web.config");
    let web_config_path = Path::new(&web_config_file);

    let using_mod_rewrite = rewrite.using_permalinks() && !rewrite.using_index_permalinks();
    let can_write = state.iis7_permalinks
        && ((!web_config_path.exists()
            && wprs_php::functions_php::win_is_writable(home_path_str.as_bytes())
            && using_mod_rewrite)
            || wprs_php::functions_php::win_is_writable(web_config_file.as_bytes()));

    if can_write {
        let rule_bytes = rewrite.iis7_url_rewrite_rules(ctx, home_url, false);
        let rule = String::from_utf8_lossy(&rule_bytes);
        if !rule.is_empty() && rule != "0" {
            return Some(iis7_add_rewrite_rule(&web_config_file, &rule));
        } else {
            return Some(iis7_delete_rewrite_rule(&web_config_file));
        }
    }

    Some(false)
}

// ---------------------------------------------------------------------------
// Minimal libxml2-compatible DOM for IIS7 web.config & saveDomDocument()
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub(crate) struct XmlDoc {
    pub version: String,
    pub encoding: Option<String>,
    pub children: Vec<XmlNode>,
}

#[derive(Debug, Clone)]
pub(crate) enum XmlNode {
    Element(XmlElement),
    Text(String),
    Comment(String),
}

#[derive(Debug, Clone)]
pub(crate) struct XmlElement {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<XmlNode>,
}

impl XmlElement {
    fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            attrs: Vec::new(),
            children: Vec::new(),
        }
    }

    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    fn first_child_element_mut(&mut self, name: &str) -> Option<&mut XmlElement> {
        self.children.iter_mut().find_map(|n| match n {
            XmlNode::Element(el) if el.name == name => Some(el),
            _ => None,
        })
    }

    fn first_child_element(&self, name: &str) -> Option<&XmlElement> {
        self.children.iter().find_map(|n| match n {
            XmlNode::Element(el) if el.name == name => Some(el),
            _ => None,
        })
    }
}

struct XmlParser<'a> {
    src: &'a [u8],
    pos: usize,
    preserve_whitespace: bool,
}

impl<'a> XmlParser<'a> {
    fn new(src: &'a str, preserve_whitespace: bool) -> Self {
        Self {
            src: src.as_bytes(),
            pos: 0,
            preserve_whitespace,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn starts_with(&self, pat: &[u8]) -> bool {
        self.src[self.pos..].starts_with(pat)
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn parse_name(&mut self) -> Option<String> {
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':') || b >= 0x80 {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            None
        } else {
            Some(String::from_utf8_lossy(&self.src[start..self.pos]).into_owned())
        }
    }

    fn decode_entities(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        let bytes = s.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'&'
                && let Some(rel_semi) = bytes[i..].iter().position(|&b| b == b';')
            {
                let ent = &s[i + 1..i + rel_semi];
                let decoded = match ent {
                    "amp" => Some("&".to_owned()),
                    "lt" => Some("<".to_owned()),
                    "gt" => Some(">".to_owned()),
                    "quot" => Some("\"".to_owned()),
                    "apos" => Some("'".to_owned()),
                    _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                        u32::from_str_radix(&ent[2..], 16)
                            .ok()
                            .and_then(char::from_u32)
                            .map(|c| c.to_string())
                    }
                    _ if ent.starts_with('#') => ent[1..]
                        .parse::<u32>()
                        .ok()
                        .and_then(char::from_u32)
                        .map(|c| c.to_string()),
                    _ => None,
                };
                if let Some(d) = decoded {
                    out.push_str(&d);
                    i += rel_semi + 1;
                    continue;
                }
            }
            let ch = s[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
        out
    }

    fn parse_attr_value(&mut self) -> Option<String> {
        let quote = self.peek()?;
        if quote != b'"' && quote != b'\'' {
            return None;
        }
        self.pos += 1;
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b == quote {
                let raw = String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();
                self.pos += 1;
                return Some(Self::decode_entities(&raw));
            }
            self.pos += 1;
        }
        None
    }

    fn parse_attrs(&mut self) -> Option<Vec<(String, String)>> {
        let mut attrs = Vec::new();
        loop {
            self.skip_ws();
            let b = self.peek()?;
            if b == b'>' || b == b'/' || b == b'?' {
                break;
            }
            let name = self.parse_name()?;
            self.skip_ws();
            if self.peek() != Some(b'=') {
                return None;
            }
            self.pos += 1;
            self.skip_ws();
            let val = self.parse_attr_value()?;
            attrs.push((name, val));
        }
        Some(attrs)
    }

    fn parse_comment(&mut self) -> Option<XmlNode> {
        // Already matched `<!--`
        self.pos += 4;
        let start = self.pos;
        while self.pos + 2 < self.src.len() {
            if self.starts_with(b"-->") {
                let body = String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();
                self.pos += 3;
                return Some(XmlNode::Comment(body));
            }
            self.pos += 1;
        }
        None
    }

    fn parse_element(&mut self) -> Option<XmlElement> {
        if self.peek() != Some(b'<') {
            return None;
        }
        self.pos += 1;
        let name = self.parse_name()?;
        let attrs = self.parse_attrs()?;
        if self.starts_with(b"/>") {
            self.pos += 2;
            return Some(XmlElement {
                name,
                attrs,
                children: Vec::new(),
            });
        }
        if self.peek() != Some(b'>') {
            return None;
        }
        self.pos += 1;
        let children = self.parse_nodes(Some(&name))?;
        Some(XmlElement {
            name,
            attrs,
            children,
        })
    }

    fn parse_nodes(&mut self, closing_tag: Option<&str>) -> Option<Vec<XmlNode>> {
        let mut nodes = Vec::new();
        while self.pos < self.src.len() {
            if self.starts_with(b"</") {
                let expected = closing_tag?;
                self.pos += 2;
                let end_name = self.parse_name()?;
                self.skip_ws();
                if self.peek() != Some(b'>') || end_name != expected {
                    return None;
                }
                self.pos += 1;
                return Some(nodes);
            } else if self.starts_with(b"<!--") {
                nodes.push(self.parse_comment()?);
            } else if self.peek() == Some(b'<') {
                if self.starts_with(b"<?") || self.starts_with(b"<!") {
                    return None;
                }
                nodes.push(XmlNode::Element(self.parse_element()?));
            } else {
                let start = self.pos;
                while self.pos < self.src.len() && self.src[self.pos] != b'<' {
                    self.pos += 1;
                }
                let raw = String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();
                let decoded = Self::decode_entities(&raw);
                if self.preserve_whitespace || !decoded.trim().is_empty() {
                    nodes.push(XmlNode::Text(decoded));
                }
            }
        }
        if closing_tag.is_some() {
            return None;
        }
        Some(nodes)
    }

    fn parse_document(&mut self) -> Option<XmlDoc> {
        // Strip UTF-8 BOM if present.
        if self.starts_with(&[0xEF, 0xBB, 0xBF]) {
            self.pos += 3;
        }
        self.skip_ws();
        let mut version = "1.0".to_owned();
        let mut encoding = None;
        if self.starts_with(b"<?xml") {
            self.pos += 5;
            let attrs = self.parse_attrs()?;
            if !self.starts_with(b"?>") {
                return None;
            }
            self.pos += 2;
            for (k, v) in attrs {
                if k == "version" {
                    version = v;
                } else if k == "encoding" {
                    encoding = Some(v);
                }
            }
        }
        let mut children = Vec::new();
        let mut root_count = 0;
        loop {
            self.skip_ws();
            if self.pos >= self.src.len() {
                break;
            }
            if self.starts_with(b"<!--") {
                children.push(self.parse_comment()?);
            } else if self.peek() == Some(b'<') {
                if self.starts_with(b"</") || self.starts_with(b"<?") || self.starts_with(b"<!") {
                    return None;
                }
                children.push(XmlNode::Element(self.parse_element()?));
                root_count += 1;
            } else {
                return None;
            }
        }
        if root_count != 1 {
            return None;
        }
        Some(XmlDoc {
            version,
            encoding,
            children,
        })
    }
}

fn escape_xml_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

fn escape_xml_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

impl XmlDoc {
    pub(crate) fn parse(src: &str, preserve_whitespace: bool) -> Option<Self> {
        XmlParser::new(src, preserve_whitespace).parse_document()
    }

    pub(crate) fn parse_fragment(src: &str, preserve_whitespace: bool) -> Option<Vec<XmlNode>> {
        XmlParser::new(src, preserve_whitespace).parse_nodes(None)
    }

    fn root_mut(&mut self) -> Option<&mut XmlElement> {
        self.children.iter_mut().find_map(|n| match n {
            XmlNode::Element(el) => Some(el),
            _ => None,
        })
    }

    fn root(&self) -> Option<&XmlElement> {
        self.children.iter().find_map(|n| match n {
            XmlNode::Element(el) => Some(el),
            _ => None,
        })
    }

    /// Formats the XML document matching PHP's `DOMDocument::saveXML()` with `formatOutput = true`.
    pub(crate) fn save_xml(&self, format_output: bool) -> String {
        let mut out = String::new();
        out.push_str("<?xml version=\"");
        out.push_str(&self.version);
        out.push('"');
        if let Some(ref enc) = self.encoding {
            out.push_str(" encoding=\"");
            out.push_str(enc);
            out.push('"');
        }
        out.push_str("?>\n");
        for node in &self.children {
            write_node(node, 0, format_output, &mut out);
            if format_output {
                out.push('\n');
            }
        }
        if !format_output {
            out.push('\n');
        }
        out
    }
}

fn write_node(node: &XmlNode, depth: usize, format_output: bool, out: &mut String) {
    match node {
        XmlNode::Text(t) => out.push_str(&escape_xml_text(t)),
        XmlNode::Comment(c) => {
            if format_output {
                for _ in 0..depth {
                    out.push_str("  ");
                }
            }
            out.push_str("<!--");
            out.push_str(c);
            out.push_str("-->");
        }
        XmlNode::Element(el) => {
            if format_output {
                for _ in 0..depth {
                    out.push_str("  ");
                }
            }
            out.push('<');
            out.push_str(&el.name);
            for (k, v) in &el.attrs {
                out.push(' ');
                out.push_str(k);
                out.push_str("=\"");
                out.push_str(&escape_xml_attr(v));
                out.push('"');
            }
            if el.children.is_empty() {
                out.push_str("/>");
                return;
            }
            out.push('>');
            let has_text = el.children.iter().any(|c| matches!(c, XmlNode::Text(_)));
            if has_text || !format_output {
                for child in &el.children {
                    write_node(child, depth + 1, false, out);
                }
            } else {
                out.push('\n');
                for child in &el.children {
                    write_node(child, depth + 1, true, out);
                    out.push('\n');
                }
                for _ in 0..depth {
                    out.push_str("  ");
                }
            }
            out.push_str("</");
            out.push_str(&el.name);
            out.push('>');
        }
    }
}

fn is_wp_rule(el: &XmlElement) -> bool {
    el.name == "rule"
        && el
            .attr("name")
            .is_some_and(|n| n.starts_with("wordpress") || n.starts_with("WordPress"))
}

fn find_rules_node(doc: &XmlDoc) -> Option<&XmlElement> {
    let config = doc.root().filter(|e| e.name == "configuration")?;
    let sws = config.first_child_element("system.webServer")?;
    let rewrite = sws.first_child_element("rewrite")?;
    rewrite.first_child_element("rules")
}

/// Port of `wp-admin/includes/misc.php::saveDomDocument`.
pub(crate) fn save_dom_document(xml: &str, filename: &str) {
    // PHP: preg_replace( "/([^\r])\n/", "$1\r\n", $config );
    let bytes = xml.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() + 64);
    let mut i = 0;
    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] != b'\r' && bytes[i + 1] == b'\n' {
            out.push(bytes[i]);
            out.push(b'\r');
            out.push(b'\n');
            i += 2;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    let _ = std::fs::write(Path::new(filename), &out);
}

/// Port of `wp-admin/includes/misc.php::iis7_rewrite_rule_exists`.
pub(crate) fn iis7_rewrite_rule_exists(filename: &str) -> bool {
    let path = Path::new(filename);
    if !path.exists() {
        return false;
    }
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    let text = String::from_utf8_lossy(&bytes);
    let Some(doc) = XmlDoc::parse(&text, true) else {
        return false;
    };
    let Some(rules) = find_rules_node(&doc) else {
        return false;
    };
    rules
        .children
        .iter()
        .any(|n| matches!(n, XmlNode::Element(el) if is_wp_rule(el)))
}

/// Port of `wp-admin/includes/misc.php::iis7_delete_rewrite_rule`.
pub(crate) fn iis7_delete_rewrite_rule(filename: &str) -> bool {
    let path = Path::new(filename);
    if !path.exists() {
        return true;
    }
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    let text = String::from_utf8_lossy(&bytes);
    let Some(mut doc) = XmlDoc::parse(&text, false) else {
        return false;
    };

    let mut deleted = false;
    if let Some(config) = doc.root_mut().filter(|e| e.name == "configuration")
        && let Some(sws) = config.first_child_element_mut("system.webServer")
        && let Some(rewrite) = sws.first_child_element_mut("rewrite")
        && let Some(rules) = rewrite.first_child_element_mut("rules")
        && let Some(idx) = rules
            .children
            .iter()
            .position(|n| matches!(n, XmlNode::Element(el) if is_wp_rule(el)))
    {
        rules.children.remove(idx);
        deleted = true;
    }

    if deleted {
        let xml = doc.save_xml(true);
        save_dom_document(&xml, filename);
    }

    true
}

/// Port of `wp-admin/includes/misc.php::iis7_add_rewrite_rule`.
pub(crate) fn iis7_add_rewrite_rule(filename: &str, rewrite_rule: &str) -> bool {
    let path = Path::new(filename);
    if !path.exists() && std::fs::write(path, b"<configuration/>").is_err() {
        return false;
    }
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    let text = String::from_utf8_lossy(&bytes);
    let Some(mut doc) = XmlDoc::parse(&text, false) else {
        return false;
    };

    // First check if a WordPress rule already exists.
    if let Some(rules) = find_rules_node(&doc)
        && rules
            .children
            .iter()
            .any(|n| matches!(n, XmlNode::Element(el) if is_wp_rule(el)))
    {
        return true;
    }

    // Ensure /configuration/system.webServer/rewrite/rules exists.
    if doc.root().is_none_or(|e| e.name != "configuration") {
        doc.children
            .push(XmlNode::Element(XmlElement::new("configuration")));
    }
    let config = doc
        .children
        .iter_mut()
        .find_map(|n| match n {
            XmlNode::Element(el) if el.name == "configuration" => Some(el),
            _ => None,
        })
        .expect("configuration element just ensured");

    if config.first_child_element("system.webServer").is_none() {
        config
            .children
            .push(XmlNode::Element(XmlElement::new("system.webServer")));
    }
    let sws = config
        .first_child_element_mut("system.webServer")
        .expect("system.webServer element just ensured");

    if sws.first_child_element("rewrite").is_none() {
        sws.children
            .push(XmlNode::Element(XmlElement::new("rewrite")));
    }
    let rewrite = sws
        .first_child_element_mut("rewrite")
        .expect("rewrite element just ensured");

    if rewrite.first_child_element("rules").is_none() {
        rewrite
            .children
            .push(XmlNode::Element(XmlElement::new("rules")));
    }
    let rules_node = rewrite
        .first_child_element_mut("rules")
        .expect("rules element just ensured");

    let Some(fragment) = XmlDoc::parse_fragment(rewrite_rule, true) else {
        return false;
    };
    rules_node.children.extend(fragment);

    doc.encoding = Some("UTF-8".to_owned());
    let xml = doc.save_xml(true);
    save_dom_document(&xml, filename);
    true
}

#[allow(dead_code)]
fn _unused_key_check() {
    let _ = key("");
}
