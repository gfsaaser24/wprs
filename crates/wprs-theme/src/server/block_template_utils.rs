//! Ports of pure helpers of `wp-includes/block-template-utils.php`: `get_template_hierarchy`,
//! `wp_is_theme_directory_ignored`, `_flatten_blocks`, the template-part `theme` attribute helpers
//! and `_filter_block_template_part_area`.

use crate::block_template_defaults::{POST_TYPES, TAXONOMIES};
use wprs_hooks::{HookContext, apply_filters};
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn s(v: &[u8]) -> Value {
    Value::String(v.to_vec())
}

fn list(items: &[Vec<u8>]) -> Value {
    let mut a = PhpArray::new();
    for (i, v) in items.iter().enumerate() {
        a.insert(Key::Int(i as i64), s(v));
    }
    Value::Array(a)
}

/// `get_template_hierarchy( $slug, $is_custom = false, $template_prefix = '' )`
pub fn get_template_hierarchy<C: HookContext>(
    ctx: &mut C,
    slug: &[u8],
    is_custom: bool,
    template_prefix: &[u8],
) -> Value {
    if slug == b"index" {
        return apply_filters(
            ctx,
            "index_template_hierarchy",
            list(&[b"index".to_vec()]),
            &[],
        );
    }
    if is_custom {
        return apply_filters(
            ctx,
            "page_template_hierarchy",
            list(&[b"page".to_vec(), b"singular".to_vec(), b"index".to_vec()]),
            &[],
        );
    }
    if slug == b"front-page" {
        return apply_filters(
            ctx,
            "frontpage_template_hierarchy",
            list(&[b"front-page".to_vec(), b"home".to_vec(), b"index".to_vec()]),
            &[],
        );
    }
    let mut hierarchy: Vec<Vec<u8>> = vec![slug.to_vec()];
    let before_dash = |v: &[u8]| v.split(|b| *b == b'-').next().unwrap_or_default().to_vec();
    let prefix_set = !template_prefix.is_empty() && template_prefix != b"0";
    if prefix_set {
        let kind = before_dash(template_prefix);
        if template_prefix != slug && template_prefix != kind.as_slice() {
            hierarchy.push(template_prefix.to_vec());
        }
        if slug != kind.as_slice() {
            hierarchy.push(kind);
        }
    } else if let Some(base) = [
        &b"author-"[..],
        b"category-",
        b"archive-",
        b"tag-",
        b"page-",
    ]
    .iter()
    .find(|p| slug.starts_with(p) && slug.len() > p.len())
    {
        hierarchy.push(base[..base.len() - 1].to_vec());
    } else if let Some((kind, remaining)) = [(&b"taxonomy-"[..], false), (b"single-", true)]
        .iter()
        .find(|(p, _)| slug.starts_with(p) && slug.len() > p.len())
        .map(|(p, single)| {
            (
                if *single {
                    b"single".to_vec()
                } else {
                    b"taxonomy".to_vec()
                },
                slug[p.len()..].to_vec(),
            )
        })
    {
        let items: &[&str] = if kind == b"single" {
            POST_TYPES
        } else {
            TAXONOMIES
        };
        for item in items {
            let item = item.as_bytes();
            if !remaining.starts_with(item) {
                continue;
            }
            if remaining == item {
                hierarchy.push(kind.clone());
                break;
            }
            if remaining.len() > item.len() + 1 {
                hierarchy.push([kind.as_slice(), b"-", item].concat());
                hierarchy.push(kind.clone());
                break;
            }
        }
    }
    if slug.starts_with(b"author")
        || slug.starts_with(b"taxonomy")
        || slug.starts_with(b"category")
        || slug.starts_with(b"tag")
        || slug == b"date"
    {
        hierarchy.push(b"archive".to_vec());
    }
    if slug == b"attachment" {
        hierarchy.push(b"single".to_vec());
    }
    if slug.starts_with(b"single") || slug.starts_with(b"page") || slug == b"attachment" {
        hierarchy.push(b"singular".to_vec());
    }
    hierarchy.push(b"index".to_vec());
    let template_type = if prefix_set {
        before_dash(template_prefix)
    } else {
        before_dash(slug)
    };
    const VALID: [&str; 18] = [
        "404",
        "archive",
        "attachment",
        "author",
        "category",
        "date",
        "embed",
        "frontpage",
        "home",
        "index",
        "page",
        "paged",
        "privacypolicy",
        "search",
        "single",
        "singular",
        "tag",
        "taxonomy",
    ];
    if VALID
        .iter()
        .any(|v| v.as_bytes() == template_type.as_slice())
    {
        let name = format!(
            "{}_template_hierarchy",
            String::from_utf8_lossy(&template_type)
        );
        return apply_filters(ctx, &name, list(&hierarchy), &[]);
    }
    list(&hierarchy)
}

/// `wp_is_theme_directory_ignored( $path )`
pub fn wp_is_theme_directory_ignored(path: &[u8]) -> bool {
    [
        ".DS_Store",
        ".svn",
        ".git",
        ".hg",
        ".bzr",
        "node_modules",
        "vendor",
    ]
    .iter()
    .any(|d| path.starts_with(d.as_bytes()))
}

/// `_flatten_blocks( &$blocks )`: breadth-first list of every block (outer first).
pub fn flatten_blocks(blocks: &[Value]) -> Vec<Value> {
    let mut all = Vec::new();
    let mut queue: std::collections::VecDeque<Value> = blocks.iter().cloned().collect();
    while let Some(block) = queue.pop_front() {
        if let Value::Array(a) = &block
            && let Some(Value::Array(inner)) = a.get(&key("innerBlocks"))
        {
            for (_, b) in inner.iter() {
                queue.push_back(b.clone());
            }
        }
        all.push(block);
    }
    all
}

/// `_inject_theme_attribute_in_template_part_block( &$block )` with `get_stylesheet()`.
pub fn inject_theme_attribute_in_template_part_block(block: &Value, stylesheet: &[u8]) -> Value {
    let Value::Array(b) = block else {
        return block.clone();
    };
    if b.get(&key("blockName")) != Some(&s(b"core/template-part")) {
        return block.clone();
    }
    let mut attrs = match b.get(&key("attrs")) {
        Some(Value::Array(a)) => a.clone(),
        _ => PhpArray::new(),
    };
    if attrs.get(&key("theme")).is_none_or(|v| *v == Value::Null) {
        attrs.insert(key("theme"), s(stylesheet));
        let mut out = b.clone();
        out.insert(key("attrs"), Value::Array(attrs));
        return Value::Array(out);
    }
    block.clone()
}

/// `_remove_theme_attribute_from_template_part_block( &$block )`
pub fn remove_theme_attribute_from_template_part_block(block: &Value) -> Value {
    let Value::Array(b) = block else {
        return block.clone();
    };
    if b.get(&key("blockName")) != Some(&s(b"core/template-part")) {
        return block.clone();
    }
    if let Some(Value::Array(attrs)) = b.get(&key("attrs"))
        && attrs.get(&key("theme")).is_some_and(|v| *v != Value::Null)
    {
        let mut attrs = attrs.clone();
        attrs.remove(&key("theme"));
        let mut out = b.clone();
        out.insert(key("attrs"), Value::Array(attrs));
        return Value::Array(out);
    }
    block.clone()
}

/// `_filter_block_template_part_area( $type )`: the area and the `wp_trigger_error()` message, if any.
pub fn filter_block_template_part_area<C: HookContext>(
    ctx: &mut C,
    kind: &[u8],
) -> (Vec<u8>, Option<String>) {
    let mut areas = PhpArray::new();
    for (i, a) in ["uncategorized", "header", "footer", "navigation-overlay"]
        .iter()
        .enumerate()
    {
        let mut def = PhpArray::new();
        def.insert(key("area"), s(a.as_bytes()));
        areas.insert(Key::Int(i as i64), Value::Array(def));
    }
    let areas = apply_filters(
        ctx,
        "default_wp_template_part_areas",
        Value::Array(areas),
        &[],
    );
    if let Value::Array(a) = &areas
        && a.iter().any(|(_, d)| matches!(d, Value::Array(d) if d.get(&key("area")).is_some_and(|v| matches!(v, Value::String(x) if x == kind))))
    {
        return (kind.to_vec(), None);
    }
    (
        b"uncategorized".to_vec(),
        Some(format!(
            "\"{}\" is not a supported wp_template_part area value and has been added as \"uncategorized\".",
            String::from_utf8_lossy(kind)
        )),
    )
}
