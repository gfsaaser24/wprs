//! The Edit Comment screen and its editedcomment submission.
use super::super::options::{Request, nonce_ays, nonce_ays_referer, verify_nonce};
use super::super::page::{self, Admin, esc_attr, esc_html, esc_url, lossy, nonce, option};
use super::super::{edit, menu, screens, terms};
use super::{
    Ctx, Response, Result, Value, absint, login, require_unhooked, validated, wp_get_referer,
};
use crate::comment_post::{AdminCommentUpdate, update_admin_comment};
use chrono::DateTime;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use wprs_auth::cookie::AuthContext as _;
use wprs_feeds::content::field;
use wprs_hooks::apply_filters;
use wprs_query::{QueryContext as _, Row, cache::get_comment};
use wprs_theme::{ThemeContext as _, classic::post, comments};

fn number(row: &Row, name: &str) -> i64 {
    Value::String(field(row, name)).to_int()
}

fn find_comment(ctx: &mut Ctx, id: i64) -> Result<Option<Row>> {
    get_comment(ctx, id).map_err(|e| e.to_string())
}

fn can(ctx: &mut Ctx, capability: &[u8], id: i64) -> Result<bool> {
    wprs_auth::capabilities::current_user_can(ctx, capability, &[Value::Int(id)])
        .map_err(|e| e.to_string())
}

pub(super) fn edit(
    ctx: &mut Ctx,
    admin: &mut Admin,
    request: &Request,
    id: i64,
) -> Result<Response> {
    admin.parent_file = "edit-comments.php".into();
    admin.submenu_file = Some("edit-comments.php".into());
    admin.title = "Edit Comment".into();
    admin.screen.add_help((
        "overview".into(),
        "Overview".into(),
        concat!(
            "<p>You can edit the information left in a comment if needed. This is often useful when you notice that a commenter has made a typographical error.</p>",
            "<p>You can also moderate the comment from this screen using the Status box, where you can also change the timestamp of the comment.</p>",
        )
        .into(),
    ));
    admin.screen.set_help_sidebar(concat!(
        "<p><strong>For more information:</strong></p>",
        "<p><a href=\"https://wordpress.org/documentation/article/comments-screen/\">Documentation on Comments</a></p>",
        "<p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>",
    )
    .into());
    admin.enqueue_script("comment")?;

    let comment = find_comment(ctx, id)?;
    let error = match &comment {
        None => Some("Invalid comment ID. <a href=\"javascript:history.go(-1)\">Go back</a>."),
        Some(_) if !can(ctx, b"edit_comment", id)? => {
            Some("Sorry, you are not allowed to edit this comment.")
        }
        Some(row) if field(row, "comment_approved") == b"trash" => Some(
            "This comment is in the Trash. Please move it out of the Trash if you want to edit it.",
        ),
        _ => None,
    };

    let menu = menu::output(ctx, admin)?;
    let mut body = page::header(ctx, admin, &menu)?;
    if let Some(error) = error {
        body.extend_from_slice(format!("<div class='wrap'><p>{error}</p></div>").as_bytes());
    } else if let Some(comment) = comment {
        body.extend(render_form(ctx, admin, request, &comment)?.into_bytes());
    }
    body.extend(page::footer(ctx, admin)?);
    Ok(Response {
        status: 200,
        headers: page::response_headers(ctx, admin)?,
        body,
    })
}

fn render_form(
    ctx: &mut Ctx,
    admin: &mut Admin,
    request: &Request,
    comment: &Row,
) -> Result<String> {
    for hook in [
        "format_to_edit",
        "esc_textarea",
        "comment_edit_pre",
        "the_editor",
        "the_editor_content",
        "wp_editor_settings",
        "quicktags_settings",
        "edit_comment_misc_actions",
        "add_meta_boxes",
        "add_meta_boxes_comment",
        "do_meta_boxes",
        "wp_is_mobile",
    ] {
        require_unhooked(ctx, hook)?;
    }
    admin.editor_used = true;
    admin.quicktags_editors.push("content");

    let id = number(comment, "comment_ID");
    let post_id = number(comment, "comment_post_ID");
    let parent_id = number(comment, "comment_parent");
    let status = field(comment, "comment_approved");
    let site = page::option_bytes(ctx, "siteurl")?;
    let site = lossy(&site);
    let update_nonce = nonce(ctx, &format!("update-comment_{id}"))?;
    let delete_nonce = nonce(ctx, &format!("delete-comment_{id}"))?;
    let boxes_nonce = nonce(ctx, "closedpostboxes")?;
    let (delete_action, delete_label) = if ctx
        .wp_constants
        .get("EMPTY_TRASH_DAYS")
        .is_some_and(|days| !days.to_bool())
    {
        ("deletecomment", "Delete Permanently")
    } else {
        ("trashcomment", "Move to Trash")
    };
    let uri = ctx.request_uri.clone();
    let self_ref = terms::remove_args(ctx, &["_wp_http_referer"], &uri)?;
    let self_ref = esc_url(ctx, &self_ref)?;
    let referer = wp_get_referer(ctx, request)?.unwrap_or_default();
    let delete_ref = wprs_formatting::query_arg::urlencode(&referer);
    // add_query_arg() (inside wp_nonce_url()) drops the `=` of an empty value.
    let delete_ref = if delete_ref.is_empty() {
        String::new()
    } else {
        format!("={}", lossy(&delete_ref))
    };
    let original_ref = match request.request("_wp_original_http_referer") {
        Some(raw) => validated(ctx, raw)?.unwrap_or_else(|| referer.clone()),
        None => referer.clone(),
    };
    let original_ref = esc_attr(ctx, &original_ref)?;
    let referer = esc_url(ctx, &referer)?;

    let url = edit::esc_textarea(&field(comment, "comment_author_url"))?;
    let url = esc_url(ctx, &url)?;
    let author = esc_attr(ctx, &edit::esc_textarea(&field(comment, "comment_author"))?)?;
    let email = esc_attr(
        ctx,
        &edit::esc_textarea(&field(comment, "comment_author_email"))?,
    )?;
    let content = lossy(&edit::esc_textarea(&field(comment, "comment_content"))?);
    let mut permalink = String::new();
    if status == b"1" && post_id > 0 {
        let link = comments::comment_link(ctx, comment).map_err(|e| e.to_string())?;
        let href = esc_url(ctx, &link)?;
        let label = esc_html(ctx, &link)?;
        writeln!(
            permalink,
            r#"<div class="inside"><div id="comment-link-box"><strong>Permalink:</strong>
<span id="sample-permalink"><a href="{href}">
{label}
</a></span></div></div>"#
        )
        .unwrap();
    }

    let status_display = match status.as_slice() {
        b"1" => "Approved",
        b"0" => "Pending",
        b"spam" => "Spam",
        _ => "",
    };
    let mut radios = String::new();
    for (index, (value, label)) in [("1", "Approved"), ("0", "Pending"), ("spam", "Spam")]
        .into_iter()
        .enumerate()
    {
        if index != 0 {
            radios.push_str("<br />\n");
        }
        let checked = if status == value.as_bytes() {
            " checked='checked'"
        } else {
            ""
        };
        write!(radios, r#"<label><input type="radio"{checked} name="comment_status" value="{value}" />{label}</label>"#).unwrap();
    }

    let datetime = field(comment, "comment_date");
    let local = wprs_php::date::parse_mysql_gmt(&datetime).ok_or("invalid comment date")?;
    let local = DateTime::from_timestamp(local, 0).ok_or("comment date out of range")?;
    let now = DateTime::from_timestamp(ctx.now(), 0).ok_or("current time out of range")?;
    let now = wprs_theme::date::site_datetime(ctx, &now.to_rfc3339()).map_err(|e| e.to_string())?;
    let submitted = local.format("%b %-d, %Y at %H:%M");
    let timestamp = timestamp_controls(local.naive_utc(), now.naive_local());

    let post = wprs_feeds::permalinks::post_row(ctx, post_id).map_err(|e| e.to_string())?;
    let mut post_link = String::new();
    if let Some(post) = &post {
        let title = post::get_the_title_of(ctx, post).map_err(|e| e.to_string())?;
        post_link = esc_html(ctx, &title)?;
        if can(ctx, b"edit_post", post_id)? {
            require_unhooked(ctx, "get_edit_post_link")?;
            let link = login::admin_url(
                ctx,
                &format!("post.php?post={post_id}&amp;action=edit"),
                "admin",
            )?;
            let link = esc_url(ctx, &link)?;
            post_link = format!("<a href='{link}'>{post_link}</a>");
        }
    }

    let parent = find_comment(ctx, parent_id)?;
    let parent_display = if let Some(parent) = &parent {
        let author = comments::comment_author(ctx, parent).map_err(|e| e.to_string())?;
        let url = comments::comment_link(ctx, parent).map_err(|e| e.to_string())?;
        format!(
            "<a href=\"{}\">{}</a>",
            esc_url(ctx, &url)?,
            esc_html(ctx, &author)?
        )
    } else {
        "None".into()
    };
    let mut parent_controls = String::new();
    if option(ctx, "thread_comments")?.to_bool() {
        let password_required = post
            .as_ref()
            .is_some_and(|p| post::post_password_required(ctx, p));
        parent_controls = parent_controls_html(ctx, comment, parent.as_ref(), password_required)?;
    }

    let mut html = format!(
        include_str!("../templates/edit_form_comment.html"),
        id = id,
        post_id = post_id,
        site = site,
        update_nonce = update_nonce,
        delete_nonce = delete_nonce,
        delete_action = delete_action,
        delete_label = delete_label,
        boxes_nonce = boxes_nonce,
        self_ref = self_ref,
        delete_ref = delete_ref,
        original_ref = original_ref,
        referer = referer,
        url = url,
        author = author,
        email = email,
        content = content,
        permalink = permalink,
        status_display = status_display,
        radios = radios,
        submitted = submitted,
        timestamp = timestamp,
        post_link = post_link,
        parent_display = parent_display,
        parent_controls = parent_controls,
    );
    if !ctx.theme_state().mobile {
        html.push_str("<script>\ntry{document.post.name.focus();}catch(e){}\n</script>\n");
    }
    Ok(html)
}

fn timestamp_controls(local: chrono::NaiveDateTime, now: chrono::NaiveDateTime) -> String {
    let mut out = String::from(
        r#"<div class="timestamp-wrap"><label><span class="screen-reader-text">Month</span><select class="form-required" id="mm" name="mm">"#,
    );
    let month = local.format("%m").to_string();
    for (i, abbreviation) in [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .into_iter()
    .enumerate()
    {
        let value = format!("{:02}", i + 1);
        let selected = if value == month {
            " selected='selected'"
        } else {
            ""
        };
        writeln!(out, r#"<option value="{value}" data-text="{abbreviation}"{selected}>{value}-{abbreviation}</option>"#).unwrap();
    }
    out.push_str("</select></label> ");
    for (name, label, pattern, size, after) in [
        ("jj", "Day", "%d", 2, ", "),
        ("aa", "Year", "%Y", 4, " at "),
        ("hh", "Hour", "%H", 2, ":"),
        ("mn", "Minute", "%M", 2, ""),
    ] {
        let value = local.format(pattern);
        write!(out, r#"<label><span class="screen-reader-text">{label}</span><input type="text" id="{name}" name="{name}" value="{value}" size="{size}" maxlength="{size}" autocomplete="off" class="form-required" inputmode="numeric" /></label>{after}"#).unwrap();
    }
    writeln!(
        out,
        r#"</div><input type="hidden" id="ss" name="ss" value="{}" />"#,
        local.format("%S")
    )
    .unwrap();
    for (name, pattern) in [
        ("mm", "%m"),
        ("jj", "%d"),
        ("aa", "%Y"),
        ("hh", "%H"),
        ("mn", "%M"),
    ] {
        for (prefix, date) in [("hidden", local), ("cur", now)] {
            writeln!(
                out,
                r#"<input type="hidden" id="{prefix}_{name}" name="{prefix}_{name}" value="{}" />"#,
                date.format(pattern)
            )
            .unwrap();
        }
    }
    out
}

fn parent_controls_html(
    ctx: &mut Ctx,
    comment: &Row,
    parent: Option<&Row>,
    password_required: bool,
) -> Result<String> {
    let id = number(comment, "comment_ID");
    let parent_id = number(comment, "comment_parent");
    let post_id = number(comment, "comment_post_ID");
    let max_depth = option(ctx, "thread_comments_depth")?.to_int();
    let prefix = ctx.table_prefix();
    let statuses = if field(comment, "comment_approved") == b"1" {
        "'1'"
    } else {
        "'1', '0'"
    };
    let post_filter = if post_id == 0 {
        String::new()
    } else {
        format!(" AND comment_post_ID = {post_id}")
    };
    let mut rows = ctx.query_rows(&format!(
        "SELECT * FROM {prefix}comments WHERE comment_type IN ('', 'comment') AND comment_approved IN ({statuses}){post_filter} ORDER BY comment_date_gmt DESC, comment_ID DESC LIMIT 100"
    )).map_err(|e| e.to_string())?;
    rows.reverse();
    let parents: HashMap<i64, i64> = rows
        .iter()
        .map(|row| (number(row, "comment_ID"), number(row, "comment_parent")))
        .collect();
    let mut children: HashMap<i64, Vec<i64>> = HashMap::new();
    for (&child, &parent) in &parents {
        children.entry(parent).or_default().push(child);
    }
    let mut level = vec![id];
    let mut descendants = HashSet::from([id]);
    let mut height = 0;
    while !level.is_empty() {
        height += 1;
        level = level
            .into_iter()
            .flat_map(|ancestor| children.get(&ancestor).into_iter().flatten().copied())
            .filter(|child| descendants.insert(*child))
            .collect();
    }
    let mut options = String::new();
    let selected = if parent_id == 0 {
        " selected='selected'"
    } else {
        ""
    };
    writeln!(
        options,
        "<option value=\"0\"{selected}>\nNone (top-level comment)\n</option>"
    )
    .unwrap();
    let mut listed = false;
    for row in &rows {
        let candidate = number(row, "comment_ID");
        if descendants.contains(&candidate) {
            continue;
        }
        let mut depth = 1;
        let mut ancestor = parents[&candidate];
        let mut seen = HashSet::from([candidate]);
        while parents.contains_key(&ancestor) && seen.insert(ancestor) {
            depth += 1;
            ancestor = parents[&ancestor];
        }
        if max_depth != 0 && depth + height > max_depth {
            continue;
        }
        let selected = candidate == parent_id;
        listed |= selected;
        let attr = if selected { " selected='selected'" } else { "" };
        options.push_str(&parent_option(ctx, row, attr, password_required)?);
    }
    if !listed && let Some(parent) = parent {
        options.push_str(&parent_option(ctx, parent, " selected", password_required)?);
    }
    Ok(format!(
        r##"<a href="#edit_comment_parent" class="edit-comment-parent hide-if-no-js"><span aria-hidden="true">Edit</span> <span class="screen-reader-text">
Edit parent comment</span></a>
<fieldset id="comment-parent-div" class="hide-if-js">
<legend class="screen-reader-text">
Parent comment</legend>
<label for="comment_parent">Parent comment</label>
<select name="comment_parent" id="comment_parent">
{options}</select>
<input type="hidden" id="hidden_comment_parent" value="{parent_id}" />
<p><a href="#edit_comment_parent" class="save-comment-parent hide-if-no-js button">OK</a>
<a href="#edit_comment_parent" class="cancel-comment-parent hide-if-no-js button-cancel">Cancel</a></p>
</fieldset>"##
    ))
}

fn parent_option(
    ctx: &mut Ctx,
    row: &Row,
    selected: &str,
    password_required: bool,
) -> Result<String> {
    require_unhooked(ctx, "comment_excerpt_length")?;
    require_unhooked(ctx, "get_comment_excerpt")?;
    let author = comments::comment_author(ctx, row).map_err(|e| e.to_string())?;
    let text = if password_required {
        b"Password protected".to_vec()
    } else {
        let mut content = field(row, "comment_content");
        for byte in &mut content {
            if matches!(*byte, b'\r' | b'\n') {
                *byte = b' ';
            }
        }
        wprs_php::tags::strip_tags(&content)
    };
    let excerpt =
        wprs_formatting::chars::wp_trim_words(ctx, &text, 20, None).map_err(|e| e.to_string())?;
    let excerpt = wprs_formatting::text::strip_all_tags::<std::convert::Infallible>(
        &Value::String(excerpt),
        true,
    )
    .map_err(|e| e.to_string())?;
    let excerpt = lossy(&excerpt);
    let clipped: String = excerpt.chars().take(50).collect();
    let (clipped, _) =
        wprs_php::pcre::preg_replace(br"/&[^;\s]{0,6}$/", b"", clipped.as_bytes(), None)
            .map_err(|e| e.to_string())?;
    let clipped = lossy(&clipped);
    let excerpt = if excerpt == clipped {
        clipped
    } else {
        format!("{}…", clipped.trim())
    };
    let label = esc_html(ctx, format!("{}: {excerpt}", lossy(&author)).as_bytes())?;
    let author = esc_attr(ctx, &author)?;
    let id = number(row, "comment_ID");
    Ok(format!(
        "<option value='{id}' data-author='{author}'{selected}>{label}</option>\n"
    ))
}

fn posted(request: &Request, name: &str) -> Option<Vec<u8>> {
    match request.post.get_bytes(name.as_bytes()) {
        Some(Value::String(bytes)) => Some(bytes.clone()),
        _ => None,
    }
}

fn posted_int(request: &Request, name: &str) -> i64 {
    Value::String(posted(request, name).unwrap_or_default()).to_int()
}

fn changed_date(request: &Request) -> Option<Vec<u8>> {
    let edit_date = posted(request, "edit_date").is_some_and(|v| Value::String(v).to_bool())
        || ["aa", "mm", "jj", "hh", "mn"].iter().any(|unit| {
            let old = posted(request, &format!("hidden_{unit}"));
            old.as_ref().is_some_and(|v| !v.is_empty() && v != b"0") && old != posted(request, unit)
        });
    if !edit_date {
        return posted(request, "comment_date");
    }
    let year = posted_int(request, "aa");
    let month = posted_int(request, "mm");
    let day = posted_int(request, "jj").min(31);
    let wrap = |unit, range| {
        let value = posted_int(request, unit);
        if value >= range { value - range } else { value }
    };
    let hour = wrap("hh", 24);
    let minute = wrap("mn", 60);
    let second = wrap("ss", 60);
    Some(format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}").into_bytes())
}

fn validate_parent(
    ctx: &mut Ctx,
    comment: &Row,
    parent_id: i64,
    status: &[u8],
) -> Result<Option<&'static str>> {
    if parent_id == 0 || parent_id == number(comment, "comment_parent") {
        return Ok(None);
    }
    if !option(ctx, "thread_comments")?.to_bool() {
        return Ok(Some(
            "The comment parent cannot be changed because threaded comments are disabled.",
        ));
    }
    let id = number(comment, "comment_ID");
    if id == parent_id {
        return Ok(Some("A comment cannot be a reply to itself."));
    }
    let Some(parent) = find_comment(ctx, parent_id)? else {
        return Ok(Some("Invalid parent comment."));
    };
    let parent_status = field(&parent, "comment_approved");
    if number(&parent, "comment_post_ID") != number(comment, "comment_post_ID")
        || field(&parent, "comment_type") != field(comment, "comment_type")
        || matches!(parent_status.as_slice(), b"spam" | b"trash")
        || (matches!(status, b"1" | b"approve") && parent_status != b"1")
    {
        return Ok(Some("Invalid parent comment."));
    }
    let mut seen = HashSet::new();
    let mut current = parent;
    let mut depth = 1;
    while seen.insert(number(&current, "comment_ID")) {
        let ancestor_id = number(&current, "comment_parent");
        if ancestor_id == 0 {
            break;
        }
        if ancestor_id == id {
            return Ok(Some(
                "A comment cannot be a reply to one of its own replies.",
            ));
        }
        depth += 1;
        let Some(ancestor) = find_comment(ctx, ancestor_id)? else {
            break;
        };
        current = ancestor;
    }
    let max_depth = option(ctx, "thread_comments_depth")?.to_int();
    if max_depth != 0 {
        let prefix = ctx.table_prefix();
        let mut height = 1;
        let mut ids = vec![id];
        while !ids.is_empty() && depth + height <= max_depth {
            let list = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
            ids = ctx
                .query_rows(&format!(
                    "SELECT comment_ID FROM {prefix}comments WHERE comment_parent IN ({list})"
                ))
                .map_err(|e| e.to_string())?
                .iter()
                .map(|row| number(row, "comment_ID"))
                .collect();
            if !ids.is_empty() {
                height += 1;
            }
        }
        if depth + height > max_depth {
            return Ok(Some(
                "The comment cannot be moved there because it or its replies would exceed the maximum threading depth.",
            ));
        }
    }
    Ok(None)
}

pub(super) fn save(ctx: &mut Ctx, admin: &mut Admin, request: &Request) -> Result<Response> {
    let id = absint(&posted(request, "comment_ID").unwrap_or_default());
    let post_id = absint(&posted(request, "comment_post_ID").unwrap_or_default());
    require_unhooked(ctx, "check_admin_referer")?;
    if !verify_nonce(ctx, request, &format!("update-comment_{id}"))? {
        let referer = nonce_ays_referer(ctx, request);
        return nonce_ays(ctx, admin, referer.as_deref());
    }
    let die = |ctx: &mut Ctx, message| screens::die(ctx, admin, message, None, 500);
    if !can(ctx, b"edit_comment", posted_int(request, "comment_ID"))? {
        return die(
            ctx,
            "Sorry, you are not allowed to edit comments on this post.",
        );
    }
    let Some(comment) = find_comment(ctx, id)? else {
        return die(ctx, "Invalid comment ID.");
    };
    let post_override = posted(request, "comment_post_ID").map(|v| Value::String(v).to_int());
    if let Some(post_id) = post_override
        && post_id != 0
        && wprs_feeds::permalinks::post_row(ctx, post_id)
            .map_err(|e| e.to_string())?
            .is_none()
    {
        return die(ctx, "Invalid post ID.");
    }
    let approved =
        posted(request, "comment_status").or_else(|| posted(request, "comment_approved"));
    let parent = posted(request, "comment_parent").map(|v| Value::String(v).to_int());
    if let Some(parent) = parent {
        let status = approved
            .clone()
            .unwrap_or_else(|| field(&comment, "comment_approved"));
        if let Some(message) = validate_parent(ctx, &comment, parent, &status)? {
            return die(ctx, message);
        }
    }
    let redirect = posted(request, "referredby")
        .filter(|v| Value::String(v.clone()).to_bool())
        .unwrap_or_else(|| format!("edit-comments.php?p={post_id}").into_bytes());
    update_admin_comment(
        ctx,
        &AdminCommentUpdate {
            id,
            post_id: post_override,
            author: posted(request, "newcomment_author")
                .or_else(|| posted(request, "comment_author")),
            email: posted(request, "newcomment_author_email")
                .or_else(|| posted(request, "comment_author_email")),
            url: posted(request, "newcomment_author_url")
                .or_else(|| posted(request, "comment_author_url")),
            content: posted(request, "content").or_else(|| posted(request, "comment_content")),
            approved,
            parent,
            date: changed_date(request),
        },
    )?;
    let mut location = redirect;
    location.extend_from_slice(format!("#comment-{id}").as_bytes());
    let location = apply_filters(
        ctx,
        "comment_edit_redirect",
        Value::String(location),
        &[Value::Int(id)],
    );
    let Value::String(location) = location else {
        return super::super::unsupported("a non-string comment edit redirect");
    };
    let headers = page::response_headers(ctx, admin)?;
    login::redirect(ctx, headers, location, 302)
}
