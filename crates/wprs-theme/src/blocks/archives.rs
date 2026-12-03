//! blocks/archives.php::render_block_core_archives with the
//! general-template.php wp_get_archives() and get_archives_link() it calls.
//!
//! Callbacks on the argument and SQL filters (`widget_archives_args`,
//! `widget_archives_dropdown_args`, `wp_get_archives_args`,
//! `getarchives_where`, `getarchives_join`) and translated locales refuse.
use crate::blocks::{escape_html, escaped, wrapper};
use crate::widgets::{
    attributes, default_locale, dropdown_script, get, key, month_name, query_var, require_unhooked,
    strval, truthy, unsupported,
};
use crate::{ThemeContext, ThemeError};
use wprs_blocks::Block;
use wprs_feeds::{content, permalinks};
use wprs_hooks::apply_filters;
use wprs_php::{PhpArray, Value};
use wprs_query::Row;

const DROPDOWN_JS: &str = include_str!("../archives_dropdown.js");

fn column(row: &Row, name: &str) -> Vec<u8> {
    content::field(row, name)
}

fn number(row: &Row, name: &str) -> i64 {
    Value::String(column(row, name)).to_int()
}

/// get_archives_link().
fn archives_link<C: ThemeContext>(
    ctx: &mut C,
    url: &[u8],
    text: &[u8],
    format: &str,
    after: &[u8],
    selected: bool,
) -> Result<Vec<u8>, ThemeError> {
    let text = wprs_formatting::texturize::wptexturize(ctx, text)
        .map_err(|e| ThemeError::Unsupported(format!("wptexturize: {e:?}")))?;
    let url = content::esc_url(ctx, url)?;
    let link = match format {
        "option" => {
            let selected_attr: &[u8] = if selected {
                b" selected='selected'"
            } else {
                b""
            };
            [
                b"\t<option value='".as_slice(),
                &url,
                b"'",
                selected_attr,
                b"> ",
                &text,
                b" ",
                after,
                b"</option>\n",
            ]
            .concat()
        }
        "html" => {
            let aria: &[u8] = if selected {
                b" aria-current=\"page\""
            } else {
                b""
            };
            [
                b"\t<li><a href='".as_slice(),
                &url,
                b"'",
                aria,
                b">",
                &text,
                b"</a>",
                after,
                b"</li>\n",
            ]
            .concat()
        }
        "link" => {
            let title = content::esc_attr(ctx, &text)?;
            [
                b"\t<link rel='archives' title='".as_slice(),
                &title,
                b"' href='",
                &url,
                b"' />\n",
            ]
            .concat()
        }
        _ => {
            // Custom format: $before is empty here.
            let aria: &[u8] = if selected {
                b" aria-current=\"page\""
            } else {
                b""
            };
            [
                b"\t<a href='".as_slice(),
                &url,
                b"'",
                aria,
                b">",
                &text,
                b"</a>",
                after,
                b"\n",
            ]
            .concat()
        }
    };
    let args = [
        Value::String(url.clone()),
        Value::String(text.clone()),
        Value::String(format.as_bytes().to_vec()),
        Value::String(Vec::new()),
        Value::String(after.to_vec()),
        Value::Bool(selected),
    ];
    match apply_filters(ctx, "get_archives_link", Value::String(link), &args) {
        Value::String(s) => Ok(s),
        Value::Null | Value::Bool(false) => Ok(Vec::new()),
        _ => unsupported("get_archives_link filter coercion"),
    }
}

/// Local date-only formatting used by the daily and weekly archives
/// (mysql2date() and date_i18n() on a local midnight timestamp).
fn local_date<C: ThemeContext>(ctx: &mut C, mysql: &str) -> Result<Vec<u8>, ThemeError> {
    let date = crate::date::post_datetime(ctx, mysql.as_bytes())?;
    let pattern = crate::date::date_format(ctx)?;
    Ok(crate::date::format(ctx, &date, &pattern)?.into_bytes())
}

/// wp_get_archives( array( 'type' => $type, 'format' => $format,
/// 'show_post_count' => $show_post_count, 'echo' => 0 ) ).
pub fn wp_get_archives<C: ThemeContext>(
    ctx: &mut C,
    kind: &[u8],
    format: &str,
    show_post_count: bool,
) -> Result<Vec<u8>, ThemeError> {
    let mut args = PhpArray::new();
    args.insert(key("type"), Value::String(kind.to_vec()));
    args.insert(key("format"), Value::String(format.as_bytes().to_vec()));
    args.insert(key("show_post_count"), Value::Bool(show_post_count));
    args.insert(key("echo"), Value::Bool(false));
    wp_get_archives_args(ctx, args)
}

/// wp_get_archives( $args ) returning the archive HTML (with `wp_get_archives_args`,
/// `getarchives_where`, and `getarchives_join` filters applied).
pub fn wp_get_archives_args<C: ThemeContext>(
    ctx: &mut C,
    args: PhpArray,
) -> Result<Vec<u8>, ThemeError> {
    let filtered = apply_filters(ctx, "wp_get_archives_args", Value::Array(args.clone()), &[]);
    let filtered_args = match filtered {
        Value::Array(arr) => arr,
        _ => args,
    };
    let mut parsed = PhpArray::new();
    parsed.insert(key("type"), Value::String(b"monthly".to_vec()));
    parsed.insert(key("limit"), Value::String(Vec::new()));
    parsed.insert(key("format"), Value::String(b"html".to_vec()));
    parsed.insert(key("before"), Value::String(Vec::new()));
    parsed.insert(key("after"), Value::String(Vec::new()));
    parsed.insert(key("show_post_count"), Value::Bool(false));
    parsed.insert(key("echo"), Value::Int(1));
    parsed.insert(key("order"), Value::String(b"DESC".to_vec()));
    parsed.insert(key("post_type"), Value::String(b"post".to_vec()));
    parsed.insert(key("year"), query_var(ctx, "year"));
    parsed.insert(key("monthnum"), query_var(ctx, "monthnum"));
    parsed.insert(key("day"), query_var(ctx, "day"));
    parsed.insert(key("w"), query_var(ctx, "w"));
    for (k, v) in filtered_args.iter() {
        parsed.insert(k.clone(), v.clone());
    }

    let get_bytes = |name: &str| -> Vec<u8> {
        parsed
            .get(&key(name))
            .map(Value::to_string_bytes)
            .unwrap_or_default()
    };
    let mut kind = get_bytes("type");
    if kind.is_empty() {
        kind = b"monthly".to_vec();
    }
    let format_bytes = get_bytes("format");
    let format = String::from_utf8_lossy(&format_bytes).into_owned();
    let show_post_count = parsed
        .get(&key("show_post_count"))
        .is_some_and(Value::to_bool);
    let post_type_bytes = get_bytes("post_type");
    let post_type = String::from_utf8_lossy(&post_type_bytes).into_owned();
    let order = if get_bytes("order").eq_ignore_ascii_case(b"asc") {
        "ASC"
    } else {
        "DESC"
    };
    let limit_sql = match parsed.get(&key("limit")) {
        Some(v) if v.to_bool() => format!(" LIMIT {}", v.to_int().abs()),
        _ => String::new(),
    };
    let year = get_bytes("year");
    let monthnum = get_bytes("monthnum");
    let day = get_bytes("day");
    let week = get_bytes("w");
    let is_archive = ctx
        .theme_state()
        .main
        .as_ref()
        .is_some_and(|main| main.flags.is_archive);
    let prefix = ctx.table_prefix();
    let posts = format!("{prefix}posts");
    let sql_where = format!("WHERE post_type = '{post_type}' AND post_status = 'publish'");
    let where_ = String::from_utf8_lossy(
        &apply_filters(
            ctx,
            "getarchives_where",
            Value::String(sql_where.into_bytes()),
            &[Value::Array(parsed.clone())],
        )
        .to_string_bytes(),
    )
    .into_owned();
    let join_ = String::from_utf8_lossy(
        &apply_filters(
            ctx,
            "getarchives_join",
            Value::String(Vec::new()),
            &[Value::Array(parsed.clone())],
        )
        .to_string_bytes(),
    )
    .into_owned();
    let base_after = get_bytes("after");
    let mut output = Vec::new();
    let count_after = |row: &Row| -> Vec<u8> {
        if show_post_count {
            [
                b"&nbsp;(".as_slice(),
                &column(row, "posts"),
                b")",
                &base_after,
            ]
            .concat()
        } else {
            base_after.clone()
        }
    };
    match kind.as_slice() {
        b"monthly" => {
            let sql = format!(
                "SELECT YEAR(post_date) AS `year`, MONTH(post_date) AS `month`, count(ID) as posts FROM {posts} {join_} {where_} GROUP BY YEAR(post_date), MONTH(post_date) ORDER BY post_date {order} {limit_sql}"
            );
            let loaded_loc = wprs_feeds::i18n::loaded_locale(ctx)?;
            for row in ctx.query_rows(&sql)? {
                let (row_year, row_month) = (column(&row, "year"), column(&row, "month"));
                let year_text = String::from_utf8_lossy(&row_year).into_owned();
                let month_num = number(&row, "month");
                let url = permalinks::get_month_link(ctx, &year_text, month_num)?;
                let localized_month = loaded_loc.wp_locale.get_month(month_num as u32);
                let month_str = if localized_month.is_empty() {
                    month_name(month_num)?
                } else {
                    localized_month
                };
                let text = format!("{month_str} {}", number(&row, "year"));
                let selected = is_archive && year == row_year && monthnum == row_month;
                let after = count_after(&row);
                output.extend(archives_link(
                    ctx,
                    &url,
                    text.as_bytes(),
                    &format,
                    &after,
                    selected,
                )?);
            }
        }
        b"yearly" => {
            let sql = format!(
                "SELECT YEAR(post_date) AS `year`, count(ID) as posts FROM {posts} {join_} {where_} GROUP BY YEAR(post_date) ORDER BY post_date {order} {limit_sql}"
            );
            for row in ctx.query_rows(&sql)? {
                let row_year = column(&row, "year");
                let year_text = String::from_utf8_lossy(&row_year).into_owned();
                let url = permalinks::get_year_link(ctx, &year_text)?;
                let text = number(&row, "year").to_string();
                let selected = is_archive && year == row_year;
                let after = count_after(&row);
                output.extend(archives_link(
                    ctx,
                    &url,
                    text.as_bytes(),
                    &format,
                    &after,
                    selected,
                )?);
            }
        }
        b"daily" => {
            let sql = format!(
                "SELECT YEAR(post_date) AS `year`, MONTH(post_date) AS `month`, DAYOFMONTH(post_date) AS `dayofmonth`, count(ID) as posts FROM {posts} {join_} {where_} GROUP BY YEAR(post_date), MONTH(post_date), DAYOFMONTH(post_date) ORDER BY post_date {order} {limit_sql}"
            );
            for row in ctx.query_rows(&sql)? {
                let (row_year, row_month, row_day) = (
                    column(&row, "year"),
                    column(&row, "month"),
                    column(&row, "dayofmonth"),
                );
                let year_text = String::from_utf8_lossy(&row_year).into_owned();
                let (m, d) = (number(&row, "month"), number(&row, "dayofmonth"));
                let url = permalinks::get_day_link(ctx, &year_text, m, d)?;
                let date = format!("{}-{m:02}-{d:02} 00:00:00", number(&row, "year"));
                let text = local_date(ctx, &date)?;
                let selected =
                    is_archive && year == row_year && monthnum == row_month && day == row_day;
                let after = count_after(&row);
                output.extend(archives_link(ctx, &url, &text, &format, &after, selected)?);
            }
        }
        b"weekly" => {
            let start_of_week = wprs_options::get(ctx, "start_of_week", None)?.to_int();
            let column_sql = match start_of_week {
                1 => "WEEK( `post_date`, 1 )".to_string(),
                2..=6 => {
                    format!("WEEK( DATE_SUB( `post_date`, INTERVAL {start_of_week} DAY ), 0 )")
                }
                _ => "WEEK( `post_date`, 0 )".to_string(),
            };
            let sql = format!(
                "SELECT DISTINCT {column_sql} AS `week`, YEAR( `post_date` ) AS `yr`, DATE_FORMAT( `post_date`, '%Y-%m-%d' ) AS `yyyymmdd`, count( `ID` ) AS `posts` FROM `{posts}` {join_} {where_} GROUP BY {column_sql}, YEAR( `post_date` ) ORDER BY `post_date` {order} {limit_sql}"
            );
            let mut last: Vec<u8> = Vec::new();
            for row in ctx.query_rows(&sql)? {
                let row_week = column(&row, "week");
                if row_week == last {
                    continue;
                }
                let row_year = column(&row, "yr");
                last = row_week.clone();
                let ymd = String::from_utf8_lossy(&column(&row, "yyyymmdd")).into_owned();
                let (start, end) = week_bounds(&ymd, start_of_week)?;
                let mut text = local_date(ctx, &start)?;
                text.extend(b"&#8211;");
                text.extend(local_date(ctx, &end)?);
                let home = content::home_url(ctx, b"/")?;
                let url = wprs_formatting::query_arg::add_query_arg(
                    ctx,
                    &[
                        (b"m".to_vec(), Value::String(row_year.clone())),
                        (b"w".to_vec(), Value::String(row_week.clone())),
                    ],
                    &home,
                )
                .map_err(|e| ThemeError::Unsupported(e.0.into()))?;
                let selected = is_archive && year == row_year && week == row_week;
                let after = count_after(&row);
                output.extend(archives_link(ctx, &url, &text, &format, &after, selected)?);
            }
        }
        b"postbypost" | b"alpha" => {
            let orderby = if kind == b"alpha" {
                "post_title ASC "
            } else {
                "post_date DESC, ID DESC "
            };
            let sql =
                format!("SELECT * FROM {posts} {join_} {where_} ORDER BY {orderby} {limit_sql}");
            for row in ctx.query_rows(&sql)? {
                if column(&row, "post_date") == b"0000-00-00 00:00:00" {
                    continue;
                }
                let url = content::get_permalink(ctx, &row)?;
                let title = column(&row, "post_title");
                let text = if title.is_empty() {
                    column(&row, "ID")
                } else {
                    let id = Value::Int(number(&row, "ID"));
                    let filtered = apply_filters(ctx, "the_title", Value::String(title), &[id]);
                    wprs_php::tags::strip_tags(&strval(&filtered)?)
                };
                // get_permalink() ran sanitize_post() on the row, which casts
                // its ID to int, so get_the_ID() === $result->ID compares ints.
                let current = ctx
                    .feed_state()
                    .post
                    .as_ref()
                    .map(wprs_query::wp_query::post_id);
                let selected = current == Some(number(&row, "ID"));
                output.extend(archives_link(
                    ctx,
                    &url,
                    &text,
                    &format,
                    &base_after,
                    selected,
                )?);
            }
        }
        _ => {}
    }
    Ok(output)
}

/// get_weekstartend( $yyyymmdd, start_of_week ) as local datetime strings
/// for the start and end timestamps.
fn week_bounds(ymd: &str, start_of_week: i64) -> Result<(String, String), ThemeError> {
    use chrono::{Datelike, Duration, NaiveDate};
    let day = NaiveDate::parse_from_str(ymd, "%Y-%m-%d")
        .map_err(|_| ThemeError::Unsupported("weekly archive date".into()))?;
    let mut weekday = i64::from(day.weekday().num_days_from_sunday());
    if weekday < start_of_week {
        weekday += 7;
    }
    let start = day.and_hms_opt(0, 0, 0).unwrap() - Duration::days(weekday - start_of_week);
    let end = start + Duration::seconds(7 * 86400 - 1);
    Ok((
        start.format("%Y-%m-%d %H:%M:%S").to_string(),
        end.format("%Y-%m-%d %H:%M:%S").to_string(),
    ))
}

pub fn render<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<Vec<u8>, ThemeError> {
    default_locale(ctx)?;
    require_unhooked(
        ctx,
        &[
            "widget_archives_args",
            "widget_archives_dropdown_args",
            "date_i18n",
            "wp_date",
        ],
    )?;
    let attrs = attributes(block)?;
    let show_post_count = truthy(&attrs, "showPostCounts");
    let kind = match get(&attrs, "type") {
        Value::Null => b"monthly".to_vec(),
        Value::String(s) => s,
        _ => return unsupported("non-string archives type"),
    };
    if truthy(&attrs, "displayAsDropdown") {
        ctx.theme_state().unique_id += 1;
        let dropdown_id = format!("wp-block-archives-{}", ctx.theme_state().unique_id);
        let archives = wp_get_archives(ctx, &kind, "option", show_post_count)?;
        let wrapper_attributes = wrapper(ctx, block, b"wp-block-archives-dropdown")?;
        let label_msgid = match kind.as_slice() {
            b"yearly" => "Select Year",
            b"monthly" => "Select Month",
            b"daily" => "Select Day",
            b"weekly" => "Select Week",
            _ => "Select Post",
        };
        let label_translated = wprs_feeds::i18n::translate(ctx, label_msgid)?;
        let label = label_translated.as_bytes();
        let show_label: &[u8] = if truthy(&attrs, "showLabel") {
            b""
        } else {
            b" screen-reader-text"
        };
        let archives_text = wprs_feeds::i18n::translate(ctx, "Archives")?;
        let mut content = [
            b"<label for=\"".as_slice(),
            dropdown_id.as_bytes(),
            b"\" class=\"wp-block-archives__label",
            show_label,
            b"\">",
            &escape_html(ctx, archives_text.as_bytes())?,
            b"</label>\n\t\t<select id=\"",
            &escaped(ctx, dropdown_id.as_bytes())?,
            b"\" name=\"archive-dropdown\">\n\t\t<option value=\"\">",
            &escape_html(ctx, label)?,
            b"</option>",
            &archives,
            b"</select>",
        ]
        .concat();
        content.extend(dropdown_script(
            ctx,
            DROPDOWN_JS,
            &dropdown_id,
            "block_core_archives_build_dropdown_script",
        )?);
        return Ok(crate::blocks::wrap("div", &wrapper_attributes, &content));
    }
    let archives = wp_get_archives(ctx, &kind, "html", show_post_count)?;
    let wrapper_attributes = wrapper(ctx, block, b"wp-block-archives-list")?;
    if archives.is_empty() {
        return Ok(crate::blocks::wrap(
            "div",
            &wrapper_attributes,
            b"No archives to show.",
        ));
    }
    Ok(crate::blocks::wrap("ul", &wrapper_attributes, &archives))
}

/// The dynamic blocks this module renders (their render_callback).
pub(crate) fn renderers<C: crate::ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    use crate::blocks::Renderer;
    vec![Renderer::new(b"core/archives", |ctx, block, _| {
        render(ctx, block)
    })]
}
