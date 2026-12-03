//! The admin screens this port routes ($pagenow), one table per owning
//! module. A module that serves a screen lists it in its own `SCREENS`;
//! only a new module adds a line to `TABLES`.
use super::Result;
use crate::Ctx;
use wprs_feeds::Response;

/// Serves a screen: `(ctx, pagenow, query)`.
pub(crate) type Handler = fn(&mut Ctx, &'static str, &str) -> Result<Response>;

/// One wp-admin screen file.
pub(crate) struct Screen {
    /// The file under wp-admin/, which is $pagenow.
    pub file: &'static str,
    /// Whether POST requests reach admin.php's bootstrap; other non-GET
    /// requests, and POST to screens without it, are not routed.
    pub post: bool,
    pub handler: Handler,
}

impl Screen {
    pub(crate) const fn get(file: &'static str, handler: Handler) -> Self {
        Self {
            file,
            post: false,
            handler,
        }
    }

    pub(crate) const fn get_post(file: &'static str, handler: Handler) -> Self {
        Self {
            file,
            post: true,
            handler,
        }
    }
}

const TABLES: &[&[Screen]] = &[
    super::about::SCREENS,
    super::authorize_application::SCREENS,
    super::boot_pages::SCREENS,
    super::comment::SCREENS,
    super::customize::SCREENS,
    super::export::SCREENS,
    super::importers::SCREENS,
    super::links::SCREENS,
    super::media_upload::SCREENS,
    super::misc::SCREENS,
    super::multisite_entries::SCREENS,
    super::permalink::SCREENS,
    super::plugin_install::SCREENS,
    super::plugins::SCREENS,
    super::privacy::SCREENS,
    super::privacy_requests::SCREENS,
    super::revision::SCREENS,
    super::screens::SCREENS,
    super::site_editor::SCREENS,
    super::site_health::SCREENS,
    super::terms::SCREENS,
    super::theme_editor::SCREENS,
    super::theme_install::SCREENS,
    super::themes::SCREENS,
    super::update::SCREENS,
    super::update_core::SCREENS,
    super::user_edit::SCREENS,
    super::users::SCREENS,
];

/// The screen a request path routes to: `/wp-admin/` is index.php,
/// `/wp-admin/network/` is network/index.php, `/wp-admin/user/` is user/index.php.
pub(crate) fn find(path: &str) -> Option<&'static Screen> {
    let file = match path.strip_prefix("/wp-admin/")? {
        "" => "index.php",
        "network/" | "network" => "network/index.php",
        "user/" | "user" => "user/index.php",
        file => file,
    };
    TABLES
        .iter()
        .flat_map(|table| table.iter())
        .find(|screen| screen.file == file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_files_are_unique() {
        let mut files: Vec<&str> = TABLES
            .iter()
            .flat_map(|t| t.iter())
            .map(|s| s.file)
            .collect();
        let count = files.len();
        files.sort_unstable();
        files.dedup();
        assert_eq!(files.len(), count);
    }

    #[test]
    fn index_aliases() {
        assert_eq!(find("/wp-admin/").map(|s| s.file), Some("index.php"));
        assert_eq!(
            find("/wp-admin/index.php").map(|s| s.file),
            Some("index.php")
        );
        assert!(find("/wp-admin/x/edit.php").is_none());
        assert!(find("/wp-admin/admin-post.php").is_none());
    }
}
