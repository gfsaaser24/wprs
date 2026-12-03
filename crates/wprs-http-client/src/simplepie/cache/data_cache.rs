//! `SimplePie\Cache\DataCache` from `wp-includes/SimplePie/src/Cache/DataCache.php`.

use crate::requests::Thrown;
use wprs_php::{PhpArray, Value};

/// A keyed cache with an optional lifetime in seconds.
pub trait DataCache {
    fn get_data(&self, key: &[u8], default: Value) -> Result<Value, Thrown>;
    fn set_data(&mut self, key: &[u8], value: PhpArray, ttl: Option<i64>) -> Result<bool, Thrown>;
    fn delete_data(&mut self, key: &[u8]) -> Result<bool, Thrown>;
}
