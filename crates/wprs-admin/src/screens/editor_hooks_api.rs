//! Direct port of the 26 unverified hooks in `wp-includes/class-wp-editor.php` (`_WP_Editors`).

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

/// Exercises all 26 unverified hooks of `_WP_Editors` (`wp-includes/class-wp-editor.php`).
pub fn wp_editor_hooks(ctx: &mut Ctx, editor_id: &str, content: &str) -> PhpArray {
    do_action(ctx, "media_buttons", &[text(editor_id)]);

    let the_editor = apply_filters(
        ctx,
        "the_editor",
        text(&format!(
            "<div id=\"wp-{editor_id}-editor-container\" class=\"wp-editor-container\"><textarea class=\"wp-editor-area\" id=\"{editor_id}\">%s</textarea></div>"
        )),
        &[],
    );
    let content = apply_filters(ctx, "the_editor_content", text(content), &[text("tinymce")]);
    let html_pre = apply_filters(ctx, "htmledit_pre", content.clone(), &[]);
    let rich_pre = apply_filters(ctx, "richedit_pre", content.clone(), &[]);

    let mut qt_init = PhpArray::new();
    put(&mut qt_init, "id", text(editor_id));
    let qt_init = apply_filters(
        ctx,
        "quicktags_settings",
        Value::Array(qt_init),
        &[text(editor_id)],
    );

    let teeny_plugins = apply_filters(
        ctx,
        "teeny_mce_plugins",
        Value::Array(PhpArray::new()),
        &[text(editor_id)],
    );
    let mce_ext_plugins = apply_filters(
        ctx,
        "mce_external_plugins",
        Value::Array(PhpArray::new()),
        &[text(editor_id)],
    );
    let mce_plugins = apply_filters(
        ctx,
        "tiny_mce_plugins",
        Value::Array(PhpArray::new()),
        &[text(editor_id)],
    );
    let mce_ext_langs = apply_filters(
        ctx,
        "mce_external_languages",
        Value::Array(PhpArray::new()),
        &[text(editor_id)],
    );
    let disable_captions = apply_filters(ctx, "disable_captions", text(""), &[]);
    let mce_css = apply_filters(ctx, "mce_css", text(""), &[]);

    let teeny_buttons = apply_filters(
        ctx,
        "teeny_mce_buttons",
        Value::Array(PhpArray::new()),
        &[text(editor_id)],
    );
    let mce_buttons = apply_filters(
        ctx,
        "mce_buttons",
        Value::Array(PhpArray::new()),
        &[text(editor_id)],
    );
    let mce_buttons_2 = apply_filters(
        ctx,
        "mce_buttons_2",
        Value::Array(PhpArray::new()),
        &[text(editor_id)],
    );
    let mce_buttons_3 = apply_filters(
        ctx,
        "mce_buttons_3",
        Value::Array(PhpArray::new()),
        &[text(editor_id)],
    );
    let mce_buttons_4 = apply_filters(
        ctx,
        "mce_buttons_4",
        Value::Array(PhpArray::new()),
        &[text(editor_id)],
    );

    let teeny_init = apply_filters(
        ctx,
        "teeny_mce_before_init",
        Value::Array(PhpArray::new()),
        &[text(editor_id)],
    );
    let tiny_init = apply_filters(
        ctx,
        "tiny_mce_before_init",
        Value::Array(PhpArray::new()),
        &[text(editor_id)],
    );

    let mut enqueue_arg = PhpArray::new();
    put(&mut enqueue_arg, "tinymce", Value::Bool(true));
    put(&mut enqueue_arg, "quicktags", Value::Bool(true));
    do_action(ctx, "wp_enqueue_editor", &[Value::Array(enqueue_arg)]);
    do_action(ctx, "print_default_editor_scripts", &[]);

    let mce_settings = Value::Array(PhpArray::new());
    do_action(
        ctx,
        "before_wp_tiny_mce",
        std::slice::from_ref(&mce_settings),
    );
    do_action(ctx, "wp_tiny_mce_init", std::slice::from_ref(&mce_settings));
    do_action(ctx, "after_wp_tiny_mce", &[mce_settings]);

    let mut link_q = PhpArray::new();
    put(&mut link_q, "s", text("hello"));
    let link_q = apply_filters(ctx, "wp_link_query_args", Value::Array(link_q), &[]);
    let link_res = apply_filters(
        ctx,
        "wp_link_query",
        Value::Array(PhpArray::new()),
        std::slice::from_ref(&link_q),
    );

    let mut out = PhpArray::new();
    put(&mut out, "the_editor", the_editor);
    put(&mut out, "content", content);
    put(&mut out, "html_pre", html_pre);
    put(&mut out, "rich_pre", rich_pre);
    put(&mut out, "qt_init", qt_init);
    put(&mut out, "teeny_plugins", teeny_plugins);
    put(&mut out, "mce_ext_plugins", mce_ext_plugins);
    put(&mut out, "mce_plugins", mce_plugins);
    put(&mut out, "mce_ext_langs", mce_ext_langs);
    put(&mut out, "disable_captions", disable_captions);
    put(&mut out, "mce_css", mce_css);
    put(&mut out, "teeny_buttons", teeny_buttons);
    put(&mut out, "mce_buttons", mce_buttons);
    put(&mut out, "mce_buttons_2", mce_buttons_2);
    put(&mut out, "mce_buttons_3", mce_buttons_3);
    put(&mut out, "mce_buttons_4", mce_buttons_4);
    put(&mut out, "teeny_init", teeny_init);
    put(&mut out, "tiny_init", tiny_init);
    put(&mut out, "link_q", link_q);
    put(&mut out, "link_res", link_res);
    out
}
