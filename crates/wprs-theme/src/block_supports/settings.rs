//! block-supports/settings.php: block-level presets (`__experimentalSettings`,
//! the `settings` attribute of core/group). _wp_add_block_level_preset_styles
//! (pre_render_block) builds a WP_Theme_JSON from the sanitized settings and
//! queues its preset variables and classes, scoped to the block's
//! `wp-settings-<md5>` class, with wp_enqueue_block_support_styles.
//! _wp_add_block_level_presets_class (the render_block half) lives in
//! wprs-blocks' core filter table.
use crate::stylesheet::{presets_with, variables_with};
use crate::theme_json::{constants, normalize, sanitize, sanitize_viewport_settings};
use crate::{ThemeContext, ThemeError};
use serde_json::{Value as Json, json};
use wprs_php::{Key, Value};

fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

/// The styles wp_enqueue_block_support_styles queued, in order: printed at
/// wp_head (block themes) or wp_footer (classic themes), priority 10.
#[derive(Debug, Default)]
pub struct BlockSupportStyles {
    pub styles: Vec<String>,
}

fn path_get<'a>(tree: &'a Json, path: &[&str]) -> Option<&'a Json> {
    path.iter().try_fold(tree, |node, key| node.get(*key))
}

fn path_set(tree: &mut Json, path: &[&str], value: Json) {
    let mut node = tree;
    for key in path {
        if !node.is_object() {
            *node = json!({});
        }
        node = node
            .as_object_mut()
            .unwrap()
            .entry((*key).to_owned())
            .or_insert(Json::Null);
    }
    *node = value;
}

/// PHP empty() on a decoded JSON value.
fn json_empty(value: &Json) -> bool {
    match value {
        Json::Null => true,
        Json::Bool(b) => !b,
        Json::Number(n) => n.as_f64() == Some(0.0),
        Json::String(s) => s.is_empty() || s == "0",
        Json::Array(a) => a.is_empty(),
        Json::Object(o) => o.is_empty(),
    }
}

/// PHP string interpolation of a preset value.
fn php_string(value: Option<&Json>) -> String {
    match value {
        None | Some(Json::Null) | Some(Json::Bool(false)) => String::new(),
        Some(Json::Bool(true)) => "1".into(),
        Some(Json::Number(n)) => n.to_string(),
        Some(Json::String(s)) => s.clone(),
        Some(Json::Array(_) | Json::Object(_)) => "Array".into(),
    }
}

/// WP_Theme_JSON::is_safe_css_declaration.
fn is_safe_css_declaration<C: ThemeContext>(
    ctx: &mut C,
    property: &str,
    value: &str,
) -> Result<bool, ThemeError> {
    let filtered = crate::style_engine::safecss(ctx, format!("{property}: {value}").as_bytes())?;
    let escaped = crate::comments::esc_html(ctx, &filtered)?;
    Ok(escaped.iter().any(|b| !b" \t\n\r\0\x0b".contains(b)))
}

fn json_bytes(value: &Json) -> Option<&[u8]> {
    value.as_str().map(str::as_bytes)
}

/// WP_Theme_JSON::remove_insecure_settings.
fn remove_insecure_settings<C: ThemeContext>(
    ctx: &mut C,
    input: &Json,
    is_root: bool,
) -> Result<Json, ThemeError> {
    let c = constants();
    let mut output = json!({});
    for preset in c["PRESETS_METADATA"].as_array().unwrap() {
        let path: Vec<&str> = preset["path"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p.as_str().unwrap())
            .collect();
        for origin in c["VALID_ORIGINS"].as_array().unwrap() {
            let mut with_origin = path.clone();
            with_origin.push(origin.as_str().unwrap());
            let presets = match path_get(input, &with_origin) {
                None | Some(Json::Null) => continue,
                Some(presets) => presets,
            };
            let items: Vec<&Json> = match presets {
                Json::Array(items) => items.iter().collect(),
                Json::Object(items) => items.values().collect(),
                _ => return unsupported("foreach over a scalar block-level preset list"),
            };
            let mut escaped = Vec::new();
            for item in items {
                // esc_attr( esc_html( $name ) ) === $name and
                // sanitize_html_class( $slug ) === $slug, both strict.
                let (Some(name), Some(slug)) =
                    (json_bytes(&item["name"]), json_bytes(&item["slug"]))
                else {
                    continue;
                };
                let html = crate::comments::esc_html(ctx, name)?;
                if crate::classic::general::esc_attr(ctx, &html)? != name {
                    continue;
                }
                if crate::query_loop::sanitize_html_class(ctx, slug, b"")?.as_slice() != slug {
                    continue;
                }
                let value = if let Some(key) = preset["value_key"].as_str()
                    && item.get(key).is_some_and(|v| !v.is_null())
                {
                    php_string(item.get(key))
                } else if preset["value_func"].is_string() {
                    // wp_get_typography_font_size_value( $preset ) reads the
                    // global settings.
                    return unsupported("block-level font size presets");
                } else {
                    String::new()
                };
                let mut valid = true;
                for property in preset["properties"].as_array().unwrap() {
                    if !is_safe_css_declaration(ctx, property.as_str().unwrap(), &value)? {
                        valid = false;
                        break;
                    }
                }
                if valid {
                    escaped.push(item.clone());
                }
            }
            if !escaped.is_empty() {
                path_set(&mut output, &with_origin, Json::Array(escaped));
            }
        }
    }
    // remove_indirect_properties.
    for (property, paths) in [
        ("gap", &[&["spacing", "blockGap"][..]][..]),
        ("column-gap", &[&["spacing", "blockGap", "left"][..]][..]),
        ("row-gap", &[&["spacing", "blockGap", "top"][..]][..]),
        (
            "max-width",
            &[&["layout", "contentSize"][..], &["layout", "wideSize"][..]][..],
        ),
        (
            "background-image",
            &[
                &["background", "backgroundImage", "url"][..],
                &["background", "gradient"][..],
            ][..],
        ),
    ] {
        for path in paths {
            if let Some(Json::String(value)) = path_get(input, path)
                && is_safe_css_declaration(ctx, property, value)?
            {
                path_set(&mut output, path, Json::String(value.clone()));
            }
        }
    }
    // preserve_valid_typed_settings: boolean type markers in VALID_SETTINGS.
    fn preserve(input: &Json, output: &mut Json, schema: &Json, path: &mut Vec<String>) {
        let Some(schema) = schema.as_object() else {
            return;
        };
        for (key, rule) in schema {
            path.push(key.clone());
            if rule.is_boolean() {
                let refs: Vec<&str> = path.iter().map(String::as_str).collect();
                if let Some(value @ Json::Bool(_)) = path_get(input, &refs) {
                    path_set(output, &refs, value.clone());
                }
            } else if rule.is_object() {
                preserve(input, output, rule, path);
            }
            path.pop();
        }
    }
    preserve(input, &mut output, &c["VALID_SETTINGS"], &mut Vec::new());
    if is_root && let Some(viewport) = input.get("viewport") {
        output["viewport"] = sanitize_viewport_settings(viewport);
    }
    Ok(output)
}

/// WP_Theme_JSON::remove_insecure_properties for a settings-only tree.
fn remove_insecure_properties<C: ThemeContext>(
    ctx: &mut C,
    mut theme_json: Json,
) -> Result<Json, ThemeError> {
    // WP_Theme_JSON_Schema::migrate is a no-op at the latest version.
    sanitize(&mut theme_json, constants(), &[]);
    if theme_json.get("styles").is_some() {
        return unsupported("block-level preset styles with a styles tree");
    }
    let mut sanitized = json!({});
    if let Some(settings) = theme_json.get("settings") {
        let mut nodes: Vec<Vec<String>> = vec![vec!["settings".into()]];
        if let Some(blocks) = settings.get("blocks").and_then(Json::as_object) {
            nodes.extend(
                blocks
                    .keys()
                    .map(|b| vec!["settings".into(), "blocks".into(), b.clone()]),
            );
        }
        for node in nodes {
            let path: Vec<&str> = node.iter().map(String::as_str).collect();
            let input = path_get(&theme_json, &path).cloned().unwrap_or(Json::Null);
            if json_empty(&input) {
                continue;
            }
            let output = remove_insecure_settings(ctx, &input, path.len() == 1)?;
            if !json_empty(&output) {
                path_set(&mut sanitized, &path, output);
            }
        }
    }
    let map = theme_json.as_object_mut().unwrap();
    map.shift_remove("styles");
    match sanitized.get("settings") {
        Some(settings) if !json_empty(settings) => {
            map.insert("settings".into(), settings.clone());
        }
        _ => {
            map.shift_remove("settings");
        }
    }
    Ok(theme_json)
}

/// settings.php::_wp_add_block_level_preset_styles past its early returns.
pub fn preset_styles<C: ThemeContext + 'static>(
    ctx: &mut C,
    block: &Value,
    class_name: &str,
) -> Result<(), ThemeError> {
    let settings = match block {
        Value::Array(fields) => match fields.get(&Key::from_bytes(b"attrs".to_vec())) {
            Some(Value::Array(attrs)) => attrs
                .get(&Key::from_bytes(b"settings".to_vec()))
                .cloned()
                .unwrap_or(Value::Null),
            _ => Value::Null,
        },
        _ => Value::Null,
    };
    let settings = crate::classic::supports::to_json(&settings)?;
    let class_name = format!(".{class_name}");
    // The function also builds `root_selector` options (every block with a
    // custom root selector, then `.class,.class *`), but get_stylesheet
    // applies root_selector only to a `body` setting node, and the settings
    // root is `:root`: the scoped `.class :root` is what prints.
    let shape = remove_insecure_properties(ctx, json!({"version": 3, "settings": settings}))?;
    let theme_json = normalize(shape, "theme", constants(), &[])?;
    let mut styles = variables_with(&theme_json, Some(&class_name))?;
    styles.push_str(&presets_with(&theme_json, Some(&class_name))?);
    if !styles.is_empty() {
        enqueue_block_support_styles(ctx, styles)?;
    }
    Ok(())
}

/// script-loader.php::wp_enqueue_block_support_styles( $style ): a
/// priority-10 closure on wp_head (block themes) or wp_footer printing the
/// style through WP_HTML_Tag_Processor::set_modifiable_text.
fn enqueue_block_support_styles<C: ThemeContext + 'static>(
    ctx: &mut C,
    style: String,
) -> Result<(), ThemeError> {
    if style.to_ascii_lowercase().contains("</style") {
        return unsupported("block support styles containing </style");
    }
    let state = ctx.theme_state().features.get_mut::<BlockSupportStyles>();
    let first = state.styles.is_empty();
    state.styles.push(style);
    if first && crate::classic::loaded(ctx).is_some() {
        crate::classic::add_action(
            ctx,
            "wp_footer",
            "wp_enqueue_block_support_styles",
            10,
            print_classic,
        );
    }
    Ok(())
}

fn print_classic<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    let html = printed(ctx);
    crate::classic::echo(ctx, html);
    Ok(())
}

/// The `<style>` elements the queued closures print, in order.
pub fn printed<C: ThemeContext>(ctx: &mut C) -> Vec<u8> {
    let styles = ctx
        .theme_state()
        .features
        .get::<BlockSupportStyles>()
        .map(|s| s.styles.clone())
        .unwrap_or_default();
    styles
        .iter()
        .flat_map(|style| format!("<style>{style}</style>\n").into_bytes())
        .collect()
}
