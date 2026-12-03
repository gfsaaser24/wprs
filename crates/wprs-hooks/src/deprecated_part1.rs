//! Port of Part 1 (first 72 unported functions + 2 hooks: `link_category`, `the_content_rss`)
//! of `wp-includes/deprecated.php`.

use crate::{HookContext, apply_filters, do_action};
use std::collections::BTreeMap;
use wprs_php::Value;

fn emit_deprecated<C: HookContext>(ctx: &mut C, function: &str, version: &str, replacement: &str) {
    do_action(
        ctx,
        "deprecated_function_run",
        &[
            Value::String(function.as_bytes().to_vec()),
            Value::String(replacement.as_bytes().to_vec()),
            Value::String(version.as_bytes().to_vec()),
        ],
    );
}

/// Minimal post snapshot for `get_postdata()`.
#[derive(Debug, Clone)]
pub struct PostSnapshot<'a> {
    pub id: i64,
    pub author: i64,
    pub date: &'a str,
    pub content: &'a str,
    pub excerpt: &'a str,
    pub title: &'a str,
    pub post_status: &'a str,
    pub comment_status: &'a str,
    pub ping_status: &'a str,
    pub post_password: &'a str,
    pub to_ping: &'a str,
    pub pinged: &'a str,
    pub post_type: &'a str,
    pub post_name: &'a str,
}

/// `deprecated.php::get_postdata( $postid )`
pub fn get_postdata<C: HookContext>(
    ctx: &mut C,
    post: &PostSnapshot<'_>,
) -> BTreeMap<&'static str, String> {
    emit_deprecated(ctx, "get_postdata", "1.5.1", "get_post()");
    let mut m = BTreeMap::new();
    m.insert("ID", post.id.to_string());
    m.insert("Author_ID", post.author.to_string());
    m.insert("Date", post.date.to_string());
    m.insert("Content", post.content.to_string());
    m.insert("Excerpt", post.excerpt.to_string());
    m.insert("Title", post.title.to_string());
    m.insert("post_status", post.post_status.to_string());
    m.insert("comment_status", post.comment_status.to_string());
    m.insert("ping_status", post.ping_status.to_string());
    m.insert("post_password", post.post_password.to_string());
    m.insert("to_ping", post.to_ping.to_string());
    m.insert("pinged", post.pinged.to_string());
    m.insert("post_type", post.post_type.to_string());
    m.insert("post_name", post.post_name.to_string());
    m
}

/// `deprecated.php::start_wp()`
pub fn start_wp<C: HookContext>(ctx: &mut C, index: &mut usize) {
    emit_deprecated(ctx, "start_wp", "1.5.0", "new WordPress Loop");
    *index += 1;
}

/// `deprecated.php::the_category_ID( $display = true )`
pub fn the_category_id<C: HookContext>(
    ctx: &mut C,
    first_cat_id: i64,
    display: bool,
) -> (i64, String) {
    emit_deprecated(ctx, "the_category_ID", "0.71", "get_the_category()");
    let out = if display {
        first_cat_id.to_string()
    } else {
        String::new()
    };
    (first_cat_id, out)
}

/// `deprecated.php::the_category_head( $before = '', $after = '' )`
///
/// Faithfully mirrors WP's `$currentcat = $categories[0]->category_id`
/// (which is `null` on `WP_Term`, so when `$previouscat` is unset/`None`,
/// `$currentcat != $previouscat` is false and nothing is echoed).
pub fn the_category_head<C: HookContext>(
    ctx: &mut C,
    cat_id: Option<i64>,
    cat_name: &str,
    previous_cat: &mut Option<i64>,
    before: &str,
    after: &str,
) -> String {
    emit_deprecated(ctx, "the_category_head", "0.71", "get_the_category_by_ID()");
    if cat_id != *previous_cat {
        *previous_cat = cat_id;
        format!("{before}{cat_name}{after}")
    } else {
        String::new()
    }
}

/// `deprecated.php::previous_post(...)`
pub fn previous_post<C: HookContext>(
    ctx: &mut C,
    adj_post: Option<(i64, &str, &str)>,
    format: &str,
    previous: &str,
    title: &str,
) -> String {
    emit_deprecated(ctx, "previous_post", "2.0.0", "previous_post_link()");
    format_adjacent_post_link(ctx, adj_post, format, previous, title)
}

/// `deprecated.php::next_post(...)`
pub fn next_post<C: HookContext>(
    ctx: &mut C,
    adj_post: Option<(i64, &str, &str)>,
    format: &str,
    next: &str,
    title: &str,
) -> String {
    emit_deprecated(ctx, "next_post", "2.0.0", "next_post_link()");
    format_adjacent_post_link(ctx, adj_post, format, next, title)
}

fn format_adjacent_post_link<C: HookContext>(
    ctx: &mut C,
    adj_post: Option<(i64, &str, &str)>,
    format: &str,
    prefix: &str,
    title_flag: &str,
) -> String {
    let Some((post_id, permalink, raw_title)) = adj_post else {
        return String::new();
    };
    let mut s = format!("<a href=\"{permalink}\">{prefix}");
    if title_flag == "yes" {
        let filtered = apply_filters(
            ctx,
            "the_title",
            Value::String(raw_title.as_bytes().to_vec()),
            &[Value::Int(post_id)],
        );
        s.push_str(&String::from_utf8_lossy(&filtered.to_string_bytes()));
    }
    s.push_str("</a>");
    format.replace('%', &s)
}

/// `deprecated.php::user_can_create_post( $user_id, $blog_id = 1, $category_id = 'None' )`
pub fn user_can_create_post<C: HookContext>(ctx: &mut C, user_level: i64) -> bool {
    emit_deprecated(ctx, "user_can_create_post", "2.0.0", "current_user_can()");
    user_level > 1
}

/// `deprecated.php::user_can_create_draft( $user_id, $blog_id = 1, $category_id = 'None' )`
pub fn user_can_create_draft<C: HookContext>(ctx: &mut C, user_level: i64) -> bool {
    emit_deprecated(ctx, "user_can_create_draft", "2.0.0", "current_user_can()");
    user_level >= 1
}

/// `deprecated.php::user_can_edit_post( $user_id, $post_id, $blog_id = 1 )`
pub fn user_can_edit_post<C: HookContext>(
    ctx: &mut C,
    user_id: i64,
    user_level: i64,
    post_author_id: i64,
    post_author_level: i64,
    post_status: &str,
) -> bool {
    emit_deprecated(ctx, "user_can_edit_post", "2.0.0", "current_user_can()");
    ((user_id == post_author_id) && !(post_status == "publish" && user_level < 2))
        || (user_level > post_author_level)
        || (user_level >= 10)
}

/// `deprecated.php::user_can_delete_post( $user_id, $post_id, $blog_id = 1 )`
pub fn user_can_delete_post<C: HookContext>(
    ctx: &mut C,
    user_id: i64,
    user_level: i64,
    post_author_id: i64,
    post_author_level: i64,
    post_status: &str,
) -> bool {
    emit_deprecated(ctx, "user_can_delete_post", "2.0.0", "current_user_can()");
    user_can_edit_post(
        ctx,
        user_id,
        user_level,
        post_author_id,
        post_author_level,
        post_status,
    )
}

/// `deprecated.php::user_can_set_post_date( $user_id, $blog_id = 1, $category_id = 'None' )`
pub fn user_can_set_post_date<C: HookContext>(ctx: &mut C, user_level: i64) -> bool {
    emit_deprecated(ctx, "user_can_set_post_date", "2.0.0", "current_user_can()");
    (user_level > 4) && user_can_create_post(ctx, user_level)
}

/// `deprecated.php::user_can_edit_post_date( $user_id, $post_id, $blog_id = 1 )`
pub fn user_can_edit_post_date<C: HookContext>(
    ctx: &mut C,
    user_id: i64,
    user_level: i64,
    post_author_id: i64,
    post_author_level: i64,
    post_status: &str,
) -> bool {
    emit_deprecated(
        ctx,
        "user_can_edit_post_date",
        "2.0.0",
        "current_user_can()",
    );
    (user_level > 4)
        && user_can_edit_post(
            ctx,
            user_id,
            user_level,
            post_author_id,
            post_author_level,
            post_status,
        )
}

/// `deprecated.php::user_can_edit_post_comments( $user_id, $post_id, $blog_id = 1 )`
pub fn user_can_edit_post_comments<C: HookContext>(
    ctx: &mut C,
    user_id: i64,
    user_level: i64,
    post_author_id: i64,
    post_author_level: i64,
    post_status: &str,
) -> bool {
    emit_deprecated(
        ctx,
        "user_can_edit_post_comments",
        "2.0.0",
        "current_user_can()",
    );
    user_can_edit_post(
        ctx,
        user_id,
        user_level,
        post_author_id,
        post_author_level,
        post_status,
    )
}

/// `deprecated.php::user_can_delete_post_comments( $user_id, $post_id, $blog_id = 1 )`
pub fn user_can_delete_post_comments<C: HookContext>(
    ctx: &mut C,
    user_id: i64,
    user_level: i64,
    post_author_id: i64,
    post_author_level: i64,
    post_status: &str,
) -> bool {
    emit_deprecated(
        ctx,
        "user_can_delete_post_comments",
        "2.0.0",
        "current_user_can()",
    );
    user_can_edit_post_comments(
        ctx,
        user_id,
        user_level,
        post_author_id,
        post_author_level,
        post_status,
    )
}

/// `deprecated.php::user_can_edit_user( $user_id, $other_user )`
pub fn user_can_edit_user<C: HookContext>(
    ctx: &mut C,
    user_id: i64,
    user_level: i64,
    other_id: i64,
    other_level: i64,
) -> bool {
    emit_deprecated(ctx, "user_can_edit_user", "2.0.0", "current_user_can()");
    user_level > other_level || user_level > 8 || user_id == other_id
}

/// `deprecated.php::get_linksbyname(...)`
pub fn get_linksbyname<C: HookContext>(ctx: &mut C) -> String {
    emit_deprecated(ctx, "get_linksbyname", "2.1.0", "get_bookmarks()");
    get_links(ctx)
}

/// `deprecated.php::wp_get_linksbyname(...)`
pub fn wp_get_linksbyname<C: HookContext>(ctx: &mut C) -> String {
    emit_deprecated(ctx, "wp_get_linksbyname", "2.1.0", "wp_list_bookmarks()");
    String::new()
}

/// `deprecated.php::get_linkobjectsbyname(...)`
pub fn get_linkobjectsbyname<C: HookContext>(ctx: &mut C) -> Vec<String> {
    emit_deprecated(ctx, "get_linkobjectsbyname", "2.1.0", "get_bookmarks()");
    get_linkobjects(ctx)
}

/// `deprecated.php::get_linkobjects(...)`
pub fn get_linkobjects<C: HookContext>(ctx: &mut C) -> Vec<String> {
    emit_deprecated(ctx, "get_linkobjects", "2.1.0", "get_bookmarks()");
    Vec::new()
}

/// `deprecated.php::get_linksbyname_withrating(...)`
pub fn get_linksbyname_withrating<C: HookContext>(ctx: &mut C) -> String {
    emit_deprecated(
        ctx,
        "get_linksbyname_withrating",
        "2.1.0",
        "get_bookmarks()",
    );
    get_linksbyname(ctx)
}

/// `deprecated.php::get_links_withrating(...)`
pub fn get_links_withrating<C: HookContext>(ctx: &mut C) -> String {
    emit_deprecated(ctx, "get_links_withrating", "2.1.0", "get_bookmarks()");
    get_links(ctx)
}

/// `deprecated.php::wp_get_links(...)`
pub fn wp_get_links<C: HookContext>(ctx: &mut C) -> String {
    emit_deprecated(ctx, "wp_get_links", "2.1.0", "wp_list_bookmarks()");
    String::new()
}

/// `deprecated.php::get_links(...)`
pub fn get_links<C: HookContext>(ctx: &mut C) -> String {
    emit_deprecated(ctx, "get_links", "2.1.0", "get_bookmarks()");
    String::new()
}

/// `deprecated.php::get_links_list( $order = 'name' )` — also dispatches `link_category` filter.
pub fn get_links_list<C: HookContext>(ctx: &mut C, link_cats: &[(i64, &str)]) -> String {
    emit_deprecated(ctx, "get_links_list", "2.1.0", "wp_list_bookmarks()");
    let mut out = String::new();
    for &(term_id, name) in link_cats {
        let filtered = apply_filters(
            ctx,
            "link_category",
            Value::String(name.as_bytes().to_vec()),
            &[],
        );
        let cname = String::from_utf8_lossy(&filtered.to_string_bytes()).into_owned();
        out.push_str(&format!(
            "  <li id=\"linkcat-{term_id}\" class=\"linkcat\"><h2>{cname}</h2>\n\t<ul>\n"
        ));
        out.push_str(&get_links(ctx));
        out.push_str("\n\t</ul>\n</li>\n");
    }
    out
}

/// `deprecated.php::get_linkrating( $link )`
pub fn get_linkrating<C: HookContext>(ctx: &mut C, rating: i64) -> i64 {
    emit_deprecated(ctx, "get_linkrating", "2.1.0", "sanitize_bookmark_field()");
    rating
}

/// `deprecated.php::get_linkcatname( $id = 0 )`
pub fn get_linkcatname<C: HookContext>(ctx: &mut C, id: i64, cat_name: Option<&str>) -> String {
    emit_deprecated(ctx, "get_linkcatname", "2.1.0", "get_category()");
    if id == 0 {
        return String::new();
    }
    cat_name.unwrap_or("").to_string()
}

/// `deprecated.php::list_cats(...)`
pub fn list_cats<C: HookContext>(ctx: &mut C, delegated: &str) -> String {
    emit_deprecated(ctx, "list_cats", "2.1.0", "wp_list_categories()");
    wp_list_cats(ctx, delegated)
}

/// `deprecated.php::wp_list_cats( $args = '' )`
pub fn wp_list_cats<C: HookContext>(ctx: &mut C, delegated: &str) -> String {
    emit_deprecated(ctx, "wp_list_cats", "2.1.0", "wp_list_categories()");
    delegated.to_string()
}

/// `deprecated.php::dropdown_cats(...)`
pub fn dropdown_cats<C: HookContext>(ctx: &mut C, delegated: &str) -> String {
    emit_deprecated(ctx, "dropdown_cats", "2.1.0", "wp_dropdown_categories()");
    delegated.to_string()
}

/// `deprecated.php::list_authors(...)`
pub fn list_authors<C: HookContext>(ctx: &mut C, delegated: &str) -> String {
    emit_deprecated(ctx, "list_authors", "2.1.0", "wp_list_authors()");
    delegated.to_string()
}

/// `deprecated.php::wp_get_post_cats( $blogid = '1', $post_id = 0 )`
pub fn wp_get_post_cats<C: HookContext>(ctx: &mut C, cat_ids: &[i64]) -> Vec<i64> {
    emit_deprecated(ctx, "wp_get_post_cats", "2.1.0", "wp_get_post_categories()");
    cat_ids.to_vec()
}

/// `deprecated.php::wp_set_post_cats( $blogid = '1', $post_id = 0, $post_categories = array() )`
pub fn wp_set_post_cats<C: HookContext>(ctx: &mut C, post_id: i64) -> bool {
    emit_deprecated(ctx, "wp_set_post_cats", "2.1.0", "wp_set_post_categories()");
    post_id > 0
}

/// `deprecated.php::get_archives(...)`
pub fn get_archives<C: HookContext>(ctx: &mut C, delegated: &str) -> String {
    emit_deprecated(ctx, "get_archives", "2.1.0", "wp_get_archives()");
    delegated.to_string()
}

/// `deprecated.php::get_author_link( $display, $author_id, $author_nicename = '' )`
pub fn get_author_link<C: HookContext>(
    ctx: &mut C,
    display: bool,
    author_url: &str,
) -> (String, String) {
    emit_deprecated(ctx, "get_author_link", "2.1.0", "get_author_posts_url()");
    let echoed = if display {
        author_url.to_string()
    } else {
        String::new()
    };
    (author_url.to_string(), echoed)
}

/// `deprecated.php::link_pages(...)`
pub fn link_pages<C: HookContext>(ctx: &mut C, delegated: &str) -> String {
    emit_deprecated(ctx, "link_pages", "2.1.0", "wp_link_pages()");
    delegated.to_string()
}

/// `deprecated.php::permalink_link()`
pub fn permalink_link<C: HookContext>(ctx: &mut C, permalink: &str) -> String {
    emit_deprecated(ctx, "permalink_link", "1.2.0", "the_permalink()");
    permalink.to_string()
}

/// `deprecated.php::permalink_single_rss( $deprecated = '' )`
pub fn permalink_single_rss<C: HookContext>(ctx: &mut C, permalink_rss: &str) -> String {
    emit_deprecated(ctx, "permalink_single_rss", "2.3.0", "the_permalink_rss()");
    permalink_rss.to_string()
}

/// `deprecated.php::comments_rss_link( $link_text = 'Comments RSS' )`
pub fn comments_rss_link<C: HookContext>(ctx: &mut C, link_html: &str) -> String {
    emit_deprecated(
        ctx,
        "comments_rss_link",
        "2.5.0",
        "post_comments_feed_link()",
    );
    link_html.to_string()
}

/// `deprecated.php::get_category_rss_link( $display = false, $cat_id = 1 )`
pub fn get_category_rss_link<C: HookContext>(
    ctx: &mut C,
    display: bool,
    feed_link: &str,
) -> (String, String) {
    emit_deprecated(
        ctx,
        "get_category_rss_link",
        "2.5.0",
        "get_category_feed_link()",
    );
    let echoed = if display {
        feed_link.to_string()
    } else {
        String::new()
    };
    (feed_link.to_string(), echoed)
}

/// `deprecated.php::get_author_rss_link( $display = false, $author_id = 1 )`
pub fn get_author_rss_link<C: HookContext>(
    ctx: &mut C,
    display: bool,
    feed_link: &str,
) -> (String, String) {
    emit_deprecated(
        ctx,
        "get_author_rss_link",
        "2.5.0",
        "get_author_feed_link()",
    );
    let echoed = if display {
        feed_link.to_string()
    } else {
        String::new()
    };
    (feed_link.to_string(), echoed)
}

/// `deprecated.php::comments_rss()`
pub fn comments_rss<C: HookContext>(ctx: &mut C, feed_link: &str) -> String {
    emit_deprecated(
        ctx,
        "comments_rss",
        "2.2.0",
        "get_post_comments_feed_link()",
    );
    feed_link.to_string()
}

/// `deprecated.php::create_user( $username, $password, $email )`
pub fn create_user<C: HookContext>(
    ctx: &mut C,
    username_exists: bool,
) -> Result<i64, &'static str> {
    emit_deprecated(ctx, "create_user", "2.0.0", "wp_create_user()");
    if username_exists {
        Err("existing_user_login")
    } else {
        Ok(1)
    }
}

/// `deprecated.php::get_commentdata( $comment_id, $no_cache = 0, $include_unapproved = false )`
pub fn get_commentdata<C: HookContext>(ctx: &mut C, comment_id: Option<i64>) -> Option<i64> {
    emit_deprecated(ctx, "get_commentdata", "2.7.0", "get_comment()");
    comment_id
}

/// `deprecated.php::get_catname( $cat_id )`
pub fn get_catname<C: HookContext>(ctx: &mut C, name: &str) -> String {
    emit_deprecated(ctx, "get_catname", "2.8.0", "get_cat_name()");
    name.to_string()
}

/// `deprecated.php::get_category_children( $id, $before = '/', $after = '', $visited = array() )`
pub fn get_category_children<C: HookContext>(
    ctx: &mut C,
    id: i64,
    cats: &[(i64, i64)],
    before: &str,
    after: &str,
) -> String {
    emit_deprecated(ctx, "get_category_children", "2.8.0", "get_term_children()");
    if id == 0 {
        return String::new();
    }
    let mut visited = Vec::new();
    collect_cat_children(ctx, id, cats, before, after, &mut visited)
}

fn collect_cat_children<C: HookContext>(
    ctx: &mut C,
    id: i64,
    cats: &[(i64, i64)],
    before: &str,
    after: &str,
    visited: &mut Vec<i64>,
) -> String {
    let _ = get_all_category_ids(ctx, &cats.iter().map(|(cid, _)| *cid).collect::<Vec<_>>());
    let mut chain = String::new();
    for &(cid, parent) in cats {
        if cid == id {
            continue;
        }
        if parent == id && !visited.contains(&cid) {
            visited.push(cid);
            chain.push_str(&format!("{before}{cid}{after}"));
            chain.push_str(&collect_cat_children(
                ctx, cid, cats, before, after, visited,
            ));
        }
    }
    chain
}

/// `deprecated.php::get_all_category_ids()`
pub fn get_all_category_ids<C: HookContext>(ctx: &mut C, ids: &[i64]) -> Vec<i64> {
    emit_deprecated(ctx, "get_all_category_ids", "4.0.0", "get_terms()");
    ids.to_vec()
}

macro_rules! author_meta_pair {
    ($get_fn:ident, $the_fn:ident, $get_wp:literal, $the_wp:literal, $field:literal) => {
        pub fn $get_fn<C: HookContext>(ctx: &mut C, value: &str) -> String {
            emit_deprecated(
                ctx,
                $get_wp,
                "2.8.0",
                concat!("get_the_author_meta('", $field, "')"),
            );
            value.to_string()
        }
        pub fn $the_fn<C: HookContext>(ctx: &mut C, value: &str) -> String {
            emit_deprecated(
                ctx,
                $the_wp,
                "2.8.0",
                concat!("the_author_meta('", $field, "')"),
            );
            value.to_string()
        }
    };
}

author_meta_pair!(
    get_the_author_description,
    the_author_description,
    "get_the_author_description",
    "the_author_description",
    "description"
);
author_meta_pair!(
    get_the_author_login,
    the_author_login,
    "get_the_author_login",
    "the_author_login",
    "login"
);
author_meta_pair!(
    get_the_author_firstname,
    the_author_firstname,
    "get_the_author_firstname",
    "the_author_firstname",
    "first_name"
);
author_meta_pair!(
    get_the_author_lastname,
    the_author_lastname,
    "get_the_author_lastname",
    "the_author_lastname",
    "last_name"
);
author_meta_pair!(
    get_the_author_nickname,
    the_author_nickname,
    "get_the_author_nickname",
    "the_author_nickname",
    "nickname"
);
author_meta_pair!(
    get_the_author_email,
    the_author_email,
    "get_the_author_email",
    "the_author_email",
    "email"
);
author_meta_pair!(
    get_the_author_icq,
    the_author_icq,
    "get_the_author_icq",
    "the_author_icq",
    "icq"
);
author_meta_pair!(
    get_the_author_yim,
    the_author_yim,
    "get_the_author_yim",
    "the_author_yim",
    "yim"
);
author_meta_pair!(
    get_the_author_msn,
    the_author_msn,
    "get_the_author_msn",
    "the_author_msn",
    "msn"
);
author_meta_pair!(
    get_the_author_aim,
    the_author_aim,
    "get_the_author_aim",
    "the_author_aim",
    "aim"
);
author_meta_pair!(
    get_the_author_url,
    the_author_url,
    "get_the_author_url",
    "the_author_url",
    "url"
);
author_meta_pair!(
    get_the_author_id,
    the_author_id,
    "get_the_author_ID",
    "the_author_ID",
    "ID"
);

/// `deprecated.php::get_author_name( $auth_id = false )`
pub fn get_author_name<C: HookContext>(ctx: &mut C, display_name: &str) -> String {
    emit_deprecated(
        ctx,
        "get_author_name",
        "2.8.0",
        "get_the_author_meta('display_name')",
    );
    display_name.to_string()
}

/// `deprecated.php::the_content_rss(...)` — dispatches `the_content_rss` filter.
pub fn the_content_rss<C: HookContext>(
    ctx: &mut C,
    raw_content: &str,
    cut: usize,
    mut encode_html: i64,
) -> String {
    emit_deprecated(ctx, "the_content_rss", "2.9.0", "the_content_feed()");
    let filtered = apply_filters(
        ctx,
        "the_content_rss",
        Value::String(raw_content.as_bytes().to_vec()),
        &[],
    );
    let mut content = String::from_utf8_lossy(&filtered.to_string_bytes()).into_owned();
    if cut > 0 && encode_html == 0 {
        encode_html = 2;
    }
    let effective_cut = if encode_html == 1 {
        content = content
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&#039;");
        0
    } else if encode_html == 2 || encode_html == 0 {
        content = strip_tags_basic(&content);
        cut
    } else {
        cut
    };
    if effective_cut > 0 {
        let words: Vec<&str> = content.split(' ').collect();
        let (k, dots) = if words.len() > effective_cut {
            (effective_cut, true)
        } else {
            (words.len(), false)
        };
        let mut excerpt = String::new();
        for w in &words[..k] {
            excerpt.push_str(w);
            excerpt.push(' ');
        }
        if dots {
            excerpt.push_str("...");
        }
        content = excerpt;
    }
    content.replace("]]>", "]]&gt;")
}

fn strip_tags_basic(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}
