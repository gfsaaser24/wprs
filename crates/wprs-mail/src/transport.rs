//! Delivery of a built message, configured by `[mail]` in wprs.toml.
//!
//! - `log` (the default): append the message and its envelope to a local
//!   file as one JSON line. Nothing is sent. For development and the
//!   differential harness.
//! - `smtp`: the raw PHPMailer message is relayed by the `lettre` SMTP client
//!   (MAIL FROM is the From address, RCPT TO each to/cc/bcc address).
//! - `sendmail`: PHPMailer's sendmail mode: the message with "\n" line
//!   endings and a Bcc header is piped to `<sendmail_path> -i -t`.
//!
//! The SMTP password is never written to logs, errors or Debug output.
use crate::phpmailer::{Built, Mode};
use serde::Deserialize;
use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TransportKind {
    #[default]
    Log,
    Smtp,
    Sendmail,
}

/// SMTP transport security.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Tls {
    /// Plain SMTP. Only for a trusted local relay.
    None,
    /// STARTTLS when the server offers it (PHPMailer's SMTPAutoTLS).
    Opportunistic,
    /// STARTTLS required; the connection fails without it.
    #[default]
    Starttls,
    /// TLS from the first byte (SMTPS, usually port 465).
    Tls,
}

#[derive(Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MailConfig {
    #[serde(default)]
    pub transport: TransportKind,
    /// `log`: the file messages are appended to. Relative paths resolve
    /// against the directory holding wprs.toml. Default `wprs-mail.log`.
    pub log_path: Option<PathBuf>,
    /// `smtp`: server host name.
    pub host: Option<String>,
    /// `smtp`: port; defaults to 587, or 465 with `tls = "tls"`.
    pub port: Option<u16>,
    pub username: Option<String>,
    pub password: Option<String>,
    #[serde(default)]
    pub tls: Tls,
    /// `sendmail`: the binary. Default `/usr/sbin/sendmail`.
    pub sendmail_path: Option<PathBuf>,
    /// Network/process timeout in seconds. Default 30.
    pub timeout_seconds: Option<u64>,
}

impl std::fmt::Debug for MailConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MailConfig")
            .field("transport", &self.transport)
            .field("log_path", &self.log_path)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| "<redacted>"))
            .field("tls", &self.tls)
            .field("sendmail_path", &self.sendmail_path)
            .field("timeout_seconds", &self.timeout_seconds)
            .finish()
    }
}

impl MailConfig {
    /// Check the settings a transport needs; resolve the log path.
    pub fn validate(mut self, config_dir: &std::path::Path) -> Result<Self, String> {
        match self.transport {
            TransportKind::Log => {
                let path = self
                    .log_path
                    .take()
                    .unwrap_or_else(|| PathBuf::from("wprs-mail.log"));
                self.log_path = Some(if path.is_absolute() {
                    path
                } else {
                    config_dir.join(path)
                });
            }
            TransportKind::Smtp => {
                if self.host.as_deref().is_none_or(str::is_empty) {
                    return Err("[mail] transport = \"smtp\" needs host".into());
                }
                if self.username.is_some() != self.password.is_some() {
                    return Err("[mail] username and password must be set together".into());
                }
            }
            TransportKind::Sendmail => {}
        }
        Ok(self)
    }

    fn timeout(&self) -> Duration {
        Duration::from_secs(self.timeout_seconds.unwrap_or(30))
    }
}

fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Send `built`; Err is the PHPMailer-style failure message.
pub fn deliver(config: &MailConfig, mode: Mode, built: &Built) -> Result<(), String> {
    match config.transport {
        TransportKind::Log => log(config, built),
        TransportKind::Smtp => smtp(config, built),
        TransportKind::Sendmail => {
            debug_assert_eq!(mode, Mode::Sendmail);
            sendmail(config, built)
        }
    }
}

fn log(config: &MailConfig, built: &Built) -> Result<(), String> {
    let path = config
        .log_path
        .as_ref()
        .ok_or_else(|| "mail log path is not configured".to_string())?;
    let mut entry = serde_json::Map::new();
    entry.insert("from".into(), lossy(&built.envelope_from).into());
    entry.insert(
        "to".into(),
        built
            .recipients
            .iter()
            .map(|r| serde_json::Value::from(lossy(r)))
            .collect::<Vec<_>>()
            .into(),
    );
    match std::str::from_utf8(&built.message) {
        Ok(message) => entry.insert("message".into(), message.into()),
        Err(_) => {
            use base64::Engine;
            entry.insert(
                "message_base64".into(),
                base64::engine::general_purpose::STANDARD
                    .encode(&built.message)
                    .into(),
            )
        }
    };
    let mut line = serde_json::to_vec(&entry).map_err(|e| e.to_string())?;
    line.push(b'\n');
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Messages carry password reset links.
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|_| "Could not instantiate mail function.".to_string())?;
    file.write_all(&line)
        .map_err(|_| "Could not instantiate mail function.".to_string())
}

fn smtp(config: &MailConfig, built: &Built) -> Result<(), String> {
    use lettre::Transport;
    use lettre::transport::smtp::authentication::Credentials;
    use lettre::transport::smtp::client::{Tls as LettreTls, TlsParameters};
    let host = config.host.clone().unwrap_or_default();
    let connect_failed = || "SMTP Error: Could not connect to SMTP host.".to_string();
    let builder = match config.tls {
        Tls::None => lettre::SmtpTransport::builder_dangerous(&host).tls(LettreTls::None),
        Tls::Opportunistic => {
            let params = TlsParameters::new(host.clone()).map_err(|_| connect_failed())?;
            lettre::SmtpTransport::builder_dangerous(&host).tls(LettreTls::Opportunistic(params))
        }
        Tls::Starttls => {
            lettre::SmtpTransport::starttls_relay(&host).map_err(|_| connect_failed())?
        }
        Tls::Tls => lettre::SmtpTransport::relay(&host).map_err(|_| connect_failed())?,
    };
    let port = config
        .port
        .unwrap_or(if config.tls == Tls::Tls { 465 } else { 587 });
    let mut builder = builder.port(port).timeout(Some(config.timeout()));
    if let (Some(user), Some(pass)) = (&config.username, &config.password) {
        builder = builder.credentials(Credentials::new(user.clone(), pass.clone()));
    }
    let transport = builder.build();
    let parse = |address: &[u8]| -> Result<lettre::Address, String> {
        lossy(address)
            .parse()
            .map_err(|_| format!("Invalid address:  (smtp): {}", lossy(address)))
    };
    let from = parse(&built.envelope_from)?;
    let recipients = built
        .recipients
        .iter()
        .map(|r| parse(r))
        .collect::<Result<Vec<_>, _>>()?;
    let envelope = lettre::address::Envelope::new(Some(from), recipients)
        .map_err(|_| "You must provide at least one recipient email address.".to_string())?;
    // lettre's error text never includes the credentials.
    transport
        .send_raw(&envelope, &built.message)
        .map(|_| ())
        .map_err(|error| format!("SMTP Error: {error}"))
}

fn sendmail(config: &MailConfig, built: &Built) -> Result<(), String> {
    let path = config
        .sendmail_path
        .clone()
        .unwrap_or_else(|| PathBuf::from("/usr/sbin/sendmail"));
    let failed = || format!("Could not execute: {}", path.display());
    // No shell is involved: the arguments are passed as an argv vector.
    let mut child = std::process::Command::new(&path)
        .args(["-i", "-t"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|_| failed())?;
    {
        let mut stdin = child.stdin.take().ok_or_else(failed)?;
        stdin.write_all(&built.message).map_err(|_| failed())?;
    }
    let deadline = std::time::Instant::now() + config.timeout();
    loop {
        match child.try_wait().map_err(|_| failed())? {
            Some(status) if status.success() => return Ok(()),
            Some(_) => return Err(failed()),
            None if std::time::Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(failed());
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_redacts_the_password() {
        let config: MailConfig = toml::from_str(
            "transport = \"smtp\"\nhost = \"mail.example.test\"\nusername = \"u\"\npassword = \"SECRET_NEVER_LOG\"\n",
        )
        .unwrap();
        assert!(!format!("{config:?}").contains("SECRET_NEVER_LOG"));
        assert!(config.validate(std::path::Path::new("/")).is_ok());
    }

    #[test]
    fn log_transport_appends_json_lines() {
        let dir = std::env::temp_dir().join(format!("wprs-mail-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let config = MailConfig::default().validate(&dir).unwrap();
        let built = Built {
            envelope_from: b"a@example.test".to_vec(),
            recipients: vec![b"b@example.test".to_vec()],
            message: b"Subject: x\r\n\r\nbody\r\n".to_vec(),
        };
        deliver(&config, Mode::Smtp, &built).unwrap();
        deliver(&config, Mode::Smtp, &built).unwrap();
        let text = std::fs::read_to_string(dir.join("wprs-mail.log")).unwrap();
        assert_eq!(text.lines().count(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
