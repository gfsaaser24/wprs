//! Port of the 16 remaining functions in `wp-includes/block-template-utils.php`.

use serde_json::json;
use std::collections::BTreeMap;
use std::path::Path;

/// Folder mapping returned by `get_block_theme_folders()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockThemeFolders {
    pub wp_template: &'static str,
    pub wp_template_part: &'static str,
}

/// Metadata record for a discovered block template file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockTemplateFile {
    pub slug: String,
    pub path: String,
    pub theme: String,
    pub template_type: String,
    pub title: Option<String>,
    pub area: Option<String>,
    pub post_types: Option<Vec<String>>,
}

/// Unified block template object built from a file or post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuiltBlockTemplate {
    pub wp_id: Option<u64>,
    pub id: String,
    pub theme: String,
    pub content: String,
    pub slug: String,
    pub source: String,
    pub origin: Option<String>,
    pub template_type: String,
    pub description: String,
    pub title: String,
    pub status: String,
    pub has_theme_file: bool,
    pub is_custom: bool,
    pub area: Option<String>,
    pub post_types: Option<Vec<String>>,
}

/// `block-template-utils.php::get_block_theme_folders( $theme_stylesheet = null )`
pub fn get_block_theme_folders(theme_dir: Option<&Path>) -> BlockThemeFolders {
    let Some(dir) = theme_dir else {
        return BlockThemeFolders {
            wp_template: "templates",
            wp_template_part: "parts",
        };
    };
    if !dir.is_dir() {
        return BlockThemeFolders {
            wp_template: "templates",
            wp_template_part: "parts",
        };
    }
    let wp_template = if dir.join("templates").is_dir() {
        "templates"
    } else if dir.join("block-templates").is_dir() {
        "block-templates"
    } else {
        "templates"
    };
    let wp_template_part = if dir.join("parts").is_dir() {
        "parts"
    } else if dir.join("block-template-parts").is_dir() {
        "block-template-parts"
    } else {
        "parts"
    };
    BlockThemeFolders {
        wp_template,
        wp_template_part,
    }
}

/// `block-template-utils.php::_get_block_templates_paths( $base_directory )`
pub fn get_block_templates_paths(base_directory: &Path) -> Vec<String> {
    let mut paths = Vec::new();
    if !base_directory.is_dir() {
        return paths;
    }
    collect_html_files(base_directory, &mut paths);
    paths.sort();
    paths
}

fn collect_html_files(dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_html_files(&p, out);
        } else if p
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("html"))
        {
            out.push(p.to_string_lossy().into_owned());
        }
    }
}

/// `block-template-utils.php::_add_block_template_info( $template_item )`
pub fn add_block_template_info(
    mut item: BlockTemplateFile,
    custom_templates: &BTreeMap<String, (String, Vec<String>)>,
) -> BlockTemplateFile {
    if let Some((title, post_types)) = custom_templates.get(&item.slug) {
        item.title = Some(title.clone());
        item.post_types = Some(post_types.clone());
    }
    item
}

/// `block-template-utils.php::_add_block_template_part_area_info( $template_info )`
pub fn add_block_template_part_area_info(
    mut info: BlockTemplateFile,
    template_parts: &BTreeMap<String, (String, String)>,
) -> BlockTemplateFile {
    if let Some((title, area)) = template_parts.get(&info.slug) {
        info.title = Some(title.clone());
        let valid = matches!(
            area.as_str(),
            "header" | "footer" | "uncategorized" | "navigation-overlay"
        );
        info.area = Some(if valid {
            area.clone()
        } else {
            "uncategorized".to_string()
        });
    } else {
        info.area = Some("uncategorized".to_string());
    }
    info
}

/// `block-template-utils.php::_get_block_template_file( $template_type, $slug )`
pub fn get_block_template_file(
    template_type: &str,
    slug: &str,
    theme_slug: &str,
    theme_dir: &Path,
    custom_templates: &BTreeMap<String, (String, Vec<String>)>,
    template_parts: &BTreeMap<String, (String, String)>,
) -> Option<BlockTemplateFile> {
    if template_type != "wp_template" && template_type != "wp_template_part" {
        return None;
    }
    let folders = get_block_theme_folders(Some(theme_dir));
    let sub = if template_type == "wp_template_part" {
        folders.wp_template_part
    } else {
        folders.wp_template
    };
    let root = std::fs::canonicalize(theme_dir.join(sub)).ok()?;
    let candidate = std::fs::canonicalize(root.join(format!("{slug}.html"))).ok()?;
    if !candidate.starts_with(&root) {
        return None;
    }
    let item = BlockTemplateFile {
        slug: slug.to_string(),
        path: candidate.to_string_lossy().into_owned(),
        theme: theme_slug.to_string(),
        template_type: template_type.to_string(),
        title: None,
        area: None,
        post_types: None,
    };
    if template_type == "wp_template_part" {
        Some(add_block_template_part_area_info(item, template_parts))
    } else {
        Some(add_block_template_info(item, custom_templates))
    }
}

/// `block-template-utils.php::_get_block_templates_files( $template_type, $query = array() )`
#[allow(clippy::too_many_arguments)]
pub fn get_block_templates_files(
    template_type: &str,
    theme_slug: &str,
    theme_dir: &Path,
    slug_in: &[&str],
    slug_not_in: &[&str],
    area: Option<&str>,
    post_type: Option<&str>,
    default_slugs: &[&str],
    custom_templates: &BTreeMap<String, (String, Vec<String>)>,
    template_parts: &BTreeMap<String, (String, String)>,
) -> Option<Vec<BlockTemplateFile>> {
    if template_type != "wp_template" && template_type != "wp_template_part" {
        return None;
    }
    let folders = get_block_theme_folders(Some(theme_dir));
    let sub = if template_type == "wp_template_part" {
        folders.wp_template_part
    } else {
        folders.wp_template
    };
    let base_dir = theme_dir.join(sub);
    let marker = format!("/{sub}/");
    let mut results = Vec::new();
    for file_path in get_block_templates_paths(&base_dir) {
        let Some(pos) = file_path.find(&marker) else {
            continue;
        };
        let rest = &file_path[pos + marker.len()..];
        let Some(slug) = rest.strip_suffix(".html").map(str::to_string) else {
            continue;
        };
        if !slug_in.is_empty() && !slug_in.contains(&slug.as_str()) {
            continue;
        }
        if !slug_not_in.is_empty() && slug_not_in.contains(&slug.as_str()) {
            continue;
        }
        let item = BlockTemplateFile {
            slug: slug.clone(),
            path: file_path,
            theme: theme_slug.to_string(),
            template_type: template_type.to_string(),
            title: None,
            area: None,
            post_types: None,
        };
        if template_type == "wp_template_part" {
            let cand = add_block_template_part_area_info(item, template_parts);
            if area.is_none() || cand.area.as_deref() == area {
                results.push(cand);
            }
        } else {
            let cand = add_block_template_info(item, custom_templates);
            let is_custom = !default_slugs.contains(&slug.as_str());
            let matches_pt = match post_type {
                None | Some("") => true,
                Some(pt) => {
                    cand.post_types
                        .as_ref()
                        .is_some_and(|pts| pts.iter().any(|p| p == pt))
                        || (cand.post_types.is_none() && is_custom)
                }
            };
            if matches_pt {
                results.push(cand);
            }
        }
    }
    Some(results)
}

/// `block-template-utils.php::_build_block_template_result_from_file( $template_file, $template_type )`
pub fn build_block_template_result_from_file(
    file: &BlockTemplateFile,
    template_type: &str,
    default_types: &BTreeMap<&str, (&str, &str)>,
) -> BuiltBlockTemplate {
    let content = std::fs::read_to_string(&file.path).unwrap_or_default();
    let mut title = file
        .title
        .clone()
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| file.slug.clone());
    let mut description = String::new();
    let mut is_custom = true;
    if template_type == "wp_template"
        && let Some((dt, dd)) = default_types.get(file.slug.as_str())
    {
        title = (*dt).to_string();
        description = (*dd).to_string();
        is_custom = false;
    }
    BuiltBlockTemplate {
        wp_id: None,
        id: format!("{}//{}", file.theme, file.slug),
        theme: file.theme.clone(),
        content,
        slug: file.slug.clone(),
        source: "theme".to_string(),
        origin: None,
        template_type: template_type.to_string(),
        description,
        title,
        status: "publish".to_string(),
        has_theme_file: true,
        is_custom,
        area: if template_type == "wp_template_part" {
            file.area.clone()
        } else {
            None
        },
        post_types: if template_type == "wp_template" {
            file.post_types.clone()
        } else {
            None
        },
    }
}

/// `block-template-utils.php::_wp_build_title_and_description_for_single_post_type_block_template`
pub fn build_title_and_description_for_single_post_type_block_template(
    post_type_singular: &str,
    slug: &str,
    found_post_title: Option<&str>,
    same_title_count: usize,
) -> (bool, String, String) {
    let Some(post_title) = found_post_title else {
        return (
            false,
            format!("Not found: {post_type_singular} ({slug})"),
            String::new(),
        );
    };
    let mut title = format!("{post_type_singular}: {post_title}");
    if same_title_count > 1 {
        title = format!("{title} ({slug})");
    }
    let description = format!("Template for {post_title}");
    (true, title, description)
}

/// `block-template-utils.php::_wp_build_title_and_description_for_taxonomy_block_template`
pub fn build_title_and_description_for_taxonomy_block_template(
    taxonomy_singular: &str,
    slug: &str,
    found_term_name: Option<&str>,
    same_name_count: usize,
) -> (bool, String, String) {
    let Some(term_name) = found_term_name else {
        return (
            false,
            format!("Not found: {taxonomy_singular} ({slug})"),
            String::new(),
        );
    };
    let mut title = format!("{taxonomy_singular}: {term_name}");
    if same_name_count > 1 {
        title = format!("{title} ({slug})");
    }
    let description = format!("Template for {term_name}");
    (true, title, description)
}

/// Input fields representing a template post for `_build_block_template_object_from_post_object`.
#[derive(Debug, Clone)]
pub struct TemplatePostInput<'a> {
    pub id: u64,
    pub post_name: &'a str,
    pub post_type: &'a str,
    pub post_title: &'a str,
    pub post_excerpt: &'a str,
    pub post_content: &'a str,
    pub post_status: &'a str,
}

/// `block-template-utils.php::_build_block_template_object_from_post_object`
#[allow(clippy::too_many_arguments)]
pub fn build_block_template_object_from_post_object(
    post: &TemplatePostInput<'_>,
    wp_theme: Option<&str>,
    template_part_area: Option<&str>,
    origin: Option<&str>,
    is_wp_suggestion: bool,
    has_theme_file: bool,
    default_slugs: &[&str],
) -> Result<BuiltBlockTemplate, String> {
    let Some(theme) = wp_theme.filter(|s| !s.is_empty()) else {
        return Err("template_missing_theme".to_string());
    };
    let mut is_custom = !is_wp_suggestion;
    if post.post_type == "wp_template" && default_slugs.contains(&post.post_name) {
        is_custom = false;
    }
    Ok(BuiltBlockTemplate {
        wp_id: Some(post.id),
        id: format!("{theme}//{}", post.post_name),
        theme: theme.to_string(),
        content: post.post_content.to_string(),
        slug: post.post_name.to_string(),
        source: "custom".to_string(),
        origin: origin.filter(|s| !s.is_empty()).map(str::to_string),
        template_type: post.post_type.to_string(),
        description: post.post_excerpt.to_string(),
        title: post.post_title.to_string(),
        status: post.post_status.to_string(),
        has_theme_file,
        is_custom,
        area: if post.post_type == "wp_template_part" {
            template_part_area.map(str::to_string)
        } else {
            None
        },
        post_types: None,
    })
}

/// `block-template-utils.php::_build_block_template_result_from_post`
#[allow(clippy::too_many_arguments)]
pub fn build_block_template_result_from_post(
    post: &TemplatePostInput<'_>,
    wp_theme: Option<&str>,
    template_part_area: Option<&str>,
    origin: Option<&str>,
    is_wp_suggestion: bool,
    has_theme_file: bool,
    default_slugs: &[&str],
) -> Result<BuiltBlockTemplate, String> {
    build_block_template_object_from_post_object(
        post,
        wp_theme,
        template_part_area,
        origin,
        is_wp_suggestion,
        has_theme_file,
        default_slugs,
    )
}

/// `block-template-utils.php::block_template_part( $part )`
pub fn block_template_part(part_content: Option<&str>) -> String {
    part_content.unwrap_or("").to_string()
}

/// `block-template-utils.php::block_header_area()`
pub fn block_header_area(header_content: Option<&str>) -> String {
    block_template_part(header_content)
}

/// `block-template-utils.php::block_footer_area()`
pub fn block_footer_area(footer_content: Option<&str>) -> String {
    block_template_part(footer_content)
}

/// `block-template-utils.php::wp_generate_block_templates_export_file()`
/// Builds the expected archive entry manifest and theme.json schema URI.
pub fn build_block_templates_export_manifest(
    template_slugs: &[&str],
    part_slugs: &[&str],
    wp_version: &str,
) -> (Vec<String>, String) {
    let mut entries = vec!["templates/".to_string(), "parts/".to_string()];
    for s in template_slugs {
        entries.push(format!("templates/{s}.html"));
    }
    for s in part_slugs {
        entries.push(format!("parts/{s}.html"));
    }
    entries.push("theme.json".to_string());
    let ver_short = wp_version.get(..3).unwrap_or(wp_version);
    let schema = format!("https://schemas.wp.org/wp/{ver_short}/theme.json");
    (entries, schema)
}

/// `block-template-utils.php::inject_ignored_hooked_blocks_metadata_attributes( $changes, $deprecated = null )`
pub fn inject_ignored_hooked_blocks_metadata_attributes(
    post_content: Option<&str>,
    has_hooked_blocks_or_filter: bool,
    post_type: &str,
    existing_ignored: &[String],
    newly_ignored: &[String],
) -> (Option<String>, Option<String>) {
    let Some(content) = post_content else {
        return (None, None);
    };
    if !has_hooked_blocks_or_filter {
        return (Some(content.to_string()), None);
    }
    if post_type == "wp_template_part" {
        let mut merged: Vec<String> = Vec::new();
        for item in existing_ignored.iter().chain(newly_ignored.iter()) {
            if !merged.contains(item) {
                merged.push(item.clone());
            }
        }
        let meta = if merged.is_empty() {
            None
        } else {
            Some(json!(merged).to_string().replace('/', "\\/"))
        };
        return (Some(content.to_string()), meta);
    }
    (Some(content.to_string()), None)
}
