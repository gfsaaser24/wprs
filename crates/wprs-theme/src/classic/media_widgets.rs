//! WP_Widget_Media_{Audio,Image,Video,Gallery}: the instance schemas and
//! WP_Widget_Media::form() (hidden inputs the JS control reads).
use crate::{ThemeContext, ThemeError};
use wprs_php::{Key, PhpArray, Value};

/// The type (and constraints) of one `get_instance_schema()` property.
#[derive(Clone, Debug)]
pub enum Kind {
    Str,
    /// `format => uri`: sanitized with sanitize_url().
    Uri,
    Enum(Vec<String>),
    Int {
        min: Option<i64>,
        max: Option<i64>,
    },
    Bool,
    /// An array of integers, `wp_parse_id_list` as the sanitize_callback.
    IdList,
}

/// A `sanitize_callback` of a property.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sanitize {
    None,
    TextField,
    KsesPost,
    TokenList,
}

/// One property of the schema, with its default.
#[derive(Clone, Debug)]
pub struct Field {
    pub name: String,
    pub kind: Kind,
    pub default: Value,
    pub sanitize: Sanitize,
}

fn field(name: &str, kind: Kind, default: Value, sanitize: Sanitize) -> Field {
    Field {
        name: name.to_string(),
        kind,
        default,
        sanitize,
    }
}

fn string(name: &str, sanitize: Sanitize) -> Field {
    field(name, Kind::Str, Value::String(Vec::new()), sanitize)
}

fn uri(name: &str) -> Field {
    field(name, Kind::Uri, Value::String(Vec::new()), Sanitize::None)
}

fn boolean(name: &str) -> Field {
    field(name, Kind::Bool, Value::Bool(false), Sanitize::None)
}

fn choice(name: &str, values: &[&str], default: &str) -> Field {
    field(
        name,
        Kind::Enum(values.iter().map(|v| (*v).to_string()).collect()),
        Value::String(default.as_bytes().to_vec()),
        Sanitize::None,
    )
}

/// `array_merge( get_intermediate_image_sizes(), array( 'full', 'custom' ) )`.
fn image_sizes<C: ThemeContext>(ctx: &mut C) -> Result<Vec<String>, ThemeError> {
    crate::comments::require_unhooked(ctx, &["intermediate_image_sizes"])?;
    let mut sizes: Vec<String> = [
        "thumbnail",
        "medium",
        "medium_large",
        "large",
        "1536x1536",
        "2048x2048",
    ]
    .iter()
    .map(|s| (*s).to_string())
    .collect();
    for (name, ..) in ctx.theme_state().classic.image_sizes.clone() {
        if !sizes.contains(&name) {
            sizes.push(name);
        }
    }
    sizes.push("full".into());
    sizes.push("custom".into());
    Ok(sizes)
}

/// Whether `id_base` is a media widget.
pub fn is_media(id_base: &str) -> bool {
    matches!(
        id_base,
        "media_audio" | "media_image" | "media_video" | "media_gallery"
    )
}

/// `$this->get_instance_schema()` in property order.
pub fn schema<C: ThemeContext>(ctx: &mut C, id_base: &str) -> Result<Vec<Field>, ThemeError> {
    crate::comments::require_unhooked(
        ctx,
        &[
            "widget_media_audio_instance_schema",
            "widget_media_image_instance_schema",
            "widget_media_video_instance_schema",
            "widget_media_gallery_instance_schema",
            "wp_audio_extensions",
            "wp_video_extensions",
        ],
    )?;
    // WP_Widget_Media::get_instance_schema().
    let parent = || {
        vec![
            field(
                "attachment_id",
                Kind::Int {
                    min: Some(0),
                    max: None,
                },
                Value::Int(0),
                Sanitize::None,
            ),
            uri("url"),
            string("title", Sanitize::TextField),
        ]
    };
    let mut fields = Vec::new();
    match id_base {
        "media_audio" => {
            fields.push(choice("preload", &["none", "auto", "metadata"], "none"));
            fields.push(boolean("loop"));
            for ext in ["mp3", "ogg", "flac", "m4a", "wav"] {
                fields.push(uri(ext));
            }
            fields.extend(parent());
        }
        "media_video" => {
            fields.push(choice("preload", &["none", "auto", "metadata"], "metadata"));
            fields.push(boolean("loop"));
            fields.push(string("content", Sanitize::KsesPost));
            for ext in ["mp4", "m4v", "webm", "ogv", "flv"] {
                fields.push(uri(ext));
            }
            fields.extend(parent());
        }
        "media_image" => {
            let sizes = image_sizes(ctx)?;
            let sizes_ref: Vec<&str> = sizes.iter().map(String::as_str).collect();
            let size = choice("size", &sizes_ref, "medium");
            let unsigned = Kind::Int {
                min: Some(0),
                max: None,
            };
            fields.push(size);
            fields.push(field(
                "width",
                unsigned.clone(),
                Value::Int(0),
                Sanitize::None,
            ));
            fields.push(field("height", unsigned, Value::Int(0), Sanitize::None));
            fields.push(string("caption", Sanitize::KsesPost));
            fields.push(string("alt", Sanitize::TextField));
            fields.push(choice(
                "link_type",
                &["none", "file", "post", "custom"],
                "custom",
            ));
            fields.push(uri("link_url"));
            fields.push(string("image_classes", Sanitize::TokenList));
            fields.push(string("link_classes", Sanitize::TokenList));
            fields.push(string("link_rel", Sanitize::TokenList));
            fields.push(boolean("link_target_blank"));
            fields.push(string("image_title", Sanitize::TextField));
            fields.extend(parent());
        }
        "media_gallery" => {
            fields.push(string("title", Sanitize::TextField));
            fields.push(field(
                "ids",
                Kind::IdList,
                Value::Array(PhpArray::new()),
                Sanitize::None,
            ));
            fields.push(field(
                "columns",
                Kind::Int {
                    min: Some(1),
                    max: Some(9),
                },
                Value::Int(3),
                Sanitize::None,
            ));
            let sizes = image_sizes(ctx)?;
            let sizes_ref: Vec<&str> = sizes.iter().map(String::as_str).collect();
            fields.push(choice("size", &sizes_ref, "thumbnail"));
            fields.push(choice("link_type", &["post", "file", "none"], "post"));
            fields.push(boolean("orderby_random"));
        }
        _ => return Err(ThemeError::Unsupported(format!("the {id_base} schema"))),
    }
    Ok(fields)
}

/// `(string) $value`, `implode( ',', $value )` for an array of scalars.
fn as_string(value: &Value) -> Result<Vec<u8>, ThemeError> {
    match value {
        Value::Null | Value::Bool(false) => Ok(Vec::new()),
        Value::Bool(true) => Ok(b"1".to_vec()),
        Value::Int(n) => Ok(n.to_string().into_bytes()),
        Value::String(s) => Ok(s.clone()),
        Value::Array(items) => {
            let mut parts = Vec::new();
            for (_, item) in items.iter() {
                match item {
                    Value::Array(_) | Value::Float(_) | Value::Object { .. } => {
                        return Err(ThemeError::Unsupported(
                            "a non-scalar media widget array item".into(),
                        ));
                    }
                    item => parts.push(as_string(item)?),
                }
            }
            Ok(parts.join(&b','))
        }
        _ => Err(ThemeError::Unsupported(
            "a non-scalar media widget instance value".into(),
        )),
    }
}

/// WP_Widget_Media::form().
pub fn form<C: ThemeContext>(
    ctx: &mut C,
    id_base: &str,
    number: i64,
    instance: &PhpArray,
) -> Result<Vec<u8>, ThemeError> {
    let mut out = String::new();
    for f in schema(ctx, id_base)? {
        // wp_parse_args( (array) $instance, defaults ), sliced to the schema.
        let value = instance
            .get(&Key::from_bytes(f.name.as_bytes().to_vec()))
            .unwrap_or(&f.default);
        let value = as_string(value)?;
        let value = String::from_utf8_lossy(&super::general::esc_attr(ctx, &value)?).into_owned();
        let name = &f.name;
        out.push_str(&format!(
            "\t\t\t<input\n\t\t\t\ttype=\"hidden\"\n\t\t\t\tdata-property=\"{name}\"\n\t\t\t\tclass=\"media-widget-instance-property\"\n\t\t\t\tname=\"widget-{id_base}[{number}][{name}]\"\n\t\t\t\tid=\"widget-{id_base}-{number}-{name}\"\n\t\t\t\tvalue=\"{value}\"\n\t\t\t/>\n\t\t\t"
        ));
    }
    Ok(out.into_bytes())
}

fn is_attachment<C: ThemeContext>(ctx: &mut C, id: i64) -> Result<bool, ThemeError> {
    let prefix = ctx.table_prefix();
    let types = ctx
        .query_column(&format!(
            "SELECT post_type FROM {prefix}posts WHERE ID = {id} LIMIT 1"
        ))
        .map_err(|e| ThemeError::Unsupported(e.to_string()))?;
    Ok(types.first().map(Vec::as_slice) == Some(b"attachment"))
}

/// WP_Widget_Media::widget() up to has_content(): a widget with no content
/// prints nothing; one with content needs render_media(), which refuses.
pub fn widget<C: ThemeContext>(
    ctx: &mut C,
    id_base: &str,
    instance: &PhpArray,
) -> Result<(), ThemeError> {
    // Defaults come from the schema (hooks on it are refused there).
    schema(ctx, id_base)?;
    let get = |name: &str| instance.get(&Key::from_bytes(name.as_bytes().to_vec()));
    let content = if id_base == "media_gallery" {
        // empty( $instance['ids'] ) then every id must be an attachment.
        match get("ids") {
            Some(Value::Array(ids)) if !ids.is_empty() => {
                for (_, id) in ids.iter() {
                    if !is_attachment(ctx, id.to_int())? {
                        return Ok(());
                    }
                }
                true
            }
            Some(Value::Array(_)) | None | Some(Value::Null) | Some(Value::Bool(false)) => false,
            Some(_) => {
                return Err(ThemeError::Unsupported(
                    "a non-array media gallery ids value".into(),
                ));
            }
        }
    } else {
        let id = get("attachment_id").map_or(0, Value::to_int);
        (id != 0 && is_attachment(ctx, id)?) || get("url").is_some_and(Value::to_bool)
    };
    if content {
        return Err(ThemeError::Unsupported(format!(
            "rendering the {id_base} widget media"
        )));
    }
    Ok(())
}
