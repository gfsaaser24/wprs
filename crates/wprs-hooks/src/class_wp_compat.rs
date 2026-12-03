//! Port of remaining `WP` methods (`wp-includes/class-wp.php`: `init`, `main`,
//! `register_globals`, `set_query_var`) and `WP_Widget::widget` base error
//! (`wp-includes/class-wp-widget.php`).

use std::collections::BTreeMap;
use wprs_php::Value;

use crate::{HookContext, do_action};

/// Rust model of `WP`'s `set_query_var`, `init`, `register_globals`, and `main`.
#[derive(Debug, Clone, Default)]
pub struct WpCompat {
    pub query_vars: BTreeMap<String, Value>,
    pub query_string: String,
    pub did_init: bool,
    pub globals: BTreeMap<String, Value>,
}

impl WpCompat {
    pub fn new() -> Self {
        Self::default()
    }

    /// `WP::set_query_var( $key, $value )`
    pub fn set_query_var(&mut self, key: impl Into<String>, value: Value) {
        self.query_vars.insert(key.into(), value);
    }

    /// `WP::init()`
    pub fn init(&mut self) {
        self.did_init = true;
    }

    /// `WP::register_globals()`
    pub fn register_globals(&mut self, is_single_or_page: bool) {
        for (k, v) in &self.query_vars {
            self.globals.insert(k.clone(), v.clone());
        }
        self.globals.insert(
            "query_string".to_string(),
            Value::String(self.query_string.as_bytes().to_vec()),
        );
        if is_single_or_page {
            self.globals.insert("more".to_string(), Value::Int(1));
            self.globals.insert("single".to_string(), Value::Int(1));
        }
    }

    /// `WP::main( $query_args = '' )`
    pub fn main<C: HookContext>(&mut self, ctx: &mut C, parsed: bool, is_single_or_page: bool) {
        self.init();
        if parsed {
            self.register_globals(is_single_or_page);
        }
        do_action(ctx, "wp", &[Value::Null]);
    }
}

/// `WP_Widget::widget( $args, $instance )` base class error string.
pub fn wp_widget_base_error() -> &'static str {
    "function WP_Widget::widget() must be overridden in a subclass."
}
