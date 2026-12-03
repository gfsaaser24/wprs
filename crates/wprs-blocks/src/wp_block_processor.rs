//! wp-includes/class-wp-block-processor.php: WP_Block_Processor, the
//! streaming block delimiter scanner (7.1.4). Byte offsets; the source text
//! is never copied.
use wprs_php::{Key, PhpArray, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delimiter {
    Opener,
    Closer,
    Void,
}

impl Delimiter {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Opener => "opener",
            Self::Closer => "closer",
            Self::Void => "void",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Ready,
    Matched,
    HtmlSpan,
    Complete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StackOp {
    Void,
    Push,
    Pop,
}

/// `get_last_error()`: the only error the processor reports.
pub const INCOMPLETE_INPUT: &str = "incomplete-input";

pub struct BlockProcessor<'a> {
    last_error: Option<&'static str>,
    last_json_error: i64,
    source_text: &'a [u8],
    matched_delimiter_at: usize,
    matched_delimiter_length: usize,
    after_previous_delimiter: usize,
    namespace_at: usize,
    name_at: usize,
    name_length: usize,
    has_closing_flag: bool,
    json_at: usize,
    json_length: usize,
    state: State,
    kind: Option<Delimiter>,
    was_void: bool,
    open_blocks_at: Vec<usize>,
    open_blocks_length: Vec<usize>,
    next_stack_op: Option<StackOp>,
}

/// The delimiter `next_token()` matched, as PHP's locals hold it at `break`.
struct Found {
    comment_opening_at: usize,
    comment_closing_at: usize,
    has_closer: bool,
    has_void_flag: bool,
    namespace_at: usize,
    name_at: usize,
    name_length: usize,
    json_at: usize,
    json_length: usize,
}

const WHITESPACE: &[u8] = b" \t\x0c\r\n";

fn strspn(text: &[u8], set: &[u8], at: usize) -> usize {
    text.get(at..).map_or(0, |rest| {
        rest.iter().take_while(|b| set.contains(b)).count()
    })
}

fn strpos(text: &[u8], needle: &[u8], at: usize) -> Option<usize> {
    if at > text.len() {
        return None;
    }
    text[at..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| p + at)
}

fn is_name_byte(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_'
}

/// WP_Block_Processor::normalize_block_type()
pub fn normalize_block_type(block_type: &[u8]) -> Vec<u8> {
    if block_type.contains(&b'/') {
        block_type.to_vec()
    } else {
        [b"core/".as_slice(), block_type].concat()
    }
}

/// strcspn( $text, '/', $at, $length ), with PHP's clamping of the span.
fn strcspn_slash(text: &[u8], at: usize, length: usize) -> usize {
    let start = at.min(text.len());
    let end = (at + length).min(text.len());
    text[start..end].iter().take_while(|b| **b != b'/').count()
}

/// substr_compare( $main, $needle, $offset, $length ) === 0: PHP compares at
/// most `length` bytes of each side.
fn substr_equal(main: &[u8], needle: &[u8], offset: usize, length: usize) -> bool {
    let a = main.get(offset..).unwrap_or(&[]);
    let a = &a[..a.len().min(length)];
    let b = &needle[..needle.len().min(length)];
    a == b
}

/// WP_Block_Processor::are_equal_block_types()
pub fn are_equal_block_types(
    a_text: &[u8],
    a_at: usize,
    a_length: usize,
    b_text: &[u8],
    b_at: usize,
    b_length: usize,
) -> bool {
    let a_ns_length = strcspn_slash(a_text, a_at, a_length);
    let b_ns_length = strcspn_slash(b_text, b_at, b_length);
    let a_has_ns = a_ns_length != a_length;
    let b_has_ns = b_ns_length != b_length;
    let substr = |text: &[u8], at: usize, len: usize| -> Vec<u8> {
        let start = at.min(text.len());
        text[start..(start + len).min(text.len())].to_vec()
    };
    if a_has_ns && b_has_ns {
        if a_length != b_length {
            return false;
        }
        let a_block_type = substr(a_text, a_at, a_length);
        return substr_equal(b_text, &a_block_type, b_at, b_length);
    }
    if a_has_ns {
        let b_block_type = [b"core/".as_slice(), &substr(b_text, b_at, b_length)].concat();
        return b_block_type.len() == a_length
            && substr_equal(a_text, &b_block_type, a_at, a_length);
    }
    if b_has_ns {
        let a_block_type = [b"core/".as_slice(), &substr(a_text, a_at, a_length)].concat();
        return a_block_type.len() == b_length
            && substr_equal(b_text, &a_block_type, b_at, b_length);
    }
    if a_length != b_length {
        return false;
    }
    let a_name = substr(a_text, a_at, a_length);
    substr_equal(b_text, &a_name, b_at, b_length)
}

/// The array extract_full_block_and_advance() returns.
fn block_array(
    name: Option<Vec<u8>>,
    attrs: Value,
    inner: Vec<Value>,
    html: Vec<u8>,
    content: Vec<Value>,
) -> Value {
    let mut array = PhpArray::new();
    let key = |s: &str| Key::String(s.as_bytes().to_vec());
    let list = |items: Vec<Value>| {
        let mut list = PhpArray::new();
        for (i, item) in items.into_iter().enumerate() {
            list.insert(Key::Int(i as i64), item);
        }
        Value::Array(list)
    };
    array.insert(key("blockName"), name.map_or(Value::Null, Value::String));
    array.insert(key("attrs"), attrs);
    array.insert(key("innerBlocks"), list(inner));
    array.insert(key("innerHTML"), Value::String(html));
    array.insert(key("innerContent"), list(content));
    Value::Array(array)
}

impl<'a> BlockProcessor<'a> {
    pub fn new(source_text: &'a [u8]) -> Self {
        Self {
            last_error: None,
            last_json_error: 0,
            source_text,
            matched_delimiter_at: 0,
            matched_delimiter_length: 0,
            after_previous_delimiter: 0,
            namespace_at: 0,
            name_at: 0,
            name_length: 0,
            has_closing_flag: false,
            json_at: 0,
            json_length: 0,
            state: State::Ready,
            kind: None,
            was_void: false,
            open_blocks_at: Vec::new(),
            open_blocks_length: Vec::new(),
            next_stack_op: None,
        }
    }

    /// next_block( $block_type )
    pub fn next_block(&mut self, block_type: Option<&[u8]>) -> bool {
        while self.next_delimiter(block_type) {
            if self.get_delimiter_type() != Some(Delimiter::Closer) {
                return true;
            }
        }
        false
    }

    /// next_delimiter( $block_name )
    pub fn next_delimiter(&mut self, block_name: Option<&[u8]>) -> bool {
        let Some(block_name) = block_name else {
            while self.next_token() {
                if !self.is_html() {
                    return true;
                }
            }
            return false;
        };
        while self.next_token() {
            if self.is_block_type(block_name) {
                return true;
            }
        }
        false
    }

    fn apply_stack_op(&mut self, op: Option<StackOp>) {
        match op {
            Some(StackOp::Void) => {
                self.was_void = true;
                self.open_blocks_at.push(self.namespace_at);
                self.open_blocks_length
                    .push(self.name_at + self.name_length - self.namespace_at);
            }
            Some(StackOp::Push) => {
                self.open_blocks_at.push(self.namespace_at);
                self.open_blocks_length
                    .push(self.name_at + self.name_length - self.namespace_at);
            }
            Some(StackOp::Pop) => {
                self.open_blocks_at.pop();
                self.open_blocks_length.pop();
            }
            None => {}
        }
    }

    fn incomplete(&mut self) -> bool {
        self.state = State::Complete;
        self.last_error = Some(INCOMPLETE_INPUT);
        false
    }

    /// next_token()
    pub fn next_token(&mut self) -> bool {
        if self.last_error.is_some() || self.state == State::Complete {
            return false;
        }
        if self.was_void {
            self.open_blocks_at.pop();
            self.open_blocks_length.pop();
            self.was_void = false;
        }
        let text = self.source_text;
        let end = text.len();

        if self.state == State::HtmlSpan {
            if self.matched_delimiter_at >= end {
                self.state = State::Complete;
                return false;
            }
            let op = self.next_stack_op.take();
            self.apply_stack_op(op);
            self.state = State::Matched;
            return true;
        }

        self.state = State::Ready;
        let after_prev_delimiter = self.matched_delimiter_at + self.matched_delimiter_length;
        let mut at = after_prev_delimiter;
        // The delimiter found, as PHP leaves its locals at the `break`.
        let mut found: Option<Found> = None;

        'scan: while at < end {
            let Some(comment_opening_at) = strpos(text, b"<!--", at) else {
                let backup = if text.ends_with(b"<!-") {
                    3
                } else if text.ends_with(b"<!") {
                    2
                } else if text.ends_with(b"<") {
                    1
                } else {
                    0
                };
                if after_prev_delimiter < end - backup {
                    self.state = State::HtmlSpan;
                    self.after_previous_delimiter = after_prev_delimiter;
                    self.matched_delimiter_at = end - backup;
                    self.matched_delimiter_length = backup;
                    self.open_blocks_at.push(after_prev_delimiter);
                    self.open_blocks_length.push(0);
                    self.was_void = true;
                    return true;
                }
                if backup > 0 {
                    return self.incomplete();
                }
                self.state = State::Complete;
                return false;
            };

            let opening_whitespace_at = comment_opening_at + 4;
            if opening_whitespace_at >= end {
                return self.incomplete();
            }
            let opening_whitespace_length = strspn(text, WHITESPACE, opening_whitespace_at);
            let mut wp_prefix_at = opening_whitespace_at + opening_whitespace_length;
            if wp_prefix_at >= end {
                return self.incomplete();
            }
            if opening_whitespace_length == 0 {
                at = self.find_html_comment_end(comment_opening_at, end);
                continue;
            }
            let mut has_closer = false;
            if text[wp_prefix_at] == b'/' {
                has_closer = true;
                wp_prefix_at += 1;
            }
            if wp_prefix_at < end && !substr_equal(text, b"wp:", wp_prefix_at, 3) {
                if (wp_prefix_at + 2 >= end && text.ends_with(b"wp"))
                    || (wp_prefix_at + 1 >= end && text.ends_with(b"w"))
                {
                    return self.incomplete();
                }
                at = self.find_html_comment_end(comment_opening_at, end);
                continue;
            }
            let namespace_at = wp_prefix_at + 3;
            if namespace_at >= end {
                return self.incomplete();
            }
            if !text[namespace_at].is_ascii_lowercase() {
                at = self.find_html_comment_end(comment_opening_at, end);
                continue;
            }
            let namespace_length = 1 + text[namespace_at + 1..]
                .iter()
                .take_while(|b| is_name_byte(**b))
                .count();
            let separator_at = namespace_at + namespace_length;
            if separator_at >= end {
                return self.incomplete();
            }
            let (name_at, name_length) = if text[separator_at] == b'/' {
                let name_at = separator_at + 1;
                if name_at >= end {
                    return self.incomplete();
                }
                if !text[name_at].is_ascii_lowercase() {
                    at = self.find_html_comment_end(comment_opening_at, end);
                    continue;
                }
                let name_length = 1 + text[name_at + 1..]
                    .iter()
                    .take_while(|b| is_name_byte(**b))
                    .count();
                (name_at, name_length)
            } else {
                (namespace_at, namespace_length)
            };
            if name_at + name_length >= end {
                return self.incomplete();
            }
            let after_name_whitespace_at = name_at + name_length;
            let after_name_whitespace_length = strspn(text, WHITESPACE, after_name_whitespace_at);
            let json_at = after_name_whitespace_at + after_name_whitespace_length;
            if json_at >= end {
                return self.incomplete();
            }
            if after_name_whitespace_length == 0 {
                at = self.find_html_comment_end(comment_opening_at, end);
                continue;
            }
            let has_json = text[json_at] == b'{';
            let mut json_length = 0;
            let Some(comment_closing_at) = strpos(text, b"-->", json_at) else {
                return self.incomplete();
            };
            let (has_void_flag, void_flag_length) = if text[comment_closing_at - 1] == b'/' {
                (true, 1)
            } else {
                (false, 0)
            };
            if !has_json {
                if after_name_whitespace_at + after_name_whitespace_length
                    == comment_closing_at - void_flag_length
                {
                    self.state = State::Matched;
                    found = Some(Found {
                        comment_opening_at,
                        comment_closing_at,
                        has_closer,
                        has_void_flag,
                        namespace_at,
                        name_at,
                        name_length,
                        json_at,
                        json_length,
                    });
                    break 'scan;
                }
                at = self.find_html_comment_end(comment_opening_at, end);
                continue;
            }
            let mut after_json_whitespace_length = 0;
            // for ( $char_at = closing - void - 1; $char_at > $json_at; $char_at-- )
            let mut char_at = comment_closing_at as isize - void_flag_length as isize - 1;
            while char_at > json_at as isize {
                match text[char_at as usize] {
                    b' ' | b'\t' | b'\x0c' | b'\r' | b'\n' => {
                        after_json_whitespace_length += 1;
                        char_at -= 1;
                    }
                    b'}' => {
                        json_length = char_at as usize - json_at + 1;
                        break;
                    }
                    _ => {
                        // `++$at; continue 3;`: rescan from one byte further.
                        at += 1;
                        continue 'scan;
                    }
                }
            }
            if json_length == 0 || after_json_whitespace_length == 0 {
                at = self.find_html_comment_end(comment_opening_at, end);
                continue;
            }
            self.state = State::Matched;
            found = Some(Found {
                comment_opening_at,
                comment_closing_at,
                has_closer,
                has_void_flag,
                namespace_at,
                name_at,
                name_length,
                json_at,
                json_length,
            });
            break;
        }

        let Some(Found {
            comment_opening_at,
            comment_closing_at,
            has_closer,
            has_void_flag,
            namespace_at,
            name_at,
            name_length,
            json_at,
            json_length,
        }) = found.filter(|_| self.state == State::Matched)
        else {
            self.state = State::Complete;
            return false;
        };

        self.after_previous_delimiter = after_prev_delimiter;
        self.matched_delimiter_at = comment_opening_at;
        self.matched_delimiter_length = comment_closing_at + 3 - comment_opening_at;
        self.namespace_at = namespace_at;
        self.name_at = name_at;
        self.name_length = name_length;
        self.json_at = json_at;
        self.json_length = json_length;
        if has_void_flag {
            self.kind = Some(Delimiter::Void);
            self.next_stack_op = Some(StackOp::Void);
        } else if has_closer {
            self.kind = Some(Delimiter::Closer);
            self.next_stack_op = Some(StackOp::Pop);
        } else {
            self.kind = Some(Delimiter::Opener);
            self.next_stack_op = Some(StackOp::Push);
        }
        self.has_closing_flag = has_closer;

        if comment_opening_at > after_prev_delimiter {
            self.state = State::HtmlSpan;
            self.open_blocks_at.push(after_prev_delimiter);
            self.open_blocks_length.push(0);
            self.was_void = true;
            return true;
        }
        let op = self.next_stack_op.take();
        self.apply_stack_op(op);
        true
    }

    /// get_breadcrumbs()
    pub fn get_breadcrumbs(&self) -> Vec<Vec<u8>> {
        let mut crumbs: Vec<Vec<u8>> = self
            .open_blocks_at
            .iter()
            .zip(&self.open_blocks_length)
            .map(|(at, length)| {
                let start = (*at).min(self.source_text.len());
                let end = (at + length).min(self.source_text.len());
                normalize_block_type(&self.source_text[start..end])
            })
            .collect();
        if let (Some(last), Some(0)) = (crumbs.last_mut(), self.open_blocks_length.last()) {
            *last = b"#html".to_vec();
        }
        crumbs
    }

    /// get_depth()
    pub fn get_depth(&self) -> usize {
        self.open_blocks_at.len()
    }

    /// extract_full_block_and_advance()
    pub fn extract_full_block_and_advance(&mut self) -> Value {
        if self.is_html() {
            let chunk = self.get_html_content().unwrap_or_default();
            return block_array(
                None,
                Value::Array(PhpArray::new()),
                Vec::new(),
                chunk.clone(),
                vec![Value::String(chunk)],
            );
        }
        let name = self.get_block_type();
        let attrs = self
            .allocate_and_return_parsed_attributes()
            .unwrap_or_else(|| Value::Array(PhpArray::new()));
        let mut inner = Vec::new();
        let mut html = Vec::new();
        let mut content = Vec::new();
        let depth = self.get_depth();
        while self.next_token() && self.get_depth() > depth {
            if self.is_html() {
                let chunk = self.get_html_content().unwrap_or_default();
                html.extend_from_slice(&chunk);
                content.push(Value::String(chunk));
                continue;
            }
            if self.opens_block(&[]) {
                inner.push(self.extract_full_block_and_advance());
                content.push(Value::Null);
            }
            if self.is_html() {
                let chunk = self.get_html_content().unwrap_or_default();
                html.extend_from_slice(&chunk);
                content.push(Value::String(chunk));
            }
        }
        block_array(name, attrs, inner, html, content)
    }

    fn find_html_comment_end(&self, comment_starting_at: usize, search_end: usize) -> usize {
        let text = self.source_text;
        let span_of_dashes = strspn(text, b"-", comment_starting_at + 2);
        if comment_starting_at + 2 + span_of_dashes < search_end
            && text[comment_starting_at + 2 + span_of_dashes] == b'>'
        {
            return comment_starting_at + span_of_dashes + 1;
        }
        let mut now_at = comment_starting_at + 4;
        while now_at < search_end {
            let Some(dashes_at) = strpos(text, b"--", now_at) else {
                return search_end;
            };
            let mut closer_must_be_at = dashes_at + 2 + strspn(text, b"-", dashes_at + 2);
            if closer_must_be_at < search_end && text[closer_must_be_at] == b'!' {
                closer_must_be_at += 1;
            }
            if closer_must_be_at < search_end && text[closer_must_be_at] == b'>' {
                return closer_must_be_at + 1;
            }
            now_at += 1;
        }
        search_end
    }

    /// get_last_error()
    pub fn get_last_error(&self) -> Option<&'static str> {
        self.last_error
    }

    /// get_last_json_error()
    pub fn get_last_json_error(&self) -> i64 {
        self.last_json_error
    }

    /// get_delimiter_type()
    pub fn get_delimiter_type(&self) -> Option<Delimiter> {
        match self.state {
            State::HtmlSpan => Some(Delimiter::Void),
            State::Matched => self.kind,
            _ => None,
        }
    }

    /// has_closing_flag()
    pub fn has_closing_flag(&self) -> bool {
        self.has_closing_flag
    }

    /// is_block_type( $block_type )
    pub fn is_block_type(&self, block_type: &[u8]) -> bool {
        if block_type == b"*" {
            return true;
        }
        if self.is_html() {
            if self.open_blocks_length.first() == Some(&0) {
                return block_type == b"core/freeform" || block_type == b"freeform";
            }
            return false;
        }
        are_equal_block_types(
            self.source_text,
            self.namespace_at,
            self.name_at - self.namespace_at + self.name_length,
            block_type,
            0,
            block_type.len(),
        )
    }

    /// opens_block( ...$block_type )
    pub fn opens_block(&self, block_types: &[&[u8]]) -> bool {
        if self.state == State::HtmlSpan && self.open_blocks_at.len() != 1 {
            return false;
        }
        if self.kind == Some(Delimiter::Closer) && !self.is_html() {
            return false;
        }
        if block_types.is_empty() {
            return true;
        }
        block_types.iter().any(|t| self.is_block_type(t))
    }

    /// is_html()
    pub fn is_html(&self) -> bool {
        self.state == State::HtmlSpan
    }

    /// is_non_whitespace_html()
    pub fn is_non_whitespace_html(&self) -> bool {
        if !self.is_html() {
            return false;
        }
        let length = self.matched_delimiter_at - self.after_previous_delimiter;
        let whitespace = self.source_text[self.after_previous_delimiter..self.matched_delimiter_at]
            .iter()
            .take_while(|b| WHITESPACE.contains(b))
            .count();
        whitespace != length
    }

    /// get_html_content()
    pub fn get_html_content(&self) -> Option<Vec<u8>> {
        if !self.is_html() {
            return None;
        }
        Some(self.source_text[self.after_previous_delimiter..self.matched_delimiter_at].to_vec())
    }

    fn raw_block_type(&self) -> &[u8] {
        &self.source_text[self.namespace_at..self.name_at + self.name_length]
    }

    /// get_block_type()
    pub fn get_block_type(&self) -> Option<Vec<u8>> {
        if matches!(self.state, State::Ready | State::Complete) || self.is_html() {
            return None;
        }
        Some(normalize_block_type(self.raw_block_type()))
    }

    /// get_printable_block_type()
    pub fn get_printable_block_type(&self) -> Option<Vec<u8>> {
        if matches!(self.state, State::Ready | State::Complete) {
            return None;
        }
        if self.is_html() {
            return Some(if self.open_blocks_at.len() == 1 {
                b"core/freeform".to_vec()
            } else {
                b"#innerHTML".to_vec()
            });
        }
        Some(normalize_block_type(self.raw_block_type()))
    }

    /// get_attributes(): always throws in PHP.
    pub fn get_attributes(&self) -> Result<Value, &'static str> {
        Err("Lazy attribute parsing not yet supported")
    }

    /// allocate_and_return_parsed_attributes()
    pub fn allocate_and_return_parsed_attributes(&mut self) -> Option<Value> {
        self.last_json_error = wprs_php::json::JSON_ERROR_NONE;
        if self.kind == Some(Delimiter::Closer) || self.is_html() || self.json_length == 0 {
            return None;
        }
        let span = &self.source_text[self.json_at..self.json_at + self.json_length];
        match wprs_php::json::json_decode_assoc(span, 512, true) {
            Ok(parsed) => {
                if matches!(parsed, Value::Array(_)) {
                    Some(parsed)
                } else {
                    None
                }
            }
            Err(code) => {
                self.last_json_error = code;
                None
            }
        }
    }

    /// get_span(): ( start, length ).
    pub fn get_span(&self) -> Option<(usize, usize)> {
        match self.state {
            State::HtmlSpan => Some((
                self.after_previous_delimiter,
                self.matched_delimiter_at - self.after_previous_delimiter,
            )),
            State::Matched => Some((self.matched_delimiter_at, self.matched_delimiter_length)),
            _ => None,
        }
    }
}
