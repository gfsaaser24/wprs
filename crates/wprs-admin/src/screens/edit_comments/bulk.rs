//! wp-admin/edit-comments.php before the list table: the bulk actions
//! (`action` with `delete_comments[]`, the Undo links' `ids`, Empty
//! Spam/Trash) and the `_wp_http_referer` cleanup redirect.
use super::comment::{validated, wp_get_referer};
use super::options::{Request, nonce_ays, unslash, verify_nonce};
use super::page::Admin;
use super::{Result, require_unhooked, unsupported};
use crate::{Ctx, login};
use wprs_feeds::Response;
use wprs_php::{PhpArray, Value};
use wprs_query::QueryContext as _;

/// The request split into $_GET without `delete_comments[]` and the
/// `delete_comments[]` values, in order.
fn parse(query: &str) -> Result<(Request, Option<Vec<Vec<u8>>>)> {
    let mut rest = Vec::new();
    let mut ids: Option<Vec<Vec<u8>>> = None;
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = wprs_php::functions::urldecode(name.as_bytes());
        if name == b"delete_comments[]" {
            ids.get_or_insert_with(Vec::new)
                .push(wprs_php::functions::urldecode(value.as_bytes()));
        } else if name.contains(&b'[') {
            return unsupported("edit-comments.php array arguments");
        } else {
            rest.push(pair);
        }
    }
    let get = wprs_php::functions::parse_str(rest.join("&").as_bytes())
        .ok_or("unparseable query string")?;
    if get.iter().any(|(_, v)| !matches!(v, Value::String(_))) {
        return unsupported("edit-comments.php array arguments");
    }
    Ok((
        Request {
            get,
            post: PhpArray::new(),
        },
        ids,
    ))
}

/// PHP truthiness of a request string.
fn truthy(value: &[u8]) -> bool {
    !value.is_empty() && value != b"0"
}

/// Ok(None) when the list table should be shown.
pub(crate) fn handle(ctx: &mut Ctx, admin: &mut Admin, query: &str) -> Result<Option<Response>> {
    if ctx.method != "GET" {
        return unsupported("edit-comments.php form posts");
    }
    let (request, delete_comments) = parse(query)?;
    // WP_Comments_List_Table::current_action().
    let doaction =
        if request.request("delete_all").is_some() || request.request("delete_all2").is_some() {
            Some(b"delete_all".to_vec())
        } else if request.request("filter_action").is_some_and(|v| truthy(&v)) {
            None
        } else {
            request.request("action").filter(|v| v != b"-1")
        };
    let Some(mut doaction) = doaction.filter(|v| truthy(v)) else {
        // A form submission without an action drops its nonce fields.
        if request
            .get
            .get(&wprs_php::Key::from_bytes(b"_wp_http_referer".to_vec()))
            .is_some_and(Value::to_bool)
        {
            let uri = unslash(&ctx.request_uri.clone());
            let removed: Vec<(Vec<u8>, Value)> = ["_wp_http_referer", "_wpnonce"]
                .iter()
                .map(|k| (k.as_bytes().to_vec(), Value::Bool(false)))
                .collect();
            let location = wprs_formatting::query_arg::add_query_arg(ctx, &removed, &uri)
                .map_err(|e| e.to_string())?;
            let headers = super::page::response_headers(ctx, admin)?;
            return login::redirect(ctx, headers, location, 302).map(Some);
        }
        return Ok(None);
    };
    // check_admin_referer( 'bulk-comments' ).
    require_unhooked(ctx, "check_admin_referer")?;
    if !verify_nonce(ctx, &request, "bulk-comments")? {
        let referer = super::options::nonce_ays_referer(ctx, &request);
        return nonce_ays(ctx, admin, referer.as_deref()).map(Some);
    }
    let pagegen = request
        .request_slashed("pagegen_timestamp")
        .filter(|v| !v.is_empty());
    // $comment_ids, as (the value implode() prints, the ID).
    let comment_ids: Vec<(Vec<u8>, i64)> = if doaction == b"delete_all" && pagegen.is_some() {
        let status = unslash(
            &request
                .request_slashed("comment_status")
                .unwrap_or_default(),
        );
        let time = unslash(&pagegen.unwrap_or_default());
        let plain = |v: &[u8]| {
            v.iter()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b':' | b' ' | b'_'))
        };
        if !plain(&status) || !plain(&time) {
            return unsupported("Empty Spam/Trash arguments that need escaping");
        }
        let prefix = ctx.table_prefix();
        let rows = ctx
            .query_column(&format!(
                "SELECT comment_ID FROM {prefix}comments\n\t\t\t\tWHERE comment_approved = '{}' AND '{}' > comment_date_gmt",
                String::from_utf8_lossy(&status),
                String::from_utf8_lossy(&time)
            ))
            .map_err(|e| e.to_string())?;
        doaction = b"delete".to_vec();
        rows.into_iter()
            .map(|id| {
                let n = Value::String(id.clone()).to_int();
                (id, n)
            })
            .collect()
    } else if let Some(values) = delete_comments {
        doaction = request.request("action").unwrap_or_default();
        let mut out = Vec::new();
        for value in values {
            if value.is_empty() || !value.iter().all(u8::is_ascii_digit) || value.len() > 18 {
                return unsupported("non-numeric delete_comments values");
            }
            let n = Value::String(value.clone()).to_int();
            out.push((value, n));
        }
        out
    } else if let Some(ids) = request.request("ids") {
        ids.split(|b| *b == b',')
            .map(|part| {
                let n = Value::String(part.to_vec()).to_int().saturating_abs();
                (n.to_string().into_bytes(), n)
            })
            .collect()
    } else if let Some(referer) = wp_get_referer(ctx, &request)? {
        let headers = super::page::response_headers(ctx, admin)?;
        return login::redirect(ctx, headers, referer, 302).map(Some);
    } else {
        return unsupported("edit-comments.php bulk actions without comments");
    };
    let referer = match wp_get_referer(ctx, &request)? {
        Some(referer) => referer,
        // remove_query_arg( ..., false ) works on the current request URI.
        None => match validated(ctx, ctx.request_uri.clone())? {
            Some(uri) => uri,
            None => return unsupported("edit-comments.php bulk actions without a referer"),
        },
    };
    let removed: Vec<(Vec<u8>, Value)> = [
        "trashed",
        "untrashed",
        "deleted",
        "spammed",
        "unspammed",
        "approved",
        "unapproved",
        "ids",
    ]
    .iter()
    .map(|k| (k.as_bytes().to_vec(), Value::Bool(false)))
    .collect();
    let mut redirect_to = wprs_formatting::query_arg::add_query_arg(ctx, &removed, &referer)
        .map_err(|e| e.to_string())?;
    // get_pagenum() before prepare_items(): max( 1, absint( paged ) ).
    let pagenum = request
        .request("paged")
        .map_or(0, |v| Value::String(v).to_int().saturating_abs())
        .max(1);
    redirect_to = wprs_formatting::query_arg::add_query_arg(
        ctx,
        &[(b"paged".to_vec(), Value::Int(pagenum))],
        &redirect_to,
    )
    .map_err(|e| e.to_string())?;
    let action = String::from_utf8_lossy(&doaction).into_owned();
    let mut counts: [(&str, i64); 7] = [
        ("approved", 0),
        ("unapproved", 0),
        ("spammed", 0),
        ("unspammed", 0),
        ("trashed", 0),
        ("untrashed", 0),
        ("deleted", 0),
    ];
    let rest = |e: wprs_rest::RestError| e.to_string();
    for (_, id) in &comment_ids {
        if !wprs_auth::capabilities::current_user_can(ctx, b"edit_comment", &[Value::Int(*id)])
            .map_err(|e| e.to_string())?
        {
            continue;
        }
        let slot = match action.as_str() {
            "approve" => {
                wprs_rest::set_comment_status(ctx, *id, b"approve").map_err(rest)?;
                0
            }
            "unapprove" => {
                wprs_rest::set_comment_status(ctx, *id, b"hold").map_err(rest)?;
                1
            }
            "spam" => {
                wprs_rest::spam_comment(ctx, *id).map_err(rest)?;
                2
            }
            "unspam" => {
                wprs_rest::unspam_comment(ctx, *id).map_err(rest)?;
                3
            }
            "trash" => {
                wprs_rest::trash_comment(ctx, *id).map_err(rest)?;
                4
            }
            "untrash" => {
                wprs_rest::untrash_comment(ctx, *id).map_err(rest)?;
                5
            }
            "delete" => {
                wprs_rest::delete_or_trash_comment(ctx, *id).map_err(rest)?;
                6
            }
            _ => continue,
        };
        counts[slot].1 += 1;
    }
    if !matches!(
        action.as_str(),
        "approve" | "unapprove" | "spam" | "unspam" | "trash" | "delete"
    ) {
        require_unhooked(ctx, "handle_bulk_actions-edit-comments")?;
    }
    let mut added: Vec<(Vec<u8>, Value)> = counts
        .iter()
        .filter(|(_, n)| *n != 0)
        .map(|(k, n)| (k.as_bytes().to_vec(), Value::Int(*n)))
        .collect();
    if counts[4].1 != 0 || counts[2].1 != 0 {
        let ids: Vec<&[u8]> = comment_ids.iter().map(|(v, _)| v.as_slice()).collect();
        added.push((b"ids".to_vec(), Value::String(ids.join(&b','))));
    }
    for arg in added {
        redirect_to = wprs_formatting::query_arg::add_query_arg(ctx, &[arg], &redirect_to)
            .map_err(|e| e.to_string())?;
    }
    let headers = super::page::response_headers(ctx, admin)?;
    login::redirect(ctx, headers, redirect_to, 302).map(Some)
}
