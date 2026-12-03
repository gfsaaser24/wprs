//! `wp media` (`fix-orientation`, `image-size`, `import`, `regenerate`;
//! wp-cli/media-command Media_Command, WP-CLI 2.11.0), single site.

use super::format::Formatter;
use super::{Assoc, Cli, Command, Halt, Param, unsupported};
use wprs_php::{Key, PhpArray, Value};

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "media fix-orientation",
        alias: None,
        synopsis: "[<attachment-id>...] [--dry-run]",
        params: &[],
        run: Some(super::media_fix_orientation::fix_orientation),
    },
    Command {
        path: "media image-size",
        alias: None,
        synopsis: "[--fields=<fields>] [--format=<format>]",
        params: &[Param {
            name: "format",
            desc: "Render output in a specific format",
            options: &["table", "json", "csv", "yaml", "count"],
            default: Some("table"),
        }],
        run: Some(image_size),
    },
    Command {
        path: "media import",
        alias: None,
        synopsis: "<file>... [--post_id=<post_id>] [--post_name=<post_name>] [--file_name=<name>] [--title=<title>] [--caption=<caption>] [--alt=<alt_text>] [--desc=<description>] [--skip-copy] [--preserve-filetime] [--featured_image] [--porcelain[=<field>]]",
        params: &[],
        run: Some(super::media_import::import),
    },
    Command {
        path: "media regenerate",
        alias: None,
        synopsis: "[<attachment-id>...] [--image_size=<image_size>] [--skip-delete] [--only-missing] [--delete-unknown] [--yes]",
        params: &[],
        run: Some(super::media_regenerate::regenerate),
    },
];

/// The default `fields` of Media_Command::image_size().
const FIELDS: &[&str] = &["name", "width", "height", "crop", "ratio"];

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn string(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

/// Media_Command::gcd().
fn gcd(mut a: i64, mut b: i64) -> i64 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

/// Media_Command::get_ratio().
fn ratio(width: i64, height: i64) -> String {
    if height == 0 {
        return format!("0:{width}");
    }
    if width == 0 {
        return format!("{height}:0");
    }
    let gcd = gcd(width, height);
    format!("{}:{}", width / gcd, height / gcd)
}

/// wp_get_registered_image_subsizes(): the option-backed default sizes and
/// core's additional sizes, then the active theme's add_image_size()
/// registrations (after_setup_theme runs after core's init sizes). A theme
/// size that reuses a name keeps that name's place in the list.
pub(super) fn registered_subsizes(cli: &mut Cli) -> Result<Vec<wprs_media::editor::SubSize>, Halt> {
    crate::admin::require_unhooked(&mut cli.ctx, "intermediate_image_sizes")
        .map_err(unsupported)?;
    let mut sizes = wprs_rest::media_writes::registered_subsizes(&mut cli.ctx)
        .map_err(super::term::rest_error)?;
    wprs_theme::classic::load_theme(&mut cli.ctx).map_err(super::menu::theme_error)?;
    let theme_sizes = wprs_theme::ThemeContext::theme_state(&mut cli.ctx)
        .classic
        .image_sizes
        .clone();
    for (name, width, height, crop) in theme_sizes {
        if width == 0 && height == 0 {
            sizes.retain(|s| s.name != name);
            continue;
        }
        let size = wprs_media::editor::SubSize {
            name: name.clone(),
            width,
            height,
            crop: wprs_media::editor::Crop::from_bool(crop),
        };
        match sizes.iter_mut().find(|s| s.name == name) {
            Some(slot) => *slot = size,
            None => sizes.push(size),
        }
    }
    Ok(sizes)
}

/// Media_Command::image_size(): the registered sizes sorted by width,
/// widest first (a stable sort), after a `full` row.
fn image_size(cli: &mut Cli, _: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let mut sizes = registered_subsizes(cli)?;
    sizes.sort_by_key(|s| std::cmp::Reverse(s.width));
    let mut items = Vec::with_capacity(sizes.len() + 1);
    let mut full = PhpArray::new();
    full.insert(key("name"), string("full"));
    full.insert(key("width"), string(""));
    full.insert(key("height"), string(""));
    full.insert(key("crop"), string("N/A"));
    full.insert(key("ratio"), string("N/A"));
    items.push(full);
    for size in sizes {
        let mut item = PhpArray::new();
        item.insert(key("name"), string(&size.name));
        item.insert(key("width"), Value::Int(size.width));
        item.insert(key("height"), Value::Int(size.height));
        let (crop, ratio) = if size.crop.is_cropped() {
            ("hard", ratio(size.width, size.height))
        } else {
            ("soft", "N/A".to_string())
        };
        item.insert(key("crop"), string(crop));
        item.insert(key("ratio"), string(&ratio));
        items.push(item);
    }
    Formatter::new(assoc, FIELDS).display_items(cli, items)
}
