//! Port of `WP_Error` (`wp-includes/class-wp-error.php`).

use std::collections::BTreeMap;
use wprs_php::Value;

use crate::{HookContext, do_action};

/// Rust port of `WP_Error` with insertion-ordered error codes and `additional_data` stack.
#[derive(Debug, Clone, Default)]
pub struct WpErrorObj {
    order: Vec<String>,
    pub errors: BTreeMap<String, Vec<String>>,
    pub error_data: BTreeMap<String, Value>,
    additional_data: BTreeMap<String, Vec<Value>>,
}

impl WpErrorObj {
    /// `WP_Error::__construct( $code = '', $message = '', $data = '' )`
    pub fn new<C: HookContext>(ctx: &mut C, code: &str, message: &str, data: Value) -> Self {
        let mut obj = Self::default();
        if !code.is_empty() && code != "0" {
            obj.add(ctx, code, message, data);
        }
        obj
    }

    /// `WP_Error::has_errors()`
    pub fn has_errors(&self) -> bool {
        !self.errors.is_empty()
    }

    /// `WP_Error::get_error_codes()`
    pub fn get_error_codes(&self) -> Vec<String> {
        if !self.has_errors() {
            return Vec::new();
        }
        self.order.clone()
    }

    /// `WP_Error::get_error_code()`
    pub fn get_error_code(&self) -> String {
        self.order.first().cloned().unwrap_or_default()
    }

    /// `WP_Error::get_error_messages( $code = '' )`
    pub fn get_error_messages(&self, code: &str) -> Vec<String> {
        if code.is_empty() || code == "0" {
            let mut all = Vec::new();
            for c in &self.order {
                if let Some(msgs) = self.errors.get(c) {
                    all.extend(msgs.iter().cloned());
                }
            }
            return all;
        }
        self.errors.get(code).cloned().unwrap_or_default()
    }

    /// `WP_Error::get_error_message( $code = '' )`
    pub fn get_error_message(&self, code: &str) -> String {
        let target = if code.is_empty() || code == "0" {
            self.get_error_code()
        } else {
            code.to_string()
        };
        self.get_error_messages(&target)
            .into_iter()
            .next()
            .unwrap_or_default()
    }

    /// `WP_Error::get_error_data( $code = '' )`
    pub fn get_error_data(&self, code: &str) -> Option<Value> {
        let target = if code.is_empty() || code == "0" {
            self.get_error_code()
        } else {
            code.to_string()
        };
        self.error_data.get(&target).cloned()
    }

    /// `WP_Error::add( $code, $message, $data = '' )`
    pub fn add<C: HookContext>(&mut self, ctx: &mut C, code: &str, message: &str, data: Value) {
        if !self.errors.contains_key(code) {
            self.order.push(code.to_string());
        }
        self.errors
            .entry(code.to_string())
            .or_default()
            .push(message.to_string());

        let is_empty = match &data {
            Value::Null => true,
            Value::Bool(b) => !*b,
            Value::Int(i) => *i == 0,
            Value::Float(f) => *f == 0.0,
            Value::String(s) => s.is_empty() || s == b"0",
            Value::Array(a) => a.is_empty(),
            Value::Object { .. } => false,
        };
        if !is_empty {
            self.add_data(data.clone(), code);
        }

        do_action(
            ctx,
            "wp_error_added",
            &[
                Value::String(code.as_bytes().to_vec()),
                Value::String(message.as_bytes().to_vec()),
                data,
                Value::Null,
            ],
        );
    }

    /// `WP_Error::add_data( $data, $code = '' )`
    pub fn add_data(&mut self, data: Value, code: &str) {
        let target = if code.is_empty() || code == "0" {
            self.get_error_code()
        } else {
            code.to_string()
        };
        if let Some(prev) = self.error_data.remove(&target) {
            self.additional_data
                .entry(target.clone())
                .or_default()
                .push(prev);
        }
        self.error_data.insert(target, data);
    }

    /// `WP_Error::get_all_error_data( $code = '' )`
    pub fn get_all_error_data(&self, code: &str) -> Vec<Value> {
        let target = if code.is_empty() || code == "0" {
            self.get_error_code()
        } else {
            code.to_string()
        };
        let mut out = self
            .additional_data
            .get(&target)
            .cloned()
            .unwrap_or_default();
        if let Some(cur) = self.error_data.get(&target) {
            out.push(cur.clone());
        }
        out
    }

    /// `WP_Error::remove( $code )`
    pub fn remove(&mut self, code: &str) {
        self.order.retain(|c| c != code);
        self.errors.remove(code);
        self.error_data.remove(code);
        self.additional_data.remove(code);
    }

    /// `WP_Error::merge_from( WP_Error $error )`
    pub fn merge_from<C: HookContext>(&mut self, ctx: &mut C, error: &WpErrorObj) {
        Self::copy_errors(ctx, error, self);
    }

    /// `WP_Error::export_to( WP_Error $error )`
    pub fn export_to<C: HookContext>(&self, ctx: &mut C, error: &mut WpErrorObj) {
        Self::copy_errors(ctx, self, error);
    }

    /// `WP_Error::copy_errors( WP_Error $from, WP_Error $to )`
    pub fn copy_errors<C: HookContext>(ctx: &mut C, from: &WpErrorObj, to: &mut WpErrorObj) {
        for code in from.get_error_codes() {
            for msg in from.get_error_messages(&code) {
                to.add(ctx, &code, &msg, Value::String(Vec::new()));
            }
            for data in from.get_all_error_data(&code) {
                to.add_data(data, &code);
            }
        }
    }
}
