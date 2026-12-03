#![forbid(unsafe_code)]
//! Twenty Twenty-One 2.9, the classic-style default theme, ported to Rust
//! (SPEC §8.3, ADR 0014). `functions` is functions.php with the files it
//! requires (inc/ and classes/); `templates` holds the template files.
//!
//! The pinned source is `twentytwentyone.2.9.zip` from wordpress.org. The
//! theme's static files (style.css, assets/css, assets/js) are kept unchanged
//! in this directory and served as files; its PHP files are ported here.
mod files;
mod functions;
mod icons;
mod social_icons;
mod template_tags;
mod templates;

use wprs_theme::classic::{Templates, Theme};
use wprs_theme::{ThemeContext, ThemeError};

/// The theme's `Version:` header.
pub const VERSION: &str = "2.9";

/// The compiled theme.
pub struct TwentyTwentyOne;

/// The theme instance the server registers.
pub static THEME: TwentyTwentyOne = TwentyTwentyOne;

impl<C: ThemeContext + 'static> Theme<C> for TwentyTwentyOne {
    fn stylesheet(&self) -> &'static str {
        "twentytwentyone"
    }

    fn style_css(&self) -> &'static str {
        include_str!("../style.css")
    }

    fn templates(&self, templates: &mut Templates<C>) {
        templates::register(templates);
    }

    fn files(&self) -> &'static [&'static str] {
        files::FILES
    }

    fn setup(&self, ctx: &mut C) -> Result<(), ThemeError> {
        functions::functions_php(ctx)
    }

    fn file_contents(&self, path: &str) -> Option<&'static str> {
        match path {
            "assets/css/style-editor.css" => Some(include_str!("../assets/css/style-editor.css")),
            _ => None,
        }
    }
}
