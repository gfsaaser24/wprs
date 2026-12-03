//! WP_Widget::update() of the core widget classes with plain fields:
//! search, meta, calendar, archives, categories, recent-posts,
//! recent-comments, pages, custom_html, tag_cloud, nav_menu and text. Other classes refuse.
use crate::{RestContext, RestError};
use wprs_php::{Key, PhpArray, Value};

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

/// Whether `update()` is ported for this id_base.
pub(crate) fn ported(id_base: &[u8]) -> bool {
    matches!(
        id_base,
        b"block"
            | b"search"
            | b"meta"
            | b"calendar"
            | b"archives"
            | b"categories"
            | b"recent-posts"
            | b"recent-comments"
            | b"pages"
            | b"custom_html"
            | b"tag_cloud"
            | b"nav_menu"
            | b"text"
            | b"media_audio"
            | b"media_image"
            | b"media_video"
            | b"media_gallery"
    )
}

/// `$new_instance[ $name ]`, null for an unset key.
fn field<'a>(new_instance: &'a PhpArray, name: &str) -> &'a Value {
    new_instance.get(&key(name)).unwrap_or(&Value::Null)
}

/// `sanitize_text_field( $new_instance[ $name ] )`.
fn text_field<C: RestContext>(
    ctx: &mut C,
    new_instance: &PhpArray,
    name: &str,
) -> Result<Value, RestError> {
    match wprs_formatting::text::sanitize_text_field(ctx, field(new_instance, name).clone()) {
        Ok(value @ Value::String(_)) => Ok(value),
        Ok(_) => Err(RestError::Unsupported(
            "a non-string sanitize_text_field result".into(),
        )),
        Err(e) => Err(RestError::Unsupported(format!(
            "widget {name} sanitization: {e:?}"
        ))),
    }
}

fn flag(value: &Value) -> Value {
    Value::Int(i64::from(value.to_bool()))
}

/// `$this->update( $new_instance, $old_instance )`.
pub(crate) fn update<C: RestContext>(
    ctx: &mut C,
    id_base: &[u8],
    new_instance: &PhpArray,
    old_instance: PhpArray,
) -> Result<PhpArray, RestError> {
    if id_base == b"block" {
        return block(ctx, new_instance, old_instance);
    }
    if id_base == b"custom_html" {
        return custom_html(ctx, new_instance, old_instance);
    }
    if id_base == b"tag_cloud" {
        return tag_cloud(ctx, new_instance);
    }
    if id_base == b"nav_menu" {
        return nav_menu(ctx, new_instance);
    }
    if id_base == b"text" {
        return text(ctx, new_instance, old_instance);
    }
    if let Ok(base) = std::str::from_utf8(id_base)
        && wprs_theme::classic::media_widgets::is_media(base)
    {
        return crate::widget_media::update(ctx, base, new_instance, old_instance);
    }
    for (_, value) in new_instance.iter() {
        if matches!(
            value,
            Value::Array(_) | Value::Object { .. } | Value::Float(_)
        ) {
            return Err(RestError::Unsupported(
                "a non-scalar core widget instance value".into(),
            ));
        }
    }
    let mut instance = old_instance;
    let title = text_field(ctx, new_instance, "title")?;
    match id_base {
        b"search" | b"meta" | b"calendar" => {
            instance.insert(key("title"), title);
        }
        b"archives" => {
            instance.insert(key("title"), title);
            instance.insert(key("count"), flag(field(new_instance, "count")));
            instance.insert(key("dropdown"), flag(field(new_instance, "dropdown")));
        }
        b"categories" => {
            instance.insert(key("title"), title);
            for name in ["count", "hierarchical", "dropdown"] {
                instance.insert(key(name), flag(field(new_instance, name)));
            }
        }
        b"recent-posts" => {
            instance.insert(key("title"), title);
            instance.insert(
                key("number"),
                Value::Int(field(new_instance, "number").to_int()),
            );
            let show_date = match new_instance.get(&key("show_date")) {
                None | Some(Value::Null) => false,
                Some(value) => value.to_bool(),
            };
            instance.insert(key("show_date"), Value::Bool(show_date));
        }
        b"recent-comments" => {
            instance.insert(key("title"), title);
            instance.insert(
                key("number"),
                wprs_php::functions::absint(field(new_instance, "number")),
            );
        }
        b"pages" => {
            instance.insert(key("title"), title);
            let sortby = match field(new_instance, "sortby") {
                Value::String(s)
                    if matches!(s.as_slice(), b"post_title" | b"menu_order" | b"ID") =>
                {
                    Value::String(s.clone())
                }
                _ => Value::String(b"menu_order".to_vec()),
            };
            instance.insert(key("sortby"), sortby);
            let exclude = text_field(ctx, new_instance, "exclude")?;
            instance.insert(key("exclude"), exclude);
        }
        _ => {
            return Err(RestError::Unsupported(format!(
                "updating the {} widget",
                String::from_utf8_lossy(id_base)
            )));
        }
    }
    Ok(instance)
}

/// WP_Widget_Block::update().
fn block<C: RestContext>(
    ctx: &mut C,
    new_instance: &PhpArray,
    old_instance: PhpArray,
) -> Result<PhpArray, RestError> {
    let unsupported = |part: &str| Err(RestError::Unsupported(part.into()));
    let Some(Value::String(content)) = new_instance.get(&key("content")) else {
        return unsupported("a block widget instance without a string content");
    };
    let content = if crate::can(ctx, b"unfiltered_html", &[])? {
        content.clone()
    } else {
        kses_post(ctx, content)?
    };
    let mut instance = PhpArray::new();
    instance.insert(key("content"), Value::String(Vec::new()));
    for (name, value) in old_instance.iter() {
        if matches!(name, Key::Int(_)) {
            return unsupported("integer keys in a block widget instance");
        }
        instance.insert(name.clone(), value.clone());
    }
    instance.insert(key("content"), Value::String(content));
    Ok(instance)
}

/// WP_Widget_Custom_HTML::update().
fn custom_html<C: RestContext>(
    ctx: &mut C,
    new_instance: &PhpArray,
    old_instance: PhpArray,
) -> Result<PhpArray, RestError> {
    for name in ["title", "content"] {
        if !matches!(new_instance.get(&key(name)), Some(Value::String(_))) {
            return Err(RestError::Unsupported(
                "a custom HTML widget instance without scalar title and content".into(),
            ));
        }
    }
    // array_merge( $this->default_instance, $old_instance ).
    let mut instance = PhpArray::new();
    instance.insert(key("title"), Value::String(Vec::new()));
    instance.insert(key("content"), Value::String(Vec::new()));
    for (name, value) in old_instance.iter() {
        if matches!(name, Key::Int(_)) {
            return Err(RestError::Unsupported(
                "integer keys in a custom HTML widget instance".into(),
            ));
        }
        instance.insert(name.clone(), value.clone());
    }
    let title = text_field(ctx, new_instance, "title")?;
    instance.insert(key("title"), title);
    let content = field(new_instance, "content").clone();
    let content = if crate::can(ctx, b"unfiltered_html", &[])? {
        content
    } else {
        Value::String(kses_post(ctx, &content.to_string_bytes())?)
    };
    instance.insert(key("content"), content);
    Ok(instance)
}

/// `! empty( $new_instance[ $name ] )` for a scalar value.
fn not_empty(new_instance: &PhpArray, name: &str) -> Result<bool, RestError> {
    match new_instance.get(&key(name)) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Array(_) | Value::Object { .. } | Value::Float(_)) => Err(
            RestError::Unsupported("a non-scalar core widget instance value".into()),
        ),
        Some(value) => Ok(value.to_bool()),
    }
}

/// WP_Widget_Tag_Cloud::update().
fn tag_cloud<C: RestContext>(ctx: &mut C, new_instance: &PhpArray) -> Result<PhpArray, RestError> {
    let mut instance = PhpArray::new();
    let title = text_field(ctx, new_instance, "title")?;
    instance.insert(key("title"), title);
    instance.insert(
        key("count"),
        Value::Int(i64::from(not_empty(new_instance, "count")?)),
    );
    // stripslashes( $new_instance['taxonomy'] ): null becomes ''.
    let taxonomy = match field(new_instance, "taxonomy") {
        Value::Null => Vec::new(),
        Value::String(s) => wprs_formatting::comment::stripslashes(s),
        Value::Int(n) => n.to_string().into_bytes(),
        Value::Bool(b) => {
            if *b {
                b"1".to_vec()
            } else {
                Vec::new()
            }
        }
        _ => {
            return Err(RestError::Unsupported(
                "a non-scalar core widget instance value".into(),
            ));
        }
    };
    instance.insert(key("taxonomy"), Value::String(taxonomy));
    Ok(instance)
}

/// WP_Nav_Menu_Widget::update().
fn nav_menu<C: RestContext>(ctx: &mut C, new_instance: &PhpArray) -> Result<PhpArray, RestError> {
    let mut instance = PhpArray::new();
    if not_empty(new_instance, "title")? {
        let title = text_field(ctx, new_instance, "title")?;
        instance.insert(key("title"), title);
    }
    if not_empty(new_instance, "nav_menu")? {
        instance.insert(
            key("nav_menu"),
            Value::Int(field(new_instance, "nav_menu").to_int()),
        );
    }
    Ok(instance)
}

/// WP_Widget_Text::update().
fn text<C: RestContext>(
    ctx: &mut C,
    new_instance: &PhpArray,
    old_instance: PhpArray,
) -> Result<PhpArray, RestError> {
    for name in ["title", "text", "filter", "visual"] {
        match new_instance.get(&key(name)) {
            None | Some(Value::Null | Value::Bool(_) | Value::Int(_) | Value::String(_)) => {}
            Some(_) => {
                return Err(RestError::Unsupported(
                    "a non-scalar text widget instance value".into(),
                ));
            }
        }
    }
    // wp_parse_args() only fills missing keys; a null stays null.
    let present = |name: &str| new_instance.get(&key(name)).is_some();
    let new_text = if present("text") {
        field(new_instance, "text").clone()
    } else {
        Value::String(Vec::new())
    };
    let mut instance = old_instance.clone();
    let title = if present("title") {
        text_field(ctx, new_instance, "title")?
    } else {
        Value::String(Vec::new())
    };
    instance.insert(key("title"), title);
    if crate::can(ctx, b"unfiltered_html", &[])? {
        instance.insert(key("text"), new_text);
    } else {
        let text = match &new_text {
            Value::Null => Vec::new(),
            other => other.to_string_bytes(),
        };
        instance.insert(key("text"), Value::String(kses_post(ctx, &text)?));
    }
    let new_filter = if present("filter") {
        field(new_instance, "filter").clone()
    } else {
        Value::Bool(false)
    };
    instance.insert(key("filter"), Value::Bool(new_filter.to_bool()));
    let content = |v: &Value| matches!(v, Value::String(s) if s == b"content");
    if matches!(old_instance.get(&key("filter")), Some(f) if content(f)) {
        instance.insert(key("visual"), Value::Bool(true));
    }
    if content(&new_filter) {
        instance.insert(key("visual"), Value::Bool(true));
    }
    if let Some(visual) = new_instance
        .get(&key("visual"))
        .filter(|v| !matches!(v, Value::Null))
    {
        instance.insert(key("visual"), Value::Bool(visual.to_bool()));
    }
    if instance.get(&key("visual")).is_some_and(Value::to_bool) {
        instance.insert(key("filter"), Value::Bool(true));
    }
    Ok(instance)
}

/// `$widget->update( $new_instance, $old_instance )` for the
/// $wp_widget_factory widget whose id_base is given, for callers outside
/// the REST API (`wp widget add` and `wp widget update`). None: no
/// registered widget class has this id_base.
pub fn factory_update<C: RestContext>(
    ctx: &mut C,
    id_base: &[u8],
    new_instance: &PhpArray,
    old_instance: PhpArray,
) -> Result<Option<PhpArray>, RestError> {
    if !factory_has(id_base) {
        return Ok(None);
    }
    if !ported(id_base) {
        return Err(RestError::Unsupported(format!(
            "updating the {} widget",
            String::from_utf8_lossy(id_base)
        )));
    }
    update(ctx, id_base, new_instance, old_instance).map(Some)
}

/// Whether $wp_widget_factory holds a widget class with this id_base.
pub fn factory_has(id_base: &[u8]) -> bool {
    crate::sidebars::CORE_WIDGETS
        .iter()
        .any(|(base, _, _)| base.as_bytes() == id_base)
}

/// wp_kses_post( $data ) for a string.
fn kses_post<C: RestContext>(ctx: &mut C, data: &[u8]) -> Result<Vec<u8>, RestError> {
    wprs_formatting::kses::kses_post(ctx, data)
        .map_err(|error| RestError::Unsupported(format!("wp_kses_post: {error:?}")))
}
