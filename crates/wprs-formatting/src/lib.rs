#![forbid(unsafe_code)]
//! Source-backed formatting/sanitization ports; unported branches fail explicitly.
#[path = "formatting/accents.rs"]
pub mod accents;
#[path = "formatting/autop.rs"]
pub mod autop;
#[path = "formatting/balance.rs"]
pub mod balance;
#[path = "formatting/chars.rs"]
pub mod chars;
#[path = "default_filters.rs"]
pub mod comment;
pub mod compat_php;
#[path = "kses/css.rs"]
pub mod css;
#[path = "formatting/decode.rs"]
pub mod decode;
#[path = "formatting/deep.rs"]
pub mod deep;
pub mod deprecated;
#[path = "formatting/email.rs"]
pub mod email;
#[path = "formatting/emoji.rs"]
pub mod emoji;
#[path = "kses/entities.rs"]
pub mod entities;
#[path = "kses/entity_names.rs"]
mod entity_names;
#[path = "formatting/escaping.rs"]
pub mod escaping;
#[path = "blocks.rs"]
pub mod footnotes;
pub mod html401;
pub mod html_api;
#[path = "kses/policy.rs"]
pub mod kses;
pub mod links;
#[path = "functions/numbers.rs"]
pub mod numbers;
pub mod pomo;
#[path = "kses/protocols.rs"]
pub mod protocols;
pub mod query_arg;
pub mod rel;
#[path = "formatting/slug.rs"]
pub mod slug;
pub mod smilies;
#[path = "formatting/strings.rs"]
pub mod strings;
#[path = "formatting/text.rs"]
pub mod text;
#[path = "formatting/texturize.rs"]
pub mod texturize;
#[path = "formatting/time.rs"]
pub mod time;
#[path = "formatting/url.rs"]
pub mod url;
#[path = "functions/url_parse.rs"]
pub mod url_parse;
pub mod utf8;

use escaping::EscapeError;
use std::{error::Error, fmt};
use wprs_hooks::apply_filters;
use wprs_php::{Value, absint, encode_stored};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SanitizeError<E> {
    Unsupported(&'static str),
    Context(E),
}
impl<E: fmt::Display> fmt::Display for SanitizeError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported(part) => write!(f, "Option sanitizer is not implemented: {part}"),
            Self::Context(error) => write!(f, "Option sanitizer context failed: {error}"),
        }
    }
}
impl<E: Error + 'static> Error for SanitizeError<E> {}
/// Request adapters for settings that depend on installed site state.
pub trait OptionSanitizeContext: kses::KsesContext {
    fn setting_role_exists(&mut self, _role: &Value) -> Result<bool, SanitizeError<Self::Error>> {
        Err(SanitizeError::Unsupported("role lookup adapter"))
    }
    /// get_option( $option ): the value an invalid setting falls back to.
    fn setting_stored_value(&mut self, _option: &str) -> Result<Value, SanitizeError<Self::Error>> {
        Err(SanitizeError::Unsupported("stored setting lookup adapter"))
    }
}
fn php_bytes<E>(value: &Value) -> Result<Vec<u8>, SanitizeError<E>> {
    match value {
        Value::String(bytes) => Ok(bytes.clone()),
        Value::Array(_) => Ok(b"Array".to_vec()),
        Value::Object { .. } => Err(SanitizeError::Unsupported(
            "object-to-string diagnostic adapter",
        )),
        value => Ok(encode_stored(value).expect("scalar encoding is infallible")),
    }
}

// Fresh schemas use utf8mb4 longtext. Invalid text needs the source's settings
// error fallback; refuse before a caller can write partially sanitized data.
fn setting_text<E>(value: &Value) -> Result<&[u8], SanitizeError<E>> {
    let Value::String(bytes) = value else {
        return Err(SanitizeError::Unsupported(
            "setting string-coercion diagnostic adapter",
        ));
    };
    std::str::from_utf8(bytes).map_err(|_| {
        SanitizeError::Unsupported("invalid setting column text diagnostic adapter")
    })?;
    Ok(bytes)
}
fn structure_tag(bytes: &[u8]) -> bool {
    bytes.iter().enumerate().any(|(i, byte)| {
        if *byte != b'%' {
            return false;
        }
        let tail = &bytes[i + 1..];
        tail.iter()
            .position(|b| *b == b'%' || *b == b'/')
            .is_some_and(|end| end > 0 && tail[end] == b'%')
    })
}

/// wp-includes/formatting.php::sanitize_option. Numeric/charset/status branches,
/// valid email settings, site names/descriptions, URL settings and custom-option filters are ported.
/// language, timezone and role branches return explicit errors until implemented.
pub fn sanitize_option<C: OptionSanitizeContext>(
    ctx: &mut C,
    option: &str,
    value: Value,
) -> Result<Value, SanitizeError<C::Error>> {
    let original = value.clone();
    let value = match option {
        "thumbnail_size_w"
        | "thumbnail_size_h"
        | "medium_size_w"
        | "medium_size_h"
        | "medium_large_size_w"
        | "medium_large_size_h"
        | "large_size_w"
        | "large_size_h"
        | "mailserver_port"
        | "comment_max_links"
        | "page_on_front"
        | "page_for_posts"
        | "rss_excerpt_length"
        | "default_category"
        | "default_email_category"
        | "default_link_category"
        | "close_comments_days_old"
        | "comments_per_page"
        | "thread_comments_depth"
        | "users_can_register"
        | "start_of_week"
        | "site_icon"
        | "fileupload_maxk" => absint(&value),
        "posts_per_page" | "posts_per_rss" => {
            let number = value.to_int();
            if number == 0 {
                Value::Int(1)
            } else if number < -1 {
                absint(&value)
            } else {
                Value::Int(number)
            }
        }
        "default_ping_status" | "default_comment_status" => {
            if php_bytes(&value)? == b"0" || value == Value::String(Vec::new()) {
                Value::String(b"closed".to_vec())
            } else {
                value
            }
        }
        "blog_charset" => {
            let bytes = if let Value::String(bytes) = value {
                bytes
                    .into_iter()
                    .filter(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                    .collect()
            } else {
                Vec::new()
            };
            Value::String(bytes)
        }
        "blog_public" => Value::Int(if matches!(value, Value::Null) {
            1
        } else {
            value.to_int()
        }),
        "gmt_offset" => Value::String(if value.numeric_value().is_some() {
            php_bytes(&value)?
                .into_iter()
                .filter(|b| b.is_ascii_digit() || matches!(b, b':' | b'.' | b'-'))
                .collect()
        } else {
            Vec::new()
        }),
        "admin_email" | "new_admin_email" => {
            let Value::String(bytes) = &value else {
                return Err(SanitizeError::Unsupported(
                    "email column encoding/type diagnostic adapter",
                ));
            };
            // These supported database configurations store utf8mb4. Invalid
            // UTF-8 requires wpdb's diagnostic/fallback path, still unported.
            std::str::from_utf8(bytes).map_err(|_| {
                SanitizeError::Unsupported("invalid email column text diagnostic adapter")
            })?;
            let sanitized = email::sanitize_email(ctx, bytes);
            let Value::String(bytes) = &sanitized else {
                return Err(SanitizeError::Unsupported(
                    "non-string sanitized email diagnostic adapter",
                ));
            };
            if !email::is_email(ctx, bytes).to_bool() {
                return Err(SanitizeError::Unsupported(
                    "invalid email setting diagnostic adapter",
                ));
            }
            sanitized
        }
        "blogname" | "blogdescription" => {
            // Fresh wprs schemas use utf8mb4 with longtext option_value. Valid
            // UTF-8 therefore survives column stripping unchanged. Changed text
            // requires emoji retry/settings-error adapters, still explicit.
            if let Value::String(bytes) = &value {
                std::str::from_utf8(bytes).map_err(|_| {
                    SanitizeError::Unsupported(
                        "invalid site-name column text/emoji retry diagnostic adapter",
                    )
                })?;
            }
            escaping::esc_html_value(ctx, value).map_err(|error| match error {
                EscapeError::Context(error) => SanitizeError::Context(error),
                EscapeError::Unsupported(part) => SanitizeError::Unsupported(part),
            })?
        }
        "home" | "siteurl" => {
            let Value::String(bytes) = &value else {
                return Err(SanitizeError::Unsupported(
                    "URL setting string-coercion diagnostic adapter",
                ));
            };
            std::str::from_utf8(bytes).map_err(|_| {
                SanitizeError::Unsupported("invalid URL column text diagnostic adapter")
            })?;
            // PHP's unanchored http(s?)://(.+) expression excludes LF from dot.
            let valid = (0..bytes.len()).any(|i| {
                [b"http://".as_slice(), b"https://"].iter().any(|scheme| {
                    bytes[i..]
                        .get(..scheme.len())
                        .is_some_and(|v| v.eq_ignore_ascii_case(scheme))
                        && bytes.get(i + scheme.len()).is_some_and(|b| *b != b'\n')
                })
            });
            if !valid {
                return Err(SanitizeError::Unsupported(
                    "invalid URL setting diagnostic adapter",
                ));
            }
            url::sanitize_url(ctx, value, Value::Null)
                .map_err(|e| SanitizeError::Unsupported(e.0))?
        }
        "ping_sites" => {
            let Value::String(bytes) = value else {
                return Err(SanitizeError::Unsupported(
                    "ping sites string-coercion diagnostic adapter",
                ));
            };
            let mut sites = Vec::new();
            for line in bytes.split(|b| *b == b'\n') {
                let line = protocols::trim(line);
                if line.is_empty() || line == b"0" {
                    continue;
                }
                let result = url::sanitize_url(ctx, Value::String(line.to_vec()), Value::Null)
                    .map_err(|e| SanitizeError::Unsupported(e.0))?;
                if result.to_bool() {
                    sites.push(php_bytes(&result)?);
                }
            }
            Value::String(sites.join(&b'\n'))
        }
        "permalink_structure" | "category_base" | "tag_base" => {
            setting_text(&value)?;
            let clean = url::sanitize_url(ctx, value, Value::Null)
                .map_err(|e| SanitizeError::Unsupported(e.0))?;
            if matches!(clean, Value::Null | Value::Array(_) | Value::Object { .. }) {
                return Err(SanitizeError::Unsupported(
                    "path sanitizer filter string-coercion diagnostic adapter",
                ));
            }
            let clean = protocols::replace_all(&php_bytes(&clean)?, b"http://", b"");
            if option == "permalink_structure" && !clean.is_empty() && !structure_tag(&clean) {
                return Err(SanitizeError::Unsupported(
                    "missing permalink structure tag diagnostic adapter",
                ));
            }
            Value::String(clean)
        }
        "moderation_keys" | "disallowed_keys" => {
            let bytes = setting_text(&value)?;
            let mut lines = Vec::new();
            let mut seen = std::collections::HashSet::new();
            for line in bytes.split(|b| *b == b'\n').map(protocols::trim) {
                if !line.is_empty() && line != b"0" && seen.insert(line) {
                    lines.push(line);
                }
            }
            Value::String(lines.join(&b'\n'))
        }
        "date_format" | "time_format" | "mailserver_url" | "mailserver_login"
        | "mailserver_pass" | "upload_path" => {
            let text = wprs_php::tags::strip_tags(setting_text(&value)?);
            Value::String(kses::data(ctx, &text).map_err(|error| match error {
                EscapeError::Context(error) => SanitizeError::Context(error),
                EscapeError::Unsupported(part) => SanitizeError::Unsupported(part),
            })?)
        }
        "default_role" => {
            if !ctx.setting_role_exists(&value)?
                && ctx.setting_role_exists(&Value::String(b"subscriber".to_vec()))?
            {
                Value::String(b"subscriber".to_vec())
            } else {
                value
            }
        }
        "timezone_string" if !value.to_bool() => value,
        // in_array( $value, timezone_identifiers_list( DateTimeZone::ALL_WITH_BC ), true ):
        // the IANA names with their backward-compatible links. An invalid
        // zone keeps the stored value (add_settings_error() is admin-only).
        "timezone_string" => match &value {
            Value::String(zone)
                if std::str::from_utf8(zone)
                    .ok()
                    .is_some_and(|zone| zone.parse::<chrono_tz::Tz>().is_ok()) =>
            {
                value
            }
            _ => ctx.setting_stored_value(option)?,
        },
        // An empty language is kept without get_available_languages().
        "WPLANG" if !value.to_bool() => value,
        "WPLANG" | "illegal_names" | "limited_email_domains" | "banned_email_domains" => {
            return Err(SanitizeError::Unsupported(
                "dependent core setting sanitizer",
            ));
        }
        _ => value,
    };
    Ok(apply_filters(
        ctx,
        &format!("sanitize_option_{option}"),
        value,
        &[Value::String(option.as_bytes().to_vec()), original],
    ))
}
