//! Block hooks of wp-includes/blocks.php: get_hooked_blocks(),
//! insert_hooked_blocks(), set_ignored_hooked_blocks_metadata(),
//! make_before_block_visitor(), make_after_block_visitor() and
//! apply_block_hooks_to_content().
use crate::registry;
use crate::render::{RenderError, block_from_value, block_value};
use crate::serialize::{self, Visit};
use crate::{Block, Parser};
use std::sync::{Arc, Mutex};
use wprs_hooks::{Callback, HookContext, apply_filters};
use wprs_php::{Key, PhpArray, Value};

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn string(bytes: &[u8]) -> Value {
    Value::String(bytes.to_vec())
}

/// `$block_allows_multiple_instances`, shared with the suppress filter.
type MultipleCache = Arc<Mutex<Vec<(Vec<u8>, bool)>>>;

/// The `$callback` of the hook functions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookCallback {
    InsertHookedBlocks,
    SetIgnoredHookedBlocksMetadata,
    InsertHookedBlocksAndSetIgnoredHookedBlocksMetadata,
}

/// get_hooked_blocks(): anchor block type => relative position => block names.
/// No bundled block type declares `blockHooks`, so the registry yields none.
pub fn get_hooked_blocks() -> PhpArray {
    PhpArray::new()
}

/// `isset( $a, $hooked_blocks[ $a ][ $position ] ) ? ... : array()`
fn hooked_types_for(anchor: Option<&[u8]>, position: &str, hooked_blocks: &PhpArray) -> PhpArray {
    let Some(anchor) = anchor else {
        return PhpArray::new();
    };
    match hooked_blocks
        .get(&Key::from_bytes(anchor.to_vec()))
        .and_then(|v| match v {
            Value::Array(positions) => positions.get(&key(position)),
            _ => None,
        }) {
        Some(Value::Array(types)) => types.clone(),
        _ => PhpArray::new(),
    }
}

fn anchor_value(anchor: &Block) -> Value {
    block_value(anchor)
}

fn filtered_types<C: HookContext>(
    ctx: &mut C,
    types: PhpArray,
    position: &str,
    anchor: Option<&[u8]>,
    context: &Value,
) -> PhpArray {
    let value = apply_filters(
        ctx,
        "hooked_block_types",
        Value::Array(types),
        &[
            string(position.as_bytes()),
            anchor.map_or(Value::Null, string),
            context.clone(),
        ],
    );
    match value {
        Value::Array(types) => types,
        _ => PhpArray::new(),
    }
}

fn hooked_block_filters<C: HookContext>(
    ctx: &mut C,
    parsed_hooked_block: Value,
    hooked_block_type: &Value,
    position: &str,
    anchor: &Block,
    context: &Value,
) -> Value {
    let args = [
        hooked_block_type.clone(),
        string(position.as_bytes()),
        anchor_value(anchor),
        context.clone(),
    ];
    let value = apply_filters(ctx, "hooked_block", parsed_hooked_block, &args);
    let name = match hooked_block_type {
        Value::String(s) => String::from_utf8_lossy(s).into_owned(),
        _ => String::new(),
    };
    apply_filters(ctx, &format!("hooked_block_{name}"), value, &args)
}

fn ignored_hooked_blocks(anchor: &Block) -> Option<Value> {
    let Value::Array(attrs) = &anchor.attrs else {
        return None;
    };
    let Value::Array(metadata) = attrs.get(&key("metadata"))? else {
        return None;
    };
    metadata
        .get(&key("ignoredHookedBlocks"))
        .filter(|v| **v != Value::Null)
        .cloned()
}

/// insert_hooked_blocks( &$parsed_anchor_block, $relative_position, $hooked_blocks, $context )
pub fn insert_hooked_blocks<C: HookContext>(
    ctx: &mut C,
    anchor: &mut Block,
    relative_position: &str,
    hooked_blocks: &PhpArray,
    context: &Value,
) -> Result<Vec<u8>, RenderError> {
    let types = hooked_types_for(anchor.name.as_deref(), relative_position, hooked_blocks);
    let types = filtered_types(
        ctx,
        types,
        relative_position,
        anchor.name.as_deref(),
        context,
    );
    let mut markup = Vec::new();
    for (_, hooked_block_type) in types.iter() {
        let mut block = PhpArray::new();
        block.insert(key("blockName"), hooked_block_type.clone());
        block.insert(key("attrs"), Value::Array(PhpArray::new()));
        block.insert(key("innerBlocks"), Value::Array(PhpArray::new()));
        block.insert(key("innerHTML"), string(b""));
        block.insert(key("innerContent"), Value::Array(PhpArray::new()));
        let parsed = hooked_block_filters(
            ctx,
            Value::Array(block),
            hooked_block_type,
            relative_position,
            anchor,
            context,
        );
        if parsed == Value::Null {
            continue;
        }
        let ignored = match ignored_hooked_blocks(anchor) {
            Some(Value::Array(list)) => list.iter().any(|(_, v)| v == hooked_block_type),
            _ => false,
        };
        let isset = ignored_hooked_blocks(anchor).is_some();
        if !isset || !ignored {
            markup.extend(
                serialize::block(&block_from_value(&parsed)?)
                    .map_err(|e| RenderError::Unsupported(e.to_string()))?,
            );
        }
    }
    Ok(markup)
}

/// array_unique( array_merge( $a, $b ) ): first occurrences, keys kept.
fn merge_unique(first: &PhpArray, second: &PhpArray) -> PhpArray {
    let mut merged: Vec<Value> = Vec::new();
    for array in [first, second] {
        for (_, v) in array.iter() {
            merged.push(v.clone());
        }
    }
    let as_text = |v: &Value| match v {
        Value::String(s) => Some(s.clone()),
        Value::Int(n) => Some(n.to_string().into_bytes()),
        _ => None,
    };
    let mut out = PhpArray::new();
    let mut seen: Vec<Option<Vec<u8>>> = Vec::new();
    for (index, v) in merged.into_iter().enumerate() {
        let text = as_text(&v);
        if text.is_some() && seen.contains(&text) {
            continue;
        }
        seen.push(text);
        out.insert(Key::Int(index as i64), v);
    }
    out
}

/// set_ignored_hooked_blocks_metadata( &$parsed_anchor_block, ... ): always ''.
pub fn set_ignored_hooked_blocks_metadata<C: HookContext>(
    ctx: &mut C,
    anchor: &mut Block,
    relative_position: &str,
    hooked_blocks: &PhpArray,
    context: &Value,
) -> Vec<u8> {
    let types = hooked_types_for(anchor.name.as_deref(), relative_position, hooked_blocks);
    let mut types = filtered_types(
        ctx,
        types,
        relative_position,
        anchor.name.as_deref(),
        context,
    );
    if types.is_empty() {
        return Vec::new();
    }
    let indexed: Vec<(Key, Value)> = types.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    for (index, hooked_block_type) in indexed {
        let mut block = PhpArray::new();
        block.insert(key("blockName"), hooked_block_type.clone());
        block.insert(key("attrs"), Value::Array(PhpArray::new()));
        block.insert(key("innerBlocks"), Value::Array(PhpArray::new()));
        block.insert(key("innerContent"), Value::Array(PhpArray::new()));
        let parsed = hooked_block_filters(
            ctx,
            Value::Array(block),
            &hooked_block_type,
            relative_position,
            anchor,
            context,
        );
        if parsed == Value::Null {
            types.remove(&index);
        }
    }
    let previous = match ignored_hooked_blocks(anchor) {
        Some(Value::Array(list)) => list,
        _ => PhpArray::new(),
    };
    let merged = merge_unique(&previous, &types);
    if !matches!(anchor.attrs, Value::Array(_)) {
        anchor.attrs = Value::Array(PhpArray::new());
    }
    if let Value::Array(attrs) = &mut anchor.attrs {
        if !matches!(attrs.get(&key("metadata")), Some(Value::Array(_))) {
            attrs.insert(key("metadata"), Value::Array(PhpArray::new()));
        }
        if let Some(Value::Array(metadata)) = attrs.get_mut(&key("metadata")) {
            metadata.insert(key("ignoredHookedBlocks"), Value::Array(merged));
        }
    }
    Vec::new()
}

fn run_callback<C: HookContext>(
    ctx: &mut C,
    callback: HookCallback,
    block: &mut Block,
    position: &str,
    hooked_blocks: &PhpArray,
    context: &Value,
) -> Result<Vec<u8>, RenderError> {
    match callback {
        HookCallback::InsertHookedBlocks => {
            insert_hooked_blocks(ctx, block, position, hooked_blocks, context)
        }
        HookCallback::SetIgnoredHookedBlocksMetadata => Ok(set_ignored_hooked_blocks_metadata(
            ctx,
            block,
            position,
            hooked_blocks,
            context,
        )),
        HookCallback::InsertHookedBlocksAndSetIgnoredHookedBlocksMetadata => {
            // insert_hooked_blocks_and_set_ignored_hooked_blocks_metadata()
            let mut markup = insert_hooked_blocks(ctx, block, position, hooked_blocks, context)?;
            markup.extend(set_ignored_hooked_blocks_metadata(
                ctx,
                block,
                position,
                hooked_blocks,
                context,
            ));
            Ok(markup)
        }
    }
}

/// `_inject_theme_attribute_in_template_part_block( &$block )`
fn inject_theme_attribute(block: &mut Block, stylesheet: &[u8]) {
    if block.name.as_deref() != Some(b"core/template-part") {
        return;
    }
    if !matches!(block.attrs, Value::Array(_)) {
        return;
    }
    if let Value::Array(attrs) = &mut block.attrs
        && attrs.get(&key("theme")).is_none_or(|v| *v == Value::Null)
    {
        attrs.insert(key("theme"), string(stylesheet));
    }
}

/// The before and after visitors of make_before_block_visitor() and
/// make_after_block_visitor(), or the lone theme-attribute pre visitor.
struct HookVisitor<'a, C: HookContext> {
    ctx: &'a mut C,
    hooks: Option<(PhpArray, HookCallback)>,
    context: Value,
    stylesheet: Vec<u8>,
    error: Option<RenderError>,
}

impl<C: HookContext> Visit for HookVisitor<'_, C> {
    fn pre(
        &mut self,
        block: &mut Block,
        parent: Option<&mut Block>,
        prev: Option<&Block>,
    ) -> Option<Vec<u8>> {
        inject_theme_attribute(block, &self.stylesheet);
        let Some((hooked_blocks, callback)) = self.hooks.clone() else {
            return Some(Vec::new());
        };
        let mut markup = Vec::new();
        if let Some(parent) = parent
            && prev.is_none()
            && block_truthy(parent)
        {
            match run_callback(
                self.ctx,
                callback,
                parent,
                "first_child",
                &hooked_blocks,
                &self.context,
            ) {
                Ok(m) => markup.extend(m),
                Err(e) => self.error = Some(e),
            }
        }
        match run_callback(
            self.ctx,
            callback,
            block,
            "before",
            &hooked_blocks,
            &self.context,
        ) {
            Ok(m) => markup.extend(m),
            Err(e) => self.error = Some(e),
        }
        Some(markup)
    }

    fn post(
        &mut self,
        block: &mut Block,
        parent: Option<&mut Block>,
        next: Option<&Block>,
    ) -> Option<Vec<u8>> {
        let (hooked_blocks, callback) = self.hooks.clone()?;
        let mut markup = Vec::new();
        match run_callback(
            self.ctx,
            callback,
            block,
            "after",
            &hooked_blocks,
            &self.context,
        ) {
            Ok(m) => markup.extend(m),
            Err(e) => self.error = Some(e),
        }
        if let Some(parent) = parent
            && next.is_none()
            && block_truthy(parent)
        {
            match run_callback(
                self.ctx,
                callback,
                parent,
                "last_child",
                &hooked_blocks,
                &self.context,
            ) {
                Ok(m) => markup.extend(m),
                Err(e) => self.error = Some(e),
            }
        }
        Some(markup)
    }
}

/// A parsed block array is truthy when it has any entries (always).
fn block_truthy(_block: &Block) -> bool {
    true
}

/// apply_block_hooks_to_content( $content, $context, $callback ). `stylesheet`
/// is get_stylesheet() for the template part theme attribute.
pub fn apply_block_hooks_to_content<C: HookContext + 'static>(
    ctx: &mut C,
    content: &[u8],
    context: &Value,
    callback: HookCallback,
    stylesheet: &[u8],
) -> Result<Vec<u8>, RenderError> {
    let mut hooked_blocks = get_hooked_blocks();
    let has_filter = ctx.hooks().has("hooked_block_types", None, None).to_bool();
    let use_hooks = !hooked_blocks.is_empty() || has_filter;

    let allows_multiple: MultipleCache = Arc::new(Mutex::new(Vec::new()));
    // Drop single-instance hooked blocks already present in the content.
    let anchors: Vec<Key> = hooked_blocks.iter().map(|(k, _)| k.clone()).collect();
    for anchor in anchors {
        let Some(Value::Array(positions)) = hooked_blocks.get(&anchor).cloned() else {
            continue;
        };
        let mut positions = positions;
        let position_keys: Vec<Key> = positions.iter().map(|(k, _)| k.clone()).collect();
        for position in position_keys {
            let Some(Value::Array(mut types)) = positions.get(&position).cloned() else {
                continue;
            };
            let type_keys: Vec<(Key, Value)> =
                types.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            for (index, hooked) in type_keys {
                let Value::String(name) = &hooked else {
                    continue;
                };
                let definition = registry::get_registered(name);
                let multiple = registry::block_has_support(definition, &["multiple"], true);
                allows_multiple
                    .lock()
                    .expect("lock")
                    .push((name.clone(), multiple));
                if !multiple && crate::has_block_in_content(name, content) {
                    types.remove(&index);
                }
            }
            if types.is_empty() {
                positions.remove(&position);
            } else {
                positions.insert(position, Value::Array(types));
            }
        }
        if positions.is_empty() {
            hooked_blocks.remove(&anchor);
        } else {
            hooked_blocks.insert(anchor, Value::Array(positions));
        }
    }

    // add_filter( 'hooked_block_types', $suppress_single_instance_blocks, PHP_INT_MAX )
    let present: Arc<Mutex<Vec<Vec<u8>>>> = Arc::new(Mutex::new(Vec::new()));
    let content_owned = content.to_vec();
    let known = Arc::clone(&allows_multiple);
    let suppress = Callback {
        accepted_args: 1,
        function: Arc::new(move |_: &mut C, args: &[Value]| {
            let Some(Value::Array(types)) = args.first() else {
                return args.first().cloned().unwrap_or(Value::Null);
            };
            let mut types = types.clone();
            let entries: Vec<(Key, Value)> =
                types.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            for (index, hooked) in entries {
                let Value::String(name) = &hooked else {
                    continue;
                };
                let multiple = {
                    let mut known = known.lock().expect("lock");
                    match known.iter().find(|(n, _)| n == name) {
                        Some((_, m)) => *m,
                        None => {
                            let m = registry::block_has_support(
                                registry::get_registered(name),
                                &["multiple"],
                                true,
                            );
                            known.push((name.clone(), m));
                            m
                        }
                    }
                };
                if multiple {
                    continue;
                }
                let mut present = present.lock().expect("lock");
                if present.contains(name) || crate::has_block_in_content(name, &content_owned) {
                    types.remove(&index);
                } else {
                    present.push(name.clone());
                }
            }
            Value::Array(types)
        }),
    };
    ctx.hooks().add(
        "hooked_block_types",
        "suppress_single_instance_blocks",
        i64::MAX,
        suppress,
    );

    let blocks = Parser::new(content).parse();
    let mut visitor = HookVisitor {
        ctx,
        hooks: use_hooks.then_some((hooked_blocks, callback)),
        context: context.clone(),
        stylesheet: stylesheet.to_vec(),
        error: None,
    };
    let result = serialize::traverse_and_serialize_blocks_with(&blocks, &mut visitor);
    let error = visitor.error.take();
    ctx.hooks().remove(
        "hooked_block_types",
        "suppress_single_instance_blocks",
        i64::MAX,
    );
    if let Some(error) = error {
        return Err(error);
    }
    result.map_err(|e| RenderError::Unsupported(e.to_string()))
}
