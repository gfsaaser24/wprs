//! widgets.php runtime: `register_widget`, `unregister_widget`, `the_widget` and
//! `dynamic_sidebar`. Widget callbacks run through a caller-supplied invoker.

use crate::widget_class::{WidgetBehavior, WpWidget};
use crate::widget_factory::{WidgetFactory, WidgetHandle};
use crate::widgets_api::{WidgetRegistry, wp_get_sidebars_widgets};
use wprs_formatting::{escaping::EscapeContext, query_arg::wp_parse_args, slug::sanitize_title};
use wprs_hooks::{apply_filters, do_action, doing_it_wrong};
use wprs_php::{Key, PhpArray, Value};

#[derive(Debug, PartialEq, Eq)]
pub enum WidgetRuntimeError {
    Unsupported(&'static str),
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
        Value::Null => false,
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

/// PHP `sprintf()` for formats that only use `%s`, `%N$s` and `%%`.
pub fn sprintf_strings(format: &[u8], args: &[Value]) -> Result<Vec<u8>, WidgetRuntimeError> {
    let mut out = Vec::new();
    let mut next = 0usize;
    let mut i = 0;
    while i < format.len() {
        if format[i] != b'%' {
            out.push(format[i]);
            i += 1;
            continue;
        }
        let rest = &format[i + 1..];
        if rest.first() == Some(&b'%') {
            out.push(b'%');
            i += 2;
            continue;
        }
        if rest.first() == Some(&b's') {
            let arg = args
                .get(next)
                .ok_or(WidgetRuntimeError::Unsupported("sprintf arguments"))?;
            out.extend(arg.to_string_bytes());
            next += 1;
            i += 2;
            continue;
        }
        let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
        if digits > 0 && rest.get(digits) == Some(&b'$') && rest.get(digits + 1) == Some(&b's') {
            let n: usize = std::str::from_utf8(&rest[..digits])
                .unwrap_or("0")
                .parse()
                .unwrap_or(0);
            if n == 0 {
                return Err(WidgetRuntimeError::Unsupported("sprintf argnum"));
            }
            let arg = args
                .get(n - 1)
                .ok_or(WidgetRuntimeError::Unsupported("sprintf arguments"))?;
            out.extend(arg.to_string_bytes());
            i += digits + 3;
            continue;
        }
        return Err(WidgetRuntimeError::Unsupported("sprintf conversion"));
    }
    Ok(out)
}

/// `register_widget( $widget )` with a class name; `make` is `new $widget()`.
pub fn register_widget_class(factory: &mut WidgetFactory, class: &[u8], make: WidgetHandle) {
    factory.register_class(class, make);
}

/// `register_widget( $widget )` with an object.
pub fn register_widget_object(factory: &mut WidgetFactory, widget: &WidgetHandle, object_id: u64) {
    factory.register_object(widget, object_id);
}

/// `unregister_widget( $widget )` with a class name.
pub fn unregister_widget_class(factory: &mut WidgetFactory, class: &[u8]) {
    factory.unregister_class(class);
}

/// `unregister_widget( $widget )` with an object.
pub fn unregister_widget_object(factory: &mut WidgetFactory, object_id: u64) {
    factory.unregister_object(object_id);
}

/// `the_widget( $widget, $instance, $args )`: what it echoes.
pub fn the_widget<C: EscapeContext>(
    ctx: &mut C,
    factory: &WidgetFactory,
    widget: &Value,
    instance: &Value,
    args: &Value,
    behavior: &dyn Fn(&WpWidget) -> &'static dyn WidgetBehavior,
) -> Result<Vec<u8>, WidgetRuntimeError> {
    let wanted = array_key(widget);
    let Some(handle) = factory
        .widgets
        .iter()
        .find(|(k, _)| *k == wanted)
        .map(|(_, w)| w.clone())
    else {
        doing_it_wrong(
            ctx,
            b"the_widget",
            b"Widgets need to be registered using <code>register_widget()</code>, before they can be displayed.",
            b"4.9.0",
            false,
        );
        return Ok(Vec::new());
    };
    let mut defaults = PhpArray::new();
    defaults.insert(key("before_widget"), text("<div class=\"widget %s\">"));
    defaults.insert(key("after_widget"), text("</div>"));
    defaults.insert(key("before_title"), text("<h2 class=\"widgettitle\">"));
    defaults.insert(key("after_title"), text("</h2>"));
    let mut args = wp_parse_args(ctx, args, &Value::Array(defaults));
    let classname = match &handle.borrow().widget_options {
        Value::Array(o) => o.get_bytes(b"classname").cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    };
    let before = args
        .get_bytes(b"before_widget")
        .cloned()
        .unwrap_or(Value::Null)
        .to_string_bytes();
    args.insert(
        key("before_widget"),
        Value::String(sprintf_strings(&before, &[classname])?),
    );
    let args = Value::Array(args);
    let instance = Value::Array(wp_parse_args(ctx, instance, &Value::Array(PhpArray::new())));
    let class = handle.borrow().class.clone();
    let object = Value::Object {
        class: class.clone(),
        properties: PhpArray::new(),
    };
    let instance = apply_filters(
        ctx,
        "widget_display_callback",
        instance,
        &[object, args.clone()],
    );
    if matches!(instance, Value::Bool(false)) {
        return Ok(Vec::new());
    }
    do_action(
        ctx,
        "the_widget",
        &[widget.clone(), instance.clone(), args.clone()],
    );
    handle.borrow_mut().set(&Value::Int(-1));
    let w = handle.borrow();
    Ok(behavior(&w).widget(&w, &args, &instance))
}

/// Runs one registered widget callback with its parameters: `None` when the callback is
/// not callable, else what it echoed.
pub type WidgetInvoker<'a, C> =
    dyn FnMut(&mut C, &mut WidgetRegistry, &Value, &[Value]) -> Option<Vec<u8>> + 'a;

/// `dynamic_sidebar( $index )` on the front end: the return value and the output.
pub fn dynamic_sidebar<C: EscapeContext>(
    ctx: &mut C,
    registry: &mut WidgetRegistry,
    index: &Value,
    invoke: &mut WidgetInvoker<'_, C>,
) -> Result<(Value, Vec<u8>), WidgetRuntimeError> {
    let index: Value = match index {
        Value::Int(n) => Value::String(format!("sidebar-{n}").into_bytes()),
        other => {
            let slug = sanitize_title::<C, ()>(ctx, &other.to_string_bytes(), b"")
                .map_err(|_| WidgetRuntimeError::Unsupported("sanitize_title"))?;
            let mut found = Value::String(slug.clone());
            let sidebars: Vec<(Key, Value)> = registry
                .sidebars
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            for (k, sidebar) in sidebars {
                let name = match &sidebar {
                    Value::Array(s) => s.get_bytes(b"name").cloned().unwrap_or(Value::Null),
                    _ => Value::Null,
                };
                let name_slug = sanitize_title::<C, ()>(ctx, &name.to_string_bytes(), b"")
                    .map_err(|_| WidgetRuntimeError::Unsupported("sanitize_title"))?;
                if name_slug == slug {
                    found = match k {
                        Key::Int(n) => Value::Int(n),
                        Key::String(s) => Value::String(s),
                    };
                    break;
                }
            }
            found
        }
    };
    let index_key = array_key(&index);
    let sidebars_widgets = wp_get_sidebars_widgets(ctx, registry);
    let sidebar = registry.sidebars.get(&index_key).cloned();
    let list = match &sidebars_widgets {
        Value::Array(a) => a.get(&index_key).cloned(),
        _ => None,
    };
    let (Some(Value::Array(sidebar)), Some(Value::Array(list))) =
        (sidebar.filter(truthy), list.filter(truthy))
    else {
        do_action(
            ctx,
            "dynamic_sidebar_before",
            &[index.clone(), Value::Bool(false)],
        );
        do_action(
            ctx,
            "dynamic_sidebar_after",
            &[index.clone(), Value::Bool(false)],
        );
        let has = apply_filters(
            ctx,
            "dynamic_sidebar_has_widgets",
            Value::Bool(false),
            &[index],
        );
        return Ok((has, Vec::new()));
    };
    let mut sidebar = sidebar;
    let get =
        |s: &PhpArray, name: &str| s.get_bytes(name.as_bytes()).cloned().unwrap_or(Value::Null);
    let before_sidebar = sprintf_strings(
        &get(&sidebar, "before_sidebar").to_string_bytes(),
        &[get(&sidebar, "id"), get(&sidebar, "class")],
    )?;
    sidebar.insert(key("before_sidebar"), Value::String(before_sidebar.clone()));
    do_action(
        ctx,
        "dynamic_sidebar_before",
        &[index.clone(), Value::Bool(true)],
    );
    let mut out = Vec::new();
    if truthy(&Value::String(before_sidebar)) {
        out.extend(get(&sidebar, "before_sidebar").to_string_bytes());
    }
    let mut did_one = false;
    for (_, id) in list.iter() {
        let id_key = array_key(id);
        let Some(Value::Array(widget)) = registry.widgets.get(&id_key).cloned() else {
            continue;
        };
        let mut first = sidebar.clone();
        first.insert(key("widget_id"), id.clone());
        first.insert(key("widget_name"), get(&widget, "name"));
        let mut classname = Vec::new();
        let names = match get(&widget, "classname") {
            Value::Array(a) => a.iter().map(|(_, v)| v.clone()).collect(),
            Value::Object { properties, .. } => properties.iter().map(|(_, v)| v.clone()).collect(),
            Value::Null => Vec::new(),
            other => vec![other],
        };
        for cn in names {
            match cn {
                Value::String(s) => {
                    classname.push(b'_');
                    classname.extend(s);
                }
                Value::Object { class, .. } => {
                    classname.push(b'_');
                    classname.extend(class.as_bytes());
                }
                _ => {}
            }
        }
        let start = classname
            .iter()
            .position(|b| *b != b'_')
            .unwrap_or(classname.len());
        let classname = classname[start..].to_vec();
        let id_text: Vec<u8> = id
            .to_string_bytes()
            .into_iter()
            .map(|b| if b == b'\\' { b'_' } else { b })
            .collect();
        let before = sprintf_strings(
            &get(&first, "before_widget").to_string_bytes(),
            &[Value::String(id_text), Value::String(classname)],
        )?;
        first.insert(key("before_widget"), Value::String(before));
        let mut params = vec![Value::Array(first)];
        match get(&widget, "params") {
            Value::Array(p) => params.extend(p.iter().map(|(_, v)| v.clone())),
            Value::Null => {}
            other => params.push(other),
        }
        let mut list_value = PhpArray::new();
        for (i, p) in params.into_iter().enumerate() {
            list_value.insert(Key::Int(i as i64), p);
        }
        let filtered = apply_filters(ctx, "dynamic_sidebar_params", Value::Array(list_value), &[]);
        let params: Vec<Value> = match filtered {
            Value::Array(p) => p.iter().map(|(_, v)| v.clone()).collect(),
            _ => {
                return Err(WidgetRuntimeError::Unsupported(
                    "non-array dynamic_sidebar_params",
                ));
            }
        };
        let callback = get(&widget, "callback");
        do_action(ctx, "dynamic_sidebar", &[Value::Array(widget)]);
        if let Some(output) = invoke(ctx, registry, &callback, &params) {
            out.extend(output);
            did_one = true;
        }
    }
    let after = get(&sidebar, "after_sidebar");
    if truthy(&after) {
        out.extend(after.to_string_bytes());
    }
    do_action(
        ctx,
        "dynamic_sidebar_after",
        &[index.clone(), Value::Bool(true)],
    );
    let has = apply_filters(
        ctx,
        "dynamic_sidebar_has_widgets",
        Value::Bool(did_one),
        &[index],
    );
    Ok((has, out))
}
