//! wp-admin/includes/schema.php::populate_options, single-site English defaults.
use std::collections::HashSet;
use wprs_hooks::do_action;
use wprs_options::{OptionError, OptionsWriteContext, transients::TransientCleanupContext};
use wprs_php::{Key, PhpArray, Value, decode_stored, encode_stored};

pub type InitialOption = (Vec<u8>, Vec<u8>, &'static str);
pub trait InstallContext: OptionsWriteContext + TransientCleanupContext {
    fn insert_initial_options(&mut self, rows: &[InitialOption]) -> Result<(), OptionError>;
    fn delete_obsolete_rss_options(&mut self) -> Result<(), OptionError>;
}
/// URL discovery and theme resolution belong to the caller. These are the
/// resolved wp_guess_url and default-theme values, not request-global state.
pub struct Defaults<'a> {
    pub url: &'a str,
    pub theme: &'a str,
}
fn string(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}
fn key(text: &str) -> Key {
    Key::from_bytes(text.as_bytes().to_vec())
}

/// schema.php::populate_options default table. Locale selection/translation is
/// still pending; this stage deliberately exposes the pinned English defaults.
fn defaults(input: &Defaults<'_>, now: i64) -> Result<PhpArray, OptionError> {
    let lifespan = now
        .checked_add(6 * 30 * 24 * 60 * 60)
        .ok_or(OptionError::Clock)?;
    let mut defaults = PhpArray::new();
    defaults.insert(key("siteurl"), string(input.url));
    defaults.insert(key("home"), string(input.url));
    defaults.insert(key("blogname"), string("My Site"));
    defaults.insert(key("blogdescription"), string(""));
    defaults.insert(key("users_can_register"), Value::Int(0));
    defaults.insert(key("admin_email"), string("you@example.com"));
    defaults.insert(key("start_of_week"), string("1"));
    defaults.insert(key("use_balanceTags"), Value::Int(0));
    defaults.insert(key("use_smilies"), Value::Int(1));
    defaults.insert(key("require_name_email"), Value::Int(1));
    defaults.insert(key("comments_notify"), Value::Int(1));
    defaults.insert(key("posts_per_rss"), Value::Int(10));
    defaults.insert(key("rss_use_excerpt"), Value::Int(0));
    defaults.insert(key("mailserver_url"), string("mail.example.com"));
    defaults.insert(key("mailserver_login"), string("login@example.com"));
    defaults.insert(key("mailserver_pass"), string(""));
    defaults.insert(key("mailserver_port"), Value::Int(110));
    defaults.insert(key("default_category"), Value::Int(1));
    defaults.insert(key("default_comment_status"), string("open"));
    defaults.insert(key("default_ping_status"), string("open"));
    defaults.insert(key("default_pingback_flag"), Value::Int(1));
    defaults.insert(key("posts_per_page"), Value::Int(10));
    defaults.insert(key("date_format"), string("F j, Y"));
    defaults.insert(key("time_format"), string("g:i a"));
    defaults.insert(key("links_updated_date_format"), string("F j, Y g:i a"));
    defaults.insert(key("comment_moderation"), Value::Int(0));
    defaults.insert(key("moderation_notify"), Value::Int(1));
    defaults.insert(key("permalink_structure"), string(""));
    defaults.insert(key("rewrite_rules"), string(""));
    defaults.insert(key("hack_file"), Value::Int(0));
    defaults.insert(key("blog_charset"), string("UTF-8"));
    defaults.insert(key("moderation_keys"), string(""));
    defaults.insert(key("active_plugins"), Value::Array(PhpArray::new()));
    defaults.insert(key("category_base"), string(""));
    defaults.insert(key("ping_sites"), string("https://rpc.pingomatic.com/"));
    defaults.insert(key("comment_max_links"), Value::Int(2));
    defaults.insert(key("gmt_offset"), string("0"));
    defaults.insert(key("default_email_category"), Value::Int(1));
    defaults.insert(key("recently_edited"), string(""));
    defaults.insert(key("template"), string(input.theme));
    defaults.insert(key("stylesheet"), string(input.theme));
    defaults.insert(key("comment_registration"), Value::Int(0));
    defaults.insert(key("html_type"), string("text/html"));
    defaults.insert(key("use_trackback"), Value::Int(0));
    defaults.insert(key("default_role"), string("subscriber"));
    defaults.insert(
        key("db_version"),
        Value::Int(
            wprs_db::DB_VERSION
                .parse()
                .expect("pinned database version"),
        ),
    );
    defaults.insert(key("uploads_use_yearmonth_folders"), Value::Int(1));
    defaults.insert(key("upload_path"), string(""));
    defaults.insert(key("blog_public"), string("1"));
    defaults.insert(key("default_link_category"), Value::Int(2));
    defaults.insert(key("show_on_front"), string("posts"));
    defaults.insert(key("tag_base"), string(""));
    defaults.insert(key("show_avatars"), string("1"));
    defaults.insert(key("avatar_rating"), string("G"));
    defaults.insert(key("upload_url_path"), string(""));
    defaults.insert(key("thumbnail_size_w"), Value::Int(150));
    defaults.insert(key("thumbnail_size_h"), Value::Int(150));
    defaults.insert(key("thumbnail_crop"), Value::Int(1));
    defaults.insert(key("medium_size_w"), Value::Int(300));
    defaults.insert(key("medium_size_h"), Value::Int(300));
    defaults.insert(key("avatar_default"), string("mystery"));
    defaults.insert(key("large_size_w"), Value::Int(1024));
    defaults.insert(key("large_size_h"), Value::Int(1024));
    defaults.insert(key("image_default_link_type"), string("none"));
    defaults.insert(key("image_default_size"), string(""));
    defaults.insert(key("image_default_align"), string(""));
    defaults.insert(key("close_comments_for_old_posts"), Value::Int(0));
    defaults.insert(key("close_comments_days_old"), Value::Int(14));
    defaults.insert(key("thread_comments"), Value::Int(1));
    defaults.insert(key("thread_comments_depth"), Value::Int(5));
    defaults.insert(key("page_comments"), Value::Int(0));
    defaults.insert(key("comments_per_page"), Value::Int(50));
    defaults.insert(key("default_comments_page"), string("newest"));
    defaults.insert(key("comment_order"), string("asc"));
    defaults.insert(key("sticky_posts"), Value::Array(PhpArray::new()));
    defaults.insert(key("widget_categories"), Value::Array(PhpArray::new()));
    defaults.insert(key("widget_text"), Value::Array(PhpArray::new()));
    defaults.insert(key("widget_rss"), Value::Array(PhpArray::new()));
    defaults.insert(key("uninstall_plugins"), Value::Array(PhpArray::new()));
    defaults.insert(key("timezone_string"), string(""));
    defaults.insert(key("page_for_posts"), Value::Int(0));
    defaults.insert(key("page_on_front"), Value::Int(0));
    defaults.insert(key("default_post_format"), Value::Int(0));
    defaults.insert(key("link_manager_enabled"), Value::Int(0));
    defaults.insert(key("finished_splitting_shared_terms"), Value::Int(1));
    defaults.insert(key("site_icon"), Value::Int(0));
    defaults.insert(key("medium_large_size_w"), Value::Int(768));
    defaults.insert(key("medium_large_size_h"), Value::Int(0));
    defaults.insert(key("wp_page_for_privacy_policy"), Value::Int(0));
    defaults.insert(key("show_comments_cookies_opt_in"), Value::Int(1));
    defaults.insert(key("admin_email_lifespan"), Value::Int(lifespan));
    defaults.insert(key("disallowed_keys"), string(""));
    defaults.insert(key("comment_previously_approved"), Value::Int(1));
    defaults.insert(
        key("auto_plugin_theme_update_emails"),
        Value::Array(PhpArray::new()),
    );
    defaults.insert(key("auto_update_core_dev"), string("enabled"));
    defaults.insert(key("auto_update_core_minor"), string("enabled"));
    defaults.insert(key("auto_update_core_major"), string("enabled"));
    defaults.insert(
        key("wp_force_deactivated_plugins"),
        Value::Array(PhpArray::new()),
    );
    defaults.insert(key("wp_attachment_pages_enabled"), Value::Int(0));
    defaults.insert(key("wp_notes_notify"), Value::Int(1));
    defaults.insert(
        key("initial_db_version"),
        Value::Int(
            wprs_db::DB_VERSION
                .parse()
                .expect("pinned database version"),
        ),
    );
    Ok(defaults)
}

/// schema.php::populate_options. Prepare every missing value before the source's
/// single bulk insert. Existing values are preserved, overrides precede defaults,
/// and source option/deletion hooks remain active. No ownership marker is added.
pub fn populate_options<C: InstallContext>(
    ctx: &mut C,
    input: &Defaults<'_>,
    overrides: &PhpArray,
) -> Result<usize, OptionError> {
    do_action(ctx, "populate_options", &[]);
    let mut options = overrides.clone();
    for (name, value) in defaults(input, ctx.unix_time()?)?.iter() {
        if options.get(name).is_none() {
            options.insert(name.clone(), value.clone());
        }
    }
    let names = options
        .iter()
        .map(|(name, _)| match name {
            Key::String(name) => Ok(name.clone()),
            _ => Err(OptionError::Unsupported("numeric installer option names")),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let existing = ctx
        .option_rows_named(&names)?
        .into_iter()
        .map(|(name, _)| name)
        .collect::<HashSet<_>>();
    let mut rows = Vec::new();
    for (name, value) in options.iter() {
        let Key::String(name) = name else {
            unreachable!("validated option name")
        };
        if existing.contains(name) {
            continue;
        }
        let name_string = std::str::from_utf8(name)
            .map_err(|_| OptionError::Unsupported("invalid UTF-8 installer option name"))?;
        let sanitized =
            wprs_formatting::sanitize_option(ctx, name_string, value.clone()).map_err(|error| {
                match error {
                    wprs_formatting::SanitizeError::Context(error) => error,
                    wprs_formatting::SanitizeError::Unsupported(part) => {
                        OptionError::Unsupported(part)
                    }
                }
            })?;
        let value = encode_stored(&sanitized).map_err(|_| OptionError::Storage)?;
        let autoload = if matches!(
            name_string,
            "moderation_keys"
                | "recently_edited"
                | "disallowed_keys"
                | "uninstall_plugins"
                | "auto_plugin_theme_update_emails"
        ) {
            "off"
        } else {
            "on"
        };
        rows.push((name.clone(), value, autoload));
    }
    if !rows.is_empty() {
        ctx.insert_initial_options(&rows)?;
    }
    // upgrade.php::__get_option('home') falls back to raw siteurl before the
    // falsey check; neither read uses option filters or the request cache.
    let mut home = ctx.option_value(b"home")?.unwrap_or_default();
    if home.is_empty() || home == b"0" {
        home = ctx.option_value(b"siteurl")?.unwrap_or_default();
    }
    while matches!(home.last(), Some(b'/' | b'\\')) {
        home.pop();
    }
    if !decode_stored(&home).to_bool() {
        wprs_options::update(ctx, "home", string(input.url), &Value::Null)?;
    }
    for name in UNUSED_OPTIONS {
        wprs_options::delete(ctx, name)?;
    }
    ctx.delete_obsolete_rss_options()?;
    wprs_options::transients::delete_expired(ctx, true)?;
    Ok(rows.len())
}

// schema.php::populate_options obsolete option names, retaining source order.
const UNUSED_OPTIONS: &[&str] = &[
    "blodotgsping_url",
    "bodyterminator",
    "emailtestonly",
    "phoneemail_separator",
    "smilies_directory",
    "subjectprefix",
    "use_bbcode",
    "use_blodotgsping",
    "use_phoneemail",
    "use_quicktags",
    "use_weblogsping",
    "weblogs_cache_file",
    "use_preview",
    "use_htmltrans",
    "smilies_directory",
    "fileupload_allowedusers",
    "use_phoneemail",
    "default_post_status",
    "default_post_category",
    "archive_mode",
    "time_difference",
    "links_minadminlevel",
    "links_use_adminlevels",
    "links_rating_type",
    "links_rating_char",
    "links_rating_ignore_zero",
    "links_rating_single_image",
    "links_rating_image0",
    "links_rating_image1",
    "links_rating_image2",
    "links_rating_image3",
    "links_rating_image4",
    "links_rating_image5",
    "links_rating_image6",
    "links_rating_image7",
    "links_rating_image8",
    "links_rating_image9",
    "links_recently_updated_time",
    "links_recently_updated_prepend",
    "links_recently_updated_append",
    "weblogs_cacheminutes",
    "comment_allowed_tags",
    "search_engine_friendly_urls",
    "default_geourl_lat",
    "default_geourl_lon",
    "use_default_geourl",
    "weblogs_xml_url",
    "new_users_can_blog",
    "_wpnonce",
    "_wp_http_referer",
    "Update",
    "action",
    "rich_editing",
    "autosave_interval",
    "deactivated_plugins",
    "can_compress_scripts",
    "page_uris",
    "update_core",
    "update_plugins",
    "update_themes",
    "doing_cron",
    "random_seed",
    "rss_excerpt_length",
    "secret",
    "use_linksupdate",
    "default_comment_status_page",
    "wporg_popular_tags",
    "what_to_show",
    "rss_language",
    "language",
    "enable_xmlrpc",
    "enable_app",
    "embed_autourls",
    "default_post_edit_rows",
    "gzipcompression",
    "advanced_edit",
];
