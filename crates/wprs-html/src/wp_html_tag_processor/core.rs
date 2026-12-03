//! wp-includes/html-api/class-wp-html-tag-processor.php.
//!
//! Byte-oriented port of WP_HTML_Tag_Processor: tokenizing, attribute and
//! class reads/updates, lexical updates, bookmarks and modifiable text. URI attribute
//! escaping is delegated to the caller through [`TagProcessor::set_attribute_with`].
use crate::decoder::{self, Context};

/// esc_url for URI attribute values (see set_attribute_with).
pub type UriEscape<'a> = dyn FnMut(&[u8]) -> Vec<u8> + 'a;

const WHITESPACE: &[u8] = b" \t\x0c\r\n";
const ALPHA: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
const MAX_BOOKMARKS: usize = 10;
const MAX_SEEK_OPS: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Ready,
    Complete,
    IncompleteInput,
    MatchedTag,
    TextNode,
    CdataNode,
    Comment,
    Doctype,
    PresumptuousTag,
    FunkyComment,
    ProcessingInstruction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentType {
    AbruptlyClosed,
    CdataLookalike,
    HtmlComment,
    PiNodeLookalike,
    InvalidHtml,
}
impl CommentType {
    pub fn name(self) -> &'static str {
        match self {
            Self::AbruptlyClosed => "COMMENT_AS_ABRUPTLY_CLOSED_COMMENT",
            Self::CdataLookalike => "COMMENT_AS_CDATA_LOOKALIKE",
            Self::HtmlComment => "COMMENT_AS_HTML_COMMENT",
            Self::PiNodeLookalike => "COMMENT_AS_PI_NODE_LOOKALIKE",
            Self::InvalidHtml => "COMMENT_AS_INVALID_HTML",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextClassification {
    Generic,
    NullSequence,
    Whitespace,
}

/// `wp-includes/html-api/class-wp-html-attribute-token.php`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HtmlAttributeToken {
    pub name: Vec<u8>,
    pub value_starts_at: i64,
    pub value_length: i64,
    pub start: i64,
    pub length: i64,
    pub is_true: bool,
}

impl HtmlAttributeToken {
    /// `WP_HTML_Attribute_Token::__construct`
    pub fn new(
        name: Vec<u8>,
        value_start: i64,
        value_length: i64,
        start: i64,
        length: i64,
        is_true: bool,
    ) -> Self {
        Self {
            name,
            value_starts_at: value_start,
            value_length,
            start,
            length,
            is_true,
        }
    }
}

/// `wp-includes/html-api/class-wp-html-text-replacement.php`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HtmlTextReplacement {
    pub start: i64,
    pub length: i64,
    pub text: Vec<u8>,
}

impl HtmlTextReplacement {
    /// `WP_HTML_Text_Replacement::__construct`
    pub fn new(start: i64, length: i64, text: Vec<u8>) -> Self {
        Self {
            start,
            length,
            text,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct AttributeToken {
    value_starts_at: usize,
    value_length: usize,
    start: usize,
    length: usize,
    is_true: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Span {
    start: usize,
    length: usize,
}

#[derive(Debug, Clone)]
struct Replacement {
    start: usize,
    length: isize,
    text: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum UpdateKey {
    Name(Vec<u8>),
    Index,
}

pub(crate) enum SeekPrep {
    Return(bool),
    Advance,
}

/// A notice PHP raises through `_doing_it_wrong` or `wp_trigger_error`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub function: &'static str,
    pub message: String,
}

/// An attribute read: absent, boolean (`true`), or a decoded string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attribute {
    True,
    Value(Vec<u8>),
}

/// The value passed to set_attribute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttributeValue {
    Bool(bool),
    Text(Vec<u8>),
}

/// next_tag() query.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    pub tag_name: Option<Vec<u8>>,
    pub class_name: Option<Vec<u8>>,
    pub match_offset: usize,
    pub visit_closers: bool,
}

#[derive(Debug, Clone)]
pub struct TagProcessor {
    html: Vec<u8>,
    last_query: Option<Option<Query>>,
    sought_tag_name: Option<Vec<u8>>,
    sought_class_name: Option<Vec<u8>>,
    sought_match_offset: usize,
    stop_on_tag_closers: bool,
    parser_state: State,
    quirks_mode: bool,
    pub(crate) parsing_namespace: &'static str,
    comment_type: Option<CommentType>,
    text_node_classification: TextClassification,
    bytes_already_parsed: usize,
    token_starts_at: Option<usize>,
    token_length: Option<usize>,
    has_self_closing_flag: bool,
    tag_name_starts_at: Option<usize>,
    tag_name_length: usize,
    text_starts_at: usize,
    text_length: usize,
    is_closing_tag: Option<bool>,
    attributes: Vec<(Vec<u8>, AttributeToken)>,
    duplicate_attributes: Vec<(Vec<u8>, Vec<Span>)>,
    classname_updates: Vec<(Vec<u8>, bool)>,
    bookmarks: Vec<(Vec<u8>, Span)>,
    lexical_updates: Vec<(UpdateKey, Replacement)>,
    seek_count: usize,
    skip_newline_at: Option<usize>,
    max_bookmarks: usize,
    /// Notices PHP would raise, in order.
    pub diagnostics: Vec<Diagnostic>,
    /// Set when set_modifiable_text reached an unported branch.
    pub unsupported_modifiable_text: bool,
}

fn strspn(s: &[u8], set: &[u8], at: usize) -> usize {
    s.get(at..).map_or(0, |rest| {
        rest.iter().take_while(|c| set.contains(c)).count()
    })
}
#[inline]
fn strcspn(s: &[u8], set: &[u8], at: usize) -> usize {
    let Some(rest) = s.get(at..) else {
        return 0;
    };
    match set {
        [a] => rest.iter().position(|&c| c == *a).unwrap_or(rest.len()),
        [a, b] => rest
            .iter()
            .position(|&c| c == *a || c == *b)
            .unwrap_or(rest.len()),
        _ => rest.iter().take_while(|c| !set.contains(c)).count(),
    }
}
#[inline]
fn strpos(s: &[u8], needle: &[u8], at: usize) -> Option<usize> {
    if at > s.len() {
        return None;
    }
    let hay = &s[at..];
    let nlen = needle.len();
    if nlen == 0 {
        return Some(at);
    }
    if nlen > hay.len() {
        return None;
    }
    let first = needle[0];
    if nlen == 1 {
        return hay.iter().position(|&b| b == first).map(|i| at + i);
    }
    let last_idx = nlen - 1;
    let last = needle[last_idx];
    let end = hay.len() - nlen;
    let mut i = 0;
    while i <= end {
        let off = hay[i..=end].iter().position(|&b| b == first)?;
        let pos = i + off;
        if hay[pos + last_idx] == last && hay[pos + 1..pos + last_idx] == needle[1..last_idx] {
            return Some(at + pos);
        }
        i = pos + 1;
    }
    None
}
/// `~</(name)~i` replaced through `replacement( matched_name )`.
fn replace_closer(content: &[u8], name: &[u8], replacement: impl Fn(&[u8]) -> Vec<u8>) -> Vec<u8> {
    let mut out = Vec::with_capacity(content.len());
    let mut i = 0;
    while i < content.len() {
        if content[i..].starts_with(b"</")
            && content.len() >= i + 2 + name.len()
            && content[i + 2..i + 2 + name.len()].eq_ignore_ascii_case(name)
        {
            out.extend(replacement(&content[i + 2..i + 2 + name.len()]));
            i += 2 + name.len();
        } else {
            out.push(content[i]);
            i += 1;
        }
    }
    out
}

/// escape_javascript_script_contents(): `<script` and `</script` become
/// `<\u0073cript` so the text cannot open or close a SCRIPT element.
fn escape_javascript_script_contents(source: &[u8]) -> Vec<u8> {
    let end = source.len();
    let mut at = 0;
    let mut was_at = 0;
    let mut escaped: Vec<u8> = Vec::new();
    let mut changed = false;
    while at < end {
        let Some(offset) = source[at..].iter().position(|c| *c == b'<') else {
            break;
        };
        let tag_at = at + offset;
        let mut tag_name_at = tag_at + 1;
        let has_closing_slash = tag_name_at < end && source[tag_name_at] == b'/';
        if has_closing_slash {
            tag_name_at += 1;
        }
        let is_script = source
            .get(tag_name_at..tag_name_at + 6)
            .is_some_and(|w| w.eq_ignore_ascii_case(b"script"));
        if !is_script {
            at = tag_at + 1;
            continue;
        }
        let terminator = source.get(tag_name_at + 6).copied();
        if !terminator.is_some_and(|c| b" \t\x0c\r\n/>".contains(&c)) {
            at = tag_name_at + 6;
            continue;
        }
        changed = true;
        escaped.extend_from_slice(&source[was_at..tag_name_at]);
        escaped.extend_from_slice(if source[tag_name_at] == b's' {
            b"\\u0073"
        } else {
            b"\\u0053"
        });
        was_at = tag_name_at + 1;
        at = tag_name_at + 7;
    }
    if !changed {
        return source.to_vec();
    }
    if was_at < end {
        escaped.extend_from_slice(&source[was_at..]);
    }
    escaped
}

fn replace_null_fffd(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for &c in s {
        if c == 0 {
            out.extend_from_slice("\u{fffd}".as_bytes());
        } else {
            out.push(c);
        }
    }
    out
}
fn normalize_newlines(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'\r' {
            out.push(b'\n');
            if s.get(i + 1) == Some(&b'\n') {
                i += 1;
            }
        } else {
            out.push(s[i]);
        }
        i += 1;
    }
    out
}
/// strtr with the HTML API's five-character text/attribute escaping.
pub fn escape_text(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for &c in s {
        match c {
            b'<' => out.extend_from_slice(b"&lt;"),
            b'>' => out.extend_from_slice(b"&gt;"),
            b'&' => out.extend_from_slice(b"&amp;"),
            b'"' => out.extend_from_slice(b"&quot;"),
            b'\'' => out.extend_from_slice(b"&apos;"),
            c => out.push(c),
        }
    }
    out
}
/// utf8.php::wp_has_noncharacters for byte strings.
pub fn has_noncharacters(s: &[u8]) -> bool {
    String::from_utf8_lossy(s).chars().any(|c| {
        let c = c as u32;
        (0xfdd0..=0xfdef).contains(&c) || (c & 0xfffe) == 0xfffe
    })
}

impl TagProcessor {
    pub fn new(html: impl Into<Vec<u8>>) -> Self {
        Self {
            html: html.into(),
            last_query: None,
            sought_tag_name: None,
            sought_class_name: None,
            sought_match_offset: 1,
            stop_on_tag_closers: false,
            parser_state: State::Ready,
            quirks_mode: false,
            parsing_namespace: "html",
            comment_type: None,
            text_node_classification: TextClassification::Generic,
            bytes_already_parsed: 0,
            token_starts_at: None,
            token_length: None,
            has_self_closing_flag: false,
            tag_name_starts_at: None,
            tag_name_length: 0,
            text_starts_at: 0,
            text_length: 0,
            is_closing_tag: None,
            attributes: Vec::new(),
            duplicate_attributes: Vec::new(),
            classname_updates: Vec::new(),
            bookmarks: Vec::new(),
            lexical_updates: Vec::new(),
            seek_count: 0,
            skip_newline_at: None,
            max_bookmarks: MAX_BOOKMARKS,
            diagnostics: Vec::new(),
            unsupported_modifiable_text: false,
        }
    }

    fn c(&self, at: usize) -> u8 {
        self.html.get(at).copied().unwrap_or(0)
    }

    pub fn change_parsing_namespace(&mut self, namespace: &str) -> bool {
        self.parsing_namespace = match namespace {
            "html" => "html",
            "math" => "math",
            "svg" => "svg",
            _ => return false,
        };
        true
    }
    pub fn get_namespace(&self) -> &'static str {
        self.parsing_namespace
    }
    pub fn parser_state(&self) -> State {
        self.parser_state
    }
    pub fn text_node_classification(&self) -> TextClassification {
        self.text_node_classification
    }

    /// next_tag(). `None` queries any tag opener.
    pub fn next_tag(&mut self, query: Option<&Query>) -> bool {
        self.parse_query(query);
        let mut found = 0;
        loop {
            if !self.next_token() {
                return false;
            }
            if self.parser_state != State::MatchedTag {
                continue;
            }
            if self.matches() {
                found += 1;
            }
            if found >= self.sought_match_offset {
                return true;
            }
        }
    }

    pub fn next_token(&mut self) -> bool {
        self.base_class_next_token()
    }

    fn base_class_next_token(&mut self) -> bool {
        let was_at = self.bytes_already_parsed;
        self.after_tag();
        if matches!(self.parser_state, State::Complete | State::IncompleteInput) {
            return false;
        }
        self.parser_state = State::Ready;
        if self.bytes_already_parsed >= self.html.len() {
            self.parser_state = State::Complete;
            return false;
        }
        if !self.parse_next_tag() {
            if self.parser_state == State::IncompleteInput {
                self.bytes_already_parsed = was_at;
            }
            return false;
        }
        if !matches!(
            self.parser_state,
            State::IncompleteInput | State::Complete | State::MatchedTag
        ) {
            return true;
        }
        while self.parse_next_attribute() {}
        if self.parser_state == State::IncompleteInput
            || self.bytes_already_parsed >= self.html.len()
        {
            self.parser_state = State::IncompleteInput;
            self.bytes_already_parsed = was_at;
            return false;
        }
        let Some(tag_ends_at) = strpos(&self.html, b">", self.bytes_already_parsed) else {
            self.parser_state = State::IncompleteInput;
            self.bytes_already_parsed = was_at;
            return false;
        };
        self.parser_state = State::MatchedTag;
        self.bytes_already_parsed = tag_ends_at + 1;
        self.token_length = Some(self.bytes_already_parsed - self.token_starts_at.unwrap_or(0));
        let name_at = self.tag_name_starts_at.unwrap_or(0);
        if self.is_closing_tag == Some(true)
            || self.parsing_namespace != "html"
            || strspn(&self.html, b"iIlLnNpPsStTxX", name_at).min(1) != 1
        {
            return true;
        }
        let tag_name = self.get_tag().unwrap_or_default();
        if tag_name == b"LISTING" || tag_name == b"PRE" {
            self.skip_newline_at = Some(self.bytes_already_parsed);
            return true;
        }
        let saved_name_at = self.tag_name_starts_at;
        let saved_name_len = self.tag_name_length;
        let tag_ends_at = self.token_starts_at.unwrap_or(0) + self.token_length.unwrap_or(0);
        let saved_self_closing = self.has_self_closing_flag;
        let saved_attributes = self.attributes.clone();
        let saved_duplicates = self.duplicate_attributes.clone();
        let found = match tag_name.as_slice() {
            b"SCRIPT" => self.skip_script_data(),
            b"TEXTAREA" | b"TITLE" => self.skip_rcdata(&tag_name),
            b"IFRAME" | b"NOEMBED" | b"NOFRAMES" | b"STYLE" | b"XMP" => self.skip_rcdata(&tag_name),
            _ => return true,
        };
        if !found {
            self.parser_state = State::IncompleteInput;
            self.bytes_already_parsed = was_at;
            return false;
        }
        self.token_starts_at = Some(was_at);
        self.token_length = Some(self.bytes_already_parsed - was_at);
        self.text_starts_at = tag_ends_at;
        self.text_length = self.tag_name_starts_at.unwrap_or(0) - self.text_starts_at;
        self.tag_name_starts_at = saved_name_at;
        self.tag_name_length = saved_name_len;
        self.has_self_closing_flag = saved_self_closing;
        self.attributes = saved_attributes;
        self.duplicate_attributes = saved_duplicates;
        true
    }

    pub fn paused_at_incomplete_token(&self) -> bool {
        self.parser_state == State::IncompleteInput
    }

    /// class_list(): unique class names in document order.
    pub fn class_list(&mut self) -> Vec<Vec<u8>> {
        if self.parser_state != State::MatchedTag {
            return Vec::new();
        }
        let Some(Attribute::Value(class)) = self.get_attribute(b"class") else {
            return Vec::new();
        };
        let mut seen: Vec<Vec<u8>> = Vec::new();
        let mut at = 0;
        while at < class.len() {
            at += strspn(&class, WHITESPACE, at);
            if at >= class.len() {
                break;
            }
            let length = strcspn(&class, WHITESPACE, at);
            if length == 0 {
                break;
            }
            let mut name = class[at..at + length].to_vec();
            if self.quirks_mode {
                name.make_ascii_lowercase();
            }
            at += length;
            if !seen.contains(&name) {
                seen.push(name);
            }
        }
        seen
    }

    pub fn has_class(&mut self, wanted: &[u8]) -> Option<bool> {
        if self.parser_state != State::MatchedTag {
            return None;
        }
        let quirks = self.quirks_mode;
        Some(self.class_list().iter().any(|name| {
            if quirks {
                name.eq_ignore_ascii_case(wanted)
            } else {
                name == wanted
            }
        }))
    }

    pub fn set_bookmark(&mut self, name: &[u8]) -> bool {
        if matches!(self.parser_state, State::Complete | State::IncompleteInput) {
            return false;
        }
        let exists = self.bookmarks.iter().any(|(n, _)| n == name);
        if !exists && self.bookmarks.len() >= self.max_bookmarks {
            self.notice(
                "WP_HTML_Tag_Processor::set_bookmark",
                "Too many bookmarks: cannot create any more.",
            );
            return false;
        }
        let span = Span {
            start: self.token_starts_at.unwrap_or(0),
            length: self.token_length.unwrap_or(0),
        };
        match self.bookmarks.iter_mut().find(|(n, _)| n == name) {
            Some(entry) => entry.1 = span,
            None => self.bookmarks.push((name.to_vec(), span)),
        }
        true
    }
    /// The `remove_token()` of comment.php::wp_strip_inline_note_markers'
    /// anonymous subclass: bookmark the token as "here", then enqueue an
    /// empty replacement for its span.
    pub fn remove_current_token(&mut self) {
        self.set_bookmark(b"here");
        if let Some((_, span)) = self.bookmarks.iter().find(|(n, _)| n == b"here") {
            let update = Replacement {
                start: span.start,
                length: span.length as isize,
                text: Vec::new(),
            };
            self.lexical_updates.push((UpdateKey::Index, update));
        }
    }
    /// The `block_core_image_insert_after()` of image.php's anonymous
    /// subclass: bookmark the token as "here", then insert `html` right
    /// after its span.
    pub fn insert_after_current_token(&mut self, html: &[u8]) {
        self.set_bookmark(b"here");
        if let Some((_, span)) = self.bookmarks.iter().find(|(n, _)| n == b"here") {
            let update = Replacement {
                start: span.start + span.length,
                length: 0,
                text: html.to_vec(),
            };
            self.lexical_updates.push((UpdateKey::Index, update));
        }
    }
    pub fn release_bookmark(&mut self, name: &[u8]) -> bool {
        let before = self.bookmarks.len();
        self.bookmarks.retain(|(n, _)| n != name);
        before != self.bookmarks.len()
    }
    /// The byte span (start, length) of a named bookmark.
    pub fn bookmark_span(&self, name: &[u8]) -> Option<(usize, usize)> {
        self.bookmarks
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, span)| (span.start, span.length))
    }
    /// Enqueue an indexed lexical replacement for `[start..start + length]`,
    /// matching `WP_HTML_Text_Replacement` pushed onto `$this->lexical_updates`
    /// by subclasses such as `WP_Interactivity_API_Directives_Processor`.
    pub fn replace_span(&mut self, start: usize, length: usize, text: &[u8]) {
        self.replace_span_signed(start, length as isize, text);
    }
    /// Enqueue an indexed lexical replacement with PHP's signed `$length`.
    pub fn replace_span_signed(&mut self, start: usize, length: isize, text: &[u8]) {
        self.lexical_updates.push((
            UpdateKey::Index,
            Replacement {
                start,
                length,
                text: text.to_vec(),
            },
        ));
    }
    /// The byte span (start, length) of the current token: the bookmark span
    /// the anonymous WP_HTML_Tag_Processor subclass in
    /// wp_hoist_late_printed_styles() reads through `get_span()`.
    pub fn current_token_span(&self) -> Option<(usize, usize)> {
        Some((self.token_starts_at?, self.token_length?))
    }
    pub(crate) fn notice(&mut self, function: &'static str, message: &str) {
        self.diagnostics.push(Diagnostic {
            function,
            message: message.to_string(),
        });
    }
    /// WP_HTML_Processor::MAX_BOOKMARKS overrides the base class constant.
    pub(crate) fn set_max_bookmarks(&mut self, max: usize) {
        self.max_bookmarks = max;
    }
    pub(crate) fn raw_html(&self) -> &[u8] {
        &self.html
    }
    /// `$this->bookmarks[ $name ] = new WP_HTML_Span( $start, $length )`.
    pub(crate) fn put_bookmark(&mut self, name: &[u8], start: usize, length: usize) {
        let span = Span { start, length };
        match self.bookmarks.iter_mut().find(|(n, _)| n == name) {
            Some(entry) => entry.1 = span,
            None => self.bookmarks.push((name.to_vec(), span)),
        }
    }
    pub(crate) fn quirks_mode(&self) -> bool {
        self.quirks_mode
    }
    pub(crate) fn set_quirks_mode(&mut self, quirks: bool) {
        self.quirks_mode = quirks;
    }
    pub fn has_bookmark(&self, name: &[u8]) -> bool {
        self.bookmarks.iter().any(|(n, _)| n == name)
    }

    fn skip_rcdata(&mut self, tag_name: &[u8]) -> bool {
        let doc_length = self.html.len();
        let tag_length = tag_name.len();
        let mut at = self.bytes_already_parsed;
        'outer: while at < doc_length {
            let Some(found) = strpos(&self.html, b"</", at) else {
                self.tag_name_starts_at = None;
                return false;
            };
            at = found;
            self.tag_name_starts_at = Some(at);
            if at + 2 + tag_length >= doc_length {
                return false;
            }
            at += 2;
            for i in 0..tag_length {
                let tag_char = tag_name[i];
                let html_char = self.html[at + i];
                if html_char != tag_char && html_char.to_ascii_uppercase() != tag_char {
                    at += i;
                    continue 'outer;
                }
            }
            at += tag_length;
            self.bytes_already_parsed = at;
            if at >= self.html.len() {
                return false;
            }
            let c = self.html[at];
            if !matches!(c, b' ' | b'\t' | 0x0c | b'\r' | b'\n' | b'/' | b'>') {
                continue;
            }
            while self.parse_next_attribute() {}
            at = self.bytes_already_parsed;
            if at >= self.html.len() {
                return false;
            }
            if self.html[at] == b'>' {
                self.bytes_already_parsed = at + 1;
                return true;
            }
            if at + 1 >= self.html.len() {
                return false;
            }
            if self.html[at] == b'/' && self.html[at + 1] == b'>' {
                self.bytes_already_parsed = at + 2;
                return true;
            }
        }
        false
    }

    fn skip_script_data(&mut self) -> bool {
        #[derive(PartialEq)]
        enum S {
            Unescaped,
            Escaped,
            DoubleEscaped,
        }
        let mut state = S::Unescaped;
        let doc_length = self.html.len();
        let mut at = self.bytes_already_parsed;
        while at < doc_length {
            at += strcspn(&self.html, b"-<", at);
            if at + 8 >= doc_length {
                return false;
            }
            if self.c(at) == b'-' && self.c(at + 1) == b'-' && self.c(at + 2) == b'>' {
                at += 3;
                state = S::Unescaped;
                continue;
            }
            let was = self.c(at);
            at += 1;
            if was != b'<' {
                continue;
            }
            if state == S::Unescaped
                && self.c(at) == b'!'
                && self.c(at + 1) == b'-'
                && self.c(at + 2) == b'-'
            {
                at += 3;
                at += strspn(&self.html, b"-", at);
                if at < doc_length && self.c(at) == b'>' {
                    at += 1;
                    continue;
                }
                state = S::Escaped;
                continue;
            }
            let mut closer_at = 0;
            let is_closing = if self.c(at) == b'/' {
                closer_at = at - 1;
                at += 1;
                true
            } else {
                false
            };
            if !self
                .html
                .get(at..at + 6)
                .is_some_and(|w| w.eq_ignore_ascii_case(b"script"))
            {
                continue;
            }
            at += 6;
            let c = self.c(at);
            if !matches!(c, b'>' | b' ' | b'\n' | b'/' | b'\t' | 0x0c | b'\r') {
                continue;
            }
            if state == S::Escaped && !is_closing {
                state = S::DoubleEscaped;
                continue;
            }
            if state == S::DoubleEscaped && is_closing {
                state = S::Escaped;
                continue;
            }
            if is_closing {
                self.bytes_already_parsed = closer_at;
                self.tag_name_starts_at = Some(closer_at);
                if self.bytes_already_parsed >= doc_length {
                    return false;
                }
                while self.parse_next_attribute() {}
                if self.bytes_already_parsed >= doc_length {
                    return false;
                }
                if self.html[self.bytes_already_parsed] == b'>' {
                    self.bytes_already_parsed += 1;
                    return true;
                }
            }
            at += 1;
        }
        false
    }

    fn parse_next_tag(&mut self) -> bool {
        self.after_tag();
        let doc_length = self.html.len();
        let was_at = self.bytes_already_parsed;
        let mut at = was_at;
        while at < doc_length {
            let Some(found) = strpos(&self.html, b"<", at) else {
                break;
            };
            at = found;
            if at > was_at {
                let next = self.c(at + 1);
                if !(next == b'!' || next == b'/' || next == b'?' || next.is_ascii_alphabetic())
                    || at + 1 >= doc_length
                {
                    at += 1;
                    continue;
                }
                self.parser_state = State::TextNode;
                self.token_starts_at = Some(was_at);
                self.token_length = Some(at - was_at);
                self.text_starts_at = was_at;
                self.text_length = at - was_at;
                self.bytes_already_parsed = at;
                return true;
            }
            self.token_starts_at = Some(at);
            if at + 1 < doc_length && self.html[at + 1] == b'/' {
                self.is_closing_tag = Some(true);
                at += 1;
            } else {
                self.is_closing_tag = Some(false);
            }
            let prefix = strspn(&self.html, ALPHA, at + 1);
            if prefix > 0 {
                at += 1;
                self.parser_state = State::MatchedTag;
                self.tag_name_starts_at = Some(at);
                self.tag_name_length = prefix + strcspn(&self.html, b" \t\x0c\r\n/>", at + prefix);
                self.bytes_already_parsed = at + self.tag_name_length;
                return true;
            }
            if at + 1 >= doc_length {
                self.parser_state = State::IncompleteInput;
                return false;
            }
            let token_start = self.token_starts_at.unwrap_or(0);
            if self.is_closing_tag == Some(false) && self.html[at + 1] == b'!' {
                if self.html.get(at + 2..at + 4) == Some(b"--".as_slice()) {
                    let mut closer_at = at + 4;
                    if doc_length <= closer_at {
                        self.parser_state = State::IncompleteInput;
                        return false;
                    }
                    let dashes = strspn(&self.html, b"-", closer_at);
                    if doc_length <= dashes + closer_at {
                        self.parser_state = State::IncompleteInput;
                        return false;
                    }
                    if self.html[closer_at + dashes] == b'>' {
                        self.parser_state = State::Comment;
                        self.comment_type = Some(CommentType::AbruptlyClosed);
                        self.token_length = Some(closer_at + dashes + 1 - token_start);
                        if dashes >= 2 {
                            self.comment_type = Some(CommentType::HtmlComment);
                            self.text_starts_at = token_start + 4;
                            self.text_length = dashes - 2;
                        }
                        self.bytes_already_parsed = closer_at + dashes + 1;
                        return true;
                    }
                    closer_at -= 1;
                    loop {
                        closer_at += 1;
                        if closer_at >= doc_length {
                            break;
                        }
                        let Some(found) = strpos(&self.html, b"--", closer_at) else {
                            self.parser_state = State::IncompleteInput;
                            return false;
                        };
                        closer_at = found;
                        if closer_at + 2 < doc_length && self.html[closer_at + 2] == b'>' {
                            self.parser_state = State::Comment;
                            self.comment_type = Some(CommentType::HtmlComment);
                            self.token_length = Some(closer_at + 3 - token_start);
                            self.text_starts_at = token_start + 4;
                            self.text_length = closer_at - self.text_starts_at;
                            self.bytes_already_parsed = closer_at + 3;
                            return true;
                        }
                        if closer_at + 3 < doc_length
                            && self.html[closer_at + 2] == b'!'
                            && self.html[closer_at + 3] == b'>'
                        {
                            self.parser_state = State::Comment;
                            self.comment_type = Some(CommentType::HtmlComment);
                            self.token_length = Some(closer_at + 4 - token_start);
                            self.text_starts_at = token_start + 4;
                            self.text_length = closer_at - self.text_starts_at;
                            self.bytes_already_parsed = closer_at + 4;
                            return true;
                        }
                    }
                }
                if doc_length > at + 8 && self.html[at + 2..at + 9].eq_ignore_ascii_case(b"DOCTYPE")
                {
                    let Some(closer_at) = strpos(&self.html, b">", at + 9) else {
                        self.parser_state = State::IncompleteInput;
                        return false;
                    };
                    self.parser_state = State::Doctype;
                    self.token_length = Some(closer_at + 1 - token_start);
                    self.text_starts_at = token_start + 9;
                    self.text_length = closer_at - self.text_starts_at;
                    self.bytes_already_parsed = closer_at + 1;
                    return true;
                }
                if self.parsing_namespace != "html"
                    && doc_length > at + 8
                    && &self.html[at + 2..at + 9] == b"[CDATA["
                {
                    let Some(closer_at) = strpos(&self.html, b"]]>", at + 9) else {
                        self.parser_state = State::IncompleteInput;
                        return false;
                    };
                    self.parser_state = State::CdataNode;
                    self.text_starts_at = at + 9;
                    self.text_length = closer_at - self.text_starts_at;
                    self.token_length = Some(closer_at + 3 - token_start);
                    self.bytes_already_parsed = closer_at + 3;
                    return true;
                }
                let Some(closer_at) = strpos(&self.html, b">", at + 1) else {
                    self.parser_state = State::IncompleteInput;
                    return false;
                };
                self.parser_state = State::Comment;
                self.comment_type = Some(CommentType::InvalidHtml);
                self.token_length = Some(closer_at + 1 - token_start);
                self.text_starts_at = token_start + 2;
                self.text_length = closer_at - self.text_starts_at;
                self.bytes_already_parsed = closer_at + 1;
                if self.token_length.unwrap_or(0) >= 10
                    && &self.html[token_start + 2..token_start + 9] == b"[CDATA["
                    && self.html[closer_at - 1] == b']'
                    && self.html[closer_at - 2] == b']'
                {
                    self.comment_type = Some(CommentType::CdataLookalike);
                    self.text_starts_at += 7;
                    self.text_length -= 9;
                }
                return true;
            }
            if self.html[at + 1] == b'>' {
                if self.is_closing_tag != Some(true) {
                    at += 1;
                    continue;
                }
                self.parser_state = State::PresumptuousTag;
                self.token_length = Some(at + 2 - token_start);
                self.bytes_already_parsed = at + 2;
                return true;
            }
            if self.is_closing_tag == Some(false) && self.html[at + 1] == b'?' {
                let Some(closer_at) = strpos(&self.html, b">", at + 2) else {
                    self.parser_state = State::IncompleteInput;
                    return false;
                };
                let target_at = at + 2;
                let mut target_length = 0;
                let first = self.c(target_at);
                if first.is_ascii_alphabetic() || first == b'_' {
                    target_length = 1 + strspn(
                        &self.html,
                        b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_-",
                        target_at + 1,
                    );
                }
                let follower = self.c(target_at + target_length);
                let target = &self.html[target_at..(target_at + target_length).min(doc_length)];
                let is_valid_pi = target_length != 0
                    && (b" \t\x0c\r\n?>".contains(&follower) && follower != 0)
                    && !(target_length == 3 && target.eq_ignore_ascii_case(b"xml"))
                    && !(target_length == 14 && target.eq_ignore_ascii_case(b"xml-stylesheet"));
                if is_valid_pi {
                    let mut data_at = target_at + target_length;
                    data_at += strspn(&self.html, WHITESPACE, data_at);
                    let mut data_length = closer_at as isize - data_at as isize;
                    if data_length > 0 && self.html[closer_at - 1] == b'?' {
                        data_length -= 1;
                    }
                    self.parser_state = State::ProcessingInstruction;
                    self.tag_name_starts_at = Some(target_at);
                    self.tag_name_length = target_length;
                    self.token_length = Some(closer_at + 1 - token_start);
                    self.text_starts_at = data_at;
                    self.text_length = data_length.max(0) as usize;
                    self.bytes_already_parsed = closer_at + 1;
                    return true;
                }
                self.parser_state = State::Comment;
                self.comment_type = Some(CommentType::InvalidHtml);
                self.token_length = Some(closer_at + 1 - token_start);
                self.text_starts_at = token_start + 2;
                self.text_length = closer_at - self.text_starts_at;
                self.bytes_already_parsed = closer_at + 1;
                if self.token_length.unwrap_or(0) >= 5 && self.html[closer_at - 1] == b'?' {
                    let comment_text = &self.html
                        [token_start + 2..token_start + self.token_length.unwrap_or(0) - 2];
                    let mut pi = strspn(
                        comment_text,
                        b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ:_",
                        0,
                    );
                    if pi > 0 {
                        pi += strspn(
                            comment_text,
                            b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789:_-.",
                            pi,
                        );
                        self.comment_type = Some(CommentType::PiNodeLookalike);
                        self.tag_name_starts_at = Some(token_start + 2);
                        self.tag_name_length = pi;
                        self.text_starts_at += pi;
                        self.text_length -= pi + 1;
                    }
                }
                return true;
            }
            if self.is_closing_tag == Some(true) {
                if at + 3 > doc_length {
                    self.parser_state = State::IncompleteInput;
                    return false;
                }
                let Some(closer_at) = strpos(&self.html, b">", at + 2) else {
                    self.parser_state = State::IncompleteInput;
                    return false;
                };
                self.parser_state = State::FunkyComment;
                self.token_length = Some(closer_at + 1 - token_start);
                self.text_starts_at = token_start + 2;
                self.text_length = closer_at - self.text_starts_at;
                self.bytes_already_parsed = closer_at + 1;
                return true;
            }
            at += 1;
        }
        self.parser_state = State::TextNode;
        self.token_starts_at = Some(was_at);
        self.token_length = Some(doc_length - was_at);
        self.text_starts_at = was_at;
        self.text_length = doc_length - was_at;
        self.bytes_already_parsed = doc_length;
        true
    }

    fn parse_next_attribute(&mut self) -> bool {
        let doc_length = self.html.len();
        let skipped = strspn(&self.html, b" \t\x0c\r\n/", self.bytes_already_parsed);
        self.bytes_already_parsed += skipped;
        if self.bytes_already_parsed >= doc_length {
            self.parser_state = State::IncompleteInput;
            return false;
        }
        if self.html[self.bytes_already_parsed] == b'>' {
            if skipped > 0 && self.html[self.bytes_already_parsed - 1] == b'/' {
                self.has_self_closing_flag = true;
            }
            return false;
        }
        let at = self.bytes_already_parsed;
        let name_length = if self.html[at] == b'=' {
            1 + strcspn(&self.html, b"=/> \t\x0c\r\n", at + 1)
        } else {
            strcspn(&self.html, b"=/> \t\x0c\r\n", at)
        };
        if name_length == 0 || at + name_length >= doc_length {
            return false;
        }
        let attribute_start = at;
        let attribute_name = self.html[at..at + name_length].to_vec();
        self.bytes_already_parsed += name_length;
        if self.bytes_already_parsed >= doc_length {
            self.parser_state = State::IncompleteInput;
            return false;
        }
        self.skip_whitespace();
        if self.bytes_already_parsed >= doc_length {
            self.parser_state = State::IncompleteInput;
            return false;
        }
        let has_value = self.html[self.bytes_already_parsed] == b'=';
        let (value_start, value_length, attribute_end);
        if has_value {
            self.bytes_already_parsed += 1;
            self.skip_whitespace();
            if self.bytes_already_parsed >= doc_length {
                self.parser_state = State::IncompleteInput;
                return false;
            }
            match self.html[self.bytes_already_parsed] {
                quote @ (b'\'' | b'"') => {
                    value_start = self.bytes_already_parsed + 1;
                    let end = strpos(&self.html, &[quote], value_start).unwrap_or(doc_length);
                    value_length = end - value_start;
                    attribute_end = end + 1;
                    self.bytes_already_parsed = attribute_end;
                }
                _ => {
                    value_start = self.bytes_already_parsed;
                    value_length = strcspn(&self.html, b"> \t\x0c\r\n", value_start);
                    attribute_end = value_start + value_length;
                    self.bytes_already_parsed = attribute_end;
                }
            }
        } else {
            value_start = self.bytes_already_parsed;
            value_length = 0;
            attribute_end = attribute_start + name_length;
        }
        if attribute_end >= doc_length {
            self.parser_state = State::IncompleteInput;
            return false;
        }
        if self.is_closing_tag == Some(true) {
            return true;
        }
        let comparable = replace_null_fffd(&attribute_name).to_ascii_lowercase();
        let span = Span {
            start: attribute_start,
            length: attribute_end - attribute_start,
        };
        if !self.attributes.iter().any(|(n, _)| *n == comparable) {
            self.attributes.push((
                comparable,
                AttributeToken {
                    value_starts_at: value_start,
                    value_length,
                    start: span.start,
                    length: span.length,
                    is_true: !has_value,
                },
            ));
            return true;
        }
        match self
            .duplicate_attributes
            .iter_mut()
            .find(|(n, _)| *n == comparable)
        {
            Some(entry) => entry.1.push(span),
            None => self.duplicate_attributes.push((comparable, vec![span])),
        }
        true
    }

    fn skip_whitespace(&mut self) {
        self.bytes_already_parsed += strspn(&self.html, WHITESPACE, self.bytes_already_parsed);
    }

    fn after_tag(&mut self) {
        self.class_name_updates_to_attributes_updates();
        if self.lexical_updates.len() > 1000 {
            self.get_updated_html();
        }
        // Named updates become positional ones once the tag is left behind;
        // an update at or past the cursor flushes everything first.
        let mut moved = Vec::new();
        let snapshot: Vec<(UpdateKey, usize)> = self
            .lexical_updates
            .iter()
            .map(|(k, u)| (k.clone(), u.start))
            .collect();
        let mut flushed = false;
        for (key, start) in snapshot {
            if start >= self.bytes_already_parsed {
                // Re-apply positional moves made so far, then flush.
                self.relocate_named(&moved);
                self.get_updated_html();
                flushed = true;
                break;
            }
            if let UpdateKey::Name(name) = key {
                moved.push(name);
            }
        }
        if !flushed {
            self.relocate_named(&moved);
        }
        self.token_starts_at = None;
        self.token_length = None;
        self.has_self_closing_flag = false;
        self.tag_name_starts_at = None;
        self.tag_name_length = 0;
        self.text_starts_at = 0;
        self.text_length = 0;
        self.is_closing_tag = None;
        self.attributes.clear();
        self.comment_type = None;
        self.text_node_classification = TextClassification::Generic;
        self.duplicate_attributes.clear();
    }

    /// `$this->lexical_updates[] = $update; unset($this->lexical_updates[$name])`.
    fn relocate_named(&mut self, names: &[Vec<u8>]) {
        for name in names {
            if let Some(pos) = self
                .lexical_updates
                .iter()
                .position(|(k, _)| matches!(k, UpdateKey::Name(n) if n == name))
            {
                let (_, update) = self.lexical_updates.remove(pos);
                self.lexical_updates.push((UpdateKey::Index, update));
            }
        }
    }

    fn named_update(&self, name: &[u8]) -> Option<&Replacement> {
        self.lexical_updates
            .iter()
            .find(|(k, _)| matches!(k, UpdateKey::Name(n) if n == name))
            .map(|(_, u)| u)
    }
    fn set_named_update(&mut self, name: &[u8], update: Replacement) {
        match self
            .lexical_updates
            .iter_mut()
            .find(|(k, _)| matches!(k, UpdateKey::Name(n) if n == name))
        {
            Some(entry) => entry.1 = update,
            None => self
                .lexical_updates
                .push((UpdateKey::Name(name.to_vec()), update)),
        }
    }
    fn remove_named_update(&mut self, name: &[u8]) {
        self.lexical_updates
            .retain(|(k, _)| !matches!(k, UpdateKey::Name(n) if n == name));
    }
    fn attribute(&self, name: &[u8]) -> Option<AttributeToken> {
        self.attributes
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, a)| *a)
    }

    fn class_name_updates_to_attributes_updates(&mut self) {
        if self.classname_updates.is_empty() {
            return;
        }
        let existing = match self.get_enqueued_attribute_value(b"class") {
            Enqueued::Null | Enqueued::True => Some(Vec::new()),
            Enqueued::Value(v) => Some(v),
            Enqueued::None => None,
        };
        let existing = match existing {
            Some(v) => v,
            None => match self.attribute(b"class") {
                Some(attribute) => self.get_decoded_attribute_value(attribute),
                None => Vec::new(),
            },
        };
        let mut class: Vec<u8> = Vec::new();
        let mut at = 0;
        let mut modified = false;
        let mut seen: Vec<Vec<u8>> = Vec::new();
        let quirks = self.quirks_mode;
        let to_remove: Vec<Vec<u8>> = self
            .classname_updates
            .iter()
            .filter(|(_, add)| !*add)
            .map(|(n, _)| {
                if quirks {
                    n.to_ascii_lowercase()
                } else {
                    n.clone()
                }
            })
            .collect();
        while at < existing.len() {
            let ws_at = at;
            let ws_length = strspn(&existing, WHITESPACE, ws_at);
            at += ws_length;
            let name_length = strcspn(&existing, WHITESPACE, at);
            if name_length == 0 {
                break;
            }
            let name = existing[at..at + name_length].to_vec();
            let comparable = if quirks {
                name.to_ascii_lowercase()
            } else {
                name.clone()
            };
            at += name_length;
            if to_remove.contains(&comparable) {
                modified = true;
                continue;
            }
            if seen.contains(&comparable) {
                continue;
            }
            seen.push(comparable);
            if !class.is_empty() {
                class.extend_from_slice(&existing[ws_at..ws_at + ws_length]);
            }
            class.extend_from_slice(&name);
        }
        for (name, add) in self.classname_updates.clone() {
            let comparable = if quirks {
                name.to_ascii_lowercase()
            } else {
                name.clone()
            };
            if add && !seen.contains(&comparable) {
                modified = true;
                if !class.is_empty() {
                    class.push(b' ');
                }
                class.extend_from_slice(&name);
            }
        }
        self.classname_updates.clear();
        if !modified {
            return;
        }
        if !class.is_empty() {
            self.set_attribute(b"class", AttributeValue::Text(class));
        } else {
            self.remove_attribute(b"class");
        }
    }

    fn apply_attributes_updates(&mut self, shift_this_point: usize) -> isize {
        if self.lexical_updates.is_empty() {
            return 0;
        }
        let mut accumulated: isize = 0;
        // usort is stable: by start, then text (strcmp), then length.
        self.lexical_updates.sort_by(|(_, a), (_, b)| {
            a.start
                .cmp(&b.start)
                .then_with(|| a.text.cmp(&b.text))
                .then_with(|| a.length.cmp(&b.length))
        });
        let mut copied = 0;
        let mut output = Vec::with_capacity(self.html.len());
        for (_, diff) in &self.lexical_updates {
            let shift = diff.text.len() as isize - diff.length;
            if diff.start < self.bytes_already_parsed {
                self.bytes_already_parsed = (self.bytes_already_parsed as isize + shift) as usize;
            }
            if diff.start < shift_this_point {
                accumulated += shift;
            }
            if diff.start >= copied {
                output.extend_from_slice(&self.html[copied..diff.start]);
            }
            output.extend_from_slice(&diff.text);
            copied = (diff.start as isize + diff.length).max(0) as usize;
        }
        output.extend_from_slice(self.html.get(copied..).unwrap_or_default());
        self.html = output;
        let updates: Vec<Replacement> = self
            .lexical_updates
            .iter()
            .map(|(_, u)| u.clone())
            .collect();
        let mut released = Vec::new();
        for (name, bookmark) in self.bookmarks.iter_mut() {
            let bookmark_end = bookmark.start + bookmark.length;
            let mut head: isize = 0;
            let mut tail: isize = 0;
            let mut release = false;
            for diff in &updates {
                let diff_end = (diff.start as isize + diff.length).max(0) as usize;
                if bookmark.start < diff.start && bookmark_end < diff.start {
                    break;
                }
                if bookmark.start >= diff.start && bookmark_end < diff_end {
                    release = true;
                    break;
                }
                let delta = diff.text.len() as isize - diff.length;
                if bookmark.start >= diff.start {
                    head += delta;
                }
                if bookmark_end >= diff_end {
                    tail += delta;
                }
            }
            if release {
                released.push(name.clone());
                continue;
            }
            bookmark.start = (bookmark.start as isize + head) as usize;
            bookmark.length = (bookmark.length as isize + tail - head) as usize;
        }
        for name in released {
            self.release_bookmark(&name);
        }
        self.lexical_updates.clear();
        accumulated
    }

    pub fn seek(&mut self, name: &[u8]) -> bool {
        match self.seek_prepare(name) {
            SeekPrep::Return(result) => result,
            SeekPrep::Advance => self.next_token(),
        }
    }

    /// Everything seek() does before its final `$this->next_token()`, which
    /// subclasses override (WP_HTML_Processor::next_token runs the parser).
    pub(crate) fn seek_prepare(&mut self, name: &[u8]) -> SeekPrep {
        let Some(bookmark) = self
            .bookmarks
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, s)| *s)
        else {
            self.notice("WP_HTML_Tag_Processor::seek", "Unknown bookmark name.");
            return SeekPrep::Return(false);
        };
        if self.token_starts_at == Some(bookmark.start)
            && self.token_length == Some(bookmark.length)
        {
            return SeekPrep::Return(true);
        }
        self.seek_count += 1;
        if self.seek_count > MAX_SEEK_OPS {
            self.notice(
                "WP_HTML_Tag_Processor::seek",
                "Too many calls to seek() - this can lead to performance issues.",
            );
            return SeekPrep::Return(false);
        }
        self.get_updated_html();
        let Some(bookmark) = self
            .bookmarks
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, s)| *s)
        else {
            return SeekPrep::Return(false);
        };
        self.bytes_already_parsed = bookmark.start;
        self.parser_state = State::Ready;
        SeekPrep::Advance
    }

    fn get_enqueued_attribute_value(&self, comparable: &[u8]) -> Enqueued {
        if self.parser_state != State::MatchedTag {
            return Enqueued::None;
        }
        let Some(update) = self.named_update(comparable) else {
            return Enqueued::None;
        };
        let text = &update.text;
        if text.is_empty() {
            return Enqueued::Null;
        }
        let Some(equals_at) = text.iter().position(|c| *c == b'=') else {
            return Enqueued::True;
        };
        // substr($text, $equals_at + 2, -1)
        let start = (equals_at + 2).min(text.len());
        let end = text.len().saturating_sub(1);
        let value = if start < end {
            &text[start..end]
        } else {
            &[][..]
        };
        Enqueued::Value(decoder::decode_attribute(value))
    }

    /// get_attribute(): None for absent, [`Attribute::True`] for boolean.
    pub fn get_attribute(&mut self, name: &[u8]) -> Option<Attribute> {
        if self.parser_state != State::MatchedTag {
            return None;
        }
        let comparable = name.to_ascii_lowercase();
        if comparable == b"class" {
            self.class_name_updates_to_attributes_updates();
        }
        match self.get_enqueued_attribute_value(&comparable) {
            Enqueued::None => {}
            Enqueued::Null => return None,
            Enqueued::True => return Some(Attribute::True),
            Enqueued::Value(v) => return Some(Attribute::Value(v)),
        }
        let attribute = self.attribute(&comparable)?;
        if attribute.is_true {
            return Some(Attribute::True);
        }
        Some(Attribute::Value(
            self.get_decoded_attribute_value(attribute),
        ))
    }

    fn get_decoded_attribute_value(&self, attribute: AttributeToken) -> Vec<u8> {
        let raw = &self.html
            [attribute.value_starts_at..attribute.value_starts_at + attribute.value_length];
        decoder::decode_attribute(&replace_null_fffd(&normalize_newlines(raw)))
    }

    pub fn get_attribute_names_with_prefix(&mut self, prefix: &[u8]) -> Option<Vec<Vec<u8>>> {
        if self.parser_state != State::MatchedTag || self.is_closing_tag == Some(true) {
            return None;
        }
        let comparable = prefix.to_ascii_lowercase();
        let has_class = self.attribute(b"class").is_some();
        if comparable.is_empty() || b"class".starts_with(&comparable) {
            let flush = self
                .classname_updates
                .iter()
                .any(|(_, add)| (has_class && !*add) || (!has_class && *add));
            if flush {
                self.class_name_updates_to_attributes_updates();
            }
        }
        let mut additions = Vec::new();
        let mut removals = Vec::new();
        for (key, update) in &self.lexical_updates {
            let UpdateKey::Name(name) = key else { continue };
            if name == b"modifiable text" {
                continue;
            }
            if update.text.is_empty() {
                removals.push(name.clone());
            } else if self.attribute(name).is_none() && name.starts_with(&comparable) {
                additions.push(name.clone());
            }
        }
        let matches = self
            .attributes
            .iter()
            .filter(|(n, _)| n.starts_with(&comparable) && !removals.contains(n))
            .map(|(n, _)| n.clone());
        additions.extend(matches);
        Some(additions)
    }

    pub fn get_tag(&self) -> Option<Vec<u8>> {
        let start = self.tag_name_starts_at?;
        // substr() truncates at the end of the document instead of failing.
        let from = start.min(self.html.len());
        let to = (start + self.tag_name_length).min(self.html.len());
        let name = replace_null_fffd(&self.html[from..to]);
        match self.parser_state {
            State::MatchedTag => Some(name.to_ascii_uppercase()),
            State::ProcessingInstruction => Some(name),
            State::Comment if self.comment_type == Some(CommentType::PiNodeLookalike) => Some(name),
            _ => None,
        }
    }

    /// get_qualified_tag_name
    pub fn get_qualified_tag_name(&self) -> Option<Vec<u8>> {
        let tag = self.get_tag()?;
        Some(crate::qualified::qualified_tag_name(
            self.get_namespace(),
            &tag,
        ))
    }

    /// get_qualified_attribute_name
    pub fn get_qualified_attribute_name(&self, attribute_name: &[u8]) -> Option<Vec<u8>> {
        if self.parser_state != State::MatchedTag {
            return None;
        }
        Some(crate::qualified::qualified_attribute_name(
            self.get_namespace(),
            attribute_name,
        ))
    }

    /// get_doctype_info
    pub fn get_doctype_info(&self) -> Option<crate::doctype::DoctypeInfo> {
        if self.parser_state != State::Doctype {
            return None;
        }
        let start = self.token_starts_at?;
        let length = self.token_length?;
        crate::doctype::DoctypeInfo::from_doctype_token(self.html.get(start..start + length)?)
    }

    pub fn has_self_closing_flag(&self) -> bool {
        self.parser_state == State::MatchedTag && self.has_self_closing_flag
    }
    pub fn is_tag_closer(&self) -> bool {
        self.parser_state == State::MatchedTag
            && self.is_closing_tag == Some(true)
            && self.get_tag().as_deref() != Some(b"BR")
    }

    pub fn get_token_type(&self) -> Option<Vec<u8>> {
        match self.parser_state {
            State::MatchedTag => Some(b"#tag".to_vec()),
            State::Doctype => Some(b"#doctype".to_vec()),
            _ => self.get_token_name(),
        }
    }
    pub fn get_token_name(&self) -> Option<Vec<u8>> {
        Some(match self.parser_state {
            State::MatchedTag => return self.get_tag(),
            State::TextNode => b"#text".to_vec(),
            State::CdataNode => b"#cdata-section".to_vec(),
            State::Comment => b"#comment".to_vec(),
            State::Doctype => b"html".to_vec(),
            State::PresumptuousTag => b"#presumptuous-tag".to_vec(),
            State::FunkyComment => b"#funky-comment".to_vec(),
            State::ProcessingInstruction => b"#processing-instruction".to_vec(),
            _ => return None,
        })
    }
    pub fn get_comment_type(&self) -> Option<CommentType> {
        if self.parser_state != State::Comment {
            return None;
        }
        self.comment_type
    }
    pub fn get_full_comment_text(&self) -> Option<Vec<u8>> {
        if self.parser_state == State::FunkyComment {
            return Some(self.get_modifiable_text());
        }
        if self.parser_state != State::Comment {
            return None;
        }
        let text = self.get_modifiable_text();
        Some(match self.get_comment_type()? {
            CommentType::HtmlComment | CommentType::AbruptlyClosed => text,
            CommentType::CdataLookalike => [b"[CDATA[".as_slice(), &text, b"]]"].concat(),
            CommentType::PiNodeLookalike => [
                b"?".as_slice(),
                &self.get_tag().unwrap_or_default(),
                &text,
                b"?",
            ]
            .concat(),
            CommentType::InvalidHtml => {
                let preceding = self.c(self.text_starts_at.wrapping_sub(1));
                if preceding == b'?' {
                    [b"?".as_slice(), &text].concat()
                } else {
                    text
                }
            }
        })
    }

    pub fn subdivide_text_appropriately(&mut self) -> bool {
        if self.parser_state != State::TextNode {
            return false;
        }
        self.text_node_classification = TextClassification::Generic;
        let start = self.text_starts_at;
        let end = start + self.text_length;
        let leading_nulls = self.html[start..end]
            .iter()
            .take_while(|c| **c == 0)
            .count();
        if leading_nulls > 0 {
            self.token_length = Some(leading_nulls);
            self.text_length = leading_nulls;
            self.bytes_already_parsed = self.token_starts_at.unwrap_or(0) + leading_nulls;
            self.text_node_classification = TextClassification::NullSequence;
            return true;
        }
        let mut at = start;
        while at < end {
            at += self.html[at..end]
                .iter()
                .take_while(|c| WHITESPACE.contains(c))
                .count();
            if at < end
                && self.html[at] == b'&'
                && let Some(reference) =
                    decoder::read_character_reference(Context::Data, &self.html, at)
                && reference.bytes.len() == 1
                && WHITESPACE.contains(&reference.bytes[0])
            {
                at += reference.length;
                continue;
            }
            break;
        }
        if at > start {
            let length = at - start;
            self.text_length = length;
            self.token_length = Some(length);
            self.bytes_already_parsed = at;
            self.text_node_classification = TextClassification::Whitespace;
            return true;
        }
        false
    }

    pub fn get_modifiable_text(&self) -> Vec<u8> {
        let update = self.named_update(b"modifiable text");
        if update.is_none() && self.text_length == 0 {
            return Vec::new();
        }
        let mut text = match update {
            Some(u) => u.text.clone(),
            None => self.html[self.text_starts_at..self.text_starts_at + self.text_length].to_vec(),
        };
        if update.is_some() && self.parser_state == State::ProcessingInstruction {
            let lead = strspn(&text, WHITESPACE, 0);
            text = text
                [lead.min(text.len())..text.len().saturating_sub(2).max(lead.min(text.len()))]
                .to_vec();
        }
        let text = normalize_newlines(&text);
        if matches!(
            self.parser_state,
            State::CdataNode
                | State::Comment
                | State::Doctype
                | State::FunkyComment
                | State::ProcessingInstruction
        ) {
            return replace_null_fffd(&text);
        }
        let tag_name = self.get_token_name().unwrap_or_default();
        if matches!(
            tag_name.as_slice(),
            b"SCRIPT" | b"IFRAME" | b"NOEMBED" | b"NOFRAMES" | b"STYLE" | b"XMP"
        ) {
            return replace_null_fffd(&text);
        }
        let mut decoded = decoder::decode_text_node(&text);
        if decoded.first() == Some(&b'\n')
            && ((self.skip_newline_at == self.token_starts_at && tag_name == b"#text")
                || tag_name == b"TEXTAREA")
        {
            decoded.remove(0);
        }
        if tag_name == b"#text" && self.parsing_namespace == "html" {
            decoded.retain(|c| *c != 0);
            decoded
        } else {
            replace_null_fffd(&decoded)
        }
    }

    /// set_modifiable_text for text nodes and HTML comments.
    pub fn set_modifiable_text(&mut self, content: &[u8]) -> bool {
        const FN: &str = "WP_HTML_Tag_Processor::set_modifiable_text";
        if self.parser_state == State::TextNode {
            let update = Replacement {
                start: self.text_starts_at,
                length: self.text_length as isize,
                text: escape_text(content),
            };
            self.set_named_update(b"modifiable text", update);
            return true;
        }
        if self.parser_state == State::Comment
            && self.comment_type == Some(CommentType::HtmlComment)
        {
            // preg_match('/^-?>|--!?>/')
            let closes = content.starts_with(b">")
                || content.starts_with(b"->")
                || content.windows(3).any(|w| w == b"-->")
                || content.windows(4).any(|w| w == b"--!>");
            if closes {
                self.notice(FN, "Comment text cannot contain a comment closer.");
                return false;
            }
            let update = Replacement {
                start: self.text_starts_at,
                length: self.text_length as isize,
                text: content.to_vec(),
            };
            self.set_named_update(b"modifiable text", update);
            return true;
        }
        if self.parser_state == State::ProcessingInstruction {
            if content.contains(&b'>') {
                self.notice(FN, "Processing instruction data cannot contain \">\".");
                return false;
            }
            if content.first().is_some_and(|c| WHITESPACE.contains(c)) {
                self.notice(
                    FN,
                    "Processing instruction data cannot start with whitespace. Try ltrim( $plaintext_content, \" \\t\\f\\r\\n\" ).",
                );
                return false;
            }
            let data_at = self.tag_name_starts_at.unwrap_or(0) + self.tag_name_length;
            let token_end = self.token_starts_at.unwrap_or(0) + self.token_length.unwrap_or(0);
            let update = Replacement {
                start: data_at,
                length: token_end.saturating_sub(data_at) as isize,
                text: [b" ".as_slice(), content, b"?>"].concat(),
            };
            self.set_named_update(b"modifiable text", update);
            return true;
        }
        if self.parser_state != State::MatchedTag || self.parsing_namespace != "html" {
            self.notice(FN, "This token does not support setting modifiable text.");
            return false;
        }
        let tag = self.get_tag().unwrap_or_default();
        let raw_update = |this: &mut Self, text: Vec<u8>| {
            let update = Replacement {
                start: this.text_starts_at,
                length: this.text_length as isize,
                text,
            };
            this.set_named_update(b"modifiable text", update);
        };
        match tag.as_slice() {
            b"SCRIPT" => {
                if let Some(kind) = self.get_script_content_type() {
                    let _ = kind;
                    raw_update(self, escape_javascript_script_contents(content));
                    return true;
                }
                let lower = content.to_ascii_lowercase();
                if lower.windows(7).any(|w| w == b"<script")
                    || lower.windows(8).any(|w| w == b"</script")
                {
                    self.notice(
                        FN,
                        "SCRIPT text with an unrecognized content type cannot contain a SCRIPT tag. Apply the escaping appropriate for the content type.",
                    );
                    return false;
                }
                raw_update(self, content.to_vec());
                true
            }
            b"IFRAME" | b"NOEMBED" | b"NOFRAMES" | b"XMP" => {
                let mut closer = b"</".to_vec();
                closer.extend_from_slice(&tag);
                let lower = content.to_ascii_lowercase();
                let closer_lower = closer.to_ascii_lowercase();
                if lower
                    .windows(closer_lower.len())
                    .any(|w| w == closer_lower.as_slice())
                {
                    self.notice(
                        FN,
                        &format!(
                            "{} text cannot contain its own closing tag.",
                            String::from_utf8_lossy(&tag)
                        ),
                    );
                    return false;
                }
                raw_update(self, content.to_vec());
                true
            }
            b"STYLE" => {
                // ~</(?P<TAG_NAME>style)~i  =>  \3c\2f{TAG_NAME}
                let text = replace_closer(content, b"style", |name| {
                    [b"\\3c\\2f".as_slice(), name].concat()
                });
                raw_update(self, text);
                true
            }
            b"TEXTAREA" | b"TITLE" => {
                let name = tag.to_ascii_lowercase();
                let mut text = replace_closer(content, &name, |matched| {
                    [b"&lt;/".as_slice(), matched].concat()
                });
                if tag == b"TEXTAREA" && matches!(text.first(), Some(b'\n' | b'\r')) {
                    text.insert(0, b'\n');
                }
                raw_update(self, text);
                true
            }
            _ => {
                self.notice(
                    FN,
                    "Only the IFRAME, NOEMBED, NOFRAMES, SCRIPT, STYLE, TEXTAREA, TITLE, and XMP tags support setting modifiable text.",
                );
                false
            }
        }
    }

    /// get_script_content_type(): `Some` for JavaScript and JSON content.
    fn get_script_content_type(&mut self) -> Option<&'static str> {
        if self.get_tag().as_deref() != Some(b"SCRIPT") || self.parsing_namespace != "html" {
            return None;
        }
        let kind = self.get_attribute(b"type");
        let lang = self.get_attribute(b"language");
        let empty_value =
            |a: &Option<Attribute>| matches!(a, Some(Attribute::Value(v)) if v.is_empty());
        if kind == Some(Attribute::True) || empty_value(&kind) {
            return Some("javascript");
        }
        if kind.is_none() && (lang.is_none() || lang == Some(Attribute::True) || empty_value(&lang))
        {
            return Some("javascript");
        }
        let type_string: Vec<u8> = match &kind {
            Some(Attribute::Value(value)) => {
                let start = value
                    .iter()
                    .position(|c| !WHITESPACE.contains(c))
                    .unwrap_or(value.len());
                let end = value
                    .iter()
                    .rposition(|c| !WHITESPACE.contains(c))
                    .map_or(start, |e| e + 1);
                value[start..end].to_vec()
            }
            _ => {
                // "text/{$lang}": a boolean language attribute reads as "1".
                let lang_text = match &lang {
                    Some(Attribute::Value(v)) => v.clone(),
                    Some(Attribute::True) => b"1".to_vec(),
                    None => Vec::new(),
                };
                [b"text/".as_slice(), &lang_text].concat()
            }
        }
        .to_ascii_lowercase();
        match type_string.as_slice() {
            b"application/ecmascript"
            | b"application/javascript"
            | b"application/x-ecmascript"
            | b"application/x-javascript"
            | b"text/ecmascript"
            | b"text/javascript"
            | b"text/javascript1.0"
            | b"text/javascript1.1"
            | b"text/javascript1.2"
            | b"text/javascript1.3"
            | b"text/javascript1.4"
            | b"text/javascript1.5"
            | b"text/jscript"
            | b"text/livescript"
            | b"text/x-ecmascript"
            | b"text/x-javascript"
            | b"module" => Some("javascript"),
            b"importmap" | b"speculationrules" | b"application/json" | b"text/json" => Some("json"),
            _ => None,
        }
    }

    /// set_attribute with plain escaping. URI attributes need esc_url; use
    /// [`Self::set_attribute_with`] from a layer that has the URL escaper.
    pub fn set_attribute(&mut self, name: &[u8], value: AttributeValue) -> bool {
        self.set_attribute_with(name, value, None)
    }

    /// set_attribute; `uri_escape` is esc_url for wp_kses_uri_attributes names.
    pub fn set_attribute_with(
        &mut self,
        name: &[u8],
        value: AttributeValue,
        uri_escape: Option<&mut UriEscape<'_>>,
    ) -> bool {
        if self.parser_state != State::MatchedTag || self.is_closing_tag == Some(true) {
            return false;
        }
        if name.is_empty()
            || name.iter().any(|c| b"\"'>&</ =".contains(c) || *c < 0x20)
            || has_noncharacters(name)
        {
            self.notice(
                "WP_HTML_Tag_Processor::set_attribute",
                "Invalid attribute name.",
            );
            return false;
        }
        let updated = match value {
            AttributeValue::Bool(false) => return self.remove_attribute(name),
            AttributeValue::Bool(true) => name.to_vec(),
            AttributeValue::Text(value) => {
                let escaped = match uri_escape {
                    Some(escape) => escape(&value),
                    None => escape_text(&value),
                };
                if escaped.is_empty() && !value.is_empty() {
                    return false;
                }
                [name, b"=\"", &escaped, b"\""].concat()
            }
        };
        let comparable = name.to_ascii_lowercase();
        let update = match self.attribute(&comparable) {
            Some(existing) => Replacement {
                start: existing.start,
                length: existing.length as isize,
                text: updated,
            },
            None => Replacement {
                start: self.tag_name_starts_at.unwrap_or(0) + self.tag_name_length,
                length: 0,
                text: [b" ".as_slice(), &updated].concat(),
            },
        };
        self.set_named_update(&comparable, update);
        if comparable == b"class" && !self.classname_updates.is_empty() {
            self.classname_updates.clear();
        }
        true
    }

    pub fn remove_attribute(&mut self, name: &[u8]) -> bool {
        if self.parser_state != State::MatchedTag || self.is_closing_tag == Some(true) {
            return false;
        }
        let name = name.to_ascii_lowercase();
        if name == b"class" && !self.classname_updates.is_empty() {
            self.classname_updates.clear();
        }
        let Some(attribute) = self.attribute(&name) else {
            self.remove_named_update(&name);
            return false;
        };
        self.set_named_update(
            &name,
            Replacement {
                start: attribute.start,
                length: attribute.length as isize,
                text: Vec::new(),
            },
        );
        let duplicates = self
            .duplicate_attributes
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, spans)| spans.clone())
            .unwrap_or_default();
        for span in duplicates {
            self.lexical_updates.push((
                UpdateKey::Index,
                Replacement {
                    start: span.start,
                    length: span.length as isize,
                    text: Vec::new(),
                },
            ));
        }
        true
    }

    fn class_update(&mut self, class_name: &[u8], add: bool) -> bool {
        if self.parser_state != State::MatchedTag || self.is_closing_tag == Some(true) {
            return false;
        }
        let quirks = self.quirks_mode;
        let existing = self.classname_updates.iter_mut().find(|(n, _)| {
            if quirks {
                n.len() == class_name.len() && n.eq_ignore_ascii_case(class_name)
            } else {
                n == class_name
            }
        });
        match existing {
            Some(entry) => entry.1 = add,
            None => self.classname_updates.push((class_name.to_vec(), add)),
        }
        true
    }
    pub fn add_class(&mut self, class_name: &[u8]) -> bool {
        self.class_update(class_name, true)
    }
    pub fn remove_class(&mut self, class_name: &[u8]) -> bool {
        self.class_update(class_name, false)
    }

    /// `WP_HTML_Tag_Processor::__toString()`
    pub fn to_string_bytes(&mut self) -> Vec<u8> {
        self.get_updated_html()
    }

    /// `WP_HTML_Tag_Processor::__wakeup()`
    pub fn wakeup() -> Result<(), (&'static str, &'static str)> {
        Err((
            "LogicException",
            "WP_HTML_Tag_Processor should never be unserialized",
        ))
    }

    pub fn get_updated_html(&mut self) -> Vec<u8> {
        if self.classname_updates.is_empty() && self.lexical_updates.is_empty() {
            return self.html.clone();
        }
        let mut before = self.token_starts_at.unwrap_or(0);
        self.class_name_updates_to_attributes_updates();
        before = (before as isize + self.apply_attributes_updates(before)) as usize;
        self.bytes_already_parsed = before;
        self.base_class_next_token();
        self.html.clone()
    }

    fn parse_query(&mut self, query: Option<&Query>) {
        if let Some(q) = query
            && self.last_query.as_ref() == Some(&Some(q.clone()))
        {
            return;
        }
        self.last_query = Some(query.cloned());
        self.sought_tag_name = None;
        self.sought_class_name = None;
        self.sought_match_offset = 1;
        self.stop_on_tag_closers = false;
        if let Some(q) = query {
            self.sought_tag_name = q.tag_name.clone();
            self.sought_class_name = q.class_name.clone();
            if q.match_offset > 0 {
                self.sought_match_offset = q.match_offset;
            }
            self.stop_on_tag_closers = q.visit_closers;
        }
    }

    fn matches(&mut self) -> bool {
        if self.is_closing_tag == Some(true) && !self.stop_on_tag_closers {
            return false;
        }
        if let Some(sought) = self.sought_tag_name.clone() {
            let tag = self.get_tag().unwrap_or_default();
            if sought.len() != tag.len() || !tag.eq_ignore_ascii_case(&sought) {
                return false;
            }
        }
        if let Some(class) = self.sought_class_name.clone()
            && self.has_class(&class) != Some(true)
        {
            return false;
        }
        true
    }
}

enum Enqueued {
    None,
    Null,
    True,
    Value(Vec<u8>),
}
