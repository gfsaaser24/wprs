//! WordPress eXtended RSS (WXR) parsing and import (SPEC §6.19).
//!
//! Built-in port of the WordPress Importer (`wordpress-importer`) WXR parser
//! and import routines, without PHP execution or remote attachment fetching.

pub mod import;
pub mod parser;
