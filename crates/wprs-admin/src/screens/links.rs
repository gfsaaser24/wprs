//! Legacy bookmark actions from wp-admin/link.php and includes/bookmark.php.
use super::options::{Request, trim, unslash};
use super::page::{self, Admin};
use super::{Result, require_unhooked, text, unsupported};
use crate::{Ctx, login};
use chrono::{DateTime, Offset as _};
use wprs_auth::cookie::AuthContext as _;
use wprs_feeds::Response;
use wprs_formatting::{
    comment::{addslashes, wp_filter_kses},
    escaping, text as formatting, url,
};
use wprs_model::{Field, RowContext as _};
use wprs_php::{PhpArray, Value};
use wprs_query::QueryContext as _;

pub(crate) mod bookmark_api;
pub(crate) mod form;
pub(crate) mod manager;

use super::routes::Screen;

pub(crate) const SCREENS: &[Screen] = &[
    Screen::get_post("link.php", handle),
    Screen::get_post("link-add.php", form::add),
    Screen::get_post("link-manager.php", manager::handle),
];

fn handle(ctx: &mut Ctx, pagenow: &'static str, query: &str) -> Result<Response> {
    let mut admin = match super::screens::bootstrap(ctx, pagenow, "")? {
        Ok(admin) => admin,
        Err(response) => return Ok(response),
    };
    if !admin.can(ctx, "manage_links")? {
        let message = super::misc::link_disabled_message(ctx)?;
        return super::screens::die(ctx, &admin, &message, None, 500);
    }
    let request = Request::parse_with_lists(ctx, query, &["link_category", "linkcheck"])?;
    let action = if value(&request.post, "move").to_bool() {
        text(b"move")
    } else if value(&request.post, "deletebookmarks").to_bool() {
        text(b"deletebookmarks")
    } else {
        formatting::sanitize_text_field(
            ctx,
            request
                .request_value_slashed("action")
                .unwrap_or(Value::Null),
        )
        .map_err(|e| e.to_string())?
    };
    let Value::String(action) = action else {
        return unsupported("link.php action outside strings");
    };
    let manager = login::admin_url(ctx, "link-manager.php", "admin")?;
    let mut location = Some(manager.clone());
    let (nonce, id) = match action.as_slice() {
        b"add" => (
            "add-bookmark".into(),
            value(&request.post, "link_id").to_int(),
        ),
        b"save" => {
            let id = value(&request.post, "link_id").to_int();
            (format!("update-bookmark_{id}"), id)
        }
        b"delete" => {
            let id = value(&request.get, "link_id").to_int();
            (format!("delete-bookmark_{id}"), id)
        }
        b"deletebookmarks" | b"move" => ("bulk-bookmarks".into(), 0),
        b"edit" => {
            let id = value(&request.get, "link_id").to_int();
            return form::edit(ctx, &mut admin, &request, id);
        }
        _ => return empty_response(ctx, &admin),
    };
    if let Some(response) =
        super::terms::check_admin_referer(ctx, &admin, &request, &nonce, "_wpnonce")?
    {
        return Ok(response);
    }
    match action.as_slice() {
        b"add" => {
            location = super::terms::wp_get_referer(ctx, &request)?;
            if save(ctx, &request.post, id, false, admin.user_id as i64)? != 0 {
                let referer = location.as_deref().unwrap_or(&ctx.request_uri).to_vec();
                location = Some(super::terms::add_args(
                    ctx,
                    &[("added", text(b"true"))],
                    &referer,
                )?);
            }
        }
        b"save" => {
            save(ctx, &request.post, id, id != 0, admin.user_id as i64)?;
        }
        b"delete" => delete(ctx, id)?,
        b"deletebookmarks" | b"move" => {
            let Value::Array(selected) = value(&request.post, "linkcheck") else {
                return unsupported("bulk bookmark actions without linkcheck[]");
            };
            // WordPress's legacy Move action only redirects. Bulk delete
            // counts each call to wp_delete_link(), which always returns true.
            if action == b"deletebookmarks" && !selected.is_empty() {
                location = Some(bulk_delete(ctx, &manager, &selected)?);
            }
        }
        _ => unreachable!(),
    }
    match location {
        Some(location) => {
            let headers = page::response_headers(ctx, &admin)?;
            login::redirect(ctx, headers, location, 302)
        }
        None => empty_response(ctx, &admin),
    }
}

fn empty_response(ctx: &mut Ctx, admin: &Admin) -> Result<Response> {
    Ok(Response {
        status: 200,
        headers: page::response_headers(ctx, admin)?,
        body: Vec::new(),
    })
}

fn value(fields: &PhpArray, name: &str) -> Value {
    fields
        .get_bytes(name.as_bytes())
        .cloned()
        .unwrap_or(Value::Null)
}

fn link_exists(ctx: &mut Ctx, id: i64, lock: bool) -> Result<bool> {
    let prefix = ctx.table_prefix();
    let suffix = if lock { " FOR UPDATE" } else { "" };
    ctx.query_column(&format!(
        "SELECT link_id FROM {prefix}links WHERE link_id = {id}{suffix}"
    ))
    .map(|ids| !ids.is_empty())
    .map_err(|e| e.to_string())
}

fn write<T>(ctx: &mut Ctx, operation: impl FnOnce(&mut Ctx) -> Result<T>) -> Result<T> {
    ctx.query_rows("START TRANSACTION")
        .map_err(|e| e.to_string())?;
    let result = operation(ctx).and_then(|value| {
        ctx.query_rows("COMMIT").map_err(|e| e.to_string())?;
        Ok(value)
    });
    if result.is_err() {
        let _ = ctx.query_rows("ROLLBACK");
    }
    result
}

fn clean_bookmark_cache(ctx: &mut Ctx, id: i64) {
    let _ = ctx.cache.delete(&Value::Int(id), b"bookmark");
    let _ = ctx.cache.delete(&text(b"get_bookmarks"), b"bookmark");
    ctx.cache
        .clean_object_term_cache(&[id], Some("link_category"));
}

fn bulk_delete(ctx: &mut Ctx, manager: &[u8], selected: &PhpArray) -> Result<Vec<u8>> {
    for (_, link) in selected.iter() {
        delete(ctx, link.to_int())?;
    }
    super::terms::add_args(
        ctx,
        &[("deleted", Value::Int(selected.iter().count() as i64))],
        manager,
    )
}

/// wp_delete_link(), shared by link.php and wp_ajax_delete_link().
pub(super) fn delete(ctx: &mut Ctx, id: i64) -> Result<()> {
    require_unhooked(ctx, "delete_link")?;
    require_unhooked(ctx, "deleted_link")?;
    write(ctx, |ctx| {
        link_exists(ctx, id, true)?;
        set_categories(ctx, id, &[])?;
        ctx.delete_rows("links", &[("link_id", Field::Int(id))])
            .map_err(|e| e.to_string())?;
        Ok(())
    })?;
    clean_bookmark_cache(ctx, id);
    Ok(())
}

fn set_categories(ctx: &mut Ctx, id: i64, categories: &[i64]) -> Result<()> {
    wprs_rest::wp_set_object_terms(ctx, id, categories, "link_category").map_err(|e| e.to_string())
}

/// edit_link(), followed by wp_update_link() or wp_insert_link().
fn save(ctx: &mut Ctx, post: &PhpArray, id: i64, merge: bool, user_id: i64) -> Result<i64> {
    require_unhooked(ctx, if id == 0 { "add_link" } else { "edit_link" })?;
    let id = write(ctx, |ctx| save_row(ctx, post, id, merge, user_id))?;
    if id != 0 {
        clean_bookmark_cache(ctx, id);
    }
    Ok(id)
}

fn save_row(ctx: &mut Ctx, post: &PhpArray, id: i64, merge: bool, user_id: i64) -> Result<i64> {
    let prefix = ctx.table_prefix();
    let before = if merge {
        let Some(row) = ctx
            .query_rows(&format!(
                "SELECT * FROM {prefix}links WHERE link_id = {id} FOR UPDATE"
            ))
            .map_err(|e| e.to_string())?
            .into_iter()
            .next()
        else {
            return unsupported("saving a missing bookmark");
        };
        row
    } else {
        Vec::new()
    };
    let posted = |name: &str| match value(post, name) {
        Value::String(bytes) => bytes,
        _ => Vec::new(),
    };
    let field = |name: &str| match value(post, name) {
        Value::Null => before
            .iter()
            .find(|(column, _)| column == name)
            .and_then(|(_, stored)| stored.as_ref())
            .map_or_else(Vec::new, |stored| addslashes(stored)),
        Value::String(bytes) => bytes,
        _ => Vec::new(),
    };
    let url = page::esc_url(ctx, &posted("link_url"))?.into_bytes();
    let url = sanitize(ctx, "link_url", url)?;
    if trim(&url).is_empty() {
        return Ok(0);
    }
    let name = login::esc_html(ctx, &posted("link_name"))?;
    let name = sanitize(ctx, "link_name", name)?;
    let name = if trim(&name).is_empty() {
        url.clone()
    } else {
        name
    };
    let image = login::esc_html(ctx, &posted("link_image"))?;
    let rss = page::esc_url(ctx, &posted("link_rss"))?.into_bytes();
    let visible = if posted("link_visible") == b"N" {
        "N"
    } else {
        "Y"
    };
    let target = field("link_target");
    let target = if matches!(target.as_slice(), b"_top" | b"_blank") {
        target
    } else {
        Vec::new()
    };
    let owner = text(&field("link_owner"));
    let owner = if owner.to_bool() {
        owner.to_int()
    } else {
        user_id
    };
    let fields = [
        ("link_url", Field::Text(url)),
        ("link_name", Field::Text(name)),
        (
            "link_image",
            Field::Text(sanitize(ctx, "link_image", image)?),
        ),
        (
            "link_target",
            Field::Text(sanitize(ctx, "link_target", target)?),
        ),
        (
            "link_description",
            Field::Text(sanitize(
                ctx,
                "link_description",
                field("link_description"),
            )?),
        ),
        ("link_visible", Field::text(visible)),
        ("link_owner", Field::Int(owner)),
        (
            "link_rating",
            Field::Int(text(&field("link_rating")).to_int()),
        ),
        (
            "link_rel",
            Field::Text(sanitize(ctx, "link_rel", field("link_rel"))?),
        ),
        (
            "link_notes",
            Field::Text(sanitize(ctx, "link_notes", field("link_notes"))?),
        ),
        ("link_rss", Field::Text(sanitize(ctx, "link_rss", rss)?)),
        ("link_updated", Field::text(local_timestamp(ctx)?)),
    ];
    // wpdb rejects writes whose text would be truncated or stripped by MySQL.
    if fields.iter().any(|(name, field)| {
        let Field::Text(bytes) = field else {
            return false;
        };
        match *name {
            "link_notes" => bytes.len() > 16_777_215 || std::str::from_utf8(bytes).is_err(),
            "link_target" | "link_visible" | "link_updated" => false,
            _ => std::str::from_utf8(bytes).map_or(true, |text| text.chars().count() > 255),
        }
    }) {
        return Ok(0);
    }
    let mut categories = match value(post, "link_category") {
        Value::Array(items) => items
            .iter()
            .map(|(_, item)| item.to_int().saturating_abs())
            .collect(),
        Value::String(bytes) if !merge => vec![Value::String(bytes).to_int().saturating_abs()],
        _ => Vec::new(),
    };
    if merge && categories.is_empty() {
        categories = ctx.query_column(&format!(
            "SELECT tt.term_id FROM {prefix}term_taxonomy tt JOIN {prefix}term_relationships tr \
             ON tr.term_taxonomy_id = tt.term_taxonomy_id WHERE tt.taxonomy = 'link_category' AND tr.object_id = {id}"
        )).map_err(|e| e.to_string())?.into_iter().map(|id| Value::String(id).to_int()).collect();
    }
    if categories.is_empty() {
        categories.push(page::option(ctx, "default_link_category")?.to_int());
    }
    categories.sort_unstable();
    categories.dedup();
    let id = if id == 0 {
        ctx.insert_row("links", &fields)
            .map_err(|e| e.to_string())? as i64
    } else {
        ctx.update_rows("links", &fields, &[("link_id", Field::Int(id))])
            .map_err(|e| e.to_string())?;
        id
    };
    set_categories(ctx, id, &categories)?;
    Ok(id)
}

/// The pre_link_* defaults run on slashed input, then wp_insert_link unslashes.
fn sanitize(ctx: &mut Ctx, field: &str, mut bytes: Vec<u8>) -> Result<Vec<u8>> {
    let hook = format!("pre_{field}");
    require_unhooked(ctx, &hook)?;
    let short_text = matches!(field, "link_name" | "link_target" | "link_rel");
    if short_text {
        bytes = filtered_bytes(
            formatting::sanitize_text_field(ctx, Value::String(bytes))
                .map_err(|e| e.to_string())?,
        )?;
    } else if matches!(field, "link_url" | "link_image" | "link_rss") {
        bytes = formatting::strip_all_tags::<String>(&Value::String(bytes), false)
            .map_err(|e| e.to_string())?;
        bytes = filtered_bytes(
            url::sanitize_url(ctx, Value::String(bytes), Value::Null).map_err(|e| e.to_string())?,
        )?;
    }
    bytes = wp_filter_kses(ctx, &bytes, hook.as_bytes()).map_err(|e| e.to_string())?;
    if short_text {
        bytes = escaping::specialchars(ctx, &bytes, &Value::Int(0), &Value::Bool(false), false)
            .map_err(|e| e.to_string())?;
    }
    let bytes = unslash(&bytes);
    if bytes == b"0" && matches!(field, "link_description" | "link_rel" | "link_notes") {
        return Ok(Vec::new());
    }
    Ok(bytes)
}

fn filtered_bytes(value: Value) -> Result<Vec<u8>> {
    match value {
        Value::String(bytes) => Ok(bytes),
        Value::Null | Value::Bool(false) => Ok(Vec::new()),
        _ => unsupported("non-string bookmark field filter result"),
    }
}

/// gmdate() of current_time( 'timestamp', 0 ), including the timezone filter.
fn local_timestamp(ctx: &mut Ctx) -> Result<String> {
    let now = ctx.now();
    let zone = page::option_bytes(ctx, "timezone_string")?;
    let hours = if zone.is_empty() {
        page::lossy(&page::option_bytes(ctx, "gmt_offset")?)
            .parse::<f64>()
            .unwrap_or(0.0)
    } else {
        let zone: chrono_tz::Tz = page::lossy(&zone)
            .parse()
            .map_err(|_| "unknown timezone_string")?;
        let at = DateTime::from_timestamp(now, 0).ok_or("timestamp out of range")?;
        let seconds = at.with_timezone(&zone).offset().fix().local_minus_utc();
        (f64::from(seconds) / 36.0).round() / 100.0
    };
    let local = DateTime::from_timestamp(now.saturating_add((hours * 3600.0) as i64), 0)
        .ok_or("bookmark timestamp out of range")?;
    Ok(local.format("%Y-%m-%d %H:%M:%S").to_string())
}
