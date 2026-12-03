//! wp-admin/plugin-install.php with the WordPress.org plugin directory out of
//! reach (SPEC §6.21): every plugins_api() call fails the way WordPress's own
//! does when the request is blocked, so each tab shows that error state.
use super::options::Request;
use super::page::{self, esc_attr, esc_url, lossy, nonce};
use super::routes::Screen;
use super::{Result, require_unhooked, unsupported};
use crate::Ctx;
use wprs_feeds::Response;
use wprs_php::Value;

/// plugins_api()'s 'plugins_api_failed' message.
const API_FAILED: &str = "An unexpected error occurred. Something may be wrong with WordPress.org or this server&#8217;s configuration. If you continue to have problems, please try the <a href=\"https://wordpress.org/support/forums/\">support forums</a>.";

fn get_text(request: &Request, name: &str) -> Result<Option<Vec<u8>>> {
    match request.get_value_slashed(name) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(super::options::unslash(&s))),
        Some(_) => unsupported("array plugin-install.php arguments"),
    }
}

fn admin_link(ctx: &mut Ctx, path: &str) -> Result<String> {
    let url = crate::login::admin_url(ctx, path, "admin")?;
    Ok(lossy(&url))
}

/// wp_referer_field().
fn referer_field(ctx: &mut Ctx) -> Result<String> {
    let uri = ctx.request_uri.clone();
    let uri = if uri.contains(&b'?') {
        wprs_formatting::query_arg::add_query_arg(
            ctx,
            &[(b"_wp_http_referer".to_vec(), Value::Bool(false))],
            &uri,
        )
        .map_err(|e| e.to_string())?
    } else {
        uri
    };
    let uri = esc_url(ctx, &uri)?;
    Ok(format!(
        "<input type=\"hidden\" name=\"_wp_http_referer\" value=\"{uri}\" />"
    ))
}

/// The screens this module serves.
pub(crate) const SCREENS: &[Screen] = &[Screen::get("plugin-install.php", |ctx, _, query| {
    serve(ctx, query)
})];

pub(crate) fn serve(ctx: &mut Ctx, query: &str) -> Result<Response> {
    let request = Request::parse(ctx, query)?;
    let mut admin = match super::screens::bootstrap(ctx, "plugin-install.php", "")? {
        Ok(admin) => admin,
        Err(denied) => return Ok(denied),
    };
    if !admin.can(ctx, "install_plugins")? {
        return super::screens::die(
            ctx,
            &admin,
            "Sorry, you are not allowed to install plugins on this site.",
            None,
            500,
        );
    }
    for hook in [
        "plugins_api_args",
        "plugins_api",
        "plugins_api_result",
        "install_plugins_tabs",
        "install_plugins_nonmenu_tabs",
        "install_plugins_table_api_args_featured",
        "install_plugins_table_api_args_popular",
        "install_plugins_table_api_args_recommended",
        "install_plugins_table_api_args_search",
        "install_plugins_table_api_args_favorites",
        "pre_http_request",
    ] {
        require_unhooked(ctx, hook)?;
    }
    if request
        .request_value("_wp_http_referer")
        .is_some_and(|v| v.to_bool())
    {
        return unsupported("plugin-install.php requests carrying _wp_http_referer");
    }
    if request.request_value("paged").is_some() {
        return unsupported("paged plugin-install.php requests");
    }
    // WP_Plugin_Install_List_Table::prepare_items(): the tab, then the
    // failed plugins_api() call.
    let tab = lossy(&get_text(&request, "tab")?.unwrap_or_default());
    let tab = if tab.is_empty() {
        "featured".to_string()
    } else {
        tab
    };
    let tabs: Vec<(&str, &str)> = {
        let mut tabs = Vec::new();
        if tab == "search" {
            tabs.push(("search", "Search Results"));
        }
        if tab == "beta" {
            return unsupported("the beta plugins tab");
        }
        tabs.extend([
            ("featured", "Featured"),
            ("popular", "Popular"),
            ("recommended", "Recommended"),
            ("favorites", "Favorites"),
        ]);
        tabs
    };
    let nonmenu = ["plugin-information", "upload"];
    if tab == "plugin-information" {
        // install_plugin_information(): wp_die() of the plugins_api() error.
        require_unhooked(ctx, "install_plugins_pre_plugin-information")?;
        return super::screens::die(ctx, &admin, API_FAILED, None, 500);
    }
    if !tabs.iter().any(|(t, _)| *t == tab) && !nonmenu.contains(&tab.as_str()) {
        return unsupported("plugin-install.php tabs other than the core ones");
    }
    let favorites_user = match tab.as_str() {
        "favorites" => {
            if get_text(&request, "user")?.is_some()
                || super::page::user_option(ctx, admin.user_id, "wporg_favorites")?.to_bool()
            {
                return unsupported("plugin directory favorites for a WordPress.org user");
            }
            false
        }
        _ => false,
    };
    let _ = favorites_user;
    if tab == "search" {
        let ty = lossy(&get_text(&request, "type")?.unwrap_or_else(|| b"term".to_vec()));
        if !matches!(ty.as_str(), "term" | "author" | "tag") {
            return unsupported("plugin searches by other types");
        }
    }
    for hook in [
        format!("install_plugins_pre_{tab}"),
        "install_plugins_pre_upload".into(),
        format!("install_plugins_{tab}"),
        "install_plugins_upload".into(),
    ] {
        require_unhooked(ctx, &hook)?;
    }
    admin.title = "Add Plugins".into();
    admin.parent_file = "plugins.php".into();
    admin.enqueue_script("plugin-install")?;
    if tab != "plugin-information" {
        admin.enqueue_script("thickbox")?;
        admin.enqueue_style("thickbox")?;
    }
    admin.enqueue_script("updates")?;
    let forum = "https://wordpress.org/plugins/";
    admin.screen.add_help(("overview".into(), "Overview".into(), format!("<p>Plugins hook into WordPress to extend its functionality with custom features. Plugins are developed independently from the core WordPress application by thousands of developers all over the world. All plugins in the official <a href=\"{forum}\">WordPress Plugin Directory</a> are compatible with the license WordPress uses.</p><p>You can find new plugins to install by searching or browsing the directory right here in your own Plugins section. <span id=\"live-search-desc\" class=\"hide-if-no-js\">The search results will be updated as you type.</span></p>")));
    admin.screen.add_help(("adding-plugins".into(), "Adding Plugins".into(), "<p>If you know what you are looking for, Search is your best bet. The Search screen has options to search the WordPress Plugin Directory for a particular Term, Author, or Tag. You can also search the directory by selecting popular tags. Tags in larger type mean more plugins have been labeled with that tag.</p><p>If you just want to get an idea of what&#8217;s available, you can browse Featured and Popular plugins by using the links above the plugins list. These sections rotate regularly.</p><p>You can also browse a user&#8217;s favorite plugins, by using the Favorites link above the plugins list and entering their WordPress.org username.</p><p>If you want to install a plugin that you&#8217;ve downloaded elsewhere, click the Upload Plugin button above the plugins list. You will be prompted to upload the .zip package, and once uploaded, you can activate the new plugin.</p>".into()));
    admin.screen.set_help_sidebar("<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/plugins-add-new-screen/\">Documentation on Installing Plugins</a></p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>".into());
    super::themes::update_settings(ctx, &mut admin)?;
    let menu_html = super::menu::output(ctx, &mut admin)?;
    let mut body = page::header(ctx, &mut admin, &menu_html)?;
    // WP_Plugin_Dependencies::initialize(); no plugins, so no notices.
    super::plugins::dependencies_initialize(ctx)?;
    let mut out = format!(
        "<div class=\"wrap {}\">\n<h1 class=\"wp-heading-inline\">\nAdd Plugins</h1>\n\n",
        esc_attr(ctx, format!("plugin-install-tab-{tab}").as_bytes())?
    );
    if admin.can(ctx, "upload_plugins")? {
        let toggle = admin_link(
            ctx,
            if tab == "upload" {
                "plugin-install.php"
            } else {
                "plugin-install.php?tab=upload"
            },
        )?;
        out.push_str(&format!(" <a href=\"{toggle}\" class=\"upload-view-toggle page-title-action\"><span class=\"upload\">Upload Plugin</span><span class=\"browse\">Browse Plugins</span></a>\n"));
    } else {
        return unsupported("plugin-install.php for users who cannot upload plugins");
    }
    out.push_str("<hr class=\"wp-header-end\">\n\n");
    // install_plugins_upload().
    let action = crate::login::admin_url(ctx, "update.php?action=upload-plugin", "admin")?;
    let action = esc_url(ctx, &action)?;
    let upload_nonce = nonce(ctx, "plugin-upload")?;
    let referer = referer_field(ctx)?;
    let upload = format!(
        "<div class=\"upload-plugin\">\n\t<p class=\"install-help\">If you have a plugin in a .zip format, you may install or update it by uploading it here.</p>\n\t<form method=\"post\" enctype=\"multipart/form-data\" class=\"wp-upload-form\" action=\"{action}\">\n\t\t<input type=\"hidden\" id=\"_wpnonce\" name=\"_wpnonce\" value=\"{upload_nonce}\" />{referer}\t\t<label class=\"screen-reader-text\" for=\"pluginzip\">\n\t\t\tPlugin zip file\t\t</label>\n\t\t<input type=\"file\" id=\"pluginzip\" name=\"pluginzip\" accept=\".zip\" />\n\t\t<input type=\"submit\" name=\"install-plugin-submit\" id=\"install-plugin-submit\" class=\"button\" value=\"Install Now\"  />\t</form>\n</div>\n"
    );
    if tab == "upload" {
        out.push_str(&upload);
        out.push_str("\t\n\t");
    } else {
        out.push_str(&format!(
            "\t<div class=\"upload-plugin-wrap\">\n\t\t{upload}\t\t</div>\n\t"
        ));
        // WP_Plugin_Install_List_Table::views().
        out.push_str("<h2 class='screen-reader-text'>Filter plugins list</h2><p>Plugins extend and expand the functionality of WordPress. You may install plugins from the <a href=\"https://wordpress.org/plugins/\">WordPress Plugin Directory</a> right on this page, or upload a plugin in .zip format by clicking the button above.</p><div class=\"wp-filter\">\n\t<ul class=\"filter-links\">\n\t\t");
        let mut links = Vec::new();
        for (slug, label) in &tabs {
            let url = admin_link(ctx, &format!("plugin-install.php?tab={slug}"))?;
            let current = if *slug == tab {
                " class=\"current\" aria-current=\"page\""
            } else {
                ""
            };
            links.push(format!(
                "<li class='plugin-install-{slug}'><a href=\"{url}\"{current}>{label}</a>"
            ));
        }
        out.push_str(&links.join(" </li>\n\t"));
        out.push_str("</li>\n\t</ul>\n\n\t\t");
        if tab != "favorites" {
            let term = lossy(&get_text(&request, "s")?.unwrap_or_default());
            let term = esc_attr(ctx, term.as_bytes())?;
            let ty = lossy(&get_text(&request, "type")?.unwrap_or_else(|| b"term".to_vec()));
            let option = |value: &str, label: &str| {
                let selected = if ty == value {
                    " selected='selected'"
                } else {
                    ""
                };
                format!("<option value=\"{value}\"{selected}>{label}</option>")
            };
            out.push_str(&format!("\t<form class=\"search-form search-plugins\" method=\"get\">\n\t\t<input type=\"hidden\" name=\"tab\" value=\"search\" />\n\t\t<label for=\"search-plugins\">Search Plugins</label>\n\t\t<input type=\"search\" name=\"s\" id=\"search-plugins\" value=\"{term}\" class=\"wp-filter-search\" />\n\t\t<label class=\"screen-reader-text\" for=\"typeselector\">\n\t\t\tSearch plugins by:\t\t</label>\n\t\t<select name=\"type\" id=\"typeselector\">\n\t\t\t{}\n\t\t\t{}\n\t\t\t{}\n\t\t</select>\n\t\t<input type=\"submit\" id=\"search-submit\" class=\"button hide-if-js\" value=\"Search Plugins\"  />\t</form>\n\t</div>\n\t", option("term", "Keyword"), option("author", "Author"), option("tag", "Tag")));
        } else {
            out.push_str("</div>\n\t");
        }
        let no_items = format!(
            "<tr class=\"no-items\"><td class=\"colspanchange\" colspan=\"0\"><div class=\"notice inline error\"><p>{API_FAILED}</p><p class=\"hide-if-no-js\"><button class=\"button try-again\">Try Again</button></p></div>\t\t</td></tr>"
        );
        let list = format!(
            "\t\t<div class=\"wp-list-table widefat plugin-install\">\n\t\t<h2 class='screen-reader-text'>Plugins list</h2>\t<div id=\"the-list\">\n\t\t{no_items}\t</div>\n</div>\n"
        );
        let tablenav = "\t\t\t<div class=\"tablenav top\">\n\t\t\t\t<div class=\"alignleft actions\">\n\t\t\t\t\t\t\t\t\t</div>\n\t\t\t\t<div class=\"tablenav-pages no-pages\"><span class=\"displaying-num\">0 items</span></div>\t\t\t\t<br class=\"clear\" />\n\t\t\t</div>\n";
        let bottom = "\t\t\t\t\t<div class=\"tablenav bottom\">\n\t\t\t\t<div class=\"tablenav-pages no-pages\"><span class=\"displaying-num\">0 items</span></div>\t\t\t\t<br class=\"clear\" />\n\t\t\t</div>\n\t\t\t\t</form>\n\t";
        match tab.as_str() {
            "featured" => {
                out.push_str(&format!("\t<br>\t<form id=\"plugin-filter\" method=\"post\">\n{list}\t\t\t</form>\n\t\n\t"));
                // install_popular_tags(): plugins_api( 'hot_tags' ) fails.
                out.push_str(&format!("<div class=\"plugins-popular-tags-wrapper\">\n\t<h2>Popular tags</h2>\n\t<p>You may also browse based on the most popular tags in the Plugin Directory:</p>\n\t<p class=\"popular-tags\">{API_FAILED}</p><br class=\"clear\" /></div>\n\t"));
            }
            "popular" | "search" | "recommended" => {
                if tab == "recommended" {
                    out.push_str("\t<p>These suggestions are based on the plugins you and other users have installed.</p>");
                } else {
                    out.push('\t');
                }
                let referer = referer_field(ctx)?;
                out.push_str(&format!("\t<form id=\"plugin-filter\" method=\"post\">\n\t\t{referer}{tablenav}{list}{bottom}"));
            }
            "favorites" => {
                let token = nonce(ctx, &format!("save_wporg_username_{}", admin.user_id))?;
                out.push_str(&format!("\t<p>If you have marked plugins as favorites on WordPress.org, you can browse them here.</p>\n\t<form method=\"get\">\n\t\t<input type=\"hidden\" name=\"tab\" value=\"favorites\" />\n\t\t<p class=\"favorites-username\">\n\t\t\t<label for=\"user\">Your WordPress.org username:</label>\n\t\t\t<input type=\"search\" id=\"user\" name=\"user\" value=\"\" />\n\t\t\t<input type=\"submit\" class=\"button\" value=\"Get Favorites\" />\n\t\t\t<input type=\"hidden\" id=\"wporg-username-nonce\" name=\"_wpnonce\" value=\"{token}\" />\n\t\t</p>\n\t</form>\n\t"));
            }
            _ => return unsupported("plugin-install.php tab output"),
        }
    }
    out.push_str("<span class=\"spinner\"></span>\n</div>\n\n");
    // wp_print_request_filesystem_credentials_modal() (direct filesystem
    // access: nothing) and wp_print_admin_notice_templates().
    let notices = super::themes::UPDATE_NOTICES;
    let end = notices
        .find("\t\t<script id=\"tmpl-item-update-row\"")
        .unwrap_or(notices.len());
    out.push_str(&super::dashboard::fill(ctx, &notices[..end])?);
    body.extend(out.into_bytes());
    body.extend(page::footer(ctx, &mut admin)?);
    let headers = page::response_headers(ctx, &admin)?;
    Ok(Response {
        status: 200,
        headers,
        body,
    })
}
