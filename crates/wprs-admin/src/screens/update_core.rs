//! wp-admin/update-core.php as WordPress shows it with wordpress.org out of
//! reach (SPEC §6.21 and the owner rule of 2026-11-19): no update offers, the
//! "last checked" line from the stored transient, and each re-check or
//! update action as the same offline no-op. wprs runs with the automatic
//! updater disabled (AUTOMATIC_UPDATER_DISABLED, WP_AUTO_UPDATE_CORE false),
//! the configuration the reference install uses.
use super::options::Request;
use super::page::{self, Admin, esc_url, lossy, option};
use super::routes::Screen;
use super::{Result, require_unhooked, unsupported};
use crate::Ctx;
use chrono::{DateTime, Datelike, FixedOffset, NaiveDateTime, Offset, TimeZone, Timelike};
use wprs_feeds::Response;
use wprs_php::{Key, Value};

const DENIED: &str = "Sorry, you are not allowed to update this site.";

fn can(ctx: &mut Ctx, admin: &mut Admin, cap: &str) -> Result<bool> {
    admin.can(ctx, cap)
}

fn get_value(request: &Request, name: &str) -> Result<Option<Vec<u8>>> {
    match request.get_value_slashed(name) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(super::options::unslash(&s))),
        Some(_) => unsupported("array update-core.php arguments"),
    }
}

fn property(value: &Value, name: &str) -> Option<Value> {
    super::themes::stored_object(value)
        .and_then(|(_, p)| p.get(&Key::from_bytes(name.as_bytes().to_vec())).cloned())
}

fn transient(ctx: &mut Ctx, name: &str) -> Result<Value> {
    wprs_options::site_transients::get(ctx, name).map_err(|e| e.to_string())
}

/// The stored update offers: get_core_updates() reads `updates`, and
/// get_theme_updates()/get_plugin_updates() read `response`, all of which
/// wprs never fills. Stored offers (from a site that ran PHP) refuse.
fn require_no_offers(ctx: &mut Ctx) -> Result<()> {
    for hook in [
        "pre_site_transient_update_plugins",
        "site_transient_update_plugins",
        "pre_site_transient_update_themes",
        "site_transient_update_themes",
    ] {
        require_unhooked(ctx, hook)?;
    }
    match property(&transient(ctx, "update_core")?, "updates") {
        Some(Value::Array(a)) if a.is_empty() => {}
        Some(Value::Array(_)) => return unsupported("stored core update offers"),
        _ => return unsupported("update_core transients without an updates list"),
    }
    for name in ["update_themes", "update_plugins"] {
        if property(&transient(ctx, name)?, "response").is_some_and(|r| r.to_bool()) {
            return unsupported("stored theme or plugin update offers");
        }
    }
    // wp_get_translation_updates().
    for name in ["update_core", "update_plugins", "update_themes"] {
        if property(&transient(ctx, name)?, "translations").is_some_and(|r| r.to_bool()) {
            return unsupported("stored translation updates");
        }
    }
    Ok(())
}

/// The site timezone as wp_timezone() builds it, and gmt_offset in
/// seconds as get_option( 'gmt_offset' ) reports it now.
enum Zone {
    Named(chrono_tz::Tz),
    Fixed(FixedOffset),
}

fn zone(ctx: &mut Ctx, now: i64) -> Result<(Zone, i64)> {
    let name = lossy(&super::page::option_bytes(ctx, "timezone_string")?);
    if !name.is_empty() {
        let tz: chrono_tz::Tz = name
            .parse()
            .or_else(|_| unsupported("invalid site timezone identifiers"))?;
        let at = DateTime::from_timestamp(now, 0).ok_or("timestamp out of range")?;
        // wp_timezone_override_offset(): round( offset / HOUR, 2 ) hours.
        let seconds = tz
            .offset_from_utc_datetime(&at.naive_utc())
            .fix()
            .local_minus_utc();
        let hours = (f64::from(seconds) / 3600.0 * 100.0).round() / 100.0;
        return Ok((Zone::Named(tz), (hours * 3600.0) as i64));
    }
    let hours: f64 = match option(ctx, "gmt_offset")? {
        Value::Int(n) => n as f64,
        Value::Float(f) => f,
        Value::String(s) => lossy(&s).trim().parse().unwrap_or(0.0),
        _ => 0.0,
    };
    let seconds = (hours * 3600.0) as i32;
    let fixed = FixedOffset::east_opt(seconds).ok_or("gmt_offset out of range")?;
    Ok((Zone::Fixed(fixed), i64::from(seconds)))
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// date_i18n( $format, $timestamp_with_offset ) for the formats this screen
/// uses: the wall time is read back in the site timezone and formatted there.
fn date_i18n(ctx: &mut Ctx, zone: &Zone, format: &str, with_offset: i64) -> Result<String> {
    require_unhooked(ctx, "wp_date")?;
    require_unhooked(ctx, "date_i18n")?;
    let local: NaiveDateTime = DateTime::from_timestamp(with_offset, 0)
        .ok_or("timestamp out of range")?
        .naive_utc();
    let (dt, abbreviation) = match zone {
        Zone::Named(tz) => {
            let dt = tz
                .from_local_datetime(&local)
                .single()
                .ok_or_else(|| "ambiguous local times".to_string())?;
            use chrono_tz::OffsetName as _;
            let abbreviation = dt.offset().abbreviation().map(str::to_string);
            (dt.fixed_offset(), abbreviation)
        }
        Zone::Fixed(offset) => {
            let dt = offset
                .from_local_datetime(&local)
                .single()
                .ok_or_else(|| "invalid local times".to_string())?;
            (dt, None)
        }
    };
    let mut out = String::new();
    for c in format.chars() {
        match c {
            'F' => out.push_str(MONTHS[dt.month0() as usize]),
            'j' => out.push_str(&dt.day().to_string()),
            'Y' => out.push_str(&dt.year().to_string()),
            'g' => out.push_str(
                &(if dt.hour() % 12 == 0 {
                    12
                } else {
                    dt.hour() % 12
                })
                .to_string(),
            ),
            'i' => out.push_str(&format!("{:02}", dt.minute())),
            'a' => out.push_str(if dt.hour() < 12 { "am" } else { "pm" }),
            'T' => match &abbreviation {
                Some(a) => out.push_str(a),
                None => out.push_str(&dt.format("%:z").to_string()),
            },
            c if c.is_ascii_alphabetic() => return unsupported("date format characters"),
            c => out.push(c),
        }
    }
    Ok(out)
}

fn notice(class: &str, message: &str) -> String {
    format!("<div class=\"notice {class}\"><p>{message}</p></div>")
}

fn page_response(ctx: &mut Ctx, admin: &mut Admin, content: &str) -> Result<Response> {
    super::themes::update_settings(ctx, admin)?;
    super::themes::item_counts(ctx, admin, None)?;
    let menu_html = super::menu::output(ctx, admin)?;
    let mut body = page::header(ctx, admin, &menu_html)?;
    body.extend(content.as_bytes());
    body.extend(page::footer(ctx, admin)?);
    let headers = page::response_headers(ctx, admin)?;
    Ok(Response {
        status: 200,
        headers,
        body,
    })
}

fn redirect(ctx: &mut Ctx, admin: &Admin, location: Vec<u8>) -> Result<Response> {
    let headers = page::response_headers(ctx, admin)?;
    crate::login::redirect(ctx, headers, location, 302)
}

/// do-plugin-upgrade and do-theme-upgrade: a page holding an iframe that
/// runs update.php's bulk upgrader for the chosen items. The request is
/// still slashed (wp_magic_quotes), and explode() and urlencode() run on the
/// slashed text, so names with quotes or backslashes refuse.
fn upgrade_frame(
    ctx: &mut Ctx,
    admin: &mut Admin,
    request: &Request,
    themes: bool,
) -> Result<Response> {
    let (param, bulk, nonce_action, title) = if themes {
        (
            "themes",
            "update-selected-themes",
            "bulk-update-themes",
            "Update Themes",
        )
    } else {
        (
            "plugins",
            "update-selected",
            "bulk-update-plugins",
            "Update Plugins",
        )
    };
    let plain = |s: &[u8]| !s.iter().any(|b| matches!(b, b'\'' | b'"' | b'\\' | 0));
    let mut items: Vec<Vec<u8>> = Vec::new();
    // `themes` in the query only counts for the plugin screen's `plugins`
    // argument: the theme screen without POST data was turned into the
    // Updates overview above.
    let from_get = match get_value(request, param)? {
        Some(v) if plain(&v) => Some(v),
        Some(_) => return unsupported("update-core.php item lists with quotes or backslashes"),
        None => None,
    };
    if let Some(v) = from_get {
        items.extend(v.split(|&b| b == b',').map(<[u8]>::to_vec));
    } else if let Some(value) = request.post.get(&Key::from_bytes(b"checked".to_vec())) {
        match value {
            Value::Array(list) => {
                for (_, v) in list.iter() {
                    match v {
                        Value::String(s) if plain(s) => items.push(s.clone()),
                        _ => return unsupported("update-core.php checked items needing slashes"),
                    }
                }
            }
            Value::String(s) if plain(s) => items.push(s.clone()),
            _ => return unsupported("update-core.php checked items needing slashes"),
        }
    } else {
        let location = crate::login::admin_url(ctx, "update-core.php", "admin")?;
        return redirect(ctx, admin, location);
    }
    for hook in ["wp_nonce_url", "update_bulk_plugins_complete_actions"] {
        require_unhooked(ctx, hook)?;
    }
    let list = items.join(&b',');
    let url = [
        format!("update.php?action={bulk}&{param}=").as_bytes(),
        &wprs_formatting::query_arg::urlencode(&list),
    ]
    .concat();
    // wp_nonce_url(): esc_html( add_query_arg( '_wpnonce', ... ) ).
    let token = super::page::nonce(ctx, nonce_action)?;
    let url = wprs_formatting::query_arg::add_query_arg(
        ctx,
        &[(b"_wpnonce".to_vec(), Value::String(token.into_bytes()))],
        &url,
    )
    .map_err(|e| e.to_string())?;
    let url = super::page::esc_html(ctx, &url)?;
    admin.title = title.into();
    let out = format!(
        "\t<div class=\"wrap\">\n\t\t<h1>{title}</h1>\n\t\t<iframe src=\"{url}\" style=\"width: 100%; height: 100%; min-height: 750px;\" frameborder=\"0\" title=\"Update progress\"></iframe>\n\t</div>\n\t"
    );
    page_response(ctx, admin, &out)
}

/// The screens this module serves.
pub(crate) const SCREENS: &[Screen] = &[Screen::get_post("update-core.php", |ctx, _, query| {
    serve(ctx, query)
})];

pub(crate) fn serve(ctx: &mut Ctx, query: &str) -> Result<Response> {
    let request = Request::parse_with_lists(ctx, query, &["checked"])?;
    let mut admin = match super::screens::bootstrap(ctx, "update-core.php", "")? {
        Ok(admin) => admin,
        Err(denied) => return Ok(denied),
    };
    super::update::check_for_updates(ctx, 60)?;
    let locale = super::page::option_bytes(ctx, "WPLANG")?;
    if !locale.is_empty() && locale != b"en_US" {
        return unsupported("the Updates screen in other locales");
    }
    // wp_enqueue_style( 'plugin-install' ): no such style is registered, so
    // WordPress prints nothing for it.
    admin.enqueue_script("plugin-install")?;
    admin.enqueue_script("updates")?;
    admin.enqueue_script("thickbox")?;
    admin.enqueue_style("thickbox")?;
    let caps = [
        can(ctx, &mut admin, "update_core")?,
        can(ctx, &mut admin, "update_themes")?,
        can(ctx, &mut admin, "update_plugins")?,
        can(ctx, &mut admin, "update_languages")?,
    ];
    let [update_core, update_themes, update_plugins, update_languages] = caps;
    if !caps.contains(&true) {
        return super::screens::die(ctx, &admin, DENIED, None, 500);
    }
    let mut action = match get_value(&request, "action")? {
        Some(a) => lossy(&a),
        None => "upgrade-core".into(),
    };
    let checked = request
        .post
        .get(&Key::from_bytes(b"checked".to_vec()))
        .is_some();
    let plugins_arg = get_value(&request, "plugins")?;
    let mut upgrade_error = None;
    if (action == "do-theme-upgrade" || (action == "do-plugin-upgrade" && plugins_arg.is_none()))
        && !checked
    {
        upgrade_error = Some(if action == "do-theme-upgrade" {
            "themes"
        } else {
            "plugins"
        });
        action = "upgrade-core".into();
    }
    admin.title = "WordPress Updates".into();
    admin.parent_file = "index.php".into();
    admin.screen.add_help(("overview".into(), "Overview".into(), "<p>On this screen, you can update to the latest version of WordPress, as well as update your themes, plugins, and translations.</p><p>If an update is available, you&#8127;ll see a notification appear in the Toolbar and navigation menu. Keeping your site updated is important for security. It also makes the internet a safer place for you and your readers.</p>".into()));
    admin.screen.add_help(("how-to-update".into(), "How to Update".into(), "<p><strong>WordPress</strong> &mdash; Updating your WordPress installation is a simple one-click procedure: just <strong>click on the &#8220;Update now&#8221; button</strong> when you are notified that a new version is available. In most cases, WordPress will automatically apply maintenance and security updates in the background for you.</p><p><strong>Themes and Plugins</strong> &mdash; To update individual themes or plugins from this screen, use the checkboxes to make your selection, then <strong>click on the appropriate &#8220;Update&#8221; button</strong>. To update all of your themes or plugins at once, you can check the box at the top of the section to select all before clicking the update button.</p>".into()));
    // wp_is_auto_update_enabled_for_type(): the updater is disabled.
    for hook in [
        "themes_auto_update_enabled",
        "plugins_auto_update_enabled",
        "automatic_updater_disabled",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let mut sidebar = "<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/dashboard-updates-screen/\">Documentation on Updating WordPress</a></p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>".to_string();
    if update_themes || update_plugins {
        admin.screen.add_help(("rollback-plugins-themes".into(), "Restore Plugin or Theme".into(), "<p>This feature will create a temporary backup of a plugin or theme before it is upgraded. This backup is used to restore the plugin or theme back to its previous state if there is an error during the update process.</p><p>On systems with fewer resources, this may lead to server timeouts or resource limits being reached. If you encounter an issue during the update process, please create a support forum topic and reference <strong>Rollback</strong> in the issue title.</p>".into()));
        sidebar.push_str("<p><a href=\"https://developer.wordpress.org/advanced-administration/wordpress/common-errors/\">Common Errors</a></p>");
    }
    admin.screen.set_help_sidebar(sidebar);
    match action.as_str() {
        "upgrade-core" => {}
        "do-core-upgrade" | "do-core-reinstall" => {
            if !update_core {
                return super::screens::die(ctx, &admin, DENIED, None, 500);
            }
            if let Some(page) = super::terms::check_admin_referer(
                ctx,
                &admin,
                &request,
                "upgrade-core",
                "_wpnonce",
            )? {
                return Ok(page);
            }
            // (Un)dismissing and do_core_upgrade() all start with
            // find_core_update(), which finds no stored offer.
            require_no_offers(ctx)?;
            return page_response(ctx, &mut admin, "");
        }
        "do-plugin-upgrade" | "do-theme-upgrade" => {
            let themes = action == "do-theme-upgrade";
            if !(if themes {
                update_themes
            } else {
                update_plugins
            }) {
                return super::screens::die(ctx, &admin, DENIED, None, 500);
            }
            if let Some(page) = super::terms::check_admin_referer(
                ctx,
                &admin,
                &request,
                "upgrade-core",
                "_wpnonce",
            )? {
                return Ok(page);
            }
            return upgrade_frame(ctx, &mut admin, &request, themes);
        }
        "do-translation-upgrade" => {
            if !update_languages {
                return super::screens::die(ctx, &admin, DENIED, None, 500);
            }
            return unsupported("translation updates");
        }
        "core-major-auto-updates-settings" => {
            if !update_core {
                return super::screens::die(ctx, &admin, DENIED, None, 500);
            }
            let mut location = crate::login::admin_url(ctx, "update-core.php", "admin")?;
            if let Some(value) = get_value(&request, "value")? {
                if let Some(page) = super::terms::check_admin_referer(
                    ctx,
                    &admin,
                    &request,
                    "core-major-auto-updates-nonce",
                    "_wpnonce",
                )? {
                    return Ok(page);
                }
                let saved = match value.as_slice() {
                    b"enable" => Some(("enabled", "enabled")),
                    b"disable" => Some(("disabled", "disabled")),
                    _ => None,
                };
                if let Some((stored, shown)) = saved {
                    wprs_options::site::update(
                        ctx,
                        "auto_update_core_major",
                        Value::String(stored.as_bytes().to_vec()),
                    )
                    .map_err(|e| e.to_string())?;
                    location.extend(format!("?core-major-auto-updates-saved={shown}").into_bytes());
                }
            }
            return redirect(ctx, &admin, location);
        }
        other => {
            // update-core-custom_{$action}: nothing is hooked, nothing printed.
            require_unhooked(ctx, &format!("update-core-custom_{other}"))?;
            let headers = page::response_headers(ctx, &admin)?;
            return Ok(Response {
                status: 200,
                headers,
                body: Vec::new(),
            });
        }
    }
    let force = get_value(&request, "force-check")?.is_some_and(|v| Value::String(v).to_bool());
    super::screens::wp_version_check(ctx, force)?;
    require_no_offers(ctx)?;
    for hook in [
        "wp_admin_notice",
        "wp_admin_notice_args",
        "wp_admin_notice_markup",
        "core_upgrade_preamble",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let mut out = String::from(
        "\t<div class=\"wrap\">\n\t<h1>WordPress Updates</h1>\n\t<p>Updates may take several minutes to complete. If there is no feedback after 5 minutes, or if there are errors please refer to the Help section above.</p>\n\n\t",
    );
    // An upgrade error notice needs pending updates, of which there are none.
    let _ = upgrade_error;
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    let (zone, offset) = zone(ctx, now)?;
    let last = match property(&transient(ctx, "update_core")?, "last_checked") {
        Some(Value::Int(t)) => t + offset,
        _ => return unsupported("update_core transients without a check time"),
    };
    out.push_str("<h2 class=\"wp-current-version\">Current version: 7.1.4</h2>");
    let date = date_i18n(ctx, &zone, "F j, Y", last)?;
    let time = date_i18n(ctx, &zone, "g:i a T", last)?;
    let check = crate::login::admin_url(ctx, "update-core.php?force-check=1", "admin")?;
    let check = esc_url(ctx, &check)?;
    out.push_str(&format!("<p class=\"update-last-checked\">Last checked on {date} at {time}. <a href=\"{check}\">Check again.</a></p>"));
    if update_core {
        // core_auto_updates_settings().
        match get_value(&request, "core-major-auto-updates-saved")?.as_deref() {
            Some(b"enabled") => out.push_str(&notice("notice-success is-dismissible", "Automatic updates for all WordPress versions have been enabled. Thank you!")),
            Some(b"disabled") => out.push_str(&notice("notice-success is-dismissible", "WordPress will only receive automatic security and maintenance releases from now on.")),
            _ => {}
        }
        for hook in [
            "allow_dev_auto_core_updates",
            "allow_minor_auto_core_updates",
            "allow_major_auto_core_updates",
            "automatic_updates_is_vcs_checkout",
            "after_core_auto_updates_settings",
        ] {
            require_unhooked(ctx, hook)?;
        }
        // WP_Automatic_Updater::is_vcs_checkout( ABSPATH ): wprs has no core
        // files under version control (docs/DEVIATIONS.md, "Updates screen").
        out.push_str("\n\t<p class=\"auto-update-status\">\n\t\tThis site will not receive automatic updates for new versions of WordPress.\t</p>\n\n\t");
        // core_upgrade_preamble() with no offers.
        let about = crate::login::admin_url(ctx, "about.php", "admin")?;
        let about = esc_url(ctx, &about)?;
        out.push_str(&format!("<h2 class=\"response\">You have the latest version of WordPress.</h2><ul class=\"core-updates\"></ul><p><a href=\"{about}\">Learn more about WordPress 7.1.4</a>.</p>"));
    }
    if update_plugins {
        out.push_str("<h2>Plugins</h2><p>Your plugins are all up to date.</p>");
    }
    if update_themes {
        out.push_str("<h2>Themes</h2><p>Your themes are all up to date.</p>");
    }
    let _ = update_languages;
    out.push_str("</div>");
    page_response(ctx, &mut admin, &out)
}
