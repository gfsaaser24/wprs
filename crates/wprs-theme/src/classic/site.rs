//! general-template.php site tags: wp_registration_url(), wp_register(),
//! get_the_generator(), the_generator(), has_site_icon(), site_icon_url().
//! The logged-in branch of wp_register() and the `export` generator (which
//! prints the current time) are not ported.
use super::{echo, take_hook_error};
use crate::{ThemeContext, ThemeError, page};
use wprs_hooks::apply_filters;
use wprs_php::Value;

fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

fn string(value: Value, what: &str) -> Result<Vec<u8>, ThemeError> {
    match value {
        Value::String(s) => Ok(s),
        _ => unsupported(format!("non-string {what} results")),
    }
}

/// wp_registration_url().
pub fn wp_registration_url<C: ThemeContext>(ctx: &mut C) -> Result<Vec<u8>, ThemeError> {
    // site_url( 'wp-login.php?action=register', 'login' ): the login scheme is
    // the request scheme unless force_ssl_admin().
    super::general::require_login_scheme(ctx)?;
    let url = page::site_url(ctx, "wp-login.php?action=register")?;
    let filtered = apply_filters(ctx, "register_url", Value::String(url), &[]);
    take_hook_error(ctx)?;
    string(filtered, "register_url")
}

/// wp_register( $before, $after, $display ): the text when `display` is false.
pub fn wp_register<C: ThemeContext>(
    ctx: &mut C,
    before: &[u8],
    after: &[u8],
    display: bool,
) -> Result<Option<Vec<u8>>, ThemeError> {
    if ctx.current_user_id() != 0 {
        return unsupported("wp_register() for logged-in users");
    }
    let can_register = wprs_options::get(ctx, "users_can_register", None)?.to_bool();
    let link = if can_register {
        let url = wp_registration_url(ctx)?;
        let url = wprs_feeds::content::esc_url(ctx, &url)?;
        [before, b"<a href=\"", &url, b"\">Register</a>", after].concat()
    } else {
        Vec::new()
    };
    let filtered = apply_filters(ctx, "register", Value::String(link), &[]);
    take_hook_error(ctx)?;
    if display {
        echo(ctx, string(filtered, "register")?);
        return Ok(None);
    }
    Ok(Some(string(filtered, "register")?))
}

/// get_the_generator( $type ) for an explicit `$type`: None is null.
pub fn get_the_generator<C: ThemeContext>(
    ctx: &mut C,
    kind: &str,
) -> Result<Option<Vec<u8>>, ThemeError> {
    let esc_attr = |ctx: &mut C, v: &[u8]| -> Result<Vec<u8>, ThemeError> {
        Ok(wprs_feeds::content::esc_attr(ctx, v)?)
    };
    let sanitize = |ctx: &mut C, url: Vec<u8>| -> Result<Vec<u8>, ThemeError> {
        match wprs_formatting::url::sanitize_url(ctx, Value::String(url), Value::Null) {
            Ok(Value::String(s)) => Ok(s),
            Ok(_) => Ok(Vec::new()),
            Err(error) => unsupported(error.to_string()),
        }
    };
    if kind.is_empty() {
        // current_filter() is empty outside a hook.
        return Ok(None);
    }
    let version = wprs_feeds::FeedContext::version(ctx).as_bytes().to_vec();
    let generator = match kind {
        "html" | "xhtml" => {
            let version = esc_attr(ctx, &version)?;
            let end: &[u8] = if kind == "html" { b"\">" } else { b"\" />" };
            [
                b"<meta name=\"generator\" content=\"WordPress ".as_slice(),
                &version,
                end,
            ]
            .concat()
        }
        "atom" => {
            let version = wprs_feeds::rss2::get_bloginfo_rss(ctx, "version")?;
            let version = esc_attr(ctx, &version)?;
            [
                b"<generator uri=\"https://wordpress.org/\" version=\"".as_slice(),
                &version,
                b"\">WordPress</generator>",
            ]
            .concat()
        }
        "rss2" | "rdf" => {
            let version = wprs_feeds::rss2::get_bloginfo_rss(ctx, "version")?;
            let url = sanitize(
                ctx,
                [b"https://wordpress.org/?v=".as_slice(), &version].concat(),
            )?;
            if kind == "rss2" {
                [b"<generator>".as_slice(), &url, b"</generator>"].concat()
            } else {
                [
                    b"<admin:generatorAgent rdf:resource=\"".as_slice(),
                    &url,
                    b"\" />",
                ]
                .concat()
            }
        }
        "comment" => {
            let version = esc_attr(ctx, &version)?;
            [
                b"<!-- generator=\"WordPress/".as_slice(),
                &version,
                b"\" -->",
            ]
            .concat()
        }
        other => return unsupported(format!("get_the_generator( '{other}' )")),
    };
    let filtered = apply_filters(
        ctx,
        &format!("get_the_generator_{kind}"),
        Value::String(generator),
        &[Value::String(kind.as_bytes().to_vec())],
    );
    take_hook_error(ctx)?;
    string(filtered, "get_the_generator").map(Some)
}

/// wp_generator(): echoes the filtered generator tag using `wp_generator_type`.
pub fn wp_generator<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    let kind = apply_filters(
        ctx,
        "wp_generator_type",
        Value::String(b"xhtml".to_vec()),
        &[],
    );
    take_hook_error(ctx)?;
    let kind = String::from_utf8_lossy(&string(kind, "wp_generator_type")?).into_owned();
    the_generator(ctx, &kind)
}

/// the_generator( $type ): echoes the filtered generator and a newline.
pub fn the_generator<C: ThemeContext>(ctx: &mut C, kind: &str) -> Result<(), ThemeError> {
    let generator = get_the_generator(ctx, kind)?;
    let filtered = apply_filters(
        ctx,
        "the_generator",
        generator.map_or(Value::Null, Value::String),
        &[Value::String(kind.as_bytes().to_vec())],
    );
    take_hook_error(ctx)?;
    echo(ctx, filtered.to_string_bytes());
    echo(ctx, b"\n");
    Ok(())
}

/// has_site_icon(): (bool) get_site_icon_url( 512 ).
pub fn has_site_icon<C: ThemeContext>(ctx: &mut C) -> Result<bool, ThemeError> {
    Ok(!page::site_icon_url(ctx, 512)?.is_empty())
}

/// site_icon_url( $size ): esc_url( get_site_icon_url( $size ) ).
pub fn site_icon_url<C: ThemeContext>(ctx: &mut C, size: i64) -> Result<(), ThemeError> {
    let url = page::site_icon_url(ctx, size)?;
    let escaped = wprs_feeds::content::esc_url(ctx, &url)?;
    echo(ctx, escaped);
    Ok(())
}
