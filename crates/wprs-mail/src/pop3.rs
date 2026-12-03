//! `PHPMailer\PHPMailer\POP3` (`wp-includes/PHPMailer/POP3.php`).

use crate::phpmailer_lib::Thrown;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;
use wprs_php::{Key, PhpArray, Value};

type R<T> = Result<T, Thrown>;

pub const DEFAULT_PORT: i64 = 110;
pub const DEFAULT_TIMEOUT: i64 = 30;
pub const LE: &[u8] = b"\r\n";
pub const DEBUG_OFF: i64 = 0;
pub const DEBUG_SERVER: i64 = 1;
pub const DEBUG_CLIENT: i64 = 2;

/// A POP3 object.
pub struct Pop3 {
    props: PhpArray,
    conn: Option<BufReader<TcpStream>>,
    /// Captured `echo` output when `do_debug >= 1`.
    pub output: Vec<u8>,
}

fn key(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

fn string_arg(builtin: &str, position: usize, name: &str, value: &Value) -> R<Vec<u8>> {
    match value {
        Value::Array(_) => Err(Thrown {
            class: "TypeError",
            message: format!(
                "{builtin}(): Argument #{position} (${name}) must be of type string, array given"
            ),
        }),
        other => Ok(other.to_string_bytes()),
    }
}

fn is_php_empty(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Bool(b) => !*b,
        Value::Int(i) => *i == 0,
        Value::Float(f) => *f == 0.0,
        Value::String(s) => s.is_empty() || s == b"0",
        Value::Array(a) => a.is_empty(),
        Value::Object { .. } => false,
    }
}

/// `POP3::stripControls( $string )`: `preg_replace( '/[\x00-\x1F\x7F]/u', '', $string )`,
/// which is null for a string that is not valid UTF-8; an array subject is
/// replaced element by element and the failed elements are dropped.
pub fn strip_controls(string: &Value) -> R<Value> {
    fn one(bytes: Vec<u8>) -> Option<Vec<u8>> {
        std::str::from_utf8(&bytes).ok()?;
        Some(
            bytes
                .into_iter()
                .filter(|b| *b >= 0x20 && *b != 0x7f)
                .collect(),
        )
    }
    match string {
        Value::Array(items) => {
            let mut out = PhpArray::new();
            for (k, v) in items.iter() {
                if let Some(text) = one(v.to_string_bytes()) {
                    out.insert(k.clone(), Value::String(text));
                }
            }
            Ok(Value::Array(out))
        }
        other => Ok(one(other.to_string_bytes()).map_or(Value::Null, Value::String)),
    }
}

impl Pop3 {
    /// `new POP3()`.
    pub fn new() -> Self {
        let mut props = PhpArray::new();
        props.insert(key("do_debug"), Value::Int(0));
        for name in ["host", "port", "tval", "username", "password", "pop_conn"] {
            props.insert(key(name), Value::Null);
        }
        props.insert(key("connected"), Value::Bool(false));
        props.insert(key("errors"), Value::Array(PhpArray::new()));
        Self {
            props,
            conn: None,
            output: Vec::new(),
        }
    }

    /// `POP3::popBeforeSmtp( $host, $port = false, $timeout = false, $username = '', $password = '', $debug_level = 0 )`.
    pub fn pop_before_smtp(
        host: &Value,
        port: &Value,
        timeout: &Value,
        username: &Value,
        password: &Value,
        debug_level: &Value,
    ) -> R<(bool, Vec<u8>)> {
        let mut pop = Self::new();
        let ok = pop.authorise(host, port, timeout, username, password, debug_level)?;
        Ok((ok, pop.output))
    }

    /// Assigns a property from outside (the differential harness sets state).
    pub fn assign(&mut self, name: &str, value: Value) {
        self.props.insert(key(name), value);
    }

    /// The properties in declaration order.
    pub fn properties(&self) -> PhpArray {
        self.props.clone()
    }

    fn do_debug(&self) -> i64 {
        self.props.get(&key("do_debug")).map_or(0, Value::to_int)
    }

    fn is_connected(&self) -> bool {
        self.props
            .get(&key("connected"))
            .is_some_and(Value::to_bool)
    }

    fn errors(&self) -> PhpArray {
        match self.props.get(&key("errors")) {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        }
    }

    /// `authorise( $host, $port = false, $timeout = false, $username = '', $password = '', $debug_level = 0 )`.
    pub fn authorise(
        &mut self,
        host: &Value,
        port: &Value,
        timeout: &Value,
        username: &Value,
        password: &Value,
        debug_level: &Value,
    ) -> R<bool> {
        self.props.insert(key("host"), host.clone());
        let port_val = if matches!(port, Value::Bool(false)) {
            Value::Int(DEFAULT_PORT)
        } else {
            Value::Int(port.to_int())
        };
        self.props.insert(key("port"), port_val.clone());
        let tval = if matches!(timeout, Value::Bool(false)) {
            Value::Int(DEFAULT_TIMEOUT)
        } else {
            Value::Int(timeout.to_int())
        };
        self.props.insert(key("tval"), tval.clone());
        self.props
            .insert(key("do_debug"), Value::Int(debug_level.to_int()));
        let user = strip_controls(username)?;
        let pass = strip_controls(password)?;
        self.props.insert(key("username"), user.clone());
        self.props.insert(key("password"), pass.clone());
        self.props
            .insert(key("errors"), Value::Array(PhpArray::new()));

        let result = self.connect(host, &port_val, &tval)?;
        if result {
            let login_result = self.login(&user, &pass)?;
            if login_result {
                self.disconnect()?;
                return Ok(true);
            }
        }
        self.disconnect()?;
        Ok(false)
    }

    /// `connect( $host, $port = false, $tval = 30 )`.
    pub fn connect(&mut self, host: &Value, port: &Value, tval: &Value) -> R<bool> {
        if self.is_connected() {
            return Ok(true);
        }
        let port_num = if matches!(port, Value::Bool(false)) {
            DEFAULT_PORT
        } else {
            port.to_int()
        };
        let host_str = String::from_utf8_lossy(&host.to_string_bytes()).into_owned();
        let timeout_secs = tval.to_int().max(1) as u64;
        let addr_str = format!("{host_str}:{port_num}");
        let connect_res = addr_str
            .to_socket_addrs()
            .and_then(|mut addrs| {
                addrs.next().ok_or_else(|| {
                    std::io::Error::new(std::io::ErrorKind::AddrNotAvailable, "no address")
                })
            })
            .and_then(|addr| TcpStream::connect_timeout(&addr, Duration::from_secs(timeout_secs)));

        let stream = match connect_res {
            Ok(s) => s,
            Err(err) => {
                let errno = err.raw_os_error().unwrap_or(0);
                let errstr = err.to_string();
                self.conn = None;
                self.props.insert(key("pop_conn"), Value::Bool(false));
                self.set_error(&Value::String(
                    format!(
                        "Failed to connect to server {host_str} on port {port_num}. errno: {errno}; errstr: {errstr}"
                    )
                    .into_bytes(),
                ))?;
                return Ok(false);
            }
        };

        let _ = stream.set_read_timeout(Some(Duration::from_secs(timeout_secs)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(timeout_secs)));
        self.conn = Some(BufReader::new(stream));
        self.props.insert(key("pop_conn"), Value::Bool(true));

        let pop3_response = self.get_response(&Value::Int(128))?;
        if self.check_response(&pop3_response)?.to_bool() {
            self.props.insert(key("connected"), Value::Bool(true));
            return Ok(true);
        }
        Ok(false)
    }

    /// `login( $username = '', $password = '' )`.
    pub fn login(&mut self, username: &Value, password: &Value) -> R<bool> {
        if !self.is_connected() {
            self.set_error(&Value::String(b"Not connected to POP3 server".to_vec()))?;
            return Ok(false);
        }
        let user_raw = if is_php_empty(username) {
            self.props
                .get(&key("username"))
                .cloned()
                .unwrap_or(Value::Null)
        } else {
            username.clone()
        };
        let pass_raw = if is_php_empty(password) {
            self.props
                .get(&key("password"))
                .cloned()
                .unwrap_or(Value::Null)
        } else {
            password.clone()
        };
        let user = strip_controls(&user_raw)?.to_string_bytes();
        let pass = strip_controls(&pass_raw)?.to_string_bytes();

        let mut cmd = b"USER ".to_vec();
        cmd.extend_from_slice(&user);
        cmd.extend_from_slice(LE);
        self.send_string(&Value::String(cmd))?;
        let resp = self.get_response(&Value::Int(128))?;
        if self.check_response(&resp)?.to_bool() {
            let mut cmd = b"PASS ".to_vec();
            cmd.extend_from_slice(&pass);
            cmd.extend_from_slice(LE);
            self.send_string(&Value::String(cmd))?;
            let resp = self.get_response(&Value::Int(128))?;
            if self.check_response(&resp)?.to_bool() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `disconnect()`.
    pub fn disconnect(&mut self) -> R<()> {
        if matches!(self.props.get(&key("pop_conn")), Some(Value::Bool(false))) {
            return Ok(());
        }
        let mut quit = b"QUIT".to_vec();
        quit.extend_from_slice(LE);
        let _ = self.send_string(&Value::String(quit));
        if self.conn.is_some() {
            let _ = self.get_response(&Value::Int(128));
        }
        self.conn = None;
        self.props.insert(key("connected"), Value::Bool(false));
        self.props.insert(key("pop_conn"), Value::Bool(false));
        Ok(())
    }

    /// `getResponse( $size = 128 )`.
    pub fn get_response(&mut self, size: &Value) -> R<Value> {
        let max_bytes = (size.to_int() - 1).max(0) as usize;
        let Some(reader) = self.conn.as_mut() else {
            return Ok(Value::Bool(false));
        };
        let mut out = Vec::new();
        while out.len() < max_bytes {
            let buf = match reader.fill_buf() {
                Ok(&[]) | Err(_) => break,
                Ok(b) => b,
            };
            let take = (max_bytes - out.len()).min(buf.len());
            if let Some(nl) = buf[..take].iter().position(|&b| b == b'\n') {
                out.extend_from_slice(&buf[..=nl]);
                reader.consume(nl + 1);
                break;
            }
            out.extend_from_slice(&buf[..take]);
            reader.consume(take);
        }
        let resp = if out.is_empty() {
            Value::Bool(false)
        } else {
            Value::String(out)
        };
        if self.do_debug() >= DEBUG_SERVER {
            self.output.extend_from_slice(b"Server -> Client: ");
            self.output.extend_from_slice(&resp.to_string_bytes());
        }
        Ok(resp)
    }

    /// `sendString( $string )`.
    pub fn send_string(&mut self, string: &Value) -> R<Value> {
        let bytes = string.to_string_bytes();
        let debug = self.do_debug();
        if let Some(reader) = self.conn.as_mut() {
            if debug >= DEBUG_CLIENT {
                self.output.extend_from_slice(b"Client -> Server: ");
                self.output.extend_from_slice(&bytes);
            }
            match reader.get_mut().write(&bytes) {
                Ok(n) => Ok(Value::Int(n as i64)),
                Err(_) => Ok(Value::Bool(false)),
            }
        } else {
            Ok(Value::Int(0))
        }
    }

    /// `setError( $error )`.
    pub fn set_error(&mut self, error: &Value) -> R<()> {
        let mut errors = self.errors();
        let next = errors
            .iter()
            .filter_map(|(k, _)| match k {
                Key::Int(i) => Some(*i),
                Key::String(_) => None,
            })
            .max()
            .map_or(0, |m| m + 1);
        errors.insert(Key::Int(next), error.clone());
        self.props
            .insert(key("errors"), Value::Array(errors.clone()));
        if self.do_debug() >= DEBUG_SERVER {
            self.output.extend_from_slice(b"<pre>");
            for (_, e) in errors.iter() {
                self.output.extend_from_slice(&e.to_string_bytes());
            }
            self.output.extend_from_slice(b"</pre>");
        }
        Ok(())
    }

    /// `checkResponse( $string )`.
    pub fn check_response(&mut self, string: &Value) -> R<Value> {
        let bytes = string_arg("strpos", 1, "haystack", string)?;
        if !bytes.starts_with(b"+OK") {
            let mut message = b"Server reported an error: ".to_vec();
            message.extend_from_slice(&bytes);
            self.set_error(&Value::String(message))?;
            return Ok(Value::Bool(false));
        }
        Ok(Value::Bool(true))
    }

    /// `catchWarning( $errno, $errstr, $errfile, $errline )`.
    pub fn catch_warning(
        &mut self,
        errno: &Value,
        errstr: &Value,
        errfile: &Value,
        errline: &Value,
    ) -> R<()> {
        let mut message = b"Connecting to the POP3 server raised a PHP warning:errno: ".to_vec();
        message.extend_from_slice(&errno.to_string_bytes());
        message.extend_from_slice(b" errstr: ");
        message.extend_from_slice(&errstr.to_string_bytes());
        message.extend_from_slice(b"; errfile: ");
        message.extend_from_slice(&errfile.to_string_bytes());
        message.extend_from_slice(b"; errline: ");
        message.extend_from_slice(&errline.to_string_bytes());
        self.set_error(&Value::String(message))
    }

    /// One method call by its PHP name.
    pub fn call(&mut self, method: &str, args: &[Value]) -> R<Value> {
        let arg = |i: usize| args.get(i).cloned().unwrap_or(Value::Null);
        let or_default = |i: usize, d: Value| args.get(i).cloned().unwrap_or(d);
        match method {
            "setError" => self.set_error(&arg(0)).map(|()| Value::Null),
            "getErrors" => Ok(Value::Array(self.errors())),
            "checkResponse" => self.check_response(&arg(0)),
            "catchWarning" => self
                .catch_warning(&arg(0), &arg(1), &arg(2), &arg(3))
                .map(|()| Value::Null),
            "stripControls" => strip_controls(&arg(0)),
            "connect" => self
                .connect(
                    &arg(0),
                    &or_default(1, Value::Bool(false)),
                    &or_default(2, Value::Int(DEFAULT_TIMEOUT)),
                )
                .map(Value::Bool),
            "login" => self
                .login(
                    &or_default(0, Value::String(Vec::new())),
                    &or_default(1, Value::String(Vec::new())),
                )
                .map(Value::Bool),
            "disconnect" => self.disconnect().map(|()| Value::Null),
            "getResponse" => self.get_response(&or_default(0, Value::Int(128))),
            "sendString" => self.send_string(&arg(0)),
            "authorise" => self
                .authorise(
                    &arg(0),
                    &or_default(1, Value::Bool(false)),
                    &or_default(2, Value::Bool(false)),
                    &or_default(3, Value::String(Vec::new())),
                    &or_default(4, Value::String(Vec::new())),
                    &or_default(5, Value::Int(0)),
                )
                .map(Value::Bool),
            "popBeforeSmtp" => {
                let (ok, out) = Self::pop_before_smtp(
                    &arg(0),
                    &or_default(1, Value::Bool(false)),
                    &or_default(2, Value::Bool(false)),
                    &or_default(3, Value::String(Vec::new())),
                    &or_default(4, Value::String(Vec::new())),
                    &or_default(5, Value::Int(0)),
                )?;
                self.output.extend_from_slice(&out);
                Ok(Value::Bool(ok))
            }
            other => Err(Thrown {
                class: "Error",
                message: format!("Unsupported POP3 method {other}"),
            }),
        }
    }
}

impl Default for Pop3 {
    fn default() -> Self {
        Self::new()
    }
}
