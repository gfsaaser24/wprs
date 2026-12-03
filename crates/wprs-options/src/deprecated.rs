//! wp-includes/deprecated.php wrappers that read options. Echoed output is returned.
use crate::{OptionError, OptionsContext, get};
use wprs_formatting::deprecated::notice;
use wprs_php::Value;

/// deprecated.php::get_settings
pub fn get_settings<C: OptionsContext>(
    ctx: &mut C,
    option: &str,
    wp_debug: bool,
) -> Result<Value, OptionError> {
    notice(ctx, b"get_settings", b"2.1.0", b"get_option()", wp_debug);
    get(ctx, option, None)
}

/// deprecated.php::wp_no_robots, returning the echoed meta tag.
pub fn wp_no_robots<C: OptionsContext>(
    ctx: &mut C,
    wp_debug: bool,
) -> Result<Vec<u8>, OptionError> {
    notice(
        ctx,
        b"wp_no_robots",
        b"5.7.0",
        b"wp_robots_no_robots()",
        wp_debug,
    );
    let public = get(ctx, "blog_public", None)?;
    Ok(if public.to_bool() {
        b"<meta name='robots' content='noindex,follow' />\n".to_vec()
    } else {
        b"<meta name='robots' content='noindex,nofollow' />\n".to_vec()
    })
}

/// deprecated.php::noindex, returning the echoed output.
pub fn noindex<C: OptionsContext>(ctx: &mut C, wp_debug: bool) -> Result<Vec<u8>, OptionError> {
    notice(ctx, b"noindex", b"5.7.0", b"wp_robots_noindex()", wp_debug);
    if Value::String(b"0".to_vec()).loose_eq(&get(ctx, "blog_public", None)?) {
        return wp_no_robots(ctx, wp_debug);
    }
    Ok(Vec::new())
}

fn str_replace(subject: &[u8], search: &[u8], replace: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(subject.len());
    let mut i = 0;
    while i < subject.len() {
        if !search.is_empty() && subject[i..].starts_with(search) {
            out.extend_from_slice(replace);
            i += search.len();
        } else {
            out.push(subject[i]);
            i += 1;
        }
    }
    out
}

/// deprecated.php::make_url_footnote
pub fn make_url_footnote<C: OptionsContext>(
    ctx: &mut C,
    content: &[u8],
    wp_debug: bool,
) -> Result<Vec<u8>, OptionError> {
    notice(ctx, b"make_url_footnote", b"2.9.0", b"", wp_debug);
    let matches =
        wprs_php::pcre::preg_match_all(br#"/<a(.+?)href="(.+?)"(.*?)>(.+?)<\/a>/"#, content)
            .map_err(|_| OptionError::Unsupported("preg_match_all"))?;
    let mut content = content.to_vec();
    let mut summary = b"\n".to_vec();
    let original_subject = {
        // Groups index the subject given to preg_match_all, not the rewritten content.
        content.clone()
    };
    let slice = |g: &wprs_php::pcre::Groups, n: usize| -> Vec<u8> {
        g.get(n)
            .copied()
            .flatten()
            .map_or_else(Vec::new, |(s, e)| original_subject[s..e].to_vec())
    };
    for (i, g) in matches.iter().enumerate() {
        let link_match = slice(g, 0);
        let number = format!("[{}]", i + 1).into_bytes();
        let mut url = slice(g, 2);
        let mut replacement = slice(g, 4);
        replacement.push(b' ');
        replacement.extend_from_slice(&number);
        content = str_replace(&content, &link_match, &replacement);
        let lower = url.to_ascii_lowercase();
        if !lower.starts_with(b"http://") && !lower.starts_with(b"https://") {
            let mut home = get(ctx, "home", None)?.to_string_bytes();
            home.extend_from_slice(&url);
            url = home;
        }
        summary.push(b'\n');
        summary.extend_from_slice(&number);
        summary.push(b' ');
        summary.extend_from_slice(&url);
    }
    let mut out = wprs_php::tags::strip_tags(&content);
    out.extend_from_slice(&summary);
    Ok(out)
}
