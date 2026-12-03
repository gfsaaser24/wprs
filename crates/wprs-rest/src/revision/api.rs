//! `wp-includes/revision.php` functions: `wp_is_post_revision`,
//! `_wp_get_post_revision_version`, `wp_get_post_revisions_url`,
//! `_wp_copy_post_meta`, `wp_save_revisioned_meta_fields`,
//! `wp_restore_post_revision_meta`, `wp_restore_post_revision`,
//! `wp_check_revisioned_meta_fields_have_changed`, `_wp_upgrade_revisions_of_post`,
//! `_set_preview`, `_show_post_preview`, `_wp_preview_terms_filter`,
//! `_wp_preview_post_thumbnail_filter`, and `_wp_preview_meta_filter`.

use crate::post_writes::{field, model_error};
use crate::{RestContext, RestError, posts};
use wprs_auth::capabilities::CapabilityContext;
use wprs_db::Field;
use wprs_formatting::strings::sanitize_key;
use wprs_model::meta::{self, MetaType};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::post_functions::wp_post_value;

fn sql_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\'', "\\'")
}

fn read_post_meta_list<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
    meta_key: &[u8],
) -> Result<Vec<Value>, RestError> {
    let prefix = ctx.table_prefix();
    let esc = sql_escape(&String::from_utf8_lossy(meta_key));
    let rows = ctx.query_column(&format!(
        "SELECT meta_value FROM {prefix}postmeta WHERE post_id = {post_id} AND meta_key = '{esc}' ORDER BY meta_id"
    ))?;
    Ok(rows
        .into_iter()
        .map(|raw| wprs_php::decode_stored(&raw))
        .collect())
}

/// `revision.php::wp_is_post_revision( $post )`.
pub fn wp_is_post_revision<C: RestContext>(ctx: &mut C, post_id: i64) -> Result<Value, RestError> {
    if post_id <= 0 {
        return Ok(Value::Bool(false));
    }
    let Some(post) = posts::get_post(ctx, post_id)? else {
        return Ok(Value::Bool(false));
    };
    if field(&post, "post_type") != b"revision" {
        return Ok(Value::Bool(false));
    }
    Ok(Value::Int(
        Value::String(field(&post, "post_parent")).to_int(),
    ))
}

/// `revision.php::_wp_get_post_revision_version( $revision )`.
pub fn _wp_get_post_revision_version(revision: &Value) -> Value {
    let post_name = match revision {
        Value::Array(a) => a
            .get(&Key::from_bytes(b"post_name".to_vec()))
            .map(Value::to_string_bytes)
            .unwrap_or_default(),
        Value::Object { properties, .. } => properties
            .get(&Key::from_bytes(b"post_name".to_vec()))
            .map(Value::to_string_bytes)
            .unwrap_or_default(),
        _ => return Value::Bool(false),
    };
    let s = String::from_utf8_lossy(&post_name);
    if let Some(v) = parse_revision_version(&s) {
        Value::Int(v)
    } else {
        Value::Int(0)
    }
}

fn parse_revision_version(name: &str) -> Option<i64> {
    // Matches /^\d+-(?:autosave|revision)-v(\d+)$/
    let (digits, rest) = name.split_once('-')?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let ver = rest
        .strip_prefix("autosave-v")
        .or_else(|| rest.strip_prefix("revision-v"))?;
    if ver.is_empty() || !ver.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    ver.parse::<i64>().ok()
}

fn upgrade_revision_name(name: &str) -> String {
    // preg_replace( '/^(\d+-(?:autosave|revision))[\d-]*$/', '$1-v1', $name )
    let Some((digits, rest)) = name.split_once('-') else {
        return name.to_owned();
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return name.to_owned();
    }
    let (kind, tail) = if let Some(t) = rest.strip_prefix("autosave") {
        ("autosave", t)
    } else if let Some(t) = rest.strip_prefix("revision") {
        ("revision", t)
    } else {
        return name.to_owned();
    };
    if tail.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
        format!("{digits}-{kind}-v1")
    } else {
        name.to_owned()
    }
}

/// `revision.php::wp_post_revision_meta_keys( $post_type )` with filter.
pub fn revision_meta_keys<C: RestContext>(ctx: &mut C, post_type: &[u8]) -> Vec<Vec<u8>> {
    let pt_str = String::from_utf8_lossy(post_type);
    let mut keys = PhpArray::new();
    for (i, k) in crate::post_updates::revisioned_meta_keys(&pt_str)
        .iter()
        .enumerate()
    {
        keys.insert(Key::Int(i as i64), Value::String(k.as_bytes().to_vec()));
    }
    let filtered = wprs_hooks::apply_filters(
        ctx,
        "wp_post_revision_meta_keys",
        Value::Array(keys),
        &[Value::String(post_type.to_vec())],
    );
    match filtered {
        Value::Array(a) => a.iter().map(|(_, v)| v.to_string_bytes()).collect(),
        _ => Vec::new(),
    }
}

/// `revision.php::_wp_copy_post_meta( $source_post_id, $target_post_id, $meta_key )`.
pub fn _wp_copy_post_meta<C: RestContext>(
    ctx: &mut C,
    source_post_id: i64,
    target_post_id: i64,
    meta_key: &[u8],
) -> Result<(), RestError> {
    let dst = u64::try_from(target_post_id).unwrap_or(0);
    for v in read_post_meta_list(ctx, source_post_id, meta_key)? {
        meta::add(ctx, MetaType::Post, dst, meta_key, v, false).map_err(model_error)?;
    }
    Ok(())
}

/// `revision.php::wp_save_revisioned_meta_fields( $revision_id, $post_id )`.
pub fn wp_save_revisioned_meta_fields<C: RestContext>(
    ctx: &mut C,
    revision_id: i64,
    post_id: i64,
) -> Result<(), RestError> {
    let Some(post) = posts::get_post(ctx, post_id)? else {
        return Ok(());
    };
    let post_type = field(&post, "post_type");
    for meta_key in revision_meta_keys(ctx, &post_type) {
        if !read_post_meta_list(ctx, post_id, &meta_key)?.is_empty() {
            _wp_copy_post_meta(ctx, post_id, revision_id, &meta_key)?;
        }
    }
    Ok(())
}

/// `revision.php::wp_restore_post_revision_meta( $post_id, $revision_id )`.
pub fn wp_restore_post_revision_meta<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
    revision_id: i64,
) -> Result<(), RestError> {
    let Some(post) = posts::get_post(ctx, post_id)? else {
        return Ok(());
    };
    let post_type = field(&post, "post_type");
    let uid = u64::try_from(post_id).unwrap_or(0);
    for meta_key in revision_meta_keys(ctx, &post_type) {
        meta::delete_matching(ctx, MetaType::Post, uid, &meta_key, None).map_err(model_error)?;
        _wp_copy_post_meta(ctx, revision_id, post_id, &meta_key)?;
    }
    Ok(())
}

/// `revision.php::wp_check_revisioned_meta_fields_have_changed( $post_has_changed, $last_revision, $post )`.
pub fn wp_check_revisioned_meta_fields_have_changed<C: RestContext>(
    ctx: &mut C,
    mut post_has_changed: bool,
    last_revision_id: i64,
    post_id: i64,
) -> Result<bool, RestError> {
    let Some(post) = posts::get_post(ctx, post_id)? else {
        return Ok(post_has_changed);
    };
    let post_type = field(&post, "post_type");
    for meta_key in revision_meta_keys(ctx, &post_type) {
        let a = read_post_meta_list(ctx, post_id, &meta_key)?;
        let b = read_post_meta_list(ctx, last_revision_id, &meta_key)?;
        if a != b {
            post_has_changed = true;
            break;
        }
    }
    Ok(post_has_changed)
}

/// `revision.php::wp_get_post_revisions_url( $post = 0 )`.
pub fn wp_get_post_revisions_url<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
) -> Result<Value, RestError> {
    if post_id <= 0 {
        return Ok(Value::Null);
    }
    let Some(post) = posts::get_post(ctx, post_id)? else {
        return Ok(Value::Null);
    };
    let post_type = field(&post, "post_type");
    let target_id = if post_type == b"revision" {
        post_id
    } else {
        // wp_revisions_enabled: revisions supported for post/page/wp_block.
        if !matches!(post_type.as_slice(), b"post" | b"page" | b"wp_block") {
            return Ok(Value::Null);
        }
        let prefix = ctx.table_prefix();
        let rows = ctx.query_column(&format!(
            "SELECT ID FROM {prefix}posts WHERE post_parent = {post_id} \
             AND post_type = 'revision' AND post_status = 'inherit' \
             ORDER BY post_date DESC, ID DESC LIMIT 1"
        ))?;
        let Some(latest) = rows.first() else {
            return Ok(Value::Null);
        };
        Value::String(latest.clone()).to_int()
    };
    // get_edit_post_link( $revision ): requires edit_post on the parent.
    let target_post = posts::get_post(ctx, target_id)?;
    let parent_id = target_post
        .as_ref()
        .map(|r| Value::String(field(r, "post_parent")).to_int())
        .unwrap_or(0);
    let cap_id = if parent_id > 0 { parent_id } else { target_id };
    if CapabilityContext::current_user_id(ctx) == 0 {
        return Ok(Value::Null);
    }
    if !wprs_auth::capabilities::current_user_can(ctx, b"edit_post", &[Value::Int(cap_id)])
        .map_err(|_| RestError::Database)?
    {
        return Ok(Value::Null);
    }
    let siteurl = wprs_options::get(ctx, "siteurl", None)
        .map_err(|_| RestError::Database)?
        .to_string_bytes();
    let base = siteurl.strip_suffix(b"/").unwrap_or(&siteurl);
    let url = format!(
        "{}/wp-admin/revision.php?revision={target_id}",
        String::from_utf8_lossy(base)
    );
    Ok(Value::String(url.into_bytes()))
}

/// `revision.php::wp_restore_post_revision( $revision, $fields = null )`.
pub fn wp_restore_post_revision<C: RestContext>(
    ctx: &mut C,
    revision_id: i64,
    fields: Option<&[Vec<u8>]>,
) -> Result<Value, RestError> {
    let Some(rev) = posts::get_post(ctx, revision_id)? else {
        return Ok(Value::Null);
    };
    if field(&rev, "post_type") != b"revision" {
        return Ok(Value::Null);
    }
    let default_fields: Vec<Vec<u8>> = vec![
        b"post_title".to_vec(),
        b"post_content".to_vec(),
        b"post_excerpt".to_vec(),
    ];
    let wanted = fields.unwrap_or(&default_fields);
    let mut update = PhpArray::new();
    for f in wanted {
        let name = String::from_utf8_lossy(f);
        if rev.iter().any(|(col, _)| col == name.as_ref()) {
            update.insert(
                Key::from_bytes(f.clone()),
                Value::String(field(&rev, &name)),
            );
        }
    }
    if update.is_empty() {
        return Ok(Value::Bool(false));
    }
    let parent_id = Value::String(field(&rev, "post_parent")).to_int();
    update.insert(Key::from_bytes(b"ID".to_vec()), Value::Int(parent_id));
    let Ok(post_id) = crate::post_save::wp_save_post_array(ctx, &update, true)? else {
        return Ok(Value::Int(0));
    };
    if post_id <= 0 {
        return Ok(Value::Int(post_id));
    }
    let uid = CapabilityContext::current_user_id(ctx);
    meta::update(
        ctx,
        MetaType::Post,
        u64::try_from(post_id).unwrap_or(0),
        b"_edit_last",
        Value::Int(uid as i64),
    )
    .map_err(model_error)?;
    wprs_hooks::do_action(
        ctx,
        "wp_restore_post_revision",
        &[Value::Int(post_id), Value::Int(revision_id)],
    );
    wp_restore_post_revision_meta(ctx, post_id, revision_id)?;
    Ok(Value::Int(post_id))
}

/// `revision.php::_wp_upgrade_revisions_of_post( $post, $revisions )`.
pub fn _wp_upgrade_revisions_of_post<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
    revision_ids: &[i64],
) -> Result<bool, RestError> {
    let lock = format!("revision-upgrade-{post_id}");
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    let prefix = ctx.table_prefix();
    let existing = ctx.query_column(&format!(
        "SELECT option_value FROM {prefix}options WHERE option_name = '{lock}' LIMIT 1"
    ))?;
    if let Some(raw) = existing.first() {
        let locked = Value::String(raw.clone()).to_int();
        if locked == 0 || locked > now - 3600 {
            return Ok(false);
        }
    } else {
        ctx.insert_row(
            "options",
            &[
                ("option_name", Field::text(&lock)),
                ("option_value", Field::text(now.to_string())),
                ("autoload", Field::text("off")),
            ],
        )
        .map_err(model_error)?;
    }
    wprs_options::update(ctx, &lock, Value::Int(now), &Value::Null)
        .map_err(|_| RestError::Database)?;

    let mut rev_rows = Vec::with_capacity(revision_ids.len());
    for &rid in revision_ids {
        if let Some(r) = posts::get_post(ctx, rid)? {
            rev_rows.push(r);
        }
    }
    let mut add_last = true;
    for i in 0..rev_rows.len() {
        let this_rev = &rev_rows[i];
        let this_id = Value::String(field(this_rev, "ID")).to_int();
        let this_name = String::from_utf8_lossy(&field(this_rev, "post_name")).into_owned();
        let this_ver = parse_revision_version(&this_name).unwrap_or(0);
        if this_ver > 0 {
            add_last = false;
            continue;
        }
        let new_name = upgrade_revision_name(&this_name);
        let mut updates: Vec<(&str, Field)> = vec![("post_name", Field::text(&new_name))];
        if let Some(prev_rev) = rev_rows.get(i + 1) {
            let prev_name = String::from_utf8_lossy(&field(prev_rev, "post_name")).into_owned();
            let prev_ver = parse_revision_version(&prev_name).unwrap_or(0);
            if prev_ver < 1 {
                let prev_author = Value::String(field(prev_rev, "post_author")).to_int();
                updates.push(("post_author", Field::Int(prev_author)));
            }
        }
        ctx.update_rows("posts", &updates, &[("ID", Field::Int(this_id))])
            .map_err(model_error)?;
        wprs_query::cache::clean_post_cache(ctx, &[this_id]);
    }
    wprs_options::delete(ctx, &lock).map_err(|_| RestError::Database)?;
    if add_last && let Some(post) = posts::get_post(ctx, post_id)? {
        crate::post_updates::save_revision(ctx, post_id, &post)?;
    }
    Ok(true)
}

/// `revision.php::_wp_preview_post_thumbnail_filter( $value, $post_id, $meta_key )`.
pub fn _wp_preview_post_thumbnail_filter<C: RestContext>(
    ctx: &mut C,
    value: Value,
    post_id: i64,
    meta_key: &[u8],
    current_post_id: i64,
    req_thumb_id: Option<&[u8]>,
    req_preview_id: Option<&[u8]>,
) -> Result<Value, RestError> {
    if current_post_id <= 0 {
        return Ok(value);
    }
    let Some(post) = posts::get_post(ctx, current_post_id)? else {
        return Ok(value);
    };
    let thumb = req_thumb_id.unwrap_or_default();
    let preview = req_preview_id.unwrap_or_default();
    if thumb.is_empty()
        || thumb == b"0"
        || preview.is_empty()
        || preview == b"0"
        || current_post_id != post_id
        || post_id != Value::String(preview.to_vec()).to_int()
        || meta_key != b"_thumbnail_id"
        || field(&post, "post_type") == b"revision"
    {
        return Ok(value);
    }
    let tid = Value::String(thumb.to_vec()).to_int();
    if tid <= 0 {
        Ok(Value::String(Vec::new()))
    } else {
        Ok(Value::String(tid.to_string().into_bytes()))
    }
}

/// `revision.php::_wp_preview_meta_filter( $value, $object_id, $meta_key, $single )`.
pub fn _wp_preview_meta_filter<C: RestContext>(
    ctx: &mut C,
    value: Value,
    object_id: i64,
    meta_key: &[u8],
    single: bool,
    current_post_id: i64,
) -> Result<Value, RestError> {
    if current_post_id <= 0 {
        return Ok(value);
    }
    let Some(post) = posts::get_post(ctx, current_post_id)? else {
        return Ok(value);
    };
    let post_type = field(&post, "post_type");
    if current_post_id != object_id
        || post_type == b"revision"
        || !revision_meta_keys(ctx, &post_type)
            .iter()
            .any(|k| k.as_slice() == meta_key)
    {
        return Ok(value);
    }
    let prefix = ctx.table_prefix();
    let autosaves = ctx.query_column(&format!(
        "SELECT ID FROM {prefix}posts WHERE post_parent = {current_post_id} \
         AND post_type = 'revision' AND post_status = 'inherit' \
         AND post_name LIKE '{current_post_id}-autosave%' ORDER BY post_date DESC, ID DESC LIMIT 1"
    ))?;
    let Some(auto_id) = autosaves.first() else {
        return Ok(value);
    };
    let aid = Value::String(auto_id.clone()).to_int();
    let vals = read_post_meta_list(ctx, aid, meta_key)?;
    if single {
        Ok(vals
            .into_iter()
            .next()
            .unwrap_or_else(|| Value::String(Vec::new())))
    } else {
        let mut arr = PhpArray::new();
        for (i, v) in vals.into_iter().enumerate() {
            arr.insert(Key::Int(i as i64), v);
        }
        Ok(Value::Array(arr))
    }
}

/// `revision.php::_wp_preview_terms_filter( $terms, $post_id, $taxonomy )`.
pub fn _wp_preview_terms_filter<C: RestContext>(
    ctx: &mut C,
    terms: Value,
    post_id: i64,
    taxonomy: &[u8],
    current_post_id: i64,
    req_post_format: Option<&[u8]>,
) -> Result<Value, RestError> {
    if current_post_id <= 0 {
        return Ok(terms);
    }
    let Some(post) = posts::get_post(ctx, current_post_id)? else {
        return Ok(terms);
    };
    let pf = req_post_format.unwrap_or_default();
    if pf.is_empty()
        || pf == b"0"
        || current_post_id != post_id
        || taxonomy != b"post_format"
        || field(&post, "post_type") == b"revision"
    {
        return Ok(terms);
    }
    if pf == b"standard" {
        return Ok(Value::Array(PhpArray::new()));
    }
    let clean_pf = sanitize_key(ctx, pf).to_string_bytes();
    let slug = [b"post-format-".as_slice(), clean_pf.as_slice()].concat();
    let esc = sql_escape(&String::from_utf8_lossy(&slug));
    let prefix = ctx.table_prefix();
    let rows = ctx.query_rows(&format!(
        "SELECT t.term_id, t.name, t.slug, tt.taxonomy FROM {prefix}terms AS t \
         INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id \
         WHERE tt.taxonomy = 'post_format' AND t.slug = '{esc}' LIMIT 1"
    ))?;
    if let Some(row) = rows.first() {
        let mut t = PhpArray::new();
        t.insert(
            Key::from_bytes(b"term_id".to_vec()),
            Value::Int(Value::String(field(row, "term_id")).to_int()),
        );
        t.insert(
            Key::from_bytes(b"slug".to_vec()),
            Value::String(field(row, "slug")),
        );
        t.insert(
            Key::from_bytes(b"taxonomy".to_vec()),
            Value::String(field(row, "taxonomy")),
        );
        let mut arr = PhpArray::new();
        arr.insert(Key::Int(0), Value::Array(t));
        return Ok(Value::Array(arr));
    }
    Ok(terms)
}

/// `revision.php::_set_preview( $post )`.
pub fn _set_preview<C: RestContext>(ctx: &mut C, post_id: i64) -> Result<Value, RestError> {
    let Some(post) = posts::get_post(ctx, post_id)? else {
        return Ok(Value::Bool(false));
    };
    let mut out = wp_post_value(&post);
    let prefix = ctx.table_prefix();
    let autosaves = ctx.query_rows(&format!(
        "SELECT * FROM {prefix}posts WHERE post_parent = {post_id} \
         AND post_type = 'revision' AND post_status = 'inherit' \
         AND post_name LIKE '{post_id}-autosave%' ORDER BY post_date DESC, ID DESC LIMIT 1"
    ))?;
    if let Some(preview) = autosaves.first()
        && let Value::Object {
            ref mut properties, ..
        } = out
    {
        for col in ["post_content", "post_title", "post_excerpt"] {
            properties.insert(
                Key::from_bytes(col.as_bytes().to_vec()),
                Value::String(field(preview, col)),
            );
        }
    }
    Ok(out)
}

/// `revision.php::_show_post_preview()`: verifies `preview_id` & `preview_nonce`
/// against action `post_preview_{id}` and registers `_set_preview` on `the_preview`
/// (returning `Ok(true)` if registered, `Ok(false)` if params absent, `Err(403)` if invalid nonce).
pub fn _show_post_preview<C: RestContext>(
    ctx: &mut C,
    preview_id: Option<i64>,
    preview_nonce: Option<&[u8]>,
) -> Result<bool, RestError> {
    let (Some(id), Some(nonce)) = (preview_id, preview_nonce) else {
        return Ok(false);
    };
    let action = Value::String(format!("post_preview_{id}").into_bytes());
    let uid = CapabilityContext::current_user_id(ctx);
    let valid = wprs_auth::cookie::wp_verify_nonce(ctx, nonce, &action, uid, b"")
        .map_err(|_| RestError::Database)?;
    if valid.is_none() {
        return Err(RestError::Unsupported("403: preview nonce invalid".into()));
    }
    Ok(true)
}

/// `revision.php::wp_save_post_revision` save + excess-revision pruning with the
/// `wp_save_post_revision_revisions_before_deletion` filter.
pub fn wp_save_post_revision_prune<C: RestContext>(
    ctx: &mut C,
    post_id: i64,
    revisions_to_keep: i64,
) -> Result<Vec<i64>, RestError> {
    let Some(post) = posts::get_post(ctx, post_id)? else {
        return Ok(Vec::new());
    };
    crate::post_updates::save_revision_forced(ctx, post_id, &post)?;
    if revisions_to_keep < 0 {
        return Ok(Vec::new());
    }
    let prefix = ctx.table_prefix();
    let rows = ctx.query_rows(&format!(
        "SELECT * FROM {prefix}posts WHERE post_parent = {post_id} AND post_type = 'revision' \
         AND post_status = 'inherit' ORDER BY post_date ASC, ID ASC"
    ))?;
    let mut rev_arr = PhpArray::new();
    for (i, row) in rows.iter().enumerate() {
        rev_arr.insert(Key::Int(i as i64), wp_post_value(row));
    }
    let filtered = wprs_hooks::apply_filters(
        ctx,
        "wp_save_post_revision_revisions_before_deletion",
        Value::Array(rev_arr),
        &[Value::Int(post_id)],
    );
    let list: Vec<(i64, Vec<u8>)> = match filtered {
        Value::Array(arr) => arr
            .iter()
            .filter_map(|(_, v)| match v {
                Value::Object { properties, .. } => {
                    let id = properties
                        .get(&Key::from_bytes(b"ID".to_vec()))
                        .map_or(0, Value::to_int);
                    let name = properties
                        .get(&Key::from_bytes(b"post_name".to_vec()))
                        .map(|x| x.to_string_bytes())
                        .unwrap_or_default();
                    Some((id, name))
                }
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    let delete_count = list.len() as i64 - revisions_to_keep;
    if delete_count < 1 {
        return Ok(Vec::new());
    }
    let mut deleted = Vec::new();
    for (rev_id, post_name) in list.into_iter().take(delete_count as usize) {
        if String::from_utf8_lossy(&post_name).contains("autosave") {
            continue;
        }
        let _ = crate::revisions::wp_delete_post_revision(ctx, rev_id)?;
        deleted.push(rev_id);
    }
    Ok(deleted)
}
