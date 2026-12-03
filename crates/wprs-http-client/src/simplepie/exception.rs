//! `SimplePie\Exception` from `wp-includes/SimplePie/src/Exception.php`.

use crate::requests::Thrown;

/// SimplePie's native exception subclass adds a class identity.
pub struct Exception(Thrown);

impl Exception {
    pub const CLASS: &'static str = "SimplePie\\Exception";

    pub fn new(message: impl Into<String>) -> Self {
        Self::with_class(Self::CLASS, message)
    }

    pub(super) fn with_class(class: &'static str, message: impl Into<String>) -> Self {
        Self(Thrown {
            class,
            message: message.into(),
        })
    }
}

impl From<Exception> for Thrown {
    fn from(error: Exception) -> Self {
        error.0
    }
}
