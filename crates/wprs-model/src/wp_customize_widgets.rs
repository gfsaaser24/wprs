//! The hermetic part of `WP_Customize_Widgets` (wp-includes/class-wp-customize-widgets.php):
//! setting ids and types, wide widgets, sidebar sanitizing, render tallies, selective
//! refresh flags, the dynamic-sidebar partial markers and the option-update capture.
//! Instance sanitizing (wp_hash, serialize) and the Customizer screens are elsewhere.

use crate::widgets_api::{WidgetRegistry, is_registered_sidebar};
use wprs_formatting::escaping::{EscapeContext, esc_attr, esc_html};
use wprs_hooks::apply_filters;
use wprs_php::{Key, PhpArray, Value};

const CORE_WIDGET_ID_BASES: [&str; 17] = [
    "archives",
    "calendar",
    "categories",
    "custom_html",
    "links",
    "media_audio",
    "media_image",
    "media_video",
    "meta",
    "nav_menu",
    "pages",
    "recent-comments",
    "recent-posts",
    "rss",
    "search",
    "tag_cloud",
    "text",
];

#[derive(Debug, PartialEq, Eq)]
pub enum CustomizeError {
    Unsupported(&'static str),
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn text(s: &[u8]) -> Value {
    Value::String(s.to_vec())
}

fn array_key(value: &Value) -> Key {
    match value {
        Value::Int(n) => Key::Int(*n),
        Value::Bool(b) => Key::Int(i64::from(*b)),
        other => Key::from_bytes(other.to_string_bytes()),
    }
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::String(s) => !(s.is_empty() || s == b"0"),
        Value::Array(a) => a.iter().next().is_some(),
        Value::Null => false,
        other => other.to_bool(),
    }
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_digit_run(s: &[u8]) -> bool {
    !s.is_empty() && s.iter().all(u8::is_ascii_digit)
}

fn int_of(digits: &[u8]) -> i64 {
    // (int) "000123" and overflowing digit runs saturate as PHP does.
    let mut n: i64 = 0;
    for d in digits {
        n = match n
            .checked_mul(10)
            .and_then(|v| v.checked_add(i64::from(d - b'0')))
        {
            Some(v) => v,
            None => return i64::MAX,
        };
    }
    n
}

/// `parse_widget_id( $widget_id )`.
pub fn parse_widget_id(widget_id: &[u8]) -> PhpArray {
    let mut out = PhpArray::new();
    // '/^(.+)-(\d+)$/': the last '-' followed by digits to the end (or before a final "\n").
    let body = widget_id.strip_suffix(b"\n").unwrap_or(widget_id);
    let parsed = body.iter().rposition(|b| *b == b'-').and_then(|dash| {
        let (base, number) = (&body[..dash], &body[dash + 1..]);
        (!base.is_empty() && is_digit_run(number)).then_some((base, number))
    });
    match parsed {
        Some((base, number)) => {
            out.insert(key("number"), Value::Int(int_of(number)));
            out.insert(key("id_base"), text(base));
        }
        None => {
            out.insert(key("number"), Value::Null);
            out.insert(key("id_base"), text(widget_id));
        }
    }
    out
}

/// `get_setting_id( $widget_id )`.
pub fn get_setting_id(widget_id: &[u8]) -> Vec<u8> {
    let parsed = parse_widget_id(widget_id);
    let mut id = b"widget_".to_vec();
    id.extend(
        parsed
            .get_bytes(b"id_base")
            .map_or_else(Vec::new, Value::to_string_bytes),
    );
    if let Some(Value::Int(n)) = parsed.get_bytes(b"number") {
        id.extend(format!("[{n}]").as_bytes());
    }
    id
}

/// PCRE `$` without /m: the end of the subject or just before a final "\n".
fn at_end(rest: &[u8]) -> bool {
    rest.is_empty() || rest == b"\n"
}

/// `/^widget_(.+?)(?:\[(\d+)\])?$/` (the instance pattern): (id_base, number digits).
fn match_instance(setting_id: &[u8]) -> Option<(Vec<u8>, Option<Vec<u8>>)> {
    let body = setting_id.strip_prefix(b"widget_")?;
    // Lazy `.+?` (no newlines): the shortest id_base after which the rest matches.
    for end in 1..=body.len() {
        if body[end - 1] == b'\n' {
            return None;
        }
        let rest = &body[end..];
        if rest.first() == Some(&b'[')
            && let Some(close) = rest.iter().position(|b| *b == b']')
        {
            let digits = &rest[1..close];
            if is_digit_run(digits) && at_end(&rest[close + 1..]) {
                return Some((body[..end].to_vec(), Some(digits.to_vec())));
            }
        }
        if at_end(rest) {
            return Some((body[..end].to_vec(), None));
        }
    }
    None
}

/// `/^sidebars_widgets\[(.+?)\]$/`.
fn match_sidebar(setting_id: &[u8]) -> bool {
    let Some(body) = setting_id.strip_prefix(b"sidebars_widgets[") else {
        return false;
    };
    for end in 1..body.len() {
        if body[end - 1] == b'\n' {
            return false;
        }
        if body[end] == b']' && at_end(&body[end + 1..]) {
            return true;
        }
    }
    false
}

/// `parse_widget_setting_id( $setting_id )`: `None` is the `widget_setting_invalid_id` WP_Error.
pub fn parse_widget_setting_id(setting_id: &[u8]) -> Option<PhpArray> {
    let (id_base, number) = match_instance(setting_id)?;
    let mut out = PhpArray::new();
    out.insert(key("id_base"), Value::String(id_base));
    out.insert(
        key("number"),
        number.map_or(Value::Null, |n| Value::Int(int_of(&n))),
    );
    Some(out)
}

/// `get_setting_type( $setting_id )`.
pub fn get_setting_type(setting_id: &[u8]) -> Value {
    if match_instance(setting_id).is_some() {
        text(b"widget_instance")
    } else if match_sidebar(setting_id) {
        text(b"sidebar_widgets")
    } else {
        Value::Null
    }
}

/// `sanitize_sidebar_widgets( $widget_ids )`.
pub fn sanitize_sidebar_widgets(widget_ids: &Value) -> PhpArray {
    let ids: Vec<Value> = match widget_ids {
        Value::Array(a) => a.iter().map(|(_, v)| v.clone()).collect(),
        Value::Null => Vec::new(),
        other => vec![other.clone()],
    };
    let mut out = PhpArray::new();
    for (i, id) in ids.iter().enumerate() {
        let clean: Vec<u8> = id
            .to_string_bytes()
            .into_iter()
            .filter(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_' || *b == b'-')
            .collect();
        out.insert(Key::Int(i as i64), Value::String(clean));
    }
    out
}

/// The protected state of one `WP_Customize_Widgets`.
#[derive(Debug, Default)]
pub struct CustomizeWidgets {
    pub rendered_sidebars: PhpArray,
    pub rendered_widgets: PhpArray,
    pub selective_refreshable_widgets: Option<PhpArray>,
    pub before_widget_tags_seen: PhpArray,
    pub sidebar_instance_count: PhpArray,
    pub context_sidebar_instance_number: Option<Value>,
    pub current_dynamic_sidebar_id_stack: Vec<Value>,
    pub rendering_widget_id: Option<Value>,
    pub rendering_sidebar_id: Option<Value>,
    pub captured_options: PhpArray,
    pub capturing: bool,
}

/// What the option-capture filters see of the options table.
pub trait OptionStore {
    fn get(&self, name: &[u8]) -> Value;
    fn set(&mut self, name: &[u8], value: Value);
}

impl CustomizeWidgets {
    /// `is_wide_widget( $widget_id )`.
    pub fn is_wide_widget<C: EscapeContext>(
        &self,
        ctx: &mut C,
        registry: &WidgetRegistry,
        widget_id: &Value,
    ) -> Value {
        let parsed = parse_widget_id(&widget_id.to_string_bytes());
        let width = match registry.controls.get(&array_key(widget_id)) {
            Some(Value::Array(c)) => c.get_bytes(b"width").cloned().unwrap_or(Value::Null),
            _ => Value::Null,
        };
        let is_core = matches!(parsed.get_bytes(b"id_base"), Some(Value::String(b)) if CORE_WIDGET_ID_BASES.iter().any(|c| c.as_bytes() == b.as_slice()));
        let wide = width_gt_250(&width) && !is_core;
        apply_filters(
            ctx,
            "is_wide_widget_in_customizer",
            Value::Bool(wide),
            std::slice::from_ref(widget_id),
        )
    }

    /// `get_selective_refreshable_widgets()`: `widgets` are (id_base, widget_options) of
    /// `$wp_widget_factory->widgets`.
    pub fn get_selective_refreshable_widgets(
        &mut self,
        theme_supports: bool,
        widgets: &[(Vec<u8>, Value)],
    ) -> PhpArray {
        if !theme_supports {
            return PhpArray::new();
        }
        if self.selective_refreshable_widgets.is_none() {
            let mut out = PhpArray::new();
            for (id_base, options) in widgets {
                let on = match options {
                    Value::Array(o) => o
                        .get_bytes(b"customize_selective_refresh")
                        .is_some_and(truthy),
                    _ => false,
                };
                out.insert(Key::from_bytes(id_base.clone()), Value::Bool(on));
            }
            self.selective_refreshable_widgets = Some(out);
        }
        self.selective_refreshable_widgets
            .clone()
            .unwrap_or_default()
    }

    /// `is_widget_selective_refreshable( $id_base )`.
    pub fn is_widget_selective_refreshable(
        &mut self,
        theme_supports: bool,
        widgets: &[(Vec<u8>, Value)],
        id_base: &Value,
    ) -> bool {
        self.get_selective_refreshable_widgets(theme_supports, widgets)
            .get(&array_key(id_base))
            .is_some_and(truthy)
    }

    /// `get_setting_args( $id, $overrides )`: closures appear as `Closure` objects.
    pub fn get_setting_args<C: EscapeContext>(
        &mut self,
        ctx: &mut C,
        id: &[u8],
        overrides: &Value,
        theme_supports: bool,
        widgets: &[(Vec<u8>, Value)],
    ) -> Value {
        let mut args = PhpArray::new();
        args.insert(key("type"), text(b"option"));
        args.insert(key("capability"), text(b"edit_theme_options"));
        args.insert(key("default"), Value::Array(PhpArray::new()));
        let this = || Value::Object {
            class: "WP_Customize_Widgets".into(),
            properties: PhpArray::new(),
        };
        let callback = |method: &str| {
            let mut c = PhpArray::new();
            c.insert(Key::Int(0), this());
            c.insert(Key::Int(1), text(method.as_bytes()));
            Value::Array(c)
        };
        let closure = || Value::Object {
            class: "Closure".into(),
            properties: PhpArray::new(),
        };
        if match_sidebar(id) {
            args.insert(
                key("sanitize_callback"),
                callback("sanitize_sidebar_widgets"),
            );
            args.insert(
                key("sanitize_js_callback"),
                callback("sanitize_sidebar_widgets_js_instance"),
            );
            args.insert(
                key("transport"),
                text(if theme_supports {
                    b"postMessage"
                } else {
                    b"refresh"
                }),
            );
        } else if let Some((id_base, _)) = match_instance(id) {
            args.insert(key("sanitize_callback"), closure());
            args.insert(key("sanitize_js_callback"), closure());
            let refresh = self.is_widget_selective_refreshable(
                theme_supports,
                widgets,
                &Value::String(id_base),
            );
            args.insert(
                key("transport"),
                text(if refresh { b"postMessage" } else { b"refresh" }),
            );
        }
        if let Value::Array(o) = overrides {
            let mut next = 0;
            let mut merged = PhpArray::new();
            for part in [&args, o] {
                for (k, v) in part.iter() {
                    match k {
                        Key::Int(_) => {
                            merged.insert(Key::Int(next), v.clone());
                            next += 1;
                        }
                        Key::String(_) => merged.insert(k.clone(), v.clone()),
                    }
                }
            }
            args = merged;
        }
        apply_filters(
            ctx,
            "widget_customizer_setting_args",
            Value::Array(args),
            &[text(id)],
        )
    }

    /// `sanitize_sidebar_widgets_js_instance( $widget_ids )`.
    pub fn sanitize_sidebar_widgets_js_instance(
        registry: &WidgetRegistry,
        widget_ids: &PhpArray,
    ) -> PhpArray {
        let mut out = PhpArray::new();
        let mut i = 0;
        for (_, id) in widget_ids.iter() {
            let s = id.to_string_bytes();
            let known = registry.widgets.iter().any(|(k, _)| match k {
                Key::Int(n) => n.to_string().as_bytes() == s.as_slice(),
                Key::String(b) => *b == s,
            });
            if known {
                out.insert(Key::Int(i), id.clone());
                i += 1;
            }
        }
        out
    }

    /// `tally_rendered_widgets( $widget )`.
    pub fn tally_rendered_widgets(&mut self, widget: &PhpArray) {
        let id = widget.get_bytes(b"id").cloned().unwrap_or(Value::Null);
        self.rendered_widgets
            .insert(array_key(&id), Value::Bool(true));
    }

    /// `is_widget_rendered( $widget_id )`.
    pub fn is_widget_rendered(&self, widget_id: &Value) -> bool {
        self.rendered_widgets
            .get(&array_key(widget_id))
            .is_some_and(truthy)
    }

    /// `is_sidebar_rendered( $sidebar_id )`.
    pub fn is_sidebar_rendered(&self, sidebar_id: &Value) -> bool {
        self.rendered_sidebars
            .get(&array_key(sidebar_id))
            .is_some_and(truthy)
    }

    /// `tally_sidebars_via_is_active_sidebar_calls()` and `..._dynamic_sidebar_calls()`.
    pub fn tally_sidebar(
        &mut self,
        registry: &WidgetRegistry,
        value: &Value,
        sidebar_id: &Value,
    ) -> Value {
        if is_registered_sidebar(registry, sidebar_id) {
            self.rendered_sidebars
                .insert(array_key(sidebar_id), Value::Bool(true));
        }
        value.clone()
    }

    /// `start_dynamic_sidebar( $index )`: what it prints.
    pub fn start_dynamic_sidebar<C: EscapeContext>(
        &mut self,
        ctx: &mut C,
        index: &Value,
    ) -> Result<Vec<u8>, CustomizeError> {
        self.current_dynamic_sidebar_id_stack
            .insert(0, index.clone());
        let k = array_key(index);
        let count = self.sidebar_instance_count.get(&k).map_or(0, Value::to_int) + 1;
        self.sidebar_instance_count.insert(k, Value::Int(count));
        let escaped = esc_html(ctx, &index.to_string_bytes())
            .map_err(|_| CustomizeError::Unsupported("esc_html"))?;
        Ok([
            b"\n<!--dynamic_sidebar_before:".as_slice(),
            &escaped.to_string_bytes(),
            format!(":{count}-->\n").as_bytes(),
        ]
        .concat())
    }

    /// `end_dynamic_sidebar( $index )`: what it prints.
    pub fn end_dynamic_sidebar<C: EscapeContext>(
        &mut self,
        ctx: &mut C,
        index: &Value,
    ) -> Result<Vec<u8>, CustomizeError> {
        if !self.current_dynamic_sidebar_id_stack.is_empty() {
            self.current_dynamic_sidebar_id_stack.remove(0);
        }
        let count = self
            .sidebar_instance_count
            .get(&array_key(index))
            .map_or(0, Value::to_int);
        let escaped = esc_html(ctx, &index.to_string_bytes())
            .map_err(|_| CustomizeError::Unsupported("esc_html"))?;
        Ok([
            b"\n<!--dynamic_sidebar_after:".as_slice(),
            &escaped.to_string_bytes(),
            format!(":{count}-->\n").as_bytes(),
        ]
        .concat())
    }

    /// `filter_dynamic_sidebar_params( $params )`.
    pub fn filter_dynamic_sidebar_params<C: EscapeContext>(
        &mut self,
        ctx: &mut C,
        registry: &WidgetRegistry,
        params: &PhpArray,
    ) -> Result<PhpArray, CustomizeError> {
        let mut sidebar_args = PhpArray::new();
        sidebar_args.insert(key("before_widget"), text(b""));
        sidebar_args.insert(key("after_widget"), text(b""));
        match params.get(&Key::Int(0)) {
            Some(Value::Array(first)) => {
                for (k, v) in first.iter() {
                    sidebar_args.insert(k.clone(), v.clone());
                }
            }
            _ => {
                return Err(CustomizeError::Unsupported(
                    "non-array dynamic sidebar params",
                ));
            }
        }
        let id = sidebar_args
            .get_bytes(b"id")
            .filter(|v| !matches!(v, Value::Null))
            .cloned();
        let before = sidebar_args
            .get_bytes(b"before_widget")
            .cloned()
            .unwrap_or(Value::Null)
            .to_string_bytes();
        let tag: Vec<u8> = if before.first() == Some(&b'<') {
            before[1..]
                .iter()
                .copied()
                .take_while(|b| is_word(*b))
                .collect()
        } else {
            Vec::new()
        };
        let valid = match &id {
            Some(id) => {
                is_registered_sidebar(registry, id)
                    && self
                        .current_dynamic_sidebar_id_stack
                        .first()
                        .is_some_and(|top| strict_eq(top, id))
                    && !tag.is_empty()
            }
            None => false,
        };
        if !valid {
            return Ok(params.clone());
        }
        let id = id.unwrap_or(Value::Null);
        self.before_widget_tags_seen
            .insert(Key::from_bytes(tag.clone()), Value::Bool(true));
        let mut context: Vec<(String, Value)> = vec![("sidebar_id".into(), id.clone())];
        if let Some(n) = self
            .context_sidebar_instance_number
            .clone()
            .filter(|v| !matches!(v, Value::Null))
        {
            context.push(("sidebar_instance_number".into(), n));
        } else if let Some(n) = self
            .sidebar_instance_count
            .get(&array_key(&id))
            .filter(|v| !matches!(v, Value::Null))
        {
            context.push(("sidebar_instance_number".into(), n.clone()));
        }
        let json = json_object(&context)?;
        let widget_id = sidebar_args
            .get_bytes(b"widget_id")
            .cloned()
            .unwrap_or(Value::Null)
            .to_string_bytes();
        let attr = |ctx: &mut C, s: &[u8]| {
            esc_attr(ctx, s)
                .map(|v| v.to_string_bytes())
                .map_err(|_| CustomizeError::Unsupported("esc_attr"))
        };
        let partial = attr(ctx, &[b"widget[".as_slice(), &widget_id, b"]"].concat())?;
        let context_attr = attr(ctx, &json)?;
        let id_attr = attr(ctx, &widget_id)?;
        let attributes = [
            b" data-customize-partial-id=\"".as_slice(),
            &partial,
            b"\"",
            b" data-customize-partial-type=\"widget\"",
            b" data-customize-partial-placement-context=\"",
            &context_attr,
            b"\"",
            b" data-customize-widget-id=\"",
            &id_attr,
            b"\"",
        ]
        .concat();
        if attributes.iter().any(|b| *b == b'$' || *b == b'\\') {
            return Err(CustomizeError::Unsupported(
                "replacement references in widget attributes",
            ));
        }
        let mut replaced = before[..1 + tag.len()].to_vec();
        replaced.push(b' ');
        replaced.extend(&attributes);
        replaced.extend(&before[1 + tag.len()..]);
        sidebar_args.insert(key("before_widget"), Value::String(replaced));
        let mut out = params.clone();
        out.insert(Key::Int(0), Value::Array(sidebar_args));
        Ok(out)
    }

    /// `filter_wp_kses_allowed_data_attributes( $allowed_html )`.
    pub fn filter_wp_kses_allowed_data_attributes(&self, allowed: &PhpArray) -> PhpArray {
        let mut out = allowed.clone();
        for (tag, _) in self.before_widget_tags_seen.iter() {
            let mut entry = match out.get(tag) {
                Some(Value::Array(a)) => a.clone(),
                Some(Value::Null) | None => PhpArray::new(),
                Some(_) => PhpArray::new(),
            };
            for name in [
                "data-customize-partial-id",
                "data-customize-partial-type",
                "data-customize-partial-placement-context",
                "data-customize-partial-widget-id",
                "data-customize-partial-options",
            ] {
                entry.insert(key(name), Value::Bool(true));
            }
            out.insert(tag.clone(), Value::Array(entry));
        }
        out
    }

    /// `filter_sidebars_widgets_for_rendering_widget( $sidebars_widgets )`.
    pub fn filter_sidebars_widgets_for_rendering_widget(&self, sidebars_widgets: &Value) -> Value {
        let mut out = match sidebars_widgets {
            Value::Array(a) => a.clone(),
            _ => PhpArray::new(),
        };
        let mut list = PhpArray::new();
        list.insert(
            Key::Int(0),
            self.rendering_widget_id.clone().unwrap_or(Value::Null),
        );
        out.insert(
            array_key(&self.rendering_sidebar_id.clone().unwrap_or(Value::Null)),
            Value::Array(list),
        );
        Value::Array(out)
    }

    /// `is_option_capture_ignored( $option_name )`.
    pub fn is_option_capture_ignored(option_name: &[u8]) -> bool {
        option_name.starts_with(b"_transient_")
    }

    /// `get_captured_option( $option_name, $default_value )`.
    pub fn get_captured_option(&self, name: &Value, default: &Value) -> Value {
        self.captured_options
            .get(&array_key(name))
            .cloned()
            .unwrap_or_else(|| default.clone())
    }

    /// `count_captured_options()`.
    pub fn count_captured_options(&self) -> i64 {
        self.captured_options.iter().count() as i64
    }

    /// `start_capturing_option_updates()`.
    pub fn start_capturing_option_updates(&mut self) {
        self.capturing = true;
    }

    /// `stop_capturing_option_updates()`.
    pub fn stop_capturing_option_updates(&mut self) {
        if !self.capturing {
            return;
        }
        self.captured_options = PhpArray::new();
        self.capturing = false;
    }

    /// `capture_filter_pre_update_option( $new_value, $option_name, $old_value )`.
    pub fn capture_filter_pre_update_option(
        &mut self,
        new_value: &Value,
        option_name: &[u8],
        old_value: &Value,
    ) -> Value {
        if Self::is_option_capture_ignored(option_name) {
            return new_value.clone();
        }
        self.captured_options
            .insert(Key::from_bytes(option_name.to_vec()), new_value.clone());
        old_value.clone()
    }

    /// `capture_filter_pre_get_option( $value )` for `pre_option_{$option_name}`.
    pub fn capture_filter_pre_get_option<C: EscapeContext>(
        &self,
        ctx: &mut C,
        option_name: &[u8],
        value: &Value,
    ) -> Value {
        match self
            .captured_options
            .get(&Key::from_bytes(option_name.to_vec()))
            .filter(|v| !matches!(v, Value::Null))
        {
            Some(captured) => {
                let name = String::from_utf8_lossy(option_name).into_owned();
                apply_filters(
                    ctx,
                    &format!("option_{name}"),
                    captured.clone(),
                    &[text(option_name)],
                )
            }
            None => value.clone(),
        }
    }

    /// `update_option( $name, $value )` while this object may capture updates.
    pub fn update_option<C: EscapeContext>(
        &mut self,
        _ctx: &mut C,
        store: &mut dyn OptionStore,
        name: &[u8],
        value: &Value,
    ) -> bool {
        let old = self.get_option(_ctx, store, name);
        let value = if self.capturing {
            self.capture_filter_pre_update_option(value, name, &old)
        } else {
            value.clone()
        };
        if value == old {
            return false;
        }
        store.set(name, value);
        true
    }

    /// `get_option( $name )` while this object may capture updates.
    pub fn get_option<C: EscapeContext>(
        &self,
        ctx: &mut C,
        store: &dyn OptionStore,
        name: &[u8],
    ) -> Value {
        if self.capturing
            || self
                .captured_options
                .get(&Key::from_bytes(name.to_vec()))
                .is_some()
        {
            let pre = self.capture_filter_pre_get_option(ctx, name, &Value::Bool(false));
            if !matches!(pre, Value::Bool(false)) {
                return pre;
            }
        }
        store.get(name)
    }
}

fn strict_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::String(x), Value::String(y)) => x == y,
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Null, Value::Null) => true,
        _ => false,
    }
}

fn width_gt_250(width: &Value) -> bool {
    match width {
        Value::Int(n) => *n > 250,
        Value::Float(f) => *f > 250.0,
        Value::String(_) => width.numeric_value().is_some_and(|n| n.to_float() > 250.0),
        _ => false,
    }
}

/// wp_json_encode() of a flat object of strings and integers.
fn json_object(pairs: &[(String, Value)]) -> Result<Vec<u8>, CustomizeError> {
    let mut out = b"{".to_vec();
    for (i, (k, v)) in pairs.iter().enumerate() {
        if i > 0 {
            out.push(b',');
        }
        out.extend(json_string(k.as_bytes())?);
        out.push(b':');
        match v {
            Value::Int(n) => out.extend(n.to_string().as_bytes()),
            Value::String(s) => out.extend(json_string(s)?),
            Value::Bool(b) => out.extend(if *b { b"true".as_slice() } else { b"false" }),
            _ => return Err(CustomizeError::Unsupported("json values")),
        }
    }
    out.push(b'}');
    Ok(out)
}

fn json_string(s: &[u8]) -> Result<Vec<u8>, CustomizeError> {
    let text = std::str::from_utf8(s).map_err(|_| CustomizeError::Unsupported("non-UTF-8 json"))?;
    let mut out = b"\"".to_vec();
    for c in text.chars() {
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
    Ok(out)
}
