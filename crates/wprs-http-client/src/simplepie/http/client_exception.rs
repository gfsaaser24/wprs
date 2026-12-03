//! `SimplePie\HTTP\ClientException` from `wp-includes/SimplePie/src/HTTP/ClientException.php`.

use super::super::exception::Exception;
use crate::requests::Thrown;

/// The exception class used for a failed SimplePie HTTP operation.
pub struct ClientException(Exception);

impl ClientException {
    pub const CLASS: &'static str = "SimplePie\\HTTP\\ClientException";

    pub fn new(message: impl Into<String>) -> Self {
        Self(Exception::with_class(Self::CLASS, message))
    }
}

impl From<ClientException> for Thrown {
    fn from(error: ClientException) -> Self {
        error.0.into()
    }
}
