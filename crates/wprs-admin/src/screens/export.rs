//! wp-admin/export.php and wp-admin/includes/export.php::export_wp(): the
//! export form and the WXR 1.2 download. Structured meta values, stored as
//! JSON (SPEC §5.3), are written PHP-serialized as WordPress writes them
//! (SPEC §6.19). Queries are WordPress's own SQL, so rows come back in the
//! order MySQL gives WordPress.
use super::options::Request;
use super::page::{self, Admin, esc_attr, esc_html, lossy, option_bytes};
use super::routes::Screen;
use super::{Result, require_unhooked, unsupported};
use crate::Ctx;
use wprs_feeds::Response;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::{QueryContext as _, Row};

/// get_post_types( array( 'can_export' => true ) ), in registration order.
const EXPORT_TYPES: [&str; 12] = [
    "post",
    "page",
    "attachment",
    "nav_menu_item",
    "custom_css",
    "wp_block",
    "wp_template",
    "wp_template_part",
    "wp_global_styles",
    "wp_navigation",
    "wp_font_family",
    "wp_font_face",
];

/// Registered post types that cannot be exported.
const OTHER_TYPES: [&str; 6] = [
    "revision",
    "customize_changeset",
    "oembed_cache",
    "user_request",
    "wp_font_face_unused",
    "wp_navigation_unused",
];

/// get_object_taxonomies( $post_type ) for the exported types.
fn object_taxonomies(post_type: &[u8]) -> &'static [&'static str] {
    match post_type {
        b"post" => &["category", "post_tag", "post_format"],
        b"nav_menu_item" => &["nav_menu"],
        b"wp_block" => &["wp_pattern_category"],
        b"wp_template" | b"wp_global_styles" => &["wp_theme"],
        b"wp_template_part" => &["wp_theme", "wp_template_part_area"],
        _ => &[],
    }
}

/// get_post_format_strings().
fn post_format_name(slug: &[u8]) -> Option<&'static str> {
    Some(match slug.strip_prefix(b"post-format-")? {
        b"aside" => "Aside",
        b"chat" => "Chat",
        b"gallery" => "Gallery",
        b"link" => "Link",
        b"image" => "Image",
        b"quote" => "Quote",
        b"status" => "Status",
        b"video" => "Video",
        b"audio" => "Audio",
        _ => return None,
    })
}

fn field(row: &Row, name: &str) -> Vec<u8> {
    wprs_feeds::content::field(row, name)
}

fn int(bytes: &[u8]) -> i64 {
    Value::String(bytes.to_vec()).to_int()
}

fn rows(ctx: &mut Ctx, sql: &str) -> Result<Vec<Row>> {
    ctx.query_rows(sql).map_err(|e| e.to_string())
}

fn column(ctx: &mut Ctx, sql: &str) -> Result<Vec<Vec<u8>>> {
    ctx.query_column(sql).map_err(|e| e.to_string())
}

fn quote(value: &[u8]) -> String {
    format!("'{}'", lossy(&wprs_db::esc_sql(value)))
}

/// wxr_cdata(): invalid UTF-8 is re-encoded from ISO-8859-1.
fn cdata(value: &[u8]) -> Vec<u8> {
    let value = match std::str::from_utf8(value) {
        Ok(_) => value.to_vec(),
        Err(_) => value
            .iter()
            .map(|b| *b as char)
            .collect::<String>()
            .into_bytes(),
    };
    let mut out = b"<![CDATA[".to_vec();
    out.extend(wprs_formatting::query_arg::replace_all(
        &value,
        b"]]>",
        b"]]]]><![CDATA[>",
    ));
    out.extend(b"]]>");
    out
}

/// The database text of a meta value as PHP stores it: structured values
/// (JSON here) PHP-serialized, JSON-quoted strings as the original string,
/// SQL NULL as ''.
fn php_meta_text(raw: Option<&Vec<u8>>) -> Result<Vec<u8>> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    match wprs_php::decode_stored(raw) {
        Value::String(s) => Ok(s),
        value @ (Value::Array(_) | Value::Object { .. }) => {
            wprs_php::php_serialize(&value).map_err(|e| e.to_string())
        }
        _ => Ok(raw.clone()),
    }
}

fn raw(row: &Row, name: &str) -> Option<Vec<u8>> {
    row.iter()
        .find(|(column, _)| column == name)
        .and_then(|(_, value)| value.clone())
}

/// The export arguments export.php builds from $_GET.
#[derive(Default)]
struct Args {
    content: Vec<u8>,
    author: Option<i64>,
    category: Option<i64>,
    start_date: Option<Vec<u8>>,
    end_date: Option<Vec<u8>>,
    status: Option<Vec<u8>>,
}

fn args(request: &Request) -> Result<Args> {
    let get = |name: &str| -> Result<Option<Vec<u8>>> {
        match request.get_value_slashed(name) {
            None => Ok(None),
            Some(Value::String(s)) => Ok(Some(super::options::unslash(&s))),
            Some(_) => unsupported(&format!("array {name} export arguments")),
        }
    };
    // `$_GET[ $name ]` truthiness; a missing argument only warns in PHP.
    let set = |v: &Option<Vec<u8>>| v.as_ref().is_some_and(|v| !v.is_empty() && v != b"0");
    let mut args = Args::default();
    let content = get("content")?;
    // export.php reads every filter field of the chosen content; a missing
    // one is a PHP warning printed into the response.
    let required: &[&str] = match content.as_deref() {
        Some(b"posts") => &[
            "cat",
            "post_author",
            "post_start_date",
            "post_end_date",
            "post_status",
        ],
        Some(b"pages") => &[
            "page_author",
            "page_start_date",
            "page_end_date",
            "page_status",
        ],
        Some(b"attachment") => &["attachment_start_date", "attachment_end_date"],
        _ => &[],
    };
    for name in required {
        if get(name)?.is_none() {
            return unsupported("export requests missing their filter fields");
        }
    }
    match content.as_deref() {
        None | Some(b"all") => args.content = b"all".to_vec(),
        Some(b"posts") | Some(b"pages") => {
            let posts = content.as_deref() == Some(b"posts");
            let prefix = if posts { "post" } else { "page" };
            args.content = if posts {
                b"post".to_vec()
            } else {
                b"page".to_vec()
            };
            if posts {
                let cat = get("cat")?;
                if set(&cat) {
                    args.category = Some(int(&cat.unwrap_or_default()));
                }
            }
            let author = get(&format!("{prefix}_author"))?;
            if set(&author) {
                args.author = Some(int(&author.unwrap_or_default()));
            }
            let start = get(&format!("{prefix}_start_date"))?;
            let end = get(&format!("{prefix}_end_date"))?;
            if set(&start) || set(&end) {
                args.start_date = start;
                args.end_date = end;
            }
            let status = get(&format!("{prefix}_status"))?;
            if set(&status) {
                args.status = status;
            }
        }
        Some(b"attachment") => {
            args.content = b"attachment".to_vec();
            let start = get("attachment_start_date")?;
            let end = get("attachment_end_date")?;
            if set(&start) || set(&end) {
                args.start_date = start;
                args.end_date = end;
            }
        }
        Some(other) => args.content = other.to_vec(),
    }
    Ok(args)
}

/// gmdate( 'Y-m-d', strtotime( $date ) ) (with '+1 month' for the end date)
/// for the YYYY-MM values the form sends; '0' and '' are not dates.
fn month_date(value: &[u8], next_month: bool) -> Result<Option<String>> {
    if value.is_empty() || value == b"0" {
        return Ok(None);
    }
    let text = lossy(value);
    let parts: Vec<&str> = text.split('-').collect();
    let [year, month] = parts.as_slice() else {
        return unsupported("export dates other than YYYY-MM");
    };
    let (Ok(mut year), Ok(mut month)) = (year.parse::<i32>(), month.parse::<u32>()) else {
        return unsupported("export dates other than YYYY-MM");
    };
    if year.to_string().len() != 4 || !(1..=12).contains(&month) || parts[1].len() != 2 {
        return unsupported("export dates other than YYYY-MM");
    }
    if next_month {
        month += 1;
        if month == 13 {
            month = 1;
            year += 1;
        }
    }
    Ok(Some(format!("{year:04}-{month:02}-01")))
}

/// export_wp( $args ): the WXR document.
fn export_wp(ctx: &mut Ctx, args: &Args) -> Result<Vec<u8>> {
    for hook in [
        "export_wp",
        "export_wp_filename",
        "the_title_export",
        "the_content_export",
        "the_excerpt_export",
        "wxr_export_skip_postmeta",
        "wxr_export_skip_commentmeta",
        "wxr_export_skip_termmeta",
        "rss2_head",
        "get_the_author_user_login",
        "get_post_time",
        "get_terms",
        "get_term",
        "get_object_terms",
        "wp_get_object_terms",
        "get_categories",
        "get_tags",
        "list_terms_exclusions",
        "terms_clauses",
        "get_comment",
        "the_permalink_rss",
        "post_link",
        "page_link",
        "attachment_link",
        "post_type_link",
        "pre_post_link",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let p = ctx.table_prefix();
    let posts = format!("{p}posts");
    let content: &[u8] =
        if args.content != b"all" && OTHER_TYPES.iter().any(|t| t.as_bytes() == args.content) {
            // wp-admin/includes/export.php: a registered type with can_export = false
            // falls back to 'post' before applying status/category/author/date filters.
            b"post"
        } else {
            args.content.as_slice()
        };
    let mut where_ = if content != b"all" && EXPORT_TYPES.iter().any(|t| t.as_bytes() == content) {
        format!("{posts}.post_type = {}", quote(content))
    } else {
        let types: Vec<String> = EXPORT_TYPES.iter().map(|t| format!("'{t}'")).collect();
        format!("{posts}.post_type IN ({})", types.join(","))
    };
    let content_is = |name: &str| content == name.as_bytes();
    match &args.status {
        Some(status) if content_is("post") || content_is("page") => {
            where_.push_str(&format!(" AND {posts}.post_status = {}", quote(status)));
        }
        _ => where_.push_str(&format!(" AND {posts}.post_status != 'auto-draft'")),
    }
    let mut join = String::new();
    let mut category = None;
    if let Some(cat) = args.category
        && content_is("post")
    {
        // term_exists( $cat, 'category' ).
        let found = rows(
            ctx,
            &format!(
                "SELECT tt.term_id, tt.term_taxonomy_id FROM {p}terms AS t INNER JOIN {p}term_taxonomy as tt ON tt.term_id = t.term_id WHERE t.term_id = {cat} AND tt.taxonomy = 'category' ORDER BY t.term_id ASC LIMIT 1"
            ),
        )?;
        if let Some(term) = found.first() {
            join = format!(
                "INNER JOIN {p}term_relationships ON ({posts}.ID = {p}term_relationships.object_id)"
            );
            where_.push_str(&format!(
                " AND {p}term_relationships.term_taxonomy_id = {}",
                int(&field(term, "term_taxonomy_id"))
            ));
            category = Some(int(&field(term, "term_id")));
        }
    }
    if content_is("post") || content_is("page") || content_is("attachment") {
        if let Some(author) = args.author {
            where_.push_str(&format!(" AND {posts}.post_author = {author}"));
        }
        if let Some(start) = args.start_date.as_deref()
            && let Some(date) = month_date(start, false)?
        {
            where_.push_str(&format!(" AND {posts}.post_date >= '{date}'"));
        }
        if let Some(end) = args.end_date.as_deref()
            && let Some(date) = month_date(end, true)?
        {
            where_.push_str(&format!(" AND {posts}.post_date < '{date}'"));
        }
    }
    let mut post_ids: Vec<i64> = column(
        ctx,
        &format!("SELECT ID FROM {posts} {join} WHERE {where_}"),
    )?
    .iter()
    .map(|id| int(id))
    .collect();
    if !content_is("all") && !content_is("attachment") {
        let mut additional = Vec::new();
        for chunk in post_ids.chunks(20) {
            let ids: Vec<String> = chunk.iter().map(|id| id.abs().to_string()).collect();
            let ids = ids.join(",");
            for id in column(
                ctx,
                &format!(
                    "\n\t\t\t\tSELECT ID\n\t\t\t\tFROM {posts}\n\t\t\t\tWHERE post_parent IN ({ids}) AND post_type = 'attachment'\n\t\t\t\t\t"
                ),
            )? {
                additional.push(int(&id));
            }
            for id in column(
                ctx,
                &format!(
                    "\n\t\t\t\tSELECT meta_value\n\t\t\t\tFROM {p}postmeta\n\t\t\t\tWHERE {p}postmeta.post_id IN ({ids})\n\t\t\t\tAND {p}postmeta.meta_key = '_thumbnail_id'\n\t\t\t\t\t"
                ),
            )? {
                let id = int(&id).abs();
                if id != 0 {
                    additional.push(id);
                }
            }
        }
        let mut merged: Vec<i64> = Vec::new();
        for id in post_ids.iter().chain(additional.iter()) {
            let id = id.abs();
            if !merged.contains(&id) {
                merged.push(id);
            }
        }
        post_ids = merged;
    }
    // Terms: one category, or every term when exporting all content.
    let term_sql = |where_clause: &str| {
        format!(
            "SELECT t.*, tt.* FROM {p}terms AS t INNER JOIN {p}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE {where_clause} ORDER BY t.name ASC"
        )
    };
    let shared = column(
        ctx,
        &format!(
            "SELECT term_id FROM {p}term_taxonomy GROUP BY term_id HAVING COUNT(*) > 1 LIMIT 1"
        ),
    )?;
    let mut cats: Vec<Row> = Vec::new();
    let mut tags: Vec<Row> = Vec::new();
    let mut terms: Vec<Row> = Vec::new();
    if let Some(cat) = category {
        // get_term( $term_id, 'category' ) names its taxonomy.
        cats = rows(
            ctx,
            &term_sql(&format!("tt.taxonomy = 'category' AND t.term_id = {cat}")),
        )?;
    } else if content_is("all") {
        if !shared.is_empty() {
            return unsupported("WXR exports with shared term IDs");
        }
        cats = parents_first(rows(ctx, &term_sql("tt.taxonomy IN ('category')"))?)?;
        tags = rows(ctx, &term_sql("tt.taxonomy IN ('post_tag')"))?;
        // get_terms() for the (no) custom taxonomies: every term.
        terms = parents_first(rows(ctx, &term_sql("1=1"))?)?;
    }
    let mut out = Vec::new();
    let charset = option_bytes(ctx, "blog_charset")?;
    out.extend(b"<?xml version=\"1.0\" encoding=\"");
    out.extend(&charset);
    out.extend(b"\" ?>\n");
    out.extend(HEADER_COMMENTS.as_bytes());
    out.push(b'\t');
    // the_generator( 'export' ).
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    let utc = chrono::DateTime::from_timestamp(now, 0).ok_or("timestamp out of range")?;
    let version = wprs_feeds::rss2::get_bloginfo_rss(ctx, "version").map_err(|e| e.to_string())?;
    let version = esc_attr(ctx, &version)?;
    require_unhooked(ctx, "get_the_generator_export")?;
    require_unhooked(ctx, "the_generator")?;
    out.extend(
        format!(
            "<!-- generator=\"WordPress/{version}\" created=\"{}\" -->\n",
            utc.format("%Y-%m-%d %H:%M")
        )
        .into_bytes(),
    );
    out.extend(b"<rss version=\"2.0\"\n\txmlns:excerpt=\"http://wordpress.org/export/1.2/excerpt/\"\n\txmlns:content=\"http://purl.org/rss/1.0/modules/content/\"\n\txmlns:wfw=\"http://wellformedweb.org/CommentAPI/\"\n\txmlns:dc=\"http://purl.org/dc/elements/1.1/\"\n\txmlns:wp=\"http://wordpress.org/export/1.2/\"\n>\n\n<channel>\n\t<title>");
    let bloginfo = |ctx: &mut Ctx, show: &str| -> Result<Vec<u8>> {
        wprs_feeds::rss2::get_bloginfo_rss(ctx, show).map_err(|e| e.to_string())
    };
    out.extend(bloginfo(ctx, "name")?);
    out.extend(b"</title>\n\t<link>");
    let url = bloginfo(ctx, "url")?;
    out.extend(&url);
    out.extend(b"</link>\n\t<description>");
    out.extend(bloginfo(ctx, "description")?);
    out.extend(b"</description>\n\t<pubDate>");
    out.extend(
        utc.format("%a, %d %b %Y %H:%M:%S +0000")
            .to_string()
            .into_bytes(),
    );
    out.extend(b"</pubDate>\n\t<language>");
    out.extend(bloginfo(ctx, "language")?);
    out.extend(b"</language>\n\t<wp:wxr_version>1.2</wp:wxr_version>\n\t<wp:base_site_url>");
    out.extend(&url);
    out.extend(b"</wp:base_site_url>\n\t<wp:base_blog_url>");
    out.extend(&url);
    out.extend(b"</wp:base_blog_url>\n\n\t");
    authors(ctx, &post_ids, &mut out)?;
    out.extend(b"\n\t");
    let slug_of = |list: &[Row], id: i64| -> Vec<u8> {
        list.iter()
            .find(|t| int(&field(t, "term_id")) == id)
            .map(|t| field(t, "slug"))
            .unwrap_or_default()
    };
    for c in &cats {
        let parent = int(&field(c, "parent"));
        out.extend(
            format!(
                "\t<wp:category>\n\t\t<wp:term_id>{}</wp:term_id>\n\t\t<wp:category_nicename>",
                int(&field(c, "term_id"))
            )
            .into_bytes(),
        );
        out.extend(cdata(&field(c, "slug")));
        out.extend(b"</wp:category_nicename>\n\t\t<wp:category_parent>");
        out.extend(cdata(&if parent != 0 {
            slug_of(&cats, parent)
        } else {
            Vec::new()
        }));
        out.extend(b"</wp:category_parent>\n\t\t");
        named(&mut out, "wp:cat_name", &term_name(c), "");
        named(
            &mut out,
            "wp:category_description",
            &field(c, "description"),
            "",
        );
        term_meta(ctx, c, &mut out)?;
        out.extend(b"\t</wp:category>\n\t");
    }
    out.push(b'\t');
    for t in &tags {
        out.extend(
            format!(
                "\t<wp:tag>\n\t\t<wp:term_id>{}</wp:term_id>\n\t\t<wp:tag_slug>",
                int(&field(t, "term_id"))
            )
            .into_bytes(),
        );
        out.extend(cdata(&field(t, "slug")));
        out.extend(b"</wp:tag_slug>\n\t\t");
        named(&mut out, "wp:tag_name", &term_name(t), "");
        named(&mut out, "wp:tag_description", &field(t, "description"), "");
        term_meta(ctx, t, &mut out)?;
        out.extend(b"\t</wp:tag>\n\t");
    }
    out.push(b'\t');
    for t in &terms {
        let parent = int(&field(t, "parent"));
        out.extend(
            format!(
                "\t<wp:term>\n\t\t<wp:term_id>{}</wp:term_id>\n\t\t<wp:term_taxonomy>",
                int(&field(t, "term_id"))
            )
            .into_bytes(),
        );
        out.extend(cdata(&field(t, "taxonomy")));
        out.extend(b"</wp:term_taxonomy>\n\t\t<wp:term_slug>");
        out.extend(cdata(&field(t, "slug")));
        out.extend(b"</wp:term_slug>\n\t\t<wp:term_parent>");
        out.extend(cdata(&if parent != 0 {
            slug_of(&terms, parent)
        } else {
            Vec::new()
        }));
        out.extend(b"</wp:term_parent>\n\t\t");
        named(&mut out, "wp:term_name", &term_name(t), "");
        named(
            &mut out,
            "wp:term_description",
            &field(t, "description"),
            "\t\t",
        );
        term_meta(ctx, t, &mut out)?;
        out.extend(b"\t</wp:term>\n\t");
    }
    out.push(b'\t');
    if content_is("all") {
        // wxr_nav_menu_terms(): wp_get_nav_menus().
        require_unhooked(ctx, "wp_get_nav_menus")?;
        for menu in rows(ctx, &term_sql("tt.taxonomy IN ('nav_menu')"))? {
            out.extend(format!("\t<wp:term><wp:term_id>{}</wp:term_id><wp:term_taxonomy>nav_menu</wp:term_taxonomy><wp:term_slug>", int(&field(&menu, "term_id"))).into_bytes());
            out.extend(cdata(&field(&menu, "slug")));
            out.extend(b"</wp:term_slug>");
            named(&mut out, "wp:term_name", &field(&menu, "name"), "");
            out.extend(b"</wp:term>\n");
        }
    }
    out.extend(b"\n\t");
    // rss2_head: the_generator( 'rss2' ), then rss2_site_icon().
    out.extend(wprs_feeds::rss2::the_generator(ctx).map_err(|e| e.to_string())?);
    rss2_site_icon(ctx, &mut out)?;
    out.extend(b"\n\t");
    let stickies: Vec<i64> = match page::option(ctx, "sticky_posts")? {
        Value::Array(a) => a.iter().map(|(_, v)| v.to_int()).collect(),
        _ => Vec::new(),
    };
    for chunk in post_ids.chunks(20) {
        let ids: Vec<String> = chunk.iter().map(|id| id.abs().to_string()).collect();
        let list = rows(
            ctx,
            &format!("SELECT * FROM {posts} WHERE ID IN ({})", ids.join(",")),
        )?;
        for post in list {
            item(ctx, &post, &stickies, &mut out)?;
        }
    }
    out.extend(b"</channel>\n</rss>\n\t");
    Ok(out)
}

/// wp-includes/feed.php::rss2_site_icon() for export.php (admin request).
fn rss2_site_icon(ctx: &mut Ctx, out: &mut Vec<u8>) -> Result<()> {
    let icon_url = wprs_theme::page::site_icon_url(ctx, 32).map_err(|e| e.to_string())?;
    if icon_url.is_empty() {
        return Ok(());
    }
    for hook in [
        "pre_get_document_title",
        "document_title_separator",
        "document_title_parts",
    ] {
        require_unhooked(ctx, hook)?;
    }
    // wp_get_document_title() on an admin screen yields the site name filtered
    // through bloginfo('name') and document_title; if empty, rss2_site_icon()
    // falls back to get_bloginfo_rss( 'name' ).
    let raw_name = option_bytes(ctx, "blogname")?;
    let site = crate::login::filter(
        ctx,
        "bloginfo",
        &raw_name,
        &[Value::String(b"name".to_vec())],
    )?;
    let title = crate::login::filter(ctx, "document_title", &site, &[])?;
    let mut rss_title = crate::login::filter(
        ctx,
        "get_wp_title_rss",
        &title,
        &[Value::String(b"&#8211;".to_vec())],
    )?;
    if rss_title.is_empty() || rss_title == b"0" {
        rss_title = wprs_feeds::rss2::get_bloginfo_rss(ctx, "name").map_err(|e| e.to_string())?;
    }
    let converted_url =
        wprs_formatting::chars::convert_chars(&icon_url).map_err(|e| e.to_string())?;
    let link = wprs_feeds::rss2::get_bloginfo_rss(ctx, "url").map_err(|e| e.to_string())?;
    out.extend(b"\n<image>\n\t<url>");
    out.extend(&converted_url);
    out.extend(b"</url>\n\t<title>");
    out.extend(&rss_title);
    out.extend(b"</title>\n\t<link>");
    out.extend(&link);
    out.extend(b"</link>\n\t<width>32</width>\n\t<height>32</height>\n</image> \n");
    Ok(())
}

const HEADER_COMMENTS: &str = "<!-- This is a WordPress eXtended RSS file generated by WordPress as an export of your site. -->\n<!-- It contains information about your site's posts, pages, comments, categories, and other content. -->\n<!-- You may use this file to transfer that content from one site to another. -->\n<!-- This file is not intended to serve as a complete backup of your site. -->\n\n<!-- To import this information into a WordPress site follow these steps: -->\n<!-- 1. Log in to that site as an administrator. -->\n<!-- 2. Go to Tools: Import in the WordPress admin panel. -->\n<!-- 3. Install the \"WordPress\" importer from the list. -->\n<!-- 4. Activate & Run Importer. -->\n<!-- 5. Upload this file using the form provided on that page. -->\n<!-- 6. You will first be asked to map the authors in this export file to users -->\n<!--    on the site. For each author, you may choose to map to an -->\n<!--    existing user on the site or to create a new user. -->\n<!-- 7. WordPress will then import each of the posts, pages, comments, categories, etc. -->\n<!--    contained in this file into your site. -->\n\n";

/// A term's name as get_term() filters it: post format names translated.
fn term_name(term: &Row) -> Vec<u8> {
    if field(term, "taxonomy") == b"post_format"
        && let Some(name) = post_format_name(&field(term, "slug"))
    {
        return name.as_bytes().to_vec();
    }
    field(term, "name")
}

/// wxr_cat_name() and its siblings: nothing for an empty value.
fn named(out: &mut Vec<u8>, tag: &str, value: &[u8], indent: &str) {
    if value.is_empty() || value == b"0" {
        return;
    }
    out.extend(format!("{indent}<{tag}>").into_bytes());
    out.extend(cdata(value));
    out.extend(format!("</{tag}>\n").into_bytes());
}

/// Categories and terms with no child before its parent.
fn parents_first(mut pending: Vec<Row>) -> Result<Vec<Row>> {
    let mut done: Vec<Row> = Vec::new();
    let mut stalled = 0;
    while !pending.is_empty() {
        let term = pending.remove(0);
        let parent = int(&field(&term, "parent"));
        if parent == 0 || done.iter().any(|d| int(&field(d, "term_id")) == parent) {
            done.push(term);
            stalled = 0;
        } else {
            pending.push(term);
            stalled += 1;
            if stalled > pending.len() {
                // PHP loops forever on a missing parent.
                return unsupported("terms whose parent does not exist");
            }
        }
    }
    Ok(done)
}

fn term_meta(ctx: &mut Ctx, term: &Row, out: &mut Vec<u8>) -> Result<()> {
    let p = ctx.table_prefix();
    for meta in rows(
        ctx,
        &format!(
            "SELECT * FROM {p}termmeta WHERE term_id = {}",
            int(&field(term, "term_id"))
        ),
    )? {
        out.extend(b"\t\t<wp:termmeta>\n\t\t\t<wp:meta_key>");
        out.extend(cdata(&field(&meta, "meta_key")));
        out.extend(b"</wp:meta_key>\n\t\t\t<wp:meta_value>");
        out.extend(cdata(&php_meta_text(raw(&meta, "meta_value").as_ref())?));
        out.extend(b"</wp:meta_value>\n\t\t</wp:termmeta>\n");
    }
    Ok(())
}

/// wxr_authors_list( $post_ids ).
fn authors(ctx: &mut Ctx, post_ids: &[i64], out: &mut Vec<u8>) -> Result<()> {
    let p = ctx.table_prefix();
    let mut ids: Vec<i64> = Vec::new();
    let chunks: Vec<Vec<i64>> = if post_ids.is_empty() {
        vec![Vec::new()]
    } else {
        post_ids.chunks(20).map(<[i64]>::to_vec).collect()
    };
    for chunk in chunks {
        let and = if chunk.is_empty() {
            String::new()
        } else {
            let list: Vec<String> = chunk.iter().map(|id| id.abs().to_string()).collect();
            format!("AND ID IN ({})", list.join(", "))
        };
        for author in column(
            ctx,
            &format!(
                "SELECT DISTINCT post_author FROM {p}posts WHERE post_status != 'auto-draft' {and}"
            ),
        )? {
            let id = int(&author);
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    for id in ids {
        let Some(user) = rows(
            ctx,
            &format!("SELECT * FROM {p}users WHERE ID = {id} LIMIT 1"),
        )?
        .into_iter()
        .next() else {
            continue;
        };
        let meta = |ctx: &mut Ctx, key: &str| -> Result<Vec<u8>> {
            Ok(column(
                ctx,
                &format!("SELECT meta_value FROM {p}usermeta WHERE user_id = {id} AND meta_key = '{key}' ORDER BY umeta_id LIMIT 1"),
            )?
            .into_iter()
            .next()
            .unwrap_or_default())
        };
        out.extend(
            format!("\t<wp:author><wp:author_id>{id}</wp:author_id><wp:author_login>").into_bytes(),
        );
        out.extend(cdata(&field(&user, "user_login")));
        out.extend(b"</wp:author_login><wp:author_email>");
        out.extend(cdata(&field(&user, "user_email")));
        out.extend(b"</wp:author_email><wp:author_display_name>");
        out.extend(cdata(&field(&user, "display_name")));
        out.extend(b"</wp:author_display_name><wp:author_first_name>");
        out.extend(cdata(&meta(ctx, "first_name")?));
        out.extend(b"</wp:author_first_name><wp:author_last_name>");
        out.extend(cdata(&meta(ctx, "last_name")?));
        out.extend(b"</wp:author_last_name></wp:author>\n");
    }
    Ok(())
}

/// mysql2date( 'D, d M Y H:i:s +0000', get_post_time( 'Y-m-d H:i:s', true ) ).
fn pub_date(gmt: &[u8]) -> Result<String> {
    if gmt.is_empty() || gmt == b"0000-00-00 00:00:00" {
        return Ok(String::new());
    }
    let time = chrono::NaiveDateTime::parse_from_str(&lossy(gmt), "%Y-%m-%d %H:%M:%S")
        .map_err(|_| "wp-admin behavior is not implemented: invalid post dates in exports")?;
    Ok(time.format("%a, %d %b %Y %H:%M:%S +0000").to_string())
}

/// One `<item>`.
fn item(ctx: &mut Ctx, post: &Row, stickies: &[i64], out: &mut Vec<u8>) -> Result<()> {
    let p = ctx.table_prefix();
    let id = int(&field(post, "ID"));
    let post_type = field(post, "post_type");
    out.extend(b"\t<item>\n\t\t<title>");
    out.extend(cdata(&field(post, "post_title")));
    out.extend(b"</title>\n\t\t<link>");
    // the_permalink_rss().
    let link = wprs_feeds::rss2::the_permalink_rss(ctx, post).map_err(|e| e.to_string())?;
    out.extend(link);
    out.extend(b"</link>\n\t\t<pubDate>");
    out.extend(pub_date(&field(post, "post_date_gmt"))?.into_bytes());
    out.extend(b"</pubDate>\n\t\t<dc:creator>");
    let author = int(&field(post, "post_author"));
    let login = column(
        ctx,
        &format!("SELECT user_login FROM {p}users WHERE ID = {author} LIMIT 1"),
    )?
    .into_iter()
    .next()
    .unwrap_or_default();
    out.extend(cdata(&login));
    out.extend(b"</dc:creator>\n\t\t<guid isPermaLink=\"false\">");
    out.extend(wprs_feeds::rss2::the_guid(ctx, post).map_err(|e| e.to_string())?);
    out.extend(b"</guid>\n\t\t<description></description>\n\t\t<content:encoded>");
    out.extend(cdata(&field(post, "post_content")));
    out.extend(b"</content:encoded>\n\t\t<excerpt:encoded>");
    out.extend(cdata(&field(post, "post_excerpt")));
    out.extend(
        format!("</excerpt:encoded>\n\t\t<wp:post_id>{id}</wp:post_id>\n\t\t<wp:post_date>")
            .into_bytes(),
    );
    for (name, tag) in [
        ("post_date", "wp:post_date"),
        ("post_date_gmt", "wp:post_date_gmt"),
        ("post_modified", "wp:post_modified"),
        ("post_modified_gmt", "wp:post_modified_gmt"),
        ("comment_status", "wp:comment_status"),
        ("ping_status", "wp:ping_status"),
        ("post_name", "wp:post_name"),
        ("post_status", "wp:status"),
    ] {
        if name != "post_date" {
            out.extend(format!("<{tag}>").into_bytes());
        }
        out.extend(cdata(&field(post, name)));
        out.extend(format!("</{tag}>\n\t\t").into_bytes());
    }
    out.extend(
        format!(
            "<wp:post_parent>{}</wp:post_parent>\n\t\t<wp:menu_order>{}</wp:menu_order>\n\t\t<wp:post_type>",
            int(&field(post, "post_parent")),
            int(&field(post, "menu_order"))
        )
        .into_bytes(),
    );
    out.extend(cdata(&post_type));
    out.extend(b"</wp:post_type>\n\t\t<wp:post_password>");
    out.extend(cdata(&field(post, "post_password")));
    out.extend(
        format!(
            "</wp:post_password>\n\t\t<wp:is_sticky>{}</wp:is_sticky>\n\t\t\t\t",
            i32::from(stickies.contains(&id))
        )
        .into_bytes(),
    );
    if post_type == b"attachment" {
        let url = wprs_theme::attachment::wp_get_attachment_url(ctx, id)
            .map_err(|e| e.to_string())?
            .unwrap_or_default();
        out.extend(b"\t\t<wp:attachment_url>");
        out.extend(cdata(&url));
        out.extend(b"</wp:attachment_url>\n\t");
    }
    out.extend(b"\t\t\t\t");
    // wxr_post_taxonomy().
    let taxonomies = object_taxonomies(&post_type);
    if !taxonomies.is_empty() {
        let list: Vec<String> = taxonomies.iter().map(|t| format!("'{t}'")).collect();
        for term in rows(
            ctx,
            &format!(
                "SELECT t.*, tt.* FROM {p}terms AS t INNER JOIN {p}term_taxonomy AS tt ON t.term_id = tt.term_id INNER JOIN {p}term_relationships AS tr ON tr.term_taxonomy_id = tt.term_taxonomy_id WHERE tt.taxonomy IN ({}) AND tr.object_id IN ({id}) ORDER BY t.name ASC",
                list.join(", ")
            ),
        )? {
            out.extend(b"\t\t<category domain=\"");
            out.extend(field(&term, "taxonomy"));
            out.extend(b"\" nicename=\"");
            out.extend(field(&term, "slug"));
            out.extend(b"\">");
            out.extend(cdata(&term_name(&term)));
            out.extend(b"</category>\n");
        }
    }
    out.extend(b"\t\t\t\t");
    for meta in rows(
        ctx,
        &format!("SELECT * FROM {p}postmeta WHERE post_id = {id}"),
    )? {
        if field(&meta, "meta_key") == b"_edit_lock" {
            continue;
        }
        out.extend(b"\t\t<wp:postmeta>\n\t\t<wp:meta_key>");
        out.extend(cdata(&field(&meta, "meta_key")));
        out.extend(b"</wp:meta_key>\n\t\t<wp:meta_value>");
        out.extend(cdata(&php_meta_text(raw(&meta, "meta_value").as_ref())?));
        out.extend(b"</wp:meta_value>\n\t\t</wp:postmeta>\n\t\t\t\t\t");
    }
    for c in rows(
        ctx,
        &format!(
            "SELECT * FROM {p}comments WHERE comment_post_ID = {id} AND comment_approved <> 'spam'"
        ),
    )? {
        let cid = int(&field(&c, "comment_ID"));
        out.extend(format!("\t\t<wp:comment>\n\t\t\t<wp:comment_id>{cid}</wp:comment_id>\n\t\t\t<wp:comment_author>").into_bytes());
        out.extend(cdata(&field(&c, "comment_author")));
        out.extend(b"</wp:comment_author>\n\t\t\t<wp:comment_author_email>");
        out.extend(cdata(&field(&c, "comment_author_email")));
        out.extend(b"</wp:comment_author_email>\n\t\t\t<wp:comment_author_url>");
        let url = wprs_formatting::url::sanitize_url(
            ctx,
            Value::String(field(&c, "comment_author_url")),
            Value::Null,
        )
        .map_err(|e| e.to_string())?;
        if let Value::String(url) = url {
            out.extend(url);
        }
        out.extend(b"</wp:comment_author_url>\n\t\t\t<wp:comment_author_IP>");
        for (name, tag) in [
            ("comment_author_IP", "wp:comment_author_IP"),
            ("comment_date", "wp:comment_date"),
            ("comment_date_gmt", "wp:comment_date_gmt"),
            ("comment_content", "wp:comment_content"),
            ("comment_approved", "wp:comment_approved"),
            ("comment_type", "wp:comment_type"),
        ] {
            if name != "comment_author_IP" {
                out.extend(format!("<{tag}>").into_bytes());
            }
            out.extend(cdata(&field(&c, name)));
            out.extend(format!("</{tag}>\n\t\t\t").into_bytes());
        }
        out.extend(
            format!(
                "<wp:comment_parent>{}</wp:comment_parent>\n\t\t\t<wp:comment_user_id>{}</wp:comment_user_id>\n\t\t\t\t\t",
                int(&field(&c, "comment_parent")),
                int(&field(&c, "user_id"))
            )
            .into_bytes(),
        );
        for meta in rows(
            ctx,
            &format!("SELECT * FROM {p}commentmeta WHERE comment_id = {cid}"),
        )? {
            out.extend(b"\t<wp:commentmeta>\n\t<wp:meta_key>");
            out.extend(cdata(&field(&meta, "meta_key")));
            out.extend(b"</wp:meta_key>\n\t\t\t<wp:meta_value>");
            out.extend(cdata(&php_meta_text(raw(&meta, "meta_value").as_ref())?));
            out.extend(b"</wp:meta_value>\n\t\t\t</wp:commentmeta>\n\t\t\t\t\t");
        }
        out.extend(b"\t\t</wp:comment>\n\t\t\t");
    }
    out.extend(b"\t\t</item>\n\t\t\t\t");
    Ok(())
}

/// export_date_options( $post_type ).
fn date_options(ctx: &mut Ctx, post_type: &str) -> Result<String> {
    let p = ctx.table_prefix();
    let months = rows(
        ctx,
        &format!(
            "SELECT DISTINCT YEAR( post_date ) AS year, MONTH( post_date ) AS month\n\t\t\tFROM {p}posts\n\t\t\tWHERE post_type = '{post_type}' AND post_status != 'auto-draft'\n\t\t\tORDER BY post_date DESC"
        ),
    )?;
    if months.is_empty() || (months.len() == 1 && int(&field(&months[0], "month")) == 0) {
        return Ok(String::new());
    }
    const NAMES: [&str; 12] = [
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
    let mut out = String::new();
    for row in months {
        let year = int(&field(&row, "year"));
        if year == 0 {
            continue;
        }
        let month = int(&field(&row, "month"));
        let name = NAMES
            .get((month - 1).max(0) as usize)
            .ok_or("wp-admin behavior is not implemented: month 0 export dates")?;
        out.push_str(&format!(
            "<option value=\"{year}-{month:02}\">{name} {year}</option>"
        ));
    }
    Ok(out)
}

/// wp_dropdown_users() of a post type's authors with the 'All' option.
fn author_select(ctx: &mut Ctx, post_type: &str, name: &str) -> Result<String> {
    let p = ctx.table_prefix();
    let authors = column(
        ctx,
        &format!("SELECT DISTINCT post_author FROM {p}posts WHERE post_type = '{post_type}'"),
    )?;
    let ids: Vec<String> = authors.iter().map(|a| int(a).to_string()).collect();
    let users = if ids.is_empty() {
        Vec::new()
    } else {
        rows(
            ctx,
            &format!(
                "SELECT ID, user_login, display_name FROM {p}users WHERE ID IN ({}) ORDER BY display_name ASC",
                ids.join(",")
            ),
        )?
    };
    let mut out = format!("<select name='{name}' class=''>\n\t<option value='0'>All</option>\n");
    for user in users {
        let display = esc_html(
            ctx,
            &[
                field(&user, "display_name"),
                b" (".to_vec(),
                field(&user, "user_login"),
                b")".to_vec(),
            ]
            .concat(),
        )?;
        out.push_str(&format!(
            "\t<option value='{}'>{display}</option>\n",
            int(&field(&user, "ID"))
        ));
    }
    out.push_str("</select>");
    Ok(out)
}

/// wp_dropdown_categories( array( 'show_option_all' => 'All' ) ).
fn category_select(ctx: &mut Ctx) -> Result<String> {
    let p = ctx.table_prefix();
    // hide_empty, orderby id, not hierarchical.
    let cats = rows(
        ctx,
        &format!(
            "SELECT t.*, tt.* FROM {p}terms AS t INNER JOIN {p}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE tt.taxonomy IN ('category') AND tt.count > 0 ORDER BY t.term_id ASC"
        ),
    )?;
    let mut out = String::from(
        "<select  name='cat' id='cat' class='postform'>\n\t<option value='0' selected='selected'>All</option>\n",
    );
    for cat in cats {
        let name = esc_html(ctx, &field(&cat, "name"))?;
        out.push_str(&format!(
            "\t<option class=\"level-0\" value=\"{}\">{name}</option>\n",
            int(&field(&cat, "term_id"))
        ));
    }
    out.push_str("</select>\n");
    Ok(out)
}

const STATUS_OPTIONS: &str = "\t\t\t<option value=\"0\">All</option>\n\t\t\t\t\t\t<option value=\"publish\">Published</option>\n\t\t\t\t\t\t<option value=\"future\">Scheduled</option>\n\t\t\t\t\t\t<option value=\"draft\">Draft</option>\n\t\t\t\t\t\t<option value=\"pending\">Pending</option>\n\t\t\t\t\t\t<option value=\"private\">Private</option>\n\t\t\t\t\t";

const EXPORT_JS: &str = "<script>\n\tjQuery( function($) {\n\t\tvar form = $('#export-filters'),\n\t\t\tfilters = form.find('.export-filters');\n\t\tfilters.hide();\n\t\tform.find('input:radio').on( 'change', function() {\n\t\t\tfilters.slideUp('fast');\n\t\t\tswitch ( $(this).val() ) {\n\t\t\t\tcase 'attachment': $('#attachment-filters').slideDown(); break;\n\t\t\t\tcase 'posts': $('#post-filters').slideDown(); break;\n\t\t\t\tcase 'pages': $('#page-filters').slideDown(); break;\n\t\t\t}\n\t\t});\n\t} );\n</script>\n";

/// The date range fieldset of one filter group.
fn date_range(ctx: &mut Ctx, prefix: &str, post_type: &str) -> Result<String> {
    let options = date_options(ctx, post_type)?;
    Ok(format!(
        "\t<li>\n\t\t<fieldset>\n\t\t<legend class=\"screen-reader-text\">\n\t\t\tDate range:\t\t</legend>\n\t\t<label for=\"{prefix}-start-date\" class=\"label-responsive\">Start date:</label>\n\t\t<select name=\"{prefix}_start_date\" id=\"{prefix}-start-date\">\n\t\t\t<option value=\"0\">&mdash; Select &mdash;</option>\n\t\t\t{options}\t\t</select>\n\t\t<label for=\"{prefix}-end-date\" class=\"label-responsive\">End date:</label>\n\t\t<select name=\"{prefix}_end_date\" id=\"{prefix}-end-date\">\n\t\t\t<option value=\"0\">&mdash; Select &mdash;</option>\n\t\t\t{options}\t\t</select>\n\t\t</fieldset>\n\t</li>\n"
    ))
}

fn form(ctx: &mut Ctx) -> Result<String> {
    for hook in [
        "export_filters",
        "wp_dropdown_cats",
        "wp_dropdown_users_args",
        "wp_dropdown_users",
        "list_cats",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let mut out = String::from(
        "<div class=\"wrap\">\n<h1>Export</h1>\n\n<p>When you click the button below WordPress will create an XML file for you to save to your computer.</p>\n<p>This format, which is called WordPress eXtended RSS or WXR, will contain your posts, pages, comments, custom fields, categories, and tags.</p>\n<p>Once you&#8217;ve saved the download file, you can use the Import function in another WordPress installation to import the content from this site.</p>\n\n<h2>Choose what to export</h2>\n<form method=\"get\" id=\"export-filters\">\n<fieldset>\n<legend class=\"screen-reader-text\">\n\tContent to export</legend>\n<input type=\"hidden\" name=\"download\" value=\"true\" />\n<p><label><input type=\"radio\" name=\"content\" value=\"all\" checked=\"checked\" aria-describedby=\"all-content-desc\" /> All content</label></p>\n<p class=\"description\" id=\"all-content-desc\">This will contain all of your posts, pages, comments, custom fields, terms, navigation menus, and custom posts.</p>\n\n<p><label><input type=\"radio\" name=\"content\" value=\"posts\" /> Posts</label></p>\n<ul id=\"post-filters\" class=\"export-filters\">\n\t<li>\n\t\t<label><span class=\"label-responsive\">Categories:</span>\n\t\t",
    );
    out.push_str(&category_select(ctx)?);
    out.push_str("\t\t</label>\n\t</li>\n\t<li>\n\t\t<label><span class=\"label-responsive\">Authors:</span>\n\t\t");
    out.push_str(&author_select(ctx, "post", "post_author")?);
    out.push_str("\t\t</label>\n\t</li>\n");
    out.push_str(&date_range(ctx, "post", "post")?);
    out.push_str("\t<li>\n\t\t<label for=\"post-status\" class=\"label-responsive\">Status:</label>\n\t\t<select name=\"post_status\" id=\"post-status\">\n");
    out.push_str(STATUS_OPTIONS);
    out.push_str("</select>\n\t</li>\n</ul>\n\n<p><label><input type=\"radio\" name=\"content\" value=\"pages\" /> Pages</label></p>\n<ul id=\"page-filters\" class=\"export-filters\">\n\t<li>\n\t\t<label><span class=\"label-responsive\">Authors:</span>\n\t\t");
    out.push_str(&author_select(ctx, "page", "page_author")?);
    out.push_str("\t\t</label>\n\t</li>\n");
    out.push_str(&date_range(ctx, "page", "page")?);
    out.push_str("\t<li>\n\t\t<label for=\"page-status\" class=\"label-responsive\">Status:</label>\n\t\t<select name=\"page_status\" id=\"page-status\">\n");
    out.push_str(STATUS_OPTIONS);
    out.push_str("</select>\n\t</li>\n</ul>\n\n\n<p><label><input type=\"radio\" name=\"content\" value=\"attachment\" /> Media</label></p>\n<ul id=\"attachment-filters\" class=\"export-filters\">\n");
    out.push_str(&date_range(ctx, "attachment", "attachment")?);
    out.push_str("</ul>\n\n</fieldset>\n\n<p class=\"submit\"><input type=\"submit\" name=\"submit\" id=\"submit\" class=\"button button-primary\" value=\"Download Export File\"  /></p></form>\n</div>\n\n");
    Ok(out)
}

/// The screens this module serves.
pub(crate) const SCREENS: &[Screen] =
    &[Screen::get("export.php", |ctx, _, query| serve(ctx, query))];

pub(crate) fn serve(ctx: &mut Ctx, query: &str) -> Result<Response> {
    let request = Request::parse(ctx, query)?;
    let mut admin: Admin = match super::screens::bootstrap(ctx, "export.php", "")? {
        Ok(admin) => admin,
        Err(denied) => return Ok(denied),
    };
    if !admin.can(ctx, "export")? {
        return super::screens::die(
            ctx,
            &admin,
            "Sorry, you are not allowed to export the content of this site.",
            None,
            500,
        );
    }
    require_unhooked(ctx, "export_args")?;
    admin.title = "Export".into();
    admin.admin_head.push_str(EXPORT_JS);
    admin.screen.add_help(("overview".into(), "Overview".into(), "<p>You can export a file of your site&#8217;s content in order to import it into another installation or platform. The export file will be an XML file format called WXR. Posts, pages, comments, custom fields, categories, and tags can be included. You can choose for the WXR file to include only certain posts or pages by setting the dropdown filters to limit the export by category, author, date range by month, or publishing status.</p><p>Once generated, your WXR file can be imported by another WordPress site or by another blogging platform able to access this format.</p>".into()));
    admin.screen.set_help_sidebar("<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/tools-export-screen/\">Documentation on Export</a></p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>".into());
    if request
        .get
        .get(&Key::from_bytes(b"download".to_vec()))
        .is_some()
    {
        let args = args(&request)?;
        let body = export_wp(ctx, &args)?;
        let mut headers = page::response_headers(ctx, &admin)?;
        headers.retain(|(name, _)| name != "Content-Type");
        // sanitize_key( get_bloginfo( 'name' ) ) . '.WordPress.' . date.
        let name = lossy(&option_bytes(ctx, "blogname")?);
        let key = super::ajax::sanitize_key(ctx, &Value::String(name.into_bytes()))?;
        let date = chrono::DateTime::from_timestamp(wprs_auth::cookie::AuthContext::now(ctx), 0)
            .ok_or("timestamp out of range")?
            .format("%Y-%m-%d");
        let site = if key.is_empty() {
            String::new()
        } else {
            format!("{key}.")
        };
        let charset = lossy(&option_bytes(ctx, "blog_charset")?);
        headers.push(("Content-Description".into(), "File Transfer".into()));
        headers.push((
            "Content-Disposition".into(),
            format!("attachment; filename={site}WordPress.{date}.xml"),
        ));
        headers.push((
            "Content-Type".into(),
            format!("text/xml; charset={charset}"),
        ));
        return Ok(Response {
            status: 200,
            headers,
            body,
        });
    }
    let menu_html = super::menu::output(ctx, &mut admin)?;
    let mut body = page::header(ctx, &mut admin, &menu_html)?;
    body.extend(form(ctx)?.into_bytes());
    body.extend(page::footer(ctx, &mut admin)?);
    let headers = page::response_headers(ctx, &admin)?;
    let _ = PhpArray::new();
    Ok(Response {
        status: 200,
        headers,
        body,
    })
}
