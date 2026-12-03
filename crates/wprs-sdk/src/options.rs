//! WordPress-named option and transient helpers built on `wprs-options` (SPEC §9.1 & §9.3).

use crate::hooks::HookValue;
use wprs_options::{
    OptionError, OptionsContext, OptionsWriteContext, transients::TransientContext,
};
use wprs_php::Value;

/// Mirrors `wp-includes/option.php::get_option()`.
pub fn get_option<C: OptionsContext>(
    cx: &mut C,
    option: &str,
    default: Option<Value>,
) -> Result<Value, OptionError> {
    wprs_options::get(cx, option, default)
}

/// Typed convenience wrapper around [`get_option`]. Returns `None` if the option
/// is absent (`false`) or on error.
pub fn get_option_as<C: OptionsContext, T: HookValue>(cx: &mut C, option: &str) -> Option<T> {
    match wprs_options::get(cx, option, None) {
        Ok(Value::Bool(false)) | Err(_) => None,
        Ok(value) => Some(T::from_value(value)),
    }
}

/// Mirrors `wp-includes/option.php::add_option()`.
pub fn add_option<C: OptionsWriteContext>(
    cx: &mut C,
    option: &str,
    value: impl HookValue,
) -> Result<bool, OptionError> {
    wprs_options::add(cx, option, value.into_value(), &Value::Null)
}

/// Mirrors `wp-includes/option.php::update_option()`.
pub fn update_option<C: OptionsWriteContext>(
    cx: &mut C,
    option: &str,
    value: impl HookValue,
) -> Result<bool, OptionError> {
    wprs_options::update(cx, option, value.into_value(), &Value::Null)
}

/// Mirrors `wp-includes/option.php::delete_option()`.
pub fn delete_option<C: OptionsWriteContext>(
    cx: &mut C,
    option: &str,
) -> Result<bool, OptionError> {
    wprs_options::delete(cx, option)
}

/// Mirrors `wp-includes/option.php::get_transient()`.
pub fn get_transient<C: TransientContext>(
    cx: &mut C,
    transient: &str,
) -> Result<Value, OptionError> {
    wprs_options::transients::get(cx, transient)
}

/// Mirrors `wp-includes/option.php::set_transient()`.
pub fn set_transient<C: TransientContext>(
    cx: &mut C,
    transient: &str,
    value: impl HookValue,
    expiration_seconds: i64,
) -> Result<bool, OptionError> {
    wprs_options::transients::set(
        cx,
        transient,
        value.into_value(),
        &Value::Int(expiration_seconds),
    )
}

/// Mirrors `wp-includes/option.php::delete_transient()`.
pub fn delete_transient<C: TransientContext>(
    cx: &mut C,
    transient: &str,
) -> Result<bool, OptionError> {
    wprs_options::transients::delete(cx, transient)
}
