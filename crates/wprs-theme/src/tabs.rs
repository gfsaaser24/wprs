//! blocks/tabs.php, blocks/tab-list.php and blocks/tab-panel.php. The tabs
//! id and list come from block_core_tabs_provide_context (render.rs); the
//! directives are processed by the root's pass in interactivity.rs.
use crate::{ThemeContext, ThemeError};
use wprs_blocks::Block;
use wprs_html::tag_processor::{Attribute, AttributeValue, Query, TagProcessor};
use wprs_php::{Key, Value};

fn unsupported<T>(what: &str) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(what.into()))
}

fn context<C: ThemeContext>(ctx: &mut C, name: &str) -> Option<Value> {
    ctx.render_state()
        .context
        .get(&Key::from_bytes(name.as_bytes().to_vec()))
        .cloned()
}

fn class_query(class: &[u8]) -> Query {
    Query {
        tag_name: None,
        class_name: Some(class.to_vec()),
        match_offset: 0,
        visit_closers: false,
    }
}

fn text(value: &[u8]) -> AttributeValue {
    AttributeValue::Text(value.to_vec())
}

/// wp_json_encode() of a string with the default flags.
fn json_string(s: &[u8], out: &mut Vec<u8>) -> Result<(), ThemeError> {
    let Ok(s) = std::str::from_utf8(s) else {
        return unsupported("invalid UTF-8 in tabs JSON");
    };
    out.push(b'"');
    for c in s.chars() {
        match c {
            '"' => out.extend(b"\\\""),
            '\\' => out.extend(b"\\\\"),
            '/' => out.extend(b"\\/"),
            '\n' => out.extend(b"\\n"),
            '\r' => out.extend(b"\\r"),
            '\t' => out.extend(b"\\t"),
            '\u{8}' => out.extend(b"\\b"),
            '\u{c}' => out.extend(b"\\f"),
            c if (c as u32) < 0x20 || (c as u32) > 0x7e => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    out.extend(format!("\\u{unit:04x}").as_bytes());
                }
            }
            c => out.push(c as u8),
        }
    }
    out.push(b'"');
    Ok(())
}

fn tabs_list<C: ThemeContext>(ctx: &mut C) -> Result<Vec<Vec<u8>>, ThemeError> {
    match context(ctx, "core/tabs-list") {
        None => Ok(Vec::new()),
        Some(Value::Array(list)) => list
            .iter()
            .map(|(_, v)| match v {
                Value::String(s) => Ok(s.clone()),
                _ => unsupported("non-string tab id"),
            })
            .collect(),
        Some(_) => unsupported("non-array tabs list"),
    }
}

/// block_core_tabs_render_block_callback.
pub fn tabs<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
    content: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    let active = match crate::blocks::attribute(block, &["activeTabIndex"]) {
        None | Some(Value::Null) => b"0".to_vec(),
        Some(Value::Int(n)) => n.to_string().into_bytes(),
        Some(Value::String(s)) if Value::String(s.clone()).numeric_value().is_some() => {
            let mut out = Vec::new();
            json_string(s, &mut out)?;
            out
        }
        Some(_) => return unsupported("non-integer activeTabIndex"),
    };
    let list = tabs_list(ctx)?;
    let tabs_id = context(ctx, "core/tabs-id").unwrap_or(Value::Null);
    if !tabs_id.to_bool() {
        // If malformed tabs, return early to avoid errors.
        return Ok(Vec::new());
    }
    let Value::String(tabs_id) = tabs_id else {
        return unsupported("non-string tabs id");
    };
    let mut p = TagProcessor::new(content.to_vec());
    p.next_tag(Some(&class_query(b"wp-block-tabs")));
    p.set_attribute(b"data-wp-interactive", text(b"core/tabs"));
    let mut json = b"{\"tabsId\":".to_vec();
    json_string(&tabs_id, &mut json)?;
    json.extend(b",\"activeTabIndex\":");
    json.extend(active);
    json.push(b'}');
    p.set_attribute(b"data-wp-context", AttributeValue::Text(json));
    p.set_attribute(b"data-wp-init", text(b"callbacks.onTabsInit"));
    p.set_attribute(b"data-wp-on--keydown", text(b"actions.handleTabKeyDown"));
    let output = p.get_updated_html();
    let tabs_id = String::from_utf8(tabs_id)
        .map_err(|_| ThemeError::Unsupported("invalid UTF-8 in tabs ID".into()))?;
    let ids = list
        .into_iter()
        .map(|id| {
            String::from_utf8(id)
                .map_err(|_| ThemeError::Unsupported("invalid UTF-8 in tab ID".into()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    crate::interactivity::state_merge(ctx, "core/tabs", serde_json::json!({tabs_id: ids}))?;
    // WP_Block::render enqueues the view module for non-empty output.
    if !output.iter().all(|c| b" \t\n\r\0\x0b".contains(c)) {
        crate::script_modules::enqueue(ctx, "@wordpress/block-library/tabs/view");
    }
    Ok(output)
}

/// block_core_tab_list_render_callback.
pub fn tab_list<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
    content: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    let list = tabs_list(ctx)?;
    let label = match crate::blocks::attribute(block, &["ariaLabel"]) {
        Some(Value::String(s)) if Value::String(s.clone()).to_bool() => {
            if s.contains(&b'<') {
                return unsupported("tab list aria labels with markup");
            }
            wprs_formatting::protocols::trim(s).to_vec()
        }
        Some(v) if v.to_bool() => return unsupported("non-string tab list aria label"),
        _ => b"Tabbed content".to_vec(),
    };
    let mut p = TagProcessor::new(content.to_vec());
    if p.next_tag(Some(&class_query(b"wp-block-tab-list"))) {
        p.set_attribute(b"aria-label", AttributeValue::Text(label));
    }
    if list.is_empty() {
        return Ok(p.get_updated_html());
    }
    let button = Query {
        tag_name: Some(b"button".to_vec()),
        class_name: None,
        match_offset: 0,
        visit_closers: false,
    };
    let mut index = 0usize;
    while p.next_tag(Some(&button)) {
        let Some(id) = list.get(index) else { break };
        p.set_attribute(
            b"id",
            AttributeValue::Text([b"tab__".as_slice(), id].concat()),
        );
        p.set_attribute(b"aria-controls", AttributeValue::Text(id.clone()));
        p.set_attribute(b"data-wp-on--click", text(b"actions.handleTabClick"));
        p.set_attribute(b"data-wp-on--keydown", text(b"actions.handleTabKeyDown"));
        p.set_attribute(b"data-wp-bind--aria-selected", text(b"state.isActiveTab"));
        p.set_attribute(b"data-wp-bind--tabindex", text(b"state.tabIndexAttribute"));
        p.set_attribute(
            b"data-wp-context",
            AttributeValue::Text(format!("{{\"tabIndex\":{index}}}").into_bytes()),
        );
        index += 1;
    }
    Ok(p.get_updated_html())
}

/// block_core_tab_panel_render's static $tab_counters.
#[derive(Debug, Default)]
struct TabCounters(Vec<(Vec<u8>, i64)>);

/// block_core_tab_panel_render, with its static $tab_counters.
pub fn tab_panel<C: ThemeContext>(ctx: &mut C, content: &[u8]) -> Result<Vec<u8>, ThemeError> {
    let tabs_id = match context(ctx, "core/tabs-id") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::String(s)) => s,
        Some(_) => return unsupported("non-string tabs id"),
    };
    let counters = &mut ctx.theme_state().features.get_mut::<TabCounters>().0;
    let index = match counters.iter_mut().find(|(id, _)| *id == tabs_id) {
        Some((_, n)) => {
            *n += 1;
            *n - 1
        }
        None => {
            counters.push((tabs_id.clone(), 1));
            0
        }
    };
    let mut p = TagProcessor::new(content.to_vec());
    p.next_tag(Some(&class_query(b"wp-block-tab-panel")));
    let mut tab_id = match p.get_attribute(b"id") {
        Some(Attribute::Value(v)) => v,
        Some(Attribute::True) => b"1".to_vec(),
        None => Vec::new(),
    };
    if tab_id.is_empty() || tab_id == b"0" {
        tab_id = if tabs_id.is_empty() || tabs_id == b"0" {
            format!("tab-{index}").into_bytes()
        } else {
            [tabs_id.as_slice(), format!("-tab-{index}").as_bytes()].concat()
        };
        p.set_attribute(b"id", AttributeValue::Text(tab_id.clone()));
    }
    p.set_attribute(
        b"aria-labelledby",
        AttributeValue::Text([b"tab__".as_slice(), &tab_id].concat()),
    );
    p.set_attribute(b"data-wp-bind--hidden", text(b"!state.isActiveTab"));
    Ok(p.get_updated_html())
}

/// The dynamic blocks this module renders (their render_callback).
pub(crate) fn renderers<C: crate::ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    use crate::blocks::Renderer;
    vec![
        Renderer::new(b"core/tabs", tabs),
        Renderer::new(b"core/tab-list", tab_list),
        Renderer::new(b"core/tab-panel", |ctx, _, inner| tab_panel(ctx, inner)),
    ]
}
