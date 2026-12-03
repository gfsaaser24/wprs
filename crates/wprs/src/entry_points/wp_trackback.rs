//! `wp-trackback.php`: handles Trackbacks sent to WordPress, both directly
//! (`/wp-trackback.php`) and via `template-loader.php` (`/?p=1&tb=1`,
//! `/post-slug/trackback/`).

use crate::Ctx;
use wprs_feeds::Response;
use wprs_formatting::comment::addslashes;
use wprs_formatting::escaping::esc_xml;
use wprs_formatting::strings::wp_html_excerpt;
use wprs_formatting::text::{sanitize_text_field, sanitize_textarea_field};
use wprs_formatting::url::sanitize_url;
use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_model::comment_api::wp_maybe_disable_trackback_for_environment;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::QueryContext;
use wprs_query::wp_query::{WpQuery, post_id as query_post_id};
use wprs_theme::ThemeContext;
use wprs_theme::comment_tags::pings_open;

type Result<T> = std::result::Result<T, String>;

/// Uppercase encoding names in PHP 8.3 `mb_list_encodings()` that match
/// `in_array( strtoupper( $charset ), mb_list_encodings(), true )`.
const MB_UPPERCASE_ENCODINGS: &[&str] = &[
    "BASE64",
    "UUENCODE",
    "HTML-ENTITIES",
    "UCS-4",
    "UCS-4BE",
    "UCS-4LE",
    "UCS-2",
    "UCS-2BE",
    "UCS-2LE",
    "UTF-32",
    "UTF-32BE",
    "UTF-32LE",
    "UTF-16",
    "UTF-16BE",
    "UTF-16LE",
    "UTF-8",
    "UTF-7",
    "UTF7-IMAP",
    "ASCII",
    "EUC-JP",
    "SJIS",
    "EUC-JP-2004",
    "SJIS-2004",
    "CP932",
    "CP51932",
    "JIS",
    "ISO-2022-JP",
    "ISO-2022-JP-MS",
    "GB18030",
    "GB18030-2022",
    "ISO-8859-1",
    "ISO-8859-2",
    "ISO-8859-3",
    "ISO-8859-4",
    "ISO-8859-5",
    "ISO-8859-6",
    "ISO-8859-7",
    "ISO-8859-8",
    "ISO-8859-9",
    "ISO-8859-10",
    "ISO-8859-13",
    "ISO-8859-14",
    "ISO-8859-15",
    "ISO-8859-16",
    "EUC-CN",
    "CP936",
    "HZ",
    "EUC-TW",
    "BIG-5",
    "CP950",
    "EUC-KR",
    "UHC",
    "ISO-2022-KR",
    "CP866",
    "KOI8-R",
    "KOI8-U",
    "CP850",
    "ISO-2022-JP-2004",
    "ISO-2022-JP-MOBILE#KDDI",
    "CP50220",
    "CP50221",
    "CP50222",
];

const DEFAULT_CHARSET: &str = "ASCII, UTF-8, ISO-8859-1, JIS, EUC-JP, SJIS";

fn php_empty(bytes: &[u8]) -> bool {
    bytes.is_empty() || bytes == b"0"
}

fn set_xml_content_type(ctx: &mut Ctx, headers: &mut Vec<(String, String)>) -> Result<()> {
    let charset = match wprs_options::get(ctx, "blog_charset", None).map_err(|e| e.to_string())? {
        Value::String(s) => s,
        _ => return Err("non-string blog_charset".into()),
    };
    let content_type = format!("text/xml; charset={}", String::from_utf8_lossy(&charset));
    let mut replaced = false;
    for header in headers.iter_mut() {
        if header.0.eq_ignore_ascii_case("Content-Type") {
            header.1 = content_type.clone();
            replaced = true;
        }
    }
    if !replaced {
        headers.push(("Content-Type".into(), content_type));
    }
    Ok(())
}

/// `wp-trackback.php::trackback_response( $error = 0, $error_message = '' )`.
pub(crate) fn trackback_response(
    ctx: &mut Ctx,
    mut headers: Vec<(String, String)>,
    status: u16,
    error: bool,
    error_message: &[u8],
) -> Result<Response> {
    set_xml_content_type(ctx, &mut headers)?;
    let mut body = Vec::new();
    body.extend_from_slice(b"<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
    body.extend_from_slice(b"<response>\n");
    if error {
        let escaped = esc_xml(ctx, error_message)
            .map_err(|e| format!("{e:?}"))?
            .to_string_bytes();
        body.extend_from_slice(b"<error>1</error>\n");
        body.extend_from_slice(b"<message>");
        body.extend_from_slice(&escaped);
        body.extend_from_slice(b"</message>\n");
        body.extend_from_slice(b"</response>");
    } else {
        body.extend_from_slice(b"<error>0</error>\n");
        body.extend_from_slice(b"</response>");
    }
    Ok(Response {
        status,
        headers,
        body,
    })
}

/// Parse the `application/x-www-form-urlencoded` POST body for `wp-trackback.php`.
fn parse_post_body(ctx: &Ctx) -> Result<PhpArray> {
    if ctx.method != "POST" {
        return Ok(PhpArray::new());
    }
    let content_type = ctx
        .rest_body
        .1
        .as_ref()
        .and_then(|v| {
            v.split(|b| *b == b';')
                .next()
                .map(|v| v.trim_ascii().to_ascii_lowercase())
        })
        .unwrap_or_default();
    if content_type == b"application/x-www-form-urlencoded" {
        match wprs_php::functions::parse_str(&ctx.rest_body.0) {
            Some(post) => Ok(post),
            None => Err("array-valued trackback POST fields".into()),
        }
    } else if content_type.starts_with(b"multipart/") {
        Err("multipart trackback POST bodies".into())
    } else {
        Ok(PhpArray::new())
    }
}

fn normalize_charset(raw: &[u8]) -> String {
    if php_empty(raw) {
        return DEFAULT_CHARSET.to_owned();
    }
    let trimmed = wprs_php::functions::trim_default(raw);
    let upper: String = String::from_utf8_lossy(trimmed)
        .to_ascii_uppercase()
        .chars()
        .filter(|c| *c != ',' && *c != ' ')
        .collect();
    if MB_UPPERCASE_ENCODINGS.contains(&upper.as_str()) {
        upper
    } else {
        DEFAULT_CHARSET.to_owned()
    }
}

fn convert_to_utf8(input: &[u8], from_charset: &str) -> Result<Vec<u8>> {
    if input.is_empty() {
        return Ok(Vec::new());
    }
    if from_charset == DEFAULT_CHARSET || from_charset == "UTF-8" {
        // `sanitize_text_field` / `sanitize_textarea_field` already validated UTF-8
        // when `blog_charset` is UTF-8.
        if std::str::from_utf8(input).is_ok() {
            return Ok(input.to_vec());
        }
        // Fallback: treat bytes as ISO-8859-1.
        let mut out = Vec::with_capacity(input.len() * 2);
        for &b in input {
            let mut buf = [0u8; 4];
            out.extend_from_slice((b as char).encode_utf8(&mut buf).as_bytes());
        }
        return Ok(out);
    }
    if from_charset == "ASCII" {
        let mut out = Vec::with_capacity(input.len());
        for &b in input {
            out.push(if b < 0x80 { b } else { b'?' });
        }
        return Ok(out);
    }
    if from_charset == "ISO-8859-1" {
        let mut out = Vec::with_capacity(input.len() * 2);
        for &b in input {
            let mut buf = [0u8; 4];
            out.extend_from_slice((b as char).encode_utf8(&mut buf).as_bytes());
        }
        return Ok(out);
    }
    if input.is_ascii() {
        return Ok(input.to_vec());
    }
    Err(format!("trackback charset conversion from {from_charset}"))
}

/// Serve `wp-trackback.php` (GET or POST).
///
/// `entry` is `true` when requested directly at `/wp-trackback.php` (where
/// `wp-trackback.php` calls `wp( array( 'tb' => '1' ) )` without
/// `template_redirect`, so there are no `Link` headers), and `false` when
/// reached through `index.php` -> `template-loader.php` (`is_trackback()`).
pub(crate) fn serve(ctx: &mut Ctx, main: &WpQuery, entry: bool) -> Result<Response> {
    if entry && ctx.hooks().has("wp", None, None).to_bool() {
        return Err("wp action callbacks on wp-trackback.php".into());
    }

    // WP::send_headers() ran inside wp() BEFORE `wp_set_current_user( 0 )`.
    ctx.theme_state().main = Some(main.clone());
    let mut headers = wprs_theme::document_headers(ctx, main).map_err(|e| e.to_string())?;
    if entry {
        headers.retain(|(name, _)| name != "Link");
    }
    let status = if ctx.theme_state().sent_404 { 404 } else { 200 };

    // Always run as an unauthenticated user.
    ctx.current_user = 0;

    // Without truthy $_GET['tb_id'], $post_id is the integer prefix of the last
    // slash-separated segment of $_SERVER['REQUEST_URI'].
    let uri = ctx.request_uri.clone();
    let query_bytes = uri
        .iter()
        .position(|c| *c == b'?')
        .map_or(&b""[..], |at| &uri[at + 1..]);
    let tb_id = wprs_php::functions::parse_str(query_bytes)
        .and_then(|get| get.get(&Key::from_bytes(b"tb_id".to_vec())).cloned());
    let mut post_id = if tb_id.as_ref().is_some_and(Value::to_bool) {
        0
    } else {
        let last = uri.rsplit(|c| *c == b'/').next().unwrap_or_default();
        Value::String(last.to_vec()).to_int()
    };

    let post_fields = parse_post_body(ctx)?;
    let raw_field = |name: &str| -> Option<Vec<u8>> {
        match post_fields.get(&Key::from_bytes(name.as_bytes().to_vec())) {
            Some(Value::String(bytes)) => Some(bytes.clone()),
            _ => None,
        }
    };

    // PHP applies wp_magic_quotes() (addslashes) to $_POST before wp-trackback.php
    // runs. `url` and `charset` are not wp_unslash()'d before sanitization;
    // `title`, `excerpt`, and `blog_name` are wp_unslash()'d first.
    let trackback_url = match raw_field("url") {
        Some(raw) => sanitize_url(ctx, Value::String(addslashes(&raw)), Value::Null)
            .map_err(|e| format!("{e:?}"))?
            .to_string_bytes(),
        None => Vec::new(),
    };
    let charset_sanitized = match raw_field("charset") {
        Some(raw) => sanitize_text_field(ctx, Value::String(addslashes(&raw)))
            .map_err(|e| format!("{e:?}"))?
            .to_string_bytes(),
        None => Vec::new(),
    };
    let mut title = match raw_field("title") {
        Some(raw) => sanitize_text_field(ctx, Value::String(raw))
            .map_err(|e| format!("{e:?}"))?
            .to_string_bytes(),
        None => Vec::new(),
    };
    let mut excerpt = match raw_field("excerpt") {
        Some(raw) => sanitize_textarea_field(ctx, Value::String(raw))
            .map_err(|e| format!("{e:?}"))?
            .to_string_bytes(),
        None => Vec::new(),
    };
    let mut blog_name = match raw_field("blog_name") {
        Some(raw) => sanitize_text_field(ctx, Value::String(raw))
            .map_err(|e| format!("{e:?}"))?
            .to_string_bytes(),
        None => Vec::new(),
    };

    let charset = normalize_charset(&charset_sanitized);
    // No valid uses for UTF-7.
    if charset.contains("UTF-7") {
        return Ok(Response {
            status,
            headers,
            body: Vec::new(),
        });
    }

    let blog_charset =
        match wprs_options::get(ctx, "blog_charset", None).map_err(|e| e.to_string())? {
            Value::String(s) => s,
            _ => return Err("non-string blog_charset".into()),
        };
    if !blog_charset.eq_ignore_ascii_case(b"UTF-8") {
        return Err(format!(
            "trackback with non-UTF-8 blog_charset {}",
            String::from_utf8_lossy(&blog_charset)
        ));
    }
    title = convert_to_utf8(&title, &charset)?;
    excerpt = convert_to_utf8(&excerpt, &charset)?;
    blog_name = convert_to_utf8(&blog_name, &charset)?;

    // Escape values to use in the trackback.
    title = addslashes(&title);
    excerpt = addslashes(&excerpt);
    blog_name = addslashes(&blog_name);

    if main.flags.is_single || main.flags.is_page {
        post_id = main.posts.first().map_or(0, query_post_id);
    }

    if post_id == 0 {
        let msg = wprs_feeds::i18n::translate(ctx, "I really need an ID for this to work.")
            .unwrap_or_else(|_| "I really need an ID for this to work.".to_owned());
        return trackback_response(ctx, headers, status, true, msg.as_bytes());
    }

    if php_empty(&title) && php_empty(&trackback_url) && php_empty(&blog_name) {
        // If it doesn't look like a trackback at all: wp_redirect( get_permalink( $post_id ) ).
        let Some(post) = wprs_theme::comments::get_post(ctx, post_id).map_err(|e| e.to_string())?
        else {
            // get_permalink() returns false for a missing post, so wp_redirect( false )
            // returns false without sending a Location header.
            return Ok(Response {
                status,
                headers,
                body: Vec::new(),
            });
        };
        let location = wprs_feeds::content::get_permalink(ctx, &post).map_err(|e| e.to_string())?;
        let location = match apply_filters(
            ctx,
            "wp_redirect",
            Value::String(location.clone()),
            &[Value::Int(302)],
        ) {
            Value::String(filtered) if filtered == location => filtered,
            _ => return Err("filtered trackback redirects".into()),
        };
        if apply_filters(
            ctx,
            "wp_redirect_status",
            Value::Int(302),
            &[Value::String(location.clone())],
        ) != Value::Int(302)
        {
            return Err("filtered trackback redirect status".into());
        }
        if let Value::String(by) = apply_filters(
            ctx,
            "x_redirect_by",
            Value::String(b"WordPress".to_vec()),
            &[Value::Int(302), Value::String(location.clone())],
        ) {
            headers.push((
                "X-Redirect-By".into(),
                String::from_utf8_lossy(&by).into_owned(),
            ));
        }
        headers.push((
            "Location".into(),
            String::from_utf8_lossy(&location).into_owned(),
        ));
        return Ok(Response {
            status: 302,
            headers,
            body: Vec::new(),
        });
    }

    if !php_empty(&trackback_url) && !php_empty(&title) {
        // Default `pre_trackback_post` priority-10 callback:
        // wp_maybe_disable_trackback_for_environment().
        if let Some((_, msg)) = wp_maybe_disable_trackback_for_environment(ctx, b"production") {
            return trackback_response(ctx, headers, status, true, msg.as_bytes());
        }
        do_action(
            ctx,
            "pre_trackback_post",
            &[
                Value::Int(post_id),
                Value::String(trackback_url.clone()),
                Value::String(charset.into_bytes()),
                Value::String(title.clone()),
                Value::String(excerpt.clone()),
                Value::String(blog_name.clone()),
            ],
        );

        set_xml_content_type(ctx, &mut headers)?;

        let post = wprs_query::cache::get_post(ctx, post_id).map_err(|e| e.to_string())?;
        let open = pings_open(ctx, post.as_ref())
            .map_err(|e| e.to_string())?
            .to_bool();
        if !open {
            return trackback_response(
                ctx,
                headers,
                status,
                true,
                b"Sorry, trackbacks are closed for this item.",
            );
        }

        let title =
            wp_html_excerpt::<String>(&title, 250, b"&#8230;").map_err(|e| format!("{e:?}"))?;
        let excerpt =
            wp_html_excerpt::<String>(&excerpt, 252, b"&#8230;").map_err(|e| format!("{e:?}"))?;

        let mut comment_content = Vec::with_capacity(title.len() + excerpt.len() + 20);
        comment_content.extend_from_slice(b"<strong>");
        comment_content.extend_from_slice(&title);
        comment_content.extend_from_slice(b"</strong>\n\n");
        comment_content.extend_from_slice(&excerpt);

        let prefix = ctx.table_prefix();
        let escaped_url = String::from_utf8(wprs_db::esc_sql(&trackback_url))
            .map_err(|_| "non-UTF-8 trackback URL".to_string())?;
        let dupe = ctx
            .query_column(&format!(
                "SELECT comment_ID FROM {prefix}comments WHERE comment_post_ID = {post_id} AND comment_author_url = '{escaped_url}' LIMIT 1"
            ))
            .map_err(|e| e.to_string())?;
        if !dupe.is_empty() {
            return trackback_response(
                ctx,
                headers,
                status,
                true,
                b"There is already a ping from that URL for this post.",
            );
        }

        match crate::comment_post::insert_trackback(
            ctx,
            post_id,
            blog_name,
            trackback_url,
            comment_content,
        )? {
            Ok(trackback_id) => {
                do_action(ctx, "trackback_post", &[Value::Int(trackback_id)]);
                return trackback_response(ctx, headers, status, false, b"");
            }
            Err((message, die_status)) => {
                // wp-trackback.php calls header('Content-Type: text/xml; ...') before
                // wp_new_comment($commentdata), so wp_is_xml_request() is true and
                // wp_die($message, $status) dispatches through `wp_die_xml_handler`
                // -> `_xml_wp_die_handler`.
                let handler = apply_filters(
                    ctx,
                    "wp_die_xml_handler",
                    Value::String(b"_xml_wp_die_handler".to_vec()),
                    &[],
                );
                if handler.to_string_bytes() != b"_xml_wp_die_handler" {
                    return Err("custom wp_die_xml_handler callbacks".into());
                }
                let mut args = PhpArray::new();
                args.insert(
                    Key::from_bytes(b"response".to_vec()),
                    Value::Int(die_status),
                );
                args.insert(
                    Key::from_bytes(b"charset".to_vec()),
                    Value::String(blog_charset.clone()),
                );
                let body = wprs_php::functions_php::_xml_wp_die_handler(
                    &Value::String(message),
                    b"",
                    &Value::Array(args),
                    false,
                    true,
                    |c| c.to_vec(),
                );
                headers.retain(|(name, _)| {
                    !name.eq_ignore_ascii_case("Expires")
                        && !name.eq_ignore_ascii_case("Cache-Control")
                });
                set_xml_content_type(ctx, &mut headers)?;
                headers.push(("Expires".into(), "Wed, 11 Jan 1984 05:00:00 GMT".into()));
                headers.push((
                    "Cache-Control".into(),
                    "no-cache, must-revalidate, max-age=0, no-store, private".into(),
                ));
                return Ok(Response {
                    status: u16::try_from(die_status).unwrap_or(500),
                    headers,
                    body,
                });
            }
        }
    }

    // Partial POST (e.g. blog_name only, or url without title) neither redirects
    // nor records a trackback; wp-trackback.php exits cleanly with empty body.
    Ok(Response {
        status,
        headers,
        body: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use wprs_hooks::{Callback, Hooks};

    #[derive(Default)]
    struct TestHooks(Hooks<Self>);
    impl HookContext for TestHooks {
        fn hooks(&mut self) -> &mut Hooks<Self> {
            &mut self.0
        }
    }

    #[test]
    fn charset_normalization_matches_php() {
        assert_eq!(normalize_charset(b""), DEFAULT_CHARSET);
        assert_eq!(normalize_charset(b"0"), DEFAULT_CHARSET);
        assert_eq!(normalize_charset(b" utf-8 "), "UTF-8");
        assert_eq!(normalize_charset(b"utf-7"), "UTF-7");
        assert_eq!(normalize_charset(b"iso-8859-1, "), "ISO-8859-1");
        // Windows-1252 is mixed-case in mb_list_encodings(), so strtoupper fails match.
        assert_eq!(normalize_charset(b"Windows-1252"), DEFAULT_CHARSET);
        assert_eq!(normalize_charset(b"unknown-charset"), DEFAULT_CHARSET);
    }

    #[test]
    fn iso_8859_1_and_ascii_conversions() {
        assert_eq!(
            convert_to_utf8(b"caf\xe9", "ISO-8859-1").unwrap(),
            "café".as_bytes()
        );
        assert_eq!(
            convert_to_utf8("café".as_bytes(), "ASCII").unwrap(),
            b"caf??"
        );
        assert_eq!(
            convert_to_utf8("café".as_bytes(), "UTF-8").unwrap(),
            "café".as_bytes()
        );
    }

    #[test]
    fn disable_trackback_for_non_production_env() {
        let mut ctx = TestHooks::default();
        assert_eq!(
            wp_maybe_disable_trackback_for_environment(&mut ctx, b"production"),
            None
        );
        assert_eq!(
            wp_maybe_disable_trackback_for_environment(&mut ctx, b"staging"),
            Some((1, "Trackbacks are disabled in non-production environments."))
        );
        ctx.hooks().add(
            "wp_should_disable_pings_for_environment",
            "force_disable",
            10,
            Callback {
                function: Arc::new(|_, _| Value::Bool(true)),
                accepted_args: 2,
            },
        );
        assert_eq!(
            wp_maybe_disable_trackback_for_environment(&mut ctx, b"production"),
            Some((1, "Trackbacks are disabled in non-production environments."))
        );
    }
}
