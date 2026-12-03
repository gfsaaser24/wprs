//! post-template.php tags over the global post: `the_ID`, `the_title`,
//! `the_title_attribute`, `has_excerpt`, `has_post_parent`,
//! `get_page_template_slug`, `is_page_template` and `post_custom`.

use super::{echo, take_hook_error};
use crate::{ThemeContext, ThemeError};
use wprs_php::{PhpArray, Value};
use wprs_query::{Row, post_template as tpl};

/// The global post, if any.
fn global<C: ThemeContext>(ctx: &mut C) -> Option<Row> {
    ctx.feed_state().post.clone()
}

/// `the_ID()`: echoes get_the_ID() (nothing for `false`).
pub fn the_id<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    let post = global(ctx);
    let id = tpl::get_the_id(post.as_ref());
    if let Value::Int(id) = id {
        echo(ctx, id.to_string());
    }
    Ok(())
}

/// `get_the_title( $post )` for a post row, or the empty string without one.
fn title_of<C: ThemeContext>(ctx: &mut C, post: Option<&Row>) -> Result<Vec<u8>, ThemeError> {
    let Some(post) = post else {
        return Ok(Vec::new());
    };
    let title = wprs_feeds::content::get_the_title(ctx, post)?;
    take_hook_error(ctx)?;
    Ok(title)
}

/// `the_title( $before, $after, $display )`: None when it echoes or the
/// title is empty.
pub fn the_title<C: ThemeContext>(
    ctx: &mut C,
    before: &[u8],
    after: &[u8],
    display: bool,
) -> Result<Option<Vec<u8>>, ThemeError> {
    let post = global(ctx);
    let title = title_of(ctx, post.as_ref())?;
    if title.is_empty() {
        return Ok(None);
    }
    let title = [before, &title, after].concat();
    if display {
        echo(ctx, title);
        return Ok(None);
    }
    Ok(Some(title))
}

/// `the_title_attribute( $args )` with `before`, `after`, `echo` and `post`.
pub fn the_title_attribute<C: ThemeContext>(
    ctx: &mut C,
    args: &Value,
) -> Result<Option<Vec<u8>>, ThemeError> {
    let parsed =
        wprs_formatting::query_arg::wp_parse_args(ctx, args, &Value::Array(PhpArray::new()));
    let get = |name: &str| parsed.get_bytes(name.as_bytes()).cloned();
    let post = match get("post") {
        None => global(ctx),
        Some(Value::Object { properties, .. }) => {
            let id = properties.get_bytes(b"ID").map_or(0, Value::to_int);
            wprs_query::cache::get_post(ctx, id)?
        }
        Some(other) if !other.to_bool() => global(ctx),
        Some(other) => wprs_query::cache::get_post(ctx, other.to_int())?,
    };
    let title = title_of(ctx, post.as_ref())?;
    if title.is_empty() {
        return Ok(None);
    }
    let text = |v: Option<Value>| v.map(|v| v.to_string_bytes()).unwrap_or_default();
    let title = [text(get("before")).as_slice(), &title, &text(get("after"))].concat();
    let title = wprs_feeds::content::esc_attr(ctx, &wprs_php::tags::strip_tags(&title))?;
    if get("echo").is_none_or(|v| v.to_bool()) {
        echo(ctx, title);
        return Ok(None);
    }
    Ok(Some(title))
}

/// `has_excerpt( $post )`.
pub fn has_excerpt<C: ThemeContext>(ctx: &mut C, post: &Value) -> Result<bool, ThemeError> {
    let current = global(ctx);
    Ok(tpl::has_excerpt(ctx, post, current.as_ref())?)
}

/// `has_post_parent( $post )`.
pub fn has_post_parent<C: ThemeContext>(ctx: &mut C, post: &Value) -> Result<bool, ThemeError> {
    let current = global(ctx);
    Ok(tpl::has_post_parent(ctx, post, current.as_ref())?)
}

/// `get_page_template_slug( $post )`.
pub fn get_page_template_slug<C: ThemeContext>(
    ctx: &mut C,
    post: &Value,
) -> Result<Value, ThemeError> {
    let current = global(ctx);
    Ok(tpl::get_page_template_slug(ctx, post, current.as_ref())?)
}

/// `post_custom( $key )`.
pub fn post_custom<C: ThemeContext>(ctx: &mut C, key: &[u8]) -> Result<Value, ThemeError> {
    let current = global(ctx);
    Ok(tpl::post_custom(ctx, key, current.as_ref())?)
}

/// `wp_link_pages()` with its default arguments: echoed, and returned too.
pub fn wp_link_pages<C: ThemeContext>(ctx: &mut C) -> Result<Vec<u8>, ThemeError> {
    let post = super::post::the_post_row(ctx)?;
    let html = wprs_feeds::content::wp_link_pages_with(ctx, &post, &[("echo", Value::Int(1))])?;
    take_hook_error(ctx)?;
    echo(ctx, &html);
    Ok(html)
}

/// `the_meta()`: the global post's unprotected custom fields as a list.
pub fn the_meta<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    wprs_hooks::deprecated_function(ctx, b"the_meta", b"6.0.2", b"get_post_meta()", false);
    let id = global(ctx).map_or(0, |row| wprs_query::wp_query::post_id(&row));
    let entries = wprs_query::cache::get_meta_all(ctx, wprs_query::cache::MetaGroup::Post, id)?;
    // get_post_custom_keys(): the keys in first-seen order.
    let mut keys: Vec<Vec<u8>> = Vec::new();
    for (key, _) in &entries {
        if !keys.contains(key) {
            keys.push(key.clone());
        }
    }
    let mut li_html = Vec::new();
    for key in keys {
        let trimmed = wprs_php::functions::trim_default(&key).to_vec();
        let protected = trimmed.first() == Some(&b'_');
        let protected = wprs_hooks::apply_filters(
            ctx,
            "is_protected_meta",
            Value::Bool(protected),
            &[
                Value::String(trimmed.clone()),
                Value::String(b"post".to_vec()),
            ],
        );
        take_hook_error(ctx)?;
        if protected.to_bool() {
            continue;
        }
        let values: Vec<Vec<u8>> = entries
            .iter()
            .filter(|(k, _)| *k == key)
            .map(|(_, v)| wprs_php::functions::trim_default(&tpl::php_raw(v)).to_vec())
            .collect();
        let value = values.join(&b", "[..]);
        let escaped = super::general::esc_html(ctx, &value)?;
        let html = [
            b"<li><span class='post-meta-key'>".as_slice(),
            &key,
            b":</span> ",
            &escaped,
            b"</li>\n",
        ]
        .concat();
        let html = wprs_hooks::apply_filters(
            ctx,
            "the_meta_key",
            Value::String(html),
            &[Value::String(key.clone()), Value::String(value)],
        );
        take_hook_error(ctx)?;
        li_html.extend(html.to_string_bytes());
    }
    if !li_html.is_empty() {
        echo(
            ctx,
            [b"<ul class='post-meta'>\n".as_slice(), &li_html, b"</ul>\n"].concat(),
        );
    }
    Ok(())
}

/// `wp_post_revision_title( $revision, $link )`: the revision date, linked to
/// its edit screen for users who may edit it, marked as the current revision
/// or an autosave. `false` for other types; `null` without a post.
pub fn wp_post_revision_title<C: ThemeContext>(
    ctx: &mut C,
    revision: &Value,
    link: bool,
) -> Result<Value, ThemeError> {
    let Some(post) = wprs_query::cache::get_post(ctx, revision.to_int())? else {
        return Ok(Value::Null);
    };
    let post_type = wprs_feeds::content::field(&post, "post_type");
    if !matches!(post_type.as_slice(), b"post" | b"page" | b"revision") {
        return Ok(Value::Bool(false));
    }
    let id = wprs_query::wp_query::post_id(&post);
    let modified =
        crate::date::post_datetime(ctx, &wprs_feeds::content::field(&post, "post_modified"))?;
    let mut date = crate::date::format(ctx, &modified, "F j, Y @ H:i:s")?.into_bytes();
    if link && ctx.theme_can("edit_post", &[Value::Int(id)])? {
        return Err(ThemeError::Unsupported(
            "linked revision titles for editors".into(),
        ));
    }
    if post_type != b"revision" {
        date = [date.as_slice(), b" [Current Revision]"].concat();
    } else {
        // wp_is_post_autosave(): a revision named "{parent}-autosave-v1".
        let name = wprs_feeds::content::field(&post, "post_name");
        let parent = wprs_feeds::content::field(&post, "post_parent");
        if name == [parent.as_slice(), b"-autosave-v1"].concat() {
            date = [date.as_slice(), b" [Autosave]"].concat();
        }
    }
    Ok(Value::String(date))
}

/// `wp_get_attachment_link( $post, $size, $permalink, $icon = false, $text )`.
pub fn wp_get_attachment_link<C: ThemeContext>(
    ctx: &mut C,
    post: &Value,
    size: &[u8],
    permalink: bool,
    text: &Value,
) -> Result<Vec<u8>, ThemeError> {
    let current = global(ctx);
    let row = match post {
        p if !p.to_bool() => current,
        p => wprs_query::cache::get_post(ctx, p.to_int())?,
    };
    let missing = b"Missing Attachment".to_vec();
    let Some(row) = row else {
        return Ok(missing);
    };
    let id = wprs_query::wp_query::post_id(&row);
    if wprs_feeds::content::field(&row, "post_type") != b"attachment" {
        return Ok(missing);
    }
    let Some(mut url) = crate::attachment::wp_get_attachment_url(ctx, id)? else {
        return Ok(missing);
    };
    if url.is_empty() {
        return Ok(missing);
    }
    if permalink {
        url = wprs_feeds::permalinks::get_attachment_link(ctx, &row)?;
    }
    let mut link_text = if text.to_bool() {
        text.to_string_bytes()
    } else if !size.is_empty() && size != b"none" && size != b"0" {
        crate::attachment::wp_get_attachment_image(ctx, id, size, &[], false)?
    } else {
        Vec::new()
    };
    if wprs_php::functions::trim_default(&link_text).is_empty() {
        link_text = wprs_feeds::content::field(&row, "post_title");
    }
    if wprs_php::functions::trim_default(&link_text).is_empty() {
        return Err(ThemeError::Unsupported(
            "attachment links named after their file".into(),
        ));
    }
    let mut attributes = PhpArray::new();
    attributes.insert(
        wprs_php::Key::from_bytes(b"href".to_vec()),
        Value::String(url),
    );
    let attributes = wprs_hooks::apply_filters(
        ctx,
        "wp_get_attachment_link_attributes",
        Value::Array(attributes),
        &[Value::Int(id)],
    );
    take_hook_error(ctx)?;
    let Value::Array(attributes) = attributes else {
        return Err(ThemeError::Unsupported("non-array link attributes".into()));
    };
    let mut html = b"<a".to_vec();
    for (name, value) in attributes.iter() {
        let name = match name {
            wprs_php::Key::String(s) => s.clone(),
            wprs_php::Key::Int(n) => n.to_string().into_bytes(),
        };
        let value = value.to_string_bytes();
        let value = if name == b"href" {
            wprs_feeds::content::esc_url(ctx, &value)?
        } else {
            wprs_feeds::content::esc_attr(ctx, &value)?
        };
        html.push(b' ');
        html.extend(wprs_feeds::content::esc_attr(ctx, &name)?);
        html.extend(b"='");
        html.extend(value);
        html.push(b'\'');
    }
    html.push(b'>');
    html.extend(link_text);
    html.extend(b"</a>");
    let html = wprs_hooks::apply_filters(
        ctx,
        "wp_get_attachment_link",
        Value::String(html),
        &[
            Value::Int(id),
            Value::String(size.to_vec()),
            Value::Bool(permalink),
            Value::Bool(false),
            text.clone(),
            Value::String(Vec::new()),
        ],
    );
    take_hook_error(ctx)?;
    Ok(html.to_string_bytes())
}

/// `the_attachment_link( $post, $fullsize, $deprecated, $permalink )`.
pub fn the_attachment_link<C: ThemeContext>(
    ctx: &mut C,
    post: &Value,
    fullsize: bool,
    permalink: bool,
) -> Result<(), ThemeError> {
    let size: &[u8] = if fullsize { b"full" } else { b"thumbnail" };
    let html = wp_get_attachment_link(ctx, post, size, permalink, &Value::Bool(false))?;
    echo(ctx, html);
    Ok(())
}

/// wp_attachment_is( 'video' | 'audio' ) by MIME type ('import' refuses).
fn is_playable(post: &Row) -> Result<bool, ThemeError> {
    let mime = wprs_feeds::content::field(post, "post_mime_type");
    if mime == b"import" {
        return Err(ThemeError::Unsupported(
            "attachment type detection from the file extension".into(),
        ));
    }
    Ok(mime.starts_with(b"video/") || mime.starts_with(b"audio/"))
}

/// post-template.php::prepend_attachment, the core `the_content` callback.
pub fn prepend_attachment<C: ThemeContext>(
    ctx: &mut C,
    content_html: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    let Some(post) = ctx.feed_state().post.clone() else {
        return Ok(content_html.to_vec());
    };
    if wprs_feeds::content::field(&post, "post_type") != b"attachment" {
        return Ok(content_html.to_vec());
    }
    let mime = wprs_feeds::content::field(&post, "post_mime_type");
    let p = if mime.starts_with(b"audio/") {
        // wp_attachment_is( 'audio' ): the attached file's extension too.
        let id = wprs_query::wp_query::post_id(&post);
        let Some(url) = crate::attachment::wp_get_attachment_url(ctx, id)? else {
            return Err(ThemeError::Unsupported(
                "audio attachments without a file URL".into(),
            ));
        };
        let file = crate::attachment::attached_file(ctx, id)?.unwrap_or_default();
        let ext = wprs_media::filename::extension(&file).to_ascii_lowercase();
        if !matches!(ext.as_slice(), b"mp3" | b"ogg" | b"flac" | b"m4a" | b"wav") {
            return Err(ThemeError::Unsupported(
                "audio attachments with other or missing files".into(),
            ));
        }
        let mut attr = PhpArray::new();
        attr.insert(
            wprs_php::Key::from_bytes(b"src".to_vec()),
            Value::String(url),
        );
        wprs_feeds::content::shortcodes::wp_audio_shortcode(ctx, &attr)?.unwrap_or_default()
    } else if mime.starts_with(b"video/") {
        // wp_attachment_is( 'video' ): the attached file's extension too.
        let id = wprs_query::wp_query::post_id(&post);
        let file = crate::attachment::attached_file(ctx, id)?.unwrap_or_default();
        let ext = wprs_media::filename::extension(&file).to_ascii_lowercase();
        if !matches!(ext.as_slice(), b"mp4" | b"m4v" | b"webm" | b"ogv" | b"flv") {
            return Err(ThemeError::Unsupported(
                "video attachments with other or missing files".into(),
            ));
        }
        let Some(url) = crate::attachment::wp_get_attachment_url(ctx, id)? else {
            return Err(ThemeError::Unsupported(
                "video attachments without a file URL".into(),
            ));
        };
        let mut attr = PhpArray::new();
        attr.insert(
            wprs_php::Key::from_bytes(b"src".to_vec()),
            Value::String(url),
        );
        if let Some(meta) = crate::attachment::wp_get_attachment_metadata(ctx, id)? {
            let get = |k: &str| {
                meta.get(&wprs_php::Key::from_bytes(k.as_bytes().to_vec()))
                    .cloned()
            };
            if let (Some(w), Some(h)) = (get("width"), get("height"))
                && w.to_bool()
                && h.to_bool()
            {
                attr.insert(
                    wprs_php::Key::from_bytes(b"width".to_vec()),
                    Value::Int(w.to_int()),
                );
                attr.insert(
                    wprs_php::Key::from_bytes(b"height".to_vec()),
                    Value::Int(h.to_int()),
                );
            }
        }
        // has_post_thumbnail(): a poster refuses.
        let p = ctx.table_prefix();
        if !ctx
            .query_column(&format!(
                "SELECT meta_id FROM {p}postmeta WHERE post_id = {id} AND meta_key = '_thumbnail_id' LIMIT 1"
            ))?
            .is_empty()
        {
            return Err(ThemeError::Unsupported("video attachments with a poster image".into()));
        }
        wprs_feeds::content::shortcodes::wp_video_shortcode(ctx, &attr)?.unwrap_or_default()
    } else if is_playable(&post)? {
        return Err(ThemeError::Unsupported(
            "playable attachment content".into(),
        ));
    } else {
        let mut p = b"<p class=\"attachment\">".to_vec();
        p.extend(wp_get_attachment_link(
            ctx,
            &Value::Int(wprs_query::wp_query::post_id(&post)),
            b"medium",
            false,
            &Value::Bool(false),
        )?);
        p.extend(b"</p>");
        p
    };
    let p = wprs_hooks::apply_filters(ctx, "prepend_attachment", Value::String(p), &[]);
    take_hook_error(ctx)?;
    Ok([p.to_string_bytes().as_slice(), b"\n", content_html].concat())
}

/// default-filters.php: `add_filter( 'the_content', 'prepend_attachment' )`.
/// Replaces the feeds placeholder (same ID and priority, so its position
/// among the `the_content` callbacks is kept).
pub fn register_defaults<C: ThemeContext + 'static>(registry: &mut wprs_hooks::Registry<C>) {
    registry.add(
        "the_content",
        "prepend_attachment",
        10,
        prepend_attachment_callback::<C>(),
    );
}

/// The `prepend_attachment` callback; refusals land in the feed state error.
pub fn prepend_attachment_callback<C: ThemeContext + 'static>() -> wprs_hooks::Callback<C> {
    wprs_hooks::Callback {
        accepted_args: 1,
        function: std::sync::Arc::new(|ctx: &mut C, args: &[Value]| {
            let input = match args.first() {
                Some(Value::String(s)) => s.clone(),
                _ => Vec::new(),
            };
            match prepend_attachment(ctx, &input) {
                Ok(out) => Value::String(out),
                Err(error) => {
                    ctx.feed_state()
                        .error
                        .get_or_insert(wprs_feeds::FeedError::Unsupported(error.to_string()));
                    args.first().cloned().unwrap_or(Value::Null)
                }
            }
        }),
    }
}

/// `wp_post_revision_title_expanded( $revision, $link )`: avatar, author,
/// age and date of a revision, marked as current or autosave, through the
/// `wp_post_revision_title_expanded` filter.
pub fn wp_post_revision_title_expanded<C: ThemeContext>(
    ctx: &mut C,
    revision: &Value,
    link: bool,
) -> Result<Value, ThemeError> {
    let Some(post) = wprs_query::cache::get_post(ctx, revision.to_int())? else {
        return Ok(Value::Null);
    };
    let field = |name: &str| wprs_feeds::content::field(&post, name);
    let post_type = field("post_type");
    if !matches!(post_type.as_slice(), b"post" | b"page" | b"revision") {
        return Ok(Value::Bool(false));
    }
    let id = wprs_query::wp_query::post_id(&post);
    let author_id = Value::String(field("post_author")).to_int();
    let author = super::general::get_the_author_meta(ctx, author_id, "display_name")?;
    let gravatar = super::general::get_avatar_for_user(ctx, author_id, 24)?;
    let modified = crate::date::post_datetime(ctx, &field("post_modified"))?;
    let date = crate::date::format(ctx, &modified, "F j, Y @ H:i:s")?.into_bytes();
    if link && ctx.theme_can("edit_post", &[Value::Int(id)])? {
        return Err(ThemeError::Unsupported(
            "linked revision titles for editors".into(),
        ));
    }
    // strtotime( $revision->post_modified_gmt ) in UTC.
    let gmt = String::from_utf8_lossy(&field("post_modified_gmt")).into_owned();
    let Ok(gmt) = chrono::NaiveDateTime::parse_from_str(&gmt, "%Y-%m-%d %H:%M:%S") else {
        return Err(ThemeError::Unsupported(
            "revisions without a valid GMT date".into(),
        ));
    };
    let now = ctx.request_time()?;
    let age = wprs_formatting::time::human_time_diff(ctx, gmt.and_utc().timestamp(), 0, || now);
    take_hook_error(ctx)?;
    let mut title = [
        gravatar.as_slice(),
        b" ",
        &author,
        b", ",
        &age.to_string_bytes(),
        b" ago (",
        &date,
        b")",
    ]
    .concat();
    if post_type != b"revision" {
        title = [title.as_slice(), b" [Current Revision]"].concat();
    } else if field("post_name") == [field("post_parent").as_slice(), b"-autosave-v1"].concat() {
        title = [title.as_slice(), b" [Autosave]"].concat();
    }
    let filtered = wprs_hooks::apply_filters(
        ctx,
        "wp_post_revision_title_expanded",
        Value::String(title),
        &[
            wprs_query::post_functions::wp_post_value(&post),
            Value::Bool(link),
        ],
    );
    take_hook_error(ctx)?;
    Ok(filtered)
}

/// `wp_list_post_revisions( $post, $type )`: the revisions the user may read
/// as a list (echoed; nothing without a post or revisions).
pub fn wp_list_post_revisions<C: ThemeContext>(
    ctx: &mut C,
    post: &Value,
    kind: &[u8],
) -> Result<(), ThemeError> {
    let row = match post {
        p if !p.to_bool() => global(ctx),
        p => wprs_query::cache::get_post(ctx, p.to_int())?,
    };
    let Some(row) = row else {
        return Ok(());
    };
    let id = wprs_query::wp_query::post_id(&row);
    // wp_get_post_revisions(): wp_revisions_enabled() for types that
    // support revisions, with WP_POST_REVISIONS at its default.
    let post_type = wprs_feeds::content::field(&row, "post_type");
    let type_name = String::from_utf8_lossy(&post_type).into_owned();
    for hook in [
        "wp_revisions_to_keep".to_owned(),
        format!("wp_{type_name}_revisions_to_keep"),
    ] {
        if ctx.hooks().callback_count(&hook) > 0 {
            return Err(ThemeError::Unsupported(format!("{hook} callbacks")));
        }
    }
    // post_type_supports( $type, 'revisions' ) over the core registrations.
    match type_name.as_str() {
        "post" | "page" | "wp_block" | "wp_template" | "wp_template_part" | "wp_global_styles"
        | "wp_navigation" | "custom_css" => {}
        "attachment"
        | "revision"
        | "nav_menu_item"
        | "customize_changeset"
        | "oembed_cache"
        | "user_request"
        | "wp_font_family"
        | "wp_font_face" => return Ok(()),
        _ => {
            return Err(ThemeError::Unsupported(
                "revisions of custom post types".into(),
            ));
        }
    }
    let mut args = PhpArray::new();
    for (name, value) in [
        ("order", Value::String(b"DESC".to_vec())),
        ("orderby", Value::String(b"date ID".to_vec())),
        ("check_enabled", Value::Bool(true)),
        ("post_parent", Value::Int(id)),
        ("post_type", Value::String(b"revision".to_vec())),
        ("post_status", Value::String(b"inherit".to_vec())),
    ] {
        args.insert(wprs_php::Key::String(name.as_bytes().to_vec()), value);
    }
    let revisions = wprs_query::post_functions::get_children(
        ctx,
        &Value::Array(args),
        wprs_query::post_functions::Output::Object,
        None,
    )?;
    let ids: Vec<i64> = match revisions {
        Value::Array(list) => list
            .iter()
            .map(|(k, _)| match k {
                wprs_php::Key::Int(i) => *i,
                wprs_php::Key::String(s) => Value::String(s.clone()).to_int(),
            })
            .collect(),
        _ => Vec::new(),
    };
    if ids.is_empty() {
        return Ok(());
    }
    let mut rows = Vec::new();
    for revision in ids {
        if !ctx.theme_can("read_post", &[Value::Int(revision)])? {
            continue;
        }
        let Some(rev) = wprs_query::cache::get_post(ctx, revision)? else {
            continue;
        };
        let name = wprs_feeds::content::field(&rev, "post_name");
        let parent = wprs_feeds::content::field(&rev, "post_parent");
        let autosave = name == [parent.as_slice(), b"-autosave-v1"].concat();
        if (kind == b"revision" && autosave) || (kind == b"autosave" && !autosave) {
            continue;
        }
        let title = wp_post_revision_title_expanded(ctx, &Value::Int(revision), true)?;
        rows.extend(b"\t<li>");
        rows.extend(title.to_string_bytes());
        rows.extend(b"</li>\n");
    }
    echo(
        ctx,
        b"<div class='hide-if-js'><p>JavaScript must be enabled to use this feature.</p></div>\n",
    );
    echo(ctx, b"<ul class='post-revisions hide-if-no-js'>\n");
    echo(ctx, rows);
    echo(ctx, b"</ul>");
    Ok(())
}

/// `get_the_guid( $post )`: the stored GUID through the `get_the_guid`
/// filter ('' and 0 without a post).
pub fn get_the_guid<C: ThemeContext>(ctx: &mut C, post: &Value) -> Result<Vec<u8>, ThemeError> {
    let row = match post {
        p if !p.to_bool() => global(ctx),
        p => wprs_query::cache::get_post(ctx, p.to_int())?,
    };
    let (guid, id) = match &row {
        Some(row) => (
            wprs_feeds::content::field(row, "guid"),
            Value::Int(wprs_query::wp_query::post_id(row)),
        ),
        None => (Vec::new(), Value::Int(0)),
    };
    let filtered = wprs_hooks::apply_filters(ctx, "get_the_guid", Value::String(guid), &[id]);
    take_hook_error(ctx)?;
    Ok(filtered.to_string_bytes())
}

/// `the_guid( $post )`: `get_the_guid()` through the `the_guid` filter, echoed.
pub fn the_guid<C: ThemeContext>(ctx: &mut C, post: &Value) -> Result<(), ThemeError> {
    let row = match post {
        p if !p.to_bool() => global(ctx),
        p => wprs_query::cache::get_post(ctx, p.to_int())?,
    };
    let id = row.as_ref().map_or(Value::Int(0), |r| {
        Value::Int(wprs_query::wp_query::post_id(r))
    });
    let guid = get_the_guid(ctx, post)?;
    let filtered = wprs_hooks::apply_filters(ctx, "the_guid", Value::String(guid), &[id]);
    take_hook_error(ctx)?;
    echo(ctx, filtered.to_string_bytes());
    Ok(())
}
