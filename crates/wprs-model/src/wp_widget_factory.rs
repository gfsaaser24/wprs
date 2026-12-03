//! `WP_Widget_Factory` from pinned wp-includes/class-wp-widget-factory.php. Widget
//! objects are shared handles; an object is keyed by `spl_object_id:<id>` where the id
//! is supplied by the caller (PHP's `spl_object_id()`), a class name by itself.

use crate::widget_class::WpWidget;
use crate::widgets_api::{WidgetRegistry, get_widget_id_base};
use std::cell::RefCell;
use std::rc::Rc;
use wprs_formatting::escaping::EscapeContext;
use wprs_php::{Key, Value};

pub type WidgetHandle = Rc<RefCell<WpWidget>>;

const INSTANCE_KEY_PREFIX: &str = "spl_object_id:";

/// An action the constructor adds: hook, priority, method.
pub type FactoryAction = (&'static str, i64, &'static str);

pub struct WidgetFactory {
    /// `$widgets`, in insertion order.
    pub widgets: Vec<(Key, WidgetHandle)>,
    /// What `__construct` hooked: `add_action( 'widgets_init', array( $this, '_register_widgets' ), 100 )`.
    pub actions: Vec<FactoryAction>,
}

fn instance_key(object_id: u64) -> Key {
    Key::from_bytes(format!("{INSTANCE_KEY_PREFIX}{object_id}").into_bytes())
}

fn class_key(name: &[u8]) -> Key {
    Key::from_bytes(name.to_vec())
}

impl WidgetFactory {
    /// `__construct()`.
    pub fn new() -> Self {
        Self {
            widgets: Vec::new(),
            actions: vec![("widgets_init", 100, "_register_widgets")],
        }
    }

    fn put(&mut self, key: Key, widget: WidgetHandle) {
        match self.widgets.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = widget,
            None => self.widgets.push((key, widget)),
        }
    }

    fn remove(&mut self, key: &Key) {
        self.widgets.retain(|(k, _)| k != key);
    }

    /// `register( $widget )` with a `WP_Widget` object.
    pub fn register_object(&mut self, widget: &WidgetHandle, object_id: u64) {
        self.put(instance_key(object_id), Rc::clone(widget));
    }

    /// `register( $widget )` with a class name: `new $widget()`.
    pub fn register_class(&mut self, class: &[u8], instance: WidgetHandle) {
        self.put(class_key(class), instance);
    }

    /// `unregister( $widget )` with a `WP_Widget` object.
    pub fn unregister_object(&mut self, object_id: u64) {
        self.remove(&instance_key(object_id));
    }

    /// `unregister( $widget )` with a class name.
    pub fn unregister_class(&mut self, class: &[u8]) {
        self.remove(&class_key(class));
    }

    /// `_register_widgets()`.
    pub fn register_widgets<C: EscapeContext>(
        &mut self,
        ctx: &mut C,
        registry: &mut WidgetRegistry,
    ) {
        let keys: Vec<Key> = self.widgets.iter().map(|(k, _)| k.clone()).collect();
        let registered: Vec<Vec<u8>> = registry
            .widgets
            .iter()
            .map(|(k, _)| {
                let id = match k {
                    Key::Int(n) => n.to_string().into_bytes(),
                    Key::String(s) => s.clone(),
                };
                get_widget_id_base(&id)
            })
            .collect();
        for key in keys {
            let Some((_, widget)) = self.widgets.iter().find(|(k, _)| *k == key).cloned() else {
                continue;
            };
            let id_base = widget.borrow().id_base.clone();
            if registered.contains(&id_base) {
                self.remove(&key);
                continue;
            }
            widget.borrow_mut().register(ctx, registry);
        }
    }

    /// `get_widget_key( $id_base )`: the key, or `''`.
    pub fn get_widget_key(&self, id_base: &Value) -> Vec<u8> {
        let Value::String(wanted) = id_base else {
            return Vec::new();
        };
        for (key, widget) in &self.widgets {
            if widget.borrow().id_base == *wanted {
                return match key {
                    Key::Int(n) => n.to_string().into_bytes(),
                    Key::String(s) => s.clone(),
                };
            }
        }
        Vec::new()
    }

    /// `get_widget_object( $id_base )`.
    pub fn get_widget_object(&self, id_base: &Value) -> Option<WidgetHandle> {
        let key = self.get_widget_key(id_base);
        if key.is_empty() {
            return None;
        }
        let key = Key::from_bytes(key);
        self.widgets
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, w)| Rc::clone(w))
    }
}

impl Default for WidgetFactory {
    fn default() -> Self {
        Self::new()
    }
}
