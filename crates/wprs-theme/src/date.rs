//! Date formats and site timezone resolution needed by post-date blocks.
use crate::{ThemeContext, ThemeError};
use chrono::{DateTime, FixedOffset, NaiveDateTime, Offset, TimeZone};
use chrono_tz::Tz;
use wprs_php::Value;

fn unsupported<T>(part: &str) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}
fn option<C: ThemeContext>(ctx: &mut C, name: &str) -> Result<String, ThemeError> {
    match wprs_options::get(ctx, name, None)? {
        Value::String(s) => String::from_utf8(s)
            .map_err(|_| ThemeError::Unsupported("non-UTF8 date setting".into())),
        Value::Int(n) => Ok(n.to_string()),
        Value::Float(n) => Ok(n.to_string()),
        Value::Bool(false) => Ok(String::new()),
        _ => unsupported("non-scalar date setting"),
    }
}
fn offset<C: ThemeContext>(ctx: &mut C, local: NaiveDateTime) -> Result<FixedOffset, ThemeError> {
    let name = option(ctx, "timezone_string")?;
    if !name.is_empty() {
        if let Ok(zone) = name.parse::<Tz>() {
            return zone
                .offset_from_local_datetime(&local)
                .single()
                .map(|o| o.fix())
                .ok_or_else(|| {
                    ThemeError::Unsupported("ambiguous/nonexistent local post datetime".into())
                });
        }
        return unsupported("invalid site timezone identifier");
    }
    let hours: f64 = option(ctx, "gmt_offset")?
        .parse()
        .map_err(|_| ThemeError::Unsupported("invalid GMT offset".into()))?;
    if !hours.is_finite() {
        return unsupported("non-finite GMT offset");
    }
    FixedOffset::east_opt((hours * 3600.0) as i32)
        .ok_or_else(|| ThemeError::Unsupported("site GMT offset outside range".into()))
}
pub fn post_datetime<C: ThemeContext>(
    ctx: &mut C,
    local: &[u8],
) -> Result<DateTime<FixedOffset>, ThemeError> {
    let local = std::str::from_utf8(local)
        .map_err(|_| ThemeError::Unsupported("invalid post date UTF-8".into()))?;
    let local = NaiveDateTime::parse_from_str(local, "%Y-%m-%d %H:%M:%S")
        .map_err(|_| ThemeError::Unsupported("zero/invalid post datetime".into()))?;
    offset(ctx, local)?
        .from_local_datetime(&local)
        .single()
        .ok_or_else(|| ThemeError::Unsupported("invalid post timezone offset".into()))
}
pub fn site_datetime<C: ThemeContext>(
    ctx: &mut C,
    input: &str,
) -> Result<DateTime<FixedOffset>, ThemeError> {
    let datetime = DateTime::parse_from_rfc3339(input)
        .map_err(|_| ThemeError::Unsupported("post-date datetime outside RFC3339".into()))?;
    let name = option(ctx, "timezone_string")?;
    if !name.is_empty() {
        let zone: Tz = name
            .parse()
            .map_err(|_| ThemeError::Unsupported("invalid site timezone identifier".into()))?;
        return Ok(datetime.with_timezone(&zone).fixed_offset());
    }
    Ok(datetime.with_timezone(&offset(ctx, datetime.naive_local())?))
}
/// Localized `wp_date()` formatting using `WP_Locale` calendar names from `wprs-i18n`.
pub fn format<C: ThemeContext>(
    ctx: &mut C,
    date: &DateTime<FixedOffset>,
    pattern: &str,
) -> Result<String, ThemeError> {
    use chrono::{Datelike, Timelike};
    let loaded = wprs_feeds::i18n::loaded_locale(ctx)?;
    let loc = &loaded.wp_locale;
    let weekday = date.weekday().num_days_from_sunday() as usize;
    let month = date.month();
    let is_pm = date.hour() >= 12;

    let mut out = String::new();
    let mut chars = pattern.chars();
    while let Some(ch) = chars.next() {
        let format = match ch {
            '\\' => {
                if let Some(escaped) = chars.next() {
                    out.push(escaped);
                }
                continue;
            }
            'd' => "%d",
            'j' => "%-d",
            'D' => {
                out.push_str(loc.get_weekday_abbrev(weekday));
                continue;
            }
            'l' => {
                out.push_str(loc.get_weekday(weekday));
                continue;
            }
            'F' => {
                out.push_str(loc.get_month(month));
                continue;
            }
            'M' => {
                out.push_str(loc.get_month_abbrev(month));
                continue;
            }
            'm' => "%m",
            'n' => "%-m",
            'Y' => "%Y",
            'y' => "%y",
            'H' => "%H",
            'G' => "%-H",
            'h' => "%I",
            'g' => "%-I",
            'i' => "%M",
            's' => "%S",
            'a' => {
                out.push_str(loc.get_meridiem(if is_pm { "pm" } else { "am" }));
                continue;
            }
            'A' => {
                out.push_str(loc.get_meridiem(if is_pm { "PM" } else { "AM" }));
                continue;
            }
            'P' => "%:z",
            'O' => "%z",
            'U' => "%s",
            'c' => "%Y-%m-%dT%H:%M:%S%:z",
            'r' => {
                out.push_str(loc.get_weekday_abbrev(weekday));
                out.push_str(", ");
                out.push_str(&date.format("%d ").to_string());
                out.push_str(loc.get_month_abbrev(month));
                out.push_str(&date.format(" %Y %H:%M:%S %z").to_string());
                continue;
            }
            'S' => {
                // English ordinal suffix of the day of the month.
                use chrono::Datelike;
                let day = date.day();
                out.push_str(match (day % 10, day) {
                    (_, 11..=13) => "th",
                    (1, _) => "st",
                    (2, _) => "nd",
                    (3, _) => "rd",
                    _ => "th",
                });
                continue;
            }
            'N' => "%u",
            'w' => "%w",
            'W' => "%V",
            'o' => "%G",
            'z' => {
                use chrono::Datelike;
                out.push_str(&date.ordinal0().to_string());
                continue;
            }
            't' => {
                use chrono::Datelike;
                let (year, month) = (date.year(), date.month());
                let next = if month == 12 {
                    chrono::NaiveDate::from_ymd_opt(year + 1, 1, 1)
                } else {
                    chrono::NaiveDate::from_ymd_opt(year, month + 1, 1)
                };
                let days = next
                    .and_then(|next| next.pred_opt())
                    .map_or(0, |last| last.day());
                out.push_str(&days.to_string());
                continue;
            }
            'L' => {
                out.push(if date.date_naive().leap_year() {
                    '1'
                } else {
                    '0'
                });
                continue;
            }
            c if c.is_ascii_alphabetic() => return unsupported("post-date format character"),
            c => {
                out.push(c);
                continue;
            }
        };
        out.push_str(&date.format(format).to_string());
    }
    Ok(out)
}
pub fn date_format<C: ThemeContext>(ctx: &mut C) -> Result<String, ThemeError> {
    option(ctx, "date_format")
}

/// functions.php::current_time( 'mysql', $gmt ) at the request time.
pub fn current_time_mysql<C: ThemeContext>(ctx: &mut C, gmt: bool) -> Result<String, ThemeError> {
    let now = ctx.request_time()?;
    let utc = DateTime::from_timestamp(now, 0)
        .ok_or_else(|| ThemeError::Unsupported("request time outside range".into()))?;
    if gmt {
        return Ok(utc.format("%Y-%m-%d %H:%M:%S").to_string());
    }
    let local = site_datetime(ctx, &utc.to_rfc3339())?;
    Ok(local.format("%Y-%m-%d %H:%M:%S").to_string())
}

/// functions.php::mysql2date( 'U', $date, false ): getTimestamp() plus the
/// site offset at that moment, i.e. the wall-clock fields read as UTC.
pub fn mysql_to_unix<C: ThemeContext>(ctx: &mut C, date: &[u8]) -> Result<i64, ThemeError> {
    let local = post_datetime(ctx, date)?;
    Ok(local.naive_local().and_utc().timestamp())
}
