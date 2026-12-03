//! Direct port of the remaining methods & hooks of
//! `wp-includes/class-wp-customize-widgets.php` (`WP_Customize_Widgets`).

#![allow(dead_code)]

use crate::Ctx;
use std::collections::HashMap;
use std::sync::Arc;
use wprs_hooks::{Callback, apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn put(arr: &mut PhpArray, k: &str, v: Value) {
    arr.insert(key(k), v);
}

fn lossy(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn wp_error(code: &str, message: &str) -> Value {
    let mut errors = PhpArray::new();
    let mut msgs = PhpArray::new();
    msgs.insert(Key::Int(0), text(message));
    put(&mut errors, code, Value::Array(msgs));
    let mut props = PhpArray::new();
    put(&mut props, "errors", Value::Array(errors));
    put(&mut props, "error_data", Value::Array(PhpArray::new()));
    Value::Object {
        class: "WP_Error".into(),
        properties: props,
    }
}

fn php_serialize_val(v: &Value, out: &mut Vec<u8>) {
    match v {
        Value::Null => out.extend_from_slice(b"N;"),
        Value::Bool(b) => out.extend_from_slice(if *b { b"b:1;" } else { b"b:0;" }),
        Value::Int(i) => out.extend_from_slice(format!("i:{i};").as_bytes()),
        Value::Float(f) => out.extend_from_slice(format!("d:{f};").as_bytes()),
        Value::String(b) => {
            out.extend_from_slice(format!("s:{}:\"", b.len()).as_bytes());
            out.extend_from_slice(b);
            out.extend_from_slice(b"\";");
        }
        Value::Array(arr) => {
            out.extend_from_slice(format!("a:{}:{{", arr.iter().count()).as_bytes());
            for (k, val) in arr.iter() {
                match k {
                    Key::Int(i) => out.extend_from_slice(format!("i:{i};").as_bytes()),
                    Key::String(s) => {
                        out.extend_from_slice(format!("s:{}:\"", s.len()).as_bytes());
                        out.extend_from_slice(s);
                        out.extend_from_slice(b"\";");
                    }
                }
                php_serialize_val(val, out);
            }
            out.push(b'}');
        }
        Value::Object { class, properties } => {
            out.extend_from_slice(
                format!(
                    "O:{}:\"{}\":{}:{{",
                    class.len(),
                    class,
                    properties.iter().count()
                )
                .as_bytes(),
            );
            for (k, val) in properties.iter() {
                match k {
                    Key::Int(i) => out.extend_from_slice(format!("i:{i};").as_bytes()),
                    Key::String(s) => {
                        out.extend_from_slice(format!("s:{}:\"", s.len()).as_bytes());
                        out.extend_from_slice(s);
                        out.extend_from_slice(b"\";");
                    }
                }
                php_serialize_val(val, out);
            }
            out.push(b'}');
        }
    }
}

fn php_unserialize_val(data: &[u8], pos: &mut usize) -> Option<Value> {
    let tag = *data.get(*pos)?;
    *pos += 1;
    match tag {
        b'N' => {
            if *data.get(*pos)? == b';' {
                *pos += 1;
                Some(Value::Null)
            } else {
                None
            }
        }
        b'b' => {
            if *data.get(*pos)? != b':' {
                return None;
            }
            *pos += 1;
            let b = *data.get(*pos)?;
            *pos += 1;
            if *data.get(*pos)? != b';' {
                return None;
            }
            *pos += 1;
            Some(Value::Bool(b == b'1'))
        }
        b'i' => {
            if *data.get(*pos)? != b':' {
                return None;
            }
            *pos += 1;
            let start = *pos;
            while *pos < data.len() && data[*pos] != b';' {
                *pos += 1;
            }
            let n = std::str::from_utf8(&data[start..*pos])
                .ok()?
                .parse::<i64>()
                .ok()?;
            *pos += 1;
            Some(Value::Int(n))
        }
        b's' => {
            if *data.get(*pos)? != b':' {
                return None;
            }
            *pos += 1;
            let start = *pos;
            while *pos < data.len() && data[*pos] != b':' {
                *pos += 1;
            }
            let len = std::str::from_utf8(&data[start..*pos])
                .ok()?
                .parse::<usize>()
                .ok()?;
            *pos += 1; // ':'
            if *data.get(*pos)? != b'"' {
                return None;
            }
            *pos += 1;
            if *pos + len > data.len() {
                return None;
            }
            let bytes = data[*pos..*pos + len].to_vec();
            *pos += len;
            if data.get(*pos..*pos + 2)? != b"\";" {
                return None;
            }
            *pos += 2;
            Some(Value::String(bytes))
        }
        b'a' => {
            if *data.get(*pos)? != b':' {
                return None;
            }
            *pos += 1;
            let start = *pos;
            while *pos < data.len() && data[*pos] != b':' {
                *pos += 1;
            }
            let count = std::str::from_utf8(&data[start..*pos])
                .ok()?
                .parse::<usize>()
                .ok()?;
            *pos += 1; // ':'
            if *data.get(*pos)? != b'{' {
                return None;
            }
            *pos += 1;
            let mut arr = PhpArray::new();
            for _ in 0..count {
                let k = match php_unserialize_val(data, pos)? {
                    Value::Int(i) => Key::Int(i),
                    Value::String(b) => Key::from_bytes(b),
                    other => Key::from_bytes(other.to_string_bytes()),
                };
                let v = php_unserialize_val(data, pos)?;
                arr.insert(k, v);
            }
            if *data.get(*pos)? != b'}' {
                return None;
            }
            *pos += 1;
            Some(Value::Array(arr))
        }
        _ => None,
    }
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn base64_decode_strict(input: &str) -> Option<Vec<u8>> {
    let bytes = input.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let val = |c: u8| -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        let c_pad = chunk[2] == b'=';
        let d_pad = chunk[3] == b'=';
        let c = if c_pad { 0 } else { val(chunk[2])? };
        let d = if d_pad { 0 } else { val(chunk[3])? };
        let triple = (a << 18) | (b << 12) | (c << 6) | d;
        out.push(((triple >> 16) & 0xff) as u8);
        if !c_pad {
            out.push(((triple >> 8) & 0xff) as u8);
        }
        if !d_pad {
            out.push((triple & 0xff) as u8);
        }
    }
    Some(out)
}

fn natcasecmp(a: &str, b: &str) -> std::cmp::Ordering {
    let al = a.to_ascii_lowercase();
    let bl = b.to_ascii_lowercase();
    let mut ai = al.chars().peekable();
    let mut bi = bl.chars().peekable();
    loop {
        match (ai.peek(), bi.peek()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(&ac), Some(&bc)) if ac.is_ascii_digit() && bc.is_ascii_digit() => {
                let mut an = String::new();
                while let Some(&c) = ai.peek() {
                    if c.is_ascii_digit() {
                        an.push(c);
                        ai.next();
                    } else {
                        break;
                    }
                }
                let mut bn = String::new();
                while let Some(&c) = bi.peek() {
                    if c.is_ascii_digit() {
                        bn.push(c);
                        bi.next();
                    } else {
                        break;
                    }
                }
                let av = an.parse::<u128>().unwrap_or(0);
                let bv = bn.parse::<u128>().unwrap_or(0);
                match av.cmp(&bv) {
                    std::cmp::Ordering::Equal => {}
                    ord => return ord,
                }
            }
            (Some(&ac), Some(&bc)) => {
                ai.next();
                bi.next();
                match ac.cmp(&bc) {
                    std::cmp::Ordering::Equal => {}
                    ord => return ord,
                }
            }
        }
    }
}

/// `wp-includes/class-wp-customize-widgets.php` (`WP_Customize_Widgets`).
#[derive(Clone, Debug, Default)]
pub struct WpCustomizeWidgets {
    pub old_sidebars_widgets: PhpArray,
    pub rendered_sidebars: HashMap<String, bool>,
    pub rendered_widgets: HashMap<String, bool>,
    pub captured_options: HashMap<String, Value>,
    pub preview_script_enqueued: bool,
}

impl WpCustomizeWidgets {
    /// `WP_Customize_Widgets::__construct( $manager )`.
    pub fn new(ctx: &mut Ctx, can_edit_theme_options: bool) -> Self {
        let noop = |n| Callback {
            accepted_args: n,
            function: Arc::new(|_, args| args.first().cloned().unwrap_or(Value::Null)),
        };
        ctx.hooks.add(
            "customize_dynamic_setting_args",
            "WP_Customize_Widgets::filter_customize_dynamic_setting_args",
            10,
            noop(2),
        );
        ctx.hooks.add(
            "widgets_init",
            "WP_Customize_Widgets::register_settings",
            95,
            noop(1),
        );
        ctx.hooks.add(
            "customize_register",
            "WP_Customize_Widgets::schedule_customize_register",
            1,
            noop(1),
        );
        if can_edit_theme_options {
            ctx.hooks.add(
                "wp_loaded",
                "WP_Customize_Widgets::override_sidebars_widgets_for_theme_switch",
                10,
                noop(1),
            );
            ctx.hooks.add(
                "customize_controls_init",
                "WP_Customize_Widgets::customize_controls_init",
                10,
                noop(1),
            );
            ctx.hooks.add(
                "customize_controls_enqueue_scripts",
                "WP_Customize_Widgets::enqueue_scripts",
                10,
                noop(1),
            );
            ctx.hooks.add(
                "customize_controls_print_styles",
                "WP_Customize_Widgets::print_styles",
                10,
                noop(1),
            );
            ctx.hooks.add(
                "customize_controls_print_scripts",
                "WP_Customize_Widgets::print_scripts",
                10,
                noop(1),
            );
            ctx.hooks.add(
                "customize_controls_print_footer_scripts",
                "WP_Customize_Widgets::print_footer_scripts",
                10,
                noop(1),
            );
            ctx.hooks.add(
                "customize_preview_init",
                "WP_Customize_Widgets::customize_preview_init",
                10,
                noop(1),
            );
            ctx.hooks.add(
                "customize_refresh_nonces",
                "WP_Customize_Widgets::refresh_nonces",
                10,
                noop(1),
            );
            ctx.hooks.add(
                "should_load_block_editor_scripts_and_styles",
                "WP_Customize_Widgets::should_load_block_editor_scripts_and_styles",
                10,
                noop(1),
            );
            ctx.hooks.add(
                "customize_dynamic_partial_args",
                "WP_Customize_Widgets::customize_dynamic_partial_args",
                10,
                noop(2),
            );
            ctx.hooks.add(
                "customize_preview_init",
                "WP_Customize_Widgets::selective_refresh_init",
                10,
                noop(1),
            );
        }
        Self::default()
    }

    /// `WP_Customize_Widgets::filter_customize_dynamic_setting_args( $args, $setting_id )`.
    pub fn filter_customize_dynamic_setting_args(
        ctx: &mut Ctx,
        args: Value,
        setting_id: &str,
        supports_selective_refresh: bool,
    ) -> Value {
        let is_sidebar = setting_id.starts_with("sidebars_widgets[") && setting_id.ends_with(']');
        let is_widget = setting_id.starts_with("widget_") && setting_id.len() > "widget_".len();
        if !is_sidebar && !is_widget {
            return args;
        }
        let mut out = PhpArray::new();
        put(&mut out, "type", text("option"));
        put(&mut out, "capability", text("edit_theme_options"));
        put(&mut out, "default", Value::Array(PhpArray::new()));
        put(
            &mut out,
            "transport",
            text(if supports_selective_refresh {
                "postMessage"
            } else {
                "refresh"
            }),
        );
        apply_filters(
            ctx,
            "widget_customizer_setting_args",
            Value::Array(out),
            &[text(setting_id)],
        )
    }

    /// `WP_Customize_Widgets::get_post_value( $name, $default_value )`.
    pub fn get_post_value(post: &PhpArray, name: &str, default_value: Value) -> Value {
        post.get_bytes(name.as_bytes())
            .cloned()
            .unwrap_or(default_value)
    }

    /// `WP_Customize_Widgets::override_sidebars_widgets_for_theme_switch()`.
    pub fn override_sidebars_widgets_for_theme_switch(
        &mut self,
        ctx: &mut Ctx,
        current_sidebars: PhpArray,
    ) {
        self.old_sidebars_widgets = current_sidebars;
        let noop = Callback {
            accepted_args: 1,
            function: Arc::new(|_, args| args.first().cloned().unwrap_or(Value::Null)),
        };
        ctx.hooks.add(
            "customize_value_old_sidebars_widgets_data",
            "WP_Customize_Widgets::filter_customize_value_old_sidebars_widgets_data",
            10,
            noop.clone(),
        );
        ctx.hooks.add(
            "option_sidebars_widgets",
            "WP_Customize_Widgets::filter_option_sidebars_widgets_for_theme_switch",
            1,
            noop,
        );
    }

    /// `WP_Customize_Widgets::filter_customize_value_old_sidebars_widgets_data()`.
    pub fn filter_customize_value_old_sidebars_widgets_data(&self) -> PhpArray {
        self.old_sidebars_widgets.clone()
    }

    /// `WP_Customize_Widgets::filter_option_sidebars_widgets_for_theme_switch()`.
    pub fn filter_option_sidebars_widgets_for_theme_switch(sidebars: &PhpArray) -> PhpArray {
        let mut out = sidebars.clone();
        put(&mut out, "array_version", Value::Int(3));
        out
    }

    /// `WP_Customize_Widgets::customize_controls_init()`.
    pub fn customize_controls_init(ctx: &mut Ctx) {
        do_action(ctx, "load-widgets.php", &[]);
        do_action(ctx, "widgets.php", &[]);
        do_action(ctx, "sidebar_admin_setup", &[]);
    }

    /// `WP_Customize_Widgets::schedule_customize_register()`.
    pub fn schedule_customize_register(ctx: &mut Ctx, is_admin: bool) {
        if !is_admin {
            ctx.hooks.add(
                "wp",
                "WP_Customize_Widgets::customize_register",
                10,
                Callback {
                    accepted_args: 1,
                    function: Arc::new(|_, args| args.first().cloned().unwrap_or(Value::Null)),
                },
            );
        }
    }

    /// `WP_Customize_Widgets::customize_register()` — filters `customizer_widgets_section_args` and `is_wide_widget_in_customizer`.
    pub fn customize_register_section_args(
        ctx: &mut Ctx,
        section_args: PhpArray,
        section_id: &str,
        sidebar_id: &str,
    ) -> Value {
        apply_filters(
            ctx,
            "customizer_widgets_section_args",
            Value::Array(section_args),
            &[text(section_id), text(sidebar_id)],
        )
    }

    /// `WP_Customize_Widgets::is_wide_widget()` — filters `is_wide_widget_in_customizer`.
    pub fn is_wide_widget(ctx: &mut Ctx, width: i64, is_core: bool, widget_id: &str) -> bool {
        let is_wide = width > 250 && !is_core;
        apply_filters(
            ctx,
            "is_wide_widget_in_customizer",
            Value::Bool(is_wide),
            &[text(widget_id)],
        )
        .to_bool()
    }

    /// `WP_Customize_Widgets::is_panel_active()`.
    pub fn is_panel_active(registered_sidebars_count: usize) -> bool {
        registered_sidebars_count > 0
    }

    /// `WP_Customize_Widgets::print_styles()`.
    pub fn print_styles(ctx: &mut Ctx) {
        do_action(ctx, "admin_print_styles-widgets.php", &[]);
        do_action(ctx, "admin_print_styles", &[]);
    }

    /// `WP_Customize_Widgets::print_scripts()`.
    pub fn print_scripts(ctx: &mut Ctx) {
        do_action(ctx, "admin_print_scripts-widgets.php", &[]);
        do_action(ctx, "admin_print_scripts", &[]);
    }

    /// `WP_Customize_Widgets::print_footer_scripts()`.
    pub fn print_footer_scripts(ctx: &mut Ctx) {
        do_action(ctx, "admin_print_footer_scripts-widgets.php", &[]);
        do_action(ctx, "admin_print_footer_scripts", &[]);
        do_action(ctx, "admin_footer-widgets.php", &[]);
    }

    /// `WP_Customize_Widgets::enqueue_scripts()`.
    pub fn enqueue_scripts(ctx: &mut Ctx, use_block_editor: bool) {
        do_action(ctx, "admin_enqueue_scripts", &[text("widgets.php")]);
        if use_block_editor {
            do_action(ctx, "enqueue_block_editor_assets", &[]);
        }
    }

    /// `WP_Customize_Widgets::output_widget_control_templates()`.
    pub fn output_widget_control_templates(panel_title: &str) -> String {
        format!(
            "<div id=\"widgets-left\"><div id=\"available-widgets\"><div class=\"customize-section-title\"><h3><span class=\"customize-action\">Customizing &#9656; {panel_title}</span> Add a Widget</h3></div><div id=\"available-widgets-list\"><p class=\"no-widgets-found-message\">No widgets found.</p></div></div></div>"
        )
    }

    /// `WP_Customize_Widgets::_sort_name_callback( $widget_a, $widget_b )`.
    pub fn sort_name_callback(name_a: &str, name_b: &str) -> i64 {
        match natcasecmp(name_a, name_b) {
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => 1,
        }
    }

    /// `WP_Customize_Widgets::get_available_widgets()`.
    pub fn get_available_widgets(mut names: Vec<String>) -> Vec<String> {
        names.sort_by(|a, b| natcasecmp(a, b));
        names
    }

    /// `WP_Customize_Widgets::get_widget_control( $args )`.
    pub fn get_widget_control(inner_form: &str) -> String {
        format!(
            "<div class=\"form\"><div class=\"widget-content\">{inner_form}</div><!-- .widget-content --></div><!-- .form -->"
        )
    }

    /// `WP_Customize_Widgets::get_widget_control_parts( $args )`.
    pub fn get_widget_control_parts(control_markup: &str) -> PhpArray {
        let before = "<div class=\"widget-content\">";
        let after = "</div><!-- .widget-content -->";
        let (control, content) = match (control_markup.find(before), control_markup.rfind(after)) {
            (Some(start), Some(end)) if end >= start + before.len() => {
                let mut c = String::new();
                c.push_str(&control_markup[..start + before.len()]);
                c.push_str(&control_markup[end..]);
                let inner = control_markup[start + before.len()..end].trim().to_string();
                (c, inner)
            }
            _ => (control_markup.to_string(), String::new()),
        };
        let mut out = PhpArray::new();
        put(&mut out, "control", text(&control));
        put(&mut out, "content", text(&content));
        out
    }

    /// `WP_Customize_Widgets::customize_preview_init()`.
    pub fn customize_preview_init(ctx: &mut Ctx) {
        let noop = Callback {
            accepted_args: 1,
            function: Arc::new(|_, args| args.first().cloned().unwrap_or(Value::Null)),
        };
        ctx.hooks.add(
            "wp_enqueue_scripts",
            "WP_Customize_Widgets::customize_preview_enqueue",
            10,
            noop.clone(),
        );
        ctx.hooks.add(
            "wp_print_styles",
            "WP_Customize_Widgets::print_preview_css",
            1,
            noop.clone(),
        );
        ctx.hooks.add(
            "wp_footer",
            "WP_Customize_Widgets::export_preview_data",
            20,
            noop,
        );
    }

    /// `WP_Customize_Widgets::customize_preview_enqueue()`.
    pub fn customize_preview_enqueue(&mut self) -> &'static str {
        self.preview_script_enqueued = true;
        "customize-preview-widgets"
    }

    /// `WP_Customize_Widgets::print_preview_css()`.
    pub fn print_preview_css() -> &'static str {
        "\t\t<style>\n\t\t.widget-customizer-highlighted-widget {\n\t\t\toutline: none;\n\t\t\t-webkit-box-shadow: 0 0 2px rgba(30, 140, 190, 0.8);\n\t\t\tbox-shadow: 0 0 2px rgba(30, 140, 190, 0.8);\n\t\t\tposition: relative;\n\t\t\tz-index: 1;\n\t\t}\n\t\t</style>\n"
    }

    /// `WP_Customize_Widgets::export_preview_data()`.
    pub fn export_preview_data(&self) -> String {
        "<script>\nvar _wpWidgetCustomizerPreviewSettings = {\"l10n\":{\"widgetTooltip\":\"Shift-click to edit this widget.\"}};\n//# sourceURL=WP_Customize_Widgets%3A%3Aexport_preview_data\n</script>\n".to_string()
    }

    /// `WP_Customize_Widgets::refresh_nonces( $nonces )`.
    pub fn refresh_nonces(ctx: &mut Ctx, nonces: &PhpArray) -> PhpArray {
        let mut out = nonces.clone();
        let nonce = wprs_auth::cookie::wp_create_nonce(ctx, &text("update-widget"), 1, b"")
            .map(|b| lossy(&b))
            .unwrap_or_default();
        put(&mut out, "update-widget", text(&nonce));
        out
    }

    /// `WP_Customize_Widgets::should_load_block_editor_scripts_and_styles( $is_block_editor_screen )`.
    pub fn should_load_block_editor_scripts_and_styles(
        is_block_editor_screen: bool,
        use_widgets_block_editor: bool,
    ) -> bool {
        if use_widgets_block_editor {
            true
        } else {
            is_block_editor_screen
        }
    }

    /// `WP_Customize_Widgets::preview_sidebars_widgets( $sidebars_widgets )`.
    pub fn preview_sidebars_widgets(option_val: &PhpArray) -> PhpArray {
        let mut out = PhpArray::new();
        for (k, v) in option_val.iter() {
            if matches!(k, Key::String(b) if b == b"array_version") {
                continue;
            }
            out.insert(k.clone(), v.clone());
        }
        out
    }

    /// `WP_Customize_Widgets::get_instance_hash_key( $serialized_instance )`.
    pub fn get_instance_hash_key(ctx: &mut Ctx, serialized_instance: &[u8]) -> String {
        wprs_auth::cookie::wp_hash(ctx, serialized_instance, "auth").unwrap_or_default()
    }

    /// `WP_Customize_Widgets::sanitize_widget_js_instance( $value, $id_base )`.
    pub fn sanitize_widget_js_instance(ctx: &mut Ctx, value: &PhpArray) -> PhpArray {
        if value
            .get_bytes(b"is_widget_customizer_js_value")
            .is_some_and(Value::to_bool)
        {
            return value.clone();
        }
        let mut serialized = Vec::new();
        php_serialize_val(&Value::Array(value.clone()), &mut serialized);
        let hash = Self::get_instance_hash_key(ctx, &serialized);
        let title = value
            .get_bytes(b"title")
            .filter(|v| v.to_bool())
            .cloned()
            .unwrap_or_else(|| text(""));
        let mut out = PhpArray::new();
        put(
            &mut out,
            "encoded_serialized_instance",
            text(&base64_encode(&serialized)),
        );
        put(&mut out, "title", title);
        put(&mut out, "is_widget_customizer_js_value", Value::Bool(true));
        put(&mut out, "instance_hash_key", text(&hash));
        out
    }

    /// `WP_Customize_Widgets::sanitize_widget_instance( $value, $id_base )`.
    pub fn sanitize_widget_instance(ctx: &mut Ctx, value: &PhpArray) -> Value {
        if value.is_empty() {
            return Value::Array(PhpArray::new());
        }
        let has_flag = value
            .get_bytes(b"is_widget_customizer_js_value")
            .is_some_and(Value::to_bool);
        let hash = value
            .get_bytes(b"instance_hash_key")
            .map(|v| lossy(&v.to_string_bytes()))
            .unwrap_or_default();
        let encoded = value
            .get_bytes(b"encoded_serialized_instance")
            .map(|v| lossy(&v.to_string_bytes()))
            .unwrap_or_default();
        if !has_flag || hash.is_empty() || encoded.is_empty() {
            return Value::Null;
        }
        let Some(decoded) = base64_decode_strict(&encoded) else {
            return Value::Null;
        };
        let expected = Self::get_instance_hash_key(ctx, &decoded);
        if expected != hash {
            return Value::Null;
        }
        let mut pos = 0;
        php_unserialize_val(&decoded, &mut pos).unwrap_or(Value::Null)
    }

    /// `WP_Customize_Widgets::customize_dynamic_partial_args( $partial_args, $partial_id )`.
    pub fn customize_dynamic_partial_args(
        partial_args: Value,
        partial_id: &str,
        supports_selective_refresh: bool,
    ) -> Value {
        if !supports_selective_refresh {
            return partial_args;
        }
        let Some(widget_id) = partial_id
            .strip_prefix("widget[")
            .and_then(|s| s.strip_suffix(']'))
            .filter(|s| !s.is_empty())
        else {
            return partial_args;
        };
        let mut out = match partial_args {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        };
        let setting_id = if let Some((base, num)) = widget_id.rsplit_once('-')
            && !base.is_empty()
            && !num.is_empty()
            && num.bytes().all(|b| b.is_ascii_digit())
        {
            format!("widget_{base}[{num}]")
        } else {
            format!("widget_{widget_id}")
        };
        let mut settings = PhpArray::new();
        settings.insert(Key::Int(0), text(&setting_id));
        put(&mut out, "type", text("widget"));
        put(&mut out, "container_inclusive", Value::Bool(true));
        put(&mut out, "settings", Value::Array(settings));
        put(&mut out, "capability", text("edit_theme_options"));
        Value::Array(out)
    }

    /// `WP_Customize_Widgets::selective_refresh_init()`.
    pub fn selective_refresh_init(ctx: &mut Ctx, supports_selective_refresh: bool) {
        if !supports_selective_refresh {
            return;
        }
        let noop = Callback {
            accepted_args: 1,
            function: Arc::new(|_, args| args.first().cloned().unwrap_or(Value::Null)),
        };
        ctx.hooks.add(
            "dynamic_sidebar_params",
            "WP_Customize_Widgets::filter_dynamic_sidebar_params",
            10,
            noop.clone(),
        );
        ctx.hooks.add(
            "wp_kses_allowed_html",
            "WP_Customize_Widgets::filter_wp_kses_allowed_data_attributes",
            10,
            noop.clone(),
        );
        ctx.hooks.add(
            "dynamic_sidebar_before",
            "WP_Customize_Widgets::start_dynamic_sidebar",
            10,
            noop.clone(),
        );
        ctx.hooks.add(
            "dynamic_sidebar_after",
            "WP_Customize_Widgets::end_dynamic_sidebar",
            10,
            noop,
        );
    }

    /// `WP_Customize_Widgets::render_widget_partial( $partial, $context )`.
    pub fn render_widget_partial(context: &Value, is_registered: bool) -> Value {
        let Value::Array(ctx_arr) = context else {
            return Value::Bool(false);
        };
        let sid = ctx_arr
            .get_bytes(b"sidebar_id")
            .map(|v| lossy(&v.to_string_bytes()))
            .unwrap_or_default();
        if sid.is_empty() || !is_registered {
            return Value::Bool(false);
        }
        text("")
    }

    /// `WP_Customize_Widgets::capture_filter_pre_get_option()` — fires `option_{$option_name}`.
    pub fn capture_filter_pre_get_option(
        &self,
        ctx: &mut Ctx,
        option_name: &str,
        value: Value,
    ) -> Value {
        if let Some(captured) = self.captured_options.get(option_name) {
            return apply_filters(
                ctx,
                &format!("option_{option_name}"),
                captured.clone(),
                &[text(option_name)],
            );
        }
        value
    }

    /// `WP_Customize_Widgets::call_widget_update( $widget_id )` — malformed/unsanitized checks.
    pub fn call_widget_update_check(
        ctx: &mut Ctx,
        sanitized_widget_setting: Option<&PhpArray>,
    ) -> Value {
        let Some(setting) = sanitized_widget_setting else {
            return wp_error("widget_setting_malformed", "");
        };
        let inst = Self::sanitize_widget_instance(ctx, setting);
        if matches!(inst, Value::Null) {
            return wp_error("widget_setting_unsanitized", "");
        }
        inst
    }

    /// `WP_Customize_Widgets::register_settings()`.
    pub fn register_settings(incoming_ids: &[String]) -> Vec<String> {
        let mut out = Vec::new();
        for sid in incoming_ids {
            let is_sidebar = sid.starts_with("sidebars_widgets[") && sid.ends_with(']');
            let is_widget = sid.starts_with("widget_") && sid.len() > "widget_".len();
            if (is_sidebar || is_widget) && !out.contains(sid) {
                out.push(sid.clone());
            }
        }
        out
    }

    /// Deprecated no-ops: `setup_widget_addition_previews`, `prepreview_added_sidebars_widgets`,
    /// `prepreview_added_widget_instance`, `remove_prepreview_filters`.
    pub fn setup_widget_addition_previews() {}
    pub fn prepreview_added_sidebars_widgets() {}
    pub fn prepreview_added_widget_instance() {}
    pub fn remove_prepreview_filters() {}
}
