//! Ports of wp-admin/includes/plugin.php menu registration, allowed options,
//! plugin metadata, drop-ins, and active/paused status helpers.

use std::collections::BTreeSet;

use wprs_formatting::kses::{KsesContext, kses};
use wprs_formatting::query_arg::add_query_arg;
use wprs_formatting::slug::sanitize_title;
use wprs_formatting::texturize::{TexturizeContext, wptexturize};
use wprs_formatting::url::{UrlContext, esc_url};
use wprs_hooks::{HookContext, get_file_data, plugin_basename};
use wprs_php::{Key, PhpArray, Value};

/// Mutable admin menu / allowed-options / plugin state corresponding to the
/// WordPress globals used by `wp-admin/includes/plugin.php`.
#[derive(Debug, Default)]
pub(crate) struct AdminPluginState {
    pub menu: PhpArray,
    pub submenu: PhpArray,
    pub admin_page_hooks: PhpArray,
    pub registered_pages: PhpArray,
    pub parent_pages: PhpArray,
    pub wp_real_parent_file: PhpArray,
    pub wp_menu_nopriv: PhpArray,
    pub wp_submenu_nopriv: PhpArray,
    pub pagenow: String,
    pub typenow: String,
    pub plugin_page: Option<String>,
    pub parent_file: String,
    pub title: String,
    pub get_page: Option<String>,
    pub user_caps: BTreeSet<String>,
    pub actions: BTreeSet<String>,
    pub admin_url_base: String,
    pub is_ssl: bool,
    pub plugin_dir: Vec<u8>,
    pub mu_plugin_dir: Vec<u8>,
    pub plugin_paths: Vec<(Vec<u8>, Vec<u8>)>,
    pub allowed_options: PhpArray,
    pub new_allowed_options: Option<PhpArray>,
    pub active_plugins: Vec<String>,
    pub is_multisite: bool,
    pub active_sitewide_plugins: BTreeSet<String>,
    pub paused_plugins: Option<PhpArray>,
}

impl AdminPluginState {
    pub(crate) fn current_user_can(&self, capability: &str) -> bool {
        self.user_caps.contains(capability)
    }

    pub(crate) fn has_action(&self, hook: &str) -> bool {
        self.actions.contains(hook)
    }

    pub(crate) fn add_action(&mut self, hook: &str) {
        self.actions.insert(hook.to_owned());
    }

    pub(crate) fn plugin_basename_str(&self, file: &str) -> String {
        let out = plugin_basename(
            file.as_bytes(),
            &self.plugin_dir,
            &self.mu_plugin_dir,
            &self.plugin_paths,
        );
        String::from_utf8_lossy(&out).into_owned()
    }

    fn set_url_scheme_str(&self, url: &str) -> String {
        let scheme = if self.is_ssl { "https" } else { "http" };
        if let Some(pos) = url.find("://") {
            let prefix = &url[..pos];
            if !prefix.is_empty()
                && prefix
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_')
            {
                return format!("{scheme}://{}", &url[pos + 3..]);
            }
        }
        url.to_owned()
    }

    fn admin_url_str(&self, path: &str) -> String {
        let base = if self.admin_url_base.is_empty() {
            "http://example.org/wp-admin/"
        } else {
            self.admin_url_base.as_str()
        };
        let mut out = base.to_owned();
        if !out.ends_with('/') {
            out.push('/');
        }
        out.push_str(path.trim_start_matches('/'));
        out
    }
}

fn php_string(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

pub(crate) fn php_push(arr: &mut PhpArray, v: Value) {
    let next_idx = arr
        .iter()
        .filter_map(|(k, _)| match k {
            Key::Int(i) if *i >= 0 => Some(*i + 1),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    arr.insert(Key::Int(next_idx), v);
}

fn php_len(arr: &PhpArray) -> usize {
    arr.iter().count()
}

fn php_is_empty_str(s: &str) -> bool {
    s.is_empty() || s == "0"
}

fn php_parse_numeric(v: &Value) -> Option<(f64, String, bool)> {
    match v {
        Value::Int(i) => Some((*i as f64, i.to_string(), true)),
        Value::Float(f) => Some((*f, format_php_float(*f), false)),
        Value::String(bytes) => {
            let s = std::str::from_utf8(bytes).ok()?.trim();
            if s.is_empty() {
                return None;
            }
            if let Ok(i) = s.parse::<i64>() {
                Some((i as f64, String::from_utf8_lossy(bytes).into_owned(), true))
            } else if let Ok(f) = s.parse::<f64>() {
                if f.is_finite() {
                    Some((f, String::from_utf8_lossy(bytes).into_owned(), false))
                } else {
                    None
                }
            } else {
                None
            }
        }
        _ => None,
    }
}

fn format_php_float(v: f64) -> String {
    if v == 0.0 {
        return "0".to_owned();
    }
    if v.fract() == 0.0 && v.abs() < 1e14 {
        return format!("{}", v as i64);
    }
    // PHP's default float-to-string precision is 14 significant digits.
    let s = format!("{v:.14}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_owned()
}

fn ksort_php_array(arr: &PhpArray) -> PhpArray {
    let mut entries: Vec<(Key, Value)> = arr.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    entries.sort_by(|(ka, _), (kb, _)| match (ka, kb) {
        (Key::Int(a), Key::Int(b)) => a.cmp(b),
        (Key::String(a), Key::String(b)) => a.cmp(b),
        (Key::Int(a), Key::String(b)) => a.to_string().as_bytes().cmp(b.as_slice()),
        (Key::String(a), Key::Int(b)) => a.as_slice().cmp(b.to_string().as_bytes()),
    });
    let mut out = PhpArray::new();
    for (k, v) in entries {
        out.insert(k, v);
    }
    out
}

/// Port of `wp-admin/includes/plugin.php::add_menu_page`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn add_menu_page<C: HookContext>(
    ctx: &mut C,
    state: &mut AdminPluginState,
    page_title: &str,
    menu_title: &str,
    capability: &str,
    menu_slug: &str,
    callback: &str,
    icon_url: &str,
    position: Option<&Value>,
) -> String {
    let menu_slug = state.plugin_basename_str(menu_slug);

    let sanitized_title = sanitize_title::<C, ()>(ctx, menu_title.as_bytes(), b"")
        .unwrap_or_else(|_| menu_title.as_bytes().to_vec());
    state.admin_page_hooks.insert(
        Key::from_bytes(menu_slug.as_bytes().to_vec()),
        Value::String(sanitized_title),
    );

    let hookname = get_plugin_page_hookname(state, &menu_slug, "");

    if !php_is_empty_str(callback)
        && !php_is_empty_str(&hookname)
        && state.current_user_can(capability)
    {
        state.add_action(&hookname);
    }

    let (resolved_icon_url, icon_class) = if php_is_empty_str(icon_url) {
        ("dashicons-admin-generic".to_owned(), "menu-icon-generic ")
    } else {
        (state.set_url_scheme_str(icon_url), "")
    };

    let mut new_menu = PhpArray::new();
    php_push(&mut new_menu, Value::String(menu_title.as_bytes().to_vec()));
    php_push(&mut new_menu, Value::String(capability.as_bytes().to_vec()));
    php_push(&mut new_menu, Value::String(menu_slug.as_bytes().to_vec()));
    php_push(&mut new_menu, Value::String(page_title.as_bytes().to_vec()));
    php_push(
        &mut new_menu,
        Value::String(format!("menu-top {icon_class}{hookname}").into_bytes()),
    );
    php_push(&mut new_menu, Value::String(hookname.as_bytes().to_vec()));
    php_push(&mut new_menu, Value::String(resolved_icon_url.into_bytes()));

    let numeric_pos = position.and_then(php_parse_numeric);
    if let Some((pos_f64, pos_str, _)) = numeric_pos {
        let key = Key::from_bytes(pos_str.as_bytes().to_vec());
        if state
            .menu
            .get(&key)
            .is_some_and(|v| !matches!(v, Value::Null))
        {
            let hash_input = format!("{menu_slug}{menu_title}");
            let md5 = wprs_php::functions::md5_hex(hash_input.as_bytes());
            let tail = &md5[md5.len() - 4..];
            let tail_val = u32::from_str_radix(tail, 16).unwrap_or(0) as f64;
            let collision_avoider = tail_val * 0.00001;
            let adjusted = pos_f64 + collision_avoider;
            let adjusted_str = format_php_float(adjusted);
            state.menu.insert(
                Key::from_bytes(adjusted_str.into_bytes()),
                Value::Array(new_menu),
            );
        } else {
            state.menu.insert(key, Value::Array(new_menu));
        }
    } else {
        php_push(&mut state.menu, Value::Array(new_menu));
    }

    state.registered_pages.insert(
        Key::from_bytes(hookname.as_bytes().to_vec()),
        Value::Bool(true),
    );
    state.parent_pages.insert(
        Key::from_bytes(menu_slug.as_bytes().to_vec()),
        Value::Bool(false),
    );

    hookname
}

/// Port of `wp-admin/includes/plugin.php::add_submenu_page`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn add_submenu_page(
    state: &mut AdminPluginState,
    parent_slug: &str,
    page_title: &str,
    menu_title: &str,
    capability: &str,
    menu_slug: &str,
    callback: &str,
    position: Option<&Value>,
) -> Value {
    let menu_slug = state.plugin_basename_str(menu_slug);
    let mut parent_slug = state.plugin_basename_str(parent_slug);

    if let Some(real) = state.wp_real_parent_file.get_bytes(parent_slug.as_bytes())
        && !matches!(real, Value::Null)
    {
        parent_slug = php_string(real);
    }

    if !state.current_user_can(capability) {
        let pkey = Key::from_bytes(parent_slug.as_bytes().to_vec());
        let mut inner = match state.wp_submenu_nopriv.get(&pkey) {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };
        inner.insert(
            Key::from_bytes(menu_slug.as_bytes().to_vec()),
            Value::Bool(true),
        );
        state.wp_submenu_nopriv.insert(pkey, Value::Array(inner));
        return Value::Bool(false);
    }

    let pkey = Key::from_bytes(parent_slug.as_bytes().to_vec());
    let has_submenu = state
        .submenu
        .get(&pkey)
        .is_some_and(|v| !matches!(v, Value::Null));
    if !has_submenu && menu_slug != parent_slug {
        let mut initial = PhpArray::new();
        for (_, item) in state.menu.iter() {
            if let Value::Array(parent_menu) = item {
                let p_slug = parent_menu
                    .get(&Key::Int(2))
                    .map(php_string)
                    .unwrap_or_default();
                let p_cap = parent_menu
                    .get(&Key::Int(1))
                    .map(php_string)
                    .unwrap_or_default();
                if p_slug == parent_slug && state.current_user_can(&p_cap) {
                    let mut sliced = PhpArray::new();
                    for (_, v) in parent_menu.iter().take(4) {
                        php_push(&mut sliced, v.clone());
                    }
                    php_push(&mut initial, Value::Array(sliced));
                }
            }
        }
        if !initial.is_empty() {
            state.submenu.insert(pkey.clone(), Value::Array(initial));
        }
    }

    let mut new_sub_menu = PhpArray::new();
    php_push(
        &mut new_sub_menu,
        Value::String(menu_title.as_bytes().to_vec()),
    );
    php_push(
        &mut new_sub_menu,
        Value::String(capability.as_bytes().to_vec()),
    );
    php_push(
        &mut new_sub_menu,
        Value::String(menu_slug.as_bytes().to_vec()),
    );
    php_push(
        &mut new_sub_menu,
        Value::String(page_title.as_bytes().to_vec()),
    );

    let numeric_pos = position.and_then(php_parse_numeric);
    let mut sub_arr = match state.submenu.get(&pkey) {
        Some(Value::Array(a)) => a.clone(),
        _ => PhpArray::new(),
    };
    let existed = state
        .submenu
        .get(&pkey)
        .is_some_and(|v| !matches!(v, Value::Null));

    if numeric_pos.is_none()
        || !existed
        || numeric_pos
            .as_ref()
            .is_some_and(|(p, _, _)| *p >= php_len(&sub_arr) as f64)
    {
        php_push(&mut sub_arr, Value::Array(new_sub_menu));
    } else if let Some((pos_f64, _, _)) = numeric_pos {
        let clamped = pos_f64.max(0.0);
        let pos_idx = (clamped as i64).unsigned_abs() as usize;
        if pos_idx == 0 {
            let mut next = PhpArray::new();
            php_push(&mut next, Value::Array(new_sub_menu));
            for (k, v) in sub_arr.iter() {
                match k {
                    Key::Int(_) => php_push(&mut next, v.clone()),
                    Key::String(_) => {
                        next.insert(k.clone(), v.clone());
                    }
                }
            }
            sub_arr = next;
        } else {
            let mut next = PhpArray::new();
            for (idx, (k, v)) in sub_arr.iter().enumerate() {
                if idx == pos_idx {
                    php_push(&mut next, Value::Array(new_sub_menu.clone()));
                }
                match k {
                    Key::Int(_) => php_push(&mut next, v.clone()),
                    Key::String(_) => {
                        next.insert(k.clone(), v.clone());
                    }
                }
            }
            if pos_idx >= php_len(&sub_arr) {
                php_push(&mut next, Value::Array(new_sub_menu));
            }
            sub_arr = next;
        }
    }

    let sorted = ksort_php_array(&sub_arr);
    state.submenu.insert(pkey, Value::Array(sorted));

    let hookname = get_plugin_page_hookname(state, &menu_slug, &parent_slug);
    if !php_is_empty_str(callback) && !php_is_empty_str(&hookname) {
        state.add_action(&hookname);
    }

    state.registered_pages.insert(
        Key::from_bytes(hookname.as_bytes().to_vec()),
        Value::Bool(true),
    );

    if parent_slug == "tools.php" {
        let compat_hook = get_plugin_page_hookname(state, &menu_slug, "edit.php");
        state.registered_pages.insert(
            Key::from_bytes(compat_hook.as_bytes().to_vec()),
            Value::Bool(true),
        );
    }

    state.parent_pages.insert(
        Key::from_bytes(menu_slug.as_bytes().to_vec()),
        Value::String(parent_slug.into_bytes()),
    );

    Value::String(hookname.into_bytes())
}

/// Port of `wp-admin/includes/plugin.php::add_management_page`.
pub(crate) fn add_management_page(
    state: &mut AdminPluginState,
    page_title: &str,
    menu_title: &str,
    capability: &str,
    menu_slug: &str,
    callback: &str,
    position: Option<&Value>,
) -> Value {
    add_submenu_page(
        state,
        "tools.php",
        page_title,
        menu_title,
        capability,
        menu_slug,
        callback,
        position,
    )
}

/// Port of `wp-admin/includes/plugin.php::add_options_page`.
pub(crate) fn add_options_page(
    state: &mut AdminPluginState,
    page_title: &str,
    menu_title: &str,
    capability: &str,
    menu_slug: &str,
    callback: &str,
    position: Option<&Value>,
) -> Value {
    add_submenu_page(
        state,
        "options-general.php",
        page_title,
        menu_title,
        capability,
        menu_slug,
        callback,
        position,
    )
}

/// Port of `wp-admin/includes/plugin.php::add_theme_page`.
pub(crate) fn add_theme_page(
    state: &mut AdminPluginState,
    page_title: &str,
    menu_title: &str,
    capability: &str,
    menu_slug: &str,
    callback: &str,
    position: Option<&Value>,
) -> Value {
    add_submenu_page(
        state,
        "themes.php",
        page_title,
        menu_title,
        capability,
        menu_slug,
        callback,
        position,
    )
}

/// Port of `wp-admin/includes/plugin.php::add_plugins_page`.
pub(crate) fn add_plugins_page(
    state: &mut AdminPluginState,
    page_title: &str,
    menu_title: &str,
    capability: &str,
    menu_slug: &str,
    callback: &str,
    position: Option<&Value>,
) -> Value {
    add_submenu_page(
        state,
        "plugins.php",
        page_title,
        menu_title,
        capability,
        menu_slug,
        callback,
        position,
    )
}

/// Port of `wp-admin/includes/plugin.php::add_users_page`.
pub(crate) fn add_users_page(
    state: &mut AdminPluginState,
    page_title: &str,
    menu_title: &str,
    capability: &str,
    menu_slug: &str,
    callback: &str,
    position: Option<&Value>,
) -> Value {
    let parent = if state.current_user_can("edit_users") {
        "users.php"
    } else {
        "profile.php"
    };
    add_submenu_page(
        state, parent, page_title, menu_title, capability, menu_slug, callback, position,
    )
}

/// Port of `wp-admin/includes/plugin.php::add_dashboard_page`.
pub(crate) fn add_dashboard_page(
    state: &mut AdminPluginState,
    page_title: &str,
    menu_title: &str,
    capability: &str,
    menu_slug: &str,
    callback: &str,
    position: Option<&Value>,
) -> Value {
    add_submenu_page(
        state,
        "index.php",
        page_title,
        menu_title,
        capability,
        menu_slug,
        callback,
        position,
    )
}

/// Port of `wp-admin/includes/plugin.php::add_posts_page`.
pub(crate) fn add_posts_page(
    state: &mut AdminPluginState,
    page_title: &str,
    menu_title: &str,
    capability: &str,
    menu_slug: &str,
    callback: &str,
    position: Option<&Value>,
) -> Value {
    add_submenu_page(
        state, "edit.php", page_title, menu_title, capability, menu_slug, callback, position,
    )
}

/// Port of `wp-admin/includes/plugin.php::add_media_page`.
pub(crate) fn add_media_page(
    state: &mut AdminPluginState,
    page_title: &str,
    menu_title: &str,
    capability: &str,
    menu_slug: &str,
    callback: &str,
    position: Option<&Value>,
) -> Value {
    add_submenu_page(
        state,
        "upload.php",
        page_title,
        menu_title,
        capability,
        menu_slug,
        callback,
        position,
    )
}

/// Port of `wp-admin/includes/plugin.php::add_links_page`.
pub(crate) fn add_links_page(
    state: &mut AdminPluginState,
    page_title: &str,
    menu_title: &str,
    capability: &str,
    menu_slug: &str,
    callback: &str,
    position: Option<&Value>,
) -> Value {
    add_submenu_page(
        state,
        "link-manager.php",
        page_title,
        menu_title,
        capability,
        menu_slug,
        callback,
        position,
    )
}

/// Port of `wp-admin/includes/plugin.php::add_pages_page`.
pub(crate) fn add_pages_page(
    state: &mut AdminPluginState,
    page_title: &str,
    menu_title: &str,
    capability: &str,
    menu_slug: &str,
    callback: &str,
    position: Option<&Value>,
) -> Value {
    add_submenu_page(
        state,
        "edit.php?post_type=page",
        page_title,
        menu_title,
        capability,
        menu_slug,
        callback,
        position,
    )
}

/// Port of `wp-admin/includes/plugin.php::add_comments_page`.
pub(crate) fn add_comments_page(
    state: &mut AdminPluginState,
    page_title: &str,
    menu_title: &str,
    capability: &str,
    menu_slug: &str,
    callback: &str,
    position: Option<&Value>,
) -> Value {
    add_submenu_page(
        state,
        "edit-comments.php",
        page_title,
        menu_title,
        capability,
        menu_slug,
        callback,
        position,
    )
}

/// Port of `wp-admin/includes/plugin.php::remove_menu_page`.
pub(crate) fn remove_menu_page(state: &mut AdminPluginState, menu_slug: &str) -> Value {
    let mut found: Option<(Key, Value)> = None;
    for (k, item) in state.menu.iter() {
        if let Value::Array(arr) = item
            && arr
                .get(&Key::Int(2))
                .is_some_and(|v| matches!(v, Value::String(b) if b == menu_slug.as_bytes()))
        {
            found = Some((k.clone(), item.clone()));
            break;
        }
    }
    if let Some((k, item)) = found {
        state.menu.remove(&k);
        return item;
    }
    Value::Bool(false)
}

/// Port of `wp-admin/includes/plugin.php::remove_submenu_page`.
pub(crate) fn remove_submenu_page(
    state: &mut AdminPluginState,
    menu_slug: &str,
    submenu_slug: &str,
) -> Value {
    let pkey = Key::from_bytes(menu_slug.as_bytes().to_vec());
    let Some(Value::Array(sub)) = state.submenu.get(&pkey).cloned() else {
        return Value::Bool(false);
    };
    let mut found: Option<(Key, Value)> = None;
    for (k, item) in sub.iter() {
        if let Value::Array(arr) = item
            && arr
                .get(&Key::Int(2))
                .is_some_and(|v| matches!(v, Value::String(b) if b == submenu_slug.as_bytes()))
        {
            found = Some((k.clone(), item.clone()));
            break;
        }
    }
    if let Some((k, item)) = found {
        let mut updated = sub;
        updated.remove(&k);
        state.submenu.insert(pkey, Value::Array(updated));
        return item;
    }
    Value::Bool(false)
}

/// Port of `wp-admin/includes/plugin.php::menu_page_url`.
pub(crate) fn menu_page_url<C: UrlContext + HookContext>(
    ctx: &mut C,
    state: &AdminPluginState,
    menu_slug: &str,
    display: bool,
) -> (String, String) {
    let raw_url = if let Some(parent_val) = state.parent_pages.get_bytes(menu_slug.as_bytes())
        && !matches!(parent_val, Value::Null)
    {
        let parent_truthy = parent_val.to_bool();
        let parent_slug = php_string(parent_val);
        let parent_registered = state
            .parent_pages
            .get_bytes(parent_slug.as_bytes())
            .is_some_and(|v| !matches!(v, Value::Null));
        if parent_truthy && !parent_registered {
            let with_arg = add_query_arg(
                ctx,
                &[(
                    b"page".to_vec(),
                    Value::String(menu_slug.as_bytes().to_vec()),
                )],
                parent_slug.as_bytes(),
            )
            .unwrap_or_else(|_| format!("{parent_slug}?page={menu_slug}").into_bytes());
            let path = String::from_utf8_lossy(&with_arg);
            state.admin_url_str(&path)
        } else {
            state.admin_url_str(&format!("admin.php?page={menu_slug}"))
        }
    } else {
        String::new()
    };

    let escaped = esc_url(
        ctx,
        Value::String(raw_url.into_bytes()),
        Value::Null,
        Value::String(b"display".to_vec()),
    )
    .map(|v| php_string(&v))
    .unwrap_or_default();

    let output = if display {
        escaped.clone()
    } else {
        String::new()
    };
    (escaped, output)
}

/// Port of `wp-admin/includes/plugin.php::get_admin_page_parent`.
pub(crate) fn get_admin_page_parent(state: &mut AdminPluginState, parent_page: &str) -> String {
    if !php_is_empty_str(parent_page) && parent_page != "admin.php" {
        if let Some(real) = state.wp_real_parent_file.get_bytes(parent_page.as_bytes())
            && !matches!(real, Value::Null)
        {
            return php_string(real);
        }
        return parent_page.to_owned();
    }

    if state.pagenow == "admin.php"
        && let Some(plugin_page) = state.plugin_page.clone()
    {
        for (_, item) in state.menu.iter() {
            if let Value::Array(parent_menu) = item
                && parent_menu
                    .get(&Key::Int(2))
                    .is_some_and(|v| matches!(v, Value::String(b) if b == plugin_page.as_bytes()))
            {
                state.parent_file = plugin_page;
                if let Some(real) = state
                    .wp_real_parent_file
                    .get_bytes(state.parent_file.as_bytes())
                    && !matches!(real, Value::Null)
                {
                    return php_string(real);
                }
                return state.parent_file.clone();
            }
        }
        if state
            .wp_menu_nopriv
            .get_bytes(plugin_page.as_bytes())
            .is_some_and(|v| !matches!(v, Value::Null))
        {
            state.parent_file = plugin_page;
            if let Some(real) = state
                .wp_real_parent_file
                .get_bytes(state.parent_file.as_bytes())
                && !matches!(real, Value::Null)
            {
                return php_string(real);
            }
            return state.parent_file.clone();
        }
    }

    if let Some(plugin_page) = state.plugin_page.clone()
        && let Some(Value::Array(sub_nopriv)) =
            state.wp_submenu_nopriv.get_bytes(state.pagenow.as_bytes())
        && sub_nopriv
            .get_bytes(plugin_page.as_bytes())
            .is_some_and(|v| !matches!(v, Value::Null))
    {
        state.parent_file = state.pagenow.clone();
        if let Some(real) = state
            .wp_real_parent_file
            .get_bytes(state.parent_file.as_bytes())
            && !matches!(real, Value::Null)
        {
            return php_string(real);
        }
        return state.parent_file.clone();
    }

    let submenu_keys: Vec<String> = state
        .submenu
        .iter()
        .map(|(k, _)| match k {
            Key::Int(i) => i.to_string(),
            Key::String(b) => String::from_utf8_lossy(b).into_owned(),
        })
        .collect();

    for orig_parent in submenu_keys {
        let Some(Value::Array(items)) = state.submenu.get_bytes(orig_parent.as_bytes()).cloned()
        else {
            continue;
        };
        let mut cur_parent = orig_parent;
        for (_, sub_val) in items.iter() {
            if let Some(real) = state.wp_real_parent_file.get_bytes(cur_parent.as_bytes())
                && !matches!(real, Value::Null)
            {
                cur_parent = php_string(real);
            }
            let Value::Array(submenu_array) = sub_val else {
                continue;
            };
            let sub_slug = submenu_array
                .get(&Key::Int(2))
                .map(php_string)
                .unwrap_or_default();
            let matches_sub = (!php_is_empty_str(&state.typenow)
                && format!("{}?post_type={}", state.pagenow, state.typenow) == sub_slug)
                || (php_is_empty_str(&state.typenow)
                    && state.pagenow == sub_slug
                    && (php_is_empty_str(&state.parent_file) || !state.parent_file.contains('?')))
                || state
                    .plugin_page
                    .as_deref()
                    .is_some_and(|pp| pp == sub_slug);
            if matches_sub {
                state.parent_file = cur_parent.clone();
                return cur_parent;
            }
        }
    }

    if php_is_empty_str(&state.parent_file) {
        state.parent_file = String::new();
    }
    String::new()
}

/// Port of `wp-admin/includes/plugin.php::get_admin_page_title`.
pub(crate) fn get_admin_page_title(state: &mut AdminPluginState) -> String {
    if !php_is_empty_str(&state.title) {
        return state.title.clone();
    }

    let plugin_page_str = state.plugin_page.clone().unwrap_or_default();
    let pagenow = state.pagenow.clone();
    let hook = get_plugin_page_hook(state, &plugin_page_str, &pagenow);

    let parent = get_admin_page_parent(state, "");
    let parent1 = parent.clone();

    if php_is_empty_str(&parent) {
        for (_, item) in state.menu.iter() {
            let Value::Array(menu_array) = item else {
                continue;
            };
            if let Some(m3) = menu_array.get(&Key::Int(3))
                && !matches!(m3, Value::Null)
            {
                let m2 = menu_array
                    .get(&Key::Int(2))
                    .map(php_string)
                    .unwrap_or_default();
                let m5 = menu_array
                    .get(&Key::Int(5))
                    .map(php_string)
                    .unwrap_or_default();
                if m2 == state.pagenow
                    || (state.plugin_page.as_deref().is_some_and(|pp| pp == m2)
                        && hook.as_deref().is_some_and(|h| h == m5))
                {
                    state.title = php_string(m3);
                    return state.title.clone();
                }
            } else {
                let m0 = menu_array
                    .get(&Key::Int(0))
                    .map(php_string)
                    .unwrap_or_default();
                state.title = m0;
                return state.title.clone();
            }
        }
    } else {
        for (parent_k, items_val) in state.submenu.iter() {
            let parent_str = match parent_k {
                Key::Int(i) => i.to_string(),
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
            };
            let Value::Array(items) = items_val else {
                continue;
            };
            for (_, sub_val) in items.iter() {
                let Value::Array(submenu_array) = sub_val else {
                    continue;
                };
                let s2 = submenu_array
                    .get(&Key::Int(2))
                    .map(php_string)
                    .unwrap_or_default();
                if let Some(pp) = state.plugin_page.as_deref()
                    && pp == s2
                    && (state.pagenow == parent_str
                        || pp == parent_str
                        || hook.as_deref().is_some_and(|h| pp == h)
                        || (state.pagenow == "admin.php" && parent1 != s2)
                        || (!php_is_empty_str(&state.typenow)
                            && format!("{}?post_type={}", state.pagenow, state.typenow)
                                == parent_str))
                {
                    let s3 = submenu_array
                        .get(&Key::Int(3))
                        .map(php_string)
                        .unwrap_or_default();
                    state.title = s3;
                    return state.title.clone();
                }

                if s2 != state.pagenow || state.get_page.is_some() {
                    continue;
                }

                if let Some(s3) = submenu_array.get(&Key::Int(3))
                    && !matches!(s3, Value::Null)
                {
                    state.title = php_string(s3);
                    return state.title.clone();
                } else {
                    let s0 = submenu_array
                        .get(&Key::Int(0))
                        .map(php_string)
                        .unwrap_or_default();
                    state.title = s0;
                    return state.title.clone();
                }
            }
        }
        if php_is_empty_str(&state.title) {
            for (_, item) in state.menu.iter() {
                let Value::Array(menu_array) = item else {
                    continue;
                };
                let m2 = menu_array
                    .get(&Key::Int(2))
                    .map(php_string)
                    .unwrap_or_default();
                if state.plugin_page.as_deref().is_some_and(|pp| pp == m2)
                    && state.pagenow == "admin.php"
                    && parent1 == m2
                {
                    let m3 = menu_array
                        .get(&Key::Int(3))
                        .map(php_string)
                        .unwrap_or_default();
                    state.title = m3;
                    return state.title.clone();
                }
            }
        }
    }

    state.title.clone()
}

/// Port of `wp-admin/includes/plugin.php::get_plugin_page_hook`.
pub(crate) fn get_plugin_page_hook(
    state: &mut AdminPluginState,
    plugin_page: &str,
    parent_page: &str,
) -> Option<String> {
    let hook = get_plugin_page_hookname(state, plugin_page, parent_page);
    if state.has_action(&hook) {
        Some(hook)
    } else {
        None
    }
}

/// Port of `wp-admin/includes/plugin.php::get_plugin_page_hookname`.
pub(crate) fn get_plugin_page_hookname(
    state: &mut AdminPluginState,
    plugin_page: &str,
    parent_page: &str,
) -> String {
    let parent = get_admin_page_parent(state, parent_page);

    let mut page_type = "admin".to_owned();
    let plugin_in_hooks = state
        .admin_page_hooks
        .get_bytes(plugin_page.as_bytes())
        .is_some_and(|v| !matches!(v, Value::Null));
    let parent_hook = state
        .admin_page_hooks
        .get_bytes(parent.as_bytes())
        .filter(|v| !matches!(v, Value::Null))
        .map(php_string);

    if php_is_empty_str(parent_page) || parent_page == "admin.php" || plugin_in_hooks {
        if plugin_in_hooks {
            page_type = "toplevel".to_owned();
        } else if let Some(ph) = parent_hook {
            page_type = ph;
        }
    } else if let Some(ph) = parent_hook {
        page_type = ph;
    }

    let plugin_name = plugin_page.replace(".php", "");
    format!("{page_type}_page_{plugin_name}")
}

/// Port of `wp-admin/includes/plugin.php::user_can_access_admin_page`.
pub(crate) fn user_can_access_admin_page(state: &mut AdminPluginState) -> bool {
    let parent = get_admin_page_parent(state, "");

    if state.plugin_page.is_none()
        && let Some(Value::Array(sub)) = state.wp_submenu_nopriv.get_bytes(parent.as_bytes())
        && sub
            .get_bytes(state.pagenow.as_bytes())
            .is_some_and(|v| !matches!(v, Value::Null))
    {
        return false;
    }

    if let Some(plugin_page) = state.plugin_page.clone() {
        if let Some(Value::Array(sub)) = state.wp_submenu_nopriv.get_bytes(parent.as_bytes())
            && sub
                .get_bytes(plugin_page.as_bytes())
                .is_some_and(|v| !matches!(v, Value::Null))
        {
            return false;
        }

        let hookname = get_plugin_page_hookname(state, &plugin_page, &parent);
        if !state
            .registered_pages
            .get_bytes(hookname.as_bytes())
            .is_some_and(|v| !matches!(v, Value::Null))
        {
            return false;
        }
    }

    if php_is_empty_str(&parent) {
        if state
            .wp_menu_nopriv
            .get_bytes(state.pagenow.as_bytes())
            .is_some_and(|v| !matches!(v, Value::Null))
        {
            return false;
        }
        if let Some(Value::Array(sub)) = state.wp_submenu_nopriv.get_bytes(state.pagenow.as_bytes())
        {
            if sub
                .get_bytes(state.pagenow.as_bytes())
                .is_some_and(|v| !matches!(v, Value::Null))
            {
                return false;
            }
            if let Some(pp) = state.plugin_page.as_deref()
                && sub
                    .get_bytes(pp.as_bytes())
                    .is_some_and(|v| !matches!(v, Value::Null))
            {
                return false;
            }
        }
        if let Some(pp) = state.plugin_page.as_deref()
            && state
                .wp_menu_nopriv
                .get_bytes(pp.as_bytes())
                .is_some_and(|v| !matches!(v, Value::Null))
        {
            return false;
        }

        for (_, sub_val) in state.wp_submenu_nopriv.iter() {
            let Value::Array(sub) = sub_val else {
                continue;
            };
            if sub
                .get_bytes(state.pagenow.as_bytes())
                .is_some_and(|v| !matches!(v, Value::Null))
            {
                return false;
            }
            if let Some(pp) = state.plugin_page.as_deref()
                && sub
                    .get_bytes(pp.as_bytes())
                    .is_some_and(|v| !matches!(v, Value::Null))
            {
                return false;
            }
        }

        return true;
    }

    if let Some(pp) = state.plugin_page.as_deref()
        && pp == parent
        && state
            .wp_menu_nopriv
            .get_bytes(pp.as_bytes())
            .is_some_and(|v| !matches!(v, Value::Null))
    {
        return false;
    }

    if let Some(Value::Array(items)) = state.submenu.get_bytes(parent.as_bytes()) {
        for (_, sub_val) in items.iter() {
            let Value::Array(submenu_array) = sub_val else {
                continue;
            };
            let s2 = submenu_array
                .get(&Key::Int(2))
                .map(php_string)
                .unwrap_or_default();
            let s1 = submenu_array
                .get(&Key::Int(1))
                .map(php_string)
                .unwrap_or_default();
            if let Some(pp) = state.plugin_page.as_deref()
                && s2 == pp
            {
                return state.current_user_can(&s1);
            } else if s2 == state.pagenow {
                return state.current_user_can(&s1);
            }
        }
    }

    for (_, item) in state.menu.iter() {
        let Value::Array(menu_array) = item else {
            continue;
        };
        let m2 = menu_array
            .get(&Key::Int(2))
            .map(php_string)
            .unwrap_or_default();
        if m2 == parent {
            let m1 = menu_array
                .get(&Key::Int(1))
                .map(php_string)
                .unwrap_or_default();
            return state.current_user_can(&m1);
        }
    }

    true
}

/// Port of `wp-admin/includes/plugin.php::option_update_filter`.
pub(crate) fn option_update_filter(state: &mut AdminPluginState, options: PhpArray) -> PhpArray {
    if let Some(new_opts) = state.new_allowed_options.clone() {
        add_allowed_options(state, &new_opts, Some(options))
    } else {
        options
    }
}

/// Port of `wp-admin/includes/plugin.php::add_allowed_options`.
pub(crate) fn add_allowed_options(
    state: &mut AdminPluginState,
    new_options: &PhpArray,
    options: Option<PhpArray>,
) -> PhpArray {
    let use_global = options.is_none();
    let mut target = options.unwrap_or_else(|| state.allowed_options.clone());

    for (page, keys_val) in new_options.iter() {
        let Value::Array(keys) = keys_val else {
            continue;
        };
        for (_, key_val) in keys.iter() {
            match target.get(page).cloned() {
                Some(Value::Array(mut page_arr)) => {
                    let exists = page_arr.iter().any(|(_, v)| v == key_val);
                    if !exists {
                        php_push(&mut page_arr, key_val.clone());
                        target.insert(page.clone(), Value::Array(page_arr));
                    }
                }
                _ => {
                    let mut page_arr = PhpArray::new();
                    php_push(&mut page_arr, key_val.clone());
                    target.insert(page.clone(), Value::Array(page_arr));
                }
            }
        }
    }

    if use_global {
        state.allowed_options = target.clone();
    }
    target
}

/// Port of `wp-admin/includes/plugin.php::remove_allowed_options`.
pub(crate) fn remove_allowed_options(
    state: &mut AdminPluginState,
    del_options: &PhpArray,
    options: Option<PhpArray>,
) -> PhpArray {
    let use_global = options.is_none();
    let mut target = options.unwrap_or_else(|| state.allowed_options.clone());

    for (page, keys_val) in del_options.iter() {
        let Value::Array(keys) = keys_val else {
            continue;
        };
        for (_, key_val) in keys.iter() {
            if let Some(Value::Array(mut page_arr)) = target.get(page).cloned() {
                let pos = page_arr
                    .iter()
                    .find(|(_, v)| *v == key_val)
                    .map(|(k, _)| k.clone());
                if let Some(k) = pos {
                    page_arr.remove(&k);
                    target.insert(page.clone(), Value::Array(page_arr));
                }
            }
        }
    }

    if use_global {
        state.allowed_options = target.clone();
    }
    target
}

/// Port of `wp-admin/includes/plugin.php::_sort_uname_callback`.
pub(crate) fn sort_uname_callback(a: &PhpArray, b: &PhpArray) -> i64 {
    let na = a.get_bytes(b"Name").map(php_string).unwrap_or_default();
    let nb = b.get_bytes(b"Name").map(php_string).unwrap_or_default();
    match crate::admin::utility_ajax::strnatcasecmp(na.as_bytes(), nb.as_bytes()) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

/// Port of `wp-admin/includes/plugin.php::_get_dropins`.
pub(crate) fn get_dropins_list(is_multisite: bool) -> PhpArray {
    let mut dropins = PhpArray::new();
    let push_entry = |map: &mut PhpArray, file: &str, desc: &str, cond: Value| {
        let mut entry = PhpArray::new();
        php_push(&mut entry, Value::String(desc.as_bytes().to_vec()));
        php_push(&mut entry, cond);
        map.insert(
            Key::from_bytes(file.as_bytes().to_vec()),
            Value::Array(entry),
        );
    };

    push_entry(
        &mut dropins,
        "advanced-cache.php",
        "Advanced caching plugin.",
        Value::String(b"WP_CACHE".to_vec()),
    );
    push_entry(
        &mut dropins,
        "db.php",
        "Custom database class.",
        Value::Bool(true),
    );
    push_entry(
        &mut dropins,
        "db-error.php",
        "Custom database error message.",
        Value::Bool(true),
    );
    push_entry(
        &mut dropins,
        "install.php",
        "Custom installation script.",
        Value::Bool(true),
    );
    push_entry(
        &mut dropins,
        "maintenance.php",
        "Custom maintenance message.",
        Value::Bool(true),
    );
    push_entry(
        &mut dropins,
        "object-cache.php",
        "External object cache.",
        Value::Bool(true),
    );
    push_entry(
        &mut dropins,
        "php-error.php",
        "Custom PHP error message.",
        Value::Bool(true),
    );
    push_entry(
        &mut dropins,
        "fatal-error-handler.php",
        "Custom PHP fatal error handler.",
        Value::Bool(true),
    );

    if is_multisite {
        push_entry(
            &mut dropins,
            "sunrise.php",
            "Executed before Multisite is loaded.",
            Value::String(b"SUNRISE".to_vec()),
        );
        push_entry(
            &mut dropins,
            "blog-deleted.php",
            "Custom site deleted message.",
            Value::Bool(true),
        );
        push_entry(
            &mut dropins,
            "blog-inactive.php",
            "Custom site inactive message.",
            Value::Bool(true),
        );
        push_entry(
            &mut dropins,
            "blog-suspended.php",
            "Custom site suspended message.",
            Value::Bool(true),
        );
    }

    dropins
}

/// Port of `wp-admin/includes/plugin.php::is_plugin_active_for_network`.
pub(crate) fn is_plugin_active_for_network(state: &AdminPluginState, plugin: &str) -> bool {
    if !state.is_multisite {
        return false;
    }
    state.active_sitewide_plugins.contains(plugin)
}

/// Port of `wp-admin/includes/plugin.php::is_plugin_active`.
pub(crate) fn is_plugin_active(state: &AdminPluginState, plugin: &str) -> bool {
    state.active_plugins.iter().any(|p| p == plugin) || is_plugin_active_for_network(state, plugin)
}

/// Port of `wp-admin/includes/plugin.php::is_plugin_inactive`.
pub(crate) fn is_plugin_inactive(state: &AdminPluginState, plugin: &str) -> bool {
    !is_plugin_active(state, plugin)
}

/// Port of `wp-admin/includes/plugin.php::is_plugin_paused`.
pub(crate) fn is_plugin_paused(state: &AdminPluginState, plugin: &str) -> bool {
    let Some(paused) = state.paused_plugins.as_ref() else {
        return false;
    };
    if !is_plugin_active(state, plugin) {
        return false;
    }
    let dir = plugin.split('/').next().unwrap_or("");
    paused.get_bytes(dir.as_bytes()).is_some()
}

/// Port of `wp-admin/includes/plugin.php::wp_get_plugin_error`.
pub(crate) fn wp_get_plugin_error(state: &AdminPluginState, plugin: &str) -> Value {
    let Some(paused) = state.paused_plugins.as_ref() else {
        return Value::Bool(false);
    };
    let dir = plugin.split('/').next().unwrap_or("");
    paused
        .get_bytes(dir.as_bytes())
        .cloned()
        .unwrap_or(Value::Bool(false))
}

fn allowed_tags_in_links() -> PhpArray {
    let mut title_attr = PhpArray::new();
    title_attr.insert(Key::from_bytes(b"title".to_vec()), Value::Bool(true));

    let mut allowed = PhpArray::new();
    allowed.insert(
        Key::from_bytes(b"abbr".to_vec()),
        Value::Array(title_attr.clone()),
    );
    allowed.insert(
        Key::from_bytes(b"acronym".to_vec()),
        Value::Array(title_attr),
    );
    allowed.insert(Key::from_bytes(b"code".to_vec()), Value::Bool(true));
    allowed.insert(Key::from_bytes(b"em".to_vec()), Value::Bool(true));
    allowed.insert(Key::from_bytes(b"strong".to_vec()), Value::Bool(true));
    allowed
}

/// Port of `wp-admin/includes/plugin.php::_get_plugin_data_markup_translate`.
pub(crate) fn get_plugin_data_markup_translate<C: KsesContext + UrlContext + TexturizeContext>(
    ctx: &mut C,
    _state: &AdminPluginState,
    _plugin_file: &str,
    mut plugin_data: PhpArray,
    markup: bool,
    _translate: bool,
) -> PhpArray {
    let in_links = allowed_tags_in_links();
    let mut all_tags = in_links.clone();
    let mut a_attrs = PhpArray::new();
    a_attrs.insert(Key::from_bytes(b"href".to_vec()), Value::Bool(true));
    a_attrs.insert(Key::from_bytes(b"title".to_vec()), Value::Bool(true));
    all_tags.insert(Key::from_bytes(b"a".to_vec()), Value::Array(a_attrs));

    let in_links_val = Value::Array(in_links);
    let all_tags_val = Value::Array(all_tags);

    let sanitize_field = |ctx: &mut C, data: &PhpArray, key: &[u8], allowed: &Value| -> Vec<u8> {
        let raw = data
            .get_bytes(key)
            .map(|v| v.to_string_bytes())
            .unwrap_or_default();
        kses(ctx, &raw, allowed, None).unwrap_or(raw)
    };

    let name = sanitize_field(ctx, &plugin_data, b"Name", &in_links_val);
    let mut author = sanitize_field(ctx, &plugin_data, b"Author", &all_tags_val);
    let mut description = sanitize_field(ctx, &plugin_data, b"Description", &all_tags_val);
    let version = sanitize_field(ctx, &plugin_data, b"Version", &all_tags_val);

    let raw_plugin_uri = plugin_data
        .get_bytes(b"PluginURI")
        .cloned()
        .unwrap_or_else(|| Value::String(Vec::new()));
    let plugin_uri = esc_url(
        ctx,
        raw_plugin_uri,
        Value::Null,
        Value::String(b"display".to_vec()),
    )
    .map(|v| v.to_string_bytes())
    .unwrap_or_default();

    let raw_author_uri = plugin_data
        .get_bytes(b"AuthorURI")
        .cloned()
        .unwrap_or_else(|| Value::String(Vec::new()));
    let author_uri = esc_url(
        ctx,
        raw_author_uri,
        Value::Null,
        Value::String(b"display".to_vec()),
    )
    .map(|v| v.to_string_bytes())
    .unwrap_or_default();

    let mut title = name.clone();
    let author_name = author.clone();

    if markup {
        if !plugin_uri.is_empty() && !name.is_empty() && plugin_uri != b"0" && name != b"0" {
            let mut linked = Vec::new();
            linked.extend_from_slice(b"<a href=\"");
            linked.extend_from_slice(&plugin_uri);
            linked.extend_from_slice(b"\">");
            linked.extend_from_slice(&name);
            linked.extend_from_slice(b"</a>");
            title = linked;
        }

        if !author_uri.is_empty() && !author.is_empty() && author_uri != b"0" && author != b"0" {
            let mut linked = Vec::new();
            linked.extend_from_slice(b"<a href=\"");
            linked.extend_from_slice(&author_uri);
            linked.extend_from_slice(b"\">");
            linked.extend_from_slice(&author);
            linked.extend_from_slice(b"</a>");
            author = linked;
        }

        description = wptexturize(ctx, &description).unwrap_or(description);

        if !author.is_empty() && author != b"0" {
            description.extend_from_slice(b" <cite>By ");
            description.extend_from_slice(&author);
            description.extend_from_slice(b".</cite>");
        }
    }

    plugin_data.insert(Key::from_bytes(b"Name".to_vec()), Value::String(name));
    plugin_data.insert(
        Key::from_bytes(b"PluginURI".to_vec()),
        Value::String(plugin_uri),
    );
    plugin_data.insert(Key::from_bytes(b"Version".to_vec()), Value::String(version));
    plugin_data.insert(
        Key::from_bytes(b"Description".to_vec()),
        Value::String(description),
    );
    plugin_data.insert(Key::from_bytes(b"Author".to_vec()), Value::String(author));
    plugin_data.insert(
        Key::from_bytes(b"AuthorURI".to_vec()),
        Value::String(author_uri),
    );
    plugin_data.insert(Key::from_bytes(b"Title".to_vec()), Value::String(title));
    plugin_data.insert(
        Key::from_bytes(b"AuthorName".to_vec()),
        Value::String(author_name),
    );

    plugin_data
}

fn php_dirname(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return if path.starts_with('/') {
            "/".to_owned()
        } else {
            ".".to_owned()
        };
    }
    match trimmed.rfind('/') {
        Some(0) => "/".to_owned(),
        Some(i) => trimmed[..i].to_owned(),
        None => ".".to_owned(),
    }
}

/// Port of `wp-admin/includes/plugin.php::get_plugin_data`.
pub(crate) fn get_plugin_data<C: KsesContext + UrlContext + TexturizeContext + HookContext>(
    ctx: &mut C,
    state: &AdminPluginState,
    plugin_file: &str,
    markup: bool,
    translate: bool,
) -> PhpArray {
    let mut default_headers = PhpArray::new();
    for (k, v) in [
        (&b"Name"[..], &b"Plugin Name"[..]),
        (b"PluginURI", b"Plugin URI"),
        (b"Version", b"Version"),
        (b"Description", b"Description"),
        (b"Author", b"Author"),
        (b"AuthorURI", b"Author URI"),
        (b"TextDomain", b"Text Domain"),
        (b"DomainPath", b"Domain Path"),
        (b"Network", b"Network"),
        (b"RequiresWP", b"Requires at least"),
        (b"RequiresPHP", b"Requires PHP"),
        (b"UpdateURI", b"Update URI"),
        (b"RequiresPlugins", b"Requires Plugins"),
        (b"_sitewide", b"Site Wide Only"),
    ] {
        default_headers.insert(Key::from_bytes(k.to_vec()), Value::String(v.to_vec()));
    }

    let mut plugin_data = get_file_data(ctx, plugin_file.as_bytes(), &default_headers, b"plugin");

    let mut network_str = plugin_data
        .get_bytes(b"Network")
        .map(php_string)
        .unwrap_or_default();
    let sitewide_str = plugin_data
        .get_bytes(b"_sitewide")
        .map(php_string)
        .unwrap_or_default();
    if php_is_empty_str(&network_str) && !php_is_empty_str(&sitewide_str) {
        network_str = sitewide_str;
    }
    let is_network = network_str.eq_ignore_ascii_case("true");
    plugin_data.insert(
        Key::from_bytes(b"Network".to_vec()),
        Value::Bool(is_network),
    );
    plugin_data.remove(&Key::from_bytes(b"_sitewide".to_vec()));

    let text_domain = plugin_data
        .get_bytes(b"TextDomain")
        .map(php_string)
        .unwrap_or_default();
    if php_is_empty_str(&text_domain) {
        let base = state.plugin_basename_str(plugin_file);
        let slug = php_dirname(&base);
        if slug != "." && !slug.contains('/') {
            plugin_data.insert(
                Key::from_bytes(b"TextDomain".to_vec()),
                Value::String(slug.into_bytes()),
            );
        }
    }

    if markup || translate {
        get_plugin_data_markup_translate(ctx, state, plugin_file, plugin_data, markup, translate)
    } else {
        let name = plugin_data
            .get_bytes(b"Name")
            .cloned()
            .unwrap_or_else(|| Value::String(Vec::new()));
        let author = plugin_data
            .get_bytes(b"Author")
            .cloned()
            .unwrap_or_else(|| Value::String(Vec::new()));
        plugin_data.insert(Key::from_bytes(b"Title".to_vec()), name);
        plugin_data.insert(Key::from_bytes(b"AuthorName".to_vec()), author);
        plugin_data
    }
}

/// Port of `wp-admin/includes/plugin.php::is_network_only_plugin`.
pub(crate) fn is_network_only_plugin<
    C: KsesContext + UrlContext + TexturizeContext + HookContext,
>(
    ctx: &mut C,
    state: &AdminPluginState,
    plugin: &str,
) -> bool {
    let plugin = state.plugin_basename_str(plugin.trim());
    let dir = String::from_utf8_lossy(&state.plugin_dir);
    let full = format!("{dir}/{plugin}");
    let data = get_plugin_data(ctx, state, &full, true, true);
    data.get_bytes(b"Network").is_some_and(Value::to_bool)
}
