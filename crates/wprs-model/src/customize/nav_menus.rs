//! Port of WordPress Customizer Nav Menus settings and manager APIs:
//! - `WP_Customize_Nav_Menu_Setting` (`wp-includes/customize/class-wp-customize-nav-menu-setting.php`)
//! - `WP_Customize_Nav_Menu_Item_Setting` (`wp-includes/customize/class-wp-customize-nav-menu-item-setting.php`)
//! - `WP_Customize_Nav_Menus` (`wp-includes/class-wp-customize-nav-menus.php`)

use std::collections::BTreeMap;
use wprs_auth::cookie::{AuthContext, wp_hash};
use wprs_formatting::chars::wp_trim_words;
use wprs_formatting::deep::{wp_slash, wp_unslash};
use wprs_formatting::escaping::{EscapeContext, esc_attr, esc_html};
use wprs_formatting::html401::html_entity_decode_quotes;
use wprs_formatting::slug::sanitize_title;
use wprs_formatting::strings::sanitize_key;
use wprs_formatting::text::sanitize_text_field;
use wprs_formatting::url::{UrlContext, sanitize_url};
use wprs_hooks::{HookContext, apply_filters, deprecated_function};
use wprs_php::functions_php::{wp_json_encode, wp_list_sort, wp_parse_id_list};
use wprs_php::storage::php_serialize;
use wprs_php::{Key, PhpArray, Value};

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn php_str(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Int(i) => *i != 0,
        Value::Float(f) => *f != 0.0,
        Value::String(s) => !s.is_empty() && s != b"0",
        Value::Array(a) => a.iter().next().is_some(),
        Value::Object { .. } => true,
    }
}

fn esc_html_str<C: EscapeContext>(ctx: &mut C, s: &str) -> String {
    esc_html(ctx, s.as_bytes())
        .map(|v| php_str(&v))
        .unwrap_or_else(|_| s.to_owned())
}

fn esc_attr_str<C: EscapeContext>(ctx: &mut C, s: &str) -> String {
    esc_attr(ctx, s.as_bytes())
        .map(|v| php_str(&v))
        .unwrap_or_else(|_| s.to_owned())
}

fn sanitize_title_str<C: HookContext>(ctx: &mut C, s: &str) -> String {
    sanitize_title::<C, ()>(ctx, s.as_bytes(), b"")
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_else(|_| s.to_owned())
}

fn sanitize_text_field_str<C: EscapeContext>(ctx: &mut C, s: &str) -> String {
    sanitize_text_field(ctx, text(s))
        .map(|v| php_str(&v))
        .unwrap_or_else(|_| s.to_owned())
}

/// Port of `sanitize_html_class( $classname )` for nav menu `classes` and `xfn`.
fn sanitize_html_class_str<C: HookContext>(ctx: &mut C, classname: &str) -> String {
    let bytes = classname.as_bytes();
    // Strip out any percent-encoded octets: /%[a-fA-F0-9][a-fA-F0-9]/
    let mut stripped = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && bytes[i + 1].is_ascii_hexdigit()
            && bytes[i + 2].is_ascii_hexdigit()
        {
            i += 3;
        } else {
            stripped.push(bytes[i]);
            i += 1;
        }
    }
    // Limit to A-Z, a-z, 0-9, '_', '-'.
    let cleaned: Vec<u8> = stripped
        .into_iter()
        .filter(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
        .collect();
    let res = apply_filters(
        ctx,
        "sanitize_html_class",
        Value::String(cleaned),
        &[text(classname), text("")],
    );
    php_str(&res)
}

fn ksort_php_array(arr: &PhpArray) -> PhpArray {
    let mut entries: Vec<(Key, Value)> = arr.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    entries.sort_by(|(a, _), (b, _)| {
        let sa = match a {
            Key::Int(i) => i.to_string(),
            Key::String(s) => String::from_utf8_lossy(s).into_owned(),
        };
        let sb = match b {
            Key::Int(i) => i.to_string(),
            Key::String(s) => String::from_utf8_lossy(s).into_owned(),
        };
        sa.cmp(&sb)
    });
    let mut out = PhpArray::new();
    for (k, v) in entries {
        out.insert(k, v);
    }
    out
}

fn php_array_slice_assoc(arr: &PhpArray, keys: &[&str]) -> PhpArray {
    let mut out = PhpArray::new();
    for k in keys {
        if let Some(v) = arr.get(&key(k)) {
            out.insert(key(k), v.clone());
        }
    }
    out
}

fn parse_bracketed_signed_int(id: &str, prefix: &str) -> Option<i64> {
    let rest = id.strip_prefix(prefix)?;
    let digits = rest.strip_suffix(']')?;
    if digits.is_empty() {
        return None;
    }
    let body = digits.strip_prefix('-').unwrap_or(digits);
    if body.is_empty() || !body.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<i64>().ok()
}

fn is_hex32(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn get_obj_or_arr_field<'a>(v: &'a Value, field: &str) -> Option<&'a Value> {
    match v {
        Value::Array(a) => a.get(&key(field)),
        Value::Object { properties, .. } => properties.get(&key(field)),
        _ => None,
    }
}

/// Simple WP_Error representation returned by nav-menu setting/manager methods.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomizeErrorInfo {
    pub code: String,
    pub message: String,
}

impl CustomizeErrorInfo {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

// ============================================================================
// WP_Customize_Nav_Menu_Setting
// ============================================================================

/// `WP_Customize_Nav_Menu_Setting` (`wp-includes/customize/class-wp-customize-nav-menu-setting.php`).
#[derive(Debug, Clone)]
pub struct NavMenuSetting {
    pub id: String,
    pub kind: String,
    pub transport: String,
    pub default: PhpArray,
    pub term_id: i64,
    pub previous_term_id: Option<i64>,
    pub is_updated: bool,
    pub update_status: Option<String>,
    pub update_error: Option<CustomizeErrorInfo>,
    pub is_previewed: bool,
    pub original_value: Option<Value>,
    pub previewed_blog_id: i64,
    pub post_value: Option<Value>,
    pub widget_nav_menu_updates: BTreeMap<String, Value>,
}

impl NavMenuSetting {
    pub const TAXONOMY: &'static str = "nav_menu";
    pub const TYPE: &'static str = "nav_menu";

    pub fn default_value() -> PhpArray {
        let mut d = PhpArray::new();
        d.insert(key("name"), text(""));
        d.insert(key("description"), text(""));
        d.insert(key("parent"), Value::Int(0));
        d.insert(key("auto_add"), Value::Bool(false));
        d
    }

    pub fn parse_id(id: &str) -> Option<i64> {
        parse_bracketed_signed_int(id, "nav_menu[")
    }

    /// `WP_Customize_Nav_Menu_Setting::__construct()`.
    pub fn new(has_nav_menus: bool, id: &str, args: &PhpArray) -> Result<Self, String> {
        if !has_nav_menus {
            return Err("Expected WP_Customize_Manager::$nav_menus to be set.".to_owned());
        }
        let Some(term_id) = Self::parse_id(id) else {
            return Err(format!("Illegal widget setting ID: {id}"));
        };
        let transport = args
            .get(&key("transport"))
            .filter(|v| !matches!(v, Value::Null))
            .map(php_str)
            .unwrap_or_else(|| "postMessage".to_owned());
        let kind = args
            .get(&key("type"))
            .filter(|v| !matches!(v, Value::Null))
            .map(php_str)
            .unwrap_or_else(|| Self::TYPE.to_owned());
        let default = match args.get(&key("default")) {
            Some(Value::Array(a)) => a.clone(),
            _ => Self::default_value(),
        };
        Ok(Self {
            id: id.to_owned(),
            kind,
            transport,
            default,
            term_id,
            previous_term_id: None,
            is_updated: false,
            update_status: None,
            update_error: None,
            is_previewed: false,
            original_value: None,
            previewed_blog_id: 1,
            post_value: None,
            widget_nav_menu_updates: BTreeMap::new(),
        })
    }

    /// `WP_Customize_Nav_Menu_Setting::value()`.
    pub fn value<F>(&self, lookup_term: F, nav_menu_options: &PhpArray) -> Value
    where
        F: FnOnce(i64) -> Option<PhpArray>,
    {
        if self.is_previewed && self.previewed_blog_id == 1 {
            return match &self.post_value {
                None => self
                    .original_value
                    .clone()
                    .unwrap_or_else(|| Value::Array(self.default.clone())),
                Some(pv) => pv.clone(),
            };
        }
        if self.term_id > 0
            && let Some(term) = lookup_term(self.term_id)
        {
            let mut val =
                php_array_slice_assoc(&term, &["name", "description", "parent", "auto_add"]);
            let term_id = term
                .get(&key("term_id"))
                .map(Value::to_int)
                .unwrap_or(self.term_id);
            let mut auto_add = false;
            if let Some(Value::Array(list)) = nav_menu_options.get(&key("auto_add")) {
                for (_, item) in list.iter() {
                    if matches!(item, Value::Int(id) if *id == term_id) {
                        auto_add = true;
                        break;
                    }
                }
            }
            val.insert(key("auto_add"), Value::Bool(auto_add));
            return Value::Array(val);
        }
        Value::Array(self.default.clone())
    }

    /// `WP_Customize_Nav_Menu_Setting::preview()`.
    pub fn preview<F>(&mut self, lookup_term: F, nav_menu_options: &PhpArray) -> bool
    where
        F: FnOnce(i64) -> Option<PhpArray>,
    {
        if self.is_previewed {
            return false;
        }
        let is_placeholder = self.term_id < 0;
        let is_dirty = self.post_value.is_some();
        if !is_placeholder && !is_dirty {
            return false;
        }
        let orig = self.value(lookup_term, nav_menu_options);
        self.is_previewed = true;
        self.original_value = Some(orig);
        self.previewed_blog_id = 1;
        true
    }

    fn build_menu_object<C: HookContext>(&self, ctx: &mut C, setting_value: &PhpArray) -> PhpArray {
        let name = setting_value
            .get(&key("name"))
            .map(php_str)
            .unwrap_or_default();
        let slug = sanitize_title_str(ctx, &name);
        let mut obj = PhpArray::new();
        obj.insert(key("term_id"), Value::Int(self.term_id));
        obj.insert(key("term_taxonomy_id"), Value::Int(self.term_id));
        obj.insert(key("slug"), text(&slug));
        obj.insert(key("count"), Value::Int(0));
        obj.insert(key("term_group"), Value::Int(0));
        obj.insert(key("taxonomy"), text(Self::TAXONOMY));
        obj.insert(key("filter"), text("raw"));
        for (k, v) in setting_value.iter() {
            obj.insert(k.clone(), v.clone());
        }
        obj
    }

    /// `WP_Customize_Nav_Menu_Setting::filter_wp_get_nav_menus()`.
    pub fn filter_wp_get_nav_menus<C: HookContext, F>(
        &self,
        ctx: &mut C,
        menus: Vec<PhpArray>,
        args: &PhpArray,
        lookup_term: F,
        nav_menu_options: &PhpArray,
    ) -> Vec<PhpArray>
    where
        F: FnOnce(i64) -> Option<PhpArray>,
    {
        if self.previewed_blog_id != 1 {
            return menus;
        }
        let setting_value = self.value(lookup_term, nav_menu_options);
        let is_delete = matches!(setting_value, Value::Bool(false));
        let prev_id = self.previous_term_id.unwrap_or(0);
        let index = menus.iter().position(|m| {
            let tid = m.get(&key("term_id")).map(Value::to_int).unwrap_or(0);
            tid == self.term_id || tid == prev_id
        });
        let mut list = menus;
        if is_delete {
            if let Some(i) = index {
                list.remove(i);
            }
        } else if let Value::Array(ref sv) = setting_value {
            let obj = self.build_menu_object(ctx, sv);
            match index {
                Some(i) => list[i] = obj,
                None => {
                    // PHP: array_splice( $menus, -1, 0, array( $menu_obj ) ) inserts before the last element if non-empty, else appends.
                    if list.is_empty() {
                        list.push(obj);
                    } else {
                        let pos = list.len() - 1;
                        list.insert(pos, obj);
                    }
                }
            }
        }
        if !is_delete
            && let Some(ob) = args.get(&key("orderby"))
            && truthy(ob)
        {
            let mut php_list = PhpArray::new();
            for (i, m) in list.into_iter().enumerate() {
                php_list.insert(Key::Int(i as i64), Value::Array(m));
            }
            let mut orderby_arr = PhpArray::new();
            orderby_arr.insert(key(&php_str(ob)), text("ASC"));
            let sorted = wp_list_sort(
                &Value::Array(php_list),
                &Value::Array(orderby_arr),
                b"ASC",
                false,
            );
            list = sorted
                .iter()
                .filter_map(|(_, v)| match v {
                    Value::Array(a) => Some(a.clone()),
                    _ => None,
                })
                .collect();
        }
        list
    }

    /// `WP_Customize_Nav_Menu_Setting::_sort_menus_by_orderby()` (deprecated 4.7.0).
    pub fn sort_menus_by_orderby<C: EscapeContext>(
        ctx: &mut C,
        orderby: &str,
        menu1: &PhpArray,
        menu2: &PhpArray,
    ) -> i64 {
        deprecated_function(
            ctx,
            b"WP_Customize_Nav_Menu_Setting::_sort_menus_by_orderby",
            b"4.7.0",
            b"wp_list_sort",
            false,
        );
        let a = menu1
            .get(&key(orderby))
            .map(Value::to_string_bytes)
            .unwrap_or_default();
        let b = menu2
            .get(&key(orderby))
            .map(Value::to_string_bytes)
            .unwrap_or_default();
        for (&x, &y) in a.iter().zip(b.iter()) {
            if x != y {
                return i64::from(x) - i64::from(y);
            }
        }
        (a.len() as i64) - (b.len() as i64)
    }

    /// `WP_Customize_Nav_Menu_Setting::filter_wp_get_nav_menu_object()`.
    pub fn filter_wp_get_nav_menu_object<C: HookContext, F>(
        &self,
        ctx: &mut C,
        menu_obj: Value,
        menu_id: &Value,
        lookup_term: F,
        nav_menu_options: &PhpArray,
    ) -> Value
    where
        F: FnOnce(i64) -> Option<PhpArray>,
    {
        let ok =
            self.previewed_blog_id == 1 && matches!(menu_id, Value::Int(id) if *id == self.term_id);
        if !ok {
            return menu_obj;
        }
        let setting_value = self.value(lookup_term, nav_menu_options);
        if matches!(setting_value, Value::Bool(false)) {
            return Value::Bool(false);
        }
        if matches!(setting_value, Value::Null) {
            return menu_obj;
        }
        if let Value::Array(ref sv) = setting_value {
            return Value::Array(self.build_menu_object(ctx, sv));
        }
        menu_obj
    }

    /// `WP_Customize_Nav_Menu_Setting::filter_nav_menu_options()`.
    pub fn filter_nav_menu_options<F>(
        &self,
        nav_menu_options: &PhpArray,
        lookup_term: F,
    ) -> PhpArray
    where
        F: FnOnce(i64) -> Option<PhpArray>,
    {
        if self.previewed_blog_id != 1 {
            return nav_menu_options.clone();
        }
        let menu = self.value(lookup_term, nav_menu_options);
        let auto_add = match menu {
            Value::Bool(false) => false,
            Value::Array(ref a) => a.get(&key("auto_add")).is_some_and(truthy),
            _ => false,
        };
        self.filter_nav_menu_options_value(nav_menu_options, self.term_id, auto_add)
    }

    /// `WP_Customize_Nav_Menu_Setting::filter_nav_menu_options_value()`.
    pub fn filter_nav_menu_options_value(
        &self,
        nav_menu_options: &PhpArray,
        menu_id: i64,
        auto_add: bool,
    ) -> PhpArray {
        let mut opts = nav_menu_options.clone();
        let mut list: Vec<Value> = match opts.get(&key("auto_add")) {
            Some(Value::Array(a)) => a.iter().map(|(_, v)| v.clone()).collect(),
            _ => Vec::new(),
        };
        let pos = list
            .iter()
            .position(|v| matches!(v, Value::Int(id) if *id == menu_id));
        if auto_add && pos.is_none() {
            list.push(Value::Int(self.term_id));
        } else if !auto_add && let Some(i) = pos {
            list.remove(i);
        }
        let mut new_list = PhpArray::new();
        for (idx, item) in list.into_iter().enumerate() {
            new_list.insert(Key::Int(idx as i64), item);
        }
        opts.insert(key("auto_add"), Value::Array(new_list));
        opts
    }

    /// `WP_Customize_Nav_Menu_Setting::sanitize()`.
    pub fn sanitize<C: EscapeContext>(&self, ctx: &mut C, value: &Value) -> Value {
        if matches!(value, Value::Bool(false)) {
            return Value::Bool(false);
        }
        let Value::Array(input) = value else {
            return Value::Null;
        };
        let mut merged = Self::default_value();
        for (k, v) in input.iter() {
            merged.insert(k.clone(), v.clone());
        }
        let mut out =
            php_array_slice_assoc(&merged, &["name", "description", "parent", "auto_add"]);
        let raw_name = out.get(&key("name")).map(php_str).unwrap_or_default();
        let mut name = esc_html_str(ctx, &raw_name).trim().to_owned();
        if name.is_empty() {
            name = "(unnamed)".to_owned();
        }
        let raw_desc = out
            .get(&key("description"))
            .map(php_str)
            .unwrap_or_default();
        let desc = sanitize_text_field_str(ctx, &raw_desc);
        let parent = out
            .get(&key("parent"))
            .map(Value::to_int)
            .unwrap_or(0)
            .max(0);
        let auto_add = out.get(&key("auto_add")).is_some_and(truthy);

        out.insert(key("name"), text(&name));
        out.insert(key("description"), text(&desc));
        out.insert(key("parent"), Value::Int(parent));
        out.insert(key("auto_add"), Value::Bool(auto_add));

        let hook = format!("customize_sanitize_{}", self.id);
        apply_filters(ctx, &hook, Value::Array(out), &[])
    }

    /// `WP_Customize_Nav_Menu_Setting::update()`.
    #[allow(clippy::too_many_arguments)]
    pub fn update<FD, FU, FG, FOpt>(
        &mut self,
        value: &Value,
        delete_menu: FD,
        mut upsert_menu: FU,
        get_nav_menu_options: FG,
        update_nav_menu_options: FOpt,
    ) -> bool
    where
        FD: FnOnce(i64) -> Result<(), CustomizeErrorInfo>,
        FU: FnMut(i64, &str, &str, i64) -> Result<i64, CustomizeErrorInfo>,
        FG: FnOnce() -> PhpArray,
        FOpt: FnOnce(PhpArray),
    {
        if self.is_updated {
            return self.update_status.as_deref() != Some("error");
        }
        self.is_updated = true;
        let is_placeholder = self.term_id < 0;
        let is_delete = matches!(value, Value::Bool(false));
        let mut auto_add: Option<bool> = None;

        if is_delete {
            if is_placeholder {
                self.update_status = Some("deleted".to_owned());
            } else {
                match delete_menu(self.term_id) {
                    Err(e) => {
                        self.update_status = Some("error".to_owned());
                        self.update_error = Some(e);
                    }
                    Ok(()) => {
                        self.update_status = Some("deleted".to_owned());
                        auto_add = Some(false);
                    }
                }
            }
        } else if let Value::Array(arr) = value {
            let orig_name = arr.get(&key("name")).map(php_str).unwrap_or_default();
            let desc = arr
                .get(&key("description"))
                .map(php_str)
                .unwrap_or_default();
            let parent = arr.get(&key("parent")).map(Value::to_int).unwrap_or(0);
            let aa = arr.get(&key("auto_add")).is_some_and(truthy);

            let menu_id = if is_placeholder { 0 } else { self.term_id };
            let mut candidate_name = orig_name.clone();
            let mut suffix = 1i64;
            let mut res = upsert_menu(menu_id, &candidate_name, &desc, parent);
            while let Err(ref e) = res {
                if e.code != "menu_exists" {
                    break;
                }
                suffix += 1;
                candidate_name = format!("{orig_name} ({suffix})");
                res = upsert_menu(menu_id, &candidate_name, &desc, parent);
            }
            match res {
                Err(e) => {
                    self.update_status = Some("error".to_owned());
                    self.update_error = Some(e);
                }
                Ok(new_id) => {
                    if is_placeholder {
                        self.previous_term_id = Some(self.term_id);
                        self.term_id = new_id;
                        self.update_status = Some("inserted".to_owned());
                    } else {
                        self.update_status = Some("updated".to_owned());
                    }
                    auto_add = Some(aa);
                }
            }
        }

        if let Some(aa) = auto_add {
            let current = get_nav_menu_options();
            let updated = self.filter_nav_menu_options_value(&current, self.term_id, aa);
            update_nav_menu_options(updated);
        }

        self.update_status.as_deref() != Some("error")
    }

    /// `WP_Customize_Nav_Menu_Setting::amend_customize_save_response()`.
    pub fn amend_customize_save_response<F>(
        &mut self,
        mut data: PhpArray,
        lookup_term: F,
        nav_menu_options: &PhpArray,
    ) -> PhpArray
    where
        F: FnOnce(i64) -> Option<PhpArray>,
    {
        let mut updates = match data.get(&key("nav_menu_updates")) {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };
        let next_idx = updates.iter().count() as i64;
        let saved_value = if self.update_status.as_deref() == Some("deleted") {
            Value::Null
        } else {
            self.value(lookup_term, nav_menu_options)
        };
        let mut entry = PhpArray::new();
        entry.insert(key("term_id"), Value::Int(self.term_id));
        entry.insert(
            key("previous_term_id"),
            self.previous_term_id.map(Value::Int).unwrap_or(Value::Null),
        );
        entry.insert(
            key("error"),
            self.update_error
                .as_ref()
                .map(|e| text(&e.code))
                .unwrap_or(Value::Null),
        );
        entry.insert(
            key("status"),
            self.update_status
                .as_deref()
                .map(text)
                .unwrap_or(Value::Null),
        );
        entry.insert(key("saved_value"), saved_value);
        updates.insert(Key::Int(next_idx), Value::Array(entry));
        data.insert(key("nav_menu_updates"), Value::Array(updates));

        let mut widget_updates = match data.get(&key("widget_nav_menu_updates")) {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };
        for (k, v) in std::mem::take(&mut self.widget_nav_menu_updates) {
            widget_updates.insert(key(&k), v);
        }
        data.insert(key("widget_nav_menu_updates"), Value::Array(widget_updates));
        data
    }
}

// ============================================================================
// WP_Customize_Nav_Menu_Item_Setting
// ============================================================================

const IRRELEVANT_ITEM_PROPERTIES: [&str; 23] = [
    "ID",
    "comment_count",
    "comment_status",
    "db_id",
    "filter",
    "guid",
    "ping_status",
    "pinged",
    "post_author",
    "post_content",
    "post_content_filtered",
    "post_date",
    "post_date_gmt",
    "post_excerpt",
    "post_mime_type",
    "post_modified",
    "post_modified_gmt",
    "post_name",
    "post_parent",
    "post_password",
    "post_title",
    "post_type",
    "to_ping",
];

const ITEM_DEFAULT_KEYS: [&str; 15] = [
    "object_id",
    "object",
    "menu_item_parent",
    "position",
    "type",
    "title",
    "url",
    "target",
    "attr_title",
    "description",
    "classes",
    "xfn",
    "status",
    "nav_menu_term_id",
    "_invalid",
];

/// `WP_Customize_Nav_Menu_Item_Setting` (`wp-includes/customize/class-wp-customize-nav-menu-item-setting.php`).
#[derive(Debug, Clone)]
pub struct NavMenuItemSetting {
    pub id: String,
    pub kind: String,
    pub transport: String,
    pub default: PhpArray,
    pub post_id: i64,
    pub cached_value: Option<Value>,
    pub previous_post_id: Option<i64>,
    pub original_nav_menu_term_id: Option<i64>,
    pub is_updated: bool,
    pub update_status: Option<String>,
    pub update_error: Option<CustomizeErrorInfo>,
    pub is_previewed: bool,
    pub original_value: Option<Value>,
    pub previewed_blog_id: i64,
    pub post_value: Option<Value>,
}

/// Resolution callbacks needed by `NavMenuItemSetting` methods.
pub trait NavMenuItemResolver {
    fn post_title(&mut self, post_id: i64) -> Option<String>;
    fn post_permalink(&mut self, post_id: i64) -> Option<String>;
    fn post_nav_menu_ids(&mut self, post_id: i64) -> Vec<i64>;
    fn term_name(&mut self, term_id: i64, taxonomy: &str) -> Option<String>;
    fn term_link(&mut self, term_id: i64, taxonomy: &str) -> Option<String>;
    fn post_type_exists(&self, post_type: &str) -> bool;
    fn post_type_singular_label(&self, post_type: &str) -> Option<String>;
    fn post_type_archives_label(&self, post_type: &str) -> Option<String>;
    fn post_type_archive_link(&mut self, post_type: &str) -> Option<String>;
    fn taxonomy_exists(&self, taxonomy: &str) -> bool;
    fn taxonomy_singular_label(&self, taxonomy: &str) -> Option<String>;
    fn setup_nav_menu_item_post(&mut self, post_id: i64) -> Option<(PhpArray, bool)>;
}

impl NavMenuItemSetting {
    pub const POST_TYPE: &'static str = "nav_menu_item";
    pub const TYPE: &'static str = "nav_menu_item";

    pub fn default_value() -> PhpArray {
        let mut d = PhpArray::new();
        d.insert(key("object_id"), Value::Int(0));
        d.insert(key("object"), text(""));
        d.insert(key("menu_item_parent"), Value::Int(0));
        d.insert(key("position"), Value::Int(0));
        d.insert(key("type"), text("custom"));
        d.insert(key("title"), text(""));
        d.insert(key("url"), text(""));
        d.insert(key("target"), text(""));
        d.insert(key("attr_title"), text(""));
        d.insert(key("description"), text(""));
        d.insert(key("classes"), text(""));
        d.insert(key("xfn"), text(""));
        d.insert(key("status"), text("publish"));
        d.insert(key("nav_menu_term_id"), Value::Int(0));
        d.insert(key("_invalid"), Value::Bool(false));
        d
    }

    pub fn parse_id(id: &str) -> Option<i64> {
        parse_bracketed_signed_int(id, "nav_menu_item[")
    }

    /// `WP_Customize_Nav_Menu_Item_Setting::__construct()`.
    pub fn new<R: NavMenuItemResolver>(
        has_nav_menus: bool,
        id: &str,
        args: &PhpArray,
        resolver: &mut R,
    ) -> Result<Self, String> {
        if !has_nav_menus {
            return Err("Expected WP_Customize_Manager::$nav_menus to be set.".to_owned());
        }
        let Some(post_id) = Self::parse_id(id) else {
            return Err(format!("Illegal widget setting ID: {id}"));
        };
        let transport = args
            .get(&key("transport"))
            .filter(|v| !matches!(v, Value::Null))
            .map(php_str)
            .unwrap_or_else(|| "refresh".to_owned());
        let kind = args
            .get(&key("type"))
            .filter(|v| !matches!(v, Value::Null))
            .map(php_str)
            .unwrap_or_else(|| Self::TYPE.to_owned());
        let default = match args.get(&key("default")) {
            Some(Value::Array(a)) => a.clone(),
            _ => Self::default_value(),
        };
        let initial_value = args.get(&key("value")).and_then(|v| {
            if matches!(v, Value::Null) {
                None
            } else {
                Some(v.clone())
            }
        });
        let mut this = Self {
            id: id.to_owned(),
            kind,
            transport,
            default,
            post_id,
            cached_value: initial_value,
            previous_post_id: None,
            original_nav_menu_term_id: None,
            is_updated: false,
            update_status: None,
            update_error: None,
            is_previewed: false,
            original_value: None,
            previewed_blog_id: 1,
            post_value: None,
        };
        if this.cached_value.is_some() {
            this.populate_value(resolver);
            if let Some(Value::Array(ref val)) = this.cached_value {
                for req in ITEM_DEFAULT_KEYS {
                    if val.get(&key(req)).is_none() {
                        return Err(format!(
                            "Supplied nav_menu_item value missing property: {req}"
                        ));
                    }
                }
            }
        }
        Ok(this)
    }

    /// `WP_Customize_Nav_Menu_Item_Setting::flush_cached_value()`.
    pub fn flush_cached_value(&mut self, _menu_id: i64, menu_item_id: i64) {
        if menu_item_id == self.post_id {
            self.cached_value = None;
        }
    }

    /// `WP_Customize_Nav_Menu_Item_Setting::populate_value()`.
    pub fn populate_value<R: NavMenuItemResolver>(&mut self, resolver: &mut R) {
        let Some(Value::Array(ref mut val)) = self.cached_value else {
            return;
        };
        if let Some(order) = val.remove(&key("menu_order")) {
            val.insert(key("position"), order);
        }
        if let Some(status) = val.remove(&key("post_status")) {
            val.insert(key("status"), status);
        }
        if val.get(&key("nav_menu_term_id")).is_none() && self.post_id > 0 {
            let menus = resolver.post_nav_menu_ids(self.post_id);
            let term_id = menus.into_iter().next().unwrap_or(0);
            val.insert(key("nav_menu_term_id"), Value::Int(term_id));
        }
        for k in ["object_id", "menu_item_parent", "nav_menu_term_id"] {
            match val.get(&key(k)) {
                Some(Value::Int(_)) => {}
                Some(v) => {
                    let i = v.to_int();
                    val.insert(key(k), Value::Int(i));
                }
                None => {
                    val.insert(key(k), Value::Int(0));
                }
            }
        }
        for k in ["classes", "xfn"] {
            if let Some(Value::Array(a)) = val.get(&key(k)) {
                let joined = a
                    .iter()
                    .map(|(_, v)| php_str(v))
                    .collect::<Vec<_>>()
                    .join(" ");
                val.insert(key(k), text(&joined));
            }
        }
        if val.get(&key("title")).is_none() {
            val.insert(key("title"), text(""));
        }
        if val.get(&key("_invalid")).is_none() {
            let item_type = val.get(&key("type")).map(php_str).unwrap_or_default();
            let item_obj = val.get(&key("object")).map(php_str).unwrap_or_default();
            let invalid = ((item_type == "post_type" || item_type == "post_type_archive")
                && !resolver.post_type_exists(&item_obj))
                || (item_type == "taxonomy" && !resolver.taxonomy_exists(&item_obj));
            val.insert(key("_invalid"), Value::Bool(invalid));
        }
        for prop in IRRELEVANT_ITEM_PROPERTIES {
            val.remove(&key(prop));
        }
    }

    /// `WP_Customize_Nav_Menu_Item_Setting::get_original_title()`.
    pub fn get_original_title<C: HookContext, R: NavMenuItemResolver>(
        &self,
        ctx: &mut C,
        item: &PhpArray,
        resolver: &mut R,
    ) -> String {
        let item_type = item.get(&key("type")).map(php_str).unwrap_or_default();
        let object_id = item.get(&key("object_id")).map(Value::to_int).unwrap_or(0);
        let object = item.get(&key("object")).map(php_str).unwrap_or_default();
        if item_type == "post_type" && object_id != 0 {
            if let Some(raw_title) = resolver.post_title(object_id) {
                let filtered =
                    apply_filters(ctx, "the_title", text(&raw_title), &[Value::Int(object_id)]);
                let s = php_str(&filtered);
                if s.is_empty() {
                    return format!("#{object_id} (no title)");
                }
                return s;
            }
        } else if item_type == "taxonomy" && object_id != 0 {
            if let Some(term_name) = resolver.term_name(object_id, &object) {
                return term_name;
            }
        } else if item_type == "post_type_archive"
            && let Some(label) = resolver.post_type_archives_label(&object)
        {
            return label;
        }
        String::new()
    }

    /// `WP_Customize_Nav_Menu_Item_Setting::get_type_label()`.
    pub fn get_type_label<R: NavMenuItemResolver>(&self, item: &PhpArray, resolver: &R) -> String {
        let item_type = item.get(&key("type")).map(php_str).unwrap_or_default();
        let object = item.get(&key("object")).map(php_str).unwrap_or_default();
        if item_type == "post_type" {
            resolver.post_type_singular_label(&object).unwrap_or(object)
        } else if item_type == "taxonomy" {
            resolver.taxonomy_singular_label(&object).unwrap_or(object)
        } else if item_type == "post_type_archive" {
            "Post Type Archive".to_owned()
        } else {
            "Custom Link".to_owned()
        }
    }

    /// `WP_Customize_Nav_Menu_Item_Setting::value()`.
    pub fn value<C: HookContext, R: NavMenuItemResolver>(
        &mut self,
        ctx: &mut C,
        resolver: &mut R,
    ) -> Value {
        let mut type_label: Option<String> = None;
        let mut val = if self.is_previewed && self.previewed_blog_id == 1 {
            match &self.post_value {
                None => self
                    .original_value
                    .clone()
                    .unwrap_or_else(|| Value::Array(self.default.clone())),
                Some(pv) => pv.clone(),
            }
        } else if let Some(ref cached) = self.cached_value {
            cached.clone()
        } else {
            let mut loaded: Option<PhpArray> = None;
            if self.post_id > 0
                && let Some((mut setup, is_title_empty)) =
                    resolver.setup_nav_menu_item_post(self.post_id)
            {
                if let Some(tl) = setup.get(&key("type_label")) {
                    type_label = Some(php_str(tl));
                }
                if is_title_empty {
                    setup.insert(key("title"), text(""));
                }
                loaded = Some(setup);
            }
            let base = loaded.unwrap_or_else(|| self.default.clone());
            self.cached_value = Some(Value::Array(base));
            self.populate_value(resolver);
            self.cached_value
                .clone()
                .unwrap_or_else(|| Value::Array(self.default.clone()))
        };

        if let Value::Array(ref mut arr) = val {
            let tl = type_label.unwrap_or_else(|| self.get_type_label(arr, resolver));
            let orig_title = self.get_original_title(ctx, arr, resolver);
            arr.insert(key("type_label"), text(&tl));
            arr.insert(key("original_title"), text(&orig_title));
        }
        val
    }

    /// `WP_Customize_Nav_Menu_Item_Setting::js_value()`.
    pub fn js_value<C: HookContext, R: NavMenuItemResolver>(
        &mut self,
        ctx: &mut C,
        resolver: &mut R,
    ) -> Value {
        let mut val = self.value(ctx, resolver);
        if let Value::Array(ref mut arr) = val
            && let Some(orig) = arr.get(&key("original_title"))
        {
            let decoded = html_entity_decode_quotes(&orig.to_string_bytes());
            arr.insert(key("original_title"), Value::String(decoded));
        }
        val
    }

    /// `WP_Customize_Nav_Menu_Item_Setting::preview()`.
    pub fn preview<C: HookContext, R: NavMenuItemResolver>(
        &mut self,
        ctx: &mut C,
        resolver: &mut R,
    ) -> bool {
        if self.is_previewed {
            return false;
        }
        let is_placeholder = self.post_id < 0;
        let is_dirty = self.post_value.is_some();
        if !is_placeholder && !is_dirty {
            return false;
        }
        let orig = self.value(ctx, resolver);
        self.original_nav_menu_term_id = match &orig {
            Value::Array(a) => a.get(&key("nav_menu_term_id")).map(Value::to_int),
            _ => None,
        };
        self.is_previewed = true;
        self.original_value = Some(orig);
        self.previewed_blog_id = 1;
        true
    }

    /// `WP_Customize_Nav_Menu_Item_Setting::value_as_wp_post_nav_menu_item()`.
    pub fn value_as_wp_post_nav_menu_item<C: HookContext, R: NavMenuItemResolver>(
        &mut self,
        ctx: &mut C,
        current_user_id: i64,
        resolver: &mut R,
    ) -> PhpArray {
        let mut item = match self.value(ctx, resolver) {
            Value::Array(a) => a,
            _ => self.default.clone(),
        };
        item.remove(&key("nav_menu_term_id"));
        let status = item
            .remove(&key("status"))
            .unwrap_or_else(|| text("publish"));
        item.insert(key("post_status"), status);
        item.insert(key("post_type"), text("nav_menu_item"));
        let pos = item.remove(&key("position")).unwrap_or(Value::Int(0));
        item.insert(key("menu_order"), pos);

        let cur_title = item.get(&key("title")).map(php_str).unwrap_or_default();
        let orig_title = item
            .get(&key("original_title"))
            .map(php_str)
            .unwrap_or_default();
        let final_title = if cur_title.is_empty() && !orig_title.is_empty() {
            item.insert(key("title"), text(&orig_title));
            orig_title
        } else {
            cur_title
        };
        if !final_title.is_empty() {
            item.insert(key("post_title"), text(&final_title));
        }

        if let Some(c) = item.get(&key("classes"))
            && !matches!(c, Value::Array(_) | Value::Null)
        {
            let s = php_str(c);
            let mut cls = PhpArray::new();
            for (i, part) in s.split(' ').enumerate() {
                cls.insert(Key::Int(i as i64), text(part));
            }
            item.insert(key("classes"), Value::Array(cls));
        }

        item.insert(key("ID"), Value::Int(self.post_id));
        item.insert(key("db_id"), Value::Int(self.post_id));
        if item.get(&key("post_author")).is_none_or(|v| !truthy(v)) {
            item.insert(key("post_author"), text(&current_user_id.to_string()));
        }
        if item.get(&key("type_label")).is_none() {
            let tl = self.get_type_label(&item, resolver);
            item.insert(key("type_label"), text(&tl));
        }

        let item_type = item.get(&key("type")).map(php_str).unwrap_or_default();
        let object = item.get(&key("object")).map(php_str).unwrap_or_default();
        let object_id = item.get(&key("object_id")).map(Value::to_int).unwrap_or(0);
        if item_type == "post_type" && object_id != 0 {
            let url = resolver.post_permalink(object_id).unwrap_or_default();
            item.insert(key("url"), text(&url));
        } else if item_type == "taxonomy" && !object.is_empty() && object_id != 0 {
            let url = resolver.term_link(object_id, &object).unwrap_or_default();
            item.insert(key("url"), text(&url));
        } else if item_type == "post_type_archive" && !object.is_empty() {
            let url = resolver.post_type_archive_link(&object).unwrap_or_default();
            item.insert(key("url"), text(&url));
        }

        let attr_title = item
            .get(&key("attr_title"))
            .cloned()
            .unwrap_or_else(|| text(""));
        let attr_title = apply_filters(ctx, "nav_menu_attr_title", attr_title, &[]);
        item.insert(key("attr_title"), attr_title);

        let desc_bytes = item
            .get(&key("description"))
            .map(Value::to_string_bytes)
            .unwrap_or_default();
        let trimmed = wp_trim_words(ctx, &desc_bytes, 200, None).unwrap_or(desc_bytes);
        let desc = apply_filters(ctx, "nav_menu_description", Value::String(trimmed), &[]);
        item.insert(key("description"), desc);

        let filtered = apply_filters(
            ctx,
            "wp_setup_nav_menu_item",
            Value::Array(item.clone()),
            &[],
        );
        match filtered {
            Value::Array(a) => a,
            _ => item,
        }
    }

    /// `WP_Customize_Nav_Menu_Item_Setting::filter_wp_get_nav_menu_items()`.
    pub fn filter_wp_get_nav_menu_items<C: HookContext, R: NavMenuItemResolver>(
        &mut self,
        ctx: &mut C,
        mut items: Vec<PhpArray>,
        menu_term_id: i64,
        current_user_id: i64,
        resolver: &mut R,
    ) -> Vec<PhpArray> {
        let mut this_item = self.value(ctx, resolver);
        let current_nav_menu_term_id = if let Value::Array(ref mut a) = this_item {
            a.remove(&key("nav_menu_term_id")).map(|v| v.to_int())
        } else {
            None
        };
        let should_filter = self.original_nav_menu_term_id == Some(menu_term_id)
            || current_nav_menu_term_id == Some(menu_term_id);
        if !should_filter {
            return items;
        }
        let is_invalid = matches!(
            &this_item,
            Value::Array(a) if matches!(a.get(&key("_invalid")), Some(Value::Bool(true)))
        );
        let moved_away = self.original_nav_menu_term_id == Some(menu_term_id)
            && current_nav_menu_term_id != self.original_nav_menu_term_id;
        let should_remove = matches!(this_item, Value::Bool(false)) || is_invalid || moved_away;
        if should_remove {
            return items
                .into_iter()
                .filter(|it| it.get(&key("db_id")).map(Value::to_int) != Some(self.post_id))
                .collect();
        }
        if matches!(this_item, Value::Array(_)) && current_nav_menu_term_id == Some(menu_term_id) {
            let mut mutated = false;
            for it in &mut items {
                if it.get(&key("db_id")).map(Value::to_int) == Some(self.post_id) {
                    let updated =
                        self.value_as_wp_post_nav_menu_item(ctx, current_user_id, resolver);
                    for (k, v) in updated.iter() {
                        it.insert(k.clone(), v.clone());
                    }
                    mutated = true;
                }
            }
            if !mutated {
                items.push(self.value_as_wp_post_nav_menu_item(ctx, current_user_id, resolver));
            }
        }
        items
    }

    /// `WP_Customize_Nav_Menu_Item_Setting::sort_wp_get_nav_menu_items()`.
    pub fn sort_wp_get_nav_menu_items(
        mut items: Vec<PhpArray>,
        args: &PhpArray,
        is_admin: bool,
    ) -> Vec<PhpArray> {
        if !is_admin {
            items.retain(|it| !matches!(it.get(&key("_invalid")), Some(Value::Bool(true))));
        }
        let output = args.get(&key("output")).map(php_str).unwrap_or_default();
        if output == "ARRAY_A" {
            let output_key = args
                .get(&key("output_key"))
                .map(php_str)
                .unwrap_or_else(|| "menu_order".to_owned());
            let mut php_list = PhpArray::new();
            for (i, it) in items.into_iter().enumerate() {
                php_list.insert(Key::Int(i as i64), Value::Array(it));
            }
            let mut ob = PhpArray::new();
            ob.insert(key(&output_key), text("ASC"));
            let sorted = wp_list_sort(&Value::Array(php_list), &Value::Array(ob), b"ASC", false);
            items = sorted
                .iter()
                .enumerate()
                .filter_map(|(i, (_, v))| match v {
                    Value::Array(a) => {
                        let mut c = a.clone();
                        c.insert(key(&output_key), Value::Int((i + 1) as i64));
                        Some(c)
                    }
                    _ => None,
                })
                .collect();
        }
        items
    }

    /// `WP_Customize_Nav_Menu_Item_Setting::sanitize()`.
    pub fn sanitize<C: UrlContext>(
        &self,
        ctx: &mut C,
        value: &Value,
    ) -> Result<Value, CustomizeErrorInfo> {
        if matches!(value, Value::Bool(false)) {
            return Ok(Value::Bool(false));
        }
        let Value::Array(input) = value else {
            return Ok(Value::Null);
        };
        let mut def = Self::default_value();
        def.insert(key("original_title"), text(""));
        for (k, v) in input.iter() {
            def.insert(k.clone(), v.clone());
        }
        let slice_keys = [
            "object_id",
            "object",
            "menu_item_parent",
            "position",
            "type",
            "title",
            "url",
            "target",
            "attr_title",
            "description",
            "classes",
            "xfn",
            "status",
            "original_title",
            "nav_menu_term_id",
            "_invalid",
        ];
        let mut out = php_array_slice_assoc(&def, &slice_keys);
        for k in [
            "position",
            "object_id",
            "menu_item_parent",
            "nav_menu_term_id",
        ] {
            let n = out.get(&key(k)).map(Value::to_int).unwrap_or(0);
            out.insert(key(k), Value::Int(n));
        }
        for k in ["type", "object", "target"] {
            let raw = out
                .get(&key(k))
                .map(Value::to_string_bytes)
                .unwrap_or_default();
            let clean = sanitize_key(ctx, &raw);
            out.insert(key(k), clean);
        }
        for k in ["xfn", "classes"] {
            let parts: Vec<String> = match out.get(&key(k)) {
                Some(Value::Array(a)) => a.iter().map(|(_, v)| php_str(v)).collect(),
                Some(v) => php_str(v).split(' ').map(str::to_owned).collect(),
                None => vec![String::new()],
            };
            let cleaned = parts
                .iter()
                .map(|p| sanitize_html_class_str(ctx, p))
                .collect::<Vec<_>>()
                .join(" ");
            out.insert(key(k), text(&cleaned));
        }

        // Apply post save_pre filters with wp_slash / wp_unslash.
        for (field, hook) in [
            ("title", "title_save_pre"),
            ("attr_title", "excerpt_save_pre"),
            ("description", "content_save_pre"),
        ] {
            let raw = out.get(&key(field)).cloned().unwrap_or_else(|| text(""));
            let slashed = wp_slash(raw);
            let filtered = apply_filters(ctx, hook, slashed, &[]);
            out.insert(key(field), wp_unslash(filtered));
        }

        let raw_url = out.get(&key("url")).map(php_str).unwrap_or_default();
        if !raw_url.is_empty() {
            let clean_url = sanitize_url(ctx, text(&raw_url), Value::Null)
                .map(|v| php_str(&v))
                .unwrap_or_default();
            if clean_url.is_empty() {
                return Err(CustomizeErrorInfo::new("invalid_url", "Invalid URL."));
            }
            out.insert(key("url"), text(&clean_url));
        }

        let status = out.get(&key("status")).map(php_str).unwrap_or_default();
        if status != "publish" {
            out.insert(key("status"), text("draft"));
        }
        let inv = out.get(&key("_invalid")).is_some_and(truthy);
        out.insert(key("_invalid"), Value::Bool(inv));

        let hook = format!("customize_sanitize_{}", self.id);
        Ok(apply_filters(ctx, &hook, Value::Array(out), &[]))
    }

    /// `WP_Customize_Nav_Menu_Item_Setting::update()`.
    pub fn update<FD, FM, FP, FU>(
        &mut self,
        value: &Value,
        delete_post: FD,
        resolve_placeholder_menu: FM,
        resolve_placeholder_parent: FP,
        upsert_item: FU,
    ) -> bool
    where
        FD: FnOnce(i64) -> bool,
        FM: FnOnce(i64) -> Result<i64, CustomizeErrorInfo>,
        FP: FnOnce(i64) -> Result<i64, CustomizeErrorInfo>,
        FU: FnOnce(i64, i64, &PhpArray) -> Result<i64, CustomizeErrorInfo>,
    {
        if self.is_updated {
            return self.update_status.as_deref() != Some("error");
        }
        self.is_updated = true;
        let is_placeholder = self.post_id < 0;
        let is_delete = matches!(value, Value::Bool(false));
        self.cached_value = Some(value.clone());

        if is_delete {
            if is_placeholder || delete_post(self.post_id) {
                self.update_status = Some("deleted".to_owned());
            } else {
                self.update_error = Some(CustomizeErrorInfo::new("delete_failure", ""));
                self.update_status = Some("error".to_owned());
            }
            return self.update_status.as_deref() != Some("error");
        }

        let Value::Array(arr) = value else {
            return true;
        };
        let mut nav_menu_term_id = arr
            .get(&key("nav_menu_term_id"))
            .map(Value::to_int)
            .unwrap_or(0);
        if nav_menu_term_id < 0 {
            match resolve_placeholder_menu(nav_menu_term_id) {
                Ok(real_id) => nav_menu_term_id = real_id,
                Err(e) => {
                    self.update_status = Some("error".to_owned());
                    self.update_error = Some(e);
                    return false;
                }
            }
        }
        let mut menu_item_parent = arr
            .get(&key("menu_item_parent"))
            .map(Value::to_int)
            .unwrap_or(0);
        if menu_item_parent < 0 {
            match resolve_placeholder_parent(menu_item_parent) {
                Ok(real_id) => menu_item_parent = real_id,
                Err(e) => {
                    self.update_status = Some("error".to_owned());
                    self.update_error = Some(e);
                    return false;
                }
            }
        }

        let mut menu_item_data = PhpArray::new();
        let copy = |dst: &mut PhpArray, dst_k: &str, src_k: &str| {
            if let Some(v) = arr.get(&key(src_k)) {
                dst.insert(key(dst_k), v.clone());
            }
        };
        copy(&mut menu_item_data, "menu-item-object-id", "object_id");
        copy(&mut menu_item_data, "menu-item-object", "object");
        menu_item_data.insert(key("menu-item-parent-id"), Value::Int(menu_item_parent));
        copy(&mut menu_item_data, "menu-item-position", "position");
        copy(&mut menu_item_data, "menu-item-type", "type");
        copy(&mut menu_item_data, "menu-item-title", "title");
        copy(&mut menu_item_data, "menu-item-url", "url");
        copy(&mut menu_item_data, "menu-item-description", "description");
        copy(&mut menu_item_data, "menu-item-attr-title", "attr_title");
        copy(&mut menu_item_data, "menu-item-target", "target");
        copy(&mut menu_item_data, "menu-item-classes", "classes");
        copy(&mut menu_item_data, "menu-item-xfn", "xfn");
        copy(&mut menu_item_data, "menu-item-status", "status");

        let item_db_id = if is_placeholder { 0 } else { self.post_id };
        match upsert_item(nav_menu_term_id, item_db_id, &menu_item_data) {
            Err(e) => {
                self.update_status = Some("error".to_owned());
                self.update_error = Some(e);
            }
            Ok(new_id) => {
                if is_placeholder {
                    self.previous_post_id = Some(self.post_id);
                    self.post_id = new_id;
                    self.update_status = Some("inserted".to_owned());
                } else {
                    self.update_status = Some("updated".to_owned());
                }
            }
        }
        self.update_status.as_deref() != Some("error")
    }

    /// `WP_Customize_Nav_Menu_Item_Setting::amend_customize_save_response()`.
    pub fn amend_customize_save_response(&self, mut data: PhpArray) -> PhpArray {
        let mut updates = match data.get(&key("nav_menu_item_updates")) {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };
        let next_idx = updates.iter().count() as i64;
        let mut entry = PhpArray::new();
        entry.insert(key("post_id"), Value::Int(self.post_id));
        entry.insert(
            key("previous_post_id"),
            self.previous_post_id.map(Value::Int).unwrap_or(Value::Null),
        );
        entry.insert(
            key("error"),
            self.update_error
                .as_ref()
                .map(|e| text(&e.code))
                .unwrap_or(Value::Null),
        );
        entry.insert(
            key("status"),
            self.update_status
                .as_deref()
                .map(text)
                .unwrap_or(Value::Null),
        );
        updates.insert(Key::Int(next_idx), Value::Array(entry));
        data.insert(key("nav_menu_item_updates"), Value::Array(updates));
        data
    }
}

// ============================================================================
// WP_Customize_Nav_Menus
// ============================================================================

/// Result of an AJAX nav-menus handler (`wp_send_json_success` / `wp_send_json_error` / `wp_die`).
#[derive(Debug, Clone, PartialEq)]
pub struct NavMenuAjaxResponse {
    pub status_code: u16,
    pub success: Option<bool>,
    pub data: Value,
}

impl NavMenuAjaxResponse {
    pub fn success(data: Value) -> Self {
        Self {
            status_code: 200,
            success: Some(true),
            data,
        }
    }

    pub fn error(data: Value, status_code: u16) -> Self {
        Self {
            status_code,
            success: Some(false),
            data,
        }
    }

    pub fn die(code: i64) -> Self {
        Self {
            status_code: 200,
            success: None,
            data: Value::Int(code),
        }
    }
}

/// A lightweight post record for `WP_Customize_Nav_Menus` available-item queries.
#[derive(Debug, Clone)]
pub struct NavMenuQueryPost {
    pub id: i64,
    pub post_title: String,
    pub post_type: String,
    pub post_status: String,
    pub type_label: String,
    pub url: String,
}

/// A lightweight term record for `WP_Customize_Nav_Menus` available-item queries.
#[derive(Debug, Clone)]
pub struct NavMenuQueryTerm {
    pub term_id: i64,
    pub name: String,
    pub taxonomy: String,
    pub type_label: String,
    pub url: String,
}

/// `WP_Customize_Nav_Menus` (`wp-includes/class-wp-customize-nav-menus.php`).
#[derive(Debug, Clone, Default)]
pub struct CustomizeNavMenus {
    pub preview_nav_menu_instance_args: PhpArray,
    pub preview_hooks_registered: Vec<(&'static str, &'static str, i64)>,
    pub preview_scripts_enqueued: Vec<String>,
    pub auto_draft_protected: bool,
}

impl CustomizeNavMenus {
    /// `WP_Customize_Nav_Menus::intval_base10()`.
    pub fn intval_base10(value: &Value) -> i64 {
        match value {
            Value::Int(i) => *i,
            Value::Float(f) => *f as i64,
            Value::Bool(b) => i64::from(*b),
            Value::Null => 0,
            Value::Array(a) => i64::from(a.iter().next().is_some()),
            Value::Object { .. } => 1,
            Value::String(b) => {
                let s = String::from_utf8_lossy(b);
                let trimmed = s.trim_start_matches(|c: char| {
                    matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0b' | '\x0c')
                });
                let mut chars = trimmed.chars().peekable();
                let mut neg = false;
                if let Some(&c) = chars.peek() {
                    if c == '-' {
                        neg = true;
                        chars.next();
                    } else if c == '+' {
                        chars.next();
                    }
                }
                let mut acc: i64 = 0;
                for c in chars {
                    if let Some(d) = c.to_digit(10) {
                        acc = acc.saturating_mul(10).saturating_add(i64::from(d));
                    } else {
                        break;
                    }
                }
                if neg { acc.saturating_neg() } else { acc }
            }
        }
    }

    /// `WP_Customize_Nav_Menus::filter_dynamic_setting_args()`.
    pub fn filter_dynamic_setting_args(setting_args: Value, setting_id: &str) -> Value {
        if NavMenuSetting::parse_id(setting_id).is_some() {
            let mut a = PhpArray::new();
            a.insert(key("type"), text(NavMenuSetting::TYPE));
            a.insert(key("transport"), text("postMessage"));
            Value::Array(a)
        } else if NavMenuItemSetting::parse_id(setting_id).is_some() {
            let mut a = PhpArray::new();
            a.insert(key("type"), text(NavMenuItemSetting::TYPE));
            a.insert(key("transport"), text("postMessage"));
            Value::Array(a)
        } else {
            setting_args
        }
    }

    /// `WP_Customize_Nav_Menus::filter_dynamic_setting_class()`.
    pub fn filter_dynamic_setting_class(
        setting_class: &str,
        _setting_id: &str,
        setting_args: &PhpArray,
    ) -> String {
        let kind = setting_args
            .get(&key("type"))
            .filter(|v| truthy(v))
            .map(php_str);
        match kind.as_deref() {
            Some(NavMenuSetting::TYPE) => "WP_Customize_Nav_Menu_Setting".to_owned(),
            Some(NavMenuItemSetting::TYPE) => "WP_Customize_Nav_Menu_Item_Setting".to_owned(),
            _ => setting_class.to_owned(),
        }
    }

    /// `WP_Customize_Nav_Menus::customize_dynamic_partial_args()`.
    pub fn customize_dynamic_partial_args(partial_args: Value, partial_id: &str) -> Value {
        let matched = partial_id
            .strip_prefix("nav_menu_instance[")
            .and_then(|r| r.strip_suffix(']'))
            .is_some_and(is_hex32);
        if !matched {
            return partial_args;
        }
        let mut merged = match partial_args {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        };
        merged.insert(key("type"), text("nav_menu_instance"));
        merged.insert(key("container_inclusive"), Value::Bool(true));
        merged.insert(key("settings"), Value::Array(PhpArray::new()));
        merged.insert(key("capability"), text("edit_theme_options"));
        Value::Array(merged)
    }

    /// `WP_Customize_Nav_Menus::hash_nav_menu_args()`.
    pub fn hash_nav_menu_args<C: AuthContext>(ctx: &mut C, args: &PhpArray) -> String {
        let serialized = php_serialize(&Value::Array(args.clone())).unwrap_or_default();
        wp_hash(ctx, &serialized, "auth").unwrap_or_default()
    }

    /// `WP_Customize_Nav_Menus::filter_wp_nav_menu_args()`.
    pub fn filter_wp_nav_menu_args<C: AuthContext>(
        &mut self,
        ctx: &mut C,
        mut args: PhpArray,
    ) -> PhpArray {
        let echo_ok = args.get(&key("echo")).is_some_and(truthy);
        let fallback_ok = args
            .get(&key("fallback_cb"))
            .is_none_or(|v| !truthy(v) || matches!(v, Value::String(_)));
        let walker_ok = args
            .get(&key("walker"))
            .is_none_or(|v| !truthy(v) || matches!(v, Value::String(_)));
        let has_location = args.get(&key("theme_location")).is_some_and(truthy);
        let has_menu = args.get(&key("menu")).is_some_and(|v| {
            truthy(v)
                && (matches!(v, Value::Int(_) | Value::Float(_) | Value::Object { .. })
                    || matches!(v, Value::String(b) if std::str::from_utf8(b).is_ok_and(|s| s.trim().parse::<f64>().is_ok())))
        });
        let has_container = args.get(&key("container")).is_some_and(truthy)
            || args
                .get(&key("items_wrap"))
                .is_some_and(|v| php_str(v).starts_with('<'));

        let can_partial_refresh =
            echo_ok && fallback_ok && walker_ok && (has_location || has_menu) && has_container;
        args.insert(key("can_partial_refresh"), Value::Bool(can_partial_refresh));

        let mut exported_args = args.clone();
        if !can_partial_refresh {
            exported_args.insert(key("fallback_cb"), text(""));
            exported_args.insert(key("walker"), text(""));
        }
        if let Some(m) = exported_args.get(&key("menu")).cloned()
            && matches!(m, Value::Object { .. })
            && let Some(tid) = get_obj_or_arr_field(&m, "term_id")
        {
            exported_args.insert(key("menu"), tid.clone());
        }

        let mut exported_args = ksort_php_array(&exported_args);
        let hmac = Self::hash_nav_menu_args(ctx, &exported_args);
        exported_args.insert(key("args_hmac"), text(&hmac));

        args.insert(
            key("customize_preview_nav_menus_args"),
            Value::Array(exported_args.clone()),
        );
        self.preview_nav_menu_instance_args
            .insert(key(&hmac), Value::Array(exported_args));
        args
    }

    /// `WP_Customize_Nav_Menus::filter_wp_nav_menu()`.
    pub fn filter_wp_nav_menu<C: EscapeContext>(
        ctx: &mut C,
        nav_menu_content: &str,
        args: &PhpArray,
    ) -> String {
        let Some(Value::Array(preview_args)) = args.get(&key("customize_preview_nav_menus_args"))
        else {
            return nav_menu_content.to_owned();
        };
        if !preview_args
            .get(&key("can_partial_refresh"))
            .is_some_and(truthy)
        {
            return nav_menu_content.to_owned();
        }
        let hmac = preview_args
            .get(&key("args_hmac"))
            .map(php_str)
            .unwrap_or_default();
        let pid_attr = esc_attr_str(ctx, &format!("nav_menu_instance[{hmac}]"));
        let json_bytes =
            wp_json_encode(&Value::Array(preview_args.clone()), 0, 512).unwrap_or_default();
        let json_str = String::from_utf8_lossy(&json_bytes);
        let ctx_attr = esc_attr_str(ctx, &json_str);
        let attributes = format!(
            " data-customize-partial-id=\"{pid_attr}\" data-customize-partial-type=\"nav_menu_instance\" data-customize-partial-placement-context=\"{ctx_attr}\""
        );
        // preg_replace( '#^(<\w+)#', '$1 ' . str_replace( '\\', '\\\\', $attributes ), $nav_menu_content, 1 )
        if let Some(rest) = nav_menu_content.strip_prefix('<') {
            let tag_len = rest
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                .count();
            if tag_len > 0 {
                let split_at = 1 + tag_len;
                let mut out = String::with_capacity(nav_menu_content.len() + attributes.len() + 1);
                out.push_str(&nav_menu_content[..split_at]);
                out.push(' ');
                out.push_str(&attributes);
                out.push_str(&nav_menu_content[split_at..]);
                return out;
            }
        }
        nav_menu_content.to_owned()
    }

    /// `WP_Customize_Nav_Menus::customize_preview_init()`.
    pub fn customize_preview_init(&mut self) {
        self.preview_hooks_registered = vec![
            ("wp_enqueue_scripts", "customize_preview_enqueue_deps", 10),
            ("wp_nav_menu_args", "filter_wp_nav_menu_args", 1000),
            ("wp_nav_menu", "filter_wp_nav_menu", 10),
            ("wp_footer", "export_preview_data", 1),
            (
                "customize_render_partials_response",
                "export_partial_rendered_nav_menu_instances",
                10,
            ),
        ];
    }

    /// `WP_Customize_Nav_Menus::customize_preview_enqueue_deps()`.
    pub fn customize_preview_enqueue_deps(&mut self) {
        if !self
            .preview_scripts_enqueued
            .iter()
            .any(|s| s == "customize-preview-nav-menus")
        {
            self.preview_scripts_enqueued
                .push("customize-preview-nav-menus".to_owned());
        }
    }

    /// `WP_Customize_Nav_Menus::make_auto_draft_status_previewable()`.
    pub fn make_auto_draft_status_previewable(&mut self) {
        self.auto_draft_protected = true;
    }

    /// `WP_Customize_Nav_Menus::export_preview_data()`.
    pub fn export_preview_data(&self) -> String {
        let mut exports = PhpArray::new();
        exports.insert(
            key("navMenuInstanceArgs"),
            Value::Array(self.preview_nav_menu_instance_args.clone()),
        );
        // JSON_HEX_TAG (1) | JSON_UNESCAPED_SLASHES (64) = 65
        let encoded = wp_json_encode(&Value::Array(exports), 1 | 64, 512).unwrap_or_default();
        let json_str = String::from_utf8_lossy(&encoded);
        format!(
            "<script>\nvar _wpCustomizePreviewNavMenusExports = {json_str};\n//# sourceURL=WP_Customize_Nav_Menus%3A%3Aexport_preview_data\n</script>\n"
        )
    }

    /// `WP_Customize_Nav_Menus::export_partial_rendered_nav_menu_instances()`.
    pub fn export_partial_rendered_nav_menu_instances(&self, mut response: PhpArray) -> PhpArray {
        response.insert(
            key("nav_menu_instance_args"),
            Value::Array(self.preview_nav_menu_instance_args.clone()),
        );
        response
    }

    /// `WP_Customize_Nav_Menus::render_nav_menu_partial()`.
    pub fn render_nav_menu_partial<C: AuthContext, F>(
        &self,
        ctx: &mut C,
        mut nav_menu_args: PhpArray,
        render_menu: F,
    ) -> Option<String>
    where
        F: FnOnce(&PhpArray) -> String,
    {
        let provided_hmac = nav_menu_args
            .remove(&key("args_hmac"))
            .map(|v| php_str(&v))?;
        let sorted = ksort_php_array(&nav_menu_args);
        let expected_hmac = Self::hash_nav_menu_args(ctx, &sorted);
        if !constant_time_eq(expected_hmac.as_bytes(), provided_hmac.as_bytes()) {
            return None;
        }
        Some(render_menu(&sorted))
    }

    /// `WP_Customize_Nav_Menus::sanitize_nav_menus_created_posts()`.
    pub fn sanitize_nav_menus_created_posts<FL, FC>(
        value: &Value,
        mut lookup_post: FL,
        mut can_publish_and_edit: FC,
    ) -> Vec<i64>
    where
        FL: FnMut(i64) -> Option<(i64, String, String)>, // (ID, post_status, post_type)
        FC: FnMut(&str, i64) -> bool,
    {
        let parsed = wp_parse_id_list(value);
        let mut out = Vec::new();
        for (_, v) in parsed.iter() {
            let post_id = v.to_int();
            if post_id == 0 {
                continue;
            }
            let Some((id, status, post_type)) = lookup_post(post_id) else {
                continue;
            };
            if status != "auto-draft" && status != "draft" {
                continue;
            }
            if !can_publish_and_edit(&post_type, post_id) {
                continue;
            }
            out.push(id);
        }
        out
    }

    /// `WP_Customize_Nav_Menus::save_nav_menus_created_posts()`.
    pub fn save_nav_menus_created_posts<FS, FT, FM, FU, FD>(
        post_ids: &[i64],
        mut get_post_status: FS,
        mut get_post_type: FT,
        mut get_draft_post_name: FM,
        mut update_post: FU,
        mut delete_draft_post_name: FD,
    ) where
        FS: FnMut(i64) -> Option<String>,
        FT: FnMut(i64) -> Option<String>,
        FM: FnMut(i64) -> Option<String>,
        FU: FnMut(i64, &str, Option<&str>),
        FD: FnMut(i64),
    {
        for &post_id in post_ids {
            let status = get_post_status(post_id);
            if !matches!(status.as_deref(), Some("auto-draft" | "draft")) {
                continue;
            }
            let target_status = if get_post_type(post_id).as_deref() == Some("attachment") {
                "inherit"
            } else {
                "publish"
            };
            let draft_name = get_draft_post_name(post_id).filter(|s| !s.is_empty());
            update_post(post_id, target_status, draft_name.as_deref());
            delete_draft_post_name(post_id);
        }
    }

    /// `WP_Customize_Nav_Menus::insert_auto_draft_post()`.
    pub fn insert_auto_draft_post<C: HookContext, F>(
        ctx: &mut C,
        changeset_uuid: &str,
        postarr: &PhpArray,
        insert_fn: F,
    ) -> Result<i64, CustomizeErrorInfo>
    where
        F: FnOnce(&PhpArray) -> Result<i64, CustomizeErrorInfo>,
    {
        if postarr.get(&key("post_type")).is_none() {
            return Err(CustomizeErrorInfo::new(
                "unknown_post_type",
                "Invalid post type.",
            ));
        }
        if postarr.get(&key("post_title")).is_none_or(|v| !truthy(v)) {
            return Err(CustomizeErrorInfo::new("empty_title", "Empty title."));
        }
        if postarr.get(&key("post_status")).is_some_and(truthy) {
            return Err(CustomizeErrorInfo::new(
                "status_forbidden",
                "Status is forbidden.",
            ));
        }

        let mut prepared = postarr.clone();
        prepared.insert(key("post_status"), text("auto-draft"));
        let post_name = match prepared.get(&key("post_name")) {
            Some(v) if truthy(v) => php_str(v),
            _ => {
                let title = prepared
                    .get(&key("post_title"))
                    .map(php_str)
                    .unwrap_or_default();
                sanitize_title_str(ctx, &title)
            }
        };
        let mut meta_input = match prepared.get(&key("meta_input")) {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };
        meta_input.insert(key("_customize_draft_post_name"), text(&post_name));
        meta_input.insert(key("_customize_changeset_uuid"), text(changeset_uuid));
        prepared.insert(key("meta_input"), Value::Array(meta_input));
        prepared.remove(&key("post_name"));

        insert_fn(&prepared)
    }

    /// `WP_Customize_Nav_Menus::load_available_items_query()`.
    #[allow(clippy::too_many_arguments)]
    pub fn load_available_items_query<C: HookContext>(
        ctx: &mut C,
        object_type: &str,
        object_name: &str,
        page: i64,
        post_type_valid: bool,
        home_url: &str,
        include_home_link: bool,
        post_type_archive: Option<(&str, &str)>, // (title, url)
        posts: &[NavMenuQueryPost],
        terms: Option<&[NavMenuQueryTerm]>,
    ) -> Result<PhpArray, CustomizeErrorInfo> {
        let mut items = Vec::<PhpArray>::new();

        if object_type == "post_type" {
            if !post_type_valid {
                return Err(CustomizeErrorInfo::new("nav_menus_invalid_post_type", ""));
            }
            if page == 0 && object_name == "page" && include_home_link {
                let mut home = PhpArray::new();
                home.insert(key("id"), text("home"));
                home.insert(key("title"), text("Home"));
                home.insert(key("type"), text("custom"));
                home.insert(key("type_label"), text("Custom Link"));
                home.insert(key("object"), text(""));
                home.insert(key("url"), text(home_url));
                items.push(home);
            } else if object_name != "post"
                && page == 0
                && let Some((archive_title, archive_url)) = post_type_archive
            {
                let mut arch = PhpArray::new();
                arch.insert(key("id"), text(&format!("{object_name}-archive")));
                arch.insert(key("title"), text(archive_title));
                arch.insert(key("original_title"), text(archive_title));
                arch.insert(key("type"), text("post_type_archive"));
                arch.insert(key("type_label"), text("Post Type Archive"));
                arch.insert(key("object"), text(object_name));
                arch.insert(key("url"), text(archive_url));
                items.push(arch);
            }

            for p in posts {
                let raw_title = if p.post_title.is_empty() {
                    format!("#{} (no title)", p.id)
                } else {
                    p.post_title.clone()
                };
                let title =
                    String::from_utf8_lossy(&html_entity_decode_quotes(raw_title.as_bytes()))
                        .into_owned();
                let mut item = PhpArray::new();
                item.insert(key("id"), text(&format!("post-{}", p.id)));
                item.insert(key("title"), text(&title));
                item.insert(key("original_title"), text(&title));
                item.insert(key("type"), text("post_type"));
                item.insert(key("type_label"), text(&p.type_label));
                item.insert(key("object"), text(&p.post_type));
                item.insert(key("object_id"), Value::Int(p.id));
                item.insert(key("url"), text(&p.url));
                items.push(item);
            }
        } else if object_type == "taxonomy" {
            let Some(terms) = terms else {
                return Err(CustomizeErrorInfo::new(
                    "invalid_taxonomy",
                    "Invalid taxonomy.",
                ));
            };
            for t in terms {
                let title = String::from_utf8_lossy(&html_entity_decode_quotes(t.name.as_bytes()))
                    .into_owned();
                let mut item = PhpArray::new();
                item.insert(key("id"), text(&format!("term-{}", t.term_id)));
                item.insert(key("title"), text(&title));
                item.insert(key("original_title"), text(&title));
                item.insert(key("type"), text("taxonomy"));
                item.insert(key("type_label"), text(&t.type_label));
                item.insert(key("object"), text(&t.taxonomy));
                item.insert(key("object_id"), Value::Int(t.term_id));
                item.insert(key("url"), text(&t.url));
                items.push(item);
            }
        }

        let mut arr = PhpArray::new();
        for (i, it) in items.into_iter().enumerate() {
            arr.insert(Key::Int(i as i64), Value::Array(it));
        }
        let filtered = apply_filters(
            ctx,
            "customize_nav_menu_available_items",
            Value::Array(arr.clone()),
            &[text(object_type), text(object_name), Value::Int(page)],
        );
        match filtered {
            Value::Array(a) => Ok(a),
            _ => Ok(arr),
        }
    }

    /// `WP_Customize_Nav_Menus::search_available_items_query()`.
    pub fn search_available_items_query<C: HookContext>(
        ctx: &mut C,
        args: &PhpArray,
        posts: &[NavMenuQueryPost],
        terms: &[NavMenuQueryTerm],
        has_front_page: bool,
        home_url: &str,
    ) -> PhpArray {
        let mut items = Vec::<PhpArray>::new();
        for p in posts {
            let raw_title = if p.post_title.is_empty() {
                format!("#{} (no title)", p.id)
            } else {
                p.post_title.clone()
            };
            let title = String::from_utf8_lossy(&html_entity_decode_quotes(raw_title.as_bytes()))
                .into_owned();
            let mut item = PhpArray::new();
            item.insert(key("id"), text(&format!("post-{}", p.id)));
            item.insert(key("title"), text(&title));
            item.insert(key("type"), text("post_type"));
            item.insert(key("type_label"), text(&p.type_label));
            item.insert(key("object"), text(&p.post_type));
            item.insert(key("object_id"), Value::Int(p.id));
            item.insert(key("url"), text(&p.url));
            items.push(item);
        }
        for t in terms {
            let title =
                String::from_utf8_lossy(&html_entity_decode_quotes(t.name.as_bytes())).into_owned();
            let mut item = PhpArray::new();
            item.insert(key("id"), text(&format!("term-{}", t.term_id)));
            item.insert(key("title"), text(&title));
            item.insert(key("type"), text("taxonomy"));
            item.insert(key("type_label"), text(&t.type_label));
            item.insert(key("object"), text(&t.taxonomy));
            item.insert(key("object_id"), Value::Int(t.term_id));
            item.insert(key("url"), text(&t.url));
            items.push(item);
        }
        if let Some(s_val) = args.get(&key("s"))
            && !has_front_page
        {
            let needle = php_str(s_val).to_lowercase();
            let home_title = "Home";
            if !needle.is_empty() && home_title.to_lowercase().contains(&needle) {
                let mut home = PhpArray::new();
                home.insert(key("id"), text("home"));
                home.insert(key("title"), text(home_title));
                home.insert(key("type"), text("custom"));
                home.insert(key("type_label"), text("Custom Link"));
                home.insert(key("object"), text(""));
                home.insert(key("url"), text(home_url));
                items.push(home);
            }
        }
        let mut arr = PhpArray::new();
        for (i, it) in items.into_iter().enumerate() {
            arr.insert(Key::Int(i as i64), Value::Array(it));
        }
        let filtered = apply_filters(
            ctx,
            "customize_nav_menu_searched_items",
            Value::Array(arr.clone()),
            &[Value::Array(args.clone())],
        );
        match filtered {
            Value::Array(a) => a,
            _ => arr,
        }
    }

    /// `WP_Customize_Nav_Menus::ajax_load_available_items()`.
    pub fn ajax_load_available_items<C: HookContext, F>(
        ctx: &mut C,
        nonce_ok: bool,
        can_edit_theme_options: bool,
        post: &PhpArray,
        mut run_query: F,
    ) -> NavMenuAjaxResponse
    where
        F: FnMut(&mut C, &str, &str, i64) -> Result<PhpArray, CustomizeErrorInfo>,
    {
        if !nonce_ok || !can_edit_theme_options {
            return NavMenuAjaxResponse::die(-1);
        }
        let item_types: Vec<PhpArray> = match post.get(&key("item_types")) {
            Some(Value::Array(a)) => a
                .iter()
                .filter_map(|(_, v)| match v {
                    Value::Array(sub) => Some(sub.clone()),
                    _ => None,
                })
                .collect(),
            _ => {
                if let (Some(t), Some(o)) = (post.get(&key("type")), post.get(&key("object"))) {
                    let mut single = PhpArray::new();
                    single.insert(key("type"), t.clone());
                    single.insert(key("object"), o.clone());
                    let pg = post
                        .get(&key("page"))
                        .map(|v| v.to_int().abs())
                        .unwrap_or(0);
                    single.insert(key("page"), Value::Int(pg));
                    vec![single]
                } else {
                    return NavMenuAjaxResponse::error(
                        text("nav_menus_missing_type_or_object_parameter"),
                        200,
                    );
                }
            }
        };

        let mut all_items = PhpArray::new();
        for it in item_types {
            let raw_t = it.get(&key("type")).filter(|v| truthy(v)).map(php_str);
            let raw_o = it.get(&key("object")).filter(|v| truthy(v)).map(php_str);
            let (Some(raw_t), Some(raw_o)) = (raw_t, raw_o) else {
                return NavMenuAjaxResponse::error(
                    text("nav_menus_missing_type_or_object_parameter"),
                    200,
                );
            };
            let clean_t = php_str(&sanitize_key(ctx, raw_t.as_bytes()));
            let clean_o = php_str(&sanitize_key(ctx, raw_o.as_bytes()));
            let pg = it.get(&key("page")).map(|v| v.to_int().abs()).unwrap_or(0);
            match run_query(ctx, &clean_t, &clean_o, pg) {
                Ok(items) => {
                    all_items.insert(key(&format!("{raw_t}:{raw_o}")), Value::Array(items));
                }
                Err(e) => {
                    return NavMenuAjaxResponse::error(text(&e.code), 200);
                }
            }
        }
        let mut data = PhpArray::new();
        data.insert(key("items"), Value::Array(all_items));
        NavMenuAjaxResponse::success(Value::Array(data))
    }

    /// `WP_Customize_Nav_Menus::ajax_search_available_items()`.
    pub fn ajax_search_available_items<C: EscapeContext, F>(
        ctx: &mut C,
        nonce_ok: bool,
        can_edit_theme_options: bool,
        post: &PhpArray,
        run_search: F,
    ) -> NavMenuAjaxResponse
    where
        F: FnOnce(&mut C, &PhpArray) -> PhpArray,
    {
        if !nonce_ok || !can_edit_theme_options {
            return NavMenuAjaxResponse::die(-1);
        }
        let Some(raw_search) = post.get(&key("search")).filter(|v| truthy(v)) else {
            return NavMenuAjaxResponse::error(text("nav_menus_missing_search_parameter"), 200);
        };
        let mut p = post
            .get(&key("page"))
            .map(|v| v.to_int().abs())
            .unwrap_or(0);
        if p < 1 {
            p = 1;
        }
        let s = sanitize_text_field_str(ctx, &php_str(raw_search));
        let mut q = PhpArray::new();
        q.insert(key("pagenum"), Value::Int(p));
        q.insert(key("s"), text(&s));
        let items = run_search(ctx, &q);
        if items.iter().next().is_none() {
            let mut err = PhpArray::new();
            err.insert(key("message"), text("No results found."));
            NavMenuAjaxResponse::error(Value::Array(err), 200)
        } else {
            let mut data = PhpArray::new();
            data.insert(key("items"), Value::Array(items));
            NavMenuAjaxResponse::success(Value::Array(data))
        }
    }

    /// `WP_Customize_Nav_Menus::ajax_insert_auto_draft_post()`.
    #[allow(clippy::too_many_arguments)]
    pub fn ajax_insert_auto_draft_post<C: HookContext, FPostType, FInsert>(
        ctx: &mut C,
        changeset_uuid: &str,
        nonce_ok: bool,
        can_customize: bool,
        post: &PhpArray,
        lookup_post_type: FPostType,
        insert_post: FInsert,
    ) -> NavMenuAjaxResponse
    where
        FPostType: FnOnce(&str) -> Option<(bool, String)>, // (can_create_and_publish, singular_name)
        FInsert: FnOnce(&PhpArray) -> Result<(i64, String), CustomizeErrorInfo>, // (post_id, permalink)
    {
        if !nonce_ok {
            return NavMenuAjaxResponse::error(text("bad_nonce"), 400);
        }
        if !can_customize {
            return NavMenuAjaxResponse::error(text("customize_not_allowed"), 403);
        }
        let Some(Value::Array(params)) = post.get(&key("params")).filter(|v| truthy(v)) else {
            return NavMenuAjaxResponse::error(text("missing_params"), 400);
        };
        for (k, _) in params.iter() {
            let ks = match k {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(i) => i.to_string(),
            };
            if ks != "post_type" && ks != "post_title" {
                return NavMenuAjaxResponse::error(text("illegal_params"), 400);
            }
        }
        let post_type = params
            .get(&key("post_type"))
            .map(php_str)
            .unwrap_or_default();
        if post_type.is_empty() {
            return NavMenuAjaxResponse::error(text("missing_post_type_param"), 400);
        }
        let Some((can_create_and_publish, singular_name)) = lookup_post_type(&post_type) else {
            return NavMenuAjaxResponse::error(text("missing_post_type_param"), 400);
        };
        if !can_create_and_publish {
            return NavMenuAjaxResponse::error(text("insufficient_post_permissions"), 403);
        }
        let title = params
            .get(&key("post_title"))
            .map(php_str)
            .unwrap_or_default()
            .trim()
            .to_owned();
        if title.is_empty() {
            return NavMenuAjaxResponse::error(text("missing_post_title"), 400);
        }

        let mut postarr = PhpArray::new();
        postarr.insert(key("post_type"), text(&post_type));
        postarr.insert(key("post_title"), text(&title));

        let mut out_url = String::new();
        let res = Self::insert_auto_draft_post(ctx, changeset_uuid, &postarr, |prepared| {
            let (id, url) = insert_post(prepared)?;
            out_url = url;
            Ok(id)
        });
        match res {
            Err(e) => {
                let name = if singular_name.is_empty() {
                    "Post"
                } else {
                    singular_name.as_str()
                };
                let mut err = PhpArray::new();
                err.insert(
                    key("message"),
                    text(&format!("{name} could not be created: {}", e.message)),
                );
                NavMenuAjaxResponse::error(Value::Array(err), 200)
            }
            Ok(post_id) => {
                let mut data = PhpArray::new();
                data.insert(key("post_id"), Value::Int(post_id));
                data.insert(key("url"), text(&out_url));
                NavMenuAjaxResponse::success(Value::Array(data))
            }
        }
    }
}
