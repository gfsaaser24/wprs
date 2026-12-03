//! Port of remaining `wp-includes/feed.php` template-tag and Atom/RSS2 helper functions:
//! `get_default_feed`, `feed_content_type`, `prep_atom_text_construct`, `the_title_rss`,
//! `the_content_feed`, `comments_link_feed`, `comment_author_rss`, `the_category_rss`,
//! `atom_enclosure`, `atom_site_icon`, `rss2_site_icon`, `self_link`.

use crate::{FeedContext, FeedError, content, rss2};
use wprs_formatting::chars::convert_chars;
use wprs_hooks::apply_filters;
use wprs_php::Value;
use wprs_query::Row;

/// `feed.php::get_default_feed()`
pub fn get_default_feed<C: FeedContext>(ctx: &mut C) -> Vec<u8> {
    rss2::get_default_feed(ctx)
}

/// `feed.php::feed_content_type( $type = '' )`
pub fn feed_content_type<C: FeedContext>(ctx: &mut C, feed_type: &str) -> Vec<u8> {
    let resolved = if feed_type.is_empty() {
        String::from_utf8_lossy(&get_default_feed(ctx)).into_owned()
    } else {
        feed_type.to_string()
    };
    let ct = match resolved.as_str() {
        "rss" | "rss2" => "application/rss+xml",
        "rss-http" => "text/xml",
        "atom" => "application/atom+xml",
        "rdf" => "application/rdf+xml",
        _ => "application/octet-stream",
    };
    apply_filters(
        ctx,
        "feed_content_type",
        Value::String(ct.as_bytes().to_vec()),
        &[Value::String(resolved.into_bytes())],
    )
    .to_string_bytes()
}

/// `feed.php::prep_atom_text_construct( $data )`
///
/// Determines `['text' | 'xhtml' | 'html', formatted_value]` per RFC 4287 §3.1.
pub fn prep_atom_text_construct(data: &str) -> (&'static str, String) {
    if !data.contains('<') && !data.contains('&') {
        return ("text", data.to_string());
    }
    if is_well_formed_xml_fragment(data) {
        if !data.contains('<') {
            ("text", data.to_string())
        } else {
            (
                "xhtml",
                format!("<div xmlns='http://www.w3.org/1999/xhtml'>{data}</div>"),
            )
        }
    } else if !data.contains("]]>") {
        ("html", format!("<![CDATA[{data}]]>"))
    } else {
        ("html", htmlspecialchars_php8(data))
    }
}

/// `feed.php::the_title_rss()`
pub fn the_title_rss<C: FeedContext>(ctx: &mut C, post: &Row) -> Result<Vec<u8>, FeedError> {
    content::get_the_title_rss(ctx, post)
}

/// `feed.php::the_content_feed( $feed_type = null )`
pub fn the_content_feed<C: FeedContext>(
    ctx: &mut C,
    post: &Row,
    feed_type: Option<&[u8]>,
) -> Result<Vec<u8>, FeedError> {
    let default = get_default_feed(ctx);
    let ft = feed_type.filter(|b| !b.is_empty()).unwrap_or(&default);
    content::get_the_content_feed(ctx, post, ft)
}

/// `feed.php::comments_link_feed()`
pub fn comments_link_feed<C: FeedContext>(ctx: &mut C, post: &Row) -> Result<Vec<u8>, FeedError> {
    rss2::comments_link_feed(ctx, post)
}

/// `feed.php::comment_author_rss()`
pub fn comment_author_rss<C: FeedContext>(ctx: &mut C, raw_author: &[u8]) -> Vec<u8> {
    rss2::get_comment_author_rss(ctx, raw_author)
}

/// `feed.php::the_category_rss( $type = null )`
pub fn the_category_rss<C: FeedContext>(
    ctx: &mut C,
    post: &Row,
    feed_type: Option<&str>,
) -> Result<Vec<u8>, FeedError> {
    let default = String::from_utf8_lossy(&get_default_feed(ctx)).into_owned();
    let kind = match feed_type.filter(|s| !s.is_empty()).unwrap_or(&default) {
        "rdf" => rss2::FeedKind::Rdf,
        "atom" => rss2::FeedKind::Atom,
        "rss" => rss2::FeedKind::Rss,
        _ => rss2::FeedKind::Rss2,
    };
    rss2::categories(ctx, post, kind)
}

/// `feed.php::atom_enclosure()`
pub fn atom_enclosure<C: FeedContext>(ctx: &mut C, post: &Row) -> Result<Vec<u8>, FeedError> {
    rss2::atom_enclosure(ctx, post)
}

/// `feed.php::atom_site_icon()`
pub fn atom_site_icon(site_icon_url: Option<&str>) -> String {
    let Some(url) = site_icon_url.filter(|u| !u.is_empty()) else {
        return String::new();
    };
    let converted_bytes = convert_chars(url.as_bytes()).unwrap_or_else(|_| url.as_bytes().to_vec());
    let converted = String::from_utf8_lossy(&converted_bytes).into_owned();
    format!("<icon>{converted}</icon>\n")
}

/// `feed.php::rss2_site_icon()`
pub fn rss2_site_icon(site_icon_url: Option<&str>, rss_title: &str, blog_url_rss: &str) -> String {
    let Some(url) = site_icon_url.filter(|u| !u.is_empty()) else {
        return String::new();
    };
    let converted_bytes = convert_chars(url.as_bytes()).unwrap_or_else(|_| url.as_bytes().to_vec());
    let converted = String::from_utf8_lossy(&converted_bytes).into_owned();
    format!(
        "\n<image>\n\t<url>{converted}</url>\n\t<title>{rss_title}</title>\n\t<link>{blog_url_rss}</link>\n\t<width>32</width>\n\t<height>32</height>\n</image> \n"
    )
}

/// `feed.php::self_link()`
pub fn self_link<C: FeedContext>(ctx: &mut C) -> Result<Vec<u8>, FeedError> {
    rss2::self_link(ctx)
}

fn htmlspecialchars_php8(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#039;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            other => out.push(other),
        }
    }
    out
}

/// Strict XML well-formedness check for `<div>{data}</div>` matching PHP's expat `xml_parse`.
fn is_well_formed_xml_fragment(data: &str) -> bool {
    let wrapped = format!("<div>{data}</div>");
    let bytes = wrapped.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut stack: Vec<String> = Vec::new();

    while i < len {
        match bytes[i] {
            b'<' => {
                if wrapped[i..].starts_with("<!--") {
                    let Some(end) = wrapped[i + 4..].find("-->") else {
                        return false;
                    };
                    if wrapped[i + 4..i + 4 + end].contains("--") {
                        return false;
                    }
                    i = i + 4 + end + 3;
                } else if wrapped[i..].starts_with("<![CDATA[") {
                    let Some(end) = wrapped[i + 9..].find("]]>") else {
                        return false;
                    };
                    i = i + 9 + end + 3;
                } else {
                    let Some(gt) = wrapped[i + 1..].find('>') else {
                        return false;
                    };
                    let inner = &wrapped[i + 1..i + 1 + gt];
                    if inner.contains('<') {
                        return false;
                    }
                    i = i + 1 + gt + 1;
                    if let Some(close) = inner.strip_prefix('/') {
                        let name = close.trim();
                        if stack.pop().as_deref() != Some(name) {
                            return false;
                        }
                    } else {
                        let self_closing = inner.ends_with('/');
                        let body = if self_closing {
                            inner[..inner.len() - 1].trim()
                        } else {
                            inner.trim()
                        };
                        let name_end = body.find(char::is_whitespace).unwrap_or(body.len());
                        let name = &body[..name_end];
                        if name.is_empty()
                            || !name.bytes().all(|b| {
                                b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':' | b'.')
                            })
                        {
                            return false;
                        }
                        if !validate_xml_attrs(body[name_end..].trim()) {
                            return false;
                        }
                        if !self_closing {
                            stack.push(name.to_string());
                        }
                    }
                }
            }
            b'&' => {
                let Some(semi) = wrapped[i + 1..].find(';') else {
                    return false;
                };
                let ent = &wrapped[i + 1..i + 1 + semi];
                if !is_valid_xml_entity(ent) {
                    return false;
                }
                i = i + 1 + semi + 1;
            }
            _ => {
                if wrapped[i..].starts_with("]]>") {
                    return false;
                }
                i += 1;
            }
        }
    }
    stack.is_empty()
}

fn validate_xml_attrs(mut s: &str) -> bool {
    while !s.is_empty() {
        let Some(eq) = s.find('=') else {
            return false;
        };
        let key = s[..eq].trim();
        if key.is_empty()
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':' | b'.'))
        {
            return false;
        }
        let rest = s[eq + 1..].trim_start();
        let Some(q) = rest
            .as_bytes()
            .first()
            .copied()
            .filter(|&b| b == b'"' || b == b'\'')
        else {
            return false;
        };
        let after_q = &rest[1..];
        let Some(close) = after_q.find(q as char) else {
            return false;
        };
        let val = &after_q[..close];
        if val.contains('<') {
            return false;
        }
        s = after_q[close + 1..].trim_start();
    }
    true
}

fn is_valid_xml_entity(ent: &str) -> bool {
    if matches!(ent, "amp" | "lt" | "gt" | "quot" | "apos") {
        return true;
    }
    if let Some(hex) = ent.strip_prefix("#x") {
        return !hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit());
    }
    if let Some(dec) = ent.strip_prefix('#') {
        return !dec.is_empty() && dec.bytes().all(|b| b.is_ascii_digit());
    }
    false
}
