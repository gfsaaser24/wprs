//! wp-admin/options-reading.php (Settings > Reading).
use super::page::{Admin, esc_attr, lossy, option, option_bytes};
use super::profile::nonce_field;
use super::{Result, require_unhooked};
use crate::Ctx;
use wprs_php::Value;
use wprs_query::QueryContext as _;

/// options-reading.php up to admin-header.php. Err(message) is the
/// manage_options wp_die().
pub(crate) fn reading_prepare(
    ctx: &mut Ctx,
    admin: &mut Admin,
) -> Result<std::result::Result<(), String>> {
    if !admin.can(ctx, "manage_options")? {
        return Ok(Err(
            "Sorry, you are not allowed to manage options for this site.".into(),
        ));
    }
    require_unhooked(ctx, "blog_privacy_selector")?;
    admin.title = "Reading Settings".into();
    admin.parent_file = "options-general.php".into();
    // options_reading_add_js() on admin_head.
    admin.admin_head.push_str("<script>\n\tjQuery( function($) {\n\t\tvar section = $('#front-static-pages'),\n\t\t\tstaticPage = section.find('input:radio[value=\"page\"]'),\n\t\t\tselects = section.find('select'),\n\t\t\tcheck_disabled = function(){\n\t\t\t\tselects.prop( 'disabled', ! staticPage.prop('checked') );\n\t\t\t};\n\t\tcheck_disabled();\n\t\tsection.find( 'input:radio' ).on( 'change', check_disabled );\n\t} );\n</script>\n\t");
    admin.screen.add_help((
        "overview".into(),
        "Overview".into(),
        "<p>This screen contains the settings that affect the display of your content.</p><p>You can choose what&#8217;s displayed on the homepage of your site. It can be posts in reverse chronological order (classic blog), or a fixed/static page. To set a static homepage, you first need to create two <a href=\"post-new.php?post_type=page\">Pages</a>. One will become the homepage, and the other will be where your posts are displayed.</p><p>You can also control the display of your content in RSS feeds, including the maximum number of posts to display and whether to show full text or an excerpt. <a href=\"https://developer.wordpress.org/advanced-administration/wordpress/feeds/\">Learn more about feeds</a>.</p><p>You must click the Save Changes button at the bottom of the screen for new settings to take effect.</p>".into(),
    ));
    admin.screen.add_help((
        "site-visibility".into(),
        "Search engine visibility".into(),
        "<p>You can choose whether or not your site will be crawled by robots, ping services, and spiders. If you want those services to ignore your site, click the checkbox next to &#8220;Discourage search engines from indexing this site&#8221; and click the Save Changes button at the bottom of the screen.</p><p>Note that even when set to discourage search engines, your site is still visible on the web and not all search engines adhere to this directive.</p><p>When this setting is in effect, a reminder is shown in the At a Glance box of the Dashboard that says, &#8220;Search engines discouraged&#8221;, to remind you that you have directed search engines to not crawl your site.</p>".into(),
    ));
    admin.screen.set_help_sidebar("<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/settings-reading-screen/\">Documentation on Reading Settings</a></p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>".into());
    Ok(Ok(()))
}

/// checked( $helper, $current ): string comparison of both values.
pub(crate) fn checked_helper(helper: &str, current: &Value) -> &'static str {
    checked(helper, current)
}

fn checked(helper: &str, current: &Value) -> &'static str {
    let current = match current {
        Value::String(s) => s.clone(),
        Value::Int(n) => n.to_string().into_bytes(),
        Value::Bool(true) => b"1".to_vec(),
        _ => Vec::new(),
    };
    if helper.as_bytes() == current.as_slice() {
        " checked='checked'"
    } else {
        ""
    }
}

/// settings_fields( $option_group ).
pub(crate) fn settings_fields(ctx: &mut Ctx, group: &str) -> Result<String> {
    Ok(format!(
        "<input type='hidden' name='option_page' value='{}' /><input type=\"hidden\" name=\"action\" value=\"update\" />{}",
        esc_attr(ctx, group.as_bytes())?,
        nonce_field(ctx, &format!("{group}-options"), "_wpnonce")?
    ))
}

/// do_settings_fields()/do_settings_sections() with no registered sections
/// or fields print nothing.
pub(crate) fn require_no_settings_sections(ctx: &mut Ctx) -> Result<()> {
    // add_settings_section()/add_settings_field() are only reachable from
    // admin_init and screen hooks, which are refused while hooked. A classic
    // theme's admin_init callbacks are ported Rust, and none registers
    // settings sections (no such API is ported).
    if wprs_theme::classic::loaded(ctx).is_some() {
        return Ok(());
    }
    require_unhooked(ctx, "admin_init")
}

/// options-reading.php after admin-header.php.
pub(crate) fn reading_render(ctx: &mut Ctx) -> Result<String> {
    require_no_settings_sections(ctx)?;
    let charset = option_bytes(ctx, "blog_charset")?;
    let utf8_charset =
        charset.eq_ignore_ascii_case(b"utf-8") || charset.eq_ignore_ascii_case(b"utf8");
    let mut out = String::from(
        "<div class=\"wrap\">\n<h1>Reading Settings</h1>\n\n<form method=\"post\" action=\"options.php\">\n",
    );
    out.push_str(&settings_fields(ctx, "reading")?);
    out.push('\n');
    let p = ctx.table_prefix();
    let pages = wprs_query::QueryContext::query_column(
        ctx,
        &format!(
            "SELECT COUNT(*) FROM {p}posts WHERE (post_type = 'page' AND post_status = 'publish')"
        ),
    )
    .map_err(|e| e.to_string())?;
    let mut show_on_front = option(ctx, "show_on_front")?;
    if pages.first().is_none_or(|n| n == b"0") {
        out.push_str("<input name=\"show_on_front\" type=\"hidden\" value=\"posts\" />\n<table class=\"form-table\" role=\"presentation\">\n\t");
        if show_on_front != Value::String(b"posts".to_vec()) {
            wprs_options::update(
                ctx,
                "show_on_front",
                Value::String(b"posts".to_vec()),
                &Value::Null,
            )
            .map_err(|e| e.to_string())?;
        }
    } else {
        let page_on_front = option(ctx, "page_on_front")?;
        let page_for_posts = option(ctx, "page_for_posts")?;
        if show_on_front == Value::String(b"page".to_vec())
            && !page_on_front.to_bool()
            && !page_for_posts.to_bool()
        {
            wprs_options::update(
                ctx,
                "show_on_front",
                Value::String(b"posts".to_vec()),
                &Value::Null,
            )
            .map_err(|e| e.to_string())?;
            show_on_front = Value::String(b"posts".to_vec());
        }
        out.push_str("<table class=\"form-table\" role=\"presentation\">\n<tr>\n<th scope=\"row\">Your homepage displays</th>\n<td id=\"front-static-pages\"><fieldset>\n\t<legend class=\"screen-reader-text\"><span>Your homepage displays</span></legend>\n\t<p><label>\n\t\t<input name=\"show_on_front\" type=\"radio\" value=\"posts\" ");
        out.push_str(checked("posts", &show_on_front));
        out.push_str(" />\n\t\tYour latest posts\t</label>\n\t</p>\n\t<p><label>\n\t\t<input name=\"show_on_front\" type=\"radio\" value=\"page\" ");
        out.push_str(checked("page", &show_on_front));
        out.push_str(" />\n\t\tA <a href=\"edit.php?post_type=page\">static page</a> (select below)\t</label>\n\t</p>\n<ul>\n");
        for (name, label, selected) in [
            ("page_on_front", "Homepage", &page_on_front),
            ("page_for_posts", "Posts page", &page_for_posts),
        ] {
            out.push_str(&format!(
                "\t<li><label for=\"{name}\">\n\t{label}: <select name='{name}' id='{name}'>\n\t<option value=\"0\">&mdash; Select &mdash;</option>\n{}</select>\n</label></li>\n",
                super::edit::page_options(ctx, "post_title ASC", selected.to_int())?
            ));
        }
        out.push_str("</ul>\n\t");
        if show_on_front == Value::String(b"page".to_vec()) && page_for_posts == page_on_front {
            out.push_str("<div id=\"front-page-warning\" class=\"notice notice-warning inline\"><p><strong>Warning:</strong> these pages should not be the same!</p></div>");
        }
        let privacy = option(ctx, "wp_page_for_privacy_policy")?;
        if privacy.to_bool() && (page_for_posts == privacy || page_on_front == privacy) {
            out.push_str("<div id=\"privacy-policy-page-warning\" class=\"notice notice-warning inline\"><p><strong>Warning:</strong> these pages should not be the same as your Privacy Policy page!</p></div>");
        }
        out.push_str("</fieldset></td>\n</tr>\n");
    }
    let value = |ctx: &mut Ctx, name: &str| -> Result<String> {
        let raw = option_bytes(ctx, name)?;
        esc_attr(ctx, &raw)
    };
    out.push_str(&format!("<tr>\n<th scope=\"row\"><label for=\"posts_per_page\">Number of recent posts shown on archive pages</label></th>\n<td>\n<input name=\"posts_per_page\" type=\"number\" step=\"1\" min=\"1\" id=\"posts_per_page\" value=\"{}\" class=\"small-text\" />\n</td>\n</tr>\n", value(ctx, "posts_per_page")?));
    out.push_str(&format!("<tr>\n<th scope=\"row\"><label for=\"posts_per_rss\">Number of recent items shown in syndication feeds</label></th>\n<td><input name=\"posts_per_rss\" type=\"number\" step=\"1\" min=\"1\" id=\"posts_per_rss\" value=\"{}\" class=\"small-text\" /></td>\n</tr>\n\n", value(ctx, "posts_per_rss")?));
    let excerpt = option(ctx, "rss_use_excerpt")?;
    out.push_str(&format!("<tr>\n<th scope=\"row\">For each post in a feed, include </th>\n<td><fieldset>\n\t<legend class=\"screen-reader-text\"><span>For each post in a feed, include</span></legend>\n\t<p>\n\t\t<label><input name=\"rss_use_excerpt\" type=\"radio\" value=\"0\" {}\t/> Full text</label><br />\n\t\t<label><input name=\"rss_use_excerpt\" type=\"radio\" value=\"1\" {} /> Excerpt</label>\n\t</p>\n\t<p class=\"description\">\n\t\tYour theme determines how content is displayed in browsers. <a href=\"https://developer.wordpress.org/advanced-administration/wordpress/feeds/\">Learn more about feeds</a>.\t</p>\n</fieldset></td>\n</tr>\n\n", checked("0", &excerpt), checked("1", &excerpt)));
    let public = option(ctx, "blog_public")?;
    out.push_str(&format!("<tr class=\"option-site-visibility\">\n<th scope=\"row\">Search engine visibility </th>\n<td><fieldset>\n\t<legend class=\"screen-reader-text\"><span>Search engine visibility</span></legend>\n\t<label for=\"blog_public\"><input name=\"blog_public\" type=\"checkbox\" id=\"blog_public\" value=\"0\" {} />\n\tDiscourage search engines from indexing this site</label>\n\t<p class=\"description\">It is up to search engines to honor this request.</p>\n</fieldset></td>\n</tr>\n\n", checked("0", &public)));
    if !utf8_charset {
        let escaped_charset = esc_attr(ctx, &charset)?;
        out.push_str(&format!("<tr><th scope=\"row\"><label for=\"blog_charset\">Encoding for pages and feeds</label></th><td><input name=\"blog_charset\" type=\"text\" id=\"blog_charset\" value=\"{escaped_charset}\" class=\"regular-text\" /><p class=\"description\">The <a href=\"https://wordpress.org/documentation/article/wordpress-glossary/#character-set\">character encoding</a> of your site (UTF-8 is recommended)</p></td></tr>"));
    }
    out.push_str("</table>\n\n\n<p class=\"submit\"><input type=\"submit\" name=\"submit\" id=\"submit\" class=\"button button-primary\" value=\"Save Changes\"  /></p></form>\n</div>\n");
    Ok(out)
}

/// The manage_options check every settings screen starts with, then its
/// title and help sidebar. Err(message) is the wp_die().
fn settings_screen(
    ctx: &mut Ctx,
    admin: &mut Admin,
    title: &str,
    docs: &str,
) -> Result<std::result::Result<(), String>> {
    if !admin.can(ctx, "manage_options")? {
        return Ok(Err(
            "Sorry, you are not allowed to manage options for this site.".into(),
        ));
    }
    admin.title = title.into();
    admin.parent_file = "options-general.php".into();
    admin.screen.set_help_sidebar(format!(
        "<p><strong>For more information:</strong></p><p>{docs}</p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>"
    ));
    Ok(Ok(()))
}

/// form_option( $name ): esc_attr( get_option( $name ) ).
pub(crate) fn form_option(ctx: &mut Ctx, name: &str) -> Result<String> {
    let value = option_bytes(ctx, name)?;
    esc_attr(ctx, &value)
}

/// checked( '1', get_option( $name ) ).
fn checked_option(ctx: &mut Ctx, helper: &str, name: &str) -> Result<&'static str> {
    Ok(checked(helper, &option(ctx, name)?))
}

/// selected( $helper, get_option( $name ) ).
fn selected_option(ctx: &mut Ctx, helper: &str, name: &str) -> Result<&'static str> {
    Ok(match checked(helper, &option(ctx, name)?) {
        "" => "",
        _ => " selected='selected'",
    })
}

/// options-discussion.php up to admin-header.php.
pub(crate) fn discussion_prepare(
    ctx: &mut Ctx,
    admin: &mut Admin,
) -> Result<std::result::Result<(), String>> {
    if let Err(message) = settings_screen(
        ctx,
        admin,
        "Discussion Settings",
        "<a href=\"https://wordpress.org/documentation/article/settings-discussion-screen/\">Documentation on Discussion Settings</a>",
    )? {
        return Ok(Err(message));
    }
    for hook in [
        "thread_comments_depth_max",
        "avatar_defaults",
        "default_avatar_select",
        "pre_option_show_avatars",
    ] {
        require_unhooked(ctx, hook)?;
    }
    admin.screen.add_help((
        "overview".into(),
        "Overview".into(),
        "<p>This screen provides many options for controlling the management and display of comments and links to your posts/pages. So many, in fact, they will not all fit here! :) Use the documentation links to get information on what each discussion setting does.</p><p>You must click the Save Changes button at the bottom of the screen for new settings to take effect.</p>".into(),
    ));
    // options_discussion_add_js on admin_print_footer_scripts.
    admin.footer_scripts.push_str("\t<script>\n\t(function($){\n\t\tvar parent = $( '#show_avatars' ),\n\t\t\tchildren = $( '.avatar-settings' );\n\t\tparent.on( 'change', function(){\n\t\t\tchildren.toggleClass( 'hide-if-js', ! this.checked );\n\t\t});\n\t})(jQuery);\n\t</script>\n\t");
    Ok(Ok(()))
}

/// options-discussion.php after admin-header.php.
pub(crate) fn discussion_render(ctx: &mut Ctx) -> Result<String> {
    require_no_settings_sections(ctx)?;
    let mut out = String::from(
        "<div class=\"wrap\">\n<h1>Discussion Settings</h1>\n\n<form method=\"post\" action=\"options.php\">\n",
    );
    out.push_str(&settings_fields(ctx, "discussion")?);
    out.push_str("\n<table class=\"form-table indent-children\" role=\"presentation\">\n<tr>\n<th scope=\"row\">Default post settings</th>\n<td><fieldset><legend class=\"screen-reader-text\"><span>Default post settings</span></legend>\n");
    let check = |ctx: &mut Ctx, name: &str, value: &str, label: &str| -> Result<String> {
        Ok(format!(
            "<label for=\"{name}\">\n<input name=\"{name}\" type=\"checkbox\" id=\"{name}\" value=\"{value}\" {} />\n{label}</label>\n",
            checked_option(ctx, value, name)?
        ))
    };
    out.push_str(&check(
        ctx,
        "default_pingback_flag",
        "1",
        "Attempt to notify any blogs linked to from the post",
    )?);
    out.push_str("<br />\n");
    out.push_str(&check(
        ctx,
        "default_ping_status",
        "open",
        "Allow link notifications from other blogs (pingbacks and trackbacks) on new posts",
    )?);
    out.push_str("<br />\n");
    out.push_str(&check(
        ctx,
        "default_comment_status",
        "open",
        "Allow people to submit comments on new posts",
    )?);
    out.push_str("<br />\n<p class=\"description\">Individual posts may override these settings. Changes here will only be applied to new posts.</p>\n</fieldset></td>\n</tr>\n<tr>\n<th scope=\"row\">Other comment settings</th>\n<td><fieldset><legend class=\"screen-reader-text\"><span>Other comment settings</span></legend>\n");
    out.push_str(&format!("<label for=\"require_name_email\"><input type=\"checkbox\" name=\"require_name_email\" id=\"require_name_email\" value=\"1\" {} /> Comment author must fill out name and email</label>\n<br />\n", checked_option(ctx, "1", "require_name_email")?));
    out.push_str(&check(
        ctx,
        "comment_registration",
        "1",
        "Users must be registered and logged in to comment",
    )?);
    out.push_str("<br />\n");
    out.push_str(&format!("<input name=\"close_comments_for_old_posts\" type=\"checkbox\" id=\"close_comments_for_old_posts\" value=\"1\" {} /> <label for=\"close_comments_for_old_posts\">Automatically close comments on old posts</label>\n<ul>\n\t<li>\n\t\t<label for=\"close_comments_days_old\">Close comments when post is how many days old</label>\n\t\t<input name=\"close_comments_days_old\" type=\"number\" step=\"1\" min=\"0\" id=\"close_comments_days_old\" value=\"{}\" class=\"small-text\" />\n\t</li>\n</ul>\n\n", checked_option(ctx, "1", "close_comments_for_old_posts")?, form_option(ctx, "close_comments_days_old")?));
    out.push_str(&format!("<input name=\"show_comments_cookies_opt_in\" type=\"checkbox\" id=\"show_comments_cookies_opt_in\" value=\"1\" {} />\n<label for=\"show_comments_cookies_opt_in\">Show comments cookies opt-in checkbox, allowing comment author cookies to be set</label>\n<br />\n", checked_option(ctx, "1", "show_comments_cookies_opt_in")?));
    out.push_str(&format!("<input name=\"thread_comments\" type=\"checkbox\" id=\"thread_comments\" value=\"1\" {} />\n<label for=\"thread_comments\">Enable threaded (nested) comments</label>\n", checked_option(ctx, "1", "thread_comments")?));
    let depth = option(ctx, "thread_comments_depth")?.to_int();
    let mut select =
        String::from("<select name=\"thread_comments_depth\" id=\"thread_comments_depth\">");
    for i in 2..=10 {
        let sel = if depth == i {
            " selected='selected'"
        } else {
            ""
        };
        select.push_str(&format!("<option value='{i}'{sel}>{i}</option>"));
    }
    select.push_str("</select>");
    out.push_str(&format!("\n<ul>\n\t<li>\n\t\t<label for=\"thread_comments_depth\">Number of levels for threaded (nested) comments</label>\n\t\t{select}\t</li>\n</ul>\n</fieldset></td>\n</tr>\n\n<tr>\n<th scope=\"row\">Comment Pagination</th>\n<td><fieldset><legend class=\"screen-reader-text\"><span>Comment Pagination</span></legend>\n"));
    out.push_str(&format!("<input name=\"page_comments\" type=\"checkbox\" id=\"page_comments\" value=\"1\" {} />\n<label for=\"page_comments\">Break comments into pages</label>\n<ul>\n\t<li>\n\t\t<label for=\"comments_per_page\">Top level comments per page</label>\n\t\t<input name=\"comments_per_page\" type=\"number\" step=\"1\" min=\"0\" id=\"comments_per_page\" value=\"{}\" class=\"small-text\" />\n\t</li>\n", checked_option(ctx, "1", "page_comments")?, form_option(ctx, "comments_per_page")?));
    out.push_str(&format!("\t<li>\n\t\t<label for=\"default_comments_page\">Comments page to display by default</label>\n\t\t<select name=\"default_comments_page\" id=\"default_comments_page\">\n\t\t\t<option value=\"newest\" {}>last page</option>\n\t\t\t<option value=\"oldest\" {}>first page</option>\n\t\t</select>\n\t</li>\n", selected_option(ctx, "newest", "default_comments_page")?, selected_option(ctx, "oldest", "default_comments_page")?));
    out.push_str(&format!("\t<li>\n\t\t<label for=\"comment_order\">Comments to display at the top of each page</label>\n\t\t<select name=\"comment_order\" id=\"comment_order\">\n\t\t\t<option value=\"asc\" {}>older</option>\n\t\t\t<option value=\"desc\" {}>newer</option>\n\t\t</select>\n\t</li>\n</ul>\n</fieldset></td>\n</tr>\n", selected_option(ctx, "asc", "comment_order")?, selected_option(ctx, "desc", "comment_order")?));
    out.push_str("<tr>\n<th scope=\"row\">Email me whenever</th>\n<td><fieldset><legend class=\"screen-reader-text\"><span>Email me whenever</span></legend>\n");
    out.push_str(&check(
        ctx,
        "comments_notify",
        "1",
        "Anyone posts a comment ",
    )?);
    out.push_str("<br />\n");
    out.push_str(&check(
        ctx,
        "moderation_notify",
        "1",
        "A comment is held for moderation ",
    )?);
    out.push_str("<br />\n");
    // checked( '1', get_option( 'wp_notes_notify', 1 ) ).
    let notes = wprs_options::get(ctx, "wp_notes_notify", Some(Value::Int(1)))
        .map_err(|e| e.to_string())?;
    out.push_str(&format!("<label for=\"wp_notes_notify\">\n<input name=\"wp_notes_notify\" type=\"checkbox\" id=\"wp_notes_notify\" value=\"1\" {} />\nAnyone posts a note </label>\n\n</fieldset></td>\n</tr>\n", checked("1", &notes)));
    out.push_str("<tr>\n<th scope=\"row\">Before a comment appears</th>\n<td><fieldset><legend class=\"screen-reader-text\"><span>Before a comment appears</span></legend>\n");
    out.push_str(&check(
        ctx,
        "comment_moderation",
        "1",
        "Comment must be manually approved ",
    )?);
    out.push_str(&format!("<br />\n<label for=\"comment_previously_approved\"><input type=\"checkbox\" name=\"comment_previously_approved\" id=\"comment_previously_approved\" value=\"1\" {} /> Comment author must have a previously approved comment</label>\n</fieldset></td>\n</tr>\n", checked_option(ctx, "1", "comment_previously_approved")?));
    let moderation = super::edit::esc_textarea(&option_bytes(ctx, "moderation_keys")?)?;
    out.push_str(&format!("<tr>\n<th scope=\"row\">Comment Moderation</th>\n<td><fieldset><legend class=\"screen-reader-text\"><span>Comment Moderation</span></legend>\n<p><label for=\"comment_max_links\">Number of links to allow in a comment before holding for moderation:</label>\n<input name=\"comment_max_links\" type=\"number\" step=\"1\" min=\"0\" id=\"comment_max_links\" value=\"{}\" class=\"small-text\" aria-describedby=\"comment_links_moderation_desc\" />\n<span id=\"comment_links_moderation_desc\">(A common characteristic of comment spam is a large number of hyperlinks.)</span>\n</p>\n\n<p><label for=\"moderation_keys\">When a comment contains any of these words in its content, author name, URL, email, IP address, or browser&#8217;s user agent string, it will be held in the <a href=\"edit-comments.php?comment_status=moderated\">moderation queue</a>. One word or IP address per line. It will match inside words, so &#8220;press&#8221; will match &#8220;WordPress&#8221;.</label></p>\n<p>\n<textarea name=\"moderation_keys\" rows=\"10\" cols=\"50\" id=\"moderation_keys\" class=\"large-text code\">{}</textarea>\n</p>\n</fieldset></td>\n</tr>\n", form_option(ctx, "comment_max_links")?, lossy(&moderation)));
    let disallowed = super::edit::esc_textarea(&option_bytes(ctx, "disallowed_keys")?)?;
    out.push_str(&format!("<tr>\n<th scope=\"row\">Disallowed Comment Keys</th>\n<td><fieldset><legend class=\"screen-reader-text\"><span>Disallowed Comment Keys</span></legend>\n<p><label for=\"disallowed_keys\">When a comment contains any of these words in its content, author name, URL, email, IP address, or browser&#8217;s user agent string, it will be put in the Trash. One word or IP address per line. It will match inside words, so &#8220;press&#8221; will match &#8220;WordPress&#8221;.</label></p>\n<p>\n<textarea name=\"disallowed_keys\" rows=\"10\" cols=\"50\" id=\"disallowed_keys\" class=\"large-text code\">{}</textarea>\n</p>\n</fieldset></td>\n</tr>\n</table>\n\n<h2 id=\"wp-settings-section-avatars\" class=\"title\">Avatars</h2>\n\n<p>An avatar is an image that can be associated with a user across multiple websites. In this area, you can choose to display avatars of users who interact with the site.</p>\n\n", lossy(&disallowed)));
    let show_avatars = option(ctx, "show_avatars")?;
    let hidden = if show_avatars.to_bool() {
        ""
    } else {
        " hide-if-js"
    };
    // checked( $show_avatars, 1 ).
    out.push_str(&format!("\n<table class=\"form-table\" role=\"presentation\">\n<tr>\n<th scope=\"row\">Avatar Display</th>\n<td>\n\t<label for=\"show_avatars\">\n\t\t<input type=\"checkbox\" id=\"show_avatars\" name=\"show_avatars\" value=\"1\" {} />\n\t\tShow Avatars\t</label>\n</td>\n</tr>\n<tr class=\"avatar-settings{hidden}\">\n<th scope=\"row\">Maximum Rating</th>\n<td><fieldset><legend class=\"screen-reader-text\"><span>Maximum Rating</span></legend>\n\n", checked("1", &show_avatars)));
    let rating = option(ctx, "avatar_rating")?;
    for (key, label) in [
        ("G", "G &#8212; Suitable for all audiences"),
        (
            "PG",
            "PG &#8212; Possibly offensive, usually for audiences 13 and above",
        ),
        ("R", "R &#8212; Intended for adult audiences above 17"),
        ("X", "X &#8212; Even more mature than above"),
    ] {
        let sel = if rating == Value::String(key.as_bytes().to_vec()) {
            "checked=\"checked\""
        } else {
            ""
        };
        out.push_str(&format!("\n\t<label><input type='radio' name='avatar_rating' value='{key}' {sel}/> {label}</label><br />"));
    }
    out.push_str(&format!("\n</fieldset></td>\n</tr>\n<tr class=\"avatar-settings{hidden}\">\n<th scope=\"row\">Default Avatar</th>\n<td class=\"defaultavatarpicker\"><fieldset><legend class=\"screen-reader-text\"><span>Default Avatar</span></legend>\n\n<p>\nFor users without a custom avatar of their own, you can either display a generic logo or a generated one based on their email address.<br />\n</p>\n\n"));
    let default = wprs_options::get(
        ctx,
        "avatar_default",
        Some(Value::String(b"mystery".to_vec())),
    )
    .map_err(|e| e.to_string())?;
    let p = ctx.table_prefix();
    let uid = ctx.current_user;
    let email = wprs_query::QueryContext::query_column(
        ctx,
        &format!("SELECT user_email FROM {p}users WHERE ID = {uid}"),
    )
    .map_err(|e| e.to_string())?
    .into_iter()
    .next()
    .unwrap_or_default();
    for (key, name) in [
        ("mystery", "Mystery Person"),
        ("blank", "Blank"),
        ("gravatar_default", "Gravatar Logo"),
        ("identicon", "Identicon (Generated)"),
        ("wavatar", "Wavatar (Generated)"),
        ("monsterid", "MonsterID (Generated)"),
        ("retro", "Retro (Generated)"),
        ("robohash", "RoboHash (Generated)"),
        ("initials", "Initials (Generated)"),
        ("color", "Color (Generated)"),
    ] {
        let sel = if default == Value::String(key.as_bytes().to_vec()) {
            "checked=\"checked\" "
        } else {
            ""
        };
        let avatar =
            wprs_theme::comments::get_forced_default_avatar(ctx, &email, 32, key.as_bytes())
                .map_err(|e| e.to_string())?;
        out.push_str(&format!("\n\t<label><input type='radio' name='avatar_default' id='avatar_{key}' value='{key}' {sel}/> {} {name}</label><br />", lossy(&avatar)));
    }
    out.push_str("\n</fieldset></td>\n</tr>\n</table>\n\n\n<p class=\"submit\"><input type=\"submit\" name=\"submit\" id=\"submit\" class=\"button button-primary\" value=\"Save Changes\"  /></p></form>\n</div>\n\n\n");
    Ok(out)
}

/// options-media.php up to admin-header.php.
pub(crate) fn media_prepare(
    ctx: &mut Ctx,
    admin: &mut Admin,
) -> Result<std::result::Result<(), String>> {
    if let Err(message) = settings_screen(
        ctx,
        admin,
        "Media Settings",
        "<a href=\"https://wordpress.org/documentation/article/settings-media-screen/\">Documentation on Media Settings</a>",
    )? {
        return Ok(Err(message));
    }
    let mut help = String::from(
        "<p>You can set maximum sizes for images inserted into your written content; you can also insert an image as Full Size.</p>",
    );
    if super::options::custom_upload_paths(ctx)? {
        help.push_str("<p>Uploading Files allows you to choose the folder and path for storing your uploaded files.</p>");
    }
    help.push_str(
        "<p>You must click the Save Changes button at the bottom of the screen for new settings to take effect.</p>",
    );
    admin
        .screen
        .add_help(("overview".into(), "Overview".into(), help));
    Ok(Ok(()))
}

/// options-media.php after admin-header.php.
pub(crate) fn media_render(ctx: &mut Ctx) -> Result<String> {
    require_no_settings_sections(ctx)?;
    let mut out = String::from(
        "<div class=\"wrap\">\n<h1>Media Settings</h1>\n\n<form action=\"options.php\" method=\"post\">\n",
    );
    out.push_str(&settings_fields(ctx, "media")?);
    out.push_str("\n<h2 id=\"wp-settings-section-image-sizes\" class=\"title\">Image sizes</h2>\n<p>The sizes listed below determine the maximum dimensions in pixels to use when adding an image to the Media Library.</p>\n\n<table class=\"form-table\" role=\"presentation\">\n");
    out.push_str(&format!("<tr>\n<th scope=\"row\">Thumbnail size</th>\n<td><fieldset><legend class=\"screen-reader-text\"><span>Thumbnail size</span></legend>\n<label for=\"thumbnail_size_w\">Width</label>\n<input name=\"thumbnail_size_w\" type=\"number\" step=\"1\" min=\"0\" id=\"thumbnail_size_w\" value=\"{}\" class=\"small-text\" />\n<br />\n<label for=\"thumbnail_size_h\">Height</label>\n<input name=\"thumbnail_size_h\" type=\"number\" step=\"1\" min=\"0\" id=\"thumbnail_size_h\" value=\"{}\" class=\"small-text\" />\n</fieldset>\n<input name=\"thumbnail_crop\" type=\"checkbox\" id=\"thumbnail_crop\" value=\"1\"{} />\n<label for=\"thumbnail_crop\">Crop thumbnail to exact dimensions (normally thumbnails are proportional)</label>\n</td>\n</tr>\n\n", form_option(ctx, "thumbnail_size_w")?, form_option(ctx, "thumbnail_size_h")?, checked_option(ctx, "1", "thumbnail_crop")?));
    for (key, title) in [("medium", "Medium size"), ("large", "Large size")] {
        out.push_str(&format!("<tr>\n<th scope=\"row\">{title}</th>\n<td><fieldset><legend class=\"screen-reader-text\"><span>{title}</span></legend>\n<label for=\"{key}_size_w\">Max Width</label>\n<input name=\"{key}_size_w\" type=\"number\" step=\"1\" min=\"0\" id=\"{key}_size_w\" value=\"{}\" class=\"small-text\" />\n<br />\n<label for=\"{key}_size_h\">Max Height</label>\n<input name=\"{key}_size_h\" type=\"number\" step=\"1\" min=\"0\" id=\"{key}_size_h\" value=\"{}\" class=\"small-text\" />\n</fieldset></td>\n</tr>\n\n", form_option(ctx, &format!("{key}_size_w"))?, form_option(ctx, &format!("{key}_size_h"))?));
    }
    out.push_str("</table>\n\n\n<h2 id=\"wp-settings-section-uploading-files\" class=\"title\">Uploading Files</h2>\n<table class=\"form-table\" role=\"presentation\">\n\t");
    if super::options::custom_upload_paths(ctx)? {
        let upload_path = form_option(ctx, "upload_path")?;
        let upload_url_path = form_option(ctx, "upload_url_path")?;
        out.push_str(&format!(
            "<tr>\n<th scope=\"row\"><label for=\"upload_path\">Store uploads in this folder</label></th>\n<td><input name=\"upload_path\" type=\"text\" id=\"upload_path\" value=\"{upload_path}\" class=\"regular-text code\" />\n<p class=\"description\">\n\t\tDefault is <code>wp-content/uploads</code></p>\n</td>\n</tr>\n\n<tr>\n<th scope=\"row\"><label for=\"upload_url_path\">Full URL path to files</label></th>\n<td><input name=\"upload_url_path\" type=\"text\" id=\"upload_url_path\" value=\"{upload_url_path}\" class=\"regular-text code\" />\n<p class=\"description\">Configuring this is optional. By default, it should be blank.</p>\n</td>\n</tr>\n<tr>\n<td colspan=\"2\" class=\"td-full\">\n"
        ));
    } else {
        out.push_str("<tr>\n<td class=\"td-full\">\n");
    }
    out.push_str(&format!(
        "<label for=\"uploads_use_yearmonth_folders\">\n<input name=\"uploads_use_yearmonth_folders\" type=\"checkbox\" id=\"uploads_use_yearmonth_folders\" value=\"1\"{} />\n\tOrganize my uploads into month- and year-based folders</label>\n</td>\n</tr>\n\n\t</table>\n\n\n<p class=\"submit\"><input type=\"submit\" name=\"submit\" id=\"submit\" class=\"button button-primary\" value=\"Save Changes\"  /></p>\n</form>\n\n</div>\n\n\n",
        checked_option(ctx, "1", "uploads_use_yearmonth_folders")?
    ));
    Ok(out)
}

/// options-writing.php up to admin-header.php.
pub(crate) fn writing_prepare(
    ctx: &mut Ctx,
    admin: &mut Admin,
) -> Result<std::result::Result<(), String>> {
    if let Err(message) = settings_screen(
        ctx,
        admin,
        "Writing Settings",
        "<a href=\"https://wordpress.org/documentation/article/settings-writing-screen/\">Documentation on Writing Settings</a>",
    )? {
        return Ok(Err(message));
    }
    for hook in [
        "enable_post_by_email_configuration",
        "enable_update_services_configuration",
    ] {
        require_unhooked(ctx, hook)?;
    }
    admin.screen.add_help((
        "overview".into(),
        "Overview".into(),
        "<p>You can submit content in several different ways; this screen holds the settings for all of them. The top section controls the editor within the dashboard, while the rest control external publishing methods. For more information on any of these methods, use the documentation links.</p><p>You must click the Save Changes button at the bottom of the screen for new settings to take effect.</p>".into(),
    ));
    admin.screen.add_help((
        "options-postemail".into(),
        "Post Via Email".into(),
        "<p>Post via email settings allow you to send your WordPress installation an email with the content of your post. You must set up a secret email account with POP3 access to use this, and any mail received at this address will be posted, so it&#8217;s a good idea to keep this address very secret.</p>".into(),
    ));
    admin.screen.add_help((
        "options-services".into(),
        "Update Services".into(),
        "<p>If desired, WordPress will automatically alert various services of your new posts.</p>"
            .into(),
    ));
    // wp_enqueue_script( 'user-profile' ).
    admin.enqueue_script("user-profile")?;
    Ok(Ok(()))
}

/// wp_dropdown_categories( hide_empty 0, orderby name, hierarchical ) with
/// `selected` and no "none" option.
fn category_dropdown(ctx: &mut Ctx, taxonomy: &str, name: &str, selected: &[u8]) -> Result<String> {
    let prefix = ctx.table_prefix();
    let terms = ctx
        .query_rows(&format!(
            "SELECT t.*, tt.* FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE tt.taxonomy IN ('{taxonomy}') ORDER BY t.name ASC"
        ))
        .map_err(|e| e.to_string())?;
    let mut out = format!("<select  name='{name}' id='{name}' class='postform'>\n");
    let mut lines = Vec::new();
    super::terms::walk(&terms, &mut lines);
    for (row, depth) in lines {
        let id = wprs_feeds::content::field(&row, "term_id");
        let label =
            wprs_formatting::texturize::wptexturize(ctx, &wprs_feeds::content::field(&row, "name"))
                .map_err(|e| format!("list_cats: {e:?}"))?;
        // Walker_CategoryDropdown: $category->term_id == $args['selected'].
        let sel = if Value::String(id.clone()).to_int() == Value::String(selected.to_vec()).to_int()
            && !selected.is_empty()
        {
            " selected=\"selected\""
        } else {
            ""
        };
        let pad = "&nbsp;".repeat(usize::try_from(depth * 3).unwrap_or(0));
        out.push_str(&format!(
            "\t<option class=\"level-{depth}\" value=\"{}\"{sel}>{pad}{}</option>\n",
            lossy(&id),
            lossy(&label)
        ));
    }
    out.push_str("</select>\n");
    Ok(out)
}

/// get_post_format_strings() without 'standard', in registration order.
const POST_FORMATS: [(&str, &str); 9] = [
    ("aside", "Aside"),
    ("chat", "Chat"),
    ("gallery", "Gallery"),
    ("link", "Link"),
    ("image", "Image"),
    ("quote", "Quote"),
    ("status", "Status"),
    ("video", "Video"),
    ("audio", "Audio"),
];

/// options-writing.php after admin-header.php.
pub(crate) fn writing_render(ctx: &mut Ctx) -> Result<String> {
    require_no_settings_sections(ctx)?;
    let mut out = String::from(
        "<div class=\"wrap\">\n<h1>Writing Settings</h1>\n\n<form method=\"post\" action=\"options.php\">\n",
    );
    out.push_str(&settings_fields(ctx, "writing")?);
    out.push_str("\n\n<table class=\"form-table\" role=\"presentation\">\n");
    if option(ctx, "initial_db_version")?.to_int() < 32453 {
        out.push_str(&format!("\t<tr>\n<th scope=\"row\">Formatting</th>\n<td><fieldset><legend class=\"screen-reader-text\"><span>Formatting</span></legend>\n<label for=\"use_smilies\">\n<input name=\"use_smilies\" type=\"checkbox\" id=\"use_smilies\" value=\"1\" {} />\n\tConvert emoticons like <code>:-)</code> and <code>:-P</code> to graphics on display</label><br />\n<label for=\"use_balanceTags\"><input name=\"use_balanceTags\" type=\"checkbox\" id=\"use_balanceTags\" value=\"1\" {} /> WordPress should correct invalidly nested XHTML automatically</label>\n</fieldset></td>\n</tr>\n", checked_option(ctx, "1", "use_smilies")?, checked_option(ctx, "1", "use_balanceTags")?));
    }
    let default_category = option_bytes(ctx, "default_category")?;
    out.push_str("<tr>\n<th scope=\"row\"><label for=\"default_category\">Default Post Category</label></th>\n<td>\n");
    out.push_str(&category_dropdown(
        ctx,
        "category",
        "default_category",
        &default_category,
    )?);
    out.push_str("</td>\n</tr>\n<tr>\n<th scope=\"row\"><label for=\"default_post_format\">Default Post Format</label></th>\n<td>\n\t<select name=\"default_post_format\" id=\"default_post_format\">\n\t\t<option value=\"0\">Standard</option>\n");
    let current_format = option(ctx, "default_post_format")?;
    for (slug, label) in POST_FORMATS {
        out.push_str(&format!(
            "\t\t<option{} value=\"{slug}\">{label}</option>\n",
            match checked(slug, &current_format) {
                "" => "",
                _ => " selected='selected'",
            }
        ));
    }
    out.push_str("\t</select>\n</td>\n</tr>\n");
    if option(ctx, "link_manager_enabled")?.to_bool() {
        let link_category = option_bytes(ctx, "default_link_category")?;
        out.push_str("<tr>\n<th scope=\"row\"><label for=\"default_link_category\">Default Link Category</label></th>\n<td>\n\t");
        out.push_str(&category_dropdown(
            ctx,
            "link_category",
            "default_link_category",
            &link_category,
        )?);
        out.push_str("</td>\n</tr>\n");
    }
    out.push_str("\n</table>\n\n");
    // enable_post_by_email_configuration (unhooked, so true).
    let mut strings = Vec::new();
    for _ in 0..3 {
        strings.push(wprs_auth::pluggable::generate_password(8).map_err(|e| e.to_string())?);
    }
    out.push_str(&format!("<h2 id=\"wp-settings-section-post-via-email\" class=\"title\">Post via email</h2>\n<p>\n\tTo post to WordPress by email, you must set up a secret email account with POP3 access. Any mail received at this address will be posted, so it&#8217;s a good idea to keep this address very secret. Here are three random strings you could use: <kbd>{}</kbd>, <kbd>{}</kbd>, <kbd>{}</kbd>.</p>\n\n<table class=\"form-table\" role=\"presentation\">\n", strings[0], strings[1], strings[2]));
    let pass = form_option(ctx, "mailserver_pass")?;
    let email_category = option_bytes(ctx, "default_email_category")?;
    out.push_str(&format!("<tr>\n<th scope=\"row\"><label for=\"mailserver_url\">Mail Server</label></th>\n<td><input name=\"mailserver_url\" type=\"text\" id=\"mailserver_url\" value=\"{}\" class=\"regular-text code\" />\n<label for=\"mailserver_port\">Port</label>\n<input name=\"mailserver_port\" type=\"text\" id=\"mailserver_port\" value=\"{}\" class=\"small-text\" />\n</td>\n</tr>\n<tr>\n<th scope=\"row\"><label for=\"mailserver_login\">Login Name</label></th>\n<td><input name=\"mailserver_login\" type=\"text\" id=\"mailserver_login\" value=\"{}\" class=\"regular-text ltr\" /></td>\n</tr>\n<tr class=\"mailserver-pass-wrap\">\n\t<th scope=\"row\">\n\t\t<label for=\"mailserver_pass\">\n\t\t\tPassword\t\t</label>\n\t</th>\n\t<td>\n\t\t<input type=\"hidden\" value=\" \" /><!-- #24364 workaround -->\n\t\t<span class=\"wp-pwd\">\n\t\t\t<input type=\"text\" name=\"mailserver_pass\" id=\"mailserver_pass\" class=\"regular-text ltr\" autocomplete=\"off\" data-reveal=\"1\" data-pw=\"{pass}\" />\n\t\t\t<button type=\"button\" class=\"button wp-hide-pw hide-if-no-js\" data-toggle=\"0\" data-start-masked=\"1\" aria-label=\"Hide password\">\n\t\t\t\t<span class=\"dashicons dashicons-visibility\" aria-hidden=\"true\"></span>\n\t\t\t</button>\n\t\t</span>\n\t</td>\n</tr>\n<tr>\n<th scope=\"row\"><label for=\"default_email_category\">Default Mail Category</label></th>\n<td>\n\t", form_option(ctx, "mailserver_url")?, form_option(ctx, "mailserver_port")?, form_option(ctx, "mailserver_login")?));
    out.push_str(&category_dropdown(
        ctx,
        "category",
        "default_email_category",
        &email_category,
    )?);
    out.push_str("</td>\n</tr>\n\t</table>\n\n");
    // enable_update_services_configuration (unhooked, so true).
    out.push_str(
        "<h2 id=\"wp-settings-section-update-services\" class=\"title\">Update Services</h2>\n\n\t",
    );
    if option_bytes(ctx, "blog_public")? == b"1" {
        let sites = super::edit::esc_textarea(&option_bytes(ctx, "ping_sites")?)?;
        out.push_str(&format!("\n\t<p><label for=\"ping_sites\">\n\t\tWhen you publish a new post, WordPress automatically notifies the following site update services. For more about this, see the <a href=\"https://developer.wordpress.org/advanced-administration/wordpress/update-services/\">Update Services</a> documentation article. Separate multiple service URLs with line breaks.\t</label></p>\n\n\t<textarea name=\"ping_sites\" id=\"ping_sites\" class=\"large-text code\" rows=\"3\">{}</textarea>\n\n\t", lossy(&sites)));
    } else {
        out.push_str("\n\t<p>\n\t\tWordPress is not notifying any <a href=\"https://developer.wordpress.org/advanced-administration/wordpress/update-services/\">Update Services</a> because of your site&#8217;s <a href=\"options-reading.php\">visibility settings</a>.\t</p>\n\n\t");
    }
    out.push_str("\n\n<p class=\"submit\"><input type=\"submit\" name=\"submit\" id=\"submit\" class=\"button button-primary\" value=\"Save Changes\"  /></p>\n</form>\n</div>\n\n");
    Ok(out)
}
