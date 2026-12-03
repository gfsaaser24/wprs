//! WP_REST_Templates_Controller::get_template_fallback (`/wp/v2/templates/lookup`)
//! for the active bundled theme's template files, with resolve_pattern_blocks.
use crate::url::rest_url;
use crate::{
    Links, Outcome, RestContext, RestError, RestErrorResponse, RestResponse, add_link, assoc, can,
    require_unhooked, text, unsupported,
};
use wprs_blocks::Block;
use wprs_php::{Key, PhpArray, Value};

/// get_post_types() and get_taxonomies() names, in registration order.
const POST_TYPES: &[&str] = &[
    "post",
    "page",
    "attachment",
    "revision",
    "nav_menu_item",
    "custom_css",
    "customize_changeset",
    "oembed_cache",
    "user_request",
    "wp_block",
    "wp_template",
    "wp_template_part",
    "wp_global_styles",
    "wp_navigation",
    "wp_font_family",
    "wp_font_face",
];
const TAXONOMIES: &[&str] = &[
    "category",
    "post_tag",
    "nav_menu",
    "link_category",
    "post_format",
    "wp_theme",
    "wp_template_part_area",
    "wp_pattern_category",
];
const VALID_TYPES: &[&str] = &[
    "404",
    "archive",
    "attachment",
    "author",
    "category",
    "date",
    "embed",
    "frontpage",
    "home",
    "index",
    "page",
    "paged",
    "privacypolicy",
    "search",
    "single",
    "singular",
    "tag",
    "taxonomy",
];

/// get_template_hierarchy( $slug, $is_custom, $template_prefix ).
pub(crate) fn template_hierarchy<C: RestContext>(
    ctx: &mut C,
    slug: &str,
    is_custom: bool,
    prefix: &str,
) -> Result<Vec<String>, RestError> {
    let filtered =
        |ctx: &mut C, kind: &str, items: Vec<String>| -> Result<Vec<String>, RestError> {
            require_unhooked(ctx, &format!("{kind}_template_hierarchy"))?;
            Ok(items)
        };
    if slug == "index" {
        return filtered(ctx, "index", vec!["index".into()]);
    }
    if is_custom {
        return filtered(
            ctx,
            "page",
            vec!["page".into(), "singular".into(), "index".into()],
        );
    }
    if slug == "front-page" {
        return filtered(
            ctx,
            "frontpage",
            vec!["front-page".into(), "home".into(), "index".into()],
        );
    }
    let mut hierarchy = vec![slug.to_string()];
    if !prefix.is_empty() {
        let kind = prefix.split('-').next().unwrap_or_default();
        if prefix != slug && prefix != kind {
            hierarchy.push(prefix.into());
        }
        if slug != kind {
            hierarchy.push(kind.into());
        }
    } else if let Some((kind, rest)) = slug.split_once('-')
        && matches!(kind, "author" | "category" | "archive" | "tag" | "page")
        && !rest.is_empty()
    {
        hierarchy.push(kind.into());
    } else if let Some((kind, rest)) = slug.split_once('-')
        && matches!(kind, "taxonomy" | "single")
        && !rest.is_empty()
    {
        let items = if kind == "single" {
            POST_TYPES
        } else {
            TAXONOMIES
        };
        for item in items {
            if !rest.starts_with(item) {
                continue;
            }
            if rest == *item {
                hierarchy.push(kind.into());
                break;
            }
            if rest.len() > item.len() + 1 {
                hierarchy.push(format!("{kind}-{item}"));
                hierarchy.push(kind.into());
                break;
            }
        }
    }
    if ["author", "taxonomy", "category", "tag"]
        .iter()
        .any(|p| slug.starts_with(p))
        || slug == "date"
    {
        hierarchy.push("archive".into());
    }
    if slug == "attachment" {
        hierarchy.push("single".into());
    }
    if slug.starts_with("single") || slug.starts_with("page") || slug == "attachment" {
        hierarchy.push("singular".into());
    }
    hierarchy.push("index".into());
    let source = if prefix.is_empty() { slug } else { prefix };
    let kind = source.split('-').next().unwrap_or_default();
    if VALID_TYPES.contains(&kind) {
        return filtered(ctx, kind, hierarchy);
    }
    Ok(hierarchy)
}

/// get_items_permissions_check / get_item_permissions_check.
pub(crate) fn read_permission<C: RestContext>(
    ctx: &mut C,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    if can(ctx, b"edit_posts", &[])? {
        return Ok(Ok(()));
    }
    for name in crate::discovery::show_in_rest_types() {
        let Some(args) = crate::type_objects::post_type_args(name) else {
            return unsupported(format!("post type caps of {name}"));
        };
        let cap = crate::type_objects::edit_posts_cap(args);
        if can(ctx, cap.as_bytes(), &[])? {
            return Ok(Ok(()));
        }
    }
    Ok(Err(RestErrorResponse {
        code: "rest_cannot_manage_templates",
        message: "Sorry, you are not allowed to access the templates on this site.",
        status: crate::auth_required_code(ctx),
    }))
}

/// permissions_check (create, update and delete).
pub(crate) fn manage_permission<C: RestContext>(
    ctx: &mut C,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    if !can(ctx, b"edit_theme_options", &[])? {
        return Ok(Err(RestErrorResponse {
            code: "rest_cannot_manage_templates",
            message: "Sorry, you are not allowed to access the templates on this site.",
            status: crate::auth_required_code(ctx),
        }));
    }
    Ok(Ok(()))
}

fn attr<'a>(block: &'a Block, name: &str) -> Option<&'a Value> {
    match &block.attrs {
        Value::Array(attrs) => attrs.get(&Key::from_bytes(name.as_bytes().to_vec())),
        _ => None,
    }
}

/// resolve_pattern_blocks( $blocks ), with its static `$inner_content` and
/// `$seen_refs` as explicit state.
pub(crate) struct PatternState {
    pub(crate) inner_content: Option<Vec<Option<Vec<u8>>>>,
    pub(crate) seen: Vec<String>,
}

pub(crate) fn resolve_pattern_blocks<C: RestContext>(
    ctx: &mut C,
    stylesheet: &str,
    theme: Option<&'static wprs_theme::bundled::Bundled>,
    mut blocks: Vec<Block>,
    state: &mut PatternState,
) -> Result<Vec<Block>, RestError> {
    let mut i = 0;
    while i < blocks.len() {
        if blocks[i].name.as_deref() == Some(b"core/pattern") {
            let slug = match attr(&blocks[i], "slug") {
                Some(value) if value.to_bool() => value.clone(),
                _ => {
                    i += 1;
                    continue;
                }
            };
            let Value::String(slug) = slug else {
                return unsupported("non-string pattern slugs");
            };
            let slug = String::from_utf8(slug)
                .map_err(|_| RestError::Unsupported("non-UTF-8 pattern slug".into()))?;
            if state.seen.contains(&slug) {
                // array_splice( $blocks, $i, 1 ) without an inner content update.
                blocks.remove(i);
                continue;
            }
            let (content, meta_owned);
            let meta: &serde_json::Value = match theme {
                Some(bundled) => {
                    let Some(c) = wprs_theme::patterns::registered_content(ctx, bundled, &slug)?
                    else {
                        i += 1;
                        continue;
                    };
                    let Some(m) = wprs_theme::patterns::theme_pattern(bundled, &slug) else {
                        return unsupported(format!("metadata of pattern {slug}"));
                    };
                    content = c;
                    m
                }
                None => {
                    let found = wprs_theme::classic::registered_block_patterns(ctx)
                        .into_iter()
                        .find(|p| p["name"].as_str() == Some(slug.as_str()));
                    let Some(m) = found else {
                        i += 1;
                        continue;
                    };
                    content = m["content"].as_str().unwrap_or_default().to_string();
                    meta_owned = m;
                    &meta_owned
                }
            };
            let trimmed = wprs_auth::pluggable::php_trim(content.as_bytes());
            // WP_Block_Patterns_Registry::get_registered() passes the content
            // through apply_block_hooks_to_content(), whose before-block
            // visitor injects the `theme` attribute into template parts.
            let mut to_insert = crate::block_patterns::inject_theme(
                wprs_blocks::Parser::new(trimmed).parse(),
                stylesheet,
            );
            if to_insert.len() == 1 {
                let mut metadata = match attr(&to_insert[0], "metadata") {
                    Some(Value::Array(m)) => m.clone(),
                    None => PhpArray::new(),
                    Some(_) => return unsupported("non-array block metadata"),
                };
                metadata.insert(
                    Key::from_bytes(b"patternName".to_vec()),
                    text(slug.as_bytes()),
                );
                for (key, pattern_key) in [
                    ("name", "title"),
                    ("description", "description"),
                    ("categories", "categories"),
                ] {
                    let from_pattern = &meta[pattern_key];
                    let value = if !from_pattern.is_null() {
                        Value::from_json(from_pattern.clone())
                    } else {
                        match metadata.get(&Key::from_bytes(key.as_bytes().to_vec())) {
                            Some(value) => value.clone(),
                            None => Value::Null,
                        }
                    };
                    if !value.to_bool() {
                        continue;
                    }
                    let sanitized = match value {
                        Value::Array(items) => {
                            let mut out = PhpArray::new();
                            for (k, item) in items.iter() {
                                out.insert(k.clone(), sanitize(ctx, item.clone())?);
                            }
                            Value::Array(out)
                        }
                        other => sanitize(ctx, other)?,
                    };
                    metadata.insert(Key::from_bytes(key.as_bytes().to_vec()), sanitized);
                }
                match &mut to_insert[0].attrs {
                    Value::Array(attrs) => {
                        attrs.insert(
                            Key::from_bytes(b"metadata".to_vec()),
                            Value::Array(metadata),
                        );
                    }
                    _ => return unsupported("non-array block attributes"),
                }
            }
            state.seen.push(slug.clone());
            let previous = state.inner_content.take();
            let to_insert = resolve_pattern_blocks(ctx, stylesheet, theme, to_insert, state)?;
            state.inner_content = previous;
            state.seen.retain(|s| s != &slug);
            let count = to_insert.len();
            blocks.splice(i..=i, to_insert);
            if let Some(inner) = state.inner_content.as_mut().filter(|c| !c.is_empty()) {
                let nulls: Vec<usize> = inner
                    .iter()
                    .enumerate()
                    .filter(|(_, chunk)| chunk.is_none())
                    .map(|(at, _)| at)
                    .collect();
                let Some(&at) = nulls.get(i) else {
                    return unsupported("pattern blocks without an inner content slot");
                };
                inner.splice(at..=at, std::iter::repeat_n(None, count));
            }
            i += count;
        } else {
            if !blocks[i].inner_blocks.is_empty() {
                let previous = state.inner_content.take();
                state.inner_content = Some(blocks[i].inner_content.clone());
                let inner = std::mem::take(&mut blocks[i].inner_blocks);
                blocks[i].inner_blocks =
                    resolve_pattern_blocks(ctx, stylesheet, theme, inner, state)?;
                blocks[i].inner_content = state.inner_content.take().unwrap_or_default();
                state.inner_content = previous;
            }
            i += 1;
        }
    }
    Ok(blocks)
}

fn sanitize<C: RestContext>(ctx: &mut C, value: Value) -> Result<Value, RestError> {
    wprs_formatting::text::sanitize_text_field(ctx, value)
        .map_err(|e| RestError::Unsupported(format!("{e:?}")))
}

/// WP_REST_Templates_Controller::get_template_fallback (the controller of
/// either route base; the fallback is always resolved as a wp_template and
/// prepared by the controller `ty`).
pub(crate) fn lookup<C: RestContext + 'static>(
    ctx: &mut C,
    ty: &TemplateType,
    q: &crate::params::Query,
) -> Outcome {
    for hook in [
        "pre_get_block_templates",
        "get_block_templates",
        "get_block_file_template",
        "hooked_block_types",
        "rest_prepare_wp_template",
        "default_template_types",
        "theme_templates",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let slug = match q.string("slug") {
        Some(slug) => String::from_utf8(slug.to_vec())
            .map_err(|_| RestError::Unsupported("non-UTF-8 template slug".into()))?,
        // has_valid_params rejected a missing slug.
        None => return unsupported("template lookups without a string slug"),
    };
    // get_template_hierarchy( $request['slug'], $request['is_custom'], $request['template_prefix'] ).
    let is_custom = q.bool("is_custom").unwrap_or(false);
    let prefix = match q.string("template_prefix") {
        Some(prefix) => String::from_utf8(prefix.to_vec())
            .map_err(|_| RestError::Unsupported("non-UTF-8 template prefix".into()))?,
        None => String::new(),
    };
    // ! empty( $template_prefix ): '0' is empty in PHP.
    let prefix = if prefix == "0" { String::new() } else { prefix };
    let mut hierarchy = template_hierarchy(ctx, &slug, is_custom, &prefix)?;
    // do { resolve_block_template( $slug, $hierarchy, '' ) } while the
    // fallback is empty and the hierarchy is not.
    loop {
        let found = resolve_block_template(ctx, &slug, &hierarchy)?;
        hierarchy.remove(0);
        let empty = found
            .as_ref()
            .is_none_or(|t| t.content.is_empty() || t.content == "0");
        if hierarchy.is_empty() || !empty {
            return match found {
                Some(template) => prepare_template(ctx, ty, template, "view").map(Ok),
                None => Ok(Ok(RestResponse::new(Value::Object {
                    class: "stdClass".into(),
                    properties: PhpArray::new(),
                }))),
            };
        }
    }
}

/// resolve_block_template( $template_type, $template_hierarchy, '' ).
fn resolve_block_template<C: RestContext>(
    ctx: &mut C,
    template_type: &str,
    hierarchy: &[String],
) -> Result<Option<wprs_theme::block_templates::BlockTemplate>, RestError> {
    if template_type.is_empty() {
        return Ok(None);
    }
    let hierarchy: Vec<String> = if hierarchy.is_empty() {
        vec![template_type.to_string()]
    } else {
        hierarchy.to_vec()
    };
    // _strip_template_file_suffix.
    let slugs: Vec<String> = hierarchy
        .iter()
        .map(|s| {
            s.strip_suffix(".php")
                .or(s.strip_suffix(".html"))
                .unwrap_or(s)
                .to_string()
        })
        .collect();
    let query = wprs_theme::block_templates::TemplateQuery {
        slug_in: slugs.clone(),
        ..Default::default()
    };
    let mut templates =
        wprs_theme::block_templates::get_block_templates(ctx, &query, "wp_template")
            .map_err(theme_error)?;
    // array_flip( $slugs ): the last position of a repeated slug wins.
    let priority = |slug: &str| slugs.iter().rposition(|s| s == slug).unwrap_or(0);
    templates.sort_by_key(|t| priority(&t.slug));
    Ok(templates.into_iter().next())
}

/// The two WP_REST_Templates_Controller instances.
pub(crate) struct TemplateType {
    pub name: &'static str,
    pub rest_base: &'static str,
}
pub(crate) const WP_TEMPLATE: TemplateType = TemplateType {
    name: "wp_template",
    rest_base: "templates",
};
pub(crate) const WP_TEMPLATE_PART: TemplateType = TemplateType {
    name: "wp_template_part",
    rest_base: "template-parts",
};
pub(crate) const TEMPLATES_ITEM: &str =
    r#"/wp/v2/templates/(?P<id>([^\/:<>\*\?"\|]+(?:\/[^\/:<>\*\?"\|]+)?)[\/\w%-]+)"#;
pub(crate) const PARTS_ITEM: &str =
    r#"/wp/v2/template-parts/(?P<id>([^\/:<>\*\?"\|]+(?:\/[^\/:<>\*\?"\|]+)?)[\/\w%-]+)"#;

fn theme_error(error: wprs_theme::ThemeError) -> RestError {
    RestError::from(error)
}

/// The response hooks of the templates controllers.
pub(crate) fn require_unfiltered<C: RestContext>(
    ctx: &mut C,
    ty: &TemplateType,
) -> Result<(), RestError> {
    wprs_theme::block_templates::require_unfiltered(ctx).map_err(theme_error)?;
    require_unhooked(ctx, &format!("rest_prepare_{}", ty.name))?;
    require_unhooked(ctx, "rest_pre_echo_response")?;
    Ok(())
}

/// WP_REST_Templates_Controller::_sanitize_template_id.
pub(crate) fn sanitize_template_id(id: &[u8]) -> Vec<u8> {
    let id = wprs_php::functions::urldecode(id);
    let Some(last) = id.iter().rposition(|c| *c == b'/') else {
        return id;
    };
    // substr( $id, $last_slash_pos - 1, 1 ): position -1 reads the last byte.
    let before = if last == 0 {
        id.last().copied()
    } else {
        Some(id[last - 1])
    };
    if before == Some(b'/') {
        return id;
    }
    let mut out = id[..last].to_vec();
    out.push(b'/');
    out.extend_from_slice(&id[last..]);
    out
}

/// The template ID a request names: the `id` argument (a JSON or form body
/// value takes precedence over the URL), sanitized.
pub(crate) fn request_id(matched: &crate::Matched, args: &PhpArray) -> Result<String, RestError> {
    let raw = match args.get(&Key::from_bytes(b"id".to_vec())) {
        Some(Value::String(id)) => id.clone(),
        Some(_) => return unsupported("non-string template IDs"),
        None => matched.param("id").unwrap_or_default().to_vec(),
    };
    String::from_utf8(sanitize_template_id(&raw))
        .map_err(|_| RestError::Unsupported("non-UTF-8 template ID".into()))
}

fn not_found() -> RestErrorResponse {
    RestErrorResponse {
        code: "rest_template_not_found",
        message: "No templates exist with that id.",
        status: 404,
    }
}

/// WP_REST_Templates_Controller::get_items.
pub(crate) fn get_items<C: RestContext + 'static>(
    ctx: &mut C,
    ty: &TemplateType,
    q: &crate::params::Query,
) -> Outcome {
    require_unfiltered(ctx, ty)?;
    let mut query = wprs_theme::block_templates::TemplateQuery::default();
    if let Some(ids) = q.ints("wp_id") {
        query.wp_id = ids.first().copied();
    }
    let string = |name: &str| -> Result<Option<String>, RestError> {
        q.string(name)
            .map(|s| {
                String::from_utf8(s.to_vec())
                    .map_err(|_| RestError::Unsupported(format!("non-UTF-8 {name}")))
            })
            .transpose()
    };
    query.area = string("area")?;
    query.post_type = string("post_type")?;
    let templates = wprs_theme::block_templates::get_block_templates(ctx, &query, ty.name)
        .map_err(theme_error)?;
    let context = context_name(q);
    let mut items = Vec::new();
    for template in templates {
        let response = prepare_template(ctx, ty, template, context)?;
        items.push(crate::for_collection(ctx, response)?);
    }
    Ok(Ok(RestResponse::new(crate::list(items))))
}

fn context_name(q: &crate::params::Query) -> &'static str {
    if q.edit {
        "edit"
    } else if q.embed {
        "embed"
    } else {
        "view"
    }
}

/// WP_REST_Templates_Controller::get_item.
pub(crate) fn get_item<C: RestContext + 'static>(
    ctx: &mut C,
    ty: &TemplateType,
    matched: &crate::Matched,
    q: &crate::params::Query,
) -> Outcome {
    require_unfiltered(ctx, ty)?;
    let id = request_id(matched, &q.raw)?;
    let from_file = matches!(q.raw.get(&Key::from_bytes(b"source".to_vec())), Some(Value::String(s)) if s == b"theme" || s == b"plugin");
    let template = if from_file {
        wprs_theme::block_templates::get_block_file_template(ctx, &id, ty.name)
    } else {
        wprs_theme::block_templates::get_block_template(ctx, &id, ty.name)
    }
    .map_err(theme_error)?;
    let Some(template) = template else {
        return Ok(Err(not_found()));
    };
    prepare_template(ctx, ty, template, context_name(q)).map(Ok)
}

/// get_wp_templates_original_source_field.
fn original_source(template: &wprs_theme::block_templates::BlockTemplate) -> &'static str {
    let origin = template.origin.as_deref().unwrap_or("");
    if template.has_theme_file
        && (origin == "theme"
            || (origin.is_empty() && matches!(template.source.as_str(), "theme" | "custom")))
    {
        return "theme";
    }
    if origin == "plugin" {
        return "plugin";
    }
    if !template.has_theme_file && template.source == "custom" && template.author.unwrap_or(0) == 0
    {
        return "site";
    }
    "user"
}

/// get_wp_templates_author_text_field.
fn author_text<C: RestContext>(
    ctx: &mut C,
    template: &wprs_theme::block_templates::BlockTemplate,
) -> Result<Vec<u8>, RestError> {
    match original_source(template) {
        "theme" => {
            // wp_get_theme( $template->theme )->get( 'Name' ): the active
            // theme or another bundled one (their headers are compiled in).
            let name = if let Some(theme) = wprs_theme::bundled::by_stylesheet(&template.theme) {
                wprs_theme::theme_info::file_header(theme, "Name")
            } else if let Some(classic) = wprs_theme::classic::active(ctx)?
                && classic.stylesheet.stylesheet() == template.theme
            {
                wprs_theme::theme_info::style_header(classic.stylesheet.style_css(), "Name")
            } else {
                return unsupported("author text of a template of a theme wprs does not bundle");
            };
            Ok(if name.is_empty() {
                template.theme.clone().into_bytes()
            } else {
                name.into_bytes()
            })
        }
        "plugin" => unsupported("plugin-registered templates"),
        "site" => {
            // get_bloginfo( 'name' ).
            require_unhooked(ctx, "bloginfo")?;
            match wprs_options::get(ctx, "blogname", None)? {
                Value::String(s) => Ok(s),
                _ => unsupported("non-string blogname"),
            }
        }
        _ => {
            let author = template.author.unwrap_or(0);
            let p = ctx.table_prefix();
            let name = if author > 0 {
                ctx.query_column(&format!(
                    "SELECT display_name FROM {p}users WHERE ID = {author}"
                ))?
                .into_iter()
                .next()
            } else {
                None
            };
            Ok(name.unwrap_or_else(|| b"Unknown author".to_vec()))
        }
    }
}

/// mysql_to_rfc3339(), false (null in the response) for an empty or
/// malformed value.
fn date_or_null(date: Option<&str>) -> Value {
    match date {
        Some(date) => crate::posts::rfc3339(date.as_bytes()).unwrap_or(Value::Null),
        None => Value::Null,
    }
}

/// WP_REST_Templates_Controller::prepare_item_for_response and
/// prepare_links for a template, in a context.
pub(crate) fn prepare_template<C: RestContext + 'static>(
    ctx: &mut C,
    ty: &TemplateType,
    mut template: wprs_theme::block_templates::BlockTemplate,
    context: &str,
) -> Result<RestResponse, RestError> {
    let (stylesheet, theme) = crate::global_styles::current_theme(ctx)?;
    let blocks = wprs_blocks::Parser::new(template.content.as_bytes()).parse();
    let mut state = PatternState {
        inner_content: None,
        seen: Vec::new(),
    };
    let blocks = resolve_pattern_blocks(ctx, stylesheet, theme, blocks, &mut state)?;
    let content = wprs_blocks::serialize::blocks(&blocks)
        .map_err(|e| RestError::Unsupported(e.to_string()))?;
    template.content = String::from_utf8(content.clone())
        .map_err(|_| RestError::Unsupported("non-UTF-8 template content".into()))?;
    let rendered_title = match template.wp_id {
        Some(id) if id != 0 => {
            match wprs_hooks::apply_filters(
                ctx,
                "the_title",
                text(template.title.as_bytes()),
                &[Value::Int(id)],
            ) {
                Value::String(s) => text(&s),
                other => other,
            }
        }
        _ => text(template.title.as_bytes()),
    };
    let mut content_fields = Vec::new();
    if context != "embed" {
        content_fields.push(("raw", text(&content)));
    }
    if context == "edit" {
        let version = i64::from(wprs_blocks::render::has_blocks(&content));
        content_fields.push(("block_version", Value::Int(version)));
    }
    let mut data = vec![
        ("id", text(template.id.as_bytes())),
        ("theme", text(template.theme.as_bytes())),
        ("content", assoc(content_fields)),
        ("slug", text(template.slug.as_bytes())),
        ("source", text(template.source.as_bytes())),
        (
            "origin",
            template
                .origin
                .as_ref()
                .map_or(Value::Null, |o| text(o.as_bytes())),
        ),
        ("type", text(template.kind.as_bytes())),
        ("description", text(template.description.as_bytes())),
        (
            "title",
            assoc(vec![
                ("raw", text(template.title.as_bytes())),
                ("rendered", rendered_title),
            ]),
        ),
        ("status", text(template.status.as_bytes())),
        ("wp_id", Value::Int(template.wp_id.unwrap_or(0))),
        ("has_theme_file", Value::Bool(template.has_theme_file)),
    ];
    // filter_response_by_context drops what the controller's schema lacks:
    // the parts controller has no is_custom (nor the templates one an area).
    if template.kind == "wp_template" && ty.name == "wp_template" {
        data.push(("is_custom", Value::Bool(template.is_custom)));
    }
    data.push(("author", Value::Int(template.author.unwrap_or(0))));
    if template.kind == "wp_template_part" && ty.name == "wp_template_part" {
        data.push((
            "area",
            template
                .area
                .as_ref()
                .map_or(Value::Null, |a| text(a.as_bytes())),
        ));
    }
    if context != "embed" {
        data.push(("modified", date_or_null(template.modified.as_deref())));
        data.push(("date", date_or_null(template.date.as_deref())));
    }
    let author_text = author_text(ctx, &template)?;
    data.push(("author_text", text(&author_text)));
    data.push((
        "original_source",
        text(original_source(&template).as_bytes()),
    ));
    let mut response = RestResponse::new(assoc(data));
    let mut links = Links::new();
    let self_href = rest_url(
        ctx,
        format!("/wp/v2/{}/{}", ty.rest_base, template.id).as_bytes(),
    )?;
    add_link(&mut links, "self", self_href.clone(), Vec::new());
    let collection = rest_url(ctx, format!("/wp/v2/{}", ty.rest_base).as_bytes())?;
    add_link(&mut links, "collection", collection, Vec::new());
    let about = rest_url(ctx, format!("wp/v2/types/{}", ty.name).as_bytes())?;
    add_link(&mut links, "about", about, Vec::new());
    // prepare_links reads the template again with get_block_template.
    let again = wprs_theme::block_templates::get_block_template(ctx, &template.id, ty.name)
        .map_err(theme_error)?;
    if let Some(wp_id) = again.and_then(|t| t.wp_id).filter(|id| *id != 0) {
        let (latest, count) = crate::posts::latest_revision(ctx, wp_id)?;
        let base = format!("/wp/v2/{}/{}/revisions", ty.rest_base, template.id);
        let href = rest_url(ctx, base.as_bytes())?;
        add_link(
            &mut links,
            "version-history",
            href,
            vec![("count".into(), Value::Int(count))],
        );
        if count > 0 {
            let href = rest_url(ctx, format!("{base}/{latest}").as_bytes())?;
            add_link(
                &mut links,
                "predecessor-version",
                href,
                vec![("id".into(), Value::Int(latest))],
            );
        }
    }
    // get_available_actions: both post types map publish_posts to
    // edit_theme_options.
    if can(ctx, b"edit_theme_options", &[])? {
        add_link(
            &mut links,
            "https://api.w.org/action-publish",
            self_href.clone(),
            Vec::new(),
        );
    }
    if can(ctx, b"unfiltered_html", &[])? {
        add_link(
            &mut links,
            "https://api.w.org/action-unfiltered-html",
            self_href,
            Vec::new(),
        );
    }
    response.links = links;
    Ok(response)
}

fn post_type(ty: &TemplateType) -> &'static crate::posts::PostType {
    if ty.name == "wp_template" {
        &crate::posts::WP_TEMPLATE
    } else {
        &crate::posts::WP_TEMPLATE_PART
    }
}

fn arg<'a>(args: &'a PhpArray, name: &str) -> Option<&'a Value> {
    args.get(&Key::from_bytes(name.as_bytes().to_vec()))
}

/// A `title`/`content` argument: a string, or an object with `raw`.
fn raw_arg(
    args: &PhpArray,
    name: &str,
    raw_must_be_filled: bool,
) -> Result<Option<Vec<u8>>, RestError> {
    match arg(args, name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(Value::Array(object)) => match object.get(&Key::from_bytes(b"raw".to_vec())) {
            Some(Value::String(raw)) if !raw_must_be_filled || (!raw.is_empty() && raw != b"0") => {
                Ok(Some(raw.clone()))
            }
            None => Ok(None),
            Some(Value::String(_)) => Ok(None),
            Some(_) => unsupported(format!("non-string {name}.raw")),
        },
        Some(_) => unsupported(format!("template {name} outside strings and objects")),
    }
}

/// prepare_item_for_database: the wp_insert_post/wp_update_post fields, the
/// tax_input names and the meta_input pairs.
struct Changes {
    prepared: crate::post_save::Prepared,
    terms: Vec<(&'static str, String)>,
    meta: Vec<(&'static str, Vec<u8>)>,
}

fn prepare_for_database<C: RestContext>(
    ctx: &mut C,
    ty: &TemplateType,
    template: Option<&wprs_theme::block_templates::BlockTemplate>,
    args: &PhpArray,
) -> Result<Result<Changes, RestErrorResponse>, RestError> {
    // The schema validates `status` (one of the non-internal statuses) and
    // `type` (a string); prepare_item_for_database ignores both, and the
    // read-only `plugin` is not an argument.
    match arg(args, "status") {
        None | Some(Value::Null) => {}
        Some(Value::String(status))
            if [
                b"publish".as_slice(),
                b"future",
                b"draft",
                b"pending",
                b"private",
            ]
            .contains(&status.as_slice()) => {}
        Some(_) => return unsupported("template status arguments the schema rejects"),
    }
    if !matches!(
        arg(args, "type"),
        None | Some(Value::Null | Value::String(_))
    ) {
        return unsupported("non-string template type arguments");
    }
    let mut changes = Changes {
        prepared: Vec::new(),
        terms: Vec::new(),
        meta: Vec::new(),
    };
    let custom = template.is_some_and(|t| t.source == "custom");
    match template {
        None => {
            changes
                .prepared
                .push(("post_type", ty.name.as_bytes().to_vec()));
            changes.prepared.push(("post_status", b"publish".to_vec()));
            let theme = match arg(args, "theme") {
                Some(Value::String(theme)) => String::from_utf8(theme.clone())
                    .map_err(|_| RestError::Unsupported("non-UTF-8 theme".into()))?,
                Some(_) => return unsupported("non-string template themes"),
                None => crate::global_styles::current_theme(ctx)?.0.to_string(),
            };
            changes.terms.push(("wp_theme", theme));
        }
        Some(template) if !custom => {
            changes
                .prepared
                .push(("post_name", template.slug.clone().into_bytes()));
            changes
                .prepared
                .push(("post_type", ty.name.as_bytes().to_vec()));
            changes.prepared.push(("post_status", b"publish".to_vec()));
            changes.terms.push(("wp_theme", template.theme.clone()));
            changes
                .meta
                .push(("origin", template.source.clone().into_bytes()));
        }
        Some(template) => {
            changes
                .prepared
                .push(("post_name", template.slug.clone().into_bytes()));
            changes.prepared.push(("post_status", b"publish".to_vec()));
        }
    }
    let from_file = template.filter(|_| !custom);
    match raw_arg(args, "content", false)? {
        Some(content) => changes.prepared.push(("post_content", content)),
        None if arg(args, "content").is_none() => {
            if let Some(t) = from_file {
                changes
                    .prepared
                    .push(("post_content", t.content.clone().into_bytes()));
            }
        }
        None => {}
    }
    match raw_arg(args, "title", true)? {
        Some(title) => changes.prepared.push(("post_title", title)),
        None if arg(args, "title").is_none() => {
            if let Some(t) = from_file {
                changes
                    .prepared
                    .push(("post_title", t.title.clone().into_bytes()));
            }
        }
        None => {}
    }
    match arg(args, "description") {
        Some(Value::String(description)) => {
            changes.prepared.push(("post_excerpt", description.clone()))
        }
        Some(_) => return unsupported("non-string template descriptions"),
        None => {
            if let Some(t) = from_file {
                changes
                    .prepared
                    .push(("post_excerpt", t.description.clone().into_bytes()));
            }
        }
    }
    if ty.name == "wp_template"
        && let Some(suggestion) =
            arg(args, "is_wp_suggestion").filter(|v| !matches!(v, Value::Null))
    {
        // meta_input = wp_parse_args( array( 'is_wp_suggestion' => ... ),
        // $changes->meta_input = array() ): the origin meta is dropped.
        // The argument is not in the schema, so it arrives unsanitized.
        let stored = match suggestion {
            Value::Bool(true) => b"1".to_vec(),
            Value::Bool(false) => Vec::new(),
            Value::Int(i) => i.to_string().into_bytes(),
            Value::String(s) => s.clone(),
            _ => return unsupported("is_wp_suggestion values outside scalars"),
        };
        changes.meta = vec![("is_wp_suggestion", stored)];
    }
    if ty.name == "wp_template_part" {
        let area = match arg(args, "area") {
            Some(Value::String(area)) => Some(wprs_theme::block_templates::filter_area(
                &String::from_utf8_lossy(area),
            )),
            Some(_) => return unsupported("non-string template part areas"),
            None => match template {
                Some(t)
                    if !custom && t.area.as_deref().is_some_and(|a| !a.is_empty() && a != "0") =>
                {
                    t.area
                        .as_deref()
                        .map(wprs_theme::block_templates::filter_area)
                }
                Some(t) if t.area.as_deref().is_some_and(|a| !a.is_empty() && a != "0") => None,
                _ => Some("uncategorized".to_string()),
            },
        };
        if let Some(area) = area {
            changes.terms.push(("wp_template_part_area", area));
        }
    }
    // `author`: the schema's integer, sanitized by rest_parse_request_arg.
    let author = match arg(args, "author") {
        None | Some(Value::Null) => 0,
        Some(Value::Int(author)) => *author,
        Some(Value::String(s))
            if !s.is_empty() && s.len() < 10 && s.iter().all(u8::is_ascii_digit) =>
        {
            Value::String(s.clone()).to_int()
        }
        Some(_) => return unsupported("template author arguments outside integers"),
    };
    if author != 0 {
        if author != wprs_auth::capabilities::CapabilityContext::current_user_id(ctx) as i64 {
            let prefix = ctx.table_prefix();
            if author < 0
                || ctx
                    .query_column(&format!(
                        "SELECT ID FROM {prefix}users WHERE ID = {author} LIMIT 1"
                    ))?
                    .is_empty()
            {
                return Ok(Err(RestErrorResponse {
                    code: "rest_invalid_author",
                    message: "Invalid author ID.",
                    status: 400,
                }));
            }
        }
        changes
            .prepared
            .push(("post_author", author.to_string().into_bytes()));
    }
    // rest_pre_insert_{$post_type}: inject_ignored_hooked_blocks_metadata_attributes
    // returns the changes unchanged when no blocks are hooked.
    require_unhooked(ctx, &format!("rest_pre_insert_{}", ty.name))?;
    Ok(Ok(changes))
}

/// The template's post, inserted or updated, with its terms and meta.
fn save<C: RestContext>(
    ctx: &mut C,
    ty: &TemplateType,
    before: Option<wprs_query::Row>,
    changes: &Changes,
) -> Result<Result<i64, RestErrorResponse>, RestError> {
    save_with(ctx, ty, before, changes, false)
}

fn save_with<C: RestContext>(
    ctx: &mut C,
    ty: &TemplateType,
    before: Option<wprs_query::Row>,
    changes: &Changes,
    autosave: bool,
) -> Result<Result<i64, RestErrorResponse>, RestError> {
    let id = match crate::post_save::insert_post_with(
        ctx,
        post_type(ty),
        before,
        &changes.prepared,
        false,
        autosave,
    )? {
        Ok(id) => id,
        Err(error) => return Ok(Err(error)),
    };
    for (taxonomy, name) in &changes.terms {
        crate::site_terms::tax_input(ctx, id, taxonomy, name)?;
    }
    for (key, value) in &changes.meta {
        crate::post_save::update_post_meta(ctx, id, key, value)?;
    }
    Ok(Ok(id))
}

fn write_hooks<C: RestContext>(ctx: &mut C, ty: &TemplateType) -> Result<(), RestError> {
    require_unfiltered(ctx, ty)?;
    require_unhooked(ctx, &format!("rest_after_insert_{}", ty.name))?;
    require_unhooked(ctx, "wp_after_insert_post")?;
    Ok(())
}

/// wp_delete_post( $id, true ) for a block template post: its revisions,
/// meta and term relationships (recounting the terms), then the row.
fn delete_template_post<C: RestContext>(
    ctx: &mut C,
    ty: &TemplateType,
    id: i64,
) -> Result<(), RestError> {
    for hook in [
        "pre_delete_post",
        "before_delete_post",
        "delete_post",
        "deleted_post",
        "after_delete_post",
        "delete_postmeta",
        "deleted_postmeta",
        "delete_term_relationships",
        "deleted_term_relationships",
    ] {
        require_unhooked(ctx, hook)?;
    }
    require_unhooked(ctx, &format!("delete_post_{}", ty.name))?;
    require_unhooked(ctx, &format!("deleted_post_{}", ty.name))?;
    let p = ctx.table_prefix();
    let mut ids: Vec<i64> = ctx
        .query_column(&format!(
            "SELECT ID FROM {p}posts WHERE post_parent = {id} AND post_type = 'revision'"
        ))?
        .into_iter()
        .map(|v| Value::String(v).to_int())
        .collect();
    let children = ctx.query_column(&format!(
        "SELECT ID FROM {p}posts WHERE post_parent = {id} AND post_type <> 'revision' LIMIT 1"
    ))?;
    let comments = ctx.query_column(&format!(
        "SELECT comment_ID FROM {p}comments WHERE comment_post_ID = {id} LIMIT 1"
    ))?;
    if !children.is_empty() || !comments.is_empty() {
        return unsupported("deleting template posts with children or comments");
    }
    let taxonomies: Vec<&str> = post_type(ty).taxonomies.iter().map(|(t, _)| *t).collect();
    let mut recount = Vec::new();
    for taxonomy in &taxonomies {
        recount.push((
            *taxonomy,
            crate::post_save::object_tt_ids(ctx, id, taxonomy)?,
        ));
    }
    ids.push(id);
    for id in ids {
        ctx.query_column(&format!("DELETE FROM {p}postmeta WHERE post_id = {id}"))?;
        ctx.query_column(&format!(
            "DELETE FROM {p}term_relationships WHERE object_id = {id}"
        ))?;
        ctx.query_column(&format!("DELETE FROM {p}posts WHERE ID = {id}"))?;
    }
    for (taxonomy, tt_ids) in recount {
        if !tt_ids.is_empty() {
            crate::post_save::update_term_count(ctx, &tt_ids, taxonomy)?;
        }
    }
    Ok(())
}

/// WP_REST_Templates_Controller::update_item.
pub(crate) fn update_item<C: RestContext + 'static>(
    ctx: &mut C,
    ty: &TemplateType,
    matched: &crate::Matched,
    args: &PhpArray,
) -> Outcome {
    write_hooks(ctx, ty)?;
    let id = request_id(matched, args)?;
    let Some(template) =
        wprs_theme::block_templates::get_block_template(ctx, &id, ty.name).map_err(theme_error)?
    else {
        return Ok(Err(not_found()));
    };
    let before = match template.wp_id {
        Some(wp_id) if wp_id > 0 => crate::posts::get_post(ctx, wp_id)?,
        _ => None,
    };
    if matches!(arg(args, "source"), Some(Value::String(s)) if s == b"theme") {
        if let Some(wp_id) = template.wp_id.filter(|id| *id > 0) {
            delete_template_post(ctx, ty, wp_id)?;
        }
        let Some(template) = wprs_theme::block_templates::get_block_template(ctx, &id, ty.name)
            .map_err(theme_error)?
        else {
            return unsupported("reverting a template without a theme file");
        };
        return prepare_template(ctx, ty, template, "edit").map(Ok);
    }
    let changes = match prepare_for_database(ctx, ty, Some(&template), args)? {
        Ok(changes) => changes,
        Err(error) => return Ok(Err(error)),
    };
    let result = if template.source == "custom" {
        let Some(before) = before else {
            return unsupported("custom templates without a post");
        };
        save(ctx, ty, Some(before), &changes)?
    } else {
        save(ctx, ty, None, &changes)?
    };
    if let Err(mut error) = result {
        // db_update_error is a 500; the others are 400.
        error.status = 400;
        return Ok(Err(error));
    }
    let Some(template) =
        wprs_theme::block_templates::get_block_template(ctx, &id, ty.name).map_err(theme_error)?
    else {
        return unsupported("a template that vanished after saving");
    };
    prepare_template(ctx, ty, template, "edit").map(Ok)
}

/// WP_REST_Templates_Controller::create_item.
pub(crate) fn create_item<C: RestContext + 'static>(
    ctx: &mut C,
    ty: &TemplateType,
    args: &PhpArray,
) -> Outcome {
    write_hooks(ctx, ty)?;
    if arg(args, "id").is_some() {
        return unsupported("template creation with an id argument");
    }
    // $prepared_post->post_name = $request['slug']; wp_insert_post then
    // sanitize_title()s it.
    let slug = match arg(args, "slug") {
        Some(Value::String(slug)) if !slug.is_empty() && slug.is_ascii() => {
            crate::post_writes::title_slug(ctx, slug, b"")?
        }
        _ => return unsupported("template creation without an ASCII slug"),
    };
    if slug.is_empty() {
        return unsupported("template slugs sanitize_title() empties");
    }
    let mut changes = match prepare_for_database(ctx, ty, None, args)? {
        Ok(changes) => changes,
        Err(error) => return Ok(Err(error)),
    };
    changes.prepared.push(("post_name", slug));
    let post_id = match save(ctx, ty, None, &changes)? {
        Ok(id) => id,
        Err(mut error) => {
            error.status = 400;
            return Ok(Err(error));
        }
    };
    let query = wprs_theme::block_templates::TemplateQuery {
        wp_id: Some(post_id),
        ..Default::default()
    };
    let found = wprs_theme::block_templates::get_block_templates(ctx, &query, ty.name)
        .map_err(theme_error)?;
    let Some(first) = found.into_iter().next() else {
        return Ok(Err(RestErrorResponse {
            code: "rest_template_insert_error",
            message: "No templates exist with that id.",
            status: 400,
        }));
    };
    let Some(template) = wprs_theme::block_templates::get_block_template(ctx, &first.id, ty.name)
        .map_err(theme_error)?
    else {
        return unsupported("a template that vanished after saving");
    };
    // The context is the request's (view unless given).
    let context = match arg(args, "context") {
        Some(Value::String(c)) if c == b"edit" => "edit",
        Some(Value::String(c)) if c == b"embed" => "embed",
        _ => "view",
    };
    let template_id = template.id.clone();
    let mut response = prepare_template(ctx, ty, template, context)?;
    response.status = 201;
    let location = rest_url(
        ctx,
        format!("wp/v2/{}/{}", ty.rest_base, template_id).as_bytes(),
    )?;
    response.header(
        "Location",
        String::from_utf8_lossy(&location).into_owned(),
        true,
    );
    Ok(Ok(response))
}

/// WP_REST_Templates_Controller::delete_item.
pub(crate) fn delete_item<C: RestContext + 'static>(
    ctx: &mut C,
    ty: &TemplateType,
    matched: &crate::Matched,
    args: &PhpArray,
) -> Outcome {
    write_hooks(ctx, ty)?;
    let id = request_id(matched, args)?;
    let Some(template) =
        wprs_theme::block_templates::get_block_template(ctx, &id, ty.name).map_err(theme_error)?
    else {
        return Ok(Err(not_found()));
    };
    if template.source != "custom" {
        return Ok(Err(RestErrorResponse {
            code: "rest_invalid_template",
            message: "Templates based on theme files can't be removed.",
            status: 400,
        }));
    }
    let force = match arg(args, "force") {
        None | Some(Value::Bool(false)) => false,
        Some(Value::Bool(true)) => true,
        Some(Value::String(s)) if s == b"true" || s == b"1" => true,
        Some(Value::String(s)) if s == b"false" || s == b"0" => false,
        Some(_) => return unsupported("template force arguments outside booleans"),
    };
    let wp_id = template.wp_id.unwrap_or(0);
    if !force {
        // Otherwise, only trash if we haven't already.
        if template.status == "trash" {
            return Ok(Err(RestErrorResponse {
                code: "rest_template_already_trashed",
                message: "The template has already been deleted.",
                status: 410,
            }));
        }
        // wp_trash_post( $id ), then $template->status = 'trash' and the
        // template (as loaded before trashing) is prepared with its links.
        let post_type = if ty.name == WP_TEMPLATE.name {
            &crate::posts::WP_TEMPLATE
        } else {
            &crate::posts::WP_TEMPLATE_PART
        };
        let mut post = crate::posts::get_post(ctx, wp_id)?.ok_or(RestError::Database)?;
        let status = crate::post_writes::field(&post, "post_status");
        if status != b"publish" {
            return unsupported("trashing template posts outside publish");
        }
        crate::post_deletes::delete_checks(ctx, post_type, wp_id, &status)?;
        let p = ctx.table_prefix();
        if !ctx
            .query_column(&format!(
                "SELECT comment_ID FROM {p}comments WHERE comment_post_ID = {wp_id} LIMIT 1"
            ))?
            .is_empty()
        {
            return unsupported("trashing templates with comments");
        }
        crate::post_deletes::trash(ctx, post_type, wp_id, &mut post, status)?;
        let mut template = template;
        template.status = "trash".into();
        return prepare_template(ctx, ty, template, "edit").map(Ok);
    }
    // $previous->get_data(): the data without links.
    let previous = prepare_template(ctx, ty, template, "edit")?.data;
    delete_template_post(ctx, ty, wp_id)?;
    Ok(Ok(RestResponse::new(assoc(vec![
        ("deleted", Value::Bool(true)),
        ("previous", previous),
    ]))))
}

pub(crate) const TEMPLATE_REVISIONS: &str =
    r#"/wp/v2/templates/(?P<parent>([^\/:<>\*\?"\|]+(?:\/[^\/:<>\*\?"\|]+)?)[\/\w%-]+)/revisions"#;
pub(crate) const TEMPLATE_REVISION: &str = r#"/wp/v2/templates/(?P<parent>([^\/:<>\*\?"\|]+(?:\/[^\/:<>\*\?"\|]+)?)[\/\w%-]+)/revisions/(?P<id>[\d]+)"#;
pub(crate) const TEMPLATE_AUTOSAVES: &str =
    r#"/wp/v2/templates/(?P<id>([^\/:<>\*\?"\|]+(?:\/[^\/:<>\*\?"\|]+)?)[\/\w%-]+)/autosaves"#;
pub(crate) const TEMPLATE_AUTOSAVE: &str = r#"/wp/v2/templates/(?P<parent>([^\/:<>\*\?"\|]+(?:\/[^\/:<>\*\?"\|]+)?)[\/\w%-]+)/autosaves/(?P<id>[\d]+)"#;
pub(crate) const PART_REVISIONS: &str = r#"/wp/v2/template-parts/(?P<parent>([^\/:<>\*\?"\|]+(?:\/[^\/:<>\*\?"\|]+)?)[\/\w%-]+)/revisions"#;
pub(crate) const PART_REVISION: &str = r#"/wp/v2/template-parts/(?P<parent>([^\/:<>\*\?"\|]+(?:\/[^\/:<>\*\?"\|]+)?)[\/\w%-]+)/revisions/(?P<id>[\d]+)"#;
pub(crate) const PART_AUTOSAVES: &str =
    r#"/wp/v2/template-parts/(?P<id>([^\/:<>\*\?"\|]+(?:\/[^\/:<>\*\?"\|]+)?)[\/\w%-]+)/autosaves"#;
pub(crate) const PART_AUTOSAVE: &str = r#"/wp/v2/template-parts/(?P<parent>([^\/:<>\*\?"\|]+(?:\/[^\/:<>\*\?"\|]+)?)[\/\w%-]+)/autosaves/(?P<id>[\d]+)"#;

/// WP_REST_Template_Revisions_Controller::get_parent: the template's post.
fn revision_parent<C: RestContext>(
    ctx: &mut C,
    ty: &TemplateType,
    matched: &crate::Matched,
) -> Result<
    Result<(wprs_theme::block_templates::BlockTemplate, wprs_query::Row), RestErrorResponse>,
    RestError,
> {
    revision_parent_param(ctx, ty, matched, "parent")
}

fn revision_parent_param<C: RestContext>(
    ctx: &mut C,
    ty: &TemplateType,
    matched: &crate::Matched,
    param: &str,
) -> Result<
    Result<(wprs_theme::block_templates::BlockTemplate, wprs_query::Row), RestErrorResponse>,
    RestError,
> {
    let raw = matched.param(param).unwrap_or_default();
    let id = String::from_utf8(sanitize_template_id(raw))
        .map_err(|_| RestError::Unsupported("non-UTF-8 template ID".into()))?;
    let Some(template) =
        wprs_theme::block_templates::get_block_template(ctx, &id, ty.name).map_err(theme_error)?
    else {
        return Ok(Err(RestErrorResponse {
            code: "rest_post_invalid_parent",
            message: "Invalid template parent ID.",
            status: 404,
        }));
    };
    let wp_id = template.wp_id.unwrap_or(0);
    if wp_id <= 0 {
        return Ok(Err(RestErrorResponse {
            code: "rest_invalid_template",
            message: "Templates based on theme files can't have revisions.",
            status: 400,
        }));
    }
    let post = crate::posts::get_post(ctx, wp_id)?.ok_or(RestError::Database)?;
    Ok(Ok((template, post)))
}

/// WP_REST_Revisions_Controller::get_items_permissions_check (also the
/// item check) for templates.
pub(crate) fn revisions_permission<C: RestContext>(
    ctx: &mut C,
    ty: &TemplateType,
    matched: &crate::Matched,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    let (_, post) = match revision_parent(ctx, ty, matched)? {
        Ok(found) => found,
        Err(error) => return Ok(Err(error)),
    };
    let id = wprs_query::wp_query::post_id(&post);
    if !can(ctx, b"edit_post", &[Value::Int(id)])? {
        return Ok(Err(RestErrorResponse {
            code: "rest_cannot_read",
            message: "Sorry, you are not allowed to view revisions of this post.",
            status: crate::auth_required_code(ctx),
        }));
    }
    Ok(Ok(()))
}

/// WP_REST_Template_Autosaves_Controller::get_items_permissions_check.
pub(crate) fn autosaves_permission<C: RestContext>(
    ctx: &mut C,
    ty: &TemplateType,
    matched: &crate::Matched,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    let (_, post) = match revision_parent_param(ctx, ty, matched, "id")? {
        Ok(found) => found,
        Err(error) => return Ok(Err(error)),
    };
    let id = wprs_query::wp_query::post_id(&post);
    if !can(ctx, b"edit_post", &[Value::Int(id)])? {
        return Ok(Err(RestErrorResponse {
            code: "rest_cannot_read",
            message: "Sorry, you are not allowed to view autosaves of this post.",
            status: crate::auth_required_code(ctx),
        }));
    }
    Ok(Ok(()))
}

/// WP_REST_Template_Autosaves_Controller::create_item_permissions_check.
pub(crate) fn create_autosave_permission<C: RestContext>(
    ctx: &mut C,
    matched: &crate::Matched,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    let raw = matched.param("id").unwrap_or_default();
    if sanitize_template_id(raw).is_empty() {
        return Ok(Err(RestErrorResponse {
            code: "rest_post_invalid_id",
            message: "Invalid item ID.",
            status: 404,
        }));
    }
    manage_permission(ctx)
}

/// WP_REST_Template_Revisions_Controller / WP_REST_Template_Autosaves_Controller::prepare_item_for_response.
fn prepare_revision<C: RestContext + 'static>(
    ctx: &mut C,
    ty: &TemplateType,
    revision: &wprs_query::Row,
    context: &str,
) -> Result<RestResponse, RestError> {
    prepare_revision_with_base(ctx, ty, revision, context, "revisions")
}

fn prepare_revision_with_base<C: RestContext + 'static>(
    ctx: &mut C,
    ty: &TemplateType,
    revision: &wprs_query::Row,
    context: &str,
    sub_base: &str,
) -> Result<RestResponse, RestError> {
    let Some(template) =
        wprs_theme::block_templates::from_post(ctx, revision).map_err(theme_error)?
    else {
        return unsupported("template revisions whose parent has no theme");
    };
    let id = template.id.clone();
    let wp_id = template.wp_id.unwrap_or(0);
    let response = prepare_template(ctx, ty, template, context)?;
    let Value::Array(mut data) = response.data else {
        return unsupported("non-array template data");
    };
    let parent = Value::String(wprs_feeds::content::field(revision, "post_parent")).to_int();
    data.insert(Key::from_bytes(b"parent".to_vec()), Value::Int(parent));
    let mut response = RestResponse::new(Value::Array(data));
    let mut links = Links::new();
    let base = format!("/wp/v2/{}/{id}", ty.rest_base);
    let href = rest_url(ctx, format!("{base}/{sub_base}/{wp_id}").as_bytes())?;
    add_link(&mut links, "self", href, Vec::new());
    let href = rest_url(ctx, base.as_bytes())?;
    add_link(&mut links, "parent", href, Vec::new());
    response.links = links;
    Ok(response)
}

/// WP_REST_Template_Autosaves_Controller::get_items.
pub(crate) fn get_autosaves<C: RestContext + 'static>(
    ctx: &mut C,
    ty: &TemplateType,
    matched: &crate::Matched,
    q: &crate::params::Query,
    head: bool,
) -> Outcome {
    require_unfiltered(ctx, ty)?;
    let (_, post) = match revision_parent_param(ctx, ty, matched, "id")? {
        Ok(found) => found,
        Err(error) => return Ok(Err(error)),
    };
    if head {
        return Ok(Ok(RestResponse::new(crate::list(Vec::new()))));
    }
    let parent_id = wprs_query::wp_query::post_id(&post);
    let marker = format!("{parent_id}-autosave");
    let mut items = Vec::new();
    for revision in crate::revisions::children(ctx, parent_id)? {
        let name = wprs_feeds::content::field(&revision, "post_name");
        if name.windows(marker.len()).any(|w| w == marker.as_bytes()) {
            let response =
                prepare_revision_with_base(ctx, ty, &revision, context_name(q), "autosaves")?;
            items.push(crate::for_collection(ctx, response)?);
        }
    }
    Ok(Ok(RestResponse::new(crate::list(items))))
}

/// WP_REST_Template_Autosaves_Controller::get_item.
pub(crate) fn get_autosave<C: RestContext + 'static>(
    ctx: &mut C,
    ty: &TemplateType,
    matched: &crate::Matched,
    q: &crate::params::Query,
) -> Outcome {
    require_unfiltered(ctx, ty)?;
    let (_, post) = match revision_parent(ctx, ty, matched)? {
        Ok(found) => found,
        Err(error) => return Ok(Err(error)),
    };
    let parent_id = wprs_query::wp_query::post_id(&post);
    let prefix = ctx.table_prefix();
    let autosave = ctx
        .query_rows(&format!(
            "SELECT * FROM {prefix}posts WHERE {prefix}posts.post_name = '{parent_id}-autosave-v1' AND {prefix}posts.post_parent = {parent_id} AND {prefix}posts.post_type = 'revision' AND (({prefix}posts.post_status = 'inherit')) ORDER BY {prefix}posts.post_date DESC LIMIT 0, 1"
        ))?
        .into_iter()
        .next();
    let Some(autosave) = autosave else {
        return Ok(Err(RestErrorResponse {
            code: "rest_post_no_autosave",
            message: "There is no autosave revision for this template.",
            status: 404,
        }));
    };
    prepare_revision_with_base(ctx, ty, &autosave, context_name(q), "autosaves").map(Ok)
}

/// WP_REST_Template_Autosaves_Controller::create_item.
pub(crate) fn create_autosave<C: RestContext + 'static>(
    ctx: &mut C,
    ty: &TemplateType,
    matched: &crate::Matched,
    args: &PhpArray,
) -> Outcome {
    write_hooks(ctx, ty)?;
    let (template, post) = match revision_parent_param(ctx, ty, matched, "id")? {
        Ok(found) => found,
        Err(error) => return Ok(Err(error)),
    };
    let changes = match prepare_for_database(ctx, ty, Some(&template), args)? {
        Ok(changes) => changes,
        Err(error) => return Ok(Err(error)),
    };
    let id = wprs_query::wp_query::post_id(&post);
    let user = wprs_auth::capabilities::CapabilityContext::current_user_id(ctx) as i64;
    let status = wprs_feeds::content::field(&post, "post_status");
    let is_draft = status == b"draft" || status == b"auto-draft";
    let own_draft = is_draft
        && Value::String(wprs_feeds::content::field(&post, "post_author")).to_int() == user;
    let autosave_id = if own_draft && !crate::revisions::post_lock_is_active(ctx, id)? {
        match save_with(ctx, ty, Some(post), &changes, true)? {
            Ok(id) => id,
            Err(mut error) => {
                error.status = 400;
                return Ok(Err(error));
            }
        }
    } else {
        crate::revisions::create_post_autosave(ctx, &post, &changes.prepared, args, user)?
    };
    let autosave = crate::posts::get_post(ctx, autosave_id)?.ok_or(RestError::Database)?;
    prepare_revision_with_base(ctx, ty, &autosave, "edit", "autosaves").map(Ok)
}

/// WP_REST_Revisions_Controller::get_items with the default parameters.
pub(crate) fn get_revisions<C: RestContext + 'static>(
    ctx: &mut C,
    ty: &TemplateType,
    matched: &crate::Matched,
    q: &crate::params::Query,
) -> Outcome {
    require_unfiltered(ctx, ty)?;
    let (_, post) = match revision_parent(ctx, ty, matched)? {
        Ok(found) => found,
        Err(error) => return Ok(Err(error)),
    };
    require_unhooked(ctx, "rest_revision_query")?;
    crate::revisions::require_revision_defaults(ctx, post_type(ty))?;
    let parent_id = wprs_query::wp_query::post_id(&post);
    let revisions = crate::revisions::children(ctx, parent_id)?;
    let total = revisions.len() as i64;
    let mut items = Vec::new();
    for revision in &revisions {
        let response = prepare_revision(ctx, ty, revision, context_name(q))?;
        items.push(crate::for_collection(ctx, response)?);
    }
    let mut response = RestResponse::new(crate::list(items));
    response.header("X-WP-Total", total.to_string(), true);
    response.header("X-WP-TotalPages", i64::from(total > 0).to_string(), true);
    Ok(Ok(response))
}

/// WP_REST_Revisions_Controller::get_item.
pub(crate) fn get_revision<C: RestContext + 'static>(
    ctx: &mut C,
    ty: &TemplateType,
    matched: &crate::Matched,
    q: &crate::params::Query,
) -> Outcome {
    require_unfiltered(ctx, ty)?;
    let (_, post) = match revision_parent(ctx, ty, matched)? {
        Ok(found) => found,
        Err(error) => return Ok(Err(error)),
    };
    let id = Value::String(matched.param("id").unwrap_or_default().to_vec()).to_int();
    let revision = if id > 0 {
        crate::posts::get_post(ctx, id)?
    } else {
        None
    };
    let Some(revision) =
        revision.filter(|r| wprs_feeds::content::field(r, "post_type") == b"revision")
    else {
        return Ok(Err(RestErrorResponse {
            code: "rest_post_invalid_id",
            message: "Invalid revision ID.",
            status: 404,
        }));
    };
    let parent_id = wprs_query::wp_query::post_id(&post);
    if Value::String(wprs_feeds::content::field(&revision, "post_parent")).to_int() != parent_id {
        return unsupported("template revisions of another parent");
    }
    prepare_revision(ctx, ty, &revision, context_name(q)).map(Ok)
}

/// WP_REST_Revisions_Controller::delete_item for template revisions.
pub(crate) fn delete_revision<C: RestContext + 'static>(
    ctx: &mut C,
    ty: &TemplateType,
    matched: &crate::Matched,
    args: &PhpArray,
    q: &crate::params::Query,
) -> Outcome {
    require_unfiltered(ctx, ty)?;
    let id = Value::String(matched.param("id").unwrap_or_default().to_vec()).to_int();
    let revision = if id > 0 {
        crate::posts::get_post(ctx, id)?
    } else {
        None
    };
    let Some(revision) =
        revision.filter(|r| wprs_feeds::content::field(r, "post_type") == b"revision")
    else {
        return Ok(Err(RestErrorResponse {
            code: "rest_post_invalid_id",
            message: "Invalid revision ID.",
            status: 404,
        }));
    };
    if !crate::post_deletes::force(args)? {
        return Ok(Err(crate::revisions::trash_not_supported()));
    }
    let previous = prepare_revision(ctx, ty, &revision, context_name(q))?.data;
    crate::revisions::delete_revision_rows(ctx, id)?;
    Ok(Ok(RestResponse::new(crate::assoc(vec![
        ("deleted", Value::Bool(true)),
        ("previous", previous),
    ]))))
}

/// WP_REST_Template_Revisions_Controller::delete_item_permissions_check.
pub(crate) fn revision_delete_permission<C: RestContext>(
    ctx: &mut C,
    ty: &TemplateType,
    matched: &crate::Matched,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    let (_, post) = match revision_parent(ctx, ty, matched)? {
        Ok(found) => found,
        Err(error) => return Ok(Err(error)),
    };
    let parent_id = wprs_query::wp_query::post_id(&post);
    if !can(ctx, b"delete_post", &[Value::Int(parent_id)])? {
        return Ok(Err(RestErrorResponse {
            code: "rest_cannot_delete",
            message: "Sorry, you are not allowed to delete revisions of this post.",
            status: crate::auth_required_code(ctx),
        }));
    }
    let id = Value::String(matched.param("id").unwrap_or_default().to_vec()).to_int();
    let revision = if id > 0 {
        crate::posts::get_post(ctx, id)?
    } else {
        None
    };
    if !revision.is_some_and(|r| wprs_feeds::content::field(&r, "post_type") == b"revision") {
        return Ok(Err(RestErrorResponse {
            code: "rest_post_invalid_id",
            message: "Invalid revision ID.",
            status: 404,
        }));
    }
    if !can(ctx, b"edit_theme_options", &[])? {
        return Ok(Err(RestErrorResponse {
            code: "rest_cannot_delete",
            message: "Sorry, you are not allowed to delete this revision.",
            status: crate::auth_required_code(ctx),
        }));
    }
    Ok(Ok(()))
}

fn param_error_response(
    code: &str,
    message: String,
    params: Value,
    details: Option<Value>,
) -> RestResponse {
    let mut data = vec![("status", Value::Int(400)), ("params", params)];
    if let Some(details) = details {
        data.push(("details", details));
    }
    let mut response = RestResponse::new(assoc(vec![
        ("code", text(code.as_bytes())),
        ("message", text(message.as_bytes())),
        ("data", assoc(data)),
    ]));
    response.status = 400;
    response
}

/// has_valid_params for the template routes: the required `slug` of the
/// lookup and of template creation, and the creation schema's minLength
/// and (unanchored) pattern `[a-zA-Z0-9_\%-]+`. They run before the
/// permission callbacks.
pub(crate) fn validate_params(
    route: &str,
    method: &str,
    args: &PhpArray,
) -> Result<Option<RestResponse>, RestError> {
    let create = method == "POST" && matches!(route, "/wp/v2/templates" | "/wp/v2/template-parts");
    let lookup = method == "GET"
        && matches!(
            route,
            "/wp/v2/templates/lookup" | "/wp/v2/template-parts/lookup"
        );
    if !create && !lookup {
        return Ok(None);
    }
    let slug = match arg(args, "slug") {
        None | Some(Value::Null) => {
            return Ok(Some(param_error_response(
                "rest_missing_callback_param",
                "Missing parameter(s): slug".into(),
                crate::list(vec![text(b"slug")]),
                None,
            )));
        }
        Some(Value::String(slug)) => slug.clone(),
        Some(_) => return unsupported("template slugs outside strings"),
    };
    if lookup {
        return Ok(None);
    }
    for name in [
        "title",
        "content",
        "description",
        "status",
        "theme",
        "area",
        "author",
    ] {
        if matches!(
            arg(args, name),
            Some(Value::Array(_) | Value::Bool(_) | Value::Float(_))
        ) && !matches!(name, "title" | "content")
        {
            return unsupported("template creation arguments the schema may reject");
        }
    }
    let message = if slug.is_empty() {
        Some(("rest_too_short", "slug must be at least 1 character long."))
    } else if !slug
        .iter()
        .any(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'%' | b'-'))
    {
        Some((
            "rest_invalid_pattern",
            "slug does not match pattern [a-zA-Z0-9_\\%-]+.",
        ))
    } else {
        None
    };
    let Some((code, message)) = message else {
        return Ok(None);
    };
    let details = assoc(vec![(
        "slug",
        assoc(vec![
            ("code", text(code.as_bytes())),
            ("message", text(message.as_bytes())),
            ("data", Value::Null),
        ]),
    )]);
    Ok(Some(param_error_response(
        "rest_invalid_param",
        "Invalid parameter(s): slug".into(),
        assoc(vec![("slug", text(message.as_bytes()))]),
        Some(details),
    )))
}

/// This module's REST handlers (see `crate::handlers`).
pub(crate) fn handlers<C: RestContext + 'static>() -> Vec<crate::handlers::Handler<C>> {
    use crate::handlers::{CREATABLE, DELETABLE, EDITABLE, Handler, READABLE};
    vec![
        Handler::new("/wp/v2/templates/lookup", READABLE, |ctx, c| {
            lookup(ctx, &WP_TEMPLATE, c.query)
        }),
        Handler::new("/wp/v2/template-parts/lookup", READABLE, |ctx, c| {
            lookup(ctx, &WP_TEMPLATE_PART, c.query)
        }),
        Handler::new("/wp/v2/templates", READABLE, |ctx, c| {
            get_items(ctx, &WP_TEMPLATE, c.query)
        }),
        Handler::new("/wp/v2/templates", CREATABLE, |ctx, c| {
            create_item(ctx, &WP_TEMPLATE, c.args)
        }),
        Handler::new("/wp/v2/template-parts", READABLE, |ctx, c| {
            get_items(ctx, &WP_TEMPLATE_PART, c.query)
        }),
        Handler::new("/wp/v2/template-parts", CREATABLE, |ctx, c| {
            create_item(ctx, &WP_TEMPLATE_PART, c.args)
        }),
        Handler::new(TEMPLATES_ITEM, READABLE, |ctx, c| {
            get_item(ctx, &WP_TEMPLATE, c.matched, c.query)
        }),
        Handler::new(TEMPLATES_ITEM, EDITABLE, |ctx, c| {
            update_item(ctx, &WP_TEMPLATE, c.matched, c.args)
        }),
        Handler::new(TEMPLATES_ITEM, DELETABLE, |ctx, c| {
            delete_item(ctx, &WP_TEMPLATE, c.matched, c.args)
        }),
        Handler::new(PARTS_ITEM, READABLE, |ctx, c| {
            get_item(ctx, &WP_TEMPLATE_PART, c.matched, c.query)
        }),
        Handler::new(PARTS_ITEM, EDITABLE, |ctx, c| {
            update_item(ctx, &WP_TEMPLATE_PART, c.matched, c.args)
        }),
        Handler::new(PARTS_ITEM, DELETABLE, |ctx, c| {
            delete_item(ctx, &WP_TEMPLATE_PART, c.matched, c.args)
        }),
        Handler::new(TEMPLATE_REVISIONS, READABLE, |ctx, c| {
            get_revisions(ctx, &WP_TEMPLATE, c.matched, c.query)
        }),
        Handler::new(PART_REVISIONS, READABLE, |ctx, c| {
            get_revisions(ctx, &WP_TEMPLATE_PART, c.matched, c.query)
        }),
        Handler::new(TEMPLATE_REVISION, READABLE, |ctx, c| {
            get_revision(ctx, &WP_TEMPLATE, c.matched, c.query)
        }),
        Handler::new(PART_REVISION, READABLE, |ctx, c| {
            get_revision(ctx, &WP_TEMPLATE_PART, c.matched, c.query)
        }),
        Handler::new(TEMPLATE_REVISION, DELETABLE, |ctx, c| {
            delete_revision(ctx, &WP_TEMPLATE, c.matched, c.args, c.query)
        }),
        Handler::new(PART_REVISION, DELETABLE, |ctx, c| {
            delete_revision(ctx, &WP_TEMPLATE_PART, c.matched, c.args, c.query)
        }),
        Handler::new(TEMPLATE_AUTOSAVES, READABLE, |ctx, c| {
            get_autosaves(ctx, &WP_TEMPLATE, c.matched, c.query, c.head)
        }),
        Handler::new(TEMPLATE_AUTOSAVES, CREATABLE, |ctx, c| {
            create_autosave(ctx, &WP_TEMPLATE, c.matched, c.args)
        }),
        Handler::new(TEMPLATE_AUTOSAVE, READABLE, |ctx, c| {
            get_autosave(ctx, &WP_TEMPLATE, c.matched, c.query)
        }),
        Handler::new(PART_AUTOSAVES, READABLE, |ctx, c| {
            get_autosaves(ctx, &WP_TEMPLATE_PART, c.matched, c.query, c.head)
        }),
        Handler::new(PART_AUTOSAVES, CREATABLE, |ctx, c| {
            create_autosave(ctx, &WP_TEMPLATE_PART, c.matched, c.args)
        }),
        Handler::new(PART_AUTOSAVE, READABLE, |ctx, c| {
            get_autosave(ctx, &WP_TEMPLATE_PART, c.matched, c.query)
        }),
    ]
}

/// The argument check of each endpoint.
pub(crate) fn validators<C: RestContext>() -> Vec<crate::handlers::Validator<C>> {
    use crate::handlers::{CREATABLE, READABLE, Validator};
    fn check<C>(
        _: &mut C,
        v: &crate::handlers::Validate<'_>,
    ) -> Result<Option<RestResponse>, RestError> {
        validate_params(v.route, v.method, v.args)
    }
    vec![
        Validator::new("/wp/v2/templates", CREATABLE, check),
        Validator::new("/wp/v2/template-parts", CREATABLE, check),
        Validator::new("/wp/v2/templates/lookup", READABLE, check),
        Validator::new("/wp/v2/template-parts/lookup", READABLE, check),
    ]
}

/// The permission_callback of each endpoint.
pub(crate) fn permissions<C: RestContext>() -> Vec<crate::handlers::Permission<C>> {
    use crate::handlers::{CREATABLE, DELETABLE, EDITABLE, Permission, READABLE};
    vec![
        Permission::new("/wp/v2/templates/lookup", READABLE, |ctx, _| {
            read_permission(ctx)
        }),
        Permission::new("/wp/v2/template-parts/lookup", READABLE, |ctx, _| {
            read_permission(ctx)
        }),
        Permission::new("/wp/v2/templates", READABLE, |ctx, _| read_permission(ctx)),
        Permission::new("/wp/v2/templates", CREATABLE, |ctx, _| {
            manage_permission(ctx)
        }),
        Permission::new("/wp/v2/template-parts", READABLE, |ctx, _| {
            read_permission(ctx)
        }),
        Permission::new("/wp/v2/template-parts", CREATABLE, |ctx, _| {
            manage_permission(ctx)
        }),
        Permission::new(TEMPLATES_ITEM, READABLE, |ctx, _| read_permission(ctx)),
        Permission::new(TEMPLATES_ITEM, EDITABLE, |ctx, _| manage_permission(ctx)),
        Permission::new(TEMPLATES_ITEM, DELETABLE, |ctx, _| manage_permission(ctx)),
        Permission::new(PARTS_ITEM, READABLE, |ctx, _| read_permission(ctx)),
        Permission::new(PARTS_ITEM, EDITABLE, |ctx, _| manage_permission(ctx)),
        Permission::new(PARTS_ITEM, DELETABLE, |ctx, _| manage_permission(ctx)),
        Permission::new(TEMPLATE_REVISIONS, READABLE, |ctx, c| {
            revisions_permission(ctx, &WP_TEMPLATE, c.matched)
        }),
        Permission::new(TEMPLATE_REVISION, READABLE, |ctx, c| {
            revisions_permission(ctx, &WP_TEMPLATE, c.matched)
        }),
        Permission::new(TEMPLATE_REVISION, DELETABLE, |ctx, c| {
            revision_delete_permission(ctx, &WP_TEMPLATE, c.matched)
        }),
        Permission::new(PART_REVISIONS, READABLE, |ctx, c| {
            revisions_permission(ctx, &WP_TEMPLATE_PART, c.matched)
        }),
        Permission::new(PART_REVISION, READABLE, |ctx, c| {
            revisions_permission(ctx, &WP_TEMPLATE_PART, c.matched)
        }),
        Permission::new(PART_REVISION, DELETABLE, |ctx, c| {
            revision_delete_permission(ctx, &WP_TEMPLATE_PART, c.matched)
        }),
        Permission::new(TEMPLATE_AUTOSAVES, READABLE, |ctx, c| {
            autosaves_permission(ctx, &WP_TEMPLATE, c.matched)
        }),
        Permission::new(TEMPLATE_AUTOSAVES, CREATABLE, |ctx, c| {
            create_autosave_permission(ctx, c.matched)
        }),
        Permission::new(TEMPLATE_AUTOSAVE, READABLE, |ctx, c| {
            revisions_permission(ctx, &WP_TEMPLATE, c.matched)
        }),
        Permission::new(PART_AUTOSAVES, READABLE, |ctx, c| {
            autosaves_permission(ctx, &WP_TEMPLATE_PART, c.matched)
        }),
        Permission::new(PART_AUTOSAVES, CREATABLE, |ctx, c| {
            create_autosave_permission(ctx, c.matched)
        }),
        Permission::new(PART_AUTOSAVE, READABLE, |ctx, c| {
            revisions_permission(ctx, &WP_TEMPLATE_PART, c.matched)
        }),
    ]
}
