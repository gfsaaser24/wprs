//! `wp package` (wp-cli/package-command `Package_Command`, WP-CLI 2.11.0).
//!
//! Runs `@when before_wp_load`. Ports `package` usage, `package path`, and
//! `package list` (offline local packages directory). Network Composer actions
//! (`browse`, `install`, `uninstall`, `update`) stay `run: None`.

use super::format::{arg_string, json_encode, out, yaml_dump};
use super::{Assoc, Cli, Command, Globals, Halt, Param, error};
use std::io::Write;
use std::path::PathBuf;
use wprs_php::{Key, PhpArray, Value};

const LIST_FORMAT: Param = Param {
    name: "format",
    desc: "Render output in a particular format.",
    options: &["table", "csv", "ids", "json", "yaml"],
    default: Some("table"),
};

const DEFAULT_LIST_FIELDS: &[&str] = &["name", "authors", "version", "update", "update_version"];

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "package browse",
        alias: None,
        synopsis: "[--fields=<fields>] [--format=<format>]",
        params: &[LIST_FORMAT],
        run: Some(unreachable_after_load),
    },
    Command {
        path: "package install",
        alias: None,
        synopsis: "<name|git|path|zip> [--insecure]",
        params: &[],
        run: Some(unreachable_after_load),
    },
    Command {
        path: "package list",
        alias: None,
        synopsis: "[--fields=<fields>] [--format=<format>]",
        params: &[LIST_FORMAT],
        run: Some(unreachable_after_load),
    },
    Command {
        path: "package path",
        alias: None,
        synopsis: "[<name>]",
        params: &[],
        run: Some(unreachable_after_load),
    },
    Command {
        path: "package uninstall",
        alias: None,
        synopsis: "<name> [--insecure]",
        params: &[],
        run: Some(unreachable_after_load),
    },
    Command {
        path: "package update",
        alias: None,
        synopsis: "",
        params: &[],
        run: Some(unreachable_after_load),
    },
];

fn unreachable_after_load(_: &mut Cli, _: &[String], _: &Assoc) -> Result<(), Halt> {
    unreachable!("wp package commands run before_wp_load")
}

/// Dispatch `@when before_wp_load` `wp package` subcommands.
pub(super) fn try_run_before_wp_load(
    path: &str,
    _globals: &Globals,
    args: &[String],
    assoc: &Assoc,
) -> Option<Result<(), Halt>> {
    match path {
        "package browse" => Some(Err(super::unsupported(
            "browsing the remote WP-CLI package index",
        ))),
        "package install" => Some(cmd_install(args)),
        "package path" => Some(cmd_path(args)),
        "package list" => Some(cmd_list(assoc)),
        "package uninstall" => Some(cmd_uninstall(args)),
        "package update" => Some(cmd_update()),
        _ => None,
    }
}

/// `Package_Command::update` (validates composer directory creation offline).
fn cmd_update() -> Result<(), Halt> {
    let dir = packages_dir_path();
    let composer_dir = dir.trim_end_matches('/');
    if !PathBuf::from(composer_dir).is_dir()
        && let Err(e) = std::fs::create_dir_all(composer_dir)
    {
        let reason = match e.kind() {
            std::io::ErrorKind::AlreadyExists => "File exists".to_string(),
            std::io::ErrorKind::PermissionDenied => "Permission denied".to_string(),
            _ => e.to_string(),
        };
        return Err(error(&format!(
            "Composer directory '{composer_dir}' for packages couldn't be created: mkdir(): {reason}"
        )));
    }
    Err(super::unsupported("updating WP-CLI packages via Composer"))
}

/// `Package_Command::install` (offline validation of shortened identifiers).
fn cmd_install(args: &[String]) -> Result<(), Halt> {
    let name = args.first().map(String::as_str).unwrap_or("");
    let is_remote = name.contains("://");
    let is_git = name.ends_with(".git") || name.starts_with("git@");
    let is_zip = name.ends_with(".zip") && PathBuf::from(name).is_file();
    let is_dir = PathBuf::from(name).is_dir();
    if !is_remote && !is_git && !is_zip && !is_dir {
        // WP-CLI's Package_Command::is_composer_v2 / shortened identifier lookup
        // rejects identifiers not matching `<vendor>/<package>`.
        let looks_like_vendor_pkg = name.split_once('/').is_some_and(|(v, p)| {
            !v.is_empty() && !p.is_empty() && !v.contains('/') && !p.contains('/')
        });
        if !looks_like_vendor_pkg {
            return Err(error(&format!(
                "Invalid package: shortened identifier '{name}' not found."
            )));
        }
    }
    Err(super::unsupported(
        "installing WP-CLI packages via Composer",
    ))
}

/// `Package_Command::uninstall` (offline guard when package is not installed).
fn cmd_uninstall(args: &[String]) -> Result<(), Halt> {
    let name = args.first().map(String::as_str).unwrap_or("");
    let items = read_installed_packages();
    if !items.iter().any(|p| p.name == name) {
        return Err(error("Package not installed."));
    }
    Err(super::unsupported(
        "uninstalling an installed package via Composer",
    ))
}

/// `WP_CLI\Runner::get_packages_dir_path()`.
fn packages_dir_path() -> String {
    if let Ok(dir) = std::env::var("WP_CLI_PACKAGES_DIR")
        && !dir.is_empty()
    {
        let trimmed = dir.trim_end_matches('/');
        return format!("{trimmed}/");
    }
    let home = std::env::var("HOME")
        .ok()
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "/".to_string());
    let home = home.trim_end_matches('/');
    format!("{home}/.wp-cli/packages/")
}

/// `Package_Command::path`.
fn cmd_path(args: &[String]) -> Result<(), Halt> {
    let mut dir = packages_dir_path();
    if let Some(name) = args.first() {
        dir.push_str("vendor/");
        dir.push_str(name);
        if !PathBuf::from(&dir).is_dir() {
            return Err(error("Invalid package name."));
        }
    }
    let _ = writeln!(std::io::stdout().lock(), "{dir}");
    Ok(())
}

/// `Package_Command::list_` (reads local `composer.json` + `vendor/composer/installed.json`).
fn cmd_list(assoc: &Assoc) -> Result<(), Halt> {
    let fields: Vec<String> = assoc
        .get("fields")
        .map(arg_string)
        .filter(|s| !s.is_empty())
        .map(|s| s.split(',').map(|f| f.trim().to_string()).collect())
        .unwrap_or_else(|| {
            DEFAULT_LIST_FIELDS
                .iter()
                .map(|s| (*s).to_string())
                .collect()
        });
    let format = assoc
        .get("format")
        .map(arg_string)
        .unwrap_or_else(|| "table".to_string());

    let items = read_installed_packages();
    render_packages(&items, &fields, &format)
}

#[derive(Default)]
struct InstalledPkg {
    name: String,
    description: String,
    authors: String,
    version: String,
    update: String,
    update_version: String,
}

impl InstalledPkg {
    fn field(&self, name: &str) -> &str {
        match name {
            "name" | "pretty_name" => &self.name,
            "description" => &self.description,
            "authors" => &self.authors,
            "version" => &self.version,
            "update" => &self.update,
            "update_version" => &self.update_version,
            _ => "",
        }
    }
}

fn read_installed_packages() -> Vec<InstalledPkg> {
    let base = PathBuf::from(packages_dir_path());
    let composer_json = base.join("composer.json");
    let Ok(raw) = std::fs::read_to_string(&composer_json) else {
        return Vec::new();
    };
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return Vec::new();
    };
    let Some(req) = parsed.get("require").and_then(|v| v.as_object()) else {
        return Vec::new();
    };
    if req.is_empty() {
        return Vec::new();
    }
    let required: Vec<String> = req.keys().cloned().collect();
    let lc_required: Vec<String> = required.iter().map(|s| s.to_lowercase()).collect();

    let installed_path = base.join("vendor/composer/installed.json");
    let Ok(inst_raw) = std::fs::read_to_string(&installed_path) else {
        return Vec::new();
    };
    let Ok(inst_val) = serde_json::from_str::<serde_json::Value>(&inst_raw) else {
        return Vec::new();
    };
    let pkgs_arr = inst_val
        .get("packages")
        .and_then(|v| v.as_array())
        .or_else(|| inst_val.as_array());
    let Some(pkgs) = pkgs_arr else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for pkg in pkgs {
        let Some(name) = pkg.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        if !required.iter().any(|r| r == name)
            && !lc_required.iter().any(|r| r == &name.to_lowercase())
        {
            continue;
        }
        let description = pkg
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let version = pkg
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let authors = pkg
            .get("authors")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|a| a.get("name").and_then(|n| n.as_str()))
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        out.push(InstalledPkg {
            name: name.to_string(),
            description,
            authors,
            version,
            update: "none".to_string(),
            update_version: String::new(),
        });
    }
    out
}

fn render_packages(items: &[InstalledPkg], fields: &[String], format: &str) -> Result<(), Halt> {
    match format {
        "json" => {
            let mut arr = PhpArray::new();
            for (i, item) in items.iter().enumerate() {
                let mut row = PhpArray::new();
                for f in fields {
                    row.insert(
                        Key::from_bytes(f.as_bytes().to_vec()),
                        Value::String(item.field(f).as_bytes().to_vec()),
                    );
                }
                arr.insert(Key::Int(i as i64), Value::Array(row));
            }
            let json = json_encode(&Value::Array(arr))?;
            out(&json);
            Ok(())
        }
        "yaml" => {
            let mut arr = PhpArray::new();
            for (i, item) in items.iter().enumerate() {
                let mut row = PhpArray::new();
                for f in fields {
                    row.insert(
                        Key::from_bytes(f.as_bytes().to_vec()),
                        Value::String(item.field(f).as_bytes().to_vec()),
                    );
                }
                arr.insert(Key::Int(i as i64), Value::Array(row));
            }
            let yaml = yaml_dump(&Value::Array(arr));
            out(&yaml);
            Ok(())
        }
        "ids" => {
            let ids: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
            out(ids.join(" ").as_bytes());
            Ok(())
        }
        "csv" => {
            let mut buf = String::new();
            buf.push_str(&csv_line(fields.iter().map(String::as_str)));
            for item in items {
                buf.push_str(&csv_line(fields.iter().map(|f| item.field(f))));
            }
            out(buf.as_bytes());
            Ok(())
        }
        _ => {
            // WP-CLI's `cli\Table` emits TSV when stdout is not a TTY.
            let mut stdout = std::io::stdout().lock();
            if !std::io::IsTerminal::is_terminal(&std::io::stdout()) {
                let _ = writeln!(stdout, "{}", fields.join("\t"));
                for item in items {
                    let row: Vec<&str> = fields.iter().map(|f| item.field(f)).collect();
                    let _ = writeln!(stdout, "{}", row.join("\t"));
                }
                return Ok(());
            }
            let mut widths: Vec<usize> = fields.iter().map(|f| f.chars().count()).collect();
            for item in items {
                for (i, f) in fields.iter().enumerate() {
                    let w = item.field(f).chars().count();
                    if w > widths[i] {
                        widths[i] = w;
                    }
                }
            }
            let mut border = String::from("+");
            for &w in &widths {
                border.push_str(&"-".repeat(w + 2));
                border.push('+');
            }
            let _ = writeln!(stdout, "{border}");
            let mut header = String::from("|");
            for (i, f) in fields.iter().enumerate() {
                let pad = widths[i].saturating_sub(f.chars().count());
                header.push(' ');
                header.push_str(f);
                header.push_str(&" ".repeat(pad + 1));
                header.push('|');
            }
            let _ = writeln!(stdout, "{header}");
            let _ = writeln!(stdout, "{border}");
            for item in items {
                let mut line = String::from("|");
                for (i, f) in fields.iter().enumerate() {
                    let val = item.field(f);
                    let pad = widths[i].saturating_sub(val.chars().count());
                    line.push(' ');
                    line.push_str(val);
                    line.push_str(&" ".repeat(pad + 1));
                    line.push('|');
                }
                let _ = writeln!(stdout, "{line}");
            }
            let _ = writeln!(stdout, "{border}");
            Ok(())
        }
    }
}

fn csv_line<'a>(cols: impl Iterator<Item = &'a str>) -> String {
    let parts: Vec<String> = cols
        .map(|c| {
            if c.contains([',', '"', '\n', '\r']) {
                format!("\"{}\"", c.replace('"', "\"\""))
            } else {
                c.to_string()
            }
        })
        .collect();
    let mut s = parts.join(",");
    s.push('\n');
    s
}
