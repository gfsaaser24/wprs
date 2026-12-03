//! Runtime WordPress i18n/l10n helpers built on `wprs-i18n`.

use crate::{FeedContext, FeedError};
use std::sync::Arc;
use wprs_php::Value;

fn is_english_locale<C: FeedContext>(ctx: &mut C) -> Result<Option<String>, FeedError> {
    match wprs_options::get(ctx, "WPLANG", None)? {
        Value::String(bytes) => {
            let trimmed =
                bytes
                    .iter()
                    .position(|b| !b.is_ascii_whitespace())
                    .map_or(&[][..], |start| {
                        let end = bytes
                            .iter()
                            .rposition(|b| !b.is_ascii_whitespace())
                            .map_or(start, |i| i + 1);
                        &bytes[start..end]
                    });
            if trimmed.is_empty() || trimmed == b"en_US" {
                Ok(None)
            } else {
                Ok(Some(String::from_utf8_lossy(trimmed).into_owned()))
            }
        }
        _ => Ok(None),
    }
}

/// Current site locale (`get_locale()`): `WPLANG` option, defaulting to `"en_US"`.
pub fn site_locale<C: FeedContext>(ctx: &mut C) -> Result<String, FeedError> {
    Ok(is_english_locale(ctx)?.unwrap_or_else(|| "en_US".to_owned()))
}

/// Load the cached default-domain `.mo` catalog and `WpLocale` for this site.
pub fn loaded_locale<C: FeedContext>(
    ctx: &mut C,
) -> Result<Arc<wprs_i18n::LoadedLocale>, FeedError> {
    let Some(locale) = is_english_locale(ctx)? else {
        return Ok(wprs_i18n::LoadedLocale::english());
    };
    let lang_dir = ctx.languages_dir();
    Ok(wprs_i18n::load_default_locale(lang_dir.as_deref(), &locale))
}

/// Mirrors `wp-includes/l10n.php::is_rtl()`.
pub fn is_rtl<C: FeedContext>(ctx: &mut C) -> Result<bool, FeedError> {
    let Some(locale) = is_english_locale(ctx)? else {
        return Ok(false);
    };
    let lang_dir = ctx.languages_dir();
    Ok(wprs_i18n::load_default_locale(lang_dir.as_deref(), &locale)
        .wp_locale
        .is_rtl())
}

/// Mirrors `wp-includes/l10n.php::__()`.
pub fn translate<C: FeedContext>(ctx: &mut C, msgid: &str) -> Result<String, FeedError> {
    let Some(locale) = is_english_locale(ctx)? else {
        return Ok(msgid.to_owned());
    };
    let lang_dir = ctx.languages_dir();
    let loaded = wprs_i18n::load_default_locale(lang_dir.as_deref(), &locale);
    Ok(loaded.catalog.translate(msgid, None).to_owned())
}

/// Mirrors `wp-includes/l10n.php::_x()`.
pub fn translate_context<C: FeedContext>(
    ctx: &mut C,
    msgid: &str,
    context: &str,
) -> Result<String, FeedError> {
    let Some(locale) = is_english_locale(ctx)? else {
        return Ok(msgid.to_owned());
    };
    let lang_dir = ctx.languages_dir();
    let loaded = wprs_i18n::load_default_locale(lang_dir.as_deref(), &locale);
    Ok(loaded.catalog.translate(msgid, Some(context)).to_owned())
}

/// Mirrors `wp-includes/l10n.php::_n()`.
pub fn translate_plural<C: FeedContext>(
    ctx: &mut C,
    singular: &str,
    plural: &str,
    count: i64,
) -> Result<String, FeedError> {
    let Some(locale) = is_english_locale(ctx)? else {
        return Ok(if count == 1 {
            singular.to_owned()
        } else {
            plural.to_owned()
        });
    };
    let lang_dir = ctx.languages_dir();
    let loaded = wprs_i18n::load_default_locale(lang_dir.as_deref(), &locale);
    Ok(loaded
        .catalog
        .translate_plural(singular, plural, count, None)
        .to_owned())
}

/// Mirrors `wp-includes/general-template.php::get_bloginfo('language')`.
pub fn bcp47_language<C: FeedContext>(ctx: &mut C) -> Result<String, FeedError> {
    let loaded = loaded_locale(ctx)?;
    let attr = loaded.catalog.translate("html_lang_attribute", None);
    if attr != "html_lang_attribute"
        && !attr.is_empty()
        && attr.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Ok(attr.to_owned());
    }
    Ok(wprs_i18n::locale_to_bcp47(&loaded.locale))
}

/// Format simple `%s` / `%1$s` / `%2$s` / `%3$s` / `%4$s` printf placeholders.
pub fn sprintf_str(template: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(template.len() + 32);
    let bytes = template.as_bytes();
    let mut i = 0;
    let mut seq = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if bytes.get(i + 1) == Some(&b'%') {
                out.push('%');
                i += 2;
                continue;
            }
            if matches!(bytes.get(i + 1), Some(b's' | b'd')) {
                if let Some(arg) = args.get(seq) {
                    out.push_str(arg);
                }
                seq += 1;
                i += 2;
                continue;
            }
            if let Some(&digit) = bytes.get(i + 1)
                && digit.is_ascii_digit()
                && digit != b'0'
                && bytes.get(i + 2) == Some(&b'$')
                && matches!(bytes.get(i + 3), Some(b's' | b'd'))
            {
                let idx = (digit - b'1') as usize;
                if let Some(arg) = args.get(idx) {
                    out.push_str(arg);
                }
                i += 4;
                continue;
            }
        }
        let ch = template[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Mirrors `wp-includes/general-template.php::get_language_attributes($doctype)`.
pub fn language_attributes<C: FeedContext>(
    ctx: &mut C,
    doctype: &str,
) -> Result<Vec<u8>, FeedError> {
    let loaded = loaded_locale(ctx)?;
    let lang = bcp47_language(ctx)?;
    let mut parts: Vec<String> = Vec::new();
    if loaded.wp_locale.is_rtl() {
        parts.push("dir=\"rtl\"".to_owned());
    }
    let html_type = match wprs_options::get(ctx, "html_type", None)? {
        Value::String(s) => s,
        _ => Vec::new(),
    };
    if html_type == b"text/html" || doctype == "html" {
        parts.push(format!("lang=\"{lang}\""));
    }
    if !html_type.is_empty() && html_type != b"text/html" {
        parts.push(format!("xml:lang=\"{lang}\""));
    }
    Ok(parts.join(" ").into_bytes())
}
