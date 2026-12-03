//! class-wp-block.php::WP_Block::process_block_bindings and the core block
//! bindings sources (wp-includes/block-bindings/*.php).
//!
//! Every path on which a source returns null is ported: the block then
//! renders as if it had no binding, as WP_Block::render does when the
//! computed attributes are empty. core/pattern-overrides, core/post-data,
//! core/post-meta and core/term-data values are spliced into the markup by [`replace_html`] for the blocks
//! whose render callbacks never read the bound attribute (paragraph,
//! heading, list item, button), and reach render_block_core_post_date as its
//! `datetime` attribute. Other values stay an explicit
//! [`RenderError::Unsupported`].
use crate::registry::{self, BlockType};
use crate::render::{RenderContext, RenderError};
use wprs_hooks::apply_filters;
use wprs_php::{Key, PhpArray, Value};

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}
fn unsupported<T>(part: impl Into<String>) -> Result<T, RenderError> {
    Err(RenderError::Unsupported(part.into()))
}
/// PHP empty().
fn empty(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s.is_empty() || s == b"0",
        Some(v) => !v.to_bool(),
    }
}
fn require_unhooked<C: RenderContext>(ctx: &mut C, hook: &str) -> Result<(), RenderError> {
    if ctx.hooks().has(hook, None, None).to_bool() {
        return unsupported(format!("block bindings with a {hook} callback"));
    }
    Ok(())
}

/// block-bindings.php::get_block_bindings_supported_attributes.
fn supported_attributes<C: RenderContext>(
    ctx: &mut C,
    block_name: &[u8],
) -> Result<&'static [&'static str], RenderError> {
    require_unhooked(ctx, "block_bindings_supported_attributes")?;
    let name = String::from_utf8_lossy(block_name);
    require_unhooked(ctx, &format!("block_bindings_supported_attributes_{name}"))?;
    Ok(match block_name {
        b"core/paragraph" | b"core/heading" | b"core/list-item" => &["content"],
        b"core/image" => &["id", "url", "title", "alt", "caption"],
        b"core/button" => &["url", "text", "linkTarget", "rel"],
        b"core/post-date" => &["datetime"],
        b"core/navigation-link" | b"core/navigation-submenu" => &["url"],
        _ => &[],
    })
}

/// The registered sources: core's four (registered on init), active plugins,
/// and those of the active theme's functions.php.
enum Source {
    PatternOverrides,
    PostMeta,
    PostData,
    TermData,
    Plugin,
    Theme,
}

/// What WP_Block::process_block_bindings computed.
pub(crate) struct Computed {
    /// The `metadata` attribute with a pattern overrides `__default` binding
    /// expanded to every supported attribute.
    pub metadata: Option<Value>,
    /// The non-null source values, in binding order.
    pub values: Vec<(&'static str, Value)>,
}

impl Computed {
    /// PHP `! empty( $computed_attributes )`.
    pub fn is_empty(&self) -> bool {
        self.metadata.is_none() && self.values.is_empty()
    }
}

/// WP_Block::process_block_bindings. `attrs` are the parsed block's
/// attributes; `context` is the block's available context.
pub(crate) fn process<C: RenderContext>(
    ctx: &mut C,
    block_type: Option<&'static BlockType>,
    attrs: &PhpArray,
    context: &PhpArray,
) -> Result<Computed, RenderError> {
    let mut computed = Computed {
        metadata: None,
        values: Vec::new(),
    };
    let Some(Value::Array(bindings)) = registry::array_get(attrs, &["metadata", "bindings"]) else {
        return Ok(computed);
    };
    if bindings.is_empty() {
        return Ok(computed);
    }
    let Some(block_type) = block_type else {
        // get_block_bindings_supported_attributes( null ) is empty.
        return Ok(computed);
    };
    let supported = supported_attributes(ctx, block_type.name.as_bytes())?;
    if supported.is_empty() {
        return Ok(computed);
    }
    let mut bindings = bindings.clone();
    if matches!(
        registry::array_get(&bindings, &["__default", "source"]),
        Some(Value::String(s)) if s == b"core/pattern-overrides"
    ) {
        let mut updated = PhpArray::new();
        for attribute in supported {
            let binding = bindings.get(&key(attribute)).cloned().unwrap_or_else(|| {
                let mut binding = PhpArray::new();
                binding.insert(
                    key("source"),
                    Value::String(b"core/pattern-overrides".to_vec()),
                );
                Value::Array(binding)
            });
            updated.insert(key(attribute), binding);
        }
        bindings = updated;
        let mut metadata = match registry::array_get(attrs, &["metadata"]) {
            Some(Value::Array(metadata)) => metadata.clone(),
            _ => PhpArray::new(),
        };
        metadata.insert(key("bindings"), Value::Array(bindings.clone()));
        computed.metadata = Some(Value::Array(metadata));
    }
    for (attribute, binding) in bindings.iter() {
        let Key::String(attribute) = attribute else {
            continue;
        };
        let Some(attribute) = supported
            .iter()
            .find(|name| name.as_bytes() == attribute.as_slice())
        else {
            continue;
        };
        let Value::Array(binding) = binding else {
            continue;
        };
        let Some(Value::String(name)) = binding.get(&key("source")) else {
            continue;
        };
        let source = match name.as_slice() {
            b"core/pattern-overrides" => Source::PatternOverrides,
            b"core/post-meta" => Source::PostMeta,
            b"core/post-data" => Source::PostData,
            b"core/term-data" => Source::TermData,
            other => {
                if ctx.plugin_block_bindings_source(other)? {
                    Source::Plugin
                } else if ctx.theme_block_bindings_source(other)? {
                    Source::Theme
                } else {
                    continue;
                }
            }
        };
        let args = match binding.get(&key("args")) {
            Some(Value::Array(args)) if !args.is_empty() => args.clone(),
            _ => PhpArray::new(),
        };
        let value = match source {
            Source::PatternOverrides => {
                pattern_overrides(attrs, computed.metadata.as_ref(), context, attribute)
            }
            Source::PostMeta => match post_meta(ctx, &args, context)? {
                Some((post_id, meta_key)) => ctx.post_meta_value(&post_id, &meta_key)?,
                None => None,
            },
            Source::PostData => match post_data(block_type, &args, attrs, context) {
                Some((post_id, field)) => ctx.post_data_value(&post_id, &field)?,
                None => None,
            },
            Source::TermData => match term_data(block_type, &args, attrs, context) {
                Some((term_id, taxonomy, field)) => {
                    ctx.term_data_value(&term_id, &taxonomy, &field)?
                }
                None => None,
            },
            Source::Plugin => ctx.plugin_block_bindings_value(name, &args, context, attribute)?,
            Source::Theme => ctx.theme_block_bindings_value(name, &args, attribute)?,
        };
        // WP_Block_Bindings_Source::get_value filters every value.
        require_unhooked(ctx, "block_bindings_source_value")?;
        let Some(value) = value else {
            continue;
        };
        // The render callbacks of the static-markup blocks read no bound
        // attribute, so the value only reaches the markup through
        // replace_html; render_block_core_post_date reads `datetime`, the
        // navigation link and submenu callbacks read `url` and
        // render_block_core_image reads `id` (the wp-image class) and
        // `caption` (the empty figcaption check).
        if !matches!(
            (block_type.name, *attribute),
            (
                "core/paragraph" | "core/heading" | "core/list-item",
                "content"
            ) | ("core/button", "text" | "url" | "linkTarget" | "rel")
                | ("core/image", "id" | "url" | "title" | "alt" | "caption")
                | ("core/post-date", "datetime")
                | ("core/navigation-link" | "core/navigation-submenu", "url")
        ) {
            return unsupported(format!(
                "block bindings: {} {attribute} values for {}",
                String::from_utf8_lossy(name),
                block_type.name
            ));
        }
        // The navigation render callbacks print `url` through esc_url, which
        // casts a non-string value; only strings are ported.
        if is_navigation(block_type) && !matches!(value, Value::String(_)) {
            return unsupported(format!(
                "block bindings: non-string {} url values for {}",
                String::from_utf8_lossy(name),
                block_type.name
            ));
        }
        // array_merge with string keys: a later binding of the same
        // attribute replaces the earlier value in place.
        if let Some(slot) = computed.values.iter_mut().find(|(a, _)| a == attribute) {
            slot.1 = value;
        } else {
            computed.values.push((attribute, value));
        }
    }
    Ok(computed)
}

fn context_value<'a>(context: &'a PhpArray, name: &str) -> Option<&'a Value> {
    context.get(&key(name))
}

/// _block_bindings_pattern_overrides_get_value.
fn pattern_overrides(
    attrs: &PhpArray,
    metadata: Option<&Value>,
    context: &PhpArray,
    attribute: &str,
) -> Option<Value> {
    // $block_instance->attributes already holds the computed metadata.
    let name = match metadata {
        Some(Value::Array(metadata)) => metadata.get(&key("name")),
        _ => registry::array_get(attrs, &["metadata", "name"]),
    };
    if empty(name) {
        return None;
    }
    let Some(Value::Array(overrides)) = context_value(context, "pattern/overrides") else {
        return None;
    };
    let Some(Value::Array(block)) = name.and_then(php_key).and_then(|k| overrides.get(&k)) else {
        return None;
    };
    block
        .get(&key(attribute))
        .filter(|v| !matches!(v, Value::Null))
        .cloned()
}

/// The array key PHP makes of a metadata name (a string or an integer in
/// practice; other scalars count as no override).
fn php_key(value: &Value) -> Option<Key> {
    match value {
        Value::Int(i) => Some(Key::Int(*i)),
        Value::String(s) => Some(Key::from_bytes(s.clone())),
        _ => None,
    }
}

/// _block_bindings_post_meta_get_value up to get_post_meta: the post ID and
/// meta key it would read, or None when it returns null first.
fn post_meta<C: RenderContext>(
    ctx: &mut C,
    args: &PhpArray,
    context: &PhpArray,
) -> Result<Option<(Value, Vec<u8>)>, RenderError> {
    let meta_key = match args.get(&key("key")) {
        v if empty(v) => return Ok(None),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Int(i)) => i.to_string().into_bytes(),
        _ => return unsupported("block bindings: non-string post meta keys"),
    };
    let Some(post_id) = context_value(context, "postId").filter(|v| !empty(Some(v))) else {
        return Ok(None);
    };
    // The post visibility check only ever returns null, so it can follow
    // the checks that need no database (the caller makes it).
    if is_protected_meta(ctx, &meta_key)? {
        return Ok(None);
    }
    // get_registered_meta_keys( 'post', $context['postType'] ) merged with
    // the keys for every subtype (none): core registers `footnotes` for the
    // post types with editor, custom-fields and revisions support (post,
    // page, wp_block) and `wp_pattern_sync_status` for wp_block, both shown
    // in REST. wprs runs no plugins, so no other post meta is registered.
    let post_type = match context_value(context, "postType") {
        Some(Value::String(t)) => t.as_slice(),
        _ => b"",
    };
    let registered = match meta_key.as_slice() {
        b"footnotes" => matches!(post_type, b"post" | b"page" | b"wp_block"),
        b"wp_pattern_sync_status" => post_type == b"wp_block",
        _ => false,
    };
    Ok(registered.then(|| (post_id.clone(), meta_key)))
}

/// meta.php::is_protected_meta( $key, 'post' ).
fn is_protected_meta<C: RenderContext>(ctx: &mut C, meta_key: &[u8]) -> Result<bool, RenderError> {
    let (sanitized, _) = wprs_php::pcre::preg_replace(b"/[^\x20-\x7E\\p{L}]/", b"", meta_key, None)
        .map_err(|_| RenderError::Unsupported("is_protected_meta PCRE failure".into()))?;
    let protected = sanitized.first() == Some(&b'_');
    Ok(apply_filters(
        ctx,
        "is_protected_meta",
        Value::Bool(protected),
        &[
            Value::String(meta_key.to_vec()),
            Value::String(b"post".to_vec()),
        ],
    )
    .to_bool())
}

fn is_navigation(block_type: &BlockType) -> bool {
    matches!(
        block_type.name,
        "core/navigation-link" | "core/navigation-submenu"
    )
}

/// _block_bindings_post_data_get_value up to get_post: the post ID and
/// field it would read, or None when it returns null first.
fn post_data(
    block_type: &BlockType,
    args: &PhpArray,
    attrs: &PhpArray,
    context: &PhpArray,
) -> Option<(Value, Vec<u8>)> {
    let field = if empty(args.get(&key("field"))) {
        match args.get(&key("key")) {
            v if empty(v) => return None,
            v => v,
        }
    } else {
        args.get(&key("field"))
    };
    let post_id = if is_navigation(block_type) {
        attrs.get(&key("id"))
    } else {
        context_value(context, "postId")
    };
    if empty(post_id) {
        return None;
    }
    // Other fields fall through to an implicit null (after the post read,
    // which has no side effect).
    match field {
        Some(Value::String(f)) if matches!(f.as_slice(), b"date" | b"modified" | b"link") => {
            Some((post_id?.clone(), f.clone()))
        }
        _ => None,
    }
}

/// _block_bindings_term_data_get_value up to get_term: the term ID,
/// taxonomy and field it would read, or None when it returns null first.
fn term_data(
    block_type: &BlockType,
    args: &PhpArray,
    attrs: &PhpArray,
    context: &PhpArray,
) -> Option<(Value, Value, Vec<u8>)> {
    let field = args.get(&key("field")).filter(|v| !empty(Some(v)))?;
    let (term_id, taxonomy) = if is_navigation(block_type) {
        let taxonomy = match attrs.get(&key("type")) {
            Some(Value::String(t)) if t == b"tag" => Some(Value::String(b"post_tag".to_vec())),
            other => other.cloned(),
        };
        (attrs.get(&key("id")), taxonomy)
    } else {
        (
            context_value(context, "termId"),
            context_value(context, "taxonomy").cloned(),
        )
    };
    if empty(term_id) || empty(taxonomy.as_ref()) {
        return None;
    }
    // Other fields fall through to an implicit null (after the term read,
    // which has no side effect).
    match field {
        Value::String(f)
            if matches!(
                f.as_slice(),
                b"id" | b"name" | b"link" | b"slug" | b"description" | b"parent" | b"count"
            ) =>
        {
            Some((term_id?.clone(), taxonomy?, f.clone()))
        }
        _ => None,
    }
}

/// `$block_type->attributes[ $name ]` source and selector (pinned block.json)
/// for the attributes whose values [`process`] lets through.
enum HtmlSource {
    RichText(&'static str),
    Attribute(&'static str, &'static str),
}

fn html_source(block_name: &str, attribute: &str) -> Option<HtmlSource> {
    Some(match (block_name, attribute) {
        ("core/paragraph", "content") => HtmlSource::RichText("p"),
        ("core/heading", "content") => HtmlSource::RichText("h1,h2,h3,h4,h5,h6"),
        ("core/list-item", "content") => HtmlSource::RichText("li"),
        ("core/button", "text") => HtmlSource::RichText("a,button"),
        ("core/button", "url") => HtmlSource::Attribute("a", "href"),
        ("core/button", "linkTarget") => HtmlSource::Attribute("a", "target"),
        ("core/button", "rel") => HtmlSource::Attribute("a", "rel"),
        ("core/image", "url") => HtmlSource::Attribute("img", "src"),
        ("core/image", "title") => HtmlSource::Attribute("img", "title"),
        ("core/image", "alt") => HtmlSource::Attribute("img", "alt"),
        ("core/image", "caption") => HtmlSource::RichText("figcaption"),
        _ => return None,
    })
}

/// WP_Block::replace_html.
pub(crate) fn replace_html<C: RenderContext>(
    ctx: &mut C,
    block_type: &BlockType,
    content: &[u8],
    attribute: &str,
    value: &Value,
    inner_block_offsets: &[usize],
) -> Result<Vec<u8>, RenderError> {
    let Some(source) = html_source(block_type.name, attribute) else {
        return Ok(content.to_vec());
    };
    match source {
        HtmlSource::RichText(selectors) => {
            let Value::String(text) = value else {
                return unsupported("block bindings: non-string rich text values");
            };
            let tokens = fragment_tokens(content)?;
            // $block_reader->next_tag(): the first tag opener.
            let Some(first) = tokens.iter().position(|t| t.opener) else {
                return Ok(content.to_vec());
            };
            for selector in selectors.split(',') {
                let selector = selector.as_bytes();
                let found = if tokens[first].name.eq_ignore_ascii_case(selector) {
                    Some(first)
                } else {
                    tokens[first + 1..]
                        .iter()
                        .position(|t| t.opener && t.name.eq_ignore_ascii_case(selector))
                        .map(|at| first + 1 + at)
                };
                if let Some(at) = found {
                    let replacement = ctx.kses_post(text)?;
                    return Ok(replace_rich_text(
                        content,
                        &tokens,
                        at,
                        &replacement,
                        inner_block_offsets,
                    ));
                }
            }
            Ok(content.to_vec())
        }
        HtmlSource::Attribute(selector, name) => {
            let value = match value {
                Value::String(s) => wprs_html::tag_processor::AttributeValue::Text(s.clone()),
                Value::Bool(b) => wprs_html::tag_processor::AttributeValue::Bool(*b),
                _ => return unsupported("block bindings: non-string attribute values"),
            };
            let mut processor = wprs_html::tag_processor::TagProcessor::new(content.to_vec());
            let query = wprs_html::tag_processor::Query {
                tag_name: Some(selector.as_bytes().to_vec()),
                ..Default::default()
            };
            if !processor.next_tag(Some(&query)) {
                return Ok(content.to_vec());
            }
            ctx.set_html_attribute(&mut processor, name.as_bytes(), value)?;
            Ok(processor.get_updated_html())
        }
    }
}

/// get_block_bindings_processor()->replace_rich_text( $rich_text, $offsets )
/// on the opener at `at`, then get_updated_html().
fn replace_rich_text(
    content: &[u8],
    tokens: &[Token],
    at: usize,
    rich_text: &[u8],
    inner_block_offsets: &[usize],
) -> Vec<u8> {
    let opener = &tokens[at];
    if !opener.expects_closer {
        return content.to_vec();
    }
    let start = opener.end;
    // The matching closer: the first later token below the opener's depth.
    let Some(closer) = tokens[at + 1..].iter().find(|t| t.depth < opener.depth) else {
        return content.to_vec();
    };
    if !closer.closer || !closer.name.eq_ignore_ascii_case(&opener.name) {
        return content.to_vec();
    }
    let mut end = closer.start;
    if let Some(offset) = inner_block_offsets
        .iter()
        .find(|o| **o >= start && **o < end)
    {
        end = *offset;
    }
    let mut html = content[..start].to_vec();
    html.extend_from_slice(rich_text);
    html.extend_from_slice(&content[end..]);
    html
}

/// A token of WP_HTML_Processor::create_fragment( $html ) (body context).
struct Token {
    name: Vec<u8>,
    opener: bool,
    closer: bool,
    expects_closer: bool,
    start: usize,
    end: usize,
    /// get_current_depth() at this token: after a closer pops its element.
    depth: usize,
}

const VOID: &[&str] = &[
    "AREA", "BASE", "BR", "COL", "EMBED", "HR", "IMG", "INPUT", "LINK", "META", "SOURCE", "TRACK",
    "WBR",
];
/// Elements whose tree construction in the "in body" insertion mode is a
/// plain push and pop, apart from the implied closers checked below.
const ORDINARY: &[&str] = &[
    "A",
    "ABBR",
    "ADDRESS",
    "ARTICLE",
    "ASIDE",
    "B",
    "BDI",
    "BDO",
    "BLOCKQUOTE",
    "BR",
    "BUTTON",
    "CITE",
    "CODE",
    "DATA",
    "DEL",
    "DFN",
    "DIV",
    "EM",
    "FIGCAPTION",
    "FIGURE",
    "FOOTER",
    "H1",
    "H2",
    "H3",
    "H4",
    "H5",
    "H6",
    "HEADER",
    "I",
    "IMG",
    "INS",
    "KBD",
    "LI",
    "MAIN",
    "MARK",
    "NAV",
    "OL",
    "P",
    "Q",
    "S",
    "SAMP",
    "SECTION",
    "SMALL",
    "SPAN",
    "STRONG",
    "SUB",
    "SUP",
    "TIME",
    "U",
    "UL",
    "VAR",
    "WBR",
];
/// Start tags that close an open P element.
const CLOSES_P: &[&str] = &[
    "ADDRESS",
    "ARTICLE",
    "ASIDE",
    "BLOCKQUOTE",
    "DIV",
    "FIGCAPTION",
    "FIGURE",
    "FOOTER",
    "H1",
    "H2",
    "H3",
    "H4",
    "H5",
    "H6",
    "HEADER",
    "LI",
    "MAIN",
    "NAV",
    "OL",
    "P",
    "SECTION",
    "UL",
];
const HEADINGS: &[&str] = &["H1", "H2", "H3", "H4", "H5", "H6"];
/// The HTML "special" category, restricted to [`ORDINARY`].
const SPECIAL: &[&str] = &[
    "ADDRESS",
    "ARTICLE",
    "ASIDE",
    "BLOCKQUOTE",
    "BR",
    "BUTTON",
    "DIV",
    "FIGCAPTION",
    "FIGURE",
    "FOOTER",
    "H1",
    "H2",
    "H3",
    "H4",
    "H5",
    "H6",
    "HEADER",
    "IMG",
    "LI",
    "MAIN",
    "NAV",
    "OL",
    "P",
    "SECTION",
    "UL",
    "WBR",
];
const FORMATTING: &[&str] = &["A", "B", "CODE", "EM", "I", "S", "SMALL", "STRONG", "U"];

fn is(list: &[&str], name: &[u8]) -> bool {
    list.iter().any(|n| n.as_bytes() == name)
}

/// Tokenizes a block's markup as WP_HTML_Processor would build its tree.
/// Markup outside the plain subset (implied closers, misnested or unclosed
/// elements, the adoption agency, special insertion modes, foreign content)
/// refuses rather than guess the tree.
fn fragment_tokens(html: &[u8]) -> Result<Vec<Token>, RenderError> {
    let refuse = |what: &str| unsupported(format!("block bindings: {what} in bound block markup"));
    let mut processor = wprs_html::tag_processor::TagProcessor::new(html.to_vec());
    let mut stack: Vec<Vec<u8>> = Vec::new();
    let mut tokens = Vec::new();
    while processor.next_token() {
        let Some((start, length)) = processor.current_token_span() else {
            continue;
        };
        let Some(name) = processor.get_tag() else {
            // Text, comments and other non-element tokens.
            continue;
        };
        if processor.get_token_type().as_deref() != Some(b"#tag") {
            continue;
        }
        if !is(ORDINARY, &name) {
            return refuse(&format!("<{}>", String::from_utf8_lossy(&name)));
        }
        let is_closer = processor.is_tag_closer();
        if is_closer {
            if is(VOID, &name) || stack.last() != Some(&name) {
                return refuse("a misnested closer");
            }
            stack.pop();
            tokens.push(Token {
                name,
                opener: false,
                closer: true,
                expects_closer: false,
                start,
                end: start + length,
                depth: stack.len(),
            });
            continue;
        }
        if is(CLOSES_P, &name) && stack.iter().any(|n| n == b"P") {
            return refuse("an implied </p>");
        }
        if is(HEADINGS, &name) && stack.last().is_some_and(|n| is(HEADINGS, n)) {
            return refuse("a nested heading");
        }
        if name == b"LI" {
            for open in stack.iter().rev() {
                if open == b"LI" {
                    return refuse("an implied </li>");
                }
                if is(SPECIAL, open) && !matches!(open.as_slice(), b"ADDRESS" | b"DIV" | b"P") {
                    break;
                }
            }
        }
        if (name == b"BUTTON" || is(FORMATTING, &name)) && stack.contains(&name) {
            return refuse("a reopened element");
        }
        let void = is(VOID, &name);
        tokens.push(Token {
            name: name.clone(),
            opener: true,
            closer: false,
            expects_closer: !void,
            start,
            end: start + length,
            depth: stack.len() + 1,
        });
        if !void {
            stack.push(name);
        }
    }
    if processor.paused_at_incomplete_token() || !stack.is_empty() {
        return refuse("an unclosed element");
    }
    Ok(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replace(html: &str, offsets: &[usize]) -> String {
        let tokens = fragment_tokens(html.as_bytes()).expect("plain markup");
        let at = tokens.iter().position(|t| t.opener).unwrap();
        String::from_utf8(replace_rich_text(
            html.as_bytes(),
            &tokens,
            at,
            b"X",
            offsets,
        ))
        .unwrap()
    }

    #[test]
    fn rich_text_replaces_to_the_matching_closer() {
        assert_eq!(replace("\n<p>a <b>b</b></p>\n", &[]), "\n<p>X</p>\n");
        assert_eq!(replace("<li>a<ul><li>b</li></ul></li>", &[]), "<li>X</li>");
        // The first inner block offset inside the element ends the rich text.
        assert_eq!(
            replace("<li>a<ul><li>b</li></ul></li>", &[5]),
            "<li>X<ul><li>b</li></ul></li>"
        );
        assert_eq!(replace("<p>a<br>b</p>", &[]), "<p>X</p>");
    }

    #[test]
    fn markup_outside_the_plain_subset_refuses() {
        for html in [
            "<p>a<div>b</div></p>",
            "<p>a",
            "<b><i>x</b></i>",
            "<table></table>",
            "<li>a<li>b",
        ] {
            assert!(fragment_tokens(html.as_bytes()).is_err(), "{html}");
        }
    }

    #[test]
    fn plugin_block_binding_source_resolves_paragraph_and_button() {
        use crate::render::{RenderContext, RenderError, RenderState, do_blocks};
        use wprs_hooks::{HookContext, Hooks};

        struct PluginBindingCtx {
            hooks: Hooks<Self>,
            render: RenderState,
        }
        impl HookContext for PluginBindingCtx {
            fn hooks(&mut self) -> &mut Hooks<Self> {
                &mut self.hooks
            }
        }
        impl RenderContext for PluginBindingCtx {
            fn render_state(&mut self) -> &mut RenderState {
                &mut self.render
            }
            fn current_post(&self) -> Option<(i64, Vec<u8>)> {
                Some((7, b"post".to_vec()))
            }
            fn render_dynamic_block(
                &mut self,
                _block: &crate::Block,
                content: &[u8],
            ) -> Result<Option<Vec<u8>>, RenderError> {
                Ok(Some(content.to_vec()))
            }
            fn plugin_block_bindings_source(&mut self, name: &[u8]) -> Result<bool, RenderError> {
                Ok(name == b"wprs-cf/field")
            }
            fn plugin_block_bindings_value(
                &mut self,
                name: &[u8],
                args: &PhpArray,
                context: &PhpArray,
                attribute: &str,
            ) -> Result<Option<Value>, RenderError> {
                assert_eq!(name, b"wprs-cf/field");
                assert_eq!(context.get(&key("postId")), Some(&Value::Int(7)));
                let k = match args.get(&key("key")) {
                    Some(Value::String(s)) => String::from_utf8_lossy(s).into_owned(),
                    _ => return Ok(None),
                };
                Ok(match (k.as_str(), attribute) {
                    ("subtitle", "content") => Some(Value::String(b"Bound Subtitle".to_vec())),
                    ("cta", "url") => Some(Value::String(b"https://example.com/cta".to_vec())),
                    ("cta", "text") => Some(Value::String(b"Go Now".to_vec())),
                    _ => None,
                })
            }
            fn kses_post(&mut self, data: &[u8]) -> Result<Vec<u8>, RenderError> {
                Ok(data.to_vec())
            }
            fn set_html_attribute(
                &mut self,
                processor: &mut wprs_html::tag_processor::TagProcessor,
                name: &[u8],
                value: wprs_html::tag_processor::AttributeValue,
            ) -> Result<bool, RenderError> {
                Ok(processor.set_attribute(name, value))
            }
        }

        let mut ctx = PluginBindingCtx {
            hooks: Hooks::default(),
            render: RenderState::default(),
        };
        let doc = br##"<!-- wp:paragraph {"metadata":{"bindings":{"content":{"source":"wprs-cf/field","args":{"key":"subtitle"}}}}} -->
<p>Placeholder</p>
<!-- /wp:paragraph -->
<!-- wp:button {"metadata":{"bindings":{"url":{"source":"wprs-cf/field","args":{"key":"cta"}},"text":{"source":"wprs-cf/field","args":{"key":"cta"}}}}} -->
<div class="wp-block-button"><a class="wp-block-button__link wp-element-button" href="#">Old</a></div>
<!-- /wp:button -->"##;
        let (html, has_blocks) = do_blocks(&mut ctx, doc).unwrap();
        assert!(has_blocks);
        let out = String::from_utf8(html).unwrap();
        assert!(out.contains("<p>Bound Subtitle</p>"), "got: {out}");
        assert!(
            out.contains("href=\"https://example.com/cta\""),
            "got: {out}"
        );
        assert!(out.contains(">Go Now</a>"), "got: {out}");
    }
}
