//! Port of `wp-includes/deprecated.php` (Part 2: lines 1853–4110).
//!
//! Covers 67 deprecated functions (from `get_alloptions` through
//! `remove_option_whitelist`) and their associated deprecated/legacy hooks:
//! `icon_dir`, `attachment_max_dims`, `attachment_icon`, `attachment_innerHTML`,
//! `delete_usermeta`, `deleted_usermeta`, `update_usermeta`, `added_usermeta`,
//! `updated_usermeta`, `index_rel_link`, `parent_post_rel_link`,
//! `extra_theme_headers`, and `shortcut_link`.

use crate::{HookContext, apply_filters, do_action};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use wprs_php::{Key, PhpArray, Value};

fn emit_deprecated<C: HookContext>(ctx: &mut C, function: &str, version: &str, replacement: &str) {
    do_action(
        ctx,
        "deprecated_function_run",
        &[
            Value::String(function.as_bytes().to_vec()),
            Value::String(replacement.as_bytes().to_vec()),
            Value::String(version.as_bytes().to_vec()),
        ],
    );
}

fn val_to_string(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

fn esc_attr_basic(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#039;")
}

fn sanitize_meta_key_legacy(meta_key: &str) -> String {
    meta_key
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect()
}

fn wp_basename_str(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn sanitize_title_basic(s: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if (ch == '-' || ch == '_' || ch.is_ascii_whitespace()) && !prev_dash {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_matches('-').to_string()
}

/// `deprecated.php::get_alloptions()`
pub fn get_alloptions<C: HookContext>(
    ctx: &mut C,
    alloptions: BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    emit_deprecated(ctx, "get_alloptions", "3.0.0", "wp_load_alloptions()");
    alloptions
}

/// Attachment metadata needed by legacy attachment icon/link helpers.
#[derive(Debug, Clone)]
pub struct AttachmentInfo<'a> {
    pub id: i64,
    pub post_type: &'a str,
    pub post_title: &'a str,
    pub attachment_url: Option<&'a str>,
    pub permalink: Option<&'a str>,
    pub attached_file: Option<&'a str>,
    pub thumb_url: Option<&'a str>,
    pub is_image: bool,
    pub mime_icon_url: Option<&'a str>,
    pub template_dir: &'a str,
    pub image_dims: Option<(u32, u32)>,
}

/// `deprecated.php::get_the_attachment_link( $id = 0, $fullsize = false, $max_dims = false, $permalink = false )`
pub fn get_the_attachment_link<C: HookContext>(
    ctx: &mut C,
    att: Option<&AttachmentInfo<'_>>,
    fullsize: bool,
    max_dims: Option<(u32, u32)>,
    permalink: bool,
) -> String {
    emit_deprecated(
        ctx,
        "get_the_attachment_link",
        "2.5.0",
        "wp_get_attachment_link()",
    );
    let Some(att) = att else {
        return "Missing Attachment".to_string();
    };
    if att.post_type != "attachment" {
        return "Missing Attachment".to_string();
    }
    let Some(base_url) = att.attachment_url.filter(|u| !u.is_empty()) else {
        return "Missing Attachment".to_string();
    };
    let url = if permalink {
        att.permalink.unwrap_or(base_url)
    } else {
        base_url
    };
    let post_title = esc_attr_basic(att.post_title);
    let inner_html =
        get_attachment_inner_html(ctx, Some(att), fullsize, max_dims).unwrap_or_default();
    format!("<a href='{url}' title='{post_title}'>{inner_html}</a>")
}

/// `deprecated.php::get_attachment_icon_src( $id = 0, $fullsize = false )`
pub fn get_attachment_icon_src<C: HookContext>(
    ctx: &mut C,
    att: Option<&AttachmentInfo<'_>>,
    fullsize: bool,
) -> Option<(String, String)> {
    emit_deprecated(
        ctx,
        "get_attachment_icon_src",
        "2.5.0",
        "wp_get_attachment_image_src()",
    );
    let att = att?;
    if !fullsize
        && let Some(thumb) = att.thumb_url
        && !thumb.is_empty()
    {
        return Some((thumb.to_string(), wp_basename_str(thumb).to_string()));
    }
    if att.is_image
        && let Some(url) = att.attachment_url
        && !url.is_empty()
    {
        return Some((url.to_string(), att.attached_file.unwrap_or("").to_string()));
    }
    if let Some(icon_url) = att.mime_icon_url
        && !icon_url.is_empty()
    {
        let default_dir = format!("{}/images", att.template_dir);
        let filtered = apply_filters(
            ctx,
            "icon_dir",
            Value::String(default_dir.into_bytes()),
            &[],
        );
        let icon_dir = val_to_string(&filtered);
        let src_file = format!("{icon_dir}/{}", wp_basename_str(icon_url));
        return Some((icon_url.to_string(), src_file));
    }
    None
}

/// `deprecated.php::get_attachment_icon( $id = 0, $fullsize = false, $max_dims = false )`
pub fn get_attachment_icon<C: HookContext>(
    ctx: &mut C,
    att: Option<&AttachmentInfo<'_>>,
    fullsize: bool,
    max_dims: Option<(u32, u32)>,
) -> Option<String> {
    emit_deprecated(
        ctx,
        "get_attachment_icon",
        "2.5.0",
        "wp_get_attachment_image()",
    );
    let att = att?;
    let (src, src_file) = get_attachment_icon_src(ctx, Some(att), fullsize)?;

    let max_dims_val = match max_dims {
        Some((w, h)) => {
            let mut a = PhpArray::new();
            a.insert(Key::Int(0), Value::Int(i64::from(w)));
            a.insert(Key::Int(1), Value::Int(i64::from(h)));
            Value::Array(a)
        }
        None => Value::Bool(false),
    };
    let filtered_dims = apply_filters(ctx, "attachment_max_dims", max_dims_val, &[]);
    let resolved_dims = match filtered_dims {
        Value::Array(ref a) => {
            let w = a.get(&Key::Int(0)).map(Value::to_int).unwrap_or(0);
            let h = a.get(&Key::Int(1)).map(Value::to_int).unwrap_or(0);
            if w > 0 && h > 0 {
                Some((w as u32, h as u32))
            } else {
                None
            }
        }
        _ => None,
    };

    let mut constraint = String::new();
    if let Some((mw, mh)) = resolved_dims
        && Path::new(&src_file).exists()
        && let Some((iw, ih)) = att.image_dims
        && ih > 0
        && mh > 0
        && (iw > mw || ih > mh)
    {
        let actual_aspect = f64::from(iw) / f64::from(ih);
        let desired_aspect = f64::from(mw) / f64::from(mh);
        if actual_aspect >= desired_aspect {
            constraint = format!("width='{mw}' ");
        } else {
            constraint = format!("height='{mh}' ");
        }
    }

    let post_title = esc_attr_basic(att.post_title);
    let icon = format!("<img src='{src}' title='{post_title}' alt='{post_title}' {constraint}/>");
    let out = apply_filters(
        ctx,
        "attachment_icon",
        Value::String(icon.into_bytes()),
        &[Value::Int(att.id)],
    );
    let s = val_to_string(&out);
    if s.is_empty() && !out.to_bool() {
        Some(String::new())
    } else {
        Some(s)
    }
}

/// `deprecated.php::get_attachment_innerHTML( $id = 0, $fullsize = false, $max_dims = false )`
pub fn get_attachment_inner_html<C: HookContext>(
    ctx: &mut C,
    att: Option<&AttachmentInfo<'_>>,
    fullsize: bool,
    max_dims: Option<(u32, u32)>,
) -> Option<String> {
    emit_deprecated(
        ctx,
        "get_attachment_innerHTML",
        "2.5.0",
        "wp_get_attachment_image()",
    );
    let att = att?;
    if let Some(icon) = get_attachment_icon(ctx, Some(att), fullsize, max_dims)
        && !icon.is_empty()
    {
        return Some(icon);
    }
    let inner = esc_attr_basic(att.post_title);
    let filtered = apply_filters(
        ctx,
        "attachment_innerHTML",
        Value::String(inner.into_bytes()),
        &[Value::Int(att.id)],
    );
    Some(val_to_string(&filtered))
}

/// `deprecated.php::get_link( $bookmark_id, $output = OBJECT, $filter = 'raw' )`
pub fn get_link<C: HookContext, T>(ctx: &mut C, bookmark: Option<T>) -> Option<T> {
    emit_deprecated(ctx, "get_link", "2.1.0", "get_bookmark()");
    bookmark
}

/// Legacy sidebar widget registration record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacySidebarWidget {
    pub id: String,
    pub name: String,
    pub callback: String,
    pub classname: Option<String>,
}

/// Legacy widget control registration record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyWidgetControl {
    pub id: String,
    pub name: String,
    pub callback: String,
    pub width: Option<i64>,
    pub height: Option<i64>,
}

fn resolve_legacy_widget_name(name_parts: &[&str]) -> String {
    match name_parts {
        [fmt, _, arg] => fmt.replacen("%s", arg, 1).replacen("%d", arg, 1),
        [first, ..] => (*first).to_string(),
        [] => String::new(),
    }
}

/// `deprecated.php::register_sidebar_widget( $name, $output_callback, $classname = '', ...$params )`
pub fn register_sidebar_widget<C: HookContext>(
    ctx: &mut C,
    registry: &mut BTreeMap<String, LegacySidebarWidget>,
    name_parts: &[&str],
    output_callback: Option<&str>,
    classname: &str,
) -> String {
    emit_deprecated(
        ctx,
        "register_sidebar_widget",
        "2.8.0",
        "wp_register_sidebar_widget()",
    );
    let name = resolve_legacy_widget_name(name_parts);
    let id = sanitize_title_basic(&name);
    if let Some(cb) = output_callback.filter(|s| !s.is_empty()) {
        registry.insert(
            id.clone(),
            LegacySidebarWidget {
                id: id.clone(),
                name,
                callback: cb.to_string(),
                classname: (!classname.is_empty()).then(|| classname.to_string()),
            },
        );
    } else {
        registry.remove(&id);
    }
    id
}

/// `deprecated.php::unregister_sidebar_widget( $id )`
pub fn unregister_sidebar_widget<C: HookContext>(
    ctx: &mut C,
    registry: &mut BTreeMap<String, LegacySidebarWidget>,
    id: &str,
) {
    emit_deprecated(
        ctx,
        "unregister_sidebar_widget",
        "2.8.0",
        "wp_unregister_sidebar_widget()",
    );
    registry.remove(id);
}

/// `deprecated.php::register_widget_control( $name, $control_callback, $width = '', $height = '', ...$params )`
pub fn register_widget_control<C: HookContext>(
    ctx: &mut C,
    registry: &mut BTreeMap<String, LegacyWidgetControl>,
    name_parts: &[&str],
    control_callback: Option<&str>,
    width: Option<i64>,
    height: Option<i64>,
) -> String {
    emit_deprecated(
        ctx,
        "register_widget_control",
        "2.8.0",
        "wp_register_widget_control()",
    );
    let name = resolve_legacy_widget_name(name_parts);
    let id = sanitize_title_basic(&name);
    if let Some(cb) = control_callback.filter(|s| !s.is_empty()) {
        registry.insert(
            id.clone(),
            LegacyWidgetControl {
                id: id.clone(),
                name,
                callback: cb.to_string(),
                width: width.filter(|&w| w != 0),
                height: height.filter(|&h| h != 0),
            },
        );
    } else {
        registry.remove(&id);
    }
    id
}

/// `deprecated.php::unregister_widget_control( $id )`
pub fn unregister_widget_control<C: HookContext>(
    ctx: &mut C,
    registry: &mut BTreeMap<String, LegacyWidgetControl>,
    id: &str,
) {
    emit_deprecated(
        ctx,
        "unregister_widget_control",
        "2.8.0",
        "wp_unregister_widget_control()",
    );
    registry.remove(id);
}

/// Row stored in `LegacyUserMetaStore` for deprecated `*_usermeta` helpers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserMetaRow {
    pub umeta_id: i64,
    pub user_id: i64,
    pub meta_key: String,
    pub meta_value: String,
}

/// In-memory backing store for deprecated `delete_usermeta`/`get_usermeta`/`update_usermeta`.
#[derive(Debug, Default, Clone)]
pub struct LegacyUserMetaStore {
    next_id: i64,
    pub rows: Vec<UserMetaRow>,
}

impl LegacyUserMetaStore {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            rows: Vec::new(),
        }
    }

    fn alloc_id(&mut self) -> i64 {
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        id
    }
}

/// `deprecated.php::delete_usermeta( $user_id, $meta_key, $meta_value = '' )`
pub fn delete_usermeta<C: HookContext>(
    ctx: &mut C,
    store: &mut LegacyUserMetaStore,
    user_id: Option<i64>,
    meta_key: &str,
    meta_value: &str,
) -> bool {
    emit_deprecated(ctx, "delete_usermeta", "3.0.0", "delete_user_meta()");
    let Some(user_id) = user_id else {
        return false;
    };
    let meta_key = sanitize_meta_key_legacy(meta_key);
    let meta_value = meta_value.trim();

    let cur_id = store
        .rows
        .iter()
        .find(|r| r.user_id == user_id && r.meta_key == meta_key)
        .map(|r| r.umeta_id);

    if let Some(umeta_id) = cur_id {
        do_action(
            ctx,
            "delete_usermeta",
            &[
                Value::Int(umeta_id),
                Value::Int(user_id),
                Value::String(meta_key.as_bytes().to_vec()),
                Value::String(meta_value.as_bytes().to_vec()),
            ],
        );
    }

    if !meta_value.is_empty() {
        store.rows.retain(|r| {
            !(r.user_id == user_id && r.meta_key == meta_key && r.meta_value == meta_value)
        });
    } else {
        store
            .rows
            .retain(|r| !(r.user_id == user_id && r.meta_key == meta_key));
    }

    if let Some(umeta_id) = cur_id {
        do_action(
            ctx,
            "deleted_usermeta",
            &[
                Value::Int(umeta_id),
                Value::Int(user_id),
                Value::String(meta_key.as_bytes().to_vec()),
                Value::String(meta_value.as_bytes().to_vec()),
            ],
        );
    }
    true
}

/// `deprecated.php::get_usermeta( $user_id, $meta_key = '' )`
pub fn get_usermeta<C: HookContext>(
    ctx: &mut C,
    store: &LegacyUserMetaStore,
    user_id: i64,
    meta_key: &str,
) -> Value {
    emit_deprecated(ctx, "get_usermeta", "3.0.0", "get_user_meta()");
    if user_id == 0 {
        return Value::Bool(false);
    }
    let metas: Vec<&str> = if !meta_key.is_empty() {
        let key = sanitize_meta_key_legacy(meta_key);
        store
            .rows
            .iter()
            .filter(|r| r.user_id == user_id && r.meta_key == key)
            .map(|r| r.meta_value.as_str())
            .collect()
    } else {
        store
            .rows
            .iter()
            .filter(|r| r.user_id == user_id)
            .map(|r| r.meta_value.as_str())
            .collect()
    };

    if metas.is_empty() {
        if meta_key.is_empty() {
            return Value::Array(PhpArray::new());
        }
        return Value::String(Vec::new());
    }
    if metas.len() == 1 {
        Value::String(metas[0].as_bytes().to_vec())
    } else {
        let mut arr = PhpArray::new();
        for (i, m) in metas.into_iter().enumerate() {
            arr.insert(Key::Int(i as i64), Value::String(m.as_bytes().to_vec()));
        }
        Value::Array(arr)
    }
}

/// `deprecated.php::update_usermeta( $user_id, $meta_key, $meta_value )`
pub fn update_usermeta<C: HookContext>(
    ctx: &mut C,
    store: &mut LegacyUserMetaStore,
    user_id: Option<i64>,
    meta_key: &str,
    meta_value: &str,
) -> bool {
    emit_deprecated(ctx, "update_usermeta", "3.0.0", "update_user_meta()");
    let Some(user_id) = user_id else {
        return false;
    };
    let meta_key = sanitize_meta_key_legacy(meta_key);
    let meta_value = meta_value
        .replace("\\'", "'")
        .replace("\\\"", "\"")
        .replace("\\\\", "\\");

    if meta_value.is_empty() || meta_value == "0" {
        return delete_usermeta(ctx, store, Some(user_id), &meta_key, "");
    }

    let cur = store
        .rows
        .iter()
        .position(|r| r.user_id == user_id && r.meta_key == meta_key);

    if let Some(idx) = cur {
        let umeta_id = store.rows[idx].umeta_id;
        do_action(
            ctx,
            "update_usermeta",
            &[
                Value::Int(umeta_id),
                Value::Int(user_id),
                Value::String(meta_key.as_bytes().to_vec()),
                Value::String(meta_value.as_bytes().to_vec()),
            ],
        );
        if store.rows[idx].meta_value == meta_value {
            return false;
        }
        store.rows[idx].meta_value = meta_value.clone();
        do_action(
            ctx,
            "updated_usermeta",
            &[
                Value::Int(umeta_id),
                Value::Int(user_id),
                Value::String(meta_key.as_bytes().to_vec()),
                Value::String(meta_value.as_bytes().to_vec()),
            ],
        );
    } else {
        let insert_id = store.alloc_id();
        store.rows.push(UserMetaRow {
            umeta_id: insert_id,
            user_id,
            meta_key: meta_key.clone(),
            meta_value: meta_value.clone(),
        });
        do_action(
            ctx,
            "added_usermeta",
            &[
                Value::Int(insert_id),
                Value::Int(user_id),
                Value::String(meta_key.as_bytes().to_vec()),
                Value::String(meta_value.as_bytes().to_vec()),
            ],
        );
    }
    true
}

/// `deprecated.php::get_users_of_blog( $id = '' )`
pub fn get_users_of_blog<C: HookContext, T>(ctx: &mut C, users: Vec<T>) -> Vec<T> {
    emit_deprecated(ctx, "get_users_of_blog", "3.1.0", "get_users()");
    users
}

/// `deprecated.php::automatic_feed_links( $add = true )`
pub fn automatic_feed_links<C: HookContext>(
    ctx: &mut C,
    add: bool,
    theme_features: &mut BTreeMap<String, Value>,
) {
    emit_deprecated(
        ctx,
        "automatic_feed_links",
        "3.0.0",
        "add_theme_support( 'automatic-feed-links' )",
    );
    if add {
        theme_features.insert("automatic-feed-links".to_string(), Value::Bool(true));
    } else {
        ctx.hooks().remove("wp_head", "feed_links_extra", 3);
    }
}

/// `deprecated.php::get_profile( $field, $user = false )`
pub fn get_profile<C: HookContext>(ctx: &mut C, resolved_field: &str) -> String {
    emit_deprecated(ctx, "get_profile", "3.0.0", "get_the_author_meta()");
    resolved_field.to_string()
}

/// `deprecated.php::get_usernumposts( $userid )`
pub fn get_usernumposts<C: HookContext>(ctx: &mut C, count: i64) -> i64 {
    emit_deprecated(ctx, "get_usernumposts", "3.0.0", "count_user_posts()");
    count
}

/// `deprecated.php::is_taxonomy( $taxonomy )`
pub fn is_taxonomy<C: HookContext>(ctx: &mut C, exists: bool) -> bool {
    emit_deprecated(ctx, "is_taxonomy", "3.0.0", "taxonomy_exists()");
    exists
}

/// `deprecated.php::is_term( $term, $taxonomy = '', $parent = 0 )`
pub fn is_term<C: HookContext>(ctx: &mut C, exists: Option<i64>) -> Option<i64> {
    emit_deprecated(ctx, "is_term", "3.0.0", "term_exists()");
    exists
}

/// `deprecated.php::update_category_cache()`
pub fn update_category_cache<C: HookContext>(ctx: &mut C) -> bool {
    emit_deprecated(ctx, "update_category_cache", "3.1.0", "");
    true
}

/// `deprecated.php::the_editor( $content, $id = 'content', ... )`
pub fn the_editor<C: HookContext>(
    ctx: &mut C,
    content: &str,
    editor_id: &str,
    media_buttons: bool,
) -> String {
    emit_deprecated(ctx, "the_editor", "3.3.0", "wp_editor()");
    let id = esc_attr_basic(editor_id);
    let mb = if media_buttons { " data-media='1'" } else { "" };
    format!("<textarea id=\"{id}\" name=\"{id}\"{mb}>{content}</textarea>")
}

/// `deprecated.php::get_user_metavalues( $ids )`
pub fn get_user_metavalues<C: HookContext>(
    ctx: &mut C,
    ids: &[i64],
    meta_by_user: &BTreeMap<i64, Vec<(String, String)>>,
) -> BTreeMap<i64, Vec<(i64, String, String)>> {
    emit_deprecated(ctx, "get_user_metavalues", "3.3.0", "");
    let mut out = BTreeMap::new();
    for &id in ids {
        let mut entries = Vec::new();
        if let Some(pairs) = meta_by_user.get(&id) {
            for (k, v) in pairs {
                entries.push((id, k.clone(), v.clone()));
            }
        }
        out.insert(id, entries);
    }
    out
}

/// `deprecated.php::sanitize_user_object( $user, $context = 'display' )`
pub fn sanitize_user_object<C: HookContext>(
    ctx: &mut C,
    mut fields: BTreeMap<String, Value>,
    context: &str,
) -> BTreeMap<String, Value> {
    emit_deprecated(ctx, "sanitize_user_object", "3.3.0", "");
    fields.entry("ID".to_string()).or_insert(Value::Int(0));
    fields.insert(
        "filter".to_string(),
        Value::String(context.as_bytes().to_vec()),
    );
    fields
}

/// Minimal post data for relational `<link>` helpers.
#[derive(Debug, Clone)]
pub struct RelLinkPost<'a> {
    pub id: i64,
    pub title: &'a str,
    pub formatted_date: &'a str,
    pub permalink: &'a str,
}

/// `deprecated.php::get_boundary_post_rel_link( $title = '%title', $in_same_cat = false, $excluded_categories = '', $start = true )`
pub fn get_boundary_post_rel_link<C: HookContext>(
    ctx: &mut C,
    post: Option<&RelLinkPost<'_>>,
    title_fmt: &str,
    start: bool,
) -> Option<String> {
    emit_deprecated(ctx, "get_boundary_post_rel_link", "3.3.0", "");
    let post = post?;
    let raw_title = if post.title.is_empty() {
        if start { "First Post" } else { "Last Post" }
    } else {
        post.title
    };
    let replaced = title_fmt
        .replace("%title", raw_title)
        .replace("%date", post.formatted_date);
    let filtered_title = apply_filters(
        ctx,
        "the_title",
        Value::String(replaced.into_bytes()),
        &[Value::Int(post.id)],
    );
    let title = esc_attr_basic(&val_to_string(&filtered_title));
    let rel = if start { "start" } else { "end" };
    let link = format!(
        "<link rel='{rel}' title='{title}' href='{}' />\n",
        post.permalink
    );
    let hook = format!("{rel}_post_rel_link");
    let out = apply_filters(ctx, &hook, Value::String(link.into_bytes()), &[]);
    Some(val_to_string(&out))
}

/// `deprecated.php::start_post_rel_link( $title = '%title', ... )`
pub fn start_post_rel_link<C: HookContext>(
    ctx: &mut C,
    post: Option<&RelLinkPost<'_>>,
    title_fmt: &str,
) -> String {
    emit_deprecated(ctx, "start_post_rel_link", "3.3.0", "");
    get_boundary_post_rel_link(ctx, post, title_fmt, true).unwrap_or_default()
}

/// `deprecated.php::get_index_rel_link()`
pub fn get_index_rel_link<C: HookContext>(
    ctx: &mut C,
    blog_name: &str,
    home_url_slashed: &str,
) -> String {
    emit_deprecated(ctx, "get_index_rel_link", "3.3.0", "");
    let link = format!(
        "<link rel='index' title='{}' href='{}' />\n",
        esc_attr_basic(blog_name),
        home_url_slashed
    );
    let out = apply_filters(ctx, "index_rel_link", Value::String(link.into_bytes()), &[]);
    val_to_string(&out)
}

/// `deprecated.php::index_rel_link()`
pub fn index_rel_link<C: HookContext>(
    ctx: &mut C,
    blog_name: &str,
    home_url_slashed: &str,
) -> String {
    emit_deprecated(ctx, "index_rel_link", "3.3.0", "");
    get_index_rel_link(ctx, blog_name, home_url_slashed)
}

/// `deprecated.php::get_parent_post_rel_link( $title = '%title' )`
pub fn get_parent_post_rel_link<C: HookContext>(
    ctx: &mut C,
    parent: Option<&RelLinkPost<'_>>,
    title_fmt: &str,
) -> Option<String> {
    emit_deprecated(ctx, "get_parent_post_rel_link", "3.3.0", "");
    let post = parent?;
    let replaced = title_fmt
        .replace("%title", post.title)
        .replace("%date", post.formatted_date);
    let filtered_title = apply_filters(
        ctx,
        "the_title",
        Value::String(replaced.into_bytes()),
        &[Value::Int(post.id)],
    );
    let title = esc_attr_basic(&val_to_string(&filtered_title));
    let link = format!(
        "<link rel='up' title='{title}' href='{}' />\n",
        post.permalink
    );
    let out = apply_filters(
        ctx,
        "parent_post_rel_link",
        Value::String(link.into_bytes()),
        &[],
    );
    Some(val_to_string(&out))
}

/// `deprecated.php::parent_post_rel_link( $title = '%title' )`
pub fn parent_post_rel_link<C: HookContext>(
    ctx: &mut C,
    parent: Option<&RelLinkPost<'_>>,
    title_fmt: &str,
) -> String {
    emit_deprecated(ctx, "parent_post_rel_link", "3.3.0", "");
    get_parent_post_rel_link(ctx, parent, title_fmt).unwrap_or_default()
}

/// `deprecated.php::wp_admin_bar_dashboard_view_site_menu( $wp_admin_bar )`
pub fn wp_admin_bar_dashboard_view_site_menu<C: HookContext>(
    ctx: &mut C,
    user_id: i64,
    is_admin: bool,
    home_url: &str,
    admin_url: &str,
) -> Option<(String, String, String)> {
    emit_deprecated(ctx, "wp_admin_bar_dashboard_view_site_menu", "3.3.0", "");
    if user_id == 0 {
        return None;
    }
    if is_admin {
        Some((
            "view-site".to_string(),
            "Visit Site".to_string(),
            home_url.to_string(),
        ))
    } else {
        Some((
            "dashboard".to_string(),
            "Dashboard".to_string(),
            admin_url.to_string(),
        ))
    }
}

/// `deprecated.php::is_blog_user( $blog_id = 0 )`
pub fn is_blog_user<C: HookContext>(ctx: &mut C, is_member: bool) -> bool {
    emit_deprecated(ctx, "is_blog_user", "3.3.0", "is_user_member_of_blog()");
    is_member
}

/// `deprecated.php::get_themes()`
pub fn get_themes<C: HookContext>(
    ctx: &mut C,
    themes: &[(String, String)],
) -> BTreeMap<String, String> {
    emit_deprecated(ctx, "get_themes", "3.4.0", "wp_get_themes()");
    let mut out = BTreeMap::new();
    for (name, stylesheet) in themes {
        if out.contains_key(name) {
            out.insert(format!("{name}/{stylesheet}"), stylesheet.clone());
        } else {
            out.insert(name.clone(), stylesheet.clone());
        }
    }
    out
}

/// `deprecated.php::get_theme( $theme )`
pub fn get_theme<C: HookContext>(
    ctx: &mut C,
    themes: &[(String, String)],
    theme_name: &str,
) -> Option<String> {
    emit_deprecated(ctx, "get_theme", "3.4.0", "wp_get_theme( $stylesheet )");
    let map = get_themes(ctx, themes);
    map.get(theme_name).cloned()
}

/// `deprecated.php::get_current_theme()`
pub fn get_current_theme<C: HookContext>(
    ctx: &mut C,
    current_theme_option: Option<&str>,
    active_theme_name: &str,
) -> String {
    emit_deprecated(ctx, "get_current_theme", "3.4.0", "wp_get_theme()");
    if let Some(opt) = current_theme_option.filter(|s| !s.is_empty()) {
        opt.to_string()
    } else {
        active_theme_name.to_string()
    }
}

/// `deprecated.php::add_custom_image_header( $wp_head_callback, $admin_head_callback, $admin_preview_callback = '' )`
///
/// Mirrors `add_theme_support( 'custom-header', $args )`, which returns `void` (`None`) on success.
pub fn add_custom_image_header<C: HookContext>(
    ctx: &mut C,
    theme_features: &mut BTreeMap<String, Value>,
    wp_head_cb: &str,
    admin_head_cb: &str,
    admin_preview_cb: &str,
) -> Option<bool> {
    emit_deprecated(
        ctx,
        "add_custom_image_header",
        "3.4.0",
        "add_theme_support( 'custom-header', $args )",
    );
    let mut args = PhpArray::new();
    args.insert(
        Key::from_bytes(b"wp-head-callback".to_vec()),
        Value::String(wp_head_cb.as_bytes().to_vec()),
    );
    args.insert(
        Key::from_bytes(b"admin-head-callback".to_vec()),
        Value::String(admin_head_cb.as_bytes().to_vec()),
    );
    if !admin_preview_cb.is_empty() {
        args.insert(
            Key::from_bytes(b"admin-preview-callback".to_vec()),
            Value::String(admin_preview_cb.as_bytes().to_vec()),
        );
    }
    theme_features.insert("custom-header".to_string(), Value::Array(args));
    None
}

/// `deprecated.php::remove_custom_image_header()`
pub fn remove_custom_image_header<C: HookContext>(
    ctx: &mut C,
    theme_features: &mut BTreeMap<String, Value>,
) -> bool {
    emit_deprecated(
        ctx,
        "remove_custom_image_header",
        "3.4.0",
        "remove_theme_support( 'custom-header' )",
    );
    theme_features.remove("custom-header").is_some()
}

/// `deprecated.php::add_custom_background( $wp_head_callback = '', $admin_head_callback = '', $admin_preview_callback = '' )`
///
/// Mirrors `add_theme_support( 'custom-background', $args )`, which returns `void` (`None`) on success.
pub fn add_custom_background<C: HookContext>(
    ctx: &mut C,
    theme_features: &mut BTreeMap<String, Value>,
    wp_head_cb: &str,
    admin_head_cb: &str,
    admin_preview_cb: &str,
) -> Option<bool> {
    emit_deprecated(
        ctx,
        "add_custom_background",
        "3.4.0",
        "add_theme_support( 'custom-background', $args )",
    );
    let mut args = PhpArray::new();
    if !wp_head_cb.is_empty() {
        args.insert(
            Key::from_bytes(b"wp-head-callback".to_vec()),
            Value::String(wp_head_cb.as_bytes().to_vec()),
        );
    }
    if !admin_head_cb.is_empty() {
        args.insert(
            Key::from_bytes(b"admin-head-callback".to_vec()),
            Value::String(admin_head_cb.as_bytes().to_vec()),
        );
    }
    if !admin_preview_cb.is_empty() {
        args.insert(
            Key::from_bytes(b"admin-preview-callback".to_vec()),
            Value::String(admin_preview_cb.as_bytes().to_vec()),
        );
    }
    theme_features.insert("custom-background".to_string(), Value::Array(args));
    None
}

/// `deprecated.php::remove_custom_background()`
pub fn remove_custom_background<C: HookContext>(
    ctx: &mut C,
    theme_features: &mut BTreeMap<String, Value>,
) -> bool {
    emit_deprecated(
        ctx,
        "remove_custom_background",
        "3.4.0",
        "remove_theme_support( 'custom-background' )",
    );
    theme_features.remove("custom-background").is_some()
}

fn parse_style_css_headers(path: &Path) -> BTreeMap<String, String> {
    let mut headers = BTreeMap::new();
    let Ok(bytes) = std::fs::read(path) else {
        return headers;
    };
    let head = &bytes[..bytes.len().min(8192)];
    let text = String::from_utf8_lossy(head).replace('\r', "\n");
    for line in text.lines() {
        let trimmed = line.trim().trim_start_matches(['*', '/', ' ']);
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim();
            let val = v.trim().trim_end_matches("*/").trim();
            if !key.is_empty() && !headers.contains_key(key) {
                headers.insert(key.to_string(), val.to_string());
            }
        }
    }
    headers
}

/// `deprecated.php::get_theme_data( $theme_file )`
pub fn get_theme_data<C: HookContext>(ctx: &mut C, theme_file: &Path) -> BTreeMap<String, Value> {
    emit_deprecated(ctx, "get_theme_data", "3.4.0", "wp_get_theme()");
    let parsed = parse_style_css_headers(theme_file);
    let get = |k: &str| parsed.get(k).cloned().unwrap_or_default();
    let name = get("Theme Name");
    let author = get("Author");
    let template = get("Template");
    let stylesheet = theme_file
        .parent()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let template_val = if template.is_empty() {
        stylesheet
    } else {
        template
    };

    let mut data = BTreeMap::new();
    data.insert("Name".to_string(), Value::String(name.as_bytes().to_vec()));
    data.insert(
        "URI".to_string(),
        Value::String(get("Theme URI").into_bytes()),
    );
    data.insert(
        "Description".to_string(),
        Value::String(get("Description").into_bytes()),
    );
    data.insert(
        "Author".to_string(),
        Value::String(author.as_bytes().to_vec()),
    );
    data.insert(
        "AuthorURI".to_string(),
        Value::String(get("Author URI").into_bytes()),
    );
    data.insert(
        "Version".to_string(),
        Value::String(get("Version").into_bytes()),
    );
    data.insert(
        "Template".to_string(),
        Value::String(template_val.into_bytes()),
    );
    data.insert("Status".to_string(), Value::String(b"publish".to_vec()));
    data.insert("Title".to_string(), Value::String(name.into_bytes()));
    data.insert("AuthorName".to_string(), Value::String(author.into_bytes()));

    let extra = apply_filters(
        ctx,
        "extra_theme_headers",
        Value::Array(PhpArray::new()),
        &[],
    );
    if let Value::Array(arr) = extra {
        for (_, h) in arr.iter() {
            let hdr = val_to_string(h);
            let v = parsed.get(&hdr).cloned();
            data.entry(hdr).or_insert_with(|| match v {
                Some(s) => Value::String(s.into_bytes()),
                None => Value::Bool(false),
            });
        }
    }
    data
}

/// `deprecated.php::update_page_cache( &$pages )`
pub fn update_page_cache<C: HookContext>(ctx: &mut C) {
    emit_deprecated(ctx, "update_page_cache", "3.4.0", "update_post_cache()");
}

/// `deprecated.php::clean_page_cache( $id )`
pub fn clean_page_cache<C: HookContext>(ctx: &mut C, _id: i64) {
    emit_deprecated(ctx, "clean_page_cache", "3.4.0", "clean_post_cache()");
}

/// `deprecated.php::sticky_class( $post_id = null )`
pub fn sticky_class<C: HookContext>(ctx: &mut C, is_sticky: bool) -> &'static str {
    emit_deprecated(ctx, "sticky_class", "3.5.0", "post_class()");
    if is_sticky { " sticky" } else { "" }
}

/// `deprecated.php::wp_load_image( $file )`
pub fn wp_load_image<C: HookContext>(ctx: &mut C, file: &str) -> Result<(), String> {
    emit_deprecated(ctx, "wp_load_image", "3.5.0", "wp_get_image_editor()");
    if !Path::new(file).is_file() {
        return Err(format!("File &#8220;{file}&#8221; does not exist?"));
    }
    Err(format!("File &#8220;{file}&#8221; is not an image."))
}

/// `deprecated.php::image_resize( $file, $max_w, $max_h, ... )`
pub fn image_resize<C: HookContext>(
    ctx: &mut C,
    file: &str,
    _max_w: u32,
    _max_h: u32,
) -> Result<String, String> {
    emit_deprecated(ctx, "image_resize", "3.5.0", "wp_get_image_editor()");
    if !Path::new(file).is_file() {
        return Err("File doesn&#8217;t exist?".to_string());
    }
    Err("File is not an image.".to_string())
}

/// `deprecated.php::wp_get_single_post( $postid = 0, $mode = OBJECT )`
pub fn wp_get_single_post<C: HookContext, T>(ctx: &mut C, post: Option<T>) -> Option<T> {
    emit_deprecated(ctx, "wp_get_single_post", "3.5.0", "get_post()");
    post
}

/// `deprecated.php::user_pass_ok( $user_login, $user_pass )`
pub fn user_pass_ok<C: HookContext>(ctx: &mut C, authenticated: bool) -> bool {
    emit_deprecated(ctx, "user_pass_ok", "3.5.0", "wp_authenticate()");
    authenticated
}

/// `deprecated.php::_save_post_hook()` — empty no-op in pinned WP 7.1.4 (does NOT fire deprecated hook).
pub fn _save_post_hook() {}

/// `deprecated.php::gd_edit_image_support( $mime_type )`
pub fn gd_edit_image_support<C: HookContext>(
    ctx: &mut C,
    mime_type: &str,
    supported_mimes: &[&str],
) -> bool {
    emit_deprecated(
        ctx,
        "gd_edit_image_support",
        "3.5.0",
        "wp_image_editor_supports()",
    );
    match mime_type {
        "image/jpeg" | "image/png" | "image/gif" | "image/webp" | "image/avif" => {
            supported_mimes.contains(&mime_type)
        }
        _ => false,
    }
}

/// `deprecated.php::rich_edit_exists()`
pub fn rich_edit_exists<C: HookContext>(ctx: &mut C, wp_root: &Path) -> bool {
    emit_deprecated(ctx, "rich_edit_exists", "3.9.0", "");
    wp_root.join("wp-includes/js/tinymce/tinymce.js").exists()
}

/// `deprecated.php::url_is_accessable_via_ssl( $url )`
pub fn url_is_accessable_via_ssl<C: HookContext>(ctx: &mut C, response_code: Option<u16>) -> bool {
    emit_deprecated(ctx, "url_is_accessable_via_ssl", "4.0.0", "");
    matches!(response_code, Some(200 | 401))
}

/// `deprecated.php::post_permalink( $post = 0 )`
pub fn post_permalink<C: HookContext>(ctx: &mut C, permalink: Option<String>) -> Option<String> {
    emit_deprecated(ctx, "post_permalink", "4.4.0", "get_permalink()");
    permalink
}

/// `deprecated.php::wp_get_http( $url, $file_path = false, $red = 1 )`
pub fn wp_get_http<C: HookContext>(
    ctx: &mut C,
    red: i64,
    response: Option<(u16, BTreeMap<String, String>)>,
) -> Option<BTreeMap<String, String>> {
    emit_deprecated(ctx, "wp_get_http", "4.4.0", "WP_Http");
    if red > 5 {
        return None;
    }
    let (code, mut headers) = response?;
    headers.insert("response".to_string(), code.to_string());
    Some(headers)
}

/// `deprecated.php::force_ssl_login( $force = null )`
pub fn force_ssl_login<C: HookContext>(
    ctx: &mut C,
    current_forced: &mut bool,
    force: Option<bool>,
) -> bool {
    emit_deprecated(ctx, "force_ssl_login", "4.4.0", "force_ssl_admin()");
    let old = *current_forced;
    if let Some(v) = force {
        *current_forced = v;
    }
    old
}

/// `deprecated.php::get_comments_popup_template()`
pub fn get_comments_popup_template<C: HookContext>(ctx: &mut C) -> &'static str {
    emit_deprecated(ctx, "get_comments_popup_template", "4.5.0", "");
    ""
}

/// `deprecated.php::wp_embed_handler_googlevideo( $matches, $attr, $url, $rawattr )`
pub fn wp_embed_handler_googlevideo<C: HookContext>(ctx: &mut C) -> &'static str {
    emit_deprecated(ctx, "wp_embed_handler_googlevideo", "4.6.0", "");
    ""
}

/// `deprecated.php::get_paged_template()`
pub fn get_paged_template<C: HookContext>(ctx: &mut C, resolved_template: &str) -> String {
    emit_deprecated(ctx, "get_paged_template", "4.7.0", "");
    resolved_template.to_string()
}

/// `deprecated.php::_usort_terms_by_ID( $a, $b )`
pub fn _usort_terms_by_id<C: HookContext>(ctx: &mut C, a_id: i64, b_id: i64) -> i64 {
    emit_deprecated(ctx, "_usort_terms_by_ID", "4.7.0", "wp_list_sort()");
    match a_id.cmp(&b_id) {
        std::cmp::Ordering::Greater => 1,
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
    }
}

/// `deprecated.php::_sort_nav_menu_items( $a, $b )`
pub fn _sort_nav_menu_items<C: HookContext>(
    ctx: &mut C,
    sort_prop: Option<&str>,
    a: &HashMap<String, String>,
    b: &HashMap<String, String>,
) -> i64 {
    emit_deprecated(ctx, "_sort_nav_menu_items", "4.7.0", "wp_list_sort()");
    let Some(prop) = sort_prop.filter(|p| !p.is_empty()) else {
        return 0;
    };
    let (Some(va), Some(vb)) = (a.get(prop), b.get(prop)) else {
        return 0;
    };
    if va == vb {
        return 0;
    }
    if let (Ok(ia), Ok(ib)) = (va.parse::<i64>(), vb.parse::<i64>())
        && ia.to_string() == *va
        && ib.to_string() == *vb
    {
        return if ia < ib { -1 } else { 1 };
    }
    match va.as_bytes().cmp(vb.as_bytes()) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Greater => 1,
        std::cmp::Ordering::Equal => 0,
    }
}

/// `deprecated.php::get_shortcut_link()`
pub fn get_shortcut_link<C: HookContext>(ctx: &mut C) -> String {
    emit_deprecated(ctx, "get_shortcut_link", "4.9.0", "");
    let out = apply_filters(ctx, "shortcut_link", Value::String(Vec::new()), &[]);
    val_to_string(&out)
}

/// `deprecated.php::wp_ajax_press_this_save_post()`
pub fn wp_ajax_press_this_save_post<C: HookContext>(
    ctx: &mut C,
    plugin_active: bool,
) -> serde_json::Value {
    emit_deprecated(ctx, "wp_ajax_press_this_save_post", "4.9.0", "");
    if plugin_active {
        serde_json::json!({ "success": true })
    } else {
        serde_json::json!({
            "success": false,
            "data": { "errorMessage": "The Press This plugin is required." }
        })
    }
}

/// `deprecated.php::wp_ajax_press_this_add_category()`
pub fn wp_ajax_press_this_add_category<C: HookContext>(
    ctx: &mut C,
    plugin_active: bool,
) -> serde_json::Value {
    emit_deprecated(ctx, "wp_ajax_press_this_add_category", "4.9.0", "");
    if plugin_active {
        serde_json::json!({ "success": true })
    } else {
        serde_json::json!({
            "success": false,
            "data": { "errorMessage": "The Press This plugin is required." }
        })
    }
}

/// `deprecated.php::wp_get_user_request_data( $request_id )`
pub fn wp_get_user_request_data<C: HookContext, T>(ctx: &mut C, request: Option<T>) -> Option<T> {
    emit_deprecated(
        ctx,
        "wp_get_user_request_data",
        "5.4.0",
        "wp_get_user_request()",
    );
    request
}

/// `deprecated.php::wp_make_content_images_responsive( $content )`
pub fn wp_make_content_images_responsive<C: HookContext>(ctx: &mut C, content: &str) -> String {
    emit_deprecated(
        ctx,
        "wp_make_content_images_responsive",
        "5.5.0",
        "wp_filter_content_tags()",
    );
    content.to_string()
}

/// `deprecated.php::wp_blacklist_check( $author, $email, $url, $comment, $user_ip, $user_agent )`
pub fn wp_blacklist_check<C: HookContext>(ctx: &mut C, matched_disallowed: bool) -> bool {
    emit_deprecated(
        ctx,
        "wp_blacklist_check",
        "5.5.0",
        "wp_check_comment_disallowed_list()",
    );
    matched_disallowed
}

/// `deprecated.php::_wp_register_meta_args_whitelist( $args, $default_args )`
pub fn _wp_register_meta_args_whitelist<C: HookContext>(
    ctx: &mut C,
    args: &BTreeMap<String, Value>,
    default_args: &BTreeMap<String, Value>,
) -> BTreeMap<String, Value> {
    emit_deprecated(
        ctx,
        "_wp_register_meta_args_whitelist",
        "5.5.0",
        "_wp_register_meta_args_allowed_list()",
    );
    args.iter()
        .filter(|(k, _)| default_args.contains_key(*k))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// `deprecated.php::add_option_whitelist( $new_options, $options = '' )`
pub fn add_option_whitelist<C: HookContext>(
    ctx: &mut C,
    new_options: &BTreeMap<String, Vec<String>>,
    mut options: BTreeMap<String, Vec<String>>,
) -> BTreeMap<String, Vec<String>> {
    emit_deprecated(
        ctx,
        "add_option_whitelist",
        "5.5.0",
        "add_allowed_options()",
    );
    for (page, keys) in new_options {
        let entry = options.entry(page.clone()).or_default();
        for key in keys {
            if !entry.contains(key) {
                entry.push(key.clone());
            }
        }
    }
    options
}

/// `deprecated.php::remove_option_whitelist( $del_options, $options = '' )`
pub fn remove_option_whitelist<C: HookContext>(
    ctx: &mut C,
    del_options: &BTreeMap<String, Vec<String>>,
    mut options: BTreeMap<String, Vec<String>>,
) -> BTreeMap<String, Vec<String>> {
    emit_deprecated(
        ctx,
        "remove_option_whitelist",
        "5.5.0",
        "remove_allowed_options()",
    );
    for (page, keys) in del_options {
        if let Some(entry) = options.get_mut(page) {
            entry.retain(|k| !keys.contains(k));
        }
    }
    options
}
