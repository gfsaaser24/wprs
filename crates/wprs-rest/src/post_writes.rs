//! Shared REST post write helpers: title slugs, the core save filters and
//! site-time conversions (create/update live in post_save.rs).
use crate::{RestContext, RestError, unsupported};
use chrono::{DateTime, FixedOffset, NaiveDateTime, TimeZone};
use wprs_db::Field;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::Row;

pub(crate) fn param<'a>(args: &'a PhpArray, name: &str) -> Option<&'a Value> {
    args.get(&Key::from_bytes(name.as_bytes().to_vec()))
}

/// get_locale() for the site: WPLANG, else en_US.
pub(crate) fn site_locale<C: RestContext>(ctx: &mut C) -> Result<String, RestError> {
    crate::require_unhooked(ctx, "locale")?;
    Ok(match wprs_options::get(ctx, "WPLANG", None)? {
        Value::String(locale) if !locale.is_empty() => {
            String::from_utf8_lossy(&locale).into_owned()
        }
        _ => "en_US".to_string(),
    })
}

pub(crate) fn title_slug<C: RestContext>(
    ctx: &mut C,
    title: &[u8],
    fallback: &[u8],
) -> Result<Vec<u8>, RestError> {
    if !title.is_ascii() {
        // sanitize_title(): remove_accents() for the site locale.
        let text = std::str::from_utf8(title)
            .map_err(|_| RestError::Unsupported("non-UTF8 title slug".into()))?;
        let normalized = wprs_media::accents::normalize_nfc(text);
        let locale = site_locale(ctx)?;
        let Some(text) = wprs_media::accents::remove_accents(&normalized, &locale) else {
            return unsupported("the Catalan remove_accents rule");
        };
        // sanitize_title_with_dashes( 'save' ) then runs on the accent-free
        // text: utf8_uri_encode() percent-encodes what stays non-ASCII.
        return wprs_formatting::slug::sanitize_title_accented::<C, std::convert::Infallible>(
            ctx,
            title,
            text.as_bytes(),
            fallback,
        )
        .map_err(|error| RestError::Unsupported(format!("{error:?}")));
    }
    wprs_formatting::slug::sanitize_title::<C, std::convert::Infallible>(ctx, title, fallback)
        .map_err(|error| RestError::Unsupported(format!("{error:?}")))
}

/// sanitize_post( 'db' ) on every saved post row: wp_update_post merges the
/// stored fields, so existing title/content/excerpt are filtered again.
pub(crate) fn sanitize_saved_row<C: RestContext>(
    ctx: &mut C,
    row: &mut Row,
) -> Result<(), RestError> {
    for name in ["title", "content", "excerpt"] {
        let column = format!("post_{name}");
        let value = sanitize_saved(ctx, name, &field(row, &column))?;
        set(row, &column, value);
    }
    Ok(())
}

/// kses_remove_filters() ran after kses_init(): WP-CLI hooks it on `init`
/// (priority 11) when no --user is given, so its saves are unfiltered.
#[derive(Debug, Default)]
pub struct KsesFiltersRemoved(pub bool);

/// sanitize_post( 'db' ) on title/content/excerpt with the save filters a
/// user without unfiltered_html gets from kses_init_filters():
/// title_save_pre runs wp_filter_kses (after trim), content_save_pre and
/// excerpt_save_pre run wp_filter_post_kses (after convert_invalid_entities),
/// and content_save_pre runs wp_filter_global_styles_post at priority 9.
/// The values here are unslashed, so the filters' stripslashes/addslashes
/// round trip is the identity.
pub(crate) fn sanitize_saved<C: RestContext>(
    ctx: &mut C,
    name: &str,
    value: &[u8],
) -> Result<Vec<u8>, RestError> {
    let value = sanitize_saved_text(name, value);
    if ctx.theme_state().features.get_mut::<KsesFiltersRemoved>().0
        || crate::can(ctx, b"unfiltered_html", &[])?
    {
        return Ok(value);
    }
    let context: &[u8] = match name {
        "title" => b"title_save_pre",
        "content" | "excerpt" => b"post",
        _ => return Ok(value),
    };
    let value = if name == "content" && global_styles_user_json(&value) {
        filter_global_styles_post(ctx, &value)?
    } else {
        value
    };
    wprs_formatting::kses::kses_context(ctx, &value, &Value::String(context.to_vec()))
        .map_err(|error| RestError::Unsupported(format!("post field kses: {error:?}")))
}

/// wp_filter_global_styles_post( $data ): runs
/// `WP_Theme_JSON::remove_insecure_properties( $decoded_data, 'custom' )` on a
/// user global styles JSON document, re-attaches `isGlobalStylesUserThemeJSON`,
/// and encodes with `JSON_UNESCAPED_SLASHES | JSON_HEX_TAG | JSON_HEX_AMP`.
fn filter_global_styles_post<C: RestContext>(
    ctx: &mut C,
    value: &[u8],
) -> Result<Vec<u8>, RestError> {
    let Ok(serde_json::Value::Object(mut map)) = serde_json::from_slice::<serde_json::Value>(value)
    else {
        return Ok(value.to_vec());
    };
    if !map
        .get("isGlobalStylesUserThemeJSON")
        .is_some_and(|flag| Value::from_json(flag.clone()).to_bool())
    {
        return Ok(value.to_vec());
    }
    map.shift_remove("isGlobalStylesUserThemeJSON");
    let can_edit_css = crate::can(ctx, b"edit_css", &[])?;
    let (partials, global_settings) = match wprs_theme::bundled::current(ctx) {
        Ok((_, Some(theme))) => {
            let partials = if crate::global_styles::partials_registered(ctx) {
                wprs_theme::theme_json::partials(theme)
            } else {
                Vec::new()
            };
            let settings = ctx
                .theme_state()
                .merged_data
                .as_ref()
                .map(|d| d["settings"].clone())
                .unwrap_or_else(|| wprs_theme::theme_json::theme_merged(theme)["settings"].clone());
            (partials, settings)
        }
        _ => (Vec::new(), serde_json::Value::Null),
    };
    let mut sanitized = wprs_theme::stylesheet::remove_insecure_properties(
        serde_json::Value::Object(map),
        "custom",
        &partials,
        &global_settings,
        can_edit_css,
    )?;
    if let Some(out) = sanitized.as_object_mut() {
        out.insert(
            "isGlobalStylesUserThemeJSON".into(),
            serde_json::Value::Bool(true),
        );
    }
    crate::json::encode_with(
        &Value::from_json(sanitized),
        crate::json::Flags {
            hex_tag: true,
            unescaped_slashes: true,
            hex_amp: true,
        },
    )
}

/// wp_filter_global_styles_post's test: a JSON object with a truthy
/// `isGlobalStylesUserThemeJSON`.
fn global_styles_user_json(value: &[u8]) -> bool {
    match serde_json::from_slice::<serde_json::Value>(value) {
        Ok(serde_json::Value::Object(map)) => map
            .get("isGlobalStylesUserThemeJSON")
            .is_some_and(|flag| Value::from_json(flag.clone()).to_bool()),
        _ => false,
    }
}

/// The core title_save_pre (trim) and content_save_pre/excerpt_save_pre
/// (convert_invalid_entities) defaults; balanceTags refuses earlier.
pub(crate) fn sanitize_saved_text(name: &str, value: &[u8]) -> Vec<u8> {
    if name == "title" {
        let trim = |byte: &u8| matches!(byte, b' ' | b'\t' | b'\r' | b'\n' | 0 | 11);
        let start = value
            .iter()
            .position(|byte| !trim(byte))
            .unwrap_or(value.len());
        let end = value
            .iter()
            .rposition(|byte| !trim(byte))
            .map_or(start, |at| at + 1);
        return value[start..end].to_vec();
    }
    if !matches!(name, "content" | "excerpt") {
        return value.to_vec();
    }
    let replacements = [
        "&#8364;", "", "&#8218;", "&#402;", "&#8222;", "&#8230;", "&#8224;", "&#8225;", "&#710;",
        "&#8240;", "&#352;", "&#8249;", "&#338;", "", "&#381;", "", "", "&#8216;", "&#8217;",
        "&#8220;", "&#8221;", "&#8226;", "&#8211;", "&#8212;", "&#732;", "&#8482;", "&#353;",
        "&#8250;", "&#339;", "", "&#382;", "&#376;",
    ];
    let mut saved = Vec::new();
    let mut offset = 0;
    while offset < value.len() {
        if value[offset..].starts_with(b"&#1") && offset + 6 <= value.len() {
            let entity = &value[offset..offset + 6];
            if entity[3].is_ascii_digit() && entity[4].is_ascii_digit() && entity[5] == b';' {
                let number = 100 + (entity[3] - b'0') as usize * 10 + (entity[4] - b'0') as usize;
                if let Some(replacement) = number
                    .checked_sub(128)
                    .and_then(|index| replacements.get(index))
                {
                    saved.extend_from_slice(replacement.as_bytes());
                    offset += 6;
                    continue;
                }
            }
        }
        saved.push(value[offset]);
        offset += 1;
    }
    saved
}

pub(crate) fn local_datetime<C: RestContext>(
    ctx: &mut C,
    local: &[u8],
) -> Result<DateTime<FixedOffset>, RestError> {
    let local = std::str::from_utf8(local)
        .ok()
        .and_then(|value| NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S").ok())
        .ok_or_else(|| RestError::Unsupported("invalid local post datetime".into()))?;
    let zone = wprs_options::get(ctx, "timezone_string", None)?;
    if let Value::String(zone) = zone
        && !zone.is_empty()
    {
        let zone = std::str::from_utf8(&zone)
            .ok()
            .and_then(|zone| zone.parse::<chrono_tz::Tz>().ok())
            .ok_or_else(|| RestError::Unsupported("invalid site timezone".into()))?;
        return zone
            .from_local_datetime(&local)
            .single()
            .map(|date| date.fixed_offset())
            .ok_or_else(|| {
                RestError::Unsupported("ambiguous/nonexistent local post datetime".into())
            });
    }
    let offset = wprs_options::get(ctx, "gmt_offset", None)?;
    let hours = match offset {
        Value::Float(value) => value,
        Value::Int(value) => value as f64,
        Value::String(value) => std::str::from_utf8(&value)
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(f64::NAN),
        _ => f64::NAN,
    };
    if !hours.is_finite() {
        return unsupported("invalid site GMT offset");
    }
    FixedOffset::east_opt((hours * 3600.0) as i32)
        .and_then(|zone| zone.from_local_datetime(&local).single())
        .ok_or_else(|| RestError::Unsupported("invalid site GMT offset".into()))
}

pub(crate) fn site_time<C: RestContext>(ctx: &mut C, seconds: i64) -> Result<Vec<u8>, RestError> {
    let utc = DateTime::from_timestamp(seconds, 0)
        .ok_or_else(|| RestError::Unsupported("post time outside range".into()))?;
    let zone = wprs_options::get(ctx, "timezone_string", None)?;
    if let Value::String(zone) = zone
        && !zone.is_empty()
    {
        let zone = std::str::from_utf8(&zone)
            .ok()
            .and_then(|zone| zone.parse::<chrono_tz::Tz>().ok())
            .ok_or_else(|| RestError::Unsupported("invalid site timezone".into()))?;
        return Ok(utc
            .with_timezone(&zone)
            .format("%Y-%m-%d %H:%M:%S")
            .to_string()
            .into_bytes());
    }
    let offset = local_datetime(ctx, b"2000-01-01 00:00:00")?
        .offset()
        .local_minus_utc();
    Ok(wprs_php::date::gmdate_mysql(seconds + i64::from(offset)).into_bytes())
}

pub(crate) fn row_fields(row: &Row) -> Vec<(&str, Field)> {
    row.iter()
        .filter(|(name, _)| name != "ID")
        .map(|(name, value)| {
            (
                name.as_str(),
                Field::Text(value.clone().unwrap_or_default()),
            )
        })
        .collect()
}

pub(crate) fn set(row: &mut Row, name: &str, value: Vec<u8>) {
    if let Some((_, current)) = row.iter_mut().find(|(field, _)| field == name) {
        *current = Some(value);
    } else {
        row.push((name.to_string(), Some(value)));
    }
}

pub(crate) fn field(row: &Row, name: &str) -> Vec<u8> {
    row.iter()
        .find(|(field, _)| field == name)
        .and_then(|(_, value)| value.clone())
        .unwrap_or_default()
}

pub(crate) fn model_error(error: wprs_model::ModelError) -> RestError {
    match error {
        wprs_model::ModelError::Database => RestError::Database,
        error => RestError::Unsupported(error.to_string()),
    }
}
