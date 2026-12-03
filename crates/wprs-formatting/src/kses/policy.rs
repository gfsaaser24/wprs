//! KSES data and post policies, attribute value rules, style filtering,
//! block attributes and request-owned default callbacks. The post policy is
//! kses.php's `$allowedposttags`, generated from the pinned reference by
//! `harness/php/kses-allowed-post-tags.php` into
//! `data/kses-allowed-post-tags.json`.
use crate::escaping::{EscapeContext, EscapeError};
use crate::protocols::{self, ProtocolError};
use std::sync::Arc;
use wprs_hooks::{Callback, Registry};
use wprs_hooks::{HookContext, apply_filters};
use wprs_php::{Key, PhpArray, Value};

/// Pending callback failures belong to the request, preserving the original
/// database error across the value-only WordPress hook interface.
pub struct KsesState<E> {
    failure: Option<EscapeError<E>>,
    /// `wp_upload_dir(null, false)['url']` for `_wp_kses_allow_pdf_objects`.
    pub upload_url: Option<Vec<u8>>,
}
impl<E> Default for KsesState<E> {
    fn default() -> Self {
        Self {
            failure: None,
            upload_url: None,
        }
    }
}
pub trait KsesContext: EscapeContext + crate::url::UrlContext {
    fn kses_state(&mut self) -> &mut KsesState<Self::Error>;
}
fn fail<C: KsesContext>(ctx: &mut C, error: EscapeError<C::Error>) -> Value {
    if ctx.kses_state().failure.is_none() {
        ctx.kses_state().failure = Some(error);
    }
    ctx.hooks().abort();
    Value::Null
}
/// formatting.php::wp_pre_kses_less_than default-filter adapter.
fn less_than_callback<C: KsesContext>() -> Callback<C> {
    Callback {
        accepted_args: 1,
        function: Arc::new(|ctx, args| {
            let Some(Value::String(text)) = args.first() else {
                return fail(
                    ctx,
                    EscapeError::Unsupported("KSES callback string coercion"),
                );
            };
            match crate::text::pre_kses_less_than(ctx, text) {
                Ok(text) => Value::String(text),
                Err(error) => fail(ctx, error),
            }
        }),
    }
}
/// formatting.php::wp_pre_kses_block_attributes, including remove/re-add order.
fn block_attributes_callback<C: KsesContext>() -> Callback<C> {
    Callback {
        accepted_args: 3,
        function: Arc::new(|ctx, args| {
            let [Value::String(text), context, Value::Array(allowed)] = args else {
                return fail(
                    ctx,
                    EscapeError::Unsupported("KSES block callback arguments"),
                );
            };
            ctx.hooks()
                .remove("pre_kses", "wp_pre_kses_block_attributes", 10);
            let result = filter_block_content(ctx, text, context, allowed);
            ctx.hooks().add(
                "pre_kses",
                "wp_pre_kses_block_attributes",
                10,
                block_attributes_callback(),
            );
            match result {
                Ok(text) => Value::String(text),
                Err(error) => fail(ctx, EscapeError::Unsupported(error.0)),
            }
        }),
    }
}
/// default-filters.php registrations, in pinned insertion order.
pub fn register_defaults<C: KsesContext + 'static>(registry: &mut Registry<C>) {
    registry.add(
        "pre_kses",
        "wp_pre_kses_less_than",
        10,
        less_than_callback(),
    );
    registry.add(
        "pre_kses",
        "wp_pre_kses_block_attributes",
        10,
        block_attributes_callback(),
    );
    registry.add(
        "wp_kses_allowed_html",
        "_wp_kses_allow_note_mention_span",
        10,
        note_mention_span_callback(),
    );
}
/// kses.php::_wp_kses_allow_note_mention_span: `span[class]` for the
/// pre_comment_content context; non-array policies become empty arrays.
pub fn allow_note_mention_span(allowed: &Value, context: &Value) -> PhpArray {
    let mut allowed = match allowed {
        Value::Array(allowed) => allowed.clone(),
        _ => PhpArray::new(),
    };
    if !matches!(context, Value::String(context) if context == b"pre_comment_content") {
        return allowed;
    }
    let mut span = match allowed.get(&Key::String(b"span".to_vec())) {
        Some(Value::Array(span)) => span.clone(),
        _ => PhpArray::new(),
    };
    span.insert(Key::String(b"class".to_vec()), Value::Bool(true));
    allowed.insert(Key::String(b"span".to_vec()), Value::Array(span));
    allowed
}

/// kses.php::_wp_kses_sanitize_note_mention_classes: reduces `span` classes in
/// slashed comment content to `wp-note-mention` and `user-<N>` when
/// `pre_comment_content` carries `wp_filter_kses`.
pub fn sanitize_note_mention_classes(content: &Value, filter_kses_active: bool) -> Vec<u8> {
    let content = match content {
        Value::String(s) => s.clone(),
        _ => Vec::new(),
    };
    if !filter_kses_active {
        return content;
    }
    let mut processor =
        wprs_html::tag_processor::TagProcessor::new(crate::comment::stripslashes(&content));
    let query = wprs_html::tag_processor::Query {
        tag_name: Some(b"SPAN".to_vec()),
        ..Default::default()
    };
    while processor.next_tag(Some(&query)) {
        for token in processor.class_list() {
            let mention = token == b"wp-note-mention"
                || (token.starts_with(b"user-")
                    && token.len() > 5
                    && token[5] != b'0'
                    && token[5..].iter().all(u8::is_ascii_digit));
            if !mention {
                processor.remove_class(&token);
            }
        }
    }
    crate::comment::addslashes(&processor.get_updated_html())
}

fn note_mention_span_callback<C: KsesContext>() -> Callback<C> {
    Callback {
        accepted_args: 2,
        function: Arc::new(|_ctx, args| {
            let allowed = args.first().unwrap_or(&Value::Null);
            let context = args.get(1).unwrap_or(&Value::Null);
            Value::Array(allow_note_mention_span(allowed, context))
        }),
    }
}

pub fn uri_attributes<C: HookContext>(ctx: &mut C) -> Value {
    let mut names = PhpArray::new();
    for (index, name) in [
        "action",
        "archive",
        "background",
        "cite",
        "classid",
        "codebase",
        "data",
        "formaction",
        "href",
        "icon",
        "longdesc",
        "manifest",
        "poster",
        "profile",
        "src",
        "usemap",
        "xmlns",
    ]
    .iter()
    .enumerate()
    {
        names.insert(
            Key::Int(index as i64),
            Value::String(name.as_bytes().to_vec()),
        );
    }
    apply_filters(ctx, "wp_kses_uri_attributes", Value::Array(names), &[])
}
fn recode(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    for &byte in bytes {
        out.extend_from_slice(match byte {
            b'&' => b"&amp;",
            b'<' => b"&lt;",
            b'>' => b"&gt;",
            b'\'' => b"&apos;",
            b'"' => b"&quot;",
            _ => {
                out.push(byte);
                continue;
            }
        });
    }
    out
}
/// kses.php::wp_kses_hair, including first-duplicate retention, HTML5 value
/// decoding, URI-list filtering, protocol cleanup and normalized reconstruction.
pub fn hair<C: HookContext>(
    ctx: &mut C,
    input: &[u8],
    allowed: &PhpArray,
) -> Result<PhpArray, ProtocolError> {
    let uris = uri_attributes(ctx);
    let mut fragment = b"<wp ".to_vec();
    fragment.extend_from_slice(input);
    fragment.push(b'>');
    let mut out = PhpArray::new();
    let Some(attributes) = wprs_html::attributes::parse_opening_attributes(&fragment, 4) else {
        return Ok(out);
    };
    for attr in attributes {
        let key = Key::from_bytes(attr.name.clone());
        let name_value = match &key {
            Key::Int(n) => Value::Int(*n),
            Key::String(s) => Value::String(s.clone()),
        };
        let is_bool = attr.value.is_none();
        let mut value = attr.value.unwrap_or_default();
        if !is_bool {
            let Value::Array(uris) = &uris else {
                return Err(ProtocolError("URI attributes filter must return an array"));
            };
            if uris.iter().any(|(_, uri)| uri == &name_value) {
                value = protocols::bad_protocol(&value, allowed)?;
            }
        }
        let value = recode(&value);
        let mut whole = attr.name.clone();
        if !is_bool {
            whole.extend_from_slice(b"=\"");
            whole.extend_from_slice(&value);
            whole.push(b'"');
        }
        let mut fields = PhpArray::new();
        fields.insert(Key::String(b"name".to_vec()), name_value.clone());
        fields.insert(Key::String(b"value".to_vec()), Value::String(value));
        fields.insert(
            Key::String(b"whole".to_vec()),
            if is_bool {
                name_value
            } else {
                Value::String(whole)
            },
        );
        fields.insert(
            Key::String(b"vless".to_vec()),
            Value::String(if is_bool {
                b"y".to_vec()
            } else {
                b"n".to_vec()
            }),
        );
        out.insert(key, Value::Array(fields));
    }
    Ok(out)
}

fn lookup<'a>(array: &'a PhpArray, name: &[u8]) -> Option<&'a Value> {
    array
        .iter()
        .find(|(key, _)| **key == Key::from_bytes(name.to_vec()))
        .map(|(_, value)| value)
}
fn data_tags() -> PhpArray {
    let mut tags = PhpArray::new();
    for (tag, attrs) in [
        ("a", &["href", "title"][..]),
        ("abbr", &["title"][..]),
        ("acronym", &["title"][..]),
        ("b", &[][..]),
        ("blockquote", &["cite"][..]),
        ("cite", &[][..]),
        ("code", &[][..]),
        ("del", &["datetime"][..]),
        ("em", &[][..]),
        ("i", &[][..]),
        ("q", &["cite"][..]),
        ("s", &[][..]),
        ("strike", &[][..]),
        ("strong", &[][..]),
    ] {
        let mut allowed = PhpArray::new();
        for attr in attrs {
            allowed.insert(Key::String(attr.as_bytes().to_vec()), Value::Bool(true));
        }
        tags.insert(Key::String(tag.as_bytes().to_vec()), Value::Array(allowed));
    }
    tags
}
/// kses.php's `$allowedposttags` after `_wp_add_global_attributes`.
fn post_tags() -> PhpArray {
    static DATA: std::sync::OnceLock<PhpArray> = std::sync::OnceLock::new();
    DATA.get_or_init(|| {
        let document: serde_json::Value =
            serde_json::from_str(include_str!("../../data/kses-allowed-post-tags.json"))
                .expect("pinned KSES post tags");
        assert_eq!(document["custom_tags"], serde_json::Value::Bool(false));
        let Value::Array(tags) = Value::from_json(document["tags"].clone()) else {
            unreachable!("KSES post tags are an object")
        };
        tags
    })
    .clone()
}
fn filtered_policy<C: HookContext>(
    ctx: &mut C,
    tags: PhpArray,
    name: &Value,
) -> Result<PhpArray, ProtocolError> {
    let Value::Array(tags) = apply_filters(
        ctx,
        "wp_kses_allowed_html",
        Value::Array(tags),
        std::slice::from_ref(name),
    ) else {
        return Err(ProtocolError(
            "KSES allowed HTML filter must return an array",
        ));
    };
    Ok(tags)
}
/// wp_kses_allowed_html( 'post' ).
pub fn allowed_html_post<C: HookContext>(ctx: &mut C) -> Result<PhpArray, ProtocolError> {
    policy(ctx, &Value::String(b"post".to_vec()))
}
/// kses.php::wp_kses_allowed_html( $context ).
pub fn allowed_html<C: HookContext>(
    ctx: &mut C,
    context: &Value,
) -> Result<PhpArray, ProtocolError> {
    if let Value::String(name) = context
        && name == b"entities"
    {
        let mut names = PhpArray::new();
        for (i, (name, _)) in crate::entity_names::HTML_ENTITIES.iter().enumerate() {
            names.insert(Key::Int(i as i64), Value::String(name.to_vec()));
        }
        return filtered_policy(ctx, names, context);
    }
    policy(ctx, context)
}
/// kses.php::_wp_add_global_attributes( $value ).
pub fn add_global_attributes(value: &Value) -> Value {
    const GLOBAL_ATTRS: &[&str] = &[
        "aria-controls",
        "aria-current",
        "aria-describedby",
        "aria-details",
        "aria-expanded",
        "aria-hidden",
        "aria-label",
        "aria-labelledby",
        "aria-live",
        "class",
        "data-*",
        "dir",
        "hidden",
        "id",
        "lang",
        "style",
        "tabindex",
        "title",
        "role",
        "xml:lang",
    ];
    let base = match value {
        Value::Bool(true) => PhpArray::new(),
        Value::Array(arr) => arr.clone(),
        other => return other.clone(),
    };
    let mut next_int = 0_i64;
    let mut out = PhpArray::new();
    for (k, v) in base.iter() {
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
    for attr in GLOBAL_ATTRS {
        out.insert(Key::from_bytes(attr.as_bytes().to_vec()), Value::Bool(true));
    }
    Value::Array(out)
}
/// kses.php::wp_kses_array_lc( $inarray ).
pub fn array_lc(inarray: &Value) -> PhpArray {
    let outer = match inarray {
        Value::Array(arr) => arr.clone(),
        Value::Null => PhpArray::new(),
        scalar => {
            let mut arr = PhpArray::new();
            arr.insert(Key::Int(0), scalar.clone());
            arr
        }
    };
    let to_lower_key = |k: &Key| match k {
        Key::Int(n) => Key::Int(*n),
        Key::String(s) => Key::from_bytes(s.to_ascii_lowercase()),
    };
    let mut out = PhpArray::new();
    for (inkey, inval) in outer.iter() {
        let outkey = to_lower_key(inkey);
        let inner_src = match inval {
            Value::Array(arr) => arr.clone(),
            Value::Null => PhpArray::new(),
            scalar => {
                let mut arr = PhpArray::new();
                arr.insert(Key::Int(0), scalar.clone());
                arr
            }
        };
        let mut inner = PhpArray::new();
        for (inkey2, inval2) in inner_src.iter() {
            inner.insert(to_lower_key(inkey2), inval2.clone());
        }
        out.insert(outkey, Value::Array(inner));
    }
    out
}
/// kses.php::wp_kses_stripslashes( $content ).
pub fn kses_stripslashes(content: &[u8]) -> Vec<u8> {
    protocols::replace_all(content, b"\\\"", b"\"")
}
/// kses.php::wp_kses_version().
pub fn version() -> &'static [u8] {
    b"0.2.2"
}
/// kses.php::wp_kses_html_error( $attr ).
pub fn html_error(attr: &[u8]) -> Result<Vec<u8>, ProtocolError> {
    Ok(
        wprs_php::pcre::preg_replace(br#"/(^("[^"]*("|$)|'[^']*('|$)|\S)*\s*)/"#, b"", attr, None)
            .map_err(pcre_error)?
            .0,
    )
}
/// kses.php::wp_kses_hook( $content, $allowed_html, $allowed_protocols ).
pub fn hook<C: KsesContext>(
    ctx: &mut C,
    content: &[u8],
    allowed_html: &Value,
    allowed_protocols: &PhpArray,
) -> Result<Vec<u8>, ProtocolError> {
    let filtered = apply_filters(
        ctx,
        "pre_kses",
        Value::String(content.to_vec()),
        &[
            allowed_html.clone(),
            Value::Array(allowed_protocols.clone()),
        ],
    );
    if ctx.hooks().is_aborted() {
        return Err(ProtocolError("KSES callback failed"));
    }
    match filtered {
        Value::String(s) => Ok(s),
        _ => Err(ProtocolError(
            "KSES non-string pre-filter diagnostic adapter",
        )),
    }
}
fn policy<C: HookContext>(ctx: &mut C, context: &Value) -> Result<PhpArray, ProtocolError> {
    if let Value::String(name) = context
        && name == b"post"
    {
        let mut tags = filtered_policy(ctx, post_tags(), context)?;
        // 5.0.1 removed `<form>`; a filter allowing `<input>` or `<select>`
        // brings it back.
        if lookup(&tags, b"form").is_none_or(|v| matches!(v, Value::Null))
            && (lookup(&tags, b"input").is_some_and(|v| !matches!(v, Value::Null))
                || lookup(&tags, b"select").is_some_and(|v| !matches!(v, Value::Null)))
        {
            let mut base = post_tags();
            let mut form = PhpArray::new();
            for attr in [
                "action",
                "accept",
                "accept-charset",
                "enctype",
                "method",
                "name",
                "target",
            ] {
                form.insert(Key::String(attr.as_bytes().to_vec()), Value::Bool(true));
            }
            base.insert(Key::String(b"form".to_vec()), Value::Array(form));
            tags = filtered_policy(ctx, base, context)?;
        }
        validate_policy(&tags)?;
        return Ok(tags);
    }
    let mut tags = data_tags();
    if let Value::String(name) = context {
        match name.as_slice() {
            b"entities" => return Err(ProtocolError("entity KSES policy adapter")),
            b"strip" => tags = PhpArray::new(),
            b"user_description" | b"pre_term_description" | b"pre_user_description" => {
                let Value::Array(mut anchor) = lookup(&tags, b"a").expect("default anchor").clone()
                else {
                    unreachable!()
                };
                for attr in [b"rel".as_slice(), b"target"] {
                    anchor.insert(Key::String(attr.to_vec()), Value::Bool(true));
                }
                tags.insert(Key::String(b"a".to_vec()), Value::Array(anchor));
            }
            _ => (),
        }
    }
    let (tags, name) = match context {
        Value::Array(tags) => (tags.clone(), Value::String(b"explicit".to_vec())),
        name => (tags, name.clone()),
    };
    let tags = filtered_policy(ctx, tags, &name)?;
    validate_policy(&tags)?;
    Ok(tags)
}
fn validate_policy(tags: &PhpArray) -> Result<(), ProtocolError> {
    for (_, attrs) in tags.iter() {
        match attrs {
            Value::Array(attrs) => {
                for (_, rule) in attrs.iter() {
                    if !matches!(rule, Value::Bool(_) | Value::Null | Value::Array(_))
                        && !matches!(rule, Value::String(s) if s.is_empty())
                    {
                        return Err(ProtocolError(
                            "KSES scalar attribute rule diagnostic adapter",
                        ));
                    }
                }
            }
            Value::Bool(_) | Value::Null => {}
            _ => {
                return Err(ProtocolError(
                    "KSES non-array attribute policy diagnostic adapter",
                ));
            }
        }
    }
    Ok(())
}
fn is_set(value: Option<&Value>) -> bool {
    value.is_some_and(|v| !matches!(v, Value::Null))
}
fn data_attribute_name(name: &[u8]) -> bool {
    name.starts_with(b"data-")
        && name.len() > 5
        && name[5..]
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
}
fn rule_key(key: &Key) -> Vec<u8> {
    match key {
        Key::String(s) => s.to_ascii_lowercase(),
        Key::Int(n) => n.to_string().into_bytes(),
    }
}
/// kses.php::_wp_kses_restricts_attribute_values.
pub fn restricts_attribute_values_value(attrs: &Value) -> bool {
    match attrs {
        Value::Array(attrs) => restricts_attribute_values(attrs),
        _ => false,
    }
}
fn restricts_attribute_values(attrs: &PhpArray) -> bool {
    attrs.iter().any(|(_, rules)| match rules {
        Value::Array(rules) => rules
            .iter()
            .any(|(rule, _)| !matches!(rule_key(rule).as_slice(), b"required" | b"valueless")),
        _ => false,
    })
}
/// kses.php::_wp_kses_directive_binds_value_restricted_attribute.
pub fn directive_binds_value_restricted_attribute_value(directive: &[u8], attrs: &Value) -> bool {
    match attrs {
        Value::Array(attrs) => directive_binds_value_restricted_attribute(directive, attrs),
        _ => false,
    }
}
fn directive_binds_value_restricted_attribute(directive: &[u8], attrs: &PhpArray) -> bool {
    let Some(bound) = directive.strip_prefix(b"data-wp-bind--".as_slice()) else {
        return false;
    };
    if !restricts_attribute_values(attrs) {
        return false;
    }
    let mut names = vec![bound];
    if let Some(at) = bound.windows(3).position(|w| w == b"---") {
        names.push(&bound[..at]);
    }
    for name in names {
        let rules = if is_set(lookup(attrs, name)) {
            lookup(attrs, name).expect("set")
        } else if data_attribute_name(name) && is_set(lookup(attrs, b"data-*")) {
            lookup(attrs, b"data-*").expect("set")
        } else {
            return true;
        };
        if !rules.to_bool() || matches!(rules, Value::Array(_)) {
            return true;
        }
    }
    false
}
/// PCRE `^\s{0,6}[0-9]{1,6}\s{0,6}$` without the `u` or `D` flags: `$`
/// also matches before a final newline.
fn small_number(value: &[u8]) -> bool {
    small_number_strict(value) || value.strip_suffix(b"\n").is_some_and(small_number_strict)
}
fn small_number_strict(value: &[u8]) -> bool {
    let ws = |b: &&u8| matches!(**b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r');
    let lead = value.iter().take_while(ws).count();
    let digits = value[lead..]
        .iter()
        .take_while(|b| b.is_ascii_digit())
        .count();
    let trail = value[lead + digits..].iter().take_while(ws).count();
    lead <= 6 && (1..=6).contains(&digits) && trail <= 6 && lead + digits + trail == value.len()
}
fn rule_number(rule: &Value) -> Result<i64, ProtocolError> {
    match rule {
        Value::Int(n) => Ok(*n),
        _ => Err(ProtocolError("KSES non-integer attribute limit")),
    }
}
/// kses.php::_wp_kses_allow_pdf_objects up to the upload host comparison,
/// which needs wp_upload_dir().
fn allow_pdf_objects(url: &[u8]) -> Result<bool, ProtocolError> {
    if url.contains(&b'?') || url.contains(&b'#') || !url.ends_with(b".pdf") {
        return Ok(false);
    }
    Err(ProtocolError(
        "_wp_kses_allow_pdf_objects upload host check (wp_upload_dir)",
    ))
}
/// kses.php::wp_kses_check_attr_val.
pub fn check_attr_val(
    value: &[u8],
    vless: &[u8],
    name: &Key,
    rule: &Value,
) -> Result<bool, ProtocolError> {
    check_attr_val_with_upload(value, vless, name, rule, None)
}
pub fn check_attr_val_with_upload(
    value: &[u8],
    vless: &[u8],
    name: &Key,
    rule: &Value,
    upload_url: Option<&[u8]>,
) -> Result<bool, ProtocolError> {
    Ok(match rule_key(name).as_slice() {
        b"maxlen" => value.len() as i64 <= rule_number(rule)?,
        b"minlen" => value.len() as i64 >= rule_number(rule)?,
        b"maxval" | b"minval" => {
            let limit = rule_number(rule)?;
            if !small_number(value) {
                false
            } else {
                let number: i64 = String::from_utf8_lossy(value)
                    .trim()
                    .parse()
                    .expect("small number");
                if rule_key(name) == b"maxval" {
                    number <= limit
                } else {
                    number >= limit
                }
            }
        }
        b"valueless" => match rule {
            Value::String(rule) => rule.to_ascii_lowercase() == vless,
            _ => return Err(ProtocolError("KSES non-string valueless rule")),
        },
        b"values" => match rule {
            Value::Array(values) => {
                let lower = value.to_ascii_lowercase();
                values
                    .iter()
                    .any(|(_, v)| matches!(v, Value::String(s) if *s == lower))
            }
            _ => return Err(ProtocolError("KSES non-array values rule")),
        },
        b"value_callback" => match rule {
            Value::String(name) if name == b"_wp_kses_allow_pdf_objects" => match upload_url {
                Some(upload_url) => allow_pdf_objects_with_upload_url(value, upload_url),
                None => allow_pdf_objects(value)?,
            },
            _ => return Err(ProtocolError("KSES value callbacks other than PDF objects")),
        },
        _ => true,
    })
}
/// kses.php::_wp_kses_allow_pdf_objects with the site's `wp_upload_dir(null, false)['url']`.
pub fn allow_pdf_objects_with_upload_url(url: &[u8], upload_url: &[u8]) -> bool {
    if url.contains(&b'?') || url.contains(&b'#') || !url.ends_with(b".pdf") {
        return false;
    }
    let parsed = crate::url_parse::wp_parse_url(upload_url, -1);
    let (host, port) = match parsed {
        Value::Array(arr) => {
            let host = match arr.get(&Key::String(b"host".to_vec())) {
                Some(Value::String(h)) => h.clone(),
                _ => Vec::new(),
            };
            let port = match arr.get(&Key::String(b"port".to_vec())) {
                Some(Value::Int(p)) => format!(":{p}").into_bytes(),
                Some(Value::String(p)) => [b":".as_slice(), p].concat(),
                _ => Vec::new(),
            };
            (host, port)
        }
        _ => (Vec::new(), Vec::new()),
    };
    let http_prefix = [b"http://".as_slice(), &host, &port, b"/"].concat();
    let https_prefix = [b"https://".as_slice(), &host, &port, b"/"].concat();
    url.starts_with(&http_prefix) || url.starts_with(&https_prefix)
}
fn space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}
/// kses.php::wp_kses_attr.
pub fn kses_attr<C: KsesContext>(
    ctx: &mut C,
    element: &[u8],
    attr: &[u8],
    allowed_html: &Value,
    allowed_protocols: &PhpArray,
) -> Result<Vec<u8>, ProtocolError> {
    let tags = match allowed_html {
        Value::Array(tags) => {
            validate_policy(tags)?;
            tags.clone()
        }
        other => policy(ctx, other)?,
    };
    attributes(ctx, element, attr, &tags, allowed_protocols)
}
pub type AttrCheckOutput = (bool, Vec<u8>, Vec<u8>, Vec<u8>);
type CheckedAttr = Option<(Vec<u8>, Vec<u8>)>;

/// kses.php::wp_kses_attr_check: returns `(ok, name, value, whole)`.
pub fn kses_attr_check<C: KsesContext>(
    ctx: &mut C,
    name: &[u8],
    value: &[u8],
    whole: &[u8],
    vless: &[u8],
    element: &[u8],
    allowed_html: &PhpArray,
) -> Result<AttrCheckOutput, ProtocolError> {
    let Some(Value::Array(attrs)) = lookup(allowed_html, &element.to_ascii_lowercase()) else {
        return Ok((false, Vec::new(), Vec::new(), Vec::new()));
    };
    match attr_check_full(ctx, name, value, whole.to_vec(), vless, attrs)? {
        Some((new_value, new_whole)) => Ok((true, name.to_vec(), new_value, new_whole)),
        None => Ok((false, Vec::new(), Vec::new(), Vec::new())),
    }
}
fn attributes<C: KsesContext>(
    ctx: &mut C,
    name: &[u8],
    raw: &[u8],
    tags: &PhpArray,
    allowed: &PhpArray,
) -> Result<Vec<u8>, ProtocolError> {
    let slash = raw
        .iter()
        .rposition(|b| !space(*b))
        .is_some_and(|i| raw[i] == b'/');
    let mut out = Vec::from(b"<".as_slice());
    out.extend_from_slice(name);
    let Some(Value::Array(attrs)) = lookup(tags, &name.to_ascii_lowercase()) else {
        if slash {
            out.extend_from_slice(b" /");
        }
        out.push(b'>');
        return Ok(out);
    };
    if attrs.is_empty() {
        if slash {
            out.extend_from_slice(b" /");
        }
        out.push(b'>');
        return Ok(out);
    }
    let parsed = hair(ctx, raw, allowed)?;
    let mut required: Vec<Vec<u8>> = attrs
        .iter()
        .filter(|(_, rules)| match rules {
            Value::Array(rules) => {
                lookup(rules, b"required").is_some_and(|v| matches!(v, Value::Bool(true)))
            }
            _ => false,
        })
        .map(|(key, _)| rule_key(key))
        .collect();
    let stripped = || {
        if slash {
            Vec::new()
        } else {
            let mut tag = b"<".to_vec();
            tag.extend_from_slice(name);
            tag.push(b'>');
            tag
        }
    };
    let mut kept = Vec::new();
    for (_, fields) in parsed.iter() {
        let Value::Array(fields) = fields else {
            unreachable!()
        };
        let attr_name = match lookup(fields, b"name").expect("hair name") {
            Value::String(bytes) => bytes.clone(),
            Value::Int(n) => n.to_string().into_bytes(),
            _ => unreachable!(),
        };
        let Value::String(value) = lookup(fields, b"value").expect("hair value") else {
            unreachable!()
        };
        let whole = match lookup(fields, b"whole").expect("hair whole") {
            Value::String(bytes) => bytes.clone(),
            // Numeric boolean attribute names stringify on concatenation.
            _ => attr_name.clone(),
        };
        let Value::String(vless) = lookup(fields, b"vless").expect("hair vless") else {
            unreachable!()
        };
        let lower = attr_name.to_ascii_lowercase();
        let is_required = required.contains(&lower);
        if let Some(whole) = attr_check(ctx, &attr_name, value, whole, vless, attrs)? {
            kept.push(b' ');
            kept.extend(whole);
            if is_required {
                required.retain(|r| *r != lower);
            }
        } else if is_required {
            return Ok(stripped());
        }
    }
    if !required.is_empty() {
        return Ok(stripped());
    }
    out.extend(kept.into_iter().filter(|b| !matches!(b, b'<' | b'>')));
    if slash {
        out.extend_from_slice(b" /");
    }
    out.push(b'>');
    Ok(out)
}
/// kses.php::wp_kses_attr_check: the attribute's filtered `whole`, or None
/// when it is not allowed.
fn attr_check<C: KsesContext>(
    ctx: &mut C,
    name: &[u8],
    value: &[u8],
    whole: Vec<u8>,
    vless: &[u8],
    attrs: &PhpArray,
) -> Result<Option<Vec<u8>>, ProtocolError> {
    Ok(attr_check_full(ctx, name, value, whole, vless, attrs)?.map(|(_, w)| w))
}
fn attr_check_full<C: KsesContext>(
    ctx: &mut C,
    name: &[u8],
    value: &[u8],
    whole: Vec<u8>,
    vless: &[u8],
    attrs: &PhpArray,
) -> Result<CheckedAttr, ProtocolError> {
    let lower = name.to_ascii_lowercase();
    let direct = lookup(attrs, &lower)
        .filter(|v| !matches!(v, Value::Null) && !matches!(v, Value::String(s) if s.is_empty()));
    let rules = match direct {
        Some(rules) => rules.clone(),
        None => {
            if lower.starts_with(b"data-")
                && lookup(attrs, b"data-*").is_some_and(Value::to_bool)
                && data_attribute_name(&lower)
            {
                lookup(attrs, b"data-*").expect("data-*").clone()
            } else {
                return Ok(None);
            }
        }
    };
    if lower.starts_with(b"data-wp-bind--")
        && directive_binds_value_restricted_attribute(&lower, attrs)
    {
        return Ok(None);
    }
    let mut value = value.to_vec();
    let mut whole = whole;
    if lower == b"style" {
        let decoded = wprs_html::decoder::decode_attribute(&value);
        let filtered = crate::css::safecss_filter_attr(ctx, &decoded)?;
        if filtered.is_empty() || filtered == b"0" {
            return Ok(None);
        }
        if filtered != decoded {
            let encoded = match crate::escaping::esc_attr(ctx, &filtered) {
                Ok(Value::String(encoded)) => encoded,
                _ => return Err(ProtocolError("KSES style attribute escaping")),
            };
            if !value.is_empty() {
                whole = protocols::replace_all(&whole, &value, &encoded);
            }
            value = encoded;
        }
    }
    if let Value::Array(rules) = &rules {
        let upload_url = ctx.kses_state().upload_url.clone();
        for (key, rule) in rules.iter() {
            if !check_attr_val_with_upload(&value, vless, key, rule, upload_url.as_deref())? {
                return Ok(None);
            }
        }
    }
    Ok(Some((value, whole)))
}
fn pcre_error(_: wprs_php::pcre::PcreError) -> ProtocolError {
    ProtocolError("KSES attribute regular expression failed")
}
/// The attribute grammar shared by kses.php::wp_kses_hair_parse's
/// validation and extraction patterns, verbatim from the pinned source.
const HAIR_PARSE_REGEX: &str = r#"(?:
				[_a-zA-Z][-_a-zA-Z0-9:.]* # Attribute name.
			|
				\[\[?[^\[\]]+\]\]?        # Shortcode in the name position implies unfiltered_html.
		)
		(?:                               # Attribute value.
			\s*=\s*                       # All values begin with "=".
			(?:
				"[^"]*"                   # Double-quoted.
			|
				'[^']*'                # Single-quoted.
			|
				[^\s"']+                 # Non-quoted.
				(?:\s|$)                  # Must have a space.
			)
		|
			(?:\s|$)                      # If attribute has no value, space is required.
		)
		\s*                               # Trailing space is optional except as mentioned above.
		"#;
/// kses.php::wp_kses_hair_parse: the attribute string split into whole
/// attributes, or None (PHP `false`) when it does not parse.
pub fn hair_parse(attr: &[u8]) -> Result<Option<Vec<Vec<u8>>>, ProtocolError> {
    if attr.is_empty() {
        return Ok(Some(Vec::new()));
    }
    let validation = format!("/^({HAIR_PARSE_REGEX})+$/x");
    if wprs_php::pcre::preg_match(validation.as_bytes(), attr)
        .map_err(pcre_error)?
        .is_none()
    {
        return Ok(None);
    }
    let extraction = format!("/{HAIR_PARSE_REGEX}/x");
    Ok(Some(
        wprs_php::pcre::preg_match_all(extraction.as_bytes(), attr)
            .map_err(pcre_error)?
            .into_iter()
            .filter_map(|groups| groups[0].map(|(s, e)| attr[s..e].to_vec()))
            .collect(),
    ))
}
/// kses.php::wp_kses_attr_parse: front matter, each whole attribute and back
/// matter, or None (PHP `false`) for closing tags and unparseable elements.
pub fn attr_parse(element: &[u8]) -> Result<Option<Vec<Vec<u8>>>, ProtocolError> {
    let Some(m) =
        wprs_php::pcre::preg_match(br"%^(<\s*)(/\s*)?([a-zA-Z0-9]+\s*)([^>]*)(>?)$%", element)
            .map_err(pcre_error)?
    else {
        return Ok(None);
    };
    let group = |i: usize| {
        m.get(i)
            .copied()
            .flatten()
            .map_or(&b""[..], |(s, e)| &element[s..e])
    };
    let (begin, slash, elname, mut attr, end) = (group(1), group(2), group(3), group(4), group(5));
    if !slash.is_empty() {
        return Ok(None);
    }
    let xhtml_slash = match wprs_php::pcre::preg_match(br"%\s*/\s*$%", attr).map_err(pcre_error)? {
        Some(m) => {
            let (s, e) = m[0].expect("group 0");
            let found = attr[s..e].to_vec();
            attr = &attr[..attr.len() - found.len()];
            found
        }
        None => Vec::new(),
    };
    let Some(mut parts) = hair_parse(attr)? else {
        return Ok(None);
    };
    parts.insert(0, [begin, slash, elname].concat());
    parts.push([xhtml_slash.as_slice(), end].concat());
    Ok(Some(parts))
}
/// PHP substr( $s, $start, -$trail ) with the PHP 8 empty-string results.
fn trim_span(s: &[u8], start: usize, trail: usize) -> &[u8] {
    let end = s.len().saturating_sub(trail);
    if start >= s.len() || end < start {
        &[]
    } else {
        &s[start..end]
    }
}
/// kses.php::wp_kses_one_attr: one attribute filtered against the post
/// policy, the URI attribute list and the allowed protocols.
pub fn one_attr<C: KsesContext>(
    ctx: &mut C,
    attr: &[u8],
    element: &[u8],
) -> Result<Vec<u8>, EscapeError<C::Error>> {
    let unsupported = |e: ProtocolError| EscapeError::Unsupported(e.0);
    let uris = uri_attributes(ctx);
    let allowed_html = allowed_html_post(ctx).map_err(unsupported)?;
    let allowed_protocols = protocols::allowed_protocols(ctx).map_err(unsupported)?;
    let attr = protocols::no_null(attr, false);
    let lead = attr.iter().take_while(|b| space(**b)).count();
    let trail = attr.iter().rev().take_while(|b| space(**b)).count();
    let (lead_bytes, trail_bytes) = (&attr[..lead], &attr[attr.len() - trail..]);
    let body = if trail == 0 {
        &attr[lead.min(attr.len())..]
    } else {
        trim_span(&attr, lead, trail)
    };
    let split =
        wprs_php::pcre::preg_match(br"/\s*=\s*/", body).map_err(|e| unsupported(pcre_error(e)))?;
    let (name, value, mut whole, vless): (&[u8], Vec<u8>, Vec<u8>, &[u8]) = match split {
        Some(m) => {
            let (s, e) = m[0].expect("group 0");
            let name = &body[..s];
            let mut value = &body[e..];
            let quote = match value.first().copied() {
                Some(q @ (b'"' | b'\'')) => {
                    if value.last() != Some(&q) {
                        return Ok(Vec::new());
                    }
                    value = if value.len() < 2 {
                        &[]
                    } else {
                        &value[1..value.len() - 1]
                    };
                    vec![q]
                }
                // An empty or unquoted value is double-quoted.
                _ => b"\"".to_vec(),
            };
            let mut value = match crate::escaping::esc_attr(ctx, value)? {
                Value::String(escaped) => escaped,
                _ => {
                    return Err(EscapeError::Unsupported(
                        "non-string esc_attr filter result",
                    ));
                }
            };
            let Value::Array(uris) = &uris else {
                return Err(EscapeError::Unsupported(
                    "non-array wp_kses_uri_attributes filter result",
                ));
            };
            let lower = name.to_ascii_lowercase();
            if uris
                .iter()
                .any(|(_, uri)| matches!(uri, Value::String(u) if *u == lower))
            {
                value = protocols::bad_protocol(&value, &allowed_protocols).map_err(unsupported)?;
            }
            let whole = [name, b"=", &quote, &value, &quote].concat();
            (name, value, whole, b"n")
        }
        None => (body, Vec::new(), body.to_vec(), b"y"),
    };
    let attrs = match lookup(&allowed_html, &element.to_ascii_lowercase()) {
        Some(Value::Array(attrs)) => Some(attrs.clone()),
        _ => None,
    };
    whole = match attrs {
        Some(attrs) => attr_check(ctx, name, &value, whole, vless, &attrs)
            .map_err(unsupported)?
            .unwrap_or_default(),
        None => Vec::new(),
    };
    Ok([lead_bytes, &whole, trail_bytes].concat())
}
/// wp_kses_data using request-owned current-filter context and protocol state.
/// Post policies, CSS and restricted attribute-value policies return errors until
/// their dependencies are ported. Data defaults and boolean attribute maps work.
pub fn data<C: KsesContext>(ctx: &mut C, text: &[u8]) -> Result<Vec<u8>, EscapeError<C::Error>> {
    let context = ctx
        .hooks()
        .current()
        .map(|s| Value::String(s.as_bytes().to_vec()))
        .unwrap_or(Value::Bool(false));
    let result = protocols::allowed_protocols(ctx)
        .and_then(|allowed| content(ctx, text, &context, &allowed, 0));
    if let Some(error) = ctx.kses_state().failure.take() {
        ctx.hooks().resume();
        return Err(error);
    }
    result.map_err(|error| EscapeError::Unsupported(error.0))
}
/// kses.php::wp_kses( $content, $allowed_html, $allowed_protocols ).
pub fn kses<C: KsesContext>(
    ctx: &mut C,
    text: &[u8],
    context: &Value,
    allowed_protocols: Option<&PhpArray>,
) -> Result<Vec<u8>, EscapeError<C::Error>> {
    let result = match allowed_protocols {
        Some(p) if !p.is_empty() => Ok(p.clone()),
        _ => protocols::allowed_protocols(ctx),
    }
    .and_then(|allowed| content(ctx, text, context, &allowed, 0));
    if let Some(error) = ctx.kses_state().failure.take() {
        ctx.hooks().resume();
        return Err(error);
    }
    result.map_err(|error| EscapeError::Unsupported(error.0))
}
/// kses.php::wp_kses( $content, $context ) for an explicit context: a filter
/// name (wp_filter_kses passes current_filter()) or an allowed-tags array.
pub fn kses_context<C: KsesContext>(
    ctx: &mut C,
    text: &[u8],
    context: &Value,
) -> Result<Vec<u8>, EscapeError<C::Error>> {
    kses(ctx, text, context, None)
}
/// kses.php::wp_kses_post( $data ).
pub fn kses_post<C: KsesContext>(
    ctx: &mut C,
    text: &[u8],
) -> Result<Vec<u8>, EscapeError<C::Error>> {
    kses_context(ctx, text, &Value::String(b"post".to_vec()))
}
/// kses.php::wp_kses_post_deep( $data ).
pub fn kses_post_deep<C: KsesContext>(
    ctx: &mut C,
    data: Value,
) -> Result<Value, EscapeError<C::Error>> {
    let mut err = None;
    let out = crate::deep::map_deep(data, &mut |v| {
        if err.is_some() {
            return Value::Null;
        }
        let s = crate::deep::scalar_string(&v);
        match kses_post(ctx, &s) {
            Ok(filtered) => Value::String(filtered),
            Err(e) => {
                err = Some(e);
                Value::Null
            }
        }
    });
    match err {
        Some(e) => Err(e),
        None => Ok(out),
    }
}
/// kses.php::wp_filter_post_kses( $data ).
pub fn filter_post_kses<C: KsesContext>(
    ctx: &mut C,
    slashed: &[u8],
) -> Result<Vec<u8>, EscapeError<C::Error>> {
    let filtered = kses_post(ctx, &crate::comment::stripslashes(slashed))?;
    Ok(crate::comment::addslashes(&filtered))
}
/// kses.php::wp_filter_nohtml_kses( $data ).
pub fn filter_nohtml_kses<C: KsesContext>(
    ctx: &mut C,
    slashed: &[u8],
) -> Result<Vec<u8>, EscapeError<C::Error>> {
    let filtered = kses_context(
        ctx,
        &crate::comment::stripslashes(slashed),
        &Value::String(b"strip".to_vec()),
    )?;
    Ok(crate::comment::addslashes(&filtered))
}
/// kses.php::wp_kses_split( $content, $allowed_html, $allowed_protocols ).
pub fn split<C: KsesContext>(
    ctx: &mut C,
    text: &[u8],
    context: &Value,
    allowed: &PhpArray,
) -> Result<Vec<u8>, ProtocolError> {
    split_content(ctx, text, context, allowed, 0)
}
/// kses.php::wp_kses_split2( $content, $allowed_html, $allowed_protocols ).
pub fn split2<C: KsesContext>(
    ctx: &mut C,
    input: &[u8],
    context: &Value,
    allowed: &PhpArray,
) -> Result<Vec<u8>, ProtocolError> {
    token(ctx, input, context, allowed, 0)
}
/// kses.php::kses_init_filters( $unfiltered_html ): registers KSES input form
/// content filters on `title_save_pre`, `pre_comment_content`,
/// `content_save_pre`, `excerpt_save_pre`, and `content_filtered_save_pre`.
pub fn kses_init_filters<C: KsesContext + 'static>(ctx: &mut C, unfiltered_html: bool) {
    let filter_kses_cb = Callback {
        accepted_args: 1,
        function: Arc::new(|ctx: &mut C, args| {
            let s = args
                .first()
                .map(crate::deep::scalar_string)
                .unwrap_or_default();
            let current = ctx
                .hooks()
                .current()
                .map(|c| c.as_bytes().to_vec())
                .unwrap_or_default();
            match crate::comment::wp_filter_kses(ctx, &s, &current) {
                Ok(out) => Value::String(out),
                Err(e) => fail(ctx, e),
            }
        }),
    };
    let filter_post_kses_cb = Callback {
        accepted_args: 1,
        function: Arc::new(|ctx: &mut C, args| {
            let s = args
                .first()
                .map(crate::deep::scalar_string)
                .unwrap_or_default();
            match filter_post_kses(ctx, &s) {
                Ok(out) => Value::String(out),
                Err(e) => fail(ctx, e),
            }
        }),
    };
    let global_styles_cb = Callback {
        accepted_args: 1,
        function: Arc::new(|_ctx: &mut C, args| args.first().cloned().unwrap_or(Value::Null)),
    };
    ctx.hooks().add(
        "title_save_pre",
        "wp_filter_kses",
        10,
        filter_kses_cb.clone(),
    );
    if unfiltered_html {
        ctx.hooks().add(
            "pre_comment_content",
            "wp_filter_post_kses",
            10,
            filter_post_kses_cb.clone(),
        );
    } else {
        ctx.hooks()
            .add("pre_comment_content", "wp_filter_kses", 10, filter_kses_cb);
    }
    ctx.hooks().add(
        "content_save_pre",
        "wp_filter_global_styles_post",
        9,
        global_styles_cb.clone(),
    );
    ctx.hooks().add(
        "content_filtered_save_pre",
        "wp_filter_global_styles_post",
        9,
        global_styles_cb,
    );
    ctx.hooks().add(
        "content_save_pre",
        "wp_filter_post_kses",
        10,
        filter_post_kses_cb.clone(),
    );
    ctx.hooks().add(
        "excerpt_save_pre",
        "wp_filter_post_kses",
        10,
        filter_post_kses_cb.clone(),
    );
    ctx.hooks().add(
        "content_filtered_save_pre",
        "wp_filter_post_kses",
        10,
        filter_post_kses_cb,
    );
}

/// kses.php::kses_remove_filters(): removes all KSES input form content filters.
pub fn kses_remove_filters<C: HookContext>(ctx: &mut C) {
    ctx.hooks().remove("title_save_pre", "wp_filter_kses", 10);
    ctx.hooks()
        .remove("pre_comment_content", "wp_filter_post_kses", 10);
    ctx.hooks()
        .remove("pre_comment_content", "wp_filter_kses", 10);
    ctx.hooks()
        .remove("content_save_pre", "wp_filter_global_styles_post", 9);
    ctx.hooks().remove(
        "content_filtered_save_pre",
        "wp_filter_global_styles_post",
        9,
    );
    ctx.hooks()
        .remove("content_save_pre", "wp_filter_post_kses", 10);
    ctx.hooks()
        .remove("excerpt_save_pre", "wp_filter_post_kses", 10);
    ctx.hooks()
        .remove("content_filtered_save_pre", "wp_filter_post_kses", 10);
}

/// kses.php::kses_init( $unfiltered_html ): removes KSES filters, then adds
/// them if the current user does not have `unfiltered_html`.
pub fn kses_init<C: KsesContext + 'static>(ctx: &mut C, unfiltered_html: bool) {
    kses_remove_filters(ctx);
    if !unfiltered_html {
        kses_init_filters(ctx, unfiltered_html);
    }
}

/// kses.php::_wp_kses_split_callback( $matches ).
pub fn split_callback<C: KsesContext>(
    ctx: &mut C,
    match0: &[u8],
    context: &Value,
    allowed: &PhpArray,
) -> Result<Vec<u8>, ProtocolError> {
    split2(ctx, match0, context, allowed)
}
fn content<C: KsesContext>(
    ctx: &mut C,
    text: &[u8],
    context: &Value,
    allowed: &PhpArray,
    depth: usize,
) -> Result<Vec<u8>, ProtocolError> {
    if depth > 256 {
        return Err(ProtocolError("KSES recursive content limit"));
    }
    let has_control = text.iter().any(|b| matches!(b, 0..=8 | 11 | 12 | 14..=31));
    let normalized = if !has_control && !text.contains(&b'&') {
        text.to_vec()
    } else if !has_control {
        crate::entities::normalize_entities(text, b"html", ctx.url_entity_tables())
    } else {
        crate::entities::normalize_entities(
            &protocols::no_null(text, false),
            b"html",
            ctx.url_entity_tables(),
        )
    };
    let text = if ctx.hooks().observes_filter("pre_kses") {
        let filtered = apply_filters(
            ctx,
            "pre_kses",
            Value::String(normalized),
            &[context.clone(), Value::Array(allowed.clone())],
        );
        if ctx.hooks().is_aborted() {
            return Err(ProtocolError("KSES callback failed"));
        }
        let Value::String(text) = filtered else {
            return Err(ProtocolError(
                "KSES non-string pre-filter diagnostic adapter",
            ));
        };
        text
    } else {
        ctx.hooks().record_unobserved_filter("pre_kses");
        normalized
    };
    split_content(ctx, &text, context, allowed, depth)
}
fn split_content<C: KsesContext>(
    ctx: &mut C,
    text: &[u8],
    context: &Value,
    allowed: &PhpArray,
    depth: usize,
) -> Result<Vec<u8>, ProtocolError> {
    if !text.contains(&b'<') && !text.contains(&b'>') {
        return Ok(text.to_vec());
    }
    let mut out = Vec::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        if text[at] == b'>' {
            out.extend_from_slice(b"&gt;");
            at += 1;
            continue;
        }
        if text[at] != b'<' {
            out.push(text[at]);
            at += 1;
            continue;
        }
        let rest = &text[at..];
        let mut end = rest
            .iter()
            .position(|b| *b == b'>')
            .map_or(rest.len(), |i| i + 1);
        if rest.starts_with(b"<!--") {
            let newline = rest.iter().position(|b| *b == b'\n').unwrap_or(rest.len());
            if let Some(close) = rest
                .windows(3)
                .position(|s| s == b"-->")
                .filter(|i| i + 3 <= newline)
            {
                end = close + 3;
            } else if newline == rest.len() {
                end = rest.len();
            } else if newline + 1 == rest.len() {
                end = newline;
            }
        }
        out.extend(token(ctx, &rest[..end], context, allowed, depth)?);
        at += end;
    }
    Ok(out)
}
fn stable<C: KsesContext>(
    ctx: &mut C,
    input: &[u8],
    context: &Value,
    allowed: &PhpArray,
    depth: usize,
) -> Result<Vec<u8>, ProtocolError> {
    let mut previous = input.to_vec();
    for _ in 0..256 {
        let next = content(ctx, &previous, context, allowed, depth + 1)?;
        if next == previous {
            return Ok(next);
        }
        previous = next;
    }
    Err(ProtocolError("KSES recursive filter stability limit"))
}
fn token<C: KsesContext>(
    ctx: &mut C,
    input: &[u8],
    context: &Value,
    allowed: &PhpArray,
    depth: usize,
) -> Result<Vec<u8>, ProtocolError> {
    let text = protocols::replace_all(input, b"\\\"", b"\"");
    if !text.starts_with(b"<") {
        return Ok(b"&gt;".to_vec());
    }
    let bogus = text.ends_with(b">")
        && !text[..text.len() - 1].contains(&b'>')
        && (text.starts_with(b"</") && text.get(2).is_some_and(|b| !b.is_ascii_alphabetic())
            || text.starts_with(b"<!") && text.get(2).is_some_and(u8::is_ascii_lowercase));
    if bogus {
        let inner = stable(ctx, &text[2..text.len() - 1], context, allowed, depth)?;
        let mut out = text[..2].to_vec();
        out.extend(inner);
        out.push(b'>');
        return Ok(out);
    }
    if text.starts_with(b"<!--") {
        let inner =
            protocols::replace_all(&protocols::replace_all(&text, b"<!--", b""), b"-->", b"");
        let inner = stable(ctx, &inner, context, allowed, depth)?;
        if inner.is_empty() {
            return Ok(Vec::new());
        }
        let mut cleaned = Vec::new();
        for byte in inner {
            if byte != b'-' || cleaned.last() != Some(&b'-') {
                cleaned.push(byte);
            }
        }
        if cleaned.last() == Some(&b'-') {
            cleaned.pop();
        }
        let mut out = b"<!--".to_vec();
        out.extend(cleaned);
        out.extend_from_slice(b"-->");
        return Ok(out);
    }
    let mut at = 1;
    while text.get(at).is_some_and(|b| space(*b)) {
        at += 1;
    }
    let closing = text.get(at) == Some(&b'/');
    if closing {
        at += 1;
        while text.get(at).is_some_and(|b| space(*b)) {
            at += 1;
        }
    }
    let start = at;
    while text
        .get(at)
        .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'-')
    {
        at += 1;
    }
    if at == start {
        return Ok(Vec::new());
    }
    let name = &text[start..at];
    let raw = &text[at..];
    let raw = raw.strip_suffix(b">").unwrap_or(raw);
    if raw.contains(&b'>') {
        return Ok(Vec::new());
    }
    let tags = if let Value::Array(tags) = context {
        validate_policy(tags)?;
        tags.clone()
    } else {
        policy(ctx, context)?
    };
    if lookup(&tags, &name.to_ascii_lowercase()).is_none_or(|v| matches!(v, Value::Null)) {
        return Ok(Vec::new());
    }
    if closing {
        let mut out = b"</".to_vec();
        out.extend_from_slice(name);
        out.push(b'>');
        return Ok(out);
    }
    attributes(ctx, name, raw, &tags, allowed)
}

/// blocks.php::_filter_block_content_callback and its caller's byte-regex pass.
/// Matches cannot cross a newline; rtrim removes every trailing dash.
fn repair_block_comments(input: &[u8]) -> Vec<u8> {
    if !input.windows(4).any(|s| s == b"--->") {
        return input.to_vec();
    }
    let mut out = Vec::with_capacity(input.len());
    let mut at = 0;
    while at < input.len() {
        if input[at..].starts_with(b"<!--") {
            let start = at + 4;
            let end = input[start..]
                .iter()
                .position(|b| *b == b'\n')
                .map_or(input.len(), |i| start + i);
            if let Some(close) = input[start..end].windows(4).position(|s| s == b"--->") {
                let mut content_end = start + close;
                while content_end > start && input[content_end - 1] == b'-' {
                    content_end -= 1;
                }
                out.extend_from_slice(b"<!--");
                out.extend_from_slice(&input[start..content_end]);
                out.extend_from_slice(b"-->");
                at = start + close + 4;
                continue;
            }
            let after = (end + 1).min(input.len());
            out.extend_from_slice(&input[at..after]);
            at = after;
            continue;
        }
        out.push(input[at]);
        at += 1;
    }
    out
}
/// blocks.php::filter_block_core_template_part_attributes. This rule applies to
/// nested values too, because the pinned recursive filter passes block context.
pub fn template_part_attribute<C: KsesContext>(
    ctx: &mut C,
    value: Value,
    name: &Value,
    context: &Value,
) -> Result<Value, ProtocolError> {
    if !value.to_bool() || *name != Value::String(b"tagName".to_vec()) {
        return Ok(value);
    }
    let tags = if let Value::Array(tags) = context {
        tags.clone()
    } else {
        policy(ctx, context)?
    };
    let key = match &value {
        Value::String(bytes) => Key::from_bytes(bytes.clone()),
        Value::Int(n) => Key::Int(*n),
        Value::Bool(flag) => Key::Int(i64::from(*flag)),
        Value::Float(n)
            if n.is_finite()
                && n.fract() == 0.0
                && *n >= i64::MIN as f64
                && *n < -(i64::MIN as f64) =>
        {
            Key::Int(*n as i64)
        }
        _ => {
            return Err(ProtocolError(
                "template-part tagName array-key diagnostic adapter",
            ));
        }
    };
    if tags
        .iter()
        .any(|(candidate, allowed)| *candidate == key && !matches!(allowed, Value::Null))
    {
        Ok(value)
    } else {
        Ok(Value::String(Vec::new()))
    }
}
/// blocks.php::filter_block_kses_value. PHP foreach visits the original entries;
/// changed keys are removed and reinserted in order, with collisions preserved.
pub fn block_value<C: KsesContext>(
    ctx: &mut C,
    value: Value,
    context: &Value,
    allowed: &PhpArray,
    block_name: Option<&[u8]>,
) -> Result<Value, ProtocolError> {
    stacker::maybe_grow(64 * 1024, 2 * 1024 * 1024, || match value {
        Value::Array(mut array) => {
            let entries: Vec<_> = array.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            for (key, value) in entries {
                let key_value = match &key {
                    Key::Int(n) => Value::Int(*n),
                    Key::String(s) => Value::String(s.clone()),
                };
                let filtered_key =
                    block_value(ctx, key_value.clone(), context, allowed, block_name)?;
                let mut filtered_value = block_value(ctx, value, context, allowed, block_name)?;
                if block_name == Some(b"core/template-part".as_slice()) {
                    filtered_value =
                        template_part_attribute(ctx, filtered_value, &filtered_key, context)?;
                }
                if filtered_key != key_value {
                    array.remove(&key);
                }
                let key = match filtered_key {
                    Value::Int(n) => Key::Int(n),
                    Value::String(s) => Key::from_bytes(s),
                    _ => unreachable!("array keys stay strings or integers"),
                };
                array.insert(key, filtered_value);
            }
            Ok(Value::Array(array))
        }
        Value::String(bytes) => {
            let protocols = if allowed.is_empty() {
                protocols::allowed_protocols(ctx)?
            } else {
                allowed.clone()
            };
            Ok(Value::String(content(ctx, &bytes, context, &protocols, 0)?))
        }
        scalar => Ok(scalar),
    })
}
/// blocks.php::filter_block_kses. The parser's saved HTML/content stays intact;
/// only attributes and nested blocks are filtered.
pub fn block<C: KsesContext>(
    ctx: &mut C,
    mut block: wprs_blocks::Block,
    context: &Value,
    allowed: &PhpArray,
) -> Result<wprs_blocks::Block, ProtocolError> {
    stacker::maybe_grow(64 * 1024, 2 * 1024 * 1024, || {
        let attrs = std::mem::replace(&mut block.attrs, Value::Null);
        block.attrs = block_value(ctx, attrs, context, allowed, block.name.as_deref())?;
        let children = std::mem::take(&mut block.inner_blocks);
        block.inner_blocks = children
            .into_iter()
            .map(|child| self::block(ctx, child, context, allowed))
            .collect::<Result<_, _>>()?;
        Ok(block)
    })
}
/// blocks.php::filter_block_content; shared dependency of the default pre_kses
/// block callback. The callback's remove/re-add behavior is registered separately.
pub fn filter_block_content<C: KsesContext>(
    ctx: &mut C,
    text: &[u8],
    context: &Value,
    allowed: &PhpArray,
) -> Result<Vec<u8>, ProtocolError> {
    let text = repair_block_comments(text);
    let blocks = wprs_blocks::parse_blocks(ctx, &text).map_err(ProtocolError)?;
    let blocks = blocks
        .into_iter()
        .map(|block| self::block(ctx, block, context, allowed))
        .collect::<Result<Vec<_>, _>>()?;
    wprs_blocks::serialize::blocks(&blocks)
        .map_err(|_| ProtocolError("block attribute JSON repair/serialization adapter"))
}
