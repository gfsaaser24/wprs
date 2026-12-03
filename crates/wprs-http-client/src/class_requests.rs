//! Port of deprecated PSR-0 shim `Requests` (`wp-includes/class-requests.php`).

/// Rust port of `Requests` (`wp-includes/class-requests.php`).
#[derive(Debug, Clone, Default)]
pub struct Requests;

impl Requests {
    /// Known PSR-0 `Requests_*` and PSR-4 `WpOrg\Requests\*` prefixes handled by
    /// `WpOrg\Requests\Autoload::load()`.
    pub fn autoloader(class_name: &str) -> bool {
        let trimmed = class_name.trim_start_matches('\\');
        if trimmed == "Requests" {
            return true;
        }
        if let Some(rest) = trimmed.strip_prefix("WpOrg\\Requests\\") {
            return !rest.is_empty()
                && rest
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '\\');
        }
        if let Some(rest) = trimmed.strip_prefix("Requests_") {
            return !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        }
        false
    }

    /// `Requests::register_autoloader()`: registers `WpOrg\Requests\Autoload`.
    /// No-op in Rust because all modules are statically linked.
    pub fn register_autoloader() {}
}
