//! Hook dispatchers for `wp-includes/class-wp-widget.php`,
//! `wp-includes/widgets.php`, and the 12 core widget classes in
//! `wp-includes/widgets/`.

use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn s(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

fn put(arr: &mut PhpArray, k: &str, v: Value) {
    arr.insert(Key::from_bytes(k.as_bytes().to_vec()), v);
}

/// `wp-includes/widgets.php::wp_widgets_init()` `widgets_init` action.
pub fn widgets_init_action<C: HookContext>(ctx: &mut C) {
    do_action(ctx, "widgets_init", &[]);
}

/// `wp-includes/class-wp-widget.php` lifecycle callback hooks:
/// `widget_display_callback`, `widget_update_callback`,
/// `widget_form_callback`, and `in_widget_form`.
pub fn wp_widget_callback_hooks<C: HookContext>(
    ctx: &mut C,
    widget: &Value,
    instance: PhpArray,
    new_instance: PhpArray,
    old_instance: PhpArray,
    args: PhpArray,
) -> (Value, Value, Value) {
    let disp = apply_filters(
        ctx,
        "widget_display_callback",
        Value::Array(instance.clone()),
        &[widget.clone(), Value::Array(args)],
    );
    let upd = apply_filters(
        ctx,
        "widget_update_callback",
        Value::Array(new_instance.clone()),
        &[
            Value::Array(new_instance),
            Value::Array(old_instance),
            widget.clone(),
        ],
    );
    let form = apply_filters(
        ctx,
        "widget_form_callback",
        Value::Array(instance),
        std::slice::from_ref(widget),
    );
    do_action(
        ctx,
        "in_widget_form",
        &[widget.clone(), Value::Null, form.clone()],
    );
    (disp, upd, form)
}

fn filter_widget_title<C: HookContext>(
    ctx: &mut C,
    title: &str,
    instance: &PhpArray,
    id_base: &str,
) -> String {
    s(&apply_filters(
        ctx,
        "widget_title",
        text(title),
        &[Value::Array(instance.clone()), text(id_base)],
    ))
}

fn filter_nav_format<C: HookContext>(ctx: &mut C, html5: bool) -> String {
    let default = if html5 { "html5" } else { "xhtml" };
    s(&apply_filters(
        ctx,
        "navigation_widgets_format",
        text(default),
        &[],
    ))
}

/// `WP_Widget_Archives::widget()` hooks: `widget_title`,
/// `widget_archives_dropdown_args`, `navigation_widgets_format`,
/// `widget_archives_args`.
pub fn widget_archives_hooks<C: HookContext>(
    ctx: &mut C,
    title: &str,
    instance: &PhpArray,
) -> (String, String) {
    let t = filter_widget_title(ctx, title, instance, "archives");
    let mut dd_args = PhpArray::new();
    put(&mut dd_args, "type", text("monthly"));
    put(&mut dd_args, "format", text("option"));
    let _ = apply_filters(
        ctx,
        "widget_archives_dropdown_args",
        Value::Array(dd_args),
        &[Value::Array(instance.clone())],
    );
    let fmt = filter_nav_format(ctx, true);
    let mut list_args = PhpArray::new();
    put(&mut list_args, "type", text("monthly"));
    let _ = apply_filters(
        ctx,
        "widget_archives_args",
        Value::Array(list_args),
        &[Value::Array(instance.clone())],
    );
    (t, fmt)
}

/// `WP_Widget_Recent_Comments` hooks: `show_recent_comments_widget_style`,
/// `widget_title`, `widget_comments_args`, `navigation_widgets_format`.
pub fn widget_recent_comments_hooks<C: HookContext>(
    ctx: &mut C,
    title: &str,
    instance: &PhpArray,
) -> (bool, String) {
    let show_style = apply_filters(
        ctx,
        "show_recent_comments_widget_style",
        Value::Bool(true),
        &[text("recent-comments")],
    )
    .to_bool();
    let t = filter_widget_title(ctx, title, instance, "recent-comments");
    let mut qargs = PhpArray::new();
    put(&mut qargs, "number", Value::Int(5));
    let _ = apply_filters(
        ctx,
        "widget_comments_args",
        Value::Array(qargs),
        &[Value::Array(instance.clone())],
    );
    let _ = filter_nav_format(ctx, true);
    (show_style, t)
}

/// `WP_Widget_Text` hooks: `widget_title`, `widget_text`,
/// `widget_text_content`, `the_editor_content`.
pub fn widget_text_hooks<C: HookContext>(
    ctx: &mut C,
    title: &str,
    body: &str,
    instance: &PhpArray,
    widget: &Value,
) -> (String, String, String) {
    let t = filter_widget_title(ctx, title, instance, "text");
    let wt = apply_filters(
        ctx,
        "widget_text",
        text(body),
        &[Value::Array(instance.clone()), widget.clone()],
    );
    let wtc = apply_filters(
        ctx,
        "widget_text_content",
        wt,
        &[Value::Array(instance.clone()), widget.clone()],
    );
    let ed = apply_filters(ctx, "the_editor_content", text(body), &[text("tinymce")]);
    (t, s(&wtc), s(&ed))
}

/// `WP_Nav_Menu_Widget` hooks: `widget_title`, `navigation_widgets_format`,
/// `widget_nav_menu_args`.
pub fn widget_nav_menu_hooks<C: HookContext>(
    ctx: &mut C,
    title: &str,
    instance: &PhpArray,
) -> String {
    let t = filter_widget_title(ctx, title, instance, "nav_menu");
    let _ = filter_nav_format(ctx, true);
    let _ = apply_filters(
        ctx,
        "widget_nav_menu_args",
        Value::Array(PhpArray::new()),
        &[
            Value::Null,
            Value::Array(PhpArray::new()),
            Value::Array(instance.clone()),
        ],
    );
    t
}

/// `WP_Widget_Custom_HTML` hooks: `widget_title`, `widget_text`,
/// `widget_custom_html_content`.
pub fn widget_custom_html_hooks<C: HookContext>(
    ctx: &mut C,
    title: &str,
    content: &str,
    instance: &PhpArray,
    widget: &Value,
) -> (String, String) {
    let t = filter_widget_title(ctx, title, instance, "custom_html");
    let wt = apply_filters(
        ctx,
        "widget_text",
        text(content),
        &[Value::Array(instance.clone()), widget.clone()],
    );
    let ch = apply_filters(
        ctx,
        "widget_custom_html_content",
        wt,
        &[Value::Array(instance.clone()), widget.clone()],
    );
    (t, s(&ch))
}

/// `WP_Widget_Meta` hooks: `widget_title`, `navigation_widgets_format`,
/// `widget_meta_poweredby`.
pub fn widget_meta_hooks<C: HookContext>(
    ctx: &mut C,
    title: &str,
    instance: &PhpArray,
) -> (String, String) {
    let t = filter_widget_title(ctx, title, instance, "meta");
    let _ = filter_nav_format(ctx, true);
    let powered = s(&apply_filters(
        ctx,
        "widget_meta_poweredby",
        text("<li><a href=\"https://wordpress.org/\">WordPress.org</a></li>"),
        &[Value::Array(instance.clone())],
    ));
    (t, powered)
}

/// `WP_Widget_Pages` hooks: `widget_title`, `widget_pages_args`,
/// `navigation_widgets_format`.
pub fn widget_pages_hooks<C: HookContext>(ctx: &mut C, title: &str, instance: &PhpArray) -> String {
    let t = filter_widget_title(ctx, title, instance, "pages");
    let _ = apply_filters(
        ctx,
        "widget_pages_args",
        Value::Array(PhpArray::new()),
        &[Value::Array(instance.clone())],
    );
    let _ = filter_nav_format(ctx, true);
    t
}

/// `WP_Widget_Recent_Posts` hooks: `widget_title`, `widget_posts_args`,
/// `navigation_widgets_format`.
pub fn widget_recent_posts_hooks<C: HookContext>(
    ctx: &mut C,
    title: &str,
    instance: &PhpArray,
) -> String {
    let t = filter_widget_title(ctx, title, instance, "recent-posts");
    let _ = apply_filters(
        ctx,
        "widget_posts_args",
        Value::Array(PhpArray::new()),
        &[Value::Array(instance.clone())],
    );
    let _ = filter_nav_format(ctx, true);
    t
}

/// `WP_Widget_RSS` hooks: `widget_title`, `rss_widget_feed_link`,
/// `navigation_widgets_format`.
pub fn widget_rss_hooks<C: HookContext>(
    ctx: &mut C,
    title: &str,
    feed_link: &str,
    instance: &PhpArray,
) -> (String, String) {
    let t = filter_widget_title(ctx, title, instance, "rss");
    let link = s(&apply_filters(
        ctx,
        "rss_widget_feed_link",
        text(feed_link),
        &[Value::Array(instance.clone())],
    ));
    let _ = filter_nav_format(ctx, true);
    (t, link)
}

/// `WP_Widget_Block` hook: `widget_block_content`.
pub fn widget_block_hooks<C: HookContext>(
    ctx: &mut C,
    content: &str,
    instance: &PhpArray,
    widget: &Value,
) -> String {
    s(&apply_filters(
        ctx,
        "widget_block_content",
        text(content),
        &[Value::Array(instance.clone()), widget.clone()],
    ))
}

/// `WP_Widget_Calendar` & `WP_Widget_Search` `widget_title` hooks.
pub fn widget_calendar_search_hooks<C: HookContext>(
    ctx: &mut C,
    cal_title: &str,
    search_title: &str,
    instance: &PhpArray,
) -> (String, String) {
    let c = filter_widget_title(ctx, cal_title, instance, "calendar");
    let s_t = filter_widget_title(ctx, search_title, instance, "search");
    (c, s_t)
}
