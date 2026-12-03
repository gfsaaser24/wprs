//! wp-admin/theme-install.php with the WordPress.org theme directory out of
//! reach (SPEC §6.21). The screen is a JavaScript application: the page is
//! the reference's markup and templates with the built-in feature list
//! (get_theme_feature_list( false )); its themes_api() requests come from the
//! browser through admin-ajax and fail there.
use super::options::Request;
use super::page::{self, esc_url, lossy, nonce};
use super::routes::Screen;
use super::{Result, require_unhooked, unsupported};
use crate::Ctx;
use wprs_feeds::Response;
use wprs_php::Value;

const TEMPLATE: &str = include_str!("templates/theme_install.html");

/// The screens this module serves.
pub(crate) const SCREENS: &[Screen] = &[Screen::get("theme-install.php", |ctx, _, query| {
    serve(ctx, query)
})];

pub(crate) fn serve(ctx: &mut Ctx, query: &str) -> Result<Response> {
    let request = Request::parse(ctx, query)?;
    let mut admin = match super::screens::bootstrap(ctx, "theme-install.php", "")? {
        Ok(admin) => admin,
        Err(denied) => return Ok(denied),
    };
    let tab = match request.request_value("tab") {
        None => String::new(),
        Some(Value::String(s))
            if s.iter()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(b)) =>
        {
            lossy(&s)
        }
        Some(_) => return unsupported("theme-install.php tabs needing sanitize_text_field"),
    };
    if !admin.can(ctx, "install_themes")? {
        return super::screens::die(
            ctx,
            &admin,
            "Sorry, you are not allowed to install themes on this site.",
            None,
            500,
        );
    }
    if !admin.can(ctx, "upload_themes")? {
        return unsupported("theme-install.php for users who cannot upload themes");
    }
    for hook in [
        "install_themes_tabs",
        "themes_api",
        "themes_api_args",
        "themes_api_result",
        "pre_http_request",
        "wp_admin_notice",
        "wp_admin_notice_args",
        "wp_admin_notice_markup",
        "install_themes_upload",
    ] {
        require_unhooked(ctx, hook)?;
    }
    if !tab.is_empty() {
        require_unhooked(ctx, &format!("install_themes_pre_{tab}"))?;
    }
    admin.title = "Add Themes".into();
    admin.parent_file = "themes.php".into();
    admin.submenu_file = Some("themes.php".into());
    let installed: Vec<String> = super::themes::installed(ctx)?
        .iter()
        .map(|t| t.stylesheet.to_string())
        .collect();
    let stylesheet = lossy(&page::option_bytes(ctx, "stylesheet")?);
    let install_uri = lossy(&crate::login::admin_url(ctx, "theme-install.php", "admin")?);
    let admin_path = lossy(&crate::login::admin_url(ctx, "", "admin")?);
    let admin_path = match admin_path.find("://") {
        Some(i) => admin_path[i + 3..]
            .find('/')
            .map_or(String::new(), |j| admin_path[i + 3 + j..].to_string()),
        None => return unsupported("relative admin URLs"),
    };
    let settings = serde_json::json!({
        "themes": "",
        "settings": {"isInstall": true, "canInstall": true, "installURI": install_uri, "adminUrl": admin_path},
        "l10n": {
            "addNew": "Add Theme",
            "search": "Search Themes",
            "upload": "Upload Theme",
            "back": "Back",
            "error": "An unexpected error occurred. Something may be wrong with WordPress.org or this server&#8217;s configuration. If you continue to have problems, please try the <a href=\"https://wordpress.org/support/forums/\">support forums</a>.",
            "tryAgain": "Try Again",
            "themesFound": "Number of Themes found: %d",
            "noThemesFound": "No themes found. Try a different search.",
            "themeViewed": "Theme details: %s",
            "collapseSidebar": "Collapse Sidebar",
            "expandSidebar": "Expand Sidebar",
            "selectFeatureFilter": "Select one or more Theme features to filter by",
        },
        "installedThemes": installed,
        "activeTheme": stylesheet,
    });
    admin
        .scripts
        .localize_raw("theme", "_wpThemeSettings", &page::php_json(&settings));
    admin.enqueue_script("theme")?;
    admin.enqueue_script("updates")?;
    admin.screen.add_help(("overview".into(), "Overview".into(), "<p>You can find additional themes for your site by using the Theme Browser/Installer on this screen, which will display themes from the <a href=\"https://wordpress.org/themes/\">WordPress Theme Directory</a>. These themes are designed and developed by third parties, are available free of charge, and are compatible with the license WordPress uses.</p><p>You can Search for themes by keyword, author, or tag, or can get more specific and search by criteria listed in the feature filter. <span id=\"live-search-desc\">The search results will be updated as you type.</span></p><p>Alternately, you can browse the themes that are Popular or Latest. When you find a theme you like, you can preview it or install it.</p><p>You can Upload a theme manually if you have already downloaded its ZIP archive onto your computer (make sure it is from a trusted and original source). You can also do it the old-fashioned way and copy a downloaded theme&#8217;s folder via FTP into your <code>/wp-content/themes</code> directory.</p>".into()));
    admin.screen.add_help(("installing".into(), "Previewing and Installing".into(), "<p>Once you have generated a list of themes, you can preview and install any of them. Click on the thumbnail of the theme you are interested in previewing. It will open up in a full-screen Preview page to give you a better idea of how that theme will look.</p><p>To install the theme so you can preview it with your site&#8217;s content and customize its theme options, click the \"Install\" button at the top of the left-hand pane. The theme files will be downloaded to your website automatically. When this is complete, the theme is now available for activation, which you can do by clicking the \"Activate\" link, or by navigating to your Manage Themes screen and clicking the \"Live Preview\" link under any installed theme&#8217;s thumbnail image.</p>".into()));
    admin.screen.add_help(("block_themes".into(), "Block themes".into(), "<p>A block theme is a theme that uses blocks for all parts of a site including navigation menus, header, content, and site footer. These themes are built for the features that allow you to edit and customize all parts of your site.</p><p>With a block theme, you can place and edit blocks without affecting your content by customizing or creating new templates.</p>".into()));
    admin.screen.set_help_sidebar("<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/appearance-themes-screen/#install-themes\">Documentation on Adding New Themes</a></p><p><a href=\"https://wordpress.org/documentation/article/block-themes/\">Documentation on Block Themes</a></p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>".into());
    super::themes::update_settings(ctx, &mut admin)?;
    let menu_html = super::menu::output(ctx, &mut admin)?;
    let mut body = page::header(ctx, &mut admin, &menu_html)?;
    // get_theme_feature_list( false ): the built-in list, no API call.
    let upload_nonce = nonce(ctx, "theme-upload")?;
    let favorites_nonce = nonce(ctx, &format!("save_wporg_username_{}", admin.user_id))?;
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
    let referer = format!(
        "<input type=\"hidden\" name=\"_wp_http_referer\" value=\"{}\" />",
        esc_url(ctx, &uri)?
    );
    let admin_url = lossy(&crate::login::admin_url(ctx, "", "admin")?);
    body.extend(
        TEMPLATE
            .replace("{{upload_nonce}}", &upload_nonce)
            .replace("{{favorites_nonce}}", &favorites_nonce)
            .replace("{{referer}}", &referer)
            .replace("{{admin}}", &admin_url)
            .into_bytes(),
    );
    body.extend(page::footer(ctx, &mut admin)?);
    let headers = page::response_headers(ctx, &admin)?;
    Ok(Response {
        status: 200,
        headers,
        body,
    })
}
