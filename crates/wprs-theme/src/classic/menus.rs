//! nav-menu.php's location registry: register_nav_menus(),
//! get_registered_nav_menus(), get_nav_menu_locations() and has_nav_menu().
//! wp_nav_menu() is in nav_menu.rs.
use super::take_hook_error;
use crate::{ThemeContext, ThemeError};
use wprs_hooks::apply_filters;
use wprs_php::{Key, PhpArray, Value};

/// register_nav_menus( $locations ): (location, description) pairs.
pub fn register_nav_menus<C: ThemeContext>(
    ctx: &mut C,
    locations: &[(&str, &str)],
) -> Result<(), ThemeError> {
    super::supports::add_theme_support(ctx, "menus", Vec::new())?;
    let registered = &mut ctx.theme_state().classic.nav_menus;
    for (location, description) in locations {
        // array_merge(): string keys overwrite in place.
        match registered.iter_mut().find(|(known, _)| known == location) {
            Some(entry) => entry.1 = (*description).to_owned(),
            None => registered.push(((*location).to_owned(), (*description).to_owned())),
        }
    }
    Ok(())
}

/// get_nav_menu_locations().
pub fn get_nav_menu_locations<C: ThemeContext>(ctx: &mut C) -> Result<PhpArray, ThemeError> {
    match super::mods::get_theme_mod(ctx, "nav_menu_locations", Value::Bool(false))? {
        Value::Array(locations) => Ok(locations),
        _ => Ok(PhpArray::new()),
    }
}

/// has_nav_menu( $location ).
pub fn has_nav_menu<C: ThemeContext>(ctx: &mut C, location: &str) -> Result<bool, ThemeError> {
    let registered = ctx
        .theme_state()
        .classic
        .nav_menus
        .iter()
        .any(|(known, _)| known == location);
    let mut has = false;
    if registered {
        let locations = get_nav_menu_locations(ctx)?;
        has = locations
            .get(&Key::from_bytes(location.as_bytes().to_vec()))
            .is_some_and(Value::to_bool);
    }
    let filtered = apply_filters(
        ctx,
        "has_nav_menu",
        Value::Bool(has),
        &[Value::String(location.as_bytes().to_vec())],
    );
    take_hook_error(ctx)?;
    Ok(filtered.to_bool())
}
