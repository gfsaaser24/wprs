//! WP_Theme's file methods (class-wp-theme.php, 7.1.4): scandir(),
//! get_files(), get_post_templates() and get_page_templates(), over the
//! theme directory on disk below the install root. Paths are returned in
//! wprs's WP_CONTENT_DIR form (get_stylesheet_directory() plus the relative
//! path), as WordPress returns them in its own.
use crate::Ctx;
use crate::wp_theme::WpTheme;
use std::path::PathBuf;
use wprs_php::{Key, PhpArray, Value};

type Result<T> = std::result::Result<T, String>;

/// ( relative path, full path ) entries of a scan.
type Files = Vec<(String, Vec<u8>)>;

/// post type => ( file or slug => template name ).
type PostTemplates = Vec<(String, Vec<(String, Value)>)>;

fn err(e: impl std::fmt::Debug) -> String {
    format!("{e:?}")
}

/// The physical directory behind a WP_CONTENT_DIR-relative path.
fn physical(virtual_path: &[u8]) -> Result<PathBuf> {
    let root = crate::login::INSTALL_ROOT
        .get()
        .cloned()
        .ok_or("no install root")?;
    let relative = String::from_utf8_lossy(virtual_path)
        .trim_start_matches('/')
        .to_string();
    let direct = root.join(&relative);
    if direct.exists() {
        return Ok(direct);
    }
    let assets = root.join("assets").join(&relative);
    if assets.exists() {
        return Ok(assets);
    }
    Ok(direct)
}

/// WP_Theme::scandir( $path, $extensions, $depth, $relative_path ): None is
/// `false`. Entries are (relative path, full path).
fn scandir(
    ctx: &mut Ctx,
    path: &[u8],
    extensions: &[String],
    depth: i64,
    relative_path: &str,
) -> Result<Option<Files>> {
    let dir = physical(path)?;
    if !dir.is_dir() {
        return Ok(None);
    }
    let pattern = (!extensions.is_empty()).then(|| format!("~\\.({})$~", extensions.join("|")));
    // trailingslashit( $relative_path ), '' for the root.
    let mut relative = format!("{}/", relative_path.trim_end_matches(['/', '\\']));
    if relative == "/" {
        relative.clear();
    }
    let mut names: Vec<Vec<u8>> = std::fs::read_dir(&dir)
        .map_err(err)?
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned().into_bytes())
        .collect();
    // scandir()'s alphasort (strcoll in the C locale).
    names.push(b".".to_vec());
    names.push(b"..".to_vec());
    names.sort();
    let mut defaults = PhpArray::new();
    for (i, x) in ["CVS", "node_modules", "vendor", "bower_components"]
        .iter()
        .enumerate()
    {
        defaults.insert(Key::Int(i as i64), Value::String(x.as_bytes().to_vec()));
    }
    let exclusions = match wprs_hooks::apply_filters(
        ctx,
        "theme_scandir_exclusions",
        Value::Array(defaults),
        &[],
    ) {
        Value::Array(a) => a.iter().map(|(_, v)| v.clone()).collect::<Vec<_>>(),
        other => vec![other],
    };
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for name in names {
        if name.first() == Some(&b'.') || exclusions.contains(&Value::String(name.clone())) {
            continue;
        }
        let name_text = String::from_utf8_lossy(&name).into_owned();
        let full: Vec<u8> = [path, b"/", &name].concat();
        if dir.join(&name_text).is_dir() {
            if depth == 0 {
                continue;
            }
            let found = scandir(
                ctx,
                &full,
                extensions,
                depth - 1,
                &format!("{relative}{name_text}"),
            )?;
            // array_merge_recursive( $files, $found ) with string keys.
            for (k, v) in found.unwrap_or_default() {
                files.push((k, v));
            }
        } else {
            let matched = match &pattern {
                None => true,
                Some(p) => wprs_php::pcre::preg_match(p.as_bytes(), &name)
                    .map_err(err)?
                    .is_some(),
            };
            if matched {
                files.push((format!("{relative}{name_text}"), full));
            }
        }
    }
    Ok(Some(files))
}

/// WP_Theme::get_files( $type, $depth, $search_parent ). Wprs themes have
/// no parent.
pub(crate) fn get_files(
    ctx: &mut Ctx,
    theme: &WpTheme,
    types: &[String],
    depth: i64,
) -> Result<Vec<(String, Vec<u8>)>> {
    let files = scandir(ctx, &theme.get_stylesheet_directory(), types, depth, "")?;
    Ok(files.unwrap_or_default())
}

/// WP_Theme::get_post_templates(): post type => ( file or slug => name ).
pub(crate) fn get_post_templates(ctx: &mut Ctx, theme: &WpTheme) -> Result<PostTemplates> {
    if theme.errors().is_some() {
        return Ok(Vec::new());
    }
    let mut templates: PostTemplates = Vec::new();
    let put = |templates: &mut PostTemplates, kind: String, key: String, name: Value| {
        let slot = match templates.iter().position(|(k, _)| *k == kind) {
            Some(i) => &mut templates[i].1,
            None => {
                templates.push((kind, Vec::new()));
                &mut templates.last_mut().expect("pushed").1
            }
        };
        match slot.iter_mut().find(|(k, _)| *k == key) {
            Some(entry) => entry.1 = name,
            None => slot.push((key, name)),
        }
    };
    for (file, full_path) in get_files(ctx, theme, &["php".to_string()], 1)? {
        let mut headers = PhpArray::new();
        headers.insert(
            Key::from_bytes(b"TemplateName".to_vec()),
            Value::String(b"Template Name".to_vec()),
        );
        headers.insert(
            Key::from_bytes(b"TemplatePostType".to_vec()),
            Value::String(b"Template Post Type".to_vec()),
        );
        let physical_path = physical(&full_path)?;
        let data = wprs_hooks::get_file_data(
            ctx,
            physical_path.to_string_lossy().as_bytes(),
            &headers,
            b"theme",
        );
        let get = |name: &str| {
            data.get(&Key::from_bytes(name.as_bytes().to_vec()))
                .cloned()
                .unwrap_or(Value::Null)
        };
        let name = get("TemplateName");
        if !name.to_bool() {
            continue;
        }
        let post_type = get("TemplatePostType");
        let types: Vec<Vec<u8>> = if post_type.to_bool() {
            post_type
                .to_string_bytes()
                .split(|b| *b == b',')
                .map(<[u8]>::to_vec)
                .collect()
        } else {
            vec![b"page".to_vec()]
        };
        for kind in types {
            let kind = wprs_formatting::strings::sanitize_key(ctx, &kind).to_string_bytes();
            put(
                &mut templates,
                String::from_utf8_lossy(&kind).into_owned(),
                file.clone(),
                name.clone(),
            );
        }
    }
    if wprs_theme::theme_info::current_theme_supports(ctx, "block-templates").map_err(err)? {
        let query = wprs_theme::block_templates::TemplateQuery::default();
        let block_templates =
            wprs_theme::block_templates::get_block_templates(ctx, &query, "wp_template")
                .map_err(err)?;
        let public: Vec<&str> = wprs_model::registry::POST_TYPES
            .iter()
            .filter(|t| t.public)
            .map(|t| t.name)
            .collect();
        for kind in public {
            for template in &block_templates {
                if !template.is_custom {
                    continue;
                }
                if let Some(types) = &template.post_types
                    && !types.iter().any(|t| t == kind)
                {
                    continue;
                }
                put(
                    &mut templates,
                    kind.to_string(),
                    template.slug.clone(),
                    Value::String(template.title.clone().into_bytes()),
                );
            }
        }
    }
    Ok(templates)
}

/// WP_Theme::get_page_templates( $post, $post_type ) for a post type (the
/// `$post` form reads get_post_type()).
pub(crate) fn get_page_templates(
    ctx: &mut Ctx,
    theme: &WpTheme,
    post_type: &str,
) -> Result<PhpArray> {
    let all = get_post_templates(ctx, theme)?;
    let mut out = PhpArray::new();
    if let Some((_, list)) = all.into_iter().find(|(k, _)| k == post_type) {
        for (k, v) in list {
            out.insert(Key::from_bytes(k.into_bytes()), v);
        }
    }
    let theme_obj = Value::Object {
        class: "WP_Theme".into(),
        properties: PhpArray::new(),
    };
    let post_type_val = Value::String(post_type.as_bytes().to_vec());
    let filtered = wprs_hooks::apply_filters(
        ctx,
        "theme_templates",
        Value::Array(out),
        &[theme_obj.clone(), Value::Null, post_type_val.clone()],
    );
    let filtered = wprs_hooks::apply_filters(
        ctx,
        &format!("theme_{post_type}_templates"),
        filtered,
        &[theme_obj, Value::Null, post_type_val],
    );
    match filtered {
        Value::Array(arr) => Ok(arr),
        _ => Ok(PhpArray::new()),
    }
}
