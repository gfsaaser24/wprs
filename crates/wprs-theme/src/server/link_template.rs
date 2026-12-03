//! link-template.php functions that need the authentication context.

use crate::{Ctx, login};
use wprs_php::Value;
use wprs_query::Row;

type Result<T> = std::result::Result<T, String>;

/// get_delete_post_link( $post, '', $force_delete ): None when the post type is
/// unknown or the current user cannot delete the post. EMPTY_TRASH_DAYS keeps
/// its default (30).
pub(crate) fn get_delete_post_link(
    ctx: &mut Ctx,
    post: &Row,
    force_delete: bool,
) -> Result<Option<Vec<u8>>> {
    let post_type = wprs_feeds::content::field(post, "post_type");
    if wprs_model::registry::post_type(&post_type).is_none() {
        return Ok(None);
    }
    let id = wprs_query::wp_query::post_id(post);
    if !wprs_query::QueryContext::query_can(ctx, "delete_post", &[Value::Int(id)])
        .map_err(|e| e.to_string())?
    {
        return Ok(None);
    }
    // sprintf( $post_type_object->_edit_link, $post->ID ).
    let edit_link = match post_type.as_slice() {
        // The template link has two placeholders; PHP raises an ArgumentCountError.
        b"wp_template" | b"wp_template_part" => {
            return Err("delete links of template post types".into());
        }
        b"wp_navigation" => format!("site-editor.php?p=%2Fwp_navigation%2F{id}&canvas=edit"),
        b"wp_global_styles" => "site-editor.php?canvas=edit".to_string(),
        b"revision" => format!("revision.php?revision={id}"),
        b"nav_menu_item"
        | b"custom_css"
        | b"customize_changeset"
        | b"oembed_cache"
        | b"user_request"
        | b"wp_font_family"
        | b"wp_font_face" => String::new(),
        _ => format!("post.php?post={id}"),
    };
    let action = if force_delete { "delete" } else { "trash" };
    let url = login::admin_url(ctx, &edit_link, "admin")?;
    let url = login::add_query_arg(ctx, &[("action", Value::String(action.into()))], &url)?;
    let user = ctx.current_user;
    let nonce = wprs_auth::cookie::wp_create_nonce(
        ctx,
        &Value::String(format!("{action}-post_{id}").into_bytes()),
        user,
        b"",
    )
    .map_err(|e| format!("{e:?}"))?;
    let url = wprs_formatting::query_arg::wp_nonce_url(ctx, &url, &nonce, b"_wpnonce")?;
    login::filter(
        ctx,
        "get_delete_post_link",
        &url,
        &[Value::Int(id), Value::Bool(force_delete)],
    )
    .map(Some)
}

/// get_edit_bookmark_link( $link ): None if user lacks `manage_links`.
pub(crate) fn get_edit_bookmark_link(ctx: &mut Ctx, link_id: i64) -> Result<Option<Vec<u8>>> {
    if !wprs_auth::capabilities::current_user_can(ctx, b"manage_links", &[])
        .map_err(|e| e.to_string())?
    {
        return Ok(None);
    }
    let mut location = login::admin_url(ctx, "link.php?action=edit&amp;link_id=", "admin")?;
    location.extend(link_id.to_string().as_bytes());
    login::filter(
        ctx,
        "get_edit_bookmark_link",
        &location,
        &[Value::Int(link_id)],
    )
    .map(Some)
}

/// is_avatar_comment_type( $comment_type ).
pub(crate) fn is_avatar_comment_type(ctx: &mut Ctx, comment_type: &[u8]) -> bool {
    let mut defaults = wprs_php::PhpArray::new();
    defaults.insert(wprs_php::Key::Int(0), Value::String(b"comment".to_vec()));
    defaults.insert(wprs_php::Key::Int(1), Value::String(b"note".to_vec()));
    let allowed =
        wprs_hooks::apply_filters(ctx, "get_avatar_comment_types", Value::Array(defaults), &[]);
    match allowed {
        Value::Array(arr) => arr
            .iter()
            .any(|(_, v)| matches!(v, Value::String(s) if s.as_slice() == comment_type)),
        Value::String(s) => s.as_slice() == comment_type,
        _ => false,
    }
}

/// get_avatar_data( $id_or_email, $args ).
pub(crate) fn get_avatar_data(
    ctx: &mut Ctx,
    id_or_email: &Value,
    input_args: Option<&wprs_php::PhpArray>,
) -> Result<wprs_php::PhpArray> {
    use wprs_php::{Key, PhpArray};
    let put = |arr: &mut PhpArray, k: &str, v: Value| {
        arr.insert(Key::from_bytes(k.as_bytes().to_vec()), v);
    };
    let opt_default = wprs_options::get(
        ctx,
        "avatar_default",
        Some(Value::String(b"mystery".to_vec())),
    )
    .map_err(|e| e.to_string())?;
    let opt_rating = wprs_options::get(ctx, "avatar_rating", None).map_err(|e| e.to_string())?;

    let mut args = PhpArray::new();
    put(&mut args, "size", Value::Int(96));
    put(&mut args, "height", Value::Null);
    put(&mut args, "width", Value::Null);
    put(&mut args, "default", opt_default.clone());
    put(&mut args, "force_default", Value::Bool(false));
    put(&mut args, "rating", opt_rating);
    put(&mut args, "scheme", Value::Null);
    put(&mut args, "processed_args", Value::Null);
    put(&mut args, "extra_attr", Value::String(Vec::new()));
    if let Some(inp) = input_args {
        for (k, v) in inp.iter() {
            args.insert(k.clone(), v.clone());
        }
    }

    let parse_dim = |v: Option<&Value>, fallback: i64| -> i64 {
        match v {
            Some(Value::Int(n)) if *n != 0 => n.unsigned_abs() as i64,
            Some(Value::Float(f)) if *f != 0.0 => (*f as i64).unsigned_abs() as i64,
            Some(Value::String(s)) => {
                let st = String::from_utf8_lossy(s);
                if let Ok(n) = st.trim().parse::<i64>() {
                    if n != 0 {
                        n.unsigned_abs() as i64
                    } else {
                        fallback
                    }
                } else {
                    fallback
                }
            }
            _ => fallback,
        }
    };
    let size = parse_dim(args.get_bytes(b"size"), 96);
    let height = parse_dim(args.get_bytes(b"height"), size);
    let width = parse_dim(args.get_bytes(b"width"), size);
    put(&mut args, "size", Value::Int(size));
    put(&mut args, "height", Value::Int(height));
    put(&mut args, "width", Value::Int(width));

    let def_empty = args.get_bytes(b"default").is_none_or(|v| !v.to_bool());
    if def_empty {
        put(&mut args, "default", opt_default);
    }
    let def_val = args.get_bytes(b"default").cloned().unwrap_or(Value::Null);
    let def_norm = match &def_val {
        Value::String(s) if matches!(s.as_slice(), b"mm" | b"mystery" | b"mysteryman") => {
            Value::String(b"mm".to_vec())
        }
        Value::String(s) if s.as_slice() == b"gravatar_default" => Value::Bool(false),
        _ => def_val,
    };
    put(&mut args, "default", def_norm);

    let force_default = args.get_bytes(b"force_default").is_some_and(Value::to_bool);
    put(&mut args, "force_default", Value::Bool(force_default));

    let rating = args
        .get_bytes(b"rating")
        .map(|v| v.to_string_bytes().to_ascii_lowercase())
        .unwrap_or_default();
    put(&mut args, "rating", Value::String(rating));
    put(&mut args, "found_avatar", Value::Bool(false));

    let pre = wprs_hooks::apply_filters(
        ctx,
        "pre_get_avatar_data",
        Value::Array(args.clone()),
        std::slice::from_ref(id_or_email),
    );
    let mut args = match pre {
        Value::Array(a) => a,
        _ => args,
    };
    if args
        .get_bytes(b"url")
        .is_some_and(|v| !matches!(v, Value::Null))
    {
        let filtered = wprs_hooks::apply_filters(
            ctx,
            "get_avatar_data",
            Value::Array(args.clone()),
            std::slice::from_ref(id_or_email),
        );
        return Ok(match filtered {
            Value::Array(a) => a,
            _ => args,
        });
    }

    let mut email_hash = String::new();
    let mut email: Option<Vec<u8>> = None;
    match id_or_email {
        Value::Int(uid) => {
            let uid = uid.unsigned_abs() as i64;
            if uid > 0 {
                email = wprs_query::cache::get_user_field(ctx, uid, "user_email")
                    .map_err(|e| e.to_string())?;
            }
        }
        Value::String(s) => {
            if let Ok(uid) = String::from_utf8_lossy(s).trim().parse::<i64>() {
                let uid = uid.unsigned_abs() as i64;
                if uid > 0 {
                    email = wprs_query::cache::get_user_field(ctx, uid, "user_email")
                        .map_err(|e| e.to_string())?;
                }
            } else {
                let st = String::from_utf8_lossy(s);
                if st.contains("@sha256.gravatar.com") || st.contains("@md5.gravatar.com") {
                    email_hash = st.split('@').next().unwrap_or("").to_string();
                } else {
                    email = Some(s.clone());
                }
            }
        }
        Value::Object { class, properties } if class == "WP_Comment" => {
            let ctype = properties
                .get_bytes(b"comment_type")
                .map(|v| {
                    let b = v.to_string_bytes();
                    if b.is_empty() { b"comment".to_vec() } else { b }
                })
                .unwrap_or_else(|| b"comment".to_vec());
            if !is_avatar_comment_type(ctx, &ctype) {
                put(&mut args, "url", Value::Bool(false));
                let filtered = wprs_hooks::apply_filters(
                    ctx,
                    "get_avatar_data",
                    Value::Array(args.clone()),
                    std::slice::from_ref(id_or_email),
                );
                return Ok(match filtered {
                    Value::Array(a) => a,
                    _ => args,
                });
            }
            let uid = properties.get_bytes(b"user_id").map_or(0, Value::to_int);
            if uid > 0 {
                email = wprs_query::cache::get_user_field(ctx, uid, "user_email")
                    .map_err(|e| e.to_string())?;
            }
            if email.is_none()
                && let Some(e) = properties.get_bytes(b"comment_author_email")
            {
                let eb = e.to_string_bytes();
                if !eb.is_empty() {
                    email = Some(eb);
                }
            }
        }
        _ => {}
    }

    if email_hash.is_empty()
        && let Some(em) = email.as_deref().filter(|e| !e.is_empty())
    {
        use sha2::Digest;
        let ws = |c: &u8| matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0b);
        let start = em.iter().position(|c| !ws(c)).unwrap_or(em.len());
        let end = em.iter().rposition(|c| !ws(c)).map_or(start, |e| e + 1);
        let trimmed = em[start..end].to_ascii_lowercase();
        email_hash = sha2::Sha256::digest(&trimmed)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
    }
    if !email_hash.is_empty() {
        put(&mut args, "found_avatar", Value::Bool(true));
    }

    let size_out = args.get_bytes(b"size").map_or(96, Value::to_int);
    let mut url_args: Vec<(Vec<u8>, Value)> = vec![(
        b"s".to_vec(),
        Value::String(size_out.to_string().into_bytes()),
    )];
    if let Some(d) = args.get_bytes(b"default")
        && d.to_bool()
    {
        let db = d.to_string_bytes();
        url_args.push((
            b"d".to_vec(),
            Value::String(wprs_formatting::query_arg::rawurlencode(&db)),
        ));
    }
    if args.get_bytes(b"force_default").is_some_and(Value::to_bool) {
        url_args.push((b"f".to_vec(), Value::String(b"y".to_vec())));
    }
    if let Some(r) = args.get_bytes(b"rating")
        && r.to_bool()
    {
        let rb = r.to_string_bytes();
        url_args.push((
            b"r".to_vec(),
            Value::String(wprs_formatting::query_arg::rawurlencode(&rb)),
        ));
    }
    let base = format!("https://secure.gravatar.com/avatar/{email_hash}");
    let url = wprs_formatting::query_arg::add_query_arg(ctx, &url_args, base.as_bytes())
        .map_err(|e| e.0.to_string())?;

    let filtered_url = wprs_hooks::apply_filters(
        ctx,
        "get_avatar_url",
        Value::String(url),
        &[id_or_email.clone(), Value::Array(args.clone())],
    );
    put(&mut args, "url", filtered_url);

    let filtered_data = wprs_hooks::apply_filters(
        ctx,
        "get_avatar_data",
        Value::Array(args.clone()),
        std::slice::from_ref(id_or_email),
    );
    Ok(match filtered_data {
        Value::Array(a) => a,
        _ => args,
    })
}

/// get_avatar_url( $id_or_email, $args ).
pub(crate) fn get_avatar_url(
    ctx: &mut Ctx,
    id_or_email: &Value,
    args: Option<&wprs_php::PhpArray>,
) -> Result<Value> {
    let data = get_avatar_data(ctx, id_or_email, args)?;
    Ok(data
        .get_bytes(b"url")
        .cloned()
        .unwrap_or(Value::Bool(false)))
}
