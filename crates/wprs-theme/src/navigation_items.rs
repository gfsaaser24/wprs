//! Pinned home-link, navigation-submenu and social-link render callbacks.
use crate::blocks::{attribute, boolean, escaped, string, wrap, wrapper};
use crate::{ThemeContext, ThemeError};
use wprs_blocks::Block;
use wprs_feeds::content;
use wprs_php::{Key, PhpArray, Value};

fn unsupported<T>(part: &str) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}
pub(crate) fn context<C: ThemeContext>(ctx: &mut C, name: &str) -> Option<Value> {
    ctx.render_state()
        .context
        .get(&Key::from_bytes(name.as_bytes().to_vec()))
        .cloned()
}
fn plain(input: &[u8]) -> Result<&[u8], ThemeError> {
    if input.iter().any(|b| b"<&\\\0".contains(b)) {
        return unsupported("navigation item post KSES");
    }
    Ok(input)
}
fn default_locale<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    for hook in ["gettext", "gettext_with_context", "locale"] {
        if ctx.hooks().has(hook, None, None).to_bool() {
            return unsupported("translated navigation item callbacks");
        }
    }
    Ok(())
}
/// `$block->block_type->supports['color'] = true` set on core/navigation-
/// submenu by its render callback; it lasts for the rest of the request.
#[derive(Debug, Default)]
pub(crate) struct SubmenuColorSupport(bool);

pub(crate) fn submenu_color_support<C: ThemeContext>(ctx: &mut C) -> bool {
    ctx.theme_state()
        .features
        .get_mut::<SubmenuColorSupport>()
        .0
}

/// sprintf( '%s', $value ) for a context colour.
fn sprintf_value(value: &Value) -> Result<Vec<u8>, ThemeError> {
    match value {
        Value::String(s) => Ok(s.clone()),
        Value::Null | Value::Bool(false) => Ok(Vec::new()),
        Value::Bool(true) => Ok(b"1".to_vec()),
        Value::Int(n) => Ok(n.to_string().into_bytes()),
        _ => unsupported("non-scalar home-link context color"),
    }
}

/// block_core_home_link_build_css_colors( $block->context ): the classes
/// and inline style inherited from the navigation block's colours.
fn home_css_colors<C: ThemeContext>(ctx: &mut C) -> Result<(Vec<Vec<u8>>, Vec<u8>), ThemeError> {
    let style = context(ctx, "style");
    // isset( $context['style']['color'][ $key ] ).
    let style_color = |key: &str| -> Option<Value> {
        let Some(Value::Array(style)) = &style else {
            return None;
        };
        let value = wprs_blocks::registry::array_get(style, &["color", key])?;
        (!matches!(value, Value::Null)).then(|| value.clone())
    };
    let mut classes = Vec::new();
    let mut inline = Vec::new();
    for (named_key, style_key, has_class, class_suffix, property) in [
        ("textColor", "text", "has-text-color", "-color", "color"),
        (
            "backgroundColor",
            "background",
            "has-background",
            "-background-color",
            "background-color",
        ),
    ] {
        let named = context(ctx, named_key);
        let custom = style_color(style_key);
        if named.is_some() || custom.is_some() {
            classes.push(has_class.as_bytes().to_vec());
        }
        if let Some(color) = &named {
            classes.push(
                [
                    b"has-".as_slice(),
                    &sprintf_value(color)?,
                    class_suffix.as_bytes(),
                ]
                .concat(),
            );
        } else if let Some(color) = &custom {
            inline.extend([property.as_bytes(), b": ", &sprintf_value(color)?, b";"].concat());
        }
    }
    Ok((classes, inline))
}

pub fn home<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<Vec<u8>, ThemeError> {
    default_locale(ctx)?;
    let (mut color_classes, color_style) = home_css_colors(ctx)?;
    let main = ctx
        .theme_state()
        .main
        .clone()
        .or_else(|| ctx.feed_state().wp_query.as_deref().cloned())
        .unwrap_or_default();
    let (_, queried) = wprs_query::wp_query::get_queried_object(ctx, &main)?;
    let show = wprs_options::get(ctx, "show_on_front", None)?;
    let front = wprs_options::get(ctx, "page_on_front", None)?.to_int();
    let posts = wprs_options::get(ctx, "page_for_posts", None)?.to_int();
    let active = (show == Value::String(b"posts".to_vec()) && main.flags.is_home)
        || (show == Value::String(b"page".to_vec())
            && main.flags.is_page
            && front != 0
            && front == queried)
        || (main.flags.is_home && posts != queried);
    let home_default = wprs_feeds::i18n::translate(ctx, "Home")?.into_bytes();
    let label = string(block, "label")
        .filter(|s| !s.is_empty() && s != b"0")
        .unwrap_or(home_default);
    let description = string(block, "description").unwrap_or_default();
    let mut body = plain(&label)?.to_vec();
    if !description.is_empty() && description != b"0" {
        body.extend(
            [
                b"<span class=\"wp-block-navigation-item__description\">".as_slice(),
                plain(&description)?,
                b"</span>",
            ]
            .concat(),
        );
    }
    // block_core_home_link_build_li_wrapper_attributes.
    color_classes.push(b"wp-block-navigation-item".to_vec());
    if active {
        color_classes.push(b"current-menu-item".to_vec());
    }
    let attrs = crate::blocks::wrapper_attributes(
        ctx,
        block,
        &color_classes.join(&b' '),
        &color_style,
        None,
    )?;
    let home = content::home_url(ctx, b"")?;
    Ok([
        b"<li ".as_slice(),
        &attrs,
        b"><a class=\"wp-block-home-link__content wp-block-navigation-item__content\" href=\"",
        &content::esc_url(ctx, &home)?,
        b"\" rel=\"home\" ",
        if boolean(block, "opensInNewTab", false) {
            b" target=\"_blank\""
        } else {
            b""
        },
        if active {
            b" aria-current=\"page\""
        } else {
            b""
        },
        b">",
        &body,
        b"</a></li>",
    ]
    .concat())
}
/// block_core_navigation_get_submenu_visibility and its submenu/page-list
/// twins: the legacy openSubmenusOnClick wins when set (true is "click",
/// false "hover"); otherwise submenuVisibility, else "hover". Values that
/// are not strings match none of "hover", "click" and "always".
pub(crate) fn submenu_visibility(
    open_submenus_on_click: Option<&Value>,
    submenu_visibility: Option<&Value>,
) -> Vec<u8> {
    match open_submenus_on_click {
        Some(Value::Null) | None => {}
        Some(legacy) => {
            return if legacy.to_bool() {
                b"click".to_vec()
            } else {
                b"hover".to_vec()
            };
        }
    }
    match submenu_visibility {
        None | Some(Value::Null) => b"hover".to_vec(),
        Some(Value::String(value)) => value.clone(),
        Some(_) => Vec::new(),
    }
}

pub fn submenu<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
    _inner: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    default_locale(ctx)?;
    if !should_render(ctx, block)? {
        return Ok(Vec::new());
    }
    let Some(label) = string(block, "label").filter(|s| !s.is_empty() && s != b"0") else {
        return Ok(Vec::new());
    };
    plain(&label)?;
    let visibility = submenu_visibility(
        context(ctx, "openSubmenusOnClick").as_ref(),
        context(ctx, "submenuVisibility").as_ref(),
    );
    let open_on_click = visibility == b"click";
    let open_always = visibility == b"always";
    let show = context(ctx, "showSubmenuIcon").is_some_and(|v| v.to_bool());
    let open_on_hover_and_click = visibility == b"hover" && show;
    // The callback re-renders its inner blocks and discards inter-block text,
    // just like the parent navigation callback, providing core/isInsideSubmenu
    // from block.json providesContext (with rest_is_boolean schema validation
    // for isParentSubmenu, reverting invalid values to the default true).
    let saved_context = ctx.render_state().context.clone();
    if let Some(submenu_type) = wprs_blocks::registry::get_registered(b"core/navigation-submenu") {
        for (name, attr) in &submenu_type.provides_context {
            let valid = |v: &Value| {
                if attr == "isParentSubmenu" {
                    matches!(v, Value::Bool(_) | Value::Int(0 | 1))
                        || matches!(
                            v,
                            Value::String(s)
                                if s == b"0"
                                    || s == b"1"
                                    || s.eq_ignore_ascii_case(b"true")
                                    || s.eq_ignore_ascii_case(b"false")
                        )
                } else {
                    true
                }
            };
            if let Some(value) = attribute(block, &[attr])
                .filter(|v| valid(v))
                .cloned()
                .or_else(|| {
                    submenu_type
                        .attribute_defaults
                        .get(&Key::from_bytes(attr.as_bytes().to_vec()))
                        .cloned()
                })
            {
                ctx.render_state()
                    .context
                    .insert(Key::from_bytes(name.as_bytes().to_vec()), value);
            }
        }
    }
    let mut inner = Vec::new();
    let mut failure = None;
    for child in &block.inner_blocks {
        match wprs_blocks::render::render(ctx, child) {
            Ok(rendered) => inner.extend(rendered),
            Err(e) => {
                failure = Some(ThemeError::Unsupported(e.to_string()));
                break;
            }
        }
    }
    ctx.render_state().context = saved_context;
    if let Some(err) = failure {
        return Err(err);
    }
    let trimmed = wprs_php::functions::trim_default(&inner);
    let has_children = !trimmed.is_empty() && trimmed != b"0";
    let mut classes = b"wp-block-navigation-item".to_vec();
    if has_children {
        classes.extend(b" has-child");
    }
    if open_on_click {
        classes.extend(b" open-on-click");
    }
    if open_on_hover_and_click {
        classes.extend(b" open-on-hover-click");
    }
    if open_always {
        classes.extend(b" open-always");
    }
    // $is_active: the submenu's entity is the queried object.
    let active = is_active(ctx, block)?;
    if active {
        classes.extend(b" current-menu-item");
    }
    let attrs = wrapper(ctx, block, &classes)?;
    let submenu_tpl = wprs_feeds::i18n::translate(ctx, "%s submenu")?;
    let label_str = String::from_utf8_lossy(&label);
    let aria = wprs_feeds::i18n::sprintf_str(&submenu_tpl, &[&label_str]).into_bytes();
    let description = string(block, "description").filter(|s| !s.is_empty() && s != b"0");
    let mut html = [b"<li ".as_slice(), &attrs, b">"].concat();
    if open_on_click {
        // The label is a toggle button; the icon follows it.
        html.extend(
            [
                b"<button aria-label=\"".as_slice(),
                &escaped(ctx, &aria)?,
                b"\" class=\"wp-block-navigation-item__content wp-block-navigation-submenu__toggle\" aria-expanded=\"false\"><span class=\"wp-block-navigation-item__label\">",
                &label,
                b"</span>",
            ]
            .concat(),
        );
        if let Some(description) = &description {
            html.extend(
                [
                    b"<span class=\"wp-block-navigation-item__description\">".as_slice(),
                    plain(description)?,
                    b"</span>",
                ]
                .concat(),
            );
        }
        html.extend(b"</button>");
        if has_children {
            html.extend(
                [
                    b"<span class=\"wp-block-navigation__submenu-icon\">".as_slice(),
                    crate::navigation::SUBMENU_ICON,
                    b"</span>",
                ]
                .concat(),
            );
        }
    } else {
        html.extend(b"<a class=\"wp-block-navigation-item__content\"");
        if let Some(url) = string(block, "url").filter(|s| !s.is_empty() && s != b"0") {
            html.extend([b" href=\"".as_slice(), &content::esc_url(ctx, &url)?, b"\""].concat());
        }
        if active {
            html.extend(b" aria-current=\"page\"");
        }
        if boolean(block, "opensInNewTab", false) {
            html.extend(b" target=\"_blank\"  ");
        }
        if let Some(rel) = string(block, "rel") {
            html.extend([b" rel=\"".as_slice(), &escaped(ctx, &rel)?, b"\""].concat());
        } else if boolean(block, "nofollow", false) {
            html.extend(b" rel=\"nofollow\"");
        }
        if let Some(title) = string(block, "title") {
            html.extend([b" title=\"".as_slice(), &escaped(ctx, &title)?, b"\""].concat());
        }
        html.extend(
            [
                b"><span class=\"wp-block-navigation-item__label\">".as_slice(),
                &label,
                b"</span>",
            ]
            .concat(),
        );
        if let Some(description) =
            string(block, "description").filter(|s| !s.is_empty() && s != b"0")
        {
            html.extend(
                [
                    b"<span class=\"wp-block-navigation-item__description\">".as_slice(),
                    plain(&description)?,
                    b"</span>",
                ]
                .concat(),
            );
        }
        html.extend(b"</a>");
        if has_children && show {
            html.extend([b"<button aria-label=\"".as_slice(), &escaped(ctx, &aria)?, b"\" class=\"wp-block-navigation__submenu-icon wp-block-navigation-submenu__toggle\" aria-expanded=\"false\">", crate::navigation::SUBMENU_ICON, b"</button>"].concat());
        }
    }
    if has_children {
        if inner
            .windows(b"current-menu-item".len())
            .any(|s| s == b"current-menu-item")
        {
            let mut tags = wprs_html::tag_processor::TagProcessor::new(html.as_slice());
            if tags.next_tag(None) {
                tags.add_class(b"current-menu-ancestor");
            }
            html = tags.get_updated_html();
        }
        // Copy the overlay colours from the parent navigation's context into
        // the attributes, force colour support on the block type (for the rest
        // of the request) and run wp_apply_colors_support on them.
        let mut colored = block.clone();
        if matches!(colored.attrs, Value::Null) {
            colored.attrs = Value::Array(PhpArray::new());
        }
        let Value::Array(attrs) = &mut colored.attrs else {
            return unsupported("non-array navigation submenu attributes");
        };
        for (context_name, attr) in [
            ("overlayTextColor", "textColor"),
            ("overlayBackgroundColor", "backgroundColor"),
        ] {
            match context(ctx, context_name) {
                None => {}
                Some(value @ Value::String(_)) => {
                    attrs.insert(Key::from_bytes(attr.as_bytes().to_vec()), value);
                }
                Some(_) => return unsupported("non-string navigation overlay colors"),
            }
        }
        for (context_name, side) in [
            ("customOverlayTextColor", "text"),
            ("customOverlayBackgroundColor", "background"),
        ] {
            let Some(value) = context(ctx, context_name) else {
                continue;
            };
            if !matches!(value, Value::String(_)) {
                return unsupported("non-string navigation custom overlay colors");
            }
            let mut style = match attrs.get_bytes(b"style") {
                None => PhpArray::new(),
                Some(Value::Array(style)) => style.clone(),
                Some(_) => return unsupported("non-array navigation submenu style"),
            };
            let mut color = match style.get_bytes(b"color") {
                None => PhpArray::new(),
                Some(Value::Array(color)) => color.clone(),
                Some(_) => return unsupported("non-array navigation submenu color style"),
            };
            color.insert(Key::from_bytes(side.as_bytes().to_vec()), value);
            style.insert(Key::from_bytes(b"color".to_vec()), Value::Array(color));
            attrs.insert(Key::from_bytes(b"style".to_vec()), Value::Array(style));
        }
        ctx.theme_state()
            .features
            .get_mut::<SubmenuColorSupport>()
            .0 = true;
        let colors = crate::supports::colors(ctx, &colored)?;
        let mut container = b"wp-block-navigation__submenu-container".to_vec();
        if !colors.class.is_empty() {
            container.push(b' ');
            container.extend(&colors.class);
        }
        let attrs = crate::blocks::wrapper_attributes(ctx, block, &container, &colors.style, None)?;
        html.extend(wrap("ul", &attrs, &inner));
    }
    html.extend(b"</li>");
    Ok(html)
}
/// block_core_social_link_get_color_classes (without its leading space) and
/// block_core_social_link_get_color_styles, from the social-links context.
fn social_colors<C: ThemeContext>(ctx: &mut C) -> Result<(Vec<u8>, Vec<u8>), ThemeError> {
    let mut classes: Vec<Vec<u8>> = Vec::new();
    if let Some(color) = context(ctx, "iconColor") {
        classes.push(
            [
                b"has-".as_slice(),
                &crate::widgets::strval(&color)?,
                b"-color",
            ]
            .concat(),
        );
    }
    if let Some(color) = context(ctx, "iconBackgroundColor") {
        classes.push(
            [
                b"has-".as_slice(),
                &crate::widgets::strval(&color)?,
                b"-background-color",
            ]
            .concat(),
        );
    }
    let mut styles = Vec::new();
    if let Some(color) = context(ctx, "iconColorValue") {
        styles.extend([b"color:".as_slice(), &crate::widgets::strval(&color)?, b";"].concat());
    }
    if let Some(color) = context(ctx, "iconBackgroundColorValue") {
        styles.extend(
            [
                b"background-color:".as_slice(),
                &crate::widgets::strval(&color)?,
                b";",
            ]
            .concat(),
        );
    }
    Ok((classes.join(&b' '), styles))
}
pub fn social<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<Vec<u8>, ThemeError> {
    default_locale(ctx)?;
    let Some(mut url) = string(block, "url").filter(|s| !s.is_empty() && s != b"0") else {
        return Ok(Vec::new());
    };
    // Bare email addresses need antispambot's randomized encoding.
    if url.contains(&b'@') && !url.contains(&b':') {
        return unsupported("bare social email antispambot");
    }
    let scheme = url.iter().position(|b| *b == b':').is_some_and(|i| {
        i > 0
            && url[0].is_ascii_alphabetic()
            && url[..i]
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || b"+.-".contains(b))
    });
    if !scheme && !url.starts_with(b"//") && !url.starts_with(b"#") {
        url = [b"https://".as_slice(), &url].concat();
    }
    if ctx
        .hooks()
        .has("block_core_social_link_get_services", None, None)
        .to_bool()
    {
        return unsupported("custom social service callbacks");
    }
    static SERVICES: std::sync::OnceLock<serde_json::Value> = std::sync::OnceLock::new();
    let services = SERVICES.get_or_init(|| {
        serde_json::from_str(include_str!("social_services.json")).expect("pinned social services")
    });
    let service = string(block, "service").unwrap_or_else(|| b"Icon".to_vec());
    let service_name = std::str::from_utf8(&service)
        .map_err(|_| ThemeError::Unsupported("non-UTF8 social service".into()))?;
    let data = services.get(service_name).unwrap_or(&services["share"]);
    let label = string(block, "label").unwrap_or_default();
    let label = wprs_php::functions::trim_default(&label);
    let default_social_name;
    let label = if label.is_empty() || label == b"0" {
        let raw_name = data["name"].as_str().unwrap();
        let ctx_tr =
            wprs_feeds::i18n::translate_context(ctx, raw_name, "social link block variation name")?;
        default_social_name = if ctx_tr != raw_name {
            ctx_tr
        } else {
            wprs_feeds::i18n::translate(ctx, raw_name)?
        };
        default_social_name.as_bytes()
    } else {
        label
    };
    let label = match wprs_formatting::escaping::esc_html(ctx, label)
        .map_err(|e| ThemeError::Unsupported(format!("social label escaping: {e:?}")))?
    {
        Value::String(s) => s,
        _ => return unsupported("social label filter coercion"),
    };
    let (color_classes, color_styles) = social_colors(ctx)?;
    let classes = [
        b"wp-social-link wp-social-link-".as_slice(),
        &service,
        b" ",
        &color_classes,
    ]
    .concat();
    let attrs = crate::blocks::wrapper_attributes(ctx, block, &classes, &color_styles, None)?;
    let rel = string(block, "rel").unwrap_or_default();
    let open = context(ctx, "openInNewTab").is_some_and(|v| v.to_bool());
    let show = context(ctx, "showLabels").is_some_and(|v| v.to_bool());
    let mut html = [
        b"<li ".as_slice(),
        &attrs,
        b"><a href=\"",
        &content::esc_url(ctx, &url)?,
        b"\" class=\"wp-block-social-link-anchor\"",
    ]
    .concat();
    let rel = if open {
        [rel, b" noopener nofollow".to_vec()].concat()
    } else {
        rel
    };
    html.extend(b">");
    html.extend(data["icon"].as_str().unwrap().as_bytes());
    html.extend(
        [
            b"<span class=\"wp-block-social-link-label".as_slice(),
            if show { b"" } else { b" screen-reader-text" },
            b"\">",
            &label,
            b"</span></a></li>",
        ]
        .concat(),
    );
    let mut tags = wprs_html::tag_processor::TagProcessor::new(html);
    while tags.next_tag(None) {
        if tags.get_tag().as_deref() == Some(b"A") {
            if open || !rel.is_empty() {
                tags.set_attribute(
                    b"rel",
                    wprs_html::tag_processor::AttributeValue::Text(
                        wprs_php::functions::trim_default(&rel).to_vec(),
                    ),
                );
            }
            if open {
                tags.set_attribute(
                    b"target",
                    wprs_html::tag_processor::AttributeValue::Text(b"_blank".to_vec()),
                );
            }
            break;
        }
    }
    Ok(tags.get_updated_html())
}

/// block_core_shared_navigation_item_should_render(): a link to a post or
/// page renders only while that post is published.
pub fn should_render<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<bool, ThemeError> {
    let has_id = match attribute(block, &["id"]) {
        Some(Value::Int(_)) => true,
        Some(value @ Value::String(_)) => value.numeric_value().is_some(),
        Some(Value::Float(_)) => true,
        _ => false,
    };
    let is_post_type = string(block, "kind").as_deref() == Some(b"post-type")
        || matches!(string(block, "type").as_deref(), Some(b"post" | b"page"));
    if !(is_post_type && has_id) {
        return Ok(true);
    }
    if ctx
        .hooks()
        .has(
            "render_block_core_navigation_link_allowed_post_status",
            None,
            None,
        )
        .to_bool()
    {
        return unsupported("filtered navigation link post statuses");
    }
    let id = attribute(block, &["id"]).map_or(0, Value::to_int);
    let p = ctx.table_prefix();
    let rows = if id > 0 {
        ctx.query_column(&format!("SELECT post_status FROM {p}posts WHERE ID = {id}"))?
    } else {
        Vec::new()
    };
    Ok(rows.first().is_some_and(|status| status == b"publish"))
}

/// render_block_core_navigation_link's $is_active: the link's entity is the
/// queried object and that object has the link kind's property.
pub fn is_active<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<bool, ThemeError> {
    let main = ctx.theme_state().main.clone().unwrap_or_default();
    if main.flags.is_post_type_archive && string(block, "url").is_some_and(|u| !u.is_empty()) {
        return unsupported("navigation links on post type archives");
    }
    let id = match attribute(block, &["id"]) {
        Some(value) if value.to_bool() => value.to_int(),
        _ => return Ok(false),
    };
    let (object, queried_id) = wprs_query::wp_query::get_queried_object(ctx, &main)?;
    if queried_id != id {
        return Ok(false);
    }
    let kind = match string(block, "kind") {
        Some(kind) if !kind.is_empty() && kind != b"0" => {
            String::from_utf8_lossy(&kind).replace('-', "_")
        }
        _ => "post_type".to_string(),
    };
    Ok(match (kind.as_str(), object) {
        ("post_type", Some(wprs_query::wp_query::QueriedObject::Post(_))) => true,
        ("taxonomy", Some(wprs_query::wp_query::QueriedObject::Term(_))) => true,
        (_, Some(_)) => false,
        (_, None) => false,
    })
}

/// The dynamic blocks this module renders (their render_callback).
pub(crate) fn renderers<C: crate::ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    use crate::blocks::Renderer;
    vec![
        Renderer::new(b"core/home-link", |ctx, block, _| home(ctx, block)),
        Renderer::new(b"core/navigation-submenu", submenu),
        Renderer::new(b"core/social-link", |ctx, block, _| social(ctx, block)),
    ]
}
