//! `SimplePie\Cache\NameFilter` from `wp-includes/SimplePie/src/Cache/NameFilter.php`.

use crate::requests::Thrown;

/// Converts a feed URL or other identifier to a key for a cache backend.
pub trait NameFilter {
    fn filter(&self, name: &[u8]) -> Result<Vec<u8>, Thrown>;
}
