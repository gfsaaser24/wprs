//! formatting.php::wp_rel_callback/wp_rel_nofollow/wp_rel_nofollow_callback/
//! wp_rel_ugc with link-template.php::wp_internal_hosts/wp_is_internal_link.
//! The home URL is supplied by the caller (it lives above this crate); it is
//! only asked for when PHP would call home_url().
use crate::comment::{addslashes, stripslashes};
use crate::escaping::{self, EscapeContext};
use crate::kses;
use crate::protocols::{self, ProtocolContext};
use crate::url_parse::wp_parse_url;
use wprs_hooks::apply_filters;
use wprs_php::functions::trim_default;
use wprs_php::{Key, PhpArray, Value};

const PHP_URL_SCHEME: i64 = 0;
const PHP_URL_HOST: i64 = 1;

#[derive(Debug)]
pub enum RelError<E> {
    /// The caller's home-URL lookup failed.
    Home(E),
    Unsupported(String),
}
impl<E: std::fmt::Display> std::fmt::Display for RelError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Home(error) => write!(f, "home_url lookup failed: {error}"),
            Self::Unsupported(part) => write!(f, "rel helper is not implemented: {part}"),
        }
    }
}
fn unsupported<E>(error: impl ToString) -> RelError<E> {
    RelError::Unsupported(error.to_string())
}

/// wp_internal_hosts. The PHP static cache is request-local, so it is
/// recomputed here; `home` returns home_url() for the default host.
pub fn internal_hosts<C: ProtocolContext, E>(
    ctx: &mut C,
    home: &mut impl FnMut(&mut C) -> Result<Vec<u8>, E>,
) -> Result<Vec<Vec<u8>>, RelError<E>> {
    let home = home(ctx).map_err(RelError::Home)?;
    let mut hosts = PhpArray::new();
    hosts.insert(Key::Int(0), wp_parse_url(&home, PHP_URL_HOST));
    let Value::Array(list) = apply_filters(ctx, "wp_internal_hosts", Value::Array(hosts), &[])
    else {
        return Err(unsupported("non-array wp_internal_hosts"));
    };
    let mut out: Vec<Vec<u8>> = Vec::new();
    for (_, host) in list.iter() {
        let Value::String(host) = host else {
            return Err(unsupported("non-string wp_internal_hosts entry"));
        };
        let host = host.to_ascii_lowercase();
        if !out.contains(&host) {
            out.push(host);
        }
    }
    Ok(out)
}

/// wp_is_internal_link: strict scheme and host membership.
pub fn is_internal_link<C: ProtocolContext, E>(
    ctx: &mut C,
    link: &[u8],
    home: &mut impl FnMut(&mut C) -> Result<Vec<u8>, E>,
) -> Result<bool, RelError<E>> {
    let link = link.to_ascii_lowercase();
    let protocols = protocols::allowed_protocols(ctx).map_err(unsupported)?;
    let scheme = wp_parse_url(&link, PHP_URL_SCHEME);
    if !protocols.iter().any(|(_, p)| *p == scheme) {
        return Ok(false);
    }
    let hosts = internal_hosts(ctx, home)?;
    Ok(matches!(wp_parse_url(&link, PHP_URL_HOST), Value::String(h) if hosts.contains(&h)))
}

fn field<'a>(attribute: &'a Value, name: &[u8]) -> Option<&'a Value> {
    match attribute {
        Value::Array(fields) => fields.get_bytes(name),
        _ => None,
    }
}
fn key_bytes(key: &Key) -> Vec<u8> {
    match key {
        Key::Int(n) => n.to_string().into_bytes(),
        Key::String(s) => s.clone(),
    }
}
fn replace_all(haystack: &[u8], needle: &[u8], with: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(haystack.len());
    let mut at = 0;
    while at < haystack.len() {
        if haystack[at..].starts_with(needle) {
            out.extend_from_slice(with);
            at += needle.len();
        } else {
            out.push(haystack[at]);
            at += 1;
        }
    }
    out
}
fn esc_attr<C: EscapeContext, E>(ctx: &mut C, text: &[u8]) -> Result<Vec<u8>, RelError<E>> {
    let escaped = escaping::esc_attr(ctx, text).map_err(|error| match error {
        escaping::EscapeError::Context(_) => unsupported("esc_attr blog_charset lookup failed"),
        escaping::EscapeError::Unsupported(part) => unsupported(part),
    })?;
    match escaped {
        Value::String(s) => Ok(s),
        _ => Err(unsupported("non-string attribute_escape result")),
    }
}

/// wp_rel_callback( $matches, $rel ): `inner` is `$matches[1]`.
pub fn wp_rel_callback<C: EscapeContext + ProtocolContext, E>(
    ctx: &mut C,
    inner: &[u8],
    rel: &[u8],
    home: &mut impl FnMut(&mut C) -> Result<Vec<u8>, E>,
) -> Result<Vec<u8>, RelError<E>> {
    let mut text = inner.to_vec();
    let allowed = protocols::allowed_protocols(ctx).map_err(unsupported)?;
    let mut atts = kses::hair(ctx, inner, &allowed).map_err(unsupported)?;
    let mut rel = rel.to_vec();
    if let Some(href) = atts.get_bytes(b"href") {
        let Some(Value::String(link)) = field(href, b"value") else {
            return Err(unsupported("non-string href value"));
        };
        let link = link.clone();
        if is_internal_link(ctx, &link, home)? {
            rel = trim_default(&replace_all(&rel, b"nofollow", b"")).to_vec();
        }
    }
    if let Some(existing) = atts.get_bytes(b"rel") {
        let Some(Value::String(value)) = field(existing, b"value") else {
            return Err(unsupported("non-string rel value"));
        };
        let mut parts: Vec<Vec<u8>> = Vec::new();
        for part in value.split(|&b| b == b' ').chain(rel.split(|&b| b == b' ')) {
            let part = trim_default(part).to_vec();
            if !parts.contains(&part) {
                parts.push(part);
            }
        }
        rel = parts.join(&b' ');
        atts.remove(&Key::String(b"rel".to_vec()));
        let mut html = Vec::new();
        for (name, value) in atts.iter() {
            html.extend_from_slice(&key_bytes(name));
            if matches!(field(value, b"vless"), Some(Value::String(v)) if v == b"y") {
                html.push(b' ');
            } else {
                let Some(Value::String(raw)) = field(value, b"value") else {
                    return Err(unsupported("non-string attribute value"));
                };
                let raw = raw.clone();
                html.extend_from_slice(b"=\"");
                html.extend_from_slice(&esc_attr(ctx, &raw)?);
                html.extend_from_slice(b"\" ");
            }
        }
        text = trim_default(&html).to_vec();
    }
    let mut out = b"<a ".to_vec();
    out.extend_from_slice(&text);
    if Value::String(rel.clone()).to_bool() {
        out.extend_from_slice(b" rel=\"");
        out.extend_from_slice(&esc_attr(ctx, &rel)?);
        out.push(b'"');
    }
    out.push(b'>');
    Ok(out)
}

/// wp_rel_nofollow_callback (deprecated alias of wp_rel_callback with "nofollow").
pub fn wp_rel_nofollow_callback<C: EscapeContext + ProtocolContext, E>(
    ctx: &mut C,
    inner: &[u8],
    home: &mut impl FnMut(&mut C) -> Result<Vec<u8>, E>,
) -> Result<Vec<u8>, RelError<E>> {
    wp_rel_callback(ctx, inner, b"nofollow", home)
}

fn add_rel<C: EscapeContext + ProtocolContext, E>(
    ctx: &mut C,
    text: &[u8],
    rel: &[u8],
    home: &mut impl FnMut(&mut C) -> Result<Vec<u8>, E>,
) -> Result<Vec<u8>, RelError<E>> {
    let text = stripslashes(text);
    let mut failure = None;
    let (out, _) = wprs_php::pcre::preg_replace_callback(
        b"|<a (.+?)>|i",
        &text,
        None,
        |subject, groups, out| {
            if failure.is_some() {
                return;
            }
            let (start, end) = groups[1].expect("group 1");
            match wp_rel_callback(ctx, &subject[start..end], rel, home) {
                Ok(tag) => out.extend_from_slice(&tag),
                Err(error) => failure = Some(error),
            }
        },
    )
    .map_err(unsupported)?;
    if let Some(error) = failure {
        return Err(error);
    }
    Ok(addslashes(&out))
}

/// wp_rel_nofollow: unslash, add rel="nofollow" to every A tag, reslash.
pub fn wp_rel_nofollow<C: EscapeContext + ProtocolContext, E>(
    ctx: &mut C,
    text: &[u8],
    home: &mut impl FnMut(&mut C) -> Result<Vec<u8>, E>,
) -> Result<Vec<u8>, RelError<E>> {
    add_rel(ctx, text, b"nofollow", home)
}

/// wp_rel_ugc: unslash, add rel="nofollow ugc" to every A tag, reslash.
pub fn wp_rel_ugc<C: EscapeContext + ProtocolContext, E>(
    ctx: &mut C,
    text: &[u8],
    home: &mut impl FnMut(&mut C) -> Result<Vec<u8>, E>,
) -> Result<Vec<u8>, RelError<E>> {
    add_rel(ctx, text, b"nofollow ugc", home)
}

fn contains_ascii_ignore_case(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    haystack
        .windows(needle.len())
        .any(|w| w.eq_ignore_ascii_case(needle))
}

fn value_to_bytes<E>(value: &Value) -> Result<Vec<u8>, RelError<E>> {
    match value {
        Value::String(s) => Ok(s.clone()),
        Value::Null | Value::Bool(false) => Ok(Vec::new()),
        Value::Array(_) | Value::Object { .. } => {
            Err(unsupported("non-scalar wp_targeted_link_rel value"))
        }
        scalar => Ok(wprs_php::encode_stored(scalar).expect("scalar encoding")),
    }
}

/// wp-includes/formatting.php::wp_targeted_link_rel_callback.
/// `inner` is `$matches[1]` from `|<a\s([^>]*target\s*=[^>]*)>|i`.
pub fn wp_targeted_link_rel_callback<C: EscapeContext + ProtocolContext>(
    ctx: &mut C,
    inner: &[u8],
) -> Result<Vec<u8>, RelError<std::convert::Infallible>> {
    let original_link_html = inner;
    let unescaped_quote_re = wprs_php::pcre::compile(br#"/(^|[^\\])['"]/"#).map_err(unsupported)?;
    let is_escaped = !unescaped_quote_re
        .is_match(inner)
        .map_err(|e| unsupported(e.to_string()))?;
    let link_html = if is_escaped {
        wprs_php::pcre::preg_replace(br#"/\\(['"])/"#, b"$1", inner, None)
            .map_err(unsupported)?
            .0
    } else {
        inner.to_vec()
    };

    let allowed = protocols::allowed_protocols(ctx).map_err(unsupported)?;
    let mut atts = kses::hair(ctx, &link_html, &allowed).map_err(unsupported)?;

    let rel_val = apply_filters(
        ctx,
        "wp_targeted_link_rel",
        Value::String(b"noopener".to_vec()),
        &[Value::String(link_html)],
    );

    if !rel_val.to_bool() || atts.get_bytes(b"target").is_none() {
        let mut out = Vec::with_capacity(original_link_html.len() + 4);
        out.extend_from_slice(b"<a ");
        out.extend_from_slice(original_link_html);
        out.push(b'>');
        return Ok(out);
    }

    let mut rel = value_to_bytes(&rel_val)?;
    if let Some(existing) = atts.get_bytes(b"rel") {
        let Some(Value::String(existing_val)) = field(existing, b"value") else {
            return Err(unsupported("non-string rel value"));
        };
        let mut combined = Vec::with_capacity(existing_val.len() + 1 + rel.len());
        combined.extend_from_slice(existing_val);
        combined.push(b' ');
        combined.extend_from_slice(&rel);
        let mut parts: Vec<Vec<u8>> = Vec::new();
        for part in combined.split(|&b| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)) {
            if part.is_empty() {
                continue;
            }
            let p = part.to_vec();
            if !parts.contains(&p) {
                parts.push(p);
            }
        }
        rel = parts.join(&b' ');
    }

    let mut whole = b"rel=\"".to_vec();
    whole.extend_from_slice(&esc_attr(ctx, &rel)?);
    whole.push(b'"');

    let rel_key = Key::String(b"rel".to_vec());
    if let Some(Value::Array(rel_entry)) = atts.get_mut(&rel_key) {
        rel_entry.insert(Key::String(b"whole".to_vec()), Value::String(whole));
    } else {
        let mut rel_entry = PhpArray::new();
        rel_entry.insert(Key::String(b"whole".to_vec()), Value::String(whole));
        atts.insert(rel_key, Value::Array(rel_entry));
    }

    let mut wholes: Vec<Vec<u8>> = Vec::new();
    for (_, entry) in atts.iter() {
        if let Some(Value::String(w)) = field(entry, b"whole") {
            wholes.push(w.clone());
        }
    }
    let mut rendered = wholes.join(&b' ');
    if is_escaped {
        let mut escaped = Vec::with_capacity(rendered.len() + 8);
        for &b in &rendered {
            if b == b'\'' || b == b'"' {
                escaped.push(b'\\');
            }
            escaped.push(b);
        }
        rendered = escaped;
    }

    let mut out = Vec::with_capacity(rendered.len() + 4);
    out.extend_from_slice(b"<a ");
    out.extend_from_slice(&rendered);
    out.push(b'>');
    Ok(out)
}

/// wp-includes/formatting.php::wp_targeted_link_rel.
pub fn wp_targeted_link_rel<C: EscapeContext + ProtocolContext>(
    ctx: &mut C,
    text: &[u8],
) -> Result<Vec<u8>, RelError<std::convert::Infallible>> {
    if !contains_ascii_ignore_case(text, b"target")
        || !contains_ascii_ignore_case(text, b"<a ")
        || wprs_php::is_serialized(text, true)
    {
        return Ok(text.to_vec());
    }

    let script_and_style =
        wprs_php::pcre::compile(b"/<(script|style).*?<\\/\\1>/si").map_err(unsupported)?;
    let mut out = Vec::with_capacity(text.len());
    let mut last = 0usize;

    let process_html = |ctx: &mut C,
                        part: &[u8],
                        out: &mut Vec<u8>|
     -> Result<(), RelError<std::convert::Infallible>> {
        let mut failure = None;
        let (replaced, _) = wprs_php::pcre::preg_replace_callback(
            b"|<a\\s([^>]*target\\s*=[^>]*)>|i",
            part,
            None,
            |subject, groups, buf| {
                if failure.is_some() {
                    return;
                }
                let (start, end) = groups[1].expect("group 1");
                match wp_targeted_link_rel_callback(ctx, &subject[start..end]) {
                    Ok(tag) => buf.extend_from_slice(&tag),
                    Err(err) => failure = Some(err),
                }
            },
        )
        .map_err(unsupported)?;
        if let Some(err) = failure {
            return Err(err);
        }
        out.extend_from_slice(&replaced);
        Ok(())
    };

    for m in script_and_style.find_iter(text) {
        let m = m.map_err(|e| unsupported(e.to_string()))?;
        process_html(ctx, &text[last..m.start()], &mut out)?;
        out.extend_from_slice(&text[m.start()..m.end()]);
        last = m.end();
    }
    process_html(ctx, &text[last..], &mut out)?;
    Ok(out)
}

/// formatting.php::wp_init_targeted_link_rel_filters (deprecated 6.7.0, no-op).
pub fn wp_init_targeted_link_rel_filters() {}

/// formatting.php::wp_remove_targeted_link_rel_filters (deprecated 6.7.0, no-op).
pub fn wp_remove_targeted_link_rel_filters() {}
