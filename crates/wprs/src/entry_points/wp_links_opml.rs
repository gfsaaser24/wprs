//! wp-links-opml.php: the OPML document of link categories and their
//! bookmarks.
use crate::Ctx;
use crate::admin::links::bookmark_api::get_bookmarks;
use wprs_feeds::Response;
use wprs_formatting::url::esc_url;
use wprs_hooks::{HookContext, apply_filters_ref_array, do_action_ref_array};
use wprs_model::taxonomy_api::TaxonomyRegistry;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::taxonomy_functions as tf;

type Result<T> = std::result::Result<T, String>;

fn urldecode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn parse_link_cat_query(uri: &str) -> Option<String> {
    let (_, query) = uri.split_once('?')?;
    let mut found = None;
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if urldecode(k) == "link_cat" {
            found = Some(urldecode(v));
        }
    }
    found
}

/// Renders the `wp-links-opml.php` body, firing `opml_head`, `link_category`,
/// and `link_title` hooks.
pub(crate) fn render(
    ctx: &mut Ctx,
    reg: &TaxonomyRegistry,
    link_cat_raw: Option<&str>,
) -> Result<Vec<u8>> {
    let link_cat: Value = match link_cat_raw {
        Some(raw) if !raw.is_empty() && raw != "0" => {
            if raw == "all" {
                Value::String(b"all".to_vec())
            } else {
                let decoded = urldecode(raw);
                let n = Value::String(decoded.into_bytes()).to_int().abs();
                Value::Int(n)
            }
        }
        _ => Value::String(Vec::new()),
    };

    // get_bloginfo( 'name', 'display' ), then esc_attr.
    let name = match wprs_options::get(ctx, "blogname", None) {
        Ok(Value::String(s)) => s,
        Ok(_) => Vec::new(),
        Err(e) => return Err(e.to_string()),
    };
    let name = crate::login::filter(ctx, "bloginfo", &name, &[Value::String(b"name".to_vec())])?;
    let name = wprs_feeds::content::esc_attr(ctx, &name).map_err(|e| e.to_string())?;
    // do_action( 'opml_head' ): fires user hooks plus the core the_generator( 'comment' ).
    do_action_ref_array(ctx, "opml_head", &[]);
    let generator =
        wprs_feeds::rss2::the_generator_of(ctx, "comment").map_err(|e| e.to_string())?;
    let now = {
        use wprs_options::transients::TransientContext;
        ctx.unix_time().map_err(|e| e.to_string())?
    };
    let date = chrono::DateTime::from_timestamp(now, 0)
        .ok_or("an unrepresentable request time")?
        .format("%a, %d %b %Y %H:%M:%S")
        .to_string();
    let links_tpl = wprs_feeds::i18n::translate(ctx, "Links for %s")
        .unwrap_or_else(|_| "Links for %s".to_owned());
    let links_title = wprs_feeds::i18n::sprintf_str(&links_tpl, &[&String::from_utf8_lossy(&name)]);
    let mut body = Vec::new();
    body.extend_from_slice(
        b"<?xml version=\"1.0\"?>\n<opml version=\"1.0\">\n\t<head>\n\t\t<title>\n\t\t",
    );
    body.extend_from_slice(links_title.as_bytes());
    body.extend_from_slice(b"\t\t</title>\n\t\t<dateCreated>");
    body.extend_from_slice(date.as_bytes());
    body.extend_from_slice(b" GMT</dateCreated>\n\t\t");
    body.extend_from_slice(&generator);
    body.extend_from_slice(b"\t</head>\n\t<body>\n");

    let link_cat_empty = match &link_cat {
        Value::Null | Value::Bool(false) | Value::Int(0) => true,
        Value::String(b) => b.is_empty() || b == b"0",
        _ => false,
    };
    let mut term_args = PhpArray::new();
    term_args.insert(
        Key::from_bytes(b"taxonomy".to_vec()),
        Value::String(b"link_category".to_vec()),
    );
    term_args.insert(Key::from_bytes(b"hierarchical".to_vec()), Value::Int(0));
    if !link_cat_empty {
        term_args.insert(Key::from_bytes(b"include".to_vec()), link_cat);
    }
    let cats = tf::get_terms(
        ctx,
        reg,
        &Value::Array(term_args),
        &Value::String(Vec::new()),
    )
    .map_err(|e| e.to_string())?;

    if let Value::Array(cat_arr) = cats {
        for (_, cat_val) in cat_arr.iter() {
            let props = match cat_val {
                Value::Array(a) => a,
                Value::Object { properties, .. } => properties,
                _ => continue,
            };
            let cat_id = props.get_bytes(b"term_id").map_or(0, Value::to_int);
            let cat_name_val = props
                .get_bytes(b"name")
                .cloned()
                .unwrap_or_else(|| Value::String(Vec::new()));
            let catname = apply_filters_ref_array(ctx, "link_category", &[cat_name_val]);
            let catname_esc = wprs_feeds::content::esc_attr(ctx, &catname.to_string_bytes())
                .map_err(|e| e.to_string())?;
            body.extend_from_slice(b"<outline type=\"category\" title=\"");
            body.extend_from_slice(&catname_esc);
            body.extend_from_slice(b"\">\n\t");

            let mut bm_args = PhpArray::new();
            bm_args.insert(Key::from_bytes(b"category".to_vec()), Value::Int(cat_id));
            let bookmarks =
                get_bookmarks(ctx, reg, &Value::Array(bm_args)).map_err(|e| e.to_string())?;
            if let Value::Array(bm_arr) = bookmarks {
                for (_, bm_val) in bm_arr.iter() {
                    let bprops = match bm_val {
                        Value::Array(a) => a,
                        Value::Object { properties, .. } => properties,
                        _ => continue,
                    };
                    let raw_title = bprops
                        .get_bytes(b"link_name")
                        .cloned()
                        .unwrap_or_else(|| Value::String(Vec::new()));
                    let title = apply_filters_ref_array(ctx, "link_title", &[raw_title]);
                    let title_esc = wprs_feeds::content::esc_attr(ctx, &title.to_string_bytes())
                        .map_err(|e| e.to_string())?;
                    let rss_raw = bprops
                        .get_bytes(b"link_rss")
                        .cloned()
                        .unwrap_or_else(|| Value::String(Vec::new()));
                    let rss_esc = esc_url(ctx, rss_raw, Value::Null, Value::Null)
                        .map_err(|e| format!("{e:?}"))?
                        .to_string_bytes();
                    let url_raw = bprops
                        .get_bytes(b"link_url")
                        .cloned()
                        .unwrap_or_else(|| Value::String(Vec::new()));
                    let url_esc = esc_url(ctx, url_raw, Value::Null, Value::Null)
                        .map_err(|e| format!("{e:?}"))?
                        .to_string_bytes();
                    let updated = bprops
                        .get_bytes(b"link_updated")
                        .map(Value::to_string_bytes)
                        .unwrap_or_default();

                    body.extend_from_slice(b"<outline text=\"");
                    body.extend_from_slice(&title_esc);
                    body.extend_from_slice(b"\" type=\"link\" xmlUrl=\"");
                    body.extend_from_slice(&rss_esc);
                    body.extend_from_slice(b"\" htmlUrl=\"");
                    body.extend_from_slice(&url_esc);
                    body.extend_from_slice(b"\" updated=\"\n\t\t\t\t\t\t\t");
                    if updated != b"0000-00-00 00:00:00" {
                        body.extend_from_slice(&updated);
                    }
                    body.extend_from_slice(b"\" />\n\t\t");
                }
            }
            body.extend_from_slice(b"</outline>\n\t");
        }
    }

    body.extend_from_slice(b"</body>\n</opml>\n");
    Ok(body)
}

/// Accumulated globals populated by `wp-admin/link-parse-opml.php`
/// (`$names`, `$urls`, `$targets`, `$descriptions`, `$feeds`).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct OpmlParseState {
    pub names: Vec<String>,
    pub urls: Vec<String>,
    pub targets: Vec<String>,
    pub descriptions: Vec<String>,
    pub feeds: Vec<String>,
}

/// `wp-admin/link-parse-opml.php::startElement( $parser, $tag_name, $attrs )`.
pub(crate) fn start_element(state: &mut OpmlParseState, tag_name: &str, attrs: &PhpArray) {
    if tag_name == "OUTLINE" {
        let mut name = String::new();
        if let Some(v) = attrs.get(&Key::from_bytes(b"TEXT".to_vec()))
            && !matches!(v, Value::Null)
        {
            name = String::from_utf8_lossy(&v.to_string_bytes()).into_owned();
        }
        if let Some(v) = attrs.get(&Key::from_bytes(b"TITLE".to_vec()))
            && !matches!(v, Value::Null)
        {
            name = String::from_utf8_lossy(&v.to_string_bytes()).into_owned();
        }
        let mut url = String::new();
        if let Some(v) = attrs.get(&Key::from_bytes(b"URL".to_vec()))
            && !matches!(v, Value::Null)
        {
            url = String::from_utf8_lossy(&v.to_string_bytes()).into_owned();
        }
        if let Some(v) = attrs.get(&Key::from_bytes(b"HTMLURL".to_vec()))
            && !matches!(v, Value::Null)
        {
            url = String::from_utf8_lossy(&v.to_string_bytes()).into_owned();
        }
        let get_or_empty = |k: &[u8]| -> String {
            attrs
                .get(&Key::from_bytes(k.to_vec()))
                .filter(|v| !matches!(v, Value::Null))
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_default()
        };

        state.names.push(name);
        state.urls.push(url);
        state.targets.push(get_or_empty(b"TARGET"));
        state.feeds.push(get_or_empty(b"XMLURL"));
        state.descriptions.push(get_or_empty(b"DESCRIPTION"));
    }
}

/// `wp-admin/link-parse-opml.php::endElement( $parser, $tag_name )`.
pub(crate) fn end_element(_state: &mut OpmlParseState, _tag_name: &str) {
    // Nothing to do.
}

fn decode_xml_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp + 1..];
        if let Some(semi) = rest.find(';') {
            let entity = &rest[..semi];
            let decoded = match entity {
                "amp" => Some("&".to_string()),
                "lt" => Some("<".to_string()),
                "gt" => Some(">".to_string()),
                "quot" => Some("\"".to_string()),
                "apos" => Some("'".to_string()),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                        .map(|c| c.to_string())
                }
                _ if entity.starts_with('#') => entity[1..]
                    .parse::<u32>()
                    .ok()
                    .and_then(char::from_u32)
                    .map(|c| c.to_string()),
                _ => None,
            };
            if let Some(s) = decoded {
                out.push_str(&s);
                rest = &rest[semi + 1..];
                continue;
            }
        }
        out.push('&');
    }
    out.push_str(rest);
    out
}

/// Parses an OPML XML string using `start_element` and `end_element`
/// with PHP `xml_parser_create()` case-folding semantics.
pub(crate) fn parse_opml(opml: &str) -> OpmlParseState {
    let mut state = OpmlParseState::default();
    let bytes = opml.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if bytes[i..].starts_with(b"<!--") {
            if let Some(end) = opml[i + 4..].find("-->") {
                i = i + 4 + end + 3;
            } else {
                break;
            }
            continue;
        }
        if bytes[i..].starts_with(b"<?") {
            if let Some(end) = opml[i + 2..].find("?>") {
                i = i + 2 + end + 2;
            } else {
                break;
            }
            continue;
        }
        if bytes[i..].starts_with(b"<!") {
            if let Some(end) = opml[i + 2..].find('>') {
                i = i + 2 + end + 1;
            } else {
                break;
            }
            continue;
        }
        let is_close = i + 1 < bytes.len() && bytes[i + 1] == b'/';
        let name_start = if is_close { i + 2 } else { i + 1 };
        let mut j = name_start;
        while j < bytes.len() && !matches!(bytes[j], b' ' | b'\t' | b'\r' | b'\n' | b'>' | b'/') {
            j += 1;
        }
        let tag_name = opml[name_start..j].to_ascii_uppercase();
        if is_close {
            end_element(&mut state, &tag_name);
            while j < bytes.len() && bytes[j] != b'>' {
                j += 1;
            }
            i = (j + 1).min(bytes.len());
            continue;
        }
        let mut attrs = PhpArray::new();
        let mut self_closing = false;
        while j < bytes.len() {
            while j < bytes.len() && matches!(bytes[j], b' ' | b'\t' | b'\r' | b'\n') {
                j += 1;
            }
            if j >= bytes.len() {
                break;
            }
            if bytes[j] == b'>' {
                j += 1;
                break;
            }
            if bytes[j] == b'/' && j + 1 < bytes.len() && bytes[j + 1] == b'>' {
                self_closing = true;
                j += 2;
                break;
            }
            let attr_start = j;
            while j < bytes.len()
                && !matches!(bytes[j], b'=' | b' ' | b'\t' | b'\r' | b'\n' | b'>' | b'/')
            {
                j += 1;
            }
            let attr_name = opml[attr_start..j].to_ascii_uppercase();
            while j < bytes.len() && matches!(bytes[j], b' ' | b'\t' | b'\r' | b'\n') {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'=' {
                j += 1;
                while j < bytes.len() && matches!(bytes[j], b' ' | b'\t' | b'\r' | b'\n') {
                    j += 1;
                }
                if j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                    let quote = bytes[j];
                    j += 1;
                    let val_start = j;
                    while j < bytes.len() && bytes[j] != quote {
                        j += 1;
                    }
                    let val = decode_xml_entities(&opml[val_start..j]);
                    if j < bytes.len() {
                        j += 1;
                    }
                    if !attr_name.is_empty() {
                        attrs.insert(
                            Key::from_bytes(attr_name.into_bytes()),
                            Value::String(val.into_bytes()),
                        );
                    }
                }
            }
        }
        if !tag_name.is_empty() {
            start_element(&mut state, &tag_name, &attrs);
            if self_closing {
                end_element(&mut state, &tag_name);
            }
        }
        i = j;
    }
    state
}

pub(crate) fn serve(ctx: &mut Ctx) -> Result<Option<Response>> {
    for hook in ["get_terms_args", "get_terms", "list_terms_exclusions"] {
        if ctx.hooks().has(hook, None, None).to_bool() {
            return Err(format!("wp-links-opml.php with {hook} callbacks"));
        }
    }
    let charset = match wprs_options::get(ctx, "blog_charset", None) {
        Ok(Value::String(s)) => s,
        Ok(_) => Vec::new(),
        Err(e) => return Err(e.to_string()),
    };
    let uri = String::from_utf8_lossy(&ctx.request_uri);
    let link_cat_raw = parse_link_cat_query(&uri);
    let reg = TaxonomyRegistry::with_core_defaults();
    let body = render(ctx, &reg, link_cat_raw.as_deref())?;
    let mut content_type = b"text/xml; charset=".to_vec();
    content_type.extend_from_slice(&charset);
    Ok(Some(Response {
        status: 200,
        headers: vec![(
            "Content-Type".into(),
            String::from_utf8(content_type).map_err(|_| "a non-UTF-8 blog_charset")?,
        )],
        body,
    }))
}
