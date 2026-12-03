//! wp-admin/includes/upgrade.php::wp_install and wp_install_defaults for a
//! fresh English single site. Deviations (docs/DEVIATIONS.md, ADR 0013):
//! update-check cron events are not scheduled (SPEC §6.21); the pretty
//! permalink loopback probe and rewrite flush are not run, which leaves the
//! source's fallback plain-permalink state. The new-site email is sent
//! through wp_mail, and a generated password is also returned to the caller.
use crate::install::{self, Defaults, InstallContext};
use wprs_hooks::{apply_filters, do_action};
use wprs_model::{
    Field, ModelError, RowContext,
    meta::{self, MetaType},
    user::{self, UserContext},
};
use wprs_php::{Key, PhpArray, Value};

pub trait SiteInstallContext:
    InstallContext + UserContext + RowContext + wprs_mail::MailContext
{
}
impl<C: InstallContext + UserContext + RowContext + wprs_mail::MailContext> SiteInstallContext
    for C
{
}

pub struct Install<'a> {
    pub title: &'a [u8],
    pub user_name: &'a [u8],
    pub user_email: &'a [u8],
    pub public: bool,
    /// Empty generates a 12-character password, as the source does.
    pub password: &'a [u8],
    /// Resolved wp_guess_url(); never derived from request globals here.
    pub url: &'a str,
    /// is_ssl() for the installing request.
    pub is_ssl: bool,
    /// force_ssl_admin() (FORCE_SSL_ADMIN).
    pub force_ssl_admin: bool,
    /// $language: install.php passes the loaded locale (`en_US` without a
    /// language pack); the CLI passes none.
    pub language: &'a [u8],
}

pub struct Installed {
    pub url: String,
    pub user_id: u64,
    pub user_created: bool,
    /// Present only when the installer generated the password.
    pub generated_password: Option<String>,
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}
fn text(value: &[u8]) -> Value {
    Value::String(value.to_vec())
}
fn string(value: Value, what: &'static str) -> Result<Vec<u8>, ModelError> {
    match value {
        Value::String(value) => Ok(value),
        _ => Err(ModelError::Unsupported(what)),
    }
}

/// upgrade.php::wp_install after make_db_current_silent (the caller's schema
/// stage). Returns the source's result array fields.
pub fn wp_install<C: SiteInstallContext>(
    ctx: &mut C,
    input: &Install<'_>,
) -> Result<Installed, ModelError> {
    ctx.cache().flush();
    install::populate_options(
        ctx,
        &Defaults {
            url: input.url,
            theme: "twentytwentyfive",
        },
        &PhpArray::new(),
    )?;
    wprs_auth::roles::populate(ctx)?;

    wprs_options::update(ctx, "blogname", text(input.title), &Value::Null)?;
    wprs_options::update(ctx, "admin_email", text(input.user_email), &Value::Null)?;
    wprs_options::update(
        ctx,
        "blog_public",
        Value::Int(i64::from(input.public)),
        &Value::Null,
    )?;
    wprs_options::update(ctx, "fresh_site", Value::Int(1), &Value::Bool(false))?;
    // update_option( 'WPLANG', $language ): sanitize_option() keeps the
    // stored value unless the locale is an installed language pack, which
    // en_US never is, so that update changes nothing.
    if !input.language.is_empty() && input.language != b"en_US" {
        return Err(ModelError::Unsupported(
            "installing in a non-English locale",
        ));
    }
    let guessurl = input.url.trim_end_matches('/').to_string();
    wprs_options::update(ctx, "siteurl", text(guessurl.as_bytes()), &Value::Null)?;
    if !input.public {
        wprs_options::update(ctx, "default_pingback_flag", Value::Int(0), &Value::Null)?;
    }

    let existing = user::username_exists(ctx, input.user_name)?;
    let password = wprs_auth::pluggable::php_trim(input.password).to_vec();
    let (user_id, user_created, generated) = match existing {
        Some(user_id) => (user_id, false, None),
        // empty( $user_password ): "0" is empty too.
        None if password.is_empty() || password == b"0" => {
            let generated =
                wprs_auth::pluggable::generate_password(12).map_err(|_| ModelError::Password)?;
            let user_id =
                user::create_user(ctx, input.user_name, generated.as_bytes(), input.user_email)?;
            meta::update(
                ctx,
                MetaType::User,
                user_id,
                b"default_password_nag",
                Value::Bool(true),
            )?;
            (user_id, true, Some(generated))
        }
        None => (
            user::create_user(ctx, input.user_name, &password, input.user_email)?,
            true,
            None,
        ),
    };
    user::set_role(ctx, user_id, b"administrator")?;
    if user_created {
        user::update_user_url(ctx, user_id, guessurl.as_bytes())?;
    }

    install_defaults(ctx, user_id, input)?;

    // wp_new_blog_notification( $blog_title, $guessurl, $user_id, $email_password
    // ? $user_password : __( 'The password you chose during installation.' ) ).
    let password_text = match &generated {
        Some(generated) => generated.as_bytes().to_vec(),
        None => b"The password you chose during installation.".to_vec(),
    };
    wp_new_blog_notification(ctx, input, guessurl.as_bytes(), user_id, &password_text)?;

    ctx.cache().flush();
    let mut properties = PhpArray::new();
    properties.insert(key("ID"), Value::Int(user_id as i64));
    do_action(
        ctx,
        "wp_install",
        &[Value::Object {
            class: "WP_User".into(),
            properties,
        }],
    );
    Ok(Installed {
        url: guessurl,
        user_id,
        user_created,
        generated_password: generated,
    })
}

/// link-template.php::set_url_scheme for an explicit http/https scheme.
fn set_url_scheme<C: SiteInstallContext>(
    ctx: &mut C,
    url: &[u8],
    scheme: &str,
    orig_scheme: Value,
) -> Result<Vec<u8>, ModelError> {
    let trimmed = wprs_auth::pluggable::php_trim(url);
    let mut url = if trimmed.starts_with(b"//") {
        [b"http:".as_slice(), trimmed].concat()
    } else {
        trimmed.to_vec()
    };
    // preg_replace('#^\w+://#', $scheme . '://', $url)
    let word = url
        .iter()
        .take_while(|c| c.is_ascii_alphanumeric() || **c == b'_')
        .count();
    if word > 0 && url[word..].starts_with(b"://") {
        url = [scheme.as_bytes(), &url[word..]].concat();
    }
    string(
        apply_filters(
            ctx,
            "set_url_scheme",
            Value::String(url),
            &[Value::String(scheme.into()), orig_scheme],
        ),
        "non-string set_url_scheme result",
    )
}

fn option_bytes<C: SiteInstallContext>(ctx: &mut C, name: &str) -> Result<Vec<u8>, ModelError> {
    match wprs_options::get(ctx, name, None)? {
        Value::String(value) => Ok(value),
        Value::Bool(false) | Value::Null => Ok(Vec::new()),
        _ => Err(ModelError::Unsupported("non-string URL option")),
    }
}

/// link-template.php::admin_url() with no path.
fn admin_url<C: SiteInstallContext>(
    ctx: &mut C,
    input: &Install<'_>,
) -> Result<Vec<u8>, ModelError> {
    let siteurl = option_bytes(ctx, "siteurl")?;
    let scheme = if input.is_ssl || input.force_ssl_admin {
        "https"
    } else {
        "http"
    };
    let mut url = set_url_scheme(ctx, &siteurl, scheme, text(b"admin"))?;
    url.extend_from_slice(b"/wp-admin/");
    let url = string(
        apply_filters(
            ctx,
            "site_url",
            Value::String(url),
            &[text(b"wp-admin/"), text(b"admin"), Value::Null],
        ),
        "non-string site_url result",
    )?;
    string(
        apply_filters(
            ctx,
            "admin_url",
            Value::String(url),
            &[text(b""), Value::Null, text(b"admin")],
        ),
        "non-string admin_url result",
    )
}

/// general-template.php::wp_login_url() with no redirect:
/// site_url( 'wp-login.php', 'login' ) and the login_url filter.
fn wp_login_url<C: SiteInstallContext>(
    ctx: &mut C,
    input: &Install<'_>,
) -> Result<Vec<u8>, ModelError> {
    let siteurl = option_bytes(ctx, "siteurl")?;
    let scheme = if input.is_ssl || input.force_ssl_admin {
        "https"
    } else {
        "http"
    };
    let mut url = set_url_scheme(ctx, &siteurl, scheme, text(b"login"))?;
    url.extend_from_slice(b"/wp-login.php");
    let url = string(
        apply_filters(
            ctx,
            "site_url",
            Value::String(url),
            &[text(b"wp-login.php"), text(b"login"), Value::Null],
        ),
        "non-string site_url result",
    )?;
    string(
        apply_filters(
            ctx,
            "login_url",
            Value::String(url),
            &[text(b""), Value::Bool(false)],
        ),
        "non-string login_url result",
    )
}

/// upgrade.php::wp_new_blog_notification( $blog_title, $blog_url, $user_id,
/// $password ).
pub fn wp_new_blog_notification<C: SiteInstallContext>(
    ctx: &mut C,
    input: &Install<'_>,
    blog_url: &[u8],
    user_id: u64,
    password: &[u8],
) -> Result<(), ModelError> {
    let rows = ctx.select_column(
        "users",
        "user_email",
        &[("ID", Field::Int(user_id as i64))],
        "ID",
    )?;
    let email = rows.into_iter().next().unwrap_or_default();
    let names = ctx.select_column(
        "users",
        "user_login",
        &[("ID", Field::Int(user_id as i64))],
        "ID",
    )?;
    let name = names.into_iter().next().unwrap_or_default();
    let login_url = wp_login_url(ctx, input)?;
    let message = [
        b"Your new WordPress site has been successfully set up at:\n\n".as_slice(),
        blog_url,
        b"\n\nYou can log in to the administrator account with the following information:\n\nUsername: ",
        &name,
        b"\nPassword: ",
        password,
        b"\nLog in here: ",
        &login_url,
        b"\n\nWe hope you enjoy your new site. Thanks!\n\n--The WordPress Team\nhttps://wordpress.org/\n",
    ]
    .concat();
    let mut installed_email = PhpArray::new();
    installed_email.insert(key("to"), Value::String(email.clone()));
    installed_email.insert(
        key("subject"),
        Value::String(b"New WordPress Site".to_vec()),
    );
    installed_email.insert(key("message"), Value::String(message));
    installed_email.insert(key("headers"), Value::String(Vec::new()));

    let mut user_props = PhpArray::new();
    user_props.insert(key("ID"), Value::Int(user_id as i64));
    user_props.insert(key("user_login"), Value::String(name));
    user_props.insert(key("user_email"), Value::String(email));
    let user_obj = Value::Object {
        class: "WP_User".into(),
        properties: user_props,
    };

    let filtered = apply_filters(
        ctx,
        "wp_installed_email",
        Value::Array(installed_email),
        &[user_obj, text(input.title), text(blog_url), text(password)],
    );
    let Value::Array(arr) = filtered else {
        return Err(ModelError::Unsupported("non-array wp_installed_email"));
    };
    let to = arr
        .get(&key("to"))
        .cloned()
        .unwrap_or(Value::String(Vec::new()));
    let subject = arr
        .get(&key("subject"))
        .cloned()
        .unwrap_or(Value::String(Vec::new()));
    let body = arr
        .get(&key("message"))
        .cloned()
        .unwrap_or(Value::String(Vec::new()));
    let headers = arr
        .get(&key("headers"))
        .cloned()
        .unwrap_or(Value::String(Vec::new()));
    wprs_mail::wp_mail(
        ctx,
        to,
        subject,
        body,
        headers,
        Value::Array(PhpArray::new()),
    )
    .map_err(|_| ModelError::Unsupported("the new-site email (wp_mail refused)"))?;
    Ok(())
}

/// link-template.php::home_url() with the default scheme.
fn home_url<C: SiteInstallContext>(
    ctx: &mut C,
    input: &Install<'_>,
) -> Result<Vec<u8>, ModelError> {
    let home = option_bytes(ctx, "home")?;
    let scheme = if input.is_ssl {
        "https".to_string()
    } else {
        // parse_url($url, PHP_URL_SCHEME) for the absolute URLs installs use.
        match home.iter().position(|c| *c == b':') {
            Some(end) if end > 0 && home[end..].starts_with(b"://") => {
                String::from_utf8_lossy(&home[..end]).into_owned()
            }
            _ => return Err(ModelError::Unsupported("relative home URL schemes")),
        }
    };
    let url = set_url_scheme(ctx, &home, &scheme, Value::Null)?;
    string(
        apply_filters(
            ctx,
            "home_url",
            Value::String(url),
            &[text(b""), Value::Null, Value::Null],
        ),
        "non-string home_url result",
    )
}

/// functions.php::current_time('mysql') pair for the install's site settings.
/// Only the UTC default (no timezone_string, zero gmt_offset) is ported.
fn now<C: SiteInstallContext>(ctx: &mut C) -> Result<(String, String), ModelError> {
    let zone = wprs_options::get(ctx, "timezone_string", None)?;
    let offset = wprs_options::get(ctx, "gmt_offset", None)?;
    let utc = !zone.to_bool()
        && match &offset {
            Value::String(offset) => matches!(offset.as_slice(), b"" | b"0"),
            Value::Int(0) => true,
            _ => false,
        };
    if !utc {
        return Err(ModelError::Unsupported("non-UTC installer timezones"));
    }
    let now = wprs_php::date::gmdate_mysql(ctx.unix_time()?);
    Ok((now.clone(), now))
}

const PRIVACY_POLICY: &str = include_str!("privacy-policy-content.html");

/// WP_Privacy_Policy_Content::get_default_content( false, false ): the
/// core text add_suggested_content() registers as "WordPress".
pub fn privacy_policy_text(url: &[u8]) -> Vec<u8> {
    let (before, after) = include_str!("privacy-policy-text.html")
        .split_once("{home_url}")
        .expect("privacy policy text placeholder");
    [before.as_bytes(), url, after.as_bytes()].concat()
}

/// WP_Privacy_Policy_Content::get_default_content() (blocks, no
/// descriptions) for the site URL get_bloginfo( 'url', 'display' ) returned.
pub fn default_privacy_policy_content(url: &[u8]) -> Vec<u8> {
    let (before, after) = PRIVACY_POLICY
        .split_once("{home_url}")
        .expect("privacy policy template placeholder");
    [before.as_bytes(), url, after.as_bytes()].concat()
}
const FIRST_POST: &str = "<!-- wp:paragraph -->\n<p>Welcome to WordPress. This is your first post. Edit or delete it, then start writing!</p>\n<!-- /wp:paragraph -->";
const FIRST_COMMENT: &str = "Hi, this is a comment.\nTo get started with moderating, editing, and deleting comments, please visit the Comments screen in the dashboard.\nCommenter avatars come from <a href=\"https://gravatar.com/\">Gravatar</a>.";

fn first_page(admin_url: &[u8]) -> Vec<u8> {
    let mut page = String::from("<!-- wp:paragraph -->\n<p>");
    page += "This is an example page. It's different from a blog post because it will stay in one place and will show up in your site navigation (in most themes). Most people start with an About page that introduces them to potential site visitors. It might say something like this:";
    page += "</p>\n<!-- /wp:paragraph -->\n\n";
    page += "<!-- wp:quote -->\n<blockquote class=\"wp-block-quote\">\n<!-- wp:paragraph -->\n<p>";
    page += "Hi there! I'm a bike messenger by day, aspiring actor by night, and this is my website. I live in Los Angeles, have a great dog named Jack, and I like pi&#241;a coladas. (And gettin' caught in the rain.)";
    page += "</p>\n<!-- /wp:paragraph -->\n</blockquote>\n<!-- /wp:quote -->\n\n";
    page += "<!-- wp:paragraph -->\n<p>";
    page += "...or something like this:";
    page += "</p>\n<!-- /wp:paragraph -->\n\n";
    page += "<!-- wp:quote -->\n<blockquote class=\"wp-block-quote\">\n<!-- wp:paragraph -->\n<p>";
    page += "The XYZ Doohickey Company was founded in 1971, and has been providing quality doohickeys to the public ever since. Located in Gotham City, XYZ employs over 2,000 people and does all kinds of awesome things for the Gotham community.";
    page += "</p>\n<!-- /wp:paragraph -->\n</blockquote>\n<!-- /wp:quote -->\n\n";
    page += "<!-- wp:paragraph -->\n<p>";
    let mut page = page.into_bytes();
    page.extend_from_slice(b"As a new WordPress user, you should go to <a href=\"");
    page.extend_from_slice(admin_url);
    page.extend_from_slice(b"\">your dashboard</a> to delete this page and create new pages for your content. Have fun!");
    page.extend_from_slice(b"</p>\n<!-- /wp:paragraph -->");
    page
}

fn post_fields<'a>(
    user_id: u64,
    now: &(String, String),
    content: Vec<u8>,
    title: &str,
    name: &[u8],
    guid: Vec<u8>,
) -> Vec<(&'a str, Field)> {
    vec![
        ("post_author", Field::Int(user_id as i64)),
        ("post_date", Field::text(&now.0)),
        ("post_date_gmt", Field::text(&now.1)),
        ("post_content", Field::Text(content)),
        ("post_excerpt", Field::text("")),
        ("post_title", Field::text(title)),
        ("post_name", Field::text(name)),
        ("post_modified", Field::text(&now.0)),
        ("post_modified_gmt", Field::text(&now.1)),
        ("guid", Field::Text(guid)),
    ]
}

/// upgrade.php::wp_install_defaults, single-site branch. Content rows use raw
/// wpdb inserts in the source, so no post/term/comment hooks fire.
fn install_defaults<C: SiteInstallContext>(
    ctx: &mut C,
    user_id: u64,
    input: &Install<'_>,
) -> Result<(), ModelError> {
    let cat_slug = wprs_formatting::slug::sanitize_title::<_, std::convert::Infallible>(
        ctx,
        b"Uncategorized",
        b"",
    )?;
    ctx.insert_row(
        "terms",
        &[
            ("term_id", Field::Int(1)),
            ("name", Field::text("Uncategorized")),
            ("slug", Field::Text(cat_slug)),
            ("term_group", Field::Int(0)),
        ],
    )?;
    let cat_tt_id = ctx.insert_row(
        "term_taxonomy",
        &[
            ("term_id", Field::Int(1)),
            ("taxonomy", Field::text("category")),
            ("description", Field::text("")),
            ("parent", Field::Int(0)),
            ("count", Field::Int(1)),
        ],
    )?;

    let now = now(ctx)?;
    let home = option_bytes(ctx, "home")?;
    let post_name = wprs_formatting::slug::sanitize_title::<_, std::convert::Infallible>(
        ctx,
        b"hello-world",
        b"",
    )?;
    let mut fields = post_fields(
        user_id,
        &now,
        FIRST_POST.into(),
        "Hello world!",
        &post_name,
        [home.as_slice(), b"/?p=1"].concat(),
    );
    fields.extend([
        ("comment_count", Field::Int(1)),
        ("to_ping", Field::text("")),
        ("pinged", Field::text("")),
        ("post_content_filtered", Field::text("")),
    ]);
    ctx.insert_row("posts", &fields)?;
    ctx.insert_row(
        "term_relationships",
        &[
            ("term_taxonomy_id", Field::Int(cat_tt_id as i64)),
            ("object_id", Field::Int(1)),
        ],
    )?;
    // esc_url() of these constant ASCII URLs returns them unchanged.
    ctx.insert_row(
        "comments",
        &[
            ("comment_post_ID", Field::Int(1)),
            ("comment_author", Field::text("A WordPress Commenter")),
            (
                "comment_author_email",
                Field::text("wapuu@wordpress.example"),
            ),
            ("comment_author_url", Field::text("https://wordpress.org/")),
            ("comment_date", Field::text(&now.0)),
            ("comment_date_gmt", Field::text(&now.1)),
            ("comment_content", Field::text(FIRST_COMMENT)),
            ("comment_type", Field::text("comment")),
        ],
    )?;

    let admin = admin_url(ctx, input)?;
    let home = option_bytes(ctx, "home")?;
    let mut fields = post_fields(
        user_id,
        &now,
        first_page(&admin),
        "Sample Page",
        b"sample-page",
        [home.as_slice(), b"/?page_id=2"].concat(),
    );
    fields.insert(5, ("comment_status", Field::text("closed")));
    fields.extend([
        ("post_type", Field::text("page")),
        ("to_ping", Field::text("")),
        ("pinged", Field::text("")),
        ("post_content_filtered", Field::text("")),
    ]);
    ctx.insert_row("posts", &fields)?;
    ctx.insert_row(
        "postmeta",
        &[
            ("post_id", Field::Int(2)),
            ("meta_key", Field::text("_wp_page_template")),
            ("meta_value", Field::text("default")),
        ],
    )?;

    // WP_Privacy_Policy_Content::get_default_content(): get_bloginfo('url',
    // 'display') then the deprecated content filter (adapter not ported).
    let url = home_url(ctx, input)?;
    let url = string(
        apply_filters(ctx, "bloginfo_url", Value::String(url), &[text(b"url")]),
        "non-string bloginfo_url result",
    )?;
    if ctx
        .hooks()
        .has("wp_get_default_privacy_policy_content", None, None)
        .to_bool()
    {
        return Err(ModelError::Unsupported(
            "deprecated wp_get_default_privacy_policy_content adapter",
        ));
    }
    let content = default_privacy_policy_content(&url);
    let home = option_bytes(ctx, "home")?;
    let mut fields = post_fields(
        user_id,
        &now,
        content,
        "Privacy Policy",
        b"privacy-policy",
        [home.as_slice(), b"/?page_id=3"].concat(),
    );
    fields.insert(5, ("comment_status", Field::text("closed")));
    fields.extend([
        ("post_type", Field::text("page")),
        ("post_status", Field::text("draft")),
        ("to_ping", Field::text("")),
        ("pinged", Field::text("")),
        ("post_content_filtered", Field::text("")),
    ]);
    ctx.insert_row("posts", &fields)?;
    ctx.insert_row(
        "postmeta",
        &[
            ("post_id", Field::Int(3)),
            ("meta_key", Field::text("_wp_page_template")),
            ("meta_value", Field::text("default")),
        ],
    )?;
    wprs_options::update(
        ctx,
        "wp_page_for_privacy_policy",
        Value::Int(3),
        &Value::Null,
    )?;

    let mut widgets = PhpArray::new();
    for (id, content) in [
        (2, "<!-- wp:search /-->"),
        (
            3,
            "<!-- wp:group --><div class=\"wp-block-group\"><!-- wp:heading --><h2>Recent Posts</h2><!-- /wp:heading --><!-- wp:latest-posts /--></div><!-- /wp:group -->",
        ),
        (
            4,
            "<!-- wp:group --><div class=\"wp-block-group\"><!-- wp:heading --><h2>Recent Comments</h2><!-- /wp:heading --><!-- wp:latest-comments {\"displayAvatar\":false,\"displayDate\":false,\"displayExcerpt\":false} /--></div><!-- /wp:group -->",
        ),
        (
            5,
            "<!-- wp:group --><div class=\"wp-block-group\"><!-- wp:heading --><h2>Archives</h2><!-- /wp:heading --><!-- wp:archives /--></div><!-- /wp:group -->",
        ),
        (
            6,
            "<!-- wp:group --><div class=\"wp-block-group\"><!-- wp:heading --><h2>Categories</h2><!-- /wp:heading --><!-- wp:categories /--></div><!-- /wp:group -->",
        ),
    ] {
        let mut widget = PhpArray::new();
        widget.insert(key("content"), text(content.as_bytes()));
        widgets.insert(Key::Int(id), Value::Array(widget));
    }
    widgets.insert(key("_multiwidget"), Value::Int(1));
    wprs_options::update(ctx, "widget_block", Value::Array(widgets), &Value::Null)?;

    let list = |ids: &[&str]| {
        let mut list = PhpArray::new();
        for (index, id) in ids.iter().enumerate() {
            list.insert(Key::Int(index as i64), text(id.as_bytes()));
        }
        Value::Array(list)
    };
    let mut sidebars = PhpArray::new();
    sidebars.insert(key("wp_inactive_widgets"), Value::Array(PhpArray::new()));
    sidebars.insert(key("sidebar-1"), list(&["block-2", "block-3", "block-4"]));
    sidebars.insert(key("sidebar-2"), list(&["block-5", "block-6"]));
    sidebars.insert(key("array_version"), Value::Int(3));
    wprs_options::update(
        ctx,
        "sidebars_widgets",
        Value::Array(sidebars),
        &Value::Null,
    )?;

    meta::update(
        ctx,
        MetaType::User,
        user_id,
        b"show_welcome_panel",
        Value::Int(1),
    )?;
    Ok(())
}

/// admin-filters.php user callbacks, in pinned order.
pub fn register_admin_defaults<C: SiteInstallContext + 'static>(
    registry: &mut wprs_hooks::Registry<C>,
) {
    // WP_Internal_Pointers::dismiss_pointers_for_new_users.
    registry.add(
        "user_register",
        "WP_Internal_Pointers::dismiss_pointers_for_new_users",
        10,
        wprs_hooks::Callback {
            accepted_args: 1,
            function: std::sync::Arc::new(|ctx: &mut C, args| {
                let Some(Value::Int(user_id)) = args.first() else {
                    return Value::Null;
                };
                let result = meta::update(
                    ctx,
                    MetaType::User,
                    *user_id as u64,
                    b"dismissed_wp_pointers",
                    text(b""),
                )
                .map(|_| ());
                if let Err(error) = result {
                    ctx.deferred_error().get_or_insert(error);
                }
                Value::Null
            }),
        },
    );
}
