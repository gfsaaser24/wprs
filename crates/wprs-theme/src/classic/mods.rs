//! theme.php's get_theme_mods() and get_theme_mod(), and the custom logo and
//! background reads built on them.
use crate::{ThemeContext, ThemeError};
use wprs_hooks::apply_filters;
use wprs_php::{Key, PhpArray, Value};

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

/// get_theme_mods(). The deprecated `mods_{$theme_name}` fallback is read
/// only when the current option is missing; the admin-only migration of that
/// option is not part of front-end requests.
pub fn get_theme_mods<C: ThemeContext>(ctx: &mut C) -> Result<PhpArray, ThemeError> {
    let slug = match wprs_options::get(ctx, "stylesheet", None)? {
        Value::String(s) => s,
        _ => return unsupported("non-string stylesheet option"),
    };
    let name = format!("theme_mods_{}", String::from_utf8_lossy(&slug));
    let mods = wprs_options::get(ctx, &name, None)?;
    let mods = if mods == Value::Bool(false) {
        let theme_name = old_style_theme_name(ctx, &slug)?;
        let name = format!("mods_{}", String::from_utf8_lossy(&theme_name));
        wprs_options::get(ctx, &name, None)?
    } else {
        mods
    };
    Ok(match mods {
        Value::Array(mods) => mods,
        _ => PhpArray::new(),
    })
}

/// The old-style theme name: `get_option( 'current_theme' )`, or
/// `wp_get_theme()->get( 'Name' )` when that option is missing.
fn old_style_theme_name<C: ThemeContext>(ctx: &mut C, slug: &[u8]) -> Result<Vec<u8>, ThemeError> {
    match wprs_options::get(ctx, "current_theme", None)? {
        Value::String(s) => Ok(s),
        Value::Bool(false) => {
            let slug_str = String::from_utf8_lossy(slug);
            if let Some(theme) = crate::bundled::by_stylesheet(&slug_str) {
                Ok(crate::theme_info::file_header(theme, "Name").into_bytes())
            } else if let Some(theme) = ctx
                .classic_themes()
                .iter()
                .copied()
                .find(|t| t.stylesheet() == slug_str.as_ref())
            {
                Ok(crate::theme_info::style_header(theme.style_css(), "Name").into_bytes())
            } else {
                unsupported("theme mods without the current_theme option")
            }
        }
        _ => unsupported("non-string current_theme option"),
    }
}

fn stylesheet<C: ThemeContext>(ctx: &mut C) -> Result<Vec<u8>, ThemeError> {
    match wprs_options::get(ctx, "stylesheet", None)? {
        Value::String(s) => Ok(s),
        _ => unsupported("non-string stylesheet option"),
    }
}

/// remove_theme_mod( $name ).
pub fn remove_theme_mod<C: ThemeContext>(ctx: &mut C, name: &str) -> Result<(), ThemeError> {
    let mut mods = get_theme_mods(ctx)?;
    // isset(): a null value counts as unset.
    if matches!(mods.get(&key(name)), None | Some(Value::Null)) {
        return Ok(());
    }
    mods.remove(&key(name));
    if mods.is_empty() {
        return remove_theme_mods(ctx);
    }
    let option = format!("theme_mods_{}", String::from_utf8_lossy(&stylesheet(ctx)?));
    wprs_options::update(ctx, &option, Value::Array(mods), &Value::Null)?;
    Ok(())
}

/// remove_theme_mods().
pub fn remove_theme_mods<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    let slug = stylesheet(ctx)?;
    wprs_options::delete(
        ctx,
        &format!("theme_mods_{}", String::from_utf8_lossy(&slug)),
    )?;
    let theme_name = old_style_theme_name(ctx, &slug)?;
    wprs_options::delete(
        ctx,
        &format!("mods_{}", String::from_utf8_lossy(&theme_name)),
    )?;
    Ok(())
}

/// Whether `#(?<!%)%(?:\d+\$?)?s#` matches: a `%s`, `%1$s` or `%1s`
/// placeholder get_theme_mod() fills with the theme URIs.
pub fn has_uri_placeholder(text: &[u8]) -> bool {
    for (at, &c) in text.iter().enumerate() {
        if c != b'%' || (at > 0 && text[at - 1] == b'%') {
            continue;
        }
        let digits = text[at + 1..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count();
        let mut i = at + 1 + digits;
        // The `$` is optional.
        if digits > 0 && text.get(i) == Some(&b'$') {
            i += 1;
        }
        if text.get(i) == Some(&b's') {
            return true;
        }
        // Backtrack: `%1$` not followed by `s` can still match `%1` + `s`? No:
        // after the digits the pattern needs `$?s`, so `%1$x` fails.
    }
    false
}

/// get_theme_mod( $name, $default_value ).
pub fn get_theme_mod<C: ThemeContext>(
    ctx: &mut C,
    name: &str,
    default: Value,
) -> Result<Value, ThemeError> {
    let mods = get_theme_mods(ctx)?;
    let value = match mods.get(&Key::from_bytes(name.as_bytes().to_vec())) {
        Some(value) if *value != Value::Null => value.clone(),
        _ => {
            if let Value::String(s) = &default
                && has_uri_placeholder(s)
            {
                return unsupported("theme mod defaults with sprintf() patterns");
            }
            default
        }
    };
    // site-logo.php's _override_custom_logo_theme_mod, the first
    // theme_mod_custom_logo callback at priority 10.
    let value = if name == "custom_logo" {
        match wprs_options::get(ctx, "site_logo", None)? {
            Value::Bool(false) => value,
            site_logo => site_logo,
        }
    } else {
        value
    };
    let filtered = apply_filters(ctx, &format!("theme_mod_{name}"), value, &[]);
    super::take_hook_error(ctx)?;
    Ok(filtered)
}

/// set_theme_mod( $name, $value ).
pub fn set_theme_mod<C: ThemeContext>(
    ctx: &mut C,
    name: &str,
    value: Value,
) -> Result<bool, ThemeError> {
    let mut mods = get_theme_mods(ctx)?;
    let old = mods.get(&key(name)).cloned().unwrap_or(Value::Bool(false));
    let value = apply_filters(ctx, &format!("pre_set_theme_mod_{name}"), value, &[old]);
    super::take_hook_error(ctx)?;
    mods.insert(key(name), value);
    let slug = match wprs_options::get(ctx, "stylesheet", None)? {
        Value::String(s) => s,
        _ => return unsupported("non-string stylesheet option"),
    };
    let option = format!("theme_mods_{}", String::from_utf8_lossy(&slug));
    Ok(wprs_options::update(
        ctx,
        &option,
        Value::Array(mods),
        &Value::Null,
    )?)
}

/// has_custom_logo(): the custom_logo theme mod names an image attachment.
pub fn has_custom_logo<C: ThemeContext>(ctx: &mut C) -> Result<bool, ThemeError> {
    let id = get_theme_mod(ctx, "custom_logo", Value::Bool(false))?;
    if !id.to_bool() {
        return Ok(false);
    }
    crate::attachment::wp_attachment_is_image(ctx, id.to_int())
}

/// get_custom_logo() for the current site.
pub fn get_custom_logo<C: ThemeContext>(ctx: &mut C) -> Result<Vec<u8>, ThemeError> {
    get_custom_logo_with_width(ctx, None)
}

/// get_custom_logo() while the site-logo block's `wp_get_attachment_image_src`
/// width filter is added (see attachment::wp_get_attachment_image_resized).
pub fn get_custom_logo_with_width<C: ThemeContext>(
    ctx: &mut C,
    logo_width: Option<f64>,
) -> Result<Vec<u8>, ThemeError> {
    let mut html = Vec::new();
    if has_custom_logo(ctx)? {
        let id = get_theme_mod(ctx, "custom_logo", Value::Bool(false))?.to_int();
        let mut attrs = PhpArray::new();
        attrs.insert(key("class"), Value::String(b"custom-logo".to_vec()));
        attrs.insert(key("loading"), Value::Bool(false));
        let unlink = super::supports::get_theme_support(
            ctx,
            "custom-logo",
            &[Value::String(b"unlink-homepage-logo".to_vec())],
        )
        .to_bool();
        // Outside a front-end request (REST rendering) the main WP_Query is
        // never parsed: every conditional tag is false.
        let no_main = ctx.theme_state().main.is_none();
        let front = !no_main && super::conditional::is_front_page(ctx)?;
        let paged = !no_main && super::conditional::is_paged(ctx)?;
        if unlink && front && !paged {
            attrs.insert(key("alt"), Value::String(Vec::new()));
        } else {
            let alt = crate::attachment::post_meta(ctx, id, "_wp_attachment_image_alt")?
                .unwrap_or_default();
            if alt.is_empty() || alt == b"0" {
                let name = super::general::get_bloginfo(ctx, "name")?;
                attrs.insert(key("alt"), Value::String(name));
            }
        }
        let attrs = apply_filters(
            ctx,
            "get_custom_logo_image_attributes",
            Value::Array(attrs),
            &[Value::Int(id), Value::Int(0)],
        );
        super::take_hook_error(ctx)?;
        let Value::Array(attrs) = attrs else {
            return unsupported("non-array get_custom_logo_image_attributes results");
        };
        let attrs: Vec<(Vec<u8>, Value)> = attrs
            .iter()
            .map(|(k, v)| {
                let name = match k {
                    Key::String(s) => s.clone(),
                    Key::Int(n) => n.to_string().into_bytes(),
                };
                (name, v.clone())
            })
            .collect();
        let image = crate::attachment::wp_get_attachment_image_resized(
            ctx, id, b"full", &attrs, false, logo_width,
        )?;
        if !image.is_empty() {
            if unlink && front && !paged {
                html = [
                    b"<span class=\"custom-logo-link\">".as_slice(),
                    &image,
                    b"</span>",
                ]
                .concat();
            } else {
                let home = !no_main && super::conditional::is_home(ctx)?;
                let aria_current = if !paged
                    && (front
                        || home && {
                            let posts_page =
                                wprs_options::get(ctx, "page_for_posts", None)?.to_int();
                            let main = super::conditional::main_query(ctx)?;
                            let (_, queried) =
                                wprs_query::wp_query::get_queried_object(ctx, &main)?;
                            posts_page != queried
                        }) {
                    b" aria-current=\"page\"".as_slice()
                } else {
                    b""
                };
                let url = super::general::home_url(ctx, "/")?;
                let url = super::general::esc_url(ctx, &url)?;
                html = [
                    b"<a href=\"".as_slice(),
                    &url,
                    b"\" class=\"custom-logo-link\" rel=\"home\"",
                    aria_current,
                    b">",
                    &image,
                    b"</a>",
                ]
                .concat();
            }
        }
    }
    let html = apply_filters(
        ctx,
        "get_custom_logo",
        Value::String(html),
        &[Value::Int(0)],
    );
    super::take_hook_error(ctx)?;
    match html {
        Value::String(html) => Ok(html),
        _ => unsupported("non-string get_custom_logo results"),
    }
}

/// the_custom_logo().
pub fn the_custom_logo<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    let html = get_custom_logo(ctx)?;
    super::echo(ctx, html);
    Ok(())
}

/// get_background_color() and get_background_image() differ from the
/// registered defaults: the body_class() `custom-background` condition.
pub fn has_custom_background<C: ThemeContext>(ctx: &mut C) -> Result<bool, ThemeError> {
    let default_color = super::supports::get_theme_support(
        ctx,
        "custom-background",
        &[Value::String(b"default-color".to_vec())],
    );
    let color = get_theme_mod(ctx, "background_color", default_color.clone())?;
    let default_image = super::supports::get_theme_support(
        ctx,
        "custom-background",
        &[Value::String(b"default-image".to_vec())],
    );
    let image = get_theme_mod(ctx, "background_image", default_image)?;
    // `!==` between the two values.
    Ok(color != default_color || image.to_bool())
}
