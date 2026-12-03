//! formatting.php::human_time_diff, iso8601_timezone_to_offset, iso8601_to_datetime,
//! get_gmt_from_date, get_date_from_gmt.
use chrono::{
    DateTime, Datelike, FixedOffset, LocalResult, NaiveDate, NaiveDateTime, NaiveTime, Offset,
    TimeZone, Timelike, Utc,
};
use chrono_tz::Tz;
use wprs_hooks::{HookContext, apply_filters};
use wprs_php::Value;

pub const MINUTE_IN_SECONDS: i64 = 60;
pub const HOUR_IN_SECONDS: i64 = 60 * MINUTE_IN_SECONDS;
pub const DAY_IN_SECONDS: i64 = 24 * HOUR_IN_SECONDS;
pub const WEEK_IN_SECONDS: i64 = 7 * DAY_IN_SECONDS;
pub const MONTH_IN_SECONDS: i64 = 30 * DAY_IN_SECONDS;
pub const YEAR_IN_SECONDS: i64 = 365 * DAY_IN_SECONDS;

/// Site time zone (matching `wp_timezone()`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SiteZone {
    Named(Tz),
    Fixed(i32),
}

impl SiteZone {
    /// Parse a site timezone from `timezone_string` (if non-empty) or `gmt_offset`.
    pub fn from_wp_options(timezone_string: &str, gmt_offset: f64) -> Option<Self> {
        if !timezone_string.is_empty() {
            if let Ok(tz) = timezone_string.parse::<Tz>() {
                return Some(Self::Named(tz));
            }
            if let Some(offset) = parse_fixed_offset(timezone_string.as_bytes()) {
                return Some(Self::Fixed(offset));
            }
            return None;
        }
        if !gmt_offset.is_finite() || gmt_offset.abs() > 99.0 {
            return None;
        }
        let hours = gmt_offset.trunc() as i32;
        let minutes = ((gmt_offset - f64::from(hours)) * 60.0).abs().trunc() as i32;
        let sign = if gmt_offset < 0.0 { -1 } else { 1 };
        Some(Self::Fixed(sign * (hours.abs() * 3600 + minutes * 60)))
    }

    fn local_to_utc(&self, naive: NaiveDateTime) -> Option<DateTime<Utc>> {
        match *self {
            Self::Fixed(secs) => {
                let offset = FixedOffset::east_opt(secs)?;
                Some(
                    offset
                        .from_local_datetime(&naive)
                        .single()?
                        .with_timezone(&Utc),
                )
            }
            Self::Named(tz) => match tz.from_local_datetime(&naive) {
                LocalResult::Single(dt) => Some(dt.with_timezone(&Utc)),
                LocalResult::Ambiguous(earliest, _) => Some(earliest.with_timezone(&Utc)),
                LocalResult::None => {
                    // Spring-forward gap: PHP DateTime advances by the DST gap (typically 1h).
                    // Probe the offset just before the gap to match PHP's timelib behaviour.
                    let before = naive - chrono::Duration::hours(2);
                    let offset = match tz.from_local_datetime(&before) {
                        LocalResult::Single(dt) => *dt.offset(),
                        LocalResult::Ambiguous(earliest, _) => *earliest.offset(),
                        LocalResult::None => return None,
                    };
                    use chrono::Offset;
                    let fixed = offset.fix();
                    Some(
                        fixed
                            .from_local_datetime(&naive)
                            .single()?
                            .with_timezone(&Utc),
                    )
                }
            },
        }
    }

    pub fn offset_at(&self, utc: DateTime<Utc>) -> Option<i32> {
        match *self {
            Self::Fixed(secs) => Some(secs),
            Self::Named(tz) => Some(utc.with_timezone(&tz).offset().fix().local_minus_utc()),
        }
    }

    fn format_utc(&self, utc: DateTime<Utc>) -> Option<String> {
        match *self {
            Self::Fixed(secs) => {
                let offset = FixedOffset::east_opt(secs)?;
                Some(
                    utc.with_timezone(&offset)
                        .format("%Y-%m-%d %H:%M:%S")
                        .to_string(),
                )
            }
            Self::Named(tz) => Some(
                utc.with_timezone(&tz)
                    .format("%Y-%m-%d %H:%M:%S")
                    .to_string(),
            ),
        }
    }
}

/// wp-includes/formatting.php::human_time_diff.
/// When `to == 0` (PHP `empty($to)`), `now()` supplies the current Unix timestamp.
pub fn human_time_diff<C: HookContext>(
    ctx: &mut C,
    from: i64,
    to: i64,
    now: impl FnOnce() -> i64,
) -> Value {
    let to = if to == 0 { now() } else { to };
    let diff = to.wrapping_sub(from).abs();
    let since = if diff < MINUTE_IN_SECONDS {
        let secs = diff.max(1);
        plural(secs, "second", "seconds")
    } else if diff < HOUR_IN_SECONDS {
        let mins = ((diff as f64) / (MINUTE_IN_SECONDS as f64)).round() as i64;
        plural(mins.max(1), "minute", "minutes")
    } else if diff < DAY_IN_SECONDS {
        let hours = ((diff as f64) / (HOUR_IN_SECONDS as f64)).round() as i64;
        plural(hours.max(1), "hour", "hours")
    } else if diff < WEEK_IN_SECONDS {
        let days = ((diff as f64) / (DAY_IN_SECONDS as f64)).round() as i64;
        plural(days.max(1), "day", "days")
    } else if diff < MONTH_IN_SECONDS {
        let weeks = ((diff as f64) / (WEEK_IN_SECONDS as f64)).round() as i64;
        plural(weeks.max(1), "week", "weeks")
    } else if diff < YEAR_IN_SECONDS {
        let months = ((diff as f64) / (MONTH_IN_SECONDS as f64)).round() as i64;
        plural(months.max(1), "month", "months")
    } else {
        let years = ((diff as f64) / (YEAR_IN_SECONDS as f64)).round() as i64;
        plural(years.max(1), "year", "years")
    };
    apply_filters(
        ctx,
        "human_time_diff",
        Value::String(since.into_bytes()),
        &[Value::Int(diff), Value::Int(from), Value::Int(to)],
    )
}

fn plural(n: i64, singular: &str, plural: &str) -> String {
    if n == 1 {
        format!("{n} {singular}")
    } else {
        format!("{n} {plural}")
    }
}

/// wp-includes/formatting.php::iso8601_timezone_to_offset.
/// Preserves PHP's int-vs-float return type (`$minutes = (int) substr($tz, 3, 4) / 60`).
pub fn iso8601_timezone_to_offset(timezone: &[u8]) -> Value {
    if timezone == b"Z" {
        return Value::Int(0);
    }
    let sign: i64 = if timezone.starts_with(b"+") { 1 } else { -1 };
    let hours_slice = if timezone.len() > 1 {
        &timezone[1..timezone.len().min(3)]
    } else {
        b""
    };
    let minutes_slice = if timezone.len() > 3 {
        &timezone[3..timezone.len().min(7)]
    } else {
        b""
    };
    let hours = Value::String(hours_slice.to_vec()).to_int();
    let minutes_raw = Value::String(minutes_slice.to_vec()).to_int();
    if minutes_raw % 60 == 0 {
        let offset = sign * HOUR_IN_SECONDS * (hours + minutes_raw / 60);
        Value::Int(offset)
    } else {
        let minutes = (minutes_raw as f64) / 60.0;
        let offset = (sign * HOUR_IN_SECONDS) as f64 * (hours as f64 + minutes);
        Value::Float(offset)
    }
}

/// wp-includes/formatting.php::iso8601_to_datetime.
/// Parses ISO 8601 date/time strings and formats as `Y-m-d H:i:s` in UTC (`gmt`)
/// or `wp_timezone` (`user`). Returns `Value::Bool(false)` on invalid date or unknown
/// `$timezone` argument.
pub fn iso8601_to_datetime(date_string: &[u8], timezone: &[u8], wp_timezone: SiteZone) -> Value {
    let tz_lower = timezone.to_ascii_lowercase();
    let Some(utc) = parse_iso8601_to_utc(date_string, wp_timezone) else {
        return Value::Bool(false);
    };
    if tz_lower == b"gmt" {
        Value::String(utc.format("%Y-%m-%d %H:%M:%S").to_string().into_bytes())
    } else if tz_lower == b"user" {
        match wp_timezone.format_utc(utc) {
            Some(s) => Value::String(s.into_bytes()),
            None => Value::Bool(false),
        }
    } else {
        Value::Bool(false)
    }
}

fn parse_digits(bytes: &[u8]) -> Option<u32> {
    if bytes.is_empty() || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(bytes).ok()?.parse().ok()
}

fn parse_fixed_offset(bytes: &[u8]) -> Option<i32> {
    if bytes.is_empty() {
        return None;
    }
    let sign = match bytes[0] {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let rest = &bytes[1..];
    let (h, m) = if rest.len() == 5 && rest[2] == b':' {
        (parse_digits(&rest[0..2])?, parse_digits(&rest[3..5])?)
    } else if rest.len() == 4 {
        (parse_digits(&rest[0..2])?, parse_digits(&rest[2..4])?)
    } else if rest.len() == 2 {
        (parse_digits(&rest[0..2])?, 0)
    } else {
        return None;
    };
    if h > 99 || m >= 60 {
        return None;
    }
    let secs = sign * ((h as i32) * 3600 + (m as i32) * 60);
    // chrono FixedOffset requires |secs| < 86400; PHP allows up to ±99:59 but standard ISO8601 is < 24h.
    if secs.abs() >= 86400 {
        return None;
    }
    Some(secs)
}

fn parse_iso8601_to_utc(input: &[u8], default_tz: SiteZone) -> Option<DateTime<Utc>> {
    // Trim leading/trailing ASCII whitespace (matching PHP date_create).
    let s = input
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .map(|start| {
            let end = input
                .iter()
                .rposition(|b| !b.is_ascii_whitespace())
                .map_or(start, |e| e + 1);
            &input[start..end]
        })
        .unwrap_or(b"");
    if s.len() < 8 {
        return None;
    }
    // Parse date: YYYY-MM-DD or YYYYMMDD.
    let year = parse_digits(&s[0..4])? as i32;
    let (month, day, mut pos) = if s.get(4) == Some(&b'-') {
        if s.len() < 10 || s[7] != b'-' {
            return None;
        }
        (parse_digits(&s[5..7])?, parse_digits(&s[8..10])?, 10)
    } else {
        (parse_digits(&s[4..6])?, parse_digits(&s[6..8])?, 8)
    };
    // PHP date_create() accepts day 1..=31 for any valid month 1..=12 and normalises
    // overflow days into the next month (e.g. 2024-02-30 -> 2024-03-01).
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let date = NaiveDate::from_ymd_opt(year, month, 1)?
        .checked_add_days(chrono::Days::new(u64::from(day - 1)))?;

    // Optional time part separated by T, t, or space.
    let (time, rest) = if pos == s.len() {
        (NaiveTime::from_hms_opt(0, 0, 0)?, &s[pos..])
    } else {
        let sep = s[pos];
        if !matches!(sep, b'T' | b't' | b' ') {
            return None;
        }
        pos += 1;
        while pos < s.len() && s[pos] == b' ' {
            pos += 1;
        }
        if pos + 2 > s.len() {
            return None;
        }
        let hour = parse_digits(&s[pos..pos + 2])?;
        pos += 2;
        let has_colon = s.get(pos) == Some(&b':');
        if has_colon {
            pos += 1;
        }
        if pos + 2 > s.len() {
            return None;
        }
        let minute = parse_digits(&s[pos..pos + 2])?;
        pos += 2;
        let second = if has_colon {
            if s.get(pos) == Some(&b':') {
                pos += 1;
                if pos + 2 > s.len() {
                    return None;
                }
                let sec = parse_digits(&s[pos..pos + 2])?;
                pos += 2;
                sec
            } else {
                0
            }
        } else if pos + 2 <= s.len() && s[pos].is_ascii_digit() && s[pos + 1].is_ascii_digit() {
            let sec = parse_digits(&s[pos..pos + 2])?;
            pos += 2;
            sec
        } else {
            0
        };
        // Optional fractional seconds (.123456).
        if s.get(pos) == Some(&b'.') {
            pos += 1;
            let frac_start = pos;
            while pos < s.len() && s[pos].is_ascii_digit() {
                pos += 1;
            }
            if pos == frac_start {
                return None;
            }
        }
        (NaiveTime::from_hms_opt(hour, minute, second)?, &s[pos..])
    };

    let naive = NaiveDateTime::new(date, time);
    let tz_part = rest
        .iter()
        .position(|b| *b != b' ')
        .map_or(b"".as_slice(), |i| &rest[i..]);
    if tz_part.is_empty() {
        return default_tz.local_to_utc(naive);
    }
    if tz_part.eq_ignore_ascii_case(b"Z")
        || tz_part.eq_ignore_ascii_case(b"UTC")
        || tz_part.eq_ignore_ascii_case(b"GMT")
    {
        return Some(Utc.from_utc_datetime(&naive));
    }
    if let Some(secs) = parse_fixed_offset(tz_part) {
        let offset = FixedOffset::east_opt(secs)?;
        return Some(
            offset
                .from_local_datetime(&naive)
                .single()?
                .with_timezone(&Utc),
        );
    }
    if let Ok(name) = std::str::from_utf8(tz_part)
        && let Ok(tz) = name.parse::<Tz>()
    {
        return SiteZone::Named(tz).local_to_utc(naive);
    }
    None
}

/// wp-includes/formatting.php::get_gmt_from_date.
/// Parses `date_string` in `wp_timezone`, converts to UTC, and formats with `format`.
/// Invalid date strings fall back to `gmdate($format, 0)`.
pub fn get_gmt_from_date(
    date_string: &[u8],
    format: &str,
    wp_timezone: SiteZone,
) -> Option<Vec<u8>> {
    let utc = match parse_iso8601_to_utc(date_string, wp_timezone) {
        Some(dt) => dt,
        None => DateTime::UNIX_EPOCH,
    };
    php_date_format(&utc, format).map(String::into_bytes)
}

/// wp-includes/formatting.php::get_date_from_gmt.
/// Parses `date_string` in UTC, converts to `wp_timezone`, and formats with `format`.
/// Invalid date strings fall back to `gmdate($format, 0)` (in UTC).
pub fn get_date_from_gmt(
    date_string: &[u8],
    format: &str,
    wp_timezone: SiteZone,
) -> Option<Vec<u8>> {
    let Some(utc) = parse_iso8601_to_utc(date_string, SiteZone::Fixed(0)) else {
        return php_date_format(&DateTime::UNIX_EPOCH, format).map(String::into_bytes);
    };
    match wp_timezone {
        SiteZone::Fixed(secs) => {
            let offset = FixedOffset::east_opt(secs)?;
            php_date_format(&utc.with_timezone(&offset), format).map(String::into_bytes)
        }
        SiteZone::Named(tz) => {
            php_date_format(&utc.with_timezone(&tz), format).map(String::into_bytes)
        }
    }
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let next = if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1)
    };
    let Some(next) = next else {
        return 30;
    };
    let Some(cur) = NaiveDate::from_ymd_opt(year, month, 1) else {
        return 30;
    };
    (next - cur).num_days() as u32
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

/// Formats a `chrono::DateTime` using PHP's `DateTimeInterface::format()` characters.
fn php_date_format<T: TimeZone>(dt: &DateTime<T>, format: &str) -> Option<String> {
    use std::fmt::Write;
    const WEEKDAYS_SHORT: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    const WEEKDAYS_LONG: [&str; 7] = [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ];
    const MONTHS_SHORT: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    const MONTHS_LONG: [&str; 12] = [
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

    let mut out = String::with_capacity(format.len() + 16);
    let mut chars = format.chars();
    let offset_secs = dt.offset().fix().local_minus_utc();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(next) = chars.next() {
                    out.push(next);
                } else {
                    out.push('\\');
                }
            }
            'd' => {
                let _ = write!(out, "{:02}", dt.day());
            }
            'D' => out.push_str(WEEKDAYS_SHORT[dt.weekday().num_days_from_monday() as usize]),
            'j' => {
                let _ = write!(out, "{}", dt.day());
            }
            'l' => out.push_str(WEEKDAYS_LONG[dt.weekday().num_days_from_monday() as usize]),
            'N' => {
                let _ = write!(out, "{}", dt.weekday().number_from_monday());
            }
            'S' => {
                let d = dt.day();
                let suffix = if (11..=13).contains(&(d % 100)) {
                    "th"
                } else {
                    match d % 10 {
                        1 => "st",
                        2 => "nd",
                        3 => "rd",
                        _ => "th",
                    }
                };
                out.push_str(suffix);
            }
            'w' => {
                let _ = write!(out, "{}", dt.weekday().num_days_from_sunday());
            }
            'z' => {
                let _ = write!(out, "{}", dt.ordinal0());
            }
            'W' => {
                let _ = write!(out, "{:02}", dt.iso_week().week());
            }
            'F' => out.push_str(MONTHS_LONG[dt.month0() as usize]),
            'm' => {
                let _ = write!(out, "{:02}", dt.month());
            }
            'M' => out.push_str(MONTHS_SHORT[dt.month0() as usize]),
            'n' => {
                let _ = write!(out, "{}", dt.month());
            }
            't' => {
                let _ = write!(out, "{}", days_in_month(dt.year(), dt.month()));
            }
            'L' => out.push(if is_leap_year(dt.year()) { '1' } else { '0' }),
            'o' => {
                let _ = write!(out, "{:04}", dt.iso_week().year());
            }
            'Y' => {
                let _ = write!(out, "{:04}", dt.year());
            }
            'y' => {
                let _ = write!(out, "{:02}", dt.year().rem_euclid(100));
            }
            'a' => out.push_str(if dt.hour() < 12 { "am" } else { "pm" }),
            'A' => out.push_str(if dt.hour() < 12 { "AM" } else { "PM" }),
            'g' => {
                let h = dt.hour() % 12;
                let _ = write!(out, "{}", if h == 0 { 12 } else { h });
            }
            'G' => {
                let _ = write!(out, "{}", dt.hour());
            }
            'h' => {
                let h = dt.hour() % 12;
                let _ = write!(out, "{:02}", if h == 0 { 12 } else { h });
            }
            'H' => {
                let _ = write!(out, "{:02}", dt.hour());
            }
            'i' => {
                let _ = write!(out, "{:02}", dt.minute());
            }
            's' => {
                let _ = write!(out, "{:02}", dt.second());
            }
            'O' => {
                let sign = if offset_secs < 0 { '-' } else { '+' };
                let abs = offset_secs.abs();
                let _ = write!(out, "{sign}{:02}{:02}", abs / 3600, (abs % 3600) / 60);
            }
            'P' => {
                let sign = if offset_secs < 0 { '-' } else { '+' };
                let abs = offset_secs.abs();
                let _ = write!(out, "{sign}{:02}:{:02}", abs / 3600, (abs % 3600) / 60);
            }
            'p' => {
                if offset_secs == 0 {
                    out.push('Z');
                } else {
                    let sign = if offset_secs < 0 { '-' } else { '+' };
                    let abs = offset_secs.abs();
                    let _ = write!(out, "{sign}{:02}:{:02}", abs / 3600, (abs % 3600) / 60);
                }
            }
            'Z' => {
                let _ = write!(out, "{offset_secs}");
            }
            'c' => {
                out.push_str(&php_date_format(dt, "Y-m-d\\TH:i:sP")?);
            }
            'r' => {
                out.push_str(&php_date_format(dt, "D, d M Y H:i:s O")?);
            }
            'U' => {
                let _ = write!(out, "{}", dt.timestamp());
            }
            c if c.is_ascii_alphabetic() => return None,
            c => out.push(c),
        }
    }
    Some(out)
}

fn is_php_numeric(value: &Value) -> bool {
    match value {
        Value::Int(_) | Value::Float(_) => true,
        Value::String(s) => {
            let trimmed = wprs_php::functions::trim_default(s);
            if trimmed.is_empty() {
                return false;
            }
            std::str::from_utf8(trimmed)
                .ok()
                .is_some_and(|t| t.parse::<f64>().is_ok_and(f64::is_finite))
        }
        _ => false,
    }
}

fn value_to_bytes_lossy(value: &Value) -> Vec<u8> {
    match value {
        Value::Null => Vec::new(),
        Value::Bool(true) => b"1".to_vec(),
        Value::Bool(false) => Vec::new(),
        Value::Int(n) => n.to_string().into_bytes(),
        Value::Float(f) => format!("{f}").into_bytes(),
        Value::String(s) => s.clone(),
        Value::Array(_) => b"Array".to_vec(),
        Value::Object { .. } => Vec::new(),
    }
}

/// wp-includes/functions.php::wp_timezone_string().
pub fn wp_timezone_string(timezone_string: &Value, gmt_offset: &Value) -> Vec<u8> {
    if timezone_string.to_bool() {
        return value_to_bytes_lossy(timezone_string);
    }
    let offset = gmt_offset.to_float();
    let hours = offset.trunc() as i64;
    let minutes = offset - (hours as f64);
    let sign = if offset < 0.0 { '-' } else { '+' };
    let abs_hour = hours.abs();
    let abs_mins = (minutes * 60.0).abs().trunc() as i64;
    format!("{sign}{abs_hour:02}:{abs_mins:02}").into_bytes()
}

/// wp-includes/functions.php::get_weekstartend( $mysqlstring, $start_of_week = '' ).
pub fn get_weekstartend(
    mysqlstring: &[u8],
    start_of_week: &Value,
    default_start_of_week: i64,
) -> wprs_php::PhpArray {
    let slice_int = |start: usize, len: usize| -> i32 {
        if start >= mysqlstring.len() {
            return 0;
        }
        let end = (start + len).min(mysqlstring.len());
        let s = &mysqlstring[start..end];
        Value::String(s.to_vec()).to_int() as i32
    };
    let year = slice_int(0, 4);
    let month = slice_int(5, 2);
    let day_num = slice_int(8, 2);

    // Match PHP mktime(0, 0, 0, $month, $day, $year) in UTC.
    let mut y = year;
    let mut m = month;
    while m <= 0 {
        m += 12;
        y -= 1;
    }
    while m > 12 {
        m -= 12;
        y += 1;
    }
    let base = NaiveDate::from_ymd_opt(y, m as u32, 1)
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(1970, 1, 1).unwrap());
    let target = base + chrono::Duration::days(i64::from(day_num) - 1);
    let day_ts = target.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();

    let mut weekday = i64::from(target.weekday().num_days_from_sunday());
    let sow = if is_php_numeric(start_of_week) {
        start_of_week.to_int()
    } else {
        default_start_of_week
    };
    if weekday < sow {
        weekday += 7;
    }
    let start = day_ts - DAY_IN_SECONDS * (weekday - sow);
    let end = start + WEEK_IN_SECONDS - 1;

    let mut out = wprs_php::PhpArray::new();
    out.insert(
        wprs_php::Key::from_bytes(b"start".to_vec()),
        Value::Int(start),
    );
    out.insert(wprs_php::Key::from_bytes(b"end".to_vec()), Value::Int(end));
    out
}

/// wp-includes/functions.php::wp_maybe_decline_date( $date, $format = '' ).
pub fn wp_maybe_decline_date(
    date: &[u8],
    format: &[u8],
    decline_on: bool,
    months: &[(&str, &str)],
) -> Vec<u8> {
    if !decline_on {
        return date.to_vec();
    }
    let mut out = date.to_vec();

    let decline_first = if !format.is_empty() {
        wprs_php::pcre::preg_match(b"#[dj]\\.? F#", format)
            .ok()
            .flatten()
            .is_some()
    } else {
        wprs_php::pcre::preg_match(b"#\\b\\d{1,2}\\.? [^\\d ]+\\b#u", &out)
            .ok()
            .flatten()
            .is_some()
    };
    if decline_first {
        for &(month, genitive) in months {
            let pat = format!("# {}\\b#u", pcre_quote(month, '#'));
            let rep = format!(" {genitive}");
            if let Ok((replaced, _)) =
                wprs_php::pcre::preg_replace(pat.as_bytes(), rep.as_bytes(), &out, None)
            {
                out = replaced;
            }
        }
    }

    let decline_second = if !format.is_empty() {
        wprs_php::pcre::preg_match(b"#F [dj]#", format)
            .ok()
            .flatten()
            .is_some()
    } else {
        let trimmed = wprs_php::functions::trim_default(&out);
        wprs_php::pcre::preg_match(b"#\\b[^\\d ]+ \\d{1,2}(st|nd|rd|th)?\\b#u", trimmed)
            .ok()
            .flatten()
            .is_some()
    };
    if decline_second {
        for &(month, genitive) in months {
            let pat = format!(
                "#\\b{} (\\d{{1,2}})(st|nd|rd|th)?([-\u{2013}]\\d{{1,2}})?(st|nd|rd|th)?\\b#u",
                pcre_quote(month, '#')
            );
            let rep = format!("$1$3 {genitive}");
            if let Ok((replaced, _)) =
                wprs_php::pcre::preg_replace(pat.as_bytes(), rep.as_bytes(), &out, None)
            {
                out = replaced;
            }
        }
    }
    out
}

fn pcre_quote(s: &str, delim: char) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(
            c,
            '.' | '\\'
                | '+'
                | '*'
                | '?'
                | '['
                | '^'
                | ']'
                | '$'
                | '('
                | ')'
                | '{'
                | '}'
                | '='
                | '!'
                | '<'
                | '>'
                | '|'
                | ':'
                | '-'
        ) || c == delim
        {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn format_utc_in_zone(utc: DateTime<Utc>, format: &str, zone: SiteZone) -> Option<String> {
    match zone {
        SiteZone::Fixed(secs) => {
            let offset = FixedOffset::east_opt(secs)?;
            php_date_format(&utc.with_timezone(&offset), format)
        }
        SiteZone::Named(tz) => php_date_format(&utc.with_timezone(&tz), format),
    }
}

fn offset_at_utc(utc: DateTime<Utc>, zone: SiteZone) -> i32 {
    match zone {
        SiteZone::Fixed(secs) => secs,
        SiteZone::Named(tz) => utc.with_timezone(&tz).offset().fix().local_minus_utc(),
    }
}

/// wp-includes/functions.php::wp_date( $format, $timestamp = null, $timezone = null ).
pub fn wp_date<C: HookContext>(
    ctx: &mut C,
    format: &[u8],
    timestamp: &Value,
    timezone: Option<SiteZone>,
    site_zone: SiteZone,
    now: impl FnOnce() -> i64,
) -> Value {
    let ts = if matches!(timestamp, Value::Null) {
        now()
    } else if is_php_numeric(timestamp) {
        timestamp.to_int()
    } else {
        return Value::Bool(false);
    };
    let tz = timezone.unwrap_or(site_zone);
    let Some(utc) = DateTime::from_timestamp(ts, 0) else {
        return Value::Bool(false);
    };
    let fmt_bytes =
        match wprs_php::pcre::preg_replace(b"/(?<!\\\\)r/", b"D, d M Y H:i:s O", format, None) {
            Ok((replaced, _)) => replaced,
            Err(_) => format.to_vec(),
        };
    let fmt_str = std::str::from_utf8(&fmt_bytes).unwrap_or("");
    let formatted = format_utc_in_zone(utc, fmt_str, tz).unwrap_or_default();
    let date_val = Value::String(formatted.into_bytes());
    apply_filters(
        ctx,
        "wp_date",
        date_val,
        &[Value::String(fmt_bytes), Value::Int(ts), Value::Null],
    )
}

/// wp-includes/functions.php::date_i18n( $format, $timestamp_with_offset = false, $gmt = false ).
pub fn date_i18n<C: HookContext>(
    ctx: &mut C,
    format: &[u8],
    timestamp_with_offset: &Value,
    gmt: bool,
    site_zone: SiteZone,
    gmt_offset: f64,
    now: impl FnOnce() -> i64,
) -> Value {
    let now_ts = now();
    let (ts, ts_val) = if is_php_numeric(timestamp_with_offset) {
        (
            timestamp_with_offset.to_int(),
            timestamp_with_offset.clone(),
        )
    } else {
        let computed = if gmt {
            now_ts
        } else {
            now_ts + (gmt_offset * (HOUR_IN_SECONDS as f64)).trunc() as i64
        };
        (computed, Value::Int(computed))
    };

    let date = if format == b"U" {
        ts_val.clone()
    } else if gmt && matches!(timestamp_with_offset, Value::Bool(false)) {
        wp_date(
            ctx,
            format,
            &Value::Int(now_ts),
            Some(SiteZone::Fixed(0)),
            site_zone,
            || now_ts,
        )
    } else if matches!(timestamp_with_offset, Value::Bool(false)) {
        wp_date(ctx, format, &Value::Int(now_ts), None, site_zone, || now_ts)
    } else {
        let utc_from_offset = DateTime::from_timestamp(ts, 0).unwrap_or(DateTime::UNIX_EPOCH);
        let naive = utc_from_offset.naive_utc();
        let real_utc = site_zone
            .local_to_utc(naive)
            .unwrap_or(DateTime::UNIX_EPOCH);
        wp_date(
            ctx,
            format,
            &Value::Int(real_utc.timestamp()),
            Some(site_zone),
            site_zone,
            || now_ts,
        )
    };

    apply_filters(
        ctx,
        "date_i18n",
        date,
        &[Value::String(format.to_vec()), ts_val, Value::Bool(gmt)],
    )
}

/// wp-includes/functions.php::mysql2date( $format, $date, $translate = true ).
pub fn mysql2date<C: HookContext>(
    ctx: &mut C,
    format: &[u8],
    date: &[u8],
    translate: bool,
    site_zone: SiteZone,
) -> Value {
    if date.is_empty() || date == b"0" {
        return Value::Bool(false);
    }
    let Some(utc) = parse_iso8601_to_utc(date, site_zone) else {
        return Value::Bool(false);
    };
    if format == b"G" || format == b"U" {
        let offset = i64::from(offset_at_utc(utc, site_zone));
        return Value::Int(utc.timestamp() + offset);
    }
    if translate {
        return wp_date(
            ctx,
            format,
            &Value::Int(utc.timestamp()),
            Some(site_zone),
            site_zone,
            || 0,
        );
    }
    let fmt_str = std::str::from_utf8(format).unwrap_or("");
    match format_utc_in_zone(utc, fmt_str, site_zone) {
        Some(s) => Value::String(s.into_bytes()),
        None => Value::Bool(false),
    }
}

/// wp-includes/functions.php::current_time( $type, $gmt = false ).
pub fn current_time(
    kind: &[u8],
    gmt: bool,
    site_zone: SiteZone,
    gmt_offset: f64,
    now: i64,
) -> Value {
    if kind == b"timestamp" || kind == b"U" {
        let ts = if gmt {
            now
        } else {
            now + (gmt_offset * (HOUR_IN_SECONDS as f64)).trunc() as i64
        };
        return Value::Int(ts);
    }
    let fmt = if kind == b"mysql" {
        "Y-m-d H:i:s"
    } else {
        std::str::from_utf8(kind).unwrap_or("")
    };
    let tz = if gmt { SiteZone::Fixed(0) } else { site_zone };
    let utc = DateTime::from_timestamp(now, 0).unwrap_or(DateTime::UNIX_EPOCH);
    let formatted = format_utc_in_zone(utc, fmt, tz).unwrap_or_default();
    Value::String(formatted.into_bytes())
}

/// wp-includes/functions.php::wp_timezone().
/// Returns `(timezone_name, SiteZone)` matching `new DateTimeZone( wp_timezone_string() )`.
pub fn wp_timezone(timezone_string: &Value, gmt_offset: &Value) -> (Vec<u8>, Option<SiteZone>) {
    let tz_bytes = wp_timezone_string(timezone_string, gmt_offset);
    let tz_str = std::str::from_utf8(&tz_bytes).unwrap_or("");
    let zone = if let Ok(tz) = tz_str.parse::<Tz>() {
        Some(SiteZone::Named(tz))
    } else {
        parse_fixed_offset(&tz_bytes).map(SiteZone::Fixed)
    };
    (tz_bytes, zone)
}

/// wp-includes/functions.php::current_datetime().
/// Returns `(timezone_name, utc_offset_seconds, unix_timestamp)`.
pub fn current_datetime(
    timezone_string: &Value,
    gmt_offset: &Value,
    now_unix: i64,
) -> Option<(Vec<u8>, i32, i64)> {
    let (name, zone) = wp_timezone(timezone_string, gmt_offset);
    let utc = DateTime::from_timestamp(now_unix, 0)?;
    let offset = zone?.offset_at(utc)?;
    Some((name, offset, now_unix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timezone_offsets() {
        assert_eq!(iso8601_timezone_to_offset(b"Z"), Value::Int(0));
        assert_eq!(iso8601_timezone_to_offset(b"+0200"), Value::Int(7200));
        assert_eq!(iso8601_timezone_to_offset(b"-0500"), Value::Int(-18000));
        assert_eq!(iso8601_timezone_to_offset(b"+0530"), Value::Float(19800.0));
        assert_eq!(iso8601_timezone_to_offset(b"-0330"), Value::Float(-12600.0));
    }

    #[test]
    fn iso8601_conversion() {
        let ny = SiteZone::Named(chrono_tz::America::New_York);
        assert_eq!(
            iso8601_to_datetime(b"20240115T12:30:45Z", b"user", ny),
            Value::String(b"2024-01-15 07:30:45".to_vec())
        );
        assert_eq!(
            iso8601_to_datetime(b"20240115T12:30:45-0500", b"gmt", ny),
            Value::String(b"2024-01-15 17:30:45".to_vec())
        );
        assert_eq!(
            iso8601_to_datetime(b"2024-07-15T12:00:00", b"gmt", ny),
            Value::String(b"2024-07-15 16:00:00".to_vec())
        );
        assert_eq!(
            iso8601_to_datetime(b"not-a-date", b"user", ny),
            Value::Bool(false)
        );
        assert_eq!(
            iso8601_to_datetime(b"2024-01-15T12:00:00Z", b"invalid", ny),
            Value::Bool(false)
        );
    }
}
