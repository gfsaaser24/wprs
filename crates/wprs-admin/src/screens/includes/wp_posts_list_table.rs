//! Port of `wp-admin/includes/class-wp-posts-list-table.php` (`WP_Posts_List_Table`).
//!
//! Covers all 34 methods and 27 hooks of `WP_Posts_List_Table` against pinned WordPress 7.1.4.

use std::collections::{BTreeMap, BTreeSet};

use wprs_formatting::escaping::{EscapeContext, esc_attr, esc_html, esc_textarea};
use wprs_formatting::query_arg::add_query_arg;
use wprs_formatting::text::strip_all_tags;
use wprs_formatting::url::{UrlContext, esc_url};
use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

use crate::admin::list_table::number as number_format_i18n;
use crate::admin::list_table_api::{ListTableEnv, WpListTable};
use crate::admin::plugin_api::php_push;
use crate::admin::template_misc_api::submit_button;

fn php_string(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

fn k(s: &str) -> Key {
    Key::String(s.as_bytes().to_vec())
}

fn php_str(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn esc_attr_str<C: EscapeContext>(ctx: &mut C, s: &str) -> String {
    esc_attr(ctx, s.as_bytes())
        .map(|b| php_string(&b))
        .unwrap_or_else(|_| s.to_owned())
}

fn esc_html_str<C: EscapeContext>(ctx: &mut C, s: &str) -> String {
    esc_html(ctx, s.as_bytes())
        .map(|b| php_string(&b))
        .unwrap_or_else(|_| s.to_owned())
}

fn esc_textarea_str<C: EscapeContext>(ctx: &mut C, s: &str) -> String {
    esc_textarea(ctx, s.as_bytes())
        .map(|b| php_string(&b))
        .unwrap_or_else(|_| s.to_owned())
}

fn esc_url_str<C: UrlContext + HookContext>(ctx: &mut C, s: &str) -> String {
    esc_url(ctx, php_str(s), Value::Null, php_str("display"))
        .map(|b| php_string(&b))
        .unwrap_or_else(|_| s.to_owned())
}

fn add_query_arg_array<C: HookContext>(ctx: &mut C, args: &PhpArray, base: &str) -> String {
    let pairs: Vec<(Vec<u8>, Value)> = args
        .iter()
        .map(|(key, val)| {
            let kb = match key {
                Key::String(b) => b.clone(),
                Key::Int(n) => n.to_string().into_bytes(),
            };
            (kb, val.clone())
        })
        .collect();
    add_query_arg(ctx, &pairs, base.as_bytes())
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_else(|_| base.to_owned())
}

fn strip_tags_wp(s: &str) -> String {
    strip_all_tags::<std::convert::Infallible>(&php_str(s), false)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_else(|_| s.to_owned())
}

fn wp_trim_words(text: &str, num_words: usize, more: &str) -> String {
    let stripped = strip_tags_wp(text);
    let words: Vec<&str> = stripped.split_whitespace().collect();
    if words.len() > num_words {
        format!("{}{}", words[..num_words].join(" "), more)
    } else {
        words.join(" ")
    }
}

fn selected_attr(current: &str, value: &str) -> &'static str {
    if current == value {
        " selected='selected'"
    } else {
        ""
    }
}

fn selected_attr_space(current: &str, value: &str) -> &'static str {
    if current == value {
        "selected='selected'"
    } else {
        ""
    }
}

/// Synthetic post record used by `WP_Posts_List_Table`.
#[derive(Debug, Clone, Default)]
pub(crate) struct PostRecord {
    pub id: i64,
    pub post_type: String,
    pub post_status: String,
    pub post_title: String,
    pub post_name: String,
    pub post_excerpt: String,
    pub post_content: String,
    pub post_author: i64,
    pub post_date: String,
    pub post_date_gmt: String,
    pub post_parent: i64,
    pub post_password: String,
    pub comment_status: String,
    pub ping_status: String,
    pub comment_count: i64,
    pub menu_order: i64,
    pub page_template: String,
    pub sticky: bool,
    pub post_format: String,
    pub lock_user_id: i64,
    pub customize_changeset_uuid: String,
    pub terms: BTreeMap<String, Vec<TermRecord>>,
    pub password_required: bool,
}

impl PostRecord {
    pub(crate) fn to_value(&self) -> Value {
        let mut a = PhpArray::new();
        a.insert(k("ID"), Value::Int(self.id));
        a.insert(k("post_type"), php_str(&self.post_type));
        a.insert(k("post_status"), php_str(&self.post_status));
        a.insert(k("post_title"), php_str(&self.post_title));
        a.insert(k("post_name"), php_str(&self.post_name));
        a.insert(k("post_author"), Value::Int(self.post_author));
        a.insert(k("post_parent"), Value::Int(self.post_parent));
        Value::Array(a)
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct TermRecord {
    pub term_id: i64,
    pub name: String,
    pub slug: String,
    pub parent: i64,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct UserRecord {
    pub id: i64,
    pub user_login: String,
    pub display_name: String,
    pub avatar_html: String,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct TaxonomySpec {
    pub name: String,
    pub hierarchical: bool,
    pub show_admin_column: bool,
    pub show_in_quick_edit: bool,
    pub query_var: Option<String>,
    pub label_name: String,
    pub label_all_items: String,
    pub label_filter_by_item: String,
    pub label_no_terms: String,
    pub label_separate_items_with_commas: String,
    pub cap_assign_terms: String,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct PostTypeSpec {
    pub name: String,
    pub hierarchical: bool,
    pub viewable: bool,
    pub edit_link: String,
    pub supports: BTreeSet<String>,
    pub taxonomies: Vec<String>,
    pub label_not_found: String,
    pub label_not_found_in_trash: String,
    pub label_parent_item_colon: String,
    pub label_filter_by_date: String,
    pub cap_edit_posts: String,
    pub cap_edit_others_posts: String,
    pub cap_delete_posts: String,
    pub cap_publish_posts: String,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct MonthRow {
    pub year: i64,
    pub month: i64,
}

/// Environment for `WP_Posts_List_Table` methods.
#[derive(Debug, Clone)]
pub(crate) struct PostsListEnv {
    pub admin_url: String,
    pub home_url: String,
    pub current_user_id: i64,
    pub caps: BTreeSet<String>,
    pub post_caps: BTreeMap<(String, i64), bool>,
    pub mode: String,
    pub user_setting_mode: String,
    pub get: PhpArray,
    pub request: PhpArray,
    pub cat: i64,
    pub locked_post_status: String,
    pub avail_post_stati: Vec<String>,
    pub post_counts: BTreeMap<String, i64>,
    pub user_posts_count_db: i64,
    pub sticky_posts_option: Vec<i64>,
    pub sticky_posts_count_db: i64,
    pub empty_trash_days: i64,
    pub query_posts: Vec<PostRecord>,
    pub query_found_posts: i64,
    pub query_orderby: String,
    pub per_page: i64,
    pub user_per_page_option: Option<i64>,
    pub all_posts_by_id: BTreeMap<i64, PostRecord>,
    pub all_pages: Vec<PostRecord>,
    pub users: BTreeMap<i64, UserRecord>,
    pub dropdown_users: Vec<UserRecord>,
    pub large_user_count: bool,
    pub taxonomies: BTreeMap<String, TaxonomySpec>,
    pub post_types: BTreeMap<String, PostTypeSpec>,
    pub category_terms: Vec<TermRecord>,
    pub used_post_formats: Vec<TermRecord>,
    pub months: Vec<MonthRow>,
    pub pending_comments_map: BTreeMap<i64, i64>,
    pub page_templates: BTreeMap<String, String>,
    pub theme_post_formats: Option<Vec<String>>,
    pub show_on_front: String,
    pub page_on_front: i64,
    pub page_for_posts: i64,
    pub current_post_id: i64,
    pub hidden_columns: Vec<String>,
    pub now_ts: i64,
}

impl Default for PostsListEnv {
    fn default() -> Self {
        let mut post_types = BTreeMap::new();
        post_types.insert("post".to_owned(), default_post_type_spec("post"));
        post_types.insert("page".to_owned(), default_post_type_spec("page"));
        post_types.insert("wp_block".to_owned(), default_post_type_spec("wp_block"));

        let mut taxonomies = BTreeMap::new();
        taxonomies.insert("category".to_owned(), default_taxonomy_spec("category"));
        taxonomies.insert("post_tag".to_owned(), default_taxonomy_spec("post_tag"));
        taxonomies.insert(
            "post_format".to_owned(),
            default_taxonomy_spec("post_format"),
        );

        let mut caps = BTreeSet::new();
        for c in [
            "edit_posts",
            "edit_others_posts",
            "delete_posts",
            "publish_posts",
            "edit_pages",
            "edit_others_pages",
            "delete_pages",
            "publish_pages",
            "edit_post",
            "delete_post",
            "read_post",
            "assign_terms",
        ] {
            caps.insert(c.to_owned());
        }

        Self {
            admin_url: "http://127.0.0.1:8889/wp-admin/".to_owned(),
            home_url: "http://127.0.0.1:8889/".to_owned(),
            current_user_id: 1,
            caps,
            post_caps: BTreeMap::new(),
            mode: "list".to_owned(),
            user_setting_mode: "list".to_owned(),
            get: PhpArray::new(),
            request: PhpArray::new(),
            cat: 0,
            locked_post_status: String::new(),
            avail_post_stati: vec![
                "publish".to_owned(),
                "future".to_owned(),
                "draft".to_owned(),
                "pending".to_owned(),
                "private".to_owned(),
                "trash".to_owned(),
            ],
            post_counts: BTreeMap::new(),
            user_posts_count_db: 0,
            sticky_posts_option: Vec::new(),
            sticky_posts_count_db: 0,
            empty_trash_days: 30,
            query_posts: Vec::new(),
            query_found_posts: 0,
            query_orderby: String::new(),
            per_page: 20,
            user_per_page_option: None,
            all_posts_by_id: BTreeMap::new(),
            all_pages: Vec::new(),
            users: BTreeMap::new(),
            dropdown_users: Vec::new(),
            large_user_count: false,
            taxonomies,
            post_types,
            category_terms: Vec::new(),
            used_post_formats: Vec::new(),
            months: Vec::new(),
            pending_comments_map: BTreeMap::new(),
            page_templates: BTreeMap::new(),
            theme_post_formats: None,
            show_on_front: "posts".to_owned(),
            page_on_front: 0,
            page_for_posts: 0,
            current_post_id: 0,
            hidden_columns: Vec::new(),
            now_ts: 1_795_728_000, // 2026-11-27 UTC
        }
    }
}

pub(crate) fn default_post_type_spec(pt: &str) -> PostTypeSpec {
    match pt {
        "page" => PostTypeSpec {
            name: "page".to_owned(),
            hierarchical: true,
            viewable: true,
            edit_link: "post.php?post=%d".to_owned(),
            supports: [
                "title",
                "editor",
                "author",
                "thumbnail",
                "page-attributes",
                "custom-fields",
                "comments",
                "revisions",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            taxonomies: Vec::new(),
            label_not_found: "No pages found.".to_owned(),
            label_not_found_in_trash: "No pages found in Trash.".to_owned(),
            label_parent_item_colon: "Parent Page:".to_owned(),
            label_filter_by_date: "Filter by date".to_owned(),
            cap_edit_posts: "edit_pages".to_owned(),
            cap_edit_others_posts: "edit_others_pages".to_owned(),
            cap_delete_posts: "delete_pages".to_owned(),
            cap_publish_posts: "publish_pages".to_owned(),
        },
        "wp_block" => PostTypeSpec {
            name: "wp_block".to_owned(),
            hierarchical: false,
            viewable: false,
            edit_link: "post.php?post=%d".to_owned(),
            supports: ["title", "editor", "revisions"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
            taxonomies: Vec::new(),
            label_not_found: "No patterns found.".to_owned(),
            label_not_found_in_trash: "No patterns found in Trash.".to_owned(),
            label_parent_item_colon: String::new(),
            label_filter_by_date: "Filter by date".to_owned(),
            cap_edit_posts: "edit_posts".to_owned(),
            cap_edit_others_posts: "edit_others_posts".to_owned(),
            cap_delete_posts: "delete_posts".to_owned(),
            cap_publish_posts: "publish_posts".to_owned(),
        },
        _ => PostTypeSpec {
            name: pt.to_owned(),
            hierarchical: false,
            viewable: true,
            edit_link: "post.php?post=%d".to_owned(),
            supports: [
                "title",
                "editor",
                "author",
                "thumbnail",
                "excerpt",
                "trackbacks",
                "custom-fields",
                "comments",
                "revisions",
                "post-formats",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            taxonomies: vec![
                "category".to_owned(),
                "post_tag".to_owned(),
                "post_format".to_owned(),
            ],
            label_not_found: "No posts found.".to_owned(),
            label_not_found_in_trash: "No posts found in Trash.".to_owned(),
            label_parent_item_colon: String::new(),
            label_filter_by_date: "Filter by date".to_owned(),
            cap_edit_posts: "edit_posts".to_owned(),
            cap_edit_others_posts: "edit_others_posts".to_owned(),
            cap_delete_posts: "delete_posts".to_owned(),
            cap_publish_posts: "publish_posts".to_owned(),
        },
    }
}

pub(crate) fn default_taxonomy_spec(tax: &str) -> TaxonomySpec {
    match tax {
        "category" => TaxonomySpec {
            name: "category".to_owned(),
            hierarchical: true,
            show_admin_column: true,
            show_in_quick_edit: true,
            query_var: Some("category_name".to_owned()),
            label_name: "Categories".to_owned(),
            label_all_items: "All Categories".to_owned(),
            label_filter_by_item: "Filter by category".to_owned(),
            label_no_terms: "No categories".to_owned(),
            label_separate_items_with_commas: "Separate categories with commas".to_owned(),
            cap_assign_terms: "assign_terms".to_owned(),
        },
        "post_tag" => TaxonomySpec {
            name: "post_tag".to_owned(),
            hierarchical: false,
            show_admin_column: true,
            show_in_quick_edit: true,
            query_var: Some("tag".to_owned()),
            label_name: "Tags".to_owned(),
            label_all_items: "All Tags".to_owned(),
            label_filter_by_item: "Filter by tag".to_owned(),
            label_no_terms: "No tags".to_owned(),
            label_separate_items_with_commas: "Separate tags with commas".to_owned(),
            cap_assign_terms: "assign_terms".to_owned(),
        },
        "post_format" => TaxonomySpec {
            name: "post_format".to_owned(),
            hierarchical: false,
            show_admin_column: false,
            show_in_quick_edit: false,
            query_var: Some("post_format".to_owned()),
            label_name: "Formats".to_owned(),
            label_all_items: "All Formats".to_owned(),
            label_filter_by_item: "Filter by format".to_owned(),
            label_no_terms: "No formats".to_owned(),
            label_separate_items_with_commas: String::new(),
            cap_assign_terms: "assign_terms".to_owned(),
        },
        _ => TaxonomySpec {
            name: tax.to_owned(),
            hierarchical: false,
            show_admin_column: true,
            show_in_quick_edit: true,
            query_var: Some(tax.to_owned()),
            label_name: tax.to_owned(),
            label_all_items: format!("All {tax}"),
            label_filter_by_item: format!("Filter by {tax}"),
            label_no_terms: format!("No {tax}"),
            label_separate_items_with_commas: format!("Separate {tax} with commas"),
            cap_assign_terms: "assign_terms".to_owned(),
        },
    }
}

fn post_format_string(slug: &str) -> &'static str {
    match slug {
        "standard" => "Standard",
        "aside" => "Aside",
        "chat" => "Chat",
        "gallery" => "Gallery",
        "link" => "Link",
        "image" => "Image",
        "quote" => "Quote",
        "status" => "Status",
        "video" => "Video",
        "audio" => "Audio",
        _ => "",
    }
}

const EXCLUDE_ADMIN_ALL_STATES: &[&str] = &[
    "trash",
    "auto-draft",
    "request-pending",
    "request-confirmed",
    "request-failed",
    "request-completed",
];

const ADMIN_STATUS_LIST: &[(&str, &str, &str)] = &[
    (
        "publish",
        "Published <span class=\"count\">(%s)</span>",
        "Published <span class=\"count\">(%s)</span>",
    ),
    (
        "future",
        "Scheduled <span class=\"count\">(%s)</span>",
        "Scheduled <span class=\"count\">(%s)</span>",
    ),
    (
        "draft",
        "Draft <span class=\"count\">(%s)</span>",
        "Drafts <span class=\"count\">(%s)</span>",
    ),
    (
        "pending",
        "Pending <span class=\"count\">(%s)</span>",
        "Pending <span class=\"count\">(%s)</span>",
    ),
    (
        "private",
        "Private <span class=\"count\">(%s)</span>",
        "Private <span class=\"count\">(%s)</span>",
    ),
    (
        "trash",
        "Trash <span class=\"count\">(%s)</span>",
        "Trash <span class=\"count\">(%s)</span>",
    ),
];

const MONTH_NAMES: [&str; 12] = [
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

const MONTH_ABBREVS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

impl PostsListEnv {
    pub(crate) fn post_type_spec(&self, pt: &str) -> PostTypeSpec {
        self.post_types
            .get(pt)
            .cloned()
            .unwrap_or_else(|| default_post_type_spec(pt))
    }

    pub(crate) fn current_user_can(&self, cap: &str) -> bool {
        self.caps.contains(cap)
    }

    pub(crate) fn current_user_can_post(&self, cap: &str, post_id: i64) -> bool {
        if let Some(&v) = self.post_caps.get(&(cap.to_owned(), post_id)) {
            return v;
        }
        self.caps.contains(cap)
    }

    pub(crate) fn post_type_supports(&self, pt: &str, feature: &str) -> bool {
        self.post_type_spec(pt).supports.contains(feature)
    }

    pub(crate) fn is_post_type_hierarchical(&self, pt: &str) -> bool {
        self.post_type_spec(pt).hierarchical
    }

    pub(crate) fn is_object_in_taxonomy(&self, pt: &str, tax: &str) -> bool {
        self.post_type_spec(pt).taxonomies.iter().any(|t| t == tax)
    }

    pub(crate) fn admin_url(&self, path: &str) -> String {
        format!(
            "{}/{}",
            self.admin_url.trim_end_matches('/'),
            path.trim_start_matches('/')
        )
    }

    pub(crate) fn get_post(&self, id: i64) -> Option<&PostRecord> {
        self.all_posts_by_id.get(&id)
    }

    pub(crate) fn list_table_env(&self) -> ListTableEnv {
        ListTableEnv {
            request: self.request.clone(),
            get: self.get.clone(),
            http_host: "127.0.0.1:8889".to_owned(),
            request_uri: "/wp-admin/edit.php".to_owned(),
            user_options: PhpArray::new(),
            posts_list_mode: self.mode.clone(),
            cb_counter: 0,
        }
    }
}

fn php_empty_param(arr: &PhpArray, key: &str) -> bool {
    match arr.get(&k(key)) {
        None => true,
        Some(v) => !v.to_bool(),
    }
}

fn php_isset_param(arr: &PhpArray, key: &str) -> bool {
    match arr.get(&k(key)) {
        None | Some(Value::Null) => false,
        Some(_) => true,
    }
}

fn php_get_str(arr: &PhpArray, key: &str) -> Option<String> {
    arr.get(&k(key)).and_then(|v| match v {
        Value::Null => None,
        _ => Some(php_string(v)),
    })
}

/// Parses `YYYY-MM-DD HH:MM:SS` into `(year, month, day, hour, minute, second)`.
fn parse_mysql_datetime(s: &str) -> Option<(i64, u32, u32, u32, u32, u32)> {
    if s.len() < 19 || s == "0000-00-00 00:00:00" {
        return None;
    }
    let y: i64 = s.get(0..4)?.parse().ok()?;
    let m: u32 = s.get(5..7)?.parse().ok()?;
    let d: u32 = s.get(8..10)?.parse().ok()?;
    let hh: u32 = s.get(11..13)?.parse().ok()?;
    let mm: u32 = s.get(14..16)?.parse().ok()?;
    let ss: u32 = s.get(17..19)?.parse().ok()?;
    Some((y, m, d, hh, mm, ss))
}

fn mysql_datetime_to_unix_utc(s: &str) -> i64 {
    let Some((y, m, d, hh, mm, ss)) = parse_mysql_datetime(s) else {
        return 0;
    };
    // Howard Hinnant days_from_civil
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = (y_adj - era * 400) as u64;
    let m_u = m as u64;
    let doy = (153 * (if m_u > 2 { m_u - 3 } else { m_u + 9 }) + 2) / 5 + (d as u64) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + (doe as i64) - 719_468;
    days * 86_400 + (hh as i64) * 3600 + (mm as i64) * 60 + (ss as i64)
}

fn format_post_time(date_str: &str) -> String {
    let Some((y, m, d, hh, mm, _ss)) = parse_mysql_datetime(date_str) else {
        return String::new();
    };
    let (h12, ampm) = match hh {
        0 => (12, "am"),
        1..=11 => (hh, "am"),
        12 => (12, "pm"),
        _ => (hh - 12, "pm"),
    };
    format!("{y:04}/{m:02}/{d:02} at {h12}:{mm:02} {ampm}")
}

/// Port of `WP_Posts_List_Table`.
#[derive(Debug, Default)]
pub(crate) struct WpPostsListTable {
    pub base: WpListTable,
    pub screen_id: String,
    pub post_type: String,
    pub hierarchical_display: bool,
    pub comment_pending_count: BTreeMap<i64, i64>,
    pub user_posts_count: i64,
    pub sticky_posts_count: i64,
    pub is_trash: bool,
    pub current_level: usize,
}

impl WpPostsListTable {
    /// Port of `WP_Posts_List_Table::__construct()`.
    pub(crate) fn construct(env: &mut PostsListEnv, screen_id: &str, post_type: &str) -> Self {
        let mut parent_args = PhpArray::new();
        parent_args.insert(k("plural"), php_str("posts"));
        parent_args.insert(k("screen"), php_str(screen_id));
        let base = WpListTable::construct("WP_Posts_List_Table", &parent_args);

        let pt = if post_type.is_empty() {
            "post"
        } else {
            post_type
        };
        let pto = env.post_type_spec(pt);

        let user_posts_count = env.user_posts_count_db;

        if user_posts_count != 0
            && !env.current_user_can(&pto.cap_edit_others_posts)
            && php_empty_param(&env.request, "post_status")
            && php_empty_param(&env.request, "all_posts")
            && php_empty_param(&env.request, "author")
            && php_empty_param(&env.request, "show_sticky")
        {
            env.get.insert(k("author"), Value::Int(env.current_user_id));
        }

        let sticky_posts_count = if pt == "post" && !env.sticky_posts_option.is_empty() {
            env.sticky_posts_count_db
        } else {
            0
        };

        Self {
            base,
            screen_id: screen_id.to_owned(),
            post_type: pt.to_owned(),
            hierarchical_display: false,
            comment_pending_count: BTreeMap::new(),
            user_posts_count,
            sticky_posts_count,
            is_trash: false,
            current_level: 0,
        }
    }

    /// Port of `WP_Posts_List_Table::set_hierarchical_display()`.
    pub(crate) fn set_hierarchical_display(&mut self, display: bool) {
        self.hierarchical_display = display;
    }

    /// Port of `WP_Posts_List_Table::ajax_user_can()`.
    pub(crate) fn ajax_user_can(&self, env: &PostsListEnv) -> bool {
        let pto = env.post_type_spec(&self.post_type);
        env.current_user_can(&pto.cap_edit_posts)
    }

    /// Port of `WP_Posts_List_Table::prepare_items()`.
    pub(crate) fn prepare_items<C: HookContext>(&mut self, ctx: &mut C, env: &mut PostsListEnv) {
        if !php_empty_param(&env.request, "mode") {
            let m = php_get_str(&env.request, "mode").unwrap_or_default();
            env.mode = if m == "excerpt" {
                "excerpt".to_owned()
            } else {
                "list".to_owned()
            };
            env.user_setting_mode = env.mode.clone();
        } else {
            env.mode = if env.user_setting_mode.is_empty() {
                "list".to_owned()
            } else {
                env.user_setting_mode.clone()
            };
        }

        let hier = env.is_post_type_hierarchical(&self.post_type)
            && env.query_orderby == "menu_order title";
        self.set_hierarchical_display(hier);

        let post_type = self.post_type.clone();
        let mut lt_env = env.list_table_env();
        let option = format!("edit_{post_type}_per_page");
        if let Some(opt_val) = env.user_per_page_option {
            lt_env
                .user_options
                .insert(k(option.as_str()), Value::Int(opt_val));
        }
        let default_per_page = self.base.get_items_per_page(&lt_env, &option, 20);
        let per_page = apply_filters(
            ctx,
            "edit_posts_per_page",
            Value::Int(default_per_page),
            &[php_str(&post_type)],
        )
        .to_int();
        env.per_page = per_page;

        let total_items = if self.hierarchical_display {
            env.query_posts.len() as i64
        } else if env.query_found_posts != 0 || self.base.get_pagenum(&lt_env) == 1 {
            env.query_found_posts
        } else if let Some(ps) =
            php_get_str(&env.request, "post_status").filter(|ps| env.avail_post_stati.contains(ps))
        {
            *env.post_counts.get(&ps).unwrap_or(&0)
        } else if !php_empty_param(&env.request, "show_sticky") {
            self.sticky_posts_count
        } else if php_isset_param(&env.get, "author")
            && env.get.get(&k("author")).map(|v| v.to_int()).unwrap_or(0) == env.current_user_id
        {
            self.user_posts_count
        } else {
            let mut sum: i64 = env.post_counts.values().sum();
            for state in EXCLUDE_ADMIN_ALL_STATES {
                sum -= *env.post_counts.get(*state).unwrap_or(&0);
            }
            sum
        };

        self.is_trash = php_get_str(&env.request, "post_status").as_deref() == Some("trash");

        let mut pag = PhpArray::new();
        pag.insert(k("total_items"), Value::Int(total_items));
        pag.insert(k("per_page"), Value::Int(per_page));
        self.base.set_pagination_args(&pag);
    }

    /// Port of `WP_Posts_List_Table::has_items()`.
    pub(crate) fn has_items(&self, env: &PostsListEnv) -> bool {
        !env.query_posts.is_empty()
    }

    /// Port of `WP_Posts_List_Table::no_items()`.
    pub(crate) fn no_items(&self, env: &PostsListEnv) -> String {
        let pto = env.post_type_spec(&self.post_type);
        if php_get_str(&env.request, "post_status").as_deref() == Some("trash") {
            pto.label_not_found_in_trash
        } else {
            pto.label_not_found
        }
    }

    /// Port of `WP_Posts_List_Table::is_base_request()`.
    pub(crate) fn is_base_request(&self, env: &PostsListEnv) -> bool {
        let mut vars = env.get.clone();
        vars.remove(&k("paged"));

        if vars.is_empty() {
            return true;
        }
        if vars.iter().count() == 1 && !php_empty_param(&vars, "post_type") {
            return php_get_str(&vars, "post_type").as_deref() == Some(self.post_type.as_str());
        }
        vars.iter().count() == 1 && !php_empty_param(&vars, "mode")
    }

    /// Port of `WP_Posts_List_Table::get_edit_link()`.
    pub(crate) fn get_edit_link<C: EscapeContext + UrlContext + HookContext>(
        &self,
        ctx: &mut C,
        args: &PhpArray,
        link_text: &str,
        css_class: &str,
    ) -> String {
        let url = add_query_arg_array(ctx, args, "edit.php");
        let mut class_html = String::new();
        let mut aria_current = "";
        if !css_class.is_empty() {
            class_html = format!(" class=\"{}\"", esc_attr_str(ctx, css_class));
            if css_class == "current" {
                aria_current = " aria-current=\"page\"";
            }
        }
        format!(
            "<a href=\"{}\"{class_html}{aria_current}>{link_text}</a>",
            esc_url_str(ctx, &url)
        )
    }

    /// Port of `WP_Posts_List_Table::get_views()`.
    pub(crate) fn get_views<C: UrlContext + HookContext>(
        &self,
        ctx: &mut C,
        env: &PostsListEnv,
    ) -> PhpArray {
        if !env.locked_post_status.is_empty() {
            return PhpArray::new();
        }

        let post_type = &self.post_type;
        let mut total_posts: i64 = env.post_counts.values().sum();
        for state in EXCLUDE_ADMIN_ALL_STATES {
            total_posts -= *env.post_counts.get(*state).unwrap_or(&0);
        }

        let current_user_id = env.current_user_id;
        let mut all_args = PhpArray::new();
        all_args.insert(k("post_type"), php_str(post_type));

        let mut mine_entry: Option<PhpArray> = None;

        if self.user_posts_count != 0 && self.user_posts_count != total_posts {
            let mut mine_args = PhpArray::new();
            mine_args.insert(k("post_type"), php_str(post_type));
            mine_args.insert(k("author"), Value::Int(current_user_id));

            let mine_raw = add_query_arg_array(ctx, &mine_args, "edit.php");
            let mine_url = esc_url_str(ctx, &mine_raw);
            let mine_inner_html = format!(
                "Mine <span class=\"count\">({})</span>",
                number_format_i18n(self.user_posts_count)
            );
            let mine_current = php_isset_param(&env.get, "author")
                && env.get.get(&k("author")).map(|v| v.to_int()).unwrap_or(0) == current_user_id;
            let mut m = PhpArray::new();
            m.insert(k("url"), php_str(&mine_url));
            m.insert(k("label"), php_str(&mine_inner_html));
            m.insert(k("current"), Value::Bool(mine_current));
            mine_entry = Some(m);

            all_args.insert(k("all_posts"), Value::Int(1));
        }

        let all_inner_html = format!(
            "All <span class=\"count\">({})</span>",
            number_format_i18n(total_posts)
        );
        let all_raw = add_query_arg_array(ctx, &all_args, "edit.php");
        let all_url = esc_url_str(ctx, &all_raw);
        let all_current = self.is_base_request(env) || php_isset_param(&env.request, "all_posts");

        let mut ordered_links: Vec<(String, PhpArray)> = Vec::new();
        let mut all_map = PhpArray::new();
        all_map.insert(k("url"), php_str(&all_url));
        all_map.insert(k("label"), php_str(&all_inner_html));
        all_map.insert(k("current"), Value::Bool(all_current));
        ordered_links.push(("all".to_owned(), all_map));

        if let Some(m) = mine_entry {
            ordered_links.push(("mine".to_owned(), m));
        }

        let req_status = php_get_str(&env.request, "post_status");

        for &(status_name, singular, plural) in ADMIN_STATUS_LIST {
            let count = *env.post_counts.get(status_name).unwrap_or(&0);
            if !env.avail_post_stati.iter().any(|s| s == status_name) || count == 0 {
                continue;
            }
            let mut status_args = PhpArray::new();
            status_args.insert(k("post_status"), php_str(status_name));
            status_args.insert(k("post_type"), php_str(post_type));
            let status_raw = add_query_arg_array(ctx, &status_args, "edit.php");
            let status_url = esc_url_str(ctx, &status_raw);
            let tpl = if count == 1 { singular } else { plural };
            let status_label = tpl.replacen("%s", &number_format_i18n(count), 1);
            let is_curr = req_status.as_deref() == Some(status_name);
            let mut sm = PhpArray::new();
            sm.insert(k("url"), php_str(&status_url));
            sm.insert(k("label"), php_str(&status_label));
            sm.insert(k("current"), Value::Bool(is_curr));
            ordered_links.push((status_name.to_owned(), sm));
        }

        if self.sticky_posts_count != 0 {
            let mut sticky_args = PhpArray::new();
            sticky_args.insert(k("post_type"), php_str(post_type));
            sticky_args.insert(k("show_sticky"), Value::Int(1));
            let sticky_raw = add_query_arg_array(ctx, &sticky_args, "edit.php");
            let sticky_url = esc_url_str(ctx, &sticky_raw);
            let sticky_inner_html = format!(
                "Sticky <span class=\"count\">({})</span>",
                number_format_i18n(self.sticky_posts_count)
            );
            let mut st = PhpArray::new();
            st.insert(k("url"), php_str(&sticky_url));
            st.insert(k("label"), php_str(&sticky_inner_html));
            st.insert(
                k("current"),
                Value::Bool(!php_empty_param(&env.request, "show_sticky")),
            );

            let anchor = if ordered_links.iter().any(|(k, _)| k == "publish") {
                "publish"
            } else {
                "all"
            };
            let split = 1 + ordered_links
                .iter()
                .position(|(k, _)| k == anchor)
                .unwrap_or(0);
            ordered_links.insert(split, ("sticky".to_owned(), st));
        }

        let mut status_links = PhpArray::new();
        for (key, v) in ordered_links {
            status_links.insert(k(key.as_str()), Value::Array(v));
        }
        self.base.get_views_links(ctx, &status_links)
    }

    /// Port of `WP_Posts_List_Table::get_bulk_actions()`.
    pub(crate) fn get_bulk_actions(&self, env: &PostsListEnv) -> PhpArray {
        let mut actions = PhpArray::new();
        let pto = env.post_type_spec(&self.post_type);

        if env.current_user_can(&pto.cap_edit_posts) {
            if self.is_trash {
                actions.insert(k("untrash"), php_str("Restore"));
            } else {
                actions.insert(k("edit"), php_str("Bulk edit"));
            }
        }

        if env.current_user_can(&pto.cap_delete_posts) {
            if self.is_trash || env.empty_trash_days == 0 {
                actions.insert(k("delete"), php_str("Delete permanently"));
            } else {
                actions.insert(k("trash"), php_str("Move to Trash"));
            }
        }

        actions
    }

    /// Port of `WP_Posts_List_Table::categories_dropdown()`.
    pub(crate) fn categories_dropdown<C: EscapeContext + HookContext>(
        &self,
        ctx: &mut C,
        env: &PostsListEnv,
        post_type: &str,
    ) -> String {
        let disabled = apply_filters(
            ctx,
            "disable_categories_dropdown",
            Value::Bool(false),
            &[php_str(post_type)],
        );
        if disabled != Value::Bool(false) {
            return String::new();
        }
        if !env.is_object_in_taxonomy(post_type, "category") {
            return String::new();
        }
        let cat_tax = env
            .taxonomies
            .get("category")
            .cloned()
            .unwrap_or_else(|| default_taxonomy_spec("category"));

        let mut out = format!(
            "<label class=\"screen-reader-text\" for=\"cat\">{}</label>",
            cat_tax.label_filter_by_item
        );
        if env.category_terms.is_empty() {
            return out;
        }
        out.push_str("<select  name='cat' id='cat' class='postform'>\n");
        let sel_zero = selected_attr_space(&env.cat.to_string(), "0");
        out.push_str(&format!(
            "\t<option value='0'{}>{}</option>\n",
            if sel_zero.is_empty() {
                String::new()
            } else {
                format!(" {sel_zero}")
            },
            cat_tax.label_all_items
        ));
        let mut sorted = env.category_terms.clone();
        sorted.sort_by_key(|a| a.name.to_lowercase());
        let mut by_parent: BTreeMap<i64, Vec<TermRecord>> = BTreeMap::new();
        for t in sorted {
            by_parent.entry(t.parent).or_default().push(t);
        }
        fn walk_cats<C: EscapeContext>(
            ctx: &mut C,
            by_parent: &BTreeMap<i64, Vec<TermRecord>>,
            parent: i64,
            depth: usize,
            selected_id: i64,
            out: &mut String,
        ) {
            if let Some(children) = by_parent.get(&parent) {
                let pad = "&nbsp;".repeat(depth * 3);
                for t in children {
                    let sel = if t.term_id == selected_id {
                        " selected=\"selected\""
                    } else {
                        ""
                    };
                    out.push_str(&format!(
                        "\t<option class=\"level-{depth}\" value=\"{}\"{sel}>{pad}{}</option>\n",
                        t.term_id,
                        esc_html_str(ctx, &t.name)
                    ));
                    walk_cats(ctx, by_parent, t.term_id, depth + 1, selected_id, out);
                }
            }
        }
        walk_cats(ctx, &by_parent, 0, 0, env.cat, &mut out);
        out.push_str("</select>\n");
        out
    }

    /// Port of `WP_Posts_List_Table::formats_dropdown()`.
    pub(crate) fn formats_dropdown<C: EscapeContext + HookContext>(
        &self,
        ctx: &mut C,
        env: &PostsListEnv,
        post_type: &str,
    ) -> String {
        if apply_filters(
            ctx,
            "disable_formats_dropdown",
            Value::Bool(false),
            &[php_str(post_type)],
        )
        .to_bool()
        {
            return String::new();
        }
        if !env.is_object_in_taxonomy(post_type, "post_format") || self.is_trash {
            return String::new();
        }
        if env.used_post_formats.is_empty() {
            return String::new();
        }
        let displayed = php_get_str(&env.get, "post_format").unwrap_or_default();
        let mut out = String::new();
        out.push_str("\t\t<label for=\"filter-by-format\" class=\"screen-reader-text\">\n\t\t\tFilter by post format\t\t</label>\n");
        out.push_str("\t\t<select name=\"post_format\" id=\"filter-by-format\">\n");
        out.push_str(&format!(
            "\t\t\t<option{} value=\"\">All formats</option>\n",
            selected_attr(&displayed, "")
        ));
        out.push_str("\t\t\t");
        for fmt in &env.used_post_formats {
            let slug = fmt.slug.replace("post-format-", "");
            if slug == "standard" {
                continue;
            }
            let pretty = post_format_string(&slug);
            out.push_str(&format!(
                "\t\t\t\t<option{} value=\"{}\">{}</option>\n\t\t\t\t",
                selected_attr(&displayed, &slug),
                esc_attr_str(ctx, &slug),
                esc_html_str(ctx, pretty)
            ));
        }
        out.push_str("\t\t</select>\n\t\t");
        out
    }

    /// Port of `WP_List_Table::months_dropdown()` used inside `extra_tablenav()`.
    pub(crate) fn months_dropdown<C: EscapeContext + HookContext>(
        &self,
        ctx: &mut C,
        env: &PostsListEnv,
        post_type: &str,
    ) -> String {
        if apply_filters(
            ctx,
            "disable_months_dropdown",
            Value::Bool(false),
            &[php_str(post_type)],
        )
        .to_bool()
        {
            return String::new();
        }
        if env.months.is_empty() || (env.months.len() == 1 && env.months[0].month == 0) {
            return String::new();
        }
        let selected_month = env.get.get(&k("m")).map(|v| v.to_int()).unwrap_or(0);
        let pto = env.post_type_spec(post_type);
        let mut out = String::new();
        out.push_str(&format!(
            "\t\t<label for=\"filter-by-date\" class=\"screen-reader-text\">{}</label>\n",
            pto.label_filter_by_date
        ));
        out.push_str("\t\t<select name=\"m\" id=\"filter-by-date\">\n");
        out.push_str(&format!(
            "\t\t\t<option{} value=\"0\">All dates</option>\n\t\t",
            selected_attr(&selected_month.to_string(), "0")
        ));
        for row in &env.months {
            if row.year == 0 {
                continue;
            }
            let ym = format!("{}{:02}", row.year, row.month);
            let mname = MONTH_NAMES
                .get((row.month.saturating_sub(1)) as usize)
                .copied()
                .unwrap_or("");
            let label = format!("{mname} {}", row.year);
            out.push_str(&format!(
                "<option {} value='{}'>{}</option>\n",
                selected_attr_space(&selected_month.to_string(), &ym),
                esc_attr_str(ctx, &ym),
                esc_html_str(ctx, &label)
            ));
        }
        out.push_str("\t\t</select>\n\t\t");
        out
    }

    /// Port of `WP_Posts_List_Table::extra_tablenav()`.
    pub(crate) fn extra_tablenav<C: EscapeContext + HookContext>(
        &self,
        ctx: &mut C,
        env: &PostsListEnv,
        which: &str,
    ) -> String {
        let mut out = String::from("\t\t<div class=\"alignleft actions\">\n\t\t");
        if which == "top" {
            let mut inner = String::new();
            inner.push_str(&self.months_dropdown(ctx, env, &self.post_type));
            inner.push_str(&self.categories_dropdown(ctx, env, &self.post_type));
            inner.push_str(&self.formats_dropdown(ctx, env, &self.post_type));
            let hook_out = apply_filters(
                ctx,
                "restrict_manage_posts",
                php_str(&self.post_type),
                &[php_str(which)],
            );
            // If an action/filter callback registered a string marker via our test harness,
            // capture it when it differs from the first arg.
            let _ = hook_out;
            let restrict_extra = apply_filters(
                ctx,
                "wprs_capture_restrict_manage_posts",
                php_str(""),
                &[php_str(&self.post_type), php_str(which)],
            );
            inner.push_str(&php_string(&restrict_extra));

            if !inner.is_empty() {
                out.push_str(&inner);
                let mut attrs = PhpArray::new();
                attrs.insert(k("id"), php_str("post-query-submit"));
                out.push_str(&submit_button(
                    ctx,
                    "Filter",
                    &php_str("compact"),
                    "filter_action",
                    false,
                    &Value::Array(attrs),
                ));
            }
        }

        let pto = env.post_type_spec(&self.post_type);
        if self.is_trash && self.has_items(env) && env.current_user_can(&pto.cap_edit_others_posts)
        {
            out.push_str(&submit_button(
                ctx,
                "Empty Trash",
                &php_str("apply"),
                "delete_all",
                false,
                &Value::Null,
            ));
        }

        out.push_str("\t\t</div>\n\t\t");
        do_action(ctx, "manage_posts_extra_tablenav", &[php_str(which)]);
        let after_extra = apply_filters(
            ctx,
            "wprs_capture_manage_posts_extra_tablenav",
            php_str(""),
            &[php_str(which)],
        );
        out.push_str(&php_string(&after_extra));
        out
    }

    /// Port of `WP_Posts_List_Table::current_action()`.
    pub(crate) fn current_action(&self, env: &PostsListEnv) -> Value {
        if php_isset_param(&env.request, "delete_all")
            || php_isset_param(&env.request, "delete_all2")
        {
            return php_str("delete_all");
        }
        let lt_env = env.list_table_env();
        self.base.current_action(&lt_env)
    }

    /// Port of `WP_Posts_List_Table::get_table_classes()`.
    pub(crate) fn get_table_classes<C: EscapeContext>(
        &self,
        ctx: &mut C,
        env: &PostsListEnv,
    ) -> PhpArray {
        let mode_class = esc_attr_str(ctx, &format!("table-view-{}", env.mode));
        let mut a = PhpArray::new();
        php_push(&mut a, php_str("widefat"));
        php_push(&mut a, php_str("fixed"));
        php_push(&mut a, php_str("striped"));
        php_push(&mut a, php_str(&mode_class));
        php_push(
            &mut a,
            php_str(if env.is_post_type_hierarchical(&self.post_type) {
                "pages"
            } else {
                "posts"
            }),
        );
        a
    }

    /// Port of `WP_Posts_List_Table::get_columns()`.
    pub(crate) fn get_columns<C: EscapeContext + HookContext>(
        &self,
        ctx: &mut C,
        env: &PostsListEnv,
    ) -> PhpArray {
        let post_type = &self.post_type;
        let mut posts_columns = PhpArray::new();
        posts_columns.insert(k("cb"), php_str("<input type=\"checkbox\" />"));
        posts_columns.insert(k("title"), php_str("Title"));

        if env.post_type_supports(post_type, "author") {
            posts_columns.insert(k("author"), php_str("Author"));
        }

        let pto = env.post_type_spec(post_type);
        let mut tax_arr = PhpArray::new();
        for tax_name in &pto.taxonomies {
            if let Some(tax) = env.taxonomies.get(tax_name)
                && tax.show_admin_column
            {
                tax_arr.insert(k(tax_name.as_str()), php_str(tax_name));
            }
        }

        let tax_hook = format!("manage_taxonomies_for_{post_type}_columns");
        let filtered_tax =
            apply_filters(ctx, &tax_hook, Value::Array(tax_arr), &[php_str(post_type)]);
        if let Value::Array(arr) = filtered_tax {
            for (_, v) in arr.iter() {
                let tax = php_string(v);
                if let Some(tax_obj) = env.taxonomies.get(&tax) {
                    let col_key = if tax == "category" {
                        "categories".to_owned()
                    } else if tax == "post_tag" {
                        "tags".to_owned()
                    } else {
                        format!("taxonomy-{tax}")
                    };
                    posts_columns.insert(k(col_key.as_str()), php_str(&tax_obj.label_name));
                }
            }
        }

        let post_status = if !php_empty_param(&env.request, "post_status") {
            php_get_str(&env.request, "post_status").unwrap_or_else(|| "all".to_owned())
        } else {
            "all".to_owned()
        };

        if env.post_type_supports(post_type, "comments")
            && !matches!(post_status.as_str(), "pending" | "draft" | "future")
        {
            let comments_attr = esc_attr_str(ctx, "Comments");
            posts_columns.insert(
                k("comments"),
                php_str(&format!(
                    "<span class=\"vers comment-grey-bubble\" title=\"{comments_attr}\" aria-hidden=\"true\"></span><span class=\"screen-reader-text\">Comments</span>"
                )),
            );
        }

        posts_columns.insert(k("date"), php_str("Date"));

        let cols_val = if post_type == "page" {
            apply_filters(
                ctx,
                "manage_pages_columns",
                Value::Array(posts_columns),
                &[],
            )
        } else {
            apply_filters(
                ctx,
                "manage_posts_columns",
                Value::Array(posts_columns),
                &[php_str(post_type)],
            )
        };

        let dyn_hook = format!("manage_{post_type}_posts_columns");
        let final_val = apply_filters(ctx, &dyn_hook, cols_val, &[]);
        match final_val {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        }
    }

    /// Port of `WP_Posts_List_Table::get_sortable_columns()`.
    pub(crate) fn get_sortable_columns(&self, env: &PostsListEnv) -> PhpArray {
        let mut sortables = PhpArray::new();
        let make_arr = |items: &[Value]| -> Value {
            let mut a = PhpArray::new();
            for item in items {
                php_push(&mut a, item.clone());
            }
            Value::Array(a)
        };

        if self.post_type == "page" {
            let title_orderby_text = if php_isset_param(&env.get, "orderby") {
                "Table ordered by Title."
            } else {
                "Table ordered by Hierarchical Menu Order and Title."
            };
            sortables.insert(
                k("title"),
                make_arr(&[
                    php_str("title"),
                    Value::Bool(false),
                    php_str("Title"),
                    php_str(title_orderby_text),
                    php_str("asc"),
                ]),
            );
            sortables.insert(
                k("parent"),
                make_arr(&[php_str("parent"), Value::Bool(false)]),
            );
            sortables.insert(
                k("comments"),
                make_arr(&[
                    php_str("comment_count"),
                    Value::Bool(false),
                    php_str("Comments"),
                    php_str("Table ordered by Comments."),
                ]),
            );
            sortables.insert(
                k("date"),
                make_arr(&[
                    php_str("date"),
                    Value::Bool(true),
                    php_str("Date"),
                    php_str("Table ordered by Date."),
                ]),
            );
        } else {
            sortables.insert(
                k("title"),
                make_arr(&[
                    php_str("title"),
                    Value::Bool(false),
                    php_str("Title"),
                    php_str("Table ordered by Title."),
                ]),
            );
            sortables.insert(
                k("parent"),
                make_arr(&[php_str("parent"), Value::Bool(false)]),
            );
            sortables.insert(
                k("comments"),
                make_arr(&[
                    php_str("comment_count"),
                    Value::Bool(false),
                    php_str("Comments"),
                    php_str("Table ordered by Comments."),
                ]),
            );
            sortables.insert(
                k("date"),
                make_arr(&[
                    php_str("date"),
                    Value::Bool(true),
                    php_str("Date"),
                    php_str("Table ordered by Date."),
                    php_str("desc"),
                ]),
            );
        }
        sortables
    }

    /// Port of `WP_Posts_List_Table::display_rows()`.
    pub(crate) fn display_rows<C: EscapeContext + UrlContext + HookContext>(
        &mut self,
        ctx: &mut C,
        env: &mut PostsListEnv,
        posts: &[PostRecord],
        level: usize,
    ) -> String {
        let slice: Vec<PostRecord> = if posts.is_empty() {
            env.query_posts.clone()
        } else {
            posts.to_vec()
        };

        if self.hierarchical_display {
            let lt_env = env.list_table_env();
            let pagenum = self.base.get_pagenum(&lt_env);
            let per_page = env.per_page;
            self._display_rows_hierarchical(ctx, env, &slice, pagenum, per_page)
        } else {
            self._display_rows(ctx, env, &slice, level)
        }
    }

    /// Port of `WP_Posts_List_Table::_display_rows()`.
    pub(crate) fn _display_rows<C: EscapeContext + UrlContext + HookContext>(
        &mut self,
        ctx: &mut C,
        env: &mut PostsListEnv,
        posts: &[PostRecord],
        level: usize,
    ) -> String {
        if env.post_type_supports(&self.post_type, "comments") {
            let mut map = BTreeMap::new();
            for p in posts {
                if let Some(&cnt) = env.pending_comments_map.get(&p.id) {
                    map.insert(p.id, cnt);
                }
            }
            self.comment_pending_count = map;
        }
        let mut out = String::new();
        for p in posts {
            out.push_str(&self.single_row(ctx, env, p, level));
        }
        out
    }

    /// Port of `WP_Posts_List_Table::_display_rows_hierarchical()`.
    pub(crate) fn _display_rows_hierarchical<C: EscapeContext + UrlContext + HookContext>(
        &mut self,
        ctx: &mut C,
        env: &mut PostsListEnv,
        pages: &[PostRecord],
        pagenum: i64,
        per_page: i64,
    ) -> String {
        let mut page_list: Vec<PostRecord> = if pages.is_empty() {
            env.all_pages.clone()
        } else {
            pages.to_vec()
        };
        if page_list.is_empty() {
            return String::new();
        }

        let mut top_level_pages: Vec<PostRecord> = Vec::new();
        let mut children_pages: Option<BTreeMap<i64, Vec<PostRecord>>> = None;

        if php_empty_param(&env.request, "s") {
            let mut children: BTreeMap<i64, Vec<PostRecord>> = BTreeMap::new();
            for mut page in page_list {
                if page.post_parent == page.id {
                    page.post_parent = 0;
                    if let Some(stored) = env.all_posts_by_id.get_mut(&page.id) {
                        stored.post_parent = 0;
                    }
                }
                if page.post_parent > 0 {
                    children.entry(page.post_parent).or_default().push(page);
                } else {
                    top_level_pages.push(page);
                }
            }
            page_list = top_level_pages;
            children_pages = Some(children);
        }

        let mut count: i64 = 0;
        let start = (pagenum - 1) * per_page;
        let end = start + per_page;
        let mut to_display: Vec<(i64, usize)> = Vec::new();

        for page in &page_list {
            if count >= end {
                break;
            }
            if count >= start {
                insert_or_update(&mut to_display, page.id, 0);
            }
            count += 1;
            if let Some(ref mut children) = children_pages {
                self._page_rows(
                    env,
                    children,
                    &mut count,
                    page.id,
                    1,
                    pagenum,
                    per_page,
                    &mut to_display,
                );
            }
        }

        if let Some(ref children) = children_pages
            && count < end
        {
            for orphans in children.values() {
                for op in orphans {
                    if count >= end {
                        break;
                    }
                    if count >= start {
                        insert_or_update(&mut to_display, op.id, 0);
                    }
                    count += 1;
                }
            }
        }

        let mut out = String::new();
        for (page_id, level) in to_display {
            if let Some(p) = env.get_post(page_id).cloned() {
                out.push('\t');
                out.push_str(&self.single_row(ctx, env, &p, level));
            }
        }
        out
    }

    /// Port of `WP_Posts_List_Table::_page_rows()`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn _page_rows(
        &self,
        env: &PostsListEnv,
        children_pages: &mut BTreeMap<i64, Vec<PostRecord>>,
        count: &mut i64,
        parent_page: i64,
        level: usize,
        pagenum: i64,
        per_page: i64,
        to_display: &mut Vec<(i64, usize)>,
    ) {
        let Some(children) = children_pages.get(&parent_page).cloned() else {
            return;
        };

        let start = (pagenum - 1) * per_page;
        let end = start + per_page;

        for page in &children {
            if *count >= end {
                break;
            }

            if *count == start && page.post_parent > 0 {
                let mut my_parents: Vec<PostRecord> = Vec::new();
                let mut cur_parent_id = page.post_parent;
                while cur_parent_id > 0 {
                    let Some(p) = env.get_post(cur_parent_id).cloned() else {
                        break;
                    };
                    let next = p.post_parent;
                    my_parents.push(p);
                    if next == 0 {
                        break;
                    }
                    cur_parent_id = next;
                }
                let mut num_parents = my_parents.len();
                while let Some(mp) = my_parents.pop() {
                    insert_or_update(to_display, mp.id, level.saturating_sub(num_parents));
                    num_parents -= 1;
                }
            }

            if *count >= start {
                insert_or_update(to_display, page.id, level);
            }

            *count += 1;

            self._page_rows(
                env,
                children_pages,
                count,
                page.id,
                level + 1,
                pagenum,
                per_page,
                to_display,
            );
        }

        children_pages.remove(&parent_page);
    }

    fn filtered_title<C: HookContext>(&self, ctx: &mut C, post: &PostRecord) -> String {
        let mut raw = post.post_title.clone();
        if !post.post_password.is_empty() {
            raw = format!("Protected: {raw}");
        } else if post.post_status == "private" {
            raw = format!("Private: {raw}");
        }
        let v = apply_filters(ctx, "the_title", php_str(&raw), &[Value::Int(post.id)]);
        php_string(&v)
    }

    fn draft_or_post_title<C: EscapeContext + HookContext>(
        &self,
        ctx: &mut C,
        post: &PostRecord,
    ) -> String {
        let title = self.filtered_title(ctx, post);
        let t = if title.is_empty() {
            "(no title)".to_owned()
        } else {
            title
        };
        esc_html_str(ctx, &t)
    }

    fn post_excerpt_for(&self, post: &PostRecord) -> String {
        if post.password_required {
            return "There is no excerpt because this is a protected post.".to_owned();
        }
        if !post.post_excerpt.is_empty() {
            return post.post_excerpt.clone();
        }
        if post.post_content.is_empty() {
            return String::new();
        }
        wp_trim_words(&post.post_content, 55, " [&hellip;]")
    }

    /// Port of `WP_Posts_List_Table::get_no_title_excerpt()`.
    pub(crate) fn get_no_title_excerpt<C: EscapeContext + HookContext>(
        &self,
        ctx: &mut C,
        env: &PostsListEnv,
        post: &PostRecord,
    ) -> String {
        if env.mode == "excerpt"
            || !self.filtered_title(ctx, post).is_empty()
            || post.password_required
            || !env.current_user_can_post("read_post", post.id)
        {
            return String::new();
        }
        let excerpt = self.post_excerpt_for(post);
        if excerpt.is_empty() {
            return String::new();
        }
        esc_html_str(ctx, &wp_trim_words(&excerpt, 15, "&hellip;"))
    }

    /// Port of `WP_Posts_List_Table::column_cb()`.
    pub(crate) fn column_cb<C: EscapeContext + HookContext>(
        &self,
        ctx: &mut C,
        env: &PostsListEnv,
        post: &PostRecord,
    ) -> String {
        let show = env.current_user_can_post("edit_post", post.id);
        let allowed = apply_filters(
            ctx,
            "wp_list_table_show_post_checkbox",
            Value::Bool(show),
            &[post.to_value()],
        )
        .to_bool();
        if !allowed {
            return String::new();
        }

        let mut post_title = self.draft_or_post_title(ctx, post);
        let no_title_excerpt = self.get_no_title_excerpt(ctx, env, post);
        if !no_title_excerpt.is_empty() {
            post_title.push(' ');
            post_title.push_str(&no_title_excerpt);
        }

        format!(
            "\t\t\t<input id=\"cb-select-{id}\" type=\"checkbox\" name=\"post[]\" value=\"{id}\" />\n\t\t\t<label for=\"cb-select-{id}\">\n\t\t\t\t<span class=\"screen-reader-text\">\n\t\t\t\tSelect {title}\t\t\t\t</span>\n\t\t\t</label>\n\t\t\t<div class=\"locked-indicator\">\n\t\t\t\t<span class=\"locked-indicator-icon\" aria-hidden=\"true\"></span>\n\t\t\t\t<span class=\"screen-reader-text\">\n\t\t\t\t&#8220;{title}&#8221; is locked\t\t\t\t</span>\n\t\t\t</div>\n\t\t\t",
            id = post.id,
            title = post_title
        )
    }

    /// Port of `WP_Posts_List_Table::get_primary_column_aria_label()`.
    pub(crate) fn get_primary_column_aria_label(&self, post: &PostRecord) -> String {
        if !post.post_title.is_empty() {
            post.post_title.clone()
        } else {
            "no title".to_owned()
        }
    }

    /// Port of `WP_Posts_List_Table::_column_title()`.
    pub(crate) fn _column_title<C: EscapeContext + UrlContext + HookContext>(
        &mut self,
        ctx: &mut C,
        env: &PostsListEnv,
        post: &PostRecord,
        classes: &str,
        data: &str,
        primary: &str,
    ) -> String {
        let aria_label = self.get_primary_column_aria_label(post);
        let aria_attr = if !aria_label.is_empty() {
            format!(" aria-label=\"{}\"", esc_attr_str(ctx, &aria_label))
        } else {
            String::new()
        };
        let mut out =
            format!("<th scope=\"row\" class=\"{classes} page-title\" {data}{aria_attr}>");
        out.push_str(&self.column_title(ctx, env, post));
        out.push_str(&self.handle_row_actions(ctx, env, post, "title", primary));
        out.push_str("</th>");
        out
    }

    fn edit_post_link<C: UrlContext + HookContext>(
        &self,
        _ctx: &mut C,
        env: &PostsListEnv,
        post: &PostRecord,
    ) -> String {
        let pto = env.post_type_spec(&post.post_type);
        let raw = format!(
            "{}&amp;action=edit",
            pto.edit_link.replacen("%d", &post.id.to_string(), 1)
        );
        env.admin_url(&raw)
    }

    fn delete_post_link<C: EscapeContext>(
        &self,
        ctx: &mut C,
        env: &PostsListEnv,
        post: &PostRecord,
        force_delete: bool,
    ) -> String {
        let pto = env.post_type_spec(&post.post_type);
        let action = if force_delete { "delete" } else { "trash" };
        let base = format!(
            "{}&action={action}",
            pto.edit_link.replacen("%d", &post.id.to_string(), 1)
        );
        let url = format!("{}&_wpnonce=NONCE", env.admin_url(&base));
        esc_html_str(ctx, &url)
    }

    fn untrash_post_link<C: EscapeContext>(
        &self,
        ctx: &mut C,
        env: &PostsListEnv,
        post: &PostRecord,
    ) -> String {
        let pto = env.post_type_spec(&post.post_type);
        let base = format!(
            "{}&action=untrash",
            pto.edit_link.replacen("%d", &post.id.to_string(), 1)
        );
        let url = format!("{}&_wpnonce=NONCE", env.admin_url(&base));
        esc_html_str(ctx, &url)
    }

    fn permalink_for(&self, env: &PostsListEnv, post: &PostRecord) -> String {
        let base = env.home_url.trim_end_matches('/');
        if post.post_type == "page" {
            format!("{base}/?page_id={}", post.id)
        } else {
            format!("{base}/?p={}", post.id)
        }
    }

    fn preview_link_for<C: UrlContext + HookContext>(
        &self,
        ctx: &mut C,
        env: &PostsListEnv,
        post: &PostRecord,
    ) -> String {
        let base = self.permalink_for(env, post);
        let url = format!("{base}&preview=true");
        esc_url_str(ctx, &url)
    }

    fn post_states_html(&self, env: &PostsListEnv, post: &PostRecord) -> String {
        let req_status = php_get_str(&env.request, "post_status").unwrap_or_default();
        let mut states: Vec<&str> = Vec::new();
        if !post.post_password.is_empty() {
            states.push("Password protected");
        }
        if post.post_status == "private" && req_status != "private" {
            states.push("Private");
        }
        if post.post_status == "draft" {
            if !post.customize_changeset_uuid.is_empty() {
                states.push("Customization Draft");
            } else if req_status != "draft" {
                states.push("Draft");
            }
        } else if post.post_status == "trash" && !post.customize_changeset_uuid.is_empty() {
            states.push("Customization Draft");
        }
        if post.post_status == "pending" && req_status != "pending" {
            states.push("Pending");
        }
        if post.sticky {
            states.push("Sticky");
        }
        if post.post_status == "future" {
            states.push("Scheduled");
        }
        if env.show_on_front == "page" {
            if env.page_on_front == post.id {
                states.push("Front Page");
            }
            if env.page_for_posts == post.id {
                states.push("Posts Page");
            }
        }
        if states.is_empty() {
            return String::new();
        }
        let mut out = String::from(" &mdash; ");
        let n = states.len();
        for (idx, st) in states.iter().enumerate() {
            let suffix = if idx + 1 < n { ", " } else { "" };
            out.push_str(&format!("<span class='post-state'>{st}{suffix}</span>"));
        }
        out
    }

    fn get_inline_data_html<C: EscapeContext>(
        &self,
        ctx: &mut C,
        env: &PostsListEnv,
        post: &PostRecord,
    ) -> String {
        if !env.current_user_can_post("edit_post", post.id) {
            return String::new();
        }
        let pto = env.post_type_spec(&post.post_type);
        let title = esc_textarea_str(ctx, post.post_title.trim());
        let (y, m, d, hh, mn, ss) = parse_mysql_datetime(&post.post_date)
            .map(|(y, m, d, hh, mn, ss)| {
                (
                    format!("{y:04}"),
                    format!("{m:02}"),
                    format!("{d:02}"),
                    format!("{hh:02}"),
                    format!("{mn:02}"),
                    format!("{ss:02}"),
                )
            })
            .unwrap_or_default();

        let mut out = format!(
            "\n<div class=\"hidden\" id=\"inline_{id}\">\n\t<div class=\"post_title\">{title}</div>\n\t<div class=\"post_name\">{slug}</div>\n\t<div class=\"post_author\">{author}</div>\n\t<div class=\"comment_status\">{cs}</div>\n\t<div class=\"ping_status\">{ps}</div>\n\t<div class=\"_status\">{st}</div>\n\t<div class=\"jj\">{d}</div>\n\t<div class=\"mm\">{m}</div>\n\t<div class=\"aa\">{y}</div>\n\t<div class=\"hh\">{hh}</div>\n\t<div class=\"mn\">{mn}</div>\n\t<div class=\"ss\">{ss}</div>\n\t<div class=\"post_password\">{pw}</div>",
            id = post.id,
            title = title,
            slug = post.post_name,
            author = post.post_author,
            cs = esc_html_str(ctx, &post.comment_status),
            ps = esc_html_str(ctx, &post.ping_status),
            st = esc_html_str(ctx, &post.post_status),
            pw = esc_html_str(ctx, &post.post_password),
        );

        if pto.hierarchical {
            out.push_str(&format!(
                "<div class=\"post_parent\">{}</div>",
                post.post_parent
            ));
        }

        let ptpl = if post.page_template.is_empty() {
            "default".to_owned()
        } else {
            esc_html_str(ctx, &post.page_template)
        };
        out.push_str(&format!("<div class=\"page_template\">{ptpl}</div>"));

        if pto.supports.contains("page-attributes") {
            out.push_str(&format!(
                "<div class=\"menu_order\">{}</div>",
                post.menu_order
            ));
        }

        for tax_name in &pto.taxonomies {
            let Some(tax) = env.taxonomies.get(tax_name) else {
                continue;
            };
            if !tax.show_in_quick_edit {
                continue;
            }
            let terms = post.terms.get(tax_name).cloned().unwrap_or_default();
            if tax.hierarchical {
                let ids: Vec<String> = terms.iter().map(|t| t.term_id.to_string()).collect();
                out.push_str(&format!(
                    "<div class=\"post_category\" id=\"{tax_name}_{}\">{}</div>",
                    post.id,
                    ids.join(",")
                ));
            } else {
                let names: Vec<String> = terms.iter().map(|t| t.name.clone()).collect();
                let joined = names.join(", ");
                out.push_str(&format!(
                    "<div class=\"tags_input\" id=\"{tax_name}_{}\">{}</div>",
                    post.id,
                    esc_html_str(ctx, &joined)
                ));
            }
        }

        if !pto.hierarchical {
            out.push_str(&format!(
                "<div class=\"sticky\">{}</div>",
                if post.sticky { "sticky" } else { "" }
            ));
        }

        if pto.supports.contains("post-formats") {
            out.push_str(&format!(
                "<div class=\"post_format\">{}</div>",
                esc_html_str(ctx, &post.post_format)
            ));
        }

        out.push_str("</div>");
        out
    }

    /// Port of `WP_Posts_List_Table::column_title()`.
    pub(crate) fn column_title<C: EscapeContext + UrlContext + HookContext>(
        &mut self,
        ctx: &mut C,
        env: &PostsListEnv,
        post: &PostRecord,
    ) -> String {
        let mut parent_name: Option<String> = None;
        if self.hierarchical_display && self.current_level == 0 && post.post_parent > 0 {
            let mut find_main = post.post_parent;
            while find_main > 0 {
                let Some(parent) = env.get_post(find_main) else {
                    break;
                };
                self.current_level += 1;
                find_main = parent.post_parent;
                if parent_name.is_none() {
                    parent_name = Some(self.filtered_title(ctx, parent));
                }
            }
        }

        let mut out = String::new();
        let can_edit_post = env.current_user_can_post("edit_post", post.id);

        if can_edit_post && post.post_status != "trash" {
            let (locked_avatar, locked_text) =
                if post.lock_user_id > 0 && post.lock_user_id != env.current_user_id {
                    if let Some(u) = env.users.get(&post.lock_user_id) {
                        (
                            u.avatar_html.clone(),
                            esc_html_str(ctx, &format!("{} is currently editing", u.display_name)),
                        )
                    } else {
                        (String::new(), String::new())
                    }
                } else {
                    (String::new(), String::new())
                };
            out.push_str(&format!(
                "<div class=\"locked-info\"><span class=\"locked-avatar\">{locked_avatar}</span> <span class=\"locked-text\">{locked_text}</span></div>\n"
            ));
        }

        let pad = "<span aria-hidden=\"true\">&#8212;</span> ".repeat(self.current_level);
        let mut described_by_attr = String::new();
        let mut hierarchy_linked = String::new();
        let mut hierarchy_nolink = String::new();

        if post.post_parent > 0
            && let Some(parent) = env.get_post(post.post_parent)
        {
            let parent_title = self.filtered_title(ctx, parent);
            let hierarchy_id = format!("post-hierarchy-{}", post.id);
            described_by_attr =
                format!(" aria-describedby=\"{}\"", esc_attr_str(ctx, &hierarchy_id));
            let child_of = esc_html_str(ctx, &format!("Child of {}", strip_tags_wp(&parent_title)));
            hierarchy_linked = format!(
                "<span id=\"{}\" class=\"hidden\">{child_of}</span>",
                esc_attr_str(ctx, &hierarchy_id)
            );
            hierarchy_nolink = format!(
                "<span id=\"{}\" class=\"screen-reader-text\"> ({child_of})</span>",
                esc_attr_str(ctx, &hierarchy_id)
            );
        }

        out.push_str("<strong>");

        let mut title = self.draft_or_post_title(ctx, post);
        let no_title_excerpt = self.get_no_title_excerpt(ctx, env, post);
        if !no_title_excerpt.is_empty() {
            title.push_str(&format!(
                " <span class=\"trimmed-post-excerpt\">{no_title_excerpt}</span>"
            ));
        }

        if can_edit_post && post.post_status != "trash" {
            let edit_url = self.edit_post_link(ctx, env, post);
            out.push_str(&format!(
                "{pad}<a class=\"row-title\" href=\"{edit_url}\"{described_by_attr}>{title}</a>{hierarchy_linked}"
            ));
        } else {
            out.push_str(&format!("{pad}<span>{title}{hierarchy_nolink}</span>"));
        }

        out.push_str(&self.post_states_html(env, post));

        if let Some(pname) = parent_name {
            let pto = env.post_type_spec(&post.post_type);
            out.push_str(&format!(
                " | {} {}",
                pto.label_parent_item_colon,
                esc_html_str(ctx, &pname)
            ));
        }

        out.push_str("</strong>\n");

        if env.mode == "excerpt"
            && !env.is_post_type_hierarchical(&self.post_type)
            && env.current_user_can_post("read_post", post.id)
        {
            let ex = esc_html_str(ctx, &self.post_excerpt_for(post));
            if post.password_required {
                out.push_str(&format!(
                    "<span class=\"protected-post-excerpt\">{ex}</span>"
                ));
            } else {
                out.push_str(&ex);
            }
        }

        let quick_edit_enabled = apply_filters(
            ctx,
            "quick_edit_enabled_for_post_type",
            Value::Bool(true),
            &[php_str(&post.post_type)],
        )
        .to_bool();

        if quick_edit_enabled {
            out.push_str(&self.get_inline_data_html(ctx, env, post));
        }

        out
    }

    /// Port of `WP_Posts_List_Table::column_date()`.
    pub(crate) fn column_date<C: HookContext>(
        &self,
        ctx: &mut C,
        env: &PostsListEnv,
        post: &PostRecord,
    ) -> String {
        let (t_time, time_diff) = if post.post_date == "0000-00-00 00:00:00"
            || post.post_date.is_empty()
        {
            ("Unpublished".to_owned(), 0_i64)
        } else {
            let formatted = format_post_time(&post.post_date);
            let ts = mysql_datetime_to_unix_utc(
                if !post.post_date_gmt.is_empty() && post.post_date_gmt != "0000-00-00 00:00:00" {
                    &post.post_date_gmt
                } else {
                    &post.post_date
                },
            );
            (formatted, env.now_ts - ts)
        };

        let status_raw = if post.post_status == "publish" {
            "Published".to_owned()
        } else if post.post_status == "future" {
            if time_diff > 0 {
                "<strong class=\"error-message\">Missed schedule</strong>".to_owned()
            } else {
                "Scheduled".to_owned()
            }
        } else {
            "Last Modified".to_owned()
        };

        let status = php_string(&apply_filters(
            ctx,
            "post_date_column_status",
            php_str(&status_raw),
            &[post.to_value(), php_str("date"), php_str(&env.mode)],
        ));

        let mut out = String::new();
        if !status.is_empty() {
            out.push_str(&status);
            out.push_str("<br />");
        }

        let filtered_time = php_string(&apply_filters(
            ctx,
            "post_date_column_time",
            php_str(&t_time),
            &[post.to_value(), php_str("date"), php_str(&env.mode)],
        ));
        out.push_str(&filtered_time);
        out
    }

    fn comments_bubble<C: UrlContext + HookContext>(
        &self,
        ctx: &mut C,
        env: &PostsListEnv,
        post: &PostRecord,
        pending_comments: i64,
    ) -> String {
        if !env.current_user_can_post("edit_post", post.id)
            && (post.password_required || !env.current_user_can_post("read_post", post.id))
        {
            return String::new();
        }

        let approved_comments = post.comment_count;
        let approved_num = number_format_i18n(approved_comments);
        let pending_num = number_format_i18n(pending_comments);

        let approved_only_phrase = if approved_comments == 1 {
            format!("{approved_num} comment")
        } else {
            format!("{approved_num} comments")
        };
        let approved_phrase = if approved_comments == 1 {
            format!("{approved_num} approved comment")
        } else {
            format!("{approved_num} approved comments")
        };
        let pending_phrase = if pending_comments == 1 {
            format!("{pending_num} pending comment")
        } else {
            format!("{pending_num} pending comments")
        };

        let mut out = String::new();
        if approved_comments == 0 && pending_comments == 0 {
            out.push_str("<span aria-hidden=\"true\">&#8212;</span><span class=\"screen-reader-text\">No comments</span>");
        } else if approved_comments != 0 && post.post_status == "trash" {
            out.push_str(&format!(
                "<span class=\"post-com-count post-com-count-approved\"><span class=\"comment-count-approved\" aria-hidden=\"true\">{approved_num}</span><span class=\"screen-reader-text\">{}</span></span>",
                if pending_comments != 0 {
                    &approved_phrase
                } else {
                    &approved_only_phrase
                }
            ));
        } else if approved_comments != 0 {
            let mut q = PhpArray::new();
            q.insert(k("p"), Value::Int(post.id));
            q.insert(k("comment_status"), php_str("approved"));
            let raw_url = add_query_arg_array(ctx, &q, &env.admin_url("edit-comments.php"));
            let url = esc_url_str(ctx, &raw_url);
            out.push_str(&format!(
                "<a href=\"{url}\" class=\"post-com-count post-com-count-approved\"><span class=\"comment-count-approved\" aria-hidden=\"true\">{approved_num}</span><span class=\"screen-reader-text\">{}</span></a>",
                if pending_comments != 0 {
                    &approved_phrase
                } else {
                    &approved_only_phrase
                }
            ));
        } else {
            out.push_str(&format!(
                "<span class=\"post-com-count post-com-count-no-comments\"><span class=\"comment-count comment-count-no-comments\" aria-hidden=\"true\">{approved_num}</span><span class=\"screen-reader-text\">{}</span></span>",
                if pending_comments != 0 {
                    "No approved comments"
                } else {
                    "No comments"
                }
            ));
        }

        if pending_comments != 0 {
            let mut q = PhpArray::new();
            q.insert(k("p"), Value::Int(post.id));
            q.insert(k("comment_status"), php_str("moderated"));
            let raw_url = add_query_arg_array(ctx, &q, &env.admin_url("edit-comments.php"));
            let url = esc_url_str(ctx, &raw_url);
            out.push_str(&format!(
                "<a href=\"{url}\" class=\"post-com-count post-com-count-pending\"><span class=\"comment-count-pending\" aria-hidden=\"true\">{pending_num}</span><span class=\"screen-reader-text\">{pending_phrase}</span></a>"
            ));
        } else {
            out.push_str(&format!(
                "<span class=\"post-com-count post-com-count-pending post-com-count-no-pending\"><span class=\"comment-count comment-count-no-pending\" aria-hidden=\"true\">{pending_num}</span><span class=\"screen-reader-text\">{}</span></span>",
                if approved_comments != 0 {
                    "No pending comments"
                } else {
                    "No comments"
                }
            ));
        }
        out
    }

    /// Port of `WP_Posts_List_Table::column_comments()`.
    pub(crate) fn column_comments<C: UrlContext + HookContext>(
        &self,
        ctx: &mut C,
        env: &PostsListEnv,
        post: &PostRecord,
    ) -> String {
        let pending = *self.comment_pending_count.get(&post.id).unwrap_or(&0);
        let bubble = self.comments_bubble(ctx, env, post, pending);
        format!("\t\t<div class=\"post-com-count-wrapper\">\n\t\t{bubble}\t\t</div>\n\t\t")
    }

    /// Port of `WP_Posts_List_Table::column_author()`.
    pub(crate) fn column_author<C: EscapeContext + UrlContext + HookContext>(
        &self,
        ctx: &mut C,
        env: &PostsListEnv,
        post: &PostRecord,
    ) -> String {
        let author = env
            .users
            .get(&post.post_author)
            .map(|u| u.display_name.clone())
            .unwrap_or_default();
        if !author.is_empty() {
            let mut args = PhpArray::new();
            args.insert(k("post_type"), php_str(&post.post_type));
            args.insert(k("author"), Value::Int(post.post_author));
            let label = esc_html_str(ctx, &author);
            self.get_edit_link(ctx, &args, &label, "")
        } else {
            "<span aria-hidden=\"true\">&#8212;</span><span class=\"screen-reader-text\">(no author)</span>".to_owned()
        }
    }

    /// Port of `WP_Posts_List_Table::column_default()`.
    pub(crate) fn column_default<C: EscapeContext + UrlContext + HookContext>(
        &self,
        ctx: &mut C,
        env: &PostsListEnv,
        post: &PostRecord,
        column_name: &str,
    ) -> String {
        let taxonomy = if column_name == "categories" {
            Some("category")
        } else if column_name == "tags" {
            Some("post_tag")
        } else {
            column_name.strip_prefix("taxonomy-")
        };

        if let Some(tax) = taxonomy {
            let tax_obj = env
                .taxonomies
                .get(tax)
                .cloned()
                .unwrap_or_else(|| default_taxonomy_spec(tax));
            let terms = post.terms.get(tax).cloned().unwrap_or_default();
            if !terms.is_empty() {
                let mut links = PhpArray::new();
                for t in &terms {
                    let mut qv = PhpArray::new();
                    if post.post_type != "post" {
                        qv.insert(k("post_type"), php_str(&post.post_type));
                    }
                    if let Some(ref qvar) = tax_obj.query_var
                        && !qvar.is_empty()
                    {
                        qv.insert(k(qvar.as_str()), php_str(&t.slug));
                    } else {
                        qv.insert(k("taxonomy"), php_str(tax));
                        qv.insert(k("term"), php_str(&t.slug));
                    }
                    let sanitized = t.name.replace(" & ", " &#038; ");
                    let label = esc_html_str(ctx, &sanitized);
                    php_push(
                        &mut links,
                        php_str(&self.get_edit_link(ctx, &qv, &label, "")),
                    );
                }
                let filtered = apply_filters(
                    ctx,
                    "post_column_taxonomy_links",
                    Value::Array(links),
                    &[php_str(tax)],
                );
                let mut parts = Vec::new();
                if let Value::Array(arr) = filtered {
                    for (_, v) in arr.iter() {
                        parts.push(php_string(v));
                    }
                }
                return parts.join(", ");
            }
            return format!(
                "<span aria-hidden=\"true\">&#8212;</span><span class=\"screen-reader-text\">{}</span>",
                tax_obj.label_no_terms
            );
        }

        let mut out = String::new();
        if env.is_post_type_hierarchical(&post.post_type) {
            do_action(
                ctx,
                "manage_pages_custom_column",
                &[php_str(column_name), Value::Int(post.id)],
            );
            let s = apply_filters(
                ctx,
                "wprs_capture_manage_pages_custom_column",
                php_str(""),
                &[php_str(column_name), Value::Int(post.id)],
            );
            out.push_str(&php_string(&s));
        } else {
            do_action(
                ctx,
                "manage_posts_custom_column",
                &[php_str(column_name), Value::Int(post.id)],
            );
            let s = apply_filters(
                ctx,
                "wprs_capture_manage_posts_custom_column",
                php_str(""),
                &[php_str(column_name), Value::Int(post.id)],
            );
            out.push_str(&php_string(&s));
        }

        let dyn_hook = format!("manage_{}_posts_custom_column", post.post_type);
        do_action(ctx, &dyn_hook, &[php_str(column_name), Value::Int(post.id)]);
        let s2 = apply_filters(
            ctx,
            "wprs_capture_manage_dyn_custom_column",
            php_str(""),
            &[
                php_str(&post.post_type),
                php_str(column_name),
                Value::Int(post.id),
            ],
        );
        out.push_str(&php_string(&s2));
        out
    }

    /// Port of `WP_Posts_List_Table::get_default_primary_column_name()`.
    pub(crate) fn get_default_primary_column_name(&self) -> String {
        "title".to_owned()
    }

    /// Port of `WP_Posts_List_Table::handle_row_actions()`.
    pub(crate) fn handle_row_actions<C: EscapeContext + UrlContext + HookContext>(
        &self,
        ctx: &mut C,
        env: &PostsListEnv,
        post: &PostRecord,
        column_name: &str,
        primary: &str,
    ) -> String {
        if primary != column_name {
            return String::new();
        }

        let pto = env.post_type_spec(&post.post_type);
        let can_edit_post = env.current_user_can_post("edit_post", post.id);
        let mut actions = PhpArray::new();
        let title = self.draft_or_post_title(ctx, post);

        if can_edit_post && post.post_status != "trash" {
            let edit_url = self.edit_post_link(ctx, env, post);
            let aria = esc_attr_str(ctx, &format!("Edit &#8220;{title}&#8221;"));
            actions.insert(
                k("edit"),
                php_str(&format!(
                    "<a href=\"{edit_url}\" aria-label=\"{aria}\">Edit</a>"
                )),
            );

            let quick_edit_enabled = apply_filters(
                ctx,
                "quick_edit_enabled_for_post_type",
                Value::Bool(true),
                &[php_str(&post.post_type)],
            )
            .to_bool();

            if quick_edit_enabled && post.post_type != "wp_block" {
                let aria_qe =
                    esc_attr_str(ctx, &format!("Quick edit &#8220;{title}&#8221; inline"));
                actions.insert(
                    k("inline hide-if-no-js"),
                    php_str(&format!(
                        "<button type=\"button\" class=\"button-link editinline\" aria-label=\"{aria_qe}\" aria-expanded=\"false\">Quick&nbsp;Edit</button>"
                    )),
                );
            }
        }

        if env.current_user_can_post("delete_post", post.id) {
            if post.post_status == "trash" {
                let url = self.untrash_post_link(ctx, env, post);
                let aria = esc_attr_str(
                    ctx,
                    &format!("Restore &#8220;{title}&#8221; from the Trash"),
                );
                actions.insert(
                    k("untrash"),
                    php_str(&format!(
                        "<a href=\"{url}\" aria-label=\"{aria}\">Restore</a>"
                    )),
                );
            } else if env.empty_trash_days != 0 {
                let url = self.delete_post_link(ctx, env, post, false);
                let aria = esc_attr_str(ctx, &format!("Move &#8220;{title}&#8221; to the Trash"));
                actions.insert(
                    k("trash"),
                    php_str(&format!(
                        "<a href=\"{url}\" class=\"submitdelete\" aria-label=\"{aria}\">Trash</a>"
                    )),
                );
            }

            if post.post_status == "trash" || env.empty_trash_days == 0 {
                let url = self.delete_post_link(ctx, env, post, true);
                let aria = esc_attr_str(ctx, &format!("Delete &#8220;{title}&#8221; permanently"));
                actions.insert(
                    k("delete"),
                    php_str(&format!(
                        "<a href=\"{url}\" class=\"submitdelete\" aria-label=\"{aria}\">Delete Permanently</a>"
                    )),
                );
            }
        }

        if pto.viewable {
            if matches!(post.post_status.as_str(), "pending" | "draft" | "future") {
                if can_edit_post {
                    let preview_url = self.preview_link_for(ctx, env, post);
                    let aria = esc_attr_str(ctx, &format!("Preview &#8220;{title}&#8221;"));
                    actions.insert(
                        k("view"),
                        php_str(&format!(
                            "<a href=\"{preview_url}\" rel=\"bookmark\" aria-label=\"{aria}\">Preview</a>"
                        )),
                    );
                }
            } else if post.post_status != "trash" {
                let view_url = self.permalink_for(env, post);
                let aria = esc_attr_str(ctx, &format!("View &#8220;{title}&#8221;"));
                actions.insert(
                    k("view"),
                    php_str(&format!(
                        "<a href=\"{view_url}\" rel=\"bookmark\" aria-label=\"{aria}\">View</a>"
                    )),
                );
            }
        }

        if post.post_type == "wp_block" {
            let aria = esc_attr_str(ctx, &format!("Export &#8220;{title}&#8221; as JSON"));
            actions.insert(
                k("export"),
                php_str(&format!(
                    "<button type=\"button\" class=\"wp-list-reusable-blocks__export button-link\" data-id=\"{}\" aria-label=\"{aria}\">Export as JSON</button>",
                    post.id
                )),
            );
        }

        let filtered = if env.is_post_type_hierarchical(&post.post_type) {
            apply_filters(
                ctx,
                "page_row_actions",
                Value::Array(actions),
                &[post.to_value()],
            )
        } else {
            apply_filters(
                ctx,
                "post_row_actions",
                Value::Array(actions),
                &[post.to_value()],
            )
        };
        let final_actions = match filtered {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        };
        self.base
            .row_actions(&env.list_table_env(), &final_actions, false)
    }

    /// Port of `WP_Posts_List_Table::single_row()`.
    pub(crate) fn single_row<C: EscapeContext + UrlContext + HookContext>(
        &mut self,
        ctx: &mut C,
        env: &PostsListEnv,
        post: &PostRecord,
        level: usize,
    ) -> String {
        self.current_level = level;

        let mut classes = vec![
            "iedit".to_owned(),
            format!(
                "author-{}",
                if env.current_user_id == post.post_author {
                    "self"
                } else {
                    "other"
                }
            ),
        ];

        if post.lock_user_id > 0 && post.lock_user_id != env.current_user_id {
            classes.push("wp-locked".to_owned());
        }

        let mut ancestor_count = 0usize;
        let mut cur = post.post_parent;
        let mut seen = BTreeSet::new();
        while cur > 0 && seen.insert(cur) {
            ancestor_count += 1;
            cur = env.get_post(cur).map(|p| p.post_parent).unwrap_or(0);
        }
        classes.push(format!("level-{ancestor_count}"));

        // get_post_class
        classes.push(format!("post-{}", post.id));
        classes.push(post.post_type.clone());
        classes.push(format!("type-{}", post.post_type));
        classes.push(format!("status-{}", post.post_status));
        if env.post_type_supports(&post.post_type, "post-formats") {
            let fmt = if post.post_format.is_empty() {
                "standard"
            } else {
                &post.post_format
            };
            classes.push(format!("format-{fmt}"));
        }
        if post.sticky {
            classes.push("sticky".to_owned());
        }
        classes.push("hentry".to_owned());
        for (tax_name, terms) in &post.terms {
            let prefix = if tax_name == "post_tag" {
                "tag"
            } else {
                tax_name.as_str()
            };
            for t in terms {
                classes.push(format!("{prefix}-{}", t.slug));
            }
        }

        // Render columns via get_columns + hidden_columns + primary
        let cols = self.get_columns(ctx, env);
        let primary = self.get_default_primary_column_name();
        let mut cells = String::new();
        for (k, v) in cols.iter() {
            let col_name = match k {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(n) => n.to_string(),
            };
            let display_name = php_string(v);
            let mut cell_classes = format!("{col_name} column-{col_name}");
            if primary == col_name {
                cell_classes.push_str(" has-row-actions column-primary");
            }
            if env.hidden_columns.contains(&col_name) {
                cell_classes.push_str(" hidden");
            }
            let data = format!(
                "data-colname=\"{}\"",
                esc_attr_str(ctx, &strip_tags_wp(&display_name))
            );
            if col_name == "cb" {
                cells.push_str("<td class=\"check-column\">");
                cells.push_str(&self.column_cb(ctx, env, post));
                cells.push_str("</td>");
            } else if col_name == "title" {
                cells.push_str(&self._column_title(ctx, env, post, &cell_classes, &data, &primary));
            } else if col_name == "date" {
                cells.push_str(&format!("<td class='{cell_classes}' {data}>"));
                cells.push_str(&self.column_date(ctx, env, post));
                cells.push_str(&self.handle_row_actions(ctx, env, post, &col_name, &primary));
                cells.push_str("</td>");
            } else if col_name == "comments" {
                cells.push_str(&format!("<td class='{cell_classes}' {data}>"));
                cells.push_str(&self.column_comments(ctx, env, post));
                cells.push_str(&self.handle_row_actions(ctx, env, post, &col_name, &primary));
                cells.push_str("</td>");
            } else if col_name == "author" {
                cells.push_str(&format!("<td class='{cell_classes}' {data}>"));
                cells.push_str(&self.column_author(ctx, env, post));
                cells.push_str(&self.handle_row_actions(ctx, env, post, &col_name, &primary));
                cells.push_str("</td>");
            } else {
                cells.push_str(&format!("<td class='{cell_classes}' {data}>"));
                cells.push_str(&self.column_default(ctx, env, post, &col_name));
                cells.push_str(&self.handle_row_actions(ctx, env, post, &col_name, &primary));
                cells.push_str("</td>");
            }
        }

        format!(
            "\t\t<tr id=\"post-{}\" class=\"{}\">\n\t\t\t{cells}\t\t</tr>\n\t\t",
            post.id,
            classes.join(" ")
        )
    }

    fn touch_time_inline(&self, env: &PostsListEnv) -> String {
        let post_date = env
            .get_post(env.current_post_id)
            .map(|p| p.post_date.as_str())
            .unwrap_or("2020-05-10 14:25:30");
        let (aa, mm_num, jj_num, hh_num, mn_num, ss_num) =
            parse_mysql_datetime(post_date).unwrap_or((2020, 5, 10, 14, 25, 30));
        let mm = format!("{mm_num:02}");
        let jj = format!("{jj_num:02}");
        let aa_s = format!("{aa:04}");
        let hh = format!("{hh_num:02}");
        let mn = format!("{mn_num:02}");
        let ss = format!("{ss_num:02}");

        let mut month = String::from(
            "<label><span class=\"screen-reader-text\">Month</span><select class=\"form-required\" name=\"mm\">\n",
        );
        for i in 1..=12usize {
            let mnum = format!("{i:02}");
            let mtxt = MONTH_ABBREVS[i - 1];
            let sel = selected_attr(&mnum, &mm);
            month.push_str(&format!(
                "\t\t\t<option value=\"{mnum}\" data-text=\"{mtxt}\" {sel}>{mnum}-{mtxt}</option>\n"
            ));
        }
        month.push_str("</select></label>");
        let day = format!(
            "<label><span class=\"screen-reader-text\">Day</span><input type=\"text\" name=\"jj\" value=\"{jj}\" size=\"2\" maxlength=\"2\" autocomplete=\"off\" class=\"form-required\" inputmode=\"numeric\" /></label>"
        );
        let year = format!(
            "<label><span class=\"screen-reader-text\">Year</span><input type=\"text\" name=\"aa\" value=\"{aa_s}\" size=\"4\" maxlength=\"4\" autocomplete=\"off\" class=\"form-required\" inputmode=\"numeric\" /></label>"
        );
        let hour = format!(
            "<label><span class=\"screen-reader-text\">Hour</span><input type=\"text\" name=\"hh\" value=\"{hh}\" size=\"2\" maxlength=\"2\" autocomplete=\"off\" class=\"form-required\" inputmode=\"numeric\" /></label>"
        );
        let minute = format!(
            "<label><span class=\"screen-reader-text\">Minute</span><input type=\"text\" name=\"mn\" value=\"{mn}\" size=\"2\" maxlength=\"2\" autocomplete=\"off\" class=\"form-required\" inputmode=\"numeric\" /></label>"
        );
        format!(
            "<div class=\"timestamp-wrap\">{month} {day}, {year} at {hour}:{minute}</div><input type=\"hidden\" id=\"ss\" name=\"ss\" value=\"{ss}\" />"
        )
    }

    /// Port of `WP_Posts_List_Table::inline_edit()`.
    pub(crate) fn inline_edit<C: EscapeContext + HookContext>(
        &mut self,
        ctx: &mut C,
        env: &PostsListEnv,
    ) -> String {
        let pto = env.post_type_spec(&self.post_type);
        let mut hierarchical_taxonomies: Vec<TaxonomySpec> = Vec::new();
        let mut flat_taxonomies: Vec<TaxonomySpec> = Vec::new();

        for tax_name in &pto.taxonomies {
            let Some(tax) = env.taxonomies.get(tax_name) else {
                continue;
            };
            let show = apply_filters(
                ctx,
                "quick_edit_show_taxonomy",
                Value::Bool(tax.show_in_quick_edit),
                &[php_str(tax_name), php_str(&self.post_type)],
            )
            .to_bool();
            if !show {
                continue;
            }
            if tax.hierarchical {
                hierarchical_taxonomies.push(tax.clone());
            } else {
                flat_taxonomies.push(tax.clone());
            }
        }

        let m = if env.mode == "excerpt" {
            "excerpt"
        } else {
            "list"
        };
        let can_publish = env.current_user_can(&pto.cap_publish_posts);
        let core_columns: BTreeSet<&str> = [
            "cb",
            "date",
            "title",
            "categories",
            "tags",
            "comments",
            "author",
        ]
        .into_iter()
        .collect();

        let cols = self.get_columns(ctx, env);
        let col_count = cols
            .iter()
            .filter(|(k, _)| {
                let name = match k {
                    Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                    Key::Int(n) => n.to_string(),
                };
                !env.hidden_columns.contains(&name)
            })
            .count();

        let hclass = if !hierarchical_taxonomies.is_empty() {
            "post"
        } else {
            "page"
        };
        let inline_edit_classes = format!("inline-edit-row inline-edit-row-{hclass}");
        let bulk_edit_classes = format!(
            "bulk-edit-row bulk-edit-row-{hclass} bulk-edit-{}",
            self.post_type
        );
        let quick_edit_classes = format!(
            "quick-edit-row quick-edit-row-{hclass} inline-edit-{}",
            self.post_type
        );

        let mut out = String::from(
            "\n\t\t<form method=\"get\">\n\t\t<table style=\"display: none\"><tbody id=\"inlineedit\">\n\t\t",
        );

        for bulk in 0..2 {
            let is_bulk = bulk != 0;
            let classes = format!(
                "{inline_edit_classes} {}",
                if is_bulk {
                    &bulk_edit_classes
                } else {
                    &quick_edit_classes
                }
            );
            let row_id = if is_bulk { "bulk-edit" } else { "inline-edit" };
            let legend_prefix = if is_bulk { "bulk" } else { "quick" };
            let legend_text = if is_bulk { "Bulk Edit" } else { "Quick Edit" };

            out.push_str(&format!(
                "\t\t\t<tr id=\"{row_id}\" class=\"{classes}\" style=\"display: none\">\n\t\t\t<td colspan=\"{col_count}\" class=\"colspanchange\">\n\t\t\t<div class=\"inline-edit-wrapper\" role=\"region\" aria-labelledby=\"{legend_prefix}-edit-legend\">\n\t\t\t<fieldset class=\"inline-edit-col-left\">\n\t\t\t\t<legend class=\"inline-edit-legend\" id=\"{legend_prefix}-edit-legend\">{legend_text}</legend>\n\t\t\t\t<div class=\"inline-edit-col\">\n\n\t\t\t\t"
            ));

            if pto.supports.contains("title") {
                if is_bulk {
                    out.push_str("\n\t\t\t\t\t\n\t\t\t\t\t\t<div id=\"bulk-title-div\">\n\t\t\t\t\t\t\t<div id=\"bulk-titles\"></div>\n\t\t\t\t\t\t</div>\n\n\t\t\t\t\t");
                } else {
                    out.push_str("\n\t\t\t\t\t\n\t\t\t\t\t\t<label>\n\t\t\t\t\t\t\t<span class=\"title\">Title</span>\n\t\t\t\t\t\t\t<span class=\"input-text-wrap\"><input type=\"text\" name=\"post_title\" class=\"ptitle\" value=\"\" /></span>\n\t\t\t\t\t\t</label>\n\n\t\t\t\t\t\t");
                    if pto.viewable {
                        out.push_str("\n\t\t\t\t\t\t\t<label>\n\t\t\t\t\t\t\t\t<span class=\"title\">Slug</span>\n\t\t\t\t\t\t\t\t<span class=\"input-text-wrap\"><input type=\"text\" name=\"post_name\" value=\"\" autocomplete=\"off\" spellcheck=\"false\" /></span>\n\t\t\t\t\t\t\t</label>\n\n\t\t\t\t\t\t");
                    }
                    out.push_str("\n\t\t\t\t\t");
                }
                out.push_str("\n\t\t\t\t");
            }
            out.push_str("\n\t\t\t\t");

            if !is_bulk {
                out.push_str("\t\t\t\t\t<fieldset class=\"inline-edit-date\">\n\t\t\t\t\t\t<legend><span class=\"title\">Date</span></legend>\n\t\t\t\t\t\t");
                out.push_str(&self.touch_time_inline(env));
                out.push_str("\t\t\t\t\t</fieldset>\n\t\t\t\t\t<br class=\"clear\" />\n\t\t\t\t");
            }
            out.push_str("\n\t\t\t\t");

            let mut authors_dropdown = String::new();
            if pto.supports.contains("author") {
                if env.current_user_can(&pto.cap_edit_others_posts) {
                    if env.large_user_count {
                        authors_dropdown =
                            "<select name=\"post_author\" class=\"authors hidden\"></select>"
                                .to_owned();
                    } else {
                        let mut users_opt = PhpArray::new();
                        users_opt.insert(k("hide_if_only_one_author"), Value::Bool(false));
                        let mut cap_arr = PhpArray::new();
                        php_push(&mut cap_arr, php_str(&pto.cap_edit_posts));
                        users_opt.insert(k("capability"), Value::Array(cap_arr));
                        users_opt.insert(k("name"), php_str("post_author"));
                        users_opt.insert(k("class"), php_str("authors"));
                        users_opt.insert(k("multi"), Value::Int(1));
                        users_opt.insert(k("echo"), Value::Int(0));
                        users_opt.insert(k("show"), php_str("display_name_with_login"));
                        if is_bulk {
                            users_opt.insert(
                                k("show_option_none"),
                                php_str("&mdash; No Change &mdash;"),
                            );
                        }
                        let filtered_opt = apply_filters(
                            ctx,
                            "quick_edit_dropdown_authors_args",
                            Value::Array(users_opt),
                            &[Value::Int(bulk)],
                        );
                        let (sel_name, sel_class, opt_none) = match filtered_opt {
                            Value::Array(ref a) => (
                                php_get_str(a, "name").unwrap_or_else(|| "post_author".to_owned()),
                                php_get_str(a, "class").unwrap_or_else(|| "authors".to_owned()),
                                php_get_str(a, "show_option_none"),
                            ),
                            _ => ("post_author".to_owned(), "authors".to_owned(), None),
                        };
                        if !env.dropdown_users.is_empty() {
                            let mut sel = format!(
                                "<select name='{}' class='{}'>\n",
                                esc_attr_str(ctx, &sel_name),
                                esc_attr_str(ctx, &sel_class)
                            );
                            if let Some(none_lbl) = opt_none {
                                sel.push_str(&format!(
                                    "\t<option value='-1'>{none_lbl}</option>\n"
                                ));
                            }
                            for u in &env.dropdown_users {
                                let label = esc_html_str(
                                    ctx,
                                    &format!("{} ({})", u.display_name, u.user_login),
                                );
                                sel.push_str(&format!(
                                    "\t<option value='{}'>{label}</option>\n",
                                    u.id
                                ));
                            }
                            sel.push_str("</select>");
                            authors_dropdown = format!(
                                "<label class=\"inline-edit-author\"><span class=\"title\">Author</span>{sel}</label>"
                            );
                        }
                    }
                }
                if !is_bulk {
                    out.push_str(&authors_dropdown);
                }
            }
            out.push_str("\n\t\t\t\t");

            if !is_bulk && can_publish {
                out.push_str("\n\t\t\t\t\t<div class=\"inline-edit-group wp-clearfix\">\n\t\t\t\t\t\t<label class=\"alignleft\">\n\t\t\t\t\t\t\t<span class=\"title\">Password</span>\n\t\t\t\t\t\t\t<span class=\"input-text-wrap\"><input type=\"text\" name=\"post_password\" class=\"inline-edit-password-input ltr\" value=\"\" /></span>\n\t\t\t\t\t\t</label>\n\n\t\t\t\t\t\t<span class=\"alignleft inline-edit-or\">\n\t\t\t\t\t\t\t&ndash;OR&ndash;\t\t\t\t\t\t</span>\n\t\t\t\t\t\t<label class=\"alignleft inline-edit-private\">\n\t\t\t\t\t\t\t<input type=\"checkbox\" name=\"keep_private\" value=\"private\" />\n\t\t\t\t\t\t\t<span class=\"checkbox-title\">Private</span>\n\t\t\t\t\t\t</label>\n\t\t\t\t\t</div>\n\n\t\t\t\t");
            }

            out.push_str("\n\t\t\t\t</div>\n\t\t\t</fieldset>\n\n\t\t\t");

            if !hierarchical_taxonomies.is_empty() && !is_bulk {
                out.push_str("\n\t\t\t\t<fieldset class=\"inline-edit-col-center inline-edit-categories\">\n\t\t\t\t\t<div class=\"inline-edit-col\">\n\n\t\t\t\t\t");
                for tax in &hierarchical_taxonomies {
                    let hidden_name = if tax.name == "category" {
                        "post_category[]".to_owned()
                    } else {
                        format!("tax_input[{}][]", esc_attr_str(ctx, &tax.name))
                    };
                    out.push_str(&format!(
                        "\n\t\t\t\t\t\t<span class=\"title inline-edit-categories-label\">{}</span>\n\t\t\t\t\t\t<input type=\"hidden\" name=\"{hidden_name}\" value=\"0\" />\n\t\t\t\t\t\t<ul class=\"cat-checklist {}-checklist\">\n\t\t\t\t\t\t\t",
                        esc_html_str(ctx, &tax.label_name),
                        esc_attr_str(ctx, &tax.name)
                    ));
                    // wp_terms_checklist(0, ['taxonomy' => tax.name])
                    if tax.name == "category" {
                        let mut sorted = env.category_terms.clone();
                        sorted.sort_by_key(|a| a.name.to_lowercase());
                        let mut uid_counter = 0usize;
                        for t in &sorted {
                            let input_name = "post_category[]";
                            uid_counter += 1;
                            let li_id = format!("in-category-{}-{uid_counter}", t.term_id);
                            uid_counter += 1;
                            let inp_id = format!("in-category-{}-{uid_counter}", t.term_id);
                            out.push_str(&format!(
                                "\n<li id='{li_id}' class=\"popular-category\"><label class=\"selectit\"><input value=\"{}\" type=\"checkbox\" name=\"{input_name}\" id=\"{inp_id}\" /> {}</label></li>\n",
                                t.term_id,
                                esc_html_str(ctx, &t.name)
                            ));
                        }
                    }
                    out.push_str("\t\t\t\t\t\t</ul>\n\n\t\t\t\t\t");
                }
                out.push_str("\n\t\t\t\t\t</div>\n\t\t\t\t</fieldset>\n\n\t\t\t");
            }

            out.push_str("\n\t\t\t<fieldset class=\"inline-edit-col-right\">\n\t\t\t\t<div class=\"inline-edit-col\">\n\n\t\t\t\t");

            if pto.supports.contains("author") && is_bulk {
                out.push_str(&authors_dropdown);
            }
            out.push_str("\n\t\t\t\t");

            if pto.supports.contains("page-attributes") {
                if pto.hierarchical {
                    out.push_str("\n\t\t\t\t\t\n\t\t\t\t\t\t<label>\n\t\t\t\t\t\t\t<span class=\"title\">Parent</span>\n\t\t\t\t\t\t\t");
                    let mut dd_args = PhpArray::new();
                    dd_args.insert(k("post_type"), php_str(&pto.name));
                    dd_args.insert(k("selected"), Value::Int(0));
                    dd_args.insert(k("name"), php_str("post_parent"));
                    dd_args.insert(k("show_option_none"), php_str("Main Page (no parent)"));
                    dd_args.insert(k("option_none_value"), Value::Int(0));
                    dd_args.insert(k("sort_column"), php_str("menu_order, post_title"));
                    if is_bulk {
                        dd_args.insert(
                            k("show_option_no_change"),
                            php_str("&mdash; No Change &mdash;"),
                        );
                        dd_args.insert(k("id"), php_str("bulk_edit_post_parent"));
                    }
                    let filtered_dd = apply_filters(
                        ctx,
                        "quick_edit_dropdown_pages_args",
                        Value::Array(dd_args),
                        &[Value::Int(bulk)],
                    );
                    if !env.all_pages.is_empty()
                        && let Value::Array(ref a) = filtered_dd
                    {
                        let name =
                            php_get_str(a, "name").unwrap_or_else(|| "post_parent".to_owned());
                        let id = php_get_str(a, "id").unwrap_or_else(|| name.clone());
                        let none = php_get_str(a, "show_option_none").unwrap_or_default();
                        let no_chg = php_get_str(a, "show_option_no_change").unwrap_or_default();
                        out.push_str(&format!(
                            "<select name='{}' id='{}'>\n",
                            esc_attr_str(ctx, &name),
                            esc_attr_str(ctx, &id)
                        ));
                        if !no_chg.is_empty() {
                            out.push_str(&format!("\t<option value=\"-1\">{no_chg}</option>\n"));
                        }
                        if !none.is_empty() {
                            out.push_str(&format!("\t<option value=\"0\">{none}</option>\n"));
                        }
                        for p in &env.all_pages {
                            let t = if p.post_title.is_empty() {
                                format!("#{} (no title)", p.id)
                            } else {
                                p.post_title.clone()
                            };
                            out.push_str(&format!(
                                "\t<option class=\"level-0\" value=\"{}\">{}</option>\n",
                                p.id,
                                esc_html_str(ctx, &t)
                            ));
                        }
                        out.push_str("</select>\n");
                    }
                    out.push_str("\t\t\t\t\t\t</label>\n\n\t\t\t\t\t");
                }
                out.push_str("\n\t\t\t\t\t");
                if !is_bulk {
                    out.push_str("\n\t\t\t\t\t\t<label>\n\t\t\t\t\t\t\t<span class=\"title\">Order</span>\n\t\t\t\t\t\t\t<span class=\"input-text-wrap\"><input type=\"text\" name=\"menu_order\" class=\"inline-edit-menu-order-input\" value=\"0\" /></span>\n\t\t\t\t\t\t</label>\n\n\t\t\t\t\t");
                }
                out.push_str("\n\t\t\t\t");
            }
            out.push_str("\n\t\t\t\t");

            if !env.page_templates.is_empty() {
                out.push_str("\n\t\t\t\t\t<label>\n\t\t\t\t\t\t<span class=\"title\">Template</span>\n\t\t\t\t\t\t<select name=\"page_template\">\n\t\t\t\t\t\t\t");
                if is_bulk {
                    out.push_str("\t\t\t\t\t\t\t<option value=\"-1\">&mdash; No Change &mdash;</option>\n\t\t\t\t\t\t\t");
                }
                out.push_str("\t\t\t\t\t\t\t");
                let default_title = php_string(&apply_filters(
                    ctx,
                    "default_page_template_title",
                    php_str("Default template"),
                    &[php_str("quick-edit")],
                ));
                out.push_str(&format!(
                    "\t\t\t\t\t\t\t<option value=\"default\">{}</option>\n\t\t\t\t\t\t\t",
                    esc_html_str(ctx, &default_title)
                ));
                for (tpl_name, tpl_file) in &env.page_templates {
                    out.push_str(&format!(
                        "\n\t<option value='{}' >{}</option>",
                        esc_attr_str(ctx, tpl_file),
                        esc_html_str(ctx, tpl_name)
                    ));
                }
                out.push_str("\t\t\t\t\t\t</select>\n\t\t\t\t\t</label>\n\n\t\t\t\t");
            }
            out.push_str("\n\t\t\t\t");

            if !flat_taxonomies.is_empty() && !is_bulk {
                out.push_str("\n\t\t\t\t\t");
                for tax in &flat_taxonomies {
                    out.push_str("\n\t\t\t\t\t\t");
                    if env.current_user_can(&tax.cap_assign_terms) {
                        let tname = esc_attr_str(ctx, &tax.name);
                        out.push_str(&format!(
                            "\t\t\t\t\t\t\t\t\t\t\t\t\t\t<div class=\"inline-edit-tags-wrap\">\n\t\t\t\t\t\t\t<label class=\"inline-edit-tags\">\n\t\t\t\t\t\t\t\t<span class=\"title\">{}</span>\n\t\t\t\t\t\t\t\t<textarea data-wp-taxonomy=\"{tname}\" cols=\"22\" rows=\"1\" name=\"tax_input[{tname}]\" class=\"tax_input_{tname}\" aria-describedby=\"inline-edit-{tname}-desc\"></textarea>\n\t\t\t\t\t\t\t</label>\n\t\t\t\t\t\t\t<p class=\"howto\" id=\"inline-edit-{tname}-desc\">{}</p>\n\t\t\t\t\t\t\t</div>\n\t\t\t\t\t\t",
                            esc_html_str(ctx, &tax.label_name),
                            esc_html_str(ctx, &tax.label_separate_items_with_commas)
                        ));
                    }
                    out.push_str("\n\t\t\t\t\t");
                }
                out.push_str("\n\t\t\t\t");
            }
            out.push_str("\n\t\t\t\t");

            if pto.supports.contains("comments") || pto.supports.contains("trackbacks") {
                if is_bulk {
                    out.push_str("\n\t\t\t\t\t\n\t\t\t\t\t\t<div class=\"inline-edit-group wp-clearfix\">\n\n\t\t\t\t\t\t");
                    if pto.supports.contains("comments") {
                        out.push_str("\n\t\t\t\t\t\t\t<label class=\"alignleft\">\n\t\t\t\t\t\t\t\t<span class=\"title\">Comments</span>\n\t\t\t\t\t\t\t\t<select name=\"comment_status\">\n\t\t\t\t\t\t\t\t\t<option value=\"\">&mdash; No Change &mdash;</option>\n\t\t\t\t\t\t\t\t\t<option value=\"open\">Allow</option>\n\t\t\t\t\t\t\t\t\t<option value=\"closed\">Do not allow</option>\n\t\t\t\t\t\t\t\t</select>\n\t\t\t\t\t\t\t</label>\n\n\t\t\t\t\t\t");
                    }
                    out.push_str("\n\t\t\t\t\t\t");
                    if pto.supports.contains("trackbacks") {
                        out.push_str("\n\t\t\t\t\t\t\t<label class=\"alignright\">\n\t\t\t\t\t\t\t\t<span class=\"title\">Pings</span>\n\t\t\t\t\t\t\t\t<select name=\"ping_status\">\n\t\t\t\t\t\t\t\t\t<option value=\"\">&mdash; No Change &mdash;</option>\n\t\t\t\t\t\t\t\t\t<option value=\"open\">Allow</option>\n\t\t\t\t\t\t\t\t\t<option value=\"closed\">Do not allow</option>\n\t\t\t\t\t\t\t\t</select>\n\t\t\t\t\t\t\t</label>\n\n\t\t\t\t\t\t");
                    }
                    out.push_str("\n\t\t\t\t\t\t</div>\n\n\t\t\t\t\t");
                } else {
                    out.push_str("\n\t\t\t\t\t\n\t\t\t\t\t\t<div class=\"inline-edit-group wp-clearfix\">\n\n\t\t\t\t\t\t");
                    if pto.supports.contains("comments") {
                        out.push_str("\n\t\t\t\t\t\t\t<label class=\"alignleft\">\n\t\t\t\t\t\t\t\t<input type=\"checkbox\" name=\"comment_status\" value=\"open\" />\n\t\t\t\t\t\t\t\t<span class=\"checkbox-title\">Allow Comments</span>\n\t\t\t\t\t\t\t</label>\n\n\t\t\t\t\t\t");
                    }
                    out.push_str("\n\t\t\t\t\t\t");
                    if pto.supports.contains("trackbacks") {
                        out.push_str("\n\t\t\t\t\t\t\t<label class=\"alignleft\">\n\t\t\t\t\t\t\t\t<input type=\"checkbox\" name=\"ping_status\" value=\"open\" />\n\t\t\t\t\t\t\t\t<span class=\"checkbox-title\">Allow Pings</span>\n\t\t\t\t\t\t\t</label>\n\n\t\t\t\t\t\t");
                    }
                    out.push_str("\n\t\t\t\t\t\t</div>\n\n\t\t\t\t\t");
                }
                out.push_str("\n\t\t\t\t");
            }

            out.push_str("\n\t\t\t\t\t<div class=\"inline-edit-group wp-clearfix\">\n\n\t\t\t\t\t\t<label class=\"inline-edit-status alignleft\">\n\t\t\t\t\t\t\t<span class=\"title\">Status</span>\n\t\t\t\t\t\t\t<select name=\"_status\">\n\t\t\t\t\t\t\t\t");
            let mut statuses = PhpArray::new();
            if is_bulk {
                statuses.insert(k("-1"), php_str("&mdash; No Change &mdash;"));
            }
            if can_publish {
                statuses.insert(k("publish"), php_str("Published"));
                statuses.insert(k("future"), php_str("Scheduled"));
                if is_bulk {
                    statuses.insert(k("private"), php_str("Private"));
                }
            }
            statuses.insert(k("pending"), php_str("Pending Review"));
            statuses.insert(k("draft"), php_str("Draft"));
            let filtered_statuses = apply_filters(
                ctx,
                "quick_edit_statuses",
                Value::Array(statuses),
                &[
                    php_str(&self.post_type),
                    Value::Int(bulk),
                    Value::Bool(can_publish),
                ],
            );
            if let Value::Array(arr) = filtered_statuses {
                for (k, v) in arr.iter() {
                    let ks = match k {
                        Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                        Key::Int(n) => n.to_string(),
                    };
                    let vs = php_string(v);
                    out.push_str(&format!(
                        "\t\t\t\t\t\t\t\t\t<option value=\"{}\">{}</option>\n\t\t\t\t\t\t\t\t\t",
                        esc_attr_str(ctx, &ks),
                        esc_attr_str(ctx, &vs)
                    ));
                }
            }
            out.push_str("\t\t\t\t\t\t\t</select>\n\t\t\t\t\t\t</label>\n\n\t\t\t\t\t\t");

            if self.post_type == "post"
                && can_publish
                && env.current_user_can(&pto.cap_edit_others_posts)
            {
                if is_bulk {
                    out.push_str("\n\t\t\t\t\t\t\t\n\t\t\t\t\t\t\t\t<label class=\"alignright\">\n\t\t\t\t\t\t\t\t\t<span class=\"title\">Sticky</span>\n\t\t\t\t\t\t\t\t\t<select name=\"sticky\">\n\t\t\t\t\t\t\t\t\t\t<option value=\"-1\">&mdash; No Change &mdash;</option>\n\t\t\t\t\t\t\t\t\t\t<option value=\"sticky\">Sticky</option>\n\t\t\t\t\t\t\t\t\t\t<option value=\"unsticky\">Not Sticky</option>\n\t\t\t\t\t\t\t\t\t</select>\n\t\t\t\t\t\t\t\t</label>\n\n\t\t\t\t\t\t\t");
                } else {
                    out.push_str("\n\t\t\t\t\t\t\t\n\t\t\t\t\t\t\t\t<label class=\"alignleft\">\n\t\t\t\t\t\t\t\t\t<input type=\"checkbox\" name=\"sticky\" value=\"sticky\" />\n\t\t\t\t\t\t\t\t\t<span class=\"checkbox-title\">Make this post sticky</span>\n\t\t\t\t\t\t\t\t</label>\n\n\t\t\t\t\t\t\t");
                }
                out.push_str("\n\t\t\t\t\t\t");
            }
            out.push_str("\n\t\t\t\t\t</div>\n\n\t\t\t\t");

            if is_bulk
                && pto.supports.contains("post-formats")
                && let Some(ref fmts) = env.theme_post_formats
            {
                out.push_str("\t\t\t\t\t\n\t\t\t\t\t<label class=\"alignleft\">\n\t\t\t\t\t\t<span class=\"title\">Format</span>\n\t\t\t\t\t\t<select name=\"post_format\">\n\t\t\t\t\t\t\t<option value=\"-1\">&mdash; No Change &mdash;</option>\n\t\t\t\t\t\t\t<option value=\"0\">Standard</option>\n\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t");
                for fmt in fmts {
                    out.push_str(&format!(
                        "\t\t\t\t\t\t\t\t\t<option value=\"{}\">{}</option>\n\t\t\t\t\t\t\t\t",
                        esc_attr_str(ctx, fmt),
                        esc_html_str(ctx, post_format_string(fmt))
                    ));
                }
                out.push_str("\t\t\t\t\t\t\t\t\t\t\t\t\t</select>\n\t\t\t\t\t</label>\n\n\t\t\t\t");
            }

            out.push_str("\n\t\t\t\t</div>\n\t\t\t</fieldset>\n\n\t\t\t");

            for (k, _) in cols.iter() {
                let col_name = match k {
                    Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                    Key::Int(n) => n.to_string(),
                };
                if core_columns.contains(col_name.as_str()) {
                    continue;
                }
                if is_bulk {
                    do_action(
                        ctx,
                        "bulk_edit_custom_box",
                        &[php_str(&col_name), php_str(&self.post_type)],
                    );
                    let extra = apply_filters(
                        ctx,
                        "wprs_capture_bulk_edit_custom_box",
                        php_str(""),
                        &[php_str(&col_name), php_str(&self.post_type)],
                    );
                    out.push_str(&php_string(&extra));
                } else {
                    do_action(
                        ctx,
                        "quick_edit_custom_box",
                        &[php_str(&col_name), php_str(&self.post_type), php_str("")],
                    );
                    let extra = apply_filters(
                        ctx,
                        "wprs_capture_quick_edit_custom_box",
                        php_str(""),
                        &[php_str(&col_name), php_str(&self.post_type), php_str("")],
                    );
                    out.push_str(&php_string(&extra));
                }
            }

            out.push_str("\n\t\t\t<div class=\"submit inline-edit-save\">\n\t\t\t\t");
            if !is_bulk {
                out.push_str("\t\t\t\t\t<input type=\"hidden\" id=\"_inline_edit\" name=\"_inline_edit\" value=\"NONCE\" />\t\t\t\t\t<button type=\"button\" class=\"button button-primary save\">Update</button>\n\t\t\t\t");
            } else {
                out.push_str("\t\t\t\t\t");
                out.push_str(&submit_button(
                    ctx,
                    "Update",
                    &php_str("primary"),
                    "bulk_edit",
                    false,
                    &Value::Null,
                ));
                out.push_str("\t\t\t\t");
            }

            out.push_str("\n\t\t\t\t<button type=\"button\" class=\"button cancel\">Cancel</button>\n\n\t\t\t\t");
            if !is_bulk {
                out.push_str("\t\t\t\t\t<span class=\"spinner\"></span>\n\t\t\t\t");
            }

            out.push_str(&format!(
                "\n\t\t\t\t<input type=\"hidden\" name=\"post_view\" value=\"{}\" />\n\t\t\t\t<input type=\"hidden\" name=\"screen\" value=\"{}\" />\n\t\t\t\t",
                esc_attr_str(ctx, m),
                esc_attr_str(ctx, &self.screen_id)
            ));
            if !is_bulk && !pto.supports.contains("author") {
                out.push_str(&format!(
                    "\t\t\t\t\t<input type=\"hidden\" name=\"post_author\" value=\"{}\" />\n\t\t\t\t",
                    env.current_user_id
                ));
            }
            out.push_str("\n\t\t\t\t<div class=\"notice notice-error notice-alt inline hidden\"><p class=\"error\"></p></div>\t\t\t</div>\n\t\t</div> <!-- end of .inline-edit-wrapper -->\n\n\t\t\t</td></tr>\n\n\t\t\t");
        }

        out.push_str("\t\t</tbody></table>\n\t\t</form>\n\t\t");
        out
    }
}

fn insert_or_update(list: &mut Vec<(i64, usize)>, id: i64, level: usize) {
    if let Some(entry) = list.iter_mut().find(|(k, _)| *k == id) {
        entry.1 = level;
    } else {
        list.push((id, level));
    }
}
