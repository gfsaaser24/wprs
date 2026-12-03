//! template.php's get_query_template() family and template-loader.php's
//! conditional order, for classic themes. The candidate lists are built by
//! pure functions so they can be checked against the PHP source branch by
//! branch; the request-facing functions gather their inputs from the query.
use super::Active;
use crate::{ThemeContext, ThemeError};
use wprs_hooks::apply_filters;
use wprs_php::{Key, PhpArray, Value, functions::urldecode};
use wprs_query::wp_query::{QueriedObject, WpQuery, get_queried_object, post_field};

fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

/// PHP empty() for a string: "" and "0".
fn empty(value: &[u8]) -> bool {
    value.is_empty() || value == b"0"
}

fn cat(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

/// get_query_template: `preg_replace( '|[^a-z0-9-]+|', '', $type )`.
pub fn sanitize_type(kind: &str) -> String {
    kind.chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '-')
        .collect()
}

/// wp_normalize_path(), as proven in `wprs_php::functions_php`.
pub fn normalize_path(path: &[u8]) -> Vec<u8> {
    wprs_php::functions_php::wp_normalize_path(path)
}

/// functions.php::validate_file( $file ) without an allow list: 0 when
/// valid, 1 for a `../` traversal, 2 for a Windows drive path.
pub fn validate_file(file: &[u8]) -> i32 {
    wprs_php::functions_php::validate_file(file, &[])
}

/// get_archive_template: the non-empty `post_type` query values.
pub fn archive_templates(post_types: &[Vec<u8>]) -> Vec<Vec<u8>> {
    let mut templates = Vec::new();
    if let [post_type] = post_types {
        templates.push(cat(&[b"archive-", post_type, b".php"]));
    }
    templates.push(b"archive.php".to_vec());
    templates
}

/// get_author_template: the queried user's nicename and ID.
pub fn author_templates(author: Option<(&[u8], i64)>) -> Vec<Vec<u8>> {
    let mut templates = Vec::new();
    if let Some((nicename, id)) = author {
        templates.push(cat(&[b"author-", nicename, b".php"]));
        templates.push(format!("author-{id}.php").into_bytes());
    }
    templates.push(b"author.php".to_vec());
    templates
}

/// get_category_template / get_tag_template: `{kind}-{slug}` (decoded slug
/// first when it differs) and `{kind}-{term_id}`, then `{kind}.php`.
pub fn term_templates(kind: &str, term: Option<(&[u8], &[u8])>) -> Vec<Vec<u8>> {
    let kind = kind.as_bytes();
    let mut templates = Vec::new();
    if let Some((slug, term_id)) = term
        && !empty(slug)
    {
        let decoded = urldecode(slug);
        if decoded != slug {
            templates.push(cat(&[kind, b"-", &decoded, b".php"]));
        }
        templates.push(cat(&[kind, b"-", slug, b".php"]));
        templates.push(cat(&[kind, b"-", term_id, b".php"]));
    }
    templates.push(cat(&[kind, b".php"]));
    templates
}

/// get_taxonomy_template: the queried term's taxonomy, slug and ID.
pub fn taxonomy_templates(term: Option<(&[u8], &[u8], &[u8])>) -> Vec<Vec<u8>> {
    let mut templates = Vec::new();
    if let Some((taxonomy, slug, term_id)) = term
        && !empty(slug)
    {
        let prefix = cat(&[b"taxonomy-", taxonomy]);
        let decoded = urldecode(slug);
        if decoded != slug {
            templates.push(cat(&[&prefix, b"-", &decoded, b".php"]));
        }
        templates.push(cat(&[&prefix, b"-", slug, b".php"]));
        templates.push(cat(&[&prefix, b"-", term_id, b".php"]));
        templates.push(cat(&[&prefix, b".php"]));
    }
    templates.push(b"taxonomy.php".to_vec());
    templates
}

/// get_page_template: the page template slug, `page-{pagename}` (decoded
/// first when it differs and is a valid file), `page-{id}`, `page.php`.
/// `pagename` is the query var, or the queried post's name when the var is
/// empty and a post is queried.
pub fn page_templates(template: &[u8], pagename: &[u8], id: i64) -> Vec<Vec<u8>> {
    let mut templates = Vec::new();
    if !empty(template) && validate_file(template) == 0 {
        templates.push(template.to_vec());
    }
    if !empty(pagename) {
        let decoded = urldecode(pagename);
        if decoded != pagename && validate_file(&decoded) == 0 {
            templates.push(cat(&[b"page-", &decoded, b".php"]));
        }
        templates.push(cat(&[b"page-", pagename, b".php"]));
    }
    if id != 0 {
        templates.push(format!("page-{id}.php").into_bytes());
    }
    templates.push(b"page.php".to_vec());
    templates
}

/// The queried post as get_single_template reads it.
pub struct SingleObject<'a> {
    pub post_type: &'a [u8],
    pub post_name: &'a [u8],
    /// get_page_template_slug( $object ).
    pub template: &'a [u8],
}

/// get_single_template.
pub fn single_templates(object: Option<SingleObject<'_>>) -> Vec<Vec<u8>> {
    let mut templates = Vec::new();
    if let Some(object) = object
        && !empty(object.post_type)
    {
        if !empty(object.template) && validate_file(object.template) == 0 {
            templates.push(object.template.to_vec());
        }
        let decoded = urldecode(object.post_name);
        if decoded != object.post_name {
            templates.push(cat(&[
                b"single-",
                object.post_type,
                b"-",
                &decoded,
                b".php",
            ]));
        }
        templates.push(cat(&[
            b"single-",
            object.post_type,
            b"-",
            object.post_name,
            b".php",
        ]));
        templates.push(cat(&[b"single-", object.post_type, b".php"]));
    }
    templates.push(b"single.php".to_vec());
    templates
}

/// get_embed_template: the queried post's type and post format.
pub fn embed_templates(object: Option<(&[u8], &[u8])>) -> Vec<Vec<u8>> {
    let mut templates = Vec::new();
    if let Some((post_type, format)) = object
        && !empty(post_type)
    {
        if !empty(format) {
            templates.push(cat(&[b"embed-", post_type, b"-", format, b".php"]));
        }
        templates.push(cat(&[b"embed-", post_type, b".php"]));
    }
    templates.push(b"embed.php".to_vec());
    templates
}

/// get_attachment_template: the queried attachment's MIME type.
pub fn attachment_templates(mime: Option<&[u8]>) -> Vec<Vec<u8>> {
    let mut templates = Vec::new();
    if let Some(mime) = mime {
        // list( $type, $subtype ) = explode( '/', $mime ) keeps two parts.
        let mut parts = mime.split(|c| *c == b'/');
        let kind = parts.next().unwrap_or_default();
        let subtype = parts.next().unwrap_or_default();
        if !empty(subtype) {
            templates.push(cat(&[kind, b"-", subtype, b".php"]));
            templates.push(cat(&[subtype, b".php"]));
        }
        templates.push(cat(&[kind, b".php"]));
    }
    templates.push(b"attachment.php".to_vec());
    templates
}

/// Where locate_template() found a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Stylesheet,
    Template,
    Compat,
}

/// A template name as file_exists() resolves it under a directory: empty
/// and `.` segments vanish. `..` segments depend on the real file system
/// and refuse; a trailing slash never names a file.
fn relative_name(name: &[u8]) -> Result<Option<Vec<u8>>, ThemeError> {
    let normalized = normalize_path(name);
    if normalized.ends_with(b"/") {
        return Ok(None);
    }
    let mut segments = Vec::new();
    for segment in normalized.split(|c| *c == b'/') {
        match segment {
            b"" | b"." => {}
            b".." => {
                return unsupported(format!(
                    "template names with `..` segments: {}",
                    String::from_utf8_lossy(name)
                ));
            }
            segment => segments.push(segment),
        }
    }
    let name = segments.join(&b'/');
    // Non-PHP names are looked up like any other file; a theme that does
    // not declare its shipped files refuses them (locate_template()).
    Ok(Some(name))
}

/// locate_template's search over the stylesheet directory, the template
/// directory of a child theme and theme-compat. Empty names are skipped.
pub fn locate(
    names: &[Vec<u8>],
    stylesheet: impl Fn(&[u8]) -> bool,
    template: Option<impl Fn(&[u8]) -> bool>,
    compat: impl Fn(&[u8]) -> bool,
) -> Result<Option<(Origin, Vec<u8>)>, ThemeError> {
    for name in names {
        if empty(name) {
            continue;
        }
        let Some(relative) = relative_name(name)? else {
            continue;
        };
        if stylesheet(&relative) {
            return Ok(Some((Origin::Stylesheet, relative)));
        }
        if let Some(template) = &template
            && template(&relative)
        {
            return Ok(Some((Origin::Template, relative)));
        }
        if compat(&relative) {
            return Ok(Some((Origin::Compat, relative)));
        }
    }
    Ok(None)
}

/// realpath() of a template path: `.`/empty segments removed. Paths with
/// `..` segments or relative paths depend on the file system and refuse.
pub fn realpath(path: &[u8]) -> Result<Option<Vec<u8>>, ThemeError> {
    if path.is_empty() {
        return Ok(None);
    }
    if !path.starts_with(b"/") {
        return unsupported("relative template paths");
    }
    let mut out = Vec::with_capacity(path.len());
    for segment in path.split(|c| *c == b'/') {
        match segment {
            b"" | b"." => {}
            b".." => return unsupported("template paths with `..` segments"),
            segment => {
                out.push(b'/');
                out.extend_from_slice(segment);
            }
        }
    }
    if !(out.ends_with(b".php") || out.ends_with(b".html")) {
        return Ok(None);
    }
    Ok(Some(out))
}

/// template-loader.php's conditional tags, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tag {
    Embed,
    NotFound,
    Search,
    FrontPage,
    Home,
    PrivacyPolicy,
    PostTypeArchive,
    Tax,
    Attachment,
    Single,
    Page,
    Singular,
    Category,
    PostTag,
    Author,
    Date,
    Archive,
}

pub const TAG_ORDER: [Tag; 17] = [
    Tag::Embed,
    Tag::NotFound,
    Tag::Search,
    Tag::FrontPage,
    Tag::Home,
    Tag::PrivacyPolicy,
    Tag::PostTypeArchive,
    Tag::Tax,
    Tag::Attachment,
    Tag::Single,
    Tag::Page,
    Tag::Singular,
    Tag::Category,
    Tag::PostTag,
    Tag::Author,
    Tag::Date,
    Tag::Archive,
];

impl Tag {
    /// The conditional tag's value for the main query.
    pub fn holds(self, flags: &wprs_query::wp_query::Flags, front_page: bool) -> bool {
        match self {
            Self::Embed => flags.is_embed,
            Self::NotFound => flags.is_404,
            Self::Search => flags.is_search,
            Self::FrontPage => front_page,
            Self::Home => flags.is_home,
            Self::PrivacyPolicy => flags.is_privacy_policy,
            Self::PostTypeArchive => flags.is_post_type_archive,
            Self::Tax => flags.is_tax,
            Self::Attachment => flags.is_attachment,
            Self::Single => flags.is_single,
            Self::Page => flags.is_page,
            Self::Singular => flags.is_singular,
            Self::Category => flags.is_category,
            Self::PostTag => flags.is_tag,
            Self::Author => flags.is_author,
            Self::Date => flags.is_date,
            Self::Archive => flags.is_archive,
        }
    }
}

fn names_value(names: &[Vec<u8>]) -> Value {
    let mut array = PhpArray::new();
    for (index, name) in names.iter().enumerate() {
        array.insert(Key::Int(index as i64), Value::String(name.clone()));
    }
    Value::Array(array)
}

fn template_names(value: Value) -> Result<Vec<Vec<u8>>, ThemeError> {
    let Value::Array(array) = value else {
        return unsupported("non-array template hierarchy filter results");
    };
    array
        .iter()
        .map(|(_, value)| match value {
            Value::String(s) => Ok(s.clone()),
            Value::Int(n) => Ok(n.to_string().into_bytes()),
            Value::Null | Value::Bool(false) => Ok(Vec::new()),
            _ => unsupported("non-string template hierarchy entries"),
        })
        .collect()
}

/// A filtered template path: a string, or empty for no template.
fn template_path(value: Value) -> Result<Vec<u8>, ThemeError> {
    match value {
        Value::String(s) => Ok(s),
        Value::Null | Value::Bool(false) => Ok(Vec::new()),
        _ => unsupported("non-string template filter results"),
    }
}

/// get_query_template( $type, $templates ).
pub fn get_query_template<C: ThemeContext>(
    ctx: &mut C,
    active: Active<C>,
    kind: &str,
    templates: Vec<Vec<u8>>,
) -> Result<Vec<u8>, ThemeError> {
    let kind = sanitize_type(kind);
    let templates = if templates.is_empty() {
        vec![format!("{kind}.php").into_bytes()]
    } else {
        templates
    };
    let filtered = apply_filters(
        ctx,
        &format!("{kind}_template_hierarchy"),
        names_value(&templates),
        &[],
    );
    super::take_hook_error(ctx)?;
    let templates = template_names(filtered)?;
    let located = super::locate_template(ctx, active, &templates)?;
    let template = located.map_or_else(Vec::new, |located| located.path(ctx));
    // locate_block_template() returns early without block-templates support.
    if ctx
        .theme_state()
        .classic
        .supports
        .iter()
        .any(|(feature, _)| feature == "block-templates")
    {
        return unsupported("block templates in classic themes");
    }
    let filtered = apply_filters(
        ctx,
        &format!("{kind}_template"),
        Value::String(template),
        &[Value::String(kind.into_bytes()), names_value(&templates)],
    );
    super::take_hook_error(ctx)?;
    template_path(filtered)
}

fn field<'a>(row: &'a wprs_query::Row, name: &str) -> &'a [u8] {
    post_field(row, name).unwrap_or_default()
}

fn query_var(query: &WpQuery, name: &str) -> Option<Value> {
    query
        .vars
        .get(&Key::from_bytes(name.as_bytes().to_vec()))
        .cloned()
}

/// get_page_template_slug( $post ): the `_wp_page_template` meta value,
/// empty for none or `default`.
fn page_template_slug<C: ThemeContext>(ctx: &mut C, post_id: i64) -> Result<Vec<u8>, ThemeError> {
    if ctx.hooks().has("get_post_metadata", None, None).to_bool() {
        return unsupported("get_post_metadata callbacks");
    }
    let Some(value) = wprs_query::cache::get_meta_single(
        ctx,
        wprs_query::cache::MetaGroup::Post,
        post_id,
        b"_wp_page_template",
    )?
    else {
        return Ok(Vec::new());
    };
    match wprs_php::storage::decode_stored(&value) {
        Value::String(s) if !empty(&s) && s != b"default" => Ok(s),
        Value::String(_) => Ok(Vec::new()),
        value if !value.to_bool() => Ok(Vec::new()),
        _ => unsupported("non-string page template meta"),
    }
}

fn post_row_id(row: &wprs_query::Row) -> i64 {
    wprs_query::wp_query::post_id(row)
}

/// The template getter for one conditional tag.
fn get_template<C: ThemeContext>(
    ctx: &mut C,
    active: Active<C>,
    main: &WpQuery,
    queried: &mut Option<(Option<QueriedObject>, i64)>,
    tag: Tag,
) -> Result<Vec<u8>, ThemeError> {
    let mut queried_object = |ctx: &mut C| -> Result<(Option<QueriedObject>, i64), ThemeError> {
        if queried.is_none() {
            *queried = Some(get_queried_object(ctx, main)?);
        }
        Ok(queried.clone().expect("queried object"))
    };
    let (kind, templates) = match tag {
        Tag::Embed => return unsupported("classic embed templates"),
        Tag::NotFound => ("404", Vec::new()),
        Tag::Search => ("search", Vec::new()),
        Tag::FrontPage => ("frontpage", vec![b"front-page.php".to_vec()]),
        Tag::Home => ("home", vec![b"home.php".to_vec(), b"index.php".to_vec()]),
        Tag::PrivacyPolicy => ("privacypolicy", vec![b"privacy-policy.php".to_vec()]),
        Tag::PostTypeArchive => {
            // get_post_type_archive_template: '' unless the post type has an archive.
            let post_type = match query_var(main, "post_type") {
                Some(Value::Array(types)) => types.iter().next().map(|(_, v)| v.clone()),
                other => other,
            };
            let has_archive = match post_type {
                Some(Value::String(name)) => {
                    wprs_model::registry::post_type(&name).is_some_and(|t| t.has_archive)
                }
                _ => false,
            };
            if !has_archive {
                return Ok(Vec::new());
            }
            return archive(ctx, active, main);
        }
        Tag::Tax => {
            let (object, _) = queried_object(ctx)?;
            let names = match &object {
                Some(QueriedObject::Term(term)) => taxonomy_templates(Some((
                    field(term, "taxonomy"),
                    field(term, "slug"),
                    field(term, "term_id"),
                ))),
                _ => taxonomy_templates(None),
            };
            ("taxonomy", names)
        }
        Tag::Attachment => {
            let (object, _) = queried_object(ctx)?;
            let names = match &object {
                Some(QueriedObject::Post(post)) => {
                    attachment_templates(Some(field(post, "post_mime_type")))
                }
                Some(_) => return unsupported("non-post attachment queried object"),
                None => attachment_templates(None),
            };
            ("attachment", names)
        }
        Tag::Single => {
            let (object, _) = queried_object(ctx)?;
            let names = match &object {
                Some(QueriedObject::Post(post)) => {
                    let template = page_template_slug(ctx, post_row_id(post))?;
                    single_templates(Some(SingleObject {
                        post_type: field(post, "post_type"),
                        post_name: field(post, "post_name"),
                        template: &template,
                    }))
                }
                _ => single_templates(None),
            };
            ("single", names)
        }
        Tag::Page => {
            let (object, id) = queried_object(ctx)?;
            // get_page_template_slug() of the global $post.
            let template = match main.posts.first() {
                Some(post) => page_template_slug(ctx, post_row_id(post))?,
                None => Vec::new(),
            };
            let mut pagename = match query_var(main, "pagename") {
                Some(Value::String(s)) => s,
                None | Some(Value::Null) => Vec::new(),
                Some(_) => return unsupported("non-string pagename query var"),
            };
            if empty(&pagename)
                && id != 0
                && let Some(QueriedObject::Post(post)) = &object
            {
                pagename = field(post, "post_name").to_vec();
            }
            ("page", page_templates(&template, &pagename, id))
        }
        Tag::Singular => ("singular", Vec::new()),
        Tag::Category | Tag::PostTag => {
            let (object, _) = queried_object(ctx)?;
            let kind = if tag == Tag::Category {
                "category"
            } else {
                "tag"
            };
            let names = match &object {
                Some(QueriedObject::Term(term)) => {
                    term_templates(kind, Some((field(term, "slug"), field(term, "term_id"))))
                }
                _ => term_templates(kind, None),
            };
            (kind, names)
        }
        Tag::Author => {
            let (object, _) = queried_object(ctx)?;
            let names = match object {
                Some(QueriedObject::User(id)) => {
                    let prefix = ctx.table_prefix();
                    let rows = ctx.query_column(&format!(
                        "SELECT user_nicename FROM {prefix}users WHERE ID = {id} LIMIT 1"
                    ))?;
                    let nicename = rows.into_iter().next().unwrap_or_default();
                    author_templates(Some((&nicename, id)))
                }
                _ => author_templates(None),
            };
            ("author", names)
        }
        Tag::Date => ("date", Vec::new()),
        Tag::Archive => return archive(ctx, active, main),
    };
    get_query_template(ctx, active, kind, templates)
}

/// get_archive_template.
fn archive<C: ThemeContext>(
    ctx: &mut C,
    active: Active<C>,
    main: &WpQuery,
) -> Result<Vec<u8>, ThemeError> {
    // array_filter( (array) get_query_var( 'post_type' ) ).
    let values = match query_var(main, "post_type") {
        Some(Value::Array(types)) => types.iter().map(|(_, v)| v.clone()).collect(),
        Some(value) => vec![value],
        None => Vec::new(),
    };
    let mut post_types = Vec::new();
    for value in values.into_iter().filter(Value::to_bool) {
        match value {
            Value::String(s) => post_types.push(s),
            _ => return unsupported("non-string post_type query var"),
        }
    }
    get_query_template(ctx, active, "archive", archive_templates(&post_types))
}

/// template-loader.php: the first truthy getter result among the true
/// conditional tags, else get_index_template(), through `template_include`.
/// Returns the template path to include (empty for none).
pub fn template_loader<C: ThemeContext>(
    ctx: &mut C,
    active: Active<C>,
    main: &WpQuery,
) -> Result<Option<Vec<u8>>, ThemeError> {
    let (object, id) = get_queried_object(ctx, main)?;
    let front_page = crate::page::is_front_page(ctx, main, &object)?;
    let mut queried = Some((object, id));
    let mut template = Vec::new();
    for tag in TAG_ORDER {
        if tag.holds(&main.flags, front_page) {
            template = get_template(ctx, active, main, &mut queried, tag)?;
        }
        if Value::String(template.clone()).to_bool() {
            if tag == Tag::Attachment {
                ctx.hooks().remove("the_content", "prepend_attachment", 10);
            }
            break;
        }
    }
    if !Value::String(template.clone()).to_bool() {
        template = get_query_template(ctx, active, "index", Vec::new())?;
    }
    let filtered = apply_filters(ctx, "template_include", Value::String(template), &[]);
    super::take_hook_error(ctx)?;
    match filtered {
        Value::String(path) => Ok(Some(path)),
        Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::Array(_) => {
            // Not stringy: nothing is included.
            Ok(None)
        }
        Value::Object { .. } => unsupported("object template_include results"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[Vec<u8>]) -> Vec<String> {
        list.iter()
            .map(|n| String::from_utf8_lossy(n).into_owned())
            .collect()
    }

    #[test]
    fn sanitize_type_keeps_lowercase_digits_and_dashes() {
        assert_eq!(sanitize_type("frontpage"), "frontpage");
        assert_eq!(sanitize_type("Front_Page"), "rontage");
        assert_eq!(sanitize_type("404"), "404");
        assert_eq!(sanitize_type("a b/c-d"), "abc-d");
    }

    #[test]
    fn validate_file_matches_functions_php() {
        assert_eq!(validate_file(b""), 0);
        assert_eq!(validate_file(b"templates/full.php"), 0);
        assert_eq!(validate_file(b"../"), 1);
        assert_eq!(validate_file(b"a/../b.php"), 1);
        assert_eq!(validate_file(b"../../x"), 1);
        // A single `../` at the very end is allowed.
        assert_eq!(validate_file(b"dir/../"), 0);
        assert_eq!(validate_file(b"dir\\..\\x"), 1);
        assert_eq!(validate_file(b"C:/x.php"), 2);
        assert_eq!(validate_file(b"c:\\x.php"), 2);
        // A leading slash is not checked.
        assert_eq!(validate_file(b"/etc/x.php"), 0);
    }

    #[test]
    fn normalize_path_collapses_slashes_after_the_first_character() {
        assert_eq!(normalize_path(b"//a//b\\c"), b"//a/b/c".to_vec());
        assert_eq!(normalize_path(b"///a"), b"//a".to_vec());
        assert_eq!(normalize_path(b"c:\\x"), b"C:/x".to_vec());
    }

    #[test]
    fn archive_templates_name_a_single_post_type() {
        assert_eq!(names(&archive_templates(&[])), ["archive.php"]);
        assert_eq!(
            names(&archive_templates(&[b"book".to_vec()])),
            ["archive-book.php", "archive.php"]
        );
        assert_eq!(
            names(&archive_templates(&[b"a".to_vec(), b"b".to_vec()])),
            ["archive.php"]
        );
    }

    #[test]
    fn author_templates_use_nicename_then_id() {
        assert_eq!(
            names(&author_templates(Some((b"admin", 1)))),
            ["author-admin.php", "author-1.php", "author.php"]
        );
        assert_eq!(names(&author_templates(None)), ["author.php"]);
    }

    #[test]
    fn term_templates_add_the_decoded_slug_first() {
        assert_eq!(
            names(&term_templates("category", Some((b"news", b"3")))),
            ["category-news.php", "category-3.php", "category.php"]
        );
        assert_eq!(
            names(&term_templates("tag", Some((b"caf%c3%a9", b"7")))),
            [
                "tag-caf\u{e9}.php",
                "tag-caf%c3%a9.php",
                "tag-7.php",
                "tag.php"
            ]
        );
        // empty( '0' ).
        assert_eq!(
            names(&term_templates("category", Some((b"0", b"9")))),
            ["category.php"]
        );
        assert_eq!(names(&term_templates("tag", None)), ["tag.php"]);
    }

    #[test]
    fn taxonomy_templates_include_the_taxonomy_fallback() {
        assert_eq!(
            names(&taxonomy_templates(Some((b"genre", b"jazz", b"12")))),
            [
                "taxonomy-genre-jazz.php",
                "taxonomy-genre-12.php",
                "taxonomy-genre.php",
                "taxonomy.php"
            ]
        );
        // The taxonomy-specific fallback needs a slug.
        assert_eq!(
            names(&taxonomy_templates(Some((b"genre", b"", b"12")))),
            ["taxonomy.php"]
        );
    }

    #[test]
    fn page_templates_follow_get_page_template() {
        assert_eq!(
            names(&page_templates(b"", b"about", 2)),
            ["page-about.php", "page-2.php", "page.php"]
        );
        assert_eq!(
            names(&page_templates(b"templates/full.php", b"parent/child", 5)),
            [
                "templates/full.php",
                "page-parent/child.php",
                "page-5.php",
                "page.php"
            ]
        );
        // An invalid custom template is dropped.
        assert_eq!(names(&page_templates(b"../x.php", b"", 0)), ["page.php"]);
        // A decoded name with a traversal is dropped; the raw one stays.
        assert_eq!(
            names(&page_templates(b"", b"%2e%2e%2fa%2fb", 0)),
            ["page-%2e%2e%2fa%2fb.php", "page.php"]
        );
        assert_eq!(
            names(&page_templates(b"", b"a+b", 0)),
            ["page-a b.php", "page-a+b.php", "page.php"]
        );
    }

    #[test]
    fn single_templates_follow_get_single_template() {
        assert_eq!(
            names(&single_templates(Some(SingleObject {
                post_type: b"post",
                post_name: b"hello-world",
                template: b"",
            }))),
            [
                "single-post-hello-world.php",
                "single-post.php",
                "single.php"
            ]
        );
        assert_eq!(
            names(&single_templates(Some(SingleObject {
                post_type: b"post",
                post_name: b"",
                template: b"tpl/wide.php",
            }))),
            [
                "tpl/wide.php",
                "single-post-.php",
                "single-post.php",
                "single.php"
            ]
        );
        assert_eq!(names(&single_templates(None)), ["single.php"]);
    }

    #[test]
    fn attachment_templates_split_the_mime_type() {
        assert_eq!(
            names(&attachment_templates(Some(b"image/jpeg"))),
            ["image-jpeg.php", "jpeg.php", "image.php", "attachment.php"]
        );
        assert_eq!(
            names(&attachment_templates(Some(b"a/b/c"))),
            ["a-b.php", "b.php", "a.php", "attachment.php"]
        );
        assert_eq!(
            names(&attachment_templates(Some(b"text"))),
            ["text.php", "attachment.php"]
        );
        assert_eq!(
            names(&attachment_templates(Some(b""))),
            [".php", "attachment.php"]
        );
        assert_eq!(names(&attachment_templates(None)), ["attachment.php"]);
    }

    #[test]
    fn embed_templates_use_the_post_format() {
        assert_eq!(
            names(&embed_templates(Some((b"post", b"gallery")))),
            ["embed-post-gallery.php", "embed-post.php", "embed.php"]
        );
        assert_eq!(
            names(&embed_templates(Some((b"page", b"")))),
            ["embed-page.php", "embed.php"]
        );
    }

    fn set(list: &'static [&'static str]) -> impl Fn(&[u8]) -> bool {
        move |name| list.iter().any(|known| known.as_bytes() == name)
    }

    #[test]
    fn locate_prefers_the_child_then_parent_then_compat() {
        let child = set(&["single.php"]);
        let parent = set(&["single.php", "page.php", "index.php"]);
        let compat = set(&["header.php"]);
        let list = |items: &[&str]| {
            items
                .iter()
                .map(|s| s.as_bytes().to_vec())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            locate(&list(&["single.php"]), &child, Some(&parent), &compat).unwrap(),
            Some((Origin::Stylesheet, b"single.php".to_vec()))
        );
        assert_eq!(
            locate(
                &list(&["page-2.php", "page.php"]),
                &child,
                Some(&parent),
                &compat
            )
            .unwrap(),
            Some((Origin::Template, b"page.php".to_vec()))
        );
        // Without a child theme the template directory is not searched.
        assert_eq!(
            locate(
                &list(&["page.php"]),
                &child,
                None::<&dyn Fn(&[u8]) -> bool>,
                &compat
            )
            .unwrap(),
            None
        );
        assert_eq!(
            locate(&list(&["header.php"]), &child, Some(&parent), &compat).unwrap(),
            Some((Origin::Compat, b"header.php".to_vec()))
        );
        // Empty names are skipped; doubled and leading slashes resolve.
        assert_eq!(
            locate(
                &list(&["", "0", "/single.php"]),
                &child,
                Some(&parent),
                &compat
            )
            .unwrap(),
            Some((Origin::Stylesheet, b"single.php".to_vec()))
        );
        assert!(locate(&list(&["x/../single.php"]), &child, Some(&parent), &compat).is_err());
        // A non-PHP name no theme ships is not found (locate_template()
        // refuses it for themes that do not declare their files).
        assert_eq!(
            locate(&list(&["index.html"]), &child, Some(&parent), &compat).unwrap(),
            None
        );
    }

    #[test]
    fn realpath_normalizes_or_refuses() {
        assert_eq!(
            realpath(b"/w/wp-content/themes/t//./single.php").unwrap(),
            Some(b"/w/wp-content/themes/t/single.php".to_vec())
        );
        assert_eq!(realpath(b"").unwrap(), None);
        assert_eq!(realpath(b"/w/style.css").unwrap(), None);
        assert!(realpath(b"/w/../x.php").is_err());
        assert!(realpath(b"x.php").is_err());
    }

    #[test]
    fn tag_order_matches_template_loader() {
        use wprs_query::wp_query::Flags;
        // A static front page is a page: front-page beats page.
        let flags = Flags {
            is_page: true,
            is_singular: true,
            ..Flags::default()
        };
        let held: Vec<Tag> = TAG_ORDER
            .into_iter()
            .filter(|tag| tag.holds(&flags, true))
            .collect();
        assert_eq!(held, [Tag::FrontPage, Tag::Page, Tag::Singular]);
        // A category archive tries category before archive; tax is not a category.
        let flags = Flags {
            is_category: true,
            is_archive: true,
            ..Flags::default()
        };
        let held: Vec<Tag> = TAG_ORDER
            .into_iter()
            .filter(|tag| tag.holds(&flags, false))
            .collect();
        assert_eq!(held, [Tag::Category, Tag::Archive]);
        // 404 precedes search.
        let flags = Flags {
            is_404: true,
            is_search: true,
            ..Flags::default()
        };
        assert_eq!(
            TAG_ORDER.into_iter().find(|tag| tag.holds(&flags, false)),
            Some(Tag::NotFound)
        );
    }
}
