//! WordPress `WP_Locale` built from a loaded `.mo` catalog (`wp-includes/class-wp-locale.php`).

use crate::mo::MoCatalog;

/// Calendar names, text direction, and number formatting for a WordPress locale.
#[derive(Debug, Clone)]
pub struct WpLocale {
    /// 0 = Sunday .. 6 = Saturday.
    pub weekday: [String; 7],
    pub weekday_abbrev: [String; 7],
    pub weekday_initial: [String; 7],
    /// 0 = January .. 11 = December.
    pub month: [String; 12],
    pub month_genitive: [String; 12],
    pub month_abbrev: [String; 12],
    pub meridiem_am_lower: String,
    pub meridiem_pm_lower: String,
    pub meridiem_am_upper: String,
    pub meridiem_pm_upper: String,
    pub thousands_sep: String,
    pub decimal_point: String,
    pub list_item_separator: String,
    pub text_direction: String,
}

impl Default for WpLocale {
    fn default() -> Self {
        Self::from_catalog(&MoCatalog::default())
    }
}

impl WpLocale {
    /// Mirror `WP_Locale::init()` from WordPress 7.1.4 `wp-includes/class-wp-locale.php`.
    pub fn from_catalog(mo: &MoCatalog) -> Self {
        let t = |s: &str| mo.translate(s, None).to_owned();
        let tx = |s: &str, ctx: &str| mo.translate(s, Some(ctx)).to_owned();

        let weekday = [
            t("Sunday"),
            t("Monday"),
            t("Tuesday"),
            t("Wednesday"),
            t("Thursday"),
            t("Friday"),
            t("Saturday"),
        ];
        let weekday_initial = [
            tx("S", "Sunday initial"),
            tx("M", "Monday initial"),
            tx("T", "Tuesday initial"),
            tx("W", "Wednesday initial"),
            tx("T", "Thursday initial"),
            tx("F", "Friday initial"),
            tx("S", "Saturday initial"),
        ];
        let weekday_abbrev = [
            t("Sun"),
            t("Mon"),
            t("Tue"),
            t("Wed"),
            t("Thu"),
            t("Fri"),
            t("Sat"),
        ];
        let month = [
            t("January"),
            t("February"),
            t("March"),
            t("April"),
            t("May"),
            t("June"),
            t("July"),
            t("August"),
            t("September"),
            t("October"),
            t("November"),
            t("December"),
        ];
        let month_genitive = [
            tx("January", "genitive"),
            tx("February", "genitive"),
            tx("March", "genitive"),
            tx("April", "genitive"),
            tx("May", "genitive"),
            tx("June", "genitive"),
            tx("July", "genitive"),
            tx("August", "genitive"),
            tx("September", "genitive"),
            tx("October", "genitive"),
            tx("November", "genitive"),
            tx("December", "genitive"),
        ];
        let month_abbrev = [
            tx("Jan", "January abbreviation"),
            tx("Feb", "February abbreviation"),
            tx("Mar", "March abbreviation"),
            tx("Apr", "April abbreviation"),
            tx("May", "May abbreviation"),
            tx("Jun", "June abbreviation"),
            tx("Jul", "July abbreviation"),
            tx("Aug", "August abbreviation"),
            tx("Sep", "September abbreviation"),
            tx("Oct", "October abbreviation"),
            tx("Nov", "November abbreviation"),
            tx("Dec", "December abbreviation"),
        ];

        let raw_thousands = t("number_format_thousands_sep").replace(' ', "&nbsp;");
        let thousands_sep = if raw_thousands == "number_format_thousands_sep" {
            ",".to_owned()
        } else {
            raw_thousands
        };
        let raw_decimal = t("number_format_decimal_point");
        let decimal_point = if raw_decimal == "number_format_decimal_point" {
            ".".to_owned()
        } else {
            raw_decimal
        };
        let list_item_separator = t(", ");
        let text_direction = if tx("ltr", "text direction") == "rtl" {
            "rtl".to_owned()
        } else {
            "ltr".to_owned()
        };

        Self {
            weekday,
            weekday_abbrev,
            weekday_initial,
            month,
            month_genitive,
            month_abbrev,
            meridiem_am_lower: t("am"),
            meridiem_pm_lower: t("pm"),
            meridiem_am_upper: t("AM"),
            meridiem_pm_upper: t("PM"),
            thousands_sep,
            decimal_point,
            list_item_separator,
            text_direction,
        }
    }

    pub fn is_rtl(&self) -> bool {
        self.text_direction == "rtl"
    }

    /// Look up month name (1-based: 1 = January .. 12 = December).
    pub fn get_month(&self, month: u32) -> &str {
        self.month
            .get(month.saturating_sub(1) as usize)
            .map(String::as_str)
            .unwrap_or("")
    }

    /// Look up genitive month name (1-based: 1 = January .. 12 = December).
    pub fn get_month_genitive(&self, month: u32) -> &str {
        self.month_genitive
            .get(month.saturating_sub(1) as usize)
            .map(String::as_str)
            .unwrap_or("")
    }

    /// Look up abbreviated month name (1-based: 1 = Jan .. 12 = Dec).
    pub fn get_month_abbrev(&self, month: u32) -> &str {
        self.month_abbrev
            .get(month.saturating_sub(1) as usize)
            .map(String::as_str)
            .unwrap_or("")
    }

    /// Look up weekday name (0 = Sunday .. 6 = Saturday).
    pub fn get_weekday(&self, weekday: usize) -> &str {
        self.weekday
            .get(weekday % 7)
            .map(String::as_str)
            .unwrap_or("")
    }

    /// Look up abbreviated weekday name (0 = Sun .. 6 = Sat).
    pub fn get_weekday_abbrev(&self, weekday: usize) -> &str {
        self.weekday_abbrev
            .get(weekday % 7)
            .map(String::as_str)
            .unwrap_or("")
    }

    /// Look up single-letter weekday initial (0 = Sun .. 6 = Sat).
    pub fn get_weekday_initial(&self, weekday: usize) -> &str {
        self.weekday_initial
            .get(weekday % 7)
            .map(String::as_str)
            .unwrap_or("")
    }

    /// Look up meridiem string (`"am"`, `"pm"`, `"AM"`, `"PM"`).
    pub fn get_meridiem<'a>(&'a self, key: &'a str) -> &'a str {
        match key {
            "am" => &self.meridiem_am_lower,
            "pm" => &self.meridiem_pm_lower,
            "AM" => &self.meridiem_am_upper,
            "PM" => &self.meridiem_pm_upper,
            _ => key,
        }
    }
}

/// Convert a WordPress locale code to BCP 47 HTML `lang` attribute (`de_DE` -> `de-DE`).
pub fn locale_to_bcp47(locale: &str) -> String {
    let trimmed = locale.trim();
    if trimmed.is_empty() {
        "en-US".to_owned()
    } else {
        trimmed.replace('_', "-")
    }
}
