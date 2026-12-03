//! `wp-admin/includes/theme.php` local functions and hooks.
//!
//! Ported from pinned WordPress 7.1.4 (offline/local helpers, feature lists,
//! paused-theme notices, theme update availability markup, and `themes_api`
//! filter pipeline; remote wordpress.org HTTP calls are not performed).

use crate::update::WP_VERSION;
use crate::upgrade_helpers::{__get_option, UpgradeDbContext};
use wprs_hooks::apply_filters;
use wprs_model::ModelError;
use wprs_options::site_transients;
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn str_val(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn php_dirname_once(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/".to_owned();
    }
    match trimmed.rfind('/') {
        None => ".".to_owned(),
        Some(0) => "/".to_owned(),
        Some(pos) => trimmed[..pos].to_owned(),
    }
}

fn php_dirname(path: &str, levels: usize) -> String {
    let mut cur = path.to_owned();
    for _ in 0..levels {
        cur = php_dirname_once(&cur);
    }
    cur
}

/// `wp-admin/includes/theme.php::_get_template_edit_filename()`.
pub fn get_template_edit_filename(fullpath: &str, containing_folder: &str) -> String {
    let prefix = php_dirname(containing_folder, 2);
    if prefix.is_empty() {
        fullpath.to_owned()
    } else {
        fullpath.replace(&prefix, "")
    }
}

fn hardcoded_theme_features() -> PhpArray {
    let mut subject = PhpArray::new();
    for (slug, label) in [
        ("blog", "Blog"),
        ("e-commerce", "E-Commerce"),
        ("education", "Education"),
        ("entertainment", "Entertainment"),
        ("food-and-drink", "Food & Drink"),
        ("holiday", "Holiday"),
        ("news", "News"),
        ("photography", "Photography"),
        ("portfolio", "Portfolio"),
    ] {
        subject.insert(key(slug), str_val(label));
    }

    let mut features = PhpArray::new();
    for (slug, label) in [
        ("accessibility-ready", "Accessibility Ready"),
        ("block-patterns", "Block Editor Patterns"),
        ("block-styles", "Block Editor Styles"),
        ("custom-background", "Custom Background"),
        ("custom-colors", "Custom Colors"),
        ("custom-header", "Custom Header"),
        ("custom-logo", "Custom Logo"),
        ("editor-style", "Editor Style"),
        ("featured-image-header", "Featured Image Header"),
        ("featured-images", "Featured Images"),
        ("footer-widgets", "Footer Widgets"),
        ("full-site-editing", "Site Editor"),
        ("full-width-template", "Full Width Template"),
        ("post-formats", "Post Formats"),
        ("sticky-post", "Sticky Post"),
        ("style-variations", "Style Variations"),
        ("template-editing", "Template Editing"),
        ("theme-options", "Theme Options"),
    ] {
        features.insert(key(slug), str_val(label));
    }

    let mut layout = PhpArray::new();
    for (slug, label) in [
        ("grid-layout", "Grid Layout"),
        ("one-column", "One Column"),
        ("two-columns", "Two Columns"),
        ("three-columns", "Three Columns"),
        ("four-columns", "Four Columns"),
        ("left-sidebar", "Left Sidebar"),
        ("right-sidebar", "Right Sidebar"),
        ("wide-blocks", "Wide Blocks"),
    ] {
        layout.insert(key(slug), str_val(label));
    }

    let mut out = PhpArray::new();
    out.insert(key("Subject"), Value::Array(subject));
    out.insert(key("Features"), Value::Array(features));
    out.insert(key("Layout"), Value::Array(layout));
    out
}

/// `wp-admin/includes/theme.php::themes_api()` (filter pipeline; remote HTTP refuses).
pub fn themes_api<C: UpgradeDbContext>(
    ctx: &mut C,
    action: &str,
    args: Value,
) -> Result<Value, ModelError> {
    let mut props = match args {
        Value::Object { properties, .. } => properties,
        Value::Array(a) => a,
        _ => PhpArray::new(),
    };
    if action == "query_themes" && props.get(&key("per_page")).is_none() {
        props.insert(key("per_page"), Value::Int(24));
    }
    if props.get(&key("locale")).is_none() {
        let wplang = wprs_options::get(ctx, "WPLANG", None)?;
        let locale = String::from_utf8_lossy(&wplang.to_string_bytes()).into_owned();
        let locale = if locale.is_empty() {
            "en_US".to_owned()
        } else {
            locale
        };
        props.insert(key("locale"), str_val(&locale));
    }
    if props.get(&key("wp_version")).is_none() {
        let short_ver = &WP_VERSION[..WP_VERSION.len().min(3)];
        props.insert(key("wp_version"), str_val(short_ver));
    }

    let args_obj = Value::Object {
        class: "stdClass".into(),
        properties: props,
    };
    let filtered_args = apply_filters(ctx, "themes_api_args", args_obj, &[str_val(action)]);
    let res = apply_filters(
        ctx,
        "themes_api",
        Value::Bool(false),
        &[str_val(action), filtered_args.clone()],
    );
    if !res.to_bool() {
        return Err(ModelError::Unsupported(
            "remote themes_api request to api.wordpress.org is disabled offline",
        ));
    }
    Ok(apply_filters(
        ctx,
        "themes_api_result",
        res,
        &[str_val(action), filtered_args],
    ))
}

/// `wp-admin/includes/theme.php::get_theme_feature_list()`.
pub fn get_theme_feature_list<C: UpgradeDbContext>(
    ctx: &mut C,
    api: bool,
) -> Result<PhpArray, ModelError> {
    let features = hardcoded_theme_features();
    if !api || !ctx.upgrade_current_user_can("install_themes") {
        return Ok(features);
    }

    let mut feature_list = site_transients::get(ctx, "wporg_theme_feature_list")?;
    if !feature_list.to_bool() {
        site_transients::set(
            ctx,
            "wporg_theme_feature_list",
            Value::Array(PhpArray::new()),
            &Value::Int(3 * 3600),
        )?;
        feature_list = themes_api(ctx, "feature_list", Value::Array(PhpArray::new()))?;
    }
    if !feature_list.to_bool() {
        return Ok(features);
    }

    site_transients::set(
        ctx,
        "wporg_theme_feature_list",
        feature_list.clone(),
        &Value::Int(3 * 3600),
    )?;

    let list_arr = match feature_list {
        Value::Array(a) => a,
        Value::Object { properties, .. } => properties,
        _ => return Ok(features),
    };

    let mut wporg_features = PhpArray::new();
    for (cat_key, items_val) in list_arr.iter() {
        let mut cat_map = PhpArray::new();
        let fallback_cat = match features.get(cat_key) {
            Some(Value::Array(a)) => Some(a),
            _ => None,
        };
        if let Value::Array(items) = items_val {
            for (_, item) in items.iter() {
                let slug = String::from_utf8_lossy(&item.to_string_bytes()).into_owned();
                let sk = key(&slug);
                let label = fallback_cat
                    .and_then(|fc| fc.get(&sk))
                    .cloned()
                    .unwrap_or_else(|| str_val(&slug));
                cat_map.insert(sk, label);
            }
        }
        wporg_features.insert(cat_key.clone(), Value::Array(cat_map));
    }
    Ok(wporg_features)
}

/// `wp-admin/includes/theme.php::is_theme_paused()`.
pub fn is_theme_paused<C: UpgradeDbContext>(
    ctx: &mut C,
    theme: &str,
    paused_themes: Option<&PhpArray>,
) -> Result<bool, ModelError> {
    let Some(paused) = paused_themes else {
        return Ok(false);
    };
    let raw_stylesheet = wprs_options::get(ctx, "stylesheet", Some(str_val("")))?;
    let stylesheet = String::from_utf8_lossy(
        &apply_filters(ctx, "stylesheet", raw_stylesheet, &[]).to_string_bytes(),
    )
    .into_owned();
    let raw_template = wprs_options::get(ctx, "template", Some(str_val("")))?;
    let template = String::from_utf8_lossy(
        &apply_filters(ctx, "template", raw_template, &[]).to_string_bytes(),
    )
    .into_owned();
    if stylesheet != theme && template != theme {
        return Ok(false);
    }
    Ok(paused.get(&key(theme)).is_some())
}

/// `wp-admin/includes/theme.php::wp_get_theme_error()`.
pub fn wp_get_theme_error(theme: &str, paused_themes: Option<&PhpArray>) -> Value {
    let Some(paused) = paused_themes else {
        return Value::Bool(false);
    };
    paused
        .get(&key(theme))
        .cloned()
        .unwrap_or(Value::Bool(false))
}

/// `wp-admin/includes/theme.php::paused_themes_notice()`.
pub fn paused_themes_notice<C: UpgradeDbContext>(
    ctx: &mut C,
    pagenow: &str,
    paused_themes: Option<&PhpArray>,
) -> Result<String, ModelError> {
    if pagenow == "themes.php" {
        return Ok(String::new());
    }
    if !ctx.upgrade_current_user_can("resume_themes") {
        return Ok(String::new());
    }
    let Some(paused) = paused_themes else {
        return Ok(String::new());
    };
    if paused.is_empty() {
        return Ok(String::new());
    }
    let siteurl = __get_option(ctx, "siteurl")?;
    let base = String::from_utf8_lossy(&siteurl.to_string_bytes()).into_owned();
    let themes_url = format!("{}/wp-admin/themes.php", base.trim_end_matches('/'));
    Ok(format!(
        "<div class=\"notice notice-error\"><p><strong>One or more themes failed to load properly.</strong><br>You can find more details and make changes on the Themes screen.</p><p><a href=\"{themes_url}\">Go to the Themes screen</a></p></div>"
    ))
}

fn esc_attr_simple(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// `wp-admin/includes/theme.php::get_theme_update_available()`.
pub fn get_theme_update_available<C: UpgradeDbContext>(
    ctx: &mut C,
    stylesheet: &str,
    theme_name: &str,
) -> Result<Value, ModelError> {
    if !ctx.upgrade_current_user_can("update_themes") {
        return Ok(Value::Bool(false));
    }
    let current = site_transients::get(ctx, "update_themes")?;
    let props = match &current {
        Value::Object { properties, .. } => Some(properties),
        Value::Array(a) => match a.get(&key("__php_properties")) {
            Some(Value::Array(p)) => Some(p),
            _ => Some(a),
        },
        _ => None,
    };
    let Some(Value::Array(resp)) = props.and_then(|p| p.get(&key("response"))) else {
        return Ok(str_val(""));
    };
    let Some(Value::Array(update)) = resp.get(&key(stylesheet)) else {
        return Ok(str_val(""));
    };

    let url = update
        .get(&key("url"))
        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
        .unwrap_or_default();
    let new_version = update
        .get(&key("new_version"))
        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
        .unwrap_or_default();
    let package = update
        .get(&key("package"))
        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
        .unwrap_or_default();

    let sep = if url.contains('?') { "&" } else { "?" };
    let raw_details_url = format!("{url}{sep}TB_iframe=true&width=1024&height=800");
    let escaped_val = wprs_formatting::url::esc_url(
        ctx,
        str_val(&raw_details_url),
        Value::Null,
        str_val("display"),
    )
    .unwrap_or_else(|_| str_val(&raw_details_url));
    let details_url = String::from_utf8_lossy(&escaped_val.to_string_bytes()).into_owned();
    let aria = esc_attr_simple(&format!("View {theme_name} version {new_version} details"));
    let link_attrs = format!("class=\"thickbox open-plugin-details-modal\" aria-label=\"{aria}\"");

    if package.is_empty() {
        let html = format!(
            "<p><strong>There is a new version of {theme_name} available. <a href=\"{details_url}\" {link_attrs}>View version {new_version} details</a>. <em>Automatic update is unavailable for this theme.</em></strong></p>"
        );
        return Ok(str_val(&html));
    }
    Err(ModelError::Unsupported(
        "get_theme_update_available nonce update URL",
    ))
}

/// `wp-admin/includes/theme.php::theme_update_available()`.
pub fn theme_update_available<C: UpgradeDbContext>(
    ctx: &mut C,
    stylesheet: &str,
    theme_name: &str,
) -> Result<String, ModelError> {
    let v = get_theme_update_available(ctx, stylesheet, theme_name)?;
    Ok(match v {
        Value::Bool(false) => String::new(),
        other => String::from_utf8_lossy(&other.to_string_bytes()).into_owned(),
    })
}
