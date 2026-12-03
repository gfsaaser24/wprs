//! Ports of `wp-admin/includes/screen.php` (5), `wp-admin/includes/list-table.php` (2),
//! `wp-admin/includes/class-wp-list-table-compat.php` (3), remaining `WP_List_Table`
//! methods (`wp-admin/includes/class-wp-list-table.php`, 5), `wp-admin/includes/dashboard.php`
//! (12), and `wp-admin/includes/misc.php::wp_check_php_version` (1).

use std::collections::BTreeMap;

use wprs_formatting::escaping::{EscapeContext, esc_attr, esc_html};
use wprs_formatting::query_arg::add_query_arg;
use wprs_formatting::url::{UrlContext, esc_url};
use wprs_hooks::HookContext;
use wprs_php::{Key, PhpArray, Value};

use crate::admin::list_table::number as number_format_i18n;
use crate::admin::plugin_api::php_push;
use crate::admin::template_misc_api::{
    AdminTemplateMiscState, add_meta_box, convert_to_screen, get_submit_button,
};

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

fn checked_attr(checked: bool, current: bool) -> &'static str {
    if checked == current {
        " checked='checked'"
    } else {
        ""
    }
}

fn selected_attr(selected: &str, current: &str) -> &'static str {
    if selected == current {
        " selected='selected'"
    } else {
        ""
    }
}

// ---------------------------------------------------------------------------
// wp-admin/includes/screen.php (5 functions)
// ---------------------------------------------------------------------------

/// Minimal screen descriptor returned by `convert_to_screen` / `set_current_screen`.
#[derive(Debug, Clone, Default)]
pub(crate) struct ScreenRef {
    pub id: String,
    pub base: String,
    pub post_type: String,
}

fn to_screen_ref(hook_name: &str) -> ScreenRef {
    let (id, base) = convert_to_screen(hook_name);
    let post_type = if let Some(pt) = id.strip_prefix("edit-") {
        pt.to_owned()
    } else if matches!(id.as_str(), "post" | "page" | "attachment") {
        id.clone()
    } else {
        String::new()
    };
    ScreenRef {
        id,
        base,
        post_type,
    }
}

/// Stateful screen & dashboard environment for differential testing and admin helpers.
#[derive(Default)]
pub(crate) struct AdminScreenEnv {
    pub current_screen: Option<ScreenRef>,
    pub screen_options: BTreeMap<String, PhpArray>,
    pub column_headers_cache: BTreeMap<String, PhpArray>,
    pub registered_column_filters: BTreeMap<String, PhpArray>,
    pub tm_state: AdminTemplateMiscState,
    pub hidden_meta_boxes: BTreeMap<String, Vec<String>>,
    pub hidden_columns: BTreeMap<String, Vec<String>>,
    pub dashboard_control_callbacks: BTreeMap<String, String>,
}

impl AdminScreenEnv {
    /// Port of `wp-admin/includes/screen.php::get_current_screen`.
    pub(crate) fn get_current_screen(&self) -> Option<&ScreenRef> {
        self.current_screen.as_ref()
    }

    /// Port of `wp-admin/includes/screen.php::set_current_screen`.
    pub(crate) fn set_current_screen(&mut self, hook_name: &str) -> &ScreenRef {
        let scr = to_screen_ref(hook_name);
        self.tm_state.current_screen_id = Some(scr.id.clone());
        self.current_screen = Some(scr);
        self.current_screen.as_ref().expect("just set")
    }

    /// Port of `wp-admin/includes/screen.php::add_screen_option`.
    pub(crate) fn add_screen_option(&mut self, option: &str, args: Value) {
        let Some(scr) = &self.current_screen else {
            return;
        };
        let entry = self.screen_options.entry(scr.id.clone()).or_default();
        entry.insert(Key::String(option.as_bytes().to_vec()), args);
    }

    /// Port of `wp-admin/includes/screen.php::get_column_headers`.
    pub(crate) fn get_column_headers(&mut self, screen: &str) -> PhpArray {
        let scr = to_screen_ref(screen);
        if let Some(cached) = self.column_headers_cache.get(&scr.id) {
            return cached.clone();
        }
        let cols = self
            .registered_column_filters
            .get(&scr.id)
            .cloned()
            .unwrap_or_default();
        self.column_headers_cache.insert(scr.id, cols.clone());
        cols
    }

    /// Port of `wp-admin/includes/screen.php::meta_box_prefs`.
    pub(crate) fn meta_box_prefs<C: EscapeContext>(&self, ctx: &mut C, screen: &str) -> String {
        let scr = to_screen_ref(screen);
        let Some(Value::Array(screen_boxes)) = self
            .tm_state
            .wp_meta_boxes
            .get(&Key::String(scr.id.as_bytes().to_vec()))
        else {
            return String::new();
        };
        if screen_boxes.is_empty() {
            return String::new();
        }

        let hidden = self
            .hidden_meta_boxes
            .get(&scr.id)
            .cloned()
            .unwrap_or_else(|| {
                if scr.base == "post" {
                    if matches!(scr.post_type.as_str(), "post" | "page" | "attachment") {
                        vec![
                            "slugdiv".to_owned(),
                            "trackbacksdiv".to_owned(),
                            "postcustom".to_owned(),
                            "postexcerpt".to_owned(),
                            "commentstatusdiv".to_owned(),
                            "commentsdiv".to_owned(),
                            "authordiv".to_owned(),
                            "revisionsdiv".to_owned(),
                        ]
                    } else {
                        vec!["slugdiv".to_owned()]
                    }
                } else {
                    Vec::new()
                }
            });

        let mut out = String::new();
        for (_ctx_key, ctx_val) in screen_boxes.iter() {
            let Value::Array(priorities) = ctx_val else {
                continue;
            };
            for prio in ["high", "core", "default", "low"] {
                let Some(Value::Array(boxes)) =
                    priorities.get(&Key::String(prio.as_bytes().to_vec()))
                else {
                    continue;
                };
                for (_box_key, box_val) in boxes.iter() {
                    let Value::Array(box_arr) = box_val else {
                        continue;
                    };
                    let title = box_arr
                        .get(&Key::String(b"title".to_vec()))
                        .map(php_string)
                        .unwrap_or_default();
                    if title.is_empty() {
                        continue;
                    }
                    let id = box_arr
                        .get(&Key::String(b"id".to_vec()))
                        .map(php_string)
                        .unwrap_or_default();
                    if id == "submitdiv" || id == "linksubmitdiv" {
                        continue;
                    }
                    let mut widget_title = title;
                    if let Some(Value::Array(args)) = box_arr.get(&Key::String(b"args".to_vec()))
                        && let Some(basename) =
                            args.get(&Key::String(b"__widget_basename".to_vec()))
                        && !matches!(basename, Value::Null)
                    {
                        widget_title = php_string(basename);
                    }
                    let is_hidden = hidden.iter().any(|h| h == &id);
                    let id_esc = esc_attr_str(ctx, &id);
                    let chk = checked_attr(is_hidden, false);
                    out.push_str(&format!(
                        "<label for=\"{id_esc}-hide\"><input class=\"hide-postbox-tog\" name=\"{id_esc}-hide\" type=\"checkbox\" id=\"{id_esc}-hide\" value=\"{id_esc}\" {chk} />{widget_title}</label>"
                    ));
                }
            }
        }
        out
    }

    /// Port of `wp-admin/includes/list-table.php::register_column_headers`.
    pub(crate) fn register_column_headers(&mut self, screen: &str, columns: PhpArray) {
        let compat = WpListTableCompat::construct(screen, columns, self);
        let _ = compat;
    }
}

// ---------------------------------------------------------------------------
// wp-admin/includes/list-table.php (2 functions) &
// wp-admin/includes/class-wp-list-table-compat.php (3 methods)
// ---------------------------------------------------------------------------

/// Core list table registry matching `_get_list_table()`.
pub(crate) const CORE_LIST_TABLES: &[(&str, &[&str])] = &[
    ("WP_Posts_List_Table", &["posts"]),
    ("WP_Media_List_Table", &["media"]),
    ("WP_Terms_List_Table", &["terms"]),
    ("WP_Users_List_Table", &["users"]),
    ("WP_Comments_List_Table", &["comments"]),
    (
        "WP_Post_Comments_List_Table",
        &["comments", "post-comments"],
    ),
    ("WP_Links_List_Table", &["links"]),
    ("WP_Plugin_Install_List_Table", &["plugin-install"]),
    ("WP_Themes_List_Table", &["themes"]),
    ("WP_Theme_Install_List_Table", &["themes", "theme-install"]),
    ("WP_Plugins_List_Table", &["plugins"]),
    (
        "WP_Application_Passwords_List_Table",
        &["application-passwords"],
    ),
    ("WP_MS_Sites_List_Table", &["ms-sites"]),
    ("WP_MS_Users_List_Table", &["ms-users"]),
    ("WP_MS_Themes_List_Table", &["ms-themes"]),
    (
        "WP_Privacy_Data_Export_Requests_List_Table",
        &["privacy-data-export-requests"],
    ),
    (
        "WP_Privacy_Data_Removal_Requests_List_Table",
        &["privacy-data-removal-requests"],
    ),
];

/// Port of `wp-admin/includes/list-table.php::_get_list_table`.
/// Returns `Some((class_name, screen_id))` when the class is a known core list table,
/// or `None` (`false` in PHP) otherwise.
pub(crate) fn get_list_table(
    class_name: &str,
    screen_arg: Option<&str>,
    hook_suffix_set: bool,
    current_screen: Option<&ScreenRef>,
) -> Option<(String, Option<String>)> {
    if !CORE_LIST_TABLES.iter().any(|(name, _)| *name == class_name) {
        return None;
    }
    let screen_id = if let Some(s) = screen_arg {
        Some(to_screen_ref(s).id)
    } else if hook_suffix_set {
        current_screen.map(|s| s.id.clone())
    } else {
        None
    };
    Some((class_name.to_owned(), screen_id))
}

/// Port of `wp-admin/includes/class-wp-list-table-compat.php::_WP_List_Table_Compat`.
pub(crate) struct WpListTableCompat {
    pub screen: ScreenRef,
    pub columns: PhpArray,
}

impl WpListTableCompat {
    /// Port of `_WP_List_Table_Compat::__construct`.
    pub(crate) fn construct(screen: &str, columns: PhpArray, env: &mut AdminScreenEnv) -> Self {
        let scr = to_screen_ref(screen);
        if !columns.is_empty() {
            env.registered_column_filters
                .insert(scr.id.clone(), columns.clone());
            env.column_headers_cache.remove(&scr.id);
        }
        Self {
            screen: scr,
            columns,
        }
    }

    /// Port of `_WP_List_Table_Compat::get_columns`.
    pub(crate) fn get_columns(&self) -> PhpArray {
        self.columns.clone()
    }

    /// Port of `_WP_List_Table_Compat::get_column_info`.
    pub(crate) fn get_column_info(&self, env: &mut AdminScreenEnv) -> PhpArray {
        let columns = env.get_column_headers(&self.screen.id);
        let hidden_vec = env
            .hidden_columns
            .get(&self.screen.id)
            .cloned()
            .unwrap_or_default();
        let mut hidden = PhpArray::new();
        for h in hidden_vec {
            php_push(&mut hidden, Value::String(h.into_bytes()));
        }
        let sortable = PhpArray::new();

        // Default primary column name: first non-cb column.
        let mut primary = String::new();
        for (k, _) in columns.iter() {
            let ks = match k {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(n) => n.to_string(),
            };
            if ks != "cb" {
                primary = ks;
                break;
            }
        }

        let mut out = PhpArray::new();
        php_push(&mut out, Value::Array(columns));
        php_push(&mut out, Value::Array(hidden));
        php_push(&mut out, Value::Array(sortable));
        php_push(&mut out, Value::String(primary.into_bytes()));
        out
    }
}

// ---------------------------------------------------------------------------
// Remaining WP_List_Table methods (5)
// ---------------------------------------------------------------------------

/// Port of `WP_List_Table::ajax_user_can`.
pub(crate) fn wp_list_table_ajax_user_can() -> &'static str {
    "function WP_List_Table::ajax_user_can() must be overridden in a subclass."
}

/// Port of `WP_List_Table::prepare_items`.
pub(crate) fn wp_list_table_prepare_items() -> &'static str {
    "function WP_List_Table::prepare_items() must be overridden in a subclass."
}

/// Port of `WP_List_Table::get_columns`.
pub(crate) fn wp_list_table_get_columns() -> &'static str {
    "function WP_List_Table::get_columns() must be overridden in a subclass."
}

const EN_MONTHS: [&str; 12] = [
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

/// Port of `WP_List_Table::months_dropdown`.
pub(crate) fn wp_list_table_months_dropdown<C: EscapeContext>(
    ctx: &mut C,
    months: &[(i64, i64)],
    selected_month: i64,
    filter_by_date_label: &str,
    disabled: bool,
) -> String {
    if disabled {
        return String::new();
    }
    if months.is_empty() || (months.len() == 1 && months[0].1 == 0) {
        return String::new();
    }

    let sel_str = selected_month.to_string();
    let mut out = format!(
        "\t\t<label for=\"filter-by-date\" class=\"screen-reader-text\">{filter_by_date_label}</label>\n\t\t<select name=\"m\" id=\"filter-by-date\">\n\t\t\t<option{} value=\"0\">All dates</option>\n\t\t",
        selected_attr(&sel_str, "0"),
    );

    for &(year, month) in months {
        if year == 0 {
            continue;
        }
        let month_padded = format!("{month:02}");
        let ym = format!("{year}{month_padded}");
        let month_name = if (1..=12).contains(&month) {
            EN_MONTHS[(month - 1) as usize]
        } else {
            ""
        };
        let label = format!("{month_name} {year}");
        out.push_str(&format!(
            "<option {} value='{}'>{}</option>\n",
            selected_attr(&sel_str, &ym),
            esc_attr_str(ctx, &ym),
            esc_html_str(ctx, &label),
        ));
    }

    out.push_str("\t\t</select>\n\t\t");
    out
}

/// Port of `WP_List_Table::ajax_response`.
pub(crate) fn wp_list_table_ajax_response(
    rows: &str,
    total_items: Option<i64>,
    total_pages: Option<i64>,
) -> String {
    let mut map = serde_json::Map::new();
    map.insert(
        "rows".to_owned(),
        serde_json::Value::String(rows.to_owned()),
    );
    if let Some(ti) = total_items {
        let formatted = number_format_i18n(ti);
        let label = if ti == 1 {
            format!("{formatted} item")
        } else {
            format!("{formatted} items")
        };
        map.insert(
            "total_items_i18n".to_owned(),
            serde_json::Value::String(label),
        );
    }
    if let Some(tp) = total_pages {
        map.insert("total_pages".to_owned(), serde_json::Value::from(tp));
        map.insert(
            "total_pages_i18n".to_owned(),
            serde_json::Value::String(number_format_i18n(tp)),
        );
    }
    serde_json::to_string(&serde_json::Value::Object(map))
        .unwrap_or_else(|_| "{}".to_owned())
        .replace('/', "\\/")
}

// ---------------------------------------------------------------------------
// wp-admin/includes/dashboard.php (12 functions) &
// wp-admin/includes/misc.php::wp_check_php_version (1 function)
// ---------------------------------------------------------------------------

/// Port of `wp-admin/includes/dashboard.php::wp_add_dashboard_widget`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn wp_add_dashboard_widget<C: UrlContext + HookContext>(
    ctx: &mut C,
    env: &mut AdminScreenEnv,
    widget_id: &str,
    widget_name: &str,
    callback: &str,
    control_callback: Option<&str>,
    callback_args: Option<PhpArray>,
    context: &str,
    priority: &str,
    can_edit_dashboard: bool,
    get_edit: Option<&str>,
    current_url: &str,
) {
    let screen_id = env
        .current_screen
        .as_ref()
        .map(|s| s.id.clone())
        .unwrap_or_default();

    let mut private_args = PhpArray::new();
    private_args.insert(
        Key::String(b"__widget_basename".to_vec()),
        Value::String(widget_name.as_bytes().to_vec()),
    );

    let merged_args = match callback_args {
        None => Value::Array(private_args),
        Some(mut a) => {
            for (k, v) in private_args.iter() {
                a.insert(k.clone(), v.clone());
            }
            Value::Array(a)
        }
    };

    let mut title = widget_name.to_owned();
    let mut cb = callback.to_owned();

    if let Some(ctrl_cb) = control_callback
        && !ctrl_cb.is_empty()
        && can_edit_dashboard
    {
        env.dashboard_control_callbacks
            .insert(widget_id.to_owned(), ctrl_cb.to_owned());
        if get_edit == Some(widget_id) {
            let new_url_bytes = add_query_arg(
                ctx,
                &[(b"edit".to_vec(), Value::Bool(false))],
                current_url.as_bytes(),
            )
            .unwrap_or_else(|_| current_url.as_bytes().to_vec());
            let new_url_str = String::from_utf8_lossy(&new_url_bytes);
            let url = new_url_str.split('#').next().unwrap_or("");
            title.push_str(&format!(
                " <span class=\"postbox-title-action\"><a href=\"{}\">Cancel</a></span>",
                esc_url_str(ctx, url)
            ));
            cb = "_wp_dashboard_control_callback".to_owned();
        } else {
            let new_url_bytes = add_query_arg(
                ctx,
                &[(
                    b"edit".to_vec(),
                    Value::String(widget_id.as_bytes().to_vec()),
                )],
                current_url.as_bytes(),
            )
            .unwrap_or_else(|_| current_url.as_bytes().to_vec());
            let new_url_str = String::from_utf8_lossy(&new_url_bytes);
            let url = new_url_str.split('#').next().unwrap_or("");
            let full = format!("{url}#{widget_id}");
            title.push_str(&format!(
                " <span class=\"postbox-title-action\"><a href=\"{}\" class=\"edit-box open-box\">Configure</a></span>",
                esc_url_str(ctx, &full)
            ));
        }
    }

    let mut eff_context = context;
    if matches!(widget_id, "dashboard_quick_press" | "dashboard_primary") {
        eff_context = "side";
    }
    let mut eff_priority = priority;
    if matches!(widget_id, "dashboard_browser_nag" | "dashboard_php_nag") {
        eff_priority = "high";
    }
    if eff_context.is_empty() {
        eff_context = "normal";
    }
    if eff_priority.is_empty() {
        eff_priority = "core";
    }

    add_meta_box(
        &mut env.tm_state,
        widget_id,
        &title,
        &cb,
        &Value::String(screen_id.into_bytes()),
        eff_context,
        eff_priority,
        merged_args,
    );
}

/// Port of `wp-admin/includes/dashboard.php::wp_dashboard_trigger_widget_control`.
/// Returns the invoked `(control_callback, widget_id)` pair when registered.
pub(crate) fn wp_dashboard_trigger_widget_control(
    env: &AdminScreenEnv,
    widget_control_id: Option<&str>,
) -> Option<(String, String)> {
    let id = widget_control_id.filter(|s| !s.is_empty())?;
    let cb = env.dashboard_control_callbacks.get(id)?;
    Some((cb.clone(), id.to_owned()))
}

/// Port of `wp-admin/includes/dashboard.php::_wp_dashboard_control_callback`.
pub(crate) fn wp_dashboard_control_callback<C: EscapeContext>(
    ctx: &mut C,
    widget_id: &str,
    control_output: &str,
    nonce_html: &str,
) -> String {
    let id_esc = esc_attr_str(ctx, widget_id);
    let submit = get_submit_button(
        ctx,
        "Save Changes",
        &Value::String(b"primary".to_vec()),
        "submit",
        true,
        &Value::String(Vec::new()),
    );
    format!(
        "<form method=\"post\" class=\"dashboard-widget-control-form wp-clearfix\">{control_output}{nonce_html}<input type=\"hidden\" name=\"widget_id\" value=\"{id_esc}\" />{submit}</form>"
    )
}

/// Port of `wp-admin/includes/dashboard.php::wp_dashboard`.
pub(crate) fn wp_dashboard(
    columns: i64,
    normal_html: &str,
    side_html: &str,
    col3_html: &str,
    col4_html: &str,
    closed_nonce_html: &str,
    order_nonce_html: &str,
) -> String {
    let abs_cols = columns.unsigned_abs();
    let columns_css = if abs_cols > 0 {
        format!(" columns-{abs_cols}")
    } else {
        String::new()
    };
    format!(
        "<div id=\"dashboard-widgets\" class=\"metabox-holder{columns_css}\">\n\t<div id=\"postbox-container-1\" class=\"postbox-container\">\n\t<div id=\"normal-sortables\" class=\"meta-box-sortables\">{normal_html}</div>\t</div>\n\t<div id=\"postbox-container-2\" class=\"postbox-container\">\n\t<div id=\"side-sortables\" class=\"meta-box-sortables\">{side_html}</div>\t</div>\n\t<div id=\"postbox-container-3\" class=\"postbox-container\">\n\t<div id=\"column3-sortables\" class=\"meta-box-sortables\">{col3_html}</div>\t</div>\n\t<div id=\"postbox-container-4\" class=\"postbox-container\">\n\t<div id=\"column4-sortables\" class=\"meta-box-sortables\">{col4_html}</div>\t</div>\n</div>\n\n\t{closed_nonce_html}{order_nonce_html}"
    )
}

/// Port of `wp-admin/includes/dashboard.php::wp_dashboard_empty`.
pub(crate) fn wp_dashboard_empty() {}

/// Port of `wp-admin/includes/dashboard.php::wp_print_community_events_markup`.
pub(crate) fn wp_print_community_events_markup<C: EscapeContext + UrlContext + HookContext>(
    ctx: &mut C,
    admin_ajax_url: &str,
) -> String {
    let notice = "<div class=\"notice notice-error community-events-errors inline hide-if-js\"><p class=\"hide-if-js\">This widget requires JavaScript.</p><p class=\"community-events-error-occurred\" aria-hidden=\"true\">An error occurred. Please try again.</p><p class=\"community-events-could-not-locate\" aria-hidden=\"true\"></p></div>";
    let ajax_esc = esc_url_str(ctx, admin_ajax_url);
    let submit = get_submit_button(
        ctx,
        "Submit",
        &Value::String(b"secondary".to_vec()),
        "community-events-submit",
        false,
        &Value::String(Vec::new()),
    );
    format!(
        "{notice}\t<div id=\"community-events\" class=\"community-events\" aria-hidden=\"true\">\n\t\t<div class=\"activity-block\">\n\t\t\t<p>\n\t\t\t\t<span id=\"community-events-location-message\"></span>\n\n\t\t\t\t<button class=\"button-link community-events-toggle-location\" aria-expanded=\"false\">\n\t\t\t\t\t<span class=\"dashicons dashicons-location\" aria-hidden=\"true\"></span>\n\t\t\t\t\t<span class=\"community-events-location-edit\">Select location</span>\n\t\t\t\t</button>\n\t\t\t</p>\n\n\t\t\t<form class=\"community-events-form\" aria-hidden=\"true\" action=\"{ajax_esc}\" method=\"post\">\n\t\t\t\t<label for=\"community-events-location\">\n\t\t\t\t\tCity:\t\t\t\t</label>\n\t\t\t\t\t\t\t\t<input id=\"community-events-location\" class=\"regular-text\" type=\"text\" name=\"community-events-location\" placeholder=\"Cincinnati\" />\n\n\t\t\t\t{submit}\n\t\t\t\t<button class=\"community-events-cancel button-link\" type=\"button\" aria-expanded=\"false\">\n\t\t\t\t\tCancel\t\t\t\t</button>\n\n\t\t\t\t<span class=\"spinner\"></span>\n\t\t\t</form>\n\t\t</div>\n\n\t\t<ul class=\"community-events-results activity-block last\"></ul>\n\t</div>\n\n\t"
    )
}

/// Port of `wp-admin/includes/dashboard.php::wp_print_community_events_templates`.
pub(crate) fn wp_print_community_events_templates() -> &'static str {
    concat!(
        "\n\t<script id=\"tmpl-community-events-attend-event-near\" type=\"text/template\">\n\t\t",
        "Attend an upcoming event near <strong>{{ data.location.description }}</strong>.",
        "\t</script>\n\n\t<script id=\"tmpl-community-events-could-not-locate\" type=\"text/template\">\n\t\t",
        "<em>{{data.unknownCity}}</em> could not be located. Please try another nearby city. For example: Kansas City; Springfield; Portland.",
        "\t</script>\n\n\t<script id=\"tmpl-community-events-event-list\" type=\"text/template\">\n\t\t<# _.each( data.events, function( event ) { #>\n\t\t\t<li class=\"event event-{{ event.type }} wp-clearfix\">\n\t\t\t\t<div class=\"event-info\">\n\t\t\t\t\t<div class=\"dashicons event-icon\" aria-hidden=\"true\"></div>\n\t\t\t\t\t<div class=\"event-info-inner\">\n\t\t\t\t\t\t<a class=\"event-title\" href=\"{{ event.url }}\">{{ event.title }}</a>\n\t\t\t\t\t\t<# if ( event.type ) {\n\t\t\t\t\t\t\tconst titleCaseEventType = event.type.replace(\n\t\t\t\t\t\t\t\t/\\w\\S*/g,\n\t\t\t\t\t\t\t\tfunction ( type ) { return type.charAt(0).toUpperCase() + type.substr(1).toLowerCase(); }\n\t\t\t\t\t\t\t);\n\t\t\t\t\t\t#>\n\t\t\t\t\t\t\t{{ 'wordcamp' === event.type ? 'WordCamp' : titleCaseEventType }}\n\t\t\t\t\t\t\t<span class=\"ce-separator\" aria-hidden=\"true\"></span>\n\t\t\t\t\t\t<# } #>\n\t\t\t\t\t\t<span class=\"event-city\">{{ event.location.location }}</span>\n\t\t\t\t\t</div>\n\t\t\t\t</div>\n\n\t\t\t\t<div class=\"event-date-time\">\n\t\t\t\t\t<span class=\"event-date\">{{ event.user_formatted_date }}</span>\n\t\t\t\t\t<# if ( 'meetup' === event.type ) { #>\n\t\t\t\t\t\t<span class=\"event-time\">\n\t\t\t\t\t\t\t{{ event.user_formatted_time }} {{ event.timeZoneAbbreviation }}\n\t\t\t\t\t\t</span>\n\t\t\t\t\t<# } #>\n\t\t\t\t</div>\n\t\t\t</li>\n\t\t<# } ) #>\n\n\t\t<# if ( data.events.length <= 2 ) { #>\n\t\t\t<li class=\"event-none\">\n\t\t\t\t",
        "Want more events? <a href=\"https://make.wordpress.org/community/organize-event-landing-page/\">Help organize the next one</a>!",
        "\t\t\t</li>\n\t\t<# } #>\n\n\t</script>\n\n\t<script id=\"tmpl-community-events-no-upcoming-events\" type=\"text/template\">\n\t\t<li class=\"event-none\">\n\t\t\t<# if ( data.location.description ) { #>\n\t\t\t\t",
        "There are no events scheduled near {{ data.location.description }} at the moment. Would you like to <a href=\"https://make.wordpress.org/community/handbook/meetup-organizer/welcome/\">organize a WordPress event</a>?",
        "\n\t\t\t<# } else { #>\n\t\t\t\t",
        "There are no events scheduled near you at the moment. Would you like to <a href=\"https://make.wordpress.org/community/handbook/meetup-organizer/welcome/\">organize a WordPress event</a>?",
        "\t\t\t<# } #>\n\t\t</li>\n\t</script>\n\t",
    )
}

/// Port of `wp-admin/includes/dashboard.php::wp_check_browser_version` (from site transient cache;
/// never contacts wordpress.org).
pub(crate) fn wp_check_browser_version(
    user_agent: Option<&str>,
    cached_response: Option<&PhpArray>,
) -> Value {
    let Some(ua) = user_agent.filter(|s| !s.is_empty()) else {
        return Value::Bool(false);
    };
    let _ = ua;
    match cached_response {
        Some(arr) => Value::Array(arr.clone()),
        None => Value::Bool(false),
    }
}

/// Port of `wp-admin/includes/dashboard.php::dashboard_browser_nag_class`.
pub(crate) fn dashboard_browser_nag_class(
    classes: &PhpArray,
    browser_response: &Value,
) -> PhpArray {
    let mut out = classes.clone();
    if let Value::Array(resp) = browser_response
        && resp
            .get(&Key::String(b"insecure".to_vec()))
            .is_some_and(Value::to_bool)
    {
        php_push(&mut out, Value::String(b"browser-insecure".to_vec()));
    }
    out
}

/// Port of `wp-admin/includes/dashboard.php::wp_dashboard_browser_nag`.
pub(crate) fn wp_dashboard_browser_nag<C: EscapeContext + UrlContext + HookContext>(
    ctx: &mut C,
    browser_response: &Value,
    is_ie: bool,
    is_ssl: bool,
    user_locale: &str,
) -> String {
    let Value::Array(resp) = browser_response else {
        return String::new();
    };
    if resp.is_empty() {
        return String::new();
    }

    let get_str = |k: &[u8]| {
        resp.get(&Key::String(k.to_vec()))
            .map(php_string)
            .unwrap_or_default()
    };
    let insecure = resp
        .get(&Key::String(b"insecure".to_vec()))
        .is_some_and(Value::to_bool);
    let update_url = get_str(b"update_url");
    let name = get_str(b"name");
    let img_src_plain = get_str(b"img_src");
    let img_src_ssl = get_str(b"img_src_ssl");

    let msg = if is_ie {
        "Internet Explorer does not give you the best WordPress experience. Switch to Microsoft Edge, or another more modern browser to get the most from your site.".to_owned()
    } else if insecure {
        let link = format!(
            "<a href=\"{}\">{}</a>",
            esc_url_str(ctx, &update_url),
            esc_html_str(ctx, &name)
        );
        format!(
            "It looks like you're using an insecure version of {link}. Using an outdated browser makes your computer unsafe. For the best WordPress experience, please update your browser."
        )
    } else {
        let link = format!(
            "<a href=\"{}\">{}</a>",
            esc_url_str(ctx, &update_url),
            esc_html_str(ctx, &name)
        );
        format!(
            "It looks like you're using an old version of {link}. For the best WordPress experience, please update your browser."
        )
    };

    let mut notice = String::new();
    let mut browser_nag_class = "";
    if !img_src_plain.is_empty() {
        let img = if is_ssl && !img_src_ssl.is_empty() {
            &img_src_ssl
        } else {
            &img_src_plain
        };
        notice.push_str(&format!(
            "<div class=\"alignright browser-icon\"><img src=\"{}\" alt=\"\" /></div>",
            esc_url_str(ctx, img)
        ));
        browser_nag_class = " has-browser-icon";
    }
    notice.push_str(&format!(
        "<p class='browser-update-nag{browser_nag_class}'>{msg}</p>"
    ));

    let browsehappy = if user_locale != "en_US" && !user_locale.is_empty() {
        let b = add_query_arg(
            ctx,
            &[(
                b"locale".to_vec(),
                Value::String(user_locale.as_bytes().to_vec()),
            )],
            b"https://browsehappy.com/",
        )
        .unwrap_or_else(|_| b"https://browsehappy.com/".to_vec());
        String::from_utf8_lossy(&b).into_owned()
    } else {
        "https://browsehappy.com/".to_owned()
    };

    let msg_browsehappy = if is_ie {
        format!(
            "Learn how to <a href=\"{}\" class=\"update-browser-link\">browse happy</a>",
            esc_url_str(ctx, &browsehappy)
        )
    } else {
        format!(
            "<a href=\"{}\" class=\"update-browser-link\">Update {}</a> or learn how to <a href=\"{}\" class=\"browse-happy-link\">browse happy</a>",
            esc_attr_str(ctx, &update_url),
            esc_html_str(ctx, &name),
            esc_url_str(ctx, &browsehappy)
        )
    };

    notice.push_str(&format!("<p>{msg_browsehappy}</p>"));
    notice.push_str(
        "<p class=\"hide-if-no-js\"><a href=\"\" class=\"dismiss\" aria-label=\"Dismiss the browser warning panel\">Dismiss</a></p>",
    );
    notice.push_str("<div class=\"clear\"></div>");
    notice
}

fn php_version_is_lower_than_8_0(version: &str) -> bool {
    let major: u32 = version
        .split('.')
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(8);
    major < 8
}

/// Port of `wp-admin/includes/misc.php::wp_check_php_version` (from site transient cache;
/// never contacts wordpress.org).
pub(crate) fn wp_check_php_version(
    cached_response: Option<&PhpArray>,
    acceptable_override: Option<bool>,
    php_version: &str,
) -> Value {
    let Some(arr) = cached_response else {
        return Value::Bool(false);
    };
    let mut out = arr.clone();
    if let Some(v) = out.get(&Key::String(b"is_acceptable".to_vec()))
        && v.to_bool()
    {
        let accepted = acceptable_override.unwrap_or(true);
        out.insert(
            Key::String(b"is_acceptable".to_vec()),
            Value::Bool(accepted),
        );
    }
    let lower = php_version_is_lower_than_8_0(php_version);
    out.insert(
        Key::String(b"is_lower_than_future_minimum".to_vec()),
        Value::Bool(lower),
    );
    if lower {
        out.insert(Key::String(b"is_acceptable".to_vec()), Value::Bool(false));
    }
    Value::Array(out)
}

/// Port of `wp-admin/includes/dashboard.php::dashboard_php_nag_class`.
pub(crate) fn dashboard_php_nag_class(classes: &PhpArray, php_response: &Value) -> PhpArray {
    let mut out = classes.clone();
    let Value::Array(resp) = php_response else {
        return out;
    };
    if resp.is_empty() {
        return out;
    }
    let is_secure_present = resp.get(&Key::String(b"is_secure".to_vec()));
    let is_lower = resp
        .get(&Key::String(b"is_lower_than_future_minimum".to_vec()))
        .is_some_and(Value::to_bool);
    if let Some(sec) = is_secure_present
        && !sec.to_bool()
    {
        php_push(&mut out, Value::String(b"php-no-security-updates".to_vec()));
    } else if is_lower {
        php_push(
            &mut out,
            Value::String(b"php-version-lower-than-future-minimum".to_vec()),
        );
    }
    out
}

/// Port of `wp-admin/includes/dashboard.php::wp_dashboard_php_nag`.
pub(crate) fn wp_dashboard_php_nag<C: UrlContext + HookContext>(
    ctx: &mut C,
    php_response: &Value,
    php_version: &str,
) -> String {
    let Value::Array(resp) = php_response else {
        return String::new();
    };
    if resp.is_empty() {
        return String::new();
    }

    let is_secure_present = resp.get(&Key::String(b"is_secure".to_vec()));
    let is_lower = resp
        .get(&Key::String(b"is_lower_than_future_minimum".to_vec()))
        .is_some_and(Value::to_bool);

    let message = if let Some(sec) = is_secure_present
        && !sec.to_bool()
    {
        if is_lower {
            format!(
                "Your site is running on an outdated version of PHP ({php_version}), which does not receive security updates and soon will not be supported by WordPress. Ensure that PHP is updated on your server as soon as possible. Otherwise you will not be able to upgrade WordPress."
            )
        } else {
            format!(
                "Your site is running on an outdated version of PHP ({php_version}), which does not receive security updates. It should be updated."
            )
        }
    } else if is_lower {
        format!(
            "Your site is running on an outdated version of PHP ({php_version}), which soon will not be supported by WordPress. Ensure that PHP is updated on your server as soon as possible. Otherwise you will not be able to upgrade WordPress."
        )
    } else {
        format!(
            "Your site is running on an outdated version of PHP ({php_version}), which should be updated."
        )
    };

    let rec_ver = resp
        .get(&Key::String(b"recommended_version".to_vec()))
        .map(php_string)
        .unwrap_or_default();
    let rec_part = if !rec_ver.is_empty() {
        format!("The minimum recommended version of PHP is {rec_ver}.")
    } else {
        String::new()
    };

    let update_url = esc_url_str(ctx, "https://wordpress.org/support/update-php/");

    format!(
        "\t<p class=\"bigger-bolder-text\">{message}</p>\n\n\t<p>What is PHP and how does it affect my site?</p>\n\t<p>\n\t\tPHP is one of the programming languages used to build WordPress. Newer versions of PHP receive regular security updates and may increase your site&#8217;s performance.\t\t{rec_part}\t</p>\n\n\t<p class=\"button-container\">\n\t\t<a class=\"button button-primary\" href=\"{update_url}\" target=\"_blank\">Learn more about updating PHP<span class=\"screen-reader-text\"> (opens in a new tab)</span><span aria-hidden=\"true\" class=\"dashicons dashicons-external\"></span></a>\t</p>\n\t"
    )
}
