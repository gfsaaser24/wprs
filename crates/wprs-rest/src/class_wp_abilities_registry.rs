//! Port of `wp-includes/abilities-api/class-wp-abilities-registry.php`
//! (`WP_Abilities_Registry`).

use std::sync::{Mutex, OnceLock};

use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

/// Minimal ability record held by [`WpAbilitiesRegistry`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisteredAbility {
    pub name: String,
    pub label: String,
    pub description: String,
    pub category: String,
    pub is_public: bool,
    pub show_in_rest: bool,
}

static INSTANCE: OnceLock<Mutex<Option<WpAbilitiesRegistry>>> = OnceLock::new();

fn instance_lock() -> &'static Mutex<Option<WpAbilitiesRegistry>> {
    INSTANCE.get_or_init(|| Mutex::new(None))
}

/// WordPress `WP_Abilities_Registry` class.
#[derive(Debug, Clone, Default)]
pub struct WpAbilitiesRegistry {
    registered_abilities: Vec<(String, RegisteredAbility)>,
}

impl WpAbilitiesRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// `WP_Abilities_Registry::register( string $name, array $args )`.
    pub fn register<C: HookContext>(
        &mut self,
        ctx: &mut C,
        name: &str,
        args: PhpArray,
        known_categories: &[&str],
    ) -> Option<RegisteredAbility> {
        if !is_valid_ability_name(name) {
            return None;
        }
        if self.is_registered(name) {
            return None;
        }

        let filtered = apply_filters(
            ctx,
            "wp_register_ability_args",
            Value::Array(args),
            &[Value::String(name.as_bytes().to_vec())],
        );
        let Value::Array(arr) = filtered else {
            return None;
        };

        let label = str_field(&arr, b"label").filter(|s| !s.is_empty())?;
        let description = str_field(&arr, b"description").filter(|s| !s.is_empty())?;
        let category = str_field(&arr, b"category").filter(|s| !s.is_empty())?;
        if !known_categories.contains(&category.as_str()) {
            return None;
        }
        // execute_callback & permission_callback must be present
        arr.get_bytes(b"execute_callback")?;
        arr.get_bytes(b"permission_callback")?;

        let (is_public, show_in_rest) = match arr.get_bytes(b"meta") {
            Some(Value::Array(meta)) => {
                let p = meta.get_bytes(b"public").is_some_and(Value::to_bool);
                let r = meta.get_bytes(b"show_in_rest").map_or(p, Value::to_bool);
                (p, r)
            }
            _ => (false, false),
        };

        let ability = RegisteredAbility {
            name: name.to_string(),
            label,
            description,
            category,
            is_public,
            show_in_rest,
        };
        self.registered_abilities
            .push((name.to_string(), ability.clone()));
        Some(ability)
    }

    /// `WP_Abilities_Registry::unregister( string $name )`.
    pub fn unregister(&mut self, name: &str) -> Option<RegisteredAbility> {
        let pos = self
            .registered_abilities
            .iter()
            .position(|(n, _)| n == name)?;
        Some(self.registered_abilities.remove(pos).1)
    }

    /// `WP_Abilities_Registry::get_all_registered()`.
    pub fn get_all_registered(&self) -> &[(String, RegisteredAbility)] {
        &self.registered_abilities
    }

    /// `WP_Abilities_Registry::is_registered( string $name )`.
    pub fn is_registered(&self, name: &str) -> bool {
        self.registered_abilities.iter().any(|(n, _)| n == name)
    }

    /// `WP_Abilities_Registry::get_registered( string $name )`.
    pub fn get_registered(&self, name: &str) -> Option<&RegisteredAbility> {
        self.registered_abilities
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, a)| a)
    }

    /// `WP_Abilities_Registry::get_registered( string $name )` with `doing_it_wrong_run`.
    pub fn get_registered_notifying<C: HookContext>(
        &self,
        ctx: &mut C,
        name: &str,
    ) -> Option<&RegisteredAbility> {
        let found = self.get_registered(name);
        if found.is_none() {
            let msg = format!("Ability \"{name}\" not found.");
            do_action(
                ctx,
                "doing_it_wrong_run",
                &[
                    Value::String(b"WP_Abilities_Registry::get_registered".to_vec()),
                    Value::String(msg.into_bytes()),
                    Value::String(b"6.9.0".to_vec()),
                ],
            );
        }
        found
    }

    /// `WP_Abilities_Registry::get_instance()`.
    pub fn get_instance<C: HookContext>(ctx: &mut C, did_init: bool) -> Option<Self> {
        if !did_init {
            return None;
        }
        let mut guard = instance_lock().lock().unwrap();
        let newly_created = guard.is_none();
        if newly_created {
            *guard = Some(Self::new());
        }
        let cloned = guard.clone();
        drop(guard);
        if newly_created {
            do_action(ctx, "wp_abilities_api_init", &[Value::Null]);
        }
        cloned
    }

    /// `WP_Abilities_Registry::__wakeup()`.
    pub fn wakeup(&self) -> Result<(), String> {
        Err("WP_Abilities_Registry should never be unserialized.".to_string())
    }

    /// `WP_Abilities_Registry::__sleep()`.
    pub fn sleep(&self) -> Result<Vec<String>, String> {
        Err("WP_Abilities_Registry should never be serialized.".to_string())
    }
}

fn str_field(arr: &PhpArray, key: &[u8]) -> Option<String> {
    match arr.get(&Key::from_bytes(key.to_vec())) {
        Some(Value::String(b)) => Some(String::from_utf8_lossy(b).into_owned()),
        _ => None,
    }
}

fn is_valid_ability_name(name: &str) -> bool {
    let mut parts = name.split('/');
    let Some(ns) = parts.next() else {
        return false;
    };
    let Some(slug) = parts.next() else {
        return false;
    };
    if parts.next().is_some() || ns.is_empty() || slug.is_empty() {
        return false;
    }
    let valid_part = |p: &str| {
        p.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    valid_part(ns) && valid_part(slug)
}
