//! Port of WordPress `wp-includes/pomo/` (entry, plural-forms, streams, translations, po, mo).

pub mod entry;
pub mod mo;
pub mod plural_forms;
pub mod po;
pub mod streams;
pub mod translations;

pub use entry::TranslationEntry;
pub use mo::Mo;
pub use plural_forms::PluralForms;
pub use po::Po;
pub use streams::{
    PomoCachedFileReader, PomoCachedIntFileReader, PomoFileReader, PomoReader, PomoStringReader,
};
pub use translations::{GettextTranslations, NoopTranslations, Translations};
