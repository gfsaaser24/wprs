//! wp-includes/class-wp-date-query.php: WP_Date_Query for a single site,
//! with the helpers it calls (_wp_mysql_week, wp_checkdate, current_time,
//! wp_timezone and the date_create() forms build_mysql_datetime reaches).
//!
//! Refused explicitly (QueryError::Unsupported):
//! - inputs on which PHP raises a TypeError (non-numeric `year` values that
//!   reach mktime(), array or non-string columns, array relations, a
//!   non-array `date_query_valid_columns` result);
//! - date_create() strings other than the REST date-time shape
//!   with its variants (`YYYY-M[M]-D[D][[Tt ]HH:MM[:SS[.frac]][Z|z|±HH[:MM]]]`)
//!   and `@<timestamp>`:
//!   relative formats ("yesterday", "-1 week") and PHP's many other
//!   free-form formats are not reproduced;
//! - local times inside a daylight-saving gap of a named site time zone;
//! - years and months outside ±1,000,000,000 in mktime()-style arithmetic;
//! - floats that PHP would convert to integers outside the 64-bit range;
//! - columns containing `%` together with a table qualifier (wpdb's
//!   per-request placeholder escape would be embedded in the column);
//! - `_doing_it_wrong` notices when `doing_it_wrong_run` has callbacks on a
//!   non-English site, or when `gettext` is hooked (translation of the
//!   notice text is not ported).
use crate::{QueryContext, QueryError, key, quote, sql_text, text};
use chrono::{NaiveDate, NaiveDateTime, Offset, TimeZone};
use chrono_tz::Tz;
use wprs_hooks::{apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

const TIME_KEYS: [&str; 14] = [
    "after",
    "before",
    "year",
    "month",
    "monthnum",
    "week",
    "w",
    "dayofyear",
    "day",
    "dayofweek",
    "dayofweek_iso",
    "hour",
    "minute",
    "second",
];
const COMPARES: [&str; 10] = [
    "=",
    "!=",
    ">",
    ">=",
    "<",
    "<=",
    "IN",
    "NOT IN",
    "BETWEEN",
    "NOT BETWEEN",
];
/// A byte sequence esc_sql() can never produce (it escapes NUL), standing in
/// for wpdb's random per-request placeholder escape of `%`.
const PLACEHOLDER: &[u8] = b"\0%\0";

fn unsupported<T>(part: &'static str) -> Result<T, QueryError> {
    Err(QueryError::Unsupported(part))
}
fn get<'a>(array: &'a PhpArray, name: &str) -> Option<&'a Value> {
    array.get(&key(name))
}
/// PHP isset() on an array element.
fn isset(array: &PhpArray, name: &str) -> bool {
    get(array, name).is_some_and(|v| !matches!(v, Value::Null))
}
/// PHP empty().
fn empty(value: Option<&Value>) -> bool {
    match value {
        None => true,
        Some(value) => !value.to_bool(),
    }
}
/// PHP is_numeric().
pub(crate) fn is_numeric(value: &Value) -> bool {
    match value {
        Value::Int(_) | Value::Float(_) => true,
        Value::String(_) => value.numeric_value().is_some(),
        _ => false,
    }
}
/// The numeric value of an is_numeric() value as a float (comparisons).
fn number(value: &Value) -> f64 {
    match value.numeric_value() {
        Some(Value::Int(n)) => n as f64,
        Some(Value::Float(f)) => f,
        _ => 0.0,
    }
}
fn key_is_numeric(key: &Key) -> bool {
    match key {
        Key::Int(_) => true,
        Key::String(s) => Value::String(s.clone()).numeric_value().is_some(),
    }
}
fn key_name(key: &Key) -> Option<&[u8]> {
    match key {
        Key::String(s) => Some(s),
        Key::Int(_) => None,
    }
}
fn is_time_key(key: &Key) -> bool {
    key_name(key).is_some_and(|name| TIME_KEYS.iter().any(|t| t.as_bytes() == name))
}
/// PHP (string) for scalars; arrays become "Array" (with a warning).
fn php_str(value: &Value) -> Vec<u8> {
    match value {
        Value::String(s) => s.clone(),
        Value::Array(_) => b"Array".to_vec(),
        Value::Object { .. } => b"Object".to_vec(),
        scalar => wprs_php::encode_stored(scalar).unwrap_or_default(),
    }
}
/// PHP (int) for values whose conversion this port reproduces exactly.
fn php_int(value: &Value) -> Result<i64, QueryError> {
    if let Value::Float(f) = value
        && !(f.is_finite() && f.abs() < 9.2e18)
    {
        return unsupported("float to integer conversions outside the 64-bit range");
    }
    Ok(value.to_int())
}

// ---------------------------------------------------------------------------
// Calendar arithmetic (proleptic Gregorian, as timelib computes it).

const YEAR_LIMIT: i64 = 1_000_000_000;

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}
fn is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}
fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        2 if is_leap(y) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}
/// mktime()'s two-digit year mapping.
fn mktime_year(year: i64) -> Result<i64, QueryError> {
    let year = match year {
        0..=69 => year + 2000,
        70..=100 => year + 1900,
        _ => year,
    };
    if year.abs() > YEAR_LIMIT {
        return unsupported("mktime years outside the modelled range");
    }
    Ok(year)
}
/// mktime( 0, 0, 0, $month, 1, $year ) normalised to (year, month 1..12).
fn normalise_month(year: i64, month: i64) -> Result<(i64, i64), QueryError> {
    let year = mktime_year(year)?;
    if month.abs() > YEAR_LIMIT {
        return unsupported("mktime months outside the modelled range");
    }
    let total = year * 12 + (month - 1);
    Ok((total.div_euclid(12), total.rem_euclid(12) + 1))
}
/// gmdate( 'W', mktime( 0, 0, 0, 12, 28, $year ) ) for a mapped year.
fn iso_weeks(year: i64) -> i64 {
    // Monday = 0.
    let weekday = |days: i64| (days + 3).rem_euclid(7);
    let jan1 = weekday(days_from_civil(year, 1, 1));
    if jan1 == 3 || (is_leap(year) && jan1 == 2) {
        53
    } else {
        52
    }
}
/// DateTime::format( 'Y-m-d H:i:s' ) of broken-down wall time.
fn format_datetime(seconds_since_epoch_wall: i64) -> String {
    let days = seconds_since_epoch_wall.div_euclid(86_400);
    let secs = seconds_since_epoch_wall.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    let year = if y < 0 {
        format!("-{:04}", -y)
    } else {
        format!("{y:04}")
    };
    format!(
        "{year}-{m:02}-{d:02} {:02}:{:02}:{:02}",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    )
}

// ---------------------------------------------------------------------------
// Site time zone (wp_timezone) and the request's current time.

enum SiteZone {
    Named(Tz),
    Fixed(i64),
}
/// wp_timezone(): the timezone_string option, else the gmt_offset as ±HH:MM.
fn wp_timezone<C: QueryContext>(ctx: &mut C) -> Result<SiteZone, QueryError> {
    let name = wprs_options::get(ctx, "timezone_string", None)?;
    if name.to_bool() {
        let Value::String(name) = name else {
            return unsupported("non-string timezone_string");
        };
        return match std::str::from_utf8(&name).ok().and_then(|n| n.parse().ok()) {
            Some(zone) => Ok(SiteZone::Named(zone)),
            None => unsupported("site time zones chrono-tz does not name"),
        };
    }
    // (float) get_option( 'gmt_offset' ), then sprintf( '%s%02d:%02d' ).
    let offset = match wprs_options::get(ctx, "gmt_offset", None)? {
        Value::Float(f) => f,
        Value::Int(n) => n as f64,
        Value::String(s) => number(&Value::String(s.clone())),
        Value::Bool(b) => f64::from(u8::from(b)),
        Value::Null => 0.0,
        _ => return unsupported("non-scalar gmt_offset"),
    };
    if !offset.is_finite() || offset.abs() > 99.0 {
        return unsupported("gmt_offset outside the modelled range");
    }
    let hours = offset.trunc() as i64;
    let minutes = ((offset - hours as f64) * 60.0).abs().trunc() as i64;
    let sign = if offset < 0.0 { -1 } else { 1 };
    Ok(SiteZone::Fixed(sign * (hours.abs() * 3600 + minutes * 60)))
}
impl SiteZone {
    /// Wall-clock seconds for a UTC instant.
    fn wall(&self, utc: i64) -> Result<i64, QueryError> {
        match self {
            Self::Fixed(offset) => Ok(utc + offset),
            Self::Named(zone) => {
                let Some(instant) = chrono::DateTime::from_timestamp(utc, 0) else {
                    return unsupported("timestamps outside the modelled range");
                };
                let offset = zone
                    .offset_from_utc_datetime(&instant.naive_utc())
                    .fix()
                    .local_minus_utc();
                Ok(utc + i64::from(offset))
            }
        }
    }
    /// Whether a wall-clock time exists in the zone (not in a DST gap).
    fn exists(&self, wall: i64) -> Result<bool, QueryError> {
        match self {
            Self::Fixed(_) => Ok(true),
            Self::Named(zone) => {
                let days = wall.div_euclid(86_400);
                let secs = wall.rem_euclid(86_400);
                let (y, m, d) = civil_from_days(days);
                let Some(naive) = i32::try_from(y)
                    .ok()
                    .and_then(|y| NaiveDate::from_ymd_opt(y, m as u32, d as u32))
                    .and_then(|date| date.and_hms_opt(0, 0, 0))
                    .map(|dt: NaiveDateTime| dt + chrono::Duration::seconds(secs))
                else {
                    return unsupported("dates outside the modelled range");
                };
                Ok(!matches!(
                    zone.from_local_datetime(&naive),
                    chrono::LocalResult::None
                ))
            }
        }
    }
}
/// The request's time() (seconds since the epoch).
fn now<C: QueryContext>(ctx: &mut C) -> Result<i64, QueryError> {
    ctx.query_time()
}
/// current_time( 'Y' ).
fn current_year<C: QueryContext>(ctx: &mut C) -> Result<i64, QueryError> {
    let zone = wp_timezone(ctx)?;
    let wall = zone.wall(now(ctx)?)?;
    Ok(civil_from_days(wall.div_euclid(86_400)).0)
}

// ---------------------------------------------------------------------------
// Helpers from functions.php.

/// functions.php::_wp_mysql_week.
pub(crate) fn mysql_week<C: QueryContext>(ctx: &mut C, column: &str) -> Result<String, QueryError> {
    let start_of_week = wprs_options::get(ctx, "start_of_week", None)?.to_int();
    Ok(match start_of_week {
        1 => format!("WEEK( {column}, 1 )"),
        2..=6 => format!("WEEK( DATE_SUB( {column}, INTERVAL {start_of_week} DAY ), 0 )"),
        _ => format!("WEEK( {column}, 0 )"),
    })
}

/// functions.php::wp_checkdate with already integer-cast values.
pub fn wp_checkdate<C: QueryContext>(
    ctx: &mut C,
    month: i64,
    day: i64,
    year: i64,
    source_date: &[u8],
) -> bool {
    // PHP checkdate().
    let checkdate = (1..=12).contains(&month)
        && (1..=32767).contains(&year)
        && day >= 1
        && day <= days_in_month(year, month);
    apply_filters(
        ctx,
        "wp_checkdate",
        Value::Bool(checkdate),
        &[Value::String(source_date.to_vec())],
    )
    .to_bool()
}

/// esc_html() of any value; arrays convert to "Array" as PHP's string cast does.
fn esc_html_any<C: QueryContext>(ctx: &mut C, value: &Value) -> Result<Vec<u8>, QueryError> {
    let escaped = match value {
        Value::Array(_) | Value::Object { .. } => apply_filters(
            ctx,
            "esc_html",
            text(&php_str(value)),
            std::slice::from_ref(value),
        ),
        Value::Float(f) if !f.is_finite() => {
            return unsupported("non-finite floats in date query notices");
        }
        scalar => wprs_formatting::escaping::esc_html_value(ctx, scalar.clone())?,
    };
    Ok(php_str(&escaped))
}
fn code(inner: &[u8]) -> Vec<u8> {
    [b"<code>".as_slice(), inner, b"</code>"].concat()
}
/// __() for a notice string: translation is not ported, so a hooked gettext
/// filter or a translated site with an observer is refused.
fn untranslated<C: QueryContext>(ctx: &mut C) -> Result<(), QueryError> {
    for hook in ["gettext", "gettext_default"] {
        if ctx.hooks().has(hook, None, None).to_bool() {
            return unsupported("translated WP_Date_Query notices");
        }
    }
    if ctx.hooks().has("doing_it_wrong_run", None, None).to_bool() {
        let locale = wprs_options::get(ctx, "WPLANG", None)?;
        if !matches!(&locale, Value::String(s) if s.is_empty() || s == b"en_US")
            && !matches!(locale, Value::Null | Value::Bool(false))
        {
            return unsupported("translated WP_Date_Query notices");
        }
    }
    Ok(())
}
/// functions.php::_doing_it_wrong with WP_DEBUG off (the served
/// configuration defines no WP_DEBUG): only the action runs.
fn doing_it_wrong<C: QueryContext>(ctx: &mut C, message: Vec<u8>) {
    do_action(
        ctx,
        "doing_it_wrong_run",
        &[
            text(b"WP_Date_Query"),
            Value::String(message),
            text(b"4.1.0"),
        ],
    );
}

// ---------------------------------------------------------------------------
// wpdb::_escape for the column argument.

/// esc_sql(): strings and scalars are escaped as strings (with the `%`
/// placeholder escape), null becomes '', arrays are escaped recursively.
fn esc_sql_value(value: &Value) -> Value {
    match value {
        Value::Array(items) => {
            let mut out = PhpArray::new();
            for (k, v) in items.iter() {
                out.insert(k.clone(), esc_sql_value(v));
            }
            Value::Array(out)
        }
        Value::Null | Value::Object { .. } => Value::String(Vec::new()),
        scalar => {
            let escaped = wprs_db::esc_sql(&php_str(scalar));
            let mut out = Vec::with_capacity(escaped.len());
            for byte in escaped {
                if byte == b'%' {
                    out.extend_from_slice(PLACEHOLDER);
                } else {
                    out.push(byte);
                }
            }
            Value::String(out)
        }
    }
}

// ---------------------------------------------------------------------------

/// A parsed WP_Date_Query.
#[derive(Debug, Clone)]
pub struct DateQuery {
    pub queries: PhpArray,
    pub relation: &'static str,
    pub column: String,
    pub compare: Vec<u8>,
}

/// build_value()'s result: false, or an SQL fragment and its truthiness.
type Built = Option<(String, bool)>;

impl DateQuery {
    /// WP_Date_Query::__construct( $date_query, $default_column ).
    pub fn new<C: QueryContext>(
        ctx: &mut C,
        date_query: &Value,
        default_column: &str,
    ) -> Result<Self, QueryError> {
        let mut this = Self {
            queries: PhpArray::new(),
            relation: "AND",
            column: "post_date".into(),
            compare: b"=".to_vec(),
        };
        let Value::Array(input) = date_query else {
            return Ok(this);
        };
        if input.is_empty() {
            return Ok(this);
        }
        let mut date_query = input.clone();
        this.relation = if isset(&date_query, "relation") {
            sanitize_relation(get(&date_query, "relation").unwrap_or(&Value::Null))?
        } else {
            "AND"
        };
        // Support for passing time-based keys in the top level of the array.
        if !date_query
            .get(&Key::Int(0))
            .is_some_and(|v| !matches!(v, Value::Null))
        {
            let mut wrapped = PhpArray::new();
            wrapped.insert(Key::Int(0), Value::Array(date_query));
            date_query = wrapped;
        }
        let column = if !empty(get(&date_query, "column")) {
            esc_sql_value(get(&date_query, "column").unwrap_or(&Value::Null))
        } else {
            esc_sql_value(&text(default_column.as_bytes()))
        };
        date_query.insert(key("column"), column);
        this.column = this.validate_column(ctx, &text(b"post_date"))?;
        this.compare = this.get_compare(&date_query);
        this.queries = this.sanitize_query(ctx, date_query, None)?;
        Ok(this)
    }

    /// WP_Date_Query::sanitize_query.
    fn sanitize_query<C: QueryContext>(
        &self,
        ctx: &mut C,
        queries: PhpArray,
        parent: Option<&PhpArray>,
    ) -> Result<PhpArray, QueryError> {
        // Numeric keys should always have array values.
        let mut kept = PhpArray::new();
        for (k, v) in queries.iter() {
            if key_is_numeric(k) && !matches!(v, Value::Array(_)) {
                continue;
            }
            kept.insert(k.clone(), v.clone());
        }
        let mut queries = kept;
        // Each query should have a value for each default key.
        for (name, default) in [
            ("column", "post_date"),
            ("compare", "="),
            ("relation", "AND"),
        ] {
            if isset(&queries, name) {
                continue;
            }
            let inherited = parent
                .and_then(|p| get(p, name))
                .filter(|v| !matches!(v, Value::Null))
                .cloned()
                .unwrap_or_else(|| text(default.as_bytes()));
            queries.insert(key(name), inherited);
        }
        // An array `column` or `compare` is recursed into as a nested query,
        // which inherits the same array again: PHP recurses until it
        // exhausts memory.
        if ["column", "compare"]
            .iter()
            .any(|name| matches!(get(&queries, name), Some(Value::Array(_))))
        {
            return unsupported("array date query column/compare (unbounded recursion in PHP)");
        }
        if is_first_order_clause(&queries) {
            self.validate_date_values(ctx, &queries)?;
        }
        let relation = sanitize_relation(get(&queries, "relation").unwrap_or(&Value::Null))?;
        queries.insert(key("relation"), text(relation.as_bytes()));
        let mut cleaned = PhpArray::new();
        let mut next = 0i64;
        for (k, q) in queries.iter() {
            if !matches!(q, Value::Array(_)) || is_time_key(k) {
                cleaned.insert(k.clone(), q.clone());
            } else {
                let Value::Array(sub) = q else {
                    unreachable!("checked above")
                };
                let sub = self.sanitize_query(ctx, sub.clone(), Some(&queries))?;
                cleaned.insert(Key::Int(next), Value::Array(sub));
                next += 1;
            }
        }
        Ok(cleaned)
    }

    /// WP_Date_Query::get_compare.
    fn get_compare(&self, query: &PhpArray) -> Vec<u8> {
        match get(query, "compare") {
            Some(Value::String(c)) if COMPARES.iter().any(|v| v.as_bytes() == c.as_slice()) => {
                c.to_ascii_uppercase()
            }
            _ => self.compare.clone(),
        }
    }

    /// WP_Date_Query::validate_date_values.
    fn validate_date_values<C: QueryContext>(
        &self,
        ctx: &mut C,
        date_query: &PhpArray,
    ) -> Result<bool, QueryError> {
        if date_query.is_empty() {
            return Ok(false);
        }
        let mut valid = true;
        for bound in ["before", "after"] {
            if let Some(Value::Array(inner)) = get(date_query, bound) {
                valid = self.validate_date_values(ctx, inner)?;
            }
        }
        // Days per year; the year value (or the first of an array) goes
        // through mktime()'s ?int parameter.
        let year: Option<Value> = get(date_query, "year").map(|y| match y {
            Value::Array(items) => items
                .iter()
                .next()
                .map_or(Value::Bool(false), |(_, v)| v.clone()),
            other => other.clone(),
        });
        let max_days_of_year = match &year {
            Some(y) => {
                let mapped = mktime_year(self.mktime_year_arg(ctx, y)?)?;
                Value::Int(if is_leap(mapped) { 366 } else { 365 })
            }
            None => Value::Int(366),
        };
        let week_count = match &year {
            Some(y) if !matches!(y, Value::Null) => {
                let mapped = mktime_year(self.mktime_year_arg(ctx, y)?)?;
                text(iso_weeks(mapped).to_string().as_bytes())
            }
            _ => Value::Int(53),
        };
        let checks: [(&str, Value, Value); 9] = [
            ("dayofyear", Value::Int(1), max_days_of_year),
            ("dayofweek", Value::Int(1), Value::Int(7)),
            ("dayofweek_iso", Value::Int(1), Value::Int(7)),
            ("month", Value::Int(1), Value::Int(12)),
            ("week", Value::Int(1), week_count),
            ("day", Value::Int(1), Value::Int(31)),
            ("hour", Value::Int(0), Value::Int(23)),
            ("minute", Value::Int(0), Value::Int(59)),
            ("second", Value::Int(0), Value::Int(59)),
        ];
        for (name, min, max) in checks {
            let Some(value) = get(date_query, name) else {
                continue;
            };
            let values: Vec<Value> = match value {
                Value::Null => Vec::new(),
                Value::Array(items) => items.iter().map(|(_, v)| v.clone()).collect(),
                scalar => vec![scalar.clone()],
            };
            for v in values {
                let between =
                    is_numeric(&v) && number(&v) >= number(&min) && number(&v) <= number(&max);
                if !between {
                    untranslated(ctx)?;
                    let parts = [
                        code(&esc_html_any(ctx, &v)?),
                        code(&esc_html_any(ctx, &text(name.as_bytes()))?),
                        code(&esc_html_any(ctx, &min)?),
                        code(&esc_html_any(ctx, &max)?),
                    ];
                    let message = [
                        b"Invalid value ".as_slice(),
                        &parts[0],
                        b" for ",
                        &parts[1],
                        b". Expected value should be between ",
                        &parts[2],
                        b" and ",
                        &parts[3],
                        b".",
                    ]
                    .concat();
                    doing_it_wrong(ctx, message);
                    valid = false;
                }
            }
        }
        if !valid {
            return Ok(false);
        }
        let numeric = |name: &str| get(date_query, name).filter(|v| is_numeric(v)).cloned();
        let (day, month, year) = (numeric("day"), numeric("month"), numeric("year"));
        let mut message = Vec::new();
        if let (Some(day), Some(month), Some(year)) = (&day, &month, &year) {
            let source = [php_str(year), php_str(month), php_str(day)].join(&b'-');
            let ok = wp_checkdate(ctx, php_int(month)?, php_int(day)?, php_int(year)?, &source);
            if !ok {
                untranslated(ctx)?;
                let parts = [
                    code(&esc_html_any(ctx, year)?),
                    code(&esc_html_any(ctx, month)?),
                    code(&esc_html_any(ctx, day)?),
                ];
                message = [
                    b"The following values do not describe a valid date: year ".as_slice(),
                    &parts[0],
                    b", month ",
                    &parts[1],
                    b", day ",
                    &parts[2],
                    b".",
                ]
                .concat();
                valid = false;
            }
        } else if let (Some(day), Some(month)) = (&day, &month) {
            let source = [b"2012".to_vec(), php_str(month), php_str(day)].join(&b'-');
            if !wp_checkdate(ctx, php_int(month)?, php_int(day)?, 2012, &source) {
                untranslated(ctx)?;
                let parts = [
                    code(&esc_html_any(ctx, month)?),
                    code(&esc_html_any(ctx, day)?),
                ];
                message = [
                    b"The following values do not describe a valid date: month ".as_slice(),
                    &parts[0],
                    b", day ",
                    &parts[1],
                    b".",
                ]
                .concat();
                valid = false;
            }
        }
        if !message.is_empty() {
            doing_it_wrong(ctx, message);
        }
        Ok(valid)
    }

    /// mktime()'s `?int $year` parameter: null is the current (UTC) year;
    /// values that are not numeric raise a TypeError.
    fn mktime_year_arg<C: QueryContext>(
        &self,
        ctx: &mut C,
        year: &Value,
    ) -> Result<i64, QueryError> {
        match year {
            Value::Null => {
                let now = now(ctx)?;
                Ok(civil_from_days(now.div_euclid(86_400)).0)
            }
            Value::Bool(b) => Ok(i64::from(*b)),
            Value::Int(n) => Ok(*n),
            Value::Float(_) => php_int(year),
            Value::String(_) => match year.numeric_value() {
                Some(numeric) => php_int(&numeric),
                None => unsupported("non-numeric date query years (mktime TypeError)"),
            },
            _ => unsupported("array date query years (mktime TypeError)"),
        }
    }

    /// WP_Date_Query::validate_column on a single site.
    fn validate_column<C: QueryContext>(
        &self,
        ctx: &mut C,
        column: &Value,
    ) -> Result<String, QueryError> {
        let Value::String(column) = column else {
            return unsupported("non-string date query columns (TypeError)");
        };
        let mut column = column.clone();
        let prefix = ctx.table_prefix();
        if !column.contains(&b'.') {
            let valid = [
                "post_date",
                "post_date_gmt",
                "post_modified",
                "post_modified_gmt",
                "comment_date",
                "comment_date_gmt",
                "user_registered",
            ];
            let mut list = PhpArray::new();
            for (i, name) in valid.iter().enumerate() {
                list.insert(Key::Int(i as i64), text(name.as_bytes()));
            }
            let Value::Array(filtered) =
                apply_filters(ctx, "date_query_valid_columns", Value::Array(list), &[])
            else {
                return unsupported("non-array date_query_valid_columns (TypeError)");
            };
            if !filtered
                .iter()
                .any(|(_, v)| matches!(v, Value::String(s) if *s == column))
            {
                column = b"post_date".to_vec();
            }
            let known: [(&str, &[&str]); 3] = [
                (
                    "posts",
                    &[
                        "post_date",
                        "post_date_gmt",
                        "post_modified",
                        "post_modified_gmt",
                    ],
                ),
                ("comments", &["comment_date", "comment_date_gmt"]),
                ("users", &["user_registered"]),
            ];
            for (table, columns) in known {
                if columns.iter().any(|c| c.as_bytes() == column.as_slice()) {
                    column = format!("{prefix}{table}.{}", sql_text(&column)?).into_bytes();
                    break;
                }
            }
        } else if column.windows(PLACEHOLDER.len()).any(|w| w == PLACEHOLDER) {
            return unsupported("qualified date query columns containing %");
        }
        // Remove unsafe characters.
        Ok(column
            .iter()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'$' | b'.'))
            .map(|c| *c as char)
            .collect())
    }

    /// `WP_Date_Query::get_sql_clauses()`.
    pub fn get_sql_clauses<C: QueryContext>(&self, ctx: &mut C) -> Result<PhpArray, QueryError> {
        let mut where_ = self.get_sql_for_query(ctx, &self.queries, 0)?;
        if !where_.is_empty() {
            where_ = format!(" AND {where_}");
        }
        let mut out = PhpArray::new();
        out.insert(key("join"), text(b""));
        out.insert(key("where"), text(where_.as_bytes()));
        Ok(out)
    }

    /// `WP_Date_Query::get_sql_for_subquery( $query )`.
    pub fn get_sql_for_subquery<C: QueryContext>(
        &self,
        ctx: &mut C,
        query: &PhpArray,
    ) -> Result<PhpArray, QueryError> {
        let parts = self.get_sql_for_clause(ctx, query)?;
        let mut where_arr = PhpArray::new();
        for (i, p) in parts.into_iter().enumerate() {
            where_arr.insert(Key::Int(i as i64), text(p.as_bytes()));
        }
        let mut out = PhpArray::new();
        out.insert(key("where"), Value::Array(where_arr));
        out.insert(key("join"), Value::Array(PhpArray::new()));
        Ok(out)
    }

    /// WP_Date_Query::get_sql.
    pub fn get_sql<C: QueryContext>(&self, ctx: &mut C) -> Result<String, QueryError> {
        let clauses = self.get_sql_clauses(ctx)?;
        let where_ = match clauses.get(&key("where")) {
            Some(Value::String(s)) => String::from_utf8_lossy(s).into_owned(),
            _ => String::new(),
        };
        match apply_filters(ctx, "get_date_sql", text(where_.as_bytes()), &[]) {
            Value::String(v) => sql_text(&v),
            _ => unsupported("non-string get_date_sql"),
        }
    }

    /// WP_Date_Query::get_sql_for_query.
    fn get_sql_for_query<C: QueryContext>(
        &self,
        ctx: &mut C,
        query: &PhpArray,
        depth: usize,
    ) -> Result<String, QueryError> {
        let indent = "  ".repeat(depth);
        let mut chunks: Vec<String> = Vec::new();
        let mut relation: Option<Vec<u8>> = None;
        for (k, clause) in query.iter() {
            if key_name(k) == Some(b"relation") {
                relation = Some(php_str(clause));
            } else if let Value::Array(clause) = clause {
                if is_first_order_clause(clause) {
                    let parts = self.get_sql_for_clause(ctx, clause)?;
                    chunks.push(match parts.len() {
                        0 => String::new(),
                        1 => parts[0].clone(),
                        _ => format!("( {} )", parts.join(" AND ")),
                    });
                } else {
                    chunks.push(self.get_sql_for_query(ctx, clause, depth + 1)?);
                }
            }
        }
        chunks.retain(|c| !c.is_empty() && c != "0");
        let relation = match relation {
            Some(r) if !r.is_empty() && r != b"0" => sql_text(&r)?,
            _ => "AND".into(),
        };
        if chunks.is_empty() {
            return Ok(String::new());
        }
        Ok(format!(
            "( \n  {indent}{}\n{indent})",
            chunks.join(&format!(" \n  {indent}{relation} \n  {indent}"))
        ))
    }

    /// WP_Date_Query::get_sql_for_clause.
    fn get_sql_for_clause<C: QueryContext>(
        &self,
        ctx: &mut C,
        query: &PhpArray,
    ) -> Result<Vec<String>, QueryError> {
        let mut where_parts = Vec::new();
        let column = if !empty(get(query, "column")) {
            esc_sql_value(get(query, "column").unwrap_or(&Value::Null))
        } else {
            text(self.column.as_bytes())
        };
        let column = self.validate_column(ctx, &column)?;
        let compare = sql_text(&self.get_compare(query))?;
        let inclusive = !empty(get(query, "inclusive"));
        let (lt, gt) = if inclusive { ("<=", ">=") } else { ("<", ">") };
        if !empty(get(query, "after")) {
            let value = get(query, "after").unwrap_or(&Value::Null);
            let datetime = self.build_mysql_datetime(ctx, value, !inclusive)?;
            where_parts.push(format!("{column} {gt} {}", quote(datetime.as_bytes())?));
        }
        if !empty(get(query, "before")) {
            let value = get(query, "before").unwrap_or(&Value::Null);
            let datetime = self.build_mysql_datetime(ctx, value, inclusive)?;
            where_parts.push(format!("{column} {lt} {}", quote(datetime.as_bytes())?));
        }
        let date_units: [(&str, &[&str]); 7] = [
            ("YEAR", &["year"]),
            ("MONTH", &["month", "monthnum"]),
            ("_wp_mysql_week", &["week", "w"]),
            ("DAYOFYEAR", &["dayofyear"]),
            ("DAYOFMONTH", &["day"]),
            ("DAYOFWEEK", &["dayofweek"]),
            ("WEEKDAY", &["dayofweek_iso"]),
        ];
        for (sql_part, query_parts) in date_units {
            for part in query_parts {
                let Some(raw) = get(query, part).filter(|v| !matches!(v, Value::Null)) else {
                    continue;
                };
                if let Some((value, true)) = build_value(&compare, raw)? {
                    where_parts.push(match sql_part {
                        "_wp_mysql_week" => {
                            format!("{} {compare} {value}", mysql_week(ctx, &column)?)
                        }
                        "WEEKDAY" => format!("{sql_part}( {column} ) + 1 {compare} {value}"),
                        _ => format!("{sql_part}( {column} ) {compare} {value}"),
                    });
                    break;
                }
            }
        }
        if isset(query, "hour") || isset(query, "minute") || isset(query, "second") {
            let unit = |name: &str| get(query, name).filter(|v| !matches!(v, Value::Null));
            if let Some(time_query) = build_time_query(
                &column,
                &compare,
                unit("hour"),
                unit("minute"),
                unit("second"),
            )? && !time_query.is_empty()
                && time_query != "0"
            {
                where_parts.push(time_query);
            }
        }
        Ok(where_parts)
    }

    /// WP_Date_Query::build_mysql_datetime.
    fn build_mysql_datetime<C: QueryContext>(
        &self,
        ctx: &mut C,
        datetime: &Value,
        default_to_max: bool,
    ) -> Result<String, QueryError> {
        let parts: PhpArray = match datetime {
            Value::Array(items) => items.clone(),
            Value::Object { .. } => return unsupported("object date query bounds"),
            scalar => {
                let string = php_str(scalar);
                match string_datetime(&string) {
                    Some(parts) => parts,
                    None => return date_create(ctx, &string),
                }
            }
        };
        let mut values: Vec<(Key, Value)> = Vec::new();
        for (k, v) in parts.iter() {
            match wprs_php::absint(v) {
                Value::Int(n) => values.push((k.clone(), Value::Int(n))),
                _ => return unsupported("absint results outside the 64-bit range"),
            }
        }
        let field = |name: &str| {
            values
                .iter()
                .find(|(k, _)| key_name(k) == Some(name.as_bytes()))
                .map(|(_, v)| v.to_int())
        };
        let year = match field("year") {
            Some(year) => year,
            None => current_year(ctx)?,
        };
        let month = field("month").unwrap_or(if default_to_max { 12 } else { 1 });
        let day = match field("day") {
            Some(day) => day,
            None if default_to_max => {
                let (y, m) = normalise_month(year, month)?;
                days_in_month(y, m)
            }
            None => 1,
        };
        let max = |v: i64| if default_to_max { v } else { 0 };
        let hour = field("hour").unwrap_or(max(23));
        let minute = field("minute").unwrap_or(max(59));
        let second = field("second").unwrap_or(max(59));
        Ok(format!(
            "{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}"
        ))
    }
}

/// WP_Date_Query::sanitize_relation; strtoupper() of an array is a TypeError.
fn sanitize_relation(relation: &Value) -> Result<&'static str, QueryError> {
    if matches!(relation, Value::Array(_) | Value::Object { .. }) {
        return unsupported("array date query relations (TypeError)");
    }
    Ok(if php_str(relation).eq_ignore_ascii_case(b"OR") {
        "OR"
    } else {
        "AND"
    })
}

/// WP_Date_Query::is_first_order_clause.
fn is_first_order_clause(query: &PhpArray) -> bool {
    query.iter().any(|(k, _)| is_time_key(k))
}

/// WP_Date_Query::build_value.
fn build_value(compare: &str, value: &Value) -> Result<Built, QueryError> {
    if matches!(value, Value::Null) {
        return Ok(None);
    }
    match compare {
        "IN" | "NOT IN" => {
            let items: Vec<Value> = match value {
                Value::Array(items) => items.iter().map(|(_, v)| v.clone()).collect(),
                scalar => vec![scalar.clone()],
            };
            let numeric: Vec<i64> = items
                .iter()
                .filter(|v| is_numeric(v))
                .map(php_int)
                .collect::<Result<_, _>>()?;
            if numeric.is_empty() {
                return Ok(None);
            }
            let list: Vec<String> = numeric.iter().map(i64::to_string).collect();
            Ok(Some((format!("({})", list.join(",")), true)))
        }
        "BETWEEN" | "NOT BETWEEN" => {
            let pair: Vec<Value> = match value {
                Value::Array(items) if items.iter().count() == 2 => {
                    items.iter().map(|(_, v)| v.clone()).collect()
                }
                other => vec![other.clone(), other.clone()],
            };
            if !pair.iter().all(is_numeric) {
                return Ok(None);
            }
            Ok(Some((
                format!("{} AND {}", php_int(&pair[0])?, php_int(&pair[1])?),
                true,
            )))
        }
        _ => {
            if !is_numeric(value) {
                return Ok(None);
            }
            let n = php_int(value)?;
            Ok(Some((n.to_string(), n != 0)))
        }
    }
}

/// WP_Date_Query::build_time_query. None is PHP's false.
fn build_time_query(
    column: &str,
    compare: &str,
    hour: Option<&Value>,
    minute: Option<&Value>,
    second: Option<&Value>,
) -> Result<Option<String>, QueryError> {
    if hour.is_none() && minute.is_none() && second.is_none() {
        return Ok(None);
    }
    // Complex combined queries aren't supported for multi-value queries.
    if matches!(compare, "IN" | "NOT IN" | "BETWEEN" | "NOT BETWEEN") {
        let mut parts = Vec::new();
        for (unit, value) in [("HOUR", hour), ("MINUTE", minute), ("SECOND", second)] {
            if let Some(value) = value
                && let Some((value, _)) = build_value(compare, value)?
            {
                parts.push(format!("{unit}( {column} ) {compare} {value}"));
            }
        }
        return Ok(Some(parts.join(" AND ")));
    }
    // Cases where just one unit is set.
    let single = match (hour, minute, second) {
        (Some(h), None, None) => Some(("HOUR", h)),
        (None, Some(m), None) => Some(("MINUTE", m)),
        (None, None, Some(s)) => Some(("SECOND", s)),
        _ => None,
    };
    if let Some((unit, value)) = single
        && let Some((value, _)) = build_value(compare, value)?
    {
        return Ok(Some(format!("{unit}( {column} ) {compare} {value}")));
    }
    // Single units were already handled. Since hour & second isn't allowed,
    // minute must to be set.
    let Some(minute) = minute else {
        return Ok(None);
    };
    let (mut format, mut time) = match hour {
        Some(h) => ("%H.".to_string(), format!("{:02}.", php_int(h)?)),
        None => ("0.".to_string(), "0.".to_string()),
    };
    format += "%i";
    time += &format!("{:02}", php_int(minute)?);
    if let Some(s) = second {
        format += "%s";
        time += &format!("{:02}", php_int(s)?);
    }
    // wpdb::prepare( "DATE_FORMAT( $column, %s ) $compare %f" ): the time
    // string converts to a float (its leading numeric part) and %f becomes
    // the locale-independent %F with six decimals.
    let time = leading_float(time.as_bytes());
    Ok(Some(format!(
        "DATE_FORMAT( {column}, {} ) {compare} {time:.6}",
        quote(format.as_bytes())?
    )))
}

/// zval_get_double() of a string made of digits, signs and dots.
fn leading_float(bytes: &[u8]) -> f64 {
    let mut end = 0;
    if matches!(bytes.first(), Some(b'+' | b'-')) {
        end = 1;
    }
    let digits_start = end;
    while bytes.get(end).is_some_and(u8::is_ascii_digit) {
        end += 1;
    }
    let mut digits = end - digits_start;
    if bytes.get(end) == Some(&b'.') {
        let point = end;
        end += 1;
        while bytes.get(end).is_some_and(u8::is_ascii_digit) {
            end += 1;
        }
        digits += end - point - 1;
    }
    if digits == 0 {
        return 0.0;
    }
    std::str::from_utf8(&bytes[..end])
        .ok()
        .and_then(|s| s.trim_end_matches('.').parse::<f64>().ok())
        .unwrap_or(0.0)
}

/// The four preg_match() forms build_mysql_datetime recognises; PCRE's `$`
/// also matches before one final newline.
fn string_datetime(string: &[u8]) -> Option<PhpArray> {
    let s = string.strip_suffix(b"\n").unwrap_or(string);
    let digits = |range: std::ops::Range<usize>| -> Option<i64> {
        let part = s.get(range)?;
        part.iter()
            .all(u8::is_ascii_digit)
            .then(|| std::str::from_utf8(part).ok()?.parse().ok())?
    };
    let fields: Vec<(&str, i64)> = match s.len() {
        4 => vec![("year", digits(0..4)?)],
        7 if s[4] == b'-' => vec![("year", digits(0..4)?), ("month", digits(5..7)?)],
        10 if s[4] == b'-' && s[7] == b'-' => vec![
            ("year", digits(0..4)?),
            ("month", digits(5..7)?),
            ("day", digits(8..10)?),
        ],
        16 if s[4] == b'-' && s[7] == b'-' && s[10] == b' ' && s[13] == b':' => vec![
            ("year", digits(0..4)?),
            ("month", digits(5..7)?),
            ("day", digits(8..10)?),
            ("hour", digits(11..13)?),
            ("minute", digits(14..16)?),
        ],
        _ => return None,
    };
    let mut out = PhpArray::new();
    for (name, value) in fields {
        out.insert(key(name), Value::Int(value));
    }
    Some(out)
}

/// `date_create( $datetime, wp_timezone() )`, then setTimezone( wp_timezone() )
/// and format( 'Y-m-d H:i:s' ); a failed parse is gmdate( 'Y-m-d H:i:s', false ).
fn date_create<C: QueryContext>(ctx: &mut C, string: &[u8]) -> Result<String, QueryError> {
    let zone = wp_timezone(ctx)?;
    if let Some(rest) = string.strip_prefix(b"@") {
        let (negative, digits) = match rest.strip_prefix(b"-") {
            Some(d) => (true, d),
            None => (false, rest),
        };
        if digits.is_empty() || digits.len() > 11 || !digits.iter().all(u8::is_ascii_digit) {
            return unsupported("date_create formats other than ISO 8601 date-times");
        }
        let n: i64 = std::str::from_utf8(digits)
            .ok()
            .and_then(|d| d.parse().ok())
            .unwrap_or(0);
        let utc = if negative { -n } else { n };
        return Ok(format_datetime(zone.wall(utc)?));
    }
    let Some(parsed) = iso_datetime(string) else {
        return unsupported("date_create formats other than ISO 8601 date-times");
    };
    let Some((wall, offset)) = parsed else {
        return Ok("1970-01-01 00:00:00".into());
    };
    let local = match offset {
        Some(offset) => zone.wall(wall - offset)?,
        None => {
            if !zone.exists(wall)? {
                return unsupported("local date-times in a daylight-saving gap");
            }
            wall
        }
    };
    Ok(format_datetime(local))
}

/// Parses the date_create() forms this port reproduces:
/// `YYYY-M[M]-D[D]` alone, or followed by `[Tt ]HH:MM[:SS[.frac]]` and an
/// optional `Z`, `z`, `±HH` or `±HH:MM` offset.
/// None: not one of these forms. Some(None): one of these forms, but outside
/// the ranges timelib accepts (date_create() and strtotime() fail).
/// Otherwise the normalised wall-clock seconds and the explicit UTC offset.
#[allow(clippy::type_complexity)]
fn iso_datetime(s: &[u8]) -> Option<Option<(i64, Option<i64>)>> {
    let mut i = 0;
    let digits = |i: &mut usize, min: usize, max: usize| -> Option<i64> {
        let start = *i;
        while *i - start < max && s.get(*i).is_some_and(u8::is_ascii_digit) {
            *i += 1;
        }
        if *i - start < min {
            return None;
        }
        std::str::from_utf8(&s[start..*i]).ok()?.parse().ok()
    };
    let expect = |i: &mut usize, set: &[u8]| -> Option<()> {
        s.get(*i).filter(|c| set.contains(c))?;
        *i += 1;
        Some(())
    };
    let year = digits(&mut i, 4, 4)?;
    expect(&mut i, b"-")?;
    let month = digits(&mut i, 1, 2)?;
    expect(&mut i, b"-")?;
    let day = digits(&mut i, 1, 2)?;
    let (mut hour, mut minute, mut second) = (0, 0, 0);
    let mut offset = None;
    if i < s.len() {
        expect(&mut i, b"Tt ")?;
        hour = digits(&mut i, 2, 2)?;
        expect(&mut i, b":")?;
        minute = digits(&mut i, 2, 2)?;
        if s.get(i) == Some(&b':') {
            i += 1;
            second = digits(&mut i, 2, 2)?;
            if s.get(i) == Some(&b'.') {
                i += 1;
                let fraction = s[i..].iter().take_while(|b| b.is_ascii_digit()).count();
                if fraction == 0 {
                    return None;
                }
                i += fraction;
            }
        }
        let rest = &s[i..];
        offset = match rest {
            b"" => None,
            b"Z" | b"z" => Some(0),
            [sign @ (b'+' | b'-'), h1, h2] if h1.is_ascii_digit() && h2.is_ascii_digit() => {
                let hours = i64::from((h1 - b'0') * 10 + (h2 - b'0'));
                Some(if *sign == b'-' { -hours } else { hours } * 3600)
            }
            [sign @ (b'+' | b'-'), h1, h2, b':', m1, m2]
                if [h1, h2, m1, m2].iter().all(|c| c.is_ascii_digit()) =>
            {
                let hours = i64::from((h1 - b'0') * 10 + (h2 - b'0'));
                let minutes = i64::from((m1 - b'0') * 10 + (m2 - b'0'));
                if hours > 24 || minutes > 59 {
                    return Some(None);
                }
                let total = hours * 3600 + minutes * 60;
                Some(if *sign == b'-' { -total } else { total })
            }
            _ => return None,
        };
    }
    if month > 12 || day > 31 || hour > 24 || minute > 59 || second > 60 {
        return Some(None);
    }
    // Month 0 is the previous December; day 0 the previous month's last day.
    let total = year * 12 + month - 1;
    let (y, m) = (total.div_euclid(12), total.rem_euclid(12) + 1);
    let days = days_from_civil(y, m, 1) + day - 1;
    let wall = days * 86_400 + hour * 3600 + minute * 60 + second;
    Some(Some((wall, offset)))
}

/// The REST date-time regex of rest_parse_date():
/// `^\d{4}-\d{2}-\d{2}[Tt ]\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}(?::\d{2})?)?$`.
fn rest_date_shape(s: &[u8]) -> bool {
    let d = |i: usize| s.get(i).is_some_and(u8::is_ascii_digit);
    let at = |i: usize, set: &[u8]| s.get(i).is_some_and(|c| set.contains(c));
    if !((0..4).all(d)
        && at(4, b"-")
        && d(5)
        && d(6)
        && at(7, b"-")
        && d(8)
        && d(9)
        && at(10, b"Tt ")
        && d(11)
        && d(12)
        && at(13, b":")
        && d(14)
        && d(15)
        && at(16, b":")
        && d(17)
        && d(18))
    {
        return false;
    }
    let mut i = 19;
    if at(i, b".") {
        i += 1;
        let start = i;
        while d(i) {
            i += 1;
        }
        if i == start {
            return false;
        }
    }
    match &s[i..] {
        b"" | b"Z" => true,
        [b'+' | b'-', a, b] => a.is_ascii_digit() && b.is_ascii_digit(),
        [b'+' | b'-', a, b, b':', c, e] => [a, b, c, e].iter().all(|x| x.is_ascii_digit()),
        _ => false,
    }
}

/// rest_parse_date( $date ) with the `$has_timezone` flag of
/// rest_get_date_with_gmt():
/// - `None` when the answer is not modelled (a trailing newline, which PCRE's
///   `$` accepts);
/// - `Some(None)` when `rest_parse_date()` returns `false`;
/// - `Some(Some((timestamp, has_timezone)))` where `timestamp` is the UTC
///   Unix timestamp `strtotime( $date )` returns (under WordPress's UTC
///   default timezone) and `has_timezone` matches `#(Z|[+-]\d{2}(:\d{2})?)$#`.
pub fn rest_parse_date(s: &[u8]) -> Option<Option<(i64, bool)>> {
    if s.ends_with(b"\n") {
        return None;
    }
    if !rest_date_shape(s) {
        return Some(None);
    }
    let Some(Some((wall, offset))) = iso_datetime(s) else {
        return Some(None);
    };
    let (timestamp, has_timezone) = match offset {
        Some(off) => (wall - off, true),
        None => (wall, false),
    };
    Some(Some((timestamp, has_timezone)))
}

/// rest_parse_date() validity for a REST `date-time` argument: whether the
/// string has the REST shape and strtotime() accepts it. None when the
/// answer is not modelled (a trailing newline, which PCRE's `$` accepts).
pub fn rest_date_valid(s: &[u8]) -> Option<bool> {
    rest_parse_date(s).map(|parsed| parsed.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar() {
        assert_eq!(civil_from_days(days_from_civil(2024, 2, 29)), (2024, 2, 29));
        assert_eq!(civil_from_days(days_from_civil(-1, 11, 30)), (-1, 11, 30));
        assert_eq!(iso_weeks(2020), 53);
        assert_eq!(iso_weeks(2021), 52);
        assert_eq!(iso_weeks(2015), 53);
        assert_eq!(format_datetime(0), "1970-01-01 00:00:00");
    }

    #[test]
    fn iso_shapes() {
        let wall = |s: &str| iso_datetime(s.as_bytes());
        assert_eq!(wall("2020-13-01T00:00:00"), Some(None));
        assert_eq!(wall("2020-01-01T10:00:00+25:00"), Some(None));
        assert!(wall("2020-01-01T10").is_none());
        let (w, o) = wall("2020-02-31T23:59:59.5+05").unwrap().unwrap();
        assert_eq!(format_datetime(w), "2020-03-02 23:59:59");
        assert_eq!(o, Some(5 * 3600));
        assert_eq!(rest_date_valid(b"2020-01-01T10:00:00z"), Some(false));
        assert_eq!(
            rest_parse_date(b"2026-11-23T07:03:00"),
            Some(Some((1_795_417_380, false)))
        );
        assert_eq!(
            rest_parse_date(b"2026-11-23T07:03:00.123Z"),
            Some(Some((1_795_417_380, true)))
        );
        assert_eq!(
            rest_parse_date(b"2026-11-23T07:03:00+02:00"),
            Some(Some((1_795_410_180, true)))
        );
        assert_eq!(
            rest_parse_date(b"2026-11-23T07:03:00-05:30"),
            Some(Some((1_795_437_180, true)))
        );
        assert_eq!(
            rest_parse_date(b"2026-11-23t07:03:00+02"),
            Some(Some((1_795_410_180, true)))
        );
        assert_eq!(
            rest_parse_date(b"2026-11-23 07:03:00"),
            Some(Some((1_795_417_380, false)))
        );
        assert_eq!(rest_parse_date(b"not-a-date"), Some(None));
    }

    #[test]
    fn time_values() {
        assert_eq!(leading_float(b"-5.-3"), -5.0);
        assert_eq!(leading_float(b"12.0530"), 12.053);
        assert_eq!(leading_float(b"0.00"), 0.0);
    }
}
