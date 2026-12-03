//! Port of `wp-includes/class-wp-speculation-rules.php` (`WP_Speculation_Rules`).

use indexmap::IndexMap;
use serde_json::{Map, Value as Json};

/// WordPress `WP_Speculation_Rules` class.
#[derive(Debug, Clone, Default)]
pub struct WpSpeculationRules {
    rules_by_mode: IndexMap<String, IndexMap<String, Map<String, Json>>>,
}

impl WpSpeculationRules {
    pub fn new() -> Self {
        Self::default()
    }

    /// `WP_Speculation_Rules::add_rule( string $mode, string $id, array $rule )`.
    pub fn add_rule(&mut self, mode: &str, id: &str, rule: Map<String, Json>) -> bool {
        if !Self::is_valid_mode(mode) {
            return false;
        }
        if !Self::is_valid_id(id) {
            return false;
        }
        if self.has_rule(mode, id) {
            return false;
        }

        let has_where = rule.contains_key("where");
        let has_urls = rule.contains_key("urls");
        if (!has_where && !has_urls) || (has_where && has_urls) {
            return false;
        }

        if let Some(source_val) = rule.get("source") {
            let Some(source) = source_val.as_str() else {
                return false;
            };
            if !Self::is_valid_source(source) {
                return false;
            }
            if source == "list" && has_where {
                return false;
            }
            if source == "document" && has_urls {
                return false;
            }
        }

        if let Some(eagerness_val) = rule.get("eagerness") {
            let Some(eagerness) = eagerness_val.as_str() else {
                return false;
            };
            if !Self::is_valid_eagerness(eagerness) {
                return false;
            }
            if has_where && eagerness == "immediate" {
                return false;
            }
        }

        self.rules_by_mode
            .entry(mode.to_string())
            .or_default()
            .insert(id.to_string(), rule);
        true
    }

    /// `WP_Speculation_Rules::has_rule( string $mode, string $id )`.
    pub fn has_rule(&self, mode: &str, id: &str) -> bool {
        self.rules_by_mode
            .get(mode)
            .is_some_and(|rules| rules.contains_key(id))
    }

    /// `WP_Speculation_Rules::jsonSerialize()`.
    pub fn json_serialize(&self) -> Map<String, Json> {
        let mut out = Map::new();
        for (mode, rules) in &self.rules_by_mode {
            if rules.is_empty() {
                continue;
            }
            let list: Vec<Json> = rules.values().cloned().map(Json::Object).collect();
            out.insert(mode.clone(), Json::Array(list));
        }
        out
    }

    /// `WP_Speculation_Rules::is_valid_id( string $id )`.
    pub fn is_valid_id(id: &str) -> bool {
        let bytes = id.as_bytes();
        if bytes.len() < 2 {
            return false;
        }
        if !bytes[0].is_ascii_lowercase() {
            return false;
        }
        bytes[1..]
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_' || *b == b'-')
    }

    /// `WP_Speculation_Rules::is_valid_mode( $mode )`.
    pub fn is_valid_mode(mode: &str) -> bool {
        matches!(mode, "prefetch" | "prerender")
    }

    /// `WP_Speculation_Rules::is_valid_eagerness( $eagerness )`.
    pub fn is_valid_eagerness(eagerness: &str) -> bool {
        matches!(
            eagerness,
            "conservative" | "moderate" | "eager" | "immediate"
        )
    }

    /// `WP_Speculation_Rules::is_valid_source( string $source )`.
    pub fn is_valid_source(source: &str) -> bool {
        matches!(source, "list" | "document")
    }
}
