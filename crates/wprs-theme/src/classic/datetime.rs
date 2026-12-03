//! general-template.php date and time tags: get_the_date(), get_the_time(),
//! get_post_time() and their modified variants, get_post_datetime(),
//! get_post_timestamp(), the_weekday() and the_date_xml().
//!
//! `the_date()` and `the_weekday_date()` read `$currentday` (from
//! setup_postdata()) against the `$previousday` / `$previousweekday` globals
//! they keep in the per-request theme state.
use super::{echo, take_hook_error};
use crate::{ThemeContext, ThemeError};
use chrono::{DateTime, Datelike, FixedOffset, NaiveDateTime, Offset, TimeZone, Utc};
use wprs_feeds::content;
use wprs_hooks::apply_filters;
use wprs_php::Value;
use wprs_query::Row;

fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

fn string(value: Value, what: &str) -> Result<Vec<u8>, ThemeError> {
    match value {
        Value::String(s) => Ok(s),
        _ => unsupported(format!("non-string {what} results")),
    }
}

/// get_post( $post ): the global post, or the post with this ID.
fn resolve<C: ThemeContext>(ctx: &mut C, post: Option<i64>) -> Result<Option<Row>, ThemeError> {
    match post {
        None => Ok(ctx.feed_state().post.clone()),
        Some(id) => super::post::get_post(ctx, id),
    }
}

fn truthy(text: &[u8]) -> bool {
    !text.is_empty() && text != b"0"
}

/// get_post_datetime( $post, $field, $source ): None is PHP false.
pub fn get_post_datetime_of<C: ThemeContext>(
    ctx: &mut C,
    post: &Row,
    modified: bool,
    gmt: bool,
) -> Result<Option<DateTime<FixedOffset>>, ThemeError> {
    let name = match (modified, gmt) {
        (true, true) => "post_modified_gmt",
        (true, false) => "post_modified",
        (false, true) => "post_date_gmt",
        (false, false) => "post_date",
    };
    let time = content::field(post, name);
    if time.is_empty() || time == b"0000-00-00 00:00:00" {
        return Ok(None);
    }
    if !gmt {
        return crate::date::post_datetime(ctx, &time).map(Some);
    }
    let text = std::str::from_utf8(&time)
        .map_err(|_| ThemeError::Unsupported("invalid post date UTF-8".into()))?;
    let Ok(naive) = NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S") else {
        return unsupported("invalid GMT post datetime");
    };
    let utc = Utc.from_utc_datetime(&naive);
    crate::date::site_datetime(ctx, &utc.to_rfc3339()).map(Some)
}

/// get_post_datetime( $post, $field, $source ) as an RFC 3339 string.
pub fn get_post_datetime<C: ThemeContext>(
    ctx: &mut C,
    post: Option<i64>,
    modified: bool,
    gmt: bool,
) -> Result<Option<DateTime<FixedOffset>>, ThemeError> {
    let Some(post) = resolve(ctx, post)? else {
        return Ok(None);
    };
    get_post_datetime_of(ctx, &post, modified, gmt)
}

/// get_post_timestamp( $post, $field ): None is PHP false.
pub fn get_post_timestamp<C: ThemeContext>(
    ctx: &mut C,
    post: Option<i64>,
    modified: bool,
) -> Result<Option<i64>, ThemeError> {
    Ok(get_post_datetime(ctx, post, modified, false)?.map(|d| d.timestamp()))
}

/// get_post_time() / get_post_modified_time().
pub fn get_post_time<C: ThemeContext>(
    ctx: &mut C,
    modified: bool,
    format: &str,
    gmt: bool,
    post: Option<i64>,
    translate: bool,
) -> Result<Value, ThemeError> {
    let Some(post) = resolve(ctx, post)? else {
        return Ok(Value::Bool(false));
    };
    let Some(datetime) = get_post_datetime_of(ctx, &post, modified, gmt)? else {
        return Ok(Value::Bool(false));
    };
    let time = if format == "U" || format == "G" {
        let mut time = datetime.timestamp();
        if !gmt {
            time += i64::from(datetime.offset().fix().local_minus_utc());
        }
        Value::Int(time)
    } else {
        let datetime = if gmt {
            datetime.with_timezone(&Utc.fix())
        } else {
            datetime
        };
        // wp_date() (translate) and DateTimeImmutable::format() agree for the
        // en_US formats date.rs supports.
        let _ = translate;
        Value::String(crate::date::format(ctx, &datetime, format)?.into_bytes())
    };
    let hook = if modified {
        "get_post_modified_time"
    } else {
        "get_post_time"
    };
    let filtered = apply_filters(
        ctx,
        hook,
        time,
        &[Value::String(format.as_bytes().to_vec()), Value::Bool(gmt)],
    );
    take_hook_error(ctx)?;
    Ok(filtered)
}

/// get_the_date() / get_the_time() / get_the_modified_date() /
/// get_the_modified_time(): None is PHP false.
fn get_the<C: ThemeContext>(
    ctx: &mut C,
    modified: bool,
    time_not_date: bool,
    format: &str,
    post: Option<i64>,
) -> Result<Value, ThemeError> {
    let hook = match (modified, time_not_date) {
        (false, false) => "get_the_date",
        (false, true) => "get_the_time",
        (true, false) => "get_the_modified_date",
        (true, true) => "get_the_modified_time",
    };
    let row = resolve(ctx, post)?;
    let value = match &row {
        None => Value::Bool(false),
        Some(row) => {
            let pattern = if truthy(format.as_bytes()) {
                format.to_owned()
            } else {
                let option = if time_not_date {
                    "time_format"
                } else {
                    "date_format"
                };
                String::from_utf8_lossy(&string(wprs_options::get(ctx, option, None)?, option)?)
                    .into_owned()
            };
            // get_post_time( $_format, false, $post, true ), through its filter.
            let id = content::field(row, "ID");
            let id = String::from_utf8_lossy(&id).parse::<i64>().ok();
            if post.is_none() && id.is_none() {
                return unsupported("post without ID");
            }
            get_post_time(ctx, modified, &pattern, false, Some(id.unwrap_or(0)), true)?
        }
    };
    // The unmodified date and time return false when there is no post;
    // the modified ones filter that false.
    if row.is_none() && !modified {
        return Ok(Value::Bool(false));
    }
    let post_value = row.as_ref().map_or(Value::Null, content::post_value);
    let filtered = apply_filters(
        ctx,
        hook,
        value,
        &[Value::String(format.as_bytes().to_vec()), post_value],
    );
    take_hook_error(ctx)?;
    Ok(filtered)
}

pub fn get_the_date<C: ThemeContext>(
    ctx: &mut C,
    format: &str,
    post: Option<i64>,
) -> Result<Value, ThemeError> {
    get_the(ctx, false, false, format, post)
}

pub fn get_the_time<C: ThemeContext>(
    ctx: &mut C,
    format: &str,
    post: Option<i64>,
) -> Result<Value, ThemeError> {
    get_the(ctx, false, true, format, post)
}

pub fn get_the_modified_date<C: ThemeContext>(
    ctx: &mut C,
    format: &str,
    post: Option<i64>,
) -> Result<Value, ThemeError> {
    get_the(ctx, true, false, format, post)
}

pub fn get_the_modified_time<C: ThemeContext>(
    ctx: &mut C,
    format: &str,
    post: Option<i64>,
) -> Result<Value, ThemeError> {
    get_the(ctx, true, true, format, post)
}

/// `echo` of a value: false prints nothing, like PHP.
fn echo_value<C: ThemeContext>(ctx: &mut C, value: &Value) {
    echo(ctx, value.to_string_bytes());
}

/// the_time( $format ).
pub fn the_time<C: ThemeContext>(ctx: &mut C, format: &str) -> Result<(), ThemeError> {
    let time = get_the_time(ctx, format, None)?;
    let filtered = apply_filters(
        ctx,
        "the_time",
        time,
        &[Value::String(format.as_bytes().to_vec())],
    );
    take_hook_error(ctx)?;
    echo_value(ctx, &filtered);
    Ok(())
}

/// the_modified_time( $format ).
pub fn the_modified_time<C: ThemeContext>(ctx: &mut C, format: &str) -> Result<(), ThemeError> {
    let time = get_the_modified_time(ctx, format, None)?;
    let filtered = apply_filters(
        ctx,
        "the_modified_time",
        time,
        &[Value::String(format.as_bytes().to_vec())],
    );
    take_hook_error(ctx)?;
    echo_value(ctx, &filtered);
    Ok(())
}

/// the_modified_date( $format, $before, $after, $display ): the text when
/// `display` is false.
pub fn the_modified_date<C: ThemeContext>(
    ctx: &mut C,
    format: &str,
    before: &[u8],
    after: &[u8],
    display: bool,
) -> Result<Option<Vec<u8>>, ThemeError> {
    let date = get_the_modified_date(ctx, format, None)?;
    let text = [before, &date.to_string_bytes(), after].concat();
    let filtered = apply_filters(
        ctx,
        "the_modified_date",
        Value::String(text),
        &[
            Value::String(format.as_bytes().to_vec()),
            Value::String(before.to_vec()),
            Value::String(after.to_vec()),
        ],
    );
    take_hook_error(ctx)?;
    if display {
        echo_value(ctx, &filtered);
        return Ok(None);
    }
    Ok(Some(string(filtered, "the_modified_date")?))
}

/// the_date_xml().
pub fn the_date_xml<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    let Some(post) = resolve(ctx, None)? else {
        return Ok(());
    };
    let date = content::field(&post, "post_date");
    if !truthy(&date) {
        return Ok(());
    }
    let datetime = crate::date::post_datetime(ctx, &date)?;
    let text = crate::date::format(ctx, &datetime, "Y-m-d")?;
    echo(ctx, text);
    Ok(())
}

#[derive(Debug, Default)]
struct DayGlobals {
    previousday: Option<Vec<u8>>,
    previousweekday: Option<Vec<u8>>,
}

/// `$currentday`: mysql2date( 'd.m.y', $post->post_date, false ) of the post
/// setup_postdata() last set up, `None` while it has not run.
fn currentday<C: ThemeContext>(ctx: &mut C) -> Result<Option<Vec<u8>>, ThemeError> {
    let Some((_, post)) = ctx.feed_state().postdata.clone() else {
        return Ok(None);
    };
    let date = content::field(&post, "post_date");
    let Some(day) = date.get(..10).filter(|d| d.len() == 10) else {
        return unsupported("setup_postdata() of a post without a valid date");
    };
    if date == b"0000-00-00 00:00:00" {
        return unsupported("$currentday of a post with a zero date");
    }
    // YYYY-MM-DD as DD.MM.YY.
    Ok(Some(
        [&day[8..10], b".", &day[5..7], b".", &day[2..4]].concat(),
    ))
}

/// the_date( $format, $before, $after, $display ): the text when `display`
/// is false.
pub fn the_date<C: ThemeContext>(
    ctx: &mut C,
    format: &str,
    before: &[u8],
    after: &[u8],
    display: bool,
) -> Result<Option<Vec<u8>>, ThemeError> {
    let current = currentday(ctx)?;
    let mut text = Vec::new();
    // is_new_day(): `$currentday !== $previousday`.
    let previous = ctx
        .theme_state()
        .features
        .get_mut::<DayGlobals>()
        .previousday
        .clone();
    if current != previous {
        let date = get_the_date(ctx, format, None)?;
        text = [before, &date.to_string_bytes(), after].concat();
        ctx.theme_state()
            .features
            .get_mut::<DayGlobals>()
            .previousday = current;
    }
    let filtered = apply_filters(
        ctx,
        "the_date",
        Value::String(text),
        &[
            Value::String(format.as_bytes().to_vec()),
            Value::String(before.to_vec()),
            Value::String(after.to_vec()),
        ],
    );
    take_hook_error(ctx)?;
    if display {
        echo_value(ctx, &filtered);
        return Ok(None);
    }
    Ok(Some(string(filtered, "the_date")?))
}

/// The weekday name of get_post_time( 'w', false, $post ), through the
/// `get_post_time` filter, as `$wp_locale->get_weekday()` returns it.
fn weekday_name<C: ThemeContext>(ctx: &mut C, post: &Row) -> Result<Vec<u8>, ThemeError> {
    let Some(datetime) = get_post_datetime_of(ctx, post, false, false)? else {
        return unsupported("the weekday of a post without a date");
    };
    let filtered = apply_filters(
        ctx,
        "get_post_time",
        Value::String(
            datetime
                .weekday()
                .num_days_from_sunday()
                .to_string()
                .into_bytes(),
        ),
        &[Value::String(b"w".to_vec()), Value::Bool(false)],
    );
    take_hook_error(ctx)?;
    let number = filtered.to_int();
    const WEEKDAYS: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    let Some(name) = usize::try_from(number).ok().and_then(|n| WEEKDAYS.get(n)) else {
        return unsupported("an unknown weekday number");
    };
    Ok(name.as_bytes().to_vec())
}

/// the_weekday().
pub fn the_weekday<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    let Some(post) = resolve(ctx, None)? else {
        return Ok(());
    };
    let name = weekday_name(ctx, &post)?;
    let filtered = apply_filters(ctx, "the_weekday", Value::String(name), &[]);
    take_hook_error(ctx)?;
    echo_value(ctx, &filtered);
    Ok(())
}

/// the_weekday_date( $before, $after ).
pub fn the_weekday_date<C: ThemeContext>(
    ctx: &mut C,
    before: &[u8],
    after: &[u8],
) -> Result<(), ThemeError> {
    let Some(post) = resolve(ctx, None)? else {
        return Ok(());
    };
    let current = currentday(ctx)?;
    let previous = ctx
        .theme_state()
        .features
        .get_mut::<DayGlobals>()
        .previousweekday
        .clone();
    let mut text = Vec::new();
    if current != previous {
        text.extend_from_slice(before);
        text.extend(weekday_name(ctx, &post)?);
        text.extend_from_slice(after);
        ctx.theme_state()
            .features
            .get_mut::<DayGlobals>()
            .previousweekday = current;
    }
    let filtered = apply_filters(
        ctx,
        "the_weekday_date",
        Value::String(text),
        &[
            Value::String(before.to_vec()),
            Value::String(after.to_vec()),
        ],
    );
    take_hook_error(ctx)?;
    echo_value(ctx, &filtered);
    Ok(())
}
