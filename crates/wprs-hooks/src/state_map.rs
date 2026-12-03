//! Per-request state owned by one feature module, keyed by its type.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::fmt;

/// Request state owned by one feature module, keyed by its type.
///
/// A feature that needs per-request state (a PHP static or global) declares
/// `#[derive(Debug, Default)] struct FooState` in its own module and reaches
/// it through the `features` map of the request state it belongs to
/// (`ctx.theme_state().features.get_mut::<FooState>()` in wprs-theme,
/// `ctx.render_state().features.get_mut::<FooState>()` in wprs-blocks),
/// instead of adding a field to `ThemeState` or `RenderState`: every branch
/// appending a field there conflicted with every other one. The state starts
/// at `Default` on first use, as a fresh struct field would.
#[derive(Default)]
pub struct StateMap(HashMap<TypeId, Box<dyn Any + Send>>);

impl StateMap {
    /// The state of type `T`, if a module has created it this request.
    pub fn get<T: Any>(&self) -> Option<&T> {
        self.0
            .get(&TypeId::of::<T>())
            .and_then(|state| state.downcast_ref())
    }

    /// The state of type `T`, created with `T::default()` on first use.
    pub fn get_mut<T: Any + Send + Default>(&mut self) -> &mut T {
        self.0
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Box::new(T::default()))
            .downcast_mut()
            .expect("a StateMap entry holds the type of its key")
    }
}

impl fmt::Debug for StateMap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StateMap")
            .field("len", &self.0.len())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::StateMap;

    #[derive(Debug, Default, PartialEq)]
    struct Counter(usize);

    #[derive(Debug, Default, PartialEq)]
    struct Flag(bool);

    #[test]
    fn each_type_has_its_own_default_state() {
        let mut map = StateMap::default();
        assert_eq!(map.get::<Counter>(), None);
        map.get_mut::<Counter>().0 += 2;
        map.get_mut::<Counter>().0 += 1;
        assert_eq!(map.get::<Counter>(), Some(&Counter(3)));
        assert_eq!(map.get_mut::<Flag>(), &mut Flag(false));
        assert_eq!(format!("{map:?}"), "StateMap { len: 2, .. }");
    }
}
