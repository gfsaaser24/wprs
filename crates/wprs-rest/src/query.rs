//! `wp-includes/query.php::wp_old_slug_redirect()`: the redirect target it
//! would send with `wp_redirect( $link, 301 )`.

use crate::{RestContext, RestError};
use wprs_hooks::apply_filters;
use wprs_php::Value;
use wprs_query::{query_tags, wp_query::WpQuery};

fn query_var(query: &WpQuery, name: &str) -> Value {
    query_tags::get_query_var(
        query,
        &Value::String(name.as_bytes().to_vec()),
        &Value::String(Vec::new()),
    )
}

/// The URL `wp_old_slug_redirect()` redirects to, or `None` when it returns
/// without redirecting.
pub fn wp_old_slug_redirect_link<C: RestContext>(
    ctx: &mut C,
    query: &WpQuery,
) -> Result<Option<Vec<u8>>, RestError> {
    let name = query_var(query, "name");
    if !query.flags.is_404 || matches!(&name, Value::String(s) if s.is_empty()) {
        return Ok(None);
    }
    let mut post_type = if query_var(query, "post_type").to_bool() {
        query_var(query, "post_type")
    } else if query_var(query, "attachment").to_bool() {
        Value::String(b"attachment".to_vec())
    } else if query_var(query, "pagename").to_bool() {
        Value::String(b"page".to_vec())
    } else {
        Value::String(b"post".to_vec())
    };
    if let Value::Array(list) = &post_type {
        if list.iter().count() > 1 {
            return Ok(None);
        }
        let first = list
            .iter()
            .next()
            .map_or(Value::Bool(false), |(_, v)| v.clone());
        post_type = first;
    }
    if wprs_model::post_api::is_post_type_hierarchical(&post_type) {
        return Ok(None);
    }
    let kind = post_type.to_string_bytes();
    let mut id = query_tags::find_post_by_old_slug(ctx, query, &kind)?;
    if id == 0 {
        id = query_tags::find_post_by_old_date(ctx, query, &kind)?;
    }
    let id = apply_filters(ctx, "old_slug_redirect_post_id", Value::Int(id), &[]).to_int();
    if id == 0 {
        return Ok(None);
    }
    let Some(row) = crate::posts::get_post(ctx, id)? else {
        return Ok(None);
    };
    let mut link =
        wprs_feeds::permalinks::get_permalink(ctx, &row).map_err(|_| RestError::Database)?;
    let paged = query_var(query, "paged");
    if paged.to_float() > 1.0 {
        let mut next = wprs_formatting::strings::trailingslashit(&link);
        next.extend_from_slice(b"page/");
        next.extend_from_slice(&paged.to_string_bytes());
        link = wprs_feeds::permalinks::user_trailingslashit(ctx, next, "")
            .map_err(|_| RestError::Database)?;
    } else if query.flags.is_embed {
        let mut next = wprs_formatting::strings::trailingslashit(&link);
        next.extend_from_slice(b"embed");
        link = wprs_feeds::permalinks::user_trailingslashit(ctx, next, "")
            .map_err(|_| RestError::Database)?;
    }
    let link = apply_filters(ctx, "old_slug_redirect_url", Value::String(link), &[]);
    if !link.to_bool() {
        return Ok(None);
    }
    Ok(Some(link.to_string_bytes()))
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    needle.is_empty() || haystack.windows(needle.len()).any(|w| w == needle)
}

/// `wp-includes/post.php::is_local_attachment( $url )`.
pub fn is_local_attachment<C: RestContext>(ctx: &mut C, url: &[u8]) -> Result<bool, RestError> {
    let home =
        wprs_feeds::links::home_url(ctx, b"", Value::Null).map_err(|_| RestError::Database)?;
    if !contains(url, &home) {
        return Ok(false);
    }
    let attachment_url = wprs_feeds::links::home_url(ctx, b"/?attachment_id=", Value::Null)
        .map_err(|_| RestError::Database)?;
    if contains(url, &attachment_url) {
        return Ok(true);
    }
    let id = crate::oembed::url_to_postid(ctx, url)?;
    if id != 0
        && let Some(post) = crate::posts::get_post(ctx, id)?
    {
        return Ok(wprs_query::wp_query::post_field(&post, "post_type") == Some(b"attachment"));
    }
    Ok(false)
}

/// `wp-includes/post.php::wp_get_attachment_thumb_url( $post_id )`.
pub fn wp_get_attachment_thumb_url<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
) -> Result<Value, RestError> {
    let url = wprs_theme::attachment::wp_get_attachment_image_url_value(
        ctx,
        post_id,
        &Value::String(b"thumbnail".to_vec()),
        false,
    )?;
    let Some(url) = url.filter(|u| !u.is_empty() && u != b"0") else {
        return Ok(Value::Bool(false));
    };
    Ok(apply_filters(
        ctx,
        "wp_get_attachment_thumb_url",
        Value::String(url),
        &[Value::Int(post_id)],
    ))
}

/// `wp-includes/post.php::wp_mime_type_icon( $mime, $preferred_ext )`.
pub fn wp_mime_type_icon<C: RestContext>(
    ctx: &mut C,
    mime: &Value,
    preferred_ext: &Value,
) -> Result<Value, RestError> {
    Ok(wprs_theme::attachment::wp_mime_type_icon(
        ctx,
        mime,
        preferred_ext,
    )?)
}

/// `wp-includes/post.php::wp_get_original_image_path( $attachment_id, $unfiltered )`.
pub fn wp_get_original_image_path<C: RestContext>(
    ctx: &mut C,
    attachment_id: i64,
    unfiltered: bool,
    basedir_override: Option<&[u8]>,
) -> Result<Value, RestError> {
    let Some(post) = crate::posts::get_post(ctx, attachment_id)? else {
        return Ok(Value::Bool(false));
    };
    let field = |name: &str| {
        post.iter()
            .find(|(k, _)| k == name)
            .and_then(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    if field("post_type") != b"attachment" {
        return Ok(Value::Bool(false));
    }
    let post_id = Value::String(field("ID")).to_int();
    let mime = field("post_mime_type");
    let prefix = ctx.table_prefix();
    let attached_file = ctx
        .query_column(&format!(
            "SELECT meta_value FROM {prefix}postmeta WHERE post_id = {post_id} AND meta_key = '_wp_attached_file' ORDER BY meta_id LIMIT 1"
        ))?
        .into_iter()
        .next()
        .unwrap_or_default();
    let is_image_ext = attached_file
        .rsplit(|b| *b == b'.')
        .next()
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_slice(),
                b"jpg" | b"jpeg" | b"jpe" | b"gif" | b"png" | b"webp" | b"avif" | b"heic"
            )
        });
    if !mime.starts_with(b"image/") && !is_image_ext {
        return Ok(Value::Bool(false));
    }
    let mut image_file = if attached_file.is_empty() {
        Value::Bool(false)
    } else if attached_file.starts_with(b"/") || attached_file.get(1) == Some(&b':') {
        Value::String(attached_file)
    } else if let Some(basedir) = basedir_override {
        let mut full = basedir.to_vec();
        if !full.ends_with(b"/") {
            full.push(b'/');
        }
        full.extend_from_slice(&attached_file);
        Value::String(full)
    } else if let Some(basedir) = ctx.uploads_basedir() {
        let mut full = basedir.to_string_lossy().into_owned().into_bytes();
        if !full.ends_with(b"/") {
            full.push(b'/');
        }
        full.extend_from_slice(&attached_file);
        Value::String(full)
    } else {
        Value::String(attached_file)
    };
    if !unfiltered {
        image_file =
            wprs_hooks::apply_filters(ctx, "get_attached_file", image_file, &[Value::Int(post_id)]);
    }
    let meta_val = ctx
        .query_column(&format!(
            "SELECT meta_value FROM {prefix}postmeta WHERE post_id = {post_id} AND meta_key = '_wp_attachment_metadata' ORDER BY meta_id LIMIT 1"
        ))?
        .into_iter()
        .next()
        .map_or(Value::Bool(false), |raw| {
            wprs_php::storage::decode_stored(&raw)
        });
    let meta_val = if !unfiltered {
        wprs_hooks::apply_filters(
            ctx,
            "wp_get_attachment_metadata",
            meta_val,
            &[Value::Int(post_id)],
        )
    } else {
        meta_val
    };
    let original_image_name = match &meta_val {
        Value::Array(arr) => arr
            .get(&wprs_php::Key::from_bytes(b"original_image".to_vec()))
            .map(Value::to_string_bytes)
            .filter(|s| !s.is_empty() && s != b"0"),
        _ => None,
    };
    let original_image = match (original_image_name, &image_file) {
        (Some(orig), Value::String(path)) => {
            let dir = match path.iter().rposition(|b| *b == b'/') {
                Some(0) => b"/".as_slice(),
                Some(pos) => &path[..pos],
                None => b".",
            };
            let mut joined = dir.to_vec();
            if !joined.ends_with(b"/") {
                joined.push(b'/');
            }
            joined.extend_from_slice(&orig);
            Value::String(joined)
        }
        _ => image_file,
    };
    Ok(wprs_hooks::apply_filters(
        ctx,
        "wp_get_original_image_path",
        original_image,
        &[Value::Int(post_id)],
    ))
}
