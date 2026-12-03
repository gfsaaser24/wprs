//! `wp-admin/includes/class-wp-internal-pointers.php` — `WP_Internal_Pointers`.
//!
//! Ported from pinned WordPress 7.1.4.

use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn json_escape_hex_tag(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '<' => out.push_str("\\u003C"),
            '>' => out.push_str("\\u003E"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn value_to_json_hex_tag(v: &Value) -> String {
    match v {
        Value::Null => "null".to_owned(),
        Value::Bool(b) => if *b { "true" } else { "false" }.to_owned(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => format!("{f}"),
        Value::String(b) => json_escape_hex_tag(&String::from_utf8_lossy(b)),
        Value::Array(arr) => {
            let is_list = arr
                .iter()
                .enumerate()
                .all(|(idx, (k, _))| matches!(k, Key::Int(i) if *i == idx as i64));
            if is_list {
                let items: Vec<String> = arr
                    .iter()
                    .map(|(_, val)| value_to_json_hex_tag(val))
                    .collect();
                format!("[{}]", items.join(","))
            } else {
                let items: Vec<String> = arr
                    .iter()
                    .map(|(k, val)| {
                        let ks = match k {
                            Key::Int(i) => i.to_string(),
                            Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                        };
                        format!(
                            "{}:{}",
                            json_escape_hex_tag(&ks),
                            value_to_json_hex_tag(val)
                        )
                    })
                    .collect();
                format!("{{{}}}", items.join(","))
            }
        }
        Value::Object { properties, .. } => {
            value_to_json_hex_tag(&Value::Array(properties.clone()))
        }
    }
}

/// `WP_Internal_Pointers` static API.
pub struct WpInternalPointers;

impl WpInternalPointers {
    /// `WP_Internal_Pointers::enqueue_scripts()`.
    /// `$registered_pointers` is empty in WordPress 7.1.4, so this always returns immediately.
    pub fn enqueue_scripts(_hook_suffix: &str) {}

    /// `WP_Internal_Pointers::print_js()`.
    pub fn print_js(pointer_id: &str, selector: &str, args: &PhpArray) -> String {
        if pointer_id.is_empty() || selector.is_empty() || args.is_empty() {
            return String::new();
        }
        let content_empty = args.get(&key("content")).is_none_or(|v| !v.to_bool());
        if content_empty {
            return String::new();
        }
        let encoded = value_to_json_hex_tag(&Value::Array(args.clone()));
        format!(
            "\t\t<script>\n\t\t(function($){{\n\t\t\tvar options = {encoded}, setup;\n\n\t\t\tif ( ! options )\n\t\t\t\treturn;\n\n\t\t\toptions = $.extend( options, {{\n\t\t\t\tclose: function() {{\n\t\t\t\t\t$.post( ajaxurl, {{\n\t\t\t\t\t\tpointer: '{pointer_id}',\n\t\t\t\t\t\taction: 'dismiss-wp-pointer'\n\t\t\t\t\t}});\n\t\t\t\t}}\n\t\t\t}});\n\n\t\t\tsetup = function() {{\n\t\t\t\t$('{selector}').first().pointer( options ).pointer('open');\n\t\t\t}};\n\n\t\t\tif ( options.position && options.position.defer_loading )\n\t\t\t\t$(window).bind( 'load.wp-pointers', setup );\n\t\t\telse\n\t\t\t\t$( function() {{\n\t\t\t\t\tsetup();\n\t\t\t\t}} );\n\n\t\t}})( jQuery );\n\t\t</script>\n\t\t"
        )
    }

    pub fn pointer_wp330_toolbar() {}
    pub fn pointer_wp330_media_uploader() {}
    pub fn pointer_wp330_saving_widgets() {}
    pub fn pointer_wp340_customize_current_theme_link() {}
    pub fn pointer_wp340_choose_image_from_library() {}
    pub fn pointer_wp350_media() {}
    pub fn pointer_wp360_revisions() {}
    pub fn pointer_wp360_locks() {}
    pub fn pointer_wp390_widgets() {}
    pub fn pointer_wp410_dfw() {}
    pub fn pointer_wp496_privacy() {}
}
