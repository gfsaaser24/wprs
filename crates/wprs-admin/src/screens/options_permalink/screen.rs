//! wp-admin/options-permalink.php (Settings > Permalinks).
//!
//! The server environment is the one wprs presents to WordPress: not
//! Apache, nginx, Caddy or IIS, so got_url_rewrite() is false (the default
//! structures carry `/index.php`) and flush_rewrite_rules() writes no
//! `.htaccess`. A site root whose `.htaccess` is not writable (the rewrite
//! rules form) refuses.
use super::options::Request;
use super::page::{esc_attr, esc_html, esc_url, option_bytes};
use super::permalink_template as template;
use super::profile::nonce_field;
use super::routes::Screen;
use super::{Result, require_unhooked, unsupported};
use crate::{Ctx, login};
use wprs_feeds::Response;
use wprs_php::{Key, PhpArray, Value};

const INDEX_PHP_PREFIX: &str = "/index.php";

/// The default structures: (id, label, value suffix after the prefix).
const STRUCTURES: [(&str, &str, &str); 4] = [
    (
        "day-name",
        "Day and name",
        "/%year%/%monthnum%/%day%/%postname%/",
    ),
    (
        "month-name",
        "Month and name",
        "/%year%/%monthnum%/%postname%/",
    ),
    ("numeric", "Numeric", "/archives/%post_id%"),
    ("post-name", "Post name", "/%postname%/"),
];

const TAGS: [(&str, &str); 10] = [
    (
        "year",
        "The year of the post, four digits, for example 2004.",
    ),
    ("monthnum", "Month of the year, for example 05."),
    ("day", "Day of the month, for example 28."),
    ("hour", "Hour of the day, for example 15."),
    ("minute", "Minute of the hour, for example 43."),
    ("second", "Second of the minute, for example 33."),
    ("post_id", "The unique ID of the post, for example 423."),
    ("postname", "The sanitized post title (slug)."),
    (
        "category",
        "Category slug. Nested sub-categories appear as nested directories in the URL.",
    ),
    ("author", "A sanitized version of the author name."),
];

/// The `$writable` test for `.htaccess` in the home path (ABSPATH).
fn writable() -> bool {
    let Some(root) = login::INSTALL_ROOT.get() else {
        return false;
    };
    let htaccess = root.join(".htaccess");
    let can_write =
        |path: &std::path::Path| std::fs::metadata(path).is_ok_and(|m| !m.permissions().readonly());
    (!htaccess.exists() && can_write(root)) || can_write(&htaccess)
}

/// `preg_replace( '#/+#', '/', '/' . str_replace( '#', '', $value ) )`.
fn normalise_base(value: &[u8]) -> Vec<u8> {
    let mut out = vec![b'/'];
    for &b in value.iter().filter(|b| **b != b'#') {
        if b == b'/' && out.last() == Some(&b'/') {
            continue;
        }
        out.push(b);
    }
    out
}

fn empty(value: &[u8]) -> bool {
    value.is_empty() || value == b"0"
}

fn sanitize(ctx: &mut Ctx, name: &str, value: Vec<u8>) -> Result<Vec<u8>> {
    let value =
        wprs_formatting::sanitize_option(ctx, name, Value::String(value)).map_err(|e| match e {
            wprs_formatting::SanitizeError::Unsupported(part) => {
                format!("wp-admin behavior is not implemented: sanitize_option {part}")
            }
            other => other.to_string(),
        })?;
    match value {
        Value::String(s) => Ok(s),
        _ => unsupported("non-string permalink options"),
    }
}

/// get_option( $name ): the category and tag bases run
/// _wp_filter_taxonomy_base (option_{$name}).
fn get_option(ctx: &mut Ctx, name: &str) -> Result<Vec<u8>> {
    let value = option_bytes(ctx, name)?;
    if name == "permalink_structure" {
        return Ok(value);
    }
    require_unhooked(ctx, &format!("option_{name}"))?;
    let text = String::from_utf8(value).map_err(|_| "non-UTF-8 taxonomy base")?;
    Ok(wprs_query::rewrite::filter_taxonomy_base(&text).into_bytes())
}

/// update_option( $name, $value ) when get_option() differs (the
/// set_permalink_structure / set_category_base / set_tag_base guards).
fn set_option(ctx: &mut Ctx, name: &str, value: Vec<u8>) -> Result<()> {
    if get_option(ctx, name)? == value {
        return Ok(());
    }
    require_unhooked(ctx, &format!("pre_update_option_{name}"))?;
    let value = sanitize(ctx, name, value)?;
    wprs_options::update(ctx, name, Value::String(value), &Value::Null)
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// The hooks flush_rewrite_rules() runs; callers that write first check them
/// before the first write.
pub(crate) fn require_flush_unhooked(ctx: &mut Ctx) -> Result<()> {
    for hook in [
        "flush_rewrite_rules_hard",
        "rewrite_rules_array",
        "generate_rewrite_rules",
    ] {
        require_unhooked(ctx, hook)?;
    }
    Ok(())
}

/// flush_rewrite_rules(): WP_Rewrite::flush_rules( true ) stores the
/// regenerated rules ('' without a permalink structure); the hard flush
/// writes no .htaccess or web.config off Apache and IIS.
pub(crate) fn flush_rewrite_rules(ctx: &mut Ctx) -> Result<()> {
    require_flush_unhooked(ctx)?;
    let rewrite = wprs_query::rewrite::Rewrite::load(ctx).map_err(|e| e.to_string())?;
    let rules = if rewrite.using_permalinks() {
        wprs_query::rewrite::rules_to_value(&rewrite.rewrite_rules())
    } else {
        Value::String(Vec::new())
    };
    wprs_options::update(ctx, "rewrite_rules", rules, &Value::Null).map_err(|e| e.to_string())?;
    Ok(())
}

/// The screens this module serves.
pub(crate) const SCREENS: &[Screen] = &[Screen::get_post(
    "options-permalink.php",
    |ctx, _, query| serve(ctx, query),
)];

/// options-permalink.php for GET and its form POST.
pub(crate) fn serve(ctx: &mut Ctx, query: &str) -> Result<Response> {
    let mut admin = match super::screens::bootstrap(ctx, "options-permalink.php", "")? {
        Ok(admin) => admin,
        Err(denied) => return Ok(denied),
    };
    let request = Request::parse(ctx, query)?;
    if request
        .get
        .get(&Key::from_bytes(b"page".to_vec()))
        .is_some()
    {
        return super::screens::access_denied(ctx);
    }
    let settings_updated = request
        .get
        .get(&Key::from_bytes(b"settings-updated".to_vec()))
        .is_some_and(Value::to_bool);
    if !admin.can(ctx, "manage_options")? {
        return super::screens::die(
            ctx,
            &admin,
            "Sorry, you are not allowed to manage options for this site.",
            None,
            500,
        );
    }
    for hook in [
        "got_rewrite",
        "got_url_rewrite",
        "available_permalink_structure_tags",
        "permalink_structure_changed",
    ] {
        require_unhooked(ctx, hook)?;
    }
    admin.title = "Permalink Settings".into();
    admin.parent_file = "options-general.php".into();
    admin.screen.add_help((
        "overview".into(),
        "Overview".into(),
        "<p>Permalinks are the permanent URLs to your individual pages and blog posts, as well as your category and tag archives. A permalink is the web address used to link to your content. The URL to each post should be permanent, and never change &#8212; hence the name permalink.</p><p>This screen allows you to choose your permalink structure. You can choose from common settings or create custom URL structures.</p><p>You must click the Save Changes button at the bottom of the screen for new settings to take effect.</p>".into(),
    ));
    admin.screen.add_help((
        "permalink-settings".into(),
        "Permalink Settings".into(),
        "<p>Permalinks can contain useful information, such as the post date, title, or other elements. You can choose from any of the suggested permalink formats, or you can craft your own if you select Custom Structure.</p><p>If you pick an option other than Plain, your general URL path with structure tags (terms surrounded by <code>%</code>) will also appear in the custom structure field and your path can be further modified there.</p><p>When you assign multiple categories or tags to a post, only one can show up in the permalink: the lowest numbered category. This applies if your custom structure includes <code>%category%</code> or <code>%tag%</code>.</p><p>You must click the Save Changes button at the bottom of the screen for new settings to take effect.</p>".into(),
    ));
    admin.screen.add_help((
        "custom-structures".into(),
        "Custom Structures".into(),
        "<p>The Optional fields let you customize the &#8220;category&#8221; and &#8220;tag&#8221; base names that will appear in archive URLs. For example, the page listing all posts in the &#8220;Uncategorized&#8221; category could be <code>/topics/uncategorized</code> instead of <code>/category/uncategorized</code>.</p><p>You must click the Save Changes button at the bottom of the screen for new settings to take effect.</p>".into(),
    ));
    admin.screen.set_help_sidebar("<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/settings-permalinks-screen/\">Documentation on Permalinks Settings</a></p><p><a href=\"https://wordpress.org/documentation/article/customize-permalinks/\">Documentation on Using Permalinks</a></p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>".into());
    if !writable() {
        return unsupported("options-permalink.php with a non-writable .htaccess");
    }
    let post = |name: &str| match request.post.get(&Key::from_bytes(name.as_bytes().to_vec())) {
        Some(Value::String(s)) => Some(s.clone()),
        _ => None,
    };
    let mut posted_category_base = None;
    let mut posted_tag_base = None;
    if post("permalink_structure").is_some() || post("category_base").is_some() {
        if let Some(response) = super::terms::check_admin_referer(
            ctx,
            &admin,
            &request,
            "update-permalink",
            "_wpnonce",
        )? {
            return Ok(response);
        }
        // $_POST values are used slashed, as the screen reads them.
        let mut structure_updated = false;
        if let Some(submitted) = post("permalink_structure") {
            let mut structure = match post("selection") {
                Some(selection) if selection != b"custom" => selection,
                _ => submitted,
            };
            if !empty(&structure) {
                structure = normalise_base(&structure);
            }
            let structure = sanitize(ctx, "permalink_structure", structure)?;
            set_option(ctx, "permalink_structure", structure)?;
            structure_updated = true;
        }
        for name in ["category_base", "tag_base"] {
            if let Some(mut base) = post(name) {
                if !empty(&base) {
                    base = normalise_base(&base);
                }
                if name == "category_base" {
                    posted_category_base = Some(base.clone());
                } else {
                    posted_tag_base = Some(base.clone());
                }
                set_option(ctx, name, base)?;
            }
        }
        if structure_updated {
            // $writable, and using_index_permalinks() or a plain structure, keep
            // the default message.
            let mut error = PhpArray::new();
            for (key, value) in [
                ("setting", "general"),
                ("code", "settings_updated"),
                ("message", "Permalink structure updated."),
                ("type", "success"),
            ] {
                error.insert(
                    Key::from_bytes(key.as_bytes().to_vec()),
                    Value::String(value.as_bytes().to_vec()),
                );
            }
            let mut errors = PhpArray::new();
            errors.insert(Key::Int(0), Value::Array(error));
            wprs_options::transients::set(
                ctx,
                "settings_errors",
                Value::Array(errors),
                &Value::Int(30),
            )
            .map_err(|e| e.to_string())?;
            let location =
                login::admin_url(ctx, "options-permalink.php?settings-updated=true", "admin")?;
            let headers = super::page::response_headers(ctx, &admin)?;
            return login::redirect(ctx, headers, location, 302);
        }
    }
    flush_rewrite_rules(ctx)?;
    admin.settings_updated = settings_updated;
    let menu_html = super::menu::output(ctx, &mut admin)?;
    let mut body = super::page::header(ctx, &mut admin, &menu_html)?;
    body.extend(render(ctx, posted_category_base, posted_tag_base)?.into_bytes());
    body.extend(super::page::footer(ctx, &mut admin)?);
    let headers = super::page::response_headers(ctx, &admin)?;
    Ok(Response {
        status: 200,
        headers,
        body,
    })
}

/// options-permalink.php after admin-header.php.
fn render(
    ctx: &mut Ctx,
    posted_category_base: Option<Vec<u8>>,
    posted_tag_base: Option<Vec<u8>>,
) -> Result<String> {
    super::settings::require_no_settings_sections(ctx)?;
    let structure = option_bytes(ctx, "permalink_structure")?;
    let category_base = match posted_category_base {
        Some(base) => base,
        None => get_option(ctx, "category_base")?,
    };
    let tag_base = match posted_tag_base {
        Some(base) => base,
        None => get_option(ctx, "tag_base")?,
    };
    let url_base = login::home_url(ctx, INDEX_PHP_PREFIX)?;
    let url_base_text = String::from_utf8_lossy(&url_base).into_owned();
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    let date = chrono::DateTime::from_timestamp(now, 0).ok_or("clock out of range")?;
    let checked = |value: &[u8]| {
        if value == structure.as_slice() {
            " checked='checked'"
        } else {
            ""
        }
    };
    let mut out = template::HEAD.replace(
        "{NONCE}",
        &nonce_field(ctx, "update-permalink", "_wpnonce")?,
    );
    let plain_example = login::home_url(ctx, "/?p=123")?;
    let mut rows = vec![(
        "plain".to_string(),
        "Plain".to_string(),
        String::new(),
        String::from_utf8_lossy(&plain_example).into_owned(),
    )];
    for (id, label, suffix) in STRUCTURES {
        let example = match id {
            "day-name" => format!("{url_base_text}/{}/sample-post/", date.format("%Y/%m/%d")),
            "month-name" => format!("{url_base_text}/{}/sample-post/", date.format("%Y/%m")),
            "numeric" => format!("{url_base_text}/archives/123"),
            _ => format!("{url_base_text}/sample-post/"),
        };
        rows.push((
            id.into(),
            label.into(),
            format!("{INDEX_PHP_PREFIX}{suffix}"),
            example,
        ));
    }
    let mut custom = true;
    for (id, label, value, example) in &rows {
        if value.as_bytes() == structure.as_slice() {
            custom = false;
        }
        let row = template::ROW
            .replace("{ID}", &esc_attr(ctx, id.as_bytes())?)
            .replace("{LABEL}", &esc_html(ctx, label.as_bytes())?)
            .replace("{VALUE}", &esc_attr(ctx, value.as_bytes())?)
            .replace("{CHECKED}", checked(value.as_bytes()))
            .replace("{EXAMPLE}", &esc_html(ctx, example.as_bytes())?);
        out.push_str(&row);
    }
    out.push_str(
        &template::MID
            .replace(
                "{CUSTOM_CHECKED}",
                if custom { " checked='checked'" } else { "" },
            )
            .replace("{URL_BASE_ESC}", &esc_url(ctx, &url_base)?)
            .replace("{STRUCTURE}", &esc_attr(ctx, &structure)?),
    );
    for (tag, explanation) in TAGS {
        out.push_str(
            &template::LI
                .replace("{EXPL}", &esc_attr(ctx, explanation.as_bytes())?)
                .replace("{TAG}", &esc_attr(ctx, tag.as_bytes())?),
        );
    }
    out.push_str(
        &template::TAIL
            .replace("{URL_BASE}", &url_base_text)
            .replace("{CATEGORY_BASE}", &esc_attr(ctx, &category_base)?)
            .replace("{TAG_BASE}", &esc_attr(ctx, &tag_base)?),
    );
    Ok(out)
}
