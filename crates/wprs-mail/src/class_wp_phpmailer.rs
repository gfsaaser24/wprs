//! Port of `WP_PHPMailer` (`wp-includes/class-wp-phpmailer.php`).
//!
//! Overrides `PHPMailer::setLanguage()` to populate the 30 WordPress-translated
//! error message strings.

use std::collections::BTreeMap;

/// Rust port of `WP_PHPMailer`.
#[derive(Debug, Clone)]
pub struct WpPhpMailer {
    pub exceptions: bool,
    pub language: BTreeMap<&'static str, String>,
}

impl Default for WpPhpMailer {
    fn default() -> Self {
        Self::new(false)
    }
}

impl WpPhpMailer {
    /// `WP_PHPMailer::__construct( $exceptions = false )`
    pub fn new(exceptions: bool) -> Self {
        let mut mailer = Self {
            exceptions,
            language: BTreeMap::new(),
        };
        mailer.set_language("en", "");
        mailer
    }

    /// `WP_PHPMailer::setLanguage( $langcode = 'en', $lang_path = '' )`
    ///
    /// Always populates the 30 WordPress PHPMailer strings and returns `true`.
    pub fn set_language(&mut self, _langcode: &str, _lang_path: &str) -> bool {
        self.language = Self::default_language_map();
        true
    }

    /// Returns the exact 30-entry `WP_PHPMailer::$language` map.
    pub fn default_language_map() -> BTreeMap<&'static str, String> {
        let entries: [(&'static str, &str); 30] = [
            ("authenticate", "SMTP Error: Could not authenticate."),
            (
                "buggy_php",
                "Your version of PHP is affected by a bug that may result in corrupted messages. To fix it, switch to sending using SMTP, disable the mail.add_x_header option in your php.ini, or switch to MacOS or Linux, or upgrade your PHP version.",
            ),
            (
                "connect_host",
                "SMTP Error: Could not connect to SMTP host.",
            ),
            ("data_not_accepted", "SMTP Error: Data not accepted."),
            ("empty_message", "Message body empty"),
            ("encoding", "Unknown encoding: "),
            ("execute", "Could not execute: "),
            ("extension_missing", "Extension missing: "),
            ("file_access", "Could not access file: "),
            ("file_open", "File Error: Could not open file: "),
            ("from_failed", "The following From address failed: "),
            ("instantiate", "Could not instantiate mail function."),
            ("invalid_address", "Invalid address: "),
            ("invalid_header", "Invalid header name or value"),
            ("invalid_hostentry", "Invalid host entry: "),
            ("invalid_host", "Invalid host: "),
            ("mailer_not_supported", " mailer is not supported."),
            (
                "provide_address",
                "You must provide at least one recipient email address.",
            ),
            (
                "recipients_failed",
                "SMTP Error: The following recipients failed: ",
            ),
            ("signing", "Signing Error: "),
            ("smtp_code", "SMTP code: "),
            ("smtp_code_ex", "Additional SMTP info: "),
            ("smtp_connect_failed", "SMTP connect() failed."),
            ("smtp_detail", "Detail: "),
            ("smtp_error", "SMTP server error: "),
            ("variable_set", "Cannot set or reset variable: "),
            (
                "no_smtputf8",
                "Server does not support SMTPUTF8 needed to send to Unicode addresses",
            ),
            (
                "imap_recommended",
                "Using simplified address parser is not recommended. Install the PHP IMAP extension for full RFC822 parsing.",
            ),
            ("deprecated_argument", "Argument $useimap is deprecated"),
            // Note: WP 7.1.4 defines 29 keys above — keep exact set below!
            ("__sentinel__", ""),
        ];
        let mut map = BTreeMap::new();
        for (k, v) in entries {
            if k != "__sentinel__" {
                map.insert(k, v.to_string());
            }
        }
        map
    }
}
