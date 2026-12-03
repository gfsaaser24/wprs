//! Port of `wp-includes/template.php` (WordPress 7.1.4):
//! `get_query_template`, all 18 `get_*_template` helpers, `wp_set_template_globals`,
//! `_wp_is_template_path_allowed`, `locate_template`, `load_template`, and the
//! template enhancement output buffer functions.

use crate::classic::hierarchy::{
    SingleObject, archive_templates, attachment_templates, author_templates, embed_templates,
    normalize_path, page_templates, sanitize_type, single_templates, taxonomy_templates,
    term_templates,
};
use std::collections::HashSet;
use std::path::Path;
use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

pub const PHP_OUTPUT_HANDLER_CLEAN: i64 = 2;

/// Environment state for `wp-includes/template.php` functions.
#[derive(Debug, Default)]
pub struct TemplateEnv {
    pub stylesheet: String,
    pub template: String,
    pub stylesheet_dir: String,
    pub template_dir: String,
    pub compat_dir: String,
    pub wp_stylesheet_path: Option<String>,
    pub wp_template_path: Option<String>,
    pub loaded_once: HashSet<String>,
    pub loaded_log: Vec<(String, bool, Value)>,
    pub headers: Vec<String>,
    pub default_mimetype: String,
    pub query_post_types: Vec<Vec<u8>>,
    pub post_type_has_archive: bool,
    pub queried_author: Option<(Vec<u8>, i64)>,
    pub queried_term: Option<(Vec<u8>, Vec<u8>, Vec<u8>)>,
    pub queried_page_id: i64,
    pub queried_page_template: Vec<u8>,
    pub queried_pagename: Vec<u8>,
    pub queried_post_type: Vec<u8>,
    pub queried_post_name: Vec<u8>,
    pub queried_post_format: Vec<u8>,
    pub queried_attachment_mime: Option<Vec<u8>>,
}

impl TemplateEnv {
    pub fn is_child_theme(&self) -> bool {
        self.template_dir != self.stylesheet_dir
    }
}

fn text(bytes: &[u8]) -> Value {
    Value::String(bytes.to_vec())
}

fn vec_to_php_array(items: &[Vec<u8>]) -> Value {
    let mut a = PhpArray::new();
    for (i, item) in items.iter().enumerate() {
        a.insert(Key::Int(i as i64), Value::String(item.clone()));
    }
    Value::Array(a)
}

fn php_array_to_vecs(val: Value) -> Vec<Vec<u8>> {
    match val {
        Value::Array(a) => a.iter().map(|(_, v)| v.to_string_bytes()).collect(),
        _ => Vec::new(),
    }
}

fn trailingslashit_bytes(path: &[u8]) -> Vec<u8> {
    let mut out = path.to_vec();
    while out.ends_with(b"/") || out.ends_with(b"\\") {
        out.pop();
    }
    out.push(b'/');
    out
}

/// Checks `#(?:^|/)\.\.[. ]*(?:/|$)#` on normalized path.
fn has_dotdot_segment(normalized: &[u8]) -> bool {
    for seg in normalized.split(|&b| b == b'/') {
        if seg.len() >= 2
            && seg[0] == b'.'
            && seg[1] == b'.'
            && seg[2..].iter().all(|&b| b == b'.' || b == b' ')
        {
            return true;
        }
    }
    false
}

/// Port of `wp_set_template_globals()`.
pub fn wp_set_template_globals(env: &mut TemplateEnv) {
    env.wp_stylesheet_path = Some(env.stylesheet_dir.clone());
    env.wp_template_path = Some(env.template_dir.clone());
}

/// Port of `_wp_is_template_path_allowed( $path )`.
pub fn wp_is_template_path_allowed(env: &TemplateEnv, path: &str) -> bool {
    let normalized = normalize_path(path.as_bytes());
    if !has_dotdot_segment(&normalized) {
        return true;
    }

    let Ok(real_path) = std::fs::canonicalize(path) else {
        return false;
    };
    let real_path_norm =
        trailingslashit_bytes(&normalize_path(real_path.to_string_lossy().as_bytes()));

    let stylesheet_path = env.wp_stylesheet_path.as_deref().unwrap_or("");
    let template_path = env.wp_template_path.as_deref().unwrap_or("");
    let mut directories: Vec<String> = vec![
        stylesheet_path.to_string(),
        template_path.to_string(),
        env.compat_dir.clone(),
    ];

    if env.stylesheet.contains('/')
        && let Some(parent) = Path::new(stylesheet_path).parent()
    {
        directories.push(parent.to_string_lossy().into_owned());
    }
    if env.template.contains('/')
        && let Some(parent) = Path::new(template_path).parent()
    {
        directories.push(parent.to_string_lossy().into_owned());
    }

    for dir in directories {
        if dir.is_empty() {
            continue;
        }
        let Ok(real_dir) = std::fs::canonicalize(&dir) else {
            continue;
        };
        let real_dir_norm =
            trailingslashit_bytes(&normalize_path(real_dir.to_string_lossy().as_bytes()));
        if real_path_norm.starts_with(&real_dir_norm) {
            return true;
        }
    }

    false
}

/// Port of `load_template( $_template_file, $load_once = true, $args = array() )`.
pub fn load_template<C: HookContext>(
    ctx: &mut C,
    env: &mut TemplateEnv,
    template_file: &str,
    load_once: bool,
    args: Value,
) {
    do_action(
        ctx,
        "wp_before_load_template",
        &[
            text(template_file.as_bytes()),
            Value::Bool(load_once),
            args.clone(),
        ],
    );

    if load_once {
        if env.loaded_once.insert(template_file.to_string()) {
            env.loaded_log
                .push((template_file.to_string(), true, args.clone()));
        }
    } else {
        env.loaded_log
            .push((template_file.to_string(), false, args.clone()));
    }

    do_action(
        ctx,
        "wp_after_load_template",
        &[text(template_file.as_bytes()), Value::Bool(load_once), args],
    );
}

/// Port of `locate_template( $template_names, $load = false, $load_once = true, $args = array() )`.
pub fn locate_template<C: HookContext>(
    ctx: &mut C,
    env: &mut TemplateEnv,
    template_names: &[Vec<u8>],
    load: bool,
    load_once: bool,
    args: Value,
) -> String {
    if env.wp_stylesheet_path.is_none() || env.wp_template_path.is_none() {
        wp_set_template_globals(env);
    }

    let is_child = env.is_child_theme();
    let stylesheet_path = env.wp_stylesheet_path.clone().unwrap_or_default();
    let template_path = env.wp_template_path.clone().unwrap_or_default();
    let compat_dir = env.compat_dir.clone();

    let mut located = String::new();
    for raw_name in template_names {
        if raw_name.is_empty() || raw_name == b"0" {
            continue;
        }
        let name = String::from_utf8_lossy(raw_name);
        let c1 = format!("{stylesheet_path}/{name}");
        let c2 = format!("{template_path}/{name}");
        let c3 = format!("{compat_dir}/{name}");

        let candidate = if Path::new(&c1).exists() {
            c1
        } else if is_child && Path::new(&c2).exists() {
            c2
        } else if !compat_dir.is_empty() && Path::new(&c3).exists() {
            c3
        } else {
            continue;
        };

        if wp_is_template_path_allowed(env, &candidate) {
            located = candidate;
            break;
        }
    }

    if load && !located.is_empty() {
        load_template(ctx, env, &located, load_once, args);
    }

    located
}

/// Port of `get_query_template( $type, $templates = array() )`.
pub fn get_query_template<C: HookContext>(
    ctx: &mut C,
    env: &mut TemplateEnv,
    kind: &str,
    templates: Vec<Vec<u8>>,
) -> String {
    let kind = sanitize_type(kind);
    let templates = if templates.is_empty() {
        vec![format!("{kind}.php").into_bytes()]
    } else {
        templates
    };

    let filtered = apply_filters(
        ctx,
        &format!("{kind}_template_hierarchy"),
        vec_to_php_array(&templates),
        &[],
    );
    let templates = php_array_to_vecs(filtered);
    let template = locate_template(
        ctx,
        env,
        &templates,
        false,
        true,
        Value::Array(PhpArray::new()),
    );

    let out = apply_filters(
        ctx,
        &format!("{kind}_template"),
        text(template.as_bytes()),
        &[text(kind.as_bytes()), vec_to_php_array(&templates)],
    );
    String::from_utf8_lossy(&out.to_string_bytes()).into_owned()
}

pub fn get_index_template<C: HookContext>(ctx: &mut C, env: &mut TemplateEnv) -> String {
    get_query_template(ctx, env, "index", Vec::new())
}

pub fn get_404_template<C: HookContext>(ctx: &mut C, env: &mut TemplateEnv) -> String {
    get_query_template(ctx, env, "404", Vec::new())
}

pub fn get_archive_template<C: HookContext>(ctx: &mut C, env: &mut TemplateEnv) -> String {
    let post_types: Vec<Vec<u8>> = env
        .query_post_types
        .iter()
        .filter(|pt| !pt.is_empty() && pt.as_slice() != b"0")
        .cloned()
        .collect();
    let templates = archive_templates(&post_types);
    get_query_template(ctx, env, "archive", templates)
}

pub fn get_post_type_archive_template<C: HookContext>(
    ctx: &mut C,
    env: &mut TemplateEnv,
) -> String {
    if !env.post_type_has_archive {
        return String::new();
    }
    get_archive_template(ctx, env)
}

pub fn get_author_template<C: HookContext>(ctx: &mut C, env: &mut TemplateEnv) -> String {
    let templates = author_templates(
        env.queried_author
            .as_ref()
            .map(|(n, id)| (n.as_slice(), *id)),
    );
    get_query_template(ctx, env, "author", templates)
}

pub fn get_category_template<C: HookContext>(ctx: &mut C, env: &mut TemplateEnv) -> String {
    let templates = term_templates(
        "category",
        env.queried_term
            .as_ref()
            .map(|(_, slug, id)| (slug.as_slice(), id.as_slice())),
    );
    get_query_template(ctx, env, "category", templates)
}

pub fn get_tag_template<C: HookContext>(ctx: &mut C, env: &mut TemplateEnv) -> String {
    let templates = term_templates(
        "tag",
        env.queried_term
            .as_ref()
            .map(|(_, slug, id)| (slug.as_slice(), id.as_slice())),
    );
    get_query_template(ctx, env, "tag", templates)
}

pub fn get_taxonomy_template<C: HookContext>(ctx: &mut C, env: &mut TemplateEnv) -> String {
    let templates = taxonomy_templates(
        env.queried_term
            .as_ref()
            .map(|(tax, slug, id)| (tax.as_slice(), slug.as_slice(), id.as_slice())),
    );
    get_query_template(ctx, env, "taxonomy", templates)
}

pub fn get_date_template<C: HookContext>(ctx: &mut C, env: &mut TemplateEnv) -> String {
    get_query_template(ctx, env, "date", Vec::new())
}

pub fn get_home_template<C: HookContext>(ctx: &mut C, env: &mut TemplateEnv) -> String {
    get_query_template(
        ctx,
        env,
        "home",
        vec![b"home.php".to_vec(), b"index.php".to_vec()],
    )
}

pub fn get_front_page_template<C: HookContext>(ctx: &mut C, env: &mut TemplateEnv) -> String {
    get_query_template(ctx, env, "frontpage", vec![b"front-page.php".to_vec()])
}

pub fn get_privacy_policy_template<C: HookContext>(ctx: &mut C, env: &mut TemplateEnv) -> String {
    get_query_template(
        ctx,
        env,
        "privacypolicy",
        vec![b"privacy-policy.php".to_vec()],
    )
}

pub fn get_page_template<C: HookContext>(ctx: &mut C, env: &mut TemplateEnv) -> String {
    let mut pagename = env.queried_pagename.clone();
    if (pagename.is_empty() || pagename == b"0") && env.queried_page_id != 0 {
        pagename = env.queried_post_name.clone();
    }
    let templates = page_templates(&env.queried_page_template, &pagename, env.queried_page_id);
    get_query_template(ctx, env, "page", templates)
}

pub fn get_search_template<C: HookContext>(ctx: &mut C, env: &mut TemplateEnv) -> String {
    get_query_template(ctx, env, "search", Vec::new())
}

pub fn get_single_template<C: HookContext>(ctx: &mut C, env: &mut TemplateEnv) -> String {
    let obj = if env.queried_post_type.is_empty() || env.queried_post_type == b"0" {
        None
    } else {
        Some(SingleObject {
            post_type: &env.queried_post_type,
            post_name: &env.queried_post_name,
            template: &env.queried_page_template,
        })
    };
    let templates = single_templates(obj);
    get_query_template(ctx, env, "single", templates)
}

pub fn get_embed_template<C: HookContext>(ctx: &mut C, env: &mut TemplateEnv) -> String {
    let obj = if env.queried_post_type.is_empty() || env.queried_post_type == b"0" {
        None
    } else {
        Some((
            env.queried_post_type.as_slice(),
            env.queried_post_format.as_slice(),
        ))
    };
    let templates = embed_templates(obj);
    get_query_template(ctx, env, "embed", templates)
}

pub fn get_singular_template<C: HookContext>(ctx: &mut C, env: &mut TemplateEnv) -> String {
    get_query_template(ctx, env, "singular", Vec::new())
}

pub fn get_attachment_template<C: HookContext>(ctx: &mut C, env: &mut TemplateEnv) -> String {
    let templates = attachment_templates(env.queried_attachment_mime.as_deref());
    get_query_template(ctx, env, "attachment", templates)
}

fn load_named_template<C: HookContext>(
    ctx: &mut C,
    env: &mut TemplateEnv,
    base: &str,
    name: Option<&str>,
    args: Value,
) -> bool {
    let name_val = match name {
        Some(n) => text(n.as_bytes()),
        None => Value::Null,
    };
    do_action(ctx, &format!("get_{base}"), &[name_val, args.clone()]);

    let mut templates = Vec::new();
    if let Some(n) = name
        && !n.is_empty()
    {
        templates.push(format!("{base}-{n}.php").into_bytes());
    }
    templates.push(format!("{base}.php").into_bytes());

    !locate_template(ctx, env, &templates, true, true, args).is_empty()
}

/// Port of `wp-includes/general-template.php::get_header()`.
pub fn get_header<C: HookContext>(
    ctx: &mut C,
    env: &mut TemplateEnv,
    name: Option<&str>,
    args: Value,
) -> bool {
    load_named_template(ctx, env, "header", name, args)
}

/// Port of `wp-includes/general-template.php::get_footer()`.
pub fn get_footer<C: HookContext>(
    ctx: &mut C,
    env: &mut TemplateEnv,
    name: Option<&str>,
    args: Value,
) -> bool {
    load_named_template(ctx, env, "footer", name, args)
}

/// Port of `wp-includes/general-template.php::get_sidebar()`.
pub fn get_sidebar<C: HookContext>(
    ctx: &mut C,
    env: &mut TemplateEnv,
    name: Option<&str>,
    args: Value,
) -> bool {
    load_named_template(ctx, env, "sidebar", name, args)
}

// ---------------------------------------------------------------------------
// Template enhancement output buffer (WP 6.9+)
// ---------------------------------------------------------------------------

fn php_is_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Int(i) => *i != 0,
        Value::Float(f) => *f != 0.0,
        Value::String(s) => !s.is_empty() && s.as_slice() != b"0",
        Value::Array(a) => !a.is_empty(),
        Value::Object { .. } => true,
    }
}

/// Port of `wp_should_output_buffer_template_for_enhancement()`.
pub fn wp_should_output_buffer_template_for_enhancement<C: HookContext>(ctx: &mut C) -> bool {
    let has_buf = !matches!(
        ctx.hooks()
            .has("wp_template_enhancement_output_buffer", None, None),
        Value::Bool(false)
    );
    let has_fin = !matches!(
        ctx.hooks().has_action(
            "wp_finalized_template_enhancement_output_buffer",
            None,
            None
        ),
        Value::Bool(false)
    );
    let filtered = apply_filters(
        ctx,
        "wp_should_output_buffer_template_for_enhancement",
        Value::Bool(has_buf || has_fin),
        &[],
    );
    php_is_truthy(&filtered)
}

/// Port of `wp_start_template_enhancement_output_buffer()`.
pub fn wp_start_template_enhancement_output_buffer<C: HookContext>(ctx: &mut C) -> bool {
    if !wp_should_output_buffer_template_for_enhancement(ctx) {
        return false;
    }
    do_action(ctx, "wp_template_enhancement_output_buffer_started", &[]);
    true
}

/// Port of `wp_finalize_template_enhancement_output_buffer( string $output, int $phase )`.
pub fn wp_finalize_template_enhancement_output_buffer<C: HookContext>(
    ctx: &mut C,
    env: &TemplateEnv,
    output: &[u8],
    phase: i64,
) -> Vec<u8> {
    if (phase & PHP_OUTPUT_HANDLER_CLEAN) != 0 {
        return output.to_vec();
    }

    let is_html_type = |mt: &str| matches!(mt, "text/html" | "application/xhtml+xml");
    let mut is_html: Option<bool> = None;
    for header in &env.headers {
        let lower = header.to_ascii_lowercase();
        if let Some((name, val)) = lower.split_once(':')
            && name == "content-type"
        {
            let media = val
                .split(';')
                .next()
                .unwrap_or("")
                .trim_matches(|c| c == ' ' || c == '\t');
            is_html = Some(is_html_type(media));
            break;
        }
    }
    let is_html = is_html.unwrap_or_else(|| {
        let def = if env.default_mimetype.is_empty() {
            "text/html"
        } else {
            env.default_mimetype.as_str()
        };
        is_html_type(def)
    });

    if !is_html {
        do_action(
            ctx,
            "wp_finalized_template_enhancement_output_buffer",
            &[text(output)],
        );
        return output.to_vec();
    }

    let filtered = apply_filters(
        ctx,
        "wp_template_enhancement_output_buffer",
        text(output),
        &[text(output)],
    )
    .to_string_bytes();

    do_action(
        ctx,
        "wp_finalized_template_enhancement_output_buffer",
        &[text(&filtered)],
    );

    filtered
}
