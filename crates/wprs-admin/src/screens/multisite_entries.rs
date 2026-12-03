//! Single-site behavior of multisite wp-admin entry points:
//! - wp-admin/ms-*.php (7 redirects to network_admin_url() == admin_url(), plus
//!   ms-delete-site.php which wp_die()s with "Multisite support is not enabled.")
//! - wp-admin/user/*.php (user/admin.php redirects to admin_url() on single-site)
//! - wp-admin/network/*.php (network/admin.php loads admin.php with network/menu.php
//!   capability checks, then wp_die()s with "Multisite support is not enabled.")
use super::Result;
use super::page;
use super::routes::Screen;
use crate::Ctx;
use wprs_feeds::Response;

pub(crate) const SCREENS: &[Screen] = &[
    // wp-admin/ms-*.php
    Screen::get("ms-admin.php", |ctx, p, _| ms_redirect(ctx, p, "")),
    Screen::get("ms-delete-site.php", |ctx, p, _| ms_disabled_die(ctx, p)),
    Screen::get("ms-edit.php", |ctx, p, _| ms_redirect(ctx, p, "")),
    Screen::get("ms-options.php", |ctx, p, _| {
        ms_redirect(ctx, p, "settings.php")
    }),
    Screen::get("ms-sites.php", |ctx, p, _| ms_redirect(ctx, p, "sites.php")),
    Screen::get("ms-themes.php", |ctx, p, _| {
        ms_redirect(ctx, p, "themes.php")
    }),
    Screen::get("ms-upgrade-network.php", |ctx, p, _| {
        ms_redirect(ctx, p, "upgrade.php")
    }),
    Screen::get("ms-users.php", |ctx, p, _| ms_redirect(ctx, p, "users.php")),
    // wp-admin/user/*.php (user/menu.php is in pre_admin::ENTRIES)
    Screen::get("user/about.php", |ctx, p, _| user_admin_redirect(ctx, p)),
    Screen::get("user/admin.php", |ctx, p, _| user_admin_redirect(ctx, p)),
    Screen::get("user/contribute.php", |ctx, p, _| {
        user_admin_redirect(ctx, p)
    }),
    Screen::get("user/credits.php", |ctx, p, _| user_admin_redirect(ctx, p)),
    Screen::get("user/freedoms.php", |ctx, p, _| user_admin_redirect(ctx, p)),
    Screen::get("user/index.php", |ctx, p, _| user_admin_redirect(ctx, p)),
    Screen::get("user/privacy.php", |ctx, p, _| user_admin_redirect(ctx, p)),
    Screen::get("user/profile.php", |ctx, p, _| user_admin_redirect(ctx, p)),
    Screen::get("user/user-edit.php", |ctx, p, _| {
        user_admin_redirect(ctx, p)
    }),
    // wp-admin/network/*.php (network/menu.php is in pre_admin::ENTRIES)
    Screen::get("network/about.php", network_admin),
    Screen::get("network/admin.php", network_admin),
    Screen::get("network/contribute.php", network_admin),
    Screen::get("network/credits.php", network_admin),
    Screen::get_post("network/edit.php", network_admin),
    Screen::get("network/freedoms.php", network_admin),
    Screen::get("network/index.php", network_admin),
    Screen::get("network/plugin-editor.php", network_admin),
    Screen::get("network/plugin-install.php", network_admin),
    Screen::get_post("network/plugins.php", network_admin),
    Screen::get("network/privacy.php", network_admin),
    Screen::get_post("network/profile.php", network_admin),
    Screen::get_post("network/settings.php", network_admin),
    Screen::get_post("network/setup.php", network_admin),
    Screen::get_post("network/site-info.php", network_admin),
    Screen::get_post("network/site-new.php", network_admin),
    Screen::get_post("network/site-settings.php", network_admin),
    Screen::get_post("network/site-themes.php", network_admin),
    Screen::get_post("network/site-users.php", network_admin),
    Screen::get_post("network/sites.php", network_admin),
    Screen::get("network/theme-editor.php", network_admin),
    Screen::get("network/theme-install.php", network_admin),
    Screen::get_post("network/themes.php", network_admin),
    Screen::get("network/update-core.php", network_admin),
    Screen::get("network/update.php", network_admin),
    Screen::get_post("network/upgrade.php", network_admin),
    Screen::get_post("network/user-edit.php", network_admin),
    Screen::get_post("network/user-new.php", network_admin),
    Screen::get_post("network/users.php", network_admin),
];

fn ms_redirect(ctx: &mut Ctx, pagenow: &'static str, target: &str) -> Result<Response> {
    let admin = match super::screens::bootstrap(ctx, pagenow, "")? {
        Ok(admin) => admin,
        Err(denied) => return Ok(denied),
    };
    let headers = page::response_headers(ctx, &admin)?;
    let location = if ctx.is_multisite {
        super::multisite_ops::network_admin_url(ctx, target).into_bytes()
    } else {
        crate::login::admin_url(ctx, target, "admin")?
    };
    crate::login::redirect(ctx, headers, location, 302)
}

fn ms_disabled_die(ctx: &mut Ctx, pagenow: &'static str) -> Result<Response> {
    let admin = match super::screens::bootstrap(ctx, pagenow, "")? {
        Ok(admin) => admin,
        Err(denied) => return Ok(denied),
    };
    super::screens::die(ctx, &admin, "Multisite support is not enabled.", None, 500)
}

fn user_admin_redirect(ctx: &mut Ctx, pagenow: &'static str) -> Result<Response> {
    // wp-admin/user/menu.php grants 'exist' for index.php and profile.php and
    // registers no other pages, so user_can_access_admin_page() is always true
    // for any authenticated user. Passing the "user/..." pagenow keeps regular
    // wp-admin/menu.php from rejecting pages like user/index.php or user/profile.php.
    ms_redirect(ctx, pagenow, "")
}

fn can(ctx: &mut Ctx, cap: &str) -> Result<bool> {
    wprs_auth::capabilities::current_user_can(ctx, cap.as_bytes(), &[]).map_err(|e| e.to_string())
}

/// Capability check matching wp-admin/network/menu.php + wp-admin/includes/menu.php
/// (user_can_access_admin_page) on single-site before network/admin.php reaches
/// `if ( ! is_multisite() ) wp_die( ... )`.
fn network_menu_can_access(ctx: &mut Ctx, file: &str) -> Result<bool> {
    let base = file.strip_prefix("network/").unwrap_or(file);
    match base {
        "sites.php" => can(ctx, "manage_sites"),
        "site-new.php" => can(ctx, "create_sites"),
        "upgrade.php" => can(ctx, "upgrade_network"),
        "users.php" => can(ctx, "manage_network_users"),
        "themes.php" => can(ctx, "manage_network_themes"),
        "plugins.php" => can(ctx, "manage_network_plugins"),
        "settings.php" => can(ctx, "manage_network_options"),
        "index.php" => {
            // wp-admin/network/menu.php + wp-admin/includes/menu.php:
            // $menu[2] requires 'manage_network'; $submenu['index.php'] has
            // 'index.php' ('read'), 'update-core.php' ($cap), and 'upgrade.php'
            // ('upgrade_network'). When 'index.php' is the only remaining submenu
            // item, includes/menu.php removes the redundant submenu and enforces
            // $menu[2]'s 'manage_network' capability instead.
            let has_other_sub = can(ctx, "update_core")?
                || can(ctx, "update_plugins")?
                || can(ctx, "update_themes")?
                || can(ctx, "update_languages")?
                || can(ctx, "upgrade_network")?;
            if has_other_sub {
                can(ctx, "read")
            } else {
                can(ctx, "manage_network")
            }
        }
        "update-core.php" => Ok(can(ctx, "update_core")?
            || can(ctx, "update_plugins")?
            || can(ctx, "update_themes")?
            || can(ctx, "update_languages")?),
        "user-new.php" => Ok(can(ctx, "manage_network_users")? && can(ctx, "create_users")?),
        "theme-install.php" => {
            let can_self = can(ctx, "install_themes")?;
            let has_other = can(ctx, "manage_network_themes")? || can(ctx, "edit_themes")?;
            Ok(can_self && has_other)
        }
        "theme-editor.php" => {
            let can_self = can(ctx, "edit_themes")?;
            let has_other = can(ctx, "manage_network_themes")? || can(ctx, "install_themes")?;
            Ok(can_self && has_other)
        }
        "plugin-install.php" => {
            let can_self = can(ctx, "install_plugins")?;
            let has_other = can(ctx, "manage_network_plugins")? || can(ctx, "edit_plugins")?;
            Ok(can_self && has_other)
        }
        "plugin-editor.php" => {
            let can_self = can(ctx, "edit_plugins")?;
            let has_other = can(ctx, "manage_network_plugins")? || can(ctx, "install_plugins")?;
            Ok(can_self && has_other)
        }
        _ => Ok(true),
    }
}

fn network_admin(ctx: &mut Ctx, pagenow: &'static str, query: &str) -> Result<Response> {
    if !network_menu_can_access(ctx, pagenow)? {
        return super::screens::access_denied(ctx);
    }
    if ctx.is_multisite {
        return super::network_admin::serve_network_screen(ctx, pagenow, query);
    }
    ms_disabled_die(ctx, pagenow)
}
