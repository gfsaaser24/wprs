//! blocks.php serialization. Uses PHP JSON wire spelling for block attributes,
//! separately from the project's deliberately different database JSON codec.
use crate::Block;
use std::{error::Error, fmt};
use wprs_php::{Key, PhpArray, Value};

#[derive(Debug)]
pub enum SerializeError {
    InvalidUtf8,
    MissingInnerBlock,
    TooDeep,
    NonFiniteFloat,
}
impl fmt::Display for SerializeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidUtf8 => "Block attribute UTF-8 repair adapter is not implemented",
            Self::MissingInnerBlock => "Missing block for inner-content marker",
            Self::TooDeep => "Block attribute JSON exceeds depth limit",
            Self::NonFiniteFloat => "Nonfinite block attribute number",
        })
    }
}
impl Error for SerializeError {}
fn string(bytes: &[u8], out: &mut Vec<u8>) -> Result<(), SerializeError> {
    let text = std::str::from_utf8(bytes).map_err(|_| SerializeError::InvalidUtf8)?;
    // PHP JSON_UNESCAPED_UNICODE still escapes U+2028/U+2029 without the
    // separate JSON_UNESCAPED_LINE_TERMINATORS flag.
    let text = serde_json::to_string(text)
        .expect("valid string JSON")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    out.extend_from_slice(text.as_bytes());
    Ok(())
}
fn float(number: f64) -> Result<String, SerializeError> {
    if !number.is_finite() {
        return Err(SerializeError::NonFiniteFloat);
    }
    if number == 0.0 {
        return Ok(if number.is_sign_negative() { "-0" } else { "0" }.into());
    }
    let sign = if number.is_sign_negative() { "-" } else { "" };
    let repr = number.abs().to_string();
    let (mantissa, exp) = repr
        .split_once(['e', 'E'])
        .map_or((repr.as_str(), 0), |(a, b)| {
            (a, b.parse::<i32>().expect("float exponent"))
        });
    let point = mantissa.find('.').unwrap_or(mantissa.len()) as i32;
    let raw = mantissa.replace('.', "");
    let leading = raw.bytes().position(|b| b != b'0').expect("nonzero");
    let digits = raw[leading..].trim_end_matches('0');
    let exponent = point - leading as i32 - 1 + exp;
    if !(-4..17).contains(&exponent) {
        let fraction = if digits.len() == 1 {
            ".0".into()
        } else {
            format!(".{}", &digits[1..])
        };
        return Ok(format!("{sign}{}{fraction}e{exponent:+}", &digits[..1]));
    }
    let point = exponent + 1;
    Ok(if point <= 0 {
        format!("{sign}0.{}{digits}", "0".repeat((-point) as usize))
    } else if point as usize >= digits.len() {
        format!(
            "{sign}{digits}{}",
            "0".repeat(point as usize - digits.len())
        )
    } else {
        format!(
            "{sign}{}.{}",
            &digits[..point as usize],
            &digits[point as usize..]
        )
    })
}
fn json(value: &Value, out: &mut Vec<u8>, depth: usize) -> Result<(), SerializeError> {
    stacker::maybe_grow(64 * 1024, 2 * 1024 * 1024, || json_inner(value, out, depth))
}
fn array(
    array: &PhpArray,
    force_object: bool,
    out: &mut Vec<u8>,
    depth: usize,
) -> Result<(), SerializeError> {
    if depth >= 512 {
        return Err(SerializeError::TooDeep);
    }
    let list = !force_object
        && array
            .iter()
            .enumerate()
            .all(|(i, (key, _))| *key == Key::Int(i as i64));
    out.push(if list { b'[' } else { b'{' });
    for (index, (key, value)) in array.iter().enumerate() {
        if index > 0 {
            out.push(b',');
        }
        if !list {
            match key {
                Key::Int(n) => string(n.to_string().as_bytes(), out)?,
                Key::String(s) => string(s, out)?,
            }
            out.push(b':');
        }
        json(value, out, depth + 1)?;
    }
    out.push(if list { b']' } else { b'}' });
    Ok(())
}
fn json_inner(value: &Value, out: &mut Vec<u8>, depth: usize) -> Result<(), SerializeError> {
    match value {
        Value::Null => out.extend_from_slice(b"null"),
        Value::Bool(true) => out.extend_from_slice(b"true"),
        Value::Bool(false) => out.extend_from_slice(b"false"),
        Value::Int(n) => out.extend_from_slice(n.to_string().as_bytes()),
        Value::Float(n) => out.extend_from_slice(float(*n)?.as_bytes()),
        Value::String(s) => string(s, out)?,
        Value::Array(a) => array(a, false, out, depth)?,
        Value::Object { properties, .. } => array(properties, true, out, depth)?,
    }
    Ok(())
}
/// blocks.php::serialize_block_attributes, including simultaneous strtr passes.
pub fn attributes(attrs: &Value) -> Result<Vec<u8>, SerializeError> {
    let mut encoded = Vec::new();
    match json(attrs, &mut encoded, 0) {
        // wp_json_encode returns false after its retry for these failures;
        // strtr casts false to the empty string.
        Err(SerializeError::NonFiniteFloat | SerializeError::TooDeep) => return Ok(Vec::new()),
        result => result?,
    }
    let mut out = Vec::with_capacity(encoded.len());
    let mut at = 0;
    while at < encoded.len() {
        let pair = encoded.get(at..at + 2);
        let replacement = if pair == Some(b"\\\\") {
            Some(b"\\u005c".as_slice())
        } else if pair == Some(b"--") {
            Some(b"\\u002d\\u002d".as_slice())
        } else if pair == Some(b"\\\"") {
            Some(b"\\u0022".as_slice())
        } else {
            None
        };
        if let Some(replacement) = replacement {
            out.extend_from_slice(replacement);
            at += 2;
            continue;
        }
        match encoded[at] {
            b'<' => out.extend_from_slice(b"\\u003c"),
            b'>' => out.extend_from_slice(b"\\u003e"),
            b'&' => out.extend_from_slice(b"\\u0026"),
            byte => out.push(byte),
        }
        at += 1;
    }
    Ok(out)
}
/// blocks.php::strip_core_block_namespace, preserving non-string scalar types.
pub fn strip_core_namespace(name: Value) -> Value {
    match name {
        Value::String(bytes) => {
            Value::String(bytes.strip_prefix(b"core/").unwrap_or(&bytes).to_vec())
        }
        other => other,
    }
}
/// blocks.php::get_comment_delimited_block_content (typed string/name API).
pub fn comment_delimited(
    name: Option<&[u8]>,
    attrs: &PhpArray,
    content: &[u8],
) -> Result<Vec<u8>, SerializeError> {
    let Some(name) = name else {
        return Ok(content.to_vec());
    };
    let name = name.strip_prefix(b"core/").unwrap_or(name);
    let mut out = b"<!-- wp:".to_vec();
    out.extend_from_slice(name);
    out.push(b' ');
    if !attrs.is_empty() {
        out.extend(attributes(&Value::Array(attrs.clone()))?);
        out.push(b' ');
    }
    if content.is_empty() || content == b"0" {
        out.extend_from_slice(b"/-->");
    } else {
        out.extend_from_slice(b"-->");
        out.extend_from_slice(content);
        out.extend_from_slice(b"<!-- /wp:");
        out.extend_from_slice(name);
        out.extend_from_slice(b" -->");
    }
    Ok(out)
}
/// blocks.php::serialize_block; innerHTML is deliberately not authoritative.
pub fn block(block: &Block) -> Result<Vec<u8>, SerializeError> {
    stacker::maybe_grow(64 * 1024, 2 * 1024 * 1024, || {
        let mut content = Vec::new();
        let mut index = 0;
        for chunk in &block.inner_content {
            if let Some(html) = chunk {
                content.extend_from_slice(html);
            } else {
                content.extend(self::block(
                    block
                        .inner_blocks
                        .get(index)
                        .ok_or(SerializeError::MissingInnerBlock)?,
                )?);
                index += 1;
            }
        }
        let empty = PhpArray::new();
        let attrs = if let Value::Array(attrs) = &block.attrs {
            attrs
        } else {
            &empty
        };
        comment_delimited(block.name.as_deref(), attrs, &content)
    })
}
/// blocks.php::serialize_blocks.
pub fn blocks(blocks: &[Block]) -> Result<Vec<u8>, SerializeError> {
    let mut out = Vec::new();
    for item in blocks {
        out.extend(block(item)?);
    }
    Ok(out)
}

/// A pre or post callback of traverse_and_serialize_block(s): the block (by
/// reference), its parent (by reference; none at the top level) and the
/// previous (pre) or next (post) sibling.
pub type Visitor<'a> = &'a mut dyn FnMut(&mut Block, Option<&mut Block>, Option<&Block>) -> Vec<u8>;

/// The pre and post callbacks of a traversal as one object, for visitors that
/// share state (a hook context).
pub trait Visit {
    /// `None` when there is no (callable) pre callback.
    fn pre(
        &mut self,
        block: &mut Block,
        parent: Option<&mut Block>,
        prev: Option<&Block>,
    ) -> Option<Vec<u8>>;
    /// `None` when there is no (callable) post callback.
    fn post(
        &mut self,
        block: &mut Block,
        parent: Option<&mut Block>,
        next: Option<&Block>,
    ) -> Option<Vec<u8>>;
}

struct Closures<'a, 'b> {
    pre: Option<Visitor<'a>>,
    post: Option<Visitor<'b>>,
}

impl Visit for Closures<'_, '_> {
    fn pre(
        &mut self,
        block: &mut Block,
        parent: Option<&mut Block>,
        prev: Option<&Block>,
    ) -> Option<Vec<u8>> {
        self.pre.as_mut().map(|f| f(block, parent, prev))
    }
    fn post(
        &mut self,
        block: &mut Block,
        parent: Option<&mut Block>,
        next: Option<&Block>,
    ) -> Option<Vec<u8>> {
        self.post.as_mut().map(|f| f(block, parent, next))
    }
}

/// blocks.php::traverse_and_serialize_block
pub fn traverse_and_serialize_block(
    block: &Block,
    pre: Option<Visitor<'_>>,
    post: Option<Visitor<'_>>,
) -> Result<Vec<u8>, SerializeError> {
    traverse_block(block.clone(), &mut Closures { pre, post })
}

/// traverse_and_serialize_block with a [`Visit`] object.
pub fn traverse_and_serialize_block_with(
    block: &Block,
    visitor: &mut dyn Visit,
) -> Result<Vec<u8>, SerializeError> {
    traverse_block(block.clone(), visitor)
}

fn traverse_block(mut block: Block, visitor: &mut dyn Visit) -> Result<Vec<u8>, SerializeError> {
    let mut content = Vec::new();
    let mut index = 0;
    // The foreach iterates a copy of innerContent.
    let chunks = block.inner_content.clone();
    for chunk in chunks {
        if let Some(html) = chunk {
            content.extend_from_slice(&html);
            continue;
        }
        let mut inner = block
            .inner_blocks
            .get(index)
            .ok_or(SerializeError::MissingInnerBlock)?
            .clone();
        let prev = (index > 0).then(|| block.inner_blocks[index - 1].clone());
        if let Some(markup) = visitor.pre(&mut inner, Some(&mut block), prev.as_ref()) {
            content.extend(markup);
        }
        let next =
            (block.inner_blocks.len() - 1 != index).then(|| block.inner_blocks[index + 1].clone());
        let post_markup = visitor
            .post(&mut inner, Some(&mut block), next.as_ref())
            .unwrap_or_default();
        content.extend(traverse_block(inner, visitor)?);
        content.extend(post_markup);
        index += 1;
    }
    let empty = PhpArray::new();
    let attrs = if let Value::Array(attrs) = &block.attrs {
        attrs
    } else {
        &empty
    };
    comment_delimited(block.name.as_deref(), attrs, &content)
}

/// blocks.php::traverse_and_serialize_blocks
pub fn traverse_and_serialize_blocks(
    blocks: &[Block],
    pre: Option<Visitor<'_>>,
    post: Option<Visitor<'_>>,
) -> Result<Vec<u8>, SerializeError> {
    traverse_and_serialize_blocks_with(blocks, &mut Closures { pre, post })
}

/// traverse_and_serialize_blocks with a [`Visit`] object.
pub fn traverse_and_serialize_blocks_with(
    blocks: &[Block],
    visitor: &mut dyn Visit,
) -> Result<Vec<u8>, SerializeError> {
    let mut result = Vec::new();
    for (index, original) in blocks.iter().enumerate() {
        let mut block = original.clone();
        let prev = (index > 0).then(|| blocks[index - 1].clone());
        if let Some(markup) = visitor.pre(&mut block, None, prev.as_ref()) {
            result.extend(markup);
        }
        let next = (blocks.len() - 1 != index).then(|| blocks[index + 1].clone());
        let post_markup = visitor
            .post(&mut block, None, next.as_ref())
            .unwrap_or_default();
        result.extend(traverse_block(block, visitor)?);
        result.extend(post_markup);
    }
    Ok(result)
}
