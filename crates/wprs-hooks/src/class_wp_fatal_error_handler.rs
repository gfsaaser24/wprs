//! Port of `wp-includes/class-wp-fatal-error-handler.php` (`WP_Fatal_Error_Handler`).

use wprs_php::{Key, PhpArray, Value};

use crate::{HookContext, apply_filters};

pub const E_ERROR: i64 = 1;
pub const E_PARSE: i64 = 4;
pub const E_COMPILE_ERROR: i64 = 64;
pub const E_USER_ERROR: i64 = 256;
pub const E_RECOVERABLE_ERROR: i64 = 4096;

/// Error record returned by `error_get_last()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhpErrorInfo {
    pub error_type: i64,
    pub message: String,
    pub file: String,
    pub line: i64,
}

impl PhpErrorInfo {
    pub fn to_php_array(&self) -> Value {
        let mut a = PhpArray::new();
        a.insert(Key::String(b"type".to_vec()), Value::Int(self.error_type));
        a.insert(
            Key::String(b"message".to_vec()),
            Value::String(self.message.as_bytes().to_vec()),
        );
        a.insert(
            Key::String(b"file".to_vec()),
            Value::String(self.file.as_bytes().to_vec()),
        );
        a.insert(Key::String(b"line".to_vec()), Value::Int(self.line));
        Value::Array(a)
    }
}

/// Output captured from `display_default_error_template()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FatalErrorTemplateOutput {
    pub message: String,
    pub response_code: i64,
    pub exit: bool,
}

/// WordPress `WP_Fatal_Error_Handler` class.
#[derive(Debug, Clone, Default)]
pub struct WpFatalErrorHandler {
    pub last_error: Option<PhpErrorInfo>,
    pub sandbox_scraping: bool,
    pub maintenance_mode: bool,
    pub is_recovery_mode: bool,
    pub recovery_mode_initialized: bool,
    pub is_protected_endpoint: bool,
    pub is_multisite: bool,
}

impl WpFatalErrorHandler {
    pub fn new() -> Self {
        Self::default()
    }

    /// `WP_Fatal_Error_Handler::handle()`.
    pub fn handle<C: HookContext>(&self, ctx: &mut C) -> Option<FatalErrorTemplateOutput> {
        if self.sandbox_scraping || self.maintenance_mode {
            return None;
        }
        let error = self.detect_error(ctx)?;
        Some(self.display_error_template(ctx, &error, false))
    }

    /// `WP_Fatal_Error_Handler::detect_error()`.
    pub fn detect_error<C: HookContext>(&self, ctx: &mut C) -> Option<PhpErrorInfo> {
        let error = self.last_error.as_ref()?;
        if !self.should_handle_error(ctx, error) {
            return None;
        }
        Some(error.clone())
    }

    /// `WP_Fatal_Error_Handler::should_handle_error( $error )`.
    pub fn should_handle_error<C: HookContext>(&self, ctx: &mut C, error: &PhpErrorInfo) -> bool {
        const HANDLED: [i64; 5] = [
            E_ERROR,
            E_PARSE,
            E_USER_ERROR,
            E_COMPILE_ERROR,
            E_RECOVERABLE_ERROR,
        ];
        if HANDLED.contains(&error.error_type) {
            return true;
        }
        apply_filters(
            ctx,
            "wp_should_handle_php_error",
            Value::Bool(false),
            &[error.to_php_array()],
        )
        .to_bool()
    }

    /// `WP_Fatal_Error_Handler::display_error_template( $error, $handled )`.
    pub fn display_error_template<C: HookContext>(
        &self,
        ctx: &mut C,
        error: &PhpErrorInfo,
        handled: bool,
    ) -> FatalErrorTemplateOutput {
        self.display_default_error_template(ctx, error, handled)
    }

    /// `WP_Fatal_Error_Handler::display_default_error_template( $error, $handled )`.
    pub fn display_default_error_template<C: HookContext>(
        &self,
        ctx: &mut C,
        error: &PhpErrorInfo,
        handled: bool,
    ) -> FatalErrorTemplateOutput {
        let body = if handled && self.is_recovery_mode {
            "There has been a critical error on this website, putting it in recovery mode. Please check the Themes and Plugins screens for more details. If you just installed or updated a theme or plugin, check the relevant page for that first."
        } else if self.is_protected_endpoint && self.recovery_mode_initialized {
            if self.is_multisite {
                "There has been a critical error on this website. Please reach out to your site administrator, and inform them of this error for further assistance."
            } else {
                "There has been a critical error on this website. Please check your site admin email inbox for instructions. If you continue to have problems, please try the <a href=\"https://wordpress.org/support/forums/\">support forums</a>."
            }
        } else {
            "There has been a critical error on this website."
        };

        let raw_msg = format!(
            "<p>{body}</p><p><a href=\"https://wordpress.org/documentation/article/faq-troubleshooting/\">Learn more about troubleshooting WordPress.</a></p>"
        );
        let err_val = error.to_php_array();
        let filtered_msg = apply_filters(
            ctx,
            "wp_php_error_message",
            Value::String(raw_msg.into_bytes()),
            std::slice::from_ref(&err_val),
        );
        let message = String::from_utf8_lossy(&filtered_msg.to_string_bytes()).into_owned();

        let mut args = PhpArray::new();
        args.insert(Key::String(b"response".to_vec()), Value::Int(500));
        args.insert(Key::String(b"exit".to_vec()), Value::Bool(false));
        let filtered_args = apply_filters(ctx, "wp_php_error_args", Value::Array(args), &[err_val]);

        let (response_code, exit) = match filtered_args {
            Value::Array(a) => (
                a.get_bytes(b"response").map_or(500, Value::to_int),
                a.get_bytes(b"exit").is_some_and(Value::to_bool),
            ),
            _ => (500, false),
        };

        FatalErrorTemplateOutput {
            message,
            response_code,
            exit,
        }
    }
}
