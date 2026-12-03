//! Port of WordPress Customizer controls, sections, and panel helpers:
//! - `WP_Customize_Date_Time_Control` (`wp-includes/customize/class-wp-customize-date-time-control.php`)
//! - `WP_Customize_Sidebar_Section` (`wp-includes/customize/class-wp-customize-sidebar-section.php`)
//! - `WP_Customize_Nav_Menu_Location_Control` (`wp-includes/customize/class-wp-customize-nav-menu-location-control.php`)
//! - `WP_Customize_New_Menu_Control` (`wp-includes/customize/class-wp-customize-new-menu-control.php`)
//! - `WP_Sidebar_Block_Editor_Control` (`wp-includes/customize/class-wp-sidebar-block-editor-control.php`)
//! - `WP_Widget_Area_Customize_Control` (`wp-includes/customize/class-wp-widget-area-customize-control.php`)
//! - `WP_Widget_Form_Customize_Control` (`wp-includes/customize/class-wp-widget-form-customize-control.php`)
//! - `WP_Customize_Nav_Menu_Control` (`wp-includes/customize/class-wp-customize-nav-menu-control.php`)
//! - `WP_Customize_Nav_Menu_Item_Control` (`wp-includes/customize/class-wp-customize-nav-menu-item-control.php`)
//! - `WP_Customize_Nav_Menus_Panel::wp_nav_menu_manage_columns` (`wp-includes/customize/class-wp-customize-nav-menus-panel.php`)

use chrono::Offset;
use wprs_formatting::escaping::{EscapeContext, esc_attr, esc_html};
use wprs_formatting::time::SiteZone;
use wprs_hooks::{HookContext, deprecated_function, do_action};
use wprs_php::{Key, PhpArray, Value};

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn esc_html_str<C: EscapeContext>(ctx: &mut C, s: &str) -> String {
    esc_html(ctx, s.as_bytes())
        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
        .unwrap_or_else(|_| s.to_owned())
}

fn esc_attr_str<C: EscapeContext>(ctx: &mut C, s: &str) -> String {
    esc_attr(ctx, s.as_bytes())
        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
        .unwrap_or_else(|_| s.to_owned())
}

/// `WP_Customize_Date_Time_Control` (`wp-includes/customize/class-wp-customize-date-time-control.php`).
#[derive(Debug, Clone)]
pub struct DateTimeControl {
    pub kind: String,
    pub min_year: i64,
    pub max_year: i64,
    pub allow_past_date: bool,
    pub include_time: bool,
    pub twelve_hour_format: bool,
}

impl Default for DateTimeControl {
    fn default() -> Self {
        Self {
            kind: "date_time".to_owned(),
            min_year: 1000,
            max_year: 9999,
            allow_past_date: true,
            include_time: true,
            twelve_hour_format: true,
        }
    }
}

impl DateTimeControl {
    /// `WP_Customize_Date_Time_Control::json()`.
    pub fn json(&self, mut base: PhpArray) -> PhpArray {
        base.insert(key("type"), text(&self.kind));
        base.insert(key("maxYear"), Value::Int(self.max_year));
        base.insert(key("minYear"), Value::Int(self.min_year));
        base.insert(key("allowPastDate"), Value::Bool(self.allow_past_date));
        base.insert(
            key("twelveHourFormat"),
            Value::Bool(self.twelve_hour_format),
        );
        base.insert(key("includeTime"), Value::Bool(self.include_time));
        base
    }

    /// `WP_Customize_Date_Time_Control::get_month_choices()`.
    pub fn get_month_choices() -> PhpArray {
        const ABBREVS: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let mut months = PhpArray::new();
        for (idx, abbrev) in ABBREVS.iter().enumerate() {
            let num = (idx + 1) as i64;
            let mut item = PhpArray::new();
            item.insert(key("text"), text(&format!("{num}-{abbrev}")));
            item.insert(key("value"), Value::Int(num));
            months.insert(Key::Int(num), Value::Array(item));
        }
        let mut out = PhpArray::new();
        out.insert(key("month_choices"), Value::Array(months));
        out
    }

    /// `WP_Customize_Date_Time_Control::format_gmt_offset( $offset )`.
    pub fn format_gmt_offset(offset: f64) -> String {
        let num_str = Value::Float(offset).to_string_bytes();
        let num_str = String::from_utf8_lossy(&num_str);
        let formatted = if offset >= 0.0 {
            format!("+{num_str}")
        } else {
            num_str.into_owned()
        };
        formatted
            .replace(".25", ":15")
            .replace(".5", ":30")
            .replace(".75", ":45")
    }

    /// `WP_Customize_Date_Time_Control::get_timezone_info()`.
    pub fn get_timezone_info(tz_string: &str, gmt_offset: i64, now_ts: i64) -> PhpArray {
        let mut info = PhpArray::new();
        if !tz_string.is_empty() && tz_string != "0" {
            let timezone = match SiteZone::from_wp_options(tz_string, 0.0) {
                Some(SiteZone::Named(zone)) => {
                    chrono::DateTime::from_timestamp(now_ts, 0).map(|instant| {
                        let local = instant.with_timezone(&zone);
                        (
                            tz_string.replace('_', " "),
                            local.format("%Z").to_string(),
                            local.offset().fix().local_minus_utc(),
                        )
                    })
                }
                Some(SiteZone::Fixed(seconds)) => {
                    let sign = if seconds < 0 { '-' } else { '+' };
                    let minutes = seconds.unsigned_abs() / 60;
                    let (hours, minutes) = (minutes / 60, minutes % 60);
                    Some((
                        format!("{sign}{hours:02}:{minutes:02}"),
                        format!("GMT{sign}{hours:02}{minutes:02}"),
                        seconds,
                    ))
                }
                None => None,
            };
            if let Some((tz_name, abbr, offset)) = timezone {
                let formatted_offset = Self::format_gmt_offset(f64::from(offset) / 3600.0);
                info.insert(key("abbr"), text(&abbr));
                let desc = format!(
                    "Your timezone is set to {tz_name} (<abbr>{abbr}</abbr>), currently <abbr>UTC</abbr>{formatted_offset} (Coordinated Universal Time {formatted_offset})."
                );
                info.insert(key("description"), text(&desc));
            } else {
                info.insert(key("description"), text(""));
            }
        } else {
            let formatted_offset = Self::format_gmt_offset(gmt_offset as f64);
            let desc = format!(
                "Your timezone is set to <abbr>UTC</abbr>{formatted_offset} (Coordinated Universal Time {formatted_offset})."
            );
            info.insert(key("description"), text(&desc));
        }
        info
    }
}

/// `WP_Customize_Sidebar_Section` (`wp-includes/customize/class-wp-customize-sidebar-section.php`).
#[derive(Debug, Clone)]
pub struct SidebarSection {
    pub kind: String,
    pub sidebar_id: String,
}

impl SidebarSection {
    pub fn new(sidebar_id: &str) -> Self {
        Self {
            kind: "sidebar".to_owned(),
            sidebar_id: sidebar_id.to_owned(),
        }
    }

    /// `WP_Customize_Sidebar_Section::json()`.
    pub fn json(&self, mut base: PhpArray) -> PhpArray {
        base.insert(key("type"), text(&self.kind));
        base.insert(key("sidebarId"), text(&self.sidebar_id));
        base
    }

    /// `WP_Customize_Sidebar_Section::active_callback()`.
    pub fn active_callback<F: Fn(&str) -> bool>(&self, is_sidebar_rendered: F) -> bool {
        is_sidebar_rendered(&self.sidebar_id)
    }
}

/// `WP_Customize_Nav_Menu_Location_Control`
/// (`wp-includes/customize/class-wp-customize-nav-menu-location-control.php`).
#[derive(Debug, Clone)]
pub struct NavMenuLocationControl {
    pub kind: String,
    pub location_id: String,
    pub label: String,
    pub description: String,
    pub choices: Vec<(String, String)>,
    pub value: String,
    pub link_attr: String,
}

impl NavMenuLocationControl {
    pub fn new(location_id: &str) -> Self {
        Self {
            kind: "nav_menu_location".to_owned(),
            location_id: location_id.to_owned(),
            label: String::new(),
            description: String::new(),
            choices: Vec::new(),
            value: String::new(),
            link_attr: String::new(),
        }
    }

    /// `WP_Customize_Nav_Menu_Location_Control::to_json()`.
    pub fn to_json(&self, mut base: PhpArray) -> PhpArray {
        base.insert(key("type"), text(&self.kind));
        base.insert(key("locationId"), text(&self.location_id));
        base
    }

    /// `WP_Customize_Nav_Menu_Location_Control::render_content()`.
    pub fn render_content<C: EscapeContext>(&self, ctx: &mut C) -> String {
        if self.choices.is_empty() {
            return String::new();
        }
        let has_value = !self.value.is_empty() && self.value != "0";
        let value_hidden_class = if has_value { " hidden" } else { "" };
        let no_value_hidden_class = if has_value { "" } else { " hidden" };
        let mut out = String::from("\t\t<label>\n");
        if !self.label.is_empty() && self.label != "0" {
            out.push_str(&format!(
                "\t\t\t\t\t\t<span class=\"customize-control-title\">{}</span>\n\t\t\t",
                esc_html_str(ctx, &self.label)
            ));
        } else {
            out.push_str("\t\t\t");
        }
        out.push('\n');
        if !self.description.is_empty() && self.description != "0" {
            out.push_str(&format!(
                "\t\t\t\t\t\t<span class=\"description customize-control-description\">{}</span>\n\t\t\t",
                self.description
            ));
        } else {
            out.push_str("\t\t\t");
        }
        out.push_str(&format!("\n\t\t\t<select {}>\n\t\t\t\t", self.link_attr));
        for (val, label) in &self.choices {
            let selected = if self.value == *val {
                " selected='selected'"
            } else {
                ""
            };
            out.push_str(&format!(
                "<option value=\"{}\"{selected}>{}</option>",
                esc_attr_str(ctx, val),
                esc_html_str(ctx, label)
            ));
        }
        let loc_attr = esc_attr_str(ctx, &self.location_id);
        out.push_str(&format!(
            "\t\t\t</select>\n\t\t</label>\n\
             \t\t<button type=\"button\" class=\"button-link create-menu{value_hidden_class}\" data-location-id=\"{loc_attr}\" aria-label=\"Create a menu for this location\">+ Create New Menu</button>\n\
             \t\t<button type=\"button\" class=\"button-link edit-menu{no_value_hidden_class}\" aria-label=\"Edit selected menu\">Edit Menu</button>\n\t\t"
        ));
        out
    }
}

/// `WP_Customize_New_Menu_Control`
/// (`wp-includes/customize/class-wp-customize-new-menu-control.php`, deprecated 4.9.0).
#[derive(Debug, Clone)]
pub struct NewMenuControl {
    pub id: String,
    pub kind: String,
}

impl NewMenuControl {
    /// `WP_Customize_New_Menu_Control::__construct( $manager, $id, $args = array() )`.
    pub fn new<C: EscapeContext>(ctx: &mut C, id: &str) -> Self {
        deprecated_function(
            ctx,
            b"WP_Customize_New_Menu_Control::__construct",
            b"4.9.0",
            b"",
            false,
        );
        Self {
            id: id.to_owned(),
            kind: "new_menu".to_owned(),
        }
    }

    /// `WP_Customize_New_Menu_Control::render_content()`.
    pub fn render_content<C: EscapeContext>(&self, ctx: &mut C) -> String {
        deprecated_function(
            ctx,
            b"WP_Customize_New_Menu_Control::render_content",
            b"4.9.0",
            b"",
            false,
        );
        "\t\t<button type=\"button\" class=\"button button-primary\" id=\"create-new-menu-submit\">Create Menu</button>\n\t\t<span class=\"spinner\"></span>\n\t\t"
            .to_owned()
    }
}

/// `WP_Sidebar_Block_Editor_Control`
/// (`wp-includes/customize/class-wp-sidebar-block-editor-control.php`).
#[derive(Debug, Clone)]
pub struct SidebarBlockEditorControl {
    pub id: String,
    pub kind: String,
}

impl SidebarBlockEditorControl {
    pub fn new(id: &str) -> Self {
        Self {
            id: id.to_owned(),
            kind: "sidebar_block_editor".to_owned(),
        }
    }

    /// `WP_Sidebar_Block_Editor_Control::render_content()` (empty no-op).
    pub fn render_content(&self) -> &'static str {
        ""
    }
}

/// `WP_Widget_Area_Customize_Control`
/// (`wp-includes/customize/class-wp-widget-area-customize-control.php`).
#[derive(Debug, Clone)]
pub struct WidgetAreaCustomizeControl {
    pub id: String,
    pub kind: String,
    pub sidebar_id: String,
}

impl WidgetAreaCustomizeControl {
    pub fn new(id: &str, sidebar_id: &str) -> Self {
        Self {
            id: id.to_owned(),
            kind: "sidebar_widgets".to_owned(),
            sidebar_id: sidebar_id.to_owned(),
        }
    }

    /// `WP_Widget_Area_Customize_Control::to_json()`.
    pub fn to_json(&self, mut base: PhpArray) -> PhpArray {
        base.insert(key("type"), text(&self.kind));
        base.insert(key("sidebar_id"), text(&self.sidebar_id));
        base
    }

    /// `WP_Widget_Area_Customize_Control::render_content()`.
    pub fn render_content<C: EscapeContext>(&self, ctx: &mut C) -> String {
        let desc_id = format!(
            "reorder-widgets-desc-{}",
            self.id.replace('[', "-").replace(']', "")
        );
        let desc_attr = esc_attr_str(ctx, &desc_id);
        format!(
            "\t\t<button type=\"button\" class=\"button add-new-widget\" aria-expanded=\"false\" aria-controls=\"available-widgets\">\n\
             \t\t\tAdd a Widget\t\t</button>\n\
             \t\t<button type=\"button\" class=\"button-link reorder-toggle\" aria-label=\"Reorder widgets\" aria-describedby=\"{desc_attr}\">\n\
             \t\t\t<span class=\"reorder\">Reorder</span>\n\
             \t\t\t<span class=\"reorder-done\">Done</span>\n\
             \t\t</button>\n\
             \t\t<p class=\"screen-reader-text\" id=\"{desc_attr}\">\n\
             \t\t\tWhen in reorder mode, additional controls to reorder widgets will be available in the widgets list above.\t\t</p>\n\t\t"
        )
    }
}

/// `WP_Widget_Form_Customize_Control`
/// (`wp-includes/customize/class-wp-widget-form-customize-control.php`).
#[derive(Debug, Clone)]
pub struct WidgetFormCustomizeControl {
    pub id: String,
    pub kind: String,
    pub widget_id: String,
    pub widget_id_base: String,
    pub sidebar_id: String,
    pub is_new: bool,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub is_wide: bool,
}

impl WidgetFormCustomizeControl {
    pub fn new(id: &str, widget_id: &str, widget_id_base: &str, sidebar_id: &str) -> Self {
        Self {
            id: id.to_owned(),
            kind: "widget_form".to_owned(),
            widget_id: widget_id.to_owned(),
            widget_id_base: widget_id_base.to_owned(),
            sidebar_id: sidebar_id.to_owned(),
            is_new: false,
            width: None,
            height: None,
            is_wide: false,
        }
    }

    /// `WP_Widget_Form_Customize_Control::to_json()`.
    pub fn to_json(
        &self,
        mut base: PhpArray,
        widget_control: Option<&str>,
        widget_content: Option<&str>,
    ) -> PhpArray {
        base.insert(key("type"), text(&self.kind));
        base.insert(key("widget_id"), text(&self.widget_id));
        base.insert(key("widget_id_base"), text(&self.widget_id_base));
        base.insert(key("sidebar_id"), text(&self.sidebar_id));
        base.insert(
            key("width"),
            self.width.map(Value::Int).unwrap_or(Value::Null),
        );
        base.insert(
            key("height"),
            self.height.map(Value::Int).unwrap_or(Value::Null),
        );
        base.insert(key("is_wide"), Value::Bool(self.is_wide));
        if let Some(ctrl) = widget_control {
            base.insert(key("widget_control"), text(ctrl));
        }
        if let Some(content) = widget_content {
            base.insert(key("widget_content"), text(content));
        }
        base
    }

    /// `WP_Widget_Form_Customize_Control::render_content()` (no-op).
    pub fn render_content(&self) -> &'static str {
        ""
    }

    /// `WP_Widget_Form_Customize_Control::active_callback()`.
    pub fn active_callback<F: Fn(&str) -> bool>(&self, is_widget_rendered: F) -> bool {
        is_widget_rendered(&self.widget_id)
    }
}

/// `WP_Customize_Nav_Menu_Control::json()`.
pub fn nav_menu_control_json(mut base: PhpArray, term_id: i64) -> PhpArray {
    base.insert(key("type"), text("nav_menu"));
    base.insert(key("menu_id"), Value::Int(term_id));
    base
}

/// `WP_Customize_Nav_Menu_Item_Control`
/// (`wp-includes/customize/class-wp-customize-nav-menu-item-control.php`).
#[derive(Debug, Clone)]
pub struct NavMenuItemControl {
    pub id: String,
    pub kind: String,
    pub post_id: i64,
}

impl NavMenuItemControl {
    /// `WP_Customize_Nav_Menu_Item_Control::__construct( $manager, $id, $args = array() )`.
    pub fn new(id: &str, post_id: i64) -> Self {
        Self {
            id: id.to_owned(),
            kind: "nav_menu_item".to_owned(),
            post_id,
        }
    }

    /// `WP_Customize_Nav_Menu_Item_Control::json()`.
    pub fn json(&self, mut base: PhpArray) -> PhpArray {
        base.insert(key("type"), text(&self.kind));
        base.insert(key("menu_item_id"), Value::Int(self.post_id));
        base
    }

    /// Fires `wp_nav_menu_item_custom_fields_customize_template` during `content_template()`.
    pub fn fire_custom_fields_template_action<C: HookContext>(ctx: &mut C) {
        do_action(
            ctx,
            "wp_nav_menu_item_custom_fields_customize_template",
            &[],
        );
    }
}

/// `WP_Customize_Nav_Menus_Panel::wp_nav_menu_manage_columns()` (deprecated 4.5.0).
pub fn nav_menus_panel_manage_columns<C: EscapeContext>(ctx: &mut C) -> PhpArray {
    deprecated_function(
        ctx,
        b"WP_Customize_Nav_Menus_Panel::wp_nav_menu_manage_columns",
        b"4.5.0",
        b"wp_nav_menu_manage_columns",
        false,
    );
    let mut cols = PhpArray::new();
    cols.insert(key("_title"), text("Show advanced menu properties"));
    cols.insert(key("cb"), text("<input type=\"checkbox\" />"));
    cols.insert(key("link-target"), text("Link Target"));
    cols.insert(key("title-attribute"), text("Title Attribute"));
    cols.insert(key("css-classes"), text("CSS Classes"));
    cols.insert(key("xfn"), text("Link Relationship (XFN)"));
    cols.insert(key("description"), text("Description"));
    cols
}
