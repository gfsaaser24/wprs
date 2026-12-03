//! Port of `wp-includes/functions.wp-scripts.php`, `wp-includes/functions.wp-styles.php`,
//! `WP_Scripts::__construct`, `WP_Scripts::init`, and `WP_Styles::__construct`.

use crate::ScriptsContext;
use crate::deps::{DepsError, DepsKind, Group, WpDeps};
use std::sync::Arc;
use wprs_hooks::{Callback, do_action, do_action_ref_array, doing_it_wrong};
use wprs_php::{Key, PhpArray, Value};

/// Critical scripts that cannot be deregistered in the admin area (outside
/// `admin_enqueue_scripts`) or on `wp-login.php` (outside `login_enqueue_scripts`).
const CRITICAL_ADMIN_SCRIPTS: &[&str] = &[
    "jquery",
    "jquery-core",
    "jquery-migrate",
    "jquery-ui-core",
    "jquery-ui-accordion",
    "jquery-ui-autocomplete",
    "jquery-ui-button",
    "jquery-ui-datepicker",
    "jquery-ui-dialog",
    "jquery-ui-draggable",
    "jquery-ui-droppable",
    "jquery-ui-menu",
    "jquery-ui-mouse",
    "jquery-ui-position",
    "jquery-ui-progressbar",
    "jquery-ui-resizable",
    "jquery-ui-selectable",
    "jquery-ui-slider",
    "jquery-ui-sortable",
    "jquery-ui-spinner",
    "jquery-ui-tabs",
    "jquery-ui-tooltip",
    "jquery-ui-widget",
    "underscore",
    "backbone",
];

const ALLOWED_SCRIPT_ARGS: &[&str] = &[
    "strategy",
    "in_footer",
    "fetchpriority",
    "module_dependencies",
];

/// Global state mirroring `$GLOBALS['wp_scripts']`, `$GLOBALS['wp_styles']`,
/// `is_admin()`, and `$GLOBALS['pagenow']`.
#[derive(Debug, Default)]
pub struct AssetsGlobals {
    pub wp_scripts: Option<WpDeps>,
    pub wp_styles: Option<WpDeps>,
    pub is_admin: bool,
    pub pagenow: String,
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn php_is_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Int(i) => *i != 0,
        Value::Float(f) => *f != 0.0,
        Value::String(s) => !s.is_empty() && s.as_slice() != b"0",
        Value::Array(a) => !a.is_empty(),
        Value::Object { .. } => true,
    }
}

fn php_str_truthy(s: &str) -> bool {
    !s.is_empty() && s != "0"
}

fn php_trim_bytes(bytes: &[u8]) -> Vec<u8> {
    let is_ws = |b: &u8| matches!(b, b' ' | b'\n' | b'\r' | b'\t' | 0x0b | 0x00);
    let start = bytes.iter().position(|b| !is_ws(b)).unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|b| !is_ws(b))
        .map_or(start, |i| i + 1);
    bytes[start..end].to_vec()
}

fn find_ascii_ci(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|w| w.eq_ignore_ascii_case(needle))
}

fn rfind_ascii_ci(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .rposition(|w| w.eq_ignore_ascii_case(needle))
}

/// Equivalent to `trim( (string) preg_replace( '#<tag[^>]*>(.*)</tag>#is', '$1', $data ) )`.
fn strip_surrounding_tag(data: &[u8], open_prefix: &[u8], close_tag: &[u8]) -> Vec<u8> {
    let mut pos = 0;
    while let Some(rel) = find_ascii_ci(&data[pos..], open_prefix) {
        let open_start = pos + rel;
        let after_prefix = open_start + open_prefix.len();
        if let Some(gt_rel) = data[after_prefix..].iter().position(|&b| b == b'>') {
            let gt = after_prefix + gt_rel;
            if let Some(close_rel) = rfind_ascii_ci(&data[gt + 1..], close_tag) {
                let close_start = gt + 1 + close_rel;
                let close_end = close_start + close_tag.len();
                let mut out = Vec::with_capacity(data.len());
                out.extend_from_slice(&data[..open_start]);
                out.extend_from_slice(&data[gt + 1..close_start]);
                out.extend_from_slice(&data[close_end..]);
                return php_trim_bytes(&out);
            }
            // No closing tag after this `>`, so no later opening tag can have one either.
            break;
        }
        pos = after_prefix;
    }
    php_trim_bytes(data)
}

/// Port of `WP_Scripts::init()`.
pub fn wp_scripts_init<C: ScriptsContext>(ctx: &mut C, _deps: &mut WpDeps) {
    do_action_ref_array(ctx, "wp_default_scripts", &[]);
}

/// Port of `WP_Scripts::__construct()`.
pub fn wp_scripts_construct<C: ScriptsContext>(ctx: &mut C) -> WpDeps {
    let mut deps = WpDeps::new(DepsKind::Scripts);
    wp_scripts_init(ctx, &mut deps);
    ctx.hooks().add(
        "init",
        "WP_Scripts::init",
        0,
        Callback {
            accepted_args: 0,
            function: Arc::new(|ctx, _| {
                do_action_ref_array(ctx, "wp_default_scripts", &[]);
                Value::Null
            }),
        },
    );
    deps
}

/// Port of `WP_Styles::__construct()`.
pub fn wp_styles_construct<C: ScriptsContext>(ctx: &mut C) -> WpDeps {
    let deps = WpDeps::new(DepsKind::Styles);
    do_action_ref_array(ctx, "wp_default_styles", &[]);
    deps
}

/// Port of `wp-includes/functions.wp-scripts.php::wp_scripts()`.
pub fn wp_scripts<'a, C: ScriptsContext>(
    ctx: &mut C,
    globals: &'a mut AssetsGlobals,
) -> &'a mut WpDeps {
    if globals.wp_scripts.is_none() {
        globals.wp_scripts = Some(wp_scripts_construct(ctx));
    }
    globals.wp_scripts.as_mut().expect("wp_scripts initialized")
}

/// Port of `wp-includes/functions.wp-styles.php::wp_styles()`.
pub fn wp_styles<'a, C: ScriptsContext>(
    ctx: &mut C,
    globals: &'a mut AssetsGlobals,
) -> &'a mut WpDeps {
    if globals.wp_styles.is_none() {
        globals.wp_styles = Some(wp_styles_construct(ctx));
    }
    globals.wp_styles.as_mut().expect("wp_styles initialized")
}

/// Port of `wp-includes/functions.wp-scripts.php::_wp_scripts_maybe_doing_it_wrong()`.
pub fn wp_scripts_maybe_doing_it_wrong<C: ScriptsContext>(
    ctx: &mut C,
    function_name: &str,
    handle: &str,
) {
    let hooks = ctx.hooks();
    if hooks.did_action("init") > 0
        || hooks.did_action("wp_enqueue_scripts") > 0
        || hooks.did_action("admin_enqueue_scripts") > 0
        || hooks.did_action("login_enqueue_scripts") > 0
    {
        return;
    }

    let mut message = String::from(
        "Scripts and styles should not be registered or enqueued until the <code>wp_enqueue_scripts</code>, <code>admin_enqueue_scripts</code>, or <code>login_enqueue_scripts</code> hooks.",
    );
    if php_str_truthy(handle) {
        message.push_str(" This notice was triggered by the <code>");
        message.push_str(handle);
        message.push_str("</code> handle.");
    }

    doing_it_wrong(
        ctx,
        function_name.as_bytes(),
        message.as_bytes(),
        b"3.3.0",
        false,
    );
}

/// Port of `wp-includes/functions.wp-scripts.php::_wp_scripts_add_args_data()`.
pub fn wp_scripts_add_args_data<C: ScriptsContext>(
    ctx: &mut C,
    wp_scripts: &mut WpDeps,
    handle: &str,
    args: &PhpArray,
    caller_name: &str,
) {
    let mut unknown_keys: Vec<String> = Vec::new();
    for (k, _) in args.iter() {
        let ks = match k {
            Key::Int(i) => i.to_string(),
            Key::String(b) => String::from_utf8_lossy(b).into_owned(),
        };
        if !ALLOWED_SCRIPT_ARGS.contains(&ks.as_str()) {
            unknown_keys.push(ks);
        }
    }
    if !unknown_keys.is_empty() {
        let message = format!(
            "Unrecognized key(s) in the $args param: {}. Supported keys: {}",
            unknown_keys.join(", "),
            ALLOWED_SCRIPT_ARGS.join(", ")
        );
        doing_it_wrong(
            ctx,
            caller_name.as_bytes(),
            message.as_bytes(),
            b"7.0.0",
            false,
        );
    }

    let in_footer = args.get(&key("in_footer")).is_some_and(php_is_truthy);
    if in_footer {
        wp_scripts.add_data(handle, &text("group"), Value::Int(1));
    }
    if let Some(strategy) = args.get(&key("strategy"))
        && php_is_truthy(strategy)
    {
        wp_scripts.add_data(handle, &text("strategy"), strategy.clone());
    }
    if let Some(fetchpriority) = args.get(&key("fetchpriority"))
        && php_is_truthy(fetchpriority)
    {
        wp_scripts.add_data(handle, &text("fetchpriority"), fetchpriority.clone());
    }
    if let Some(module_deps) = args.get(&key("module_dependencies"))
        && php_is_truthy(module_deps)
    {
        wp_scripts.add_data(handle, &text("module_dependencies"), module_deps.clone());
        let is_deferred = matches!(
            args.get(&key("strategy")),
            Some(Value::String(b)) if b.as_slice() == b"defer"
        );
        if !in_footer && !is_deferred {
            let message = format!(
                "When the <code>module_dependencies</code> arg is provided, the \"{handle}\" script must either be printed in the footer (<code>in_footer</code> set to true) or use a deferred loading <code>strategy</code> (<code>defer</code>) so that the import map is printed before the script is evaluated."
            );
            doing_it_wrong(
                ctx,
                caller_name.as_bytes(),
                message.as_bytes(),
                b"7.0.0",
                false,
            );
        }
    }
}

/// Port of `wp-includes/functions.wp-scripts.php::wp_print_scripts()`.
pub fn wp_print_scripts<C: ScriptsContext>(
    ctx: &mut C,
    globals: &mut AssetsGlobals,
    handles: Value,
) -> Result<Vec<String>, DepsError> {
    do_action(ctx, "wp_print_scripts", &[]);

    let handles = match handles {
        Value::String(ref b) if b.is_empty() => Value::Bool(false),
        other => other,
    };

    wp_scripts_maybe_doing_it_wrong(ctx, "wp_print_scripts", "");

    let handles_truthy = php_is_truthy(&handles);
    if globals.wp_scripts.is_none() && !handles_truthy {
        return Ok(Vec::new());
    }

    let list = handles_to_option(&handles);
    wp_scripts(ctx, globals).do_items(ctx, list, Group::False)
}

fn handles_to_option(handles: &Value) -> Option<Vec<String>> {
    match handles {
        Value::Bool(false) => None,
        Value::Null => Some(Vec::new()),
        Value::Array(a) => Some(
            a.iter()
                .map(|(_, v)| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .collect(),
        ),
        other => Some(vec![
            String::from_utf8_lossy(&other.to_string_bytes()).into_owned(),
        ]),
    }
}

/// Port of `wp-includes/functions.wp-scripts.php::wp_add_inline_script()`.
pub fn wp_add_inline_script<C: ScriptsContext>(
    ctx: &mut C,
    globals: &mut AssetsGlobals,
    handle: &str,
    data: &[u8],
    position: &str,
) -> bool {
    wp_scripts_maybe_doing_it_wrong(ctx, "wp_add_inline_script", handle);

    let data = if find_ascii_ci(data, b"</script>").is_some() {
        doing_it_wrong(
            ctx,
            b"wp_add_inline_script",
            b"Do not pass <code>&lt;script&gt;</code> tags to <code>wp_add_inline_script()</code>.",
            b"4.5.0",
            false,
        );
        strip_surrounding_tag(data, b"<script", b"</script>")
    } else {
        data.to_vec()
    };

    wp_scripts(ctx, globals).add_inline_script(handle, Value::String(data), position)
}

/// Port of `wp-includes/functions.wp-scripts.php::wp_register_script()`.
pub fn wp_register_script<C: ScriptsContext>(
    ctx: &mut C,
    globals: &mut AssetsGlobals,
    handle: &str,
    src: Value,
    deps: Value,
    ver: Value,
    args: Value,
) -> bool {
    let args_arr = match args {
        Value::Array(a) => a,
        other => {
            let mut a = PhpArray::new();
            a.insert(key("in_footer"), Value::Bool(php_is_truthy(&other)));
            a
        }
    };

    wp_scripts_maybe_doing_it_wrong(ctx, "wp_register_script", handle);

    let scripts = wp_scripts(ctx, globals);
    let registered = scripts.add(handle, src, deps, ver, Value::Null);
    wp_scripts_add_args_data(ctx, scripts, handle, &args_arr, "wp_register_script");
    registered
}

/// Port of `wp-includes/functions.wp-scripts.php::wp_localize_script()`.
pub fn wp_localize_script<C: ScriptsContext>(
    ctx: &mut C,
    globals: &mut AssetsGlobals,
    handle: &str,
    object_name: &str,
    l10n: Value,
) -> bool {
    wp_scripts(ctx, globals).localize(handle, object_name, l10n)
}

/// Port of `wp-includes/functions.wp-scripts.php::wp_set_script_translations()`.
pub fn wp_set_script_translations<C: ScriptsContext>(
    ctx: &mut C,
    globals: &mut AssetsGlobals,
    handle: &str,
    domain: Value,
    path: Value,
) -> bool {
    let Some(scripts) = globals.wp_scripts.as_mut() else {
        wp_scripts_maybe_doing_it_wrong(ctx, "wp_set_script_translations", handle);
        return false;
    };
    scripts.set_translations(handle, domain, path)
}

/// Port of `wp-includes/functions.wp-scripts.php::wp_deregister_script()`.
pub fn wp_deregister_script<C: ScriptsContext>(
    ctx: &mut C,
    globals: &mut AssetsGlobals,
    handle: &str,
) {
    wp_scripts_maybe_doing_it_wrong(ctx, "wp_deregister_script", handle);

    let current_filter = ctx.hooks().current().map(str::to_owned);
    if ((globals.is_admin && current_filter.as_deref() != Some("admin_enqueue_scripts"))
        || (globals.pagenow == "wp-login.php"
            && current_filter.as_deref() != Some("login_enqueue_scripts")))
        && CRITICAL_ADMIN_SCRIPTS.contains(&handle)
    {
        let message = format!(
            "Do not deregister the <code>{handle}</code> script in the administration area. To target the front-end theme, use the <code>wp_enqueue_scripts</code> hook."
        );
        doing_it_wrong(
            ctx,
            b"wp_deregister_script",
            message.as_bytes(),
            b"3.6.0",
            false,
        );
        return;
    }

    wp_scripts(ctx, globals).remove(&[handle.to_string()]);
}

/// Port of `wp-includes/functions.wp-scripts.php::wp_enqueue_script()`.
pub fn wp_enqueue_script<C: ScriptsContext>(
    ctx: &mut C,
    globals: &mut AssetsGlobals,
    handle: &str,
    src: Value,
    deps: Value,
    ver: Value,
    args: Value,
) {
    wp_scripts_maybe_doing_it_wrong(ctx, "wp_enqueue_script", handle);

    let scripts = wp_scripts(ctx, globals);

    let has_src = php_is_truthy(&src);
    let has_args = php_is_truthy(&args);
    if has_src || has_args {
        let base_handle = handle.split('?').next().unwrap_or(handle);
        let args_arr = match args {
            Value::Array(a) => a,
            other => {
                let mut a = PhpArray::new();
                a.insert(key("in_footer"), Value::Bool(php_is_truthy(&other)));
                a
            }
        };

        if has_src {
            scripts.add(base_handle, src, deps, ver, Value::Null);
        }
        if !args_arr.is_empty() {
            wp_scripts_add_args_data(ctx, scripts, base_handle, &args_arr, "wp_enqueue_script");
        }
    }

    scripts.enqueue(&[handle.to_string()]);
}

/// Port of `wp-includes/functions.wp-scripts.php::wp_dequeue_script()`.
pub fn wp_dequeue_script<C: ScriptsContext>(
    ctx: &mut C,
    globals: &mut AssetsGlobals,
    handle: &str,
) {
    wp_scripts_maybe_doing_it_wrong(ctx, "wp_dequeue_script", handle);
    wp_scripts(ctx, globals).dequeue(&[handle.to_string()]);
}

/// Port of `wp-includes/functions.wp-scripts.php::wp_script_is()`.
pub fn wp_script_is<C: ScriptsContext>(
    ctx: &mut C,
    globals: &mut AssetsGlobals,
    handle: &str,
    status: &str,
) -> bool {
    wp_scripts_maybe_doing_it_wrong(ctx, "wp_script_is", handle);
    wp_scripts(ctx, globals).query(handle, status)
}

/// Port of `wp-includes/functions.wp-scripts.php::wp_script_add_data()`.
pub fn wp_script_add_data<C: ScriptsContext>(
    ctx: &mut C,
    globals: &mut AssetsGlobals,
    handle: &str,
    key_name: &Value,
    value: Value,
) -> bool {
    wp_scripts(ctx, globals).add_data(handle, key_name, value)
}

// ---------------------------------------------------------------------------
// wp-includes/functions.wp-styles.php
// ---------------------------------------------------------------------------

/// Port of `wp-includes/functions.wp-styles.php::wp_print_styles()`.
pub fn wp_print_styles<C: ScriptsContext>(
    ctx: &mut C,
    globals: &mut AssetsGlobals,
    handles: Value,
) -> Result<Vec<String>, DepsError> {
    let handles = match handles {
        Value::String(ref b) if b.is_empty() => Value::Bool(false),
        other => other,
    };

    let handles_truthy = php_is_truthy(&handles);
    if !handles_truthy {
        do_action(ctx, "wp_print_styles", &[]);
    }

    wp_scripts_maybe_doing_it_wrong(ctx, "wp_print_styles", "");

    if globals.wp_styles.is_none() && !handles_truthy {
        return Ok(Vec::new());
    }

    let list = handles_to_option(&handles);
    wp_styles(ctx, globals).do_items(ctx, list, Group::False)
}

/// Port of `wp-includes/functions.wp-styles.php::wp_add_inline_style()`.
pub fn wp_add_inline_style<C: ScriptsContext>(
    ctx: &mut C,
    globals: &mut AssetsGlobals,
    handle: &str,
    data: &[u8],
) -> bool {
    wp_scripts_maybe_doing_it_wrong(ctx, "wp_add_inline_style", handle);

    let data = if find_ascii_ci(data, b"</style>").is_some() {
        doing_it_wrong(
            ctx,
            b"wp_add_inline_style",
            b"Do not pass <code>&lt;style&gt;</code> tags to <code>wp_add_inline_style()</code>.",
            b"3.7.0",
            false,
        );
        strip_surrounding_tag(data, b"<style", b"</style>")
    } else {
        data.to_vec()
    };

    wp_styles(ctx, globals).add_inline_style(handle, Value::String(data))
}

/// Port of `wp-includes/functions.wp-styles.php::wp_register_style()`.
pub fn wp_register_style<C: ScriptsContext>(
    ctx: &mut C,
    globals: &mut AssetsGlobals,
    handle: &str,
    src: Value,
    deps: Value,
    ver: Value,
    media: Value,
) -> bool {
    wp_scripts_maybe_doing_it_wrong(ctx, "wp_register_style", handle);
    wp_styles(ctx, globals).add(handle, src, deps, ver, media)
}

/// Port of `wp-includes/functions.wp-styles.php::wp_deregister_style()`.
pub fn wp_deregister_style<C: ScriptsContext>(
    ctx: &mut C,
    globals: &mut AssetsGlobals,
    handle: &str,
) {
    wp_scripts_maybe_doing_it_wrong(ctx, "wp_deregister_style", handle);
    wp_styles(ctx, globals).remove(&[handle.to_string()]);
}

/// Port of `wp-includes/functions.wp-styles.php::wp_enqueue_style()`.
pub fn wp_enqueue_style<C: ScriptsContext>(
    ctx: &mut C,
    globals: &mut AssetsGlobals,
    handle: &str,
    src: Value,
    deps: Value,
    ver: Value,
    media: Value,
) {
    wp_scripts_maybe_doing_it_wrong(ctx, "wp_enqueue_style", handle);

    let styles = wp_styles(ctx, globals);
    if php_is_truthy(&src) {
        let base_handle = handle.split('?').next().unwrap_or(handle);
        styles.add(base_handle, src, deps, ver, media);
    }
    styles.enqueue(&[handle.to_string()]);
}

/// Port of `wp-includes/functions.wp-styles.php::wp_dequeue_style()`.
pub fn wp_dequeue_style<C: ScriptsContext>(ctx: &mut C, globals: &mut AssetsGlobals, handle: &str) {
    wp_scripts_maybe_doing_it_wrong(ctx, "wp_dequeue_style", handle);
    wp_styles(ctx, globals).dequeue(&[handle.to_string()]);
}

/// Port of `wp-includes/functions.wp-styles.php::wp_style_is()`.
pub fn wp_style_is<C: ScriptsContext>(
    ctx: &mut C,
    globals: &mut AssetsGlobals,
    handle: &str,
    status: &str,
) -> bool {
    wp_scripts_maybe_doing_it_wrong(ctx, "wp_style_is", handle);
    wp_styles(ctx, globals).query(handle, status)
}

/// Port of `wp-includes/functions.wp-styles.php::wp_style_add_data()`.
pub fn wp_style_add_data<C: ScriptsContext>(
    ctx: &mut C,
    globals: &mut AssetsGlobals,
    handle: &str,
    key_name: &Value,
    value: Value,
) -> bool {
    wp_styles(ctx, globals).add_data(handle, key_name, value)
}
