//! Hook-dispatching ports of `wp-includes/load.php` runtime helpers.
//!
//! Matches WordPress 7.1.4 `wp-includes/load.php` behaviour and hook names.

use crate::{HookContext, apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

#[derive(Debug, Default)]
struct LoadFlags {
    installing: bool,
    ext_object_cache: bool,
}

fn to_php_array(value: Value) -> PhpArray {
    match value {
        Value::Array(a) => a,
        Value::Null => PhpArray::new(),
        other => {
            let mut a = PhpArray::new();
            a.insert(Key::Int(0), other);
            a
        }
    }
}

/// `wp-includes/load.php::wp_doing_ajax()`.
pub fn wp_doing_ajax<C: HookContext>(ctx: &mut C, defined_doing_ajax: bool) -> bool {
    apply_filters(ctx, "wp_doing_ajax", Value::Bool(defined_doing_ajax), &[]).to_bool()
}

/// `wp-includes/load.php::wp_using_themes()`.
pub fn wp_using_themes<C: HookContext>(ctx: &mut C, defined_use_themes: bool) -> bool {
    apply_filters(ctx, "wp_using_themes", Value::Bool(defined_use_themes), &[]).to_bool()
}

/// `wp-includes/load.php::wp_doing_cron()`.
pub fn wp_doing_cron<C: HookContext>(ctx: &mut C, defined_doing_cron: bool) -> bool {
    apply_filters(ctx, "wp_doing_cron", Value::Bool(defined_doing_cron), &[]).to_bool()
}

/// `wp-includes/load.php::is_wp_error( $thing )`.
pub fn is_wp_error<C: HookContext>(ctx: &mut C, thing: &Value, is_error_instance: bool) -> bool {
    if is_error_instance {
        do_action(ctx, "is_wp_error_instance", std::slice::from_ref(thing));
    }
    is_error_instance
}

const DEFAULT_PROTECTED_AJAX_ACTIONS: &[&str] = &[
    "edit-theme-plugin-file",
    "heartbeat",
    "install-plugin",
    "install-theme",
    "search-plugins",
    "search-install-plugins",
    "update-plugin",
    "update-theme",
    "activate-plugin",
];

/// `wp-includes/load.php::is_protected_ajax_action()`.
pub fn is_protected_ajax_action<C: HookContext>(
    ctx: &mut C,
    defined_doing_ajax: bool,
    request_action: Option<&str>,
) -> bool {
    if !wp_doing_ajax(ctx, defined_doing_ajax) {
        return false;
    }
    let Some(action) = request_action else {
        return false;
    };
    let mut actions = PhpArray::new();
    for (i, name) in DEFAULT_PROTECTED_AJAX_ACTIONS.iter().enumerate() {
        actions.insert(Key::Int(i as i64), Value::String(name.as_bytes().to_vec()));
    }
    let filtered = to_php_array(apply_filters(
        ctx,
        "wp_protected_ajax_actions",
        Value::Array(actions),
        &[],
    ));
    let needle = Value::String(action.as_bytes().to_vec());
    filtered.iter().any(|(_, v)| *v == needle)
}

/// `wp-includes/load.php::is_protected_endpoint()`.
pub fn is_protected_endpoint<C: HookContext>(
    ctx: &mut C,
    pagenow: Option<&str>,
    in_admin: bool,
    defined_doing_ajax: bool,
    request_action: Option<&str>,
) -> bool {
    if pagenow == Some("wp-login.php") {
        return true;
    }
    if in_admin && !wp_doing_ajax(ctx, defined_doing_ajax) {
        return true;
    }
    if is_protected_ajax_action(ctx, defined_doing_ajax, request_action) {
        return true;
    }
    apply_filters(ctx, "is_protected_endpoint", Value::Bool(false), &[]).to_bool()
}

/// `wp-includes/load.php::wp_is_site_protected_by_basic_auth( $context = '' )`.
pub fn wp_is_site_protected_by_basic_auth<C: HookContext>(
    ctx: &mut C,
    context: &str,
    pagenow: Option<&str>,
    in_admin: bool,
    php_auth_user: Option<&str>,
    php_auth_pw: Option<&str>,
) -> bool {
    let resolved = if context.is_empty() {
        if pagenow == Some("wp-login.php") {
            "login"
        } else if in_admin {
            "admin"
        } else {
            "front"
        }
    } else {
        context
    };
    let non_empty = |v: Option<&str>| v.is_some_and(|s| !s.is_empty() && s != "0");
    let is_protected = non_empty(php_auth_user) || non_empty(php_auth_pw);
    apply_filters(
        ctx,
        "wp_is_site_protected_by_basic_auth",
        Value::Bool(is_protected),
        &[Value::String(resolved.as_bytes().to_vec())],
    )
    .to_bool()
}

/// `wp-includes/load.php::wp_debug_mode()` check gate (`enable_wp_debug_mode_checks`).
pub fn wp_debug_mode_checks_enabled<C: HookContext>(ctx: &mut C) -> bool {
    apply_filters(ctx, "enable_wp_debug_mode_checks", Value::Bool(true), &[]).to_bool()
}

/// `wp-includes/load.php::wp_is_maintenance_mode()`.
pub fn wp_is_maintenance_mode<C: HookContext>(
    ctx: &mut C,
    upgrading: Option<i64>,
    now: i64,
    installing: bool,
) -> bool {
    let Some(ts) = upgrading else {
        return false;
    };
    if installing || (now - ts) >= 600 {
        return false;
    }
    apply_filters(
        ctx,
        "enable_maintenance_mode",
        Value::Bool(true),
        &[Value::Int(ts)],
    )
    .to_bool()
}

/// `wp-includes/load.php::shutdown_action_hook()`.
pub fn shutdown_action_hook<C: HookContext>(ctx: &mut C) {
    do_action(ctx, "shutdown", &[]);
}

/// `wp-includes/load.php::is_multisite()` (single-site port).
pub fn is_multisite() -> bool {
    false
}

/// `wp-includes/load.php::get_current_blog_id()` (single-site port).
pub fn get_current_blog_id() -> i64 {
    1
}

/// `wp-includes/load.php::get_current_network_id()` (single-site port).
pub fn get_current_network_id() -> i64 {
    1
}

/// `wp-includes/load.php::is_admin()`.
pub fn is_admin(in_admin: bool) -> bool {
    in_admin
}

/// `wp-includes/load.php::is_blog_admin()`.
pub fn is_blog_admin(in_blog_admin: bool) -> bool {
    in_blog_admin
}

/// `wp-includes/load.php::is_network_admin()`.
pub fn is_network_admin(in_network_admin: bool) -> bool {
    in_network_admin
}

/// `wp-includes/load.php::is_user_admin()`.
pub fn is_user_admin(in_user_admin: bool) -> bool {
    in_user_admin
}

/// `wp-includes/load.php::wp_is_recovery_mode()`.
pub fn wp_is_recovery_mode() -> bool {
    false
}

/// `wp-includes/load.php::wp_get_development_mode()`.
pub fn wp_get_development_mode(configured: &str) -> &'static str {
    match configured {
        "core" => "core",
        "plugin" => "plugin",
        "theme" => "theme",
        "all" => "all",
        _ => "",
    }
}

/// `wp-includes/load.php::wp_is_development_mode( $mode )`.
pub fn wp_is_development_mode(configured: &str, mode: &str) -> bool {
    let current = wp_get_development_mode(configured);
    if current.is_empty() {
        return false;
    }
    if current == "all" {
        return true;
    }
    current == mode
}

/// `wp-includes/load.php::wp_installing( $is_installing = null )`.
pub fn wp_installing(state: &mut crate::StateMap, set: Option<bool>) -> bool {
    let flags = state.get_mut::<LoadFlags>();
    match set {
        Some(next) => {
            let old = flags.installing;
            flags.installing = next;
            old
        }
        None => flags.installing,
    }
}

/// `wp-includes/load.php::wp_using_ext_object_cache( $using = null )`.
pub fn wp_using_ext_object_cache(state: &mut crate::StateMap, set: Option<bool>) -> bool {
    let flags = state.get_mut::<LoadFlags>();
    let current = flags.ext_object_cache;
    if let Some(next) = set {
        flags.ext_object_cache = next;
    }
    current
}
