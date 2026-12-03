//! `PHPMailer\PHPMailer\DSNConfigurator` (wp-includes/PHPMailer/DSNConfigurator.php)
//! and `PHPMailer\PHPMailer\Exception::errorMessage`.
use crate::mailer_obj::MailerObject;
use crate::phpmailer_lib::Thrown;
use wprs_php::{Key, PhpArray, Value};

type R<T> = Result<T, Thrown>;

const EXCEPTION: &str = "PHPMailer\\PHPMailer\\Exception";

fn exception(message: impl Into<String>) -> Thrown {
    Thrown {
        class: EXCEPTION,
        message: message.into(),
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn field(config: &PhpArray, name: &str) -> Option<Value> {
    config
        .get_bytes(name.as_bytes())
        .filter(|v| !matches!(v, Value::Null))
        .cloned()
}

/// `DSNConfigurator::parseUrl( $url )`: PHP 5.6+ always takes `parse_url()`.
pub fn parse_url(url: &Value) -> R<Value> {
    if let Value::Array(_) = url {
        return Err(Thrown {
            class: "TypeError",
            message: "parse_url(): Argument #1 ($url) must be of type string, array given".into(),
        });
    }
    Ok(wprs_formatting::url_parse::php_parse_url(
        &url.to_string_bytes(),
    ))
}

/// `DSNConfigurator::parseDSN( $dsn )`.
pub fn parse_dsn(dsn: &Value) -> R<PhpArray> {
    let parsed = parse_url(dsn)?;
    let Value::Array(mut config) = parsed else {
        return Err(exception("Malformed DSN"));
    };
    if field(&config, "scheme").is_none() || field(&config, "host").is_none() {
        return Err(exception("Malformed DSN"));
    }
    if let Some(query) = field(&config, "query") {
        let parsed = wprs_php::functions::parse_str_arrays(&query.to_string_bytes());
        config.insert(Key::String(b"query".to_vec()), Value::Array(parsed));
    }
    Ok(config)
}

/// `DSNConfigurator::configureSMTP( $mailer, $config )`.
pub fn configure_smtp(mailer: &mut MailerObject, config: &PhpArray) {
    let smtps = field(config, "scheme").is_some_and(|v| v.to_string_bytes() == b"smtps");
    if smtps {
        mailer.assign("SMTPSecure", Value::String(b"tls".to_vec()));
    }
    mailer.assign("Host", field(config, "host").unwrap_or(Value::Null));
    if let Some(port) = field(config, "port") {
        mailer.assign("Port", port);
    } else if smtps {
        mailer.assign("Port", Value::Int(465));
    }
    let user = field(config, "user");
    let pass = field(config, "pass");
    mailer.assign("SMTPAuth", Value::Bool(user.is_some() || pass.is_some()));
    if let Some(user) = user {
        mailer.assign("Username", user);
    }
    if let Some(pass) = pass {
        mailer.assign("Password", pass);
    }
}

/// `DSNConfigurator::configureOptions( $mailer, $options )`.
pub fn configure_options(mailer: &mut MailerObject, options: &Value) -> R<()> {
    let skipped = [
        "Mailer",
        "SMTPAuth",
        "Username",
        "Password",
        "Hostname",
        "Port",
        "ErrorInfo",
    ];
    let allowed: Vec<Vec<u8>> = mailer
        .public_properties()
        .iter()
        .filter_map(|(k, _)| match k {
            Key::String(name) if !skipped.iter().any(|s| s.as_bytes() == name.as_slice()) => {
                Some(name.clone())
            }
            _ => None,
        })
        .collect();
    let Value::Array(options) = options else {
        return Ok(());
    };
    for (key, value) in options.iter() {
        let key_bytes = match key {
            Key::Int(i) => i.to_string().into_bytes(),
            Key::String(s) => s.clone(),
        };
        let found = match key {
            // in_array() is loose: an int key equals no non-numeric option name.
            Key::Int(_) => false,
            Key::String(_) => allowed.iter().any(|name| {
                Value::String(name.clone()).loose_eq(&Value::String(key_bytes.clone()))
            }),
        };
        if !found {
            let list = allowed
                .iter()
                .map(|n| text(n))
                .collect::<Vec<_>>()
                .join("\", \"");
            return Err(exception(format!(
                "Unknown option: \"{}\". Allowed values: \"{}\"",
                text(&key_bytes),
                list
            )));
        }
        let name = text(&key_bytes);
        let assigned = match name.as_str() {
            "AllowEmpty"
            | "SMTPAutoTLS"
            | "SMTPKeepAlive"
            | "SingleTo"
            | "UseSendmailOptions"
            | "do_verp"
            | "DKIM_copyHeaderFields" => Value::Bool(value.to_bool()),
            "Priority" | "SMTPDebug" | "WordWrap" => Value::Int(value.to_int()),
            _ => value.clone(),
        };
        mailer.assign(&name, assigned);
    }
    Ok(())
}

/// `DSNConfigurator::applyConfig( $mailer, $config )`.
pub fn apply_config(mailer: &mut MailerObject, config: &PhpArray) -> R<()> {
    let scheme = field(config, "scheme")
        .map(|v| v.to_string_bytes())
        .unwrap_or_default();
    match scheme.as_slice() {
        b"mail" => {
            mailer.call("isMail", &[])?;
        }
        b"sendmail" => {
            mailer.call("isSendmail", &[])?;
        }
        b"qmail" => {
            mailer.call("isQmail", &[])?;
        }
        b"smtp" | b"smtps" => {
            mailer.call("isSMTP", &[])?;
            configure_smtp(mailer, config);
        }
        _ => {
            return Err(exception(format!(
                "Invalid scheme: \"{}\". Allowed values: \"mail\", \"sendmail\", \"qmail\", \"smtp\", \"smtps\".",
                text(&scheme)
            )));
        }
    }
    if let Some(query) = field(config, "query") {
        configure_options(mailer, &query)?;
    }
    Ok(())
}

/// `DSNConfigurator::configure( $mailer, $dsn )`.
pub fn configure(mailer: &mut MailerObject, dsn: &Value) -> R<()> {
    let config = parse_dsn(dsn)?;
    apply_config(mailer, &config)
}

/// `DSNConfigurator::mailer( $dsn, $exceptions )`.
pub fn mailer(dsn: &Value, exceptions: &Value) -> R<MailerObject> {
    let mut object = MailerObject::new(exceptions);
    configure(&mut object, dsn)?;
    Ok(object)
}

/// `Exception::errorMessage()`: `htmlspecialchars( $msg, ENT_COMPAT | ENT_HTML401 )`
/// is empty for a message that is not valid UTF-8 (no `ENT_SUBSTITUTE`).
pub fn error_message(message: &[u8]) -> Vec<u8> {
    let mut out = b"<strong>".to_vec();
    if std::str::from_utf8(message).is_ok() {
        for b in message {
            match b {
                b'&' => out.extend_from_slice(b"&amp;"),
                b'"' => out.extend_from_slice(b"&quot;"),
                b'<' => out.extend_from_slice(b"&lt;"),
                b'>' => out.extend_from_slice(b"&gt;"),
                other => out.push(*other),
            }
        }
    }
    out.extend_from_slice(b"</strong><br />\n");
    out
}
