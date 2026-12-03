//! `wp-includes/post-formats.php` functions: `get_post_format_slugs`,
//! `get_post_format_string`, `has_post_format`, `get_post_format_link`,
//! `_post_format_link`, `_post_format_get_term`, `_post_format_get_terms`,
//! and `_post_format_wp_get_object_terms`.

pub use crate::post_save::set_post_format;
use crate::{RestContext, RestError, posts};
use wprs_formatting::query_arg::{add_query_arg, remove_query_arg};
use wprs_formatting::strings::sanitize_key;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::wp_query::get_post_format_string as core_format_string;

fn sql_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\'', "\\'")
}

/// The canonical post format slugs in `get_post_format_strings()` order.
pub const POST_FORMAT_SLUGS: &[&str] = &[
    "standard", "aside", "chat", "gallery", "link", "image", "quote", "status", "video", "audio",
];

/// `post-formats.php::get_post_format_slugs()`.
pub fn get_post_format_slugs() -> PhpArray {
    let mut out = PhpArray::new();
    for slug in POST_FORMAT_SLUGS {
        out.insert(
            Key::from_bytes(slug.as_bytes().to_vec()),
            Value::String(slug.as_bytes().to_vec()),
        );
    }
    out
}

/// `post-formats.php::get_post_format_string( $slug )`.
pub fn get_post_format_string(slug: &Value) -> Vec<u8> {
    if !slug.to_bool() {
        return b"Standard".to_vec();
    }
    let bytes = slug.to_string_bytes();
    core_format_string(&bytes).as_bytes().to_vec()
}

fn strip_prefix(slug: &[u8]) -> Vec<u8> {
    let needle = b"post-format-";
    let mut out = Vec::with_capacity(slug.len());
    let mut i = 0;
    while i < slug.len() {
        if slug[i..].starts_with(needle) {
            i += needle.len();
        } else {
            out.push(slug[i]);
            i += 1;
        }
    }
    out
}

/// `post-formats.php::has_post_format( $format = array(), $post = null )`.
pub fn has_post_format<C: RestContext>(
    ctx: &mut C,
    format: &Value,
    post_id: i64,
) -> Result<bool, RestError> {
    if post_id <= 0 {
        return Ok(false);
    }
    if posts::get_post(ctx, post_id)?.is_none() {
        return Ok(false);
    }
    let mut prefixed: Vec<Vec<u8>> = Vec::new();
    if format.to_bool() {
        match format {
            Value::Array(arr) => {
                for (_, item) in arr.iter() {
                    let s = sanitize_key(ctx, &item.to_string_bytes()).to_string_bytes();
                    prefixed.push([b"post-format-".as_slice(), s.as_slice()].concat());
                }
            }
            other => {
                let s = sanitize_key(ctx, &other.to_string_bytes()).to_string_bytes();
                prefixed.push([b"post-format-".as_slice(), s.as_slice()].concat());
            }
        }
    }
    let prefix = ctx.table_prefix();
    let rows = ctx.query_rows(&format!(
        "SELECT t.term_id, t.name, t.slug FROM {prefix}terms AS t \
         INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id \
         INNER JOIN {prefix}term_relationships AS tr ON tr.term_taxonomy_id = tt.term_taxonomy_id \
         WHERE tt.taxonomy = 'post_format' AND tr.object_id = {post_id}"
    ))?;
    if rows.is_empty() {
        return Ok(false);
    }
    if prefixed.is_empty() {
        return Ok(true);
    }
    for row in &rows {
        let tid = crate::post_writes::field(row, "term_id");
        let name = crate::post_writes::field(row, "name");
        let slug = crate::post_writes::field(row, "slug");
        for target in &prefixed {
            if target == &slug || target == &name || target == &tid {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// `post-formats.php::_post_format_link( $link, $term, $taxonomy )`.
pub fn _post_format_link<C: RestContext>(
    ctx: &mut C,
    link: &[u8],
    term_slug: &[u8],
    taxonomy: &[u8],
) -> Result<Vec<u8>, RestError> {
    if taxonomy != b"post_format" {
        return Ok(link.to_vec());
    }
    let short = strip_prefix(term_slug);
    let permalink_structure = wprs_options::get(ctx, "permalink_structure", None)
        .map_err(|_| RestError::Database)?
        .to_string_bytes();
    if !permalink_structure.is_empty() {
        let from = [b"/".as_slice(), term_slug].concat();
        let to = [b"/".as_slice(), short.as_slice()].concat();
        if from.is_empty() {
            return Ok(link.to_vec());
        }
        let mut out = Vec::with_capacity(link.len());
        let mut i = 0;
        while i < link.len() {
            if link[i..].starts_with(&from) {
                out.extend_from_slice(&to);
                i += from.len();
            } else {
                out.push(link[i]);
                i += 1;
            }
        }
        Ok(out)
    } else {
        let stripped = remove_query_arg(ctx, &Value::String(b"post_format".to_vec()), link)
            .map_err(|_| RestError::Database)?;
        add_query_arg(
            ctx,
            &[(b"post_format".to_vec(), Value::String(short))],
            &stripped,
        )
        .map_err(|_| RestError::Database)
    }
}

/// `post-formats.php::get_post_format_link( $format )`.
pub fn get_post_format_link<C: RestContext>(
    ctx: &mut C,
    format: &[u8],
) -> Result<Value, RestError> {
    let target_slug = [b"post-format-".as_slice(), format].concat();
    let esc = sql_escape(&String::from_utf8_lossy(&target_slug));
    let prefix = ctx.table_prefix();
    let rows = ctx.query_rows(&format!(
        "SELECT t.term_id, t.slug FROM {prefix}terms AS t \
         INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id \
         WHERE tt.taxonomy = 'post_format' AND t.slug = '{esc}' LIMIT 1"
    ))?;
    let Some(row) = rows.first() else {
        return Ok(Value::Bool(false));
    };
    let slug = crate::post_writes::field(row, "slug");
    let home = wprs_options::get(ctx, "home", None)
        .map_err(|_| RestError::Database)?
        .to_string_bytes();
    let home_trimmed = home.strip_suffix(b"/").unwrap_or(&home);
    let permalink_structure = wprs_options::get(ctx, "permalink_structure", None)
        .map_err(|_| RestError::Database)?
        .to_string_bytes();
    let raw_link = if !permalink_structure.is_empty() {
        let front = permalink_structure
            .split(|&b| b == b'%')
            .next()
            .unwrap_or(b"");
        let front_trimmed = front.strip_prefix(b"/").unwrap_or(front);
        let mut url = Vec::new();
        url.extend_from_slice(home_trimmed);
        url.push(b'/');
        if !front_trimmed.is_empty() {
            url.extend_from_slice(front_trimmed);
            if !url.ends_with(b"/") {
                url.push(b'/');
            }
        }
        url.extend_from_slice(b"type/");
        url.extend_from_slice(&slug);
        if permalink_structure.ends_with(b"/") {
            url.push(b'/');
        }
        url
    } else {
        let base = [home_trimmed, b"/"].concat();
        add_query_arg(
            ctx,
            &[(b"post_format".to_vec(), Value::String(slug.clone()))],
            &base,
        )
        .map_err(|_| RestError::Database)?
    };
    let filtered = _post_format_link(ctx, &raw_link, &slug, b"post_format")?;
    Ok(Value::String(filtered))
}

/// `post-formats.php::_post_format_get_term( $term )`.
pub fn _post_format_get_term(term: &Value) -> Value {
    let Value::Array(mut map) = term.clone() else {
        return term.clone();
    };
    if let Some(slug) = map.get(&Key::from_bytes(b"slug".to_vec())) {
        let short = strip_prefix(&slug.to_string_bytes());
        let name = get_post_format_string(&Value::String(short));
        map.insert(Key::from_bytes(b"name".to_vec()), Value::String(name));
    }
    Value::Array(map)
}

/// `post-formats.php::_post_format_get_terms( $terms, $taxonomies, $args )`.
pub fn _post_format_get_terms(terms: &Value, taxonomies: &Value, args: &Value) -> Value {
    let has_pf = match taxonomies {
        Value::Array(arr) => arr
            .iter()
            .any(|(_, v)| v.to_string_bytes() == b"post_format"),
        other => other.to_string_bytes() == b"post_format",
    };
    if !has_pf {
        return terms.clone();
    }
    let fields_names = matches!(
        args,
        Value::Array(a) if a.get(&Key::from_bytes(b"fields".to_vec()))
            .is_some_and(|v| v.to_string_bytes() == b"names")
    );
    let Value::Array(arr) = terms else {
        return terms.clone();
    };
    let mut out = PhpArray::new();
    for (k, item) in arr.iter() {
        if fields_names {
            let short = strip_prefix(&item.to_string_bytes());
            let name = get_post_format_string(&Value::String(short));
            out.insert(k.clone(), Value::String(name));
        } else if let Value::Array(mut t) = item.clone() {
            let is_pf = t
                .get(&Key::from_bytes(b"taxonomy".to_vec()))
                .is_some_and(|v| v.to_string_bytes() == b"post_format");
            if is_pf && let Some(slug) = t.get(&Key::from_bytes(b"slug".to_vec())) {
                let short = strip_prefix(&slug.to_string_bytes());
                let name = get_post_format_string(&Value::String(short));
                t.insert(Key::from_bytes(b"name".to_vec()), Value::String(name));
            }
            out.insert(k.clone(), Value::Array(t));
        } else {
            out.insert(k.clone(), item.clone());
        }
    }
    Value::Array(out)
}

/// `post-formats.php::_post_format_wp_get_object_terms( $terms )`.
pub fn _post_format_wp_get_object_terms(terms: &Value) -> Value {
    let Value::Array(arr) = terms else {
        return terms.clone();
    };
    let mut out = PhpArray::new();
    for (k, item) in arr.iter() {
        if let Value::Array(mut t) = item.clone() {
            let is_pf = t
                .get(&Key::from_bytes(b"taxonomy".to_vec()))
                .is_some_and(|v| v.to_string_bytes() == b"post_format");
            if is_pf && let Some(slug) = t.get(&Key::from_bytes(b"slug".to_vec())) {
                let short = strip_prefix(&slug.to_string_bytes());
                let name = get_post_format_string(&Value::String(short));
                t.insert(Key::from_bytes(b"name".to_vec()), Value::String(name));
            }
            out.insert(k.clone(), Value::Array(t));
        } else {
            out.insert(k.clone(), item.clone());
        }
    }
    Value::Array(out)
}
