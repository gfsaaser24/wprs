//! Port of remaining `WP_Ability` methods (`wp-includes/abilities-api/class-wp-ability.php`):
//! `__sleep`, `__wakeup`, `invoke_callback`.

use serde_json::Value as Json;

/// Error returned when `WP_Ability::invoke_callback` catches an exception.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbilityCallbackError {
    pub code: String,
    pub message: String,
}

/// Rust port of the remaining `WP_Ability` methods.
#[derive(Debug, Clone)]
pub struct WpAbilityCompat {
    pub name: String,
    pub has_input_schema: bool,
}

impl WpAbilityCompat {
    pub fn new(name: impl Into<String>, has_input_schema: bool) -> Self {
        Self {
            name: name.into(),
            has_input_schema,
        }
    }

    /// `WP_Ability::__sleep()`: always throws `LogicException`.
    pub fn sleep(&self) -> Result<(), String> {
        Err("WP_Ability should never be serialized.".to_string())
    }

    /// `WP_Ability::__wakeup()`: always throws `LogicException`.
    pub fn wakeup(&self) -> Result<(), String> {
        Err("WP_Ability should never be unserialized.".to_string())
    }

    /// `WP_Ability::invoke_callback( callable $callback, $input = null )`
    ///
    /// Passes `Some(input)` only when `input_schema` is non-empty; catches
    /// errors into `ability_callback_exception`.
    pub fn invoke_callback<F>(&self, callback: F, input: Json) -> Result<Json, AbilityCallbackError>
    where
        F: FnOnce(Option<Json>) -> Result<Json, String>,
    {
        let arg = if self.has_input_schema {
            Some(input)
        } else {
            None
        };
        callback(arg).map_err(|exc_msg| {
            let escaped = exc_msg
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;");
            AbilityCallbackError {
                code: "ability_callback_exception".to_string(),
                message: format!(
                    "Ability \"{}\" callback threw an exception: {escaped}",
                    self.name
                ),
            }
        })
    }
}
