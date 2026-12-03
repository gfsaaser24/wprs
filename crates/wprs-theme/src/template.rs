//! Anonymous single-site block template hierarchy and file/database resolution.
use crate::{ThemeContext, ThemeError, files};
use serde::Serialize;
use std::sync::Arc;
use wprs_hooks::apply_filters;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::{
    QueryContext, Row,
    wp_query::{WpQuery, post_field, post_id},
};

#[derive(Debug, Default)]
struct PublishedThemePostsCache {
    entries: Vec<(String, Arc<Vec<Row>>)>,
}

/// Per-request batch query for all published `wp_template`, `wp_template_part`,
/// and `wp_global_styles` posts belonging to `theme`, ordered by `post_date DESC, ID DESC`.
pub(crate) fn published_theme_posts<C: ThemeContext>(
    ctx: &mut C,
    theme: &str,
) -> Result<Arc<Vec<Row>>, ThemeError> {
    if let Some((_, rows)) = ctx
        .theme_state()
        .features
        .get_mut::<PublishedThemePostsCache>()
        .entries
        .iter()
        .find(|(t, _)| t == theme)
    {
        return Ok(Arc::clone(rows));
    }
    let p = ctx.table_prefix();
    let sql = format!(
        "SELECT p.* FROM {p}posts p WHERE p.post_type IN ('wp_template', 'wp_template_part', 'wp_global_styles') AND p.post_status = 'publish' AND p.ID IN (SELECT tr.object_id FROM {p}term_relationships tr INNER JOIN {p}term_taxonomy tt ON tr.term_taxonomy_id = tt.term_taxonomy_id INNER JOIN {p}terms t ON tt.term_id = t.term_id WHERE tt.taxonomy = 'wp_theme' AND t.name = {}) ORDER BY p.post_date DESC, p.ID DESC",
        literal(theme)
    );
    let rows = Arc::new(ctx.query_rows(&sql)?);
    ctx.theme_state()
        .features
        .get_mut::<PublishedThemePostsCache>()
        .entries
        .push((theme.to_owned(), Arc::clone(&rows)));
    Ok(rows)
}

#[derive(Debug, Clone, Serialize)]
pub struct Template {
    pub id: String,
    pub theme: String,
    pub slug: String,
    pub r#type: String,
    pub source: String,
    pub content: String,
    pub has_theme_file: bool,
    /// The wp_template_part_area term name of a database template part.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area: Option<String>,
}

fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}
fn text(value: &str) -> Value {
    Value::String(value.as_bytes().to_vec())
}
fn field(row: &Row, name: &str) -> String {
    String::from_utf8_lossy(post_field(row, name).unwrap_or_default()).into_owned()
}
fn var(query: &WpQuery, name: &str) -> String {
    match query.vars.get(&Key::from_bytes(name.as_bytes().to_vec())) {
        Some(Value::String(s)) => String::from_utf8_lossy(s).into_owned(),
        Some(Value::Int(n)) => n.to_string(),
        _ => String::new(),
    }
}
/// SQL binary string literals keep query values out of SQL syntax regardless of
/// connection sql_mode (including NO_BACKSLASH_ESCAPES).
fn literal(value: &str) -> String {
    use std::fmt::Write;
    let mut out = String::from("X'");
    for byte in value.bytes() {
        write!(out, "{byte:02x}").expect("String write");
    }
    out.push('\'');
    out
}
fn option<C: QueryContext>(ctx: &mut C, name: &str) -> Result<String, ThemeError> {
    match wprs_options::get(ctx, name, None)? {
        Value::String(s) => String::from_utf8(s)
            .map_err(|_| ThemeError::Unsupported("invalid UTF-8 theme setting".into())),
        Value::Bool(false) => Ok(String::new()),
        _ => unsupported(format!("non-string {name}")),
    }
}
fn active<C: QueryContext>(ctx: &mut C) -> Result<String, ThemeError> {
    Ok(crate::bundled::active(ctx)?.stylesheet.to_string())
}
fn make(theme: &str, slug: &str, kind: &str, content: String, source: &str) -> Template {
    Template {
        id: format!("{theme}//{slug}"),
        theme: theme.into(),
        slug: slug.into(),
        r#type: kind.into(),
        source: source.into(),
        content,
        has_theme_file: files::file(theme, kind, slug).is_some(),
        area: None,
    }
}
/// _inject_theme_attribute_in_template_part_block over parsed content,
/// re-serialized (apply_block_hooks_to_content without hooked blocks).
pub(crate) fn inject_theme_attribute(content: &str, theme: &str) -> Result<String, ThemeError> {
    file_content(content, theme)
}
fn cached_bundled_file_content(content: &'static str, theme: &str) -> Result<String, ThemeError> {
    use std::collections::HashMap;
    use std::sync::{OnceLock, RwLock};
    static CACHE: OnceLock<RwLock<HashMap<(usize, String), String>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let key = (content.as_ptr() as usize, theme.to_owned());
    if let Some(hit) = cache.read().expect("bundled file_content cache").get(&key) {
        return Ok(hit.clone());
    }
    let rendered = file_content(content, theme)?;
    cache
        .write()
        .expect("bundled file_content cache")
        .insert(key, rendered.clone());
    Ok(rendered)
}
fn file_content(content: &str, theme: &str) -> Result<String, ThemeError> {
    if !wprs_php::contains_bytes(content.as_bytes(), b"<!-- wp:") {
        return Ok(content.to_owned());
    }
    fn inject(blocks: &mut [wprs_blocks::Block], theme: &str) {
        for block in blocks {
            if block.name.as_deref() == Some(b"core/template-part")
                && let Value::Array(attrs) = &mut block.attrs
                && attrs
                    .get_bytes(b"theme")
                    .is_none_or(|value| matches!(value, Value::Null))
            {
                attrs.insert(Key::from_bytes(b"theme".to_vec()), text(theme));
            }
            inject(&mut block.inner_blocks, theme);
        }
    }
    let mut blocks = wprs_blocks::Parser::new(content.as_bytes()).parse();
    inject(&mut blocks, theme);
    let content = wprs_blocks::serialize::blocks(&blocks)
        .map_err(|error| ThemeError::Unsupported(error.to_string()))?;
    String::from_utf8(content)
        .map_err(|_| ThemeError::Unsupported("invalid UTF-8 template file".into()))
}
fn ensure_kind(kind: &str) -> Result<(), ThemeError> {
    if !matches!(kind, "wp_template" | "wp_template_part") {
        return unsupported("template post type");
    }
    Ok(())
}
fn database<C: QueryContext>(
    ctx: &mut C,
    theme: &str,
    slug: &str,
    kind: &str,
    published: bool,
) -> Result<Option<Template>, ThemeError> {
    let p = ctx.table_prefix();
    let statuses = if published {
        "'publish'"
    } else {
        "'auto-draft','draft','publish','trash'"
    };
    let sql = format!(
        "SELECT p.* FROM {p}posts p WHERE p.post_type = {} AND p.post_name = {} AND p.post_status IN ({statuses}) AND p.ID IN (SELECT tr.object_id FROM {p}term_relationships tr INNER JOIN {p}term_taxonomy tt ON tr.term_taxonomy_id = tt.term_taxonomy_id INNER JOIN {p}terms t ON tt.term_id = t.term_id WHERE tt.taxonomy = 'wp_theme' AND t.name = {}) ORDER BY p.post_date DESC, p.ID DESC LIMIT 1",
        literal(kind),
        literal(slug),
        literal(theme)
    );
    let Some(post) = ctx.query_rows(&sql)?.into_iter().next() else {
        return Ok(None);
    };
    if kind != "wp_template_part" {
        return Ok(Some(make(
            theme,
            slug,
            kind,
            field(&post, "post_content"),
            "custom",
        )));
    }
    build_db_template_part(ctx, theme, slug, kind, &post).map(Some)
}

fn build_db_template_part<C: QueryContext>(
    ctx: &mut C,
    theme: &str,
    slug: &str,
    kind: &str,
    post: &Row,
) -> Result<Template, ThemeError> {
    let p = ctx.table_prefix();
    // _build_block_template_result_from_post: the area comes from the
    // wp_template_part_area term, and the content goes through
    // apply_block_hooks_to_content wrapped in a mock template-part block.
    // With no hooked blocks that injects the theme attribute into nested
    // template parts and re-serializes; the wrapper (and the
    // ignoredHookedBlocks metadata it carries) is removed again.
    if ctx.hooks().has("hooked_block_types", None, None).to_bool() {
        return unsupported("hooked block types in database template parts");
    }
    let id: i64 = field(post, "ID")
        .parse()
        .map_err(|_| ThemeError::Unsupported("non-numeric template part ID".into()))?;
    let area = ctx.query_column(&format!(
        "SELECT t.name FROM {p}terms t INNER JOIN {p}term_taxonomy tt ON tt.term_id = t.term_id INNER JOIN {p}term_relationships tr ON tr.term_taxonomy_id = tt.term_taxonomy_id WHERE tt.taxonomy = 'wp_template_part_area' AND tr.object_id = {id} ORDER BY t.name ASC LIMIT 1"
    ))?;
    let area = area
        .first()
        .map(|name| String::from_utf8_lossy(name).into_owned());
    let content = file_content(&field(post, "post_content"), theme)?;
    let mut template = make(theme, slug, kind, content, "custom");
    template.area = area;
    Ok(template)
}
/// get_block_template: direct lookup also includes drafts/trash, like PHP.
/// File discovery is restricted to compiled assets, never a request-owned path.
pub fn get_block_template<C: QueryContext>(
    ctx: &mut C,
    id: &str,
    kind: &str,
) -> Result<Option<Template>, ThemeError> {
    ensure_kind(kind)?;
    if !matches!(
        apply_filters(
            ctx,
            "pre_get_block_template",
            Value::Null,
            &[text(id), text(kind)]
        ),
        Value::Null
    ) {
        return unsupported("pre_get_block_template object override");
    }
    let Some((theme, slug)) = id.split_once("//") else {
        return Ok(None);
    };
    if let Some(found) = database(ctx, theme, slug, kind, false)? {
        return Ok(Some(found));
    }
    let stylesheet = active(ctx)?;
    if theme != stylesheet {
        return Ok(None);
    }
    files::file(&stylesheet, kind, slug)
        .map(|content| {
            Ok(make(
                theme,
                slug,
                kind,
                cached_bundled_file_content(content, theme)?,
                "theme",
            ))
        })
        .transpose()
}

pub fn get_published_part<C: QueryContext>(
    ctx: &mut C,
    theme: &str,
    slug: &str,
) -> Result<Option<Template>, ThemeError> {
    if active(ctx)? != theme {
        return Ok(None);
    }
    if let Some(part) = database(ctx, theme, slug, "wp_template_part", true)? {
        return Ok(Some(part));
    }
    files::file(theme, "wp_template_part", slug)
        .map(|content| {
            Ok(make(
                theme,
                slug,
                "wp_template_part",
                cached_bundled_file_content(content, theme)?,
                "theme",
            ))
        })
        .transpose()
}

pub(crate) fn get_published_part_cached<C: ThemeContext>(
    ctx: &mut C,
    theme: &str,
    slug: &str,
) -> Result<Option<Template>, ThemeError> {
    if active(ctx)? != theme {
        return Ok(None);
    }
    let posts = published_theme_posts(ctx, theme)?;
    if let Some(post) = posts.iter().find(|row| {
        post_field(row, "post_type") == Some(b"wp_template_part")
            && post_field(row, "post_name")
                .is_some_and(|name| name.eq_ignore_ascii_case(slug.as_bytes()))
    }) {
        return build_db_template_part(ctx, theme, slug, "wp_template_part", post).map(Some);
    }
    files::file(theme, "wp_template_part", slug)
        .map(|content| {
            Ok(make(
                theme,
                slug,
                "wp_template_part",
                cached_bundled_file_content(content, theme)?,
                "theme",
            ))
        })
        .transpose()
}
fn decode(slug: &str) -> String {
    let mut bytes = Vec::new();
    let input = slug.as_bytes();
    let mut i = 0;
    while i < input.len() {
        if input[i] == b'%'
            && i + 2 < input.len()
            && let Ok(s) = std::str::from_utf8(&input[i + 1..i + 3])
            && let Ok(byte) = u8::from_str_radix(s, 16)
        {
            bytes.push(byte);
            i += 3;
            continue;
        }
        bytes.push(if input[i] == b'+' { b' ' } else { input[i] });
        i += 1;
    }
    String::from_utf8_lossy(&bytes).into_owned()
}
fn slug_candidates(prefix: &str, slug: &str, candidates: &mut Vec<String>) {
    let decoded = decode(slug);
    if decoded != slug {
        candidates.push(format!("{prefix}{decoded}.php"));
    }
    candidates.push(format!("{prefix}{slug}.php"));
}
fn valid_file(name: &str) -> bool {
    !name.contains("../") && !name.contains("..\\") && !name.contains(':') && !name.starts_with('/')
}
fn custom_template<C: QueryContext>(ctx: &mut C, id: i64) -> Result<Option<String>, ThemeError> {
    let Some(value) = wprs_query::cache::get_meta_single(
        ctx,
        wprs_query::cache::MetaGroup::Post,
        id,
        b"_wp_page_template",
    )?
    else {
        return Ok(None);
    };
    let value = String::from_utf8(value)
        .map_err(|_| ThemeError::Unsupported("invalid template meta UTF-8".into()))?;
    Ok((!value.is_empty() && value != "default" && valid_file(&value)).then_some(value))
}
fn filtered<C: QueryContext>(
    ctx: &mut C,
    kind: &str,
    candidates: Vec<String>,
) -> Result<Vec<String>, ThemeError> {
    let mut array = PhpArray::new();
    for (index, name) in candidates.iter().enumerate() {
        array.insert(Key::Int(index as i64), text(name));
    }
    let value = apply_filters(
        ctx,
        &format!("{kind}_template_hierarchy"),
        Value::Array(array),
        &[],
    );
    match value {
        Value::Array(array) => array
            .iter()
            .map(|(_, value)| match value {
                Value::String(s) => String::from_utf8(s.clone())
                    .map_err(|_| ThemeError::Unsupported("non UTF-8 template hierarchy".into())),
                _ => unsupported("non-string template hierarchy"),
            })
            .collect(),
        _ => unsupported("non-array template hierarchy"),
    }
}
/// resolve_block_template: hierarchy priority precedes source priority. A more
/// specific theme file beats a less specific user template.
fn resolve<C: QueryContext>(
    ctx: &mut C,
    theme: &str,
    kind: &str,
    candidates: Vec<String>,
) -> Result<Option<Template>, ThemeError> {
    let names = filtered(ctx, kind, candidates)?;
    if names.is_empty() {
        return Ok(None);
    }
    let slugs: Vec<&str> = names
        .iter()
        .map(|name| {
            name.strip_suffix(".php")
                .or_else(|| name.strip_suffix(".html"))
                .unwrap_or(name.as_str())
        })
        .collect();
    let db_rows = if slugs.len() == 1 {
        if let Some(mut template) = database(ctx, theme, slugs[0], "wp_template", true)? {
            if template.content.is_empty()
                && let Some(file) = files::file(theme, "wp_template", slugs[0])
            {
                template.content = file.into();
            }
            return Ok(Some(template));
        }
        Vec::new()
    } else {
        let p = ctx.table_prefix();
        let in_list = slugs
            .iter()
            .map(|s| literal(s))
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!(
            "SELECT p.* FROM {p}posts p WHERE p.post_type = 'wp_template' AND p.post_name IN ({in_list}) AND p.post_status IN ('publish') AND p.ID IN (SELECT tr.object_id FROM {p}term_relationships tr INNER JOIN {p}term_taxonomy tt ON tr.term_taxonomy_id = tt.term_taxonomy_id INNER JOIN {p}terms t ON tt.term_id = t.term_id WHERE tt.taxonomy = 'wp_theme' AND t.name = {}) ORDER BY p.post_date DESC, p.ID DESC",
            literal(theme)
        );
        ctx.query_rows(&sql)?
    };
    for slug in slugs {
        if let Some(post) = db_rows
            .iter()
            .find(|row| field(row, "post_name").eq_ignore_ascii_case(slug))
        {
            let mut template = make(
                theme,
                slug,
                "wp_template",
                field(post, "post_content"),
                "custom",
            );
            // locate_block_template's anonymous empty-custom-template fallback.
            if template.content.is_empty()
                && let Some(file) = files::file(theme, "wp_template", slug)
            {
                template.content = file.into();
            }
            return Ok(Some(template));
        }
        if let Some(file) = files::file(theme, "wp_template", slug) {
            return Ok(Some(make(
                theme,
                slug,
                "wp_template",
                cached_bundled_file_content(file, theme)?,
                "theme",
            )));
        }
    }
    Ok(None)
}
/// WP_Query::is_front_page(): is_page( page_on_front ) compares the queried
/// object's ID, title and name with the option value.
fn is_front_page<C: QueryContext>(ctx: &mut C, query: &WpQuery) -> Result<bool, ThemeError> {
    let show = option(ctx, "show_on_front")?;
    if show == "posts" && query.flags.is_home {
        return Ok(true);
    }
    let front = option(ctx, "page_on_front")?;
    if show != "page" || !text(&front).to_bool() || !query.flags.is_page {
        return Ok(false);
    }
    let (queried, _) = wprs_query::wp_query::get_queried_object(ctx, query)?;
    Ok(match queried {
        Some(wprs_query::wp_query::QueriedObject::Post(post)) => {
            field(&post, "ID") == front
                || field(&post, "post_title") == front
                || field(&post, "post_name") == front
        }
        _ => false,
    })
}
/// template-loader.php condition order for supported anonymous query branches.
pub fn select<C: QueryContext>(ctx: &mut C, query: &WpQuery) -> Result<Template, ThemeError> {
    let theme = active(ctx)?;
    let groups = collect_groups(ctx, query)?;
    for (kind, candidates) in groups {
        if let Some(found) = resolve(ctx, &theme, kind, candidates)? {
            return Ok(found);
        }
    }
    unsupported("no matching block template")
}

/// Same as `select`, using the per-request `published_theme_posts` batch query.
pub(crate) fn select_cached<C: ThemeContext>(
    ctx: &mut C,
    query: &WpQuery,
) -> Result<Template, ThemeError> {
    let theme = active(ctx)?;
    let groups = collect_groups(ctx, query)?;
    let posts = published_theme_posts(ctx, &theme)?;
    for (kind, candidates) in groups {
        for name in filtered(ctx, kind, candidates)? {
            let slug = name
                .strip_suffix(".php")
                .or_else(|| name.strip_suffix(".html"))
                .unwrap_or(&name);
            if let Some(post) = posts.iter().find(|row| {
                post_field(row, "post_type") == Some(b"wp_template")
                    && post_field(row, "post_name")
                        .is_some_and(|n| n.eq_ignore_ascii_case(slug.as_bytes()))
            }) {
                let mut template = make(
                    &theme,
                    slug,
                    "wp_template",
                    field(post, "post_content"),
                    "custom",
                );
                if template.content.is_empty()
                    && let Some(file) = files::file(&theme, "wp_template", slug)
                {
                    template.content = file.into();
                }
                return Ok(template);
            }
            if let Some(file) = files::file(&theme, "wp_template", slug) {
                return Ok(make(
                    &theme,
                    slug,
                    "wp_template",
                    cached_bundled_file_content(file, &theme)?,
                    "theme",
                ));
            }
        }
    }
    unsupported("no matching block template")
}

fn collect_groups<C: QueryContext>(
    ctx: &mut C,
    query: &WpQuery,
) -> Result<Vec<(&'static str, Vec<String>)>, ThemeError> {
    let f = &query.flags;
    if f.is_embed || f.is_post_type_archive {
        return unsupported("embed/post type archive template hierarchy");
    }
    let mut groups: Vec<(&'static str, Vec<String>)> = Vec::new();
    let one = |name: &str| vec![format!("{name}.php")];
    if f.is_404 {
        groups.push(("404", one("404")));
    }
    if f.is_search {
        groups.push(("search", one("search")));
    }
    if is_front_page(ctx, query)? {
        groups.push(("frontpage", one("front-page")));
    }
    if f.is_home {
        groups.push(("home", vec!["home.php".into(), "index.php".into()]));
    }
    if f.is_privacy_policy {
        groups.push(("privacypolicy", one("privacy-policy")));
    }
    if f.is_tax {
        // get_taxonomy_template: the queried term's slug and ID.
        let mut names = Vec::new();
        let (queried, _) = wprs_query::wp_query::get_queried_object(ctx, query)?;
        if let Some(wprs_query::wp_query::QueriedObject::Term(term)) = queried {
            let slug = field(&term, "slug");
            if !slug.is_empty() && slug != "0" {
                let taxonomy = field(&term, "taxonomy");
                slug_candidates(&format!("taxonomy-{taxonomy}-"), &slug, &mut names);
                names.push(format!(
                    "taxonomy-{taxonomy}-{}.php",
                    field(&term, "term_id")
                ));
                names.push(format!("taxonomy-{taxonomy}.php"));
            }
        }
        names.push("taxonomy.php".into());
        groups.push(("taxonomy", names));
    }
    if f.is_attachment {
        // get_attachment_template: the queried attachment's MIME type parts.
        let mut names = Vec::new();
        if let Some(post) = query.posts.first() {
            let mime = field(post, "post_mime_type");
            let (kind, subtype) = mime.split_once('/').unwrap_or((mime.as_str(), ""));
            // list( $type, $subtype ) = explode( '/', ... ) keeps only two parts.
            let subtype = subtype.split('/').next().unwrap_or("");
            if !subtype.is_empty() && subtype != "0" {
                names.push(format!("{kind}-{subtype}.php"));
                names.push(format!("{subtype}.php"));
            }
            names.push(format!("{kind}.php"));
        }
        names.push("attachment.php".into());
        groups.push(("attachment", names));
    }
    if f.is_single || f.is_page {
        let post = query
            .posts
            .first()
            .ok_or_else(|| ThemeError::Unsupported("missing singular post".into()))?;
        let mut names = Vec::new();
        if let Some(custom) = custom_template(ctx, post_id(post))? {
            names.push(custom);
        }
        let slug = field(post, "post_name");
        if f.is_single {
            let prefix = format!("single-{}-", field(post, "post_type"));
            slug_candidates(&prefix, &slug, &mut names);
            names.push(format!("single-{}.php", field(post, "post_type")));
            names.push("single.php".into());
            groups.push(("single", names));
        } else {
            if !slug.is_empty() {
                slug_candidates("page-", &slug, &mut names);
            }
            names.push(format!("page-{}.php", post_id(post)));
            names.push("page.php".into());
            groups.push(("page", names));
        }
    }
    if f.is_singular {
        groups.push(("singular", one("singular")));
    }
    if f.is_category || f.is_tag {
        let (kind, taxonomy, slug_var, id_var) = if f.is_category {
            ("category", "category", "category_name", "cat")
        } else {
            ("tag", "post_tag", "tag", "tag_id")
        };
        let slug = var(query, slug_var);
        let id = var(query, id_var).parse::<i64>().unwrap_or(0).abs();
        let p = ctx.table_prefix();
        let predicate = if !slug.is_empty() {
            format!(
                "t.slug = {}",
                literal(slug.split('/').next_back().unwrap_or(&slug))
            )
        } else {
            format!("t.term_id = {id}")
        };
        let terms = ctx.query_rows(&format!("SELECT t.* FROM {p}terms t INNER JOIN {p}term_taxonomy tt ON t.term_id = tt.term_id WHERE tt.taxonomy = {} AND {predicate} LIMIT 1", literal(taxonomy)))?;
        let mut names = Vec::new();
        if let Some(term) = terms.first() {
            let slug = field(term, "slug");
            if !slug.is_empty() {
                slug_candidates(&format!("{kind}-"), &slug, &mut names);
                names.push(format!("{kind}-{}.php", field(term, "term_id")));
            }
        }
        names.push(format!("{kind}.php"));
        groups.push((kind, names));
    }
    if f.is_author {
        let p = ctx.table_prefix();
        let name = var(query, "author_name");
        let id = var(query, "author").parse::<i64>().unwrap_or(0).abs();
        let predicate = if name.is_empty() {
            format!("ID = {id}")
        } else {
            format!("user_nicename = {}", literal(&name))
        };
        let authors = ctx.query_rows(&format!(
            "SELECT ID, user_nicename FROM {p}users WHERE {predicate} LIMIT 1"
        ))?;
        let mut names = Vec::new();
        if let Some(author) = authors.first() {
            names.push(format!("author-{}.php", field(author, "user_nicename")));
            names.push(format!("author-{}.php", field(author, "ID")));
        }
        names.push("author.php".into());
        groups.push(("author", names));
    }
    if f.is_date {
        groups.push(("date", one("date")));
    }
    if f.is_archive {
        groups.push(("archive", one("archive")));
    }
    groups.push(("index", one("index")));
    Ok(groups)
}
