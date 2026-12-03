//! wp-includes/theme.php::get_theme_starter_content(): the core starter
//! content merged with what the theme declared with
//! `add_theme_support( 'starter-content', ... )`. The site locale is en_US,
//! so `_x()` returns its text.
use crate::Ctx;
use wprs_php::{Key, PhpArray, Value};

type Result<T> = std::result::Result<T, String>;

fn key(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

fn text(value: &str) -> Value {
    Value::String(value.as_bytes().to_vec())
}

/// `array( 'k' => v, ... )`.
fn assoc(pairs: Vec<(&str, Value)>) -> Value {
    let mut array = PhpArray::new();
    for (name, value) in pairs {
        array.insert(key(name), value);
    }
    Value::Array(array)
}

/// `array( v, ... )`.
fn list(values: Vec<Value>) -> Value {
    let mut array = PhpArray::new();
    for (index, value) in values.into_iter().enumerate() {
        array.insert(Key::Int(index as i64), value);
    }
    Value::Array(array)
}

fn as_array(value: Option<&Value>) -> Option<&PhpArray> {
    match value {
        Some(Value::Array(array)) => Some(array),
        _ => None,
    }
}

/// `! empty( $array[ $key ] )`.
fn not_empty(array: &PhpArray, key: &Key) -> bool {
    array.get(key).is_some_and(Value::to_bool)
}

/// array_merge() of two string-keyed arrays: the right side wins in place.
fn array_merge(left: &PhpArray, right: &PhpArray) -> PhpArray {
    let mut merged = PhpArray::new();
    let mut next = 0;
    for source in [left, right] {
        for (k, v) in source.iter() {
            match k {
                Key::Int(_) => {
                    merged.insert(Key::Int(next), v.clone());
                    next += 1;
                }
                Key::String(_) => merged.insert(k.clone(), v.clone()),
            }
        }
    }
    merged
}

/// `$array[ $key ][] = $value` on a nested level.
fn append(array: &mut PhpArray, key: Key, value: Value) {
    let mut inner = match array.get(&key) {
        Some(Value::Array(inner)) => inner.clone(),
        _ => PhpArray::new(),
    };
    let index = inner
        .iter()
        .filter_map(|(k, _)| if let Key::Int(n) = k { Some(*n) } else { None })
        .max()
        .map_or(0, |n| n + 1);
    inner.insert(Key::Int(index), value);
    array.insert(key, Value::Array(inner));
}

fn sub_array_mut<'a>(array: &'a mut PhpArray, key: &Key) -> &'a mut PhpArray {
    if !matches!(array.get(key), Some(Value::Array(_))) {
        array.insert(key.clone(), Value::Array(PhpArray::new()));
    }
    match array.get_mut(key) {
        Some(Value::Array(inner)) => inner,
        _ => unreachable!("just inserted an array"),
    }
}

fn core_widgets() -> PhpArray {
    let business = [
        "<strong>Address</strong>\n",
        "123 Main Street\n",
        "New York, NY 10001\n\n",
        "<strong>Hours</strong>\n",
        "Monday&ndash;Friday: 9:00AM&ndash;5:00PM\n",
        "Saturday &amp; Sunday: 11:00AM&ndash;3:00PM",
    ]
    .concat();
    let titled =
        |kind: &str, title: &str| list(vec![text(kind), assoc(vec![("title", text(title))])]);
    let mut widgets = PhpArray::new();
    let mut put = |name: &str, value: Value| widgets.insert(key(name), value);
    put(
        "text_business_info",
        list(vec![
            text("text"),
            assoc(vec![
                ("title", text("Find Us")),
                ("text", text(&business)),
                ("filter", Value::Bool(true)),
                ("visual", Value::Bool(true)),
            ]),
        ]),
    );
    put(
        "text_about",
        list(vec![
            text("text"),
            assoc(vec![
                ("title", text("About This Site")),
                (
                    "text",
                    text(
                        "This may be a good place to introduce yourself and your site or include some credits.",
                    ),
                ),
                ("filter", Value::Bool(true)),
                ("visual", Value::Bool(true)),
            ]),
        ]),
    );
    put("archives", titled("archives", "Archives"));
    put("calendar", titled("calendar", "Calendar"));
    put("categories", titled("categories", "Categories"));
    put("meta", titled("meta", "Meta"));
    put(
        "recent-comments",
        titled("recent-comments", "Recent Comments"),
    );
    put("recent-posts", titled("recent-posts", "Recent Posts"));
    put("search", titled("search", "Search"));
    widgets
}

fn core_nav_menus(home: Vec<u8>) -> PhpArray {
    let mut menus = PhpArray::new();
    menus.insert(
        key("link_home"),
        assoc(vec![
            ("type", text("custom")),
            ("title", text("Home")),
            ("url", Value::String(home)),
        ]),
    );
    for (name, object) in [
        ("page_home", "{{home}}"),
        ("page_about", "{{about}}"),
        ("page_blog", "{{blog}}"),
        ("page_news", "{{news}}"),
        ("page_contact", "{{contact}}"),
    ] {
        menus.insert(
            key(name),
            assoc(vec![
                ("type", text("post_type")),
                ("object", text("page")),
                ("object_id", text(object)),
            ]),
        );
    }
    for (name, title, url) in [
        ("link_email", "Email", "mailto:wordpress@example.com"),
        (
            "link_facebook",
            "Facebook",
            "https://www.facebook.com/wordpress",
        ),
        ("link_foursquare", "Foursquare", "https://foursquare.com/"),
        ("link_github", "GitHub", "https://github.com/wordpress/"),
        (
            "link_instagram",
            "Instagram",
            "https://www.instagram.com/explore/tags/wordcamp/",
        ),
        (
            "link_linkedin",
            "LinkedIn",
            "https://www.linkedin.com/company/1089783",
        ),
        ("link_pinterest", "Pinterest", "https://www.pinterest.com/"),
        ("link_twitter", "Twitter", "https://twitter.com/wordpress"),
        ("link_yelp", "Yelp", "https://www.yelp.com"),
        (
            "link_youtube",
            "YouTube",
            "https://www.youtube.com/channel/UCdof4Ju7amm1chz1gi1T2ZA",
        ),
    ] {
        menus.insert(
            key(name),
            assoc(vec![("title", text(title)), ("url", text(url))]),
        );
    }
    menus
}

fn core_posts() -> PhpArray {
    let paragraph = |body: &str| {
        text(&format!(
            "<!-- wp:paragraph -->\n<p>{body}</p>\n<!-- /wp:paragraph -->"
        ))
    };
    let page = |title: &str, body: Option<&str>| {
        let mut pairs = vec![("post_type", text("page")), ("post_title", text(title))];
        if let Some(body) = body {
            pairs.push(("post_content", paragraph(body)));
        }
        assoc(pairs)
    };
    let mut posts = PhpArray::new();
    posts.insert(
        key("home"),
        page(
            "Home",
            Some("Welcome to your site! This is your homepage, which is what most visitors will see when they come to your site for the first time."),
        ),
    );
    posts.insert(
        key("about"),
        page(
            "About",
            Some("You might be an artist who would like to introduce yourself and your work here or maybe you are a business with a mission to describe."),
        ),
    );
    posts.insert(
        key("contact"),
        page(
            "Contact",
            Some("This is a page with some basic contact information, such as an address and phone number. You might also try a plugin to add a contact form."),
        ),
    );
    posts.insert(key("blog"), page("Blog", None));
    posts.insert(key("news"), page("News", None));
    posts.insert(
        key("homepage-section"),
        page(
            "A homepage section",
            Some("This is an example of a homepage section. Homepage sections can be any page other than the homepage itself, including the page that shows your latest blog posts."),
        ),
    );
    posts
}

/// get_theme_starter_content()
pub(crate) fn get_theme_starter_content(ctx: &mut Ctx) -> Result<Value> {
    let support = wprs_theme::classic::supports::get_theme_support(ctx, "starter-content", &[]);
    let config = match &support {
        Value::Array(args) => match args.get(&Key::Int(0)) {
            Some(Value::Array(first)) if !first.is_empty() => first.clone(),
            _ => PhpArray::new(),
        },
        _ => PhpArray::new(),
    };
    let home = crate::login::home_url(ctx, "/")?;
    let core_widgets = core_widgets();
    let core_nav_menus = core_nav_menus(home);
    let core_posts = core_posts();

    let mut content = PhpArray::new();
    for (kind, args) in config.iter() {
        let Key::String(kind_name) = kind else {
            continue;
        };
        match kind_name.as_slice() {
            b"options" | b"theme_mods" => {
                content.insert(kind.clone(), args.clone());
            }
            b"widgets" => {
                let Value::Array(sidebars) = args else {
                    continue;
                };
                for (sidebar_id, widgets) in sidebars.iter() {
                    let Value::Array(widgets) = widgets else {
                        continue;
                    };
                    for (id, widget) in widgets.iter() {
                        let section = sub_array_mut(&mut content, kind);
                        match widget {
                            Value::Array(widget_args) => {
                                let mut widget = widget.clone();
                                if let Some(Value::Array(core)) = core_widgets.get(id)
                                    && !core.is_empty()
                                {
                                    let base = as_array(core.get(&Key::Int(1)))
                                        .cloned()
                                        .unwrap_or_default();
                                    widget = list(vec![
                                        core.get(&Key::Int(0)).cloned().unwrap_or(Value::Null),
                                        Value::Array(array_merge(&base, widget_args)),
                                    ]);
                                }
                                append(section, sidebar_id.clone(), widget);
                            }
                            Value::String(name) => {
                                if let Some(core) = core_widgets.get(&Key::String(name.clone()))
                                    && core.to_bool()
                                {
                                    append(section, sidebar_id.clone(), core.clone());
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            b"nav_menus" => {
                let Value::Array(menus) = args else { continue };
                for (location, menu) in menus.iter() {
                    let Value::Array(menu) = menu else { continue };
                    let name = if not_empty(menu, &key("name")) {
                        menu.get(&key("name")).cloned().unwrap_or(Value::Null)
                    } else {
                        match location {
                            Key::Int(n) => Value::String(n.to_string().into_bytes()),
                            Key::String(s) => Value::String(s.clone()),
                        }
                    };
                    let section = sub_array_mut(&mut content, kind);
                    let slot = sub_array_mut(section, location);
                    slot.insert(key("name"), name);
                    let Some(Value::Array(items)) = menu.get(&key("items")) else {
                        continue;
                    };
                    for (id, item) in items.iter() {
                        match item {
                            Value::Array(item_args) => {
                                let mut item = item_args.clone();
                                if let Some(Value::Array(core)) = core_nav_menus.get(id)
                                    && !core.is_empty()
                                {
                                    item = array_merge(core, &item);
                                }
                                append(slot, key("items"), Value::Array(item));
                            }
                            Value::String(name) => {
                                if let Some(core) = core_nav_menus.get(&Key::String(name.clone()))
                                    && core.to_bool()
                                {
                                    append(slot, key("items"), core.clone());
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            b"attachments" => {
                let Value::Array(items) = args else { continue };
                for (id, item) in items.iter() {
                    if let Value::Array(item_array) = item
                        && not_empty(item_array, &key("file"))
                    {
                        sub_array_mut(&mut content, kind).insert(id.clone(), item.clone());
                    }
                }
            }
            b"posts" => {
                let Value::Array(items) = args else { continue };
                for (id, item) in items.iter() {
                    match item {
                        Value::Array(item_args) => {
                            let mut item = item_args.clone();
                            if let Some(Value::Array(core)) = core_posts.get(id)
                                && !core.is_empty()
                            {
                                item = array_merge(core, &item);
                            }
                            // wp_array_slice_assoc(): isset() keys only.
                            let mut slice = PhpArray::new();
                            for name in [
                                "post_type",
                                "post_title",
                                "post_excerpt",
                                "post_name",
                                "post_content",
                                "menu_order",
                                "comment_status",
                                "thumbnail",
                                "template",
                            ] {
                                if let Some(value) = item.get(&key(name))
                                    && *value != Value::Null
                                {
                                    slice.insert(key(name), value.clone());
                                }
                            }
                            sub_array_mut(&mut content, kind)
                                .insert(id.clone(), Value::Array(slice));
                        }
                        Value::String(name) => {
                            if let Some(core) = core_posts.get(&Key::String(name.clone()))
                                && core.to_bool()
                            {
                                sub_array_mut(&mut content, kind)
                                    .insert(Key::String(name.clone()), core.clone());
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    Ok(wprs_hooks::apply_filters(
        ctx,
        "get_theme_starter_content",
        Value::Array(content),
        &[Value::Array(config)],
    ))
}
