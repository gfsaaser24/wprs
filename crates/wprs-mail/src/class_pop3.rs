//! Port of `wp-includes/class-pop3.php` (SquirrelMail RFC 1939 `POP3` wrapper + `stripos`).

use md5::{Digest, Md5};
use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::time::Duration;

/// Transport backing a `Pop3Client` connection (real TCP socket or in-memory mock stream).
pub enum Pop3Transport {
    Tcp {
        reader: BufReader<TcpStream>,
        writer: TcpStream,
    },
    Mock {
        rx: VecDeque<String>,
        tx: Vec<String>,
    },
}

impl std::fmt::Debug for Pop3Transport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Tcp { .. } => f.write_str("Pop3Transport::Tcp"),
            Self::Mock { rx, tx } => f
                .debug_struct("Pop3Transport::Mock")
                .field("rx_len", &rx.len())
                .field("tx", tx)
                .finish(),
        }
    }
}

impl Pop3Transport {
    pub fn mock(lines: Vec<String>) -> Self {
        Self::Mock {
            rx: VecDeque::from(lines),
            tx: Vec::new(),
        }
    }

    fn write_all(&mut self, data: &str) -> std::io::Result<()> {
        match self {
            Self::Tcp { writer, .. } => writer.write_all(data.as_bytes()),
            Self::Mock { tx, .. } => {
                tx.push(data.to_string());
                Ok(())
            }
        }
    }

    fn read_line(&mut self, max_len: usize) -> Option<String> {
        match self {
            Self::Tcp { reader, .. } => {
                let mut buf = String::new();
                match reader.read_line(&mut buf) {
                    Ok(0) | Err(_) => None,
                    Ok(_) => {
                        if buf.len() > max_len {
                            buf.truncate(max_len);
                        }
                        Some(buf)
                    }
                }
            }
            Self::Mock { rx, .. } => rx.pop_front(),
        }
    }
}

/// PHP4 compat `stripos( $haystack, $needle )` from `wp-includes/class-pop3.php`.
pub fn pop3_stripos(haystack: &str, needle: &str) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    let h_lower = haystack.to_ascii_lowercase();
    let n_lower = needle.to_ascii_lowercase();
    h_lower.find(&n_lower)
}

/// Rust port of `POP3` (`wp-includes/class-pop3.php`).
#[derive(Debug)]
pub struct Pop3Client {
    pub error: String,
    pub timeout: i64,
    pub count: i64,
    pub buffer: usize,
    pub fp: Option<Pop3Transport>,
    pub mailserver: String,
    pub debug: bool,
    pub banner: String,
    pub allow_apop: bool,
}

impl Default for Pop3Client {
    fn default() -> Self {
        Self::new("", None)
    }
}

impl Pop3Client {
    /// `POP3::__construct( $server = '', $timeout = '' )` / PHP4 `POP3::POP3()`.
    pub fn new(server: &str, timeout: Option<i64>) -> Self {
        let mut s = Self {
            error: String::new(),
            timeout: 60,
            count: -1,
            buffer: 512,
            fp: None,
            mailserver: String::new(),
            debug: false,
            banner: String::new(),
            allow_apop: false,
        };
        if !server.is_empty() && s.mailserver.is_empty() {
            s.mailserver = server.to_string();
        }
        if let Some(t) = timeout
            && t != 0
        {
            s.timeout = t;
        }
        s
    }

    /// `POP3::update_timer()`
    pub fn update_timer(&self) -> bool {
        true
    }

    /// `POP3::connect( $server, $port = 110 )`
    pub fn connect(&mut self, server: &str, port: Option<u16>) -> bool {
        let port = match port {
            Some(0) | None => 110,
            Some(p) => p,
        };
        let host = if !self.mailserver.is_empty() {
            self.mailserver.clone()
        } else {
            server.to_string()
        };

        if host.is_empty() {
            self.error = "POP3 connect: No server specified".to_string();
            self.fp = None;
            return false;
        }

        let stream = match TcpStream::connect((host.as_str(), port)) {
            Ok(s) => s,
            Err(e) => {
                let errno = e.raw_os_error().unwrap_or(0);
                self.error = format!("POP3 connect: Error [{errno}] [{e}]");
                self.fp = None;
                return false;
            }
        };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(self.timeout.max(1) as u64)));
        let writer = match stream.try_clone() {
            Ok(w) => w,
            Err(e) => {
                self.error = format!("POP3 connect: Error [0] [{e}]");
                self.fp = None;
                return false;
            }
        };
        let mut transport = Pop3Transport::Tcp {
            reader: BufReader::new(stream),
            writer,
        };
        self.update_timer();
        let reply = transport.read_line(self.buffer).unwrap_or_default();
        let reply = self.strip_clf(&reply);
        if !self.is_ok(&reply) {
            self.error = format!("POP3 connect: Error [{reply}]");
            self.fp = None;
            return false;
        }
        self.fp = Some(transport);
        self.banner = self.parse_banner(&reply);
        true
    }

    /// Attach a pre-opened or mock transport (reads greeting banner if `read_greeting` is true).
    pub fn attach_transport(&mut self, mut transport: Pop3Transport, read_greeting: bool) -> bool {
        if read_greeting {
            let reply = transport.read_line(self.buffer).unwrap_or_default();
            let reply = self.strip_clf(&reply);
            if !self.is_ok(&reply) {
                self.error = format!("POP3 connect: Error [{reply}]");
                self.fp = None;
                return false;
            }
            self.banner = self.parse_banner(&reply);
        }
        self.fp = Some(transport);
        true
    }

    /// `POP3::user( $user = "" )`
    pub fn user(&mut self, user: &str) -> bool {
        if user.is_empty() {
            self.error = "POP3 user: no login ID submitted".to_string();
            return false;
        }
        if self.fp.is_none() {
            self.error = "POP3 user: connection not established".to_string();
            return false;
        }
        let reply = self.send_cmd(&format!("USER {user}")).unwrap_or_default();
        if !self.is_ok(&reply) {
            self.error = format!("POP3 user: Error [{reply}]");
            return false;
        }
        true
    }

    /// `POP3::pass( $pass = "" )`
    pub fn pass(&mut self, pass: &str) -> Option<i64> {
        if pass.is_empty() {
            self.error = "POP3 pass: No password submitted".to_string();
            return None;
        }
        if self.fp.is_none() {
            self.error = "POP3 pass: connection not established".to_string();
            return None;
        }
        let reply = self.send_cmd(&format!("PASS {pass}")).unwrap_or_default();
        if !self.is_ok(&reply) {
            self.error = format!("POP3 pass: Authentication failed [{reply}]");
            self.quit();
            return None;
        }
        let count = self.last_count();
        self.count = count;
        Some(count)
    }

    /// `POP3::apop( $login, $pass )`
    pub fn apop(&mut self, login: &str, pass: &str) -> Option<i64> {
        if self.fp.is_none() {
            self.error = "POP3 apop: No connection to server".to_string();
            return None;
        }
        if !self.allow_apop {
            return self.login(login, pass);
        }
        if login.is_empty() {
            self.error = "POP3 apop: No login ID submitted".to_string();
            return None;
        }
        if pass.is_empty() {
            self.error = "POP3 apop: No password submitted".to_string();
            return None;
        }
        let banner = self.banner.clone();
        if banner.is_empty() {
            self.error = "POP3 apop: No server banner - abort".to_string();
            return self.login(login, pass);
        }
        let mut hasher = Md5::new();
        hasher.update(format!("{banner}{pass}").as_bytes());
        let apop_string = format!("{:x}", hasher.finalize());
        let cmd = format!("APOP {login} {apop_string}");
        let reply = self.send_cmd(&cmd).unwrap_or_default();
        if !self.is_ok(&reply) {
            self.error = "POP3 apop: apop authentication failed - abort".to_string();
            return self.login(login, pass);
        }
        let count = self.last_count();
        self.count = count;
        Some(count)
    }

    /// `POP3::login( $login = "", $pass = "" )`
    pub fn login(&mut self, login: &str, pass: &str) -> Option<i64> {
        if self.fp.is_none() {
            self.error = "POP3 login: No connection to server".to_string();
            return None;
        }
        if !self.user(login) {
            return None;
        }
        match self.pass(pass) {
            Some(c) if c > 0 => Some(c),
            _ => None,
        }
    }

    /// `POP3::top( $msgNum, $numLines = "0" )`
    pub fn top(&mut self, msg_num: i64, num_lines: i64) -> Option<Vec<String>> {
        if self.fp.is_none() {
            self.error = "POP3 top: No connection to server".to_string();
            return None;
        }
        self.update_timer();
        let buffer = self.buffer;
        let fp = self.fp.as_mut()?;
        let _ = fp.write_all(&format!("TOP {msg_num} {num_lines}\r\n"));
        let reply = fp.read_line(buffer).unwrap_or_default();
        let reply = self.strip_clf(&reply);
        if !self.is_ok(&reply) {
            self.error = format!("POP3 top: Error [{reply}]");
            return None;
        }
        let mut msg_array = Vec::new();
        let fp = self.fp.as_mut()?;
        while let Some(line) = fp.read_line(buffer) {
            if line.starts_with(".\r\n") {
                break;
            }
            if line.is_empty() {
                break;
            }
            msg_array.push(line);
        }
        Some(msg_array)
    }

    /// `POP3::pop_list( $msgNum = "" )` — single message variant returns size string.
    pub fn pop_list_single(&mut self, msg_num: i64) -> Option<String> {
        if self.fp.is_none() {
            self.error = "POP3 pop_list: No connection to server".to_string();
            return None;
        }
        if self.count <= 0 {
            return None;
        }
        self.update_timer();
        let buffer = self.buffer;
        let fp = self.fp.as_mut()?;
        let _ = fp.write_all(&format!("LIST {msg_num}\r\n"));
        let reply = fp.read_line(buffer).unwrap_or_default();
        let reply = self.strip_clf(&reply);
        if !self.is_ok(&reply) {
            self.error = format!("POP3 pop_list: Error [{reply}]");
            return None;
        }
        let mut parts = reply.split_whitespace();
        let _junk = parts.next();
        let _num = parts.next();
        Some(parts.next().unwrap_or("").to_string())
    }

    /// `POP3::pop_list()` — full mailbox variant returns `[0 => total, 1 => size, ...]`.
    pub fn pop_list_all(&mut self) -> Option<Vec<String>> {
        if self.fp.is_none() {
            self.error = "POP3 pop_list: No connection to server".to_string();
            return None;
        }
        let total = self.count;
        if total <= 0 {
            return None;
        }
        self.update_timer();
        let reply = self.send_cmd("LIST").unwrap_or_default();
        if !self.is_ok(&reply) {
            let reply = self.strip_clf(&reply);
            self.error = format!("POP3 pop_list: Error [{reply}]");
            return None;
        }
        let buffer = self.buffer;
        let mut msg_array = vec![total.to_string()];
        for msg_c in 1..=total {
            let line = self.fp.as_mut()?.read_line(buffer).unwrap_or_default();
            let line = self.strip_clf(&line);
            if line.starts_with('.') {
                self.error = "POP3 pop_list: Premature end of list".to_string();
                return None;
            }
            let mut parts = line.split_whitespace();
            let this_msg: i64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            let msg_size = parts.next().unwrap_or("").to_string();
            if this_msg != msg_c {
                msg_array.push("deleted".to_string());
            } else {
                msg_array.push(msg_size);
            }
        }
        Some(msg_array)
    }

    /// `POP3::get( $msgNum )`
    pub fn get(&mut self, msg_num: i64) -> Option<Vec<String>> {
        if self.fp.is_none() {
            self.error = "POP3 get: No connection to server".to_string();
            return None;
        }
        self.update_timer();
        let reply = self
            .send_cmd(&format!("RETR {msg_num}"))
            .unwrap_or_default();
        if !self.is_ok(&reply) {
            self.error = format!("POP3 get: Error [{reply}]");
            return None;
        }
        let buffer = self.buffer;
        let mut msg_array = Vec::new();
        let fp = self.fp.as_mut()?;
        while let Some(mut line) = fp.read_line(buffer) {
            if line.starts_with(".\r\n") || line.is_empty() {
                break;
            }
            if line.starts_with('.') {
                line = line[1..].to_string();
            }
            msg_array.push(line);
        }
        Some(msg_array)
    }

    /// `POP3::last( $type = "count" )` — returns count (`-1` on error).
    pub fn last_count(&mut self) -> i64 {
        match self.last_stat() {
            Some((count, _)) => count,
            None => -1,
        }
    }

    /// `POP3::last( "array" )` — returns `(count, size)` on success or `None` on error.
    pub fn last_stat(&mut self) -> Option<(i64, i64)> {
        if self.fp.is_none() {
            self.error = "POP3 last: No connection to server".to_string();
            return None;
        }
        let reply = self.send_cmd("STAT").unwrap_or_default();
        if !self.is_ok(&reply) {
            self.error = format!("POP3 last: Error [{reply}]");
            return None;
        }
        let parts: Vec<&str> = reply.split_whitespace().collect();
        let count = parts.get(1).and_then(|s| s.parse().ok()).unwrap_or(0);
        let size = parts.get(2).and_then(|s| s.parse().ok()).unwrap_or(0);
        Some((count, size))
    }

    /// `POP3::reset()`
    pub fn reset(&mut self) -> bool {
        if self.fp.is_none() {
            self.error = "POP3 reset: No connection to server".to_string();
            return false;
        }
        let reply = self.send_cmd("RSET").unwrap_or_default();
        if !self.is_ok(&reply) {
            self.error = format!("POP3 reset: Error [{reply}]");
        }
        self.quit();
        true
    }

    /// `POP3::send_cmd( $cmd = "" )`
    pub fn send_cmd(&mut self, cmd: &str) -> Option<String> {
        if self.fp.is_none() {
            self.error = "POP3 send_cmd: No connection to server".to_string();
            return None;
        }
        if cmd.is_empty() {
            self.error = "POP3 send_cmd: Empty command string".to_string();
            return Some(String::new());
        }
        self.update_timer();
        let buffer = self.buffer;
        let fp = self.fp.as_mut()?;
        let _ = fp.write_all(&format!("{cmd}\r\n"));
        let reply = fp.read_line(buffer).unwrap_or_default();
        Some(self.strip_clf(&reply))
    }

    /// `POP3::quit()`
    pub fn quit(&mut self) -> bool {
        let Some(mut fp) = self.fp.take() else {
            self.error = "POP3 quit: connection does not exist".to_string();
            return false;
        };
        let _ = fp.write_all("QUIT\r\n");
        let _ = fp.read_line(self.buffer);
        true
    }

    /// `POP3::popstat()`
    pub fn popstat(&mut self) -> Option<(i64, i64)> {
        self.last_stat()
    }

    /// `POP3::uidl( $msgNum )` — single message variant.
    pub fn uidl_single(&mut self, msg_num: i64) -> Option<String> {
        if self.fp.is_none() {
            self.error = "POP3 uidl: No connection to server".to_string();
            return None;
        }
        let reply = self
            .send_cmd(&format!("UIDL {msg_num}"))
            .unwrap_or_default();
        if !self.is_ok(&reply) {
            self.error = format!("POP3 uidl: Error [{reply}]");
            return None;
        }
        let parts: Vec<&str> = reply.split_whitespace().collect();
        Some(parts.get(2).copied().unwrap_or("").to_string())
    }

    /// `POP3::uidl()` — full mailbox variant.
    pub fn uidl_all(&mut self) -> Option<BTreeMap<i64, String>> {
        if self.fp.is_none() {
            self.error = "POP3 uidl: No connection to server".to_string();
            return None;
        }
        self.update_timer();
        let total = self.count;
        let mut uidl_map = BTreeMap::new();
        uidl_map.insert(0, total.to_string());
        if total < 1 {
            return Some(uidl_map);
        }
        let buffer = self.buffer;
        let reply = {
            let fp = self.fp.as_mut()?;
            let _ = fp.write_all("UIDL\r\n");
            fp.read_line(buffer).unwrap_or_default()
        };
        let reply = self.strip_clf(&reply);
        if !self.is_ok(&reply) {
            self.error = format!("POP3 uidl: Error [{reply}]");
            return None;
        }
        let mut count = 1i64;
        while let Some(line) = self.fp.as_mut()?.read_line(buffer) {
            if line.starts_with(".\r\n") {
                break;
            }
            let mut parts = line.split_whitespace();
            let msg: i64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            let msg_uidl = self.strip_clf(parts.next().unwrap_or(""));
            if count == msg {
                uidl_map.insert(msg, msg_uidl);
            } else {
                uidl_map.insert(count, "deleted".to_string());
            }
            count += 1;
        }
        Some(uidl_map)
    }

    /// `POP3::delete( $msgNum = "" )`
    pub fn delete(&mut self, msg_num: &str) -> bool {
        if self.fp.is_none() {
            self.error = "POP3 delete: No connection to server".to_string();
            return false;
        }
        if msg_num.is_empty() || msg_num == "0" {
            self.error = "POP3 delete: No msg number submitted".to_string();
            return false;
        }
        let reply = self
            .send_cmd(&format!("DELE {msg_num}"))
            .unwrap_or_default();
        if !self.is_ok(&reply) {
            self.error = format!("POP3 delete: Command failed [{reply}]");
            return false;
        }
        true
    }

    /// `POP3::is_ok( $cmd = "" )`
    pub fn is_ok(&self, cmd: &str) -> bool {
        if cmd.is_empty() || cmd == "0" {
            return false;
        }
        pop3_stripos(cmd, "+OK").is_some()
    }

    /// `POP3::strip_clf( $text = "" )`
    pub fn strip_clf(&self, text: &str) -> String {
        if text.is_empty() || text == "0" {
            return text.to_string();
        }
        text.replace(['\r', '\n'], "")
    }

    /// `POP3::parse_banner( $server_text )`
    ///
    /// Faithfully mirrors PHP's `if(!empty($digit))` quirk which skips `'0'`.
    pub fn parse_banner(&self, server_text: &str) -> String {
        let mut outside = true;
        let mut banner = String::new();
        for ch in server_text.chars() {
            if ch != '0' {
                if !outside && ch != '<' && ch != '>' {
                    banner.push(ch);
                }
                if ch == '<' {
                    outside = false;
                }
                if ch == '>' {
                    outside = true;
                }
            }
        }
        let banner = self.strip_clf(&banner);
        format!("<{banner}>")
    }
}
