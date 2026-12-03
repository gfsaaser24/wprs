//! The constructors of the core widget classes in wp-includes/widgets/ (other than
//! the media widgets): `parent::__construct()` arguments, `$alt_option_name` and the
//! hooks the constructor adds.

use crate::widget_class::WpWidget;
use crate::widgets_api::{WidgetRegistry, is_active_widget};
use wprs_formatting::escaping::EscapeContext;
use wprs_php::{Key, PhpArray, Value};

/// A hook a constructor added: (hook, method, priority).
pub type ConstructorHook = (&'static str, &'static str, i64);

struct CoreWidget {
    class: &'static str,
    id_base: &'static str,
    name: &'static str,
    classname: Option<&'static str>,
    description: &'static str,
    rest: bool,
    control: Option<(i64, i64)>,
    alt_option: Option<&'static str>,
}

const CORE: &[CoreWidget] = &[
    CoreWidget {
        class: "WP_Nav_Menu_Widget",
        id_base: "nav_menu",
        name: "Navigation Menu",
        classname: None,
        description: "Add a navigation menu to your sidebar.",
        rest: true,
        control: None,
        alt_option: None,
    },
    CoreWidget {
        class: "WP_Widget_Archives",
        id_base: "archives",
        name: "Archives",
        classname: Some("widget_archive"),
        description: "A monthly archive of your site&#8217;s Posts.",
        rest: true,
        control: None,
        alt_option: None,
    },
    CoreWidget {
        class: "WP_Widget_Block",
        id_base: "block",
        name: "Block",
        classname: Some("widget_block"),
        description: "A widget containing a block.",
        rest: true,
        control: Some((400, 350)),
        alt_option: None,
    },
    CoreWidget {
        class: "WP_Widget_Calendar",
        id_base: "calendar",
        name: "Calendar",
        classname: Some("widget_calendar"),
        description: "A calendar of your site\u{2019}s posts.",
        rest: true,
        control: None,
        alt_option: None,
    },
    CoreWidget {
        class: "WP_Widget_Categories",
        id_base: "categories",
        name: "Categories",
        classname: Some("widget_categories"),
        description: "A list or dropdown of categories.",
        rest: true,
        control: None,
        alt_option: None,
    },
    CoreWidget {
        class: "WP_Widget_Custom_HTML",
        id_base: "custom_html",
        name: "Custom HTML",
        classname: Some("widget_custom_html"),
        description: "Arbitrary HTML code.",
        rest: true,
        control: Some((400, 350)),
        alt_option: None,
    },
    CoreWidget {
        class: "WP_Widget_Links",
        id_base: "links",
        name: "Links",
        classname: None,
        description: "Your blogroll",
        rest: false,
        control: None,
        alt_option: None,
    },
    CoreWidget {
        class: "WP_Widget_Meta",
        id_base: "meta",
        name: "Meta",
        classname: Some("widget_meta"),
        description: "Login, RSS, &amp; WordPress.org links.",
        rest: true,
        control: None,
        alt_option: None,
    },
    CoreWidget {
        class: "WP_Widget_Pages",
        id_base: "pages",
        name: "Pages",
        classname: Some("widget_pages"),
        description: "A list of your site&#8217;s Pages.",
        rest: true,
        control: None,
        alt_option: None,
    },
    CoreWidget {
        class: "WP_Widget_Recent_Comments",
        id_base: "recent-comments",
        name: "Recent Comments",
        classname: Some("widget_recent_comments"),
        description: "Your site&#8217;s most recent comments.",
        rest: true,
        control: None,
        alt_option: Some("widget_recent_comments"),
    },
    CoreWidget {
        class: "WP_Widget_Recent_Posts",
        id_base: "recent-posts",
        name: "Recent Posts",
        classname: Some("widget_recent_entries"),
        description: "Your site&#8217;s most recent Posts.",
        rest: true,
        control: None,
        alt_option: Some("widget_recent_entries"),
    },
    CoreWidget {
        class: "WP_Widget_RSS",
        id_base: "rss",
        name: "RSS",
        classname: None,
        description: "Entries from any RSS or Atom feed.",
        rest: true,
        control: Some((400, 200)),
        alt_option: None,
    },
    CoreWidget {
        class: "WP_Widget_Search",
        id_base: "search",
        name: "Search",
        classname: Some("widget_search"),
        description: "A search form for your site.",
        rest: true,
        control: None,
        alt_option: None,
    },
    CoreWidget {
        class: "WP_Widget_Tag_Cloud",
        id_base: "tag_cloud",
        name: "Tag Cloud",
        classname: None,
        description: "A cloud of your most used tags.",
        rest: true,
        control: None,
        alt_option: None,
    },
    CoreWidget {
        class: "WP_Widget_Text",
        id_base: "text",
        name: "Text",
        classname: Some("widget_text"),
        description: "Arbitrary text.",
        rest: true,
        control: Some((400, 350)),
        alt_option: None,
    },
];

/// The classes `core_widget()` builds.
pub fn core_widget_classes() -> impl Iterator<Item = &'static str> {
    CORE.iter().map(|w| w.class)
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

/// `new $class()` for a core widget class: the object, and the hooks the constructor
/// added as (hook, method, priority).
pub fn core_widget<C: EscapeContext>(
    ctx: &mut C,
    registry: &mut WidgetRegistry,
    class: &str,
    customize_preview: bool,
) -> Option<(WpWidget, Vec<ConstructorHook>)> {
    let spec = CORE.iter().find(|w| w.class == class)?;
    let mut options = PhpArray::new();
    let mut put = |k: &str, v: Value| options.insert(Key::from_bytes(k.as_bytes().to_vec()), v);
    if let Some(classname) = spec.classname {
        put("classname", text(classname));
    }
    put("description", text(spec.description));
    put("customize_selective_refresh", Value::Bool(true));
    if spec.rest {
        put("show_instance_in_rest", Value::Bool(true));
    }
    let mut control = PhpArray::new();
    if let Some((width, height)) = spec.control {
        control.insert(Key::from_bytes(b"width".to_vec()), Value::Int(width));
        control.insert(Key::from_bytes(b"height".to_vec()), Value::Int(height));
    }
    let mut widget = WpWidget::new(
        ctx,
        spec.class,
        &text(spec.id_base),
        &text(spec.name),
        &Value::Array(options),
        &Value::Array(control),
    );
    widget.alt_option_name = spec.alt_option.map(|a| a.as_bytes().to_vec());
    let mut hooks = Vec::new();
    match spec.class {
        "WP_Widget_Block" => hooks.push((
            "is_wide_widget_in_customizer",
            "set_is_wide_widget_in_customizer",
            10,
        )),
        "WP_Widget_Recent_Comments" => {
            let active = is_active_widget(
                ctx,
                registry,
                &Value::Bool(false),
                &Value::Bool(false),
                &text(spec.id_base),
                true,
            );
            if active.is_some_and(|v| v.to_bool()) || customize_preview {
                hooks.push(("wp_head", "recent_comments_style", 10));
            }
        }
        _ => {}
    }
    Some((widget, hooks))
}

/// `WP_Widget_RSS::form( $instance )` for widget number `number`: what it echoes.
pub fn rss_widget_form<C: wprs_formatting::url::UrlContext + EscapeContext>(
    ctx: &mut C,
    number: &Value,
    instance: &Value,
) -> Option<Vec<u8>> {
    let empty = match instance {
        Value::Array(a) => a.iter().next().is_none(),
        Value::Null | Value::Bool(false) => true,
        Value::String(s) => s.is_empty() || s == b"0",
        _ => false,
    };
    let mut instance = if empty {
        let mut d = PhpArray::new();
        for (k, v) in [
            ("title", text("")),
            ("url", text("")),
            ("items", Value::Int(10)),
            ("error", Value::Bool(false)),
            ("show_summary", Value::Int(0)),
            ("show_author", Value::Int(0)),
            ("show_date", Value::Int(0)),
        ] {
            d.insert(Key::from_bytes(k.as_bytes().to_vec()), v);
        }
        d
    } else {
        match instance {
            Value::Array(a) => a.clone(),
            _ => return None,
        }
    };
    instance.insert(Key::from_bytes(b"number".to_vec()), number.clone());
    Some(crate::widgets_api::wp_widget_rss_form(
        ctx,
        &instance,
        &Value::Null,
    ))
}

/// `WP_Widget_RSS::update( $new_instance, $old_instance )`: `None` when the URL changed
/// and wp_widget_rss_process() would fetch the feed.
pub fn rss_widget_update<C: wprs_formatting::url::UrlContext>(
    ctx: &mut C,
    new_instance: &PhpArray,
    old_instance: &PhpArray,
) -> Option<PhpArray> {
    let set = |a: &PhpArray| {
        a.get_bytes(b"url")
            .filter(|v| !matches!(v, Value::Null))
            .cloned()
    };
    let test_url = match (set(new_instance), set(old_instance)) {
        (Some(_), None) => true,
        (Some(n), Some(o)) => !strict_identical(&n, &o),
        (None, _) => false,
    };
    if test_url {
        return None;
    }
    Some(crate::widgets_api::wp_widget_rss_process(ctx, new_instance))
}

fn strict_identical(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::String(x), Value::String(y)) => x == y,
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Null, Value::Null) => true,
        (Value::Array(x), Value::Array(y)) => x == y,
        _ => false,
    }
}
