use crate::*;

impl wprs_model::user::UserContext for Ctx {
    fn blog_prefix(&self) -> String {
        self.database.prefix().to_string()
    }
}
