//! Ports of:
//! - `wp-admin/includes/class-walker-category-checklist.php` (`Walker_Category_Checklist`)
//! - `wp-admin/includes/class-walker-nav-menu-checklist.php` (`Walker_Nav_Menu_Checklist`)
//! - `wp-admin/includes/class-walker-nav-menu-edit.php` (`start_lvl`, `end_lvl`)
//! - `wp-includes/class-wp-theme.php` (`WP_Theme::_name_sort_i18n`)
//!
//! The per-request globals the pinned code reads (`$_nav_menu_placeholder`,
//! `$nav_menu_selected_id`, the `wp_unique_prefixed_id()` counters) are passed in.

use std::cmp::Ordering;
use std::collections::HashMap;
use wprs_formatting::escaping::{EscapeContext, esc_attr_value, esc_html_value};
use wprs_formatting::url::{UrlContext, esc_url};
use wprs_hooks::{HookContext, apply_filters};
use wprs_php::functions::strnatcmp_ex;
use wprs_php::functions_php::wp_unique_prefixed_id;
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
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

/// PHP `isset( $v->name )`.
fn prop_isset(v: &Value, name: &str) -> bool {
    prop(v, name) != Value::Null
}

fn php_empty(v: &Value) -> bool {
    match v {
        Value::Array(a) => a.is_empty(),
        Value::Object { .. } => false,
        other => !other.to_bool(),
    }
}

fn indent(depth: i64) -> Vec<u8> {
    b"\t".repeat(depth.max(0) as usize)
}

/// `__checked_selected_helper( $helper, $current, false, $type )`
fn checked_selected(helper: &Value, current: &Value, kind: &str) -> Vec<u8> {
    if helper.to_string_bytes() == current.to_string_bytes() {
        format!(" {kind}='{kind}'").into_bytes()
    } else {
        Vec::new()
    }
}

fn escaped_html<C: EscapeContext>(ctx: &mut C, value: &Value) -> Vec<u8> {
    esc_html_value(ctx, value.clone())
        .map(|v| v.to_string_bytes())
        .unwrap_or_default()
}

fn escaped_attr<C: EscapeContext>(ctx: &mut C, value: &Value) -> Vec<u8> {
    esc_attr_value(ctx, value.clone())
        .map(|v| v.to_string_bytes())
        .unwrap_or_default()
}

// =========================================================================
// Walker_Category_Checklist
// =========================================================================

pub struct WalkerCategoryChecklist;

impl WalkerCategoryChecklist {
    /// `Walker_Category_Checklist::start_lvl( &$output, $depth = 0, $args = array() )`
    pub fn start_lvl(output: &mut Vec<u8>, depth: i64, _args: &Value) {
        output.extend_from_slice(&indent(depth));
        output.extend_from_slice(b"<ul class='children'>\n");
    }

    /// `Walker_Category_Checklist::end_lvl( &$output, $depth = 0, $args = array() )`
    pub fn end_lvl(output: &mut Vec<u8>, depth: i64, _args: &Value) {
        output.extend_from_slice(&indent(depth));
        output.extend_from_slice(b"</ul>\n");
    }

    /// `Walker_Category_Checklist::start_el( &$output, $data_object, $depth = 0, $args = array(), $current_object_id = 0 )`
    pub fn start_el<C: HookContext + EscapeContext>(
        ctx: &mut C,
        output: &mut Vec<u8>,
        category: &Value,
        args: &Value,
        id_counters: &mut HashMap<Vec<u8>, i64>,
    ) {
        let taxonomy_arg = prop(args, "taxonomy");
        let taxonomy = if php_empty(&taxonomy_arg) {
            b"category".to_vec()
        } else {
            taxonomy_arg.to_string_bytes()
        };
        let name = if taxonomy == b"category" {
            b"post_category".to_vec()
        } else {
            [b"tax_input[".as_slice(), &taxonomy, b"]"].concat()
        };
        let int_list = |value: Value| -> Vec<i64> {
            match value {
                Value::Array(items) if !items.is_empty() => {
                    items.iter().map(|(_, v)| v.to_int()).collect()
                }
                _ => Vec::new(),
            }
        };
        let popular = int_list(prop(args, "popular_cats"));
        let selected = int_list(prop(args, "selected_cats"));
        let term_id_value = prop(category, "term_id");
        // in_array( $category->term_id, ..., true ): strict, so only an int matches.
        let in_list = |list: &[i64]| matches!(term_id_value, Value::Int(id) if list.contains(&id));
        let class: &[u8] = if in_list(&popular) {
            b" class=\"popular-category\""
        } else {
            b""
        };
        let term_id = term_id_value.to_string_bytes();
        let category_name = apply_filters(
            ctx,
            "the_category",
            prop(category, "name"),
            &[Value::String(Vec::new()), Value::String(Vec::new())],
        );
        let label = escaped_html(ctx, &category_name);

        if !php_empty(&prop(args, "list_only")) {
            let mut aria_checked: &[u8] = b"false";
            let mut inner_class = b"category".to_vec();
            if in_list(&selected) {
                inner_class.extend_from_slice(b" selected");
                aria_checked = b"true";
            }
            output.extend_from_slice(b"\n<li");
            output.extend_from_slice(class);
            output.extend_from_slice(b"><div class=\"");
            output.extend_from_slice(&inner_class);
            output.extend_from_slice(b"\" data-term-id=");
            output.extend_from_slice(&term_id);
            output.extend_from_slice(b" tabindex=\"0\" role=\"checkbox\" aria-checked=\"");
            output.extend_from_slice(aria_checked);
            output.extend_from_slice(b"\">");
            output.extend_from_slice(&label);
            output.extend_from_slice(b"</div>");
        } else {
            let is_selected = in_list(&selected);
            let is_disabled = !php_empty(&prop(args, "disabled"));
            let id_prefix =
                Value::String([b"in-".as_slice(), &taxonomy, b"-", &term_id, b"-"].concat());
            let li_element_id = wp_unique_prefixed_id(&id_prefix, id_counters);
            let checkbox_element_id = wp_unique_prefixed_id(&id_prefix, id_counters);
            let li_id = escaped_attr(ctx, &Value::String(li_element_id));
            let checkbox_id = escaped_attr(ctx, &Value::String(checkbox_element_id));
            output.extend_from_slice(b"\n<li id='");
            output.extend_from_slice(&li_id);
            output.push(b'\'');
            output.extend_from_slice(class);
            output.extend_from_slice(b"><label class=\"selectit\"><input value=\"");
            output.extend_from_slice(&term_id);
            output.extend_from_slice(b"\" type=\"checkbox\" name=\"");
            output.extend_from_slice(&name);
            output.extend_from_slice(b"[]\" id=\"");
            output.extend_from_slice(&checkbox_id);
            output.push(b'"');
            output.extend_from_slice(&checked_selected(
                &Value::Bool(is_selected),
                &Value::Bool(true),
                "checked",
            ));
            output.extend_from_slice(&checked_selected(
                &Value::Bool(is_disabled),
                &Value::Bool(true),
                "disabled",
            ));
            output.extend_from_slice(b" /> ");
            output.extend_from_slice(&label);
            output.extend_from_slice(b"</label>");
        }
    }

    /// `Walker_Category_Checklist::end_el( &$output, $data_object, $depth = 0, $args = array() )`
    pub fn end_el(output: &mut Vec<u8>) {
        output.extend_from_slice(b"</li>\n");
    }
}

// =========================================================================
// Walker_Nav_Menu_Checklist
// =========================================================================

/// `Walker_Nav_Menu_Checklist` over `Walker_Nav_Menu`'s `$db_fields`.
#[derive(Debug, Clone, PartialEq)]
pub struct WalkerNavMenuChecklist {
    /// `$this->db_fields`: the parent's array, or whatever truthy `$fields` was passed.
    pub db_fields: Value,
}

/// The globals `Walker_Nav_Menu_Checklist::start_el()` reads and writes.
pub struct NavChecklistGlobals<'a> {
    pub nav_menu_placeholder: &'a mut Value,
    pub nav_menu_selected_id: Value,
    pub one_theme_location_no_menus: bool,
}

impl WalkerNavMenuChecklist {
    /// `Walker_Nav_Menu_Checklist::__construct( $fields = false )`
    pub fn new(fields: &Value) -> Self {
        let mut db_fields = PhpArray::new();
        db_fields.insert(key("parent"), Value::String(b"menu_item_parent".to_vec()));
        db_fields.insert(key("id"), Value::String(b"db_id".to_vec()));
        let mut this = Self {
            db_fields: Value::Array(db_fields),
        };
        if fields.to_bool() && !php_empty(fields) {
            this.db_fields = fields.clone();
        }
        this
    }

    /// `Walker_Nav_Menu_Checklist::start_lvl( &$output, $depth = 0, $args = null )`
    pub fn start_lvl(&self, output: &mut Vec<u8>, depth: i64) {
        output.push(b'\n');
        output.extend_from_slice(&indent(depth));
        output.extend_from_slice(b"<ul class='children'>\n");
    }

    /// `Walker_Nav_Menu_Checklist::end_lvl( &$output, $depth = 0, $args = null )`
    pub fn end_lvl(&self, output: &mut Vec<u8>, depth: i64) {
        output.push(b'\n');
        output.extend_from_slice(&indent(depth));
        output.extend_from_slice(b"</ul>");
    }

    /// `Walker_Nav_Menu_Checklist::start_el( &$output, $data_object, $depth = 0, $args = null, $current_object_id = 0 )`
    pub fn start_el<C: HookContext + EscapeContext + UrlContext>(
        &self,
        ctx: &mut C,
        output: &mut Vec<u8>,
        menu_item: &Value,
        depth: i64,
        globals: &mut NavChecklistGlobals,
        mut post_states: impl FnMut(&mut C, &Value) -> Vec<u8>,
    ) {
        // $_nav_menu_placeholder = ( 0 > $_nav_menu_placeholder ) ? (int) $_nav_menu_placeholder - 1 : -1;
        let placeholder = if globals.nav_menu_placeholder.to_int() < 0
            && !matches!(globals.nav_menu_placeholder, Value::Null)
        {
            globals.nav_menu_placeholder.to_int() - 1
        } else {
            -1
        };
        *globals.nav_menu_placeholder = Value::Int(placeholder);

        let object_id = prop(menu_item, "object_id");
        let possible_object_id =
            if prop(menu_item, "post_type") == Value::String(b"nav_menu_item".to_vec()) {
                object_id.clone()
            } else {
                Value::Int(placeholder)
            };
        let id = prop(menu_item, "ID");
        let possible_db_id = if !php_empty(&id) && 0 < possible_object_id.to_int() {
            id.to_int()
        } else {
            0
        };
        let possible = possible_object_id.to_string_bytes();
        let field = |output: &mut Vec<u8>, class: &str, name: &str, value: &[u8]| {
            output.extend_from_slice(
                format!("<input type=\"hidden\" class=\"{class}\" name=\"menu-item[").as_bytes(),
            );
            output.extend_from_slice(&possible);
            output.extend_from_slice(format!("][{name}]\" value=\"").as_bytes());
            output.extend_from_slice(value);
            output.extend_from_slice(b"\" />");
        };

        output.extend_from_slice(&if depth != 0 {
            indent(depth)
        } else {
            Vec::new()
        });
        output.extend_from_slice(b"<li>");
        output.extend_from_slice(b"<label class=\"menu-item-title\">");
        output.extend_from_slice(b"<input type=\"checkbox\"");
        if !globals.one_theme_location_no_menus {
            output.extend_from_slice(&checked_selected(
                &globals.nav_menu_selected_id,
                &Value::Int(0),
                "disabled",
            ));
        }
        output.extend_from_slice(b" class=\"menu-item-checkbox");
        if !php_empty(&prop(menu_item, "front_or_home")) {
            output.extend_from_slice(b" add-to-top");
        }
        output.extend_from_slice(b"\" name=\"menu-item[");
        output.extend_from_slice(&possible);
        output.extend_from_slice(b"][menu-item-object-id]\" value=\"");
        output.extend_from_slice(&escaped_attr(ctx, &object_id));
        output.extend_from_slice(b"\" /> ");

        let label = prop(menu_item, "label");
        let mut title: Option<Value> = None;
        if !php_empty(&label) {
            title = Some(label.clone());
        } else if prop_isset(menu_item, "post_type") {
            title = Some(apply_filters(
                ctx,
                "the_title",
                prop(menu_item, "post_title"),
                std::slice::from_ref(&id),
            ));
        }
        let shown = title.unwrap_or_else(|| prop(menu_item, "title"));
        output.extend_from_slice(&escaped_html(ctx, &shown));
        if php_empty(&label)
            && prop_isset(menu_item, "post_type")
            && prop(menu_item, "post_type") == Value::String(b"page".to_vec())
        {
            output.extend_from_slice(&post_states(ctx, menu_item));
        }
        output.extend_from_slice(b"</label>");

        field(
            output,
            "menu-item-db-id",
            "menu-item-db-id",
            possible_db_id.to_string().as_bytes(),
        );
        field(
            output,
            "menu-item-object",
            "menu-item-object",
            &escaped_attr(ctx, &prop(menu_item, "object")),
        );
        field(
            output,
            "menu-item-parent-id",
            "menu-item-parent-id",
            &escaped_attr(ctx, &prop(menu_item, "menu_item_parent")),
        );
        field(
            output,
            "menu-item-type",
            "menu-item-type",
            &escaped_attr(ctx, &prop(menu_item, "type")),
        );
        field(
            output,
            "menu-item-title",
            "menu-item-title",
            &htmlspecialchars_quotes(&prop(menu_item, "title").to_string_bytes()),
        );
        let url = esc_url(
            ctx,
            prop(menu_item, "url"),
            Value::Null,
            Value::String(b"display".to_vec()),
        )
        .map(|v| v.to_string_bytes())
        .unwrap_or_default();
        field(output, "menu-item-url", "menu-item-url", &url);
        field(
            output,
            "menu-item-target",
            "menu-item-target",
            &escaped_attr(ctx, &prop(menu_item, "target")),
        );
        field(
            output,
            "menu-item-attr-title",
            "menu-item-attr-title",
            &htmlspecialchars_quotes(&prop(menu_item, "attr_title").to_string_bytes()),
        );
        let classes = match prop(menu_item, "classes") {
            Value::Array(items) => items
                .iter()
                .map(|(_, v)| v.to_string_bytes())
                .collect::<Vec<_>>()
                .join(&b' '),
            other => other.to_string_bytes(),
        };
        field(
            output,
            "menu-item-classes",
            "menu-item-classes",
            &htmlspecialchars_quotes(&classes),
        );
        field(
            output,
            "menu-item-xfn",
            "menu-item-xfn",
            &htmlspecialchars_quotes(&prop(menu_item, "xfn").to_string_bytes()),
        );
    }
}

/// `htmlspecialchars( $s, ENT_QUOTES )` with the default double-encoding and UTF-8.
fn htmlspecialchars_quotes(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    for b in input {
        match b {
            b'&' => out.extend_from_slice(b"&amp;"),
            b'"' => out.extend_from_slice(b"&quot;"),
            b'\'' => out.extend_from_slice(b"&#039;"),
            b'<' => out.extend_from_slice(b"&lt;"),
            b'>' => out.extend_from_slice(b"&gt;"),
            other => out.push(*other),
        }
    }
    out
}

/// `Walker_Nav_Menu_Edit::start_lvl()`: an empty override.
pub fn walker_nav_menu_edit_start_lvl(_output: &mut Vec<u8>, _depth: i64) {}

/// `Walker_Nav_Menu_Edit::end_lvl()`: an empty override.
pub fn walker_nav_menu_edit_end_lvl(_output: &mut Vec<u8>, _depth: i64) {}

/// `WP_Theme::_name_sort_i18n( $a, $b )`: `strnatcasecmp( $a->name_translated, $b->name_translated )`.
pub fn wp_theme_name_sort_i18n(a: &Value, b: &Value) -> i64 {
    match strnatcmp_ex(
        &prop(a, "name_translated").to_string_bytes(),
        &prop(b, "name_translated").to_string_bytes(),
        true,
    ) {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}
