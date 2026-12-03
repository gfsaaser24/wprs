//! Full `WP_Customize_Widgets` controller API (`wp-includes/class-wp-customize-widgets.php`),
//! building on the hermetic helpers in `crate::customize_widgets`.

use crate::customize::manager::CustomizeManager;
use crate::customize_widgets::{
    CustomizeWidgets as HermeticWidgets, get_setting_id, get_setting_type, parse_widget_id,
};
use crate::widgets_api::WidgetRegistry;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use std::cmp::Ordering;
use std::collections::BTreeSet;
use wprs_auth::cookie::{AuthContext, wp_hash};
use wprs_formatting::deep::wp_unslash;
use wprs_formatting::escaping::{EscapeContext, esc_attr, esc_html};
use wprs_formatting::kses::{KsesContext, kses_post};
use wprs_hooks::{HookContext, apply_filters, deprecated_function, do_action};
use wprs_php::functions_php::wp_json_encode;
use wprs_php::storage::{php_serialize, php_unserialize};
use wprs_php::{Key, PhpArray, Value};

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn php_str(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Int(i) => *i != 0,
        Value::Float(f) => *f != 0.0,
        Value::String(s) => !s.is_empty() && s != b"0",
        Value::Array(a) => a.iter().next().is_some(),
        Value::Object { .. } => true,
    }
}

fn esc_html_str<C: EscapeContext>(ctx: &mut C, s: &str) -> String {
    esc_html(ctx, s.as_bytes())
        .map(|v| php_str(&v))
        .unwrap_or_else(|_| s.to_owned())
}

fn esc_attr_str<C: EscapeContext>(ctx: &mut C, s: &str) -> String {
    esc_attr(ctx, s.as_bytes())
        .map(|v| php_str(&v))
        .unwrap_or_else(|_| s.to_owned())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Natural case-insensitive comparison matching PHP `strnatcasecmp()`.
pub fn strnatcasecmp(a: &str, b: &str) -> i64 {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let (mut ia, mut ib) = (0usize, 0usize);
    while ia < ab.len() && ib < bb.len() {
        while ia < ab.len() && ab[ia].is_ascii_whitespace() {
            ia += 1;
        }
        while ib < bb.len() && bb[ib].is_ascii_whitespace() {
            ib += 1;
        }
        if ia >= ab.len() || ib >= bb.len() {
            break;
        }
        if ab[ia].is_ascii_digit() && bb[ib].is_ascii_digit() {
            let sa = ia;
            while ia < ab.len() && ab[ia].is_ascii_digit() {
                ia += 1;
            }
            let sb = ib;
            while ib < bb.len() && bb[ib].is_ascii_digit() {
                ib += 1;
            }
            let na = &ab[sa..ia];
            let nb = &bb[sb..ib];
            let ta = na
                .iter()
                .position(|&c| c != b'0')
                .map_or(&[][..], |p| &na[p..]);
            let tb = nb
                .iter()
                .position(|&c| c != b'0')
                .map_or(&[][..], |p| &nb[p..]);
            let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
            if ord != Ordering::Equal {
                return match ord {
                    Ordering::Less => -1,
                    Ordering::Greater => 1,
                    Ordering::Equal => 0,
                };
            }
            continue;
        }
        let ca = ab[ia].to_ascii_lowercase();
        let cb = bb[ib].to_ascii_lowercase();
        if ca != cb {
            return if ca < cb { -1 } else { 1 };
        }
        ia += 1;
        ib += 1;
    }
    if ia < ab.len() {
        1
    } else if ib < bb.len() {
        -1
    } else {
        0
    }
}

/// Available widget entry produced by `WP_Customize_Widgets::get_available_widgets()`.
#[derive(Debug, Clone)]
pub struct AvailableWidgetInput {
    pub id: String,
    pub name: String,
    pub callback_key: String,
    pub id_base: Option<String>,
    pub number: Option<i64>,
    pub next_multi_number: i64,
    pub active_sidebar: Option<String>,
    pub width: i64,
    pub height: i64,
    pub control_tpl: String,
}

/// Registered sidebar metadata for `WP_Customize_Widgets::customize_register()`.
#[derive(Debug, Clone)]
pub struct RegisteredSidebarInfo {
    pub id: String,
    pub name: String,
    pub description: String,
}

/// `WP_Customize_Widgets` (`wp-includes/class-wp-customize-widgets.php`).
#[derive(Debug, Default)]
pub struct CustomizeWidgetsController {
    pub hermetic: HermeticWidgets,
    pub old_sidebars_widgets: PhpArray,
    pub registered_hooks: Vec<(&'static str, &'static str, i64)>,
    pub preview_hooks: Vec<(&'static str, &'static str, i64)>,
    pub selective_refresh_hooks: Vec<(&'static str, &'static str, i64)>,
    pub enqueued_styles: Vec<String>,
    pub enqueued_scripts: Vec<String>,
    pub customize_register_deferred_to_wp: bool,
    pub customize_register_ran: bool,
}

impl CustomizeWidgetsController {
    /// `WP_Customize_Widgets::__construct( $manager )`.
    pub fn new(can_edit_theme_options: bool) -> Self {
        let mut hooks = vec![
            (
                "customize_dynamic_setting_args",
                "filter_customize_dynamic_setting_args",
                10,
            ),
            ("widgets_init", "register_settings", 95),
            ("customize_register", "schedule_customize_register", 1),
        ];
        if can_edit_theme_options {
            hooks.extend([
                (
                    "wp_loaded",
                    "override_sidebars_widgets_for_theme_switch",
                    10,
                ),
                ("customize_controls_init", "customize_controls_init", 10),
                ("customize_controls_enqueue_scripts", "enqueue_scripts", 10),
                ("customize_controls_print_styles", "print_styles", 10),
                ("customize_controls_print_scripts", "print_scripts", 10),
                (
                    "customize_controls_print_footer_scripts",
                    "print_footer_scripts",
                    10,
                ),
                (
                    "customize_controls_print_footer_scripts",
                    "output_widget_control_templates",
                    10,
                ),
                ("customize_preview_init", "customize_preview_init", 10),
                ("customize_refresh_nonces", "refresh_nonces", 10),
                (
                    "should_load_block_editor_scripts_and_styles",
                    "should_load_block_editor_scripts_and_styles",
                    10,
                ),
                ("dynamic_sidebar", "tally_rendered_widgets", 10),
                (
                    "is_active_sidebar",
                    "tally_sidebars_via_is_active_sidebar_calls",
                    10,
                ),
                (
                    "dynamic_sidebar_has_widgets",
                    "tally_sidebars_via_dynamic_sidebar_calls",
                    10,
                ),
                (
                    "customize_dynamic_partial_args",
                    "customize_dynamic_partial_args",
                    10,
                ),
                ("customize_preview_init", "selective_refresh_init", 10),
            ]);
        }
        Self {
            registered_hooks: hooks,
            ..Default::default()
        }
    }

    /// `WP_Customize_Widgets::register_settings()`.
    pub fn register_settings<C: HookContext>(
        &self,
        ctx: &mut C,
        manager: &mut CustomizeManager,
        can_customize: bool,
        doing_update_widget_ajax: bool,
        request_widget_id: Option<&str>,
    ) -> Vec<String> {
        let incoming = manager.unsanitized_post_values(false, !can_customize);
        let mut setting_ids = Vec::new();
        for (k, _) in incoming.iter() {
            let sid = match k {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(i) => i.to_string(),
            };
            if !matches!(get_setting_type(sid.as_bytes()), Value::Null) {
                setting_ids.push(sid);
            }
        }
        if doing_update_widget_ajax && let Some(wid) = request_widget_id {
            let unslashed = php_str(&wp_unslash(text(wid)));
            let sid = String::from_utf8_lossy(&get_setting_id(unslashed.as_bytes())).into_owned();
            setting_ids.push(sid);
        }
        let mut seen = BTreeSet::new();
        let unique: Vec<String> = setting_ids
            .into_iter()
            .filter(|id| seen.insert(id.clone()))
            .collect();
        manager
            .add_dynamic_settings(ctx, &unique)
            .into_iter()
            .map(|e| e.id)
            .collect()
    }

    /// `WP_Customize_Widgets::filter_customize_dynamic_setting_args( $args, $setting_id )`.
    pub fn filter_customize_dynamic_setting_args<C: EscapeContext>(
        &mut self,
        ctx: &mut C,
        args: Value,
        setting_id: &str,
        theme_supports: bool,
        widgets: &[(Vec<u8>, Value)],
    ) -> Value {
        if truthy(&get_setting_type(setting_id.as_bytes())) {
            self.hermetic.get_setting_args(
                ctx,
                setting_id.as_bytes(),
                &Value::Array(PhpArray::new()),
                theme_supports,
                widgets,
            )
        } else {
            args
        }
    }

    /// `WP_Customize_Widgets::get_post_value( $name, $default_value = null )`.
    pub fn get_post_value(post: &PhpArray, name: &str, default_value: Value) -> Value {
        match post.get(&key(name)) {
            Some(v) if !matches!(v, Value::Null) => wp_unslash(v.clone()),
            _ => default_value,
        }
    }

    /// `WP_Customize_Widgets::override_sidebars_widgets_for_theme_switch()`.
    pub fn override_sidebars_widgets_for_theme_switch<C: HookContext, FGet, FRetrieve>(
        &mut self,
        ctx: &mut C,
        manager: &mut CustomizeManager,
        doing_ajax: bool,
        get_sidebars_widgets: FGet,
        retrieve_widgets: FRetrieve,
    ) -> Option<PhpArray>
    where
        FGet: FnOnce() -> PhpArray,
        FRetrieve: FnOnce(&PhpArray) -> PhpArray,
    {
        if doing_ajax || manager.is_theme_active() {
            return None;
        }
        self.old_sidebars_widgets = get_sidebars_widgets();
        manager.set_post_value(
            ctx,
            "old_sidebars_widgets_data",
            Value::Array(self.old_sidebars_widgets.clone()),
        );
        let mapped = retrieve_widgets(&self.old_sidebars_widgets);
        Some(mapped)
    }

    /// `WP_Customize_Widgets::filter_customize_value_old_sidebars_widgets_data()`.
    pub fn filter_customize_value_old_sidebars_widgets_data(&self) -> PhpArray {
        self.old_sidebars_widgets.clone()
    }

    /// `WP_Customize_Widgets::filter_option_sidebars_widgets_for_theme_switch()`.
    pub fn filter_option_sidebars_widgets_for_theme_switch(
        mut global_sidebars_widgets: PhpArray,
    ) -> PhpArray {
        global_sidebars_widgets.insert(key("array_version"), Value::Int(3));
        global_sidebars_widgets
    }

    /// `WP_Customize_Widgets::customize_controls_init()`.
    pub fn customize_controls_init<C: HookContext>(ctx: &mut C) {
        do_action(ctx, "load-widgets.php", &[]);
        do_action(ctx, "widgets.php", &[]);
        do_action(ctx, "sidebar_admin_setup", &[]);
    }

    /// `WP_Customize_Widgets::schedule_customize_register()`.
    pub fn schedule_customize_register(&mut self, is_admin: bool) {
        if is_admin {
            self.customize_register_ran = true;
        } else {
            self.customize_register_deferred_to_wp = true;
        }
    }

    /// `WP_Customize_Widgets::customize_register()`.
    #[allow(clippy::too_many_arguments)]
    pub fn customize_register<C: EscapeContext>(
        &mut self,
        ctx: &mut C,
        manager: &mut CustomizeManager,
        use_widgets_block_editor: bool,
        theme_supports_sr: bool,
        registered_sidebars: &[RegisteredSidebarInfo],
        registered_widgets: &[String],
        sidebars_widgets: &PhpArray,
        widget_factory_meta: &[(Vec<u8>, Value)],
    ) {
        self.customize_register_ran = true;
        for wid in registered_widgets {
            let sid = String::from_utf8_lossy(&get_setting_id(wid.as_bytes())).into_owned();
            if manager.get_setting(&sid).is_none() {
                let sargs = match self.hermetic.get_setting_args(
                    ctx,
                    sid.as_bytes(),
                    &Value::Array(PhpArray::new()),
                    theme_supports_sr,
                    widget_factory_meta,
                ) {
                    Value::Array(a) => a,
                    _ => PhpArray::new(),
                };
                manager.add_setting(ctx, &sid, &sargs);
            }
        }
        if !manager.is_theme_active() {
            let mut ov = PhpArray::new();
            ov.insert(key("type"), text("global_variable"));
            ov.insert(key("dirty"), Value::Bool(true));
            let sargs = match self.hermetic.get_setting_args(
                ctx,
                b"old_sidebars_widgets_data",
                &Value::Array(ov),
                theme_supports_sr,
                widget_factory_meta,
            ) {
                Value::Array(a) => a,
                _ => PhpArray::new(),
            };
            manager.add_setting(ctx, "old_sidebars_widgets_data", &sargs);
        }

        let mut panel_args = PhpArray::new();
        panel_args.insert(key("type"), text("widgets"));
        panel_args.insert(key("title"), text("Widgets"));
        panel_args.insert(
            key("description"),
            text("Widgets are independent sections of content that can be placed into widgetized areas provided by your theme (commonly called sidebars)."),
        );
        panel_args.insert(key("priority"), Value::Int(110));
        panel_args.insert(key("auto_expand_sole_section"), Value::Bool(true));
        panel_args.insert(key("theme_supports"), text("widgets"));
        manager.add_panel("widgets", &panel_args);

        let mut sidebar_ids_ordered: Vec<String> = vec!["wp_inactive_widgets".to_owned()];
        for sb in registered_sidebars {
            if !sidebar_ids_ordered.contains(&sb.id) {
                sidebar_ids_ordered.push(sb.id.clone());
            }
        }
        for (k, _) in sidebars_widgets.iter() {
            let sid = match k {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(i) => i.to_string(),
            };
            if !sidebar_ids_ordered.contains(&sid) {
                sidebar_ids_ordered.push(sid);
            }
        }

        for sidebar_id in &sidebar_ids_ordered {
            let sb_pos = registered_sidebars.iter().position(|s| s.id == *sidebar_id);
            let is_registered = sb_pos.is_some();
            let is_inactive = sidebar_id == "wp_inactive_widgets";
            let is_active = is_registered && !is_inactive;

            if is_registered || is_inactive {
                let setting_id = format!("sidebars_widgets[{sidebar_id}]");
                if manager.get_setting(&setting_id).is_none() {
                    let mut sargs = match self.hermetic.get_setting_args(
                        ctx,
                        setting_id.as_bytes(),
                        &Value::Array(PhpArray::new()),
                        theme_supports_sr,
                        widget_factory_meta,
                    ) {
                        Value::Array(a) => a,
                        _ => PhpArray::new(),
                    };
                    if !manager.is_theme_active() {
                        sargs.insert(key("dirty"), Value::Bool(true));
                    }
                    manager.add_setting(ctx, &setting_id, &sargs);
                }
                if is_active && let Some(pos) = sb_pos {
                    let sb = &registered_sidebars[pos];
                    let section_id = format!("sidebar-widgets-{sidebar_id}");
                    let mut sec_args = PhpArray::new();
                    sec_args.insert(key("title"), text(&sb.name));
                    sec_args.insert(key("priority"), Value::Int(pos as i64));
                    sec_args.insert(key("panel"), text("widgets"));
                    sec_args.insert(key("sidebar_id"), text(sidebar_id));
                    sec_args.insert(
                        key("description"),
                        text(if use_widgets_block_editor {
                            ""
                        } else {
                            &sb.description
                        }),
                    );
                    let filtered = apply_filters(
                        ctx,
                        "customizer_widgets_section_args",
                        Value::Array(sec_args.clone()),
                        &[text(&section_id), text(sidebar_id)],
                    );
                    let final_sec = match filtered {
                        Value::Array(a) => a,
                        _ => sec_args,
                    };
                    manager.add_section(&section_id, &final_sec);

                    let mut ctl_args = PhpArray::new();
                    ctl_args.insert(key("section"), text(&section_id));
                    ctl_args.insert(key("sidebar_id"), text(sidebar_id));
                    if use_widgets_block_editor {
                        ctl_args.insert(key("type"), text("sidebar_block_editor"));
                        if let Some(t) = final_sec.get(&key("title")) {
                            ctl_args.insert(key("label"), t.clone());
                        }
                        if let Some(d) = final_sec.get(&key("description")) {
                            ctl_args.insert(key("description"), d.clone());
                        }
                    } else {
                        ctl_args.insert(key("type"), text("sidebar_widgets"));
                        let count = match sidebars_widgets.get(&key(sidebar_id)) {
                            Some(Value::Array(a)) => a.iter().count() as i64,
                            _ => 0,
                        };
                        ctl_args.insert(key("priority"), Value::Int(count));
                    }
                    manager.add_control(&setting_id, &ctl_args);
                }
            }
        }
    }

    /// `WP_Customize_Widgets::is_panel_active()`.
    pub fn is_panel_active(registered_sidebars_count: usize) -> bool {
        registered_sidebars_count > 0
    }

    /// `WP_Customize_Widgets::print_styles()`.
    pub fn print_styles<C: HookContext>(ctx: &mut C) {
        do_action(ctx, "admin_print_styles-widgets.php", &[]);
        do_action(ctx, "admin_print_styles", &[]);
    }

    /// `WP_Customize_Widgets::print_scripts()`.
    pub fn print_scripts<C: HookContext>(ctx: &mut C) {
        do_action(ctx, "admin_print_scripts-widgets.php", &[]);
        do_action(ctx, "admin_print_scripts", &[]);
    }

    /// `WP_Customize_Widgets::print_footer_scripts()`.
    pub fn print_footer_scripts<C: HookContext>(ctx: &mut C) {
        do_action(ctx, "admin_print_footer_scripts-widgets.php", &[]);
        do_action(ctx, "admin_print_footer_scripts", &[]);
        do_action(ctx, "admin_footer-widgets.php", &[]);
    }

    /// `WP_Customize_Widgets::enqueue_scripts()`.
    pub fn enqueue_scripts<C: HookContext>(&mut self, ctx: &mut C, use_widgets_block_editor: bool) {
        self.enqueued_styles.push("customize-widgets".to_owned());
        self.enqueued_scripts.push("customize-widgets".to_owned());
        do_action(ctx, "admin_enqueue_scripts", &[text("widgets.php")]);
        if use_widgets_block_editor {
            self.enqueued_scripts
                .push("wp-customize-widgets".to_owned());
            self.enqueued_styles.push("wp-customize-widgets".to_owned());
            do_action(ctx, "enqueue_block_editor_assets", &[]);
        }
    }

    /// `WP_Customize_Widgets::output_widget_control_templates()`.
    pub fn output_widget_control_templates<C: EscapeContext>(
        ctx: &mut C,
        panel_title: Option<&str>,
        available_widgets: &[(String, String)], // (id, control_tpl)
    ) -> String {
        let title = esc_html_str(ctx, panel_title.unwrap_or("Widgets"));
        let mut out = String::new();
        out.push_str("<div id=\"widgets-left\"><!-- compatibility with JS which looks for widget templates here -->\n");
        out.push_str("<div id=\"available-widgets\">\n");
        out.push_str("\t<div class=\"customize-section-title\">\n");
        out.push_str("\t\t<button class=\"customize-section-back\" tabindex=\"-1\">\n");
        out.push_str("\t\t\t<span class=\"screen-reader-text\">Back</span>\n");
        out.push_str("\t\t</button>\n");
        out.push_str("\t\t<h3>\n");
        out.push_str(&format!(
            "\t\t\t<span class=\"customize-action\">Customizing &#9656; {title}</span>\n"
        ));
        out.push_str("\t\t\tAdd a Widget\n");
        out.push_str("\t\t</h3>\n");
        out.push_str("\t</div>\n");
        out.push_str("\t<div id=\"available-widgets-filter\">\n");
        out.push_str("\t\t<label for=\"widgets-search\">Search Widgets</label>\n");
        out.push_str("\t\t<input type=\"text\" id=\"widgets-search\" aria-describedby=\"widgets-search-desc\" />\n");
        out.push_str("\t\t<div class=\"search-icon\" aria-hidden=\"true\"></div>\n");
        out.push_str("\t\t<button type=\"button\" class=\"clear-results\"><span class=\"screen-reader-text\">Clear Results</span></button>\n");
        out.push_str("\t\t<p class=\"screen-reader-text\" id=\"widgets-search-desc\">The search results will be updated as you type.</p>\n");
        out.push_str("\t</div>\n");
        out.push_str("\t<div id=\"available-widgets-list\">\n");
        for (id, tpl) in available_widgets {
            let eid = esc_attr_str(ctx, id);
            out.push_str(&format!(
                "\t\t<div id=\"widget-tpl-{eid}\" data-widget-id=\"{eid}\" class=\"widget-tpl {eid}\" tabindex=\"0\">\n{tpl}\n\t\t</div>\n"
            ));
        }
        out.push_str("\t\t<p class=\"no-widgets-found-message\">No widgets found.</p>\n");
        out.push_str("\t</div><!-- #available-widgets-list -->\n");
        out.push_str("</div><!-- #available-widgets -->\n");
        out.push_str("</div><!-- #widgets-left -->\n");
        out
    }

    /// `WP_Customize_Widgets::_sort_name_callback( $widget_a, $widget_b )`.
    pub fn sort_name_callback(widget_a: &PhpArray, widget_b: &PhpArray) -> i64 {
        let a = widget_a.get(&key("name")).map(php_str).unwrap_or_default();
        let b = widget_b.get(&key("name")).map(php_str).unwrap_or_default();
        strnatcasecmp(&a, &b)
    }

    /// `WP_Customize_Widgets::get_available_widgets()`.
    pub fn get_available_widgets<C: EscapeContext>(
        &mut self,
        ctx: &mut C,
        registry: &WidgetRegistry,
        inputs: &[AvailableWidgetInput],
        theme_supports_sr: bool,
        widget_factory_meta: &[(Vec<u8>, Value)],
    ) -> Vec<PhpArray> {
        let mut sorted: Vec<&AvailableWidgetInput> = inputs.iter().collect();
        sorted.sort_by(|a, b| match strnatcasecmp(&a.name, &b.name) {
            x if x < 0 => Ordering::Less,
            x if x > 0 => Ordering::Greater,
            _ => Ordering::Equal,
        });
        let mut done = BTreeSet::new();
        let mut out = Vec::new();
        for w in sorted {
            if !done.insert(w.callback_key.clone()) {
                continue;
            }
            let is_multi = w.id_base.is_some() && w.number.is_some();
            let (id_base, temp_id, multi_number, is_disabled) = if is_multi {
                let base = w.id_base.clone().unwrap_or_default();
                let tid = format!("{base}-__i__");
                (base, Some(tid), Value::Int(w.next_multi_number), false)
            } else {
                let disabled = w
                    .active_sidebar
                    .as_deref()
                    .is_some_and(|s| !s.is_empty() && s != "wp_inactive_widgets");
                (w.id.clone(), None, Value::Bool(false), disabled)
            };
            let transport = if self.hermetic.is_widget_selective_refreshable(
                theme_supports_sr,
                widget_factory_meta,
                &text(&id_base),
            ) {
                "postMessage"
            } else {
                "refresh"
            };
            let is_wide = self
                .hermetic
                .is_wide_widget(ctx, registry, &text(&w.id))
                .to_bool();
            let mut item = PhpArray::new();
            item.insert(key("id"), text(&w.id));
            item.insert(key("name"), text(&w.name));
            item.insert(
                key("temp_id"),
                temp_id.as_deref().map(text).unwrap_or(Value::Null),
            );
            item.insert(key("is_multi"), Value::Bool(is_multi));
            item.insert(key("control_tpl"), text(&w.control_tpl));
            item.insert(key("multi_number"), multi_number);
            item.insert(key("is_disabled"), Value::Bool(is_disabled));
            item.insert(key("id_base"), text(&id_base));
            item.insert(key("transport"), text(transport));
            item.insert(key("width"), Value::Int(w.width));
            item.insert(key("height"), Value::Int(w.height));
            item.insert(key("is_wide"), Value::Bool(is_wide));
            out.push(item);
        }
        out
    }

    /// `WP_Customize_Widgets::get_widget_control( $args )`.
    pub fn get_widget_control<F>(mut args0: PhpArray, render_control: F) -> String
    where
        F: FnOnce(&PhpArray) -> String,
    {
        args0.insert(key("before_form"), text("<div class=\"form\">"));
        args0.insert(key("after_form"), text("</div><!-- .form -->"));
        args0.insert(
            key("before_widget_content"),
            text("<div class=\"widget-content\">"),
        );
        args0.insert(
            key("after_widget_content"),
            text("</div><!-- .widget-content -->"),
        );
        render_control(&args0)
    }

    /// `WP_Customize_Widgets::get_widget_control_parts( $args )`.
    pub fn get_widget_control_parts<F>(args0: PhpArray, render_control: F) -> (String, String)
    where
        F: FnOnce(&PhpArray) -> String,
    {
        const BEFORE: &str = "<div class=\"widget-content\">";
        const AFTER: &str = "</div><!-- .widget-content -->";
        let markup = Self::get_widget_control(args0, render_control);
        let start = markup.find(BEFORE).unwrap_or(0);
        let end = markup.rfind(AFTER).unwrap_or(markup.len());
        let split_start = (start + BEFORE.len()).min(end);
        let mut control = String::with_capacity(markup.len());
        control.push_str(&markup[..split_start]);
        control.push_str(&markup[end..]);
        let content = markup[split_start..end].trim().to_owned();
        (control, content)
    }

    /// `WP_Customize_Widgets::customize_preview_init()`.
    pub fn customize_preview_init(&mut self) {
        self.preview_hooks = vec![
            ("wp_enqueue_scripts", "customize_preview_enqueue", 10),
            ("wp_print_styles", "print_preview_css", 1),
            ("wp_footer", "export_preview_data", 20),
        ];
    }

    /// `WP_Customize_Widgets::refresh_nonces( $nonces )`.
    pub fn refresh_nonces(mut nonces: PhpArray, update_widget_nonce: &str) -> PhpArray {
        nonces.insert(key("update-widget"), text(update_widget_nonce));
        nonces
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
    pub fn preview_sidebars_widgets(mut option_sidebars_widgets: PhpArray) -> PhpArray {
        option_sidebars_widgets.remove(&key("array_version"));
        option_sidebars_widgets
    }

    /// `WP_Customize_Widgets::customize_preview_enqueue()`.
    pub fn customize_preview_enqueue(&mut self) {
        if !self
            .enqueued_scripts
            .iter()
            .any(|s| s == "customize-preview-widgets")
        {
            self.enqueued_scripts
                .push("customize-preview-widgets".to_owned());
        }
    }

    /// `WP_Customize_Widgets::print_preview_css()`.
    pub fn print_preview_css() -> &'static str {
        "\t\t<style>\n\t\t.widget-customizer-highlighted-widget {\n\t\t\toutline: none;\n\t\t\t-webkit-box-shadow: 0 0 2px rgba(30, 140, 190, 0.8);\n\t\t\tbox-shadow: 0 0 2px rgba(30, 140, 190, 0.8);\n\t\t\tposition: relative;\n\t\t\tz-index: 1;\n\t\t}\n\t\t</style>\n"
    }

    /// `WP_Customize_Widgets::export_preview_data()`.
    pub fn export_preview_data(
        &mut self,
        registered_sidebars: &[PhpArray],
        registered_widgets: &PhpArray,
        theme_supports_sr: bool,
        widget_factory_meta: &[(Vec<u8>, Value)],
    ) -> String {
        let mut rendered_sidebars = PhpArray::new();
        for (k, v) in self.hermetic.rendered_sidebars.iter() {
            if truthy(v) {
                rendered_sidebars.insert(k.clone(), Value::Bool(true));
            }
        }
        let mut rendered_widgets = PhpArray::new();
        for (k, v) in self.hermetic.rendered_widgets.iter() {
            if truthy(v) {
                rendered_widgets.insert(k.clone(), Value::Bool(true));
            }
        }
        let mut reg_sb = PhpArray::new();
        for (i, sb) in registered_sidebars.iter().enumerate() {
            reg_sb.insert(Key::Int(i as i64), Value::Array(sb.clone()));
        }
        let mut reg_w = PhpArray::new();
        for (k, v) in registered_widgets.iter() {
            if let Value::Array(a) = v {
                let mut clean = a.clone();
                clean.remove(&key("callback"));
                reg_w.insert(k.clone(), Value::Array(clean));
            }
        }
        let mut l10n = PhpArray::new();
        l10n.insert(
            key("widgetTooltip"),
            text("Shift-click to edit this widget."),
        );
        let sr = self
            .hermetic
            .get_selective_refreshable_widgets(theme_supports_sr, widget_factory_meta);

        let mut settings = PhpArray::new();
        settings.insert(key("renderedSidebars"), Value::Array(rendered_sidebars));
        settings.insert(key("renderedWidgets"), Value::Array(rendered_widgets));
        settings.insert(key("registeredSidebars"), Value::Array(reg_sb));
        settings.insert(key("registeredWidgets"), Value::Array(reg_w));
        settings.insert(key("l10n"), Value::Array(l10n));
        settings.insert(key("selectiveRefreshableWidgets"), Value::Array(sr));

        let encoded = wp_json_encode(&Value::Array(settings), 1 | 64, 512).unwrap_or_default();
        let json_str = String::from_utf8_lossy(&encoded);
        format!(
            "<script>\nvar _wpWidgetCustomizerPreviewSettings = {json_str};\n//# sourceURL=WP_Customize_Widgets%3A%3Aexport_preview_data\n</script>\n"
        )
    }

    /// `WP_Customize_Widgets::get_instance_hash_key( $serialized_instance )`.
    pub fn get_instance_hash_key<C: AuthContext>(
        ctx: &mut C,
        serialized_instance: &[u8],
    ) -> String {
        wp_hash(ctx, serialized_instance, "auth").unwrap_or_default()
    }

    /// `WP_Customize_Widgets::sanitize_widget_instance( $value, $id_base = null )`.
    pub fn sanitize_widget_instance<C: AuthContext + KsesContext>(
        ctx: &mut C,
        value: &PhpArray,
        id_base: Option<&str>,
        use_widgets_block_editor: bool,
        show_instance_in_rest: bool,
        can_unfiltered_html: bool,
    ) -> Option<Value> {
        if value.iter().next().is_none() {
            return Some(Value::Array(PhpArray::new()));
        }
        if let Some(raw_val) = value.get(&key("raw_instance"))
            && !matches!(raw_val, Value::Null)
            && let Some(base) = id_base
            && !base.is_empty()
            && use_widgets_block_editor
            && show_instance_in_rest
        {
            let mut raw = raw_val.clone();
            if base == "block"
                && !can_unfiltered_html
                && let Value::Array(ref mut arr) = raw
                && let Some(content) = arr.get(&key("content")).cloned()
            {
                let filtered = kses_post(ctx, &content.to_string_bytes())
                    .map(Value::String)
                    .unwrap_or(content);
                arr.insert(key("content"), filtered);
            }
            return Some(raw);
        }

        if !value
            .get(&key("is_widget_customizer_js_value"))
            .is_some_and(truthy)
            || !value.get(&key("instance_hash_key")).is_some_and(truthy)
            || !value
                .get(&key("encoded_serialized_instance"))
                .is_some_and(truthy)
        {
            return None;
        }
        let encoded = value
            .get(&key("encoded_serialized_instance"))
            .map(php_str)
            .unwrap_or_default();
        let decoded = BASE64_STANDARD.decode(encoded.as_bytes()).ok()?;
        let expected_hash = Self::get_instance_hash_key(ctx, &decoded);
        let provided_hash = value
            .get(&key("instance_hash_key"))
            .map(php_str)
            .unwrap_or_default();
        if !constant_time_eq(expected_hash.as_bytes(), provided_hash.as_bytes()) {
            return None;
        }
        let instance = php_unserialize(&decoded).ok()?;
        if matches!(instance, Value::Bool(false)) {
            return None;
        }
        Some(instance)
    }

    /// `WP_Customize_Widgets::sanitize_widget_js_instance( $value, $id_base = null )`.
    pub fn sanitize_widget_js_instance<C: AuthContext>(
        ctx: &mut C,
        value: &PhpArray,
        id_base: Option<&str>,
        use_widgets_block_editor: bool,
        show_instance_in_rest: bool,
    ) -> PhpArray {
        if value
            .get(&key("is_widget_customizer_js_value"))
            .is_some_and(truthy)
        {
            return value.clone();
        }
        let serialized = php_serialize(&Value::Array(value.clone())).unwrap_or_default();
        let encoded = BASE64_STANDARD.encode(&serialized);
        let title = match value.get(&key("title")) {
            Some(v) if truthy(v) => v.clone(),
            _ => text(""),
        };
        let hash = Self::get_instance_hash_key(ctx, &serialized);
        let mut js_value = PhpArray::new();
        js_value.insert(key("encoded_serialized_instance"), text(&encoded));
        js_value.insert(key("title"), title);
        js_value.insert(key("is_widget_customizer_js_value"), Value::Bool(true));
        js_value.insert(key("instance_hash_key"), text(&hash));
        if let Some(base) = id_base
            && !base.is_empty()
            && use_widgets_block_editor
            && show_instance_in_rest
        {
            js_value.insert(key("raw_instance"), Value::Array(value.clone()));
        }
        js_value
    }

    /// `WP_Customize_Widgets::call_widget_update( $widget_id )`.
    #[allow(clippy::too_many_arguments)]
    pub fn call_widget_update<C: AuthContext + KsesContext, FUpdate, FForm>(
        &mut self,
        ctx: &mut C,
        manager: &mut CustomizeManager,
        widget_id: &str,
        sanitized_widget_setting_json: Option<&str>,
        use_widgets_block_editor: bool,
        show_instance_in_rest: bool,
        can_unfiltered_html: bool,
        invoke_update: FUpdate,
        render_form: FForm,
    ) -> Result<(Value, String), &'static str>
    where
        FUpdate: FnOnce(&mut HermeticWidgets, &str, Option<i64>, Option<&Value>),
        FForm: FnOnce(&Value) -> String,
    {
        let setting_id =
            String::from_utf8_lossy(&get_setting_id(widget_id.as_bytes())).into_owned();
        self.hermetic.start_capturing_option_updates();

        let parsed = parse_widget_id(widget_id.as_bytes());
        let id_base = parsed.get(&key("id_base")).map(php_str).unwrap_or_default();
        let number = match parsed.get(&key("number")) {
            Some(Value::Int(n)) => Some(*n),
            _ => None,
        };
        let option_name = format!("widget_{id_base}");

        let mut decoded_instance: Option<Value> = None;
        if let Some(raw_json) = sanitized_widget_setting_json
            && !raw_json.is_empty()
        {
            let Ok(parsed_json) = serde_json::from_str::<serde_json::Value>(raw_json) else {
                self.hermetic.stop_capturing_option_updates();
                return Err("widget_setting_malformed");
            };
            let php_val = json_to_php(&parsed_json);
            if matches!(php_val, Value::Bool(false)) {
                self.hermetic.stop_capturing_option_updates();
                return Err("widget_setting_malformed");
            }
            let Value::Array(arr) = php_val else {
                self.hermetic.stop_capturing_option_updates();
                return Err("widget_setting_unsanitized");
            };
            let Some(inst) = Self::sanitize_widget_instance(
                ctx,
                &arr,
                Some(&id_base),
                use_widgets_block_editor,
                show_instance_in_rest,
                can_unfiltered_html,
            ) else {
                self.hermetic.stop_capturing_option_updates();
                return Err("widget_setting_unsanitized");
            };
            decoded_instance = Some(inst);
        }

        invoke_update(
            &mut self.hermetic,
            &id_base,
            number,
            decoded_instance.as_ref(),
        );

        let captured_count = self.hermetic.count_captured_options();
        if captured_count != 0 {
            if captured_count > 1 {
                self.hermetic.stop_capturing_option_updates();
                return Err("widget_setting_too_many_options");
            }
            let updated_opt = self
                .hermetic
                .captured_options
                .iter()
                .next()
                .map(|(k, _)| match k {
                    Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                    Key::Int(i) => i.to_string(),
                })
                .unwrap_or_default();
            if updated_opt != option_name {
                self.hermetic.stop_capturing_option_updates();
                return Err("widget_setting_unexpected_option");
            }
        }

        let option_val = self
            .hermetic
            .get_captured_option(&text(&option_name), &Value::Bool(false));
        let instance = match (number, &option_val) {
            (Some(n), Value::Array(arr)) => arr.get(&Key::Int(n)).cloned().unwrap_or(Value::Null),
            _ => option_val,
        };
        if let Value::Array(ref inst_arr) = instance {
            let js_inst = Self::sanitize_widget_js_instance(
                ctx,
                inst_arr,
                Some(&id_base),
                use_widgets_block_editor,
                show_instance_in_rest,
            );
            manager.set_post_value(ctx, &setting_id, Value::Array(js_inst));
        }
        let form = render_form(&instance);
        self.hermetic.stop_capturing_option_updates();
        Ok((instance, form))
    }

    /// `WP_Customize_Widgets::customize_dynamic_partial_args( $partial_args, $partial_id )`.
    pub fn customize_dynamic_partial_args(
        partial_args: Value,
        partial_id: &str,
        theme_supports_sr: bool,
    ) -> Value {
        if !theme_supports_sr {
            return partial_args;
        }
        let Some(widget_id) = partial_id
            .strip_prefix("widget[")
            .and_then(|r| r.strip_suffix(']'))
            .filter(|s| !s.is_empty())
        else {
            return partial_args;
        };
        let mut merged = match partial_args {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        };
        let sid = String::from_utf8_lossy(&get_setting_id(widget_id.as_bytes())).into_owned();
        let mut settings = PhpArray::new();
        settings.insert(Key::Int(0), text(&sid));
        merged.insert(key("type"), text("widget"));
        merged.insert(key("container_inclusive"), Value::Bool(true));
        merged.insert(key("settings"), Value::Array(settings));
        merged.insert(key("capability"), text("edit_theme_options"));
        Value::Array(merged)
    }

    /// `WP_Customize_Widgets::selective_refresh_init()`.
    pub fn selective_refresh_init(&mut self, theme_supports_sr: bool) -> bool {
        if !theme_supports_sr {
            return false;
        }
        self.selective_refresh_hooks = vec![
            (
                "dynamic_sidebar_params",
                "filter_dynamic_sidebar_params",
                10,
            ),
            (
                "wp_kses_allowed_html",
                "filter_wp_kses_allowed_data_attributes",
                10,
            ),
            ("dynamic_sidebar_before", "start_dynamic_sidebar", 10),
            ("dynamic_sidebar_after", "end_dynamic_sidebar", 10),
        ];
        true
    }

    /// `WP_Customize_Widgets::render_widget_partial( $partial, $context )`.
    pub fn render_widget_partial<F>(
        &mut self,
        partial_keys: &[String],
        context: &Value,
        is_registered_sidebar: impl FnOnce(&str) -> bool,
        render_sidebar: F,
    ) -> Option<String>
    where
        F: FnOnce(&str, &str) -> String,
    {
        let widget_id = partial_keys.first()?.clone();
        let Value::Array(ctx_arr) = context else {
            return None;
        };
        let sidebar_id = ctx_arr
            .get(&key("sidebar_id"))
            .filter(|v| truthy(v))
            .map(php_str)?;
        if !is_registered_sidebar(&sidebar_id) {
            return None;
        }
        self.hermetic.rendering_sidebar_id = Some(text(&sidebar_id));
        if let Some(num) = ctx_arr.get(&key("sidebar_instance_number")) {
            self.hermetic.context_sidebar_instance_number = Some(Value::Int(num.to_int()));
        }
        self.hermetic.rendering_widget_id = Some(text(&widget_id));

        let html = render_sidebar(&sidebar_id, &widget_id);

        self.hermetic.context_sidebar_instance_number = None;
        self.hermetic.rendering_sidebar_id = None;
        self.hermetic.rendering_widget_id = None;
        Some(html)
    }

    /// `WP_Customize_Widgets::setup_widget_addition_previews()` (deprecated 4.2.0).
    pub fn setup_widget_addition_previews<C: EscapeContext>(ctx: &mut C) {
        deprecated_function(
            ctx,
            b"WP_Customize_Widgets::setup_widget_addition_previews",
            b"4.2.0",
            b"customize_dynamic_setting_args",
            false,
        );
    }

    /// `WP_Customize_Widgets::prepreview_added_sidebars_widgets()` (deprecated 4.2.0).
    pub fn prepreview_added_sidebars_widgets<C: EscapeContext>(ctx: &mut C) {
        deprecated_function(
            ctx,
            b"WP_Customize_Widgets::prepreview_added_sidebars_widgets",
            b"4.2.0",
            b"customize_dynamic_setting_args",
            false,
        );
    }

    /// `WP_Customize_Widgets::prepreview_added_widget_instance()` (deprecated 4.2.0).
    pub fn prepreview_added_widget_instance<C: EscapeContext>(ctx: &mut C) {
        deprecated_function(
            ctx,
            b"WP_Customize_Widgets::prepreview_added_widget_instance",
            b"4.2.0",
            b"customize_dynamic_setting_args",
            false,
        );
    }

    /// `WP_Customize_Widgets::remove_prepreview_filters()` (deprecated 4.2.0).
    pub fn remove_prepreview_filters<C: EscapeContext>(ctx: &mut C) {
        deprecated_function(
            ctx,
            b"WP_Customize_Widgets::remove_prepreview_filters",
            b"4.2.0",
            b"customize_dynamic_setting_args",
            false,
        );
    }
}

fn json_to_php(v: &serde_json::Value) -> Value {
    match v {
        serde_json::Value::Null => Value::Null,
        serde_json::Value::Bool(b) => Value::Bool(*b),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Value::Int(i)
            } else {
                Value::Float(n.as_f64().unwrap_or(0.0))
            }
        }
        serde_json::Value::String(s) => text(s),
        serde_json::Value::Array(items) => {
            let mut a = PhpArray::new();
            for (i, item) in items.iter().enumerate() {
                a.insert(Key::Int(i as i64), json_to_php(item));
            }
            Value::Array(a)
        }
        serde_json::Value::Object(map) => {
            let mut a = PhpArray::new();
            for (k, val) in map {
                a.insert(key(k), json_to_php(val));
            }
            Value::Array(a)
        }
    }
}
