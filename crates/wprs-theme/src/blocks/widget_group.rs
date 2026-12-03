//! blocks/widget-group.php::render_block_core_widget_group and its
//! dynamic_sidebar_before / dynamic_sidebar_after hooks.
use crate::{ThemeContext, ThemeError};
use std::sync::Arc;
use wprs_blocks::Block;
use wprs_hooks::Callback;
use wprs_php::{Key, PhpArray, Value};

/// Global `$_sidebar_being_rendered`, noted on `dynamic_sidebar_before` and
/// cleared on `dynamic_sidebar_after`.
#[derive(Debug, Default)]
struct SidebarBeingRendered(Option<Vec<u8>>);

fn sidebar_string(sidebar: &PhpArray, name: &str) -> Vec<u8> {
    match sidebar.get(&Key::from_bytes(name.as_bytes().to_vec())) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Int(n)) => n.to_string().into_bytes(),
        _ => Vec::new(),
    }
}

/// Registers `note_sidebar_being_rendered` and `discard_sidebar_being_rendered`
/// on `dynamic_sidebar_before` and `dynamic_sidebar_after`.
pub(crate) fn register_hooks<C: ThemeContext + 'static>(ctx: &mut C) {
    ctx.hooks().add(
        "dynamic_sidebar_before",
        "note_sidebar_being_rendered",
        10,
        Callback {
            function: Arc::new(|ctx: &mut C, args: &[Value]| {
                let index = match args.first() {
                    Some(Value::String(s)) => Some(s.clone()),
                    Some(Value::Int(n)) => Some(n.to_string().into_bytes()),
                    _ => None,
                };
                ctx.theme_state()
                    .features
                    .get_mut::<SidebarBeingRendered>()
                    .0 = index;
                Value::Null
            }),
            accepted_args: 1,
        },
    );
    ctx.hooks().add(
        "dynamic_sidebar_after",
        "discard_sidebar_being_rendered",
        10,
        Callback {
            function: Arc::new(|ctx: &mut C, _: &[Value]| {
                ctx.theme_state()
                    .features
                    .get_mut::<SidebarBeingRendered>()
                    .0 = None;
                Value::Null
            }),
            accepted_args: 0,
        },
    );
}

/// blocks/widget-group.php::render_block_core_widget_group.
pub fn render<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<Vec<u8>, ThemeError> {
    let sidebar_id = ctx
        .theme_state()
        .features
        .get_mut::<SidebarBeingRendered>()
        .0
        .clone();
    let (before_title, after_title) = match sidebar_id.as_deref().and_then(|id| {
        ctx.theme_state()
            .classic
            .widgets
            .sidebars
            .iter()
            .find(|(known, _)| known.as_slice() == id)
            .map(|(_, sidebar)| sidebar.clone())
    }) {
        Some(sidebar) => (
            sidebar_string(&sidebar, "before_title"),
            sidebar_string(&sidebar, "after_title"),
        ),
        None => (b"<h2 class=\"widget-title\">".to_vec(), b"</h2>".to_vec()),
    };

    let attrs = crate::widgets::attributes(block)?;
    let mut html = Vec::new();
    if let Some(Value::String(title)) = attrs.get(&crate::widgets::key("title"))
        && !title.is_empty()
        && title != b"0"
    {
        html.extend_from_slice(&before_title);
        html.extend(crate::blocks::escape_html(ctx, title)?);
        html.extend_from_slice(&after_title);
    }

    html.extend_from_slice(b"<div class=\"wp-widget-group__inner-blocks\">");
    for (index, inner) in block.inner_blocks.iter().enumerate() {
        html.extend(
            wprs_blocks::render::render_inner_block(ctx, index, inner)
                .map_err(|error| ThemeError::Unsupported(error.to_string()))?,
        );
    }
    html.extend_from_slice(b"</div>");
    Ok(html)
}

/// The dynamic blocks this module renders (their render_callback).
pub(crate) fn renderers<C: ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    use crate::blocks::Renderer;
    vec![Renderer::new(b"core/widget-group", |ctx, block, _| {
        render(ctx, block)
    })]
}
