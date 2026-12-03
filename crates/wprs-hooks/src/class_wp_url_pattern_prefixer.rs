//! Port of `WP_URL_Pattern_Prefixer` (`wp-includes/class-wp-url-pattern-prefixer.php`).

use std::collections::BTreeMap;
use wprs_php::Value;

use crate::{HookContext, do_action};

/// Rust port of `WP_URL_Pattern_Prefixer`.
#[derive(Debug, Clone)]
pub struct WpUrlPatternPrefixer {
    contexts: BTreeMap<String, String>,
}

impl WpUrlPatternPrefixer {
    /// `WP_URL_Pattern_Prefixer::__construct( array $contexts = array() )`
    pub fn new(contexts: BTreeMap<String, String>) -> Self {
        let mapped = contexts
            .into_iter()
            .map(|(k, v)| {
                let with_slash = format!("{}/", v.trim_end_matches('/'));
                (k, Self::escape_pattern_string(&with_slash))
            })
            .collect();
        Self { contexts: mapped }
    }

    /// `WP_URL_Pattern_Prefixer::escape_pattern_string( string $str )`
    ///
    /// Mirrors `addcslashes( $str, '+*?:{}()\\' )`.
    pub fn escape_pattern_string(input: &str) -> String {
        let mut out = String::with_capacity(input.len() + 8);
        for ch in input.chars() {
            if matches!(ch, '+' | '*' | '?' | ':' | '{' | '}' | '(' | ')' | '\\') {
                out.push('\\');
            }
            out.push(ch);
        }
        out
    }

    /// `WP_URL_Pattern_Prefixer::prefix_path_pattern( string $path_pattern, string $context = 'home' )`
    pub fn prefix_path_pattern<C: HookContext>(
        &self,
        ctx: &mut C,
        path_pattern: &str,
        context: &str,
    ) -> String {
        let Some(context_path) = self.contexts.get(context) else {
            let msg = format!("Invalid URL pattern context {context}.");
            do_action(
                ctx,
                "doing_it_wrong_run",
                &[
                    Value::String(b"prefix_path_pattern".to_vec()),
                    Value::String(msg.into_bytes()),
                    Value::String(b"6.8.0".to_vec()),
                ],
            );
            return path_pattern.to_string();
        };

        let escaped_context_path = if context_path.contains(':')
            || context_path.contains('?')
            || context_path.contains('#')
        {
            let without_trailing = &context_path[..context_path.len().saturating_sub(1)];
            format!("{{{without_trailing}}}/")
        } else {
            context_path.clone()
        };

        let rest = path_pattern
            .strip_prefix(context_path.as_str())
            .unwrap_or(path_pattern);
        format!("{escaped_context_path}{}", rest.trim_start_matches('/'))
    }
}
