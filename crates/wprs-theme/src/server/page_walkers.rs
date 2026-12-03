//! Ports of:
//! - `wp-includes/class-wp-walker.php` (`Walker::start_lvl`, `end_lvl`, `start_el`, `end_el`)
//! - `wp-includes/class-walker-page.php` (`Walker_Page`)
//! - `wp-includes/class-walker-page-dropdown.php` (`Walker_PageDropdown`)
//! - `wp-includes/formatting.php` (`wp_enqueue_emoji_styles`, `print_emoji_detection_script`)
//! - `wp-includes/link-template.php` (`get_theme_file_path`, `get_parent_theme_file_path`,
//!   `edit_bookmark_link`, `get_the_comments_navigation`, `the_comments_navigation`,
//!   `get_the_comments_pagination`, `the_comments_pagination`)

use std::path::Path;
use wprs_formatting::escaping::{EscapeContext, esc_attr, esc_html};
use wprs_formatting::query_arg::wp_parse_args;
use wprs_formatting::url::{UrlContext, esc_url};
use wprs_hooks::{HookContext, apply_filters};
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn php_empty(v: &Value) -> bool {
    match v {
        Value::Array(a) => a.is_empty(),
        Value::Object { .. } => false,
        other => !other.to_bool(),
    }
}

fn prop(v: &Value, name: &str) -> Value {
    match v {
        Value::Array(a) => a.get(&key(name)).cloned().unwrap_or(Value::Null),
        Value::Object { properties, .. } => {
            properties.get(&key(name)).cloned().unwrap_or(Value::Null)
        }
        _ => Value::Null,
    }
}

fn prop_exists(v: &Value, name: &str) -> bool {
    match v {
        Value::Array(a) => a.get(&key(name)).is_some_and(|x| *x != Value::Null),
        Value::Object { properties, .. } => properties
            .get(&key(name))
            .is_some_and(|x| *x != Value::Null),
        _ => false,
    }
}

fn repeat_bytes(s: &[u8], count: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len().saturating_mul(count));
    for _ in 0..count {
        out.extend_from_slice(s);
    }
    out
}

fn join_php_array(v: &Value, sep: &[u8]) -> Vec<u8> {
    let Value::Array(arr) = v else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (i, (_, item)) in arr.iter().enumerate() {
        if i > 0 {
            out.extend_from_slice(sep);
        }
        out.extend_from_slice(&item.to_string_bytes());
    }
    out
}

fn is_preserve_spacing(args: &Value) -> bool {
    prop(args, "item_spacing") == Value::String(b"preserve".to_vec())
}

// =========================================================================
// Walker base abstract no-op methods (wp-includes/class-wp-walker.php)
// =========================================================================

pub struct BaseWalker;

impl BaseWalker {
    /// `Walker::start_lvl( &$output, $depth = 0, $args = array() ) {}`
    pub fn start_lvl(_output: &mut Vec<u8>, _depth: i64, _args: &Value) {}
    /// `Walker::end_lvl( &$output, $depth = 0, $args = array() ) {}`
    pub fn end_lvl(_output: &mut Vec<u8>, _depth: i64, _args: &Value) {}
    /// `Walker::start_el( &$output, $data_object, $depth = 0, $args = array(), $current_object_id = 0 ) {}`
    pub fn start_el(
        _output: &mut Vec<u8>,
        _data_object: &Value,
        _depth: i64,
        _args: &Value,
        _current_object_id: i64,
    ) {
    }
    /// `Walker::end_el( &$output, $data_object, $depth = 0, $args = array() ) {}`
    pub fn end_el(_output: &mut Vec<u8>, _data_object: &Value, _depth: i64, _args: &Value) {}
}

// =========================================================================
// Walker_Page (wp-includes/class-walker-page.php)
// =========================================================================

pub struct WalkerPage {
    pub page_for_posts: i64,
}

impl WalkerPage {
    pub fn new(page_for_posts: i64) -> Self {
        Self { page_for_posts }
    }

    /// `Walker_Page::start_lvl( &$output, $depth = 0, $args = array() )`
    pub fn start_lvl(&self, output: &mut Vec<u8>, depth: i64, args: &Value) {
        let (t, n): (&[u8], &[u8]) = if is_preserve_spacing(args) {
            (b"\t", b"\n")
        } else {
            (b"", b"")
        };
        let indent = repeat_bytes(t, depth.max(0) as usize);
        output.extend_from_slice(n);
        output.extend_from_slice(&indent);
        output.extend_from_slice(b"<ul class='children'>");
        output.extend_from_slice(n);
    }

    /// `Walker_Page::end_lvl( &$output, $depth = 0, $args = array() )`
    pub fn end_lvl(&self, output: &mut Vec<u8>, depth: i64, args: &Value) {
        let (t, n): (&[u8], &[u8]) = if is_preserve_spacing(args) {
            (b"\t", b"\n")
        } else {
            (b"", b"")
        };
        let indent = repeat_bytes(t, depth.max(0) as usize);
        output.extend_from_slice(&indent);
        output.extend_from_slice(b"</ul>");
        output.extend_from_slice(n);
    }

    /// `Walker_Page::start_el( &$output, $data_object, $depth = 0, $args = array(), $current_object_id = 0 )`
    #[allow(clippy::too_many_arguments)]
    pub fn start_el<C, P, L, D>(
        &self,
        ctx: &mut C,
        output: &mut Vec<u8>,
        page: &Value,
        depth: i64,
        args: &Value,
        current_object_id: i64,
        mut get_post_ancestors_and_parent: P,
        mut get_permalink: L,
        mut format_date: D,
    ) where
        C: HookContext + EscapeContext + UrlContext,
        P: FnMut(i64) -> Option<(Vec<i64>, i64)>,
        L: FnMut(i64) -> Vec<u8>,
        D: FnMut(&[u8], &[u8]) -> Vec<u8>,
    {
        let (t, _n): (&[u8], &[u8]) = if is_preserve_spacing(args) {
            (b"\t", b"\n")
        } else {
            (b"", b"")
        };
        let indent = if depth != 0 {
            repeat_bytes(t, depth.max(0) as usize)
        } else {
            Vec::new()
        };

        let page_id = prop(page, "ID").to_int();
        let mut css_class = PhpArray::new();
        let mut idx = 0i64;
        css_class.insert(Key::Int(idx), Value::String(b"page_item".to_vec()));
        idx += 1;
        css_class.insert(
            Key::Int(idx),
            Value::String(format!("page-item-{page_id}").into_bytes()),
        );
        idx += 1;

        if let Value::Array(pwc) = prop(args, "pages_with_children")
            && pwc
                .get(&Key::Int(page_id))
                .is_some_and(|v| *v != Value::Null)
        {
            css_class.insert(
                Key::Int(idx),
                Value::String(b"page_item_has_children".to_vec()),
            );
            idx += 1;
        }

        if current_object_id != 0 {
            let current_info = get_post_ancestors_and_parent(current_object_id);
            if let Some((ref ancestors, _)) = current_info
                && ancestors.contains(&page_id)
            {
                css_class.insert(
                    Key::Int(idx),
                    Value::String(b"current_page_ancestor".to_vec()),
                );
                idx += 1;
            }
            if page_id == current_object_id {
                css_class.insert(Key::Int(idx), Value::String(b"current_page_item".to_vec()));
            } else if let Some((_, parent_id)) = current_info
                && page_id == parent_id
            {
                css_class.insert(
                    Key::Int(idx),
                    Value::String(b"current_page_parent".to_vec()),
                );
            }
        } else if self.page_for_posts == page_id {
            css_class.insert(
                Key::Int(idx),
                Value::String(b"current_page_parent".to_vec()),
            );
        }

        let filtered_classes = apply_filters(
            ctx,
            "page_css_class",
            Value::Array(css_class),
            &[
                page.clone(),
                Value::Int(depth),
                args.clone(),
                Value::Int(current_object_id),
            ],
        );
        let class_str = join_php_array(&filtered_classes, b" ");
        let css_classes = if !class_str.is_empty() && class_str != b"0" {
            let mut s = b" class=\"".to_vec();
            s.extend_from_slice(
                &esc_attr(ctx, &class_str)
                    .map(|v| v.to_string_bytes())
                    .unwrap_or_default(),
            );
            s.push(b'"');
            s
        } else {
            Vec::new()
        };

        let mut post_title = prop(page, "post_title").to_string_bytes();
        if post_title.is_empty() {
            post_title = format!("#{page_id} (no title)").into_bytes();
        }

        let link_before = {
            let v = prop(args, "link_before");
            if php_empty(&v) {
                Vec::new()
            } else {
                v.to_string_bytes()
            }
        };
        let link_after = {
            let v = prop(args, "link_after");
            if php_empty(&v) {
                Vec::new()
            } else {
                v.to_string_bytes()
            }
        };

        let mut atts = PhpArray::new();
        atts.insert(key("href"), Value::String(get_permalink(page_id)));
        atts.insert(
            key("aria-current"),
            Value::String(if page_id == current_object_id {
                b"page".to_vec()
            } else {
                Vec::new()
            }),
        );
        let atts = apply_filters(
            ctx,
            "page_menu_link_attributes",
            Value::Array(atts),
            &[
                page.clone(),
                Value::Int(depth),
                args.clone(),
                Value::Int(current_object_id),
            ],
        );
        let mut attributes = Vec::new();
        if let Value::Array(arr) = atts {
            for (k, v) in arr.iter() {
                if matches!(
                    v,
                    Value::Bool(false) | Value::Null | Value::Array(_) | Value::Object { .. }
                ) {
                    continue;
                }
                let val_bytes = v.to_string_bytes();
                if val_bytes.is_empty() {
                    continue;
                }
                let attr_name = match k {
                    Key::String(s) => s.clone(),
                    Key::Int(n) => n.to_string().into_bytes(),
                };
                let escaped = if attr_name.as_slice() == b"href" {
                    esc_url(
                        ctx,
                        Value::String(val_bytes),
                        Value::Null,
                        Value::String(b"display".to_vec()),
                    )
                    .map(|x| x.to_string_bytes())
                    .unwrap_or_default()
                } else {
                    esc_attr(ctx, &val_bytes)
                        .map(|x| x.to_string_bytes())
                        .unwrap_or_default()
                };
                attributes.push(b' ');
                attributes.extend_from_slice(&attr_name);
                attributes.extend_from_slice(b"=\"");
                attributes.extend_from_slice(&escaped);
                attributes.push(b'"');
            }
        }

        let title = apply_filters(
            ctx,
            "the_title",
            Value::String(post_title),
            &[Value::Int(page_id)],
        )
        .to_string_bytes();

        output.extend_from_slice(&indent);
        output.extend_from_slice(b"<li");
        output.extend_from_slice(&css_classes);
        output.extend_from_slice(b"><a");
        output.extend_from_slice(&attributes);
        output.push(b'>');
        output.extend_from_slice(&link_before);
        output.extend_from_slice(&title);
        output.extend_from_slice(&link_after);
        output.extend_from_slice(b"</a>");

        let show_date = prop(args, "show_date");
        if !php_empty(&show_date) {
            let time = if show_date == Value::String(b"modified".to_vec()) {
                prop(page, "post_modified").to_string_bytes()
            } else {
                prop(page, "post_date").to_string_bytes()
            };
            let date_format_val = prop(args, "date_format");
            let date_format = if php_empty(&date_format_val) {
                Vec::new()
            } else {
                date_format_val.to_string_bytes()
            };
            output.push(b' ');
            output.extend_from_slice(&format_date(&date_format, &time));
        }
    }

    /// `Walker_Page::end_el( &$output, $data_object, $depth = 0, $args = array() )`
    pub fn end_el(&self, output: &mut Vec<u8>, args: &Value) {
        let n: &[u8] = if is_preserve_spacing(args) {
            b"\n"
        } else {
            b""
        };
        output.extend_from_slice(b"</li>");
        output.extend_from_slice(n);
    }
}

// =========================================================================
// Walker_PageDropdown (wp-includes/class-walker-page-dropdown.php)
// =========================================================================

pub struct WalkerPageDropdown;

impl WalkerPageDropdown {
    /// `Walker_PageDropdown::start_el( &$output, $data_object, $depth = 0, $args = array(), $current_object_id = 0 )`
    pub fn start_el<C: HookContext + EscapeContext>(
        ctx: &mut C,
        output: &mut Vec<u8>,
        page: &Value,
        depth: i64,
        args: &Value,
    ) {
        let pad = repeat_bytes(b"&nbsp;", (depth.max(0) as usize) * 3);
        let value_field = {
            let vf = prop(args, "value_field");
            let vf_str = String::from_utf8_lossy(&vf.to_string_bytes()).into_owned();
            if vf != Value::Null && !vf_str.is_empty() && prop_exists(page, &vf_str) {
                vf_str
            } else {
                "ID".to_string()
            }
        };
        let option_val = prop(page, &value_field).to_string_bytes();
        let escaped_val = esc_attr(ctx, &option_val)
            .map(|v| v.to_string_bytes())
            .unwrap_or_default();

        output.extend_from_slice(format!("\t<option class=\"level-{depth}\" value=\"").as_bytes());
        output.extend_from_slice(&escaped_val);
        output.push(b'"');

        let page_id = prop(page, "ID").to_int();
        let selected = prop(args, "selected").to_int();
        if page_id == selected {
            output.extend_from_slice(b" selected=\"selected\"");
        }
        output.push(b'>');

        let mut title = prop(page, "post_title").to_string_bytes();
        if title.is_empty() {
            title = format!("#{page_id} (no title)").into_bytes();
        }
        let title = apply_filters(
            ctx,
            "list_pages",
            Value::String(title),
            std::slice::from_ref(page),
        )
        .to_string_bytes();
        let escaped_title = esc_html(ctx, &title)
            .map(|v| v.to_string_bytes())
            .unwrap_or_default();

        output.extend_from_slice(&pad);
        output.extend_from_slice(&escaped_title);
        output.extend_from_slice(b"</option>\n");
    }
}

// =========================================================================
// formatting.php remaining: wp_enqueue_emoji_styles, print_emoji_detection_script
// =========================================================================

pub const EMOJI_STYLES_CSS: &[u8] = b"\n\timg.wp-smiley, img.emoji {\n\t\tdisplay: inline !important;\n\t\tborder: none !important;\n\t\tbox-shadow: none !important;\n\t\theight: 1em !important;\n\t\twidth: 1em !important;\n\t\tmargin: 0 0.07em !important;\n\t\tvertical-align: -0.1em !important;\n\t\tbackground: none !important;\n\t\tpadding: 0 !important;\n\t}";

/// `wp_enqueue_emoji_styles()` (`wp-includes/formatting.php`).
/// Returns `Some(EMOJI_STYLES_CSS)` when `print_emoji_styles` was hooked on `$action`
/// (and removes it), or `None` when unhooked.
pub fn wp_enqueue_emoji_styles<C: HookContext>(ctx: &mut C, is_admin: bool) -> Option<Vec<u8>> {
    let action = if is_admin {
        "admin_print_styles"
    } else {
        "wp_print_styles"
    };
    let has = ctx.hooks().has(action, Some("print_emoji_styles"), None);
    if !has.to_bool() {
        return None;
    }
    // remove_action( $action, 'print_emoji_styles' ) uses the default priority of 10.
    ctx.hooks().remove(action, "print_emoji_styles", 10);
    Some(EMOJI_STYLES_CSS.to_vec())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmojiScriptAction {
    AlreadyPrinted,
    PrintedNow,
    Hooked(&'static str),
}

/// `print_emoji_detection_script()` (`wp-includes/formatting.php`).
pub fn print_emoji_detection_script<C: HookContext>(
    ctx: &mut C,
    printed: &mut bool,
    is_admin: bool,
) -> EmojiScriptAction {
    if *printed {
        return EmojiScriptAction::AlreadyPrinted;
    }
    *printed = true;
    let footer_hook = if is_admin {
        "admin_print_footer_scripts"
    } else {
        "wp_print_footer_scripts"
    };
    if ctx.hooks().did_action(footer_hook) > 0 {
        EmojiScriptAction::PrintedNow
    } else {
        EmojiScriptAction::Hooked(footer_hook)
    }
}

// =========================================================================
// link-template.php remaining (7 functions)
// =========================================================================

/// `get_theme_file_path( $file = '' )`
pub fn get_theme_file_path<C: HookContext>(
    ctx: &mut C,
    file: &[u8],
    stylesheet_dir: &[u8],
    template_dir: &[u8],
) -> Vec<u8> {
    let trimmed = trim_leading_slashes(file);
    let path = if trimmed.is_empty() || trimmed == b"0" {
        stylesheet_dir.to_vec()
    } else if stylesheet_dir != template_dir {
        let mut child = stylesheet_dir.to_vec();
        child.push(b'/');
        child.extend_from_slice(trimmed);
        if Path::new(&String::from_utf8_lossy(&child).into_owned()).exists() {
            child
        } else {
            let mut parent = template_dir.to_vec();
            parent.push(b'/');
            parent.extend_from_slice(trimmed);
            parent
        }
    } else {
        let mut parent = template_dir.to_vec();
        parent.push(b'/');
        parent.extend_from_slice(trimmed);
        parent
    };
    apply_filters(
        ctx,
        "theme_file_path",
        Value::String(path),
        &[Value::String(trimmed.to_vec())],
    )
    .to_string_bytes()
}

/// `get_parent_theme_file_path( $file = '' )`
pub fn get_parent_theme_file_path<C: HookContext>(
    ctx: &mut C,
    file: &[u8],
    template_dir: &[u8],
) -> Vec<u8> {
    let trimmed = trim_leading_slashes(file);
    let path = if trimmed.is_empty() || trimmed == b"0" {
        template_dir.to_vec()
    } else {
        let mut parent = template_dir.to_vec();
        parent.push(b'/');
        parent.extend_from_slice(trimmed);
        parent
    };
    apply_filters(
        ctx,
        "parent_theme_file_path",
        Value::String(path),
        &[Value::String(trimmed.to_vec())],
    )
    .to_string_bytes()
}

fn trim_leading_slashes(s: &[u8]) -> &[u8] {
    let mut i = 0;
    while i < s.len() && s[i] == b'/' {
        i += 1;
    }
    &s[i..]
}

/// `edit_bookmark_link( $link = '', $before = '', $after = '', $bookmark = null )`
#[allow(clippy::too_many_arguments)]
pub fn edit_bookmark_link<C: HookContext + UrlContext>(
    ctx: &mut C,
    link: &[u8],
    before: &[u8],
    after: &[u8],
    can_manage_links: bool,
    bookmark_id: i64,
    edit_url: &[u8],
) -> Vec<u8> {
    if !can_manage_links {
        return Vec::new();
    }
    let label = if link.is_empty() || link == b"0" {
        b"Edit This".as_slice()
    } else {
        link
    };
    let escaped_url = esc_url(
        ctx,
        Value::String(edit_url.to_vec()),
        Value::Null,
        Value::String(b"display".to_vec()),
    )
    .map(|v| v.to_string_bytes())
    .unwrap_or_default();
    let mut anchor = b"<a href=\"".to_vec();
    anchor.extend_from_slice(&escaped_url);
    anchor.extend_from_slice(b"\">");
    anchor.extend_from_slice(label);
    anchor.extend_from_slice(b"</a>");

    let filtered = apply_filters(
        ctx,
        "edit_bookmark_link",
        Value::String(anchor),
        &[Value::Int(bookmark_id)],
    )
    .to_string_bytes();

    let mut out = before.to_vec();
    out.extend_from_slice(&filtered);
    out.extend_from_slice(after);
    out
}

fn php_empty_bytes(s: &[u8]) -> bool {
    s.is_empty() || s == b"0"
}

/// `_navigation_markup( $links, $css_class, $screen_reader_text, $aria_label )`
fn navigation_markup<C: HookContext + EscapeContext>(
    ctx: &mut C,
    links: &[u8],
    css_class: &[u8],
    screen_reader_text: &[u8],
    aria_label: &[u8],
) -> Vec<u8> {
    let screen_reader_text: &[u8] = if php_empty_bytes(screen_reader_text) {
        b"Posts navigation"
    } else {
        screen_reader_text
    };
    let aria_label: &[u8] = if php_empty_bytes(aria_label) {
        screen_reader_text
    } else {
        aria_label
    };
    let default_template = b"\n\t<nav class=\"navigation %1$s\" aria-label=\"%4$s\">\n\t\t<h2 class=\"screen-reader-text\">%2$s</h2>\n\t\t<div class=\"nav-links\">%3$s</div>\n\t</nav>";
    let template = apply_filters(
        ctx,
        "navigation_markup_template",
        Value::String(default_template.to_vec()),
        &[Value::String(css_class.to_vec())],
    )
    .to_string_bytes();

    let c_class = sanitize_html_class(ctx, css_class);
    let c_srt = esc_html(ctx, screen_reader_text)
        .map(|v| v.to_string_bytes())
        .unwrap_or_default();
    let c_aria = esc_attr(ctx, aria_label)
        .map(|v| v.to_string_bytes())
        .unwrap_or_default();
    sprintf_positional(&template, &[&c_class, &c_srt, links, &c_aria])
}

/// `sprintf()` restricted to `%%` and `%N$s`, which is all the navigation templates use.
fn sprintf_positional(template: &[u8], args: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(template.len() + 64);
    let mut i = 0;
    while i < template.len() {
        if template[i] == b'%' {
            if template.get(i + 1) == Some(&b'%') {
                out.push(b'%');
                i += 2;
                continue;
            }
            let mut j = i + 1;
            while j < template.len() && template[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 1 && template.get(j) == Some(&b'$') && template.get(j + 1) == Some(&b's') {
                let n: usize = std::str::from_utf8(&template[i + 1..j])
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                if n >= 1 && n <= args.len() {
                    out.extend_from_slice(args[n - 1]);
                    i = j + 2;
                    continue;
                }
            }
        }
        out.push(template[i]);
        i += 1;
    }
    out
}

/// `sanitize_html_class( $classname )` with the `sanitize_html_class` filter.
pub(crate) fn sanitize_html_class<C: HookContext>(ctx: &mut C, raw: &[u8]) -> Vec<u8> {
    let mut stripped = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%'
            && i + 2 < raw.len()
            && raw[i + 1].is_ascii_hexdigit()
            && raw[i + 2].is_ascii_hexdigit()
        {
            i += 3;
            continue;
        }
        stripped.push(raw[i]);
        i += 1;
    }
    let sanitized: Vec<u8> = stripped
        .into_iter()
        .filter(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
        .collect();
    apply_filters(
        ctx,
        "sanitize_html_class",
        Value::String(sanitized),
        &[Value::String(raw.to_vec()), Value::String(Vec::new())],
    )
    .to_string_bytes()
}

/// `get_the_comments_navigation( $args = array() )`
pub fn get_the_comments_navigation<C, P, N>(
    ctx: &mut C,
    args: &Value,
    comment_pages_count: i64,
    mut get_prev_link: P,
    mut get_next_link: N,
) -> Vec<u8>
where
    C: HookContext + EscapeContext,
    P: FnMut(&[u8]) -> Vec<u8>,
    N: FnMut(&[u8]) -> Vec<u8>,
{
    if comment_pages_count <= 1 {
        return Vec::new();
    }
    let mut parsed = wp_parse_args(ctx, args, &Value::Null);
    let has_srt = parsed
        .get(&key("screen_reader_text"))
        .is_some_and(|v| !php_empty(v));
    let has_aria = parsed
        .get(&key("aria_label"))
        .is_some_and(|v| !php_empty(v));
    if has_srt
        && !has_aria
        && let Some(srt) = parsed.get(&key("screen_reader_text")).cloned()
    {
        parsed.insert(key("aria_label"), srt);
    }
    let mut defaults = PhpArray::new();
    defaults.insert(key("prev_text"), Value::String(b"Older comments".to_vec()));
    defaults.insert(key("next_text"), Value::String(b"Newer comments".to_vec()));
    defaults.insert(
        key("screen_reader_text"),
        Value::String(b"Comments navigation".to_vec()),
    );
    defaults.insert(key("aria_label"), Value::String(b"Comments".to_vec()));
    defaults.insert(key("class"), Value::String(b"comment-navigation".to_vec()));
    let merged = wp_parse_args(ctx, &Value::Array(parsed), &Value::Array(defaults));

    let prev_text = merged
        .get(&key("prev_text"))
        .map_or_else(Vec::new, Value::to_string_bytes);
    let next_text = merged
        .get(&key("next_text"))
        .map_or_else(Vec::new, Value::to_string_bytes);
    let prev_link = get_prev_link(&prev_text);
    let next_link = get_next_link(&next_text);

    let mut navigation = Vec::new();
    if !prev_link.is_empty() && prev_link != b"0" {
        navigation.extend_from_slice(b"<div class=\"nav-previous\">");
        navigation.extend_from_slice(&prev_link);
        navigation.extend_from_slice(b"</div>");
    }
    if !next_link.is_empty() && next_link != b"0" {
        navigation.extend_from_slice(b"<div class=\"nav-next\">");
        navigation.extend_from_slice(&next_link);
        navigation.extend_from_slice(b"</div>");
    }

    let class = merged
        .get(&key("class"))
        .map_or_else(Vec::new, Value::to_string_bytes);
    let srt = merged
        .get(&key("screen_reader_text"))
        .map_or_else(Vec::new, Value::to_string_bytes);
    let aria = merged
        .get(&key("aria_label"))
        .map_or_else(Vec::new, Value::to_string_bytes);
    navigation_markup(ctx, &navigation, &class, &srt, &aria)
}

/// `the_comments_navigation( $args = array() )`
pub fn the_comments_navigation<C, P, N>(
    ctx: &mut C,
    args: &Value,
    comment_pages_count: i64,
    get_prev_link: P,
    get_next_link: N,
) -> Vec<u8>
where
    C: HookContext + EscapeContext,
    P: FnMut(&[u8]) -> Vec<u8>,
    N: FnMut(&[u8]) -> Vec<u8>,
{
    get_the_comments_navigation(ctx, args, comment_pages_count, get_prev_link, get_next_link)
}

/// `get_the_comments_pagination( $args = array() )`
pub fn get_the_comments_pagination<C, F>(
    ctx: &mut C,
    args: &Value,
    mut paginate_links: F,
) -> Vec<u8>
where
    C: HookContext + EscapeContext,
    F: FnMut(&PhpArray) -> Vec<u8>,
{
    let mut parsed = wp_parse_args(ctx, args, &Value::Null);
    let has_srt = parsed
        .get(&key("screen_reader_text"))
        .is_some_and(|v| !php_empty(v));
    let has_aria = parsed
        .get(&key("aria_label"))
        .is_some_and(|v| !php_empty(v));
    if has_srt
        && !has_aria
        && let Some(srt) = parsed.get(&key("screen_reader_text")).cloned()
    {
        parsed.insert(key("aria_label"), srt);
    }
    let mut defaults = PhpArray::new();
    defaults.insert(
        key("screen_reader_text"),
        Value::String(b"Comments pagination".to_vec()),
    );
    defaults.insert(
        key("aria_label"),
        Value::String(b"Comments pagination".to_vec()),
    );
    defaults.insert(key("class"), Value::String(b"comments-pagination".to_vec()));
    let mut merged = wp_parse_args(ctx, &Value::Array(parsed), &Value::Array(defaults));
    merged.insert(key("echo"), Value::Bool(false));
    if merged.get(&key("type")) == Some(&Value::String(b"array".to_vec())) {
        merged.insert(key("type"), Value::String(b"plain".to_vec()));
    }

    let links = paginate_links(&merged);
    if links.is_empty() || links == b"0" {
        return Vec::new();
    }
    let class = merged
        .get(&key("class"))
        .map_or_else(Vec::new, Value::to_string_bytes);
    let srt = merged
        .get(&key("screen_reader_text"))
        .map_or_else(Vec::new, Value::to_string_bytes);
    let aria = merged
        .get(&key("aria_label"))
        .map_or_else(Vec::new, Value::to_string_bytes);
    navigation_markup(ctx, &links, &class, &srt, &aria)
}

/// `the_comments_pagination( $args = array() )`
pub fn the_comments_pagination<C, F>(ctx: &mut C, args: &Value, paginate_links: F) -> Vec<u8>
where
    C: HookContext + EscapeContext,
    F: FnMut(&PhpArray) -> Vec<u8>,
{
    get_the_comments_pagination(ctx, args, paginate_links)
}
