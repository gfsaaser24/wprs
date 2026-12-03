//! blocks/calendar.php::render_block_core_calendar with the
//! general-template.php get_calendar() it calls.
//!
//! `get_calendar_args` callbacks and translated locales refuse.
use crate::blocks::{escaped, wrapper};
use crate::widgets::{attributes, key, month_name, query_var, strval, unsupported};
use crate::{ThemeContext, ThemeError};
use chrono::{Datelike, NaiveDate};
use wprs_blocks::{Block, registry};
use wprs_feeds::permalinks;
use wprs_hooks::apply_filters;
use wprs_php::{PhpArray, Value};

const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// block_core_calendar_has_published_posts() on a single site, including
/// the option write of block_core_calendar_update_has_published_posts().
fn has_published_posts<C: ThemeContext>(ctx: &mut C) -> Result<bool, ThemeError> {
    let cached = wprs_options::get(
        ctx,
        "wp_calendar_block_has_published_posts",
        Some(Value::Null),
    )?;
    if !matches!(cached, Value::Null) {
        return Ok(cached.to_bool());
    }
    let prefix = ctx.table_prefix();
    let found = ctx.query_column(&format!(
        "SELECT 1 as test FROM {prefix}posts WHERE post_type = 'post' AND post_status = 'publish' LIMIT 1"
    ))?;
    let has = found
        .first()
        .is_some_and(|v| Value::String(v.clone()).to_bool());
    wprs_options::update(
        ctx,
        "wp_calendar_block_has_published_posts",
        Value::Bool(has),
        &Value::Null,
    )?;
    Ok(has)
}

/// (year, month, day) of `current_time()` in the site time zone.
fn today<C: ThemeContext>(ctx: &mut C) -> Result<(i64, i64, i64), ThemeError> {
    let now = ctx.request_time()?;
    let utc = chrono::DateTime::from_timestamp(now, 0)
        .ok_or_else(|| ThemeError::Unsupported("request time out of range".into()))?;
    let local = crate::date::site_datetime(ctx, &utc.to_rfc3339())?;
    Ok((
        i64::from(local.year()),
        i64::from(local.month()),
        i64::from(local.day()),
    ))
}

/// mktime( 0, 0, 0, $month, $day, $year ) as a date: PHP maps two-digit
/// years 0-69 to 2000-2069 and 70-100 to 1970-2000.
fn date(year: i64, month: i64, day: u32) -> Result<NaiveDate, ThemeError> {
    let year = match year {
        0..=69 => year + 2000,
        70..=100 => year + 1900,
        _ => year,
    };
    i32::try_from(year)
        .ok()
        .zip(u32::try_from(month).ok())
        .and_then(|(y, m)| NaiveDate::from_ymd_opt(y, m, day))
        .ok_or_else(|| ThemeError::Unsupported("calendar month outside the supported range".into()))
}

/// calendar_week_mod( gmdate( 'w', $date ) - $week_begins ).
fn week_mod(date: NaiveDate, week_begins: i64) -> i64 {
    (i64::from(date.weekday().num_days_from_sunday()) - week_begins).rem_euclid(7)
}

fn month_abbrev(month: i64) -> Result<String, ThemeError> {
    Ok(month_name(month)?.chars().take(3).collect())
}

/// get_calendar( true, false ) with the `$m`, `$monthnum` and `$year` globals.
pub fn get_calendar<C: ThemeContext>(
    ctx: &mut C,
    monthnum: &Value,
    year: &Value,
) -> Result<Vec<u8>, ThemeError> {
    let mut default_args = PhpArray::new();
    default_args.insert(key("initial"), Value::Bool(true));
    default_args.insert(key("display"), Value::Bool(false));
    default_args.insert(key("post_type"), Value::String(b"post".to_vec()));
    let filtered = apply_filters(
        ctx,
        "get_calendar_args",
        Value::Array(default_args.clone()),
        &[],
    );
    let args = match filtered {
        Value::Array(arr) => arr,
        _ => default_args,
    };
    let use_initial = args.get(&key("initial")).is_none_or(Value::to_bool);
    let post_type_raw = args
        .get(&key("post_type"))
        .map(Value::to_string_bytes)
        .unwrap_or_else(|| b"post".to_vec());
    let post_type = match post_type_raw.as_slice() {
        b"post" | b"page" | b"attachment" => String::from_utf8_lossy(&post_type_raw).into_owned(),
        _ => "post".to_owned(),
    };
    let prefix = ctx.table_prefix();
    let posts = format!("{prefix}posts");
    let w = crate::comments::get_params(ctx)?
        .get(&key("w"))
        .map_or(0, Value::to_int);
    let has_posts = ctx
        .theme_state()
        .main
        .as_ref()
        .is_some_and(|main| !main.posts.is_empty());
    if !has_posts {
        let found = ctx.query_column(&format!(
            "SELECT 1 as test\n\t\t\t\tFROM {posts}\n\t\t\t\tWHERE post_type = '{post_type}'\n\t\t\t\tAND post_status = 'publish'\n\t\t\t\tLIMIT 1"
        ))?;
        if !found
            .first()
            .is_some_and(|v| Value::String(v.clone()).to_bool())
        {
            // get_calendar() returns null; the block's str_replace() makes it ''.
            return Ok(Vec::new());
        }
    }
    let week_begins = wprs_options::get(ctx, "start_of_week", None)?.to_int();
    let m = strval(&query_var(ctx, "m"))?;
    let substr_int = |from: usize, len: usize| -> i64 {
        let end = (from + len).min(m.len());
        Value::String(m.get(from..end).unwrap_or_default().to_vec()).to_int()
    };
    let (thisyear, thismonth) = if monthnum.to_bool() && year.to_bool() {
        (year.to_int(), monthnum.to_int())
    } else if w != 0 {
        let thisyear = substr_int(0, 4);
        let d = (w - 1) * 7 + 6;
        let month = ctx.query_column(&format!(
            "SELECT DATE_FORMAT((DATE_ADD('{thisyear}0101', INTERVAL {d} DAY) ), '%m')"
        ))?;
        let month = month
            .first()
            .map_or(0, |v| Value::String(v.clone()).to_int());
        (thisyear, month)
    } else if !m.is_empty() && m != b"0" {
        let thisyear = substr_int(0, 4);
        (thisyear, if m.len() < 6 { 1 } else { substr_int(4, 2) })
    } else {
        let (y, mo, _) = today(ctx)?;
        (y, mo)
    };
    if !(1..=12).contains(&thismonth) {
        return unsupported("calendar month outside 1-12");
    }
    let first = date(thisyear, thismonth, 1)?;
    let next_first = if thismonth == 12 {
        date(thisyear + 1, 1, 1)?
    } else {
        date(thisyear, thismonth + 1, 1)?
    };
    let last_day = next_first.pred_opt().map_or(28, |d| i64::from(d.day()));
    let previous = ctx.query_rows(&format!(
        "SELECT MONTH(post_date) AS month, YEAR(post_date) AS year\n\t\t\tFROM {posts}\n\t\t\tWHERE post_date < '{thisyear}-{thismonth}-01'\n\t\t\tAND post_type = '{post_type}' AND post_status = 'publish'\n\t\t\tORDER BY post_date DESC\n\t\t\tLIMIT 1"
    ))?;
    let next = ctx.query_rows(&format!(
        "SELECT MONTH(post_date) AS month, YEAR(post_date) AS year\n\t\t\tFROM {posts}\n\t\t\tWHERE post_date > '{thisyear}-{thismonth}-{last_day} 23:59:59'\n\t\t\tAND post_type = '{post_type}' AND post_status = 'publish'\n\t\t\tORDER BY post_date ASC\n\t\t\tLIMIT 1"
    ))?;
    let loaded = wprs_feeds::i18n::loaded_locale(ctx)?;
    let localized_month = |m: i64| -> Result<String, ThemeError> {
        let name = loaded.wp_locale.get_month(m as u32);
        if !name.is_empty() {
            return Ok(name.to_owned());
        }
        Ok(month_name(m)?.to_owned())
    };
    let localized_month_abbrev = |m: i64| -> Result<String, ThemeError> {
        let abbr = loaded.wp_locale.get_month_abbrev(m as u32);
        if !abbr.is_empty() {
            return Ok(abbr.to_owned());
        }
        month_abbrev(m)
    };
    let caption_tpl = wprs_feeds::i18n::translate_context(ctx, "%1$s %2$s", "calendar caption")?;
    let caption = wprs_feeds::i18n::sprintf_str(
        &caption_tpl,
        &[
            &localized_month(thismonth)?,
            &first.format("%Y").to_string(),
        ],
    );
    let mut out = format!(
        "<table id=\"wp-calendar\" class=\"wp-calendar-table\">\n\t<caption>{caption}</caption>\n\t<thead>\n\t<tr>"
    )
    .into_bytes();
    for count in 0..7 {
        let wd_index = usize::try_from((count + week_begins).rem_euclid(7)).unwrap_or(0);
        let name = loaded.wp_locale.get_weekday(wd_index);
        let name = if name.is_empty() {
            WEEKDAYS[wd_index]
        } else {
            name
        };
        let header = if use_initial {
            loaded.wp_locale.get_weekday_initial(wd_index)
        } else {
            loaded.wp_locale.get_weekday_abbrev(wd_index)
        };
        out.extend(b"\n\t\t<th scope=\"col\" aria-label=\"");
        out.extend(escaped(ctx, name.as_bytes())?);
        out.extend(b"\">");
        out.extend(header.as_bytes());
        out.extend(b"</th>");
    }
    out.extend(b"\n\t</tr>\n\t</thead>\n\t<tbody>\n\t<tr>");
    let days = ctx.query_column(&format!(
        "SELECT DISTINCT DAYOFMONTH(post_date)\n\t\t\tFROM {posts} WHERE post_date >= '{thisyear}-{thismonth}-01 00:00:00'\n\t\t\tAND post_type = '{post_type}' AND post_status = 'publish'\n\t\t\tAND post_date <= '{thisyear}-{thismonth}-{last_day} 23:59:59'"
    ))?;
    let days: Vec<i64> = days
        .into_iter()
        .map(|d| Value::String(d).to_int())
        .collect();
    let pad = week_mod(first, week_begins);
    if pad > 0 {
        out.extend(b"\n\t\t<td colspan=\"");
        out.extend(escaped(ctx, pad.to_string().as_bytes())?);
        out.extend(b"\" class=\"pad\">&nbsp;</td>");
    }
    let (now_year, now_month, now_day) = today(ctx)?;
    let mut newrow = false;
    let daily_fmt =
        wprs_feeds::i18n::translate_context(ctx, "F j, Y", "daily archives date format")?;
    let published_tpl = wprs_feeds::i18n::translate(ctx, "Posts published on %s")?;
    for day in 1..=last_day {
        if newrow {
            out.extend(b"\n\t</tr>\n\t<tr>\n\t\t");
        }
        newrow = false;
        if now_day == day && now_month == thismonth && now_year == thisyear {
            out.extend(b"<td id=\"today\">");
        } else {
            out.extend(b"<td>");
        }
        let current = date(thisyear, thismonth, u32::try_from(day).unwrap_or(1))?;
        if days.contains(&day) {
            let formatted_date = current
                .and_hms_opt(0, 0, 0)
                .and_then(|dt| wprs_php::date::gmdate(&daily_fmt, dt.and_utc().timestamp()))
                .unwrap_or_else(|| {
                    format!(
                        "{} {day}, {}",
                        month_name(thismonth).unwrap_or_default(),
                        current.format("%Y")
                    )
                });
            let label = wprs_feeds::i18n::sprintf_str(&published_tpl, &[&formatted_date]);
            let year_text = thisyear.to_string();
            let link = permalinks::get_day_link(ctx, &year_text, thismonth, day)?;
            out.extend(b"<a href=\"");
            out.extend(link);
            out.extend(b"\" aria-label=\"");
            out.extend(escaped(ctx, label.as_bytes())?);
            out.extend(b"\">");
            out.extend(day.to_string().as_bytes());
            out.extend(b"</a>");
        } else {
            out.extend(day.to_string().as_bytes());
        }
        out.extend(b"</td>");
        if week_mod(current, week_begins) == 6 {
            newrow = true;
        }
    }
    let pad = 7 - week_mod(next_first, week_begins);
    if 0 < pad && pad < 7 {
        out.extend(b"\n\t\t<td class=\"pad\" colspan=\"");
        out.extend(escaped(ctx, pad.to_string().as_bytes())?);
        out.extend(b"\">&nbsp;</td>");
    }
    out.extend(b"\n\t</tr>\n\t</tbody>\n\t</table>");
    let nav_label = wprs_feeds::i18n::translate(ctx, "Previous and next months")?;
    out.extend(b"<nav aria-label=\"");
    out.extend(nav_label.as_bytes());
    out.extend(b"\" class=\"wp-calendar-nav\">");
    if let Some(row) = previous.first() {
        let (y, mo) = (
            wprs_feeds::content::field(row, "year"),
            Value::String(wprs_feeds::content::field(row, "month")).to_int(),
        );
        let link = permalinks::get_month_link(ctx, &String::from_utf8_lossy(&y), mo)?;
        out.extend(b"\n\t\t<span class=\"wp-calendar-nav-prev\"><a href=\"");
        out.extend(link);
        out.extend(b"\">&laquo; ");
        out.extend(localized_month_abbrev(mo)?.as_bytes());
        out.extend(b"</a></span>");
    } else {
        out.extend(b"\n\t\t<span class=\"wp-calendar-nav-prev\">&nbsp;</span>");
    }
    out.extend(b"\n\t\t<span class=\"pad\">&nbsp;</span>");
    if let Some(row) = next.first() {
        let (y, mo) = (
            wprs_feeds::content::field(row, "year"),
            Value::String(wprs_feeds::content::field(row, "month")).to_int(),
        );
        let link = permalinks::get_month_link(ctx, &String::from_utf8_lossy(&y), mo)?;
        out.extend(b"\n\t\t<span class=\"wp-calendar-nav-next\"><a href=\"");
        out.extend(link);
        out.extend(b"\">");
        out.extend(localized_month_abbrev(mo)?.as_bytes());
        out.extend(b" &raquo;</a></span>");
    } else {
        out.extend(b"\n\t\t<span class=\"wp-calendar-nav-next\">&nbsp;</span>");
    }
    out.extend(b"\n\t</nav>");
    match apply_filters(
        ctx,
        "get_calendar",
        Value::String(out),
        &[Value::Array(args)],
    ) {
        Value::String(s) => Ok(s),
        Value::Null | Value::Bool(false) => Ok(Vec::new()),
        _ => unsupported("get_calendar filter coercion"),
    }
}

/// get_calendar( array( 'initial' => true, 'display' => false ) ) with the
/// `$monthnum` and `$year` globals of the main query.
pub fn get_calendar_default<C: ThemeContext>(ctx: &mut C) -> Result<Vec<u8>, ThemeError> {
    let monthnum = query_var(ctx, "monthnum");
    let year = query_var(ctx, "year");
    get_calendar(ctx, &monthnum, &year)
}

pub fn render<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<Vec<u8>, ThemeError> {
    let attrs = attributes(block)?;
    if !has_published_posts(ctx)? {
        if ctx.current_user_id() != 0 {
            let msg = wprs_feeds::i18n::translate(
                ctx,
                "The calendar block is hidden because there are no published posts.",
            )?;
            return Ok(format!("<div>{msg}</div>").into_bytes());
        }
        return Ok(Vec::new());
    }
    let mut monthnum = query_var(ctx, "monthnum");
    let mut year = query_var(ctx, "year");
    let month_attr = attrs
        .get(&key("month"))
        .filter(|v| !matches!(v, Value::Null));
    let year_attr = attrs
        .get(&key("year"))
        .filter(|v| !matches!(v, Value::Null));
    if let (Some(month_attr), Some(year_attr)) = (month_attr, year_attr) {
        let structure = strval(&wprs_options::get(ctx, "permalink_structure", None)?)?;
        let contains = |needle: &[u8]| structure.windows(needle.len()).any(|w| w == needle);
        if contains(b"%monthnum%") && contains(b"%year%") {
            monthnum = month_attr.clone();
            year = year_attr.clone();
        }
    }
    let (inline_styles, classnames) = color_styles(ctx, &attrs)?;
    let calendar = get_calendar(ctx, &monthnum, &year)?;
    let calendar = str_replace(
        &calendar,
        b"<table",
        &[b"<table".as_slice(), &inline_styles].concat(),
    );
    let calendar = str_replace(
        &calendar,
        b"class=\"wp-calendar-table",
        &[b"class=\"wp-calendar-table".as_slice(), &classnames].concat(),
    );
    let wrapper_attributes = wrapper(ctx, block, b"")?;
    Ok(crate::blocks::wrap("div", &wrapper_attributes, &calendar))
}

/// The colour styles and classes render_block_core_calendar applies to the
/// table: preset or custom text and background colours through
/// wp_style_engine_get_styles (vars converted to classnames), plus
/// has-link-color for a link colour.
fn color_styles<C: ThemeContext>(
    ctx: &mut C,
    attrs: &PhpArray,
) -> Result<(Vec<u8>, Vec<u8>), ThemeError> {
    let custom = |name: &str| {
        attrs
            .get(&key("style"))
            .and_then(|style| match style {
                Value::Array(style) => registry::array_get(style, &["color", name]),
                _ => None,
            })
            .filter(|value| !matches!(value, Value::Null))
            .cloned()
            .unwrap_or(Value::Null)
    };
    let mut color = PhpArray::new();
    for (name, attribute) in [("text", "textColor"), ("background", "backgroundColor")] {
        // `$preset ? $preset : $custom`: the preset string is never empty.
        let value = match attrs.get(&key(attribute)) {
            Some(preset) => {
                Value::String([b"var:preset|color|".as_slice(), &strval(preset)?].concat())
            }
            None => custom(name),
        };
        color.insert(key(name), value);
    }
    let mut styles = PhpArray::new();
    styles.insert(key("color"), Value::Array(color));
    let styles = crate::style_engine::get_styles(ctx, &Value::Array(styles), None, false, true)?;
    let inline_styles = if styles.css.is_empty() {
        Vec::new()
    } else {
        [b" style=\"".as_slice(), &escaped(ctx, &styles.css)?, b"\""].concat()
    };
    let mut classnames = if styles.classnames.is_empty() {
        Vec::new()
    } else {
        [b" ".as_slice(), &escaped(ctx, &styles.classnames)?].concat()
    };
    if let Some(Value::Array(style)) = attrs.get(&key("style"))
        && registry::array_get(style, &["elements", "link", "color", "text"])
            .is_some_and(|value| !matches!(value, Value::Null))
    {
        classnames.extend_from_slice(b" has-link-color");
    }
    Ok((inline_styles, classnames))
}

/// PHP str_replace for one byte-string search.
fn str_replace(subject: &[u8], search: &[u8], replace: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(subject.len());
    let mut rest = subject;
    while let Some(at) = rest.windows(search.len()).position(|w| w == search) {
        out.extend_from_slice(&rest[..at]);
        out.extend_from_slice(replace);
        rest = &rest[at + search.len()..];
    }
    out.extend_from_slice(rest);
    out
}

/// The dynamic blocks this module renders (their render_callback).
pub(crate) fn renderers<C: crate::ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    use crate::blocks::Renderer;
    vec![Renderer::new(b"core/calendar", |ctx, block, _| {
        render(ctx, block)
    })]
}
