//! wp-includes/deprecated.php: the formatting and escaping wrappers.
//!
//! Each function fires `_deprecated_function` first, exactly as the pinned PHP
//! does, then delegates to the current implementation. `wp_debug` stands for
//! `WP_DEBUG`, which only decides whether the trigger-error filter runs.
use crate::comment::addslashes;
use crate::escaping::{self, EscapeContext};
use crate::url::{self, UrlContext};
use wprs_hooks::{HookContext, deprecated_function};
use wprs_php::Value;

pub fn notice<C: HookContext>(
    ctx: &mut C,
    name: &[u8],
    version: &[u8],
    replacement: &[u8],
    debug: bool,
) {
    deprecated_function(ctx, name, version, replacement, debug);
}

/// deprecated.php::addslashes_gpc
pub fn addslashes_gpc<C: HookContext>(ctx: &mut C, value: Value, wp_debug: bool) -> Value {
    notice(ctx, b"addslashes_gpc", b"7.0.0", b"wp_slash()", wp_debug);
    crate::deep::wp_slash(value)
}

/// deprecated.php::attribute_escape
pub fn attribute_escape<C>(ctx: &mut C, text: &[u8], wp_debug: bool) -> Result<Value, String>
where
    C: EscapeContext,
    C::Error: std::fmt::Display,
{
    notice(ctx, b"attribute_escape", b"2.8.0", b"esc_attr()", wp_debug);
    escaping::esc_attr(ctx, text).map_err(|e| e.to_string())
}

/// deprecated.php::js_escape
pub fn js_escape<C>(ctx: &mut C, text: &[u8], wp_debug: bool) -> Result<Value, String>
where
    C: EscapeContext,
    C::Error: std::fmt::Display,
{
    notice(ctx, b"js_escape", b"2.8.0", b"esc_js()", wp_debug);
    escaping::esc_js(ctx, text).map_err(|e| e.to_string())
}

/// deprecated.php::clean_url. `$context == 'db'` names the argument in the notice.
pub fn clean_url<C>(
    ctx: &mut C,
    url_value: Value,
    protocols: Value,
    context: Value,
    wp_debug: bool,
) -> Result<Value, String>
where
    C: EscapeContext + UrlContext,
    C::Error: std::fmt::Display,
{
    if context == Value::String(b"db".to_vec()) {
        notice(
            ctx,
            b"clean_url( $context = 'db' )",
            b"3.0.0",
            b"sanitize_url()",
            wp_debug,
        );
    } else {
        notice(ctx, b"clean_url", b"3.0.0", b"esc_url()", wp_debug);
    }
    url::esc_url(ctx, url_value, protocols, context).map_err(|e| e.to_string())
}

/// The extra arguments of a `wp_specialchars()` call; `None` means a
/// one-argument call, which PHP routes to `esc_html()`.
pub struct SpecialcharsArgs<'a> {
    pub quote_style: &'a Value,
    pub charset: &'a Value,
    pub double_encode: bool,
}

/// deprecated.php::wp_specialchars
pub fn wp_specialchars<C>(
    ctx: &mut C,
    text: &[u8],
    args: Option<SpecialcharsArgs<'_>>,
    wp_debug: bool,
) -> Result<Value, String>
where
    C: EscapeContext,
    C::Error: std::fmt::Display,
{
    notice(ctx, b"wp_specialchars", b"2.8.0", b"esc_html()", wp_debug);
    match args {
        Some(a) => escaping::specialchars(ctx, text, a.quote_style, a.charset, a.double_encode)
            .map(Value::String)
            .map_err(|e| e.to_string()),
        None => escaping::esc_html(ctx, text).map_err(|e| e.to_string()),
    }
}

/// deprecated.php::like_escape
pub fn like_escape<C: HookContext>(ctx: &mut C, text: &[u8], wp_debug: bool) -> Vec<u8> {
    notice(ctx, b"like_escape", b"4.0.0", b"wpdb::esc_like()", wp_debug);
    let mut out = Vec::with_capacity(text.len());
    for &b in text {
        if b == b'%' || b == b'_' {
            out.push(b'\\');
        }
        out.push(b);
    }
    out
}

/// deprecated.php::format_to_post
pub fn format_to_post<C: HookContext>(ctx: &mut C, content: Value, wp_debug: bool) -> Value {
    notice(ctx, b"format_to_post", b"3.9.0", b"", wp_debug);
    content
}

/// deprecated.php::wp_kses_js_entities: `%&\s*\{[^}]*(\}\s*;?|$)%` removed.
pub fn wp_kses_js_entities<C: HookContext>(ctx: &mut C, content: &[u8], wp_debug: bool) -> Vec<u8> {
    notice(ctx, b"wp_kses_js_entities", b"4.7.0", b"", wp_debug);
    let is_space = |b: u8| matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r');
    let mut out = Vec::with_capacity(content.len());
    let mut i = 0;
    while i < content.len() {
        if content[i] == b'&' {
            let mut j = i + 1;
            while j < content.len() && is_space(content[j]) {
                j += 1;
            }
            if content.get(j) == Some(&b'{') {
                j += 1;
                while j < content.len() && content[j] != b'}' {
                    j += 1;
                }
                if j < content.len() {
                    j += 1; // the closing brace
                    while j < content.len() && is_space(content[j]) {
                        j += 1;
                    }
                    // `;?` backtracks nothing: trailing space is taken before it.
                    if content.get(j) == Some(&b';') {
                        j += 1;
                    }
                }
                i = j;
                continue;
            }
        }
        out.push(content[i]);
        i += 1;
    }
    out
}

/// The argument of `clean_pre()`: a preg match array or a plain string.
pub enum CleanPre<'a> {
    Matches(&'a [u8], &'a [u8]),
    Text(&'a [u8]),
}

fn replace_all(text: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if text[i..].starts_with(from) {
            out.extend_from_slice(to);
            i += from.len();
        } else {
            out.push(text[i]);
            i += 1;
        }
    }
    out
}

/// deprecated.php::clean_pre
pub fn clean_pre<C: HookContext>(ctx: &mut C, matches: CleanPre<'_>, wp_debug: bool) -> Vec<u8> {
    notice(ctx, b"clean_pre", b"3.4.0", b"", wp_debug);
    let mut text = match matches {
        CleanPre::Matches(a, b) => [a, b, b"</pre>".as_slice()].concat(),
        CleanPre::Text(t) => t.to_vec(),
    };
    for br in [b"<br />".as_slice(), b"<br/>", b"<br>"] {
        text = replace_all(&text, br, b"");
    }
    text = replace_all(&text, b"<p>", b"\n");
    replace_all(&text, b"</p>", b"")
}

/// deprecated.php::funky_javascript_callback
pub fn funky_javascript_callback(hex_digits: &[u8]) -> Vec<u8> {
    let mut n: u64 = 0;
    for &b in hex_digits {
        if let Some(d) = (b as char).to_digit(16) {
            n = n.wrapping_mul(16).wrapping_add(u64::from(d));
        }
    }
    format!("&#{n};").into_bytes()
}

/// deprecated.php::funky_javascript_fix. `ie` is `$is_winIE || $is_macIE`.
pub fn funky_javascript_fix<C: HookContext>(
    ctx: &mut C,
    text: &[u8],
    ie: bool,
    wp_debug: bool,
) -> Vec<u8> {
    notice(ctx, b"funky_javascript_fix", b"3.0.0", b"", wp_debug);
    if !ie {
        return text.to_vec();
    }
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if text[i] == b'%'
            && text.get(i + 1) == Some(&b'u')
            && text.len() >= i + 6
            && text[i + 2..i + 6]
                .iter()
                .all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(b))
        {
            out.extend(funky_javascript_callback(&text[i + 2..i + 6]));
            i += 6;
        } else {
            out.push(text[i]);
            i += 1;
        }
    }
    out
}

/// deprecated.php::addslashes_strings_only
pub fn addslashes_strings_only(value: Value) -> Value {
    match value {
        Value::String(s) => Value::String(addslashes(&s)),
        other => other,
    }
}

/// deprecated.php::wp_slash_strings_only
pub fn wp_slash_strings_only(value: Value) -> Value {
    crate::deep::map_deep(value, &mut addslashes_strings_only)
}

/// deprecated.php::wp_timezone_supported
pub fn wp_timezone_supported<C: HookContext>(ctx: &mut C, wp_debug: bool) -> bool {
    notice(ctx, b"wp_timezone_supported", b"3.2.0", b"", wp_debug);
    true
}

/// deprecated.php::gzip_compression
pub fn gzip_compression<C: HookContext>(ctx: &mut C, wp_debug: bool) -> bool {
    notice(ctx, b"gzip_compression", b"2.5.0", b"", wp_debug);
    false
}

/// deprecated.php::global_terms_enabled
pub fn global_terms_enabled<C: HookContext>(ctx: &mut C, wp_debug: bool) -> bool {
    notice(ctx, b"global_terms_enabled", b"6.1.0", b"", wp_debug);
    false
}

/// deprecated.php::is_comments_popup
pub fn is_comments_popup<C: HookContext>(ctx: &mut C, wp_debug: bool) -> bool {
    notice(ctx, b"is_comments_popup", b"4.5.0", b"", wp_debug);
    false
}

/// deprecated.php::is_plugin_page. `plugin_page_set` is `isset( $plugin_page )`.
pub fn is_plugin_page<C: HookContext>(ctx: &mut C, plugin_page_set: bool, wp_debug: bool) -> bool {
    notice(ctx, b"is_plugin_page", b"3.1.0", b"", wp_debug);
    plugin_page_set
}

/// deprecated.php::debug_fopen
pub fn debug_fopen<C: HookContext>(ctx: &mut C, wp_debug: bool) -> bool {
    notice(ctx, b"debug_fopen", b"3.4.0", b"error_log()", wp_debug);
    false
}

/// deprecated.php::debug_fclose
pub fn debug_fclose<C: HookContext>(ctx: &mut C, wp_debug: bool) {
    notice(ctx, b"debug_fclose", b"3.4.0", b"error_log()", wp_debug);
}

/// deprecated.php::debug_fwrite. Returns the message `error_log()` would get:
/// only when `$GLOBALS['debug']` is truthy.
pub fn debug_fwrite<C: HookContext>(
    ctx: &mut C,
    message: &[u8],
    debug_global: bool,
    wp_debug: bool,
) -> Option<Vec<u8>> {
    notice(ctx, b"debug_fwrite", b"3.4.0", b"error_log()", wp_debug);
    debug_global.then(|| message.to_vec())
}

/// deprecated.php::default_topic_count_text (no deprecation notice).
pub fn default_topic_count_text(count: Value) -> Value {
    count
}

/// deprecated.php::popuplinks: `/<a (.+?)>/i` becomes
/// `<a $1 target='_blank' rel='external'>`.
pub fn popuplinks<C: HookContext>(ctx: &mut C, text: &[u8], wp_debug: bool) -> Vec<u8> {
    notice(ctx, b"popuplinks", b"4.5.0", b"", wp_debug);
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if text[i..].len() >= 3
            && text[i] == b'<'
            && text[i + 1].eq_ignore_ascii_case(&b'a')
            && text[i + 2] == b' '
        {
            // `.+?` needs one non-newline byte, then the first `>` with no newline before it.
            let mut k = i + 3;
            let mut found = None;
            while k < text.len() && text[k] != b'\n' {
                if k > i + 3 && text[k] == b'>' {
                    found = Some(k);
                    break;
                }
                k += 1;
            }
            if let Some(end) = found {
                out.extend_from_slice(b"<a ");
                out.extend_from_slice(&text[i + 3..end]);
                out.extend_from_slice(b" target='_blank' rel='external'>");
                i = end + 1;
                continue;
            }
        }
        out.push(text[i]);
        i += 1;
    }
    out
}

fn skip_serialization(supports: &Value, key: &[u8]) -> bool {
    let Value::Array(supports) = supports else {
        return false;
    };
    let Some(Value::Array(support)) = supports.get(&wprs_php::Key::from_bytes(key.to_vec())) else {
        return false;
    };
    support
        .get(&wprs_php::Key::from_bytes(
            b"__experimentalSkipSerialization".to_vec(),
        ))
        .is_some_and(Value::to_bool)
}

/// deprecated.php::wp_skip_border_serialization; `supports` is `$block_type->supports`.
pub fn wp_skip_border_serialization<C: HookContext>(
    ctx: &mut C,
    supports: &Value,
    wp_debug: bool,
) -> bool {
    notice(
        ctx,
        b"wp_skip_border_serialization",
        b"6.0.0",
        b"wp_should_skip_block_supports_serialization()",
        wp_debug,
    );
    skip_serialization(supports, b"__experimentalBorder")
}

/// deprecated.php::wp_skip_spacing_serialization
pub fn wp_skip_spacing_serialization<C: HookContext>(
    ctx: &mut C,
    supports: &Value,
    wp_debug: bool,
) -> bool {
    notice(
        ctx,
        b"wp_skip_spacing_serialization",
        b"6.0.0",
        b"wp_should_skip_block_supports_serialization()",
        wp_debug,
    );
    skip_serialization(supports, b"spacing")
}

/// deprecated.php::wp_skip_dimensions_serialization
pub fn wp_skip_dimensions_serialization<C: HookContext>(
    ctx: &mut C,
    supports: &Value,
    wp_debug: bool,
) -> bool {
    notice(
        ctx,
        b"wp_skip_dimensions_serialization",
        b"6.0.0",
        b"wp_should_skip_block_supports_serialization()",
        wp_debug,
    );
    skip_serialization(supports, b"__experimentalDimensions")
}

// ---- wp_tinycolor_* (deprecated 6.3.0) ----

const TINYCOLOR_VERSION: &[u8] = b"6.3.0";

fn rgb_array(r: f64, g: f64, b: f64) -> wprs_php::PhpArray {
    let mut out = wprs_php::PhpArray::new();
    for (key, value) in [(b"r", r), (b"g", g), (b"b", b)] {
        out.insert(wprs_php::Key::from_bytes(key.to_vec()), Value::Float(value));
    }
    out
}

fn bound01<C: HookContext>(ctx: &mut C, n: &Value, max: i64, wp_debug: bool) -> f64 {
    notice(
        ctx,
        b"wp_tinycolor_bound01",
        TINYCOLOR_VERSION,
        b"",
        wp_debug,
    );
    // `1 === (float) $n` is int-vs-float strict equality, never true in PHP: the '100%' rewrite is dead code.
    // min( $max, max( 0, (float) $n ) ); a float that is not below $max compares equal or above.
    let max_f = max as f64;
    let value = n.to_float().max(0.0).min(max_f);
    if (value - max_f).abs() < 0.000001 {
        return 1.0;
    }
    ((value as i64) % max) as f64 / max_f
}

/// deprecated.php::wp_tinycolor_bound01
pub fn wp_tinycolor_bound01<C: HookContext>(
    ctx: &mut C,
    n: &Value,
    max: i64,
    wp_debug: bool,
) -> f64 {
    bound01(ctx, n, max, wp_debug)
}

fn bound_alpha<C: HookContext>(ctx: &mut C, n: &Value, wp_debug: bool) -> Value {
    notice(
        ctx,
        b"_wp_tinycolor_bound_alpha",
        TINYCOLOR_VERSION,
        b"",
        wp_debug,
    );
    if n.numeric_value().is_some() {
        let f = n.to_float();
        if (0.0..=1.0).contains(&f) {
            return Value::Float(f);
        }
    }
    Value::Int(1)
}

/// deprecated.php::_wp_tinycolor_bound_alpha
pub fn wp_tinycolor_bound_alpha<C: HookContext>(ctx: &mut C, n: &Value, wp_debug: bool) -> Value {
    bound_alpha(ctx, n, wp_debug)
}

fn rgb_to_rgb<C: HookContext>(
    ctx: &mut C,
    r: &Value,
    g: &Value,
    b: &Value,
    wp_debug: bool,
) -> wprs_php::PhpArray {
    notice(
        ctx,
        b"wp_tinycolor_rgb_to_rgb",
        TINYCOLOR_VERSION,
        b"",
        wp_debug,
    );
    let r = bound01(ctx, r, 255, wp_debug) * 255.0;
    let g = bound01(ctx, g, 255, wp_debug) * 255.0;
    let b = bound01(ctx, b, 255, wp_debug) * 255.0;
    rgb_array(r, g, b)
}

/// deprecated.php::wp_tinycolor_rgb_to_rgb
pub fn wp_tinycolor_rgb_to_rgb<C: HookContext>(
    ctx: &mut C,
    r: &Value,
    g: &Value,
    b: &Value,
    wp_debug: bool,
) -> Value {
    Value::Array(rgb_to_rgb(ctx, r, g, b, wp_debug))
}

fn hue_to_rgb<C: HookContext>(ctx: &mut C, p: f64, q: f64, mut t: f64, wp_debug: bool) -> f64 {
    notice(
        ctx,
        b"wp_tinycolor_hue_to_rgb",
        TINYCOLOR_VERSION,
        b"",
        wp_debug,
    );
    if t < 0.0 {
        t += 1.0;
    }
    if t > 1.0 {
        t -= 1.0;
    }
    if t < 1.0 / 6.0 {
        return p + (q - p) * 6.0 * t;
    }
    if t < 1.0 / 2.0 {
        return q;
    }
    if t < 2.0 / 3.0 {
        return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
    }
    p
}

/// deprecated.php::wp_tinycolor_hue_to_rgb
pub fn wp_tinycolor_hue_to_rgb<C: HookContext>(
    ctx: &mut C,
    p: f64,
    q: f64,
    t: f64,
    wp_debug: bool,
) -> f64 {
    hue_to_rgb(ctx, p, q, t, wp_debug)
}

fn hsl_to_rgb<C: HookContext>(
    ctx: &mut C,
    h: &Value,
    s: &Value,
    l: &Value,
    wp_debug: bool,
) -> wprs_php::PhpArray {
    notice(
        ctx,
        b"wp_tinycolor_hsl_to_rgb",
        TINYCOLOR_VERSION,
        b"",
        wp_debug,
    );
    let h = bound01(ctx, h, 360, wp_debug);
    let s = bound01(ctx, s, 100, wp_debug);
    let l = bound01(ctx, l, 100, wp_debug);
    // PHP tests `0 === $s`, an int against a float: never true, so the
    // achromatic branch is unreachable and every colour takes this path.
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let r = hue_to_rgb(ctx, p, q, h + 1.0 / 3.0, wp_debug);
    let g = hue_to_rgb(ctx, p, q, h, wp_debug);
    let b = hue_to_rgb(ctx, p, q, h - 1.0 / 3.0, wp_debug);
    rgb_array(r * 255.0, g * 255.0, b * 255.0)
}

/// deprecated.php::wp_tinycolor_hsl_to_rgb
pub fn wp_tinycolor_hsl_to_rgb<C: HookContext>(
    ctx: &mut C,
    h: &Value,
    s: &Value,
    l: &Value,
    wp_debug: bool,
) -> Value {
    Value::Array(hsl_to_rgb(ctx, h, s, l, wp_debug))
}

const CSS_UNIT: &str = r"(?:[-\+]?\d*\.\d+%?)|(?:[-\+]?\d+%?)";

fn permissive(count: usize) -> String {
    let mut out = String::from(r"[\s|\(]+");
    for i in 0..count {
        if i > 0 {
            out.push_str(r"[,|\s]+");
        }
        out.push('(');
        out.push_str(CSS_UNIT);
        out.push(')');
    }
    out.push_str(r"\s*\)?");
    out
}

fn match_groups(pattern: &str, subject: &[u8]) -> Option<Vec<Vec<u8>>> {
    let groups = wprs_php::pcre::preg_match(pattern.as_bytes(), subject).ok()??;
    Some(
        groups
            .iter()
            .map(|g| g.map(|(s, e)| subject[s..e].to_vec()).unwrap_or_default())
            .collect(),
    )
}

fn base_convert_hex(digits: &[u8]) -> Value {
    let mut n: u64 = 0;
    for &b in digits {
        n = n * 16 + u64::from((b as char).to_digit(16).unwrap_or(0));
    }
    Value::String(n.to_string().into_bytes())
}

fn with_alpha(mut rgb: wprs_php::PhpArray, alpha: Value) -> Value {
    rgb.insert(wprs_php::Key::from_bytes(b"a".to_vec()), alpha);
    Value::Array(rgb)
}

/// deprecated.php::wp_tinycolor_string_to_rgb; `None` is PHP's implicit null.
pub fn wp_tinycolor_string_to_rgb<C: HookContext>(
    ctx: &mut C,
    color_str: &[u8],
    wp_debug: bool,
) -> Option<Value> {
    notice(
        ctx,
        b"wp_tinycolor_string_to_rgb",
        TINYCOLOR_VERSION,
        b"",
        wp_debug,
    );
    let trimmed: Vec<u8> = {
        let is_trim = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0b);
        let start = color_str
            .iter()
            .position(|b| !is_trim(b))
            .unwrap_or(color_str.len());
        let end = color_str
            .iter()
            .rposition(|b| !is_trim(b))
            .map_or(start, |i| i + 1);
        color_str[start..end].to_ascii_lowercase()
    };
    let s = &trimmed;
    let text = |g: &[u8]| Value::String(g.to_vec());
    let m3 = permissive(3);
    let m4 = permissive(4);
    if let Some(m) = match_groups(&format!("/^rgb{m3}$/"), s) {
        return Some(with_alpha(
            rgb_to_rgb(ctx, &text(&m[1]), &text(&m[2]), &text(&m[3]), wp_debug),
            Value::Int(1),
        ));
    }
    if let Some(m) = match_groups(&format!("/^rgba{m4}$/"), s) {
        let rgb = rgb_to_rgb(ctx, &text(&m[1]), &text(&m[2]), &text(&m[3]), wp_debug);
        let alpha = bound_alpha(ctx, &text(&m[4]), wp_debug);
        return Some(with_alpha(rgb, alpha));
    }
    if let Some(m) = match_groups(&format!("/^hsl{m3}$/"), s) {
        return Some(with_alpha(
            hsl_to_rgb(ctx, &text(&m[1]), &text(&m[2]), &text(&m[3]), wp_debug),
            Value::Int(1),
        ));
    }
    if let Some(m) = match_groups(&format!("/^hsla{m4}$/"), s) {
        let rgb = hsl_to_rgb(ctx, &text(&m[1]), &text(&m[2]), &text(&m[3]), wp_debug);
        let alpha = bound_alpha(ctx, &text(&m[4]), wp_debug);
        return Some(with_alpha(rgb, alpha));
    }
    let hex2 = "([0-9a-fA-F]{2})";
    let hex1 = "([0-9a-fA-F]{1})";
    let alpha_of = |ctx: &mut C, digits: &[u8]| {
        let Value::String(n) = base_convert_hex(digits) else {
            unreachable!()
        };
        // base_convert() yields a decimal string; `/ 255` is int when exact, else float.
        let n: i64 = String::from_utf8_lossy(&n).parse().unwrap_or(0);
        if n % 255 == 0 {
            bound_alpha(ctx, &Value::Int(n / 255), wp_debug)
        } else {
            bound_alpha(ctx, &Value::Float(n as f64 / 255.0), wp_debug)
        }
    };
    if let Some(m) = match_groups(&format!("/^#?{hex2}{hex2}{hex2}{hex2}$/"), s) {
        let rgb = rgb_to_rgb(
            ctx,
            &base_convert_hex(&m[1]),
            &base_convert_hex(&m[2]),
            &base_convert_hex(&m[3]),
            wp_debug,
        );
        return Some(with_alpha(rgb, alpha_of(ctx, &m[4])));
    }
    if let Some(m) = match_groups(&format!("/^#?{hex2}{hex2}{hex2}$/"), s) {
        let rgb = rgb_to_rgb(
            ctx,
            &base_convert_hex(&m[1]),
            &base_convert_hex(&m[2]),
            &base_convert_hex(&m[3]),
            wp_debug,
        );
        return Some(with_alpha(rgb, Value::Int(1)));
    }
    let dbl = |d: &[u8]| base_convert_hex(&[d, d].concat());
    if let Some(m) = match_groups(&format!("/^#?{hex1}{hex1}{hex1}{hex1}$/"), s) {
        let rgb = rgb_to_rgb(ctx, &dbl(&m[1]), &dbl(&m[2]), &dbl(&m[3]), wp_debug);
        return Some(with_alpha(
            rgb,
            alpha_of(ctx, &[&m[4][..], &m[4][..]].concat()),
        ));
    }
    if let Some(m) = match_groups(&format!("/^#?{hex1}{hex1}{hex1}$/"), s) {
        let rgb = rgb_to_rgb(ctx, &dbl(&m[1]), &dbl(&m[2]), &dbl(&m[3]), wp_debug);
        return Some(with_alpha(rgb, Value::Int(1)));
    }
    if s == b"transparent" {
        let mut out = wprs_php::PhpArray::new();
        for key in [b"r", b"g", b"b", b"a"] {
            out.insert(wprs_php::Key::from_bytes(key.to_vec()), Value::Int(0));
        }
        return Some(Value::Array(out));
    }
    None
}

/// deprecated.php::wp_convert_bytes_to_hr
pub fn wp_convert_bytes_to_hr<C: HookContext>(
    ctx: &mut C,
    bytes: &Value,
    wp_debug: bool,
) -> Vec<u8> {
    notice(
        ctx,
        b"wp_convert_bytes_to_hr",
        b"3.6.0",
        b"size_format()",
        wp_debug,
    );
    const UNITS: [&[u8]; 5] = [b"B", b"KB", b"MB", b"GB", b"TB"];
    let log = bytes.to_float().ln() / 1024f64.ln();
    let power = if !log.is_nan() && !log.is_infinite() {
        log as i64
    } else {
        0
    };
    let size = 1024f64.powf(log - power as f64);
    let (mut out, unit) = if !size.is_nan() && (0..5).contains(&power) {
        (Value::Float(size), UNITS[power as usize])
    } else {
        (bytes.clone(), UNITS[0])
    };
    let mut s = std::mem::replace(&mut out, Value::Null).to_string_bytes();
    s.extend_from_slice(unit);
    s
}

/// deprecated.php::wp_htmledit_pre
pub fn wp_htmledit_pre<C>(ctx: &mut C, output: &[u8], wp_debug: bool) -> Result<Value, String>
where
    C: EscapeContext,
    C::Error: std::fmt::Display,
{
    notice(
        ctx,
        b"wp_htmledit_pre",
        b"4.3.0",
        b"format_for_editor()",
        wp_debug,
    );
    let out = if !output.is_empty() && output != b"0" {
        escaping::htmlspecialchars_noquotes_blog(ctx, output).map_err(|e| e.to_string())?
    } else {
        output.to_vec()
    };
    Ok(wprs_hooks::apply_filters(
        ctx,
        "htmledit_pre",
        Value::String(out),
        &[],
    ))
}

/// deprecated.php::wp_richedit_pre
pub fn wp_richedit_pre<C>(ctx: &mut C, text: &[u8], wp_debug: bool) -> Result<Value, String>
where
    C: EscapeContext,
    C::Error: std::fmt::Display,
{
    notice(
        ctx,
        b"wp_richedit_pre",
        b"4.3.0",
        b"format_for_editor()",
        wp_debug,
    );
    if text.is_empty() || text == b"0" {
        return Ok(wprs_hooks::apply_filters(
            ctx,
            "richedit_pre",
            Value::String(Vec::new()),
            &[],
        ));
    }
    let out = crate::chars::convert_chars(text).map_err(|e| format!("{e:?}"))?;
    let out = crate::autop::wpautop(&out, true).map_err(|e| format!("{e:?}"))?;
    let out = escaping::htmlspecialchars_noquotes_blog(ctx, &out).map_err(|e| e.to_string())?;
    Ok(wprs_hooks::apply_filters(
        ctx,
        "richedit_pre",
        Value::String(out),
        &[],
    ))
}
