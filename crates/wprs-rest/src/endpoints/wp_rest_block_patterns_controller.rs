//! WP_REST_Block_Patterns_Controller (`/wp/v2/block-patterns/patterns`):
//! the patterns registry of the active bundled theme, the core patterns
//! (block-patterns.php::_register_core_block_patterns_and_categories) and
//! the theme's patterns/ files (_register_theme_block_patterns), in
//! registration order. Pattern Directory patterns are never loaded
//! (docs/DEVIATIONS.md; SPEC 6.21).
use crate::{Outcome, RestContext, RestError, RestErrorResponse, RestResponse, assoc, list, text};
use wprs_php::{Key, Value};

/// The core patterns as the pinned reference registers them (en_US).
fn core_patterns() -> &'static serde_json::Value {
    static DATA: std::sync::OnceLock<serde_json::Value> = std::sync::OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/core-patterns.json"))
            .expect("pinned core pattern data")
    })
}

/// get_items_permissions_check: edit_posts, or any REST post type's
/// edit_posts capability.
pub(crate) fn permission<C: RestContext>(
    ctx: &mut C,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    for cap in [
        b"edit_posts".as_slice(),
        b"edit_pages",
        b"edit_theme_options",
    ] {
        if crate::can(ctx, cap, &[])? {
            return Ok(Ok(()));
        }
    }
    Ok(Err(RestErrorResponse {
        code: "rest_cannot_view",
        message: "Sorry, you are not allowed to view the registered block patterns.",
        status: crate::auth_required_code(ctx),
    }))
}

/// migrate_pattern_categories.
fn migrate(category: &str) -> &str {
    match category {
        "buttons" => "call-to-action",
        "columns" => "text",
        "query" => "posts",
        other => other,
    }
}

/// prepare_item_for_response for one registered pattern (properties as
/// registered, with its loaded content).
fn prepare<C: RestContext>(
    ctx: &mut C,
    stylesheet: &str,
    theme: Option<&'static wprs_theme::bundled::Bundled>,
    pattern: &serde_json::Value,
    content: &str,
) -> Result<Value, RestError> {
    // get_all_registered: apply_block_hooks_to_content; then
    // resolve_pattern_blocks over the parsed content.
    let blocks = wprs_blocks::Parser::new(content.as_bytes()).parse();
    let blocks = inject_theme(blocks, stylesheet);
    let mut state = crate::templates::PatternState {
        inner_content: None,
        seen: Vec::new(),
    };
    let blocks =
        crate::templates::resolve_pattern_blocks(ctx, stylesheet, theme, blocks, &mut state)?;
    let content = wprs_blocks::serialize::blocks(&blocks)
        .map_err(|e| RestError::Unsupported(e.to_string()))?;
    let mut data = Vec::new();
    for (item_key, rest_key) in [
        ("name", "name"),
        ("title", "title"),
        ("content", "content"),
        ("description", "description"),
        ("viewportWidth", "viewport_width"),
        ("inserter", "inserter"),
        ("categories", "categories"),
        ("keywords", "keywords"),
        ("blockTypes", "block_types"),
        ("postTypes", "post_types"),
        ("templateTypes", "template_types"),
        ("source", "source"),
    ] {
        if item_key == "content" {
            data.push((rest_key, text(&content)));
            continue;
        }
        let value = &pattern[item_key];
        if value.is_null() {
            continue;
        }
        let value = if item_key == "categories" {
            match value.as_array() {
                Some(categories) => serde_json::Value::Array(
                    categories
                        .iter()
                        .map(|c| match c.as_str() {
                            Some(c) => serde_json::Value::String(migrate(c).to_string()),
                            None => c.clone(),
                        })
                        .collect(),
                ),
                None => value.clone(),
            }
        } else {
            value.clone()
        };
        data.push((rest_key, Value::from_json(value)));
    }
    Ok(assoc(data))
}

/// _inject_theme_attribute_in_template_part_block over the pattern blocks.
pub(crate) fn inject_theme(
    mut blocks: Vec<wprs_blocks::Block>,
    stylesheet: &str,
) -> Vec<wprs_blocks::Block> {
    fn visit(blocks: &mut [wprs_blocks::Block], stylesheet: &str) {
        for block in blocks {
            if block.name.as_deref() == Some(b"core/template-part")
                && let Value::Array(attrs) = &mut block.attrs
            {
                let key = Key::from_bytes(b"theme".to_vec());
                if attrs.get(&key).is_none_or(|v| matches!(v, Value::Null)) {
                    attrs.insert(key, text(stylesheet.as_bytes()));
                }
            }
            visit(&mut block.inner_blocks, stylesheet);
        }
    }
    visit(&mut blocks, stylesheet);
    blocks
}

/// get_items.
pub(crate) fn get_items<C: RestContext>(ctx: &mut C) -> Outcome {
    for hook in [
        "hooked_block_types",
        "should_load_remote_block_patterns",
        "rest_prepare_block_pattern",
        "register_block_pattern_args",
    ] {
        crate::require_unhooked(ctx, hook)?;
    }
    let (stylesheet, theme) = crate::global_styles::current_theme(ctx)?;
    let mut items = Vec::new();
    for pattern in core_patterns()["patterns"].as_array().into_iter().flatten() {
        let content = pattern["content"].as_str().unwrap_or_default().to_string();
        items.push(prepare(ctx, stylesheet, theme, pattern, &content)?);
    }
    match theme {
        Some(bundled) => {
            for pattern in wprs_theme::patterns::theme_patterns(bundled) {
                let slug = pattern["name"].as_str().unwrap_or_default();
                let Some(content) = wprs_theme::patterns::registered_content(ctx, bundled, slug)?
                else {
                    return crate::unsupported(format!("content of pattern {slug}"));
                };
                items.push(prepare(ctx, stylesheet, Some(bundled), pattern, &content)?);
            }
        }
        None => {
            for pattern in wprs_theme::classic::registered_block_patterns(ctx) {
                let content = pattern["content"].as_str().unwrap_or_default().to_string();
                items.push(prepare(ctx, stylesheet, None, &pattern, &content)?);
            }
        }
    }
    Ok(Ok(RestResponse::new(list(items))))
}

/// This module's REST handlers (see `crate::handlers`).
pub(crate) fn handlers<C: RestContext + 'static>() -> Vec<crate::handlers::Handler<C>> {
    use crate::handlers::{Handler, READABLE};
    vec![Handler::new(
        "/wp/v2/block-patterns/patterns",
        READABLE,
        |ctx, _| crate::block_patterns::get_items(ctx),
    )]
}

/// The permission_callback of each endpoint.
pub(crate) fn permissions<C: RestContext>() -> Vec<crate::handlers::Permission<C>> {
    use crate::handlers::{Permission, READABLE};
    vec![Permission::new(
        "/wp/v2/block-patterns/patterns",
        READABLE,
        |ctx, _| permission(ctx),
    )]
}
