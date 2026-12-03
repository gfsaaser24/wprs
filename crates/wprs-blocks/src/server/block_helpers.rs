//! Ports of pure helpers of the core block render files:
//! - `blocks/search.php`: the class/style helpers
//! - `blocks/social-link.php`: colours, icon, name and the services table
//! - `blocks/home-link.php`, `blocks/navigation-link.php`: `*_build_css_colors`
//! - `blocks/gallery.php`: `block_core_gallery_get_column_gap_value`, `..._data_id_backcompatibility`
//! - `blocks/page-list.php`: `block_core_page_list_get_submenu_visibility`, `..._nest_pages`

use wprs_formatting::escaping::{EscapeContext, esc_attr_value};
use wprs_hooks::{HookContext, apply_filters};
use wprs_php::functions_php::_wp_to_kebab_case;
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn s(v: &str) -> Value {
    Value::String(v.as_bytes().to_vec())
}

fn php_empty(v: &Value) -> bool {
    match v {
        Value::Array(a) => a.is_empty(),
        other => !other.to_bool(),
    }
}

/// `$value[ $a ][ $b ]...` as `isset()` reads it: `None` when any step is missing or null.
fn get<'a>(v: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut current = v;
    for step in path {
        let Value::Array(a) = current else {
            return None;
        };
        current = a.get(&key(step))?;
    }
    (*current != Value::Null).then_some(current)
}

fn not_empty(v: &Value, path: &[&str]) -> bool {
    get(v, path).is_some_and(|x| !php_empty(x))
}

fn text(v: &Value, path: &[&str]) -> Vec<u8> {
    get(v, path).map_or_else(Vec::new, Value::to_string_bytes)
}

fn has_key(v: &Value, name: &str) -> bool {
    matches!(v, Value::Array(a) if a.get(&key(name)).is_some())
}

fn field(v: &Value, name: &str) -> Value {
    match v {
        Value::Array(a) => a.get(&key(name)).cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

fn join(parts: &[Vec<u8>], sep: &[u8]) -> Vec<u8> {
    parts.join(sep)
}

fn cat(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

fn esc<C: EscapeContext>(ctx: &mut C, v: &Value) -> Vec<u8> {
    esc_attr_value(ctx, v.clone())
        .map(|x| x.to_string_bytes())
        .unwrap_or_default()
}

// ---- search.php ----------------------------------------------------------

/// `get_border_color_classes_for_block_core_search( $attributes )`
pub fn get_border_color_classes_for_block_core_search<C: EscapeContext>(
    ctx: &mut C,
    attributes: &Value,
) -> Vec<u8> {
    let mut classes: Vec<Vec<u8>> = Vec::new();
    let custom = not_empty(attributes, &["style", "border", "color"]);
    let named = not_empty(attributes, &["borderColor"]);
    if custom || named {
        classes.push(b"has-border-color".to_vec());
    }
    if named {
        let color = esc(ctx, &field(attributes, "borderColor"));
        classes.push(cat(&[b"has-", &color, b"-border-color"]));
    }
    join(&classes, b" ")
}

/// `get_color_classes_for_block_core_search( $attributes )`
pub fn get_color_classes_for_block_core_search(attributes: &Value) -> Vec<u8> {
    let mut classes: Vec<Vec<u8>> = Vec::new();
    let named_text = not_empty(attributes, &["textColor"]);
    let custom_text = not_empty(attributes, &["style", "color", "text"]);
    if named_text {
        classes.push(cat(&[
            b"has-text-color has-",
            &text(attributes, &["textColor"]),
            b"-color",
        ]));
    } else if custom_text {
        classes.push(b"has-text-color".to_vec());
    }
    let named_bg = not_empty(attributes, &["backgroundColor"]);
    let custom_bg = not_empty(attributes, &["style", "color", "background"]);
    let named_gradient = not_empty(attributes, &["gradient"]);
    let custom_gradient = not_empty(attributes, &["style", "color", "gradient"]);
    if named_bg || custom_bg || named_gradient || custom_gradient {
        classes.push(b"has-background".to_vec());
    }
    if named_bg {
        classes.push(cat(&[
            b"has-",
            &text(attributes, &["backgroundColor"]),
            b"-background-color",
        ]));
    }
    if named_gradient {
        classes.push(cat(&[
            b"has-",
            &text(attributes, &["gradient"]),
            b"-gradient-background",
        ]));
    }
    join(&classes, b" ")
}

/// `get_typography_classes_for_block_core_search( $attributes )`
pub fn get_typography_classes_for_block_core_search<C: EscapeContext>(
    ctx: &mut C,
    attributes: &Value,
) -> Vec<u8> {
    let mut classes: Vec<Vec<u8>> = Vec::new();
    if not_empty(attributes, &["fontSize"]) {
        let size = esc(ctx, &field(attributes, "fontSize"));
        classes.push(cat(&[b"has-", &size, b"-font-size"]));
    }
    if not_empty(attributes, &["fontFamily"]) {
        let family = esc(ctx, &field(attributes, "fontFamily"));
        classes.push(cat(&[b"has-", &family, b"-font-family"]));
    }
    join(&classes, b" ")
}

/// The three style lists `apply_block_core_search_border_style()` appends to.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct SearchStyles {
    pub wrapper: Vec<Vec<u8>>,
    pub button: Vec<Vec<u8>>,
    pub input: Vec<Vec<u8>>,
}

/// `apply_block_core_search_border_style( $attributes, $property, $side, &$wrapper_styles, &$button_styles, &$input_styles )`
pub fn apply_block_core_search_border_style<C: EscapeContext>(
    ctx: &mut C,
    attributes: &Value,
    property: &str,
    side: Option<&str>,
    styles: &mut SearchStyles,
) {
    let inside = get(attributes, &["buttonPosition"])
        .is_some_and(|v| v.to_string_bytes() == b"button-inside" && matches!(v, Value::String(_)));
    let mut path = vec!["style", "border"];
    if let Some(side) = side
        && !side.is_empty()
    {
        path.push(side);
    }
    path.push(property);
    // _wp_array_get( $attributes, $path, false ): a null leaf is a miss as well.
    let Some(value) = get(attributes, &path).cloned() else {
        return;
    };
    if php_empty(&value) {
        return;
    }
    let mut value_bytes = value.to_string_bytes();
    if property == "color" && side.is_some_and(|x| !x.is_empty()) {
        let needle = b"var:preset|color|";
        if value_bytes.windows(needle.len()).any(|w| w == needle) {
            let at = value_bytes
                .iter()
                .rposition(|b| *b == b'|')
                .map_or(0, |i| i + 1);
            let named = &value_bytes[at..];
            value_bytes = cat(&[b"var(--wp--preset--color--", named, b")"]);
        }
    }
    let suffix = match side {
        Some(side) if !side.is_empty() => format!("{side}-{property}"),
        _ => property.to_string(),
    };
    let escaped = esc(ctx, &Value::String(value_bytes));
    let declaration = cat(&[format!("border-{suffix}: ").as_bytes(), &escaped, b";"]);
    if inside {
        styles.wrapper.push(declaration);
    } else {
        styles.button.push(declaration.clone());
        styles.input.push(declaration);
    }
}

/// `apply_block_core_search_border_styles( $attributes, $property, &$wrapper_styles, &$button_styles, &$input_styles )`
pub fn apply_block_core_search_border_styles<C: EscapeContext>(
    ctx: &mut C,
    attributes: &Value,
    property: &str,
    styles: &mut SearchStyles,
) {
    for side in [
        None,
        Some("top"),
        Some("right"),
        Some("bottom"),
        Some("left"),
    ] {
        apply_block_core_search_border_style(ctx, attributes, property, side, styles);
    }
}

// ---- social-link.php -------------------------------------------------------

/// `block_core_social_link_get_color_classes( $context )`
pub fn block_core_social_link_get_color_classes(context: &Value) -> Vec<u8> {
    let mut classes: Vec<Vec<u8>> = Vec::new();
    if has_key(context, "iconColor") {
        classes.push(cat(&[
            b"has-",
            &field(context, "iconColor").to_string_bytes(),
            b"-color",
        ]));
    }
    if has_key(context, "iconBackgroundColor") {
        classes.push(cat(&[
            b"has-",
            &field(context, "iconBackgroundColor").to_string_bytes(),
            b"-background-color",
        ]));
    }
    cat(&[b" ", &join(&classes, b" ")])
}

/// `block_core_social_link_get_color_styles( $context )`
pub fn block_core_social_link_get_color_styles(context: &Value) -> Vec<u8> {
    let mut styles: Vec<Vec<u8>> = Vec::new();
    if has_key(context, "iconColorValue") {
        styles.push(cat(&[
            b"color:",
            &field(context, "iconColorValue").to_string_bytes(),
            b";",
        ]));
    }
    if has_key(context, "iconBackgroundColorValue") {
        styles.push(cat(&[
            b"background-color:",
            &field(context, "iconBackgroundColorValue").to_string_bytes(),
            b";",
        ]));
    }
    join(&styles, b"")
}

fn services_table() -> &'static PhpArray {
    static TABLE: std::sync::OnceLock<PhpArray> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let parsed: serde_json::Value =
            serde_json::from_str(include_str!("../../../wprs-theme/src/social_services.json"))
                .expect("pinned social services");
        match Value::from_json(parsed) {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        }
    })
}

/// `block_core_social_link_services( $service = '', $field = '' )`
pub fn block_core_social_link_services<C: HookContext>(
    ctx: &mut C,
    service: &[u8],
    field_name: &[u8],
) -> Value {
    let field_ok = !field_name.is_empty() && field_name != b"0";
    if !ctx
        .hooks()
        .has("block_core_social_link_get_services", None, None)
        .to_bool()
        && !ctx.hooks().has("all", None, None).to_bool()
    {
        let table = services_table();
        if !service.is_empty() && service != b"0" {
            let service_key = Key::from_bytes(service.to_vec());
            if let Some(entry) = table.get(&service_key) {
                if field_ok && (field_name == b"icon" || field_name == b"name") {
                    return field(entry, &String::from_utf8_lossy(field_name));
                }
                return entry.clone();
            }
        }
        return Value::Array(table.clone());
    }
    let data = apply_filters(
        ctx,
        "block_core_social_link_get_services",
        Value::Array(services_table().clone()),
        &[],
    );
    let service_key = Key::from_bytes(service.to_vec());
    let entry = match &data {
        Value::Array(a) if !service.is_empty() && service != b"0" => a.get(&service_key).cloned(),
        _ => None,
    };
    if let Some(entry) = entry {
        if field_ok && (field_name == b"icon" || field_name == b"name") {
            return field(&entry, &String::from_utf8_lossy(field_name));
        }
        return entry;
    }
    data
}

fn service_field<C: HookContext>(ctx: &mut C, service: &[u8], name: &str) -> Value {
    let services = block_core_social_link_services(ctx, b"", b"");
    let Value::Array(a) = &services else {
        return Value::Null;
    };
    if let Some(entry) = a.get(&Key::from_bytes(service.to_vec()))
        && let Some(v) = get(entry, &[name])
    {
        return v.clone();
    }
    a.get(&key("share")).map_or(Value::Null, |e| field(e, name))
}

/// `block_core_social_link_get_icon( $service )`
pub fn block_core_social_link_get_icon<C: HookContext>(ctx: &mut C, service: &[u8]) -> Value {
    service_field(ctx, service, "icon")
}

/// `block_core_social_link_get_name( $service )`
pub fn block_core_social_link_get_name<C: HookContext>(ctx: &mut C, service: &[u8]) -> Value {
    service_field(ctx, service, "name")
}

// ---- css colours -------------------------------------------------------------

/// The `array( 'css_classes' => ..., 'inline_styles' => ... )` of the navigation colour helpers.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct CssColors {
    pub css_classes: Vec<Vec<u8>>,
    pub inline_styles: Vec<u8>,
}

/// `block_core_home_link_build_css_colors( $context )`
pub fn block_core_home_link_build_css_colors(context: &Value) -> CssColors {
    let mut colors = CssColors::default();
    let named_text = has_key(context, "textColor");
    let custom_text = get(context, &["style", "color", "text"]).is_some();
    if custom_text || named_text {
        colors.css_classes.push(b"has-text-color".to_vec());
    }
    if named_text {
        colors
            .css_classes
            .push(cat(&[b"has-", &text(context, &["textColor"]), b"-color"]));
    } else if custom_text {
        colors.inline_styles.extend(cat(&[
            b"color: ",
            &text(context, &["style", "color", "text"]),
            b";",
        ]));
    }
    let named_bg = has_key(context, "backgroundColor");
    let custom_bg = get(context, &["style", "color", "background"]).is_some();
    if custom_bg || named_bg {
        colors.css_classes.push(b"has-background".to_vec());
    }
    if named_bg {
        colors.css_classes.push(cat(&[
            b"has-",
            &text(context, &["backgroundColor"]),
            b"-background-color",
        ]));
    } else if custom_bg {
        colors.inline_styles.extend(cat(&[
            b"background-color: ",
            &text(context, &["style", "color", "background"]),
            b";",
        ]));
    }
    colors
}

/// `block_core_navigation_link_build_css_colors( $context, $attributes, $is_sub_menu = false )`
pub fn block_core_navigation_link_build_css_colors(
    context: &Value,
    is_sub_menu: bool,
) -> CssColors {
    let mut colors = CssColors::default();
    let mut named_text: Option<Value> = None;
    let mut custom_text: Option<Value> = None;
    if is_sub_menu && has_key(context, "customOverlayTextColor") {
        custom_text = Some(field(context, "customOverlayTextColor"));
    } else if is_sub_menu && has_key(context, "overlayTextColor") {
        named_text = Some(field(context, "overlayTextColor"));
    } else if has_key(context, "customTextColor") {
        custom_text = Some(field(context, "customTextColor"));
    } else if has_key(context, "textColor") {
        named_text = Some(field(context, "textColor"));
    } else if let Some(v) = get(context, &["style", "color", "text"]) {
        custom_text = Some(v.clone());
    }
    // is_null() checks: an array_key_exists() key holding null counts as null.
    let named_text = named_text.filter(|v| *v != Value::Null);
    let custom_text = custom_text.filter(|v| *v != Value::Null);
    if let Some(named) = named_text {
        colors.css_classes.push(b"has-text-color".to_vec());
        colors
            .css_classes
            .push(cat(&[b"has-", &named.to_string_bytes(), b"-color"]));
    } else if let Some(custom) = custom_text {
        colors.css_classes.push(b"has-text-color".to_vec());
        colors
            .inline_styles
            .extend(cat(&[b"color: ", &custom.to_string_bytes(), b";"]));
    }
    let mut named_bg: Option<Value> = None;
    let mut custom_bg: Option<Value> = None;
    if is_sub_menu && has_key(context, "customOverlayBackgroundColor") {
        custom_bg = Some(field(context, "customOverlayBackgroundColor"));
    } else if is_sub_menu && has_key(context, "overlayBackgroundColor") {
        named_bg = Some(field(context, "overlayBackgroundColor"));
    } else if has_key(context, "customBackgroundColor") {
        custom_bg = Some(field(context, "customBackgroundColor"));
    } else if has_key(context, "backgroundColor") {
        named_bg = Some(field(context, "backgroundColor"));
    } else if let Some(v) = get(context, &["style", "color", "background"]) {
        custom_bg = Some(v.clone());
    }
    let named_bg = named_bg.filter(|v| *v != Value::Null);
    let custom_bg = custom_bg.filter(|v| *v != Value::Null);
    if let Some(named) = named_bg {
        colors.css_classes.push(b"has-background".to_vec());
        colors.css_classes.push(cat(&[
            b"has-",
            &named.to_string_bytes(),
            b"-background-color",
        ]));
    } else if let Some(custom) = custom_bg {
        colors.css_classes.push(b"has-background".to_vec());
        colors.inline_styles.extend(cat(&[
            b"background-color: ",
            &custom.to_string_bytes(),
            b";",
        ]));
    }
    colors
}

// ---- gallery.php --------------------------------------------------------------

/// `block_core_gallery_get_column_gap_value( $gap, $fallback_gap )`
pub fn block_core_gallery_get_column_gap_value(gap: &Value, fallback_gap: &Value) -> Value {
    let mut gap = gap.clone();
    if let Value::Array(a) = &gap {
        gap = a
            .get(&key("left"))
            .filter(|v| **v != Value::Null)
            .cloned()
            .unwrap_or_else(|| fallback_gap.clone());
    }
    let mut gap_string: Option<Vec<u8>> = match &gap {
        Value::String(b) => Some(b.clone()),
        _ => Some(Vec::new()),
    };
    // $gap && preg_match( '%[\\\(&=}]|/\*%', $gap ) ? null : $gap
    if let Some(g) = &gap_string
        && !g.is_empty()
        && g.as_slice() != b"0"
        && (g
            .iter()
            .any(|b| matches!(b, b'\\' | b'(' | b'&' | b'=' | b'}'))
            || g.windows(2).any(|w| w == b"/*"))
    {
        gap_string = None;
    }
    if let Some(g) = &gap_string {
        let needle = b"var:preset|spacing|";
        if g.windows(needle.len()).any(|w| w == needle) {
            let at = g.iter().rposition(|b| *b == b'|').map_or(0, |i| i + 1);
            let slug = _wp_to_kebab_case(&g[at..]).unwrap_or_default();
            gap_string = Some(cat(&[b"var(--wp--preset--spacing--", &slug, b")"]));
        }
    }
    let column = match gap_string {
        Some(g) if !g.is_empty() => Value::String(g),
        _ => fallback_gap.clone(),
    };
    if column == s("0") { s("0px") } else { column }
}

/// `block_core_gallery_data_id_backcompatibility( $parsed_block )`
pub fn block_core_gallery_data_id_backcompatibility<C: EscapeContext>(
    ctx: &mut C,
    parsed_block: &Value,
) -> Value {
    if field(parsed_block, "blockName") != s("core/gallery") {
        return parsed_block.clone();
    }
    let Value::Array(block) = parsed_block else {
        return parsed_block.clone();
    };
    let mut block = block.clone();
    let Some(Value::Array(inner)) = block.get(&key("innerBlocks")).cloned() else {
        return Value::Array(block);
    };
    let mut inner = inner;
    let keys: Vec<Key> = inner.iter().map(|(k, _)| k.clone()).collect();
    for k in keys {
        let Some(inner_block) = inner.get(&k).cloned() else {
            continue;
        };
        if field(&inner_block, "blockName") != s("core/image") {
            continue;
        }
        if get(&inner_block, &["attrs", "data-id"]).is_none()
            && let Some(id) = get(&inner_block, &["attrs", "id"])
        {
            let escaped = esc(ctx, id);
            let Value::Array(mut updated) = inner_block.clone() else {
                continue;
            };
            let mut attrs = match updated.get(&key("attrs")) {
                Some(Value::Array(a)) => a.clone(),
                _ => PhpArray::new(),
            };
            attrs.insert(key("data-id"), Value::String(escaped));
            updated.insert(key("attrs"), Value::Array(attrs));
            inner.insert(k.clone(), Value::Array(updated));
        }
    }
    block.insert(key("innerBlocks"), Value::Array(inner));
    Value::Array(block)
}

// ---- page-list.php --------------------------------------------------------------

/// `block_core_page_list_get_submenu_visibility( $context )`
pub fn block_core_page_list_get_submenu_visibility(context: &Value) -> Value {
    let deprecated = get(context, &["openSubmenusOnClick"]);
    if let Some(v) = deprecated {
        return s(if php_empty(v) { "hover" } else { "click" });
    }
    get(context, &["submenuVisibility"])
        .cloned()
        .unwrap_or_else(|| s("hover"))
}

/// `block_core_page_list_nest_pages( $current_level, $children )`: `Null` for `return;`.
pub fn block_core_page_list_nest_pages(current_level: &Value, children: &Value) -> Value {
    if php_empty(current_level) {
        return Value::Null;
    }
    let Value::Array(level) = current_level else {
        return Value::Null;
    };
    let mut level = level.clone();
    let keys: Vec<Key> = level.iter().map(|(k, _)| k.clone()).collect();
    for k in keys {
        let child = match children {
            Value::Array(c) => c.get(&k).filter(|v| **v != Value::Null).cloned(),
            _ => None,
        };
        if let Some(child) = child
            && let Some(Value::Array(current)) = level.get(&k).cloned()
        {
            let mut current = current;
            current.insert(
                key("children"),
                block_core_page_list_nest_pages(&child, children),
            );
            level.insert(k, Value::Array(current));
        }
    }
    Value::Array(level)
}

// ---- latest-posts / latest-comments / post-template / navigation ------------------

/// `block_core_latest_posts_migrate_categories( $block )`
pub fn block_core_latest_posts_migrate_categories(block: &Value) -> Value {
    let Value::Array(parsed) = block else {
        return block.clone();
    };
    if field(block, "blockName") != s("core/latest-posts") {
        return block.clone();
    }
    let categories = get(block, &["attrs", "categories"]);
    if let Some(Value::String(cats)) = categories
        && !php_empty(&Value::String(cats.clone()))
    {
        let id = wprs_php::functions::absint(&Value::String(cats.clone()));
        let mut item = PhpArray::new();
        item.insert(key("id"), id);
        let mut list = PhpArray::new();
        list.insert(Key::Int(0), Value::Array(item));
        let mut out = parsed.clone();
        let mut attrs = match out.get(&key("attrs")) {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };
        attrs.insert(key("categories"), Value::Array(list));
        out.insert(key("attrs"), Value::Array(attrs));
        return Value::Array(out);
    }
    block.clone()
}

/// `block_core_latest_posts_get_excerpt_length()`: the `$block_core_latest_posts_excerpt_length` global.
pub fn block_core_latest_posts_get_excerpt_length(global: &Value) -> Value {
    global.clone()
}

fn rawurldecode(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        if input[i] == b'%'
            && input.get(i + 1).is_some_and(u8::is_ascii_hexdigit)
            && input.get(i + 2).is_some_and(u8::is_ascii_hexdigit)
        {
            let hex = std::str::from_utf8(&input[i + 1..i + 3]).expect("hex");
            out.push(u8::from_str_radix(hex, 16).expect("hex"));
            i += 3;
        } else {
            out.push(input[i]);
            i += 1;
        }
    }
    out
}

/// `block_core_navigation_link_maybe_urldecode( $url )`
pub fn block_core_navigation_link_maybe_urldecode<C: HookContext>(
    ctx: &mut C,
    url: &[u8],
) -> Vec<u8> {
    let query = match wprs_formatting::url_parse::php_parse_url(url) {
        Value::Array(parts) => parts.get(&key("query")).cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    };
    let params = wprs_formatting::query_arg::wp_parse_args(ctx, &query, &Value::Null);
    let mut encoded = false;
    for (_, param) in params.iter() {
        let Value::String(p) = param else {
            continue;
        };
        if p.is_empty() || p.as_slice() == b"0" {
            continue;
        }
        if rawurldecode(p) != *p {
            encoded = true;
            break;
        }
    }
    if encoded {
        rawurldecode(url)
    } else {
        url.to_vec()
    }
}

/// `block_core_navigation_submenu_get_submenu_visibility( $context )`
pub fn block_core_navigation_submenu_get_submenu_visibility(context: &Value) -> Value {
    block_core_page_list_get_submenu_visibility(context)
}

/// `block_core_shared_navigation_render_submenu_icon()`
pub fn block_core_shared_navigation_render_submenu_icon() -> Vec<u8> {
    b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"12\" height=\"12\" viewBox=\"0 0 12 12\" fill=\"none\" aria-hidden=\"true\" focusable=\"false\"><path d=\"M1.50002 4L6.00002 8L10.5 4\" stroke-width=\"1.5\"></path></svg>".to_vec()
}

/// The `_deprecated_function()` notice of the 7.0.0 submenu icon wrappers: (function, version, replacement).
pub fn block_core_submenu_icon_deprecation(function: &str) -> (String, &'static str, &'static str) {
    (
        function.to_string(),
        "7.0.0",
        "block_core_shared_navigation_render_submenu_icon()",
    )
}

/// `wp_latest_comments_draft_or_post_title( $post = 0 )` over the post's `get_the_title()`.
pub fn wp_latest_comments_draft_or_post_title(title: &Value) -> Value {
    if php_empty(title) {
        s("(no title)")
    } else {
        title.clone()
    }
}

fn inner_blocks(block: &Value) -> Vec<Value> {
    match field(block, "innerBlocks") {
        Value::Array(a) => a.iter().map(|(_, v)| v.clone()).collect(),
        _ => Vec::new(),
    }
}

/// `block_core_post_template_uses_featured_image( $inner_blocks )` over parsed blocks.
pub fn block_core_post_template_uses_featured_image(blocks: &[Value]) -> bool {
    for block in blocks {
        let name = field(block, "blockName");
        if name == s("core/post-featured-image") {
            return true;
        }
        if name == s("core/cover") && not_empty(block, &["attrs", "useFeaturedImage"]) {
            return true;
        }
        let inner = inner_blocks(block);
        if !inner.is_empty() && block_core_post_template_uses_featured_image(&inner) {
            return true;
        }
    }
    false
}

/// `block_core_navigation_get_post_ids( $inner_blocks )`: `array_unique( array_merge( ...$post_ids ) )`
/// keeps the keys of the first occurrences.
pub fn block_core_navigation_get_post_ids(blocks: &[Value]) -> PhpArray {
    let mut merged: Vec<Value> = Vec::new();
    for block in blocks {
        merged.extend(block_core_navigation_from_block_get_post_ids(block));
    }
    let mut seen: Vec<Vec<u8>> = Vec::new();
    let mut out = PhpArray::new();
    for (i, v) in merged.into_iter().enumerate() {
        let k = v.to_string_bytes();
        if !seen.contains(&k) {
            seen.push(k);
            out.insert(Key::Int(i as i64), v);
        }
    }
    out
}

/// `block_core_navigation_from_block_get_post_ids( $block )`
pub fn block_core_navigation_from_block_get_post_ids(block: &Value) -> Vec<Value> {
    let inner = inner_blocks(block);
    let mut ids: Vec<Value> = if inner.is_empty() {
        Vec::new()
    } else {
        block_core_navigation_get_post_ids(&inner)
            .iter()
            .map(|(_, v)| v.clone())
            .collect()
    };
    let name = field(block, "blockName");
    if (name == s("core/navigation-link") || name == s("core/navigation-submenu"))
        && get(block, &["attrs", "kind"]).is_some_and(|k| *k == s("post-type"))
        && let Some(id) = get(block, &["attrs", "id"])
    {
        ids.push(id.clone());
    }
    ids
}

// ---- post-time-to-read / heading / tabs / gallery -------------------------------------

fn preg_replace_all(pattern: &str, replacement: &[u8], subject: &[u8]) -> Vec<u8> {
    wprs_php::pcre::preg_replace(pattern.as_bytes(), replacement, subject, None)
        .map(|(out, _)| out)
        .unwrap_or_else(|_| subject.to_vec())
}

/// `block_core_post_time_to_read_word_count( $text, $type )`
pub fn block_core_post_time_to_read_word_count(text: &[u8], kind: &[u8]) -> i64 {
    let trimmed = wprs_formatting::protocols::trim(text);
    if trimmed.is_empty() {
        return 0;
    }
    let kind: &str = match kind {
        b"characters_excluding_spaces" => "characters_excluding_spaces",
        b"characters_including_spaces" => "characters_including_spaces",
        _ => "words",
    };
    let mut text = text.to_vec();
    text.push(b'\n');
    let text = preg_replace_all(r"/<\/?[a-z][^>]*?>/i", b"\n", &text);
    let text = preg_replace_all(r"/<!--[\s\S]*?-->/", b"", &text);
    let text = preg_replace_all(r"/&nbsp;|&#160;/i", b" ", &text);
    let text = if kind == "words" {
        let t = preg_replace_all(r"/&\S+?;/", b"", &text);
        let t = preg_replace_all("/--|\\x{2014}/u", b" ", &t);
        preg_replace_all(
            "/[\\x{0021}-\\x{0040}\\x{005B}-\\x{0060}\\x{007B}-\\x{007E}\\x{0080}-\\x{00BF}\\x{00D7}\\x{00F7}\\x{2000}-\\x{2BFF}\\x{2E00}-\\x{2E7F}]/u",
            b"",
            &t,
        )
    } else {
        let t = preg_replace_all(r"/&\S+?;/", b"a", &text);
        preg_replace_all("/[\\x{010000}-\\x{10FFFF}]/u", b"a", &t)
    };
    let pattern = match kind {
        "words" => r"/\S\s+/u",
        "characters_excluding_spaces" => r"/\S/u",
        _ => "/[^\\f\\n\\r\\t\\x0b\\x{00AD}\\x{2028}\\x{2029}]/u",
    };
    wprs_php::pcre::preg_match_all(pattern.as_bytes(), &text).map_or(0, |m| m.len() as i64)
}

/// `block_core_heading_render( $attributes, $content )`
pub fn block_core_heading_render(content: &[u8]) -> Vec<u8> {
    if content.is_empty() || content == b"0" {
        return content.to_vec();
    }
    let mut p = wprs_html::tag_processor::TagProcessor::new(content.to_vec());
    while p.next_tag(None) {
        let tag = p.get_tag().unwrap_or_default();
        if [b"H1", b"H2", b"H3", b"H4", b"H5", b"H6"]
            .iter()
            .any(|h| tag == h.as_slice())
        {
            p.add_class(b"wp-block-heading");
            break;
        }
    }
    p.get_updated_html()
}

/// `block_core_tabs_generate_tabs_list( array $innerblocks = array(), string $tabs_id = '' )`
pub fn block_core_tabs_generate_tabs_list<C: EscapeContext>(
    ctx: &mut C,
    innerblocks: &[Value],
    tabs_id: &[u8],
) -> Vec<Vec<u8>> {
    let mut list = Vec::new();
    for inner in innerblocks {
        if field(inner, "blockName") != s("core/tab-panels") {
            continue;
        }
        let mut index = 0usize;
        for tab in inner_blocks(inner) {
            if field(&tab, "blockName") != s("core/tab-panel") {
                continue;
            }
            let anchor = get(&tab, &["attrs", "anchor"])
                .filter(|v| !php_empty(v))
                .cloned();
            let tab_id = match anchor {
                Some(a) => a,
                None if !tabs_id.is_empty() && tabs_id != b"0" => {
                    Value::String(cat(&[tabs_id, b"-tab-", index.to_string().as_bytes()]))
                }
                None => Value::String(format!("tab-{index}").into_bytes()),
            };
            list.push(esc(ctx, &tab_id));
            index += 1;
        }
        break;
    }
    list
}

/// `block_core_tabs_provide_context( array $context, array $parsed_block )`; `unique_id` is the
/// next `wp_unique_id( 'tabs_' )`.
pub fn block_core_tabs_provide_context<C: EscapeContext>(
    ctx: &mut C,
    context: &Value,
    parsed_block: &Value,
    unique_id: impl FnOnce() -> Vec<u8>,
) -> Value {
    if field(parsed_block, "blockName") != s("core/tabs") {
        return context.clone();
    }
    let tabs_id = match get(parsed_block, &["attrs", "anchor"]) {
        Some(a) => a.clone(),
        None => Value::String(unique_id()),
    };
    let inner = inner_blocks(parsed_block);
    let list = block_core_tabs_generate_tabs_list(ctx, &inner, &tabs_id.to_string_bytes());
    let mut out = match context {
        Value::Array(a) => a.clone(),
        _ => PhpArray::new(),
    };
    let mut tabs_list = PhpArray::new();
    for (i, v) in list.into_iter().enumerate() {
        tabs_list.insert(Key::Int(i as i64), Value::String(v));
    }
    out.insert(key("core/tabs-list"), Value::Array(tabs_list));
    out.insert(key("core/tabs-id"), tabs_id);
    Value::Array(out)
}

/// `block_core_tab_panel_render( array $attributes, string $content, WP_Block $block )` over the
/// `static $tab_counters`.
pub fn block_core_tab_panel_render(
    content: &[u8],
    tabs_id: &[u8],
    counters: &mut Vec<(Vec<u8>, i64)>,
) -> Vec<u8> {
    let at = match counters.iter().position(|(k, _)| k == tabs_id) {
        Some(at) => at,
        None => {
            counters.push((tabs_id.to_vec(), 0));
            counters.len() - 1
        }
    };
    let tab_index = counters[at].1;
    counters[at].1 += 1;
    let mut p = wprs_html::tag_processor::TagProcessor::new(content.to_vec());
    p.next_tag(Some(&wprs_html::tag_processor::Query {
        class_name: Some(b"wp-block-tab-panel".to_vec()),
        ..Default::default()
    }));
    let mut tab_id = match p.get_attribute(b"id") {
        Some(wprs_html::tag_processor::Attribute::Value(v)) => v,
        Some(wprs_html::tag_processor::Attribute::True) => b"1".to_vec(),
        None => Vec::new(),
    };
    if tab_id.is_empty() || tab_id == b"0" {
        tab_id = if !tabs_id.is_empty() && tabs_id != b"0" {
            cat(&[tabs_id, b"-tab-", tab_index.to_string().as_bytes()])
        } else {
            format!("tab-{tab_index}").into_bytes()
        };
        p.set_attribute(
            b"id",
            wprs_html::tag_processor::AttributeValue::Text(tab_id.clone()),
        );
    }
    p.set_attribute(
        b"aria-labelledby",
        wprs_html::tag_processor::AttributeValue::Text(cat(&[b"tab__", &tab_id])),
    );
    p.set_attribute(
        b"data-wp-bind--hidden",
        wprs_html::tag_processor::AttributeValue::Text(b"!state.isActiveTab".to_vec()),
    );
    p.get_updated_html()
}

// ---- WP_Classic_To_Block_Menu_Converter / navigation fallback blocks -----------------------

/// `WP_Classic_To_Block_Menu_Converter::group_by_parent_id( $menu_items )`: parent id => items.
pub fn classic_menu_group_by_parent_id(menu_items: &[Value]) -> PhpArray {
    let mut grouped = PhpArray::new();
    for item in menu_items {
        let parent = field(item, "menu_item_parent");
        let k = match &parent {
            Value::Int(i) => Key::Int(*i),
            Value::Bool(b) => Key::Int(i64::from(*b)),
            Value::Null => Key::from_bytes(Vec::new()),
            other => Key::from_bytes(other.to_string_bytes()),
        };
        let mut list = match grouped.get(&k) {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };
        let next = list.iter().count() as i64;
        list.insert(Key::Int(next), item.clone());
        grouped.insert(k, Value::Array(list));
    }
    grouped
}

/// `WP_Classic_To_Block_Menu_Converter::to_blocks( $menu_items, $menu_items_by_parent_id )`; the
/// `$block['innerContent']` entries come from `serialize_block` through `serialize_inner`.
pub fn classic_menu_to_blocks(
    menu_items: &[Value],
    by_parent: &PhpArray,
    serialize_inner: &mut impl FnMut(&Value) -> Vec<u8>,
) -> Vec<Value> {
    let mut blocks = Vec::new();
    for item in menu_items {
        let classes = field(item, "classes");
        let class_name = if php_empty(&classes) {
            Value::Null
        } else {
            match &classes {
                Value::Array(a) => Value::String(
                    a.iter()
                        .map(|(_, v)| v.to_string_bytes())
                        .collect::<Vec<_>>()
                        .join(&b' '),
                ),
                other => Value::String(other.to_string_bytes()),
            }
        };
        let object = field(item, "object");
        let object_id = field(item, "object_id");
        let id = if object_id != Value::Null && object != s("custom") {
            object_id
        } else {
            Value::Null
        };
        let target = field(item, "target");
        let opens = target != Value::Null && target == s("_blank");
        let xfn = field(item, "xfn");
        let rel = if xfn != Value::Null && xfn != s("") {
            xfn
        } else {
            Value::Null
        };
        let kind_value = field(item, "type");
        let kind = if kind_value != Value::Null {
            Value::String(
                kind_value
                    .to_string_bytes()
                    .iter()
                    .map(|b| if *b == b'_' { b'-' } else { *b })
                    .collect(),
            )
        } else {
            s("custom")
        };
        let item_id = field(item, "ID");
        let child_key = match &item_id {
            Value::Int(i) => Key::Int(*i),
            other => Key::from_bytes(other.to_string_bytes()),
        };
        let children = by_parent.get(&child_key).filter(|v| **v != Value::Null);
        let mut attrs = PhpArray::new();
        attrs.insert(key("className"), class_name);
        attrs.insert(key("description"), field(item, "description"));
        attrs.insert(key("id"), id);
        attrs.insert(key("kind"), kind);
        attrs.insert(key("label"), field(item, "title"));
        attrs.insert(key("opensInNewTab"), Value::Bool(opens));
        attrs.insert(key("rel"), rel);
        attrs.insert(key("title"), field(item, "attr_title"));
        attrs.insert(key("type"), object);
        attrs.insert(key("url"), field(item, "url"));
        let mut block = PhpArray::new();
        block.insert(
            key("blockName"),
            s(if children.is_some() {
                "core/navigation-submenu"
            } else {
                "core/navigation-link"
            }),
        );
        block.insert(key("attrs"), Value::Array(attrs));
        let inner: Vec<Value> = match children {
            Some(Value::Array(list)) => {
                let kids: Vec<Value> = list.iter().map(|(_, v)| v.clone()).collect();
                classic_menu_to_blocks(&kids, by_parent, serialize_inner)
            }
            _ => Vec::new(),
        };
        let mut inner_list = PhpArray::new();
        let mut content = PhpArray::new();
        for (i, b) in inner.iter().enumerate() {
            inner_list.insert(Key::Int(i as i64), b.clone());
            content.insert(Key::Int(i as i64), Value::String(serialize_inner(b)));
        }
        block.insert(key("innerBlocks"), Value::Array(inner_list));
        block.insert(key("innerContent"), Value::Array(content));
        blocks.push(Value::Array(block));
    }
    blocks
}

/// The `_deprecated_function()` notice of `block_core_navigation_parse_blocks_from_menu_items()`.
pub fn block_core_navigation_parse_blocks_from_menu_items_deprecation()
-> (&'static str, &'static str, &'static str) {
    (
        "block_core_navigation_parse_blocks_from_menu_items",
        "6.3.0",
        "WP_Navigation_Fallback::parse_blocks_from_menu_items",
    )
}
