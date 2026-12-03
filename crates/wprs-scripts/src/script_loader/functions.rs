//! Pure helpers of wp-includes/script-loader.php: dataset attribute names,
//! `prototype` ordering, relative stylesheet URLs, the script suffix and the
//! block asset loading predicates.
use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

const NAME_STOP: &[u8] = b"=/> \t\x0c\r\n";

fn strcspn(bytes: &[u8], mask: &[u8], at: usize) -> usize {
    bytes.get(at..).map_or(0, |rest| {
        rest.iter().take_while(|c| !mask.contains(c)).count()
    })
}

/// wp_js_dataset_name( $html_attribute_name )
pub fn wp_js_dataset_name(name: &[u8]) -> Option<Vec<u8>> {
    if name.len() < 5 || !name[..5].eq_ignore_ascii_case(b"data-") {
        return None;
    }
    let end = name.len();
    if end - 5 != strcspn(name, NAME_STOP, 5) {
        return None;
    }
    let mut custom_name: Vec<u8> = Vec::new();
    let mut at = 5;
    let mut was_at = at;
    while at < end {
        let Some(offset) = name[at..].iter().position(|c| *c == b'-') else {
            break;
        };
        let next_dash_at = at + offset;
        if next_dash_at == end - 1 {
            break;
        }
        let c = name[next_dash_at + 1];
        if c.is_ascii_alphabetic() {
            custom_name.extend(name[was_at..next_dash_at].to_ascii_lowercase());
            custom_name.push(c.to_ascii_uppercase());
            at = next_dash_at + 2;
            was_at = at;
            continue;
        }
        at = next_dash_at + 1;
    }
    Some(if custom_name.is_empty() {
        name[5..].to_ascii_lowercase()
    } else {
        custom_name.extend(name[was_at.min(end)..].to_ascii_lowercase());
        custom_name
    })
}

/// wp_html_custom_data_attribute_name( $js_dataset_name )
pub fn wp_html_custom_data_attribute_name(js_dataset_name: &[u8]) -> Option<Vec<u8>> {
    let end = js_dataset_name.len();
    if end == 0 {
        return Some(b"data-".to_vec());
    }
    if strcspn(js_dataset_name, NAME_STOP, 0) != end {
        return None;
    }
    let mut html_name = b"data-".to_vec();
    let mut at = 0;
    let mut was_at = 0;
    while at < end {
        let Some(offset) = js_dataset_name[at..]
            .iter()
            .position(u8::is_ascii_uppercase)
        else {
            break;
        };
        let next_upper_at = at + offset;
        html_name.extend(js_dataset_name[was_at..next_upper_at].to_ascii_lowercase());
        html_name.push(b'-');
        html_name.push(js_dataset_name[next_upper_at].to_ascii_lowercase());
        at = next_upper_at + 1;
        was_at = at;
    }
    if was_at < end {
        html_name.extend(js_dataset_name[was_at..].to_ascii_lowercase());
    }
    Some(html_name)
}

/// wp_prototype_before_jquery( $js_array ) for a list of handles.
pub fn wp_prototype_before_jquery(handles: &[Vec<u8>]) -> Vec<Vec<u8>> {
    let Some(prototype) = handles.iter().position(|h| h == b"prototype") else {
        return handles.to_vec();
    };
    let Some(jquery) = handles.iter().position(|h| h == b"jquery") else {
        return handles.to_vec();
    };
    if prototype < jquery {
        return handles.to_vec();
    }
    let mut out = handles.to_vec();
    out.remove(prototype);
    out.insert(jquery, b"prototype".to_vec());
    out
}

fn is_pcre_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// The match of `#(url\s*\(\s*['"]?\s*)([^'"\)]+)#` at `at`: the end of the
/// prefix and of the URL, trying PCRE's backtracking choices in order.
fn css_url_at(css: &[u8], at: usize) -> Option<(usize, usize)> {
    if !css[at..].starts_with(b"url") {
        return None;
    }
    let mut i = at + 3;
    while css.get(i).is_some_and(|c| is_pcre_space(*c)) {
        i += 1;
    }
    if css.get(i) != Some(&b'(') {
        return None;
    }
    i += 1;
    let spaces = |from: usize| {
        css[from..]
            .iter()
            .take_while(|c| is_pcre_space(**c))
            .count()
    };
    let max_ws3 = spaces(i);
    for ws3 in (0..=max_ws3).rev() {
        let after_ws3 = i + ws3;
        let quote_present = matches!(css.get(after_ws3), Some(b'\'' | b'"'));
        for quote in if quote_present { vec![1, 0] } else { vec![0] } {
            let after_quote = after_ws3 + quote;
            let max_ws4 = spaces(after_quote);
            for ws4 in (0..=max_ws4).rev() {
                let start = after_quote + ws4;
                let length = css[start..]
                    .iter()
                    .take_while(|c| !matches!(c, b'\'' | b'"' | b')'))
                    .count();
                if length >= 1 {
                    return Some((start, start + length));
                }
            }
        }
    }
    None
}

/// _wp_normalize_relative_css_links( $css, $stylesheet_url )
pub fn wp_normalize_relative_css_links(css: &[u8], stylesheet_url: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(css.len());
    let mut at = 0;
    while at < css.len() {
        let Some((url_start, url_end)) = css_url_at(css, at) else {
            out.push(css[at]);
            at += 1;
            continue;
        };
        let url = &css[url_start..url_end];
        out.extend_from_slice(&css[at..url_start]);
        let absolute = url.starts_with(b"http:")
            || url.starts_with(b"https:")
            || url.starts_with(b"/")
            || url.starts_with(b"#")
            || url.starts_with(b"data:");
        if absolute {
            out.extend_from_slice(url);
        } else {
            let mut absolute_url = wprs_hooks::php_dirname(stylesheet_url);
            absolute_url.push(b'/');
            absolute_url.extend_from_slice(url);
            let absolute_url = replace_all(&absolute_url, b"/./", b"/");
            out.extend(wprs_formatting::strings::wp_make_link_relative(
                &absolute_url,
            ));
        }
        at = url_end;
    }
    out
}

fn replace_all(haystack: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(haystack.len());
    let mut i = 0;
    while i < haystack.len() {
        if haystack[i..].starts_with(from) {
            out.extend_from_slice(to);
            i += from.len();
        } else {
            out.push(haystack[i]);
            i += 1;
        }
    }
    out
}

/// wp_scripts_get_suffix( $type ): `SCRIPT_DEBUG` false for a release.
pub fn wp_scripts_get_suffix(script_debug: bool, kind: &str) -> &'static str {
    // `$develop_src` is false for a release version.
    if kind == "dev" {
        return ".min";
    }
    if script_debug { "" } else { ".min" }
}

/// Where a request is served: is_admin(), is_feed() and wp_is_rest_endpoint().
#[derive(Debug, Clone, Copy, Default)]
pub struct RequestKind {
    pub admin: bool,
    pub feed: bool,
    pub rest: bool,
}

/// wp_should_load_separate_core_block_assets()
pub fn wp_should_load_separate_core_block_assets<C: HookContext>(
    ctx: &mut C,
    request: RequestKind,
) -> Value {
    if request.admin || request.feed || request.rest {
        return Value::Bool(false);
    }
    apply_filters(
        ctx,
        "should_load_separate_core_block_assets",
        Value::Bool(false),
        &[],
    )
}

/// wp_should_load_block_assets_on_demand()
pub fn wp_should_load_block_assets_on_demand<C: HookContext>(
    ctx: &mut C,
    request: RequestKind,
) -> Value {
    if request.admin || request.feed || request.rest {
        return Value::Bool(false);
    }
    let load_assets_on_demand = wp_should_load_separate_core_block_assets(ctx, request);
    apply_filters(
        ctx,
        "should_load_block_assets_on_demand",
        load_assets_on_demand,
        &[],
    )
}

/// `wp-includes/script-loader.php::wp_default_scripts()` `bulk_action_observer_ids` filter.
pub fn wp_default_scripts_bulk_action_observer_ids<C: HookContext>(ctx: &mut C) -> Value {
    let mut ids = PhpArray::new();
    ids.insert(
        Key::from_bytes(b"bulk_action".to_vec()),
        Value::String(b"action".to_vec()),
    );
    ids.insert(
        Key::from_bytes(b"changeit".to_vec()),
        Value::String(b"new_role".to_vec()),
    );
    apply_filters(ctx, "bulk_action_observer_ids", Value::Array(ids), &[])
}

/// `wp-includes/script-loader.php::wp_default_scripts()` `heartbeat_settings` filter.
pub fn wp_default_scripts_heartbeat_settings<C: HookContext>(ctx: &mut C) -> Value {
    apply_filters(
        ctx,
        "heartbeat_settings",
        Value::Array(PhpArray::new()),
        &[],
    )
}

/// `wp-includes/script-loader.php::wp_default_scripts()` MediaElement settings
/// (`wp_audio_shortcode_library`, `wp_video_shortcode_library`, `mejs_settings`).
pub fn wp_default_scripts_mejs_settings<C: HookContext>(ctx: &mut C, plugin_path: &[u8]) -> Value {
    let audio = apply_filters(
        ctx,
        "wp_audio_shortcode_library",
        Value::String(b"mediaelement".to_vec()),
        &[],
    );
    let video = apply_filters(
        ctx,
        "wp_video_shortcode_library",
        Value::String(b"mediaelement".to_vec()),
        &[],
    );
    let mut settings = PhpArray::new();
    settings.insert(
        Key::from_bytes(b"pluginPath".to_vec()),
        Value::String(plugin_path.to_vec()),
    );
    settings.insert(
        Key::from_bytes(b"classPrefix".to_vec()),
        Value::String(b"mejs-".to_vec()),
    );
    settings.insert(
        Key::from_bytes(b"stretching".to_vec()),
        Value::String(b"responsive".to_vec()),
    );
    settings.insert(Key::from_bytes(b"audioShortcodeLibrary".to_vec()), audio);
    settings.insert(Key::from_bytes(b"videoShortcodeLibrary".to_vec()), video);
    apply_filters(ctx, "mejs_settings", Value::Array(settings), &[])
}

/// `wp-includes/script-loader.php::wp_enqueue_scripts()`.
pub fn wp_enqueue_scripts_action<C: HookContext>(ctx: &mut C) {
    do_action(ctx, "wp_enqueue_scripts", &[]);
}

/// `wp-includes/script-loader.php::wp_print_footer_scripts()`.
pub fn wp_print_footer_scripts_action<C: HookContext>(ctx: &mut C) {
    do_action(ctx, "wp_print_footer_scripts", &[]);
}

/// `wp-includes/script-loader.php::wp_common_block_scripts_and_styles()` `enqueue_block_assets`.
pub fn wp_common_block_enqueue_assets<C: HookContext>(ctx: &mut C) {
    do_action(ctx, "enqueue_block_assets", &[]);
}

/// `wp-includes/script-loader.php::wp_maybe_inline_styles()` `styles_inline_size_limit`.
pub fn wp_styles_inline_size_limit<C: HookContext>(ctx: &mut C) -> Value {
    apply_filters(ctx, "styles_inline_size_limit", Value::Int(40000), &[])
}
