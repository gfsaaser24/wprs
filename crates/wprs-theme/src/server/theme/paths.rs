//! wp-includes/theme.php: the stylesheet and template paths and URLs.
//!
//! One theme directory is registered (`WP_CONTENT_DIR/themes`), so
//! `$wp_theme_directories` has a single entry and theme roots are always
//! `/themes`. File paths are notional: ABSPATH is `/`, as for template hooks.
use crate::Ctx;
use crate::login::{content_url, filter, option_bytes};
use wprs_php::Value;

type Result<T> = std::result::Result<T, String>;

const CONTENT_DIR: &[u8] = b"/wp-content";

fn rawurlencode_slashes(name: &[u8]) -> Vec<u8> {
    let encoded = wprs_formatting::query_arg::rawurlencode(name);
    String::from_utf8_lossy(&encoded)
        .replace("%2F", "/")
        .into_bytes()
}

/// get_stylesheet()
pub(crate) fn get_stylesheet(ctx: &mut Ctx) -> Result<Vec<u8>> {
    let stored = option_bytes(ctx, "stylesheet")?;
    filter(ctx, "stylesheet", &stored, &[])
}

/// get_template()
pub(crate) fn get_template(ctx: &mut Ctx) -> Result<Vec<u8>> {
    let stored = option_bytes(ctx, "template")?;
    filter(ctx, "template", &stored, &[])
}

/// get_theme_roots(): a single registered directory gives '/themes'.
pub(crate) fn get_theme_roots(_ctx: &mut Ctx) -> Result<Vec<u8>> {
    Ok(b"/themes".to_vec())
}

/// get_raw_theme_root( $stylesheet_or_template, $skip_cache ): with one theme
/// directory the root is always '/themes'.
pub(crate) fn get_raw_theme_root(
    ctx: &mut Ctx,
    _name: &[u8],
    _skip_cache: bool,
) -> Result<Vec<u8>> {
    get_theme_roots(ctx)
}

/// get_theme_root( $stylesheet_or_template )
pub(crate) fn get_theme_root(ctx: &mut Ctx, name: &[u8]) -> Result<Vec<u8>> {
    // A raw root of '/themes' is not one of the registered (absolute)
    // directories, so it is appended to WP_CONTENT_DIR; either way the
    // result is WP_CONTENT_DIR/themes.
    let root = [CONTENT_DIR, b"/themes"].concat();
    let _ = name;
    filter(ctx, "theme_root", &root, &[])
}

/// get_theme_root_uri( $stylesheet_or_template, $theme_root )
pub(crate) fn get_theme_root_uri(ctx: &mut Ctx, name: &[u8], theme_root: &[u8]) -> Result<Vec<u8>> {
    theme_root_uri(ctx, name, theme_root, false)
}

/// get_theme_root_uri() where `theme_root` may be the registered directory
/// (`WP_CONTENT_DIR/themes`, as WP_Theme passes it): that root is one of
/// `$wp_theme_directories` and maps to content_url( '/themes' ).
pub(crate) fn theme_root_uri(
    ctx: &mut Ctx,
    name: &[u8],
    theme_root: &[u8],
    root_is_registered: bool,
) -> Result<Vec<u8>> {
    // PHP truthiness: '' and '0' are falsy.
    let truthy = |v: &[u8]| !v.is_empty() && v != b"0";
    let root = if truthy(name) && !truthy(theme_root) {
        get_raw_theme_root(ctx, name, false)?
    } else {
        theme_root.to_vec()
    };
    let uri = if truthy(name) && truthy(&root) {
        if root_is_registered && root == [CONTENT_DIR, b"/themes"].concat() {
            content_url(ctx, "/themes")?
        } else {
            content_url(ctx, &String::from_utf8_lossy(&root))?
        }
    } else {
        content_url(ctx, "themes")?
    };
    let siteurl = option_bytes(ctx, "siteurl")?;
    filter(
        ctx,
        "theme_root_uri",
        &uri,
        &[Value::String(siteurl), Value::String(name.to_vec())],
    )
}

fn directory(ctx: &mut Ctx, name: Vec<u8>, hook: &str) -> Result<Vec<u8>> {
    let root = get_theme_root(ctx, &name)?;
    let dir = [root.as_slice(), b"/", name.as_slice()].concat();
    filter(ctx, hook, &dir, &[Value::String(name), Value::String(root)])
}

fn directory_uri(ctx: &mut Ctx, name: Vec<u8>, hook: &str) -> Result<Vec<u8>> {
    let name = rawurlencode_slashes(&name);
    let root_uri = get_theme_root_uri(ctx, &name, b"")?;
    let uri = [root_uri.as_slice(), b"/", name.as_slice()].concat();
    filter(
        ctx,
        hook,
        &uri,
        &[Value::String(name), Value::String(root_uri)],
    )
}

/// get_stylesheet_directory()
pub(crate) fn get_stylesheet_directory(ctx: &mut Ctx) -> Result<Vec<u8>> {
    let name = get_stylesheet(ctx)?;
    directory(ctx, name, "stylesheet_directory")
}

/// get_template_directory()
pub(crate) fn get_template_directory(ctx: &mut Ctx) -> Result<Vec<u8>> {
    let name = get_template(ctx)?;
    directory(ctx, name, "template_directory")
}

/// get_stylesheet_directory_uri()
pub(crate) fn get_stylesheet_directory_uri(ctx: &mut Ctx) -> Result<Vec<u8>> {
    let name = get_stylesheet(ctx)?;
    directory_uri(ctx, name, "stylesheet_directory_uri")
}

/// get_template_directory_uri()
pub(crate) fn get_template_directory_uri(ctx: &mut Ctx) -> Result<Vec<u8>> {
    let name = get_template(ctx)?;
    directory_uri(ctx, name, "template_directory_uri")
}

/// get_stylesheet_uri()
pub(crate) fn get_stylesheet_uri(ctx: &mut Ctx) -> Result<Vec<u8>> {
    let dir_uri = get_stylesheet_directory_uri(ctx)?;
    let uri = [dir_uri.as_slice(), b"/style.css"].concat();
    filter(ctx, "stylesheet_uri", &uri, &[Value::String(dir_uri)])
}

/// Whether `file` exists in the theme directory of `stylesheet`: compiled
/// classic themes list their files, bundled block themes ship no locale
/// stylesheets, and any other name is not installed.
fn theme_has_file(ctx: &mut Ctx, stylesheet: &str, file: &str) -> bool {
    use wprs_theme::ThemeContext;
    ctx.classic_themes()
        .iter()
        .find(|theme| theme.stylesheet() == stylesheet)
        .is_some_and(|theme| theme.files().contains(&file))
}

/// get_locale_stylesheet_uri(): resolves `{locale}.css` then `{text_direction}.css`.
pub(crate) fn get_locale_stylesheet_uri(ctx: &mut Ctx) -> Result<Vec<u8>> {
    let dir_uri = get_stylesheet_directory_uri(ctx)?;
    let _dir = get_stylesheet_directory(ctx)?;
    let loaded = wprs_feeds::i18n::loaded_locale(ctx).map_err(|e| e.to_string())?;
    let locale_css = format!("{}.css", loaded.locale);
    let dir_css = if loaded.wp_locale.is_rtl() {
        "rtl.css"
    } else {
        "ltr.css"
    };
    let stylesheet = String::from_utf8_lossy(&get_stylesheet(ctx)?).into_owned();
    let uri = if theme_has_file(ctx, &stylesheet, &locale_css) {
        [dir_uri.as_slice(), b"/", locale_css.as_bytes()].concat()
    } else if theme_has_file(ctx, &stylesheet, dir_css) {
        [dir_uri.as_slice(), b"/", dir_css.as_bytes()].concat()
    } else {
        Vec::new()
    };
    filter(
        ctx,
        "locale_stylesheet_uri",
        &uri,
        &[Value::String(dir_uri)],
    )
}

/// locale_stylesheet(): the markup it prints.
pub(crate) fn locale_stylesheet(ctx: &mut Ctx) -> Result<Vec<u8>> {
    let uri = get_locale_stylesheet_uri(ctx)?;
    if uri.is_empty() || uri == b"0" {
        return Ok(Vec::new());
    }
    Ok([
        b"<link rel=\"stylesheet\" href=\"".as_slice(),
        &uri,
        b"\" media=\"screen\" />",
    ]
    .concat())
}

/// is_child_theme(): `$wp_stylesheet_path !== $wp_template_path`, both set from
/// get_stylesheet_directory() and get_template_directory().
pub(crate) fn is_child_theme(ctx: &mut Ctx) -> Result<bool> {
    Ok(get_stylesheet_directory(ctx)? != get_template_directory(ctx)?)
}

// --- Theme mods and the header/background getters ---------------------------

use wprs_php::PhpArray;
use wprs_theme::classic::{mods, supports};

fn theme_err(e: wprs_theme::ThemeError) -> String {
    e.to_string()
}

/// get_theme_mods()
pub(crate) fn get_theme_mods(ctx: &mut Ctx) -> Result<PhpArray> {
    mods::get_theme_mods(ctx).map_err(theme_err)
}

/// A PHP `sprintf( $format, $template_uri, $stylesheet_uri )` for formats that
/// only use `%s`, `%N$s` and `%%`.
pub(crate) fn sprintf_uris(format: &[u8], args: &[Vec<u8>; 2]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut next = 0;
    let mut i = 0;
    while i < format.len() {
        if format[i] != b'%' {
            out.push(format[i]);
            i += 1;
            continue;
        }
        i += 1;
        match format.get(i) {
            Some(b'%') => {
                out.push(b'%');
                i += 1;
            }
            Some(b's') => {
                out.extend_from_slice(args.get(next).ok_or("ArgumentCountError")?);
                next += 1;
                i += 1;
            }
            Some(d) if d.is_ascii_digit() => {
                let start = i;
                while format.get(i).is_some_and(u8::is_ascii_digit) {
                    i += 1;
                }
                let n: usize = std::str::from_utf8(&format[start..i])
                    .ok()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                if format.get(i) == Some(&b'$') && format.get(i + 1) == Some(&b's') && n >= 1 {
                    out.extend_from_slice(args.get(n - 1).ok_or("ArgumentCountError")?);
                    i += 2;
                } else if format.get(i) == Some(&b's') {
                    // `%5s`: the next argument, padded on the left to the width.
                    let arg = args.get(next).ok_or("ArgumentCountError")?;
                    next += 1;
                    out.extend(std::iter::repeat_n(b' ', n.saturating_sub(arg.len())));
                    out.extend_from_slice(arg);
                    i += 1;
                } else {
                    return Err("sprintf specifier in a theme mod default".into());
                }
            }
            // A trailing lone `%` was already removed by get_theme_mod().
            _ => return Err("sprintf specifier in a theme mod default".into()),
        }
    }
    Ok(out)
}

/// get_theme_mod( $name, $default_value )
pub(crate) fn get_theme_mod(ctx: &mut Ctx, name: &str, default: Value) -> Result<Value> {
    let default = match default {
        Value::String(text) if mods::has_uri_placeholder(&text) => {
            // Only reached for the default: a stored mod is returned as is.
            let stored = get_theme_mods(ctx)?
                .get(&wprs_php::Key::from_bytes(name.as_bytes().to_vec()))
                .is_some_and(|v| *v != Value::Null);
            if stored {
                Value::String(text)
            } else {
                // preg_replace( '#(?<!%)%$#', '', $default )
                let mut text = text;
                if text.last() == Some(&b'%') && (text.len() < 2 || text[text.len() - 2] != b'%') {
                    text.pop();
                }
                let template = get_template_directory_uri(ctx)?;
                let stylesheet = get_stylesheet_directory_uri(ctx)?;
                Value::String(sprintf_uris(&text, &[template, stylesheet])?)
            }
        }
        other => other,
    };
    mods::get_theme_mod(ctx, name, default).map_err(theme_err)
}

/// set_theme_mod( $name, $value )
pub(crate) fn set_theme_mod(ctx: &mut Ctx, name: &str, value: Value) -> Result<bool> {
    mods::set_theme_mod(ctx, name, value).map_err(theme_err)
}

/// remove_theme_mod( $name )
pub(crate) fn remove_theme_mod(ctx: &mut Ctx, name: &str) -> Result<()> {
    mods::remove_theme_mod(ctx, name).map_err(theme_err)
}

/// remove_theme_mods()
pub(crate) fn remove_theme_mods(ctx: &mut Ctx) -> Result<()> {
    mods::remove_theme_mods(ctx).map_err(theme_err)
}

fn support(ctx: &mut Ctx, feature: &str, arg: &str) -> Value {
    supports::get_theme_support(ctx, feature, &[Value::String(arg.as_bytes().to_vec())])
}

/// get_header_textcolor()
pub(crate) fn get_header_textcolor(ctx: &mut Ctx) -> Result<Value> {
    let default = support(ctx, "custom-header", "default-text-color");
    get_theme_mod(ctx, "header_textcolor", default)
}

/// display_header_text()
pub(crate) fn display_header_text(ctx: &mut Ctx) -> Result<bool> {
    let header_text = [Value::String(b"header-text".to_vec())];
    if !supports::current_theme_supports(ctx, "custom-header", &header_text).map_err(theme_err)? {
        return Ok(false);
    }
    Ok(get_header_textcolor(ctx)? != Value::String(b"blank".to_vec()))
}

/// get_background_image()
pub(crate) fn get_background_image(ctx: &mut Ctx) -> Result<Value> {
    let default = support(ctx, "custom-background", "default-image");
    get_theme_mod(ctx, "background_image", default)
}

/// get_background_color()
pub(crate) fn get_background_color(ctx: &mut Ctx) -> Result<Value> {
    let default = support(ctx, "custom-background", "default-color");
    get_theme_mod(ctx, "background_color", default)
}

/// echo of a theme mod value: PHP string conversion.
pub(crate) fn echo_value(value: &Value) -> Result<Vec<u8>> {
    match value {
        Value::String(s) => Ok(s.clone()),
        Value::Bool(false) | Value::Null => Ok(Vec::new()),
        Value::Bool(true) => Ok(b"1".to_vec()),
        Value::Int(n) => Ok(n.to_string().into_bytes()),
        _ => Err("echo of a non-scalar theme mod".into()),
    }
}

/// _get_random_header_data() and get_random_header_image() when no default or
/// uploaded headers exist: an empty object, so ''.
pub(crate) fn get_random_header_image(ctx: &mut Ctx) -> Result<Vec<u8>> {
    let header_image_mod = get_theme_mod(ctx, "header_image", Value::String(Vec::new()))?;
    if header_image_mod == Value::String(b"random-uploaded-image".to_vec()) {
        return Err("get_uploaded_header_images()".into());
    }
    Ok(Vec::new())
}

/// is_random_header_image( $type )
pub(crate) fn is_random_header_image(ctx: &mut Ctx, kind: &str) -> Result<bool> {
    let default = support(ctx, "custom-header", "default-image");
    let header_image_mod = get_theme_mod(ctx, "header_image", default)?;
    let empty = !header_image_mod.to_bool();
    let named = |n: &str| header_image_mod == Value::String(n.as_bytes().to_vec());
    if kind == "any" {
        if named("random-default-image")
            || named("random-uploaded-image")
            || (empty && !get_random_header_image(ctx)?.is_empty())
        {
            return Ok(true);
        }
    } else if named(&format!("random-{kind}-image"))
        || (kind == "default" && empty && !get_random_header_image(ctx)?.is_empty())
    {
        return Ok(true);
    }
    Ok(false)
}

/// get_header_image(): `None` is PHP's false.
pub(crate) fn get_header_image(ctx: &mut Ctx) -> Result<Option<Vec<u8>>> {
    let default = support(ctx, "custom-header", "default-image");
    let mut url = get_theme_mod(ctx, "header_image", default)?;
    if url == Value::String(b"remove-header".to_vec()) {
        return Ok(None);
    }
    if is_random_header_image(ctx, "any")? {
        url = Value::String(get_random_header_image(ctx)?);
    }
    let url = wprs_hooks::apply_filters(ctx, "get_header_image", url, &[]);
    let Value::String(url) = url else {
        return Ok(None);
    };
    // trim(): " \n\r\t\v\0"
    let is_trim = |c: &u8| b" \n\r\t\x0b\0".contains(c);
    let start = url.iter().position(|c| !is_trim(c)).unwrap_or(url.len());
    let end = url
        .iter()
        .rposition(|c| !is_trim(c))
        .map_or(start, |p| p + 1);
    let url = crate::login::set_url_scheme(ctx, &url[start..end], None)?;
    Ok(Some(crate::login::sanitize_url(ctx, &url)?))
}

/// has_header_image()
pub(crate) fn has_header_image(ctx: &mut Ctx) -> Result<bool> {
    Ok(get_header_image(ctx)?.is_some_and(|url| !url.is_empty() && url != b"0"))
}

/// header_image(): the markup it prints.
pub(crate) fn header_image(ctx: &mut Ctx) -> Result<Vec<u8>> {
    match get_header_image(ctx)? {
        Some(image) if !image.is_empty() && image != b"0" => crate::login::esc_url(ctx, &image),
        _ => Ok(Vec::new()),
    }
}

/// wp_clean_themes_cache( $clear_update_cache ): the `update_themes`
/// transient, then search_theme_directories( true ), which refreshes the
/// remembered theme roots.
pub(crate) fn wp_clean_themes_cache(ctx: &mut Ctx, clear_update_cache: bool) -> Result<()> {
    if clear_update_cache {
        wprs_options::site_transients::delete(ctx, "update_themes").map_err(|e| e.to_string())?;
    }
    crate::admin::themes::installed(ctx)?;
    Ok(())
}

/// sanitize_html_class( $classname )
fn sanitize_html_class(value: &[u8]) -> Vec<u8> {
    // Remove percent-encoded octets, then keep [A-Za-z0-9_-].
    let mut out = Vec::new();
    let mut i = 0;
    while i < value.len() {
        if value[i] == b'%'
            && value.get(i + 1).is_some_and(u8::is_ascii_hexdigit)
            && value.get(i + 2).is_some_and(u8::is_ascii_hexdigit)
        {
            i += 3;
            continue;
        }
        if value[i].is_ascii_alphanumeric() || value[i] == b'_' || value[i] == b'-' {
            out.push(value[i]);
        }
        i += 1;
    }
    out
}

fn value_text(value: &Value) -> Vec<u8> {
    match value {
        Value::String(s) => s.clone(),
        Value::Null | Value::Bool(false) => Vec::new(),
        other => other.to_string_bytes(),
    }
}

/// _custom_background_cb(): the markup it prints.
pub(crate) fn custom_background_cb(ctx: &mut Ctx) -> Result<Vec<u8>> {
    let image = get_background_image(ctx)?;
    let background = crate::login::set_url_scheme(ctx, &value_text(&image), None)?;
    let background_present = !background.is_empty() && background != b"0";
    let mut color = get_background_color(ctx)?;
    if support(ctx, "custom-background", "default-color") == color {
        color = Value::Bool(false);
    }
    if !background_present && !color.to_bool() {
        if wprs_theme::customize_preview::is_active(ctx) {
            return Ok(b"<style id=\"custom-background-css\"></style>".to_vec());
        }
        return Ok(Vec::new());
    }
    let mut style = Vec::new();
    if color.to_bool() {
        style.extend_from_slice(b"background-color: ");
        style.extend(wprs_formatting::strings::maybe_hash_hex_color(&value_text(
            &color,
        )));
        style.push(b';');
    }
    if background_present {
        style.extend_from_slice(b" background-image: url(\"");
        style.extend(crate::login::sanitize_url(ctx, &background)?);
        style.extend_from_slice(b"\");");
        let choose = |ctx: &mut Ctx,
                      name: &str,
                      support_key: &str,
                      allowed: &[&str],
                      fallback: &str|
         -> Result<String> {
            let default = support(ctx, "custom-background", support_key);
            let value = get_theme_mod(ctx, name, default)?;
            Ok(match &value {
                Value::String(s) if allowed.iter().any(|a| a.as_bytes() == s.as_slice()) => {
                    String::from_utf8_lossy(s).into_owned()
                }
                _ => fallback.to_string(),
            })
        };
        let x = choose(
            ctx,
            "background_position_x",
            "default-position-x",
            &["left", "center", "right"],
            "left",
        )?;
        let y = choose(
            ctx,
            "background_position_y",
            "default-position-y",
            &["top", "center", "bottom"],
            "top",
        )?;
        style.extend(format!(" background-position: {x} {y};").into_bytes());
        let size = choose(
            ctx,
            "background_size",
            "default-size",
            &["auto", "contain", "cover"],
            "auto",
        )?;
        style.extend(format!(" background-size: {size};").into_bytes());
        let repeat = choose(
            ctx,
            "background_repeat",
            "default-repeat",
            &["repeat-x", "repeat-y", "repeat", "no-repeat"],
            "repeat",
        )?;
        style.extend(format!(" background-repeat: {repeat};").into_bytes());
        let default = support(ctx, "custom-background", "default-attachment");
        let attachment = get_theme_mod(ctx, "background_attachment", default)?;
        let attachment = if attachment == Value::String(b"fixed".to_vec()) {
            "fixed"
        } else {
            "scroll"
        };
        style.extend(format!(" background-attachment: {attachment};").into_bytes());
    }
    let trim = |bytes: &[u8]| {
        let ws = b" \n\r\t\x0b\0";
        let start = bytes
            .iter()
            .position(|c| !ws.contains(c))
            .unwrap_or(bytes.len());
        let end = bytes
            .iter()
            .rposition(|c| !ws.contains(c))
            .map_or(start, |p| p + 1);
        bytes[start..end].to_vec()
    };
    let content = [
        b"body.custom-background { ".as_slice(),
        &trim(&style),
        b" }",
    ]
    .concat();
    let mut processor = wprs_html::tag_processor::TagProcessor::new(
        &b"<style id=\"custom-background-css\"></style>"[..],
    );
    processor.next_tag(None);
    processor.set_modifiable_text(&[b"\n".as_slice(), &content, b"\n"].concat());
    let mut html = processor.get_updated_html();
    html.push(b'\n');
    Ok(html)
}

/// _custom_logo_header_styles(): the markup it prints.
pub(crate) fn custom_logo_header_styles(ctx: &mut Ctx) -> Result<Vec<u8>> {
    let header_text = [Value::String(b"header-text".to_vec())];
    let supports_text =
        supports::current_theme_supports(ctx, "custom-header", &header_text).map_err(theme_err)?;
    let logo_text = supports::get_theme_support(ctx, "custom-logo", &header_text);
    if supports_text
        || !logo_text.to_bool()
        || get_theme_mod(ctx, "header_text", Value::Bool(true))?.to_bool()
    {
        return Ok(Vec::new());
    }
    let classes: Vec<Vec<u8>> = match &logo_text {
        Value::Array(list) => list
            .iter()
            .map(|(_, v)| sanitize_html_class(&value_text(v)))
            .collect(),
        other => vec![sanitize_html_class(&value_text(other))],
    };
    let mut selector = b".".to_vec();
    selector.extend(classes.join(&b", ."[..]));
    // The template's own whitespace around the tags.
    Ok([
        b"\n\t\t<!-- Custom Logo: hide header text -->\n\t\t<style id=\"custom-logo-css\">\n\t\t\t".as_slice(),
        &selector,
        b" {\n\t\t\t\tposition: absolute;\n\t\t\t\tclip-path: inset(50%);\n\t\t\t}\n\t\t</style>\n\t\t",
    ]
    .concat())
}

/// file_exists( "$theme_dir/$file" ) for an installed theme: compiled classic
/// themes list their files, bundled block themes serve theirs from `file`.
fn theme_dir_has(ctx: &mut Ctx, stylesheet: &str, file: &str) -> bool {
    if theme_has_file(ctx, stylesheet, file) {
        return true;
    }
    // A bundled theme embeds style.css, the editor styles its functions.php
    // adds, and its block templates and parts.
    wprs_theme::bundled::by_stylesheet(stylesheet).is_some_and(|bundled| {
        let template = file
            .strip_prefix("templates/")
            .map(|name| ("wp_template", name))
            .or_else(|| {
                file.strip_prefix("parts/")
                    .map(|name| ("wp_template_part", name))
            });
        file == "style.css"
            || bundled.editor_styles.contains(&file)
            || template.is_some_and(|(kind, name)| {
                name.strip_suffix(".html")
                    .is_some_and(|slug| (bundled.file)(kind, slug).is_some())
            })
    })
}

fn is_admin_request(ctx: &Ctx) -> bool {
    ctx.request_uri.starts_with(b"/wp-admin/")
}

/// add_editor_style( $stylesheet ).
pub(crate) fn add_editor_style(ctx: &mut Ctx, stylesheet: &[Vec<u8>]) -> Result<()> {
    let sheets: Vec<String> = stylesheet
        .iter()
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect();
    wprs_theme::classic::add_editor_style(ctx, &sheets).map_err(theme_err)
}

/// remove_editor_styles()
pub(crate) fn remove_editor_styles(ctx: &mut Ctx) -> Result<bool> {
    let is_admin = is_admin_request(ctx);
    wprs_theme::classic::remove_editor_styles(ctx, is_admin).map_err(theme_err)
}

/// get_editor_stylesheets(): the URLs, through `editor_stylesheets`.
pub(crate) fn get_editor_stylesheets(ctx: &mut Ctx) -> Result<Value> {
    use wprs_theme::ThemeContext;
    let mut stylesheets: Vec<Value> = Vec::new();
    let styles = ctx.theme_state().classic.editor_styles.clone();
    if !styles.is_empty() {
        // array_unique( array_filter( $editor_styles ) ): first of each string.
        let mut kept: Vec<Vec<u8>> = Vec::new();
        for style in styles {
            let bytes = style.into_bytes();
            if !bytes.is_empty() && bytes != b"0" && !kept.contains(&bytes) {
                kept.push(bytes);
            }
        }
        let style_uri = get_stylesheet_directory_uri(ctx)?;
        let mut local = Vec::new();
        for file in kept {
            let remote = file.starts_with(b"//")
                || file.starts_with(b"http://")
                || file.starts_with(b"https://");
            if remote {
                let url = crate::login::sanitize_url(ctx, &file)?;
                stylesheets.push(Value::String(url));
            } else {
                local.push(file);
            }
        }
        let stylesheet = String::from_utf8_lossy(&get_stylesheet(ctx)?).into_owned();
        if is_child_theme(ctx)? {
            let template = String::from_utf8_lossy(&get_template(ctx)?).into_owned();
            let template_uri = get_template_directory_uri(ctx)?;
            for file in &local {
                let name = String::from_utf8_lossy(file).into_owned();
                if theme_dir_has(ctx, &template, &name) {
                    stylesheets.push(Value::String(
                        [template_uri.as_slice(), b"/", file].concat(),
                    ));
                }
            }
        }
        for file in &local {
            let name = String::from_utf8_lossy(file).into_owned();
            if theme_dir_has(ctx, &stylesheet, &name) {
                stylesheets.push(Value::String([style_uri.as_slice(), b"/", file].concat()));
            }
        }
    }
    Ok(wprs_hooks::apply_filters(
        ctx,
        "editor_stylesheets",
        {
            let mut list = PhpArray::new();
            for (index, url) in stylesheets.into_iter().enumerate() {
                list.insert(wprs_php::Key::Int(index as i64), url);
            }
            Value::Array(list)
        },
        &[],
    ))
}

/// require_if_theme_supports( $feature, $file ): requiring a PHP file is not
/// supported, so only an unsupported feature is answered.
pub(crate) fn require_if_theme_supports(ctx: &mut Ctx, feature: &str) -> Result<bool> {
    if supports::current_theme_supports(ctx, feature, &[]).map_err(theme_err)? {
        return Err("require_if_theme_supports of a supported feature".into());
    }
    Ok(false)
}

/// the_custom_header_markup(): the markup it prints. Enqueueing the header
/// script for a video header is not supported.
pub(crate) fn the_custom_header_markup(ctx: &mut Ctx) -> Result<Vec<u8>> {
    let markup = crate::custom_header::get_custom_header_markup(ctx)?;
    if markup.is_empty() || markup == b"0" {
        return Ok(Vec::new());
    }
    if crate::custom_header::is_header_video_active(ctx)?.to_bool()
        && (crate::custom_header::has_header_video(ctx)?
            || wprs_theme::customize_preview::is_active(ctx))
    {
        return Err("the_custom_header_markup enqueueing wp-custom-header".into());
    }
    Ok(markup)
}

/// validate_current_theme(): `true` for a valid active theme. An invalid
/// theme makes WordPress switch to the default theme, which is not supported
/// here (switching away from an uncompiled theme).
pub(crate) fn validate_current_theme(ctx: &mut Ctx) -> Result<bool> {
    let validate = wprs_hooks::apply_filters(ctx, "validate_current_theme", Value::Bool(true), &[]);
    if !validate.to_bool() {
        return Ok(true);
    }
    let template = String::from_utf8_lossy(&get_template(ctx)?).into_owned();
    let valid = (theme_dir_has(ctx, &template, "templates/index.html")
        || theme_dir_has(ctx, &template, "block-templates/index.html")
        || theme_dir_has(ctx, &template, "index.php"))
        && theme_dir_has(ctx, &template, "style.css")
        && {
            if is_child_theme(ctx)? {
                let stylesheet = String::from_utf8_lossy(&get_stylesheet(ctx)?).into_owned();
                theme_dir_has(ctx, &stylesheet, "style.css")
            } else {
                true
            }
        };
    if valid {
        return Ok(true);
    }
    Err("validate_current_theme of an invalid active theme (switches themes)".into())
}

/// validate_theme_requirements( $stylesheet ): all compiled themes satisfy
/// WP and PHP version checks, then pass through `validate_theme_requirements`.
pub(crate) fn validate_theme_requirements(ctx: &mut Ctx, stylesheet: &str) -> Result<Value> {
    Ok(wprs_hooks::apply_filters(
        ctx,
        "validate_theme_requirements",
        Value::Bool(true),
        &[Value::String(stylesheet.as_bytes().to_vec())],
    ))
}

/// search_theme_directories(): dispatches `wp_cache_themes_persistently`
/// and returns the compiled theme directories.
pub(crate) fn search_theme_directories(ctx: &mut Ctx) -> Result<PhpArray> {
    let _cache_expiration = wprs_hooks::apply_filters(
        ctx,
        "wp_cache_themes_persistently",
        Value::Bool(false),
        &[Value::String(b"search_theme_directories".to_vec())],
    );
    let mut out = PhpArray::new();
    for theme in wprs_theme::bundled::ALL {
        let slug = theme.stylesheet;
        let mut entry = PhpArray::new();
        entry.insert(
            wprs_php::Key::from_bytes(b"theme_file".to_vec()),
            Value::String(format!("{slug}/style.css").into_bytes()),
        );
        entry.insert(
            wprs_php::Key::from_bytes(b"theme_root".to_vec()),
            Value::String(b"/wp-content/themes".to_vec()),
        );
        out.insert(
            wprs_php::Key::from_bytes(slug.as_bytes().to_vec()),
            Value::Array(entry),
        );
    }
    Ok(out)
}

fn sql_escape_bytes(bytes: &[u8]) -> String {
    let s = String::from_utf8_lossy(bytes);
    s.replace('\\', "\\\\").replace('\'', "\\'")
}

fn format_unix_mysql(ts: i64) -> Vec<u8> {
    let days = ts.div_euclid(86_400);
    let secs = ts.rem_euclid(86_400);
    let hour = secs / 3600;
    let minute = (secs % 3600) / 60;
    let second = secs % 60;
    // Howard Hinnant's civil_from_days algorithm.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02} {hour:02}:{minute:02}:{second:02}").into_bytes()
}

fn now_mysql_pair(ctx: &mut Ctx) -> (Vec<u8>, Vec<u8>) {
    let ts = wprs_auth::cookie::AuthContext::now(ctx);
    let gmt = format_unix_mysql(ts);
    let offset_secs = wprs_options::get(ctx, "gmt_offset", None)
        .ok()
        .map_or(0i64, |v| (v.to_float() * 3600.0).round() as i64);
    let local = format_unix_mysql(ts + offset_secs);
    (local, gmt)
}

/// wp_update_custom_css_post( $css, $args = array() ):
/// Updates (or inserts) the `custom_css` post for a theme, applying
/// `update_custom_css_data`, updating the `custom_css_post_id` theme mod when
/// updating the active stylesheet, and ensuring a revision exists.
pub(crate) fn wp_update_custom_css_post(
    ctx: &mut Ctx,
    css: &[u8],
    args: &PhpArray,
) -> Result<Value> {
    use wprs_php::Key;
    use wprs_query::QueryContext as _;

    let active_stylesheet = get_stylesheet(ctx)?;
    let preprocessed = args
        .get(&Key::from_bytes(b"preprocessed".to_vec()))
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let stylesheet = args
        .get(&Key::from_bytes(b"stylesheet".to_vec()))
        .map(Value::to_string_bytes)
        .unwrap_or_else(|| active_stylesheet.clone());

    let mut data = PhpArray::new();
    data.insert(
        Key::from_bytes(b"css".to_vec()),
        Value::String(css.to_vec()),
    );
    data.insert(
        Key::from_bytes(b"preprocessed".to_vec()),
        Value::String(preprocessed.clone()),
    );

    let mut merged_args = args.clone();
    merged_args.insert(
        Key::from_bytes(b"preprocessed".to_vec()),
        Value::String(preprocessed),
    );
    merged_args.insert(
        Key::from_bytes(b"stylesheet".to_vec()),
        Value::String(stylesheet.clone()),
    );
    merged_args.insert(
        Key::from_bytes(b"css".to_vec()),
        Value::String(css.to_vec()),
    );

    let filtered = wprs_hooks::apply_filters(
        ctx,
        "update_custom_css_data",
        Value::Array(data),
        &[Value::Array(merged_args)],
    );
    let (final_css, final_preprocessed) = match filtered {
        Value::Array(arr) => (
            arr.get(&Key::from_bytes(b"css".to_vec()))
                .map(Value::to_string_bytes)
                .unwrap_or_default(),
            arr.get(&Key::from_bytes(b"preprocessed".to_vec()))
                .map(Value::to_string_bytes)
                .unwrap_or_default(),
        ),
        _ => (Vec::new(), Vec::new()),
    };

    let post_name = wprs_formatting::slug::sanitize_title_with_dashes::<()>(&stylesheet, true)
        .unwrap_or_else(|_| stylesheet.clone());
    let current = active_stylesheet == stylesheet;
    let stylesheet_str = String::from_utf8_lossy(&stylesheet).into_owned();
    let existing = wprs_theme::classic::head::wp_get_custom_css_post(ctx, &stylesheet_str, current)
        .map_err(theme_err)?;

    let prefix = ctx.table_prefix();
    let (now_local, now_gmt) = now_mysql_pair(ctx);
    let post_id = if let Some(existing_row) = existing {
        let id = wprs_query::wp_query::post_id(&existing_row);
        let old_content = wprs_feeds::content::field(&existing_row, "post_content");
        let old_title = wprs_feeds::content::field(&existing_row, "post_title");
        let sql = format!(
            "UPDATE {prefix}posts SET post_title = '{}', post_name = '{}', post_status = 'publish', \
             post_content = '{}', post_content_filtered = '{}', post_modified = '{}', post_modified_gmt = '{}' \
             WHERE ID = {id}",
            sql_escape_bytes(&stylesheet),
            sql_escape_bytes(&post_name),
            sql_escape_bytes(&final_css),
            sql_escape_bytes(&final_preprocessed),
            sql_escape_bytes(&now_local),
            sql_escape_bytes(&now_gmt),
        );
        ctx.query_execute(&sql).map_err(|e| e.to_string())?;
        wprs_query::cache::clean_post_cache(ctx, &[id]);
        if old_content != final_css || old_title != stylesheet {
            wprs_rest::revisions_api::wp_save_post_revision_prune(ctx, id, -1)
                .map_err(|e| e.to_string())?;
        }
        id
    } else {
        let author = ctx.current_user_id();
        let id = ctx
            .query_insert_row(
                "posts",
                &[
                    ("post_author", wprs_db::Field::Int(author as i64)),
                    ("post_date", wprs_db::Field::text(&now_local)),
                    ("post_date_gmt", wprs_db::Field::text(&now_gmt)),
                    ("post_content", wprs_db::Field::text(&final_css)),
                    ("post_title", wprs_db::Field::text(&stylesheet)),
                    ("post_excerpt", wprs_db::Field::text(b"")),
                    ("post_status", wprs_db::Field::text(b"publish")),
                    ("comment_status", wprs_db::Field::text(b"closed")),
                    ("ping_status", wprs_db::Field::text(b"closed")),
                    ("post_password", wprs_db::Field::text(b"")),
                    ("post_name", wprs_db::Field::text(&post_name)),
                    ("to_ping", wprs_db::Field::text(b"")),
                    ("pinged", wprs_db::Field::text(b"")),
                    ("post_modified", wprs_db::Field::text(&now_local)),
                    ("post_modified_gmt", wprs_db::Field::text(&now_gmt)),
                    (
                        "post_content_filtered",
                        wprs_db::Field::text(&final_preprocessed),
                    ),
                    ("post_parent", wprs_db::Field::Int(0)),
                    ("guid", wprs_db::Field::text(b"")),
                    ("menu_order", wprs_db::Field::Int(0)),
                    ("post_type", wprs_db::Field::text(b"custom_css")),
                    ("post_mime_type", wprs_db::Field::text(b"")),
                    ("comment_count", wprs_db::Field::Int(0)),
                ],
            )
            .map_err(|e| e.to_string())? as i64;
        if current {
            set_theme_mod(ctx, "custom_css_post_id", Value::Int(id))?;
        }
        wprs_query::cache::clean_post_cache(ctx, &[id]);
        let rev_rows = ctx
            .query_rows(&format!(
                "SELECT ID FROM {prefix}posts WHERE post_parent = {id} AND post_type = 'revision' AND post_status = 'inherit'"
            ))
            .map_err(|e| e.to_string())?;
        if rev_rows.is_empty() {
            wprs_rest::revisions_api::wp_save_post_revision_prune(ctx, id, -1)
                .map_err(|e| e.to_string())?;
        }
        id
    };

    Ok(wprs_query::cache::get_post(ctx, post_id)
        .map_err(|e| e.to_string())?
        .map(|row| wprs_query::post_functions::wp_post_value(&row))
        .unwrap_or(Value::Null))
}

/// _wp_keep_alive_customize_changeset_dependent_auto_drafts( $new_status, $old_status, $post )
pub(crate) fn keep_alive_customize_changeset_dependent_auto_drafts(
    ctx: &mut Ctx,
    new_status: &str,
    _old_status: &str,
    post: &Value,
) -> Result<()> {
    use wprs_php::Key;
    use wprs_query::QueryContext as _;

    let props = match post {
        Value::Object { properties, .. } | Value::Array(properties) => properties,
        _ => return Ok(()),
    };
    let field = |name: &str| -> Vec<u8> {
        props
            .get(&Key::from_bytes(name.as_bytes().to_vec()))
            .map(Value::to_string_bytes)
            .unwrap_or_default()
    };

    if field("post_type") != b"customize_changeset" || new_status == "publish" {
        return Ok(());
    }

    let content = field("post_content");
    let Ok(json) = serde_json::from_slice::<serde_json::Value>(&content) else {
        return Ok(());
    };
    let Some(created_val) = json
        .get("nav_menus_created_posts")
        .and_then(|v| v.get("value"))
    else {
        return Ok(());
    };
    let post_ids: Vec<i64> = match created_val {
        serde_json::Value::Array(items) => items
            .iter()
            .filter_map(|v| {
                v.as_i64()
                    .or_else(|| v.as_str().and_then(|s| s.parse::<i64>().ok()))
            })
            .collect(),
        serde_json::Value::Object(map) => map
            .values()
            .filter_map(|v| {
                v.as_i64()
                    .or_else(|| v.as_str().and_then(|s| s.parse::<i64>().ok()))
            })
            .collect(),
        _ => return Ok(()),
    };
    if post_ids.is_empty() {
        return Ok(());
    }

    let prefix = ctx.table_prefix();
    let get_status = |ctx: &mut Ctx, pid: i64| -> Result<Option<Vec<u8>>> {
        let rows = ctx
            .query_rows(&format!(
                "SELECT post_status FROM {prefix}posts WHERE ID = {pid} LIMIT 1"
            ))
            .map_err(|e| e.to_string())?;
        Ok(rows
            .first()
            .map(|r| wprs_feeds::content::field(r, "post_status")))
    };

    if new_status == "trash" {
        for pid in post_ids {
            if pid > 0 && get_status(ctx, pid)?.as_deref() == Some(b"draft".as_slice()) {
                wprs_rest::wp_trash_post(ctx, pid).map_err(|e| e.to_string())?;
            }
        }
        return Ok(());
    }

    let post_date = field("post_date");
    for pid in post_ids {
        if pid <= 0 || get_status(ctx, pid)?.as_deref() != Some(b"auto-draft".as_slice()) {
            continue;
        }
        let sql = if new_status == "auto-draft" {
            format!(
                "UPDATE {prefix}posts SET post_date = '{}' WHERE ID = {pid}",
                sql_escape_bytes(&post_date)
            )
        } else {
            format!("UPDATE {prefix}posts SET post_status = 'draft' WHERE ID = {pid}")
        };
        ctx.query_execute(&sql).map_err(|e| e.to_string())?;
        wprs_query::cache::clean_post_cache(ctx, &[pid]);
    }
    Ok(())
}
