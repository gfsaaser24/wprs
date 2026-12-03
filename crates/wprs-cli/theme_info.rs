//! `wp theme list`, `wp theme get` and `wp theme status`
//! (wp-cli/extension-command Theme_Command, CommandWithUpgrade and
//! ParseThemeNameInput, WP-CLI 2.11.0).
//!
//! The update check (wp_update_themes) runs as WordPress runs it offline:
//! wprs never contacts api.wordpress.org (SPEC §6.21, docs/DEVIATIONS.md
//! "Updates checks fail as if offline"). Stored update offers and stored
//! `checked` versions (which would make WP-CLI call themes_api()) refuse.

use super::format::{Formatter, arg_string};
use super::theme::{admin_error, fetch_check, installed, is_active_parent_theme, is_active_theme};
use super::{Assoc, Cli, Halt, Param};
use crate::admin::themes::{Installed, file_header, stored_object, theme_data};
use wprs_php::{Key, PhpArray, Value};

pub(super) const GET_FORMAT: Param = Param {
    name: "format",
    desc: "Render output in a particular format.",
    options: &["table", "csv", "json", "yaml"],
    default: Some("table"),
};

pub(super) const LIST_FORMAT: Param = Param {
    name: "format",
    desc: "Render output in a particular format.",
    options: &["table", "csv", "json", "count", "yaml"],
    default: Some("table"),
};

pub(super) const LIST_STATUS: Param = Param {
    name: "status",
    desc: "Filter the output by theme status.",
    options: &["active", "parent", "inactive"],
    default: None,
};

/// Theme_Command::$obj_fields (single site).
const OBJ_FIELDS: &[&str] = &[
    "name",
    "status",
    "update",
    "version",
    "update_version",
    "auto_update",
];

/// Theme_Command::get()'s `$theme_vars`.
const THEME_VARS: &[&str] = &[
    "name",
    "title",
    "version",
    "status",
    "parent_theme",
    "template_dir",
    "stylesheet_dir",
    "template",
    "stylesheet",
    "screenshot",
    "description",
    "author",
    "tags",
    "theme_root",
    "theme_root_uri",
];

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

/// PHP wordwrap( $string ) with its defaults (75, "\n", false): the
/// single-character break path of string.c.
fn wordwrap(text: &str) -> String {
    const WIDTH: usize = 75;
    let mut out = text.as_bytes().to_vec();
    let (mut last_start, mut last_space) = (0usize, 0usize);
    for current in 0..out.len() {
        if out[current] == b'\n' {
            last_start = current + 1;
            last_space = current + 1;
        } else if out[current] == b' ' {
            if current - last_start >= WIDTH {
                out[current] = b'\n';
                last_start = current + 1;
            }
            last_space = current;
        } else if current - last_start >= WIDTH && last_start != last_space {
            out[last_space] = b'\n';
            last_start = last_space + 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// WP_Theme::get( 'Description' ): sanitize_header() leaves plain text
/// unchanged; only display() texturizes it.
fn get_description(theme: &Installed) -> Result<String, Halt> {
    let description = file_header(theme, "Description");
    if description.contains(['<', '>', '&']) {
        return Err(super::unsupported(
            "theme Description headers with markup or entities",
        ));
    }
    Ok(description)
}

/// ParseThemeNameInput::get_status().
fn status_of(cli: &mut Cli, theme: &Installed) -> Result<&'static str, Halt> {
    if is_active_theme(cli, theme.stylesheet)? {
        return Ok("active");
    }
    if is_active_parent_theme(cli, theme.stylesheet)? {
        return Ok("parent");
    }
    Ok("inactive")
}

/// The stored `update_themes` site transient's properties.
fn update_info(cli: &mut Cli) -> Result<PhpArray, Halt> {
    let stored = wprs_options::site_transients::get(&mut cli.ctx, "update_themes")
        .map_err(|e| admin_error(e.to_string()))?;
    Ok(stored_object(&stored).map(|(_, p)| p).unwrap_or_default())
}

fn non_empty(value: Option<&Value>) -> bool {
    value.is_some_and(Value::to_bool)
}

/// wp_update_themes() offline (the CommandWithUpgrade `upgrade_refresh`).
pub(super) fn update_check(cli: &mut Cli) -> Result<(), Halt> {
    crate::admin::require_unhooked(&mut cli.ctx, "themes_update_check_locales")
        .map_err(admin_error)?;
    let checked: Vec<(String, String)> = installed(cli)?
        .iter()
        .map(|t| (t.stylesheet.to_string(), file_header(t, "Version")))
        .collect();
    crate::admin::themes::offline_update_check(&mut cli.ctx, "update_themes", 12 * 3600, &checked)
        .map_err(admin_error)
}

/// The `update` details wprs can answer: none. Stored offers (from a site
/// that ran PHP) and stored `checked` versions (themes_api() per theme)
/// refuse.
fn require_no_offers(info: &PhpArray) -> Result<(), Halt> {
    if non_empty(info.get(&key("response"))) {
        return Err(super::unsupported("stored theme update offers"));
    }
    if non_empty(info.get(&key("checked"))) {
        return Err(super::unsupported(
            "stored theme update checks (WP-CLI asks themes_api() per theme)",
        ));
    }
    Ok(())
}

/// ParseThemeNameInput::get_all_themes() on a single site, with no update
/// offers.
fn all_themes(cli: &mut Cli) -> Result<Vec<PhpArray>, Halt> {
    require_no_offers(&update_info(cli)?)?;
    let auto_updates = match wprs_options::site::get(
        &mut cli.ctx,
        "auto_update_themes",
        Value::Array(PhpArray::new()),
    )
    .map_err(|e| admin_error(e.to_string()))?
    {
        Value::Array(a) => a,
        Value::Bool(false) | Value::Null => PhpArray::new(),
        _ => return Err(super::unsupported("non-array auto_update_themes")),
    };
    let mut items = Vec::new();
    for theme in installed(cli)? {
        let status = status_of(cli, &theme)?;
        let data = theme_data(&mut cli.ctx, theme).map_err(admin_error)?;
        let stylesheet = theme.stylesheet;
        let auto_update = auto_updates
            .iter()
            .any(|(_, v)| matches!(v, Value::String(s) if s == stylesheet.as_bytes()));
        let mut item = PhpArray::new();
        item.insert(key("name"), text(stylesheet));
        item.insert(key("status"), text(status));
        item.insert(key("update"), Value::Bool(false));
        item.insert(key("update_version"), Value::Null);
        item.insert(key("update_package"), Value::Null);
        item.insert(key("version"), text(&data.version));
        item.insert(key("update_id"), text(stylesheet));
        item.insert(key("title"), text(&file_header(&theme, "Name")));
        // get( 'Description' ) and get( 'Author' ): no markup_header().
        item.insert(
            key("description"),
            text(&wordwrap(&get_description(&theme)?)),
        );
        item.insert(key("author"), text(&data.author));
        item.insert(key("auto_update"), Value::Bool(auto_update));
        items.push(item);
    }
    Ok(items)
}

/// Theme_Command::list_ (CommandWithUpgrade::_list).
pub(super) fn list(cli: &mut Cli, _args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let skip = assoc
        .get("skip-update-check")
        .is_some_and(|a| super::format::truthy(&arg_string(a)));
    if !skip {
        update_check(cli)?;
    }
    let mut items = all_themes(cli)?;
    items.retain_mut(|item| {
        if !non_empty(item.get(&key("version"))) {
            item.insert(key("version"), text(""));
        }
        if !non_empty(item.get(&key("update_version"))) {
            item.insert(key("update_version"), text(""));
        }
        for (field, on, off) in [
            ("update", "available", "none"),
            ("auto_update", "on", "off"),
        ] {
            if let Some(Value::Bool(b)) = item.get(&key(field)) {
                let value = if *b { on } else { off };
                item.insert(key(field), text(value));
            }
        }
        OBJ_FIELDS.iter().all(|field| {
            let Some(filter) = assoc.get(field) else {
                return true;
            };
            let filter = arg_string(filter);
            let value = match item.get(&key(field)) {
                Some(Value::String(s)) => s.clone(),
                _ => return false,
            };
            value == filter.as_bytes()
                || filter
                    .split(',')
                    .any(|f| super::format::php_trim(f.as_bytes()) == value.as_slice())
        })
    });
    let mut formatter = Formatter::new(assoc, OBJ_FIELDS).prefix("theme");
    formatter.display_items(cli, items)
}

/// Theme_Command::get.
pub(super) fn get(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let theme = fetch_check(cli, &args[0])?;
    let status = status_of(cli, &theme)?;
    let data = theme_data(&mut cli.ctx, theme).map_err(admin_error)?;
    // get( 'Tags' ): array_filter( array_map( 'trim', explode( ',',
    // strip_tags( $value ) ) ) ), keys kept.
    let raw_tags = file_header(&theme, "Tags");
    if raw_tags.contains(['<', '>']) {
        return Err(super::unsupported("theme tags with markup"));
    }
    let mut tags = PhpArray::new();
    for (i, tag) in raw_tags.split(',').map(str::trim).enumerate() {
        if !tag.is_empty() && tag != "0" {
            tags.insert(Key::Int(i as i64), text(tag));
        }
    }
    let theme_root = cli.root.join("wp-content/themes");
    let theme_root = theme_root.to_string_lossy().into_owned();
    let theme_dir = format!("{theme_root}/{}", theme.stylesheet);
    let root_uri =
        crate::login::site_url(&mut cli.ctx, "/wp-content/themes", None).map_err(admin_error)?;
    let mut item = PhpArray::new();
    for var in THEME_VARS {
        let value = match *var {
            "name" | "title" => text(&file_header(&theme, "Name")),
            "version" => text(&data.version),
            "status" => text(status),
            "parent_theme" => text(""),
            "template_dir" | "stylesheet_dir" => text(&theme_dir),
            "template" | "stylesheet" => text(theme.stylesheet),
            "screenshot" if theme.screenshot.is_empty() => Value::Bool(false),
            "screenshot" => text(theme.screenshot),
            "description" => text(&wordwrap(&data.description)),
            "author" => text(&data.author_and_uri()),
            "tags" => Value::Array(tags.clone()),
            "theme_root" => text(&theme_root),
            _ => Value::String(root_uri.clone()),
        };
        item.insert(key(var), value);
    }
    let mut formatter = if assoc.get("fields").is_none() {
        let mut with_fields = assoc.clone();
        with_fields.set("fields", super::Arg::Str(THEME_VARS.join(",")));
        Formatter::new(&with_fields, OBJ_FIELDS)
    } else {
        Formatter::new(assoc, OBJ_FIELDS)
    }
    .prefix("theme");
    formatter.display_item(cli, item)
}

/// Theme_Command::status (CommandWithUpgrade::status).
pub(super) fn status(cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    update_check(cli)?;
    let Some(name) = args.first() else {
        return status_all(cli);
    };
    let theme = fetch_check(cli, name)?;
    let status = match status_of(cli, &theme)? {
        "active" => "Active",
        "parent" => "Parent",
        _ => "Inactive",
    };
    // has_update(): no stored offers (require_no_offers).
    require_no_offers(&update_info(cli)?)?;
    // Mustache {{ }} escapes HTML; the compiled-in headers are plain text.
    let name = file_header(&theme, "Name");
    let author = file_header(&theme, "Author");
    let version = file_header(&theme, "Version");
    if [&name, &author, &version]
        .iter()
        .any(|v| v.contains(['<', '>', '&', '"', '\'']))
    {
        return Err(super::unsupported("theme headers that Mustache escapes"));
    }
    super::format::out(
        format!(
            "Theme {} details:\n    Name: {name}\n    Status: {status}\n    Version: {version}\n    Author: {author}\n",
            theme.stylesheet
        )
        .as_bytes(),
    );
    Ok(())
}

/// CommandWithUpgrade::status_all.
fn status_all(cli: &mut Cli) -> Result<(), Halt> {
    let items = all_themes(cli)?;
    let n = items.len();
    let noun = if n == 1 { "theme" } else { "themes" };
    cli.log(format!("{n} installed {noun}:").as_bytes());
    let field = |item: &PhpArray, name: &str| match item.get(&key(name)) {
        Some(Value::String(s)) => String::from_utf8_lossy(s).into_owned(),
        _ => String::new(),
    };
    let padding = items
        .iter()
        .map(|i| field(i, "name").len())
        .max()
        .unwrap_or(0);
    let mut statuses: Vec<String> = Vec::new();
    for item in &items {
        let status = field(item, "status");
        let short = match status.as_str() {
            "active" => "A",
            "parent" => "P",
            _ => "I",
        };
        let mut line = format!("  {short} {:<padding$}", field(item, "name"));
        let version = field(item, "version");
        if !version.is_empty() && version != "0" {
            line.push(' ');
            line.push_str(&version);
        }
        cli.line(line.as_bytes());
        if !statuses.contains(&status) {
            statuses.push(status);
        }
    }
    cli.line(b"");
    let legend: Vec<&str> = statuses
        .iter()
        .map(|s| match s.as_str() {
            "active" => "A = Active",
            "parent" => "P = Parent",
            _ => "I = Inactive",
        })
        .collect();
    cli.line(format!("Legend: {}", legend.join(", ")).as_bytes());
    Ok(())
}
