//! WordPress Dashboard API & List Table hook ports.
//!
//! Mirrors `wp-admin/includes/dashboard.php` (remaining functions and hooks)
//! and `wp-admin/includes/class-wp-list-table.php` (`months_dropdown` and
//! `get_primary_column_name` filter pipelines).

use wprs_hooks::{apply_filters, do_action};
use wprs_model::ModelError;
use wprs_options as options;
use wprs_options::transients;
use wprs_php::{Key, PhpArray, Value};

use crate::admin_extras::md5_hex;
use crate::upgrade_helpers::{UpgradeDbContext, UpgradeRow};

fn row_str(row: &UpgradeRow, col: &str) -> String {
    row.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(col))
        .and_then(|(_, v)| v.as_ref())
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .unwrap_or_default()
}

fn row_i64(row: &UpgradeRow, col: &str) -> i64 {
    row_str(row, col).trim().parse().unwrap_or(0)
}

fn sql_quote(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn str_val(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn val_to_string(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

fn esc_html_basic(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#039;")
}

fn esc_url_display<C: UpgradeDbContext>(ctx: &mut C, url: &str) -> String {
    let v = wprs_formatting::url::esc_url(ctx, str_val(url), Value::Null, str_val("display"))
        .unwrap_or_else(|_| str_val(url));
    val_to_string(&v)
}

fn number_format_int(n: i64) -> String {
    let neg = n < 0;
    let digits = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    for (i, ch) in digits.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if neg {
        out.push('-');
    }
    out.chars().rev().collect()
}

fn number_format_fixed(val: f64, decimals: usize) -> String {
    let formatted = format!("{val:.decimals$}");
    if decimals == 0 {
        let neg = formatted.starts_with('-');
        let abs = formatted.trim_start_matches('-');
        let mut out = String::new();
        for (i, ch) in abs.chars().rev().enumerate() {
            if i > 0 && i % 3 == 0 {
                out.push(',');
            }
            out.push(ch);
        }
        if neg {
            out.push('-');
        }
        return out.chars().rev().collect();
    }
    if let Some((int_part, frac_part)) = formatted.split_once('.') {
        let neg = int_part.starts_with('-');
        let abs = int_part.trim_start_matches('-');
        let mut out = String::new();
        for (i, ch) in abs.chars().rev().enumerate() {
            if i > 0 && i % 3 == 0 {
                out.push(',');
            }
            out.push(ch);
        }
        if neg {
            out.push('-');
        }
        let int_fmt: String = out.chars().rev().collect();
        format!("{int_fmt}.{frac_part}")
    } else {
        formatted
    }
}

/// Input context for [`wp_dashboard_setup`].
#[derive(Debug, Clone)]
pub struct DashboardSetupInput {
    pub screen_id: String,
    pub is_network_admin: bool,
    pub is_user_admin: bool,
    pub is_blog_admin: bool,
    pub can_view_site_health: bool,
    pub can_edit_posts: bool,
    pub can_create_posts: bool,
    pub can_update_php: bool,
    pub browser_upgrade: bool,
    pub browser_insecure: bool,
    pub php_unacceptable: bool,
    pub php_lower_than_future_min: bool,
}

impl Default for DashboardSetupInput {
    fn default() -> Self {
        Self {
            screen_id: "dashboard".to_owned(),
            is_network_admin: false,
            is_user_admin: false,
            is_blog_admin: true,
            can_view_site_health: true,
            can_edit_posts: true,
            can_create_posts: true,
            can_update_php: true,
            browser_upgrade: false,
            browser_insecure: false,
            php_unacceptable: false,
            php_lower_than_future_min: false,
        }
    }
}

/// Result of [`wp_dashboard_setup`].
#[derive(Debug, Clone)]
pub struct DashboardSetupResult {
    pub widget_ids: Vec<String>,
    pub extra_widget_ids: Vec<String>,
}

/// `wp-admin/includes/dashboard.php::wp_dashboard_setup()`.
///
/// Registers core dashboard widgets for the active admin area, runs the
/// area-specific `wp_*dashboard_setup` action and `wp_*dashboard_widgets`
/// filter, and dispatches `do_meta_boxes` for `normal` and `side`.
pub fn wp_dashboard_setup<C: UpgradeDbContext>(
    ctx: &mut C,
    input: &DashboardSetupInput,
) -> DashboardSetupResult {
    let mut widget_ids = Vec::new();

    if input.browser_upgrade {
        widget_ids.push("dashboard_browser_nag".to_owned());
    }
    if input.php_unacceptable && input.can_update_php {
        widget_ids.push("dashboard_php_nag".to_owned());
    }
    if input.can_view_site_health && !input.is_network_admin {
        widget_ids.push("dashboard_site_health".to_owned());
    }
    if input.is_blog_admin && input.can_edit_posts {
        widget_ids.push("dashboard_right_now".to_owned());
    }
    if input.is_network_admin {
        widget_ids.push("network_dashboard_right_now".to_owned());
    }
    if input.is_blog_admin {
        widget_ids.push("dashboard_activity".to_owned());
    }
    if input.is_blog_admin && input.can_create_posts {
        widget_ids.push("dashboard_quick_press".to_owned());
    }
    widget_ids.push("dashboard_primary".to_owned());

    let extra_val = if input.is_network_admin {
        do_action(ctx, "wp_network_dashboard_setup", &[]);
        apply_filters(
            ctx,
            "wp_network_dashboard_widgets",
            Value::Array(PhpArray::new()),
            &[],
        )
    } else if input.is_user_admin {
        do_action(ctx, "wp_user_dashboard_setup", &[]);
        apply_filters(
            ctx,
            "wp_user_dashboard_widgets",
            Value::Array(PhpArray::new()),
            &[],
        )
    } else {
        do_action(ctx, "wp_dashboard_setup", &[]);
        apply_filters(
            ctx,
            "wp_dashboard_widgets",
            Value::Array(PhpArray::new()),
            &[],
        )
    };

    let mut extra_widget_ids = Vec::new();
    if let Value::Array(arr) = extra_val {
        for (_, v) in arr.iter() {
            let wid = val_to_string(v);
            if !wid.is_empty() {
                extra_widget_ids.push(wid.clone());
                widget_ids.push(wid);
            }
        }
    }

    do_action(
        ctx,
        "do_meta_boxes",
        &[str_val(&input.screen_id), str_val("normal"), str_val("")],
    );
    do_action(
        ctx,
        "do_meta_boxes",
        &[str_val(&input.screen_id), str_val("side"), str_val("")],
    );

    DashboardSetupResult {
        widget_ids,
        extra_widget_ids,
    }
}

/// `wp-admin/includes/dashboard.php::wp_dashboard_right_now()` hook outputs.
#[derive(Debug, Clone)]
pub struct RightNowHooksResult {
    pub glance_items_html: String,
    pub privacy_html: String,
}

/// Runs the filter and action hooks inside `wp_dashboard_right_now()`:
/// `dashboard_glance_items`, `privacy_on_link_title`, `privacy_on_link_text`,
/// `rightnow_end`, and `activity_box_end`.
pub fn wp_dashboard_right_now_hooks<C: UpgradeDbContext>(
    ctx: &mut C,
    is_network_admin: bool,
    is_user_admin: bool,
    can_manage_options: bool,
    blog_public: bool,
) -> RightNowHooksResult {
    let elements_val = apply_filters(
        ctx,
        "dashboard_glance_items",
        Value::Array(PhpArray::new()),
        &[],
    );
    let mut elements = Vec::new();
    if let Value::Array(arr) = elements_val {
        for (_, v) in arr.iter() {
            elements.push(val_to_string(v));
        }
    }
    let glance_items_html = if elements.is_empty() {
        String::new()
    } else {
        format!("<li>{}</li>\n", elements.join("</li>\n<li>"))
    };

    let privacy_html = if !is_network_admin && !is_user_admin && can_manage_options && !blog_public
    {
        let title = val_to_string(&apply_filters(
            ctx,
            "privacy_on_link_title",
            str_val(""),
            &[],
        ));
        let content = val_to_string(&apply_filters(
            ctx,
            "privacy_on_link_text",
            str_val("Search engines discouraged"),
            &[],
        ));
        let title_attr = if title.is_empty() {
            String::new()
        } else {
            format!(" title='{title}'")
        };
        format!(
            "<p class='search-engines-info'><a href='options-reading.php'{title_attr}>{content}</a></p>"
        )
    } else {
        String::new()
    };

    do_action(ctx, "rightnow_end", &[]);
    do_action(ctx, "activity_box_end", &[]);

    RightNowHooksResult {
        glance_items_html,
        privacy_html,
    }
}

/// Input for [`wp_network_dashboard_right_now`].
#[derive(Debug, Clone)]
pub struct NetworkRightNowInput {
    pub can_create_sites: bool,
    pub can_create_users: bool,
    pub network_admin_base_url: String,
    pub user_count: i64,
    pub blog_count: i64,
}

/// `wp-admin/includes/dashboard.php::wp_network_dashboard_right_now()`.
///
/// Renders the Network Admin 'Right Now' dashboard widget and dispatches
/// `wpmuadminresult`, `mu_rightnow_end`, and `mu_activity_box_end`.
pub fn wp_network_dashboard_right_now<C: UpgradeDbContext>(
    ctx: &mut C,
    input: &NetworkRightNowInput,
) -> String {
    let base = input.network_admin_base_url.trim_end_matches('/');
    let mut actions: Vec<(&str, String)> = Vec::new();
    if input.can_create_sites {
        actions.push((
            "create-site",
            format!("<a href=\"{base}/site-new.php\">Create a New Site</a>"),
        ));
    }
    if input.can_create_users {
        actions.push((
            "create-user",
            format!("<a href=\"{base}/user-new.php\">Create a New User</a>"),
        ));
    }

    let user_text = if input.user_count == 1 {
        format!("{} user", number_format_int(input.user_count))
    } else {
        format!("{} users", number_format_int(input.user_count))
    };
    let blog_text = if input.blog_count == 1 {
        format!("{} site", number_format_int(input.blog_count))
    } else {
        format!("{} sites", number_format_int(input.blog_count))
    };
    let sentence = format!("You have {blog_text} and {user_text}.");

    let mut out = String::new();
    if !actions.is_empty() {
        out.push_str("<ul class=\"subsubsub\">");
        let items: Vec<String> = actions
            .iter()
            .map(|(class, link)| format!("\t<li class='{class}'>{link}"))
            .collect();
        out.push_str(&items.join(" |</li>\n"));
        out.push_str("</li>\n</ul>");
    }
    out.push_str("\t<br class=\"clear\" />\n\n\t<p class=\"youhave\">");
    out.push_str(&sentence);
    out.push_str("</p>\n\n\n\t");

    do_action(ctx, "wpmuadminresult", &[]);

    let users_url = esc_url_display(ctx, &format!("{base}/users.php"));
    let sites_url = esc_url_display(ctx, &format!("{base}/sites.php"));
    out.push_str(&format!(
        "\n\t<form action=\"{users_url}\" method=\"get\">\n\t\t<p>\n\t\t\t<label class=\"screen-reader-text\" for=\"search-users\">\n\t\t\t\tSearch Users\t\t\t</label>\n\t\t\t<input type=\"search\" name=\"s\" value=\"\" size=\"30\" autocomplete=\"off\" id=\"search-users\" />\n\t\t\t<input type=\"submit\" id=\"submit_users\" class=\"button\" value=\"Search Users\"  />\t\t</p>\n\t</form>\n\n\t<form action=\"{sites_url}\" method=\"get\">\n\t\t<p>\n\t\t\t<label class=\"screen-reader-text\" for=\"search-sites\">\n\t\t\t\tSearch Sites\t\t\t</label>\n\t\t\t<input type=\"search\" name=\"s\" value=\"\" size=\"30\" autocomplete=\"off\" id=\"search-sites\" />\n\t\t\t<input type=\"submit\" id=\"submit_sites\" class=\"button\" value=\"Search Sites\"  />\t\t</p>\n\t</form>\n\t"
    ));

    do_action(ctx, "mu_rightnow_end", &[]);
    do_action(ctx, "mu_activity_box_end", &[]);
    out
}

/// `wp-admin/includes/dashboard.php::wp_dashboard_quick_press()` `enter_title_here` filter.
pub fn wp_dashboard_quick_press_title_label<C: UpgradeDbContext>(
    ctx: &mut C,
    post_val: &Value,
) -> String {
    val_to_string(&apply_filters(
        ctx,
        "enter_title_here",
        str_val("Title"),
        std::slice::from_ref(post_val),
    ))
}

/// Draft row for [`wp_dashboard_recent_drafts`].
#[derive(Debug, Clone)]
pub struct DashboardDraft {
    pub id: i64,
    pub title: String,
    pub content: String,
    pub edit_url: String,
    pub time_iso: String,
    pub time_display: String,
}

fn trim_words(text: &str, num_words: usize) -> String {
    // Mirrors wp_trim_words() for plain text content.
    let mut stripped = String::with_capacity(text.len());
    let mut in_tag = false;
    for ch in text.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => stripped.push(ch),
            _ => {}
        }
    }
    let words: Vec<&str> = stripped.split_whitespace().collect();
    if words.len() > num_words {
        format!("{}&hellip;", words[..num_words].join(" "))
    } else {
        words.join(" ")
    }
}

/// `wp-admin/includes/dashboard.php::wp_dashboard_recent_drafts()`.
///
/// When `drafts` is `None`, builds default query args, runs the
/// `dashboard_recent_drafts_query_args` filter, and loads matching drafts from
/// the database. Renders up to 3 drafts plus a "View all drafts" link if more
/// than 3 exist.
pub fn wp_dashboard_recent_drafts<C: UpgradeDbContext>(
    ctx: &mut C,
    drafts: Option<&[DashboardDraft]>,
    admin_base_url: &str,
    current_user_id: i64,
) -> Result<String, ModelError> {
    let owned_drafts: Vec<DashboardDraft>;
    let list: &[DashboardDraft] = if let Some(d) = drafts {
        d
    } else {
        let mut q = PhpArray::new();
        q.insert(key("post_type"), str_val("post"));
        q.insert(key("post_status"), str_val("draft"));
        q.insert(key("author"), Value::Int(current_user_id));
        q.insert(key("posts_per_page"), Value::Int(4));
        q.insert(key("orderby"), str_val("modified"));
        q.insert(key("order"), str_val("DESC"));
        let filtered = apply_filters(
            ctx,
            "dashboard_recent_drafts_query_args",
            Value::Array(q),
            &[],
        );
        let (post_type, post_status, author, limit, order) = match &filtered {
            Value::Array(a) => {
                let pt = a
                    .get(&key("post_type"))
                    .map(val_to_string)
                    .unwrap_or_else(|| "post".to_owned());
                let ps = a
                    .get(&key("post_status"))
                    .map(val_to_string)
                    .unwrap_or_else(|| "draft".to_owned());
                let au = a
                    .get(&key("author"))
                    .map(Value::to_int)
                    .unwrap_or(current_user_id);
                let lim = a
                    .get(&key("posts_per_page"))
                    .map(Value::to_int)
                    .unwrap_or(4)
                    .max(0);
                let ord = a
                    .get(&key("order"))
                    .map(val_to_string)
                    .unwrap_or_else(|| "DESC".to_owned());
                let ord_sql = if ord.eq_ignore_ascii_case("ASC") {
                    "ASC"
                } else {
                    "DESC"
                };
                (pt, ps, au, lim, ord_sql)
            }
            _ => (
                "post".to_owned(),
                "draft".to_owned(),
                current_user_id,
                4,
                "DESC",
            ),
        };
        let prefix = ctx.upgrade_prefix().to_owned();
        let sql = format!(
            "SELECT ID, post_title, post_content, post_date FROM `{prefix}posts` \
             WHERE post_type = {} AND post_status = {} AND post_author = {author} \
             ORDER BY post_modified {order} LIMIT {limit}",
            sql_quote(&post_type),
            sql_quote(&post_status),
        );
        let rows = ctx.upgrade_query_rows(&sql)?;
        let tz_val = options::get(ctx, "timezone_string", None)?;
        let gmt_val = options::get(ctx, "gmt_offset", None)?;
        let site_zone = wprs_formatting::time::wp_timezone(&tz_val, &gmt_val)
            .1
            .unwrap_or(wprs_formatting::time::SiteZone::Fixed(0));
        let base = admin_base_url.trim_end_matches('/');
        owned_drafts = rows
            .into_iter()
            .map(|r| {
                let id = row_i64(&r, "ID");
                let raw_title = row_str(&r, "post_title");
                let title = if raw_title.is_empty() {
                    "(no title)".to_owned()
                } else {
                    raw_title
                };
                let content = row_str(&r, "post_content");
                let date_str = row_str(&r, "post_date");
                let time_iso = val_to_string(&wprs_formatting::time::mysql2date(
                    ctx,
                    b"c",
                    date_str.as_bytes(),
                    true,
                    site_zone,
                ));
                let time_display = val_to_string(&wprs_formatting::time::mysql2date(
                    ctx,
                    b"F j, Y",
                    date_str.as_bytes(),
                    true,
                    site_zone,
                ));
                DashboardDraft {
                    id,
                    title,
                    content,
                    edit_url: format!("{base}/post.php?post={id}&action=edit"),
                    time_iso,
                    time_display,
                }
            })
            .collect();
        if owned_drafts.is_empty() {
            return Ok(String::new());
        }
        &owned_drafts
    };

    if list.is_empty() {
        return Ok(String::new());
    }

    let base = admin_base_url.trim_end_matches('/');
    let mut out = String::from("<div class=\"drafts\">");
    if list.len() > 3 {
        let view_all = esc_url_display(ctx, &format!("{base}/edit.php?post_status=draft"));
        out.push_str(&format!(
            "<p class=\"view-all\"><a href=\"{view_all}\">View all drafts</a></p>\n"
        ));
    }
    out.push_str("<h2 class=\"hide-if-no-js\">Your Recent Drafts</h2>\n<ul>");
    for draft in list.iter().take(3) {
        let url = esc_url_display(ctx, &draft.edit_url);
        let title_esc = esc_html_basic(&draft.title);
        let aria = format!("Edit &#8220;{title_esc}&#8221;");
        out.push_str("<li>\n");
        out.push_str(&format!(
            "<div class=\"draft-title\"><a href=\"{url}\" aria-label=\"{aria}\">{title_esc}</a><time datetime=\"{}\">{}</time></div>",
            draft.time_iso, draft.time_display
        ));
        let trimmed = trim_words(&draft.content, 10);
        if !trimmed.is_empty() {
            out.push_str(&format!("<p class=\"draft-content\">{trimmed}</p>"));
        }
        out.push_str("</li>\n");
    }
    out.push_str("</ul>\n</div>");
    Ok(out)
}

/// `wp-admin/includes/dashboard.php::_wp_dashboard_recent_comments_row()`
/// `comment_row_actions` filter dispatch.
pub fn filter_dashboard_comment_row_actions<C: UpgradeDbContext>(
    ctx: &mut C,
    actions: PhpArray,
    comment_val: &Value,
) -> PhpArray {
    let mut non_empty = PhpArray::new();
    for (k, v) in actions.iter() {
        if v.to_bool() {
            non_empty.insert(k.clone(), v.clone());
        }
    }
    match apply_filters(
        ctx,
        "comment_row_actions",
        Value::Array(non_empty),
        std::slice::from_ref(comment_val),
    ) {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    }
}

/// `wp-admin/includes/dashboard.php::wp_dashboard_recent_posts()`
/// `dashboard_recent_posts_query_args` filter dispatch.
pub fn wp_dashboard_recent_posts_query_args<C: UpgradeDbContext>(
    ctx: &mut C,
    status: &str,
    order: &str,
    max: i64,
) -> Value {
    let mut q = PhpArray::new();
    q.insert(key("post_type"), str_val("post"));
    q.insert(key("post_status"), str_val(status));
    q.insert(key("orderby"), str_val("date"));
    q.insert(key("order"), str_val(order));
    q.insert(key("posts_per_page"), Value::Int(max));
    q.insert(key("no_found_rows"), Value::Bool(true));
    q.insert(key("cache_results"), Value::Bool(true));
    q.insert(
        key("perm"),
        str_val(if status == "future" {
            "editable"
        } else {
            "readable"
        }),
    );
    apply_filters(
        ctx,
        "dashboard_recent_posts_query_args",
        Value::Array(q),
        &[],
    )
}

/// `wp-admin/includes/dashboard.php::wp_dashboard_primary()` feed configuration
/// with all 7 `dashboard_primary_*` / `dashboard_secondary_*` filters applied.
pub fn wp_dashboard_primary_feeds<C: UpgradeDbContext>(ctx: &mut C) -> PhpArray {
    let mut news = PhpArray::new();
    news.insert(
        key("link"),
        apply_filters(
            ctx,
            "dashboard_primary_link",
            str_val("https://wordpress.org/news/"),
            &[],
        ),
    );
    news.insert(
        key("url"),
        apply_filters(
            ctx,
            "dashboard_primary_feed",
            str_val("https://wordpress.org/news/feed/"),
            &[],
        ),
    );
    news.insert(
        key("title"),
        apply_filters(
            ctx,
            "dashboard_primary_title",
            str_val("WordPress Blog"),
            &[],
        ),
    );
    news.insert(key("items"), Value::Int(2));
    news.insert(key("show_summary"), Value::Int(0));
    news.insert(key("show_author"), Value::Int(0));
    news.insert(key("show_date"), Value::Int(0));

    let mut planet = PhpArray::new();
    planet.insert(
        key("link"),
        apply_filters(
            ctx,
            "dashboard_secondary_link",
            str_val("https://planet.wordpress.org/"),
            &[],
        ),
    );
    planet.insert(
        key("url"),
        apply_filters(
            ctx,
            "dashboard_secondary_feed",
            str_val("https://planet.wordpress.org/feed/"),
            &[],
        ),
    );
    planet.insert(
        key("title"),
        apply_filters(
            ctx,
            "dashboard_secondary_title",
            str_val("Other WordPress News"),
            &[],
        ),
    );
    planet.insert(
        key("items"),
        apply_filters(ctx, "dashboard_secondary_items", Value::Int(3), &[]),
    );
    planet.insert(key("show_summary"), Value::Int(0));
    planet.insert(key("show_author"), Value::Int(0));
    planet.insert(key("show_date"), Value::Int(0));

    let mut feeds = PhpArray::new();
    feeds.insert(key("news"), Value::Array(news));
    feeds.insert(key("planet"), Value::Array(planet));
    feeds
}

/// `wp-admin/includes/dashboard.php::wp_dashboard_primary_output()`.
pub fn wp_dashboard_primary_output<F>(_widget_id: &str, feeds: &PhpArray, mut render: F) -> String
where
    F: FnMut(&str, &PhpArray) -> String,
{
    let mut out = String::new();
    for (k, v) in feeds.iter() {
        let feed_type = match k {
            Key::String(b) => String::from_utf8_lossy(b).into_owned(),
            Key::Int(n) => n.to_string(),
        };
        let mut args = match v {
            Value::Array(a) => a.clone(),
            _ => PhpArray::new(),
        };
        args.insert(key("type"), str_val(&feed_type));
        let url = args.get(&key("url")).map(val_to_string).unwrap_or_default();
        out.push_str("<div class=\"rss-widget\">");
        out.push_str(&render(&url, &args));
        out.push_str("</div>");
    }
    out
}

/// `wp-admin/includes/dashboard.php::wp_dashboard_rss_output()`.
pub fn wp_dashboard_rss_output<C: UpgradeDbContext, F>(
    ctx: &mut C,
    widget_id: &str,
    mut render: F,
) -> Result<String, ModelError>
where
    F: FnMut(&Value) -> String,
{
    let widgets = options::get(ctx, "dashboard_widget_options", None)?;
    let entry = match &widgets {
        Value::Array(a) => a.get(&key(widget_id)).cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    };
    Ok(format!(
        "<div class=\"rss-widget\">{}</div>",
        render(&entry)
    ))
}

/// Returns the `dash_v2_<md5>` transient key used by `wp_dashboard_cached_rss_widget()`
/// and `wp_dashboard_rss_control()`.
pub fn dashboard_rss_cache_key(widget_id: &str, user_locale: &str) -> String {
    let raw = format!("{widget_id}_{user_locale}");
    format!("dash_v2_{}", md5_hex(raw.as_bytes()))
}

/// `wp-admin/includes/dashboard.php::wp_dashboard_rss_control()`.
///
/// Updates `dashboard_widget_options` and invalidates the `dash_v2_<md5>`
/// transient when `post_rss` is provided, and returns the rendered RSS form HTML.
pub fn wp_dashboard_rss_control<C: UpgradeDbContext>(
    ctx: &mut C,
    widget_id: &str,
    post_rss: Option<&PhpArray>,
    form_inputs: &PhpArray,
    user_locale: &str,
) -> Result<String, ModelError> {
    let mut widget_options = match options::get(ctx, "dashboard_widget_options", None)? {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    };
    let mut entry = match widget_options.get(&key(widget_id)) {
        Some(Value::Array(a)) => a.clone(),
        _ => PhpArray::new(),
    };
    let number: i64 = 1;
    entry.insert(key("number"), Value::Int(number));

    if let Some(rss_in) = post_rss {
        let mut processed = PhpArray::new();
        let url = rss_in
            .get(&key("url"))
            .map(val_to_string)
            .unwrap_or_default()
            .trim()
            .to_owned();
        let title = rss_in
            .get(&key("title"))
            .map(val_to_string)
            .unwrap_or_default()
            .trim()
            .to_owned();
        let mut items = rss_in.get(&key("items")).map(Value::to_int).unwrap_or(10);
        if !(1..=20).contains(&items) {
            items = 10;
        }
        let show_summary = i64::from(rss_in.get(&key("show_summary")).is_some_and(Value::to_bool));
        let show_author = i64::from(rss_in.get(&key("show_author")).is_some_and(Value::to_bool));
        let show_date = i64::from(rss_in.get(&key("show_date")).is_some_and(Value::to_bool));

        processed.insert(key("url"), str_val(&url));
        processed.insert(key("title"), str_val(&title));
        processed.insert(key("items"), Value::Int(items));
        processed.insert(key("show_summary"), Value::Int(show_summary));
        processed.insert(key("show_author"), Value::Int(show_author));
        processed.insert(key("show_date"), Value::Int(show_date));
        processed.insert(key("number"), Value::Int(number));

        entry = processed;
        widget_options.insert(key(widget_id), Value::Array(entry.clone()));
        options::update(
            ctx,
            "dashboard_widget_options",
            Value::Array(widget_options),
            &Value::Bool(false),
        )?;

        let cache_key = dashboard_rss_cache_key(widget_id, user_locale);
        let _ = transients::delete(ctx, &cache_key)?;
    }

    let url = entry
        .get(&key("url"))
        .map(val_to_string)
        .unwrap_or_default();
    let title = entry
        .get(&key("title"))
        .map(val_to_string)
        .unwrap_or_default();
    let mut items = entry.get(&key("items")).map(Value::to_int).unwrap_or(10);
    if !(1..=20).contains(&items) {
        items = 10;
    }
    let show_summary = entry.get(&key("show_summary")).is_some_and(Value::to_bool);
    let show_author = entry.get(&key("show_author")).is_some_and(Value::to_bool);
    let show_date = entry.get(&key("show_date")).is_some_and(Value::to_bool);

    let show_input = |name: &str| -> bool {
        form_inputs
            .get(&key(name))
            .map(Value::to_bool)
            .unwrap_or(true)
    };

    let mut out = String::new();
    if show_input("url") {
        let url_esc = esc_url_display(ctx, &url);
        out.push_str(&format!(
            "\t<p><label for=\"rss-url-{number}\">Enter the RSS feed URL here:</label>\n\t<input class=\"widefat\" id=\"rss-url-{number}\" name=\"widget-rss[{number}][url]\" type=\"text\" value=\"{url_esc}\" /></p>\n"
        ));
    }
    if show_input("title") {
        let title_esc = esc_html_basic(&title);
        out.push_str(&format!(
            "\t<p><label for=\"rss-title-{number}\">Give the feed a title (optional):</label>\n\t<input class=\"widefat\" id=\"rss-title-{number}\" name=\"widget-rss[{number}][title]\" type=\"text\" value=\"{title_esc}\" /></p>\n"
        ));
    }
    if show_input("items") {
        out.push_str(&format!(
            "\t<p><label for=\"rss-items-{number}\">How many items would you like to display?</label>\n\t<select id=\"rss-items-{number}\" name=\"widget-rss[{number}][items]\">\n"
        ));
        for i in 1..=20 {
            let sel = if items == i {
                " selected='selected'"
            } else {
                ""
            };
            out.push_str(&format!("<option value='{i}' {sel}>{i}</option>"));
        }
        out.push_str("\t</select></p>\n");
    }
    if show_input("show_summary") {
        let chk = if show_summary {
            " checked='checked'"
        } else {
            ""
        };
        out.push_str(&format!(
            "\t<p><input id=\"rss-show-summary-{number}\" name=\"widget-rss[{number}][show_summary]\" type=\"checkbox\" value=\"1\"{chk} />\n\t<label for=\"rss-show-summary-{number}\">Display item content?</label></p>\n"
        ));
    }
    if show_input("show_author") {
        let chk = if show_author {
            " checked='checked'"
        } else {
            ""
        };
        out.push_str(&format!(
            "\t<p><input id=\"rss-show-author-{number}\" name=\"widget-rss[{number}][show_author]\" type=\"checkbox\" value=\"1\"{chk} />\n\t<label for=\"rss-show-author-{number}\">Display item author if available?</label></p>\n"
        ));
    }
    if show_input("show_date") {
        let chk = if show_date { " checked='checked'" } else { "" };
        out.push_str(&format!(
            "\t<p><input id=\"rss-show-date-{number}\" name=\"widget-rss[{number}][show_date]\" type=\"checkbox\" value=\"1\"{chk} />\n\t<label for=\"rss-show-date-{number}\">Display item date?</label></p>\n"
        ));
    }
    for (k, v) in form_inputs.iter() {
        if !v.to_bool() {
            let name = match k {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(n) => n.to_string(),
            };
            let val_str = entry.get(k).map(val_to_string).unwrap_or_default();
            out.push_str(&format!(
                "\t<input type=\"hidden\" name=\"widget-rss[{number}][{name}]\" value=\"{}\" />\n",
                esc_html_basic(&val_str)
            ));
        }
    }
    Ok(out)
}

/// `wp-admin/includes/dashboard.php::wp_dashboard_events_news()`.
pub fn wp_dashboard_events_news<C: UpgradeDbContext>(
    ctx: &mut C,
    community_markup: &str,
    primary_html: &str,
) -> String {
    let news_url = esc_url_display(ctx, "https://wordpress.org/news/");
    format!(
        "{community_markup}\n\t<div class=\"wordpress-news hide-if-no-js\">\n\t\t{primary_html}\t</div>\n\n\t<p class=\"community-events-footer\">\n\t\t<a href=\"https://make.wordpress.org/community/meetups-landing-page\" target=\"_blank\">Meetups <span class=\"screen-reader-text\"> (opens in a new tab)</span><span aria-hidden=\"true\" class=\"dashicons dashicons-external\"></span></a>\n\t\t|\n\n\t\t<a href=\"https://central.wordcamp.org/schedule/\" target=\"_blank\">WordCamps <span class=\"screen-reader-text\"> (opens in a new tab)</span><span aria-hidden=\"true\" class=\"dashicons dashicons-external\"></span></a>\n\t\t|\n\n\t\t<a href=\"{news_url}\" target=\"_blank\">News <span class=\"screen-reader-text\"> (opens in a new tab)</span><span aria-hidden=\"true\" class=\"dashicons dashicons-external\"></span></a>\t</p>\n\n\t"
    )
}

/// `wp-admin/includes/dashboard.php::wp_dashboard_quota()`.
///
/// Returns `(Some(true), "")` when not multisite, user cannot upload files, or
/// `upload_space_check_disabled` is truthy; otherwise returns `(None, html)`.
pub fn wp_dashboard_quota<C: UpgradeDbContext>(
    ctx: &mut C,
    is_multisite: bool,
    can_upload_files: bool,
    upload_space_check_disabled: bool,
    quota_mb: f64,
    used_mb: f64,
    upload_url: &str,
) -> (Option<bool>, String) {
    if !is_multisite || !can_upload_files || upload_space_check_disabled {
        return (Some(true), String::new());
    }
    let percent_raw = if used_mb > quota_mb {
        100.0
    } else if quota_mb > 0.0 {
        (used_mb / quota_mb) * 100.0
    } else {
        0.0
    };
    let used_class = if percent_raw >= 70.0 { " warning" } else { "" };
    let used_rounded = (used_mb * 100.0).round() / 100.0;
    let percent_fmt = number_format_fixed(percent_raw, 0);
    let quota_fmt = number_format_fixed(quota_mb, 0);
    let used_fmt = number_format_fixed(used_rounded, 2);
    let url = esc_url_display(ctx, upload_url);

    let html = format!(
        "\t<h3 class=\"mu-storage\">Storage Space</h3>\n\t<div class=\"mu-storage\">\n\t<ul>\n\t\t<li class=\"storage-count\">\n\t\t\t<a href=\"{url}\">{quota_fmt} MB Space Allowed<span class=\"screen-reader-text\"> (Manage Uploads)</span></a>\t\t</li><li class=\"storage-count {used_class}\">\n\t\t\t<a href=\"{url}\" class=\"musublink\">{used_fmt} MB ({percent_fmt}%) Space Used<span class=\"screen-reader-text\"> (Manage Uploads)</span></a>\t\t</li>\n\t</ul>\n\t</div>\n\t"
    );
    (None, html)
}

/// `wp-admin/includes/dashboard.php::wp_dashboard_browser_nag()` `browse-happy-notice` filter.
pub fn filter_browse_happy_notice<C: UpgradeDbContext>(
    ctx: &mut C,
    notice: &str,
    response: Value,
) -> String {
    val_to_string(&apply_filters(
        ctx,
        "browse-happy-notice",
        str_val(notice),
        &[response],
    ))
}

/// `wp-admin/includes/class-wp-list-table.php::WP_List_Table::months_dropdown()`
/// with `disable_months_dropdown`, `pre_months_dropdown_query`, and
/// `months_dropdown_results` filters.
pub fn list_table_months_dropdown<C: UpgradeDbContext>(
    ctx: &mut C,
    post_type: &str,
    post_status_param: Option<&str>,
    selected_month: i64,
    filter_by_date_label: &str,
) -> Result<String, ModelError> {
    const MONTHS: [&str; 12] = [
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

    if apply_filters(
        ctx,
        "disable_months_dropdown",
        Value::Bool(false),
        &[str_val(post_type)],
    )
    .to_bool()
    {
        return Ok(String::new());
    }

    let pre = apply_filters(
        ctx,
        "pre_months_dropdown_query",
        Value::Bool(false),
        &[str_val(post_type)],
    );

    let months_val = if matches!(pre, Value::Array(_)) {
        pre
    } else {
        let prefix = ctx.upgrade_prefix().to_owned();
        let extra_sql = match post_status_param {
            Some("trash") => " AND post_status = 'trash'".to_owned(),
            _ => "AND post_status != 'auto-draft' AND post_status != 'trash'".to_owned(),
        };
        let sql = format!(
            "SELECT DISTINCT YEAR( post_date ) AS year, MONTH( post_date ) AS month \
             FROM `{prefix}posts` \
             WHERE post_type = {} {extra_sql} \
             ORDER BY post_date DESC",
            sql_quote(post_type),
        );
        let rows = ctx.upgrade_query_rows(&sql)?;
        let mut arr = PhpArray::new();
        for (idx, row) in rows.into_iter().enumerate() {
            let mut props = PhpArray::new();
            props.insert(key("year"), str_val(&row_str(&row, "year")));
            props.insert(key("month"), str_val(&row_str(&row, "month")));
            arr.insert(
                Key::Int(idx as i64),
                Value::Object {
                    class: "stdClass".into(),
                    properties: props,
                },
            );
        }
        Value::Array(arr)
    };

    let filtered = apply_filters(
        ctx,
        "months_dropdown_results",
        months_val,
        &[str_val(post_type)],
    );

    let items: Vec<(i64, i64)> = match &filtered {
        Value::Array(arr) => arr
            .iter()
            .map(|(_, v)| match v {
                Value::Object { properties, .. } | Value::Array(properties) => (
                    properties.get(&key("year")).map(Value::to_int).unwrap_or(0),
                    properties
                        .get(&key("month"))
                        .map(Value::to_int)
                        .unwrap_or(0),
                ),
                _ => (0, 0),
            })
            .collect(),
        _ => Vec::new(),
    };

    if items.is_empty() || (items.len() == 1 && items[0].1 == 0) {
        return Ok(String::new());
    }

    let sel_zero = if selected_month == 0 {
        " selected='selected'"
    } else {
        ""
    };
    let mut out = format!(
        "\t\t<label for=\"filter-by-date\" class=\"screen-reader-text\">{filter_by_date_label}</label>\n\t\t<select name=\"m\" id=\"filter-by-date\">\n\t\t\t<option{sel_zero} value=\"0\">All dates</option>\n\t\t"
    );
    for (year, month) in items {
        if year == 0 {
            continue;
        }
        let ym = format!("{year}{month:02}");
        let sel = if selected_month.to_string() == ym {
            " selected='selected'"
        } else {
            ""
        };
        let month_name = MONTHS
            .get((month as usize).saturating_sub(1))
            .copied()
            .unwrap_or("");
        out.push_str(&format!(
            "<option {sel} value='{ym}'>{month_name} {year}</option>\n"
        ));
    }
    out.push_str("\t\t</select>\n\t\t");
    Ok(out)
}

/// `wp-admin/includes/class-wp-list-table.php::WP_List_Table::get_primary_column_name()`
/// with `list_table_primary_column` filter.
pub fn list_table_primary_column<C: UpgradeDbContext>(
    ctx: &mut C,
    columns: &[(String, String)],
    default_col: &str,
    screen_id: &str,
) -> String {
    let fallback_first = columns
        .iter()
        .find(|(k, _)| k != "cb")
        .map(|(k, _)| k.as_str())
        .unwrap_or("");
    let default_name = if columns.iter().any(|(k, _)| k == default_col) {
        default_col
    } else {
        fallback_first
    };
    let filtered = val_to_string(&apply_filters(
        ctx,
        "list_table_primary_column",
        str_val(default_name),
        &[str_val(screen_id)],
    ));
    if filtered.is_empty() || !columns.iter().any(|(k, _)| k == &filtered) {
        default_name.to_owned()
    } else {
        filtered
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trim_words_truncates_with_ellipsis() {
        assert_eq!(trim_words("one two three", 2), "one two&hellip;");
        assert_eq!(trim_words("one two", 5), "one two");
        assert_eq!(trim_words("<p>hello <b>world</b></p>", 5), "hello world");
    }

    #[test]
    fn number_format_inserts_commas() {
        assert_eq!(number_format_int(1234567), "1,234,567");
        assert_eq!(number_format_fixed(1234.5, 2), "1,234.50");
        assert_eq!(number_format_fixed(70.4, 0), "70");
    }
}
