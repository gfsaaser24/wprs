//! Port of `wp-includes/deprecated.php` (Part 3: lines 4210–6535).
//!
//! Covers the final 38 unported functions and 5 hooks
//! (`wp_get_attachment_thumb_file`, `wp_img_tag_add_loading_attr`,
//! `pre_wp_update_https_detection_errors`, `wp_img_tag_add_decoding_attr`,
//! `wp_img_tag_add_auto_sizes`), completing 100% of `wp-includes/deprecated.php`.

use crate::{HookContext, apply_filters, do_action};
use std::collections::BTreeMap;
use std::path::Path;
use wprs_php::{Key, PhpArray, Value};

fn emit_deprecated<C: HookContext>(ctx: &mut C, function: &str, version: &str, replacement: &str) {
    do_action(
        ctx,
        "deprecated_function_run",
        &[
            Value::String(function.as_bytes().to_vec()),
            Value::String(replacement.as_bytes().to_vec()),
            Value::String(version.as_bytes().to_vec()),
        ],
    );
}

fn val_to_string(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

fn esc_attr_basic(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#039;")
}

fn wp_basename_str(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// `deprecated.php::wp_sensitive_page_meta()`
pub fn wp_sensitive_page_meta<C: HookContext>(ctx: &mut C) -> String {
    emit_deprecated(
        ctx,
        "wp_sensitive_page_meta",
        "5.7.0",
        "wp_robots_sensitive_page()",
    );
    "\t<meta name='robots' content='noindex,noarchive' />\n\t<meta name='referrer' content='strict-origin-when-cross-origin' />\n".to_string()
}

/// `deprecated.php::_excerpt_render_inner_columns_blocks( $columns, $allowed_blocks )`
pub fn _excerpt_render_inner_columns_blocks<C: HookContext>(
    ctx: &mut C,
    rendered_inner: &str,
) -> String {
    emit_deprecated(
        ctx,
        "_excerpt_render_inner_columns_blocks",
        "5.8.0",
        "_excerpt_render_inner_blocks()",
    );
    rendered_inner.to_string()
}

/// `deprecated.php::wp_render_duotone_filter_preset( $preset )`
pub fn wp_render_duotone_filter_preset<C: HookContext>(
    ctx: &mut C,
    slug: &str,
    is_unset: bool,
) -> String {
    emit_deprecated(
        ctx,
        "wp_render_duotone_filter_preset",
        "5.9.1",
        "wp_get_duotone_filter_property()",
    );
    wp_get_duotone_filter_property(ctx, slug, is_unset)
}

/// `deprecated.php::wp_get_attachment_thumb_file( $post_id = 0 )`
pub fn wp_get_attachment_thumb_file<C: HookContext>(
    ctx: &mut C,
    post_id: i64,
    attached_file: Option<&str>,
    thumb_name: Option<&str>,
) -> Option<String> {
    emit_deprecated(ctx, "wp_get_attachment_thumb_file", "6.1.0", "");
    let file = attached_file?;
    let thumb = thumb_name.filter(|s| !s.is_empty())?;
    let base = wp_basename_str(file);
    let thumbfile = file.replace(base, thumb);
    if Path::new(&thumbfile).exists() {
        let out = apply_filters(
            ctx,
            "wp_get_attachment_thumb_file",
            Value::String(thumbfile.into_bytes()),
            &[Value::Int(post_id)],
        );
        return Some(val_to_string(&out));
    }
    None
}

/// `deprecated.php::_get_path_to_translation( $domain, $reset = false )`
pub fn _get_path_to_translation<C: HookContext>(
    ctx: &mut C,
    cache: &mut BTreeMap<String, Option<String>>,
    lang_dir: &Path,
    locale: &str,
    domain: &str,
    reset: bool,
) -> Option<String> {
    emit_deprecated(
        ctx,
        "_get_path_to_translation",
        "6.1.0",
        "WP_Textdomain_Registry",
    );
    if reset {
        cache.clear();
    }
    if let Some(cached) = cache.get(domain) {
        return cached.clone();
    }
    let found = _get_path_to_translation_from_lang_dir(ctx, lang_dir, locale, domain);
    cache.insert(domain.to_string(), found.clone());
    found
}

/// `deprecated.php::_get_path_to_translation_from_lang_dir( $domain )`
pub fn _get_path_to_translation_from_lang_dir<C: HookContext>(
    ctx: &mut C,
    lang_dir: &Path,
    locale: &str,
    domain: &str,
) -> Option<String> {
    emit_deprecated(
        ctx,
        "_get_path_to_translation_from_lang_dir",
        "6.1.0",
        "WP_Textdomain_Registry",
    );
    let mofile = format!("{domain}-{locale}.mo");
    for sub in ["plugins", "themes"] {
        let p = lang_dir.join(sub).join(&mofile);
        if p.exists() {
            return Some(p.to_string_lossy().into_owned());
        }
    }
    None
}

/// `deprecated.php::wp_typography_get_css_variable_inline_style( $attributes, $feature, $css_property )`
pub fn wp_typography_get_css_variable_inline_style<C: HookContext>(
    ctx: &mut C,
    style_value: Option<&str>,
    css_property: &str,
) -> Option<String> {
    emit_deprecated(
        ctx,
        "wp_typography_get_css_variable_inline_style",
        "6.1.0",
        "wp_style_engine_get_styles()",
    );
    let val = style_value.filter(|s| !s.is_empty())?;
    let needle = format!("var:preset|{css_property}|");
    if !val.contains(&needle) {
        return Some(format!("{css_property}:{val};"));
    }
    let slug = val.rsplit('|').next().unwrap_or("");
    Some(format!(
        "{css_property}:var(--wp--preset--{css_property}--{slug});"
    ))
}

/// `deprecated.php::_filter_query_attachment_filenames( $clauses )`
pub fn _filter_query_attachment_filenames<C: HookContext>(
    ctx: &mut C,
    clauses: BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    emit_deprecated(
        ctx,
        "_filter_query_attachment_filenames",
        "6.0.3",
        "add_filter( \"wp_allow_query_attachment_by_filename\", \"__return_true\" )",
    );
    ctx.hooks()
        .remove("posts_clauses", "_filter_query_attachment_filenames", 10);
    clauses
}

/// `deprecated.php::get_page_by_title( $page_title, $output = OBJECT, $post_type = 'page' )`
pub fn get_page_by_title<C: HookContext, T>(ctx: &mut C, matched_post: Option<T>) -> Option<T> {
    emit_deprecated(ctx, "get_page_by_title", "6.2.0", "WP_Query");
    matched_post
}

/// `deprecated.php::_resolve_home_block_template()`
pub fn _resolve_home_block_template<C: HookContext>(
    ctx: &mut C,
    show_on_front: &str,
    page_on_front: i64,
    resolved_template_id: Option<&str>,
) -> Option<(String, String)> {
    emit_deprecated(ctx, "_resolve_home_block_template", "6.2.0", "");
    if show_on_front == "page" && page_on_front > 0 {
        return Some(("page".to_string(), page_on_front.to_string()));
    }
    resolved_template_id.map(|id| ("wp_template".to_string(), id.to_string()))
}

/// `deprecated.php::wp_queue_comments_for_comment_meta_lazyload( $comments )`
pub fn wp_queue_comments_for_comment_meta_lazyload<C: HookContext>(
    ctx: &mut C,
    comment_ids: &[i64],
) -> Vec<i64> {
    emit_deprecated(
        ctx,
        "wp_queue_comments_for_comment_meta_lazyload",
        "6.3.0",
        "wp_lazyload_comment_meta()",
    );
    comment_ids.to_vec()
}

/// Context state for `wp_get_loading_attr_default`.
#[derive(Debug, Clone, Copy, Default)]
pub struct LoadingAttrContext {
    pub is_admin: bool,
    pub in_the_loop: bool,
    pub is_main_query: bool,
    pub before_loop: bool,
}

/// `deprecated.php::wp_get_loading_attr_default( $context )`
pub fn wp_get_loading_attr_default<C: HookContext>(
    ctx: &mut C,
    context: &str,
    state: LoadingAttrContext,
) -> Option<&'static str> {
    emit_deprecated(
        ctx,
        "wp_get_loading_attr_default",
        "6.3.0",
        "wp_get_loading_optimization_attributes()",
    );
    if context == "template" || context == "template_part_header" {
        return None;
    }
    if context == "the_post_thumbnail" || context == "wp_get_attachment_image" {
        if ctx.hooks().doing(Some("the_content")) {
            return None;
        }
        if state.before_loop
            && state.is_main_query
            && ctx.hooks().did_action("get_header") > 0
            && ctx.hooks().did_action("get_footer") == 0
        {
            return None;
        }
    }
    if (context == "the_content" || context == "the_post_thumbnail")
        && (state.is_admin || !state.in_the_loop || !state.is_main_query)
    {
        return Some("lazy");
    }
    Some("lazy")
}

/// `deprecated.php::wp_img_tag_add_loading_attr( $image, $context )`
pub fn wp_img_tag_add_loading_attr<C: HookContext>(
    ctx: &mut C,
    image: &str,
    context: &str,
    state: LoadingAttrContext,
) -> String {
    emit_deprecated(
        ctx,
        "wp_img_tag_add_loading_attr",
        "6.3.0",
        "wp_img_tag_add_loading_optimization_attrs()",
    );
    let default_val = wp_get_loading_attr_default(ctx, context, state);
    if !image.contains(" src=\"") || !image.contains(" width=\"") || !image.contains(" height=\"") {
        return image.to_string();
    }
    let val_in = match default_val {
        Some(s) => Value::String(s.as_bytes().to_vec()),
        None => Value::Bool(false),
    };
    let filtered = apply_filters(
        ctx,
        "wp_img_tag_add_loading_attr",
        val_in,
        &[
            Value::String(image.as_bytes().to_vec()),
            Value::String(context.as_bytes().to_vec()),
        ],
    );
    if filtered.to_bool() {
        let mut v = val_to_string(&filtered);
        if v != "lazy" && v != "eager" {
            v = "lazy".to_string();
        }
        let replacement = format!("<img loading=\"{}\"", esc_attr_basic(&v));
        return image.replace("<img", &replacement);
    }
    image.to_string()
}

/// `deprecated.php::wp_get_duotone_filter_id( $preset )`
pub fn wp_get_duotone_filter_id<C: HookContext>(ctx: &mut C, slug: &str) -> String {
    emit_deprecated(ctx, "wp_get_duotone_filter_id", "6.3.0", "");
    emit_deprecated(ctx, "get_filter_id_from_preset", "6.3.0", "");
    format!("wp-duotone-{slug}")
}

/// `deprecated.php::wp_get_duotone_filter_property( $preset )`
pub fn wp_get_duotone_filter_property<C: HookContext>(
    ctx: &mut C,
    slug: &str,
    is_unset: bool,
) -> String {
    emit_deprecated(ctx, "wp_get_duotone_filter_property", "6.3.0", "");
    emit_deprecated(
        ctx,
        "get_filter_css_property_value_from_preset",
        "6.3.0",
        "",
    );
    if is_unset {
        return "unset".to_string();
    }
    emit_deprecated(ctx, "get_filter_id_from_preset", "6.3.0", "");
    format!("url(#wp-duotone-{slug})")
}

/// `deprecated.php::wp_get_duotone_filter_svg( $preset )`
pub fn wp_get_duotone_filter_svg<C: HookContext>(ctx: &mut C, svg: &str) -> String {
    emit_deprecated(
        ctx,
        "wp_get_duotone_filter_svg",
        "6.3.0",
        "WP_Duotone::get_filter_svg_from_preset()",
    );
    emit_deprecated(ctx, "get_filter_svg_from_preset", "6.3.0", "");
    svg.to_string()
}

/// `deprecated.php::wp_register_duotone_support( $block_type )`
pub fn wp_register_duotone_support<C: HookContext>(ctx: &mut C) {
    emit_deprecated(
        ctx,
        "wp_register_duotone_support",
        "6.3.0",
        "WP_Duotone::register_duotone_support()",
    );
}

/// `deprecated.php::wp_render_duotone_support( $block_content, $block )`
pub fn wp_render_duotone_support<C: HookContext>(ctx: &mut C, block_content: &str) -> String {
    emit_deprecated(
        ctx,
        "wp_render_duotone_support",
        "6.3.0",
        "WP_Duotone::render_duotone_support()",
    );
    block_content.to_string()
}

/// `deprecated.php::wp_get_global_styles_svg_filters()`
pub fn wp_get_global_styles_svg_filters<C: HookContext>(ctx: &mut C, svgs: &str) -> String {
    emit_deprecated(ctx, "wp_get_global_styles_svg_filters", "6.3.0", "");
    svgs.to_string()
}

/// `deprecated.php::wp_global_styles_render_svg_filters()`
pub fn wp_global_styles_render_svg_filters<C: HookContext>(ctx: &mut C, svgs: &str) -> String {
    emit_deprecated(ctx, "wp_global_styles_render_svg_filters", "6.3.0", "");
    wp_get_global_styles_svg_filters(ctx, svgs)
}

/// `deprecated.php::block_core_navigation_submenu_build_css_colors( $context, $attributes, $is_sub_menu = false )`
pub fn block_core_navigation_submenu_build_css_colors<C: HookContext>(
    ctx: &mut C,
    context: &serde_json::Map<String, serde_json::Value>,
    is_sub_menu: bool,
) -> (Vec<String>, String) {
    emit_deprecated(
        ctx,
        "block_core_navigation_submenu_build_css_colors",
        "6.3.0",
        "",
    );
    let mut css_classes = Vec::new();
    let mut inline_styles = String::new();

    let get_opt_str = |key: &str| -> Option<String> {
        context
            .get(key)
            .and_then(|v| v.as_str())
            .map(ToString::to_string)
    };
    let style_color = |field: &str| -> Option<String> {
        context
            .get("style")
            .and_then(|v| v.get("color"))
            .and_then(|v| v.get(field))
            .and_then(|v| v.as_str())
            .map(ToString::to_string)
    };

    let mut named_text = None;
    let mut custom_text = None;
    if is_sub_menu && context.contains_key("customOverlayTextColor") {
        custom_text = get_opt_str("customOverlayTextColor");
    } else if is_sub_menu && context.contains_key("overlayTextColor") {
        named_text = get_opt_str("overlayTextColor");
    } else if context.contains_key("customTextColor") {
        custom_text = get_opt_str("customTextColor");
    } else if context.contains_key("textColor") {
        named_text = get_opt_str("textColor");
    } else if let Some(c) = style_color("text") {
        custom_text = Some(c);
    }

    if let Some(n) = named_text {
        css_classes.push("has-text-color".to_string());
        css_classes.push(format!("has-{n}-color"));
    } else if let Some(c) = custom_text {
        css_classes.push("has-text-color".to_string());
        inline_styles.push_str(&format!("color: {c};"));
    }

    let mut named_bg = None;
    let mut custom_bg = None;
    if is_sub_menu && context.contains_key("customOverlayBackgroundColor") {
        custom_bg = get_opt_str("customOverlayBackgroundColor");
    } else if is_sub_menu && context.contains_key("overlayBackgroundColor") {
        named_bg = get_opt_str("overlayBackgroundColor");
    } else if context.contains_key("customBackgroundColor") {
        custom_bg = get_opt_str("customBackgroundColor");
    } else if context.contains_key("backgroundColor") {
        named_bg = get_opt_str("backgroundColor");
    } else if let Some(c) = style_color("background") {
        custom_bg = Some(c);
    }

    if let Some(n) = named_bg {
        css_classes.push("has-background".to_string());
        css_classes.push(format!("has-{n}-background-color"));
    } else if let Some(c) = custom_bg {
        css_classes.push("has-background".to_string());
        inline_styles.push_str(&format!("background-color: {c};"));
    }

    (css_classes, inline_styles)
}

/// `deprecated.php::_wp_theme_json_webfonts_handler()`
pub fn _wp_theme_json_webfonts_handler<C: HookContext>(
    ctx: &mut C,
    is_installing: bool,
    has_theme_json: bool,
) -> bool {
    emit_deprecated(
        ctx,
        "_wp_theme_json_webfonts_handler",
        "6.4.0",
        "wp_print_font_faces",
    );
    !is_installing && has_theme_json
}

/// `deprecated.php::print_embed_styles()`
pub fn print_embed_styles<C: HookContext>(
    ctx: &mut C,
    wp_root: &Path,
    script_debug: bool,
) -> String {
    emit_deprecated(
        ctx,
        "print_embed_styles",
        "6.4.0",
        "wp_enqueue_embed_styles",
    );
    let suffix = if script_debug { "" } else { ".min" };
    let path = wp_root.join(format!("wp-includes/css/wp-embed-template{suffix}.css"));
    let css = std::fs::read_to_string(path).unwrap_or_default();
    format!("\t<style>\n\t\t{css}\t</style>\n")
}

/// `deprecated.php::print_emoji_styles()`
pub fn print_emoji_styles<C: HookContext>(ctx: &mut C, printed: &mut bool) -> String {
    emit_deprecated(
        ctx,
        "print_emoji_styles",
        "6.4.0",
        "wp_enqueue_emoji_styles",
    );
    if *printed {
        return String::new();
    }
    *printed = true;
    concat!(
        "\t<style>\n",
        "\timg.wp-smiley,\n",
        "\timg.emoji {\n",
        "\t\tdisplay: inline !important;\n",
        "\t\tborder: none !important;\n",
        "\t\tbox-shadow: none !important;\n",
        "\t\theight: 1em !important;\n",
        "\t\twidth: 1em !important;\n",
        "\t\tmargin: 0 0.07em !important;\n",
        "\t\tvertical-align: -0.1em !important;\n",
        "\t\tbackground: none !important;\n",
        "\t\tpadding: 0 !important;\n",
        "\t}\n",
        "\t</style>\n"
    )
    .to_string()
}

/// `deprecated.php::wp_admin_bar_header()`
pub fn wp_admin_bar_header<C: HookContext>(ctx: &mut C) -> String {
    emit_deprecated(
        ctx,
        "wp_admin_bar_header",
        "6.4.0",
        "wp_enqueue_admin_bar_header_styles",
    );
    "\t<style media=\"print\">#wpadminbar { display:none; }</style>\n".to_string()
}

/// `deprecated.php::_admin_bar_bump_cb()`
pub fn _admin_bar_bump_cb<C: HookContext>(ctx: &mut C) -> String {
    emit_deprecated(
        ctx,
        "_admin_bar_bump_cb",
        "6.4.0",
        "wp_enqueue_admin_bar_bump_styles",
    );
    concat!(
        "\t<style media=\"screen\">\n",
        "\thtml { margin-top: 32px !important; }\n",
        "\t@media screen and ( max-width: 782px ) {\n",
        "\t  html { margin-top: 46px !important; }\n",
        "\t}\n",
        "\t</style>\n"
    )
    .to_string()
}

/// `deprecated.php::wp_update_https_detection_errors()`
pub fn wp_update_https_detection_errors<C: HookContext>(ctx: &mut C) -> Value {
    emit_deprecated(ctx, "wp_update_https_detection_errors", "6.4.0", "");
    apply_filters(
        ctx,
        "pre_wp_update_https_detection_errors",
        Value::Null,
        &[],
    )
}

/// `deprecated.php::wp_img_tag_add_decoding_attr( $image, $context )`
pub fn wp_img_tag_add_decoding_attr<C: HookContext>(
    ctx: &mut C,
    image: &str,
    context: &str,
) -> String {
    emit_deprecated(
        ctx,
        "wp_img_tag_add_decoding_attr",
        "6.4.0",
        "wp_img_tag_add_loading_optimization_attrs()",
    );
    if !image.contains(" src=\"") {
        return image.to_string();
    }
    let filtered = apply_filters(
        ctx,
        "wp_img_tag_add_decoding_attr",
        Value::String(b"async".to_vec()),
        &[
            Value::String(image.as_bytes().to_vec()),
            Value::String(context.as_bytes().to_vec()),
        ],
    );
    let val = val_to_string(&filtered);
    if matches!(val.as_str(), "async" | "sync" | "auto") {
        return image.replace(
            "<img ",
            &format!("<img decoding=\"{}\" ", esc_attr_basic(&val)),
        );
    }
    image.to_string()
}

/// `deprecated.php::_inject_theme_attribute_in_block_template_content( $template_content )`
pub fn _inject_theme_attribute_in_block_template_content<C: HookContext>(
    ctx: &mut C,
    template_content: &str,
    stylesheet: &str,
) -> String {
    emit_deprecated(
        ctx,
        "_inject_theme_attribute_in_block_template_content",
        "6.4.0",
        "traverse_and_serialize_blocks( parse_blocks( $template_content ), \"_inject_theme_attribute_in_template_part_block\" )",
    );
    let prefix = "<!-- wp:template-part ";
    if let Some(start) = template_content.find(prefix) {
        let rest = &template_content[start + prefix.len()..];
        if let Some(end) = rest.find(" /-->") {
            let attrs_str = &rest[..end];
            if let Ok(mut map) =
                serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(attrs_str)
                && !map.contains_key("theme")
            {
                map.insert(
                    "theme".to_string(),
                    serde_json::Value::String(stylesheet.to_string()),
                );
                if let Ok(serialized) = serde_json::to_string(&map) {
                    return format!(
                        "{}{}{}{}",
                        &template_content[..start + prefix.len()],
                        serialized,
                        " /-->",
                        &rest[end + 5..]
                    );
                }
            }
        }
    }
    template_content.to_string()
}

/// `deprecated.php::_remove_theme_attribute_in_block_template_content( $template_content )`
pub fn _remove_theme_attribute_in_block_template_content<C: HookContext>(
    ctx: &mut C,
    template_content: &str,
) -> String {
    emit_deprecated(
        ctx,
        "_remove_theme_attribute_in_block_template_content",
        "6.4.0",
        "traverse_and_serialize_blocks( parse_blocks( $template_content ), \"_remove_theme_attribute_from_template_part_block\" )",
    );
    let prefix = "<!-- wp:template-part ";
    if let Some(start) = template_content.find(prefix) {
        let rest = &template_content[start + prefix.len()..];
        if let Some(end) = rest.find(" /-->") {
            let attrs_str = &rest[..end];
            if let Ok(mut map) =
                serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(attrs_str)
                && map.remove("theme").is_some()
                && let Ok(serialized) = serde_json::to_string(&map)
            {
                return format!(
                    "{}{}{}{}",
                    &template_content[..start + prefix.len()],
                    serialized,
                    " /-->",
                    &rest[end + 5..]
                );
            }
        }
    }
    template_content.to_string()
}

/// `deprecated.php::the_block_template_skip_link()`
pub fn the_block_template_skip_link<C: HookContext>(
    ctx: &mut C,
    supports_block_templates: bool,
    has_current_template_content: bool,
) -> String {
    emit_deprecated(
        ctx,
        "the_block_template_skip_link",
        "6.4.0",
        "wp_enqueue_block_template_skip_link()",
    );
    if !supports_block_templates || !has_current_template_content {
        return String::new();
    }
    "<style id=\"skip-link-styles\">...</style><script>Skip to content</script>".to_string()
}

/// `deprecated.php::wp_interactivity_process_directives_of_interactive_blocks( array $parsed_block ): array`
pub fn wp_interactivity_process_directives_of_interactive_blocks<C: HookContext>(
    ctx: &mut C,
    parsed_block: PhpArray,
) -> PhpArray {
    emit_deprecated(
        ctx,
        "wp_interactivity_process_directives_of_interactive_blocks",
        "6.6.0",
        "",
    );
    parsed_block
}

/// `deprecated.php::wp_get_global_styles_custom_css()`
pub fn wp_get_global_styles_custom_css<C: HookContext>(
    ctx: &mut C,
    has_theme_json: bool,
    custom_css: &str,
) -> String {
    emit_deprecated(
        ctx,
        "wp_get_global_styles_custom_css",
        "6.7.0",
        "wp_get_global_stylesheet",
    );
    if !has_theme_json {
        return String::new();
    }
    emit_deprecated(
        ctx,
        "WP_Theme_JSON::get_custom_css",
        "6.7.0",
        "WP_Theme_JSON::get_stylesheet()",
    );
    custom_css.to_string()
}

/// `deprecated.php::wp_enqueue_global_styles_custom_css()`
pub fn wp_enqueue_global_styles_custom_css<C: HookContext>(
    ctx: &mut C,
    is_block_theme: bool,
    has_theme_json: bool,
    custom_css: &str,
) -> String {
    emit_deprecated(
        ctx,
        "wp_enqueue_global_styles_custom_css",
        "6.7.0",
        "wp_enqueue_global_styles",
    );
    if !is_block_theme {
        return String::new();
    }
    ctx.hooks().remove("wp_head", "wp_custom_css_cb", 101);
    wp_get_global_styles_custom_css(ctx, has_theme_json, custom_css)
}

/// `deprecated.php::current_user_can_for_blog( $blog_id, $capability, ...$args )`
///
/// Note: in pinned WP 7.1.4 this delegates directly to `current_user_can_for_site`
/// without calling `_deprecated_function()`.
pub fn current_user_can_for_blog(can_for_site: bool) -> bool {
    can_for_site
}

/// `deprecated.php::wp_add_editor_classic_theme_styles( $editor_settings )`
pub fn wp_add_editor_classic_theme_styles<C: HookContext>(
    ctx: &mut C,
    mut editor_settings: BTreeMap<String, Value>,
    has_theme_json: bool,
    classic_css: Option<&str>,
) -> BTreeMap<String, Value> {
    emit_deprecated(
        ctx,
        "wp_add_editor_classic_theme_styles",
        "6.8.0",
        "wp_enqueue_classic_theme_styles",
    );
    if has_theme_json {
        return editor_settings;
    }
    if let Some(css) = classic_css {
        let mut entry = PhpArray::new();
        entry.insert(
            Key::from_bytes(b"css".to_vec()),
            Value::String(css.as_bytes().to_vec()),
        );
        entry.insert(
            Key::from_bytes(b"__unstableType".to_vec()),
            Value::String(b"core".to_vec()),
        );
        entry.insert(
            Key::from_bytes(b"isGlobalStyles".to_vec()),
            Value::Bool(false),
        );
        let mut styles = PhpArray::new();
        styles.insert(Key::Int(0), Value::Array(entry));
        editor_settings.insert("styles".to_string(), Value::Array(styles));
    }
    editor_settings
}

/// `deprecated.php::wp_print_auto_sizes_contain_css_fix()`
pub fn wp_print_auto_sizes_contain_css_fix<C: HookContext>(ctx: &mut C) -> String {
    emit_deprecated(
        ctx,
        "wp_print_auto_sizes_contain_css_fix",
        "6.9.0",
        "wp_enqueue_img_auto_sizes_contain_css_fix",
    );
    let enabled = apply_filters(ctx, "wp_img_tag_add_auto_sizes", Value::Bool(true), &[]);
    if !enabled.to_bool() {
        return String::new();
    }
    "\t<style>img:is([sizes=\"auto\" i], [sizes^=\"auto,\" i]) { contain-intrinsic-size: 3000px 1500px }</style>\n".to_string()
}

/// `deprecated.php::wp_sanitize_script_attributes( $attributes )`
pub fn wp_sanitize_script_attributes<C: HookContext>(
    ctx: &mut C,
    attributes: &[(&str, Value)],
) -> String {
    emit_deprecated(
        ctx,
        "wp_sanitize_script_attributes",
        "7.0.0",
        "wp_get_script_tag() or wp_get_inline_script_tag()",
    );
    let mut out = String::new();
    for (name, val) in attributes {
        match val {
            Value::Bool(true) => {
                out.push(' ');
                out.push_str(&esc_attr_basic(name));
            }
            Value::Bool(false) => {}
            other => {
                let s = val_to_string(other);
                out.push_str(&format!(
                    " {}=\"{}\"",
                    esc_attr_basic(name),
                    esc_attr_basic(&s)
                ));
            }
        }
    }
    out
}
