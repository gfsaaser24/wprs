//! Port of `WP_Hook` ArrayAccess, Iterator, and `build_preinitialized_hooks`
//! (`wp-includes/class-wp-hook.php`).

use std::collections::BTreeMap;

/// A callback descriptor inside `WP_Hook::$callbacks[$priority]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookEntry {
    pub function: String,
    pub accepted_args: i64,
}

/// Rust model of `WP_Hook`'s `ArrayAccess` + `Iterator` + `build_preinitialized_hooks`.
#[derive(Debug, Clone, Default)]
pub struct WpHookCompat {
    pub callbacks: BTreeMap<i64, Vec<HookEntry>>,
    pub priorities: Vec<i64>,
    cursor: usize,
}

impl WpHookCompat {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_filter(&mut self, function: impl Into<String>, priority: i64, accepted_args: i64) {
        self.callbacks.entry(priority).or_default().push(HookEntry {
            function: function.into(),
            accepted_args,
        });
        self.priorities = self.callbacks.keys().copied().collect();
    }

    /// `WP_Hook::build_preinitialized_hooks( $filters )`
    pub fn build_preinitialized_hooks(
        filters: BTreeMap<String, BTreeMap<i64, Vec<HookEntry>>>,
    ) -> BTreeMap<String, WpHookCompat> {
        let mut normalized = BTreeMap::new();
        for (hook_name, groups) in filters {
            let mut hook = WpHookCompat::new();
            for (priority, cbs) in groups {
                for cb in cbs {
                    hook.add_filter(cb.function, priority, cb.accepted_args);
                }
            }
            normalized.insert(hook_name, hook);
        }
        normalized
    }

    /// `WP_Hook::offsetExists( $offset )`
    pub fn offset_exists(&self, offset: i64) -> bool {
        self.callbacks.contains_key(&offset)
    }

    /// `WP_Hook::offsetGet( $offset )`
    pub fn offset_get(&self, offset: i64) -> Option<&[HookEntry]> {
        self.callbacks.get(&offset).map(Vec::as_slice)
    }

    /// `WP_Hook::offsetSet( $offset, $value )`
    pub fn offset_set(&mut self, offset: Option<i64>, value: Vec<HookEntry>) {
        let key = offset.unwrap_or_else(|| self.callbacks.keys().next_back().map_or(0, |k| k + 1));
        self.callbacks.insert(key, value);
        self.priorities = self.callbacks.keys().copied().collect();
    }

    /// `WP_Hook::offsetUnset( $offset )`
    pub fn offset_unset(&mut self, offset: i64) {
        self.callbacks.remove(&offset);
        self.priorities = self.callbacks.keys().copied().collect();
    }

    /// `WP_Hook::rewind()`
    pub fn rewind(&mut self) {
        self.cursor = 0;
    }

    /// `WP_Hook::valid()`
    pub fn valid(&self) -> bool {
        self.cursor < self.priorities.len()
    }

    /// `WP_Hook::key()`
    pub fn key(&self) -> Option<i64> {
        self.priorities.get(self.cursor).copied()
    }

    /// `WP_Hook::current()`
    pub fn current(&self) -> Option<&[HookEntry]> {
        let k = self.key()?;
        self.callbacks.get(&k).map(Vec::as_slice)
    }

    /// `WP_Hook::next()`
    pub fn next_item(&mut self) -> Option<&[HookEntry]> {
        self.cursor += 1;
        self.current()
    }
}
