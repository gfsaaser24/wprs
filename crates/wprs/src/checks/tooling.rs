//! CLI tooling subcommands (`wprs install`, `import`, `new`, `doctor`, `build`).

use crate::{Ctx, config, install};
use serde_json::json;
use std::{path::Path, sync::Arc};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub fn install_schema(config: &Path) -> Result<()> {
    let config = config::Config::read(config)?;
    let count = wprs_db::Database::create_fresh_schema(&config.database)?;
    println!(
        "{}",
        json!({"tables_created": count, "ready_to_serve": false,
        "next": "Default options, roles and first-run content are not implemented; no ownership marker was written"})
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn install(
    config: &Path,
    url: &str,
    title: &str,
    admin_user: &str,
    admin_email: &str,
    admin_password_stdin: bool,
    private: bool,
    multisite: bool,
    subdomains: bool,
    network_title: Option<&str>,
) -> Result<()> {
    let config = config::Config::read(config)?;
    let enable_multisite = multisite || config.is_multisite();
    let use_subdomains = subdomains || config.subdomain_install();
    // Until locale/theme discovery is integrated, refuse non-default
    // choices before creating any schema rather than silently ignoring them.
    for (name, expected) in [
        ("WPLANG", "en_US"),
        ("WP_DEFAULT_THEME", "twentytwentyfive"),
    ] {
        if let Some(value) = config.wordpress.get(name) {
            match value {
                config::Constant::String(value)
                    if value == expected || (name == "WPLANG" && value.is_empty()) => {}
                _ => {
                    return Err(format!("Installer {name} selection is not implemented").into());
                }
            }
        }
    }
    let url = url.trim_end_matches('/').to_string();
    if !(url.starts_with("http://") || url.starts_with("https://"))
        || url.contains(['\'', '"', '<', '>', '\\', ' '])
    {
        return Err("--url must be an absolute http(s) site address".into());
    }
    if admin_user.trim().is_empty() {
        return Err("--admin-user is required".into());
    }
    let password = if admin_password_stdin {
        let mut line = String::new();
        std::io::stdin().read_line(&mut line)?;
        let line = line.trim_end_matches(['\r', '\n']).to_string();
        if line.trim().is_empty() {
            return Err("The administrator password read from stdin is empty".into());
        }
        line
    } else {
        String::new()
    };
    let force_ssl_admin = matches!(
        config.wordpress.get("FORCE_SSL_ADMIN"),
        Some(config::Constant::Bool(true))
    );
    let (tables, installed) = install::install_site(
        &config.database,
        Arc::new(config.mail.clone()),
        &wprs_admin::upgrade::Install {
            title: title.as_bytes(),
            user_name: admin_user.as_bytes(),
            user_email: admin_email.as_bytes(),
            public: !private,
            password: password.as_bytes(),
            url: &url,
            is_ssl: url.starts_with("https://"),
            force_ssl_admin,
            language: b"",
        },
    )
    .map_err(|error| -> Box<dyn std::error::Error> { error.into() })?;
    let mut total_tables = tables;
    if enable_multisite {
        let database = Arc::new(wprs_db::Database::connect(&config.database)?);
        let connection = database.connection()?;
        let mut ctx = Ctx {
            is_multisite: true,
            subdomain_install: use_subdomains,
            ..Ctx::new("INSTALL", database, connection)
        };
        let net_title = network_title
            .map(str::to_string)
            .unwrap_or_else(|| format!("{title} Sites"));
        crate::admin::multisite_ops::install_multisite_network(
            &mut ctx,
            &url,
            &net_title,
            admin_email,
            installed.user_id,
            admin_user.trim(),
            use_subdomains,
        )
        .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
        total_tables += wprs_db::schema::MS_GLOBAL_TABLES.len();
    }
    println!(
        "{}",
        json!({"tables_created": total_tables, "url": installed.url, "user_id": installed.user_id,
        "user_created": installed.user_created, "generated_password": installed.generated_password,
        "multisite": enable_multisite,
        "ready_to_serve": true,
        "next": "Run `wprs serve --config <config> --root <site> --listen <addr>` to start the server"})
    );
    Ok(())
}

pub fn import_wxr(
    config: &Path,
    file: &Path,
    user: u64,
    authors: &str,
    import_attachment_metadata: bool,
    fetch_attachments: bool,
    debug: bool,
) -> Result<()> {
    use crate::wxr::import::{AuthorMappingInput, AuthorMode, ImportOptions, import_wxr_file};
    let author_mode = if authors == "skip" {
        AuthorMode::Skip
    } else if authors == "create" {
        AuthorMode::Create
    } else if let Some(json_str) = authors.strip_prefix("map:") {
        let entries: Vec<AuthorMappingInput> = serde_json::from_str(json_str)?;
        AuthorMode::Map { entries }
    } else {
        return Err(format!(
            "invalid --authors value {authors:?}: expected skip, create, or map:<json>"
        )
        .into());
    };
    let config = config::Config::read(config)?;
    let database = Arc::new(wprs_db::Database::connect(&config.database)?);
    let mut ctx = Ctx::new("IMPORT", Arc::clone(&database), database.connection()?);
    ctx.secrets = Arc::new(config.secrets());
    let options = ImportOptions {
        current_user_id: user,
        authors: author_mode,
        allow_create_users: true,
        fetch_attachments,
        import_attachment_metadata,
        debug,
    };
    let report = import_wxr_file(&mut ctx, file, &options)?;
    println!("{}", serde_json::to_string(&report)?);
    Ok(())
}

/// One `query-check --block`/`--canvas` row. `custom_css` (the inline data of
/// the wp-block-custom-css handle) and `support_styles` (what the
/// wp_enqueue_block_support_styles closures print) are present only when
/// non-empty.
fn block_probe_output(ctx: &mut Ctx, path: &str, html: &[u8]) -> serde_json::Value {
    let mut row = json!({"path": path, "html": String::from_utf8_lossy(html), "styles": ctx.render.enqueued_styles, "layout_css": ctx.theme.layout_styles.css(), "variation_css": ctx.theme.variation_styles.join("\n")});
    let custom_css = wprs_theme::custom_css::styles(ctx).join("\n");
    if !custom_css.is_empty() {
        row["custom_css"] = json!(custom_css);
    }
    let support_styles = wprs_theme::block_settings::printed(ctx);
    if !support_styles.is_empty() {
        row["support_styles"] = json!(String::from_utf8_lossy(&support_styles));
    }
    row
}

/// Extension kind scaffolded by `wprs new <plugin|theme> <name>` (SPEC §9.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtensionKind {
    Plugin,
    Theme,
}

fn validate_extension_slug(name: &str) -> Result<String> {
    let slug = name.trim();
    if slug.is_empty() || slug.len() > 64 {
        return Err("extension slug must be 1..=64 characters".into());
    }
    if slug.starts_with('-')
        || slug.ends_with('-')
        || slug.contains("--")
        || !slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(format!(
            "invalid extension slug {slug:?}: use lowercase ASCII letters, digits, and single hyphens"
        )
        .into());
    }
    Ok(slug.to_owned())
}

fn title_case_slug(slug: &str) -> String {
    slug.split('-')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn pascal_case_slug(slug: &str) -> String {
    let raw: String = slug
        .split('-')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect();
    if raw.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("Ext{raw}")
    } else {
        raw
    }
}

/// Scaffold a new Rust plugin or theme under `wp-content/{plugins,themes}/<slug>/`.
pub fn scaffold_extension(
    kind: ExtensionKind,
    name: &str,
    root: &Path,
) -> Result<serde_json::Value> {
    let slug = validate_extension_slug(name)?;
    let (subdir, kind_str, crate_prefix) = match kind {
        ExtensionKind::Plugin => ("wp-content/plugins", "plugin", "wprs-plugin"),
        ExtensionKind::Theme => ("wp-content/themes", "theme", "wprs-theme"),
    };
    let dir = root.join(subdir).join(&slug);
    if dir.exists() {
        return Err(format!("destination already exists: {}", dir.display()).into());
    }
    let src_dir = dir.join("src");
    std::fs::create_dir_all(&src_dir)?;

    let title = title_case_slug(&slug);
    let struct_name = pascal_case_slug(&slug);
    let sdk_version = wprs_sdk::SDK_VERSION;
    let crate_name = format!("{crate_prefix}-{slug}");

    let mut created_files = Vec::new();
    match kind {
        ExtensionKind::Plugin => {
            let cargo_toml = format!(
                r#"[package]
name = "{crate_name}"
version = "0.1.0"
edition = "2024"
license = "GPL-2.0-or-later"
description = "{title} plugin for wprs"

[package.metadata.wprs]
name = "{title}"
version = "0.1.0"
description = "{title} plugin for wprs."
author = ""
text_domain = "{slug}"
sdk_version = "{sdk_version}"

[dependencies]
wprs-sdk = {{ path = "../../../crates/wprs-sdk" }}
"#
            );
            let lib_rs = format!(
                r#"#![forbid(unsafe_code)]
//! {title} — WPRS plugin scaffolded by `wprs new plugin {slug}`.

use wprs_sdk::prelude::*;

pub struct {struct_name};

impl<C> Plugin<C> for {struct_name}
where
    C: wprs_sdk::core_hooks::HookContext + 'static,
{{
    fn meta(&self) -> PluginMeta {{
        PluginMeta::new("{slug}", "{title}", "0.1.0")
            .with_description("{title} plugin for wprs.")
            .with_text_domain("{slug}")
    }}

    fn load(&self, cx: &mut C) {{
        add_filter(cx, hooks::THE_CONTENT, 10, |_cx, content: String| content);
    }}
}}
"#
            );
            let descriptor_php = format!(
                r#"<?php
/**
 * Plugin Name: {title}
 * Description: {title} plugin for wprs.
 * Version: 0.1.0
 * Text Domain: {slug}
 */
"#
            );
            std::fs::write(dir.join("Cargo.toml"), cargo_toml)?;
            std::fs::write(dir.join(format!("{slug}.php")), descriptor_php)?;
            std::fs::write(src_dir.join("lib.rs"), lib_rs)?;
            created_files.push(format!("{subdir}/{slug}/Cargo.toml"));
            created_files.push(format!("{subdir}/{slug}/{slug}.php"));
            created_files.push(format!("{subdir}/{slug}/src/lib.rs"));
        }
        ExtensionKind::Theme => {
            let assets_css_dir = dir.join("assets/css");
            std::fs::create_dir_all(&assets_css_dir)?;
            let cargo_toml = format!(
                r#"[package]
name = "{crate_name}"
version = "0.1.0"
edition = "2024"
license = "GPL-2.0-or-later"
description = "{title} theme for wprs"

[package.metadata.wprs]
name = "{title}"
version = "0.1.0"
text_domain = "{slug}"
sdk_version = "{sdk_version}"

[dependencies]
wprs-php = {{ path = "../../../crates/wprs-php" }}
wprs-theme = {{ path = "../../../crates/wprs-theme" }}
"#
            );
            let style_css = format!(
                r#"/*
Theme Name: {title}
Version: 0.1.0
Description: {title} classic theme for wprs.
Text Domain: {slug}
*/

:root {{
  --bg: #ffffff;
  --fg: #18181b;
  --muted: #52525b;
  --accent: #cd412a;
}}

body {{
  margin: 0;
  font-family: system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
  line-height: 1.65;
  color: var(--fg);
  background: var(--bg);
}}

.site-header,
.site-main,
.site-footer {{
  max-width: 760px;
  margin: 0 auto;
  padding: 1.5rem 1.25rem;
}}

.site-header {{
  border-bottom: 1px solid #e4e4e7;
}}

.site-footer {{
  border-top: 1px solid #e4e4e7;
  color: var(--muted);
  font-size: 0.9rem;
}}

a {{
  color: var(--accent);
}}
"#
            );
            let lib_rs = format!(
                r#"#![forbid(unsafe_code)]
//! {title} — WPRS classic theme scaffolded by `wprs new theme {slug}`.

use wprs_php::PhpArray;
use wprs_theme::classic::{{
    Templates, Theme, add_action, conditional, echo, general, head, post, supports,
}};
use wprs_theme::{{ThemeContext, ThemeError}};

pub const SLUG: &str = "{slug}";
pub const NAME: &str = "{title}";
pub const VERSION: &str = "0.1.0";

pub struct {struct_name};

/// Theme instance registered in `crates/wprs/src/main.rs` (`CLASSIC_THEMES`).
pub static THEME: {struct_name} = {struct_name};

impl<C: ThemeContext + 'static> Theme<C> for {struct_name} {{
    fn stylesheet(&self) -> &'static str {{
        SLUG
    }}

    fn style_css(&self) -> &'static str {{
        include_str!("../style.css")
    }}

    fn templates(&self, templates: &mut Templates<C>) {{
        templates
            .add("header", header::<C>)
            .add("footer", footer::<C>)
            .add("index", index::<C>)
            .add("single", single::<C>)
            .add("page", page::<C>)
            .add("404", not_found::<C>);
    }}

    fn files(&self) -> &'static [&'static str] {{
        &[
            "header.php",
            "footer.php",
            "index.php",
            "single.php",
            "page.php",
            "404.php",
        ]
    }}

    fn setup(&self, ctx: &mut C) -> Result<(), ThemeError> {{
        add_action(ctx, "after_setup_theme", "{slug}_setup", 10, |ctx, _| {{
            supports::add_theme_support(ctx, "title-tag", &[])?;
            supports::add_theme_support(ctx, "post-thumbnails", &[])?;
            Ok(())
        }});
        add_action(ctx, "wp_enqueue_scripts", "{slug}_scripts", 10, |ctx, _| {{
            let uri = general::get_stylesheet_uri(ctx)?;
            head::wp_enqueue_style(ctx, "{slug}-style", &uri, &[], VERSION, "all")?;
            Ok(())
        }});
        Ok(())
    }}
}}

fn header<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {{
    echo(ctx, "<!doctype html>\n<html ");
    general::language_attributes(ctx)?;
    echo(ctx, ">\n<head>\n<meta charset=\"");
    general::bloginfo(ctx, "charset")?;
    echo(ctx, "\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    head::wp_head(ctx)?;
    echo(ctx, "</head>\n<body ");
    general::body_class(ctx)?;
    echo(ctx, ">\n");
    head::wp_body_open(ctx)?;
    echo(ctx, "<header class=\"site-header\"><a href=\"/\"><strong>");
    general::bloginfo(ctx, "name")?;
    echo(ctx, "</strong></a></header>\n<main class=\"site-main\">\n");
    Ok(())
}}

fn footer<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {{
    echo(ctx, "</main>\n<footer class=\"site-footer\">&copy; ");
    general::bloginfo(ctx, "name")?;
    echo(ctx, "</footer>\n");
    head::wp_footer(ctx)?;
    echo(ctx, "</body>\n</html>\n");
    Ok(())
}}

fn render_loop<C: ThemeContext + 'static>(ctx: &mut C) -> Result<(), ThemeError> {{
    let singular = conditional::is_singular(ctx)?;
    while post::have_posts(ctx)? {{
        post::the_post(ctx)?;
        echo(ctx, "<article>\n");
        if singular {{
            post::the_title(ctx, b"<h1>", b"</h1>")?;
            post::the_content(ctx, None)?;
        }} else {{
            let link = post::get_permalink(ctx)?;
            let link = general::esc_url(ctx, &link)?;
            let before = [b"<h2><a href=\"".as_slice(), &link, b"\">"].concat();
            post::the_title(ctx, &before, b"</a></h2>")?;
            post::the_excerpt(ctx)?;
        }}
        echo(ctx, "</article>\n");
    }}
    Ok(())
}}

fn index<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {{
    general::get_header(ctx, None)?;
    render_loop(ctx)?;
    general::get_footer(ctx, None)?;
    Ok(())
}}

fn single<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {{
    index(ctx, &PhpArray::new())
}}

fn page<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {{
    index(ctx, &PhpArray::new())
}}

fn not_found<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {{
    general::get_header(ctx, None)?;
    echo(ctx, "<h1>Not Found</h1><p>The requested page could not be found.</p>\n");
    general::get_footer(ctx, None)?;
    Ok(())
}}
"#
            );
            std::fs::write(dir.join("Cargo.toml"), cargo_toml)?;
            std::fs::write(dir.join("style.css"), style_css)?;
            std::fs::write(
                assets_css_dir.join("theme.css"),
                "/* Custom theme styles */\n",
            )?;
            std::fs::write(src_dir.join("lib.rs"), lib_rs)?;
            created_files.push(format!("{subdir}/{slug}/Cargo.toml"));
            created_files.push(format!("{subdir}/{slug}/style.css"));
            created_files.push(format!("{subdir}/{slug}/assets/css/theme.css"));
            created_files.push(format!("{subdir}/{slug}/src/lib.rs"));
        }
    }

    Ok(json!({
        "kind": kind_str,
        "slug": slug,
        "name": title,
        "crate_name": crate_name,
        "sdk_version": sdk_version,
        "path": dir.display().to_string(),
        "files": created_files,
    }))
}

/// CLI entry point for `wprs new plugin|theme <name>`.
pub fn new_extension(kind: ExtensionKind, name: &str, root: &Path) -> Result<()> {
    let report = scaffold_extension(kind, name, root)?;
    println!("{report}");
    Ok(())
}

fn dir_writable(path: &Path) -> bool {
    if !path.is_dir() {
        return false;
    }
    let probe = path.join(format!(".wprs-doctor-probe-{}", std::process::id()));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// CLI entry point for `wprs doctor` (SPEC §9.7): checks config, database
/// connectivity, schema/db_version, writable directories, active theme, and
/// compiled/discovered extensions.
pub fn doctor(config_path: &Path, root: &Path) -> Result<()> {
    let mut healthy = true;
    let mut checks = serde_json::Map::new();

    // 1. Config check
    let cfg = match config::Config::read(config_path) {
        Ok(cfg) => {
            checks.insert(
                "config".into(),
                json!({"ok": true, "path": config_path.display().to_string()}),
            );
            Some(cfg)
        }
        Err(error) => {
            healthy = false;
            checks.insert(
                "config".into(),
                json!({"ok": false, "path": config_path.display().to_string(), "error": error.to_string()}),
            );
            None
        }
    };

    // 2. Database & schema check
    let mut active_stylesheet: Option<String> = None;
    let mut active_template: Option<String> = None;
    if let Some(cfg) = &cfg {
        match wprs_db::Database::connect(&cfg.database) {
            Ok(database) => {
                let db_arc = Arc::new(database);
                let pool_ok = db_arc.probe_pool();
                match db_arc.connection() {
                    Ok(conn) => {
                        let mut ctx = Ctx::new("DOCTOR", Arc::clone(&db_arc), conn);
                        let opt = |ctx: &mut Ctx, name: &str| -> Option<String> {
                            match wprs_options::get(ctx, name, None) {
                                Ok(wprs_php::Value::String(bytes)) => {
                                    Some(String::from_utf8_lossy(&bytes).into_owned())
                                }
                                Ok(wprs_php::Value::Int(n)) => Some(n.to_string()),
                                _ => None,
                            }
                        };
                        let db_version = opt(&mut ctx, "db_version");
                        let siteurl = opt(&mut ctx, "siteurl");
                        let home = opt(&mut ctx, "home");
                        active_stylesheet = opt(&mut ctx, "stylesheet");
                        active_template = opt(&mut ctx, "template");
                        let installed = db_version.is_some();
                        if !installed || pool_ok.is_err() {
                            healthy = false;
                        }
                        checks.insert(
                            "database".into(),
                            json!({
                                "ok": installed && pool_ok.is_ok(),
                                "installed": installed,
                                "db_version": db_version,
                                "siteurl": siteurl,
                                "home": home,
                                "stylesheet": active_stylesheet,
                                "template": active_template,
                            }),
                        );
                    }
                    Err(error) => {
                        healthy = false;
                        checks.insert(
                            "database".into(),
                            json!({"ok": false, "error": error.to_string()}),
                        );
                    }
                }
            }
            Err(error) => {
                healthy = false;
                checks.insert(
                    "database".into(),
                    json!({"ok": false, "error": error.to_string()}),
                );
            }
        }
    }

    // 3. Filesystem & permissions check (supports both release layout and repo checkout layout).
    let wp_includes = if root.join("wp-includes/js").is_dir() {
        root.join("wp-includes")
    } else if root.join("assets/wp-includes/js").is_dir() {
        root.join("assets/wp-includes")
    } else {
        root.join("wp-includes")
    };
    let wp_admin = if root.join("wp-admin/css").is_dir() {
        root.join("wp-admin")
    } else if root.join("assets/wp-admin/css").is_dir() {
        root.join("assets/wp-admin")
    } else {
        root.join("wp-admin")
    };
    let wp_content = if root.join("wp-content").is_dir() {
        root.join("wp-content")
    } else if root.join("assets/wp-content").is_dir() {
        root.join("assets/wp-content")
    } else {
        root.join("wp-content")
    };
    let uploads = wp_content.join("uploads");
    let languages = wp_content.join("languages");
    let uploads_ok = !uploads.exists() || dir_writable(&uploads);
    let fs_ok = wp_includes.is_dir() && wp_admin.is_dir() && wp_content.is_dir() && uploads_ok;
    if !fs_ok {
        healthy = false;
    }
    checks.insert(
        "filesystem".into(),
        json!({
            "ok": fs_ok,
            "root": root.display().to_string(),
            "wp_includes": wp_includes.is_dir(),
            "wp_admin": wp_admin.is_dir(),
            "wp_content": wp_content.is_dir(),
            "uploads_exists": uploads.is_dir(),
            "uploads_writable": uploads_ok,
            "languages_exists": languages.is_dir(),
        }),
    );

    // 4. Active theme check
    if let Some(sheet) = &active_stylesheet {
        let theme_dir = wp_content.join("themes").join(sheet);
        let classic = |name: &str| {
            crate::CLASSIC_THEMES
                .iter()
                .any(|theme| theme.stylesheet() == name)
        };
        let known = active_template.as_deref().is_some_and(|template| {
            (sheet == template && wprs_theme::bundled::by_stylesheet(sheet).is_some())
                || (classic(sheet) && classic(template))
        });
        if !known {
            healthy = false;
        }
        checks.insert(
            "active_theme".into(),
            json!({
                "ok": known,
                "stylesheet": sheet,
                "template": active_template,
                "directory_exists": theme_dir.is_dir(),
            }),
        );
    }

    // 5. Discovered extensions report
    let plugins: Vec<_> = crate::auto_extensions::DISCOVERED_PLUGINS
        .iter()
        .map(|ext| {
            json!({
                "slug": ext.slug,
                "crate": ext.crate_name,
                "name": ext.name,
                "version": ext.version,
                "sdk_version": ext.sdk_version,
            })
        })
        .collect();
    let themes: Vec<_> = crate::auto_extensions::DISCOVERED_THEMES
        .iter()
        .map(|ext| {
            json!({
                "slug": ext.slug,
                "crate": ext.crate_name,
                "name": ext.name,
                "version": ext.version,
                "sdk_version": ext.sdk_version,
            })
        })
        .collect();

    let report = json!({
        "healthy": healthy,
        "sdk_version": wprs_sdk::SDK_VERSION,
        "checks": checks,
        "discovered_plugins": plugins,
        "discovered_themes": themes,
    });
    println!("{report}");
    if !healthy {
        return Err("wprs doctor found one or more unhealthy checks".into());
    }
    Ok(())
}

/// Attribute a rustc/cargo diagnostic snippet to a plugin or theme under `wp-content/`.
fn attribute_build_failure(stderr: &str) -> Option<(String, String)> {
    for line in stderr.lines() {
        for (kind, prefix) in [
            ("plugin", "wp-content/plugins/"),
            ("theme", "wp-content/themes/"),
        ] {
            if let Some(idx) = line.find(prefix) {
                let rest = &line[idx + prefix.len()..];
                if let Some(slug) = rest.split(['/', '\\', ':', ' ', '"', '\'']).next()
                    && !slug.is_empty()
                {
                    return Some((kind.to_owned(), slug.to_owned()));
                }
            }
        }
    }
    None
}

/// CLI entry point for `wprs build [--release=true|false]` (SPEC §9.5).
/// Wraps `cargo build` and attributes compilation errors to the offending plugin
/// or theme without touching any running server process.
pub fn build_site(release: bool) -> Result<()> {
    let root = std::env::current_dir()?;
    let compiled_plugins = crate::compiled_plugins().list();
    for (kind, subdir) in [("plugin", "plugins"), ("theme", "themes")] {
        let dir = root.join("wp-content").join(subdir);
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        for entry in entries {
            let entry = entry?;
            if !entry.path().join("Cargo.toml").try_exists()? {
                continue;
            }
            let slug = entry.file_name();
            if kind == "theme"
                && crate::CLASSIC_THEMES
                    .iter()
                    .any(|theme| slug == std::ffi::OsStr::new(theme.stylesheet()))
            {
                continue;
            }
            if kind == "plugin"
                && compiled_plugins
                    .iter()
                    .any(|plugin| slug == std::ffi::OsStr::new(plugin.slug.as_str()))
            {
                continue;
            }
            return Err(format!(
                "wprs build cannot link the discovered Rust {kind} {:?} — add it to Cargo.toml and register it in crates/wprs/src/main.rs (see docs/EXTENSIONS.md)",
                slug
            )
            .into());
        }
    }
    let mut cmd = std::process::Command::new("cargo");
    cmd.arg("build");
    if release {
        cmd.arg("--release");
    }
    let output = cmd.output()?;
    if output.status.success() {
        let profile = if release { "release" } else { "debug" };
        println!(
            "{}",
            json!({
                "ok": true,
                "profile": profile,
                "binary": format!("target/{profile}/wprs"),
                "plugins": compiled_plugins.len(),
                "themes": crate::CLASSIC_THEMES.len(),
            })
        );
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    eprint!("{stderr}");
    if let Some((kind, slug)) = attribute_build_failure(&stderr) {
        return Err(
            format!("build failed in {kind} {slug:?}; running server was not touched").into(),
        );
    }
    Err("cargo build failed; running server was not touched".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_failure_attribution_identifies_plugin_and_theme() {
        let plugin_err = "error[E0425]: cannot find value `x`\n --> wp-content/plugins/reading-time/src/lib.rs:12:5\n";
        assert_eq!(
            attribute_build_failure(plugin_err),
            Some(("plugin".into(), "reading-time".into()))
        );
        let theme_err = "error: syntax error in wp-content/themes/acme-starter/src/lib.rs:4:1";
        assert_eq!(
            attribute_build_failure(theme_err),
            Some(("theme".into(), "acme-starter".into()))
        );
        assert_eq!(
            attribute_build_failure("error: failed in src/main.rs"),
            None
        );
    }

    #[test]
    fn scaffold_plugin_and_theme_and_reject_invalid_slugs() {
        let base = std::env::temp_dir().join(format!(
            "wprs-scaffold-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&base).unwrap();

        // Invalid slugs are rejected.
        for bad in ["", "../escape", "Bad_Slug", "-lead", "trail-", "a--b"] {
            assert!(
                scaffold_extension(ExtensionKind::Plugin, bad, &base).is_err(),
                "expected {bad:?} to be rejected"
            );
        }

        // Valid plugin scaffold creates Cargo.toml and src/lib.rs.
        let plugin = scaffold_extension(ExtensionKind::Plugin, "reading-time", &base).unwrap();
        assert_eq!(plugin["slug"], "reading-time");
        assert_eq!(plugin["crate_name"], "wprs-plugin-reading-time");
        let manifest =
            std::fs::read_to_string(base.join("wp-content/plugins/reading-time/Cargo.toml"))
                .unwrap();
        assert!(manifest.contains("[package.metadata.wprs]"));
        assert!(manifest.contains("text_domain = \"reading-time\""));
        let lib = std::fs::read_to_string(base.join("wp-content/plugins/reading-time/src/lib.rs"))
            .unwrap();
        assert!(lib.contains("pub struct ReadingTime;"));
        assert!(lib.contains("impl<C> Plugin<C> for ReadingTime"));
        // Refuses overwriting existing plugin folder.
        assert!(scaffold_extension(ExtensionKind::Plugin, "reading-time", &base).is_err());

        // Valid theme scaffold creates Cargo.toml, style.css, and src/lib.rs.
        let theme = scaffold_extension(ExtensionKind::Theme, "acme-starter", &base).unwrap();
        assert_eq!(theme["slug"], "acme-starter");
        let style =
            std::fs::read_to_string(base.join("wp-content/themes/acme-starter/style.css")).unwrap();
        assert!(style.contains("Theme Name: Acme Starter"));
        assert!(style.contains("Text Domain: acme-starter"));

        let _ = std::fs::remove_dir_all(&base);
    }
}
