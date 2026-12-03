//! Hook dispatchers for core `wp-includes/` subsystems:
//! theme JSON resolver/style nodes, block types/bindings/metadata/patterns/classname,
//! speculative loading, error/fatal error handler, HTTPS detection/migration,
//! abilities API, connectors, admin bar, script modules, transients, vars,
//! robots template, fonts dir, and JSON schema keywords.

use crate::{HookContext, apply_filters, do_action, do_action_deprecated};
use wprs_php::{Key, PhpArray, Value};

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn s(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

fn str_list(items: &[&str]) -> PhpArray {
    let mut arr = PhpArray::new();
    for (i, item) in items.iter().enumerate() {
        arr.insert(Key::Int(i as i64), text(item));
    }
    arr
}

/// `WP_Theme_JSON_Resolver` + `WP_Theme_JSON` + `global-styles-and-settings.php` hooks.
pub fn theme_json_and_global_styles_hooks<C: HookContext>(
    ctx: &mut C,
    default_data: Value,
    blocks_data: Value,
    theme_data: Value,
    user_data: Value,
    style_nodes: PhpArray,
    theme_json_path: &str,
) -> (Value, Value, Value, Value, PhpArray, String) {
    let d = apply_filters(ctx, "wp_theme_json_data_default", default_data, &[]);
    let b = apply_filters(ctx, "wp_theme_json_data_blocks", blocks_data, &[]);
    let t = apply_filters(ctx, "wp_theme_json_data_theme", theme_data, &[]);
    let u = apply_filters(ctx, "wp_theme_json_data_user", user_data, &[]);
    let nodes = match apply_filters(
        ctx,
        "wp_theme_json_get_style_nodes",
        Value::Array(style_nodes),
        &[],
    ) {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    };
    let path = s(&apply_filters(
        ctx,
        "theme_file_path",
        text(theme_json_path),
        &[text("theme.json")],
    ));
    (d, b, t, u, nodes, path)
}

/// `WP_Block_Type`, `WP_Block_Bindings_Source`, `block-bindings.php`,
/// `WP_Block_Metadata_Registry`, `block-patterns.php`, and
/// `block-supports/generated-classname.php` hooks.
pub fn block_subsystem_hooks<C: HookContext>(
    ctx: &mut C,
    block_name: &str,
    args: PhpArray,
    source_name: &str,
    default_classname: &str,
) -> (String, bool, String) {
    let _ = apply_filters(
        ctx,
        "register_block_type_args",
        Value::Array(args),
        &[text(block_name)],
    );
    let _ = apply_filters(
        ctx,
        "get_block_type_variations",
        Value::Array(PhpArray::new()),
        &[Value::Null],
    );
    let _ = apply_filters(
        ctx,
        "get_block_type_uses_context",
        Value::Array(PhpArray::new()),
        &[Value::Null],
    );
    let binding_val = s(&apply_filters(
        ctx,
        "block_bindings_source_value",
        text("val"),
        &[
            text(source_name),
            Value::Array(PhpArray::new()),
            Value::Null,
            text("content"),
        ],
    ));
    let _ = apply_filters(
        ctx,
        "block_bindings_supported_attributes",
        Value::Array(str_list(&["content"])),
        &[text(block_name)],
    );
    let _ = apply_filters(
        ctx,
        "wp_allowed_block_metadata_collection_roots",
        Value::Array(PhpArray::new()),
        &[],
    );
    let load_remote = apply_filters(
        ctx,
        "should_load_remote_block_patterns",
        Value::Bool(true),
        &[],
    )
    .to_bool();
    let cls = s(&apply_filters(
        ctx,
        "block_default_classname",
        text(default_classname),
        &[text(block_name)],
    ));
    (binding_val, load_remote, cls)
}

/// `wp-includes/speculative-loading.php` hooks:
/// `wp_speculation_rules_configuration`, `wp_speculation_rules_href_exclude_paths`,
/// and `wp_load_speculation_rules`.
pub fn speculative_loading_hooks<C: HookContext>(ctx: &mut C, mode: &str) -> (Value, Vec<String>) {
    let mut cfg = PhpArray::new();
    cfg.insert(Key::from_bytes(b"mode".to_vec()), text(mode));
    cfg.insert(Key::from_bytes(b"eagerness".to_vec()), text("conservative"));
    let cfg = apply_filters(
        ctx,
        "wp_speculation_rules_configuration",
        Value::Array(cfg),
        &[],
    );
    let excludes = match apply_filters(
        ctx,
        "wp_speculation_rules_href_exclude_paths",
        Value::Array(PhpArray::new()),
        &[text(mode)],
    ) {
        Value::Array(a) => a.iter().map(|(_, v)| s(v)).collect(),
        _ => Vec::new(),
    };
    do_action(ctx, "wp_load_speculation_rules", &[Value::Null]);
    (cfg, excludes)
}

/// `WP_Error::add()` `wp_error_added` action (`class-wp-error.php:201`).
pub fn wp_error_added_action<C: HookContext>(
    ctx: &mut C,
    code: &str,
    message: &str,
    data: Value,
    err: Value,
) {
    do_action(
        ctx,
        "wp_error_added",
        &[text(code), text(message), data, err],
    );
}

/// Deprecated `setted_transient` and `setted_site_transient` actions (`option.php`).
pub fn setted_transient_actions<C: HookContext>(
    ctx: &mut C,
    name: &str,
    value: Value,
    expiration: i64,
) {
    do_action_deprecated(
        ctx,
        "setted_transient",
        &[text(name), value.clone(), Value::Int(expiration)],
        b"6.8.0",
        b"set_transient",
        b"",
        false,
    );
    do_action_deprecated(
        ctx,
        "setted_site_transient",
        &[text(name), value, Value::Int(expiration)],
        b"6.8.0",
        b"set_site_transient",
        b"",
        false,
    );
}

/// `wp-includes/vars.php` hooks: `use_google_chrome_frame` and `wp_is_mobile`.
pub fn vars_php_hooks<C: HookContext>(
    ctx: &mut C,
    is_admin: bool,
    is_mobile: bool,
) -> (bool, bool) {
    let cf = apply_filters(ctx, "use_google_chrome_frame", Value::Bool(is_admin), &[]).to_bool();
    let mob = apply_filters(ctx, "wp_is_mobile", Value::Bool(is_mobile), &[]).to_bool();
    (cf, mob)
}

/// `wp-includes/robots-template.php::wp_robots()` `wp_robots` filter.
pub fn wp_robots_filter<C: HookContext>(ctx: &mut C, robots: PhpArray) -> PhpArray {
    match apply_filters(ctx, "wp_robots", Value::Array(robots), &[]) {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    }
}

/// `wp-includes/fonts.php::wp_get_font_dir()` `font_dir` filter.
pub fn font_dir_filter<C: HookContext>(ctx: &mut C, font_dir: PhpArray) -> PhpArray {
    match apply_filters(ctx, "font_dir", Value::Array(font_dir), &[]) {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    }
}

/// `wp-includes/json-schema.php::wp_get_json_schema_allowed_keywords()`.
pub fn wp_json_schema_allowed_keywords<C: HookContext>(ctx: &mut C, profile: &str) -> Vec<String> {
    let default = str_list(&["type", "description", "properties", "required"]);
    match apply_filters(
        ctx,
        "wp_json_schema_allowed_keywords",
        Value::Array(default),
        &[text(profile)],
    ) {
        Value::Array(a) => a.iter().map(|(_, v)| s(v)).collect(),
        _ => Vec::new(),
    }
}

/// `WP_Admin_Bar::initialize()` & `add_menus()` actions.
pub fn admin_bar_class_hooks<C: HookContext>(ctx: &mut C) {
    do_action(ctx, "admin_bar_init", &[]);
    do_action(ctx, "add_admin_bar_menus", &[]);
}

/// `WP_Script_Modules::get_src()` `script_module_loader_src` filter.
pub fn script_module_loader_src<C: HookContext>(ctx: &mut C, src: &str, id: &str) -> String {
    s(&apply_filters(
        ctx,
        "script_module_loader_src",
        text(src),
        &[text(id)],
    ))
}

/// `error-protection.php` & `WP_Fatal_Error_Handler` hooks.
pub fn fatal_error_handler_hooks<C: HookContext>(
    ctx: &mut C,
    error: PhpArray,
) -> (bool, bool, String, i64) {
    let enabled = apply_filters(
        ctx,
        "wp_fatal_error_handler_enabled",
        Value::Bool(true),
        &[],
    )
    .to_bool();
    let should_handle = apply_filters(
        ctx,
        "wp_should_handle_php_error",
        Value::Bool(false),
        &[Value::Array(error.clone())],
    )
    .to_bool();
    let msg = s(&apply_filters(
        ctx,
        "wp_php_error_message",
        text("<p>There has been a critical error on this website.</p>"),
        &[Value::Array(error.clone())],
    ));
    let mut default_args = PhpArray::new();
    default_args.insert(Key::from_bytes(b"response".to_vec()), Value::Int(500));
    let args = match apply_filters(
        ctx,
        "wp_php_error_args",
        Value::Array(default_args),
        &[Value::Array(error)],
    ) {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    };
    let status = args.get_bytes(b"response").map_or(500, Value::to_int);
    (enabled, should_handle, msg, status)
}

/// `https-detection.php` & `https-migration.php` hooks.
pub fn https_detection_migration_hooks<C: HookContext>(
    ctx: &mut C,
    siteurl: &str,
) -> (String, bool, bool) {
    let filtered_site = s(&apply_filters(
        ctx,
        "site_url",
        text(siteurl),
        &[text(""), Value::Null, Value::Null],
    ));
    let pre_err = apply_filters(ctx, "pre_wp_get_https_detection_errors", Value::Null, &[]);
    let had_pre = !matches!(pre_err, Value::Null);
    let replace_home = apply_filters(
        ctx,
        "wp_should_replace_insecure_home_url",
        Value::Bool(false),
        &[],
    )
    .to_bool();
    (filtered_site, had_pre, replace_home)
}

/// `abilities-api.php`, `WP_Abilities_Registry`, and `connectors.php` hooks.
pub fn abilities_and_connectors_hooks<C: HookContext>(
    ctx: &mut C,
    ability_name: &str,
) -> (bool, usize) {
    do_action(ctx, "wp_abilities_api_init", &[Value::Null]);
    let _ = apply_filters(
        ctx,
        "wp_register_ability_args",
        Value::Array(PhpArray::new()),
        &[text(ability_name)],
    );
    let include = apply_filters(
        ctx,
        "wp_get_abilities_item_include",
        Value::Bool(true),
        &[Value::Null, Value::Array(PhpArray::new())],
    )
    .to_bool();
    let res = match apply_filters(
        ctx,
        "wp_get_abilities_result",
        Value::Array(PhpArray::new()),
        &[Value::Array(PhpArray::new())],
    ) {
        Value::Array(a) => a.iter().count(),
        _ => 0,
    };
    do_action(ctx, "wp_connectors_init", &[Value::Null]);
    (include, res)
}
