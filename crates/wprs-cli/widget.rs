//! `wp sidebar` and `wp widget` (wp-cli/widget-command Sidebar_Command and
//! Widget_Command, WP-CLI 2.11.0).
//!
//! The commands read and write the sidebars_widgets option and the
//! widget_<id_base> options directly; only `add` and `update` call a widget
//! class, its update() (wprs_rest::widget_factory_update).

use super::format::{Formatter, out};
use super::menu::theme_error;
use super::term::rest_error;
use super::{Arg, Assoc, Cli, Command, Halt, Param, unsupported};
use wprs_php::{Key, PhpArray, Value};

const SIDEBAR_FORMAT: Param = Param {
    name: "format",
    desc: "Render output in a particular format.",
    options: &["table", "csv", "json", "ids", "count", "yaml"],
    default: Some("table"),
};

const WIDGET_FORMAT: Param = Param {
    name: "format",
    desc: "Render output in a particular format.",
    options: &["table", "csv", "ids", "json", "count", "yaml"],
    default: Some("table"),
};

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "sidebar list",
        alias: None,
        synopsis: "[--fields=<fields>] [--format=<format>]",
        params: &[SIDEBAR_FORMAT],
        run: Some(sidebar_list),
    },
    Command {
        path: "widget add",
        alias: None,
        synopsis: "<name> <sidebar-id> [<position>] [--<field>=<value>]",
        params: &[],
        run: Some(add),
    },
    Command {
        path: "widget deactivate",
        alias: None,
        synopsis: "<widget-id>...",
        params: &[],
        run: Some(deactivate),
    },
    Command {
        path: "widget delete",
        alias: None,
        synopsis: "<widget-id>...",
        params: &[],
        run: Some(delete),
    },
    Command {
        path: "widget list",
        alias: None,
        synopsis: "<sidebar-id> [--fields=<fields>] [--format=<format>]",
        params: &[WIDGET_FORMAT],
        run: Some(list),
    },
    Command {
        path: "widget move",
        alias: None,
        synopsis: "<widget-id> [--position=<position>] [--sidebar-id=<sidebar-id>]",
        params: &[],
        run: Some(move_),
    },
    Command {
        path: "widget reset",
        alias: None,
        synopsis: "[<sidebar-id>...] [--all]",
        params: &[],
        run: Some(reset),
    },
    Command {
        path: "widget update",
        alias: None,
        synopsis: "<widget-id> [--<field>=<value>]",
        params: &[],
        run: Some(update),
    },
];

const INACTIVE: &str = "wp_inactive_widgets";

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn text(value: &str) -> Value {
    Value::String(value.as_bytes().to_vec())
}

fn option_error(error: wprs_options::OptionError) -> Halt {
    match error {
        wprs_options::OptionError::Unsupported(part) => unsupported(part),
        other => super::error(&format!("wprs: {other}")),
    }
}

/// $wp_registered_sidebars after `widgets_init`: the theme's sidebars.
fn theme_sidebars(cli: &mut Cli) -> Result<Vec<(Vec<u8>, PhpArray)>, Halt> {
    wprs_theme::classic::load_theme(&mut cli.ctx).map_err(theme_error)?;
    if wprs_theme::classic::loaded(&mut cli.ctx).is_some() {
        wprs_theme::classic::widgets::wp_widgets_init(&mut cli.ctx).map_err(theme_error)?;
    }
    wprs_rest::registered_sidebars(&mut cli.ctx).map_err(rest_error)
}

/// $wp_registered_sidebars after Utils\wp_register_unused_sidebar(): the
/// theme's sidebars, then the Inactive Widgets sidebar (replacing one
/// registered with its id).
fn registered_sidebars(cli: &mut Cli) -> Result<Vec<(Vec<u8>, PhpArray)>, Halt> {
    let mut sidebars = theme_sidebars(cli)?;
    crate::admin::require_unhooked(&mut cli.ctx, "register_sidebar_defaults")
        .map_err(unsupported)?;
    crate::admin::require_unhooked(&mut cli.ctx, "register_sidebar").map_err(unsupported)?;
    // register_sidebar(): wp_parse_args( $args, $defaults ), every
    // argument being one of the defaults' keys.
    let inactive: [(&str, Value); 11] = [
        ("name", text("Inactive Widgets")),
        ("id", text(INACTIVE)),
        (
            "description",
            text("Drag widgets here to remove them from the sidebar but keep their settings."),
        ),
        ("class", text("inactive-sidebar")),
        ("before_widget", text("")),
        ("after_widget", text("")),
        ("before_title", text("")),
        ("after_title", text("")),
        ("before_sidebar", text("")),
        ("after_sidebar", text("")),
        ("show_in_rest", Value::Bool(false)),
    ];
    let mut sidebar = PhpArray::new();
    for (name, value) in inactive {
        sidebar.insert(key(name), value);
    }
    match sidebars
        .iter_mut()
        .find(|(id, _)| id == INACTIVE.as_bytes())
    {
        Some(entry) => entry.1 = sidebar,
        None => sidebars.push((INACTIVE.as_bytes().to_vec(), sidebar)),
    }
    Ok(sidebars)
}

/// Widget_Command::validate_sidebar().
fn validate_sidebar(cli: &mut Cli, sidebar_id: &str) -> Result<(), Halt> {
    if registered_sidebars(cli)?
        .iter()
        .any(|(id, _)| id == sidebar_id.as_bytes())
    {
        Ok(())
    } else {
        Err(cli.error("Invalid sidebar."))
    }
}

/// Widget_Command::wp_get_sidebars_widgets(): the option without its
/// array_version, as (sidebar id, widget ids) lists.
fn sidebars_widgets(cli: &mut Cli) -> Result<Vec<(String, Vec<Value>)>, Halt> {
    let value = wprs_options::get(
        &mut cli.ctx,
        "sidebars_widgets",
        Some(Value::Array(PhpArray::new())),
    )
    .map_err(option_error)?;
    let Value::Array(all) = value else {
        return Err(unsupported(
            "wp widget over a non-array sidebars_widgets option",
        ));
    };
    let mut sidebars = Vec::new();
    for (sidebar, widgets) in all.iter() {
        let Key::String(sidebar) = sidebar else {
            return Err(unsupported("wp widget over numeric sidebar ids"));
        };
        if sidebar == b"array_version" {
            continue;
        }
        let Value::Array(widgets) = widgets else {
            return Err(unsupported("wp widget over a non-array sidebar"));
        };
        let mut list = Vec::new();
        for (i, (k, widget)) in widgets.iter().enumerate() {
            if *k != Key::Int(i as i64) {
                return Err(unsupported("wp widget over a sidebar that is not a list"));
            }
            list.push(widget.clone());
        }
        sidebars.push((String::from_utf8_lossy(sidebar).into_owned(), list));
    }
    Ok(sidebars)
}

/// update_option( 'sidebars_widgets', $all_widgets ).
fn save_sidebars_widgets(cli: &mut Cli, sidebars: Vec<(String, Vec<Value>)>) -> Result<(), Halt> {
    let mut all = PhpArray::new();
    for (sidebar, widgets) in sidebars {
        all.insert(key(&sidebar), to_list(widgets));
    }
    wprs_options::update(
        &mut cli.ctx,
        "sidebars_widgets",
        Value::Array(all),
        &Value::Null,
    )
    .map_err(option_error)?;
    Ok(())
}

fn to_list(values: Vec<Value>) -> Value {
    let mut array = PhpArray::new();
    for (i, value) in values.into_iter().enumerate() {
        array.insert(Key::Int(i as i64), value);
    }
    Value::Array(array)
}

fn is_widget(value: &Value, widget_id: &str) -> bool {
    matches!(value, Value::String(id) if id == widget_id.as_bytes())
}

/// explode( '-', $widget_id ): the name and the popped option index.
fn split_widget_id(widget_id: &str) -> (String, String) {
    match widget_id.rfind('-') {
        Some(at) => (widget_id[..at].to_string(), widget_id[at + 1..].to_string()),
        None => (String::new(), widget_id.to_string()),
    }
}

/// get_option( 'widget_' . $name, $default ) as an array.
fn widget_options(cli: &mut Cli, name: &str, default: Value) -> Result<Option<PhpArray>, Halt> {
    match wprs_options::get(&mut cli.ctx, &format!("widget_{name}"), Some(default))
        .map_err(option_error)?
    {
        Value::Array(options) => Ok(Some(options)),
        _ => Ok(None),
    }
}

/// Widget_Command::get_sidebar_widgets().
fn sidebar_widgets(cli: &mut Cli, sidebar_id: &str) -> Result<Vec<PhpArray>, Halt> {
    let all = sidebars_widgets(cli)?;
    let Some((_, widgets)) = all.into_iter().find(|(id, _)| id == sidebar_id) else {
        return Ok(Vec::new());
    };
    let mut prepared = Vec::new();
    for (position, widget) in widgets.iter().enumerate() {
        let Value::String(widget_id) = widget else {
            return Err(unsupported("wp widget over non-string widget ids"));
        };
        let widget_id = String::from_utf8_lossy(widget_id).into_owned();
        let (name, option_index) = split_widget_id(&widget_id);
        // $widget_options[ $option_index ] of a missing option or instance
        // warns in PHP.
        let options = widget_options(cli, &name, Value::Bool(false))?
            .and_then(|options| options.get(&key(&option_index)).cloned());
        let Some(options) = options else {
            return Err(unsupported(
                "wp widget over a widget without saved settings",
            ));
        };
        let mut item = PhpArray::new();
        item.insert(key("name"), Value::String(name.into_bytes()));
        item.insert(key("id"), Value::String(widget_id.into_bytes()));
        item.insert(key("position"), Value::Int(position as i64 + 1));
        item.insert(key("options"), options);
        prepared.push(item);
    }
    Ok(prepared)
}

/// Widget_Command::get_widget_data(): the sidebar and index holding the
/// widget.
fn locate(cli: &mut Cli, widget_id: &str) -> Result<Option<(String, usize)>, Halt> {
    for (sidebar, widgets) in sidebars_widgets(cli)? {
        if let Some(index) = widgets.iter().position(|w| is_widget(w, widget_id)) {
            return Ok(Some((sidebar, index)));
        }
    }
    Ok(None)
}

/// PHP array_slice( $list, $offset, $length ).
fn array_slice(values: &[Value], offset: i64, length: i64) -> Vec<Value> {
    let n = values.len() as i64;
    if offset > n {
        return Vec::new();
    }
    let offset = if offset < 0 {
        (n + offset).max(0)
    } else {
        offset
    };
    let length = if length < 0 {
        n - offset + length
    } else {
        length.min(n - offset)
    };
    if length <= 0 {
        return Vec::new();
    }
    values[offset as usize..(offset + length) as usize].to_vec()
}

/// array_splice()'s offset normalisation.
fn splice_offset(len: usize, offset: i64) -> usize {
    let n = len as i64;
    let offset = if offset < 0 {
        (n + offset).max(0)
    } else {
        offset.min(n)
    };
    offset as usize
}

/// Widget_Command::move_sidebar_widget().
fn move_sidebar_widget(
    cli: &mut Cli,
    widget_id: &str,
    current: Option<(&str, usize)>,
    new_sidebar_id: &str,
    new_index: i64,
) -> Result<(), Halt> {
    let mut all = sidebars_widgets(cli)?;
    let mut needs_placement = true;
    if let Some((current_sidebar_id, current_index)) = current
        && !current_sidebar_id.is_empty()
        && current_sidebar_id != "0"
    {
        let Some((_, widgets)) = all.iter_mut().find(|(id, _)| id == current_sidebar_id) else {
            return Err(unsupported("moving a widget out of a missing sidebar"));
        };
        if current_sidebar_id != new_sidebar_id {
            if current_index < widgets.len() {
                widgets.remove(current_index);
            }
        } else {
            let at = splice_offset(widgets.len(), current_index as i64);
            let part: Vec<Value> = widgets.drain(at..(at + 1).min(widgets.len())).collect();
            let at = splice_offset(widgets.len(), new_index);
            widgets.splice(at..at, part);
            needs_placement = false;
        }
    }
    if needs_placement {
        let widgets = all
            .iter()
            .find(|(id, _)| id == new_sidebar_id)
            .map(|(_, widgets)| widgets.clone())
            .unwrap_or_default();
        let mut placed = array_slice(&widgets, 0, new_index);
        placed.push(Value::String(widget_id.as_bytes().to_vec()));
        placed.extend(array_slice(&widgets, new_index, widgets.len() as i64));
        match all.iter_mut().find(|(id, _)| id == new_sidebar_id) {
            Some(entry) => entry.1 = placed,
            None => all.push((new_sidebar_id.to_string(), placed)),
        }
    }
    save_sidebars_widgets(cli, all)
}

/// `$position - 1` for an integer argument.
fn index_arg(arg: &Arg) -> Result<i64, Halt> {
    match arg {
        Arg::Bool(true) => Ok(0),
        Arg::Str(s) => s
            .parse::<i64>()
            .map(|n| n - 1)
            .map_err(|_| unsupported("wp widget with a non-integer position")),
        Arg::Bool(false) => Err(unsupported("wp widget with a negated position")),
    }
}

/// The CLI's associative arguments as the widget's $new_instance.
fn instance_args(assoc: &Assoc) -> PhpArray {
    let mut instance = PhpArray::new();
    for (name, value) in assoc.iter() {
        let value = match value {
            Arg::Str(s) => Value::String(s.as_bytes().to_vec()),
            Arg::Bool(b) => Value::Bool(*b),
        };
        instance.insert(key(name), value);
    }
    instance
}

/// Widget_Command::sanitize_widget_options(): `$widget->update()`, or an
/// empty array for an unregistered id_base.
fn sanitize_widget_options(
    cli: &mut Cli,
    id_base: &str,
    dirty: &PhpArray,
    old: PhpArray,
) -> Result<PhpArray, Halt> {
    Ok(
        wprs_rest::widget_factory_update(&mut cli.ctx, id_base.as_bytes(), dirty, old)
            .map_err(rest_error)?
            .unwrap_or_default(),
    )
}

/// update_option( 'widget_' . $name, $value ).
fn save_widget_options(cli: &mut Cli, name: &str, options: PhpArray) -> Result<(), Halt> {
    wprs_options::update(
        &mut cli.ctx,
        &format!("widget_{name}"),
        Value::Array(options),
        &Value::Null,
    )
    .map_err(option_error)?;
    Ok(())
}

/// Sidebar_Command::list_.
fn sidebar_list(cli: &mut Cli, _args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let sidebars = registered_sidebars(cli)?;
    let mut formatter = Formatter::new(assoc, &["name", "id", "description"]);
    if formatter.format() == "ids" {
        let ids: Vec<String> = sidebars
            .iter()
            .map(|(id, _)| String::from_utf8_lossy(id).into_owned())
            .collect();
        out(ids.join(" ").as_bytes());
        return Ok(());
    }
    formatter.display_items(cli, sidebars.into_iter().map(|(_, s)| s).collect())
}

/// Widget_Command::list_.
fn list(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let sidebar_id = &args[0];
    validate_sidebar(cli, sidebar_id)?;
    let widgets = sidebar_widgets(cli, sidebar_id)?;
    let mut formatter = Formatter::new(assoc, &["name", "id", "position", "options"]);
    if formatter.format() == "ids" {
        let ids: Vec<String> = widgets
            .iter()
            .map(|w| {
                String::from_utf8_lossy(w.get(&key("id")).map_or(&[][..], |id| match id {
                    Value::String(id) => id,
                    _ => &[],
                }))
                .into_owned()
            })
            .collect();
        out(ids.join(" ").as_bytes());
        return Ok(());
    }
    formatter.display_items(cli, widgets)
}

/// Widget_Command::add.
fn add(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let (name, sidebar_id) = (&args[0], &args[1]);
    validate_sidebar(cli, sidebar_id)?;
    let position = match args.get(2) {
        Some(position) => index_arg(&Arg::Str(position.clone()))?,
        None => sidebar_widgets(cli, sidebar_id)?.len() as i64,
    };
    if !wprs_rest::widget_factory_has(name.as_bytes()) {
        return Err(cli.error("Invalid widget type."));
    }
    let Some(mut options) = widget_options(cli, name, Value::Array(PhpArray::new()))? else {
        return Err(unsupported("wp widget add over non-array widget settings"));
    };
    let multiwidget = key("_multiwidget");
    if options.get(&multiwidget).is_none_or(|v| *v == Value::Null) {
        options.insert(multiwidget.clone(), Value::Int(1));
    }
    let last = options
        .iter()
        .map(|(k, _)| k)
        .filter(|k| **k != multiwidget)
        .last();
    let option_index = match last {
        None => 1,
        Some(Key::Int(n)) => n + 1,
        Some(Key::String(_)) => {
            return Err(unsupported(
                "wp widget add over non-numeric widget settings keys",
            ));
        }
    };
    let instance = sanitize_widget_options(cli, name, &instance_args(assoc), PhpArray::new())?;
    options.insert(Key::Int(option_index), Value::Array(instance));
    save_widget_options(cli, name, options)?;
    let widget_id = format!("{name}-{option_index}");
    move_sidebar_widget(cli, &widget_id, None, sidebar_id, position)?;
    cli.success("Added widget to sidebar.");
    Ok(())
}

/// PHP array_merge() of two arrays: string keys overwrite, integer keys
/// are renumbered.
fn array_merge(first: &PhpArray, second: &PhpArray) -> PhpArray {
    let mut merged = PhpArray::new();
    let mut next = 0;
    for (k, value) in first.iter().chain(second.iter()) {
        match k {
            Key::Int(_) => {
                merged.insert(Key::Int(next), value.clone());
                next += 1;
            }
            Key::String(_) => merged.insert(k.clone(), value.clone()),
        }
    }
    merged
}

/// Widget_Command::update.
fn update(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let widget_id = &args[0];
    if locate(cli, widget_id)?.is_none() {
        return Err(cli.error("Widget doesn't exist."));
    }
    if assoc.iter().next().is_none() {
        return Err(cli.error("No options specified to update."));
    }
    let (name, option_index) = split_widget_id(widget_id);
    let Some(mut options) = widget_options(cli, &name, Value::Array(PhpArray::new()))? else {
        return Err(unsupported(
            "wp widget update over non-array widget settings",
        ));
    };
    let index = key(&option_index);
    let old = match options.get(&index) {
        Some(Value::Array(old)) => old.clone(),
        _ => {
            return Err(unsupported(
                "wp widget update of a widget without saved settings",
            ));
        }
    };
    let clean = sanitize_widget_options(cli, &name, &instance_args(assoc), old.clone())?;
    options.insert(index, Value::Array(array_merge(&old, &clean)));
    save_widget_options(cli, &name, options)?;
    cli.success("Widget updated.");
    Ok(())
}

/// Widget_Command::move.
fn move_(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let widget_id = &args[0];
    let Some((current_sidebar_id, current_index)) = locate(cli, widget_id)? else {
        return Err(cli.error("Widget doesn't exist."));
    };
    // empty( $assoc_args[ ... ] ).
    let given = |name: &str| match assoc.get(name) {
        None | Some(Arg::Bool(false)) => None,
        Some(Arg::Str(s)) if s.is_empty() || s == "0" => None,
        Some(arg) => Some(arg.clone()),
    };
    let (position, sidebar) = (given("position"), given("sidebar-id"));
    if position.is_none() && sidebar.is_none() {
        return Err(cli.error("A new position or new sidebar must be specified."));
    }
    let new_sidebar_id = match sidebar {
        Some(Arg::Str(id)) => id,
        Some(_) => return Err(unsupported("wp widget move with a valueless --sidebar-id")),
        None => current_sidebar_id.clone(),
    };
    validate_sidebar(cli, &new_sidebar_id)?;
    let mut new_index = match &position {
        Some(position) => index_arg(position)?,
        None => current_index as i64,
    };
    if new_sidebar_id != current_sidebar_id && new_index == current_index as i64 {
        new_index = 0;
    }
    move_sidebar_widget(
        cli,
        widget_id,
        Some((&current_sidebar_id, current_index)),
        &new_sidebar_id,
        new_index,
    )?;
    cli.success("Widget moved.");
    Ok(())
}

/// Moves a widget to the end of wp_inactive_widgets.
fn to_inactive(cli: &mut Cli, widget_id: &str, sidebar_id: &str, index: usize) -> Result<(), Halt> {
    let end = sidebar_widgets(cli, INACTIVE)?.len() as i64;
    move_sidebar_widget(cli, widget_id, Some((sidebar_id, index)), INACTIVE, end)
}

/// Widget_Command::deactivate.
fn deactivate(cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    let (mut count, mut errors) = (0, 0);
    for widget_id in args {
        let Some((sidebar_id, index)) = locate(cli, widget_id)? else {
            cli.warning(&format!("Widget '{widget_id}' doesn't exist."));
            errors += 1;
            continue;
        };
        if sidebar_id == INACTIVE {
            cli.warning(&format!("'{widget_id}' is already deactivated."));
            continue;
        }
        to_inactive(cli, widget_id, &sidebar_id, index)?;
        count += 1;
    }
    super::report_batch(cli, "widget", "deactivate", args.len(), count, errors, None)
}

/// Widget_Command::delete.
fn delete(cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    let (mut count, mut errors) = (0, 0);
    for widget_id in args {
        let Some((sidebar_id, index)) = locate(cli, widget_id)? else {
            cli.warning(&format!("Widget '{widget_id}' doesn't exist."));
            errors += 1;
            continue;
        };
        let (name, option_index) = split_widget_id(widget_id);
        let Some(mut options) = widget_options(cli, &name, Value::Array(PhpArray::new()))? else {
            return Err(unsupported(
                "wp widget delete over non-array widget settings",
            ));
        };
        options.remove(&key(&option_index));
        save_widget_options(cli, &name, options)?;
        let mut all = sidebars_widgets(cli)?;
        if let Some((_, widgets)) = all.iter_mut().find(|(id, _)| *id == sidebar_id)
            && index < widgets.len()
        {
            widgets.remove(index);
        }
        save_sidebars_widgets(cli, all)?;
        count += 1;
    }
    super::report_batch(cli, "widget", "delete", args.len(), count, errors, None)
}

/// Widget_Command::reset.
fn reset(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let all = assoc
        .get("all")
        .is_some_and(|a| !matches!(a, Arg::Bool(false)));
    if !all && args.is_empty() {
        return Err(cli.error("Please specify one or more sidebars, or use --all."));
    }
    // reset never calls wp_register_unused_sidebar(), so the Inactive
    // Widgets sidebar is registered only when the theme registers it.
    let registered = theme_sidebars(cli)?;
    let sidebars: Vec<String> = if all {
        registered
            .iter()
            .map(|(id, _)| String::from_utf8_lossy(id).into_owned())
            .collect()
    } else {
        args.to_vec()
    };
    // isset( $args['wp_inactive_widgets'] ) tests a key of a list, so the
    // inactive sidebar stays in the list.
    if sidebars.is_empty() {
        return Err(cli.error("No sidebar registered."));
    }
    let (mut count, mut errors) = (0, 0);
    for sidebar_id in &sidebars {
        if !registered.iter().any(|(id, _)| id == sidebar_id.as_bytes()) {
            cli.warning(&format!("Invalid sidebar: {sidebar_id}"));
            errors += 1;
            continue;
        }
        let widgets = sidebar_widgets(cli, sidebar_id)?;
        if widgets.is_empty() {
            cli.warning(&format!("Sidebar '{sidebar_id}' is already empty."));
            continue;
        }
        for widget in widgets {
            let Some(Value::String(widget_id)) = widget.get(&key("id")) else {
                continue;
            };
            let widget_id = String::from_utf8_lossy(widget_id).into_owned();
            let Some((current, index)) = locate(cli, &widget_id)? else {
                return Err(unsupported("resetting a widget that left its sidebar"));
            };
            to_inactive(cli, &widget_id, &current, index)?;
        }
        cli.log(format!("Sidebar '{sidebar_id}' reset.").as_bytes());
        count += 1;
    }
    super::report_batch(cli, "sidebar", "reset", sidebars.len(), count, errors, None)
}
