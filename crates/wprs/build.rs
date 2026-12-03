//! Discovers Rust plugins and themes under `wp-content/plugins/*/Cargo.toml`
//! and `wp-content/themes/*/Cargo.toml`.

use std::{
    collections::BTreeMap,
    env,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let workspace_root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .unwrap_or(&manifest_dir)
        .to_path_buf();
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("out dir"));
    generate_auto_extensions(&workspace_root, &out_dir);
}

#[derive(Debug, Default)]
struct ExtensionRecord {
    slug: String,
    crate_name: String,
    name: String,
    version: String,
    description: String,
    author: String,
    text_domain: String,
    sdk_version: String,
    manifest_rel: String,
}

fn parse_toml_sections(text: &str) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut sections: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut current = String::new();
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') && !line.starts_with("[[") {
            current = line[1..line.len() - 1].trim().to_owned();
            continue;
        }
        if let Some((key, val)) = line.split_once('=') {
            let key = key.trim().to_owned();
            let val = val.split('#').next().unwrap_or("").trim();
            let cleaned = val
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .or_else(|| val.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
                .unwrap_or(val)
                .to_owned();
            sections
                .entry(current.clone())
                .or_default()
                .insert(key, cleaned);
        }
    }
    sections
}

fn parse_style_css_headers(text: &str) -> BTreeMap<String, String> {
    let mut headers = BTreeMap::new();
    let head = &text[..text.floor_char_boundary(8192)];
    for line in head.lines() {
        let trimmed = line
            .trim()
            .trim_start_matches("/*")
            .trim_start_matches('*')
            .trim();
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().trim_end_matches("*/").trim().to_owned();
            if matches!(
                key.as_str(),
                "theme name" | "version" | "description" | "author" | "text domain"
            ) {
                headers.insert(key, val);
            }
        }
    }
    headers
}

fn sdk_compatible(required: &str, current: &str) -> bool {
    if required.trim().is_empty() {
        return true;
    }
    let parse = |s: &str| -> Option<(u64, u64, u64)> {
        let s = s.trim().trim_start_matches('^').trim_start_matches('=');
        let mut parts = s.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next().unwrap_or("0").parse().ok()?;
        let patch = parts
            .next()
            .unwrap_or("0")
            .split(['-', '+'])
            .next()
            .unwrap_or("0")
            .parse()
            .ok()?;
        Some((major, minor, patch))
    };
    let (Some((req_maj, req_min, req_pat)), Some((cur_maj, cur_min, cur_pat))) =
        (parse(required), parse(current))
    else {
        return required.trim() == current.trim();
    };
    if req_maj == 0 {
        cur_maj == 0 && cur_min == req_min && cur_pat >= req_pat
    } else {
        cur_maj == req_maj && (cur_min, cur_pat) >= (req_min, req_pat)
    }
}

fn scan_extensions(
    root: &Path,
    subdir: &str,
    is_theme: bool,
    workspace_version: &str,
) -> Vec<ExtensionRecord> {
    let dir = root.join(subdir);
    println!("cargo:rerun-if-changed={}", dir.display());
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut records = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(slug) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let manifest = path.join("Cargo.toml");
        if !manifest.is_file() {
            continue;
        }
        println!("cargo:rerun-if-changed={}", manifest.display());
        let text = fs::read_to_string(&manifest).expect("read extension Cargo.toml");
        let sections = parse_toml_sections(&text);
        let pkg = sections.get("package");
        let meta = sections.get("package.metadata.wprs");

        let crate_name = pkg
            .and_then(|p| p.get("name"))
            .cloned()
            .unwrap_or_else(|| slug.replace('-', "_"));
        let pkg_version = pkg
            .and_then(|p| p.get("version"))
            .cloned()
            .filter(|v| !v.is_empty() && v != "{ workspace = true }")
            .unwrap_or_else(|| workspace_version.to_owned());
        let pkg_desc = pkg
            .and_then(|p| p.get("description"))
            .cloned()
            .unwrap_or_default();

        let style_headers = if is_theme {
            let style = path.join("style.css");
            if style.is_file() {
                println!("cargo:rerun-if-changed={}", style.display());
                fs::read_to_string(&style)
                    .map(|s| parse_style_css_headers(&s))
                    .unwrap_or_default()
            } else {
                BTreeMap::new()
            }
        } else {
            BTreeMap::new()
        };

        let sdk_version = meta
            .and_then(|m| m.get("sdk_version"))
            .cloned()
            .unwrap_or_else(|| workspace_version.to_owned());
        if !sdk_compatible(&sdk_version, workspace_version) {
            panic!(
                "wprs extension {slug:?} ({subdir}/{slug}/Cargo.toml) requires wprs-sdk {sdk_version}, \
                 which is incompatible with current wprs-sdk {workspace_version}"
            );
        }

        let name = meta
            .and_then(|m| m.get("name"))
            .or_else(|| style_headers.get("theme name"))
            .cloned()
            .unwrap_or_else(|| slug.to_owned());
        let version = meta
            .and_then(|m| m.get("version"))
            .or_else(|| style_headers.get("version"))
            .cloned()
            .unwrap_or(pkg_version);
        let description = meta
            .and_then(|m| m.get("description"))
            .or_else(|| style_headers.get("description"))
            .cloned()
            .unwrap_or(pkg_desc);
        let author = meta
            .and_then(|m| m.get("author"))
            .or_else(|| style_headers.get("author"))
            .cloned()
            .unwrap_or_default();
        let text_domain = meta
            .and_then(|m| m.get("text_domain"))
            .or_else(|| style_headers.get("text domain"))
            .cloned()
            .unwrap_or_else(|| slug.to_owned());

        records.push(ExtensionRecord {
            slug: slug.to_owned(),
            crate_name,
            name,
            version,
            description,
            author,
            text_domain,
            sdk_version,
            manifest_rel: format!("{subdir}/{slug}/Cargo.toml"),
        });
    }
    records.sort_by(|a, b| a.slug.cmp(&b.slug));
    records
}

fn generate_auto_extensions(root: &Path, out_dir: &Path) {
    let workspace_version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "1.0.0".into());
    let plugins = scan_extensions(root, "wp-content/plugins", false, &workspace_version);
    let themes = scan_extensions(root, "wp-content/themes", true, &workspace_version);

    let mut out = String::from(
        "// Generated by build.rs; do not edit.\n\
         /// A Rust plugin or theme crate discovered under `wp-content/` at build time (SPEC §9.5).\n\
         #[allow(dead_code)]\n\
         #[derive(Debug, Clone, Copy)]\n\
         pub(crate) struct DiscoveredExtension {\n\
             pub slug: &'static str,\n\
             pub crate_name: &'static str,\n\
             pub name: &'static str,\n\
             pub version: &'static str,\n\
             pub description: &'static str,\n\
             pub author: &'static str,\n\
             pub text_domain: &'static str,\n\
             pub sdk_version: &'static str,\n\
             pub manifest_rel: &'static str,\n\
         }\n",
    );

    let emit = |out: &mut String, const_name: &str, items: &[ExtensionRecord]| {
        writeln!(
            out,
            "#[allow(dead_code)]\npub(crate) const {const_name}: &[DiscoveredExtension] = &["
        )
        .unwrap();
        for item in items {
            writeln!(
                out,
                "    DiscoveredExtension {{\n\
                     slug: {:?},\n\
                     crate_name: {:?},\n\
                     name: {:?},\n\
                     version: {:?},\n\
                     description: {:?},\n\
                     author: {:?},\n\
                     text_domain: {:?},\n\
                     sdk_version: {:?},\n\
                     manifest_rel: {:?},\n\
                 }},",
                item.slug,
                item.crate_name,
                item.name,
                item.version,
                item.description,
                item.author,
                item.text_domain,
                item.sdk_version,
                item.manifest_rel,
            )
            .unwrap();
        }
        out.push_str("];\n");
    };

    emit(&mut out, "DISCOVERED_PLUGINS", &plugins);
    emit(&mut out, "DISCOVERED_THEMES", &themes);
    fs::write(out_dir.join("auto_extensions.rs"), out).expect("write auto_extensions.rs");
}
