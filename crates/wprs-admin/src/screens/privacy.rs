//! wp-admin/options-privacy.php (Settings > Privacy) and
//! wp-admin/privacy-policy-guide.php (Privacy Policy Guide).
use super::options::Request;
use super::page::{self, Admin, esc_url, option};
use super::profile::nonce_field;
use super::routes::Screen;
use super::{Result, menu, require_unhooked, unsupported};
use crate::{Ctx, login};
use wprs_feeds::Response;
use wprs_php::Value;
use wprs_query::{QueryContext as _, Row};

pub(crate) const SCREENS: &[Screen] = &[Screen::get("privacy-policy-guide.php", serve_guide)];

/// Standalone wp-admin/privacy-policy-guide.php screen.
fn serve_guide(ctx: &mut Ctx, pagenow: &'static str, _query: &str) -> Result<Response> {
    let mut admin = match super::screens::bootstrap(ctx, pagenow, "")? {
        Ok(admin) => admin,
        Err(denied) => return Ok(denied),
    };
    if !admin.can(ctx, "manage_privacy_options")? {
        return super::screens::die(
            ctx,
            &admin,
            "Sorry, you are not allowed to manage privacy options on this site.",
            None,
            500,
        );
    }
    admin.title = "Privacy Policy Guide".into();
    admin.admin_body_class = " privacy-settings ".into();
    admin.enqueue_script("privacy-tools")?;
    let menu_html = menu::output(ctx, &mut admin)?;
    let mut body = page::header(ctx, &mut admin, &menu_html)?;
    body.extend(render_guide(ctx)?.into_bytes());
    body.extend(page::footer(ctx, &mut admin)?);
    let headers = page::response_headers(ctx, &admin)?;
    Ok(Response {
        status: 200,
        headers,
        body,
    })
}

fn field(row: &Row, name: &str) -> Vec<u8> {
    wprs_feeds::content::field(row, name)
}

fn post_row(ctx: &mut Ctx, id: i64) -> Result<Option<Row>> {
    if id <= 0 {
        return Ok(None);
    }
    let p = ctx.table_prefix();
    Ok(ctx
        .query_rows(&format!("SELECT * FROM {p}posts WHERE ID = {id} LIMIT 1"))
        .map_err(|e| e.to_string())?
        .into_iter()
        .next())
}

/// options-privacy.php up to admin-header.php. Err(response) is a die page.
pub(crate) fn prepare(
    ctx: &mut Ctx,
    admin: &mut Admin,
    query: &str,
) -> Result<std::result::Result<bool, Response>> {
    let request = Request::parse(ctx, query)?;
    if !admin.can(ctx, "manage_privacy_options")? {
        return Ok(Err(super::screens::die(
            ctx,
            admin,
            "Sorry, you are not allowed to manage privacy options on this site.",
            None,
            500,
        )?));
    }
    if request
        .get
        .get(&wprs_php::Key::from_bytes(b"page".to_vec()))
        .is_some()
    {
        return Ok(Err(super::screens::access_denied(ctx)?));
    }
    let guide = matches!(
        request.get.get(&wprs_php::Key::from_bytes(b"tab".to_vec())),
        Some(Value::String(t)) if t == b"policyguide"
    );
    admin.settings_updated = request
        .get
        .get(&wprs_php::Key::from_bytes(b"settings-updated".to_vec()))
        .is_some_and(Value::to_bool);
    if guide {
        // privacy-policy-guide.php: no help tabs and no parent file.
        admin.title = "Privacy Policy Guide".into();
        admin.admin_body_class = " privacy-settings ".into();
        admin.enqueue_script("privacy-tools")?;
        return Ok(Ok(true));
    }
    for hook in ["wp_dropdown_pages", "get_pages", "list_pages", "page_link"] {
        require_unhooked(ctx, hook)?;
    }
    admin.title = "Privacy".into();
    admin.admin_body_class = " privacy-settings ".into();
    admin.screen.add_help((
        "overview".into(),
        "Overview".into(),
        "<p>The Privacy screen lets you either build a new privacy-policy page or choose one you already have to show.</p><p>This screen includes suggestions to help you write your own privacy policy. However, it is your responsibility to use these resources correctly, to provide the information required by your privacy policy, and to keep this information current and accurate.</p>".into(),
    ));
    admin.screen.set_help_sidebar("<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/settings-privacy-screen/\">Documentation on Privacy Settings</a></p>".into());
    let action = match request
        .post
        .get(&wprs_php::Key::from_bytes(b"action".to_vec()))
    {
        None => Vec::new(),
        Some(Value::String(a)) => a.clone(),
        Some(_) => return unsupported("array privacy actions"),
    };
    if !action.is_empty() {
        if !action
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return unsupported("privacy actions outside plain identifiers");
        }
        let action = super::page::lossy(&action);
        if let Some(response) =
            super::terms::check_admin_referer(ctx, admin, &request, &action, "_wpnonce")?
        {
            return Ok(Err(response));
        }
        match action.as_str() {
            "set-privacy-page" => set_privacy_page(ctx, admin, &request)?,
            "create-privacy-page" => {
                return create_privacy_page(ctx, admin).map(Err);
            }
            _ => {}
        }
    }
    // A selected page that is missing or trashed.
    let id = option(ctx, "wp_page_for_privacy_policy")?.to_int();
    if id != 0 {
        match post_row(ctx, id)? {
            None => admin.settings_errors.push((
                "page_for_privacy_policy".into(),
                "The currently selected Privacy Policy page does not exist. Please create or select a new page.".into(),
                "error".into(),
            )),
            Some(page) if field(&page, "post_status") == b"trash" => admin.settings_errors.push((
                "page_for_privacy_policy".into(),
                "The currently selected Privacy Policy page is in the Trash. Please create or select a new Privacy Policy page or <a href=\"edit.php?post_status=trash&post_type=page\">restore the current page</a>.".into(),
                "error".into(),
            )),
            Some(_) => {}
        }
    }
    admin.parent_file = "options-general.php".into();
    admin.enqueue_script("privacy-tools")?;
    Ok(Ok(false))
}

/// The set-privacy-page action.
fn set_privacy_page(ctx: &mut Ctx, admin: &mut Admin, request: &Request) -> Result<()> {
    let previous = option(ctx, "wp_page_for_privacy_policy")?.to_int();
    let id = match request.request_value("page_for_privacy_policy") {
        Some(Value::String(v)) => Value::String(v).to_int(),
        Some(_) => return unsupported("array privacy page arguments"),
        None => 0,
    };
    require_unhooked(ctx, "update_option_wp_page_for_privacy_policy")?;
    wprs_options::update(
        ctx,
        "wp_page_for_privacy_policy",
        Value::Int(id),
        &Value::Null,
    )
    .map_err(|e| e.to_string())?;
    let (message, kind) = if id != 0 {
        // The "update your menus" variant needs current_theme_supports(
        // 'menus' ), which the bundled block themes never declare.
        ("Privacy Policy page updated successfully.", "success")
    } else if previous != 0 {
        ("Privacy Policy page removed.", "success")
    } else {
        ("No Privacy Policy page is currently set.", "info")
    };
    admin.settings_errors.push((
        "page_for_privacy_policy".into(),
        message.into(),
        kind.into(),
    ));
    Ok(())
}

/// options-privacy.php after admin-header.php.
/// The header both privacy tabs print, with the active tab.
fn tabs(ctx: &mut Ctx, guide_active: bool) -> Result<String> {
    let settings = login::admin_url(ctx, "options-privacy.php", "admin")?;
    let settings = esc_url(ctx, &settings)?;
    let guide = login::admin_url(ctx, "options-privacy.php?tab=policyguide", "admin")?;
    let guide = esc_url(ctx, &guide)?;
    let header = format!(
        "<div class=\"privacy-settings-header\">\n\t<div class=\"privacy-settings-title-section\">\n\t\t<h1>\n\t\t\tPrivacy\t\t</h1>\n\t</div>\n\n\t<nav class=\"privacy-settings-tabs-wrapper hide-if-no-js\" aria-label=\"Secondary menu\">\n\t\t<a href=\"{settings}\" class=\"privacy-settings-tab active\" aria-current=\"true\">\n\t\t\tSettings\t\t</a>\n\n\t\t<a href=\"{guide}\" class=\"privacy-settings-tab\">\n\t\t\tPolicy Guide\t\t</a>\n\t</nav>\n</div>\n\n<hr class=\"wp-header-end\">\n\n<div class=\"notice notice-error hide-if-js\"><p>The Privacy Settings require JavaScript.</p></div>\n"
    );
    Ok(if guide_active {
        header
            .replace(
                "privacy-settings-tab active\" aria-current=\"true\"",
                "privacy-settings-tab\"",
            )
            .replace(
                &format!("href=\"{guide}\" class=\"privacy-settings-tab\""),
                &format!(
                    "href=\"{guide}\" class=\"privacy-settings-tab active\" aria-current=\"true\""
                ),
            )
    } else {
        header
    })
}

/// privacy-policy-guide.php after admin-header.php: the description-mode
/// default content and WP_Privacy_Policy_Content::privacy_policy_guide()
/// with the core "WordPress" section (no plugin sections; the suggested
/// content meta that marks updates or removals refuses at admin_init).
fn render_guide(ctx: &mut Ctx) -> Result<String> {
    for hook in [
        "wp_get_default_privacy_policy_content",
        "bloginfo_url",
        "home_url",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let home = super::page::option_bytes(ctx, "home")?;
    if !home
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || b":/.-_".contains(b))
    {
        return unsupported("privacy policy content for site URLs the display filters change");
    }
    let text = wprs_admin::upgrade::privacy_policy_text(&home);
    suggested_policy_text(ctx, &text)?;
    let mut out = tabs(ctx, true)?;
    out.push_str(
        &include_str!("templates/privacy_policy_guide.html")
            .replace("{policy_text}", &super::page::lossy(&text)),
    );
    Ok(out)
}

/// The `_wp_suggested_privacy_policy_content` rows of the policy page.
pub(crate) fn suggested_meta(ctx: &mut Ctx, page: i64) -> Result<Vec<Value>> {
    let p = ctx.table_prefix();
    Ok(ctx
        .query_column(&format!(
            "SELECT meta_value FROM {p}postmeta WHERE post_id = {page} AND meta_key = '_wp_suggested_privacy_policy_content' ORDER BY meta_id"
        ))
        .map_err(|e| e.to_string())?
        .iter()
        .map(|v| wprs_php::storage::decode_stored(v))
        .collect())
}

/// Whether a cached entry is the core "WordPress" text, unchanged and not
/// marked removed.
pub(crate) fn is_core_entry(entry: &Value, text: &[u8]) -> bool {
    let Value::Array(entry) = entry else {
        return false;
    };
    let get = |k: &str| entry.get(&wprs_php::Key::from_bytes(k.as_bytes().to_vec()));
    matches!(get("plugin_name"), Some(Value::String(n)) if n == b"WordPress")
        && matches!(get("policy_text"), Some(Value::String(t)) if t == text)
        && get("removed").is_none_or(|r| !r.to_bool())
}

/// WP_Privacy_Policy_Content::get_suggested_policy_text() with only the
/// core section: the first visit caches it on the policy page with its
/// `added` time; an unchanged cache is left alone. Other states refuse.
fn suggested_policy_text(ctx: &mut Ctx, text: &[u8]) -> Result<()> {
    let page = option(ctx, "wp_page_for_privacy_policy")?.to_int();
    if page == 0 {
        return Ok(());
    }
    let old = suggested_meta(ctx, page)?;
    match old.as_slice() {
        [] => {
            for hook in [
                "add_post_metadata",
                "add_post_meta",
                "added_post_meta",
                "delete_post_metadata",
                "sanitize_post_meta__wp_suggested_privacy_policy_content",
                "sanitize_post_meta__wp_suggested_privacy_policy_content_for_page",
            ] {
                require_unhooked(ctx, hook)?;
            }
            let now = wprs_auth::cookie::AuthContext::now(ctx);
            let mut entry = wprs_php::PhpArray::new();
            for (key, value) in [
                ("plugin_name", Value::String(b"WordPress".to_vec())),
                ("policy_text", Value::String(text.to_vec())),
                ("added", Value::Int(now)),
            ] {
                entry.insert(wprs_php::Key::from_bytes(key.as_bytes().to_vec()), value);
            }
            let page = u64::try_from(page).map_err(|_| "negative page ID")?;
            wprs_model::meta::add(
                ctx,
                wprs_model::meta::MetaType::Post,
                page,
                b"_wp_suggested_privacy_policy_content",
                Value::Array(entry),
                false,
            )
            .map_err(|e| e.to_string())?;
            Ok(())
        }
        [entry] if is_core_entry(entry, text) => Ok(()),
        _ => unsupported("privacy policy suggestions that changed or come from plugins"),
    }
}

/// options-privacy.php after admin-header.php.
pub(crate) fn render(ctx: &mut Ctx, guide: bool) -> Result<String> {
    if guide {
        return render_guide(ctx);
    }
    let guide = login::admin_url(ctx, "options-privacy.php?tab=policyguide", "admin")?;
    let guide = esc_url(ctx, &guide)?;
    let mut out = tabs(ctx, false)?;
    out.push_str("<div class=\"privacy-settings-body hide-if-no-js\">\n\t<h2>Privacy Settings</h2>\n\t<p>\n\t\tAs a website owner, you may need to follow national or international privacy laws. For example, you may need to create and display a privacy policy.\t\tIf you already have a Privacy Policy page, please select it below. If not, please create one.\t</p>\n\t<p>\n\t\tThe new page will include help and suggestions for your privacy policy.\t\tHowever, it is your responsibility to use those resources correctly, to provide the information that your privacy policy requires, and to keep that information current and accurate.\t</p>\n\t<p>\n\t\tAfter your Privacy Policy page is set, you should edit it.\t\tYou should also review your privacy policy from time to time, especially after installing or updating any themes or plugins. There may be changes or new suggested information for you to consider adding to your policy.\t</p>\n\t<p>\n\t\t");
    let id = option(ctx, "wp_page_for_privacy_policy")?.to_int();
    let page = if id != 0 { post_row(ctx, id)? } else { None };
    let exists = page
        .as_ref()
        .is_some_and(|p| field(p, "post_status") != b"trash");
    if let Some(page) = page.filter(|_| exists) {
        let edit = login::admin_url(ctx, "post.php", "admin")?;
        let edit = super::terms::add_args(
            ctx,
            &[
                ("post", Value::Int(id)),
                ("action", Value::String(b"edit".to_vec())),
            ],
            &edit,
        )?;
        let edit = esc_url(ctx, &edit)?;
        let view = wprs_feeds::content::get_permalink(ctx, &page).map_err(|e| e.to_string())?;
        let view = esc_url(ctx, &view)?;
        let verb = if field(&page, "post_status") == b"publish" {
            "view"
        } else {
            "preview"
        };
        out.push_str(&format!("\t\t\t\t<strong>\n\t\t\t\t<a href=\"{edit}\">Edit</a> or <a href=\"{view}\">{verb}</a> your Privacy Policy page content.\t\t\t\t</strong>\n\t\t\t"));
    }
    out.push_str(&format!("Need help putting together your new Privacy Policy page? <a href=\"{guide}\" >Check out the privacy policy guide</a> for recommendations on what content to include, along with policies suggested by your plugins and theme.\t</p>\n\t<hr>\n\t"));
    let p = ctx.table_prefix();
    let has_pages = !ctx
        .query_column(&format!("SELECT ID FROM {p}posts WHERE post_type = 'page' AND (post_status = 'publish' OR post_status = 'draft') LIMIT 1"))
        .map_err(|e| e.to_string())?
        .is_empty();
    let label = if has_pages {
        "Create a new Privacy Policy page"
    } else {
        "There are no pages."
    };
    let create_nonce = nonce_field(ctx, "create-privacy-page", "_wpnonce")?;
    out.push_str(&format!("\t<table class=\"form-table tools-privacy-policy-page\" role=\"presentation\">\n\t\t<tr>\n\t\t\t<th scope=\"row\">\n\t\t\t\t<label for=\"create-page\">\n\t\t\t\t{label}\t\t\t\t</label>\n\t\t\t</th>\n\t\t\t<td>\n\t\t\t\t<form class=\"wp-create-privacy-page\" method=\"post\">\n\t\t\t\t\t<input type=\"hidden\" name=\"action\" value=\"create-privacy-page\" />\n\t\t\t\t\t{create_nonce}<input type=\"submit\" name=\"submit\" id=\"create-page\" class=\"button\" value=\"Create\"  />\t\t\t\t</form>\n\t\t\t</td>\n\t\t</tr>\n\t\t"));
    if has_pages {
        let label = if exists {
            "Change your Privacy Policy page"
        } else {
            "Select a Privacy Policy page"
        };
        let options = super::edit::page_options_with_status(
            ctx,
            "post_title ASC",
            id,
            &["draft", "publish"],
        )?;
        let set_nonce = nonce_field(ctx, "set-privacy-page", "_wpnonce")?;
        out.push_str(&format!("\t\t<tr>\n\t\t\t<th scope=\"row\">\n\t\t\t\t<label for=\"page_for_privacy_policy\">\n\t\t\t\t\t{label}\t\t\t\t</label>\n\t\t\t</th>\n\t\t\t<td>\n\t\t\t\t<form method=\"post\">\n\t\t\t\t\t<input type=\"hidden\" name=\"action\" value=\"set-privacy-page\" />\n\t\t\t\t\t<select name='page_for_privacy_policy' id='page_for_privacy_policy'>\n\t<option value=\"0\">&mdash; Select &mdash;</option>\n{options}</select>\n{set_nonce}<input type=\"submit\" name=\"submit\" id=\"set-page\" class=\"button button-primary\" value=\"Use This Page\"  />\t\t\t\t</form>\n\t\t\t</td>\n\t\t</tr>\n\t\t\t"));
    }
    out.push_str("</table>\n</div>\n\n");
    Ok(out)
}

/// The create-privacy-page action: a draft page with the default policy
/// content, then the editor. A failed insert is not ported.
fn create_privacy_page(ctx: &mut Ctx, admin: &mut Admin) -> Result<Response> {
    for hook in [
        "wp_get_default_privacy_policy_content",
        "bloginfo_url",
        "home_url",
    ] {
        require_unhooked(ctx, hook)?;
    }
    // get_bloginfo( 'url', 'display' ): home_url() through the bloginfo
    // display filters, which leave a plain site URL unchanged.
    let home = super::page::option_bytes(ctx, "home")?;
    if !home
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || b":/.-_".contains(b))
    {
        return unsupported("privacy policy content for site URLs the display filters change");
    }
    let content = wprs_admin::upgrade::default_privacy_policy_content(&home);
    let author = i64::try_from(admin.user_id).map_err(|_| "user IDs past i64")?;
    let Some(id) = wprs_rest::wp_insert_draft_page(ctx, author, b"Privacy Policy", &content)
        .map_err(|e| e.to_string())?
    else {
        return unsupported("the privacy page creation error");
    };
    require_unhooked(ctx, "update_option_wp_page_for_privacy_policy")?;
    wprs_options::update(
        ctx,
        "wp_page_for_privacy_policy",
        Value::Int(id),
        &Value::Null,
    )
    .map_err(|e| e.to_string())?;
    let location = login::admin_url(ctx, &format!("post.php?post={id}&action=edit"), "admin")?;
    let headers = super::page::response_headers(ctx, admin)?;
    login::redirect(ctx, headers, location, 302)
}
