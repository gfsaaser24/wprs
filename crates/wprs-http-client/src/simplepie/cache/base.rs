//! Legacy cache contract from `wp-includes/SimplePie/src/Cache/Base.php`.

use wprs_php::Value;

pub const TYPE_FEED: &[u8] = b"spc";
pub const TYPE_IMAGE: &[u8] = b"spi";

/// `SimplePie\Cache\Base`, implemented by the legacy file cache.
pub trait Base {
    fn new(location: Vec<u8>, name: Vec<u8>, cache_type: Value) -> Self
    where
        Self: Sized;

    fn save(&self, data: &Value) -> bool;
    fn load(&self) -> Value;
    fn mtime(&self) -> Value;
    fn touch(&self) -> bool;
    fn unlink(&self) -> bool;
}
