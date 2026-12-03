use crate::*;

impl wprs_admin::install::InstallContext for Ctx {
    fn insert_initial_options(
        &mut self,
        rows: &[wprs_admin::install::InitialOption],
    ) -> Result<(), wprs_options::OptionError> {
        self.database
            .insert_initial_options(&mut self.connection, rows)
            .map_err(|_| wprs_options::OptionError::Database)
    }
    fn delete_obsolete_rss_options(&mut self) -> Result<(), wprs_options::OptionError> {
        self.database
            .delete_obsolete_rss_options(&mut self.connection)
            .map_err(|_| wprs_options::OptionError::Database)
    }
}

impl wprs_admin::upgrade_helpers::UpgradeDbContext for Ctx {
    fn upgrade_query_rows(
        &mut self,
        sql: &str,
    ) -> Result<Vec<wprs_admin::upgrade_helpers::UpgradeRow>, wprs_model::ModelError> {
        self.database
            .query_rows(&mut self.connection, sql)
            .map_err(|_| wprs_model::ModelError::Database)
    }

    fn upgrade_execute(&mut self, sql: &str) -> Result<u64, wprs_model::ModelError> {
        self.database
            .execute(&mut self.connection, sql)
            .map_err(|_| wprs_model::ModelError::Database)
    }

    fn upgrade_table(&self, name: &str) -> Result<String, wprs_model::ModelError> {
        self.database
            .table(name)
            .map_err(|_| wprs_model::ModelError::Database)
    }

    fn upgrade_constant_str(&self, name: &str) -> Option<String> {
        self.wp_constants.get(name).and_then(|v| match v {
            crate::config::Constant::String(s) => Some(s.clone()),
            crate::config::Constant::Bool(true) => Some("true".to_owned()),
            crate::config::Constant::Bool(false) => Some("false".to_owned()),
            _ => None,
        })
    }

    fn upgrade_constant_defined(&self, name: &str) -> bool {
        self.wp_constants.contains_key(name)
    }

    fn upgrade_prefix(&self) -> &str {
        self.database.prefix()
    }

    fn upgrade_charset_collate(&self) -> String {
        let charset = self.database.charset();
        let collate = self.database.collate();
        let mut out = String::new();
        if !charset.is_empty() {
            out.push_str("DEFAULT CHARACTER SET ");
            out.push_str(charset);
        }
        if !collate.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str("COLLATE ");
            out.push_str(collate);
        }
        out
    }

    fn upgrade_current_user_can(&mut self, cap: &str) -> bool {
        wprs_auth::capabilities::current_user_can(self, cap.as_bytes(), &[]).unwrap_or(false)
    }

    fn upgrade_theme_info(&mut self, slug: &str) -> Option<(String, String, String, bool)> {
        let theme = crate::wp_theme::wp_get_theme(self, slug.as_bytes()).ok()?;
        let exists = theme.exists();
        let name = theme
            .get(self, "Name")
            .ok()
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        let stylesheet = String::from_utf8_lossy(theme.get_stylesheet()).into_owned();
        let template = String::from_utf8_lossy(theme.get_template()).into_owned();
        Some((name, stylesheet, template, exists))
    }
}
