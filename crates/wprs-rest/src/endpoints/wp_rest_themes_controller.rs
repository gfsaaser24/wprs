//! WP_REST_Themes_Controller for compiled-in themes.
use crate::url::rest_url;
use crate::{
    Links, Outcome, RestContext, RestError, RestErrorResponse, RestResponse, add_link, assoc, can,
    for_collection, list, require_unhooked, text, unsupported,
};
use wprs_php::{Key, Value};
use wprs_theme::bundled::Bundled;
use wprs_theme::theme_info::{TAG_NAMES, style_header, theme_support};

pub(crate) const COLLECTION: &str = "/wp/v2/themes";
pub(crate) const ITEM: &str =
    r#"/wp/v2/themes/(?P<stylesheet>[^\/:<>\*\?"\|]+(?:\/[^\/:<>\*\?"\|]+)?)"#;

/// The files WP_Theme reads for this response.
#[derive(Clone, Copy)]
struct Source {
    stylesheet: &'static str,
    style_css: &'static str,
    screenshot: Option<&'static str>,
    bundled: Option<&'static Bundled>,
}

impl Source {
    fn bundled(theme: &'static Bundled) -> Self {
        Self {
            stylesheet: theme.stylesheet,
            style_css: theme.style_css,
            screenshot: Some(theme.screenshot),
            bundled: Some(theme),
        }
    }

    fn classic<C: RestContext>(theme: &dyn wprs_theme::classic::Theme<C>) -> Self {
        let stylesheet = theme.stylesheet();
        let style_css = theme.style_css();
        let files = theme.files();
        let screenshot = ["png", "gif", "jpg", "jpeg", "webp"]
            .iter()
            .find_map(|ext| {
                files
                    .iter()
                    .find(|f| f.strip_prefix("screenshot.") == Some(ext))
                    .copied()
            });
        Self {
            stylesheet,
            style_css,
            screenshot,
            bundled: None,
        }
    }
}

fn current<C: RestContext>(ctx: &mut C) -> Result<Source, RestError> {
    let (_, bundled) = crate::global_styles::current_theme(ctx)?;
    if let Some(theme) = bundled {
        return Ok(Source::bundled(theme));
    }
    let Some(active) = wprs_theme::classic::active(ctx)? else {
        return unsupported("the themes controller without an active theme");
    };
    Ok(Source::classic(active.stylesheet))
}

fn installed<C: RestContext>(ctx: &mut C) -> Result<Vec<Source>, RestError> {
    let mut themes: Vec<_> = wprs_theme::bundled::ALL
        .into_iter()
        .map(Source::bundled)
        .collect();
    themes.extend(
        wprs_theme::classic::installed(ctx)?
            .into_iter()
            .map(Source::classic),
    );
    Ok(themes)
}

/// _sanitize_stylesheet_callback; wp_get_theme() uses the current theme for
/// an empty stylesheet.
fn requested_stylesheet(query: &crate::params::Query, matched: &crate::Matched) -> Vec<u8> {
    wprs_php::functions::urldecode(
        query
            .string("stylesheet")
            .or_else(|| matched.param("stylesheet"))
            .unwrap_or_default(),
    )
}

fn is_current(stylesheet: &[u8], current: &str) -> bool {
    matches!(stylesheet, b"" | b"0") || stylesheet == current.as_bytes()
}

/// check_read_active_theme_permission.
fn read_active_permission<C: RestContext>(
    ctx: &mut C,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    if can(ctx, b"edit_posts", &[])? {
        return Ok(Ok(()));
    }
    for name in crate::discovery::show_in_rest_types() {
        let Some(args) = crate::type_objects::post_type_args(name) else {
            return unsupported(format!("post type caps of {name}"));
        };
        let cap = crate::type_objects::edit_posts_cap(args);
        if can(ctx, cap.as_bytes(), &[])? {
            return Ok(Ok(()));
        }
    }
    Ok(Err(RestErrorResponse {
        code: "rest_cannot_view_active_theme",
        message: "Sorry, you are not allowed to view the active theme.",
        status: crate::auth_required_code(ctx),
    }))
}

/// get_item_permissions_check.
fn item_permission<C: RestContext>(
    ctx: &mut C,
    query: &crate::params::Query,
    matched: &crate::Matched,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    if can(ctx, b"switch_themes", &[])? || can(ctx, b"manage_network_themes", &[])? {
        return Ok(Ok(()));
    }
    let (stylesheet, _) = crate::global_styles::current_theme(ctx)?;
    if is_current(&requested_stylesheet(query, matched), stylesheet) {
        return read_active_permission(ctx);
    }
    Ok(Err(RestErrorResponse {
        code: "rest_cannot_view_themes",
        message: "Sorry, you are not allowed to view themes.",
        status: crate::auth_required_code(ctx),
    }))
}

/// `$request['status']` after rest_sanitize_array: Some(list) when given.
fn status(q: &crate::params::Query) -> Option<&[Vec<u8>]> {
    q.list("status")
}

/// get_items_permissions_check.
pub(crate) fn items_permission<C: RestContext>(
    ctx: &mut C,
    q: &crate::params::Query,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    // manage_network_themes maps to do_not_allow on a single site except
    // for super admins, who already pass switch_themes.
    if can(ctx, b"switch_themes", &[])? || can(ctx, b"manage_network_themes", &[])? {
        return Ok(Ok(()));
    }
    require_unhooked(ctx, "rest_themes_collection_params")?;
    if status(q).is_some_and(|s| s.len() == 1 && s[0] == b"active") {
        return read_active_permission(ctx);
    }
    Ok(Err(RestErrorResponse {
        code: "rest_cannot_view_themes",
        message: "Sorry, you are not allowed to view themes.",
        status: crate::auth_required_code(ctx),
    }))
}

/// wp_kses() with the header tag lists, for header text without markup or
/// character references (which it leaves unchanged).
fn kses_plain(value: &str) -> Result<String, RestError> {
    if value.contains(['<', '>', '&']) {
        return unsupported("theme headers with markup or character references");
    }
    Ok(value.to_string())
}

fn sanitize_url<C: RestContext>(ctx: &mut C, value: &str) -> Result<Vec<u8>, RestError> {
    match wprs_formatting::url::sanitize_url(ctx, text(value.as_bytes()), Value::Null) {
        Ok(Value::String(url)) => Ok(url),
        Ok(_) => unsupported("non-string sanitized theme URL"),
        Err(error) => unsupported(error.to_string()),
    }
}

fn esc_url<C: RestContext>(ctx: &mut C, value: &[u8]) -> Result<Vec<u8>, RestError> {
    Ok(wprs_feeds::content::esc_url(ctx, value)?)
}

/// WP_Theme::get( $header ) for the string headers (sanitize_header).
fn header<C: RestContext>(ctx: &mut C, theme: Source, name: &str) -> Result<Vec<u8>, RestError> {
    let value = style_header(theme.style_css, name);
    Ok(match name {
        "Name" | "Author" | "Description" => kses_plain(&value)?.into_bytes(),
        "ThemeURI" | "AuthorURI" => sanitize_url(ctx, &value)?,
        "Version" | "RequiresWP" | "RequiresPHP" | "TextDomain" => {
            if value.contains('<') {
                return unsupported("theme headers with markup");
            }
            value.into_bytes()
        }
        _ => return unsupported(format!("theme header {name}")),
    })
}

/// WP_Theme::get( 'Tags' ): strip_tags, split on commas, trim, drop empties.
fn tags(theme: Source) -> Result<Vec<String>, RestError> {
    let value = style_header(theme.style_css, "Tags");
    if value.contains('<') {
        return unsupported("theme tags with markup");
    }
    Ok(value
        .split(',')
        .map(|tag| {
            tag.trim_matches([' ', '\t', '\n', '\r', '\0', '\x0B'])
                .to_string()
        })
        .filter(|tag| !tag.is_empty() && tag != "0")
        .collect())
}

/// The wp-admin/includes/theme.php get_theme_feature_list() translations,
/// applied only when wp-admin includes are loaded.
fn translate_tags(tags: Vec<String>, admin: bool) -> Vec<String> {
    if !admin {
        return tags;
    }
    tags.into_iter()
        .map(|tag| {
            TAG_NAMES
                .iter()
                .find(|(slug, _)| *slug == tag)
                .map_or(tag, |(_, name)| (*name).to_string())
        })
        .collect()
}

/// The stylesheet or template directory URI for a compiled theme.
fn theme_dir_uri<C: RestContext>(
    ctx: &mut C,
    directory: &str,
    active_uri_hook: Option<&str>,
) -> Result<Vec<u8>, RestError> {
    for hook in ["content_url", "theme_root_uri", "site_url"]
        .into_iter()
        .chain(active_uri_hook)
    {
        require_unhooked(ctx, hook)?;
    }
    let siteurl = crate::string_of(wprs_options::get(ctx, "siteurl", None)?, "siteurl")?;
    let mut uri = siteurl;
    uri.extend_from_slice(b"/wp-content/themes/");
    for (index, part) in directory.split('/').enumerate() {
        if index != 0 {
            uri.push(b'/');
        }
        uri.extend(wprs_formatting::query_arg::rawurlencode(part.as_bytes()));
    }
    Ok(uri)
}

/// get_default_block_template_types() with the post formats' archive types.
pub(crate) fn default_template_types() -> Value {
    let types: [(&str, &str, &str); 16] = [
        (
            "index",
            "Index",
            "Used as a fallback template for all pages when a more specific template is not defined.",
        ),
        (
            "home",
            "Blog Home",
            "Displays the latest posts as either the site homepage or as the \"Posts page\" as defined under reading settings. If it exists, the Front Page template overrides this template when posts are shown on the homepage.",
        ),
        (
            "front-page",
            "Front Page",
            "Displays your site's homepage, whether it is set to display latest posts or a static page. The Front Page template takes precedence over all templates.",
        ),
        (
            "singular",
            "Single Entries",
            "Displays any single entry, such as a post or a page. This template will serve as a fallback when a more specific template (e.g. Single Post, Page, or Attachment) cannot be found.",
        ),
        (
            "single",
            "Single Posts",
            "Displays a single post on your website unless a custom template has been applied to that post or a dedicated template exists.",
        ),
        (
            "page",
            "Pages",
            "Displays a static page unless a custom template has been applied to that page or a dedicated template exists.",
        ),
        (
            "archive",
            "All Archives",
            "Displays any archive, including posts by a single author, category, tag, taxonomy, custom post type, and date. This template will serve as a fallback when more specific templates (e.g. Category or Tag) cannot be found.",
        ),
        (
            "author",
            "Author Archives",
            "Displays a single author's post archive. This template will serve as a fallback when a more specific template (e.g. Author: Admin) cannot be found.",
        ),
        (
            "category",
            "Category Archives",
            "Displays a post category archive. This template will serve as a fallback when a more specific template (e.g. Category: Recipes) cannot be found.",
        ),
        (
            "taxonomy",
            "Taxonomy",
            "Displays a custom taxonomy archive. Like categories and tags, taxonomies have terms which you use to classify things. For example: a taxonomy named \"Art\" can have multiple terms, such as \"Modern\" and \"18th Century.\" This template will serve as a fallback when a more specific template (e.g. Taxonomy: Art) cannot be found.",
        ),
        (
            "date",
            "Date Archives",
            "Displays a post archive when a specific date is visited (e.g., example.com/2023/).",
        ),
        (
            "tag",
            "Tag Archives",
            "Displays a post tag archive. This template will serve as a fallback when a more specific template (e.g. Tag: Pizza) cannot be found.",
        ),
        (
            "attachment",
            "Attachment Pages",
            "Displays when a visitor views the dedicated page that exists for any media attachment.",
        ),
        (
            "search",
            "Search Results",
            "Displays when a visitor performs a search on your website.",
        ),
        (
            "privacy-policy",
            "Privacy Policy",
            "Displays your site's Privacy Policy page.",
        ),
        (
            "404",
            "Page: 404",
            "Displays when a visitor views a non-existent page, such as a dead link or a mistyped URL.",
        ),
    ];
    let mut out: Vec<Value> = types
        .into_iter()
        .map(|(slug, title, description)| {
            assoc(vec![
                ("title", text(title.as_bytes())),
                ("description", text(description.as_bytes())),
                ("slug", text(slug.as_bytes())),
            ])
        })
        .collect();
    out.extend(post_format_template_types());
    list(out)
}

/// The `taxonomy-post_format-post-format-*` types, in get_post_format_strings() order.
fn post_format_template_types() -> Vec<Value> {
    [
        ("standard", "Standard"),
        ("aside", "Aside"),
        ("chat", "Chat"),
        ("gallery", "Gallery"),
        ("link", "Link"),
        ("image", "Image"),
        ("quote", "Quote"),
        ("status", "Status"),
        ("video", "Video"),
        ("audio", "Audio"),
    ]
    .iter()
    .map(|(slug, name)| {
        let title = format!("Post Format: {name}");
        let description = format!("Displays the {name} post format archive.");
        let slug = format!("taxonomy-post_format-post-format-{slug}");
        assoc(vec![
            ("title", text(title.as_bytes())),
            ("description", text(description.as_bytes())),
            ("slug", text(slug.as_bytes())),
        ])
    })
    .collect()
}

/// get_allowed_block_template_part_areas() without filters.
pub(crate) fn template_part_areas() -> Value {
    let area = |area: &str, label: &str, description: &str, icon: &str, tag: &str| {
        assoc(vec![
            ("area", text(area.as_bytes())),
            ("label", text(label.as_bytes())),
            ("description", text(description.as_bytes())),
            ("icon", text(icon.as_bytes())),
            ("area_tag", text(tag.as_bytes())),
        ])
    };
    list(vec![
        area(
            "uncategorized",
            "General",
            "General templates often perform a specific role like displaying post content, and are not tied to any particular area.",
            "layout",
            "div",
        ),
        area(
            "header",
            "Header",
            "The Header template defines a page area that typically contains a title, logo, and main navigation.",
            "header",
            "header",
        ),
        area(
            "footer",
            "Footer",
            "The Footer template defines a page area that typically contains site credits, social links, or any other combination of blocks.",
            "footer",
            "footer",
        ),
        area(
            "navigation-overlay",
            "Navigation Overlay",
            "The Navigation Overlay template defines an overlay area that typically contains navigation links and can be toggled open and closed.",
            "navigation-overlay",
            "div",
        ),
    ])
}

/// The theme_supports field over get_registered_theme_features().
fn theme_supports(theme: &Bundled) -> Value {
    let boolean = |feature: &str| Value::Bool(theme_support(theme, feature).is_some());
    let mut out: Vec<(&str, Value)> = Vec::new();
    for feature in [
        "align-wide",
        "automatic-feed-links",
        "block-templates",
        "block-template-parts",
        "custom-background",
        "custom-header",
        "custom-logo",
        "customize-selective-refresh-widgets",
        "dark-editor-style",
        "disable-custom-colors",
        "disable-custom-font-sizes",
        "disable-custom-gradients",
        "disable-layout-styles",
        "editor-color-palette",
        "editor-font-sizes",
        "editor-gradient-presets",
        "editor-spacing-sizes",
        "editor-styles",
        "html5",
        "post-formats",
        "post-thumbnails",
        "responsive-embeds",
        "title-tag",
        "wp-block-styles",
    ] {
        let support = theme_support(theme, feature);
        match feature {
            "html5" => out.push((
                "html5",
                match support {
                    Some(value) => Value::from_json(value[0].clone()),
                    None => Value::Bool(false),
                },
            )),
            "post-formats" => {
                // The prepare callback adds 'standard' first; the default
                // is ['standard'].
                let mut formats = vec![text(b"standard")];
                if let Some(value) = support {
                    formats.extend(
                        value[0]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(serde_json::Value::as_str)
                            .map(|f| text(f.as_bytes())),
                    );
                }
                out.push(("formats", list(formats)));
            }
            _ => out.push((feature, boolean(feature))),
        }
    }
    assoc(out)
}

/// A theme feature's REST schema type, after register_theme_feature().
#[derive(Clone, Copy)]
enum Ty {
    Str,
    Uri,
    Int,
    Bool,
    Num,
    StrList,
}

/// The registered schemas of the object-shaped features and of the items
/// of the array-shaped ones (create_initial_theme_features()).
fn feature_schema(feature: &str) -> Option<&'static [(&'static str, Ty)]> {
    use Ty::*;
    Some(match feature {
        "custom-background" => &[
            ("default-image", Uri),
            ("default-preset", Str),
            ("default-position-x", Str),
            ("default-position-y", Str),
            ("default-size", Str),
            ("default-repeat", Str),
            ("default-attachment", Str),
            ("default-color", Str),
        ],
        "custom-header" => &[
            ("default-image", Uri),
            ("random-default", Bool),
            ("width", Int),
            ("height", Int),
            ("flex-height", Bool),
            ("flex-width", Bool),
            ("default-text-color", Str),
            ("header-text", Bool),
            ("uploads", Bool),
            ("video", Bool),
        ],
        "custom-logo" => &[
            ("width", Int),
            ("height", Int),
            ("flex-width", Bool),
            ("flex-height", Bool),
            ("header-text", StrList),
            ("unlink-homepage-logo", Bool),
        ],
        "editor-color-palette" => &[("name", Str), ("slug", Str), ("color", Str)],
        "editor-font-sizes" => &[("name", Str), ("size", Num), ("slug", Str)],
        "editor-gradient-presets" => &[("name", Str), ("gradient", Str), ("slug", Str)],
        "editor-spacing-sizes" => &[("name", Str), ("size", Str), ("slug", Str)],
        _ => return None,
    })
}

/// rest_sanitize_value_from_schema() for one scalar or string list.
fn sanitize_scalar<C: RestContext>(ctx: &mut C, value: &Value, ty: Ty) -> Result<Value, RestError> {
    let string = |value: &Value| -> Result<Vec<u8>, RestError> {
        match value {
            Value::String(s) => Ok(s.clone()),
            Value::Int(n) => Ok(n.to_string().into_bytes()),
            Value::Bool(b) => Ok(if *b { b"1".to_vec() } else { Vec::new() }),
            Value::Null => Ok(Vec::new()),
            _ => unsupported("non-scalar theme support values"),
        }
    };
    Ok(match ty {
        Ty::Str => Value::String(string(value)?),
        Ty::Uri => {
            let raw = string(value)?;
            Value::String(sanitize_url(ctx, &String::from_utf8_lossy(&raw))?)
        }
        Ty::Int => Value::Int(value.to_int()),
        // rest_sanitize_boolean().
        Ty::Bool => Value::Bool(match value {
            Value::String(s) if s.eq_ignore_ascii_case(b"false") => false,
            other => other.to_bool(),
        }),
        Ty::Num => match value {
            Value::Int(n) => Value::Float(*n as f64),
            Value::Float(f) => Value::Float(*f),
            _ => return unsupported("non-numeric theme support numbers"),
        },
        // rest_sanitize_array(): a scalar is wp_parse_list()ed.
        Ty::StrList => match value {
            Value::Array(items) => {
                let mut out = Vec::new();
                for (_, item) in items.iter() {
                    out.push(Value::String(string(item)?));
                }
                list(out)
            }
            Value::Null | Value::Object { .. } => list(Vec::new()),
            scalar => list(
                string(scalar)?
                    .split(|b| b" \t\n\r\x0b\x0c,".contains(b))
                    .filter(|part| !part.is_empty())
                    .map(|part| Value::String(part.to_vec()))
                    .collect(),
            ),
        },
    })
}

/// rest_sanitize_value_from_schema() for an object with additionalProperties
/// false: the known properties in the value's order, cast.
fn sanitize_object<C: RestContext>(
    ctx: &mut C,
    value: &Value,
    schema: &[(&str, Ty)],
) -> Result<Value, RestError> {
    let Value::Array(map) = value else {
        return unsupported("non-array theme support objects");
    };
    let mut out = wprs_php::PhpArray::new();
    for (key, item) in map.iter() {
        let wprs_php::Key::String(name) = key else {
            continue;
        };
        let Some((_, ty)) = schema.iter().find(|(n, _)| n.as_bytes() == name.as_slice()) else {
            continue;
        };
        out.insert(key.clone(), sanitize_scalar(ctx, item, *ty)?);
    }
    Ok(Value::Array(out))
}

/// The theme_supports field for the loaded classic theme: each registered
/// feature's schema default when unsupported, else prepare_theme_support().
fn classic_theme_supports<C: RestContext>(ctx: &mut C) -> Result<Value, RestError> {
    use wprs_theme::classic::supports::{current_theme_supports, get_theme_support};
    let mut out: Vec<(&str, Value)> = Vec::new();
    for feature in [
        "align-wide",
        "automatic-feed-links",
        "block-templates",
        "block-template-parts",
        "custom-background",
        "custom-header",
        "custom-logo",
        "customize-selective-refresh-widgets",
        "dark-editor-style",
        "disable-custom-colors",
        "disable-custom-font-sizes",
        "disable-custom-gradients",
        "disable-layout-styles",
        "editor-color-palette",
        "editor-font-sizes",
        "editor-gradient-presets",
        "editor-spacing-sizes",
        "editor-styles",
        "html5",
        "post-formats",
        "post-thumbnails",
        "responsive-embeds",
        "title-tag",
        "wp-block-styles",
    ] {
        require_unhooked(ctx, &format!("current_theme_supports-{feature}"))?;
        let name = if feature == "post-formats" {
            "formats"
        } else {
            feature
        };
        if !current_theme_supports(ctx, feature, &[])? {
            let default = if feature == "post-formats" {
                list(vec![text(b"standard")])
            } else {
                Value::Bool(false)
            };
            out.push((name, default));
            continue;
        }
        let support = get_theme_support(ctx, feature, &[]);
        // Non-variadic array features prepare $support[0].
        let first = match &support {
            Value::Array(values) => values.iter().next().map(|(_, v)| v.clone()),
            _ => None,
        };
        let value = match feature {
            "post-formats" => {
                let mut formats = vec![text(b"standard")];
                if let Some(Value::Array(given)) = &first {
                    for (_, format) in given.iter() {
                        formats.push(format.clone());
                    }
                }
                list(formats)
            }
            "html5" => match &first {
                Some(value) => sanitize_scalar(ctx, value, Ty::StrList)?,
                None => return unsupported("html5 support without a list"),
            },
            "custom-background" | "custom-header" | "custom-logo" => {
                let schema = feature_schema(feature).unwrap_or(&[]);
                match &first {
                    Some(value) => sanitize_object(ctx, value, schema)?,
                    None => return unsupported("object theme supports without arguments"),
                }
            }
            "editor-color-palette"
            | "editor-font-sizes"
            | "editor-gradient-presets"
            | "editor-spacing-sizes" => {
                let schema = feature_schema(feature).unwrap_or(&[]);
                let Some(Value::Array(items)) = &first else {
                    return unsupported("array theme supports without a list");
                };
                let mut prepared = Vec::new();
                for (_, item) in items.iter() {
                    prepared.push(sanitize_object(ctx, item, schema)?);
                }
                list(prepared)
            }
            _ => Value::Bool(true),
        };
        out.push((name, value));
    }
    Ok(assoc(out))
}

/// Fields of WP_REST_Themes_Controller::prepare_item_for_response.
fn prepare<C: RestContext + 'static>(
    ctx: &mut C,
    theme: Source,
    q: &crate::params::Query,
    active: bool,
    admin: bool,
) -> Result<RestResponse, RestError> {
    require_unhooked(ctx, "rest_prepare_theme")?;
    let requested = crate::params::requested_fields(&q.raw)?;
    let includes = |name: &str| {
        requested
            .as_ref()
            .is_none_or(|fields| crate::index::field_included(name.as_bytes(), fields))
    };
    let includes_rich =
        |name: &str| includes(&format!("{name}.raw")) || includes(&format!("{name}.rendered"));
    if !style_header(theme.style_css, "Template").is_empty() {
        return unsupported("child themes in the themes controller");
    }
    let mut data: Vec<(&str, Value)> = Vec::new();
    data.push(("stylesheet", text(theme.stylesheet.as_bytes())));
    data.push(("template", text(theme.stylesheet.as_bytes())));
    for (field, name) in [
        ("requires_php", "RequiresPHP"),
        ("requires_wp", "RequiresWP"),
        ("textdomain", "TextDomain"),
        ("version", "Version"),
    ] {
        if includes(field) {
            data.push((field, text(&header(ctx, theme, name)?)));
        }
    }
    if includes("screenshot") {
        let screenshot = if let Some(file) = theme.screenshot {
            let mut url = theme_dir_uri(ctx, theme.stylesheet, None)?;
            url.push(b'/');
            url.extend_from_slice(file.as_bytes());
            url
        } else {
            Vec::new()
        };
        data.push(("screenshot", text(&screenshot)));
    }
    // Name/Description translate as the identity for en_US (the caller
    // refuses other locales).
    let author_uri = if includes("author.rendered") || includes_rich("author_uri") {
        header(ctx, theme, "AuthorURI")?
    } else {
        Vec::new()
    };
    if includes_rich("author") {
        let author = header(ctx, theme, "Author")?;
        let author_rendered = if !author_uri.is_empty() {
            let href = esc_url(ctx, &author_uri)?;
            let mut out = b"<a href=\"".to_vec();
            out.extend_from_slice(&href);
            out.extend_from_slice(b"\">");
            out.extend_from_slice(&author);
            out.extend_from_slice(b"</a>");
            out
        } else if author.is_empty() {
            b"Anonymous".to_vec()
        } else {
            author.clone()
        };
        data.push((
            "author",
            assoc(vec![
                ("raw", text(&author)),
                ("rendered", text(&author_rendered)),
            ]),
        ));
    }
    if includes_rich("author_uri") {
        let rendered_uri = esc_url(ctx, &author_uri)?;
        data.push((
            "author_uri",
            assoc(vec![
                ("raw", text(&author_uri)),
                ("rendered", text(&rendered_uri)),
            ]),
        ));
    }
    if includes_rich("description") {
        let description = header(ctx, theme, "Description")?;
        let texturized = wprs_formatting::texturize::wptexturize(ctx, &description)
            .map_err(|e| RestError::Unsupported(e.to_string()))?;
        data.push((
            "description",
            assoc(vec![
                ("raw", text(&description)),
                ("rendered", text(&texturized)),
            ]),
        ));
    }
    if includes_rich("name") {
        let name = header(ctx, theme, "Name")?;
        let name_rendered = if name.is_empty() || name == b"0" {
            theme.stylesheet.as_bytes().to_vec()
        } else {
            name.clone()
        };
        data.push((
            "name",
            assoc(vec![
                ("raw", text(&name)),
                ("rendered", text(&name_rendered)),
            ]),
        ));
    }
    if includes_rich("tags") {
        let tags = translate_tags(tags(theme)?, admin);
        data.push((
            "tags",
            assoc(vec![
                (
                    "raw",
                    list(tags.iter().map(|t| text(t.as_bytes())).collect()),
                ),
                ("rendered", text(tags.join(", ").as_bytes())),
            ]),
        ));
    }
    if includes_rich("theme_uri") {
        let theme_uri = header(ctx, theme, "ThemeURI")?;
        let theme_uri_rendered = esc_url(ctx, &theme_uri)?;
        data.push((
            "theme_uri",
            assoc(vec![
                ("raw", text(&theme_uri)),
                ("rendered", text(&theme_uri_rendered)),
            ]),
        ));
    }
    data.push(("status", text(theme_status(active))));
    if active && includes("theme_supports") {
        let supports = match theme.bundled {
            Some(bundled) => theme_supports(bundled),
            None => classic_theme_supports(ctx)?,
        };
        if let Value::Array(fields) = &supports
            && fields.iter().any(|(key, _)| {
                let Key::String(key) = key else { return false };
                includes(&format!("theme_supports.{}", String::from_utf8_lossy(key)))
            })
        {
            data.push(("theme_supports", supports));
        }
    }
    data.push(("is_block_theme", Value::Bool(theme.bundled.is_some())));
    if includes("stylesheet_uri") {
        let uri = theme_dir_uri(
            ctx,
            theme.stylesheet,
            active.then_some("stylesheet_directory_uri"),
        )?;
        data.push(("stylesheet_uri", text(&uri)));
    }
    if includes("template_uri") {
        let uri = theme_dir_uri(
            ctx,
            theme.stylesheet,
            active.then_some("template_directory_uri"),
        )?;
        data.push(("template_uri", text(&uri)));
    }
    if active && includes("default_template_types") {
        require_unhooked(ctx, "default_template_types")?;
        data.push(("default_template_types", default_template_types()));
    }
    if active && includes("default_template_part_areas") {
        require_unhooked(ctx, "default_wp_template_part_areas")?;
        data.push(("default_template_part_areas", template_part_areas()));
    }
    let mut response = RestResponse::new(assoc(data));
    if !crate::params::includes_links(&q.raw)? {
        return Ok(response);
    }
    let mut links = Links::new();
    let self_href = rest_url(ctx, format!("wp/v2/themes/{}", theme.stylesheet).as_bytes())?;
    add_link(&mut links, "self", self_href, Vec::new());
    let collection = rest_url(ctx, b"wp/v2/themes")?;
    add_link(&mut links, "collection", collection, Vec::new());
    let id = if active {
        crate::global_styles::get_or_create_user_global_styles_post_id(ctx)?
    } else {
        crate::global_styles::user_global_styles_post_id(ctx, theme.stylesheet)?
    };
    if let Some(id) = id {
        let href = rest_url(ctx, format!("wp/v2/global-styles/{id}").as_bytes())?;
        add_link(
            &mut links,
            "https://api.w.org/user-global-styles",
            href,
            Vec::new(),
        );
    }
    if active && theme.bundled.is_some() {
        let export = rest_url(ctx, b"wp-block-editor/v1/export")?;
        let allow = if can(ctx, b"export", &[])? {
            list(vec![text(b"GET")])
        } else {
            list(Vec::new())
        };
        add_link(
            &mut links,
            "https://api.w.org/export-theme",
            export,
            vec![("targetHints".into(), assoc(vec![("allow", allow)]))],
        );
    }
    response.links = links;
    Ok(response)
}

fn theme_status(active: bool) -> &'static [u8] {
    if active { b"active" } else { b"inactive" }
}

/// WP_REST_Themes_Controller::get_item.
fn get_item<C: RestContext>(ctx: &mut C, call: &crate::handlers::Call<'_>) -> Outcome {
    let active = current(ctx)?;
    let stylesheet = requested_stylesheet(call.query, call.matched);
    let is_active = is_current(&stylesheet, active.stylesheet);
    let theme = if is_active {
        Some(active)
    } else {
        installed(ctx)?
            .into_iter()
            .find(|theme| theme.stylesheet.as_bytes() == stylesheet)
    };
    let Some(theme) = theme else {
        return Ok(Err(RestErrorResponse {
            code: "rest_theme_not_found",
            message: "Theme not found.",
            status: 404,
        }));
    };
    let admin = ctx.is_admin();
    Ok(Ok(prepare(ctx, theme, call.query, is_active, admin)?))
}

/// WP_REST_Themes_Controller::get_items.
pub(crate) fn get_items<C: RestContext>(
    ctx: &mut C,
    q: &crate::params::Query,
    admin: bool,
) -> Outcome {
    require_unhooked(ctx, "rest_themes_collection_params")?;
    let current = current(ctx)?;
    let statuses = status(q);
    let mut items = Vec::new();
    if statuses.is_some_and(|s| s.len() == 1 && s[0] == b"active") {
        let response = prepare(ctx, current, q, true, admin)?;
        items.push(for_collection(ctx, response)?);
    } else {
        require_unhooked(ctx, "wp_cache_themes_persistently")?;
        let mut themes = installed(ctx)?;
        // search_theme_directories() orders by the relative style.css path.
        themes.sort_by_key(|theme| format!("{}/style.css", theme.stylesheet));
        wprs_theme::theme_info::cache_theme_roots(
            ctx,
            themes.iter().map(|theme| theme.stylesheet),
        )?;
        for theme in themes {
            let active = theme.stylesheet == current.stylesheet;
            if statuses.is_some_and(|statuses| !statuses.iter().any(|s| s == theme_status(active)))
            {
                continue;
            }
            let response = prepare(ctx, theme, q, active, admin)?;
            items.push(for_collection(ctx, response)?);
        }
    }
    let total = items.len();
    let mut response = RestResponse::new(list(items));
    response.header("X-WP-Total", total.to_string(), true);
    response.header("X-WP-TotalPages", "1".into(), true);
    Ok(Ok(response))
}

/// This module's REST handlers (see `crate::handlers`).
pub(crate) fn handlers<C: RestContext>() -> Vec<crate::handlers::Handler<C>> {
    use crate::handlers::{Handler, READABLE};
    vec![
        Handler::new(COLLECTION, READABLE, |ctx, c| {
            let admin = ctx.is_admin();
            get_items(ctx, c.query, admin)
        }),
        Handler::new(ITEM, READABLE, get_item),
    ]
}

// ---------------------------------------------------------------------------
// Direct WP_REST_Themes_Controller API surface (methods & hooks)
// ---------------------------------------------------------------------------

/// `WP_REST_Themes_Controller` (`wp-includes/rest-api/endpoints/class-wp-rest-themes-controller.php`).
pub struct WpRestThemesController {
    pub namespace: &'static str,
    pub rest_base: &'static str,
    schema: Option<wprs_php::PhpArray>,
}

impl Default for WpRestThemesController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestThemesController {
    /// `WP_REST_Themes_Controller::PATTERN`.
    pub const PATTERN: &'static str = r#"[^\/:<>\*\?"\|]+(?:\/[^\/:<>\*\?"\|]+)?"#;

    /// `WP_REST_Themes_Controller::__construct()`.
    pub fn new() -> Self {
        Self {
            namespace: "wp/v2",
            rest_base: "themes",
            schema: None,
        }
    }

    /// `WP_REST_Themes_Controller::register_routes()`.
    ///
    /// Returns the registered route patterns and their method/arg descriptors.
    pub fn register_routes<C: RestContext>(&self, ctx: &mut C) -> wprs_php::PhpArray {
        let mut routes = wprs_php::PhpArray::new();
        let col_route = format!("/{}/{}", self.namespace, self.rest_base);
        let item_route = format!(
            "/{}/{}/(?P<stylesheet>{})",
            self.namespace,
            self.rest_base,
            Self::PATTERN
        );

        let col_args = self.get_collection_params(ctx);
        let mut col_entry = wprs_php::PhpArray::new();
        col_entry.insert(Key::from_bytes(b"methods".to_vec()), text(b"GET"));
        col_entry.insert(Key::from_bytes(b"args".to_vec()), Value::Array(col_args));
        routes.insert(
            Key::from_bytes(col_route.into_bytes()),
            Value::Array(col_entry),
        );

        let mut stylesheet_arg = wprs_php::PhpArray::new();
        stylesheet_arg.insert(
            Key::from_bytes(b"description".to_vec()),
            text(b"The theme's stylesheet. This uniquely identifies the theme."),
        );
        stylesheet_arg.insert(Key::from_bytes(b"type".to_vec()), text(b"string"));
        let mut item_args = wprs_php::PhpArray::new();
        item_args.insert(
            Key::from_bytes(b"stylesheet".to_vec()),
            Value::Array(stylesheet_arg),
        );
        let mut item_entry = wprs_php::PhpArray::new();
        item_entry.insert(Key::from_bytes(b"methods".to_vec()), text(b"GET"));
        item_entry.insert(Key::from_bytes(b"args".to_vec()), Value::Array(item_args));
        routes.insert(
            Key::from_bytes(item_route.into_bytes()),
            Value::Array(item_entry),
        );

        routes
    }

    /// `WP_REST_Themes_Controller::_sanitize_stylesheet_callback( $stylesheet )`.
    pub fn sanitize_stylesheet_callback(stylesheet: &[u8]) -> Vec<u8> {
        wprs_php::functions::urldecode(stylesheet)
    }

    /// `WP_REST_Themes_Controller::is_same_theme( $theme_a, $theme_b )`.
    pub fn is_same_theme(&self, stylesheet_a: &[u8], stylesheet_b: &[u8]) -> bool {
        stylesheet_a == stylesheet_b
    }

    /// `WP_REST_Themes_Controller::check_read_active_theme_permission()`.
    pub fn check_read_active_theme_permission<C: RestContext>(
        &self,
        ctx: &mut C,
    ) -> Result<Result<(), (&'static str, &'static str, u16)>, RestError> {
        Ok(read_active_permission(ctx)?.map_err(|e| (e.code, e.message, e.status)))
    }

    /// `WP_REST_Themes_Controller::get_items_permissions_check( $request )`.
    pub fn get_items_permissions_check<C: RestContext>(
        &self,
        ctx: &mut C,
        status_param: Option<&[Vec<u8>]>,
    ) -> Result<Result<(), (&'static str, &'static str, u16)>, RestError> {
        if can(ctx, b"switch_themes", &[])? || can(ctx, b"manage_network_themes", &[])? {
            return Ok(Ok(()));
        }
        let registered = self.get_collection_params(ctx);
        if registered
            .get(&Key::from_bytes(b"status".to_vec()))
            .is_some()
            && status_param.is_some_and(|s| s.len() == 1 && s[0] == b"active")
        {
            return self.check_read_active_theme_permission(ctx);
        }
        Ok(Err((
            "rest_cannot_view_themes",
            "Sorry, you are not allowed to view themes.",
            crate::auth_required_code(ctx),
        )))
    }

    /// `WP_REST_Themes_Controller::get_collection_params()`.
    ///
    /// Dispatches the `rest_themes_collection_params` filter.
    pub fn get_collection_params<C: RestContext>(&self, ctx: &mut C) -> wprs_php::PhpArray {
        let mut enum_arr = wprs_php::PhpArray::new();
        enum_arr.insert(Key::Int(0), text(b"active"));
        enum_arr.insert(Key::Int(1), text(b"inactive"));

        let mut items = wprs_php::PhpArray::new();
        items.insert(Key::from_bytes(b"enum".to_vec()), Value::Array(enum_arr));
        items.insert(Key::from_bytes(b"type".to_vec()), text(b"string"));

        let mut status = wprs_php::PhpArray::new();
        status.insert(
            Key::from_bytes(b"description".to_vec()),
            text(b"Limit result set to themes assigned one or more statuses."),
        );
        status.insert(Key::from_bytes(b"type".to_vec()), text(b"array"));
        status.insert(Key::from_bytes(b"items".to_vec()), Value::Array(items));

        let mut query_params = wprs_php::PhpArray::new();
        query_params.insert(Key::from_bytes(b"status".to_vec()), Value::Array(status));

        match wprs_hooks::apply_filters(
            ctx,
            "rest_themes_collection_params",
            Value::Array(query_params),
            &[],
        ) {
            Value::Array(a) => a,
            _ => wprs_php::PhpArray::new(),
        }
    }

    /// `WP_REST_Themes_Controller::prepare_theme_support( $support, $args, $feature, $request )`.
    pub fn prepare_theme_support(
        &self,
        support: Value,
        args: &wprs_php::PhpArray,
        _feature: &str,
    ) -> Value {
        let schema = args
            .get(&Key::from_bytes(b"show_in_rest".to_vec()))
            .and_then(|v| match v {
                Value::Array(m) => m.get(&Key::from_bytes(b"schema".to_vec())),
                _ => None,
            });
        let schema_type = schema
            .and_then(|v| match v {
                Value::Array(m) => m.get(&Key::from_bytes(b"type".to_vec())),
                _ => None,
            })
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();

        if schema_type == "boolean" {
            return Value::Bool(true);
        }

        let variadic = args
            .get(&Key::from_bytes(b"variadic".to_vec()))
            .is_some_and(Value::to_bool);
        let unwrapped = if let Value::Array(arr) = &support
            && !variadic
        {
            arr.get(&Key::Int(0)).cloned().unwrap_or(Value::Null)
        } else {
            support
        };

        match schema_type.as_str() {
            "string" => Value::String(unwrapped.to_string_bytes()),
            "integer" => Value::Int(unwrapped.to_int()),
            "number" => Value::Float(unwrapped.to_float()),
            _ => unwrapped,
        }
    }

    /// `WP_REST_Themes_Controller::get_item_schema()`.
    pub fn get_item_schema(&mut self) -> wprs_php::PhpArray {
        if let Some(cached) = &self.schema {
            return cached.clone();
        }
        let mk_str_prop = |desc: &str, fmt: Option<&str>| -> Value {
            let mut m = wprs_php::PhpArray::new();
            m.insert(
                Key::from_bytes(b"description".to_vec()),
                text(desc.as_bytes()),
            );
            m.insert(Key::from_bytes(b"type".to_vec()), text(b"string"));
            if let Some(f) = fmt {
                m.insert(Key::from_bytes(b"format".to_vec()), text(f.as_bytes()));
            }
            m.insert(Key::from_bytes(b"readonly".to_vec()), Value::Bool(true));
            Value::Array(m)
        };
        let mk_rich_prop =
            |desc: &str, raw_desc: &str, rend_desc: &str, fmt: Option<&str>| -> Value {
                let mut raw = wprs_php::PhpArray::new();
                raw.insert(
                    Key::from_bytes(b"description".to_vec()),
                    text(raw_desc.as_bytes()),
                );
                raw.insert(Key::from_bytes(b"type".to_vec()), text(b"string"));
                if let Some(f) = fmt {
                    raw.insert(Key::from_bytes(b"format".to_vec()), text(f.as_bytes()));
                }
                let mut rendered = wprs_php::PhpArray::new();
                rendered.insert(
                    Key::from_bytes(b"description".to_vec()),
                    text(rend_desc.as_bytes()),
                );
                rendered.insert(Key::from_bytes(b"type".to_vec()), text(b"string"));
                if let Some(f) = fmt {
                    rendered.insert(Key::from_bytes(b"format".to_vec()), text(f.as_bytes()));
                }
                let mut sub = wprs_php::PhpArray::new();
                sub.insert(Key::from_bytes(b"raw".to_vec()), Value::Array(raw));
                sub.insert(
                    Key::from_bytes(b"rendered".to_vec()),
                    Value::Array(rendered),
                );
                let mut m = wprs_php::PhpArray::new();
                m.insert(
                    Key::from_bytes(b"description".to_vec()),
                    text(desc.as_bytes()),
                );
                m.insert(Key::from_bytes(b"type".to_vec()), text(b"object"));
                m.insert(Key::from_bytes(b"readonly".to_vec()), Value::Bool(true));
                m.insert(Key::from_bytes(b"properties".to_vec()), Value::Array(sub));
                Value::Array(m)
            };

        let mut props = wprs_php::PhpArray::new();
        props.insert(
            Key::from_bytes(b"stylesheet".to_vec()),
            mk_str_prop(
                "The theme's stylesheet. This uniquely identifies the theme.",
                None,
            ),
        );
        props.insert(
            Key::from_bytes(b"stylesheet_uri".to_vec()),
            mk_str_prop("The uri for the theme's stylesheet directory.", Some("uri")),
        );
        props.insert(
            Key::from_bytes(b"template".to_vec()),
            mk_str_prop(
                "The theme's template. If this is a child theme, this refers to the parent theme, otherwise this is the same as the theme's stylesheet.",
                None,
            ),
        );
        props.insert(
            Key::from_bytes(b"template_uri".to_vec()),
            mk_str_prop(
                "The uri for the theme's template directory. If this is a child theme, this refers to the parent theme, otherwise this is the same as the theme's stylesheet directory.",
                Some("uri"),
            ),
        );
        props.insert(
            Key::from_bytes(b"author".to_vec()),
            mk_rich_prop(
                "The theme author.",
                "The theme author's name, as found in the theme header.",
                "HTML for the theme author, transformed for display.",
                None,
            ),
        );
        props.insert(
            Key::from_bytes(b"author_uri".to_vec()),
            mk_rich_prop(
                "The website of the theme author.",
                "The website of the theme author, as found in the theme header.",
                "The website of the theme author, transformed for display.",
                Some("uri"),
            ),
        );
        props.insert(
            Key::from_bytes(b"description".to_vec()),
            mk_rich_prop(
                "A description of the theme.",
                "The theme description, as found in the theme header.",
                "The theme description, transformed for display.",
                None,
            ),
        );
        let mut is_block = wprs_php::PhpArray::new();
        is_block.insert(
            Key::from_bytes(b"description".to_vec()),
            text(b"Whether the theme is a block-based theme."),
        );
        is_block.insert(Key::from_bytes(b"type".to_vec()), text(b"boolean"));
        is_block.insert(Key::from_bytes(b"readonly".to_vec()), Value::Bool(true));
        props.insert(
            Key::from_bytes(b"is_block_theme".to_vec()),
            Value::Array(is_block),
        );
        props.insert(
            Key::from_bytes(b"name".to_vec()),
            mk_rich_prop(
                "The name of the theme.",
                "The theme name, as found in the theme header.",
                "The theme name, transformed for display.",
                None,
            ),
        );
        props.insert(
            Key::from_bytes(b"requires_php".to_vec()),
            mk_str_prop(
                "The minimum PHP version required for the theme to work.",
                None,
            ),
        );
        props.insert(
            Key::from_bytes(b"requires_wp".to_vec()),
            mk_str_prop(
                "The minimum WordPress version required for the theme to work.",
                None,
            ),
        );
        props.insert(
            Key::from_bytes(b"screenshot".to_vec()),
            mk_str_prop("The theme's screenshot URL.", Some("uri")),
        );
        let mut tags_raw_items = wprs_php::PhpArray::new();
        tags_raw_items.insert(Key::from_bytes(b"type".to_vec()), text(b"string"));
        let mut tags_raw = wprs_php::PhpArray::new();
        tags_raw.insert(
            Key::from_bytes(b"description".to_vec()),
            text(b"The theme tags, as found in the theme header."),
        );
        tags_raw.insert(Key::from_bytes(b"type".to_vec()), text(b"array"));
        tags_raw.insert(
            Key::from_bytes(b"items".to_vec()),
            Value::Array(tags_raw_items),
        );
        let mut tags_rend = wprs_php::PhpArray::new();
        tags_rend.insert(
            Key::from_bytes(b"description".to_vec()),
            text(b"The theme tags, transformed for display."),
        );
        tags_rend.insert(Key::from_bytes(b"type".to_vec()), text(b"string"));
        let mut tags_sub = wprs_php::PhpArray::new();
        tags_sub.insert(Key::from_bytes(b"raw".to_vec()), Value::Array(tags_raw));
        tags_sub.insert(
            Key::from_bytes(b"rendered".to_vec()),
            Value::Array(tags_rend),
        );
        let mut tags_prop = wprs_php::PhpArray::new();
        tags_prop.insert(
            Key::from_bytes(b"description".to_vec()),
            text(b"Tags indicating styles and features of the theme."),
        );
        tags_prop.insert(Key::from_bytes(b"type".to_vec()), text(b"object"));
        tags_prop.insert(Key::from_bytes(b"readonly".to_vec()), Value::Bool(true));
        tags_prop.insert(
            Key::from_bytes(b"properties".to_vec()),
            Value::Array(tags_sub),
        );
        props.insert(Key::from_bytes(b"tags".to_vec()), Value::Array(tags_prop));
        props.insert(
            Key::from_bytes(b"textdomain".to_vec()),
            mk_str_prop("The theme's text domain.", None),
        );
        let mut ts_prop = wprs_php::PhpArray::new();
        ts_prop.insert(
            Key::from_bytes(b"description".to_vec()),
            text(b"Features supported by this theme."),
        );
        ts_prop.insert(Key::from_bytes(b"type".to_vec()), text(b"object"));
        ts_prop.insert(Key::from_bytes(b"readonly".to_vec()), Value::Bool(true));
        ts_prop.insert(
            Key::from_bytes(b"properties".to_vec()),
            Value::Array(wprs_php::PhpArray::new()),
        );
        props.insert(
            Key::from_bytes(b"theme_supports".to_vec()),
            Value::Array(ts_prop),
        );
        props.insert(
            Key::from_bytes(b"theme_uri".to_vec()),
            mk_rich_prop(
                "The URI of the theme's webpage.",
                "The URI of the theme's webpage, as found in the theme header.",
                "The URI of the theme's webpage, transformed for display.",
                Some("uri"),
            ),
        );
        props.insert(
            Key::from_bytes(b"version".to_vec()),
            mk_str_prop("The theme's current version.", None),
        );
        let mut status_enum = wprs_php::PhpArray::new();
        status_enum.insert(Key::Int(0), text(b"inactive"));
        status_enum.insert(Key::Int(1), text(b"active"));
        let mut status_prop = wprs_php::PhpArray::new();
        status_prop.insert(
            Key::from_bytes(b"description".to_vec()),
            text(b"A named status for the theme."),
        );
        status_prop.insert(Key::from_bytes(b"type".to_vec()), text(b"string"));
        status_prop.insert(Key::from_bytes(b"enum".to_vec()), Value::Array(status_enum));
        props.insert(
            Key::from_bytes(b"status".to_vec()),
            Value::Array(status_prop),
        );

        let mk_array_of_obj = |desc: &str, fields: &[&str]| -> Value {
            let mut item_props = wprs_php::PhpArray::new();
            for f in fields {
                let mut fdef = wprs_php::PhpArray::new();
                fdef.insert(Key::from_bytes(b"type".to_vec()), text(b"string"));
                item_props.insert(Key::from_bytes(f.as_bytes().to_vec()), Value::Array(fdef));
            }
            let mut items = wprs_php::PhpArray::new();
            items.insert(Key::from_bytes(b"type".to_vec()), text(b"object"));
            items.insert(
                Key::from_bytes(b"properties".to_vec()),
                Value::Array(item_props),
            );
            let mut prop = wprs_php::PhpArray::new();
            prop.insert(
                Key::from_bytes(b"description".to_vec()),
                text(desc.as_bytes()),
            );
            prop.insert(Key::from_bytes(b"type".to_vec()), text(b"array"));
            prop.insert(Key::from_bytes(b"readonly".to_vec()), Value::Bool(true));
            prop.insert(Key::from_bytes(b"items".to_vec()), Value::Array(items));
            Value::Array(prop)
        };
        props.insert(
            Key::from_bytes(b"default_template_types".to_vec()),
            mk_array_of_obj(
                "A list of default template types.",
                &["slug", "title", "description"],
            ),
        );
        props.insert(
            Key::from_bytes(b"default_template_part_areas".to_vec()),
            mk_array_of_obj(
                "A list of allowed area values for template parts.",
                &["area", "label", "description", "icon", "area_tag"],
            ),
        );

        let mut schema = wprs_php::PhpArray::new();
        schema.insert(
            Key::from_bytes(b"$schema".to_vec()),
            text(b"http://json-schema.org/draft-04/schema#"),
        );
        schema.insert(Key::from_bytes(b"title".to_vec()), text(b"theme"));
        schema.insert(Key::from_bytes(b"type".to_vec()), text(b"object"));
        schema.insert(Key::from_bytes(b"properties".to_vec()), Value::Array(props));
        self.schema = Some(schema.clone());
        schema
    }

    /// `WP_REST_Themes_Controller::sanitize_theme_status( $statuses, $request, $parameter )`.
    pub fn sanitize_theme_status(&self, statuses: &Value) -> Result<Vec<String>, &'static str> {
        let raw_items: Vec<String> = match statuses {
            Value::String(b) => String::from_utf8_lossy(b)
                .split(|c: char| c == ',' || c.is_ascii_whitespace())
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect(),
            Value::Array(a) => a
                .iter()
                .map(|(_, v)| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .filter(|s| !s.is_empty())
                .collect(),
            _ => Vec::new(),
        };
        let mut unique = Vec::new();
        for s in raw_items {
            let slug = s.trim().to_ascii_lowercase();
            if slug.is_empty() {
                continue;
            }
            if slug != "active" && slug != "inactive" {
                return Err("rest_not_in_enum");
            }
            if !unique.contains(&slug) {
                unique.push(slug);
            }
        }
        Ok(unique)
    }

    /// Dispatches the `rest_prepare_theme` filter on a prepared response value.
    pub fn apply_rest_prepare_theme<C: RestContext>(
        &self,
        ctx: &mut C,
        response: Value,
        theme: Value,
        request: Value,
    ) -> Value {
        wprs_hooks::apply_filters(ctx, "rest_prepare_theme", response, &[theme, request])
    }
}

/// The permission_callback of each endpoint.
pub(crate) fn permissions<C: RestContext>() -> Vec<crate::handlers::Permission<C>> {
    use crate::handlers::{Permission, READABLE};
    vec![
        Permission::new(COLLECTION, READABLE, |ctx, c| {
            items_permission(ctx, c.query)
        }),
        Permission::new(ITEM, READABLE, |ctx, c| {
            item_permission(ctx, c.query, c.matched)
        }),
    ]
}
