//! functions.php::add_query_arg, build_query/_http_build_query and
//! formatting.php::urlencode_deep over PHP byte strings.
use std::fmt;
use wprs_hooks::HookContext;
use wprs_php::{Key, PhpArray, Value};

/// A query-argument input outside the ported subset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryArgError(pub &'static str);
impl fmt::Display for QueryArgError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for QueryArgError {}

const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";

/// PHP urlencode.
pub fn urlencode(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    for &c in bytes {
        if c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.') {
            out.push(c);
        } else if c == b' ' {
            out.push(b'+');
        } else {
            out.extend_from_slice(&[
                b'%',
                HEX_UPPER[(c >> 4) as usize],
                HEX_UPPER[(c & 0x0f) as usize],
            ]);
        }
    }
    out
}

/// PHP rawurlencode.
pub fn rawurlencode(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    for &c in bytes {
        if c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.' | b'~') {
            out.push(c);
        } else {
            out.extend_from_slice(&[
                b'%',
                HEX_UPPER[(c >> 4) as usize],
                HEX_UPPER[(c & 0x0f) as usize],
            ]);
        }
    }
    out
}

fn scalar_text(value: &Value) -> Result<Option<Vec<u8>>, QueryArgError> {
    Ok(match value {
        Value::Null => None,
        Value::Bool(false) => Some(b"0".to_vec()),
        Value::Bool(true) => Some(b"1".to_vec()),
        Value::Int(n) => Some(n.to_string().into_bytes()),
        Value::String(s) => Some(s.clone()),
        _ => return Err(QueryArgError("nested query arguments in URL builders")),
    })
}

/// formatting.php::urlencode_deep for a flat array of scalars.
pub fn urlencode_flat(array: &PhpArray) -> Result<PhpArray, QueryArgError> {
    let mut out = PhpArray::new();
    for (key, value) in array.iter() {
        let encoded = match value {
            Value::String(s) => Value::String(urlencode(s)),
            Value::Int(n) => Value::String(n.to_string().into_bytes()),
            Value::Array(inner) => Value::Array(urlencode_flat(inner)?),
            Value::Object { .. } => {
                return Err(QueryArgError("nested query arguments in urlencode_deep"));
            }
            // urlencode() of a non-string coerces to string: (string) false is ''.
            Value::Bool(false) => Value::String(Vec::new()),
            other => Value::String(urlencode(&scalar_text(other)?.unwrap_or_default())),
        };
        out.insert(key.clone(), encoded);
    }
    Ok(out)
}

/// functions.php::build_query (unencoded _http_build_query) for flat arrays.
pub fn build_query(qs: &PhpArray) -> Result<Vec<u8>, QueryArgError> {
    build_query_prefixed(qs, b"")
}

fn build_query_prefixed(qs: &PhpArray, prefix: &[u8]) -> Result<Vec<u8>, QueryArgError> {
    let mut parts: Vec<Vec<u8>> = Vec::new();
    for (key, value) in qs.iter() {
        let key = match key {
            Key::Int(n) => n.to_string().into_bytes(),
            Key::String(s) => s.clone(),
        };
        let key = if prefix.is_empty() {
            key
        } else {
            [prefix, b"%5B", &key, b"%5D"].concat()
        };
        if let Value::Array(inner) = value {
            parts.push(build_query_prefixed(inner, &key)?);
        } else if let Some(value) = scalar_text(value)? {
            parts.push([key.as_slice(), b"=", &value].concat());
        }
    }
    Ok(parts.join(&b'&'))
}

/// formatting.php::wp_parse_str: parses `input` with PHP's `parse_str`
/// semantics and passes the resulting array through the `wp_parse_str` filter.
pub fn wp_parse_str<C: HookContext>(ctx: &mut C, input: &[u8]) -> Value {
    let parsed = wprs_php::functions::parse_str_arrays(input);
    wprs_hooks::apply_filters(ctx, "wp_parse_str", Value::Array(parsed), &[])
}

/// Exact zero-regex equivalent of `preg_replace( '#=(&|$)#', '$1', $ret )`.
fn strip_empty_equals(input: &[u8]) -> Vec<u8> {
    let mut needs = false;
    for (i, &b) in input.iter().enumerate() {
        if b == b'=' && (i + 1 == input.len() || input[i + 1] == b'&') {
            needs = true;
            break;
        }
    }
    if !needs {
        return input.to_vec();
    }
    let mut out = Vec::with_capacity(input.len());
    for (i, &b) in input.iter().enumerate() {
        if b == b'=' && (i + 1 == input.len() || input[i + 1] == b'&') {
            continue;
        }
        out.push(b);
    }
    out
}

/// functions.php::add_query_arg with an explicit URL.
pub fn add_query_arg<C: HookContext>(
    ctx: &mut C,
    args: &[(Vec<u8>, Value)],
    uri: &[u8],
) -> Result<Vec<u8>, QueryArgError> {
    if ctx.hooks().has("wp_parse_str", None, None).to_bool() {
        return Err(QueryArgError("wp_parse_str filter callbacks"));
    }
    let (uri_no_frag, frag) = match uri.iter().position(|c| *c == b'#') {
        Some(at) => (&uri[..at], &uri[at..]),
        None => (uri, &[][..]),
    };
    let (protocol, rest): (&[u8], &[u8]) =
        if uri_no_frag.len() >= 7 && uri_no_frag[..7].eq_ignore_ascii_case(b"http://") {
            (b"http://", &uri_no_frag[7..])
        } else if uri_no_frag.len() >= 8 && uri_no_frag[..8].eq_ignore_ascii_case(b"https://") {
            (b"https://", &uri_no_frag[8..])
        } else {
            (b"", uri_no_frag)
        };
    let (base, query, add_qmark) = if let Some(at) = rest.iter().position(|c| *c == b'?') {
        (&rest[..=at], &rest[at + 1..], false)
    } else if !protocol.is_empty() || !rest.contains(&b'=') {
        (rest, &[][..], true)
    } else {
        (&[][..], rest, false)
    };
    let mut qs = if query.is_empty() {
        PhpArray::with_capacity(args.len())
    } else {
        let parsed = wprs_php::functions::parse_str_lists(query)
            .unwrap_or_else(|| wprs_php::functions::parse_str_arrays(query));
        urlencode_flat(&parsed)?
    };
    for (key, value) in args {
        if matches!(value, Value::Bool(false)) {
            qs.remove_bytes(key);
        } else {
            qs.insert(Key::from_bytes(key.clone()), value.clone());
        }
    }
    let ret = build_query(&qs)?;
    let ret = trim_byte(&ret, b'?');
    let ret = strip_empty_equals(ret);
    let mut out = Vec::with_capacity(
        protocol.len() + base.len() + usize::from(add_qmark) + ret.len() + frag.len(),
    );
    out.extend_from_slice(protocol);
    out.extend_from_slice(base);
    if add_qmark {
        out.push(b'?');
    }
    out.extend_from_slice(&ret);
    out.extend_from_slice(frag);
    while out.last() == Some(&b'?') {
        out.pop();
    }
    if wprs_php::contains_bytes(&out, b"?#") {
        Ok(replace_all(&out, b"?#", b"#"))
    } else {
        Ok(out)
    }
}

fn value_as_query_string(v: &Value) -> Vec<u8> {
    match v {
        Value::Null | Value::Bool(false) => Vec::new(),
        Value::Bool(true) => b"1".to_vec(),
        Value::Int(n) => n.to_string().into_bytes(),
        Value::Float(f) => format!("{f}").into_bytes(),
        Value::String(s) => s.clone(),
        Value::Array(_) => b"Array".to_vec(),
        Value::Object { .. } => Vec::new(),
    }
}

/// functions.php::_http_build_query( $data, $prefix = null, $sep = null, $key = '', $urlencode = true ).
pub fn _http_build_query(
    data: &Value,
    prefix: Option<&[u8]>,
    sep: Option<&[u8]>,
    key: &[u8],
    do_urlencode: bool,
) -> Vec<u8> {
    let entries: Vec<(Key, Value)> = match data {
        Value::Array(arr) => arr.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        Value::Object { properties, .. } => properties
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
        Value::Null => Vec::new(),
        other => vec![(Key::Int(0), other.clone())],
    };
    let sep_bytes = sep.unwrap_or(b"&");
    let key_non_empty = !key.is_empty() && key != b"0";
    let mut ret: Vec<Vec<u8>> = Vec::new();
    for (k, v) in entries {
        let mut k_bytes = match &k {
            Key::Int(n) => n.to_string().into_bytes(),
            Key::String(s) => s.clone(),
        };
        let k_is_int = matches!(k, Key::Int(_)) && !do_urlencode;
        if do_urlencode {
            k_bytes = urlencode(&k_bytes);
        }
        if k_is_int && let Some(pref) = prefix {
            let mut prefixed = pref.to_vec();
            prefixed.extend_from_slice(&k_bytes);
            k_bytes = prefixed;
        }
        if key_non_empty {
            k_bytes = [key, b"%5B", &k_bytes, b"%5D"].concat();
        }
        match v {
            Value::Null => continue,
            Value::Bool(false) => {
                let mut piece = k_bytes;
                piece.extend_from_slice(b"=0");
                ret.push(piece);
            }
            Value::Array(_) | Value::Object { .. } => {
                ret.push(_http_build_query(
                    &v,
                    Some(b""),
                    Some(sep_bytes),
                    &k_bytes,
                    do_urlencode,
                ));
            }
            other => {
                let raw = value_as_query_string(&other);
                let val = if do_urlencode { urlencode(&raw) } else { raw };
                ret.push([k_bytes.as_slice(), b"=", &val].concat());
            }
        }
    }
    ret.join(sep_bytes)
}

/// functions.php::remove_query_arg( $key, $query = false ) with an explicit URL.
pub fn remove_query_arg<C: HookContext>(
    ctx: &mut C,
    key: &Value,
    query: &[u8],
) -> Result<Vec<u8>, QueryArgError> {
    match key {
        Value::Array(keys) => {
            let mut current = query.to_vec();
            for (_, k) in keys.iter() {
                let kb = value_as_query_string(k);
                current = add_query_arg(ctx, &[(kb, Value::Bool(false))], &current)?;
            }
            Ok(current)
        }
        other => {
            let kb = value_as_query_string(other);
            add_query_arg(ctx, &[(kb, Value::Bool(false))], query)
        }
    }
}

/// PHP array_merge( $a, $b ): string keys overwrite, integer keys reindex from 0.
pub fn php_array_merge(a: &PhpArray, b: &PhpArray) -> PhpArray {
    let mut out = PhpArray::new();
    let mut next_int: i64 = 0;
    for arr in [a, b] {
        for (k, v) in arr.iter() {
            match k {
                Key::Int(_) => {
                    out.insert(Key::Int(next_int), v.clone());
                    next_int += 1;
                }
                Key::String(_) => {
                    out.insert(k.clone(), v.clone());
                }
            }
        }
    }
    out
}

/// functions.php::wp_parse_args( $args, $defaults = array() ).
pub fn wp_parse_args<C: HookContext>(ctx: &mut C, args: &Value, defaults: &Value) -> PhpArray {
    let parsed = match args {
        Value::Object { properties, .. } => properties.clone(),
        Value::Array(arr) => arr.clone(),
        other => match wp_parse_str(ctx, &value_as_query_string(other)) {
            Value::Array(arr) => arr,
            _ => PhpArray::new(),
        },
    };
    if let Value::Array(def) = defaults
        && !def.is_empty()
    {
        return php_array_merge(def, &parsed);
    }
    parsed
}

/// functions.php::wp_get_update_php_annotation().
pub fn wp_get_update_php_annotation<C: crate::url::UrlContext>(
    ctx: &mut C,
    env_url: Option<&[u8]>,
) -> Result<Vec<u8>, crate::protocols::ProtocolError> {
    let update_url = wprs_hooks::wp_get_update_php_url(ctx, env_url);
    let default_url = wprs_php::functions_php::wp_get_default_update_php_url().as_bytes();
    if matches!(&update_url, Value::String(s) if s.as_slice() == default_url) {
        return Ok(Vec::new());
    }
    let escaped = crate::url::esc_url(
        ctx,
        Value::String(default_url.to_vec()),
        Value::Null,
        Value::String(b"display".to_vec()),
    )?;
    let escaped_bytes = value_as_query_string(&escaped);
    let mut out = b"This resource is provided by your web host, and is specific to your site. For more information, <a href=\"".to_vec();
    out.extend_from_slice(&escaped_bytes);
    out.extend_from_slice(b"\" target=\"_blank\">see the official WordPress documentation</a>.");
    Ok(out)
}

/// functions.php::wp_update_php_annotation( $before, $after, $display ).
/// Returns `(return_value, echoed_bytes)`.
pub fn wp_update_php_annotation<C: crate::url::UrlContext>(
    ctx: &mut C,
    before: &[u8],
    after: &[u8],
    display: bool,
    env_url: Option<&[u8]>,
) -> Result<(Option<Vec<u8>>, Vec<u8>), crate::protocols::ProtocolError> {
    let annotation = wp_get_update_php_annotation(ctx, env_url)?;
    if !annotation.is_empty() {
        let mut full = Vec::with_capacity(before.len() + annotation.len() + after.len());
        full.extend_from_slice(before);
        full.extend_from_slice(&annotation);
        full.extend_from_slice(after);
        if display {
            return Ok((None, full));
        }
        return Ok((Some(full), Vec::new()));
    }
    Ok((None, Vec::new()))
}

/// functions.php::wp_direct_php_update_button().
pub fn wp_direct_php_update_button<C: crate::url::UrlContext>(
    ctx: &mut C,
    env_url: Option<&[u8]>,
) -> Result<Vec<u8>, crate::protocols::ProtocolError> {
    let direct = wprs_hooks::wp_get_direct_php_update_url(ctx, env_url);
    if !direct.to_bool() {
        return Ok(Vec::new());
    }
    let url_bytes = value_as_query_string(&direct);
    let escaped = crate::url::esc_url(
        ctx,
        Value::String(url_bytes),
        Value::Null,
        Value::String(b"display".to_vec()),
    )?;
    let escaped_bytes = value_as_query_string(&escaped);
    let mut out =
        b"<p class=\"button-container\"><a class=\"button button-primary\" href=\"".to_vec();
    out.extend_from_slice(&escaped_bytes);
    out.extend_from_slice(b"\" target=\"_blank\">Update PHP<span class=\"screen-reader-text\"> (opens in a new tab)</span><span aria-hidden=\"true\" class=\"dashicons dashicons-external\"></span></a></p>");
    Ok(out)
}

/// functions.php::wp_get_admin_notice( $message, $args = array() ).
pub fn wp_get_admin_notice<C: crate::escaping::EscapeContext>(
    ctx: &mut C,
    message: &[u8],
    args: &Value,
    wp_debug: bool,
) -> Result<Vec<u8>, crate::escaping::EscapeError<C::Error>> {
    let mut defaults = PhpArray::new();
    defaults.insert(Key::from_bytes(b"type".to_vec()), Value::String(Vec::new()));
    defaults.insert(Key::from_bytes(b"dismissible".to_vec()), Value::Bool(false));
    defaults.insert(Key::from_bytes(b"id".to_vec()), Value::String(Vec::new()));
    defaults.insert(
        Key::from_bytes(b"additional_classes".to_vec()),
        Value::Array(PhpArray::new()),
    );
    defaults.insert(
        Key::from_bytes(b"attributes".to_vec()),
        Value::Array(PhpArray::new()),
    );
    defaults.insert(
        Key::from_bytes(b"paragraph_wrap".to_vec()),
        Value::Bool(true),
    );
    let parsed = wp_parse_args(ctx, args, &Value::Array(defaults));
    let filtered_args = wprs_hooks::apply_filters(
        ctx,
        "wp_admin_notice_args",
        Value::Array(parsed),
        &[Value::String(message.to_vec())],
    );
    let args_arr = match &filtered_args {
        Value::Array(a) => a.clone(),
        _ => PhpArray::new(),
    };
    let mut id = Vec::new();
    if let Some(Value::String(id_val)) = args_arr.get_bytes(b"id") {
        let trimmed = wprs_php::functions::trim_default(id_val);
        if !trimmed.is_empty() {
            id.extend_from_slice(b"id=\"");
            id.extend_from_slice(trimmed);
            id.extend_from_slice(b"\" ");
        }
    }
    let mut classes = b"notice".to_vec();
    if let Some(Value::String(type_val)) = args_arr.get_bytes(b"type") {
        let trimmed = wprs_php::functions::trim_default(type_val);
        if trimmed.contains(&b' ') {
            wprs_hooks::doing_it_wrong(
                ctx,
                b"wp_get_admin_notice",
                b"The <code>type</code> key must be a string without spaces.",
                b"6.4.0",
                wp_debug,
            );
        }
        if !trimmed.is_empty() {
            classes.extend_from_slice(b" notice-");
            classes.extend_from_slice(trimmed);
        }
    }
    if matches!(args_arr.get_bytes(b"dismissible"), Some(Value::Bool(true))) {
        classes.extend_from_slice(b" is-dismissible");
    }
    if let Some(Value::Array(extra_classes)) = args_arr.get_bytes(b"additional_classes")
        && !extra_classes.is_empty()
    {
        classes.push(b' ');
        let parts: Vec<Vec<u8>> = extra_classes
            .iter()
            .map(|(_, v)| value_as_query_string(v))
            .collect();
        classes.extend_from_slice(&parts.join(&b' '));
    }
    let mut attributes = Vec::new();
    if let Some(Value::Array(attrs)) = args_arr.get_bytes(b"attributes")
        && !attrs.is_empty()
    {
        for (attr, val) in attrs.iter() {
            if let Value::Bool(b) = val {
                if *b {
                    attributes.push(b' ');
                    match attr {
                        Key::Int(i) => attributes.extend_from_slice(i.to_string().as_bytes()),
                        Key::String(s) => attributes.extend_from_slice(s),
                    }
                }
            } else if matches!(attr, Key::Int(_)) {
                let raw = value_as_query_string(val);
                let trimmed = wprs_php::functions::trim_default(&raw);
                let esc = crate::escaping::esc_attr(ctx, trimmed)?;
                attributes.push(b' ');
                attributes.extend_from_slice(&value_as_query_string(&esc));
            } else if val.to_bool() {
                let raw = value_as_query_string(val);
                let trimmed = wprs_php::functions::trim_default(&raw);
                let esc = crate::escaping::esc_attr(ctx, trimmed)?;
                attributes.push(b' ');
                if let Key::String(s) = attr {
                    attributes.extend_from_slice(s);
                }
                attributes.extend_from_slice(b"=\"");
                attributes.extend_from_slice(&value_as_query_string(&esc));
                attributes.push(b'"');
            }
        }
    }
    let wrapped_msg = if !matches!(
        args_arr.get_bytes(b"paragraph_wrap"),
        Some(Value::Bool(false))
    ) {
        [b"<p>".as_slice(), message, b"</p>"].concat()
    } else {
        message.to_vec()
    };
    let mut markup = Vec::new();
    markup.extend_from_slice(b"<div ");
    markup.extend_from_slice(&id);
    markup.extend_from_slice(b"class=\"");
    markup.extend_from_slice(&classes);
    markup.push(b'"');
    markup.extend_from_slice(&attributes);
    markup.push(b'>');
    markup.extend_from_slice(&wrapped_msg);
    markup.extend_from_slice(b"</div>");
    let final_val = wprs_hooks::apply_filters(
        ctx,
        "wp_admin_notice_markup",
        Value::String(markup),
        &[Value::String(wrapped_msg), filtered_args],
    );
    Ok(value_as_query_string(&final_val))
}

/// functions.php::wp_admin_notice( $message, $args = array() ).
pub fn wp_admin_notice<C: crate::kses::KsesContext>(
    ctx: &mut C,
    message: &[u8],
    args: &Value,
    wp_debug: bool,
) -> Result<Vec<u8>, crate::escaping::EscapeError<C::Error>> {
    wprs_hooks::do_action(
        ctx,
        "wp_admin_notice",
        &[Value::String(message.to_vec()), args.clone()],
    );
    let markup = wp_get_admin_notice(ctx, message, args, wp_debug)?;
    crate::kses::kses_post(ctx, &markup)
}

/// functions.php::wp_extract_urls( $content ).
pub fn wp_extract_urls(content: &[u8]) -> Vec<Vec<u8>> {
    // Exact regex from wp-includes/functions.php::wp_extract_urls (WordPress 7.1.4).
    const PATTERN: &[u8] = concat!(
        r#"#(["']?)("#,
        r#"(?:([\w-]+:)?//?)"#,
        r#"[^\s()<>]+"#,
        r#"[.]"#,
        r#"(?:"#,
        r#"\([\w\d]+\)|"#,
        r#"(?:"#,
        r#"[^`!()\[\]{}:'".,<>«»“”‘’\s]|"#,
        r#"(?:[:]\d+)?/?"#,
        r#")+"#,
        r#")"#,
        r#")\1#"#
    )
    .as_bytes();
    let Ok(matches) = wprs_php::pcre::preg_match_all(PATTERN, content) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for groups in matches {
        let Some((s, e)) = groups.get(2).copied().flatten() else {
            continue;
        };
        let decoded = crate::html401::html_entity_decode_quotes(&content[s..e]);
        let cleaned: Vec<u8> = decoded.into_iter().filter(|&b| b != b';').collect();
        if !out.contains(&cleaned) {
            out.push(cleaned);
        }
    }
    out
}

fn trim_byte(bytes: &[u8], byte: u8) -> &[u8] {
    let start = bytes.iter().position(|c| *c != byte).unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|c| *c != byte)
        .map_or(start, |e| e + 1);
    &bytes[start..end]
}

pub fn replace_all(text: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if text[i..].starts_with(from) {
            out.extend_from_slice(to);
            i += from.len();
        } else {
            out.push(text[i]);
            i += 1;
        }
    }
    out
}

/// wp-includes/functions.php::wp_get_raw_referer().
pub fn wp_get_raw_referer(request_referer: Option<&Value>, http_referer: Option<&Value>) -> Value {
    if let Some(val) = request_referer
        && val.to_bool()
        && matches!(val, Value::String(_))
    {
        return crate::deep::wp_unslash(val.clone());
    }
    if let Some(val) = http_referer
        && val.to_bool()
    {
        return crate::deep::wp_unslash(val.clone());
    }
    Value::Bool(false)
}

/// wp-includes/functions.php::wp_referer_field( $display = true ).
/// Returns `(returned_html, echoed_html)`.
pub fn wp_referer_field<C: crate::url::UrlContext>(
    ctx: &mut C,
    request_uri: &[u8],
    display: bool,
) -> Result<(Vec<u8>, Vec<u8>), String> {
    let request_url = remove_query_arg(
        ctx,
        &Value::String(b"_wp_http_referer".to_vec()),
        request_uri,
    )
    .map_err(|e| format!("{e:?}"))?;
    let escaped = crate::url::esc_url(
        ctx,
        Value::String(request_url),
        Value::Null,
        Value::String(b"display".to_vec()),
    )
    .map_err(|e| format!("{e:?}"))?;
    let escaped_bytes = value_as_query_string(&escaped);
    let mut field = b"<input type=\"hidden\" name=\"_wp_http_referer\" value=\"".to_vec();
    field.extend_from_slice(&escaped_bytes);
    field.extend_from_slice(b"\" />");
    let echoed = if display { field.clone() } else { Vec::new() };
    Ok((field, echoed))
}

fn sanitize_redirect_bytes(location: &[u8]) -> Vec<u8> {
    let strip = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0 | 8 | 0x0b);
    let start = location
        .iter()
        .position(|b| !strip(b))
        .unwrap_or(location.len());
    let end = location
        .iter()
        .rposition(|b| !strip(b))
        .map_or(start, |e| e + 1);
    let trimmed = &location[start..end.max(start)];
    let mut out = Vec::with_capacity(trimmed.len());
    for &b in trimmed {
        match b {
            b' ' => out.extend_from_slice(b"%20"),
            b if b.is_ascii_alphanumeric() || b"-~+_.?#=&;,/:%!*[]()@".contains(&b) => out.push(b),
            b if b >= 0x80 => {
                out.push(b'%');
                let hi = b >> 4;
                let lo = b & 0x0f;
                out.push(if hi < 10 { b'0' + hi } else { b'A' + (hi - 10) });
                out.push(if lo < 10 { b'0' + lo } else { b'A' + (lo - 10) });
            }
            _ => {}
        }
    }
    loop {
        let before = out.len();
        let mut next = Vec::with_capacity(out.len());
        let mut i = 0;
        while i < out.len() {
            if out[i] == b'%'
                && matches!(out.get(i + 1), Some(b'0'))
                && matches!(out.get(i + 2), Some(b'd' | b'a' | b'D' | b'A'))
            {
                i += 3;
            } else {
                next.push(out[i]);
                i += 1;
            }
        }
        out = next;
        if out.len() == before {
            return out;
        }
    }
}

/// Core `wp_validate_redirect( $location, false )` helper for referer functions.
pub fn wp_validate_redirect<C: HookContext>(
    ctx: &mut C,
    location: &[u8],
    request_uri: &[u8],
    home_url: &[u8],
) -> Option<Vec<u8>> {
    let mut url = sanitize_redirect_bytes(location);
    if url.starts_with(b"//") {
        let mut prefixed = b"http:".to_vec();
        prefixed.extend_from_slice(&url);
        url = prefixed;
    }
    let test = match url.iter().position(|&b| b == b'?') {
        Some(pos) if pos > 0 => &url[..pos],
        _ => &url[..],
    };
    let Value::Array(lp) = crate::url_parse::wp_parse_url(test, -1) else {
        return None;
    };
    let comp = |name: &[u8]| lp.get(&Key::from_bytes(name.to_vec()));
    if let Some(Value::String(scheme)) = comp(b"scheme")
        && scheme != b"http"
        && scheme != b"https"
    {
        return None;
    }
    let host = comp(b"host");
    if host.is_none()
        && let Some(Value::String(path)) = comp(b"path")
        && !path.is_empty()
        && path[0] != b'/'
    {
        let mut dir_path = Vec::new();
        if !request_uri.is_empty() {
            let mut ph = b"http://placeholder".to_vec();
            ph.extend_from_slice(request_uri);
            if let Value::String(mut p) = crate::url_parse::wp_parse_url(&ph, 5) {
                p.push(b'?');
                let dir = php_dirname(&p);
                dir_path = wprs_php::functions_php::wp_normalize_path(&dir);
            }
        }
        dir_path.push(b'/');
        let trimmed = dir_path
            .iter()
            .position(|&b| b != b'/')
            .map_or(&b""[..], |i| &dir_path[i..]);
        let mut joined = b"/".to_vec();
        joined.extend_from_slice(trimmed);
        joined.extend_from_slice(&url);
        url = joined;
    }
    if host.is_none()
        && (comp(b"scheme").is_some()
            || comp(b"user").is_some()
            || comp(b"pass").is_some()
            || comp(b"port").is_some())
    {
        return None;
    }
    for name in [b"user".as_slice(), b"pass", b"host"] {
        if let Some(Value::String(s)) = comp(name)
            && s.iter().any(|b| b":/?#@".contains(b))
        {
            return None;
        }
    }
    let home_host = match crate::url_parse::wp_parse_url(home_url, 1) {
        Value::String(s) => s,
        _ => Vec::new(),
    };
    let mut default_hosts = PhpArray::new();
    default_hosts.insert(Key::Int(0), Value::String(home_host.clone()));
    let lp_host_val = host.cloned().unwrap_or_else(|| Value::String(Vec::new()));
    let allowed = wprs_hooks::apply_filters(
        ctx,
        "allowed_redirect_hosts",
        Value::Array(default_hosts),
        &[lp_host_val],
    );
    if let Some(Value::String(h)) = host {
        let in_allowed = match &allowed {
            Value::Array(arr) => arr
                .iter()
                .any(|(_, v)| matches!(v, Value::String(s) if s.as_slice() == h.as_slice())),
            Value::String(s) => s.as_slice() == h.as_slice(),
            _ => false,
        };
        let home_lower: Vec<u8> = home_host.iter().map(|b| b.to_ascii_lowercase()).collect();
        if !in_allowed && home_lower != *h {
            return None;
        }
    }
    Some(url)
}

fn php_dirname(path: &[u8]) -> Vec<u8> {
    if path.is_empty() {
        return Vec::new();
    }
    let mut end = path.len();
    while end > 1 && path[end - 1] == b'/' {
        end -= 1;
    }
    if end == 1 && path[0] == b'/' {
        return b"/".to_vec();
    }
    match path[..end].iter().rposition(|&b| b == b'/') {
        None => b".".to_vec(),
        Some(0) => b"/".to_vec(),
        Some(mut slash) => {
            while slash > 1 && path[slash - 1] == b'/' {
                slash -= 1;
            }
            path[..slash].to_vec()
        }
    }
}

/// wp-includes/functions.php::wp_get_referer().
pub fn wp_get_referer<C: HookContext>(
    ctx: &mut C,
    request_referer: Option<&Value>,
    server_referer: Option<&Value>,
    request_uri: &[u8],
    home_url: &[u8],
) -> Value {
    let raw = wp_get_raw_referer(request_referer, server_referer);
    let Value::String(ref_bytes) = raw else {
        return Value::Bool(false);
    };
    if ref_bytes.is_empty() {
        return Value::Bool(false);
    }
    let unslashed_uri =
        crate::deep::wp_unslash(Value::String(request_uri.to_vec())).to_string_bytes();
    let mut full_uri = home_url.to_vec();
    full_uri.extend_from_slice(&unslashed_uri);
    if ref_bytes != unslashed_uri && ref_bytes != full_uri {
        return match wp_validate_redirect(ctx, &ref_bytes, request_uri, home_url) {
            Some(valid) => Value::String(valid),
            None => Value::Bool(false),
        };
    }
    Value::Bool(false)
}

/// wp-includes/functions.php::wp_get_original_referer().
pub fn wp_get_original_referer<C: HookContext>(
    ctx: &mut C,
    request_original_referer: Option<&Value>,
    request_uri: &[u8],
    home_url: &[u8],
) -> Value {
    if let Some(val) = request_original_referer
        && val.to_bool()
    {
        let unslashed = crate::deep::wp_unslash(val.clone()).to_string_bytes();
        return match wp_validate_redirect(ctx, &unslashed, request_uri, home_url) {
            Some(valid) => Value::String(valid),
            None => Value::Bool(false),
        };
    }
    Value::Bool(false)
}

/// wp-includes/functions.php::wp_original_referer_field( $display = true, $jump_back_to = 'current' ).
/// Returns `(returned_html, echoed_html)`.
#[allow(clippy::too_many_arguments)]
pub fn wp_original_referer_field<C: crate::url::UrlContext + crate::escaping::EscapeContext>(
    ctx: &mut C,
    display: bool,
    jump_back_to: &[u8],
    request_original_referer: Option<&Value>,
    request_referer: Option<&Value>,
    server_referer: Option<&Value>,
    request_uri: &[u8],
    home_url: &[u8],
) -> Result<(Vec<u8>, Vec<u8>), String>
where
    C::Error: std::fmt::Debug,
{
    let mut ref_val = wp_get_original_referer(ctx, request_original_referer, request_uri, home_url);
    if !ref_val.to_bool() {
        ref_val = if jump_back_to == b"previous" {
            wp_get_referer(ctx, request_referer, server_referer, request_uri, home_url)
        } else {
            crate::deep::wp_unslash(Value::String(request_uri.to_vec()))
        };
    }
    let ref_bytes = ref_val.to_string_bytes();
    let escaped = crate::escaping::esc_attr(ctx, &ref_bytes).map_err(|e| format!("{e:?}"))?;
    let mut field = b"<input type=\"hidden\" name=\"_wp_original_http_referer\" value=\"".to_vec();
    field.extend_from_slice(&value_as_query_string(&escaped));
    field.extend_from_slice(b"\" />");
    let echoed = if display { field.clone() } else { Vec::new() };
    Ok((field, echoed))
}

/// wp-includes/functions.php::wp_nonce_url( $actionurl, $action = -1, $name = '_wpnonce' ).
pub fn wp_nonce_url<C: crate::escaping::EscapeContext>(
    ctx: &mut C,
    actionurl: &[u8],
    nonce: &[u8],
    name: &[u8],
) -> Result<Vec<u8>, String>
where
    C::Error: std::fmt::Debug,
{
    let unescaped = replace_all(actionurl, b"&amp;", b"&");
    let with_nonce = add_query_arg(
        ctx,
        &[(name.to_vec(), Value::String(nonce.to_vec()))],
        &unescaped,
    )
    .map_err(|e| format!("{e:?}"))?;
    let escaped = crate::escaping::esc_html(ctx, &with_nonce).map_err(|e| format!("{e:?}"))?;
    Ok(value_as_query_string(&escaped))
}

/// wp-includes/functions.php::wp_nonce_field( $action = -1, $name = '_wpnonce', $referer = true, $display = true ).
/// Returns `(returned_html, echoed_html)`.
pub fn wp_nonce_field<C: crate::url::UrlContext + crate::escaping::EscapeContext>(
    ctx: &mut C,
    nonce: &[u8],
    name: &[u8],
    referer: bool,
    display: bool,
    request_uri: &[u8],
) -> Result<(Vec<u8>, Vec<u8>), String>
where
    C::Error: std::fmt::Debug,
{
    let name_esc = crate::escaping::esc_attr(ctx, name).map_err(|e| format!("{e:?}"))?;
    let name_bytes = value_as_query_string(&name_esc);
    let mut field = b"<input type=\"hidden\" id=\"".to_vec();
    field.extend_from_slice(&name_bytes);
    field.extend_from_slice(b"\" name=\"");
    field.extend_from_slice(&name_bytes);
    field.extend_from_slice(b"\" value=\"");
    field.extend_from_slice(nonce);
    field.extend_from_slice(b"\" />");
    if referer {
        let (ref_field, _) = wp_referer_field(ctx, request_uri, false)?;
        field.extend_from_slice(&ref_field);
    }
    let echoed = if display { field.clone() } else { Vec::new() };
    Ok((field, echoed))
}
