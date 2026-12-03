//! Port of `wp-includes/class-wp-exception.php` (`WP_Exception`).

use std::fmt;

/// WordPress base `WP_Exception` class.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WpException {
    message: String,
    code: i64,
}

impl WpException {
    pub fn new(message: impl Into<String>, code: i64) -> Self {
        Self {
            message: message.into(),
            code,
        }
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn code(&self) -> i64 {
        self.code
    }
}

impl fmt::Display for WpException {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for WpException {}
