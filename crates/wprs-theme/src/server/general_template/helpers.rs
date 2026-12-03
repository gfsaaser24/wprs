//! wp-includes/general-template.php: small helpers (selected/checked family,
//! calendar_week_mod, allowed_tags, the referrer meta tag, the calendar cache
//! and the template part loaders).
use crate::Ctx;
use wprs_php::Value;

type Result<T> = std::result::Result<T, String>;

/// `(string) $value` for the scalars these helpers receive.
fn php_string(value: &Value) -> Result<Vec<u8>> {
    match value {
        Value::Null | Value::Bool(false) => Ok(Vec::new()),
        Value::Bool(true) => Ok(b"1".to_vec()),
        Value::Array(_) | Value::Object { .. } => Err("array to string conversion".into()),
        other => Ok(other.to_string_bytes()),
    }
}

/// __checked_selected_helper( $helper, $current, $display, $type ): the
/// returned markup, which is also echoed when `display` is true.
pub(crate) fn checked_selected_helper(
    helper: &Value,
    current: &Value,
    kind: &str,
) -> Result<String> {
    if php_string(helper)? == php_string(current)? {
        Ok(format!(" {kind}='{kind}'"))
    } else {
        Ok(String::new())
    }
}

/// calendar_week_mod( $num ): `$num - 7 * floor( $num / 7 )` as a float.
pub(crate) fn calendar_week_mod(num: f64) -> f64 {
    num - 7.0 * (num / 7.0).floor()
}

/// The `$allowedtags` global of kses.php, in declaration order.
const ALLOWED_TAGS: &[(&str, &[&str])] = &[
    ("a", &["href", "title"]),
    ("abbr", &["title"]),
    ("acronym", &["title"]),
    ("b", &[]),
    ("blockquote", &["cite"]),
    ("cite", &[]),
    ("code", &[]),
    ("del", &["datetime"]),
    ("em", &[]),
    ("i", &[]),
    ("q", &["cite"]),
    ("s", &[]),
    ("strike", &[]),
    ("strong", &[]),
];

/// allowed_tags(): the tag list, through htmlentities().
pub(crate) fn allowed_tags() -> String {
    let mut allowed = String::new();
    for (tag, attributes) in ALLOWED_TAGS {
        allowed.push('<');
        allowed.push_str(tag);
        for attribute in *attributes {
            allowed.push_str(&format!(" {attribute}=\"\""));
        }
        allowed.push_str("> ");
    }
    // htmlentities( ENT_QUOTES | ENT_SUBSTITUTE | ENT_HTML401 ): < > & and "
    allowed
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// wp_strict_cross_origin_referrer(): the markup it prints.
pub(crate) fn wp_strict_cross_origin_referrer() -> &'static str {
    "\t<meta name='referrer' content='strict-origin-when-cross-origin' />\n\t"
}

/// delete_get_calendar_cache()
pub(crate) fn delete_get_calendar_cache(ctx: &mut Ctx) -> Result<()> {
    use wprs_options::OptionsContext;
    ctx.cache()
        .delete(&Value::String(b"get_calendar".to_vec()), b"calendar")
        .map_err(|_| "invalid cache key".to_string())?;
    Ok(())
}

// --- wp_preload_resources() and wp_resource_hints() --------------------------

use crate::login::esc_attr;
use wprs_php::{Key, PhpArray};

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn scalar_text(value: &Value) -> Option<Vec<u8>> {
    match value {
        Value::Null => Some(Vec::new()),
        Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::String(_) => {
            Some(php_string(value).ok()?)
        }
        _ => None,
    }
}

fn is_numeric_key(key: &Key) -> bool {
    matches!(key, Key::Int(_))
}

fn key_name(key: &Key) -> String {
    match key {
        Key::Int(n) => n.to_string(),
        Key::String(s) => String::from_utf8_lossy(s).into_owned(),
    }
}

/// esc_url( $url, array( 'http', 'https' ) )
fn esc_http_url(ctx: &mut Ctx, url: &[u8]) -> Result<Vec<u8>> {
    let mut protocols = PhpArray::new();
    protocols.insert(Key::Int(0), Value::String(b"http".to_vec()));
    protocols.insert(Key::Int(1), Value::String(b"https".to_vec()));
    let value = wprs_formatting::url::esc_url(
        ctx,
        Value::String(url.to_vec()),
        Value::Array(protocols),
        Value::String(b"display".to_vec()),
    )
    .map_err(|e| e.to_string())?;
    php_string(&value)
}

/// wp_preload_resources(): the `<link rel='preload'>` markup it prints.
pub(crate) fn wp_preload_resources(ctx: &mut Ctx) -> Result<Vec<u8>> {
    let resources = wprs_hooks::apply_filters(
        ctx,
        "wp_preload_resources",
        Value::Array(PhpArray::new()),
        &[],
    );
    let Value::Array(resources) = resources else {
        return Ok(Vec::new());
    };
    let mut unique: Vec<(Vec<u8>, PhpArray)> = Vec::new();
    for (_, resource) in resources.iter() {
        let Value::Array(resource) = resource else {
            continue;
        };
        let attributes = resource.clone();
        if let Some(href) = resource.get(&key("href")).filter(|v| **v != Value::Null) {
            let href = php_string(href)?;
            if unique.iter().any(|(k, _)| *k == href) {
                continue;
            }
            unique.push((href, attributes));
        } else if resource.get(&key("as")) == Some(&Value::String(b"image".to_vec()))
            && (resource
                .get(&key("imagesrcset"))
                .is_some_and(|v| *v != Value::Null)
                || resource
                    .get(&key("imagesizes"))
                    .is_some_and(|v| *v != Value::Null))
        {
            let srcset = php_string(resource.get(&key("imagesrcset")).unwrap_or(&Value::Null))?;
            if unique.iter().any(|(k, _)| *k == srcset) {
                continue;
            }
            unique.push((srcset, attributes));
        } else {
            continue;
        }
    }
    let supported = [
        "as",
        "crossorigin",
        "href",
        "imagesrcset",
        "imagesizes",
        "type",
        "media",
        "fetchpriority",
    ];
    let mut out = Vec::new();
    for (_, resource) in unique {
        let mut html = Vec::new();
        for (resource_key, resource_value) in resource.iter() {
            let Some(text) = scalar_text(resource_value) else {
                continue;
            };
            let name = key_name(resource_key);
            if !supported.contains(&name.as_str()) && !is_numeric_key(resource_key) {
                continue;
            }
            let has = |n: &str| resource.get(&key(n)).is_some_and(|v| *v != Value::Null);
            let as_image = resource.get(&key("as")) == Some(&Value::String(b"image".to_vec()));
            if name == "imagesrcset" && (!has("as") || !as_image) {
                continue;
            }
            if name == "imagesizes" && (!has("as") || !as_image || !has("imagesrcset")) {
                continue;
            }
            let value = if name == "href" {
                esc_http_url(ctx, &text)?
            } else {
                esc_attr(ctx, &text)?
            };
            if is_numeric_key(resource_key) {
                html.push(b' ');
                html.extend(value);
            } else {
                html.extend_from_slice(format!(" {name}='").as_bytes());
                html.extend(value);
                html.push(b'\'');
            }
        }
        let trimmed = trim_php(&html);
        out.extend_from_slice(b"<link rel='preload' ");
        out.extend(trimmed);
        out.extend_from_slice(b" />\n");
    }
    Ok(out)
}

fn trim_php(bytes: &[u8]) -> Vec<u8> {
    let ws = b" \n\r\t\x0b\0";
    let start = bytes
        .iter()
        .position(|c| !ws.contains(c))
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|c| !ws.contains(c))
        .map_or(start, |p| p + 1);
    bytes[start..end].to_vec()
}

/// wp_dependencies_unique_hosts(): no scripts or styles are queued outside a
/// page render.
pub(crate) fn wp_dependencies_unique_hosts() -> Vec<Vec<u8>> {
    Vec::new()
}

/// wp_resource_hints(): the `<link>` markup it prints.
pub(crate) fn wp_resource_hints(ctx: &mut Ctx) -> Result<Vec<u8>> {
    let hosts: Vec<Value> = wp_dependencies_unique_hosts()
        .into_iter()
        .map(Value::String)
        .collect();
    let mut hints: Vec<(&str, PhpArray)> = Vec::new();
    for (index, relation) in ["dns-prefetch", "preconnect", "prefetch", "prerender"]
        .iter()
        .enumerate()
    {
        let mut urls = PhpArray::new();
        if index == 0 {
            for (n, host) in hosts.iter().enumerate() {
                urls.insert(Key::Int(n as i64), host.clone());
            }
        }
        hints.push((relation, urls));
    }
    let mut out = Vec::new();
    for (relation, urls) in hints {
        let urls = wprs_hooks::apply_filters(
            ctx,
            "wp_resource_hints",
            Value::Array(urls),
            &[Value::String(relation.as_bytes().to_vec())],
        );
        let Value::Array(urls) = urls else { continue };
        let mut unique: Vec<(Vec<u8>, PhpArray)> = Vec::new();
        for (_, url) in urls.iter() {
            let mut atts = PhpArray::new();
            let url_text = match url {
                Value::Array(array) => {
                    let Some(href) = array.get(&key("href")).filter(|v| **v != Value::Null) else {
                        continue;
                    };
                    atts = array.clone();
                    php_string(href)?
                }
                other => php_string(other)?,
            };
            let mut url_text = esc_http_url(ctx, &url_text)?;
            if url_text.is_empty() || url_text == b"0" {
                continue;
            }
            if unique.iter().any(|(k, _)| *k == url_text) {
                continue;
            }
            if relation == "preconnect" || relation == "dns-prefetch" {
                let parsed = wprs_formatting::url_parse::wp_parse_url(&url_text, -1);
                let part = |name: &str| match &parsed {
                    Value::Array(p) => p.get(&key(name)).filter(|v| v.to_bool()).cloned(),
                    _ => None,
                };
                let Some(Value::String(host)) = part("host") else {
                    continue;
                };
                if relation == "preconnect"
                    && let Some(Value::String(scheme)) = part("scheme")
                {
                    url_text = [scheme.as_slice(), b"://", &host].concat();
                } else {
                    url_text = [b"//".as_slice(), &host].concat();
                }
            }
            atts.insert(key("rel"), Value::String(relation.as_bytes().to_vec()));
            atts.insert(key("href"), Value::String(url_text.clone()));
            // `$unique_urls[ $url ] = $atts`: an existing key keeps its position.
            match unique.iter_mut().find(|(k, _)| *k == url_text) {
                Some(entry) => entry.1 = atts,
                None => unique.push((url_text, atts)),
            }
        }
        for (_, atts) in unique {
            let mut html = Vec::new();
            for (attr, value) in atts.iter() {
                let Some(text) = scalar_text(value) else {
                    continue;
                };
                let name = key_name(attr);
                if !["as", "crossorigin", "href", "pr", "rel", "type"].contains(&name.as_str())
                    && !is_numeric_key(attr)
                {
                    continue;
                }
                let escaped = if name == "href" {
                    esc_url_display(ctx, &text)?
                } else {
                    esc_attr(ctx, &text)?
                };
                if is_numeric_key(attr) {
                    html.push(b' ');
                    html.extend(escaped);
                } else {
                    html.extend_from_slice(format!(" {name}='").as_bytes());
                    html.extend(escaped);
                    html.push(b'\'');
                }
            }
            out.extend_from_slice(b"<link ");
            out.extend(trim_php(&html));
            out.extend_from_slice(b" />\n");
        }
    }
    Ok(out)
}

fn esc_url_display(ctx: &mut Ctx, url: &[u8]) -> Result<Vec<u8>> {
    crate::login::esc_url(ctx, url)
}

/// wp_admin_css_uri( $file ): WP_INSTALLING is not defined on a served site.
pub(crate) fn wp_admin_css_uri(ctx: &mut Ctx, file: &str) -> Result<Vec<u8>> {
    let url = crate::login::admin_url(ctx, &format!("{file}.css"), "admin")?;
    let version = wprs_theme::classic::general::get_bloginfo_filtered(ctx, "version", "raw")
        .map_err(|e| e.to_string())?;
    let url = crate::login::add_query_arg(ctx, &[("version", Value::String(version))], &url)?;
    match wprs_hooks::apply_filters(
        ctx,
        "wp_admin_css_uri",
        Value::String(url),
        &[Value::String(file.as_bytes().to_vec())],
    ) {
        Value::String(s) => Ok(s),
        _ => Err("non-string wp_admin_css_uri result".into()),
    }
}

/// wp_heartbeat_settings( $settings ): the nonce needs a session token, so a
/// logged-in request is not supported.
pub(crate) fn wp_heartbeat_settings(ctx: &mut Ctx, settings: Value) -> Result<Value> {
    use wprs_auth::capabilities::CapabilityContext;
    let mut array = match settings {
        Value::Array(array) => array,
        Value::Null => PhpArray::new(),
        _ => return Err("wp_heartbeat_settings of a non-array".into()),
    };
    if !ctx.request_uri.starts_with(b"/wp-admin/") {
        let url = crate::login::admin_url(ctx, "admin-ajax.php", "relative")?;
        array.insert(Key::String(b"ajaxurl".to_vec()), Value::String(url));
    }
    if ctx.current_user_id() != 0 {
        return Err("wp_heartbeat_settings for a logged-in user".into());
    }
    Ok(Value::Array(array))
}

/// wp_get_tooltip( $content, $args ) and wp_get_toggletip( $content, $args ):
/// `kind` is the `type` they force.
pub(crate) fn wp_get_tooltip(
    ctx: &mut Ctx,
    content: &Value,
    mut args: PhpArray,
    kind: &str,
) -> Result<Vec<u8>> {
    args.insert(
        Key::String(b"type".to_vec()),
        Value::String(kind.as_bytes().to_vec()),
    );
    wp_get_tooltip_helper(ctx, content, args)
}

/// wp_get_tooltip_helper( $content, $args )
pub(crate) fn wp_get_tooltip_helper(
    ctx: &mut Ctx,
    content: &Value,
    args: PhpArray,
) -> Result<Vec<u8>> {
    use wprs_html::tag_processor::{AttributeValue, Query, TagProcessor};
    let content = php_string(content)?;
    let content = content.trim_ascii_matching();
    if content.is_empty() {
        return Ok(Vec::new());
    }
    let truthy = |value: &Value| value.to_bool();
    // $defaults: wp_unique_id() runs on every call.
    let default_id = wprs_theme::wp_unique_id(ctx, b"wp-tooltip-");
    let mut merged = PhpArray::new();
    let text = |s: &str| Value::String(s.as_bytes().to_vec());
    for (name, value) in [
        ("id", Value::String(default_id.clone())),
        ("button", text("")),
        ("label", text("Help")),
        ("close_label", text("Close")),
        ("icon", text("dashicons-editor-help")),
        ("class", text("")),
        ("type", text("tooltip")),
    ] {
        merged.insert(Key::String(name.as_bytes().to_vec()), value);
    }
    for (name, value) in args.iter() {
        merged.insert(name.clone(), value.clone());
    }
    let arg = |name: &str| {
        merged
            .get(&Key::String(name.as_bytes().to_vec()))
            .cloned()
            .unwrap_or(Value::Null)
    };
    let kind = arg("type");
    let is_tooltip = kind == text("tooltip");
    let mut classes = if is_tooltip {
        b"wp-tooltip wp-is-tooltip".to_vec()
    } else {
        b"wp-tooltip wp-is-toggletip".to_vec()
    };
    if arg("class") != text("") {
        classes.push(b' ');
        classes.extend(php_string(&arg("class"))?);
    }
    let icon_arg = arg("icon");
    let icon = if truthy(&icon_arg) {
        php_string(&icon_arg)?.trim_ascii_matching().to_vec()
    } else {
        b"dashicons-editor-help".to_vec()
    };
    let id_arg = arg("id");
    let id = if truthy(&id_arg) {
        php_string(&id_arg)?
    } else {
        default_id
    };
    let label = if is_tooltip {
        wprs_formatting::text::strip_all_tags::<String>(&Value::String(content.to_vec()), true)
            .map_err(|_| "wp_strip_all_tags failed".to_string())?
    } else {
        php_string(&arg("label"))?
    };

    let default_button = b"<button type=\"button\"><span></span></button>".to_vec();
    let button_arg = arg("button");
    let mut is_default = !truthy(&button_arg);
    let mut button = if truthy(&button_arg) {
        php_string(&button_arg)?
    } else {
        default_button.clone()
    };
    let query = |tag: &[u8]| Query {
        tag_name: Some(tag.to_vec()),
        ..Default::default()
    };
    let mut processor = TagProcessor::new(button.clone());
    let mut tag: Option<&[u8]> = None;
    if processor.next_tag(Some(&query(b"button"))) {
        tag = Some(b"button");
    } else {
        processor = TagProcessor::new(button.clone());
        if is_tooltip && processor.next_tag(Some(&query(b"a"))) {
            tag = Some(b"a");
        }
    }
    if tag.is_none() {
        is_default = true;
        button = default_button;
        processor = TagProcessor::new(button.clone());
        processor.next_tag(Some(&query(b"button")));
        tag = Some(b"button");
    }
    if processor.get_attribute(b"aria-label").is_none() {
        processor.set_attribute(b"aria-label", AttributeValue::Text(label.clone()));
    }
    processor.add_class(b"wp-tooltip__toggle");
    if tag == Some(b"button") && !is_tooltip {
        processor.set_attribute(b"popovertarget", AttributeValue::Text(id.clone()));
        processor.set_attribute(b"aria-haspopup", AttributeValue::Text(b"dialog".to_vec()));
    }
    if is_default && processor.next_tag(Some(&query(b"span"))) {
        let mut class = b"dashicons ".to_vec();
        class.extend(&icon);
        processor.set_attribute(b"class", AttributeValue::Text(class));
        processor.set_attribute(b"aria-hidden", AttributeValue::Text(b"true".to_vec()));
    }
    let button = processor.get_updated_html();

    let classes = crate::login::esc_attr(ctx, &classes)?;
    let id = crate::login::esc_attr(ctx, &id)?;
    let label = crate::login::esc_attr(ctx, &label)?;
    let content = crate::login::esc_html(ctx, content)?;
    if is_tooltip {
        return Ok([
            b"<span class=\"".as_slice(),
            &classes,
            b"\">\n\t\t\t\t",
            &button,
            b"\n\t\t\t\t<span popover=\"hint\" id=\"",
            &id,
            b"\" class=\"wp-tooltip__bubble\" role=\"tooltip\"><span id=\"",
            &id,
            b"-text\" class=\"wp-tooltip__text\">",
            &content,
            b"</span></span></span>",
        ]
        .concat());
    }
    let close = crate::login::esc_attr(ctx, &php_string(&arg("close_label"))?)?;
    Ok([
        b"<span class=\"".as_slice(),
        &classes,
        b"\">\n\t\t\t\t",
        &button,
        b"\n\t\t\t\t<span popover=\"auto\" id=\"",
        &id,
        b"\" class=\"wp-tooltip__bubble\" role=\"dialog\" aria-label=\"",
        &label,
        b"\" tabindex=\"-1\" autofocus><span id=\"",
        &id,
        b"-text\" class=\"wp-tooltip__text\">",
        &content,
        b"</span><button type=\"button\" class=\"wp-tooltip__close\" popovertarget=\"",
        &id,
        b"\" popovertargetaction=\"hide\" aria-label=\"",
        &close,
        b"\"><span class=\"dashicons dashicons-no-alt\" aria-hidden=\"true\"></span></button></span></span>",
    ]
    .concat())
}

/// PHP trim(): " \t\n\r\0\x0B".
trait TrimPhp {
    fn trim_ascii_matching(&self) -> &[u8];
}

impl TrimPhp for [u8] {
    fn trim_ascii_matching(&self) -> &[u8] {
        let ws = b" \t\n\r\0\x0b";
        let start = self
            .iter()
            .position(|c| !ws.contains(c))
            .unwrap_or(self.len());
        let end = self
            .iter()
            .rposition(|c| !ws.contains(c))
            .map_or(start, |p| p + 1);
        &self[start..end]
    }
}

impl TrimPhp for Vec<u8> {
    fn trim_ascii_matching(&self) -> &[u8] {
        self.as_slice().trim_ascii_matching()
    }
}

/// `$_wp_admin_css_colors`: key => the scheme's name, url, colors and
/// icon_colors (a stdClass in PHP), `None` while it is unset.
#[derive(Debug, Default)]
struct AdminCssColors {
    colors: Option<PhpArray>,
}

fn admin_css_colors(ctx: &mut Ctx) -> &mut AdminCssColors {
    use wprs_theme::ThemeContext;
    ctx.theme_state().features.get_mut::<AdminCssColors>()
}

/// Unsets `$_wp_admin_css_colors`.
pub(crate) fn reset_admin_css_colors(ctx: &mut Ctx) {
    admin_css_colors(ctx).colors = None;
}

/// wp_admin_css_color( $key, $name, $url, $colors, $icons )
pub(crate) fn wp_admin_css_color(
    ctx: &mut Ctx,
    key: &Value,
    name: Value,
    url: Value,
    colors: Value,
    icons: Value,
) -> Result<()> {
    let key = match key {
        Value::String(s) => Key::from_bytes(s.clone()),
        Value::Int(n) => Key::Int(*n),
        _ => return Err("a non-string admin color key".into()),
    };
    let mut scheme = PhpArray::new();
    for (field, value) in [
        ("name", name),
        ("url", url),
        ("colors", colors),
        ("icon_colors", icons),
    ] {
        scheme.insert(Key::String(field.as_bytes().to_vec()), value);
    }
    let state = admin_css_colors(ctx);
    let mut all = state.colors.take().unwrap_or_default();
    all.insert(key, Value::Array(scheme));
    state.colors = Some(all);
    Ok(())
}

/// register_admin_color_schemes(): the nine core schemes.
pub(crate) fn register_admin_color_schemes(ctx: &mut Ctx) -> Result<()> {
    for (key, name, dir, palette, icons) in crate::admin::profile::SCHEMES {
        let url = match dir {
            Some(dir) => Value::String(crate::login::admin_url(
                ctx,
                &format!("css/colors/{dir}/colors.min.css"),
                "admin",
            )?),
            None => Value::Bool(false),
        };
        let palette = {
            let mut list = PhpArray::new();
            for (index, color) in palette.iter().enumerate() {
                list.insert(
                    Key::Int(index as i64),
                    Value::String(color.as_bytes().to_vec()),
                );
            }
            Value::Array(list)
        };
        let icons = {
            let mut map = PhpArray::new();
            for (field, color) in ["base", "focus", "current"].iter().zip(icons.iter()) {
                map.insert(
                    Key::String(field.as_bytes().to_vec()),
                    Value::String(color.as_bytes().to_vec()),
                );
            }
            Value::Array(map)
        };
        wp_admin_css_color(
            ctx,
            &Value::String(key.as_bytes().to_vec()),
            Value::String(name.as_bytes().to_vec()),
            url,
            palette,
            icons,
        )?;
    }
    Ok(())
}

/// `$_wp_admin_css_colors` as it stands.
pub(crate) fn admin_css_colors_value(ctx: &mut Ctx) -> Value {
    admin_css_colors(ctx)
        .colors
        .clone()
        .map_or(Value::Null, Value::Array)
}

/// wp_style_loader_src( $src, $handle ): WP_INSTALLING is not defined.
pub(crate) fn wp_style_loader_src(ctx: &mut Ctx, src: &[u8], handle: &[u8]) -> Result<Value> {
    use wprs_auth::capabilities::CapabilityContext;
    if handle != b"colors" {
        return Ok(Value::String(src.to_vec()));
    }
    let user = ctx.current_user_id();
    let chosen = if user == 0 {
        Value::Bool(false)
    } else {
        crate::admin::page::user_option(ctx, user, "admin_color")?
    };
    let registered = admin_css_colors(ctx).colors.clone();
    let scheme_key = |value: &Value| match value {
        Value::String(s) => Some(Key::from_bytes(s.clone())),
        Value::Int(n) => Some(Key::Int(*n)),
        _ => None,
    };
    let known = chosen.to_bool()
        && scheme_key(&chosen)
            .is_some_and(|k| registered.as_ref().is_some_and(|all| all.get(&k).is_some()));
    let key = if known {
        scheme_key(&chosen).ok_or("an unusable admin color")?
    } else {
        Key::String(b"modern".to_vec())
    };
    let url = registered
        .as_ref()
        .and_then(|all| all.get(&key))
        .and_then(|scheme| match scheme {
            Value::Array(scheme) => scheme.get(&Key::String(b"url".to_vec())).cloned(),
            _ => None,
        })
        .unwrap_or(Value::String(Vec::new()));
    if !url.to_bool() {
        return Ok(Value::Bool(false));
    }
    let Value::String(url) = url else {
        return Err("a non-string admin color url".into());
    };
    let query = wprs_formatting::url_parse::wp_parse_url(src, 6);
    if let Value::String(query) = query
        && !query.is_empty()
        && query != b"0"
    {
        let Value::Array(args) = wprs_formatting::query_arg::wp_parse_str(ctx, &query) else {
            return Err("a non-array wp_parse_str result".into());
        };
        let args: Vec<(Vec<u8>, Value)> = args
            .iter()
            .map(|(k, v)| {
                let name = match k {
                    Key::String(s) => s.clone(),
                    Key::Int(n) => n.to_string().into_bytes(),
                };
                (name, v.clone())
            })
            .collect();
        let out = wprs_formatting::query_arg::add_query_arg(ctx, &args, &url)
            .map_err(|e| e.0.to_string())?;
        return Ok(Value::String(out));
    }
    Ok(Value::String(url))
}

/// wp_get_script_polyfill( wp_scripts(), $tests ) over the default script
/// registry wprs registers.
pub(crate) fn wp_get_script_polyfill(ctx: &mut Ctx, tests: &[(String, String)]) -> Result<Vec<u8>> {
    use wprs_auth::capabilities::CapabilityContext;
    use wprs_feeds::FeedContext;
    let site = String::from_utf8_lossy(&crate::login::site_url(ctx, "", None)?).into_owned();
    let version = ctx.version().to_string();
    let zxcvbn = crate::login::includes_url(ctx, "/js/zxcvbn.min.js")?;
    let ajax = crate::login::admin_url(ctx, "admin-ajax.php", "relative")?;
    let scripts = wprs_scripts::defaults::scripts(&wprs_scripts::defaults::ScriptData {
        base_url: site,
        version,
        zxcvbn_src: String::from_utf8_lossy(&zxcvbn).into_owned(),
        ajax_url: String::from_utf8_lossy(&ajax).into_owned(),
        user_id: 0,
        reset_password_nonce: String::new(),
        site_cookie_path: "/".into(),
        current_user: ctx.current_user_id(),
        time: 0,
        secure: false,
    })
    .map_err(|e| e.to_string())?;
    let polyfill =
        wprs_scripts::wp_get_script_polyfill(ctx, &scripts, tests).map_err(|e| e.to_string())?;
    Ok(polyfill.into_bytes())
}
