//! Generated from wp-includes/PHPMailer/PHPMailer.php (PHPMailer 7.1.1): the English
//! language table and the validateAddress patterns (`D` modifier -> `\z`).

pub const LANG_EN: [(&str, &str); 29] = [
    ("authenticate", "SMTP Error: Could not authenticate."),
    (
        "buggy_php",
        "Your version of PHP is affected by a bug that may result in corrupted messages. To fix it, switch to sending using SMTP, disable the mail.add_x_header option in your php.ini, switch to macOS or Linux, or upgrade your PHP to version 7.0.17+ or 7.1.3+.",
    ),
    (
        "connect_host",
        "SMTP Error: Could not connect to SMTP host.",
    ),
    ("data_not_accepted", "SMTP Error: data not accepted."),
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
    ("invalid_hostentry", "Invalid hostentry: "),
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
    ("deprecated_argument", "Deprecated Argument: "),
];

pub const PATTERN_PCRE8: &str = r##"/^(?!(?>(?1)"?(?>\\[ -~]|[^"])"?(?1)){255,})(?!(?>(?1)"?(?>\\[ -~]|[^"])"?(?1)){65,}@)((?>(?>(?>((?>(?>(?>\x0D\x0A)?[\t ])+|(?>[\t ]*\x0D\x0A)?[\t ]+)?)(\((?>(?2)(?>[\x01-\x08\x0B\x0C\x0E-'*-\[\]-\x7F]|\\[\x00-\x7F]|(?3)))*(?2)\)))+(?2))|(?2))?)([!#-'*+\/-9=?^-~-]+|"(?>(?2)(?>[\x01-\x08\x0B\x0C\x0E-!#-\[\]-\x7F]|\\[\x00-\x7F]))*(?2)")(?>(?1)\.(?1)(?4))*(?1)@(?!(?1)[a-z0-9-]{64,})(?1)(?>([a-z0-9](?>[a-z0-9-]*[a-z0-9])?)(?>(?1)\.(?!(?1)[a-z0-9-]{64,})(?1)(?5)){0,126}|\[(?:(?>IPv6:(?>([a-f0-9]{1,4})(?>:(?6)){7}|(?!(?:.*[a-f0-9][:\]]){8,})((?6)(?>:(?6)){0,6})?::(?7)?))|(?>(?>IPv6:(?>(?6)(?>:(?6)){5}:|(?!(?:.*[a-f0-9]:){6,})(?8)?::(?>((?6)(?>:(?6)){0,4}):)?))?(25[0-5]|2[0-4][0-9]|1[0-9]{2}|[1-9]?[0-9])(?>\.(?9)){3}))\])(?1)\z/is"##;
pub const PATTERN_HTML5: &str = r##"/^[a-zA-Z0-9.!#$%&'*+\/=?^_`{|}~-]+@[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?(?:\.[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?)*\z/s"##;
pub const PATTERN_EAI: &str = r##"/^[-\p{L}\p{N}\p{M}.!#$%&'*+\/=?^_`{|}~]+@[\p{L}\p{N}\p{M}](?:[\p{L}\p{N}\p{M}-]{0,61}[\p{L}\p{N}\p{M}])?(?:\.[\p{L}\p{N}\p{M}](?:[-\p{L}\p{N}\p{M}]{0,61}[\p{L}\p{N}\p{M}])?)*\z/us"##;

/// ext/filter FILTER_VALIDATE_EMAIL (php 8.4 logical_filters.c), `D` -> `\z`.
pub const PATTERN_FILTER_EMAIL: &str = r##"/^(?!(?:(?:\x22?\x5C[\x00-\x7E]\x22?)|(?:\x22?[^\x5C\x22]\x22?)){255,})(?!(?:(?:\x22?\x5C[\x00-\x7E]\x22?)|(?:\x22?[^\x5C\x22]\x22?)){65,}@)(?:(?:[\x21\x23-\x27\x2A\x2B\x2D\x2F-\x39\x3D\x3F\x5E-\x7E]+)|(?:\x22(?:[\x01-\x08\x0B\x0C\x0E-\x1F\x21\x23-\x5B\x5D-\x7F]|(?:\x5C[\x00-\x7F]))*\x22))(?:\.(?:(?:[\x21\x23-\x27\x2A\x2B\x2D\x2F-\x39\x3D\x3F\x5E-\x7E]+)|(?:\x22(?:[\x01-\x08\x0B\x0C\x0E-\x1F\x21\x23-\x5B\x5D-\x7F]|(?:\x5C[\x00-\x7F]))*\x22)))*@(?:(?:(?!.*[^.]{64,})(?:(?:(?:xn--)?[a-z0-9]+(?:-+[a-z0-9]+)*\.){1,126}){1,}(?:(?:[a-z][a-z0-9]*)|(?:(?:xn--)[a-z0-9]+))(?:-+[a-z0-9]+)*)|(?:\[(?:(?:IPv6:(?:(?:[a-f0-9]{1,4}(?::[a-f0-9]{1,4}){7})|(?:(?!(?:.*[a-f0-9][:\]]){7,})(?:[a-f0-9]{1,4}(?::[a-f0-9]{1,4}){0,5})?::(?:[a-f0-9]{1,4}(?::[a-f0-9]{1,4}){0,5})?)))|(?:(?:IPv6:(?:(?:[a-f0-9]{1,4}(?::[a-f0-9]{1,4}){5}:)|(?:(?!(?:.*[a-f0-9]:){5,})(?:[a-f0-9]{1,4}(?::[a-f0-9]{1,4}){0,3})?::(?:[a-f0-9]{1,4}(?::[a-f0-9]{1,4}){0,3}:)?)))?(?:(?:25[0-5])|(?:2[0-4][0-9])|(?:1[0-9]{2})|(?:[1-9]?[0-9]))(?:\.(?:(?:25[0-5])|(?:2[0-4][0-9])|(?:1[0-9]{2})|(?:[1-9]?[0-9]))){3}))\]))\z/i"##;
