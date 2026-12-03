//! Pinned class-wp-block-parser.php: token scan and explicit stack transitions.
use wprs_php::{PhpArray, Value};

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub name: Option<Vec<u8>>,
    pub attrs: Value,
    pub inner_blocks: Vec<Block>,
    pub inner_html: Vec<u8>,
    pub inner_content: Vec<Option<Vec<u8>>>,
}
impl Block {
    pub fn from_parts(
        name: Option<Vec<u8>>,
        attrs: Value,
        inner_blocks: Vec<Block>,
        inner_html: Vec<u8>,
        inner_content: Vec<Option<Vec<u8>>>,
    ) -> Self {
        Self {
            name,
            attrs,
            inner_blocks,
            inner_html,
            inner_content,
        }
    }
    fn new(name: Option<Vec<u8>>, attrs: Value) -> Self {
        Self {
            name,
            attrs,
            inner_blocks: Vec::new(),
            inner_html: Vec::new(),
            inner_content: Vec::new(),
        }
    }
    pub fn freeform(html: &[u8]) -> Self {
        let mut block = Self::new(None, Value::Array(PhpArray::new()));
        block.inner_html = html.to_vec();
        block.inner_content.push(Some(html.to_vec()));
        block
    }
    fn append_html(&mut self, html: &[u8]) {
        self.inner_html.extend_from_slice(html);
        self.inner_content.push(Some(html.to_vec()));
    }
}
// Parser stacks are iterative. Deeply nested successful documents must also be
// droppable without recursive destruction overflowing a worker's stack.
impl Drop for Block {
    fn drop(&mut self) {
        let mut pending = std::mem::take(&mut self.inner_blocks);
        while let Some(mut child) = pending.pop() {
            pending.append(&mut child.inner_blocks);
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Void,
    Opener,
    Closer,
}
#[derive(Debug, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub name: Vec<u8>,
    pub attrs: Value,
    pub start: usize,
    pub length: usize,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub block: Block,
    pub token_start: usize,
    pub token_length: usize,
    pub previous: usize,
    pub leading: Option<usize>,
}

impl Frame {
    /// `WP_Block_Parser_Frame::__construct`
    pub fn new(
        block: Block,
        token_start: usize,
        token_length: usize,
        prev_offset: Option<usize>,
        leading_html_start: Option<usize>,
    ) -> Self {
        Self {
            block,
            token_start,
            token_length,
            previous: prev_offset.unwrap_or(token_start + token_length),
            leading: leading_html_start,
        }
    }
}
pub struct Parser<'a> {
    document: &'a [u8],
    offset: usize,
    output: Vec<Block>,
    stack: Vec<Frame>,
    attribute_endings: Vec<(usize, usize, bool, usize)>,
}
fn whitespace(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\x0c' | b'\r' | b'\n')
}
fn name_byte(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
}
fn php_nonempty(html: &[u8]) -> bool {
    !html.is_empty() && html != b"0"
}
impl<'a> Parser<'a> {
    pub fn new(document: &'a [u8]) -> Self {
        // Index possible JSON-attribute terminators once. Repeated malformed
        // `{` openers must not each scan the rest of a large request body.
        // Skip scanning altogether if the document has no HTML comments.
        let mut attribute_endings = Vec::new();
        if wprs_php::contains_bytes(document, b"<!--") {
            let mut pos = 0;
            while let Some(off) = document[pos..].iter().position(|&b| b == b'}') {
                let at = pos + off;
                pos = at + 1;
                let mut after = at + 1;
                while document.get(after).is_some_and(|&b| whitespace(b)) {
                    after += 1;
                }
                if after == at + 1 {
                    continue;
                }
                let void = document.get(after) == Some(&b'/');
                let end = after + usize::from(void);
                if document
                    .get(end..)
                    .is_some_and(|tail| tail.starts_with(b"-->"))
                {
                    attribute_endings.push((at, after, void, end + 3));
                }
            }
        }
        Self {
            document,
            attribute_endings,
            offset: 0,
            output: Vec::new(),
            stack: Vec::new(),
        }
    }
    pub fn offset(&self) -> usize {
        self.offset
    }
    pub fn parse(mut self) -> Vec<Block> {
        while self.proceed() {}
        self.output
    }
    fn skip_whitespace(&self, mut at: usize) -> usize {
        while self.document.get(at).is_some_and(|&b| whitespace(b)) {
            at += 1;
        }
        at
    }
    fn ending(&self, at: usize) -> Option<(bool, usize)> {
        let void = self.document.get(at) == Some(&b'/');
        let end = at + usize::from(void);
        self.document
            .get(end..)?
            .starts_with(b"-->")
            .then_some((void, end + 3))
    }
    fn token_at(&self, start: usize) -> Option<Token> {
        let mut at = start + 4;
        if !self.document.get(at).is_some_and(|&b| whitespace(b)) {
            return None;
        }
        at = self.skip_whitespace(at);
        let closer = self.document.get(at) == Some(&b'/');
        at += usize::from(closer);
        if !self.document.get(at..)?.starts_with(b"wp:") {
            return None;
        }
        at += 3;
        let name_start = at;
        if !self.document.get(at).is_some_and(u8::is_ascii_lowercase) {
            return None;
        }
        while self.document.get(at).is_some_and(|&b| name_byte(b)) {
            at += 1;
        }
        let explicit_namespace = self.document.get(at) == Some(&b'/');
        if explicit_namespace {
            at += 1;
            if !self.document.get(at).is_some_and(u8::is_ascii_lowercase) {
                return None;
            }
            while self.document.get(at).is_some_and(|&b| name_byte(b)) {
                at += 1;
            }
        }
        let mut name = if explicit_namespace {
            Vec::new()
        } else {
            b"core/".to_vec()
        };
        name.extend_from_slice(&self.document[name_start..at]);
        if !self.document.get(at).is_some_and(|&b| whitespace(b)) {
            return None;
        }
        at = self.skip_whitespace(at);
        let (attrs, void, end) = if self.document.get(at) == Some(&b'{') {
            let attrs_start = at;
            // The pinned regex is intentionally not a JSON scanner: a `}` with
            // delimiter whitespace ends the token even inside a JSON string.
            let index = self
                .attribute_endings
                .partition_point(|(brace, _, _, _)| *brace < attrs_start);
            let &(_, after, void, end) = self.attribute_endings.get(index)?;
            let decoded = wprs_php::decode_stored(&self.document[attrs_start..after]);
            let attrs = if matches!(decoded, Value::String(_)) {
                Value::Null
            } else {
                decoded
            };
            (attrs, void, end)
        } else {
            let (void, end) = self.ending(at)?;
            (Value::Array(PhpArray::new()), void, end)
        };
        Some(Token {
            kind: if void {
                TokenKind::Void
            } else if closer {
                TokenKind::Closer
            } else {
                TokenKind::Opener
            },
            name,
            attrs: if closer && !void { Value::Null } else { attrs },
            start,
            length: end - start,
        })
    }
    /// class-wp-block-parser.php::next_token. Failure means no-more-tokens.
    pub fn next_token(&self) -> Option<Token> {
        let mut at = self.offset;
        while at + 4 <= self.document.len() {
            let off = self.document[at..self.document.len() - 3]
                .iter()
                .position(|&b| b == b'<')?;
            at += off;
            if self.document[at..].starts_with(b"<!--")
                && let Some(token) = self.token_at(at)
            {
                return Some(token);
            }
            at += 1;
        }
        None
    }
    pub fn freeform(&self, inner_html: &[u8]) -> Block {
        Block::freeform(inner_html)
    }
    pub fn set_offset(&mut self, offset: usize) {
        self.offset = offset;
    }
    pub fn push_frame(&mut self, frame: Frame) {
        self.stack.push(frame);
    }
    pub fn output(&self) -> &[Block] {
        &self.output
    }
    pub fn stack(&self) -> &[Frame] {
        &self.stack
    }
    /// `WP_Block_Parser::add_freeform( $length = null )`
    pub fn add_freeform_len(&mut self, length: Option<i64>) {
        let len = match length {
            Some(n) if n != 0 => n,
            _ => self.document.len() as i64 - self.offset as i64,
        };
        if len == 0 {
            return;
        }
        let doc_len = self.document.len() as i64;
        let start = (self.offset as i64).min(doc_len).max(0);
        let end = if len < 0 {
            (doc_len + len).max(start)
        } else {
            (start + len).min(doc_len)
        };
        let slice = &self.document[start as usize..end as usize];
        self.output.push(Block::freeform(slice));
    }
    /// `WP_Block_Parser::add_inner_block`
    pub fn add_inner_block(
        &mut self,
        block: Block,
        token_start: usize,
        token_length: usize,
        last_offset: Option<usize>,
    ) {
        let last = last_offset.filter(|&v| v != 0);
        self.add_inner(block, token_start, token_length, last);
    }
    /// `WP_Block_Parser::add_block_from_stack`
    pub fn add_block_from_stack(&mut self, end_offset: Option<usize>) {
        self.add_from_stack(end_offset);
    }
    fn add_freeform(&mut self) {
        if self.offset < self.document.len() {
            self.output
                .push(Block::freeform(&self.document[self.offset..]));
        }
    }
    fn add_inner(
        &mut self,
        block: Block,
        start: usize,
        token_length: usize,
        last_offset: Option<usize>,
    ) {
        let parent = self.stack.last_mut().expect("inner block has a parent");
        parent.block.inner_blocks.push(block);
        let html = &self.document[parent.previous..start];
        if php_nonempty(html) {
            parent.block.append_html(html);
        }
        parent.block.inner_content.push(None);
        parent.previous = last_offset.unwrap_or(start + token_length);
    }
    fn add_from_stack(&mut self, end: Option<usize>) {
        let mut frame = self.stack.pop().expect("open block");
        let html = &self.document[frame.previous..end.unwrap_or(self.document.len())];
        if php_nonempty(html) {
            frame.block.append_html(html);
        }
        if let Some(leading) = frame.leading {
            self.output
                .push(Block::freeform(&self.document[leading..frame.token_start]));
        }
        self.output.push(frame.block);
    }
    /// class-wp-block-parser.php::proceed. Missing/mismatched delimiters preserve
    /// the source parser's recovery, including flattening unclosed stack frames.
    pub fn proceed(&mut self) -> bool {
        let Some(token) = self.next_token() else {
            if self.stack.is_empty() {
                self.add_freeform();
            }
            while !self.stack.is_empty() {
                self.add_from_stack(None);
            }
            return false;
        };
        let leading = (token.start > self.offset).then_some(self.offset);
        let end = token.start + token.length;
        match token.kind {
            TokenKind::Void => {
                let block = Block::new(Some(token.name), token.attrs);
                if self.stack.is_empty() {
                    if let Some(leading) = leading {
                        self.output
                            .push(Block::freeform(&self.document[leading..token.start]));
                    }
                    self.output.push(block);
                } else {
                    self.add_inner(block, token.start, token.length, None);
                }
                self.offset = end;
            }
            TokenKind::Opener => {
                self.stack.push(Frame {
                    block: Block::new(Some(token.name), token.attrs),
                    token_start: token.start,
                    token_length: token.length,
                    previous: end,
                    leading,
                });
                self.offset = end;
            }
            TokenKind::Closer => {
                if self.stack.is_empty() {
                    self.add_freeform();
                    return false;
                }
                if self.stack.len() == 1 {
                    self.add_from_stack(Some(token.start));
                } else {
                    let mut frame = self.stack.pop().expect("open child");
                    frame
                        .block
                        .append_html(&self.document[frame.previous..token.start]);
                    self.add_inner(
                        frame.block,
                        frame.token_start,
                        frame.token_length,
                        Some(end),
                    );
                }
                self.offset = end;
            }
        }
        true
    }
}
