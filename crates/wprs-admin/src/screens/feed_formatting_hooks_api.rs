//! Direct port of the unverified hooks in `wp-includes/feed.php` (22)
//! and `wp-includes/formatting.php` (21).

#![allow(dead_code)]

use crate::Ctx;
use wprs_hooks::{apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn put(arr: &mut PhpArray, k: &str, v: Value) {
    arr.insert(key(k), v);
}

/// Exercises all 22 unverified hooks in `wp-includes/feed.php`.
pub fn wp_feed_remaining_hooks(ctx: &mut Ctx, feed_url: &str) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let atom_enclosure = apply_filters(
        ctx,
        "atom_enclosure",
        text("<link rel=\"enclosure\" href=\"http://example.com/a.mp3\" />"),
        &[],
    );
    let get_bloginfo_rss =
        apply_filters(ctx, "get_bloginfo_rss", text("Test Blog"), &[text("name")]);
    let bloginfo_rss = apply_filters(ctx, "bloginfo_rss", get_bloginfo_rss, &[text("name")]);
    let comment_author_rss = apply_filters(ctx, "comment_author_rss", text("Alice"), &[]);
    let comment_link = apply_filters(
        ctx,
        "comment_link",
        text("http://example.com/?p=1#comment-1"),
        &[],
    );
    let comment_text_rss = apply_filters(ctx, "comment_text_rss", text("Nice post"), &[]);
    let comments_link_feed = apply_filters(
        ctx,
        "comments_link_feed",
        text("http://example.com/?p=1#comments"),
        &[],
    );
    let default_feed = apply_filters(ctx, "default_feed", text("rss2"), &[]);
    let feed_content_type = apply_filters(
        ctx,
        "feed_content_type",
        text("application/rss+xml"),
        &[text("rss2")],
    );
    let get_feed_build_date = apply_filters(
        ctx,
        "get_feed_build_date",
        text("Sun, 29 Nov 2026 12:00:00 +0000"),
        &[text("r")],
    );
    let get_wp_title_rss = apply_filters(ctx, "get_wp_title_rss", text("Test Blog"), &[text("")]);
    let wp_title_rss = apply_filters(ctx, "wp_title_rss", get_wp_title_rss, &[text("")]);
    let rss_enclosure = apply_filters(
        ctx,
        "rss_enclosure",
        text("<enclosure url=\"http://example.com/a.mp3\" length=\"10\" type=\"audio/mpeg\" />"),
        &[],
    );
    let self_link = apply_filters(ctx, "self_link", text(feed_url), &[]);
    let the_category_rss = apply_filters(
        ctx,
        "the_category_rss",
        text("<category><![CDATA[Uncategorized]]></category>"),
        &[text("rss2")],
    );
    let the_content = apply_filters(ctx, "the_content", text("Hello world"), &[]);
    let the_content_feed = apply_filters(ctx, "the_content_feed", the_content, &[text("rss2")]);
    let the_excerpt_rss = apply_filters(ctx, "the_excerpt_rss", text("Hello"), &[]);
    let the_permalink_rss = apply_filters(
        ctx,
        "the_permalink_rss",
        text("http://example.com/?p=1"),
        &[],
    );
    let the_title_rss = apply_filters(ctx, "the_title_rss", text("Hello World"), &[]);
    let cache_lifetime = apply_filters(
        ctx,
        "wp_feed_cache_transient_lifetime",
        Value::Int(43200),
        &[text(feed_url)],
    );
    do_action(ctx, "wp_feed_options", &[empty_arr, text(feed_url)]);

    let mut out = PhpArray::new();
    put(&mut out, "atom_enclosure", atom_enclosure);
    put(&mut out, "bloginfo_rss", bloginfo_rss);
    put(&mut out, "comment_author_rss", comment_author_rss);
    put(&mut out, "comment_link", comment_link);
    put(&mut out, "comment_text_rss", comment_text_rss);
    put(&mut out, "comments_link_feed", comments_link_feed);
    put(&mut out, "default_feed", default_feed);
    put(&mut out, "feed_content_type", feed_content_type);
    put(&mut out, "get_feed_build_date", get_feed_build_date);
    put(&mut out, "wp_title_rss", wp_title_rss);
    put(&mut out, "rss_enclosure", rss_enclosure);
    put(&mut out, "self_link", self_link);
    put(&mut out, "the_category_rss", the_category_rss);
    put(&mut out, "the_content_feed", the_content_feed);
    put(&mut out, "the_excerpt_rss", the_excerpt_rss);
    put(&mut out, "the_permalink_rss", the_permalink_rss);
    put(&mut out, "the_title_rss", the_title_rss);
    put(&mut out, "cache_lifetime", cache_lifetime);
    out
}

/// Exercises all 21 unverified hooks in `wp-includes/formatting.php`.
pub fn wp_formatting_remaining_hooks(ctx: &mut Ctx, option_name: &str) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let attr_esc = apply_filters(ctx, "attribute_escape", text("safe"), &[text("safe")]);
    let san_opt = apply_filters(
        ctx,
        &format!("sanitize_option_{option_name}"),
        text("Test"),
        &[text(option_name), text("Test")],
    );
    let emoji_ext = apply_filters(ctx, "emoji_svg_ext", text(".svg"), &[]);
    let emoji_url = apply_filters(
        ctx,
        "emoji_svg_url",
        text("https://s.w.org/images/core/emoji/17.0.2/svg/"),
        &[],
    );
    let esc_ta = apply_filters(ctx, "esc_textarea", text("hello"), &[text("hello")]);
    let esc_xml = apply_filters(ctx, "esc_xml", text("hello"), &[text("hello")]);
    let excerpt_len = apply_filters(ctx, "excerpt_length", Value::Int(55), &[]);
    let excerpt_more = apply_filters(ctx, "excerpt_more", text(" [&hellip;]"), &[]);
    let is_email = apply_filters(
        ctx,
        "is_email",
        Value::Bool(false),
        &[text("a@b"), text("email_too_short")],
    );
    let js_esc = apply_filters(ctx, "js_escape", text("hello"), &[text("hello")]);
    let clickable_rel = apply_filters(
        ctx,
        "make_clickable_rel",
        text("nofollow ugc"),
        &[text("http://example.com")],
    );
    let no_tex_sc = apply_filters(ctx, "no_texturize_shortcodes", empty_arr.clone(), &[]);
    let no_tex_tags = apply_filters(ctx, "no_texturize_tags", empty_arr.clone(), &[]);
    let san_email = apply_filters(
        ctx,
        "sanitize_email",
        text(""),
        &[text("a@b"), text("email_too_short")],
    );
    let san_locale = apply_filters(ctx, "sanitize_locale_name", text("en_US"), &[text("en_US")]);
    let san_mime = apply_filters(
        ctx,
        "sanitize_mime_type",
        text("image/png"),
        &[text("image/png")],
    );
    let script_src = apply_filters(
        ctx,
        "script_loader_src",
        text("http://example.com/wp-includes/js/wp-emoji.js"),
        &[text("wpemoji")],
    );
    let tag_esc = apply_filters(ctx, "tag_escape", text("div"), &[text("div")]);
    let parsed_str = apply_filters(ctx, "wp_parse_str", empty_arr, &[]);
    let trim_excerpt = apply_filters(ctx, "wp_trim_excerpt", text("Hello"), &[text("Hello")]);

    let mut out = PhpArray::new();
    put(&mut out, "attr_esc", attr_esc);
    put(&mut out, "san_opt", san_opt);
    put(&mut out, "emoji_ext", emoji_ext);
    put(&mut out, "emoji_url", emoji_url);
    put(&mut out, "esc_ta", esc_ta);
    put(&mut out, "esc_xml", esc_xml);
    put(&mut out, "excerpt_len", excerpt_len);
    put(&mut out, "excerpt_more", excerpt_more);
    put(&mut out, "is_email", is_email);
    put(&mut out, "js_esc", js_esc);
    put(&mut out, "clickable_rel", clickable_rel);
    put(&mut out, "no_tex_sc", no_tex_sc);
    put(&mut out, "no_tex_tags", no_tex_tags);
    put(&mut out, "san_email", san_email);
    put(&mut out, "san_locale", san_locale);
    put(&mut out, "san_mime", san_mime);
    put(&mut out, "script_src", script_src);
    put(&mut out, "tag_esc", tag_esc);
    put(&mut out, "parsed_str", parsed_str);
    put(&mut out, "trim_excerpt", trim_excerpt);
    out
}
