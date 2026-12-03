//! Direct ports of:
//! - `wp-includes/customize/class-wp-customize-date-time-control.php` (`WP_Customize_Date_Time_Control`)
//! - `wp-includes/customize/class-wp-widget-form-customize-control.php` (`WP_Widget_Form_Customize_Control`)
//! - `wp-includes/customize/class-wp-widget-area-customize-control.php` (`WP_Widget_Area_Customize_Control`)
//! - `wp-includes/customize/class-wp-customize-sidebar-section.php` (`WP_Customize_Sidebar_Section`)
//! - `wp-includes/customize/class-wp-sidebar-block-editor-control.php` (`WP_Sidebar_Block_Editor_Control`)

#![allow(dead_code)]

use crate::Ctx;
use wprs_auth::cookie::AuthContext as _;
use wprs_model::customize::controls::DateTimeControl;
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn put(arr: &mut PhpArray, k: &str, v: Value) {
    arr.insert(key(k), v);
}

fn lossy(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn esc_attr_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#039;"),
            _ => out.push(ch),
        }
    }
    out
}

// ============================================================================
// 1. WP_Customize_Date_Time_Control
// ============================================================================

/// `wp-includes/customize/class-wp-customize-date-time-control.php`.
#[derive(Clone, Debug)]
pub struct WpCustomizeDateTimeControl {
    pub id: String,
    pub control_type: String,
    pub min_year: i64,
    pub max_year: i64,
    pub allow_past_date: bool,
    pub include_time: bool,
    pub twelve_hour_format: bool,
}

impl WpCustomizeDateTimeControl {
    pub fn new(id: &str) -> Self {
        Self {
            id: id.to_string(),
            control_type: "date_time".to_string(),
            min_year: 1000,
            max_year: 9999,
            allow_past_date: true,
            include_time: true,
            twelve_hour_format: true,
        }
    }

    /// `WP_Customize_Date_Time_Control::json()`.
    pub fn json(&self) -> PhpArray {
        let mut out = PhpArray::new();
        put(&mut out, "type", text(&self.control_type));
        put(&mut out, "maxYear", Value::Int(self.max_year));
        put(&mut out, "minYear", Value::Int(self.min_year));
        put(&mut out, "allowPastDate", Value::Bool(self.allow_past_date));
        put(
            &mut out,
            "twelveHourFormat",
            Value::Bool(self.twelve_hour_format),
        );
        put(&mut out, "includeTime", Value::Bool(self.include_time));
        out
    }

    /// `WP_Customize_Date_Time_Control::get_month_choices()`.
    pub fn get_month_choices(&self) -> PhpArray {
        const ABBREVS: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let mut months = PhpArray::new();
        for (idx, abbr) in ABBREVS.iter().enumerate() {
            let i = (idx + 1) as i64;
            let mut m = PhpArray::new();
            put(&mut m, "text", text(&format!("{i}-{abbr}")));
            put(&mut m, "value", Value::Int(i));
            months.insert(Key::Int(i), Value::Array(m));
        }
        let mut out = PhpArray::new();
        put(&mut out, "month_choices", Value::Array(months));
        out
    }

    /// `WP_Customize_Date_Time_Control::format_gmt_offset( $offset )`.
    pub fn format_gmt_offset(offset: f64) -> String {
        let num_str = if offset.fract() == 0.0 {
            format!("{}", offset as i64)
        } else {
            format!("{offset}")
        };
        let formatted = if offset >= 0.0 {
            format!("+{num_str}")
        } else {
            num_str
        };
        formatted
            .replace(".25", ":15")
            .replace(".5", ":30")
            .replace(".75", ":45")
    }

    /// `WP_Customize_Date_Time_Control::get_timezone_info()`.
    pub fn get_timezone_info(ctx: &mut Ctx) -> super::Result<PhpArray> {
        let timezone = super::page::option(ctx, "timezone_string")?;
        let gmt_offset = if timezone.to_bool() {
            0
        } else {
            super::page::option(ctx, "gmt_offset")?.to_int()
        };
        Ok(DateTimeControl::get_timezone_info(
            &lossy(&timezone.to_string_bytes()),
            gmt_offset,
            ctx.now(),
        ))
    }
}

const MONTH_FIELD: &str = r#"<label for="{{ idPrefix }}date-time-month" class="screen-reader-text">
						Month					</label>
					<select id="{{ idPrefix }}date-time-month" class="date-input month" data-component="month">
						<# _.each( data.month_choices, function( choice ) {
							if ( _.isObject( choice ) && ! _.isUndefined( choice.text ) && ! _.isUndefined( choice.value ) ) {
								text = choice.text;
								value = choice.value;
							}
							#>
							<option value="{{ value }}" >
								{{ text }}
							</option>
						<# } ); #>
					</select>"#;
const DAY_FIELD: &str = r#"<label for="{{ idPrefix }}date-time-day" class="screen-reader-text">
						Day					</label>
					<input id="{{ idPrefix }}date-time-day" type="number" size="2" autocomplete="off" class="date-input day tiny-text" data-component="day" min="1" max="31" />"#;
const YEAR_FIELD: &str = r#"<label for="{{ idPrefix }}date-time-year" class="screen-reader-text">
						Year					</label>
					<input id="{{ idPrefix }}date-time-year" type="number" size="4" autocomplete="off" class="date-input year tiny-text" data-component="year" min="{{ data.minYear }}" max="{{ data.maxYear }}">"#;

/// The three form fields in WP_Customize_Date_Time_Control::content_template().
pub(crate) fn render_date_time_fields(format: &[u8]) -> super::Result<String> {
    const YEAR: &[u8] = b"%1$s";
    const MONTH: &[u8] = b"%2$s";
    const DAY: &[u8] = b"%3$s";

    let mut format_pattern = Vec::new();
    let mut escaped = false;
    for token in format {
        let fragment = match token {
            b'Y' | b'y' | b'o' if !escaped => YEAR,
            b'F' | b'm' | b'M' | b'n' if !escaped => MONTH,
            b'j' | b'd' if !escaped => DAY,
            _ => std::slice::from_ref(token),
        };
        format_pattern.extend_from_slice(fragment);
        escaped = *token == b'\\';
    }
    if [YEAR, MONTH, DAY].iter().any(|part| {
        format_pattern
            .windows(part.len())
            .filter(|window| window == part)
            .count()
            != 1
    }) {
        format_pattern = b"%1$s-%2$s-%3$s".to_vec();
    }

    let markup = wprs_php::sprintf::vsprintf(
        &format_pattern,
        &[text(YEAR_FIELD), text(MONTH_FIELD), text(DAY_FIELD)],
    )
    .map_err(|error| format!("Customizer date format: {error:?}"))?;
    String::from_utf8(markup).map_err(|error| error.to_string())
}

// ============================================================================
// 2. WP_Widget_Form_Customize_Control
// ============================================================================

/// `wp-includes/customize/class-wp-widget-form-customize-control.php`.
#[derive(Clone, Debug)]
pub struct WpWidgetFormCustomizeControl {
    pub id: String,
    pub control_type: String,
    pub widget_id: String,
    pub widget_id_base: String,
    pub sidebar_id: String,
    pub is_new: bool,
    pub width: i64,
    pub height: i64,
    pub is_wide: bool,
    pub json: PhpArray,
}

impl WpWidgetFormCustomizeControl {
    pub fn new(id: &str, widget_id: &str, widget_id_base: &str, sidebar_id: &str) -> Self {
        Self {
            id: id.to_string(),
            control_type: "widget_form".to_string(),
            widget_id: widget_id.to_string(),
            widget_id_base: widget_id_base.to_string(),
            sidebar_id: sidebar_id.to_string(),
            is_new: false,
            width: 250,
            height: 200,
            is_wide: false,
            json: PhpArray::new(),
        }
    }

    /// `WP_Widget_Form_Customize_Control::to_json()`.
    #[allow(clippy::wrong_self_convention)]
    pub fn to_json(&mut self, widget_control: &str, widget_content: &str) {
        put(&mut self.json, "type", text(&self.control_type));
        put(&mut self.json, "widget_id", text(&self.widget_id));
        put(&mut self.json, "widget_id_base", text(&self.widget_id_base));
        put(&mut self.json, "sidebar_id", text(&self.sidebar_id));
        put(&mut self.json, "width", Value::Int(self.width));
        put(&mut self.json, "height", Value::Int(self.height));
        put(&mut self.json, "is_wide", Value::Bool(self.is_wide));
        put(&mut self.json, "widget_control", text(widget_control));
        put(&mut self.json, "widget_content", text(widget_content));
    }

    /// `WP_Widget_Form_Customize_Control::render_content()`.
    pub fn render_content(&self) -> &'static str {
        ""
    }

    /// `WP_Widget_Form_Customize_Control::active_callback()`.
    pub fn active_callback<F: Fn(&str) -> bool>(&self, is_widget_rendered: F) -> bool {
        is_widget_rendered(&self.widget_id)
    }
}

// ============================================================================
// 3. WP_Widget_Area_Customize_Control
// ============================================================================

/// `wp-includes/customize/class-wp-widget-area-customize-control.php`.
#[derive(Clone, Debug)]
pub struct WpWidgetAreaCustomizeControl {
    pub id: String,
    pub control_type: String,
    pub sidebar_id: String,
    pub json: PhpArray,
}

impl WpWidgetAreaCustomizeControl {
    pub fn new(id: &str, sidebar_id: &str) -> Self {
        Self {
            id: id.to_string(),
            control_type: "sidebar_widgets".to_string(),
            sidebar_id: sidebar_id.to_string(),
            json: PhpArray::new(),
        }
    }

    /// `WP_Widget_Area_Customize_Control::to_json()`.
    #[allow(clippy::wrong_self_convention)]
    pub fn to_json(&mut self) {
        put(&mut self.json, "type", text(&self.control_type));
        put(&mut self.json, "sidebar_id", text(&self.sidebar_id));
    }

    /// `WP_Widget_Area_Customize_Control::render_content()`.
    pub fn render_content(&self) -> String {
        let dom_id = format!(
            "reorder-widgets-desc-{}",
            self.id.replace('[', "-").replace(']', "")
        );
        let esc_id = esc_attr_str(&dom_id);
        format!(
            "\t\t<button type=\"button\" class=\"button add-new-widget\" aria-expanded=\"false\" aria-controls=\"available-widgets\">\n\t\t\tAdd a Widget\t\t</button>\n\t\t<button type=\"button\" class=\"button-link reorder-toggle\" aria-label=\"Reorder widgets\" aria-describedby=\"{esc_id}\">\n\t\t\t<span class=\"reorder\">Reorder</span>\n\t\t\t<span class=\"reorder-done\">Done</span>\n\t\t</button>\n\t\t<p class=\"screen-reader-text\" id=\"{esc_id}\">\n\t\t\tWhen in reorder mode, additional controls to reorder widgets will be available in the widgets list above.\t\t</p>\n"
        )
    }
}

// ============================================================================
// 4. WP_Customize_Sidebar_Section
// ============================================================================

/// `wp-includes/customize/class-wp-customize-sidebar-section.php`.
#[derive(Clone, Debug)]
pub struct WpCustomizeSidebarSection {
    pub id: String,
    pub section_type: String,
    pub sidebar_id: String,
}

impl WpCustomizeSidebarSection {
    pub fn new(id: &str, sidebar_id: &str) -> Self {
        Self {
            id: id.to_string(),
            section_type: "sidebar".to_string(),
            sidebar_id: sidebar_id.to_string(),
        }
    }

    /// `WP_Customize_Sidebar_Section::json()`.
    pub fn json(&self) -> PhpArray {
        let mut out = PhpArray::new();
        put(&mut out, "type", text(&self.section_type));
        put(&mut out, "sidebarId", text(&self.sidebar_id));
        out
    }

    /// `WP_Customize_Sidebar_Section::active_callback()`.
    pub fn active_callback<F: Fn(&str) -> bool>(&self, is_sidebar_rendered: F) -> bool {
        is_sidebar_rendered(&self.sidebar_id)
    }
}

// ============================================================================
// 5. WP_Sidebar_Block_Editor_Control
// ============================================================================

/// `wp-includes/customize/class-wp-sidebar-block-editor-control.php`.
#[derive(Clone, Debug)]
pub struct WpSidebarBlockEditorControl {
    pub id: String,
    pub control_type: String,
}

impl WpSidebarBlockEditorControl {
    pub fn new(id: &str) -> Self {
        Self {
            id: id.to_string(),
            control_type: "sidebar_block_editor".to_string(),
        }
    }

    /// `WP_Sidebar_Block_Editor_Control::render_content()`.
    pub fn render_content(&self) -> &'static str {
        ""
    }
}
