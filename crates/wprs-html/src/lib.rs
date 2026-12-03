#![forbid(unsafe_code)]
//! Shared HTML API. Byte inputs preserve unrelated malformed UTF-8, as PHP does.
#[path = "wp_html_tag_processor/attributes.rs"]
pub mod attributes;
pub mod class_wp_token_map;
#[path = "wp_html_decoder.rs"]
pub mod decoder;
#[path = "wp_html_doctype_info.rs"]
pub mod doctype;
#[path = "html5_named_character_references.rs"]
mod named;
#[path = "wp_html_processor/mod.rs"]
pub mod processor;
#[path = "wp_html_tag_processor/qualified.rs"]
pub mod qualified;
#[path = "wp_html_tag_processor/core.rs"]
pub mod tag_processor;
