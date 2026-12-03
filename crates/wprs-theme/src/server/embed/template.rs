//! Embed template helpers of `wp-includes/embed.php`: `wp_embed_excerpt_more`,
//! `print_embed_sharing_button`, `print_embed_comments_button`, `the_excerpt_embed`,
//! `the_embed_site_title`, `wp_maybe_enqueue_oembed_host_js`, `wp_oembed_add_host_js` and
//! `enqueue_embed_scripts`.
//!
//! The query and post state the PHP reads through globals (`is_404()`, `get_permalink()`,
//! `get_comments_number()` ...) are explicit parameters in [`EmbedPost`] and [`EmbedPage`].

use wprs_formatting::escaping::{EscapeContext, esc_html};
use wprs_formatting::url::{UrlContext, esc_url};
use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::Value;

fn s(text: &[u8]) -> Value {
    Value::String(text.to_vec())
}

/// The query flags the helpers read.
#[derive(Debug, Clone, Copy, Default)]
pub struct EmbedPage {
    pub is_404: bool,
    pub is_embed: bool,
}

/// The global post, as the template tags see it.
#[derive(Debug, Clone, Default)]
pub struct EmbedPost {
    /// `get_permalink()`.
    pub permalink: Vec<u8>,
    /// `get_the_title()`.
    pub title: Vec<u8>,
    /// `get_comments_number()` after its filter.
    pub comments_number: i64,
    /// `comments_open()` after its filter.
    pub comments_open: bool,
}

fn url_display<C: UrlContext>(ctx: &mut C, url: &[u8]) -> Vec<u8> {
    esc_url(ctx, s(url), Value::Null, s(b"display"))
        .map(|v| v.to_string_bytes())
        .unwrap_or_default()
}

/// `wp_embed_excerpt_more( $more_string )`.
pub fn wp_embed_excerpt_more<C: UrlContext>(
    ctx: &mut C,
    page: EmbedPage,
    post: &EmbedPost,
    more_string: Value,
) -> Value {
    if !page.is_embed {
        return more_string;
    }
    let mut link = b"<a href=\"".to_vec();
    link.extend_from_slice(&url_display(ctx, &post.permalink));
    link.extend_from_slice(b"\" class=\"wp-embed-more\" target=\"_top\">Continue reading <span class=\"screen-reader-text\">");
    link.extend_from_slice(&post.title);
    link.extend_from_slice(b"</span></a>");
    let mut out = b" &hellip; ".to_vec();
    out.extend_from_slice(&link);
    Value::String(out)
}

/// `print_embed_sharing_button()`.
pub fn print_embed_sharing_button(page: EmbedPage) -> Vec<u8> {
    if page.is_404 {
        return Vec::new();
    }
    b"\t<div class=\"wp-embed-share\">\n\t\t<button type=\"button\" class=\"wp-embed-share-dialog-open\" aria-label=\"Open sharing dialog\">\n\t\t\t<span class=\"dashicons dashicons-share\"></span>\n\t\t</button>\n\t</div>\n\t".to_vec()
}

/// `number_format_i18n( $number )` for the English locale and no decimals.
fn number_format_i18n(number: i64) -> Vec<u8> {
    let digits = number.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if number < 0 {
        out.insert(0, '-');
    }
    out.into_bytes()
}

/// `print_embed_comments_button()`. `comments_link` is `get_comments_link()`.
pub fn print_embed_comments_button<C: UrlContext>(
    ctx: &mut C,
    page: EmbedPage,
    post: &EmbedPost,
    comments_link: &[u8],
) -> Vec<u8> {
    if page.is_404 || !(post.comments_number != 0 || post.comments_open) {
        return Vec::new();
    }
    let mut out = b"\t<div class=\"wp-embed-comments\">\n\t\t<a href=\"".to_vec();
    out.extend_from_slice(&url_display(ctx, comments_link));
    out.extend_from_slice(b"\" target=\"_top\">\n\t\t\t<span class=\"dashicons dashicons-admin-comments\"></span>\n\t\t\t");
    out.extend_from_slice(&number_format_i18n(post.comments_number));
    out.extend_from_slice(if post.comments_number == 1 {
        b" <span class=\"screen-reader-text\">Comment</span>".as_slice()
    } else {
        b" <span class=\"screen-reader-text\">Comments</span>".as_slice()
    });
    out.extend_from_slice(b"\t\t</a>\n\t</div>\n\t");
    out
}

/// `the_excerpt_embed()`; `excerpt` is `get_the_excerpt()`. The default `wptexturize`, `convert_chars`,
/// `wpautop` ... filters of the hook are registered by the caller (the oracle clears them).
pub fn the_excerpt_embed<C: HookContext>(ctx: &mut C, excerpt: Value) -> Vec<u8> {
    apply_filters(ctx, "the_excerpt_embed", excerpt, &[]).to_string_bytes()
}

/// `the_embed_site_title()`. `icon_32` and `icon_64` are `get_site_icon_url( 32|64, $fallback )`.
pub fn the_embed_site_title<C: HookContext + UrlContext + EscapeContext>(
    ctx: &mut C,
    icon_32: &[u8],
    icon_64: &[u8],
    home_url: &[u8],
    blogname: &[u8],
) -> Vec<u8> {
    let mut icon_img = Vec::new();
    if !icon_32.is_empty() && icon_32 != b"0" {
        let srcset = if !icon_64.is_empty() && icon_64 != b"0" && icon_32 != icon_64 {
            let mut v = b" srcset=\"".to_vec();
            v.extend_from_slice(&url_display(ctx, icon_64));
            v.extend_from_slice(b" 2x\"");
            v
        } else {
            Vec::new()
        };
        icon_img.extend_from_slice(b"<img src=\"");
        icon_img.extend_from_slice(&url_display(ctx, icon_32));
        icon_img.push(b'"');
        icon_img.extend_from_slice(&srcset);
        icon_img.extend_from_slice(
            b" width=\"32\" height=\"32\" alt=\"\" class=\"wp-embed-site-icon\" />",
        );
    }
    let name = esc_html(ctx, blogname)
        .map(|v| v.to_string_bytes())
        .unwrap_or_default();
    let mut title = b"<a href=\"".to_vec();
    title.extend_from_slice(&url_display(ctx, home_url));
    title.extend_from_slice(b"\" target=\"_top\">");
    title.extend_from_slice(&icon_img);
    title.extend_from_slice(b"<span>");
    title.extend_from_slice(&name);
    title.extend_from_slice(b"</span></a>");
    let mut wrapped = b"<div class=\"wp-embed-site-title\">".to_vec();
    wrapped.extend_from_slice(&title);
    wrapped.extend_from_slice(b"</div>");
    apply_filters(ctx, "embed_site_title_html", Value::String(wrapped), &[]).to_string_bytes()
}

/// `wp_maybe_enqueue_oembed_host_js( $html )`: the HTML and whether `wp-embed` is enqueued.
/// `has_host_action` is `has_action( 'wp_head', 'wp_oembed_add_host_js' )`.
pub fn wp_maybe_enqueue_oembed_host_js(html: &[u8], has_host_action: bool) -> (Vec<u8>, bool) {
    let enqueue = has_host_action
        && wprs_php::pcre::preg_match(b"/<blockquote\\s[^>]*?wp-embedded-content/", html)
            .ok()
            .flatten()
            .is_some();
    (html.to_vec(), enqueue)
}

/// `enqueue_embed_scripts()`: fires the `enqueue_embed_scripts` action.
pub fn enqueue_embed_scripts<C: HookContext>(ctx: &mut C) {
    do_action(ctx, "enqueue_embed_scripts", &[]);
}

/// `wp_embed_excerpt_attachment( $content )`: returns `prepend_attachment( '' )` on attachment queries,
/// otherwise returns `$content` unchanged.
pub fn wp_embed_excerpt_attachment(
    ctx: &mut crate::Ctx,
    is_attachment: bool,
    content: &[u8],
) -> Vec<u8> {
    if is_attachment {
        return wprs_theme::classic::post_template::prepend_attachment(ctx, b"")
            .unwrap_or_default();
    }
    content.to_vec()
}

/// `wp_enqueue_embed_styles()`: enqueues `wp-embed-template` inline CSS if `print_embed_styles`
/// is hooked to `embed_head`, removing that action first. Returns `true` if enqueued.
pub fn wp_enqueue_embed_styles(
    ctx: &mut crate::Ctx,
    globals: &mut wprs_scripts::functions::AssetsGlobals,
) -> bool {
    let has = ctx
        .hooks()
        .has("embed_head", Some("print_embed_styles"), None)
        != Value::Bool(false);
    if !has {
        return false;
    }
    ctx.hooks().remove("embed_head", "print_embed_styles", 10);
    let css = wprs_theme::page::embed_template_css();
    let handle = "wp-embed-template";
    wprs_scripts::functions::wp_register_style(
        ctx,
        globals,
        handle,
        Value::Bool(false),
        Value::Array(wprs_php::PhpArray::new()),
        Value::Bool(false),
        Value::String(b"all".to_vec()),
    );
    wprs_scripts::functions::wp_add_inline_style(ctx, globals, handle, css.as_bytes());
    wprs_scripts::functions::wp_enqueue_style(
        ctx,
        globals,
        handle,
        Value::String(Vec::new()),
        Value::Array(wprs_php::PhpArray::new()),
        Value::Bool(false),
        Value::String(b"all".to_vec()),
    );
    true
}

/// `print_embed_sharing_dialog()` with an explicit `unique_suffix` (in PHP: `get_the_ID() . '-' . wp_rand()`).
pub fn print_embed_sharing_dialog<C: UrlContext + EscapeContext>(
    ctx: &mut C,
    page: EmbedPage,
    permalink: &[u8],
    embed_html: &[u8],
    unique_suffix: &str,
) -> Vec<u8> {
    if page.is_404 {
        return Vec::new();
    }
    let link = String::from_utf8_lossy(&url_display(ctx, permalink)).into_owned();
    let escaped_embed = String::from_utf8_lossy(embed_html)
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#039;");
    format!(
        "\t<div class=\"wp-embed-share-dialog hidden\" role=\"dialog\" aria-label=\"Sharing options\">\n\t\t<div class=\"wp-embed-share-dialog-content\">\n\t\t\t<div class=\"wp-embed-share-dialog-text\">\n\t\t\t\t<ul class=\"wp-embed-share-tabs\" role=\"tablist\">\n\t\t\t\t\t<li class=\"wp-embed-share-tab-button wp-embed-share-tab-button-wordpress\" role=\"presentation\">\n\t\t\t\t\t\t<button type=\"button\" role=\"tab\" aria-controls=\"wp-embed-share-tab-wordpress-{unique_suffix}\" aria-selected=\"true\" tabindex=\"0\">WordPress Embed</button>\n\t\t\t\t\t</li>\n\t\t\t\t\t<li class=\"wp-embed-share-tab-button wp-embed-share-tab-button-html\" role=\"presentation\">\n\t\t\t\t\t\t<button type=\"button\" role=\"tab\" aria-controls=\"wp-embed-share-tab-html-{unique_suffix}\" aria-selected=\"false\" tabindex=\"-1\">HTML Embed</button>\n\t\t\t\t\t</li>\n\t\t\t\t</ul>\n\t\t\t\t<div id=\"wp-embed-share-tab-wordpress-{unique_suffix}\" class=\"wp-embed-share-tab\" role=\"tabpanel\" aria-hidden=\"false\">\n\t\t\t\t\t<input type=\"text\" value=\"{link}\" class=\"wp-embed-share-input\" aria-label=\"URL\" aria-describedby=\"wp-embed-share-description-wordpress-{unique_suffix}\" tabindex=\"0\" readonly/>\n\n\t\t\t\t\t<p class=\"wp-embed-share-description\" id=\"wp-embed-share-description-wordpress-{unique_suffix}\">\n\t\t\t\t\t\tCopy and paste this URL into your WordPress site to embed\t\t\t\t\t</p>\n\t\t\t\t</div>\n\t\t\t\t<div id=\"wp-embed-share-tab-html-{unique_suffix}\" class=\"wp-embed-share-tab\" role=\"tabpanel\" aria-hidden=\"true\">\n\t\t\t\t\t<textarea class=\"wp-embed-share-input\" aria-label=\"HTML\" aria-describedby=\"wp-embed-share-description-html-{unique_suffix}\" tabindex=\"0\" readonly>{escaped_embed}</textarea>\n\n\t\t\t\t\t<p class=\"wp-embed-share-description\" id=\"wp-embed-share-description-html-{unique_suffix}\">\n\t\t\t\t\t\tCopy and paste this code into your site to embed\t\t\t\t\t</p>\n\t\t\t\t</div>\n\t\t\t</div>\n\n\t\t\t<button type=\"button\" class=\"wp-embed-share-dialog-close\" aria-label=\"Close sharing dialog\">\n\t\t\t\t<span class=\"dashicons dashicons-no\"></span>\n\t\t\t</button>\n\t\t</div>\n\t</div>\n\t"
    )
    .into_bytes()
}

/// `wp-includes/theme-compat/header-embed.php` (fires `embed_head`).
pub fn render_header_embed<C: HookContext>(
    ctx: &mut C,
    language_attributes: &str,
    document_title: &str,
    body_class: &str,
    embed_head_html: &str,
) -> Vec<u8> {
    do_action(ctx, "embed_head", &[]);
    format!(
        "<!DOCTYPE html>\n<html {language_attributes} class=\"no-js\">\n<head>\n\t<title>{document_title}</title>\n\t<meta http-equiv=\"X-UA-Compatible\" content=\"IE=edge\">\n\t{embed_head_html}</head>\n<body class=\"{body_class}\">\n"
    )
    .into_bytes()
}

/// `wp-includes/theme-compat/footer-embed.php` (fires `embed_footer`).
pub fn render_footer_embed<C: HookContext>(ctx: &mut C, embed_footer_html: &str) -> Vec<u8> {
    do_action(ctx, "embed_footer", &[]);
    format!("{embed_footer_html}</body>\n</html>\n").into_bytes()
}

/// `wp-includes/theme-compat/embed-404.php` (fires `embed_content`).
pub fn render_embed_404<C: HookContext + UrlContext + EscapeContext>(
    ctx: &mut C,
    home_url: &[u8],
    blogname: &[u8],
    icon_32: &[u8],
    icon_64: &[u8],
    embed_content_html: &str,
) -> Vec<u8> {
    let url = String::from_utf8_lossy(&url_display(ctx, home_url)).into_owned();
    let name = esc_html(ctx, blogname)
        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
        .unwrap_or_default();
    do_action(ctx, "embed_content", &[]);
    let site_title = String::from_utf8_lossy(&the_embed_site_title(
        ctx, icon_32, icon_64, home_url, blogname,
    ))
    .into_owned();
    format!(
        "<div class=\"wp-embed\">\n\t<p class=\"wp-embed-heading\">Oops! That embed cannot be found.</p>\n\n\t<div class=\"wp-embed-excerpt\">\n\t\t<p>\n\t\t\tIt looks like nothing was found at this location. Maybe try visiting <strong><a href=\"{url}\">{name}</a></strong> directly?\t\t</p>\n\t</div>\n\n\t{embed_content_html}\n\t<div class=\"wp-embed-footer\">\n\t\t{site_title}\t</div>\n</div>"
    )
    .into_bytes()
}

/// Inputs for `wp-includes/theme-compat/embed-content.php`.
#[derive(Debug, Clone, Default)]
pub struct EmbedContentArgs {
    pub post_id: i64,
    pub post_type: String,
    pub is_image_attachment: bool,
    pub post_thumbnail_id: i64,
    /// `(size_name, width, height)` entries from `wp_get_attachment_metadata()['sizes']`.
    pub thumbnail_sizes: Vec<(String, i64, i64)>,
    pub permalink: Vec<u8>,
    pub title: Vec<u8>,
    pub excerpt: Vec<u8>,
    pub home_url: Vec<u8>,
    pub blogname: Vec<u8>,
    pub icon_32: Vec<u8>,
    pub icon_64: Vec<u8>,
}

/// Output of `wp-includes/theme-compat/embed-content.php` thumbnail/hook resolution.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct EmbedContentResult {
    pub thumbnail_id: i64,
    pub image_size: String,
    pub shape: String,
    pub html: Vec<u8>,
}

/// `wp-includes/theme-compat/embed-content.php` (fires `embed_thumbnail_id`,
/// `embed_thumbnail_image_size`, `embed_thumbnail_image_shape`, `embed_content`,
/// and `embed_content_meta`).
pub fn render_embed_content<C: HookContext + UrlContext + EscapeContext>(
    ctx: &mut C,
    args: &EmbedContentArgs,
    embed_content_html: &str,
    embed_content_meta_html: &str,
) -> EmbedContentResult {
    let mut initial_thumb: i64 = 0;
    if args.post_thumbnail_id > 0 {
        initial_thumb = args.post_thumbnail_id;
    }
    if args.post_type == "attachment" && args.is_image_attachment {
        initial_thumb = args.post_id;
    }

    let filtered_thumb = apply_filters(ctx, "embed_thumbnail_id", Value::Int(initial_thumb), &[]);
    let thumbnail_id = if filtered_thumb.to_bool() {
        filtered_thumb.to_int()
    } else {
        0
    };

    let mut image_size = String::new();
    let mut shape = String::new();

    if thumbnail_id != 0 {
        let mut aspect_ratio: f64 = 1.0;
        let mut measurements: (i64, i64) = (1, 1);
        image_size = "full".to_string();

        for (size, w, h) in &args.thumbnail_sizes {
            if *h > 0 && (*w as f64) / (*h as f64) > aspect_ratio {
                aspect_ratio = (*w as f64) / (*h as f64);
                measurements = (*w, *h);
                image_size = size.clone();
            }
        }

        let filtered_size = apply_filters(
            ctx,
            "embed_thumbnail_image_size",
            s(image_size.as_bytes()),
            &[Value::Int(thumbnail_id)],
        );
        image_size = String::from_utf8_lossy(&filtered_size.to_string_bytes()).into_owned();

        let initial_shape = if (measurements.0 as f64) / (measurements.1 as f64) >= 1.75 {
            "rectangular"
        } else {
            "square"
        };
        let filtered_shape = apply_filters(
            ctx,
            "embed_thumbnail_image_shape",
            s(initial_shape.as_bytes()),
            &[Value::Int(thumbnail_id)],
        );
        shape = String::from_utf8_lossy(&filtered_shape.to_string_bytes()).into_owned();
    }

    let permalink = String::from_utf8_lossy(&url_display(ctx, &args.permalink)).into_owned();
    let title = String::from_utf8_lossy(&args.title).into_owned();
    let excerpt = String::from_utf8_lossy(&the_excerpt_embed(ctx, s(&args.excerpt))).into_owned();

    let mut html = String::from("<div class=\"wp-embed\">\n");
    if thumbnail_id != 0 && shape == "rectangular" {
        html.push_str(&format!(
            "\t<div class=\"wp-embed-featured-image rectangular\">\n\t\t<a href=\"{permalink}\" target=\"_top\" data-thumb=\"{thumbnail_id}\" data-size=\"{image_size}\"></a>\n\t</div>\n"
        ));
    }
    html.push_str(&format!(
        "\t<p class=\"wp-embed-heading\"><a href=\"{permalink}\" target=\"_top\">{title}</a></p>\n"
    ));
    if thumbnail_id != 0 && shape == "square" {
        html.push_str(&format!(
            "\t<div class=\"wp-embed-featured-image square\">\n\t\t<a href=\"{permalink}\" target=\"_top\" data-thumb=\"{thumbnail_id}\" data-size=\"{image_size}\"></a>\n\t</div>\n"
        ));
    }
    html.push_str(&format!(
        "\t<div class=\"wp-embed-excerpt\">{excerpt}</div>\n"
    ));
    do_action(ctx, "embed_content", &[]);
    html.push_str(embed_content_html);

    let site_title = String::from_utf8_lossy(&the_embed_site_title(
        ctx,
        &args.icon_32,
        &args.icon_64,
        &args.home_url,
        &args.blogname,
    ))
    .into_owned();
    do_action(ctx, "embed_content_meta", &[]);
    html.push_str(&format!(
        "\t<div class=\"wp-embed-footer\">\n\t\t{site_title}\n\t\t<div class=\"wp-embed-meta\">{embed_content_meta_html}</div>\n\t</div>\n</div>\n"
    ));

    EmbedContentResult {
        thumbnail_id,
        image_size,
        shape,
        html: html.into_bytes(),
    }
}
