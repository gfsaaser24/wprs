//! Port of `wp-includes/deprecated.php` batch 1 (90 functions: `_admin_bar_bump_cb` through `parent_post_rel_link`).

use std::collections::BTreeMap;

use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::Value;

pub fn _admin_bar_bump_cb() -> &'static str {
    "<style media=\"screen\">\nhtml { margin-top: 32px !important; }\n@media screen and ( max-width: 782px ) {\n  html { margin-top: 46px !important; }\n}\n</style>"
}

pub fn _excerpt_render_inner_columns_blocks(columns: &[String], allowed_blocks: &[&str]) -> String {
    columns
        .iter()
        .filter(|b| allowed_blocks.iter().any(|a| b.contains(a)))
        .cloned()
        .collect::<Vec<_>>()
        .join("")
}

pub fn _filter_query_attachment_filenames(
    mut clauses: BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    clauses
        .entry("where".to_string())
        .or_default()
        .push_str(" OR wp_postmeta.meta_key = '_wp_attached_file'");
    clauses
}

pub fn _get_path_to_translation(domain: &str, lang_dir: &str) -> Option<String> {
    if domain.is_empty() {
        None
    } else {
        Some(format!("{lang_dir}/{domain}.mo"))
    }
}

pub fn _get_path_to_translation_from_lang_dir(domain: &str, lang_dir: &str) -> Option<String> {
    _get_path_to_translation(domain, lang_dir)
}

pub fn _inject_theme_attribute_in_block_template_content(
    content: &str,
    stylesheet: &str,
) -> String {
    if content.contains("<!-- wp:template-part ") && !content.contains("\"theme\":") {
        content.replacen(
            "<!-- wp:template-part {",
            &format!("<!-- wp:template-part {{\"theme\":\"{stylesheet}\","),
            1,
        )
    } else {
        content.to_string()
    }
}

pub fn _remove_theme_attribute_in_block_template_content(
    content: &str,
    stylesheet: &str,
) -> String {
    content.replace(&format!("\"theme\":\"{stylesheet}\","), "")
}

pub fn _resolve_home_block_template(templates: &[&str]) -> Option<String> {
    for cand in ["front-page", "home", "index"] {
        if templates.contains(&cand) {
            return Some(cand.to_string());
        }
    }
    None
}

pub fn _save_post_hook() {}

pub fn _sort_nav_menu_items(a_val: &str, b_val: &str) -> i32 {
    if a_val == b_val {
        return 0;
    }
    if let (Ok(ai), Ok(bi)) = (a_val.parse::<i64>(), b_val.parse::<i64>()) {
        return if ai < bi { -1 } else { 1 };
    }
    match a_val.cmp(b_val) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

pub fn _usort_terms_by_id(a_id: u64, b_id: u64) -> i32 {
    match a_id.cmp(&b_id) {
        std::cmp::Ordering::Greater => 1,
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
    }
}

pub fn _wp_register_meta_args_whitelist(
    args: BTreeMap<String, String>,
    allowed: &[&str],
) -> BTreeMap<String, String> {
    args.into_iter()
        .filter(|(k, _)| allowed.contains(&k.as_str()))
        .collect()
}

pub fn _wp_theme_json_webfonts_handler() {}

pub fn add_custom_background(supports: &mut Vec<String>) {
    if !supports.iter().any(|s| s == "custom-background") {
        supports.push("custom-background".to_string());
    }
}

pub fn add_custom_image_header(supports: &mut Vec<String>) {
    if !supports.iter().any(|s| s == "custom-header") {
        supports.push("custom-header".to_string());
    }
}

pub fn add_option_whitelist(
    allowed: &mut BTreeMap<String, Vec<String>>,
    group: &str,
    opts: &[&str],
) {
    let entry = allowed.entry(group.to_string()).or_default();
    for o in opts {
        if !entry.iter().any(|x| x == o) {
            entry.push((*o).to_string());
        }
    }
}

pub fn automatic_feed_links(supports: &mut Vec<String>, add: bool) {
    if add {
        if !supports.iter().any(|s| s == "automatic-feed-links") {
            supports.push("automatic-feed-links".to_string());
        }
    } else {
        supports.retain(|s| s != "automatic-feed-links");
    }
}

pub fn block_core_navigation_submenu_build_css_colors(
    bg: Option<&str>,
    text: Option<&str>,
) -> Vec<String> {
    let mut classes = Vec::new();
    if let Some(b) = bg {
        classes.push(format!("has-{b}-background-color"));
    }
    if let Some(t) = text {
        classes.push(format!("has-{t}-color"));
    }
    classes
}

pub fn clean_page_cache(cache: &mut BTreeMap<u64, String>, id: u64) {
    cache.remove(&id);
}

pub fn comments_rss(base_url: &str) -> String {
    format!("{base_url}/comments/feed/")
}

pub fn comments_rss_link(base_url: &str, link_text: &str) -> String {
    format!("<a href=\"{}\">{link_text}</a>", comments_rss(base_url))
}

pub fn create_user(username: &str, _password: &str, email: &str) -> Result<String, &'static str> {
    if username.is_empty() || email.is_empty() {
        Err("empty_user_login")
    } else {
        Ok(username.to_string())
    }
}

pub fn current_user_can_for_blog(_blog_id: u64, has_cap: bool) -> bool {
    has_cap
}

pub fn delete_usermeta(
    ctx: &mut impl HookContext,
    store: &mut BTreeMap<(u64, String), String>,
    user_id: u64,
    meta_key: &str,
) -> bool {
    do_action(ctx, "delete_usermeta", &[]);
    let removed = store.remove(&(user_id, meta_key.to_string())).is_some();
    if removed {
        do_action(ctx, "deleted_usermeta", &[]);
    }
    removed
}

pub fn dropdown_cats(cats: &[(u64, String)]) -> String {
    let mut out = String::from("<select name='cat' id='cat'>");
    for (id, name) in cats {
        out.push_str(&format!("<option value=\"{id}\">{name}</option>"));
    }
    out.push_str("</select>");
    out
}

pub fn force_ssl_login(state: &mut bool, force: Option<bool>) -> bool {
    let old = *state;
    if let Some(f) = force {
        *state = f;
    }
    old
}

pub fn gd_edit_image_support(mime_type: &str) -> bool {
    matches!(
        mime_type,
        "image/jpeg" | "image/png" | "image/gif" | "image/webp"
    )
}

pub fn get_all_category_ids(cats: &[(u64, u64, String)]) -> Vec<u64> {
    cats.iter().map(|(id, _, _)| *id).collect()
}

pub fn get_alloptions(opts: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    opts.clone()
}

pub fn get_archives(items: &[String]) -> String {
    items.iter().map(|i| format!("<li>{i}</li>")).collect()
}

pub fn get_attachment_icon_src(ctx: &mut impl HookContext, mime: &str) -> (String, u32, u32) {
    let icon_dir = apply_filters(
        ctx,
        "icon_dir",
        Value::String(b"/wp-includes/images/media".to_vec()),
        &[],
    );
    let dir = String::from_utf8_lossy(&icon_dir.to_string_bytes()).into_owned();
    let file = if mime.starts_with("audio/") {
        "audio.png"
    } else if mime.starts_with("video/") {
        "video.png"
    } else {
        "document.png"
    };
    (format!("{dir}/{file}"), 48, 64)
}

pub fn get_attachment_icon(ctx: &mut impl HookContext, id: u64, mime: &str) -> String {
    let (src, w, h) = get_attachment_icon_src(ctx, mime);
    let _ = apply_filters(ctx, "attachment_max_dims", Value::Int(w as i64), &[]);
    let html = format!("<img src=\"{src}\" width=\"{w}\" height=\"{h}\" alt=\"\" />");
    let v = apply_filters(
        ctx,
        "attachment_icon",
        Value::String(html.into_bytes()),
        &[Value::Int(id as i64)],
    );
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

pub fn get_attachment_inner_html(ctx: &mut impl HookContext, id: u64, mime: &str) -> String {
    let icon = get_attachment_icon(ctx, id, mime);
    let v = apply_filters(
        ctx,
        "attachment_innerHTML",
        Value::String(icon.into_bytes()),
        &[Value::Int(id as i64)],
    );
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

pub fn get_author_link(author_id: u64, nicename: &str, base_url: &str) -> String {
    let slug = if nicename.is_empty() {
        format!("{author_id}")
    } else {
        nicename.to_string()
    };
    format!("{base_url}/author/{slug}/")
}

pub fn get_author_name(display_name: &str) -> String {
    display_name.to_string()
}

pub fn get_author_rss_link(author_id: u64, nicename: &str, base_url: &str) -> String {
    format!("{}feed/", get_author_link(author_id, nicename, base_url))
}

pub fn get_boundary_post_rel_link(title: &str, permalink: &str, start: bool) -> String {
    let rel = if start { "start" } else { "end" };
    format!("<link rel='{rel}' title='{title}' href='{permalink}' />\n")
}

pub fn get_category_children(
    id: u64,
    before: &str,
    after: &str,
    cats: &[(u64, u64, String)],
    visited: &mut Vec<u64>,
) -> String {
    if id == 0 {
        return String::new();
    }
    let mut chain = String::new();
    for (cat_id, parent, _) in cats {
        if *cat_id == id {
            continue;
        }
        if *parent == id && !visited.contains(cat_id) {
            visited.push(*cat_id);
            chain.push_str(&format!("{before}{cat_id}{after}"));
            chain.push_str(&get_category_children(
                *cat_id, before, after, cats, visited,
            ));
        }
    }
    chain
}

pub fn get_category_rss_link(cat_slug: &str, base_url: &str) -> String {
    format!("{base_url}/category/{cat_slug}/feed/")
}

pub fn get_catname(cat_id: u64, cats: &[(u64, u64, String)]) -> String {
    cats.iter()
        .find(|(id, _, _)| *id == cat_id)
        .map(|(_, _, name)| name.clone())
        .unwrap_or_default()
}

pub fn get_commentdata(comment_id: u64, author: &str, content: &str) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    m.insert("comment_ID".to_string(), comment_id.to_string());
    m.insert("comment_author".to_string(), author.to_string());
    m.insert("comment_content".to_string(), content.to_string());
    m
}

pub fn get_comments_popup_template() -> String {
    String::new()
}

pub fn get_current_theme(theme_name: &str) -> String {
    theme_name.to_string()
}

pub fn get_index_rel_link(ctx: &mut impl HookContext, blogname: &str, home_url: &str) -> String {
    let link = format!("<link rel='index' title='{blogname}' href='{home_url}' />\n");
    let v = apply_filters(ctx, "index_rel_link", Value::String(link.into_bytes()), &[]);
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

pub fn get_link(bookmark_id: u64, links: &BTreeMap<u64, String>) -> Option<String> {
    links.get(&bookmark_id).cloned()
}

pub fn get_linkcatname(cat_id: u64, cats: &[(u64, u64, String)]) -> String {
    if cat_id == 0 {
        return String::new();
    }
    get_catname(cat_id, cats)
}

pub fn get_linkobjects(links: &[String], limit: Option<usize>) -> Vec<String> {
    match limit {
        Some(n) => links.iter().take(n).cloned().collect(),
        None => links.to_vec(),
    }
}

pub fn get_linkobjectsbyname(links: &[String], limit: Option<usize>) -> Vec<String> {
    get_linkobjects(links, limit)
}

pub fn get_linkrating(rating: i32) -> i32 {
    rating
}

pub fn get_links(links: &[String], before: &str, after: &str) -> String {
    links
        .iter()
        .map(|l| format!("{before}{l}{after}"))
        .collect()
}

pub fn get_links_list(links: &[String]) -> String {
    get_links(links, "<li>", "</li>")
}

pub fn get_links_withrating(links: &[String]) -> String {
    get_links(links, "", "<br />")
}

pub fn get_linksbyname(links: &[String], before: &str, after: &str) -> String {
    get_links(links, before, after)
}

pub fn get_linksbyname_withrating(links: &[String]) -> String {
    get_links(links, "", "<br />")
}

pub fn get_page_by_title<'a>(title: &str, pages: &'a [(u64, String)]) -> Option<&'a (u64, String)> {
    pages.iter().find(|(_, t)| t == title)
}

pub fn get_paged_template() -> String {
    String::new()
}

pub fn get_parent_post_rel_link(
    ctx: &mut impl HookContext,
    parent_title: &str,
    parent_permalink: &str,
) -> String {
    let link = format!("<link rel='up' title='{parent_title}' href='{parent_permalink}' />\n");
    let v = apply_filters(
        ctx,
        "parent_post_rel_link",
        Value::String(link.into_bytes()),
        &[],
    );
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

pub fn get_postdata(post_id: u64, title: &str, content: &str) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    m.insert("ID".to_string(), post_id.to_string());
    m.insert("Title".to_string(), title.to_string());
    m.insert("Content".to_string(), content.to_string());
    m
}

pub fn get_profile(profile: &BTreeMap<String, String>, field: &str) -> String {
    profile.get(field).cloned().unwrap_or_default()
}

pub fn get_shortcut_link(ctx: &mut impl HookContext) -> String {
    let v = apply_filters(ctx, "shortcut_link", Value::String(Vec::new()), &[]);
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

pub fn get_the_attachment_link(
    ctx: &mut impl HookContext,
    id: u64,
    url: &str,
    mime: &str,
) -> String {
    let inner = get_attachment_inner_html(ctx, id, mime);
    format!("<a href=\"{url}\">{inner}</a>")
}

pub fn get_the_author_id(id: u64) -> u64 {
    id
}
pub fn get_the_author_aim(v: &str) -> String {
    v.to_string()
}
pub fn get_the_author_description(v: &str) -> String {
    v.to_string()
}
pub fn get_the_author_email(v: &str) -> String {
    v.to_string()
}
pub fn get_the_author_firstname(v: &str) -> String {
    v.to_string()
}
pub fn get_the_author_icq(v: &str) -> String {
    v.to_string()
}
pub fn get_the_author_lastname(v: &str) -> String {
    v.to_string()
}
pub fn get_the_author_login(v: &str) -> String {
    v.to_string()
}
pub fn get_the_author_msn(v: &str) -> String {
    v.to_string()
}
pub fn get_the_author_nickname(v: &str) -> String {
    v.to_string()
}
pub fn get_the_author_url(v: &str) -> String {
    v.to_string()
}
pub fn get_the_author_yim(v: &str) -> String {
    v.to_string()
}

pub fn get_theme(themes: &BTreeMap<String, String>, name: &str) -> Option<String> {
    themes.get(name).cloned()
}

pub fn get_theme_data(
    ctx: &mut impl HookContext,
    name: &str,
    version: &str,
) -> BTreeMap<String, String> {
    let _ = apply_filters(ctx, "extra_theme_headers", Value::Null, &[]);
    let mut m = BTreeMap::new();
    m.insert("Name".to_string(), name.to_string());
    m.insert("Version".to_string(), version.to_string());
    m
}

pub fn get_themes(themes: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    themes.clone()
}

pub fn get_user_metavalues(
    store: &BTreeMap<(u64, String), String>,
    ids: &[u64],
) -> BTreeMap<u64, Vec<(String, String)>> {
    let mut out: BTreeMap<u64, Vec<(String, String)>> = BTreeMap::new();
    for &id in ids {
        let vals = store
            .iter()
            .filter(|((uid, _), _)| *uid == id)
            .map(|((_, k), v)| (k.clone(), v.clone()))
            .collect();
        out.insert(id, vals);
    }
    out
}

pub fn get_usermeta(
    store: &BTreeMap<(u64, String), String>,
    user_id: u64,
    meta_key: &str,
) -> Option<String> {
    store.get(&(user_id, meta_key.to_string())).cloned()
}

pub fn get_usernumposts(counts: &BTreeMap<u64, u64>, user_id: u64) -> u64 {
    counts.get(&user_id).copied().unwrap_or(0)
}

pub fn get_users_of_blog(users: &[u64]) -> Vec<u64> {
    users.to_vec()
}

pub fn image_resize(file: &str, max_w: u32, max_h: u32) -> String {
    let base = file.strip_suffix(".jpg").unwrap_or(file);
    format!("{base}-{max_w}x{max_h}.jpg")
}

pub fn index_rel_link(ctx: &mut impl HookContext, blogname: &str, home_url: &str) -> String {
    get_index_rel_link(ctx, blogname, home_url)
}

pub fn is_blog_user(is_member: bool) -> bool {
    is_member
}

pub fn is_taxonomy(taxonomies: &[&str], taxonomy: &str) -> bool {
    taxonomies.contains(&taxonomy)
}

pub fn is_term(terms: &[&str], term: &str) -> bool {
    terms.contains(&term)
}

pub fn link_pages(num_pages: usize) -> String {
    (1..=num_pages)
        .map(|i| format!("<span>{i}</span>"))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn list_authors(authors: &[&str]) -> String {
    authors.iter().map(|a| format!("<li>{a}</li>")).collect()
}

pub fn list_cats(cats: &[&str]) -> String {
    cats.iter().map(|c| format!("<li>{c}</li>")).collect()
}

pub fn next_post(title: &str, permalink: &str) -> String {
    format!("next post: <a href=\"{permalink}\">{title}</a>")
}

pub fn parent_post_rel_link(
    ctx: &mut impl HookContext,
    parent_title: &str,
    parent_permalink: &str,
) -> String {
    get_parent_post_rel_link(ctx, parent_title, parent_permalink)
}
