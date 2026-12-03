//! `wp-admin/includes/noop.php` — noop stubs for `load-scripts.php` and `load-styles.php`.
//!
//! Ported verbatim from pinned WordPress 7.1.4.

use wprs_php::Value;

pub fn noop_translate() -> Value {
    Value::Null
}

pub fn noop_x() -> Value {
    Value::Null
}

pub fn noop_add_filter() -> Value {
    Value::Null
}

pub fn noop_has_filter() -> bool {
    false
}

pub fn noop_esc_attr() -> Value {
    Value::Null
}

pub fn noop_apply_filters() -> Value {
    Value::Null
}

pub fn noop_get_option() -> Value {
    Value::Null
}

pub fn noop_is_lighttpd_before_150() -> Value {
    Value::Null
}

pub fn noop_add_action() -> Value {
    Value::Null
}

pub fn noop_did_action() -> Value {
    Value::Null
}

pub fn noop_do_action_ref_array() -> Value {
    Value::Null
}

pub fn noop_get_bloginfo() -> Value {
    Value::Null
}

pub fn noop_is_admin() -> bool {
    true
}

pub fn noop_site_url() -> Value {
    Value::Null
}

pub fn noop_admin_url() -> Value {
    Value::Null
}

pub fn noop_home_url() -> Value {
    Value::Null
}

pub fn noop_includes_url() -> Value {
    Value::Null
}

pub fn noop_wp_guess_url() -> Value {
    Value::Null
}

/// `wp-admin/includes/noop.php::get_file()`.
pub fn get_file(path: &str) -> String {
    let Ok(real) = std::fs::canonicalize(path) else {
        return String::new();
    };
    if !real.is_file() {
        return String::new();
    }
    std::fs::read_to_string(real).unwrap_or_default()
}
