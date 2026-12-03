//! Port of deprecated `wp_atom_server` (`wp-includes/pluggable-deprecated.php`).

use wprs_php::Value;

use crate::{HookContext, do_action};

/// Deprecated Atom Publishing Protocol stub (`wp-includes/pluggable-deprecated.php`).
#[derive(Debug, Clone, Default)]
pub struct WpAtomServer;

impl WpAtomServer {
    pub fn new() -> Self {
        Self
    }

    /// `wp_atom_server::__call( $name, $arguments )`
    pub fn call<C: HookContext>(&self, ctx: &mut C, name: &str) {
        do_action(
            ctx,
            "deprecated_function_run",
            &[
                Value::String(format!("wp_atom_server::{name}").into_bytes()),
                Value::String(b"the Atom Publishing Protocol plugin".to_vec()),
                Value::String(b"3.5.0".to_vec()),
            ],
        );
    }

    /// `wp_atom_server::__callStatic( $name, $arguments )`
    pub fn call_static<C: HookContext>(ctx: &mut C, name: &str) {
        do_action(
            ctx,
            "deprecated_function_run",
            &[
                Value::String(format!("wp_atom_server::{name}").into_bytes()),
                Value::String(b"the Atom Publishing Protocol plugin".to_vec()),
                Value::String(b"3.5.0".to_vec()),
            ],
        );
    }
}
