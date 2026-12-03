//! Navigation page-list fallback and default responsive overlay markup.
use crate::blocks::{attribute, boolean, escaped, string, wrap, wrapper_attributes};
use crate::{ThemeContext, ThemeError};
use wprs_blocks::Block;
use wprs_feeds::content;
use wprs_html::tag_processor::TagProcessor;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::wp_query::{WpQuery, post_id};

fn unsupported<T>(part: &str) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

fn php_json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '/' => out.push_str("\\/"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c if c.is_ascii() => out.push(c),
            c => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out.push('"');
    out
}

#[derive(Debug, PartialEq, Eq)]
enum ParentPageFilter {
    /// `0 === $parent_page_id` (default or explicit integer 0): top-level pages.
    TopLevel,
    /// `0 !== $parent_page_id` mapping to a positive integer key in `$pages_with_children`.
    Subtree(i64),
    /// `0 !== $parent_page_id` that cannot exist in `$pages_with_children`.
    Empty,
}

/// `rest_is_integer()` (`wp-includes/rest-api.php`): accepts ints, integral
/// floats, canonical integer strings (with optional ASCII whitespace/sign),
/// and numeric strings whose float value equals its floor.
fn rest_is_integer(value: &Value) -> bool {
    match value {
        Value::Int(_) => true,
        Value::Float(f) => f.is_finite() && f.floor() == *f,
        Value::String(bytes) => {
            let is_pcre_ws = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0b' | b'\x0c');
            let start = bytes
                .iter()
                .position(|b| !is_pcre_ws(b))
                .unwrap_or(bytes.len());
            let end = bytes
                .iter()
                .rposition(|b| !is_pcre_ws(b))
                .map_or(start, |i| i + 1);
            let trimmed = &bytes[start..end];
            let digits = trimmed
                .strip_prefix(b"+")
                .or_else(|| trimmed.strip_prefix(b"-"))
                .unwrap_or(trimmed);
            if !digits.is_empty() && digits.iter().all(u8::is_ascii_digit) {
                return true;
            }
            match value.numeric_value() {
                Some(Value::Int(_)) => true,
                Some(Value::Float(f)) => f.is_finite() && f.floor() == f,
                _ => false,
            }
        }
        _ => false,
    }
}

/// `parentPageID` after `WP_Block_Type::prepare_attributes_for_render()`:
/// schema `{"type": "integer", "default": 0}` validates via `rest_is_integer()`
/// without coercing, reverting invalid/missing values to integer `0`.
fn parse_parent_page_id(value: Option<&Value>) -> ParentPageFilter {
    let Some(value) = value.filter(|v| rest_is_integer(v)) else {
        return ParentPageFilter::TopLevel;
    };
    match value {
        Value::Int(0) => ParentPageFilter::TopLevel,
        Value::Int(id) => {
            if *id > 0 {
                ParentPageFilter::Subtree(*id)
            } else {
                ParentPageFilter::Empty
            }
        }
        Value::String(s) => match Key::from_bytes(s.clone()) {
            Key::Int(id) if id > 0 => ParentPageFilter::Subtree(id),
            _ => ParentPageFilter::Empty,
        },
        Value::Float(f) => {
            if *f >= 1.0 && *f <= i64::MAX as f64 {
                ParentPageFilter::Subtree(*f as i64)
            } else {
                ParentPageFilter::Empty
            }
        }
        _ => ParentPageFilter::TopLevel,
    }
}

/// Per-request static state of `WP_Navigation_Block_Renderer::$has_submenus`.
#[derive(Debug, Default)]
struct NavigationState {
    has_submenus: bool,
}

fn scalar_bytes(value: &Value, label: &str) -> Result<Vec<u8>, ThemeError> {
    match value {
        Value::String(s) => Ok(s.clone()),
        Value::Null | Value::Bool(false) => Ok(Vec::new()),
        Value::Bool(true) => Ok(b"1".to_vec()),
        Value::Int(n) => Ok(n.to_string().into_bytes()),
        Value::Float(_) => crate::style_engine::php_string(value),
        _ => unsupported(label),
    }
}

/// The text and background halves of block_core_navigation_build_css_colors(
/// $attributes ): `css_classes` and `inline_styles`. The overlay halves are
/// built by the responsive container.
fn navigation_css_colors(block: &Block) -> Result<(Vec<Vec<u8>>, Vec<u8>), ThemeError> {
    let mut classes = Vec::new();
    let mut inline = Vec::new();
    for (named_key, custom_key, has_class, suffix, property) in [
        (
            "textColor",
            "customTextColor",
            "has-text-color",
            "-color",
            "color",
        ),
        (
            "backgroundColor",
            "customBackgroundColor",
            "has-background",
            "-background-color",
            "background-color",
        ),
    ] {
        let named = attribute(block, &[named_key]);
        let custom = attribute(block, &[custom_key]);
        if named.is_some() || custom.is_some() {
            classes.push(has_class.as_bytes().to_vec());
        }
        if let Some(color) = named {
            classes.push(
                [
                    b"has-".as_slice(),
                    &scalar_bytes(color, "non-scalar navigation color")?,
                    suffix.as_bytes(),
                ]
                .concat(),
            );
        } else if let Some(color) = custom {
            inline.extend(
                [
                    property.as_bytes(),
                    b": ",
                    &scalar_bytes(color, "non-scalar navigation color")?,
                    b";",
                ]
                .concat(),
            );
        }
    }
    Ok((classes, inline))
}

/// block_core_navigation_build_css_font_sizes( $attributes ).
fn navigation_css_font_sizes(block: &Block) -> Result<(Vec<Vec<u8>>, Vec<u8>), ThemeError> {
    let mut classes = Vec::new();
    let mut inline = Vec::new();
    if let Some(size) = attribute(block, &["fontSize"]) {
        classes.push(
            [
                b"has-".as_slice(),
                &scalar_bytes(size, "non-scalar navigation fontSize")?,
                b"-font-size",
            ]
            .concat(),
        );
    } else if let Some(size) = attribute(block, &["customFontSize"]) {
        inline.extend(
            [
                b"font-size: ".as_slice(),
                &scalar_bytes(size, "non-scalar navigation customFontSize")?,
                b"px;",
            ]
            .concat(),
        );
    }
    Ok((classes, inline))
}

/// The overlay halves of block_core_navigation_build_css_colors(
/// $attributes ): `overlay_css_classes` and `overlay_inline_styles`.
fn overlay_css_colors(block: &Block) -> Result<(Vec<Vec<u8>>, Vec<u8>), ThemeError> {
    let mut classes = Vec::new();
    let mut inline = Vec::new();
    for (named_key, custom_key, has_class, suffix, property) in [
        (
            "overlayTextColor",
            "customOverlayTextColor",
            "has-text-color",
            "-color",
            "color",
        ),
        (
            "overlayBackgroundColor",
            "customOverlayBackgroundColor",
            "has-background",
            "-background-color",
            "background-color",
        ),
    ] {
        let named = attribute(block, &[named_key]);
        let custom = attribute(block, &[custom_key]);
        if named.is_some() || custom.is_some() {
            classes.push(has_class.as_bytes().to_vec());
        }
        if let Some(color) = named {
            classes.push(
                [
                    b"has-".as_slice(),
                    &scalar_bytes(color, "non-scalar navigation overlay color")?,
                    suffix.as_bytes(),
                ]
                .concat(),
            );
        } else if let Some(color) = custom {
            inline.extend(
                [
                    property.as_bytes(),
                    b": ",
                    &scalar_bytes(color, "non-scalar navigation overlay color")?,
                    b";",
                ]
                .concat(),
            );
        }
    }
    Ok((classes, inline))
}

struct PageListColors {
    css_classes: Vec<u8>,
    inline_styles: Vec<u8>,
    overlay_css_classes: Vec<u8>,
    overlay_inline_styles: Vec<u8>,
}

/// block_core_page_list_build_css_colors( $attributes, $block->context ).
fn build_css_colors<C: ThemeContext>(ctx: &mut C) -> Result<PageListColors, ThemeError> {
    let context = |ctx: &mut C, name: &str| crate::navigation_items::context(ctx, name);
    let style_color = |ctx: &mut C, key: &str| -> Option<Value> {
        let Value::Array(style) = context(ctx, "style")? else {
            return None;
        };
        let value = wprs_blocks::registry::array_get(&style, &["color", key])?;
        (!matches!(value, Value::Null)).then(|| value.clone())
    };
    let kebab_value = |value: &Value| -> Result<Vec<u8>, ThemeError> {
        match value {
            Value::String(s) => {
                Ok(crate::stylesheet::kebab(&String::from_utf8_lossy(s))?.into_bytes())
            }
            Value::Null => Ok(Vec::new()),
            Value::Int(n) => Ok(crate::stylesheet::kebab(&n.to_string())?.into_bytes()),
            Value::Bool(b) => Ok(if *b { b"1".to_vec() } else { Vec::new() }),
            _ => unsupported("non-scalar page-list context color"),
        }
    };
    let inline_value = |value: &Value| -> Result<Vec<u8>, ThemeError> {
        match value {
            Value::String(s) => Ok(s.clone()),
            Value::Null => Ok(Vec::new()),
            Value::Int(n) => Ok(n.to_string().into_bytes()),
            Value::Bool(b) => Ok(if *b { b"1".to_vec() } else { Vec::new() }),
            _ => unsupported("non-scalar page-list inline color"),
        }
    };

    let mut css_classes = Vec::new();
    let mut inline_styles = Vec::new();
    let mut overlay_css_classes = Vec::new();
    let mut overlay_inline_styles = Vec::new();

    // Text color.
    let named_text = context(ctx, "textColor");
    let picked_text = context(ctx, "customTextColor");
    let custom_text = style_color(ctx, "text");
    if named_text.is_some() || picked_text.is_some() || custom_text.is_some() {
        css_classes.push(b"has-text-color".to_vec());
    }
    if let Some(color) = &named_text {
        css_classes.push([b"has-".as_slice(), &kebab_value(color)?, b"-color"].concat());
    } else if let Some(color) = &picked_text {
        inline_styles.extend([b"color: ".as_slice(), &inline_value(color)?, b";"].concat());
    } else if let Some(color) = &custom_text {
        inline_styles.extend([b"color: ".as_slice(), &inline_value(color)?, b";"].concat());
    }

    // Background color.
    let named_bg = context(ctx, "backgroundColor");
    let picked_bg = context(ctx, "customBackgroundColor");
    let custom_bg = style_color(ctx, "background");
    if named_bg.is_some() || picked_bg.is_some() || custom_bg.is_some() {
        css_classes.push(b"has-background".to_vec());
    }
    if let Some(color) = &named_bg {
        css_classes.push(
            [
                b"has-".as_slice(),
                &kebab_value(color)?,
                b"-background-color",
            ]
            .concat(),
        );
    } else if let Some(color) = &picked_bg {
        inline_styles.extend(
            [
                b"background-color: ".as_slice(),
                &inline_value(color)?,
                b";",
            ]
            .concat(),
        );
    } else if let Some(color) = &custom_bg {
        inline_styles.extend(
            [
                b"background-color: ".as_slice(),
                &inline_value(color)?,
                b";",
            ]
            .concat(),
        );
    }

    // Overlay text color.
    let named_overlay_text = context(ctx, "overlayTextColor");
    let picked_overlay_text = context(ctx, "customOverlayTextColor");
    if named_overlay_text.is_some() || picked_overlay_text.is_some() {
        overlay_css_classes.push(b"has-text-color".to_vec());
    }
    if let Some(color) = &named_overlay_text {
        overlay_css_classes.push([b"has-".as_slice(), &kebab_value(color)?, b"-color"].concat());
    } else if let Some(color) = &picked_overlay_text {
        overlay_inline_styles.extend([b"color: ".as_slice(), &inline_value(color)?, b";"].concat());
    }

    // Overlay background color.
    let named_overlay_bg = context(ctx, "overlayBackgroundColor");
    let picked_overlay_bg = context(ctx, "customOverlayBackgroundColor");
    if named_overlay_bg.is_some() || picked_overlay_bg.is_some() {
        overlay_css_classes.push(b"has-background".to_vec());
    }
    if let Some(color) = &named_overlay_bg {
        overlay_css_classes.push(
            [
                b"has-".as_slice(),
                &kebab_value(color)?,
                b"-background-color",
            ]
            .concat(),
        );
    } else if let Some(color) = &picked_overlay_bg {
        overlay_inline_styles.extend(
            [
                b"background-color: ".as_slice(),
                &inline_value(color)?,
                b";",
            ]
            .concat(),
        );
    }

    Ok(PageListColors {
        css_classes: wprs_php::functions::trim_default(&css_classes.join(&b' ')).to_vec(),
        inline_styles,
        overlay_css_classes: wprs_php::functions::trim_default(&overlay_css_classes.join(&b' '))
            .to_vec(),
        overlay_inline_styles,
    })
}

pub fn page_list<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<Vec<u8>, ThemeError> {
    if ctx.hooks().has("get_pages", None, None).to_bool()
        || ctx
            .hooks()
            .has("get_pages_query_args", None, None)
            .to_bool()
    {
        return unsupported("filtered get_pages page-list");
    }
    let parent_filter = parse_parent_page_id(attribute(block, &["parentPageID"]));
    let is_nested =
        crate::navigation_items::context(ctx, "core/isInsideSubmenu").is_some_and(|v| v.to_bool());
    let mut args = PhpArray::new();
    for (name, value) in [
        ("post_type", Value::String(b"page".to_vec())),
        ("post_status", Value::String(b"publish".to_vec())),
        ("posts_per_page", Value::Int(-1)),
        ("orderby", Value::String(b"menu_order title".to_vec())),
        ("order", Value::String(b"ASC".to_vec())),
        ("no_found_rows", Value::Bool(true)),
        ("update_post_meta_cache", Value::Bool(false)),
    ] {
        args.insert(Key::from_bytes(name.as_bytes().to_vec()), value);
    }
    let mut query = WpQuery::default();
    query.query(ctx, args)?;
    if query.posts.is_empty() {
        return Ok(Vec::new());
    }
    let main = ctx.theme_state().main.clone().unwrap_or_default();
    // get_queried_object_id().
    let (_, active_id) = wprs_query::wp_query::get_queried_object(ctx, &main)?;
    let front_page = wprs_options::get(ctx, "page_on_front", None)?.to_int();
    // $is_navigation_child = array_key_exists( 'showSubmenuIcon', $block->context ).
    let inside_navigation = crate::navigation_items::context(ctx, "showSubmenuIcon").is_some();
    // $submenu_visibility (hover outside a navigation) and $show_submenu_icons
    // (the showSubmenuIcon context, else false).
    let visibility = if inside_navigation {
        crate::navigation_items::submenu_visibility(
            crate::navigation_items::context(ctx, "openSubmenusOnClick").as_ref(),
            crate::navigation_items::context(ctx, "submenuVisibility").as_ref(),
        )
    } else {
        b"hover".to_vec()
    };
    let show_icons = inside_navigation
        && crate::navigation_items::context(ctx, "showSubmenuIcon").is_some_and(|v| v.to_bool());
    let colors = build_css_colors(ctx)?;
    // get_pages() hierarchical: only pages reachable from a top-level page.
    let parent_of =
        |post: &wprs_query::Row| Value::String(content::field(post, "post_parent")).to_int();
    let mut items = Vec::with_capacity(query.posts.len());
    let mut parent_by_id = std::collections::HashMap::with_capacity(query.posts.len());
    for post in &query.posts {
        let mut title = content::field(post, "post_title");
        if title.is_empty() || title == b"0" {
            title = wprs_feeds::i18n::translate(ctx, "(no title)")?.into_bytes();
        }
        let link = content::get_permalink(ctx, post)?;
        let id = post_id(post);
        let parent = parent_of(post);
        parent_by_id.entry(id).or_insert(parent);
        items.push(PageItem {
            id,
            parent,
            title,
            link,
        });
    }
    let reachable = |item: &PageItem| {
        let mut parent = item.parent;
        let mut hops = 0;
        while parent != 0 && hops <= items.len() {
            match parent_by_id.get(&parent) {
                Some(&next) => parent = next,
                None => return false,
            }
            hops += 1;
        }
        parent == 0
    };
    let mut children_by_parent: std::collections::HashMap<i64, Vec<&PageItem>> =
        std::collections::HashMap::new();
    let mut active_parent: Option<i64> = None;
    for item in items.iter().filter(|i| reachable(i)) {
        if active_id != 0 && item.id == active_id {
            active_parent = Some(item.parent);
        }
        children_by_parent
            .entry(item.parent)
            .or_default()
            .push(item);
    }
    let mut ancestors: Vec<i64> = Vec::new();
    if let Some(mut parent) = active_parent {
        while parent != 0 && !ancestors.contains(&parent) && parent != active_id {
            ancestors.push(parent);
            let p = ctx.table_prefix();
            let rows = ctx.query_rows(&format!(
                "SELECT post_parent FROM {p}posts WHERE ID = {parent}"
            ))?;
            parent = rows.first().map_or(0, |r| {
                Value::String(content::field(r, "post_parent")).to_int()
            });
        }
    }
    let root_parent = match parent_filter {
        ParentPageFilter::TopLevel => 0,
        ParentPageFilter::Subtree(id) => id,
        ParentPageFilter::Empty => return Ok(Vec::new()),
    };
    let top = children_by_parent
        .get(&root_parent)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    if root_parent != 0 && top.is_empty() {
        return Ok(Vec::new());
    }
    let mut html = Vec::new();
    render_pages(
        ctx,
        &children_by_parent,
        top,
        &PageListState {
            active_id,
            ancestors: &ancestors,
            front_page,
            navigation: inside_navigation,
            is_nested,
            overlay_classes: &colors.overlay_css_classes,
            overlay_inline_styles: &colors.overlay_inline_styles,
            visibility: &visibility,
            show_icons,
        },
        0,
        &mut html,
    )?;
    let wrapper_attrs =
        wrapper_attributes(ctx, block, &colors.css_classes, &colors.inline_styles, None)?;
    if is_nested {
        Ok(html)
    } else {
        Ok(wrap("ul", &wrapper_attrs, &html))
    }
}

/// WP_Navigation_Block_Renderer::get_classes( $attributes ).
fn navigation_classes(block: &Block, is_responsive: bool) -> Result<Vec<u8>, ThemeError> {
    let (color_classes, _) = navigation_css_colors(block)?;
    let (font_classes, _) = navigation_css_font_sizes(block)?;
    let mut parts: Vec<Vec<u8>> = Vec::new();
    parts.extend(color_classes);
    parts.extend(font_classes);
    if is_responsive {
        parts.push(b"is-responsive".to_vec());
    }
    let mut layout_class = Vec::new();
    if let Some(Value::String(justify)) = attribute(block, &["layout", "justifyContent"])
        && matches!(
            justify.as_slice(),
            b"left" | b"right" | b"center" | b"space-between"
        )
    {
        layout_class.extend([b"items-justified-".as_slice(), justify].concat());
    }
    if matches!(attribute(block, &["layout", "orientation"]), Some(Value::String(value)) if value == b"vertical")
    {
        layout_class.extend(b" is-vertical");
    }
    if matches!(attribute(block, &["layout", "flexWrap"]), Some(Value::String(value)) if value == b"nowrap")
    {
        layout_class.extend(b" no-wrap");
    }
    if !layout_class.is_empty() {
        parts.push(layout_class);
    }
    if let Some(decoration) =
        attribute(block, &["style", "typography", "textDecoration"]).filter(|v| v.to_bool())
    {
        parts.push(
            [
                b"has-text-decoration-".as_slice(),
                &scalar_bytes(decoration, "non-scalar navigation textDecoration")?,
            ]
            .concat(),
        );
    }
    Ok(parts.join(&b' '))
}

/// WP_Navigation_Block_Renderer::get_styles( $attributes ).
fn navigation_styles(block: &Block) -> Result<Vec<u8>, ThemeError> {
    let (_, color_styles) = navigation_css_colors(block)?;
    let (_, font_styles) = navigation_css_font_sizes(block)?;
    let block_styles = match attribute(block, &["styles"]) {
        Some(v) if !matches!(v, Value::Null) => scalar_bytes(v, "non-scalar navigation styles")?,
        _ => Vec::new(),
    };
    Ok([block_styles, color_styles, font_styles].concat())
}

/// WP_Navigation_Block_Renderer::get_unique_navigation_name( $attributes ).
fn unique_navigation_name<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
) -> Result<Vec<u8>, ThemeError> {
    let name = navigation_name(ctx, block)?;
    let names = &mut ctx.theme_state().navigation_names;
    let count = if let Some((_, count)) = names.iter_mut().find(|(existing, _)| existing == &name) {
        *count += 1;
        *count
    } else {
        names.push((name.clone(), 1));
        1
    };
    if count > 1 {
        Ok([name, format!(" {count}").into_bytes()].concat())
    } else {
        Ok(name)
    }
}

/// WP_Navigation_Block_Renderer::render( $attributes, $content, $block ).
pub fn render_navigation<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
) -> Result<Vec<u8>, ThemeError> {
    // Migrate deprecated rgbTextColor / rgbBackgroundColor to custom colors.
    let needs_color_migration = matches!(
        &block.attrs,
        Value::Array(attrs)
            if attrs.get_bytes(b"rgbTextColor").is_some()
                || attrs.get_bytes(b"rgbBackgroundColor").is_some()
    );
    let nav: std::borrow::Cow<'_, Block> = if needs_color_migration {
        let mut owned = block.clone();
        if let Value::Array(attrs) = &mut owned.attrs {
            let rgb_text = attrs
                .get_bytes(b"rgbTextColor")
                .filter(|v| !matches!(v, Value::Null))
                .cloned();
            let text_empty = attrs.get_bytes(b"textColor").is_none_or(|v| !v.to_bool());
            if let Some(color) = rgb_text
                && text_empty
            {
                attrs.insert(Key::from_bytes(b"customTextColor".to_vec()), color);
            }
            let rgb_bg = attrs
                .get_bytes(b"rgbBackgroundColor")
                .filter(|v| !matches!(v, Value::Null))
                .cloned();
            let bg_empty = attrs
                .get_bytes(b"backgroundColor")
                .is_none_or(|v| !v.to_bool());
            if let Some(color) = rgb_bg
                && bg_empty
            {
                attrs.insert(Key::from_bytes(b"customBackgroundColor".to_vec()), color);
            }
            attrs.remove(&Key::from_bytes(b"rgbTextColor".to_vec()));
            attrs.remove(&Key::from_bytes(b"rgbBackgroundColor".to_vec()));
        }
        std::borrow::Cow::Owned(owned)
    } else {
        std::borrow::Cow::Borrowed(block)
    };
    let nav = nav.as_ref();
    let is_responsive = string(nav, "overlayMenu").as_deref() != Some(b"never")
        || attribute(nav, &["isResponsive"]).is_some_and(Value::to_bool);
    let (children, from_inline) = inner_blocks(ctx, nav)?;
    // Prevent navigation blocks referencing themselves from rendering.
    if block_tree_has_block_type(&children, b"core/navigation") {
        return Ok(Vec::new());
    }
    let has_sub = has_submenus(ctx, &children)?;
    let visibility = crate::navigation_items::submenu_visibility(
        attribute(nav, &["openSubmenusOnClick"]),
        attribute(nav, &["submenuVisibility"]),
    );
    let show_submenu_icon = attribute(nav, &["showSubmenuIcon"]).is_none_or(Value::to_bool);
    let is_interactive =
        (has_sub && (visibility == b"click" || show_submenu_icon)) || is_responsive;
    if is_interactive {
        crate::script_modules::enqueue(ctx, "@wordpress/block-library/navigation/view");
    }
    let classes = navigation_classes(nav, is_responsive)?;
    let styles = navigation_styles(nav)?;
    let is_within_overlay =
        attribute(nav, &["_isWithinOverlayTemplatePart"]).is_some_and(Value::to_bool);
    // get_nav_attributes(): runs before get_inner_block_markup().
    let name = if is_within_overlay {
        navigation_name(ctx, nav)?
    } else {
        unique_navigation_name(ctx, nav)?
    };
    let mut attrs = wrapper_attributes(
        ctx,
        nav,
        &classes,
        &styles,
        (!name.is_empty() && name != b"0").then_some(name.as_slice()),
    )?;
    if is_responsive && is_interactive {
        let menu_label = wprs_feeds::i18n::translate(ctx, "Menu")?;
        let menu_json = php_json_string(&menu_label);
        attrs.extend(
            format!(
                " \n\t\t data-wp-interactive=\"core/navigation\" data-wp-context='{{\"overlayOpenedBy\":{{\"click\":false,\"hover\":false,\"focus\":false}},\"type\":\"overlay\",\"roleAttribute\":\"\",\"ariaLabel\":{menu_json}}}'"
            )
            .as_bytes(),
        );
    }
    // get_inner_blocks_html().
    let container = wrapper_attributes(
        ctx,
        nav,
        &[b"wp-block-navigation__container ".as_slice(), &classes].concat(),
        &styles,
        None,
    )?;
    let context_source = if from_inline { block } else { nav };
    let rendered = render_children(ctx, context_source, &children, from_inline)?;
    let mut inner_html = group_list_items(&container, rendered);
    if has_sub && is_interactive {
        inner_html = add_directives_to_submenu(inner_html, visibility == b"hover");
    }
    let body = if is_responsive {
        responsive_container_markup(ctx, nav, inner_html, is_interactive)?
    } else {
        inner_html
    };
    let tag_name = if is_within_overlay { "div" } else { "nav" };
    Ok(wrap(tag_name, &attrs, &body))
}

/// WP_Navigation_Block_Renderer::disable_overlay_menu_for_nested_navigation_blocks().
fn disable_overlay_menu_for_nested_navigation_blocks(blocks: &mut [Block]) {
    for block in blocks {
        if block.name.is_none() {
            continue;
        }
        if block.name.as_deref() == Some(b"core/navigation") {
            let attrs = match &mut block.attrs {
                Value::Array(attrs) => attrs,
                other => {
                    *other = Value::Array(PhpArray::new());
                    match other {
                        Value::Array(attrs) => attrs,
                        _ => unreachable!(),
                    }
                }
            };
            attrs.insert(
                Key::from_bytes(b"overlayMenu".to_vec()),
                Value::String(b"never".to_vec()),
            );
            attrs.insert(
                Key::from_bytes(b"_isWithinOverlayTemplatePart".to_vec()),
                Value::Bool(true),
            );
        }
        if !block.inner_blocks.is_empty() {
            disable_overlay_menu_for_nested_navigation_blocks(&mut block.inner_blocks);
        }
    }
}

/// WP_Navigation_Block_Renderer::get_overlay_blocks_from_template_part().
fn get_overlay_blocks_from_template_part<C: ThemeContext>(
    ctx: &mut C,
    overlay_template_part_id: &[u8],
) -> Result<Vec<Block>, ThemeError> {
    let overlay_id = String::from_utf8(overlay_template_part_id.to_vec())
        .map_err(|_| ThemeError::Unsupported("non-UTF8 navigation overlay id".into()))?;
    let (theme, slug) = match overlay_id.split_once("//") {
        Some((theme, slug)) => (theme.to_owned(), slug.to_owned()),
        None => {
            let stylesheet = match wprs_options::get(ctx, "stylesheet", None)? {
                Value::String(s) => String::from_utf8(s)
                    .map_err(|_| ThemeError::Unsupported("non-UTF8 stylesheet".into()))?,
                _ => return unsupported("non-string stylesheet"),
            };
            (stylesheet, overlay_id)
        }
    };
    let Some(part) = crate::template::get_published_part_cached(ctx, &theme, &slug)? else {
        return Ok(Vec::new());
    };
    let run_shortcodes = |ctx: &mut C, input: &[u8]| -> Result<Vec<u8>, ThemeError> {
        let unautop = wprs_formatting::autop::shortcode_unautop(ctx, input)
            .map_err(|e| ThemeError::Unsupported(format!("shortcode_unautop: {e:?}")))?;
        let mut state = std::mem::take(&mut ctx.feed_state().shortcodes);
        let result = content::shortcodes::do_shortcode_with_state(ctx, &unautop, false, &mut state);
        ctx.feed_state().shortcodes = state;
        Ok(result?)
    };
    let mut blocks = if part.source == "theme" {
        let expanded = run_shortcodes(ctx, part.content.as_bytes())?;
        wprs_blocks::Parser::new(&expanded)
            .parse()
            .into_iter()
            .filter(|b| b.name.is_some())
            .collect()
    } else {
        let parsed: Vec<Block> = wprs_blocks::Parser::new(part.content.as_bytes())
            .parse()
            .into_iter()
            .filter(|b| b.name.is_some())
            .collect();
        let markup = wprs_blocks::serialize::blocks(&parsed)
            .map_err(|e| ThemeError::Unsupported(e.to_string()))?;
        let expanded = run_shortcodes(ctx, &markup)?;
        wprs_blocks::Parser::new(&expanded).parse()
    };
    disable_overlay_menu_for_nested_navigation_blocks(&mut blocks);
    Ok(blocks)
}

/// WP_Navigation_Block_Renderer::get_template_part_blocks_html().
fn get_template_part_blocks_html<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
    overlay_blocks: &[Block],
) -> Result<Vec<u8>, ThemeError> {
    if overlay_blocks.is_empty() {
        return Ok(Vec::new());
    }
    let saved_context = ctx.render_state().context.clone();
    let nav_type = wprs_blocks::registry::get_registered(b"core/navigation")
        .ok_or_else(|| ThemeError::Unsupported("unregistered core/navigation".into()))?;
    for (name, attr) in &nav_type.provides_context {
        if let Some(value) = attribute(block, &[attr]).cloned().or_else(|| {
            nav_type
                .attribute_defaults
                .get(&Key::from_bytes(attr.as_bytes().to_vec()))
                .cloned()
        }) {
            ctx.render_state()
                .context
                .insert(Key::from_bytes(name.as_bytes().to_vec()), value);
        }
    }
    let mut html = Vec::new();
    let mut failure = None;
    for child in overlay_blocks {
        match wprs_blocks::render::render(ctx, child) {
            Ok(rendered) => html.extend(rendered),
            Err(error) => {
                failure = Some(ThemeError::Unsupported(error.to_string()));
                break;
            }
        }
    }
    ctx.render_state().context = saved_context;
    match failure {
        Some(error) => Err(error),
        None => Ok(html),
    }
}

/// block_core_navigation_overlay_html_has_close_block().
fn overlay_html_has_close_block(html: &[u8]) -> bool {
    let mut tags = TagProcessor::new(html.to_vec());
    tags.next_tag(Some(&wprs_html::tag_processor::Query {
        tag_name: Some(b"BUTTON".to_vec()),
        class_name: Some(b"wp-block-navigation-overlay-close".to_vec()),
        match_offset: 1,
        visit_closers: false,
    }))
}

/// block_core_navigation_add_directives_to_overlay_close().
fn add_directives_to_overlay_close(html: Vec<u8>) -> Vec<u8> {
    let mut tags = TagProcessor::new(html);
    let query = wprs_html::tag_processor::Query {
        tag_name: Some(b"BUTTON".to_vec()),
        class_name: Some(b"wp-block-navigation-overlay-close".to_vec()),
        match_offset: 1,
        visit_closers: false,
    };
    while tags.next_tag(Some(&query)) {
        tags.set_attribute(
            b"data-wp-on--click",
            wprs_html::tag_processor::AttributeValue::Text(b"actions.closeMenuOnClick".to_vec()),
        );
    }
    tags.get_updated_html()
}

/// block_core_navigation_set_overlay_image_fetch_priority().
fn set_overlay_image_fetch_priority(html: Vec<u8>) -> Vec<u8> {
    let mut tags = TagProcessor::new(html);
    let query = wprs_html::tag_processor::Query {
        tag_name: Some(b"IMG".to_vec()),
        class_name: None,
        match_offset: 1,
        visit_closers: false,
    };
    while tags.next_tag(Some(&query)) {
        tags.set_attribute(
            b"fetchpriority",
            wprs_html::tag_processor::AttributeValue::Text(b"low".to_vec()),
        );
    }
    tags.get_updated_html()
}

/// WP_Navigation_Block_Renderer::get_responsive_container_markup().
fn responsive_container_markup<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
    inner_blocks_html: Vec<u8>,
    is_interactive: bool,
) -> Result<Vec<u8>, ThemeError> {
    ctx.theme_state().unique_id += 1;
    let modal = format!("modal-{}", ctx.theme_state().unique_id);
    let always = string(block, "overlayMenu").as_deref() == Some(b"always");
    let mut has_custom_overlay_close_block = false;
    let mut overlay_blocks_html = Vec::new();
    if let Some(Value::String(overlay_id)) = attribute(block, &["overlay"])
        && !overlay_id.is_empty()
        && overlay_id != b"0"
    {
        let overlay_blocks = get_overlay_blocks_from_template_part(ctx, overlay_id)?;
        overlay_blocks_html = get_template_part_blocks_html(ctx, block, &overlay_blocks)?;
        has_custom_overlay_close_block = overlay_html_has_close_block(&overlay_blocks_html);
        if has_custom_overlay_close_block && is_interactive {
            overlay_blocks_html = add_directives_to_overlay_close(overlay_blocks_html);
        }
        overlay_blocks_html = set_overlay_image_fetch_priority(overlay_blocks_html);
    }
    let has_custom_overlay = !overlay_blocks_html.is_empty() && overlay_blocks_html != b"0";
    let open_classes = if always {
        "wp-block-navigation__responsive-container-open always-shown"
    } else {
        "wp-block-navigation__responsive-container-open"
    };
    let mut overlay_classes = b"wp-block-navigation__responsive-container".to_vec();
    if always {
        overlay_classes.extend(b" hidden-by-default");
    }
    // block_core_navigation_build_css_colors overlay halves: the classes are
    // imploded into one entry of $responsive_container_classes unless a custom
    // overlay template part is active.
    let (overlay_css_classes, overlay_inline) = overlay_css_colors(block)?;
    if has_custom_overlay {
        overlay_classes.extend(b" disable-default-overlay");
    } else if !overlay_css_classes.is_empty() {
        overlay_classes.push(b' ');
        overlay_classes.extend(overlay_css_classes.join(&b' '));
    }
    // get_overlay_inline_styles(): esc_attr( safecss_filter_attr( ... ) ).
    let overlay_style = if has_custom_overlay {
        String::new()
    } else {
        let overlay_style = crate::style_engine::safecss(ctx, &overlay_inline)?;
        let overlay_style = escaped(ctx, &overlay_style)?;
        if overlay_style.is_empty() {
            String::new()
        } else {
            String::from_utf8([b"style=\"".as_slice(), &overlay_style, b"\""].concat())
                .map_err(|_| ThemeError::Unsupported("non-UTF8 navigation overlay style".into()))?
        }
    };
    let overlay_classes = String::from_utf8(escaped(ctx, &overlay_classes)?)
        .map_err(|_| ThemeError::Unsupported("non-UTF8 navigation classes".into()))?;
    let has_icon = boolean(block, "hasIcon", true);
    let open_icon = if string(block, "icon").as_deref() == Some(b"menu") {
        r#"<svg width="24" height="24" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M5 5v1.5h14V5H5z"></path><path d="M5 12.8h14v-1.5H5v1.5z"></path><path d="M5 19h14v-1.5H5V19z"></path></svg>"#
    } else {
        r#"<svg width="24" height="24" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" aria-hidden="true" focusable="false"><path d="M4 7.5h16v1.5H4z"></path><path d="M4 15h16v1.5H4z"></path></svg>"#
    };
    let close_icon = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24" aria-hidden="true" focusable="false"><path d="m13.06 12 6.47-6.47-1.06-1.06L12 10.94 5.53 4.47 4.47 5.53 10.94 12l-6.47 6.47 1.06 1.06L12 13.06l6.47 6.47 1.06-1.06L13.06 12Z"></path></svg>"#;
    let menu_text = wprs_feeds::i18n::translate(ctx, "Menu")?;
    let close_text = wprs_feeds::i18n::translate(ctx, "Close")?;
    let open_menu_text = wprs_feeds::i18n::translate(ctx, "Open menu")?;
    let close_menu_text = wprs_feeds::i18n::translate(ctx, "Close menu")?;
    let open_content = if has_icon {
        open_icon.to_string()
    } else {
        menu_text
    };
    let close_content = if has_icon {
        close_icon.to_string()
    } else {
        close_text
    };
    let open_label = if has_icon {
        let esc = String::from_utf8_lossy(&escaped(ctx, open_menu_text.as_bytes())?).into_owned();
        format!(r#"aria-label="{esc}""#)
    } else {
        String::new()
    };
    let close_label = if has_icon {
        let esc = String::from_utf8_lossy(&escaped(ctx, close_menu_text.as_bytes())?).into_owned();
        format!(r#"aria-label="{esc}""#)
    } else {
        String::new()
    };
    let custom_overlay_markup = if has_custom_overlay {
        let html = String::from_utf8(overlay_blocks_html)
            .map_err(|_| ThemeError::Unsupported("non-UTF8 navigation overlay markup".into()))?;
        format!(r#"<div class="wp-block-navigation__overlay-container">{html}</div>"#)
    } else {
        String::new()
    };
    let close_button_markup = if !has_custom_overlay_close_block {
        format!(
            r#"<button {close_label} class="wp-block-navigation__responsive-container-close" 
				data-wp-on--click="actions.closeMenuOnClick"
			>{close_content}</button>"#
        )
    } else {
        String::new()
    };
    let pages = String::from_utf8(inner_blocks_html)
        .map_err(|_| ThemeError::Unsupported("non-UTF8 navigation inner markup".into()))?;
    let overlay = format!(
        r#"<button aria-haspopup="dialog" {open_label} class="{open_classes}" 
				data-wp-on--click="actions.openMenuOnClick"
				data-wp-on--keydown="actions.handleMenuKeydown"
			>{open_content}</button>
				<div class="{overlay_classes}" {overlay_style} id="{modal}" 
				data-wp-class--has-modal-open="state.isMenuOpen"
				data-wp-class--is-menu-open="state.isMenuOpen"
				data-wp-watch="callbacks.initMenu"
				data-wp-on--keydown="actions.handleMenuKeydown"
				data-wp-on--focusout="actions.handleMenuFocusout"
				tabindex="-1"
			>
					<div class="wp-block-navigation__responsive-close" tabindex="-1">
						<div class="wp-block-navigation__responsive-dialog" 
				data-wp-bind--aria-modal="state.ariaModal"
				data-wp-bind--aria-label="state.ariaLabel"
				data-wp-bind--role="state.roleAttribute"
			>
							{close_button_markup}
							<div class="wp-block-navigation__responsive-container-content" 
				data-wp-watch="callbacks.focusFirstElement"
			 id="{modal}-content">
								{pages}
								{custom_overlay_markup}
							</div>
						</div>
					</div>
				</div>"#
    );
    Ok(overlay.into_bytes())
}

struct PageItem {
    id: i64,
    parent: i64,
    title: Vec<u8>,
    link: Vec<u8>,
}

struct PageListState<'a> {
    active_id: i64,
    ancestors: &'a [i64],
    front_page: i64,
    overlay_classes: &'a [u8],
    overlay_inline_styles: &'a [u8],
    navigation: bool,
    is_nested: bool,
    visibility: &'a [u8],
    show_icons: bool,
}

/// WP_Navigation_Block_Renderer::get_inner_blocks_html list grouping.
pub(crate) fn group_list_items(container: &[u8], rendered: Vec<Vec<u8>>) -> Vec<u8> {
    let mut pages = Vec::new();
    let mut list_open = false;
    for markup in rendered {
        let mut tags = TagProcessor::new(markup.clone());
        let is_list_item = tags.next_tag(Some(&wprs_html::tag_processor::Query {
            tag_name: Some(b"LI".to_vec()),
            class_name: None,
            match_offset: 1,
            visit_closers: false,
        }));
        if is_list_item && !list_open {
            list_open = true;
            pages.extend([b"<ul ".as_slice(), container, b">"].concat());
        }
        if !is_list_item && list_open {
            list_open = false;
            pages.extend(b"</ul>");
        }
        pages.extend(markup);
    }
    if list_open {
        pages.extend(b"</ul>");
    }
    pages
}

pub(crate) const SUBMENU_ICON: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"12\" height=\"12\" viewBox=\"0 0 12 12\" fill=\"none\" aria-hidden=\"true\" focusable=\"false\"><path d=\"M1.50002 4L6.00002 8L10.5 4\" stroke-width=\"1.5\"></path></svg>";

/// block_core_page_list_render_nested_page_list.
fn render_pages<C: ThemeContext>(
    ctx: &mut C,
    children_by_parent: &std::collections::HashMap<i64, Vec<&PageItem>>,
    level: &[&PageItem],
    state: &PageListState<'_>,
    depth: usize,
    out: &mut Vec<u8>,
) -> Result<(), ThemeError> {
    for page in level {
        let children = children_by_parent
            .get(&page.id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let active = page.id == state.active_id;
        let mut classes = Vec::new();
        let mut style_attr = Vec::new();
        if active {
            classes.extend_from_slice(b" current-menu-item");
        }
        if state.ancestors.contains(&page.id) {
            classes.extend_from_slice(b" current-menu-ancestor");
        }
        if !children.is_empty() {
            classes.extend_from_slice(b" has-child");
        }
        let open_on_click = state.visibility == b"click";
        if state.navigation {
            classes.extend_from_slice(b" wp-block-navigation-item");
            if open_on_click {
                classes.extend_from_slice(b" open-on-click");
            } else if state.visibility == b"hover" && state.show_icons {
                classes.extend_from_slice(b" open-on-hover-click");
            } else if state.visibility == b"always" {
                classes.extend_from_slice(b" open-always");
            }
        }
        if depth > 0 || state.is_nested {
            classes.push(b' ');
            classes.extend_from_slice(state.overlay_classes.trim_ascii());
            if !state.overlay_inline_styles.is_empty() {
                style_attr.extend_from_slice(b" style=\"");
                style_attr.extend_from_slice(&escaped(ctx, state.overlay_inline_styles)?);
                style_attr.push(b'"');
            }
        }
        if page.id == state.front_page {
            classes.extend_from_slice(b" menu-item-home");
        }
        let aria_label =
            if !children.is_empty() && state.navigation && (open_on_click || state.show_icons) {
                // sprintf( '%s submenu', wp_strip_all_tags( $title ) ).
                let stripped = wprs_formatting::text::strip_all_tags::<()>(
                    &Value::String(page.title.clone()),
                    false,
                )
                .map_err(|_| ThemeError::Unsupported("page-list aria label".into()))?;
                let tpl = wprs_feeds::i18n::translate(ctx, "%s submenu")?;
                let title_str = String::from_utf8_lossy(&stripped);
                Some(wprs_feeds::i18n::sprintf_str(&tpl, &[&title_str]).into_bytes())
            } else {
                None
            };
        let rendered_title =
            wprs_formatting::kses::kses_context(ctx, &page.title, &Value::String(b"post".to_vec()))
                .map_err(|e| ThemeError::Unsupported(format!("page-list title post KSES: {e}")))?;
        out.extend_from_slice(b"<li class=\"wp-block-pages-list__item");
        out.extend_from_slice(&escaped(ctx, &classes)?);
        out.push(b'"');
        out.extend_from_slice(&style_attr);
        out.push(b'>');
        let link = content::esc_url(ctx, &page.link)?;
        if !children.is_empty() && state.navigation && open_on_click {
            out.extend_from_slice(b"<button aria-label=\"");
            out.extend_from_slice(&escaped(ctx, aria_label.as_deref().unwrap_or(b""))?);
            out.extend_from_slice(b"\" class=\" wp-block-navigation-item__content wp-block-navigation-submenu__toggle\" aria-expanded=\"false\">");
            out.extend_from_slice(&rendered_title);
            out.extend_from_slice(b"</button><span class=\"wp-block-page-list__submenu-icon wp-block-navigation__submenu-icon\">");
            out.extend_from_slice(SUBMENU_ICON);
            out.extend_from_slice(b"</span>");
        } else {
            out.extend_from_slice(b"<a class=\"wp-block-pages-list__item__link");
            if state.navigation {
                out.extend_from_slice(b" wp-block-navigation-item__content");
            }
            out.extend_from_slice(b"\" href=\"");
            out.extend_from_slice(&link);
            out.push(b'"');
            if active {
                out.extend_from_slice(b" aria-current=\"page\"");
            }
            out.push(b'>');
            out.extend_from_slice(&rendered_title);
            out.extend_from_slice(b"</a>");
        }
        if !children.is_empty() {
            if state.navigation && state.show_icons && !open_on_click {
                out.extend_from_slice(b"<button aria-label=\"");
                out.extend_from_slice(&escaped(ctx, aria_label.as_deref().unwrap_or(b""))?);
                out.extend_from_slice(b"\" class=\"wp-block-navigation__submenu-icon wp-block-navigation-submenu__toggle\" aria-expanded=\"false\">");
                out.extend_from_slice(SUBMENU_ICON);
                out.extend_from_slice(b"</button>");
            }
            out.extend_from_slice(b"<ul class=\"wp-block-navigation__submenu-container\">");
            render_pages(ctx, children_by_parent, children, state, depth + 1, out)?;
            out.extend_from_slice(b"</ul>");
        }
        out.extend_from_slice(b"</li>");
    }
    Ok(())
}

/// WP_Navigation_Block_Renderer::has_submenus for a core/page-list child:
/// whether any page get_pages() returns has a parent. Hierarchical get_pages()
/// keeps only pages reachable from the top level through published pages.
fn has_page_submenus<C: ThemeContext>(ctx: &mut C) -> Result<bool, ThemeError> {
    if ctx.hooks().has("get_pages", None, None).to_bool() {
        return unsupported("filtered get_pages navigation submenus");
    }
    let p = ctx.table_prefix();
    let rows = ctx.query_rows(&format!(
        "SELECT ID, post_parent FROM {p}posts WHERE post_type = 'page' AND post_status = 'publish'"
    ))?;
    let pages: Vec<(i64, i64)> = rows
        .iter()
        .map(|row| {
            (
                post_id(row),
                Value::String(content::field(row, "post_parent")).to_int(),
            )
        })
        .collect();
    let mut reachable = vec![0_i64];
    let mut index = 0;
    while index < reachable.len() {
        let parent = reachable[index];
        let children: Vec<i64> = pages
            .iter()
            .filter(|(id, page_parent)| *page_parent == parent && !reachable.contains(id))
            .map(|(id, _)| *id)
            .collect();
        if parent != 0 && !children.is_empty() {
            return Ok(true);
        }
        reachable.extend(children);
        index += 1;
    }
    Ok(false)
}

/// block_core_navigation_add_directives_to_submenu: the pointer directives
/// only for hover visibility. The recursion in PHP shares one tag
/// processor, so it visits every has-child item in order.
pub(crate) fn add_directives_to_submenu(html: Vec<u8>, open_on_hover: bool) -> Vec<u8> {
    use wprs_html::tag_processor::{AttributeValue, Query};
    let query = |tag: &[u8], class: &[u8]| Query {
        tag_name: Some(tag.to_vec()),
        class_name: Some(class.to_vec()),
        match_offset: 1,
        visit_closers: false,
    };
    let item = query(b"LI", b"has-child");
    let button = query(b"BUTTON", b"wp-block-navigation-submenu__toggle");
    let submenu = query(b"UL", b"wp-block-navigation__submenu-container");
    let text = |value: &str| AttributeValue::Text(value.as_bytes().to_vec());
    let mut tags = TagProcessor::new(html);
    while tags.next_tag(Some(&item)) {
        tags.set_attribute(b"data-wp-interactive", text("core/navigation"));
        tags.set_attribute(b"data-wp-context", text(r#"{ "submenuOpenedBy": { "click": false, "hover": false, "focus": false }, "type": "submenu", "modal": null, "previousFocus": null }"#));
        tags.set_attribute(b"data-wp-watch", text("callbacks.initMenu"));
        tags.set_attribute(b"data-wp-on--focusout", text("actions.handleMenuFocusout"));
        tags.set_attribute(b"data-wp-on--keydown", text("actions.handleMenuKeydown"));
        tags.set_attribute(b"tabindex", text("-1"));
        if open_on_hover {
            tags.set_attribute(b"data-wp-on--pointerenter", text("actions.openMenuOnHover"));
            tags.set_attribute(
                b"data-wp-on--pointerleave",
                text("actions.closeMenuOnHover"),
            );
        }
        if tags.next_tag(Some(&button)) {
            tags.set_attribute(b"data-wp-on--click", text("actions.toggleMenuOnClick"));
            tags.set_attribute(b"data-wp-bind--aria-expanded", text("state.isSubmenuOpen"));
        }
        if tags.next_tag(Some(&submenu)) {
            tags.set_attribute(b"data-wp-on--focus", text("actions.openMenuOnFocus"));
        }
    }
    tags.get_updated_html()
}

/// WP_Navigation_Block_Renderer::get_inner_blocks: the `navigationMenuId` /
/// `ref` navigation post's blocks (published only), else the block's own inner
/// blocks, else block_core_navigation_get_fallback_blocks().
/// Returns `(blocks, from_inline)`.
fn inner_blocks<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
) -> Result<(Vec<Block>, bool), ThemeError> {
    if ctx
        .hooks()
        .has("block_core_navigation_render_inner_blocks", None, None)
        .to_bool()
    {
        return unsupported("filtered navigation inner blocks");
    }
    let blocks = block.inner_blocks.clone();
    // Ensure that blocks saved with the legacy ref attribute name
    // (navigationMenuId) continue to render.
    let ref_attr = attribute(block, &["navigationMenuId"]).or_else(|| attribute(block, &["ref"]));
    if let Some(reference) = ref_attr {
        let id = match reference {
            Value::Int(id) if *id > 0 => *id,
            // get_post( 0 ) and the like fall back to the global post.
            _ => return unsupported("non-positive navigation ref"),
        };
        let p = ctx.table_prefix();
        let rows = ctx.query_rows(&format!(
            "SELECT ID, post_status, post_content FROM {p}posts WHERE ID = {id} LIMIT 1"
        ))?;
        match rows.first() {
            // get_inner_blocks_from_navigation_post() returns a WP_Block_List
            // for a missing or published post: an object, never empty(), so
            // no fallback runs even when it holds no blocks.
            None => return Ok((Vec::new(), false)),
            Some(post) if content::field(post, "post_status") == b"publish" => {
                return Ok((stored_navigation_blocks(ctx, post)?, false));
            }
            // Unpublished: it returns null and the fallback renders.
            Some(_) => return Ok((fallback_blocks(ctx)?, false)),
        }
    }
    if blocks.is_empty() {
        return Ok((fallback_blocks(ctx)?, false));
    }
    Ok((blocks, true))
}

/// parse_blocks() of a wp_navigation post without null blocks, after the
/// Block Hooks pass (no hooked blocks: unchanged).
fn stored_navigation_blocks<C: ThemeContext>(
    ctx: &mut C,
    post: &wprs_query::Row,
) -> Result<Vec<Block>, ThemeError> {
    let parsed = wprs_blocks::Parser::new(&content::field(post, "post_content")).parse();
    let parsed: Vec<Block> = parsed.into_iter().filter(|b| b.name.is_some()).collect();
    if ctx.hooks().has("hooked_block_types", None, None).to_bool() {
        return unsupported("hooked blocks in navigation menus");
    }
    let ignored = wprs_query::cache::get_meta_single(
        ctx,
        wprs_query::cache::MetaGroup::Post,
        post_id(post),
        b"_wp_ignored_hooked_blocks",
    )?;
    if ignored.is_some_and(|value| !value.is_empty()) {
        return unsupported("navigation ignored hooked blocks metadata");
    }
    Ok(parsed)
}

/// block_core_navigation_get_fallback_blocks(): the most recently published
/// non-empty wp_navigation menu, else a page list.
fn fallback_blocks<C: ThemeContext>(ctx: &mut C) -> Result<Vec<Block>, ThemeError> {
    let mut blocks = wprs_blocks::Parser::new(b"<!-- wp:page-list /-->").parse();
    // WP_Navigation_Fallback::get_fallback() may create the menu.
    if let Some(id) = ctx.navigation_fallback()?
        && let Some(post) = wprs_query::cache::get_post(ctx, id)?
    {
        let stored = stored_navigation_blocks(ctx, &post)?;
        if !stored.is_empty() {
            blocks = stored;
        }
    }
    if ctx
        .hooks()
        .has("block_core_navigation_render_fallback", None, None)
        .to_bool()
    {
        return unsupported("filtered navigation fallback blocks");
    }
    Ok(blocks)
}

/// WP_Navigation_Block_Renderer::get_navigation_name: the aria label, else
/// the published `ref` menu's title.
pub(crate) fn navigation_name<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
) -> Result<Vec<u8>, ThemeError> {
    let label = string(block, "ariaLabel").unwrap_or_default();
    if !label.is_empty() && label != b"0" {
        return Ok(label);
    }
    if let Some(reference) = attribute(block, &["ref"]) {
        let id = reference.to_int();
        let p = ctx.table_prefix();
        let rows = if id > 0 {
            ctx.query_rows(&format!(
                "SELECT post_status, post_title FROM {p}posts WHERE ID = {id} LIMIT 1"
            ))?
        } else {
            Vec::new()
        };
        if let Some(post) = rows.first()
            && content::field(post, "post_status") == b"publish"
        {
            return Ok(content::field(post, "post_title"));
        }
    }
    Ok(label)
}

/// block_core_navigation_block_tree_has_block_type() without skipped types.
pub(crate) fn block_tree_has_block_type(blocks: &[Block], block_type: &[u8]) -> bool {
    blocks.iter().any(|block| {
        block.name.as_deref() == Some(block_type)
            || block_tree_has_block_type(&block.inner_blocks, block_type)
    })
}

/// WP_Navigation_Block_Renderer::does_block_need_a_list_item_wrapper.
fn does_block_need_a_list_item_wrapper(block: &Block) -> bool {
    matches!(
        block.name.as_deref(),
        Some(b"core/site-title" | b"core/site-logo" | b"core/social-links")
    )
}

/// The blocks get_markup_for_inner_block renders, with the navigation's
/// attributes as their available context.
fn render_children<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
    children: &[Block],
    from_inline: bool,
) -> Result<Vec<Vec<u8>>, ThemeError> {
    if ctx
        .hooks()
        .has("block_core_navigation_listable_blocks", None, None)
        .to_bool()
    {
        return unsupported("filtered navigation listable blocks");
    }
    let saved_context = ctx.render_state().context.clone();
    let nav_type = wprs_blocks::registry::get_registered(b"core/navigation")
        .ok_or_else(|| ThemeError::Unsupported("unregistered core/navigation".into()))?;
    for (name, attr) in &nav_type.provides_context {
        let key = Key::from_bytes(name.as_bytes().to_vec());
        if let Some(value) = attribute(block, &[attr]).cloned().or_else(|| {
            nav_type
                .attribute_defaults
                .get(&Key::from_bytes(attr.as_bytes().to_vec()))
                .cloned()
        }) {
            ctx.render_state().context.insert(key, value);
        } else if !from_inline {
            ctx.render_state().context.remove(&key);
        }
    }
    let mut out = Vec::new();
    let mut failure = None;
    for child in children {
        match wprs_blocks::render::render(ctx, child) {
            Ok(html) => {
                // get_markup_for_inner_block(): wrap non-empty listable blocks in <li>.
                if !html.is_empty() && html != b"0" && does_block_need_a_list_item_wrapper(child) {
                    out.push(
                        [
                            b"<li class=\"wp-block-navigation-item\">".as_slice(),
                            &html,
                            b"</li>",
                        ]
                        .concat(),
                    );
                } else {
                    out.push(html);
                }
            }
            Err(error) => {
                failure = Some(ThemeError::Unsupported(error.to_string()));
                break;
            }
        }
    }
    ctx.render_state().context = saved_context;
    match failure {
        Some(error) => Err(error),
        None => Ok(out),
    }
}

/// WP_Navigation_Block_Renderer::has_submenus (with static $has_submenus state).
fn has_submenus<C: ThemeContext>(ctx: &mut C, children: &[Block]) -> Result<bool, ThemeError> {
    if ctx
        .theme_state()
        .features
        .get_mut::<NavigationState>()
        .has_submenus
    {
        return Ok(true);
    }
    for child in children {
        match child.name.as_deref() {
            Some(b"core/page-list") => {
                if has_page_submenus(ctx)? {
                    ctx.theme_state()
                        .features
                        .get_mut::<NavigationState>()
                        .has_submenus = true;
                    return Ok(true);
                }
            }
            Some(b"core/navigation-submenu") => {
                ctx.theme_state()
                    .features
                    .get_mut::<NavigationState>()
                    .has_submenus = true;
                return Ok(true);
            }
            _ => {}
        }
    }
    Ok(false)
}

/// The dynamic blocks this module renders (their render_callback).
pub(crate) fn renderers<C: crate::ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    use crate::blocks::Renderer;
    vec![
        Renderer::new(b"core/navigation", |ctx, block, _| {
            render_navigation(ctx, block)
        }),
        Renderer::new(b"core/page-list", |ctx, block, _| page_list(ctx, block)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parent_page_id_matches_rest_is_integer_and_strict_zero() {
        assert_eq!(parse_parent_page_id(None), ParentPageFilter::TopLevel);
        assert_eq!(
            parse_parent_page_id(Some(&Value::Int(0))),
            ParentPageFilter::TopLevel
        );
        assert_eq!(
            parse_parent_page_id(Some(&Value::Int(42))),
            ParentPageFilter::Subtree(42)
        );
        assert_eq!(
            parse_parent_page_id(Some(&Value::Int(-1))),
            ParentPageFilter::Empty
        );
        assert_eq!(
            parse_parent_page_id(Some(&Value::String(b"42".to_vec()))),
            ParentPageFilter::Subtree(42)
        );
        // Valid integer strings that are not canonical PHP int array keys or equal "0":
        assert_eq!(
            parse_parent_page_id(Some(&Value::String(b"0".to_vec()))),
            ParentPageFilter::Empty
        );
        assert_eq!(
            parse_parent_page_id(Some(&Value::String(b" 42 ".to_vec()))),
            ParentPageFilter::Empty
        );
        assert_eq!(
            parse_parent_page_id(Some(&Value::Float(42.0))),
            ParentPageFilter::Subtree(42)
        );
        assert_eq!(
            parse_parent_page_id(Some(&Value::Float(0.0))),
            ParentPageFilter::Empty
        );
        // Invalid values fail rest_is_integer() and revert to default 0.
        for invalid in [
            Value::String(b"abc".to_vec()),
            Value::Float(42.5),
            Value::Bool(false),
            Value::Bool(true),
            Value::Null,
            Value::Array(PhpArray::new()),
        ] {
            assert_eq!(
                parse_parent_page_id(Some(&invalid)),
                ParentPageFilter::TopLevel
            );
        }
    }
}
