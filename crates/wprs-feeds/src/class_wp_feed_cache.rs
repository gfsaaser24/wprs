//! Port of `wp-includes/class-wp-feed-cache.php` (`WP_Feed_Cache`) and
//! `wp-includes/class-wp-feed-cache-transient.php` (`WP_Feed_Cache_Transient`).

use wprs_hooks::{HookContext, apply_filters};
use wprs_options::{OptionError, site_transients, transients::TransientContext};
use wprs_php::Value;

/// WordPress `WP_Feed_Cache` factory class.
#[derive(Debug, Clone, Default)]
pub struct WpFeedCache;

impl WpFeedCache {
    /// `WP_Feed_Cache::create( $location, $filename, $extension )`.
    pub fn create<C: HookContext>(
        &self,
        ctx: &mut C,
        location: &str,
        filename: &str,
        extension: &str,
    ) -> WpFeedCacheTransient {
        WpFeedCacheTransient::new(ctx, location, filename, extension)
    }
}

/// WordPress `WP_Feed_Cache_Transient` class.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WpFeedCacheTransient {
    pub name: String,
    pub mod_name: String,
    pub lifetime: i64,
}

impl WpFeedCacheTransient {
    pub const DEFAULT_LIFETIME: i64 = 43_200;

    /// `WP_Feed_Cache_Transient::__construct( $location, $name, $type )`.
    pub fn new<C: HookContext>(ctx: &mut C, _location: &str, name: &str, _kind: &str) -> Self {
        let filtered = apply_filters(
            ctx,
            "wp_feed_cache_transient_lifetime",
            Value::Int(Self::DEFAULT_LIFETIME),
            &[Value::String(name.as_bytes().to_vec())],
        );
        Self {
            name: format!("feed_{name}"),
            mod_name: format!("feed_mod_{name}"),
            lifetime: filtered.to_int(),
        }
    }

    /// `WP_Feed_Cache_Transient::save( $data )`.
    pub fn save<C: TransientContext>(&self, ctx: &mut C, data: Value) -> Result<bool, OptionError> {
        let now = ctx.unix_time()?;
        let exp = Value::Int(self.lifetime);
        site_transients::set(ctx, &self.name, data, &exp)?;
        site_transients::set(ctx, &self.mod_name, Value::Int(now), &exp)?;
        Ok(true)
    }

    /// `WP_Feed_Cache_Transient::load()`.
    pub fn load<C: TransientContext>(&self, ctx: &mut C) -> Result<Value, OptionError> {
        site_transients::get(ctx, &self.name)
    }

    /// `WP_Feed_Cache_Transient::mtime()`.
    pub fn mtime<C: TransientContext>(&self, ctx: &mut C) -> Result<Value, OptionError> {
        site_transients::get(ctx, &self.mod_name)
    }

    /// `WP_Feed_Cache_Transient::touch()`.
    pub fn touch<C: TransientContext>(&self, ctx: &mut C) -> Result<bool, OptionError> {
        let now = ctx.unix_time()?;
        site_transients::set(
            ctx,
            &self.mod_name,
            Value::Int(now),
            &Value::Int(self.lifetime),
        )
    }

    /// `WP_Feed_Cache_Transient::unlink()`.
    pub fn unlink<C: TransientContext>(&self, ctx: &mut C) -> Result<bool, OptionError> {
        let _ = site_transients::delete(ctx, &self.name)?;
        let _ = site_transients::delete(ctx, &self.mod_name)?;
        Ok(true)
    }
}
