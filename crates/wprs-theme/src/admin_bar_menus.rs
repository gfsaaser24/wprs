//! Port of the 18 menu-builder functions in `wp-includes/admin-bar.php` operating on `WpAdminBar`.

use crate::class_wp_admin_bar::{AdminBarNode, WpAdminBar};
use wprs_hooks::HookContext;
use wprs_php::{Key, PhpArray, Value};

fn meta_pairs(pairs: &[(&str, Value)]) -> PhpArray {
    let mut m = PhpArray::new();
    for (k, v) in pairs {
        m.insert(Key::from_bytes(k.as_bytes().to_vec()), v.clone());
    }
    m
}

fn s(v: &str) -> Value {
    Value::String(v.as_bytes().to_vec())
}

fn esc_attr_basic(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('\'', "&#039;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// `wp_admin_bar_add_secondary_groups( $wp_admin_bar )`
pub fn wp_admin_bar_add_secondary_groups<C: HookContext>(ctx: &mut C, bar: &mut WpAdminBar) {
    let mut top_sec = AdminBarNode::group("top-secondary");
    top_sec.meta = meta_pairs(&[("class", s("ab-top-secondary"))]);
    bar.add_group(ctx, top_sec);

    let mut logo_ext = AdminBarNode::group("wp-logo-external");
    logo_ext.parent = Some("wp-logo".to_string());
    logo_ext.meta = meta_pairs(&[("class", s("ab-sub-secondary"))]);
    bar.add_group(ctx, logo_ext);
}

/// `wp_admin_bar_wp_menu( $wp_admin_bar )`
pub fn wp_admin_bar_wp_menu<C: HookContext>(
    ctx: &mut C,
    bar: &mut WpAdminBar,
    about_url: Option<&str>,
    contribute_url: Option<&str>,
) {
    let mut logo = AdminBarNode::item(
        "wp-logo",
        "<span class=\"ab-icon\" aria-hidden=\"true\"></span><span class=\"screen-reader-text\">About WordPress</span>",
    );
    logo.href = about_url.map(str::to_string);
    logo.meta = if about_url.is_some() {
        meta_pairs(&[("menu_title", s("About WordPress"))])
    } else {
        meta_pairs(&[("tabindex", Value::Int(0))])
    };
    bar.add_node(ctx, logo);

    if let Some(url) = about_url {
        let mut n = AdminBarNode::item("about", "About WordPress");
        n.parent = Some("wp-logo".to_string());
        n.href = Some(url.to_string());
        bar.add_node(ctx, n);
    }
    if let Some(url) = contribute_url {
        let mut n = AdminBarNode::item("contribute", "Get Involved");
        n.parent = Some("wp-logo".to_string());
        n.href = Some(url.to_string());
        bar.add_node(ctx, n);
    }

    for (id, title, href) in [
        ("wporg", "WordPress.org", "https://wordpress.org/"),
        (
            "documentation",
            "Documentation",
            "https://wordpress.org/documentation/",
        ),
        ("learn", "Learn WordPress", "https://learn.wordpress.org/"),
        (
            "support-forums",
            "Support",
            "https://wordpress.org/support/forums/",
        ),
        (
            "feedback",
            "Feedback",
            "https://wordpress.org/support/forum/requests-and-feedback",
        ),
    ] {
        let mut n = AdminBarNode::item(id, title);
        n.parent = Some("wp-logo-external".to_string());
        n.href = Some(href.to_string());
        bar.add_node(ctx, n);
    }
}

/// `wp_admin_bar_sidebar_toggle( $wp_admin_bar )`
pub fn wp_admin_bar_sidebar_toggle<C: HookContext>(
    ctx: &mut C,
    bar: &mut WpAdminBar,
    is_admin: bool,
) {
    if !is_admin {
        return;
    }
    let mut n = AdminBarNode::item(
        "menu-toggle",
        "<span class=\"ab-icon\" aria-hidden=\"true\"></span><span class=\"screen-reader-text\">Menu</span>",
    );
    n.href = Some("#".to_string());
    bar.add_node(ctx, n);
}

/// `wp_admin_bar_my_account_item( $wp_admin_bar )`
pub fn wp_admin_bar_my_account_item<C: HookContext>(
    ctx: &mut C,
    bar: &mut WpAdminBar,
    user_id: u64,
    display_name: &str,
    profile_url: Option<&str>,
    avatar_html: &str,
) {
    if user_id == 0 {
        return;
    }
    let howdy = format!(
        "Howdy, <span class=\"display-name\">{}</span>",
        esc_attr_basic(display_name)
    );
    let menu_title = format!("Howdy, {display_name}");
    let mut n = AdminBarNode::item("my-account", format!("{howdy}{avatar_html}"));
    n.parent = Some("top-secondary".to_string());
    n.href = profile_url.map(str::to_string);
    n.meta = meta_pairs(&[
        (
            "class",
            s(if avatar_html.is_empty() {
                ""
            } else {
                "with-avatar"
            }),
        ),
        ("menu_title", s(&menu_title)),
        (
            "tabindex",
            if profile_url.is_some() {
                s("")
            } else {
                Value::Int(0)
            },
        ),
    ]);
    bar.add_node(ctx, n);
}

/// `wp_admin_bar_my_account_menu( $wp_admin_bar )`
#[allow(clippy::too_many_arguments)]
pub fn wp_admin_bar_my_account_menu<C: HookContext>(
    ctx: &mut C,
    bar: &mut WpAdminBar,
    user_id: u64,
    display_name: &str,
    user_login: &str,
    profile_url: Option<&str>,
    avatar_html: &str,
    logout_url: &str,
) {
    if user_id == 0 {
        return;
    }
    let mut grp = AdminBarNode::group("user-actions");
    grp.parent = Some("my-account".to_string());
    bar.add_group(ctx, grp);

    let mut user_info = format!(
        "{avatar_html}<span class='display-name'>{}</span>",
        esc_attr_basic(display_name)
    );
    if display_name != user_login {
        user_info.push_str(&format!(
            "<span class='username'>{}</span>",
            esc_attr_basic(user_login)
        ));
    }
    if profile_url.is_some() {
        user_info.push_str("<span class='display-name edit-profile'>Edit Profile</span>");
    }

    let mut ui = AdminBarNode::item("user-info", user_info);
    ui.parent = Some("user-actions".to_string());
    ui.href = profile_url.map(str::to_string);
    bar.add_node(ctx, ui);

    let mut lo = AdminBarNode::item("logout", "Log Out");
    lo.parent = Some("user-actions".to_string());
    lo.href = Some(logout_url.to_string());
    bar.add_node(ctx, lo);
}

/// `wp_admin_bar_site_menu( $wp_admin_bar )`
#[allow(clippy::too_many_arguments)]
pub fn wp_admin_bar_site_menu<C: HookContext>(
    ctx: &mut C,
    bar: &mut WpAdminBar,
    is_logged_in: bool,
    is_admin: bool,
    can_read: bool,
    can_activate_plugins: bool,
    blogname: &str,
    home_url: &str,
    admin_url: &str,
) {
    if !is_logged_in {
        return;
    }
    let mut sn = AdminBarNode::item("site-name", blogname);
    sn.href = Some(if is_admin || !can_read {
        home_url.to_string()
    } else {
        admin_url.to_string()
    });
    sn.meta = meta_pairs(&[("menu_title", s(blogname))]);
    bar.add_node(ctx, sn);

    if is_admin {
        let mut vs = AdminBarNode::item("view-site", "Visit Site");
        vs.parent = Some("site-name".to_string());
        vs.href = Some(home_url.to_string());
        bar.add_node(ctx, vs);
    } else if can_read {
        let mut d = AdminBarNode::item("dashboard", "Dashboard");
        d.parent = Some("site-name".to_string());
        d.href = Some(admin_url.to_string());
        bar.add_node(ctx, d);

        if can_activate_plugins {
            let mut pl = AdminBarNode::item("plugins", "Plugins");
            pl.parent = Some("site-name".to_string());
            pl.href = Some(format!("{admin_url}plugins.php"));
            bar.add_node(ctx, pl);
        }
    }
}

/// `wp_admin_bar_edit_site_menu( $wp_admin_bar )`
pub fn wp_admin_bar_edit_site_menu<C: HookContext>(
    ctx: &mut C,
    bar: &mut WpAdminBar,
    is_block_theme: bool,
    can_edit_theme_options: bool,
    is_admin: bool,
    site_editor_url: &str,
) {
    if !is_block_theme || !can_edit_theme_options || is_admin {
        return;
    }
    let mut n = AdminBarNode::item("site-editor", "Edit Site");
    n.href = Some(site_editor_url.to_string());
    bar.add_node(ctx, n);
}

/// `wp_admin_bar_customize_menu( $wp_admin_bar )`
pub fn wp_admin_bar_customize_menu<C: HookContext>(
    ctx: &mut C,
    bar: &mut WpAdminBar,
    is_block_theme: bool,
    has_customize_register: bool,
    can_customize: bool,
    is_admin: bool,
    customize_url: &str,
) {
    if (is_block_theme && !has_customize_register) || !can_customize || is_admin {
        return;
    }
    let mut n = AdminBarNode::item("customize", "Customize");
    n.href = Some(customize_url.to_string());
    n.meta = meta_pairs(&[("class", s("hide-if-no-customize"))]);
    bar.add_node(ctx, n);
}

/// `wp_admin_bar_my_sites_menu( $wp_admin_bar )`
pub fn wp_admin_bar_my_sites_menu(_bar: &mut WpAdminBar, _is_logged_in: bool, _is_multisite: bool) {
}

/// `wp_admin_bar_shortlink_menu( $wp_admin_bar )`
pub fn wp_admin_bar_shortlink_menu<C: HookContext>(
    ctx: &mut C,
    bar: &mut WpAdminBar,
    shortlink: &str,
) {
    if shortlink.is_empty() {
        return;
    }
    let html = format!(
        "<input class=\"shortlink-input\" type=\"text\" readonly=\"readonly\" value=\"{}\" aria-label=\"Shortlink\" />",
        esc_attr_basic(shortlink)
    );
    let mut n = AdminBarNode::item("get-shortlink", "Shortlink");
    n.href = Some(shortlink.to_string());
    n.meta = meta_pairs(&[("html", s(&html))]);
    bar.add_node(ctx, n);
}

/// `wp_admin_bar_edit_menu( $wp_admin_bar )`
pub fn wp_admin_bar_edit_menu<C: HookContext>(
    ctx: &mut C,
    bar: &mut WpAdminBar,
    node_id: &str,
    title: &str,
    href: &str,
) {
    if href.is_empty() {
        return;
    }
    let mut n = AdminBarNode::item(node_id, title);
    n.href = Some(href.to_string());
    bar.add_node(ctx, n);
}

/// `wp_admin_bar_command_palette_menu( WP_Admin_Bar $wp_admin_bar )`
pub fn wp_admin_bar_command_palette_menu<C: HookContext>(
    ctx: &mut C,
    bar: &mut WpAdminBar,
    is_admin: bool,
    enqueued: bool,
    user_agent: &str,
) {
    if !is_admin || !enqueued {
        return;
    }
    let ua_lower = user_agent.to_ascii_lowercase();
    let is_apple = ua_lower.contains("macintosh")
        || ua_lower.contains("mac os x")
        || ua_lower.contains("mac_powerpc");
    let shortcut = if is_apple { "⌘K" } else { "Ctrl+K" };
    let title = format!(
        "<span class=\"ab-icon\" aria-hidden=\"true\"></span><span class=\"ab-label\"><kbd>{shortcut}</kbd><span class=\"screen-reader-text\"> Open command palette</span></span>"
    );
    let mut n = AdminBarNode::item("command-palette", title);
    n.href = Some("#".to_string());
    n.meta = meta_pairs(&[
        ("class", s("hide-if-no-js")),
        (
            "onclick",
            s("wp.data.dispatch( \"core/commands\" ).open(); return false;"),
        ),
    ]);
    bar.add_node(ctx, n);
}

/// `wp_admin_bar_new_content_menu( $wp_admin_bar )`
pub fn wp_admin_bar_new_content_menu<C: HookContext>(
    ctx: &mut C,
    bar: &mut WpAdminBar,
    actions: &[(&str, &str, &str)],
    admin_base_url: &str,
) {
    let Some((first_link, _, _)) = actions.first() else {
        return;
    };
    let mut root = AdminBarNode::item(
        "new-content",
        "<span class=\"ab-icon\" aria-hidden=\"true\"></span><span class=\"ab-label\">New</span>",
    );
    root.href = Some(format!("{admin_base_url}{first_link}"));
    root.meta = meta_pairs(&[("menu_title", s("New"))]);
    bar.add_node(ctx, root);

    for (link, title, id) in actions {
        let mut item = AdminBarNode::item(*id, *title);
        item.parent = Some("new-content".to_string());
        item.href = Some(format!("{admin_base_url}{link}"));
        bar.add_node(ctx, item);
    }
}

/// `wp_admin_bar_comments_menu( $wp_admin_bar )`
pub fn wp_admin_bar_comments_menu<C: HookContext>(
    ctx: &mut C,
    bar: &mut WpAdminBar,
    can_edit_posts: bool,
    awaiting_mod: u64,
    comments_url: &str,
) {
    if !can_edit_posts {
        return;
    }
    let awaiting_text = if awaiting_mod == 1 {
        format!("{awaiting_mod} Comment in moderation")
    } else {
        format!("{awaiting_mod} Comments in moderation")
    };
    let title = format!(
        "<span class=\"ab-icon\" aria-hidden=\"true\"></span><span class=\"ab-label awaiting-mod pending-count count-{awaiting_mod}\" aria-hidden=\"true\">{awaiting_mod}</span><span class=\"screen-reader-text comments-in-moderation-text\">{awaiting_text}</span>"
    );
    let mut n = AdminBarNode::item("comments", title);
    n.href = Some(comments_url.to_string());
    bar.add_node(ctx, n);
}

/// `wp_admin_bar_appearance_menu( $wp_admin_bar )`
#[allow(clippy::too_many_arguments)]
pub fn wp_admin_bar_appearance_menu<C: HookContext>(
    ctx: &mut C,
    bar: &mut WpAdminBar,
    can_switch_themes: bool,
    can_edit_theme_options: bool,
    supports_widgets: bool,
    supports_menus: bool,
    supports_background: bool,
    supports_header: bool,
    admin_base_url: &str,
) {
    let mut grp = AdminBarNode::group("appearance");
    grp.parent = Some("site-name".to_string());
    bar.add_group(ctx, grp);

    if can_switch_themes {
        let mut n = AdminBarNode::item("themes", "Themes");
        n.parent = Some("appearance".to_string());
        n.href = Some(format!("{admin_base_url}themes.php"));
        bar.add_node(ctx, n);
    }
    if !can_edit_theme_options {
        return;
    }
    if supports_widgets {
        let mut n = AdminBarNode::item("widgets", "Widgets");
        n.parent = Some("appearance".to_string());
        n.href = Some(format!("{admin_base_url}widgets.php"));
        bar.add_node(ctx, n);
    }
    if supports_menus || supports_widgets {
        let mut n = AdminBarNode::item("menus", "Menus");
        n.parent = Some("appearance".to_string());
        n.href = Some(format!("{admin_base_url}nav-menus.php"));
        bar.add_node(ctx, n);
    }
    if supports_background {
        let mut n = AdminBarNode::item("background", "Background");
        n.parent = Some("appearance".to_string());
        n.href = Some(format!("{admin_base_url}themes.php?page=custom-background"));
        n.meta = meta_pairs(&[("class", s("hide-if-customize"))]);
        bar.add_node(ctx, n);
    }
    if supports_header {
        let mut n = AdminBarNode::item("header", "Header");
        n.parent = Some("appearance".to_string());
        n.href = Some(format!("{admin_base_url}themes.php?page=custom-header"));
        n.meta = meta_pairs(&[("class", s("hide-if-customize"))]);
        bar.add_node(ctx, n);
    }
}

/// `wp_admin_bar_updates_menu( $wp_admin_bar )`
pub fn wp_admin_bar_updates_menu<C: HookContext>(
    ctx: &mut C,
    bar: &mut WpAdminBar,
    total_updates: u64,
    updates_url: &str,
) {
    if total_updates == 0 {
        return;
    }
    let updates_text = if total_updates == 1 {
        format!("{total_updates} update available")
    } else {
        format!("{total_updates} updates available")
    };
    let title = format!(
        "<span class=\"ab-icon\" aria-hidden=\"true\"></span><span class=\"ab-label\" aria-hidden=\"true\">{total_updates}</span><span class=\"screen-reader-text updates-available-text\">{updates_text}</span>"
    );
    let mut n = AdminBarNode::item("updates", title);
    n.href = Some(updates_url.to_string());
    bar.add_node(ctx, n);
}

/// `wp_admin_bar_search_menu( $wp_admin_bar )`
pub fn wp_admin_bar_search_menu<C: HookContext>(
    ctx: &mut C,
    bar: &mut WpAdminBar,
    is_admin: bool,
    home_url: &str,
) {
    if is_admin {
        return;
    }
    let form = format!(
        "<form action=\"{}\" method=\"get\" id=\"adminbarsearch\"><input class=\"adminbar-input\" name=\"s\" id=\"adminbar-search\" type=\"text\" value=\"\" maxlength=\"150\" /><label for=\"adminbar-search\" class=\"screen-reader-text\">Search</label><input type=\"submit\" class=\"adminbar-button\" value=\"Search\" /></form>",
        esc_attr_basic(home_url)
    );
    let mut n = AdminBarNode::item("search", form);
    n.parent = Some("top-secondary".to_string());
    n.meta = meta_pairs(&[
        ("class", s("admin-bar-search")),
        ("tabindex", Value::Int(-1)),
    ]);
    bar.add_node(ctx, n);
}

/// `wp_admin_bar_recovery_mode_menu( $wp_admin_bar )`
pub fn wp_admin_bar_recovery_mode_menu<C: HookContext>(
    ctx: &mut C,
    bar: &mut WpAdminBar,
    is_recovery_mode: bool,
    exit_url: &str,
) {
    if !is_recovery_mode {
        return;
    }
    let mut n = AdminBarNode::item("recovery-mode", "Exit Recovery Mode");
    n.parent = Some("top-secondary".to_string());
    n.href = Some(exit_url.to_string());
    bar.add_node(ctx, n);
}
