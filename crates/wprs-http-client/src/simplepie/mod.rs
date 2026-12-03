//! Port of pinned `wp-includes/SimplePie/src` helpers, proven by goldens
//! (`harness/requests_corpus.py`).
pub mod cache;
pub mod date;
pub mod decode_entities;
pub mod enclosure;
pub mod exception;
pub mod file;
pub mod gzdecode;
pub mod http;
pub mod http_client;
pub mod http_parser;
pub mod http_response;
pub mod iri;
pub mod item;
pub mod locator;
pub mod misc;
pub mod parser;
pub mod registry;
pub mod registry_aware;
pub mod sanitize;
pub mod simple_pie;
pub mod sniffer;
pub mod source;
pub mod strings;
pub mod value_classes;
pub mod xml_declaration;
