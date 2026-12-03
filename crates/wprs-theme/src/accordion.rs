//! blocks/accordion.php and blocks/accordion-item.php (render callbacks).
use crate::blocks::attribute;
use crate::interactivity::{Derived, state_derived};
use crate::{ThemeContext, ThemeError};
use wprs_blocks::Block;
use wprs_html::tag_processor::{AttributeValue, Query, TagProcessor};
use wprs_php::Value;

fn class_query(class: &[u8]) -> Query {
    Query {
        class_name: Some(class.to_vec()),
        ..Query::default()
    }
}

fn text(value: impl Into<Vec<u8>>) -> AttributeValue {
    AttributeValue::Text(value.into())
}

/// render_block_core_accordion.
pub fn render<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
    content: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    // if ( ! $content ): '' and '0'.
    if content.is_empty() || content == b"0" {
        return Ok(content.to_vec());
    }
    // WP_Block::render enqueues the block type's view script module.
    crate::script_modules::enqueue(ctx, "@wordpress/block-library/accordion/view");
    let autoclose = if attribute(block, &["autoclose"]).is_some_and(Value::to_bool) {
        "true"
    } else {
        "false"
    };
    let mut p = TagProcessor::new(content);
    if p.next_tag(Some(&class_query(b"wp-block-accordion"))) {
        p.set_attribute(b"data-wp-interactive", text("core/accordion"));
        p.set_attribute(
            b"data-wp-context",
            text(format!(
                "{{ \"autoclose\": {autoclose}, \"accordionItems\": [] }}"
            )),
        );
        return Ok(p.get_updated_html());
    }
    Ok(content.to_vec())
}

/// block_core_accordion_item_render.
pub fn item<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
    content: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    if content.is_empty() {
        return Ok(Vec::new());
    }
    let mut content = content.to_vec();
    let mut p = TagProcessor::new(content.as_slice());
    // wp_unique_id( 'accordion-item-' ).
    ctx.theme_state().unique_id += 1;
    let unique_id = format!("accordion-item-{}", ctx.theme_state().unique_id);
    state_derived(ctx, "core/accordion", "isOpen", Derived::AccordionIsOpen);
    let open_by_default = attribute(block, &["openByDefault"]).is_some_and(Value::to_bool);
    if p.next_tag(Some(&class_query(b"wp-block-accordion-item"))) {
        let open = if open_by_default { "true" } else { "false" };
        p.set_attribute(
            b"data-wp-context",
            text(format!(
                "{{ \"id\": \"{unique_id}\", \"openByDefault\": {open} }}"
            )),
        );
        p.set_attribute(b"data-wp-class--is-open", text("state.isOpen"));
        p.set_attribute(b"data-wp-init", text("callbacks.initAccordionItems"));
        p.set_attribute(
            b"data-wp-on-window--hashchange",
            text("callbacks.hashChange"),
        );
        if p.next_tag(Some(&class_query(b"wp-block-accordion-heading__toggle"))) {
            p.set_attribute(b"data-wp-on--click", text("actions.toggle"));
            p.set_attribute(b"id", text(unique_id.clone()));
            p.set_attribute(b"aria-controls", text(format!("{unique_id}-panel")));
            p.set_attribute(b"data-wp-bind--aria-expanded", text("state.isOpen"));
            if p.next_tag(Some(&class_query(b"wp-block-accordion-panel"))) {
                p.set_attribute(b"id", text(format!("{unique_id}-panel")));
                p.set_attribute(b"aria-labelledby", text(unique_id.clone()));
                p.set_attribute(b"data-wp-bind--hidden", text("state.isHidden"));
                p.set_attribute(
                    b"data-wp-on--beforematch",
                    text("actions.handleBeforeMatch"),
                );
                content = p.get_updated_html();
            }
        }
    }
    // A collapsed item's images get fetchpriority=low.
    if !open_by_default {
        let mut images = TagProcessor::new(content.as_slice());
        let img = Query {
            tag_name: Some(b"IMG".to_vec()),
            ..Query::default()
        };
        while images.next_tag(Some(&img)) {
            images.set_attribute(b"fetchpriority", text("low"));
        }
        content = images.get_updated_html();
    }
    Ok(content)
}

/// The dynamic blocks this module renders (their render_callback).
pub(crate) fn renderers<C: crate::ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    use crate::blocks::Renderer;
    vec![
        Renderer::new(b"core/accordion", render),
        Renderer::new(b"core/accordion-item", item),
    ]
}
