//! Port of `wp-includes/class-wp-filter-sentinel.php` (`WP_Filter_Sentinel`).

use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_SENTINEL_ID: AtomicU64 = AtomicU64::new(1);

/// Marker object used as a filter's default value when any user value must
/// remain distinguishable from the "no filter modified this" case.
///
/// Each newly constructed instance has a unique identity, matching PHP `===`
/// object identity semantics on `WP_Filter_Sentinel`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WpFilterSentinel {
    id: u64,
}

impl WpFilterSentinel {
    pub fn new() -> Self {
        Self {
            id: NEXT_SENTINEL_ID.fetch_add(1, Ordering::Relaxed),
        }
    }

    pub fn is_same(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Default for WpFilterSentinel {
    fn default() -> Self {
        Self::new()
    }
}
