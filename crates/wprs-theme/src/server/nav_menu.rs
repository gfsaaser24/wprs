//! Ports of the nav menu location functions of `wp-includes/nav-menu.php`: `register_nav_menus`,
//! `register_nav_menu`, `unregister_nav_menu`, `has_nav_menu`, `get_nav_menu_locations`,
//! `wp_map_nav_menu_locations`, `_is_valid_nav_menu_item`, `_wp_menus_changed`.
//!
//! `$_wp_registered_nav_menus` and the `menus` theme support live in [`NavMenuRegistry`]; theme
//! mods and options are passed in.

use wprs_blocks::registries::DoingItWrong;
use wprs_formatting::query_arg::php_array_merge;
use wprs_hooks::{HookContext, apply_filters};
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn php_empty(v: &Value) -> bool {
    match v {
        Value::Array(a) => a.is_empty(),
        other => !other.to_bool(),
    }
}

#[derive(Debug, Default, Clone)]
pub struct NavMenuRegistry {
    /// `$_wp_registered_nav_menus`; `None` is unset.
    pub registered: Option<PhpArray>,
    /// `current_theme_supports( 'menus' )`
    pub menus_support: bool,
}

impl NavMenuRegistry {
    /// `register_nav_menus( $locations = array() )`
    pub fn register_nav_menus(&mut self, locations: &PhpArray, notices: &mut Vec<DoingItWrong>) {
        self.menus_support = true;
        if locations.iter().any(|(k, _)| matches!(k, Key::Int(_))) {
            notices.push(DoingItWrong {
                function: "register_nav_menus".into(),
                message: "Nav menu locations must be strings.".into(),
                version: "5.3.0".into(),
            });
        }
        let current = self.registered.clone().unwrap_or_default();
        self.registered = Some(php_array_merge(&current, locations));
    }

    /// `register_nav_menu( $location, $description )`
    pub fn register_nav_menu(
        &mut self,
        location: &Key,
        description: &Value,
        notices: &mut Vec<DoingItWrong>,
    ) {
        let mut locations = PhpArray::new();
        locations.insert(location.clone(), description.clone());
        self.register_nav_menus(&locations, notices);
    }

    /// `unregister_nav_menu( $location )`
    pub fn unregister_nav_menu(&mut self, location: &Key) -> bool {
        let Some(registered) = &mut self.registered else {
            return false;
        };
        if registered.get(location).is_some_and(|v| *v != Value::Null) {
            registered.remove(location);
            if registered.is_empty() {
                self.menus_support = false;
            }
            return true;
        }
        false
    }

    /// `get_registered_nav_menus()`
    pub fn get_registered_nav_menus(&self) -> PhpArray {
        self.registered.clone().unwrap_or_default()
    }

    /// `has_nav_menu( $location )` over the `nav_menu_locations` theme mod.
    pub fn has_nav_menu<C: HookContext>(
        &self,
        ctx: &mut C,
        location: &Key,
        theme_mod: &Value,
    ) -> Value {
        let mut has = false;
        if self
            .get_registered_nav_menus()
            .get(location)
            .is_some_and(|v| *v != Value::Null)
        {
            let locations = get_nav_menu_locations(theme_mod);
            has = locations.get(location).is_some_and(|v| !php_empty(v));
        }
        let loc_value = match location {
            Key::Int(i) => Value::Int(*i),
            Key::String(b) => Value::String(b.clone()),
        };
        apply_filters(ctx, "has_nav_menu", Value::Bool(has), &[loc_value])
    }

    /// `wp_map_nav_menu_locations( $new_nav_menu_locations, $old_nav_menu_locations )`
    pub fn wp_map_nav_menu_locations(
        &self,
        new_locations: &PhpArray,
        old_locations: &PhpArray,
    ) -> PhpArray {
        let registered = self.get_registered_nav_menus();
        // array_intersect_key( $new, $registered )
        let mut new = PhpArray::new();
        for (k, v) in new_locations.iter() {
            if registered.get(k).is_some() {
                new.insert(k.clone(), v.clone());
            }
        }
        if old_locations.is_empty() {
            return new;
        }
        let mut old = old_locations.clone();
        if old.iter().count() == 1 && registered.iter().count() == 1 {
            let (first_key, _) = registered.iter().next().expect("one registered");
            let (_, last) = old.iter().last().expect("one old");
            new.insert(first_key.clone(), last.clone());
            return new;
        }
        let old_keys: Vec<Key> = old.iter().map(|(k, _)| k.clone()).collect();
        for (location, _) in registered.iter() {
            if old_keys.contains(location) {
                new.insert(
                    location.clone(),
                    old_locations.get(location).cloned().unwrap_or(Value::Null),
                );
                old.remove(location);
            }
        }
        if old.is_empty() {
            return new;
        }
        let groups: [&[&str]; 3] = [
            &["primary", "menu-1", "main", "header", "navigation", "top"],
            &["secondary", "menu-2", "footer", "subsidiary", "bottom"],
            &["social"],
        ];
        let stripos = |hay: &[u8], needle: &[u8]| -> bool {
            let h = hay.to_ascii_lowercase();
            let n = needle.to_ascii_lowercase();
            n.is_empty() || h.windows(n.len()).any(|w| w == n.as_slice())
        };
        // `$slug` is one variable shared by the outer and the inner loops.
        let mut slug: &str;
        for group in groups {
            for outer in group {
                slug = outer;
                'registered: for (new_location, _) in registered.iter() {
                    match new_location {
                        Key::String(name) => {
                            if !stripos(name, slug.as_bytes()) && !stripos(slug.as_bytes(), name) {
                                continue;
                            }
                        }
                        Key::Int(_) => continue,
                    }
                    let snapshot: Vec<(Key, Value)> =
                        old.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                    for (location, _) in snapshot {
                        for inner in group {
                            slug = inner;
                            match &location {
                                Key::String(name) => {
                                    if !stripos(name, slug.as_bytes())
                                        && !stripos(slug.as_bytes(), name)
                                    {
                                        continue;
                                    }
                                }
                                Key::Int(_) => continue,
                            }
                            if old.get(&location).is_some_and(|v| !php_empty(v)) {
                                let moved = old.get(&location).cloned().unwrap_or(Value::Null);
                                new.insert(new_location.clone(), moved);
                                old.remove(&location);
                                continue 'registered;
                            }
                        }
                    }
                }
            }
        }
        new
    }
}

/// `get_nav_menu_locations()` over the `nav_menu_locations` theme mod.
pub fn get_nav_menu_locations(theme_mod: &Value) -> PhpArray {
    match theme_mod {
        Value::Array(a) => a.clone(),
        _ => PhpArray::new(),
    }
}

/// `_is_valid_nav_menu_item( $item )`
pub fn is_valid_nav_menu_item(item: &Value) -> bool {
    let invalid = match item {
        Value::Array(a) => a.get(&key("_invalid")).cloned(),
        Value::Object { properties, .. } => properties.get(&key("_invalid")).cloned(),
        _ => None,
    };
    invalid.is_none_or(|v| php_empty(&v))
}

/// `_wp_menus_changed()`: the `nav_menu_locations` theme mod it stores.
pub fn wp_menus_changed(
    registry: &NavMenuRegistry,
    theme_mod: &Value,
    switch_locations: &Value,
) -> PhpArray {
    let old = match switch_locations {
        Value::Array(a) => a.clone(),
        _ => PhpArray::new(),
    };
    registry.wp_map_nav_menu_locations(&get_nav_menu_locations(theme_mod), &old)
}
