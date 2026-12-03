//! `wp-includes/class-walker-nav-menu.php` (Walker_Nav_Menu) and
//! `wp-includes/nav-menu-template.php` helpers (`_nav_menu_item_id_use_once`,
//! `wp_nav_menu_remove_menu_item_has_children_class`).

use wprs_formatting::escaping::{EscapeContext, esc_attr};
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
        Value::Object { properties, .. } | Value::Array(properties) => {
            properties.get(&key(name)).cloned().unwrap_or(Value::Null)
        }
        _ => Value::Null,
    }
}

fn is_discard_spacing(args: &Value) -> bool {
    prop(args, "item_spacing") == Value::String(b"discard".to_vec())
}

fn repeat_bytes(pat: &[u8], count: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(pat.len() * count);
    for _ in 0..count {
        out.extend_from_slice(pat);
    }
    out
}

/// `wp-includes/class-walker-nav-menu.php`
#[derive(Debug, Clone)]
pub struct WalkerNavMenu {
    pub privacy_policy_url: Vec<u8>,
    pub apply_core_filters: bool,
}

impl WalkerNavMenu {
    /// `Walker_Nav_Menu::__construct()`
    pub fn new(privacy_policy_url: Vec<u8>) -> Self {
        Self {
            privacy_policy_url,
            apply_core_filters: false,
        }
    }

    /// `Walker_Nav_Menu::build_atts( $atts = array() )`
    pub fn build_atts<C: HookContext + EscapeContext + UrlContext>(
        ctx: &mut C,
        atts: &PhpArray,
    ) -> Vec<u8> {
        let mut attribute_string = Vec::new();
        for (attr_key, value) in atts.iter() {
            if matches!(
                value,
                Value::Bool(false) | Value::Null | Value::Array(_) | Value::Object { .. }
            ) {
                continue;
            }
            let val_bytes = value.to_string_bytes();
            if val_bytes.is_empty() {
                continue;
            }
            let attr_name = match attr_key {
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
                .map(|v| v.to_string_bytes())
                .unwrap_or_default()
            } else {
                esc_attr(ctx, &val_bytes)
                    .map(|v| v.to_string_bytes())
                    .unwrap_or_default()
            };
            attribute_string.push(b' ');
            attribute_string.extend_from_slice(&attr_name);
            attribute_string.extend_from_slice(b"=\"");
            attribute_string.extend_from_slice(&escaped);
            attribute_string.push(b'"');
        }
        attribute_string
    }

    /// `Walker_Nav_Menu::start_lvl( &$output, $depth = 0, $args = null )`
    pub fn start_lvl<C: HookContext + EscapeContext + UrlContext>(
        &self,
        ctx: &mut C,
        output: &mut Vec<u8>,
        depth: i64,
        args: &Value,
    ) {
        let (t, n): (&[u8], &[u8]) = if is_discard_spacing(args) {
            (b"", b"")
        } else {
            (b"\t", b"\n")
        };
        let indent = repeat_bytes(t, depth.max(0) as usize);

        let mut classes = PhpArray::new();
        classes.insert(Key::Int(0), Value::String(b"sub-menu".to_vec()));
        let filtered_classes = apply_filters(
            ctx,
            "nav_menu_submenu_css_class",
            Value::Array(classes),
            &[args.clone(), Value::Int(depth)],
        );
        let class_names = join_php_array(&filtered_classes, b" ");

        let mut atts = PhpArray::new();
        atts.insert(
            key("class"),
            Value::String(if !class_names.is_empty() && class_names != b"0" {
                class_names
            } else {
                Vec::new()
            }),
        );
        let filtered_atts = apply_filters(
            ctx,
            "nav_menu_submenu_attributes",
            Value::Array(atts),
            &[args.clone(), Value::Int(depth)],
        );
        let attributes = match filtered_atts {
            Value::Array(a) => Self::build_atts(ctx, &a),
            _ => Vec::new(),
        };

        output.extend_from_slice(n);
        output.extend_from_slice(&indent);
        output.extend_from_slice(b"<ul");
        output.extend_from_slice(&attributes);
        output.extend_from_slice(b">");
        output.extend_from_slice(n);
    }

    /// `Walker_Nav_Menu::end_lvl( &$output, $depth = 0, $args = null )`
    pub fn end_lvl(&self, output: &mut Vec<u8>, depth: i64, args: &Value) {
        let (t, n): (&[u8], &[u8]) = if is_discard_spacing(args) {
            (b"", b"")
        } else {
            (b"\t", b"\n")
        };
        let indent = repeat_bytes(t, depth.max(0) as usize);
        output.extend_from_slice(&indent);
        output.extend_from_slice(b"</ul>");
        output.extend_from_slice(n);
    }

    /// `Walker_Nav_Menu::start_el( &$output, $data_object, $depth = 0, $args = null, $current_object_id = 0 )`
    pub fn start_el<C: HookContext + EscapeContext + UrlContext>(
        &self,
        ctx: &mut C,
        output: &mut Vec<u8>,
        menu_item: &Value,
        depth: i64,
        args: &Value,
    ) {
        let mut unused_ids = Vec::new();
        self.start_el_with_used_ids(ctx, output, menu_item, depth, args, &mut unused_ids);
    }

    /// `Walker_Nav_Menu::start_el` with optional core default-filters
    /// (`wp_nav_menu_remove_menu_item_has_children_class` and `_nav_menu_item_id_use_once`).
    pub fn start_el_with_used_ids<C: HookContext + EscapeContext + UrlContext>(
        &self,
        ctx: &mut C,
        output: &mut Vec<u8>,
        menu_item: &Value,
        depth: i64,
        args: &Value,
        used_ids: &mut Vec<Value>,
    ) {
        let (t, _n): (&[u8], &[u8]) = if is_discard_spacing(args) {
            (b"", b"")
        } else {
            (b"\t", b"\n")
        };
        let indent = if depth > 0 {
            repeat_bytes(t, depth as usize)
        } else {
            Vec::new()
        };

        let raw_classes = prop(menu_item, "classes");
        let mut classes = PhpArray::new();
        let mut next_idx = 0i64;
        if !php_empty(&raw_classes) {
            match raw_classes {
                Value::Array(arr) => {
                    for (k, v) in arr.iter() {
                        if let Key::Int(i) = k
                            && *i >= next_idx
                        {
                            next_idx = i + 1;
                        }
                        classes.insert(k.clone(), v.clone());
                    }
                }
                other => {
                    classes.insert(Key::Int(0), other);
                    next_idx = 1;
                }
            }
        }
        let item_id = prop(menu_item, "ID");
        let mut id_class = b"menu-item-".to_vec();
        id_class.extend_from_slice(&item_id.to_string_bytes());
        classes.insert(Key::Int(next_idx), Value::String(id_class.clone()));

        let args = apply_filters(
            ctx,
            "nav_menu_item_args",
            args.clone(),
            &[menu_item.clone(), Value::Int(depth)],
        );

        let mut filtered_non_empty = PhpArray::new();
        for (k, v) in classes.iter() {
            if !php_empty(v) {
                filtered_non_empty.insert(k.clone(), v.clone());
            }
        }
        if self.apply_core_filters {
            filtered_non_empty = wp_nav_menu_remove_menu_item_has_children_class(
                &filtered_non_empty,
                &args,
                &Value::Int(depth),
            );
        }
        let css_classes = apply_filters(
            ctx,
            "nav_menu_css_class",
            Value::Array(filtered_non_empty),
            &[menu_item.clone(), args.clone(), Value::Int(depth)],
        );
        let class_names = join_php_array(&css_classes, b" ");

        let initial_id = if self.apply_core_filters {
            nav_menu_item_id_use_once(used_ids, &Value::String(id_class), menu_item)
        } else {
            Value::String(id_class)
        };
        let id = apply_filters(
            ctx,
            "nav_menu_item_id",
            initial_id,
            &[menu_item.clone(), args.clone(), Value::Int(depth)],
        );
        let mut li_atts = PhpArray::new();
        li_atts.insert(
            key("id"),
            if !php_empty(&id) {
                id
            } else {
                Value::String(Vec::new())
            },
        );
        li_atts.insert(
            key("class"),
            Value::String(if !class_names.is_empty() && class_names != b"0" {
                class_names
            } else {
                Vec::new()
            }),
        );
        let li_atts = apply_filters(
            ctx,
            "nav_menu_item_attributes",
            Value::Array(li_atts),
            &[menu_item.clone(), args.clone(), Value::Int(depth)],
        );
        let li_attributes = match li_atts {
            Value::Array(a) => Self::build_atts(ctx, &a),
            _ => Vec::new(),
        };

        output.extend_from_slice(&indent);
        output.extend_from_slice(b"<li");
        output.extend_from_slice(&li_attributes);
        output.push(b'>');

        let raw_title = prop(menu_item, "title");
        let the_title_filtered = apply_filters(
            ctx,
            "the_title",
            raw_title.clone(),
            std::slice::from_ref(&item_id),
        );
        let title = apply_filters(
            ctx,
            "nav_menu_item_title",
            the_title_filtered.clone(),
            &[menu_item.clone(), args.clone(), Value::Int(depth)],
        );

        let mut atts = PhpArray::new();
        let target = prop(menu_item, "target");
        atts.insert(
            key("target"),
            if !php_empty(&target) {
                target
            } else {
                Value::String(Vec::new())
            },
        );
        let xfn = prop(menu_item, "xfn");
        let mut rel_bytes = if !php_empty(&xfn) {
            xfn.to_string_bytes()
        } else {
            Vec::new()
        };

        let url = prop(menu_item, "url");
        let href_bytes = if !php_empty(&url) {
            let u = url.to_string_bytes();
            if u == self.privacy_policy_url {
                if rel_bytes.is_empty() || rel_bytes == b"0" {
                    rel_bytes = b"privacy-policy".to_vec();
                } else {
                    rel_bytes.extend_from_slice(b" privacy-policy");
                }
            }
            u
        } else {
            Vec::new()
        };
        atts.insert(key("rel"), Value::String(rel_bytes));
        atts.insert(key("href"), Value::String(href_bytes));

        let is_current = prop(menu_item, "current").to_bool();
        atts.insert(
            key("aria-current"),
            Value::String(if is_current {
                b"page".to_vec()
            } else {
                Vec::new()
            }),
        );

        let attr_title = prop(menu_item, "attr_title");
        let norm_lower = |b: &[u8]| {
            let trimmed = trim_php_ws(b);
            trimmed.to_ascii_lowercase()
        };
        let title_attr = if !php_empty(&attr_title) {
            let at = attr_title.to_string_bytes();
            let at_l = norm_lower(&at);
            let raw_l = norm_lower(&raw_title.to_string_bytes());
            let tf_l = norm_lower(&the_title_filtered.to_string_bytes());
            let f_l = norm_lower(&title.to_string_bytes());
            if at_l != raw_l && at_l != tf_l && at_l != f_l {
                at
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };
        atts.insert(key("title"), Value::String(title_attr));

        let atts = apply_filters(
            ctx,
            "nav_menu_link_attributes",
            Value::Array(atts),
            &[menu_item.clone(), args.clone(), Value::Int(depth)],
        );
        let attributes = match atts {
            Value::Array(a) => Self::build_atts(ctx, &a),
            _ => Vec::new(),
        };

        let mut item_output = Vec::new();
        item_output.extend_from_slice(&prop(&args, "before").to_string_bytes());
        item_output.extend_from_slice(b"<a");
        item_output.extend_from_slice(&attributes);
        item_output.push(b'>');
        item_output.extend_from_slice(&prop(&args, "link_before").to_string_bytes());
        item_output.extend_from_slice(&title.to_string_bytes());
        item_output.extend_from_slice(&prop(&args, "link_after").to_string_bytes());
        item_output.extend_from_slice(b"</a>");
        item_output.extend_from_slice(&prop(&args, "after").to_string_bytes());

        let final_item = apply_filters(
            ctx,
            "walker_nav_menu_start_el",
            Value::String(item_output),
            &[menu_item.clone(), Value::Int(depth), args],
        );
        output.extend_from_slice(&final_item.to_string_bytes());
    }

    /// `Walker_Nav_Menu::end_el( &$output, $data_object, $depth = 0, $args = null )`
    pub fn end_el(&self, output: &mut Vec<u8>, args: &Value) {
        let n: &[u8] = if is_discard_spacing(args) { b"" } else { b"\n" };
        output.extend_from_slice(b"</li>");
        output.extend_from_slice(n);
    }
}

fn trim_php_ws(bytes: &[u8]) -> &[u8] {
    let is_ws = |b: u8| matches!(b, b' ' | b'\n' | b'\r' | b'\t' | 0x0b | 0x00);
    let start = bytes.iter().position(|&b| !is_ws(b)).unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|&b| !is_ws(b))
        .map_or(start, |i| i + 1);
    &bytes[start..end]
}

fn join_php_array(val: &Value, sep: &[u8]) -> Vec<u8> {
    let Value::Array(arr) = val else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (i, (_, v)) in arr.iter().enumerate() {
        if i > 0 {
            out.extend_from_slice(sep);
        }
        out.extend_from_slice(&v.to_string_bytes());
    }
    out
}

/// `nav-menu-template.php::_nav_menu_item_id_use_once( $id, $item )`
pub fn nav_menu_item_id_use_once(used_ids: &mut Vec<Value>, id: &Value, item: &Value) -> Value {
    let item_id = prop(item, "ID");
    if used_ids.iter().any(|u| u == &item_id) {
        return Value::String(Vec::new());
    }
    used_ids.push(item_id);
    id.clone()
}

/// `nav-menu-template.php::wp_nav_menu_remove_menu_item_has_children_class( $classes, $menu_item, $args = false, $depth = false )`
pub fn wp_nav_menu_remove_menu_item_has_children_class(
    classes: &PhpArray,
    args: &Value,
    depth: &Value,
) -> PhpArray {
    if *depth == Value::Bool(false) || *args == Value::Bool(false) {
        return classes.clone();
    }
    let max_depth = match prop(args, "depth") {
        Value::Null => 0,
        other => other.to_int(),
    };
    let depth_1 = depth.to_int() + 1;
    if max_depth == 0 {
        return classes.clone();
    }
    if max_depth == -1 || depth_1 >= max_depth {
        let mut out = PhpArray::new();
        for (k, v) in classes.iter() {
            if v.to_string_bytes() != b"menu-item-has-children" {
                out.insert(k.clone(), v.clone());
            }
        }
        return out;
    }
    classes.clone()
}
