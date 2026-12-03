use crate::*;

impl wprs_hooks::HookContext for Ctx {
    fn hooks(&mut self) -> &mut wprs_hooks::Hooks<Self> {
        &mut self.hooks
    }
}
