//! theme.php's add_theme_support(), get_theme_support() and
//! current_theme_supports() over the request's `$_wp_theme_features`.
use crate::{ThemeContext, ThemeError};
use wprs_hooks::apply_filters;
use wprs_php::{Key, PhpArray, Value};

fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn list(values: Vec<Value>) -> PhpArray {
    let mut array = PhpArray::new();
    for (index, value) in values.into_iter().enumerate() {
        array.insert(Key::Int(index as i64), value);
    }
    array
}

/// array_merge() of two arrays: integer keys renumbered, string keys
/// overwritten in place.
fn array_merge(left: &PhpArray, right: &PhpArray) -> PhpArray {
    let mut out = PhpArray::new();
    let mut next = 0;
    for array in [left, right] {
        for (k, value) in array.iter() {
            match k {
                Key::Int(_) => {
                    out.insert(Key::Int(next), value.clone());
                    next += 1;
                }
                k => out.insert(k.clone(), value.clone()),
            }
        }
    }
    out
}

/// array_unique(): the first occurrence of each (string-compared) value.
fn array_unique(array: &PhpArray) -> PhpArray {
    let mut out = PhpArray::new();
    let mut seen: Vec<Value> = Vec::new();
    for (k, value) in array.iter() {
        if seen.iter().any(|known| loose_string_eq(known, value)) {
            continue;
        }
        seen.push(value.clone());
        out.insert(k.clone(), value.clone());
    }
    out
}

fn loose_string_eq(left: &Value, right: &Value) -> bool {
    fn text(value: &Value) -> Option<Vec<u8>> {
        match value {
            Value::String(s) => Some(s.clone()),
            Value::Int(n) => Some(n.to_string().into_bytes()),
            Value::Bool(true) => Some(b"1".to_vec()),
            Value::Bool(false) | Value::Null => Some(Vec::new()),
            _ => None,
        }
    }
    match (text(left), text(right)) {
        (Some(a), Some(b)) => a == b,
        _ => left == right,
    }
}

fn feature(ctx: &mut impl ThemeContext, name: &str) -> Option<Value> {
    ctx.theme_state()
        .classic
        .supports
        .iter()
        .find(|(known, _)| known == name)
        .map(|(_, value)| value.clone())
}

fn set_feature(ctx: &mut impl ThemeContext, name: &str, value: Value) {
    let supports = &mut ctx.theme_state().classic.supports;
    match supports.iter_mut().find(|(known, _)| known == name) {
        Some(entry) => entry.1 = value,
        None => supports.push((name.to_string(), value)),
    }
}

/// define()/defined() for the theme-support constants.
fn constant(ctx: &mut impl ThemeContext, name: &str) -> Option<Value> {
    ctx.theme_state()
        .classic
        .constants
        .iter()
        .find(|(known, _)| known == name)
        .map(|(_, value)| value.clone())
}

fn define(ctx: &mut impl ThemeContext, name: &str, value: Value) {
    if constant(ctx, name).is_none() {
        ctx.theme_state()
            .classic
            .constants
            .push((name.to_string(), value));
    }
}

/// get_post_format_slugs() without `standard`.
const POST_FORMATS: &[&str] = &[
    "aside", "chat", "gallery", "link", "image", "quote", "status", "video", "audio",
];

/// wp_parse_args( $args, $defaults ) for arrays: array_merge( $defaults, $args ).
fn parse_args(args: &PhpArray, defaults: &PhpArray) -> PhpArray {
    array_merge(defaults, args)
}

fn first_array(args: &[Value]) -> Option<PhpArray> {
    match args.first() {
        Some(Value::Array(array)) => Some(array.clone()),
        _ => None,
    }
}

/// add_theme_support( $feature, ...$args ). Returns `false` where PHP does.
pub fn add_theme_support<C: ThemeContext>(
    ctx: &mut C,
    name: &str,
    args: Vec<Value>,
) -> Result<bool, ThemeError> {
    // `true` when no arguments were passed.
    let mut stored: Option<Vec<Value>> = (!args.is_empty()).then_some(args);
    match name {
        "post-thumbnails" => {
            if feature(ctx, name) == Some(Value::Bool(true)) {
                return Ok(true);
            }
            if let Some(args) = &mut stored
                && let Some(Value::Array(types)) = args.first().cloned()
                && let Some(Value::Array(previous)) = feature(ctx, name)
            {
                let previous = match previous.get(&Key::Int(0)) {
                    Some(Value::Array(previous)) => previous.clone(),
                    _ => return unsupported("non-array post-thumbnails support"),
                };
                args[0] = Value::Array(array_unique(&array_merge(&previous, &types)));
            }
        }
        "post-formats" => {
            let Some(args) = &mut stored else {
                return Ok(false);
            };
            let Some(formats) = first_array(args) else {
                return Ok(false);
            };
            // array_intersect( $args[0], array_keys( $post_formats ) ).
            let mut kept = PhpArray::new();
            for (k, value) in formats.iter() {
                let known = POST_FORMATS.iter().any(|format| {
                    loose_string_eq(&Value::String(format.as_bytes().to_vec()), value)
                });
                if known {
                    kept.insert(k.clone(), value.clone());
                }
            }
            args[0] = Value::Array(kept);
        }
        "html5" => {
            let types = stored.as_ref().and_then(|args| first_array(args));
            let mut args = match types {
                Some(types) if !types.is_empty() => stored.take().expect("html5 args"),
                _ => {
                    // _doing_it_wrong(): a non-empty scalar refuses; otherwise
                    // the back-compat type list is used.
                    if stored
                        .as_ref()
                        .and_then(|args| args.first())
                        .is_some_and(Value::to_bool)
                    {
                        return Ok(false);
                    }
                    vec![Value::Array(list(
                        ["comment-list", "comment-form", "search-form"]
                            .iter()
                            .map(|t| Value::String(t.as_bytes().to_vec()))
                            .collect(),
                    ))]
                }
            };
            if let Some(previous) = feature(ctx, name) {
                let previous = match previous {
                    Value::Array(previous) => match previous.get(&Key::Int(0)) {
                        Some(Value::Array(types)) => types.clone(),
                        _ => return unsupported("non-array html5 support"),
                    },
                    _ => return unsupported("non-array html5 support"),
                };
                let Value::Array(types) = &args[0] else {
                    return unsupported("non-array html5 types");
                };
                args[0] = Value::Array(array_merge(&previous, types));
            }
            stored = Some(args);
        }
        "custom-logo" => {
            let given = match &stored {
                None => PhpArray::new(),
                Some(args) => match first_array(args) {
                    Some(given) => given,
                    None => return unsupported("non-array custom-logo arguments"),
                },
            };
            let mut defaults = PhpArray::new();
            for (k, v) in [
                ("width", Value::Null),
                ("height", Value::Null),
                ("flex-width", Value::Bool(false)),
                ("flex-height", Value::Bool(false)),
                ("header-text", Value::String(Vec::new())),
                ("unlink-homepage-logo", Value::Bool(false)),
            ] {
                defaults.insert(key(k), v);
            }
            let mut intersect = PhpArray::new();
            for (k, v) in given.iter() {
                if defaults.get(k).is_some() {
                    intersect.insert(k.clone(), v.clone());
                }
            }
            let mut logo = parse_args(&intersect, &defaults);
            if logo.get(&key("width")) == Some(&Value::Null)
                && logo.get(&key("height")) == Some(&Value::Null)
            {
                logo.insert(key("flex-width"), Value::Bool(true));
                logo.insert(key("flex-height"), Value::Bool(true));
            }
            let mut args = stored.unwrap_or_default();
            if args.is_empty() {
                args.push(Value::Null);
            }
            args[0] = Value::Array(logo);
            stored = Some(args);
        }
        "custom-header-uploads" => {
            let mut uploads = PhpArray::new();
            uploads.insert(key("uploads"), Value::Bool(true));
            return add_theme_support(ctx, "custom-header", vec![Value::Array(uploads)]);
        }
        "custom-header" => {
            let mut header = match &stored {
                None => PhpArray::new(),
                Some(args) => match first_array(args) {
                    Some(given) => given,
                    None => return unsupported("non-array custom-header arguments"),
                },
            };
            let jit = header.get(&key("__jit")).is_some_and(|v| *v != Value::Null);
            header.remove(&key("__jit"));
            // The first value registered wins.
            if let Some(Value::Array(previous)) = feature(ctx, name) {
                let Some(Value::Array(previous)) = previous.get(&Key::Int(0)).cloned() else {
                    return unsupported("non-array custom-header support");
                };
                header = parse_args(&previous, &header);
            }
            if jit {
                let mut defaults = PhpArray::new();
                for (setting, value) in [
                    ("default-image", Value::String(Vec::new())),
                    ("random-default", Value::Bool(false)),
                    ("width", Value::Int(0)),
                    ("height", Value::Int(0)),
                    ("flex-height", Value::Bool(false)),
                    ("flex-width", Value::Bool(false)),
                    ("default-text-color", Value::String(Vec::new())),
                    ("header-text", Value::Bool(true)),
                    ("uploads", Value::Bool(true)),
                    ("wp-head-callback", Value::String(Vec::new())),
                    ("admin-head-callback", Value::String(Vec::new())),
                    ("admin-preview-callback", Value::String(Vec::new())),
                    ("video", Value::Bool(false)),
                    (
                        "video-active-callback",
                        Value::String(b"is_front_page".to_vec()),
                    ),
                ] {
                    defaults.insert(key(setting), value);
                }
                header = parse_args(&header, &defaults);
            }
            // A constant wins; otherwise define it (isset() is false for null).
            if let Some(value) = constant(ctx, "NO_HEADER_TEXT") {
                header.insert(key("header-text"), Value::Bool(!value.to_bool()));
            } else if let Some(value) = header.get(&key("header-text")).cloned()
                && value != Value::Null
            {
                define(ctx, "NO_HEADER_TEXT", Value::Bool(!value.to_bool()));
            }
            for (setting, name) in [
                ("width", "HEADER_IMAGE_WIDTH"),
                ("height", "HEADER_IMAGE_HEIGHT"),
            ] {
                if let Some(value) = constant(ctx, name) {
                    header.insert(key(setting), Value::Int(value.to_int()));
                } else if let Some(value) = header.get(&key(setting)).cloned()
                    && value != Value::Null
                {
                    define(ctx, name, Value::Int(value.to_int()));
                }
            }
            for (setting, name) in [
                ("default-text-color", "HEADER_TEXTCOLOR"),
                ("default-image", "HEADER_IMAGE"),
            ] {
                if let Some(value) = constant(ctx, name) {
                    header.insert(key(setting), value);
                } else if let Some(value) = header.get(&key(setting)).cloned()
                    && value != Value::Null
                {
                    define(ctx, name, value);
                }
            }
            if jit
                && header
                    .get(&key("default-image"))
                    .is_some_and(|v| v.to_bool())
            {
                header.insert(key("random-default"), Value::Bool(false));
            }
            // Implicit flex sizes when no fixed size is given.
            if jit {
                let empty = |header: &PhpArray, setting: &str| {
                    !header.get(&key(setting)).is_some_and(|v| v.to_bool())
                };
                if empty(&header, "width") && empty(&header, "flex-width") {
                    header.insert(key("flex-width"), Value::Bool(true));
                }
                if empty(&header, "height") && empty(&header, "flex-height") {
                    header.insert(key("flex-height"), Value::Bool(true));
                }
            }
            let mut args = stored.unwrap_or_default();
            if args.is_empty() {
                args.push(Value::Null);
            }
            args[0] = Value::Array(header);
            stored = Some(args);
        }
        "custom-background" => {
            let mut background = match &stored {
                None => PhpArray::new(),
                Some(args) => match first_array(args) {
                    Some(given) => given,
                    None => return unsupported("non-array custom-background arguments"),
                },
            };
            let jit = background.remove(&key("__jit")).is_some();
            if let Some(Value::Array(previous)) = feature(ctx, name) {
                let Some(Value::Array(previous)) = previous.get(&Key::Int(0)).cloned() else {
                    return unsupported("non-array custom-background support");
                };
                background = parse_args(&previous, &background);
            }
            if jit {
                let mut defaults = PhpArray::new();
                for (setting, value) in [
                    ("default-image", ""),
                    ("default-preset", "default"),
                    ("default-position-x", "left"),
                    ("default-position-y", "top"),
                    ("default-size", "auto"),
                    ("default-repeat", "repeat"),
                    ("default-attachment", "scroll"),
                    ("default-color", ""),
                    ("wp-head-callback", "_custom_background_cb"),
                    ("admin-head-callback", ""),
                    ("admin-preview-callback", ""),
                ] {
                    defaults.insert(key(setting), Value::String(value.as_bytes().to_vec()));
                }
                background = parse_args(&background, &defaults);
            }
            for (setting, name) in [
                ("default-color", "BACKGROUND_COLOR"),
                ("default-image", "BACKGROUND_IMAGE"),
            ] {
                if let Some(value) = constant(ctx, name) {
                    background.insert(key(setting), value);
                } else if let Some(value) = background.get(&key(setting))
                    && (*value != Value::Null || jit)
                {
                    let value = value.clone();
                    define(ctx, name, value);
                }
            }
            let mut args = stored.unwrap_or_default();
            if args.is_empty() {
                args.push(Value::Null);
            }
            args[0] = Value::Array(background);
            stored = Some(args);
        }
        // Must be registered before wp_loaded.
        "title-tag" if ctx.hooks().did_action("wp_loaded") > 0 => return Ok(false),
        _ => {}
    }
    let value = match stored {
        Some(args) => Value::Array(list(args)),
        None => Value::Bool(true),
    };
    set_feature(ctx, name, value);
    Ok(true)
}

/// remove_theme_support( $feature ) for features without special removal
/// handling.
pub fn remove_theme_support<C: ThemeContext>(ctx: &mut C, name: &str) -> Result<bool, ThemeError> {
    // remove_theme_support() refuses these without touching the features.
    if matches!(name, "editor-style" | "widgets" | "menus") {
        return Ok(false);
    }
    // _remove_theme_support()
    if name == "custom-header-uploads" {
        if feature(ctx, "custom-header").is_none() {
            return Ok(false);
        }
        let mut uploads = PhpArray::new();
        uploads.insert(Key::from_bytes(b"uploads".to_vec()), Value::Bool(false));
        add_theme_support(ctx, "custom-header", vec![Value::Array(uploads)])?;
        return Ok(true);
    }
    if feature(ctx, name).is_none() {
        return Ok(false);
    }
    if matches!(name, "custom-header" | "custom-background") {
        return unsupported(format!(
            "remove_theme_support( {name} ) of a registered feature"
        ));
    }
    let supports = &mut ctx.theme_state().classic.supports;
    supports.retain(|(known, _)| known != name);
    Ok(true)
}

/// get_theme_support( $feature, ...$args ): `false` when unsupported.
pub fn get_theme_support<C: ThemeContext>(ctx: &mut C, name: &str, args: &[Value]) -> Value {
    let Some(value) = feature(ctx, name) else {
        return Value::Bool(false);
    };
    match (args.first(), name) {
        (Some(arg), "custom-logo" | "custom-header" | "custom-background") => {
            // `?? false`: a null setting reads as unset.
            sub_setting(&value, arg)
                .filter(|v| *v != Value::Null)
                .unwrap_or(Value::Bool(false))
        }
        _ => value,
    }
}

fn sub_setting(value: &Value, arg: &Value) -> Option<Value> {
    let Value::Array(args) = value else {
        return None;
    };
    let Some(Value::Array(settings)) = args.get(&Key::Int(0)) else {
        return None;
    };
    let k = match arg {
        Value::String(s) => Key::from_bytes(s.clone()),
        Value::Int(n) => Key::Int(*n),
        _ => return None,
    };
    settings.get(&k).cloned()
}

fn in_array_strict(value: &Value, arg: &Value) -> bool {
    let Value::Array(args) = value else {
        return false;
    };
    let Some(Value::Array(list)) = args.get(&Key::Int(0)) else {
        return false;
    };
    list.iter().any(|(_, item)| item == arg)
}

/// current_theme_supports( $feature, ...$args ).
pub fn current_theme_supports<C: ThemeContext>(
    ctx: &mut C,
    name: &str,
    args: &[Value],
) -> Result<bool, ThemeError> {
    if name == "custom-header-uploads" {
        return current_theme_supports(ctx, "custom-header", &[Value::String(b"uploads".to_vec())]);
    }
    let Some(value) = feature(ctx, name) else {
        return Ok(false);
    };
    if let Some(arg) = args.first() {
        match name {
            "post-thumbnails" => {
                return Ok(value == Value::Bool(true) || in_array_strict(&value, arg));
            }
            "html5" | "post-formats" => return Ok(in_array_strict(&value, arg)),
            "custom-logo" | "custom-header" | "custom-background" => {
                return Ok(sub_setting(&value, arg).is_some_and(|v| v.to_bool()));
            }
            _ => {}
        }
    }
    let filtered = apply_filters(
        ctx,
        &format!("current_theme_supports-{name}"),
        Value::Bool(true),
        &[Value::Array(list(args.to_vec())), value],
    );
    super::take_hook_error(ctx)?;
    Ok(filtered.to_bool())
}

/// A PHP value as json_encode() shapes it: arrays with the keys 0..n in
/// order are lists, every other array is an object.
pub(crate) fn to_json(value: &Value) -> Result<serde_json::Value, ThemeError> {
    use serde_json::Value as Json;
    Ok(match value {
        Value::Null => Json::Null,
        Value::Bool(b) => Json::Bool(*b),
        Value::Int(n) => Json::from(*n),
        Value::Float(f) => serde_json::Number::from_f64(*f)
            .map(Json::Number)
            .ok_or_else(|| ThemeError::Unsupported("non-finite theme support numbers".into()))?,
        Value::String(s) => Json::String(
            String::from_utf8(s.clone())
                .map_err(|_| ThemeError::Unsupported("non-UTF-8 theme support data".into()))?,
        ),
        Value::Array(array) => {
            let is_list = array
                .iter()
                .enumerate()
                .all(|(i, (k, _))| *k == Key::Int(i as i64));
            if is_list {
                Json::Array(
                    array
                        .iter()
                        .map(|(_, v)| to_json(v))
                        .collect::<Result<_, _>>()?,
                )
            } else {
                let mut map = serde_json::Map::new();
                for (k, v) in array.iter() {
                    let k = match k {
                        Key::Int(n) => n.to_string(),
                        Key::String(s) => String::from_utf8(s.clone()).map_err(|_| {
                            ThemeError::Unsupported("non-UTF-8 theme support keys".into())
                        })?,
                    };
                    map.insert(k, to_json(v)?);
                }
                Json::Object(map)
            }
        }
        _ => return unsupported("objects in theme support data"),
    })
}

/// is_numeric() for a JSON scalar.
fn is_numeric(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Number(_) => true,
        serde_json::Value::String(s) => {
            let t = s.trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
            let t = t.trim_end_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
            !t.is_empty()
                && t.parse::<f64>().is_ok_and(f64::is_finite)
                && !t.contains(['x', 'X', '_'])
        }
        _ => false,
    }
}

/// `current( (array) get_theme_support( $feature ) )`: the first registered
/// argument, or None for `false`.
fn first_argument<C: ThemeContext>(ctx: &mut C, name: &str) -> Option<Value> {
    match get_theme_support(ctx, name, &[]) {
        Value::Bool(false) => None,
        Value::Array(args) => args.iter().next().map(|(_, v)| v.clone()),
        other => Some(other),
    }
}

/// The theme origin data WP_Theme_JSON_Resolver::get_theme_data() builds from
/// theme supports for a classic theme without theme.json:
/// WP_Theme_JSON::get_from_editor_settings(
/// get_classic_theme_supports_block_editor_settings() ) with the classic
/// default-preset, link-color, border and appearance-tools adjustments.
pub fn theme_json_data<C: ThemeContext>(ctx: &mut C) -> Result<serde_json::Value, ThemeError> {
    use serde_json::{Value as Json, json};
    let mut settings = serde_json::Map::new();
    let support = |ctx: &mut C, name: &str| -> Result<Json, ThemeError> {
        to_json(&get_theme_support(ctx, name, &[]))
    };
    let mut color = serde_json::Map::new();
    let mut typography = serde_json::Map::new();
    let mut spacing = serde_json::Map::new();
    // isset() is true for every get_theme_support() result but null.
    let not = |ctx: &mut C, name: &str| Json::Bool(!get_theme_support(ctx, name, &[]).to_bool());
    color.insert("custom".into(), not(ctx, "disable-custom-colors"));
    color.insert(
        "customGradient".into(),
        not(ctx, "disable-custom-gradients"),
    );
    typography.insert(
        "customFontSize".into(),
        not(ctx, "disable-custom-font-sizes"),
    );
    typography.insert("lineHeight".into(), support(ctx, "custom-line-height")?);
    let units = support(ctx, "custom-units")?;
    spacing.insert(
        "units".into(),
        if units == Json::Bool(true) {
            json!(["px", "em", "rem", "vh", "vw", "%"])
        } else {
            units
        },
    );
    if let Some(palette) = first_argument(ctx, "editor-color-palette") {
        color.insert("palette".into(), to_json(&palette)?);
    }
    if let Some(gradients) = first_argument(ctx, "editor-gradient-presets") {
        color.insert("gradients".into(), to_json(&gradients)?);
    }
    if let Some(font_sizes) = first_argument(ctx, "editor-font-sizes") {
        let mut font_sizes = to_json(&font_sizes)?;
        let entries: Vec<&mut Json> = match &mut font_sizes {
            Json::Array(list) => list.iter_mut().collect(),
            Json::Object(map) => map.values_mut().collect(),
            _ => return unsupported("scalar editor-font-sizes"),
        };
        for entry in entries {
            let size = entry.get("size").cloned().unwrap_or(Json::Null);
            if is_numeric(&size) {
                let text = match &size {
                    Json::String(s) => s.clone(),
                    other => other.to_string(),
                };
                entry["size"] = Json::String(format!("{text}px"));
            }
        }
        typography.insert("fontSizes".into(), font_sizes);
    }
    spacing.insert("padding".into(), support(ctx, "custom-spacing")?);
    if let Some(sizes) = first_argument(ctx, "editor-spacing-sizes") {
        spacing.insert("spacingSizes".into(), to_json(&sizes)?);
    }
    if support(ctx, "disable-layout-styles")? != Json::Bool(false) {
        return unsupported("disable-layout-styles theme support");
    }
    // Classic themes without theme.json disable default presets once custom
    // presets are registered, unless the default-* support restores them.
    let palette = color.contains_key("palette");
    let gradients = color.contains_key("gradients");
    let font_sizes = typography.contains_key("fontSizes");
    let spacing_sizes = spacing.contains_key("spacingSizes");
    color.insert(
        "defaultPalette".into(),
        Json::Bool(!palette || current_theme_supports(ctx, "default-color-palette", &[])?),
    );
    color.insert(
        "defaultGradients".into(),
        Json::Bool(!gradients || current_theme_supports(ctx, "default-gradient-presets", &[])?),
    );
    typography.insert(
        "defaultFontSizes".into(),
        Json::Bool(!font_sizes || current_theme_supports(ctx, "default-font-sizes", &[])?),
    );
    spacing.insert(
        "defaultSpacingSizes".into(),
        Json::Bool(!spacing_sizes || current_theme_supports(ctx, "default-spacing-sizes", &[])?),
    );
    if current_theme_supports(ctx, "link-color", &[])? {
        color.insert("link".into(), Json::Bool(true));
    }
    let mut border = serde_json::Map::new();
    if current_theme_supports(ctx, "border", &[])? {
        for key in ["color", "radius", "style", "width"] {
            border.insert(key.into(), Json::Bool(true));
        }
    }
    settings.insert("color".into(), Json::Object(color));
    settings.insert("typography".into(), Json::Object(typography));
    settings.insert("spacing".into(), Json::Object(spacing));
    settings.insert("shadow".into(), json!({"defaultPresets": false}));
    if !border.is_empty() {
        settings.insert("border".into(), Json::Object(border));
    }
    if current_theme_supports(ctx, "appearance-tools", &[])? {
        settings.insert("appearanceTools".into(), Json::Bool(true));
    }
    Ok(json!({"version": 3, "settings": Json::Object(settings)}))
}
