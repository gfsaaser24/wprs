//! wp-admin/about.php, credits.php, freedoms.php, privacy.php and
//! contribute.php: the About screens of the pinned release. Their content is
//! fixed text for WordPress 7.1.4; credits.php shows what WordPress shows
//! when wp_credits() cannot reach api.wordpress.org (SPEC §6.21).
use super::page;
use super::routes::Screen;
use super::{Result, unsupported};
use crate::Ctx;
use wprs_feeds::Response;

const ABOUT: &str = include_str!("templates/about.html");
const CREDITS: &str = include_str!("templates/credits.html");
const FREEDOMS: &str = include_str!("templates/freedoms.html");
const PRIVACY: &str = include_str!("templates/privacy_about.html");
const CONTRIBUTE: &str = include_str!("templates/contribute.html");

/// The screens this module serves.
pub(crate) const SCREENS: &[Screen] = &[
    Screen::get("about.php", serve),
    Screen::get("credits.php", serve),
    Screen::get("freedoms.php", serve),
    Screen::get("privacy.php", serve),
    Screen::get("contribute.php", serve),
];

pub(crate) fn serve(ctx: &mut Ctx, pagenow: &'static str, query: &str) -> Result<Response> {
    let get = wprs_php::functions::parse_str(query.as_bytes()).ok_or("unparseable query")?;
    let privacy_notice = get
        .get(&wprs_php::Key::from_bytes(b"privacy-notice".to_vec()))
        .is_some();
    if get.iter().count() > usize::from(privacy_notice && pagenow == "freedoms.php") {
        return unsupported(&format!("{pagenow} with query arguments"));
    }
    let mut admin = match super::screens::bootstrap(ctx, pagenow, "")? {
        Ok(admin) => admin,
        Err(denied) => return Ok(denied),
    };
    let (title, template) = match pagenow {
        "about.php" => ("About", ABOUT),
        "credits.php" => ("Credits", CREDITS),
        "freedoms.php" => ("Freedoms", FREEDOMS),
        "privacy.php" => ("Privacy", PRIVACY),
        _ => ("Get Involved", CONTRIBUTE),
    };
    if pagenow == "freedoms.php" && privacy_notice {
        let location = crate::login::admin_url(ctx, "privacy.php", "admin")?;
        let headers = page::response_headers(ctx, &admin)?;
        return crate::login::redirect(ctx, headers, location, 301);
    }
    if pagenow == "credits.php" {
        // wp_credits(): a cached credits list would be shown instead.
        if wprs_options::site_transients::get(ctx, "wordpress_credits_en_US")
            .map_err(|e| e.to_string())?
            .to_bool()
        {
            return unsupported("cached wordpress.org credits");
        }
    }
    admin.title = title.into();
    let menu_html = super::menu::output(ctx, &mut admin)?;
    let mut body = page::header(ctx, &mut admin, &menu_html)?;
    body.extend(super::dashboard::fill(ctx, template)?.into_bytes());
    body.extend(page::footer(ctx, &mut admin)?);
    let headers = page::response_headers(ctx, &admin)?;
    Ok(Response {
        status: 200,
        headers,
        body,
    })
}
