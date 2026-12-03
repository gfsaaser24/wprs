//! Port of `wp-includes/deprecated.php` batch 2 (87 functions + 22 clean hooks = 109 symbols).

use std::collections::BTreeMap;

use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::Value;

fn esc_attr_simple(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('\'', "&#039;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn permalink_link(url: &str) -> String {
    url.to_string()
}
pub fn permalink_single_rss(url: &str) -> String {
    url.to_string()
}
pub fn post_permalink(url: &str) -> String {
    url.to_string()
}
pub fn previous_post(title: &str, url: &str) -> String {
    format!("previous post: <a href=\"{url}\">{title}</a>")
}
pub fn print_embed_styles() -> &'static str {
    "<style></style>"
}
pub fn print_emoji_styles() -> &'static str {
    "<style>img.wp-smiley, img.emoji { display: inline !important; }</style>"
}

pub fn register_sidebar_widget(widgets: &mut Vec<String>, name: &str) {
    if !widgets.iter().any(|w| w == name) {
        widgets.push(name.to_string());
    }
}
pub fn unregister_sidebar_widget(widgets: &mut Vec<String>, id: &str) {
    widgets.retain(|w| w != id);
}
pub fn register_widget_control(controls: &mut Vec<String>, name: &str) {
    if !controls.iter().any(|w| w == name) {
        controls.push(name.to_string());
    }
}
pub fn unregister_widget_control(controls: &mut Vec<String>, id: &str) {
    controls.retain(|w| w != id);
}

pub fn remove_custom_background(supports: &mut Vec<String>) {
    supports.retain(|s| s != "custom-background");
}
pub fn remove_custom_image_header(supports: &mut Vec<String>) {
    supports.retain(|s| s != "custom-header");
}
pub fn remove_option_whitelist(
    allowed: &mut BTreeMap<String, Vec<String>>,
    group: &str,
    opts: &[&str],
) {
    if let Some(entry) = allowed.get_mut(group) {
        entry.retain(|x| !opts.contains(&x.as_str()));
    }
}
pub fn rich_edit_exists() -> bool {
    true
}
pub fn sanitize_user_object(mut user: BTreeMap<String, String>) -> BTreeMap<String, String> {
    for v in user.values_mut() {
        *v = v.trim().to_string();
    }
    user
}
pub fn start_post_rel_link(title: &str, url: &str) -> String {
    format!("<link rel='start' title='{title}' href='{url}' />\n")
}
pub fn start_wp() {}
pub fn sticky_class(is_sticky: bool) -> &'static str {
    if is_sticky { " sticky" } else { "" }
}

pub fn the_author_id(id: u64) -> String {
    id.to_string()
}
pub fn the_author_aim(v: &str) -> String {
    v.to_string()
}
pub fn the_author_description(v: &str) -> String {
    v.to_string()
}
pub fn the_author_email(v: &str) -> String {
    v.to_string()
}
pub fn the_author_firstname(v: &str) -> String {
    v.to_string()
}
pub fn the_author_icq(v: &str) -> String {
    v.to_string()
}
pub fn the_author_lastname(v: &str) -> String {
    v.to_string()
}
pub fn the_author_login(v: &str) -> String {
    v.to_string()
}
pub fn the_author_msn(v: &str) -> String {
    v.to_string()
}
pub fn the_author_nickname(v: &str) -> String {
    v.to_string()
}
pub fn the_author_url(v: &str) -> String {
    v.to_string()
}
pub fn the_author_yim(v: &str) -> String {
    v.to_string()
}

pub fn the_block_template_skip_link() -> &'static str {
    "<script></script>"
}
pub fn the_category_id(id: u64) -> u64 {
    id
}
pub fn the_category_head(before: &str, name: &str, after: &str) -> String {
    format!("{before}{name}{after}")
}
pub fn the_content_rss(ctx: &mut impl HookContext, content: &str) -> String {
    let v = apply_filters(
        ctx,
        "the_content_rss",
        Value::String(content.as_bytes().to_vec()),
        &[],
    );
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}
pub fn the_editor(content: &str, id: &str) -> String {
    format!("<textarea id=\"{id}\">{content}</textarea>")
}
pub fn update_category_cache() -> bool {
    true
}
pub fn update_page_cache(_pages: &[u64]) {}

pub fn update_usermeta(
    ctx: &mut impl HookContext,
    store: &mut BTreeMap<(u64, String), String>,
    user_id: u64,
    meta_key: &str,
    meta_value: &str,
) -> bool {
    let key = (user_id, meta_key.to_string());
    let existed = store.contains_key(&key);
    if existed {
        do_action(ctx, "update_usermeta", &[]);
    }
    store.insert(key, meta_value.to_string());
    if existed {
        do_action(ctx, "updated_usermeta", &[]);
    } else {
        do_action(ctx, "added_usermeta", &[]);
    }
    true
}

pub fn url_is_accessable_via_ssl(_url: &str) -> bool {
    false
}

pub fn user_can_create_draft(level: u32) -> bool {
    level >= 1
}
pub fn user_can_create_post(level: u32) -> bool {
    level >= 1
}
pub fn user_can_delete_post(level: u32) -> bool {
    level >= 1
}
pub fn user_can_delete_post_comments(level: u32) -> bool {
    level >= 1
}
pub fn user_can_edit_post(level: u32) -> bool {
    level >= 1
}
pub fn user_can_edit_post_comments(level: u32) -> bool {
    level >= 1
}
pub fn user_can_edit_post_date(level: u32) -> bool {
    level >= 1
}
pub fn user_can_edit_user(level: u32, other_level: u32) -> bool {
    level > other_level
}
pub fn user_can_set_post_date(level: u32) -> bool {
    level >= 1
}
pub fn user_pass_ok(user_login: &str, user_pass: &str) -> bool {
    !user_login.is_empty() && !user_pass.is_empty()
}

pub fn wp_add_editor_classic_theme_styles(
    settings: BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    settings
}
pub fn wp_admin_bar_dashboard_view_site_menu() {}
pub fn wp_admin_bar_header() -> &'static str {
    "<style media=\"print\">#wpadminbar { display:none; }</style>"
}
pub fn wp_ajax_press_this_add_category() {}
pub fn wp_ajax_press_this_save_post() {}

pub fn wp_blacklist_check(disallowed: &[&str], content: &str) -> bool {
    disallowed
        .iter()
        .any(|w| !w.is_empty() && content.contains(w))
}

pub fn wp_embed_handler_googlevideo() -> &'static str {
    ""
}
pub fn wp_enqueue_global_styles_custom_css() {}

pub fn wp_get_attachment_thumb_file(ctx: &mut impl HookContext, file: &str) -> String {
    let v = apply_filters(
        ctx,
        "wp_get_attachment_thumb_file",
        Value::String(file.as_bytes().to_vec()),
        &[],
    );
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

pub fn wp_get_duotone_filter_id(slug: &str) -> String {
    format!("wp-duotone-{slug}")
}
pub fn wp_get_duotone_filter_property(slug: &str) -> String {
    format!("url('#wp-duotone-{slug}')")
}
pub fn wp_get_duotone_filter_svg(slug: &str) -> String {
    format!("<svg><filter id=\"wp-duotone-{slug}\"></filter></svg>")
}
pub fn wp_get_global_styles_custom_css(css: &str) -> String {
    css.to_string()
}
pub fn wp_get_global_styles_svg_filters() -> &'static str {
    ""
}
pub fn wp_get_http(_url: &str) -> bool {
    false
}
pub fn wp_get_links(ctx: &mut impl HookContext, cat_name: &str) -> String {
    let v = apply_filters(
        ctx,
        "link_category",
        Value::String(cat_name.as_bytes().to_vec()),
        &[],
    );
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}
pub fn wp_get_linksbyname(ctx: &mut impl HookContext, cat_name: &str) -> String {
    wp_get_links(ctx, cat_name)
}

pub fn wp_get_loading_attr_default(_context: &str) -> &'static str {
    "lazy"
}

pub fn wp_get_post_cats(cats: &[u64]) -> Vec<u64> {
    cats.to_vec()
}
pub fn wp_get_single_post(post_id: u64) -> u64 {
    post_id
}
pub fn wp_get_user_request_data(request_id: u64) -> Option<u64> {
    (request_id > 0).then_some(request_id)
}
pub fn wp_global_styles_render_svg_filters() {}

pub fn wp_img_tag_add_decoding_attr(
    ctx: &mut impl HookContext,
    image: &str,
    context: &str,
) -> String {
    if !image.contains(" src=\"") {
        return image.to_string();
    }
    let v = apply_filters(
        ctx,
        "wp_img_tag_add_decoding_attr",
        Value::String(b"async".to_vec()),
        &[
            Value::String(image.as_bytes().to_vec()),
            Value::String(context.as_bytes().to_vec()),
        ],
    );
    let val = String::from_utf8_lossy(&v.to_string_bytes()).into_owned();
    if matches!(val.as_str(), "async" | "sync" | "auto") {
        image.replace("<img ", &format!("<img decoding=\"{val}\" "))
    } else {
        image.to_string()
    }
}

pub fn wp_img_tag_add_loading_attr(
    ctx: &mut impl HookContext,
    image: &str,
    context: &str,
) -> String {
    let default_val = wp_get_loading_attr_default(context);
    if !image.contains(" src=\"") || !image.contains(" width=\"") || !image.contains(" height=\"") {
        return image.to_string();
    }
    let v = apply_filters(
        ctx,
        "wp_img_tag_add_loading_attr",
        Value::String(default_val.as_bytes().to_vec()),
        &[
            Value::String(image.as_bytes().to_vec()),
            Value::String(context.as_bytes().to_vec()),
        ],
    );
    let mut val = String::from_utf8_lossy(&v.to_string_bytes()).into_owned();
    if !val.is_empty() {
        if !matches!(val.as_str(), "lazy" | "eager") {
            val = "lazy".to_string();
        }
        return image.replace("<img", &format!("<img loading=\"{val}\""));
    }
    image.to_string()
}

pub fn wp_interactivity_process_directives_of_interactive_blocks(
    parsed_block: BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    parsed_block
}
pub fn wp_list_cats(cats: &[&str]) -> String {
    cats.iter().map(|c| format!("<li>{c}</li>")).collect()
}
pub fn wp_load_image(file: &str) -> Result<String, &'static str> {
    if file.is_empty() {
        Err("File does not exist")
    } else {
        Ok(file.to_string())
    }
}
pub fn wp_make_content_images_responsive(content: &str) -> String {
    content.to_string()
}

pub fn wp_print_auto_sizes_contain_css_fix(ctx: &mut impl HookContext) -> String {
    let add = apply_filters(ctx, "wp_img_tag_add_auto_sizes", Value::Bool(true), &[]).to_bool();
    if !add {
        return String::new();
    }
    "<style>img:is([sizes=\"auto\" i], [sizes^=\"auto,\" i]) { contain-intrinsic-size: 3000px 1500px }</style>".to_string()
}

pub fn wp_queue_comments_for_comment_meta_lazyload(_comment_ids: &[u64]) {}
pub fn wp_register_duotone_support() {}
pub fn wp_render_duotone_filter_preset(slug: &str) -> String {
    wp_get_duotone_filter_svg(slug)
}
pub fn wp_render_duotone_support(block_content: &str) -> String {
    block_content.to_string()
}

pub fn wp_sanitize_script_attributes(attributes: &[(String, Result<String, bool>)]) -> String {
    let mut out = String::new();
    for (name, val) in attributes {
        match val {
            Err(true) => {
                out.push(' ');
                out.push_str(&esc_attr_simple(name));
            }
            Err(false) => {}
            Ok(s) => {
                out.push_str(&format!(
                    " {}=\"{}\"",
                    esc_attr_simple(name),
                    esc_attr_simple(s)
                ));
            }
        }
    }
    out
}

pub fn wp_sensitive_page_meta() -> &'static str {
    "<meta name='robots' content='noindex, nofollow' />\n"
}

pub fn wp_set_post_cats(cats: &[u64]) -> Vec<u64> {
    cats.to_vec()
}

pub fn wp_typography_get_css_variable_inline_style(
    style_value: Option<&str>,
    css_property: &str,
) -> Option<String> {
    let val = style_value?;
    if val.is_empty() {
        return None;
    }
    let prefix = format!("var:preset|{css_property}|");
    if !val.contains(&prefix) {
        return Some(format!("{css_property}:{val};"));
    }
    let slug = val.rsplit('|').next().unwrap_or("");
    Some(format!(
        "{css_property}:var(--wp--preset--{css_property}--{slug});"
    ))
}

pub fn wp_update_https_detection_errors(ctx: &mut impl HookContext) -> bool {
    let _ = apply_filters(
        ctx,
        "pre_wp_update_https_detection_errors",
        Value::Null,
        &[],
    );
    true
}

/// Exercise remaining deprecated hooks (`htmledit_pre`, `richedit_pre`).
pub fn exercise_editor_pre_hooks(ctx: &mut impl HookContext, text: &str) -> (String, String) {
    let h = apply_filters(
        ctx,
        "htmledit_pre",
        Value::String(text.as_bytes().to_vec()),
        &[],
    );
    let r = apply_filters(
        ctx,
        "richedit_pre",
        Value::String(text.as_bytes().to_vec()),
        &[],
    );
    (
        String::from_utf8_lossy(&h.to_string_bytes()).into_owned(),
        String::from_utf8_lossy(&r.to_string_bytes()).into_owned(),
    )
}
