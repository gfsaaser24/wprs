//! Ports of 6 `WP_List_Table` subclasses (30 methods):
//! - `WP_Application_Passwords_List_Table` (12 methods)
//! - `WP_Themes_List_Table` (11 methods)
//! - `WP_Post_Comments_List_Table` (4 methods)
//! - `WP_Links_List_Table::column_default` (1 method)
//! - `WP_Privacy_Data_Export_Requests_List_Table::get_primary_column_aria_label` (1 method)
//! - `WP_Privacy_Data_Removal_Requests_List_Table::get_primary_column_aria_label` (1 method)

use wprs_formatting::escaping::{EscapeContext, esc_attr, esc_html, esc_js};
use wprs_formatting::url::{UrlContext, esc_url};
use wprs_hooks::HookContext;
use wprs_php::{Key, PhpArray, Value};

use crate::admin::plugin_api::php_push;

fn php_string(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

fn esc_attr_str<C: EscapeContext>(ctx: &mut C, s: &str) -> String {
    esc_attr(ctx, s.as_bytes())
        .map(|b| php_string(&b))
        .unwrap_or_else(|_| s.to_owned())
}

fn esc_html_str<C: EscapeContext>(ctx: &mut C, s: &str) -> String {
    esc_html(ctx, s.as_bytes())
        .map(|b| php_string(&b))
        .unwrap_or_else(|_| s.to_owned())
}

fn esc_url_str<C: UrlContext + HookContext>(ctx: &mut C, s: &str) -> String {
    esc_url(
        ctx,
        Value::String(s.as_bytes().to_vec()),
        Value::Null,
        Value::String(b"display".to_vec()),
    )
    .map(|b| php_string(&b))
    .unwrap_or_else(|_| s.to_owned())
}

fn esc_js_str<C: EscapeContext>(ctx: &mut C, s: &str) -> String {
    esc_js(ctx, s.as_bytes())
        .map(|b| php_string(&b))
        .unwrap_or_else(|_| s.to_owned())
}

fn strip_tags_simple(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.trim().to_owned()
}

fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.') {
            out.push(b as char);
        } else if b == b' ' {
            out.push('+');
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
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

/// Formats a UTC Unix timestamp as WordPress `date_i18n( 'F j, Y', $ts )`.
fn format_f_j_y(ts: i64) -> String {
    let days = ts.div_euclid(86_400);
    // Howard Hinnant's civil_from_days algorithm.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    let month_name = MONTHS[(m - 1) as usize];
    format!("{month_name} {d}, {year}")
}

fn get_str_field(item: &PhpArray, key: &[u8]) -> String {
    item.get(&Key::String(key.to_vec()))
        .map(php_string)
        .unwrap_or_default()
}

fn get_int_field(item: &PhpArray, key: &[u8]) -> i64 {
    item.get(&Key::String(key.to_vec()))
        .map(|v| v.to_int())
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// 1. WP_Application_Passwords_List_Table (12 methods)
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
pub(crate) struct WpApplicationPasswordsListTable {
    pub screen_id: String,
    pub items: Vec<PhpArray>,
    pub hidden_columns: Vec<String>,
}

impl WpApplicationPasswordsListTable {
    /// Port of `WP_Application_Passwords_List_Table::get_columns`.
    pub(crate) fn get_columns(&self) -> PhpArray {
        let mut cols = PhpArray::new();
        for (k, v) in [
            ("name", "Name"),
            ("created", "Created"),
            ("last_used", "Last Used"),
            ("last_ip", "Last IP"),
            ("revoke", "Revoke"),
        ] {
            cols.insert(
                Key::String(k.as_bytes().to_vec()),
                Value::String(v.as_bytes().to_vec()),
            );
        }
        cols
    }

    /// Port of `WP_Application_Passwords_List_Table::prepare_items`.
    pub(crate) fn prepare_items(&mut self, user_passwords: Vec<PhpArray>) {
        let mut reversed = user_passwords;
        reversed.reverse();
        self.items = reversed;
    }

    /// Port of `WP_Application_Passwords_List_Table::column_name`.
    pub(crate) fn column_name<C: EscapeContext>(&self, ctx: &mut C, item: &PhpArray) -> String {
        esc_html_str(ctx, &get_str_field(item, b"name"))
    }

    /// Port of `WP_Application_Passwords_List_Table::column_created`.
    pub(crate) fn column_created(&self, item: &PhpArray) -> String {
        let ts = get_int_field(item, b"created");
        if ts == 0 {
            "&mdash;".to_owned()
        } else {
            format_f_j_y(ts)
        }
    }

    /// Port of `WP_Application_Passwords_List_Table::column_last_used`.
    pub(crate) fn column_last_used(&self, item: &PhpArray) -> String {
        let ts = get_int_field(item, b"last_used");
        if ts == 0 {
            "&mdash;".to_owned()
        } else {
            format_f_j_y(ts)
        }
    }

    /// Port of `WP_Application_Passwords_List_Table::column_last_ip`.
    pub(crate) fn column_last_ip(&self, item: &PhpArray) -> String {
        let ip = get_str_field(item, b"last_ip");
        if ip.is_empty() {
            "&mdash;".to_owned()
        } else {
            ip
        }
    }

    /// Port of `WP_Application_Passwords_List_Table::column_revoke`.
    pub(crate) fn column_revoke<C: EscapeContext>(&self, ctx: &mut C, item: &PhpArray) -> String {
        let uuid = get_str_field(item, b"uuid");
        let item_name = get_str_field(item, b"name");
        let name = format!("revoke-application-password-{uuid}");
        let name_esc = esc_attr_str(ctx, &name);
        let aria_esc = esc_attr_str(ctx, &format!("Revoke \"{item_name}\""));
        format!(
            "<button type=\"button\" name=\"{name_esc}\" id=\"{name_esc}\" class=\"button delete\" aria-label=\"{aria_esc}\">Revoke</button>"
        )
    }

    /// Port of `WP_Application_Passwords_List_Table::column_default`.
    pub(crate) fn column_default(&self, _item: &PhpArray, column_name: &str) -> String {
        // Fires `manage_{$this->screen->id}_custom_column`; returns empty when no listeners.
        let _ = (&self.screen_id, column_name);
        String::new()
    }

    /// Port of `WP_Application_Passwords_List_Table::display_tablenav`.
    pub(crate) fn display_tablenav<C: EscapeContext>(&self, ctx: &mut C, which: &str) -> String {
        let which_esc = esc_attr_str(ctx, which);
        let mut out = format!("\t\t<div class=\"tablenav {which_esc}\">\n\t\t\t");
        if which == "bottom" {
            out.push_str(
                "\t\t\t\t<div class=\"alignright\">\n\t\t\t\t\t<button type=\"button\" name=\"revoke-all-application-passwords\" id=\"revoke-all-application-passwords\" class=\"button delete\">Revoke all application passwords</button>\n\t\t\t\t</div>\n\t\t\t",
            );
        }
        out.push_str(
            "\t\t\t<div class=\"alignleft actions bulkactions\">\n\t\t\t\t\t\t\t</div>\n\t\t\t<div class=\"tablenav-pages no-pages\"><span class=\"displaying-num\">0 items</span></div>\t\t\t<br class=\"clear\" />\n\t\t</div>\n\t\t",
        );
        out
    }

    /// Port of `WP_Application_Passwords_List_Table::get_default_primary_column_name`.
    pub(crate) fn get_default_primary_column_name(&self) -> &'static str {
        "name"
    }

    /// Port of `WP_Application_Passwords_List_Table::single_row`.
    pub(crate) fn single_row<C: EscapeContext>(&self, ctx: &mut C, item: &PhpArray) -> String {
        let uuid = esc_attr_str(ctx, &get_str_field(item, b"uuid"));
        let cols = self.get_columns();
        let primary = self.get_default_primary_column_name();
        let mut out = format!("<tr data-uuid=\"{uuid}\">");

        for (k, v) in cols.iter() {
            let col_name = match k {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(n) => n.to_string(),
            };
            let display_name = php_string(v);
            let mut classes = format!("{col_name} column-{col_name}");
            if primary == col_name {
                classes.push_str(" has-row-actions column-primary");
            }
            if self.hidden_columns.iter().any(|h| h == &col_name) {
                classes.push_str(" hidden");
            }
            let data = format!(
                "data-colname=\"{}\"",
                esc_attr_str(ctx, &strip_tags_simple(&display_name))
            );
            let attrs = format!("class='{classes}' {data}");
            let body = match col_name.as_str() {
                "name" => self.column_name(ctx, item),
                "created" => self.column_created(item),
                "last_used" => self.column_last_used(item),
                "last_ip" => self.column_last_ip(item),
                "revoke" => self.column_revoke(ctx, item),
                other => self.column_default(item, other),
            };
            if primary == col_name {
                out.push_str(&format!(
                    "<th {attrs} scope=\"row\">{body}<button type=\"button\" class=\"toggle-row\"><span class=\"screen-reader-text\">Show more details</span></button></th>"
                ));
            } else {
                out.push_str(&format!("<td {attrs}>{body}</td>"));
            }
        }
        out.push_str("</tr>");
        out
    }

    /// Port of `WP_Application_Passwords_List_Table::print_js_template_row`.
    pub(crate) fn print_js_template_row<C: EscapeContext>(&self, ctx: &mut C) -> String {
        let cols = self.get_columns();
        let primary = self.get_default_primary_column_name();
        let mut out = String::from("<tr data-uuid=\"{{ data.uuid }}\">");

        for (k, v) in cols.iter() {
            let col_name = match k {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(n) => n.to_string(),
            };
            let display_name = php_string(v);
            let is_primary = primary == col_name;
            let mut classes = format!("{col_name} column-{col_name}");
            if is_primary {
                classes.push_str(" has-row-actions column-primary");
            }
            if self.hidden_columns.iter().any(|h| h == &col_name) {
                classes.push_str(" hidden");
            }
            out.push_str(&format!(
                "<td class=\"{}\" data-colname=\"{}\">",
                esc_attr_str(ctx, &classes),
                esc_attr_str(ctx, &strip_tags_simple(&display_name)),
            ));

            match col_name.as_str() {
                "name" => out.push_str("{{ data.name }}"),
                "created" => out.push_str(
                    "<# print( wp.date.dateI18n( \"F j, Y\", data.created ) ) #>",
                ),
                "last_used" => out.push_str(
                    "<# print( data.last_used !== null ? wp.date.dateI18n( \"F j, Y\", data.last_used ) : '—' ) #>",
                ),
                "last_ip" => out.push_str("{{ data.last_ip || '—' }}"),
                "revoke" => {
                    let aria = esc_attr_str(ctx, "Revoke \"{{ data.name }}\"");
                    out.push_str(&format!(
                        "<button type=\"button\" class=\"button delete\" aria-label=\"{aria}\">Revoke</button>"
                    ));
                }
                _ => {}
            }

            if is_primary {
                out.push_str(
                    "<button type=\"button\" class=\"toggle-row\"><span class=\"screen-reader-text\">Show more details</span></button>",
                );
            }
            out.push_str("</td>");
        }
        out.push_str("</tr>");
        out
    }
}

// ---------------------------------------------------------------------------
// 2. WP_Themes_List_Table (11 methods)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub(crate) struct ThemeEntry {
    pub stylesheet: String,
    pub template: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub author_uri: String,
    pub description: String,
    pub tags: Vec<String>,
    pub screenshot: String,
    pub parent_name: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct WpThemesListTable {
    pub screen_id: String,
    pub screen_base: String,
    pub ajax: bool,
    pub search_terms: Vec<String>,
    pub features: Vec<String>,
    pub items: Vec<ThemeEntry>,
    pub total_items: i64,
    pub per_page: i64,
    pub total_pages: i64,
    pub paged: i64,
}

impl WpThemesListTable {
    /// Port of `WP_Themes_List_Table::__construct`.
    pub(crate) fn construct(screen_id: &str, screen_base: &str) -> Self {
        Self {
            screen_id: screen_id.to_owned(),
            screen_base: screen_base.to_owned(),
            ajax: true,
            paged: 1,
            per_page: 36,
            ..Self::default()
        }
    }

    /// Port of `WP_Themes_List_Table::ajax_user_can`.
    pub(crate) fn ajax_user_can(&self, can_switch_themes: bool) -> bool {
        can_switch_themes
    }

    /// Port of `WP_Themes_List_Table::get_columns`.
    pub(crate) fn get_columns(&self) -> PhpArray {
        PhpArray::new()
    }

    /// Port of `WP_Themes_List_Table::search_theme`.
    pub(crate) fn search_theme(&self, theme: &ThemeEntry) -> bool {
        for word in &self.features {
            if !theme.tags.iter().any(|t| t == word) {
                return false;
            }
        }
        for word in &self.search_terms {
            if theme.tags.iter().any(|t| t == word) {
                continue;
            }
            let w_low = word.to_ascii_lowercase();
            let mut matched = false;
            for header in [
                &theme.name,
                &theme.description,
                &theme.author,
                &theme.author_uri,
            ] {
                if strip_tags_simple(header)
                    .to_ascii_lowercase()
                    .contains(&w_low)
                {
                    matched = true;
                    break;
                }
            }
            if matched {
                continue;
            }
            if theme.stylesheet.to_ascii_lowercase().contains(&w_low) {
                continue;
            }
            if theme.template.to_ascii_lowercase().contains(&w_low) {
                continue;
            }
            return false;
        }
        true
    }

    /// Port of `WP_Themes_List_Table::prepare_items`.
    pub(crate) fn prepare_items(
        &mut self,
        all_themes: Vec<ThemeEntry>,
        active_stylesheet: &str,
        search_s: Option<&str>,
        features: Vec<String>,
        paged: i64,
    ) {
        self.search_terms.clear();
        if let Some(s) = search_s
            && !s.is_empty()
        {
            for part in s.to_ascii_lowercase().split(',') {
                let t = part.trim();
                if !t.is_empty() && !self.search_terms.iter().any(|x| x == t) {
                    self.search_terms.push(t.to_owned());
                }
            }
        }
        self.features = features;

        let mut filtered: Vec<ThemeEntry> = all_themes
            .into_iter()
            .filter(|th| th.stylesheet != active_stylesheet)
            .filter(|th| {
                if self.search_terms.is_empty() && self.features.is_empty() {
                    true
                } else {
                    self.search_theme(th)
                }
            })
            .collect();

        filtered.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        });

        let per_page: i64 = 36;
        let total_items = filtered.len() as i64;
        let total_pages = if total_items == 0 {
            0
        } else {
            (total_items + per_page - 1) / per_page
        };
        let eff_page = paged.max(1);
        let start = ((eff_page - 1) * per_page) as usize;
        self.items = filtered
            .into_iter()
            .skip(start)
            .take(per_page as usize)
            .collect();
        self.total_items = total_items;
        self.per_page = per_page;
        self.total_pages = total_pages;
        self.paged = eff_page;
    }

    /// Port of `WP_Themes_List_Table::no_items`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn no_items(
        &self,
        is_multisite: bool,
        can_install_themes: bool,
        can_manage_network_themes: bool,
        blog_id: i64,
        admin_url_base: &str,
        network_admin_url_base: &str,
        site_name: &str,
    ) -> String {
        if !self.search_terms.is_empty() || !self.features.is_empty() {
            return "No items found.".to_owned();
        }
        if is_multisite {
            if can_install_themes && can_manage_network_themes {
                return format!(
                    "You only have one theme enabled for this site right now. Visit the Network Admin to <a href=\"{network_admin_url_base}site-themes.php?id={blog_id}\">enable</a> or <a href=\"{network_admin_url_base}theme-install.php\">install</a> more themes."
                );
            } else if can_manage_network_themes {
                return format!(
                    "You only have one theme enabled for this site right now. Visit the Network Admin to <a href=\"{network_admin_url_base}site-themes.php?id={blog_id}\">enable</a> more themes."
                );
            }
        } else if can_install_themes {
            return format!(
                "You only have one theme installed right now. Live a little! You can choose from over 1,000 free themes in the WordPress Theme Directory at any time: just click on the <a href=\"{admin_url_base}theme-install.php\">Install Themes</a> tab above."
            );
        }
        format!(
            "Only the active theme is available to you. Contact the {site_name} administrator for information about accessing additional themes."
        )
    }

    /// Port of `WP_Themes_List_Table::tablenav`.
    pub(crate) fn tablenav(&self, which: &str, pagination_html: &str) -> String {
        if self.total_pages <= 1 {
            return String::new();
        }
        format!(
            "\t\t<div class=\"tablenav themes {which}\">\n\t\t\t{pagination_html}\t\t\t<span class=\"spinner\"></span>\n\t\t\t<br class=\"clear\" />\n\t\t</div>\n\t\t"
        )
    }

    /// Port of `WP_Themes_List_Table::display_rows`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn display_rows<C: EscapeContext + UrlContext + HookContext>(
        &self,
        ctx: &mut C,
        can_delete_themes: bool,
        is_multisite: bool,
        customize_url_base: &str,
        nonce_token: &str,
    ) -> String {
        let mut out = String::new();
        for theme in &self.items {
            let tmpl_enc = urlencode(&theme.template);
            let ss_enc = urlencode(&theme.stylesheet);
            let activate_link = format!(
                "themes.php?action=activate&amp;template={tmpl_enc}&amp;stylesheet={ss_enc}&amp;_wpnonce={nonce_token}"
            );
            let activate_aria =
                esc_attr_str(ctx, &format!("Activate &#8220;{}&#8221;", theme.name));
            let activate_action = format!(
                "<a href=\"{activate_link}\" class=\"activatelink\" aria-label=\"{activate_aria}\">Activate</a>"
            );

            let delete_action = if !is_multisite && can_delete_themes {
                let del_url = format!(
                    "themes.php?action=delete&amp;stylesheet={ss_enc}&amp;_wpnonce={nonce_token}"
                );
                let confirm_js = esc_js_str(
                    ctx,
                    &format!(
                        "You are about to delete this theme '{}'\n  'Cancel' to stop, 'OK' to delete.",
                        theme.name
                    ),
                );
                format!(
                    "<div class=\"delete-theme\"><a class=\"submitdelete deletion\" href=\"{del_url}\" onclick=\"return confirm( '{confirm_js}' );\">Delete</a></div>"
                )
            } else {
                String::new()
            };

            let img_html = if !theme.screenshot.is_empty() {
                let src = esc_url_str(ctx, &format!("{}?ver={}", theme.screenshot, theme.version));
                format!("\t\t\t\t\t<img src=\"{src}\" alt=\"\" />\n\t\t\t\t")
            } else {
                String::new()
            };

            let cust_url = format!("{customize_url_base}?theme={ss_enc}");
            let parent_html = if let Some(pname) = &theme.parent_name {
                format!(
                    " <p class=\"howto\">This <a href=\"https://developer.wordpress.org/themes/advanced-topics/child-themes/\">child theme</a> requires its parent theme, {pname}.</p>"
                )
            } else {
                String::new()
            };

            out.push_str(&format!(
                "\t\t\t<div class=\"available-theme\">\n\t\t\t\n\t\t\t<span class=\"screenshot hide-if-customize\">\n\t\t\t\t{img_html}\t\t\t</span>\n\t\t\t<a href=\"{cust_url}\" class=\"screenshot load-customize hide-if-no-customize\">\n\t\t\t\t{img_html}\t\t\t</a>\n\n\t\t\t<h3>{}</h3>\n\t\t\t<div class=\"theme-author\">\n\t\t\t\tBy {}\t\t\t</div>\n\t\t\t<div class=\"action-links\">\n\t\t\t\t<ul>\n\t\t\t\t\t\t\t\t\t\t\t<li>{activate_action}</li>\n\t\t\t\t\t\t\t\t\t\t<li class=\"hide-if-no-js\"><a href=\"#\" class=\"theme-detail\">Details</a></li>\n\t\t\t\t</ul>\n\t\t\t\t{delete_action}\n\t\t\t\t\t\t\t</div>\n\n\t\t\t<div class=\"themedetaildiv hide-if-js\">\n\t\t\t\t<p><strong>Version:</strong> {}</p>\n\t\t\t\t<p>{}</p>\n\t\t\t\t{parent_html}\t\t\t</div>\n\n\t\t\t</div>\n\t\t\t",
                theme.name,
                theme.author,
                theme.version,
                theme.description,
            ));
        }
        out
    }

    /// Port of `WP_Themes_List_Table::display_rows_or_placeholder`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn display_rows_or_placeholder<C: EscapeContext + UrlContext + HookContext>(
        &self,
        ctx: &mut C,
        is_multisite: bool,
        can_install_themes: bool,
        can_manage_network_themes: bool,
        can_delete_themes: bool,
        blog_id: i64,
        admin_url_base: &str,
        network_admin_url_base: &str,
        site_name: &str,
        customize_url_base: &str,
        nonce_token: &str,
    ) -> String {
        if !self.items.is_empty() {
            self.display_rows(
                ctx,
                can_delete_themes,
                is_multisite,
                customize_url_base,
                nonce_token,
            )
        } else {
            let no = self.no_items(
                is_multisite,
                can_install_themes,
                can_manage_network_themes,
                blog_id,
                admin_url_base,
                network_admin_url_base,
                site_name,
            );
            format!("<div class=\"no-items\">{no}</div>")
        }
    }

    /// Port of `WP_Themes_List_Table::display`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn display<C: EscapeContext + UrlContext + HookContext>(
        &self,
        ctx: &mut C,
        is_multisite: bool,
        can_install_themes: bool,
        can_manage_network_themes: bool,
        can_delete_themes: bool,
        blog_id: i64,
        admin_url_base: &str,
        network_admin_url_base: &str,
        site_name: &str,
        customize_url_base: &str,
        nonce_token: &str,
    ) -> String {
        let top = self.tablenav("top", "");
        let body = self.display_rows_or_placeholder(
            ctx,
            is_multisite,
            can_install_themes,
            can_manage_network_themes,
            can_delete_themes,
            blog_id,
            admin_url_base,
            network_admin_url_base,
            site_name,
            customize_url_base,
            nonce_token,
        );
        let bottom = self.tablenav("bottom", "");
        format!(
            "\t\t{top}\n\t\t<div id=\"availablethemes\">\n\t\t\t{body}\t\t</div>\n\n\t\t{bottom}\t\t"
        )
    }

    /// Port of `WP_Themes_List_Table::_js_vars`.
    pub(crate) fn js_vars<C: EscapeContext>(
        &self,
        ctx: &mut C,
        search_s: Option<&str>,
        extra_args: Option<&serde_json::Map<String, serde_json::Value>>,
    ) -> String {
        let search_string = search_s.map(|s| esc_attr_str(ctx, s)).unwrap_or_default();
        let total_pages = if self.total_pages != 0 {
            self.total_pages
        } else {
            1
        };
        let mut args = serde_json::Map::new();
        args.insert(
            "search".to_owned(),
            serde_json::Value::String(search_string),
        );
        args.insert(
            "features".to_owned(),
            serde_json::Value::Array(
                self.features
                    .iter()
                    .map(|f| serde_json::Value::String(f.clone()))
                    .collect(),
            ),
        );
        args.insert("paged".to_owned(), serde_json::Value::from(self.paged));
        args.insert(
            "total_pages".to_owned(),
            serde_json::Value::from(total_pages),
        );
        if let Some(extra) = extra_args {
            for (k, v) in extra {
                args.insert(k.clone(), v.clone());
            }
        }
        let theme_json = serde_json::to_string(&serde_json::Value::Object(args))
            .unwrap_or_else(|_| "{}".to_owned())
            .replace('<', "\\u003C")
            .replace('>', "\\u003E");

        let mut parent_args = serde_json::Map::new();
        parent_args.insert(
            "class".to_owned(),
            serde_json::Value::String("WP_Themes_List_Table".to_owned()),
        );
        let mut screen_obj = serde_json::Map::new();
        screen_obj.insert(
            "id".to_owned(),
            serde_json::Value::String(self.screen_id.clone()),
        );
        screen_obj.insert(
            "base".to_owned(),
            serde_json::Value::String(self.screen_base.clone()),
        );
        parent_args.insert("screen".to_owned(), serde_json::Value::Object(screen_obj));
        let parent_json = serde_json::to_string(&serde_json::Value::Object(parent_args))
            .unwrap_or_else(|_| "{}".to_owned())
            .replace('<', "\\u003C")
            .replace('>', "\\u003E");

        format!(
            "<script>var theme_list_args = {theme_json};</script>\n<script>list_args = {parent_json};</script>\n"
        )
    }
}

// ---------------------------------------------------------------------------
// 3. WP_Post_Comments_List_Table (4 methods)
// ---------------------------------------------------------------------------

/// Port of `WP_Post_Comments_List_Table::get_column_info`.
pub(crate) fn post_comments_get_column_info() -> PhpArray {
    let mut cols = PhpArray::new();
    cols.insert(
        Key::String(b"author".to_vec()),
        Value::String(b"Author".to_vec()),
    );
    cols.insert(
        Key::String(b"comment".to_vec()),
        Value::String(b"Comment".to_vec()),
    );

    let mut out = PhpArray::new();
    php_push(&mut out, Value::Array(cols));
    php_push(&mut out, Value::Array(PhpArray::new()));
    php_push(&mut out, Value::Array(PhpArray::new()));
    php_push(&mut out, Value::String(b"comment".to_vec()));
    out
}

/// Port of `WP_Post_Comments_List_Table::get_table_classes`.
pub(crate) fn post_comments_get_table_classes(parent_classes: &[&str]) -> PhpArray {
    let mut out = PhpArray::new();
    for c in parent_classes {
        php_push(&mut out, Value::String(c.as_bytes().to_vec()));
    }
    php_push(&mut out, Value::String(b"wp-list-table".to_vec()));
    php_push(&mut out, Value::String(b"comments-box".to_vec()));
    out
}

/// Port of `WP_Post_Comments_List_Table::get_per_page`.
pub(crate) fn post_comments_get_per_page() -> i64 {
    10
}

/// Port of `WP_Post_Comments_List_Table::display`.
pub(crate) fn post_comments_display(
    singular: &str,
    classes: &[&str],
    output_empty: bool,
    rows_html: &str,
) -> String {
    let cls_str = classes.join(" ");
    let data_attr = if !singular.is_empty() {
        format!(" data-wp-lists='list:{singular}'")
    } else {
        String::new()
    };
    let body = if output_empty { "" } else { rows_html };
    format!(
        "<table class=\"{cls_str}\" style=\"display:none;\">\n\t<tbody id=\"the-comment-list\"\n\t\t{data_attr}\t\t>\n\t\t{body}\t</tbody>\n</table>\n\t\t"
    )
}

// ---------------------------------------------------------------------------
// 4. WP_Links_List_Table::column_default (1) &
// 5-6. WP_Privacy_Data_{Export,Removal}_Requests_List_Table::get_primary_column_aria_label (2)
// ---------------------------------------------------------------------------

/// Port of `WP_Links_List_Table::column_default`.
pub(crate) fn links_list_table_column_default(_column_name: &str, _link_id: i64) -> String {
    // Fires `manage_link_custom_column` action; returns empty when no listeners.
    String::new()
}

/// Port of `WP_Privacy_Data_Export_Requests_List_Table::get_primary_column_aria_label`.
pub(crate) fn privacy_export_primary_column_aria_label(email: &str) -> String {
    email.to_owned()
}

/// Port of `WP_Privacy_Data_Removal_Requests_List_Table::get_primary_column_aria_label`.
pub(crate) fn privacy_removal_primary_column_aria_label(email: &str) -> String {
    email.to_owned()
}
