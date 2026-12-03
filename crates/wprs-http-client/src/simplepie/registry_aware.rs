//! Registry injection from `wp-includes/SimplePie/src/RegistryAware.php`.

use super::registry::Registry;

/// A SimplePie object that receives the class registry after construction.
pub trait RegistryAware {
    fn set_registry(&mut self, registry: &Registry);
}
