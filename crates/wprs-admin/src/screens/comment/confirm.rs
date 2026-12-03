//! comment.php's Moderate Comment confirmation screen (the delete, approve,
//! trash and spam actions) and comment_footer_die().
use super::super::page::{self, Admin, esc_attr, esc_html, esc_url, lossy};
use super::super::{menu, profile};
use super::{Ctx, Response, Result, Value, login, require_unhooked, unsupported};
use std::fmt::Write as _;
use wprs_feeds::content::field;
use wprs_query::{Row, cache::get_comment};
use wprs_theme::{classic::post, comments};

fn theme(error: wprs_theme::ThemeError) -> String {
    error.to_string()
}

fn can(ctx: &mut Ctx, capability: &[u8], id: i64) -> Result<bool> {
    wprs_auth::capabilities::current_user_can(ctx, capability, &[Value::Int(id)])
        .map_err(|e| e.to_string())
}

fn number(row: &Row, name: &str) -> i64 {
    Value::String(field(row, name)).to_int()
}

fn redirect(ctx: &mut Ctx, admin: &Admin, path: &str) -> Result<Response> {
    let url = login::admin_url(ctx, path, "admin")?;
    let headers = page::response_headers(ctx, admin)?;
    login::redirect(ctx, headers, url, 302)
}

/// comment_footer_die(): the message in a wrap, then admin-footer.php. The
/// moderation actions call it without admin-header.php having run, so
/// admin_print_scripts never hooked _print_emoji_detection_script.
pub(super) fn footer_die(ctx: &mut Ctx, admin: &mut Admin, message: &str) -> Result<Response> {
    admin.emoji_detection = false;
    let mut body = format!("<div class='wrap'><p>{message}</p></div>").into_bytes();
    body.extend(page::footer(ctx, admin)?);
    Ok(Response {
        status: 200,
        headers: page::response_headers(ctx, admin)?,
        body,
    })
}

/// wp_admin_notice() with a type and the id `message`.
fn notice(kind: &str, message: &str) -> String {
    format!("<div id=\"message\" class=\"notice notice-{kind}\"><p>{message}</p></div>")
}

/// comment_author(): get_comment_author() through wptexturize, convert_chars
/// and esc_html.
fn display_author(ctx: &mut Ctx, comment: &Row) -> Result<String> {
    let name = comments::comment_author(ctx, comment).map_err(theme)?;
    let name = wprs_formatting::texturize::wptexturize(ctx, &name).map_err(|e| format!("{e:?}"))?;
    let name = wprs_formatting::chars::convert_chars(&name).map_err(|e| format!("{e:?}"))?;
    esc_html(ctx, &name)
}

pub(super) fn screen(ctx: &mut Ctx, admin: &mut Admin, action: &str, id: i64) -> Result<Response> {
    admin.parent_file = "edit-comments.php".into();
    admin.submenu_file = Some("edit-comments.php".into());
    admin.title = "Moderate Comment".into();
    let Some(comment) = get_comment(ctx, id).map_err(|e| e.to_string())? else {
        return redirect(ctx, admin, "edit-comments.php?error=1");
    };
    let id = number(&comment, "comment_ID");
    if !can(ctx, b"edit_comment", id)? {
        return redirect(ctx, admin, "edit-comments.php?error=2");
    }
    let approved = field(&comment, "comment_approved");
    let same = if approved == b"1" {
        b"approve".to_vec()
    } else {
        approved.clone()
    };
    if same == action.as_bytes() {
        return redirect(ctx, admin, &format!("edit-comments.php?same={id}"));
    }
    for hook in [
        "get_comment_author",
        "author_email",
        "get_comment_author_email",
        "get_comment_author_url",
        "get_edit_post_link",
        "get_comment_date",
        "get_comment_link",
        "wp_admin_notice_args",
        "wp_admin_notice_markup",
        "wp_admin_notice",
    ] {
        require_unhooked(ctx, hook)?;
    }

    let menu = menu::output(ctx, admin)?;
    let mut body = page::header(ctx, admin, &menu)?;
    let (caution, button) = match action {
        "spam" => (
            "You are about to mark the following comment as spam:",
            "Mark as spam",
        ),
        "trash" => (
            "You are about to move the following comment to the Trash:",
            "Move to Trash",
        ),
        "delete" => (
            "You are about to delete the following comment:",
            "Permanently delete comment",
        ),
        _ => (
            "You are about to approve the following comment:",
            "Approve comment",
        ),
    };
    let nonce_action = if action == "approve" {
        format!("approve-comment_{id}")
    } else {
        format!("delete-comment_{id}")
    };
    let mut out = String::from("\t<div class=\"wrap\">\n\n\t<h1>Moderate Comment</h1>\n\n\t\t");
    let status_message = match approved.as_slice() {
        b"1" => "This comment is currently approved.",
        b"spam" => "This comment is currently marked as spam.",
        b"trash" => "This comment is currently in the Trash.",
        _ => "",
    };
    if !status_message.is_empty() {
        out.push_str(&notice("info", status_message));
    }
    out.push_str(&notice(
        "warning",
        &format!("<strong>Caution:</strong> {caution}"),
    ));
    write!(
        out,
        "\n<table class=\"form-table comment-ays\">\n<tr>\n\t<th scope=\"row\">Author</th>\n\t<td>{}</td>\n</tr>\n\t\t",
        display_author(ctx, &comment)?
    )
    .unwrap();
    let email = field(&comment, "comment_author_email");
    if !email.is_empty() {
        write!(
            out,
            "<tr>\n\t<th scope=\"row\">Email</th>\n\t<td>{}</td>\n</tr>\n",
            lossy(&email)
        )
        .unwrap();
    }
    out.push_str("\t\t");
    let url = comments::comment_author_url(ctx, &comment).map_err(theme)?;
    if !url.is_empty() {
        // The comment_url display filters (wp_strip_all_tags, esc_url,
        // wp_kses_data) leave an already esc_url()ed plain URL unchanged.
        if url
            .iter()
            .any(|b| matches!(b, b'<' | b'>' | b'&' | b'"' | b'\'' | b'%'))
        {
            return unsupported("comment author URLs the comment_url filters change");
        }
        let url = lossy(&url);
        write!(
            out,
            "<tr>\n\t<th scope=\"row\">URL</th>\n\t<td><a href=\"{url}\">{url}</a></td>\n</tr>\n"
        )
        .unwrap();
    }
    out.push_str("<tr>\n\t<th scope=\"row\">In response to</th>\n\t<td>\n\t\t");
    let post_id = number(&comment, "comment_post_ID");
    let title = match wprs_feeds::permalinks::post_row(ctx, post_id).map_err(|e| e.to_string())? {
        Some(row) => post::get_the_title_of(ctx, &row).map_err(|e| e.to_string())?,
        None => Vec::new(),
    };
    let title = esc_html(ctx, &title)?;
    if can(ctx, b"edit_post", post_id)? {
        let link = login::admin_url(
            ctx,
            &format!("post.php?post={post_id}&amp;action=edit"),
            "admin",
        )?;
        let link = esc_url(ctx, &link)?;
        write!(out, "<a href='{link}'>{title}</a>").unwrap();
    } else {
        out.push_str(&title);
    }
    let parent_id = number(&comment, "comment_parent");
    if parent_id != 0 {
        let Some(parent) = get_comment(ctx, parent_id).map_err(|e| e.to_string())? else {
            return unsupported("a comment whose parent is missing");
        };
        let link = comments::comment_link(ctx, &parent).map_err(theme)?;
        let link = esc_url(ctx, &link)?;
        let name = comments::comment_author(ctx, &parent).map_err(theme)?;
        write!(
            out,
            " | In reply to <a href=\"{link}\">{}</a>.",
            lossy(&name)
        )
        .unwrap();
    }
    out.push_str("\t</td>\n</tr>\n<tr>\n\t<th scope=\"row\">Submitted on</th>\n\t<td>\n\t\t");
    let date = comments::comment_date(ctx, "Y/m/d", &comment).map_err(theme)?;
    let time = comments::comment_date(ctx, "g:i a", &comment).map_err(theme)?;
    let submitted = format!("{} at {}", lossy(&date), lossy(&time));
    if approved == b"1" && post_id != 0 {
        let link = comments::comment_link(ctx, &comment).map_err(theme)?;
        write!(out, "<a href=\"{}\">{submitted}</a>", esc_url(ctx, &link)?).unwrap();
    } else {
        out.push_str(&submitted);
    }
    out.push_str("\t</td>\n</tr>\n<tr>\n\t<th scope=\"row\">Comment</th>\n\t<td class=\"comment-content\">\n\t\t");
    let text = wprs_feeds::content::comment_text(
        ctx,
        &field(&comment, "comment_content"),
        comments::comment_value(&comment),
    )
    .map_err(|e| e.to_string())?;
    out.push_str(&lossy(&text));
    let edit = login::admin_url(
        ctx,
        &format!("comment.php?action=editcomment&c={id}"),
        "admin",
    )?;
    let edit = esc_url(ctx, &edit)?;
    let list = login::admin_url(ctx, "edit-comments.php", "admin")?;
    let list = esc_url(ctx, &list)?;
    let button = esc_attr(ctx, button.as_bytes())?;
    let nonce_field = profile::nonce_field(ctx, &nonce_action, "_wpnonce")?;
    write!(
        out,
        "\t\t<p class=\"edit-comment\">\n\t\t\t<a href=\"{edit}\">Edit</a>\n\t\t</p>\n\t</td>\n</tr>\n</table>\n\n<form action=\"comment.php\" method=\"get\" class=\"comment-ays-submit\">\n\t<p>\n\t\t<input type=\"submit\" name=\"submit\" id=\"submit\" class=\"button button-primary\" value=\"{button}\"  />\t\t<a href=\"{list}\" class=\"button-cancel\">Cancel</a>\n\t</p>\n\n\t\t{nonce_field}\t<input type=\"hidden\" name=\"action\" value=\"{action}comment\" />\n\t<input type=\"hidden\" name=\"c\" value=\"{id}\" />\n\t<input type=\"hidden\" name=\"noredir\" value=\"1\" />\n</form>\n\n</div>\n\t\t"
    )
    .unwrap();
    body.extend(out.into_bytes());
    body.extend(page::footer(ctx, admin)?);
    Ok(Response {
        status: 200,
        headers: page::response_headers(ctx, admin)?,
        body,
    })
}
