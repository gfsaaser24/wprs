//! Self-contained functions of `wp-includes/deprecated.php`: each fires `_deprecated_function`
//! and then does a little work that needs no other subsystem (translation helpers, no-ops,
//! pass-throughs).

use wprs_hooks::{HookContext, apply_filters, deprecated_function};
use wprs_php::{Key, PhpArray, Value};

fn s(text: &[u8]) -> Value {
    Value::String(text.to_vec())
}

fn notice<C: HookContext>(ctx: &mut C, name: &str, version: &str, replacement: &str) {
    deprecated_function(
        ctx,
        name.as_bytes(),
        version.as_bytes(),
        replacement.as_bytes(),
        false,
    );
}

/// `before_last_bar( $string )`.
fn before_last_bar(text: &[u8]) -> Vec<u8> {
    match text.iter().rposition(|b| *b == b'|') {
        Some(at) => text[..at].to_vec(),
        None => text.to_vec(),
    }
}

/// `translate( $text, $domain )` with the `gettext` filters (no loaded translations).
fn translate<C: HookContext>(ctx: &mut C, text: &Value, domain: &Value) -> Value {
    let translation = text.clone();
    let filtered = apply_filters(ctx, "gettext", translation, &[text.clone(), domain.clone()]);
    let domain_name = domain.to_string_bytes();
    apply_filters(
        ctx,
        &format!("gettext_{}", String::from_utf8_lossy(&domain_name)),
        filtered,
        &[text.clone(), domain.clone()],
    )
}

/// `_n( $single, $plural, $number, $domain )` for the English locale.
fn plural<C: HookContext>(
    ctx: &mut C,
    single: &Value,
    plural: &Value,
    number: &Value,
    domain: &Value,
) -> Value {
    let is_one = php_int(number) == 1;
    let translation = if is_one {
        single.clone()
    } else {
        plural.clone()
    };
    let args = [
        single.clone(),
        plural.clone(),
        number.clone(),
        domain.clone(),
    ];
    let filtered = apply_filters(ctx, "ngettext", translation, &args);
    let domain_name = domain.to_string_bytes();
    apply_filters(
        ctx,
        &format!("ngettext_{}", String::from_utf8_lossy(&domain_name)),
        filtered,
        &args,
    )
}

/// `(int) $value`.
fn php_int(value: &Value) -> i64 {
    match value {
        Value::Int(n) => *n,
        Value::Float(f) => *f as i64,
        Value::Bool(b) => i64::from(*b),
        Value::String(text) => {
            let text = String::from_utf8_lossy(text);
            let text = text.trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
            let mut end = 0;
            let bytes = text.as_bytes();
            if end < bytes.len() && (bytes[end] == b'-' || bytes[end] == b'+') {
                end += 1;
            }
            while end < bytes.len() && (bytes[end].is_ascii_digit() || bytes[end] == b'.') {
                end += 1;
            }
            // Numeric prefix (possibly with a fraction or exponent) read as a float, then truncated.
            let mut prefix = &text[..end];
            let mut value = None;
            while !prefix.is_empty() {
                if let Ok(f) = prefix.parse::<f64>() {
                    value = Some(f);
                    break;
                }
                prefix = &prefix[..prefix.len() - 1];
            }
            let rest = &text[prefix.len()..];
            let mut f = value.unwrap_or(0.0);
            if let Some(exp) = rest.strip_prefix(['e', 'E'])
                && let Ok(e) = exp
                    .trim_start_matches(['+', '-'])
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect::<String>()
                    .parse::<i32>()
            {
                let neg = exp.starts_with('-');
                f *= 10f64.powi(if neg { -e } else { e });
            }
            f as i64
        }
        _ => 0,
    }
}

fn arg(args: &[Value], at: usize, default: Value) -> Value {
    args.get(at).cloned().unwrap_or(default)
}

fn default_domain() -> Value {
    s(b"default")
}

/// `_c( $text, $domain = 'default' )`.
pub fn _c<C: HookContext>(ctx: &mut C, args: &[Value]) -> Value {
    notice(ctx, "_c", "2.9.0", "_x()");
    let translated = translate(
        ctx,
        &arg(args, 0, Value::Null),
        &arg(args, 1, default_domain()),
    );
    Value::String(before_last_bar(&translated.to_string_bytes()))
}

/// `translate_with_context( $text, $domain = 'default' )`.
pub fn translate_with_context<C: HookContext>(ctx: &mut C, args: &[Value]) -> Value {
    notice(ctx, "translate_with_context", "2.9.0", "_x()");
    let translated = translate(
        ctx,
        &arg(args, 0, Value::Null),
        &arg(args, 1, default_domain()),
    );
    Value::String(before_last_bar(&translated.to_string_bytes()))
}

/// `_nc( $single, $plural, $number, $domain = 'default' )`.
pub fn _nc<C: HookContext>(ctx: &mut C, args: &[Value]) -> Value {
    notice(ctx, "_nc", "2.9.0", "_nx()");
    let text = plural(
        ctx,
        &arg(args, 0, Value::Null),
        &arg(args, 1, Value::Null),
        &arg(args, 2, Value::Null),
        &arg(args, 3, default_domain()),
    );
    Value::String(before_last_bar(&text.to_string_bytes()))
}

/// `__ngettext( ...$args )`.
pub fn __ngettext<C: HookContext>(ctx: &mut C, args: &[Value]) -> Value {
    notice(ctx, "__ngettext", "2.8.0", "_n()");
    plural(
        ctx,
        &arg(args, 0, Value::Null),
        &arg(args, 1, Value::Null),
        &arg(args, 2, Value::Null),
        &arg(args, 3, default_domain()),
    )
}

/// `__ngettext_noop( ...$args )` over `_n_noop( $singular, $plural, $domain = null )`.
pub fn __ngettext_noop<C: HookContext>(ctx: &mut C, args: &[Value]) -> Value {
    notice(ctx, "__ngettext_noop", "2.8.0", "_n_noop()");
    let singular = arg(args, 0, Value::Null);
    let plural_text = arg(args, 1, Value::Null);
    let mut out = PhpArray::new();
    out.insert(Key::Int(0), singular.clone());
    out.insert(Key::Int(1), plural_text.clone());
    out.insert(Key::from_bytes(b"singular".to_vec()), singular);
    out.insert(Key::from_bytes(b"plural".to_vec()), plural_text);
    out.insert(Key::from_bytes(b"context".to_vec()), Value::Null);
    out.insert(
        Key::from_bytes(b"domain".to_vec()),
        arg(args, 2, Value::Null),
    );
    Value::Array(out)
}

/// `_search_terms_tidy( $t )`.
pub fn _search_terms_tidy<C: HookContext>(ctx: &mut C, text: &[u8]) -> Vec<u8> {
    notice(ctx, "_search_terms_tidy", "3.7.0", "");
    let is_trim = |b: &u8| matches!(b, b'"' | b'\'' | b'\n' | b'\r' | b' ');
    let start = text.iter().position(|b| !is_trim(b)).unwrap_or(text.len());
    let end = text
        .iter()
        .rposition(|b| !is_trim(b))
        .map_or(start, |p| p + 1);
    text[start..end].to_vec()
}

/// `_usort_terms_by_name( $a, $b )` over the two `name` properties.
pub fn _usort_terms_by_name<C: HookContext>(ctx: &mut C, a: &[u8], b: &[u8]) -> i64 {
    notice(ctx, "_usort_terms_by_name", "4.7.0", "wp_list_sort()");
    // strcmp() returns the difference of the first differing bytes, else the length difference.
    for (x, y) in a.iter().zip(b.iter()) {
        if x != y {
            return i64::from(*x) - i64::from(*y);
        }
    }
    a.len() as i64 - b.len() as i64
}

/// `wp_explain_nonce( $action )`.
pub fn wp_explain_nonce<C: HookContext>(ctx: &mut C) -> Vec<u8> {
    notice(ctx, "wp_explain_nonce", "3.4.1", "wp_nonce_ays()");
    translate(
        ctx,
        &s(b"Are you sure you want to do this?"),
        &default_domain(),
    )
    .to_string_bytes()
}

/// `wp_render_elements_support( $block_content, $block )`.
pub fn wp_render_elements_support<C: HookContext>(ctx: &mut C, block_content: Value) -> Value {
    notice(
        ctx,
        "wp_render_elements_support",
        "6.6.0",
        "wp_render_elements_class_name",
    );
    block_content
}

/// `_wp_multiple_block_styles( $metadata )`.
pub fn _wp_multiple_block_styles<C: HookContext>(ctx: &mut C, metadata: Value) -> Value {
    notice(ctx, "_wp_multiple_block_styles", "6.1.0", "");
    metadata
}

/// `wp_create_block_style_variation_instance_name( $block, $variation )`.
pub fn wp_create_block_style_variation_instance_name<C: HookContext>(
    ctx: &mut C,
    block: &Value,
    variation: &Value,
) -> Option<Vec<u8>> {
    notice(
        ctx,
        "wp_create_block_style_variation_instance_name",
        "6.7.0",
        "wp_unique_id",
    );
    let serialized = wprs_php::storage::php_serialize(block).ok()?;
    let mut out = variation.to_string_bytes();
    out.extend_from_slice(b"--");
    out.extend_from_slice(wprs_php::functions::md5_hex(&serialized).as_bytes());
    Some(out)
}

/// The functions that only fire the notice and return nothing:
/// `(name, version, replacement)`.
pub const NOTICE_ONLY: &[(&str, &str, &str)] = &[
    ("_get_post_ancestors", "3.5.0", ""),
    (
        "block_core_file_ensure_interactivity_dependency",
        "6.5.0",
        "wp_register_script_module",
    ),
    (
        "block_core_image_ensure_interactivity_dependency",
        "6.5.0",
        "wp_register_script_module",
    ),
    (
        "block_core_query_ensure_interactivity_dependency",
        "6.5.0",
        "wp_register_script_module",
    ),
    ("wlwmanifest_link", "6.3.0", ""),
    ("comments_popup_script", "4.5.0", ""),
    ("links_popup_script", "2.1.0", ""),
    ("preview_theme", "4.3.0", ""),
    ("wp_add_iframed_editor_assets_html", "6.0.0", ""),
    ("wp_unregister_GLOBALS", "5.5.0", ""),
];

/// A notice-only function from [`NOTICE_ONLY`].
pub fn notice_only<C: HookContext>(ctx: &mut C, name: &str) -> bool {
    match NOTICE_ONLY.iter().find(|(n, _, _)| *n == name) {
        Some((n, version, replacement)) => {
            notice(ctx, n, version, replacement);
            true
        }
        None => false,
    }
}

/// `get_autotoggle( $id = 0 )`.
pub fn get_autotoggle<C: HookContext>(ctx: &mut C) -> i64 {
    notice(ctx, "get_autotoggle", "2.1.0", "");
    0
}

/// `_preview_theme_stylesheet_filter()` and `_preview_theme_template_filter()`.
pub fn preview_theme_empty_filter<C: HookContext>(ctx: &mut C, name: &str) -> Vec<u8> {
    notice(ctx, name, "4.3.0", "");
    Vec::new()
}

/// `preview_theme_ob_filter( $content )`.
pub fn preview_theme_ob_filter<C: HookContext>(ctx: &mut C, content: Value) -> Value {
    notice(ctx, "preview_theme_ob_filter", "4.3.0", "");
    content
}

/// `preview_theme_ob_filter_callback( $matches )`.
pub fn preview_theme_ob_filter_callback<C: HookContext>(ctx: &mut C) -> Vec<u8> {
    notice(ctx, "preview_theme_ob_filter_callback", "4.3.0", "");
    Vec::new()
}
