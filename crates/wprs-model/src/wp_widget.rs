//! `WP_Widget` from pinned wp-includes/class-wp-widget.php. Subclass behaviour
//! (`widget()`, `update()`, `form()`) is a `WidgetBehavior`; the widget options live in
//! `WidgetRegistry::options`.

use crate::widgets_api::{
    WidgetArgs, WidgetRegistry, register_widget_form_callback, register_widget_update_callback,
    wp_convert_widget_settings, wp_register_sidebar_widget,
};
use wprs_formatting::{deep::wp_unslash, escaping::EscapeContext, query_arg::wp_parse_args};
use wprs_hooks::{apply_filters, do_action_ref_array};
use wprs_php::{Key, PhpArray, Value};

/// What a `WP_Widget` subclass overrides. Output is what the method echoes.
pub trait WidgetBehavior {
    /// `widget( $args, $instance )`.
    fn widget(&self, widget: &WpWidget, args: &Value, instance: &Value) -> Vec<u8>;
    /// `update( $new_instance, $old_instance )`.
    fn update(&self, widget: &WpWidget, new_instance: &Value, old_instance: &Value) -> Value;
    /// `form( $instance )`: the echoed output and the return value.
    fn form(&self, widget: &WpWidget, instance: &Value) -> (Vec<u8>, Value);
}

/// The unmodified `WP_Widget::update()` and `WP_Widget::form()`; `widget()` dies in PHP.
pub struct DefaultBehavior;

impl WidgetBehavior for DefaultBehavior {
    fn widget(&self, _: &WpWidget, _: &Value, _: &Value) -> Vec<u8> {
        Vec::new()
    }
    fn update(&self, _: &WpWidget, new_instance: &Value, _: &Value) -> Value {
        new_instance.clone()
    }
    fn form(&self, _: &WpWidget, _: &Value) -> (Vec<u8>, Value) {
        (
            b"<p class=\"no-options-widget\">There are no options for this widget.</p>".to_vec(),
            text("noform"),
        )
    }
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::String(s) => !(s.is_empty() || s == b"0"),
        Value::Array(a) => a.iter().next().is_some(),
        other => other.to_bool(),
    }
}

fn array_key(value: &Value) -> Key {
    match value {
        Value::Int(n) => Key::Int(*n),
        Value::Bool(b) => Key::Int(i64::from(*b)),
        other => Key::from_bytes(other.to_string_bytes()),
    }
}

fn is_numeric(value: &Value) -> bool {
    match value {
        Value::Int(_) | Value::Float(_) => true,
        Value::String(_) => value.numeric_value().is_some(),
        _ => false,
    }
}

fn object(class: &str) -> Value {
    Value::Object {
        class: class.into(),
        properties: PhpArray::new(),
    }
}

fn string_replace(subject: &[u8], search: &[u8], replace: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < subject.len() {
        if !search.is_empty() && subject[i..].starts_with(search) {
            out.extend_from_slice(replace);
            i += search.len();
        } else {
            out.push(subject[i]);
            i += 1;
        }
    }
    out
}

/// `preg_replace( '/(wp_)?widget_/', '', strtolower( $class ) )`.
fn id_base_from_class(class: &str) -> Vec<u8> {
    let lower = class.to_ascii_lowercase().into_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lower.len() {
        if lower[i..].starts_with(b"wp_widget_") {
            i += 10;
        } else if lower[i..].starts_with(b"widget_") {
            i += 7;
        } else {
            out.push(lower[i]);
            i += 1;
        }
    }
    out
}

pub struct WpWidget {
    pub class: String,
    pub id_base: Vec<u8>,
    pub name: Value,
    pub option_name: Vec<u8>,
    pub alt_option_name: Option<Vec<u8>>,
    pub widget_options: Value,
    pub control_options: Value,
    pub number: Value,
    pub id: Value,
    pub updated: bool,
}

impl WpWidget {
    /// `__construct( $id_base, $name, $widget_options, $control_options )`.
    pub fn new<C: EscapeContext>(
        ctx: &mut C,
        class: &str,
        id_base: &Value,
        name: &Value,
        widget_options: &Value,
        control_options: &Value,
    ) -> Self {
        let id_base = if truthy(id_base) {
            id_base.to_string_bytes().to_ascii_lowercase()
        } else {
            id_base_from_class(class)
        };
        let option_name = [b"widget_".as_slice(), &id_base].concat();
        let mut defaults = PhpArray::new();
        defaults.insert(
            key("classname"),
            Value::String(string_replace(&option_name, b"\\", b"_")),
        );
        defaults.insert(key("customize_selective_refresh"), Value::Bool(false));
        let widget_options =
            Value::Array(wp_parse_args(ctx, widget_options, &Value::Array(defaults)));
        let mut control_defaults = PhpArray::new();
        control_defaults.insert(key("id_base"), Value::String(id_base.clone()));
        let control_options = Value::Array(wp_parse_args(
            ctx,
            control_options,
            &Value::Array(control_defaults),
        ));
        Self {
            class: class.into(),
            id_base,
            name: name.clone(),
            option_name,
            alt_option_name: None,
            widget_options,
            control_options,
            number: Value::Bool(false),
            id: Value::Bool(false),
            updated: false,
        }
    }

    /// `get_field_name( $field_name )`.
    pub fn get_field_name(&self, field_name: &[u8]) -> Vec<u8> {
        let bracketed = match field_name.iter().position(|b| *b == b'[') {
            Some(pos) => [
                b"[".as_slice(),
                &field_name[..pos],
                b"][",
                &field_name[pos + 1..],
            ]
            .concat(),
            None => [b"[".as_slice(), field_name, b"]"].concat(),
        };
        [
            b"widget-".as_slice(),
            &self.id_base,
            b"[",
            &self.number.to_string_bytes(),
            b"]",
            &bracketed,
        ]
        .concat()
    }

    /// `get_field_id( $field_name )`.
    pub fn get_field_id(&self, field_name: &[u8]) -> Vec<u8> {
        let mut name = string_replace(field_name, b"[]", b"");
        name = string_replace(&name, b"[", b"-");
        name = string_replace(&name, b"]", b"");
        let start = name.iter().position(|b| *b != b'-').unwrap_or(name.len());
        let end = name
            .iter()
            .rposition(|b| *b != b'-')
            .map_or(start, |p| p + 1);
        let trimmed = &name[start..end.max(start)];
        [
            b"widget-".as_slice(),
            &self.id_base,
            b"-",
            &self.number.to_string_bytes(),
            b"-",
            trimmed,
        ]
        .concat()
    }

    /// `_set( $number )`.
    pub fn set(&mut self, number: &Value) {
        self.number = number.clone();
        self.id =
            Value::String([self.id_base.as_slice(), b"-", &number.to_string_bytes()].concat());
    }

    fn callback(&self, method: &str) -> Value {
        let mut out = PhpArray::new();
        out.insert(Key::Int(0), object(&self.class));
        out.insert(Key::Int(1), text(method));
        Value::Array(out)
    }

    pub fn get_display_callback(&self) -> Value {
        self.callback("display_callback")
    }

    pub fn get_update_callback(&self) -> Value {
        self.callback("update_callback")
    }

    pub fn get_form_callback(&self) -> Value {
        self.callback("form_callback")
    }

    /// `is_preview()`: no `$wp_customize` exists outside the Customizer.
    pub fn is_preview(&self) -> bool {
        false
    }

    /// `save_settings( $settings )`.
    pub fn save_settings(&self, registry: &mut WidgetRegistry, settings: &Value) {
        let mut settings = match settings {
            Value::Array(a) => a.clone(),
            _ => PhpArray::new(),
        };
        settings.insert(key("_multiwidget"), Value::Int(1));
        registry.options.insert(
            Key::from_bytes(self.option_name.clone()),
            Value::Array(settings),
        );
    }

    /// `get_settings()`.
    pub fn get_settings(&self, registry: &mut WidgetRegistry) -> Value {
        let option_key = Key::from_bytes(self.option_name.clone());
        let mut settings = registry
            .options
            .get(&option_key)
            .cloned()
            .unwrap_or(Value::Bool(false));
        if matches!(settings, Value::Bool(false)) {
            settings = Value::Array(PhpArray::new());
            if let Some(alt) = &self.alt_option_name {
                let alt_key = Key::from_bytes(alt.clone());
                settings = registry
                    .options
                    .get(&alt_key)
                    .cloned()
                    .unwrap_or_else(|| Value::Array(PhpArray::new()));
                registry.options.remove(&alt_key);
            }
            self.save_settings(registry, &settings);
        }
        if !matches!(settings, Value::Array(_)) {
            settings = Value::Array(PhpArray::new());
        }
        let needs_convert = match &settings {
            Value::Array(a) => {
                a.iter().next().is_some()
                    && !a
                        .get_bytes(b"_multiwidget")
                        .is_some_and(|v| !matches!(v, Value::Null))
            }
            _ => false,
        };
        if needs_convert {
            settings = wp_convert_widget_settings(registry, &self.id_base, &settings);
        }
        if let Value::Array(a) = &mut settings {
            a.remove(&key("_multiwidget"));
            a.remove(&key("__i__"));
        }
        settings
    }

    /// `_register_one( $number )`.
    pub fn register_one<C: EscapeContext>(
        &self,
        ctx: &mut C,
        registry: &mut WidgetRegistry,
        number: &Value,
    ) {
        let params = |n: Value| {
            let mut p = PhpArray::new();
            p.insert(key("number"), n);
            Value::Array(p)
        };
        let is_callable = |v: &Value| matches!(v, Value::Array(a) if a.iter().count() == 2);
        wp_register_sidebar_widget(
            ctx,
            registry,
            &self.id.to_string_bytes(),
            WidgetArgs {
                name: &self.name,
                callback: &self.get_display_callback(),
                options: &self.widget_options,
                params: &[params(number.clone())],
            },
            &is_callable,
        );
        let control = match &self.control_options {
            Value::Array(a) => a.clone(),
            _ => PhpArray::new(),
        };
        register_widget_update_callback(
            registry,
            &self.id_base,
            &self.get_update_callback(),
            &control,
            &[params(Value::Int(-1))],
        );
        register_widget_form_callback(
            ctx,
            registry,
            &self.id.to_string_bytes(),
            &self.name,
            &self.get_form_callback(),
            &self.control_options,
            &[params(number.clone())],
        );
    }

    /// `_register()`.
    pub fn register<C: EscapeContext>(&mut self, ctx: &mut C, registry: &mut WidgetRegistry) {
        let settings = self.get_settings(registry);
        let mut empty = true;
        if let Value::Array(settings) = settings {
            let numbers: Vec<Key> = settings.iter().map(|(k, _)| k.clone()).collect();
            for number in numbers {
                let number = match number {
                    Key::Int(n) => Value::Int(n),
                    Key::String(s) => Value::String(s),
                };
                if is_numeric(&number) {
                    self.set(&number);
                    self.register_one(ctx, registry, &number);
                    empty = false;
                }
            }
        }
        if empty {
            self.set(&Value::Int(1));
            self.register_one(ctx, registry, &Value::Int(-1));
        }
    }

    fn widget_args_number(widget_args: &Value, ctx: &mut impl EscapeContext) -> Value {
        let args = if is_numeric(widget_args) {
            let mut a = PhpArray::new();
            a.insert(key("number"), widget_args.clone());
            Value::Array(a)
        } else {
            widget_args.clone()
        };
        let mut defaults = PhpArray::new();
        defaults.insert(key("number"), Value::Int(-1));
        wp_parse_args(ctx, &args, &Value::Array(defaults))
            .get_bytes(b"number")
            .cloned()
            .unwrap_or(Value::Null)
    }

    /// `display_callback( $args, $widget_args )`: the widget's output.
    pub fn display_callback<C: EscapeContext>(
        &mut self,
        ctx: &mut C,
        registry: &mut WidgetRegistry,
        behavior: &dyn WidgetBehavior,
        args: &Value,
        widget_args: &Value,
    ) -> Vec<u8> {
        let number = Self::widget_args_number(widget_args, ctx);
        self.set(&number);
        let instances = self.get_settings(registry);
        let instance = match &instances {
            Value::Array(a) => a
                .get(&array_key(&self.number))
                .filter(|v| !matches!(v, Value::Null))
                .cloned(),
            _ => None,
        };
        let Some(instance) = instance else {
            return Vec::new();
        };
        let instance = apply_filters(
            ctx,
            "widget_display_callback",
            instance,
            &[object(&self.class), args.clone()],
        );
        if matches!(instance, Value::Bool(false)) {
            return Vec::new();
        }
        behavior.widget(self, args, &instance)
    }

    /// `update_callback()` with `$_POST` given.
    pub fn update_callback<C: EscapeContext>(
        &mut self,
        ctx: &mut C,
        registry: &mut WidgetRegistry,
        behavior: &dyn WidgetBehavior,
        post: &PhpArray,
    ) {
        let settings = self.get_settings(registry);
        let mut all = match settings {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        };
        if self.updated {
            return;
        }
        let set = |name: &str| {
            post.get_bytes(name.as_bytes())
                .filter(|v| !matches!(v, Value::Null))
        };
        if set("delete_widget").is_some_and(truthy) {
            let Some(del_id) = set("the-widget-id") else {
                return;
            };
            let number = registry
                .widgets
                .get(&array_key(del_id))
                .and_then(|w| match w {
                    Value::Array(w) => w.get_bytes(b"params").cloned(),
                    _ => None,
                })
                .and_then(|p| match p {
                    Value::Array(p) => p.get(&Key::Int(0)).cloned(),
                    _ => None,
                })
                .and_then(|p| match p {
                    Value::Array(p) => p
                        .get_bytes(b"number")
                        .filter(|v| !matches!(v, Value::Null))
                        .cloned(),
                    _ => None,
                });
            if let Some(number) = number {
                let expected = [self.id_base.as_slice(), b"-", &number.to_string_bytes()].concat();
                if matches!(del_id, Value::String(d) if *d == expected) {
                    all.remove(&array_key(&number));
                }
            }
        } else {
            let own_key = [b"widget-".as_slice(), &self.id_base].concat();
            let own = post
                .get_bytes(&own_key)
                .filter(|v| matches!(v, Value::Array(_)))
                .cloned();
            let settings = if let Some(Value::Array(own)) = own {
                own
            } else if matches!(set("id_base"), Some(Value::String(b)) if *b == self.id_base) {
                let multi = set("multi_number");
                let num = if multi.is_some_and(truthy) {
                    multi.map_or(0, Value::to_int)
                } else {
                    set("widget_number").map_or(0, Value::to_int)
                };
                let mut one = PhpArray::new();
                one.insert(Key::Int(num), Value::Array(PhpArray::new()));
                one
            } else {
                return;
            };
            if let Some((number, new_instance)) = settings.iter().next() {
                let new_instance = wp_unslash(new_instance.clone());
                let number_value = match number {
                    Key::Int(n) => Value::Int(*n),
                    Key::String(s) => Value::String(s.clone()),
                };
                self.set(&number_value);
                let old_instance = all
                    .get(number)
                    .filter(|v| !matches!(v, Value::Null))
                    .cloned()
                    .unwrap_or_else(|| Value::Array(PhpArray::new()));
                let instance = behavior.update(self, &new_instance, &old_instance);
                let instance = apply_filters(
                    ctx,
                    "widget_update_callback",
                    instance,
                    &[new_instance, old_instance, object(&self.class)],
                );
                if !matches!(instance, Value::Bool(false)) {
                    all.insert(number.clone(), instance);
                }
            }
        }
        self.save_settings(registry, &Value::Array(all));
        self.updated = true;
    }

    /// `form_callback( $widget_args )`: the echoed output and the return value.
    pub fn form_callback<C: EscapeContext>(
        &mut self,
        ctx: &mut C,
        registry: &mut WidgetRegistry,
        behavior: &dyn WidgetBehavior,
        widget_args: &Value,
    ) -> (Vec<u8>, Value) {
        let number = Self::widget_args_number(widget_args, ctx);
        let all = self.get_settings(registry);
        let instance = if matches!(number, Value::Int(-1)) {
            self.set(&text("__i__"));
            Value::Array(PhpArray::new())
        } else {
            self.set(&number);
            match &all {
                Value::Array(a) => a.get(&array_key(&number)).cloned().unwrap_or(Value::Null),
                _ => Value::Null,
            }
        };
        let instance = apply_filters(
            ctx,
            "widget_form_callback",
            instance,
            &[object(&self.class)],
        );
        if matches!(instance, Value::Bool(false)) {
            return (Vec::new(), Value::Null);
        }
        let (output, returned) = behavior.form(self, &instance);
        do_action_ref_array(
            ctx,
            "in_widget_form",
            &[object(&self.class), returned.clone(), instance],
        );
        (output, returned)
    }
}
