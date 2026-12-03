//! `wp-admin/includes/menu.php` functions and hooks.
//!
//! Ported from pinned WordPress 7.1.4:
//! `add_cssclass`, `add_menu_classes`, `sort_menu`, and the 10 menu hooks
//! (`_admin_menu`, `_network_admin_menu`, `_user_admin_menu`, `add_menu_classes`,
//! `admin_menu`, `network_admin_menu`, `user_admin_menu`, `custom_menu_order`,
//! `menu_order`, `admin_page_access_denied`).

use crate::upgrade_helpers::UpgradeDbContext;
use std::collections::HashMap;
use wprs_hooks::{apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

fn str_val(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

/// Which admin context is building the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuContext {
    Site,
    Network,
    User,
}

/// `wp-admin/includes/menu.php::add_cssclass()`.
pub fn add_cssclass(class_to_add: &str, classes: &str) -> String {
    if classes.is_empty() || classes == "0" {
        class_to_add.to_owned()
    } else {
        format!("{classes} {class_to_add}")
    }
}

/// `wp-admin/includes/menu.php::add_menu_classes()`.
pub fn add_menu_classes<C: UpgradeDbContext>(ctx: &mut C, mut menu: PhpArray) -> PhpArray {
    let keys: Vec<Key> = menu.iter().map(|(k, _)| k.clone()).collect();
    let items_count = keys.len();
    let mut first_item = false;
    let mut last_order: Option<Key> = None;

    for (idx, order) in keys.into_iter().enumerate() {
        let i = idx + 1;
        let top_slug = match menu.get(&order) {
            Some(Value::Array(row)) => row
                .get(&Key::Int(2))
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_default(),
            _ => String::new(),
        };

        if matches!(order, Key::Int(0)) {
            if let Some(Value::Array(row)) = menu.get_mut(&order) {
                let cur = row
                    .get(&Key::Int(4))
                    .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                    .unwrap_or_default();
                row.insert(Key::Int(4), str_val(&add_cssclass("menu-top-first", &cur)));
            }
            last_order = Some(Key::Int(0));
            continue;
        }

        if top_slug.starts_with("separator")
            && let Some(ref lo) = last_order
        {
            first_item = true;
            if let Some(Value::Array(row)) = menu.get_mut(lo) {
                let cur = row
                    .get(&Key::Int(4))
                    .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                    .unwrap_or_default();
                row.insert(Key::Int(4), str_val(&add_cssclass("menu-top-last", &cur)));
            }
            continue;
        }

        if first_item {
            first_item = false;
            if let Some(Value::Array(row)) = menu.get_mut(&order) {
                let cur = row
                    .get(&Key::Int(4))
                    .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                    .unwrap_or_default();
                row.insert(Key::Int(4), str_val(&add_cssclass("menu-top-first", &cur)));
            }
        }

        if i == items_count
            && let Some(Value::Array(row)) = menu.get_mut(&order)
        {
            let cur = row
                .get(&Key::Int(4))
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_default();
            row.insert(Key::Int(4), str_val(&add_cssclass("menu-top-last", &cur)));
        }

        last_order = Some(order);
    }

    let filtered = apply_filters(ctx, "add_menu_classes", Value::Array(menu), &[]);
    match filtered {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    }
}

/// `wp-admin/includes/menu.php::sort_menu()`.
pub fn sort_menu(
    a_slug: &str,
    b_slug: &str,
    menu_order: &HashMap<String, usize>,
    default_menu_order: &HashMap<String, usize>,
) -> i32 {
    match (menu_order.get(a_slug), menu_order.get(b_slug)) {
        (Some(_), None) => -1,
        (None, Some(_)) => 1,
        (Some(ia), Some(ib)) => match ia.cmp(ib) {
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => 1,
        },
        (None, None) => {
            let da = default_menu_order.get(a_slug).copied().unwrap_or(0);
            let db = default_menu_order.get(b_slug).copied().unwrap_or(0);
            match da.cmp(&db) {
                std::cmp::Ordering::Less => -1,
                std::cmp::Ordering::Equal => 0,
                std::cmp::Ordering::Greater => 1,
            }
        }
    }
}

/// Runs the `wp-admin/includes/menu.php` hook pipeline (`_admin_menu`,
/// `admin_menu`, `custom_menu_order`, `menu_order`, `sort_menu`, separator
/// deduplication, and `admin_page_access_denied`).
pub fn run_menu_pipeline<C: UpgradeDbContext>(
    ctx: &mut C,
    context: MenuContext,
    mut menu: PhpArray,
    can_access_admin_page: bool,
) -> PhpArray {
    match context {
        MenuContext::Network => do_action(ctx, "_network_admin_menu", &[]),
        MenuContext::User => do_action(ctx, "_user_admin_menu", &[]),
        MenuContext::Site => do_action(ctx, "_admin_menu", &[]),
    }

    match context {
        MenuContext::Network => do_action(ctx, "network_admin_menu", &[str_val("")]),
        MenuContext::User => do_action(ctx, "user_admin_menu", &[str_val("")]),
        MenuContext::Site => do_action(ctx, "admin_menu", &[str_val("")]),
    }

    if apply_filters(ctx, "custom_menu_order", Value::Bool(false), &[]).to_bool() {
        let mut default_order_list = Vec::new();
        let mut order_php = PhpArray::new();
        for (i, (_, item)) in menu.iter().enumerate() {
            if let Value::Array(row) = item {
                let slug = row
                    .get(&Key::Int(2))
                    .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                    .unwrap_or_default();
                default_order_list.push(slug.clone());
                order_php.insert(Key::Int(i as i64), str_val(&slug));
            }
        }

        let filtered_order = apply_filters(ctx, "menu_order", Value::Array(order_php), &[]);
        let mut custom_map = HashMap::new();
        if let Value::Array(arr) = filtered_order {
            for (i, (_, v)) in arr.iter().enumerate() {
                let s = String::from_utf8_lossy(&v.to_string_bytes()).into_owned();
                custom_map.insert(s, i);
            }
        }
        let default_map: HashMap<String, usize> = default_order_list
            .into_iter()
            .enumerate()
            .map(|(i, s)| (s, i))
            .collect();

        let mut items: Vec<Value> = menu.iter().map(|(_, v)| v.clone()).collect();
        items.sort_by(|a, b| {
            let sa = match a {
                Value::Array(r) => r
                    .get(&Key::Int(2))
                    .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                    .unwrap_or_default(),
                _ => String::new(),
            };
            let sb = match b {
                Value::Array(r) => r
                    .get(&Key::Int(2))
                    .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                    .unwrap_or_default(),
                _ => String::new(),
            };
            sort_menu(&sa, &sb, &custom_map, &default_map).cmp(&0)
        });
        let mut rebuilt = PhpArray::new();
        for (i, item) in items.into_iter().enumerate() {
            rebuilt.insert(Key::Int(i as i64), item);
        }
        menu = rebuilt;
    }

    // Prevent adjacent separators & trailing separator.
    let mut cleaned = PhpArray::new();
    let mut prev_sep = false;
    let mut kept_entries: Vec<(Key, Value)> = Vec::new();
    for (k, v) in menu.iter() {
        let cls = match v {
            Value::Array(r) => r
                .get(&Key::Int(4))
                .map(|c| String::from_utf8_lossy(&c.to_string_bytes()).into_owned())
                .unwrap_or_default(),
            _ => String::new(),
        };
        let is_sep = cls.to_ascii_lowercase().contains("wp-menu-separator");
        if is_sep {
            if !prev_sep {
                kept_entries.push((k.clone(), v.clone()));
            }
            prev_sep = true;
        } else {
            prev_sep = false;
            kept_entries.push((k.clone(), v.clone()));
        }
    }
    if let Some((_, last_v)) = kept_entries.last() {
        let cls = match last_v {
            Value::Array(r) => r
                .get(&Key::Int(4))
                .map(|c| String::from_utf8_lossy(&c.to_string_bytes()).into_owned())
                .unwrap_or_default(),
            _ => String::new(),
        };
        if cls == "wp-menu-separator" {
            kept_entries.pop();
        }
    }
    for (k, v) in kept_entries {
        cleaned.insert(k, v);
    }

    if !can_access_admin_page {
        do_action(ctx, "admin_page_access_denied", &[]);
    }

    cleaned
}
