//! wp-admin/revision.php with wp-admin/includes/revision.php
//! (wp_get_revision_ui_diff, wp_prepare_revisions_for_js and
//! wp_print_revision_templates), wp_restore_post_revision() and
//! wp_ajax_get_revision_diffs().
use super::options::Request;
use super::page::{self, Admin, esc_html, esc_url, lossy, nonce, option};
use super::routes::Screen;
use super::{Result, require_unhooked, text, unsupported};
use crate::Ctx;
use serde_json::{Map, Value as Json};
use wprs_feeds::Response;
use wprs_php::Value;
use wprs_query::{QueryContext as _, Row};
use wprs_rest::RestContext as _;

const TEMPLATES: &str = include_str!("templates/revision.html");

const FIELDS: [(&str, &str); 3] = [
    ("post_title", "Title"),
    ("post_content", "Content"),
    ("post_excerpt", "Excerpt"),
];

fn field(row: &Row, name: &str) -> Vec<u8> {
    wprs_feeds::content::field(row, name)
}

fn int(row: &Row, name: &str) -> i64 {
    text(&field(row, name)).to_int()
}

fn can(ctx: &mut Ctx, cap: &str, id: i64) -> Result<bool> {
    wprs_auth::capabilities::current_user_can(ctx, cap.as_bytes(), &[Value::Int(id)])
        .map_err(|e| e.to_string())
}

fn get_post(ctx: &mut Ctx, id: i64) -> Result<Option<Row>> {
    wprs_theme::comments::get_post(ctx, id).map_err(|e| e.to_string())
}

/// wp_get_post_revision(): the post when it is a revision.
fn get_revision(ctx: &mut Ctx, id: i64) -> Result<Option<Row>> {
    Ok(get_post(ctx, id)?.filter(|p| field(p, "post_type") == b"revision"))
}

/// wp_is_post_autosave().
fn is_autosave(revision: &Row) -> bool {
    let marker = format!("{}-autosave", int(revision, "post_parent"));
    field(revision, "post_name")
        .windows(marker.len())
        .any(|w| w == marker.as_bytes())
}

/// wp_revisions_enabled() for posts and pages under the default
/// WP_POST_REVISIONS; other post types refuse.
fn revisions_enabled(ctx: &mut Ctx, post: &Row) -> Result<bool> {
    let ty = lossy(&field(post, "post_type"));
    if ty != "post" && ty != "page" {
        return unsupported("revisions of post types other than posts and pages");
    }
    if let Some(name) = ctx.unported_write_constant() {
        return unsupported(&format!("revisions with {name} configured"));
    }
    require_unhooked(ctx, "wp_revisions_to_keep")?;
    require_unhooked(ctx, &format!("wp_{ty}_revisions_to_keep"))?;
    Ok(true)
}

/// wp_get_post_revisions( $id, array( 'order' => 'ASC' ) ).
fn revisions_asc(ctx: &mut Ctx, parent: i64) -> Result<Vec<Row>> {
    let p = ctx.table_prefix();
    ctx.query_rows(&format!(
        "SELECT {p}posts.* FROM {p}posts WHERE 1=1 AND {p}posts.post_parent = {parent} AND {p}posts.post_type = 'revision' AND (({p}posts.post_status = 'inherit')) ORDER BY {p}posts.post_date ASC, {p}posts.ID ASC"
    ))
    .map_err(|e| e.to_string())
}

/// strtotime() of a MySQL datetime read as UTC.
fn strtotime(value: &[u8]) -> Result<i64> {
    if value == b"0000-00-00 00:00:00" {
        return Ok(-62_169_984_000);
    }
    wprs_php::date::parse_mysql_gmt(value)
        .ok_or_else(|| format!("unparseable post date {}", lossy(value)))
}

/// date_i18n( $format, strtotime( $local ) ): the stored local time in the
/// given format (English month names).
fn date_i18n(ctx: &mut Ctx, format: &str, local: &[u8]) -> Result<String> {
    require_unhooked(ctx, "wp_date")?;
    require_unhooked(ctx, "date_i18n")?;
    wprs_php::date::gmdate(format, strtotime(local)?).ok_or_else(|| format!("date format {format}"))
}

/// get_edit_post_link( $id, $context ) for a post or page.
fn edit_link(ctx: &mut Ctx, id: i64, display: bool) -> Result<String> {
    require_unhooked(ctx, "get_edit_post_link")?;
    let amp = if display { "&amp;" } else { "&" };
    let url =
        crate::login::admin_url(ctx, &format!("post.php?post={id}{amp}action=edit"), "admin")?;
    Ok(lossy(&url))
}

/// get_the_author_meta( 'display_name', $user ).
fn display_name(ctx: &mut Ctx, user: i64) -> Result<String> {
    require_unhooked(ctx, "get_the_author_display_name")?;
    let p = ctx.table_prefix();
    let name = ctx
        .query_column(&format!(
            "SELECT display_name FROM {p}users WHERE ID = {user}"
        ))
        .map_err(|e| e.to_string())?
        .into_iter()
        .next()
        .unwrap_or_default();
    match String::from_utf8(name) {
        Ok(name) => Ok(name),
        Err(_) => unsupported("display names that are not UTF-8"),
    }
}

fn utf8(value: Vec<u8>) -> Result<String> {
    String::from_utf8(value).or_else(|_| unsupported("revision text that is not UTF-8"))
}

/// wp_get_revision_ui_diff( $post, $compare_from, $compare_to ). `from` is
/// None for a falsy argument; ids that load nothing give false.
pub(crate) fn ui_diff(ctx: &mut Ctx, post_id: i64, from: Option<i64>, to: i64) -> Result<Json> {
    let Some(post) = get_post(ctx, post_id)? else {
        return Ok(Json::Bool(false));
    };
    let mut from = match from {
        None => None,
        Some(id) => match get_post(ctx, id)? {
            Some(row) => Some(row),
            None => return Ok(Json::Bool(false)),
        },
    };
    // get_post( 0 ) reads the global post, which is unset here.
    let Some(mut to) = get_post(ctx, to)? else {
        return Ok(Json::Bool(false));
    };
    let pid = int(&post, "ID");
    if let Some(f) = &from
        && int(f, "post_parent") != pid
        && int(f, "ID") != pid
    {
        return Ok(Json::Bool(false));
    }
    if int(&to, "post_parent") != pid && int(&to, "ID") != pid {
        return Ok(Json::Bool(false));
    }
    if let Some(f) = from.take() {
        if strtotime(&field(&f, "post_date_gmt"))? > strtotime(&field(&to, "post_date_gmt"))? {
            from = Some(std::mem::replace(&mut to, f));
        } else {
            from = Some(f);
        }
    }
    for hook in [
        "_wp_post_revision_fields",
        "revision_text_diff_options",
        "wp_get_revision_ui_diff",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let no_title = |row: &Row| -> Vec<u8> {
        let title = field(row, "post_title");
        if title.is_empty() {
            b"(no title)".to_vec()
        } else {
            title
        }
    };
    let mut out = Vec::new();
    for (name, label) in FIELDS {
        require_unhooked(ctx, &format!("_wp_post_revision_field_{name}"))?;
        let value = |row: &Row| {
            if name == "post_title" {
                no_title(row)
            } else {
                field(row, name)
            }
        };
        let content_from = from.as_ref().map(value).unwrap_or_default();
        let content_to = value(&to);
        let mut diff = utf8(super::text_diff::wp_text_diff(
            ctx,
            &content_from,
            &content_to,
        )?)?;
        if diff.is_empty() && name == "post_title" {
            let Some(f) = &from else {
                return unsupported("title fallbacks without a revision to compare from");
            };
            let left = esc_html(ctx, &no_title(f))?;
            let right = esc_html(ctx, &no_title(&to))?;
            diff = format!(
                "<table class=\"diff\"><colgroup><col class=\"content diffsplit left\"><col class=\"content diffsplit middle\"><col class=\"content diffsplit right\"></colgroup><tbody><tr><td>{left}</td><td></td><td>{right}</td></tr></tbody></table>"
            );
        }
        if !diff.is_empty() {
            let mut entry = Map::new();
            entry.insert("id".into(), Json::String(name.into()));
            entry.insert("name".into(), Json::String(label.into()));
            entry.insert("diff".into(), Json::String(diff));
            out.push(Json::Object(entry));
        }
    }
    Ok(Json::Array(out))
}

/// wp_prepare_revisions_for_js( $post, $selected_revision_id, $from ), as
/// wp_localize_script() prints it (top-level scalars as strings).
fn prepare_for_js(ctx: &mut Ctx, post: &Row, selected: i64, from: Option<i64>) -> Result<Json> {
    let post_id = int(post, "ID");
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    let revisions = revisions_asc(ctx, post_id)?;
    for hook in ["wp_prepare_revision_for_js", "human_time_diff"] {
        require_unhooked(ctx, hook)?;
    }
    let show_avatars = option(ctx, "show_avatars")?.to_bool();
    let can_restore = can(ctx, "edit_post", post_id)?;
    let title = utf8(wprs_feeds::content::get_the_title(ctx, post).map_err(|e| e.to_string())?)?;
    let mut authors: Vec<(i64, Json)> = Vec::new();
    let mut entries: Vec<(i64, Map<String, Json>)> = Vec::new();
    let mut current_id = 0i64;
    let post_modified_gmt = field(post, "post_modified_gmt");
    for revision in &revisions {
        let id = int(revision, "ID");
        let modified = field(revision, "post_modified");
        let modified_gmt = strtotime(&field(revision, "post_modified_gmt"))?;
        let restore = if can_restore {
            let url = lossy(&crate::login::admin_url(ctx, "revision.php", "admin")?);
            let token = nonce(ctx, &format!("restore-post_{id}"))?;
            Json::String(format!(
                "{url}?revision={id}&action=restore&_wpnonce={token}"
            ))
        } else {
            Json::Bool(false)
        };
        let author = int(revision, "post_author");
        if !authors.iter().any(|(a, _)| *a == author) {
            let avatar = if show_avatars {
                utf8(
                    wprs_theme::comments::get_user_avatar(ctx, author, 32, b"", b"")
                        .map_err(|e| e.to_string())?,
                )?
            } else {
                String::new()
            };
            let name = display_name(ctx, author)?;
            let mut card = Map::new();
            card.insert("id".into(), Json::from(author));
            card.insert("avatar".into(), Json::String(avatar));
            card.insert("name".into(), Json::String(name));
            authors.push((author, Json::Object(card)));
        }
        let autosave = is_autosave(revision);
        let mut current = !autosave && field(revision, "post_modified_gmt") == post_modified_gmt;
        if current && current_id != 0 {
            // Several revisions with the post's modified time: the highest ID.
            if current_id < id {
                if let Some((_, e)) = entries.iter_mut().find(|(k, _)| *k == current_id) {
                    e.insert("current".into(), Json::Bool(false));
                }
                current_id = id;
            } else {
                current = false;
            }
        } else if current {
            current_id = id;
        }
        let card = authors
            .iter()
            .find(|(a, _)| *a == author)
            .map(|(_, c)| c.clone())
            .unwrap_or(Json::Null);
        let mut data = Map::new();
        data.insert("id".into(), Json::from(id));
        data.insert("title".into(), Json::String(title.clone()));
        data.insert("author".into(), card);
        data.insert(
            "date".into(),
            Json::String(date_i18n(ctx, "M j, Y @ H:i", &modified)?),
        );
        data.insert(
            "dateShort".into(),
            Json::String(date_i18n(ctx, "j M Y @ H:i", &modified)?),
        );
        data.insert(
            "timeAgo".into(),
            Json::String(format!(
                "{} ago",
                super::themes::human_time_diff(now - modified_gmt)
            )),
        );
        data.insert("autosave".into(), Json::Bool(autosave));
        data.insert("current".into(), Json::Bool(current));
        data.insert("restoreUrl".into(), restore);
        match entries.iter_mut().find(|(k, _)| *k == id) {
            Some((_, e)) => *e = data,
            None => entries.push((id, data)),
        }
    }
    let Some(last) = revisions.last() else {
        return unsupported("revision screens of posts without revisions");
    };
    // A single revision: the post itself joins as the current one.
    if entries.len() == 1 {
        let author = int(last, "post_author");
        let card = authors
            .iter()
            .find(|(a, _)| *a == author)
            .map(|(_, c)| c.clone())
            .unwrap_or(Json::Null);
        let modified = field(post, "post_modified");
        let mut data = Map::new();
        data.insert("id".into(), Json::from(post_id));
        data.insert("title".into(), Json::String(title.clone()));
        data.insert("author".into(), card);
        data.insert(
            "date".into(),
            Json::String(date_i18n(ctx, "M j, Y @ H:i", &modified)?),
        );
        data.insert(
            "dateShort".into(),
            Json::String(date_i18n(ctx, "j M @ H:i", &modified)?),
        );
        data.insert(
            "timeAgo".into(),
            Json::String(format!(
                "{} ago",
                super::themes::human_time_diff(now - strtotime(&post_modified_gmt)?)
            )),
        );
        data.insert("autosave".into(), Json::Bool(false));
        data.insert("current".into(), Json::Bool(true));
        data.insert("restoreUrl".into(), Json::Bool(false));
        entries.push((post_id, data));
        current_id = post_id;
    }
    // No current revision: the newest one that is not an autosave.
    if current_id == 0 {
        let last_id = int(last, "ID");
        let last_autosave = entries
            .iter()
            .find(|(k, _)| *k == last_id)
            .is_some_and(|(_, e)| e.get("autosave") == Some(&Json::Bool(true)));
        current_id = if last_autosave {
            match entries
                .iter()
                .rev()
                .find(|(_, e)| e.get("autosave") != Some(&Json::Bool(true)))
            {
                Some((k, _)) => *k,
                None => return unsupported("revision screens where every revision is an autosave"),
            }
        } else {
            last_id
        };
        if let Some((_, e)) = entries.iter_mut().find(|(k, _)| *k == current_id) {
            e.insert("current".into(), Json::Bool(true));
        }
    }
    let compare_two = from.is_some();
    let from = match from {
        Some(from) => from,
        None => match entries.iter().position(|(k, _)| *k == selected) {
            Some(found) if found > 0 => entries[found - 1].0,
            _ => 0,
        },
    };
    let fields = ui_diff(ctx, post_id, (from != 0).then_some(from), selected)?;
    let mut diff = Map::new();
    diff.insert("id".into(), Json::String(format!("{from}:{selected}")));
    diff.insert("fields".into(), fields);
    let base = lossy(&crate::login::admin_url(ctx, "revision.php", "admin")?);
    let base_path = match base.find("://") {
        Some(i) => base[i + 3..]
            .find('/')
            .map_or(String::new(), |j| base[i + 3 + j..].to_string()),
        None => return unsupported("relative admin URLs"),
    };
    let mut out = Map::new();
    out.insert("postId".into(), Json::String(post_id.to_string()));
    out.insert(
        "nonce".into(),
        Json::String(nonce(ctx, "revisions-ajax-nonce")?),
    );
    out.insert(
        "revisionData".into(),
        Json::Array(
            entries
                .iter()
                .map(|(_, e)| Json::Object(e.clone()))
                .collect(),
        ),
    );
    out.insert("to".into(), Json::String(selected.to_string()));
    out.insert("from".into(), Json::String(from.to_string()));
    out.insert("diffData".into(), Json::Array(vec![Json::Object(diff)]));
    out.insert("baseUrl".into(), Json::String(base_path));
    out.insert(
        "compareTwoMode".into(),
        Json::String(u8::from(compare_two).to_string()),
    );
    out.insert(
        "revisionIds".into(),
        Json::Array(entries.iter().map(|(k, _)| Json::from(*k)).collect()),
    );
    Ok(Json::Object(out))
}

/// `$_REQUEST[ $name ]` as revision.php reads its integer arguments: absint()
/// of a non-empty value (`numeric` also requires is_numeric()).
fn int_arg(request: &Request, name: &str, numeric: bool) -> Result<Option<i64>> {
    match request.request_value(name) {
        None => Ok(None),
        Some(Value::String(s)) => {
            let value = Value::String(s);
            if !value.to_bool() || (numeric && value.numeric_value().is_none()) {
                return Ok(None);
            }
            Ok(Some(wprs_php::absint(&value).to_int()))
        }
        Some(_) => unsupported("array revision.php arguments"),
    }
}

fn redirect(ctx: &mut Ctx, admin: &Admin, location: String) -> Result<Response> {
    let headers = page::response_headers(ctx, admin)?;
    crate::login::redirect(ctx, headers, location.into_bytes(), 302)
}

/// The screens this module serves.
pub(crate) const SCREENS: &[Screen] = &[Screen::get("revision.php", |ctx, _, query| {
    serve(ctx, query)
})];

pub(crate) fn serve(ctx: &mut Ctx, query: &str) -> Result<Response> {
    let request = Request::parse(ctx, query)?;
    let mut admin = match super::screens::bootstrap(ctx, "revision.php", "")? {
        Ok(admin) => admin,
        Err(denied) => return Ok(denied),
    };
    let revision_id = int_arg(&request, "revision", false)?.unwrap_or(0);
    let action = match request.request_value("action") {
        None => Vec::new(),
        Some(Value::String(s))
            if s.iter()
                .all(|b| b.is_ascii_alphanumeric() || *b == b'-' || *b == b'_') =>
        {
            s
        }
        Some(_) => return unsupported("revision.php actions needing sanitize_text_field"),
    };
    let from = int_arg(&request, "from", true)?;
    let to = int_arg(&request, "to", true)?;
    let revision_id = if revision_id == 0 {
        to.unwrap_or(0)
    } else {
        revision_id
    };
    if action == b"restore" {
        let location = restore(ctx, &admin, &request, revision_id)?;
        return match location {
            Restore::Redirect(location) => redirect(ctx, &admin, location),
            Restore::Page(response) => Ok(response),
        };
    }
    let Some(revision) = get_revision(ctx, revision_id)? else {
        return redirect(ctx, &admin, "edit.php".into());
    };
    let parent = int(&revision, "post_parent");
    let Some(post) = get_post(ctx, parent)? else {
        return redirect(ctx, &admin, "edit.php".into());
    };
    if !can(ctx, "read_post", int(&revision, "ID"))? || !can(ctx, "edit_post", parent)? {
        return redirect(ctx, &admin, "edit.php".into());
    }
    if !revisions_enabled(ctx, &post)? && !is_autosave(&revision) {
        let ty = lossy(&field(&post, "post_type"));
        return redirect(ctx, &admin, format!("edit.php?post_type={ty}"));
    }
    if field(&post, "post_type").is_empty() {
        return redirect(ctx, &admin, "edit.php".into());
    }
    let link = edit_link(ctx, parent, true)?;
    let link = esc_url(ctx, link.as_bytes())?;
    let title = super::edit::draft_or_post_title(ctx, &post)?;
    let h1 = format!("Compare Revisions of &#8220;<a href=\"{link}\">{title}</a>&#8221;");
    let back = format!("<a href=\"{link}\">&larr; Go to editor</a>");
    admin.title = "Revisions".into();
    let ty = lossy(&field(&post, "post_type"));
    admin.parent_file = if ty != "post" {
        format!("edit.php?post_type={ty}")
    } else {
        "edit.php".into()
    };
    admin.submenu_file = Some(admin.parent_file.clone());
    admin.enqueue_script("revisions")?;
    let settings = prepare_for_js(ctx, &post, revision_id, from)?;
    admin.scripts.localize_raw(
        "revisions",
        "_wpRevisionsSettings",
        &page::php_json(&settings),
    );
    admin.screen.add_help(("revisions-overview".into(), "Overview".into(), "<p>This screen is used for managing your content revisions.</p><p>Revisions are saved copies of your post or page, which are periodically created as you update your content. The red text on the left shows the content that was removed. The green text on the right shows the content that was added.</p><p>From this screen you can review, compare, and restore revisions:</p><ul><li>To navigate between revisions, <strong>drag the slider handle left or right</strong> or <strong>use the Previous or Next buttons</strong>.</li><li>Compare two different revisions by <strong>selecting the &#8220;Compare any two revisions&#8221; box</strong> to the side.</li><li>To restore a revision, <strong>click Restore This Revision</strong>.</li></ul>".into()));
    admin.screen.set_help_sidebar("<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/revisions/\">Revisions Management</a></p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>".into());
    let menu_html = super::menu::output(ctx, &mut admin)?;
    let mut body = page::header(ctx, &mut admin, &menu_html)?;
    let locked = super::edit::check_post_lock(ctx, parent, admin.user_id)?.is_some();
    let lock = if locked {
        "disabled=\"disabled\""
    } else {
        "<# if ( data.attributes.current ) { #>\n\t\t\t\t\t\t\tdisabled=\"disabled\"\n\t\t\t\t\t\t<# } #>"
    };
    body.extend(
        format!("\n<div class=\"wrap\">\n\t<h1 class=\"long-header\">{h1}</h1>\n\t{back}</div>\n")
            .into_bytes(),
    );
    body.extend(TEMPLATES.replace("{{lock}}", lock).into_bytes());
    body.extend(page::footer(ctx, &mut admin)?);
    let headers = page::response_headers(ctx, &admin)?;
    Ok(Response {
        status: 200,
        headers,
        body,
    })
}

enum Restore {
    Redirect(String),
    Page(Response),
}

/// revision.php's 'restore' action.
fn restore(ctx: &mut Ctx, admin: &Admin, request: &Request, revision_id: i64) -> Result<Restore> {
    let edit = || Ok(Restore::Redirect("edit.php".into()));
    let Some(revision) = get_revision(ctx, revision_id)? else {
        return edit();
    };
    let parent = int(&revision, "post_parent");
    if !can(ctx, "edit_post", parent)? {
        return edit();
    }
    let Some(post) = get_post(ctx, parent)? else {
        return edit();
    };
    if !revisions_enabled(ctx, &post)? && !is_autosave(&revision) {
        let ty = lossy(&field(&post, "post_type"));
        return Ok(Restore::Redirect(format!("edit.php?post_type={ty}")));
    }
    if super::edit::check_post_lock(ctx, parent, admin.user_id)?.is_some() {
        return edit();
    }
    let id = int(&revision, "ID");
    if let Some(page) = super::terms::check_admin_referer(
        ctx,
        admin,
        request,
        &format!("restore-post_{id}"),
        "_wpnonce",
    )? {
        return Ok(Restore::Page(page));
    }
    // wp_restore_post_revision( $revision->ID ).
    require_unhooked(ctx, "_wp_post_revision_fields")?;
    let p = ctx.table_prefix();
    if !ctx
        .query_column(&format!(
            "SELECT meta_id FROM {p}postmeta WHERE post_id IN ({parent}, {id}) AND meta_key = 'footnotes' LIMIT 1"
        ))
        .map_err(|e| e.to_string())?
        .is_empty()
    {
        return unsupported("restoring revisioned footnotes");
    }
    let fields = FIELDS
        .iter()
        .map(|(name, _)| (*name, field(&revision, name)))
        .collect();
    let saved = wprs_rest::wp_update_post_fields(ctx, parent, fields).map_err(|e| e.to_string())?;
    if saved.is_ok() {
        // update_post_meta( $post_id, '_edit_last', get_current_user_id() ).
        wprs_rest::media_writes::set_meta(
            ctx,
            parent,
            "_edit_last",
            &Value::String(admin.user_id.to_string().into_bytes()),
        )
        .map_err(|e| e.to_string())?;
        // wp_restore_post_revision: wp_restore_post_revision_meta() finds
        // no revisioned meta (checked above).
        require_unhooked(ctx, "wp_restore_post_revision")?;
    }
    let link = edit_link(ctx, parent, false)?;
    Ok(Restore::Redirect(format!("{link}&message=5&revision={id}")))
}

/// wp_ajax_get_revision_diffs().
pub(crate) fn ajax_diffs(ctx: &mut Ctx, request: &Request) -> Result<Json> {
    let error = || {
        let mut m = Map::new();
        m.insert("success".into(), Json::Bool(false));
        Ok(Json::Object(m))
    };
    let post_id = match request.request_value("post_id") {
        Some(Value::String(s)) => text(&s).to_int(),
        None => 0,
        Some(_) => return unsupported("array post IDs"),
    };
    let Some(post) = get_post(ctx, post_id)? else {
        return error();
    };
    let post_id = int(&post, "ID");
    if !can(ctx, "edit_post", post_id)? {
        return error();
    }
    let p = ctx.table_prefix();
    if ctx
        .query_column(&format!(
            "SELECT ID FROM {p}posts WHERE post_parent = {post_id} AND post_type = 'revision' AND post_status = 'inherit' LIMIT 1"
        ))
        .map_err(|e| e.to_string())?
        .is_empty()
    {
        return error();
    }
    let Some(Value::Array(compare)) = request.request_value("compare") else {
        return unsupported("revision diff requests without a compare list");
    };
    let mut out = Vec::new();
    for (_, key) in compare.iter() {
        let Value::String(key) = key else {
            return unsupported("nested compare keys");
        };
        let mut parts = key.splitn(2, |b| *b == b':');
        let from = parts.next().unwrap_or_default().to_vec();
        let Some(to) = parts.next() else {
            return unsupported("compare keys without a colon");
        };
        if to.contains(&b':') {
            // explode() keeps splitting; list() takes the first two.
            return unsupported("compare keys with several colons");
        }
        let from = text(&from);
        let from = from.to_bool().then(|| from.to_int());
        let fields = ui_diff(ctx, post_id, from, text(to).to_int())?;
        let mut entry = Map::new();
        entry.insert("id".into(), Json::String(utf8(key.clone())?));
        entry.insert("fields".into(), fields);
        out.push(Json::Object(entry));
    }
    let mut m = Map::new();
    m.insert("success".into(), Json::Bool(true));
    m.insert("data".into(), Json::Array(out));
    Ok(Json::Object(m))
}
