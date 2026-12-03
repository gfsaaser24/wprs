//! `wp menu` and `wp menu location` (wp-cli/entity-command Menu_Command
//! and Menu_Location_Command, WP-CLI 2.11.0).
//!
//! `wp menu item` is in menu_item.rs.

use super::format::{Formatter, arg_string, out, truthy};
use super::term::{query_error, rest_error, wp_term_vars};
use super::{Assoc, Cli, Command, Halt, Param, unsupported};
use wprs_php::{Key, PhpArray, Value};

pub(super) const FORMAT: Param = Param {
    name: "format",
    desc: "Render output in a particular format.",
    options: &["table", "csv", "json", "count", "ids", "yaml"],
    default: Some("table"),
};

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "menu create",
        alias: None,
        synopsis: "<menu-name> [--porcelain]",
        params: &[],
        run: Some(create),
    },
    Command {
        path: "menu delete",
        alias: None,
        synopsis: "<menu>...",
        params: &[],
        run: Some(delete),
    },
    Command {
        path: "menu list",
        alias: None,
        synopsis: "[--fields=<fields>] [--format=<format>]",
        params: &[FORMAT],
        run: Some(list),
    },
    Command {
        path: "menu location",
        alias: None,
        synopsis: "<command>",
        params: &[],
        run: None,
    },
    Command {
        path: "menu location assign",
        alias: None,
        synopsis: "<menu> <location>",
        params: &[],
        run: Some(assign),
    },
    Command {
        path: "menu location list",
        alias: None,
        synopsis: "[--format=<format>]",
        params: &[Param {
            options: &["table", "csv", "json", "count", "yaml", "ids"],
            ..FORMAT
        }],
        run: Some(location_list),
    },
    Command {
        path: "menu location remove",
        alias: None,
        synopsis: "<menu> <location>",
        params: &[],
        run: Some(remove),
    },
];

/// Menu_Command::$obj_fields.
const FIELDS: &[&str] = &["term_id", "name", "slug", "locations", "count"];

pub(super) fn theme_error(e: wprs_theme::ThemeError) -> Halt {
    match e {
        wprs_theme::ThemeError::Unsupported(part) => unsupported(part),
        e => super::error(&format!("wprs: the theme mod access failed: {e}")),
    }
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

/// wp_get_nav_menu_object( $menu ): the menu's term ID.
fn menu_object(cli: &mut Cli, menu: &str) -> Result<Option<i64>, Halt> {
    wprs_rest::wp_get_nav_menu_object_id(&mut cli.ctx, menu.as_bytes()).map_err(rest_error)
}

/// get_registered_nav_menus(), once the active theme has registered its
/// locations.
fn registered_nav_menus(cli: &mut Cli) -> Result<Vec<(String, String)>, Halt> {
    wprs_theme::classic::load_theme(&mut cli.ctx).map_err(theme_error)?;
    Ok(wprs_theme::ThemeContext::theme_state(&mut cli.ctx)
        .classic
        .nav_menus
        .clone())
}

fn nav_menu_locations(cli: &mut Cli) -> Result<PhpArray, Halt> {
    wprs_theme::classic::menus::get_nav_menu_locations(&mut cli.ctx).map_err(theme_error)
}

fn set_nav_menu_locations(cli: &mut Cli, locations: PhpArray) -> Result<(), Halt> {
    wprs_theme::classic::mods::set_theme_mod(
        &mut cli.ctx,
        "nav_menu_locations",
        Value::Array(locations),
    )
    .map(|_| ())
    .map_err(theme_error)
}

/// Menu_Command::create over wp_create_nav_menu().
fn create(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let created = wprs_rest::wp_update_nav_menu_name(&mut cli.ctx, 0, args[0].as_bytes())
        .map_err(rest_error)?;
    match created {
        Err(e) => Err(cli.error(&e.message)),
        Ok(id)
            if assoc
                .get("porcelain")
                .is_some_and(|p| truthy(&arg_string(p))) =>
        {
            cli.line(id.to_string().as_bytes());
            Ok(())
        }
        Ok(id) => {
            cli.success(&format!("Created menu {id}."));
            Ok(())
        }
    }
}

/// Menu_Command::delete over wp_delete_nav_menu(), then
/// Utils\report_batch_operation_results( 'menu', 'delete', ... ).
fn delete(cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    let (mut count, mut errors) = (0, 0);
    for arg in args {
        let deleted = match menu_object(cli, arg)? {
            Some(id) => {
                wprs_rest::wp_delete_nav_menu(&mut cli.ctx, id).map_err(rest_error)?
                    == wprs_rest::Deleted::Deleted
            }
            None => false,
        };
        if deleted {
            cli.log(format!("Deleted menu '{arg}'.").as_bytes());
            count += 1;
        } else {
            cli.warning(&format!("Couldn't delete menu '{arg}'."));
            errors += 1;
        }
    }
    let total = args.len();
    if errors > 0 {
        return Err(if count > 0 {
            cli.error(&format!("Only deleted {count} of {total} menus."))
        } else {
            cli.error("No menus deleted.")
        });
    }
    if count > 0 {
        cli.success(&format!("Deleted {count} of {total} menus."));
    } else {
        let noun = if total > 1 { "Menus" } else { "Menu" };
        cli.success(&format!("{noun} already deleted."));
    }
    Ok(())
}

/// Menu_Command::list_ over wp_get_nav_menus() and
/// get_nav_menu_locations().
fn list(cli: &mut Cli, _args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    for hook in ["wp_get_nav_menus", "get_terms", "get_term", "get_nav_menu"] {
        crate::admin::require_unhooked(&mut cli.ctx, hook).map_err(unsupported)?;
    }
    // get_terms( 'nav_menu', array( 'hide_empty' => false, 'orderby' =>
    // 'name' ) ).
    let prefix = wprs_query::QueryContext::table_prefix(&cli.ctx);
    let ids = wprs_query::QueryContext::query_column(
        &mut cli.ctx,
        &format!(
            "SELECT t.term_id FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE tt.taxonomy IN ('nav_menu') ORDER BY t.name ASC"
        ),
    )
    .map_err(query_error)?;
    let mut menus = Vec::new();
    for id in ids {
        let id = Value::String(id).to_int();
        match wprs_query::cache::get_term(&mut cli.ctx, id, None).map_err(query_error)? {
            Some(row) => menus.push(wp_term_vars(&row)),
            None => return Err(unsupported("wp menu list over shared terms")),
        }
    }
    let menu_locations = nav_menu_locations(cli)?;
    let implode = assoc
        .get("format")
        .is_none_or(|format| matches!(arg_string(format).as_str(), "csv" | "table"));
    for menu in &mut menus {
        let term_id = menu.get(&key("term_id")).cloned().unwrap_or(Value::Null);
        let held: Vec<Vec<u8>> = menu_locations
            .iter()
            .filter(|(_, id)| **id == term_id)
            .map(|(location, _)| match location {
                Key::Int(n) => n.to_string().into_bytes(),
                Key::String(s) => s.clone(),
            })
            .collect();
        let locations = if implode {
            Value::String(held.join(&b","[..]))
        } else {
            let mut list = PhpArray::new();
            for (i, location) in held.into_iter().enumerate() {
                list.insert(Key::Int(i as i64), Value::String(location));
            }
            Value::Array(list)
        };
        menu.insert(key("locations"), locations);
    }
    let mut formatter = Formatter::new(assoc, FIELDS).prefix("nav_menu");
    if formatter.format() == "ids" {
        let ids: Vec<String> = menus
            .iter()
            .map(|menu| {
                menu.get(&key("term_id"))
                    .map_or(0, Value::to_int)
                    .to_string()
            })
            .collect();
        out(ids.join(" ").as_bytes());
        return Ok(());
    }
    formatter.display_items(cli, menus)
}

/// Menu_Location_Command::list_ over get_registered_nav_menus().
fn location_list(cli: &mut Cli, _args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let locations = registered_nav_menus(cli)?;
    let mut formatter = Formatter::new(assoc, &["location", "description"]);
    if formatter.format() == "ids" {
        let ids: Vec<&str> = locations.iter().map(|(l, _)| l.as_str()).collect();
        out(ids.join(" ").as_bytes());
        return Ok(());
    }
    let items = locations
        .into_iter()
        .map(|(location, description)| {
            let mut item = PhpArray::new();
            item.insert(key("location"), Value::String(location.into_bytes()));
            item.insert(key("description"), Value::String(description.into_bytes()));
            item
        })
        .collect();
    formatter.display_items(cli, items)
}

/// Menu_Location_Command::assign.
fn assign(cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    let (menu, location) = (&args[0], &args[1]);
    let Some(term_id) = menu_object(cli, menu)? else {
        return Err(cli.error(&format!("Invalid menu {menu}.")));
    };
    if !registered_nav_menus(cli)?
        .iter()
        .any(|(known, _)| known == location)
    {
        return Err(cli.error(&format!("Invalid location {location}.")));
    }
    let mut locations = nav_menu_locations(cli)?;
    locations.insert(
        Key::from_bytes(location.as_bytes().to_vec()),
        Value::Int(term_id),
    );
    set_nav_menu_locations(cli, locations)?;
    cli.success(&format!("Assigned location {location} to menu {menu}."));
    Ok(())
}

/// Menu_Location_Command::remove.
fn remove(cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    let (menu, location) = (&args[0], &args[1]);
    let Some(term_id) = menu_object(cli, menu)? else {
        return Err(cli.error("Invalid menu."));
    };
    let mut locations = nav_menu_locations(cli)?;
    let location_key = Key::from_bytes(location.as_bytes().to_vec());
    // Utils\get_flag_value( $locations, $location ) !== $menu->term_id.
    if locations.get(&location_key) != Some(&Value::Int(term_id)) {
        return Err(cli.error("Menu isn't assigned to location."));
    }
    locations.insert(location_key, Value::Int(0));
    set_nav_menu_locations(cli, locations)?;
    cli.success("Removed location from menu.");
    Ok(())
}
