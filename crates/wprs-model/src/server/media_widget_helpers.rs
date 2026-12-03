//! Pure parts of the media widget classes (`wp-includes/widgets/class-wp-widget-media*.php`),
//! `WP_Widget_Text`, `WP_Widget_Custom_HTML` and `WP_Widget_Block`: the constructors, the label
//! defaults, `sanitize_token_list`, the video width rewrite, the gallery attribute filter and the
//! block widget class names.
//!
//! The `$default_description` and `$l10n_defaults` statics of `WP_Widget_Media` are kept in
//! [`MediaStatics`], so a second constructor reads the cached values just as PHP does.

use crate::page_walkers::sanitize_html_class;
use wprs_formatting::query_arg::{php_array_merge, wp_parse_args};
use wprs_formatting::url::{UrlContext, esc_url};
use wprs_hooks::{HookContext, apply_filters};
use wprs_php::pcre::{SplitFlags, preg_replace, preg_split};
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn s(text: &[u8]) -> Value {
    Value::String(text.to_vec())
}

fn assoc(pairs: Vec<(&str, Value)>) -> PhpArray {
    let mut out = PhpArray::new();
    for (k, v) in pairs {
        out.insert(key(k), v);
    }
    out
}

/// `_n_noop( $singular, $plural )` with the default (empty) text domain.
fn n_noop(singular: &[u8], plural: &[u8]) -> Value {
    let mut out = PhpArray::new();
    out.insert(Key::Int(0), s(singular));
    out.insert(Key::Int(1), s(plural));
    out.insert(key("singular"), s(singular));
    out.insert(key("plural"), s(plural));
    out.insert(key("context"), Value::Null);
    out.insert(key("domain"), Value::Null);
    Value::Array(out)
}

/// `WP_Widget_Media::$default_description` and `::$l10n_defaults`.
#[derive(Debug, Default)]
pub struct MediaStatics {
    default_description: Vec<u8>,
    l10n_defaults: PhpArray,
}

impl MediaStatics {
    /// `WP_Widget_Media::reset_default_labels()`.
    pub fn reset_default_labels(&mut self) {
        self.default_description.clear();
        self.l10n_defaults = PhpArray::new();
    }

    /// `WP_Widget_Media::get_default_description()`.
    pub fn get_default_description(&mut self) -> Vec<u8> {
        if !self.default_description.is_empty() && self.default_description != b"0" {
            return self.default_description.clone();
        }
        self.default_description = b"A media item.".to_vec();
        self.default_description.clone()
    }

    /// `WP_Widget_Media::get_l10n_defaults()`. `upload_url` is `admin_url( 'upload.php' )`.
    pub fn get_l10n_defaults<C: UrlContext>(&mut self, ctx: &mut C, upload_url: &[u8]) -> PhpArray {
        if !self.l10n_defaults.is_empty() {
            return self.l10n_defaults.clone();
        }
        let missing = missing_attachment(
            ctx,
            b"That file cannot be found. Check your <a href=\"%s\">media library</a> and make sure it was not deleted.",
            upload_url,
        );
        self.l10n_defaults = assoc(vec![
            ("no_media_selected", s(b"No media selected")),
            ("add_media", s(b"Add Media")),
            ("replace_media", s(b"Replace Media")),
            ("edit_media", s(b"Edit Media")),
            ("add_to_widget", s(b"Add to Widget")),
            ("missing_attachment", missing),
            ("media_library_state_multi", n_noop(b"Media Widget (%d)", b"Media Widget (%d)")),
            ("media_library_state_single", s(b"Media Widget")),
            (
                "unsupported_file_type",
                s(b"Looks like this is not the correct kind of file. Please link to an appropriate file instead."),
            ),
        ]);
        self.l10n_defaults.clone()
    }
}

/// `sprintf( __( '... <a href="%s"> ...' ), esc_url( admin_url( 'upload.php' ) ) )`.
fn missing_attachment<C: UrlContext>(ctx: &mut C, format: &[u8], upload_url: &[u8]) -> Value {
    let url = esc_url(ctx, s(upload_url), Value::Null, s(b"display"))
        .map(|v| v.to_string_bytes())
        .unwrap_or_default();
    let mut out = Vec::new();
    let mut rest = format;
    while let Some(at) = rest.windows(2).position(|w| w == b"%s") {
        out.extend_from_slice(&rest[..at]);
        out.extend_from_slice(&url);
        rest = &rest[at + 2..];
    }
    out.extend_from_slice(rest);
    Value::String(out)
}

/// A constructed widget: the fields the constructors set.
#[derive(Debug, Clone, PartialEq)]
pub struct WidgetData {
    pub id_base: Vec<u8>,
    pub name: Vec<u8>,
    pub widget_options: PhpArray,
    pub control_options: PhpArray,
    pub l10n: PhpArray,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Audio,
    Image,
    Video,
    Gallery,
}

/// `WP_Widget_Media::__construct( $id_base, $name, $widget_options, $control_options )` followed
/// by the `WP_Widget` constructor.
fn media_construct<C: UrlContext + HookContext>(
    ctx: &mut C,
    statics: &mut MediaStatics,
    upload_url: &[u8],
    id_base: &[u8],
    name: &[u8],
    widget_options: PhpArray,
) -> WidgetData {
    let description = statics.get_default_description();
    let defaults = assoc(vec![
        ("description", Value::String(description)),
        ("customize_selective_refresh", Value::Bool(true)),
        ("show_instance_in_rest", Value::Bool(true)),
        ("mime_type", s(b"")),
    ]);
    let widget_opts = wp_parse_args(ctx, &Value::Array(widget_options), &Value::Array(defaults));
    // `array_filter( $this->l10n )` of the all-empty class default is empty.
    let l10n = php_array_merge(
        &statics.get_l10n_defaults(ctx, upload_url),
        &PhpArray::new(),
    );
    let id_base = id_base.to_ascii_lowercase();
    let option_name = [b"widget_".as_slice(), &id_base].concat();
    let classname = String::from_utf8_lossy(&option_name).replace('\\', "_");
    let widget_options = wp_parse_args(
        ctx,
        &Value::Array(widget_opts),
        &Value::Array(assoc(vec![
            ("classname", s(classname.as_bytes())),
            ("customize_selective_refresh", Value::Bool(false)),
        ])),
    );
    let control_options = wp_parse_args(
        ctx,
        &Value::Array(PhpArray::new()),
        &Value::Array(assoc(vec![("id_base", s(&id_base))])),
    );
    WidgetData {
        id_base,
        name: name.to_vec(),
        widget_options,
        control_options,
        l10n,
    }
}

/// The constructors of `WP_Widget_Media_{Audio,Image,Video,Gallery}`.
pub fn construct_media_widget<C: UrlContext + HookContext>(
    ctx: &mut C,
    statics: &mut MediaStatics,
    upload_url: &[u8],
    kind: MediaKind,
) -> WidgetData {
    let (id_base, name, description, mime): (&[u8], &[u8], &[u8], &[u8]) = match kind {
        MediaKind::Audio => (
            b"media_audio",
            b"Audio",
            b"Displays an audio player.",
            b"audio",
        ),
        MediaKind::Image => (b"media_image", b"Image", b"Displays an image.", b"image"),
        MediaKind::Video => (
            b"media_video",
            b"Video",
            b"Displays a video from the media library or from YouTube, Vimeo, or another provider.",
            b"video",
        ),
        MediaKind::Gallery => (
            b"media_gallery",
            b"Gallery",
            b"Displays an image gallery.",
            b"image",
        ),
    };
    let options = assoc(vec![
        ("description", s(description)),
        ("mime_type", s(mime)),
    ]);
    let mut widget = media_construct(ctx, statics, upload_url, id_base, name, options);
    let l10n = match kind {
        MediaKind::Audio => assoc(vec![
            ("no_media_selected", s(b"No audio selected")),
            ("add_media", s(b"Add Audio")),
            ("replace_media", s(b"Replace Audio")),
            ("edit_media", s(b"Edit Audio")),
            (
                "missing_attachment",
                missing_attachment(
                    ctx,
                    b"That audio file cannot be found. Check your <a href=\"%s\">media library</a> and make sure it was not deleted.",
                    upload_url,
                ),
            ),
            ("media_library_state_multi", n_noop(b"Audio Widget (%d)", b"Audio Widget (%d)")),
            ("media_library_state_single", s(b"Audio Widget")),
            (
                "unsupported_file_type",
                s(b"Looks like this is not the correct kind of file. Please link to an audio file instead."),
            ),
        ]),
        MediaKind::Image => assoc(vec![
            ("no_media_selected", s(b"No image selected")),
            ("add_media", s(b"Add Image")),
            ("replace_media", s(b"Replace Image")),
            ("edit_media", s(b"Edit Image")),
            (
                "missing_attachment",
                missing_attachment(
                    ctx,
                    b"That image cannot be found. Check your <a href=\"%s\">media library</a> and make sure it was not deleted.",
                    upload_url,
                ),
            ),
            ("media_library_state_multi", n_noop(b"Image Widget (%d)", b"Image Widget (%d)")),
            ("media_library_state_single", s(b"Image Widget")),
        ]),
        MediaKind::Video => {
            let extensions = video_extensions(ctx);
            let list = extensions
                .iter()
                .map(|e| String::from_utf8_lossy(e).into_owned())
                .collect::<Vec<_>>()
                .join("</code>, <code>.");
            let message = format!(
                "Sorry, the video at the supplied URL cannot be loaded. Please check that the URL is for a supported video file (<code>.{list}</code>) or stream (e.g. YouTube and Vimeo)."
            );
            assoc(vec![
                ("no_media_selected", s(b"No video selected")),
                ("add_media", s(b"Add Video")),
                ("replace_media", s(b"Replace Video")),
                ("edit_media", s(b"Edit Video")),
                (
                    "missing_attachment",
                    missing_attachment(
                        ctx,
                        b"That video cannot be found. Check your <a href=\"%s\">media library</a> and make sure it was not deleted.",
                        upload_url,
                    ),
                ),
                ("media_library_state_multi", n_noop(b"Video Widget (%d)", b"Video Widget (%d)")),
                ("media_library_state_single", s(b"Video Widget")),
                ("unsupported_file_type", s(message.as_bytes())),
            ])
        }
        MediaKind::Gallery => assoc(vec![
            ("no_media_selected", s(b"No images selected")),
            ("add_media", s(b"Add Images")),
            ("replace_media", s(b"")),
            ("edit_media", s(b"Edit Gallery")),
        ]),
    };
    widget.l10n = php_array_merge(&widget.l10n, &l10n);
    widget
}

/// `wp_get_video_extensions()`.
fn video_extensions<C: HookContext>(ctx: &mut C) -> Vec<Vec<u8>> {
    let mut list = PhpArray::new();
    for (i, ext) in wprs_media::mime::video_extensions().iter().enumerate() {
        list.insert(Key::Int(i as i64), s(ext.as_bytes()));
    }
    match apply_filters(ctx, "wp_video_extensions", Value::Array(list), &[]) {
        Value::Array(a) => a.iter().map(|(_, v)| v.to_string_bytes()).collect(),
        _ => Vec::new(),
    }
}

/// `trim()` with PHP's default character list.
fn php_trim(bytes: &[u8]) -> &[u8] {
    let is_ws = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0 | 11);
    let start = bytes.iter().position(|b| !is_ws(b)).unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|b| !is_ws(b))
        .map_or(start, |p| p + 1);
    &bytes[start..end]
}

/// `WP_Widget_Media::sanitize_token_list( $tokens )`.
pub fn sanitize_token_list<C: HookContext>(ctx: &mut C, tokens: &Value) -> Vec<u8> {
    let pieces: Vec<Value> = match tokens {
        Value::String(text) => preg_split(b"/\\s+/", php_trim(text), SplitFlags::default())
            .unwrap_or_default()
            .into_iter()
            .map(Value::String)
            .collect(),
        Value::Array(a) => a.iter().map(|(_, v)| v.clone()).collect(),
        _ => Vec::new(),
    };
    let mut out: Vec<Vec<u8>> = Vec::new();
    for piece in pieces {
        let class = sanitize_html_class(ctx, &piece.to_string_bytes());
        // array_filter() drops "" and "0".
        if !class.is_empty() && class != b"0" {
            out.push(class);
        }
    }
    out.join(&b' ')
}

/// `inject_video_max_width_style( $html )` of `WP_Widget_Media_Video` and, for its first match,
/// `WP_Widget_Text`.
pub fn inject_video_max_width_style(html: &[u8]) -> Vec<u8> {
    let mut html = html.to_vec();
    for (pattern, replacement) in [
        (b"/\\sheight=\"\\d+\"/".as_slice(), b"".as_slice()),
        (b"/\\swidth=\"\\d+\"/", b""),
        (b"/(?<=width:)\\s*\\d+px(?=;?)/", b"100%"),
    ] {
        if let Ok((replaced, _)) = preg_replace(pattern, replacement, &html, None) {
            html = replaced;
        }
    }
    html
}

/// `_filter_gallery_shortcode_attrs( $attrs )` of `WP_Widget_Text` and `WP_Widget_Custom_HTML`.
pub fn filter_gallery_shortcode_attrs(attrs: &PhpArray, is_singular: bool) -> PhpArray {
    let empty = |name: &str| attrs.get(&key(name)).is_none_or(|v| !v.to_bool());
    let mut attrs = attrs.clone();
    if !is_singular && empty("id") && empty("include") {
        attrs.insert(key("id"), Value::Int(-1));
    }
    attrs
}

/// `WP_Widget_Block::set_is_wide_widget_in_customizer( $is_wide, $widget_id )`.
pub fn set_is_wide_widget_in_customizer(is_wide: Value, widget_id: &[u8]) -> Value {
    if widget_id.starts_with(b"block-") {
        Value::Bool(false)
    } else {
        is_wide
    }
}

/// `WP_Widget_Block::get_dynamic_classname( $content )`.
pub fn get_dynamic_classname<C: HookContext>(ctx: &mut C, content: &[u8]) -> Value {
    let blocks = wprs_blocks::parse_blocks(ctx, content).unwrap_or_default();
    let block_name = blocks.first().and_then(|b| b.name.clone());
    let classname: &[u8] = match block_name.as_deref() {
        Some(b"core/paragraph") => b"widget_block widget_text",
        Some(b"core/calendar") => b"widget_block widget_calendar",
        Some(b"core/search") => b"widget_block widget_search",
        Some(b"core/html") => b"widget_block widget_custom_html",
        Some(b"core/archives") => b"widget_block widget_archive",
        Some(b"core/latest-posts") => b"widget_block widget_recent_entries",
        Some(b"core/latest-comments") => b"widget_block widget_recent_comments",
        Some(b"core/tag-cloud") => b"widget_block widget_tag_cloud",
        Some(b"core/categories") => b"widget_block widget_categories",
        Some(b"core/audio") => b"widget_block widget_media_audio",
        Some(b"core/video") => b"widget_block widget_media_video",
        Some(b"core/image") => b"widget_block widget_media_image",
        Some(b"core/gallery") => b"widget_block widget_media_gallery",
        Some(b"core/rss") => b"widget_block widget_rss",
        _ => b"widget_block",
    };
    apply_filters(
        ctx,
        "widget_block_dynamic_classname",
        s(classname),
        &[block_name.map_or(Value::Null, Value::String)],
    )
}
