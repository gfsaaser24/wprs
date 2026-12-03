//! Port of `wp-includes/class-wp-paused-extensions-storage.php`
//! (`WP_Paused_Extensions_Storage`).

use crate::{OptionError, OptionsWriteContext, delete, get, update};
use wprs_php::{Key, PhpArray, Value};

/// WordPress `WP_Paused_Extensions_Storage` class.
#[derive(Debug, Clone)]
pub struct WpPausedExtensionsStorage {
    extension_type: String,
    recovery_active: bool,
    session_id: String,
}

impl WpPausedExtensionsStorage {
    /// `WP_Paused_Extensions_Storage::__construct( $extension_type )`.
    pub fn new(extension_type: impl Into<String>) -> Self {
        Self {
            extension_type: extension_type.into(),
            recovery_active: false,
            session_id: String::new(),
        }
    }

    /// Configures the recovery mode session context used by `get_option_name()`.
    pub fn with_recovery_session(mut self, active: bool, session_id: impl Into<String>) -> Self {
        self.recovery_active = active;
        self.session_id = session_id.into();
        self
    }

    /// `WP_Paused_Extensions_Storage::is_api_loaded()`.
    pub fn is_api_loaded(&self) -> bool {
        true
    }

    /// `WP_Paused_Extensions_Storage::get_option_name()`.
    pub fn get_option_name(&self) -> String {
        if !self.recovery_active || self.session_id.is_empty() {
            return String::new();
        }
        format!("{}_paused_extensions", self.session_id)
    }

    /// `WP_Paused_Extensions_Storage::set( $extension, $error )`.
    pub fn set<C: OptionsWriteContext>(
        &self,
        ctx: &mut C,
        extension: &str,
        error: Value,
    ) -> Result<bool, OptionError> {
        if !self.is_api_loaded() {
            return Ok(false);
        }
        let option_name = self.get_option_name();
        if option_name.is_empty() {
            return Ok(false);
        }
        let mut paused = read_array(ctx, &option_name)?;
        let mut bucket = match paused.get_bytes(self.extension_type.as_bytes()) {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };
        if bucket.get_bytes(extension.as_bytes()) == Some(&error) {
            return Ok(true);
        }
        bucket.insert(Key::from_bytes(extension.as_bytes().to_vec()), error);
        paused.insert(
            Key::from_bytes(self.extension_type.as_bytes().to_vec()),
            Value::Array(bucket),
        );
        update(ctx, &option_name, Value::Array(paused), &Value::Bool(false))
    }

    /// `WP_Paused_Extensions_Storage::delete( $extension )`.
    pub fn delete<C: OptionsWriteContext>(
        &self,
        ctx: &mut C,
        extension: &str,
    ) -> Result<bool, OptionError> {
        if !self.is_api_loaded() {
            return Ok(false);
        }
        let option_name = self.get_option_name();
        if option_name.is_empty() {
            return Ok(false);
        }
        let mut paused = read_array(ctx, &option_name)?;
        let Some(Value::Array(existing)) = paused.get_bytes(self.extension_type.as_bytes()) else {
            return Ok(true);
        };
        if existing.get_bytes(extension.as_bytes()).is_none() {
            return Ok(true);
        }
        let mut bucket = existing.clone();
        bucket.remove(&Key::from_bytes(extension.as_bytes().to_vec()));
        if bucket.is_empty() {
            paused.remove(&Key::from_bytes(self.extension_type.as_bytes().to_vec()));
        } else {
            paused.insert(
                Key::from_bytes(self.extension_type.as_bytes().to_vec()),
                Value::Array(bucket),
            );
        }
        if paused.is_empty() {
            return delete(ctx, &option_name);
        }
        update(ctx, &option_name, Value::Array(paused), &Value::Bool(false))
    }

    /// `WP_Paused_Extensions_Storage::get( $extension )`.
    pub fn get<C: OptionsWriteContext>(
        &self,
        ctx: &mut C,
        extension: &str,
    ) -> Result<Option<Value>, OptionError> {
        if !self.is_api_loaded() {
            return Ok(None);
        }
        let all = self.get_all(ctx)?;
        Ok(all.get_bytes(extension.as_bytes()).cloned())
    }

    /// `WP_Paused_Extensions_Storage::get_all()`.
    pub fn get_all<C: OptionsWriteContext>(&self, ctx: &mut C) -> Result<PhpArray, OptionError> {
        if !self.is_api_loaded() {
            return Ok(PhpArray::new());
        }
        let option_name = self.get_option_name();
        if option_name.is_empty() {
            return Ok(PhpArray::new());
        }
        let paused = read_array(ctx, &option_name)?;
        match paused.get_bytes(self.extension_type.as_bytes()) {
            Some(Value::Array(a)) => Ok(a.clone()),
            _ => Ok(PhpArray::new()),
        }
    }

    /// `WP_Paused_Extensions_Storage::delete_all()`.
    pub fn delete_all<C: OptionsWriteContext>(&self, ctx: &mut C) -> Result<bool, OptionError> {
        if !self.is_api_loaded() {
            return Ok(false);
        }
        let option_name = self.get_option_name();
        if option_name.is_empty() {
            return Ok(false);
        }
        let mut paused = read_array(ctx, &option_name)?;
        paused.remove(&Key::from_bytes(self.extension_type.as_bytes().to_vec()));
        if paused.is_empty() {
            return delete(ctx, &option_name);
        }
        update(ctx, &option_name, Value::Array(paused), &Value::Bool(false))
    }
}

fn read_array<C: OptionsWriteContext>(ctx: &mut C, name: &str) -> Result<PhpArray, OptionError> {
    match get(ctx, name, Some(Value::Array(PhpArray::new())))? {
        Value::Array(a) => Ok(a),
        _ => Ok(PhpArray::new()),
    }
}
