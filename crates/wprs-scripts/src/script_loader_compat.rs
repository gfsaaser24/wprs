//! Port of the 8 remaining functions in `wp-includes/script-loader.php`:
//! `wp_default_packages_inline_scripts`, `wp_localize_community_events`,
//! `wp_enqueue_registered_block_scripts_and_styles`, `enqueue_block_styles_assets`,
//! `enqueue_editor_block_styles_assets`, `wp_enqueue_block_style`,
//! `wp_enqueue_command_palette_assets`, `wp_load_classic_theme_block_styles_on_demand`.

use serde_json::{Map, Value as Json, json};

/// `script-loader.php::wp_default_packages_inline_scripts( $scripts )`
pub fn build_default_packages_inline_scripts(
    rest_url: &str,
    nonce: &str,
    admin_ajax_rest_nonce_url: &str,
    user_id: u64,
) -> (String, String, String) {
    let root_mw =
        format!("wp.apiFetch.use( wp.apiFetch.createRootURLMiddleware( \"{rest_url}\" ) );");
    let nonce_mw = [
        format!("wp.apiFetch.nonceMiddleware = wp.apiFetch.createNonceMiddleware( \"{nonce}\" );"),
        "wp.apiFetch.use( wp.apiFetch.nonceMiddleware );".to_string(),
        "wp.apiFetch.use( wp.apiFetch.mediaUploadMiddleware );".to_string(),
        format!("wp.apiFetch.nonceEndpoint = \"{admin_ajax_rest_nonce_url}\";"),
    ]
    .join("\n");
    let data_js = [
        "( function() {".to_string(),
        format!("\tvar userId = {user_id};"),
        "\tvar storageKey = \"WP_DATA_USER_\" + userId;".to_string(),
        "\twp.data".to_string(),
        "\t\t.use( wp.data.plugins.persistence, { storageKey: storageKey } );".to_string(),
        "} )();".to_string(),
    ]
    .join("\n");
    (root_mw, nonce_mw, data_js)
}

/// `script-loader.php::wp_localize_community_events()`
pub fn build_localize_community_events(
    dashboard_enqueued: bool,
    nonce: &str,
    time_format: &str,
) -> Option<Json> {
    if !dashboard_enqueued {
        return None;
    }
    Some(json!({
        "nonce": nonce,
        "cache": false,
        "time_format": time_format,
    }))
}

/// Handle tuple `(style_handles, script_handles, editor_style_handles, editor_script_handles)`.
pub type BlockAssetHandles<'a> = (&'a [&'a str], &'a [&'a str], &'a [&'a str], &'a [&'a str]);

/// Registered block style tuple `(block_name, style_handle, inline_css, registered_block_handle)`.
pub type RegisteredBlockStyle<'a> = (&'a str, Option<&'a str>, Option<&'a str>, Option<&'a str>);

/// Admin menu item tuple `(raw_label, slug, submenus)` for command palette commands.
pub type CommandMenuItem<'a> = (&'a str, &'a str, &'a [(&'a str, &'a str)]);

/// `script-loader.php::wp_enqueue_registered_block_scripts_and_styles()`
pub fn plan_registered_block_scripts_and_styles(
    on_demand: bool,
    is_block_theme: bool,
    has_hoist_action: bool,
    load_editor: bool,
    blocks: &[BlockAssetHandles<'_>],
) -> (Vec<String>, Vec<String>) {
    let mut styles = Vec::new();
    let mut scripts = Vec::new();
    if on_demand {
        if !is_block_theme && has_hoist_action {
            styles.push("wp-block-styles-placeholder".to_string());
        }
        return (styles, scripts);
    }
    for (s_h, sc_h, ed_s_h, ed_sc_h) in blocks {
        for h in *s_h {
            styles.push((*h).to_string());
        }
        for h in *sc_h {
            scripts.push((*h).to_string());
        }
        if load_editor {
            for h in *ed_s_h {
                styles.push((*h).to_string());
            }
            for h in *ed_sc_h {
                scripts.push((*h).to_string());
            }
        }
    }
    (styles, scripts)
}

/// `script-loader.php::enqueue_block_styles_assets()`
pub fn plan_block_styles_assets(
    on_demand: bool,
    registered_styles: &[RegisteredBlockStyle<'_>],
) -> (Vec<String>, Vec<(String, String)>) {
    let mut enqueued_handles = Vec::new();
    let mut inline_styles = Vec::new();
    for &(_block_name, style_handle, inline_css, registered_block_handle) in registered_styles {
        if let Some(sh) = style_handle
            && !on_demand
        {
            enqueued_handles.push(sh.to_string());
        }
        if let Some(css) = inline_css {
            let target = if on_demand {
                registered_block_handle.unwrap_or("wp-block-library")
            } else {
                "wp-block-library"
            };
            inline_styles.push((target.to_string(), css.to_string()));
        }
    }
    (enqueued_handles, inline_styles)
}

/// `script-loader.php::enqueue_editor_block_styles_assets()`
pub fn build_editor_block_styles_script(
    registered_styles: &[(&str, &str, &str, Option<bool>)],
) -> String {
    let mut lines = vec!["( function() {".to_string()];
    for &(block_name, name, label, is_default) in registered_styles {
        let mut obj = Map::new();
        obj.insert("name".into(), Json::String(name.to_string()));
        obj.insert("label".into(), Json::String(label.to_string()));
        if let Some(def) = is_default {
            obj.insert("isDefault".into(), Json::Bool(def));
        }
        let encoded = Json::Object(obj)
            .to_string()
            .replace('<', "\\u003C")
            .replace('>', "\\u003E");
        lines.push(format!(
            "\twp.blocks.registerBlockStyle( '{block_name}', {encoded} );"
        ));
    }
    lines.push("} )();".to_string());
    lines.join("\n")
}

/// `script-loader.php::wp_enqueue_block_style( $block_name, $args )`
pub fn wp_enqueue_block_style_hooks(
    did_wp_enqueue_scripts: bool,
    on_demand: bool,
) -> Vec<&'static str> {
    if on_demand {
        return vec!["render_block"];
    }
    let hook = if did_wp_enqueue_scripts {
        "wp_footer"
    } else {
        "wp_enqueue_scripts"
    };
    vec![hook, "enqueue_block_assets"]
}

fn extract_root_text(label: &str) -> String {
    if label.is_empty() {
        return String::new();
    }
    let bytes = label.as_bytes();
    let mut out = String::new();
    let mut depth = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<'
            && let Some(rel_end) = label[i..].find('>')
        {
            let tag_inner = label[i + 1..i + rel_end].trim();
            if tag_inner.starts_with('/') {
                depth = depth.saturating_sub(1);
            } else if !tag_inner.ends_with('/') {
                let tag_name = tag_inner
                    .split(|c: char| c.is_ascii_whitespace() || c == '/')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let is_void = matches!(
                    tag_name.as_str(),
                    "area"
                        | "base"
                        | "br"
                        | "col"
                        | "embed"
                        | "hr"
                        | "img"
                        | "input"
                        | "link"
                        | "meta"
                        | "param"
                        | "source"
                        | "track"
                        | "wbr"
                );
                if !is_void && !tag_name.is_empty() {
                    depth += 1;
                }
            }
            i += rel_end + 1;
            continue;
        }
        if depth == 0 {
            let ch = label[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        } else {
            let ch = label[i..].chars().next().unwrap();
            i += ch.len_utf8();
        }
    }
    out.trim().to_string()
}

/// `script-loader.php::wp_enqueue_command_palette_assets()`
pub fn build_command_palette_inline_script(
    is_network_admin: bool,
    menu_items: Option<&[CommandMenuItem<'_>]>,
) -> String {
    let mut settings = Map::new();
    settings.insert("is_network_admin".into(), Json::Bool(is_network_admin));
    if let Some(items) = menu_items {
        let mut cmds = Vec::new();
        for &(raw_label, slug, submenus) in items {
            let label = extract_root_text(raw_label);
            if slug.ends_with(".php") || slug.contains(".php?") {
                cmds.push(json!({
                    "label": label,
                    "url": slug,
                    "name": slug,
                }));
            }
            for &(sub_raw, sub_slug) in submenus {
                let sub_label = extract_root_text(sub_raw);
                if sub_slug.ends_with(".php") || sub_slug.contains(".php?") {
                    cmds.push(json!({
                        "label": format!("{label} > {sub_label}"),
                        "url": sub_slug,
                        "name": format!("{slug}-{sub_slug}"),
                    }));
                }
            }
        }
        settings.insert("menu_commands".into(), Json::Array(cmds));
    }
    let encoded = Json::Object(settings)
        .to_string()
        .replace('<', "\\u003C")
        .replace('>', "\\u003E");
    format!("wp.coreCommands.initializeCommandPalette( {encoded} );")
}

/// `script-loader.php::wp_load_classic_theme_block_styles_on_demand()`
pub fn should_hoist_classic_theme_block_styles(
    is_block_theme: bool,
    should_output_buffer: bool,
    load_separate: bool,
    load_on_demand: bool,
) -> bool {
    !is_block_theme && should_output_buffer && load_separate && load_on_demand
}
