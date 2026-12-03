//! `wp menu item` (wp-cli/entity-command Menu_Item_Command, WP-CLI 2.11.0).

use super::format::{Formatter, arg_string, out, truthy};
use super::menu::{FORMAT, theme_error};
use super::term::{query_error, rest_error};
use super::{Arg, Assoc, Cli, Command, Halt, unsupported};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::{QueryContext, Row};

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "menu item",
        alias: None,
        synopsis: "<command>",
        params: &[],
        run: None,
    },
    Command {
        path: "menu item add-custom",
        alias: None,
        synopsis: "<menu> <title> <link> [--description=<description>] [--attr-title=<attr-title>] [--target=<target>] [--classes=<classes>] [--position=<position>] [--parent-id=<parent-id>] [--porcelain]",
        params: &[],
        run: Some(add_custom),
    },
    Command {
        path: "menu item add-post",
        alias: None,
        synopsis: "<menu> <post-id> [--title=<title>] [--link=<link>] [--description=<description>] [--attr-title=<attr-title>] [--target=<target>] [--classes=<classes>] [--position=<position>] [--parent-id=<parent-id>] [--porcelain]",
        params: &[],
        run: Some(add_post),
    },
    Command {
        path: "menu item add-term",
        alias: None,
        synopsis: "<menu> <taxonomy> <term-id> [--title=<title>] [--link=<link>] [--description=<description>] [--attr-title=<attr-title>] [--target=<target>] [--classes=<classes>] [--position=<position>] [--parent-id=<parent-id>] [--porcelain]",
        params: &[],
        run: Some(add_term),
    },
    Command {
        path: "menu item delete",
        alias: None,
        synopsis: "<db-id>...",
        params: &[],
        run: Some(delete),
    },
    Command {
        path: "menu item list",
        alias: None,
        synopsis: "<menu> [--fields=<fields>] [--format=<format>]",
        params: &[FORMAT],
        run: Some(list),
    },
    Command {
        path: "menu item update",
        alias: None,
        synopsis: POSITIONAL_UPDATE,
        params: &[],
        run: Some(update),
    },
];

const POSITIONAL_UPDATE: &str = "<db-id> [--title=<title>] [--link=<link>] [--description=<description>] [--attr-title=<attr-title>] [--target=<target>] [--classes=<classes>] [--position=<position>] [--parent-id=<parent-id>]";

/// Menu_Item_Command::$obj_fields.
const FIELDS: &[&str] = &["db_id", "type", "title", "link", "position"];

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn int(s: &str) -> i64 {
    Value::String(s.as_bytes().to_vec()).to_int()
}

/// wp_get_nav_menu_object( $menu ): the menu's term row.
fn menu_row(cli: &mut Cli, menu: &str) -> Result<Option<Row>, Halt> {
    let Some(id) =
        wprs_rest::wp_get_nav_menu_object_id(&mut cli.ctx, menu.as_bytes()).map_err(rest_error)?
    else {
        return Ok(None);
    };
    wprs_theme::classic::nav_menu::wp_get_nav_menu_object(&mut cli.ctx, id).map_err(theme_error)
}

/// get_the_terms( $id, 'nav_menu' )[0]->term_id, or None.
fn item_menu(cli: &mut Cli, id: i64) -> Result<Option<i64>, Halt> {
    if wprs_query::cache::get_post(&mut cli.ctx, id)
        .map_err(query_error)?
        .is_none()
    {
        return Ok(None);
    }
    let p = cli.ctx.table_prefix();
    let ids = cli
        .ctx
        .query_column(&format!(
            "SELECT t.term_id FROM {p}terms AS t INNER JOIN {p}term_taxonomy AS tt ON t.term_id = tt.term_id INNER JOIN {p}term_relationships AS tr ON tr.term_taxonomy_id = tt.term_taxonomy_id WHERE tt.taxonomy IN ('nav_menu') AND tr.object_id = {id} ORDER BY t.name ASC LIMIT 1"
        ))
        .map_err(query_error)?;
    Ok(ids.first().map(|id| int(&String::from_utf8_lossy(id))))
}

/// get_post_meta( $id, $key, true ).
fn post_meta(cli: &mut Cli, id: i64, name: &str) -> Result<Vec<u8>, Halt> {
    let p = cli.ctx.table_prefix();
    let values = cli
        .ctx
        .query_column(&format!(
            "SELECT meta_value FROM {p}postmeta WHERE post_id = {id} AND meta_key = '{name}' ORDER BY meta_id ASC LIMIT 1"
        ))
        .map_err(query_error)?;
    Ok(values.into_iter().next().unwrap_or_default())
}

/// Menu_Item_Command::list_ over wp_get_nav_menu_items( $menu ).
fn list(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let Some(menu) = menu_row(cli, &args[0])? else {
        return Err(cli.error("Invalid menu."));
    };
    let items = wprs_theme::classic::nav_menu::wp_get_nav_menu_items(&mut cli.ctx, &menu)
        .map_err(theme_error)?;
    let mut formatter = Formatter::new(assoc, FIELDS);
    if assoc
        .get("format")
        .is_some_and(|format| arg_string(format) == "ids")
    {
        let ids: Vec<String> = items.iter().map(|item| item.db_id.to_string()).collect();
        out(ids.join(" ").as_bytes());
        return Ok(());
    }
    let rows = items
        .iter()
        .map(|item| {
            let Value::Object { mut properties, .. } = item.value() else {
                unreachable!("a menu item is an object");
            };
            // `current*` come from _wp_menu_item_classes_by_context(),
            // which wp_get_nav_menu_items() does not run.
            for name in ["current", "current_item_ancestor", "current_item_parent"] {
                properties.remove(&key(name));
            }
            properties.insert(key("position"), Value::Int(item.menu_order));
            properties.insert(key("link"), Value::String(item.url.clone()));
            properties
        })
        .collect();
    formatter.display_items(cli, rows)
}

/// Menu_Item_Command::add_post.
fn add_post(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let Some(post) = super::post::fetch(cli, &args[1])? else {
        return Err(cli.error("Invalid post."));
    };
    let mut assoc = assoc.clone();
    assoc.set("object-id", Arg::Str(args[1].clone()));
    let post_type = String::from_utf8_lossy(super::post::row_text(&post, "post_type")).into_owned();
    assoc.set("object", Arg::Str(post_type));
    add_or_update_item(cli, Method::Add, b"post_type", &args[0], 0, &assoc)
}

/// Menu_Item_Command::add_term.
fn add_term(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let mut assoc = assoc.clone();
    assoc.set("object", Arg::Str(args[1].clone()));
    assoc.set("object-id", Arg::Str(args[2].clone()));
    if super::term::get_term_by(cli, "id", &args[2], &args[1])?.is_none() {
        return Err(cli.error("Invalid term."));
    }
    add_or_update_item(cli, Method::Add, b"taxonomy", &args[0], 0, &assoc)
}

/// Menu_Item_Command::add_custom.
fn add_custom(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let mut assoc = assoc.clone();
    assoc.set("title", Arg::Str(args[1].clone()));
    assoc.set("link", Arg::Str(args[2].clone()));
    add_or_update_item(cli, Method::Add, b"custom", &args[0], 0, &assoc)
}

/// Menu_Item_Command::update: the item's menu, then its stored type.
fn update(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let id = int(&args[0]);
    let menu = item_menu(cli, id)?.unwrap_or(0);
    let item_type = post_meta(cli, id, "_menu_item_type")?;
    add_or_update_item(
        cli,
        Method::Update,
        &item_type,
        &menu.to_string(),
        id,
        assoc,
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Method {
    Add,
    Update,
}

/// Menu_Item_Command::add_or_update_item over wp_update_nav_menu_item().
fn add_or_update_item(
    cli: &mut Cli,
    method: Method,
    item_type: &[u8],
    menu: &str,
    db_id: i64,
    assoc: &Assoc,
) -> Result<(), Halt> {
    let Some(menu) = menu_row(cli, menu)? else {
        return Err(cli.error("Invalid menu."));
    };
    let menu_id = int(&String::from_utf8_lossy(super::post::row_text(
        &menu, "term_id",
    )));
    let text = |s: &[u8]| Value::String(s.to_vec());
    let defaults: Vec<(&str, Value)> = if method == Method::Update {
        // Persist the item's stored data (core trac #28138).
        let post = wprs_query::cache::get_post(&mut cli.ctx, db_id)
            .map_err(query_error)?
            .ok_or_else(|| unsupported("wp menu item update of a missing post"))?;
        let status = super::post::row_text(&post, "post_status").to_vec();
        let item = wprs_theme::classic::nav_menu::setup(&mut cli.ctx, post).map_err(theme_error)?;
        // A first item's position 0 becomes 1 (core trac #28140).
        let position = if item.menu_order == 0 {
            1
        } else {
            item.menu_order
        };
        vec![
            ("position", Value::Int(position)),
            ("title", text(&item.title)),
            ("url", text(&item.url)),
            ("description", text(&item.description)),
            ("object", text(&item.object)),
            ("object-id", text(item.object_id.to_string().as_bytes())),
            (
                "parent-id",
                text(item.menu_item_parent.to_string().as_bytes()),
            ),
            ("attr-title", text(&item.attr_title)),
            ("target", text(&item.target)),
            ("classes", text(&item.classes.join(&b' '))),
            ("xfn", text(&item.xfn)),
            ("status", Value::String(status)),
        ]
    } else {
        vec![
            ("position", Value::Int(0)),
            ("title", text(b"")),
            ("url", text(b"")),
            ("description", text(b"")),
            ("object", text(b"")),
            ("object-id", Value::Int(0)),
            ("parent-id", Value::Int(0)),
            ("attr-title", text(b"")),
            ("target", text(b"")),
            ("classes", text(b"")),
            ("xfn", text(b"")),
            // WP-CLI always works with publish.
            ("status", text(b"publish")),
        ]
    };
    let mut args = PhpArray::new();
    let mut position = Value::Null;
    for (name, default) in defaults {
        // `url` is protected in WP-CLI: --link supplies it.
        let flag = if name == "url" {
            assoc.get("link")
        } else {
            assoc.get(name)
        };
        let value = match flag {
            Some(arg) => Value::String(arg_string(arg).into_bytes()),
            None => default,
        };
        if name == "position" {
            position = value.clone();
        }
        let value = match value {
            Value::Int(n) => Value::String(n.to_string().into_bytes()),
            other => other,
        };
        args.insert(key(&format!("menu-item-{name}")), value);
    }
    args.insert(key("menu-item-type"), text(item_type));
    let result = wprs_rest::wp_update_nav_menu_item(&mut cli.ctx, menu_id, db_id, &args)
        .map_err(rest_error)?;
    let id = match result {
        Err(message) => return Err(cli.error(&message)),
        Ok(0) => {
            return Err(cli.error(match method {
                Method::Add => "Couldn't add menu item.",
                Method::Update => "Couldn't update menu item.",
            }));
        }
        Ok(id) => id,
    };
    let position_set = match &position {
        Value::Int(n) => *n != 0,
        Value::String(s) => truthy(&String::from_utf8_lossy(s)),
        _ => false,
    };
    if method == Method::Add && position_set {
        reorder_menu_items(cli, menu_id, position.to_int(), 1, id)?;
    }
    // is_object_in_term() then wp_set_object_terms(): the item is already
    // in the menu, since wp_update_nav_menu_item() assigned it.
    match method {
        Method::Add
            if assoc
                .get("porcelain")
                .is_some_and(|p| truthy(&arg_string(p))) =>
        {
            cli.line(id.to_string().as_bytes());
        }
        Method::Add => cli.success("Menu item added."),
        Method::Update => cli.success("Menu item updated."),
    }
    Ok(())
}

/// Menu_Item_Command::reorder_menu_items: the term ID is compared with
/// term_taxonomy_id, as WP-CLI does.
fn reorder_menu_items(
    cli: &mut Cli,
    menu_id: i64,
    min_position: i64,
    increment: i64,
    ignore_item_id: i64,
) -> Result<(), Halt> {
    let p = cli.ctx.table_prefix();
    cli.ctx
        .query_column(&format!(
            "UPDATE {p}posts SET `menu_order`=`menu_order`+({increment}) WHERE `menu_order`>={min_position} AND ID IN (SELECT object_id FROM {p}term_relationships WHERE term_taxonomy_id={menu_id}) AND ID<>{ignore_item_id}"
        ))
        .map_err(query_error)?;
    Ok(())
}

/// Menu_Item_Command::delete over wp_delete_post( $id, true ), then
/// Utils\report_batch_operation_results( 'menu item', 'delete', ... ).
fn delete(cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    let (mut count, mut errors) = (0, 0);
    for arg in args {
        let post = super::post::fetch(cli, arg)?;
        let id = int(arg);
        let menu_term = match post {
            Some(_) => item_menu(cli, id)?,
            None => None,
        };
        let parent_menu_id = int(&String::from_utf8_lossy(&post_meta(
            cli,
            id,
            "_menu_item_menu_item_parent",
        )?));
        let deleted = wp_delete_post(cli, id)?;
        if !deleted {
            cli.warning(&format!("Couldn't delete menu item {arg}."));
            errors += 1;
            continue;
        }
        if let (Some(menu), Some(post)) = (menu_term, &post) {
            let order = super::post::row_int(post, "menu_order");
            reorder_menu_items(cli, menu, order, -1, 0)?;
        }
        if parent_menu_id != 0 {
            let p = cli.ctx.table_prefix();
            let children = cli
                .ctx
                .query_column(&format!(
                    "SELECT post_id FROM {p}postmeta WHERE meta_key='_menu_item_menu_item_parent' AND meta_value='{id}'"
                ))
                .map_err(query_error)?;
            if !children.is_empty() {
                cli.ctx
                    .query_column(&format!(
                        "UPDATE {p}postmeta SET meta_value = {parent_menu_id} WHERE meta_key = '_menu_item_menu_item_parent' AND meta_value='{id}'"
                    ))
                    .map_err(query_error)?;
                let ids: Vec<i64> = children
                    .iter()
                    .map(|child| int(&String::from_utf8_lossy(child)))
                    .collect();
                wprs_query::cache::clean_post_cache(&mut cli.ctx, &ids);
            }
        }
        count += 1;
    }
    let total = args.len();
    if errors > 0 {
        return Err(if count > 0 {
            cli.error(&format!("Only deleted {count} of {total} menu items."))
        } else {
            cli.error("No menu items deleted.")
        });
    }
    if count > 0 {
        cli.success(&format!("Deleted {count} of {total} menu items."));
    } else {
        let noun = if total > 1 { "Menu items" } else { "Menu item" };
        cli.success(&format!("{noun} already deleted."));
    }
    Ok(())
}

/// wp_delete_post( $id, true ): false for a missing post.
fn wp_delete_post(cli: &mut Cli, id: i64) -> Result<bool, Halt> {
    let Some(post) = wprs_query::cache::get_post(&mut cli.ctx, id).map_err(query_error)? else {
        return Ok(false);
    };
    if super::post::row_text(&post, "post_type") == b"nav_menu_item" {
        wprs_rest::delete_menu_item_post(&mut cli.ctx, id).map_err(rest_error)?;
        return Ok(true);
    }
    wprs_rest::wp_delete_post(&mut cli.ctx, id, true).map_err(rest_error)
}
