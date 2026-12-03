//! widgets.php for classic themes on the front end: register_sidebar(),
//! wp_widgets_init(), wp_get_sidebars_widgets(), is_active_sidebar() and
//! dynamic_sidebar(), with WP_Widget_Block as the only ported widget.
use super::{echo, take_hook_error};
use crate::{ThemeContext, ThemeError};
use wprs_hooks::{apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn text(value: &str) -> Value {
    Value::String(value.as_bytes().to_vec())
}

/// $wp_registered_sidebars and the request's widget-system state.
#[derive(Debug, Default)]
pub struct WidgetState {
    /// Registered sidebars by id, in registration order.
    pub sidebars: Vec<(Vec<u8>, PhpArray)>,
    /// wp_widgets_init() ran.
    pub initialized: bool,
    /// WP_Widget_Recent_Comments's static $first_instance was used.
    pub recent_comments_shown: bool,
    /// WP_Widget_Calendar's static $instance counter.
    pub calendars_shown: i64,
    /// WP_Widget_Categories's static $first_dropdown was used.
    pub categories_dropdown_shown: bool,
}

fn state<C: ThemeContext>(ctx: &mut C) -> &mut WidgetState {
    &mut ctx.theme_state().classic.widgets
}

fn bytes(value: Option<&Value>) -> Vec<u8> {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Int(n)) => n.to_string().into_bytes(),
        _ => Vec::new(),
    }
}

/// register_sidebar( $args ).
pub fn register_sidebar<C: ThemeContext>(
    ctx: &mut C,
    args: PhpArray,
) -> Result<Vec<u8>, ThemeError> {
    crate::comments::require_unhooked(ctx, &["register_sidebar_defaults"])?;
    let i = state(ctx).sidebars.len() + 1;
    let id_is_empty = !args.get(&key("id")).is_some_and(Value::to_bool);
    if id_is_empty {
        return unsupported("register_sidebar() without an id");
    }
    let defaults: [(&str, Value); 11] = [
        ("name", text(&format!("Sidebar {i}"))),
        ("id", text(&format!("sidebar-{i}"))),
        ("description", text("")),
        ("class", text("")),
        (
            "before_widget",
            text("<li id=\"%1$s\" class=\"widget %2$s\">"),
        ),
        ("after_widget", text("</li>\n")),
        ("before_title", text("<h2 class=\"widgettitle\">")),
        ("after_title", text("</h2>\n")),
        ("before_sidebar", text("")),
        ("after_sidebar", text("")),
        ("show_in_rest", Value::Bool(false)),
    ];
    // wp_parse_args( $args, $defaults ): array_merge( $defaults, $args ),
    // so the defaults' order, then any other arguments.
    let mut sidebar = PhpArray::new();
    for (name, value) in defaults {
        sidebar.insert(key(name), value);
    }
    for (k, value) in args.iter() {
        if matches!(k, Key::Int(_)) {
            return unsupported("register_sidebar() with numeric argument keys");
        }
        sidebar.insert(k.clone(), value.clone());
    }
    let id = bytes(sidebar.get(&key("id")));
    let sidebars = &mut state(ctx).sidebars;
    match sidebars.iter_mut().find(|(known, _)| *known == id) {
        Some(entry) => entry.1 = sidebar.clone(),
        None => sidebars.push((id.clone(), sidebar.clone())),
    }
    super::supports::add_theme_support(ctx, "widgets", Vec::new())?;
    do_action(ctx, "register_sidebar", &[Value::Array(sidebar)]);
    take_hook_error(ctx)?;
    Ok(id)
}

/// wp_widgets_init(): the core widgets are registered (only the block
/// widget renders), then `widgets_init`.
pub fn wp_widgets_init<C: ThemeContext + 'static>(ctx: &mut C) -> Result<(), ThemeError> {
    if state(ctx).initialized {
        return Ok(());
    }
    state(ctx).initialized = true;
    // register_widget( 'WP_Widget_Recent_Comments' ): its constructor hooks
    // the comment link style when the widget is in an active sidebar.
    if is_active_widget_base(ctx, b"recent-comments")? {
        super::add_action(
            ctx,
            "wp_head",
            "WP_Widget_Recent_Comments::recent_comments_style",
            10,
            recent_comments_style,
        );
    }
    do_action(ctx, "widgets_init", &[]);
    take_hook_error(ctx)
}

/// is_active_widget( false, false, $id_base ): a widget of that base in a
/// sidebar other than the inactive and orphaned ones.
fn is_active_widget_base<C: ThemeContext>(ctx: &mut C, id_base: &[u8]) -> Result<bool, ThemeError> {
    let sidebars = wp_get_sidebars_widgets(ctx)?;
    for (sidebar, widgets) in sidebars.iter() {
        let name = match sidebar {
            Key::String(name) => name.clone(),
            Key::Int(n) => n.to_string().into_bytes(),
        };
        if name == b"wp_inactive_widgets" || name.starts_with(b"orphaned_widgets") {
            continue;
        }
        let Value::Array(widgets) = widgets else {
            continue;
        };
        for (_, widget) in widgets.iter() {
            let Value::String(widget) = widget else {
                continue;
            };
            // _get_widget_id_base(): preg_replace( '/-[0-9]+$/', '', $id ).
            let digits = widget
                .iter()
                .rev()
                .take_while(|c| c.is_ascii_digit())
                .count();
            let base =
                if digits > 0 && widget.len() > digits && widget[widget.len() - digits - 1] == b'-'
                {
                    &widget[..widget.len() - digits - 1]
                } else {
                    widget.as_slice()
                };
            if base == id_base {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// WP_Widget_Recent_Comments::recent_comments_style().
fn recent_comments_style<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    if !super::supports::current_theme_supports(ctx, "widgets", &[])? {
        return Ok(());
    }
    let show = apply_filters(
        ctx,
        "show_recent_comments_widget_style",
        Value::Bool(true),
        &[text("recent-comments")],
    );
    take_hook_error(ctx)?;
    if !show.to_bool() {
        return Ok(());
    }
    echo(
        ctx,
        b"<style>.recentcomments a{display:inline !important;padding:0 !important;margin:0 !important;}</style>",
    );
    Ok(())
}

/// sanitize_title() for a sidebar index.
fn sanitize_title<C: ThemeContext>(ctx: &mut C, title: &[u8]) -> Result<Vec<u8>, ThemeError> {
    wprs_formatting::slug::sanitize_title::<C, ()>(ctx, title, b"")
        .map_err(|e| ThemeError::Unsupported(format!("sanitize_title: {e:?}")))
}

/// wp_get_sidebars_widgets().
pub fn wp_get_sidebars_widgets<C: ThemeContext>(ctx: &mut C) -> Result<PhpArray, ThemeError> {
    let mut widgets =
        match wprs_options::get(ctx, "sidebars_widgets", Some(Value::Array(PhpArray::new())))? {
            Value::Array(widgets) => widgets,
            other => {
                let filtered = apply_filters(ctx, "sidebars_widgets", other, &[]);
                take_hook_error(ctx)?;
                return match filtered {
                    Value::Array(array) => Ok(array),
                    _ => unsupported("non-array sidebars_widgets"),
                };
            }
        };
    widgets.remove(&key("array_version"));
    let filtered = apply_filters(ctx, "sidebars_widgets", Value::Array(widgets), &[]);
    take_hook_error(ctx)?;
    match filtered {
        Value::Array(array) => Ok(array),
        _ => unsupported("non-array sidebars_widgets filter results"),
    }
}

/// is_active_sidebar( $index ) for a string index.
pub fn is_active_sidebar<C: ThemeContext>(ctx: &mut C, index: &str) -> Result<bool, ThemeError> {
    let index = sanitize_title(ctx, index.as_bytes())?;
    let widgets = wp_get_sidebars_widgets(ctx)?;
    let active = widgets
        .get(&Key::from_bytes(index.clone()))
        .is_some_and(Value::to_bool);
    let filtered = apply_filters(
        ctx,
        "is_active_sidebar",
        Value::Bool(active),
        &[Value::String(index)],
    );
    take_hook_error(ctx)?;
    Ok(filtered.to_bool())
}

/// The id_bases of the core widget classes in the widget factory.
const CORE: &[&str] = &[
    "pages",
    "calendar",
    "archives",
    "links",
    "media_audio",
    "media_image",
    "media_gallery",
    "media_video",
    "meta",
    "search",
    "text",
    "categories",
    "recent-posts",
    "recent-comments",
    "rss",
    "tag_cloud",
    "nav_menu",
    "custom_html",
    "block",
];

/// The registered widget for an id: (name, classname, instance) of a block
/// widget, None when no registered widget has the id.
fn registered_widget<C: ThemeContext>(
    ctx: &mut C,
    id: &[u8],
) -> Result<Option<(String, i64, PhpArray)>, ThemeError> {
    let id = String::from_utf8_lossy(id).into_owned();
    let Some((base, number)) = id.rsplit_once('-') else {
        return Ok(None);
    };
    let Ok(number) = number.parse::<i64>() else {
        return Ok(None);
    };
    if !CORE.contains(&base) {
        return Ok(None);
    }
    let option = wprs_options::get(ctx, &format!("widget_{base}"), None)?;
    let instance = match option {
        Value::Array(instances) => instances.get(&Key::Int(number)).cloned(),
        _ => None,
    };
    let Some(instance) = instance else {
        return Ok(None);
    };
    if base != "block" && super::legacy_widgets::classname(base).is_none() {
        return unsupported(format!("the {base} widget"));
    }
    match instance {
        Value::Array(instance) => Ok(Some((base.to_owned(), number, instance))),
        _ => unsupported(format!("non-array {base} widget instance")),
    }
}

/// WP_Widget_Block::get_dynamic_classname().
fn dynamic_classname<C: ThemeContext>(ctx: &mut C, content: &[u8]) -> Result<Vec<u8>, ThemeError> {
    let blocks =
        wprs_blocks::parse_blocks(ctx, content).map_err(|e| ThemeError::Unsupported(e.into()))?;
    let name = blocks.first().and_then(|b| b.name.clone());
    let classname = match name.as_deref() {
        Some(b"core/paragraph") => "widget_block widget_text",
        Some(b"core/calendar") => "widget_block widget_calendar",
        Some(b"core/search") => "widget_block widget_search",
        Some(b"core/html") => "widget_block widget_custom_html",
        Some(b"core/archives") => "widget_block widget_archive",
        Some(b"core/latest-posts") => "widget_block widget_recent_entries",
        Some(b"core/latest-comments") => "widget_block widget_recent_comments",
        Some(b"core/tag-cloud") => "widget_block widget_tag_cloud",
        Some(b"core/categories") => "widget_block widget_categories",
        Some(b"core/audio") => "widget_block widget_media_audio",
        Some(b"core/video") => "widget_block widget_media_video",
        Some(b"core/image") => "widget_block widget_media_image",
        Some(b"core/gallery") => "widget_block widget_media_gallery",
        Some(b"core/rss") => "widget_block widget_rss",
        _ => "widget_block",
    };
    let filtered = apply_filters(
        ctx,
        "widget_block_dynamic_classname",
        text(classname),
        &[name.map_or(Value::Null, Value::String)],
    );
    take_hook_error(ctx)?;
    match filtered {
        Value::String(s) => Ok(s),
        _ => unsupported("non-string widget_block_dynamic_classname results"),
    }
}

/// sprintf() with `%1$s` and `%2$s` (the before_widget and before_sidebar
/// substitutions).
fn sprintf2(format: &[u8], first: &[u8], second: &[u8]) -> Result<Vec<u8>, ThemeError> {
    let mut out = Vec::new();
    let mut i = 0;
    let mut next = 0;
    while i < format.len() {
        if format[i] != b'%' {
            out.push(format[i]);
            i += 1;
            continue;
        }
        let rest = &format[i + 1..];
        if rest.starts_with(b"%") {
            out.push(b'%');
            i += 2;
        } else if rest.starts_with(b"1$s") {
            out.extend(first);
            i += 4;
        } else if rest.starts_with(b"2$s") {
            out.extend(second);
            i += 4;
        } else if rest.starts_with(b"s") {
            out.extend(if next == 0 { first } else { second });
            next += 1;
            i += 2;
        } else {
            return unsupported("sprintf() conversions in sidebar markup");
        }
    }
    Ok(out)
}

/// dynamic_sidebar( $index ) for a string index.
pub fn dynamic_sidebar<C: ThemeContext + 'static>(
    ctx: &mut C,
    index: &str,
) -> Result<bool, ThemeError> {
    let mut index = sanitize_title(ctx, index.as_bytes())?;
    for (id, sidebar) in state(ctx).sidebars.clone() {
        let name = bytes(sidebar.get(&key("name")));
        if sanitize_title(ctx, &name)? == index {
            index = id;
            break;
        }
    }
    let widgets = wp_get_sidebars_widgets(ctx)?;
    let sidebar = state(ctx)
        .sidebars
        .iter()
        .find(|(id, _)| *id == index)
        .map(|(_, sidebar)| sidebar.clone());
    let ids = match widgets.get(&Key::from_bytes(index.clone())) {
        Some(Value::Array(ids)) if !ids.is_empty() => Some(ids.clone()),
        _ => None,
    };
    let (Some(mut sidebar), Some(ids)) = (sidebar, ids) else {
        for action in ["dynamic_sidebar_before", "dynamic_sidebar_after"] {
            do_action(
                ctx,
                action,
                &[Value::String(index.clone()), Value::Bool(false)],
            );
            take_hook_error(ctx)?;
        }
        let filtered = apply_filters(
            ctx,
            "dynamic_sidebar_has_widgets",
            Value::Bool(false),
            &[Value::String(index)],
        );
        take_hook_error(ctx)?;
        return Ok(filtered.to_bool());
    };
    let before_sidebar = sprintf2(
        &bytes(sidebar.get(&key("before_sidebar"))),
        &bytes(sidebar.get(&key("id"))),
        &bytes(sidebar.get(&key("class"))),
    )?;
    sidebar.insert(key("before_sidebar"), Value::String(before_sidebar.clone()));
    do_action(
        ctx,
        "dynamic_sidebar_before",
        &[Value::String(index.clone()), Value::Bool(true)],
    );
    take_hook_error(ctx)?;
    echo(ctx, &before_sidebar);
    crate::comments::require_unhooked(
        ctx,
        &[
            "dynamic_sidebar_params",
            "dynamic_sidebar",
            "widget_display_callback",
        ],
    )?;
    let mut did_one = false;
    for (_, id) in ids.iter() {
        let id = match id {
            Value::String(id) => id.clone(),
            _ => continue,
        };
        let Some((base, number, instance)) = registered_widget(ctx, &id)? else {
            continue;
        };
        let attr_id = wprs_feeds::content::replace(&id, b"\\", b"_");
        display_widget(ctx, &sidebar, &id, &attr_id, &base, number, &instance)?;
        did_one = true;
    }
    echo(ctx, bytes(sidebar.get(&key("after_sidebar"))));
    do_action(
        ctx,
        "dynamic_sidebar_after",
        &[Value::String(index.clone()), Value::Bool(true)],
    );
    take_hook_error(ctx)?;
    let filtered = apply_filters(
        ctx,
        "dynamic_sidebar_has_widgets",
        Value::Bool(did_one),
        &[Value::String(index)],
    );
    take_hook_error(ctx)?;
    Ok(filtered.to_bool())
}

/// The registered widget's callback with the sidebar's params:
/// WP_Widget::display_callback() for the ported core widgets, and
/// WP_Widget_Block::widget(). `attr_id` is the id substituted into
/// before_widget.
fn display_widget<C: ThemeContext + 'static>(
    ctx: &mut C,
    sidebar: &PhpArray,
    id: &[u8],
    attr_id: &[u8],
    base: &str,
    number: i64,
    instance: &PhpArray,
) -> Result<(), ThemeError> {
    if let Some(classname) = super::legacy_widgets::classname(base) {
        let mut args = sidebar.clone();
        let before_widget = sprintf2(
            &bytes(sidebar.get(&key("before_widget"))),
            attr_id,
            classname.as_bytes(),
        )?;
        args.insert(key("widget_id"), Value::String(id.to_vec()));
        args.insert(key("before_widget"), Value::String(before_widget));
        return super::legacy_widgets::widget(ctx, base, number, &args, instance);
    }
    let before_widget = sprintf2(
        &bytes(sidebar.get(&key("before_widget"))),
        attr_id,
        b"widget_block",
    )?;
    block_widget(
        ctx,
        &before_widget,
        &bytes(sidebar.get(&key("after_widget"))),
        instance,
    )
}

/// the_widget( $widget, $instance, $args ) for a core widget class given by
/// id_base, as render_block_core_legacy_widget calls it: the default args
/// (`<div class="widget %s">` around the widget), instance number -1.
pub(crate) fn the_widget<C: ThemeContext + 'static>(
    ctx: &mut C,
    id_base: &str,
    instance: &PhpArray,
) -> Result<(), ThemeError> {
    let classname = if id_base == "block" {
        "widget_block"
    } else {
        match super::legacy_widgets::classname(id_base) {
            Some(classname) => classname,
            None => return unsupported(format!("the {id_base} widget")),
        }
    };
    crate::comments::require_unhooked(ctx, &["widget_display_callback", "the_widget"])?;
    let before_widget = format!("<div class=\"widget {classname}\">").into_bytes();
    if id_base == "block" {
        return block_widget(ctx, &before_widget, b"</div>", instance);
    }
    let mut args = PhpArray::new();
    args.insert(key("before_widget"), Value::String(before_widget));
    args.insert(key("after_widget"), text("</div>"));
    args.insert(key("before_title"), text("<h2 class=\"widgettitle\">"));
    args.insert(key("after_title"), text("</h2>"));
    super::legacy_widgets::widget(ctx, id_base, -1, &args, instance)
}

/// The id_base of a core widget class registered in the widget factory and
/// ported here; None when no registered widget class has it.
pub(crate) fn factory_widget_base(id_base: &[u8]) -> Result<Option<&'static str>, ThemeError> {
    let Some(base) = CORE.iter().find(|base| base.as_bytes() == id_base) else {
        return Ok(None);
    };
    if *base != "block" && super::legacy_widgets::classname(base).is_none() {
        return unsupported(format!("the {base} widget"));
    }
    Ok(Some(base))
}

/// WP_Widget_Block::widget() after before_widget substitution.
fn block_widget<C: ThemeContext>(
    ctx: &mut C,
    before_widget: &[u8],
    after_widget: &[u8],
    instance: &PhpArray,
) -> Result<(), ThemeError> {
    // wp_parse_args( $instance, array( 'content' => '' ) ).
    let content = bytes(instance.get(&key("content")));
    let classname = dynamic_classname(ctx, &content)?;
    echo(
        ctx,
        wprs_feeds::content::replace(before_widget, b"widget_block", &classname),
    );
    let mut instance_value = PhpArray::new();
    instance_value.insert(key("content"), Value::String(content.clone()));
    for (k, v) in instance.iter() {
        if *k != key("content") {
            instance_value.insert(k.clone(), v.clone());
        }
    }
    let rendered = apply_filters(
        ctx,
        "widget_block_content",
        Value::String(content),
        &[Value::Array(instance_value), Value::Null],
    );
    take_hook_error(ctx)?;
    match rendered {
        Value::String(html) => echo(ctx, html),
        _ => return unsupported("non-string widget_block_content results"),
    }
    echo(ctx, after_widget);
    Ok(())
}

/// wp_render_widget( $widget_id, $sidebar_id ): the widget's output with
/// its sidebar's args (empty ones for wp_inactive_widgets), '' for an
/// unknown widget or sidebar.
pub fn wp_render_widget<C: ThemeContext + 'static>(
    ctx: &mut C,
    widget_id: &[u8],
    sidebar_id: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    let sidebar = match state(ctx).sidebars.iter().find(|(id, _)| id == sidebar_id) {
        Some((_, sidebar)) => Some(sidebar.clone()),
        None if sidebar_id == b"wp_inactive_widgets" => Some(PhpArray::new()),
        None => None,
    };
    wp_render_widget_with_sidebar(ctx, widget_id, sidebar_id, sidebar)
}

/// wp_render_widget( $widget_id, $sidebar_id ) using a caller-resolved
/// `$wp_registered_sidebars[$sidebar_id]` entry (supports block themes, where
/// `_wp_block_theme_register_classic_sidebars()` loads `wp_classic_sidebars`).
pub fn wp_render_widget_with_sidebar<C: ThemeContext + 'static>(
    ctx: &mut C,
    widget_id: &[u8],
    sidebar_id: &[u8],
    sidebar: Option<PhpArray>,
) -> Result<Vec<u8>, ThemeError> {
    let Some(sidebar) = sidebar else {
        return Ok(Vec::new());
    };
    let Some((base, number, instance)) = registered_widget(ctx, widget_id)? else {
        return Ok(Vec::new());
    };
    let _ = sidebar_id;
    crate::comments::require_unhooked(
        ctx,
        &[
            "dynamic_sidebar_params",
            "dynamic_sidebar",
            "widget_display_callback",
        ],
    )?;
    super::ob_start(ctx);
    let result = display_widget(
        ctx, &sidebar, widget_id, widget_id, &base, number, &instance,
    );
    let output = super::ob_get_clean(ctx).unwrap_or_default();
    result?;
    Ok(output)
}

/// wp_render_widget_control( $id ): WP_Widget::form_callback() for the
/// widget's number. None when the widget is not registered.
pub fn wp_render_widget_control<C: ThemeContext>(
    ctx: &mut C,
    widget_id: &[u8],
) -> Result<Option<Vec<u8>>, ThemeError> {
    let Some((base, number, instance)) = registered_widget(ctx, widget_id)? else {
        return Ok(None);
    };
    crate::comments::require_unhooked(ctx, &["widget_form_callback", "in_widget_form"])?;
    if base != "block" {
        return Ok(Some(super::widget_forms::form(
            ctx, &base, number, &instance,
        )?));
    }
    // WP_Widget_Block::form(): wp_parse_args( $instance, $default_instance ).
    let content = bytes(instance.get(&key("content")));
    Ok(Some(block_widget_form(number, &content)))
}

/// WP_REST_Widget_Types_Controller::get_widget_form(): the form of an
/// instance that need not be saved.
pub fn widget_form_for_instance<C: ThemeContext>(
    ctx: &mut C,
    id_base: &str,
    number: i64,
    instance: &PhpArray,
) -> Result<Vec<u8>, ThemeError> {
    crate::comments::require_unhooked(ctx, &["widget_form_callback", "in_widget_form"])?;
    if id_base == "block" {
        let content = bytes(instance.get(&key("content")));
        return Ok(block_widget_form(number, &content));
    }
    super::widget_forms::form(ctx, id_base, number, instance)
}

/// WP_REST_Widget_Types_Controller::get_widget_preview(): the_widget()'s
/// output for an instance.
pub fn widget_preview<C: ThemeContext + 'static>(
    ctx: &mut C,
    id_base: &str,
    instance: &PhpArray,
) -> Result<Vec<u8>, ThemeError> {
    super::ob_start(ctx);
    let result = the_widget(ctx, id_base, instance);
    let output = super::ob_get_clean(ctx).unwrap_or_default();
    result?;
    Ok(output)
}

/// WP_Widget_Block::form() for `widget-block-<number>`.
fn block_widget_form(number: i64, content: &[u8]) -> Vec<u8> {
    let base = "block";
    let content = String::from_utf8_lossy(content).into_owned();
    // esc_textarea(): htmlspecialchars( ENT_QUOTES ).
    let mut escaped = String::with_capacity(content.len());
    for c in content.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#039;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            c => escaped.push(c),
        }
    }
    let field_id = format!("widget-{base}-{number}-content");
    let field_name = format!("widget-{base}[{number}][content]");
    format!(
            "\t\t<p>\n\t\t\t<label for=\"{field_id}\">\n\t\t\t\tBlock HTML:\t\t\t</label>\n\t\t\t<textarea id=\"{field_id}\" name=\"{field_name}\" rows=\"6\" cols=\"50\" class=\"widefat code\">{escaped}</textarea>\n\t\t</p>\n\t\t"
        )
        .into_bytes()
}

/// wp_render_widget_control() for a registered block widget whose number has
/// no stored instance: form_callback() falls back to an empty instance.
pub fn wp_render_unsaved_widget_control<C: ThemeContext>(
    ctx: &mut C,
    widget_id: &[u8],
) -> Result<Option<Vec<u8>>, ThemeError> {
    let id = String::from_utf8_lossy(widget_id).into_owned();
    let Some((base, number)) = id.rsplit_once('-') else {
        return Ok(None);
    };
    let Ok(number) = number.parse::<i64>() else {
        return Ok(None);
    };
    if base != "block" {
        return unsupported(format!("the {base} widget form"));
    }
    crate::comments::require_unhooked(ctx, &["widget_form_callback", "in_widget_form"])?;
    Ok(Some(block_widget_form(number, b"")))
}

/// The settings instance of a registered widget ( $all_instances[ $number ] ).
pub fn widget_instance<C: ThemeContext>(
    ctx: &mut C,
    widget_id: &[u8],
) -> Result<Option<(String, PhpArray)>, ThemeError> {
    Ok(registered_widget(ctx, widget_id)?.map(|(base, _, instance)| (base, instance)))
}

/// wp_use_widgets_block_editor(): whether the widgets screens and the
/// Customizer use the block editor.
pub fn wp_use_widgets_block_editor<C: ThemeContext>(ctx: &mut C) -> Result<bool, ThemeError> {
    let supports = super::supports::current_theme_supports(ctx, "widgets-block-editor", &[])?;
    let filtered = apply_filters(ctx, "use_widgets_block_editor", Value::Bool(supports), &[]);
    take_hook_error(ctx)?;
    Ok(filtered.to_bool())
}
